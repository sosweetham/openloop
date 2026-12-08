//! DVD picture subtitles (VobSub), decoded on the Mac as `pgs` decodes Blu-ray's: Matroska's
//! `S_VOBSUB` blocks with the `.idx` text as the track's private data, and `.idx`/`.sub` file
//! pairs (docs/ARCHITECTURE.md § Media, Subtitles).

use super::pgs::{Object, Picture};

/// The `.idx` header: the frame's size and its sixteen colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub size: (u16, u16),
    pub palette: [[u8; 3]; 16],
}

impl Default for Header {
    fn default() -> Self {
        // The DVD player's grey ramp, for a header with no palette.
        let mut palette = [[0; 3]; 16];
        for (i, colour) in palette.iter_mut().enumerate() {
            *colour = [(i * 17) as u8; 3];
        }
        Header {
            size: (720, 576),
            palette,
        }
    }
}

/// Reads `size:` and `palette:` from an `.idx` text; its colours are RGB in hex.
pub fn header(text: &str) -> Header {
    let mut header = Header::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "size" => {
                if let Some((w, h)) = value.trim().split_once('x')
                    && let (Ok(w), Ok(h)) = (w.trim().parse(), h.trim().parse())
                {
                    header.size = (w, h);
                }
            }
            "palette" => {
                for (slot, hex) in header.palette.iter_mut().zip(value.split(',')) {
                    if let Ok(rgb) = u32::from_str_radix(hex.trim(), 16) {
                        *slot = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
                    }
                }
            }
            _ => {}
        }
    }
    header
}

/// One subtitle packet at `pts_us`, as a picture; `None` for one that is not whole.
pub fn decode(packet: &[u8], pts_us: i64, header: &Header) -> Option<Picture> {
    let be = |i: usize| -> Option<usize> {
        Some(usize::from(u16::from_be_bytes([
            *packet.get(i)?,
            *packet.get(i + 1)?,
        ])))
    };
    let size = be(0)?.min(packet.len());
    let mut control = be(2)?;
    let (mut start, mut stop, mut forced) = (None, None, false);
    let (mut colours, mut alphas) = ([0u8; 4], [0u8; 4]);
    let mut area = None;
    let mut fields = None;
    // Each control sequence names the next; the last names itself.
    for _ in 0..64 {
        let date = be(control)? as i64;
        let next = be(control + 2)?;
        let mut at = control + 4;
        while at < size {
            let command = packet[at];
            at += 1;
            match command {
                0x00 => {
                    forced = true;
                    start = Some(date);
                }
                0x01 => start = Some(date),
                0x02 => stop = Some(date),
                0x03 | 0x04 => {
                    let b = packet.get(at..at + 2)?;
                    let nibbles = [b[1] & 0xf, b[1] >> 4, b[0] & 0xf, b[0] >> 4];
                    if command == 0x03 {
                        colours = nibbles;
                    } else {
                        alphas = nibbles;
                    }
                    at += 2;
                }
                0x05 => {
                    let b = packet.get(at..at + 6)?;
                    let x1 = (u16::from(b[0]) << 4) | u16::from(b[1] >> 4);
                    let x2 = (u16::from(b[1] & 0xf) << 8) | u16::from(b[2]);
                    let y1 = (u16::from(b[3]) << 4) | u16::from(b[4] >> 4);
                    let y2 = (u16::from(b[4] & 0xf) << 8) | u16::from(b[5]);
                    area = (x2 >= x1 && y2 >= y1).then_some((x1, y1, x2 - x1 + 1, y2 - y1 + 1));
                    at += 6;
                }
                0x06 => {
                    fields = Some((be(at)?, be(at + 2)?));
                    at += 4;
                }
                _ => break,
            }
        }
        if next == control {
            break;
        }
        control = next;
    }
    let (x, y, width, height) = area?;
    let (top, bottom) = fields?;
    let mut pixels = vec![0u8; usize::from(width) * usize::from(height)];
    for (field, offset) in [(0usize, top), (1, bottom)] {
        let mut nibbles = Nibbles {
            data: &packet[..size],
            at: offset * 2,
        };
        for row in (field..usize::from(height)).step_by(2) {
            let line = &mut pixels[row * usize::from(width)..(row + 1) * usize::from(width)];
            let mut x = 0;
            while x < line.len() {
                let mut v = u16::from(nibbles.next()?);
                // A code is 1 to 4 nibbles: each leading zero pair asks for one more.
                for limit in [0x4, 0x10, 0x40] {
                    if v >= limit {
                        break;
                    }
                    v = (v << 4) | u16::from(nibbles.next()?);
                }
                let colour = (v & 3) as u8;
                let run = match usize::from(v >> 2) {
                    0 => line.len() - x,
                    run => run.min(line.len() - x),
                };
                line[x..x + run].fill(colour);
                x += run;
            }
            nibbles.align();
        }
    }
    let palette = (0..4)
        .map(|i| {
            let [r, g, b] = header.palette[usize::from(colours[i])];
            [r, g, b, alphas[i] * 17]
        })
        .collect();
    let delay = |date: i64| pts_us + date * 1024 * 100 / 9;
    Some(Picture {
        start_us: delay(start.unwrap_or(0)),
        end_us: stop.map(delay),
        canvas: header.size,
        palette,
        objects: vec![Object {
            x,
            y,
            width,
            height,
            forced,
            pixels,
        }],
    })
}

