//! The app: restores the saved session on launch and switches between sign-in and the signed-in
//! shell. Owns what lives longer than a session (toasts, the keys taken from egui) and, while
//! signed in, the session's [`Services`].
//!
//! The sign-in screen, waiting for an unreachable server, adding and switching accounts, signing
//! out and an expired session. Adding an account keeps the signed-in screen (and its session,
//! playback included) alive in [`App::parked`], so *Back to your account* returns to it
//! untouched.
//!
//! Offline mode: when the saved account's server can't be reached at launch but the account has
//! downloads, the signed-in screen opens anyway, offline ([`Services::offline`], the shell with
//! only its Downloads), with the session the account had last time. The restore is tried again
//! on a timer ([`Reconnect`]), and once the server answers the screen is swapped for an online
//! one, after any playback ends.

use std::time::Duration;

use jellyfin::Client;

use crate::config::{Config, SavedServer};
use crate::downloads;
use crate::i18n::tr;
use crate::keys::{self, Press};
use crate::services::{AppEvent, Services};
use crate::session::{Session, client_info, describe_error};
use crate::task::{Deadline, Task};
use crate::toasts::{Toast, ToastAction, Toasts};
use crate::views::PageCx;
use crate::views::login::{Login, LoginEvent, Prefill};
use crate::views::shell::Shell;
use crate::widgets::{self, video};
use crate::{credentials, runtime, smooth_scroll, theme, window};

/// The mascot's size while the saved session is restored.
const RESTORING_MASCOT: f32 = 160.;
/// How far the glow behind the restoring screen's mascot reaches, as the sign-in form's does.
const RESTORING_GLOW: f32 = 360.;

/// Restoring fails with the request's error, or none when there's no stored token.
type Restored = Result<Session, RestoreFailed>;

struct RestoreFailed {
    error: Option<jellyfin::Error>,
    /// The client with the stored token, once it was built: an offline session keeps it, so its
    /// reports carry the token once the server is back.
    client: Option<Client>,
}

/// The first wait before an offline session asks the server again, doubled after each miss up
/// to [`RECONNECT_MAX`].
const RECONNECT_FIRST: Duration = Duration::from_secs(10);
const RECONNECT_MAX: Duration = Duration::from_secs(60);

/// An offline session's way back: the saved account's restore, tried again on a timer.
struct Reconnect {
    saved: SavedServer,
    due: Deadline,
    task: Option<Task<Restored>>,
    wait: Duration,
    /// The server answered while something played: the online session waits for it to end, as
    /// swapping the screen would stop it.
    back: Option<Session>,
}

/// What [`Reconnect::tick`] found.
enum Reconnected {
    Online(Box<Session>),
    /// The server is back but no longer takes the token.
    Expired,
}

impl Reconnect {
    fn new(saved: SavedServer) -> Self {
        let mut due = Deadline::default();
        due.set(RECONNECT_FIRST);
        Self {
            saved,
            due,
            task: None,
            wait: RECONNECT_FIRST,
            back: None,
        }
    }

    fn tick(&mut self, ctx: &egui::Context, device_id: &str, playing: bool) -> Option<Reconnected> {
        if self.task.is_none() && self.back.is_none() && self.due.fire(ctx) {
            self.task = Some(restore(ctx, self.saved.clone(), device_id.to_owned()));
        }
        if let Some(result) = self.task.as_mut().and_then(Task::poll) {
            self.task = None;
            match result {
                Ok(session) => self.back = Some(session),
                Err(failed) if matches!(failed.error, Some(jellyfin::Error::Unauthorized)) => {
                    return Some(Reconnected::Expired);
                }
                Err(_) => {
                    self.wait = (self.wait * 2).min(RECONNECT_MAX);
                    self.due.set(self.wait);
                }
            }
        }
        if playing {
            return None;
        }
        self.back.take().map(|session| Reconnected::Online(Box::new(session)))
    }
}

enum Screen {
    /// Signing back in with the saved account's token. `allow_reconnect` leaves the token in
    /// place when the server is unreachable, so sign-in can try the saved session again once it
    /// answers.
    Restoring {
        task: Task<Restored>,
        allow_reconnect: bool,
    },
    /// No session: the sign-in form, or the saved accounts to continue as.
    SignIn(Box<Login>),
    SignedIn(Box<SignedIn>),
}

struct SignedIn {
    services: Services,
    shell: Shell,
    /// Offline: asking the server again until it answers.
    reconnect: Option<Reconnect>,
}

