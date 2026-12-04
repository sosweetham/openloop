//! The sound as the headset plays it, for the music visualizers (docs/ARCHITECTURE.md § Media):
//! the audio callback copies what it plays into a lock-free ring, and the render thread reads the
//! latest of it and measures its spectrum, its loudness and its beat.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Samples each analysis looks at: about 21 ms at 48 kHz.
pub const WINDOW: usize = 1024;
/// Frequency bands, spaced evenly in pitch from [`LOWEST_HZ`] to [`HIGHEST_HZ`].
pub const BANDS: usize = 32;
/// Under about 100 Hz a band is narrower than one of the window's bins, so its level is read
/// between the two bins around its middle instead of copying its neighbour's.
const LOWEST_HZ: f32 = 40.0;
const HIGHEST_HZ: f32 = 16_000.0;
const RING: usize = 4 * WINDOW;
/// Each octave up gains this much, so music, whose spectrum falls with pitch, shows its
/// treble as tall as its bass.
const TILT_DB_PER_OCTAVE: f32 = 3.0;
const TILT_PIVOT_HZ: f32 = 1000.0;
/// The bands span this far below the loudest band of late, which falls back towards quieter
/// music at [`GAIN_FALL_DB_S`] but never under [`QUIETEST_DB`]: a quiet song still fills the
/// bands, and near silence stays dark.
const RANGE_DB: f32 = 48.0;
const GAIN_FALL_DB_S: f32 = 3.0;
const QUIETEST_DB: f32 = -42.0;
/// Bands rise over about this long and fall away over the next.
const RISE_S: f32 = 0.008;
const FALL_S: f32 = 0.2;
/// Bass, mids and treble move more slowly than the bands: they light whole scenes.
const LEVEL_RISE_S: f32 = 0.05;
const LEVEL_FALL_S: f32 = 0.4;
/// A band's peak stays this long, then drops, gaining speed at [`PEAK_GRAVITY`] a second.
const PEAK_HOLD_S: f32 = 0.45;
const PEAK_GRAVITY: f32 = 2.5;
/// A beat is the bass rising faster than it has of late: by the mean of its rises plus this
/// many of their deviations, and by at least [`BEAT_MIN_DB`].
const BEAT_DEVIATIONS: f32 = 3.0;
const BEAT_MIN_DB: f32 = 10.0;
/// Bands under this pitch are the bass a beat is heard in.
const BEAT_HZ: f32 = 160.0;
/// Bass under this level is no beat, however sudden.
const BEAT_QUIETEST_DB: f32 = -50.0;
/// Beats come no closer together than this: 240 beats a minute.
const BEAT_GAP_S: f32 = 0.25;
const BEAT_FADE_S: f32 = 0.3;
/// The time constant of the bass's mean rise.
const AVERAGE_S: f32 = 1.0;
/// Under this, a band is silent.
const SILENT_DB: f32 = -90.0;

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
    /// Each band's loudness, 0 at [`RANGE_DB`] or more under the loudest of late to 1 at it.
    pub bands: [f32; BANDS],
    /// Each band's recent peak, held and then falling, 0..1.
    pub peaks: [f32; BANDS],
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
    spans: [Span; BANDS],
    /// Each band's level last time, dB under full scale and untilted, for the beat.
    last_db: [f32; BANDS],
    peak_wait: [f32; BANDS],
    peak_speed: [f32; BANDS],
    /// The loudest band of late, tilted dB under full scale.
    loudest_db: f32,
    rise_mean: f32,
    rise_deviation: f32,
    since_beat: f32,
    sample_rate: u32,
}

/// The FFT bins one band reads.
#[derive(Clone, Copy, Default)]
struct Span {
    /// From its lower edge to its upper, at least one.
    from: usize,
    to: usize,
    /// Its middle, in bins, for a band narrower than two.
    centre: f32,
    tilt_db: f32,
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
            peaks: [0.0; BANDS],
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            beat: 0.0,
            hann,
            twiddles,
            re: Box::new([0.0; WINDOW]),
            im: Box::new([0.0; WINDOW]),
            spans: [Span::default(); BANDS],
            last_db: [SILENT_DB; BANDS],
            peak_wait: [0.0; BANDS],
            peak_speed: [0.0; BANDS],
            loudest_db: QUIETEST_DB,
            rise_mean: 0.0,
            rise_deviation: 0.0,
            since_beat: BEAT_GAP_S,
            sample_rate: 0,
        }
    }
}

