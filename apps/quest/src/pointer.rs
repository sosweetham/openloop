//! The menu's pointer: a beam from the pointing controller to where it meets the panel, and a
//! cursor ring there. The beam is a quad layer composited over the menu, turned about its length
//! to face the viewer; the ring is drawn by the menu panel's shader. See docs/ARCHITECTURE.md
//! § Quest client.

use glam::{Mat3, Quat, Vec3};
use openloop_protocol::Pose;

/// How far the beam reaches when it misses the panel.
pub const REACH_M: f32 = 1.5;
pub const BEAM_WIDTH_M: f32 = 0.01;
/// The beam's picture: narrow, since it covers only a few display pixels across.
pub const BEAM_TEXELS: (usize, usize) = (16, 256);
pub const CURSOR_RADIUS_M: f32 = 0.016;
/// The ring's size while the trigger is held, as a share of its resting size.
pub const PRESSED_SCALE: f32 = 0.7;
/// The ring's inner edge and the dot's radius, as shares of the ring's outer radius.
pub const RING_INNER: f32 = 0.66;
pub const DOT: f32 = 0.24;
/// A dark rim around the ring and the dot that keeps them visible on light parts of the panel.
pub const SHADOW_PX: f32 = 3.0;
pub const SHADOW_ALPHA: f32 = 0.5;
/// sRGB.
pub const CURSOR_INK: [u8; 3] = [244, 241, 255];
const BEAM_CORE: [u8; 3] = [244, 241, 255];
const BEAM_GLOW: [u8; 3] = [110, 156, 255];

/// The beam's quad layer: its pose's +Y runs from the controller to the far end, and +Z faces
/// the viewer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub pose: Pose,
    pub length: f32,
}

impl Beam {
    /// `None` when `from` and `to` are too close to give the beam a direction.
    pub fn between(from: Vec3, to: Vec3, viewer: Vec3) -> Option<Self> {
        let axis = to - from;
        let length = axis.length();
        if length < 1e-3 {
            return None;
        }
        let y = axis / length;
        let centre = (from + to) / 2.0;
        let toward = viewer - centre;
        let z = (toward - y * toward.dot(y))
            .try_normalize()
            .unwrap_or_else(|| y.any_orthonormal_vector());
        let orientation = Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z));
        Some(Self {
            pose: Pose {
                position: centre.to_array(),
                orientation: orientation.normalize().to_array(),
            },
            length,
        })
    }
}

/// Where the panel's shader draws the cursor, in the canvas's pixels with rows top-down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
}

/// How much of a pixel `distance` pixels from the cursor's centre the ring and dot cover, and
/// how much the shadow beneath them does. The panel's shader computes the same on the headset.
#[cfg(test)]
pub fn cursor_cover(distance: f32, radius: f32) -> (f32, f32) {
    let edge = (RING_INNER * radius - distance)
        .max(distance - radius)
        .min(distance - DOT * radius);
    let ink = (0.5 - edge).clamp(0.0, 1.0);
    let shadow = SHADOW_ALPHA * (1.0 - edge / SHADOW_PX).clamp(0.0, 1.0);
    (ink, shadow)
}

