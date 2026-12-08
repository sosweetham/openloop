//! A movie's pictures on the headset (docs/ARCHITECTURE.md § Media): MediaCodec decodes them
//! into an `AImageReader` as they come, and each is released to the reader only once the media
//! clock has come to it, so the reader's newest image is always the one to show.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use ndk::hardware_buffer::HardwareBufferUsage;
use ndk::media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
    MediaFormat, OutputBuffer,
};
use ndk::native_window::NativeWindow;
use openloop_protocol::{ClientTime, MediaClock, MediaVideoFormat, VideoCodec, VideoInfo};

use crate::debug;
use crate::hdr10plus;
use crate::media::{Cadence, Grid, Pace, Unit, pace, pace_on, shown_at};
use crate::nal;
use crate::net::now_ns;
use crate::screen::Rect;

/// Units waiting behind a decoder that has stopped taking them are dropped past this many, up to
/// the next keyframe.
const MAX_WAITING: usize = 600;
/// Decoded pictures held for their time: the one due next, and the one after it, by which the
/// first is known to be late. Each is one of the decoder's own buffers, which it cannot decode
/// into while it is held. `debug.openloop.movie_ready` overrides it.
const MAX_READY: usize = 2;
const POLL: Duration = Duration::from_millis(2);
/// The reader's images acquired at once: the one bound to the render thread's texture, which the
/// glow samples too; the newer one `acquire_latest_image` takes before letting that go; and two
/// more for those let go whose GPU fence (`AImage_deleteAsync`) has not yet signalled. Pictures
/// the pacer released and the reader has not acquired stay queued in the reader's queue, as do
/// the decoder's own buffers, its DPB and the pictures it holds out, which MediaCodec sizes.
/// `debug.openloop.movie_images` overrides it.
const IMAGES: i32 = 1 + 1 + 2;
/// Units in the decoder, fed and not yet come out, at first and at least. A decoder that buffers
/// more to put pictures in order (B-pyramids, a stream with no `max_dec_frame_buffering`) shows
/// it by giving nothing while this many are in and the first of them is due within [`DUE_SOON`]
/// and the reader has room; it is then given one more each [`STARVED`], up to its reordering
/// and [`ROOM_AHEAD`] more, and one fewer after each [`CALM`] it has not starved, down to its
/// reordering and two. A picture merely not due yet asks for no more. Feeding all the movie
/// sent, as far as half a second ahead, would let it decode that far ahead into every buffer it
/// has, and starve itself (`queueOutputs: Allocation failed`). `debug.openloop.movie_ahead_max`
/// overrides [`MOST_AHEAD`].
const FIRST_AHEAD: usize = 6;
const MOST_AHEAD: usize = 32;
const ROOM_AHEAD: usize = 8;
const CALM: Duration = Duration::from_secs(2);
const STARVED: Duration = Duration::from_millis(40);
/// HDR10+ scene peaks kept for the pictures in the decoder and ready.
const PEAKS: usize = 64;
/// HDR10+ scene peaks kept of the pictures last released to the reader, which holds at most
/// a few images.
const RELEASED_PEAKS: usize = 8;
/// Room for an HDR10+ SEI with others beside it: a UHD disc's are under 3 KB.
const SEI_CAPACITY: usize = 4096;
const DUE_SOON_NS: i64 = 20_000_000;
/// Until the render thread has measured its own.
const FIRST_LEAD_NS: i64 = 30_000_000;
/// What became of the units and pictures is logged this often while the movie plays.
const TALLY_EVERY: Duration = Duration::from_secs(5);
/// MediaCodec's `BUFFER_FLAG_KEY_FRAME` and `BUFFER_FLAG_CODEC_CONFIG`.
const KEY_FRAME: u32 = 1;
const CODEC_CONFIG: u32 = 2;
/// No crop from the decoder yet.
const NO_CROP: u64 = u64::MAX;

enum Input {
    Unit(Unit),
    Clock(MediaClock),
}

