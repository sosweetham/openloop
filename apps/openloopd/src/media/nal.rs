//! H.264 and HEVC as Matroska and MP4 carry them, length-prefixed with their parameter sets in a
//! configuration record (ISO/IEC 14496-15 §5.3.3 and §8.3.3), turned into the Annex-B the
//! headset's decoder takes.

const START: [u8; 4] = [0, 0, 0, 1];

/// The parameter sets in an `avcC` record, Annex-B, and the size of its length prefixes.
pub fn avc_config(record: &[u8]) -> Option<(Vec<u8>, usize)> {
    if record.len() < 7 || record[0] != 1 {
        return None;
    }
    let prefix = usize::from(record[4] & 3) + 1;
    let mut out = Vec::new();
    let mut at = 5;
    let sps = usize::from(record[at] & 0x1f);
    at += 1;
    at = copy_sets(record, at, sps, &mut out)?;
    let pps = usize::from(*record.get(at)?);
    copy_sets(record, at + 1, pps, &mut out)?;
    Some((out, prefix))
}

/// The parameter sets in an `hvcC` record, Annex-B, and the size of its length prefixes.
pub fn hevc_config(record: &[u8]) -> Option<(Vec<u8>, usize)> {
    if record.len() < 23 || record[0] != 1 {
        return None;
    }
    let prefix = usize::from(record[21] & 3) + 1;
    let arrays = usize::from(record[22]);
    let mut at = 23;
    let mut out = Vec::new();
    for _ in 0..arrays {
        let count = usize::from(u16::from_be_bytes([
            *record.get(at + 1)?,
            *record.get(at + 2)?,
        ]));
        at = copy_sets(record, at + 3, count, &mut out)?;
    }
    Some((out, prefix))
}

/// Copies `count` 16-bit-length-prefixed units from `at` as Annex-B; where they end.
fn copy_sets(record: &[u8], mut at: usize, count: usize, out: &mut Vec<u8>) -> Option<usize> {
    for _ in 0..count {
        let len = usize::from(u16::from_be_bytes([*record.get(at)?, *record.get(at + 1)?]));
        let unit = record.get(at + 2..at + 2 + len)?;
        out.extend_from_slice(&START);
        out.extend_from_slice(unit);
        at += 2 + len;
    }
    Some(at)
}

/// An access unit of `prefix`-byte length-prefixed NAL units as Annex-B; one already in Annex-B
/// (its lengths do not tile it) is returned as it is.
pub fn to_annex_b(unit: &[u8], prefix: usize, out: &mut Vec<u8>) {
    out.clear();
    let mut at = 0;
    while at < unit.len() {
        let Some(len) = unit
            .get(at..at + prefix)
            .map(|b| b.iter().fold(0usize, |v, &byte| v << 8 | usize::from(byte)))
        else {
            break;
        };
        let Some(nal) = unit.get(at + prefix..at + prefix + len) else {
            break;
        };
        out.extend_from_slice(&START);
        out.extend_from_slice(nal);
        at += prefix + len;
    }
    if at != unit.len() || unit.is_empty() {
        out.clear();
        out.extend_from_slice(unit);
    }
}

/// The NAL units of an Annex-B access unit, each from its header byte.
fn units(unit: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at + 3 <= unit.len() {
        if unit[at] == 0 && unit[at + 1] == 0 && unit[at + 2] == 1 {
            starts.push(at + 3);
            at += 3;
        } else {
            at += 1;
        }
    }
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .map(|&s| {
            // Back over the start code and the zero byte of a four-byte one.
            let mut end = s - 3;
            while end > 0 && unit[end - 1] == 0 {
                end -= 1;
            }
            end
        })
        .chain(std::iter::once(unit.len()))
        .collect();
    starts
        .into_iter()
        .zip(ends)
        .filter(|(s, e)| s < e)
        .map(move |(s, e)| &unit[s..e])
}

/// HEVC NAL unit types Dolby Vision adds: its RPU (62) and enhancement layer (63). A decoder
/// that is no Dolby Vision decoder may take them for the base layer's (both are "unspecified").
const DOLBY_VISION: [u8; 2] = [62, 63];

/// Takes Dolby Vision's NAL units out of `annex_b`, an HEVC access unit, leaving its HDR10 base
/// layer; `true` when there were any.
pub fn strip_dolby_vision(annex_b: &mut Vec<u8>) -> bool {
    let dolby = |nal: &[u8]| DOLBY_VISION.contains(&((nal[0] >> 1) & 0x3f));
    if !units(annex_b).any(dolby) {
        return false;
    }
    let mut kept = Vec::with_capacity(annex_b.len());
    for nal in units(annex_b).filter(|nal| !dolby(nal)) {
        kept.extend_from_slice(&START);
        kept.extend_from_slice(nal);
    }
    *annex_b = kept;
    true
}

