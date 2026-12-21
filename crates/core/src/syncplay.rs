//! SyncPlay timing and queue policy shared by playback shells.
//!
//! Server-clock estimation, command scheduling, queue state, and engine commands stay at the
//! shell edge. This module owns only the pure drift, unpause, and queue-navigation decisions.

use std::time::Duration;

use jellyfin::{PlayQueue, QueueItem, RepeatMode};

/// Off by more than this, a member seeks to the group's position before unpausing.
const SEEK_THRESHOLD: Duration = Duration::from_millis(400);
/// When drift starts adjusting the speed, when it seeks instead, the largest speed change, and
/// how fast drift is corrected (speed change per second of drift).
const DRIFT_TOLERANCE: f64 = 0.08;
const DRIFT_SEEK: f64 = 1.5;
const MAX_SPEED_CHANGE: f64 = 0.05;
const SPEED_PER_DRIFT: f64 = 0.25;

/// What drift correction does about `drift` seconds (positive: ahead of the group).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Correction {
    /// Play at this speed (1.0 when close enough).
    Speed(f64),
    /// Too far off to catch up: seek to the group's position.
    Seek,
}

pub fn correction(drift: f64) -> Correction {
    if drift.abs() > DRIFT_SEEK {
        Correction::Seek
    } else if drift.abs() > DRIFT_TOLERANCE {
        Correction::Speed(1. - (drift * SPEED_PER_DRIFT).clamp(-MAX_SPEED_CHANGE, MAX_SPEED_CHANGE))
    } else {
        Correction::Speed(1.)
    }
}

/// How to carry out an `Unpause`, from the local position, the group's position and how far
/// ahead (`Ok`) or late (`Err`) the command's time is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnpausePlan {
    /// Seek here first.
    pub seek: Option<Duration>,
    /// Unpause at the command's time this far ahead; `None`: now, it's late.
    pub after: Option<Duration>,
    /// The group's position as playback starts.
    pub from: Duration,
}

pub fn plan_unpause(local: Duration, position: Duration, delay: Result<Duration, Duration>) -> UnpausePlan {
    let off = |target: Duration| local.abs_diff(target) > SEEK_THRESHOLD;
    match delay {
        // Wait at the group's position, then start exactly at `when`.
        Ok(ahead) => UnpausePlan {
            seek: off(position).then_some(position),
            after: Some(ahead),
            from: position,
        },
        // Late: catch up by however late this is.
        Err(late) => {
            let target = position + late;
            UnpausePlan {
                seek: off(target).then_some(target),
                after: None,
                from: target,
            }
        }
    }
}