/// Between the render thread and the movie's.
struct Shared {
    /// How long after its release a picture is seen, nanoseconds, as the render thread found it.
    lead: AtomicI64,
    /// The display frame the render thread last took a picture for, and the display's period;
    /// a period of 0 until it has.
    display_ns: AtomicI64,
    period_ns: AtomicI64,
    /// The decoder's crop, [`pack`]ed, or [`NO_CROP`].
    crop: AtomicU64,
    /// The render thread holds every image the reader has: no picture released now can be taken.
    reader_full: AtomicBool,
    /// The HDR10+ peak of the picture last released to be shown, cd/m², as `f32` bits; 0 for
    /// none.
    scene_peak: AtomicU32,
    /// The pictures last released, each its time's low 32 bits of microseconds over its peak's
    /// `f32` bits, so the render thread takes the peak of the picture it acquired, not of one
    /// released since.
    released_peaks: [AtomicU64; RELEASED_PEAKS],
    next_released: AtomicUsize,
    counts: Counts,
}

/// What became of the movie's pictures since [`Movie::health`] last took them.
#[derive(Default)]
struct Counts {
    fed: AtomicU32,
    decoded: AtomicU32,
    shown: AtomicU32,
    passed: AtomicU32,
    late: AtomicU32,
    late_out: AtomicU32,
    starved: AtomicU32,
    waiting_max: AtomicU32,
    ahead_max: AtomicU32,
    decode_us: AtomicU64,
    decode_us_max: AtomicU32,
}

/// [`Counts`] taken.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Health {
    pub fed: u32,
    pub decoded: u32,
    pub shown: u32,
    pub passed: u32,
    pub late: u32,
    pub late_out: u32,
    pub starved: u32,
    pub waiting_max: u32,
    pub ahead_max: u32,
    pub decode_ms_mean: f32,
    pub decode_ms_max: f32,
}

/// What a movie's decoder may hold, by default or as `debug.openloop.movie_*` say.
#[derive(Clone, Copy)]
struct Room {
    ready: usize,
    images: i32,
    most_ahead: usize,
}

impl Room {
    fn now() -> Self {
        let number = |name: &str, default: usize, least: usize| {
            debug::property(name)
                .parse::<usize>()
                .ok()
                .filter(|&n| (least..=64).contains(&n))
                .unwrap_or(default)
        };
        let room = Self {
            ready: number("movie_ready", MAX_READY, 1),
            images: number("movie_images", IMAGES as usize, 2) as i32,
            most_ahead: number("movie_ahead_max", MOST_AHEAD, FIRST_AHEAD),
        };
        if (room.ready, room.images, room.most_ahead) != (MAX_READY, IMAGES, MOST_AHEAD) {
            log::info!(
                "movie room: {} ready, {} images, {} ahead at most",
                room.ready,
                room.images,
                room.most_ahead
            );
        }
        room
    }
}

pub struct Movie {
    input: Sender<Input>,
    shared: Arc<Shared>,
    reader: ImageReader,
    /// Units of earlier segments are another decoder's.
    from_segment: u32,
    /// Whether the decoder opened, until its thread has said; units wait for it meanwhile.
    opening: Option<Receiver<Result<(), String>>>,
}

impl Movie {
    /// A decoder for `format`, about which `info` says more, from `segment` on: the movie of a
    /// `MediaStarted` or a `MediaVideo` that came at `started`, whose clock was last `clock`.
    pub fn new(
        format: &MediaVideoFormat,
        info: &VideoInfo,
        segment: u32,
        clock: Option<MediaClock>,
        started: Instant,
    ) -> Result<Self, String> {
        let (mime, hevc) = match format.codec {
            VideoCodec::H264 => ("video/avc", false),
            VideoCodec::Hevc => ("video/hevc", true),
            VideoCodec::Other(code) => return Err(format!("no decoder for video codec {code}")),
        };
        let room = Room::now();
        let (width, height) = (format.width as i32, format.height as i32);
        let reader = ImageReader::new_with_usage(
            width,
            height,
            ImageFormat::PRIVATE,
            HardwareBufferUsage::GPU_SAMPLED_IMAGE,
            room.images,
        )
        .map_err(|e| format!("image reader: {e:?}"))?;
        let window = reader
            .window()
            .map_err(|e| format!("image reader window: {e:?}"))?;
        let (input, rx) = mpsc::channel();
        let (opened, first) = mpsc::channel();
        let shared = Arc::new(Shared {
            lead: AtomicI64::new(FIRST_LEAD_NS),
            display_ns: AtomicI64::new(0),
            period_ns: AtomicI64::new(0),
            crop: AtomicU64::new(NO_CROP),
            reader_full: AtomicBool::new(false),
            scene_peak: AtomicU32::new(0),
            released_peaks: std::array::from_fn(|_| AtomicU64::new(0)),
            next_released: AtomicUsize::new(0),
            counts: Counts::default(),
        });
        let theirs = shared.clone();
        let config = format.config.clone();
        let fps = match info.frame_rate {
            (num, den) if num > 0 && den > 0 => Some(num as f32 / den as f32),
            _ => None,
        };
        let hdr10plus = info.hdr10plus && hevc;
        let opening = Opening {
            mime,
            width,
            height,
            config: config.len(),
            fps,
        };
        // MediaCodec is not Send, so it is created and owned by its thread.
        thread::Builder::new()
            .name("openloop-movie".into())
            .spawn(move || match open(&window, &opening) {
                Ok(codec) => {
                    let _ = opened.send(Ok(()));
                    let mut pacer = Pacer::new(config, hevc, started, room);
                    pacer.clock = clock;
                    pacer.from_segment = segment;
                    pacer.hdr10plus = hdr10plus;
                    pacer.run(&codec, &rx, &theirs);
                }
                Err(e) => {
                    let _ = opened.send(Err(e));
                }
            })
            .map_err(|e| format!("movie thread: {e}"))?;
        // MediaCodec's configure and start take tens of milliseconds: they are not waited for
        // here, on the render thread, but reported by `failed`.
        Ok(Self {
            input,
            shared,
            reader,
            from_segment: segment,
            opening: Some(first),
        })
    }

