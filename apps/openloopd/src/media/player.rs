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
    AudioFormat, AudioHeader, ClientTime, DeviceProfile, MAX_AUDIO_FRAMES, MAX_MEDIA_CHUNK,
    MediaClock, MediaControl, MediaCue, MediaFrameHeader, MediaHealth, MediaKind, MediaPrefs,
    MediaStarted, MediaVideo, MediaVideoFormat, Message, QualityReason, Resolution, StreamQuality,
    VideoCodec, VideoColor, VideoDecoder, VideoInfo, hdr,
};
use openloop_stream::Headset;
use openloop_stream::link::Route;
use openloop_stream::time::now_ns;

use super::PlayerInput;
use super::mkv::{self, Block, Item, Track, TrackKind};
use super::nal;
use super::places::{self, Allowed, Places, kind_of};
use super::probe::{self, Probe, VideoStream};
use super::quality::{self, Auto, Sample};
use super::srt::{self, Cue};
use super::tools::{self, Encoder, Tools, videotoolbox_rate};
use crate::log;

/// Sound goes this far ahead of when it is heard: room for the link, and little enough that a
/// pause or a seek is heard soon.
const AUDIO_LEAD_US: i64 = 150_000;
/// Pictures go this far ahead of when they are seen, so the headset has decoded them in time.
const VIDEO_LEAD_US: i64 = 500_000;
/// Read this far past the pictures' lead.
const READ_SLACK_US: i64 = 200_000;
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

/// Plays `path` from `start_ms` as playback `session`, on a thread of its own; the controls go
/// to the returned sender. Dropping it stops the playback.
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
                number: track,
                quality: prefs.quality,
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

    /// The headset tone-maps `video`'s HDR, so a conversion can keep it.
    fn keeps_hdr(&self, video: &VideoStream) -> bool {
        video.hdr() && self.shows(video) && self.hevc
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
    /// Stream, and the rate and channels the headset plays.
    audio: Option<(usize, u32, u8)>,
    subtitle: Option<usize>,
    interlaced: bool,
    width: u32,
    /// The pictures carry Dolby Vision, whose units are taken out of a copy.
    dolby_vision: bool,
    quality: QualityPlan,
}

#[derive(Clone, Debug, PartialEq)]
enum Video {
    Copy,
    Hardware(Encoder),
    /// Decoded, tone-mapped to SDR BT.709 when HDR, scaled and encoded as H.264, all by
    /// VideoToolbox; if that fails, copied when the headset decodes it (shown washed out when
    /// HDR), else [`Video::Software`].
    ToneMapped {
        copyable: bool,
    },
    /// Decoded, scaled and encoded as HEVC Main 10 by VideoToolbox, keeping HDR10 for the
    /// headset to tone-map; if that fails, [`Video::ToneMapped`].
    Hdr {
        copyable: bool,
    },
    Software,
}

/// Movies converted on the CPU are made no wider than this, which it can encode in time.
const SOFTWARE_WIDTH: u32 = 1920;
/// Nor on the GPU wider than this, the most H.264 decoders take.
const HARDWARE_WIDTH: u32 = 3840;

impl Plan {
    fn new(probe: &Probe, caps: &Caps, encoder: Option<&Encoder>, quality: QualityPlan) -> Plan {
        let video = probe
            .video
            .as_ref()
            .map(|v| (v.index, Self::video(v, caps, encoder, quality)));
        Plan {
            video,
            audio: probe
                .audio
                .zip(caps.output)
                .map(|(index, (rate, channels))| (index, rate, channels)),
            subtitle: probe.video.as_ref().and(probe.subtitle),
            interlaced: probe.video.as_ref().is_some_and(|v| v.interlaced),
            width: probe.video.as_ref().map_or(0, |v| v.width),
            dolby_vision: probe
                .video
                .as_ref()
                .is_some_and(|v| v.codec == "hevc" && v.dovi_profile.is_some()),
            quality,
        }
    }

