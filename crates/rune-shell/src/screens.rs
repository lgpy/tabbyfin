//! The sign-in screens, driven through Rune's components: the server address (and the servers
//! found on the network), the saved accounts to continue as and remove, the probed server's
//! username, password and Quick Connect form, and the plain-HTTP notice. The session's window
//! draws itself once signed in; this module's [`State`] owns the session, any parked session
//! behind the sign-in form, and the shell's account events.
//!
//! The flows call the shared core and engine directly: `server_probe::probe` for the address,
//! `session::sign_in_with_password` for the form, `quick_connect::sign_in` for Quick Connect
//! (with its polling), `persist_sign_in` on success, and the launch path
//! `restore_session`/`classify_restore_failure` for saved tokens. Signing out revokes the token
//! on the server and removes it and the saved account; switching or adding an account keeps the
//! signed-in session parked and ticking behind the form, as the egui app does.

mod authorise;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, DiscoveredServer, Error, MIN_SUPPORTED_VERSION};
use rune::edit::SecretInput;
use rune::{AppSpec, Cursor, Cx, El, KeyEvent, ScrollSpec, TextEdit, Tx, Waker, WindowPlacement, col, el, icon, row};
use tabbyfin_core::CoreError;
use tabbyfin_core::config::{Config, SavedServer};
use tabbyfin_core::credentials::Credentials;
use tabbyfin_core::quick_connect::{self, QuickConnectProgress};
use tabbyfin_core::runtime::{Receiver, Task};
use tabbyfin_core::server_probe::{self, ProbeProgress};
use tabbyfin_core::session::{
    AccountUse, RestoreFailure, Session, classify_restore_failure, persist_account, persist_sign_in,
    plan_account_forget, plan_account_use, remove_account, restore_session, revoke_session, sign_in_with_password,
};
use tabbyfin_engine::services::{AppEvent, Services};
use tabbyfin_engine::session::{client_info, describe_core_error};
use tabbyfin_engine::toast::{Toast, ToastAction};
use tabbyfin_engine::update::{self, Update};
use tabbyfin_i18n::tr;

use self::authorise::AuthoriseDevice;
use crate::browse::downloads::{Reconnect, Reconnected, offline_session};
use crate::browse::{Browser, PlayerPage};
use crate::credentials::KeyringFileStore;
use crate::theme::{self, Appearance, Look};
use crate::ui::mascot::Watch;
use crate::ui::{
    Button, Ready, Round, account_row, avatar, glow, icons, input, input_box, labelled, mascot, phrase, placeholder,
    secret, spinner, waiting,
};
use crate::window::{self, Window};

/// How long the network has to answer the search for servers.
const DISCOVERY_WAIT: Duration = Duration::from_millis(1500);
/// How long the sign-in form waits before trying a saved session again while its server is
/// unreachable.
const RECONNECT_WAIT: Duration = Duration::from_secs(5);
/// How long the Quick Connect code's copy button shows its check mark.
const COPIED_FOR: f64 = 1.5;

/// Which screen the shell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The server address field and Connect, with any saved accounts listed above it.
    Address,
    /// The probed server's username, password and Quick Connect form, or its Quick Connect code.
    SignIn,
    /// Signed in, browsing.
    SignedIn,
    /// Restoring a saved account with its stored token.
    Restoring,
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

/// What the sign-in form is waiting on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Connecting,
    SigningIn,
    QuickConnect,
}

/// What a running sign-in request reports before it finishes.
enum Progress {
    /// Core's probe progress, rendered in the current interface language.
    Probe(ProbeProgress),
    /// The code to show in another Jellyfin app.
    QuickConnectCode(String),
}

/// One completed core operation delivered to the shell's poll.
enum Outcome {
    Probe(Result<(Client, PublicSystemInfo), CoreError>),
    SignIn(Result<Box<Session>, CoreError>),
    Restore(Result<Box<Session>, RestoreError>),
}

/// Where the sign-in form starts: the saved server and user, and a failure to show.
struct Prefill {
    url: String,
    username: String,
    error: Option<CoreError>,
}

/// A saved account waiting for its unreachable server to answer, tried again on a timer.
struct Resume {
    saved: SavedServer,
    due: Instant,
}

