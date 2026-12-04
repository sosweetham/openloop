//! The sound as the headset plays it, for the music visualizers (docs/ARCHITECTURE.md § Media):
//! the audio callback copies what it plays into a lock-free ring, and the render thread reads the
//! latest of it and measures its spectrum, its loudness and its beat.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Samples each analysis looks at: about 21 ms at 48 kHz.
pub const WINDOW: usize = 1024;
/// Frequency bands, spaced evenly in pitch from [`LOWEST_HZ`] to [`HIGHEST_HZ`].
pub const BANDS: usize = 32;
const LOWEST_HZ: f32 = 30.0;
const HIGHEST_HZ: f32 = 16_000.0;
const RING: usize = 4 * WINDOW;
/// The quietest level a band shows, below full scale.
const FLOOR_DB: f32 = -66.0;
/// Bands rise at once and fall away over about this long.
const FALL_S: f32 = 0.25;
/// A beat is bass this much louder than its recent average.
const BEAT_RATIO: f32 = 1.45;
const BEAT_FLOOR: f32 = 0.004;
/// Beats come no closer together than this: 240 beats a minute.
const BEAT_GAP_S: f32 = 0.25;
const BEAT_FADE_S: f32 = 0.3;
/// The bass average's time constant.
const AVERAGE_S: f32 = 1.2;

/// Mono samples, written by the audio callback.
pub struct Scope {
    samples: Box<[AtomicU32]>,
    written: AtomicUsize,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            samples: (0..RING).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicUsize::new(0),
        }
    }
}

impl Scope {
    /// From the audio callback: allocates nothing, locks nothing.
    pub fn write(&self, interleaved: &[f32], channels: usize) {
        if channels == 0 {
            return;
        }
        let mut at = self.written.load(Ordering::Relaxed);
        let scale = 1.0 / channels as f32;
        for frame in interleaved.chunks_exact(channels) {
            let mono = frame.iter().sum::<f32>() * scale;
            self.samples[at % RING].store(mono.to_bits(), Ordering::Relaxed);
            at = at.wrapping_add(1);
        }
        self.written.store(at, Ordering::Release);
    }

    /// The latest `out.len()` samples, oldest first. A write under way may change the oldest
    /// few, which a visualizer never sees.
    pub fn read(&self, out: &mut [f32]) {
        let end = self.written.load(Ordering::Acquire);
        let start = end.wrapping_sub(out.len().min(RING));
        for (i, sample) in out.iter_mut().enumerate() {
            let at = start.wrapping_add(i) % RING;
            *sample = f32::from_bits(self.samples[at].load(Ordering::Relaxed));
        }
    }
}

/// What the visualizers move to, measured from the latest [`WINDOW`] of sound.
pub struct Spectrum {
    /// Each band's loudness, 0 (at or under [`FLOOR_DB`]) to 1 (full scale).
    pub bands: [f32; BANDS],
    /// The bands under 250 Hz, from 250 Hz to 2 kHz, and above, each 0..1.
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// 1 on a beat, falling away to 0.
    pub beat: f32,
    hann: Box<[f32; WINDOW]>,
    twiddles: Box<[(f32, f32)]>,
    re: Box<[f32; WINDOW]>,
    im: Box<[f32; WINDOW]>,
    /// The bins each band spans.
    spans: [(usize, usize); BANDS],
    bass_average: f32,
    since_beat: f32,
    sample_rate: u32,
}

impl Default for Spectrum {
    fn default() -> Self {
        let mut hann = Box::new([0.0; WINDOW]);
        for (i, w) in hann.iter_mut().enumerate() {
            *w = 0.5 - 0.5 * (TAU * i as f32 / WINDOW as f32).cos();
        }
        let twiddles = (0..WINDOW / 2)
            .map(|k| {
                let angle = -TAU * k as f32 / WINDOW as f32;
                (angle.cos(), angle.sin())
            })
            .collect();
        Self {
            bands: [0.0; BANDS],
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            beat: 0.0,
            hann,
            twiddles,
            re: Box::new([0.0; WINDOW]),
            im: Box::new([0.0; WINDOW]),
            spans: [(0, 0); BANDS],
            bass_average: 0.0,
            since_beat: BEAT_GAP_S,
            sample_rate: 0,
        }
    }
}

