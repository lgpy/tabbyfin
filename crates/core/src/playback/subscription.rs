//! Generation-tagged update delivery with apply-time ownership observation.

use std::collections::BTreeMap;
use std::sync::{Mutex, Weak};

use crate::RequestSlot;
use crate::runtime::Receiver;

use super::session_book::live_current;

/// A lossless update receiver tied to one [`super::SessionBook`] generation.
///
/// Delivery is deliberately **not** gated by supersession, retirement, or book drop: quit drains
/// retired sessions through their final update, so filtering delivery would lose final reports.
/// Use [`is_live_current`](Self::is_live_current) only before applying an event to current state.
/// The owner must drain or drop the receiver to bound memory; terminal policy belongs to `E`.
pub struct FencedSubscription<R, E> {
    pub(super) values: Weak<Mutex<BTreeMap<u64, Option<R>>>>,
    pub(super) slot: Weak<RequestSlot>,
    pub(super) generation: u64,
    pub(super) receiver: Receiver<E>,
}

impl<R, E> FencedSubscription<R, E> {
    /// The generation tagged when this subscription was created.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether this generation is still live and owns the current slot, using the sender's exact
    /// registry-through-slot lock order. This observes apply-time ownership; it does not filter
    /// delivery.
    pub fn is_live_current(&self) -> bool {
        live_current(&self.values, &self.slot, self.generation)
    }

    /// Everything queued since the last call, oldest first, without waiting or filtering.
    pub fn drain(&mut self) -> impl Iterator<Item = E> + '_ {
        self.receiver.drain()
    }

    /// The next value, waiting for it; `None` once every sender is gone and the queue is empty.
    /// Retirement and book drop do not change this transport-level termination rule.
    pub async fn recv(&mut self) -> Option<E> {
        self.receiver.recv().await
    }
}

#[cfg(test)]
mod tests {
    use crate::playback::{Retirement, SessionBook};
    use crate::runtime::channel;

    #[test]
    fn subscription_observes_only_live_current_ownership() {
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        let (_first_sender, first_receiver) = channel::<()>(|| {});
        let first_subscription = book.fenced_subscription(first, first_receiver);
        assert!(first_subscription.is_live_current());

        let second = book.start();
        let (_second_sender, second_receiver) = channel::<()>(|| {});
        let second_subscription = book.fenced_subscription(second, second_receiver);
        assert!(!first_subscription.is_live_current());
        assert!(second_subscription.is_live_current());
        assert!(book.register(second, ()));
        assert_eq!(book.retire(second), Retirement::Registered(()));
        assert!(!second_subscription.is_live_current());

        drop(book);
        assert!(!first_subscription.is_live_current());
        assert!(!second_subscription.is_live_current());
    }

    #[tokio::test]
    async fn delivery_survives_supersession_retirement_and_book_drop() {
        let mut book = SessionBook::<()>::new();
        let generation = book.start();
        let (sender, receiver) = channel(|| {});
        let mut subscription = book.fenced_subscription(generation, receiver);
        sender.send(1).expect("the first event queues");

        let _second = book.start();
        assert!(!subscription.is_live_current());
        sender.send(2).expect("a superseded generation still delivers");
        assert_eq!(subscription.drain().collect::<Vec<_>>(), [1, 2]);

        assert_eq!(book.retire(generation), Retirement::Pending);
        sender.send(3).expect("retirement does not truncate delivery");
        assert_eq!(subscription.drain().collect::<Vec<_>>(), [3]);

        drop(book);
        sender.send(4).expect("book drop does not close the transport");
        drop(sender);
        assert!(!subscription.is_live_current());
        assert_eq!(subscription.recv().await, Some(4));
        assert_eq!(subscription.recv().await, None, "sender drop still ends the stream");
    }

    #[test]
    fn subscription_tags_generation_and_loses_no_lagging_events() {
        let mut book = SessionBook::<()>::new();
        let generation = book.start();
        let (sender, receiver) = channel(|| {});
        let mut subscription = book.fenced_subscription(generation, receiver);
        for index in 0..4_096 {
            sender.send(index).expect("the lagging receiver stays alive");
        }

        assert_eq!(subscription.generation(), generation);
        {
            let mut events = subscription.drain();
            assert_eq!(events.next(), Some(0));
        }
        let events: Vec<_> = subscription.drain().collect();
        assert_eq!(events.len(), 4_095);
        assert_eq!(events.first(), Some(&1));
        assert_eq!(events.last(), Some(&4_095));
        assert_eq!(subscription.drain().count(), 0);
    }
}