/// The shell's state: the launch config, the platform credential store, the form models, the
/// signed-in session and any parked one, and the running core task.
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
    /// A server that answered only over plain HTTP, waiting for the user's say before anything
    /// secret is typed.
    unencrypted: Option<(Client, PublicSystemInfo)>,
    /// The address named no scheme, so plain HTTP wasn't the user's choice.
    asks_before_http: bool,
    /// The Quick Connect code another app shows, while the approval wait runs.
    quick_connect_code: Option<String>,
    /// The request in flight, so its button shows it loading while the rest of the form waits.
    busy: Option<Busy>,
    status: Option<String>,
    /// The failure to render, through the shared message ids.
    pub(crate) error: Option<CoreError>,
    wake: Option<Waker>,
    task: Option<Task<Outcome>>,
    /// What the in-flight operation reports while it runs; a replaced request drops its channel.
    progress: Option<Receiver<Progress>>,
    /// Servers the network answered with, and the search while it runs.
    discovered: Vec<DiscoveredServer>,
    discovery: Option<Task<Vec<DiscoveredServer>>>,
    /// The signed-in session and its pages.
    browser: Option<Browser>,
    pub(crate) window: Window,
    /// The signed-in session kept while another account is added, still ticking behind the form.
    parked: Option<Browser>,
    /// The field that takes the keyboard once the next screen is drawn.
    focus: Option<&'static str>,
    /// What floats over the page.
    pub(crate) layers: crate::ui::Layers,
    /// Pages opened outside a handler, which the next poll has to draw.
    fresh: bool,
    /// The saved account a restore is trying, for the expired-token policy and prefill.
    restoring: Option<SavedServer>,
    /// Whether the restore in flight may reconnect once the server answers.
    restoring_reconnect: bool,
    /// The saved account whose restore found the server unreachable: its token was kept, and
    /// the address screen offers a retry, as the egui app's reconnect does.
    retry: Option<SavedServer>,
    /// Offline: asking the server again until it answers.
    reconnect: Option<Reconnect>,
    /// Whether another try after that retry failure should reconnect by itself too.
    retry_resumes: bool,
    /// The unreachable saved account waiting for its next automatic restore attempt.
    resume: Option<Resume>,
    /// The frame's clock, and when the Quick Connect code's copied tick goes away.
    now: f64,
    code_copied_until: f64,
    /// Whether the signed-in server has Quick Connect on, asked once per sign-in.
    quick_connect: Option<bool>,
    quick_connect_check: Option<Task<bool>>,
    /// The newer release the launch check found, and the check while it runs.
    update: Option<Update>,
    update_check: Option<Task<Option<Update>>>,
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
            unencrypted: None,
            asks_before_http: false,
            quick_connect_code: None,
            busy: None,
            status: None,
            error: None,
            wake: None,
            task: None,
            progress: None,
            discovered: Vec::new(),
            discovery: None,
            browser: None,
            parked: None,
            focus: None,
            layers: crate::ui::Layers::default(),
            fresh: false,
            restoring: None,
            restoring_reconnect: false,
            retry: None,
            reconnect: None,
            retry_resumes: false,
            resume: None,
            now: 0.,
            code_copied_until: 0.,
            quick_connect: None,
            quick_connect_check: None,
            update: None,
            update_check: None,
        }
    }

    fn waker(&self) -> Waker {
        self.wake.clone().expect("Rune setup supplies a waker")
    }

    fn button_ready(&self, action: Busy) -> Ready {
        match self.busy {
            None => Ready::Usable,
            Some(busy) if busy == action => Ready::Loading,
            Some(_) => Ready::Disabled,
        }
    }

    /// Looks for servers on the network, for a second or two, replacing any earlier search.
    /// Tests don't broadcast.
    fn discover(&mut self) {
        if cfg!(test) {
            return;
        }
        let Some(wake) = self.wake.clone() else {
            return;
        };
        self.discovery = Some(Task::spawn(move || wake(), async move {
            jellyfin::discover_servers(DISCOVERY_WAIT).await
        }));
    }

    /// Connect: probe the address's candidates on the core runtime.
    fn connect(&mut self) {
        self.task = None;
        self.progress = None;
        self.error = None;
        // The user's attempt replaces a pending reconnect, as the egui app's does.
        self.retry = None;
        self.retry_resumes = false;
        self.resume = None;
        self.status = None;
        self.quick_connect_code = None;
        self.server = None;
        self.client = None;
        self.unencrypted = None;
        let input = self.address.text.trim().to_owned();
        if input.is_empty() {
            self.busy = None;
            self.error = Some(CoreError::new("address-required", "login-address-required"));
            return;
        }
        let candidates = server_probe::candidates(&input);
        self.asks_before_http = candidates.len() > 1;
        let info = client_info(&self.config.device_id);
        let wake = self.waker();
        let sender_wake = wake.clone();
        let (sender, receiver) = tabbyfin_core::runtime::channel(move || sender_wake());
        self.progress = Some(receiver);
        self.busy = Some(Busy::Connecting);
        self.task = Some(Task::spawn(move || wake(), async move {
            let result = server_probe::probe(candidates, info, move |event| {
                let _ = sender.send(Progress::Probe(event));
            })
            .await;
            Outcome::Probe(result)
        }));
    }

    /// Sign in: exchange the username and password for a session on the probed server. The
    /// password is exposed only here, at submit, and never kept in the element tree.
    fn sign_in(&mut self) {
        if self.busy.is_some() {
            return;
        }
        self.task = None;
        self.progress = None;
        self.error = None;
        self.retry = None;
        self.retry_resumes = false;
        self.resume = None;
        self.status = None;
        let username = self.username.text.trim().to_owned();
        if username.is_empty() {
            self.error = Some(CoreError::new("username-required", "login-username-required"));
            return;
        }
        let (Some(client), Some(server)) = (self.client.clone(), self.server.clone()) else {
            return;
        };
        let password = self.password.expose_secret(str::to_owned);
        let wake = self.waker();
        self.busy = Some(Busy::SigningIn);
        self.task = Some(Task::spawn(move || wake(), async move {
            Outcome::SignIn(
                sign_in_with_password(client, username, password, server)
                    .await
                    .map(Box::new),
            )
        }));
    }

    /// Starts a Quick Connect sign-in, showing the code core reports and waiting for its
    /// approval while the request polls the server.
    fn start_quick_connect(&mut self) {
        if self.busy.is_some() {
            return;
        }
        let (Some(client), Some(server)) = (self.client.clone(), self.server.clone()) else {
            return;
        };
        self.task = None;
        self.progress = None;
        self.error = None;
        self.status = None;
        self.resume = None;
        self.quick_connect_code = None;
        let wake = self.waker();
        let sender_wake = wake.clone();
        let (sender, receiver) = tabbyfin_core::runtime::channel(move || sender_wake());
        self.progress = Some(receiver);
        self.busy = Some(Busy::QuickConnect);
        self.task = Some(Task::spawn(move || wake(), async move {
            let result = quick_connect::sign_in(client, server, move |event| match event {
                QuickConnectProgress::Code(code) => {
                    let _ = sender.send(Progress::QuickConnectCode(code));
                }
            })
            .await;
            Outcome::SignIn(result.map(Box::new))
        }));
    }

    /// Stops the request in flight and clears what the form was waiting on.
    fn cancel_request(&mut self) {
        self.task = None;
        self.progress = None;
        self.busy = None;
        self.status = None;
        self.quick_connect_code = None;
    }

    /// Back to the address field, cancelling anything the credentials step was doing.
    fn change_server(&mut self) {
        self.cancel_request();
        self.retry = None;
        self.retry_resumes = false;
        self.resume = None;
        self.focus = Some("address");
        self.server = None;
        self.client = None;
        self.unencrypted = None;
        self.error = None;
        self.asks_before_http = false;
        self.screen = Screen::Address;
        self.discover();
    }

    /// The user's say for a server that only answered over plain HTTP: on to its credentials.
    fn connect_unencrypted(&mut self) {
        if let Some((client, server)) = self.unencrypted.take() {
            self.client = Some(client);
            self.server = Some(server);
            self.screen = Screen::SignIn;
            self.focus = Some(if self.username.text.trim().is_empty() {
                "username"
            } else {
                "password"
            });
        }
    }

    /// Restore a saved account with its stored token. The launch path and the account picker's
    /// restore action share this logic, so a sign-in either shell made is recognized. Credential
    /// loading blocks its caller, so it runs on a blocking thread, as the egui app's restore does.
    /// With `allow_reconnect`, an unreachable server leaves the token in place and the form
    /// tries again on a timer until it answers.
    fn restore_account(&mut self, saved: SavedServer, allow_reconnect: bool) {
        self.cancel_request();
        self.error = None;
        self.retry = None;
        self.resume = None;
        self.restoring = Some(saved.clone());
        self.restoring_reconnect = allow_reconnect;
        self.focus = None;
        self.screen = Screen::Restoring;
        let account = saved.credential_account();
        let credentials = self.credentials.clone();
        let info = client_info(&self.config.device_id);
        let wake = self.waker();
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
        self.cancel_request();
        self.error = None;
        self.retry = None;
        self.retry_resumes = false;
        self.resume = None;
        self.server = None;
        self.client = None;
        self.unencrypted = None;
        self.screen = Screen::Address;
        self.focus = Some("address");
        self.discover();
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

    pub(crate) fn open_item(&mut self, item: &jellyfin::models::BaseItemDto, tx: &mut Tx) {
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

    /// The saved accounts, in the order the sign-in screens list them.
    pub(crate) fn accounts(&self) -> &[SavedServer] {
        &self.config.accounts
    }

    /// Whether the signed-in server says Quick Connect is on.
    pub(crate) fn quick_connect_enabled(&self) -> bool {
        self.quick_connect == Some(true)
    }

    /// The newer release the launch check found: its title, message and download url.
    pub(crate) fn update_notice(&self) -> Option<(String, String, String)> {
        self.update.as_ref().map(|update| {
            (
                tr!("shell-update-title"),
                tr!(
                    "shell-update-message",
                    version = update.version.as_str(),
                    current = env!("CARGO_PKG_VERSION")
                ),
                update.url.clone(),
            )
        })
    }

    /// Opens the Quick Connect approval dialog for another device.
    pub(crate) fn open_authorise_device(&mut self) {
        self.open_dialog(AuthoriseDevice::new());
    }

    /// Opens a new account's sign-in while keeping the signed-in session parked and ticking.
    fn add_account(&mut self) {
        if self.screen != Screen::SignedIn {
            return;
        }
        let Some(browser) = self.browser.take() else {
            return;
        };
        tracing::info!("adding an account");
        self.parked = Some(browser);
        self.layers.clear();
        self.show_login(None);
    }

    /// Back to the session that was signed in before *Add account*.
    fn unpark(&mut self) {
        let Some(parked) = self.parked.take() else {
            return;
        };
        tracing::info!(user = %parked.services.session.user.name, "back to the signed-in account");
        self.cancel_request();
        self.layers.clear();
        self.resume = None;
        self.retry_resumes = false;
        self.restoring_reconnect = false;
        let mut config = Config::load();
        let key = parked.services.session.account_key();
        if let Some(account) = config
            .accounts
            .iter()
            .find(|account| account.credential_account() == key)
        {
            config.server = Some(account.clone());
        }
        self.config = config;
        self.browser = Some(parked);
        self.screen = Screen::SignedIn;
        self.focus = None;
        self.fresh = true;
    }

    /// A saved account was chosen on the sign-in form: return to the parked session when it is
    /// that account, otherwise end the current and parked sessions and restore the chosen one.
    fn on_account_use(&mut self, account: SavedServer) {
        let parked = self
            .parked
            .as_ref()
            .map(|browser| browser.services.session.account_key());
        match plan_account_use(parked.as_deref(), &account) {
            AccountUse::ResumeParked => self.unpark(),
            AccountUse::Switch => self.switch_account(account),
        }
    }

    /// Ends the current and parked sessions and signs in to `account` with its saved token.
    fn switch_account(&mut self, account: SavedServer) {
        tracing::info!(account = %account.label(), "switching account");
        self.end_sessions();
        self.cancel_request();
        self.layers.clear();
        self.restoring = None;
        self.restoring_reconnect = false;
        self.retry = None;
        self.retry_resumes = false;
        self.resume = None;
        self.error = None;
        self.update = None;
        self.update_check = None;
        self.quick_connect = None;
        self.quick_connect_check = None;
        self.address = TextEdit::new(account.url.clone());
        self.username = TextEdit::new(account.username.clone());
        self.password = SecretInput::empty().single_line();
        self.restore_account(account, false);
        self.fresh = true;
    }

    /// Ends what the current session and a parked one are doing on the server.
    fn end_sessions(&mut self) {
        if let Some(browser) = &mut self.browser {
            browser.services.end();
        }
        if let Some(parked) = &mut self.parked {
            parked.services.end();
        }
        self.browser = None;
        self.parked = None;
    }

    /// Removes a saved account from the config and credential store, revoking any token still
    /// stored on the server (best effort), as the egui app's `forget_account`.
    fn forget_account(&mut self, account: &SavedServer) {
        let key = account.credential_account();
        let url = account.url.clone();
        let device_id = self.config.device_id.clone();
        let credentials = self.credentials.clone();
        let restoring = self.restoring.as_ref().map(SavedServer::credential_account);
        let mut clear_restoring = false;
        remove_account(
            account,
            &credentials,
            |removed| {
                if restoring.as_deref() == Some(removed) {
                    clear_restoring = true;
                }
            },
            move |token| {
                let Some(token) = token else {
                    return;
                };
                tabbyfin_core::runtime::detach(async move {
                    if let Ok(client) = Client::new(&url, client_info(&device_id))
                        && let Err(err) = revoke_session(client.with_token(token)).await
                    {
                        tracing::debug!("couldn't revoke a forgotten account's token: {err}");
                    }
                });
            },
        );
        if clear_restoring {
            self.restoring = None;
        }
        let mut config = Config::load();
        config.accounts.retain(|account| account.credential_account() != key);
        if config
            .server
            .as_ref()
            .is_some_and(|server| server.credential_account() == key)
        {
            config.server = None;
        }
        self.config = config;
    }

    /// The sign-in screen's remove button: forget the account, stop offering the parked session
    /// when it was that account, and drop a pending restore that was for it.
    fn forget_saved_account(&mut self, account: SavedServer) {
        let current = self.config.server.as_ref().map(SavedServer::credential_account);
        let parked = self
            .parked
            .as_ref()
            .map(|browser| browser.services.session.account_key());
        let planned = plan_account_forget(current.as_deref(), parked.as_deref(), &account);
        self.forget_account(&account);
        if planned.was_current {
            self.retry = None;
            self.retry_resumes = false;
            self.resume = None;
            self.status = None;
        }
        if planned.was_parked
            && let Some(mut parked) = self.parked.take()
        {
            parked.services.end();
        }
        self.fresh = true;
    }

    /// Opens the sign-in form with a fresh model, optionally prefilled from a saved account.
    fn show_login(&mut self, prefill: Option<Prefill>) {
        self.cancel_request();
        self.retry = None;
        self.retry_resumes = false;
        self.resume = None;
        self.restoring = None;
        self.restoring_reconnect = false;
        self.server = None;
        self.client = None;
        self.unencrypted = None;
        self.asks_before_http = false;
        let (url, username, error) = match prefill {
            Some(prefill) => (prefill.url, prefill.username, prefill.error),
            None => (String::new(), String::new(), None),
        };
        self.address = TextEdit::new(url);
        self.username = TextEdit::new(username);
        self.password = SecretInput::empty().single_line();
        self.error = error;
        self.screen = Screen::Address;
        self.focus = Some("address");
        self.discover();
        self.fresh = true;
    }

    /// Opens Home for a session that was just signed in or restored.
    pub(crate) fn signed_in(&mut self, session: Session) {
        let wake = self.waker();
        self.browser = Some(Browser::new(session, &self.config, wake));
        self.reconnect = None;
        self.screen = Screen::SignedIn;
        self.focus = None;
        self.resume = None;
        self.fresh = true;
        self.start_quick_connect_check();
    }

    fn start_quick_connect_check(&mut self) {
        let Some(client) = self
            .browser
            .as_ref()
            .map(|browser| browser.services.session.client.clone())
        else {
            return;
        };
        let Some(wake) = self.wake.clone() else {
            return;
        };
        self.quick_connect = None;
        self.quick_connect_check = Some(Task::spawn(move || wake(), async move {
            client.quick_connect_enabled().await.unwrap_or(false)
        }));
    }

    /// Asks GitHub once whether a newer release exists, as the egui shell does on opening.
    fn start_update_check(&mut self) {
        if self.update.is_some() || self.update_check.is_some() {
            return;
        }
        if cfg!(test) && std::env::var_os("TABBYFIN_UPDATE_URL").is_none() {
            return;
        }
        let Some(wake) = self.wake.clone() else {
            return;
        };
        self.update_check = Some(Task::spawn(move || wake(), async move { update::check().await }));
    }

    /// Signs the current account out for good: revokes its token, removes it from the saved
    /// accounts, and shows the sign-in screen (prefilled when no other account remains).
    fn sign_out(&mut self) {
        let Some(browser) = self.browser.as_ref() else {
            return;
        };
        let session = browser.services.session.clone();
        if let Some(browser) = &mut self.browser {
            browser.services.end();
        }
        let client = session.client.clone();
        tabbyfin_core::runtime::detach(async move {
            if let Err(err) = revoke_session(client).await {
                tracing::warn!("logout request failed: {err}");
            }
        });
        let saved = self
            .config
            .server
            .clone()
            .filter(|saved| saved.credential_account() == session.account_key())
            .unwrap_or_else(|| session.saved_server());
        self.layers.clear();
        self.browser = None;
        self.update = None;
        self.update_check = None;
        self.quick_connect = None;
        self.quick_connect_check = None;
        self.forget_account(&saved);
        let prefill = self.config.accounts.is_empty().then(|| Prefill {
            url: saved.url.clone(),
            username: saved.username.clone(),
            error: None,
        });
        self.show_login(prefill);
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
        self.retry_resumes = false;
        self.resume = None;
        self.status = None;
        self.restoring = None;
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
        self.restoring_reconnect = false;
        self.retry_resumes = false;
        self.resume = None;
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
        self.update = None;
        self.update_check = None;
        self.quick_connect = None;
        self.quick_connect_check = None;
        self.resume = None;
        self.retry_resumes = false;
        let mut browser = self.browser.take()?;
        browser.services.end();
        Some(browser.services.session)
    }

    /// What the session asked the shell to do. Returns whether it changed the screen, so the rest
    /// of that frame's events belong to the session that just ended and are dropped.
    fn on_event(&mut self, event: AppEvent, tx: &mut Tx) -> bool {
        match event {
            AppEvent::Toast(toast) => self.toast(toast),
            AppEvent::SessionExpired => {
                self.expire(Error::Unauthorized);
                return true;
            }
            AppEvent::SignOut => {
                self.sign_out();
                return true;
            }
            AppEvent::AddAccount => {
                self.add_account();
                return true;
            }
            AppEvent::SwitchAccount(account) => {
                self.switch_account(account);
                return true;
            }
            AppEvent::ToggleFullscreen => tx.toggle_full_screen(),
            AppEvent::AppearanceChanged => {
                self.config = Config::load();
                tabbyfin_i18n::apply(self.config.language.unwrap_or_else(crate::system));
                if let Some(browser) = &mut self.browser {
                    browser.restyle(&self.config);
                }
                if let Some(parked) = &mut self.parked {
                    parked.restyle(&self.config);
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
        }
        false
    }

    /// Ticks a parked session behind the add-account sign-in form: playback, downloads and the
    /// websocket go on, toasts still show, screen-changing events are dropped and the rest wait
    /// for the shell to come back, as the egui app does.
    fn tick_parked(&mut self) -> Vec<Toast> {
        let mut toasts = Vec::new();
        let Some(parked) = self.parked.as_mut() else {
            return toasts;
        };
        parked.services.tick();
        let events = std::mem::take(&mut parked.services.events);
        for event in events {
            match event {
                AppEvent::Toast(toast) => toasts.push(toast),
                AppEvent::SessionExpired
                | AppEvent::SignOut
                | AppEvent::SwitchAccount(_)
                | AppEvent::AddAccount
                | AppEvent::ToggleFullscreen => {}
                other => parked.services.events.push(other),
            }
        }
        toasts
    }

    /// Whether nothing the screen shows is still on its way, for a snapshot to wait on.
    pub fn settled(&self) -> bool {
        self.task.is_none() && self.browser.as_ref().is_none_or(Browser::settled)
    }

    /// Retry a saved account whose server was unreachable: its token was kept, so the same
    /// restore runs again, as the egui app's reconnect does once the server answers.
    fn retry_restore(&mut self) {
        if let Some(saved) = self.retry.clone() {
            let allow_reconnect = self.retry_resumes;
            self.resume = None;
            self.restore_account(saved, allow_reconnect);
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
}

/// The production launch state: the loaded config and the OS credential store. Runs when the
/// app launches, after `run` set the platform capabilities.
fn production() -> State {
    State::new(
        Config::load(),
        Credentials::new(std::sync::Arc::new(KeyringFileStore::system())),
    )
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
    } else {
        if state.screen == Screen::Address && state.address.text.is_empty() {
            state.focus = Some("address");
        }
        state.discover();
    }
}

/// Delivers a completed core result through Rune's ordinary poll hook.
fn poll(state: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let copied_expired = state.now < state.code_copied_until && clock >= state.code_copied_until;
    state.now = clock;
    let signed_in = state.browser.is_some();
    let mut changed = std::mem::take(&mut state.fresh) || copied_expired;
    if let Some(progress) = &mut state.progress {
        for item in progress.drain() {
            match item {
                Progress::Probe(ProbeProgress::ServerStarting) => {
                    state.status = Some(tr!("login-server-starting"));
                }
                Progress::QuickConnectCode(code) => state.quick_connect_code = Some(code),
            }
            changed = true;
        }
    }
    if let Some(found) = state.discovery.as_mut().and_then(Task::poll) {
        state.discovery = None;
        state.discovered = found;
        changed = true;
    }
    if let Some(outcome) = state.task.as_mut().and_then(Task::poll) {
        state.task = None;
        finish(state, outcome);
        changed = true;
    }
    if let Some(result) = state.quick_connect_check.as_mut().and_then(Task::poll) {
        state.quick_connect_check = None;
        state.quick_connect = Some(result);
        changed = true;
    }
    if state.browser.is_some()
        && let Some(result) = state.update_check.as_mut().and_then(Task::poll)
    {
        state.update_check = None;
        changed = true;
        if let Some(update) = result {
            let text = tr!(
                "shell-update-message",
                version = update.version.as_str(),
                current = env!("CARGO_PKG_VERSION")
            );
            state.toast(
                Toast::info(text)
                    .title(tr!("shell-update-title"))
                    .action(tr!("shell-update-download"), ToastAction::OpenUrl(update.url.clone())),
            );
            state.update = Some(update);
        }
    }
    if let Some(browser) = &mut state.browser {
        let (moved, expired, events) = browser.poll(clock, tx, &mut state.layers);
        changed |= moved || !events.is_empty();
        match expired {
            Some(error) => {
                state.expire(error);
                changed = true;
            }
            None => {
                for event in events {
                    changed = true;
                    if state.on_event(event, tx) {
                        break;
                    }
                }
            }
        }
    }
    changed |= state.poll_reconnect(clock, tx);
    if state.window.is_picture() && state.page::<PlayerPage>().is_none() {
        state.window.leave_picture(tx);
        changed = true;
    }
    let services = state.browser.as_mut().map(|browser| &mut browser.services);
    state.window.tick(services, tx);
    let toasts = state.tick_parked();
    for toast in toasts {
        state.toast(toast);
        changed = true;
    }
    if let Some(resume) = &state.resume
        && state.task.is_none()
    {
        let now = Instant::now();
        if resume.due <= now {
            let saved = resume.saved.clone();
            state.resume = None;
            state.restore_account(saved, true);
            changed = true;
        } else {
            tx.wake_after(resume.due.saturating_duration_since(now));
        }
    }
    let turned = state.browser.as_mut().is_some_and(Browser::take_turned);
    if state.layers.tick(clock, tx) {
        changed = true;
        // A toast moves, but not the page that changed under it.
        if !turned && state.browser.is_some() == signed_in {
            tx.animated();
        }
    }
    if let Some(key) = state.focus.take() {
        tx.focus_when_shown(key, true);
        changed = true;
    }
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

/// Words for a structured failure: validation messages the sign-in form makes itself, else the
/// shared core description.
fn error_text(error: &CoreError) -> String {
    match error.message_id.as_str() {
        "login-address-required" => tr!("login-address-required"),
        "login-username-required" => tr!("login-username-required"),
        _ => describe_core_error(error),
    }
}

/// Acts on a finished sign-in step.
fn finish(state: &mut State, outcome: Outcome) {
    state.progress = None;
    state.busy = None;
    state.status = None;
    match outcome {
        Outcome::Probe(Ok((client, server))) => {
            if state.asks_before_http && client.base_url().scheme() == "http" {
                // HTTPS was tried first and failed: the user decides whether plain HTTP will do.
                state.unencrypted = Some((client, server));
                state.screen = Screen::SignIn;
            } else {
                state.client = Some(client);
                state.server = Some(server);
                state.screen = Screen::SignIn;
                state.focus = Some(if state.username.text.trim().is_empty() {
                    "username"
                } else {
                    "password"
                });
            }
            state.quick_connect_code = None;
        }
        Outcome::Probe(Err(error)) => {
            state.error = Some(error);
            state.quick_connect_code = None;
            state.focus = Some("address");
        }
        Outcome::SignIn(Ok(session)) => {
            state.quick_connect_code = None;
            // Persist through the shared on-disk state: the token to the credential store under
            // the same service and account key the egui app uses, the account to accounts.toml.
            let saved = persist_sign_in(&session, &state.credentials);
            let mut config = Config::load();
            config.use_account(saved);
            state.config = config;
            state.password.clear();
            if let Some(mut parked) = state.parked.take() {
                parked.services.end();
            }
            state.restoring = None;
            state.restoring_reconnect = false;
            state.retry = None;
            state.retry_resumes = false;
            state.resume = None;
            state.signed_in(*session);
            state.start_update_check();
        }
        Outcome::SignIn(Err(error)) => {
            // A failed sign-in keeps the password field ready for another try; a failed Quick
            // Connect leaves the step and asks for a new attempt.
            let from_quick_connect = state.quick_connect_code.take().is_some();
            state.error = Some(error);
            state.focus = (state.server.is_some() && !from_quick_connect).then_some("password");
        }
        Outcome::Restore(Ok(session)) => {
            // The egui app marks the restored account current before the confirmation:
            // `finish_restore` runs `remember` — core's `persist_account`, which merges the
            // account into the latest settings (`config.server` becomes the restored account,
            // first in the list) and queues the sign-ins file — and only then `show_signed_in`.
            // The token is not rewritten; the restore only read it.
            let saved = persist_account(&session);
            let mut config = Config::load();
            config.use_account(saved);
            state.config = config;
            state.signed_in(*session);
            state.restoring = None;
            state.restoring_reconnect = false;
            state.retry = None;
            state.retry_resumes = false;
            state.resume = None;
            state.start_update_check();
        }
        Outcome::Restore(Err(failed)) => {
            let allow_reconnect = std::mem::take(&mut state.restoring_reconnect);
            let saved = state.restoring.take();
            let failure = classify_restore_failure(failed.error.as_ref());
            if let RestoreFailure::Expired(_) = &failure
                && let Some(saved) = &saved
            {
                // Core's token policy: a rejected token is removed. The saved account record
                // stays, as the egui app's launch keeps it for the other shell.
                state.credentials.delete_ordered(saved.credential_account());
            }
            // An unreachable launch with downloads to show opens them offline, as the egui app
            // does, and keeps trying the server in the background.
            if allow_reconnect
                && matches!(&failure, RestoreFailure::Unreachable(_))
                && let (Some(client), Some(saved)) = (failed.client, saved.clone())
                && let Some(session) = offline_session(client, &saved)
            {
                state.open_offline(session, saved);
                return;
            }
            state.error = failure.core_error().cloned();
            state.screen = Screen::Address;
            state.focus = None;
            // An unreachable server keeps its token and offers a retry, as the egui app's
            // launch resumes the saved session once the server answers; every other failure
            // goes to sign-in without one.
            match &failure {
                RestoreFailure::Unreachable(_) => {
                    state.retry = saved.clone();
                    state.retry_resumes = allow_reconnect;
                    if allow_reconnect && let Some(saved) = &saved {
                        state.status = Some(tr!("login-reconnect"));
                        state.resume = Some(Resume {
                            saved: saved.clone(),
                            due: Instant::now() + RECONNECT_WAIT,
                        });
                    } else {
                        state.resume = None;
                    }
                }
                _ => {
                    state.retry = None;
                    state.retry_resumes = false;
                    state.resume = None;
                }
            }
            // Pre-fill the saved server and username, as the egui app's launch does.
            if let Some(saved) = saved {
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

/// A heading centred over the form, with the keys the sign-in tests and screens use.
fn heading(look: Look, title_key: &str, title: String, line_key: &str, line: String) -> El {
    col()
        .key("form-heading")
        .w_full()
        .gap(4.)
        .pb(12.)
        .items_center()
        .child(phrase(look, theme::XXL, look.ink, title).key(title_key).role("heading"))
        .child(
            phrase(look, theme::BASE, look.ink_muted, line)
                .key(line_key)
                .align(rune::Align::Center),
        )
}

/// A notice in the form: a tinted box with the kind's icon and words, with `key` on the words.
fn notice_bar(look: Look, tint: rune::Color, glyph: &'static rune::Icon, kind: String, key: &str, words: String) -> El {
    row()
        .key(format!("{key}-box"))
        .w_full()
        .px(12.)
        .py(9.)
        .gap(10.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(tint.alpha(0.12))
        .border(1., tint.alpha(0.4))
        .child(icon(glyph, 20.).color(tint).role("img").label(kind))
        .child(phrase(look, theme::SM, look.ink, words).key(key).shrink())
}

/// A muted line with a spinner, for something the user is waiting on.
fn waiting_line(look: Look, words: String) -> El {
    row()
        .key("status-line")
        .gap(8.)
        .items_center()
        .child(spinner(look.ink_muted, 16.))
        .child(phrase(look, theme::SM, look.ink_muted, words).key("status"))
}

/// The server's version and host, as the egui sign-in heading says them.
fn server_line(client: &Client, server: &PublicSystemInfo) -> String {
    let host = server_probe::server_host(client.base_url());
    tr!(
        "login-server-line",
        version = server.version.as_deref().unwrap_or("?"),
        host = host.as_str()
    )
}

/// A saved account row of the account picker, labelled with the full *user on server* line.
fn picker_row(look: Look, index: usize, account: &SavedServer) -> El {
    let server = account.server_name.clone().unwrap_or_else(|| account.url.clone());
    let label = tr!(
        "shell-account-on",
        name = account.username.as_str(),
        server = server.as_str()
    );
    let saved = account.clone();
    let remove_saved = account.clone();
    let remove = Round::new(
        format!("account-remove-{index}"),
        &icons::CLOSE,
        tr!("login-remove-account"),
    )
    .size(32., 18.)
    .build(look)
    .on_press(move |state: &mut State, _: &mut Tx| state.forget_saved_account(remove_saved.clone()));
    row()
        .key(format!("account-{index}"))
        .w_full()
        .min_h(52.)
        .px(12.)
        .gap(12.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .hover_fill(look.inset_hover)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .focus_ring(2., -2., look.brand)
        .cursor(Cursor::Pointer)
        .child(avatar(look, &account.username, 34.))
        .child(
            phrase(look, theme::BASE, look.ink, label)
                .key(format!("account-label-{index}"))
                .grow(1.)
                .shrink()
                .truncate(),
        )
        .child(remove)
        .on_press(move |state: &mut State, _: &mut Tx| state.on_account_use(saved.clone()))
}

/// The row of a saved account on the address step: picking it continues as that account, and the
/// button at its end forgets it.
fn saved_account_row(look: Look, index: usize, account: &SavedServer) -> El {
    let server = account.server_name.clone().unwrap_or_else(|| account.url.clone());
    let label = tr!(
        "shell-account-on",
        name = account.username.as_str(),
        server = server.as_str()
    );
    let saved = account.clone();
    let remove_saved = account.clone();
    let remove = Round::new(
        format!("saved-account-{index}-remove"),
        &icons::CLOSE,
        tr!("login-remove-account"),
    )
    .size(32., 18.)
    .build(look)
    .on_press(move |state: &mut State, _: &mut Tx| state.forget_saved_account(remove_saved.clone()));
    account_row(
        look,
        format!("saved-account-{index}"),
        &account.username,
        server,
        label,
        Some(remove),
    )
    .on_press(move |state: &mut State, _: &mut Tx| state.on_account_use(saved.clone()))
}

/// Draws the sign-in screen or account picker at `look`.
/// The mascot's square over the form.
const MASCOT_SIZE: f32 = 160.;
/// The room between the mascot's square and the panel: its tentacles end a little above the
/// square's bottom, so it hangs clear of the panel.
const MASCOT_GAP: f32 = 16.;
/// How far the glow behind the mascot reaches, and how far below its middle it's centred, so the
/// light pools around its body and onto the panel's top.
const GLOW_RADIUS: f32 = 360.;
const GLOW_DROP: f32 = 30.;

/// What the form's mascot does: it reads along with what's typed, but a hidden password is none
/// of its business.
fn watch(state: &State, cx: &Cx<State>) -> Watch {
    let hidden = !state.password.is_revealed();
    let mut watch = Watch {
        puzzled: state.error.is_some() || state.unencrypted.is_some(),
        eyes_shut: hidden && cx.caret("password").is_some(),
        look_at: None,
    };
    let typed_in = ["address", "username", "password"]
        .into_iter()
        .filter(|key| *key != "password" || !hidden)
        .find_map(|key| cx.caret(key));
    if let (Some([x, y, w, h]), Some([left, top, width, height])) = (typed_in, cx.window_layout("mascot")) {
        watch.look_at = Some([x + w / 2. - left - width / 2., y + h / 2. - top - height / 2.]);
    }
    watch
}

fn screen_view(state: &State, look: Look, watch: Watch, height: f32) -> El {
    let panel = match state.screen {
        Screen::Address => address_step(state, look),
        Screen::SignIn => sign_in_step(state, look),
        Screen::Accounts => accounts_step(state, look),
        Screen::Restoring => return restoring_step(look),
        // The browser drew it.
        Screen::SignedIn => return el().w_full().h_full(),
    };
    let mascot = el()
        .key("mascot")
        .size(MASCOT_SIZE, MASCOT_SIZE)
        .shrink_by(0.)
        .child(glow(look, GLOW_RADIUS, GLOW_DROP))
        .child(mascot::watching(look, MASCOT_SIZE, watch));
    let mut content = col()
        .key("screen-content")
        .w_full()
        .items_center()
        .gap(MASCOT_GAP)
        .child(mascot)
        .child(panel);
    if state.quick_connect_code.is_some() {
        content = content.child(
            Button::link("quick-connect-cancel", tr!("login-cancel"))
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.cancel_request()),
        );
    } else if state.screen == Screen::SignIn && state.unencrypted.is_none() && state.server.is_some() {
        content = content.child(
            Button::link("use-another-server", tr!("login-use-another-server"))
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.change_server()),
        );
    } else if state.unencrypted.is_none() && state.server.is_none() {
        content = content.child(
            phrase(
                look,
                theme::XS,
                look.ink_muted,
                tr!("login-min-version", version = MIN_SUPPORTED_VERSION.to_string()),
            )
            .key("min-version"),
        );
    }
    if state.parked.is_some() {
        content = content.child(
            Button::quiet("back-to-account", tr!("login-back-to-account"))
                .icon(&icons::ARROW_BACK)
                .compact()
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.unpark()),
        );
    }
    el().w_full()
        .h_full()
        .gradient(look.backdrop_top, look.backdrop_bottom)
        .child(
            col()
                .w_full()
                .h_full()
                .scroll(ScrollSpec::default())
                .items_center()
                .px(16.)
                .py(2.)
                // In the window's middle; a form taller than the window starts at its top.
                .child(
                    col()
                        .w_full()
                        .min_h(height - 4.)
                        .shrink_by(0.)
                        .justify_center()
                        .child(content),
                ),
        )
}

/// The panel's heading, error, status and step, with the shared surface frame.
fn form_panel(state: &State, look: Look, heading: El, inner: El) -> El {
    let mut panel = col().key("form-panel").w_full().gap(12.).child(heading);
    if let Some(error) = &state.error {
        panel = panel.child(notice_bar(
            look,
            look.danger,
            &icons::ERROR,
            tr!("shell-toast-error"),
            "error",
            error_text(error),
        ));
    }
    if let Some(status) = &state.status {
        panel = panel.child(waiting_line(look, status.clone()));
    }
    panel = panel.child(inner);
    crate::ui::surface(look)
        .key("form-surface")
        .w_full()
        .max_w(400.)
        .child(panel)
}

fn address_step(state: &State, look: Look) -> El {
    let accounts = state.config.accounts.clone();
    let (title, subtitle) = if accounts.is_empty() {
        (tr!("login-welcome"), tr!("login-welcome-subtitle"))
    } else {
        (tr!("login-welcome-back"), tr!("login-welcome-back-subtitle"))
    };
    let heading = heading(look, "heading", title, "heading-line", subtitle);
    let mut inner = col().key("address-step").w_full().gap(8.);
    for (index, account) in accounts.iter().enumerate() {
        inner = inner.child(saved_account_row(look, index, account));
    }
    if !accounts.is_empty() {
        inner = inner.child(el().h(8.));
    }
    let label = if accounts.is_empty() {
        tr!("login-server-address")
    } else {
        tr!("login-other-server")
    };
    let address = placeholder(look, "address", &state.address, tr!("login-address-hint"))
        .labelled_by("label-address")
        .on_edit(|state: &mut State| &mut state.address)
        .on_submit(|state: &mut State, _: &mut Tx| state.connect());
    inner = inner
        .child(labelled(
            look,
            "label-address",
            label,
            input_box(look, None, address, None),
        ))
        .child(el().h(0.))
        .child(
            Button::brand("connect", tr!("login-connect"))
                .wide()
                .ready(state.button_ready(Busy::Connecting))
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.connect()),
        );
    // While it tries again by itself there's nothing to press.
    if state.retry.is_some() && state.resume.is_none() {
        inner = inner.child(
            Button::quiet("retry", tr!("widget-retry"))
                .icon(&icons::REFRESH)
                .compact()
                .wide()
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.retry_restore()),
        );
    }
    if !state.discovered.is_empty() {
        inner = inner.child(phrase(look, theme::SM, look.ink_muted, tr!("login-found-servers")).key("found-servers"));
        for (index, server) in state.discovered.iter().enumerate() {
            let label = tr!(
                "login-found-server",
                name = server.name.as_str(),
                address = server.address.as_str()
            );
            let address = server.address.clone();
            inner = inner.child(
                account_row(
                    look,
                    format!("found-{index}"),
                    &server.name,
                    server.address.clone(),
                    label,
                    None,
                )
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    state.address = TextEdit::new(address.clone());
                    tx.focus("address", true);
                }),
            );
        }
    }
    form_panel(state, look, heading, inner)
}

/// The screen while a saved account's token is restored.
fn restoring_step(look: Look) -> El {
    el().key("restoring-screen")
        .w_full()
        .h_full()
        .gradient(look.backdrop_top, look.backdrop_bottom)
        .child(
            col()
                .w_full()
                .h_full()
                .center()
                .gap(16.)
                .child(
                    el().size(mascot::PAGE, mascot::PAGE)
                        .shrink_by(0.)
                        .child(glow(look, 200., 18.))
                        .child(mascot::loader(look, mascot::PAGE)),
                )
                .child(
                    phrase(look, theme::BASE, look.ink_muted, tr!("login-restoring"))
                        .key("restoring")
                        .align(rune::Align::Center),
                ),
        )
}

fn quick_connect_step(state: &State, look: Look, code: &str) -> El {
    let copied = state.now < state.code_copied_until;
    let (glyph, label) = if copied {
        (&icons::CHECK, tr!("widget-copied"))
    } else {
        (&icons::CONTENT_COPY, tr!("widget-copy-code"))
    };
    let owned = code.to_owned();
    let copy = Round::new("copy-code", glyph, label)
        .size(32., 20.)
        .build(look)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            tx.copy(owned.clone());
            state.code_copied_until = state.now + COPIED_FOR;
            tx.wake_after(Duration::from_secs_f64(COPIED_FOR));
        });
    col()
        .key("quick-connect-step")
        .w_full()
        .gap(8.)
        .items_center()
        .child(
            row()
                .key("quick-connect-code-box")
                .w_full()
                .h(68.)
                .px(14.)
                .gap(12.)
                .items_center()
                .radius(theme::RADIUS)
                .fill(look.inset)
                .border(1., look.surface_border)
                .child(
                    phrase(look, 36., look.ink, code.to_owned())
                        .key("quick-connect-code")
                        .span_family(0..code.len(), "ui-monospace")
                        .grow(1.)
                        .align(rune::Align::Center),
                )
                .child(copy),
        )
        .child(waiting(look, tr!("login-waiting-approval")))
}

fn sign_in_step(state: &State, look: Look) -> El {
    let shown = match (&state.unencrypted, &state.client, &state.server) {
        (Some((client, server)), _, _) => Some((client, server)),
        (_, Some(client), Some(server)) => Some((client, server)),
        _ => None,
    };
    let (title, line, line_key) = if state.quick_connect_code.is_some() {
        (
            tr!("login-quick-connect-title"),
            tr!("login-quick-connect-subtitle"),
            "heading-line",
        )
    } else if let Some((client, server)) = shown {
        let title = if state.unencrypted.is_some() {
            tr!("login-unencrypted-title")
        } else {
            tr!(
                "login-to-server",
                server = server.server_name.as_deref().unwrap_or("Jellyfin")
            )
        };
        (title, server_line(client, server), "server-line")
    } else {
        (tr!("login-welcome"), tr!("login-welcome-subtitle"), "heading-line")
    };
    let heading = heading(look, "heading", title, line_key, line);
    let inner = if let Some(code) = &state.quick_connect_code {
        quick_connect_step(state, look, code)
    } else if state.unencrypted.is_some() {
        unencrypted_step(state, look)
    } else if state.server.is_some() {
        credentials_step(state, look)
    } else {
        col().key("sign-in-step").w_full().gap(4.)
    };
    form_panel(state, look, heading, inner)
}

fn unencrypted_step(state: &State, look: Look) -> El {
    col()
        .key("unencrypted-step")
        .w_full()
        .gap(8.)
        .child(notice_bar(
            look,
            look.warning,
            &icons::WARNING,
            tr!("widget-warning"),
            "unencrypted-notice",
            tr!("login-unencrypted-notice"),
        ))
        .child(el().h(0.))
        .child(
            Button::brand("connect-anyway", tr!("login-connect-anyway"))
                .wide()
                .ready(state.button_ready(Busy::Connecting))
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.connect_unencrypted()),
        )
        .child(
            Button::quiet("change-server", tr!("widget-back"))
                .wide()
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.change_server()),
        )
}