impl Spectrum {
    /// Folds in the latest window of sound at `sample_rate`, `dt` seconds after the last.
    pub fn update(&mut self, samples: &[f32; WINDOW], sample_rate: u32, dt: f32) {
        if sample_rate == 0 {
            return;
        }
        if sample_rate != self.sample_rate {
            self.sample_rate = sample_rate;
            self.spans = spans(sample_rate);
        }
        for ((re, &sample), &weight) in self.re.iter_mut().zip(samples).zip(self.hann.iter()) {
            *re = sample * weight;
        }
        self.im.fill(0.0);
        fft(&mut self.re, &mut self.im, &self.twiddles);
        // A full-scale sine peaks at WINDOW / 4 through the Hann window.
        let full_scale = WINDOW as f32 / 4.0;
        let fall = (-dt.max(0.0) / FALL_S).exp();
        let mut bass_power = 0.0;
        for (band, &(from, to)) in self.bands.iter_mut().zip(&self.spans) {
            let peak = (from..to)
                .map(|bin| self.re[bin].hypot(self.im[bin]))
                .fold(0.0f32, f32::max);
            let db = 20.0 * (peak / full_scale).max(1e-9).log10();
            let level = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
            *band = level.max(*band * fall);
            if to as f32 * sample_rate as f32 / WINDOW as f32 <= 250.0 {
                bass_power += (peak / full_scale).powi(2);
            }
        }
        let mean = |from: f32, to: f32| {
            let mut sum = 0.0;
            let mut n = 0.0;
            for (band, level) in self.bands.iter().enumerate() {
                let hz = band_centre_hz(band);
                if (from..to).contains(&hz) {
                    sum += level;
                    n += 1.0;
                }
            }
            if n > 0.0 { sum / n } else { 0.0 }
        };
        self.bass = mean(0.0, 250.0);
        self.mid = mean(250.0, 2000.0);
        self.treble = mean(2000.0, f32::MAX);
        self.since_beat += dt;
        let loud = bass_power > BEAT_FLOOR && bass_power > self.bass_average * BEAT_RATIO;
        if loud && self.since_beat >= BEAT_GAP_S {
            self.beat = 1.0;
            self.since_beat = 0.0;
        } else {
            self.beat *= (-dt.max(0.0) / BEAT_FADE_S).exp();
        }
        let blend = 1.0 - (-dt.max(0.0) / AVERAGE_S).exp();
        self.bass_average += (bass_power - self.bass_average) * blend;
    }
}

/// The pitch at the middle of `band`.
pub fn band_centre_hz(band: usize) -> f32 {
    LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf((band as f32 + 0.5) / BANDS as f32)
}

/// For each band, the FFT bins from its lower edge to its upper, at least one.
fn spans(sample_rate: u32) -> [(usize, usize); BANDS] {
    let bin_hz = sample_rate as f32 / WINDOW as f32;
    let edge = |band: usize| {
        let hz = LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf(band as f32 / BANDS as f32);
        ((hz / bin_hz).round() as usize).clamp(1, WINDOW / 2 - 1)
    };
    std::array::from_fn(|band| {
        let from = edge(band);
        (from, edge(band + 1).max(from + 1))
    })
}