/// The entry a skip from `from` (a playlist item id) goes to: the one after it, or before it
/// with `!forward`. The ends have none, except on repeat all, where the server wraps round
/// (unless the queue has the one entry, which would only load again).
///
/// On repeat one a forward skip goes to `from` itself, at any position: the server's next-item
/// request doesn't move the queue then, it announces the same entry again with reason
/// `NextItem` and has every member load it again (from Jellyfin's source as remembered, not
/// checked against a server). So the Next button is there, and restarts the entry for the group.
/// Going back plays the entry before directly, which doesn't depend on the repeat mode.
pub fn skip_target<'a>(queue: &'a PlayQueue, from: &str, forward: bool) -> Option<&'a QueueItem> {
    let index = queue.playlist.iter().position(|entry| entry.playlist_item_id == from)?;
    if forward && queue.repeat_mode == RepeatMode::RepeatOne {
        return queue.playlist.get(index);
    }
    let last = queue.playlist.len() - 1;
    let wraps = queue.repeat_mode == RepeatMode::RepeatAll;
    let target = match (forward, index) {
        (true, index) if index < last => index + 1,
        (false, index) if index > 0 => index - 1,
        (true, _) if wraps => 0,
        (false, _) if wraps => last,
        _ => return None,
    };
    queue
        .playlist
        .get(target)
        .filter(|entry| entry.playlist_item_id != from)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::{PlayQueue, QueueItem, RepeatMode};

    use super::{Correction, UnpausePlan, correction, plan_unpause, skip_target};

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn small_drift_is_left_alone() {
        assert_eq!(correction(0.05), Correction::Speed(1.));
        assert_eq!(correction(-0.08), Correction::Speed(1.));
    }

    #[test]
    fn drift_is_evened_out_by_speed_up_to_five_percent() {
        // Ahead plays slower, behind faster, by a quarter of the drift per second.
        assert_eq!(correction(0.1), Correction::Speed(1. - 0.025));
        assert_eq!(correction(-0.1), Correction::Speed(1. + 0.025));
        assert_eq!(correction(0.8), Correction::Speed(0.95));
        assert_eq!(correction(-1.5), Correction::Speed(1.05));
    }

    #[test]
    fn large_drift_seeks() {
        assert_eq!(correction(1.6), Correction::Seek);
        assert_eq!(correction(-3.), Correction::Seek);
    }

    #[test]
    fn an_unpause_ahead_waits_at_the_groups_position() {
        // Close enough: no seek.
        let plan = plan_unpause(secs(10.2), secs(10.), Ok(secs(0.5)));
        assert_eq!(
            plan,
            UnpausePlan {
                seek: None,
                after: Some(secs(0.5)),
                from: secs(10.)
            }
        );
        // Further off than 0.4 s: seek there first.
        let plan = plan_unpause(secs(12.), secs(10.), Ok(secs(0.5)));
        assert_eq!(plan.seek, Some(secs(10.)));
        assert_eq!(plan.after, Some(secs(0.5)));
    }

    #[test]
    fn a_late_unpause_catches_up_by_the_lateness() {
        let plan = plan_unpause(secs(10.), secs(10.), Err(secs(1.)));
        assert_eq!(
            plan,
            UnpausePlan {
                seek: Some(secs(11.)),
                after: None,
                from: secs(11.)
            }
        );
        // A little late: start now without seeking, on the group's timeline.
        let plan = plan_unpause(secs(10.), secs(10.), Err(secs(0.1)));
        assert_eq!(plan.seek, None);
        assert_eq!(plan.from, secs(10.1));
    }

    fn queue_of(entries: &[&str], repeat: RepeatMode) -> PlayQueue {
        PlayQueue {
            reason: "NewPlaylist".into(),
            playlist: entries
                .iter()
                .map(|id| QueueItem {
                    item_id: format!("item-{id}"),
                    playlist_item_id: (*id).into(),
                })
                .collect(),
            playing_item_index: 0,
            start_position_ticks: Default::default(),
            is_playing: true,
            shuffle_mode: Default::default(),
            repeat_mode: repeat,
        }
    }

    fn target<'a>(queue: &'a PlayQueue, from: &str, forward: bool) -> Option<&'a str> {
        skip_target(queue, from, forward).map(|entry| entry.playlist_item_id.as_str())
    }

    #[test]
    fn next_and_previous_move_along_the_groups_queue() {
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatNone);
        assert_eq!(target(&queue, "b", true), Some("c"));
        assert_eq!(target(&queue, "b", false), Some("a"));
        assert_eq!(target(&queue, "a", true), Some("b"));
    }

    #[test]
    fn next_and_previous_at_the_ends_of_the_queue_send_nothing() {
        // A next at the last entry would make the server stop the group.
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatNone);
        assert_eq!(target(&queue, "c", true), None);
        assert_eq!(target(&queue, "a", false), None);
        // Repeat one doesn't go back past the first entry either.
        let queue = queue_of(&["a", "b"], RepeatMode::RepeatOne);
        assert_eq!(target(&queue, "a", false), None);
        // A film alone in the queue has nothing to skip to.
        let queue = queue_of(&["a"], RepeatMode::RepeatNone);
        assert_eq!(target(&queue, "a", true), None);
        assert_eq!(target(&queue, "a", false), None);
    }

    #[test]
    fn on_repeat_one_next_restarts_the_entry_as_the_server_does() {
        // The server doesn't move on repeat one: it announces the same entry again, whether it
        // is in the middle of the queue, the last, or alone.
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatOne);
        assert_eq!(target(&queue, "b", true), Some("b"));
        assert_eq!(target(&queue, "c", true), Some("c"));
        // Going back plays the entry before directly.
        assert_eq!(target(&queue, "b", false), Some("a"));
        let queue = queue_of(&["a"], RepeatMode::RepeatOne);
        assert_eq!(target(&queue, "a", true), Some("a"));
    }

    #[test]
    fn repeat_all_wraps_round_unless_the_queue_is_one_entry() {
        let queue = queue_of(&["a", "b", "c"], RepeatMode::RepeatAll);
        assert_eq!(target(&queue, "c", true), Some("a"));
        assert_eq!(target(&queue, "a", false), Some("c"));
        let queue = queue_of(&["a"], RepeatMode::RepeatAll);
        assert_eq!(target(&queue, "a", true), None);
    }

    #[test]
    fn a_skip_from_an_entry_not_in_the_queue_goes_nowhere() {
        let queue = queue_of(&["a", "b"], RepeatMode::RepeatAll);
        assert_eq!(target(&queue, "gone", true), None);
        assert_eq!(target(&queue_of(&[], RepeatMode::RepeatNone), "a", true), None);
    }
}