    /// Why the decoder could not be opened, once its thread says it could not.
    pub fn failed(&mut self) -> Option<String> {
        let result = match self.opening.as_ref()?.try_recv() {
            Ok(result) => result.err(),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Some("movie thread exited".to_owned()),
        };
        self.opening = None;
        result
    }

    pub fn submit(&self, unit: Unit) {
        if unit.segment >= self.from_segment {
            let _ = self.input.send(Input::Unit(unit));
        }
    }

    pub fn clock(&self, clock: MediaClock) {
        let _ = self.input.send(Input::Clock(clock));
    }

    /// A picture taken by [`Movie::latest`] now is seen `ns` from now, give or take half a
    /// display frame.
    pub fn set_lead(&self, ns: i64) {
        self.shared.lead.store(ns, Ordering::Relaxed);
    }

    /// [`Movie::latest`] was just called for the display frame at `display`, of `period_ns`.
    pub fn took_for(&self, display: ClientTime, period_ns: i64) {
        self.shared.display_ns.store(display.0, Ordering::Relaxed);
        self.shared.period_ns.store(period_ns, Ordering::Release);
    }

    /// The visible part of the decoder's pictures, as its output format last said.
    pub fn crop(&self) -> Option<Rect> {
        unpack(self.shared.crop.load(Ordering::Relaxed))
    }

    /// The picture to show, when there is a new one.
    pub fn latest(&self) -> Option<Image> {
        let (image, full) = match self.reader.acquire_latest_image() {
            Ok(AcquireResult::Image(image)) => (Some(image), false),
            Ok(AcquireResult::MaxImagesAcquired) => (None, true),
            _ => (None, false),
        };
        self.shared.reader_full.store(full, Ordering::Relaxed);
        image
    }

    /// The HDR10+ peak of the picture acquired with the reader's timestamp `timestamp_ns`
    /// (its presentation time), else of the newest picture released to be shown, cd/m².
    pub fn scene_peak(&self, timestamp_ns: Option<i64>) -> Option<f32> {
        let released = timestamp_ns.and_then(|ns| {
            let key = released_key(ns / 1000);
            self.shared
                .released_peaks
                .iter()
                .map(|entry| entry.load(Ordering::Acquire))
                .find(|entry| (entry >> 32) as u32 == key)
                .map(|entry| entry as u32)
        });
        let bits = released.unwrap_or_else(|| self.shared.scene_peak.load(Ordering::Relaxed));
        (bits != 0).then(|| f32::from_bits(bits))
    }

    /// What became of the pictures since the last call.
    pub fn health(&self) -> Health {
        let c = &self.shared.counts;
        let take = |n: &AtomicU32| n.swap(0, Ordering::Relaxed);
        let decoded = take(&c.decoded);
        let decode_us = c.decode_us.swap(0, Ordering::Relaxed);
        Health {
            fed: take(&c.fed),
            decoded,
            shown: take(&c.shown),
            passed: take(&c.passed),
            late: take(&c.late),
            late_out: take(&c.late_out),
            starved: take(&c.starved),
            waiting_max: take(&c.waiting_max),
            ahead_max: take(&c.ahead_max),
            decode_ms_mean: decode_us as f32 / 1000.0 / decoded.max(1) as f32,
            decode_ms_max: take(&c.decode_us_max) as f32 / 1000.0,
        }
    }
}

