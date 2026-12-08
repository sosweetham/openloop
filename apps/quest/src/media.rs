//! The wearer's media on the Mac as the headset follows it (docs/ARCHITECTURE.md § Media): the
//! folder on show and its pictures, the photo being looked at, and what plays, with what to ask
//! the Mac for each. The menu draws from it and turns the wearer's choices into [`Intent`]s; the
//! headset sends what [`Media::outbox`] gathers. Free of Android, so its tests run on the host.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openloop_protocol::{
    ClientTime, MediaClock, MediaControl, MediaCue, MediaEntry, MediaFrame, MediaHealth,
    MediaImageCue, MediaKind, MediaListing, MediaPrefs, MediaStarted, MediaTrack, MediaTracks,
    MediaVideo, MediaVideoFormat, Message, Resolution, StreamQuality, SubtitlePolicy, TrackChoice,
    TrackKey, TrackMemory, VideoInfo,
};

use crate::choices::{self, Choices};
use crate::pictures::{self, Colour, Picture};

/// Entries on one page of a folder.
pub const PER_PAGE: usize = 10;
/// Thumbnails are asked for at this many pixels on their longer side.
pub const THUMB_SIZE: u16 = 256;
pub const PHOTO_SIZE: u16 = 2048;
pub const ART_SIZE: u16 = 512;
/// Thumbnails asked for and not yet answered, at most: the Mac drops the oldest of a long queue,
/// and a page turned past is not worth waiting for. A photo on show is asked for on top of these,
/// one at a time.
const MAX_ASKED: usize = 12;
/// A picture not answered by then is taken to have none.
const PICTURE_WAIT: Duration = Duration::from_secs(30);
/// Thumbnails kept, the oldest dropped first.
const MAX_THUMBS: usize = 240;
/// Subtitles kept ahead of where a movie is.
const MAX_CUES: usize = 64;
/// Picture subtitles kept: each lasts until the next, and is larger than text.
const MAX_IMAGE_CUES: usize = 16;
/// The largest access unit put back together.
const MAX_UNIT: usize = 64 << 20;
/// A step back or forward with the thumbstick.
pub const SKIP_US: i64 = 10_000_000;
/// The music's visualizers, by the menu's name for each; the last shows none.
pub const VISUALIZERS: [&str; 4] = ["Aurora", "Bars", "Nebula", "Off"];

/// What the wearer chose, for [`Media::act`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    /// The folder's entry at this index: a folder is listed, a photo shown, a movie or song played.
    Open(usize),
    /// The folder above, or the places from a place.
    Up,
    Page(usize),
    /// The previous (-1) or next (1) photo in the folder.
    Photo(isize),
    ClosePhoto,
    Control(MediaControl),
    /// Back or forward from where the playback is, in microseconds.
    Skip(i64),
    /// To this share of the playback's length.
    SeekTo(f32),
    /// The movie's sound, subtitles and mix.
    Tracks(TrackChoice),
    /// When subtitles show by themselves, for the movies played from now on.
    Subtitles(SubtitlePolicy),
    /// Movies' streams from now on, the one playing too.
    Quality(StreamQuality),
    /// HDR movies' brightness, an index into [`BRIGHTNESS`].
    HdrBrightness(usize),
    /// The display's refresh follows a movie's frame rate.
    MatchRate(bool),
}

/// HDR brightness, by the menu's name for each, and the light shown as the display's white: the
/// less, the brighter the picture.
pub const BRIGHTNESS: [(&str, f32); 3] = [("Dim", 300.0), ("Normal", 203.0), ("Bright", 140.0)];
/// The resolutions the wearer can ask for, by the menu's name for each.
pub const RESOLUTIONS: [(Resolution, &str); 6] = [
    (Resolution::Auto, "Auto"),
    (Resolution::Original, "Original"),
    (Resolution::P2160, "2160p"),
    (Resolution::P1440, "1440p"),
    (Resolution::P1080, "1080p"),
    (Resolution::P720, "720p"),
];
/// The caps on a stream's rate the wearer can ask for, kb/s; 0 for none.
pub const CAPS_KBPS: [u32; 5] = [0, 80_000, 40_000, 20_000, 10_000];

/// The wearer's settings for movies' streams, kept in the app's storage as a line of
/// `key=value`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QualitySettings {
    pub quality: StreamQuality,
    /// An index into [`BRIGHTNESS`].
    pub brightness: usize,
    pub match_rate: bool,
}

impl Default for QualitySettings {
    fn default() -> Self {
        Self {
            quality: StreamQuality::default(),
            brightness: 1,
            match_rate: true,
        }
    }
}

impl QualitySettings {
    pub fn text(&self) -> String {
        format!(
            "resolution={} max_kbps={} brightness={} match_rate={}",
            self.quality.resolution.code(),
            self.quality.max_kbps,
            BRIGHTNESS[self.brightness.min(BRIGHTNESS.len() - 1)]
                .0
                .to_lowercase(),
            u8::from(self.match_rate)
        )
    }

    /// What `text` says; anything it does not say, or says wrongly, keeps its default.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in text.split_whitespace().filter_map(|kv| kv.split_once('=')) {
            match key {
                "resolution" => {
                    if let Some(&(r, _)) = value
                        .parse::<u8>()
                        .ok()
                        .and_then(|c| RESOLUTIONS.iter().find(|(r, _)| r.code() == c))
                    {
                        settings.quality.resolution = r;
                    }
                }
                "max_kbps" => {
                    if let Some(kbps) = value.parse().ok().filter(|k| CAPS_KBPS.contains(k)) {
                        settings.quality.max_kbps = kbps;
                    }
                }
                "brightness" => {
                    if let Some(i) = BRIGHTNESS
                        .iter()
                        .position(|(name, _)| name.eq_ignore_ascii_case(value))
                    {
                        settings.brightness = i;
                    }
                }
                "match_rate" => settings.match_rate = value != "0",
                _ => {}
            }
        }
        settings
    }

    /// The light, cd/m², an HDR picture shows as the display's white.
    pub fn white_nits(&self) -> f32 {
        BRIGHTNESS[self.brightness.min(BRIGHTNESS.len() - 1)].1
    }
}

/// A picture the headset waits for.
#[derive(Clone, Debug, PartialEq)]
enum Purpose {
    Thumb(String),
    Photo(String),
    Art(u32),
}

#[derive(Clone)]
pub enum Thumb {
    Asked,
    Ready(Arc<Picture>),
    /// The Mac has none, or none came.
    Missing,
}

/// A photo on the screen.
pub struct Viewer {
    /// Its entry in the folder.
    pub index: usize,
    pub path: String,
    pub name: String,
    /// `None` while it comes, and for good when [`Viewer::missing`].
    pub picture: Option<Arc<Picture>>,
    pub missing: bool,
}

/// A movie or a song playing on the Mac.
pub struct Playback {
    pub session: u32,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Microseconds; 0 when unknown.
    pub duration_us: i64,
    pub video: Option<MediaVideoFormat>,
    /// Which of its folder's songs, from 1, of how many; 0 for a movie.
    pub track: u16,
    pub tracks: u16,
    /// About `video`, as of its last change.
    pub video_info: VideoInfo,
    /// The last report of how its pictures fared, as sent to the Mac.
    pub health: Option<MediaHealth>,
    clock: Option<MediaClock>,
    /// The current segment's, by start.
    cues: VecDeque<MediaCue>,
    /// The current segment's, by start; each shows until the next.
    image_cues: VecDeque<MediaImageCue>,
    /// What the movie has to choose from, and what plays; `None` until the Mac says.
    pub streams: Option<MediaTracks>,
    /// The choice asked of the Mac and not yet answered.
    pub switching: Option<TrackChoice>,
    pub art: Option<Arc<Picture>>,
    /// The colours a visualizer takes from the album art.
    pub palette: [Colour; 3],
}

impl Playback {
    fn new(started: MediaStarted) -> Self {
        Self {
            session: started.session,
            path: started.path,
            title: started.title,
            artist: started.artist,
            album: started.album,
            duration_us: i64::try_from(started.duration_ms)
                .unwrap_or(i64::MAX / 1000)
                .saturating_mul(1000),
            video: started.video,
            track: started.track,
            tracks: started.tracks,
            video_info: started.video_info,
            health: None,
            clock: None,
            cues: VecDeque::new(),
            image_cues: VecDeque::new(),
            streams: None,
            switching: None,
            art: None,
            palette: pictures::DEFAULT_PALETTE,
        }
    }

    /// The media time seen and heard at `now`, from the latest clock; 0 before the first. A
    /// clock that starts later holds at its position until then.
    pub fn position_us(&self, now: ClientTime) -> i64 {
        let Some(clock) = self.clock else {
            return 0;
        };
        let since = if clock.paused {
            0
        } else {
            (now.0 - clock.at.0).max(0) / 1000
        };
        let position = clock.position_us + since;
        match self.duration_us {
            0 => position.max(0),
            length => position.clamp(0, length),
        }
    }

    pub fn paused(&self) -> bool {
        self.clock.is_some_and(|c| c.paused)
    }