/// HEVC's prefix SEI NAL unit type.
const PREFIX_SEI: u8 = 39;
/// `user_data_registered_itu_t_t35`, the SEI message HDR10+'s ST 2094-40 metadata rides in.
const T35: u32 = 4;

/// The prefix SEI NAL units of `annex_b`, an HEVC access unit, that carry an ITU-T T.35
/// message, as Annex-B; empty when there are none.
pub fn t35_seis(annex_b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for nal in units(annex_b).filter(|nal| nal.len() > 2 && (nal[0] >> 1) & 0x3f == PREFIX_SEI) {
        if sei_types(&rbsp(&nal[2..])).any(|t| t == T35) {
            out.extend_from_slice(&START);
            out.extend_from_slice(nal);
        }
    }
    out
}

/// Puts `nals`, Annex-B, into `annex_b`, an HEVC access unit, before its first slice: where a
/// prefix SEI belongs (H.265 §7.4.2.4.4).
pub fn insert_before_slices(annex_b: &mut Vec<u8>, nals: &[u8]) {
    let base = annex_b.as_ptr() as usize;
    let at = match units(annex_b).find(|nal| (nal[0] >> 1) & 0x3f < 32) {
        // Back over its start code, four bytes or three.
        Some(nal) => {
            let code = nal.as_ptr() as usize - base - 3;
            code - usize::from(code > 0 && annex_b[code - 1] == 0)
        }
        None => annex_b.len(),
    };
    annex_b.splice(at..at, nals.iter().copied());
}

/// Whether a decoder can start at `unit`, an Annex-B access unit of H.264, or HEVC when `hevc`,
/// and show what follows it without referring to anything before it, its leading pictures aside
/// (the headset shows none earlier than the unit it starts at, and drops an HEVC CRA's RASL
/// pictures): an H.264 IDR (type 5), or an I picture with a recovery point SEI (an open GOP's
/// keyframe, x264's `--open-gop`); an HEVC BLA, IDR or CRA (types 16 to 21). A container's
/// keyframe flag is no promise of that: Matroska marks every intra picture.
pub fn random_access(unit: &[u8], hevc: bool) -> bool {
    if hevc {
        return units(unit).any(|nal| (16..=21).contains(&((nal[0] >> 1) & 0x3f)));
    }
    let mut recovery = false;
    let mut intra = false;
    for nal in units(unit) {
        match nal[0] & 0x1f {
            5 => return true,
            6 => recovery |= sei_types(&rbsp(&nal[1..])).any(|t| t == 6),
            1 => intra |= slice_type(&rbsp(&nal[1..])).is_some_and(|t| t % 5 == 2 || t % 5 == 4),
            _ => {}
        }
    }
    recovery && intra
}

/// A NAL unit's payload with its emulation prevention bytes taken out (H.264 §7.4.1).
fn rbsp(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len());
    let mut zeros = 0;
    for &byte in payload {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

/// The payload types of an SEI's messages (H.264 §7.3.2.3).
fn sei_types(rbsp: &[u8]) -> impl Iterator<Item = u32> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        // rbsp_trailing_bits: a lone 0x80 is the end.
        if at >= rbsp.len() || rbsp[at] == 0x80 {
            return None;
        }
        let mut read = || {
            let mut value = 0u32;
            while *rbsp.get(at)? == 0xff {
                value += 255;
                at += 1;
            }
            value += u32::from(*rbsp.get(at)?);
            at += 1;
            Some(value)
        };
        let kind = read()?;
        let size = read()?;
        at += size as usize;
        Some(kind)
    })
}

