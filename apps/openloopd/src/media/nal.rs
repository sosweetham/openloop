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

#[cfg(test)]
mod tests {
    use super::*;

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
}
