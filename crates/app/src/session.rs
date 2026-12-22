pub use tabbyfin_core::session::{
    AccountUse, ReconnectBackoff, RestoreFailure, SavedSession, Session, classify_restore_failure, persist_account,
    persist_sign_in, plan_account_forget, plan_account_use, remove_account, restore_session, revoke_session,
    sign_in_with_password,
};

use jellyfin::ClientInfo;

use crate::i18n::tr;

pub fn client_info(device_id: &str) -> ClientInfo {
    #[cfg(not(target_os = "android"))]
    let device = gethostname::gethostname().to_string_lossy().into_owned();
    #[cfg(target_os = "android")]
    let device = crate::android::device_name().unwrap_or_default();
    ClientInfo {
        client: "Tabbyfin".into(),
        device: if device.is_empty() {
            if cfg!(target_os = "android") {
                "Android"
            } else {
                "Desktop"
            }
            .into()
        } else {
            device
        },
        device_id: device_id.to_owned(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

/// User-facing message for an API error.
pub fn describe_error(err: &jellyfin::Error) -> String {
    describe_core_error(&tabbyfin_core::CoreError::from_jellyfin(err))
}

/// User-facing message for a structured core error. Core owns the variant mapping; this shell
/// only renders its stable message IDs and arguments in the current interface language.
pub fn describe_core_error(error: &tabbyfin_core::CoreError) -> String {
    match error.message_id.as_str() {
        "login-wrong-credentials" => tr!("login-wrong-credentials"),
        "login-quick-connect-off" => tr!("login-quick-connect-off"),
        "login-quick-connect-expired" => tr!("login-quick-connect-expired"),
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
        "player-not-streamable" => tr!("player-not-streamable"),
        "player-server-refused" => {
            let code = error
                .args
                .get("code")
                .expect("playback refusals carry the server's code")
                .clone();
            tr!("player-server-refused", code = code)
        }
        "player-no-media" => tr!("player-no-media"),
        other => {
            tracing::warn!("unhandled core error message ID: {other}");
            tr!("shell-error-broken")
        }
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::PublicSystemInfo;
    use tabbyfin_core::CoreError;
    use tabbyfin_core::server_probe::{probe_failure, probe_version};

    use super::describe_core_error;
    use crate::i18n::tr;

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
    fn probe_errors_keep_their_login_messages_and_arguments() {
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

    #[test]
    fn quick_connect_errors_keep_their_login_messages() {
        assert_eq!(
            describe_core_error(&CoreError::new("quick-connect-off", "login-quick-connect-off")),
            tr!("login-quick-connect-off")
        );
        assert_eq!(
            describe_core_error(&CoreError::new("quick-connect-expired", "login-quick-connect-expired",)),
            tr!("login-quick-connect-expired")
        );
    }

    #[test]
    fn playback_offer_errors_keep_their_existing_messages() {
        assert_eq!(
            describe_core_error(&CoreError::new("not-streamable", "player-not-streamable")),
            tr!("player-not-streamable")
        );
        assert_eq!(
            describe_core_error(
                &CoreError::new("server-refused", "player-server-refused").with_arg("code", "NotAllowed")
            ),
            tr!("player-server-refused", code = "NotAllowed")
        );
        assert_eq!(
            describe_core_error(&CoreError::new("no-media", "player-no-media")),
            tr!("player-no-media")
        );
    }
}