struct Opening {
    mime: &'static str,
    width: i32,
    height: i32,
    config: usize,
    fps: Option<f32>,
}

fn open(window: &NativeWindow, opening: &Opening) -> Result<MediaCodec, String> {
    let &Opening {
        mime,
        width,
        height,
        config,
        fps,
    } = opening;
    let codec =
        MediaCodec::from_decoder_type(mime).ok_or_else(|| format!("no decoder for {mime}"))?;
    let mut format = MediaFormat::new();
    format.set_str("mime", mime);
    format.set_i32("width", width);
    format.set_i32("height", height);
    // A keyframe of a film can outgrow the decoder's guess at its input buffers.
    format.set_i32("max-input-size", max_input_size(width, height, config));
    format.set_i32("priority", 0);
    // After a seek the run-up from the keyframe is decoded faster than it plays; how far ahead of
    // the picture on show it decodes is held by the units fed (`FIRST_AHEAD`). No `low-latency`:
    // pictures are paced by the media clock half a second behind what is sent, and a Qualcomm
    // decoder in low latency gives pictures in decoding order, which shows a film's B-frames out
    // of order.
    format.set_i32("operating-rate", i16::MAX as i32);
    if let Some(fps) = fps {
        format.set_f32("frame-rate", fps);
    }
    codec
        .configure(&format, Some(window), MediaCodecDirection::Decoder)
        .map_err(|e| format!("configure {mime} {width}x{height}: {e:?}"))?;
    codec.start().map_err(|e| format!("start: {e:?}"))?;
    Ok(codec)
}

/// Room for any access unit of a `width` by `height` picture with `config` bytes of parameter
/// sets in front: H.264 and HEVC bound a coded picture by its raw 4:2:0 samples (a picture of
/// PCM blocks), half again a byte a pixel, and the slack covers slice and NAL headers.
fn max_input_size(width: i32, height: i32, config: usize) -> i32 {
    let raw = i64::from(width.max(0)) * i64::from(height.max(0)) * 3 / 2;
    let size = raw + raw / 16 + (64 << 10) + config as i64;
    i32::try_from(size.max(1 << 20)).unwrap_or(i32::MAX)
}

/// The decoder's crop in `format`: `crop`, or `crop-left` and the rest (MediaFormat's
/// `KEY_CROP_*`), whose right and bottom are inclusive.
fn crop(format: &MediaFormat) -> Option<Rect> {
    let (left, top, right, bottom) = format.rect("crop").or_else(|| {
        Some((
            format.i32("crop-left")?,
            format.i32("crop-top")?,
            format.i32("crop-right")?,
            format.i32("crop-bottom")?,
        ))
    })?;
    Some(Rect {
        left,
        top,
        right: right + 1,
        bottom: bottom + 1,
    })
}

fn pack(rect: Option<Rect>) -> u64 {
    let side = |v: i32| u64::from(u16::try_from(v).unwrap_or(0));
    rect.filter(|r| {
        [r.left, r.top, r.right, r.bottom]
            .iter()
            .all(|v| (0..=0xfffe).contains(v))
    })
    .map_or(NO_CROP, |r| {
        side(r.left) << 48 | side(r.top) << 32 | side(r.right) << 16 | side(r.bottom)
    })
}

/// A picture's time, microseconds, as [`Shared::released_peaks`] keys it.
fn released_key(pts_us: i64) -> u32 {
    pts_us as u32
}

fn unpack(packed: u64) -> Option<Rect> {
    let side = |shift: u32| i32::from((packed >> shift) as u16);
    (packed != NO_CROP).then(|| Rect {
        left: side(48),
        top: side(32),
        right: side(16),
        bottom: side(0),
    })
}

