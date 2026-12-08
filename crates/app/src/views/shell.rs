//! The signed-in frame: the frameless top bar (back, title, search, SyncPlay, account menu)
//! over the page stack, and the player taking the whole window while something plays.
//!
//! Pages stay alive on the stack while buried, so Back keeps their state. Requests to open and
//! close pages are NavRequests on the app state, applied here in poll, before the next view.

use rune::{Cx, El, TextEdit, Tx, col, el, row, text, text_input};

use crate::app::State;
use crate::browse::Move;
use crate::keys::{Action, Press, Scope};
use crate::nav::{NavRequest, Route};
use crate::theme::SPACE;
use crate::theme::text as text_style;
use crate::views::Page;
use crate::views::player::PlayerPage;

pub struct Shell {
    pages: Vec<Box<dyn Page>>,
    /// The route each stacked page was opened for, in stack order.
    routes: Vec<Route>,
    /// The player page, shown instead of the stack while something plays.
    player: Option<Box<dyn Page>>,
    /// The keyboard is in the top bar's search field.
    pub keyboard_in_bar: bool,
    /// The top bar's search field.
    pub search: TextEdit,
}

impl Shell {
    /// The signed-in frame for a fresh session: the home page online, the downloads offline
    /// (the one page an offline session opens).
    pub fn new(online: bool) -> Self {
        let initial = if online {
            Route::Home
        } else {
            Route::Downloads
        };
        let page = crate::views::open(initial.clone());
        Self {
            pages: vec![page],
            routes: vec![initial],
            player: None,
            keyboard_in_bar: false,
            search: TextEdit::new(""),
        }
    }

    /// The scopes whose keys are active: the player's while it shows, else the top page's
    /// (or the bar-entry keys when the page has no cursor of its own).
    pub fn scope(&self) -> Scope {
        if self.is_player() {
            Scope::Player
        } else {
            self.top().and_then(|page| page.scope()).unwrap_or(Scope::BarEntry)
        }
    }

    pub fn is_player(&self) -> bool {
        self.player.is_some()
    }

    pub(crate) fn top(&self) -> Option<&(dyn Page + '_)> {
        self.pages.last().map(|page| page.as_ref())
    }

    pub(crate) fn top_mut(&mut self) -> Option<&mut (dyn Page + '_)> {
        match self.pages.last_mut() {
            Some(page) => Some(page.as_mut()),
            None => None,
        }
    }

    /// Whether a dialog, menu or popup is open over the pages: while one is, Rune's element
    /// handlers keep the keys (the app's capture stands aside except for the zoom). The full
    /// shell tracks its overlays here as they are ported.
    pub fn overlay_open(&self) -> bool {
        false
    }

    /// Whether a text field owns the keyboard: the bar's search field, or the top page's own.
    pub fn text_focused(&self) -> bool {
        self.keyboard_in_bar
            || self.search.focused
            || self.top().is_some_and(|page| page.text_focused())
    }

    /// Puts a page for route on the stack and the keyboard in the bar's search field.
    pub fn focus_search(&mut self, nav: &mut Vec<NavRequest>) {
        if !matches!(self.top_route(), Some(Route::Search)) {
            nav.push(NavRequest::Push(Route::Search));
        }
        self.keyboard_in_bar = true;
        self.search.focused = true;
        if let Some(page) = self.top_mut() {
            page.hide_cursor();
        }
    }

    fn top_route(&self) -> Option<Route> {
        self.routes.last().cloned()
    }

    /// A playback session started: the player takes the window.
    pub fn player_started(&mut self) {
        self.player = Some(Box::new(PlayerPage::new()));
    }

    /// Playback ended for good: back to the page stack.
    pub fn player_ended(&mut self) {
        self.player = None;
        self.keyboard_in_bar = false;
    }

    /// Applies the nav requests pages and buttons queued since the last frame.
    pub fn apply_nav(&mut self, nav: &mut Vec<NavRequest>) {
        let requests: Vec<NavRequest> = std::mem::take(nav);
        for request in requests {
            match request {
                NavRequest::Push(route) => {
                    let page = crate::views::open(route.clone());
                    self.pages.push(page);
                    self.routes.push(route);
                }
                NavRequest::Back => {
                    if self.pages.len() > 1 {
                        self.pages.pop();
                        self.routes.pop();
                    }
                }
                NavRequest::OpenSearch => self.focus_search(nav),
            }
        }
    }

    /// Polls the showing page (or the player) and applies queued navigation. Returns whether
    /// anything visible changed.
    pub fn poll(&mut self, services: &mut crate::services::Services, nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        self.apply_nav(nav);
        let mut changed = false;
        if let Some(player) = self.player.as_deref_mut() {
            changed |= player.poll(services, nav, tx);
        } else if let Some(page) = self.top_mut() {
            changed |= page.poll(services, nav, tx);
        }
        changed
    }

