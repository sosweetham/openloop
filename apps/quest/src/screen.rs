//! The screen photos and movies are shown on, and a movie's subtitles along its bottom
//! (docs/ARCHITECTURE.md § Media): where it stands, how large it is, and how many texels it
//! takes. Free of Android, so its tests run on the host.

use glam::{Quat, Vec3};
use openloop_protocol::Pose;

use crate::ui::{Canvas, Rgba};

/// How large the screen is: as wide as `width_m` at most, `distance_m` ahead of the eyes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub name: &'static str,
    pub width_m: f32,
    pub distance_m: f32,
}

/// Small to a cinema's wall. A larger screen also stands further away, so that it grows in the
/// eye by less than it grows (44° to 71° across) and the eyes converge less on it, which is
/// easier on them; the largest is a picture a cinema's middle rows see.
pub const SIZES: [Size; 5] = [
    Size {
        name: "Small",
        width_m: 1.6,
        distance_m: 2.0,
    },
    Size {
        name: "Medium",
        width_m: 2.8,
        distance_m: 2.6,
    },
    Size {
        name: "Large",
        width_m: 4.2,
        distance_m: 3.4,
    },
    Size {
        name: "Huge",
        width_m: 6.4,
        distance_m: 4.8,
    },
    Size {
        name: "Cinema",
        width_m: 10.0,
        distance_m: 7.0,
    },
];
/// The screen's room is this much wider than high: a 16:9 picture fills its width.
const ROOM_ASPECT: f32 = 1.75;

/// How far the screen bends around the wearer: its radius is the distance to it over `bend`, so
/// at 1 every point of it is as far from the eyes as its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub name: &'static str,
    pub bend: f32,
}

pub const CURVES: [Curve; 4] = [
    Curve {
        name: "Flat",
        bend: 0.0,
    },
    Curve {
        name: "Slight",
        bend: 0.35,
    },
    Curve {
        name: "Curved",
        bend: 0.7,
    },
    Curve {
        name: "Wrap",
        bend: 1.0,
    },
];

/// What surrounds the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Environment {
    /// Whatever the eyes show without a screen: the placeholder, or a visualizer fading out.
    #[default]
    None,
    /// A dark cinema hall lit by the picture.
    Theatre,
}

/// The wearer's choice of screen, kept on the headset between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// In [`SIZES`].
    pub size: usize,
    /// In [`CURVES`].
    pub curve: usize,
    pub environment: Environment,
}

impl Default for View {
    fn default() -> Self {
        Self {
            size: 1,
            curve: 0,
            environment: Environment::None,
        }
    }
}

impl View {
    /// `step` sizes larger, or smaller when negative, stopping at either end.
    pub fn resized(self, step: i8) -> Self {
        Self {
            size: stepped(self.size, step, SIZES.len()),
            ..self
        }
    }

    /// `step` curves more bent, or less when negative, stopping at either end.
    pub fn bent(self, step: i8) -> Self {
        Self {
            curve: stepped(self.curve, step, CURVES.len()),
            ..self
        }
    }

    pub fn with_theatre(self, on: bool) -> Self {
        let environment = if on {
            Environment::Theatre
        } else {
            Environment::None
        };
        Self {
            environment,
            ..self
        }
    }

    pub fn theatre(self) -> bool {
        self.environment == Environment::Theatre
    }

    pub fn size(self) -> Size {
        SIZES[self.size.min(SIZES.len() - 1)]
    }

    pub fn curve(self) -> Curve {
        CURVES[self.curve.min(CURVES.len() - 1)]
    }

    /// The view as [`View::text`] writes it: lines it cannot read keep their defaults.
    pub fn parse(text: &str) -> Self {
        let mut view = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let named = |names: &[&str]| {
                names
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(value.trim()))
            };
            match key.trim() {
                "size" => {
                    if let Some(i) = named(&SIZES.map(|s| s.name)) {
                        view.size = i;
                    }
                }
                "curve" => {
                    if let Some(i) = named(&CURVES.map(|c| c.name)) {
                        view.curve = i;
                    }
                }
                "environment" => match value.trim() {
                    "theatre" => view.environment = Environment::Theatre,
                    "none" => view.environment = Environment::None,
                    _ => {}
                },
                _ => {}
            }
        }
        view
    }

    /// One `key=value` line a choice, by name, so that a reordered table keeps the choice.
    pub fn text(self) -> String {
        let environment = match self.environment {
            Environment::None => "none",
            Environment::Theatre => "theatre",
        };
        format!(
            "size={}\ncurve={}\nenvironment={environment}\n",
            self.size().name,
            self.curve().name
        )
    }
}