struct Pacer {
    /// The parameter sets, Annex-B, given the decoder as codec config before the first keyframe
    /// after each flush.
    config: Vec<u8>,
    hevc: bool,
    waiting: VecDeque<Unit>,
    /// The latest clock, of whichever segment.
    clock: Option<MediaClock>,
    /// The segment the decoder is decoding.
    segment: Option<u32>,
    /// Units are dropped until a keyframe.
    want_key: bool,
    /// The parameter sets go before the next unit.
    with_config: bool,
    /// The time of the keyframe decoding last started at: pictures before it are its leading
    /// pictures, which may refer to pictures before it and so are never shown (an open GOP's
    /// B-frames after a recovery point, an HEVC CRA's RASL pictures).
    entry_us: Option<i64>,
    /// Decoding started at an HEVC CRA: its RASL pictures are dropped until the next IRAP.
    skip_rasl: bool,
    /// The times of the units in the decoder, fed and not yet come out, and when each was fed. A
    /// decoder gives pictures in order of their times, so one that comes out at `t` leaves none
    /// behind at or before `t`.
    in_codec: Vec<(i64, Instant)>,
    ahead: usize,
    /// The most units the decoder held behind a picture it gave while starving: how far it
    /// reorders.
    reorder: usize,
    /// When a picture last came out, or the decoder was last given more room.
    last_out: Instant,
    /// When the decoder last starved, or was last given less room.
    calm_since: Instant,
    /// Nothing was ready and the first in the decoder was due, on the last turn.
    starving: bool,
    room: Room,
    /// Units of segments before this are another decoder's.
    from_segment: u32,
    /// The units carry HDR10+ metadata.
    hdr10plus: bool,
    /// HDR10+ scene peaks by time, oldest overwritten.
    peaks: [(i64, f32); PEAKS],
    next_peak: usize,
    /// An SEI's unescaped bytes, kept so reading peaks does not allocate.
    sei: Vec<u8>,
    /// The display frames pictures are given to.
    cadence: Cadence,
    started: Instant,
    told: Told,
    tally: Tally,
}

/// The first of each thing at a movie's start, logged with the time since its `MediaStarted`.
#[derive(Default)]
struct Told {
    fed: bool,
    format: bool,
    decoded: bool,
}

/// What became of a movie's units and pictures, logged every [`TALLY_EVERY`] and when it ends: a
/// report of artefacts starts from whether units were lost before the decoder or pictures after
/// it.
#[derive(Debug, Default, Clone, PartialEq)]
struct Tally {
    fed: u64,
    keyframes: u64,
    /// Units dropped on the way in, and those after them up to a keyframe.
    dropped: u64,
    /// RASL units dropped after decoding started at a CRA.
    rasl: u64,
    decoded: u64,
    shown: u64,
    /// Decoded but let go unseen: run-up from a keyframe, or late.
    passed: u64,
    /// Shown more than half a display frame after their time.
    late: u64,
    /// Came out of the decoder after their time.
    late_out: u64,
    /// Stretches of [`STARVED`] with nothing ready, the first in the decoder due and the reader
    /// with room.
    starved: u64,
    /// Leading pictures of the keyframe decoding started at, let go unseen.
    leading: u64,
    /// The fewest and the most units the decoder has been let hold at once.
    ahead_min: usize,
    ahead_max: usize,
}

impl Pacer {
    fn new(config: Vec<u8>, hevc: bool, started: Instant, room: Room) -> Self {
        Self {
            config,
            hevc,
            waiting: VecDeque::new(),
            clock: None,
            segment: None,
            want_key: true,
            with_config: true,
            entry_us: None,
            skip_rasl: false,
            in_codec: Vec::with_capacity(room.most_ahead + 1),
            ahead: FIRST_AHEAD,
            reorder: 0,
            last_out: Instant::now(),
            calm_since: Instant::now(),
            starving: false,
            room,
            from_segment: 0,
            hdr10plus: false,
            peaks: [(i64::MIN, 0.0); PEAKS],
            next_peak: 0,
            sei: Vec::with_capacity(SEI_CAPACITY),
            cadence: Cadence::default(),
            started,
            told: Told::default(),
            tally: Tally {
                ahead_min: FIRST_AHEAD,
                ahead_max: FIRST_AHEAD,
                ..Tally::default()
            },
        }
    }

    /// The least the decoder is let hold: what it reorders and two, and never under
    /// [`FIRST_AHEAD`].
    fn least_ahead(&self) -> usize {
        FIRST_AHEAD.max(self.reorder + 2).min(self.room.most_ahead)
    }

    fn most_ahead(&self) -> usize {
        (self.reorder + ROOM_AHEAD)
            .min(self.room.most_ahead)
            .max(self.least_ahead())
    }

    fn peak_of(&self, pts: i64) -> Option<f32> {
        self.peaks
            .iter()
            .find(|(t, _)| *t == pts)
            .map(|(_, peak)| *peak)
    }

    fn since_start(&self) -> u128 {
        self.started.elapsed().as_millis()
    }