fn credentials_step(state: &State, look: Look) -> El {
    let username = input(look, "username", &state.username, "")
        .labelled_by("label-username")
        .on_edit(|state: &mut State| &mut state.username)
        .on_submit(|_: &mut State, tx: &mut Tx| tx.focus("password", true));
    let (glyph, toggle_label) = if state.password.is_revealed() {
        (&icons::VISIBILITY_OFF, tr!("login-hide-password"))
    } else {
        (&icons::VISIBILITY, tr!("login-show-password"))
    };
    let toggle = Round::new("show-password", glyph, toggle_label)
        .size(30., 18.)
        .build(look)
        .preserve_focus_on_press(true)
        .on_press(|state: &mut State, _: &mut Tx| {
            state.password.toggle_visibility();
        });
    let password = secret(look, "password", &state.password, "")
        .labelled_by("label-password")
        .on_secret_edit(|state: &mut State| &mut state.password)
        .on_submit(|state: &mut State, _: &mut Tx| state.sign_in());
    col()
        .key("credentials-step")
        .w_full()
        .gap(8.)
        .child(labelled(
            look,
            "label-username",
            tr!("login-username"),
            input_box(look, None, username, None),
        ))
        .child(labelled(
            look,
            "label-password",
            tr!("login-password"),
            input_box(look, None, password, Some(toggle)),
        ))
        .child(el().h(0.))
        .child(
            Button::brand("sign-in", tr!("login-sign-in"))
                .wide()
                .ready(state.button_ready(Busy::SigningIn))
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.sign_in()),
        )
        .child(
            Button::quiet("quick-connect", tr!("login-quick-connect"))
                .wide()
                .ready(state.button_ready(Busy::QuickConnect))
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| state.start_quick_connect()),
        )
}

fn accounts_step(state: &State, look: Look) -> El {
    let heading = heading(
        look,
        "accounts-title",
        tr!("login-welcome-back"),
        "accounts-subtitle",
        tr!("login-welcome-back-subtitle"),
    );
    let mut inner = col().key("accounts-step").w_full().gap(8.);
    for (index, account) in state.config.accounts.iter().enumerate() {
        inner = inner.child(picker_row(look, index, account));
    }
    inner = inner.child(
        Button::quiet("use-another-server", tr!("login-use-another-server"))
            .wide()
            .compact()
            .build(look)
            .on_press(|state: &mut State, _: &mut Tx| state.use_another_server()),
    );
    form_panel(state, look, heading, inner)
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    state.window.dress(cx);
    if let Some(browser) = &state.browser {
        return browser.view(state, cx);
    }
    let look = Appearance::of(&state.config).look(cx);
    screen_view(state, look, watch(state, cx), cx.window_size().1).child(state.layers.toasts_view(look))
}

/// The Rune app specification for the sign-in and signed-in shell.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        min_size: Some(window::MIN_SIZE),
        ..AppSpec::new("Tabbyfin", window::DEFAULT_SIZE, production, view)
    }
}