fn stepped(index: usize, step: i8, len: usize) -> usize {
    index.saturating_add_signed(step.into()).min(len - 1)
}

/// The screen's middle sits this far below the eyes, where the neck rests.
const BELOW_EYES_M: f32 = 0.05;
/// Pictures are drawn at most this many texels on their longer side: across even the largest
/// screen the display has fewer pixels than that.
pub const MAX_TEXELS: u32 = 2560;

pub const CAPTION_PIXELS: (usize, usize) = (1600, 240);
const CAPTION_SIZE: f32 = 50.0;
const CAPTION_LINE: f32 = 62.0;
const CAPTION_LINES: usize = 3;
const CAPTION_PAD: f32 = 18.0;
/// Between the subtitles and the bottom of the picture, of the screen's width.
const CAPTION_MARGIN: f32 = 0.014;
const CAPTION_INK: Rgba = [255, 255, 255, 255];
const CAPTION_BOX: Rgba = [0, 0, 0, 170];

/// Where the wearer watches from: the eyes of `head`, upright and turned the way it looks.
pub fn anchor(head: &Pose) -> Pose {
    let forward = Quat::from_array(head.orientation) * Vec3::NEG_Z;
    let flat = Vec3::new(forward.x, 0.0, forward.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let yaw = (-flat.x).atan2(-flat.z);
    Pose {
        position: head.position,
        orientation: Quat::from_rotation_y(yaw).to_array(),
    }
}

/// A screen, or its subtitles, in the tracking space: upright, facing the wearer at `anchor`,
/// its middle `distance_m` ahead, and flat or bent around them on a cylinder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub anchor: Pose,
    pub distance_m: f32,
    /// Across, along its curve; and high.
    pub size_m: (f32, f32),
    /// The height of its middle.
    pub middle_y: f32,
    /// The height of its middle where it was placed. `middle_y` is derived from it and never the
    /// other way round, so that the placed screen is the same at every lift.
    placed_y: f32,
    /// How far the screen stands above where it was placed, so that the theatre's seats keep
    /// clear of it (`crate::hall::lift`).
    pub lift_m: f32,
    /// Of its cylinder; `None` when flat.
    pub radius_m: Option<f32>,
    /// How far right of the screen's middle a part of it is, along its surface.
    across_m: f32,
}

impl Layout {
    /// The screen for a picture `aspect` wide to high, as large as `view` holds, before the wearer
    /// at `anchor`. It is flat when `curves` is false: the runtime has no cylinder layers.
    pub fn new(anchor: &Pose, view: View, aspect: f32, curves: bool) -> Self {
        let size = view.size();
        let bend = if curves { view.curve().bend } else { 0.0 };
        Self {
            anchor: *anchor,
            distance_m: size.distance_m,
            size_m: fit(aspect, (size.width_m, size.width_m / ROOM_ASPECT)),
            middle_y: anchor.position[1] - BELOW_EYES_M,
            placed_y: anchor.position[1] - BELOW_EYES_M,
            lift_m: 0.0,
            radius_m: (bend > 0.0).then(|| size.distance_m / bend),
            across_m: 0.0,
        }
    }

    /// The screen `lift_m` above where it was placed.
    pub fn lifted(self, lift_m: f32) -> Self {
        Self {
            middle_y: self.placed_y + lift_m,
            lift_m,
            ..self
        }
    }

    /// The screen where it was placed, before any lift.
    pub fn placed(self) -> Self {
        self.lifted(0.0)
    }

    /// Ahead of the wearer, level.
    pub fn forward(&self) -> Vec3 {
        Quat::from_array(self.anchor.orientation) * Vec3::NEG_Z
    }

    /// The middle of the picture.
    pub fn middle(&self) -> Vec3 {
        let eyes = Vec3::from_array(self.anchor.position);
        let ahead = eyes + self.forward() * self.distance_m;
        Vec3::new(ahead.x, self.middle_y, ahead.z)
    }

    /// The layer's pose: the middle of a quad, or the centre of a cylinder, whose picture is on
    /// its inside around -Z (XR_KHR_composition_layer_cylinder).
    pub fn pose(&self) -> Pose {
        let turn = Quat::from_array(self.anchor.orientation);
        match self.radius_m {
            Some(radius) => Pose {
                position: (self.middle() - self.forward() * radius).to_array(),
                // A part to the right is further round the cylinder, clockwise from above.
                orientation: (turn * Quat::from_rotation_y(-self.across_m / radius)).to_array(),
            },
            None => Pose {
                position: (self.middle() + turn * Vec3::X * self.across_m).to_array(),
                orientation: self.anchor.orientation,
            },
        }
    }

