//! The accounts this phone knows, in the config every version of the app has kept them in.

use tabbyfin_core::config::{Config, SavedServer};

use crate::dto::SavedAccount;

/// The accounts signed in before: the one used last first.
#[uniffi::export]
pub fn saved_accounts() -> Vec<SavedAccount> {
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

/// This install's id, by which the server knows its sign-ins.
#[uniffi::export]
pub fn device_id() -> String {
    Config::load().device_id
}

impl From<SavedServer> for SavedAccount {
    fn from(server: SavedServer) -> Self {
        Self {
            url: server.url,
            server_id: server.server_id,
            user_id: server.user_id,
            username: server.username,
            server_name: server.server_name,
        }
    }
}
