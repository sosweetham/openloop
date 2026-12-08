//! A small software canvas for the headset menu: premultiplied-alpha sRGB RGBA, anti-aliased
//! rounded rectangles, text and scaled images. Drawing calls take layout units, which `scale`
//! maps to pixels.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use fontdue::{Font, FontSettings, Metrics};

/// sRGB colour with straight alpha.
pub type Rgba = [u8; 4];

/// A rectangle in layout units: `(x, y, width, height)`.
pub type Rect = (f32, f32, f32, f32);

/// All of an image, as [`Canvas::picture`] crops it.
pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// Straight-alpha RGBA8, rows top first.
#[derive(Clone, Copy)]
pub struct Image<'a> {
    pub rgba: &'a [u8],
    pub width: usize,
    pub height: usize,
}

const SYSTEM_FONT: &str = "/system/fonts/Roboto-Regular.ttf";
const ELLIPSIS: &str = "…";
/// Glyphs kept rasterised; past this many the cache starts again.
const MOST_GLYPHS: usize = 2048;

pub struct Canvas {
    pub width: usize,
    pub height: usize,
    /// Rows top to bottom, premultiplied.
    pub pixels: Vec<u8>,
    scale: f32,
    font: Option<Font>,
    /// Each glyph drawn, by character and pixel size: rasterising one is most of a redraw.
    glyphs: HashMap<(char, u32), (Metrics, Vec<u8>)>,
}

/// Loads a TrueType font; `None`, logged, when it cannot.
pub fn load_font(path: &str) -> Option<Font> {
    std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|data| Font::from_bytes(data, FontSettings::default()).map_err(str::to_owned))
        .map_err(|e| log::warn!("menu font {path}: {e}; text is not drawn"))
        .ok()
}

/// A rectangle in pixels: `(x, y, width, height)`.
type PixelRect = (f32, f32, f32, f32);