    /// The subtitle showing at `now`.
    pub fn cue(&self, now: ClientTime) -> Option<&str> {
        let at = self.position_us(now);
        self.cues
            .iter()
            .rev()
            .find(|c| (c.start_us..c.end_us).contains(&at))
            .map(|c| c.text.as_str())
    }

    /// The picture subtitle showing at `now`.
    pub fn image_cue(&self, now: ClientTime) -> Option<&MediaImageCue> {
        let at = self.position_us(now);
        let cue = self.image_cues.iter().rev().find(|c| c.start_us <= at)?;
        (at < cue.end_us && !cue.rects.is_empty()).then_some(cue)
    }

    pub fn is_movie(&self) -> bool {
        self.video.is_some()
    }

    pub fn track(&self, id: u32) -> Option<&MediaTrack> {
        let tracks = self.streams.as_ref()?;
        tracks
            .audio
            .iter()
            .chain(&tracks.subtitles)
            .find(|t| t.id == id)
    }

    /// What plays now, or what was asked for while the Mac switches to it.
    pub fn choice(&self) -> Option<TrackChoice> {
        self.switching.or(self.streams.as_ref().map(|t| t.chosen))
    }

    /// The choice, kept so that the movie plays it again however its tracks are numbered then.
    fn memory(&self, choice: &TrackChoice) -> TrackMemory {
        let key = |id: u32| {
            self.track(id).map_or(
                TrackKey {
                    id,
                    ..TrackKey::default()
                },
                |t| TrackKey {
                    id,
                    codec: t.codec.clone(),
                    language: t.language.clone(),
                    title: t.title.clone(),
                },
            )
        };
        TrackMemory {
            audio: key(choice.audio),
            subtitle: key(choice.subtitle),
            forced_only: choice.forced_only,
        }
    }
}

/// The note the wearer last needs to read, until their next choice.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub seq: u64,
    pub text: String,
}

#[derive(Default)]
pub struct Media {
    /// Changes with everything the menu shows of this but the movie's health.
    revision: u64,
    /// Changes with each health report, about once a second; only the Quality page shows it,
    /// and a redraw for it on any other page would cost the render loop frames for nothing.
    health_revision: u64,
    requests: u32,
    /// What to send the Mac, in order.
    pub outbox: Vec<Message>,
    listing: Option<Arc<MediaListing>>,
    page: usize,
    /// The folder asked for and not yet listed, by request.
    browsing: Option<(u32, String)>,
    /// The first listing of the places opens the home folder in it.
    home_next: bool,
    /// The folder left by going up, whose page the listing above opens at.
    came_from: Option<String>,
    thumbs: HashMap<String, Thumb>,
    thumb_order: VecDeque<String>,
    asked: HashMap<u32, (Purpose, Instant)>,
    viewer: Option<Viewer>,
    playback: Option<Playback>,
    note: Option<Note>,
    notes: u64,
    /// The wearer's languages, most wanted first.
    pub languages: Vec<String>,
    choices: Choices,
    quality: QualitySettings,
    /// What to write to [`choices::CHOICES_FILE`] and [`choices::QUALITY_FILE`], once changed.
    pub to_keep: Vec<(&'static str, String)>,
}

impl Media {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn health_revision(&self) -> u64 {
        self.health_revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    fn next_request(&mut self) -> u32 {
        self.requests = self.requests.wrapping_add(1).max(1);
        self.requests
    }

    pub fn listing(&self) -> Option<&MediaListing> {
        self.listing.as_deref()
    }

    pub fn entries(&self) -> &[MediaEntry] {
        self.listing.as_ref().map_or(&[], |l| &l.entries)
    }

    pub fn page(&self) -> usize {
        self.page
    }

    pub fn pages(&self) -> usize {
        self.entries().len().div_ceil(PER_PAGE).max(1)
    }

    /// The entries on the page on show, with their indices.
    pub fn on_page(&self) -> impl Iterator<Item = (usize, &MediaEntry)> {
        self.entries()
            .iter()
            .enumerate()
            .skip(self.page * PER_PAGE)
            .take(PER_PAGE)
    }

    /// A folder is being listed.
    pub fn is_browsing(&self) -> bool {
        self.browsing.is_some()
    }

    pub fn thumb(&self, path: &str) -> Option<&Thumb> {
        self.thumbs.get(path)
    }

    pub fn viewer(&self) -> Option<&Viewer> {
        self.viewer.as_ref()
    }

    pub fn playback(&self) -> Option<&Playback> {
        self.playback.as_ref()
    }

    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }

    pub fn policy(&self) -> SubtitlePolicy {
        self.choices.policy
    }

    pub fn quality(&self) -> QualitySettings {
        self.quality
    }

    /// What was kept from the last run.
    pub fn restore(&mut self, choices: Choices, quality: QualitySettings) {
        self.choices = choices;
        self.quality = quality;
        self.changed();
    }

    fn keep_choices(&mut self) {
        self.to_keep
            .retain(|(file, _)| *file != choices::CHOICES_FILE);
        self.to_keep
            .push((choices::CHOICES_FILE, self.choices.text()));
    }

    fn keep_quality(&mut self) {
        self.to_keep
            .retain(|(file, _)| *file != choices::QUALITY_FILE);
        self.to_keep
            .push((choices::QUALITY_FILE, self.quality.text()));
    }

    /// The playing movie's pictures change from a segment on.
    pub fn video_changed(&mut self, video: &MediaVideo) -> bool {
        let Some(playback) = self
            .playback
            .as_mut()
            .filter(|p| p.session == video.session)
        else {
            return false;
        };
        playback.video = Some(video.format.clone());
        playback.video_info = video.info;
        self.changed();
        true
    }

    /// The report about the playing movie's pictures, for the Mac.
    pub fn report_health(&mut self, health: MediaHealth) {
        let Some(playback) = self
            .playback
            .as_mut()
            .filter(|p| p.session == health.session)
        else {
            return;
        };
        playback.health = Some(health);
        self.outbox.push(Message::MediaHealth(health));
        self.health_revision += 1;
    }

    fn say(&mut self, text: String) {
        self.notes += 1;
        self.note = Some(Note {
            seq: self.notes,
            text,
        });
        self.changed();
    }

    /// The Files page is on show: the first time, the home folder is asked for.
    pub fn show_files(&mut self) {
        if self.listing.is_none() && self.browsing.is_none() {
            self.home_next = true;
            self.browse(String::new());
        }
    }

    fn browse(&mut self, path: String) {
        let request = self.next_request();
        self.outbox.push(Message::BrowseMedia {
            request,
            path: path.clone(),
        });
        self.browsing = Some((request, path));
        self.forget_queued();
        self.changed();
    }

    /// The Mac drops the pictures still queued when it lists a folder, unanswered: none is waited
    /// for any more. Thumbnails are asked for again as their pages need them; the photo on show and
    /// the song's art at once, waiting no longer than the request they replace.
    fn forget_queued(&mut self) {
        let mut photo = None;
        let mut art = None;
        for (_, (purpose, at)) in self.asked.drain() {
            match purpose {
                Purpose::Thumb(path) => {
                    if matches!(self.thumbs.get(&path), Some(Thumb::Asked)) {
                        self.thumbs.remove(&path);
                        self.thumb_order.retain(|p| *p != path);
                    }
                }
                Purpose::Photo(_) => photo = Some(at),
                Purpose::Art(session) => art = Some((session, at)),
            }
        }
        if let (Some(at), Some(viewer)) = (photo, &self.viewer) {
            let path = viewer.path.clone();
            self.ask_picture(Purpose::Photo(path.clone()), &path, PHOTO_SIZE, at);
        }
        let playing = art.and_then(|(session, at)| {
            let playback = self.playback.as_ref().filter(|p| p.session == session)?;
            Some((session, playback.path.clone(), at))
        });
        if let Some((session, path, at)) = playing {
            self.ask_picture(Purpose::Art(session), &path, ART_SIZE, at);
        }
    }

    /// The Mac listed a folder.
    pub fn listed(&mut self, listing: MediaListing) {
        if self.browsing.as_ref().map(|(r, _)| *r) != Some(listing.request) {
            return;
        }
        self.browsing = None;
        if !listing.note.is_empty() {
            self.say(listing.note.clone());
        }
        if self.home_next && listing.path.is_empty() {
            self.home_next = false;
            let home = listing.entries.iter().find(|e| e.kind.is_folder());
            if let Some(home) = home.map(|e| e.path.clone()) {
                self.listing = Some(Arc::new(listing));
                self.browse(home);
                return;
            }
        }
        let came_from = self.came_from.take();
        self.page = came_from
            .and_then(|from| listing.entries.iter().position(|e| e.path == from))
            .map_or(0, |i| i / PER_PAGE);
        self.listing = Some(Arc::new(listing));
        self.changed();
    }

