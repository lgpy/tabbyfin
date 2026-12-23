//! Playback adjustments shared by shells and engine adapters.

/// Tweaks from the player's settings menu. Speed and subtitle size carry over to the next
/// item; the delays belong to one item's files and reset when another item starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adjustments {
    /// 1.0 is normal.
    pub speed: f64,
    /// Seconds; positive shows subtitles later.
    pub subtitle_delay: f64,
    /// Seconds; positive plays the audio later.
    pub audio_delay: f64,
    /// 1.0 is the subtitles' own size.
    pub subtitle_scale: f64,
    /// Subtitle position in percent: 100 is the bottom, and less is higher up the picture.
    pub subtitle_position: u8,
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            speed: 1.,
            subtitle_delay: 0.,
            audio_delay: 0.,
            subtitle_scale: 1.,
            subtitle_position: Self::BOTTOM,
        }
    }
}

/// One press of a settings stepper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdjustmentStep {
    Down,
    Up,
    Reset,
}

impl Adjustments {
    pub const SPEEDS: [f64; 7] = [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];
    pub const DELAY_STEP: f64 = 0.1;
    pub const SCALE_STEP: f64 = 0.1;
    const MAX_DELAY: f64 = 30.;
    const SCALE_RANGE: (f64, f64) = (0.5, 3.);
    /// The bottom of the picture, where subtitles start. Lower values move them higher up.
    pub const BOTTOM: u8 = 100;
    pub const POSITION_STEP: u8 = 5;
    const POSITION_RANGE: (u8, u8) = (0, Self::BOTTOM);

    /// The next speed in [`Self::SPEEDS`] above (`up`) or below the current one.
    pub fn step_speed(self, up: bool) -> f64 {
        let (first, last) = (Self::SPEEDS[0], Self::SPEEDS[Self::SPEEDS.len() - 1]);
        if up {
            Self::SPEEDS
                .into_iter()
                .find(|&speed| speed > self.speed + 1e-6)
                .unwrap_or(last)
        } else {
            Self::SPEEDS
                .into_iter()
                .rev()
                .find(|&speed| speed < self.speed - 1e-6)
                .unwrap_or(first)
        }
    }

    /// Within the ranges the menu offers, rounded to its steps.
    pub fn clamped(self) -> Self {
        let tenths = |value: f64| (value * 10.).round() / 10.;
        Self {
            speed: self.speed.clamp(Self::SPEEDS[0], Self::SPEEDS[Self::SPEEDS.len() - 1]),
            subtitle_delay: tenths(self.subtitle_delay.clamp(-Self::MAX_DELAY, Self::MAX_DELAY)),
            audio_delay: tenths(self.audio_delay.clamp(-Self::MAX_DELAY, Self::MAX_DELAY)),
            subtitle_scale: tenths(self.subtitle_scale.clamp(Self::SCALE_RANGE.0, Self::SCALE_RANGE.1)),
            subtitle_position: self
                .subtitle_position
                .clamp(Self::POSITION_RANGE.0, Self::POSITION_RANGE.1),
        }
    }

    /// One step of the subtitles' delay: later when up, earlier when down, zero on reset.
    pub fn step_subtitle_delay(self, step: AdjustmentStep) -> Self {
        let subtitle_delay = match step {
            AdjustmentStep::Down => self.subtitle_delay - Self::DELAY_STEP,
            AdjustmentStep::Up => self.subtitle_delay + Self::DELAY_STEP,
            AdjustmentStep::Reset => 0.,
        };
        Self { subtitle_delay, ..self }
    }

    /// One step of the audio's delay: later when up, earlier when down, zero on reset.
    pub fn step_audio_delay(self, step: AdjustmentStep) -> Self {
        let audio_delay = match step {
            AdjustmentStep::Down => self.audio_delay - Self::DELAY_STEP,
            AdjustmentStep::Up => self.audio_delay + Self::DELAY_STEP,
            AdjustmentStep::Reset => 0.,
        };
        Self { audio_delay, ..self }
    }

