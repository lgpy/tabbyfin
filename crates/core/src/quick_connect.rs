//! Quick Connect sign-in and device-authorization policy shared by desktop and Android shells.

use std::time::Duration;

use jellyfin::models::{PublicSystemInfo, QuickConnectResult};
use jellyfin::{Client, Error};

use crate::CoreError;
use crate::session::Session;

/// The delay before every Quick Connect state poll, including the first.
pub const QUICK_CONNECT_POLL: Duration = Duration::from_secs(3);

/// What a shell should do after one Quick Connect state response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectPoll {
    /// Keep showing the code and poll again.
    Wait,
    /// Exchange the secret for a session.
    Authenticate,
    /// The server no longer knows the request; show the Quick Connect expiry message.
    Expired,
    /// Report the structured failure without treating it as an expired request.
    Failed(CoreError),
}

/// Classifies one state response without performing I/O.
///
/// Only [`Error::NotFound`] expires a Quick Connect request. Other failures retain their stable
/// [`CoreError`] code, message ID, and arguments so every shell renders the same failure.
pub fn poll(state: Result<QuickConnectResult, Error>) -> QuickConnectPoll {
    match state {
        Ok(state) if state.authenticated => QuickConnectPoll::Authenticate,
        Ok(_) => QuickConnectPoll::Wait,
        Err(Error::NotFound) => QuickConnectPoll::Expired,
        Err(error) => QuickConnectPoll::Failed(CoreError::from_jellyfin(&error)),
    }
}

/// The first result of authorizing another device's Quick Connect code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectAuthorizationStep {
    /// The device is signed in.
    Done,
    /// A 401 can mean Quick Connect is off or a dead token; ask the server which.
    CheckEnabled,
    /// The request failed without needing the enabled check.
    Failed(CoreError),
}

/// The final result of authorizing another device's Quick Connect code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectAuthorization {
    /// The device is signed in.
    Done,
    /// A 401 was explained by Quick Connect being turned off.
    Off,
    /// The request failed, the token was rejected, or the enabled check itself failed.
    Failed(CoreError),
}

/// The result of the enabled check after an authorize response returned 401.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectEnabled {
    /// Quick Connect is turned off, explaining the 401.
    Off,
    /// Quick Connect is still on, so the token was rejected; or the check itself failed.
    Failed(CoreError),
}

/// Classifies the authorize response without performing I/O.
///
/// Only [`Error::Unauthorized`] needs [`enabled_after_unauthorized`]. Every other error retains
/// its structured identity, including NotFound for a wrong or expired code.
pub fn authorize(result: Result<(), Error>) -> QuickConnectAuthorizationStep {
    match result {
        Ok(()) => QuickConnectAuthorizationStep::Done,
        Err(Error::Unauthorized) => QuickConnectAuthorizationStep::CheckEnabled,
        Err(error) => QuickConnectAuthorizationStep::Failed(CoreError::from_jellyfin(&error)),
    }
}

/// Resolves the enabled check requested by [`QuickConnectAuthorizationStep::CheckEnabled`].
///
/// `Ok(true)` preserves the original Unauthorized as a dead-token failure. An error from the
/// check remains that check's own failure rather than being misreported as a rejected token.
pub fn enabled_after_unauthorized(result: Result<bool, Error>) -> QuickConnectEnabled {
    match result {
        Ok(false) => QuickConnectEnabled::Off,
        Ok(true) => QuickConnectEnabled::Failed(CoreError::from_jellyfin(&Error::Unauthorized)),
        Err(error) => QuickConnectEnabled::Failed(CoreError::from_jellyfin(&error)),
    }
}

/// Removes the whitespace used to group a code when it is read or typed.
pub fn normalize_code(typed: &str) -> String {
    typed.split_whitespace().collect()
}

