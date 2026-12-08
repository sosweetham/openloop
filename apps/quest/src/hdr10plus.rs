//! HDR10+ scene peaks from a movie's HEVC units (docs/ARCHITECTURE.md § Media): the
//! ST 2094-40 metadata in a prefix SEI's ITU-T T.35 message, as CTA-861-H Annex S carries it.

/// HEVC's prefix SEI NAL unit type.
const PREFIX_SEI: u8 = 39;
/// `user_data_registered_itu_t_t35`.
const T35: u32 = 4;
const COUNTRY: u32 = 0xB5;
const PROVIDER: u32 = 0x003C;
const ORIENTED: u32 = 0x0001;
const APPLICATION: u32 = 4;

/// The brightest of the first window's maxscl in `unit`, an Annex-B access unit, in cd/m², when
/// it carries HDR10+ metadata. Reads only the NAL units before the first slice, where prefix
/// SEIs are, and unescapes into `scratch`, so a pacer that keeps it does not allocate.
pub fn scene_peak(unit: &[u8], scratch: &mut Vec<u8>) -> Option<f32> {
    let mut at = 0;
    while let Some(start) = after_start_code(unit, at) {
        let kind = (*unit.get(start)? >> 1) & 0x3f;
        if kind < 32 {
            return None;
        }
        let end = after_start_code(unit, start).map_or(unit.len(), |next| {
            // Back over the start code and the zero byte of a four-byte one.
            let mut end = next - 3;
            while end > start && unit[end - 1] == 0 {
                end -= 1;
            }
            end
        });
        if kind == PREFIX_SEI && end > start + 2 {
            unescape(&unit[start + 2..end], scratch);
            if let Some(peak) = sei_peak(scratch) {
                return Some(peak);
            }
        }
        at = end;
    }
    None
}

/// Where the NAL unit after the first start code at or after `from` begins.
fn after_start_code(unit: &[u8], from: usize) -> Option<usize> {
    unit.get(from..)?
        .windows(3)
        .position(|w| w == [0, 0, 1])
        .map(|i| from + i + 3)
}

/// `nal` without its emulation prevention bytes, into `out`.
fn unescape(nal: &[u8], out: &mut Vec<u8>) {
    out.clear();
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
}

/// The SEI messages of an RBSP, until the HDR10+ one.
fn sei_peak(rbsp: &[u8]) -> Option<f32> {
    let mut at = 0;
    while at < rbsp.len() && rbsp[at] != 0x80 {
        let mut read = || {
            let mut value = 0u32;
            loop {
                let byte = *rbsp.get(at)?;
                at += 1;
                value += u32::from(byte);
                if byte != 0xff {
                    return Some(value);
                }
            }
        };
        let kind = read()?;
        let size = read()? as usize;
        let payload = rbsp.get(at..at + size)?;
        at += size;
        if kind == T35
            && let Some(peak) = t35_peak(payload)
        {
            return Some(peak);
        }
    }
    None
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, n: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..n {
            let byte = *self.data.get(self.at / 8)?;
            let bit = (byte >> (7 - self.at % 8)) & 1;
            value = value << 1 | u32::from(bit);
            self.at += 1;
        }
        Some(value)
    }

    fn skip(&mut self, n: usize) {
        self.at += n;
    }
}

