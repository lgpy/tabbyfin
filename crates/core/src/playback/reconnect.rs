//! Reconnect timing and end-of-stream classification shared by playback shells.

use std::time::Duration;

/// Waits before each reconnect attempt after a lost stream.
const RECONNECT_DELAYS: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];
/// An end of file this long before the duration is a dropped stream, not the end.
const EARLY_END: Duration = Duration::from_secs(10);

/// The delay before zero-based reconnect `attempt`, or `None` when retries are exhausted.
pub fn reconnect_delay(attempt: usize) -> Option<Duration> {
    RECONNECT_DELAYS.get(attempt).copied()
}

/// Whether the stream ended more than ten seconds before its known duration. An unknown
/// duration, or an end exactly ten seconds early, is not classified as a dropped stream.
pub fn is_early_end(position: Duration, duration: Option<Duration>) -> bool {
    duration.is_some_and(|duration| position + EARLY_END < duration)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{is_early_end, reconnect_delay};

    #[test]
    fn reconnect_delays_are_bounded_and_attempts_are_zero_based() {
        assert_eq!(reconnect_delay(0), Some(Duration::from_secs(2)));
        assert_eq!(reconnect_delay(1), Some(Duration::from_secs(5)));
        assert_eq!(reconnect_delay(2), Some(Duration::from_secs(10)));
        assert_eq!(reconnect_delay(3), None);
        assert_eq!(reconnect_delay(usize::MAX), None);
    }

    #[test]
    fn early_end_requires_a_known_duration_and_strictly_more_than_ten_seconds_missing() {
        assert!(!is_early_end(Duration::from_secs(90), None));
        assert!(!is_early_end(Duration::from_secs(90), Some(Duration::from_secs(100))));
        assert!(is_early_end(
            Duration::from_secs(90),
            Some(Duration::from_millis(100_001))
        ));
        assert!(!is_early_end(Duration::from_secs(100), Some(Duration::from_secs(50))));
        assert!(!is_early_end(Duration::ZERO, Some(Duration::from_secs(10))));
        assert!(is_early_end(Duration::ZERO, Some(Duration::from_millis(10_001))));
    }
}