/// Authorizes another device with a typed code, including the enabled check needed after a 401.
///
/// Grouping whitespace is removed here so every shell sends the same code. The shell remains
/// responsible for not submitting an empty code. Only an unauthorized authorize response triggers
/// the enabled request; wrong codes and other failures return immediately. A 401 explained by
/// Quick Connect being off returns [`QuickConnectAuthorization::Off`], while an enabled server
/// preserves the dead-token failure. An enabled-check failure remains that request's own error.
pub async fn authorize_device(client: Client, typed: String) -> QuickConnectAuthorization {
    let code = normalize_code(&typed);
    match authorize(client.quick_connect_authorize(&code).await) {
        QuickConnectAuthorizationStep::Done => QuickConnectAuthorization::Done,
        QuickConnectAuthorizationStep::CheckEnabled => {
            match enabled_after_unauthorized(client.quick_connect_enabled().await) {
                QuickConnectEnabled::Off => QuickConnectAuthorization::Off,
                QuickConnectEnabled::Failed(error) => QuickConnectAuthorization::Failed(error),
            }
        }
        QuickConnectAuthorizationStep::Failed(error) => QuickConnectAuthorization::Failed(error),
    }
}

/// Progress emitted while signing in with Quick Connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickConnectProgress {
    /// The display code to show the user. The polling secret is never emitted.
    Code(String),
}