    /// Asks for the pictures the page on show needs, then the next page's, as room allows.
    pub fn fetch_pictures(&mut self, now: Instant) {
        self.expire(now);
        let wanted: Vec<String> = self
            .entries()
            .iter()
            .skip(self.page * PER_PAGE)
            .take(2 * PER_PAGE)
            .filter(|e| has_picture(e.kind) && !self.thumbs.contains_key(&e.path))
            .map(|e| e.path.clone())
            .collect();
        for path in wanted {
            if self.asked.len() >= MAX_ASKED {
                break;
            }
            self.ask_picture(Purpose::Thumb(path.clone()), &path, THUMB_SIZE, now);
            self.keep_thumb(path, Thumb::Asked);
        }
    }

    fn ask_picture(&mut self, purpose: Purpose, path: &str, size: u16, now: Instant) {
        let request = self.next_request();
        self.outbox.push(Message::FetchPicture {
            request,
            path: path.to_owned(),
            size,
        });
        self.asked.insert(request, (purpose, now));
    }

    fn keep_thumb(&mut self, path: String, thumb: Thumb) {
        if self.thumbs.insert(path.clone(), thumb).is_none() {
            self.thumb_order.push_back(path);
        }
        while self.thumb_order.len() > MAX_THUMBS {
            if let Some(old) = self.thumb_order.pop_front() {
                self.thumbs.remove(&old);
            }
        }
    }

    /// Pictures the Mac has not answered in time are taken to have none.
    fn expire(&mut self, now: Instant) {
        let late: Vec<u32> = self
            .asked
            .iter()
            .filter(|(_, (_, at))| now.duration_since(*at) >= PICTURE_WAIT)
            .map(|(&request, _)| request)
            .collect();
        for request in late {
            self.pictured(request, None, String::new(), now);
        }
    }

    /// The Mac answered picture `request`, by `now`; `note` says why there is no picture. Only a
    /// photo's is the wearer's to read: a folder of thumbnails or a song without art is no news.
    pub fn pictured(
        &mut self,
        request: u32,
        picture: Option<Arc<Picture>>,
        note: String,
        now: Instant,
    ) {
        let Some((purpose, _)) = self.asked.remove(&request) else {
            return;
        };
        match purpose {
            Purpose::Thumb(path) => {
                if self.thumbs.contains_key(&path) {
                    let thumb = picture.map_or(Thumb::Missing, Thumb::Ready);
                    self.thumbs.insert(path, thumb);
                }
            }
            Purpose::Photo(path) => {
                let Some(viewer) = self.viewer.as_mut() else {
                    return;
                };
                if viewer.path != path {
                    // The wearer moved on while it came: the photo now on show is asked for.
                    let wanted = viewer.path.clone();
                    self.ask_picture(Purpose::Photo(wanted.clone()), &wanted, PHOTO_SIZE, now);
                    return;
                }
                viewer.missing = picture.is_none();
                viewer.picture = picture;
                if viewer.missing && !note.is_empty() {
                    self.say(note);
                }
            }
            Purpose::Art(session) => {
                let Some(playback) = self.playback.as_mut().filter(|p| p.session == session) else {
                    return;
                };
                if let Some(art) = &picture {
                    playback.palette = pictures::palette(art);
                }
                playback.art = picture;
            }
        }
        self.changed();
    }

    /// Carries out what the wearer chose; what the Mac needs to hear goes to the outbox.
    pub fn act(&mut self, intent: Intent, now: ClientTime, instant: Instant) {
        self.note = None;
        match intent {
            Intent::Open(index) => {
                let Some(entry) = self.entries().get(index).cloned() else {
                    return;
                };
                match entry.kind {
                    kind if kind.is_folder() => self.browse(entry.path),
                    MediaKind::Image => self.view(index, instant),
                    MediaKind::Video | MediaKind::Audio => {
                        let prefs = MediaPrefs {
                            languages: self.languages.clone(),
                            subtitles: self.choices.policy,
                            remembered: self.choices.remembered(&entry.path).cloned(),
                            mix: self.choices.mix,
                            quality: self.quality.quality,
                        };
                        self.outbox.push(Message::PlayMedia {
                            path: entry.path,
                            start_ms: 0,
                            prefs,
                        });
                    }
                    _ => {}
                }
            }
            Intent::Up => {
                let Some(listing) = self.listing.clone() else {
                    return;
                };
                if !listing.path.is_empty() {
                    self.came_from = Some(listing.path.clone());
                    self.browse(listing.parent.clone());
                }
            }
            Intent::Page(page) => self.page = page.min(self.pages() - 1),
            Intent::Photo(step) => {
                // The photo's own folder only: the one listed may since have changed.
                let Some(from) = self.viewer.as_ref().map(|v| v.index).filter(|&i| {
                    self.entries().get(i).map(|e| &e.path) == self.viewer.as_ref().map(|v| &v.path)
                }) else {
                    return;
                };
                let mut images = self
                    .entries()
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.kind == MediaKind::Image)
                    .map(|(i, _)| i);
                let next = if step < 0 {
                    images.rfind(|&i| i < from)
                } else {
                    images.find(|&i| i > from)
                };
                if let Some(next) = next {
                    self.view(next, instant);
                    self.page = next / PER_PAGE;
                }
            }
            Intent::ClosePhoto => self.viewer = None,
            Intent::Control(control) => self.control(control),
            Intent::Skip(by_us) => {
                if let Some(playback) = &self.playback {
                    let to = (playback.position_us(now) + by_us).max(0);
                    self.control(MediaControl::Seek {
                        position_ms: (to / 1000) as u64,
                    });
                }
            }
            Intent::SeekTo(share) => {
                if let Some(playback) = self.playback.as_ref().filter(|p| p.duration_us > 0) {
                    let to =
                        (playback.duration_us as f64 * f64::from(share.clamp(0.0, 1.0))) as u64;
                    self.control(MediaControl::Seek {
                        position_ms: to / 1000,
                    });
                }
            }
            Intent::Tracks(choice) => {
                if self.choices.mix != choice.mix {
                    self.choices.mix = choice.mix;
                    self.keep_choices();
                }
                if let Some(playback) = self.playback.as_mut().filter(|p| p.streams.is_some()) {
                    playback.switching = Some(choice);
                    self.outbox.push(Message::ChooseTracks {
                        session: playback.session,
                        choice,
                    });
                }
            }
            Intent::Subtitles(policy) => {
                self.choices.policy = policy;
                self.keep_choices();
            }
            Intent::Quality(quality) => {
                if quality != self.quality.quality {
                    self.quality.quality = quality;
                    self.keep_quality();
                    if let Some(playback) = self.playback.as_ref().filter(|p| p.is_movie()) {
                        self.outbox.push(Message::SetMediaQuality {
                            session: playback.session,
                            quality,
                        });
                    }
                }
            }
            Intent::HdrBrightness(index) => {
                self.quality.brightness = index.min(BRIGHTNESS.len() - 1);
                self.keep_quality();
            }
            Intent::MatchRate(on) => {
                self.quality.match_rate = on;
                self.keep_quality();
            }
        }
        self.changed();
    }

    fn control(&mut self, control: MediaControl) {
        if let Some(playback) = &self.playback {
            self.outbox.push(Message::ControlMedia {
                session: playback.session,
                control,
            });
        }
    }

    fn view(&mut self, index: usize, now: Instant) {
        let Some(entry) = self.entries().get(index).cloned() else {
            return;
        };
        // Its thumbnail stands in until the photo comes.
        let picture = match self.thumbs.get(&entry.path) {
            Some(Thumb::Ready(thumb)) => Some(thumb.clone()),
            _ => None,
        };
        self.viewer = Some(Viewer {
            index,
            path: entry.path.clone(),
            name: entry.name,
            picture,
            missing: false,
        });
        // While a photo is coming, the one now on show is asked for once it has: stepping
        // quickly through a folder asks for the photos it stops at, not every one it passes.
        let coming = self
            .asked
            .values()
            .any(|(purpose, _)| matches!(purpose, Purpose::Photo(_)));
        if !coming {
            self.ask_picture(
                Purpose::Photo(entry.path.clone()),
                &entry.path,
                PHOTO_SIZE,
                now,
            );
        }
    }

    /// A movie or a song started; it replaces whatever played.
    pub fn started(&mut self, started: MediaStarted, now: Instant) {
        let playback = Playback::new(started);
        if !playback.is_movie() {
            let (session, path) = (playback.session, playback.path.clone());
            self.ask_picture(Purpose::Art(session), &path, ART_SIZE, now);
        }
        self.playback = Some(playback);
        self.viewer = None;
        self.changed();
    }

    /// The playback's clock; a new segment's drops the subtitles of the one before.
    pub fn clocked(&mut self, clock: MediaClock) -> bool {
        let Some(playback) = self
            .playback
            .as_mut()
            .filter(|p| p.session == clock.session)
        else {
            return false;
        };
        if playback.clock.is_some_and(|c| c.segment != clock.segment) {
            playback.cues.retain(|c| c.segment == clock.segment);
            playback.image_cues.retain(|c| c.segment == clock.segment);
        }
        let paused_changed = playback.paused() != clock.paused;
        playback.clock = Some(clock);
        if paused_changed {
            self.changed();
        }
        true
    }

