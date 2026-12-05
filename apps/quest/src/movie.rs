//! A movie's pictures on the headset (docs/ARCHITECTURE.md § Media): MediaCodec decodes them
//! into an `AImageReader` as they come, and each is released to the reader only once the media
//! clock has come to it, so the reader's newest image is always the one to show.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use ndk::hardware_buffer::HardwareBufferUsage;
use ndk::media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
    MediaFormat, OutputBuffer,
};
use ndk::native_window::NativeWindow;
use openloop_protocol::{ClientTime, MediaClock, MediaVideoFormat, VideoCodec};

use crate::media::{Pace, Unit, pace, shown_at};
use crate::nal;
use crate::net::now_ns;
use crate::screen::Rect;

/// Units waiting behind a decoder that has stopped taking them are dropped past this many, up to
/// the next keyframe.
const MAX_WAITING: usize = 600;
/// Decoded pictures held for their time: the one due next, and the one after it, by which the
/// first is known to be late. Each is one of the decoder's own buffers, which it cannot decode
/// into while it is held.
const MAX_READY: usize = 2;
const POLL: Duration = Duration::from_millis(2);
/// The reader's images acquired at once: the one bound to the render thread's texture, which the
/// glow samples too; the newer one `acquire_latest_image` takes before letting that go; and two
/// more for those let go whose GPU fence (`AImage_deleteAsync`) has not yet signalled. Pictures
/// the pacer released and the reader has not acquired stay queued in the reader's queue, as do
/// the decoder's own buffers, its DPB and the pictures it holds out, which MediaCodec sizes.
const IMAGES: i32 = 1 + 1 + 2;
/// Units in the decoder, fed and not yet come out, at first. A decoder that buffers more to put
/// pictures in order (B-pyramids, a stream with no `max_dec_frame_buffering`) shows it by giving
/// nothing while this many are in and the first of them is due within [`DUE_SOON`]; it is then
/// given one more each [`STARVED`], up to [`MOST_AHEAD`]. A picture merely not due yet asks for
/// no more. Feeding all the movie sent, as far as half a second ahead, would let it decode
/// that far ahead into every buffer it has, and starve itself (`queueOutputs: Allocation failed`).
const FIRST_AHEAD: usize = 6;
const MOST_AHEAD: usize = 32;
const STARVED: Duration = Duration::from_millis(40);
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

pub struct Movie {
    input: Sender<Input>,
    /// How long after its release a picture is seen, nanoseconds, as the render thread found it.
    lead: Arc<AtomicI64>,
    /// The decoder's crop, [`pack`]ed, or [`NO_CROP`].
    crop: Arc<AtomicU64>,
    reader: ImageReader,
}

impl Movie {
    /// A decoder for `format`, the movie of a `MediaStarted` that came at `started`.
    pub fn new(format: &MediaVideoFormat, started: Instant) -> Result<Self, String> {
        let (mime, hevc) = match format.codec {
            VideoCodec::H264 => ("video/avc", false),
            VideoCodec::Hevc => ("video/hevc", true),
            VideoCodec::Other(code) => return Err(format!("no decoder for video codec {code}")),
        };
        let (width, height) = (format.width as i32, format.height as i32);
        let reader = ImageReader::new_with_usage(
            width,
            height,
            ImageFormat::PRIVATE,
            HardwareBufferUsage::GPU_SAMPLED_IMAGE,
            IMAGES,
        )
        .map_err(|e| format!("image reader: {e:?}"))?;
        let window = reader
            .window()
            .map_err(|e| format!("image reader window: {e:?}"))?;
        let (input, rx) = mpsc::channel();
        let (opened, first) = mpsc::channel();
        let lead = Arc::new(AtomicI64::new(FIRST_LEAD_NS));
        let crop = Arc::new(AtomicU64::new(NO_CROP));
        let shared = (lead.clone(), crop.clone());
        let config = format.config.clone();
        // MediaCodec is not Send, so it is created and owned by its thread.
        thread::Builder::new()
            .name("openloop-movie".into())
            .spawn(
                move || match open(&window, mime, width, height, config.len()) {
                    Ok(codec) => {
                        let _ = opened.send(Ok(()));
                        let (lead, crop) = shared;
                        Pacer::new(config, hevc, started).run(&codec, &rx, &lead, &crop);
                    }
                    Err(e) => {
                        let _ = opened.send(Err(e));
                    }
                },
            )
            .map_err(|e| format!("movie thread: {e}"))?;
        first
            .recv()
            .map_err(|_| "movie thread exited".to_owned())??;
        Ok(Self {
            input,
            lead,
            crop,
            reader,
        })
    }

