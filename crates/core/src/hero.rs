//! Pure Home hero timing and Spotlight sizing policy.
//!
//! Shells own item selection, turn state, the animation setting, frame scheduling, and actual
//! layout. This module owns the shared constants and the timing/geometry decisions between them.

/// How long each hero item's turn lasts, in seconds.
pub const TURN: f64 = 10.;
/// The shown hero bar's width in points; its fill advances one physical pixel per frame deadline.
pub const BAR_SHOWN_W: f32 = 44.;

/// Spotlight's hero: *Continue Watching* starts inside its bottom edge, at its flow, so the cards
/// rise into its fade, which runs on for `HERO_FADE` under them. Its flow is what the window has
/// left over `BELOW_HERO` (Continue Watching and the Latest band, with the page's bottom padding),
/// between the two limits: at 900 points tall that's 330.
const HERO_FLOW_MAX: f32 = 394.;
const HERO_FLOW_MIN: f32 = 280.;
const HERO_FADE: f32 = 126.;
const BELOW_HERO: f32 = 570.;
/// Where the hero's Play and Details sit: this far above its flow, the same place for every item,
/// the words stacked up from them, so they don't move as the hero changes items; the progress bar
/// under them stays clear of *Continue Watching*.
const ACTIONS_ABOVE_FLOW: f32 = 80.;

/// How tall Spotlight's hero is in a window of `height`, how much of the page's flow it takes,
/// and where its buttons sit. All fields are in logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroSize {
    pub height: f32,
    pub flow: f32,
    pub actions: f32,
}

impl HeroSize {
    pub fn for_window(height: f32) -> Self {
        let flow = (height - BELOW_HERO).clamp(HERO_FLOW_MIN, HERO_FLOW_MAX);
        Self {
            height: flow + HERO_FADE,
            flow,
            actions: flow - ACTIONS_ABOVE_FLOW,
        }
    }
}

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
    use super::{BAR_SHOWN_W, HeroSize, TURN, next_frame};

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

    /// The hero gives the window's height over what goes under it, between its limits, and its
    /// buttons keep their place above its flow.
    #[test]
    fn the_hero_fits_the_window() {
        let at_900 = HeroSize::for_window(900.);
        assert_eq!(at_900.flow, 330.);
        assert_eq!(at_900.actions, 250.);
        assert_eq!(at_900.height, 456.);
        assert_eq!(HeroSize::for_window(1400.).flow, 394.);
        assert_eq!(HeroSize::for_window(600.).flow, 280.);
    }
}
