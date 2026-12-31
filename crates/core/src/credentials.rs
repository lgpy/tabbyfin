//! Ordered access to a platform-owned credential store.
//!
//! Shells inject the store (OS keychain, Android Keystore, or a file fallback). Core owns the
//! single-worker ordering: a sign-in's token store can't land after a later delete. The blocking
//! methods wait for their operation; the `*_ordered` methods queue without waiting. No UI frame,
//! async runtime, or event subscriber is needed for any of this work.

mod fallback;

pub use fallback::{fallback_path_in, read_fallback, write_private};

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::CoreError;

/// The blocking primitives supplied by a platform adapter.
///
/// Implementations own their error logging and fallback policy. Store failures are structured so
/// a bridge never has to parse a localized or preformatted error string. Tokens must never be
/// included in [`CoreError`] arguments or logs.
pub trait CredentialStore: Send + Sync + 'static {
    fn load(&self, account: &str) -> Option<String>;
    fn store(&self, account: &str, token: &str) -> Result<(), CoreError>;
    fn delete(&self, account: &str);
}

/// One platform store whose operations share the process-wide credential worker.
///
/// Tabbyfin has one credential store per process. Keeping the worker process-wide also preserves
/// the existing ordering if an adapter is replaced during setup: every operation still passes
/// through the same FIFO queue.
#[derive(Clone)]
pub struct Credentials {
    store: Arc<dyn CredentialStore>,
}

impl Credentials {
    pub fn new(store: Arc<dyn CredentialStore>) -> Self {
        Self { store }
    }

    /// Waits, bounded, for all queued credential writes and deletes to finish. The close hook
    /// calls this through `Config::flush_stores` before the process ends.
    pub fn flush(&self) {
        flush_queue();
    }

    pub fn load(&self, account: &str) -> Option<String> {
        let account = account.to_owned();
        let store = self.store.clone();
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        enqueue(move || {
            let _ = send.send(store.load(&account));
        });
        receive.recv().ok().flatten()
    }

    pub fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
        let account = account.to_owned();
        let token = token.to_owned();
        let store = self.store.clone();
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        enqueue(move || {
            let _ = send.send(store.store(&account, &token));
        });
        receive.recv().unwrap_or_else(|_| Err(response_lost()))
    }

    pub fn delete(&self, account: &str) {
        let account = account.to_owned();
        let store = self.store.clone();
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        enqueue(move || {
            store.delete(&account);
            let _ = send.send(());
        });
        let _ = receive.recv();
    }

    /// Queues storing `token`, in order with every other credential operation. Doesn't wait.
    pub fn store_ordered(&self, account: String, token: String) {
        let store = self.store.clone();
        enqueue(move || {
            if let Err(err) = store.store(&account, &token) {
                tracing::error!("failed to store access token: {err}");
            }
        });
    }

    /// Queues deleting an account's token, in order with every other credential operation. Doesn't
    /// wait, so a preceding store finishes first and can't land after the delete.
    pub fn delete_ordered(&self, account: String) {
        let store = self.store.clone();
        enqueue(move || store.delete(&account));
    }

    /// Loads then deletes an account's token as one ordered operation, handing the loaded token to
    /// `then` on the credential worker (for a best-effort server-side revoke). Doesn't wait.
    pub fn take_and_delete_ordered(&self, account: String, then: impl FnOnce(Option<String>) + Send + 'static) {
        let store = self.store.clone();
        enqueue(move || {
            let token = store.load(&account);
            store.delete(&account);
            then(token);
        });
    }
}

fn response_lost() -> CoreError {
    // The response sender dropped during unwind or worker exit; this does not prove which one.
    CoreError::new("credential-response-lost", "shell-error-credentials")
}

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Queue {
    jobs: VecDeque<Job>,
    working: bool,
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);
static WORK_READY: Condvar = Condvar::new();
static QUEUE_IDLE: Condvar = Condvar::new();