    fn run(mut self, codec: &MediaCodec, rx: &Receiver<Input>, shared: &Shared) {
        let max_ready = self.room.ready;
        let mut ready: VecDeque<(OutputBuffer<'_>, i64)> = VecDeque::with_capacity(max_ready);
        let mut times = Vec::with_capacity(max_ready);
        let mut tallied = (Instant::now(), Tally::default());
        let counts = &shared.counts;
        let mut starved_at: Option<Instant> = None;
        let count = |n: &AtomicU32, by: u64| {
            n.fetch_add(by as u32, Ordering::Relaxed);
        };
        loop {
            match rx.recv_timeout(POLL) {
                Ok(input) => self.take(input, codec, &mut ready),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    log::info!("movie ended: {:?}", self.tally);
                    return;
                }
            }
            while let Ok(input) = rx.try_recv() {
                self.take(input, codec, &mut ready);
            }
            let clock = self.clock.filter(|c| Some(c.segment) == self.segment);
            let now = now_ns();
            let due_by = ClientTime(now + shared.lead.load(Ordering::Relaxed));
            self.starving = ready.is_empty()
                && self.first_due(clock.as_ref(), due_by)
                && !shared.reader_full.load(Ordering::Relaxed);
            // Counted once a stretch, and again each STARVED it lasts, while the clock runs.
            if self.starving && clock.is_some() {
                let again = starved_at.is_none_or(|at: Instant| at.elapsed() >= STARVED);
                if again {
                    self.tally.starved += 1;
                    count(&counts.starved, 1);
                    starved_at = Some(Instant::now());
                }
            } else {
                starved_at = None;
            }
            let (fed, starved) = (self.tally.fed, self.starving);
            self.feed(codec, starved);
            count(&counts.fed, self.tally.fed - fed);
            counts
                .waiting_max
                .fetch_max(self.waiting.len() as u32, Ordering::Relaxed);
            counts
                .ahead_max
                .fetch_max(self.in_codec.len() as u32, Ordering::Relaxed);
            while ready.len() < max_ready {
                match codec.dequeue_output_buffer(Duration::ZERO) {
                    Ok(DequeuedOutputBufferInfoResult::Buffer(buffer)) => {
                        let pts = buffer.info().presentation_time_us();
                        if let Some(took) = self.came_out(pts) {
                            let us = took.as_micros() as u64;
                            counts.decode_us.fetch_add(us, Ordering::Relaxed);
                            counts.decode_us_max.fetch_max(us as u32, Ordering::Relaxed);
                        }
                        count(&counts.decoded, 1);
                        // Run-up, before the clock's position, has no time to be late for.
                        if clock
                            .as_ref()
                            .filter(|c| pts >= c.position_us)
                            .and_then(|c| shown_at(c, pts))
                            .is_some_and(|at| at.0 < now)
                        {
                            self.tally.late_out += 1;
                            count(&counts.late_out, 1);
                        }
                        if self.entry_us.is_some_and(|entry| pts < entry) {
                            self.tally.leading += 1;
                            let _ = codec.release_output_buffer(buffer, false);
                            continue;
                        }
                        ready.push_back((buffer, pts));
                    }
                    Ok(DequeuedOutputBufferInfoResult::TryAgainLater) => break,
                    Ok(DequeuedOutputBufferInfoResult::OutputFormatChanged) => {
                        let format = codec.output_format();
                        shared
                            .crop
                            .store(pack(self::crop(&format)), Ordering::Relaxed);
                        if !std::mem::replace(&mut self.told.format, true) {
                            log::info!("movie start: output format {} ms in", self.since_start());
                        }
                        log::info!("movie output format: {format}");
                    }
                    Ok(_) => {}
                    Err(e) => {
                        log::warn!("movie output: {e:?}");
                        break;
                    }
                }
            }
            times.clear();
            times.extend(ready.iter().map(|(_, pts)| *pts));
            let period_ns = shared.period_ns.load(Ordering::Acquire);
            let (Pace { skip, show }, shown, late) = if period_ns > 0 {
                let grid = Grid {
                    display: ClientTime(shared.display_ns.load(Ordering::Relaxed)),
                    period_ns,
                };
                let paced = pace_on(&times, clock.as_ref(), grid, &self.cadence);
                (paced.pace, paced.shown, paced.late)
            } else {
                (pace(&times, clock.as_ref(), due_by), None, false)
            };
            self.tally.passed += skip as u64;
            let run_up = times[..skip]
                .iter()
                .filter(|&&pts| clock.as_ref().is_none_or(|c| pts < c.position_us))
                .count();
            count(&counts.passed, (skip - run_up) as u64);
            for (buffer, _) in ready.drain(..skip) {
                let _ = codec.release_output_buffer(buffer, false);
            }
            if show && let Some((buffer, pts)) = ready.pop_front() {
                self.tally.shown += 1;
                count(&counts.shown, 1);
                if late {
                    self.tally.late += 1;
                    count(&counts.late, 1);
                }
                if let Some((pts, at, slot)) = shown {
                    self.cadence.shown(pts, at, slot);
                }
                let peak = self.peak_of(pts).map_or(0, f32::to_bits);
                let slot = shared.next_released.fetch_add(1, Ordering::Relaxed) % RELEASED_PEAKS;
                shared.released_peaks[slot].store(
                    u64::from(released_key(pts)) << 32 | u64::from(peak),
                    Ordering::Release,
                );
                let _ = codec.release_output_buffer(buffer, true);
                shared.scene_peak.store(peak, Ordering::Relaxed);
            }
            if tallied.0.elapsed() >= TALLY_EVERY {
                if self.tally != tallied.1 {
                    log::info!("movie: {:?}", self.tally);
                }
                tallied = (Instant::now(), self.tally.clone());
            }
        }
    }

