//! Reconnect timing and end-of-stream classification shared by playback shells.

use std::time::Duration;

use super::{LanguageOverrides, PlayOptions, SubtitleChoice};

/// Waits before each reconnect attempt after a lost stream.
const RECONNECT_DELAYS: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];
/// An end of file this long before the duration is a dropped stream, not the end.
const EARLY_END: Duration = Duration::from_secs(10);

/// The delay before zero-based reconnect `attempt`, or `None` when retries are exhausted.
pub fn reconnect_delay(attempt: usize) -> Option<Duration> {
    RECONNECT_DELAYS.get(attempt).copied()
}

/// What a shell does after a lost stream, without changing the wire outcome it reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostDisposition {
    Reconnect(Duration),
    GiveUp,
}

impl LostDisposition {
    /// A reconnect continues the playthrough; giving up lets the shell settle its end timer.
    pub fn keeps_end_timer(self) -> bool {
        matches!(self, Self::Reconnect(_))
    }
}

/// Group members never reconnect locally. A solo session retries while `attempt` has a delay;
/// once retries are exhausted it gives up and leaves final reporting to the shell.
pub fn lost_disposition(in_group: bool, attempt: usize) -> LostDisposition {
    match reconnect_delay(attempt) {
        Some(delay) if !in_group => LostDisposition::Reconnect(delay),
        _ => LostDisposition::GiveUp,
    }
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

/// Settles a classified end with the shell's user-stop mark. A user stop turns a finish or lost
/// stream into `Stopped`, preventing reconnect and autoplay; failures and every unmarked outcome
/// are returned unchanged, including a lost stream's position and crash flag.
pub fn settle_session_outcome(outcome: SessionOutcome, stopped: bool) -> SessionOutcome {
    match (outcome, stopped) {
        (SessionOutcome::Finished | SessionOutcome::Lost { .. }, true) => SessionOutcome::Stopped,
        (outcome, _) => outcome,
    }
}

/// The version and track choices a dying session had when its stream was lost.
#[derive(Debug, Clone)]
pub struct ReconnectTracks {
    pub media_source_id: String,
    pub audio_stream_index: Option<i32>,
    pub subtitle: SubtitleChoice,
    pub language_overrides: LanguageOverrides,
}

/// What a reconnect plays: from `position`, on the version and tracks in `last`. A track switched
/// during playback (direct play only sends a command) is absent from the options the session
/// started with. Without a new audio index, the started option stands; subtitle and automatic
/// language choices always come from the last session when it exists.
pub fn reconnect_options(options: PlayOptions, position: Duration, last: Option<ReconnectTracks>) -> PlayOptions {
    let mut options = PlayOptions {
        start: Some(position),
        resumed: false,
        ..options
    };
    if let Some(last) = last {
        options.media_source_id = Some(last.media_source_id);
        options.audio_stream_index = last.audio_stream_index.or(options.audio_stream_index);
        options.subtitle = last.subtitle;
        options.language_overrides = last.language_overrides;
    }
    options
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        LanguageOverrides, LostDisposition, PlayOptions, ReconnectTracks, SessionEndFacts, SessionOutcome,
        SubtitleChoice, classify_session_end, is_early_end, lost_disposition, reconnect_delay, reconnect_options,
        settle_session_outcome,
    };

    #[test]
    fn reconnect_delays_are_bounded_and_attempts_are_zero_based() {
        assert_eq!(reconnect_delay(0), Some(Duration::from_secs(2)));
        assert_eq!(reconnect_delay(1), Some(Duration::from_secs(5)));
        assert_eq!(reconnect_delay(2), Some(Duration::from_secs(10)));
        assert_eq!(reconnect_delay(3), None);
        assert_eq!(reconnect_delay(usize::MAX), None);
    }

    #[test]
    fn lost_streams_retry_only_solo_sessions_with_attempts_left() {
        for (attempt, seconds) in [(0, 2), (1, 5), (2, 10)] {
            assert_eq!(
                lost_disposition(false, attempt),
                LostDisposition::Reconnect(Duration::from_secs(seconds))
            );
        }
        for attempt in [3, usize::MAX] {
            assert_eq!(lost_disposition(false, attempt), LostDisposition::GiveUp);
        }
        assert_eq!(lost_disposition(true, 0), LostDisposition::GiveUp);
    }

    #[test]
    fn only_a_reconnect_keeps_the_end_timer() {
        assert!(lost_disposition(false, 0).keeps_end_timer());
        assert!(!lost_disposition(false, 3).keeps_end_timer());
        assert!(!lost_disposition(true, 0).keeps_end_timer());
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

    #[test]
    fn a_user_stop_overrides_only_finished_and_lost_outcomes() {
        let lost = SessionOutcome::Lost {
            position: Duration::from_secs(90),
            crashed: true,
        };
        assert_eq!(
            settle_session_outcome(SessionOutcome::Finished, true),
            SessionOutcome::Stopped
        );
        assert_eq!(settle_session_outcome(lost, true), SessionOutcome::Stopped);
        assert_eq!(
            settle_session_outcome(SessionOutcome::Stopped, true),
            SessionOutcome::Stopped
        );
        assert_eq!(
            settle_session_outcome(SessionOutcome::Failed, true),
            SessionOutcome::Failed
        );
    }

    #[test]
    fn without_a_user_stop_every_outcome_is_unchanged() {
        for outcome in [
            SessionOutcome::Finished,
            SessionOutcome::Stopped,
            SessionOutcome::Lost {
                position: Duration::from_secs(90),
                crashed: true,
            },
            SessionOutcome::Failed,
        ] {
            assert_eq!(settle_session_outcome(outcome, false), outcome);
        }
    }

    #[test]
    fn a_reconnect_uses_the_sessions_current_tracks_and_resets_resume() {
        let options = reconnect_options(
            PlayOptions {
                start: Some(Duration::ZERO),
                resumed: true,
                media_source_id: Some("old".into()),
                audio_stream_index: Some(2),
                subtitle: SubtitleChoice::Off,
                language_overrides: LanguageOverrides {
                    audio: true,
                    subtitle: false,
                },
                continues: true,
                ..PlayOptions::default()
            },
            Duration::from_secs(90),
            Some(ReconnectTracks {
                media_source_id: "new".into(),
                audio_stream_index: Some(3),
                subtitle: SubtitleChoice::Stream(4),
                language_overrides: LanguageOverrides {
                    audio: false,
                    subtitle: true,
                },
            }),
        );
        assert_eq!(options.start, Some(Duration::from_secs(90)));
        assert!(!options.resumed);
        assert_eq!(options.media_source_id.as_deref(), Some("new"));
        assert_eq!(options.audio_stream_index, Some(3));
        assert_eq!(options.subtitle, SubtitleChoice::Stream(4));
        assert!(!options.language_overrides.audio);
        assert!(options.language_overrides.subtitle);
        assert!(options.continues, "unrelated playthrough choices are preserved");
    }

    #[test]
    fn a_reconnect_without_a_new_audio_index_keeps_the_started_choice() {
        let started = PlayOptions {
            resumed: true,
            media_source_id: Some("old".into()),
            audio_stream_index: Some(2),
            subtitle: SubtitleChoice::Off,
            ..PlayOptions::default()
        };
        let without_state = reconnect_options(started.clone(), Duration::from_secs(30), None);
        assert_eq!(without_state.start, Some(Duration::from_secs(30)));
        assert!(!without_state.resumed);
        assert_eq!(without_state.media_source_id.as_deref(), Some("old"));
        assert_eq!(without_state.audio_stream_index, Some(2));
        assert_eq!(without_state.subtitle, SubtitleChoice::Off);

        let fallback = reconnect_options(
            started,
            Duration::from_secs(60),
            Some(ReconnectTracks {
                media_source_id: "new".into(),
                audio_stream_index: None,
                subtitle: SubtitleChoice::Auto,
                language_overrides: LanguageOverrides::default(),
            }),
        );
        assert_eq!(fallback.media_source_id.as_deref(), Some("new"));
        assert_eq!(fallback.audio_stream_index, Some(2));
        assert_eq!(fallback.subtitle, SubtitleChoice::Auto);
    }
}
