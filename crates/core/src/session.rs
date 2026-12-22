//! Signed-in session identity, authentication, and saved-session restore policy shared by shells.

use std::time::Duration;

use jellyfin::models::{PublicSystemInfo, UserDto};
use jellyfin::{Client, Error};
use serde::{Deserialize, Serialize};

use crate::CoreError;

/// A signed-in user on a server.
#[derive(Clone)]
pub struct Session {
    /// Authenticated client.
    pub client: Client,
    pub user: UserDto,
    pub server: PublicSystemInfo,
}

/// The token-free `session.json` snapshot that lets a shell open an account's downloads offline.
/// Its field names and nested DTOs are the existing on-disk format; the client and token are
/// deliberately not part of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    pub user: UserDto,
    pub server: PublicSystemInfo,
}

impl Session {
    /// This user on this server, as [`crate::config::SavedServer::credential_account`].
    pub fn account_key(&self) -> String {
        crate::config::account_key(self.server.id.as_deref().unwrap_or_default(), &self.user.id)
    }

    /// The account key and access token for the platform credential store, or None when the
    /// client has no token. The pair is sensitive: shells must not log it or put it in URLs.
    pub fn token_credential(&self) -> Option<(String, String)> {
        let token = self.client.token()?;
        Some((self.account_key(), token.to_owned()))
    }

    /// The token-free account record persisted for this session, in the existing `accounts.toml`
    /// format. The normalized base URL retains a reverse-proxy subpath and trailing slash.
    pub fn saved_server(&self) -> crate::config::SavedServer {
        crate::config::SavedServer {
            url: self.client.base_url().to_string(),
            server_id: self.server.id.clone().unwrap_or_default(),
            user_id: self.user.id.clone(),
            username: self.user.name.clone(),
            server_name: self.server.server_name.clone(),
        }
    }

    /// The identity to save for an offline launch, without the authenticated client or token.
    pub fn saved_session(&self) -> SavedSession {
        SavedSession {
            user: self.user.clone(),
            server: self.server.clone(),
        }
    }

    /// Reattaches a shell's client to a saved offline identity.
    pub fn from_saved_session(client: Client, saved: SavedSession) -> Self {
        Self {
            client,
            user: saved.user,
            server: saved.server,
        }
    }
}

/// Makes the session's account current without writing its credentials again.
///
/// This is the reconnect/restore path. The update merges into the latest settings and queues the
/// existing sign-ins file through [`crate::config::Config::update_and_store_sign_ins`]. The
/// returned account record contains no access token.
pub fn persist_account(session: &Session) -> crate::config::SavedServer {
    let saved = session.saved_server();
    crate::config::Config::update_and_store_sign_ins(|config| config.use_account(saved.clone()));
    saved
}

/// Queues a new session's token and then makes its account current.
///
/// The platform-owned [`crate::credentials::Credentials`] queue keeps this store ordered before
/// later deletes. Account persistence is the same fresh-load merge as [`persist_account`], and
/// the returned record contains no access token.
pub fn persist_sign_in(session: &Session, credentials: &crate::credentials::Credentials) -> crate::config::SavedServer {
    if let Some((account, token)) = session.token_credential() {
        credentials.store_ordered(account, token);
    }
    persist_account(session)
}

/// Removes an account from the latest settings, then deletes its token in the ordered queue.
///
/// `on_removed` runs synchronously after the settings write/sign-ins queueing and before credential work,
/// so the shell can clear a stale current-account pointer. `with_token` then runs on the
/// credential worker after the load/delete with the removed token, or None when none was stored;
/// the shell owns any best-effort server revoke, client construction, runtime, and logging.
pub fn remove_account(
    account: &crate::config::SavedServer,
    credentials: &crate::credentials::Credentials,
    on_removed: impl FnOnce(&str),
    with_token: impl FnOnce(Option<String>) + Send + 'static,
) {
    let key = account.credential_account();
    crate::config::Config::update_and_store_sign_ins(|config| config.forget_account(&key));
    on_removed(&key);
    credentials.take_and_delete_ordered(key, with_token);
}

/// What selecting a saved account should do to the session parked behind the sign-in form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountUse {
    /// The selected account is the parked one; return to that existing session.
    ResumeParked,
    /// End the current/parked sessions and restore the selected account.
    Switch,
}

