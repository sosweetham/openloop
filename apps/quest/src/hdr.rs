//! HDR movies on the headset's SDR display (docs/ARCHITECTURE.md § Media): PQ and HLG pictures
//! are tone-mapped by the BT.2390 EETF on their brightest channel, as a table made here and
//! looked up by the picture's shader, then taken from BT.2020 to BT.709.

use openloop_protocol::{VideoColor, VideoInfo};

/// Entries in the tone-map's table, indexed by the PQ signal of a pixel's brightest channel.
pub const LUT_SIZE: usize = 1024;

const M1: f64 = 0.1593017578125;
const M2: f64 = 78.84375;
const C1: f64 = 0.8359375;
const C2: f64 = 18.8515625;
const C3: f64 = 18.6875;
/// PQ's signal 1.0, cd/m².
const PQ_PEAK: f64 = 10_000.0;
/// HLG's nominal display peak, cd/m².
pub const HLG_PEAK: f32 = 1000.0;
/// A source's peak when nothing says it.
const UNKNOWN_PEAK: f32 = 1000.0;
/// HDR10+ scenes' peaks are eased to over this many pictures, unless they jump.
const EASE_PICTURES: u32 = 8;
/// A scene whose peak is more than this many times the last, or less than its inverse, is taken
/// at once: a cut.
const JUMP: f32 = 2.0;

/// How a movie's signal maps to light.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Sdr = 0,
    Pq = 1,
    Hlg = 2,
}

impl Transfer {
    /// From H.273 transfer characteristics.
    pub fn of(color: &VideoColor) -> Self {
        match color.transfer {
            16 => Self::Pq,
            18 => Self::Hlg,
            _ => Self::Sdr,
        }
    }
}

/// PQ's signal `e`, 0..1, as cd/m².
pub fn pq_to_nits(e: f64) -> f64 {
    let p = e.clamp(0.0, 1.0).powf(1.0 / M2);
    ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1) * PQ_PEAK
}

/// `nits` as PQ's signal.
pub fn nits_to_pq(nits: f64) -> f64 {
    let l = (nits / PQ_PEAK).clamp(0.0, 1.0).powf(M1);
    ((C1 + C2 * l) / (1.0 + C3 * l)).powf(M2)
}

/// BT.2390's EETF: PQ signal `e` of a source mastered to `source_peak` cd/m², as the PQ signal
/// for a display whose most is `target_peak`. The source's black and the display's are taken as
/// none.
pub fn eetf(e: f64, source_peak: f64, target_peak: f64) -> f64 {
    let white = nits_to_pq(source_peak);
    if white <= 0.0 {
        return e;
    }
    let e1 = (e / white).clamp(0.0, 1.0);
    let most = nits_to_pq(target_peak) / white;
    if most >= 1.0 {
        return e.min(white);
    }
    let knee = 1.5 * most - 0.5;
    let e2 = if e1 < knee {
        e1
    } else {
        let t = (e1 - knee) / (1.0 - knee);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * knee
            + (t3 - 2.0 * t2 + t) * (1.0 - knee)
            + (-2.0 * t3 + 3.0 * t2) * most
    };
    e2 * white
}

/// The tone-map's table into `out`: entry `i` is for a brightest channel of PQ signal
/// `i / (LUT_SIZE - 1)`, and holds the light it is shown at, as a share of the display's white,
/// which shows `white` cd/m²; `source_peak` is the movie's.
pub fn lut(source_peak: f32, white: f32, out: &mut [f32; LUT_SIZE]) {
    let (peak, white) = (f64::from(source_peak.max(white)), f64::from(white));
    for (i, entry) in out.iter_mut().enumerate() {
        let e = i as f64 / (LUT_SIZE - 1) as f64;
        let shown = pq_to_nits(eetf(e, peak, white));
        *entry = (shown / white).clamp(0.0, 1.0) as f32;
    }
}

