//! How the engine asks its shell for another look: now, because something arrived, or once a
//! deadline is due. A shell answers by calling [`crate::services::Services::tick`].

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Wake {
    now: Arc<dyn Fn() + Send + Sync>,
    after: Arc<dyn Fn(Duration) + Send + Sync>,
}

impl Wake {
    /// For a toolkit with a timer of its own.
    pub fn new(now: impl Fn() + Send + Sync + 'static, after: impl Fn(Duration) + Send + Sync + 'static) -> Self {
        Self {
            now: Arc::new(now),
            after: Arc::new(after),
        }
    }

    /// For a shell that can only be woken now: deadlines wait on core's runtime.
    pub fn from_waker(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let now: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        // The soonest wake still to come. Every tick asks again for the deadlines it's waiting
        // on, so a later one than that needs no timer yet.
        let soonest: Arc<Mutex<Option<Instant>>> = Arc::default();
        let wake = now.clone();
        let after = Arc::new(move |delay: Duration| {
            let due = Instant::now() + delay;
            {
                let mut soonest = soonest.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if soonest.is_some_and(|earlier| earlier <= due) {
                    return;
                }
                *soonest = Some(due);
            }
            let (wake, soonest) = (wake.clone(), soonest.clone());
            tabbyfin_core::runtime::detach(async move {
                tokio::time::sleep_until(due.into()).await;
                {
                    let mut soonest = soonest.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    // An earlier one that came meanwhile has its own timer, and had its wake.
                    if *soonest == Some(due) {
                        *soonest = None;
                    }
                }
                wake();
            });
        });
        Self { now, after }
    }

    pub fn now(&self) {
        (self.now)();
    }

    pub fn after(&self, delay: Duration) {
        (self.after)(delay);
    }
}

/// Wakes nothing: for a test that ticks by itself.
impl Default for Wake {
    fn default() -> Self {
        Self::new(|| {}, |_| {})
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn deadlines_wake_a_shell_without_timers_once_each() {
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let wake = Wake::from_waker(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        wake.after(Duration::from_millis(80));
        // Asked again every tick, and a later one: covered by the first.
        for _ in 0..20 {
            wake.after(Duration::from_millis(200));
        }
        assert_eq!(woken.load(Ordering::SeqCst), 0);
        wake.now();
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(woken.load(Ordering::SeqCst), 2);
        wake.after(Duration::from_millis(1));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(woken.load(Ordering::SeqCst), 3, "the timer is free again");
    }
}