    pub fn submit(&self, unit: Unit) {
        let _ = self.input.send(Input::Unit(unit));
    }

    pub fn clock(&self, clock: MediaClock) {
        let _ = self.input.send(Input::Clock(clock));
    }

    /// A picture taken by [`Movie::latest`] now is seen `ns` from now, give or take half a
    /// display frame.
    pub fn set_lead(&self, ns: i64) {
        self.lead.store(ns, Ordering::Relaxed);
    }

    /// The visible part of the decoder's pictures, as its output format last said.
    pub fn crop(&self) -> Option<Rect> {
        unpack(self.crop.load(Ordering::Relaxed))
    }

    /// The picture to show, when there is a new one.
    pub fn latest(&self) -> Option<Image> {
        match self.reader.acquire_latest_image() {
            Ok(AcquireResult::Image(image)) => Some(image),
            _ => None,
        }
    }
}

fn open(
    window: &NativeWindow,
    mime: &str,
    width: i32,
    height: i32,
    config: usize,
) -> Result<MediaCodec, String> {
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
    /// The times of the units in the decoder, fed and not yet come out. A decoder gives pictures
    /// in order of their times, so one that comes out at `t` leaves none behind at or before `t`.
    in_codec: Vec<i64>,
    ahead: usize,
    /// When a picture last came out, or the decoder was last given more room.
    last_out: Instant,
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
    /// Leading pictures of the keyframe decoding started at, let go unseen.
    leading: u64,
    /// The most units the decoder has been given at once.
    ahead: usize,
}

impl Pacer {
    fn new(config: Vec<u8>, hevc: bool, started: Instant) -> Self {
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
            in_codec: Vec::with_capacity(MOST_AHEAD + 1),
            ahead: FIRST_AHEAD,
            last_out: Instant::now(),
            started,
            told: Told::default(),
            tally: Tally {
                ahead: FIRST_AHEAD,
                ..Tally::default()
            },
        }
    }

    fn since_start(&self) -> u128 {
        self.started.elapsed().as_millis()
    }

    fn run(mut self, codec: &MediaCodec, rx: &Receiver<Input>, lead: &AtomicI64, crop: &AtomicU64) {
        let mut ready: VecDeque<(OutputBuffer<'_>, i64)> = VecDeque::with_capacity(MAX_READY);
        let mut times = Vec::with_capacity(MAX_READY);
        let mut tallied = (Instant::now(), Tally::default());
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
            let due_by = ClientTime(now_ns() + lead.load(Ordering::Relaxed));
            let starving = ready.is_empty() && self.first_due(clock.as_ref(), due_by);
            self.feed(codec, starving);
            while ready.len() < MAX_READY {
                match codec.dequeue_output_buffer(Duration::ZERO) {
                    Ok(DequeuedOutputBufferInfoResult::Buffer(buffer)) => {
                        let pts = buffer.info().presentation_time_us();
                        self.came_out(pts);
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
                        crop.store(pack(self::crop(&format)), Ordering::Relaxed);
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
            let Pace { skip, show } = pace(&times, clock.as_ref(), due_by);
            self.tally.passed += skip as u64;
            for (buffer, _) in ready.drain(..skip) {
                let _ = codec.release_output_buffer(buffer, false);
            }
            if show && let Some((buffer, _)) = ready.pop_front() {
                self.tally.shown += 1;
                let _ = codec.release_output_buffer(buffer, true);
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
            .min()
            .and_then(|&pts| shown_at(clock, pts))
            .is_some_and(|at| at <= soon)
    }

    /// A picture of time `pts` has come out of the decoder.
    fn came_out(&mut self, pts: i64) {
        self.tally.decoded += 1;
        self.in_codec.retain(|&t| t > pts);
        self.last_out = Instant::now();
        if !std::mem::replace(&mut self.told.decoded, true) {
            log::info!(
                "movie start: first picture decoded {} ms in",
                self.since_start()
            );
        }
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
        if self.clock.is_some_and(|c| unit.segment < c.segment) {
            return;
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
        if starving
            && !self.waiting.is_empty()
            && self.in_codec.len() >= self.ahead
            && self.ahead < MOST_AHEAD
            && self.last_out.elapsed() >= STARVED
        {
            self.ahead += 1;
            self.tally.ahead = self.tally.ahead.max(self.ahead);
            self.last_out = Instant::now();
        }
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
            self.in_codec.push(unit.pts_us);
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
