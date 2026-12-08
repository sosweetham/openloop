//! One playback (docs/ARCHITECTURE.md § Media): a movie, or a song and then the rest of its
//! folder's, read by `ffmpeg` and sent to the headset at the pace it is seen and heard. Each
//! start and seek is a segment: an `ffmpeg` run from that position whose Matroska output a thread
//! of its own reads. Pausing only stops reading, which holds `ffmpeg` where it is, so resuming
//! loses nothing; each track is a playback session of its own.

use std::collections::VecDeque;
use std::io::BufReader;
use std::os::fd::OwnedFd;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use openloop_protocol::{
    AudioFormat, AudioHeader, AudioMix, ClientTime, DeviceProfile, EXTERNAL_TRACK_BASE,
    MAX_AUDIO_FRAMES, MAX_MEDIA_CHUNK, MediaClock, MediaControl, MediaCue, MediaFrameHeader,
    MediaHealth, MediaKind, MediaPrefs, MediaStarted, MediaTracks, MediaVideo, MediaVideoFormat,
    Message, NO_TRACK, QualityReason, Resolution, TrackChoice, VideoCodec, VideoColor,
    VideoDecoder, VideoInfo, hdr, track_flag,
};
use openloop_stream::Headset;
use openloop_stream::link::Route;
use openloop_stream::time::now_ns;

use super::PlayerInput;
use super::mkv::{self, Block, Item, Track, TrackKind};
use super::nal;
use super::pgs::{self, Picture};
use super::places::{self, Allowed, Places, kind_of};
use super::probe::{self, Probe, VideoStream};
use super::quality::{self, Auto, Sample};
use super::sidecar::{self, Loaded, Sidecar};
use super::srt::{self, Cue};
use super::tools::{self, Encoder, Tools, gpu_rate};
use super::tracks::{self, TrackInfo};
use super::vobsub;
use crate::log;

/// Sound goes this far ahead of when it is heard: room for the link, and little enough that a
/// pause or a seek is heard soon.
const AUDIO_LEAD_US: i64 = 150_000;
/// Pictures go this far ahead of when they are seen, so the headset has decoded them in time.
const VIDEO_LEAD_US: i64 = 500_000;
/// Read this far past the pictures' lead.
const READ_SLACK_US: i64 = 200_000;
/// A converting `ffmpeg` writes sound up to about a second and a quarter before the pictures of
/// its time (its video chain is deep; the sound's is not), so reading follows the pictures and
/// sound and subtitles wait in the pacer: at most this far ahead of the clock.
const MOST_READ_AHEAD_US: i64 = 3_000_000;
/// From the first block at a segment's position to when it is seen: the first pictures' trip.
const PREROLL_US: i64 = 400_000;
/// Pictures before a segment's position, from its keyframe, are decoded but not shown: a share
/// of their length more is allowed for that, up to [`MAX_RUN_UP_US`].
const RUN_UP_SHARE: i64 = 4;
const MAX_RUN_UP_US: i64 = 1_500_000;
/// A segment whose pictures have gone this long since its first with no unit a decoder can start
/// at takes the file's own keyframes: some encoders give periodic I pictures with no recovery
/// point SEI and no IDR after the first.
const NO_RANDOM_ACCESS_US: i64 = 2_000_000;
const RESUME_PREROLL_US: i64 = 250_000;
/// A converted stream starts exactly at its position, with no run-up to decode, into a decoder
/// the headset made when the movie was announced: less to wait for than a copy.
const CONVERTED_PREROLL_US: i64 = 250_000;
/// A running clock is repeated this often, mapped with the latest clock estimate.
const CLOCK_EVERY_NS: i64 = 1_000_000_000;
/// Blocks the reader holds ahead of the pacer.
const READ_AHEAD: usize = 64;
/// The longest the pacer waits between looks at the reader while it waits for `ffmpeg`.
const POLL: Duration = Duration::from_millis(5);
/// The longest it waits otherwise; a control wakes it sooner.
const IDLE_US: i64 = 100_000;
/// `ffmpeg` has this long to write its first block, a drive's spin-up included.
const FIRST_BLOCK_WITHIN_NS: i64 = 20_000_000_000;
/// "Previous" this far into a track starts the track again.
const RESTART_PREVIOUS_US: i64 = 3_000_000;
/// Tracks in a row that may fail before a folder's playback gives up.
const MAX_FAILED_TRACKS: usize = 3;
/// A picture of unknown length is taken to last this long.
const FRAME_US: i64 = 40_000;
/// A subtitle of unknown length shows this long.
const CUE_US: i64 = 3_000_000;
/// Media sound streams take ids from here, clear of the apps'.
const MEDIA_STREAMS: u16 = 0x8000;
/// How long a playback waits for the headset's clock to be mapped.
const CLOCK_SYNC_WITHIN: Duration = Duration::from_secs(3);
/// `ffmpeg` keeps at most this much of one stream waiting for another; its default, ten
/// seconds, holds a movie with sparse subtitles back that long.
const INTERLEAVE_US: &str = "300000";

/// What every playback shares with the media service.
pub struct Context {
    pub headset: Arc<Headset>,
    pub places: Places,
    pub tools: Tools,
    /// The playback allowed to send, 0 for none; any other is on its way out. The apps' sound
    /// waits while it is set.
    pub current: Arc<AtomicU32>,
    sessions: AtomicU32,
    streams: AtomicU16,
}

impl Context {
    pub fn new(
        headset: Arc<Headset>,
        places: Places,
        tools: Tools,
        current: Arc<AtomicU32>,
    ) -> Self {
        Context {
            headset,
            places,
            tools,
            current,
            sessions: AtomicU32::new(0),
            streams: AtomicU16::new(0),
        }
    }

    /// A new playback number, now the current one.
    pub fn begin(&self) -> u32 {
        let session = self.next_session();
        self.current.store(session, Ordering::Release);
        session
    }

    /// No playback is current; any that runs stops without another word.
    pub fn silence(&self) {
        self.current.store(0, Ordering::Release);
    }

    fn next_session(&self) -> u32 {
        loop {
            let session = self.sessions.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
            if session != 0 {
                return session;
            }
        }
    }

    /// The next track's number, if `session` is still current.
    fn follow(&self, session: u32) -> Option<u32> {
        let next = self.next_session();
        self.current
            .compare_exchange(session, next, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| next)
    }

    pub fn is_current(&self, session: u32) -> bool {
        self.current.load(Ordering::Acquire) == session
    }

    fn next_stream(&self) -> u16 {
        MEDIA_STREAMS | (self.streams.fetch_add(1, Ordering::Relaxed) & !MEDIA_STREAMS)
    }

    /// Tells the headset `session` is over and lets the apps' sound back, unless a newer one
    /// took over.
    pub fn end(&self, session: u32, note: &str) {
        if self.is_current(session) {
            self.headset.send(&Message::MediaEnded {
                session,
                note: note.to_owned(),
            });
            let _ = self
                .current
                .compare_exchange(session, 0, Ordering::AcqRel, Ordering::Acquire);
        }
    }
}

/// Plays `path` from `start_ms` as playback `session`, as the wearer's `prefs` ask, on a thread
/// of its own; the controls and choices go to the returned sender. Dropping it stops the
/// playback.
pub fn start(
    ctx: Arc<Context>,
    session: u32,
    path: Allowed,
    start_ms: u64,
    prefs: MediaPrefs,
) -> Sender<PlayerInput> {
    let (controls, receiver) = mpsc::channel();
    let player = Arc::clone(&ctx);
    let spawned = thread::Builder::new()
        .name("openloopd-player".into())
        .spawn(move || run(&player, session, path, start_ms, &prefs, &receiver));
    if let Err(e) = spawned {
        log!("cannot start a media player: {e}");
        ctx.end(session, &format!("The player could not start: {e}"));
    }
    controls
}

/// How a track ended.
#[derive(Debug, PartialEq)]
enum End {
    Finished,
    Next,
    Previous,
    Stopped,
    /// A newer playback took over, or the link went: nothing more is said.
    Superseded,
    Failed(String),
}

fn run(
    ctx: &Context,
    mut session: u32,
    first: Allowed,
    start_ms: u64,
    prefs: &MediaPrefs,
    controls: &Receiver<PlayerInput>,
) {
    let kind = kind_of(&first.text());
    let songs = kind == Some(MediaKind::Audio);
    let (list, mut at) = playlist(&ctx.places, &first, kind);
    let mut start_us = i64::try_from(start_ms)
        .unwrap_or(i64::MAX / 1000)
        .saturating_mul(1000);
    let mut failures = 0;
    loop {
        let track = if songs {
            (index_u16(at + 1), index_u16(list.len()))
        } else {
            (0, 0)
        };
        let end = match ctx.places.resolve(&list[at]) {
            Ok(path) => Playback {
                ctx,
                session,
                controls,
                prefs,
                number: track,
            }
            .play(&path, start_us),
            Err(e) => End::Failed(e),
        };
        if !ctx.is_current(session) {
            return;
        }
        let step: isize = match end {
            End::Superseded => return,
            End::Stopped => return ctx.end(session, ""),
            End::Finished if !songs => return ctx.end(session, ""),
            End::Failed(note) => {
                failures += 1;
                if !songs || failures >= MAX_FAILED_TRACKS || at + 1 >= list.len() {
                    return ctx.end(session, &note);
                }
                log!("media: skipping {}: {note}", list[at]);
                1
            }
            End::Finished | End::Next => {
                failures = 0;
                1
            }
            End::Previous => {
                failures = 0;
                -1
            }
        };
        let next = at as isize + step;
        if next >= list.len() as isize {
            return ctx.end(session, "");
        }
        at = next.max(0) as usize;
        start_us = 0;
        session = match ctx.follow(session) {
            Some(next) => next,
            None => return,
        };
    }
}

fn index_u16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// The media of `first`'s kind in its folder, in the order the folder lists them, and where
/// `first` is among them.
fn playlist(places: &Places, first: &Allowed, kind: Option<MediaKind>) -> (Vec<String>, usize) {
    let alone = || (vec![first.text()], 0);
    let Some(dir) = first
        .path
        .parent()
        .and_then(|p| places.resolve(&p.to_string_lossy()).ok())
    else {
        return alone();
    };
    let Ok(names) = places.names_in(&dir) else {
        return alone();
    };
    let list: Vec<String> = names
        .iter()
        .filter(|n| kind_of(n) == kind)
        .map(|n| dir.path.join(n).to_string_lossy().into_owned())
        .collect();
    match list.iter().position(|p| *p == first.text()) {
        Some(at) => (list, at),
        None => alone(),
    }
}

/// What the headset takes, from its profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caps {
    pub hevc: bool,
    pub decoders: Vec<VideoDecoder>,
    /// [`openloop_protocol::hdr`] flags.
    pub hdr: u8,
    /// The rate and channels the headset plays.
    pub output: Option<(u32, u8)>,
}

impl Caps {
    pub fn of(profile: &DeviceProfile) -> Self {
        let channels = profile
            .audio_channels
            .min(openloop_protocol::MAX_AUDIO_CHANNELS);
        Self {
            hevc: profile.supports_hevc,
            decoders: profile.video_decoders.clone(),
            hdr: profile.hdr,
            output: (profile.audio_sample_rate > 0 && channels > 0)
                .then_some((profile.audio_sample_rate, channels)),
        }
    }

    /// The headset decodes `video` as it is: by its list of decoders, or for a client that sends
    /// none, by [`VideoStream::decodable`] and whether it takes HEVC.
    fn decodes(&self, video: &VideoStream) -> bool {
        if !video.decodable() {
            return false;
        }
        let codec = match video.codec.as_str() {
            "h264" => VideoCodec::H264,
            _ => VideoCodec::Hevc,
        };
        if self.decoders.is_empty() {
            return self.hevc || codec != VideoCodec::Hevc;
        }
        let ten_bit = video.pix_fmt.contains("10");
        let pixel_rate = f64::from(video.width) * f64::from(video.height) * video.fps();
        self.decoders.iter().any(|d| {
            d.codec == codec
                && (d.ten_bit || !ten_bit)
                && video.width <= d.max_width
                && video.height <= d.max_height
                && (d.max_pixel_rate == 0 || pixel_rate <= d.max_pixel_rate as f64)
                && (d.max_kbps == 0 || u64::from(video.kbps) * 3 / 2 <= u64::from(d.max_kbps))
        })
    }

    /// The headset shows `video`'s light as it was meant: SDR, or HDR it tone-maps itself.
    fn shows(&self, video: &VideoStream) -> bool {
        match video.transfer.as_str() {
            "smpte2084" => self.hdr & hdr::PQ != 0,
            "arib-std-b67" => self.hdr & hdr::HLG != 0,
            _ => true,
        }
    }

    /// The headset tone-maps `video`'s HDR and decodes HEVC Main 10, so a conversion can keep
    /// it.
    fn keeps_hdr(&self, video: &VideoStream) -> bool {
        video.hdr()
            && self.shows(video)
            && self.hevc
            && (self.decoders.is_empty()
                || self
                    .decoders
                    .iter()
                    .any(|d| d.codec == VideoCodec::Hevc && d.ten_bit))
    }
}

/// The quality a plan is made for: the rung, and why it is that one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QualityPlan {
    /// [`Resolution::Original`] or a rung's.
    pub rung: Resolution,
    /// 0: no cap.
    pub max_kbps: u32,
    pub reason: QualityReason,
}

impl Default for QualityPlan {
    fn default() -> Self {
        Self {
            rung: Resolution::Original,
            max_kbps: 0,
            reason: QualityReason::Chosen,
        }
    }
}

/// What `ffmpeg` is to read and write for a track.
#[derive(Clone, Debug, PartialEq)]
struct Plan {
    video: Option<(usize, Video)>,
    audio: Option<AudioPlan>,
    subtitle: Option<SubtitlePlan>,
    interlaced: bool,
    width: u32,
    choice: Choice,
    /// The pictures carry Dolby Vision, whose units are taken out of a copy.
    dolby_vision: bool,
    /// HEVC whose units carry HDR10+ metadata, which a conversion keeping HDR takes along.
    hdr10plus: bool,
    /// HLG, which a conversion keeping HDR keeps.
    hlg: bool,
    /// The pictures are HDR, which VA-API tone-maps on its own filter where VideoToolbox's
    /// scaler does it in passing.
    hdr: bool,
    /// The GPU's encoder can tone-map the pictures into SDR BT.709 ([`tone_maps`]).
    tone_maps: bool,
    /// The GPU's encoder the plan was made for, which converts for [`Video::ToneMapped`] and
    /// [`Video::Hdr`].
    encoder: Option<Encoder>,
    quality: QualityPlan,
}

/// The tracks the wearer chose, as the plan plays them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Choice {
    chosen: TrackChoice,
}

/// The sound stream, and the rate and channels the headset plays.
#[derive(Clone, Debug, PartialEq)]
struct AudioPlan {
    index: usize,
    rate: u32,
    channels: u8,
    /// The stream's own codec, channel count and layout, as `ffprobe` names them.
    codec: String,
    source_channels: u8,
    layout: String,
    mix: AudioMix,
    downmix: Downmix,
}

/// How a stream with more channels than the headset plays is mixed down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Downmix {
    /// By the decoder, as the stream's makers mixed it: TrueHD's own stereo, (E-)AC-3's and
    /// DTS's mix levels.
    Authored,
    /// By our own matrix.
    Matrix,
}

/// Codecs whose decoders mix down to stereo as their streams say.
const AUTHORED_DOWNMIX: &[&str] = &["truehd", "mlp", "ac3", "eac3", "dts"];
/// Codecs whose decoders compress the loud parts unless told not to.
const DRC: &[&str] = &["ac3", "eac3"];