    /// Whether the first picture in the decoder is due within [`DUE_SOON_NS`] of `due_by` by
    /// `clock`, the decoder's segment's; before that clock comes, pictures are run-up, due at
    /// once.
    fn first_due(&self, clock: Option<&MediaClock>, due_by: ClientTime) -> bool {
        let Some(clock) = clock else {
            return true;
        };
        let soon = ClientTime(due_by.0.saturating_add(DUE_SOON_NS));
        self.in_codec
            .iter()
            .map(|(pts, _)| *pts)
            .min()
            .and_then(|pts| shown_at(clock, pts))
            .is_some_and(|at| at <= soon)
    }

    /// A picture of time `pts` has come out of the decoder; how long after it went in.
    fn came_out(&mut self, pts: i64) -> Option<Duration> {
        self.tally.decoded += 1;
        let took = self
            .in_codec
            .iter()
            .find(|(t, _)| *t == pts)
            .map(|(_, at)| at.elapsed());
        self.in_codec.retain(|&(t, _)| t > pts);
        if self.starving {
            self.reorder = self.reorder.max(self.in_codec.len());
        }
        self.last_out = Instant::now();
        if !std::mem::replace(&mut self.told.decoded, true) {
            log::info!(
                "movie start: first picture decoded {} ms in",
                self.since_start()
            );
        }
        took
    }

    fn take<'a>(
        &mut self,
        input: Input,
        codec: &'a MediaCodec,
        ready: &mut VecDeque<(OutputBuffer<'a>, i64)>,
    ) {
        let unit = match input {
            Input::Clock(clock) => {
                self.clock = Some(clock);
                return;
            }
            Input::Unit(unit) => unit,
        };
        if unit.segment < self.from_segment || self.clock.is_some_and(|c| unit.segment < c.segment)
        {
            return;
        }
        if self.hdr10plus
            && let Some(peak) = hdr10plus::scene_peak(&unit.data, &mut self.sei)
        {
            self.peaks[self.next_peak] = (unit.pts_us, peak);
            self.next_peak = (self.next_peak + 1) % PEAKS;
        }
        if self.segment != Some(unit.segment) {
            if self.segment.is_some() {
                if let Err(e) = codec.flush() {
                    log::warn!("movie flush: {e:?}");
                }
                // Flushing took back every buffer the decoder had lent, and every unit in it.
                ready.clear();
                self.in_codec.clear();
            }
            self.cadence.reset();
            self.segment = Some(unit.segment);
            self.waiting.clear();
            self.want_key = true;
        }
        if self.waiting.len() >= MAX_WAITING {
            log::warn!(
                "{} movie units wait for the decoder; skipping to the next keyframe",
                self.waiting.len()
            );
            self.tally.dropped += self.waiting.len() as u64;
            self.waiting.clear();
            self.want_key = true;
        }
        if self.want_key {
            if !unit.keyframe {
                self.tally.dropped += 1;
                return;
            }
            self.want_key = false;
            self.with_config = true;
            self.enter(&unit);
        } else if self.skip_rasl {
            if self.hevc && nal::is_irap(&unit.data) {
                self.skip_rasl = false;
            } else if nal::is_rasl(&unit.data) {
                self.tally.rasl += 1;
                return;
            }
        }
        self.waiting.push_back(unit);
    }