    /// The part of the screen at `[u, v, width, height]` of it, v down, on its surface.
    pub fn part(&self, [u, v, w, h]: [f32; 4]) -> Self {
        let (width, height) = self.size_m;
        let across = (u + w / 2.0 - 0.5) * width;
        let down = (v + h / 2.0 - 0.5) * height;
        Self {
            size_m: (w * width, h * height),
            middle_y: self.middle_y - down,
            placed_y: self.placed_y - down,
            across_m: self.across_m + across,
            ..*self
        }
    }

    /// The angle a curved screen spans around its cylinder's centre.
    pub fn central_angle(&self) -> Option<f32> {
        self.radius_m.map(|radius| self.size_m.0 / radius)
    }

    pub fn aspect(&self) -> f32 {
        self.size_m.0 / self.size_m.1
    }

    /// The subtitles' layer: as wide as the screen and on its surface, along its bottom.
    pub fn caption(&self) -> Self {
        let (width, height) = self.size_m;
        let (pixels_w, pixels_h) = CAPTION_PIXELS;
        let caption_h = width * pixels_h as f32 / pixels_w as f32;
        let drop = (height / 2.0 - caption_h / 2.0 - width * CAPTION_MARGIN).max(0.0);
        Self {
            size_m: (width, caption_h),
            middle_y: self.middle_y - drop,
            placed_y: self.placed_y - drop,
            ..*self
        }
    }
}

/// A picture `aspect` wide to high, as large as fits in `room`.
fn fit(aspect: f32, (width, height): (f32, f32)) -> (f32, f32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        16.0 / 9.0
    };
    if aspect >= width / height {
        (width, width / aspect)
    } else {
        (height * aspect, height)
    }
}

/// The texels a picture `width` × `height` is drawn into: its own, at most [`MAX_TEXELS`] on
/// the longer side.
pub fn texels(width: u32, height: u32) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let longer = width.max(height);
    if longer <= MAX_TEXELS {
        return (width, height);
    }
    let scale = |side: u32| (u64::from(side) * u64::from(MAX_TEXELS) / u64::from(longer)).max(1);
    (scale(width) as u32, scale(height) as u32)
}

/// The levels of a full mipmap chain for a `width` × `height` image, down to 1 × 1.
pub fn mip_levels(width: u32, height: u32) -> u32 {
    u32::BITS - width.max(height).max(1).leading_zeros()
}

/// Pixels a degree in the middle of the Quest 3's display, where the screen is watched.
const DISPLAY_PIXELS_PER_DEGREE: f32 = 25.0;
/// A movie's surface has this many texels for each display pixel the screen covers, so that the
/// compositor's bilinear sampling of it, at a phase that moves with the head, finds the picture
/// already filtered to the display and adds no shimmer of its own (docs/ARCHITECTURE.md § Media).
const FOOTPRINT_MARGIN: f32 = 1.25;

/// The texels a movie `width` × `height` is drawn into on a screen as large as `view` holds, curved
/// only when `curves`: as many as the display has pixels across the screen, times
/// [`FOOTPRINT_MARGIN`], never more than [`texels`] gives the picture.
pub fn footprint(width: u32, height: u32, view: View, curves: bool) -> (u32, u32) {
    let own = texels(width, height);
    let size = view.size();
    let (across_m, down_m) = fit(
        width.max(1) as f32 / height.max(1) as f32,
        (size.width_m, size.width_m / ROOM_ASPECT),
    );
    let distance = size.distance_m;
    let curved = curves && view.curve().bend > 0.0;
    let across = if curved {
        across_m / distance
    } else {
        2.0 * (across_m / 2.0 / distance).atan()
    };
    let down = 2.0 * (down_m / 2.0 / distance).atan();
    let pixels = |radians: f32| radians.to_degrees() * DISPLAY_PIXELS_PER_DEGREE * FOOTPRINT_MARGIN;
    let scale = (pixels(across) / own.0 as f32)
        .max(pixels(down) / own.1 as f32)
        .min(1.0);
    let side = |texels: u32| ((texels as f32 * scale).round() as u32).max(1);
    (side(own.0), side(own.1))
}

/// The most taps [`spread`] puts across one pixel on either axis: a tent a texel apart at most for
/// a pixel up to six texels wide, as an 8K picture is on the smallest screen.
pub const MAX_TAPS: u32 = 12;
/// A picture this little larger than its pixels takes one tap a pixel: a tent of two taps would
/// soften it, and cost an HDR picture twice its light, for a texel in twenty.
const NEAR_ONE: f32 = 1.05;