/// How far a value moving at a time constant of `s` goes towards its target in `dt`.
fn step(dt: f32, s: f32) -> f32 {
    1.0 - (-dt / s).exp()
}

impl Spectrum {
    /// Folds in the latest window of sound at `sample_rate`, `dt` seconds after the last.
    pub fn update(&mut self, samples: &[f32; WINDOW], sample_rate: u32, dt: f32) {
        if sample_rate == 0 {
            return;
        }
        let dt = dt.max(0.0);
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
        let magnitude = |bin: usize| self.re[bin].hypot(self.im[bin]) / full_scale;
        let mut db = [SILENT_DB; BANDS];
        for (db, span) in db.iter_mut().zip(&self.spans) {
            let level = if span.to - span.from < 2 {
                let below = span.centre.floor() as usize;
                let between = span.centre - below as f32;
                magnitude(below) * (1.0 - between) + magnitude(below + 1) * between
            } else {
                (span.from..span.to).map(magnitude).fold(0.0, f32::max)
            };
            *db = (20.0 * level.max(1e-9).log10()).max(SILENT_DB);
        }

        let loudest = db
            .iter()
            .zip(&self.spans)
            .map(|(db, span)| db + span.tilt_db)
            .fold(SILENT_DB, f32::max);
        self.loudest_db = loudest
            .max(self.loudest_db - GAIN_FALL_DB_S * dt)
            .max(QUIETEST_DB);
        let (rise, fall) = (step(dt, RISE_S), step(dt, FALL_S));
        for (i, band) in self.bands.iter_mut().enumerate() {
            let tilted = db[i] + self.spans[i].tilt_db;
            let level = (1.0 + (tilted - self.loudest_db) / RANGE_DB).clamp(0.0, 1.0);
            *band += (level - *band) * if level > *band { rise } else { fall };
            let peak = &mut self.peaks[i];
            if *band >= *peak {
                *peak = *band;
                self.peak_wait[i] = PEAK_HOLD_S;
                self.peak_speed[i] = 0.0;
            } else if self.peak_wait[i] > 0.0 {
                self.peak_wait[i] -= dt;
            } else {
                self.peak_speed[i] += PEAK_GRAVITY * dt;
                *peak = (*peak - self.peak_speed[i] * dt).max(*band);
            }
        }

        let mean = |from: f32, to: f32| {
            let mut sum = 0.0;
            let mut n = 0.0;
            for (band, level) in self.bands.iter().enumerate() {
                if (from..to).contains(&band_centre_hz(band)) {
                    sum += level;
                    n += 1.0;
                }
            }
            if n > 0.0 { sum / n } else { 0.0 }
        };
        let (rise, fall) = (step(dt, LEVEL_RISE_S), step(dt, LEVEL_FALL_S));
        let ease = |value: &mut f32, to: f32| {
            *value += (to - *value) * if to > *value { rise } else { fall };
        };
        ease(&mut self.bass, mean(0.0, 250.0));
        ease(&mut self.mid, mean(250.0, 2000.0));
        ease(&mut self.treble, mean(2000.0, f32::MAX));

        self.beat(&db, dt);
        self.last_db = db;
    }

