//! The sign-in screens, driven through real Rune elements: a server-address field with Connect,
//! then the probed server's username + password form (a real `text_input` and a real
//! `secret_input` now that the pin enables `text-edit`), then a minimal signed-in confirmation.
//! When launch finds saved accounts but no current account to restore, an account picker lists
//! them — each row *user on server*, as the egui app labels it — pressed to restore that account,
//! with a *Use another server* way back to the address field. Every label and error renders
//! through the shared `tr!`, so this shell shows the same translations as the egui app.
//!
//! The flows call the UI-independent core directly: `server_probe::candidates`/`probe` for the
//! address, `session::sign_in_with_password` for the form, `persist_sign_in` on success, and the
//! launch path `Config::load` → saved account → token load → `restore_session` with
//! `classify_restore_failure`, so a sign-in the egui app made is recognized here. The picker's
//! restore action runs that same launch logic for the chosen account, and every restore outcome
//! follows the egui app's token policy: an expired token is deleted while the account record
//! stays, an unreachable server keeps its token and offers a retry, a missing token goes to
//! sign-in, and a restored session marks its account current (`persist_account`, as the egui
//! app's `remember` does before its confirmation) and shows the signed-in confirmation.
//!
//! Deliberately NOT here (each is a later slice): browsing, playback, settings, signing out or
//! forgetting an account, Quick Connect, offline reconnect UI, and startup-progress rendering.
//! Rollback is deleting this crate; the egui app is untouched.

use std::sync::Arc;

use jellyfin::models::{BaseItemDto, PublicSystemInfo};
use jellyfin::{Client, Error};
use rune::edit::SecretInput;
use rune::{
    AppSpec, Cx, El, KeyEvent, TextEdit, TextStyle, Tx, Waker, WindowPlacement, col, el, secret_input, text, text_input,
};
use tabbyfin_core::CoreError;
use tabbyfin_core::config::{Config, SavedServer};
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::runtime::Task;
use tabbyfin_core::server_probe;
use tabbyfin_core::session::{
    RestoreFailure, Session, classify_restore_failure, persist_account, persist_sign_in, restore_session,
    sign_in_with_password,
};
use tabbyfin_engine::services::{AppEvent, Services};
use tabbyfin_engine::session::{client_info, describe_core_error};
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use crate::browse::downloads::{Reconnect, Reconnected, offline_session};
use crate::browse::{Browser, PlayerPage};
use crate::credentials::KeyringFileStore;
use crate::ui::Layers;
use crate::window::{self, Window};

/// How long a launch restore whose server was unreachable waits before asking again, as the
/// sign-in form's reconnect does.
const RETRY_INTERVAL: f64 = 5.;

/// Which screen the shell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The server address field and Connect.
    Address,
    /// The probed server's username + password form.
    SignIn,
    /// Signed in, browsing.
    SignedIn,
    /// The saved accounts to continue as, when launch found no current account to restore.
    Accounts,
}

/// Why a saved account's restore failed, with the server's client when one was built.
struct RestoreError {
    /// `None` is a missing token, as the egui app's restore reports it.
    error: Option<Error>,
    /// The client with the saved token, which an offline session keeps for reconnecting.
    client: Option<Client>,
}

/// One completed core operation delivered to the shell's poll.
enum Outcome {
    Probe(Result<(Client, PublicSystemInfo), CoreError>),
    SignIn(Result<Box<Session>, CoreError>),
    Restore(Result<Box<Session>, RestoreError>),
}

/// The shell's state: the launch config, the platform credential store, the form models, and
/// the running core task.
pub struct State {
    /// The config loaded at launch: the device id and the account to restore.
    config: Config,
    /// The platform credential store, sharing the egui app's on-disk state.
    credentials: Credentials,
    pub(crate) screen: Screen,
    address: TextEdit,
    username: TextEdit,
    password: SecretInput,
    /// The probed server and its client, parked behind the sign-in form.
    server: Option<PublicSystemInfo>,
    client: Option<Client>,
    /// The failure to render, through the shared message ids.
    pub(crate) error: Option<CoreError>,
    wake: Option<Waker>,
    task: Option<Task<Outcome>>,
    /// The signed-in session and its pages.
    browser: Option<Browser>,
    pub(crate) window: Window,
    /// What floats over the page.
    pub(crate) layers: Layers,
    /// Pages opened outside a handler, which the next poll has to draw.
    fresh: bool,
    /// The saved account a restore is trying, for the expired-token policy and prefill.
    restoring: Option<SavedServer>,
    /// The saved account whose restore found the server unreachable: its token was kept, and
    /// the address screen offers a retry, as the egui app's reconnect does.
    retry: Option<SavedServer>,
    /// Offline: asking the server again until it answers.
    reconnect: Option<Reconnect>,
    /// Whether the restore on its way may open the offline downloads when the server is unreachable.
    restore_allow_reconnect: bool,
    /// When to ask again for a launch restore whose server was unreachable, on the shell's clock.
    auto_retry: Option<f64>,
}

impl State {
    /// The launch state: the loaded config and the platform credential store. The screen launch
    /// opens on follows the egui app's `App::new`: a current account is restored (setup runs
    /// that restore); with none, the saved accounts are offered to pick between.
    pub fn new(config: Config, credentials: Credentials) -> Self {
        let screen = if config.server.is_none() && !config.accounts.is_empty() {
            Screen::Accounts
        } else {
            Screen::Address
        };
        Self {
            window: Window::new(&config),
            config,
            credentials,
            screen,
            address: TextEdit::default(),
            username: TextEdit::default(),
            password: SecretInput::empty().single_line(),
            server: None,
            client: None,
            error: None,
            wake: None,
            task: None,
            browser: None,
            layers: Layers::default(),
            fresh: false,
            restoring: None,
            retry: None,
            reconnect: None,
            restore_allow_reconnect: false,
            auto_retry: None,
        }
    }

