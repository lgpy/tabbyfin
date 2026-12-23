//! The Keystore + plaintext-fallback composite store.
//!
//! Semantics mirror production the egui app's `credentials.rs`
//! `raw_load`/`raw_store`/`raw_delete` exactly (the app's keyring `Entry`
//! plays the role of [`KeystoreBackend`] here):
//!
//! - **load** (`raw_load`): Keystore first; `NoEntry` (backend `Ok(None)`) OR
//!   any Keystore error (logged as a warning) falls through to the plaintext
//!   file fallback; the fallback read is infallible (IO errors and blank
//!   contents both read as `None`, via core's `read_fallback`).
//! - **store** (`raw_store`): Keystore success removes any older plaintext
//!   copy best-effort and returns `Ok`; Keystore failure is logged and the
//!   plaintext write's result is returned — so a Keystore failure with a
//!   successful fallback write returns **Ok** (degraded mode is visible via
//!   the log, not via this `Err`). Only a failed fallback write returns `Err`,
//!   mapped to the same coded `CoreError` the app uses.
//! - **delete** (`raw_delete`): best-effort — Keystore delete errors are
//!   logged and swallowed, the plaintext removal is always attempted and its
//!   errors ignored.
//!
//! The fallback path is core's `fallback_path_in(fallback_dir, account)` —
//! `{fallback_dir}/tokens/<account with / \\ : replaced by _>` — byte-identical
//! to the app's, so plaintext tokens written by older installs keep working
//! (and are migrated on the next successful Keystore store, which removes the
//! plaintext copy). There is deliberately NO load-time migration: production
//! `raw_load` never rewrites on read, and this mirrors it.
//!
//! The composite is generic over [`KeystoreBackend`] so the decision logic
//! above is host-testable with an in-memory fake — the JNI backend itself
//! (`android` module) is `cfg(target_os = "android")`-only and never mocked
//! on host.

use std::path::PathBuf;
use std::sync::Arc;

use tabbyfin_core::credentials::{fallback_path_in, read_fallback, write_private};
use tabbyfin_core::{CoreError, CredentialStore};

/// A Keystore-side failure. Every variant carries a STATIC tag only: error
/// strings must never echo key material, token bytes, or Java exception
/// messages (which could embed data), so the backend maps each failure site
/// to a fixed tag instead of forwarding `Display` output.
#[derive(Debug)]
pub(crate) enum StoreError {
    /// The one-time ndk-context init has not run (Kotlin side).
    ContextNotInitialized,
    /// A JNI call failed; the tag names the call site.
    Jni(&'static str),
    /// A crypto operation failed (encrypt/decrypt/key generation).
    Crypto(&'static str),
    /// The stored ciphertext blob failed to decode or validate.
    Codec(&'static str),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ContextNotInitialized => write!(f, "ndk-context not initialized"),
            Self::Jni(tag) => write!(f, "JNI call failed: {tag}"),
            Self::Crypto(tag) => write!(f, "crypto operation failed: {tag}"),
            Self::Codec(tag) => write!(f, "ciphertext codec failed: {tag}"),
        }
    }
}

/// Attach-level JNI failures (the thread could not be attached to the VM).
/// Call sites inside the backend map their own errors to per-site tags and
/// never rely on this conversion.
#[cfg(target_os = "android")]
impl From<jni::errors::Error> for StoreError {
    fn from(_: jni::errors::Error) -> Self {
        Self::Jni("vm-attach")
    }
}

/// The Keystore-side primitive behind the composite: account-keyed
/// load/store/delete against the platform keystore. `Ok(None)` from `load`
/// is the keyring `NoEntry` equivalent (falls through to the plaintext
/// fallback); `Err` is any real failure (logged, then fallback).
pub(crate) trait KeystoreBackend: Send + Sync {
    fn load(&self, account: &str) -> Result<Option<String>, StoreError>;
    fn store(&self, account: &str, token: &str) -> Result<(), StoreError>;
    /// `Ok(())` covers both "deleted" and "nothing was there" (the keyring
    /// `NoEntry` equivalent); `Err` is a real failure the composite logs and
    /// swallows (best-effort delete).
    fn delete(&self, account: &str) -> Result<(), StoreError>;
}

/// The platform credential store on Android: Keystore primary + plaintext
/// file fallback, with production `raw_*` semantics (see the module doc).
pub(crate) struct KeystoreCredentialStore {
    backend: Arc<dyn KeystoreBackend>,
    fallback_dir: PathBuf,
}

impl KeystoreCredentialStore {
    pub(crate) fn new(backend: Arc<dyn KeystoreBackend>, fallback_dir: PathBuf) -> Self {
        Self { backend, fallback_dir }
    }

