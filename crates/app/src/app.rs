//! The app: restores the saved session on launch and switches between sign-in and the signed-in
//! shell. Owns what lives longer than a session (toasts, the window placement, the desktop
//! integration) and, while signed in, the session's Services.
//!
//! The sign-in screen, waiting for an unreachable server, adding and switching accounts, signing
//! out and an expired session. Adding an account keeps the signed-in screen (and its session,
//! playback included) alive in State::parked, so *Back to your account* returns to it untouched.
//!
//! Offline mode: when the saved account's server can't be reached at launch but the account has
//! downloads, the signed-in screen opens anyway, offline (Services::offline, the shell with
//! only its Downloads), with the session the account had last time. The restore is tried again
//! on a timer (Reconnect), and once the server answers the screen is swapped for an online
//! one, after any playback ends.
//!
//! Rune's frame model maps onto this directly: `setup` receives the waker every piece of
//! background work wakes through, `poll` drains tasks, channels, deadlines and the toasts
//! (and reports whether anything visible changed), and `view` draws the current screen.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use jellyfin::Client;
use rune::{Cx, El, KeyEvent, TextEdit, Tx, Waker, col, el};

use crate::config::{Config, SavedServer, WindowGeometry};
use crate::downloads;
use crate::i18n::tr;
use crate::keys::{Action, Press, Scope};
use crate::layout;
use crate::nav::NavRequest;
use crate::services::{AppEvent, Services};
use crate::session::{Session, client_info, describe_error};
use crate::task::{Deadline, Task, Wake, noop_wake};
use crate::theme::{self, Tokens};
use crate::toasts::{Toast, ToastAction, Toasts};
use crate::views::Page;
use crate::views::login::{Login, LoginEvent, Prefill};
use crate::views::shell::Shell;
use crate::window;
use crate::{credentials, runtime};

/// Restoring fails with the request's error, or none when there's no stored token.
type Restored = Result<Session, RestoreFailed>;

pub(crate) struct RestoreFailed {
    error: Option<jellyfin::Error>,
    /// The client with the stored token, once it was built: an offline session keeps it, so its
    /// reports carry the token once the server is back.
    client: Option<Client>,
}

/// The first wait before an offline session asks the server again, doubled after each miss up
/// to RECONNECT_MAX.
const RECONNECT_FIRST: Duration = Duration::from_secs(10);
const RECONNECT_MAX: Duration = Duration::from_secs(60);

/// How long after the last placement change the window's place is saved.
const SAVE_PLACEMENT_AFTER: Duration = Duration::from_millis(500);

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

