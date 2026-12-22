//! Signed-in session identity and saved-session restore policy shared by shells.

use std::time::Duration;

use jellyfin::models::{PublicSystemInfo, UserDto};
use jellyfin::{Client, Error};

use crate::CoreError;

/// A signed-in user on a server.
#[derive(Clone)]
pub struct Session {
    /// Authenticated client.
    pub client: Client,
    pub user: UserDto,
    pub server: PublicSystemInfo,
}

impl Session {
    /// This user on this server, as [`crate::config::SavedServer::credential_account`].
    pub fn account_key(&self) -> String {
        crate::config::account_key(self.server.id.as_deref().unwrap_or_default(), &self.user.id)
    }
}

/// Why restoring a saved session failed, with the token policy each case requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreFailure {
    /// No stored token was available; there is no request error to render.
    MissingToken,
    /// The server rejected the token; the shell must remove it and end the session.
    Expired(CoreError),
    /// The server could not be reached; the shell may keep the token and reconnect offline.
    Unreachable(CoreError),
    /// Another request or client failure; the shell keeps its existing error policy.
    Failed(CoreError),
}

impl RestoreFailure {
    /// The structured request error, or None when no token was stored.
    pub fn core_error(&self) -> Option<&CoreError> {
        match self {
            Self::MissingToken => None,
            Self::Expired(error) | Self::Unreachable(error) | Self::Failed(error) => Some(error),
        }
    }
}

/// Classifies a restore error without performing I/O or changing credentials.
///
/// HTTP transport failures and ServerStarting are unreachable; Unauthorized alone is expired.
/// Every request error retains its stable structured code, message ID, and arguments.
pub fn classify_restore_failure(error: Option<&Error>) -> RestoreFailure {
    let Some(error) = error else {
        return RestoreFailure::MissingToken;
    };
    match error {
        Error::Unauthorized => RestoreFailure::Expired(CoreError::from_jellyfin(error)),
        Error::Http(_) | Error::ServerStarting => RestoreFailure::Unreachable(CoreError::from_jellyfin(error)),
        _ => RestoreFailure::Failed(CoreError::from_jellyfin(error)),
    }
}

const RECONNECT_FIRST: Duration = Duration::from_secs(10);
const RECONNECT_MAX: Duration = Duration::from_secs(60);

/// Delay state for retrying an offline saved-session restore.
///
/// The first attempt is due after ten seconds. Each retryable failure doubles the delay up to one
/// minute; expired tokens are classified separately and must not be retried through this type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconnectBackoff {
    wait: Duration,
}

impl ReconnectBackoff {
    pub fn new() -> Self {
        Self::default()
    }

    /// The currently scheduled delay.
    pub fn wait(&self) -> Duration {
        self.wait
    }

    /// Records a retryable failure and returns the next delay.
    pub fn failed(&mut self) -> Duration {
        self.wait = self.wait.saturating_mul(2).min(RECONNECT_MAX);
        self.wait
    }
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        Self { wait: RECONNECT_FIRST }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::models::{PublicSystemInfo, UserDto};
    use jellyfin::{Client, ClientInfo, Error};

    use super::{ReconnectBackoff, RestoreFailure, Session, classify_restore_failure};

    fn client(url: &str) -> Client {
        Client::new(
            url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "session-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the URL parses")
    }

    #[test]
    fn session_account_key_preserves_the_credential_identity() {
        let mut session = Session {
            client: client("http://localhost:8096"),
            user: UserDto {
                id: "user".into(),
                name: "dev".into(),
                server_id: Some("server".into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: PublicSystemInfo {
                id: Some("server".into()),
                server_name: Some("test".into()),
                version: Some("12.2.0".into()),
                product_name: None,
                local_address: None,
                startup_wizard_completed: None,
            },
        };
        assert_eq!(session.account_key(), "server/user");
        session.server.id = None;
        assert_eq!(session.account_key(), "/user");
    }

    #[test]
    fn restore_failures_keep_token_policy_and_structured_errors() {
        let missing = classify_restore_failure(None);
        assert_eq!(missing, RestoreFailure::MissingToken);
        assert_eq!(missing.core_error(), None);

        let expired = classify_restore_failure(Some(&Error::Unauthorized));
        assert!(matches!(&expired, RestoreFailure::Expired(error) if error.code == "unauthorized"));
        assert_eq!(
            expired.core_error().map(|error| error.message_id.as_str()),
            Some("shell-error-expired")
        );

        let starting = classify_restore_failure(Some(&Error::ServerStarting));
        assert!(matches!(&starting, RestoreFailure::Unreachable(error) if error.code == "server-starting"));
        assert_eq!(
            starting.core_error().map(|error| error.message_id.as_str()),
            Some("shell-error-starting")
        );

        let failed = classify_restore_failure(Some(&Error::Status {
            status: 500,
            message: "secret response body".into(),
        }));
        let RestoreFailure::Failed(error) = &failed else {
            panic!("a server status is neither an expired token nor an unreachable server");
        };
        assert_eq!(error.code, "status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{error:?}").contains("secret response body"));
    }

    #[tokio::test]
    async fn http_restore_failures_are_unreachable() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local address");
        let url = format!("http://{}", listener.local_addr().expect("the local address"));
        drop(listener);

        let error = client(&url)
            .public_info()
            .await
            .expect_err("the closed local port refuses the connection");
        assert!(matches!(error, Error::Http(_)), "{error:?}");
        assert!(matches!(
            classify_restore_failure(Some(&error)),
            RestoreFailure::Unreachable(_)
        ));
    }

    #[test]
    fn reconnect_backoff_doubles_to_one_minute() {
        let mut backoff = ReconnectBackoff::new();
        assert_eq!(backoff.wait(), Duration::from_secs(10));
        for expected in [20, 40, 60, 60] {
            assert_eq!(backoff.failed(), Duration::from_secs(expected));
            assert_eq!(backoff.wait(), Duration::from_secs(expected));
        }
        backoff.wait = Duration::MAX;
        assert_eq!(backoff.failed(), Duration::from_secs(60));
    }
}
