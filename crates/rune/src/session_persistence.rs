//! Headless session-account persistence harness.
//!
//! This is not a production sign-in screen or controller. Enter calls the shared core
//! `persist_sign_in` or reconnect-style `persist_account` with shell-supplied session/credential
//! adapters, then projects the token-free saved account through real Rune elements. Navigation,
//! parked-session teardown, and the platform credential implementation stay with the shell.
//! Enter is a fixture input, not a proposed production binding.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::config::SavedServer;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::session::{Session, persist_account, persist_sign_in};

/// Shell-supplied session and credential adapter, plus the latest token-free projection.
#[derive(Default)]
pub struct State {
    pub session: Option<Session>,
    pub credentials: Option<Credentials>,
    pub reconnect: bool,
    saved: Option<SavedServer>,
    action: Option<&'static str>,
}

impl State {
    fn persist(&mut self) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        let saved = if self.reconnect {
            persist_account(session)
        } else {
            let Some(credentials) = &self.credentials else {
                return false;
            };
            persist_sign_in(session, credentials)
        };
        self.action = Some(if self.reconnect { "remembered" } else { "signed-in" });
        self.saved = Some(saved);
        true
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(action) = state.action {
        page = page.child(text(action).key(format!("persistence-{action}")));
    }
    if let Some(saved) = &state.saved {
        let account = saved.credential_account();
        page = page
            .child(text(saved.username.as_str()).key(format!("account-{account}")))
            .child(text(saved.url.as_str()).key(format!("server-{}", saved.server_id)));
    }
    page
}

/// Enter only maps fixture input to the shared persistence interfaces.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => state.persist(),
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune session persistence harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, MutexGuard};

    use jellyfin::models::{PublicSystemInfo, UserDto};
    use jellyfin::{Client, ClientInfo};
    use rune::{Env, Mods};
    use tabbyfin_core::CoreError;
    use tabbyfin_core::config::Config;
    use tabbyfin_core::credentials::CredentialStore;

    use super::*;

    #[derive(Default)]
    struct RecordingStore {
        stores: Mutex<Vec<(String, String)>>,
    }

    impl RecordingStore {
        fn stores(&self) -> Vec<(String, String)> {
            self.stores.lock().expect("the store log is not poisoned").clone()
        }
    }

    impl CredentialStore for RecordingStore {
        fn load(&self, _account: &str) -> Option<String> {
            None
        }

        fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
            self.stores
                .lock()
                .expect("the store log is not poisoned")
                .push((account.to_owned(), token.to_owned()));
            Ok(())
        }

        fn delete(&self, _account: &str) {}
    }

    /// Serializes the process-wide config override and drains writers before removing it.
    struct ConfigDir {
        _serial: MutexGuard<'static, ()>,
        dir: PathBuf,
    }

    static CONFIG_DIR: Mutex<()> = Mutex::new(());

    impl ConfigDir {
        fn new(name: &str) -> Self {
            let serial = CONFIG_DIR.lock().unwrap_or_else(|error| error.into_inner());
            let dir = std::env::temp_dir().join(format!(
                "tabbyfin-rune-session-persistence-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temporary config directory");
            // SAFETY: every test using the override holds this guard, and Drop flushes all
            // config writers before removing it.
            unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
            Self { _serial: serial, dir }
        }
    }

    impl Drop for ConfigDir {
        fn drop(&mut self) {
            Config::flush_stores();
            // SAFETY: the serial guard is still held and all writers were flushed above.
            unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn session(url: &str, token: &str, server: &str, user: &str, username: &str) -> Session {
        let client = Client::new(
            url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "rune-session-persistence-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the session URL parses")
        .with_token(token);
        Session {
            client,
            user: UserDto {
                id: user.into(),
                name: username.into(),
                server_id: Some(server.into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: PublicSystemInfo {
                id: Some(server.into()),
                server_name: Some(format!("{server} server")),
                version: Some("12.2.0".into()),
                product_name: None,
                local_address: None,
                startup_wizard_completed: Some(true),
            },
        }
    }

    fn old_account() -> SavedServer {
        SavedServer {
            url: "http://old/".into(),
            server_id: "old".into(),
            user_id: "old".into(),
            username: "old".into(),
            server_name: None,
        }
    }

    fn runtime(session: Session, credentials: Credentials, reconnect: bool) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State {
                session: Some(session),
                credentials: Some(credentials),
                reconnect,
                ..State::default()
            })
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press_enter(rt: &mut rune::Runtime<State>) {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    fn assert_files_exclude_secrets(secrets: &[&str]) {
        let dir = tabbyfin_core::config::dir();
        for file in ["config.toml", "accounts.toml"] {
            let path = dir.join(file);
            let text = std::fs::read_to_string(&path).expect("the persisted file is readable");
            for secret in secrets {
                assert!(!text.contains(secret), "{secret} leaked into {}", path.display());
            }
        }
    }

    #[test]
    fn enter_persists_a_new_session_and_projects_only_its_public_account() {
        let _config_dir = ConfigDir::new("sign-in");
        Config::update(|config| config.volume = Some(90.0)).expect("the newer settings save");
        Config::update_and_store_sign_ins(|config| config.use_account(old_account()));
        Config::flush_stores();

        let store = Arc::new(RecordingStore::default());
        let credentials = Credentials::new(store.clone());
        let session = session("https://s1.example.com/jellyfin", "secret-one", "s1", "u1", "alice");
        let expected = session.saved_server();
        let mut rt = runtime(session, credentials.clone(), false);

        press_enter(&mut rt);

        assert_eq!(keys(&rt, "persistence-"), ["persistence-signed-in"]);
        assert_eq!(keys(&rt, "account-"), ["account-s1/u1"]);
        assert_eq!(keys(&rt, "server-"), ["server-s1"]);
        assert!(
            !keys(&rt, "").iter().any(|key| key.contains("secret-one")),
            "the access token stays out of elements"
        );
        // A blocking load is a FIFO barrier: the preceding ordered token store has finished.
        assert_eq!(credentials.load("barrier"), None);
        assert_eq!(store.stores(), [("s1/u1".to_owned(), "secret-one".to_owned())]);
        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.server, Some(expected.clone()));
        assert_eq!(loaded.accounts, [expected, old_account()]);
        assert_files_exclude_secrets(&["secret-one"]);
    }

    #[test]
    fn enter_remembers_a_reconnected_session_without_storing_its_token_again() {
        let _config_dir = ConfigDir::new("reconnect");
        let store = Arc::new(RecordingStore::default());
        let credentials = Credentials::new(store.clone());
        let session = session("https://s2.example.com/jellyfin", "secret-two", "s2", "u2", "bob");
        let expected = session.saved_server();
        let mut rt = runtime(session, credentials.clone(), true);

        press_enter(&mut rt);

        assert_eq!(keys(&rt, "persistence-"), ["persistence-remembered"]);
        assert_eq!(keys(&rt, "account-"), ["account-s2/u2"]);
        assert_eq!(credentials.load("barrier"), None);
        assert!(store.stores().is_empty(), "reconnect stored a token again");
        Config::flush_stores();
        assert_eq!(Config::load().server, Some(expected));
        assert_files_exclude_secrets(&["secret-two"]);
    }
}
