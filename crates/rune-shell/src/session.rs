//! The shell's session identity and error rendering, mirroring the egui app's
//! `crates/app/src/session.rs`: the same client identity Jellyfin sees, and core's structured
//! errors rendered through the shared `tr!` — the same message ids and catalogs, so both shells
//! show the same words.

use jellyfin::ClientInfo;
use tabbyfin_core::CoreError;
use tabbyfin_i18n::tr;

/// The client identity Jellyfin sees. IDENTICAL to the egui app's `client_info`
/// (`crates/app/src/session.rs`): the same client name, the host's device name, and the
/// workspace version, so both shells present one device to the server. (The app's Android
/// device-name branch has no counterpart here: this shell is desktop-only.)
pub fn client_info(device_id: &str) -> ClientInfo {
    let device = gethostname::gethostname().to_string_lossy().into_owned();
    ClientInfo {
        client: "Tabbyfin".into(),
        device: if device.is_empty() { "Desktop".into() } else { device },
        device_id: device_id.to_owned(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

/// User-facing message for a structured core error. Core owns the variant mapping; this shell
/// only renders its stable message IDs and arguments in the current interface language, through
/// the same shared catalogs the egui app renders. The arms cover every message id the sign-in
/// slice's flows can produce (probe, password sign-in, restore, credential store); anything else
/// falls back as the app's renderer does.
pub fn describe_core_error(error: &CoreError) -> String {
    match error.message_id.as_str() {
        "login-wrong-credentials" => tr!("login-wrong-credentials"),
        "login-no-version" => tr!("login-no-version"),
        "login-version-too-old" => {
            let version = error
                .args
                .get("version")
                .expect("unsupported versions carry their version")
                .clone();
            let needed = error
                .args
                .get("needed")
                .expect("unsupported versions carry the minimum version")
                .clone();
            tr!("login-version-too-old", version = version, needed = needed)
        }
        "login-error-certificate" => tr!("login-error-certificate"),
        "login-not-jellyfin" => tr!("login-not-jellyfin"),
        "login-unreachable" => tr!("login-unreachable"),
        "login-address-required" => tr!("login-address-required"),
        "login-username-required" => tr!("login-username-required"),
        "shell-error-invalid-url" => tr!("shell-error-invalid-url"),
        "shell-error-timeout" => tr!("shell-error-timeout"),
        "shell-error-connect" => tr!("shell-error-connect"),
        "shell-error-broken" => tr!("shell-error-broken"),
        "shell-error-starting" => tr!("shell-error-starting"),
        "shell-error-expired" => tr!("shell-error-expired"),
        "shell-error-forbidden" => tr!("shell-error-forbidden"),
        "shell-error-not-found" => tr!("shell-error-not-found"),
        "shell-error-decode" => tr!("shell-error-decode"),
        "shell-error-stalled" => tr!("shell-error-stalled"),
        "shell-error-socket" => tr!("shell-error-socket"),
        "shell-error-proxy" => tr!("shell-error-proxy"),
        "shell-error-status" => {
            let status = error
                .args
                .get("status")
                .expect("status errors carry their HTTP status")
                .clone();
            tr!("shell-error-status", status = status)
        }
        "shell-error-credentials" => tr!("shell-error-credentials"),
        other => {
            tracing::warn!("unhandled core error message ID: {other}");
            tr!("shell-error-broken")
        }
    }
}

#[cfg(test)]
mod tests {
    use tabbyfin_core::CoreError;
    use tabbyfin_core::server_probe::{probe_failure, probe_version};
    use tabbyfin_i18n::tr;

    use super::{client_info, describe_core_error};

    #[test]
    fn the_client_identity_matches_the_egui_apps() {
        let info = client_info("device-id");
        assert_eq!(info.client, "Tabbyfin");
        assert_eq!(info.device_id, "device-id");
        // The workspace version, the same env! the egui app's client_info reads.
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(!info.device.is_empty(), "the host's name, or the Desktop fallback");
    }

    #[test]
    fn sign_in_errors_render_through_the_shared_catalogs() {
        let wrong = CoreError::new("wrong-credentials", "login-wrong-credentials");
        assert_eq!(describe_core_error(&wrong), tr!("login-wrong-credentials"));
        assert_eq!(describe_core_error(&wrong), "Wrong username or password.");

        let status = CoreError::new("status", "shell-error-status").with_arg("status", "500");
        let status_arg = "500".to_string();
        assert_eq!(
            describe_core_error(&status),
            tr!("shell-error-status", status = status_arg)
        );

        let expired = CoreError::new("unauthorized", "shell-error-expired");
        assert_eq!(describe_core_error(&expired), tr!("shell-error-expired"));

        let unknown = CoreError::new("future", "some-future-message");
        assert_eq!(
            describe_core_error(&unknown),
            tr!("shell-error-broken"),
            "the app's fallback"
        );
    }

    #[test]
    fn probe_errors_keep_their_login_messages_and_arguments() {
        let info = |version: Option<&str>| jellyfin::models::PublicSystemInfo {
            id: None,
            server_name: None,
            version: version.map(str::to_owned),
            product_name: None,
            local_address: None,
            startup_wizard_completed: Some(true),
        };

        let missing = probe_version(&info(None)).expect_err("a version is required");
        assert_eq!(describe_core_error(&missing), tr!("login-no-version"));

        let old = probe_version(&info(Some("10.10.7"))).expect_err("10.10 is unsupported");
        let version = "10.10.7".to_string();
        let needed = jellyfin::MIN_SUPPORTED_VERSION.to_string();
        assert_eq!(
            describe_core_error(&old),
            tr!("login-version-too-old", version = version, needed = needed)
        );

        assert_eq!(describe_core_error(&probe_failure(None)), tr!("login-unreachable"));
        assert_eq!(
            describe_core_error(&probe_failure(Some(&jellyfin::Error::NotFound))),
            tr!("login-not-jellyfin")
        );
    }
}
