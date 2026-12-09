//! Sign-in: a saved account, or a server address, then username and password or Quick Connect.
//!
//! The form never awaits a request: the running operation is a Task, replaced or dropped when
//! the user tries something else, which cancels it. While one runs, it reports what it can't
//! return until the end — the server still starting up, the Quick Connect code — over a
//! task::channel. The app turns the form's LoginEvents into screens; nothing here touches the
//! config or the credential store.

use std::time::{Duration, Instant};

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, ClientInfo, DiscoveredServer, Error, MIN_SUPPORTED_VERSION};
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};

use crate::app::State;
use crate::config::SavedServer;
use crate::i18n::tr;
use crate::keyboard::Kind;
use crate::session::{self, Session, describe_error};
use crate::task::{self, Deadline, Receiver, Sender, Task, Wake};
use crate::theme::{Tokens, text as text_style};
use crate::views::Page;
use crate::widgets::avatar_row::AvatarRow;
use crate::widgets::mascot::{self, Watch};
use crate::widgets::{backdrop, button, code, field, round_button, surface};

/// How long to keep retrying while the server reports that it is starting up.
const STARTUP_WAIT: Duration = Duration::from_secs(120);
const QUICK_CONNECT_POLL: Duration = Duration::from_secs(3);
const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);
/// The form's width; the window centres it.
const FORM_WIDTH: f32 = 400.0;
/// The mascot's square over the form.
const MASCOT_SIZE: f32 = 160.0;
/// The room between the mascot's square and the panel: its tentacles end a little above the
/// square's bottom, so it hangs clear of the panel.
const MASCOT_GAP: f32 = 16.0;
/// The glow behind the mascot: how far it reaches, and how far below the mascot's middle it's
/// centred, so the light pools around its body and onto the panel's top.
const GLOW_RADIUS: f32 = 360.0;
const GLOW_DROP: f32 = 30.0;
/// How long the network has to answer the search for servers.
const DISCOVERY_WAIT: Duration = Duration::from_millis(1500);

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
    /// A saved session couldn't be restored because the server was unreachable. Once the
    /// server answers, emit LoginEvent::ServerReachable instead of asking for credentials.
    pub resume_saved_session: bool,
}

/// What the running operation ends with.
enum Outcome {
    /// The server answered, with its version checked: the client to sign in with, and what it
    /// says about itself.
    Connected(Box<Result<(Client, PublicSystemInfo), String>>),
    /// The server accepted the credentials.
    LoggedIn(Box<Session>),
    /// A request failed, with the message for the user.
    Failed(String),
}

/// What the running operation reports before it ends.
enum Progress {
    /// While a starting server keeps answering "still starting"; cleared by the caller when
    /// the operation ends.
    Status(String),
    /// The code to show in another Jellyfin app.
    QuickConnectCode(String),
}

/// The field to focus next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Server,
    Username,
    Password,
}

/// What the form is waiting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Connecting,
    SigningIn,
    QuickConnect,
}

pub struct Login {
    device_id: String,
    /// Saved accounts to continue as, most recently used first.
    accounts: Vec<SavedServer>,
    /// Another account is signed in and waiting (adding an account).
    can_cancel: bool,
    resume_saved_session: bool,

    url: TextEdit,
    username: TextEdit,
    password: TextEdit,
    /// The password field shows its text (the eye toggle).
    show_password: bool,
    /// Set when the form moves to another step, so the next field the user needs has focus.
    focus: Option<Field>,
    /// When the Quick Connect code was copied, for the check mark's moment.
    code_copied_at: Option<Instant>,

    /// Set once the server address has been verified.
    server: Option<(Client, PublicSystemInfo)>,
    /// A server that answered over plain HTTP only, for an address typed without a scheme: it
    /// waits here for the user's say, since whoever is on the network can make HTTPS fail.
    unencrypted: Option<(Client, PublicSystemInfo)>,
    /// The address being connected to named no scheme, so plain HTTP wasn't the user's choice.
    asks_before_http: bool,
    quick_connect_code: Option<String>,
    /// The request in flight, so its button shows it loading while the rest of the form waits.
    busy: Option<Busy>,
    status: Option<String>,
    error: Option<String>,

    /// The search for servers on the network, while it runs, and what it found: listed under
    /// the address box, and choosing one fills the box.
    discovery: Option<Task<Vec<DiscoveredServer>>>,
    discovered: Vec<DiscoveredServer>,
    /// The first poll starts the search (or the prefilled connect): spawning needs the wake,
    /// which only arrives at setup.
    discover_pending: bool,
    connect_pending: bool,

    /// The in-flight operation. Replacing or clearing it cancels the previous one.
    task: Option<Task<Outcome>>,
    /// What the in-flight operation reports while it runs. Each request gets a fresh channel and
    /// cancelling drops it, so a cancelled request's late messages have nowhere to land.
    progress: Option<Receiver<Progress>>,
    /// Reconnect attempt while waiting for an unreachable server (resume_saved_session).
    retry: Deadline,
    /// What the form wants the app to do; taken by the app after the frame.
    event: Option<LoginEvent>,
}