#[derive(Clone, Copy, Debug, PartialEq)]
struct SubtitlePlan {
    index: usize,
    bitmap: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Video {
    Copy,
    Hardware(Encoder),
    /// Decoded, tone-mapped to SDR BT.709 when HDR, scaled and encoded as H.264, all on the GPU
    /// (VideoToolbox or VA-API); if that fails, copied when the headset decodes it (shown washed
    /// out when HDR), else [`Video::Software`].
    ToneMapped {
        copyable: bool,
    },
    /// Decoded, scaled and encoded as HEVC Main 10 on the GPU, keeping HDR10 for the headset to
    /// tone-map; if that fails, what [`Plan::video`] chooses next: [`Video::ToneMapped`] where the
    /// GPU tone-maps the pictures, else a copy where the headset decodes them, else
    /// [`Video::Hardware`].
    Hdr {
        copyable: bool,
    },
    Software,
}

/// Whether `encoder` can convert `v` into SDR BT.709: VideoToolbox tone-maps whatever HDR it is
/// given, VA-API only PQ with a mastering display's light to map from.
fn tone_maps(encoder: &Encoder, v: &VideoStream) -> bool {
    match encoder {
        Encoder::VideoToolbox => true,
        Encoder::Vaapi { .. } => !v.hdr() || (v.pq() && v.mastering.is_some()),
    }
}

/// Movies converted on the CPU are made no wider than this, which it can encode in time.
const SOFTWARE_WIDTH: u32 = 1920;
/// Nor on the GPU wider than this, the most H.264 decoders take.
const HARDWARE_WIDTH: u32 = 3840;

impl Plan {
    fn new(
        probe: &Probe,
        choice: &TrackChoice,
        caps: &Caps,
        encoder: Option<&Encoder>,
        quality: QualityPlan,
    ) -> Plan {
        let video = probe
            .video
            .as_ref()
            .map(|v| (v.index, Self::video(v, caps, encoder, quality)));
        let movie = probe.video.is_some();
        let embedded = |id: u32| {
            (id < EXTERNAL_TRACK_BASE)
                .then(|| probe.tracks.iter().find(|t| t.track.id == id))
                .flatten()
                .filter(|t| t.track.flags & track_flag::UNSUPPORTED == 0)
        };
        // A song plays the file's own sound; a movie the chosen track, else the file's.
        let track = movie.then(|| embedded(choice.audio)).flatten().or_else(|| {
            let index = u32::try_from(probe.audio?).ok()?;
            probe.tracks.iter().find(|t| t.track.id == index)
        });
        let audio = caps.output.and_then(|(rate, channels)| {
            let index = match track {
                Some(t) => t.track.id as usize,
                None => probe.audio?,
            };
            Some(AudioPlan {
                index,
                rate,
                channels,
                codec: track.map_or_else(String::new, |t| t.track.codec.clone()),
                source_channels: track.map_or(0, |t| t.track.channels),
                layout: track.map_or_else(String::new, |t| t.track.layout.clone()),
                mix: choice.mix,
                downmix: Downmix::Authored,
            })
        });
        let subtitle = movie
            .then(|| embedded(choice.subtitle))
            .flatten()
            .filter(|t| t.track.kind == openloop_protocol::TrackKind::Subtitle)
            .map(|t| SubtitlePlan {
                index: t.track.id as usize,
                bitmap: t.track.flags & track_flag::BITMAP != 0,
            });
        Plan {
            video,
            audio,
            subtitle,
            interlaced: probe.video.as_ref().is_some_and(|v| v.interlaced),
            width: probe.video.as_ref().map_or(0, |v| v.width),
            choice: Choice { chosen: *choice },
            dolby_vision: probe
                .video
                .as_ref()
                .is_some_and(|v| v.codec == "hevc" && v.dovi_profile.is_some()),
            hdr10plus: probe
                .video
                .as_ref()
                .is_some_and(|v| v.codec == "hevc" && v.hdr10plus),
            hlg: probe
                .video
                .as_ref()
                .is_some_and(|v| v.transfer == "arib-std-b67"),
            hdr: probe.video.as_ref().is_some_and(VideoStream::hdr),
            tone_maps: encoder
                .zip(probe.video.as_ref())
                .is_some_and(|(encoder, v)| tone_maps(encoder, v)),
            encoder: encoder.cloned(),
            quality,
        }
    }

    /// The file's own pictures go when the rung is theirs, the headset decodes and shows them,
    /// they are no Dolby Vision profile 5 (whose base layer is IPT, no HDR10) and fit the rate
    /// cap; else the GPU converts them, keeping HDR where the headset tone-maps it and the GPU
    /// encodes HEVC Main 10.
    fn video(
        v: &VideoStream,
        caps: &Caps,
        encoder: Option<&Encoder>,
        quality: QualityPlan,
    ) -> Video {
        let decodes = caps.decodes(v);
        let copyable = decodes && v.dovi_profile != Some(5);
        let within_cap = quality.max_kbps == 0 || v.kbps <= quality.max_kbps;
        let original = quality.rung == Resolution::Original;
        if original && copyable && caps.shows(v) && within_cap {
            return Video::Copy;
        }
        match encoder {
            Some(encoder) if encoder.keeps_hdr() && caps.keeps_hdr(v) => Video::Hdr { copyable },
            Some(encoder) if tone_maps(encoder, v) && (v.hdr() || !original || !within_cap) => {
                Video::ToneMapped { copyable }
            }
            _ if copyable => Video::Copy,
            Some(encoder) => Video::Hardware(encoder.clone()),
            None => Video::Software,
        }
    }

    /// How wide a conversion makes the pictures: the rung's width, or the file's own up to what
    /// the encoder takes.
    fn target_width(&self, widest: u32) -> u32 {
        let rung = quality::width(self.quality.rung)
            .unwrap_or(widest)
            .min(widest);
        self.width.min(rung)
    }

    /// The rate a GPU conversion is made at: the rung's, at most the cap, or for the file's own
    /// size what [`gpu_rate`] gives it.
    fn rate_args(&self, width: u32, hevc: bool) -> Vec<String> {
        let Some(kbps) = self.rung_kbps(hevc) else {
            return gpu_rate(width).map(str::to_owned).to_vec();
        };
        [
            "-b:v".to_owned(),
            format!("{kbps}k"),
            "-maxrate".to_owned(),
            format!("{}k", kbps * 3 / 2),
            "-bufsize".to_owned(),
            format!("{}k", kbps * 2),
        ]
        .to_vec()
    }

    /// A rung's rate, or the cap's; `None` for a conversion at the file's own size.
    fn rung_kbps(&self, hevc: bool) -> Option<u32> {
        match (self.quality.rung, self.quality.max_kbps) {
            (Resolution::Original, 0) => None,
            (Resolution::Original, cap) => Some(quality::rate_kbps(Resolution::P2160, hevc, cap)),
            (rung, cap) => Some(quality::rate_kbps(rung, hevc, cap)),
        }
    }

    /// What the headset is told of the pictures this plan sends of `video`.
    fn video_info(&self, video: &VideoStream) -> VideoInfo {
        let (transcoded, kbps) = match &self.video {
            Some((_, Video::Copy)) | None => (false, video.kbps),
            Some((_, how)) => {
                let wide = self.target_width(HARDWARE_WIDTH) > 1920;
                let kbps = self
                    .rung_kbps(matches!(how, Video::Hdr { .. }))
                    .unwrap_or(if wide { 40_000 } else { 20_000 });
                (true, kbps)
            }
        };
        let hdr_kept = matches!(self.video, Some((_, Video::Copy | Video::Hdr { .. })));
        let mut info = VideoInfo {
            frame_rate: video.frame_rate,
            color: video.color,
            mastering: video.mastering,
            max_cll: video.cll.0,
            max_fall: video.cll.1,
            hdr10plus: video.hdr10plus && (!transcoded || self.carries_hdr10plus()),
            transcoded,
            rung: if transcoded {
                match self.quality.rung {
                    Resolution::Original => Resolution::P2160,
                    rung => rung,
                }
            } else {
                Resolution::Original
            },
            kbps,
            reason: self.quality.reason,
        };
        if transcoded && !hdr_kept {
            info.color = VideoColor {
                primaries: 1,
                transfer: 1,
                matrix: 1,
                full_range: false,
                bit_depth: 8,
            };
            info.mastering = None;
            (info.max_cll, info.max_fall) = (0, 0);
        } else if matches!(self.video, Some((_, Video::Hdr { .. }))) {
            info.color.bit_depth = 10;
            info.color.full_range = false;
        }
        info
    }

    /// What becomes of `video` on its way to the headset, for the log: a report of artefacts
    /// starts from whether the headset decoded the file's own pictures or ours.
    fn describe(&self, video: &VideoStream) -> String {
        let mut light = String::new();
        if video.hdr() {
            light.push_str(" HDR");
        }
        if video.hdr10plus {
            light.push_str(" HDR10+");
        }
        match video.dovi_profile {
            Some(0) => light.push_str(" DV"),
            Some(profile) => light.push_str(&format!(" DV{profile}")),
            None => {}
        }
        let source = format!(
            "{} {} {} {}x{}{}{}",
            video.codec,
            video.profile,
            video.pix_fmt,
            video.width,
            video.height,
            if video.interlaced { " interlaced" } else { "" },
            light
        );
        let width = self.target_width(HARDWARE_WIDTH);
        let gpu = self.encoder.as_ref().map_or("the GPU", Encoder::name);
        let how = match &self.video {
            Some((_, Video::Copy)) => {
                let mut how = "sent as it is".to_owned();
                if self.dolby_vision {
                    how.push_str(" (RPU stripped)");
                }
                if video.hdr() {
                    how.push_str(", tone-mapped on the headset");
                }
                how
            }
            Some((_, Video::Hardware(encoder))) => {
                format!("converted to H.264 with {}", encoder.name())
            }
            Some((_, Video::ToneMapped { .. })) if video.hdr() => {
                format!("tone-mapped to SDR H.264 {width} wide with {gpu}")
            }
            Some((_, Video::ToneMapped { .. })) => {
                format!("converted to H.264 {width} wide with {gpu}")
            }
            Some((_, Video::Hdr { .. })) => format!(
                "converted to HEVC Main 10 HDR {width} wide with {gpu}, tone-mapped on the headset"
            ),
            Some((_, Video::Software)) => "converted to H.264 with libx264".to_owned(),
            None => "not sent".to_owned(),
        };
        format!("{source}, {how}")
    }

    /// The sound and subtitles, for the log.
    fn describe_tracks(&self) -> String {
        let sound = match &self.audio {
            Some(a) if self.mixes_down() => format!(
                "sound {} {} {}, {:?} mix {}",
                a.index,
                a.codec,
                a.layout,
                a.mix,
                match a.downmix {
                    Downmix::Authored => "as authored",
                    Downmix::Matrix => "by matrix",
                }
            ),
            Some(a) => format!("sound {} {} {}", a.index, a.codec, a.layout),
            None => "no sound".to_owned(),
        };
        let subtitles = match self.subtitle {
            Some(s) if s.bitmap => format!("picture subtitles {}", s.index),
            Some(s) => format!("text subtitles {}", s.index),
            None => "no subtitles in the file's output".to_owned(),
        };
        format!("{sound}; {subtitles}")
    }

    /// The plan to try after `ffmpeg` failed before writing anything, or wrote sound it was not
    /// meant to: the matrix for a mixdown, then without subtitles, then encoding on the CPU;
    /// `None` when nothing is left to drop.
    fn fallback(&self) -> Option<Plan> {
        let mut next = self.clone();
        if let Some(audio) = next.audio.as_mut()
            && self.authored()
        {
            audio.downmix = Downmix::Matrix;
            return Some(next);
        }
        if next.subtitle.take().is_some() {
            return Some(next);
        }
        match &mut next.video {
            Some((_, how @ Video::Hardware(_))) => *how = Video::Software,
            Some((_, how @ Video::Hdr { .. })) => {
                let Video::Hdr { copyable } = *how else {
                    unreachable!()
                };
                // As `video` chooses without keeping HDR: VA-API maps no HLG, nor PQ without a
                // mastering display's light, so those go as they are to the headset showing them.
                *how = match &self.encoder {
                    _ if self.tone_maps => Video::ToneMapped { copyable },
                    _ if copyable => Video::Copy,
                    Some(encoder) => Video::Hardware(encoder.clone()),
                    None => Video::Software,
                };
            }
            Some((_, how @ Video::ToneMapped { copyable: true })) => *how = Video::Copy,
            Some((_, how @ Video::ToneMapped { copyable: false })) => *how = Video::Software,
            _ => return None,
        }
        Some(next)
    }

    /// The sound has more channels than the headset plays.
    fn mixes_down(&self) -> bool {
        self.audio
            .as_ref()
            .is_some_and(|a| a.source_channels > a.channels)
    }

    /// A conversion that keeps HDR, with the file's HDR10+ SEI copied alongside it on a second
    /// video track for [`Pacer::block`] to put back into its units: the GPU's encoders drop them.
    fn carries_hdr10plus(&self) -> bool {
        self.hdr10plus && matches!(self.video, Some((_, Video::Hdr { .. })))
    }

    /// The decoder mixes the sound down to stereo itself.
    fn authored(&self) -> bool {
        self.mixes_down()
            && self.audio.as_ref().is_some_and(|a| {
                a.downmix == Downmix::Authored
                    && a.mix == AudioMix::Standard
                    && a.channels == 2
                    && AUTHORED_DOWNMIX.contains(&a.codec.as_str())
            })
    }

    fn command(&self, tools: &Tools, position_us: i64) -> Command {
        let mut command = tools.ffmpeg();
        let (video_input, video_output) = self.video_args();
        let (audio_input, audio_output) = self.audio_args();
        command.args(video_input);
        command.args(audio_input);
        if position_us > 0 {
            command.args(["-ss", &seconds(position_us)]);
        }
        // Timestamps stay the file's own, so every block's time says where in the file it is.
        command.args(["-copyts", "-protocol_whitelist", "fd", "-i", "fd:"]);
        let streams = [
            self.video.as_ref().map(|(i, _)| *i),
            self.audio.as_ref().map(|a| a.index),
            self.subtitle.map(|s| s.index),
        ];
        for index in streams.into_iter().flatten() {
            command.args(["-map", &format!("0:{index}")]);
        }
        if self.carries_hdr10plus()
            && let Some((index, _)) = self.video
        {
            command.args(["-map", &format!("0:{index}")]);
        }
        command.args(video_output);
        command.args(audio_output);
        command.args(self.subtitle_args());
        command.args([
            "-max_interleave_delta",
            INTERLEAVE_US,
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-f",
            "matroska",
            "-",
        ]);
        command
    }

    /// The video's options before the input and after it.
    fn video_args(&self) -> (Vec<String>, Vec<String>) {
        let mut input = Vec::new();
        let mut output: Vec<String> = Vec::new();
        let mut out = |args: &[&str]| output.extend(args.iter().map(|a| (*a).to_owned()));
        match &self.video {
            Some((_, Video::Copy)) => {
                out(&["-c:v", "copy"]);
                if self.dolby_vision {
                    // The RPUs (and a profile 7 enhancement layer) out, leaving HDR10 and its
                    // HDR10+ SEI; `nal::strip_dolby_vision` catches what an older ffmpeg leaves.
                    out(&["-bsf:v", "dovi_rpu=strip=1,filter_units=remove_types=62|63"]);
                }
            }
            Some((_, Video::Hardware(encoder))) => {
                let mut device = Command::new("");
                encoder.device_args(&mut device);
                input.extend(device.get_args().map(|a| a.to_string_lossy().into_owned()));
                let width = self.target_width(HARDWARE_WIDTH);
                output.extend(encoder.encode_args(&self.filters(width), width));
                output.extend(["-g".to_owned(), "48".to_owned()]);
            }
            Some((_, how @ (Video::ToneMapped { .. } | Video::Hdr { .. }))) => {
                // The frames stay on the GPU: deinterlaced and converted there, then encoded.
                let hdr = matches!(how, Video::Hdr { .. });
                let width = self.target_width(HARDWARE_WIDTH);
                let size = if self.width > width {
                    format!("w={width}:h=-2")
                } else {
                    String::new()
                };
                let vaapi = match &self.encoder {
                    Some(encoder @ Encoder::Vaapi { .. }) => {
                        let mut device = Command::new("");
                        encoder.device_args(&mut device);
                        input.extend(device.get_args().map(|a| a.to_string_lossy().into_owned()));
                        true
                    }
                    _ => false,
                };
                let (hwaccel, frames, filters, encoder) = if vaapi {
                    let encoder = if hdr { "hevc_vaapi" } else { "h264_vaapi" };
                    ("vaapi", "vaapi", self.vaapi_filters(hdr, &size), encoder)
                } else {
                    let encoder = if hdr {
                        "hevc_videotoolbox"
                    } else {
                        "h264_videotoolbox"
                    };
                    let filters = self.videotoolbox_filters(hdr, &size);
                    ("videotoolbox", "videotoolbox_vld", filters, encoder)
                };
                input.extend(
                    ["-hwaccel", hwaccel, "-hwaccel_output_format", frames].map(String::from),
                );
                // With the HDR10+ SEI's copy as a second video stream, the filters and the
                // encoder are the first one's alone.
                let carry = self.carries_hdr10plus();
                let (filter, codec) = if carry {
                    ("-filter:v:0", "-c:v:0")
                } else {
                    ("-vf", "-c:v")
                };
                if !filters.is_empty() {
                    out(&[filter, &filters.join(",")]);
                }
                if hdr {
                    out(&[codec, encoder, "-profile:v", "main10"]);
                } else {
                    out(&["-c:v", encoder]);
                }
                output.extend(self.rate_args(width, hdr));
                if !vaapi {
                    output.extend(["-realtime", "1"].map(str::to_owned));
                }
                output.extend(["-g", "48"].map(str::to_owned));
                // VA-API's frames are tagged by its filters: an encoder's own colour options
                // would ask the filters for a conversion they do not offer.
                if hdr && !vaapi {
                    let transfer = if self.hlg {
                        "arib-std-b67"
                    } else {
                        "smpte2084"
                    };
                    output.extend(
                        [
                            "-color_primaries",
                            "bt2020",
                            "-color_trc",
                            transfer,
                            "-colorspace",
                            "bt2020nc",
                        ]
                        .map(str::to_owned),
                    );
                }
                if carry {
                    output.extend(
                        ["-c:v:1", "copy", "-bsf:v:1", "filter_units=pass_types=39"]
                            .map(str::to_owned),
                    );
                }
            }
            Some((_, Video::Software)) => {
                let filters = self.filters(SOFTWARE_WIDTH);
                let filters = if filters.is_empty() {
                    "format=yuv420p".to_owned()
                } else {
                    format!("{filters},format=yuv420p")
                };
                out(&["-vf", &filters]);
                out(&[
                    "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-g", "48",
                ]);
            }
            None => {}
        }
        (input, output)
    }

