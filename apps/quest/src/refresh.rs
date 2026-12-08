//! The display's refresh while a movie plays (docs/ARCHITECTURE.md § Media): one its frame rate
//! goes into evenly, so that every picture is on show as long as the others.

/// The display's refresh with no movie, Hz.
pub const PREFERRED: f32 = 90.0;

/// The refresh for a movie of `frame_rate` (num, den), of those the display `offers`; none for a
/// rate it does not suit, or does not say.
pub fn for_movie((num, den): (u32, u32), offers: &[f32]) -> Option<f32> {
    if num == 0 || den == 0 {
        return None;
    }
    let fps = num as f32 / den as f32;
    let near = |rate: f32| (fps - rate).abs() / rate < 0.005;
    let wanted: &[f32] = if near(23.976) || near(24.0) {
        &[72.0, 120.0]
    } else if near(29.97) || near(30.0) || near(59.94) || near(60.0) {
        &[120.0, 90.0]
    } else if near(25.0) || near(50.0) {
        &[120.0]
    } else {
        return None;
    };
    wanted
        .iter()
        .copied()
        .find(|rate| offers.iter().any(|o| (o - rate).abs() < 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUEST_3: [f32; 4] = [72.0, 80.0, 90.0, 120.0];

    #[test]
    fn each_frame_rate_gets_a_refresh_it_goes_into() {
        assert_eq!(for_movie((24_000, 1001), &QUEST_3), Some(72.0));
        assert_eq!(for_movie((24, 1), &QUEST_3), Some(72.0));
        assert_eq!(for_movie((30_000, 1001), &QUEST_3), Some(120.0));
        assert_eq!(for_movie((60_000, 1001), &QUEST_3), Some(120.0));
        assert_eq!(for_movie((25, 1), &QUEST_3), Some(120.0));
        assert_eq!(for_movie((50, 1), &QUEST_3), Some(120.0));
        assert_eq!(
            for_movie((30, 1), &[72.0, 90.0]),
            Some(90.0),
            "no 120 offered"
        );
        assert_eq!(for_movie((24_000, 1001), &[90.0]), None);
        assert_eq!(for_movie((0, 1), &QUEST_3), None, "unknown");
        assert_eq!(for_movie((15, 1), &QUEST_3), None);
    }
}