impl Login {
    pub fn new(device_id: String, accounts: Vec<SavedServer>, can_cancel: bool, prefill: Option<Prefill>) -> Self {
        let (url, username, error, resume_saved_session) = match prefill {
            Some(prefill) => (
                prefill.url,
                prefill.username,
                prefill.error,
                prefill.resume_saved_session,
            ),
            None => (String::new(), String::new(), None, false),
        };
        let has_url = !url.is_empty();
        Self {
            device_id,
            accounts,
            can_cancel,
            resume_saved_session,
            url: TextEdit::new(url),
            username: TextEdit::new(username),
            password: TextEdit::new("").secure(),
            show_password: false,
            // Not on Android, where a focused field opens the soft keyboard over the form
            // before it's been seen.
            focus: if has_url || cfg!(target_os = "android") {
                None
            } else {
                Some(Field::Server)
            },
            code_copied_at: None,
            server: None,
            unencrypted: None,
            asks_before_http: false,
            quick_connect_code: None,
            busy: None,
            status: None,
            error,
            discovery: None,
            discovered: Vec::new(),
            discover_pending: !has_url,
            connect_pending: has_url,
            task: None,
            progress: None,
            retry: Deadline::default(),
            event: None,
        }
    }

    /// Looks for servers on the network, for a second or two. The tests don't: they would
    /// broadcast on the developer's real network.
    fn discover(&mut self, wake: &Wake) {
        if cfg!(test) {
            return;
        }
        self.discovery = Some(Task::spawn(wake, jellyfin::discover_servers(DISCOVERY_WAIT)));
    }

    /// Servers the network answered with, as if the search had found them.
    #[cfg(test)]
    pub fn set_discovered(&mut self, found: Vec<DiscoveredServer>) {
        self.discovered = found;
    }

    /// What the form asked the app to do, once.
    #[cfg(test)]
    pub fn take_event(&mut self) -> Option<LoginEvent> {
        self.event.take()
    }

    pub fn set_accounts(&mut self, accounts: Vec<SavedServer>) {
        self.accounts = accounts;
    }

    /// Stops waiting to restore a saved session, when that account was removed: nothing would
    /// be left to sign back in to once the server answers.
    pub fn stop_resuming(&mut self) {
        self.resume_saved_session = false;
        self.retry.cancel();
        self.status = None;
    }

    /// Whether the form can go back to a parked session; false once that session is gone.
    pub fn set_can_cancel(&mut self, can_cancel: bool) {
        self.can_cancel = can_cancel;
    }

    /// Whether a request is running (for the app's poll to keep frames coming for the
    /// mascot and the buttons' spinners).
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// Everything that happens without drawing: the deferred first search/connect, the
    /// reconnect timer, the running request's progress and result, and applying a pending
    /// focus to its field. Runs from the app's poll, so it happens while the window is
    /// hidden too.
    pub fn tick(&mut self, wake: &Wake) -> Option<LoginEvent> {
        if self.connect_pending {
            self.connect_pending = false;
            self.connect(wake);
        }
        if self.discover_pending {
            self.discover_pending = false;
            self.discover(wake);
        }
        if self.retry.fire(wake) {
            self.connect(wake);
        }
        // Before the outcome, so a code sent just before it can't outlive the step.
        if let Some(receiver) = &mut self.progress {
            for progress in receiver.drain() {
                match progress {
                    Progress::Status(status) => self.status = Some(status),
                    Progress::QuickConnectCode(code) => self.quick_connect_code = Some(code),
                }
            }
        }
        if let Some(found) = self.discovery.as_mut().and_then(Task::poll) {
            self.discovery = None;
            self.discovered = found;
        }
        if let Some(outcome) = self.task.as_mut().and_then(Task::poll) {
            self.task = None;
            self.finish(outcome);
        }
        if let Some(field) = self.focus.take() {
            self.url.focused = field == Field::Server;
            self.username.focused = field == Field::Username;
            self.password.focused = field == Field::Password;
        }
        self.event.take()
    }

    /// The mascot's watch from the form's state and the focused field's caret (read at
    /// draw time, when the layout exists).
    fn watch(&self, _s: &State, cx: &mut Cx<State>) -> Watch {
        let caret_key = if self.url.focused {
            Some("login-server")
        } else if self.username.focused {
            Some("login-username")
        } else if self.password.focused && self.show_password {
            Some("login-password")
        } else {
            None
        };
        let at = caret_key
            .and_then(|key| cx.caret(key))
            .map(|rect| [rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.]);
        let (win_w, win_h) = cx.window_size();
        // The mascot sits at the top of the centred form; its centre is near enough for a
        // gaze that saturates softly with distance.
        let center = [win_w / 2., ((win_h - 560.).max(0.) / 2.) + MASCOT_SIZE / 2.];
        Watch {
            look_offset: mascot::gaze(center, at, MASCOT_SIZE),
            eyes_shut: self.password.focused && !self.show_password,
            puzzled: self.error.is_some() || self.unencrypted.is_some(),
        }
    }

