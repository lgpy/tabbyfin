//! The accounts this phone knows, in the config every version of the app has kept them in.

use std::sync::{Arc, Mutex};

use tabbyfin_core::config::{Config, SavedServer};
use tabbyfin_core::session::{self, ReconnectBackoff as CoreBackoff};

use crate::dto::{AccountForget, AccountUse, SavedAccount};

/// The accounts signed in before: the one used last first.
#[uniffi::export]
pub fn saved_accounts() -> Vec<SavedAccount> {
    // A sign-in is written in the background: this would read the file from before it.
    Config::flush_stores();
    let config = Config::load();
    let mut accounts: Vec<SavedServer> = config.server.into_iter().collect();
    for account in config.accounts {
        let key = account.credential_account();
        if accounts.iter().all(|known| known.credential_account() != key) {
            accounts.push(account);
        }
    }
    accounts.into_iter().map(SavedAccount::from).collect()
}

/// Whether the last session was left signed in, so opening the app goes back to it.
#[uniffi::export]
pub fn stays_signed_in() -> bool {
    Config::load().server.is_some()
}

/// The account restored at launch, if the last session was left signed in.
#[uniffi::export]
pub fn current_account() -> Option<SavedAccount> {
    Config::load().server.map(SavedAccount::from)
}

/// This install's id, by which the server knows its sign-ins.
#[uniffi::export]
pub fn device_id() -> String {
    Config::load().device_id
}

/// The oldest Jellyfin version this build works with, as the sign-in note names it.
#[uniffi::export]
pub fn min_supported_version() -> String {
    jellyfin::MIN_SUPPORTED_VERSION.to_string()
}

/// Whether choosing `selected` on the sign-in form returns to the parked account or switches to it.
#[uniffi::export]
pub fn plan_account_use(parked: Option<SavedAccount>, selected: SavedAccount) -> AccountUse {
    let parked = parked.map(SavedServer::from);
    let parked_key = parked.as_ref().map(SavedServer::credential_account);
    let selected = SavedServer::from(selected);
    match session::plan_account_use(parked_key.as_deref(), &selected) {
        session::AccountUse::ResumeParked => AccountUse::ResumeParked,
        session::AccountUse::Switch => AccountUse::Switch,
    }
}

/// Which of the current and parked sessions forgetting `selected` affects.
#[uniffi::export]
pub fn plan_account_forget(
    current: Option<SavedAccount>,
    parked: Option<SavedAccount>,
    selected: SavedAccount,
) -> AccountForget {
    let key = |account: SavedAccount| SavedServer::from(account).credential_account();
    let current = current.map(key);
    let parked = parked.map(key);
    let planned = session::plan_account_forget(current.as_deref(), parked.as_deref(), &SavedServer::from(selected));
    AccountForget {
        was_current: planned.was_current,
        was_parked: planned.was_parked,
    }
}

/// Core's reconnect delay rule, handed to the shell so it doesn't repeat the schedule: ten seconds
/// at first, doubling on each failed attempt up to a minute.
#[derive(uniffi::Object)]
pub struct ReconnectBackoff(Mutex<CoreBackoff>);

impl ReconnectBackoff {
    fn fresh() -> Self {
        Self(Mutex::new(CoreBackoff::new()))
    }
}

#[uniffi::export]
impl ReconnectBackoff {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::fresh())
    }

    /// How long to wait before the next attempt.
    pub fn wait_ms(&self) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .wait()
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX)
    }

    /// Records a failed attempt and returns the delay before the next one.
    pub fn failed_ms(&self) -> u64 {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .failed()
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX)
    }
}

impl Default for ReconnectBackoff {
    fn default() -> Self {
        Self::fresh()
    }
}

impl From<SavedServer> for SavedAccount {
    fn from(server: SavedServer) -> Self {
        let account_key = server.credential_account();
        Self {
            url: server.url,
            server_id: server.server_id,
            user_id: server.user_id,
            username: server.username,
            server_name: server.server_name,
            account_key,
        }
    }
}

impl From<SavedAccount> for SavedServer {
    fn from(account: SavedAccount) -> Self {
        Self {
            url: account.url,
            server_id: account.server_id,
            user_id: account.user_id,
            username: account.username,
            server_name: account.server_name,
        }
    }
}

#[cfg(test)]
mod tests {
    use tabbyfin_engine::testing::ConfigDir;

    use super::*;

    fn saved(url: &str, server: &str, user: &str) -> SavedServer {
        SavedServer {
            url: url.into(),
            server_id: server.into(),
            user_id: user.into(),
            username: user.into(),
            server_name: Some(format!("{server} server")),
        }
    }

    #[test]
    fn saved_accounts_carry_their_credential_key_and_current_account() {
        let _config = ConfigDir::new("bridge-accounts-current");
        Config::update(|config| {
            config.device_id = "device".into();
            config.use_account(saved("http://one/", "s1", "u1"));
            config.accounts.push(saved("http://two/", "s2", "u2"));
        })
        .expect("config saves");

        let accounts = saved_accounts();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].username, "u1");
        assert_eq!(accounts[0].account_key, "s1/u1");
        assert_eq!(accounts[1].account_key, "s2/u2");
        assert!(stays_signed_in());
        assert_eq!(current_account().expect("current").account_key, "s1/u1");
    }

    #[test]
    fn account_use_resumes_the_parked_account_only_by_identity() {
        let parked = SavedAccount::from(saved("http://one/", "s1", "u1"));
        let same = SavedAccount::from(saved("https://moved.example/jellyfin/", "s1", "u1"));
        let other = SavedAccount::from(saved("http://one/", "s1", "u2"));
        assert_eq!(plan_account_use(Some(parked.clone()), same), AccountUse::ResumeParked);
        assert_eq!(plan_account_use(Some(parked), other.clone()), AccountUse::Switch);
        assert_eq!(plan_account_use(None, other), AccountUse::Switch);
    }

    #[test]
    fn account_forget_plans_current_and_parked_independently() {
        let account = SavedAccount::from(saved("http://one/", "s1", "u1"));
        let moved = SavedAccount::from(saved("http://one/", "s1", "u1"));
        let other = SavedAccount::from(saved("http://two/", "s2", "u2"));
        let both = plan_account_forget(Some(account.clone()), Some(moved), account.clone());
        assert!(both.was_current && both.was_parked);
        let neither = plan_account_forget(Some(account.clone()), None, other);
        assert!(!neither.was_current && !neither.was_parked);
    }

    #[test]
    fn reconnect_backoff_doubles_from_ten_seconds_to_a_minute() {
        let backoff = ReconnectBackoff::new();
        assert_eq!(backoff.wait_ms(), 10_000);
        assert_eq!(backoff.failed_ms(), 20_000);
        assert_eq!(backoff.failed_ms(), 40_000);
        assert_eq!(backoff.failed_ms(), 60_000);
        assert_eq!(backoff.failed_ms(), 60_000);
        assert_eq!(backoff.wait_ms(), 60_000);
    }

    #[test]
    fn the_min_supported_version_is_the_clients() {
        assert_eq!(min_supported_version(), jellyfin::MIN_SUPPORTED_VERSION.to_string());
    }
}