pub struct App {
    device_id: String,
    /// The current account: signed in, being restored, or the one sign-in is for.
    saved: Option<SavedServer>,
    /// `None` only while a screen is swapped for another.
    screen: Option<Screen>,
    /// The signed-in session kept while another account is being added, to go back to. It keeps
    /// running (playback, the websocket) while the sign-in form is up.
    parked: Option<Box<SignedIn>>,
    toasts: Toasts,
    /// Keys `raw_input_hook` took from egui for the app (`keys.rs`), routed in the next `ui`.
    keys: Vec<Press>,
    placement: window::Placement,
    /// The zoom in effect, as the app asked for it: `ctx.zoom_factor` only changes at the start
    /// of the next pass, so two zoom keys in one frame would otherwise both step from the same
    /// level.
    zoom: f32,
    /// The desktop's colour scheme (Linux), while the theme follows the system. Dropping it
    /// stops following.
    system_theme: Option<theme::SystemTheme>,
    /// Whether the window had the focus last frame: the system text size is read again when it
    /// gets the focus back, since no desktop tells the app it changed.
    focused: bool,
    /// That read, while it runs.
    text_size_check: Option<Task<f32>>,
    /// The display kept awake, the system's media controls and the window's title while
    /// something plays (`desktop/`). Not on Android, which has its own.
    #[cfg(not(target_os = "android"))]
    desktop: crate::desktop::Desktop,
    #[cfg(debug_assertions)]
    debug_keys: Option<crate::debug::KeyScript>,
    /// Whether the pass before the current one ran [`Self::ui`] (eframe also runs logic-only
    /// passes, for a window the compositor won't show). `TABBYFIN_KEYS` only presses keys in
    /// passes that draw, so a script's presses aren't handed to a pass that can't act on them.
    #[cfg(debug_assertions)]
    drew_last_pass: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, config: Config, placement: window::Placement) -> Self {
        let ctx = &cc.egui_ctx;
        if let Some(render_state) = &cc.wgpu_render_state {
            let adapter = render_state.adapter.get_info();
            let import = egui_wgpu::wgpu::Features::VULKAN_EXTERNAL_MEMORY_FD;
            tracing::info!(
                backend = ?adapter.backend,
                adapter = %adapter.name,
                vulkan_memory_import = render_state.device.features().contains(import),
                "graphics"
            );
        }
        egui_material_icons::initialize(ctx);
        let screen = match &config.server {
            Some(saved) => Screen::Restoring {
                task: restore(ctx, saved.clone(), config.device_id.clone()),
                allow_reconnect: true,
            },
            None => Screen::SignIn(Box::new(Login::new(
                ctx,
                config.device_id.clone(),
                config.accounts.clone(),
                false,
                None,
            ))),
        };
        let mut app = Self {
            placement,
            system_theme: None,
            device_id: config.device_id.clone(),
            saved: config.server.clone(),
            screen: Some(screen),
            parked: None,
            toasts: Toasts::default(),
            keys: Vec::new(),
            zoom: 1.,
            // The window opens with the focus, and `apply_appearance` starts the first read of
            // the system's text size, so the first focused frame isn't a reason for another.
            focused: true,
            text_size_check: None,
            #[cfg(not(target_os = "android"))]
            desktop: crate::desktop::Desktop::new(ctx),
            #[cfg(debug_assertions)]
            debug_keys: crate::debug::KeyScript::from_env(),
            #[cfg(debug_assertions)]
            drew_last_pass: false,
        };
        app.apply_appearance(ctx, &config);
        app
    }

    /// Applies the config's appearance and language, at launch and after Settings saved a
    /// change (`AppEvent::AppearanceChanged`): starts or stops following the desktop's colour scheme
    /// (Linux, while the theme preference is the system's), and reads the system's text size
    /// the first time a setting follows it.
    fn apply_appearance(&mut self, ctx: &egui::Context, config: &Config) {
        crate::i18n::apply(crate::i18n::resolve(config.language));
        theme::apply(ctx, config);
        self.zoom = theme::zoom(config);
        if theme::follows_the_desktop(config) {
            // `theme::apply` stood light in for the desktop's scheme; put back the one the
            // portal already said, since a running watch only speaks up on a change.
            self.system_theme
                .get_or_insert_with(|| theme::SystemTheme::start(ctx))
                .reapply(ctx);
        } else {
            self.system_theme = None;
        }
        if config.text_size.is_none() && self.text_size_check.is_none() && !theme::system_text_scale_read() {
            self.text_size_check = Some(theme::refresh_system_text_scale(ctx));
        }
    }

    /// The restore finished: into the shell, or to sign-in with what went wrong.
    fn finish_restore(&mut self, ctx: &egui::Context, frame: &eframe::Frame, result: Restored, allow_reconnect: bool) {
        match result {
            Ok(session) => {
                tracing::info!(user = %session.user.name, "restored session");
                self.remember(&session);
                self.show_signed_in(ctx, frame, session);
            }
            Err(RestoreFailed { error: err, client }) => {
                if let Some(err) = &err {
                    tracing::warn!("couldn't restore session: {err}");
                }
                let unauthorized = matches!(&err, Some(jellyfin::Error::Unauthorized));
                if unauthorized {
                    self.forget_token();
                }
                let unreachable = matches!(&err, Some(jellyfin::Error::Http(_) | jellyfin::Error::ServerStarting));
                if allow_reconnect
                    && unreachable
                    && let (Some(client), Some(saved)) = (client, self.saved.clone())
                    && let Some(session) = offline_session(client, &saved)
                {
                    tracing::info!(user = %session.user.name, "server unreachable; opening the downloads offline");
                    self.screen = Some(Screen::SignedIn(Box::new(signed_in(ctx, frame, session, false))));
                    if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                        signed_in.reconnect = Some(Reconnect::new(saved));
                    }
                    ctx.request_repaint();
                    return;
                }
                let prefill = self.saved.as_ref().map(|saved| Prefill {
                    url: saved.url.clone(),
                    username: saved.username.clone(),
                    error: err.as_ref().map(describe_error),
                    resume_saved_session: allow_reconnect && unreachable,
                });
                self.show_login(ctx, prefill);
            }
        }
    }

    /// Signs back in with the stored token. Falls back to the sign-in screen, pre-filled with
    /// the saved server and username, if the token is missing, revoked or the server is down.
    /// With `allow_reconnect`, an unreachable server leaves the token in place and the sign-in
    /// screen tries the saved session again once the server answers.
    fn restore(&mut self, ctx: &egui::Context, saved: SavedServer, allow_reconnect: bool) {
        self.saved = Some(saved.clone());
        self.screen = Some(Screen::Restoring {
            task: restore(ctx, saved, self.device_id.clone()),
            allow_reconnect,
        });
        ctx.request_repaint();
    }

    /// The sign-in screen, listing the saved accounts. With a parked session (adding an
    /// account), it can be cancelled back to it.
    fn show_login(&mut self, ctx: &egui::Context, prefill: Option<Prefill>) {
        let accounts = Config::load().accounts;
        let can_cancel = self.parked.is_some();
        let login = Login::new(ctx, self.device_id.clone(), accounts, can_cancel, prefill);
        self.screen = Some(Screen::SignIn(Box::new(login)));
        ctx.request_repaint();
    }

    fn show_signed_in(&mut self, ctx: &egui::Context, frame: &eframe::Frame, session: Session) {
        self.screen = Some(Screen::SignedIn(Box::new(signed_in(ctx, frame, session, true))));
        ctx.request_repaint();
    }

    /// An offline session's restore: back online once it answers (the offline screen goes, its
    /// page stack with it), or to sign-in when the server no longer takes the token.
    fn tick_reconnect(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let outcome = match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => {
                let playing = signed_in.services.playback.is_active();
                signed_in
                    .reconnect
                    .as_mut()
                    .and_then(|reconnect| reconnect.tick(ctx, &self.device_id, playing))
            }
            _ => None,
        };
        match outcome {
            None => {}
            Some(Reconnected::Online(session)) => {
                tracing::info!(user = %session.user.name, "the server is back; going online");
                if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                    signed_in.services.end();
                }
                self.remember(&session);
                self.show_signed_in(ctx, frame, *session);
                self.toasts.push(Toast::success(tr!("shell-back-online")));
            }
            Some(Reconnected::Expired) => self.session_expired(ctx),
        }
    }

    /// Makes the session's account the current one in the config, first in the list.
    fn remember(&mut self, session: &Session) {
        let saved = SavedServer {
            url: session.client.base_url().to_string(),
            server_id: session.server.id.clone().unwrap_or_default(),
            user_id: session.user.id.clone(),
            username: session.user.name.clone(),
            server_name: session.server.server_name.clone(),
        };
        // Merge into the latest settings rather than writing back a stale copy: settings and
        // playback saves made since launch would otherwise be overwritten.
        match Config::update(|config| config.use_account(saved.clone())) {
            Ok(config) => config.store_sign_ins(),
            Err(err) => {
                tracing::warn!("failed to save config: {err:#}");
                // A settings write that fails mustn't lose the sign-in: the sign-ins' own file
                // is what carries it to the next launch.
                let mut config = Config::load();
                config.use_account(saved.clone());
                config.store_sign_ins();
            }
        }
        self.saved = Some(saved);
    }

    /// The session in the signed-in screen, if there is one.
    fn active_session(&self) -> Option<Session> {
        match self.screen.as_ref() {
            Some(Screen::SignedIn(signed_in)) => Some(signed_in.services.session.clone()),
            _ => None,
        }
    }

    /// Ends what the current session (and a parked one) is doing on the server, before another
    /// account takes over. Dropping the screen ends the rest of it.
    fn end_session(&mut self) {
        if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
            signed_in.services.end();
        }
        if let Some(parked) = &mut self.parked {
            parked.services.end();
        }
        self.parked = None;
    }

    /// Signs the current account out for good: revokes its token and drops it from the saved
    /// accounts. The sign-in screen then lists the others.
    fn sign_out(&mut self, ctx: &egui::Context) {
        let Some(session) = self.active_session() else {
            return;
        };
        if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
            signed_in.services.end();
        }
        // Revoke the token server-side; nothing to do if that fails, we forget it either way.
        let client = session.client.clone();
        runtime::detach(async move {
            if let Err(err) = client.logout().await {
                tracing::warn!("logout request failed: {err}");
            }
        });
        let Some(saved) = self.saved.take() else {
            self.show_login(ctx, None);
            return;
        };
        self.forget_account(&saved);
        // With no other account, offer the same server and user again.
        let prefill = Config::load().accounts.is_empty().then(|| Prefill {
            url: saved.url.clone(),
            username: saved.username.clone(),
            error: None,
            resume_saved_session: false,
        });
        self.show_login(ctx, prefill);
    }

    /// Deletes an account's token and drops it from the saved accounts. A token that's still
    /// stored is revoked on the server too (best effort).
    fn forget_account(&mut self, account: &SavedServer) {
        let key = account.credential_account();
        // Merge into the latest settings so forgetting an account doesn't overwrite settings or
        // playback choices saved since launch.
        match Config::update(|config| config.forget_account(&key)) {
            Ok(config) => config.store_sign_ins(),
            Err(err) => {
                tracing::warn!("failed to save config: {err:#}");
                // A settings write that fails mustn't bring the account back: the sign-ins' own
                // file is what carries the removal to the next launch.
                let mut config = Config::load();
                config.forget_account(&key);
                config.store_sign_ins();
            }
        }
        if self
            .saved
            .as_ref()
            .is_some_and(|saved| saved.credential_account() == key)
        {
            // Nothing is signed in as it any more; a stale `saved` would prefill a dead account.
            self.saved = None;
        }
        let (url, device_id) = (account.url.clone(), self.device_id.clone());
        // Load and delete in the ordered credential queue, so a sign-in still storing its token
        // finishes first and can't leave a token behind after the account is gone.
        credentials::take_and_delete_ordered(key, move |token| {
            let Some(token) = token else { return };
            runtime::detach(async move {
                if let Ok(client) = Client::new(&url, client_info(&device_id))
                    && let Err(err) = client.with_token(token).logout().await
                {
                    tracing::debug!("couldn't revoke a forgotten account's token: {err}");
                }
            });
        });
    }

    /// The server rejected the session's token: back to sign-in for the same account.
    fn session_expired(&mut self, ctx: &egui::Context) {
        if !matches!(self.screen, Some(Screen::SignedIn(_))) {
            return;
        }
        tracing::warn!("session expired");
        if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
            signed_in.services.end();
        }
        self.forget_token();
        let prefill = self.saved.as_ref().map(|saved| Prefill {
            url: saved.url.clone(),
            username: saved.username.clone(),
            error: Some(describe_error(&jellyfin::Error::Unauthorized)),
            resume_saved_session: false,
        });
        self.show_login(ctx, prefill);
    }

    /// Deletes the current account's stored token through the ordered credential queue, off
    /// the UI thread: the keychain blocks, and a pending sign-in store must not land afterwards.
    fn forget_token(&self) {
        if let Some(saved) = &self.saved {
            credentials::delete_ordered(saved.credential_account());
        }
    }

    /// Signs in to another server or user, keeping this session to come back to.
    fn add_account(&mut self, ctx: &egui::Context) {
        match self.screen.take() {
            Some(Screen::SignedIn(signed_in)) => {
                tracing::info!("adding an account");
                self.parked = Some(signed_in);
                self.show_login(ctx, None);
            }
            other => self.screen = other,
        }
    }

    /// Back to the session that was signed in before "Add account".
    fn unpark(&mut self, ctx: &egui::Context) {
        let Some(parked) = self.parked.take() else {
            return;
        };
        tracing::info!(user = %parked.services.session.user.name, "back to the signed-in account");
        let key = parked.services.session.account_key();
        self.saved = Config::load()
            .accounts
            .into_iter()
            .find(|account| account.credential_account() == key);
        self.screen = Some(Screen::SignedIn(parked));
        ctx.request_repaint();
    }

    /// Ends the current session (and a parked one) and signs in to `account` with its saved
    /// token.
    fn switch_account(&mut self, ctx: &egui::Context, account: SavedServer) {
        tracing::info!(account = %account.label(), "switching account");
        self.end_session();
        self.screen = None;
        self.restore(ctx, account, false);
    }

    fn parked_matches(&self, account: &SavedServer) -> bool {
        self.parked
            .as_ref()
            .is_some_and(|parked| parked.services.session.account_key() == account.credential_account())
    }

    fn on_logged_in(&mut self, ctx: &egui::Context, frame: &eframe::Frame, session: Session) {
        tracing::info!(user = %session.user.name, "signed in");
        if self.parked.is_some() {
            self.end_session();
        }
        if let Some(token) = session.client.token().map(str::to_owned) {
            // Queued in order with later deletes, and flushed by `Config::flush_stores` on close.
            credentials::store_ordered(session.account_key(), token);
        }
        self.remember(&session);
        self.show_signed_in(ctx, frame, session);
    }

    fn on_login_event(&mut self, ctx: &egui::Context, frame: &eframe::Frame, event: LoginEvent) {
        match event {
            LoginEvent::LoggedIn(session) => self.on_logged_in(ctx, frame, *session),
            LoginEvent::ServerReachable => {
                if let Some(saved) = self.saved.clone() {
                    self.restore(ctx, saved, false);
                }
            }
            // The account signed in before "Add account" just goes back to that session.
            LoginEvent::UseAccount(account) if self.parked_matches(&account) => self.unpark(ctx),
            LoginEvent::UseAccount(account) => self.switch_account(ctx, account),
            LoginEvent::ForgetAccount(account) => {
                let was_current = self
                    .saved
                    .as_ref()
                    .is_some_and(|saved| saved.credential_account() == account.credential_account());
                self.forget_account(&account);
                if was_current && let Some(Screen::SignIn(login)) = self.screen.as_mut() {
                    login.stop_resuming();
                }
                // Removing the account waiting behind the form leaves nothing to go back to:
                // end its session and drop it, and stop offering *Back to your account*.
                if self.parked_matches(&account) {
                    if let Some(parked) = self.parked.as_mut() {
                        parked.services.end();
                    }
                    self.parked = None;
                    if let Some(Screen::SignIn(login)) = self.screen.as_mut() {
                        login.set_can_cancel(false);
                    }
                }
                let accounts = Config::load().accounts;
                if let Some(Screen::SignIn(login)) = self.screen.as_mut() {
                    login.set_accounts(accounts);
                }
            }
            LoginEvent::Cancel => self.unpark(ctx),
        }
    }

    /// The scopes whose keys the app takes from egui this frame (`keys.rs`). The app's own keys
    /// work on every screen; the shell's and its pages' only while signed in.
    fn key_scopes(&self, ctx: &egui::Context) -> Vec<keys::Scope> {
        match self.screen.as_ref() {
            Some(Screen::SignedIn(signed_in)) => signed_in
                .shell
                .scopes(ctx)
                .into_iter()
                .chain([keys::Scope::App])
                .collect(),
            Some(Screen::Restoring { .. } | Screen::SignIn(_)) | None => vec![keys::Scope::App],
        }
    }

    /// What signed-in code asked the app to do this frame, after the shell drew.
    fn handle_events(&mut self, ctx: &egui::Context) {
        let events = match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => std::mem::take(&mut signed_in.services.events),
            _ => return,
        };
        // The window's fullscreen state only updates next frame, so two toggles in one frame
        // would both read the old state; later toggles flip what the earlier ones asked for.
        let mut fullscreen = None;
        for event in events {
            match event {
                AppEvent::Toast(toast) => self.toasts.push(toast),
                AppEvent::AppearanceChanged => self.apply_appearance(ctx, &Config::load()),
                AppEvent::PlaybackStarted => {
                    if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                        signed_in.shell.player_started(ctx);
                    }
                }
                AppEvent::PlaybackEnded | AppEvent::LeavePlayer => {
                    if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                        signed_in.shell.player_ended(ctx);
                    }
                }
                // Remote control's ToggleFullscreen: the window is the app's, and this runs for
                // the signed-in session only; a parked session's request is dropped in
                // `App::logic` like its other screen-changing events.
                AppEvent::ToggleFullscreen => {
                    let now =
                        fullscreen.unwrap_or_else(|| ctx.input(|input| input.viewport().fullscreen).unwrap_or(false));
                    fullscreen = Some(!now);
                    tracing::debug!(fullscreen = !now, "remote fullscreen");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!now));
                }
                // The screen changes; what's left of this frame's events would belong to the
                // session that just ended.
                AppEvent::SessionExpired => {
                    self.session_expired(ctx);
                    break;
                }
                AppEvent::SignOut => {
                    self.sign_out(ctx);
                    break;
                }
                AppEvent::AddAccount => {
                    self.add_account(ctx);
                    break;
                }
                AppEvent::SwitchAccount(account) => {
                    self.switch_account(ctx, account);
                    break;
                }
            }
        }
    }
}