    /// Spectral flux: how much the bass's bands rose since the last window, against how much
    /// they have been rising of late, so a steady bass line or a held note is no beat.
    fn beat(&mut self, db: &[f32; BANDS], dt: f32) {
        let mut rise = 0.0;
        let mut loudest = SILENT_DB;
        let mut n = 0.0;
        for band in (0..BANDS).take_while(|&band| band_centre_hz(band) < BEAT_HZ) {
            rise += (db[band] - self.last_db[band]).max(0.0);
            loudest = loudest.max(db[band]);
            n += 1.0;
        }
        let rise = rise / n;
        self.since_beat += dt;
        let sudden = rise > self.rise_mean + BEAT_DEVIATIONS * self.rise_deviation + BEAT_MIN_DB;
        if sudden && loudest > BEAT_QUIETEST_DB && self.since_beat >= BEAT_GAP_S {
            self.beat = 1.0;
            self.since_beat = 0.0;
        } else {
            self.beat *= (-dt / BEAT_FADE_S).exp();
        }
        let blend = step(dt, AVERAGE_S);
        self.rise_deviation += ((rise - self.rise_mean).abs() - self.rise_deviation) * blend;
        self.rise_mean += (rise - self.rise_mean) * blend;
    }
}

/// The pitch at the middle of `band`.
pub fn band_centre_hz(band: usize) -> f32 {
    LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf((band as f32 + 0.5) / BANDS as f32)
}

