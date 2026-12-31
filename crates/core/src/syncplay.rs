//! SyncPlay timing, queue, and playback policy shared by playback shells.
//!
//! Server-clock estimation, command scheduling, queue state, and engine commands stay at the
//! shell edge. This module owns only the pure drift, unpause, Ready, queue, and stop/resume decisions.

use std::{collections::HashMap, time::Duration};

use jellyfin::{Command, CommandKind, PlayQueue, QueueItem, RepeatMode};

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

/// The group's and local player's positions compared at one instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriftSample {
    /// The group's position now; seek here when [`Correction::Seek`] is returned.
    pub expected: Duration,
    /// Local minus group position in seconds; positive means the local player is ahead.
    pub drift: f64,
}

/// Extrapolates both timelines to now. `anchor` and `local` are the last group and player
/// positions, with `anchor_elapsed` and `local_elapsed` time since those reports. The local
/// elapsed time is scaled by the current `speed`, which must be finite and non-negative as
/// required by [`Duration::mul_f64`].
pub fn sample_drift(
    anchor: Duration,
    anchor_elapsed: Duration,
    local: Duration,
    local_elapsed: Duration,
    speed: f64,
) -> DriftSample {
    let expected = anchor + anchor_elapsed;
    let local = local + local_elapsed.mul_f64(speed);
    DriftSample {
        expected,
        drift: local.as_secs_f64() - expected.as_secs_f64(),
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

/// The restart count to report `Ready` for: a report must be due, and the player must have
/// finished a load or seek newer than the last one seen. A still-loading player and restarts
/// already seen do not count.
pub fn ready_restart(due: bool, seen: u64, restarts: u64, loading: bool) -> Option<u64> {
    (due && !loading && restarts > seen).then_some(restarts)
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

/// Whether the failure to load or play the queue entry `failed` is this member's to leave the
/// group over: it is the entry loaded here. One the group has moved past doesn't count, its
/// successor is what the server waits on.
pub fn failure_holds_group_up(loaded: Option<&str>, failed: &str) -> bool {
    loaded == Some(failed)
}

/// Whether a queue update with this `reason` says "play the current entry now", as opposed to
/// editing the queue around it (`RemoveItems`, `MoveItem`, `Queue`, `QueueNext`, `RepeatMode`,
/// `ShuffleMode`). `NextItem` counts even when the entry is the same one (repeat one, or a
/// queue of one on repeat all): the server re-announces it and marks every member buffering.
fn starts_playback(reason: &str) -> bool {
    matches!(reason, "NewPlaylist" | "SetCurrentItem" | "NextItem" | "PreviousItem")
}

/// Whether a queue update loads its current entry `current` here, from the entry the group last
/// had as current (`last`), the one loaded, and the update's `reason`. An update that says "play
/// the current entry now" does, even when that entry is the one loaded: the server has the group
/// waiting for every member's `Ready` (repeat one's next item, a click on the playing entry), so
/// a member that stayed put would hold everyone up. Otherwise it is a queue edit, which brings
/// nothing back: not merely because nothing is loaded, since that's also so after a stop, when
/// the server keeps the queue and the same current entry, and a shuffle toggle or an added entry
/// must not bring the finished item back; only a new current entry loads.
pub fn should_load(last: Option<&str>, loaded: Option<&str>, reason: &str, current: &str) -> bool {
    starts_playback(reason) || (loaded != Some(current) && last != Some(current))
}

/// The queue entry a `Seek` or `Unpause` resumes after the group's `Stop`.
///
/// The member must have been stopped with nothing loaded since, and the command must name both
/// the group's current entry and an entry still in `queue`. This member's own item ending also
/// clears `loaded`, but leaves `stopped` false: others may still be watching, so their commands
/// must not reopen the item here.
pub fn resume_target<'a>(
    queue: Option<&'a PlayQueue>,
    stopped: bool,
    loaded: Option<&str>,
    current: Option<&str>,
    command: &Command,
) -> Option<&'a QueueItem> {
    if !stopped
        || loaded.is_some()
        || current != Some(command.playlist_item_id.as_str())
        || !matches!(command.kind, CommandKind::Seek | CommandKind::Unpause)
    {
        return None;
    }
    queue?
        .playlist
        .iter()
        .find(|entry| entry.playlist_item_id == command.playlist_item_id)
}

/// Item IDs whose names are not already keys in `names`, sorted and without duplicates.
pub fn missing_item_ids<V>(queue: &PlayQueue, names: &HashMap<String, V>) -> Vec<String> {
    let mut ids: Vec<String> = queue
        .playlist
        .iter()
        .map(|entry| entry.item_id.clone())
        .filter(|id| !names.contains_key(id))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{Duration, SystemTime};

    use jellyfin::{Command, CommandKind, PlayQueue, QueueItem, RepeatMode, Ticks};

    use super::{
        Correction, UnpausePlan, correction, failure_holds_group_up, missing_item_ids, plan_unpause, ready_restart,
        resume_target, sample_drift, should_load, skip_target,
    };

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
    fn drift_sample_extrapolates_both_positions_to_now() {
        let aligned = sample_drift(secs(10.), secs(2.), secs(12.), secs(0.), 1.);
        assert_eq!(aligned.expected, secs(12.));
        assert_eq!(aligned.drift, 0.);

        // Two seconds at 1.05 puts the local player 1.1 seconds ahead of the group.
        let ahead = sample_drift(secs(10.), secs(2.), secs(11.), secs(2.), 1.05);
        assert_eq!(ahead.expected, secs(12.));
        assert!((ahead.drift - 1.1).abs() < 1e-12);

        // One second at 0.95 leaves the local player 0.05 seconds behind.
        let behind = sample_drift(secs(10.), secs(2.), secs(11.), secs(1.), 0.95);
        assert_eq!(behind.expected, secs(12.));
        assert!((behind.drift + 0.05).abs() < 1e-12);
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

    #[test]
    fn ready_waits_for_a_due_newer_finished_restart() {
        assert_eq!(ready_restart(false, 1, 2, false), None, "not due");
        assert_eq!(ready_restart(true, 1, 1, false), None, "already seen");
        assert_eq!(ready_restart(true, 2, 1, false), None, "older than the one seen");
        assert_eq!(ready_restart(true, 1, 2, true), None, "still loading");
        assert_eq!(ready_restart(true, 0, 0, false), None, "no restart");
        assert_eq!(ready_restart(true, 1, 2, false), Some(2));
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

    fn command(kind: CommandKind, entry: &str) -> Command {
        Command {
            kind,
            playlist_item_id: entry.into(),
            when: SystemTime::UNIX_EPOCH,
            position: Ticks::default(),
        }
    }

    fn resumed<'a>(
        queue: &'a PlayQueue,
        stopped: bool,
        loaded: Option<&str>,
        current: Option<&str>,
        kind: CommandKind,
        entry: &str,
    ) -> Option<&'a str> {
        let command = command(kind, entry);
        resume_target(Some(queue), stopped, loaded, current, &command).map(|entry| entry.playlist_item_id.as_str())
    }

    fn target<'a>(queue: &'a PlayQueue, from: &str, forward: bool) -> Option<&'a str> {
        skip_target(queue, from, forward).map(|entry| entry.playlist_item_id.as_str())
    }

    #[test]
    fn missing_names_are_sorted_deduplicated_and_exclude_cached_ids() {
        let mut queue = queue_of(&["1", "2", "3", "4", "5"], RepeatMode::RepeatNone);
        for (entry, id) in queue.playlist.iter_mut().zip(["b", "a", "b", "c", "a"]) {
            entry.item_id = id.into();
        }

        // The cached value's type is irrelevant.
        let known = HashMap::from([("c".to_owned(), ())]);
        assert_eq!(missing_item_ids(&queue, &known), vec!["a".to_owned(), "b".to_owned()]);

        let all_known: HashMap<String, String> = ["a", "b", "c"]
            .into_iter()
            .map(|id| (id.to_owned(), id.to_owned()))
            .collect();
        assert!(missing_item_ids(&queue, &all_known).is_empty());
        assert!(missing_item_ids(&queue_of(&[], RepeatMode::RepeatNone), &all_known).is_empty());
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

    /// Loads for an update the way `on_group_queue` does: `last` and `loaded` move with it, and
    /// a stop clears `loaded` only.
    struct Member {
        last: Option<String>,
        loaded: Option<String>,
    }

    impl Member {
        fn queue(&mut self, reason: &str, current: &str) -> bool {
            let load = should_load(self.last.as_deref(), self.loaded.as_deref(), reason, current);
            self.last = Some(current.to_owned());
            if load {
                self.loaded = Some(current.to_owned());
            }
            load
        }

        fn stop(&mut self) {
            self.loaded = None;
        }
    }

    fn member() -> Member {
        Member {
            last: None,
            loaded: None,
        }
    }

    #[test]
    fn the_first_update_loads_and_the_same_entry_again_does_not() {
        let mut m = member();
        assert!(m.queue("NewPlaylist", "a"));
        assert!(!m.queue("ShuffleMode", "a"));
        assert!(!m.queue("Queue", "a"));
    }

    #[test]
    fn a_play_request_for_the_loaded_entry_loads_it_again() {
        // Repeat one's next item is announced for the entry every member has loaded, and the
        // server waits for each to report ready.
        for reason in ["NewPlaylist", "SetCurrentItem", "NextItem", "PreviousItem"] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            assert!(m.queue(reason, "a"), "{reason}");
        }
        // Edits around it never do.
        for reason in [
            "RemoveItems",
            "MoveItem",
            "Queue",
            "QueueNext",
            "RepeatMode",
            "ShuffleMode",
        ] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            assert!(!m.queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn joining_a_group_loads_whatever_its_reason() {
        for reason in ["NewPlaylist", "SetCurrentItem", "Queue", "RepeatMode"] {
            assert!(member().queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn queue_edits_after_a_stop_do_not_bring_the_item_back() {
        for reason in [
            "ShuffleMode",
            "RepeatMode",
            "Queue",
            "QueueNext",
            "RemoveItems",
            "MoveItem",
        ] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            m.stop();
            assert!(!m.queue(reason, "a"), "{reason}");
            // Nor the next edit.
            assert!(!m.queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn a_new_current_entry_loads() {
        let mut m = member();
        assert!(m.queue("NewPlaylist", "a"));
        assert!(m.queue("NextItem", "b"));
        // An edit that moves the current entry (removing the playing one) loads the new one.
        assert!(m.queue("RemoveItems", "c"));
        // Also after a stop.
        m.stop();
        assert!(m.queue("Queue", "d"));
    }

    #[test]
    fn only_a_failure_of_the_loaded_entry_leaves_the_group() {
        assert!(failure_holds_group_up(Some("a"), "a"));
        // The group moved on to "b" while "a" failed: "b" is what the server waits for.
        assert!(!failure_holds_group_up(Some("b"), "a"));
        // Stopped or already left: nothing is waiting.
        assert!(!failure_holds_group_up(None, "a"));
    }

    #[test]
    fn a_play_request_for_the_stopped_entry_loads_it_again() {
        for reason in ["NewPlaylist", "SetCurrentItem", "NextItem", "PreviousItem"] {
            let mut m = member();
            assert!(m.queue("NewPlaylist", "a"));
            m.stop();
            assert!(m.queue(reason, "a"), "{reason}");
        }
    }

    #[test]
    fn only_a_seek_or_unpause_resumes_the_groups_stopped_entry() {
        let queue = queue_of(&["a", "b"], RepeatMode::RepeatNone);

        // This member's own item ending is not a group stop, even with nothing loaded.
        for kind in [
            CommandKind::Seek,
            CommandKind::Unpause,
            CommandKind::Pause,
            CommandKind::Stop,
        ] {
            assert_eq!(resumed(&queue, false, None, Some("a"), kind, "a"), None, "{kind:?}");
        }

        // A group stop resumes its current entry for a seek or unpause only.
        assert_eq!(
            resumed(&queue, true, None, Some("a"), CommandKind::Unpause, "a"),
            Some("a")
        );
        assert_eq!(
            resumed(&queue, true, None, Some("a"), CommandKind::Seek, "a"),
            Some("a")
        );
        for kind in [CommandKind::Pause, CommandKind::Stop] {
            assert_eq!(resumed(&queue, true, None, Some("a"), kind, "a"), None, "{kind:?}");
        }
        assert_eq!(
            resumed(&queue, true, None, Some("a"), CommandKind::Unpause, "b"),
            None,
            "a command for another entry"
        );

        // Loading since the stop, or losing the group's current entry, ends the resume.
        assert_eq!(
            resumed(&queue, true, Some("a"), Some("a"), CommandKind::Unpause, "a"),
            None
        );
        assert_eq!(resumed(&queue, true, None, None, CommandKind::Unpause, "a"), None);

        // The entry must still be queued, and a queue must exist.
        let missing = command(CommandKind::Unpause, "gone");
        assert!(resume_target(Some(&queue), true, None, Some("gone"), &missing).is_none());
        let current = command(CommandKind::Unpause, "a");
        assert!(resume_target(None, true, None, Some("a"), &current).is_none());
    }
}
