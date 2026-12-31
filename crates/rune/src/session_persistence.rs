//! Headless session-account persistence harness.
//!
//! This is not a production sign-in screen or controller. Enter calls the shared core
//! `persist_sign_in` or reconnect-style `persist_account`; F calls `remove_account`. Shell
//! callbacks clear/project token-free account state through real Rune elements, while navigation,
//! parked-session teardown, server revocation, and the platform credential implementation stay
//! with the shell. Enter/F are fixture inputs, not proposed production bindings.

use std::sync::mpsc;

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::config::SavedServer;
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::session::{Session, persist_account, persist_sign_in, remove_account};

/// Shell-supplied session/account and credential adapters, plus token-free projections.
#[derive(Default)]
pub struct State {
    pub session: Option<Session>,
    pub account: Option<SavedServer>,
    pub credentials: Option<Credentials>,
    pub reconnect: bool,
    /// Fixture channel for the removed token; its contents are never rendered or logged.
    pub token_sender: Option<mpsc::Sender<Option<String>>>,
    saved: Option<SavedServer>,
    removed: Option<String>,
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
        self.removed = None;
        true
    }

    fn remove(&mut self) -> bool {
        let Some(account) = self.account.clone() else {
            return false;
        };
        let Some(credentials) = self.credentials.clone() else {
            return false;
        };
        let Some(sender) = self.token_sender.clone() else {
            return false;
        };
        remove_account(
            &account,
            &credentials,
            |key| {
                if self
                    .saved
                    .as_ref()
                    .is_some_and(|saved| saved.credential_account() == key)
                {
                    self.saved = None;
                }
                self.removed = Some(key.to_owned());
                self.action = Some("removed");
            },
            move |token| {
                let _ = sender.send(token);
            },
        );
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
    if let Some(removed) = &state.removed {
        page = page.child(text("removed").key(format!("removed-{removed}")));
    }
    page
}

/// Enter/F only map fixture input to the shared persistence interfaces.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => state.persist(),
        Key::Text(text) if text == "f" => state.remove(),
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
    use std::sync::{Arc, Mutex, MutexGuard, mpsc};
    use std::time::Duration;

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

    struct RemovalStore {
        token: Mutex<Option<String>>,
        deletes: Mutex<Vec<String>>,
    }

    impl RemovalStore {
        fn new(token: &str) -> Self {
            Self {
                token: Mutex::new(Some(token.to_owned())),
                deletes: Mutex::new(Vec::new()),
            }
        }

        fn token(&self) -> Option<String> {
            self.token.lock().expect("the token is not poisoned").clone()
        }

        fn deletes(&self) -> Vec<String> {
            self.deletes.lock().expect("the delete log is not poisoned").clone()
        }
    }

    impl CredentialStore for RemovalStore {
        fn load(&self, _account: &str) -> Option<String> {
            self.token.lock().expect("the token is not poisoned").clone()
        }

        fn store(&self, _account: &str, token: &str) -> Result<(), CoreError> {
            *self.token.lock().expect("the token is not poisoned") = Some(token.to_owned());
            Ok(())
        }

        fn delete(&self, account: &str) {
            self.deletes
                .lock()
                .expect("the delete log is not poisoned")
                .push(account.to_owned());
            *self.token.lock().expect("the token is not poisoned") = None;
        }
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

    fn account(server: &str, user: &str) -> SavedServer {
        SavedServer {
            url: format!("http://{server}/"),
            server_id: server.into(),
            user_id: user.into(),
            username: user.into(),
            server_name: None,
        }
    }

    fn old_account() -> SavedServer {
        account("old", "old")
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

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn press_enter(rt: &mut rune::Runtime<State>) {
        press(rt, Key::Enter);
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

    #[test]
    fn f_removes_the_account_and_delivers_the_token_without_projecting_it() {
        let _config_dir = ConfigDir::new("removal");
        Config::update(|config| config.volume = Some(90.0)).expect("the newer settings save");
        Config::update_and_store_sign_ins(|config| {
            config.use_account(account("keep", "keep"));
            config.use_account(account("s1", "u1"));
        });
        Config::flush_stores();

        let store = Arc::new(RemovalStore::new("secret-three"));
        let credentials = Credentials::new(store.clone());
        let (sender, receiver) = mpsc::channel();
        let target = account("s1", "u1");
        let mut rt = spec()
            .with_state(State {
                account: Some(target.clone()),
                credentials: Some(credentials),
                token_sender: Some(sender),
                saved: Some(target),
                ..State::default()
            })
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        assert_eq!(keys(&rt, "account-"), ["account-s1/u1"]);

        press(&mut rt, Key::Text("f".into()));

        assert_eq!(keys(&rt, "persistence-"), ["persistence-removed"]);
        assert_eq!(keys(&rt, "removed-"), ["removed-s1/u1"]);
        assert!(
            keys(&rt, "account-").is_empty() && keys(&rt, "server-").is_empty(),
            "the synchronous shell callback clears the stale account elements"
        );
        assert!(
            !keys(&rt, "").iter().any(|key| key.contains("secret-three")),
            "the removed token stays out of elements"
        );
        let token = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("the credential worker delivers the removed token");
        assert_eq!(token.as_deref(), Some("secret-three"));
        assert_eq!(store.deletes(), ["s1/u1"]);
        assert_eq!(store.token(), None);

        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.accounts, [account("keep", "keep")]);
        assert_eq!(loaded.server, None);
        assert_files_exclude_secrets(&["secret-three"]);
    }
}
