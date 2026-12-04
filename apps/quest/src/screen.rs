//! The screen photos and movies are shown on, and a movie's subtitles along its bottom
//! (docs/ARCHITECTURE.md § Media): where it stands, how large it is, and how many texels it
//! takes. Free of Android, so its tests run on the host.

use glam::{Quat, Vec3};
use openloop_protocol::Pose;

use crate::ui::{Canvas, Rgba};

/// From the eyes to the screen.
pub const DISTANCE_M: f32 = 2.6;
/// The largest the screen is, wide and high.
pub const MAX_SIZE_M: (f32, f32) = (2.8, 1.6);
/// The screen's middle sits this far below the eyes.
const BELOW_EYES_M: f32 = 0.05;
/// Pictures are drawn at most this many texels on their longer side: across the screen at
/// [`DISTANCE_M`] the display has fewer pixels than that.
pub const MAX_TEXELS: u32 = 2560;

pub const CAPTION_PIXELS: (usize, usize) = (1600, 240);
const CAPTION_SIZE: f32 = 50.0;
const CAPTION_LINE: f32 = 62.0;
const CAPTION_LINES: usize = 3;
const CAPTION_PAD: f32 = 18.0;
/// Between the subtitles and the bottom of the picture.
const CAPTION_MARGIN_M: f32 = 0.04;
const CAPTION_INK: Rgba = [255, 255, 255, 255];
const CAPTION_BOX: Rgba = [0, 0, 0, 170];

/// Upright, facing the wearer, straight ahead of where `head` looks.
pub fn place(head: &Pose) -> Pose {
    let forward = Quat::from_array(head.orientation) * Vec3::NEG_Z;
    let flat = Vec3::new(forward.x, 0.0, forward.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let yaw = (-flat.x).atan2(-flat.z);
    let centre = Vec3::from_array(head.position) + flat * DISTANCE_M - Vec3::Y * BELOW_EYES_M;
    Pose {
        position: centre.to_array(),
        orientation: Quat::from_rotation_y(yaw).to_array(),
    }
}

/// The screen for a picture `aspect` wide to high: as large as [`MAX_SIZE_M`] holds.
pub fn size_m(aspect: f32) -> (f32, f32) {
    let (width, height) = MAX_SIZE_M;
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

/// The subtitles' layer for a screen `size` at `screen`: as wide as it, along its bottom.
pub fn caption(screen: &Pose, (width, height): (f32, f32)) -> (Pose, (f32, f32)) {
    let (pixels_w, pixels_h) = CAPTION_PIXELS;
    let caption_h = width * pixels_h as f32 / pixels_w as f32;
    let down = Quat::from_array(screen.orientation) * Vec3::NEG_Y;
    let drop = (height / 2.0 - caption_h / 2.0 - CAPTION_MARGIN_M).max(0.0);
    let centre = Vec3::from_array(screen.position) + down * drop;
    let pose = Pose {
        position: centre.to_array(),
        orientation: screen.orientation,
    };
    (pose, (width, caption_h))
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
    fn the_screen_stands_ahead_of_the_head_upright_and_facing_it() {
        let turned =
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(0.4);
        let head = Pose {
            position: [1.0, 1.6, 2.0],
            orientation: turned.to_array(),
        };
        let screen = place(&head);
        // Turned left a quarter: ahead is -X, whatever the pitch.
        assert!(close(
            screen.position,
            [1.0 - DISTANCE_M, 1.6 - BELOW_EYES_M, 2.0]
        ));
        let facing = Quat::from_array(screen.orientation);
        assert!(
            close((facing * Vec3::Z).to_array(), [1.0, 0.0, 0.0]),
            "towards the head"
        );
        assert!(
            close((facing * Vec3::Y).to_array(), [0.0, 1.0, 0.0]),
            "upright"
        );
    }

    #[test]
    fn the_screen_fits_the_picture_into_its_largest_size() {
        let (w, h) = size_m(16.0 / 9.0);
        assert!((w - 2.8).abs() < 1e-4 && (h - 1.575).abs() < 1e-4);
        let (w, h) = size_m(2.0 / 3.0);
        assert!((h - 1.6).abs() < 1e-4 && (w - 1.6 * 2.0 / 3.0).abs() < 1e-4);
        assert_eq!(size_m(f32::NAN), size_m(16.0 / 9.0));
    }

    #[test]
    fn large_pictures_are_drawn_into_fewer_texels() {
        assert_eq!(texels(1920, 1080), (1920, 1080));
        assert_eq!(texels(3840, 2160), (2560, 1440));
        assert_eq!(texels(2000, 4000), (1280, 2560));
        assert_eq!(texels(0, 0), (1, 1));
    }

    #[test]
    fn subtitles_run_along_the_bottom_of_the_screen() {
        let screen = Pose {
            position: [0.0, 1.5, -2.6],
            orientation: Quat::IDENTITY.to_array(),
        };
        let (pose, (w, h)) = caption(&screen, (2.8, 1.575));
        assert!((w - 2.8).abs() < 1e-4 && (h - 0.42).abs() < 1e-4);
        let bottom = pose.position[1] - h / 2.0;
        assert!((bottom - (1.5 - 1.575 / 2.0 + CAPTION_MARGIN_M)).abs() < 1e-4);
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