    pub fn cued(&mut self, cue: MediaCue, now: ClientTime) {
        let Some(playback) = self.playback.as_mut().filter(|p| p.session == cue.session) else {
            return;
        };
        if playback.clock.is_some_and(|c| c.segment != cue.segment) {
            return;
        }
        let at = playback.position_us(now);
        playback.cues.retain(|c| c.end_us > at);
        let place = playback
            .cues
            .partition_point(|c| c.start_us <= cue.start_us);
        playback.cues.insert(place, cue);
        playback.cues.truncate(MAX_CUES);
    }

    pub fn image_cued(&mut self, cue: MediaImageCue, now: ClientTime) {
        let Some(playback) = self.playback.as_mut().filter(|p| p.session == cue.session) else {
            return;
        };
        if playback.clock.is_some_and(|c| c.segment != cue.segment) {
            return;
        }
        let at = playback.position_us(now);
        // Each shows until the next: one whose successor has begun is over.
        while playback.image_cues.len() > 1 && playback.image_cues[1].start_us <= at {
            playback.image_cues.pop_front();
        }
        let place = playback
            .image_cues
            .partition_point(|c| c.start_us <= cue.start_us);
        playback.image_cues.insert(place, cue);
        while playback.image_cues.len() > MAX_IMAGE_CUES {
            playback.image_cues.pop_back();
        }
    }

    /// The Mac listed the movie's tracks, or answered a choice of them.
    pub fn tracked(&mut self, tracks: MediaTracks) {
        let Some(playback) = self
            .playback
            .as_mut()
            .filter(|p| p.session == tracks.session)
        else {
            return;
        };
        let before = playback.streams.as_ref().map(|t| t.chosen);
        if before.is_some_and(|b| {
            b.subtitle != tracks.chosen.subtitle || b.forced_only != tracks.chosen.forced_only
        }) {
            playback.cues.clear();
            playback.image_cues.clear();
        }
        let asked = playback.switching.take();
        let note = tracks.note.clone();
        playback.streams = Some(tracks);
        if asked.is_some() {
            let chosen = playback.streams.as_ref().map(|t| t.chosen);
            if let Some(chosen) = chosen {
                let memory = playback.memory(&chosen);
                self.choices.remember(playback.path.clone(), memory);
                self.keep_choices();
            }
        }
        if !note.is_empty() {
            self.say(note);
        }
        self.changed();
    }

    /// Playback `session` is over; `note` says why when it did not just end.
    pub fn ended(&mut self, session: u32, note: String) -> bool {
        if self.playback.as_ref().is_none_or(|p| p.session != session) {
            return false;
        }
        self.playback = None;
        if !note.is_empty() {
            self.say(note);
        }
        self.changed();
        true
    }

    /// The link went down: what the Mac named belongs to it.
    pub fn reset(&mut self) {
        let revision = self.revision;
        let kept = (
            std::mem::take(&mut self.languages),
            std::mem::take(&mut self.choices),
            self.quality,
            std::mem::take(&mut self.to_keep),
        );
        *self = Self::default();
        (self.languages, self.choices, self.quality, self.to_keep) = kept;
        self.revision = revision + 1;
    }
}

#[cfg(test)]
impl Media {
    /// Showing `listing`, as once the Mac has listed it.
    pub(crate) fn showing(listing: MediaListing) -> Self {
        let mut media = Self {
            browsing: Some((listing.request, listing.path.clone())),
            ..Self::default()
        };
        media.listed(listing);
        media.outbox.clear();
        media
    }

    pub(crate) fn set_thumb(&mut self, path: &str, picture: Option<Arc<Picture>>) {
        self.keep_thumb(
            path.to_owned(),
            picture.map_or(Thumb::Missing, Thumb::Ready),
        );
    }

    pub(crate) fn set_art(&mut self, art: Arc<Picture>) {
        if let Some(playback) = &mut self.playback {
            playback.palette = pictures::palette(&art);
            playback.art = Some(art);
        }
    }
}

fn has_picture(kind: MediaKind) -> bool {
    matches!(kind, MediaKind::Image | MediaKind::Video | MediaKind::Audio)
}

/// The client time at which the picture at media time `pts_us` is seen, by `clock`; `None` for a
/// picture past where a paused clock stopped.
pub fn shown_at(clock: &MediaClock, pts_us: i64) -> Option<ClientTime> {
    if clock.paused && pts_us > clock.position_us {
        return None;
    }
    let offset_ns = (pts_us - clock.position_us).saturating_mul(1000);
    Some(ClientTime(clock.at.0.saturating_add(offset_ns)))
}

/// The display's frames: one is seen at `display`, and the rest every `period_ns` from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    pub display: ClientTime,
    pub period_ns: i64,
}

impl Grid {
    /// The frame nearest `at`.
    pub fn nearest(&self, at: i64) -> i64 {
        let p = self.period_ns.max(1) as f64;
        self.display.0 + (((at - self.display.0) as f64 / p).round() * p) as i64
    }
}

/// A picture held this many frames off its time keeps the cadence; past it, it moves a frame.
/// Within half a frame, a picture whose time lies near a frame's edge would flip between two
/// frames with the smallest jitter; this keeps 23.976 at 72 Hz to 3:3, with one 4 about every
/// 13.9 s, and at 90 Hz to 4-4-4-3.
const HOLD_FRAMES: f64 = 0.75;
/// Pictures further apart than this start the cadence again: a seek, or a pause.
const CADENCE_GAP_NS: i64 = 1_000_000_000;

/// Which display frame each of a movie's pictures goes to: the one the last picture shown went
/// to, plus the frames between their times, unless that puts it more than [`HOLD_FRAMES`] from
/// its own time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cadence {
    /// The last picture shown: its media time, the time it was meant for and the frame it went
    /// to, both client time.
    last: Option<(i64, i64, i64)>,
}

impl Cadence {
    /// The display time a picture of media time `pts`, meant for `at`, is seen at.
    pub fn slot(&self, pts: i64, at: ClientTime, grid: Grid) -> ClientTime {
        let p = grid.period_ns.max(1) as f64;
        let Some((last_pts, last_at, last_slot)) = self.last else {
            return ClientTime(grid.nearest(at.0));
        };
        let since = at.0 - last_at;
        if pts <= last_pts || since <= 0 || since > CADENCE_GAP_NS {
            return ClientTime(grid.nearest(at.0));
        }
        let steady = (since as f64 / p).round();
        let wanted = (at.0 - last_slot) as f64 / p;
        let frames = if (wanted - steady).abs() <= HOLD_FRAMES {
            steady
        } else {
            wanted.round()
        };
        ClientTime(grid.nearest(last_slot + (frames * p) as i64))
    }

    /// The picture of `pts`, meant for `at`, was shown at `slot`.
    pub fn shown(&mut self, pts: i64, at: ClientTime, slot: ClientTime) {
        self.last = Some((pts, at.0, slot.0));
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// What [`pace_on`] decided, and the shown picture's place for [`Cadence::shown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paced {
    pub pace: Pace,
    /// The shown picture's media time, the time it was meant for and its frame.
    pub shown: Option<(i64, ClientTime, ClientTime)>,
    /// The shown picture's frame is more than half a frame after its time.
    pub late: bool,
}

/// [`pace`] on the display's frames: a picture is due once the frame `cadence` gives it is the
/// next one the render loop takes a picture for, `grid.display` being the one it last took one
/// for. A picture's frame is a whole frame, so the moment the movie's thread looks within a frame
/// never moves a picture to the frame either side.
pub fn pace_on(
    waiting: &[i64],
    clock: Option<&MediaClock>,
    grid: Grid,
    cadence: &Cadence,
) -> Paced {
    let Some(clock) = clock else {
        return Paced {
            pace: pace(waiting, None, grid.display),
            shown: None,
            late: false,
        };
    };
    let next = grid.display.0 + grid.period_ns;
    let mut ahead = *cadence;
    let mut due = 0usize;
    let mut shown = None;
    for &pts in waiting {
        let Some(at) = shown_at(clock, pts) else {
            break;
        };
        let slot = ahead.slot(pts, at, grid);
        if slot.0 > next + grid.period_ns / 4 {
            break;
        }
        ahead.shown(pts, at, slot);
        due += 1;
        shown = Some((pts, at, slot));
    }
    let late = shown.is_some_and(|(_, at, _)| next - at.0 > grid.period_ns / 2);
    Paced {
        pace: Pace {
            skip: due.saturating_sub(1),
            show: due > 0,
        },
        shown,
        late,
    }
}

/// What to do with a movie's decoded pictures, which wait oldest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// Release this many of the oldest unseen: a later one is due as well.
    pub skip: usize,
    /// Then release the next one to be seen.
    pub show: bool,
}

/// Paces pictures with media times `waiting` by `clock`, the latest of their segment's: a
/// picture released now is seen by `due_by`. Before its segment's clock comes a picture is part
/// of the run-up from the segment's keyframe to its position, which the Mac sends first and only
/// to be decoded: all but the newest are let go, so that the decoder never runs out of pictures
/// to decode into.
pub fn pace(waiting: &[i64], clock: Option<&MediaClock>, due_by: ClientTime) -> Pace {
    let Some(clock) = clock else {
        return Pace {
            skip: waiting.len().saturating_sub(1),
            show: false,
        };
    };
    let due = waiting
        .iter()
        .take_while(|&&pts| shown_at(clock, pts).is_some_and(|at| at <= due_by))
        .count();
    Pace {
        skip: due.saturating_sub(1),
        show: due > 0,
    }
}

