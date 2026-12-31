//! Seek-step choices shared by playback and Settings.

/// The seconds a seek key or skip button jumps, as Settings offers them.
pub const SEEK_STEPS: [u32; 4] = [5, 10, 15, 30];
/// The step used when the setting is absent or names an unsupported value.
pub const DEFAULT_SEEK_STEP: u32 = 10;

/// The configured seek step in seconds: one of [`SEEK_STEPS`], else the default.
pub fn seek_step_or_default(configured: Option<u32>) -> u32 {
    configured
        .filter(|seconds| SEEK_STEPS.contains(seconds))
        .unwrap_or(DEFAULT_SEEK_STEP)
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_SEEK_STEP, SEEK_STEPS, seek_step_or_default};

    #[test]
    fn seek_step_accepts_only_the_offered_choices() {
        assert!(SEEK_STEPS.contains(&DEFAULT_SEEK_STEP));
        for seconds in SEEK_STEPS {
            assert_eq!(seek_step_or_default(Some(seconds)), seconds);
        }
        assert_eq!(seek_step_or_default(None), DEFAULT_SEEK_STEP);
        assert_eq!(seek_step_or_default(Some(0)), DEFAULT_SEEK_STEP);
        assert_eq!(seek_step_or_default(Some(7)), DEFAULT_SEEK_STEP);
    }
}
