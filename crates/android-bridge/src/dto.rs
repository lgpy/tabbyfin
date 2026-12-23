//! Mirrored DTOs crossing the bridge, with explicit units.
//!
//! The bridge owns `jellyfin::Client` and `tabbyfin_core::session::Session`;
//! neither they nor any token ever cross the FFI — only these records and
//! opaque bridge-owned handles do. Units, per field:
//!
//! - `*_handle`: opaque `u64` issued by the bridge, valid for the process
//!   lifetime; meaningless outside it. Clients and sessions never cross FFI.
//! - `url`: the normalized server base URL as a string; retains a
//!   reverse-proxy subpath and trailing slash (core `Session::saved_server`).
//! - `version`: the server software version string, e.g. "12.2.0", as
//!   reported by `/System/Info/Public` (already validated as supported by the
//!   probe).
//! - `account_key`: the credential identity `"{server_id}/{user_id}"`
//!   (core `config::account_key`). It is NOT the token; tokens never appear
//!   in any DTO.
//! - `request_id`: the caller-issued id echoed back so the shell can fence
//!   stale responses (spike pattern; the bridge additionally fences the
//!   state mutation itself, see `api.rs`).

use std::collections::HashMap;

use tabbyfin_core::CoreError;

/// A probed Jellyfin server, plus the opaque handle of the bridge-owned
/// client the sign-in flow continues with.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ServerInfo {
    /// The caller-issued request id, echoed back for shell-side fencing.
    pub request_id: u64,
    /// Opaque handle of the bridge-owned (unauthenticated) client.
    pub client_handle: u64,
    /// The server's id; empty when the server did not report one.
    pub server_id: String,
    /// The server's display name; missing on older servers.
    pub server_name: Option<String>,
    /// The server software version string, e.g. "12.2.0".
    pub version: String,
    /// The normalized base URL of the server.
    pub url: String,
    /// The host the server line shows: plain HTTP keeps its scheme.
    pub host: String,
    /// The address named no scheme and only plain HTTP answered, so the user must say yes before
    /// credentials are typed.
    pub unencrypted: bool,
}

/// A server found on the local network by discovery.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DiscoveredServerInfo {
    pub address: String,
    pub id: String,
    pub name: String,
}

/// A signed-in session's mirrored identity. Contains no token.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SessionInfo {
    /// The caller-issued request id, echoed back for shell-side fencing.
    pub request_id: u64,
    /// Opaque handle of the bridge-owned authenticated session.
    pub session_handle: u64,
    pub user_id: String,
    pub username: String,
    /// The server's id; empty when the server did not report one.
    pub server_id: String,
    /// The server's display name; missing on older servers.
    pub server_name: Option<String>,
    /// The normalized base URL of the server.
    pub url: String,
    /// The credential identity `"{server_id}/{user_id}"` — not the token.
    pub account_key: String,
}

/// A saved account record, mirroring core `config::SavedServer` (all-string
/// fields, UniFFI-ready per the design report's readiness table). The bridge
/// derives the credential account key from `server_id`/`user_id`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SavedAccount {
    /// The normalized base URL of the server.
    pub url: String,
    pub server_id: String,
    pub user_id: String,
    pub username: String,
    /// The server's display name; missing in configs from before multiple
    /// accounts.
    pub server_name: Option<String>,
    /// The credential identity `"{server_id}/{user_id}"` (core
    /// `SavedServer::credential_account`). Not the token.
    pub account_key: String,
}

/// What choosing a saved account should do to the session parked behind
/// the sign-in form (core `session::AccountUse`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AccountUse {
    /// The selected account is the parked one; return to that existing session.
    ResumeParked,
    /// End the current and parked sessions and restore the selected account.
    Switch,
}

/// Which existing sessions a forgotten account occupies (core
/// `session::AccountForget`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct AccountForget {
    pub was_current: bool,
    pub was_parked: bool,
}




/// The result of authorising another device's Quick Connect code.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AuthoriseOutcome {
    /// The other device is signed in.
    Done,
    /// Quick Connect is turned off on this server.
    Off,
    /// The request failed; the shell renders the coded message.
    Failed { error: CodedFailure },
}

/// The coded failure carried by a [`RestoreOutcome`] classification: the same
/// three fields as [`crate::error::BridgeError::Coded`], as a record so it can
/// ride inside an enum payload.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CodedFailure {
    /// Stable machine code, e.g. "unauthorized", "connect". Never localized.
    pub code: String,
    /// Fluent message id for the shell to localize.
    pub message_id: String,
    /// Localization arguments. Secret-free by construction.
    pub args: HashMap<String, String>,
}

impl From<CoreError> for CodedFailure {
    fn from(error: CoreError) -> Self {
        Self {
            code: error.code,
            message_id: error.message_id,
            args: error.args.into_iter().collect(),
        }
    }
}

/// Why a saved-session restore ended, with the token policy each case
/// requires — a direct mirror of core `session::RestoreFailure`.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum RestoreOutcome {
    /// The saved token still works; the session is installed and current.
    Restored { session: SessionInfo },
    /// No stored token was available; no request was made.
    MissingToken,
    /// The server rejected the token; the shell must remove it and end the
    /// session.
    Expired { error: CodedFailure },
    /// The server could not be reached; the shell may keep the token and
    /// reconnect offline.
    Unreachable { error: CodedFailure },
    /// Another request or client failure; the shell keeps its existing error
    /// policy.
    Failed { error: CodedFailure },
}

/// The result of a restore request: the caller-issued id echoed back, plus
/// the classification.
#[derive(Debug, Clone, uniffi::Record)]
pub struct RestoreResult {
    /// The caller-issued request id, echoed back for shell-side fencing.
    pub request_id: u64,
    pub outcome: RestoreOutcome,
}
