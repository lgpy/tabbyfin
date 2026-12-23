//! UI-independent session-websocket policies. Shells own socket I/O and wakeups; this module
//! decides when bursts of server changes should cause one refresh.

use std::time::{Duration, Instant};

/// Batches the bursts of `UserDataChanged` (one per item, e.g. marking a season watched).
const COALESCE: Duration = Duration::from_millis(500);

/// What a shell should do after checking a [`Refresh`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshDecision {
    /// No refresh should run now: there is no burst, or a due burst was dropped during playback.
    /// A pending burst returns `Wait` instead.
    Idle,
    /// The burst is still pending; wake after this long to check it again.
    Wait(Duration),
    /// Refresh once now. The burst has ended.
    Refresh,
}

/// The burst rule for `UserDataChanged`: one refresh per burst, `COALESCE` after its first
/// message, and none while playback is active (a session changes the resume point itself; pages
/// refresh when it ends, which bumps `user_data` too).
#[derive(Debug)]
pub struct Refresh {
    /// How long after the first message of a burst the refresh is due.
    after: Duration,
    due_at: Option<Instant>,
}

impl Default for Refresh {
    fn default() -> Self {
        Self::after(COALESCE)
    }
}

impl Refresh {
    /// Uses a custom coalescing window instead of the default 500 ms.
    pub fn after(after: Duration) -> Self {
        Self { after, due_at: None }
    }

    /// A change from the server: the first of a burst starts the window, the others join it.
    pub fn note(&mut self, now: Instant) {
        if self.due_at.is_none() {
            self.due_at = Some(now + self.after);
        }
    }

    /// Whether a burst is waiting for its deadline.
    pub fn is_pending(&self) -> bool {
        self.due_at.is_some()
    }

    /// Decides whether a refresh is due now, which also ends the burst. One that comes due during
    /// playback is dropped rather than postponed. A pending burst returns its remaining wait
    /// without ending, so the shell can schedule its own wakeup.
    pub fn due(&mut self, now: Instant, playing: bool) -> RefreshDecision {
        let Some(due) = self.due_at else {
            return RefreshDecision::Idle;
        };
        match due.checked_duration_since(now) {
            Some(remaining) if !remaining.is_zero() => RefreshDecision::Wait(remaining),
            _ => {
                self.due_at = None;
                if playing {
                    RefreshDecision::Idle
                } else {
                    RefreshDecision::Refresh
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Refresh, RefreshDecision};

    #[test]
    fn a_burst_refreshes_once_and_not_during_playback() {
        let start = Instant::now();
        let after = Duration::from_millis(10);
        let mut refresh = Refresh::after(after);
        assert_eq!(refresh.due(start, false), RefreshDecision::Idle);
        refresh.note(start);
        assert!(refresh.is_pending(), "the first message starts the burst");
        refresh.note(start + Duration::from_millis(1));
        refresh.note(start + Duration::from_millis(2));
        assert!(refresh.is_pending(), "later messages join the pending refresh");
        assert_eq!(
            refresh.due(start + Duration::from_millis(3), false),
            RefreshDecision::Wait(Duration::from_millis(7))
        );
        assert!(refresh.is_pending(), "waiting does not end the burst");
        assert_eq!(
            refresh.due(start + after, false),
            RefreshDecision::Refresh,
            "later messages did not extend the first message's deadline"
        );
        assert!(!refresh.is_pending());
        assert_eq!(
            refresh.due(start + after, false),
            RefreshDecision::Idle,
            "and only once"
        );

        refresh.note(start + after);
        assert_eq!(
            refresh.due(start + after * 2, true),
            RefreshDecision::Idle,
            "playback changes the resume point itself"
        );
        assert!(!refresh.is_pending(), "a due refresh during playback is dropped");
    }

    #[test]
    fn a_change_after_a_dropped_refresh_starts_a_new_burst() {
        let start = Instant::now();
        let after = Duration::from_millis(10);
        let mut refresh = Refresh::after(after);
        refresh.note(start);
        assert_eq!(refresh.due(start + after, true), RefreshDecision::Idle);

        let next = start + after + Duration::from_millis(1);
        refresh.note(next);
        assert!(refresh.is_pending());
        assert_eq!(refresh.due(next + after, false), RefreshDecision::Refresh);
        assert!(!refresh.is_pending());
    }
}