    /// A captured key the top bar doesn't own: the player's keys while it shows, else the top
    /// page's bound scope. Returns whether anything used it; the shell's own keys (Back,
    /// search) are the caller's next step. An Up the page leaves at its top edge moves into
    /// the bar, as the old shell did.
    pub fn capture_key(&mut self, services: &mut crate::services::Services, nav: &mut Vec<NavRequest>, press: &Press, tx: &mut Tx) -> bool {
        if let Some(player) = self.player.as_deref_mut() {
            return press
                .action(Scope::Player)
                .is_some_and(|action| player.on_key(action, services, nav, tx));
        }
        let Some(scope) = self.top().and_then(|page| page.scope()) else {
            return false;
        };
        let Some(action) = press.action(scope) else {
            return false;
        };
        let used = self.top_mut().is_some_and(|page| page.on_key(action, services, nav, tx));
        if used {
            return true;
        }
        // The page left it: an Up past its first row goes into the bar.
        if matches!(action, Action::Move(Move::Up)) {
            self.keyboard_in_bar = true;
            if let Some(page) = self.top_mut() {
                page.hide_cursor();
            }
            return true;
        }
        false
    }

    /// The shell's own keys after the page: Back pops (or leaves the bar), OpenSearch focuses
    /// the bar's field. Returns whether it acted.
    pub fn shell_key(&mut self, nav: &mut Vec<NavRequest>, press: &Press) -> bool {
        match press.action(Scope::Shell) {
            Some(Action::Back) => {
                if self.keyboard_in_bar {
                    self.keyboard_in_bar = false;
                    self.search.focused = false;
                    true
                } else if self.pages.len() > 1 {
                    self.pages.pop();
                    self.routes.pop();
                    true
                } else {
                    false
                }
            }
            Some(Action::OpenSearch) => {
                self.focus_search(nav);
                true
            }
            _ => false,
        }
    }

    /// Text typed with no field owning the keyboard, for the top page's letter jump.
    pub fn on_text(&mut self, services: &mut crate::services::Services, nav: &mut Vec<NavRequest>, tx: &mut Tx, press: &Press) -> bool {
        let Some(c) = press.typed_char() else {
            return false;
        };
        let text = c.to_string();
        self.top_mut().is_some_and(|page| page.on_text(&text, services, nav, tx))
    }

    /// Draws the frame: the backdrop gradient, the top bar, and the top page (or the player).
    pub fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let t = s.tokens(cx);
        let scale = s.text_scale(cx);
        if let Some(player) = &self.player {
            return col()
                .key("player-page")
                .w_full()
                .h_full()
                .fill(crate::theme::over_video::BACKDROP)
                .child(player.view(s, cx));
        }
        let title = self.top().map_or_else(|| "Tabbyfin".to_owned(), |page| page.title());
        let mut bar = row().key("topbar").w_full().h(56.0).px(SPACE.lg).gap(SPACE.md).center_y();
        if self.pages.len() > 1 {
            bar = bar.child(
                el()
                    .key("back")
                    .size(40.0, 40.0)
                    .radius(20.0)
                    .center()
                    .child(text("\u{e5c4}").font(text_style::icon_at(24.0 * scale, true)).color(t.ink))
                    .on_press(|s: &mut State| s.nav.push(NavRequest::Back)),
            );
        }
        bar = bar.child(text(title).font(text_style::style("lg", scale)).color(t.ink));
        bar = bar.child(el().grow(1.0));
        if self.keyboard_in_bar {
            bar = bar.child(
                text_input(&self.search, text_style::style("base", scale))
                    .key("bar-search")
                    .placeholder("Search", t.ink_muted)
                    .color(t.ink)
                    .w(260.0 * scale)
                    .h(40.0)
                    .px(SPACE.md)
                    .radius(t.radius_control)
                    .fill(t.inset)
                    .on_edit(|s: &mut State| s.shell_search_mut()),
            );
        } else {
            bar = bar.child(
                el()
                    .key("open-search")
                    .size(40.0, 40.0)
                    .radius(20.0)
                    .center()
                    .child(text("\u{e8b6}").font(text_style::icon_at(24.0 * scale, true)).color(t.ink))
                    .on_press(|s: &mut State| s.nav.push(NavRequest::OpenSearch)),
            );
        }
        let page_view = self.top().map_or_else(|| el(), |page| page.view(s, cx));
        col()
            .key("shell")
            .w_full()
            .h_full()
            .gradient(t.backdrop_top, t.backdrop_bottom)
            .child(bar)
            .child(el().key("page").w_full().grow(1.0).shrink().child(page_view))
    }
}