/// How a picture is sampled into each pixel of its surface: `taps` across and down, `step` apart
/// in texture coordinates, each weighted by a tent that falls to nothing `reach` from the pixel's
/// centre. Every coordinate is of the picture's texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    pub step: [f32; 2],
    pub taps: [u32; 2],
    pub reach: [f32; 2],
}

/// How a picture `texels` across and down, at `[u, v, width, height]` of its texture, is sampled
/// when drawn into `target` pixels. A pixel covering `r` texels on an axis, more than one, takes a
/// tent reaching `r` either side (to the next pixels' centres), sampled by bilinear taps at most a
/// texel apart so that every texel under it counts: a tent's spectrum falls off far faster than a
/// box's, so fine regular detail (halftone, hatching, a lattice of lights) does not fold back into
/// a moiré. A pixel with a texel of its own takes one tap at its centre.
pub fn spread(picture: [f32; 4], texels: (u32, u32), target: (u32, u32)) -> Spread {
    let axis = |texels: u32, target: u32, share: f32| {
        let r = texels.max(1) as f32 / target.max(1) as f32;
        if r <= NEAR_ONE {
            return (0.0, 1, 0.0);
        }
        let taps = ((2.0 * r).ceil() as u32 - 1).clamp(1, MAX_TAPS);
        let texel = share / texels.max(1) as f32;
        let apart = 2.0 * r / (taps + 1) as f32;
        (apart * texel, taps, r * texel)
    };
    let (step_u, taps_u, reach_u) = axis(texels.0, target.0, picture[2]);
    let (step_v, taps_v, reach_v) = axis(texels.1, target.1, picture[3]);
    Spread {
        step: [step_u, step_v],
        taps: [taps_u, taps_v],
        reach: [reach_u, reach_v],
    }
}

/// Texels of a decoded buffer: left, top, right and bottom, the right and bottom exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    fn within(self, (width, height): (i32, i32)) -> bool {
        0 <= self.left
            && self.left < self.right
            && self.right <= width
            && 0 <= self.top
            && self.top < self.bottom
            && self.bottom <= height
    }
}

/// Where a movie's picture lies in a decoded buffer `buffer` texels across and down: the image's
/// own crop when it is a part of the buffer, else the decoder's crop, else the stream's size from
/// the top-left. A decoder pads a picture out to whole coding blocks (1608 lines coded as 1616),
/// and an external texture spans the whole buffer, padding and all.
pub fn visible(
    buffer: (i32, i32),
    image_crop: Option<Rect>,
    decoder_crop: Option<Rect>,
    stream: (u32, u32),
) -> Rect {
    let whole = Rect {
        left: 0,
        top: 0,
        right: buffer.0,
        bottom: buffer.1,
    };
    if let Some(crop) = image_crop.filter(|c| c.within(buffer) && *c != whole) {
        return crop;
    }
    if let Some(crop) = decoder_crop.filter(|c| c.within(buffer)) {
        return crop;
    }
    let side = |stream: u32, buffer: i32| {
        i32::try_from(stream)
            .unwrap_or(i32::MAX)
            .clamp(1, buffer.max(1))
    };
    Rect {
        right: side(stream.0, buffer.0),
        bottom: side(stream.1, buffer.1),
        ..whole
    }
}

/// `rect` of a buffer `buffer` texels across and down, as `[u, v, width, height]` of its texture,
/// and the box taps are clamped to, `[u0, v0, u1, v1]`: half a texel in from the rect's edges, so
/// that a bilinear tap at the edge takes only the picture's own texels, never the padding.
pub fn sampled(rect: Rect, buffer: (i32, i32)) -> ([f32; 4], [f32; 4]) {
    let (w, h) = (buffer.0.max(1) as f32, buffer.1.max(1) as f32);
    let (u, v) = (rect.left as f32 / w, rect.top as f32 / h);
    let (uw, vh) = (rect.width() as f32 / w, rect.height() as f32 / h);
    let (half_u, half_v) = (0.5 / w, 0.5 / h);
    (
        [u, v, uw, vh],
        [u + half_u, v + half_v, u + uw - half_u, v + vh - half_v],
    )
}