/// How much of the pixel centred at `(px, py)` the rounded rectangle covers.
fn rounded_coverage(px: f32, py: f32, (x, y, w, h): PixelRect, radius: f32) -> f32 {
    let radius = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let qx = (px - (x + w / 2.0)).abs() - (w / 2.0 - radius);
    let qy = (py - (y + h / 2.0)).abs() - (h / 2.0 - radius);
    let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

impl Canvas {
    pub fn new(width: usize, height: usize, scale: f32) -> Self {
        Self::with_font(width, height, scale, load_font(SYSTEM_FONT))
    }

    pub fn with_font(width: usize, height: usize, scale: f32, font: Option<Font>) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height * 4],
            scale,
            font,
            glyphs: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.pixels.fill(0);
    }

    fn blend(&mut self, x: usize, y: usize, color: Rgba, coverage: f32) {
        let alpha = f32::from(color[3]) / 255.0 * coverage;
        let i = (y * self.width + x) * 4;
        for (dst, &src) in self.pixels[i..i + 3].iter_mut().zip(&color[..3]) {
            *dst = (f32::from(src) * alpha + f32::from(*dst) * (1.0 - alpha)).round() as u8;
        }
        let dst = f32::from(self.pixels[i + 3]);
        self.pixels[i + 3] = (255.0 * alpha + dst * (1.0 - alpha)).round() as u8;
    }

    /// `src` is premultiplied, 0..=255 per channel.
    fn blend_premultiplied(&mut self, x: usize, y: usize, src: [f32; 4]) {
        let keep = 1.0 - src[3] / 255.0;
        let i = (y * self.width + x) * 4;
        for (dst, s) in self.pixels[i..i + 4].iter_mut().zip(src) {
            *dst = (s + f32::from(*dst) * keep).round().clamp(0.0, 255.0) as u8;
        }
    }

    /// The pixel rows and columns `rect` touches, clipped to the canvas.
    fn span(&self, (x, y, w, h): PixelRect) -> (Range<usize>, Range<usize>) {
        let rows = (y.max(0.0) as usize)..((y + h).ceil().max(0.0) as usize).min(self.height);
        let cols = (x.max(0.0) as usize)..((x + w).ceil().max(0.0) as usize).min(self.width);
        (rows, cols)
    }

    fn to_pixels(&self, x: f32, y: f32, w: f32, h: f32) -> PixelRect {
        let k = self.scale;
        (x * k, y * k, w * k, h * k)
    }

    /// Coverage comes from the signed distance to the rounded rectangle, so edges are smooth.
    /// Only the pixels near its edge are measured: the rest are covered whole.
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        let rect = self.to_pixels(x, y, w, h);
        let (rx, ry, rw, rh) = rect;
        let radius = (radius * self.scale).min(rw / 2.0).min(rh / 2.0).max(0.0);
        let (rows, cols) = self.span(rect);
        let corner = radius.max(0.5);
        for py in rows {
            let cy = py as f32 + 0.5;
            // Pixel centres at least half a pixel inside, and clear of the corners, are covered
            // whole: their signed distance is at most -0.5.
            let inset = if cy >= ry + corner && cy <= ry + rh - corner {
                0.5
            } else if cy >= ry + 0.5 && cy <= ry + rh - 0.5 {
                corner
            } else {
                f32::INFINITY
            };
            let whole = if inset.is_finite() {
                let first = (rx + inset - 0.5).ceil().max(cols.start as f32) as usize;
                let last = (rx + rw - inset - 0.5).floor();
                let end = if last < 0.0 {
                    0
                } else {
                    (last as usize + 1).min(cols.end)
                };
                first..end.max(first)
            } else {
                cols.start..cols.start
            };
            for px in cols.clone() {
                if whole.contains(&px) {
                    continue;
                }
                let coverage = rounded_coverage(px as f32 + 0.5, cy, rect, radius);
                if coverage > 0.0 {
                    self.blend(px, py, color, coverage);
                }
            }
            self.fill_row(py, whole, color);
        }
    }

    /// Covers `cols` of row `y` whole with `color`, as [`Self::blend`] does at full coverage.
    fn fill_row(&mut self, y: usize, cols: Range<usize>, color: Rgba) {
        if cols.is_empty() {
            return;
        }
        let row =
            &mut self.pixels[(y * self.width + cols.start) * 4..(y * self.width + cols.end) * 4];
        if color[3] == 255 {
            for pixel in row.chunks_exact_mut(4) {
                pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
            }
            return;
        }
        let alpha = f32::from(color[3]) / 255.0;
        for pixel in row.chunks_exact_mut(4) {
            for (dst, &src) in pixel[..3].iter_mut().zip(&color[..3]) {
                *dst = (f32::from(src) * alpha + f32::from(*dst) * (1.0 - alpha)).round() as u8;
            }
            pixel[3] = (255.0 * alpha + f32::from(pixel[3]) * (1.0 - alpha)).round() as u8;
        }
    }

    /// Draws `size` × `size` straight-alpha RGBA8, rows top first, scaled into the rectangle
    /// over what is there, its corners rounded by `radius`.
    #[allow(clippy::too_many_arguments)]
    pub fn image(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, rgba: &[u8], size: usize) {
        let image = Image {
            rgba,
            width: size,
            height: size,
        };
        self.picture((x, y, w, h), radius, &image, WHOLE);
    }

    /// Draws the part `crop` (`[u, v, width, height]`, 0..1 of the image) of `image` scaled into
    /// `rect`, over what is there, its corners rounded by `radius`. Sampling is bilinear and in
    /// premultiplied alpha, so transparent texels do not bleed their colour; pictures arrive near
    /// the size they are drawn, so it is not mipmapped.
    pub fn picture(&mut self, rect: Rect, radius: f32, image: &Image<'_>, crop: [f32; 4]) {
        let Image {
            rgba,
            width,
            height,
        } = *image;
        let (x, y, w, h) = rect;
        let bytes = width.checked_mul(height).and_then(|n| n.checked_mul(4));
        if width == 0 || height == 0 || bytes.is_none_or(|n| rgba.len() < n) || w <= 0.0 || h <= 0.0
        {
            return;
        }
        let rect = self.to_pixels(x, y, w, h);
        let radius = radius * self.scale;
        let (rows, cols) = self.span(rect);
        let texel = |tx: usize, ty: usize| {
            let i = (ty * width + tx) * 4;
            let a = f32::from(rgba[i + 3]) / 255.0;
            [
                f32::from(rgba[i]) * a,
                f32::from(rgba[i + 1]) * a,
                f32::from(rgba[i + 2]) * a,
                f32::from(rgba[i + 3]),
            ]
        };
        let [cu, cv, cw, ch] = crop;
        // Samples stay inside the crop, so what is cut away does not bleed in at its edges.
        let bounds = |from: f32, span: f32, texels: usize| {
            let last = (texels - 1) as f32;
            let low = (from * texels as f32).clamp(0.0, last);
            (low, ((from + span) * texels as f32 - 1.0).clamp(low, last))
        };
        let ((low_x, high_x), (low_y, high_y)) = (bounds(cu, cw, width), bounds(cv, ch, height));
        for py in rows {
            for px in cols.clone() {
                let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                let coverage = rounded_coverage(cx, cy, rect, radius);
                if coverage <= 0.0 {
                    continue;
                }
                let su = cu + (cx - rect.0) / rect.2 * cw;
                let sv = cv + (cy - rect.1) / rect.3 * ch;
                let u = (su * width as f32 - 0.5).clamp(low_x, high_x);
                let v = (sv * height as f32 - 0.5).clamp(low_y, high_y);
                let (x0, y0) = (u.floor() as usize, v.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
                let (fx, fy) = (u - x0 as f32, v - y0 as f32);
                let (a, b, c, d) = (texel(x0, y0), texel(x1, y0), texel(x0, y1), texel(x1, y1));
                let mut src = [0.0; 4];
                for (n, s) in src.iter_mut().enumerate() {
                    let top = a[n] + (b[n] - a[n]) * fx;
                    let bottom = c[n] + (d[n] - c[n]) * fx;
                    *s = (top + (bottom - top) * fy) * coverage;
                }
                self.blend_premultiplied(px, py, src);
            }
        }
    }

    /// Fills the convex polygon through `points`, in layout units, either way round. Coverage
    /// comes from the distance to its nearest edge, so edges are smooth.
    pub fn polygon(&mut self, points: &[(f32, f32)], color: Rgba) {
        if points.len() < 3 {
            return;
        }
        let k = self.scale;
        let mut area = 0.0;
        for (i, &(x0, y0)) in points.iter().enumerate() {
            let (x1, y1) = points[(i + 1) % points.len()];
            area += x0 * y1 - x1 * y0;
        }
        let turn = if area < 0.0 { -1.0 } else { 1.0 };
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in points {
            left = left.min(x * k);
            right = right.max(x * k);
            top = top.min(y * k);
            bottom = bottom.max(y * k);
        }
        let (rows, cols) = self.span((
            left - 1.0,
            top - 1.0,
            right - left + 2.0,
            bottom - top + 2.0,
        ));
        for py in rows {
            for px in cols.clone() {
                let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
                let mut inside = f32::MAX;
                for (i, &(x0, y0)) in points.iter().enumerate() {
                    let (x1, y1) = points[(i + 1) % points.len()];
                    let (ex, ey) = ((x1 - x0) * k, (y1 - y0) * k);
                    let length = ex.hypot(ey);
                    if length <= 0.0 {
                        continue;
                    }
                    let side = (ex * (cy - y0 * k) - ey * (cx - x0 * k)) / length * turn;
                    inside = inside.min(side);
                }
                let coverage = (inside + 0.5).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    self.blend(px, py, color, coverage);
                }
            }
        }
    }

    /// A straight stroke `width` wide from `a` to `b`, in layout units.
    pub fn segment(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: Rgba) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        if length <= 0.0 {
            return;
        }
        let (nx, ny) = (-dy / length * width / 2.0, dx / length * width / 2.0);
        self.polygon(
            &[
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ],
            color,
        );
    }

    /// The advance of `text` at `size`, in layout units.
    pub fn measure(&self, size: f32, text: &str) -> f32 {
        let Some(font) = &self.font else {
            return 0.0;
        };
        let px = size * self.scale;
        let width: f32 = text
            .chars()
            .map(|c| font.metrics(c, px).advance_width)
            .sum();
        width / self.scale
    }

    /// `text`, cut short with an ellipsis where it would be wider than `max`.
    pub fn fit<'a>(&self, size: f32, text: &'a str, max: f32) -> Cow<'a, str> {
        if self.measure(size, text) <= max {
            return Cow::Borrowed(text);
        }
        let room = max - self.measure(size, ELLIPSIS);
        let mut used = 0.0;
        let mut end = 0;
        for (i, c) in text.char_indices() {
            used += self.measure(size, &text[i..i + c.len_utf8()]);
            if used > room {
                break;
            }
            end = i + c.len_utf8();
        }
        Cow::Owned(format!("{}{ELLIPSIS}", text[..end].trim_end()))
    }

    pub fn text(&mut self, x: f32, baseline: f32, size: f32, text: &str, color: Rgba) {
        let k = self.scale;
        let (x, baseline, size) = (x * k, baseline * k, size * k);
        let Some(font) = self.font.take() else {
            return;
        };
        let mut glyphs = std::mem::take(&mut self.glyphs);
        if glyphs.len() > MOST_GLYPHS {
            glyphs.clear();
        }
        let mut pen = x;
        for ch in text.chars() {
            let (metrics, bitmap) = glyphs
                .entry((ch, size.to_bits()))
                .or_insert_with(|| font.rasterize(ch, size));
            let metrics = *metrics;
            let left = (pen + metrics.xmin as f32).round() as i64;
            let top = (baseline - metrics.height as f32 - metrics.ymin as f32).round() as i64;
            for row in 0..metrics.height {
                for col in 0..metrics.width {
                    let (px, py) = (left + col as i64, top + row as i64);
                    let coverage = f32::from(bitmap[row * metrics.width + col]) / 255.0;
                    if coverage > 0.0
                        && (0..self.width as i64).contains(&px)
                        && (0..self.height as i64).contains(&py)
                    {
                        self.blend(px as usize, py as usize, color, coverage);
                    }
                }
            }
            pen += metrics.advance_width;
        }
        self.glyphs = glyphs;
        self.font = Some(font);
    }

    /// `text` fitted into `max` and drawn from `x`.
    pub fn text_fit(
        &mut self,
        x: f32,
        baseline: f32,
        size: f32,
        max: f32,
        text: &str,
        color: Rgba,
    ) {
        let fitted = self.fit(size, text, max);
        self.text(x, baseline, size, &fitted, color);
    }

    /// `text` fitted into `max` and centred on `centre`.
    pub fn text_centred(
        &mut self,
        centre: f32,
        baseline: f32,
        size: f32,
        max: f32,
        text: &str,
        color: Rgba,
    ) {
        let fitted = self.fit(size, text, max);
        let width = self.measure(size, &fitted);
        self.text(centre - width / 2.0, baseline, size, &fitted, color);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Arial on a Mac, or Liberation Sans, cut to its metrics, on Linux: close to Roboto's, for
    /// laying text out on the host.
    const HOST_FONTS: [&str; 2] = [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    ];

    pub fn host_font() -> Option<Font> {
        HOST_FONTS
            .iter()
            .find(|path| std::path::Path::new(path).exists())
            .and_then(|path| load_font(path))
    }

    fn pixel(c: &Canvas, x: usize, y: usize) -> [u8; 4] {
        let i = (y * c.width + x) * 4;
        c.pixels[i..i + 4].try_into().unwrap()
    }

    fn solid(size: usize, color: Rgba) -> Vec<u8> {
        color.repeat(size * size)
    }

    #[test]
    fn a_rounded_rectangle_covers_its_inside_whole_and_measures_its_edge() {
        for (rect, radius, color) in [
            ((0.0, 0.0, 64.0, 40.0), 12.0, [10, 20, 30, 255]),
            ((3.3, 2.7, 30.4, 17.9), 6.5, [200, 100, 50, 128]),
            ((10.5, 5.5, 20.0, 9.0), 0.0, [255, 255, 255, 255]),
            ((1.2, 1.7, 9.0, 3.2), 0.3, [9, 9, 9, 77]),
            ((-5.0, -4.0, 80.0, 60.0), 30.0, [1, 2, 3, 200]),
        ] {
            let mut fast = Canvas::with_font(48, 32, 1.0, None);
            fast.pixels.fill(90);
            let mut slow = Canvas::with_font(48, 32, 1.0, None);
            slow.pixels.fill(90);
            fast.rounded_rect(rect.0, rect.1, rect.2, rect.3, radius, color);
            let (rows, cols) = slow.span(rect);
            for py in rows {
                for px in cols.clone() {
                    let coverage = rounded_coverage(px as f32 + 0.5, py as f32 + 0.5, rect, radius);
                    if coverage > 0.0 {
                        slow.blend(px, py, color, coverage);
                    }
                }
            }
            assert!(fast.pixels == slow.pixels, "{rect:?} r {radius}");
        }
    }

    #[test]
    fn an_opaque_image_fills_its_rectangle_and_nothing_else() {
        let mut c = Canvas::with_font(20, 20, 1.0, None);
        c.image(5.0, 5.0, 10.0, 10.0, 0.0, &solid(4, [200, 100, 50, 255]), 4);
        assert_eq!(pixel(&c, 10, 10), [200, 100, 50, 255]);
        assert_eq!(pixel(&c, 5, 5), [200, 100, 50, 255]);
        assert_eq!(pixel(&c, 14, 14), [200, 100, 50, 255]);
        assert_eq!(pixel(&c, 4, 10), [0; 4]);
        assert_eq!(pixel(&c, 15, 10), [0; 4]);
    }

    #[test]
    fn an_image_is_scaled_to_its_rectangle() {
        // Left column red, right column blue, drawn four times as large.
        let row = [255, 0, 0, 255, 0, 0, 255, 255];
        let rgba = [row, row].concat();
        let mut c = Canvas::with_font(8, 8, 1.0, None);
        c.image(0.0, 0.0, 8.0, 8.0, 0.0, &rgba, 2);
        assert_eq!(pixel(&c, 0, 4), [255, 0, 0, 255]);
        assert_eq!(pixel(&c, 7, 4), [0, 0, 255, 255]);
        let middle = pixel(&c, 4, 4);
        assert!(
            middle[0] > 0 && middle[2] > 0,
            "filtered between: {middle:?}"
        );
    }

    #[test]
    fn straight_alpha_is_blended_over_the_canvas() {
        let mut c = Canvas::with_font(4, 4, 1.0, None);
        c.rounded_rect(0.0, 0.0, 4.0, 4.0, 0.0, [0, 0, 200, 255]);
        c.image(0.0, 0.0, 4.0, 4.0, 0.0, &solid(1, [255, 255, 255, 128]), 1);
        let p = pixel(&c, 1, 1);
        assert!((127..=129).contains(&p[0]), "{p:?}");
        assert!((226..=228).contains(&p[2]), "{p:?}");
        assert_eq!(p[3], 255);
    }

    #[test]
    fn transparent_texels_do_not_bleed_their_colour() {
        // White opaque beside red fully transparent.
        let row = [255, 255, 255, 255, 255, 0, 0, 0];
        let rgba = [row, row].concat();
        let mut c = Canvas::with_font(16, 1, 1.0, None);
        c.image(0.0, 0.0, 16.0, 1.0, 0.0, &rgba, 2);
        for x in 0..16 {
            let [r, g, b, _] = pixel(&c, x, 0);
            assert!(r == g && g == b, "no red at {x}: {r} {g} {b}");
        }
    }

    #[test]
    fn an_image_is_clipped_to_the_canvas() {
        let mut c = Canvas::with_font(10, 10, 1.0, None);
        c.image(-5.0, 6.0, 20.0, 20.0, 0.0, &solid(2, [9, 9, 9, 255]), 2);
        assert_eq!(pixel(&c, 0, 9), [9, 9, 9, 255]);
        assert_eq!(pixel(&c, 9, 6), [9, 9, 9, 255]);
        assert_eq!(pixel(&c, 0, 5), [0; 4]);
    }

    #[test]
    fn rounded_corners_leave_the_corner_empty() {
        let mut c = Canvas::with_font(40, 40, 1.0, None);
        c.image(0.0, 0.0, 40.0, 40.0, 12.0, &solid(4, [255; 4]), 4);
        assert_eq!(pixel(&c, 0, 0), [0; 4]);
        assert_eq!(pixel(&c, 20, 0), [255; 4]);
        assert_eq!(pixel(&c, 20, 20), [255; 4]);
    }

    #[test]
    fn scale_maps_layout_units_to_pixels() {
        let mut c = Canvas::with_font(20, 20, 2.0, None);
        c.image(5.0, 5.0, 2.0, 2.0, 0.0, &solid(1, [1, 2, 3, 255]), 1);
        assert_eq!(pixel(&c, 10, 10), [1, 2, 3, 255]);
        assert_eq!(pixel(&c, 13, 13), [1, 2, 3, 255]);
        assert_eq!(pixel(&c, 14, 14), [0; 4]);
    }

    #[test]
    fn a_short_or_empty_image_draws_nothing() {
        let mut c = Canvas::with_font(4, 4, 1.0, None);
        c.image(0.0, 0.0, 4.0, 4.0, 0.0, &[255; 8], 2);
        c.image(0.0, 0.0, 4.0, 4.0, 0.0, &[], 0);
        assert!(c.pixels.iter().all(|&p| p == 0));
    }

    #[test]
    fn a_crop_draws_only_its_part_of_the_picture() {
        // Left half red, right half blue; the crop takes the right half.
        let row = [
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 255, 255],
            [0, 0, 255, 255],
        ]
        .concat();
        let rgba = [row.clone(), row].concat();
        let image = Image {
            rgba: &rgba,
            width: 4,
            height: 2,
        };
        let mut c = Canvas::with_font(8, 4, 1.0, None);
        c.picture((0.0, 0.0, 8.0, 4.0), 0.0, &image, [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(pixel(&c, 0, 1), [0, 0, 255, 255]);
        assert_eq!(pixel(&c, 7, 2), [0, 0, 255, 255]);
    }

    #[test]
    fn a_picture_too_large_to_count_draws_nothing() {
        let rgba = [255u8; 16];
        let image = Image {
            rgba: &rgba,
            width: usize::MAX / 2,
            height: 4,
        };
        let mut c = Canvas::with_font(4, 4, 1.0, None);
        c.picture((0.0, 0.0, 4.0, 4.0), 0.0, &image, [0.0, 0.0, 1.0, 1.0]);
        assert!(c.pixels.iter().all(|&p| p == 0));
    }

    #[test]
    fn a_polygon_fills_inside_its_edges_either_way_round() {
        for triangle in [
            [(0.0, 0.0), (20.0, 0.0), (0.0, 20.0)],
            [(0.0, 0.0), (0.0, 20.0), (20.0, 0.0)],
        ] {
            let mut c = Canvas::with_font(20, 20, 1.0, None);
            c.polygon(&triangle, [10, 20, 30, 255]);
            assert_eq!(pixel(&c, 3, 3), [10, 20, 30, 255]);
            assert_eq!(pixel(&c, 17, 17), [0; 4]);
            let edge = pixel(&c, 10, 9)[3];
            assert!(edge > 0 && edge < 255, "smooth along the slope: {edge}");
        }
    }

    #[test]
    fn a_segment_is_a_stroke_of_its_width() {
        let mut c = Canvas::with_font(20, 20, 1.0, None);
        c.segment((2.0, 10.0), (18.0, 10.0), 4.0, [255; 4]);
        assert_eq!(pixel(&c, 10, 9), [255; 4]);
        assert_eq!(pixel(&c, 10, 10), [255; 4]);
        assert_eq!(pixel(&c, 10, 5), [0; 4]);
        assert_eq!(pixel(&c, 0, 10), [0; 4]);
    }

    #[test]
    fn long_text_is_cut_with_an_ellipsis_to_fit() {
        // Hosts without the Mac's fonts have nothing to measure with.
        let Some(font) = host_font() else {
            return;
        };
        let c = Canvas::with_font(10, 10, 1.5, Some(font));
        assert_eq!(c.fit(24.0, "Kenbu", 500.0), "Kenbu");
        let long = "A Remarkably Long Application Name";
        let cut = c.fit(24.0, long, 150.0);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(cut.len() < long.len());
        assert!(c.measure(24.0, &cut) <= 150.0);
        assert!(c.measure(24.0, "WWW") > c.measure(24.0, "iii"));
    }
}
