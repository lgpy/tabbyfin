//! Owned asynchronous work with cancellation and shell-independent result delivery.

use std::future::Future;
use std::panic::AssertUnwindSafe;

use futures_util::FutureExt;
use tokio::sync::oneshot;

type Panic = Box<dyn std::any::Any + Send>;

/// A future whose result is polled by its owner. Dropping the task aborts the future, so work
/// never outlives the owner that asked for it. Owners commonly keep an `Option<Task<T>>`: replacing
/// it cancels the previous work, and clearing it after `poll` hands over the result.
#[must_use = "dropping a Task cancels it"]
pub struct Task<T> {
    result: oneshot::Receiver<Result<T, Panic>>,
    abort: tokio::task::AbortHandle,
}

impl<T: Send + 'static> Task<T> {
    /// Starts `future` on the core runtime. After the result or panic is queued, `wake` runs if
    /// the owner still holds the result receiver; a dropped owner therefore causes no wake.
    pub fn spawn<F>(wake: impl FnOnce() + Send + 'static, future: F) -> Self
    where
        F: Future<Output = T> + Send + 'static,
    {
        let (sender, result) = oneshot::channel();
        let handle = super::start(async move {
            let output = AssertUnwindSafe(future).catch_unwind().await;
            // Send before waking, so the shell's next poll finds the result.
            if sender.send(output).is_ok() {
                wake();
            }
        });
        Self {
            result,
            abort: handle.abort_handle(),
        }
    }
}

impl<T> Task<T> {
    /// The result on the first call after the future finished; `None` before that and afterward.
    /// A panic in the future is raised again on the polling thread.
    pub fn poll(&mut self) -> Option<T> {
        match self.result.try_recv() {
            Ok(Ok(output)) => Some(output),
            Ok(Err(panic)) => std::panic::resume_unwind(panic),
            Err(_) => None,
        }
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::Task;

    /// Polls `task` until it is done, as a shell would.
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
    fn a_task_hands_its_result_over_once_and_wakes() {
        let (woke, wake) = std::sync::mpsc::channel();
        let mut task = Task::spawn(
            move || {
                let _ = woke.send(());
            },
            async { 42 },
        );
        assert_eq!(wait_for(&mut task), 42);
        wake.recv_timeout(Duration::from_secs(5))
            .expect("the result wakes the shell");
        assert_eq!(task.poll(), None);
    }

    #[test]
    fn dropping_a_task_cancels_it_without_waking() {
        let finished = Arc::new(AtomicBool::new(false));
        let woke = Arc::new(AtomicBool::new(false));
        let task = Task::spawn(
            {
                let woke = Arc::clone(&woke);
                move || woke.store(true, Ordering::SeqCst)
            },
            {
                let finished = Arc::clone(&finished);
                async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    finished.store(true, Ordering::SeqCst);
                }
            },
        );
        drop(task);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!finished.load(Ordering::SeqCst));
        assert!(!woke.load(Ordering::SeqCst));
    }

    #[test]
    #[should_panic(expected = "boom")]
    fn a_panic_reaches_the_poller() {
        let mut task = Task::spawn(|| {}, async { panic!("boom") });
        wait_for::<()>(&mut task);
    }
}