/// Signs back in with the stored token: reads it from the keychain, then checks it with the
/// server, which also says who it belongs to.
fn restore(ctx: &egui::Context, saved: SavedServer, device_id: String) -> Task<Restored> {
    Task::spawn(ctx, async move {
        let account = saved.credential_account();
        let token = tokio::task::spawn_blocking(move || credentials::load(&account))
            .await
            .ok()
            .flatten();
        let Some(token) = token else {
            return Err(RestoreFailed {
                error: None,
                client: None,
            });
        };
        let client = Client::new(&saved.url, client_info(&device_id))
            .map_err(|err| RestoreFailed {
                error: Some(err),
                client: None,
            })?
            .with_token(token);
        let failed = |err| RestoreFailed {
            error: Some(err),
            client: Some(client.clone()),
        };
        let server = client.public_info().await.map_err(failed)?;
        let user = client.current_user().await.map_err(failed)?;
        Ok(Session { client, user, server })
    })
}

/// The session `saved` had when it was last online, for opening its downloads without the
/// server: only when there are downloads to open.
fn offline_session(client: Client, saved: &SavedServer) -> Option<Session> {
    let account = saved.credential_account();
    if !downloads::has_downloads(&account) {
        return None;
    }
    let (user, server) = downloads::saved_session(&account)?;
    Some(Session { client, user, server })
}

