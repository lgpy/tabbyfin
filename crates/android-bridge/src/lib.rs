//! The UniFFI bridge exposing Tabbyfin core's sign-in/restore to the Kotlin
//! Android app — a HOST-TESTED SKELETON (no Android runtime involved).
//!
//! The bridge owns `jellyfin::Client` and core `Session` values; neither they
//! nor any token ever cross the FFI. The exported surface ([`AndroidBridge`]):
//!
//! - `probe_server(request_id, address)` — probe a server address, returning a
//!   mirrored [`ServerInfo`] plus the opaque handle of the bridge-owned client;
//! - `sign_in_with_password(request_id, client_handle, username, password)` —
//!   authenticate on a probed client, returning a mirrored [`SessionInfo`];
//! - `restore_session(request_id, account)` — load the saved token
//!   bridge-side from the platform credential store and classify the restore
//!   ([`RestoreOutcome`]: restored / missing-token / expired / unreachable /
//!   failed, mirroring core `session::RestoreFailure`);
//! - `cancel_request(request_id)` — cancel one in-flight request.
//!
//! All DTOs are mirrored records with explicit units (see [`dto`]); errors are
//! one rich shape, `BridgeError::Coded { code, message_id, args }` — never
//! `#[uniffi(flat_error)]`, which would discard the fields (the spike's trap).
//!
//! ## Async export pattern (spike-proven)
//!
//! Export bodies do validation and registration synchronously, spawn the real
//! work on the bridge-owned Tokio runtime ([`runtime`]), and themselves only
//! await a runtime-agnostic `mpsc` receiver — so they need no Tokio context on
//! whatever thread UniFFI polls them from (the Kotlin coroutine). That is why
//! the `uniffi` "tokio" feature (async-compat) is not enabled.
//!
//! ## Cancellation — read this before wiring Kotlin
//!
//! **Kotlin coroutine cancellation does NOT cancel Rust work.** UniFFI drops
//! the export future, which drops the result channel's receiver;
//! `run_request` notices the listener is gone and stops the work — but that
//! is a backstop, not the mechanism. Every async export MUST be paired with
//! `cancel_request(request_id)` in the shell's cleanup path, using
//! caller-issued request ids.
//!
//! ## Stale-mutation fencing
//!
//! A shell fencing stale responses cannot stop stale work from mutating
//! bridge state (the spike's emulator-found bug: accepted session 1, active
//! session 2). So a newer sign-in/restore claims the one logical session slot
//! IN THE BRIDGE (core `RequestSlot`), cancelling the older request's work
//! generation-checked, and the session-install mutation runs inside
//! `commit_if_current` — ownership check and mutation under ONE lock hold. A
//! late response can never commit over a newer request.
//!
//! ## Boundaries of this slice (honest limits)
//!
//! - Host tests only (wiremock). Kotlin bindings ARE generated and pinned
//!   (`bindings/kotlin/`, freshness-gated by `tests/bindings_freshness.rs`);
//!   NO Gradle, NO emulator, NO Android runtime — those are later slices, and
//!   nothing here claims the generated Kotlin compiles or runs.
//! - Android-specific pieces live behind `cfg(target_os = "android")` in
//!   [`store`]: the Keystore credential store (raw JNI against the
//!   `AndroidKeyStore` provider, AES/GCM, SharedPreferences ciphertext +
//!   plaintext file fallback) and the one-time ndk-context init export.
//!   They are compile-checked for aarch64-linux-android (`cargo ndk
//!   --platform 26 check`) and their decision logic is host-tested through
//!   the generic composite — but NO emulator, NO on-device Keystore behavior
//!   is claimed.
//! - No real server: all network behavior is against wiremock mocks.
//! - Account/config persistence (accounts.toml), sign-out and token removal
//!   on expiry are not wired; token policy stays with the shell.
//! - The `bridge-error-*` message ids are new and need Fluent catalog entries
//!   in a later slice (crates/i18n is untouched here); all ids mapped from
//!   core already exist in the catalogs.

mod accounts;
mod api;
mod dto;
mod error;
mod live;
mod phone;
mod requests;
mod runtime;
mod store;

pub use accounts::*;
pub use api::AndroidBridge;
pub use dto::{CodedFailure, RestoreOutcome, RestoreResult, SavedAccount, ServerInfo, SessionInfo};
pub use error::BridgeError;
pub use live::*;
pub use phone::*;

// Generates the FFI scaffolding from the proc-macro metadata. The namespace
// defaults to the crate name; the Kotlin package and library name are set in
// `uniffi.toml` (read by the bindgen, see `src/bin/uniffi-bindgen.rs`).
uniffi::setup_scaffolding!();