/// Paints `text` as subtitles onto `canvas`, which is [`CAPTION_PIXELS`] at a scale of 1: its
/// lines wrapped, the last of them along the bottom, on a dark box; clear elsewhere.
pub fn draw_caption(canvas: &mut Canvas, text: &str) {
    canvas.clear();
    let (width, height) = (canvas.width as f32, canvas.height as f32);
    let room = width - 4.0 * CAPTION_PAD;
    let lines = caption_lines(canvas, text, room);
    if lines.is_empty() {
        return;
    }
    let widest = lines
        .iter()
        .map(|line| canvas.measure(CAPTION_SIZE, line))
        .fold(0.0, f32::max)
        .min(room);
    let box_w = widest + 2.0 * CAPTION_PAD;
    let box_h = lines.len() as f32 * CAPTION_LINE + CAPTION_PAD;
    let top = height - box_h;
    canvas.rounded_rect((width - box_w) / 2.0, top, box_w, box_h, 12.0, CAPTION_BOX);
    for (i, line) in lines.iter().enumerate() {
        let baseline = top + CAPTION_PAD / 2.0 + (i as f32 + 1.0) * CAPTION_LINE - 14.0;
        canvas.text_centred(width / 2.0, baseline, CAPTION_SIZE, room, line, CAPTION_INK);
    }
}

/// `text` wrapped to at most [`CAPTION_LINES`] lines `room` wide: the lines past the last are
/// joined to it, and what does not fit is cut from it with an ellipsis.
fn caption_lines(canvas: &Canvas, text: &str, room: f32) -> Vec<String> {
    let mut lines = wrap(canvas, CAPTION_SIZE, text, room);
    if lines.len() > CAPTION_LINES {
        let rest = lines.split_off(CAPTION_LINES - 1).join(" ");
        lines.push(canvas.fit(CAPTION_SIZE, &rest, room).into_owned());
    }
    lines
}