    /// Connect: probe the address's candidates on the core runtime. Startup-progress rendering
    /// is deliberately not wired yet; the probe's retry policy still runs inside core.
    fn connect(&mut self) {
        // A launch whose server was unreachable is waiting for it to answer: the button tries the
        // saved session again, as the egui app's sign-in form does once the server is back.
        if self.auto_retry.is_some()
            && let Some(saved) = self.retry.clone()
        {
            self.restore_account(saved, true);
            return;
        }
        self.task = None;
        self.error = None;
        // The user's attempt replaces a pending reconnect, as the egui app's does.
        self.retry = None;
        self.auto_retry = None;
        self.server = None;
        self.client = None;
        let input = self.address.text.trim().to_owned();
        if input.is_empty() {
            self.error = Some(CoreError::new("address-required", "login-address-required"));
            return;
        }
        let candidates = server_probe::candidates(&input);
        let info = client_info(&self.config.device_id);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::Probe(server_probe::probe(candidates, info, |_| {}).await)
        }));
    }

    /// Sign in: exchange the username and password for a session on the probed server. The
    /// password is exposed only here, at submit, and never kept in the element tree.
    fn sign_in(&mut self) {
        self.task = None;
        self.error = None;
        self.retry = None;
        let username = self.username.text.trim().to_owned();
        if username.is_empty() {
            self.error = Some(CoreError::new("username-required", "login-username-required"));
            return;
        }
        let (Some(client), Some(server)) = (self.client.clone(), self.server.clone()) else {
            return;
        };
        let password = self.password.expose_secret(str::to_owned);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::SignIn(
                sign_in_with_password(client, username, password, server)
                    .await
                    .map(Box::new),
            )
        }));
    }

    /// Restore a saved account with its stored token. The launch path and the account picker's
    /// restore action share this logic, so a sign-in either shell made is recognized. Credential
    /// loading blocks its caller, so it runs on a blocking thread, as the egui app's restore does.
    fn restore_account(&mut self, saved: SavedServer, allow_reconnect: bool) {
        self.task = None;
        self.error = None;
        self.retry = None;
        self.auto_retry = None;
        self.restore_allow_reconnect = allow_reconnect;
        self.restoring = Some(saved.clone());
        let account = saved.credential_account();
        let credentials = self.credentials.clone();
        let info = client_info(&self.config.device_id);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some(Task::spawn(move || wake(), async move {
            let token = tokio::task::spawn_blocking(move || credentials.load(&account))
                .await
                .ok()
                .flatten();
            let Some(token) = token else {
                return Outcome::Restore(Err(RestoreError {
                    error: None,
                    client: None,
                }));
            };
            let client = match Client::new(&saved.url, info) {
                Ok(client) => client.with_token(token),
                Err(error) => {
                    return Outcome::Restore(Err(RestoreError {
                        error: Some(error),
                        client: None,
                    }));
                }
            };
            let failed = client.clone();
            Outcome::Restore(
                restore_session(client)
                    .await
                    .map(Box::new)
                    .map_err(|error| RestoreError {
                        error: Some(error),
                        client: Some(failed),
                    }),
            )
        }));
    }

    /// The picker's way back to the address field, as the egui app's *Use another server*.
    fn use_another_server(&mut self) {
        self.task = None;
        self.error = None;
        self.retry = None;
        self.auto_retry = None;
        self.screen = Screen::Address;
    }

    /// Has the next poll draw what a test changed behind the page's back.
    #[cfg(test)]
    pub(crate) fn redraw(&mut self) {
        self.fresh = true;
    }

    #[cfg(test)]
    fn session(&self) -> Option<&Session> {
        self.browser.as_ref().map(|browser| &browser.services.session)
    }

    pub(crate) fn browser(&self) -> Option<&Browser> {
        self.browser.as_ref()
    }

    pub(crate) fn browser_mut(&mut self) -> Option<&mut Browser> {
        self.browser.as_mut()
    }

    pub(crate) fn open_item(&mut self, item: &BaseItemDto, tx: &mut Tx) {
        if let Some(browser) = &mut self.browser {
            browser.open_item(item, tx);
        }
    }

    pub(crate) fn back(&mut self, tx: &mut Tx) {
        if let Some(browser) = &mut self.browser {
            browser.back(tx);
        }
    }

    pub(crate) fn retry_page(&mut self) {
        if let Some(browser) = &mut self.browser {
            browser.retry();
        }
    }

    /// Opens Home for a session that was just signed in or restored.
    pub(crate) fn signed_in(&mut self, session: Session) {
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.browser = Some(Browser::new(session, &self.config, wake));
        self.reconnect = None;
        self.restore_allow_reconnect = false;
        self.auto_retry = None;
        self.screen = Screen::SignedIn;
        self.fresh = true;
    }

    /// Opens the signed-in screen offline, with the account's downloads alone, and starts asking
    /// the server again until it answers.
    fn open_offline(&mut self, session: Session, saved: SavedServer) {
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.reconnect = Some(Reconnect::new(
            saved,
            self.credentials.clone(),
            self.config.device_id.clone(),
            wake.clone(),
        ));
        self.browser = Some(Browser::offline(session, &self.config, wake));
        self.screen = Screen::SignedIn;
        self.error = None;
        self.retry = None;
        self.auto_retry = None;
        self.restoring = None;
        self.restore_allow_reconnect = false;
        self.fresh = true;
    }

    /// The component gallery, on a session with a server that isn't there.
    #[cfg(any(test, feature = "snap"))]
    pub(crate) fn open_gallery(&mut self) {
        let client = Client::new("http://127.0.0.1:1", client_info("gallery")).expect("a plain address");
        self.signed_in(Session {
            client: client.with_token("gallery"),
            user: serde_json::from_value(serde_json::json!({ "Id": "gallery", "Name": "Ana" })).expect("a user"),
            server: serde_json::from_value(serde_json::json!({ "Id": "gallery" })).expect("a server"),
        });
        if let Some(browser) = &mut self.browser {
            browser.open_gallery();
        }
    }

    /// The server ended the session: the same policy as at launch, the token goes and the sign-in
    /// form is filled in.
    fn expire(&mut self, error: Error) {
        self.restoring = self.leave().map(|session| session.saved_server());
        self.restore_allow_reconnect = false;
        finish(
            self,
            Outcome::Restore(Err(RestoreError {
                error: Some(error),
                client: None,
            })),
        );
    }

    /// Ends the open session's work and closes its pages. The account itself stays saved.
    fn leave(&mut self) -> Option<Session> {
        self.layers.clear();
        self.reconnect = None;
        self.auto_retry = None;
        let mut browser = self.browser.take()?;
        browser.services.end();
        Some(browser.services.session)
    }

    /// What the session asked the shell to do.
    fn on_event(&mut self, event: AppEvent, tx: &mut Tx) {
        match event {
            AppEvent::Toast(toast) => self.toast(toast),
            AppEvent::SessionExpired => self.expire(Error::Unauthorized),
            AppEvent::ToggleFullscreen => tx.toggle_full_screen(),
            AppEvent::AppearanceChanged => {
                self.config = Config::load();
                tabbyfin_i18n::apply(self.config.language.unwrap_or_else(crate::system));
                if let Some(browser) = &mut self.browser {
                    browser.restyle(&self.config);
                }
            }
            AppEvent::PlaybackStarted => {
                self.close_popup();
                if let Some(browser) = &mut self.browser {
                    browser.player_started(tx);
                }
            }
            AppEvent::PlaybackEnded | AppEvent::LeavePlayer => {
                self.close_popup();
                if let Some(browser) = &mut self.browser {
                    browser.player_ended(tx);
                }
            }
            // Accounts have no menu here yet.
            AppEvent::SignOut | AppEvent::AddAccount | AppEvent::SwitchAccount(_) => {}
        }
    }

    /// Whether nothing the screen shows is still on its way, for a snapshot to wait on.
    pub fn settled(&self) -> bool {
        self.task.is_none() && self.browser.as_ref().is_none_or(Browser::settled)
    }

    /// Retry a saved account whose server was unreachable: its token was kept, so the same
    /// restore runs again, as the egui app's reconnect does once the server answers.
    fn retry_restore(&mut self) {
        if let Some(saved) = self.retry.clone() {
            self.restore_account(saved, false);
        }
    }

    /// Moves an offline session's reconnect on; returns whether the screen changed.
    fn poll_reconnect(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let playing = self
            .browser
            .as_ref()
            .is_some_and(|browser| browser.services.playback.is_active());
        let Some(outcome) = self
            .reconnect
            .as_mut()
            .and_then(|reconnect| reconnect.tick(clock, playing, tx))
        else {
            return false;
        };
        match outcome {
            Reconnected::Online(session) => {
                self.leave();
                persist_account(&session);
                self.signed_in(*session);
                self.toast(Toast::success(tr!("shell-back-online")));
                true
            }
            Reconnected::Expired => {
                self.reconnect = None;
                self.expire(Error::Unauthorized);
                true
            }
        }
    }

    /// Asks again for a launch restore whose server was unreachable once the wait is up, as the
    /// egui app's sign-in form keeps reconnecting until the server answers. Returns whether the
    /// screen changed.
    fn poll_auto_retry(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(due) = self.auto_retry else {
            return false;
        };
        if self.task.is_some() || self.browser.is_some() || self.retry.is_none() {
            self.auto_retry = None;
            return false;
        }
        if clock < due {
            tx.wake_after(std::time::Duration::from_secs_f64((due - clock).max(0.001)));
            return false;
        }
        self.auto_retry = None;
        if let Some(saved) = self.retry.clone() {
            self.restore_account(saved, false);
        }
        true
    }
}

