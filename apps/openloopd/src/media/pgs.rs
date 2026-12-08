//! Blu-ray picture subtitles (HDMV PGS), decoded on the Mac into the pictures a
//! [`MediaImageCue`] carries: `ffmpeg`'s command line can neither encode them again nor draw them
//! into a pipe (docs/ARCHITECTURE.md § Media, Subtitles). Reads Matroska's `S_HDMV/PGS` blocks,
//! one display set each, and `.sup` files.

use std::collections::HashMap;

use openloop_protocol::{CueRect, MediaImageCue};

const PALETTE: u8 = 0x14;
const OBJECT: u8 = 0x15;
const COMPOSITION: u8 = 0x16;
const WINDOW: u8 = 0x17;
const END: u8 = 0x80;
const EPOCH_START: u8 = 0x80;
const CROPPED: u8 = 0x80;
const FORCED: u8 = 0x40;
/// The largest object a disc can hold is 4096 on a side.
const MAX_SIDE: u16 = 4096;

/// One picture of a subtitle, as palette indices, rows top first.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    /// The disc shows it even with subtitles off.
    pub forced: bool,
    pub pixels: Vec<u8>,
}

/// What shows from `start_us`, until `end_us` or, without one, the next picture. No objects
/// clears.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub start_us: i64,
    pub end_us: Option<i64>,
    pub canvas: (u16, u16),
    /// Straight-alpha RGBA.
    pub palette: Vec<[u8; 4]>,
    pub objects: Vec<Object>,
}

impl Picture {
    /// The cue for the headset; `forced_only` leaves out what is not forced.
    pub fn cue(&self, session: u32, segment: u32, forced_only: bool) -> MediaImageCue {
        MediaImageCue {
            session,
            segment,
            start_us: self.start_us,
            end_us: self.end_us.unwrap_or(i64::MAX),
            canvas_width: self.canvas.0,
            canvas_height: self.canvas.1,
            palette: self.palette.clone(),
            rects: self
                .objects
                .iter()
                .filter(|o| o.forced || !forced_only)
                .map(|o| CueRect {
                    x: o.x,
                    y: o.y,
                    width: o.width,
                    height: o.height,
                    runs: runs(&o.pixels, usize::from(o.width)),
                })
                .collect(),
        }
    }
}

/// `pixels` as (count, index) pairs, each within its row.
pub fn runs(pixels: &[u8], width: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if width == 0 {
        return out;
    }
    for row in pixels.chunks(width) {
        let mut at = 0;
        while at < row.len() {
            let index = row[at];
            let count = row[at..]
                .iter()
                .take(255)
                .take_while(|&&p| p == index)
                .count();
            out.push(count as u8);
            out.push(index);
            at += count;
        }
    }
    out
}

/// Limited-range Y′CbCr to straight RGBA: BT.709 for high definition, BT.601 at 720 lines or
/// fewer, as the disc's player would.
pub fn rgba(y: u8, cb: u8, cr: u8, alpha: u8, hd: bool) -> [u8; 4] {
    let (y, cb, cr) = (
        1.164 * (f32::from(y) - 16.0),
        f32::from(cb) - 128.0,
        f32::from(cr) - 128.0,
    );
    let (r, g, b) = if hd {
        (y + 1.793 * cr, y - 0.213 * cb - 0.533 * cr, y + 2.112 * cb)
    } else {
        (y + 1.596 * cr, y - 0.392 * cb - 0.813 * cr, y + 2.017 * cb)
    };
    let clamp = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    [clamp(r), clamp(g), clamp(b), alpha]
}