    fn panel_title(&self) -> (String, String) {
        if self.quick_connect_code.is_some() {
            (tr!("login-quick-connect-title"), tr!("login-quick-connect-subtitle"))
        } else if let Some((client, info)) = self.unencrypted.as_ref().or(self.server.as_ref()) {
            let host = server_host(client.base_url());
            let title = if self.unencrypted.is_some() {
                tr!("login-unencrypted-title")
            } else {
                tr!(
                    "login-to-server",
                    server = info.server_name.as_deref().unwrap_or("Jellyfin")
                )
            };
            (
                title,
                tr!(
                    "login-server-line",
                    version = info.version.as_deref().unwrap_or("?"),
                    host = host.as_str()
                ),
            )
        } else if !self.accounts.is_empty() {
            (tr!("login-welcome-back"), tr!("login-welcome-back-subtitle"))
        } else {
            (tr!("login-welcome"), tr!("login-welcome-subtitle"))
        }
    }

    fn on_connect(&mut self, wake: &Wake) {
        self.error = None;
        // The user's attempt replaces a pending reconnect; a failure arms it again while the
        // saved session is still being waited for.
        self.retry.cancel();
        self.connect(wake);
    }

    /// Verifies the server address and moves on to the credentials step.
    fn connect(&mut self, wake: &Wake) {
        let input = self.url.text.trim().to_string();
        if input.is_empty() {
            self.error = Some(tr!("login-address-required"));
            return;
        }
        let candidates = candidates(&input);
        self.asks_before_http = candidates.len() > 1;
        self.unencrypted = None;
        let info = session::client_info(&self.device_id);
        self.busy = Some(Busy::Connecting);
        let progress = self.begin_request(wake);
        self.task = Some(Task::spawn(wake, async move {
            Outcome::Connected(Box::new(probe(candidates, info, progress).await))
        }));
    }

    fn sign_in(&mut self, wake: &Wake) {
        let Some((client, info)) = self.server.clone() else {
            return;
        };
        if self.busy.is_some() {
            return;
        }
        let username = self.username.text.trim().to_string();
        let password = self.password.text.clone();
        if username.is_empty() {
            self.error = Some(tr!("login-username-required"));
            return;
        }

        self.busy = Some(Busy::SigningIn);
        self.error = None;
        let _ = self.begin_request(wake);
        self.task = Some(Task::spawn(wake, async move {
            match client.authenticate_by_name(&username, &password).await {
                Ok(auth) => Outcome::LoggedIn(Box::new(Session {
                    client: client.with_token(auth.access_token.as_str()),
                    user: auth.user,
                    server: info,
                })),
                Err(Error::Unauthorized) => Outcome::Failed(tr!("login-wrong-credentials")),
                Err(err) => Outcome::Failed(describe_error(&err)),
            }
        }));
    }

    fn start_quick_connect(&mut self, wake: &Wake) {
        let Some((client, info)) = self.server.clone() else {
            return;
        };
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(Busy::QuickConnect);
        self.error = None;
        self.status = None;
        let progress = self.begin_request(wake);
        self.task = Some(Task::spawn(wake, async move {
            match client.quick_connect_enabled().await {
                Ok(true) => {}
                Ok(false) => return Outcome::Failed(tr!("login-quick-connect-off")),
                Err(err) => return Outcome::Failed(describe_error(&err)),
            }
            let qc = match client.quick_connect_initiate().await {
                Ok(qc) => qc,
                Err(err) => return Outcome::Failed(describe_error(&err)),
            };
            let _ = progress.send(Progress::QuickConnectCode(qc.code.clone()));
            loop {
                tokio::time::sleep(QUICK_CONNECT_POLL).await;
                match client.quick_connect_state(&qc.secret).await {
                    Ok(state) if state.authenticated => break,
                    Ok(_) => {}
                    Err(Error::NotFound) => {
                        return Outcome::Failed(tr!("login-quick-connect-expired"));
                    }
                    Err(err) => return Outcome::Failed(describe_error(&err)),
                }
            }
            match client.authenticate_with_quick_connect(&qc.secret).await {
                Ok(auth) => Outcome::LoggedIn(Box::new(Session {
                    client: client.with_token(auth.access_token.as_str()),
                    user: auth.user,
                    server: info,
                })),
                Err(err) => Outcome::Failed(describe_error(&err)),
            }
        }));
    }

    /// What the finished operation means for the form.
    fn finish(&mut self, outcome: Outcome) {
        self.busy = None;
        self.status = None;
        match outcome {
            Outcome::Connected(result) => match *result {
                Ok((client, info)) => {
                    if self.resume_saved_session {
                        self.resume_saved_session = false;
                        self.event = Some(LoginEvent::ServerReachable);
                    } else if self.asks_before_http && client.base_url().scheme() == "http" {
                        // HTTPS was tried first and failed: the user decides whether plain HTTP
                        // will do, before anything secret is typed.
                        self.unencrypted = Some((client, info));
                    } else {
                        // Keep any error passed in via Prefill (e.g. "session expired");
                        // user-triggered connects clear it in on_connect.
                        self.server = Some((client, info));
                        self.focus = Some(if self.username.text.trim().is_empty() {
                            Field::Username
                        } else {
                            Field::Password
                        });
                    }
                }
                Err(message) => {
                    self.error = Some(message);
                    // Waiting to restore a saved session: keep trying until the server is back.
                    if self.resume_saved_session {
                        self.status = Some(tr!("login-reconnect"));
                        self.retry.set(RECONNECT_INTERVAL);
                    } else {
                        // The address is what has to change (or be tried again), so the keyboard
                        // goes back to it, as a failed sign-in puts it back in the password.
                        self.focus = Some(Field::Server);
                    }
                }
            },
            Outcome::LoggedIn(session) => {
                self.quick_connect_code = None;
                // A click raised this frame (*Back to your account*) wins over the late result.
                self.event.get_or_insert(LoginEvent::LoggedIn(session));
            }
            Outcome::Failed(message) => {
                // A failed sign-in keeps the password field focused; a failed Quick Connect
                // leaves the step and asks for a new attempt.
                let from_quick_connect = self.quick_connect_code.take().is_some();
                self.error = Some(message);
                if self.server.is_some() && !from_quick_connect {
                    self.focus = Some(Field::Password);
                }
            }
        }
    }

