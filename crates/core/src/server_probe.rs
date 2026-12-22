//! Server-address and sign-in probe policy shared by desktop and Android shells.

use std::time::Duration;

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Error, MIN_SUPPORTED_VERSION, ServerVersion};
use url::Url;

use crate::CoreError;

/// How long one candidate may report ServerStarting before the probe tries the next candidate.
pub const STARTUP_WAIT: Duration = Duration::from_secs(120);
/// The delay between ServerStarting responses.
pub const STARTUP_RETRY: Duration = Duration::from_secs(2);

/// The URLs to try for an address: one with a scheme; without one, HTTPS first and plain HTTP
/// as the fallback.
pub fn candidates(input: &str) -> Vec<String> {
    if input.contains("://") {
        vec![input.to_owned()]
    } else {
        vec![format!("https://{input}"), format!("http://{input}")]
    }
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::models::PublicSystemInfo;
    use jellyfin::{Error, MIN_SUPPORTED_VERSION, ServerVersion};

    use super::{
        ProbeErrorAction, STARTUP_RETRY, STARTUP_WAIT, candidates, probe_error_action, probe_failure, probe_version,
        server_host,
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
}