    /// Decoding starts again at the keyframe `unit`.
    fn enter(&mut self, unit: &Unit) {
        self.entry_us = Some(unit.pts_us);
        self.skip_rasl = self.hevc && nal::is_cra(&unit.data);
    }

    /// Gives the decoder the units waiting, as many as it has room for; `starving` when no
    /// picture waits to be shown and the first in the decoder is due.
    fn feed(&mut self, codec: &MediaCodec, starving: bool) {
        if starving {
            self.calm_since = Instant::now();
            if !self.waiting.is_empty()
                && self.in_codec.len() >= self.ahead
                && self.ahead < self.most_ahead()
                && self.last_out.elapsed() >= STARVED
            {
                self.ahead += 1;
                self.last_out = Instant::now();
            }
        } else if self.calm_since.elapsed() >= CALM {
            self.calm_since = Instant::now();
            self.ahead = self.ahead.saturating_sub(1).max(self.least_ahead());
        }
        self.ahead = self.ahead.max(self.least_ahead());
        self.tally.ahead_max = self.tally.ahead_max.max(self.ahead);
        self.tally.ahead_min = self.tally.ahead_min.min(self.ahead);
        while let Some(unit) = self.waiting.front() {
            let config = self.with_config && !self.config.is_empty();
            if !config && self.in_codec.len() >= self.ahead {
                return;
            }
            let mut buffer = match codec.dequeue_input_buffer(Duration::ZERO) {
                Ok(DequeuedInputBufferResult::Buffer(buffer)) => buffer,
                Ok(DequeuedInputBufferResult::TryAgainLater) => return,
                Err(e) => {
                    log::warn!("movie input: {e:?}");
                    return;
                }
            };
            let dst = buffer.buffer_mut();
            let pts = u64::try_from(unit.pts_us).unwrap_or(0);
            let (data, flags) = if config {
                (&self.config[..], CODEC_CONFIG)
            } else {
                (&unit.data[..], if unit.keyframe { KEY_FRAME } else { 0 })
            };
            if data.len() > dst.len() {
                // A cut unit would be decoded as garbage, and so would everything referring to
                // it: the buffer goes back empty and the movie picks up at the next keyframe.
                log::warn!(
                    "a movie unit of {} bytes outgrows the decoder's {} bytes; skipping to \
                     the next keyframe",
                    data.len(),
                    dst.len()
                );
                if let Err(e) = codec.queue_input_buffer(buffer, 0, 0, pts, 0) {
                    log::warn!("movie queue input: {e:?}");
                }
                self.skip_to_key();
                continue;
            }
            // SAFETY: `data` fits `dst`; MaybeUninit<u8> has u8's layout.
            unsafe {
                std::ptr::copy_nonoverlapping(data.as_ptr(), dst.as_mut_ptr().cast(), data.len())
            };
            if let Err(e) = codec.queue_input_buffer(buffer, 0, data.len(), pts, flags) {
                // The units after this one refer to it, so they go too.
                log::warn!("movie queue input: {e:?}; skipping to the next keyframe");
                self.skip_to_key();
                return;
            }
            if config {
                self.with_config = false;
                continue;
            }
            self.in_codec.push((unit.pts_us, Instant::now()));
            self.tally.fed += 1;
            self.tally.keyframes += u64::from(unit.keyframe);
            if !std::mem::replace(&mut self.told.fed, true) {
                log::info!("movie start: first unit fed {} ms in", self.since_start());
            }
            self.waiting.pop_front();
        }
    }

    /// Drops the unit at the front and those that depend on it, up to the next keyframe, which
    /// goes after the parameter sets.
    fn skip_to_key(&mut self) {
        self.waiting.pop_front();
        self.tally.dropped += 1;
        while self.waiting.front().is_some_and(|unit| !unit.keyframe) {
            self.waiting.pop_front();
            self.tally.dropped += 1;
        }
        self.want_key = self.waiting.is_empty();
        self.with_config = true;
        if let Some(unit) = self.waiting.front() {
            let (pts, cra) = (unit.pts_us, self.hevc && nal::is_cra(&unit.data));
            self.entry_us = Some(pts);
            self.skip_rasl = cra;
        }
    }
}