    /// The sound's decoder options and its conversion to what the headset plays: mixed down,
    /// as its makers did where the stream carries that and the wearer wants the standard mix,
    /// else by a matrix that keeps speech at its level, and never with the decoder's
    /// compression or a level of its own: every track of a film comes out alike.
    fn audio_args(&self) -> (Vec<String>, Vec<String>) {
        let Some(a) = &self.audio else {
            return (Vec::new(), Vec::new());
        };
        let mut input = Vec::new();
        let specifier = |option: &str| format!("-{option}:{}", a.index);
        if DRC.contains(&a.codec.as_str()) {
            let scale = if a.mix == AudioMix::Night { "1" } else { "0" };
            input.extend([specifier("drc_scale"), scale.to_owned()]);
        }
        let pcm = ["-c:a".to_owned(), "pcm_s16le".to_owned()];
        let rate = a.rate.to_string();
        if !self.mixes_down() {
            let mut output = pcm.to_vec();
            output.extend([
                "-ar".to_owned(),
                rate,
                "-ac".to_owned(),
                a.channels.to_string(),
            ]);
            return (input, output);
        }
        let limiter = "alimiter=limit=0.891:attack=5:release=50:level=0";
        if self.authored() {
            input.extend([specifier("downmix"), "stereo".to_owned()]);
            let mut output = vec![
                "-af".to_owned(),
                format!(
                    "aformat=sample_fmts=flt,volume={}dB,{limiter},aresample={}",
                    authored_makeup_db(&a.codec),
                    a.rate
                ),
            ];
            output.extend(pcm);
            return (input, output);
        }
        let Some(pan) = matrix(&a.layout, a.mix) else {
            // A layout the matrix does not know: ffmpeg's own mixdown.
            let mut output = vec![
                "-af".to_owned(),
                format!("{limiter},aresample={}", a.rate),
                "-ac".to_owned(),
                a.channels.to_string(),
            ];
            output.extend(pcm);
            return (input, output);
        };
        let mut filters = vec!["aformat=sample_fmts=flt".to_owned(), pan];
        if a.channels == 1 {
            filters.push("pan=mono|FC=0.5*FL+0.5*FR".to_owned());
        }
        if a.mix == AudioMix::Night {
            filters.push(
                "acompressor=threshold=-24dB:ratio=3:attack=20:release=250:makeup=6dB".to_owned(),
            );
        }
        filters.push(limiter.to_owned());
        filters.push(format!("aresample={}", a.rate));
        let mut output = vec!["-af".to_owned(), filters.join(",")];
        output.extend(pcm);
        (input, output)
    }

    /// The subtitles' conversion: text to SubRip, pictures as they are for the Mac to decode.
    fn subtitle_args(&self) -> Vec<String> {
        match self.subtitle {
            Some(SubtitlePlan { bitmap: true, .. }) => vec!["-c:s".into(), "copy".into()],
            Some(_) => vec!["-c:s".into(), "srt".into()],
            None => Vec::new(),
        }
    }

    /// The CPU filters before an encoder: deinterlacing, and narrowing to `widest`.
    /// VideoToolbox's filters for a conversion `size` across (empty for the file's own): its
    /// scaler tone-maps to BT.709 in passing.
    fn videotoolbox_filters(&self, hdr: bool, size: &str) -> Vec<String> {
        let mut filters = Vec::new();
        if self.interlaced {
            filters.push("yadif_videotoolbox=mode=send_frame".to_owned());
        }
        if hdr {
            if !size.is_empty() {
                filters.push(format!("scale_vt={size}"));
            }
        } else {
            let sep = if size.is_empty() { "" } else { ":" };
            filters.push(format!(
                "scale_vt={size}{sep}color_matrix=bt709:color_primaries=bt709:\
                 color_transfer=bt709"
            ));
        }
        filters
    }

    /// VA-API's filters for a conversion `size` across (empty for the file's own). Frames the
    /// GPU decoded are already on it; those it cannot decode come from the CPU and are uploaded.
    /// HDR kept is tagged with the film's transfer; HDR10 is tone-mapped to BT.709 by
    /// `tonemap_vaapi`, from its mastering display's light; SDR is scaled into BT.709.
    fn vaapi_filters(&self, hdr: bool, size: &str) -> Vec<String> {
        let ten_bit = hdr || self.hdr;
        let mut filters = vec![
            if ten_bit {
                "format=p010|vaapi"
            } else {
                "format=nv12|vaapi"
            }
            .to_owned(),
            "hwupload".to_owned(),
        ];
        if self.interlaced {
            filters.push("deinterlace_vaapi".to_owned());
        }
        let sep = if size.is_empty() { "" } else { ":" };
        if hdr {
            if !size.is_empty() {
                filters.push(format!("scale_vaapi={size}"));
            }
            let transfer = if self.hlg {
                "arib-std-b67"
            } else {
                "smpte2084"
            };
            filters.push(format!(
                "setparams=color_primaries=bt2020:color_trc={transfer}:colorspace=bt2020nc"
            ));
        } else if self.hdr {
            filters.push("tonemap_vaapi=format=nv12:t=bt709:m=bt709:p=bt709".to_owned());
            filters.push(format!("scale_vaapi={size}{sep}out_range=limited"));
        } else {
            filters.push(format!(
                "scale_vaapi={size}{sep}format=nv12:out_color_matrix=bt709:\
                 out_color_primaries=bt709:out_color_transfer=bt709:out_range=limited"
            ));
        }
        filters
    }

    fn filters(&self, widest: u32) -> String {
        let mut filters = Vec::new();
        if self.interlaced {
            filters.push("bwdif=mode=send_frame".to_owned());
        }
        if self.width > widest {
            filters.push(format!("scale={widest}:-2"));
        }
        filters.join(",")
    }
}

/// Puts the file's HDR10+ SEI for the converted picture at `media_us`, from `seis`, into that
/// picture's `unit`. The copy's times and the converted pictures' can differ by Matroska's
/// rounding to the millisecond, and both come in decoding order; the copy comes first, as it
/// waits on no encoder.
fn carry_seis(seis: &mut VecDeque<(i64, Vec<u8>)>, unit: &mut Vec<u8>, media_us: i64) {
    const SAME_PICTURE_US: i64 = 2_000;
    const STALE_US: i64 = 2_000_000;
    seis.retain(|(at, _)| *at >= media_us - STALE_US);
    if let Some(at) = seis
        .iter()
        .position(|(at, _)| (at - media_us).abs() <= SAME_PICTURE_US)
        && let Some((_, found)) = seis.remove(at)
    {
        nal::insert_before_slices(unit, &found);
    }
}

/// What brings a decoder's own stereo up to the matrix's level. (E-)AC-3's decoder scales its
/// mix so the summed channels cannot clip (by 7.65 dB at the usual -3 dB centre and surround
/// levels), and a disc's TrueHD stereo is made the same way; DTS's barely. Measured over
/// 600-720 s of five UHD films' tracks (ITU-R BS.1770 integrated loudness, authored against the
/// matrix): AC-3 7.6 dB, E-AC-3 7.2 to 7.5, TrueHD 4.9 and 5.6, DTS 0.3 and 1.5. The limiter
/// after it takes the peaks.
fn authored_makeup_db(codec: &str) -> f32 {
    match codec {
        "ac3" | "eac3" => 7.4,
        "truehd" | "mlp" => 5.3,
        "dts" => 0.9,
        _ => 0.0,
    }
}

/// The stereo mix of a layout: the centre at -3 dB to each side, a 5.1 surround at -3 dB, each
/// of 7.1's split surrounds at -6 dB (together the power of one at -3 dB), the LFE at -10 dB;
/// nothing normalised, so speech keeps its level and the limiter after it takes the rare peak.
/// For dialogue the centre goes in whole and the surrounds 3 dB lower. `None` for a layout
/// without a matrix here.
fn matrix(layout: &str, mix: AudioMix) -> Option<String> {
    let dialogue = mix == AudioMix::Dialogue;
    let centre = if dialogue { "1.0" } else { "0.7071" };
    let lfe = "0.3162";
    let side = |surrounds: &[&str], gain: &str, right: bool| {
        surrounds
            .iter()
            .map(|s| format!("+{gain}*{s}{}", if right { "R" } else { "L" }))
            .collect::<String>()
    };
    let pan = |surrounds: &[&str], gain: &str| {
        format!(
            "pan=stereo|FL=FL+{centre}*FC{}+{lfe}*LFE|FR=FR+{centre}*FC{}+{lfe}*LFE",
            side(surrounds, gain, false),
            side(surrounds, gain, true)
        )
    };
    Some(match layout {
        "7.1" => pan(&["S", "B"], if dialogue { "0.3536" } else { "0.5" }),
        "5.1(side)" => pan(&["S"], if dialogue { "0.5" } else { "0.7071" }),
        "5.1" => pan(&["B"], if dialogue { "0.5" } else { "0.7071" }),
        "mono" => "pan=stereo|FL=FC|FR=FC".to_owned(),
        "stereo" => "anull".to_owned(),
        _ => return None,
    })
}

fn seconds(us: i64) -> String {
    format!("{}.{:06}", us / 1_000_000, us % 1_000_000)
}

/// What a segment's reader hands the pacer.
enum Read {
    Tracks(Vec<Track>),
    Block(Block),
    /// The output ended, or could not be read.
    End(Option<String>),
}

/// One `ffmpeg` run and the thread reading its output.
struct Run {
    child: Child,
    items: Option<Receiver<Read>>,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<Vec<u8>>>,
    spawned_ns: i64,
}

impl Run {
    fn spawn(command: &mut Command, file: OwnedFd) -> Result<Run, String> {
        command
            .stdin(Stdio::from(file))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|e| format!("ffmpeg did not start: {e}"))?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = tools::drain(child.stderr.take(), 2048);
        let (sender, items) = mpsc::sync_channel(READ_AHEAD);
        let reader = thread::Builder::new()
            .name("openloopd-media-read".into())
            .spawn(move || read(stdout, &sender));
        let reader = match reader {
            Ok(reader) => reader,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot read ffmpeg: {e}"));
            }
        };
        Ok(Run {
            child,
            items: Some(items),
            reader: Some(reader),
            stderr: Some(stderr),
            spawned_ns: now_ns(),
        })
    }

    fn try_next(&self) -> Option<Read> {
        match self.items.as_ref()?.try_recv() {
            Ok(read) => Some(read),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Read::End(None)),
        }
    }

    /// Why `ffmpeg` failed, once its output has ended; `None` if it did not.
    fn verdict(&mut self) -> Option<String> {
        let status = tools::wait(&mut self.child, Duration::from_secs(5));
        let stderr = self
            .stderr
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        match status {
            Some(status) if status.success() => None,
            Some(status) => Some(tools::failure("ffmpeg", &stderr, &status.to_string())),
            None => Some("ffmpeg did not finish".into()),
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        // The reader may be waiting to hand over a block: without a receiver it stops.
        self.items = None;
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(stderr) = self.stderr.take() {
            let _ = stderr.join();
        }
    }
}

fn read(stdout: ChildStdout, items: &SyncSender<Read>) {
    let mut reader = mkv::Reader::new(BufReader::with_capacity(256 << 10, stdout));
    loop {
        let read = match reader.next() {
            Ok(Some(Item::Tracks(tracks))) => Read::Tracks(tracks),
            Ok(Some(Item::Block(block))) => Read::Block(block),
            Ok(None) => Read::End(None),
            Err(e) => Read::End(Some(e.to_string())),
        };
        let last = matches!(read, Read::End(_));
        if items.send(read).is_err() || last {
            return;
        }
    }
}

/// One track's playback.
struct Playback<'a> {
    ctx: &'a Context,
    session: u32,
    controls: &'a Receiver<PlayerInput>,
    prefs: &'a MediaPrefs,
    /// Which of the folder's songs, from 1, and of how many; 0 for a movie.
    number: (u16, u16),
}

/// How a segment ended.
enum Then {
    Seek {
        position_us: i64,
        paused: bool,
    },
    /// The tracks or the quality changed: the next segment plays them from here.
    Replan {
        position_us: i64,
        paused: bool,
    },
    /// `ffmpeg` failed before it wrote a block, or wrote sound the plan did not expect.
    Retry(String),
    End(End),
}

/// A movie's tracks: the file's own and those beside it, with the external ones read.
#[derive(Default)]
struct Lists {
    audio: Vec<TrackInfo>,
    subtitles: Vec<TrackInfo>,
    external: Vec<(u32, Arc<Loaded>)>,
}

impl Lists {
    fn new(ctx: &Context, probe: &Probe, sidecars: &[Sidecar]) -> Lists {
        let mut lists = Lists {
            audio: probe.audio_tracks(),
            subtitles: probe.subtitle_tracks(),
            external: Vec::new(),
        };
        for sidecar in sidecars {
            let mut track = sidecar.track.clone();
            match sidecar::load(&ctx.tools, &ctx.places, sidecar) {
                Ok(loaded) => lists.external.push((track.id, Arc::new(loaded))),
                Err(e) => {
                    log!("media: {}: {e}", sidecar.path.text());
                    track.flags |= track_flag::UNSUPPORTED;
                }
            }
            lists.subtitles.push(TrackInfo {
                track,
                profile: String::new(),
            });
        }
        lists
    }

    fn message(&self, session: u32, chosen: TrackChoice, note: String) -> Message {
        let tracks = |list: &[TrackInfo]| list.iter().map(|t| t.track.clone()).collect();
        Message::MediaTracks(MediaTracks {
            session,
            audio: tracks(&self.audio),
            subtitles: tracks(&self.subtitles),
            chosen,
            note,
        })
    }

    fn external(&self, id: u32) -> Option<Arc<Loaded>> {
        self.external
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, loaded)| loaded.clone())
    }
}

