//! Flat structured errors crossing the bridge.
//!
//! Replaces prelocalized strings (RUNE_PORT.md non-negotiable 7): the bridge
//! returns a stable machine `code`, the Fluent `message_id` and its `args`;
//! the shell localizes. Core's [`CoreError`] maps into this shape field-for-field.
//!
//! UniFFI's `#[uniffi(flat_error)]` attribute is deliberately NOT used: in
//! 0.33.0 it lowers only the error's `to_string()` and discards the variant
//! fields (the spike's trap, spikes/uniffi/REPORT.md §5.3). The rich variant
//! keeps `code`/`message_id`/`args` as Kotlin properties.

use std::collections::HashMap;

use tabbyfin_core::CoreError;

/// The one error shape the bridge ever returns.
#[derive(Debug, Clone, thiserror::Error, uniffi::Error)]
pub enum BridgeError {
    #[error("{code} ({message_id}) {args:?}")]
    Coded {
        /// Stable machine code, e.g. "wrong-credentials", "cancelled". Never localized.
        code: String,
        /// Fluent message id for the shell to localize, e.g. "login-wrong-credentials".
        message_id: String,
        /// Localization arguments (an HTTP status, ...). Secret-free by construction:
        /// core never puts tokens, passwords, URLs or response bodies in args.
        args: HashMap<String, String>,
    },
}

impl BridgeError {
    pub fn coded(code: &str, message_id: &str) -> Self {
        Self::Coded {
            code: code.into(),
            message_id: message_id.into(),
            args: HashMap::new(),
        }
    }

    pub fn with_arg(mut self, key: &str, value: &str) -> Self {
        let Self::Coded { args, .. } = &mut self;
        args.insert(key.into(), value.into());
        self
    }

    /// The request was cancelled through `cancel_request`.
    pub fn cancelled() -> Self {
        Self::coded("cancelled", "bridge-error-cancelled")
    }
}

impl From<CoreError> for BridgeError {
    fn from(error: CoreError) -> Self {
        Self::Coded {
            code: error.code,
            message_id: error.message_id,
            args: error.args.into_iter().collect(),
        }
    }
}
