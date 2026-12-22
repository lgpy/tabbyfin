//! The platform credential-store seam.
//!
//! Core's `CredentialStore` trait is blocking and platform-owned ("Shells
//! inject the store (OS keychain, Android Keystore, or a file fallback)").
//! The bridge owns the store so tokens never cross the FFI: sign-in stores
//! the token bridge-side, restore loads it bridge-side.
//!
//! - Host: [`platform_credential_store`] returns [`UnavailableCredentialStore`],
//!   a placeholder that fails loudly (coded error on store, error logs) rather
//!   than silently dropping tokens. Host tests never touch it — they inject
//!   their own store via `AndroidBridge::with_store`.
//! - Android (`cfg(target_os = "android")`): [`platform_credential_store`]
//!   returns the Keystore-backed store (`hybrid::KeystoreCredentialStore`)
//!   built on `android::AndroidKeystoreBackend` — raw JNI against the
//!   `AndroidKeyStore` provider (AES/GCM, per-account key), ciphertext in
//!   SharedPreferences, and the plaintext file fallback under
//!   `{filesDir}/tokens/` mirroring `crates/app/src/credentials.rs`'s
//!   `raw_load`/`raw_store`/`raw_delete` semantics exactly (see `hybrid`).
//!   Kotlin must call the one-time ndk-context init export
//!   (`android`, `NdkContext.initOnce(applicationContext)`) BEFORE
//!   constructing the bridge; without it the store degrades to
//!   [`UnavailableCredentialStore`] with a loud error log — never a silent
//!   no-op.
//!
//! No token ever crosses the UniFFI FFI boundary: the store is constructed
//! and used entirely bridge-side.

use std::sync::Arc;

use tabbyfin_core::{CoreError, CredentialStore};

#[cfg(target_os = "android")]
mod android;
#[cfg(any(target_os = "android", test))]
mod codec;
#[cfg(any(target_os = "android", test))]
mod hybrid;

/// The credential service name, mirroring the pinned `SERVICE = "tabbyfin"`
/// of `crates/app/src/credentials.rs`. It names the SharedPreferences file
/// and prefixes every Keystore key alias (`codec::keystore_alias`), so it
/// is part of the persisted format and stays pinned by a test.
#[cfg(any(target_os = "android", test))]
pub(crate) const SERVICE: &str = "tabbyfin";

/// Android: the Keystore-backed store once Kotlin has run the one-time
/// ndk-context init; otherwise the loudly-failing placeholder (see the module
/// doc). Host: always the placeholder.
#[cfg(target_os = "android")]
pub fn platform_credential_store() -> Arc<dyn CredentialStore> {
    match (android::ndk_context_initialized(), android::files_dir()) {
        (true, Some(files_dir)) => Arc::new(hybrid::KeystoreCredentialStore::new(
            Arc::new(android::AndroidKeystoreBackend::new(SERVICE)),
            files_dir.to_path_buf(),
        )),
        _ => {
            tracing::error!(
                "ndk-context is not initialized (Kotlin must call NdkContext.initOnce(\
                 applicationContext) before constructing the bridge); credential operations \
                 will fail loudly"
            );
            Arc::new(UnavailableCredentialStore)
        }
    }
}

/// Host-only placeholder so the exported constructor links on non-Android
/// targets. Host tests never use it (they inject their own store via
/// `with_store`); it fails loudly rather than silently dropping tokens.
#[cfg(not(target_os = "android"))]
pub fn platform_credential_store() -> Arc<dyn CredentialStore> {
    Arc::new(UnavailableCredentialStore)
}

/// The placeholder store: loads nothing, refuses stores with a coded error,
/// deletes nothing. Used on host always, and on Android when the ndk-context
/// init has not run (construction logs a loud error in that case).
struct UnavailableCredentialStore;

impl CredentialStore for UnavailableCredentialStore {
    fn load(&self, _account: &str) -> Option<String> {
        None
    }

    fn store(&self, _account: &str, _token: &str) -> Result<(), CoreError> {
        Err(CoreError::new(
            "credentials-unavailable",
            "bridge-error-credentials-unavailable",
        ))
    }

    fn delete(&self, _account: &str) {}
}

#[cfg(test)]
mod tests {
    use super::SERVICE;

    #[test]
    fn the_keyring_service_name_keeps_its_persisted_format() {
        // Mirrors the pin in crates/app/src/credentials.rs: the service name
        // is part of the persisted format (SharedPreferences file + Keystore
        // alias prefix) and must not drift.
        assert_eq!(SERVICE, "tabbyfin");
    }
}
