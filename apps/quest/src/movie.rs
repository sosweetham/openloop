//! A movie's pictures on the headset (docs/ARCHITECTURE.md § Media): MediaCodec decodes them
//! into an `AImageReader` as they come, and each is released to the reader only once the media
//! clock has come to it, so the reader's newest image is always the one to show.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use ndk::hardware_buffer::HardwareBufferUsage;
use ndk::media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader};
use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
    MediaFormat, OutputBuffer,
};
use ndk::native_window::NativeWindow;
use openloop_protocol::{ClientTime, MediaClock, MediaVideoFormat, VideoCodec};

use crate::media::{Pace, Unit, pace};
use crate::net::now_ns;

/// Units waiting behind a decoder that has stopped taking them are dropped past this many, up to
/// the next keyframe.
const MAX_WAITING: usize = 600;
/// Decoded pictures held for their time; the decoder goes on decoding into the rest of its
/// buffers.
const MAX_READY: usize = 3;
const POLL: Duration = Duration::from_millis(2);
/// The reader's images: the one on show, the newest, and room for the decoder.
const IMAGES: i32 = 4;
/// Until the render thread has measured its own.
const FIRST_LEAD_NS: i64 = 30_000_000;

enum Input {
    Unit(Unit),
    Clock(MediaClock),
}

pub struct Movie {
    input: Sender<Input>,
    /// How long after its release a picture is seen, nanoseconds, as the render thread found it.
    lead: Arc<AtomicI64>,
    reader: ImageReader,
}

impl Movie {
    pub fn new(format: &MediaVideoFormat) -> Result<Self, String> {
        let mime = match format.codec {
            VideoCodec::H264 => "video/avc",
            VideoCodec::Hevc => "video/hevc",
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
        let shared = lead.clone();
        let config = format.config.clone();
        // MediaCodec is not Send, so it is created and owned by its thread.
        thread::Builder::new()
            .name("openloop-movie".into())
            .spawn(
                move || match open(&window, mime, width, height, config.len()) {
                    Ok(codec) => {
                        let _ = opened.send(Ok(()));
                        Pacer::new(config).run(&codec, &rx, &shared);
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
    // After a seek the run-up from the keyframe is decoded faster than it plays.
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

struct Pacer {
    /// The parameter sets, Annex-B, put in front of the first keyframe after each flush.
    config: Vec<u8>,
    waiting: VecDeque<Unit>,
    /// The latest clock, of whichever segment.
    clock: Option<MediaClock>,
    /// The segment the decoder is decoding.
    segment: Option<u32>,
    /// Units are dropped until a keyframe.
    want_key: bool,
    /// The next unit fed goes with the parameter sets.
    with_config: bool,
    tally: Tally,
}

/// What became of a movie's units and pictures, logged when it ends: a report of artefacts
/// starts from whether units were lost before the decoder or pictures after it.
#[derive(Debug, Default)]
struct Tally {
    fed: u64,
    keyframes: u64,
    /// Units dropped on the way in, and those after them up to a keyframe.
    dropped: u64,
    decoded: u64,
    shown: u64,
    /// Decoded but let go unseen: run-up from a keyframe, or late.
    passed: u64,
}

impl Pacer {
    fn new(config: Vec<u8>) -> Self {
        Self {
            config,
            waiting: VecDeque::new(),
            clock: None,
            segment: None,
            want_key: true,
            with_config: true,
            tally: Tally::default(),
        }
    }

    fn run(mut self, codec: &MediaCodec, rx: &Receiver<Input>, lead: &AtomicI64) {
        let mut ready: VecDeque<(OutputBuffer<'_>, i64)> = VecDeque::with_capacity(MAX_READY);
        let mut times = Vec::with_capacity(MAX_READY);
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
            self.feed(codec);
            while ready.len() < MAX_READY {
                match codec.dequeue_output_buffer(Duration::ZERO) {
                    Ok(DequeuedOutputBufferInfoResult::Buffer(buffer)) => {
                        let pts = buffer.info().presentation_time_us();
                        self.tally.decoded += 1;
                        ready.push_back((buffer, pts));
                    }
                    Ok(DequeuedOutputBufferInfoResult::TryAgainLater) => break,
                    Ok(DequeuedOutputBufferInfoResult::OutputFormatChanged) => {
                        log::info!("movie output format: {}", codec.output_format());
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
            let clock = self.clock.filter(|c| Some(c.segment) == self.segment);
            let due_by = ClientTime(now_ns() + lead.load(Ordering::Relaxed));
            let Pace { skip, show } = pace(&times, clock.as_ref(), due_by);
            self.tally.passed += skip as u64;
            for (buffer, _) in ready.drain(..skip) {
                let _ = codec.release_output_buffer(buffer, false);
            }
            if show && let Some((buffer, _)) = ready.pop_front() {
                self.tally.shown += 1;
                let _ = codec.release_output_buffer(buffer, true);
            }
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
                // Flushing took back every buffer the decoder had lent.
                ready.clear();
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
        }
        self.waiting.push_back(unit);
    }

    fn feed(&mut self, codec: &MediaCodec) {
        while let Some(unit) = self.waiting.front() {
            let mut buffer = match codec.dequeue_input_buffer(Duration::ZERO) {
                Ok(DequeuedInputBufferResult::Buffer(buffer)) => buffer,
                Ok(DequeuedInputBufferResult::TryAgainLater) => return,
                Err(e) => {
                    log::warn!("movie input: {e:?}");
                    return;
                }
            };
            let config: &[u8] = if self.with_config { &self.config } else { &[] };
            let dst = buffer.buffer_mut();
            let wanted = config.len() + unit.data.len();
            let pts = u64::try_from(unit.pts_us).unwrap_or(0);
            if wanted > dst.len() {
                // A cut unit would be decoded as garbage, and so would everything referring to
                // it: the buffer goes back empty and the movie picks up at the next keyframe.
                log::warn!(
                    "a movie unit of {wanted} bytes outgrows the decoder's {} bytes; skipping to \
                     the next keyframe",
                    dst.len()
                );
                if let Err(e) = codec.queue_input_buffer(buffer, 0, 0, pts, 0) {
                    log::warn!("movie queue input: {e:?}");
                }
                self.skip_to_key();
                continue;
            }
            let mut len = 0;
            for part in [config, &unit.data] {
                // SAFETY: `wanted` fits `dst`, so `len + part.len()` does; MaybeUninit<u8> has
                // u8's layout.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        part.as_ptr(),
                        dst[len..].as_mut_ptr().cast(),
                        part.len(),
                    )
                };
                len += part.len();
            }
            if let Err(e) = codec.queue_input_buffer(buffer, 0, len, pts, 0) {
                // The units after this one refer to it, so they go too.
                log::warn!("movie queue input: {e:?}; skipping to the next keyframe");
                self.skip_to_key();
                return;
            }
            self.with_config = false;
            self.tally.fed += 1;
            self.tally.keyframes += u64::from(unit.keyframe);
            self.waiting.pop_front();
        }
    }

    /// Drops the unit at the front and those that depend on it, up to the next keyframe, which
    /// goes with the parameter sets.
    fn skip_to_key(&mut self) {
        self.waiting.pop_front();
        self.tally.dropped += 1;
        while self.waiting.front().is_some_and(|unit| !unit.keyframe) {
            self.waiting.pop_front();
            self.tally.dropped += 1;
        }
        self.want_key = self.waiting.is_empty();
        self.with_config = true;
    }
}
