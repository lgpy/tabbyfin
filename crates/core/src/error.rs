//! Structured errors shared by core services and their shell bridges.

use std::collections::BTreeMap;
use std::fmt;

/// A stable machine code, a localization message ID, and that message's arguments.
///
/// Core never returns a prelocalized string. Shells choose the locale and render `message_id`
/// with `args`; bridges can preserve all three fields without parsing an error string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreError {
    pub code: String,
    pub message_id: String,
    pub args: BTreeMap<String, String>,
}

impl CoreError {
    pub fn new(code: impl Into<String>, message_id: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message_id: message_id.into(),
            args: BTreeMap::new(),
        }
    }

    pub fn with_arg(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.args.insert(key.into(), value.into());
        self
    }

    /// Maps a Jellyfin client error to the stable error contract shared by shells.
    ///
    /// Only the HTTP status is carried as an argument. Server response bodies, URLs, socket
    /// details, and source error strings stay out of the contract so they cannot leak tokens or
    /// other sensitive data through logs or a bridge.
    pub fn from_jellyfin(error: &jellyfin::Error) -> Self {
        use jellyfin::Error;

        match error {
            Error::InvalidUrl(_) => Self::new("invalid-url", "shell-error-invalid-url"),
            Error::Http(error) => http_error(error.is_timeout(), error.is_connect()),
            Error::ServerStarting => Self::new("server-starting", "shell-error-starting"),
            Error::Unauthorized => Self::new("unauthorized", "shell-error-expired"),
            Error::Forbidden => Self::new("forbidden", "shell-error-forbidden"),
            Error::NotFound => Self::new("not-found", "shell-error-not-found"),
            Error::Status { status, .. } => {
                Self::new("status", "shell-error-status").with_arg("status", status.to_string())
            }
            Error::Stalled => Self::new("stalled", "shell-error-stalled"),
            Error::Socket(_) => Self::new("socket", "shell-error-socket"),
            Error::Proxy(_) => Self::new("proxy", "shell-error-proxy"),
            Error::Decode { .. } => Self::new("decode", "shell-error-decode"),
        }
    }
}

/// The three user-facing HTTP classes, separated so every branch is testable without constructing
/// a platform-specific `reqwest::Error`.
fn http_error(is_timeout: bool, is_connect: bool) -> CoreError {
    if is_timeout {
        CoreError::new("timeout", "shell-error-timeout")
    } else if is_connect {
        CoreError::new("connect", "shell-error-connect")
    } else {
        CoreError::new("http", "shell-error-broken")
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.code, self.message_id)?;
        if !self.args.is_empty() {
            write!(f, " {:?}", self.args)?;
        }
        Ok(())
    }
}

impl std::error::Error for CoreError {}

#[cfg(test)]
mod tests {
    use jellyfin::Error;

    use super::{CoreError, http_error};

    #[test]
    fn coded_errors_keep_their_message_and_arguments_structured() {
        let error = CoreError::new("server", "shell-error-status").with_arg("status", "500");
        assert_eq!(error.code, "server");
        assert_eq!(error.message_id, "shell-error-status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
    }

    #[test]
    fn jellyfin_errors_keep_stable_codes_and_message_ids() {
        let decode_source = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
        for (error, code, message_id) in [
            (
                Error::InvalidUrl("bad".into()),
                "invalid-url",
                "shell-error-invalid-url",
            ),
            (Error::ServerStarting, "server-starting", "shell-error-starting"),
            (Error::Unauthorized, "unauthorized", "shell-error-expired"),
            (Error::Forbidden, "forbidden", "shell-error-forbidden"),
            (Error::NotFound, "not-found", "shell-error-not-found"),
            (
                Error::Status {
                    status: 503,
                    message: "secret response body".into(),
                },
                "status",
                "shell-error-status",
            ),
            (Error::Stalled, "stalled", "shell-error-stalled"),
            (
                Error::Socket("secret socket detail".into()),
                "socket",
                "shell-error-socket",
            ),
            (Error::Proxy("secret proxy detail".into()), "proxy", "shell-error-proxy"),
            (
                Error::Decode {
                    path: "/Items".into(),
                    source: decode_source,
                },
                "decode",
                "shell-error-decode",
            ),
        ] {
            let mapped = CoreError::from_jellyfin(&error);
            assert_eq!(mapped.code, code);
            assert_eq!(mapped.message_id, message_id);
            if code == "status" {
                assert_eq!(mapped.args.get("status").map(String::as_str), Some("503"));
                assert_eq!(mapped.args.len(), 1, "response bodies stay out of the contract");
            } else {
                assert!(mapped.args.is_empty(), "{code} carried unexpected arguments");
            }
        }
    }

    #[test]
    fn http_errors_cover_timeout_connect_and_other_failures() {
        for (is_timeout, is_connect, code, message_id) in [
            (true, false, "timeout", "shell-error-timeout"),
            (false, true, "connect", "shell-error-connect"),
            (false, false, "http", "shell-error-broken"),
        ] {
            let mapped = http_error(is_timeout, is_connect);
            assert_eq!(mapped.code, code);
            assert_eq!(mapped.message_id, message_id);
            assert!(mapped.args.is_empty());
        }
    }
}