struct Nibbles<'a> {
    data: &'a [u8],
    /// In nibbles.
    at: usize,
}

impl Nibbles<'_> {
    fn next(&mut self) -> Option<u8> {
        let byte = *self.data.get(self.at / 2)?;
        let nibble = if self.at.is_multiple_of(2) {
            byte >> 4
        } else {
            byte & 0xf
        };
        self.at += 1;
        Some(nibble)
    }

    fn align(&mut self) {
        self.at += self.at % 2;
    }
}

/// The pictures of an `.idx` and its `.sub`: the first stream's timestamps and where each
/// packet starts in the MPEG program stream.
pub fn read_pair(idx: &str, sub: &[u8]) -> Vec<Picture> {
    let header = header(idx);
    let mut pictures = Vec::new();
    let mut streams = 0;
    for line in idx.lines() {
        let line = line.trim();
        if line.starts_with("id:") {
            streams += 1;
            if streams > 1 {
                break;
            }
        }
        let Some(rest) = line.strip_prefix("timestamp:") else {
            continue;
        };
        let Some((time, position)) = rest.split_once(", filepos:") else {
            continue;
        };
        let (Some(pts_us), Ok(position)) = (
            timestamp(time.trim()),
            usize::from_str_radix(position.trim(), 16),
        ) else {
            continue;
        };
        if let Some(packet) = packet_at(sub, position)
            && let Some(picture) = decode(&packet, pts_us, &header)
        {
            pictures.push(picture);
        }
    }
    pictures.sort_by_key(|p| p.start_us);
    pictures
}

/// `HH:MM:SS:mmm` in microseconds.
fn timestamp(text: &str) -> Option<i64> {
    let parts: Vec<i64> = text
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [h, m, s, ms] = parts[..] else {
        return None;
    };
    Some(((h * 60 + m) * 60 + s) * 1_000_000 + ms * 1000)
}