/// In-place radix-2 FFT of `WINDOW` points.
fn fft(re: &mut [f32; WINDOW], im: &mut [f32; WINDOW], twiddles: &[(f32, f32)]) {
    let bits = WINDOW.trailing_zeros();
    for i in 0..WINDOW {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= WINDOW {
        let half = size / 2;
        let stride = WINDOW / size;
        for start in (0..WINDOW).step_by(size) {
            for k in 0..half {
                let (wr, wi) = twiddles[k * stride];
                let (a, b) = (start + k, start + k + half);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        size *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(hz: f32, amplitude: f32, from: usize) -> Box<[f32; WINDOW]> {
        let mut out = Box::new([0.0; WINDOW]);
        for (i, s) in out.iter_mut().enumerate() {
            *s = amplitude * (TAU * hz * (from + i) as f32 / RATE as f32).sin();
        }
        out
    }

    fn band_of(hz: f32) -> usize {
        (0..BANDS)
            .min_by(|&a, &b| {
                let d = |band| (band_centre_hz(band) / hz).ln().abs();
                d(a).total_cmp(&d(b))
            })
            .unwrap()
    }

    #[test]
    fn the_ring_reads_back_the_latest_samples_mixed_to_mono() {
        let scope = Scope::default();
        let stereo: Vec<f32> = (0..RING + 10)
            .flat_map(|i| [i as f32, i as f32 + 2.0])
            .collect();
        for callback in stereo.chunks(2 * 96) {
            scope.write(callback, 2);
        }
        let mut latest = [0.0; 4];
        scope.read(&mut latest);
        let last = (RING + 9) as f32;
        assert_eq!(latest, [last - 2.0, last - 1.0, last, last + 1.0]);
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        let mut spectrum = Spectrum::default();
        spectrum.update(&sine(440.0, 0.5, 0), RATE, 0.02);
        let lit = band_of(440.0);
        let loudest = (0..BANDS)
            .max_by(|&a, &b| spectrum.bands[a].total_cmp(&spectrum.bands[b]))
            .unwrap();
        assert!(loudest.abs_diff(lit) <= 1, "{loudest} for {lit}");
        assert!(
            spectrum.bands[lit] > 0.85,
            "-6 dB shows near the top: {}",
            spectrum.bands[lit]
        );
        assert!(spectrum.bands[band_of(8000.0)] < 0.2);
        assert!(spectrum.mid > spectrum.treble);
    }

    #[test]
    fn bands_fall_away_once_the_sound_stops() {
        let mut spectrum = Spectrum::default();
        spectrum.update(&sine(1000.0, 0.5, 0), RATE, 0.02);
        let band = band_of(1000.0);
        let lit = spectrum.bands[band];
        let silence = Box::new([0.0; WINDOW]);
        spectrum.update(&silence, RATE, 0.1);
        let falling = spectrum.bands[band];
        assert!(falling < lit && falling > lit * 0.5, "{lit} -> {falling}");
        for _ in 0..50 {
            spectrum.update(&silence, RATE, 0.1);
        }
        assert!(spectrum.bands.iter().all(|&b| b < 0.01));
        assert!(spectrum.bass < 0.01 && spectrum.beat < 0.01);
    }

    #[test]
    fn a_kick_after_quiet_is_a_beat_and_a_steady_tone_is_not() {
        let mut spectrum = Spectrum::default();
        let quiet = sine(60.0, 0.01, 0);
        for _ in 0..40 {
            spectrum.update(&quiet, RATE, 0.02);
        }
        assert!(spectrum.beat < 0.5);
        spectrum.update(&sine(60.0, 0.8, 0), RATE, 0.02);
        assert_eq!(spectrum.beat, 1.0);
        let steady = sine(60.0, 0.8, 0);
        for _ in 0..200 {
            spectrum.update(&steady, RATE, 0.02);
        }
        assert!(
            spectrum.beat < 0.1,
            "a held tone settles: {}",
            spectrum.beat
        );
        assert!(
            spectrum.bass > 0.3 && spectrum.bass > 2.0 * spectrum.mid,
            "{} {}",
            spectrum.bass,
            spectrum.mid
        );
    }

    #[test]
    fn every_band_spans_at_least_one_bin() {
        for rate in [44_100, 48_000, 96_000] {
            let spans = spans(rate);
            assert!(spans.iter().all(|&(from, to)| from >= 1 && to > from));
            assert!(spans.windows(2).all(|w| w[0].0 <= w[1].0));
            assert!(spans[BANDS - 1].1 < WINDOW / 2 + 1);
        }
    }
}
