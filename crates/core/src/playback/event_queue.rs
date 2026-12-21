//! Lossless, pull-based delivery for one session's semantic events.

use std::collections::VecDeque;

use super::PlaybackEvent;

/// An unbounded event queue with a terminal [`PlaybackEvent::Exited`].
///
/// Unlike a bounded broadcast ring, a slow consumer cannot lose lifecycle events. The queue is
/// drained by its owner, so delivery stays one-directional and needs no UI frame or subscriber.
/// Once `Exited` is pushed, every later event is returned to the caller unchanged, including
/// another `Exited`; draining does not reopen the session.
#[derive(Debug, Default)]
pub struct PlaybackEventQueue {
    events: VecDeque<PlaybackEvent>,
    exited: bool,
}

impl PlaybackEventQueue {
    /// Appends an event, or returns it unchanged when the session already exited.
    pub fn push(&mut self, event: PlaybackEvent) -> Result<(), PlaybackEvent> {
        if self.exited {
            return Err(event);
        }
        self.exited = matches!(&event, PlaybackEvent::Exited);
        self.events.push_back(event);
        Ok(())
    }

    /// Returns queued events oldest first, one at a time. Events a caller does not consume stay
    /// queued, and the terminal state is retained after draining.
    pub fn drain(&mut self) -> impl Iterator<Item = PlaybackEvent> + '_ {
        std::iter::from_fn(|| self.events.pop_front())
    }

    /// Whether this session's terminal `Exited` has been pushed.
    pub fn is_exited(&self) -> bool {
        self.exited
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::PlaybackEventQueue;
    use crate::playback::{PlaybackEnd, PlaybackEvent};

    #[test]
    fn a_lagging_consumer_loses_no_events_and_exited_is_last() {
        let mut queue = PlaybackEventQueue::default();
        for index in 0..4_096 {
            queue
                .push(PlaybackEvent::Position(Duration::from_millis(index)))
                .expect("the session is running");
        }
        queue
            .push(PlaybackEvent::EndFile(PlaybackEnd::Stopped))
            .expect("the session is running");
        queue.push(PlaybackEvent::Exited).expect("the first exit");
        assert!(queue.is_exited());

        let events: Vec<_> = queue.drain().collect();
        assert_eq!(events.len(), 4_098);
        assert_eq!(events.first(), Some(&PlaybackEvent::Position(Duration::ZERO)));
        assert_eq!(
            events.get(4_095),
            Some(&PlaybackEvent::Position(Duration::from_millis(4_095)))
        );
        assert!(matches!(
            events.get(4_096),
            Some(PlaybackEvent::EndFile(PlaybackEnd::Stopped))
        ));
        assert_eq!(events.last(), Some(&PlaybackEvent::Exited));
        assert_eq!(queue.drain().count(), 0);
        assert!(queue.is_exited(), "draining does not reopen the session");
    }

    #[test]
    fn events_after_exited_are_returned_without_disturbing_the_queue() {
        let mut queue = PlaybackEventQueue::default();
        queue.push(PlaybackEvent::FileLoaded).expect("the session is running");
        queue.push(PlaybackEvent::Exited).expect("the first exit");

        let late = PlaybackEvent::Position(Duration::from_secs(42));
        assert_eq!(queue.push(late.clone()), Err(late));
        assert_eq!(queue.push(PlaybackEvent::Exited), Err(PlaybackEvent::Exited));
        {
            let mut events = queue.drain();
            assert_eq!(events.next(), Some(PlaybackEvent::FileLoaded));
        }
        assert_eq!(
            queue.drain().collect::<Vec<_>>(),
            vec![PlaybackEvent::Exited],
            "a partial drain leaves the rest queued"
        );
    }
}