    /// One step of the subtitles' size: larger when up, smaller when down, 100% on reset.
    pub fn step_subtitle_scale(self, step: AdjustmentStep) -> Self {
        let subtitle_scale = match step {
            AdjustmentStep::Down => self.subtitle_scale - Self::SCALE_STEP,
            AdjustmentStep::Up => self.subtitle_scale + Self::SCALE_STEP,
            AdjustmentStep::Reset => 1.,
        };
        Self { subtitle_scale, ..self }
    }

    /// One step of where the subtitles sit: down moves them lower, up lifts them, reset goes
    /// back to the bottom.
    pub fn step_subtitle_position(self, step: AdjustmentStep) -> Self {
        let subtitle_position = match step {
            AdjustmentStep::Down => self.subtitle_position.saturating_add(Self::POSITION_STEP),
            AdjustmentStep::Up => self.subtitle_position.saturating_sub(Self::POSITION_STEP),
            AdjustmentStep::Reset => Self::BOTTOM,
        };
        Self {
            subtitle_position,
            ..self
        }
    }

    /// For the next item: the same speed, subtitle size and position, no delays.
    pub fn for_next_item(self) -> Self {
        Self {
            speed: self.speed,
            subtitle_scale: self.subtitle_scale,
            subtitle_position: self.subtitle_position,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AdjustmentStep, Adjustments};

    #[test]
    fn speed_steps_through_the_menu() {
        let at = |speed| Adjustments {
            speed,
            ..Adjustments::default()
        };
        assert_eq!(at(1.).step_speed(true), 1.25);
        assert_eq!(at(1.).step_speed(false), 0.75);
        assert_eq!(at(2.).step_speed(true), 2.);
        assert_eq!(at(0.5).step_speed(false), 0.5);
        // From a speed between two steps (set some other way), to the neighbouring ones.
        assert_eq!(at(1.1).step_speed(true), 1.25);
        assert_eq!(at(1.1).step_speed(false), 1.);
    }

    #[test]
    fn adjustments_stay_in_range_and_on_their_steps() {
        let wild = Adjustments {
            speed: 9.,
            subtitle_delay: 0.1 + 0.2,
            audio_delay: -100.,
            subtitle_scale: 0.1,
            subtitle_position: 250,
        }
        .clamped();
        assert_eq!(wild.speed, 2.);
        assert_eq!(wild.subtitle_delay, 0.3);
        assert_eq!(wild.audio_delay, -30.);
        assert_eq!(wild.subtitle_scale, 0.5);
        assert_eq!(wild.subtitle_position, 100);
    }

    #[test]
    fn the_settings_steppers_move_and_reset_each_adjustment() {
        let start = Adjustments::default();
        let later = start.step_subtitle_delay(AdjustmentStep::Up);
        assert!((later.subtitle_delay - 0.1).abs() < 1e-9);
        assert_eq!(later.step_subtitle_delay(AdjustmentStep::Reset).subtitle_delay, 0.);
        let earlier = start.step_audio_delay(AdjustmentStep::Down);
        assert!((earlier.audio_delay + 0.1).abs() < 1e-9);
        let larger = start.step_subtitle_scale(AdjustmentStep::Up);
        assert!((larger.subtitle_scale - 1.1).abs() < 1e-9);
        assert_eq!(larger.step_subtitle_scale(AdjustmentStep::Reset).subtitle_scale, 1.);
        // Up lifts the subtitles (a smaller sub-pos), down lowers them, reset goes to the bottom.
        let lifted = start.step_subtitle_position(AdjustmentStep::Up);
        assert_eq!(lifted.subtitle_position, 95);
        assert_eq!(
            lifted.step_subtitle_position(AdjustmentStep::Down).subtitle_position,
            100
        );
        assert_eq!(
            lifted.step_subtitle_position(AdjustmentStep::Reset).subtitle_position,
            100
        );
    }

    #[test]
    fn the_next_item_keeps_speed_and_size_but_not_delays() {
        let next = Adjustments {
            speed: 1.5,
            subtitle_delay: 1.2,
            audio_delay: -0.3,
            subtitle_scale: 1.4,
            subtitle_position: 85,
        }
        .for_next_item();
        assert_eq!((next.speed, next.subtitle_scale), (1.5, 1.4));
        assert_eq!(next.subtitle_position, 85);
        assert_eq!((next.subtitle_delay, next.audio_delay), (0., 0.));
    }
}