/// The subtitle packet whose program stream packs start at `position`, put back together from
/// the private stream 1 packets it is cut into.
fn packet_at(ps: &[u8], mut position: usize) -> Option<Vec<u8>> {
    let mut packet = Vec::new();
    for _ in 0..1024 {
        let head = ps.get(position..position + 4)?;
        if head[..3] != [0, 0, 1] {
            return None;
        }
        let id = head[3];
        if id == 0xBA {
            let mpeg2 = ps.get(position + 4)? >> 6 == 1;
            position += if mpeg2 {
                14 + usize::from(ps.get(position + 13)? & 7)
            } else {
                12
            };
            continue;
        }
        let length = usize::from(u16::from_be_bytes([
            *ps.get(position + 4)?,
            *ps.get(position + 5)?,
        ]));
        let end = position + 6 + length;
        if id == 0xBD {
            let header = usize::from(*ps.get(position + 8)?);
            // After the header, the substream's id, then the packet's bytes.
            let payload = ps.get(position + 9 + header + 1..end.min(ps.len()))?;
            packet.extend_from_slice(payload);
            if packet.len() >= 2 {
                let size = usize::from(u16::from_be_bytes([packet[0], packet[1]]));
                if packet.len() >= size {
                    packet.truncate(size);
                    return Some(packet);
                }
            }
        }
        position = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes 2-bit RLE for one line of `runs` (count, colour), ending at the line's end.
    fn line(runs: &[(u16, u8)], out: &mut Vec<u8>) {
        let mut nibbles: Vec<u8> = Vec::new();
        for &(count, colour) in runs {
            let v = (count << 2) | u16::from(colour);
            let n = match count {
                0 => 4,
                1..=3 => 1,
                4..=15 => 2,
                16..=63 => 3,
                _ => 4,
            };
            for i in (0..n).rev() {
                nibbles.push(((v >> (i * 4)) & 0xf) as u8);
            }
        }
        if nibbles.len() % 2 == 1 {
            nibbles.push(0);
        }
        out.extend(nibbles.chunks(2).map(|p| (p[0] << 4) | p[1]));
    }

    fn packet() -> Vec<u8> {
        let mut rle = Vec::new();
        // Top field (rows 0, 2): 2 of colour 1, then the rest of colour 2.
        line(&[(2, 1), (0, 2)], &mut rle);
        line(&[(2, 1), (0, 2)], &mut rle);
        let bottom = 4 + rle.len();
        line(&[(6, 3)], &mut rle);
        line(&[(6, 3)], &mut rle);
        let control = 4 + rle.len();
        let mut p = vec![0, 0, 0, 0];
        p.extend(&rle);
        let mut c = Vec::new();
        c.extend_from_slice(&0u16.to_be_bytes());
        c.extend_from_slice(&0u16.to_be_bytes()); // the next sequence's place, set below
        c.push(0x00); // forced start
        c.extend_from_slice(&[0x03, 0x32, 0x10]); // colours: 3→3, 2→2, 1→1, 0→0
        c.extend_from_slice(&[0x04, 0xFF, 0xF0]); // alpha: 0 clear, others opaque
        c.extend_from_slice(&[0x05, 0x00, 0xA0, 0x0F, 0x01, 0x40, 0x17]); // x 10..15, y 20..23
        c.push(0x06);
        c.extend_from_slice(&4u16.to_be_bytes());
        c.extend_from_slice(&(bottom as u16).to_be_bytes());
        c.push(0xFF);
        let stop_at = control + c.len();
        c[2..4].copy_from_slice(&(stop_at as u16).to_be_bytes());
        c.extend_from_slice(&88u16.to_be_bytes());
        c.extend_from_slice(&(stop_at as u16).to_be_bytes());
        c.push(0x02);
        c.push(0xFF);
        p.extend(&c);
        let size = p.len() as u16;
        p[..2].copy_from_slice(&size.to_be_bytes());
        p[2..4].copy_from_slice(&(control as u16).to_be_bytes());
        p
    }

    #[test]
    fn a_packet_decodes_its_fields_colours_and_times() {
        let header = header(
            "# VobSub index file\nsize: 720x480\npalette: 000000, ff0000, 00ff00, 0000ff, \
             101010\n",
        );
        assert_eq!(header.size, (720, 480));
        assert_eq!(header.palette[1], [255, 0, 0]);
        let picture = decode(&packet(), 1_000_000, &header).unwrap();
        assert_eq!(
            (picture.start_us, picture.end_us),
            (1_000_000, Some(1_000_000 + 1_001_244))
        );
        let object = &picture.objects[0];
        assert!(object.forced);
        assert_eq!(
            (object.x, object.y, object.width, object.height),
            (10, 20, 6, 4)
        );
        assert_eq!(&object.pixels[..6], &[1, 1, 2, 2, 2, 2]);
        assert_eq!(&object.pixels[6..12], &[3; 6]);
        assert_eq!(picture.palette[0][3], 0);
        assert_eq!(picture.palette[1], [255, 0, 0, 255]);
        assert_eq!(picture.palette[3], [0, 0, 255, 255]);
    }

    #[test]
    fn a_pair_finds_its_packets_in_the_program_stream() {
        let spu = packet();
        let mut ps = Vec::new();
        // An MPEG-2 pack header, then the packet in two private stream 1 PES packets.
        let pack = |ps: &mut Vec<u8>| {
            ps.extend_from_slice(&[0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 1, 0x89, 0xc3, 0xf8]);
        };
        let pes = |ps: &mut Vec<u8>, data: &[u8]| {
            ps.extend_from_slice(&[0, 0, 1, 0xBD]);
            ps.extend_from_slice(&((3 + 1 + data.len()) as u16).to_be_bytes());
            ps.extend_from_slice(&[0x81, 0x00, 0x00, 0x20]);
            ps.extend_from_slice(data);
        };
        ps.extend(vec![0xff; 7]);
        let position = ps.len();
        pack(&mut ps);
        pes(&mut ps, &spu[..10]);
        pack(&mut ps);
        pes(&mut ps, &spu[10..]);
        let idx = format!(
            "size: 720x576\nid: en, index: 0\ntimestamp: 00:01:02:500, filepos: {position:09x}\n\
             id: fr, index: 1\ntimestamp: 00:00:00:000, filepos: 000000000\n"
        );
        let pictures = read_pair(&idx, &ps);
        assert_eq!(pictures.len(), 1, "the second stream is not read");
        assert_eq!(pictures[0].start_us, 62_500_000);
        assert_eq!(pictures[0].canvas, (720, 576));
    }
}