/// Decodes PGS RLE into `width` x `height` palette indices; `None` for data that does not fill
/// it whole.
pub fn decode_rle(data: &[u8], width: u16, height: u16) -> Option<Vec<u8>> {
    let (width, height) = (usize::from(width), usize::from(height));
    let mut pixels = vec![0u8; width * height];
    let (mut x, mut y, mut at) = (0usize, 0usize, 0usize);
    let mut next = || {
        let byte = data.get(at).copied();
        at += 1;
        byte
    };
    while y < height {
        let Some(byte) = next() else { break };
        let (count, colour) = if byte != 0 {
            (1, byte)
        } else {
            let flag = next()?;
            if flag == 0 {
                x = 0;
                y += 1;
                continue;
            }
            let short = usize::from(flag & 0x3f);
            let count = if flag & 0x40 != 0 {
                (short << 8) | usize::from(next()?)
            } else {
                short
            };
            let colour = if flag & 0x80 != 0 { next()? } else { 0 };
            (count, colour)
        };
        // A run past the row's end is cut there: some encoders round rows up.
        let end = (x + count).min(width);
        if end > x {
            pixels[y * width + x..y * width + end].fill(colour);
        }
        x = end;
    }
    (y >= height || (y + 1 == height && x == width)).then_some(pixels)
}

struct Placed {
    object: u16,
    x: u16,
    y: u16,
    forced: bool,
    crop: Option<(u16, u16, u16, u16)>,
}

struct Composition {
    canvas: (u16, u16),
    palette: u8,
    placed: Vec<Placed>,
}

/// An object as its fragments arrive, and once whole.
struct Stored {
    width: u16,
    height: u16,
    data: Vec<u8>,
    pixels: Option<Vec<u8>>,
}

/// The state a PGS stream carries from one display set to the next within an epoch.
#[derive(Default)]
pub struct Decoder {
    palettes: HashMap<u8, Vec<[u8; 4]>>,
    objects: HashMap<u16, Stored>,
    composition: Option<Composition>,
}

impl Decoder {
    /// The segments of a display set, or a part of one; a picture once its end comes.
    pub fn segments(&mut self, data: &[u8], pts_us: i64) -> Vec<Picture> {
        let mut pictures = Vec::new();
        let mut at = 0;
        while at + 3 <= data.len() {
            let kind = data[at];
            let size = usize::from(u16::from_be_bytes([data[at + 1], data[at + 2]]));
            let Some(body) = data.get(at + 3..at + 3 + size) else {
                break;
            };
            at += 3 + size;
            if let Some(picture) = self.segment(kind, body, pts_us) {
                pictures.push(picture);
            }
        }
        pictures
    }

    fn segment(&mut self, kind: u8, body: &[u8], pts_us: i64) -> Option<Picture> {
        match kind {
            COMPOSITION => self.composition(body),
            PALETTE => self.palette(body),
            OBJECT => self.object(body),
            WINDOW => {}
            END => return self.end(pts_us),
            _ => {}
        }
        None
    }

    fn composition(&mut self, b: &[u8]) {
        if b.len() < 11 {
            return;
        }
        let be = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        if b[7] & EPOCH_START != 0 {
            self.palettes.clear();
            self.objects.clear();
        }
        let count = usize::from(b[10]);
        let mut placed = Vec::with_capacity(count);
        let mut at = 11;
        for _ in 0..count {
            if at + 8 > b.len() {
                break;
            }
            let flags = b[at + 3];
            let mut item = Placed {
                object: be(at),
                x: be(at + 4),
                y: be(at + 6),
                forced: flags & FORCED != 0,
                crop: None,
            };
            at += 8;
            if flags & CROPPED != 0 {
                if at + 8 > b.len() {
                    break;
                }
                item.crop = Some((be(at), be(at + 2), be(at + 4), be(at + 6)));
                at += 8;
            }
            placed.push(item);
        }
        self.composition = Some(Composition {
            canvas: (be(0), be(2)),
            palette: b[9],
            placed,
        });
    }

    fn palette(&mut self, b: &[u8]) {
        let Some(&id) = b.first() else { return };
        let hd = self.composition.as_ref().is_none_or(|c| c.canvas.1 > 720);
        let palette = self.palettes.entry(id).or_insert_with(|| vec![[0; 4]; 256]);
        for entry in b.get(2..).unwrap_or_default().chunks_exact(5) {
            let [index, y, cr, cb, alpha] = [entry[0], entry[1], entry[2], entry[3], entry[4]];
            palette[usize::from(index)] = rgba(y, cb, cr, alpha, hd);
        }
    }

