//! The platform credential-store seam.
//!
//! Core's `CredentialStore` trait is blocking and platform-owned ("Shells
//! inject the store (OS keychain, Android Keystore, or a file fallback)").
//! The bridge owns the store so tokens never cross the FFI: sign-in stores
//! the token bridge-side, restore loads it bridge-side.
//!
//! ANDROID SLICE STUBS — not implemented in this host-only skeleton:
//! - the Keystore-backed store (keyring-core + android-native-keyring-store
//!   1.0.0, service "tabbyfin", lazy per-account plaintext fallback mirroring
//!   `crates/app/src/credentials.rs` `raw_*` semantics),
//! - the one-time ndk-context init from Kotlin (the spike's own JNI export;
//!   ndk-context asserts on repeat init),
//! - `cfg(target_os = "android")` linking of those crates.
//!
//! `platform_credential_store` marks the seam with `todo!()` on Android; host
//! tests never touch it — they inject their own store via
//! `AndroidBridge::with_store`.

use std::sync::Arc;

use tabbyfin_core::{CoreError, CredentialStore};

/// ANDROID SLICE STUB: replaced by the Keystore-backed store (see the module
/// doc). Constructing the exported bridge on Android panics here until that
/// slice lands — deliberately loud, never a silent no-op store.
#[cfg(target_os = "android")]
pub fn platform_credential_store() -> Arc<dyn CredentialStore> {
    todo!("Android Keystore CredentialStore + one-time ndk-context init — Android slice")
}

/// Host-only placeholder so the exported constructor links on non-Android
/// targets. Host tests never use it (they inject their own store via
/// `with_store`); it fails loudly rather than silently dropping tokens.
#[cfg(not(target_os = "android"))]
pub fn platform_credential_store() -> Arc<dyn CredentialStore> {
    Arc::new(UnavailableCredentialStore)
}

/// The host placeholder store: loads nothing, refuses stores with a coded
/// error, deletes nothing.
#[cfg(not(target_os = "android"))]
struct UnavailableCredentialStore;

#[cfg(not(target_os = "android"))]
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