/// One access unit of a movie, whole.
#[derive(Debug, PartialEq)]
pub struct Unit {
    pub session: u32,
    pub segment: u32,
    pub pts_us: i64,
    pub keyframe: bool,
    pub data: Vec<u8>,
}

/// Puts a movie's access units back together from the pieces they come in, which arrive in
/// order and each where the last ended.
#[derive(Default)]
pub struct Assembler {
    unit: Option<(Unit, usize)>,
}

impl Assembler {
    /// The unit `piece` completes, if it does. A piece that does not continue the unit under
    /// way drops it, and starts a new one if it is a first piece.
    pub fn piece(&mut self, piece: MediaFrame) -> Option<Unit> {
        let total = piece.total as usize;
        let continues = self.unit.as_ref().is_some_and(|(unit, expected)| {
            unit.session == piece.session
                && unit.segment == piece.segment
                && unit.pts_us == piece.pts_us
                && *expected == total
                && unit.data.len() == piece.offset as usize
        });
        if !continues {
            self.unit = None;
            if piece.offset != 0 || total > MAX_UNIT || piece.data.len() > total {
                return None;
            }
            if piece.data.len() == total {
                return Some(Unit {
                    session: piece.session,
                    segment: piece.segment,
                    pts_us: piece.pts_us,
                    keyframe: piece.keyframe,
                    data: piece.data,
                });
            }
            let mut data = Vec::with_capacity(total);
            data.extend_from_slice(&piece.data);
            self.unit = Some((
                Unit {
                    session: piece.session,
                    segment: piece.segment,
                    pts_us: piece.pts_us,
                    keyframe: piece.keyframe,
                    data,
                },
                total,
            ));
            return None;
        }
        let (unit, expected) = self.unit.as_mut()?;
        unit.data.extend_from_slice(&piece.data);
        match unit.data.len().cmp(expected) {
            std::cmp::Ordering::Less => None,
            std::cmp::Ordering::Equal => self.unit.take().map(|(unit, _)| unit),
            std::cmp::Ordering::Greater => {
                self.unit = None;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: MediaKind) -> MediaEntry {
        MediaEntry {
            name: name.into(),
            path: format!("/home/me/{name}"),
            kind,
            size: 0,
        }
    }

    fn listing(request: u32, path: &str, parent: &str, entries: Vec<MediaEntry>) -> MediaListing {
        MediaListing {
            request,
            path: path.into(),
            title: path.rsplit('/').next().unwrap_or("").into(),
            parent: parent.into(),
            entries,
            note: String::new(),
        }
    }

    fn sent(media: &mut Media) -> Vec<Message> {
        std::mem::take(&mut media.outbox)
    }

    fn browsed(message: &Message) -> (u32, String) {
        match message {
            Message::BrowseMedia { request, path } => (*request, path.clone()),
            other => panic!("not a browse: {other:?}"),
        }
    }

    fn fetched(messages: &[Message]) -> Vec<(u32, String, u16)> {
        messages
            .iter()
            .filter_map(|m| match m {
                Message::FetchPicture {
                    request,
                    path,
                    size,
                } => Some((*request, path.clone(), *size)),
                _ => None,
            })
            .collect()
    }

    const T0: ClientTime = ClientTime(1_000_000_000);

    /// A Media showing the home folder, which holds `entries`.
    fn at_home(entries: Vec<MediaEntry>) -> Media {
        let mut media = Media::default();
        media.show_files();
        let (request, path) = browsed(&sent(&mut media)[0]);
        assert_eq!(path, "", "the places come first");
        let places = vec![
            MediaEntry {
                name: "Home".into(),
                path: "/home/me".into(),
                kind: MediaKind::Folder,
                size: 0,
            },
            MediaEntry {
                name: "Extreme Pro".into(),
                path: "/run/media/me/Extreme Pro".into(),
                kind: MediaKind::Drive,
                size: 0,
            },
        ];
        media.listed(listing(request, "", "", places));
        let (request, path) = browsed(&sent(&mut media)[0]);
        assert_eq!(path, "/home/me", "then the home folder, by itself");
        media.listed(listing(request, "/home/me", "", entries));
        media
    }

    #[test]
    fn the_files_open_in_the_home_folder_and_go_up_to_the_places() {
        let mut media = at_home(vec![entry("Movies", MediaKind::Folder)]);
        assert_eq!(media.listing().unwrap().path, "/home/me");
        assert!(!media.is_browsing());
        media.show_files();
        assert!(sent(&mut media).is_empty(), "asked once");
        media.act(Intent::Up, T0, Instant::now());
        let (request, path) = browsed(&sent(&mut media)[0]);
        assert_eq!(path, "");
        media.listed(listing(
            request,
            "",
            "",
            vec![entry("Home", MediaKind::Folder)],
        ));
        assert_eq!(
            media.listing().unwrap().path,
            "",
            "the places stay this time"
        );
        media.act(Intent::Up, T0, Instant::now());
        assert!(sent(&mut media).is_empty(), "nothing above the places");
    }

    #[test]
    fn a_stale_listing_is_ignored_and_a_note_is_shown() {
        let mut media = at_home(vec![]);
        media.act(Intent::Open(0), T0, Instant::now());
        assert!(sent(&mut media).is_empty(), "no entry there");
        media.listed(listing(999, "/elsewhere", "", vec![]));
        assert_eq!(media.listing().unwrap().path, "/home/me");
        media.act(Intent::Up, T0, Instant::now());
        let (request, _) = browsed(&sent(&mut media)[0]);
        let mut cut = listing(request, "", "", vec![]);
        cut.note = "listed the first 20000".into();
        media.listed(cut);
        assert_eq!(media.note().unwrap().text, "listed the first 20000");
        media.act(Intent::Page(0), T0, Instant::now());
        assert!(media.note().is_none(), "a choice clears it");
    }

    #[test]
    fn opening_an_entry_lists_shows_or_plays_it() {
        let mut media = at_home(vec![
            entry("Music", MediaKind::Folder),
            entry("cat.jpg", MediaKind::Image),
            entry("film.mkv", MediaKind::Video),
            entry("song.flac", MediaKind::Audio),
        ]);
        let now = Instant::now();
        media.act(Intent::Open(0), T0, now);
        assert_eq!(browsed(&sent(&mut media)[0]).1, "/home/me/Music");
        media.act(Intent::Open(1), T0, now);
        let asked = fetched(&sent(&mut media));
        assert_eq!(asked.len(), 1);
        assert_eq!(
            (asked[0].1.as_str(), asked[0].2),
            ("/home/me/cat.jpg", PHOTO_SIZE)
        );
        assert_eq!(media.viewer().unwrap().name, "cat.jpg");
        media.act(Intent::Open(2), T0, now);
        assert_eq!(
            sent(&mut media),
            [Message::PlayMedia {
                path: "/home/me/film.mkv".into(),
                start_ms: 0,
                prefs: MediaPrefs::default(),
            }]
        );
    }

    fn picture(width: usize) -> Arc<Picture> {
        Arc::new(Picture {
            width,
            height: 1,
            rgba: vec![200; width * 4],
        })
    }

    #[test]
    fn thumbnails_are_asked_for_the_page_on_show_then_the_next_within_a_limit() {
        let entries: Vec<_> = (0..40)
            .map(|i| entry(&format!("{i:02}.jpg"), MediaKind::Image))
            .chain([entry("zz", MediaKind::Folder)])
            .collect();
        let mut media = at_home(entries);
        let now = Instant::now();
        media.fetch_pictures(now);
        let asked = fetched(&sent(&mut media));
        assert_eq!(asked.len(), MAX_ASKED);
        assert!(asked.iter().all(|(_, _, size)| *size == THUMB_SIZE));
        assert_eq!(asked[0].1, "/home/me/00.jpg");
        media.fetch_pictures(now);
        assert!(sent(&mut media).is_empty(), "waits for answers");
        for (request, _, _) in &asked[..4] {
            media.pictured(*request, Some(picture(4)), String::new(), now);
        }
        media.pictured(asked[4].0, None, String::new(), now);
        media.fetch_pictures(now);
        let more = fetched(&sent(&mut media));
        assert_eq!(more.len(), 5);
        assert_eq!(more[0].1, "/home/me/12.jpg");
        assert!(matches!(
            media.thumb("/home/me/00.jpg"),
            Some(Thumb::Ready(_))
        ));
        assert!(matches!(
            media.thumb("/home/me/04.jpg"),
            Some(Thumb::Missing)
        ));
        let later = now + PICTURE_WAIT;
        media.fetch_pictures(later);
        assert!(matches!(
            media.thumb("/home/me/05.jpg"),
            Some(Thumb::Missing)
        ));
        let rest = fetched(&sent(&mut media));
        assert!(
            rest.iter()
                .all(|(_, path, _)| path.as_str() >= "/home/me/17.jpg")
        );
    }

    #[test]
    fn photos_step_through_the_folder_skipping_what_is_not_one() {
        let mut entries = vec![entry("a.jpg", MediaKind::Image)];
        entries.extend((0..PER_PAGE).map(|i| entry(&format!("song{i}.mp3"), MediaKind::Audio)));
        entries.push(entry("b.png", MediaKind::Image));
        let mut media = at_home(entries);
        let now = Instant::now();
        media.act(Intent::Open(0), T0, now);
        let first = fetched(&sent(&mut media))[0].clone();
        media.act(Intent::Photo(-1), T0, now);
        assert_eq!(media.viewer().unwrap().index, 0, "nothing before the first");
        media.act(Intent::Photo(1), T0, now);
        assert!(sent(&mut media).is_empty(), "one photo comes at a time");
        let viewer = media.viewer().unwrap();
        assert_eq!(
            (viewer.index, viewer.name.as_str()),
            (PER_PAGE + 1, "b.png")
        );
        assert_eq!(media.page(), 1, "the grid follows");
        media.pictured(first.0, Some(picture(8)), String::new(), now);
        assert!(
            media.viewer().unwrap().picture.is_none(),
            "the last photo's answer is not this one's"
        );
        let second = fetched(&sent(&mut media))[0].clone();
        media.pictured(second.0, Some(picture(8)), String::new(), now);
        assert_eq!(media.viewer().unwrap().picture.as_ref().unwrap().width, 8);
        media.act(Intent::ClosePhoto, T0, now);
        assert!(media.viewer().is_none());
    }

    #[test]
    fn stepping_quickly_asks_only_for_the_photo_stopped_at() {
        let entries = (0..20)
            .map(|i| entry(&format!("{i:02}.jpg"), MediaKind::Image))
            .collect();
        let mut media = at_home(entries);
        let now = Instant::now();
        media.act(Intent::Open(0), T0, now);
        let first = fetched(&sent(&mut media));
        assert_eq!(first.len(), 1);
        for _ in 0..15 {
            media.act(Intent::Photo(1), T0, now);
        }
        assert!(sent(&mut media).is_empty());
        media.pictured(first[0].0, Some(picture(8)), String::new(), now);
        let next = fetched(&sent(&mut media));
        assert_eq!(next.len(), 1);
        assert_eq!(
            (next[0].1.as_str(), next[0].2),
            ("/home/me/15.jpg", PHOTO_SIZE)
        );
        assert!(media.viewer().unwrap().picture.is_none());
    }

    #[test]
    fn a_photo_the_mac_cannot_send_says_why() {
        let mut media = at_home(vec![entry("big.jpg", MediaKind::Image)]);
        let now = Instant::now();
        media.act(Intent::Open(0), T0, now);
        let asked = fetched(&sent(&mut media));
        let why = "The picture is too large to send".to_owned();
        media.pictured(asked[0].0, None, why.clone(), now);
        assert!(media.viewer().unwrap().missing);
        assert_eq!(media.note().map(|n| n.text.as_str()), Some(why.as_str()));
    }

    #[test]
    fn a_missing_thumbnail_says_nothing() {
        let mut media = at_home(vec![entry("a.jpg", MediaKind::Image)]);
        let now = Instant::now();
        media.fetch_pictures(now);
        let asked = fetched(&sent(&mut media));
        media.pictured(asked[0].0, None, "No picture".into(), now);
        assert!(media.note().is_none());
    }

    #[test]
    fn photos_do_not_step_through_another_folder() {
        let mut media = at_home(vec![
            entry("a.jpg", MediaKind::Image),
            entry("b.jpg", MediaKind::Image),
        ]);
        let now = Instant::now();
        media.act(Intent::Open(0), T0, now);
        media.act(Intent::Up, T0, now);
        let (request, _) = browsed(&sent(&mut media)[1]);
        let other = vec![
            entry("x.jpg", MediaKind::Image),
            entry("y.jpg", MediaKind::Image),
        ];
        media.listed(listing(request, "/home", "", other));
        media.act(Intent::Photo(1), T0, now);
        assert_eq!(media.viewer().unwrap().path, "/home/me/a.jpg");
    }

    #[test]
    fn a_photo_the_mac_drops_on_listing_a_folder_is_asked_for_again() {
        let mut media = at_home(vec![
            entry("a.jpg", MediaKind::Image),
            entry("b.jpg", MediaKind::Image),
        ]);
        let now = Instant::now();
        media.act(Intent::Open(0), T0, now);
        let first = fetched(&sent(&mut media));
        assert_eq!(first.len(), 1);
        // The Mac clears its queue on this listing and never answers the photo.
        media.act(Intent::Up, T0, now);
        let messages = sent(&mut media);
        let again = fetched(&messages);
        assert_eq!(again.len(), 1, "the photo on show is asked for again");
        assert_eq!(again[0].1, "/home/me/a.jpg");
        assert_ne!(again[0].0, first[0].0);
        let (request, _) = browsed(&messages[0]);
        let other = vec![entry("x.jpg", MediaKind::Image)];
        media.listed(listing(request, "/home", "", other));
        media.act(Intent::ClosePhoto, T0, now);
        media.act(Intent::Open(0), T0, now);
        // The dead request no longer holds back the next photo.
        media.pictured(again[0].0, Some(picture(4)), String::new(), now);
        let next = fetched(&sent(&mut media));
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].1, "/home/me/x.jpg");
        assert_eq!(next[0].2, PHOTO_SIZE);
    }

