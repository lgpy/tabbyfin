//! Server-address and sign-in probe policy shared by desktop and Android shells.

use std::time::{Duration, Instant};

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, ClientInfo, Error, MIN_SUPPORTED_VERSION, ServerVersion};
use url::Url;

use crate::CoreError;

/// How long one candidate may report ServerStarting before the probe tries the next candidate.
pub const STARTUP_WAIT: Duration = Duration::from_secs(120);
/// The delay between ServerStarting responses.
pub const STARTUP_RETRY: Duration = Duration::from_secs(2);
/// How long the search for servers on the local network waits for answers.
pub const DISCOVERY_WAIT: Duration = Duration::from_millis(1500);

/// The URLs to try for an address: one with a scheme; without one, HTTPS first and plain HTTP
/// as the fallback.
pub fn candidates(input: &str) -> Vec<String> {
    if input.contains("://") {
        vec![input.to_owned()]
    } else {
        vec![format!("https://{input}"), format!("http://{input}")]
    }
}

/// Whether a probe result needs the user's say before credentials are typed: the address named
/// no scheme (HTTPS was tried first) and only plain HTTP answered.
pub fn asks_before_http(input: &str, base_url: &Url) -> bool {
    candidates(input).len() > 1 && base_url.scheme() == "http"
}

/// The host the server line shows. Plain HTTP carries its scheme so an unencrypted connection is
/// visible before the password is typed; HTTPS shows the bare host.
pub fn server_host(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    if url.scheme() == "http" {
        format!("http://{host}")
    } else {
        host.to_owned()
    }
}

/// Validates the version in a successful public-info response.
///
/// The returned version is the one the shell logs on connection. Failures carry the existing
/// login message IDs and arguments rather than prelocalized text.
pub fn probe_version(server: &PublicSystemInfo) -> Result<ServerVersion, CoreError> {
    let Some(version) = server.server_version() else {
        return Err(CoreError::new("missing-version", "login-no-version"));
    };
    if !version.is_supported() {
        return Err(CoreError::new("unsupported-version", "login-version-too-old")
            .with_arg("version", version.to_string())
            .with_arg("needed", MIN_SUPPORTED_VERSION.to_string()));
    }
    Ok(version)
}

/// What the probe should do after one failed public-info request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeErrorAction {
    /// Report startup progress and retry this candidate after [`STARTUP_RETRY`].
    RetryStarting,
    /// Stop without trying plain HTTP; something answered TLS with a refused certificate.
    RefuseCertificate(CoreError),
    /// Record this error and try the next candidate.
    NextCandidate,
}

/// Classifies one request error without performing I/O.
///
/// The startup deadline is checked before the certificate rule, preserving the existing probe
/// order. A certificate refusal always stops the fallback to plain HTTP.
pub fn probe_error_action(error: &Error, elapsed: Duration) -> ProbeErrorAction {
    if matches!(error, Error::ServerStarting) && elapsed < STARTUP_WAIT {
        ProbeErrorAction::RetryStarting
    } else if error.is_certificate() {
        ProbeErrorAction::RefuseCertificate(CoreError::new("certificate", "login-error-certificate"))
    } else {
        ProbeErrorAction::NextCandidate
    }
}

/// Structures the final failure after every candidate has been tried.
///
/// Decode and NotFound mean the address did not answer as Jellyfin. No recorded error means the
/// address was unreachable; every other error keeps its stable shared mapping and secrecy.
pub fn probe_failure(error: Option<&Error>) -> CoreError {
    match error {
        None => CoreError::new("unreachable", "login-unreachable"),
        Some(Error::Decode { .. } | Error::NotFound) => CoreError::new("not-jellyfin", "login-not-jellyfin"),
        Some(error) => CoreError::from_jellyfin(error),
    }
}

/// Progress emitted while the asynchronous probe is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeProgress {
    /// The current candidate answered ServerStarting; the next request follows STARTUP_RETRY.
    ServerStarting,
}

