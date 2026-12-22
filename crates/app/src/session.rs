use jellyfin::models::{PublicSystemInfo, UserDto};
use jellyfin::{Client, ClientInfo};

use crate::i18n::tr;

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
        other => {
            tracing::warn!("unhandled core error message ID: {other}");
            tr!("shell-error-broken")
        }
    }
}
