//! Sleep-timer choices and their playback-end transitions.
//!
//! The shell owns when a timer is offered, due-time pausing, and SyncPlay policy. These transitions
//! decide only what a playthrough's end does to the stored timer; the timer is not persisted.

use std::time::Instant;

/// Pauses playback after a while, or holds autoplay when the item ends. Not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SleepTimer {
    /// Pauses at this time.
    In(Instant),
    /// Nothing plays after the end of the item with this id, however many sessions it takes to
    /// get there (a reconnect, another audio track on a transcode).
    EndOfItem(String),
}

/// Holds what comes after the end of `item_id` only for a matching end-of-item timer, spending it.
/// Another item or a timed timer keeps its state, and a spent timer cannot hold a second ending.
pub fn hold_after_end(sleep: &mut Option<SleepTimer>, item_id: &str) -> bool {
    let held = matches!(sleep, Some(SleepTimer::EndOfItem(id)) if id == item_id);
    if held {
        *sleep = None;
    }
    held
}

/// Drops an end-of-item timer when its playthrough ends or stops. A timed timer and `None` are
/// left unchanged.
pub fn drop_end_timer(sleep: &mut Option<SleepTimer>) {
    if matches!(sleep, Some(SleepTimer::EndOfItem(_))) {
        *sleep = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{SleepTimer, drop_end_timer, hold_after_end};

    #[test]
    fn an_end_hold_spends_only_the_matching_end_of_item_timer() {
        let mut sleep = Some(SleepTimer::EndOfItem("a".into()));
        assert!(hold_after_end(&mut sleep, "a"));
        assert_eq!(sleep, None);
        assert!(!hold_after_end(&mut sleep, "a"), "a spent timer holds nothing twice");

        let mut sleep = Some(SleepTimer::EndOfItem("a".into()));
        assert!(!hold_after_end(&mut sleep, "b"));
        assert_eq!(sleep, Some(SleepTimer::EndOfItem("a".into())));

        let due = Instant::now() + Duration::from_secs(60);
        let mut sleep = Some(SleepTimer::In(due));
        assert!(!hold_after_end(&mut sleep, "a"));
        assert_eq!(sleep, Some(SleepTimer::In(due)));
    }

    #[test]
    fn dropping_an_end_timer_preserves_timed_and_empty_states() {
        let mut sleep = Some(SleepTimer::EndOfItem("a".into()));
        drop_end_timer(&mut sleep);
        assert_eq!(sleep, None);

        let due = Instant::now() + Duration::from_secs(60);
        let mut sleep = Some(SleepTimer::In(due));
        drop_end_timer(&mut sleep);
        assert_eq!(sleep, Some(SleepTimer::In(due)));

        let mut sleep = None;
        drop_end_timer(&mut sleep);
        assert_eq!(sleep, None);
    }
}