    #[test]
    fn going_up_opens_the_page_of_the_folder_left() {
        let mut entries: Vec<_> = (0..25)
            .map(|i| entry(&format!("f{i:02}"), MediaKind::Folder))
            .collect();
        entries[23].path = "/home/me/deep".into();
        let mut media = at_home(entries.clone());
        media.act(Intent::Page(2), T0, Instant::now());
        media.act(Intent::Open(23), T0, Instant::now());
        let (request, path) = browsed(&sent(&mut media)[0]);
        media.listed(listing(request, &path, "/home/me", vec![]));
        assert_eq!(media.page(), 0);
        media.act(Intent::Up, T0, Instant::now());
        let (request, path) = browsed(&sent(&mut media)[0]);
        assert_eq!(path, "/home/me");
        media.listed(listing(request, "/home/me", "", entries));
        assert_eq!(media.page(), 2);
        media.act(Intent::Page(99), T0, Instant::now());
        assert_eq!(media.page(), 2, "no page past the last");
    }

    fn started(session: u32, video: bool) -> MediaStarted {
        MediaStarted {
            session,
            path: "/home/me/song.flac".into(),
            title: "Song".into(),
            artist: "Band".into(),
            album: "Album".into(),
            duration_ms: 200_000,
            video: video.then(|| MediaVideoFormat {
                codec: openloop_protocol::VideoCodec::H264,
                width: 1920,
                height: 1080,
                config: vec![0, 0, 0, 1, 0x67],
            }),
            track: u16::from(!video),
            tracks: 3,
            video_info: VideoInfo::default(),
        }
    }

    fn track(id: u32, kind: openloop_protocol::TrackKind, language: &str) -> MediaTrack {
        MediaTrack {
            id,
            kind,
            codec: "subrip".into(),
            language: language.into(),
            title: format!("Track {id}"),
            ..MediaTrack::default()
        }
    }

    fn listed(session: u32, chosen: TrackChoice, note: &str) -> MediaTracks {
        use openloop_protocol::TrackKind::{Audio, Subtitle};
        MediaTracks {
            session,
            audio: vec![track(1, Audio, "eng"), track(2, Audio, "spa")],
            subtitles: vec![track(3, Subtitle, "eng"), track(4, Subtitle, "fre")],
            chosen,
            note: note.into(),
        }
    }

    fn image_cue(segment: u32, start_s: i64, shows: bool) -> MediaImageCue {
        MediaImageCue {
            session: 1,
            segment,
            start_us: start_s * 1_000_000,
            end_us: i64::MAX,
            canvas_width: 1920,
            canvas_height: 1080,
            palette: vec![[255; 4]],
            rects: if shows {
                vec![openloop_protocol::CueRect {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                    runs: vec![1, 0],
                }]
            } else {
                Vec::new()
            },
        }
    }

