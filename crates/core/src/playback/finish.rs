//! Finished-session policy shared by UI shells. The shell keeps the actual group report, player
//! start, cast ownership, events, and wire outcome; this module only chooses what follows a finish.

use jellyfin::models::BaseItemDto;

use crate::local_queue::{AfterEnd, LocalQueue};

/// What a shell should do after an item plays to its end.
#[derive(Debug)]
pub enum FinishedDisposition {
    /// Report this group queue item ended; the server owns what plays next.
    GroupFinished(String),
    /// Play the same item again with the shell's current track options.
    Replay,
    /// Play this item from its resume point.
    Next(BaseItemDto),
    /// Start the rebuilt queue at this item.
    Restart(BaseItemDto),
    /// A cast/TV owns the player, so keep its page up without a local PlaybackEnded event.
    KeepPlayer,
    /// Emit the shell's normal PlaybackEnded event.
    Ended,
}

/// Chooses the finished-session disposition without carrying it out.
///
/// A group returns before touching the solo queue or evaluating `cast_owns_player`. A solo finish
/// calls `LocalQueue::after_end` only when the sleep timer did not hold it; Replay/Next/Restart
/// return before the cast check, while held and Stop outcomes evaluate that closure exactly once.
/// The queue mutation performed by `after_end` for RepeatAll restart is deliberately preserved.
pub fn finished_disposition(
    group_item: Option<&str>,
    held: bool,
    cast_owns_player: impl FnOnce() -> bool,
    queue: &mut LocalQueue,
    current: &BaseItemDto,
    next: Option<BaseItemDto>,
) -> FinishedDisposition {
    if let Some(group_item) = group_item {
        return FinishedDisposition::GroupFinished(group_item.to_owned());
    }
    if !held {
        match queue.after_end(current, next) {
            AfterEnd::Replay => return FinishedDisposition::Replay,
            AfterEnd::Next(item) => return FinishedDisposition::Next(item),
            AfterEnd::Restart(item) => return FinishedDisposition::Restart(item),
            AfterEnd::Stop => {}
        }
    }
    if cast_owns_player() {
        FinishedDisposition::KeepPlayer
    } else {
        FinishedDisposition::Ended
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use jellyfin::RepeatMode;
    use jellyfin::models::BaseItemDto;

    use super::{FinishedDisposition, finished_disposition};
    use crate::local_queue::LocalQueue;

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id })).expect("an item")
    }

    fn items(ids: &[&str]) -> Vec<BaseItemDto> {
        ids.iter().map(|id| item(id)).collect()
    }

    fn queue_with(ids: &[&str]) -> LocalQueue {
        let mut queue = LocalQueue::default();
        queue.start(items(ids).into());
        queue
    }

    fn ids(queue: &LocalQueue) -> Vec<&str> {
        queue.upcoming().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn group_replay_and_next_return_before_the_cast_check() {
        let calls = Cell::new(0);
        let cast = || {
            calls.set(calls.get() + 1);
            false
        };
        let mut queue = queue_with(&["b", "c"]);
        queue.repeat = RepeatMode::RepeatOne;
        let current = item("a");

        let group = finished_disposition(Some("group"), false, cast, &mut queue, &current, Some(item("b")));
        assert!(matches!(group, FinishedDisposition::GroupFinished(id) if id == "group"));
        assert_eq!(ids(&queue), ["b", "c"]);
        assert_eq!(calls.get(), 0);

        let replay = finished_disposition(None, false, cast, &mut queue, &current, Some(item("b")));
        assert!(matches!(replay, FinishedDisposition::Replay));
        assert_eq!(ids(&queue), ["b", "c"]);
        assert_eq!(calls.get(), 0);

        queue.repeat = RepeatMode::default();
        let next = finished_disposition(None, false, cast, &mut queue, &current, Some(item("b")));
        assert!(matches!(next, FinishedDisposition::Next(item) if item.id == "b"));
        assert_eq!(ids(&queue), ["b", "c"]);
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn held_and_stop_evaluate_cast_exactly_once() {
        let calls = Cell::new(0);
        let mut queue = queue_with(&[]);
        let current = item("a");
        let ended = finished_disposition(
            None,
            false,
            || {
                calls.set(calls.get() + 1);
                false
            },
            &mut queue,
            &current,
            None,
        );
        assert!(matches!(ended, FinishedDisposition::Ended));
        assert_eq!(calls.get(), 1);

        let keep = finished_disposition(
            None,
            false,
            || {
                calls.set(calls.get() + 1);
                true
            },
            &mut queue,
            &current,
            None,
        );
        assert!(matches!(keep, FinishedDisposition::KeepPlayer));
        assert_eq!(calls.get(), 2);

        queue = queue_with(&["b"]);
        queue.repeat = RepeatMode::RepeatOne;
        let held = finished_disposition(
            None,
            true,
            || {
                calls.set(calls.get() + 1);
                false
            },
            &mut queue,
            &current,
            Some(item("b")),
        );
        assert!(
            matches!(held, FinishedDisposition::Ended),
            "the sleep hold suppresses Replay"
        );
        assert_eq!(ids(&queue), ["b"]);
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn repeat_all_restarts_only_when_the_queue_is_at_its_end() {
        let calls = Cell::new(0);
        let cast = || {
            calls.set(calls.get() + 1);
            false
        };
        let mut queue = queue_with(&["b"]);
        queue.repeat = RepeatMode::RepeatAll;
        let next = finished_disposition(None, false, cast, &mut queue, &item("a"), Some(item("b")));
        assert!(
            matches!(next, FinishedDisposition::Next(item) if item.id == "b"),
            "entries still wait"
        );
        assert_eq!(ids(&queue), ["b"]);
        assert_eq!(calls.get(), 0);

        assert!(queue.advance(&item("b"), Some(&item("a"))));
        let restart = finished_disposition(None, false, cast, &mut queue, &item("b"), Some(item("following")));
        assert!(
            matches!(restart, FinishedDisposition::Restart(item) if item.id == "a"),
            "repeat all wraps before an offered following episode"
        );
        assert_eq!(ids(&queue), ["b"]);
        assert_eq!(calls.get(), 0);
    }
}