/// How long the close hook waits for queued credential work before giving up.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// Runs `job` after every credential operation queued before it, on the credential worker.
fn enqueue(job: impl FnOnce() + Send + 'static) {
    let mut guard = QUEUE.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(queue) = guard.as_mut() {
        queue.jobs.push_back(Box::new(job));
        WORK_READY.notify_one();
        return;
    }
    let job: Job = Box::new(job);
    *guard = Some(Queue {
        jobs: VecDeque::from([job]),
        working: false,
    });
    match std::thread::Builder::new().name("credentials".into()).spawn(run_queue) {
        Ok(_) => WORK_READY.notify_all(),
        Err(err) => {
            tracing::error!("couldn't start the credential writer: {err}");
            // Better to block this caller than to lose the write or leave it waiting forever.
            if let Some(queue) = guard.take() {
                drop(guard);
                for job in queue.jobs {
                    run_job(job);
                }
            }
        }
    }
}

fn run_queue() {
    loop {
        let job = {
            let mut guard = QUEUE.lock().unwrap_or_else(|err| err.into_inner());
            loop {
                let Some(queue) = guard.as_mut() else {
                    return;
                };
                if let Some(job) = queue.jobs.pop_front() {
                    queue.working = true;
                    break job;
                }
                queue.working = false;
                QUEUE_IDLE.notify_all();
                guard = WORK_READY.wait(guard).unwrap_or_else(|err| err.into_inner());
            }
        };
        run_job(job);
        let mut guard = QUEUE.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(queue) = guard.as_mut()
            && queue.jobs.is_empty()
        {
            queue.working = false;
            QUEUE_IDLE.notify_all();
        }
    }
}

fn run_job(job: Job) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
        tracing::error!("a credential store task panicked");
    }
}