    /// The file's own pictures go when the rung is theirs, the headset decodes and shows them,
    /// they are no Dolby Vision profile 5 (whose base layer is IPT, no HDR10) and fit the rate
    /// cap; else VideoToolbox converts them, keeping HDR where the headset tone-maps it.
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
            Some(Encoder::VideoToolbox) if caps.keeps_hdr(v) => Video::Hdr { copyable },
            Some(Encoder::VideoToolbox) if v.hdr() || !original || !within_cap => {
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

    /// The rate a VideoToolbox conversion is made at: the rung's, at most the cap, or for the
    /// file's own size what [`videotoolbox_rate`] gives it.
    fn rate_args(&self, width: u32, hevc: bool) -> Vec<String> {
        let Some(kbps) = self.rung_kbps(hevc) else {
            return videotoolbox_rate(width).map(str::to_owned).to_vec();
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
            hdr10plus: video.hdr10plus && !transcoded,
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
            Some((_, Video::Hardware(encoder))) => format!("converted to H.264 with {encoder:?}"),
            Some((_, Video::ToneMapped { .. })) if video.hdr() => {
                format!("tone-mapped to SDR H.264 {width} wide with VideoToolbox")
            }
            Some((_, Video::ToneMapped { .. })) => {
                format!("converted to H.264 {width} wide with VideoToolbox")
            }
            Some((_, Video::Hdr { .. })) => format!(
                "converted to HEVC Main 10 HDR {width} wide with VideoToolbox, tone-mapped on the \
                 headset"
            ),
            Some((_, Video::Software)) => "converted to H.264 with libx264".to_owned(),
            None => "not sent".to_owned(),
        };
        format!("{source}, {how}")
    }

    /// The plan to try after `ffmpeg` failed before writing anything: without subtitles, then
    /// encoding on the CPU; `None` when nothing is left to drop.
    fn fallback(&self) -> Option<Plan> {
        let mut next = self.clone();
        if next.subtitle.take().is_some() {
            return Some(next);
        }
        match &mut next.video {
            Some((_, how @ Video::Hardware(_))) => *how = Video::Software,
            Some((_, how @ Video::Hdr { .. })) => {
                let Video::Hdr { copyable } = *how else {
                    unreachable!()
                };
                *how = Video::ToneMapped { copyable };
            }
            Some((_, how @ Video::ToneMapped { copyable: true })) => *how = Video::Copy,
            Some((_, how @ Video::ToneMapped { copyable: false })) => *how = Video::Software,
            _ => return None,
        }
        Some(next)
    }

    fn command(&self, tools: &Tools, position_us: i64) -> Command {
        let mut command = tools.ffmpeg();
        match &self.video {
            Some((_, Video::Hardware(encoder))) => encoder.device_args(&mut command),
            Some((_, Video::ToneMapped { .. } | Video::Hdr { .. })) => {
                command.args(["-hwaccel", "videotoolbox"]);
                command.args(["-hwaccel_output_format", "videotoolbox_vld"]);
            }
            _ => {}
        }
        if position_us > 0 {
            command.args(["-ss", &seconds(position_us)]);
        }
        // Timestamps stay the file's own, so every block's time says where in the file it is.
        command.args(["-copyts", "-protocol_whitelist", "fd", "-i", "fd:"]);
        let streams = [
            self.video.as_ref().map(|(i, _)| *i),
            self.audio.map(|(i, _, _)| i),
            self.subtitle,
        ];
        for index in streams.into_iter().flatten() {
            command.args(["-map", &format!("0:{index}")]);
        }
        command.args(self.video_args());
        command.args(self.audio_args());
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

    fn video_args(&self) -> Vec<String> {
        let mut args: Vec<String> = Vec::new();
        let push = |args: &mut Vec<String>, items: &[&str]| {
            args.extend(items.iter().map(|s| (*s).to_owned()));
        };
        match &self.video {
            Some((_, Video::Copy)) => {
                push(&mut args, &["-c:v", "copy"]);
                if self.dolby_vision {
                    // The RPUs (and a profile 7 enhancement layer) out, leaving HDR10 and its
                    // HDR10+ SEI; `nal::strip_dolby_vision` catches what an older ffmpeg leaves.
                    push(
                        &mut args,
                        &["-bsf:v", "dovi_rpu=strip=1,filter_units=remove_types=62|63"],
                    );
                }
            }
            Some((_, Video::Hardware(encoder))) => {
                let width = self.target_width(HARDWARE_WIDTH);
                args.extend(encoder.encode_args(&self.filters(width), width));
                args.extend(["-g".to_owned(), "48".to_owned()]);
            }
            Some((_, how @ (Video::ToneMapped { .. } | Video::Hdr { .. }))) => {
                // The frames stay on the GPU: deinterlaced and converted there, then encoded.
                let hdr = matches!(how, Video::Hdr { .. });
                let width = self.target_width(HARDWARE_WIDTH);
                let mut filters = Vec::new();
                if self.interlaced {
                    filters.push("yadif_videotoolbox=mode=send_frame".to_owned());
                }
                let size = if self.width > width {
                    format!("w={width}:h=-2")
                } else {
                    String::new()
                };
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
                if !filters.is_empty() {
                    args.extend(["-vf".to_owned(), filters.join(",")]);
                }
                if hdr {
                    push(
                        &mut args,
                        &["-c:v", "hevc_videotoolbox", "-profile:v", "main10"],
                    );
                } else {
                    push(&mut args, &["-c:v", "h264_videotoolbox"]);
                }
                args.extend(self.rate_args(width, hdr));
                args.extend(["-realtime", "1", "-g", "48"].map(str::to_owned));
                if hdr {
                    args.extend(
                        [
                            "-color_primaries",
                            "bt2020",
                            "-color_trc",
                            "smpte2084",
                            "-colorspace",
                            "bt2020nc",
                        ]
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
                args.extend(["-vf".to_owned(), filters]);
                args.extend(
                    [
                        "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-g", "48",
                    ]
                    .map(str::to_owned),
                );
            }
            None => {}
        }
        args
    }

    fn audio_args(&self) -> Vec<String> {
        match self.audio {
            Some((_, rate, channels)) => vec![
                "-c:a".into(),
                "pcm_s16le".into(),
                "-ar".into(),
                rate.to_string(),
                "-ac".into(),
                channels.to_string(),
            ],
            None => Vec::new(),
        }
    }

    fn subtitle_args(&self) -> Vec<String> {
        match self.subtitle {
            Some(_) => vec!["-c:s".into(), "srt".into()],
            None => Vec::new(),
        }
    }

    /// The CPU filters before an encoder: deinterlacing, and narrowing to `widest`.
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
    /// Which of the folder's songs, from 1, and of how many; 0 for a movie.
    number: (u16, u16),
    /// What the wearer asked of a movie's stream when it started.
    quality: StreamQuality,
}

/// How a segment ended.
enum Then {
    Seek {
        position_us: i64,
        paused: bool,
    },
    /// The plan changes, from where the movie is.
    Replan {
        position_us: i64,
        paused: bool,
    },
    /// `ffmpeg` failed before it wrote a block.
    Retry(String),
    End(End),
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
        let mut auto = Auto::new(
            self.quality,
            probe.video.as_ref().map_or(0, |v| v.width),
            probe.video.as_ref().map_or(0, |v| v.kbps),
            probe.video.as_ref().is_some_and(|v| caps.keeps_hdr(v)),
            quality::link_prior_kbps(route),
            now_ms(),
        );
        let encoder = tools.encoder.as_ref();
        let mut plan = plan_for(&probe, &caps, encoder, &auto);
        if plan.video.is_none() && plan.audio.is_none() {
            return End::Failed(if probe.audio.is_some() {
                "the headset plays no sound".into()
            } else {
                "nothing in it can be played".into()
            });
        }
        if let Some(video) = &probe.video {
            log!("media: playing {}: {}", path.text(), plan.describe(video));
        }
        let sidecar = if plan.video.is_some() && plan.subtitle.is_none() {
            srt::beside(&self.ctx.places, path)
        } else {
            Vec::new()
        };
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
                &sidecar,
                segment,
                position_us,
                &mut auto,
            );
            if paused {
                pacer.pause(now_ns());
            }
            let then = pacer.run(&mut run, path, &mut announced);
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
                    plan = plan_for(&probe, &caps, encoder, &auto);
                    auto.moved(now_ms());
                    if let Some(video) = &probe.video {
                        log!(
                            "media: from {:.3} s at {:?} ({:?}): {}",
                            position_us as f64 / 1e6,
                            auto.rung(),
                            auto.reason(),
                            plan.describe(video)
                        );
                    }
                }
                Then::Retry(why) => match plan.fallback() {
                    Some(next) => {
                        log!("media: {why}; trying again with less");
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

/// The plan for `auto`'s rung; a file the headset cannot decode as it is says so.
fn plan_for(probe: &Probe, caps: &Caps, encoder: Option<&Encoder>, auto: &Auto) -> Plan {
    let asked = auto.asked();
    let mut quality = QualityPlan {
        rung: auto.rung(),
        max_kbps: asked.max_kbps,
        reason: auto.reason(),
    };
    let plan = Plan::new(probe, caps, encoder, quality);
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
    audio: Option<u64>,
    subtitle: Option<u64>,
    /// Parameter sets, Annex-B, and the size of the units' length prefixes.
    config: Vec<u8>,
    prefix: usize,
    hevc: bool,
    rate: f64,
    channels: usize,
}

/// One segment's pacing: reads ahead of the media clock and sends each thing when it is due.
struct Pacer<'a> {
    playback: &'a Playback<'a>,
    probe: &'a Probe,
    plan: &'a Plan,
    sidecar: &'a [Cue],
    sidecar_at: usize,
    segment: u32,
    start_us: i64,
    clock: Clock,
    /// When the pause takes effect, host time.
    paused_ns: i64,
    tracks: Option<Tracks>,
    video: VecDeque<VideoUnit>,
    audio: VecDeque<AudioUnit>,
    cues: VecDeque<Cue>,
    /// Media time of the newest block read.
    newest_us: i64,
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
    /// When `ffmpeg` was started, and how long after it the tracks and the first picture came,
    /// for the log of the segment's start.
    spawned: Instant,
    tracks_after: Option<Duration>,
    picture_after: Option<Duration>,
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
    fn new(
        playback: &'a Playback<'a>,
        probe: &'a Probe,
        plan: &'a Plan,
        sidecar: &'a [Cue],
        segment: u32,
        start_us: i64,
        auto: &'a mut Auto,
    ) -> Self {
        Pacer {
            playback,
            probe,
            plan,
            sidecar,
            sidecar_at: sidecar.partition_point(|c| c.end_us <= start_us),
            segment,
            start_us,
            clock: Clock::Unset,
            paused_ns: 0,
            tracks: None,
            video: VecDeque::new(),
            audio: VecDeque::new(),
            cues: VecDeque::new(),
            newest_us: i64::MIN,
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
            spawned: Instant::now(),
            tracks_after: None,
            picture_after: None,
            not_random_access: 0,
            keys: Keys::default(),
            auto,
            sent_bytes: 0,
            send_ns: 0,
            window_ns: now_ns(),
            lead_min_us: None,
            peak: Peak::default(),
        }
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
            let wanted = match self.media_now(now_ns()) {
                None => true,
                Some(now_us) => self.newest_us < now_us + VIDEO_LEAD_US + READ_SLACK_US,
            };
            if !wanted {
                break;
            }
            let Some(read) = run.try_next() else {
                break;
            };
            match read {
                Read::Tracks(tracks) => {
                    if let Err(why) = self.tracks(&tracks, path, announced) {
                        return Some(Then::End(End::Failed(why)));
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

    /// The first picture or sound at or after the segment's position has been read.
    fn reached_start(&self) -> bool {
        self.video
            .back()
            .is_some_and(|v| v.media_us >= self.start_us)
            || !self.audio.is_empty()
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
             ffmpeg started, shown {} ms on; {} keyframes passed over as no random access",
            self.segment,
            self.start_us as f64 / 1e6,
            ms(self.tracks_after),
            ms(self.picture_after),
            self.spawned.elapsed().as_millis(),
            preroll / 1000,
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
    ) -> Result<(), String> {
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
                other => return Err(format!("ffmpeg wrote {other} pictures")),
            };
            let (config, prefix) = parsed.unwrap_or((Vec::new(), 4));
            found.video = Some(video.number);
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
                self.headset().send(&Message::MediaStarted(started.clone()));
                *announced = Some(started);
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
            self.first_video_us.get_or_insert(media_us);
            self.picture_after.get_or_insert(self.spawned.elapsed());
            self.end_us = self.end_us.max(media_us + FRAME_US);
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
        } else if Some(block.track) == tracks.subtitle {
            let end_us = block
                .duration_ns
                .map_or(media_us + CUE_US, |d| media_us + d / 1000);
            for frame in &block.frames {
                let text = srt::clean(&String::from_utf8_lossy(frame));
                if !text.is_empty() {
                    self.cues.push_back(Cue {
                        start_us: media_us,
                        end_us,
                        text,
                    });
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
            self.send_cue(&cue);
        }
        while let Some(cue) = self.sidecar.get(self.sidecar_at)
            && cue.start_us <= horizon
        {
            self.sidecar_at += 1;
            self.send_cue(cue);
        }
        if let (Clock::Running { .. }, Some(now_us)) = (self.clock, self.media_now(now))
            && !self.eof
        {
            let lead = self.newest_us - now_us;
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
        self.send_ns += now_ns() - started;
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
        let Some((_, wire_rate, wire_channels)) = self.plan.audio else {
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
            PlayerInput::Tracks(choice) => {
                log!("media: tracks are not chosen in this build: {choice:?}");
                None
            }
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
                log!("media: {reason:?}: to {rung:?} after {health:?}");
                self.end_sound();
                Some(here)
            }
        }
    }

    /// What the last second of sending was, with the headset's `health` of it.
    fn sample(&mut self, health: &MediaHealth, now: i64) -> Sample {
        let window = (now - self.window_ns).max(1);
        let kbps = |bytes: u64, ns: i64| {
            u32::try_from(bytes * 8 * 1_000_000 / ns.max(1) as u64).unwrap_or(u32::MAX)
        };
        let converted = !matches!(self.plan.video, Some((_, Video::Copy)) | None);
        let sample = Sample {
            health: *health,
            link_kbps: (self.send_ns as f64 >= LINK_BOUND * window as f64)
                .then(|| kbps(self.sent_bytes, self.send_ns)),
            sent_kbps: kbps(self.sent_bytes, window),
            mac_behind: converted && self.lead_min_us.is_some_and(|l| l < VIDEO_LEAD_US / 2),
        };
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
        if !self.eof && self.newest_us < now_us + VIDEO_LEAD_US + READ_SLACK_US {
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
        if let Some(c) = self.sidecar.get(self.sidecar_at) {
            due(c.start_us - VIDEO_LEAD_US);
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
                transfer: String::new(),
                frame_rate: (24_000, 1001),
                kbps: 20_000,
                ..VideoStream::default()
            }),
            audio: Some(1),
            subtitle: Some(2),
            ..Probe::default()
        }
    }

    #[test]
    fn the_log_says_whether_the_headset_decodes_the_files_own_pictures() {
        let copied = movie("h264", "High", "yuv420p", 1280);
        let plan = Plan::new(
            &copied,
            &caps(true, Some((48_000, 2))),
            None,
            QualityPlan::default(),
        );
        assert_eq!(
            plan.describe(copied.video.as_ref().unwrap()),
            "h264 High yuv420p 1280x720, sent as it is"
        );
        let converted = movie("mpeg4", "Simple", "yuv420p", 1920);
        let plan = Plan::new(
            &converted,
            &caps(true, None),
            Some(&Encoder::VideoToolbox),
            QualityPlan::default(),
        );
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
            encoder: Some(Encoder::Vaapi("/dev/dri/renderD128".into())),
        }
    }

    #[test]
    fn a_movie_the_headset_decodes_is_copied_from_its_position() {
        let plan = Plan::new(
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
        let encoder = Encoder::Vaapi("/dev/dri/renderD128".into());
        let plan = Plan::new(
            &probe,
            &caps(false, None),
            Some(&encoder),
            QualityPlan::default(),
        );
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
        let hd = Plan::new(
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
        let big = Plan::new(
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
        let plan = Plan::new(
            &probe,
            &caps(true, None),
            mac.encoder.as_ref(),
            QualityPlan::default(),
        );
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
        let linux = Plan::new(
            &probe,
            &caps(true, None),
            tools().encoder.as_ref(),
            QualityPlan::default(),
        );
        assert_eq!(linux.video, Some((0, Video::Copy)));
        // An HDR picture too wide to copy is scaled on the GPU, and falls back to the CPU.
        let mut wide = movie("hevc", "Main 10", "yuv420p10le", 7680);
        wide.video.as_mut().unwrap().transfer = "arib-std-b67".into();
        let plan = Plan::new(
            &wide,
            &caps(false, None),
            mac.encoder.as_ref(),
            QualityPlan::default(),
        );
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
        let plan = Plan::new(
            &song,
            &caps(true, Some((44_100, 1))),
            None,
            QualityPlan::default(),
        );
        let args = args(&plan.command(&tools(), 0)).join(" ");
        assert!(
            args.contains("-map 0:0 -c:a pcm_s16le -ar 44100 -ac 1 -max"),
            "{args}"
        );
        assert!(!args.contains("-ss"), "{args}");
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
        probe.subtitle = None;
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
        let plan = Plan::new(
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

        let sdr_headset = Plan::new(&probe, &quest_3(0), mac, at(Resolution::Original, 0));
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
        let plan = Plan::new(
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
                "-vf scale_vt=w=1920:h=-2 -c:v hevc_videotoolbox -profile:v main10 -b:v 12000k \
                 -maxrate 18000k -bufsize 24000k -realtime 1 -g 48 -color_primaries bt2020 \
                 -color_trc smpte2084 -colorspace bt2020nc"
            ),
            "{args}"
        );
        assert!(
            !args.contains("dovi"),
            "a conversion carries no RPUs: {args}"
        );
        let info = plan.video_info(video);
        assert_eq!((info.rung, info.kbps), (Resolution::P1080, 12_000));
        assert!(
            info.transcoded && !info.hdr10plus,
            "HDR10+ is lost in the conversion"
        );
        assert_eq!(info.mastering, video.mastering, "the static metadata stays");
        assert!(plan.describe(video).ends_with(
            "converted to HEVC Main 10 HDR 1920 wide with VideoToolbox, tone-mapped on the headset"
        ));

        let sdr = Plan::new(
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
        assert_eq!(fallback.fallback().unwrap().video, Some((0, Video::Copy)));
    }

    #[test]
    fn a_cap_below_the_files_rate_converts_at_the_cap() {
        let probe = spider_verse();
        let mac = Some(&Encoder::VideoToolbox);
        let plan = Plan::new(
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
        let roomy = Plan::new(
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
        let plan = Plan::new(&probe, &quest_3(hdr::PQ), mac, at(Resolution::Original, 0));
        assert_eq!(plan.video, Some((0, Video::Hdr { copyable: false })));

        let mut eight_k = spider_verse();
        let video = eight_k.video.as_mut().unwrap();
        (video.width, video.height) = (7680, 4320);
        video.frame_rate = (60, 1);
        let auto = Auto::new(StreamQuality::default(), 7680, 80_000, true, 300_000, 0);
        let plan = plan_for(&eight_k, &quest_3(hdr::PQ), mac, &auto);
        assert_eq!(
            plan.video,
            Some((0, Video::Hdr { copyable: false })),
            "past the pixel rate"
        );
        assert_eq!(plan.quality.reason, QualityReason::Undecodable);
        assert!(args_of(&plan.command(&tools(), 0)).contains("scale_vt=w=3840:h=-2"));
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