/// Signs in with Quick Connect and returns the authenticated session.
///
/// The display code is emitted once after initiation. Every state poll, including the first,
/// follows [`QUICK_CONNECT_POLL`]. Request and expiry failures stay structured for the shell to
/// render. Dropping the shell's task cancels this future at its next await; the callback itself
/// does not control cancellation.
pub async fn sign_in(
    client: Client,
    server: PublicSystemInfo,
    progress: impl Fn(QuickConnectProgress) + Send,
) -> Result<Session, CoreError> {
    match client.quick_connect_enabled().await {
        Ok(true) => {}
        Ok(false) => return Err(CoreError::new("quick-connect-off", "login-quick-connect-off")),
        Err(error) => return Err(CoreError::from_jellyfin(&error)),
    }
    let qc = match client.quick_connect_initiate().await {
        Ok(qc) => qc,
        Err(error) => return Err(CoreError::from_jellyfin(&error)),
    };
    progress(QuickConnectProgress::Code(qc.code.clone()));
    loop {
        tokio::time::sleep(QUICK_CONNECT_POLL).await;
        match poll(client.quick_connect_state(&qc.secret).await) {
            QuickConnectPoll::Authenticate => break,
            QuickConnectPoll::Wait => {}
            QuickConnectPoll::Expired => {
                return Err(CoreError::new("quick-connect-expired", "login-quick-connect-expired"));
            }
            QuickConnectPoll::Failed(error) => return Err(error),
        }
    }
    let auth = match client.authenticate_with_quick_connect(&qc.secret).await {
        Ok(auth) => auth,
        Err(error) => return Err(CoreError::from_jellyfin(&error)),
    };
    Ok(Session {
        client: client.with_token(auth.access_token.as_str()),
        user: auth.user,
        server,
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use jellyfin::models::{PublicSystemInfo, QuickConnectResult};
    use jellyfin::{Client, ClientInfo, Error};

    use super::{
        QUICK_CONNECT_POLL, QuickConnectAuthorization, QuickConnectAuthorizationStep, QuickConnectEnabled,
        QuickConnectPoll, QuickConnectProgress, authorize, authorize_device, enabled_after_unauthorized,
        normalize_code, poll, sign_in,
    };
    use crate::CoreError;

    fn state(authenticated: bool) -> QuickConnectResult {
        QuickConnectResult {
            authenticated,
            secret: "secret".into(),
            code: "482913".into(),
        }
    }

    fn state_json(authenticated: bool) -> serde_json::Value {
        serde_json::json!({
            "Authenticated": authenticated,
            "Secret": "secret",
            "Code": "482913",
        })
    }

    fn server_info() -> PublicSystemInfo {
        PublicSystemInfo {
            id: Some("server".into()),
            server_name: Some("test".into()),
            version: Some("12.2.0".into()),
            product_name: None,
            local_address: None,
            startup_wizard_completed: Some(true),
        }
    }

    fn client(url: &str) -> Client {
        Client::new(
            url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "quick-connect-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the URL parses")
    }

    async fn mount_enabled(server: &wiremock::MockServer, enabled: bool) {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};

        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(enabled))
            .mount(server)
            .await;
    }

    async fn mount_initiate(server: &wiremock::MockServer) {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, ResponseTemplate};

        Mock::given(method("POST"))
            .and(path("/QuickConnect/Initiate"))
            .respond_with(ResponseTemplate::new(200).set_body_json(state_json(false)))
            .mount(server)
            .await;
    }

    async fn mount_authorize(server: &wiremock::MockServer, code: &str, response: wiremock::ResponseTemplate) {
        use wiremock::Mock;
        use wiremock::matchers::{method, path, query_param};

        Mock::given(method("POST"))
            .and(path("/QuickConnect/Authorize"))
            .and(query_param("code", code))
            .respond_with(response)
            .expect(1)
            .mount(server)
            .await;
    }

    async fn request_paths(server: &wiremock::MockServer) -> Vec<String> {
        let requests = server.received_requests().await.expect("requests are recorded");
        requests.iter().map(|request| request.url.path().to_owned()).collect()
    }

    #[test]
    fn pending_and_approved_responses_have_distinct_actions() {
        assert_eq!(poll(Ok(state(false))), QuickConnectPoll::Wait);
        assert_eq!(poll(Ok(state(true))), QuickConnectPoll::Authenticate);
    }

    #[test]
    fn only_a_missing_request_expires() {
        assert_eq!(poll(Err(Error::NotFound)), QuickConnectPoll::Expired);
        assert_eq!(
            poll(Err(Error::Unauthorized)),
            QuickConnectPoll::Failed(CoreError::from_jellyfin(&Error::Unauthorized)),
            "a dead token is not an expired Quick Connect code"
        );
    }

    #[test]
    fn other_failures_keep_their_structure_without_response_details() {
        let QuickConnectPoll::Failed(error) = poll(Err(Error::Status {
            status: 503,
            message: "secret response body".into(),
        })) else {
            panic!("a server failure must not wait or expire the request");
        };
        assert_eq!(error.code, "status");
        assert_eq!(error.message_id, "shell-error-status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("503"));
        assert!(!format!("{error:?}").contains("secret response body"));
    }

    #[test]
    fn authorization_checks_enabled_only_for_unauthorized() {
        assert_eq!(authorize(Ok(())), QuickConnectAuthorizationStep::Done);
        assert_eq!(
            authorize(Err(Error::Unauthorized)),
            QuickConnectAuthorizationStep::CheckEnabled
        );
        assert_eq!(
            authorize(Err(Error::NotFound)),
            QuickConnectAuthorizationStep::Failed(CoreError::from_jellyfin(&Error::NotFound))
        );
    }

    #[test]
    fn enabled_check_distinguishes_off_dead_token_and_check_failure() {
        assert_eq!(enabled_after_unauthorized(Ok(false)), QuickConnectEnabled::Off);
        assert_eq!(
            enabled_after_unauthorized(Ok(true)),
            QuickConnectEnabled::Failed(CoreError::from_jellyfin(&Error::Unauthorized))
        );

        let QuickConnectEnabled::Failed(error) = enabled_after_unauthorized(Err(Error::Status {
            status: 500,
            message: "secret response body".into(),
        })) else {
            panic!("a failed enabled check must remain a failure");
        };
        assert_eq!(error.code, "status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{error:?}").contains("secret response body"));
    }

    #[test]
    fn typed_codes_drop_all_whitespace() {
        assert_eq!(normalize_code(" 123 456\t\n"), "123456");
        assert_eq!(normalize_code(" \t\n"), "");
    }

    #[tokio::test]
    async fn authorize_device_normalizes_code_and_skips_enabled_after_success() {
        use wiremock::MockServer;
        use wiremock::ResponseTemplate;

        let server = MockServer::start().await;
        mount_authorize(&server, "123456", ResponseTemplate::new(204)).await;

        let result = authorize_device(client(&server.uri()).with_token("saved-token"), " 123 456\t".to_owned()).await;

        assert_eq!(result, QuickConnectAuthorization::Done);
        assert_eq!(request_paths(&server).await, ["/QuickConnect/Authorize"]);
        let requests = server.received_requests().await.expect("requests are recorded");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url.query(), Some("code=123456"));
        assert!(requests[0].body.is_empty(), "the code stays in the query");
        let authorization = requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the existing session token authenticates the request");
        assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        server.verify().await;
    }

    #[tokio::test]
    async fn authorize_device_returns_wrong_code_without_enabled_check() {
        use wiremock::MockServer;
        use wiremock::ResponseTemplate;

        let server = MockServer::start().await;
        mount_authorize(
            &server,
            "000000",
            ResponseTemplate::new(404).set_body_string("secret response body"),
        )
        .await;

        let result = authorize_device(client(&server.uri()), "000 000".to_owned()).await;

        assert_eq!(
            result,
            QuickConnectAuthorization::Failed(CoreError::from_jellyfin(&Error::NotFound))
        );
        assert_eq!(request_paths(&server).await, ["/QuickConnect/Authorize"]);
        assert!(!format!("{result:?}").contains("secret response body"));
        server.verify().await;
    }

    #[tokio::test]
    async fn authorize_device_checks_enabled_after_401_and_reports_off() {
        use wiremock::MockServer;
        use wiremock::ResponseTemplate;

        let server = MockServer::start().await;
        mount_authorize(&server, "123456", ResponseTemplate::new(401)).await;
        mount_enabled(&server, false).await;

        let result = authorize_device(client(&server.uri()).with_token("saved-token"), "123456".to_owned()).await;

        assert_eq!(result, QuickConnectAuthorization::Off);
        assert_eq!(
            request_paths(&server).await,
            ["/QuickConnect/Authorize", "/QuickConnect/Enabled"]
        );
        let requests = server.received_requests().await.expect("requests are recorded");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("both requests use the existing session");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }
        server.verify().await;
    }

    #[tokio::test]
    async fn authorize_device_preserves_dead_token_when_enabled() {
        use wiremock::MockServer;
        use wiremock::ResponseTemplate;

        let server = MockServer::start().await;
        mount_authorize(&server, "123456", ResponseTemplate::new(401)).await;
        mount_enabled(&server, true).await;

        let result = authorize_device(client(&server.uri()), "123456".to_owned()).await;

        assert_eq!(
            result,
            QuickConnectAuthorization::Failed(CoreError::from_jellyfin(&Error::Unauthorized))
        );
        assert_eq!(
            request_paths(&server).await,
            ["/QuickConnect/Authorize", "/QuickConnect/Enabled"]
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn authorize_device_keeps_enabled_check_failure_structured() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        mount_authorize(&server, "123456", ResponseTemplate::new(401)).await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;

        let result = authorize_device(client(&server.uri()), "123456".to_owned()).await;

        let QuickConnectAuthorization::Failed(error) = &result else {
            panic!("the enabled-check failure must not become Off or Done");
        };
        assert_eq!(error.code, "status");
        assert_eq!(error.message_id, "shell-error-status");
        assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
        assert!(!format!("{result:?}").contains("secret response body"));
        assert_eq!(
            request_paths(&server).await,
            ["/QuickConnect/Authorize", "/QuickConnect/Enabled"]
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn sign_in_emits_only_the_code_and_polls_before_exchanging_the_secret() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        assert_eq!(QUICK_CONNECT_POLL, Duration::from_secs(3));
        let server = MockServer::start().await;
        mount_enabled(&server, true).await;
        mount_initiate(&server).await;

        let polls = Arc::new(AtomicUsize::new(0));
        let responses = Arc::clone(&polls);
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Connect"))
            .respond_with(move |_: &wiremock::Request| {
                if responses.fetch_add(1, Ordering::SeqCst) == 0 {
                    ResponseTemplate::new(200).set_body_json(state_json(false))
                } else {
                    ResponseTemplate::new(200).set_body_json(state_json(true))
                }
            })
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateWithQuickConnect"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json")),
            )
            .mount(&server)
            .await;

        let events = Arc::new(Mutex::new(Vec::new()));
        let reported = Arc::clone(&events);
        let progress_polls = Arc::clone(&polls);
        let started = Instant::now();
        let session = sign_in(client(&server.uri()), server_info(), move |event| {
            assert_eq!(progress_polls.load(Ordering::SeqCst), 0, "the code precedes polling");
            reported.lock().expect("the event log is not poisoned").push(event);
        })
        .await
        .expect("the approved secret exchanges for a session");

        assert!(started.elapsed() >= QUICK_CONNECT_POLL * 2);
        assert_eq!(session.client.token(), Some("00000000000000000000000000000000"));
        assert_eq!(session.user.name, "dev");
        assert_eq!(session.server.id.as_deref(), Some("server"));
        {
            let events = events.lock().expect("the event log is not poisoned");
            assert_eq!(events.as_slice(), [QuickConnectProgress::Code("482913".into())]);
            assert!(!format!("{events:?}").contains("secret"));
        }

        let requests = server.received_requests().await.expect("requests are recorded");
        let paths: Vec<&str> = requests.iter().map(|request| request.url.path()).collect();
        assert_eq!(
            paths,
            [
                "/QuickConnect/Enabled",
                "/QuickConnect/Initiate",
                "/QuickConnect/Connect",
                "/QuickConnect/Connect",
                "/Users/AuthenticateWithQuickConnect",
            ]
        );
        let body: serde_json::Value =
            serde_json::from_slice(&requests.last().expect("the exchange").body).expect("the exchange body is JSON");
        assert_eq!(body["Secret"].as_str(), Some("secret"));
        assert_eq!(polls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn sign_in_rejects_when_quick_connect_is_off() {
        use wiremock::MockServer;

        let server = MockServer::start().await;
        mount_enabled(&server, false).await;
        let error = sign_in(client(&server.uri()), server_info(), |_| {
            panic!("a disabled service never emits a code")
        })
        .await
        .err()
        .expect("Quick Connect is disabled");

        assert_eq!(error, CoreError::new("quick-connect-off", "login-quick-connect-off"));
        assert_eq!(
            server.received_requests().await.expect("requests are recorded").len(),
            1
        );
    }

    #[tokio::test]
    async fn sign_in_reports_an_expired_code_after_the_first_poll() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        mount_enabled(&server, true).await;
        mount_initiate(&server).await;
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Connect"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let progress = Arc::new(AtomicUsize::new(0));
        let reported = Arc::clone(&progress);
        let started = Instant::now();
        let error = sign_in(client(&server.uri()), server_info(), move |event| {
            assert_eq!(event, QuickConnectProgress::Code("482913".into()));
            reported.fetch_add(1, Ordering::SeqCst);
        })
        .await
        .err()
        .expect("the state request expired");

        assert!(started.elapsed() >= QUICK_CONNECT_POLL);
        assert_eq!(progress.load(Ordering::SeqCst), 1);
        assert_eq!(
            error,
            CoreError::new("quick-connect-expired", "login-quick-connect-expired")
        );
        assert_eq!(
            server.received_requests().await.expect("requests are recorded").len(),
            3
        );
    }
}