/// What Reconnect::tick found.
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

    fn tick(&mut self, wake: &Wake, device_id: &str, playing: bool) -> Option<Reconnected> {
        if self.task.is_none() && self.back.is_none() && self.due.fire(wake) {
            self.task = Some(restore_task(wake, self.saved.clone(), device_id.to_owned()));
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

pub(crate) enum Screen {
    /// Signing back in with the saved account's token, spawned when the waker arrives at setup.
    RestoringPending {
        #[allow(dead_code)]
        allow_reconnect: bool,
    },
    /// Signing back in with the saved account's token. `allow_reconnect` leaves the token in
    /// place when the server is unreachable, so sign-in can try the saved session again once it
    /// answers.
    Restoring {
        task: Task<Restored>,
        #[allow(dead_code)]
        allow_reconnect: bool,
    },
    /// No session: the sign-in form, or the saved accounts to continue as.
    SignIn(Box<Login>),
    SignedIn(Box<SignedIn>),
}

pub(crate) struct SignedIn {
    pub(crate) services: Services,
    pub(crate) shell: Shell,
    /// Offline: asking the server again until it answers.
    reconnect: Option<Reconnect>,
}

/// The app state Rune owns for the window's life.
pub struct State {
    /// Wakes the UI from any thread; tasks, channels and deadlines hold clones of it.
    wake: Wake,
    device_id: String,
    /// The current account: signed in, being restored, or the one sign-in is for.
    saved: Option<SavedServer>,
    /// None only while a screen is swapped for another.
    screen: Option<Screen>,
    /// The signed-in session kept while another account is being added, to go back to. It keeps
    /// running (playback, the websocket) while the sign-in form is up.
    parked: Option<Box<SignedIn>>,
    /// Nav requests pages and buttons queued for the shell to apply at the next poll.
    pub nav: Vec<NavRequest>,
    /// The popup menu currently open, if any (widgets::popup): one at a time, app-wide.
    pub(crate) overlay_menu: Option<crate::widgets::popup::MenuState>,
    /// rune-kit overlays (selects, menus, dialogs) mounted by this frame's views; drained
    /// into the kit root at the end of `view` (see `widgets::kit`).
    kit_layer: std::cell::RefCell<Vec<rune::El>>,
    /// The kit select currently open (widgets::select), by its key: while it is some, key
    /// capture stands aside so Rune's modal routing reaches the listbox (see on_key_capture).
    pub(crate) kit_select_open: Option<String>,
    /// A kit dialog was mounted by this frame's views (views::dialogs::mount_dialog):
    /// while set, key capture stands aside for Escape only, so Rune's modal dismissal
    /// reaches the dialog instead of the shell's Back (see on_key_capture). Reset at
    /// the start of every view.
    pub(crate) kit_dialog_open: std::cell::Cell<bool>,
    toasts: Toasts,
    /// A toast button's press, carried out at the next poll.
    pending_toast_action: Option<ToastAction>,
    /// The config as last loaded: appearance reads from it, Settings' saves replace it.
    config: Config,
    /// The zoom in effect: the view applies it every frame, so two zoom keys in one frame step
    /// from the level the first one set.
    zoom: f32,
    /// The window's last reported placement, waiting out its debounce before it's saved.
    pending_placement: Option<(WindowGeometry, bool)>,
    placement_deadline: Deadline,
    /// The fullscreen state the app last asked for (remote ToggleFullscreen flips from it, as
    /// the window's own state only updates next frame).
    fullscreen: Option<bool>,
    /// The face the restoring screen's mascot wears this launch (rolled once, kept).
    restoring_face: crate::widgets::mascot::Face,
    /// The `TABBYFIN_KEYS` script being played (debug builds).
    #[cfg(debug_assertions)]
    debug_keys: Option<crate::debug::KeyScript>,
    /// The `TABBYFIN_ROUTE` start still to apply (debug builds).
    #[cfg(debug_assertions)]
    debug_start: Option<crate::debug::Start>,
    /// A `TABBYFIN_ROUTE=play:…` item being fetched (debug builds).
    #[cfg(debug_assertions)]
    debug_play: Option<(
        Task<jellyfin::Result<jellyfin::models::BaseItemDto>>,
        crate::playback::PlayOptions,
    )>,
    /// The main window's native handle, reported by Rune's on_window hook into this slot.
    hwnd_slot: Arc<Mutex<Option<usize>>>,
    /// The display kept awake, the system's media controls and the window's title while
    /// something plays (desktop/). Not on Android, which has its own.
    #[cfg(not(target_os = "android"))]
    desktop: Option<crate::desktop::Desktop>,
}

impl State {
    pub fn new(config: Config, hwnd_slot: Arc<Mutex<Option<usize>>>) -> Self {
        let screen = match &config.server {
            Some(_) => Screen::RestoringPending { allow_reconnect: true },
            None => Screen::SignIn(Box::new(Login::new(
                config.device_id.clone(),
                config.accounts.clone(),
                false,
                None,
            ))),
        };
        Self {
            wake: noop_wake(),
            device_id: config.device_id.clone(),
            saved: config.server.clone(),
            screen: Some(screen),
            parked: None,
            nav: Vec::new(),
            overlay_menu: None,
            kit_layer: std::cell::RefCell::new(Vec::new()),
            kit_select_open: None,
            kit_dialog_open: std::cell::Cell::new(false),
            toasts: Toasts::default(),
            pending_toast_action: None,
            zoom: theme::zoom(&config),
            config,
            pending_placement: None,
            placement_deadline: Deadline::default(),
            fullscreen: None,
            #[cfg(debug_assertions)]
            debug_keys: crate::debug::KeyScript::from_env(),
            #[cfg(debug_assertions)]
            debug_start: crate::debug::Start::from_env(),
            #[cfg(debug_assertions)]
            debug_play: None,
            restoring_face: if uuid::Uuid::new_v4().as_u128().is_multiple_of(2) {
                crate::widgets::mascot::Face::Evil
            } else {
                crate::widgets::mascot::Face::Cute
            },
            hwnd_slot,
            #[cfg(not(target_os = "android"))]
            desktop: None,
        }
    }

    // -- shared reads for views ---------------------------------------------------------

    /// The theme tokens for the window's current appearance.
    pub fn tokens(&self, cx: &Cx<State>) -> Tokens {
        Tokens::of(cx.system_dark())
    }

    /// The text size factor in effect: the setting's, or the system's.
    pub fn text_scale(&self, cx: &Cx<State>) -> f32 {
        theme::text_scale(self.config.text_size, cx.system_text_scale())
    }

    /// Whether animations run: the config's choice, and not the system's reduced motion.
    pub fn animations(&self, cx: &Cx<State>) -> bool {
        theme::animations(&self.config) && !cx.system_reduced_motion()
    }

    /// The layout size class for this window.
    pub fn layout_size(&self, cx: &Cx<State>) -> layout::Size {
        layout::of_width(cx.window_size().0, cx.touch_controls())
    }

    /// The signed-in session's services. Panics on any other screen: views that need them
    /// only draw while signed in.
    /// The kit overlay layer this frame's views mount into (see the field).
    #[allow(dead_code)] // until the select/menu migrations mount into it
    pub(crate) fn kit_layer(&self) -> std::cell::RefMut<'_, Vec<rune::El>> {
        self.kit_layer.borrow_mut()
    }

    /// The config as last loaded.
    pub(crate) fn config(&self) -> &Config {
        &self.config
    }

    pub fn services(&self) -> &Services {
        &self.signed_in().services
    }

    /// The signed-in session's services, for a handler to act on them (play a card, hover
    /// prefetch). Panics on any other screen, like services().
    pub(crate) fn services_mut(&mut self) -> &mut Services {
        &mut self.signed_in_mut().services
    }

    pub fn signed_in(&self) -> &SignedIn {
        match self.screen.as_ref() {
            Some(Screen::SignedIn(signed_in)) => signed_in,
            _ => panic!("services outside the signed-in screen"),
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn signed_in_mut_opt(&mut self) -> Option<&mut SignedIn> {
        match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => Some(signed_in),
            _ => None,
        }
    }

    pub(crate) fn signed_in_mut(&mut self) -> &mut SignedIn {
        match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => signed_in,
            _ => panic!("services outside the signed-in screen"),
        }
    }

    /// The sign-in form, for its handlers.
    pub fn login_mut(&mut self) -> &mut Login {
        match self.screen.as_mut() {
            Some(Screen::SignIn(login)) => login,
            _ => panic!("login outside the sign-in screen"),
        }
    }

    /// The top bar's search field, for its on_edit handler.
    pub fn shell_search_mut(&mut self) -> &mut TextEdit {
        &mut self.signed_in_mut().shell.search
    }

    /// The top page and the services, split for a handler to act on both.
    pub fn top_page_mut(&mut self) -> Option<(&mut dyn crate::views::Page, &mut Services, &mut Vec<NavRequest>)> {
        let Self { screen, nav, .. } = self;
        let Screen::SignedIn(signed_in) = screen.as_mut()? else {
            return None;
        };
        let SignedIn { services, shell, .. } = signed_in.as_mut();
        let page = shell.top_mut()?;
        Some((page, services, nav))
    }

    // -- toasts --------------------------------------------------------------------------

    pub fn toast_hovered(&mut self, id: u64, hovered: bool) {
        self.toasts.set_hovered(id, hovered);
    }

    pub fn toast_close(&mut self, id: u64) {
        self.toasts.dismiss(id);
    }

    /// A toast's action button: remember the action for the next poll, and start leaving.
    pub fn toast_press(&mut self, id: u64) {
        if let Some(action) = self.toasts.action_of(id) {
            self.pending_toast_action = Some(action);
        }
        self.toasts.dismiss(id);
    }

    // -- appearance ----------------------------------------------------------------------

    /// Reloads the config and applies its appearance and language (Settings saved a change).
    fn apply_appearance(&mut self, tx: &mut Tx) {
        self.config = Config::load();
        crate::i18n::apply(crate::i18n::resolve(self.config.language));
        tx.set_color_scheme(theme::color_scheme(&self.config));
        self.zoom = theme::zoom(&self.config);
    }
}

/// Rune's setup hook: the waker arrives here. Starts the restore the state was created
/// pending (its task needs the waker to wake the UI on completion) and the desktop
/// integration, whose OS callbacks wake through it too.
pub fn setup(s: &mut State, waker: Waker) {
    s.wake = waker.clone();
    #[cfg(not(target_os = "android"))]
    {
        s.desktop = Some(crate::desktop::Desktop::new(&waker));
    }
    if matches!(s.screen, Some(Screen::RestoringPending { .. }))
        && let Some(saved) = s.saved.clone()
    {
        s.restore(saved, true);
    }
}

/// Rune's placement hook: remember the window's place, debounced by the poll hook's deadline.
pub fn on_placement(s: &mut State, placement: rune::WindowPlacement, _tx: &mut Tx) -> bool {
    if let Some(saved) = window::remember(&placement) {
        s.pending_placement = Some(saved);
        s.placement_deadline.set(SAVE_PLACEMENT_AFTER);
    }
    true
}

impl State {
    /// The base state for a poll: the wake clone everything below shares.
    pub(crate) fn wake(&self) -> Wake {
        self.wake.clone()
    }

    /// One poll pass, in the old logic's order: placement save, restore result, the screen's
    /// own work (services, login form, shell), the desktop integration, reconnect, the parked
    /// session, service events, toast actions and toasts. Returns whether anything visible
    /// changed, which is when Rune commits a new frame.
    fn tick(&mut self, tx: &mut Tx) -> bool {
        let wake = self.wake();
        let mut changed = false;

        if let Some(menu) = &mut self.overlay_menu {
            menu.tick();
        }

        if self.pending_placement.is_some() && self.placement_deadline.fire(&wake) {
            let (geometry, maximized) = self.pending_placement.take().expect("pending checked above");
            let mut config = Config::load();
            config.window_bounds = Some(geometry);
            config.window_maximized = maximized;
            if let Err(err) = config.save() {
                tracing::warn!("couldn't save the window placement: {err}");
            }
            changed = true;
        }

        // A finished restore swaps the screen for the sign-in form or the shell.
        let restored = match self.screen.as_mut() {
            Some(Screen::Restoring { task, allow_reconnect }) => task.poll().map(|result| (result, *allow_reconnect)),
            _ => None,
        };
        if let Some((result, allow_reconnect)) = restored {
            self.finish_restore(result, allow_reconnect);
            changed = true;
        }
        if matches!(
            self.screen,
            Some(Screen::Restoring { .. } | Screen::RestoringPending { .. })
        ) {
            // The restoring mascot animates while the restore runs.
            tx.wake_after(Duration::from_millis(16));
            changed = true;
        }

        #[cfg(debug_assertions)]
        {
            if let Some(script) = &mut self.debug_keys {
                if let Some(press) = script.take_due() {
                    press.send(tx);
                    changed = true;
                }
                if let Some(due) = script.next_due() {
                    tx.wake_after(due.saturating_duration_since(std::time::Instant::now()));
                }
            }
            if matches!(self.screen, Some(Screen::SignedIn(_))) {
                changed |= self.debug_tick();
            }
        }

        // The screen's own work: services and shell while signed in, the form's tasks at
        // sign-in. A login event changes the screen, so it is handled apart, below.
        let login_event = match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => {
                signed_in.services.tick(&wake);
                changed = true;
                None
            }
            Some(Screen::SignIn(login)) => {
                let event = login.tick(&wake);
                // The mascot animates and a busy button spins on the sign-in screen:
                // keep frames coming at the animation step.
                tx.wake_after(Duration::from_millis(16));
                changed = true;
                event
            }
            _ => None,
        };
        if let Some(event) = login_event {
            self.on_login_event(event);
            changed = true;
        }

        // A keyboard-opened shell menu queued by capture (which has no &mut State to open
        // it with) opens now, before anything draws.
        {
            let pending = match &mut self.screen {
                Some(Screen::SignedIn(signed_in)) => signed_in.shell.take_pending_menu(),
                _ => None,
            };
            if let Some(pending) = pending {
                self.open_menu(
                    pending.anchor,
                    pending.entries,
                    pending.opened,
                    pending.options,
                    pending.point,
                    pending.pick,
                );
            }
        }

        // The shell's page poll (its tasks), with the services and nav split out.
        {
            let Self { screen, nav, .. } = self;
            if let Some(Screen::SignedIn(signed_in)) = screen.as_mut() {
                let SignedIn { services, shell, .. } = signed_in.as_mut();
                changed |= shell.poll(services, nav, tx);
            }
        }

        // The item page's keyboard-opened *More* menu, queued in its shared state by the
        // key path (which has no app state): opened now, before anything draws.
        {
            let pending = match &mut self.screen {
                Some(Screen::SignedIn(signed_in)) => signed_in
                    .shell
                    .top_mut()
                    .and_then(|page| page.as_item_mut())
                    .and_then(|item| item.take_more_menu()),
                _ => None,
            };
            if let Some((opened, shared, add_slot, media_slot)) = pending {
                crate::views::item::open_more_menu(self, &shared, &add_slot, &media_slot, opened);
                changed = true;
            }
        }

        // What the OS is told about playback, and what it asks (media keys), follow the
        // signed-in session, whatever screen is up.
        #[cfg(target_os = "android")]
        if let Some(signed_in) = self.signed_in_mut_opt() {
            crate::android::set_casting(signed_in.services.is_casting());
            let steps = crate::android::take_volume_steps();
            if steps != 0 {
                signed_in.services.cast_volume_step(steps);
            }
        }

        #[cfg(not(target_os = "android"))]
        {
            if let Some(hwnd) = self.hwnd_slot.lock().ok().and_then(|mut slot| slot.take())
                && let Some(desktop) = &mut self.desktop
            {
                desktop.set_hwnd(hwnd);
            }
            let Self { screen, desktop, .. } = self;
            match (screen.as_mut(), desktop.as_mut()) {
                (Some(Screen::SignedIn(signed_in)), Some(desktop)) => {
                    desktop.update(tx, Some(&mut signed_in.services));
                }
                (_, Some(desktop)) => desktop.update(tx, None),
                _ => {}
            }
        }

        changed |= self.tick_reconnect(&wake);

        // The parked session keeps running while the sign-in form is up. Its toasts still go
        // up; its screen-changing events have nothing to act on and are dropped (a fullscreen
        // request is about the window at that moment, not one to replay later); the rest wait
        // queued for the shell.
        if self.parked.is_some() {
            let Self { parked, toasts, .. } = self;
            if let Some(parked) = parked.as_mut() {
                parked.services.tick(&wake);
                let mut kept = Vec::new();
                for event in std::mem::take(&mut parked.services.events) {
                    match event {
                        AppEvent::Toast(toast) => toasts.push(toast),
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
        }

        changed |= self.handle_events(tx);

        if let Some(action) = self.pending_toast_action.take() {
            changed = true;
            match action {
                ToastAction::OpenUrl(url) => {
                    if let Err(err) = tx.open_url(&url) {
                        tracing::warn!("couldn't open {url}: {err}");
                    }
                }
                ToastAction::RestoreResume {
                    item_id,
                    name,
                    position,
                } => {
                    if matches!(self.screen, Some(Screen::SignedIn(_))) {
                        self.signed_in_mut().services.restore_resume(item_id, name, position);
                    }
                }
            }
        }

        let animated = theme::animations(&self.config);
        if let Some(due) = self.toasts.tick(animated) {
            tx.wake_after(due);
        }
        changed |= !self.toasts.is_empty();

        changed
    }

    /// The restore result, in the shell or to sign-in with what went wrong.
    fn finish_restore(&mut self, result: Restored, allow_reconnect: bool) {
        match result {
            Ok(session) => {
                tracing::info!(user = %session.user.name, "restored session");
                self.remember(&session);
                self.show_signed_in(session, true);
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
                    self.show_signed_in(session, false);
                    if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                        signed_in.reconnect = Some(Reconnect::new(saved));
                    }
                    return;
                }
                let prefill = self.saved.as_ref().map(|saved| Prefill {
                    url: saved.url.clone(),
                    username: saved.username.clone(),
                    error: err.as_ref().map(describe_error),
                    resume_saved_session: allow_reconnect && unreachable,
                });
                self.show_login(prefill);
            }
        }
    }

    /// Signs back in with the stored token, falling back to sign-in if it has gone missing,
    /// been revoked, or the server is down.
    fn restore(&mut self, saved: SavedServer, allow_reconnect: bool) {
        self.saved = Some(saved.clone());
        let wake = self.wake();
        self.screen = Some(Screen::Restoring {
            task: restore_task(&wake, saved, self.device_id.clone()),
            allow_reconnect,
        });
    }

    /// The sign-in screen, listing the saved accounts. With a parked session (adding an
    /// account), it can be cancelled back to it.
    fn show_login(&mut self, prefill: Option<Prefill>) {
        let accounts = Config::load().accounts;
        let can_cancel = self.parked.is_some();
        let login = Login::new(self.device_id.clone(), accounts, can_cancel, prefill);
        self.screen = Some(Screen::SignIn(Box::new(login)));
    }

    /// Test harness only: a signed-in state built as `show_signed_in` builds it (services
    /// and shell over `session`), without a restore round-trip through the credential store.
    /// The services and shell hold the noop wake `State::new` starts with; the runtime's
    /// setup hook replaces the state's own wake, and the harness steps frames by hand, so
    /// work they spawned is still polled each frame.
    #[cfg(test)]
    pub(crate) fn for_test_signed_in(
        session: Session,
        config: Config,
        hwnd_slot: Arc<Mutex<Option<usize>>>,
        online: bool,
    ) -> Self {
        let mut state = Self::new(config, hwnd_slot);
        let wake = noop_wake();
        let services = if online {
            Services::new(session, &wake)
        } else {
            Services::offline(session, &wake)
        };
        let shell = Shell::new(online, &wake, services.session.client.clone());
        state.screen = Some(Screen::SignedIn(Box::new(SignedIn {
            services,
            shell,
            reconnect: None,
        })));
        state
    }

    /// Test harness only: whether the signed-in screen is up.
    #[cfg(test)]
    pub(crate) fn screen_is_signed_in(&self) -> bool {
        matches!(self.screen, Some(Screen::SignedIn(_)))
    }

    /// Test harness only: whether the sign-in form is up.
    #[cfg(test)]
    pub(crate) fn screen_is_sign_in(&self) -> bool {
        matches!(self.screen, Some(Screen::SignIn(_)))
    }

    /// Test harness only: whether the restoring screen is up.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn screen_is_restoring(&self) -> bool {
        matches!(
            self.screen,
            Some(Screen::Restoring { .. } | Screen::RestoringPending { .. })
        )
    }

    fn show_signed_in(&mut self, session: Session, online: bool) {
        let wake = self.wake();
        let services = if online {
            Services::new(session, &wake)
        } else {
            Services::offline(session, &wake)
        };
        let shell = Shell::new(online, &wake, services.session.client.clone());
        self.screen = Some(Screen::SignedIn(Box::new(SignedIn {
            services,
            shell,
            reconnect: None,
        })));
    }

    /// An offline session's restore: back online once it answers (the offline screen goes, its
    /// page stack with it), or to sign-in when the server no longer takes the token.
    fn tick_reconnect(&mut self, wake: &Wake) -> bool {
        let outcome = {
            let Self { screen, device_id, .. } = self;
            match screen.as_mut() {
                Some(Screen::SignedIn(signed_in)) => {
                    let playing = signed_in.services.playback.is_active();
                    signed_in
                        .reconnect
                        .as_mut()
                        .and_then(|reconnect| reconnect.tick(wake, device_id, playing))
                }
                _ => None,
            }
        };
        match outcome {
            None => false,
            Some(Reconnected::Online(session)) => {
                tracing::info!(user = %session.user.name, "the server is back; going online");
                if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                    signed_in.services.end();
                }
                self.remember(&session);
                self.show_signed_in(*session, true);
                self.toasts.push(Toast::success(tr!("shell-back-online")));
                true
            }
            Some(Reconnected::Expired) => {
                self.session_expired();
                true
            }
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
        // Re-read the file so settings changed elsewhere aren't overwritten.
        let mut config = Config::load();
        config.use_account(saved.clone());
        // The sign-ins' own file first: it's what a settings file that gets reset can't lose,
        // so it must be written even when the settings write fails.
        if let Err(err) = config.save_sign_ins() {
            tracing::error!("failed to save sign-ins: {err:#}");
        }
        if let Err(err) = config.save() {
            tracing::error!("failed to save config: {err:#}");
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
    fn sign_out(&mut self) {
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
            self.show_login(None);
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
        self.show_login(prefill);
    }

    /// Deletes an account's token and drops it from the saved accounts. A token that's still
    /// stored is revoked on the server too (best effort).
    fn forget_account(&mut self, account: &SavedServer) {
        let key = account.credential_account();
        let mut config = Config::load();
        config.forget_account(&key);
        // Both files: a settings file that's lost its way mustn't bring the account back, and
        // the sign-ins' own file is what carries the removal to the next launch.
        if let Err(err) = config.save_sign_ins() {
            tracing::error!("failed to save sign-ins: {err:#}");
        }
        if let Err(err) = config.save() {
            tracing::error!("failed to save config: {err:#}");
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
        runtime::detach(async move {
            let token = tokio::task::spawn_blocking(move || {
                let token = credentials::load(&key);
                credentials::delete(&key);
                token
            })
            .await
            .ok()
            .flatten();
            let Some(token) = token else { return };
            if let Ok(client) = Client::new(&url, client_info(&device_id))
                && let Err(err) = client.with_token(token).logout().await
            {
                tracing::debug!("couldn't revoke a forgotten account's token: {err}");
            }
        });
    }

    /// The server rejected the session's token: back to sign-in for the same account.
    fn session_expired(&mut self) {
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
        self.show_login(prefill);
    }

    /// Deletes the current account's stored token (off the UI thread: the keychain blocks),
    /// keeping the account in the list for signing in again.
    fn forget_token(&self) {
        if let Some(saved) = &self.saved {
            let account = saved.credential_account();
            runtime::detach(async move {
                let _ = tokio::task::spawn_blocking(move || credentials::delete(&account)).await;
            });
        }
    }

    /// Signs in to another server or user, keeping this session to come back to.
    fn add_account(&mut self) {
        match self.screen.take() {
            Some(Screen::SignedIn(signed_in)) => {
                tracing::info!("adding an account");
                self.parked = Some(signed_in);
                self.show_login(None);
            }
            other => self.screen = other,
        }
    }

    /// Back to the session that was signed in before "Add account".
    fn unpark(&mut self) {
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
    }

    /// Ends the current session (and a parked one) and signs in to account with its saved token.
    fn switch_account(&mut self, account: SavedServer) {
        tracing::info!(account = %account.label(), "switching account");
        self.end_session();
        self.screen = None;
        self.restore(account, false);
    }

    fn parked_matches(&self, account: &SavedServer) -> bool {
        self.parked
            .as_ref()
            .is_some_and(|parked| parked.services.session.account_key() == account.credential_account())
    }

    fn on_logged_in(&mut self, session: Session) {
        tracing::info!(user = %session.user.name, "signed in");
        if self.parked.is_some() {
            self.end_session();
        }
        if let Some(token) = session.client.token().map(str::to_owned) {
            let account = session.account_key();
            runtime::detach(async move {
                match tokio::task::spawn_blocking(move || credentials::store(&account, &token)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => tracing::error!("failed to store access token: {err:#}"),
                    Err(err) => tracing::error!("failed to store access token: {err}"),
                }
            });
        }
        self.remember(&session);
        self.show_signed_in(session, true);
    }

    fn on_login_event(&mut self, event: LoginEvent) {
        match event {
            LoginEvent::LoggedIn(session) => self.on_logged_in(*session),
            LoginEvent::ServerReachable => {
                if let Some(saved) = self.saved.clone() {
                    self.restore(saved, false);
                }
            }
            // The account signed in before "Add account" just goes back to that session.
            LoginEvent::UseAccount(account) if self.parked_matches(&account) => self.unpark(),
            LoginEvent::UseAccount(account) => self.switch_account(account),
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
            LoginEvent::Cancel => self.unpark(),
        }
    }

    /// Dev aids (`TABBYFIN_ROUTE`): open the asked-for page once signed in, type the search
    /// term into the search page, and play the asked-for item once fetched (waiting for a
    /// SyncPlay group when `TABBYFIN_SYNCPLAY` is set, as the old shell did).
    #[cfg(debug_assertions)]
    fn debug_tick(&mut self) -> bool {
        use crate::debug::Start;

        let mut changed = false;
        if let Some(start) = self.debug_start.take() {
            changed = true;
            match start {
                Start::Open(route) => {
                    tracing::info!("TABBYFIN_ROUTE: opening {route:?}");
                    self.nav.push(NavRequest::Push(route));
                }
                Start::Search(term) => {
                    tracing::info!("TABBYFIN_ROUTE: typing {term:?} into the search field");
                    self.nav.push(NavRequest::Push(crate::nav::Route::Search));
                    let State { screen, nav, .. } = self;
                    if let Some(Screen::SignedIn(signed_in)) = screen.as_mut() {
                        signed_in.shell.apply_nav(nav);
                        let SignedIn { services, shell, .. } = signed_in.as_mut();
                        let focused = shell.top_mut().is_some_and(|page| {
                            page.set_search_term(&term, services);
                            page.focus_search_field(services)
                        });
                        if !focused {
                            shell.keyboard_in_bar = true;
                            shell.search = rune::TextEdit::new(term);
                            shell.search.focused = true;
                        }
                    }
                }
                Start::Play {
                    id,
                    audio,
                    subtitle,
                    source,
                } => {
                    let options = crate::playback::PlayOptions {
                        audio_stream_index: audio,
                        subtitle: match subtitle {
                            Some(-1) => crate::playback::SubtitleChoice::Off,
                            Some(index) => crate::playback::SubtitleChoice::Stream(index),
                            None => crate::playback::SubtitleChoice::Auto,
                        },
                        media_source_id: source,
                        ..Default::default()
                    };
                    let client = self.signed_in().services.session.client.clone();
                    let wake = self.wake();
                    let fetch_id = id.clone();
                    self.debug_play = Some((
                        Task::spawn(&wake, async move { client.item(&fetch_id, &[]).await }),
                        options,
                    ));
                    self.nav.push(NavRequest::Push(crate::nav::Route::Item {
                        id,
                        name: "Item".to_owned(),
                    }));
                }
            }
        }
        if std::env::var_os("TABBYFIN_SYNCPLAY").is_some() && !self.signed_in().services.in_group() {
            return changed;
        }
        let result = self.debug_play.as_mut().and_then(|(item, _)| item.poll());
        if let Some(result) = result {
            let (_, options) = self.debug_play.take().expect("polled above");
            changed = true;
            match result {
                Ok(item) => {
                    let start = item
                        .user_data
                        .as_ref()
                        .map(|d| d.playback_position_ticks)
                        .filter(|t| t.0 > 0);
                    self.signed_in_mut()
                        .services
                        .play(&item, crate::playback::PlayOptions { start, ..options });
                }
                Err(err) => tracing::error!("TABBYFIN_ROUTE: couldn't load the item to play: {err}"),
            }
        }
        changed
    }

    /// What signed-in code asked the app to do, drained after the services ticked.
    fn handle_events(&mut self, tx: &mut Tx) -> bool {
        let events = match self.screen.as_mut() {
            Some(Screen::SignedIn(signed_in)) => std::mem::take(&mut signed_in.services.events),
            _ => return false,
        };
        if events.is_empty() {
            return false;
        }
        for event in events {
            match event {
                AppEvent::Toast(toast) => self.toasts.push(toast),
                AppEvent::AppearanceChanged => self.apply_appearance(tx),
                AppEvent::PlaybackStarted => {
                    if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                        signed_in.shell.player_started();
                    }
                }
                AppEvent::PlaybackEnded | AppEvent::LeavePlayer => {
                    if let Some(Screen::SignedIn(signed_in)) = self.screen.as_mut() {
                        signed_in.shell.player_ended();
                    }
                }
                // Remote control's ToggleFullscreen: flip from the state last asked for,
                // since the window's own only updates next frame.
                AppEvent::ToggleFullscreen => {
                    let now = self.fullscreen.unwrap_or(false);
                    self.fullscreen = Some(!now);
                    tx.set_full_screen(!now);
                }
                // The screen changes; what's left of this frame's events would belong to the
                // session that just ended.
                AppEvent::SessionExpired => {
                    self.session_expired();
                    break;
                }
                AppEvent::SignOut => {
                    self.sign_out();
                    break;
                }
                AppEvent::AddAccount => {
                    self.add_account();
                    break;
                }
                AppEvent::SwitchAccount(account) => {
                    self.switch_account(account);
                    break;
                }
            }
        }
        true
    }
}

/// Rune's close hook: save the window's place, stop the desktop integration, and end
/// what the sessions are doing on the server (their stops report once) before quitting.
pub fn on_close(s: &mut State, _tx: &mut Tx) {
    if let Some((geometry, maximized)) = s.pending_placement.take() {
        let mut config = Config::load();
        config.window_bounds = Some(geometry);
        config.window_maximized = maximized;
        if let Err(err) = config.save() {
            tracing::warn!("couldn't save the window placement: {err}");
        }
    }
    #[cfg(not(target_os = "android"))]
    if let Some(desktop) = &mut s.desktop {
        desktop.shut_down();
    }
    let State { screen, parked, .. } = s;
    let current = match screen.as_mut() {
        Some(Screen::SignedIn(signed_in)) => Some(&mut signed_in.services),
        _ => None,
    };
    let parked = parked.as_mut().map(|parked| &mut parked.services);
    Services::shut_down(current.into_iter().chain(parked));
}

/// Rune's poll hook: one pass over the state (see State::tick).
pub fn poll(s: &mut State, _time: f64, tx: &mut Tx) -> bool {
    s.tick(tx)
}

/// Rune's key-capture hook: the app's own keys (the zoom) always, then — while no widget owns
/// the keyboard (a field focused, a dialog/menu/popup open) — the signed-in page's and the
/// shell's bound keys, then the page's letter jump. Everything else falls through to Rune's
/// focus handling, which is what cursor-less pages (Settings) want.
pub fn on_key_capture(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let press = Press::from_event(event);
    if let Some(action) = press.action(Scope::App) {
        match action {
            Action::ZoomIn => s.zoom = theme::step_zoom(s.zoom, 1),
            Action::ZoomOut => s.zoom = theme::step_zoom(s.zoom, -1),
            Action::ResetZoom => s.zoom = theme::reset_zoom(s.zoom),
            _ => {}
        }
        return true;
    }
    // An open kit select's listbox owns the keyboard through Rune's modal routing (arrows,
    // Enter, Escape): capture must not take those keys for the page or shell behind it (the
    // zoom keys above already had their turn).
    if s.kit_select_open.is_some() {
        return false;
    }
    // An open kit dialog owns Escape through Rune's modal dismissal (its on_close
    // clears the dialog's slot): every other key still comes here, so the page's
    // overlay_key keeps feeding the dialog's field, arrows and Enter. Without this
    // the Escape would fall through to the shell's Back and pop the page under it.
    if s.kit_dialog_open.get() && press.key == rune::Key::Escape {
        return false;
    }
    // A live kit popup menu owns the keyboard through Rune's modal routing instead
    // (arrows/Enter/Escape, focus return to its trigger): capture stands aside like
    // the kit select's above, except Ctrl/Cmd+F, which keeps its old meaning of
    // closing the menu and falling through to open the search box. `kit_live` is the
    // open-time migration decision confirmed by the last view, so a migrated menu on
    // the touch sheet path (hand-drawn) still gets the old branch below.
    if s.overlay_menu.as_ref().is_some_and(|menu| menu.kit_live()) {
        if press.action(Scope::Shell) == Some(Action::OpenSearch) {
            s.close_menu();
        } else {
            return false;
        }
    }
    // An open popup menu gets its keys first, like egui's modal layer did: filtering
    // hands text keys back to its field, everything else is the menu's.
    if s.overlay_menu.is_some() {
        let filtering = s.overlay_menu.as_ref().is_some_and(|menu| menu.filtering());
        let outcome = s.overlay_menu.as_mut().expect("checked above").on_key(&press);
        match outcome {
            crate::widgets::popup::MenuOutcome::Handled => return true,
            crate::widgets::popup::MenuOutcome::Close => {
                s.close_menu();
                return true;
            }
            crate::widgets::popup::MenuOutcome::Pick(index) => {
                s.menu_pick(index);
                return true;
            }
            crate::widgets::popup::MenuOutcome::Search => s.close_menu(),
            crate::widgets::popup::MenuOutcome::None => return !filtering,
        }
    }
    let State { screen, nav, .. } = s;
    let Some(Screen::SignedIn(signed_in)) = screen.as_mut() else {
        return false;
    };
    let SignedIn { services, shell, .. } = signed_in.as_mut();
    if shell.is_player() {
        return shell.capture_key(services, nav, &press, tx);
    }
    // The shell's own modal keys (dialog, panels) before the focus gate: capture_key
    // returns false for keys a field owns, and swallows only modal panel/dialog keys.
    if shell.capture_key(services, nav, &press, tx) {
        return true;
    }
    if shell.overlay_open() || shell.text_focused() {
        return false;
    }
    if shell.shell_key(nav, &press) {
        return true;
    }
    shell.on_text(services, nav, tx, &press)
}

/// Rune's view for the window: applies zoom and the reduced-motion choice, draws the current
/// screen in the safe area, and layers the toasts over it.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    #[cfg(target_os = "android")]
    crate::android::set_light_system_bars(!cx.system_dark());
    cx.zoom(s.zoom);
    let animated = s.animations(cx);
    cx.reduced_motion(!animated);
    // Dialogs mounted by the content below set this (see the field); Escape reads it.
    s.kit_dialog_open.set(false);
    let content = match s.screen.as_ref() {
        Some(Screen::SignedIn(signed_in)) => signed_in.shell.view(s, cx),
        Some(Screen::SignIn(login)) => login.view(s, cx),
        Some(Screen::Restoring { .. } | Screen::RestoringPending { .. }) | None => restoring_view(s, cx),
    };
    // The host's insets (Android's Rune host reports the system bars and cutout as the safe
    // area, and the soft keyboard separately): the screens lay out inside them, while the
    // backdrop under everything still fills the window. Zero on the desktop.
    let [top, right, bottom, left] = cx.safe_area();
    let bottom = bottom.max(cx.keyboard_inset());
    let content = el()
        .key("safe-area")
        .w_full()
        .h_full()
        .pt(top)
        .pr(right)
        .pb(bottom)
        .pl(left)
        .child(content);
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    // The kit toast region pins itself to the bottom-right corner of the root.
    let toasts = s.toasts.view(&tokens, scale, animated);
    let menu_layer = match &s.overlay_menu {
        Some(menu) => crate::widgets::popup::view(menu, s, cx),
        None => el().key("menu-layer-none"),
    };
    let body = el()
        .key("root")
        .w_full()
        .h_full()
        .gradient(tokens.backdrop_top, tokens.backdrop_bottom)
        .child(content)
        .child(toasts)
        .child(menu_layer);
    rune_kit::root(body, std::mem::take(&mut *s.kit_layer.borrow_mut()))
}

/// The restoring screen: the mascot in the sign-in backdrop and glow, as the form will look,
/// so a launch that does need the form doesn't flash.
fn restoring_view(s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let animated = s.animations(cx);
    col()
        .key("restoring")
        .w_full()
        .h_full()
        .gradient(tokens.backdrop_top, tokens.backdrop_bottom)
        .center()
        .child(crate::widgets::mascot::show(
            s.restoring_face,
            crate::widgets::mascot::PAGE * 1.6667,
            animated,
            1.0,
        ))
}

/// Signs back in with the stored token: reads it from the keychain, then checks it with the
/// server, which also says who it belongs to.
fn restore_task(wake: &Wake, saved: SavedServer, device_id: String) -> Task<Restored> {
    Task::spawn(wake, async move {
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