/// The production launch state: the loaded config and the OS credential store. Runs when the
/// app launches, after `run` set the platform capabilities.
fn production() -> State {
    State::new(Config::load(), Credentials::new(Arc::new(KeyringFileStore::system())))
}

fn setup(state: &mut State, wake: Waker) {
    if !cfg!(test) {
        state.window.start(wake.clone());
    }
    state.wake = Some(wake);
    #[cfg(feature = "snap")]
    if std::env::var_os("TABBYFIN_GALLERY").is_some() {
        state.open_gallery();
        return;
    }
    // The launch path: a current account from the last sign-in — whichever shell made it — is
    // restored with its stored token, so an existing egui sign-in is recognized. With no current
    // account, `State::new` opened the picker over the saved accounts instead.
    if let Some(saved) = state.config.server.clone() {
        state.restore_account(saved, true);
    }
}

/// Delivers a completed core result through Rune's ordinary poll hook.
fn poll(state: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = std::mem::take(&mut state.fresh);
    if let Some(outcome) = state.task.as_mut().and_then(Task::poll) {
        state.task = None;
        let allow_reconnect = state.restore_allow_reconnect;
        finish(state, outcome);
        if allow_reconnect && state.screen == Screen::Address && state.retry.is_some() {
            state.auto_retry = Some(clock + RETRY_INTERVAL);
        }
        changed = true;
    }
    if let Some(browser) = &mut state.browser {
        let (moved, expired, events) = browser.poll(clock, tx, &mut state.layers);
        changed |= moved || !events.is_empty();
        match expired {
            Some(error) => state.expire(error),
            None => {
                for event in events {
                    state.on_event(event, tx);
                }
            }
        }
    }
    changed |= state.poll_reconnect(clock, tx);
    changed |= state.poll_auto_retry(clock, tx);
    if state.window.is_picture() && state.page::<PlayerPage>().is_none() {
        state.window.leave_picture(tx);
        changed = true;
    }
    let services = state.browser.as_mut().map(|browser| &mut browser.services);
    state.window.tick(services, tx);
    changed |= state.layers.tick(clock, tx);
    changed
}

/// Rune's `App::on_placement`.
pub(crate) fn moved(state: &mut State, placement: WindowPlacement, tx: &mut Tx) -> bool {
    state.window.moved(placement, tx);
    false
}

/// The window closed or the app quits, whichever comes first: ends what the session does on the
/// server, and saves what still waits to be saved.
pub(crate) fn quit(state: &mut State, _: &mut Tx) {
    // Shutting down reads the settings again: stores already queued have to land first.
    Config::flush_stores();
    state.window.shut_down();
    Services::shut_down(state.browser.take().iter_mut().map(|browser| &mut browser.services));
    Config::flush_stores();
}

/// Acts on a finished sign-in step.
fn finish(state: &mut State, outcome: Outcome) {
    match outcome {
        Outcome::Probe(Ok((client, server))) => {
            state.client = Some(client);
            state.server = Some(server);
            state.screen = Screen::SignIn;
        }
        Outcome::Probe(Err(error)) => state.error = Some(error),
        Outcome::SignIn(Ok(session)) => {
            // Persist through the shared on-disk state: the token to the credential store under
            // the same service and account key the egui app uses, the account to accounts.toml.
            persist_sign_in(&session, &state.credentials);
            state.signed_in(*session);
            state.password.clear();
        }
        Outcome::SignIn(Err(error)) => state.error = Some(error),
        Outcome::Restore(Ok(session)) => {
            // The egui app marks the restored account current before the confirmation:
            // `finish_restore` runs `remember` — core's `persist_account`, which merges the
            // account into the latest settings (`config.server` becomes the restored account,
            // first in the list) and queues the sign-ins file — and only then `show_signed_in`.
            // The token is not rewritten; the restore only read it.
            persist_account(&session);
            state.signed_in(*session);
            state.restoring = None;
            state.retry = None;
        }
        Outcome::Restore(Err(failed)) => {
            let failure = classify_restore_failure(failed.error.as_ref());
            if let RestoreFailure::Expired(_) = &failure
                && let Some(saved) = &state.restoring
            {
                // Core's token policy: a rejected token is removed. The saved account record
                // stays, as the egui app's launch keeps it for the other shell.
                state.credentials.delete_ordered(saved.credential_account());
            }
            // An unreachable launch with downloads to show opens them offline, as the egui app
            // does, and keeps trying the server in the background.
            if state.restore_allow_reconnect
                && matches!(&failure, RestoreFailure::Unreachable(_))
                && let (Some(client), Some(saved)) = (failed.client, state.restoring.clone())
                && let Some(session) = offline_session(client, &saved)
            {
                state.open_offline(session, saved);
                return;
            }
            state.restore_allow_reconnect = false;
            state.error = failure.core_error().cloned();
            state.screen = Screen::Address;
            // An unreachable server keeps its token and offers a retry, as the egui app's
            // launch resumes the saved session once the server answers; every other failure
            // goes to sign-in without one.
            state.retry = match &failure {
                RestoreFailure::Unreachable(_) => state.restoring.clone(),
                _ => None,
            };
            // Pre-fill the saved server and username, as the egui app's launch does.
            if let Some(saved) = state.restoring.take() {
                state.address = TextEdit::new(saved.url);
                state.username = TextEdit::new(saved.username);
            }
        }
    }
}

fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if state.window.zoom_key(event) {
        return true;
    }
    // An open menu or dialog has the keyboard to itself.
    if state.layers.modal() {
        return false;
    }
    if state.picture_key(event, tx) {
        return true;
    }
    let clock = tx.clock();
    let Some(browser) = &mut state.browser else {
        return false;
    };
    let (taken, expired) = browser.on_key(event, clock, tx, &mut state.layers);
    if let Some(error) = expired {
        state.expire(error);
    }
    taken
}

/// A push button: a keyed element whose press runs the screen action.
fn button(label: String, key: &'static str, action: fn(&mut State)) -> El {
    el().key(key)
        .padding(8.0)
        .on_press(move |state: &mut State| action(state))
        .child(text(label))
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    state.window.dress(cx);
    if let Some(browser) = &state.browser {
        return browser.view(state, cx);
    }
    let mut page = col().padding(24.0).gap(12.0).w_full();
    match state.screen {
        Screen::Address => {
            page = page
                .child(text(tr!("login-server-address")).key("label-address"))
                .child(
                    text_input(&state.address, TextStyle::new(14.0, 400.0))
                        .key("address")
                        .labelled_by("label-address")
                        .single_line()
                        .w_full()
                        .on_edit(|state: &mut State| &mut state.address),
                )
                .child(button(tr!("login-connect"), "connect", State::connect));
            // An unreachable saved server keeps its token. A launch asks again on its own until
            // the server answers; a picked account or a failed retry offers a button instead.
            if state.auto_retry.is_some() {
                page = page.child(text(tr!("login-reconnect")).key("reconnect-status"));
            } else if state.retry.is_some() {
                page = page.child(button(tr!("widget-retry"), "retry", State::retry_restore));
            }
        }
        Screen::SignIn => {
            let mut form = col().gap(12.0).w_full();
            if let (Some(server), Some(client)) = (&state.server, &state.client) {
                let version = server
                    .server_version()
                    .map(|version| version.to_string())
                    .unwrap_or_default();
                let host = server_probe::server_host(client.base_url());
                form = form.child(text(tr!("login-server-line", version = version, host = host)).key("server-line"));
            }
            page = page
                .child(form)
                .child(text(tr!("login-username")).key("label-username"))
                .child(
                    text_input(&state.username, TextStyle::new(14.0, 400.0))
                        .key("username")
                        .labelled_by("label-username")
                        .single_line()
                        .w_full()
                        .on_edit(|state: &mut State| &mut state.username),
                )
                .child(text(tr!("login-password")).key("label-password"))
                .child(
                    secret_input(&state.password, TextStyle::new(14.0, 400.0))
                        .key("password")
                        .labelled_by("label-password")
                        .w_full()
                        .on_secret_edit(|state: &mut State| &mut state.password),
                )
                .child(button(tr!("login-sign-in"), "sign-in", State::sign_in));
        }
        // The browser drew it.
        Screen::SignedIn => {}
        Screen::Accounts => {
            page = page
                .child(text(tr!("login-welcome-back")).key("accounts-title"))
                .child(text(tr!("login-welcome-back-subtitle")).key("accounts-subtitle"));
            // Each saved account as the egui app lists it — *user on server*, the address when
            // the server has no name — pressed to restore that account with its stored token.
            for (index, account) in state.config.accounts.iter().enumerate() {
                let name = account.username.clone();
                let server = account.server_name.clone().unwrap_or_else(|| account.url.clone());
                let label = tr!("shell-account-on", name = name, server = server);
                let saved = account.clone();
                page = page.child(
                    el().key(format!("account-{index}"))
                        .padding(8.0)
                        .on_press(move |state: &mut State| state.restore_account(saved.clone(), false))
                        .child(text(label).key(format!("account-label-{index}"))),
                );
            }
            page = page.child(button(
                tr!("login-use-another-server"),
                "use-another-server",
                State::use_another_server,
            ));
        }
    }
    if let Some(error) = &state.error {
        page = page.child(text(describe_core_error(error)).key("error"));
    }
    page
}

