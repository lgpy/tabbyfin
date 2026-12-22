//! Access token storage for the Rune shell. Uses the OS credential store (Keychain, Windows
//! Credential Manager, Secret Service); where none is available, for example WSL or a minimal
//! Linux session without a Secret Service daemon, falls back to a file only the current user can
//! read.
//!
//! The service name, the account keys, and the fallback files are IDENTICAL to the egui app's
//! (`crates/app/src/credentials.rs`): both shells read and write the same entries, which is what
//! lets a sign-in made in one shell be seen by the other. The account keys themselves are
//! computed by `tabbyfin-core` (`SavedServer::credential_account`), so they cannot drift. The
//! fallback policy mirrors the app's: a keyring hit wins; a missing entry or an unavailable store
//! reads the fallback file; a successful store removes any older fallback copy; a delete removes
//! both.
//!
//! The OS store sits behind [`PlatformStore`] so tests can stand in for a machine with no
//! credential store (exercising the real fallback policy) or record the exact service, account
//! and token a store would receive. `tabbyfin-core` owns the ordered worker and the file-fallback
//! helpers; all operations run in order on that one worker.

use std::path::PathBuf;
use std::sync::Arc;

use tabbyfin_core::CoreError;
use tabbyfin_core::credentials::{CredentialStore, fallback_path_in, read_fallback, write_private};

/// The service name the OS credential store files tokens under. Pinned to the egui app's
/// (`crates/app/src/credentials.rs`): changing it would sign every existing install out.
pub const SERVICE: &str = "tabbyfin";

/// The OS credential store boundary. `Ok(None)` from [`PlatformStore::load`] means the store
/// answered and has no entry for the account; `Err` means no store answered at all, which the
/// file fallback covers. The error string is for logs only; tokens never appear in it.
pub trait PlatformStore: Send + Sync + 'static {
    fn load(&self, service: &str, account: &str) -> Result<Option<String>, String>;
    fn store(&self, service: &str, account: &str, token: &str) -> Result<(), String>;
    /// `Ok(())` whether the entry existed or not; `Err` when no store answered.
    fn delete(&self, service: &str, account: &str) -> Result<(), String>;
}

/// The keyring crate over the OS store (Keychain, Windows Credential Manager, Secret Service).
struct KeyringStore;

impl PlatformStore for KeyringStore {
    fn load(&self, service: &str, account: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(service, account).map_err(|err| err.to_string())?;
        match entry.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    }

    fn store(&self, service: &str, account: &str, token: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(service, account).map_err(|err| err.to_string())?;
        entry.set_password(token).map_err(|err| err.to_string())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(service, account).map_err(|err| err.to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    }
}

/// The shell's credential store: the OS store over the keyring crate, with the app's file
/// fallback policy. Construct one with [`KeyringFileStore::system`] in production; tests inject
/// a [`PlatformStore`] and a config directory with [`KeyringFileStore::with_platform`].
pub struct KeyringFileStore {
    platform: Arc<dyn PlatformStore>,
    config_dir: PathBuf,
}

impl KeyringFileStore {
    /// The production store: the OS keyring, falling back to private token files under the
    /// config directory — the same places the egui app reads and writes.
    pub fn system() -> Self {
        Self {
            platform: Arc::new(KeyringStore),
            config_dir: tabbyfin_core::config::dir(),
        }
    }

    /// A store over an explicit platform boundary and config directory, for tests.
    pub fn with_platform(platform: Arc<dyn PlatformStore>, config_dir: PathBuf) -> Self {
        Self { platform, config_dir }
    }

    fn fallback_path(&self, account: &str) -> PathBuf {
        fallback_path_in(&self.config_dir, account)
    }

    fn raw_load(&self, account: &str) -> Option<String> {
        match self.platform.load(SERVICE, account) {
            Ok(Some(token)) => return Some(token),
            Ok(None) => {}
            Err(err) => tracing::warn!("credential store unavailable, using file fallback: {err}"),
        }
        read_fallback(&self.fallback_path(account))
    }

    fn raw_store(&self, account: &str, token: &str) -> anyhow::Result<()> {
        match self.platform.store(SERVICE, account, token) {
            Ok(()) => {
                // Don't leave an older plaintext copy behind.
                let _ = std::fs::remove_file(self.fallback_path(account));
                return Ok(());
            }
            Err(err) => tracing::warn!("credential store unavailable, using file fallback: {err}"),
        }
        write_private(&self.fallback_path(account), token)
    }

    fn raw_delete(&self, account: &str) {
        if let Err(err) = self.platform.delete(SERVICE, account) {
            tracing::warn!("failed to delete stored token: {err}");
        }
        let _ = std::fs::remove_file(self.fallback_path(account));
    }
}

impl CredentialStore for KeyringFileStore {
    fn load(&self, account: &str) -> Option<String> {
        self.raw_load(account)
    }

    fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
        self.raw_store(account, token).map_err(|err| {
            CoreError::new("credential-store", "shell-error-credentials").with_arg("detail", format!("{err:#}"))
        })
    }

    fn delete(&self, account: &str) {
        self.raw_delete(account);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use tabbyfin_core::credentials::{CredentialStore, fallback_path_in, read_fallback};

    use super::{KeyringFileStore, PlatformStore, SERVICE};

    /// Every call the store would make of the OS, with its service, account and token.
    #[derive(Default)]
    struct RecordingStore {
        calls: Mutex<Vec<(String, String, String, String)>>,
    }

    impl RecordingStore {
        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.calls.lock().expect("the recording is not poisoned").clone()
        }
    }

    impl PlatformStore for RecordingStore {
        fn load(&self, service: &str, account: &str) -> Result<Option<String>, String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "load".into(),
                service.into(),
                account.into(),
                String::new(),
            ));
            Ok(None)
        }

        fn store(&self, service: &str, account: &str, token: &str) -> Result<(), String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "store".into(),
                service.into(),
                account.into(),
                token.into(),
            ));
            Ok(())
        }

        fn delete(&self, service: &str, account: &str) -> Result<(), String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "delete".into(),
                service.into(),
                account.into(),
                String::new(),
            ));
            Ok(())
        }
    }

    /// No OS store answered, as on WSL without a Secret Service daemon.
    struct NoStore;

    impl PlatformStore for NoStore {
        fn load(&self, _: &str, _: &str) -> Result<Option<String>, String> {
            Err("no credential store".into())
        }
        fn store(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Err("no credential store".into())
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), String> {
            Err("no credential store".into())
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("tabbyfin-rune-shell-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a temporary config directory");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_keyring_service_name_keeps_the_egui_apps_persisted_format() {
        // The same pin the egui app keeps in crates/app/src/credentials.rs: both shells file
        // tokens under this one service name.
        assert_eq!(SERVICE, "tabbyfin");
    }

    #[test]
    fn a_store_goes_to_the_os_boundary_with_the_shared_service_and_account_key() {
        let temp = TempDir::new("recording");
        let recording = Arc::new(RecordingStore::default());
        let store = KeyringFileStore::with_platform(recording.clone(), temp.0.clone());

        store
            .store("server/user", "secret-token")
            .expect("the OS store accepts the token");
        assert_eq!(
            recording.calls(),
            [(
                "store".to_string(),
                "tabbyfin".to_string(),
                "server/user".to_string(),
                "secret-token".to_string()
            )],
            "the exact service name and account key the egui app files under"
        );
        assert_eq!(store.load("server/user"), None, "the recording store has no entry");

        store.delete("server/user");
        assert_eq!(recording.calls().last().unwrap().0, "delete");
        assert_eq!(recording.calls().last().unwrap().1, "tabbyfin");
        assert_eq!(recording.calls().last().unwrap().2, "server/user");
    }

    #[test]
    fn an_unavailable_store_falls_back_to_the_apps_token_file() {
        let temp = TempDir::new("fallback");
        let store = KeyringFileStore::with_platform(Arc::new(NoStore), temp.0.clone());
        let account = "server/user";
        let path = fallback_path_in(&temp.0, account);
        assert_eq!(
            path,
            temp.0.join("tokens").join("server_user"),
            "the app's file mapping"
        );

        // A sign-in in this shell writes the file the egui app's fallback reads.
        store
            .store(account, "secret-token")
            .expect("the fallback file is writable");
        assert_eq!(
            std::fs::read(&path).expect("the token file").as_slice(),
            b"secret-token"
        );
        assert_eq!(read_fallback(&path).as_deref(), Some("secret-token"));
        assert_eq!(store.load(account).as_deref(), Some("secret-token"));

        // A token file the egui app's fallback wrote reads back through this shell's adapter.
        std::fs::write(&path, "egui-token").expect("the app's token file");
        assert_eq!(store.load(account).as_deref(), Some("egui-token"));

        store.delete(account);
        assert!(!path.exists(), "the delete removes the fallback file too");
        assert_eq!(store.load(account), None);
    }

    #[test]
    fn a_successful_os_store_removes_an_older_fallback_copy() {
        let temp = TempDir::new("stale-fallback");
        let store = KeyringFileStore::with_platform(Arc::new(RecordingStore::default()), temp.0.clone());
        let path = fallback_path_in(&temp.0, "server/user");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "stale-plaintext").unwrap();

        store
            .store("server/user", "secret-token")
            .expect("the OS store accepts the token");
        assert!(!path.exists(), "no older plaintext copy is left behind");
    }
}