/// The movie's peak by its static metadata: the smaller of MaxCLL and the mastering display's
/// most when both are known, either alone, else [`UNKNOWN_PEAK`].
pub fn static_peak(info: &VideoInfo) -> f32 {
    let mastered = info
        .mastering
        .map(|m| m.max_luminance as f32 / 10_000.0)
        .filter(|&nits| nits >= 100.0);
    let cll = Some(f32::from(info.max_cll)).filter(|&nits| nits >= 100.0);
    match (cll, mastered) {
        (Some(cll), Some(mastered)) => cll.min(mastered),
        (None, Some(mastered)) => mastered,
        (Some(cll), None) => cll,
        (None, None) => UNKNOWN_PEAK,
    }
}

/// The peak the tone-map works to, picture by picture: the static one, or under HDR10+ each
/// scene's, never under the display's white, eased to unless it jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    now: f32,
    from: f32,
    to: f32,
    step: u32,
}

impl Peak {
    pub fn new(peak: f32) -> Self {
        Self {
            now: peak,
            from: peak,
            to: peak,
            step: EASE_PICTURES,
        }
    }

    /// The next picture's scene peak, cd/m², when its metadata gives one, with the display's
    /// `white`; the peak to tone-map it to.
    pub fn next(&mut self, scene: Option<f32>, white: f32) -> f32 {
        if let Some(scene) = scene.map(|s| s.max(white)) {
            let ratio = scene / self.to.max(1.0);
            if !(1.0 / JUMP..=JUMP).contains(&ratio) {
                *self = Self::new(scene);
                return self.now;
            }
            if scene != self.to {
                self.from = self.now;
                self.to = scene;
                self.step = 0;
            }
        }
        if self.step < EASE_PICTURES {
            self.step += 1;
            let t = self.step as f32 / EASE_PICTURES as f32;
            self.now = self.from + (self.to - self.from) * t;
        }
        self.now
    }
}

/// `value`, 0..1, as a half float's bits, for the table's texture.
pub fn half(value: f32) -> u16 {
    let bits = value.clamp(0.0, 65504.0).to_bits();
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    if exponent <= 0 {
        if exponent < -10 {
            return 0;
        }
        let shift = (14 - exponent) as u32;
        let significand = mantissa | 0x80_0000;
        return ((significand + (1 << (shift - 1))) >> shift) as u16;
    }
    let rounded = (exponent as u32) << 10 | (mantissa + 0x1000) >> 13;
    rounded.min(0x7bff) as u16
}

/// GLSL for a picture's shader: `hdr_light(c)` takes a sample of the movie, R'G'B' in BT.2020,
/// to BT.709 light as a share of the display's white, in two halves: `hdr_nits(c)` its light in
/// cd/m², which may be weighed with other samples', and `hdr_show(nits)` the tone map and the
/// gamut. It needs `u_hdr` (a [`Transfer`]),
/// `u_white` (cd/m²) and `u_lut`, the table, `LUT_SIZE` texels across.
pub const GLSL: &str = r#"
uniform int u_hdr;
uniform float u_white;
uniform sampler2D u_lut;
const float M1 = 0.1593017578125;
const float M2 = 78.84375;
const float C1 = 0.8359375;
const float C2 = 18.8515625;
const float C3 = 18.6875;
const mat3 BT2020_TO_BT709 = mat3(
    1.6605, -0.1246, -0.0182,
    -0.5876, 1.1329, -0.1006,
    -0.0728, -0.0083, 1.1187);