    /// Starts a request: replaces the task slot (cancelling the previous request) and gives the
    /// new one its own progress channel.
    fn begin_request(&mut self, wake: &Wake) -> Sender<Progress> {
        let (sender, progress) = task::channel(wake);
        self.progress = Some(progress);
        sender
    }

    fn cancel(&mut self) {
        self.task = None;
        self.progress = None;
        self.busy = None;
        self.status = None;
        self.quick_connect_code = None;
    }

    fn change_server(&mut self, wake: &Wake) {
        self.cancel();
        self.retry.cancel();
        self.resume_saved_session = false;
        self.server = None;
        self.unencrypted = None;
        self.error = None;
        self.focus = Some(Field::Server);
        self.discover(wake);
    }

    /// The user's say for a server that only answered over plain HTTP: on to its credentials.
    fn connect_unencrypted(&mut self) {
        if let Some(server) = self.unencrypted.take() {
            self.server = Some(server);
            self.focus = Some(if self.username.text.trim().is_empty() {
                Field::Username
            } else {
                Field::Password
            });
        }
    }

    /// The state of the button that starts `action`: loading while it runs, and disabled while
    /// anything else does.
    fn button(&self, action: Busy) -> button::State {
        match self.busy {
            None => button::State::Ready,
            Some(busy) if busy == action => button::State::Loading,
            Some(_) => button::State::Disabled,
        }
    }
}

impl Page for Login {
    fn title(&self) -> String {
        "Sign in".to_owned()
    }