    #[test]
    fn a_choice_of_tracks_is_asked_answered_and_remembered_for_the_file() {
        let mut media = Media {
            languages: vec!["eng".into()],
            ..Media::default()
        };
        let mut movie = started(1, true);
        movie.path = "/home/me/film.mkv".into();
        media.started(movie, Instant::now());
        let choice = TrackChoice {
            audio: 2,
            subtitle: 4,
            ..TrackChoice::default()
        };
        media.act(Intent::Tracks(choice), T0, Instant::now());
        assert!(
            sent(&mut media).is_empty(),
            "nothing to choose before the list"
        );
        media.tracked(listed(
            1,
            TrackChoice {
                audio: 1,
                subtitle: 3,
                ..TrackChoice::default()
            },
            "",
        ));
        media.act(Intent::Tracks(choice), T0, Instant::now());
        assert_eq!(
            sent(&mut media),
            [Message::ChooseTracks { session: 1, choice }]
        );
        let playback = media.playback().unwrap();
        assert_eq!(
            playback.choice(),
            Some(choice),
            "shown as chosen while it switches"
        );
        media.tracked(listed(1, choice, ""));
        assert!(media.playback().unwrap().switching.is_none());
        let kept = media
            .to_keep
            .iter()
            .find(|(f, _)| *f == choices::CHOICES_FILE)
            .unwrap();
        let back = Choices::parse(&kept.1);
        let memory = back.remembered("/home/me/film.mkv").unwrap();
        assert_eq!(
            (
                memory.audio.language.as_str(),
                memory.subtitle.title.as_str()
            ),
            ("spa", "Track 4")
        );

        // The next play of the film asks for it again.
        let mut media = Media {
            languages: vec!["eng".into()],
            ..Media::default()
        };
        media.restore(back, QualitySettings::default());
        media.listing = Some(Arc::new(listing(
            1,
            "/home/me",
            "",
            vec![entry("film.mkv", MediaKind::Video)],
        )));
        media.act(Intent::Open(0), T0, Instant::now());
        let Some(Message::PlayMedia { prefs, .. }) = sent(&mut media).pop() else {
            panic!("plays");
        };
        assert_eq!(prefs.languages, ["eng"]);
        assert_eq!(prefs.remembered.unwrap().audio.id, 2);
    }

    #[test]
    fn a_choice_the_mac_turns_down_says_why_and_subtitles_go_with_a_new_choice() {
        let mut media = Media::default();
        media.started(started(1, true), Instant::now());
        media.clocked(clock(1, 1, 0, false));
        let english = TrackChoice {
            audio: 1,
            subtitle: 3,
            ..TrackChoice::default()
        };
        media.tracked(listed(1, english, ""));
        media.cued(
            MediaCue {
                session: 1,
                ..cue(1, 0, 100, "Hello")
            },
            T0,
        );
        media.image_cued(image_cue(1, 0, true), T0);
        assert!(media.playback().unwrap().image_cue(T0).is_some());
        media.tracked(listed(1, english, "DVB subtitles cannot be shown yet"));
        assert_eq!(
            media.note().unwrap().text,
            "DVB subtitles cannot be shown yet"
        );
        assert_eq!(
            media.playback().unwrap().cue(T0),
            Some("Hello"),
            "the same subtitles stay"
        );
        media.tracked(listed(
            1,
            TrackChoice {
                subtitle: 4,
                ..english
            },
            "",
        ));
        let playback = media.playback().unwrap();
        assert_eq!(playback.cue(T0), None);
        assert!(playback.image_cue(T0).is_none());
    }

    #[test]
    fn a_picture_subtitle_shows_until_the_next_and_an_empty_one_clears_it() {
        let mut media = Media::default();
        media.started(started(1, true), Instant::now());
        media.clocked(clock(1, 1, 0, true));
        media.image_cued(image_cue(1, 0, true), T0);
        media.image_cued(image_cue(1, 2, false), T0);
        media.image_cued(image_cue(2, 0, true), T0);
        assert!(media.playback().unwrap().image_cue(T0).is_some());
        media.clocked(clock(1, 1, 3_000_000, true));
        assert!(
            media.playback().unwrap().image_cue(T0).is_none(),
            "cleared at 2 s"
        );
        media.clocked(clock(1, 2, 3_000_000, true));
        assert!(
            media.playback().unwrap().image_cue(T0).is_none(),
            "the old segment's go"
        );
    }

    #[test]
    fn quality_and_when_subtitles_show_are_kept_and_sent() {
        let mut media = Media::default();
        media.started(started(1, true), Instant::now());
        let quality = StreamQuality {
            resolution: openloop_protocol::Resolution::P1080,
            max_kbps: 0,
        };
        media.act(Intent::Quality(quality), T0, Instant::now());
        media.act(Intent::Subtitles(SubtitlePolicy::Off), T0, Instant::now());
        assert_eq!(
            sent(&mut media),
            [Message::SetMediaQuality {
                session: 1,
                quality
            }]
        );
        assert_eq!(media.quality().quality, quality);
        assert_eq!(media.policy(), SubtitlePolicy::Off);
        media.reset();
        assert_eq!(media.quality().quality, quality, "kept over a lost link");
        let files: Vec<&str> = media.to_keep.iter().map(|(f, _)| *f).collect();
        assert_eq!(files, [choices::QUALITY_FILE, choices::CHOICES_FILE]);
    }

    fn clock(session: u32, segment: u32, position_us: i64, paused: bool) -> MediaClock {
        MediaClock {
            session,
            segment,
            position_us,
            at: T0,
            paused,
        }
    }

    #[test]
    fn a_song_asks_for_its_art_and_takes_its_colours() {
        let mut media = Media::default();
        let now = Instant::now();
        media.started(started(4, false), now);
        let asked = fetched(&sent(&mut media));
        assert_eq!(asked[0].2, ART_SIZE);
        let red = Arc::new(Picture {
            width: 2,
            height: 2,
            rgba: [230, 10, 10, 255].repeat(4),
        });
        media.pictured(asked[0].0, Some(red), String::new(), now);
        let playback = media.playback().unwrap();
        assert!(playback.art.is_some());
        assert!(playback.palette[0][0] > 0.9 && playback.palette[0][2] < 0.1);
        media.started(started(5, true), now);
        assert!(fetched(&sent(&mut media)).is_empty(), "a movie has no art");
    }

    #[test]
    fn the_clock_gives_the_position_and_the_controls_name_the_session() {
        let mut media = Media::default();
        media.started(started(7, true), Instant::now());
        let playback = media.playback().unwrap();
        assert_eq!(playback.position_us(T0), 0, "no clock yet");
        assert!(
            !media.clocked(clock(6, 0, 5_000_000, false)),
            "another session"
        );
        assert!(media.clocked(clock(7, 0, 5_000_000, false)));
        let playback = media.playback().unwrap();
        let later = ClientTime(T0.0 + 2_000_000_000);
        assert_eq!(playback.position_us(later), 7_000_000);
        assert_eq!(
            playback.position_us(ClientTime(T0.0 + 10_000_000_000_000)),
            200_000_000,
            "never past the end"
        );
        media.clocked(clock(7, 0, 5_000_000, true));
        assert_eq!(media.playback().unwrap().position_us(later), 5_000_000);
        assert!(media.playback().unwrap().paused());
        sent(&mut media);
        media.act(Intent::Skip(-SKIP_US), later, Instant::now());
        media.act(Intent::SeekTo(0.5), later, Instant::now());
        media.act(Intent::Control(MediaControl::Resume), later, Instant::now());
        assert_eq!(
            sent(&mut media),
            [
                Message::ControlMedia {
                    session: 7,
                    control: MediaControl::Seek { position_ms: 0 }
                },
                Message::ControlMedia {
                    session: 7,
                    control: MediaControl::Seek {
                        position_ms: 100_000
                    }
                },
                Message::ControlMedia {
                    session: 7,
                    control: MediaControl::Resume
                },
            ]
        );
    }

    fn cue(segment: u32, start_s: i64, end_s: i64, text: &str) -> MediaCue {
        MediaCue {
            session: 7,
            segment,
            start_us: start_s * 1_000_000,
            end_us: end_s * 1_000_000,
            text: text.into(),
        }
    }

    #[test]
    fn subtitles_show_in_their_time_and_go_with_their_segment() {
        let mut media = Media::default();
        media.started(started(7, true), Instant::now());
        media.clocked(clock(7, 0, 0, true));
        media.cued(cue(0, 2, 4, "second"), T0);
        media.cued(cue(0, 0, 2, "first"), T0);
        media.cued(cue(1, 0, 9, "from the next segment"), T0);
        let at = |s: i64| ClientTime(T0.0 + s * 1_000_000_000);
        media.clocked(clock(7, 0, 0, false));
        let playback = media.playback().unwrap();
        assert_eq!(playback.cue(at(1)), Some("first"));
        assert_eq!(playback.cue(at(3)), Some("second"));
        assert_eq!(playback.cue(at(5)), None);
        media.clocked(MediaClock {
            at: at(5),
            ..clock(7, 1, 3_000_000, false)
        });
        assert_eq!(media.playback().unwrap().cue(at(5)), None, "seeked away");
    }

    #[test]
    fn a_health_report_goes_to_the_mac_without_redrawing_the_whole_menu() {
        let mut media = at_home(vec![entry("a.mkv", MediaKind::Video)]);
        media.started(started(3, true), Instant::now());
        let (revision, health) = (media.revision(), media.health_revision());
        media.report_health(MediaHealth {
            session: 3,
            decoded: 24,
            ..MediaHealth::default()
        });
        assert_eq!(media.revision(), revision);
        assert_eq!(media.health_revision(), health + 1);
        assert!(
            sent(&mut media)
                .iter()
                .any(|m| matches!(m, Message::MediaHealth(_)))
        );
    }

