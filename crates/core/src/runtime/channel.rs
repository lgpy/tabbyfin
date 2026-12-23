//! UI-independent asynchronous updates with a shell-supplied wake.
//!
//! The queue is unbounded and lossless: a slow consumer never loses lifecycle events, but its
//! owner must drain it or drop the receiver to bound memory. Terminal event policy belongs to the
//! event type, such as [`crate::playback::PlaybackEventQueue`], not to this transport.

use std::sync::Arc;

use tokio::sync::mpsc;

type Wake = Arc<dyn Fn() + Send + Sync + 'static>;

/// Creates an unbounded channel. `wake` runs synchronously after each successful send, once the
/// value is queued, so the shell's next poll can observe it. It must not panic or re-enter the
/// sender. A failed send returns the value and does not wake.
pub fn channel<T>(wake: impl Fn() + Send + Sync + 'static) -> (Sender<T>, Receiver<T>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (
        Sender {
            inner: sender,
            wake: Arc::new(wake),
        },
        Receiver(receiver),
    )
}

/// The sending half of a [`channel`]. Clones share the queue and wake callback.
pub struct Sender<T> {
    inner: mpsc::UnboundedSender<T>,
    wake: Wake,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            wake: Arc::clone(&self.wake),
        }
    }
}

impl<T> Sender<T> {
    /// Queues `value` and wakes the shell. Gives the value back if the receiver is gone.
    pub fn send(&self, value: T) -> Result<(), T> {
        self.inner.send(value).map_err(|error| error.0)?;
        (self.wake)();
        Ok(())
    }

    /// Resolves once the receiver is gone, for async work to stop when nobody listens.
    pub async fn closed(&self) {
        self.inner.closed().await;
    }
}

/// The receiving half of a [`channel`].
pub struct Receiver<T>(mpsc::UnboundedReceiver<T>);

impl<T> Receiver<T> {
    /// Everything queued since the last call, oldest first. Never waits; a partial drain leaves
    /// the remaining values queued.
    pub fn drain(&mut self) -> impl Iterator<Item = T> + '_ {
        std::iter::from_fn(|| self.0.try_recv().ok())
    }

    /// The next value, waiting for it; `None` once every sender is gone and the queue is empty.
    pub async fn recv(&mut self) -> Option<T> {
        self.0.recv().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::channel;

    #[test]
    fn a_channel_drains_in_order_and_wakes_only_for_successful_sends() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let (sender, mut receiver) = channel({
            let wakes = Arc::clone(&wakes);
            move || {
                wakes.fetch_add(1, Ordering::SeqCst);
            }
        });
        sender.send(1).unwrap();
        sender.send(2).unwrap();
        assert_eq!(wakes.load(Ordering::SeqCst), 2);
        assert_eq!(receiver.drain().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(receiver.drain().count(), 0);
        drop(receiver);
        assert_eq!(sender.send(3), Err(3));
        assert_eq!(wakes.load(Ordering::SeqCst), 2, "a closed receiver does not wake");
    }

    #[tokio::test]
    async fn a_channel_can_be_awaited_until_its_senders_are_gone() {
        let (sender, mut receiver) = channel(|| {});
        sender.send(1).unwrap();
        let received = tokio::spawn(async move {
            let mut values = Vec::new();
            while let Some(value) = receiver.recv().await {
                values.push(value);
            }
            values
        });
        sender.send(2).unwrap();
        drop(sender);
        assert_eq!(received.await.unwrap(), [1, 2]);
    }

    #[test]
    fn a_lagging_consumer_loses_no_events_and_a_partial_drain_keeps_the_rest() {
        let (sender, mut receiver) = channel(|| {});
        for index in 0..4_096 {
            sender.send(index).unwrap();
        }
        {
            let mut events = receiver.drain();
            assert_eq!(events.next(), Some(0));
        }
        let events: Vec<_> = receiver.drain().collect();
        assert_eq!(events.len(), 4_095);
        assert_eq!(events.first(), Some(&1));
        assert_eq!(events.last(), Some(&4_095));
        assert_eq!(receiver.drain().count(), 0);
    }
}