/// The signed-in screen for `session`: online, or offline with only its downloads.
fn signed_in(ctx: &egui::Context, frame: &eframe::Frame, session: Session, online: bool) -> SignedIn {
    let mut services = if online {
        Services::new(session, ctx)
    } else {
        Services::offline(session, ctx)
    };
    services
        .playback
        .set_video_import(video::import(frame.wgpu_render_state()));
    let mut nav = Vec::new();
    let shell = Shell::new(&mut PageCx {
        ctx,
        services: &mut services,
        nav: &mut nav,
        render_state: frame.wgpu_render_state(),
    });
    SignedIn {
        services,
        shell,
        reconnect: None,
    }
}

impl eframe::App for App {
    /// Clear on Android, where the video plays in a surface under the window's (docs/android.md);
    /// every screen paints its own backdrop over the rest.
    #[cfg(target_os = "android")]
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        #[cfg(target_os = "android")]
        crate::android::raw_input(ctx, raw_input);
        // egui eases a wheel step over frames whatever the animations setting says, so with
        // animations off the step is handed to its frame at once (`smooth_scroll.rs`).
        if !theme::animations(ctx) {
            let options = ctx.options(|options| options.input_options);
            let height = raw_input
                .screen_rect
                .map_or_else(|| ctx.content_rect().height(), |rect| rect.height());
            smooth_scroll::instant_wheel(raw_input, &options, height);
        }
        // A press injected into a pass that doesn't run `ui` (eframe's logic-only passes, for a
        // window the compositor won't show) lands in no frame of its own: eframe hands that
        // input to the next pass, so the presses bunch up and lose the script's timing. They
        // wait here until a pass after a drawing one takes them, one per pass; `logic` asks for
        // the next pass meanwhile.
        #[cfg(debug_assertions)]
        if self.drew_last_pass
            && let Some(press) = self.debug_keys.as_mut().and_then(crate::debug::KeyScript::take_due)
        {
            press.inject(raw_input);
        }
        let scopes = self.key_scopes(ctx);
        self.keys.extend(keys::take(ctx, raw_input, &scopes));
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        let drew_last_pass = std::mem::replace(&mut self.drew_last_pass, false);
        self.placement.tick(ctx);
        self.zoom = ctx.zoom_factor();
        // The appearance belongs to the app, so it's followed on every screen.
        if let Some(system_theme) = &mut self.system_theme {
            system_theme.tick(ctx);
        }
        self.follow_system_text_size(ctx);