    fn fallback_path(&self, account: &str) -> PathBuf {
        fallback_path_in(&self.fallback_dir, account)
    }
}

impl CredentialStore for KeystoreCredentialStore {
    fn load(&self, account: &str) -> Option<String> {
        match self.backend.load(account) {
            Ok(Some(token)) => return Some(token),
            Ok(None) => {}
            Err(err) => tracing::warn!("credential store unavailable, using file fallback: {err}"),
        }
        read_fallback(&self.fallback_path(account))
    }

    fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
        match self.backend.store(account, token) {
            Ok(()) => {
                // Don't leave an older plaintext copy behind — best-effort,
                // errors ignored, exactly like production `raw_store`.
                let _ = std::fs::remove_file(self.fallback_path(account));
                Ok(())
            }
            Err(err) => {
                tracing::warn!("credential store unavailable, using file fallback: {err}");
                // Production returns write_private's result here: a
                // successful degraded write is Ok, not the Keystore error.
                write_private(&self.fallback_path(account), token).map_err(|err| {
                    CoreError::new("credential-store", "shell-error-credentials").with_arg("detail", format!("{err:#}"))
                })
            }
        }
    }

    fn delete(&self, account: &str) {
        if let Err(err) = self.backend.delete(account) {
            tracing::warn!("failed to delete stored token: {err}");
        }
        // Always attempted; errors ignored (production best-effort).
        let _ = std::fs::remove_file(self.fallback_path(account));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    /// In-memory Keystore fake with injectable per-operation failures. This
    /// is NOT a JNI mock — the JNI backend is never exercised on host; these
    /// tests pin the composite's fallback decision logic only.
    struct FakeBackend {
        tokens: Mutex<HashMap<String, String>>,
        fail_load: bool,
        fail_store: bool,
        fail_delete: bool,
    }

    impl FakeBackend {
        fn working() -> Self {
            Self {
                tokens: Mutex::new(HashMap::new()),
                fail_load: false,
                fail_store: false,
                fail_delete: false,
            }
        }

        fn failing(fail_load: bool, fail_store: bool, fail_delete: bool) -> Self {
            Self {
                fail_load,
                fail_store,
                fail_delete,
                ..Self::working()
            }
        }
    }

    impl KeystoreBackend for FakeBackend {
        fn load(&self, account: &str) -> Result<Option<String>, StoreError> {
            if self.fail_load {
                return Err(StoreError::Jni("fake-load"));
            }
            Ok(self.tokens.lock().unwrap().get(account).cloned())
        }

        fn store(&self, account: &str, token: &str) -> Result<(), StoreError> {
            if self.fail_store {
                return Err(StoreError::Jni("fake-store"));
            }
            self.tokens.lock().unwrap().insert(account.to_owned(), token.to_owned());
            Ok(())
        }

        fn delete(&self, account: &str) -> Result<(), StoreError> {
            if self.fail_delete {
                return Err(StoreError::Jni("fake-delete"));
            }
            self.tokens.lock().unwrap().remove(account);
            Ok(())
        }
    }

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("tabbyfin-bridge-store-{tag}-{}-{sequence}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> PathBuf {
            self.0.clone()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn composite(backend: FakeBackend, dir: &TempDir) -> KeystoreCredentialStore {
        KeystoreCredentialStore::new(Arc::new(backend), dir.path())
    }

    const ACCOUNT: &str = "http://10.0.2.2:8096/dev";

    #[test]
    fn load_prefers_the_keystore_over_a_stale_plaintext_copy() {
        let dir = TempDir::new("prefer");
        let store = composite(FakeBackend::working(), &dir);
        store.backend.store(ACCOUNT, "keystore-token").unwrap();
        // A stale plaintext copy left by an older install must not win.
        write_private(&store.fallback_path(ACCOUNT), "plaintext-token").unwrap();

        assert_eq!(store.load(ACCOUNT).as_deref(), Some("keystore-token"));
    }

    #[test]
    fn load_falls_back_to_plaintext_when_the_keystore_has_no_entry() {
        let dir = TempDir::new("noentry");
        let store = composite(FakeBackend::working(), &dir);
        write_private(&store.fallback_path(ACCOUNT), "plaintext-token").unwrap();

        assert_eq!(store.load(ACCOUNT).as_deref(), Some("plaintext-token"));
    }

    #[test]
    fn load_falls_back_to_plaintext_when_the_keystore_fails() {
        let dir = TempDir::new("loadfail");
        let store = composite(FakeBackend::failing(true, false, false), &dir);
        write_private(&store.fallback_path(ACCOUNT), "plaintext-token").unwrap();

        assert_eq!(store.load(ACCOUNT).as_deref(), Some("plaintext-token"));
    }

    #[test]
    fn load_returns_none_when_neither_copy_exists() {
        let dir = TempDir::new("empty");
        let store = composite(FakeBackend::working(), &dir);

        assert_eq!(store.load(ACCOUNT), None);
        // A blank fallback file also reads as no token (core read_fallback).
        write_private(&store.fallback_path(ACCOUNT), "  \n").unwrap();
        assert_eq!(store.load(ACCOUNT), None);
    }

    #[test]
    fn store_to_the_keystore_removes_a_stale_plaintext_copy() {
        let dir = TempDir::new("migrate");
        let store = composite(FakeBackend::working(), &dir);
        // The lazy migration path: an older install's plaintext token is
        // replaced by a Keystore store, which removes the plaintext copy.
        write_private(&store.fallback_path(ACCOUNT), "old-plaintext").unwrap();

        store.store(ACCOUNT, "new-token").unwrap();

        assert!(!store.fallback_path(ACCOUNT).exists());
        assert_eq!(store.load(ACCOUNT).as_deref(), Some("new-token"));
    }

    #[test]
    fn store_falls_back_to_plaintext_when_the_keystore_fails() {
        let dir = TempDir::new("storefail");
        let store = composite(FakeBackend::failing(false, true, false), &dir);

        // Degraded mode: the fallback write succeeded, so this is Ok — the
        // Keystore failure is visible via the log, not via this result.
        store.store(ACCOUNT, "token").unwrap();

        assert_eq!(store.load(ACCOUNT).as_deref(), Some("token"));
        assert_eq!(read_fallback(&store.fallback_path(ACCOUNT)).as_deref(), Some("token"));
    }

    #[test]
    fn store_fails_only_when_the_fallback_write_also_fails() {
        let dir = TempDir::new("bothfail");
        let store = composite(FakeBackend::failing(false, true, false), &dir);
        // Block the fallback write: a FILE where the tokens dir must be.
        std::fs::write(dir.path().join("tokens"), "blocker").unwrap();

        let canary = "canary-secret-9f3a7b";
        let err = store.store(ACCOUNT, canary).unwrap_err();
        // No secret material may appear in any error string.
        assert!(!err.to_string().contains(canary));
        assert!(!format!("{err:?}").contains(canary));
    }

    #[test]
    fn store_errors_carry_only_static_tags() {
        // Every variant's Display is a fixed string built from static tags —
        // no error path can echo key material, token bytes, or Java exception
        // messages into a log line. (Also constructs every variant on host,
        // where the JNI backend that builds some of them is cfg'd out.)
        let cases = [
            (StoreError::ContextNotInitialized, "ndk-context not initialized"),
            (StoreError::Jni("some-call"), "JNI call failed: some-call"),
            (StoreError::Crypto("some-op"), "crypto operation failed: some-op"),
            (StoreError::Codec("some-blob"), "ciphertext codec failed: some-blob"),
        ];
        for (err, expected) in cases {
            assert_eq!(err.to_string(), expected);
        }
    }

    #[test]
    fn delete_removes_both_copies() {
        let dir = TempDir::new("delete");
        let store = composite(FakeBackend::working(), &dir);
        store.store(ACCOUNT, "token").unwrap();
        // A stale plaintext copy left by an older install.
        write_private(&store.fallback_path(ACCOUNT), "token").unwrap();

        store.delete(ACCOUNT);

        assert!(!store.fallback_path(ACCOUNT).exists());
        assert_eq!(store.load(ACCOUNT), None);
    }

    #[test]
    fn delete_is_best_effort_with_a_failing_keystore() {
        let dir = TempDir::new("deletefail");
        let store = composite(FakeBackend::failing(false, false, true), &dir);
        write_private(&store.fallback_path(ACCOUNT), "token").unwrap();

        // The Keystore delete fails (logged, swallowed); the plaintext
        // removal still runs.
        store.delete(ACCOUNT);

        assert!(!store.fallback_path(ACCOUNT).exists());
    }
}