/// Plans a saved-account selection without changing sessions, credentials, or navigation.
///
/// Identity is the same stable credential account key used by persistence, so editable display
/// names and URLs do not make a parked account look like a different one.
pub fn plan_account_use(parked_account: Option<&str>, selected: &crate::config::SavedServer) -> AccountUse {
    let selected = selected.credential_account();
    if parked_account == Some(selected.as_str()) {
        AccountUse::ResumeParked
    } else {
        AccountUse::Switch
    }
}

/// Which existing sessions a forgotten account occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountForget {
    pub was_current: bool,
    pub was_parked: bool,
}

/// Plans the shell effects of forgetting an account without deleting credentials or ending work.
///
/// Current and parked are independent: adding an account can leave the same identity in both
/// places, and forgetting it must handle both rather than stopping after the first match.
pub fn plan_account_forget(
    current_account: Option<&str>,
    parked_account: Option<&str>,
    selected: &crate::config::SavedServer,
) -> AccountForget {
    let selected = selected.credential_account();
    let selected = selected.as_str();
    AccountForget {
        was_current: current_account == Some(selected),
        was_parked: parked_account == Some(selected),
    }
}

/// Authenticates a username and password and returns the signed-in session.
///
/// Credentials are used only for the request and never included in logs or [`CoreError`].
/// Unauthorized has the dedicated wrong-credentials message; every other failure keeps its
/// stable shared mapping.
pub async fn sign_in_with_password(
    client: Client,
    username: String,
    password: String,
    server: PublicSystemInfo,
) -> Result<Session, CoreError> {
    let auth = match client.authenticate_by_name(&username, &password).await {
        Ok(auth) => auth,
        Err(Error::Unauthorized) => {
            return Err(CoreError::new("wrong-credentials", "login-wrong-credentials"));
        }
        Err(error) => return Err(CoreError::from_jellyfin(&error)),
    };
    Ok(Session {
        client: client.with_token(auth.access_token.as_str()),
        user: auth.user,
        server,
    })
}

/// Restores the server identity and user for a client that already holds a saved token.
///
/// Credential loading and client construction stay with the shell. Errors are returned unchanged
/// so [`classify_restore_failure`] applies the same token policy to either request.
pub async fn restore_session(client: Client) -> Result<Session, Error> {
    let server = client.public_info().await?;
    let user = client.current_user().await?;
    Ok(Session { client, user, server })
}

