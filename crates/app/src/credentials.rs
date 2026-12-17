//! Access token storage. Uses the OS credential store (Keychain, Windows Credential Manager,
//! Secret Service). Where none is available, for example WSL or a minimal Linux session without
//! a Secret Service daemon, falls back to a file only the current user can read.
//!
//! All operations run in order on one blocking worker thread, so a sign-in's token store can't
//! land after a later delete. The public functions block until their operation completes; call
//! them off the main thread (or use the *_ordered variants, which queue without waiting).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use keyring::Entry;

const SERVICE: &str = "tabbyfin";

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

/// Waits, bounded, for all queued credential writes and deletes to finish. The close hook calls
/// this (through [`crate::config::Config::flush_stores`]) before the process ends.
pub fn flush() {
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

pub fn load(account: &str) -> Option<String> {
    let account = account.to_owned();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    enqueue(move || {
        let _ = send.send(raw_load(&account));
    });
    receive.recv().ok().flatten()
}

#[allow(dead_code)]
pub fn store(account: &str, token: &str) -> anyhow::Result<()> {
    let account = account.to_owned();
    let token = token.to_owned();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    enqueue(move || {
        let _ = send.send(raw_store(&account, &token));
    });
    match receive.recv() {
        Ok(result) => result,
        Err(_) => Err(anyhow::anyhow!(
            "the credential writer stopped before storing the token"
        )),
    }
}

#[allow(dead_code)]
pub fn delete(account: &str) {
    let account = account.to_owned();
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    enqueue(move || {
        raw_delete(&account);
        let _ = send.send(());
    });
    let _ = receive.recv();
}

/// Queues storing `token`, in order with every other credential operation. Doesn't wait.
pub fn store_ordered(account: String, token: String) {
    enqueue(move || {
        if let Err(err) = raw_store(&account, &token) {
            tracing::error!("failed to store access token: {err:#}");
        }
    });
}

/// Queues deleting an account's token, in order with every other credential operation. Doesn't
/// wait, so a preceding store finishes first and can't land after the delete.
pub fn delete_ordered(account: String) {
    enqueue(move || raw_delete(&account));
}

/// Loads then deletes an account's token as one ordered operation, handing the loaded token to
/// `then` on the credential worker (for a best-effort server-side revoke). Doesn't wait.
pub fn take_and_delete_ordered(account: String, then: impl FnOnce(Option<String>) + Send + 'static) {
    enqueue(move || {
        let token = raw_load(&account);
        raw_delete(&account);
        then(token);
    });
}

fn raw_load(account: &str) -> Option<String> {
    match entry(account).map(|e| e.get_password()) {
        Some(Ok(token)) => return Some(token),
        Some(Err(keyring::Error::NoEntry)) => {}
        Some(Err(err)) => tracing::warn!("credential store unavailable, using file fallback: {err}"),
        None => {}
    }
    std::fs::read_to_string(fallback_path(account))
        .ok()
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}

fn raw_store(account: &str, token: &str) -> anyhow::Result<()> {
    match entry(account).map(|e| e.set_password(token)) {
        Some(Ok(())) => {
            // Don't leave an older plaintext copy behind.
            let _ = std::fs::remove_file(fallback_path(account));
            return Ok(());
        }
        Some(Err(err)) => tracing::warn!("credential store unavailable, using file fallback: {err}"),
        None => {}
    }
    write_private(&fallback_path(account), token)
}

fn raw_delete(account: &str) {
    if let Some(entry) = entry(account) {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(err) => tracing::warn!("failed to delete stored token: {err}"),
        }
    }
    let _ = std::fs::remove_file(fallback_path(account));
}

fn entry(account: &str) -> Option<Entry> {
    match Entry::new(SERVICE, account) {
        Ok(entry) => Some(entry),
        Err(err) => {
            tracing::debug!("no credential store: {err}");
            None
        }
    }
}

fn fallback_path(account: &str) -> PathBuf {
    let file = account.replace(['/', '\\', ':'], "_");
    crate::config::dir().join("tokens").join(file)
}

fn write_private(path: &PathBuf, contents: &str) -> anyhow::Result<()> {
    let dir = path.parent().context("token path has no parent")?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(contents.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(path, contents)?;
    Ok(())
}
