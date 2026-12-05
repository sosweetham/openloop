//! What a movie's Annex-B access units hold, as far as starting to decode them goes
//! (docs/ARCHITECTURE.md § Media): H.264 (ITU-T H.264 §7.4.1) and HEVC (ITU-T H.265 §7.4.2.2).

/// The NAL unit types in `unit`, an Annex-B access unit.
pub fn types(unit: &[u8], hevc: bool) -> impl Iterator<Item = u8> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at + 3 < unit.len() {
            let start = unit[at] == 0 && unit[at + 1] == 0 && unit[at + 2] == 1;
            at += 1;
            if start {
                at += 2;
                let header = unit[at];
                return Some(if hevc {
                    (header >> 1) & 0x3f
                } else {
                    header & 0x1f
                });
            }
        }
        None
    })
}

/// HEVC: a clean random access picture, whose RASL pictures refer to pictures before it.
pub fn is_cra(unit: &[u8]) -> bool {
    types(unit, true).any(|t| t == 21)
}

/// HEVC: an intra random access point picture of any kind (BLA, IDR or CRA).
pub fn is_irap(unit: &[u8]) -> bool {
    types(unit, true).any(|t| (16..=23).contains(&t))
}

/// HEVC: a random access skipped leading picture, which cannot be decoded when decoding started
/// at the CRA before it.
pub fn is_rasl(unit: &[u8]) -> bool {
    types(unit, true)
        .find(|&t| t < 32)
        .is_some_and(|t| t == 8 || t == 9)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hevc(types: &[u8]) -> Vec<u8> {
        types
            .iter()
            .flat_map(|&t| [0, 0, 0, 1, t << 1, 1, 0xaa])
            .collect()
    }

    #[test]
    fn units_are_told_apart_by_their_nal_types() {
        let h264 = [
            0, 0, 0, 1, 0x67, 0x64, 0, 0, 1, 0x68, 0xee, 0, 0, 1, 0x65, 0x88,
        ];
        assert_eq!(types(&h264, false).collect::<Vec<_>>(), [7, 8, 5]);
        let cra = hevc(&[32, 33, 34, 39, 21]);
        assert_eq!(types(&cra, true).collect::<Vec<_>>(), [32, 33, 34, 39, 21]);
        assert!(is_cra(&cra) && is_irap(&cra) && !is_rasl(&cra));
        assert!(is_irap(&hevc(&[19])) && !is_cra(&hevc(&[19])));
        assert!(is_rasl(&hevc(&[35, 8])) && is_rasl(&hevc(&[9])));
        assert!(!is_rasl(&hevc(&[7])), "RADL decodes");
        assert!(!is_rasl(&hevc(&[1])));
        assert_eq!(types(&[0, 0, 1], true).count(), 0);
    }
}