impl Playback<'_> {
    fn play(&self, path: &Allowed, start_us: i64) -> End {
        let tools = &self.ctx.tools;
        let mut probe = match places::open(path, false)
            .map_err(|e| e.to_string())
            .and_then(|file| probe::probe(tools, file))
        {
            Ok(probe) => probe,
            Err(e) => return End::Failed(e),
        };
        if let Some(video) = probe.video.as_mut().filter(|v| v.needs_frame()) {
            match places::open(path, false)
                .map_err(|e| e.to_string())
                .and_then(|file| probe::probe_frame(tools, file, video.index))
            {
                Ok(frame) => video.take_frame(&frame),
                Err(e) => log!("media: the first picture's metadata could not be read: {e}"),
            }
        }
        let Some((caps, route)) = self.wait_for_clock() else {
            return End::Failed("the headset's clock is not mapped yet".into());
        };
        let movie = probe.video.is_some();
        let lists = if movie {
            Lists::new(self.ctx, &probe, &sidecar::find(&self.ctx.places, path))
        } else {
            Lists::default()
        };
        let mut choice = if movie {
            tracks::choose(&lists.audio, &lists.subtitles, self.prefs)
        } else {
            TrackChoice {
                mix: self.prefs.mix,
                ..TrackChoice::default()
            }
        };
        // A headset from before the list of decoders sends no health reports, without which
        // Auto could never come back up from a rung it started lower at: it gets the file's own.
        let mut asked = self.prefs.quality;
        if caps.decoders.is_empty() && asked.resolution == Resolution::Auto {
            asked.resolution = Resolution::Original;
        }
        let mut auto = Auto::new(
            asked,
            probe.video.as_ref().map_or(0, |v| v.width),
            probe.video.as_ref().map_or(0, |v| v.kbps),
            probe.video.as_ref().is_some_and(|v| caps.keeps_hdr(v)),
            quality::link_prior_kbps(route),
            now_ms(),
        );
        let encoder = tools.encoder.as_ref();
        let make_plan = |choice: &TrackChoice, auto: &Auto, matrix: Option<usize>| {
            let mut plan = plan_for(&probe, choice, &caps, encoder, auto);
            if let Some(audio) = plan.audio.as_mut()
                && matrix == Some(audio.index)
            {
                audio.downmix = Downmix::Matrix;
            }
            plan
        };
        // The sound whose own mixdown failed, which takes the matrix from then on.
        let mut matrix = None;
        let mut plan = make_plan(&choice, &auto, matrix);
        if plan.video.is_none() && plan.audio.is_none() {
            return End::Failed(if probe.audio.is_some() {
                "the headset plays no sound".into()
            } else {
                "nothing in it can be played".into()
            });
        }
        if let Some(video) = &probe.video {
            log!("media: playing {}: {}", path.text(), plan.describe(video));
            log!("media: {}", plan.describe_tracks());
        }
        let duration = probe.duration_us.max(0);
        let mut position_us = start_us.clamp(0, duration);
        let mut paused = false;
        let mut segment = 0u32;
        let mut announced = None;
        loop {
            segment = segment.wrapping_add(1);
            let file = match places::open(path, false) {
                Ok(file) => file,
                Err(e) => return End::Failed(e.to_string()),
            };
            let mut run = match Run::spawn(&mut plan.command(tools, position_us), file) {
                Ok(run) => run,
                Err(e) => return End::Failed(e),
            };
            let mut pacer = Pacer::new(
                self,
                &probe,
                &plan,
                &lists,
                choice,
                segment,
                position_us,
                &mut auto,
            );
            if paused {
                pacer.pause(now_ns());
            }
            let then = pacer.run(&mut run, path, &mut announced);
            choice = pacer.choice;
            drop(pacer);
            drop(run);
            match then {
                Then::Seek {
                    position_us: to,
                    paused: still,
                } => {
                    position_us = to.clamp(0, duration);
                    paused = still;
                    auto.moved(now_ms());
                }
                Then::Replan {
                    position_us: to,
                    paused: still,
                } => {
                    position_us = to.clamp(0, duration);
                    paused = still;
                    plan = make_plan(&choice, &auto, matrix);
                    auto.moved(now_ms());
                    if let Some(video) = &probe.video {
                        log!(
                            "media: from {:.3} s at {:?} ({:?}): {}; {}",
                            position_us as f64 / 1e6,
                            auto.rung(),
                            auto.reason(),
                            plan.describe(video),
                            plan.describe_tracks()
                        );
                    }
                }
                Then::Retry(why) => match plan.fallback() {
                    Some(next) => {
                        log!("media: {why}; trying again with less");
                        if plan.authored() && !next.authored() {
                            matrix = next.audio.as_ref().map(|a| a.index);
                        }
                        plan = next;
                    }
                    None => return End::Failed(why),
                },
                Then::End(end) => return end,
            }
        }
    }

    /// What the headset takes and the route it came by, once its clock is mapped.
    fn wait_for_clock(&self) -> Option<(Caps, Option<Route>)> {
        let deadline = now_ns() + CLOCK_SYNC_WITHIN.as_nanos() as i64;
        loop {
            {
                let state = self.ctx.headset.state();
                if let Some(profile) = state.profile.as_ref()
                    && state.clock.is_synced()
                {
                    return Some((Caps::of(profile), state.route));
                }
            }
            if now_ns() > deadline || !self.ctx.is_current(self.session) {
                return None;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn now_ms() -> i64 {
    now_ns() / 1_000_000
}

/// The plan for `choice` at `auto`'s rung; a file the headset cannot decode as it is says so.
fn plan_for(
    probe: &Probe,
    choice: &TrackChoice,
    caps: &Caps,
    encoder: Option<&Encoder>,
    auto: &Auto,
) -> Plan {
    let asked = auto.asked();
    let mut quality = QualityPlan {
        rung: auto.rung(),
        max_kbps: asked.max_kbps,
        reason: auto.reason(),
    };
    let plan = Plan::new(probe, choice, caps, encoder, quality);
    let wanted_original = matches!(asked.resolution, Resolution::Auto | Resolution::Original);
    let converted = !matches!(plan.video, Some((_, Video::Copy)) | None);
    let undecodable = probe.video.as_ref().is_some_and(|v| !caps.decodes(v));
    if wanted_original && quality.rung == Resolution::Original && converted && undecodable {
        quality.reason = QualityReason::Undecodable;
        return Plan { quality, ..plan };
    }
    plan
}

/// Where a segment's media time stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Clock {
    /// Until the first block at the segment's position is read.
    Unset,
    /// Media time `position_us` is shown at host time `anchor_ns`, and runs from there.
    Running {
        position_us: i64,
        anchor_ns: i64,
    },
    Paused {
        position_us: i64,
    },
}

struct VideoUnit {
    media_us: i64,
    keyframe: bool,
    data: Vec<u8>,
}

struct AudioUnit {
    media_us: f64,
    samples: Vec<i16>,
}

/// The headset's current sound stream of this playback.
struct Stream {
    format: AudioFormat,
    sequence: u32,
    /// Media time of the stream's frame 0.
    origin_us: f64,
}

/// What the segment's output holds, by track number.
#[derive(Default)]
struct Tracks {
    video: Option<u64>,
    /// The copy of the file's prefix SEI that [`Plan::carries_hdr10plus`] adds, and its units'
    /// length prefix.
    seis: Option<(u64, usize)>,
    audio: Option<u64>,
    subtitle: Option<u64>,
    /// Parameter sets, Annex-B, and the size of the units' length prefixes.
    config: Vec<u8>,
    prefix: usize,
    hevc: bool,
    rate: f64,
    channels: usize,
    subtitles: Subtitles,
}

/// What the segment's subtitle track carries.
#[derive(Clone, Debug, Default, PartialEq)]
enum Subtitles {
    #[default]
    Text,
    Pgs,
    /// With the `.idx` header from the track's private data.
    VobSub(vobsub::Header),
}

/// One segment's pacing: reads ahead of the media clock and sends each thing when it is due.
struct Pacer<'a> {
    playback: &'a Playback<'a>,
    probe: &'a Probe,
    plan: &'a Plan,
    lists: &'a Lists,
    /// The tracks playing; a change of subtitles alone is taken in place.
    choice: TrackChoice,
    /// The external subtitles chosen, and the next of them to send.
    external: Option<Arc<Loaded>>,
    external_at: usize,
    segment: u32,
    start_us: i64,
    clock: Clock,
    /// When the pause takes effect, host time.
    paused_ns: i64,
    tracks: Option<Tracks>,
    video: VecDeque<VideoUnit>,
    audio: VecDeque<AudioUnit>,
    cues: VecDeque<Cue>,
    pictures: VecDeque<Picture>,
    pgs: pgs::Decoder,
    /// Media time of the newest block read, and of the newest picture.
    newest_us: i64,
    newest_video_us: i64,
    /// Where the last thing read ends.
    end_us: i64,
    first_video_us: Option<i64>,
    /// Where the next block of sound is expected, to keep sound sample-exact across the
    /// millisecond times blocks carry.
    audio_next_us: Option<f64>,
    eof: bool,
    failure: Option<String>,
    read_any: bool,
    stream: Option<Stream>,
    sound_sent_until: Option<i64>,
    last_clock_ns: i64,
    scratch: Vec<u8>,
    /// The file's HDR10+ SEI by media time, Annex-B, until the converted picture of that time
    /// takes it.
    seis: VecDeque<(i64, Vec<u8>)>,
    /// When `ffmpeg` was started, and how long after it the tracks and the first picture came,
    /// for the log of the segment's start.
    spawned: Instant,
    tracks_after: Option<Duration>,
    picture_after: Option<Duration>,
    /// Bytes of pictures written before the clock, and the time the writes took: a long run-up
    /// written to the link ahead of the segment's first sound.
    run_up_bytes: u64,
    run_up_send_ns: i64,
    /// Pictures the file marks as keyframes that a decoder cannot start at.
    not_random_access: u32,
    /// Which units go to the headset as keyframes.
    keys: Keys,
    auto: &'a mut Auto,
    /// Since the last health report: bytes of pictures sent, time spent waiting on the link to
    /// send them, and the least the pictures read led the clock by.
    sent_bytes: u64,
    send_ns: i64,
    window_ns: i64,
    lead_min_us: Option<i64>,
    /// The headset's menu was open at the last health report.
    menu_was_open: bool,
    /// The file's own rate, measured in stretches of [`PEAK_SPAN_US`] of its pictures.
    peak: Peak,
}

/// Stretches of a copied movie's pictures whose rate is measured, and how many.
const PEAK_SPAN_US: i64 = 2_000_000;
const PEAK_SPANS: u32 = 5;
/// Sends that waited on the link at least this share of a second measure what it carries.
const LINK_BOUND: f64 = 0.3;

#[derive(Default)]
struct Peak {
    span_start_us: Option<i64>,
    bytes: u64,
    spans: u32,
    kbps: u32,
}

impl Peak {
    /// Counts a unit of `bytes` at `media_us`; the peak rate once enough spans are measured.
    fn add(&mut self, media_us: i64, bytes: usize) -> Option<u32> {
        if self.spans >= PEAK_SPANS {
            return None;
        }
        let start = *self.span_start_us.get_or_insert(media_us);
        if media_us - start >= PEAK_SPAN_US {
            let kbps = self.bytes * 8 * 1000 / (media_us - start).max(1) as u64;
            self.kbps = self.kbps.max(u32::try_from(kbps).unwrap_or(u32::MAX));
            self.spans += 1;
            self.span_start_us = Some(media_us);
            self.bytes = 0;
            if self.spans == PEAK_SPANS {
                return Some(self.kbps);
            }
        }
        self.bytes += bytes as u64;
        None
    }
}

impl<'a> Pacer<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        playback: &'a Playback<'a>,
        probe: &'a Probe,
        plan: &'a Plan,
        lists: &'a Lists,
        choice: TrackChoice,
        segment: u32,
        start_us: i64,
        auto: &'a mut Auto,
    ) -> Self {
        let mut pacer = Pacer {
            playback,
            probe,
            plan,
            lists,
            choice,
            external: None,
            external_at: 0,
            segment,
            start_us,
            clock: Clock::Unset,
            paused_ns: 0,
            tracks: None,
            video: VecDeque::new(),
            audio: VecDeque::new(),
            cues: VecDeque::new(),
            pictures: VecDeque::new(),
            pgs: pgs::Decoder::default(),
            newest_us: i64::MIN,
            newest_video_us: i64::MIN,
            end_us: start_us,
            first_video_us: None,
            audio_next_us: None,
            eof: false,
            failure: None,
            read_any: false,
            stream: None,
            sound_sent_until: None,
            last_clock_ns: 0,
            scratch: Vec::new(),
            seis: VecDeque::new(),
            spawned: Instant::now(),
            tracks_after: None,
            picture_after: None,
            run_up_bytes: 0,
            run_up_send_ns: 0,
            not_random_access: 0,
            keys: Keys::default(),
            auto,
            sent_bytes: 0,
            send_ns: 0,
            window_ns: now_ns(),
            lead_min_us: None,
            menu_was_open: false,
            peak: Peak::default(),
        };
        pacer.take_external(start_us);
        pacer
    }

    /// Sends the chosen external subtitles from what shows at `at_us` on.
    fn take_external(&mut self, at_us: i64) {
        self.external = self.lists.external(self.choice.subtitle);
        self.external_at = match self.external.as_deref() {
            Some(Loaded::Text(cues)) => cues.partition_point(|c| c.end_us <= at_us),
            Some(Loaded::Pictures(pictures)) => pictures
                .partition_point(|p| p.start_us <= at_us)
                .saturating_sub(1),
            None => 0,
        };
    }

    /// The segment's own subtitle track is the one chosen.
    fn own_subtitles(&self) -> bool {
        self.plan
            .subtitle
            .is_some_and(|s| s.index as u32 == self.choice.subtitle)
    }

    fn ctx(&self) -> &Context {
        self.playback.ctx
    }

    fn headset(&self) -> &Headset {
        &self.playback.ctx.headset
    }

    fn session(&self) -> u32 {
        self.playback.session
    }

    fn media_now(&self, now: i64) -> Option<i64> {
        match self.clock {
            Clock::Unset => None,
            Clock::Running {
                position_us,
                anchor_ns,
            } => Some(position_us + (now - anchor_ns) / 1000),
            Clock::Paused { position_us } => Some(position_us),
        }
    }

    /// Host time media time `media_us` is shown at, while the clock runs.
    fn host_time(&self, media_us: f64) -> Option<i64> {
        match self.clock {
            Clock::Running {
                position_us,
                anchor_ns,
            } => Some(anchor_ns + ((media_us - position_us as f64) * 1000.0).round() as i64),
            _ => None,
        }
    }

    fn run(&mut self, run: &mut Run, path: &Allowed, announced: &mut Option<MediaStarted>) -> Then {
        loop {
            if !self.ctx().is_current(self.session()) {
                return Then::End(End::Superseded);
            }
            loop {
                match self.playback.controls.try_recv() {
                    Ok(input) => {
                        if let Some(then) = self.input(input) {
                            return then;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Then::End(End::Stopped),
                }
            }
            if let Some(then) = self.read(run, path, announced) {
                return then;
            }
            if self.clock == Clock::Unset
                && !self.eof
                && now_ns() - run.spawned_ns > FIRST_BLOCK_WITHIN_NS
            {
                return Then::End(End::Failed("ffmpeg wrote nothing".into()));
            }
            let now = now_ns();
            self.send_due(now);
            if self.finished(now) {
                self.end_sound();
                return Then::End(match self.failure.take() {
                    Some(why) => End::Failed(why),
                    None => End::Finished,
                });
            }
            match self.playback.controls.recv_timeout(self.wait(now)) {
                Ok(input) => {
                    if let Some(then) = self.input(input) {
                        return then;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Then::End(End::Stopped),
            }
        }
    }

    /// Takes in what the reader has, as far ahead as the clock needs.
    fn read(
        &mut self,
        run: &mut Run,
        path: &Allowed,
        announced: &mut Option<MediaStarted>,
    ) -> Option<Then> {
        while !self.eof {
            if !self.read_on(now_ns()) {
                break;
            }
            let Some(read) = run.try_next() else {
                break;
            };
            match read {
                Read::Tracks(tracks) => {
                    if let Err(then) = self.tracks(&tracks, path, announced) {
                        return Some(then);
                    }
                }
                Read::Block(block) => {
                    self.read_any = true;
                    self.block(block);
                }
                Read::End(problem) => {
                    self.eof = true;
                    let failed = run.verdict().or(problem);
                    if let Some(why) = failed {
                        if !self.read_any {
                            return Some(Then::Retry(why));
                        }
                        log!("media: {} ended early: {why}", path.text());
                        self.failure = Some(why);
                    }
                }
            }
            if self.clock == Clock::Unset {
                if self.eof || self.reached_start() {
                    self.set_clock();
                } else {
                    // Pictures before the position go now: they are only decoded.
                    self.send_due(now_ns());
                }
            }
        }
        None
    }

    fn has_pictures(&self) -> bool {
        self.tracks.as_ref().is_some_and(|t| t.video.is_some())
    }

    fn read_on(&self, now: i64) -> bool {
        read_on(
            self.media_now(now),
            self.has_pictures(),
            self.newest_video_us,
            self.newest_us,
        )
    }

    fn reached_start(&self) -> bool {
        reached_start(
            self.start_us,
            self.has_pictures(),
            self.newest_video_us,
            self.newest_us,
        )
    }

    fn set_clock(&mut self) {
        let now = now_ns();
        let run_up = self
            .first_video_us
            .map_or(0, |first| (self.start_us - first).max(0));
        let preroll = match self.plan.video {
            Some((_, Video::Copy)) | None => {
                PREROLL_US + (run_up / RUN_UP_SHARE).min(MAX_RUN_UP_US)
            }
            Some(_) => CONVERTED_PREROLL_US,
        };
        let ms = |d: Option<Duration>| d.map_or(-1, |d| d.as_millis() as i64);
        log!(
            "media: segment {} from {:.3} s: tracks {} ms, first picture {} ms, clock {} ms after \
             ffmpeg started, shown {} ms on; run-up {} KB written in {} ms; {} keyframes passed \
             over as no random access",
            self.segment,
            self.start_us as f64 / 1e6,
            ms(self.tracks_after),
            ms(self.picture_after),
            self.spawned.elapsed().as_millis(),
            preroll / 1000,
            self.run_up_bytes / 1000,
            self.run_up_send_ns / 1_000_000,
            self.not_random_access
        );
        self.clock = Clock::Running {
            position_us: self.start_us,
            anchor_ns: now + preroll * 1000,
        };
        self.send_clock(now);
    }

    fn tracks(
        &mut self,
        tracks: &[Track],
        path: &Allowed,
        announced: &mut Option<MediaStarted>,
    ) -> Result<(), Then> {
        let of = |kind| tracks.iter().find(|t| t.kind == kind);
        let mut found = Tracks {
            video: None,
            audio: of(TrackKind::Audio).map(|t| t.number),
            subtitle: of(TrackKind::Subtitle).map(|t| t.number),
            ..Tracks::default()
        };
        let mut format = None;
        if let Some(video) = of(TrackKind::Video) {
            let (codec, parsed) = match video.codec.as_str() {
                "V_MPEG4/ISO/AVC" => (VideoCodec::H264, nal::avc_config(&video.private)),
                "V_MPEGH/ISO/HEVC" => (VideoCodec::Hevc, nal::hevc_config(&video.private)),
                other => {
                    return Err(Then::End(End::Failed(format!(
                        "ffmpeg wrote {other} pictures"
                    ))));
                }
            };
            let (config, prefix) = parsed.unwrap_or((Vec::new(), 4));
            found.video = Some(video.number);
            found.seis = self
                .plan
                .carries_hdr10plus()
                .then(|| {
                    tracks
                        .iter()
                        .find(|t| t.kind == TrackKind::Video && t.number != video.number)
                })
                .flatten()
                .map(|t| {
                    let prefix = nal::hevc_config(&t.private).map_or(4, |(_, prefix)| prefix);
                    (t.number, prefix)
                });
            found.prefix = prefix;
            found.hevc = codec == VideoCodec::Hevc;
            found.config = config.clone();
            format = Some(MediaVideoFormat {
                codec,
                width: video.width,
                height: video.height,
                config,
            });
        }
        if let Some(audio) = of(TrackKind::Audio) {
            found.rate = audio.sample_rate.max(1.0);
            found.channels = audio.channels.max(1) as usize;
            if self.plan.authored() && found.channels != 2 {
                return Err(Then::Retry(format!(
                    "the sound has no stereo mix of its own ({} channels)",
                    found.channels
                )));
            }
        }
        if let Some(subtitle) = of(TrackKind::Subtitle) {
            found.subtitles = match subtitle.codec.as_str() {
                "S_HDMV/PGS" => Subtitles::Pgs,
                "S_VOBSUB" => {
                    Subtitles::VobSub(vobsub::header(&String::from_utf8_lossy(&subtitle.private)))
                }
                _ => Subtitles::Text,
            };
        }
        let started = MediaStarted {
            session: self.session(),
            path: path.text(),
            title: if self.probe.title.is_empty() {
                path.path
                    .file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
            } else {
                self.probe.title.clone()
            },
            artist: self.probe.artist.clone(),
            album: self.probe.album.clone(),
            duration_ms: (self.probe.duration_us.max(0) / 1000) as u64,
            video: format,
            track: self.playback.number.0,
            tracks: self.playback.number.1,
            video_info: self
                .probe
                .video
                .as_ref()
                .map_or_else(VideoInfo::default, |v| self.plan.video_info(v)),
        };
        match announced.as_mut() {
            Some(before) if *before == started => {}
            // Only the pictures changed: the headset makes a new decoder at this segment and
            // keeps the rest of the playback.
            Some(before)
                if before.session == started.session
                    && before.video.is_some()
                    && started.video.is_some() =>
            {
                let video = MediaVideo {
                    session: started.session,
                    segment: self.segment,
                    format: started.video.clone().expect("checked"),
                    info: started.video_info,
                };
                self.headset().send(&Message::MediaVideo(video));
                *before = started;
            }
            _ => {
                let movie = started.video.is_some();
                self.headset().send(&Message::MediaStarted(started.clone()));
                *announced = Some(started);
                if movie {
                    self.headset().send(&self.lists.message(
                        self.session(),
                        self.choice,
                        String::new(),
                    ));
                }
            }
        }
        self.tracks = Some(found);
        self.tracks_after.get_or_insert(self.spawned.elapsed());
        Ok(())
    }

    fn block(&mut self, block: Block) {
        let Some(tracks) = &self.tracks else {
            return;
        };
        let media_us = block.pts_ns / 1000 - self.probe.start_us;
        self.newest_us = self.newest_us.max(media_us);
        if Some(block.track) == tracks.video {
            let copied = matches!(self.plan.video, Some((_, Video::Copy)));
            for frame in &block.frames {
                nal::to_annex_b(frame, tracks.prefix, &mut self.scratch);
                if copied && tracks.hevc && self.plan.dolby_vision {
                    nal::strip_dolby_vision(&mut self.scratch);
                }
                if copied && let Some(peak) = self.peak.add(media_us, self.scratch.len()) {
                    self.auto.measured_original(peak);
                }
                if tracks.seis.is_some() {
                    carry_seis(&mut self.seis, &mut self.scratch, media_us);
                }
                let keyframe = self.keys.keyframe(
                    nal::random_access(&self.scratch, tracks.hevc),
                    block.keyframe,
                    self.first_video_us.map(|first| media_us - first),
                );
                self.not_random_access += u32::from(block.keyframe && !keyframe);
                let mut data = Vec::with_capacity(tracks.config.len() + self.scratch.len());
                if keyframe {
                    // Parameter sets in band, so a decoder can start at any keyframe.
                    data.extend_from_slice(&tracks.config);
                }
                data.extend_from_slice(&self.scratch);
                self.video.push_back(VideoUnit {
                    media_us,
                    keyframe,
                    data,
                });
            }
            self.newest_video_us = self.newest_video_us.max(media_us);
            self.first_video_us.get_or_insert(media_us);
            self.picture_after.get_or_insert(self.spawned.elapsed());
            self.end_us = self.end_us.max(media_us + FRAME_US);
        } else if let Some((track, prefix)) = tracks.seis
            && block.track == track
        {
            let mut annex_b = Vec::new();
            for frame in &block.frames {
                nal::to_annex_b(frame, prefix, &mut annex_b);
                let seis = nal::t35_seis(&annex_b);
                if !seis.is_empty() {
                    self.seis.push_back((media_us, seis));
                }
            }
        } else if Some(block.track) == tracks.audio {
            let (rate, channels) = (tracks.rate, tracks.channels);
            for frame in &block.frames {
                let samples: Vec<i16> = frame
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b))
                    .collect();
                let frames = samples.len() / channels;
                if frames == 0 {
                    continue;
                }
                let at = match self.audio_next_us {
                    Some(expected) if (media_us as f64 - expected).abs() < 20_000.0 => expected,
                    _ => media_us as f64,
                };
                let next = at + frames as f64 * 1e6 / rate;
                self.audio_next_us = Some(next);
                self.end_us = self.end_us.max(next as i64);
                self.audio.push_back(AudioUnit {
                    media_us: at,
                    samples,
                });
            }
        } else if Some(block.track) == tracks.subtitle && self.own_subtitles() {
            let duration_us = block.duration_ns.map(|d| d / 1000);
            for frame in &block.frames {
                match &tracks.subtitles {
                    Subtitles::Text => {
                        let text = srt::clean(&String::from_utf8_lossy(frame));
                        if !text.is_empty() {
                            self.cues.push_back(Cue {
                                start_us: media_us,
                                end_us: media_us + duration_us.unwrap_or(CUE_US),
                                text,
                            });
                        }
                    }
                    Subtitles::Pgs => {
                        let pictures = self.pgs.segments(frame, media_us);
                        self.pictures.extend(pictures);
                    }
                    Subtitles::VobSub(header) => {
                        if let Some(mut picture) = vobsub::decode(frame, media_us, header) {
                            if picture.end_us.is_none() {
                                picture.end_us = duration_us.map(|d| media_us + d);
                            }
                            self.pictures.push_back(picture);
                        }
                    }
                }
            }
        }
    }

    /// Sends every picture, sound and subtitle that is due by now.
    fn send_due(&mut self, now: i64) {
        let horizon = match self.clock {
            // Before the clock is set only pictures before the position go.
            Clock::Unset => self.start_us - 1,
            _ => match self.media_now(now) {
                Some(now_us) => now_us + VIDEO_LEAD_US,
                None => return,
            },
        };
        while self.video.front().is_some_and(|v| v.media_us <= horizon) {
            let unit = self.video.pop_front().expect("checked");
            self.send_picture(&unit);
        }
        if self.clock == Clock::Unset {
            return;
        }
        while self.cues.front().is_some_and(|c| c.start_us <= horizon) {
            let cue = self.cues.pop_front().expect("checked");
            if self.own_subtitles() {
                self.send_cue(&cue);
            }
        }
        while self.pictures.front().is_some_and(|p| p.start_us <= horizon) {
            let picture = self.pictures.pop_front().expect("checked");
            if self.own_subtitles() {
                self.send_picture_cue(&picture);
            }
        }
        while let Some(external) = self.external.clone()
            && self
                .external_start(&external)
                .is_some_and(|start| start <= horizon)
        {
            match &*external {
                Loaded::Text(cues) => self.send_cue(&cues[self.external_at]),
                Loaded::Pictures(pictures) => self.send_picture_cue(&pictures[self.external_at]),
            }
            self.external_at += 1;
        }
        if let (Clock::Running { .. }, Some(now_us)) = (self.clock, self.media_now(now))
            && !self.eof
        {
            let newest = if self.has_pictures() {
                self.newest_video_us
            } else {
                self.newest_us
            };
            let lead = newest - now_us;
            self.lead_min_us = Some(self.lead_min_us.map_or(lead, |l| l.min(lead)));
        }
        if let Clock::Running { .. } = self.clock {
            let sound_horizon = self.media_now(now).unwrap_or(0) as f64 + AUDIO_LEAD_US as f64;
            while self
                .audio
                .front()
                .is_some_and(|a| a.media_us <= sound_horizon)
            {
                let unit = self.audio.pop_front().expect("checked");
                self.send_sound(&unit);
            }
            if now - self.last_clock_ns >= CLOCK_EVERY_NS {
                self.send_clock(now);
            }
        }
    }

    fn send_picture(&mut self, unit: &VideoUnit) {
        let started = now_ns();
        self.sent_bytes += unit.data.len() as u64;
        self.send_pieces(unit);
        let took = now_ns() - started;
        self.send_ns += took;
        if self.clock == Clock::Unset {
            self.run_up_bytes += unit.data.len() as u64;
            self.run_up_send_ns += took;
        }
    }

    fn send_pieces(&self, unit: &VideoUnit) {
        let total = u32::try_from(unit.data.len()).unwrap_or(u32::MAX);
        for (i, piece) in unit.data.chunks(MAX_MEDIA_CHUNK).enumerate() {
            let header = MediaFrameHeader {
                session: self.session(),
                segment: self.segment,
                pts_us: unit.media_us,
                keyframe: unit.keyframe,
                offset: (i * MAX_MEDIA_CHUNK) as u32,
                total,
            };
            if !self.headset().send_media_frame(header, piece) {
                return;
            }
        }
    }

    /// When the next external subtitle starts.
    fn external_start(&self, external: &Loaded) -> Option<i64> {
        match external {
            Loaded::Text(cues) => cues.get(self.external_at).map(|c| c.start_us),
            Loaded::Pictures(pictures) => pictures.get(self.external_at).map(|p| p.start_us),
        }
    }

    fn send_picture_cue(&self, picture: &Picture) {
        let cue = picture.cue(self.session(), self.segment, self.choice.forced_only);
        self.headset().send(&Message::MediaImageCue(cue));
    }

    fn send_cue(&self, cue: &Cue) {
        self.headset().send(&Message::MediaCue(MediaCue {
            session: self.session(),
            segment: self.segment,
            start_us: cue.start_us,
            end_us: cue.end_us,
            text: cue.text.clone(),
        }));
    }

    fn send_sound(&mut self, unit: &AudioUnit) {
        let Some(tracks) = &self.tracks else {
            return;
        };
        let (rate, channels) = (tracks.rate, tracks.channels);
        let Some((wire_rate, wire_channels)) =
            self.plan.audio.as_ref().map(|a| (a.rate, a.channels))
        else {
            return;
        };
        if self.stream.is_none() {
            let format = AudioFormat {
                stream: self.ctx().next_stream(),
                sample_rate: wire_rate,
                channels: wire_channels,
            };
            self.headset().start_audio(format);
            self.stream = Some(Stream {
                format,
                sequence: 0,
                origin_us: unit.media_us,
            });
        }
        let mut offset = 0usize;
        for chunk in unit.samples.chunks(MAX_AUDIO_FRAMES * channels) {
            let media_us = unit.media_us + offset as f64 * 1e6 / rate;
            offset += chunk.len() / channels;
            let Some(host_ns) = self.host_time(media_us) else {
                return;
            };
            let stream = self.stream.as_mut().expect("set above");
            let first_frame = ((media_us - stream.origin_us) * rate / 1e6)
                .round()
                .max(0.0) as u64;
            let present_at = self.playback.ctx.headset.state().clock.to_client(host_ns);
            let header = AudioHeader {
                format: stream.format,
                sequence: stream.sequence,
                first_frame,
                present_at: ClientTime(present_at),
            };
            stream.sequence = stream.sequence.wrapping_add(1);
            self.playback.ctx.headset.send_audio(&header, chunk);
        }
        let end = unit.media_us + (unit.samples.len() / channels) as f64 * 1e6 / rate;
        self.sound_sent_until = Some(end.round() as i64);
    }

    fn end_sound(&mut self) {
        if let Some(stream) = self.stream.take() {
            self.headset().end_audio(stream.format.stream);
        }
    }

    fn send_clock(&mut self, now: i64) {
        let (position_us, at_ns, paused) = match self.clock {
            Clock::Unset => return,
            Clock::Running {
                position_us,
                anchor_ns,
            } if now < anchor_ns => (position_us, anchor_ns, false),
            Clock::Running {
                position_us,
                anchor_ns,
            } => (position_us + (now - anchor_ns) / 1000, now, false),
            Clock::Paused { position_us } => (position_us, self.paused_ns, true),
        };
        let at = self.headset().state().clock.to_client(at_ns);
        self.headset().send(&Message::MediaClock(MediaClock {
            session: self.session(),
            segment: self.segment,
            position_us,
            at: ClientTime(at),
            paused,
        }));
        self.last_clock_ns = now;
    }

    fn pause(&mut self, now: i64) {
        let (position_us, at_ns) = match self.clock {
            Clock::Paused { .. } => return,
            Clock::Unset => (self.start_us, now),
            Clock::Running {
                position_us,
                anchor_ns,
            } => {
                // The sound already sent plays out: the pause takes effect where it ends.
                let now_us = position_us + (now - anchor_ns) / 1000;
                let until = self
                    .sound_sent_until
                    .map_or(now_us, |s| s.max(now_us))
                    .max(position_us);
                (until, anchor_ns + (until - position_us) * 1000)
            }
        };
        self.clock = Clock::Paused { position_us };
        self.paused_ns = at_ns;
        self.end_sound();
        self.sound_sent_until = None;
        self.send_clock(now);
    }

    fn resume(&mut self, now: i64) {
        let Clock::Paused { position_us } = self.clock else {
            return;
        };
        self.clock = Clock::Running {
            position_us,
            anchor_ns: now.max(self.paused_ns) + RESUME_PREROLL_US * 1000,
        };
        self.send_clock(now);
    }

    fn input(&mut self, input: PlayerInput) -> Option<Then> {
        let now = now_ns();
        let paused = matches!(self.clock, Clock::Paused { .. });
        let here = Then::Replan {
            position_us: self.media_now(now).unwrap_or(self.start_us),
            paused,
        };
        match input {
            PlayerInput::Control(control) => self.control(control),
            PlayerInput::Tracks(wanted) => self.choose(wanted),
            PlayerInput::Quality(quality) => {
                self.probe.video.as_ref()?;
                let before = self.auto.rung();
                self.auto.ask(quality, now / 1_000_000);
                self.end_sound();
                log!("media: the wearer asked for {quality:?}, from {before:?}");
                Some(here)
            }
            PlayerInput::Health(health) => {
                let sample = self.sample(&health, now);
                if health.segment != self.segment || self.clock == Clock::Unset {
                    return None;
                }
                let (rung, reason) = self.auto.observe(now / 1_000_000, &sample)?;
                log!(
                    "media: {reason:?}: to {rung:?}{} after a window of {}; last {health:?}",
                    if self.auto.undid() {
                        ", undoing a move that did not help,"
                    } else {
                        ""
                    },
                    self.auto.judged()
                );
                self.end_sound();
                Some(here)
            }
        }
    }

    /// Takes the wearer's choice of tracks and tells the headset at once what plays. A change of
    /// subtitles that needs nothing new from `ffmpeg` is made in place; anything else starts a
    /// segment from where the movie is.
    fn choose(&mut self, wanted: TrackChoice) -> Option<Then> {
        let lists = self.lists;
        let (choice, note) =
            tracks::validate(&lists.audio, &lists.subtitles, &self.choice, &wanted);
        let before = self.choice;
        self.choice = choice;
        self.headset()
            .send(&lists.message(self.session(), choice, note));
        if choice == before {
            return None;
        }
        let sound_changed = choice.audio != before.audio || choice.mix != before.mix;
        let own = |id: u32| self.plan.subtitle.is_some_and(|s| s.index as u32 == id);
        let needs_ffmpeg = choice.subtitle != NO_TRACK
            && choice.subtitle < EXTERNAL_TRACK_BASE
            && !own(choice.subtitle);
        let now = now_ns();
        if sound_changed || needs_ffmpeg {
            self.end_sound();
            let position_us = match self.clock {
                Clock::Paused { position_us } => position_us,
                _ => self.media_now(now).unwrap_or(self.start_us),
            };
            return Some(Then::Replan {
                position_us,
                paused: matches!(self.clock, Clock::Paused { .. }),
            });
        }
        if choice.subtitle != before.subtitle {
            let at_us = self.media_now(now).unwrap_or(self.start_us);
            self.cues.retain(|c| c.end_us > at_us);
            self.take_external(at_us);
        }
        None
    }

    /// What the last second of sending was, with the headset's `health` of it.
    fn sample(&mut self, health: &MediaHealth, now: i64) -> Sample {
        let window = (now - self.window_ns).max(1);
        let kbps = |bytes: u64, ns: i64| {
            u32::try_from(bytes * 8 * 1_000_000 / ns.max(1) as u64).unwrap_or(u32::MAX)
        };
        let converted = !matches!(self.plan.video, Some((_, Video::Copy)) | None);
        let menu_open = !self.headset().state().app_focused();
        let sample = Sample {
            health: *health,
            link_kbps: (self.send_ns as f64 >= LINK_BOUND * window as f64)
                .then(|| kbps(self.sent_bytes, self.send_ns)),
            sent_kbps: kbps(self.sent_bytes, window),
            mac_behind: converted && self.lead_min_us.is_some_and(|l| l < VIDEO_LEAD_US / 2),
            menu_open: menu_open || self.menu_was_open,
        };
        self.menu_was_open = menu_open;
        self.sent_bytes = 0;
        self.send_ns = 0;
        self.window_ns = now;
        self.lead_min_us = None;
        sample
    }

    fn control(&mut self, control: MediaControl) -> Option<Then> {
        let now = now_ns();
        let paused = matches!(self.clock, Clock::Paused { .. });
        match control {
            MediaControl::Pause => self.pause(now),
            MediaControl::Resume => self.resume(now),
            MediaControl::Seek { position_ms } => {
                self.end_sound();
                return Some(Then::Seek {
                    position_us: i64::try_from(position_ms)
                        .unwrap_or(i64::MAX / 1000)
                        .saturating_mul(1000),
                    paused,
                });
            }
            MediaControl::Previous
                if self.media_now(now).is_some_and(|m| m > RESTART_PREVIOUS_US) =>
            {
                self.end_sound();
                return Some(Then::Seek {
                    position_us: 0,
                    paused,
                });
            }
            MediaControl::Previous => {
                self.end_sound();
                return Some(Then::End(End::Previous));
            }
            MediaControl::Next => {
                self.end_sound();
                return Some(Then::End(End::Next));
            }
            MediaControl::Stop => {
                self.end_sound();
                return Some(Then::End(End::Stopped));
            }
        }
        None
    }

    fn finished(&self, now: i64) -> bool {
        self.eof
            && self.video.is_empty()
            && self.audio.is_empty()
            && matches!(self.clock, Clock::Running { .. })
            && self.media_now(now).is_some_and(|m| m >= self.end_us)
    }

    /// How long to wait before something is due: [`POLL`] while reading, else until the next
    /// thing to send or [`IDLE_US`].
    fn wait(&self, now: i64) -> Duration {
        let Some(now_us) = self.media_now(now) else {
            return POLL;
        };
        if !self.eof && self.read_on(now) {
            return POLL;
        }
        let mut next_us = i64::MAX;
        let mut due = |at: i64| next_us = next_us.min(at);
        if let Some(v) = self.video.front() {
            due(v.media_us - VIDEO_LEAD_US);
        }
        if let Some(c) = self.cues.front() {
            due(c.start_us - VIDEO_LEAD_US);
        }
        if let Some(p) = self.pictures.front() {
            due(p.start_us - VIDEO_LEAD_US);
        }
        if let Some(start) = self
            .external
            .as_deref()
            .and_then(|e| self.external_start(e))
        {
            due(start - VIDEO_LEAD_US);
        }
        if let Clock::Running { .. } = self.clock {
            if let Some(a) = self.audio.front() {
                due(a.media_us as i64 - AUDIO_LEAD_US);
            }
            due(now_us + (CLOCK_EVERY_NS - (now - self.last_clock_ns)) / 1000);
            if self.eof {
                due(self.end_us);
            }
        }
        let until_us = next_us.saturating_sub(now_us).clamp(0, IDLE_US);
        Duration::from_micros(until_us as u64)
    }
}

/// Whether the pacer reads on, with the clock at `now_us`: until the newest picture leads it by
/// the pictures' lead and slack, the sound and subtitles read with them being held at most
/// [`MOST_READ_AHEAD_US`] ahead; with no pictures, until the newest block does.
fn read_on(now_us: Option<i64>, pictures: bool, newest_video_us: i64, newest_us: i64) -> bool {
    let Some(now_us) = now_us else {
        return true;
    };
    let wanted = now_us + VIDEO_LEAD_US + READ_SLACK_US;
    if pictures {
        newest_video_us < wanted && newest_us < now_us + MOST_READ_AHEAD_US
    } else {
        newest_us < wanted
    }
}

/// Whether a segment from `start_us` may start its clock: a movie's once a picture at or after
/// its position has been read (the sound of a converted segment comes first, and a clock set by
/// it leaves the pictures late), or once sound has run [`MOST_READ_AHEAD_US`] past the position
/// with none (pictures that end before the sound); anything else once any block has.
fn reached_start(start_us: i64, pictures: bool, newest_video_us: i64, newest_us: i64) -> bool {
    if pictures {
        newest_video_us >= start_us || newest_us >= start_us + MOST_READ_AHEAD_US
    } else {
        newest_us > i64::MIN
    }
}

/// Which of a segment's pictures go to the headset as keyframes.
#[derive(Clone, Copy, Debug, Default)]
struct Keys {
    sent: bool,
    /// The file's own keyframes are taken: none a decoder can start at came in time.
    container: bool,
}

impl Keys {
    /// Whether a picture `since_first_us` after the segment's first goes as a keyframe: it is
    /// `random_access`, or the file marks it one (`container`) and either none was sent though
    /// the segment's pictures have run [`NO_RANDOM_ACCESS_US`], or the file's are taken already.
    fn keyframe(
        &mut self,
        random_access: bool,
        container: bool,
        since_first_us: Option<i64>,
    ) -> bool {
        let late = !self.sent && since_first_us.is_some_and(|us| us >= NO_RANDOM_ACCESS_US);
        let taken = container && (self.container || late);
        self.container |= taken && !random_access;
        self.sent |= random_access || taken;
        random_access || taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openloop_protocol::StreamQuality;

    /// Paces a converted segment from `start_us` as `ffmpeg` writes it, its sound `sound_first_us`
    /// before the pictures of its time and as fast as it is read; each picture's lead over its
    /// show time when it is sent. `by_pictures` false reads and starts as if every block were a
    /// picture's.
    fn converted_leads(sound_first_us: i64, by_pictures: bool) -> Vec<(i64, i64)> {
        let start_us = 88_933_000;
        let frame_us = 41_708;
        let mut blocks = Vec::new();
        for i in 0..24 * 20 {
            let at = start_us + i * frame_us;
            blocks.push((false, at + sound_first_us));
            blocks.push((true, at));
        }
        let (mut newest_video_us, mut newest_us) = (i64::MIN, i64::MIN);
        let mut anchor: Option<i64> = None;
        let mut read: Vec<(i64, i64)> = Vec::new();
        let mut next = 0;
        let mut now = 0;
        while next < blocks.len() {
            while next < blocks.len()
                && read_on(
                    anchor.map(|a| start_us + now - a),
                    by_pictures,
                    newest_video_us,
                    newest_us,
                )
            {
                let (picture, media_us) = blocks[next];
                next += 1;
                newest_us = newest_us.max(media_us);
                if picture {
                    newest_video_us = newest_video_us.max(media_us);
                    read.push((media_us, now));
                }
                if anchor.is_none()
                    && reached_start(start_us, by_pictures, newest_video_us, newest_us)
                {
                    anchor = Some(now + CONVERTED_PREROLL_US);
                }
            }
            now += 5_000;
        }
        let anchor = anchor.expect("started");
        read.into_iter()
            .map(|(media_us, read_at)| {
                let shown_at = anchor + media_us - start_us;
                let sent_at = read_at.max(shown_at - VIDEO_LEAD_US);
                (media_us - start_us, shown_at - sent_at)
            })
            .collect()
    }

    #[test]
    fn a_converted_segments_pictures_lead_their_time_though_its_sound_comes_first() {
        // As measured of VideoToolbox's HEVC Main 10 at 1440p: sound 0.8 to 1.3 s first.
        for sound_first_us in [0, 800_000, 1_300_000] {
            let leads = converted_leads(sound_first_us, true);
            assert_eq!(
                leads[0].1, CONVERTED_PREROLL_US,
                "the clock waits for a picture"
            );
            for &(at_us, lead_us) in &leads {
                assert!(lead_us > 0, "{sound_first_us}: late at {at_us}: {lead_us}");
                if at_us >= CONVERTED_PREROLL_US {
                    assert!(
                        lead_us >= VIDEO_LEAD_US - 5_000,
                        "{sound_first_us}: at {at_us} led by only {lead_us}"
                    );
                }
            }
        }
        let by_any = converted_leads(1_000_000, false);
        assert!(
            by_any
                .iter()
                .filter(|&&(at_us, _)| at_us >= 2_000_000)
                .all(|&(_, lead_us)| lead_us < 0),
            "reading by the sound leaves the pictures late"
        );
    }

    #[test]
    fn sound_waits_in_the_pacer_at_most_so_far_ahead() {
        let now = Some(10_000_000);
        assert!(read_on(now, true, 10_600_000, 11_900_000));
        assert!(
            !read_on(now, true, 10_700_000, 11_000_000),
            "pictures far enough"
        );
        assert!(
            !read_on(now, true, 10_000_000, 10_000_000 + MOST_READ_AHEAD_US),
            "stalled pictures do not let the sound grow without end"
        );
        assert!(read_on(None, true, i64::MAX, i64::MAX), "no clock yet");
        assert!(
            !read_on(now, false, i64::MIN, 10_700_000),
            "a song reads by its sound"
        );
        assert!(!reached_start(5_000_000, true, 4_990_000, 6_000_000));
        assert!(reached_start(5_000_000, true, 5_000_000, 5_000_000));
        assert!(
            reached_start(5_000_000, true, 4_000_000, 8_000_000),
            "no more pictures"
        );
        assert!(reached_start(5_000_000, false, i64::MIN, 5_000_000));
    }

    #[test]
    fn a_file_with_no_random_access_falls_back_to_its_own_keyframes() {
        let mut keys = Keys::default();
        assert!(
            !keys.keyframe(false, true, None),
            "the first, an I picture with no SEI"
        );
        assert!(!keys.keyframe(false, false, Some(40_000)));
        assert!(!keys.keyframe(false, true, Some(1_000_000)));
        assert!(keys.keyframe(false, true, Some(NO_RANDOM_ACCESS_US)));
        assert!(!keys.keyframe(false, false, Some(NO_RANDOM_ACCESS_US + 40_000)));
        assert!(
            keys.keyframe(false, true, Some(3 * NO_RANDOM_ACCESS_US)),
            "taken from then on"
        );

        let mut keys = Keys::default();
        assert!(keys.keyframe(true, true, None), "an IDR");
        assert!(
            !keys.keyframe(false, true, Some(NO_RANDOM_ACCESS_US)),
            "a file with IDRs keeps to them"
        );
        assert!(keys.keyframe(true, false, Some(5 * NO_RANDOM_ACCESS_US)));
    }

    /// A headset from before the list of decoders.
    fn caps(hevc: bool, output: Option<(u32, u8)>) -> Caps {
        Caps {
            hevc,
            output,
            ..Caps::default()
        }
    }

    fn movie(codec: &str, profile: &str, pix: &str, width: u32) -> Probe {
        Probe {
            duration_us: 60_000_000,
            video: Some(VideoStream {
                index: 0,
                codec: codec.into(),
                profile: profile.into(),
                pix_fmt: pix.into(),
                width,
                height: width * 9 / 16,
                interlaced: false,
                frame_rate: (24_000, 1001),
                kbps: 20_000,
                ..VideoStream::default()
            }),
            audio: Some(1),
            tracks: vec![
                track(1, openloop_protocol::TrackKind::Audio, "aac", 2, "stereo"),
                track(2, openloop_protocol::TrackKind::Subtitle, "subrip", 0, ""),
            ],
            ..Probe::default()
        }
    }

    fn track(
        id: u32,
        kind: openloop_protocol::TrackKind,
        codec: &str,
        channels: u8,
        layout: &str,
    ) -> TrackInfo {
        TrackInfo {
            track: openloop_protocol::MediaTrack {
                id,
                kind,
                codec: codec.into(),
                channels,
                layout: layout.into(),
                flags: if kind == openloop_protocol::TrackKind::Subtitle {
                    tracks::codec_flags(codec)
                } else {
                    0
                },
                ..openloop_protocol::MediaTrack::default()
            },
            profile: String::new(),
        }
    }

    /// The plan for the movie's sound 1 and subtitles 2.
    fn plan_of(
        probe: &Probe,
        hevc: bool,
        output: Option<(u32, u8)>,
        encoder: Option<&Encoder>,
    ) -> Plan {
        plan_at(probe, &caps(hevc, output), encoder, QualityPlan::default())
    }

    /// A plan for the file's own sound and subtitles.
    fn plan_at(
        probe: &Probe,
        caps: &Caps,
        encoder: Option<&Encoder>,
        quality: QualityPlan,
    ) -> Plan {
        let choice = TrackChoice {
            audio: 1,
            subtitle: 2,
            ..TrackChoice::default()
        };
        Plan::new(probe, &choice, caps, encoder, quality)
    }

    #[test]
    fn the_log_says_whether_the_headset_decodes_the_files_own_pictures() {
        let copied = movie("h264", "High", "yuv420p", 1280);
        let plan = plan_of(&copied, true, Some((48_000, 2)), None);
        assert_eq!(
            plan.describe(copied.video.as_ref().unwrap()),
            "h264 High yuv420p 1280x720, sent as it is"
        );
        let converted = movie("mpeg4", "Simple", "yuv420p", 1920);
        let plan = plan_of(&converted, true, None, Some(&Encoder::VideoToolbox));
        assert_eq!(
            plan.describe(converted.video.as_ref().unwrap()),
            "mpeg4 Simple yuv420p 1920x1080, converted to H.264 with VideoToolbox"
        );
    }

    fn args(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn tools() -> Tools {
        Tools {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            encoder: Some(vaapi(true)),
        }
    }

    /// VA-API on the first render node, encoding HEVC Main 10 when `main10`.
    fn vaapi(main10: bool) -> Encoder {
        Encoder::Vaapi {
            node: "/dev/dri/renderD128".into(),
            main10,
        }
    }

    #[test]
    fn a_movie_the_headset_decodes_is_copied_from_its_position() {
        let plan = plan_at(
            &movie("hevc", "Main 10", "yuv420p10le", 3840),
            &caps(true, Some((48_000, 2))),
            None,
            QualityPlan::default(),
        );
        let args = args(&plan.command(&tools(), 61_500_250)).join(" ");
        assert!(
            args.contains(
                "-ss 61.500250 -copyts -protocol_whitelist fd -i fd: -map 0:0 -map 0:1 -map 0:2 \
                 -c:v copy -c:a pcm_s16le -ar 48000 -ac 2 -c:s srt -max_interleave_delta 300000"
            ),
            "{args}"
        );
        assert!(args.ends_with("-f matroska -"), "{args}");
    }

    #[test]
    fn what_the_headset_cannot_decode_is_converted_on_the_gpu_then_the_cpu() {
        let probe = movie("hevc", "Main", "yuv420p", 7680);
        let encoder = vaapi(false);
        let plan = plan_of(&probe, false, None, Some(&encoder));
        assert_eq!(plan.video, Some((0, Video::Hardware(encoder))));
        let gpu = args(&plan.command(&tools(), 0)).join(" ");
        assert!(
            gpu.starts_with(
                "-hide_banner -nostdin -v error -vaapi_device /dev/dri/renderD128 -copyts"
            ),
            "{gpu}"
        );
        assert!(
            gpu.contains("-vf scale=3840:-2,format=nv12,hwupload -c:v h264_vaapi -g 48"),
            "{gpu}"
        );
        assert!(
            !gpu.contains("-c:a"),
            "no sound for a headset without it: {gpu}"
        );
        let without_subtitles = plan.fallback().unwrap();
        assert_eq!(without_subtitles.subtitle, None);
        let cpu = without_subtitles.fallback().unwrap();
        assert_eq!(cpu.video, Some((0, Video::Software)));
        let cpu_args = args(&cpu.command(&tools(), 0)).join(" ");
        assert!(
            cpu_args.contains("-vf scale=1920:-2,format=yuv420p -c:v libx264"),
            "{cpu_args}"
        );
        assert_eq!(cpu.fallback(), None);
    }

    #[test]
    fn a_gpu_conversion_is_given_a_rate_for_its_size() {
        let mac = Tools {
            encoder: Some(Encoder::VideoToolbox),
            ..tools()
        };
        let hd = plan_at(
            &movie("mpeg4", "Simple", "yuv420p", 1920),
            &caps(true, None),
            mac.encoder.as_ref(),
            QualityPlan::default(),
        );
        let hd = args(&hd.command(&mac, 0)).join(" ");
        assert!(
            hd.contains(
                "-vf format=nv12 -c:v h264_videotoolbox -b:v 20M -maxrate 30M -bufsize 40M"
            ),
            "{hd}"
        );
        let big = plan_at(
            &movie("hevc", "Rext", "yuv444p", 7680),
            &caps(true, None),
            mac.encoder.as_ref(),
            QualityPlan::default(),
        );
        let big = args(&big.command(&mac, 0)).join(" ");
        assert!(
            big.contains(
                "-vf scale=3840:-2,format=nv12 -c:v h264_videotoolbox -b:v 40M -maxrate 60M"
            ),
            "{big}"
        );
    }

    #[test]
    fn hdr_is_tone_mapped_by_videotoolbox_and_falls_back_to_a_copy() {
        let mut probe = movie("hevc", "Main 10", "yuv420p10le", 3840);
        if let Some(video) = probe.video.as_mut() {
            video.transfer = "smpte2084".into();
        }
        let mac = Tools {
            encoder: Some(Encoder::VideoToolbox),
            ..tools()
        };
        let plan = plan_of(&probe, true, None, mac.encoder.as_ref());
        assert_eq!(plan.video, Some((0, Video::ToneMapped { copyable: true })));
        assert_eq!(
            plan.describe(probe.video.as_ref().unwrap()),
            "hevc Main 10 yuv420p10le 3840x2160 HDR, tone-mapped to SDR H.264 3840 wide with VideoToolbox"
        );
        let args = args(&plan.command(&mac, 0)).join(" ");
        assert!(
            args.contains("-hwaccel videotoolbox -hwaccel_output_format videotoolbox_vld -copyts"),
            "{args}"
        );
        assert!(
            args.contains(
                "-vf scale_vt=color_matrix=bt709:color_primaries=bt709:color_transfer=bt709 \
                 -c:v h264_videotoolbox -b:v 40M"
            ),
            "{args}"
        );
        let without_subtitles = plan.fallback().unwrap();
        assert_eq!(
            without_subtitles.fallback().unwrap().video,
            Some((0, Video::Copy))
        );
        // Where VA-API encodes, nothing tone-maps: the headset is sent the file's own pictures.
        let linux = plan_of(&probe, true, None, tools().encoder.as_ref());
        assert_eq!(linux.video, Some((0, Video::Copy)));
        // An HDR picture too wide to copy is scaled on the GPU, and falls back to the CPU.
        let mut wide = movie("hevc", "Main 10", "yuv420p10le", 7680);
        wide.video.as_mut().unwrap().transfer = "arib-std-b67".into();
        let plan = plan_of(&wide, false, None, mac.encoder.as_ref());
        assert_eq!(plan.video, Some((0, Video::ToneMapped { copyable: false })));
        let wide_args = args_of(&plan.command(&mac, 0));
        assert!(
            wide_args.contains("scale_vt=w=3840:h=-2:color_matrix=bt709"),
            "{wide_args}"
        );
        let cpu = plan.fallback().unwrap().fallback().unwrap();
        assert_eq!(cpu.video, Some((0, Video::Software)));
    }

    fn args_of(command: &Command) -> String {
        args(command).join(" ")
    }

    #[test]
    fn a_song_maps_only_its_sound() {
        let song = Probe {
            audio: Some(0),
            cover: Some(1),
            ..Probe::default()
        };
        let plan = plan_of(&song, true, Some((44_100, 1)), None);
        let args = args(&plan.command(&tools(), 0)).join(" ");
        assert!(
            args.contains("-map 0:0 -c:a pcm_s16le -ar 44100 -ac 1 -max"),
            "{args}"
        );
        assert!(!args.contains("-ss"), "{args}");
    }

    /// The amplitude of `hz` in one channel of interleaved stereo `pcm`, over whole seconds.
    fn tone(pcm: &[i16], channel: usize, hz: f64) -> f64 {
        let samples: Vec<f64> = pcm
            .iter()
            .skip(channel)
            .step_by(2)
            .skip(24_000)
            .take(48_000)
            .map(|s| f64::from(*s) / 32768.0)
            .collect();
        let w = 2.0 * std::f64::consts::PI * hz / 48_000.0;
        let (re, im) = samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(re, im), (i, s)| {
                (re + s * (w * i as f64).cos(), im - s * (w * i as f64).sin())
            });
        2.0 * (re * re + im * im).sqrt() / samples.len() as f64
    }

    fn db(ratio: f64) -> f64 {
        20.0 * ratio.log10()
    }

    /// Runs `plan`'s sound conversion on `file` and returns the 48 kHz stereo it makes.
    fn mixed(plan: &Plan, file: &std::path::Path) -> Vec<i16> {
        let (input, output) = plan.audio_args();
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-v", "error", "-nostdin"])
            .args(input)
            .arg("-i")
            .arg(file)
            .args(["-map", "0:0"])
            .args(output)
            .args(["-f", "s16le", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect()
    }

    fn sound_of(codec: &str, channels: u8, layout: &str, mix: AudioMix) -> Plan {
        let probe = Probe {
            duration_us: 2_000_000,
            video: Some(VideoStream::default()),
            audio: Some(0),
            tracks: vec![track(
                0,
                openloop_protocol::TrackKind::Audio,
                codec,
                channels,
                layout,
            )],
            ..Probe::default()
        };
        let choice = TrackChoice {
            audio: 0,
            mix,
            ..TrackChoice::default()
        };
        Plan::new(
            &probe,
            &choice,
            &caps(true, Some((48_000, 2))),
            None,
            QualityPlan::default(),
        )
    }

    /// FL 300, FR 400, FC 1000, LFE 60, BL 500, BR 600, SL 700 and SR 800 Hz, each at `level`.
    fn seven_one(
        dir: &std::path::Path,
        level: f64,
        codec: &[&str],
        name: &str,
    ) -> std::path::PathBuf {
        let tones: Vec<String> = [300, 400, 1000, 60, 500, 600, 700, 800]
            .iter()
            .map(|hz| format!("{level}*sin(2*PI*{hz}*t)"))
            .collect();
        let file = dir.join(name);
        let status = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg(format!("aevalsrc={}:s=48000:c=7.1:d=2", tones.join("|")))
            .args(codec)
            .arg(&file)
            .status()
            .unwrap();
        assert!(status.success());
        file
    }

    fn has_ffmpeg() -> bool {
        Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn the_matrix_mixes_each_channel_to_its_side_at_its_level() {
        if !has_ffmpeg() {
            eprintln!("skipped: no ffmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("openloopd-mix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = seven_one(&dir, 0.25, &["-c:a", "pcm_s16le"], "71.wav");
        let plan = sound_of("pcm_s16le", 8, "7.1", AudioMix::Standard);
        assert!(!plan.authored(), "PCM has no mix of its own");
        let pcm = mixed(&plan, &file);
        let level = |channel, hz| db(tone(&pcm, channel, hz) / 0.25);
        for (hz, left, right) in [
            (300.0, 0.0, None),
            (400.0, -99.0, Some(0.0)),
            (1000.0, -3.0, Some(-3.0)),
            (60.0, -10.0, Some(-10.0)),
            (500.0, -6.0, None),
            (600.0, -99.0, Some(-6.0)),
            (700.0, -6.0, None),
            (800.0, -99.0, Some(-6.0)),
        ] {
            let right = right.unwrap_or(-99.0);
            for (channel, want) in [(0, left), (1, right)] {
                let got = level(channel, hz);
                if want < -90.0 {
                    assert!(got < -40.0, "{hz} Hz on channel {channel}: {got:.1} dB");
                } else {
                    assert!(
                        (got - want).abs() < 1.0,
                        "{hz} Hz on channel {channel}: {got:.1} dB"
                    );
                }
            }
        }
        let dialogue = mixed(&sound_of("pcm_s16le", 8, "7.1", AudioMix::Dialogue), &file);
        let centre = db(tone(&dialogue, 0, 1000.0) / 0.25);
        assert!(
            centre.abs() < 1.0,
            "the centre whole for dialogue: {centre:.1} dB"
        );

        let loud = seven_one(&dir, 0.891, &["-c:a", "pcm_s16le"], "loud.wav");
        let pcm = mixed(&plan, &loud);
        let peak = pcm.iter().map(|s| i32::from(*s).abs()).max().unwrap();
        assert!(
            peak <= (0.9 * 32768.0) as i32,
            "the limiter holds the peaks: {peak}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ac3_and_truehd_mix_down_as_authored_with_the_centre_on_both_sides() {
        if !has_ffmpeg() {
            eprintln!("skipped: no ffmpeg");
            return;
        }
        let dir = std::env::temp_dir().join(format!("openloopd-authored-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (codec, args, name) in [
            (
                "ac3",
                &[
                    "-af",
                    "pan=5.1(side)|FL=FL|FR=FR|FC=FC|LFE=LFE|SL=SL|SR=SR",
                    "-c:a",
                    "ac3",
                    "-b:a",
                    "640k",
                ][..],
                "a.ac3",
            ),
            (
                "eac3",
                &[
                    "-af",
                    "pan=5.1(side)|FL=FL|FR=FR|FC=FC|LFE=LFE|SL=SL|SR=SR",
                    "-c:a",
                    "eac3",
                    "-b:a",
                    "640k",
                ][..],
                "e.eac3",
            ),
            (
                "truehd",
                &[
                    "-af",
                    "pan=5.1(side)|FL=FL|FR=FR|FC=FC|LFE=LFE|SL=SL|SR=SR",
                    "-c:a",
                    "truehd",
                    "-strict",
                    "-2",
                ][..],
                "t.mka",
            ),
        ] {
            let file = seven_one(&dir, 0.25, args, name);
            let plan = sound_of(codec, 6, "5.1(side)", AudioMix::Standard);
            assert!(plan.authored(), "{codec}");
            let (input, _) = plan.audio_args();
            assert!(input.contains(&"stereo".to_owned()), "{input:?}");
            assert_eq!(
                input.contains(&"-drc_scale:0".to_owned()),
                codec != "truehd",
                "no compression for (E-)AC-3: {input:?}"
            );
            let pcm = mixed(&plan, &file);
            assert!(tone(&pcm, 0, 300.0) > 0.05, "{codec}: the left on the left");
            assert!(
                tone(&pcm, 1, 300.0) < 0.01,
                "{codec}: the left only on the left"
            );
            // ffmpeg's own TrueHD encoder leaves the centre out of the stereo it carries; a
            // disc's does not, which the real-file check confirms.
            if codec != "truehd" {
                let (left, right) = (tone(&pcm, 0, 1000.0), tone(&pcm, 1, 1000.0));
                assert!(
                    left > 0.05 && right > 0.05,
                    "{codec}: the centre on both sides: {left} {right}"
                );
                // Its level is the matrix's, so a change of track keeps the loudness.
                let mut by_matrix = plan.clone();
                by_matrix.audio.as_mut().unwrap().downmix = Downmix::Matrix;
                let matrix = mixed(&by_matrix, &file);
                for hz in [300.0, 1000.0] {
                    let off = db(tone(&pcm, 0, hz) / tone(&matrix, 0, hz));
                    assert!(
                        off.abs() < 1.0,
                        "{codec} {hz} Hz: {off:.2} dB off the matrix"
                    );
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_choice_maps_its_tracks_and_picture_subtitles_are_copied() {
        let mut probe = movie("h264", "High", "yuv420p", 1920);
        probe.tracks.push(track(
            3,
            openloop_protocol::TrackKind::Audio,
            "eac3",
            6,
            "5.1(side)",
        ));
        probe.tracks.push(track(
            4,
            openloop_protocol::TrackKind::Subtitle,
            "hdmv_pgs_subtitle",
            0,
            "",
        ));
        let choice = TrackChoice {
            audio: 3,
            subtitle: 4,
            forced_only: true,
            mix: AudioMix::Night,
        };
        let plan = Plan::new(
            &probe,
            &choice,
            &caps(true, Some((48_000, 2))),
            None,
            QualityPlan::default(),
        );
        let args = args_of(&plan.command(&tools(), 0));
        assert!(args.contains("-drc_scale:3 1 -copyts"), "{args}");
        assert!(
            args.contains("-map 0:0 -map 0:3 -map 0:4 -c:v copy -af aformat"),
            "{args}"
        );
        assert!(args.contains("acompressor=threshold=-24dB"), "{args}");
        assert!(args.contains("-c:s copy -max_interleave_delta"), "{args}");
        let external = TrackChoice {
            subtitle: EXTERNAL_TRACK_BASE,
            ..choice
        };
        let plan = Plan::new(
            &probe,
            &external,
            &caps(true, Some((48_000, 2))),
            None,
            QualityPlan::default(),
        );
        assert_eq!(
            plan.subtitle, None,
            "a file beside the movie is not ffmpeg's"
        );
    }

    fn quest_3(hdr_flags: u8) -> Caps {
        Caps {
            hevc: true,
            decoders: vec![
                VideoDecoder {
                    codec: VideoCodec::Hevc,
                    ten_bit: true,
                    max_width: 8192,
                    max_height: 4320,
                    max_pixel_rate: 1_000_000_000,
                    max_kbps: 100_000,
                },
                VideoDecoder {
                    codec: VideoCodec::H264,
                    ten_bit: false,
                    max_width: 4096,
                    max_height: 2304,
                    max_pixel_rate: 4096 * 2304 * 60,
                    max_kbps: 100_000,
                },
            ],
            hdr: hdr_flags,
            output: Some((48_000, 2)),
        }
    }

    /// The Spider-Verse release: HEVC Main 10 PQ with HDR10+ and Dolby Vision RPUs.
    fn spider_verse() -> Probe {
        let mut probe = movie("hevc", "Main 10", "yuv420p10le", 3840);
        let video = probe.video.as_mut().unwrap();
        video.height = 1608;
        video.transfer = "smpte2084".into();
        video.color = VideoColor {
            primaries: 9,
            transfer: 16,
            matrix: 9,
            full_range: false,
            bit_depth: 10,
        };
        video.mastering = Some(openloop_protocol::Mastering {
            primaries: [
                [34_000, 16_000],
                [13_250, 34_500],
                [7_500, 3_000],
                [15_635, 16_450],
            ],
            max_luminance: 40_000_000,
            min_luminance: 50,
        });
        video.cll = (9877, 934);
        video.hdr10plus = true;
        video.dovi_profile = Some(0);
        video.kbps = 23_302;
        probe
            .tracks
            .retain(|t| t.track.kind != openloop_protocol::TrackKind::Subtitle);
        probe
    }

    fn at(rung: Resolution, max_kbps: u32) -> QualityPlan {
        QualityPlan {
            rung,
            max_kbps,
            reason: QualityReason::Chosen,
        }
    }

    #[test]
    fn hdr_goes_as_it_is_to_a_headset_that_tone_maps_it() {
        let probe = spider_verse();
        let video = probe.video.as_ref().unwrap();
        let mac = Some(&Encoder::VideoToolbox);
        let plan = plan_at(
            &probe,
            &quest_3(hdr::PQ | hdr::HDR10PLUS),
            mac,
            at(Resolution::Original, 0),
        );
        assert_eq!(plan.video, Some((0, Video::Copy)));
        let args = args_of(&plan.command(&tools(), 0));
        assert!(
            args.contains("-c:v copy -bsf:v dovi_rpu=strip=1,filter_units=remove_types=62|63 -c:a"),
            "{args}"
        );
        assert!(!args.contains("hwaccel"), "{args}");
        assert_eq!(
            plan.describe(video),
            "hevc Main 10 yuv420p10le 3840x1608 HDR HDR10+ DV, sent as it is (RPU stripped), \
             tone-mapped on the headset"
        );
        let info = plan.video_info(video);
        assert_eq!(info.rung, Resolution::Original);
        assert!(!info.transcoded && info.hdr10plus);
        assert_eq!(
            (info.max_cll, info.max_fall, info.frame_rate),
            (9877, 934, (24_000, 1001))
        );
        assert_eq!(info.mastering, video.mastering);
        assert_eq!(info.color.transfer, 16);

        let sdr_headset = plan_at(&probe, &quest_3(0), mac, at(Resolution::Original, 0));
        assert_eq!(
            sdr_headset.video,
            Some((0, Video::ToneMapped { copyable: true }))
        );
        let info = sdr_headset.video_info(video);
        assert!(info.transcoded && info.mastering.is_none());
        assert_eq!((info.color.transfer, info.color.bit_depth), (1, 8));
    }

    #[test]
    fn a_lower_rung_keeps_hdr_as_hevc_main_10_or_tone_maps_to_h264() {
        let probe = spider_verse();
        let video = probe.video.as_ref().unwrap();
        let mac = Tools {
            encoder: Some(Encoder::VideoToolbox),
            ..tools()
        };
        let plan = plan_at(
            &probe,
            &quest_3(hdr::PQ),
            mac.encoder.as_ref(),
            at(Resolution::P1080, 0),
        );
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: true })));
        let args = args_of(&plan.command(&mac, 0));
        assert!(
            args.contains("-hwaccel videotoolbox -hwaccel_output_format videotoolbox_vld -copyts"),
            "{args}"
        );
        assert!(
            args.contains(
                "-filter:v:0 scale_vt=w=1920:h=-2 -c:v:0 hevc_videotoolbox -profile:v main10 \
                 -b:v 12000k -maxrate 18000k -bufsize 24000k -realtime 1 -g 48 \
                 -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc \
                 -c:v:1 copy -bsf:v:1 filter_units=pass_types=39"
            ),
            "{args}"
        );
        assert!(
            args.contains("-map 0:0 -map 0:1 -map 0:0 "),
            "the pictures, the sound, then the SEI's copy: {args}"
        );
        assert!(
            !args.contains("dovi"),
            "a conversion carries no RPUs: {args}"
        );
        let info = plan.video_info(video);
        assert_eq!((info.rung, info.kbps), (Resolution::P1080, 12_000));
        assert!(
            info.transcoded && info.hdr10plus,
            "HDR10+ goes along with the conversion"
        );
        assert_eq!(info.mastering, video.mastering, "the static metadata stays");
        assert!(plan.describe(video).ends_with(
            "converted to HEVC Main 10 HDR 1920 wide with VideoToolbox, tone-mapped on the headset"
        ));

        let sdr = plan_at(
            &probe,
            &quest_3(0),
            mac.encoder.as_ref(),
            at(Resolution::P720, 0),
        );
        let args = args_of(&sdr.command(&mac, 0));
        assert!(
            args.contains(
                "-vf scale_vt=w=1280:h=-2:color_matrix=bt709:color_primaries=bt709:\
                 color_transfer=bt709 -c:v h264_videotoolbox -b:v 8000k"
            ),
            "{args}"
        );
        let fallback = plan.fallback().unwrap();
        assert_eq!(
            fallback.video,
            Some((0, Video::ToneMapped { copyable: true }))
        );
        assert!(!fallback.carries_hdr10plus());
        let args = args_of(&fallback.command(&mac, 0));
        assert!(
            args.contains("-vf ")
                && !args.contains("-c:v:1")
                && !args.contains("-map 0:0 -map 0:1 -map 0:0"),
            "{args}"
        );
        assert!(!fallback.video_info(video).hdr10plus);
        assert_eq!(fallback.fallback().unwrap().video, Some((0, Video::Copy)));
    }

    #[test]
    fn hlg_kept_in_a_conversion_is_tagged_hlg() {
        let mut probe = spider_verse();
        let video = probe.video.as_mut().unwrap();
        video.transfer = "arib-std-b67".into();
        video.color.transfer = 18;
        video.hdr10plus = false;
        let plan = plan_at(
            &probe,
            &quest_3(hdr::HLG),
            Some(&Encoder::VideoToolbox),
            at(Resolution::P1080, 0),
        );
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: true })));
        let args = args_of(&plan.command(&tools(), 0));
        assert!(args.contains("-color_trc arib-std-b67"), "{args}");
        assert!(args.contains("-vf ") && !args.contains("-c:v:1"), "{args}");
    }

    #[test]
    fn hdr_is_kept_only_for_a_headset_that_decodes_hevc_main_10() {
        let probe = spider_verse();
        let mut caps = quest_3(hdr::PQ);
        caps.decoders[0].ten_bit = false;
        let plan = plan_at(
            &probe,
            &caps,
            Some(&Encoder::VideoToolbox),
            at(Resolution::P1080, 0),
        );
        assert_eq!(plan.video, Some((0, Video::ToneMapped { copyable: false })));
    }

    #[test]
    fn a_cap_below_the_files_rate_converts_at_the_cap() {
        let probe = spider_verse();
        let mac = Some(&Encoder::VideoToolbox);
        let plan = plan_at(
            &probe,
            &quest_3(hdr::PQ),
            mac,
            at(Resolution::Original, 10_000),
        );
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: true })));
        let args = args_of(&plan.command(&tools(), 0));
        assert!(args.contains("-b:v 10000k"), "{args}");
        assert!(!args.contains("scale_vt"), "already 3840 wide: {args}");
        assert_eq!(
            plan.video_info(probe.video.as_ref().unwrap()).rung,
            Resolution::P2160
        );
        let roomy = plan_at(
            &probe,
            &quest_3(hdr::PQ),
            mac,
            at(Resolution::Original, 40_000),
        );
        assert_eq!(roomy.video, Some((0, Video::Copy)));
    }

    #[test]
    fn dolby_vision_profile_5_and_what_no_decoder_takes_are_converted() {
        let mut probe = spider_verse();
        probe.video.as_mut().unwrap().dovi_profile = Some(5);
        let mac = Some(&Encoder::VideoToolbox);
        let plan = plan_at(&probe, &quest_3(hdr::PQ), mac, at(Resolution::Original, 0));
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: false })));

        let mut eight_k = spider_verse();
        let video = eight_k.video.as_mut().unwrap();
        (video.width, video.height) = (7680, 4320);
        video.frame_rate = (60, 1);
        let auto = Auto::new(StreamQuality::default(), 7680, 80_000, true, 300_000, 0);
        let plan = plan_for(
            &eight_k,
            &TrackChoice::default(),
            &quest_3(hdr::PQ),
            mac,
            &auto,
        );
        assert_eq!(
            plan.video,
            Some((0, Video::Hdr { copyable: false })),
            "past the pixel rate"
        );
        assert_eq!(plan.quality.reason, QualityReason::Undecodable);
        assert!(args_of(&plan.command(&tools(), 0)).contains("scale_vt=w=3840:h=-2"));
    }

    #[test]
    fn vaapi_keeps_hdr_as_hevc_main_10_or_tone_maps_hdr10_to_h264() {
        let probe = spider_verse();
        let video = probe.video.as_ref().unwrap();
        let linux = tools();
        let plan = plan_at(
            &probe,
            &quest_3(hdr::PQ),
            linux.encoder.as_ref(),
            at(Resolution::P1080, 0),
        );
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: true })));
        let args = args_of(&plan.command(&linux, 0));
        assert!(
            args.contains(
                "-vaapi_device /dev/dri/renderD128 -hwaccel vaapi -hwaccel_output_format vaapi \
                 -copyts"
            ),
            "{args}"
        );
        assert!(
            args.contains(
                "-filter:v:0 format=p010|vaapi,hwupload,scale_vaapi=w=1920:h=-2,\
                 setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc \
                 -c:v:0 hevc_vaapi -profile:v main10 -b:v 12000k -maxrate 18000k \
                 -bufsize 24000k -g 48 -c:v:1 copy -bsf:v:1 filter_units=pass_types=39"
            ),
            "{args}"
        );
        assert!(
            !args.contains("-realtime") && !args.contains("-colorspace"),
            "VA-API's filters tag the frames: {args}"
        );
        assert!(plan.describe(video).ends_with(
            "converted to HEVC Main 10 HDR 1920 wide with VA-API, tone-mapped on the headset"
        ));

        let sdr = plan_at(
            &probe,
            &quest_3(0),
            linux.encoder.as_ref(),
            at(Resolution::P720, 0),
        );
        assert_eq!(sdr.video, Some((0, Video::ToneMapped { copyable: true })));
        let args = args_of(&sdr.command(&linux, 0));
        assert!(
            args.contains(
                "-vf format=p010|vaapi,hwupload,tonemap_vaapi=format=nv12:t=bt709:m=bt709:p=bt709,\
                 scale_vaapi=w=1280:h=-2:out_range=limited -c:v h264_vaapi -b:v 8000k"
            ),
            "{args}"
        );
        assert!(
            sdr.describe(video)
                .ends_with("tone-mapped to SDR H.264 1280 wide with VA-API")
        );
        let info = sdr.video_info(video);
        assert_eq!((info.color.transfer, info.color.bit_depth), (1, 8));

        let own_size = plan_at(
            &probe,
            &quest_3(0),
            linux.encoder.as_ref(),
            at(Resolution::Original, 0),
        );
        assert!(
            args_of(&own_size.command(&linux, 0))
                .contains("tonemap_vaapi=format=nv12:t=bt709:m=bt709:p=bt709,scale_vaapi=out_range=limited -c:v h264_vaapi -b:v 40M"),
            "the file's own size at the GPU's own rate"
        );
    }

    #[test]
    fn vaapi_keeps_hdr_only_with_hevc_main_10_and_tone_maps_only_hdr10() {
        let probe = spider_verse();
        let plan = plan_at(
            &probe,
            &quest_3(hdr::PQ),
            Some(&vaapi(false)),
            at(Resolution::P1080, 0),
        );
        assert_eq!(
            plan.video,
            Some((0, Video::ToneMapped { copyable: true })),
            "a GPU that encodes no HEVC Main 10 sends SDR"
        );

        let mut hlg = spider_verse();
        let video = hlg.video.as_mut().unwrap();
        video.transfer = "arib-std-b67".into();
        video.color.transfer = 18;
        video.mastering = None;
        (video.hdr10plus, video.dovi_profile) = (false, None);
        let plan = plan_at(
            &hlg,
            &quest_3(hdr::HLG),
            Some(&vaapi(true)),
            at(Resolution::P1080, 0),
        );
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: true })));
        assert!(args_of(&plan.command(&tools(), 0)).contains(
            "setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc -c:v \
                 hevc_vaapi"
        ));
        assert_eq!(
            plan.fallback().unwrap().video,
            Some((0, Video::Copy)),
            "HLG kept on the GPU in vain goes as it is: VA-API cannot tone-map it"
        );
        // Broadcast HLG, interlaced, which the headset does not decode.
        let mut interlaced = hlg.clone();
        interlaced.video.as_mut().unwrap().interlaced = true;
        let plan = plan_at(
            &interlaced,
            &quest_3(hdr::HLG),
            Some(&vaapi(true)),
            at(Resolution::P1080, 0),
        );
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: false })));
        assert_eq!(
            plan.fallback().unwrap().video,
            Some((0, Video::Hardware(vaapi(true)))),
            "nor tone-mapped when it cannot be copied"
        );
        let hdr10 = plan_at(
            &probe,
            &quest_3(hdr::PQ),
            Some(&vaapi(true)),
            at(Resolution::P1080, 0),
        );
        assert_eq!(hdr10.video, Some((0, Video::Hdr { copyable: true })));
        assert_eq!(
            hdr10.fallback().unwrap().video,
            Some((0, Video::ToneMapped { copyable: true })),
            "HDR10 kept in vain is tone-mapped on the GPU"
        );
        let plan = plan_at(
            &hlg,
            &quest_3(0),
            Some(&vaapi(true)),
            at(Resolution::P1080, 0),
        );
        assert_eq!(
            plan.video,
            Some((0, Video::Copy)),
            "tonemap_vaapi maps from a mastering display's light, which HLG has none of"
        );
    }

    #[test]
    fn vaapi_scales_sdr_into_bt709_and_deinterlaces_on_the_gpu() {
        let mut probe = movie("h264", "High", "yuv420p", 1920);
        probe.video.as_mut().unwrap().interlaced = true;
        let plan = plan_at(
            &probe,
            &caps(true, Some((48_000, 2))),
            Some(&vaapi(true)),
            at(Resolution::P720, 0),
        );
        assert_eq!(
            plan.video,
            Some((0, Video::ToneMapped { copyable: false })),
            "the headset decodes no interlaced H.264"
        );
        let args = args_of(&plan.command(&tools(), 0));
        assert!(
            args.contains(
                "-vf format=nv12|vaapi,hwupload,deinterlace_vaapi,scale_vaapi=w=1280:h=-2:\
                 format=nv12:out_color_matrix=bt709:out_color_primaries=bt709:\
                 out_color_transfer=bt709:out_range=limited -c:v h264_vaapi -b:v 8000k"
            ),
            "{args}"
        );
        assert_eq!(
            plan.describe(probe.video.as_ref().unwrap()),
            "h264 High yuv420p 1920x1080 interlaced, converted to H.264 1280 wide with VA-API"
        );
    }

    #[test]
    fn a_copied_films_peak_is_measured_over_its_first_ten_seconds() {
        let mut peak = Peak::default();
        let mut found = None;
        for i in 0..=300 {
            let media_us = i * 41_708;
            let bytes = if (100..148).contains(&i) {
                250_000
            } else {
                100_000
            };
            found = found.or(peak.add(media_us, bytes));
        }
        let kbps = found.expect("five spans of two seconds");
        assert!(
            (40_000..48_000).contains(&kbps),
            "{kbps}: 44 of 48 pictures at 48 Mb/s"
        );
    }

    #[test]
    fn positions_print_as_exact_seconds() {
        assert_eq!(seconds(0), "0.000000");
        assert_eq!(seconds(5_000_001), "5.000001");
        assert_eq!(seconds(7_212_512_000), "7212.512000");
    }
}