pub fn to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Paints the beam into `pixels`, RGBA rows top-down (the far end first), premultiplied in
/// linear light and stored sRGB-encoded, as the layer's sRGB swapchain decodes it. It comes up
/// softly at the hand, narrows and fades towards the far end, and has a bright core in a glow.
pub fn paint_beam(pixels: &mut [u8], (width, height): (usize, usize)) {
    let core = BEAM_CORE.map(to_linear);
    let glow = BEAM_GLOW.map(to_linear);
    for (row, line) in pixels.chunks_exact_mut(width * 4).take(height).enumerate() {
        let along = 1.0 - (row as f32 + 0.5) / height as f32;
        let fade = smoothstep(0.0, 0.08, along) * (0.95 + (0.3 - 0.95) * along);
        let half = 0.5 * (1.0 + (0.5 - 1.0) * along);
        for (column, texel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let s = ((column as f32 + 0.5) / width as f32 - 0.5) / half;
            let alpha = fade * (-4.0 * s * s).exp();
            let white = (-40.0 * s * s).exp();
            for n in 0..3 {
                texel[n] = to_srgb((glow[n] + (core[n] - glow[n]) * white) * alpha);
            }
            texel[3] = (alpha * 255.0).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWER: Vec3 = Vec3::new(0.0, 1.6, 0.0);

    fn axes(beam: &Beam) -> (Vec3, Vec3, Vec3) {
        let q = Quat::from_array(beam.pose.orientation);
        (q * Vec3::X, q * Vec3::Y, q * Vec3::Z)
    }

    #[test]
    fn a_beam_runs_from_the_hand_to_the_end() {
        let (from, to) = (Vec3::new(0.2, 1.2, -0.3), Vec3::new(0.0, 1.5, -1.2));
        let beam = Beam::between(from, to, VIEWER).unwrap();
        assert!((beam.length - from.distance(to)).abs() < 1e-5);
        let centre = Vec3::from_array(beam.pose.position);
        assert!(centre.distance((from + to) / 2.0) < 1e-5);
        let (_, y, _) = axes(&beam);
        assert!(y.distance((to - from).normalize()) < 1e-4);
        assert!((centre + y * beam.length / 2.0).distance(to) < 1e-4);
    }

    #[test]
    fn a_beam_turns_its_face_to_the_viewer() {
        let (from, to) = (Vec3::new(0.3, 1.2, -0.3), Vec3::new(0.3, 1.2, -1.3));
        let beam = Beam::between(from, to, VIEWER).unwrap();
        let (x, y, z) = axes(&beam);
        assert!(x.dot(y).abs() < 1e-5 && y.dot(z).abs() < 1e-5 && x.cross(y).distance(z) < 1e-4);
        let toward = (VIEWER - Vec3::from_array(beam.pose.position)).normalize();
        assert!(x.dot(toward).abs() < 1e-4, "not turned sideways");
        assert!(z.dot(toward) > 0.0, "faces the viewer rather than away");
    }

    #[test]
    fn a_beam_pointing_at_the_viewer_still_has_a_face() {
        let beam = Beam::between(Vec3::new(0.0, 1.6, -1.0), VIEWER, VIEWER).unwrap();
        let (x, y, z) = axes(&beam);
        assert!(x.is_normalized() && y.is_normalized() && z.is_normalized());
        assert!(y.dot(z).abs() < 1e-5);
    }

    #[test]
    fn no_beam_without_length() {
        assert_eq!(Beam::between(VIEWER, VIEWER, Vec3::ZERO), None);
    }

    #[test]
    fn the_cursor_is_a_ring_around_a_dot() {
        let r = 24.0;
        let ink = |d| cursor_cover(d, r).0;
        assert_eq!(ink(0.0), 1.0, "dot");
        assert_eq!(
            ink((DOT + RING_INNER) / 2.0 * r),
            0.0,
            "between dot and ring"
        );
        assert_eq!(ink((RING_INNER + 1.0) / 2.0 * r), 1.0, "ring");
        assert_eq!(ink(r + 2.0), 0.0, "outside");
        let (_, shadow) = cursor_cover(r + 1.5, r);
        assert!(
            shadow > 0.0 && shadow < SHADOW_ALPHA,
            "a soft rim outside the ring"
        );
        assert_eq!(cursor_cover(r + SHADOW_PX + 1.0, r), (0.0, 0.0));
    }

    #[test]
    fn the_beam_fades_in_at_the_hand_and_out_along_its_length() {
        let (w, h) = BEAM_TEXELS;
        let mut pixels = vec![0; w * h * 4];
        paint_beam(&mut pixels, BEAM_TEXELS);
        let alpha = |row: usize, column: usize| pixels[(row * w + column) * 4 + 3];
        let middle = w / 2;
        assert!(alpha(h - 1, middle) < 40, "comes up softly at the hand");
        let near = alpha(h * 85 / 100, middle);
        let far = alpha(0, middle);
        assert!(
            near > 200 && far < near,
            "fades towards the end: {near} {far}"
        );
        assert!(alpha(h / 2, 0) < alpha(h / 2, middle) / 4, "soft edges");
        for texel in pixels.as_chunks::<4>().0 {
            assert!(
                texel[..3]
                    .iter()
                    .all(|&c| to_linear(c) <= f32::from(texel[3]) / 255.0 + 0.01),
                "premultiplied: {texel:?}"
            );
        }
    }
}
