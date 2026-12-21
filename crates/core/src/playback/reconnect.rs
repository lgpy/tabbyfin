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

/// The facts a shell has when its engine event loop exits. Error text and localization stay at
/// the shell edge; `failed` records only that an error exists, and `crashed` distinguishes a
/// player-host crash when the outcome is lost.
#[derive(Debug, Clone, Copy)]
pub struct SessionEndFacts {
    pub position: Duration,
    pub duration: Option<Duration>,
    pub started: bool,
    pub stopping: bool,
    pub finished: bool,
    pub failed: bool,
    pub crashed: bool,
}

/// How a session's engine loop counts, independent of any UI or server error representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOutcome {
    Finished,
    Stopped,
    Lost { position: Duration, crashed: bool },
    Failed,
}

/// Classifies the end without changing the shell's quit-and-drain loop. A failure is reconnectable
/// only after playback started, while not stopping, and early enough to be a dropped stream. A
/// clean early EOF is also lost; any other clean EOF finishes, and an EOF that never arrived stops.
pub fn classify_session_end(facts: SessionEndFacts) -> SessionOutcome {
    let ended_early = is_early_end(facts.position, facts.duration);
    if facts.failed {
        if facts.started && !facts.stopping && ended_early {
            SessionOutcome::Lost {
                position: facts.position,
                crashed: facts.crashed,
            }
        } else {
            SessionOutcome::Failed
        }
    } else if facts.finished && ended_early {
        SessionOutcome::Lost {
            position: facts.position,
            crashed: false,
        }
    } else if facts.finished {
        SessionOutcome::Finished
    } else {
        SessionOutcome::Stopped
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{SessionEndFacts, SessionOutcome, classify_session_end, is_early_end, reconnect_delay};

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

    fn end_facts() -> SessionEndFacts {
        SessionEndFacts {
            position: Duration::from_secs(90),
            duration: Some(Duration::from_millis(100_001)),
            started: true,
            stopping: false,
            finished: false,
            failed: true,
            crashed: true,
        }
    }

    #[test]
    fn a_failure_is_lost_only_while_started_running_and_early() {
        assert_eq!(
            classify_session_end(end_facts()),
            SessionOutcome::Lost {
                position: Duration::from_secs(90),
                crashed: true,
            }
        );
        for facts in [
            SessionEndFacts {
                started: false,
                ..end_facts()
            },
            SessionEndFacts {
                stopping: true,
                ..end_facts()
            },
            SessionEndFacts {
                duration: None,
                ..end_facts()
            },
            SessionEndFacts {
                finished: true,
                duration: Some(Duration::from_secs(100)),
                ..end_facts()
            },
        ] {
            assert_eq!(classify_session_end(facts), SessionOutcome::Failed, "{facts:?}");
        }
    }

    #[test]
    fn a_clean_end_distinguishes_finished_early_lost_and_stopped() {
        let clean = SessionEndFacts {
            failed: false,
            crashed: false,
            finished: true,
            ..end_facts()
        };
        assert_eq!(
            classify_session_end(clean),
            SessionOutcome::Lost {
                position: Duration::from_secs(90),
                crashed: false,
            }
        );
        assert_eq!(
            classify_session_end(SessionEndFacts {
                duration: Some(Duration::from_secs(100)),
                ..clean
            }),
            SessionOutcome::Finished,
            "exactly ten seconds early is not a dropped stream"
        );
        assert_eq!(
            classify_session_end(SessionEndFacts {
                finished: false,
                ..clean
            }),
            SessionOutcome::Stopped
        );
    }
}
