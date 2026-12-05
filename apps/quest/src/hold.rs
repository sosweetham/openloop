//! What the wearer sees while the Mac's app sends no new frame (docs/ARCHITECTURE.md § Quest
//! client): its last frame, still submitted with the pose it was rendered for so the compositor
//! keeps it world-locked, then, after a stall no hitch lasts, a fade to the waiting colour.

/// How long the last frame is shown at full strength.
pub const HOLD_S: f32 = 1.0;
/// How long it then takes to fade to the waiting colour.
pub const FADE_S: f32 = 0.5;

/// How far the last frame has faded, 0 to 1, `since_s` after it arrived.
pub fn faded(since_s: f32) -> f32 {
    let x = ((since_s - HOLD_S) / FADE_S).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hitch_shows_the_last_frame_untouched() {
        assert_eq!(faded(0.0), 0.0);
        assert_eq!(faded(0.5), 0.0);
        assert_eq!(faded(HOLD_S), 0.0);
    }

    #[test]
    fn a_stall_fades_smoothly_to_the_waiting_colour() {
        let mut last = 0.0;
        for step in 1..=50 {
            let f = faded(HOLD_S + FADE_S * step as f32 / 50.0);
            assert!(f > last && f <= 1.0, "step {step}: {f} after {last}");
            last = f;
        }
        assert_eq!(faded(HOLD_S + FADE_S), 1.0);
        assert_eq!(faded(14.0), 1.0);
    }
}
