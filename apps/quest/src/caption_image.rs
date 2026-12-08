//! Picture subtitles (PGS, VobSub) as the Mac sends them, painted for their own layer over the
//! movie's picture (docs/ARCHITECTURE.md § Media, Subtitles). Free of Android, so its tests run
//! on the host.

use openloop_protocol::MediaImageCue;

use crate::ui::Canvas;

/// The layer's texels: wide enough for a two-line subtitle of a 1080-line canvas at its own
/// size, and the height of three.
pub const IMAGE_PIXELS: (usize, usize) = (2048, 512);
/// Of the picture's height and width: a subtitle authored in the black bars of a wider canvas is
/// moved this far inside the picture.
const MARGIN: f32 = 0.03;

/// Where on the movie's picture a painted cue's layer goes, as `[u, v, width, height]` of it (v
/// down). The layer may reach past the picture; what lies there is clear.
pub struct Painted {
    pub uv: [f32; 4],
}

/// Paints `cue` into `canvas` ([`IMAGE_PIXELS`]) for a movie whose picture is `aspect` wide to
/// high; `None` for a cue that shows nothing.
pub fn paint(canvas: &mut Canvas, cue: &MediaImageCue, aspect: f32) -> Option<Painted> {
    let rects: Vec<_> = cue
        .rects
        .iter()
        .filter(|r| r.width > 0 && r.height > 0)
        .collect();
    let (canvas_w, canvas_h) = (f32::from(cue.canvas_width), f32::from(cue.canvas_height));
    if rects.is_empty() || canvas_w < 1.0 || canvas_h < 1.0 {
        return None;
    }
    let left = rects.iter().map(|r| r.x).min()?;
    let top = rects.iter().map(|r| r.y).min()?;
    let right = rects.iter().map(|r| r.x + r.width).max()?;
    let bottom = rects.iter().map(|r| r.y + r.height).max()?;
    let (box_w, box_h) = (f32::from(right - left), f32::from(bottom - top));
    let scale = (canvas.width as f32 / box_w)
        .min(canvas.height as f32 / box_h)
        .min(1.0);
    // The layer's middle holds the box's middle; the layer's texels are the canvas's at `scale`.
    let offset_x = (canvas.width as f32 - box_w * scale) / 2.0;
    let offset_y = (canvas.height as f32 - box_h * scale) / 2.0;
    canvas.pixels.fill(0);
    for rect in rects {
        let (width, height) = (usize::from(rect.width), usize::from(rect.height));
        let mut row = 0;
        let mut x = 0;
        for pair in rect.runs.chunks_exact(2) {
            if row >= height {
                break;
            }
            let (count, index) = (usize::from(pair[0]), usize::from(pair[1]));
            let [r, g, b, a] = cue.palette.get(index).copied().unwrap_or([0; 4]);
            if a > 0 {
                let y = f32::from(rect.y - top) + row as f32;
                let x0 = f32::from(rect.x - left) + x as f32;
                fill(
                    canvas,
                    (offset_x + x0 * scale, offset_y + y * scale),
                    (count as f32 * scale, scale),
                    premultiplied([r, g, b, a]),
                );
            }
            x += count;
            if x >= width {
                x = 0;
                row += 1;
            }
        }
    }
    // Where the movie's picture lies on the canvas: a wider picture is letterboxed in it, a
    // narrower one pillarboxed.
    let picture_aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        canvas_w / canvas_h
    };
    let (band_x, band_w, band_y, band_h) = if picture_aspect >= canvas_w / canvas_h {
        let h = canvas_w / picture_aspect;
        (0.0, canvas_w, (canvas_h - h) / 2.0, h)
    } else {
        let w = canvas_h * picture_aspect;
        ((canvas_w - w) / 2.0, w, 0.0, canvas_h)
    };
    let inside = |start: f32, size: f32, band_start: f32, band: f32| {
        let at = (start - band_start) / band;
        let size = size / band;
        let low = MARGIN.min((1.0 - size) / 2.0);
        let high = (1.0 - MARGIN - size).max(low);
        at.clamp(low, high)
    };
    let box_u = inside(f32::from(left), box_w, band_x, band_w);
    let box_v = inside(f32::from(top), box_h, band_y, band_h);
    let layer_w = canvas.width as f32 / scale / band_w;
    let layer_h = canvas.height as f32 / scale / band_h;
    let (box_uw, box_vh) = (box_w / band_w, box_h / band_h);
    Some(Painted {
        uv: [
            box_u + box_uw / 2.0 - layer_w / 2.0,
            box_v + box_vh / 2.0 - layer_h / 2.0,
            layer_w,
            layer_h,
        ],
    })
}

