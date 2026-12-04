//! Pictures from the Mac's media service (docs/ARCHITECTURE.md § Media): thumbnails, photos and
//! album art arrive as JPEGs, which a thread of their own decodes, so neither the network thread
//! nor the render thread waits on one. The colours a visualizer takes from album art are picked
//! here too.

use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;

use openloop_protocol::MediaPicture;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// The Mac sends at most what the headset asks for, and the headset asks for at most this.
pub const MAX_SIDE: usize = 2048;

/// Opaque RGBA8, rows top first.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height.max(1) as f32
    }
}

/// A picture the Mac answered with, decoded.
#[derive(Debug, PartialEq)]
pub struct Answer {
    pub request: u32,
    /// `None` when the Mac had none or it would not decode.
    pub picture: Option<Arc<Picture>>,
    /// Why there is no picture, for the wearer; empty when there is one, or the entry has none.
    pub note: String,
}

/// Decodes `jpeg`, shrinking it to at most `max_side` pixels a side if it is larger.
pub fn decode(jpeg: &[u8], max_side: usize) -> Result<Picture, String> {
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(MAX_SIDE * 2)
        .set_max_height(MAX_SIDE * 2);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let rgba = decoder.decode().map_err(|e| format!("{e:?}"))?;
    let info = decoder.info().ok_or("no JPEG header")?;
    let (width, height) = (usize::from(info.width), usize::from(info.height));
    if width == 0 || height == 0 || rgba.len() != width * height * 4 {
        return Err(format!("{width}x{height} gave {} bytes", rgba.len()));
    }
    Ok(shrink(
        Picture {
            width,
            height,
            rgba,
        },
        max_side.max(1),
    ))
}

/// Box-filters `picture` down by a whole factor until it fits `max_side`.
fn shrink(picture: Picture, max_side: usize) -> Picture {
    let longer = picture.width.max(picture.height);
    if longer <= max_side {
        return picture;
    }
    let factor = longer.div_ceil(max_side);
    let (width, height) = (
        (picture.width / factor).max(1),
        (picture.height / factor).max(1),
    );
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0u32; 4];
            for sy in y * factor..(y + 1) * factor {
                let row = &picture.rgba[(sy * picture.width + x * factor) * 4..];
                for texel in row[..factor * 4].as_chunks::<4>().0 {
                    for (s, &t) in sum.iter_mut().zip(texel) {
                        *s += u32::from(t);
                    }
                }
            }
            let n = (factor * factor) as u32;
            rgba.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    Picture {
        width,
        height,
        rgba,
    }
}