    fn object(&mut self, b: &[u8]) {
        if b.len() < 4 {
            return;
        }
        let id = u16::from_be_bytes([b[0], b[1]]);
        let sequence = b[3];
        if sequence & 0x80 != 0 {
            // The first fragment: a 24-bit length, then the size, then the data.
            if b.len() < 11 {
                return;
            }
            let (width, height) = (
                u16::from_be_bytes([b[7], b[8]]),
                u16::from_be_bytes([b[9], b[10]]),
            );
            if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
                self.objects.remove(&id);
                return;
            }
            self.objects.insert(
                id,
                Stored {
                    width,
                    height,
                    data: b[11..].to_vec(),
                    pixels: None,
                },
            );
        } else if let Some(stored) = self.objects.get_mut(&id) {
            stored.data.extend_from_slice(&b[4..]);
        }
        if sequence & 0x40 != 0
            && let Some(stored) = self.objects.get_mut(&id)
        {
            stored.pixels = decode_rle(&stored.data, stored.width, stored.height);
            stored.data = Vec::new();
        }
    }

    fn end(&mut self, pts_us: i64) -> Option<Picture> {
        let composition = self.composition.as_ref()?;
        let palette = self
            .palettes
            .get(&composition.palette)
            .cloned()
            .unwrap_or_else(|| vec![[0; 4]; 256]);
        let mut objects = Vec::new();
        for placed in &composition.placed {
            let Some(stored) = self.objects.get(&placed.object) else {
                continue;
            };
            let Some(pixels) = &stored.pixels else {
                continue;
            };
            let (cx, cy, cw, ch) = placed.crop.unwrap_or((0, 0, stored.width, stored.height));
            let (cx, cy) = (cx.min(stored.width), cy.min(stored.height));
            let (cw, ch) = (cw.min(stored.width - cx), ch.min(stored.height - cy));
            if cw == 0 || ch == 0 {
                continue;
            }
            let mut cropped = Vec::with_capacity(usize::from(cw) * usize::from(ch));
            for row in cy..cy + ch {
                let start = usize::from(row) * usize::from(stored.width) + usize::from(cx);
                cropped.extend_from_slice(&pixels[start..start + usize::from(cw)]);
            }
            objects.push(Object {
                x: placed.x,
                y: placed.y,
                width: cw,
                height: ch,
                forced: placed.forced,
                pixels: cropped,
            });
        }
        Some(Picture {
            start_us: pts_us,
            end_us: None,
            canvas: composition.canvas,
            palette,
            objects,
        })
    }
}

