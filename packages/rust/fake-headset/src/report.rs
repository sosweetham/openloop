//! The session report: what the Mac sent and when, the checks it failed, and the numbers the
//! quality gates are judged on. Serialises to the JSON the command line writes.

use openloop_protocol::{
    AudioFormat, AudioPacket, ClientTime, DeviceProfile, Haptics, HostSystem, LibraryApp,
    MediaClock, MediaCue, MediaFrame, MediaImageCue, MediaListing, MediaPicture, MediaStarted,
    MediaTrack, MediaTracks, MediaVideo, PROTOCOL_VERSION, ServerHello, VideoFrame, VideoInfo,
    WifiHost,
};
use serde::Serialize;

use crate::audio::{AudioCheck, AudioReport};
use crate::clock::ClockModel;
use crate::video::{Codec, VideoCheck, VideoReport};

/// The report lists this many errors and as many warnings; the counts cover all of them.
const LISTED: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// The Mac broke the protocol or sent something no headset could use.
    Error,
    /// Worth a look, and fine in moderation: lost frames, late audio, a dropped link.
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub message: String,
}

impl Finding {
    pub fn error(message: String) -> Self {
        Self {
            severity: Severity::Error,
            message,
        }
    }

    pub fn warning(message: String) -> Self {
        Self {
            severity: Severity::Warning,
            message,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub count: usize,
    pub mean: f64,
    /// Population standard deviation.
    pub stddev: f64,
    pub min: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

impl Stats {
    /// Percentiles are nearest-rank. All zero when `values` is empty.
    pub fn of(values: &[f64]) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        let n = sorted.len();
        let mean = sorted.iter().sum::<f64>() / n as f64;
        let variance = sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
        let rank = |p: f64| sorted[((p * n as f64).ceil() as usize).clamp(1, n) - 1];
        Self {
            count: n,
            mean,
            stddev: variance.sqrt(),
            min: sorted[0],
            p50: rank(0.50),
            p95: rank(0.95),
            p99: rank(0.99),
            max: sorted[n - 1],
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ProfileReport {
    pub name: String,
    pub eye_width: u32,
    pub eye_height: u32,
    pub refresh_rates: Vec<f32>,
    pub refresh_rate: f32,
    pub interaction_profile: String,
    pub supports_hevc: bool,
    pub audio_sample_rate: u32,
    pub audio_channels: u8,
}

impl From<&DeviceProfile> for ProfileReport {
    fn from(p: &DeviceProfile) -> Self {
        Self {
            name: p.name.clone(),
            eye_width: p.eye_width,
            eye_height: p.eye_height,
            refresh_rates: p.refresh_rates.clone(),
            refresh_rate: p.refresh_rate,
            interaction_profile: p.interaction_profile.clone(),
            supports_hevc: p.supports_hevc,
            audio_sample_rate: p.audio_sample_rate,
            audio_channels: p.audio_channels,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LinkEvent {
    pub at_s: f64,
    pub event: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct LinkReport {
    pub connects: u64,
    /// Links that ended before the session did.
    pub drops: u64,
    pub events: Vec<LinkEvent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ServerHelloEvent {
    pub at_s: f64,
    pub version: u16,
    pub video_width: u32,
    pub video_height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyframeReason {
    /// A stream started; the Quest's decoder asks for one whenever it starts.
    StreamStart,
    Scripted,
    /// `FakeHeadset::act` from the code driving the session.
    Caller,
}

#[derive(Clone, Debug, Serialize)]
pub struct KeyframeRequestEvent {
    pub at_s: f64,
    pub reason: KeyframeReason,
    /// Frames that arrived after the request up to and including the next keyframe.
    pub answered_after_frames: Option<u64>,
    pub answered_after_ms: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HapticsEvent {
    pub at_s: f64,
    pub hand: u8,
    pub amplitude: f32,
    /// 0 stops the vibration.
    pub duration_ms: f64,
    pub frequency: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActionEvent {
    pub at_s: f64,
    pub action: String,
}

/// What the Mac's media library sent (docs/ARCHITECTURE.md § Media).
#[derive(Clone, Debug, Default, Serialize)]
pub struct MediaReport {
    pub listings: Vec<ListingEvent>,
    pub pictures: Vec<PictureEvent>,
    pub started: Vec<StartedEvent>,
    /// Whole access units, reassembled from their pieces.
    pub frames: Vec<MediaFrameEvent>,
    pub clocks: Vec<ClockEvent>,
    pub cues: Vec<CueEvent>,
    pub ended: Vec<EndedEvent>,
    pub tracks: Vec<TracksEvent>,
    pub image_cues: Vec<ImageCueEvent>,
    /// `MediaVideo`: a movie's pictures change at a segment.
    pub videos: Vec<VideoEvent>,
}

/// A movie's audio and subtitle tracks, and those chosen.
#[derive(Clone, Debug, Serialize)]
pub struct TracksEvent {
    pub at_s: f64,
    pub session: u32,
    pub audio: Vec<TrackEvent>,
    pub subtitles: Vec<TrackEvent>,
    pub audio_chosen: u32,
    pub subtitle_chosen: u32,
    pub forced_only: bool,
    pub mix: u8,
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrackEvent {
    pub id: u32,
    pub codec: String,
    pub language: String,
    pub title: String,
    pub channels: u8,
    pub layout: String,
    pub flags: u16,
}

impl From<MediaTrack> for TrackEvent {
    fn from(t: MediaTrack) -> Self {
        TrackEvent {
            id: t.id,
            codec: t.codec,
            language: t.language,
            title: t.title,
            channels: t.channels,
            layout: t.layout,
            flags: t.flags,
        }
    }
}

/// A subtitle the Mac drew, with what its pictures hold.
#[derive(Clone, Debug, Serialize)]
pub struct ImageCueEvent {
    pub at_s: f64,
    pub session: u32,
    pub segment: u32,
    pub start_us: i64,
    pub end_us: i64,
    pub canvas: (u16, u16),
    /// Each picture's x, y, width and height.
    pub rects: Vec<(u16, u16, u16, u16)>,
    /// Pixels not fully transparent, over all pictures.
    pub opaque: usize,
    /// The colour most of those pixels are, straight-alpha RGBA.
    pub colour: Option<[u8; 4]>,
    /// Runs that do not cover their pictures exactly, row by row: a broken cue.
    pub malformed: bool,
}

/// A movie's [`VideoInfo`], flattened.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct InfoEvent {
    pub frame_rate: (u32, u32),
    /// H.273 primaries, transfer and matrix, and the bit depth.
    pub color: (u8, u8, u8, u8),
    /// The mastering display's most and least luminance, 0.0001 cd/m².
    pub mastering: Option<(u32, u32)>,
    pub max_cll: u16,
    pub max_fall: u16,
    pub hdr10plus: bool,
    pub transcoded: bool,
    pub rung: u8,
    pub kbps: u32,
    pub reason: u8,
}

impl From<VideoInfo> for InfoEvent {
    fn from(i: VideoInfo) -> Self {
        Self {
            frame_rate: i.frame_rate,
            color: (
                i.color.primaries,
                i.color.transfer,
                i.color.matrix,
                i.color.bit_depth,
            ),
            mastering: i.mastering.map(|m| (m.max_luminance, m.min_luminance)),
            max_cll: i.max_cll,
            max_fall: i.max_fall,
            hdr10plus: i.hdr10plus,
            transcoded: i.transcoded,
            rung: i.rung.code(),
            kbps: i.kbps,
            reason: i.reason.code(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct VideoEvent {
    pub at_s: f64,
    pub session: u32,
    pub segment: u32,
    /// `(codec code, width, height, parameter set bytes)`.
    pub format: (u8, u32, u32, usize),
    pub info: InfoEvent,
}

/// A Mac's answer to the headset's `PairWifi`: how to reach it over Wi-Fi.
#[derive(Clone, Debug, Serialize)]
pub struct WifiHostEvent {
    pub at_s: f64,
    /// Its key, in hex.
    pub key: String,
    pub name: String,
    pub addresses: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ListingEvent {
    pub at_s: f64,
    pub request: u32,
    pub path: String,
    pub title: String,
    pub parent: String,
    /// Every entry, as `(name, kind code, path)`.
    pub entries: Vec<(String, u8, String)>,
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PictureEvent {
    pub at_s: f64,
    pub request: u32,
    pub bytes: usize,
    /// From the JPEG's frame header; `None` when there is none.
    pub size: Option<(u16, u16)>,
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct StartedEvent {
    pub at_s: f64,
    pub session: u32,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    /// `(codec code, width, height, parameter set bytes)`.
    pub video: Option<(u8, u32, u32, usize)>,
    pub track: u16,
    pub tracks: u16,
    pub video_info: InfoEvent,
}

#[derive(Clone, Debug, Serialize)]
pub struct MediaFrameEvent {
    pub at_s: f64,
    /// When it arrived, headset clock.
    pub at_client_ns: i64,
    pub session: u32,
    pub segment: u32,
    pub pts_us: i64,
    pub keyframe: bool,
    pub bytes: usize,
    pub pieces: u32,
    /// Its first piece carries HDR10+'s T.35 header.
    pub hdr10plus: bool,
}

/// ST 2094-40's T.35 country, provider, oriented code and application, as an SEI carries them.
const HDR10PLUS_T35: [u8; 6] = [0xB5, 0x00, 0x3C, 0x00, 0x01, 0x04];

#[derive(Clone, Debug, Serialize)]
pub struct ClockEvent {
    pub at_s: f64,
    pub at_client_ns: i64,
    pub session: u32,
    pub segment: u32,
    pub position_us: i64,
    /// When `position_us` is presented, headset clock.
    pub presented_at_ns: i64,
    pub paused: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CueEvent {
    pub session: u32,
    pub segment: u32,
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EndedEvent {
    pub at_s: f64,
    pub session: u32,
    pub note: String,
}

/// An access unit whose pieces are still arriving: its first piece's header, and how much of it
/// has come. Only the count is kept, so a unit's declared size costs nothing.
#[derive(Debug)]
struct Assembling {
    head: MediaFrame,
    received: u32,
    pieces: u32,
    hdr10plus: bool,
}

impl Assembling {
    fn cut_short(&self) -> String {
        format!(
            "a media unit at {} µs stopped after {} of {} bytes",
            self.head.pts_us, self.received, self.head.total
        )
    }
}

/// The app library as the Mac last listed it, and what came with it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct LibraryReport {
    /// `Library` messages received.
    pub lists: u64,
    /// The latest list.
    pub apps: Vec<LibraryEntry>,
    pub icons: Vec<IconEvent>,
    pub notices: Vec<NoticeEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LibraryEntry {
    pub id: u32,
    pub name: String,
    pub running: bool,
    pub in_front: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct IconEvent {
    pub at_s: f64,
    pub id: u32,
    pub size: u16,
}

#[derive(Clone, Debug, Serialize)]
pub struct NoticeEvent {
    pub at_s: f64,
    pub id: u32,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PingReport {
    pub answered: u64,
    /// From the ping's arrival to its pong being written.
    pub turnaround_us: Stats,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// No errors: everything the Mac sent kept to the protocol and was usable.
    pub passed: bool,
    pub protocol_version: u16,
    pub port: u16,
    /// From the start of the session to this report.
    pub duration_s: f64,
    pub profile: ProfileReport,
    pub clock: ClockModel,
    pub link: LinkReport,
    pub server_hellos: Vec<ServerHelloEvent>,
    pub video: VideoReport,
    pub keyframe_requests: Vec<KeyframeRequestEvent>,
    pub stream_ended_at_s: Vec<f64>,
    pub haptics: Vec<HapticsEvent>,
    pub audio: AudioReport,
    pub library: LibraryReport,
    pub media: MediaReport,
    pub wifi_hosts: Vec<WifiHostEvent>,
    /// The system the computer said it runs, as `HostSystem` names it ("Linux"), the latest
    /// link's.
    pub host_system: Option<String>,
    pub tracking_sent: u64,
    pub client_stats_sent: u64,
    pub clock_pings: PingReport,
    /// Cues and calls the session acted on, in order.
    pub actions: Vec<ActionEvent>,
    /// Messages of kinds this build does not know; skipping them is the protocol's rule.
    pub unknown_messages_skipped: u64,
    pub error_count: u64,
    pub errors: Vec<String>,
    pub warning_count: u64,
    pub warnings: Vec<String>,
}

impl Report {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("the report is plain data")
    }
}

/// Collects one session's observations. Times are CLOCK_MONOTONIC nanoseconds unless typed as
/// the headset clock.
pub struct Recorder {
    start: i64,
    port: u16,
    profile: DeviceProfile,
    clock: ClockModel,
    video: VideoCheck,
    audio: AudioCheck,
    link: LinkReport,
    server_hellos: Vec<ServerHelloEvent>,
    keyframe_requests: Vec<KeyframeRequestEvent>,
    /// Requests still waiting for a keyframe: index into `keyframe_requests`, frames since, and
    /// when the request was made.
    open_requests: Vec<(usize, u64, i64)>,
    stream_ended_at_s: Vec<f64>,
    haptics: Vec<HapticsEvent>,
    library: LibraryReport,
    media: MediaReport,
    wifi_hosts: Vec<WifiHostEvent>,
    host_system: Option<String>,
    assembling: Option<Assembling>,
    tracking_sent: u64,
    client_stats_sent: u64,
    pings: u64,
    ping_turnarounds: Vec<f64>,
    actions: Vec<ActionEvent>,
    unknown_skipped: u64,
    errors: (u64, Vec<String>),
    warnings: (u64, Vec<String>),
}

impl Recorder {
    pub fn new(
        start: i64,
        port: u16,
        profile: DeviceProfile,
        clock: ClockModel,
        lead_window_ns: (i64, i64),
    ) -> Self {
        let codec = if profile.supports_hevc {
            Codec::Hevc
        } else {
            Codec::H264
        };
        Self {
            start,
            port,
            video: VideoCheck::new(codec, profile.refresh_rate, lead_window_ns),
            audio: AudioCheck::new(profile.audio_sample_rate, profile.audio_channels),
            profile,
            clock,
            link: LinkReport::default(),
            server_hellos: Vec::new(),
            keyframe_requests: Vec::new(),
            open_requests: Vec::new(),
            stream_ended_at_s: Vec::new(),
            haptics: Vec::new(),
            library: LibraryReport::default(),
            media: MediaReport::default(),
            wifi_hosts: Vec::new(),
            host_system: None,
            assembling: None,
            tracking_sent: 0,
            client_stats_sent: 0,
            pings: 0,
            ping_turnarounds: Vec::new(),
            actions: Vec::new(),
            unknown_skipped: 0,
            errors: (0, Vec::new()),
            warnings: (0, Vec::new()),
        }
    }

    pub fn seconds(&self, at: i64) -> f64 {
        (at - self.start) as f64 / 1e9
    }

    pub fn note(&mut self, at: i64, findings: Vec<Finding>) {
        let at_s = self.seconds(at);
        for finding in findings {
            let (count, listed) = match finding.severity {
                Severity::Error => &mut self.errors,
                Severity::Warning => &mut self.warnings,
            };
            *count += 1;
            if listed.len() < LISTED {
                listed.push(format!("{at_s:.3} s: {}", finding.message));
            }
        }
    }

    pub fn error(&mut self, at: i64, message: String) {
        self.note(at, vec![Finding::error(message)]);
    }

    pub fn link_up(&mut self, at: i64) {
        self.link.connects += 1;
        // Each link's computer says its system afresh.
        self.host_system = None;
        self.link_event(at, "connected".into());
    }

    /// `dropped`: the link ended before the session did.
    pub fn link_down(&mut self, at: i64, reason: String, dropped: bool) {
        if dropped {
            self.link.drops += 1;
            self.note(at, vec![Finding::warning(format!("link lost: {reason}"))]);
        }
        self.link_event(at, format!("disconnected: {reason}"));
        let at_s = self.seconds(at);
        self.video.end(at_s);
        self.audio.link_down(at_s);
    }

    fn link_event(&mut self, at: i64, event: String) {
        let at_s = self.seconds(at);
        self.link.events.push(LinkEvent { at_s, event });
    }

    /// `true` when the hello starts a video stream.
    pub fn server_hello(&mut self, at: i64, hello: &ServerHello) -> bool {
        let at_s = self.seconds(at);
        self.server_hellos.push(ServerHelloEvent {
            at_s,
            version: hello.version,
            video_width: hello.video_width,
            video_height: hello.video_height,
        });
        let mut findings = Vec::new();
        let started = self.video.server_hello(at_s, hello, &mut findings);
        self.note(at, findings);
        started
    }

    pub fn video_frame(&mut self, at: i64, at_client: ClientTime, frame: &VideoFrame) {
        let mut findings = Vec::new();
        self.video.frame(at, at_client, frame, &mut findings);
        self.note(at, findings);
        for open in &mut self.open_requests {
            open.1 += 1;
        }
        if frame.keyframe {
            for (index, frames, requested_at) in self.open_requests.drain(..) {
                let request = &mut self.keyframe_requests[index];
                request.answered_after_frames = Some(frames);
                request.answered_after_ms = Some((at - requested_at) as f64 / 1e6);
            }
        }
    }

    pub fn keyframe_request(&mut self, at: i64, reason: KeyframeReason) {
        self.open_requests
            .push((self.keyframe_requests.len(), 0, at));
        self.keyframe_requests.push(KeyframeRequestEvent {
            at_s: self.seconds(at),
            reason,
            answered_after_frames: None,
            answered_after_ms: None,
        });
    }

    pub fn stream_ended(&mut self, at: i64) {
        let at_s = self.seconds(at);
        self.stream_ended_at_s.push(at_s);
        self.video.end(at_s);
    }

    pub fn library(&mut self, _at: i64, apps: &[LibraryApp]) {
        self.library.lists += 1;
        self.library.apps = apps
            .iter()
            .map(|a| LibraryEntry {
                id: a.id,
                name: a.name.clone(),
                running: a.running,
                in_front: a.in_front,
            })
            .collect();
    }

    /// An icon must follow a list naming it.
    pub fn app_icon(&mut self, at: i64, id: u32, size: u16, bytes: usize) {
        if !self.library.apps.iter().any(|a| a.id == id) {
            self.error(at, format!("an icon for app {id}, which no library lists"));
        }
        if bytes != usize::from(size) * usize::from(size) * 4 {
            self.error(
                at,
                format!("app {id}'s {size} px icon carries {bytes} bytes"),
            );
        }
        let at_s = self.seconds(at);
        self.library.icons.push(IconEvent { at_s, id, size });
    }

    pub fn media_listing(&mut self, at: i64, listing: MediaListing) {
        let at_s = self.seconds(at);
        self.media.listings.push(ListingEvent {
            at_s,
            request: listing.request,
            path: listing.path,
            title: listing.title,
            parent: listing.parent,
            entries: listing
                .entries
                .into_iter()
                .map(|e| (e.name, e.kind.code(), e.path))
                .collect(),
            note: listing.note,
        });
    }

    /// A picture carries a JPEG or a note saying why there is none, never both or neither.
    pub fn media_picture(&mut self, at: i64, picture: MediaPicture) {
        let size = jpeg_size(&picture.jpeg);
        let request = picture.request;
        match (picture.jpeg.is_empty(), picture.note.is_empty()) {
            (true, true) => self.error(at, format!("picture {request} has no JPEG and no note")),
            (false, false) => self.error(
                at,
                format!("picture {request} has a JPEG and a note: {}", picture.note),
            ),
            (false, true) if size.is_none() => {
                self.error(at, format!("picture {request} is not a baseline JPEG"));
            }
            _ => {}
        }
        let at_s = self.seconds(at);
        self.media.pictures.push(PictureEvent {
            at_s,
            request: picture.request,
            bytes: picture.jpeg.len(),
            size,
            note: picture.note,
        });
    }

    pub fn media_started(&mut self, at: i64, started: MediaStarted) {
        self.abandon(at, |_| true);
        let at_s = self.seconds(at);
        self.media.started.push(StartedEvent {
            at_s,
            session: started.session,
            path: started.path,
            title: started.title,
            artist: started.artist,
            album: started.album,
            duration_ms: started.duration_ms,
            video: started
                .video
                .map(|v| (v.codec.code(), v.width, v.height, v.config.len())),
            track: started.track,
            tracks: started.tracks,
            video_info: started.video_info.into(),
        });
    }

    pub fn media_video(&mut self, at: i64, video: MediaVideo) {
        let at_s = self.seconds(at);
        let f = &video.format;
        self.media.videos.push(VideoEvent {
            at_s,
            session: video.session,
            segment: video.segment,
            format: (f.codec.code(), f.width, f.height, f.config.len()),
            info: video.info.into(),
        });
    }

    /// An access unit still arriving that `abandoned` matches is an error: it never came whole.
    fn abandon(&mut self, at: i64, abandoned: impl FnOnce(&MediaFrame) -> bool) {
        if let Some(cut) = self.assembling.take_if(|a| abandoned(&a.head)) {
            self.error(at, cut.cut_short());
        }
    }

    /// A unit's pieces come in order, each where the last ended, before any other message of
    /// the stream's. A whole unit is timed by its last piece, when it could first be decoded.
    pub fn media_frame(&mut self, at: i64, at_client: ClientTime, piece: MediaFrame) {
        let continues = self.assembling.as_ref().is_some_and(|a| {
            a.head.session == piece.session
                && a.head.segment == piece.segment
                && a.head.pts_us == piece.pts_us
                && a.head.total == piece.total
                && a.received == piece.offset
        });
        if !continues {
            self.abandon(at, |_| true);
            if piece.offset != 0 {
                self.error(
                    at,
                    format!(
                        "a media unit at {} µs began at byte {}",
                        piece.pts_us, piece.offset
                    ),
                );
                return;
            }
            let hdr10plus = piece.data.windows(6).any(|w| w == HDR10PLUS_T35);
            self.assembling = Some(Assembling {
                head: MediaFrame {
                    data: Vec::new(),
                    ..piece
                },
                received: 0,
                pieces: 0,
                hdr10plus,
            });
        }
        let assembling = self.assembling.as_mut().expect("set above");
        assembling.received = assembling.received.saturating_add(piece.data.len() as u32);
        assembling.pieces += 1;
        if assembling.received < assembling.head.total {
            return;
        }
        let done = self.assembling.take().expect("set above");
        let at_s = self.seconds(at);
        self.media.frames.push(MediaFrameEvent {
            at_s,
            at_client_ns: at_client.0,
            session: done.head.session,
            segment: done.head.segment,
            pts_us: done.head.pts_us,
            keyframe: done.head.keyframe,
            bytes: done.received as usize,
            pieces: done.pieces,
            hdr10plus: done.hdr10plus,
        });
    }

    pub fn media_clock(&mut self, at: i64, at_client: ClientTime, clock: MediaClock) {
        let at_s = self.seconds(at);
        self.media.clocks.push(ClockEvent {
            at_s,
            at_client_ns: at_client.0,
            session: clock.session,
            segment: clock.segment,
            position_us: clock.position_us,
            presented_at_ns: clock.at.0,
            paused: clock.paused,
        });
    }

    pub fn media_cue(&mut self, _at: i64, cue: MediaCue) {
        self.media.cues.push(CueEvent {
            session: cue.session,
            segment: cue.segment,
            start_us: cue.start_us,
            end_us: cue.end_us,
            text: cue.text,
        });
    }

    pub fn media_tracks(&mut self, at: i64, tracks: MediaTracks) {
        let at_s = self.seconds(at);
        self.media.tracks.push(TracksEvent {
            at_s,
            session: tracks.session,
            audio: tracks.audio.into_iter().map(TrackEvent::from).collect(),
            subtitles: tracks.subtitles.into_iter().map(TrackEvent::from).collect(),
            audio_chosen: tracks.chosen.audio,
            subtitle_chosen: tracks.chosen.subtitle,
            forced_only: tracks.chosen.forced_only,
            mix: tracks.chosen.mix.code(),
            note: tracks.note,
        });
    }

    pub fn media_image_cue(&mut self, at: i64, cue: MediaImageCue) {
        let at_s = self.seconds(at);
        let mut counts = std::collections::HashMap::<[u8; 4], usize>::new();
        let mut malformed = false;
        for rect in &cue.rects {
            let mut x = 0usize;
            let mut rows = 0usize;
            for run in rect.runs.chunks(2) {
                let (count, index) = (usize::from(run[0]), usize::from(run[1]));
                let colour = cue.palette.get(index).copied().unwrap_or_default();
                if colour[3] > 0 {
                    *counts.entry(colour).or_default() += count;
                }
                x += count;
                malformed |= count == 0 || x > usize::from(rect.width);
                if x >= usize::from(rect.width) {
                    x = 0;
                    rows += 1;
                }
            }
            malformed |= x != 0 || rows != usize::from(rect.height);
        }
        self.media.image_cues.push(ImageCueEvent {
            at_s,
            session: cue.session,
            segment: cue.segment,
            start_us: cue.start_us,
            end_us: cue.end_us,
            canvas: (cue.canvas_width, cue.canvas_height),
            rects: cue
                .rects
                .iter()
                .map(|r| (r.x, r.y, r.width, r.height))
                .collect(),
            opaque: counts.values().sum(),
            colour: counts.iter().max_by_key(|(_, n)| **n).map(|(c, _)| *c),
            malformed,
        });
    }

    pub fn media_ended(&mut self, at: i64, session: u32, note: String) {
        self.abandon(at, |unit| unit.session == session);
        let at_s = self.seconds(at);
        self.media.ended.push(EndedEvent {
            at_s,
            session,
            note,
        });
    }

    pub fn wifi_host(&mut self, at: i64, host: WifiHost) {
        let at_s = self.seconds(at);
        self.wifi_hosts.push(WifiHostEvent {
            at_s,
            key: host.key.iter().map(|b| format!("{b:02x}")).collect(),
            name: host.name,
            addresses: host.addresses,
        });
    }

    pub fn host(&mut self, system: HostSystem) {
        self.host_system = Some(format!("{system:?}"));
    }

    pub fn app_notice(&mut self, at: i64, id: u32, text: String) {
        let at_s = self.seconds(at);
        self.library.notices.push(NoticeEvent { at_s, id, text });
    }

    pub fn haptics(&mut self, at: i64, h: &Haptics) {
        let mut problems = Vec::new();
        if h.hand > 1 {
            problems.push(format!("hand {}", h.hand));
        }
        if !(0.0..=1.0).contains(&h.amplitude) {
            problems.push(format!("amplitude {}", h.amplitude));
        }
        if h.duration_ns < 0 {
            problems.push(format!("duration {} ns", h.duration_ns));
        }
        if !(h.frequency.is_finite() && h.frequency >= 0.0) {
            problems.push(format!("frequency {}", h.frequency));
        }
        if !problems.is_empty() {
            self.error(at, format!("haptics with {}", problems.join(", ")));
        }
        self.haptics.push(HapticsEvent {
            at_s: self.seconds(at),
            hand: h.hand,
            amplitude: h.amplitude,
            duration_ms: h.duration_ns as f64 / 1e6,
            frequency: h.frequency,
        });
    }

    pub fn audio_start(&mut self, at: i64, format: AudioFormat) {
        let mut findings = Vec::new();
        self.audio.start(self.seconds(at), format, &mut findings);
        self.note(at, findings);
    }

    pub fn audio_packet(&mut self, at: i64, at_client: ClientTime, packet: &AudioPacket) {
        let mut findings = Vec::new();
        self.audio.packet(at_client, packet, &mut findings);
        self.note(at, findings);
    }

    pub fn audio_stop(&mut self, at: i64, stream: u16) {
        let mut findings = Vec::new();
        self.audio.stop(self.seconds(at), stream, &mut findings);
        self.note(at, findings);
    }

    pub fn ping(&mut self, turnaround_ns: i64) {
        self.pings += 1;
        self.ping_turnarounds.push(turnaround_ns as f64 / 1e3);
    }

    pub fn tracking_sent(&mut self) {
        self.tracking_sent += 1;
    }

    pub fn client_stats_sent(&mut self) {
        self.client_stats_sent += 1;
    }

    pub fn action(&mut self, at: i64, action: String) {
        let at_s = self.seconds(at);
        self.actions.push(ActionEvent { at_s, action });
    }

    pub fn unknown_skipped(&mut self, count: u64) {
        self.unknown_skipped += count;
    }

    /// The session as it ends: a media unit still arriving never came whole.
    pub fn finish(&mut self, now: i64) -> Report {
        self.abandon(now, |_| true);
        self.report(now)
    }

    /// The session so far.
    pub fn report(&self, now: i64) -> Report {
        Report {
            passed: self.errors.0 == 0,
            protocol_version: PROTOCOL_VERSION,
            port: self.port,
            duration_s: self.seconds(now),
            profile: ProfileReport::from(&self.profile),
            clock: self.clock,
            link: self.link.clone(),
            server_hellos: self.server_hellos.clone(),
            video: self.video.report(),
            keyframe_requests: self.keyframe_requests.clone(),
            stream_ended_at_s: self.stream_ended_at_s.clone(),
            haptics: self.haptics.clone(),
            audio: self.audio.report(),
            library: self.library.clone(),
            media: self.media.clone(),
            wifi_hosts: self.wifi_hosts.clone(),
            host_system: self.host_system.clone(),
            tracking_sent: self.tracking_sent,
            client_stats_sent: self.client_stats_sent,
            clock_pings: PingReport {
                answered: self.pings,
                turnaround_us: Stats::of(&self.ping_turnarounds),
            },
            actions: self.actions.clone(),
            unknown_messages_skipped: self.unknown_skipped,
            error_count: self.errors.0,
            errors: self.errors.1.clone(),
            warning_count: self.warnings.0,
            warnings: self.warnings.1.clone(),
        }
    }
}

/// The width and height in a JPEG's first frame header, scanning its markers.
fn jpeg_size(jpeg: &[u8]) -> Option<(u16, u16)> {
    if jpeg.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut at = 2;
    loop {
        let marker = jpeg.get(at..at + 4)?;
        if marker[0] != 0xff {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([marker[2], marker[3]]));
        if matches!(marker[1], 0xc0..=0xc3) {
            let header = jpeg.get(at + 5..at + 9)?;
            let height = u16::from_be_bytes([header[0], header[1]]);
            let width = u16::from_be_bytes([header[2], header[3]]);
            return Some((width, height));
        }
        at += 2 + len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_use_nearest_rank_percentiles() {
        let values: Vec<f64> = (1..=100).map(f64::from).collect();
        let s = Stats::of(&values);
        assert_eq!(
            (s.count, s.min, s.p50, s.p95, s.p99, s.max),
            (100, 1.0, 50.0, 95.0, 99.0, 100.0)
        );
        assert!((s.mean - 50.5).abs() < 1e-12);
        assert!((s.stddev - 28.866_070_047_722_12).abs() < 1e-9);
        assert_eq!(Stats::of(&[]), Stats::default());
        assert_eq!(Stats::of(&[3.0]).p99, 3.0);
    }

    fn recorder() -> Recorder {
        Recorder::new(
            0,
            1,
            DeviceProfile::default(),
            ClockModel::default(),
            (0, 1),
        )
    }

    #[test]
    fn each_link_reports_the_system_its_own_computer_said() {
        let mut recorder = recorder();
        recorder.link_up(0);
        recorder.host(HostSystem::Linux);
        assert_eq!(recorder.report(1).host_system.as_deref(), Some("Linux"));
        recorder.link_down(2, "replugged".into(), true);
        recorder.link_up(3);
        assert_eq!(recorder.report(4).host_system, None, "not yet said");
        recorder.host(HostSystem::Windows);
        assert_eq!(recorder.report(5).host_system.as_deref(), Some("Windows"));
    }

    fn piece(session: u32, pts_us: i64, offset: u32, total: u32, len: usize) -> MediaFrame {
        MediaFrame {
            session,
            segment: 1,
            pts_us,
            keyframe: false,
            offset,
            total,
            data: vec![0; len],
        }
    }

    #[test]
    fn a_media_unit_is_counted_without_its_declared_size_and_timed_by_its_last_piece() {
        let mut recorder = recorder();
        recorder.media_frame(1_000_000_000, ClientTime(10), piece(1, 0, 0, u32::MAX, 4));
        recorder.media_frame(2_000_000_000, ClientTime(20), piece(1, 0, 4, u32::MAX, 4));
        recorder.media_frame(3_000_000_000, ClientTime(30), piece(1, 40, 0, 6, 2));
        recorder.media_frame(4_000_000_000, ClientTime(40), piece(1, 40, 2, 6, 4));
        let report = recorder.finish(5_000_000_000);
        let frame = &report.media.frames[0];
        assert_eq!(
            (frame.at_s, frame.at_client_ns, frame.bytes, frame.pieces),
            (4.0, 40, 6, 2)
        );
        assert_eq!(
            report.errors,
            ["3.000 s: a media unit at 0 µs stopped after 8 of 4294967295 bytes"]
        );
    }

    #[test]
    fn a_media_unit_cut_short_is_an_error_however_it_ends() {
        let mut recorder = recorder();
        recorder.media_frame(0, ClientTime(0), piece(1, 0, 0, 10, 4));
        recorder.media_ended(1_000_000_000, 2, String::new());
        assert!(recorder.report(0).passed, "another session's end");
        recorder.media_ended(1_000_000_000, 1, String::new());
        recorder.media_frame(0, ClientTime(0), piece(1, 40, 0, 10, 4));
        recorder.media_started(2_000_000_000, MediaStarted::default());
        recorder.media_frame(0, ClientTime(0), piece(2, 0, 0, 10, 4));
        let report = recorder.finish(3_000_000_000);
        assert_eq!(report.error_count, 3, "{:?}", report.errors);
    }

    #[test]
    fn a_picture_carries_a_jpeg_or_a_note() {
        let jpeg = vec![0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 2, 0, 3, 1, 1, 0x11, 0];
        let picture = |jpeg: &[u8], note: &str| MediaPicture {
            request: 1,
            jpeg: jpeg.to_vec(),
            note: note.into(),
        };
        let mut recorder = recorder();
        recorder.media_picture(0, picture(&jpeg, ""));
        recorder.media_picture(0, picture(&[], "no picture"));
        assert!(recorder.report(0).passed, "{:?}", recorder.report(0).errors);
        assert_eq!(recorder.report(0).media.pictures[0].size, Some((3, 2)));
        recorder.media_picture(0, picture(&[], ""));
        recorder.media_picture(0, picture(&jpeg, "too big"));
        recorder.media_picture(0, picture(&[1, 2], ""));
        assert_eq!(recorder.report(0).error_count, 3);
    }

    #[test]
    fn findings_are_counted_beyond_the_listed_ones() {
        let mut recorder = Recorder::new(
            0,
            1,
            DeviceProfile::default(),
            ClockModel::default(),
            (0, 1),
        );
        for i in 0..(LISTED as i64 + 5) {
            recorder.error(i * 1_000_000, format!("error {i}"));
        }
        let report = recorder.report(1_000_000_000);
        assert_eq!(report.error_count, LISTED as u64 + 5);
        assert_eq!(report.errors.len(), LISTED);
        assert_eq!(report.errors[1], "0.001 s: error 1");
        assert!(!report.passed);
    }
}