/// Tries each candidate URL in turn and returns the first supported Jellyfin server.
///
/// The callback runs synchronously before each startup retry sleep. Request errors and version
/// failures stay structured for the shell to render. Dropping the shell's task cancels this future
/// at its next await; the callback itself does not control cancellation.
pub async fn probe(
    candidates: Vec<String>,
    info: ClientInfo,
    progress: impl Fn(ProbeProgress) + Send,
) -> Result<(Client, PublicSystemInfo), CoreError> {
    let mut last_error = None;
    for url in candidates {
        let client = match Client::new(&url, info.clone()) {
            Ok(client) => client,
            Err(err) => {
                last_error = Some(err);
                continue;
            }
        };
        let started = Instant::now();
        loop {
            match client.public_info().await {
                Ok(server) => match probe_version(&server) {
                    Ok(version) => {
                        tracing::info!(url = %client.base_url(), %version, "connected to server");
                        return Ok((client, server));
                    }
                    Err(error) => return Err(error),
                },
                Err(err) => match probe_error_action(&err, started.elapsed()) {
                    ProbeErrorAction::RetryStarting => {
                        progress(ProbeProgress::ServerStarting);
                        tokio::time::sleep(STARTUP_RETRY).await;
                    }
                    ProbeErrorAction::RefuseCertificate(error) => {
                        tracing::debug!(%url, "probe stopped on a refused certificate: {err}");
                        return Err(error);
                    }
                    ProbeErrorAction::NextCandidate => {
                        tracing::debug!(%url, "probe failed: {err}");
                        last_error = Some(err);
                        break;
                    }
                },
            }
        }
    }
    Err(probe_failure(last_error.as_ref()))
}