/// The pictures of a `.sup` file: segments each behind "PG", a 90 kHz presentation time and a
/// decoding time.
pub fn read_sup(bytes: &[u8]) -> Vec<Picture> {
    let mut decoder = Decoder::default();
    let mut pictures = Vec::new();
    let mut at = 0;
    while at + 13 <= bytes.len() && &bytes[at..at + 2] == b"PG" {
        let pts = u32::from_be_bytes([bytes[at + 2], bytes[at + 3], bytes[at + 4], bytes[at + 5]]);
        let size = usize::from(u16::from_be_bytes([bytes[at + 11], bytes[at + 12]]));
        let end = (at + 13 + size).min(bytes.len());
        let pts_us = i64::from(pts) * 100 / 9;
        pictures.extend(decoder.segments(&bytes[at + 10..end], pts_us));
        at = end;
    }
    pictures
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn segment(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut out = vec![kind];
        out.extend_from_slice(&(body.len() as u16).to_be_bytes());
        out.extend_from_slice(body);
        out
    }

    /// An object placed: id, x, y, forced, and its crop.
    pub type Placed = (u16, u16, u16, bool, Option<[u16; 4]>);

    /// A composition on a 1920x1080 canvas of `objects`.
    pub fn pcs(state: u8, objects: &[Placed]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&1920u16.to_be_bytes());
        b.extend_from_slice(&1080u16.to_be_bytes());
        b.push(0x10);
        b.extend_from_slice(&1u16.to_be_bytes());
        b.push(state);
        b.push(0);
        b.push(0);
        b.push(objects.len() as u8);
        for (id, x, y, forced, crop) in objects {
            b.extend_from_slice(&id.to_be_bytes());
            b.push(0);
            b.push(if crop.is_some() { CROPPED } else { 0 } | if *forced { FORCED } else { 0 });
            b.extend_from_slice(&x.to_be_bytes());
            b.extend_from_slice(&y.to_be_bytes());
            for v in crop.iter().flatten() {
                b.extend_from_slice(&v.to_be_bytes());
            }
        }
        segment(COMPOSITION, &b)
    }

    /// Palette 0: index 1 white, 2 opaque pure red in limited range BT.709.
    pub fn pds() -> Vec<u8> {
        segment(
            PALETTE,
            &[0, 0, 1, 235, 128, 128, 255, 2, 63, 240, 102, 255],
        )
    }

    /// RLE of a `width` x `height` object of colour `colour`.
    pub fn rle(width: u16, height: u16, colour: u8) -> Vec<u8> {
        let mut data = Vec::new();
        for _ in 0..height {
            data.extend_from_slice(&[0, 0xC0 | (width >> 8) as u8, width as u8, colour]);
            data.extend_from_slice(&[0, 0]);
        }
        data
    }

    /// An object's segments, the data cut into `fragments`.
    pub fn ods(id: u16, width: u16, height: u16, data: &[u8], fragments: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let pieces: Vec<&[u8]> = data.chunks(data.len().div_ceil(fragments)).collect();
        for (i, piece) in pieces.iter().enumerate() {
            let mut b = id.to_be_bytes().to_vec();
            b.push(0);
            let first = i == 0;
            let last = i + 1 == pieces.len();
            b.push(if first { 0x80 } else { 0 } | if last { 0x40 } else { 0 });
            if first {
                let len = data.len() as u32 + 4;
                b.extend_from_slice(&len.to_be_bytes()[1..]);
                b.extend_from_slice(&width.to_be_bytes());
                b.extend_from_slice(&height.to_be_bytes());
            }
            b.extend_from_slice(piece);
            out.extend(segment(OBJECT, &b));
        }
        out
    }

    pub fn end() -> Vec<u8> {
        segment(END, &[])
    }

    #[test]
    fn rle_reads_every_kind_of_run_and_cuts_a_run_at_the_row_end() {
        let data = [
            5, // one pixel of 5
            0, 0x03, // three of 0
            0, 0x82, 7, // two of 7
            0, 0x40, 1, // 256 of 0, cut at the row end
            0, 0, // end of row
            0, 0xC1, 0x00, 9, // 256 of 9, cut
            0, 0,
        ];
        let pixels = decode_rle(&data, 8, 2).unwrap();
        assert_eq!(&pixels[..8], &[5, 0, 0, 0, 7, 7, 0, 0]);
        assert_eq!(&pixels[8..], &[9; 8]);
        assert_eq!(decode_rle(&[0], 2, 2), None, "cut mid-code");
    }

    #[test]
    fn runs_never_cross_a_row_and_never_pass_255() {
        let mut pixels = vec![3u8; 300];
        pixels.extend([1, 1, 2]);
        pixels.extend(vec![2u8; 300]);
        let runs = runs(&pixels, 303);
        assert_eq!(&runs[..8], &[255, 3, 45, 3, 2, 1, 1, 2]);
        assert_eq!(&runs[8..], &[255, 2, 45, 2]);
        let row_runs = super::runs(&[1, 1, 1, 1], 2);
        assert_eq!(row_runs, [2, 1, 2, 1]);
    }

    #[test]
    fn palette_entries_become_rgba() {
        assert_eq!(rgba(235, 128, 128, 255, true), [255, 255, 255, 255]);
        assert_eq!(rgba(16, 128, 128, 0, true), [0, 0, 0, 0]);
        let red = rgba(63, 102, 240, 200, true);
        assert!(
            red[0] > 250 && red[1] < 5 && red[2] < 5 && red[3] == 200,
            "{red:?}"
        );
        let red_sd = rgba(81, 90, 240, 255, false);
        assert!(
            red_sd[0] > 250 && red_sd[1] < 5 && red_sd[2] < 5,
            "{red_sd:?}"
        );
    }

    #[test]
    fn a_display_set_of_two_objects_cropped_and_forced_becomes_a_picture() {
        let mut d = Decoder::default();
        let mut set = pcs(
            EPOCH_START,
            &[
                (1, 100, 900, false, None),
                (2, 800, 950, true, Some([2, 1, 4, 2])),
            ],
        );
        set.extend(segment(WINDOW, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        set.extend(pds());
        set.extend(ods(1, 10, 3, &rle(10, 3, 1), 1));
        set.extend(ods(2, 8, 4, &rle(8, 4, 2), 3));
        set.extend(end());
        let pictures = d.segments(&set, 5_000_000);
        assert_eq!(pictures.len(), 1);
        let p = &pictures[0];
        assert_eq!(
            (p.start_us, p.end_us, p.canvas),
            (5_000_000, None, (1920, 1080))
        );
        assert_eq!(p.objects.len(), 2);
        assert_eq!(
            (
                p.objects[1].x,
                p.objects[1].y,
                p.objects[1].width,
                p.objects[1].height
            ),
            (800, 950, 4, 2),
            "cropped"
        );
        assert!(p.objects[1].forced && !p.objects[0].forced);
        assert_eq!(p.palette[1], [255, 255, 255, 255]);
        let all = p.cue(1, 1, false);
        assert_eq!(all.rects.len(), 2);
        assert_eq!(all.rects[0].runs, [10, 1, 10, 1, 10, 1]);
        let forced = p.cue(1, 1, true);
        assert_eq!(forced.rects.len(), 1);
        assert_eq!((forced.rects[0].x, forced.rects[0].runs.len()), (800, 4));

        // The next set only shows the first object again, then an empty one clears.
        let mut again = pcs(0, &[(1, 100, 900, false, None)]);
        again.extend(end());
        let pictures = d.segments(&again, 6_000_000);
        assert_eq!(
            pictures[0].objects.len(),
            1,
            "objects live through the epoch"
        );
        let mut clear = pcs(0, &[]);
        clear.extend(end());
        assert!(d.segments(&clear, 7_000_000)[0].objects.is_empty());

        // A new epoch forgets the objects.
        let mut fresh = pcs(EPOCH_START, &[(1, 0, 0, false, None)]);
        fresh.extend(end());
        assert!(d.segments(&fresh, 8_000_000)[0].objects.is_empty());
    }

    #[test]
    fn a_sup_file_carries_its_times_in_its_headers() {
        let mut set = pcs(EPOCH_START, &[(1, 10, 20, false, None)]);
        set.extend(pds());
        set.extend(ods(1, 4, 2, &rle(4, 2, 1), 1));
        set.extend(end());
        let mut sup = Vec::new();
        let mut at = 0;
        while at < set.len() {
            let size = usize::from(u16::from_be_bytes([set[at + 1], set[at + 2]]));
            sup.extend_from_slice(b"PG");
            sup.extend_from_slice(&900_000u32.to_be_bytes());
            sup.extend_from_slice(&0u32.to_be_bytes());
            sup.extend_from_slice(&set[at..at + 3 + size]);
            at += 3 + size;
        }
        let pictures = read_sup(&sup);
        assert_eq!(pictures.len(), 1);
        assert_eq!(pictures[0].start_us, 10_000_000);
        assert_eq!(pictures[0].objects[0].pixels, [1; 8]);
    }
}