        // A finished restore swaps the screen for the sign-in form or the shell. This runs
        // here, not in `ui`, because eframe only calls `ui` while the window is visible.
        let restored = match self.screen.as_mut() {
            Some(Screen::Restoring { task, allow_reconnect }) => task.poll().map(|result| (result, *allow_reconnect)),
            _ => None,
        };
        if let Some((result, allow_reconnect)) = restored {
            self.finish_restore(ctx, frame, result, allow_reconnect);
        }

        match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => signed_in.services.tick(ctx),
            Some(Screen::SignIn(login)) => login.tick(ctx),
            Some(Screen::Restoring { .. }) | None => {}
        }
        // What the OS is told about playback, and what it asks (media keys), follow the
        // signed-in session, whatever screen is up.
        #[cfg(not(target_os = "android"))]
        {
            let services = match self.screen.as_mut() {
                Some(Screen::SignedIn(signed_in)) => Some(&mut signed_in.services),
                _ => None,
            };
            self.desktop.update(ctx, frame, services);
        }
        // The volume keys the phone's activity took for the TV while casting arrive as steps
        // (`android.rs`): it answers the key before this frame, so they wait for it.
        #[cfg(target_os = "android")]
        self.android_cast_volume();
        self.tick_reconnect(ctx, frame);

        // The form's requests finish here too, so an approval or a returning server signs in
        // even with the window hidden.
        if let Some(event) = match self.screen.as_mut() {
            Some(Screen::SignIn(login)) => login.take_event(),
            _ => None,
        } {
            self.on_login_event(ctx, frame, event);
        }

        if let Some(parked) = &mut self.parked {
            parked.services.tick(ctx);
            // The parked screen isn't drawn. Its toasts still go up, its screen-changing
            // events have nothing to act on and are dropped, and everything else waits in the
            // queue for the shell, which handles it after *Back to your account*. Event kinds
            // added later default to kept.
            let mut kept = Vec::new();
            for event in std::mem::take(&mut parked.services.events) {
                // The catch-all is unreachable today on purpose: an event kind added later
                // must stay queued for the shell rather than be dropped here.
                #[allow(unreachable_patterns)]
                match event {
                    AppEvent::Toast(toast) => self.toasts.push(toast),
                    // A fullscreen request is about the window at that moment, not one to
                    // replay later: it would leave the window fullscreen over whatever is up.
                    AppEvent::SessionExpired
                    | AppEvent::SignOut
                    | AppEvent::SwitchAccount(_)
                    | AppEvent::AddAccount
                    | AppEvent::ToggleFullscreen => {}
                    other => kept.push(other),
                }
            }
            parked.services.events = kept;
        }

        #[cfg(debug_assertions)]
        if let Some(due) = self.debug_keys.as_ref().and_then(crate::debug::KeyScript::next_due) {
            let now = std::time::Instant::now();
            match drew_last_pass {
                // Its turn came in a pass that didn't draw: the next one that does takes it.
                false => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
                true => ctx.request_repaint_after(due.saturating_duration_since(now)),
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        {
            self.drew_last_pass = true;
        }
        let ctx = ui.ctx().clone();
        let taken = std::mem::take(&mut self.keys);
        let keys = self.app_keys(&ctx, taken);
        // Screens lay out in the safe area: on Android, clear of the system bars, cutouts and the
        // soft keyboard; elsewhere the whole window. Backdrops still fill the window. The player
        // is the exception: its picture and scrims cover the whole window, and only its controls
        // keep to the safe area.
        let player = matches!(&self.screen, Some(Screen::SignedIn(signed_in)) if signed_in.shell.shows_player());
        let area = if player {
            ctx.viewport_rect()
        } else {
            ctx.content_rect()
        };
        let safe = egui::UiBuilder::new().max_rect(area);
        ui.scope_builder(safe, |ui| {
            match self.screen.as_mut() {
                Some(Screen::SignedIn(signed_in)) => {
                    let SignedIn { services, shell, .. } = signed_in.as_mut();
                    let mut nav = Vec::new();
                    let mut cx = PageCx {
                        ctx: &ctx,
                        services,
                        nav: &mut nav,
                        render_state: frame.wgpu_render_state(),
                    };
                    shell.show(ui, keys, &mut cx);
                }
                Some(Screen::SignIn(login)) => {
                    // Frameless: the form paints the cozy backdrop over the whole window.
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| login.show(ui, &ctx));
                }
                Some(Screen::Restoring { .. }) | None => {
                    // The mascot in the sign-in screen's backdrop and glow, so a launch that does
                    // need the form doesn't flash.
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                        let tokens = theme::tokens_of(ui);
                        widgets::backdrop::fill_window(ui, tokens);
                        widgets::backdrop::glow(ui.painter(), ui.max_rect().center(), RESTORING_GLOW, tokens);
                        ui.scope_builder(
                            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Center)),
                            |ui| {
                                ui.add_space(((ui.available_height() - RESTORING_MASCOT) * 0.5).max(0.));
                                widgets::mascot::loader(ui, RESTORING_MASCOT);
                            },
                        );
                    });
                }
            }
        });
        #[cfg(target_os = "android")]
        {
            // Back closes what's open or goes back where there's somewhere to go; otherwise
            // Android puts the app in the background.
            let goes_back = keys::egui_wants_keys(&ctx)
                || matches!(&self.screen, Some(Screen::SignedIn(signed_in)) if signed_in.shell.handles_back());
            // While casting, the volume keys are the TV's, which the activity takes before egui
            // sees anything.
            let casting = matches!(&self.screen, Some(Screen::SignedIn(signed_in)) if signed_in.services.is_casting());
            crate::android::after_frame(&ctx, goes_back, casting);
        }
        self.handle_events(&ctx);
        if let Some(action) = self.toasts.show(&ctx) {
            match action {
                ToastAction::OpenUrl(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
                ToastAction::RestoreResume {
                    item_id,
                    name,
                    position,
                } => {
                    if let Some(Screen::SignedIn(signed_in)) = &mut self.screen {
                        signed_in.services.restore_resume(item_id, name, position);
                    }
                }
            }
        }
    }

    fn on_exit(&mut self) {
        let pending_placement = self.placement.take_pending();
        // Settle stores already queued so shutdown's fresh loads see them.
        Config::flush_stores();
        #[cfg(not(target_os = "android"))]
        self.desktop.shut_down();
        // Ending a session drops its services, which stops playback in the background; quitting
        // has to wait for that, for the signed-in session and a parked one alike.
        let current = match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => Some(&mut signed_in.services),
            _ => None,
        };
        let parked = self.parked.as_mut().map(|parked| &mut parked.services);
        Services::shut_down(current.into_iter().chain(parked));
        // Shutdown saves playback preferences in the background; let them land before the final
        // placement save, which merges with the fresh file so it preserves them.
        Config::flush_stores();
        if let Some((geometry, maximized)) = pending_placement {
            // Synchronous: the process ends right after this hook.
            if let Err(err) = Config::update_save(|config| {
                config.window_bounds = Some(geometry);
                config.window_maximized = maximized;
            }) {
                tracing::warn!("couldn't save the window placement: {err}");
            }
        }
    }
}

