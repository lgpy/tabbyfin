//! Access token storage. Uses the OS credential store (Keychain, Windows Credential Manager,
//! Secret Service). Where none is available, for example WSL or a minimal Linux session without
//! a Secret Service daemon, falls back to a file only the current user can read.
//!
//! The platform store lives here; `tabbyfin-core` owns the ordered worker and the file-fallback
//! helpers. All operations run in order on one blocking worker thread, so a sign-in's token store
//! can't land after a later delete. The public functions block until their operation completes;
//! call them off the main thread (or use the *_ordered variants, which queue without waiting).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use keyring::Entry;
use tabbyfin_core::CoreError;
use tabbyfin_core::credentials::{CredentialStore, Credentials, fallback_path_in, read_fallback, write_private};

const SERVICE: &str = "tabbyfin";

struct KeyringFileStore;

impl CredentialStore for KeyringFileStore {
    fn load(&self, account: &str) -> Option<String> {
        raw_load(account)
    }

    fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
        raw_store(account, token).map_err(|err| {
            CoreError::new("credential-store", "shell-error-credentials").with_arg("detail", format!("{err:#}"))
        })
    }

    fn delete(&self, account: &str) {
        raw_delete(account);
    }
}

static CREDENTIALS: OnceLock<Credentials> = OnceLock::new();

pub(crate) fn credentials() -> &'static Credentials {
    CREDENTIALS.get_or_init(|| Credentials::new(Arc::new(KeyringFileStore)))
}

pub fn load(account: &str) -> Option<String> {
    credentials().load(account)
}

#[allow(dead_code)]
pub fn store(account: &str, token: &str) -> anyhow::Result<()> {
    credentials().store(account, token).map_err(|err| anyhow::anyhow!(err))
}

#[allow(dead_code)]
pub fn delete(account: &str) {
    credentials().delete(account);
}

/// Queues deleting an account's token, in order with every other credential operation. Doesn't
/// wait, so a preceding store finishes first and can't land after the delete.
pub fn delete_ordered(account: String) {
    credentials().delete_ordered(account);
}

fn raw_load(account: &str) -> Option<String> {
    match entry(account).map(|e| e.get_password()) {
        Some(Ok(token)) => return Some(token),
        Some(Err(keyring::Error::NoEntry)) => {}
        Some(Err(err)) => tracing::warn!("credential store unavailable, using file fallback: {err}"),
        None => {}
    }
    read_fallback(&fallback_path(account))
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
    fallback_path_in(&crate::config::dir(), account)
}

#[cfg(test)]
mod tests {
    use super::SERVICE;

    #[test]
    fn the_keyring_service_name_keeps_its_persisted_format() {
        // The fallback helpers moved to core; the service name stays here and stays pinned.
        assert_eq!(SERVICE, "tabbyfin");
    }
}