vec3 pq_to_nits(vec3 e) {
    vec3 p = pow(clamp(e, 0.0, 1.0), vec3(1.0 / M2));
    return pow(max(p - C1, 0.0) / (C2 - C3 * p), vec3(1.0 / M1)) * 10000.0;
}
float nits_to_pq(float nits) {
    float l = pow(clamp(nits / 10000.0, 0.0, 1.0), M1);
    return pow((C1 + C2 * l) / (1.0 + C3 * l), M2);
}
vec3 hlg_to_nits(vec3 e) {
    vec3 low = e * e / 3.0;
    vec3 high = (exp((e - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;
    vec3 scene = mix(low, high, step(0.5, e));
    float ys = dot(scene, vec3(0.2627, 0.6780, 0.0593));
    return 1000.0 * pow(max(ys, 1e-6), 0.2) * scene;
}
vec3 hdr_nits(vec3 c) {
    return u_hdr == 1 ? pq_to_nits(c) : hlg_to_nits(clamp(c, 0.0, 1.0));
}
vec3 hdr_show(vec3 nits) {
    float most_nits = max(max(nits.r, nits.g), nits.b);
    float signal = nits_to_pq(most_nits);
    float brightest = most_nits / u_white;
    float shown = texture(u_lut, vec2(signal * (1023.0 / 1024.0) + 0.5 / 1024.0, 0.5)).r;
    vec3 rgb = BT2020_TO_BT709 * (nits / u_white * (shown / max(brightest, 1e-6)));
    // Out of BT.709: towards its own luminance, as far as brings the most negative channel to 0.
    float y = dot(rgb, vec3(0.2126, 0.7152, 0.0722));
    float least = min(min(rgb.r, rgb.g), rgb.b);
    if (least < 0.0 && y > 0.0) {
        rgb = y + (rgb - y) * (y / (y - least));
    }
    rgb = max(rgb, 0.0);
    float most = max(max(rgb.r, rgb.g), rgb.b);
    return most > 1.0 ? rgb / most : rgb;
}
vec3 hdr_light(vec3 c) {
    return hdr_show(hdr_nits(c));
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use openloop_protocol::Mastering;

    // The shader's HLG and gamut, in f64, to check its constants against BT.2100 and BT.2087.
    const HLG_GAMMA: f64 = 1.2;
    const HLG_A: f64 = 0.17883277;
    const HLG_B: f64 = 0.28466892;
    const HLG_C: f64 = 0.55991073;

    /// HLG's signal `e`, 0..1, as scene light, 0..1 (BT.2100's inverse OETF).
    fn hlg_to_scene(e: f64) -> f64 {
        if e <= 0.5 {
            e * e / 3.0
        } else {
            (((e - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
        }
    }

    /// HLG's OOTF for one channel: scene light `e` of a pixel of scene luminance `ys`, as cd/m² on
    /// a display of [`HLG_PEAK`].
    fn hlg_ootf(e: f64, ys: f64) -> f64 {
        f64::from(HLG_PEAK) * ys.max(0.0).powf(HLG_GAMMA - 1.0) * e
    }

    /// BT.2020 to BT.709, linear RGB, rows by output channel.
    const BT2020_TO_BT709: [[f32; 3]; 3] = [
        [1.6605, -0.5876, -0.0728],
        [-0.1246, 1.1329, -0.0083],
        [-0.0182, -0.1006, 1.1187],
    ];

    #[test]
    fn pq_goes_both_ways_and_meets_its_reference_points() {
        for nits in [0.1, 1.0, 100.0, 203.0, 1000.0, 4000.0, 10_000.0] {
            let back = pq_to_nits(nits_to_pq(nits));
            assert!(
                (back - nits).abs() / nits < 1e-6,
                "{nits} came back as {back}"
            );
        }
        // BT.2100: 100 cd/m² is about 0.508, 1000 about 0.752, 10000 is 1.
        assert!((nits_to_pq(100.0) - 0.508).abs() < 0.001);
        assert!((nits_to_pq(1000.0) - 0.752).abs() < 0.001);
        assert!((nits_to_pq(10_000.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn hlg_meets_its_reference_points() {
        assert!((hlg_to_scene(0.5) - 1.0 / 12.0).abs() < 1e-9);
        assert!((hlg_to_scene(1.0) - 1.0).abs() < 1e-6);
        assert!((hlg_ootf(1.0, 1.0) - 1000.0).abs() < 1e-6);
        // BT.2408: HLG's reference white, signal 0.75, is shown at about 203 cd/m².
        let white = hlg_to_scene(0.75);
        assert!((hlg_ootf(white, white) - 203.0).abs() < 3.0);
    }

    #[test]
    fn the_eetf_keeps_the_mid_tones_and_rolls_the_highlights_off_to_the_display() {
        let (source, display) = (4000.0, 203.0);
        for nits in [0.5, 10.0, 40.0] {
            let e = nits_to_pq(nits);
            assert!(
                (eetf(e, source, display) - e).abs() < 1e-9,
                "{nits} cd/m² kept"
            );
        }
        let top = pq_to_nits(eetf(1.0, source, display));
        assert!(
            (top - display).abs() < 0.5,
            "the source's peak lands on the display's: {top}"
        );
        let mut last = 0.0;
        for i in 0..=1000 {
            let out = eetf(f64::from(i) / 1000.0, source, display);
            assert!(out + 1e-12 >= last, "monotonic");
            last = out;
        }
        let e = nits_to_pq(80.0);
        assert!(
            eetf(e, 100.0, 203.0) == e,
            "a source dimmer than the display is left alone"
        );
    }

    #[test]
    fn the_table_runs_from_black_to_the_displays_white() {
        let mut table = [0.0; LUT_SIZE];
        lut(4000.0, 203.0, &mut table);
        assert_eq!(table[0], 0.0);
        assert!((table[LUT_SIZE - 1] - 1.0).abs() < 0.01);
        assert!(table.windows(2).all(|w| w[1] >= w[0]));
        let white = (nits_to_pq(203.0) * (LUT_SIZE - 1) as f64).round() as usize;
        assert!(
            table[white] < 1.0 && table[white] > 0.6,
            "white is compressed a little"
        );
        let grey = (nits_to_pq(20.0) * (LUT_SIZE - 1) as f64).round() as usize;
        assert!((table[grey] - 20.0 / 203.0).abs() < 0.01, "grey as it is");
        let mut bright = [0.0; LUT_SIZE];
        lut(4000.0, 140.0, &mut bright);
        assert!(bright[grey] > table[grey], "Bright shows grey brighter");
    }

    #[test]
    fn the_gamut_matrix_keeps_white() {
        for row in BT2020_TO_BT709 {
            let sum: f32 = row.iter().sum();
            assert!((sum - 1.0).abs() < 0.001, "{row:?}");
        }
        // GLSL's mat3 takes columns.
        let [r, g, b] = BT2020_TO_BT709;
        for column in 0..3 {
            let [a, b, c] = [r[column], g[column], b[column]];
            assert!(
                GLSL.contains(&format!("{a}, {b}, {c}")),
                "column {column} in the shader"
            );
        }
        for constant in [HLG_A, HLG_B, HLG_C] {
            assert!(
                GLSL.contains(&constant.to_string()),
                "{constant} in the shader"
            );
        }
    }

    #[test]
    fn the_static_peak_takes_the_least_of_what_it_knows() {
        let mastering = Mastering {
            max_luminance: 40_000_000,
            ..Mastering::default()
        };
        let film = VideoInfo {
            mastering: Some(mastering),
            max_cll: 9877,
            ..VideoInfo::default()
        };
        assert_eq!(
            static_peak(&film),
            4000.0,
            "the film: its mastering display's 4000"
        );
        let cll = VideoInfo {
            max_cll: 1500,
            ..film
        };
        assert_eq!(static_peak(&cll), 1500.0);
        assert_eq!(static_peak(&VideoInfo::default()), 1000.0);
        let no_cll = VideoInfo { max_cll: 0, ..film };
        assert_eq!(static_peak(&no_cll), 4000.0);
    }

    #[test]
    fn scene_peaks_ease_unless_they_jump() {
        let mut peak = Peak::new(1000.0);
        assert_eq!(peak.next(None, 203.0), 1000.0);
        let first = peak.next(Some(1500.0), 203.0);
        assert!(first > 1000.0 && first < 1500.0, "eased: {first}");
        for _ in 0..EASE_PICTURES {
            peak.next(None, 203.0);
        }
        assert_eq!(peak.now, 1500.0);
        assert_eq!(
            peak.next(Some(4000.0), 203.0),
            4000.0,
            "a cut to more than twice"
        );
        assert_eq!(
            peak.next(Some(100.0), 203.0),
            203.0,
            "never under white, and at once"
        );
    }

    #[test]
    fn halves_round_trip_the_tables_values() {
        for (value, bits) in [(0.0, 0), (1.0, 0x3c00), (0.5, 0x3800), (0.25, 0x3400)] {
            assert_eq!(half(value), bits, "{value}");
        }
        let small = half(0.00001);
        assert!(small > 0 && small < 0x0400, "subnormal: {small:#x}");
    }
}