impl App {
    /// The volume keys Android took for the TV while casting (`android.rs`): a step a press,
    /// applied as the player's own volume keys move the TV's volume. The activity has to answer
    /// the key at once, so the steps wait for this frame.
    #[cfg(target_os = "android")]
    fn android_cast_volume(&mut self) {
        let steps = crate::android::take_volume_steps();
        if steps == 0 {
            return;
        }
        if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
            signed_in.services.cast_volume_step(steps);
        }
    }

    /// Carries out the app's own keys (the zoom, which works on every screen) and hands the rest
    /// to the page and the shell.
    fn app_keys(&mut self, ctx: &egui::Context, keys: Vec<Press>) -> Vec<Press> {
        let mut zoom = self.zoom;
        let keys = keys
            .into_iter()
            .filter(|press| {
                let Some(action) = press.action(keys::Scope::App) else {
                    return true;
                };
                match action {
                    keys::Action::ZoomIn => zoom = theme::step_zoom(ctx, zoom, 1),
                    keys::Action::ZoomOut => zoom = theme::step_zoom(ctx, zoom, -1),
                    keys::Action::ResetZoom => zoom = theme::reset_zoom(ctx, zoom),
                    _ => return true,
                }
                false
            })
            .collect();
        self.zoom = zoom;
        keys
    }

    /// A text size that follows the system is read again when the window gets the focus back:
    /// no desktop tells an app its text size changed, so after changing it in the system's
    /// settings, coming back to the app applies it.
    fn follow_system_text_size(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|input| input.focused);
        if focused && !self.focused && Config::load().text_size.is_none() {
            self.text_size_check = Some(theme::refresh_system_text_scale(ctx));
        }
        self.focused = focused;
        let Some(scale) = self.text_size_check.as_mut().and_then(Task::poll) else {
            return;
        };
        self.text_size_check = None;
        if theme::note_system_text_scale(scale) {
            tracing::info!(scale, "system text size changed");
            self.apply_appearance(ctx, &Config::load());
        }
    }
}