    fn text_focused(&self) -> bool {
        self.url.focused || self.username.focused || self.password.focused
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let animated = s.animations(cx);
        let size = s.layout_size(cx);
        let (win_w, win_h) = cx.window_size();
        let form_w = if crate::layout::compact(size) {
            FORM_WIDTH.min(win_w - 2. * crate::layout::side(size))
        } else {
            FORM_WIDTH
        };
        let watch = self.watch(s, cx);
        let mascot_area = el()
            .key("login-mascot-area")
            .w_full()
            .h(MASCOT_SIZE + MASCOT_GAP)
            .center()
            .child(
                el().key("login-glow")
                    .absolute(
                        (form_w - GLOW_RADIUS * 2.) / 2.,
                        (MASCOT_SIZE + MASCOT_GAP - GLOW_RADIUS * 2. * 0.85) / 2. + GLOW_DROP,
                    )
                    .child(backdrop::glow(GLOW_RADIUS, &tokens)),
            )
            .child(mascot::watching(watch, MASCOT_SIZE, animated, 1.0));

        let (title, subtitle) = self.panel_title();
        let mut panel_col = col()
            .key("login-panel")
            .w_full()
            .gap(0.0)
            .child(surface::heading(&title, &subtitle, &tokens, scale))
            .child(el().h(surface::GAP_HEADING));
        if let Some(error) = &self.error {
            panel_col = panel_col
                .child(surface::notice(surface::Kind::Danger, error, &tokens, scale))
                .child(el().h(surface::GAP_FIELD));
        }
        if let Some(status) = &self.status {
            panel_col = panel_col
                .child(surface::waiting(status, &tokens, scale))
                .child(el().h(surface::GAP_FIELD));
        }
        let step = if let Some(code) = &self.quick_connect_code {
            self.quick_connect_step(code.clone(), &tokens, scale)
        } else if self.unencrypted.is_some() {
            self.unencrypted_step(&tokens, scale, form_w)
        } else if self.server.is_some() {
            self.credentials_step(s, &tokens, scale, form_w)
        } else {
            self.server_step(s, &tokens, scale, form_w)
        };
        panel_col = panel_col.child(step);

        let panel = surface::panel(&tokens).w(form_w).child(panel_col);

        let mut aside = col().key("login-aside").w_full().center().gap(surface::GAP_ITEM);
        if self.quick_connect_code.is_some() {
            aside = aside.child(
                button::subtle(&tr!("login-cancel"), &tokens, scale).on_press(|s: &mut State| s.login_cancel_wait()),
            );
        } else if self.server.is_some() {
            aside = aside.child(
                button::subtle(&tr!("login-use-another-server"), &tokens, scale).on_press(|s: &mut State| {
                    let wake = s.wake();
                    s.login_mut().change_server(&wake);
                }),
            );
        } else if self.unencrypted.is_none() {
            aside = aside.child(
                text(tr!("login-min-version", version = MIN_SUPPORTED_VERSION.to_string()))
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        if self.can_cancel {
            aside = aside.child(
                row()
                    .key("login-back")
                    .center()
                    .gap(6.0)
                    .child(
                        text("\u{e5c4}")
                            .font(text_style::icon_at(18.0 * scale, true))
                            .color(tokens.ink_muted),
                    )
                    .child(
                        text(tr!("login-back-to-account"))
                            .font(text_style::style("sm", scale))
                            .color(tokens.ink_muted),
                    )
                    .on_press(|s: &mut State| s.login_mut().event = Some(LoginEvent::Cancel)),
            );
        }

        let form = col()
            .key("login-form")
            .w(form_w)
            .child(mascot_area)
            .child(panel)
            .child(el().h(surface::GAP_GROUP))
            .child(aside);

        el().key("login-scroll")
            .w_full()
            .h_full()
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(col().key("login-centre").w_full().min_h(win_h).center().child(form))
    }
}

impl Login {
    fn server_step(&self, s: &State, tokens: &Tokens, scale: f32, form_w: f32) -> El {
        let _ = s;
        let mut step = col().key("login-server-step").w_full().gap(0.0);
        for account in &self.accounts {
            let server = account.server_name.as_deref().unwrap_or(&account.url);
            let label = tr!("shell-account-on", name = account.username.as_str(), server = server);
            let names = [account.username.as_str()];
            let use_account = account.clone();
            let forget_account = account.clone();
            step = step.child(
                AvatarRow::new(&names, &account.username, server, &label)
                    .remove(&tr!("login-remove-account"))
                    .build(
                        tokens,
                        scale,
                        self.busy.is_none(),
                        move |st: &mut State| {
                            st.login_mut().event = Some(LoginEvent::UseAccount(use_account.clone()));
                        },
                        move |st: &mut State| {
                            st.login_mut().event = Some(LoginEvent::ForgetAccount(forget_account.clone()));
                        },
                    ),
            );
            step = step.child(el().h(surface::GAP_ITEM));
        }
        if !self.accounts.is_empty() {
            step = step.child(el().h(surface::GAP_GROUP));
        }
        step = step
            .child(field::label(
                &if self.accounts.is_empty() {
                    tr!("login-server-address")
                } else {
                    tr!("login-other-server")
                },
                tokens,
                scale,
            ))
            .child(field::single_line(
                "login-server",
                &if self.accounts.is_empty() {
                    tr!("login-server-address")
                } else {
                    tr!("login-other-server")
                },
                &self.url,
                |st: &mut State| &mut st.login_mut().url,
                &tr!("login-address-hint"),
                Kind::Url,
                tokens,
                scale,
                None,
                None,
                |st: &mut State, _tx| st.login_connect(),
            ))
            .child(self.found_servers(tokens, scale))
            .child(el().h(surface::GAP_GROUP))
            .child(
                button::brand(
                    &tr!("login-connect"),
                    Some(form_w - 2. * surface::PADDING),
                    self.button(Busy::Connecting),
                    button::Focus::Tab,
                    tokens,
                    scale,
                )
                .on_press(|st: &mut State| st.login_connect()),
            );
        step
    }

    /// The servers the network answered with, under the address box: nothing when none did.
    /// Choosing one puts its address in the box, for *Connect* to take as typed.
    fn found_servers(&self, tokens: &Tokens, scale: f32) -> El {
        if self.discovered.is_empty() {
            return el().key("login-found-empty");
        }
        let mut list = col()
            .key("login-found")
            .w_full()
            .gap(0.0)
            .child(el().h(surface::GAP_GROUP));
        list = list.child(field::label(&tr!("login-found-servers"), tokens, scale));
        for server in &self.discovered {
            let names = [server.name.as_str()];
            let label = tr!(
                "login-found-server",
                name = server.name.as_str(),
                address = server.address.as_str()
            );
            let address = server.address.clone();
            list = list.child(AvatarRow::new(&names, &server.name, &server.address, &label).build(
                tokens,
                scale,
                self.busy.is_none(),
                move |st: &mut State| st.login_pick_server(address.clone()),
                |_st: &mut State| {},
            ));
            list = list.child(el().h(surface::GAP_ITEM));
        }
        list
    }

    fn credentials_step(&self, s: &State, tokens: &Tokens, scale: f32, form_w: f32) -> El {
        let _ = s;
        let eye = round_button::icon_button(
            if self.show_password { "\u{e8f4}" } else { "\u{e8f5}" },
            &tr!("login-password"),
            36.,
            20.,
            None,
            false,
            self.busy.is_none(),
            None,
            tokens,
            scale,
        )
        .on_press(|st: &mut State| {
            let login = st.login_mut();
            login.show_password = !login.show_password;
        });
        col()
            .key("login-credentials-step")
            .w_full()
            .gap(0.0)
            .child(field::label(&tr!("login-username"), tokens, scale))
            .child(field::single_line(
                "login-username",
                &tr!("login-username"),
                &self.username,
                |st: &mut State| &mut st.login_mut().username,
                "",
                Kind::Name,
                tokens,
                scale,
                None,
                None,
                |st: &mut State, _tx| st.login_sign_in(),
            ))
            .child(el().h(surface::GAP_FIELD))
            .child(field::label(&tr!("login-password"), tokens, scale))
            .child(field::password(
                "login-password",
                &tr!("login-password"),
                &self.password,
                |st: &mut State| &mut st.login_mut().password,
                self.show_password,
                Kind::Password,
                tokens,
                scale,
                Some(eye),
                |st: &mut State, _tx| st.login_sign_in(),
            ))
            .child(el().h(surface::GAP_GROUP))
            .child(
                button::brand(
                    &tr!("login-sign-in"),
                    Some(form_w - 2. * surface::PADDING),
                    self.button(Busy::SigningIn),
                    button::Focus::Tab,
                    tokens,
                    scale,
                )
                .on_press(|st: &mut State| st.login_sign_in()),
            )
            .child(el().h(surface::GAP_ITEM))
            .child(
                button::quiet(
                    &tr!("login-quick-connect"),
                    Some(form_w - 2. * surface::PADDING),
                    self.button(Busy::QuickConnect),
                    button::Focus::Tab,
                    tokens,
                    scale,
                )
                .on_press(|st: &mut State| st.login_quick_connect()),
            )
    }

    /// The step between the address and the credentials when only plain HTTP answered: what
    /// that means, and the way on or back to the address.
    fn unencrypted_step(&self, tokens: &Tokens, scale: f32, form_w: f32) -> El {
        col()
            .key("login-unencrypted-step")
            .w_full()
            .gap(0.0)
            .child(surface::notice(
                surface::Kind::Warning,
                &tr!("login-unencrypted-notice"),
                tokens,
                scale,
            ))
            .child(el().h(surface::GAP_GROUP))
            .child(
                button::brand(
                    &tr!("login-connect-anyway"),
                    Some(form_w - 2. * surface::PADDING),
                    button::State::Ready,
                    button::Focus::Tab,
                    tokens,
                    scale,
                )
                .on_press(|st: &mut State| st.login_mut().connect_unencrypted()),
            )
            .child(el().h(surface::GAP_ITEM))
            .child(
                button::quiet(
                    &tr!("widget-back"),
                    Some(form_w - 2. * surface::PADDING),
                    button::State::Ready,
                    button::Focus::Tab,
                    tokens,
                    scale,
                )
                .on_press(|st: &mut State| {
                    let wake = st.wake();
                    st.login_mut().change_server(&wake);
                }),
            )
    }

    /// The code to approve and the wait for it. Cancel is the aside under the panel.
    fn quick_connect_step(&self, code: String, tokens: &Tokens, scale: f32) -> El {
        let copied = self.code_copied_at.is_some_and(|at| at.elapsed() < code::COPIED_FOR);
        let copy_code = code.clone();
        col()
            .key("login-quick-connect-step")
            .w_full()
            .gap(0.0)
            .child(code::show(
                &code,
                tokens,
                scale,
                copied,
                move |st: &mut State, tx: &mut Tx| {
                    tx.copy(copy_code.clone());
                    st.login_mut().code_copied_at = Some(Instant::now());
                },
            ))
            .child(el().h(surface::GAP_GROUP))
            .child(surface::waiting(&tr!("login-waiting-approval"), tokens, scale))
    }
}

/// The URLs to try for an address: one with a scheme; without one, HTTPS first and plain HTTP
/// as the fallback.
fn candidates(input: &str) -> Vec<String> {
    if input.contains("://") {
        vec![input.to_owned()]
    } else {
        vec![format!("https://{input}"), format!("http://{input}")]
    }
}

/// The host the server line shows. A server reached over plain HTTP carries its scheme, so an
/// unencrypted connection is visible before the password is typed; HTTPS shows the bare host.
fn server_host(url: &url::Url) -> String {
    let host = url.host_str().unwrap_or_default();
    if url.scheme() == "http" {
        format!("http://{host}")
    } else {
        host.to_owned()
    }
}

/// Tries each candidate URL in turn and returns the first supported Jellyfin server.
/// Waits (and reports status) while a server is still starting up. A refused certificate stops
/// the search: something answers TLS there, and falling back to plain HTTP would let whoever
/// presented the bad certificate read the password.
async fn probe(
    candidates: Vec<String>,
    info: ClientInfo,
    progress: Sender<Progress>,
) -> Result<(Client, PublicSystemInfo), String> {
    let mut last_error = None;
    for url in candidates {
        let client = match Client::new(&url, info.clone()) {
            Ok(client) => client,
            Err(err) => {
                last_error = Some(err);
                continue;
            }
        };
        let started = Instant::now();
        loop {
            match client.public_info().await {
                Ok(server) => {
                    let Some(version) = server.server_version() else {
                        return Err(tr!("login-no-version"));
                    };
                    if !version.is_supported() {
                        return Err(tr!(
                            "login-version-too-old",
                            version = version.to_string(),
                            needed = MIN_SUPPORTED_VERSION.to_string()
                        ));
                    }
                    tracing::info!(url = %client.base_url(), %version, "connected to server");
                    return Ok((client, server));
                }
                Err(Error::ServerStarting) if started.elapsed() < STARTUP_WAIT => {
                    let _ = progress.send(Progress::Status(tr!("login-server-starting")));
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                Err(err) if err.is_certificate() => {
                    tracing::debug!(%url, "probe stopped on a refused certificate: {err}");
                    return Err(tr!("login-error-certificate"));
                }
                Err(err) => {
                    tracing::debug!(%url, "probe failed: {err}");
                    last_error = Some(err);
                    break;
                }
            }
        }
    }
    Err(match last_error {
        Some(Error::Decode { .. } | Error::NotFound) => tr!("login-not-jellyfin"),
        Some(err) => describe_error(&err),
        None => tr!("login-unreachable"),
    })
}

impl State {
    /// Connect with the address as typed (the button's and the field's Enter).
    fn login_connect(&mut self) {
        let wake = self.wake();
        self.login_mut().on_connect(&wake);
    }

    fn login_sign_in(&mut self) {
        let wake = self.wake();
        self.login_mut().sign_in(&wake);
    }

    fn login_quick_connect(&mut self) {
        let wake = self.wake();
        self.login_mut().start_quick_connect(&wake);
    }

    fn login_cancel_wait(&mut self) {
        self.login_mut().cancel();
    }

    fn login_pick_server(&mut self, address: String) {
        let login = self.login_mut();
        login.url = TextEdit::new(address);
        login.focus = Some(Field::Server);
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::Client;
    use jellyfin::models::{PublicSystemInfo, UserDto};
    use rune::TextEdit;

    use std::time::Duration;

    use super::{Field, Login, LoginEvent, Outcome, Progress, candidates, probe, server_host};
    use crate::session::{Session, client_info};
    use crate::task::noop_wake;

    fn client() -> Client {
        Client::new("http://localhost:8096", client_info("s1-test")).expect("the URL parses")
    }

    fn server() -> PublicSystemInfo {
        PublicSystemInfo {
            id: Some("server".into()),
            server_name: Some("test".into()),
            version: Some("12.2.0".into()),
            product_name: None,
            local_address: None,
            startup_wizard_completed: None,
        }
    }

    fn session() -> Session {
        Session {
            client: client(),
            user: UserDto {
                id: "user".into(),
                name: "dev".into(),
                server_id: Some("server".into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: server(),
        }
    }

    fn new_login() -> Login {
        Login::new("s1-test".into(), Vec::new(), false, None)
    }

    fn tick(login: &mut Login) {
        let _ = login.tick(&noop_wake());
    }

    #[test]
    fn candidates_follow_the_scheme_or_try_https_first() {
        assert_eq!(
            candidates("jellyfin.example.com"),
            [
                "https://jellyfin.example.com".to_owned(),
                "http://jellyfin.example.com".to_owned()
            ]
        );
        assert_eq!(
            candidates("http://192.168.1.10:8096"),
            ["http://192.168.1.10:8096".to_owned()]
        );
        assert_eq!(
            candidates("https://host/jellyfin"),
            ["https://host/jellyfin".to_owned()]
        );
    }

    /// A TLS server on loopback with a self-signed certificate, which the client refuses. It
    /// accepts connections and lets the handshake fail.
    async fn self_signed_server() -> u16 {
        use tokio_rustls::rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
        use tokio_rustls::{TlsAcceptor, rustls};

        let certified = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).expect("a certificate");
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der()));
        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("safe protocol versions")
            .with_no_client_auth()
            .with_single_cert(vec![certified.cert.der().clone()], key)
            .expect("a certificate and its key");
        let acceptor = TlsAcceptor::from(std::sync::Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let _ = acceptor.accept(stream).await;
                });
            }
        });
        port
    }

    /// A Jellyfin 12.2 answering `GET /System/Info/Public`.
    async fn public_info_server() -> wiremock::MockServer {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(include_str!("../../../jellyfin/tests/fixtures/12.2/public_info.json")),
            )
            .mount(&mock)
            .await;
        mock
    }

    fn probe_sender() -> super::Sender<Progress> {
        crate::task::channel(&noop_wake()).0
    }

    #[tokio::test]
    async fn a_refused_certificate_stops_the_fallback_to_http() {
        let tls = self_signed_server().await;
        let mock = public_info_server().await;
        let candidates = vec![format!("https://127.0.0.1:{tls}"), mock.uri()];
        assert!(candidates[1].starts_with("http://"));

        let result = probe(candidates, client_info("s1-test"), probe_sender()).await;

        assert_eq!(result.err(), Some(crate::i18n::tr!("login-error-certificate")));
        assert!(
            mock.received_requests()
                .await
                .expect("requests are recorded")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn a_port_that_only_speaks_http_still_falls_back_from_https() {
        let mock = public_info_server().await;
        let port = mock.address().port();
        let candidates = vec![format!("https://127.0.0.1:{port}"), format!("http://127.0.0.1:{port}")];

        let (client, _) = probe(candidates, client_info("s1-test"), probe_sender())
            .await
            .expect("the HTTP candidate connects");

        assert_eq!(client.base_url().scheme(), "http");
    }

    /// Plain HTTP reached by falling back from HTTPS waits for the user's say; typed as
    /// `http://`, it was their choice already.
    #[test]
    fn a_fallback_to_http_asks_before_the_credentials() {
        let mut login = new_login();
        login.asks_before_http = true;
        login.finish(Outcome::Connected(Box::new(Ok((client(), server())))));
        assert!(login.server.is_none());
        assert!(login.unencrypted.is_some());

        login.connect_unencrypted();
        assert!(login.unencrypted.is_none());
        assert!(login.server.is_some());
        assert_eq!(login.focus, Some(Field::Username));

        // Back from the question is back to the address.
        login.server = None;
        login.finish(Outcome::Connected(Box::new(Ok((client(), server())))));
        login.change_server(&noop_wake());
        assert!(login.unencrypted.is_none() && login.server.is_none());
        assert_eq!(login.focus, Some(Field::Server));

        // An HTTPS server, or `http://` typed out, goes straight on.
        let https = Client::new("https://localhost:8920", client_info("s1-test")).expect("the URL parses");
        login.finish(Outcome::Connected(Box::new(Ok((https, server())))));
        assert!(login.unencrypted.is_none() && login.server.is_some());
        login.server = None;
        login.asks_before_http = false;
        login.finish(Outcome::Connected(Box::new(Ok((client(), server())))));
        assert!(login.unencrypted.is_none() && login.server.is_some());
    }

    #[test]
    fn the_server_line_shows_the_scheme_only_for_plain_http() {
        let url = |text: &str| url::Url::parse(text).expect("the URL parses");
        assert_eq!(server_host(&url("http://192.168.1.10:8096")), "http://192.168.1.10");
        assert_eq!(
            server_host(&url("https://jellyfin.example.com/jellyfin")),
            "jellyfin.example.com"
        );
    }

    #[test]
    fn a_server_answering_for_a_saved_session_asks_the_app_to_restore() {
        let mut login = new_login();
        login.resume_saved_session = true;
        login.finish(Outcome::Connected(Box::new(Ok((client(), server())))));
        assert!(matches!(login.take_event(), Some(LoginEvent::ServerReachable)));
        assert!(login.server.is_none());
        assert!(login.take_event().is_none());
    }

    #[test]
    fn a_failed_reconnect_waits_and_tries_again() {
        let mut login = new_login();
        login.resume_saved_session = true;
        login.finish(Outcome::Connected(Box::new(Err("Couldn't reach the server.".into()))));
        assert_eq!(login.error.as_deref(), Some("Couldn't reach the server."));
        assert!(
            login
                .status
                .as_deref()
                .is_some_and(|status| status.contains("signed back in automatically"))
        );
        assert!(login.retry.is_set());
        assert!(login.take_event().is_none());
    }

    #[test]
    fn a_successful_connect_focuses_the_next_missing_field() {
        let mut login = new_login();
        login.finish(Outcome::Connected(Box::new(Ok((client(), server())))));
        assert!(login.server.is_some());
        assert_eq!(login.focus, Some(Field::Username));

        let mut login = new_login();
        login.username = TextEdit::new("dev");
        login.finish(Outcome::Connected(Box::new(Ok((client(), server())))));
        assert_eq!(login.focus, Some(Field::Password));
    }

    #[test]
    fn a_failed_sign_in_keeps_the_password_focused() {
        let mut login = new_login();
        login.server = Some((client(), server()));
        login.finish(Outcome::Failed("Wrong username or password.".into()));
        assert_eq!(login.error.as_deref(), Some("Wrong username or password."));
        assert_eq!(login.focus, Some(Field::Password));
    }

    #[test]
    fn a_quick_connect_failure_clears_the_code_without_stealing_focus() {
        let mut login = new_login();
        login.server = Some((client(), server()));
        login.quick_connect_code = Some("ABC123".into());
        // What the credentials step is left with: the password field lost focus to the code.
        login.focus = None;
        login.finish(Outcome::Failed("The Quick Connect code expired. Try again.".into()));
        assert!(login.quick_connect_code.is_none());
        assert_eq!(login.focus, None);
    }

    #[test]
    fn a_replaced_request_cannot_post_progress_to_the_new_one() {
        let wake = noop_wake();
        let mut login = new_login();
        let old = login.begin_request(&wake);
        let new = login.begin_request(&wake);
        // The cancelled request's messages die with its own receiver, so a late Quick Connect
        // code can't bring that step back.
        assert!(old.send(Progress::QuickConnectCode("OLD".into())).is_err());
        assert!(new.send(Progress::QuickConnectCode("NEW".into())).is_ok());
        tick(&mut login);
        assert_eq!(login.quick_connect_code.as_deref(), Some("NEW"));
    }

    #[test]
    fn a_cancelled_request_cannot_post_progress() {
        let wake = noop_wake();
        let mut login = new_login();
        let sender = login.begin_request(&wake);
        // *Change* clicked between the code being sent and the next tick draining it.
        assert!(sender.send(Progress::QuickConnectCode("LATE".into())).is_ok());
        login.change_server(&wake);
        tick(&mut login);
        assert_eq!(login.quick_connect_code, None);
        assert!(sender.send(Progress::QuickConnectCode("LATER".into())).is_err());
    }

    #[test]
    fn connecting_by_hand_cancels_the_pending_reconnect() {
        let wake = noop_wake();
        let mut login = new_login();
        login.retry.set(Duration::from_secs(5));
        // An empty address fails at once, so this only exercises the attempt itself.
        login.on_connect(&wake);
        assert!(!login.retry.is_set());
        assert_eq!(login.error.as_deref(), Some("Enter your server's address."));
    }

    #[test]
    fn signing_in_clears_the_quick_connect_code() {
        let mut login = new_login();
        login.quick_connect_code = Some("ABC123".into());
        login.finish(Outcome::LoggedIn(Box::new(session())));
        assert!(login.quick_connect_code.is_none());
        assert!(matches!(login.take_event(), Some(LoginEvent::LoggedIn(_))));
    }
}