fn spans(sample_rate: u32) -> [Span; BANDS] {
    let bin_hz = sample_rate as f32 / WINDOW as f32;
    let edge = |band: usize| {
        let hz = LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf(band as f32 / BANDS as f32);
        ((hz / bin_hz).round() as usize).clamp(1, WINDOW / 2 - 1)
    };
    std::array::from_fn(|band| {
        let from = edge(band);
        let hz = band_centre_hz(band);
        Span {
            from,
            to: edge(band + 1).max(from + 1),
            // Bin 0 is the window's mean, no pitch at all.
            centre: (hz / bin_hz).clamp(1.0, (WINDOW / 2 - 2) as f32),
            tilt_db: TILT_DB_PER_OCTAVE * (hz / TILT_PIVOT_HZ).log2(),
        }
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
    const FRAME_S: f32 = 1.0 / 90.0;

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

    fn loudest(spectrum: &Spectrum) -> usize {
        (0..BANDS)
            .max_by(|&a, &b| spectrum.bands[a].total_cmp(&spectrum.bands[b]))
            .unwrap()
    }

    /// Plays `sound` at 90 frames a second, each frame analysing the window that ends at it,
    /// and returns the times of the beats heard.
    fn play(spectrum: &mut Spectrum, sound: &[f32]) -> Vec<f32> {
        let mut beats = Vec::new();
        let mut window = Box::new([0.0; WINDOW]);
        let mut frame = 0;
        loop {
            let end = (frame as f32 * FRAME_S * RATE as f32) as usize;
            if end > sound.len() {
                return beats;
            }
            let start = end.saturating_sub(WINDOW);
            window.fill(0.0);
            window[WINDOW - (end - start)..].copy_from_slice(&sound[start..end]);
            spectrum.update(&window, RATE, FRAME_S);
            if spectrum.beat == 1.0 {
                beats.push(frame as f32 * FRAME_S);
            }
            frame += 1;
        }
    }

    /// A kick drum every `every_s` for `seconds`, over a held chord.
    fn kicks(every_s: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let since = t % every_s;
                let kick = (-since / 0.12).exp()
                    * (TAU * (50.0 + 60.0 * (-since / 0.03).exp()) * since).sin();
                let chord = 0.08 * ((TAU * 220.0 * t).sin() + (TAU * 330.0 * t).sin());
                0.7 * kick + chord
            })
            .collect()
    }

    /// White noise from a fixed seed.
    fn noise(amplitude: f32, seconds: f32) -> Vec<f32> {
        let mut state = 0x2545_f491_u32;
        (0..(seconds * RATE as f32) as usize)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                amplitude * (state as f32 / u32::MAX as f32 * 2.0 - 1.0)
            })
            .collect()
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
        assert!(
            loudest(&spectrum).abs_diff(lit) <= 1,
            "{} for {lit}",
            loudest(&spectrum)
        );
        assert!(spectrum.bands[lit] > 0.85, "{}", spectrum.bands[lit]);
        assert!(spectrum.bands[band_of(8000.0)] < 0.2);
        assert!(spectrum.mid > spectrum.treble);
    }

    #[test]
    fn the_lowest_bands_tell_low_notes_apart() {
        for hz in [45.0, 60.0, 80.0, 110.0] {
            let mut spectrum = Spectrum::default();
            for _ in 0..10 {
                spectrum.update(&sine(hz, 0.5, 0), RATE, 0.02);
            }
            let lit = loudest(&spectrum);
            assert!(
                lit.abs_diff(band_of(hz)) <= 1,
                "{hz} Hz lit {lit}, not {}",
                band_of(hz)
            );
        }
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
        assert!(spectrum.peaks.iter().all(|&b| b < 0.01));
        assert!(spectrum.bass < 0.01 && spectrum.beat < 0.01);
    }

    #[test]
    fn a_quiet_song_fills_the_bands_once_the_loud_one_is_over() {
        let mut spectrum = Spectrum::default();
        let band = band_of(440.0);
        for _ in 0..100 {
            spectrum.update(&sine(440.0, 0.5, 0), RATE, 0.02);
        }
        let quiet = sine(440.0, 0.01, 0);
        for _ in 0..30 {
            spectrum.update(&quiet, RATE, 0.02);
        }
        assert!(
            spectrum.bands[band] < 0.45,
            "34 dB down at first: {}",
            spectrum.bands[band]
        );
        for _ in 0..750 {
            spectrum.update(&quiet, RATE, 0.02);
        }
        assert!(
            spectrum.bands[band] > 0.85,
            "then full: {}",
            spectrum.bands[band]
        );
        let silence = Box::new([0.0; WINDOW]);
        for _ in 0..750 {
            spectrum.update(&silence, RATE, 0.02);
        }
        spectrum.update(&sine(440.0, 0.0005, 0), RATE, 0.02);
        assert!(
            spectrum.bands[band] < 0.5,
            "near silence stays dark: {}",
            spectrum.bands[band]
        );
    }

    #[test]
    fn a_peak_holds_and_then_drops() {
        let mut spectrum = Spectrum::default();
        let band = band_of(1000.0);
        spectrum.update(&sine(1000.0, 0.5, 0), RATE, 0.02);
        let top = spectrum.peaks[band];
        let silence = Box::new([0.0; WINDOW]);
        for _ in 0..15 {
            spectrum.update(&silence, RATE, 0.02);
        }
        assert!(spectrum.bands[band] < 0.5 * top);
        assert_eq!(spectrum.peaks[band], top, "held");
        for _ in 0..50 {
            spectrum.update(&silence, RATE, 0.02);
        }
        assert!(
            spectrum.peaks[band] < 0.05,
            "dropped: {}",
            spectrum.peaks[band]
        );
    }

    #[test]
    fn kicks_beat_in_time_and_a_held_tone_does_not() {
        let mut spectrum = Spectrum::default();
        let beats = play(&mut spectrum, &kicks(0.5, 6.0));
        assert_eq!(beats.len(), 12, "{beats:?}");
        for (n, at) in beats.iter().enumerate() {
            let late = at - n as f32 * 0.5;
            assert!((0.0..0.04).contains(&late), "kick {n} heard {late} s late");
        }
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
    fn steady_noise_does_not_beat() {
        let mut spectrum = Spectrum::default();
        let beats = play(&mut spectrum, &noise(0.3, 6.0));
        let after_onset: Vec<_> = beats.iter().filter(|&&at| at > 0.3).collect();
        assert!(after_onset.is_empty(), "{after_onset:?}");
    }

    #[test]
    fn every_band_spans_at_least_one_bin() {
        for rate in [44_100, 48_000, 96_000] {
            let spans = spans(rate);
            assert!(spans.iter().all(|s| s.from >= 1 && s.to > s.from));
            assert!(spans.windows(2).all(|w| w[0].from <= w[1].from));
            assert!(spans[BANDS - 1].to < WINDOW / 2 + 1);
            assert!(
                spans
                    .iter()
                    .all(|s| s.centre >= 1.0 && (s.centre as usize) < WINDOW / 2)
            );
        }
    }
}