/// The Rune app specification for the sign-in slice.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        min_size: Some(window::MIN_SIZE),
        ..AppSpec::new("Tabbyfin", window::DEFAULT_SIZE, production, view)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use rune::{Env, Key};
    use tabbyfin_core::config::Config;
    use tabbyfin_core::credentials::{Credentials, fallback_path_in, write_private};
    use tabbyfin_i18n::tr;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::credentials::PlatformStore;

    const AUTH: &str = include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json");
    const PUBLIC_INFO: &str = include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json");
    const TOKEN: &str = "00000000000000000000000000000000";
    const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";
    const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";

    fn account() -> String {
        format!("{SERVER_ID}/{USER_ID}")
    }

    /// Serializes tests that point the process-wide config-directory override at a temp dir,
    /// mirroring `tabbyfin-core`'s own config tests. Every screen test holds this guard: the
    /// override is process-wide, and a test that never reads the config must not race one that
    /// does. The mutex is the crate-wide one (`crate::test_env`), shared with the credential
    /// tests' env guard, so two modules never guard the same variable with different mutexes.
    /// Tests that persist call `Config::flush_stores()` before the guard drops, so no
    /// background config write outlives its temp directory.
    struct ConfigDir {
        _serial: MutexGuard<'static, ()>,
        dir: PathBuf,
    }

    impl ConfigDir {
        fn new(name: &str) -> Self {
            let serial = crate::test_env::MUTEX.lock().unwrap_or_else(|err| err.into_inner());
            let dir = std::env::temp_dir().join(format!("tabbyfin-rune-shell-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temporary config directory");
            // SAFETY: every test that reads the config holds this guard for as long as the
            // variable is set, and no background thread reads it in between: the credential
            // adapter takes its directory explicitly, and config paths are captured at call
            // time on the thread holding the guard.
            unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
            Self { _serial: serial, dir }
        }
    }

    impl Drop for ConfigDir {
        fn drop(&mut self) {
            // SAFETY: see `new`; the guard is still held here.
            unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Every call the store would make of the OS, with its service, account and token.
    #[derive(Default)]
    struct RecordingStore {
        calls: Mutex<Vec<(String, String, String, String)>>,
    }

    impl RecordingStore {
        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.calls.lock().expect("the recording is not poisoned").clone()
        }
    }

    impl PlatformStore for RecordingStore {
        fn load(&self, service: &str, account: &str) -> Result<Option<String>, String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "load".into(),
                service.into(),
                account.into(),
                String::new(),
            ));
            Ok(None)
        }

        fn store(&self, service: &str, account: &str, token: &str) -> Result<(), String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "store".into(),
                service.into(),
                account.into(),
                token.into(),
            ));
            Ok(())
        }

        fn delete(&self, service: &str, account: &str) -> Result<(), String> {
            self.calls.lock().expect("the recording is not poisoned").push((
                "delete".into(),
                service.into(),
                account.into(),
                String::new(),
            ));
            Ok(())
        }
    }

    /// No OS store answered, as on WSL without a Secret Service daemon: the file fallback covers it.
    struct NoStore;

    impl PlatformStore for NoStore {
        fn load(&self, _: &str, _: &str) -> Result<Option<String>, String> {
            Err("no credential store".into())
        }
        fn store(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Err("no credential store".into())
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), String> {
            Err("no credential store".into())
        }
    }

    fn state(dir: &ConfigDir, store: Arc<dyn PlatformStore>) -> State {
        let config = Config {
            device_id: "test-device".into(),
            ..Config::default()
        };
        let adapter = KeyringFileStore::with_platform(store, dir.dir.clone());
        State::new(config, Credentials::new(Arc::new(adapter)))
    }

    fn runtime(state: State) -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(state)
            .headless_runtime((480.0, 320.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn click(rt: &mut rune::Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("the {key} element"));
        rt.pointer_move(x, y);
        rt.step_headless(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.step_headless(1.0 / 60.0);
    }

    fn type_text(rt: &mut rune::Runtime<State>, text: &str) {
        for ch in text.chars() {
            rt.key(KeyEvent::from(Key::Text(ch.to_string())));
            rt.step_headless(0.0);
        }
    }

    fn step_until(rt: &mut rune::Runtime<State>, done: impl Fn(&rune::Runtime<State>) -> bool) {
        let started = Instant::now();
        loop {
            rt.step_headless(0.01);
            if done(rt) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "timed out waiting for the screen"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What the element shows, for the rendered-text assertions.
    fn element_text(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.text)
    }

    /// What a screen reader calls the element.
    fn element_label(rt: &rune::Runtime<State>, key: &str) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .and_then(|element| element.label)
    }

    fn connect(rt: &mut rune::Runtime<State>, uri: &str) {
        click(rt, "address");
        type_text(rt, uri);
        click(rt, "connect");
        step_until(rt, |rt| rt.state.screen == Screen::SignIn);
    }

    async fn mount_probe(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .expect(1)
            .mount(server)
            .await;
    }

    /// The launch state over the loaded config and the file-fallback store, as production
    /// builds it: `setup` runs the real launch path (the current account's restore) on the
    /// first frame.
    fn launch_state(dir: &ConfigDir, config: Config) -> State {
        let adapter = KeyringFileStore::with_platform(Arc::new(NoStore), dir.dir.clone());
        State::new(config, Credentials::new(Arc::new(adapter)))
    }

    /// The on-disk state saved accounts leave when none of them is current: a fixture
    /// `accounts.toml` in the shared format — the file `Config::load` reads — and each
    /// account's token in the fallback file, as the app's fallback writes.
    fn saved_accounts_fixture(dir: &ConfigDir, accounts: &[SavedServer], tokens: &[Option<&str>]) {
        assert_eq!(accounts.len(), tokens.len(), "one token slot per account");
        let mut text = "device_id = \"test-device\"\n".to_string();
        for account in accounts {
            text.push_str(&format!(
                "\n[[accounts]]\nurl = {:?}\nserver_id = {:?}\nuser_id = {:?}\nusername = {:?}\n",
                account.url, account.server_id, account.user_id, account.username
            ));
            if let Some(server_name) = &account.server_name {
                text.push_str(&format!("server_name = {:?}\n", server_name));
            }
        }
        std::fs::write(dir.dir.join("accounts.toml"), text).expect("the accounts fixture");
        for (account, token) in accounts.iter().zip(tokens.iter().copied()) {
            if let Some(token) = token {
                write_private(&fallback_path_in(&dir.dir, &account.credential_account()), token)
                    .expect("the token file");
            }
        }
    }

    /// A saved account backed by the wiremock server's fixtures, for the picker's restore tests.
    fn picker_account(url: String) -> SavedServer {
        SavedServer {
            url,
            server_id: SERVER_ID.into(),
            user_id: USER_ID.into(),
            username: "dev".into(),
            server_name: Some("tabbyfin dev".into()),
        }
    }

    /// No access token ever appears in the element tree, in keys or in text.
    fn assert_no_token(rt: &rune::Runtime<State>, tokens: &[&str]) {
        for element in rt.elements() {
            let shown = format!("{:?} {:?}", element.key, element.text);
            for token in tokens {
                assert!(!shown.contains(token), "a token stays out of the elements: {shown}");
            }
        }
    }

    #[tokio::test]
    async fn connect_probes_the_typed_address_and_opens_the_sign_in_form() {
        let dir = ConfigDir::new("probe");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

        click(&mut rt, "address");
        type_text(&mut rt, &server.uri());
        assert_eq!(
            rt.state.address.text,
            server.uri(),
            "the real field holds the typed address"
        );
        click(&mut rt, "connect");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignIn);

        // The probe request shape: one public-info GET carrying this shell's client identity.
        let requests = server.received_requests().await.expect("the request was recorded");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        let authorization = requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the identity header");
        assert!(authorization.contains(r#"Client="Tabbyfin""#), "{authorization}");
        assert!(authorization.contains(r#"DeviceId="test-device""#), "{authorization}");
        let version = format!(r#"Version="{}""#, env!("CARGO_PKG_VERSION"));
        assert!(authorization.contains(&version), "{authorization}");
        assert!(
            !authorization.contains("Token="),
            "a probe carries no token: {authorization}"
        );

        // The sign-in form shows the probed server through the shared catalogs.
        let client = rt.state.client.as_ref().expect("the probed client");
        let server_info = rt.state.server.as_ref().expect("the probed server");
        let version = server_info.server_version().expect("a version").to_string();
        let host = server_probe::server_host(client.base_url());
        let expected = tr!("login-server-line", version = version, host = host);
        assert_eq!(element_text(&rt, "server-line").as_deref(), Some(expected.as_str()));
        assert_eq!(
            element_text(&rt, "label-username").as_deref(),
            Some(tr!("login-username").as_str())
        );
        assert_eq!(
            element_text(&rt, "label-password").as_deref(),
            Some(tr!("login-password").as_str())
        );
        assert!(rt.find("sign-in").is_some(), "the sign-in button");
        assert!(rt.find("address").is_none(), "the address form is gone");
        server.verify().await;
    }

    #[tokio::test]
    async fn wrong_password_renders_the_shared_wrong_credentials_message() {
        let dir = ConfigDir::new("wrong-password");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(401).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;
        let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

        connect(&mut rt, &server.uri());
        click(&mut rt, "username");
        type_text(&mut rt, "dev");
        click(&mut rt, "password");
        type_text(&mut rt, "wrong-password");
        let password = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("password"))
            .expect("the password field");
        assert!(password.focused, "clicking the real field focuses it");
        assert_eq!(password.text, None, "a secure field reports no text");
        click(&mut rt, "sign-in");
        step_until(&mut rt, |rt| rt.state.error.is_some());

        // The typed credentials reached the request, and the failure is core's structured error.
        let requests = server.received_requests().await.expect("the requests were recorded");
        let sign_in = requests
            .iter()
            .find(|request| request.url.path() == "/Users/AuthenticateByName")
            .expect("the sign-in request");
        let body: serde_json::Value = serde_json::from_slice(&sign_in.body).expect("the request is JSON");
        assert_eq!(body["Username"], "dev");
        assert_eq!(body["Pw"], "wrong-password");

        let error = rt.state.error.as_ref().expect("the failure");
        assert_eq!(error.code, "wrong-credentials");
        assert_eq!(error.message_id, "login-wrong-credentials");
        assert_eq!(rt.state.screen, Screen::SignIn, "the form stays for another try");
        let expected = tr!("login-wrong-credentials");
        assert_eq!(element_text(&rt, "error").as_deref(), Some(expected.as_str()));
        assert_eq!(
            element_text(&rt, "error").as_deref(),
            Some("Wrong username or password.")
        );

        // Neither the password nor the server's response body enters the element tree.
        for element in rt.elements() {
            let shown = format!("{:?} {:?}", element.key, element.text);
            assert!(!shown.contains("wrong-password"), "the password stays out: {shown}");
            assert!(
                !shown.contains("secret response body"),
                "the response body stays out: {shown}"
            );
        }
        server.verify().await;
    }

    #[tokio::test]
    async fn successful_sign_in_stores_the_token_under_the_shared_service_and_account_key() {
        let dir = ConfigDir::new("sign-in-success");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        let recording = Arc::new(RecordingStore::default());
        let mut rt = runtime(state(&dir, recording.clone()));

        connect(&mut rt, &server.uri());
        click(&mut rt, "username");
        type_text(&mut rt, "dev");
        click(&mut rt, "password");
        type_text(&mut rt, "secret-password");
        click(&mut rt, "sign-in");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);

        // Wait for the queued credential store and the sign-ins file write, both off-thread.
        Config::flush_stores();

        assert_eq!(
            recording.calls(),
            [(
                "store".to_string(),
                "tabbyfin".to_string(),
                account(),
                TOKEN.to_string()
            )],
            "the token lands under the exact service and account key the egui app files under"
        );

        // The account reached accounts.toml in the shared format, without the token.
        let accounts_toml = std::fs::read_to_string(dir.dir.join("accounts.toml")).expect("the sign-ins file");
        assert!(accounts_toml.contains(SERVER_ID), "{accounts_toml}");
        assert!(accounts_toml.contains(USER_ID), "{accounts_toml}");
        assert!(accounts_toml.contains("dev"), "{accounts_toml}");
        assert!(!accounts_toml.contains(TOKEN), "no token in the sign-ins file");

        // The confirmation renders the shared account message, and the session is the fixture's.
        let name = "dev".to_string();
        let server_name = "tabbyfin dev".to_string();
        let expected = tr!("shell-account-on", name = name, server = server_name);
        assert_eq!(element_label(&rt, "account").as_deref(), Some(expected.as_str()));
        assert_eq!(element_label(&rt, "account").as_deref(), Some("dev on tabbyfin dev"));
        let session = rt.state.session().expect("the session");
        assert_eq!(session.client.token(), Some(TOKEN));
        assert_eq!(session.user.name, "dev");
        assert!(rt.state.password.is_empty(), "the plaintext is not kept after submit");
        server.verify().await;
    }

    #[tokio::test]
    async fn a_sign_in_without_an_os_store_writes_the_fallback_file_the_app_reads() {
        let dir = ConfigDir::new("sign-in-fallback");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(200).set_body_string(AUTH))
            .expect(1)
            .mount(&server)
            .await;
        let mut rt = runtime(state(&dir, Arc::new(NoStore)));

        connect(&mut rt, &server.uri());
        click(&mut rt, "username");
        type_text(&mut rt, "dev");
        click(&mut rt, "password");
        type_text(&mut rt, "secret-password");
        click(&mut rt, "sign-in");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
        Config::flush_stores();

        // The real file-fallback case: the token file lands where the egui app's fallback
        // writes and reads, under the account key's mapped file name.
        let path = fallback_path_in(&dir.dir, &account());
        assert_eq!(path, dir.dir.join("tokens").join(format!("{SERVER_ID}_{USER_ID}")));
        assert_eq!(
            std::fs::read(&path).expect("the token file").as_slice(),
            TOKEN.as_bytes()
        );

        // ... and reads back through the same adapter, as the other shell's launch would.
        let adapter = KeyringFileStore::with_platform(Arc::new(NoStore), dir.dir.clone());
        let credentials = Credentials::new(Arc::new(adapter));
        assert_eq!(credentials.load(&account()).as_deref(), Some(TOKEN));
        server.verify().await;
    }

    /// The on-disk state an egui sign-in leaves: the account in accounts.toml, written through
    /// core's own persistence, and the token in the fallback file, as the app's fallback writes.
    fn saved_sign_in(dir: &ConfigDir, url: String, token: Option<&str>) -> SavedServer {
        let saved = SavedServer {
            url,
            server_id: SERVER_ID.into(),
            user_id: USER_ID.into(),
            username: "dev".into(),
            server_name: Some("tabbyfin dev".into()),
        };
        Config::update_and_store_sign_ins(|config| config.use_account(saved.clone()));
        if let Some(token) = token {
            write_private(&fallback_path_in(&dir.dir, &saved.credential_account()), token).expect("the token file");
        }
        Config::flush_stores();
        saved
    }

    /// The on-disk config state: the settings and sign-ins files' text, when each exists.
    fn config_files(dir: &Path) -> (Option<String>, Option<String>) {
        (
            std::fs::read_to_string(dir.join("config.toml")).ok(),
            std::fs::read_to_string(dir.join("accounts.toml")).ok(),
        )
    }

    /// Writes a snapshotted config state into a fresh directory, so a comparison run starts
    /// from the identical bytes (device id and all) as the run being checked.
    fn write_config_files(dir: &Path, files: &(Option<String>, Option<String>)) {
        for (name, text) in [("config.toml", &files.0), ("accounts.toml", &files.1)] {
            if let Some(text) = text {
                std::fs::write(dir.join(name), text).expect("the snapshotted config file");
            }
        }
    }

    #[tokio::test]
    async fn launch_restores_a_saved_session_from_the_shared_on_disk_state() {
        let dir = ConfigDir::new("launch-restore");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let saved = saved_sign_in(&dir, server.uri(), Some("saved-token"));

        // The launch path reads what the other shell saved, and `setup` restores it.
        let config = Config::load();
        assert_eq!(
            config.server.as_ref().map(SavedServer::credential_account),
            Some(saved.credential_account())
        );
        assert!(!config.device_id.is_empty(), "Config::load seeds a device id");

        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);

        // The restore asked the server who the saved token belongs to, with that token.
        let requests = server.received_requests().await.expect("the requests were recorded");
        // What follows is Home loading.
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("the token header");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }

        let name = "dev".to_string();
        let server_name = "tabbyfin dev".to_string();
        let expected = tr!("shell-account-on", name = name, server = server_name);
        assert_eq!(element_label(&rt, "account").as_deref(), Some(expected.as_str()));
        assert_eq!(rt.state.session().expect("the restored session").user.name, "dev");
        server.verify().await;
    }

    #[tokio::test]
    async fn an_expired_saved_token_is_classified_and_removed() {
        let dir = ConfigDir::new("launch-expired");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;
        let saved = saved_sign_in(&dir, server.uri(), Some("expired-token"));
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        let config = Config::load();
        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.error.is_some());

        assert_eq!(rt.state.screen, Screen::Address);
        let error = rt.state.error.as_ref().expect("the classified failure");
        assert_eq!(error.message_id, "shell-error-expired");
        let expected = tr!("shell-error-expired");
        assert_eq!(element_text(&rt, "error").as_deref(), Some(expected.as_str()));

        // Core's token policy: the rejected token is removed; the account record stays.
        rt.state.credentials.flush();
        assert!(!token_path.exists(), "the expired token is deleted");
        let reloaded = Config::load();
        assert_eq!(
            reloaded.server.as_ref().map(SavedServer::credential_account),
            Some(saved.credential_account()),
            "the account record stays for the other shell"
        );

        // The form comes back pre-filled, as the egui app's launch does.
        assert_eq!(rt.state.address.text, saved.url);
        assert_eq!(rt.state.username.text, "dev");
        server.verify().await;
    }

    #[tokio::test]
    async fn a_saved_account_without_a_token_returns_to_the_address_screen() {
        let dir = ConfigDir::new("launch-missing-token");
        let saved = saved_sign_in(&dir, "http://127.0.0.1:1".into(), None);

        let config = Config::load();
        let mut rt = runtime(launch_state(&dir, config));
        // The prefill is the observable mark that the restore attempt finished.
        step_until(&mut rt, |rt| !rt.state.address.text.is_empty());

        assert_eq!(rt.state.screen, Screen::Address);
        assert_eq!(rt.state.error, None, "a missing token has no request error to render");
        assert_eq!(rt.state.address.text, saved.url);
        assert_eq!(rt.state.username.text, "dev");
    }

    #[tokio::test]
    async fn an_unreachable_saved_server_keeps_its_token() {
        let dir = ConfigDir::new("launch-unreachable");
        // A closed local port refuses the connection, as core's own restore test does.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local address");
        let url = format!("http://{}", listener.local_addr().expect("the local address"));
        drop(listener);
        let saved = saved_sign_in(&dir, url, Some("saved-token"));
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        let config = Config::load();
        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.error.is_some());

        assert_eq!(rt.state.screen, Screen::Address);
        let error = rt.state.error.as_ref().expect("the classified failure");
        assert_eq!(error.message_id, "shell-error-connect");
        let expected = tr!("shell-error-connect");
        assert_eq!(element_text(&rt, "error").as_deref(), Some(expected.as_str()));
        rt.state.credentials.flush();
        assert!(
            token_path.exists(),
            "an unreachable server keeps its token for the reconnect"
        );
    }

    #[tokio::test]
    async fn launch_lists_the_saved_accounts_when_none_is_current() {
        let dir = ConfigDir::new("picker-list");
        let first = SavedServer {
            url: "http://127.0.0.1:1".into(),
            server_id: "server-one".into(),
            user_id: "user-one".into(),
            username: "dev".into(),
            server_name: Some("tabbyfin dev".into()),
        };
        let second = SavedServer {
            url: "http://127.0.0.1:2".into(),
            server_id: "server-two".into(),
            user_id: "user-two".into(),
            username: "viewer".into(),
            server_name: None,
        };
        saved_accounts_fixture(&dir, &[first.clone(), second.clone()], &[None, None]);

        // The launch reads the fixture file, as the egui app's launch would.
        let config = Config::load();
        assert_eq!(config.server, None, "the fixture leaves no current account");
        assert_eq!(config.accounts, vec![first.clone(), second.clone()]);

        let rt = runtime(launch_state(&dir, config));
        assert_eq!(rt.state.screen, Screen::Accounts, "the picker opens at launch");

        // The heading and each account render through the shared catalogs, labeled as the egui
        // app labels them: *user on server*, the address when the server has no name.
        assert_eq!(
            element_text(&rt, "accounts-title").as_deref(),
            Some(tr!("login-welcome-back").as_str())
        );
        assert_eq!(
            element_text(&rt, "accounts-subtitle").as_deref(),
            Some(tr!("login-welcome-back-subtitle").as_str())
        );
        let name = "dev".to_string();
        let server = "tabbyfin dev".to_string();
        assert_eq!(
            element_text(&rt, "account-label-0").as_deref(),
            Some(tr!("shell-account-on", name = name, server = server).as_str())
        );
        assert_eq!(
            element_text(&rt, "account-label-0").as_deref(),
            Some("dev on tabbyfin dev")
        );
        let name = "viewer".to_string();
        let server = second.url.clone();
        assert_eq!(
            element_text(&rt, "account-label-1").as_deref(),
            Some(tr!("shell-account-on", name = name, server = server).as_str())
        );
        assert_eq!(
            element_text(&rt, "account-label-1").as_deref(),
            Some("viewer on http://127.0.0.1:2")
        );

        // A restore action per account, and the way back to the address screen.
        assert!(rt.find("account-0").is_some(), "the first account's restore action");
        assert!(rt.find("account-1").is_some(), "the second account's restore action");
        assert!(rt.find("use-another-server").is_some());
        assert!(rt.find("address").is_none(), "the address form is not on the picker");
    }

    #[tokio::test]
    async fn picking_an_account_restores_it_with_its_saved_token() {
        let dir = ConfigDir::new("picker-restore");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let saved = picker_account(server.uri());
        saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);

        let mut rt = runtime(launch_state(&dir, Config::load()));
        assert_eq!(rt.state.screen, Screen::Accounts);
        click(&mut rt, "account-0");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);

        // The restore asked the server who the saved token belongs to, with that token.
        let requests = server.received_requests().await.expect("the requests were recorded");
        // What follows is Home loading.
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("the token header");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }

        // The existing signed-in confirmation, through the shared catalogs.
        let name = "dev".to_string();
        let server_name = "tabbyfin dev".to_string();
        assert_eq!(
            element_label(&rt, "account").as_deref(),
            Some(tr!("shell-account-on", name = name, server = server_name).as_str())
        );
        assert_eq!(rt.state.session().expect("the restored session").user.name, "dev");
        assert_no_token(&rt, &["saved-token"]);
        server.verify().await;
    }

    #[tokio::test]
    async fn an_expired_picked_token_is_deleted_and_sign_in_is_prefilled() {
        let dir = ConfigDir::new("picker-expired");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;
        let saved = picker_account(server.uri());
        saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("expired-token")]);
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        let mut rt = runtime(launch_state(&dir, Config::load()));
        click(&mut rt, "account-0");
        step_until(&mut rt, |rt| rt.state.error.is_some());

        assert_eq!(rt.state.screen, Screen::Address);
        let error = rt.state.error.as_ref().expect("the classified failure");
        assert_eq!(error.message_id, "shell-error-expired");
        assert_eq!(
            element_text(&rt, "error").as_deref(),
            Some(tr!("shell-error-expired").as_str())
        );

        // Core's token policy, as the egui app applies it: the rejected token is removed and
        // the account record stays for the other shell.
        rt.state.credentials.flush();
        assert!(!token_path.exists(), "the expired token is deleted");
        assert_eq!(Config::load().accounts, vec![saved.clone()], "the account record stays");

        // Sign-in is offered again with the server prefilled; an expired token is not retried.
        assert_eq!(rt.state.address.text, saved.url);
        assert_eq!(rt.state.username.text, "dev");
        assert!(rt.find("retry").is_none(), "an expired token is not retried");
        assert_no_token(&rt, &["expired-token"]);
        server.verify().await;
    }

    #[tokio::test]
    async fn an_unreachable_picked_server_keeps_its_token_and_offers_a_retry() {
        let dir = ConfigDir::new("picker-unreachable");
        let server = MockServer::start().await;
        // The server answers 503 (still starting) on the first restore and 200 after: core
        // classifies ServerStarting as unreachable, so the token is kept and a retry offered.
        let public_info_calls = Arc::new(AtomicUsize::new(0));
        let calls = public_info_calls.clone();
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(move |_: &wiremock::Request| {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    ResponseTemplate::new(503)
                } else {
                    ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
                }
            })
            .expect(2)
            .mount(&server)
            .await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let saved = picker_account(server.uri());
        saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        let mut rt = runtime(launch_state(&dir, Config::load()));
        click(&mut rt, "account-0");
        step_until(&mut rt, |rt| rt.state.error.is_some());

        // Unreachable: the token is kept and a retry is offered, as the egui app's reconnect.
        assert_eq!(rt.state.screen, Screen::Address);
        assert_eq!(
            rt.state.error.as_ref().expect("the classified failure").message_id,
            "shell-error-starting"
        );
        rt.state.credentials.flush();
        assert!(token_path.exists(), "an unreachable server keeps its token");
        assert!(rt.find("retry").is_some(), "the retry action");
        assert_no_token(&rt, &["saved-token"]);

        // The retry runs the same restore again, and the server has answered by now.
        click(&mut rt, "retry");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
        assert_eq!(
            public_info_calls.load(Ordering::SeqCst),
            2,
            "the retry re-ran the restore"
        );
        assert_eq!(rt.state.session().expect("the restored session").user.name, "dev");
        assert!(rt.state.error.is_none(), "the retry cleared the failure");
        assert_no_token(&rt, &["saved-token"]);
        server.verify().await;
    }

    #[tokio::test]
    async fn a_picked_account_without_a_token_offers_sign_in_prefilled() {
        let dir = ConfigDir::new("picker-missing-token");
        let saved = picker_account("http://127.0.0.1:1".into());
        saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[None]);

        let mut rt = runtime(launch_state(&dir, Config::load()));
        assert_eq!(rt.state.screen, Screen::Accounts);
        click(&mut rt, "account-0");
        // The prefill is the observable mark that the restore attempt finished.
        step_until(&mut rt, |rt| !rt.state.address.text.is_empty());

        // A missing token has no request error to render; sign-in is offered prefilled, as the
        // egui app's launch does, and there is no token to retry with.
        assert_eq!(rt.state.screen, Screen::Address);
        assert_eq!(rt.state.error, None);
        assert_eq!(rt.state.address.text, saved.url);
        assert_eq!(rt.state.username.text, "dev");
        assert!(rt.find("retry").is_none(), "there is no token to retry with");
        assert_eq!(Config::load().accounts, vec![saved.clone()], "the account record stays");
    }

    #[tokio::test]
    async fn use_another_server_leaves_the_picker_for_the_address_screen() {
        let dir = ConfigDir::new("picker-another-server");
        let saved = picker_account("http://127.0.0.1:1".into());
        saved_accounts_fixture(&dir, &[saved], &[None]);

        let mut rt = runtime(launch_state(&dir, Config::load()));
        assert_eq!(rt.state.screen, Screen::Accounts);
        click(&mut rt, "use-another-server");
        step_until(&mut rt, |rt| rt.find("address").is_some());

        assert_eq!(rt.state.screen, Screen::Address);
        assert!(rt.find("connect").is_some(), "the existing address screen");
        assert!(rt.find("account-0").is_none(), "the picker is gone");
        assert_eq!(
            element_text(&rt, "label-address").as_deref(),
            Some(tr!("login-server-address").as_str())
        );
    }

    #[tokio::test]
    async fn a_successful_launch_restore_marks_the_account_current_exactly_as_the_egui_app_does() {
        let dir = ConfigDir::new("launch-restore-current");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let saved = saved_sign_in(&dir, server.uri(), Some("saved-token"));
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        // The launch load, and the on-disk state it leaves, snapshotted so the egui comparison
        // below starts from the identical bytes (the seeded device id and all).
        let config = Config::load();
        assert_eq!(
            config.server.as_ref().map(SavedServer::credential_account),
            Some(saved.credential_account())
        );
        let before = config_files(&dir.dir);

        let mut rt = runtime(launch_state(&dir, config));
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
        Config::flush_stores();

        // The restored account is current, as core's own load reads it back.
        let session = rt.state.session().expect("the restored session");
        let restored = session.saved_server();
        assert_eq!(restored.credential_account(), saved.credential_account());
        let loaded = Config::load();
        assert_eq!(
            loaded.server.as_ref().map(SavedServer::credential_account),
            Some(restored.credential_account()),
            "the restored account is current"
        );
        assert_eq!(
            loaded.accounts.first().map(SavedServer::credential_account),
            Some(restored.credential_account()),
            "and first in the list"
        );

        // The account record in accounts.toml is preserved, token-free, and the token is
        // unchanged: the restore only read it.
        let accounts_toml = std::fs::read_to_string(dir.dir.join("accounts.toml")).expect("the sign-ins file");
        assert!(accounts_toml.contains(SERVER_ID), "{accounts_toml}");
        assert!(accounts_toml.contains(USER_ID), "{accounts_toml}");
        assert!(!accounts_toml.contains("saved-token"), "no token in the sign-ins file");
        assert_eq!(
            std::fs::read(&token_path).expect("the token file").as_slice(),
            b"saved-token",
            "the token is unchanged"
        );

        let actual = config_files(&dir.dir);
        drop(dir);

        // The same pre-restore bytes, persisted through the exact core call the egui app makes
        // on restore success (`remember` → `persist_account`): core's own serialization, not a
        // hand-written string. The shell's on-disk result must be byte-identical.
        let expected_dir = ConfigDir::new("launch-restore-current-expected");
        write_config_files(&expected_dir.dir, &before);
        persist_account(session);
        Config::flush_stores();
        assert_eq!(
            actual,
            config_files(&expected_dir.dir),
            "config.toml and accounts.toml byte-identical to the egui app's persist_account"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn a_successful_picked_restore_marks_the_account_current_exactly_as_the_egui_app_does() {
        let dir = ConfigDir::new("picker-restore-current");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let auth: serde_json::Value = serde_json::from_str(AUTH).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;
        let saved = picker_account(server.uri());
        saved_accounts_fixture(&dir, std::slice::from_ref(&saved), &[Some("saved-token")]);
        let token_path = fallback_path_in(&dir.dir, &saved.credential_account());

        // The launch load leaves no current account — the picker's case — and the on-disk state
        // it leaves is snapshotted for the egui comparison below.
        let config = Config::load();
        assert_eq!(config.server, None, "the picker fixture has no current account");
        let before = config_files(&dir.dir);

        let mut rt = runtime(launch_state(&dir, config));
        assert_eq!(rt.state.screen, Screen::Accounts);
        click(&mut rt, "account-0");
        step_until(&mut rt, |rt| rt.state.screen == Screen::SignedIn);
        Config::flush_stores();

        // The restore made the picked account current, where launch found none.
        let session = rt.state.session().expect("the restored session");
        let restored = session.saved_server();
        assert_eq!(restored.credential_account(), saved.credential_account());
        let loaded = Config::load();
        assert_eq!(
            loaded.server.as_ref().map(SavedServer::credential_account),
            Some(restored.credential_account()),
            "the restored account is current"
        );
        assert_eq!(
            loaded.accounts.first().map(SavedServer::credential_account),
            Some(restored.credential_account()),
            "and first in the list"
        );

        // The account record in accounts.toml is preserved, token-free, and the token is
        // unchanged: the restore only read it.
        let accounts_toml = std::fs::read_to_string(dir.dir.join("accounts.toml")).expect("the sign-ins file");
        assert!(accounts_toml.contains(SERVER_ID), "{accounts_toml}");
        assert!(accounts_toml.contains(USER_ID), "{accounts_toml}");
        assert!(!accounts_toml.contains("saved-token"), "no token in the sign-ins file");
        assert_eq!(
            std::fs::read(&token_path).expect("the token file").as_slice(),
            b"saved-token",
            "the token is unchanged"
        );

        let actual = config_files(&dir.dir);
        drop(dir);

        // The same pre-restore bytes, persisted through the exact core call the egui app makes
        // on restore success (`remember` → `persist_account`): core's own serialization, not a
        // hand-written string. The shell's on-disk result must be byte-identical.
        let expected_dir = ConfigDir::new("picker-restore-current-expected");
        write_config_files(&expected_dir.dir, &before);
        persist_account(session);
        Config::flush_stores();
        assert_eq!(
            actual,
            config_files(&expected_dir.dir),
            "config.toml and accounts.toml byte-identical to the egui app's persist_account"
        );
        server.verify().await;
    }

    /// The element the harness projects for `key`, still on screen.
    fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .unwrap_or_else(|| panic!("the {key} element"))
    }

    /// Pins a text field's accessible name to its visible label: in the accessibility tree the
    /// harness projects, the field keyed `field_key` is labelled by exactly the element keyed
    /// `label_key`, that element's words are `expected`, and the name the field itself carries
    /// — what a screen reader says — is `expected` too. The debug build's nameless-field warning
    /// fires on exactly this condition, so the audit must report no `UnnamedControl` for the
    /// field either.
    fn assert_field_named_by(rt: &rune::Runtime<State>, field_key: &str, label_key: &str, expected: &str) {
        let tree = rt.accessibility_tree();
        let (_, field) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.author_id() == Some(field_key))
            .unwrap_or_else(|| panic!("the {field_key} field in the accessibility tree"));
        let labelled_by = field.labelled_by();
        assert_eq!(
            labelled_by.len(),
            1,
            "the {field_key} field is named by exactly one element"
        );
        let (_, label) = tree
            .nodes
            .iter()
            .find(|(id, _)| *id == labelled_by[0])
            .unwrap_or_else(|| panic!("the element the {field_key} field is labelled by"));
        assert_eq!(
            label.author_id(),
            Some(label_key),
            "the {field_key} field names itself by its visible label"
        );
        assert_eq!(
            label.value(),
            Some(expected),
            "the visible label's words, through the shared catalogs"
        );
        assert_eq!(
            field.label(),
            Some(expected),
            "the name a screen reader says for the {field_key} field"
        );
        assert!(
            !rt.a11y_audit().iter().any(|issue| {
                issue.key.as_deref() == Some(field_key) && issue.rule == rune::A11yAuditRule::UnnamedControl
            }),
            "no unnamed-control issue for the {field_key} field: {:?}",
            rt.a11y_audit()
        );
    }

    #[tokio::test]
    async fn the_address_field_is_named_by_its_visible_label() {
        let dir = ConfigDir::new("a11y-address");
        let rt = runtime(state(&dir, Arc::new(RecordingStore::default())));

        // The element tree the harness projects carries the computed name...
        assert_eq!(
            element(&rt, "address").accessible_name.as_deref(),
            Some(tr!("login-server-address").as_str()),
            "the address field's accessible name is its visible label"
        );
        // ...and the accessibility tree carries the labelled_by relation behind it.
        assert_field_named_by(&rt, "address", "label-address", tr!("login-server-address").as_str());
    }

    #[tokio::test]
    async fn the_sign_in_fields_are_named_by_their_visible_labels() {
        let dir = ConfigDir::new("a11y-sign-in");
        let server = MockServer::start().await;
        mount_probe(&server).await;
        let mut rt = runtime(state(&dir, Arc::new(RecordingStore::default())));
        connect(&mut rt, &server.uri());

        assert_eq!(
            element(&rt, "username").accessible_name.as_deref(),
            Some(tr!("login-username").as_str()),
            "the username field's accessible name is its visible label"
        );
        assert_field_named_by(&rt, "username", "label-username", tr!("login-username").as_str());

        // The password field is secure: the element projection redacts its name and text, so
        // the association is pinned through the accessibility tree, which still carries the
        // relation and the name a screen reader says.
        let password = element(&rt, "password");
        assert_eq!(
            password.accessible_name, None,
            "a secure field redacts its projected name"
        );
        assert_eq!(password.text, None, "a secure field redacts its projected text");
        assert_field_named_by(&rt, "password", "label-password", tr!("login-password").as_str());
        server.verify().await;
    }
}