/// ST 2094-40's application 4 in a T.35 payload (CTA-861-H S.2; FFmpeg's
/// `av_dynamic_hdr_plus_from_t35` reads the same fields).
fn t35_peak(payload: &[u8]) -> Option<f32> {
    let mut b = Bits {
        data: payload,
        at: 0,
    };
    if b.read(8)? != COUNTRY
        || b.read(16)? != PROVIDER
        || b.read(16)? != ORIENTED
        || b.read(8)? != APPLICATION
    {
        return None;
    }
    let _version = b.read(8)?;
    let windows = b.read(2)?;
    for _ in 1..windows {
        // Corners, ellipse centre, angle, three axes, overlap.
        b.skip(16 * 6 + 8 + 16 * 3 + 1);
    }
    let _target = b.read(27)?;
    if b.read(1)? == 1 {
        let rows = b.read(5)?;
        let columns = b.read(5)?;
        b.skip((rows * columns * 4) as usize);
    }
    let scl = [b.read(17)?, b.read(17)?, b.read(17)?];
    let brightest = scl.into_iter().max()?;
    // Units of 0.1 cd/m² (`maxscl` over 100000 of 10000 cd/m²).
    (brightest > 0).then(|| brightest as f32 / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Writer {
        bytes: Vec<u8>,
        bits: u32,
    }

    impl Writer {
        fn put(&mut self, value: u32, n: u32) {
            for i in (0..n).rev() {
                if self.bits.is_multiple_of(8) {
                    self.bytes.push(0);
                }
                let bit = (value >> i) & 1;
                *self.bytes.last_mut().unwrap() |= (bit as u8) << (7 - self.bits % 8);
                self.bits += 1;
            }
        }
    }

    /// A T.35 payload as an encoder writes one: one window, no actual-peak table.
    fn payload(scl: [u32; 3]) -> Vec<u8> {
        let mut w = Writer {
            bytes: Vec::new(),
            bits: 0,
        };
        w.put(0xB5, 8);
        w.put(0x003C, 16);
        w.put(0x0001, 16);
        w.put(4, 8);
        w.put(1, 8);
        w.put(1, 2);
        w.put(4000, 27);
        w.put(0, 1);
        for s in scl {
            w.put(s, 17);
        }
        w.put(500, 17);
        w.put(0, 4);
        w.put(0, 10);
        w.put(0, 1);
        w.bytes
    }

    fn unit(payload: &[u8]) -> Vec<u8> {
        let mut sei = vec![PREFIX_SEI << 1, 1, 4, payload.len() as u8];
        sei.extend_from_slice(payload);
        sei.push(0x80);
        // Escaped as a NAL unit is.
        let mut nal = Vec::new();
        let mut zeros = 0;
        for b in sei {
            if zeros >= 2 && b <= 3 {
                nal.push(3);
                zeros = 0;
            }
            zeros = if b == 0 { zeros + 1 } else { 0 };
            nal.push(b);
        }
        let mut au = vec![0, 0, 0, 1, 0x46, 0x01, 0x10];
        au.extend_from_slice(&[0, 0, 1]);
        au.extend_from_slice(&nal);
        au.extend_from_slice(&[0, 0, 1, 0x02, 0x01, 0xd0, 0x00]);
        au
    }

    #[test]
    fn the_brightest_maxscl_is_the_scenes_peak() {
        let au = unit(&payload([12_000, 31_520, 9_000]));
        assert_eq!(scene_peak(&au, &mut Vec::new()), Some(3152.0));
    }

    #[test]
    fn other_sei_and_other_providers_give_nothing() {
        let mut dolby = payload([12_000, 31_520, 9_000]);
        dolby[2] = 0x3B;
        assert_eq!(scene_peak(&unit(&dolby), &mut Vec::new()), None);
        let bare = [0, 0, 0, 1, 0x02, 0x01, 0xd0, 0x00];
        assert_eq!(scene_peak(&bare, &mut Vec::new()), None);
        assert_eq!(
            scene_peak(&unit(&payload([0, 0, 0])), &mut Vec::new()),
            None
        );
        assert_eq!(
            scene_peak(&unit(&[0xB5, 0x00]), &mut Vec::new()),
            None,
            "cut short"
        );
    }

    #[test]
    fn nothing_after_the_first_slice_is_read() {
        let au = unit(&payload([12_000, 31_520, 9_000]));
        let sei_at = au.windows(3).skip(4).position(|w| w == [0, 0, 1]).unwrap() + 4;
        let mut late = vec![0, 0, 1, 0x02, 0x01, 0xd0];
        late.extend_from_slice(&au[sei_at..]);
        assert_eq!(scene_peak(&late, &mut Vec::new()), None);
    }

    #[test]
    fn emulation_prevention_is_undone() {
        let mut out = Vec::new();
        unescape(&[0, 0, 3, 1, 0, 0, 3, 0], &mut out);
        assert_eq!(out, [0, 0, 1, 0, 0, 0]);
        // Peaks whose bits make runs of zeros.
        let au = unit(&payload([0, 0, 40_000]));
        assert!(au.windows(3).any(|w| w == [0, 0, 3]), "escaped");
        assert_eq!(scene_peak(&au, &mut Vec::new()), Some(4000.0));
    }
}
