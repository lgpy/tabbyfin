//! Headless Rune harness for the core credential file fallback.
//!
//! This is a persistence harness, not a production sign-in screen or credential store. The shell
//! supplies a temp config folder, a fixture account name, and a fixture token; the fixture keys
//! P/W/R drive the real core functions — `fallback_path_in` for the sanitized `tokens/` path,
//! `write_private` for the write, and `read_fallback` for the read — and the view projects the
//! resulting path and only the *presence* of a token into real Rune elements, never the token
//! itself. P/W/R are fixture inputs, not proposed production bindings.
//!
//! UNRUN boundaries, explicit:
//! - no real OS keychain, Secret Service daemon, or Android Keystore: the plaintext file
//!   fallback only;
//! - no real Jellyfin server and no real secret: the token is the obvious fixture value
//!   `secret`, and no element key or text ever contains it;
//! - the Unix 0700/0600 permission assertions are `#[cfg(unix)]`, so they are compiled out on
//!   Windows and not executed here;
//! - no windowed Rune run, GPU, or physical input: the headless runtime only; no Linux, macOS,
//!   or Android;
//! - these are fixture inputs, not production bindings.

use std::path::{Path, PathBuf};

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::credentials::{fallback_path_in, read_fallback, write_private};

/// Shell-supplied fixture inputs and the fallback results projected from them.
#[derive(Default)]
pub struct State {
    /// The temp config folder the shell picked; `tokens/` is created under it.
    pub config_dir: PathBuf,
    /// The fixture account name, sanitized by `fallback_path_in`.
    pub account: String,
    /// The fixture token. It is never projected into elements.
    pub token: Option<String>,
    /// Results of the last P/W/R fixture key, projected into elements by the view.
    path: Option<String>,
    present: Option<bool>,
}

impl State {
    /// The fallback file the real `fallback_path_in` maps the fixture account to.
    fn token_path(&self) -> PathBuf {
        fallback_path_in(&self.config_dir, &self.account)
    }

    /// The path relative to the shell's config folder, with `/` separators on every platform.
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.config_dir)
            .expect("the fallback path is under the config folder")
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// P: projects the sanitized fallback path without touching the disk.
    fn project_path(&mut self) -> bool {
        let path = self.token_path();
        self.path = Some(self.relative(&path));
        true
    }

    /// W: writes the fixture token through the real `write_private`.
    fn write(&mut self) -> bool {
        let path = self.token_path();
        let written = self
            .token
            .as_deref()
            .is_some_and(|token| write_private(&path, token).is_ok());
        if written {
            self.path = Some(self.relative(&path));
        }
        written
    }

    /// R: reads the file back through the real `read_fallback`; only the token's presence is
    /// projected, never its contents.
    fn read(&mut self) -> bool {
        let path = self.token_path();
        self.present = Some(read_fallback(&path).is_some());
        true
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(path) = &state.path {
        page = page.child(text(path.as_str()).key(format!("token-path-{path}")));
    }
    if let Some(present) = state.present {
        page = page.child(if present {
            text("present").key("token-present")
        } else {
            text("absent").key("token-absent")
        });
    }
    page
}

/// P/W/R only map fixture input to the shared fallback interfaces.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Text(key) if key == "p" => state.project_path(),
        Key::Text(key) if key == "w" => state.write(),
        Key::Text(key) if key == "r" => state.read(),
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune credential fallback harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use rune::{Env, Mods};
    use tabbyfin_core::credentials::{fallback_path_in, read_fallback};

    use super::*;

    const ACCOUNT: &str = "server/user:name\\part";

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// A unique per-test temp config folder, removed on drop. No process-global directory
    /// override is touched: the folder is passed to the core helpers explicitly.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "tabbyfin-rune-credential-fallback-{}-{name}-{sequence}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("a temporary config folder");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        rt.key(KeyEvent {
            key: Key::Text(key.to_owned()),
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

    #[test]
    fn p_projects_the_sanitized_tokens_path() {
        let temp = TempDir::new("path");
        // The real helper's mapping, checked directly as well as through the fixture key.
        assert_eq!(
            fallback_path_in(Path::new("config"), ACCOUNT),
            Path::new("config").join("tokens").join("server_user_name_part")
        );

        let mut rt = runtime(State {
            config_dir: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            ..State::default()
        });
        press(&mut rt, "p");
        assert_eq!(keys(&rt, "token-path-"), ["token-path-tokens/server_user_name_part"]);
        assert!(keys(&rt, "token-present").is_empty());
        assert!(keys(&rt, "token-absent").is_empty());
    }

    #[test]
    fn w_then_r_round_trip_trims_the_token_and_rejects_blank_and_missing_files() {
        let temp = TempDir::new("round-trip");
        let path = fallback_path_in(&temp.0, ACCOUNT);

        let mut rt = runtime(State {
            config_dir: temp.0.clone(),
            account: ACCOUNT.to_owned(),
            token: Some("  secret\n".to_owned()),
            ..State::default()
        });

        press(&mut rt, "w");
        assert_eq!(keys(&rt, "token-path-"), ["token-path-tokens/server_user_name_part"]);
        // `write_private` writes the contents verbatim; the trimming is `read_fallback`'s.
        assert_eq!(std::fs::read_to_string(&path).expect("the token file"), "  secret\n");
        // Only the sanitized file name exists under `tokens/`.
        let names: Vec<_> = std::fs::read_dir(temp.0.join("tokens"))
            .expect("the tokens folder")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(names, [std::ffi::OsString::from("server_user_name_part")]);

        press(&mut rt, "r");
        assert_eq!(keys(&rt, "token-present"), ["token-present"]);
        assert_eq!(
            read_fallback(&path).as_deref(),
            Some("secret"),
            "read_fallback trims the surrounding whitespace"
        );
        assert!(
            !keys(&rt, "").iter().any(|key| key.contains("secret")),
            "the fixture token stays out of every element key"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).expect("the token file").permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(path.parent().expect("the tokens folder"))
                    .expect("the tokens folder")
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }

        // A blank token is written verbatim but reads back as no token.
        rt.update(|state, _| state.token = Some(" \n".to_owned()));
        press(&mut rt, "w");
        press(&mut rt, "r");
        assert_eq!(keys(&rt, "token-absent"), ["token-absent"]);
        assert_eq!(read_fallback(&path), None);

        // A missing file also reads back as no token.
        std::fs::remove_file(&path).expect("the token file");
        press(&mut rt, "r");
        assert_eq!(keys(&rt, "token-absent"), ["token-absent"]);
        assert_eq!(read_fallback(&path), None);
    }
}