/// `text` broken into lines no wider than `max` at `size`, at its own line breaks and between
/// words; a word wider than a line has the line to itself.
fn wrap(canvas: &Canvas, size: f32, text: &str, max: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && canvas.measure(size, &longer) > max {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = longer;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::host_font;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn a_full_mip_chain_reaches_one_texel() {
        assert_eq!(mip_levels(1, 1), 1);
        assert_eq!(mip_levels(1920, 1080), 11);
        assert_eq!(mip_levels(2048, 1152), 12);
        assert_eq!(mip_levels(1280, 720), 11);
        assert_eq!(mip_levels(640, 2560), 12);
        assert_eq!(mip_levels(0, 0), 1);
        for (w, h) in [(1920, 1080), (2560, 1440), (853, 480)] {
            let smallest = w.max(h) >> (mip_levels(w, h) - 1);
            assert_eq!(smallest, 1, "{w}x{h}");
        }
    }

    #[test]
    fn a_picture_drawn_smaller_takes_a_tent_of_taps_at_most_a_texel_apart() {
        let whole = [0.0, 0.0, 1.0, 1.0];
        let one = spread(whole, (1920, 1080), (1920, 1080));
        assert_eq!(one.taps, [1, 1]);
        assert_eq!((one.step, one.reach), ([0.0; 2], [0.0; 2]));
        // Drawn larger, a pixel still takes one tap.
        assert_eq!(spread(whole, (1280, 720), (1769, 995)).taps, [1, 1]);
        assert_eq!(
            spread(whole, (2560, 1072), (2558, 1071)).taps,
            [1, 1],
            "1440p on its 2558-pixel screen"
        );
        assert_eq!(spread(whole, (2560, 1072), (2400, 1005)).taps, [2, 2]);
        // 4K into 2560: a pixel is 1.5 texels; two taps a texel apart, the tent reaching 1.5.
        let s = spread(whole, (3840, 2160), (2560, 1440));
        assert_eq!(s.taps, [2, 2]);
        assert!((s.step[0] * 3840.0 - 1.0).abs() < 1e-4, "{s:?}");
        assert!((s.reach[1] * 2160.0 - 1.5).abs() < 1e-4, "{s:?}");
        for texels in [1921, 2560, 3840, 5000, 7680, 8192] {
            let s = spread(whole, (texels, 100), (1365, 100));
            let r = texels as f32 / 1365.0;
            let apart = s.step[0] * texels as f32;
            assert!(apart <= 1.0 + 1e-4, "{texels}: taps {apart} texels apart");
            // The outermost taps sit inside the tent, so each has some weight.
            let outer = (s.taps[0] - 1) as f32 / 2.0 * apart;
            assert!(outer < r, "{texels}: {outer} past {r}");
            assert!(s.taps[0] <= MAX_TAPS);
        }
        // Only the axis with more texels than pixels is spread.
        assert_eq!(spread(whole, (3000, 1000), (1500, 1000)).taps, [3, 1]);
        // A cropped picture spreads by its share of the texture.
        let s = spread([0.0, 0.0, 0.5, 1.0], (3840, 2160), (2560, 1440));
        assert!((s.reach[0] - 0.5 * 1.5 / 3840.0).abs() < 1e-9);
    }

    #[test]
    fn a_movie_is_drawn_at_the_display_pixels_its_screen_covers_and_no_more() {
        let medium = View::default();
        let (w, h) = footprint(3840, 2160, medium, true);
        // Medium is 2.8 m at 2.6 m, 56.6 by 33.7 degrees: 1415 by 842 pixels, and a quarter
        // more on the axis that needs more of the picture's texels.
        assert!((1850..1900).contains(&w), "{w}");
        assert_eq!(h, (w as f32 * 9.0 / 16.0).round() as u32);
        // Larger screens are more pixels across, up to the picture's own.
        let mut last = 0;
        for size in 0..SIZES.len() {
            let view = View { size, ..medium };
            let (w, _) = footprint(7680, 4320, view, true);
            assert!(w > last && w <= MAX_TEXELS, "{w}");
            last = w;
        }
        assert_eq!(footprint(1280, 720, medium, true), (1280, 720));
        assert_eq!(footprint(1920, 1080, medium.resized(9), true), (1920, 1080));
        // A wrapped screen spans its arc's angle, a little more than the flat chord.
        let wrap = medium.bent(9);
        assert!(footprint(3840, 1608, wrap, true).0 > footprint(3840, 1608, wrap, false).0);
        // A tall picture is held to the room's height.
        let (w, h) = footprint(1080, 1920, medium, true);
        assert!(h < 1920 && w < h, "{w}x{h}");
    }

    #[test]
    fn the_picture_is_the_visible_part_of_the_buffer_sampled_half_a_texel_in() {
        let rect = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        let buffer = (3840, 1616);
        let whole = rect(0, 0, 3840, 1616);
        // An image's crop that is the whole buffer says nothing; the stream's size does.
        assert_eq!(
            visible(buffer, Some(whole), None, (3840, 1608)),
            rect(0, 0, 3840, 1608)
        );
        assert_eq!(
            visible(
                buffer,
                Some(whole),
                Some(rect(0, 0, 3840, 1606)),
                (3840, 1608)
            ),
            rect(0, 0, 3840, 1606)
        );
        assert_eq!(
            visible(
                buffer,
                Some(rect(0, 2, 3840, 1610)),
                Some(whole),
                (3840, 1608)
            ),
            rect(0, 2, 3840, 1610)
        );
        // A crop outside the buffer is passed over; a stream larger than it is held to it.
        assert_eq!(
            visible(buffer, Some(rect(0, 0, 4000, 1616)), None, (4096, 2160)),
            whole
        );
        let ([u, v, w, h], [u0, v0, u1, v1]) = sampled(rect(0, 0, 3840, 1608), buffer);
        assert_eq!((u, v, w), (0.0, 0.0, 1.0));
        assert!((h - 1608.0 / 1616.0).abs() < 1e-6);
        assert!((u0 - 0.5 / 3840.0).abs() < 1e-7 && (v0 - 0.5 / 1616.0).abs() < 1e-7);
        assert!((u1 - (1.0 - 0.5 / 3840.0)).abs() < 1e-6);
        // The last tap is centred on the last visible line, well clear of the padding.
        assert!((v1 * 1616.0 - 1607.5).abs() < 1e-3, "{}", v1 * 1616.0);
    }

    fn head_turned_left_and_tilted() -> Pose {
        let turned =
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(0.4);
        Pose {
            position: [1.0, 1.6, 2.0],
            orientation: turned.to_array(),
        }
    }

    #[test]
    fn the_screen_stands_ahead_of_the_head_upright_and_facing_it() {
        let anchor = anchor(&head_turned_left_and_tilted());
        let screen = Layout::new(&anchor, View::default(), 16.0 / 9.0, true);
        let pose = screen.pose();
        // Turned left a quarter: ahead is -X, whatever the pitch.
        assert!(close(pose.position, [1.0 - 2.6, 1.6 - BELOW_EYES_M, 2.0]));
        let facing = Quat::from_array(pose.orientation);
        assert!(
            close((facing * Vec3::Z).to_array(), [1.0, 0.0, 0.0]),
            "towards the head"
        );
        assert!(
            close((facing * Vec3::Y).to_array(), [0.0, 1.0, 0.0]),
            "upright"
        );
        assert_eq!(screen.radius_m, None);
        assert_eq!(screen.central_angle(), None);
    }

    #[test]
    fn the_screen_fits_the_picture_into_its_size() {
        let anchor = anchor(&head_turned_left_and_tilted());
        let at = |aspect| Layout::new(&anchor, View::default(), aspect, true).size_m;
        let (w, h) = at(16.0 / 9.0);
        assert!((w - 2.8).abs() < 1e-4 && (h - 1.575).abs() < 1e-4);
        let (w, h) = at(2.0 / 3.0);
        assert!((h - 1.6).abs() < 1e-4 && (w - 1.6 * 2.0 / 3.0).abs() < 1e-4);
        assert_eq!(at(f32::NAN), at(16.0 / 9.0));
    }

    #[test]
    fn larger_screens_stand_further_away_and_grow_in_the_eye_by_less() {
        let degrees = |s: &Size| 2.0 * (s.width_m / 2.0 / s.distance_m).atan().to_degrees();
        for pair in SIZES.windows(2) {
            assert!(pair[1].width_m > pair[0].width_m);
            assert!(pair[1].distance_m > pair[0].distance_m);
            assert!(degrees(&pair[1]) > degrees(&pair[0]));
        }
        let (least, most) = (degrees(&SIZES[0]), degrees(&SIZES[SIZES.len() - 1]));
        assert!((40.0..50.0).contains(&least), "{least}");
        assert!((65.0..75.0).contains(&most), "{most}");
        assert_eq!(View::default().size().name, "Medium");
    }

    #[test]
    fn a_curved_screen_keeps_its_middle_and_width_on_a_cylinder_around_the_wearer() {
        let head = Pose {
            position: [0.0, 1.2, 0.0],
            orientation: Quat::IDENTITY.to_array(),
        };
        let anchor = anchor(&head);
        for (curve, bend) in CURVES.iter().enumerate().skip(1).map(|(i, c)| (i, c.bend)) {
            for (size, table) in SIZES.iter().enumerate() {
                let view = View {
                    size,
                    curve,
                    environment: Environment::None,
                };
                let screen = Layout::new(&anchor, view, 16.0 / 9.0, true);
                let radius = screen.radius_m.unwrap();
                let distance = table.distance_m;
                assert!((radius - distance / bend).abs() < 1e-4);
                let angle = screen.central_angle().unwrap();
                assert!(
                    (angle * radius - screen.size_m.0).abs() < 1e-4,
                    "arc is the width"
                );
                assert!(angle < std::f32::consts::PI, "{angle}");
                // The cylinder's -Z, the middle of the picture, is the screen's middle.
                let centre = Vec3::from_array(screen.pose().position);
                let middle = centre + Vec3::NEG_Z * radius;
                assert!(close(middle.to_array(), [0.0, 1.15, -distance]));
            }
        }
        let wrap = Layout::new(&anchor, View::default().bent(10), 1.0, true);
        assert!(
            close(wrap.pose().position, [0.0, 1.15, 0.0]),
            "around the eyes"
        );
        let flat = Layout::new(&anchor, View::default().bent(10), 1.0, false);
        assert_eq!(flat.radius_m, None, "no cylinder layers");
    }

    #[test]
    fn the_view_steps_within_its_tables_and_survives_a_restart() {
        let view = View::default();
        assert_eq!(view.resized(-5).size, 0);
        assert_eq!(view.resized(9).size, SIZES.len() - 1);
        assert_eq!(view.bent(-1).curve, 0);
        assert_eq!(view.bent(9).curve, CURVES.len() - 1);
        for view in [
            View::default(),
            View::default().resized(3).bent(2).with_theatre(true),
            View::default().resized(-1).bent(1),
        ] {
            assert_eq!(View::parse(&view.text()), view, "{}", view.text());
        }
        assert_eq!(View::parse(""), View::default());
        let odd = View::parse("size=Colossal\ncurve=wrap\nnonsense\nenvironment=moon\n");
        assert_eq!(odd, View::default().bent(3));
        assert!(View::default().with_theatre(true).theatre());
    }

    #[test]
    fn large_pictures_are_drawn_into_fewer_texels() {
        assert_eq!(texels(1920, 1080), (1920, 1080));
        assert_eq!(texels(3840, 2160), (2560, 1440));
        assert_eq!(texels(2000, 4000), (1280, 2560));
        assert_eq!(texels(0, 0), (1, 1));
    }

    #[test]
    fn subtitles_run_along_the_bottom_of_the_screen_on_its_surface() {
        let head = Pose {
            position: [0.0, 1.55, 0.0],
            orientation: Quat::IDENTITY.to_array(),
        };
        let anchor = anchor(&head);
        for curve in 0..CURVES.len() {
            let view = View::default().bent(curve as i8);
            let screen = Layout::new(&anchor, view, 16.0 / 9.0, true);
            let caption = screen.caption();
            let (w, h) = caption.size_m;
            assert!((w - 2.8).abs() < 1e-4 && (h - 0.42).abs() < 1e-4);
            let bottom = caption.middle_y - h / 2.0;
            let margin = 2.8 * CAPTION_MARGIN;
            assert!((bottom - (1.5 - 1.575 / 2.0 + margin)).abs() < 1e-4);
            assert_eq!(caption.radius_m, screen.radius_m, "the same cylinder");
            assert_eq!(caption.central_angle(), screen.central_angle());
            let (a, b) = (caption.pose().position, screen.pose().position);
            assert!((a[0] - b[0]).abs() < 1e-5 && (a[2] - b[2]).abs() < 1e-5);
        }
    }

    #[test]
    fn a_part_of_the_screen_sits_on_its_surface_where_its_uv_says() {
        let head = Pose {
            position: [0.0, 1.55, 0.0],
            orientation: Quat::IDENTITY.to_array(),
        };
        let anchor = anchor(&head);
        for curves in [false, true] {
            let view = View::default().bent(2);
            let screen = Layout::new(&anchor, view, 16.0 / 9.0, curves);
            let (w, h) = screen.size_m;
            // The right half's lower quarter.
            let part = screen.part([0.5, 0.75, 0.5, 0.25]);
            assert!(
                (part.size_m.0 - w / 2.0).abs() < 1e-5 && (part.size_m.1 - h / 4.0).abs() < 1e-5
            );
            assert!((part.middle_y - (screen.middle_y - h * 0.375)).abs() < 1e-5);
            // The part's middle, a quarter of the width right of the screen's, on its surface.
            let pose = part.pose();
            let turn = Quat::from_array(pose.orientation);
            let middle = match part.radius_m {
                Some(radius) => Vec3::from_array(pose.position) + turn * Vec3::NEG_Z * radius,
                None => Vec3::from_array(pose.position),
            };
            let along = match part.radius_m {
                Some(radius) => {
                    let centre = Vec3::from_array(screen.pose().position);
                    (middle - centre).with_y(0.0).angle_between(Vec3::NEG_Z) * radius
                }
                None => middle.x,
            };
            assert!(middle.x > 0.0, "to the right: {middle}");
            assert!((along - w / 4.0).abs() < 1e-3, "{along} {}", w / 4.0);
            let whole = screen.part([0.0, 0.0, 1.0, 1.0]);
            assert_eq!(whole.pose(), screen.pose());
        }
    }

    #[test]
    fn long_subtitles_wrap_and_short_ones_keep_to_the_bottom() {
        let Some(font) = host_font() else {
            return;
        };
        let mut canvas = Canvas::with_font(CAPTION_PIXELS.0, CAPTION_PIXELS.1, 1.0, Some(font));
        let lines = wrap(
            &canvas,
            CAPTION_SIZE,
            "I have been waiting for you for a very long time, longer than you would ever \
             believe\nand then some",
            1500.0,
        );
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[2], "and then some");
        let many = "one two three four five six seven eight nine ten ".repeat(12);
        let cut = caption_lines(&canvas, &many, 1500.0);
        assert_eq!(cut.len(), CAPTION_LINES, "{cut:?}");
        assert!(cut[CAPTION_LINES - 1].ends_with('…'), "{cut:?}");
        assert!(canvas.measure(CAPTION_SIZE, &cut[CAPTION_LINES - 1]) <= 1500.0);
        assert_eq!(caption_lines(&canvas, "and then some", 1500.0).len(), 1);
        draw_caption(&mut canvas, "Hello");
        let rows_with_ink = |c: &Canvas| {
            c.pixels
                .chunks(c.width * 4)
                .map(|row| row.chunks(4).any(|p| p[3] > 0))
                .collect::<Vec<_>>()
        };
        let inked = rows_with_ink(&canvas);
        assert!(
            !inked[..100].iter().any(|&r| r),
            "one line leaves the top clear"
        );
        assert!(inked[CAPTION_PIXELS.1 - 10], "and sits at the bottom");
        draw_caption(&mut canvas, "");
        assert!(canvas.pixels.iter().all(|&b| b == 0));
    }
}