/// A slice's `slice_type`, after its `first_mb_in_slice` (H.264 §7.3.3).
fn slice_type(rbsp: &[u8]) -> Option<u32> {
    let mut bits = Bits { data: rbsp, at: 0 };
    bits.ue()?;
    bits.ue()
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = self.data.get(self.at / 8)?;
        let bit = (byte >> (7 - self.at % 8)) & 1;
        self.at += 1;
        Some(u32::from(bit))
    }

    /// An Exp-Golomb `ue(v)`.
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let mut value = 1u64;
        for _ in 0..zeros {
            value = value << 1 | u64::from(self.bit()?);
        }
        u32::try_from(value - 1).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr10_plus_seis_move_into_a_converted_unit_before_its_slices() {
        // A prefix SEI with a T.35 message (type 4, 3 bytes), one with mastering display
        // colour volume (type 137) alone, and a slice.
        let t35 = [0x4e, 0x01, 0x04, 0x03, 0xb5, 0x00, 0x3c, 0x80];
        let mastering = [0x4e, 0x01, 0x89, 0x01, 0x00, 0x80];
        let source = annex_b(&[&t35, &mastering, &[0x02, 0x01, 0xaa]]);
        let seis = t35_seis(&source);
        assert_eq!(seis, annex_b(&[&t35]));
        let mut converted = annex_b(&[&[0x40, 0x01, 0x0c], &[0x26, 0x01, 0xbb], &[0x02, 0x01]]);
        insert_before_slices(&mut converted, &seis);
        assert_eq!(
            converted,
            annex_b(&[
                &[0x40, 0x01, 0x0c],
                &t35,
                &[0x26, 0x01, 0xbb],
                &[0x02, 0x01]
            ])
        );
        assert!(t35_seis(&annex_b(&[&mastering])).is_empty());
    }

    #[test]
    fn dolby_visions_units_are_taken_out_of_hevc() {
        let slice = [0x02, 0x01, 0xd0];
        let rpu = [62 << 1, 0x01, 0x19, 0x08];
        let el = [63 << 1, 0x01, 0xaa];
        let mut unit = Vec::new();
        for nal in [&[0x40, 0x01, 0x0c][..], &slice, &rpu, &el] {
            unit.extend_from_slice(&START);
            unit.extend_from_slice(nal);
        }
        assert!(strip_dolby_vision(&mut unit));
        let mut want = START.to_vec();
        want.extend_from_slice(&[0x40, 0x01, 0x0c]);
        want.extend_from_slice(&START);
        want.extend_from_slice(&slice);
        assert_eq!(unit, want);
        assert!(!strip_dolby_vision(&mut unit), "nothing left to take");
        assert_eq!(unit, want);
    }

    #[test]
    fn an_avc_record_gives_its_sps_and_pps() {
        let sps = [0x67, 0x64, 0x00, 0x28];
        let pps = [0x68, 0xee, 0x3c];
        let mut record = vec![1, 0x64, 0x00, 0x28, 0xff, 0xe1, 0, 4];
        record.extend_from_slice(&sps);
        record.extend_from_slice(&[1, 0, 3]);
        record.extend_from_slice(&pps);
        let (config, prefix) = avc_config(&record).unwrap();
        assert_eq!(prefix, 4);
        assert_eq!(config, [&START[..], &sps, &START, &pps].concat());
        assert_eq!(avc_config(&record[..record.len() - 1]), None);
    }

    #[test]
    fn an_hevc_record_gives_every_array() {
        let mut record = vec![1];
        record.extend_from_slice(&[0; 20]);
        record.push(0xf0 | 3);
        record.push(2);
        // A VPS array of one, then an SPS-and-PPS array of two.
        record.extend_from_slice(&[0x20, 0, 1, 0, 2, 0x40, 0x01]);
        record.extend_from_slice(&[0x21, 0, 2, 0, 1, 0x42, 0, 1, 0x44]);
        let (config, prefix) = hevc_config(&record).unwrap();
        assert_eq!(prefix, 4);
        assert_eq!(
            config,
            [&START[..], &[0x40, 0x01], &START, &[0x42], &START, &[0x44]].concat()
        );
    }

    #[test]
    fn length_prefixes_become_start_codes() {
        let unit = [0, 0, 0, 2, 0x26, 0x01, 0, 0, 0, 1, 0x02];
        let mut out = Vec::new();
        to_annex_b(&unit, 4, &mut out);
        assert_eq!(out, [0, 0, 0, 1, 0x26, 0x01, 0, 0, 0, 1, 0x02]);
        to_annex_b(&[0, 2, 9, 9, 0, 1, 7], 2, &mut out);
        assert_eq!(out, [0, 0, 0, 1, 9, 9, 0, 0, 0, 1, 7]);
    }

    #[test]
    fn annex_b_already_passes_through() {
        let unit = [0, 0, 0, 1, 0x26, 0x01, 0xaf, 0x00, 0x11];
        let mut out = Vec::new();
        to_annex_b(&unit, 4, &mut out);
        assert_eq!(out, unit);
    }

    fn annex_b(nals: &[&[u8]]) -> Vec<u8> {
        nals.iter().flat_map(|n| [&START[..], n].concat()).collect()
    }

    #[test]
    fn only_units_a_decoder_can_start_at_are_random_access() {
        let sps: &[u8] = &[0x67, 0x64, 0, 0x28];
        let pps: &[u8] = &[0x68, 0xee, 0x3c, 0x80];
        // first_mb_in_slice 0 (1), slice_type 7 (I, 0001000): 1000 1000 0...
        let i_slice: &[u8] = &[0x01, 0x88, 0x80];
        // slice_type 5 (P): 1 00110 → 1001 1000
        let p_slice: &[u8] = &[0x01, 0x98, 0x80];
        let idr: &[u8] = &[0x65, 0x88, 0x80];
        // A recovery point SEI (type 6, 2 bytes), after a user data one (type 5, 3 bytes).
        let recovery: &[u8] = &[0x06, 0x05, 0x03, 1, 2, 3, 0x06, 0x02, 0x80, 0x00, 0x80];
        assert!(random_access(&annex_b(&[sps, pps, idr]), false));
        assert!(random_access(&annex_b(&[recovery, i_slice]), false));
        assert!(
            !random_access(&annex_b(&[sps, pps, i_slice]), false),
            "no recovery point"
        );
        assert!(!random_access(&annex_b(&[recovery, p_slice]), false));
        let hevc = |t: u8| annex_b(&[&[0x40, 1], &[t << 1, 1, 0xaa]]);
        for t in [16, 19, 20, 21] {
            assert!(random_access(&hevc(t), true), "{t}");
        }
        for t in [0, 1, 8, 9] {
            assert!(!random_access(&hevc(t), true), "{t}");
        }
        assert!(!random_access(&[], false));
    }

    #[test]
    fn emulation_prevention_is_taken_out_before_reading_a_header() {
        assert_eq!(rbsp(&[0, 0, 3, 1, 0, 0, 3, 0]), [0, 0, 1, 0, 0, 0]);
        let nals: Vec<_> = units(&[0, 0, 0, 1, 9, 0, 0, 1, 7, 7, 0, 0, 0, 1, 5]).collect();
        assert_eq!(nals, [&[9][..], &[7, 7], &[5]]);
    }

    /// An open-GOP stream from the real encoder, as Annex-B access units (each after an access
    /// unit delimiter); `None` without `ffmpeg` and the encoder.
    fn open_gop(encoder: &str, params: &str, codec: &str) -> Option<Vec<Vec<u8>>> {
        let out = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i"])
            .args([
                "testsrc2=size=320x180:rate=24",
                "-t",
                "10",
                "-pix_fmt",
                "yuv420p",
            ])
            .args([
                "-c:v",
                &format!("lib{encoder}"),
                &format!("-{encoder}-params"),
                params,
            ])
            .args([
                "-bsf:v",
                &format!("{codec}_metadata=aud=insert"),
                "-f",
                codec,
                "-",
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success() && !o.stdout.is_empty())?;
        let aud = |nal: &[u8]| {
            if codec == "hevc" {
                (nal[0] >> 1) & 0x3f == 35
            } else {
                nal[0] & 0x1f == 9
            }
        };
        let mut access_units: Vec<Vec<u8>> = Vec::new();
        for nal in units(&out.stdout) {
            if aud(nal) || access_units.is_empty() {
                access_units.push(Vec::new());
            }
            let current = access_units.last_mut().expect("pushed");
            current.extend_from_slice(&START);
            current.extend_from_slice(nal);
        }
        Some(access_units)
    }

    #[test]
    fn an_open_gop_starts_at_its_recovery_points_and_cras() {
        let Some(h264) = open_gop("x264", "open-gop=1:keyint=48:bframes=3:scenecut=0", "h264")
        else {
            eprintln!("skipped: no ffmpeg with libx264");
            return;
        };
        let starts: Vec<usize> = (0..h264.len())
            .filter(|&i| random_access(&h264[i], false))
            .collect();
        // In decoding order, a keyframe every 48 pictures goes before the B-frames shown ahead of it.
        assert_eq!(starts.len(), 5, "one a GOP: {starts:?}");
        assert_eq!(starts[0], 0);
        let idr = |unit: &[u8]| units(unit).any(|nal| nal[0] & 0x1f == 5);
        assert!(idr(&h264[0]) && !starts[1..].iter().any(|&i| idr(&h264[i])));
        let Some(hevc) = open_gop(
            "x265",
            "open-gop=1:keyint=48:scenecut=0:log-level=error",
            "hevc",
        ) else {
            eprintln!("skipped: no ffmpeg with libx265");
            return;
        };
        let kinds = |unit: &[u8]| {
            units(unit)
                .map(|nal| (nal[0] >> 1) & 0x3f)
                .collect::<Vec<_>>()
        };
        let starts: Vec<usize> = (0..hevc.len())
            .filter(|&i| random_access(&hevc[i], true))
            .collect();
        assert_eq!(starts.len(), 5, "{starts:?}");
        assert!(
            starts[1..].iter().all(|&i| kinds(&hevc[i]).contains(&21)),
            "CRAs"
        );
        assert!(
            hevc.iter()
                .any(|u| kinds(u).iter().any(|&t| t == 8 || t == 9)),
            "with RASL"
        );
    }
}
