//! Short reporting quiet window after a frame step.

use std::time::Duration;

use tokio::time::Instant;

use super::PlaybackEvent;

/// How long after a frame step the pause and seek it causes go unreported.
const FRAME_STEP_QUIET: Duration = Duration::from_millis(600);

/// Suppresses the pause/seek echo of a frame step without hiding the user's own next command.
#[derive(Debug, Default)]
pub struct StepQuiet {
    until: Option<Instant>,
}

impl StepQuiet {
    /// Starts the quiet window for a frame step.
    pub fn frame_step(&mut self, now: Instant) {
        self.until = Some(now + FRAME_STEP_QUIET);
    }

    /// Ends the quiet window for an explicit user pause, unpause, or seek.
    pub fn cancel(&mut self) {
        self.until = None;
    }

    /// Whether `event` is the echo of a frame step, which isn't reported.
    pub fn hushes(&self, event: &PlaybackEvent, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until) && matches!(event, PlaybackEvent::Paused(_) | PlaybackEvent::Seeked)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;

    use super::StepQuiet;
    use crate::playback::PlaybackEvent;

    #[test]
    fn frame_step_hushes_only_pause_and_seek_until_the_deadline() {
        let now = Instant::now();
        let later = |millis| now + Duration::from_millis(millis);
        let (pause, seek) = (PlaybackEvent::Paused(false), PlaybackEvent::Seeked);
        let mut quiet = StepQuiet::default();
        assert!(!quiet.hushes(&pause, now));

        quiet.frame_step(now);
        assert!(quiet.hushes(&pause, later(100)));
        assert!(quiet.hushes(&seek, later(100)));
        assert!(!quiet.hushes(&PlaybackEvent::Muted(true), later(100)));
        assert!(!quiet.hushes(&pause, later(700)));

        quiet.cancel();
        assert!(!quiet.hushes(&pause, later(100)));
        assert!(!quiet.hushes(&seek, later(100)));
    }
}