/// Starts the decoding thread; each answer goes to `deliver`, in the order the Mac sent them.
/// The thread ends when the returned sender is dropped.
pub fn start(deliver: impl Fn(Answer) -> bool + Send + 'static) -> Sender<MediaPicture> {
    let (tx, rx) = mpsc::channel::<MediaPicture>();
    let spawned = thread::Builder::new()
        .name("openloop-pictures".into())
        .spawn(move || {
            for answer in rx {
                if !deliver(decoded(answer)) {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log::error!("pictures thread: {e}");
    }
    tx
}

/// `answer` with its JPEG decoded, and the Mac's note kept for the wearer.
fn decoded(answer: MediaPicture) -> Answer {
    let (picture, note) = if answer.jpeg.is_empty() {
        (None, answer.note)
    } else {
        match decode(&answer.jpeg, MAX_SIDE) {
            Ok(picture) => (Some(Arc::new(picture)), String::new()),
            Err(e) => {
                log::warn!("a picture from the Mac: {e}");
                (None, "The picture would not open".to_owned())
            }
        }
    };
    Answer {
        request: answer.request,
        picture,
        note,
    }
}

/// Linear RGB.
pub type Colour = [f32; 3];

/// What a visualizer is lit with when a song has no album art: a deep blue, a violet and a teal.
pub const DEFAULT_PALETTE: [Colour; 3] = [[0.05, 0.18, 0.9], [0.55, 0.12, 0.85], [0.0, 0.75, 0.6]];

/// Three colours that stand out in `picture`, vivid first: the means of the most colourful of
/// its pixels, grouped by hue. A grey picture gives [`DEFAULT_PALETTE`]'s hues at its own
/// brightness.
pub fn palette(picture: &Picture) -> [Colour; 3] {
    const HUES: usize = 12;
    let mut groups = [([0.0f32; 3], 0.0f32); HUES];
    let step = (picture.width * picture.height / 4096).max(1);
    let mut brightness = 0.0;
    let mut counted = 0.0;
    for texel in picture.rgba.as_chunks::<4>().0.iter().step_by(step) {
        let rgb = [0, 1, 2].map(|n| srgb_to_linear(texel[n]));
        let (max, min) = (
            rgb[0].max(rgb[1]).max(rgb[2]),
            rgb[0].min(rgb[1]).min(rgb[2]),
        );
        brightness += max;
        counted += 1.0;
        let chroma = max - min;
        if chroma < 0.08 || max < 0.05 {
            continue;
        }
        let (sum, weight) = &mut groups[(hue(rgb) * HUES as f32) as usize % HUES];
        let w = chroma * chroma;
        for (s, c) in sum.iter_mut().zip(rgb) {
            *s += c * w;
        }
        *weight += w;
    }
    let mut ranked: Vec<_> = groups.iter().filter(|(_, w)| *w > 0.0).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let level = if counted > 0.0 {
        (brightness / counted).clamp(0.25, 1.0)
    } else {
        1.0
    };
    let mut colours = DEFAULT_PALETTE.map(|c| c.map(|v| v * level));
    for (colour, (sum, weight)) in colours.iter_mut().zip(ranked) {
        *colour = vivid(sum.map(|s| s / weight));
    }
    colours
}

/// Hue in turns, 0..1.
fn hue([r, g, b]: Colour) -> f32 {
    let max = r.max(g).max(b);
    let chroma = max - r.min(g).min(b);
    if chroma <= 0.0 {
        return 0.0;
    }
    let sixths = if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    sixths / 6.0
}

/// The colour scaled so its brightest channel is 1: a light colours what it lights by its hue.
fn vivid(colour: Colour) -> Colour {
    let max = colour[0].max(colour[1]).max(colour[2]);
    if max <= 0.0 {
        return colour;
    }
    colour.map(|c| c / max)
}

pub fn srgb_to_linear(v: u8) -> f32 {
    let c = f32::from(v) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A JPEG of `width` × `height` filled by `colour(x, y)`.
    pub fn jpeg(width: u16, height: u16, colour: impl Fn(u16, u16) -> [u8; 3]) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(usize::from(width) * usize::from(height) * 3);
        for y in 0..height {
            for x in 0..width {
                rgb.extend(colour(x, y));
            }
        }
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, 95)
            .encode(&rgb, width, height, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        out
    }

    fn close(a: &[u8], b: &[u8]) -> bool {
        a.iter().zip(b).all(|(&x, &y)| x.abs_diff(y) <= 6)
    }

    #[test]
    fn an_answer_keeps_why_it_has_no_picture() {
        let answer = |jpeg: Vec<u8>, note: &str| {
            decoded(MediaPicture {
                request: 7,
                jpeg,
                note: note.into(),
            })
        };
        let none = answer(Vec::new(), "No album art");
        assert_eq!(none.request, 7);
        assert!(none.picture.is_none());
        assert_eq!(none.note, "No album art");
        let broken = answer(vec![0xff, 0xd8, 0], "");
        assert!(broken.picture.is_none());
        assert!(!broken.note.is_empty());
        let good = answer(jpeg(8, 8, |_, _| [0, 0, 0]), "");
        assert!(good.picture.is_some() && good.note.is_empty());
    }

    #[test]
    fn a_jpeg_decodes_to_opaque_rgba() {
        let picture = decode(&jpeg(64, 48, |_, _| [200, 40, 30]), MAX_SIDE).unwrap();
        assert_eq!((picture.width, picture.height), (64, 48));
        assert_eq!(picture.rgba.len(), 64 * 48 * 4);
        assert!(close(&picture.rgba[..4], &[200, 40, 30, 255]));
        assert!((picture.aspect() - 4.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn a_picture_too_large_is_shrunk_to_fit() {
        let striped = jpeg(400, 100, |x, _| if x < 200 { [250; 3] } else { [5; 3] });
        let picture = decode(&striped, 128).unwrap();
        assert_eq!((picture.width, picture.height), (100, 25));
        assert!(close(&picture.rgba[..4], &[250, 250, 250, 255]));
        let last = picture.rgba.len() - 4;
        assert!(close(&picture.rgba[last..], &[5, 5, 5, 255]));
    }

    #[test]
    fn what_is_not_a_jpeg_is_refused() {
        assert!(decode(b"not a picture", MAX_SIDE).is_err());
        assert!(decode(&[], MAX_SIDE).is_err());
    }

    #[test]
    fn the_thread_answers_in_order_and_with_none_for_no_picture() {
        let (tx, rx) = mpsc::channel();
        let pictures = start(move |answer| tx.send(answer).is_ok());
        for (request, jpeg) in [
            (1, jpeg(8, 8, |_, _| [9; 3])),
            (2, Vec::new()),
            (3, b"junk".to_vec()),
        ] {
            pictures
                .send(MediaPicture {
                    request,
                    jpeg,
                    note: String::new(),
                })
                .unwrap();
        }
        let answers: Vec<_> = (0..3).map(|_| rx.recv().unwrap()).collect();
        assert_eq!(answers[0].request, 1);
        assert_eq!(answers[0].picture.as_ref().unwrap().width, 8);
        let requests = answers.iter().map(|a| (a.request, a.picture.is_none()));
        assert_eq!(
            requests.collect::<Vec<_>>(),
            [(1, false), (2, true), (3, true)]
        );
    }

    fn solid(width: usize, height: usize, colour: impl Fn(usize) -> [u8; 3]) -> Picture {
        let mut rgba = Vec::new();
        for i in 0..width * height {
            rgba.extend(colour(i));
            rgba.push(255);
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    #[test]
    fn the_palette_leads_with_the_most_colourful_hue() {
        // Mostly red, some blue, a grey background.
        let picture = solid(64, 64, |i| match i % 10 {
            0..=4 => [220, 20, 20],
            5..=6 => [20, 30, 200],
            _ => [128, 128, 128],
        });
        let [first, second, _] = palette(&picture);
        assert!(first[0] > 0.9 && first[2] < 0.1, "red first: {first:?}");
        assert!(second[2] > 0.9 && second[0] < 0.1, "then blue: {second:?}");
    }

    #[test]
    fn a_grey_picture_keeps_the_default_hues() {
        let [first, ..] = palette(&solid(16, 16, |_| [100, 100, 100]));
        let expected = DEFAULT_PALETTE[0];
        let ratio = first[2] / expected[2];
        assert!(ratio > 0.2 && ratio <= 1.0, "{first:?}");
        assert!((first[0] / first[2] - expected[0] / expected[2]).abs() < 1e-4);
    }
}
