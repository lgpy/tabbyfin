//! Access token storage. Uses the OS credential store (Keychain, Windows Credential Manager,
//! Secret Service). Where none is available, for example WSL or a minimal Linux session without
//! a Secret Service daemon, falls back to a file only the current user can read.
//!
//! The platform store lives here; `tabbyfin-core` owns the ordered worker. All operations run in
//! order on one blocking worker thread, so a sign-in's token store can't land after a later
//! delete. The public functions block until their operation completes; call them off the main
//! thread (or use the *_ordered variants, which queue without waiting).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::Context;
use keyring::Entry;
use tabbyfin_core::CoreError;
use tabbyfin_core::credentials::{CredentialStore, Credentials};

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

fn credentials() -> &'static Credentials {
    CREDENTIALS.get_or_init(|| Credentials::new(Arc::new(KeyringFileStore)))
}

/// Waits, bounded, for all queued credential writes and deletes to finish. The close hook calls
/// this (through [`crate::config::Config::flush_stores`]) before the process ends.
pub fn flush() {
    credentials().flush();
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

/// Queues storing `token`, in order with every other credential operation. Doesn't wait.
pub fn store_ordered(account: String, token: String) {
    credentials().store_ordered(account, token);
}

/// Queues deleting an account's token, in order with every other credential operation. Doesn't
/// wait, so a preceding store finishes first and can't land after the delete.
pub fn delete_ordered(account: String) {
    credentials().delete_ordered(account);
}

/// Loads then deletes an account's token as one ordered operation, handing the loaded token to
/// `then` on the credential worker (for a best-effort server-side revoke). Doesn't wait.
pub fn take_and_delete_ordered(account: String, then: impl FnOnce(Option<String>) + Send + 'static) {
    credentials().take_and_delete_ordered(account, then);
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

fn fallback_path_in(config_dir: &Path, account: &str) -> PathBuf {
    let file = account.replace(['/', '\\', ':'], "_");
    config_dir.join("tokens").join(file)
}

fn read_fallback(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|token| token.trim().to_owned())
        .filter(|token| !token.is_empty())
}

fn write_private(path: &Path, contents: &str) -> anyhow::Result<()> {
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{SERVICE, fallback_path_in, read_fallback, write_private};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("tabbyfin-credentials-{}-{sequence}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn credential_names_and_fallback_paths_keep_their_persisted_format() {
        assert_eq!(SERVICE, "tabbyfin");
        let config = Path::new("config");
        assert_eq!(
            fallback_path_in(config, "server/user:name\\part"),
            config.join("tokens").join("server_user_name_part")
        );
    }

    #[test]
    fn private_fallback_files_round_trip_and_filter_blank_tokens() {
        let temp = TempDir::new();
        let path = temp.0.join("tokens").join("account");
        write_private(&path, "  secret\n").unwrap();
        assert_eq!(read_fallback(&path).as_deref(), Some("secret"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(
                std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }

        write_private(&path, " \n").unwrap();
        assert!(read_fallback(&path).is_none());
    }
}