pub(crate) fn flush_queue() {
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    let mut guard = QUEUE.lock().unwrap_or_else(|err| err.into_inner());
    loop {
        let busy = guard
            .as_ref()
            .is_some_and(|queue| queue.working || !queue.jobs.is_empty());
        if !busy {
            return;
        }
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let (next, timeout) = QUEUE_IDLE
            .wait_timeout(guard, deadline - now)
            .unwrap_or_else(|err| err.into_inner());
        guard = next;
        if timeout.timed_out() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, TryRecvError};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use super::{CredentialStore, Credentials, FLUSH_TIMEOUT};
    use crate::CoreError;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        Load(String),
        Store(String, String),
        Delete(String),
    }

    #[derive(Default)]
    struct FakeStore {
        events: Mutex<Vec<Event>>,
        token: Mutex<Option<String>>,
        failure: Mutex<Option<CoreError>>,
        panic_on_store: AtomicBool,
        store_started: Mutex<Option<Sender<()>>>,
        store_release: Mutex<Option<Receiver<()>>>,
        completed_stores: AtomicUsize,
    }

    impl FakeStore {
        fn events(&self) -> Vec<Event> {
            self.events.lock().unwrap().clone()
        }
    }

    impl CredentialStore for FakeStore {
        fn load(&self, account: &str) -> Option<String> {
            self.events.lock().unwrap().push(Event::Load(account.to_owned()));
            self.token.lock().unwrap().clone()
        }

        fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
            self.events
                .lock()
                .unwrap()
                .push(Event::Store(account.to_owned(), token.to_owned()));
            if let Some(started) = self.store_started.lock().unwrap().take() {
                let _ = started.send(());
            }
            if self.panic_on_store.load(Ordering::SeqCst) {
                panic!("injected credential-store panic");
            }
            if let Some(release) = self.store_release.lock().unwrap().take() {
                let _ = release.recv();
            }
            if let Some(error) = self.failure.lock().unwrap().clone() {
                return Err(error);
            }
            self.completed_stores.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn delete(&self, account: &str) {
            self.events.lock().unwrap().push(Event::Delete(account.to_owned()));
        }
    }

    // The production worker is intentionally process-wide. Serialize these tests so a bounded
    // flush or an injected panic in one cannot affect another's fake store.
    static TEST_QUEUE: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        TEST_QUEUE.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn credentials(store: &Arc<FakeStore>) -> Credentials {
        let store: Arc<dyn CredentialStore> = store.clone();
        Credentials::new(store)
    }

    #[test]
    fn ordered_operations_are_fifo_without_a_runtime_or_subscriber() {
        let _serial = serial();
        let store = Arc::new(FakeStore::default());
        let credentials = credentials(&store);
        credentials.flush();

        credentials.store_ordered("account".into(), "one".into());
        credentials.delete_ordered("account".into());
        credentials.store_ordered("account".into(), "two".into());
        credentials.flush();

        assert_eq!(
            store.events(),
            [
                Event::Store("account".into(), "one".into()),
                Event::Delete("account".into()),
                Event::Store("account".into(), "two".into()),
            ]
        );
    }

    #[test]
    fn take_and_delete_hands_the_token_once_after_deleting() {
        let _serial = serial();
        let store = Arc::new(FakeStore::default());
        *store.token.lock().unwrap() = Some("secret".into());
        let credentials = credentials(&store);
        credentials.flush();

        let observed = Arc::new(Mutex::new(Vec::new()));
        let observed_by_callback = observed.clone();
        let callback_store = store.clone();
        let (send, receive) = std::sync::mpsc::channel();
        credentials.take_and_delete_ordered("account".into(), move |token| {
            *observed_by_callback.lock().unwrap() = callback_store.events();
            let _ = send.send(token);
        });

        let token = receive.recv_timeout(Duration::from_secs(2)).unwrap();
        credentials.flush();
        assert_eq!(token.as_deref(), Some("secret"));
        assert!(matches!(
            receive.try_recv(),
            Err(TryRecvError::Empty | TryRecvError::Disconnected)
        ));
        let expected = [Event::Load("account".into()), Event::Delete("account".into())];
        assert_eq!(store.events(), expected);
        assert_eq!(*observed.lock().unwrap(), expected);
    }

    #[test]
    fn a_panicking_store_does_not_kill_the_worker() {
        let _serial = serial();
        let store = Arc::new(FakeStore::default());
        let credentials = credentials(&store);
        credentials.flush();

        store.panic_on_store.store(true, Ordering::SeqCst);
        credentials.store_ordered("panic".into(), "one".into());
        // The caught panic finishes the job and returns the worker to idle. Only then is it safe
        // to re-enable successful stores; synchronizing on the fake's "started" signal would leave
        // a race between the test clearing the flag and the worker reading it.
        credentials.flush();

        store.panic_on_store.store(false, Ordering::SeqCst);
        credentials.store_ordered("after".into(), "two".into());
        credentials.flush();

        assert_eq!(store.completed_stores.load(Ordering::SeqCst), 1);
        assert_eq!(
            store.events(),
            [
                Event::Store("panic".into(), "one".into()),
                Event::Store("after".into(), "two".into()),
            ]
        );
    }

    #[test]
    fn flush_waits_for_work_but_returns_within_its_bound() {
        let _serial = serial();
        let store = Arc::new(FakeStore::default());
        let credentials = credentials(&store);
        credentials.flush();

        let (started_send, started_receive) = std::sync::mpsc::channel();
        let (release_send, release_receive) = std::sync::mpsc::channel();
        *store.store_started.lock().unwrap() = Some(started_send);
        *store.store_release.lock().unwrap() = Some(release_receive);
        credentials.store_ordered("blocked".into(), "token".into());
        started_receive.recv_timeout(Duration::from_secs(2)).unwrap();

        let started = Instant::now();
        credentials.flush();
        let elapsed = started.elapsed();
        assert!(
            elapsed >= FLUSH_TIMEOUT / 2,
            "flush returned before waiting for the worker: {elapsed:?}"
        );
        assert!(
            elapsed < FLUSH_TIMEOUT + Duration::from_secs(2),
            "flush exceeded its bound: {elapsed:?}"
        );
        assert_eq!(store.completed_stores.load(Ordering::SeqCst), 0);

        release_send.send(()).unwrap();
        credentials.flush();
        assert_eq!(store.completed_stores.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn synchronous_store_preserves_structured_errors() {
        let _serial = serial();
        let store = Arc::new(FakeStore::default());
        let credentials = credentials(&store);
        credentials.flush();

        let expected =
            CoreError::new("credential-store", "shell-error-credentials").with_arg("detail", "injected failure");
        *store.failure.lock().unwrap() = Some(expected.clone());
        let error = credentials.store("account", "token").unwrap_err();
        assert_eq!(error, expected);
    }
}
