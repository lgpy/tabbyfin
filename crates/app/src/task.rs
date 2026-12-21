//! Async work and timers for UI code, which runs once a frame and never blocks or awaits.
//!
//! - [`Task`]: a future on the tokio runtime whose result the UI polls.
//! - [`channel`]: a stream of updates from tokio to the UI, drained each frame.
//! - [`Deadline`]: a timer checked each frame.
//!
//! Each wakes the UI when it has something new, so nothing needs to repaint every frame to
//! notice: the app stays near 0% CPU while idle.

use std::future::Future;
use std::time::{Duration, Instant};

pub use tabbyfin_core::runtime::{Receiver, Sender};

/// A future owned by UI code that polls for its result each frame. Core owns cancellation,
/// one-shot delivery, and panic propagation; this adapter requests egui's repaint after the
/// result is queued. Dropping the wrapper drops core's task and aborts the future.
#[must_use = "dropping a Task cancels it"]
pub struct Task<T>(tabbyfin_core::runtime::Task<T>);

impl<T: Send + 'static> Task<T> {
    /// Runs `future` on the core runtime, and repaints when it's done so the next frame's
    /// [`Task::poll`] finds the result.
    pub fn spawn<F>(ctx: &egui::Context, future: F) -> Self
    where
        F: Future<Output = T> + Send + 'static,
    {
        let ctx = ctx.clone();
        Self(tabbyfin_core::runtime::Task::spawn(
            move || ctx.request_repaint(),
            future,
        ))
    }
}

impl<T> Task<T> {
    /// The result, on the first call after the future finished; `None` before that and after.
    /// A panic in the future is raised again here, on the UI thread, rather than leaving its
    /// owner waiting forever.
    pub fn poll(&mut self) -> Option<T> {
        self.0.poll()
    }
}

/// A channel from async code to the UI whose sends wake the UI: for long-lived streams like a
/// playback session's updates or the session websocket's messages. Core owns the lossless queue
/// and receive contract; this adapter supplies egui's repaint after each value is queued.
/// `Services::tick` drains the receivers, including while eframe calls `App::logic` when hidden.
pub fn channel<T>(ctx: &egui::Context) -> (Sender<T>, Receiver<T>) {
    let ctx = ctx.clone();
    tabbyfin_core::runtime::channel(move || ctx.request_repaint())
}

/// A timer for UI code (hiding the player's controls, debouncing a search, saving the window's
/// placement): set it, then check it with [`Deadline::fire`] each frame. While it's waiting
/// it asks egui to wake up when it's due, instead of anything sleeping or repainting meanwhile.
#[derive(Debug, Clone, Copy, Default)]
pub struct Deadline(Option<Instant>);

impl Deadline {
    /// Starts the timer, due `after` from now. Setting it again replaces the earlier time, so
    /// only the last of a burst of changes fires.
    pub fn set(&mut self, after: Duration) {
        self.0 = Some(Instant::now() + after);
    }

    /// Stops the timer, when the reason for it went away.
    pub fn cancel(&mut self) {
        self.0 = None;
    }

    pub fn is_set(&self) -> bool {
        self.0.is_some()
    }

    /// True on the first check once the time has come, which also stops the timer. Before
    /// that, asks egui to run another frame when it's due.
    pub fn fire(&mut self, ctx: &egui::Context) -> bool {
        self.fire_at(ctx, Instant::now())
    }

    fn fire_at(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        let Some(due) = self.0 else {
            return false;
        };
        match due.checked_duration_since(now) {
            Some(remaining) if !remaining.is_zero() => {
                ctx.request_repaint_after(remaining);
                false
            }
            _ => {
                self.0 = None;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::{Deadline, Task, channel};

    /// Polls `task` until it's done, as frames would.
    fn wait_for<T: Send + 'static>(task: &mut Task<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(output) = task.poll() {
                return output;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "the task never finished");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_task_requests_an_egui_repaint_when_its_result_arrives() {
        let ctx = egui::Context::default();
        let woke = Arc::new(AtomicBool::new(false));
        ctx.set_repaint_observer({
            let woke = Arc::clone(&woke);
            move |_| woke.store(true, Ordering::SeqCst)
        });
        let mut task = Task::spawn(&ctx, async { 42 });
        assert_eq!(wait_for(&mut task), 42);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !woke.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "the result never requested a repaint");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(task.poll(), None);
    }

    #[test]
    fn a_channel_queues_and_requests_an_egui_repaint() {
        let ctx = egui::Context::default();
        let woke = Arc::new(AtomicBool::new(false));
        ctx.set_repaint_observer({
            let woke = Arc::clone(&woke);
            move |_| woke.store(true, Ordering::SeqCst)
        });
        let (sender, mut receiver) = channel(&ctx);
        assert!(!woke.load(Ordering::SeqCst));
        sender.send(1).unwrap();
        assert!(woke.load(Ordering::SeqCst));
        assert_eq!(receiver.drain().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_deadline_fires_once_when_due() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let mut deadline = Deadline::default();
        assert!(!deadline.fire_at(&ctx, now));
        deadline.set(Duration::from_secs(1));
        assert!(!deadline.fire_at(&ctx, now));
        assert!(deadline.fire_at(&ctx, now + Duration::from_secs(2)));
        assert!(!deadline.fire_at(&ctx, now + Duration::from_secs(3)));
        deadline.set(Duration::from_secs(1));
        deadline.cancel();
        assert!(!deadline.fire_at(&ctx, now + Duration::from_secs(3)));
    }
}