#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::models::PublicSystemInfo;
    use jellyfin::{ClientInfo, Error, MIN_SUPPORTED_VERSION, ServerVersion};

    use super::{
        ProbeErrorAction, ProbeProgress, STARTUP_RETRY, STARTUP_WAIT, asks_before_http, candidates, probe,
        probe_error_action, probe_failure, probe_version, server_host,
    };
    use crate::CoreError;

    fn info(version: Option<&str>) -> PublicSystemInfo {
        PublicSystemInfo {
            id: None,
            server_name: None,
            version: version.map(str::to_owned),
            product_name: None,
            local_address: None,
            startup_wizard_completed: Some(true),
        }
    }

    fn client_info() -> ClientInfo {
        ClientInfo {
            client: "Tabbyfin".into(),
            device: "test".into(),
            device_id: "probe-test".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    #[test]
    fn candidates_follow_the_scheme_or_try_https_first() {
        assert_eq!(
            candidates("jellyfin.example.com"),
            [
                "https://jellyfin.example.com".to_owned(),
                "http://jellyfin.example.com".to_owned()
            ]
        );
        assert_eq!(
            candidates("http://192.168.1.10:8096"),
            ["http://192.168.1.10:8096".to_owned()]
        );
        assert_eq!(
            candidates("https://host/jellyfin"),
            ["https://host/jellyfin".to_owned()]
        );
    }

    #[test]
    fn plain_http_needs_confirmation_only_when_the_address_named_no_scheme() {
        let url = |text: &str| url::Url::parse(text).expect("the URL parses");
        assert!(asks_before_http("192.168.1.10:8096", &url("http://192.168.1.10:8096/")));
        assert!(!asks_before_http(
            "http://192.168.1.10:8096",
            &url("http://192.168.1.10:8096/")
        ));
        assert!(!asks_before_http(
            "192.168.1.10:8096",
            &url("https://192.168.1.10:8096/")
        ));
    }

    #[test]
    fn the_server_line_shows_the_scheme_only_for_plain_http() {
        let url = |text: &str| url::Url::parse(text).expect("the URL parses");
        assert_eq!(server_host(&url("http://192.168.1.10:8096")), "http://192.168.1.10");
        assert_eq!(
            server_host(&url("https://jellyfin.example.com/jellyfin")),
            "jellyfin.example.com"
        );
    }

    #[test]
    fn version_checks_return_structured_messages_and_arguments() {
        assert_eq!(
            probe_version(&info(Some("12.2.0"))).expect("a supported server"),
            ServerVersion {
                major: 12,
                minor: 2,
                patch: 0,
            }
        );
        assert!(probe_version(&info(Some("10.11.0"))).is_ok());

        let missing = probe_version(&info(None)).expect_err("a version is required");
        assert_eq!(missing, CoreError::new("missing-version", "login-no-version"));

        let old = probe_version(&info(Some("10.10.7"))).expect_err("10.10 is unsupported");
        assert_eq!(old.code, "unsupported-version");
        assert_eq!(old.message_id, "login-version-too-old");
        assert_eq!(old.args.get("version").map(String::as_str), Some("10.10.7"));
        assert_eq!(
            old.args.get("needed").map(String::as_str),
            Some(MIN_SUPPORTED_VERSION.to_string().as_str())
        );
    }

    #[test]
    fn starting_retries_only_before_the_deadline() {
        assert_eq!(STARTUP_WAIT, Duration::from_secs(120));
        assert_eq!(STARTUP_RETRY, Duration::from_secs(2));
        let starting = Error::ServerStarting;
        assert_eq!(
            probe_error_action(&starting, STARTUP_WAIT - Duration::from_millis(1)),
            ProbeErrorAction::RetryStarting
        );
        assert_eq!(
            probe_error_action(&starting, STARTUP_WAIT),
            ProbeErrorAction::NextCandidate
        );
        assert_eq!(
            probe_error_action(&starting, Duration::MAX),
            ProbeErrorAction::NextCandidate
        );
        assert_eq!(
            probe_error_action(&Error::Unauthorized, Duration::ZERO),
            ProbeErrorAction::NextCandidate
        );
    }

    #[test]
    fn final_failures_distinguish_jellyfin_unreachable_and_request_errors() {
        assert_eq!(probe_failure(None), CoreError::new("unreachable", "login-unreachable"));
        assert_eq!(
            probe_failure(Some(&Error::NotFound)),
            CoreError::new("not-jellyfin", "login-not-jellyfin")
        );

        let source = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
        assert_eq!(
            probe_failure(Some(&Error::Decode {
                path: "/System/Info/Public".into(),
                source,
            })),
            CoreError::new("not-jellyfin", "login-not-jellyfin")
        );

        let status = probe_failure(Some(&Error::Status {
            status: 503,
            message: "secret response body".into(),
        }));
        assert_eq!(status.code, "status");
        assert_eq!(status.args.get("status").map(String::as_str), Some("503"));
        assert!(!format!("{status:?}").contains("secret response body"));
    }

    #[tokio::test]
    async fn probe_reports_starting_then_returns_the_supported_server() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let requests = Arc::new(AtomicUsize::new(0));
        let responses = Arc::clone(&requests);
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(move |_: &wiremock::Request| {
                if responses.fetch_add(1, Ordering::SeqCst) == 0 {
                    ResponseTemplate::new(200).set_body_json(serde_json::json!({}))
                } else {
                    ResponseTemplate::new(200)
                        .set_body_string(include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json"))
                }
            })
            .mount(&server)
            .await;

        let progress = Arc::new(AtomicUsize::new(0));
        let reported = Arc::clone(&progress);
        let (client, public) = probe(vec![server.uri()], client_info(), move |event| {
            assert_eq!(event, ProbeProgress::ServerStarting);
            reported.fetch_add(1, Ordering::SeqCst);
        })
        .await
        .expect("the second response connects");

        assert_eq!(client.base_url().scheme(), "http");
        assert_eq!(public.id.as_deref(), Some("a93d3c61bce64f4d8e8456ddf14de713"));
        assert_eq!(progress.load(Ordering::SeqCst), 1);
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn probe_returns_the_structured_not_jellyfin_failure() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;

        let error = probe(vec![server.uri()], client_info(), |_| {
            panic!("a 404 does not report startup progress")
        })
        .await
        .err()
        .expect("the only candidate returns 404");
        assert_eq!(error, CoreError::new("not-jellyfin", "login-not-jellyfin"));
        assert_eq!(
            server.received_requests().await.expect("requests are recorded").len(),
            1
        );
    }
}
