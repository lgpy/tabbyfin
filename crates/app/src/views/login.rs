//! Sign-in: the saved accounts to continue as, or the form (server, user name, password).
//! (Being ported; see git history for the egui version.)

use rune::{Cx, El, TextEdit, Tx, col, text};

use crate::app::State;
use crate::config::SavedServer;
use crate::session::Session;
use crate::theme::text as text_style;
use crate::views::Page;

/// What the sign-in screen asks the app to do.
pub enum LoginEvent {
    LoggedIn(Box<Session>),
    /// The server answered, and the form was opened with resume_saved_session.
    ServerReachable,
    /// Sign in to a saved account with its stored token.
    UseAccount(SavedServer),
    /// Remove a saved account.
    ForgetAccount(SavedServer),
    /// Go back to the session that was signed in (adding an account).
    Cancel,
}

/// Values to start the form with, e.g. after sign-out or an expired session.
pub struct Prefill {
    pub url: String,
    pub username: String,
    pub error: Option<String>,
    pub resume_saved_session: bool,
}

pub struct Login {
    #[allow(dead_code)]
    device_id: String,
    accounts: Vec<SavedServer>,
    can_cancel: bool,
    #[allow(dead_code)]
    prefill: Option<Prefill>,
    url: TextEdit,
    username: TextEdit,
    password: TextEdit,
}

impl Login {
    pub fn new(
        device_id: String,
        accounts: Vec<SavedServer>,
        can_cancel: bool,
        prefill: Option<Prefill>,
    ) -> Self {
        let (url, username) = match &prefill {
            Some(p) => (p.url.clone(), p.username.clone()),
            None => (String::new(), String::new()),
        };
        Self {
            device_id,
            accounts,
            can_cancel,
            prefill,
            url: TextEdit::new(url),
            username: TextEdit::new(username),
            password: TextEdit::new("").secure(),
        }
    }

    pub fn set_can_cancel(&mut self, can_cancel: bool) {
        self.can_cancel = can_cancel;
    }

    pub fn set_accounts(&mut self, accounts: Vec<SavedServer>) {
        self.accounts = accounts;
    }

    /// Stops a resume in flight (its account was just removed).
    pub fn stop_resuming(&mut self) {}

    pub fn text_focused(&self) -> bool {
        self.url.focused || self.username.focused || self.password.focused
    }

    /// Polls the sign-in tasks; returns what the screen asks the app to do, if anything.
    pub fn poll(&mut self, _wake: &crate::task::Wake, _tx: &mut Tx) -> Option<LoginEvent> {
        None
    }
}

impl Page for Login {
    fn title(&self) -> String {
        "Sign in".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let t = s.tokens(cx);
        let scale = s.text_scale(cx);
        let mut page = col()
            .key("login")
            .w_full()
            .h_full()
            .center()
            .gap(12.0)
            .child(
                text("Tabbyfin")
                    .font(text_style::style("2xl", scale))
                    .color(t.ink),
            );
        for account in &self.accounts {
            page = page.child(
                text(account.username.clone())
                    .font(text_style::style("base", scale))
                    .color(t.ink),
            );
        }
        if self.can_cancel {
            page = page.child(
                text("Back to your account")
                    .font(text_style::style("sm", scale))
                    .color(t.ink_muted),
            );
        }
        page
    }
}
