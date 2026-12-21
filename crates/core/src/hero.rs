//! Pure Home hero timing policy.
//!
//! Shells own item selection, turn state, the animation setting, and frame scheduling. This
//! module owns the shared turn/bar constants and the next-frame deadline between them.

/// How long each hero item's turn lasts, in seconds.
pub const TURN: f64 = 10.;
/// The shown hero bar's width in points; its fill advances one physical pixel per frame deadline.
pub const BAR_SHOWN_W: f32 = 44.;

/// How long until the hero needs its next frame, `elapsed` into a turn: the moment the shown
/// bar's fill reaches its next physical pixel at `pixels_per_point` (`None` with animations
/// off, when the bar doesn't fill), and never past the turn's end. At least a millisecond, so a
/// frame landing right on a step doesn't ask for itself again at once.
pub fn next_frame(elapsed: f64, pixels_per_point: Option<f32>) -> f64 {
    let left = TURN - elapsed;
    let next = match pixels_per_point {
        Some(scale) => {
            let pixel = TURN / f64::from(BAR_SHOWN_W * scale).max(1.);
            ((elapsed / pixel).floor() + 1.) * pixel - elapsed
        }
        None => left,
    };
    // Not `clamp`: near the turn's end `left` is under the floor, which `clamp` panics on.
    next.min(left).max(0.001)
}

#[cfg(test)]
mod tests {
    use super::{BAR_SHOWN_W, TURN, next_frame};

    /// The hero's next frame is the bar's next pixel, cut at the turn's end, and never zero or
    /// a panic, even in the turn's last instant.
    #[test]
    fn the_heros_next_frame() {
        // 44 points over 10 s at 100 %: a pixel every 10 / 44 s.
        let pixel = TURN / f64::from(BAR_SHOWN_W);
        assert!((next_frame(0., Some(1.)) - pixel).abs() < 1e-9);
        assert!((next_frame(pixel / 2., Some(1.)) - pixel / 2.).abs() < 1e-9);
        // At 200 % twice as often.
        assert!((next_frame(0., Some(2.)) - pixel / 2.).abs() < 1e-9);
        // Animations off: the turn's end.
        assert!((next_frame(4., None) - 6.).abs() < 1e-9);
        // The last instant of a turn, where the floor is past the end.
        assert_eq!(next_frame(TURN - 0.0006, Some(1.)), 0.001);
        assert_eq!(next_frame(TURN - 0.0006, None), 0.001);
    }
}