    #[test]
    fn the_end_of_a_playback_shows_why_and_a_reset_forgets_all() {
        let mut media = at_home(vec![entry("a.jpg", MediaKind::Image)]);
        media.started(started(3, false), Instant::now());
        assert!(!media.ended(2, "old".into()));
        assert!(media.ended(3, "could not play song.flac: no sound".into()));
        assert!(media.playback().is_none());
        assert_eq!(
            media.note().unwrap().text,
            "could not play song.flac: no sound"
        );
        let before = media.revision();
        media.reset();
        assert!(media.listing().is_none() && media.note().is_none());
        assert!(media.revision() > before, "the menu redraws");
        media.show_files();
        assert_eq!(browsed(&sent(&mut media)[0]).1, "");
    }

    fn piece(pts_us: i64, offset: u32, total: u32, data: &[u8]) -> MediaFrame {
        MediaFrame {
            session: 1,
            segment: 0,
            pts_us,
            keyframe: pts_us == 0,
            offset,
            total,
            data: data.to_vec(),
        }
    }

    #[test]
    fn pieces_make_whole_units_and_a_broken_unit_is_dropped() {
        let mut assembler = Assembler::default();
        let whole = assembler.piece(piece(0, 0, 3, b"abc")).unwrap();
        assert_eq!((whole.data.as_slice(), whole.keyframe), (&b"abc"[..], true));
        assert!(assembler.piece(piece(40, 0, 6, b"abc")).is_none());
        let joined = assembler.piece(piece(40, 3, 6, b"def")).unwrap();
        assert_eq!(joined.data, b"abcdef");
        assert!(assembler.piece(piece(80, 0, 6, b"abc")).is_none());
        assert!(
            assembler.piece(piece(120, 3, 6, b"def")).is_none(),
            "a piece of another unit"
        );
        assert!(
            assembler.piece(piece(160, 3, 6, b"def")).is_none(),
            "no start"
        );
        assert!(
            assembler.piece(piece(200, 0, 2, b"abc")).is_none(),
            "too long"
        );
        assert_eq!(assembler.piece(piece(240, 0, 1, b"z")).unwrap().data, b"z");
    }

    const MS: i64 = 1_000_000;

    fn clock_at(position_us: i64, at_ms: i64, paused: bool) -> MediaClock {
        MediaClock {
            session: 1,
            segment: 2,
            position_us,
            at: ClientTime(at_ms * MS),
            paused,
        }
    }

    #[test]
    fn a_picture_is_seen_where_the_clock_puts_its_media_time() {
        let running = clock_at(60_000_000, 1_000, false);
        assert_eq!(shown_at(&running, 60_000_000), Some(ClientTime(1_000 * MS)));
        assert_eq!(shown_at(&running, 60_040_000), Some(ClientTime(1_040 * MS)));
        assert_eq!(shown_at(&running, 59_900_000), Some(ClientTime(900 * MS)));
        let paused = clock_at(60_000_000, 1_000, true);
        assert_eq!(shown_at(&paused, 59_960_000), Some(ClientTime(960 * MS)));
        assert_eq!(shown_at(&paused, 60_040_000), None, "past the pause");
    }

    #[test]
    fn pacing_shows_the_newest_due_picture_and_lets_the_older_go() {
        let running = clock_at(10_000_000, 1_000, false);
        let waiting = [9_960_000, 10_000_000, 10_040_000, 10_080_000];
        let at = |ms| ClientTime(ms * MS);
        assert_eq!(
            pace(&waiting, Some(&running), at(900)),
            Pace {
                skip: 0,
                show: false
            },
            "nothing due yet"
        );
        assert_eq!(
            pace(&waiting, Some(&running), at(970)),
            Pace {
                skip: 0,
                show: true
            }
        );
        assert_eq!(
            pace(&waiting, Some(&running), at(1_050)),
            Pace {
                skip: 2,
                show: true
            },
            "late: the two before the one due are let go"
        );
        assert_eq!(
            pace(&waiting, None, at(5_000)),
            Pace {
                skip: 3,
                show: false
            },
            "run-up before the segment's clock"
        );
        let paused = clock_at(10_000_000, 1_000, true);
        assert_eq!(
            pace(&waiting, Some(&paused), at(5_000)),
            Pace {
                skip: 1,
                show: true
            },
            "paused: the picture at the pause, never one past it"
        );
        assert_eq!(
            pace(&[], Some(&running), at(5_000)),
            Pace {
                skip: 0,
                show: false
            }
        );
    }

    /// Plays `seconds` of a 23.976 fps movie on a display at `hz`, the movie's thread looking
    /// `looks` times a frame; how many frames each picture was on show, in order.
    fn played(hz: f64, seconds: f64, looks: usize) -> Vec<u32> {
        let period = (1e9 / hz) as i64;
        let picture_us = 1_000_000.0 * 1001.0 / 24_000.0;
        let pictures = (seconds * 24_000.0 / 1001.0) as usize;
        let clock = MediaClock {
            session: 1,
            segment: 1,
            position_us: 0,
            // Between two frames, so neither neighbour is nearer from the start.
            at: ClientTime(period * 10 + period * 37 / 100),
            paused: false,
        };
        let times: Vec<i64> = (0..pictures)
            .map(|i| (i as f64 * picture_us) as i64)
            .collect();
        let mut cadence = Cadence::default();
        let mut released: Option<i64> = None;
        let mut next = 0;
        let mut frames_of = vec![0u32; pictures];
        let frames = (seconds * hz) as usize + 40;
        for frame in 0..frames {
            // The render loop takes the newest picture released for this frame.
            if let Some(pts) = released {
                let i = times.iter().position(|&t| t == pts).unwrap();
                frames_of[i] += 1;
            }
            let grid = Grid {
                display: ClientTime(frame as i64 * period),
                period_ns: period,
            };
            for _ in 0..looks {
                // Pictures decoded so far: up to a few ahead.
                let decoded = (next + 3).min(pictures);
                let waiting = &times[next..decoded];
                let paced = pace_on(waiting, Some(&clock), grid, &cadence);
                next += paced.pace.skip;
                if paced.pace.show {
                    let (pts, at, slot) = paced.shown.unwrap();
                    cadence.shown(pts, at, slot);
                    released = Some(pts);
                    next += 1;
                }
            }
        }
        frames_of.truncate(pictures - 4);
        frames_of
    }

    #[test]
    fn a_film_keeps_an_even_cadence_and_skips_nothing() {
        let at_72 = played(72.0, 30.0, 5);
        assert!(at_72.iter().all(|&n| n > 0), "nothing skipped at 72 Hz");
        let fours = at_72.iter().filter(|&&n| n == 4).count();
        assert!(at_72.iter().all(|&n| n == 3 || n == 4), "{at_72:?}");
        assert!(
            (1..=3).contains(&fours),
            "3:3 with a 4 about every 13.9 s: {fours}"
        );

        let at_90 = played(90.0, 10.0, 5);
        assert!(at_90.iter().all(|&n| n == 3 || n == 4), "{at_90:?}");
        for window in at_90[8..].chunks(4).filter(|w| w.len() == 4) {
            let mut sorted = window.to_vec();
            sorted.sort();
            assert_eq!(sorted, [3, 4, 4, 4], "4-4-4-3: {at_90:?}");
        }

        let at_120 = played(120.0, 20.0, 7);
        assert!(at_120.iter().all(|&n| n == 5 || n == 6), "{at_120:?}");
        assert!(at_120.iter().filter(|&&n| n == 6).count() <= 2);
    }

    #[test]
    fn a_picture_near_a_frames_edge_stays_in_step() {
        let grid = Grid {
            display: ClientTime(0),
            period_ns: 13_888_889,
        };
        let mut cadence = Cadence::default();
        // Exactly on the edge between two frames, give or take a microsecond.
        let first = ClientTime(grid.period_ns / 2 - 1_000);
        let slot = cadence.slot(0, first, grid);
        cadence.shown(0, first, slot);
        for (i, jitter) in [2_000, -2_000, 1_500, -1_500].into_iter().enumerate() {
            let pts = (i as i64 + 1) * 41_708;
            let at = ClientTime(first.0 + pts * 1000 + jitter);
            let next = cadence.slot(pts, at, grid);
            assert_eq!(
                (next.0 - slot.0) % (3 * grid.period_ns),
                0,
                "three frames apart"
            );
            assert_eq!(next.0, slot.0 + 3 * grid.period_ns * (i as i64 + 1));
            cadence.shown(pts, at, next);
        }
    }

    #[test]
    fn the_position_holds_until_a_clock_starts() {
        let mut media = Media::default();
        media.started(
            MediaStarted {
                session: 1,
                duration_ms: 120_000,
                ..MediaStarted::default()
            },
            Instant::now(),
        );
        media.clocked(clock_at(60_000_000, 1_000, false));
        let playback = media.playback().unwrap();
        assert_eq!(playback.position_us(ClientTime(600 * MS)), 60_000_000);
        assert_eq!(playback.position_us(ClientTime(1_500 * MS)), 60_500_000);
    }
}