fn premultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let times = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    [times(r), times(g), times(b), a]
}

/// Fills the canvas texels a scaled run covers, by their centres.
fn fill(canvas: &mut Canvas, (x, y): (f32, f32), (w, h): (f32, f32), colour: [u8; 4]) {
    let x0 = (x.round() as usize).min(canvas.width);
    let x1 = ((x + w).round() as usize).min(canvas.width);
    let y0 = (y.round() as usize).min(canvas.height);
    let y1 = ((y + h).round() as usize).clamp(y0 + 1, canvas.height.max(y0 + 1));
    for row in y0..y1.min(canvas.height) {
        let line = &mut canvas.pixels[row * canvas.width * 4..(row + 1) * canvas.width * 4];
        for px in line[x0 * 4..x1 * 4].chunks_exact_mut(4) {
            px.copy_from_slice(&colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openloop_protocol::CueRect;

    fn cue(x: u16, y: u16, width: u16, height: u16) -> MediaImageCue {
        let mut runs = Vec::new();
        for _ in 0..height {
            let mut left = width;
            while left > 0 {
                let n = left.min(255);
                runs.extend_from_slice(&[n as u8, 1]);
                left -= n;
            }
        }
        MediaImageCue {
            session: 1,
            segment: 1,
            start_us: 0,
            end_us: i64::MAX,
            canvas_width: 1920,
            canvas_height: 1080,
            palette: vec![[0, 0, 0, 0], [255, 255, 255, 255]],
            rects: vec![CueRect {
                x,
                y,
                width,
                height,
                runs,
            }],
        }
    }

    fn opaque(canvas: &Canvas) -> usize {
        canvas
            .pixels
            .chunks_exact(4)
            .filter(|p| p[3] == 255)
            .count()
    }

    #[test]
    fn a_box_is_painted_whole_and_placed_where_the_picture_has_it() {
        let (w, h) = IMAGE_PIXELS;
        let mut canvas = Canvas::new(w, h, 1.0);
        // A 2.39:1 picture letterboxed in the 16:9 canvas: its band is 803 lines from 138.
        let painted = paint(&mut canvas, &cue(860, 856, 200, 50), 2.39).unwrap();
        assert_eq!(opaque(&canvas), 200 * 50);
        let [u, v, lw, lh] = painted.uv;
        let middle = (u + lw / 2.0, v + lh / 2.0);
        assert!((middle.0 - 0.5).abs() < 1e-3, "{middle:?}");
        let band_h = 1920.0 / 2.39;
        let expected = (856.0 + 25.0 - (1080.0 - band_h) / 2.0) / band_h;
        assert!((middle.1 - expected).abs() < 1e-3, "{middle:?} {expected}");
        assert!((lw - 2048.0 / 1920.0).abs() < 1e-3);
    }

    #[test]
    fn a_subtitle_in_the_black_bars_moves_into_the_picture() {
        let mut canvas = Canvas::new(IMAGE_PIXELS.0, IMAGE_PIXELS.1, 1.0);
        let painted = paint(&mut canvas, &cue(860, 1000, 200, 50), 2.39).unwrap();
        let [_, v, _, lh] = painted.uv;
        let band_h = 1920.0 / 2.39;
        let bottom = v + lh / 2.0 + 25.0 / band_h;
        assert!((bottom - (1.0 - MARGIN)).abs() < 1e-3, "{bottom}");
    }

    #[test]
    fn a_box_too_large_is_scaled_to_fit_and_an_empty_cue_paints_nothing() {
        let mut canvas = Canvas::new(IMAGE_PIXELS.0, IMAGE_PIXELS.1, 1.0);
        let mut big = cue(0, 0, 1920, 1024);
        big.canvas_height = 1080;
        let painted = paint(&mut canvas, &big, 16.0 / 9.0).unwrap();
        assert_eq!(opaque(&canvas), 1920 / 2 * 512, "half size");
        assert!((painted.uv[3] - 1024.0 / 1080.0).abs() < 1e-3);
        let mut empty = cue(0, 0, 10, 10);
        empty.rects.clear();
        assert!(paint(&mut canvas, &empty, 1.0).is_none());
    }

    #[test]
    fn colours_are_premultiplied() {
        assert_eq!(premultiplied([255, 128, 0, 128]), [128, 64, 0, 128]);
    }
}
