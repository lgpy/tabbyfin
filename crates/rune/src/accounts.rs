//! Headless multi-account policy harness.
//!
//! This is not a production account picker or controller. U projects the shared saved-account
//! selection plan and F projects the independent current/parked forget flags through real Rune
//! elements. Credential deletion/revocation, session teardown, navigation, and persistence stay
//! with the shell. U/F are fixture inputs, not proposed production bindings.

use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, col, text};
use tabbyfin_core::config::SavedServer;
use tabbyfin_core::session::{AccountForget, AccountUse, plan_account_forget, plan_account_use};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Projection {
    Use(AccountUse),
    Forget(AccountForget),
}

/// Shell-owned account identities and the latest pure core projection.
#[derive(Default)]
pub struct State {
    pub current: Option<String>,
    pub parked: Option<String>,
    pub selected: Option<SavedServer>,
    projection: Option<Projection>,
}

impl State {
    fn project_use(&mut self) -> bool {
        let Some(selected) = self.selected.clone() else {
            return false;
        };
        self.projection = Some(Projection::Use(plan_account_use(self.parked.as_deref(), &selected)));
        true
    }

    fn project_forget(&mut self) -> bool {
        let Some(selected) = self.selected.clone() else {
            return false;
        };
        self.projection = Some(Projection::Forget(plan_account_forget(
            self.current.as_deref(),
            self.parked.as_deref(),
            &selected,
        )));
        true
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    match state.projection {
        Some(Projection::Use(action)) => {
            let key = match action {
                AccountUse::ResumeParked => "account-resume-parked",
                AccountUse::Switch => "account-switch",
            };
            page = page.child(text(key).key(key));
        }
        Some(Projection::Forget(plan)) => {
            if plan.was_current {
                page = page.child(text("forget current").key("account-forget-current"));
            }
            if plan.was_parked {
                page = page.child(text("forget parked").key("account-forget-parked"));
            }
            if !plan.was_current && !plan.was_parked {
                page = page.child(text("forget other").key("account-forget-other"));
            }
        }
        None => {}
    }
    page
}

/// U/F only map fixture input to the shared pure account policies.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Text(text) if text == "u" => state.project_use(),
        Key::Text(text) if text == "f" => state.project_forget(),
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune multi-account harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{Env, Mods};

    use super::*;

    fn account(server: &str, user: &str) -> SavedServer {
        SavedServer {
            url: format!("https://{server}.example.com/jellyfin/"),
            server_id: server.into(),
            user_id: user.into(),
            username: user.into(),
            server_name: Some(format!("{server} server")),
        }
    }

    fn runtime(selected: SavedServer) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State {
                selected: Some(selected),
                ..State::default()
            })
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn configure(rt: &mut rune::Runtime<State>, current: Option<&str>, parked: Option<&str>, selected: &SavedServer) {
        rt.update(|state, _| {
            state.current = current.map(str::to_owned);
            state.parked = parked.map(str::to_owned);
            state.selected = Some(selected.clone());
        });
    }

    fn press(rt: &mut rune::Runtime<State>, key: &str) {
        rt.key(KeyEvent {
            key: Key::Text(key.to_owned()),
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with("account-"))
            .collect()
    }

    #[test]
    fn u_projects_switch_or_resume_using_the_stable_account_identity() {
        let selected = account("server", "user");
        let mut rt = runtime(selected.clone());

        press(&mut rt, "u");
        assert_eq!(keys(&rt), ["account-switch"]);

        configure(&mut rt, None, Some("server/other"), &selected);
        press(&mut rt, "u");
        assert_eq!(keys(&rt), ["account-switch"]);

        let renamed = SavedServer {
            url: "http://localhost:8096/".into(),
            username: "renamed".into(),
            server_name: None,
            ..selected
        };
        configure(&mut rt, None, Some("server/user"), &renamed);
        press(&mut rt, "u");
        assert_eq!(keys(&rt), ["account-resume-parked"]);
    }

    #[test]
    fn f_projects_current_and_parked_forget_flags_independently() {
        let selected = account("server", "user");
        let mut rt = runtime(selected.clone());

        press(&mut rt, "f");
        assert_eq!(keys(&rt), ["account-forget-other"]);

        configure(&mut rt, Some("server/user"), Some("server/other"), &selected);
        press(&mut rt, "f");
        assert_eq!(keys(&rt), ["account-forget-current"]);

        configure(&mut rt, Some("server/other"), Some("server/user"), &selected);
        press(&mut rt, "f");
        assert_eq!(keys(&rt), ["account-forget-parked"]);

        configure(&mut rt, Some("server/user"), Some("server/user"), &selected);
        press(&mut rt, "f");
        assert_eq!(
            keys(&rt),
            ["account-forget-current", "account-forget-parked"],
            "one identity can occupy both session slots"
        );
    }
}