/// Revokes the client's token on the server with a structured, secret-free failure.
///
/// Local credential deletion and the decision to continue signing out after a failure remain with
/// the shell; this function performs only the server request.
pub async fn revoke_session(client: Client) -> Result<(), CoreError> {
    client.logout().await.map_err(|error| CoreError::from_jellyfin(&error))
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

    use super::{
        AccountForget, AccountUse, ReconnectBackoff, RestoreFailure, SavedSession, Session, classify_restore_failure,
        plan_account_forget, plan_account_use, restore_session, revoke_session, sign_in_with_password,
    };
    use crate::CoreError;
    use crate::config::SavedServer;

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

    fn server_info() -> PublicSystemInfo {
        PublicSystemInfo {
            id: Some("server".into()),
            server_name: Some("test".into()),
            version: Some("12.2.0".into()),
            product_name: None,
            local_address: None,
            startup_wizard_completed: None,
        }
    }

    fn saved_account(server: &str, user: &str) -> SavedServer {
        SavedServer {
            url: format!("https://{server}.example.com/jellyfin/"),
            server_id: server.into(),
            user_id: user.into(),
            username: user.into(),
            server_name: Some(format!("{server} server")),
        }
    }

    #[tokio::test]
    async fn password_sign_in_exchanges_credentials_for_the_session() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json")),
            )
            .expect(1)
            .mount(&server)
            .await;

        let session = sign_in_with_password(client(&server.uri()), "dev".into(), "dev".into(), server_info())
            .await
            .expect("the fixture authenticates the user");

        assert_eq!(session.client.token(), Some("00000000000000000000000000000000"));
        assert_eq!(session.user.name, "dev");
        assert_eq!(session.server, server_info());
        let requests = server.received_requests().await.expect("the request was recorded");
        assert_eq!(requests.len(), 1);
        let body: serde_json::Value = serde_json::from_slice(&requests[0].body).expect("the request is JSON");
        assert_eq!(body["Username"], "dev");
        assert_eq!(body["Pw"], "dev");
    }

    #[tokio::test]
    async fn password_sign_in_errors_are_structured_and_do_not_leak_secrets() {
        use wiremock::matchers::{body_partial_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .and(body_partial_json(serde_json::json!({"Username": "wrong"})))
            .respond_with(ResponseTemplate::new(401).set_body_string("unauthorized secret"))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .and(body_partial_json(serde_json::json!({"Username": "dev"})))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;

        let wrong = sign_in_with_password(
            client(&server.uri()),
            "wrong".into(),
            "wrong-password".into(),
            server_info(),
        )
        .await
        .err()
        .expect("the server rejects the password");
        assert_eq!(wrong, CoreError::new("wrong-credentials", "login-wrong-credentials"));
        assert!(!format!("{wrong:?}").contains("wrong-password"));
        assert!(!format!("{wrong:?}").contains("unauthorized secret"));

        let failure = sign_in_with_password(
            client(&server.uri()),
            "dev".into(),
            "correct-password".into(),
            server_info(),
        )
        .await
        .err()
        .expect("the server failure is returned");
        assert_eq!(failure.code, "status");
        assert_eq!(failure.message_id, "shell-error-status");
        assert_eq!(failure.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{failure:?}").contains("correct-password"));
        assert!(!format!("{failure:?}").contains("secret response body"));
    }

    #[tokio::test]
    async fn restore_fetches_public_identity_then_the_user_with_the_saved_token() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json")),
            )
            .expect(1)
            .mount(&server)
            .await;
        let auth: serde_json::Value =
            serde_json::from_str(include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json"))
                .expect("the authentication fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;

        let session = restore_session(client(&server.uri()).with_token("saved-token"))
            .await
            .expect("both saved-session requests succeed");
        assert_eq!(session.client.token(), Some("saved-token"));
        assert_eq!(session.user.name, "dev");
        assert_eq!(session.server.id.as_deref(), Some("a93d3c61bce64f4d8e8456ddf14de713"));
        assert_eq!(session.server.server_name.as_deref(), Some("tabbyfin dev"));

        let requests = server.received_requests().await.expect("the requests were recorded");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("the saved token authenticates the request");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }
    }

    #[tokio::test]
    async fn restore_preserves_expiry_and_short_circuits_public_info_failures() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let expired_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json")),
            )
            .expect(1)
            .mount(&expired_server)
            .await;
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&expired_server)
            .await;
        let error = restore_session(client(&expired_server.uri()).with_token("expired-token"))
            .await
            .err()
            .expect("the saved token is rejected");
        assert!(matches!(&error, Error::Unauthorized));
        assert!(matches!(
            classify_restore_failure(Some(&error)),
            RestoreFailure::Expired(_)
        ));
        let requests = expired_server
            .received_requests()
            .await
            .expect("the requests were recorded");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");

        let public_server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&public_server)
            .await;
        let error = restore_session(client(&public_server.uri()).with_token("saved-token"))
            .await
            .err()
            .expect("the public-info request fails");
        assert!(matches!(&error, Error::Status { status: 500, .. }));
        let failure = classify_restore_failure(Some(&error));
        let RestoreFailure::Failed(core) = &failure else {
            panic!("a public-info server failure is not an expired token");
        };
        assert_eq!(core.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{core:?}").contains("secret response body"));
        let requests = public_server
            .received_requests()
            .await
            .expect("the request was recorded");
        assert_eq!(requests.len(), 1, "a failed identity request must not fetch the user");
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
    }

    #[tokio::test]
    async fn revoke_posts_logout_with_the_session_token() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Sessions/Logout"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;

        revoke_session(client(&server.uri()).with_token("saved-token"))
            .await
            .expect("the server revokes the token");
        let requests = server.received_requests().await.expect("the request was recorded");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url.path(), "/Sessions/Logout");
        assert!(requests[0].body.is_empty());
        let authorization = requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the session token authenticates logout");
        assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
    }

    #[tokio::test]
    async fn revoke_errors_keep_only_the_structured_status() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/Sessions/Logout"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;

        let error = revoke_session(client(&server.uri()).with_token("saved-token"))
            .await
            .expect_err("the server failure is returned");
        assert_eq!(error.code, "status");
        assert_eq!(error.message_id, "shell-error-status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{error:?}").contains("secret response body"));
        assert!(!format!("{error:?}").contains("saved-token"));
    }

    #[test]
    fn session_pairs_its_token_with_its_account_key() {
        let mut session = Session {
            client: client("http://localhost:8096").with_token("secret-token"),
            user: UserDto {
                id: "user".into(),
                name: "dev".into(),
                server_id: Some("user-dto-server".into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: server_info(),
        };
        assert_eq!(
            session.token_credential(),
            Some(("server/user".into(), "secret-token".into()))
        );

        session.server.id = None;
        assert_eq!(
            session.token_credential(),
            Some(("/user".into(), "secret-token".into()))
        );
        session.client = client("http://localhost:8096");
        assert_eq!(session.token_credential(), None);
    }

    #[test]
    fn session_projects_the_existing_saved_account_format_without_the_token() {
        let mut session = Session {
            client: client("https://example.com/jellyfin").with_token("secret-token"),
            user: UserDto {
                id: "user".into(),
                name: "dev".into(),
                server_id: Some("user-dto-server".into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: server_info(),
        };

        let saved = session.saved_server();
        assert_eq!(
            saved,
            crate::config::SavedServer {
                url: "https://example.com/jellyfin/".into(),
                server_id: "server".into(),
                user_id: "user".into(),
                username: "dev".into(),
                server_name: Some("test".into()),
            }
        );
        assert_eq!(saved.credential_account(), session.account_key());
        let serialized = toml::to_string(&saved).expect("the saved account serializes");
        assert!(!serialized.contains("secret-token"));

        session.server.id = None;
        session.server.server_name = None;
        let saved = session.saved_server();
        assert_eq!(saved.server_id, "");
        assert_eq!(saved.server_name, None);
        assert_eq!(saved.credential_account(), "/user");
    }

    #[test]
    fn saved_session_preserves_the_offline_json_shape_and_legacy_defaults() {
        let session = Session {
            client: client("https://example.com/jellyfin").with_token("secret-token"),
            user: UserDto {
                id: "user".into(),
                name: "dev".into(),
                server_id: Some("user-dto-server".into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: server_info(),
        };

        let encoded = serde_json::to_value(session.saved_session()).expect("the offline snapshot serializes");
        assert_eq!(
            encoded,
            serde_json::json!({
                "user": {
                    "Id": "user",
                    "Name": "dev",
                    "ServerId": "user-dto-server",
                    "PrimaryImageTag": null,
                    "Configuration": null,
                    "Policy": null
                },
                "server": {
                    "Id": "server",
                    "ServerName": "test",
                    "Version": "12.2.0",
                    "ProductName": null,
                    "LocalAddress": null,
                    "StartupWizardCompleted": null
                }
            })
        );
        assert!(!encoded.to_string().contains("secret-token"));

        let mut legacy = encoded;
        let user = legacy["user"].as_object_mut().expect("the user is an object");
        user.remove("Configuration");
        user.remove("Policy");
        let saved: SavedSession = serde_json::from_value(legacy).expect("older snapshots still decode");
        assert_eq!(saved.user.configuration, None);
        assert_eq!(saved.user.policy, None);
        let restored = Session::from_saved_session(session.client.clone(), saved);
        assert_eq!(restored.user, session.user);
        assert_eq!(restored.server, session.server);
        assert_eq!(restored.client.token(), Some("secret-token"));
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
            server: server_info(),
        };
        assert_eq!(session.account_key(), "server/user");
        session.server.id = None;
        assert_eq!(session.account_key(), "/user");
    }

    #[test]
    fn account_selection_resumes_only_the_parked_credential_identity() {
        let selected = saved_account("server", "user");
        let renamed = SavedServer {
            url: "http://localhost:8096/".into(),
            username: "renamed".into(),
            server_name: None,
            ..selected.clone()
        };

        assert_eq!(plan_account_use(None, &selected), AccountUse::Switch);
        assert_eq!(plan_account_use(Some("server/other"), &selected), AccountUse::Switch);
        assert_eq!(
            plan_account_use(Some("server/user"), &renamed),
            AccountUse::ResumeParked,
            "display names and URLs do not change the account identity"
        );
    }

    #[test]
    fn forgetting_an_account_reports_current_and_parked_independently() {
        let selected = saved_account("server", "user");
        assert_eq!(
            plan_account_forget(None, None, &selected),
            AccountForget {
                was_current: false,
                was_parked: false,
            }
        );
        assert_eq!(
            plan_account_forget(Some("server/user"), Some("server/other"), &selected),
            AccountForget {
                was_current: true,
                was_parked: false,
            }
        );
        assert_eq!(
            plan_account_forget(Some("server/other"), Some("server/user"), &selected),
            AccountForget {
                was_current: false,
                was_parked: true,
            }
        );
        assert_eq!(
            plan_account_forget(Some("server/user"), Some("server/user"), &selected),
            AccountForget {
                was_current: true,
                was_parked: true,
            },
            "one forgotten identity can occupy both session slots"
        );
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
