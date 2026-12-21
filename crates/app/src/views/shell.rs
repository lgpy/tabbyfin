//! The signed-in frame: a bar and a navigation stack of pages.
//!
//! Pages stay alive while they're on the stack, so going back keeps their data and scroll
//! position.
//!
//! A desktop window (`!layout::compact`) has Spotlight's floating bar: drawn over the page, it
//! takes no room, so a page's picture runs up behind it. At the left Back (when there's a page to
//! go back to) and the app's icon, in the middle a frosted pill of tabs — Home, each of the
//! user's library views in the server's order, Favorites — and at the right Search, SyncPlay, the
//! cast button and the account. The open tab is the brand pill; none is open on Search, a person,
//! Settings or Downloads. The bar has no search box: Search is a page with a field of its own
//! (`Page::focus_search_field`), as Settings is, and Settings is in the account menu. The bar
//! slides up out of the window while the page scrolls down and comes back as it scrolls up.
//!
//! A phone in portrait (`layout::Size::Compact`) has the same look in its own frame, floating
//! over the page: a top row with the mascot (or Back) at the left and Search, SyncPlay, the cast
//! button and the account at the right, and a frosted dock at the bottom with the same tabs (the
//! open one a `brand` pill with its icon and name, the rest icon-only; libraries that don't fit
//! fold into *More*). Both slide away while the page scrolls down, the row up and the dock down;
//! the dock also goes while the soft keyboard is up. Pages keep room at their end for the dock,
//! and a page that isn't headed by a picture keeps the row's 56 at its top (`layout::bar_room`).
//!
//! The keyboard walks the desktop bar: Up past a page's first row moves into it, Left and Right
//! move along, Enter presses, Down or Esc goes back to the page with its cursor where it was. The
//! account menu and the SyncPlay panel are panels drawn and driven here: their keys are read
//! before egui's focus pass can hand them to a button or card behind them.
//!
//! The SyncPlay panel lists the server's groups to join, or the group this session is in: its
//! state, its members and the group's queue, which the keyboard can play, move, remove and
//! toggle.
//!
//! The cast button sits just right of SyncPlay once a Chromecast has been found (or while
//! casting). Its panel lists the TVs on the network, with what plays on the TV and its controls
//! on top while casting, and *Stop casting* under the list with the link that leaves the TV
//! playing; the keyboard walks it as it does the SyncPlay panel. While a cast goes on and the
//! player is closed, the now-casting bar floats over the pages, which keep room under their
//! last row for it, and brings the player back (`views::casting`).
//!
//! Search, Ctrl/Cmd+F and the Search page's own keys live in `views::search`; Settings' field
//! filters it (`Page::focus_search_field`), so the shell only asks the page on top for its field
//! and opens the results where there is none.
//!
//! While a playback session shows, [`views::player::PlayerPage`] takes the window: no bar,
//! the video and its controls filling it, and the player's keys working. Going back stops
//! playback; the player closing leaves fullscreen.

use egui::accesskit::Role;
use egui::{Align, Color32, Id, Key, Layout, Modifiers, Rect, RectAlign, Response, Sense, Ui, UiBuilder, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_ARROW_BACK, ICON_CAST, ICON_CAST_CONNECTED, ICON_CLOUD_OFF, ICON_DOWNLOAD, ICON_EXPAND_MORE, ICON_FAVORITE,
    ICON_FOLDER, ICON_GROUPS, ICON_HOME, ICON_HOME_STORAGE, ICON_LIBRARY_MUSIC, ICON_LOGOUT, ICON_MOVIE,
    ICON_PHONELINK, ICON_PLAYLIST_PLAY, ICON_REPEAT, ICON_REPEAT_ONE, ICON_SEARCH, ICON_SETTINGS, ICON_SHUFFLE,
    ICON_SWAP_HORIZ, ICON_TV, ICON_VIDEO_LIBRARY,
};
use jellyfin::models::BaseItemDto;
use jellyfin::{GroupInfo, GroupState, PlayQueue, RepeatMode, ShuffleMode};

use crate::browse::Move;
use crate::config::{Config, SavedServer};
use crate::i18n::tr;
use crate::keys::{self, Action, Press, Scope};
use crate::layout;
use crate::motion;
use crate::nav::{NavRequest, Route};
#[cfg(debug_assertions)]
use crate::playback;
use crate::services::AppEvent;
use crate::session::Session;
use crate::syncplay::SyncPlay;
use crate::task::{Deadline, Task};
use crate::theme::{self, over_video, text};
use crate::toasts::{Toast, ToastAction};
use crate::update::{self, Update};
use crate::views::casting::{self, CastEntry, GroupAction, StopCastFirst};
use crate::views::{self, Page, PageCx, dialogs, player};
use crate::widgets::avatar;
use crate::widgets::avatar_row::{self, AvatarRow};
use crate::widgets::button::{self, Focus, State};
use crate::widgets::focus::{self, Place};
use crate::widgets::list_row::{self, Handle, Handles, Leading, ListRow, ListRowResponse};
use crate::widgets::popup;
use crate::widgets::popup::PopupMenu;
use crate::widgets::round_button::RoundButton;
use crate::widgets::{backdrop, label, state, surface};

/// The size of the bar's buttons, and of the slot each takes (so the right-hand side lines up
/// whatever the icon is).
const BAR_BUTTON: f32 = 40.;
const BAR_ICON: f32 = 24.;
/// Spotlight's bar draws its glyphs a little smaller than a phone's top bar.
const BAR_GLYPH: f32 = 22.;
/// Spotlight's floating bar: 76 points tall over the page, its contents centred, 32 from the
/// window's sides.
const FLOATING_H: f32 = layout::SPOTLIGHT_BAR_H;
const FLOATING_INSET: f32 = 32.;
/// The tabs' pill over the bar's middle: 42 tall, 4 inside, and each tab's room either side of
/// its label.
const TAB_H: f32 = 42.;
const TAB_INSET: f32 = 4.;
const TAB_PAD: f32 = 16.;
/// The room between the tab pill and each cluster beside it.
const TAB_SIDE_GAP: f32 = 16.;
/// The room *More*'s caret takes after its word.
const MORE_CARET_ROOM: f32 = 18.;
/// The app icon's size in the bar.
const FLOATING_LOGO: f32 = 32.;
/// A phone's floating row: its buttons 40 across (22-point glyphs), 8 down from the window's
/// top, and the room left under them.
const PHONE_BUTTON: f32 = 40.;
const PHONE_GLYPH: f32 = 22.;
/// A phone's side margin.
const PHONE_SIDE: f32 = 16.;
/// The dock: 24 in from each side, 6 inside its ends, its tabs 48 tall on its 60, and the room
/// the open tab's icon and label take.
const PHONE_DOCK_SIDE: f32 = 24.;
const PHONE_DOCK_INSET: f32 = 6.;
const PHONE_TAB_H: f32 = 48.;
const PHONE_TAB_ICON: f32 = 24.;
const PHONE_OPEN_ICON: f32 = 44.;
const PHONE_OPEN_NAME_ROOM: f32 = 18.;
/// An icon-only tab's room: a finger's width, so a tap never lands between two.
const PHONE_TAB_W: f32 = 48.;
/// The room between the dock's tabs.
const PHONE_TAB_GAP: f32 = 4.;
const PHONE_DOCK_RADIUS: u8 = 30;
/// The account menu's width, and its id.
const ACCOUNT_MENU_W: f32 = 276.;
/// A phone's account menu, which hangs from the avatar as it always has.
const COMPACT_ACCOUNT_MENU_W: f32 = 240.;
const ACCOUNT_MENU: &str = "account_menu";
/// The account menu's rows: 40 tall with their icon and line.
const ACCOUNT_ROW_H: f32 = 40.;
/// The SyncPlay panel's width: room for its avatar rows and padding.
const SYNCPLAY_PANEL_W: f32 = 340.;
/// The SyncPlay panel's id in egui's popup memory (egui keeps the keyboard while it's open
/// only if it is in that memory, as for the account menu), and the id it lives under.
const SYNCPLAY_PANEL: &str = "syncplay_panel";
/// How tall the group's queue may grow before it scrolls: the panel hangs from the bar, so a
/// long queue would otherwise run off the bottom of the window.
const SYNCPLAY_QUEUE_H: f32 = 320.;
/// The cast panel's id in egui's popup memory.
const CAST_PANEL: &str = "cast_panel";
/// The queue's shuffle and repeat toggles and their icons.
const QUEUE_TOGGLE: f32 = 30.;
const QUEUE_ICON: f32 = 18.;

/// A choice in the SyncPlay panel, in the order it lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum MenuEntry {
    JoinGroup(String),
    NewGroup,
    ToggleShuffle,
    CycleRepeat,
    /// An entry of the group's queue, by playlist item id: Enter plays it, Delete removes it,
    /// Alt+Up and Alt+Down move it.
    QueueEntry(String),
    LeaveGroup,
}

/// The panel's keyboard highlight: the entry itself, so that a queue change can never slide it
/// onto *Leave group* or a *Join* row, and where that entry was last seen, to find its
/// neighbours when it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Highlight {
    entry: MenuEntry,
    /// The entry's index the last time the list had it.
    index: usize,
}

impl Highlight {
    /// The highlight on `index` of `entries`.
    fn at(entries: &[MenuEntry], index: usize) -> Option<Self> {
        Some(Self {
            entry: entries.get(index)?.clone(),
            index,
        })
    }
}

/// The bar's controls, in the order the keyboard walks them from the left: Back, the tabs (Home,
/// each library, Favorites), then Search, SyncPlay, the cast button and the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarItem {
    Back,
    /// The tab at this index, in the tabs' order.
    Tab(usize),
    /// The hidden libraries' tab, between the last one that fits and Favorites: it opens a menu
    /// of them.
    More,
    Search,
    SyncPlay,
    /// Only once a Chromecast has been found, or while casting.
    Cast,
    Account,
}

/// How the bar's tabs fit their pill: how many of the libraries show after Home, and whether the
/// rest collapsed into the last *More* tab before Favorites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TabFit {
    shown: usize,
    more: bool,
}

impl TabFit {
    /// Every library shows: what a bar with room for them all draws.
    fn all(libs: usize) -> Self {
        Self {
            shown: libs,
            more: false,
        }
    }
}

/// Where a bar item sits in the bar's order, `tabs` being how many tabs it has and `fit` which of
/// them show, so an item that has left the bar (Back on the first page, a tab while its library
/// is gone) steps from where it was rather than from either end.
fn bar_place(item: BarItem, tabs: usize, fit: TabFit) -> usize {
    match item {
        BarItem::Back => 0,
        BarItem::Tab(index) => 1 + index.min(tabs.saturating_sub(1)),
        // After the libraries that show, before Favorites (the tabs' last).
        BarItem::More => 1 + fit.shown,
        BarItem::Search => 1 + tabs,
        BarItem::SyncPlay => 2 + tabs,
        BarItem::Cast => 3 + tabs,
        BarItem::Account => 4 + tabs,
    }
}

/// The bar's items on a page that can go back or not, online or not, with the cast button or
/// not, and `tabs` tabs of which `fit` shows.
fn bar_items(can_go_back: bool, online: bool, cast: bool, tabs: usize, fit: TabFit) -> Vec<BarItem> {
    let mut items = Vec::new();
    if can_go_back {
        items.push(BarItem::Back);
    }
    if online && tabs > 0 {
        items.push(BarItem::Tab(0));
        // The libraries, then the ones that didn't fit behind *More*, then Favorites.
        let libs = tabs.saturating_sub(2);
        for index in 1..=fit.shown.min(libs) {
            items.push(BarItem::Tab(index));
        }
        if fit.more && fit.shown < libs {
            items.push(BarItem::More);
        }
        if tabs >= 2 {
            items.push(BarItem::Tab(tabs - 1));
        }
    }
    if online {
        items.push(BarItem::Search);
        items.push(BarItem::SyncPlay);
    }
    if online && cast {
        items.push(BarItem::Cast);
    }
    items.push(BarItem::Account);
    items
}

/// Where `item` sits among `items`: its own place, or the place of the first item to its right
/// in the bar's order when it has left the bar (Back on the first page), so a step from it
/// lands next to where it was rather than starting over.
fn bar_position(items: &[BarItem], item: BarItem, tabs: usize, fit: TabFit) -> usize {
    let target = bar_place(item, tabs, fit);
    items
        .iter()
        .position(|entry| bar_place(*entry, tabs, fit) >= target)
        .unwrap_or(items.len().saturating_sub(1))
}

/// One step along `items` from `current`: Left and Right stop at either end, and without a
/// current item this is where the keyboard enters the bar.
fn bar_step(items: &[BarItem], current: Option<BarItem>, step: i32, tabs: usize, fit: TabFit) -> Option<BarItem> {
    if items.is_empty() {
        return None;
    }
    let index = current.map_or(0, |item| bar_position(items, item, tabs, fit)) as i32;
    let last = items.len() as i32 - 1;
    items.get((index + step).clamp(0, last) as usize).copied()
}

/// Whether two routes lead to the same tab: a library's page whatever it first sorts by (a
/// *Latest* shelf's title opens it newest first), and Home or Favorites as they are.
fn same_tab(one: &Route, other: &Route) -> bool {
    match (one, other) {
        (Route::Library { id: one, .. }, Route::Library { id: other, .. }) => one == other,
        (one, other) => one == other,
    }
}

/// How long to wait before asking again for the bar's views after `failures` failures in a row:
/// half a second, doubling, at most half a minute.
fn views_retry_delay(failures: u32) -> std::time::Duration {
    let millis = 500u64.saturating_mul(1u64 << failures.saturating_sub(1).min(6));
    std::time::Duration::from_millis(millis.min(30_000))
}

/// What an account-menu entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccountAction {
    Downloads,
    Settings,
    AuthoriseDevice,
    /// The sign-in screen, which lists the saved accounts: another user, or another server.
    SwitchUser,
    /// A saved account to switch to now (a phone's menu lists them, the desktop's doesn't).
    Account(usize),
    /// Adding one: the sign-in screen, with this session parked behind it.
    AddAccount,
    SignOut,
}

/// One row of the account menu: its icon, what it says, a muted line at its end (a saved
/// account's server), and what picking it does.
struct AccountEntry {
    icon: MaterialIcon,
    label: String,
    detail: Option<String>,
    action: AccountAction,
}

pub struct Shell {
    /// Never empty: Home is at the bottom, or Downloads offline.
    stack: Vec<StackEntry>,
    /// The session is offline (`Services::online`): Downloads is the only place, with no
    /// search, SyncPlay or bottom bar. A session coming back online gets a new shell.
    online: bool,
    update_check: Option<Task<Option<Update>>>,
    /// The tab being left, fading out over the new tab's page (`go_to_tab`).
    tab_turn: Option<TabTurn>,
    /// The page that came in by a tab switch, and the side it comes from: it drifts in from
    /// there once the page it replaced has faded out, instead of rising in.
    tab_entry: Option<(u64, f32)>,
    /// The player, while a session shows: from a session's start until playback ends for good
    /// (it stays through autoplay and reconnects). Leaving it stops playback; it keeps the
    /// session's video, menus and control state.
    player: Option<player::PlayerPage>,
    /// `TABBYFIN_ROUTE=play:…`: the item being fetched, and how to play it.
    #[cfg(debug_assertions)]
    debug_play: Option<(
        Task<jellyfin::Result<jellyfin::models::BaseItemDto>>,
        playback::PlayOptions,
    )>,
    /// The user's library views, the bar's tabs after Home. Loaded when the shell opens; the tabs
    /// are just Home and Favorites until they arrive, or until a retry after a failure does.
    views: Vec<BaseItemDto>,
    views_load: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    /// The views requests that failed in a row, for the retry's backoff.
    views_failures: u32,
    /// When to ask for the views again after a failure.
    views_retry: Deadline,
    /// The bar item the keyboard is on; `None` while the page has the keyboard.
    bar_key: Option<BarItem>,
    /// The account menu's keyboard highlight, a row of [`AccountAction`]'s list; `None` when a
    /// click opened the menu, until an arrow key picks a row.
    account_highlight: Option<usize>,
    /// A phone's account menu: the saved accounts to switch to, read from the config when the
    /// menu opens (the desktop's menu offers *Switch user* instead).
    accounts: Vec<SavedServer>,
    /// The SyncPlay panel's keyboard highlight: `None` when a click opened the panel, until an
    /// arrow key picks an entry.
    syncplay_highlight: Option<Highlight>,
    /// The panel scrolls its queue to the highlighted entry next time it draws: set when the
    /// keyboard moves the highlight, so the highlighted row is on screen (a `scroll_to_me` on
    /// every frame would stop the pointer scrolling the queue itself).
    syncplay_scroll: bool,
    /// The cast panel's keyboard highlight, as the SyncPlay panel's.
    cast_highlight: Option<CastEntry>,
    /// The question before joining a SyncPlay group while casting.
    stop_cast_first: Option<StopCastFirst>,
    /// Whether the server has Quick Connect on, asked once when the shell opens: the account
    /// menu offers *Authorise a device…* only when it does. `None` while it's unknown.
    quick_connect: Option<bool>,
    quick_connect_check: Option<Task<bool>>,
    /// The *Authorise a device* dialog, while it's open.
    authorise: Option<dialogs::AuthoriseDevice>,
    /// The app icon at the start of the bar.
    logo: Option<egui::TextureHandle>,
    /// The bar that slides away while the page scrolls down: the phone's bottom bar, and
    /// Spotlight's floating bar on the desktop.
    hiding: HidingBar,
    /// The rect the page's content was given this frame, for the tests: a phone's page runs to
    /// the window's edge under the dock rather than above a strip it leaves.
    #[cfg(test)]
    page_rect: Option<Rect>,
    /// How the bar's tabs fitted its last drawing: which libraries showed, and whether the rest
    /// collapsed into *More*. The keyboard's walk of the bar follows what was drawn.
    tab_fit: Option<TabFit>,
}

/// Whether a bar that rides on the scroll is out of the way: the phone's bottom bar slides down
/// as the page scrolls down and back up as it scrolls up; Spotlight's floating bar does the same
/// upwards. Both come back at the page's top, and when another page comes up.
#[derive(Default)]
struct HidingBar {
    hidden: bool,
    /// How far the page has scrolled in one direction since it last turned, in points: positive
    /// down the page. A small jiggle doesn't move the bar.
    run: f32,
    /// The page on top the last time, by its serial.
    page: Option<u64>,
}

impl HidingBar {
    /// The scroll it takes in one direction to slide the bar away.
    const RUN: f32 = 24.;
    /// The scroll up that brings it back: any real movement, where sliding away takes a longer
    /// run down.
    const RETURN: f32 = 4.;
    /// How long it takes to slide, in seconds.
    const SLIDE: f32 = 0.2;

    /// Follows the page on top, `page`, and how it scrolled last frame. `room` is how far a page
    /// must scroll at all before the bar moves: one that would fit once the bar's room is given
    /// back would scroll back to its top and bring it up again.
    fn follow(&mut self, page: u64, scroll: Option<layout::PageScroll>, room: f32) {
        if self.page != Some(page) {
            *self = Self {
                page: Some(page),
                ..Self::default()
            };
            return;
        }
        let Some(scroll) = scroll else {
            return;
        };
        if scroll.offset <= 1. {
            self.hidden = false;
            self.run = 0.;
            return;
        }
        // At the end only a scroll down counts: the offset moving back there is the page
        // growing as the bar goes.
        if scroll.delta == 0. || (scroll.at_end && scroll.delta < 0.) {
            return;
        }
        if scroll.delta.signum() != self.run.signum() {
            self.run = 0.;
        }
        self.run += scroll.delta;
        if self.run > Self::RUN && scroll.max > room {
            self.hidden = true;
        } else if self.run < -Self::RETURN {
            self.hidden = false;
        }
    }
}

/// A page's [`StackEntry::serial`]. Counted for the whole process rather than per shell, so a
/// page never shares ids with an earlier one, not even with the last account's Home after a
/// switch.
fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Shell {
    pub fn new(cx: &mut PageCx) -> Self {
        let online = cx.services.online;
        let root = if online { Route::Home } else { Route::Downloads };
        // `mut` is for the debug build's `debug_start` below.
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut shell = Self {
            stack: vec![StackEntry {
                covered: false,
                serial: next_serial(),
                route: root.clone(),
                page: views::open(root, cx),
            }],
            online,
            update_check: Some(Task::spawn(cx.ctx, update::check())),
            player: None,
            #[cfg(debug_assertions)]
            debug_play: None,
            views: Vec::new(),
            views_load: online.then(|| {
                let client = cx.services.session.client.clone();
                Task::spawn(
                    cx.ctx,
                    async move { client.user_views().await.map(|views| views.items) },
                )
            }),
            views_failures: 0,
            views_retry: Deadline::default(),
            bar_key: None,
            account_highlight: None,
            accounts: Vec::new(),
            syncplay_highlight: None,
            syncplay_scroll: false,
            cast_highlight: None,
            stop_cast_first: None,
            quick_connect: None,
            quick_connect_check: online.then(|| {
                let client = cx.services.session.client.clone();
                Task::spawn(
                    cx.ctx,
                    async move { client.quick_connect_enabled().await.unwrap_or(false) },
                )
            }),
            authorise: None,
            logo: load_logo(cx.ctx),
            hiding: HidingBar::default(),
            #[cfg(test)]
            page_rect: None,
            tab_fit: None,
            tab_turn: None,
            tab_entry: None,
        };
        // A new session starts with no menu left over from the last one.
        egui::Popup::close_id(cx.ctx, account_menu_id());
        egui::Popup::close_id(cx.ctx, syncplay_panel_id());
        #[cfg(debug_assertions)]
        shell.debug_start(cx);
        shell
    }

    /// Whether the server has said if Quick Connect is on yet.
    #[cfg(test)]
    pub(crate) fn quick_connect_known(&self) -> bool {
        self.quick_connect.is_some()
    }

    /// Whether the player is open: it draws over the whole window, under the system bars and
    /// cutout, rather than inside the shell's safe area.
    pub(crate) fn shows_player(&self) -> bool {
        self.player.is_some()
    }

    /// Whether the bar that rides on the scroll has slid out of the window (tests).
    #[cfg(test)]
    pub(crate) fn bar_hidden(&self) -> bool {
        self.hiding.hidden
    }

    /// The rect the page's content was given this frame (tests).
    #[cfg(test)]
    pub(crate) fn page_rect(&self) -> Option<Rect> {
        self.page_rect
    }

    /// The bar item the keyboard is on, as its debug name (tests): `"Back"`, `"Tab(0)"`,
    /// `"Search"`, `"SyncPlay"`, `"Cast"` or `"Account"`.
    #[cfg(test)]
    pub(crate) fn bar_item(&self) -> Option<String> {
        self.bar_key.map(|item| format!("{item:?}"))
    }

    /// The kind of bar item the keyboard is on (tests), with no tab's index.
    #[cfg(test)]
    pub(crate) fn bar_focus(&self) -> Option<&'static str> {
        self.bar_key.map(|item| match item {
            BarItem::Back => "Back",
            BarItem::Tab(_) => "Tab",
            BarItem::More => "More",
            BarItem::Search => "Search",
            BarItem::SyncPlay => "SyncPlay",
            BarItem::Cast => "Cast",
            BarItem::Account => "Account",
        })
    }

    /// The scopes whose keys the app takes from egui (`keys.rs`): the top page's, then the
    /// shell's.
    pub fn scopes(&self, ctx: &egui::Context) -> Vec<Scope> {
        if self.player.is_some() {
            return vec![Scope::Player, Scope::Shell];
        }
        // The bar borrows the cursor's keys while it has the keyboard, whatever the page.
        if self.bar_key.is_some() {
            return vec![Scope::Browse, Scope::Shell];
        }
        match self.top().scope() {
            Some(scope) => vec![scope, Scope::Shell],
            // No cursor of its own: Up (and Shift+Tab) leaves for the bar.
            None if !layout::compact(ctx) => vec![Scope::BarEntry, Scope::Shell],
            // A phone's frame is egui's own controls, which Tab walks, as they always have.
            None => vec![Scope::Shell],
        }
    }

    /// A playback session started (`AppEvent::PlaybackStarted`): the player opens, or a new
    /// session takes over the open one. The page is kept: it follows `now_playing` and starts
    /// over what belongs to one item (`PlayerPage`'s `follow_session`), so the last session's
    /// last frame stays up while the next one loads.
    pub fn player_started(&mut self, ctx: &egui::Context) {
        self.player.get_or_insert_with(player::PlayerPage::new);
        // The player takes the window, and the bar's keyboard and menus leave with the bar. A
        // search field would otherwise keep egui's keyboard (and the player's keys) while it's
        // hidden.
        self.bar_key = None;
        self.syncplay_highlight = None;
        self.syncplay_scroll = false;
        egui::Popup::close_id(ctx, account_menu_id());
        // A popup left open while its button isn't drawn would keep egui's keyboard from the
        // player.
        egui::Popup::close_id(ctx, syncplay_panel_id());
        egui::Popup::close_id(ctx, cast_panel_id());
        self.cast_highlight = None;
        // The player takes every key: nothing else may keep egui's focus, or egui would keep
        // the keyboard (`keys.rs`) while the player's keys are needed.
        if let Some(focused) = ctx.memory(|memory| memory.focused()) {
            ctx.memory_mut(|memory| memory.surrender_focus(focused));
        }
        ctx.request_repaint();
    }

    /// Playback ended for good (`AppEvent::PlaybackEnded`): the player closes, leaving
    /// fullscreen.
    pub fn player_ended(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.player).is_some() {
            // `viewport().fullscreen` is a frame stale (a request applies at the next pass), so
            // ask for windowed unconditionally; a windowed window ignores it.
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        ctx.request_repaint();
    }

    /// Routes this frame's keys, then draws the bar and the top page, then applies the pages'
    /// navigation requests.
    pub fn show(&mut self, ui: &mut egui::Ui, keys: Vec<Press>, cx: &mut PageCx) {
        for press in keys {
            self.on_key(press, cx);
        }
        self.type_letters(cx);
        self.notify_update(cx);
        #[cfg(debug_assertions)]
        self.debug_play(cx);
        if let Some(player) = &mut self.player {
            // Clear where the player draws the video itself, under the window.
            let fill = if player.video_draws_itself() {
                egui::Color32::TRANSPARENT
            } else {
                over_video::BACKDROP
            };
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(fill))
                .show(ui, |ui| player.show(ui, cx));
        } else {
            self.poll_views(cx);
            // One backdrop under the bar and the page, as on sign-in: neither panel has a fill,
            // and a page that scrolls under the bar draws its own edge (`backdrop::scroll_edge`).
            backdrop::fill_window(ui, theme::tokens_of(ui));
            let compact = layout::compact(ui.ctx());
            // The panels' keys, read before anything of the page draws, so egui's focus pass
            // can't hand them to a button or a card behind them.
            self.syncplay_panel_keys(cx);
            self.cast_panel_keys(cx);
            self.account_menu_keys(cx);
            // A phone's tab root keeps the floating dock and reserves its strip; a pushed page
            // drops the dock and runs to the bottom. Settings' pages swap the floating row for
            // a solid bar with their title, and their content starts below it.
            let solid_bar = compact && self.solid_bar_page();
            let phone_dock = compact && self.on_tab() && self.online;
            layout::set_solid_bar(ui.ctx(), solid_bar);
            layout::set_phone_dock(ui.ctx(), phone_dock);
            // The frame slides out of the way while the page scrolls down: a phone's top row
            // upwards and its dock down, Spotlight's bar upwards, all by last frame's scroll
            // (the page draws after them). A bar the keyboard is in stays, as does a solid one.
            let serial = self.stack.last().expect("the page stack is never empty").serial;
            let room = if compact {
                layout::PHONE_TOP_H + if phone_dock { layout::PHONE_DOCK_ROOM } else { 0. }
            } else {
                2. * FLOATING_H
            };
            self.hiding.follow(serial, layout::take_page_scroll(ui.ctx()), room);
            if self.bar_key.is_some() || solid_bar {
                self.hiding.hidden = false;
            }
            let slide = if theme::animations(ui.ctx()) {
                HidingBar::SLIDE
            } else {
                0.
            };
            let shown = if solid_bar {
                1.
            } else {
                ui.ctx().animate_bool_with_time_and_easing(
                    Id::unique(if compact {
                        "phone_frame_shown"
                    } else {
                        "floating_bar_shown"
                    }),
                    !self.hiding.hidden,
                    slide,
                    egui::emath::easing::cubic_out,
                )
            };
            // While the now-casting bar floats over the page, the page keeps room under its last
            // row for it, so nothing is left covered at the end of its scroll. A phone's tab
            // root runs edge to edge under the dock and keeps its own strip clear of it; a
            // pushed page has no dock and runs to the bottom.
            let room = if casting::has_bar(cx.services) {
                casting::room(compact)
            } else {
                0.
            };
            // A page whose own picture heads it starts at the window's top (Home's hero, an
            // item's banner); the rest keep clear of the floating bar by the bar's height,
            // which they add inside their own content (and scroll away with the page). Under a
            // solid bar the page starts below the bar and clips its scrolling there.
            let top: f32 = if solid_bar { layout::PHONE_TOP_H + 1. } else { 0. };
            let frame = egui::Frame::NONE.inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: top.round() as i8,
                bottom: room.round() as i8,
            });
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                #[cfg(test)]
                {
                    // What the page was given, for the tests: a phone's page runs to the
                    // window's edge under the dock.
                    self.page_rect = Some(ui.max_rect());
                }
                // Each page's widgets and scroll areas live under its own id scope, so stacked
                // pages can use the same names for theirs (two `"cast"` shelves, two
                // `ScrollArea`s).
                let now = ui.input(|input| input.time);
                let since = self.tab_turn.as_mut().map(|turn| *turn.since.get_or_insert(now));
                if since.is_some_and(|since| now - since >= motion::TAB_OUT) {
                    self.tab_turn = None;
                }
                let (entry, below) = self.stack.split_last_mut().expect("the page stack is never empty");
                let serial = entry.serial;
                // A tab's page waits for the one it replaced to fade out, then drifts in from
                // the side of the tab picked as it fades in. It keeps the id scope `push_id`
                // gives, so nothing in it changes once it's in place.
                let side = match self.tab_entry {
                    Some((page, side)) if page == serial && theme::animations(ui.ctx()) => Some(side),
                    _ => None,
                };
                let t = side.map(|_| {
                    let started = motion::appear(ui.ctx(), ("page", serial));
                    motion::progress(started, now, motion::TAB_OUT, motion::ENTER)
                });
                match (side, t) {
                    (Some(side), Some(t)) if t < 1. => {
                        let rect = ui.max_rect().translate(vec2(side * motion::TAB_SLIDE * (1. - t), 0.));
                        ui.scope_builder(egui::UiBuilder::new().id_salt(serial).max_rect(rect), |ui| {
                            motion::faded(ui, t, |ui| entry.page.show(ui, cx));
                        });
                        ui.ctx().request_repaint();
                    }
                    _ => {
                        if t.is_some() {
                            self.tab_entry = None;
                        }
                        let returning = std::mem::take(&mut entry.covered);
                        ui.push_id(serial, |ui| {
                            // A page rises in as it opens (the player takes the window on its
                            // own, without the entry); one coming back on top is just there.
                            let ctx = ui.ctx().clone();
                            let mut show = || motion::enter(ui, ("page", serial), 0., |ui| entry.page.show(ui, cx));
                            if returning {
                                motion::returning(&ctx, show);
                            } else {
                                show();
                            }
                        });
                    }
                }
                // The tab being left fades out over the new one, which waits out its delay
                // unseen. It's drawn after it so its picture is the one behind the bar, and
                // nothing under it takes the pointer until it's gone.
                if let (Some(turn), Some(since)) = (self.tab_turn.as_mut(), since) {
                    let leaving = match &mut turn.page {
                        Some(page) => Some(page),
                        None => below.iter_mut().find(|below| below.serial == turn.serial),
                    };
                    if let Some(leaving) = leaving {
                        let gone = motion::progress(since, now, 0., motion::TAB_OUT);
                        let alpha = 1. - gone;
                        let asked = cx.nav.len();
                        // The same id scope it had on top (as `push_id` gives), from the top of
                        // the panel again, so its scroll stays where it was as it fades; it
                        // drifts toward the side away from the tab picked.
                        let rect = ui.max_rect().translate(vec2(-turn.side * motion::TAB_SLIDE * gone, 0.));
                        let scope = egui::UiBuilder::new().id_salt(leaving.serial).max_rect(rect);
                        ui.scope_builder(scope, |ui| {
                            motion::faded(ui, alpha, |ui| leaving.page.show(ui, cx));
                        });
                        // It's on its way out: where it asks to go isn't anywhere.
                        cx.nav.truncate(asked);
                        ui.interact(ui.max_rect(), Id::unique("tab-turn-block"), Sense::click_and_drag());
                    }
                    ui.ctx().request_repaint();
                }
            });
            // The bar goes over the page, in a layer of its own: drawn here so it is over
            // everything the page painted. A phone's top row and dock float the same way.
            if compact {
                self.phone_frame(ui, shown, cx);
            } else {
                self.floating_bar(ui, shown, cx);
            }
            // Just above the dock on a phone, where it is now; the bottom without one.
            let floor = if phone_dock {
                ui.ctx().content_rect().bottom() - layout::PHONE_DOCK_ROOM * shown
            } else {
                ui.ctx().content_rect().bottom()
            };
            self.casting_overlays(ui, compact, floor, cx);
        }
        self.navigate(cx);
    }

    /// Takes the bar's library views when they arrive: the tabs after Home, in the server's
    /// order. A failure leaves the bar with Home and Favorites only and asks again, backing off,
    /// so the tabs come back on their own once the server answers.
    fn poll_views(&mut self, cx: &mut PageCx) {
        if let Some(result) = self.views_load.as_mut().and_then(Task::poll) {
            self.views_load = None;
            match result {
                Ok(views) => {
                    self.views = views;
                    self.views_failures = 0;
                    self.views_retry.cancel();
                }
                Err(err) => {
                    tracing::warn!("couldn't read the library views for the bar's tabs: {err}");
                    self.views_failures = self.views_failures.saturating_add(1);
                    self.views_retry.set(views_retry_delay(self.views_failures));
                }
            }
        }
        if self.views_load.is_none() && self.views_retry.fire(cx.ctx) && self.online {
            let client = cx.services.session.client.clone();
            self.views_load = Some(Task::spawn(cx.ctx, async move {
                client.user_views().await.map(|views| views.items)
            }));
        }
    }

    /// The tabs of Spotlight's bar, in order: Home, each of the user's library views, Favorites.
    fn tabs(&self) -> Vec<(String, Route)> {
        if !self.online {
            return Vec::new();
        }
        let mut tabs = vec![(tr!("shell-home"), Route::Home)];
        tabs.extend(self.views.iter().map(|view| (view.name.clone(), Route::for_item(view))));
        tabs.push((tr!("home-favorites"), Route::Favorites));
        tabs
    }

    /// How many tabs the bar's keyboard has: none on a phone (the dock's tabs are egui's own
    /// controls) or offline, where the bar has no tabs.
    fn tab_count(&self, ctx: &egui::Context) -> usize {
        if layout::compact(ctx) {
            return 0;
        }
        self.tabs().len()
    }

    /// How the tabs fit the bar's last drawing: all of them until it has drawn.
    fn tab_fit(&self, tabs: usize) -> TabFit {
        self.tab_fit.unwrap_or_else(|| TabFit::all(tabs.saturating_sub(2)))
    }

    /// The route of the tab that's open, if any: Home on Home, a library's while the page on top
    /// is its grid or a page opened from it, Favorites on Favorites. Nothing on Search, a person,
    /// Settings or Downloads.
    fn open_tab(&self) -> Option<Route> {
        self.tab_under(false)
    }

    /// The dock's open tab: [`Self::open_tab`], except that a person's page keeps the tab it was
    /// opened under, as an item's does (a phone's picked design), where the desktop bar's has
    /// none open.
    fn dock_tab(&self) -> Option<Route> {
        self.tab_under(true)
    }

    /// Whether the top page is one of the bar's own tabs: a phone shows the dock and the mascot
    /// only there, and pushed pages get Back and no dock.
    fn on_tab(&self) -> bool {
        let Some(entry) = self.stack.last() else {
            return false;
        };
        self.tabs().iter().any(|(_, tab)| same_tab(&entry.route, tab))
    }

    /// Whether a phone's top page uses the solid top bar with its title rather than the floating
    /// row: Settings and its section pages, whose rows would otherwise scroll under the back disc.
    fn solid_bar_page(&self) -> bool {
        matches!(
            self.stack.last().map(|entry| &entry.route),
            Some(Route::Settings | Route::SettingsSection(_))
        )
    }

    /// The open tab, with `people` counting a person's page as one opened from the page below it.
    fn tab_under(&self, people: bool) -> Option<Route> {
        let opened =
            |route: &Route| matches!(route, Route::Item { .. }) || people && matches!(route, Route::Person { .. });
        let top = &self.stack.last().expect("the page stack is never empty").route;
        match top {
            Route::Home => Some(Route::Home),
            Route::Favorites | Route::FavoritesOf(_) => Some(Route::Favorites),
            Route::Library { .. } => Some(top.clone()),
            // From a library's, Favorites' or Home's cards, that tab (or Home's) stays open; from
            // the results (or a person, on the desktop), none does: the page below the item's own
            // chain of item pages (a series, a season, an episode) is what opened it.
            route if opened(route) => self
                .stack
                .iter()
                .rev()
                .skip(1)
                .find(|entry| !opened(&entry.route))
                .and_then(|entry| match &entry.route {
                    Route::Library { .. } | Route::Favorites | Route::Home => Some(entry.route.clone()),
                    Route::FavoritesOf(_) => Some(Route::Favorites),
                    _ => None,
                }),
            Route::Item { .. }
            | Route::Search
            | Route::Person { .. }
            | Route::Settings
            | Route::SettingsSection(_)
            | Route::Downloads => None,
        }
    }

    /// A key the app took, in the routing order: the top bar while the keyboard is in it, then
    /// the page, then the shell's own.
    fn on_key(&mut self, press: Press, cx: &mut PageCx) {
        // An item the bar lost with a page (Back on the first page) can't keep the keyboard.
        if self.bar_key.is_some_and(|item| {
            let tabs = self.tab_count(cx.ctx);
            !bar_items(
                self.can_go_back(),
                self.online,
                cx.services.cast.has_devices(),
                tabs,
                self.tab_fit(tabs),
            )
            .contains(&item)
        }) {
            self.bar_key = None;
        }
        if let Some(player) = &mut self.player {
            if let Some(action) = press.action(Scope::Player) {
                player.on_key(action, cx);
                return;
            }
            // Leaving the player stops playback; it closes when the session ends.
            if let Some(Action::Back) = press.action(Scope::Shell) {
                cx.services.stop_playback();
            }
            return;
        }
        if self.bar_key.is_some() {
            // The bar has the keys, so the page keeps still even for the ones the bar ignores.
            if let Some(action) = press.action(Scope::Browse) {
                self.bar_key_action(action, cx);
            } else if let Some(action) = press.action(Scope::Shell) {
                // Esc goes back to the page, not a page back.
                match action {
                    Action::Back => self.leave_top_bar(cx),
                    Action::OpenSearch => self.open_search(cx),
                    _ => {}
                }
            }
            return;
        }
        let page = self.top_mut();
        if let Some(action) = page.scope().and_then(|scope| press.action(scope)) {
            if page.on_key(action, cx) {
                return;
            }
            match action {
                // The results page hands Up and Shift+Tab from its first row back to its field.
                Action::Move(Move::Up | Move::PrevSection) if self.top_is_search() => {
                    self.focus_page_search(cx);
                    return;
                }
                // Up past the page's first row moves into the top bar.
                Action::Move(Move::Up) => {
                    let tabs = self.tab_count(cx.ctx);
                    self.enter_top_bar(cx.services.cast.has_devices(), tabs);
                    return;
                }
                _ => {}
            }
        }
        // A page with no keyboard cursor of its own (Settings, Downloads) has nothing for Up to
        // reach first: it goes into the bar, which is how the bar's Back, tabs and buttons are
        // reached from there. A phone has no bar the keyboard walks (its frame is egui's own
        // focus walk's). A field or picker with egui's focus keeps the arrows (`keys::take`
        // leaves them with egui), so typing is never taken over.
        if !layout::compact(cx.ctx)
            && self.page_has_no_cursor()
            && let Some(Action::Move(Move::Up | Move::PrevSection)) = press.action(Scope::BarEntry)
        {
            let tabs = self.tab_count(cx.ctx);
            self.enter_top_bar(cx.services.cast.has_devices(), tabs);
            return;
        }
        if let Some(action) = press.action(Scope::Shell) {
            match action {
                Action::Back => cx.nav.push(NavRequest::Back),
                Action::OpenSearch => self.open_search(cx),
                _ => {}
            }
        }
    }

    /// Whether the top page has no keyboard cursor of its own (Settings, Downloads): its keys are
    /// egui's focus walk's, and Up from it moves into the bar.
    fn page_has_no_cursor(&self) -> bool {
        self.top().scope().is_none()
    }

    /// Text typed while the app has the keyboard goes to the top page (`Page::on_text`), for
    /// pages that read letters: the library's letter jump. Not while egui is busy with keys (a
    /// text field, a menu, a dialog), nor with the keyboard in the bar, which is where a typed
    /// letter would otherwise land behind the bar. The events stay in egui's input; nothing
    /// listens for text while no widget has the focus.
    fn type_letters(&mut self, cx: &mut PageCx) {
        if self.player.is_some() || self.bar_key.is_some() || keys::egui_wants_keys(cx.ctx) {
            return;
        }
        let texts: Vec<String> = cx.ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Text(text) => Some(text.clone()),
                    _ => None,
                })
                .collect()
        });
        for text in texts {
            self.top_mut().on_text(&text, cx);
        }
    }

    /// A key in the top bar (`keys.rs`'s `Scope::Browse`, which the bar borrows): along it,
    /// pressing what it's on, or back down to the page.
    fn bar_key_action(&mut self, action: Action, cx: &mut PageCx) {
        let tabs = self.tab_count(cx.ctx);
        let fit = self.tab_fit(tabs);
        let items = bar_items(
            self.can_go_back(),
            self.online,
            cx.services.cast.has_devices(),
            tabs,
            fit,
        );
        let items = items.as_slice();
        match action {
            Action::Move(Move::Left) => self.bar_key = bar_step(items, self.bar_key, -1, tabs, fit),
            Action::Move(Move::Right) => self.bar_key = bar_step(items, self.bar_key, 1, tabs, fit),
            Action::Move(Move::Down) => self.leave_top_bar(cx),
            // Up stays in the bar and Tab isn't the bar's; both are swallowed rather than
            // moving the page's cursor behind the bar's highlight.
            Action::Move(Move::Up | Move::NextSection | Move::PrevSection) => {}
            Action::Activate => {
                if let Some(item) = self.bar_key {
                    self.press_bar_item(item, cx);
                }
            }
            _ => {}
        }
    }

    /// Moves the keyboard into the top bar, from Up past the page's first row; the floating bar
    /// comes back into the window for it.
    fn enter_top_bar(&mut self, cast: bool, tabs: usize) {
        self.bar_key = bar_step(
            &bar_items(self.can_go_back(), self.online, cast, tabs, self.tab_fit(tabs)),
            self.bar_key,
            0,
            tabs,
            self.tab_fit(tabs),
        );
        self.hiding.hidden = false;
    }

    /// Back to the page from the bar, with its cursor shown where it was: a Down on the page
    /// only shows a hidden cursor, it doesn't move it.
    fn leave_top_bar(&mut self, cx: &mut PageCx) {
        self.bar_key = None;
        if let Some(focused) = cx.ctx.memory(|memory| memory.focused()) {
            cx.ctx.memory_mut(|memory| memory.surrender_focus(focused));
        }
        self.top_mut().on_key(Action::Move(Move::Down), cx);
        cx.ctx.request_repaint();
    }

    /// Does what a bar item does when it's pressed.
    fn press_bar_item(&mut self, item: BarItem, cx: &mut PageCx) {
        match item {
            BarItem::Back => {
                self.bar_key = None;
                cx.nav.push(NavRequest::Back);
            }
            BarItem::Tab(index) => {
                if let Some((_, route)) = self.tabs().get(index) {
                    self.go_to_tab(route.clone(), cx);
                }
            }
            BarItem::More => {
                popup::PopupMenu::open(cx.ctx, more_menu_id(), popup::Opened::Keyboard);
            }
            BarItem::Search => self.open_search(cx),
            BarItem::Cast => self.open_cast_panel(true, cx),
            BarItem::SyncPlay => self.open_syncplay_panel(true, cx),
            BarItem::Account => self.open_account_menu(cx.ctx),
        }
    }

    /// Opens the tab at `route`: Home closes every page above it, a library or Favorites goes
    /// back to it (its first page) if it's already open, otherwise opens it on top of Home.
    fn go_to_tab(&mut self, route: Route, cx: &mut PageCx) {
        self.bar_key = None;
        let root = self.stack[0].route.clone();
        let keep = if route == root {
            1
        } else if self.stack.get(1).is_some_and(|entry| same_tab(&entry.route, &route)) {
            2
        } else {
            1
        };
        let top = self.stack.last().map(|entry| entry.serial);
        // Where the tab left and the one picked sit in the bar, for the side the pages move to.
        let tabs = self.tabs();
        let place =
            |route: Option<Route>| route.and_then(|route| tabs.iter().position(|(_, tab)| same_tab(tab, &route)));
        let from = place(self.open_tab());
        let mut gone = self.stack.split_off(keep);
        if keep == 1 && route != root {
            self.push(route, cx);
        }
        // The page that was on top fades out before the new one rises in, unless nothing
        // changed or the animations are off.
        let new_top = self.stack.last().map(|entry| entry.serial);
        // From the right for a tab to the right, from the left for one to its left; in place
        // from a page that's no tab's (Search, Settings).
        let side = match (from, place(self.open_tab())) {
            (Some(from), Some(to)) if to > from => 1.,
            (Some(from), Some(to)) if to < from => -1.,
            _ => 0.,
        };
        self.tab_turn = None;
        self.tab_entry = None;
        if theme::animations(cx.ctx)
            && let Some(serial) = top
            && new_top != top
        {
            let page = gone
                .iter()
                .position(|entry| entry.serial == serial)
                .map(|at| gone.swap_remove(at));
            self.tab_turn = Some(TabTurn {
                serial,
                page,
                since: None,
                side,
            });
            self.tab_entry = new_top.map(|new_top| (new_top, side));
        }
        cx.ctx.request_repaint();
    }

    /// The SyncPlay panel's keys, which egui keeps while its popup is open (it closes on Esc
    /// itself). They're read before anything in the bar draws, as the account menu's are, so
    /// egui's focus pass can't hand the keyboard to a button or card behind the panel. Tab and
    /// the horizontal arrows stay in the panel, Backspace and Alt+Left close it like Esc,
    /// Ctrl/Cmd+F closes it and opens the search box, Up and Down move the highlight, Enter
    /// picks, and Alt+Up/Alt+Down move the highlighted queue entry with the highlight, Delete
    /// removes it.
    fn syncplay_panel_keys(&mut self, cx: &mut PageCx) {
        if !egui::Popup::is_id_open(cx.ctx, syncplay_panel_id()) {
            self.syncplay_highlight = None;
            return;
        }
        let ctx = cx.ctx;
        if keys::take_exact(ctx, Modifiers::NONE, Key::Tab) | keys::take_exact(ctx, Modifiers::SHIFT, Key::Tab) {
            cancel_focus(ctx);
        }
        take_horizontal_keys(ctx);
        if keys::take_exact(ctx, Modifiers::NONE, Key::Backspace)
            | keys::take_exact(ctx, Modifiers::ALT, Key::ArrowLeft)
        {
            self.close_syncplay_panel(ctx);
            return;
        }
        if keys::take_exact(ctx, Modifiers::COMMAND, Key::F) {
            self.close_syncplay_panel(ctx);
            self.open_search(cx);
            return;
        }
        let entries = entries_of(&cx.services.syncplay);
        // The queue can change under the highlight (another member edits it, or a removal just
        // landed): keep it on an entry that's there, and off *Leave group* or a *Join* row when
        // its own entry has gone.
        resolve_highlight(&mut self.syncplay_highlight, &entries);
        let highlighted = self
            .syncplay_highlight
            .as_ref()
            .map(|highlight| highlight.entry.clone());
        let position = highlighted
            .as_ref()
            .and_then(|entry| entries.iter().position(|candidate| candidate == entry));
        let alt_up = keys::take_exact(ctx, Modifiers::ALT, Key::ArrowUp);
        let alt_down = keys::take_exact(ctx, Modifiers::ALT, Key::ArrowDown);
        if alt_up | alt_down {
            let step = if alt_up { -1 } else { 1 };
            if let Some(index) = position
                && let Some(MenuEntry::QueueEntry(id)) = entries.get(index).cloned()
                && move_target(&entries, index, step).is_some()
            {
                cx.services.syncplay.move_entry(id, step);
                // The highlight is the entry, so it follows it to its new place once the queue
                // update lands.
                self.syncplay_scroll = true;
            }
            cancel_focus(ctx);
            return;
        }
        if keys::take_exact(ctx, Modifiers::NONE, Key::Delete)
            && let Some(MenuEntry::QueueEntry(id)) = highlighted
        {
            cx.services.syncplay.remove_entry(id);
            // The highlight stays on the entry until the queue update takes it away; then it
            // falls back to a neighbouring queue entry, never to *Leave group*.
            self.syncplay_scroll = true;
            return;
        }
        let down = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowDown);
        let up = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowUp);
        if down | up {
            let step = if down { 1 } else { -1 };
            self.syncplay_highlight =
                highlight_step(position, step, entries.len()).and_then(|index| Highlight::at(&entries, index));
            self.syncplay_scroll = true;
            cancel_focus(ctx);
        }
        if keys::take_exact(ctx, Modifiers::NONE, Key::Enter)
            && let Some(entry) = highlighted
        {
            self.choose_syncplay_entry(entry, true, cx);
        }
    }

    /// Opens the SyncPlay panel under its button, with fresh groups from the server. From the
    /// keyboard the first entry is highlighted; from a click none is, until an arrow picks
    /// one, as the account menu does.
    fn open_syncplay_panel(&mut self, from_keyboard: bool, cx: &mut PageCx) {
        let first = entries_of(&cx.services.syncplay).into_iter().next();
        self.syncplay_highlight = if from_keyboard {
            first.map(|entry| Highlight { entry, index: 0 })
        } else {
            None
        };
        self.syncplay_scroll = true;
        cx.services.syncplay.refresh_groups();
        egui::Popup::open_id(cx.ctx, syncplay_panel_id());
        cx.ctx.request_repaint();
    }

    fn close_syncplay_panel(&mut self, ctx: &egui::Context) {
        egui::Popup::close_id(ctx, syncplay_panel_id());
        self.syncplay_highlight = None;
        self.syncplay_scroll = false;
        ctx.request_repaint();
    }

    /// Opens the panel if it's closed and closes it if it's open, for the button's click.
    fn toggle_syncplay_panel(&mut self, cx: &mut PageCx) {
        if egui::Popup::is_id_open(cx.ctx, syncplay_panel_id()) {
            self.close_syncplay_panel(cx.ctx);
        } else {
            self.open_syncplay_panel(false, cx);
        }
    }

    /// Does what a SyncPlay entry says. Shuffle and repeat leave the panel open, to see the
    /// change; anything else closes it, and a choice made with the keyboard gives the keyboard
    /// back to the page. A click only closes the panel: the page's cursor stays where it was.
    fn choose_syncplay_entry(&mut self, entry: MenuEntry, from_keyboard: bool, cx: &mut PageCx) {
        match entry {
            MenuEntry::ToggleShuffle => return cx.services.syncplay.toggle_shuffle(),
            MenuEntry::CycleRepeat => return cx.services.syncplay.cycle_repeat(),
            _ => {}
        }
        self.close_syncplay_panel(cx.ctx);
        if from_keyboard {
            self.leave_top_bar(cx);
        }
        match entry {
            MenuEntry::JoinGroup(id) if cx.services.is_casting() => {
                self.stop_cast_first = Some(StopCastFirst::new(GroupAction::Join(id)));
            }
            MenuEntry::NewGroup if cx.services.is_casting() => {
                let name = new_group_name(&cx.services.session);
                self.stop_cast_first = Some(StopCastFirst::new(GroupAction::Create(name)));
            }
            MenuEntry::JoinGroup(id) => cx.services.syncplay.join(id),
            MenuEntry::NewGroup => {
                let name = new_group_name(&cx.services.session);
                cx.services.syncplay.create(name);
            }
            MenuEntry::QueueEntry(id) => cx.services.syncplay.play_entry(id),
            MenuEntry::LeaveGroup => cx.services.syncplay.leave(),
            MenuEntry::ToggleShuffle | MenuEntry::CycleRepeat => {}
        }
    }

    /// The cast panel's keys, read before anything in the bar draws as the SyncPlay panel's are:
    /// Up and Down move the highlight, Enter picks, Backspace and Alt+Left close it like Esc.
    fn cast_panel_keys(&mut self, cx: &mut PageCx) {
        if !egui::Popup::is_id_open(cx.ctx, cast_panel_id()) {
            self.cast_highlight = None;
            return;
        }
        let ctx = cx.ctx;
        if keys::take_exact(ctx, Modifiers::NONE, Key::Tab) | keys::take_exact(ctx, Modifiers::SHIFT, Key::Tab) {
            cancel_focus(ctx);
        }
        take_horizontal_keys(ctx);
        if keys::take_exact(ctx, Modifiers::NONE, Key::Backspace)
            | keys::take_exact(ctx, Modifiers::ALT, Key::ArrowLeft)
        {
            self.close_cast_panel(ctx);
            return;
        }
        let entries = casting::entries(&cx.services.cast);
        let position = self
            .cast_highlight
            .as_ref()
            .and_then(|entry| entries.iter().position(|candidate| candidate == entry));
        let down = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowDown);
        let up = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowUp);
        if down | up {
            let step = if down { 1 } else { -1 };
            self.cast_highlight =
                highlight_step(position, step, entries.len()).and_then(|index| entries.get(index).cloned());
            cancel_focus(ctx);
        }
        if keys::take_exact(ctx, Modifiers::NONE, Key::Enter)
            && let Some(entry) = position.and_then(|index| entries.get(index).cloned())
        {
            self.choose_cast_entry(entry, true, cx);
        }
    }

    /// Opens the cast panel under its button. From the keyboard the first entry is highlighted.
    fn open_cast_panel(&mut self, from_keyboard: bool, cx: &mut PageCx) {
        self.cast_highlight = if from_keyboard {
            casting::entries(&cx.services.cast).into_iter().next()
        } else {
            None
        };
        egui::Popup::open_id(cx.ctx, cast_panel_id());
        cx.ctx.request_repaint();
    }

    fn close_cast_panel(&mut self, ctx: &egui::Context) {
        egui::Popup::close_id(ctx, cast_panel_id());
        self.cast_highlight = None;
        ctx.request_repaint();
    }

    fn toggle_cast_panel(&mut self, cx: &mut PageCx) {
        if egui::Popup::is_id_open(cx.ctx, cast_panel_id()) {
            self.close_cast_panel(cx.ctx);
        } else {
            self.open_cast_panel(false, cx);
        }
    }

    /// Does what a cast entry says, closing the panel; a choice made with the keyboard gives the
    /// keyboard back to the page.
    fn choose_cast_entry(&mut self, entry: CastEntry, from_keyboard: bool, cx: &mut PageCx) {
        self.close_cast_panel(cx.ctx);
        if from_keyboard {
            self.leave_top_bar(cx);
        }
        // The card goes back to the player, as the now-casting bar does; the player is the
        // shell's, so it isn't one of `casting::choose`'s.
        if entry == CastEntry::NowPlaying {
            self.player_started(cx.ctx);
            return;
        }
        casting::choose(entry, cx.services);
    }

    /// The cast button, while there's a TV to cast to: lit while casting, and off (saying why)
    /// in a SyncPlay group. Its panel hangs from it.
    fn cast_button(&mut self, ui: &mut egui::Ui, cx: &mut PageCx, highlighted: bool) {
        if !cx.services.cast.has_devices() {
            return;
        }
        let casting = cx.services.is_casting();
        let icon = if casting { ICON_CAST_CONNECTED } else { ICON_CAST };
        let label = casting::button_label(cx.services);
        // A cast button is one of the bar's: frosted round like Search and SyncPlay, and off
        // (saying why) while a SyncPlay group has the room.
        let enabled = casting || !cx.services.in_group();
        let button = match enabled {
            true => button::frosted_round(
                ui,
                icon,
                &label,
                BAR_BUTTON,
                BAR_GLYPH,
                casting.then_some(true),
                highlighted,
            ),
            false => button::frosted_round_disabled(ui, icon, &label, BAR_BUTTON, BAR_GLYPH),
        };
        if button.clicked() {
            self.bar_key = None;
            self.toggle_cast_panel(cx);
        }
        let chosen = popup::panel(
            cast_panel_id(),
            &button,
            RectAlign::BOTTOM_END,
            casting::PANEL_W,
            popup::OnTouch::Hung,
            |ui| casting::panel_content(ui, cx.services, self.cast_highlight.as_ref()),
        )
        .flatten();
        if let Some(entry) = chosen {
            self.choose_cast_entry(entry, false, cx);
        }
    }

    /// The now-casting bar over the pages, while a cast goes on with the player closed, and the
    /// question before joining a SyncPlay group while casting.
    fn casting_overlays(&mut self, ui: &mut egui::Ui, compact: bool, floor: f32, cx: &mut PageCx) {
        if let Some(question) = &mut self.stop_cast_first
            && !question.show(cx.services, cx.ctx)
        {
            self.stop_cast_first = None;
        }
        if let Some(result) = self.quick_connect_check.as_mut().and_then(Task::poll) {
            self.quick_connect_check = None;
            self.quick_connect = Some(result);
        }
        if let Some(dialog) = &mut self.authorise
            && !dialog.show(cx)
        {
            self.authorise = None;
        }
        if !casting::has_bar(cx.services) {
            return;
        }
        if let Some(casting::BarClick::Open) = casting::bar(ui, cx.services, compact, floor) {
            self.player_started(cx.ctx);
        }
    }

    /// Opens the account menu from the keyboard, its first row highlighted.
    fn open_account_menu(&mut self, ctx: &egui::Context) {
        self.account_highlight = Some(0);
        if layout::compact(ctx) {
            self.accounts = Config::load().accounts;
        }
        egui::Popup::open_id(ctx, account_menu_id());
        ctx.request_repaint();
    }

    /// Puts the keyboard in the top page's own search field, where it has one (Search, Settings).
    /// The page's cursor goes, so Esc back to the page shows it where it was instead of moving
    /// it a row.
    fn focus_page_search(&mut self, cx: &mut PageCx) {
        self.bar_key = None;
        self.top_mut().hide_cursor();
        self.hiding.hidden = false;
        if self.top_mut().focus_search_field(cx.ctx) {
            cx.ctx.request_repaint();
        }
    }

    fn can_go_back(&self) -> bool {
        self.stack.len() > 1
    }

    /// Whether Escape (Android's Back) has somewhere to go: out of the player, or back a page.
    #[cfg(target_os = "android")]
    pub fn handles_back(&self) -> bool {
        self.player.is_some() || self.can_go_back()
    }

    /// The results page's place on the stack, if it's there.
    fn search_page(&self) -> Option<usize> {
        self.stack
            .iter()
            .rposition(|entry| matches!(entry.route, Route::Search))
    }

    /// Whether the results page is the one on top.
    fn top_is_search(&self) -> bool {
        self.search_page() == Some(self.stack.len() - 1)
    }

    /// The Search button and Ctrl/Cmd+F: the page's own field where it has one (Search, and
    /// Settings), otherwise the results page opened with its field taking the keyboard.
    fn open_search(&mut self, cx: &mut PageCx) {
        if !self.online {
            return;
        }
        self.bar_key = None;
        self.hiding.hidden = false;
        if self.top_mut().focus_search_field(cx.ctx) {
            self.top_mut().hide_cursor();
            cx.ctx.request_repaint();
            return;
        }
        if !self.top_is_search() {
            self.push(Route::Search, cx);
        }
        self.top_mut().focus_search_field(cx.ctx);
        self.top_mut().hide_cursor();
        cx.ctx.request_repaint();
    }

    /// Spotlight's bar, over the page: Back (when there's somewhere to go) and the app's icon at
    /// the left, the tabs in a frosted pill in the middle (Home, each library, Favorites), and
    /// Search, SyncPlay, the cast button and the account at the right, all frosted round buttons.
    /// It takes no room from the page: `shown` is how far it has slid up out of the window as the
    /// page scrolled down (1 in place), and it only takes clicks in place.
    fn floating_bar(&mut self, ui: &mut egui::Ui, shown: f32, cx: &mut PageCx) {
        let window = ui.ctx().content_rect();
        let rect = Rect::from_min_size(
            egui::pos2(window.left(), window.top() - FLOATING_H * (1. - shown)),
            vec2(window.width(), FLOATING_H),
        );
        egui::Area::new(Id::unique("floating_bar"))
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .interactable(shown >= 0.98)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                self.floating_bar_contents(ui, rect, cx);
                // A click on the page takes the keyboard out of the bar, as it hides the page's
                // cursor.
                let pressed_outside = ui.input(|input| input.pointer.any_pressed())
                    && !ui
                        .input(|input| input.pointer.interact_pos())
                        .is_some_and(|pos| rect.contains(pos));
                if pressed_outside {
                    self.bar_key = None;
                }
            });
    }

    /// [`Self::floating_bar`]'s contents, in the bar's `rect`: the left cluster, the tabs' pill
    /// and the right cluster, each centred on the bar's middle.
    fn floating_bar_contents(&mut self, ui: &mut egui::Ui, rect: Rect, cx: &mut PageCx) {
        let tokens = theme::tokens_of(ui);
        let keyboard = self.bar_key;
        let gap = 8.;
        let can_go_back = self.can_go_back();
        let logo = self.logo.clone();
        let tabs = self.tabs();
        let open = self.open_tab();
        let tabs = tabs.as_slice();

        // The left: the app's icon on Home, and where there's a page to go back to, the Back
        // button in its place: a back arrow on a frosted disc, so going back never moves anything.
        let left_w = FLOATING_LOGO;
        let icon = Rect::from_center_size(
            egui::pos2(rect.left() + FLOATING_INSET + FLOATING_LOGO / 2., rect.center().y),
            vec2(FLOATING_LOGO, FLOATING_LOGO),
        );
        if can_go_back {
            let disc = Rect::from_center_size(icon.center(), vec2(BAR_BUTTON, BAR_BUTTON));
            let back = tr!("shell-back");
            let response = ui.interact(disc, ui.make_persistent_id("bar_back"), Sense::CLICK);
            response.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &back));
            let ringed = keyboard == Some(BarItem::Back);
            let from = motion::shapes_from(ui);
            button::frosted_disc(ui, disc, ICON_ARROW_BACK, BAR_GLYPH, response.hovered(), ringed);
            motion::sink(ui, from, &response);
            let response = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(back);
            if response.clicked() {
                // A mouse click leaves no keyboard in the bar, since going back focuses the page.
                self.bar_key = None;
                cx.nav.push(NavRequest::Back);
            }
        } else {
            paint_logo(ui, logo.as_ref(), icon);
        }

        // The right: Search, SyncPlay, the cast button and the account.
        let buttons = 2. + if cx.services.cast.has_devices() { 1. } else { 0. };
        // Every button's slot and the gap between each pair (the account is the last one).
        let right_w = (buttons + 1.) * BAR_BUTTON + buttons * gap;
        let right = Rect::from_min_size(
            egui::pos2(rect.right() - FLOATING_INSET - right_w, rect.top()),
            vec2(right_w, rect.height()),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(right)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                self.account_button(ui, cx, keyboard == Some(BarItem::Account));
                if !self.online {
                    return;
                }
                self.cast_button(ui, cx, keyboard == Some(BarItem::Cast));
                // On while in a group.
                let syncplay = button::frosted_round(
                    ui,
                    ICON_GROUPS,
                    &tr!("shell-syncplay"),
                    BAR_BUTTON,
                    BAR_GLYPH,
                    Some(cx.services.in_group()),
                    keyboard == Some(BarItem::SyncPlay),
                );
                if syncplay.clicked() {
                    // A click leaves no keyboard in the bar (the panel's keys are
                    // `syncplay_panel_keys`').
                    self.bar_key = None;
                    self.toggle_syncplay_panel(cx);
                }
                self.syncplay_panel(&syncplay, cx);
                let search = button::frosted_round(
                    ui,
                    ICON_SEARCH,
                    &tr!("shell-search"),
                    BAR_BUTTON,
                    BAR_GLYPH,
                    None,
                    keyboard == Some(BarItem::Search),
                );
                if search.clicked() {
                    self.open_search(cx);
                }
            },
        );

        // The tabs, in a frosted pill over the middle: the room between the two clusters, less
        // 16 a side. The pill is centred on the window, so the nearer cluster is what caps it.
        // The tabs that don't fit fold into a last *More* before Favorites, which opens a menu of
        // them.
        if tabs.is_empty() {
            return;
        }
        let left_edge = rect.left() + FLOATING_INSET + left_w;
        let right_edge = rect.right() - FLOATING_INSET - right_w;
        let centre = rect.center().x;
        let nearer = (centre - left_edge).min(right_edge - centre).max(0.);
        let room = (2. * nearer - 2. * TAB_SIDE_GAP).max(0.);
        let fit = self.fit_tabs(ui, tabs, room);
        self.tab_fit = Some(fit);
        let libs = tabs.len().saturating_sub(2);
        // What the pill draws, left to right: Home, the libraries that fit, *More* while some
        // are hidden, then Favorites.
        let mut drawn: Vec<(Option<usize>, String)> = Vec::new();
        drawn.push((Some(0), tabs[0].0.clone()));
        drawn.extend(
            tabs.iter()
                .take(fit.shown.min(libs) + 1)
                .skip(1)
                .enumerate()
                .map(|(at, (name, _))| (Some(at + 1), name.clone())),
        );
        if fit.more && fit.shown < libs {
            drawn.push((None, tr!("shell-more-tabs")));
        }
        if tabs.len() >= 2 {
            drawn.push((Some(tabs.len() - 1), tabs[tabs.len() - 1].0.clone()));
        }
        let inset = 2. * TAB_INSET;
        let natural: f32 = drawn
            .iter()
            .map(|(tab, name)| match tab {
                Some(_) => tab_label_width(ui, name),
                None => more_tab_width(ui, name),
            })
            .sum::<f32>()
            + inset;
        let pill_w = natural.min(room);
        // A bar too narrow even for Home, *More* and Favorites shrinks the labels together: the
        // cells never reach past the pill.
        let widths_room = (pill_w - inset).max(0.);
        let mut widths: Vec<f32> = drawn
            .iter()
            .map(|(tab, name)| match tab {
                Some(_) => tab_label_width(ui, name),
                None => more_tab_width(ui, name),
            })
            .collect();
        let total: f32 = widths.iter().sum();
        if total > widths_room && total > 0. {
            let scale = widths_room / total;
            for width in &mut widths {
                *width *= scale;
            }
        }
        let pill = Rect::from_center_size(egui::pos2(rect.center().x, rect.center().y), vec2(pill_w, TAB_H));
        ui.painter().rect(
            pill,
            egui::CornerRadius::same((TAB_H / 2.) as u8),
            button::frost(tokens),
            egui::Stroke::new(1., tokens.surface_border),
            egui::StrokeKind::Inside,
        );
        let mut more_button = None;
        let radius = (TAB_H / 2. - TAB_INSET) as u8;
        let mut x = pill.left() + TAB_INSET;
        let cells: Vec<Rect> = widths
            .iter()
            .map(|&width| {
                let cell = Rect::from_min_size(
                    egui::pos2(x, pill.top() + TAB_INSET),
                    vec2(width, TAB_H - 2. * TAB_INSET),
                );
                x += width;
                cell
            })
            .collect();
        let is_on = |tab: &Option<usize>| {
            tab.and_then(|index| tabs.get(index))
                .is_some_and(|(_, route)| open.as_ref().is_some_and(|open| same_tab(open, route)))
        };
        // The open tab's brand pill, under every label: it glides from the tab that was open to
        // the one that is (`motion::glide_pill`), and a label's ink turns as it arrives.
        let chosen = drawn
            .iter()
            .position(|(tab, _)| is_on(tab))
            .and_then(|at| cells.get(at))
            .map(|&cell| {
                let chosen = motion::glide_pill(ui.ctx(), Id::unique("bar-tabs"), pill, cell);
                ui.painter()
                    .rect_filled(chosen, egui::CornerRadius::same(radius), tokens.brand);
                chosen
            });
        for (at, (tab, name)) in drawn.iter().enumerate() {
            let width = widths.get(at).copied().unwrap_or(0.);
            let cell = cells.get(at).copied().unwrap_or(Rect::NOTHING);
            let on = is_on(tab);
            let focused = match tab {
                Some(index) => keyboard == Some(BarItem::Tab(*index)),
                None => keyboard == Some(BarItem::More),
            };
            let response = ui.interact(cell, Id::unique(("tab", at)), Sense::CLICK);
            response.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::Tab, true, on, name.as_str()));
            if !on && (response.hovered() || focused) {
                ui.painter()
                    .rect_filled(cell, egui::CornerRadius::same(radius), tokens.inset_hover);
            }
            if focused {
                // The keyboard's focus reads as it does on the bar's round buttons.
                focus::ring(ui, cell, radius as f32, Place::Outside);
            }
            let font = text::font(ui, "sm");
            let cover = chosen.map_or(0., |chosen| motion::pill_cover(chosen, cell));
            let colour = tokens.ink.lerp_to_gamma(tokens.brand_foreground, cover);
            let mut job = egui::text::LayoutJob::single_section(name.clone(), egui::TextFormat::simple(font, colour));
            // *More*'s caret follows its word; the label takes what's left of the cell.
            let caret_room = match tab {
                Some(_) => 0.,
                None => MORE_CARET_ROOM,
            };
            job.wrap.max_width = (width - TAB_PAD - caret_room).max(0.);
            job.wrap.max_rows = 1;
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            let text_x = cell.center().x - (galley.size().x + caret_room) / 2.;
            ui.painter().galley(
                egui::pos2(text_x, cell.center().y - galley.size().y / 2.),
                galley,
                colour,
            );
            if tab.is_none() {
                let caret = text::icon(ui, ICON_EXPAND_MORE.font_family());
                ui.painter().text(
                    egui::pos2(
                        cell.center().x + (cell.width() - TAB_PAD - MORE_CARET_ROOM) / 2. + 2.,
                        cell.center().y,
                    ),
                    egui::Align2::LEFT_CENTER,
                    ICON_EXPAND_MORE.codepoint,
                    caret,
                    colour,
                );
                more_button = Some(response.clone());
            }
            if response.clicked() {
                match tab {
                    Some(index) => {
                        if let Some((_, route)) = tabs.get(*index) {
                            self.go_to_tab(route.clone(), cx);
                        }
                    }
                    None => self.toggle_more_menu(cx),
                }
            }
        }
        if let Some(anchor) = more_button {
            self.more_menu(&anchor, tabs, fit, open.as_ref(), cx);
        }
    }

    /// The tab pill's fit inside `room`: every library while they fit, otherwise as many as fit
    /// after Home with *More* for the rest, Favorites always last. A room too narrow even for
    /// Home, *More* and Favorites still shows those three (their labels are shrunk to the pill).
    fn fit_tabs(&self, ui: &egui::Ui, tabs: &[(String, Route)], room: f32) -> TabFit {
        let libs = tabs.len().saturating_sub(2);
        let home = tab_label_width(ui, &tabs[0].0);
        let favorites = tabs.last().map_or(0., |(name, _)| tab_label_width(ui, name));
        let more = more_tab_width(ui, &tr!("shell-more-tabs"));
        let inset = 2. * TAB_INSET;
        let lib_widths: Vec<f32> = tabs
            .iter()
            .skip(1)
            .take(libs)
            .map(|(name, _)| tab_label_width(ui, name))
            .collect();
        let all: f32 = home + lib_widths.iter().sum::<f32>() + favorites + inset;
        if all <= room {
            return TabFit::all(libs);
        }
        for shown in (0..libs).rev() {
            let width = home + lib_widths[..shown].iter().sum::<f32>() + more + favorites + inset;
            if width <= room {
                return TabFit { shown, more: true };
            }
        }
        TabFit { shown: 0, more: true }
    }

    /// Opens or closes the menu of the tabs *More* holds.
    fn toggle_more_menu(&mut self, cx: &mut PageCx) {
        let id = more_menu_id();
        let opened = !egui::Popup::is_id_open(cx.ctx, id);
        self.bar_key = None;
        if opened {
            popup::PopupMenu::open(cx.ctx, id, popup::Opened::Pointer);
        } else {
            popup::PopupMenu::close(cx.ctx, id);
        }
        cx.ctx.request_repaint();
    }

    /// The menu under *More*: the libraries the bar had no room for, the open one marked. A pick
    /// opens that library's page.
    fn more_menu(
        &mut self,
        anchor: &Response,
        tabs: &[(String, Route)],
        fit: TabFit,
        open: Option<&Route>,
        cx: &mut PageCx,
    ) {
        let libs = tabs.len().saturating_sub(2);
        let hidden: Vec<usize> = (fit.shown + 1..=libs).collect();
        if hidden.is_empty() {
            return;
        }
        let entries: Vec<popup::Entry> = hidden
            .iter()
            .map(|&index| {
                let (name, route) = &tabs[index];
                let checked = open.is_some_and(|open| same_tab(open, route));
                // Keyed by the tab, not the row: a window resized while the menu is open hides
                // or shows libraries, and the highlight must stay on the library it was on (or go
                // once that library is a tab again).
                popup::Entry::new(name.clone())
                    .keyed(format!("tab:{index}"))
                    .checked(checked)
            })
            .collect();
        let shown = popup::PopupMenu::new(more_menu_id())
            .title(&tr!("shell-more-tabs"))
            .width(ACCOUNT_MENU_W)
            .show(anchor, &entries);
        if let Some(chosen) = shown.chosen
            && let Some(&index) = hidden.get(chosen)
            && let Some((_, route)) = tabs.get(index)
        {
            self.go_to_tab(route.clone(), cx);
        }
    }

    /// A phone's frame over the page: its top row of a mascot (or Back) and the round buttons
    /// (or, on Settings, a solid bar with the page's title), and on a tab root the frosted dock
    /// at the bottom. Both slide with `shown`: 1 in place, 0 out of the window on the side each
    /// leaves by. Pushed pages drop the dock; it also goes while the soft keyboard is up.
    fn phone_frame(&mut self, ui: &mut egui::Ui, shown: f32, cx: &mut PageCx) {
        self.phone_top_row(ui, shown, cx);
        if self.on_tab() && self.online && !layout::keyboard_open(ui.ctx()) {
            self.phone_dock(ui, shown, cx);
        }
    }

    /// A phone's top row, floating over the page inside the safe area: the app's icon on a tab,
    /// or a frosted Back disc on a pushed page, at the left, and Search, SyncPlay, the cast
    /// button while there's a TV and the account at the right, frosted round buttons 40 across,
    /// 8 apart. Over Search, the page has the field; the row only carries its buttons. On
    /// Settings' pages the row is a solid bar with the page's title between Back and the buttons.
    fn phone_top_row(&mut self, ui: &mut egui::Ui, shown: f32, cx: &mut PageCx) {
        let window = ui.ctx().content_rect();
        let rect = Rect::from_min_size(
            egui::pos2(window.left(), window.top() - layout::PHONE_TOP_H * (1. - shown)),
            vec2(window.width(), layout::PHONE_TOP_H),
        );
        let solid = layout::solid_bar(ui.ctx());
        let on_tab = self.on_tab();
        let title = if solid { self.top().title() } else { String::new() };
        let right_buttons = if self.online {
            3 + usize::from(cx.services.cast.has_devices())
        } else {
            0
        };
        let right_w = if self.online {
            right_buttons as f32 * PHONE_BUTTON + (right_buttons.saturating_sub(1)) as f32 * 8.
        } else {
            72.
        };
        let title_w = (rect.width() - 2. * PHONE_SIDE - PHONE_BUTTON - 12. - right_w - 8.).max(0.);
        egui::Area::new(Id::unique("phone_top_row"))
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .interactable(shown >= 0.98)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                let tokens = theme::tokens_of(ui);
                if solid {
                    ui.painter().rect_filled(rect, 0., tokens.backdrop_top);
                    ui.painter().hline(
                        rect.x_range(),
                        rect.bottom(),
                        egui::Stroke::new(1., tokens.surface_border),
                    );
                }
                let row = Rect::from_min_size(
                    egui::pos2(rect.left() + PHONE_SIDE, rect.top()),
                    vec2(rect.width() - 2. * PHONE_SIDE, layout::PHONE_TOP_H),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(row)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        // A dock tab's own root shows the mascot; Back is for anything pushed
                        // over one (an item, a folder, Search, a person), as the picked design
                        // has it.
                        if self.can_go_back() && !on_tab {
                            let back = tr!("shell-back");
                            let disc = button::frosted_round(
                                ui,
                                ICON_ARROW_BACK,
                                &back,
                                PHONE_BUTTON,
                                PHONE_GLYPH,
                                None,
                                false,
                            );
                            if disc.clicked() {
                                self.bar_key = None;
                                cx.nav.push(NavRequest::Back);
                            }
                        } else {
                            // The mascot on a tab, in the room Back takes so nothing moves.
                            let (slot, _) = ui.allocate_exact_size(vec2(PHONE_BUTTON, PHONE_BUTTON), Sense::hover());
                            paint_logo(
                                ui,
                                self.logo.as_ref(),
                                Rect::from_center_size(slot.center(), egui::Vec2::splat(FLOATING_LOGO)),
                            );
                        }
                        if solid && !title.is_empty() {
                            let mut job = egui::text::LayoutJob::single_section(
                                title.clone(),
                                egui::TextFormat::simple(text::font(ui, "base"), tokens.ink),
                            );
                            job.wrap.max_width = title_w;
                            job.wrap.max_rows = 1;
                            job.wrap.break_anywhere = false;
                            job.wrap.overflow_character = Some('…');
                            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                            ui.painter().galley(
                                egui::pos2(row.left() + PHONE_BUTTON + 12., row.center().y - galley.size().y / 2.),
                                galley,
                                tokens.ink,
                            );
                        }
                        // The results page's field takes the rest of the row, with the buttons
                        // beside it gone: it's what the row is for while it's open.
                        if self.top_mut().phone_top_row(ui, cx) {
                            return;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.account_button(ui, cx, false);
                            if !self.online {
                                ui.add(OfflineTag);
                                return;
                            }
                            self.cast_button(ui, cx, false);
                            // On while in a group.
                            let syncplay = button::frosted_round(
                                ui,
                                ICON_GROUPS,
                                &tr!("shell-syncplay"),
                                PHONE_BUTTON,
                                PHONE_GLYPH,
                                Some(cx.services.in_group()),
                                false,
                            );
                            if syncplay.clicked() {
                                self.bar_key = None;
                                self.toggle_syncplay_panel(cx);
                            }
                            self.syncplay_panel(&syncplay, cx);
                            let search = button::frosted_round(
                                ui,
                                ICON_SEARCH,
                                &tr!("shell-search"),
                                PHONE_BUTTON,
                                PHONE_GLYPH,
                                None,
                                false,
                            );
                            if search.clicked() {
                                self.open_search(cx);
                            }
                        });
                    },
                );
            });
    }

    /// A phone's dock: a frosted pill floating 8 above the gesture bar, 24 in from each side, 60
    /// tall, radius 30, with a soft shadow. Its tabs are the desktop bar's; the open one is a
    /// `brand` pill 48 tall with its icon and name, the rest icons in `ink_muted`, sharing the
    /// width. Libraries that don't fit fold into *More*, which opens a menu of them.
    fn phone_dock(&mut self, ui: &mut egui::Ui, shown: f32, cx: &mut PageCx) {
        let tabs = self.tabs();
        if tabs.is_empty() {
            return;
        }
        let window = ui.ctx().content_rect();
        // Slid down by its own room plus a margin, it is clear of the window's edge.
        let lift = (1. - shown) * (layout::PHONE_DOCK_ROOM + 24.);
        let rect = Rect::from_min_size(
            egui::pos2(
                window.left() + PHONE_DOCK_SIDE,
                window.bottom() - layout::PHONE_DOCK_LIFT - layout::PHONE_DOCK_H + lift,
            ),
            vec2(window.width() - 2. * PHONE_DOCK_SIDE, layout::PHONE_DOCK_H),
        );
        let open = self.dock_tab();
        let open_index = open
            .as_ref()
            .and_then(|open| tabs.iter().position(|(_, route)| same_tab(open, route)));
        let room = rect.width() - 2. * PHONE_DOCK_INSET;
        let cells = dock_cells(ui, &tabs, open_index, room);
        let hidden: Vec<usize> = (1..tabs.len().saturating_sub(1))
            .filter(|index| !cells.iter().any(|(cell, _)| *cell == DockCell::Tab(*index)))
            .collect();
        egui::Area::new(Id::unique("phone_dock"))
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .interactable(shown >= 0.98)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                let tokens = theme::tokens_of(ui);
                let painter = ui.painter().clone();
                let shadow = egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(70),
                };
                let radius = egui::CornerRadius::same(PHONE_DOCK_RADIUS);
                painter.add(shadow.as_shape(rect, radius));
                painter.rect(
                    rect,
                    radius,
                    button::frost(tokens),
                    egui::Stroke::new(1., tokens.surface_border),
                    egui::StrokeKind::Inside,
                );
                let total: f32 =
                    cells.iter().map(|(_, width)| *width).sum::<f32>() + PHONE_TAB_GAP * (cells.len() - 1) as f32;
                let mut x = rect.center().x - total / 2.;
                let mut more: Option<Response> = None;
                for (cell, width) in &cells {
                    let cell_rect = Rect::from_min_size(
                        egui::pos2(x, rect.center().y - PHONE_TAB_H / 2.),
                        vec2(*width, PHONE_TAB_H),
                    );
                    match cell {
                        DockCell::Tab(index) => {
                            let (name, route) = &tabs[*index];
                            let on = Some(*index) == open_index;
                            let response = ui.interact(cell_rect, Id::unique(("dock_tab", index)), Sense::CLICK);
                            response.widget_info(|| egui::WidgetInfo::selected(Role::Tab, true, on, name.as_str()));
                            if on {
                                painter.rect_filled(cell_rect, 24., tokens.brand);
                                crate::widgets::round_button::glyph(
                                    ui,
                                    egui::pos2(cell_rect.left() + 26., cell_rect.center().y),
                                    tab_icon(route),
                                    PHONE_TAB_ICON,
                                    tokens.brand_foreground,
                                );
                                let mut job = egui::text::LayoutJob::single_section(
                                    name.clone(),
                                    egui::TextFormat::simple(text::font(ui, "sm"), tokens.brand_foreground),
                                );
                                job.wrap.max_width =
                                    (cell_rect.width() - PHONE_OPEN_ICON - PHONE_OPEN_NAME_ROOM).max(0.);
                                job.wrap.max_rows = 1;
                                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                                painter.galley(
                                    egui::pos2(cell_rect.left() + 44., cell_rect.center().y - galley.size().y / 2.),
                                    galley,
                                    tokens.brand_foreground,
                                );
                            } else {
                                crate::widgets::round_button::glyph(
                                    ui,
                                    cell_rect.center(),
                                    tab_icon(route),
                                    PHONE_TAB_ICON,
                                    tokens.ink_muted,
                                );
                            }
                            if response.clicked() {
                                self.go_to_tab(route.clone(), cx);
                            }
                        }
                        DockCell::More => {
                            let name = tr!("shell-more-tabs");
                            let response = ui.interact(cell_rect, Id::unique("dock_more"), Sense::CLICK);
                            response.widget_info(|| egui::WidgetInfo::labeled(Role::Tab, true, name.as_str()));
                            crate::widgets::round_button::glyph(
                                ui,
                                cell_rect.center(),
                                ICON_EXPAND_MORE,
                                PHONE_TAB_ICON,
                                tokens.ink_muted,
                            );
                            if response.clicked() {
                                self.toggle_more_menu(cx);
                            }
                            more = Some(response);
                        }
                    }
                    x += *width + PHONE_TAB_GAP;
                }
                if let Some(anchor) = more {
                    self.dock_more_menu(&anchor, &tabs, &hidden, open.as_ref(), cx);
                }
            });
    }

    /// The menu under the dock's *More*: the libraries it folded away, the open one marked.
    fn dock_more_menu(
        &mut self,
        anchor: &Response,
        tabs: &[(String, Route)],
        hidden: &[usize],
        open: Option<&Route>,
        cx: &mut PageCx,
    ) {
        if hidden.is_empty() {
            return;
        }
        let entries: Vec<popup::Entry> = hidden
            .iter()
            .map(|&index| {
                let (name, route) = &tabs[index];
                let checked = open.is_some_and(|open| same_tab(open, route));
                popup::Entry::new(name.clone())
                    .keyed(format!("tab:{index}"))
                    .checked(checked)
            })
            .collect();
        let shown = popup::PopupMenu::new(more_menu_id())
            .title(&tr!("shell-more-tabs"))
            .width(ACCOUNT_MENU_W)
            .show(anchor, &entries);
        if let Some(chosen) = shown.chosen
            && let Some(&index) = hidden.get(chosen)
            && let Some((_, route)) = tabs.get(index)
        {
            self.go_to_tab(route.clone(), cx);
        }
    }

    /// The account button and its menu: the user's pastel avatar, opening a panel under it with
    /// who's signed in and on which server, then Downloads, Settings, *Authorise a device…* (when
    /// the server has Quick Connect), *Switch user* and *Sign out*. A phone's menu lists the saved
    /// accounts to switch between instead of *Switch user*, as it did before Spotlight. The app
    /// carries the account events out after the frame, and a page already on the stack isn't
    /// opened twice.
    fn account_button(&mut self, ui: &mut egui::Ui, cx: &mut PageCx, highlighted: bool) {
        let name = cx.services.session.user.name.clone();
        let tooltip = match &cx.services.session.server.server_name {
            Some(server) => tr!("shell-account-on", name = name.as_str(), server = server.as_str()),
            None => name.clone(),
        };
        // The user's avatar, in the colour the sign-in screen gives the same name. Spotlight's
        // bar draws it at the button's full 20-point radius; a phone's keeps its 4 points inside.
        let avatar = RoundButton::avatar(&name, &tooltip)
            .size(BAR_BUTTON, BAR_ICON)
            .ringed(highlighted);
        let avatar = match layout::compact(ui.ctx()) {
            true => avatar,
            false => avatar.avatar_filled(),
        };
        let response = avatar.show(ui);
        let id = account_menu_id();
        let compact = layout::compact(ui.ctx());
        if response.clicked() {
            // A click leaves no keyboard in the bar; the menu takes it from here.
            self.bar_key = None;
            if egui::Popup::is_id_open(ui.ctx(), id) {
                egui::Popup::close_id(ui.ctx(), id);
                self.account_highlight = None;
            } else {
                self.account_highlight = None;
                if compact {
                    self.accounts = Config::load().accounts;
                }
                egui::Popup::open_id(ui.ctx(), id);
            }
            ui.ctx().request_repaint();
        }

        if compact {
            self.compact_account_menu(&response, id, cx);
            return;
        }
        let actions = self.account_actions();
        let current = cx.services.session.account_key();
        let checked: Vec<bool> = actions
            .iter()
            .map(|entry| match entry.action {
                AccountAction::Account(index) => self
                    .accounts
                    .get(index)
                    .is_some_and(|account| account.credential_account() == current),
                _ => false,
            })
            .collect();
        let highlight = self.account_highlight;
        let entries = popup::panel(
            id,
            &response,
            RectAlign::BOTTOM_END,
            ACCOUNT_MENU_W,
            popup::OnTouch::Hung,
            |ui| {
                let name = cx.services.session.user.name.clone();
                let server = cx.services.session.server.server_name.clone();
                let handle = server.as_deref().unwrap_or(&name);
                // The signed-in account: its avatar, the name and the server under it.
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 44.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
                        avatar::paint(ui, egui::pos2(rect.left() + 22., rect.center().y), 18., name.as_str());
                        ui.spacing_mut().item_spacing.x = 14.;
                        ui.vertical(|ui| {
                            ui.label(label::title(ui, name.clone()));
                            ui.label(label::note(ui, handle.to_owned()));
                        });
                    },
                );
                ui.add_space(theme::SPACE.xs);
                let line = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 1.));
                ui.painter().hline(
                    line.x_range(),
                    line.center().y,
                    egui::Stroke::new(1., theme::tokens_of(ui).surface_border),
                );
                ui.add_space(theme::SPACE.sm);
                let mut chosen = None;
                for (index, entry) in actions.iter().enumerate() {
                    if matches!(
                        entry.action,
                        AccountAction::SwitchUser | AccountAction::AddAccount | AccountAction::SignOut
                    ) && index > 0
                    {
                        ui.add_space(theme::SPACE.xs);
                    }
                    let checked = checked.get(index).copied().unwrap_or(false);
                    if account_row(
                        ui,
                        entry.icon,
                        &entry.label,
                        entry.detail.as_deref(),
                        checked,
                        highlight == Some(index),
                    )
                    .clicked()
                    {
                        chosen = Some(entry.action);
                    }
                }
                chosen
            },
        )
        .flatten();
        if let Some(action) = entries {
            self.choose_account(action, cx);
        }
    }

    /// A phone's account menu, hung from the avatar as the phone's layout always had it: the saved
    /// accounts to switch to (the one signed in marked, its server beside it), then Downloads,
    /// *Authorise a device…* where the server has it, adding an account, Settings and signing out.
    /// A long list scrolls, and filters by name.
    fn compact_account_menu(&mut self, anchor: &Response, id: Id, cx: &mut PageCx) {
        let current = cx.services.session.account_key();
        let mut actions: Vec<AccountAction> = Vec::new();
        let mut entries: Vec<popup::Entry<'_>> = Vec::new();
        for (index, account) in self.accounts.iter().enumerate() {
            let server = account.server_name.as_deref().unwrap_or(&account.url);
            entries.push(
                popup::Entry::new(account.username.as_str())
                    .detail(server)
                    .checked(account.credential_account() == current),
            );
            actions.push(AccountAction::Account(index));
        }
        entries.push(popup::Entry::new(tr!("shell-downloads")).checked(false).separated());
        actions.push(AccountAction::Downloads);
        if self.online && self.quick_connect == Some(true) {
            entries.push(popup::Entry::new(tr!("shell-authorise-device")).checked(false));
            actions.push(AccountAction::AuthoriseDevice);
        }
        entries.push(popup::Entry::new(tr!("shell-add-account")).checked(false).separated());
        actions.push(AccountAction::AddAccount);
        entries.push(popup::Entry::new(tr!("shell-settings")).checked(false).separated());
        actions.push(AccountAction::Settings);
        entries.push(popup::Entry::new(tr!("shell-sign-out")).checked(false));
        actions.push(AccountAction::SignOut);
        let shown = PopupMenu::new(id)
            .hung()
            .align(RectAlign::BOTTOM_END)
            .width(COMPACT_ACCOUNT_MENU_W)
            .show(anchor, &entries);
        if shown.search {
            self.open_search(cx);
        }
        if let Some(index) = shown.chosen
            && let Some(action) = actions.get(index).copied()
        {
            self.choose_account(action, cx);
        }
    }

    /// What the account menu lists, in order: the icon, the line and what it does. *Authorise a
    /// device…* is there only while the server says it has Quick Connect on.
    fn account_actions(&self) -> Vec<AccountEntry> {
        let mut actions = vec![
            AccountEntry {
                icon: ICON_DOWNLOAD,
                label: tr!("shell-downloads"),
                detail: None,
                action: AccountAction::Downloads,
            },
            AccountEntry {
                icon: ICON_SETTINGS,
                label: tr!("shell-settings"),
                detail: None,
                action: AccountAction::Settings,
            },
        ];
        if self.online && self.quick_connect == Some(true) {
            actions.push(AccountEntry {
                icon: ICON_PHONELINK,
                label: tr!("shell-authorise-device"),
                detail: None,
                action: AccountAction::AuthoriseDevice,
            });
        }
        actions.push(AccountEntry {
            icon: ICON_SWAP_HORIZ,
            label: tr!("shell-switch-user"),
            detail: None,
            action: AccountAction::SwitchUser,
        });
        actions.push(AccountEntry {
            icon: ICON_LOGOUT,
            label: tr!("shell-sign-out"),
            detail: None,
            action: AccountAction::SignOut,
        });
        actions
    }

    /// Does what an account-menu entry says. The app carries the account events out after the
    /// frame; a page already on the stack isn't opened twice.
    fn choose_account(&mut self, action: AccountAction, cx: &mut PageCx) {
        egui::Popup::close_id(cx.ctx, account_menu_id());
        self.account_highlight = None;
        self.bar_key = None;
        match action {
            AccountAction::Account(index) => {
                let Some(account) = self.accounts.get(index).cloned() else {
                    return;
                };
                // Choosing the account already signed in just closes the menu: switching to it
                // would end the session and lose the page stack.
                if account.credential_account() != cx.services.session.account_key() {
                    cx.services.events.push(AppEvent::SwitchAccount(account));
                }
            }
            AccountAction::Downloads => self.open_once(Route::Downloads, cx),
            AccountAction::Settings => self.open_once(Route::Settings, cx),
            AccountAction::AuthoriseDevice => {
                self.authorise = Some(dialogs::AuthoriseDevice::new());
            }
            // The screen changes: the bar's keyboard goes with it.
            AccountAction::SwitchUser | AccountAction::AddAccount => {
                cx.services.events.push(AppEvent::AddAccount);
            }
            AccountAction::SignOut => cx.services.events.push(AppEvent::SignOut),
        }
        cx.ctx.request_repaint();
    }

    /// Opens `route` on the stack, unless it's there already.
    fn open_once(&mut self, route: Route, cx: &mut PageCx) {
        if !self.stack.iter().any(|entry| entry.route == route) {
            self.push(route, cx);
        }
    }

    /// The account menu's keys, read before anything in the bar draws as the SyncPlay panel's
    /// are: Up and Down walk its rows, Enter picks one, and Esc, Backspace or Alt+Left close it.
    fn account_menu_keys(&mut self, cx: &mut PageCx) {
        // A phone's menu is a list of rows that reads its own keys (`popup::PopupMenu`).
        if layout::compact(cx.ctx) || !egui::Popup::is_id_open(cx.ctx, account_menu_id()) {
            self.account_highlight = None;
            return;
        }
        let ctx = cx.ctx;
        if keys::take_exact(ctx, Modifiers::NONE, Key::Tab) | keys::take_exact(ctx, Modifiers::SHIFT, Key::Tab) {
            cancel_focus(ctx);
        }
        take_horizontal_keys(ctx);
        if keys::take_exact(ctx, Modifiers::NONE, Key::Backspace)
            | keys::take_exact(ctx, Modifiers::ALT, Key::ArrowLeft)
        {
            egui::Popup::close_id(ctx, account_menu_id());
            self.account_highlight = None;
            ctx.request_repaint();
            return;
        }
        let actions = self.account_actions();
        let down = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowDown);
        let up = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowUp);
        if down | up {
            let step = if down { 1 } else { -1 };
            self.account_highlight = highlight_step(self.account_highlight, step, actions.len());
            cancel_focus(ctx);
        }
        if keys::take_exact(ctx, Modifiers::NONE, Key::Enter)
            && let Some(action) = self
                .account_highlight
                .and_then(|index| actions.get(index))
                .map(|entry| entry.action)
        {
            self.choose_account(action, cx);
        }
    }

    /// The SyncPlay button's panel: the server's groups to join, or the group this session is
    /// in with its queue. Drawn from the button it hangs under, so it follows the bar. A click
    /// inside may step a toggle or press a queue row's button; the entries that move on close it
    /// themselves.
    fn syncplay_panel(&mut self, button: &Response, cx: &mut PageCx) {
        let chosen = popup::panel(
            syncplay_panel_id(),
            button,
            RectAlign::BOTTOM_END,
            SYNCPLAY_PANEL_W,
            popup::OnTouch::Hung,
            |ui| self.syncplay_content(ui, cx),
        )
        .flatten();
        if let Some(entry) = chosen {
            // A click closes the panel where it is: the page's cursor stays put.
            self.choose_syncplay_entry(entry, false, cx);
        }
    }

    /// The panel's body, and the entry a click picked (the caller carries it out).
    fn syncplay_content(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) -> Option<MenuEntry> {
        let state = &cx.services.syncplay;
        let highlight = self.syncplay_highlight.as_ref().map(|highlight| &highlight.entry);
        let user = cx.services.session.user.name.as_str();
        let width = ui.available_width();
        let radius = theme::tokens_of(ui).radius_control as f32;
        let mut chosen = None;
        let mut retry_groups = false;
        match &state.group {
            Some(group) => {
                let (status, dot) = group_status(ui, group.state);
                popup::panel_heading(
                    ui,
                    &group.group_name,
                    Some((status.as_str(), dot)),
                    &tr!("shell-syncplay-anything"),
                );
                ui.add_space(surface::GAP_GROUP);
                group_members(ui, group, user);
                let scroll = std::mem::take(&mut self.syncplay_scroll);
                if let Some(entry) = group_queue(ui, state, highlight, scroll) {
                    chosen = Some(entry);
                }
                ui.add_space(surface::GAP_GROUP);
                let leave = button::quiet_danger(ui, &tr!("shell-syncplay-leave"), width, State::Ready, Focus::Skip);
                if matches!(highlight, Some(MenuEntry::LeaveGroup)) {
                    focus::ring(ui, leave.rect, radius, Place::Outside);
                }
                if leave.clicked() {
                    chosen = Some(MenuEntry::LeaveGroup);
                }
            }
            None => {
                let description = tr!("shell-syncplay-description");
                popup::panel_heading(ui, &tr!("shell-syncplay-title"), None, &description);
                ui.add_space(surface::GAP_GROUP);
                // The join list and New group share a capped scroll column under the heading, as
                // the in-group queue does, so a short window (or a long error notice) can still
                // reach every group and New group instead of clipping them.
                let max_h = (ui.ctx().content_rect().bottom() - ui.cursor().top() - popup::PANEL_PAD).max(80.);
                egui::ScrollArea::vertical()
                    .id_salt("syncplay_join_scroll")
                    .max_height(max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        if let Some(error) = &state.groups_error {
                            // The listing failed: the toast said so once, so the open panel says it
                            // too, with a way to ask again instead of showing "no groups" as if there
                            // were none.
                            let message = tr!("shell-syncplay-groups-error", message = error.as_str());
                            if groups_error_row(ui, &message) {
                                retry_groups = true;
                            }
                        } else if state.groups.is_empty() {
                            state::icon_message(ui, ICON_GROUPS, &tr!("shell-syncplay-empty"));
                        } else {
                            popup::panel_section(ui, &tr!("shell-syncplay-join-section"), QUEUE_TOGGLE, |_| {});
                        }
                        for (index, group) in state.groups.iter().enumerate() {
                            if index > 0 {
                                ui.add_space(surface::GAP_ITEM);
                            }
                            if join_row(ui, group, highlight).clicked() {
                                chosen = Some(MenuEntry::JoinGroup(group.group_id.clone()));
                            }
                        }
                        ui.add_space(surface::GAP_GROUP);
                        // Joining is the main action while there are groups to join (each row's own
                        // `brand` Join); with none, starting one is.
                        let new_group = if state.groups.is_empty() {
                            button::brand(ui, &tr!("shell-syncplay-new-group"), width, State::Ready, Focus::Skip)
                        } else {
                            button::quiet(ui, &tr!("shell-syncplay-new-group"), width, State::Ready, Focus::Skip)
                        };
                        if matches!(highlight, Some(MenuEntry::NewGroup)) {
                            focus::ring(ui, new_group.rect, radius, Place::Outside);
                        }
                        if new_group.clicked() {
                            chosen = Some(MenuEntry::NewGroup);
                        }
                    });
            }
        }
        if retry_groups {
            cx.services.syncplay.refresh_groups();
        }
        chosen
    }

    fn navigate(&mut self, cx: &mut PageCx) {
        if cx.nav.is_empty() {
            return;
        }
        for request in std::mem::take(cx.nav) {
            match request {
                NavRequest::Push(route) => self.push(route, cx),
                NavRequest::Back => self.back(cx),
                NavRequest::OpenSearch => self.open_search(cx),
            }
        }
        // The new top page draws on the next frame.
        cx.ctx.request_repaint();
    }

    fn push(&mut self, route: Route, cx: &mut PageCx) {
        let page = views::open(route.clone(), cx);
        if let Some(top) = self.stack.last_mut() {
            top.covered = true;
        }
        self.stack.push(StackEntry {
            covered: false,
            serial: next_serial(),
            route,
            page,
        });
    }

    /// Opens `route` on the stack, for a test that would otherwise walk a long way to it (a
    /// person's page from a film's cast, say).
    #[cfg(test)]
    pub(crate) fn push_for_test(&mut self, route: Route, cx: &mut PageCx) {
        self.push(route, cx);
    }

    /// Closes the top page, unless it's Home. Coming back to the results (from an item opened
    /// there) puts the keyboard in their field again.
    fn back(&mut self, cx: &mut PageCx) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        if self.top_is_search() {
            self.focus_page_search(cx);
        }
    }

    fn top(&self) -> &dyn Page {
        self.stack.last().expect("the page stack is never empty").page.as_ref()
    }

    fn top_mut(&mut self) -> &mut dyn Page {
        self.stack
            .last_mut()
            .expect("the page stack is never empty")
            .page
            .as_mut()
    }

    /// When the update check finds a newer release, says so with a link to it.
    fn notify_update(&mut self, cx: &mut PageCx) {
        let Some(result) = self.update_check.as_mut().and_then(Task::poll) else {
            return;
        };
        self.update_check = None;
        if let Some(update) = result {
            let text = tr!(
                "shell-update-message",
                version = update.version.as_str(),
                current = env!("CARGO_PKG_VERSION")
            );
            let toast = Toast::info(text)
                .title(tr!("shell-update-title"))
                .action(tr!("shell-update-download"), ToastAction::OpenUrl(update.url));
            cx.services.toast(toast);
        }
    }

    /// Dev aid: `TABBYFIN_ROUTE` opens a page on top of Home (`debug::Start`).
    #[cfg(debug_assertions)]
    fn debug_start(&mut self, cx: &mut PageCx) {
        use crate::debug::Start;

        match Start::from_env() {
            Some(Start::Open(route)) => {
                tracing::info!("TABBYFIN_ROUTE: opening {route:?}");
                self.push(route, cx);
            }
            Some(Start::Search(term)) => {
                tracing::info!("TABBYFIN_ROUTE: typing {term:?} into the search field");
                if !self.top_is_search() {
                    self.push(Route::Search, cx);
                }
                if let Some(entry) = self.stack.last_mut() {
                    entry.page.set_search_term(&term, cx);
                }
                self.focus_page_search(cx);
            }
            Some(Start::Play {
                id,
                audio,
                subtitle,
                source,
            }) => {
                let options = playback::PlayOptions {
                    audio_stream_index: audio,
                    subtitle: match subtitle {
                        Some(-1) => playback::SubtitleChoice::Off,
                        Some(index) => playback::SubtitleChoice::Stream(index),
                        None => playback::SubtitleChoice::Auto,
                    },
                    media_source_id: source,
                    ..Default::default()
                };
                let client = cx.services.session.client.clone();
                let item = {
                    let id = id.clone();
                    Task::spawn(cx.ctx, async move { client.item(&id, &[]).await })
                };
                self.debug_play = Some((item, options));
                let name = "Item".to_owned();
                self.push(Route::Item { id, name }, cx);
            }
            None => {}
        }
    }
}

impl Shell {
    /// Dev aid: plays the `TABBYFIN_ROUTE=play:…` item once it's fetched, from its resume point
    /// with the tracks given. With `TABBYFIN_SYNCPLAY` too, it waits until the group is joined,
    /// so the item plays for the group.
    #[cfg(debug_assertions)]
    fn debug_play(&mut self, cx: &mut PageCx) {
        if std::env::var_os("TABBYFIN_SYNCPLAY").is_some() && !cx.services.in_group() {
            return;
        }
        let Some(result) = self.debug_play.as_mut().and_then(|(item, _)| item.poll()) else {
            return;
        };
        let Some((_, options)) = self.debug_play.take() else {
            return;
        };
        match result {
            Ok(item) => {
                let start = item
                    .user_data
                    .as_ref()
                    .map(|d| d.playback_position_ticks)
                    .filter(|t| t.0 > 0)
                    .map(std::time::Duration::from);
                cx.services.play(&item, playback::PlayOptions { start, ..options });
            }
            Err(err) => tracing::error!("TABBYFIN_ROUTE: couldn't load the item to play: {err}"),
        }
    }
}

/// The tab being left on a tab switch, fading out before the new tab's page drifts in.
struct TabTurn {
    /// The page's serial, which scopes its ids as it did on the stack.
    serial: u64,
    /// The page, when the switch took it off the stack; `None` while it's still on it, under
    /// the new top (Home, left for a library).
    page: Option<StackEntry>,
    /// When its fade began: the first frame drawn after the switch.
    since: Option<f64>,
    /// The side the tab picked is on, 1 right or -1 left (0 for neither): this page drifts the
    /// other way as it goes.
    side: f32,
}

/// A page on the stack and the number that scopes its ids.
struct StackEntry {
    /// Different for every page ever pushed, so two pages of the same kind don't share widget
    /// state (a shelf's scroll offset, a scroll area's position).
    serial: u64,
    /// Another page has been opened over it since it was last drawn: the first frame it's back
    /// on top (Back, the results closed) draws it as it was (`motion::returning`), not risen
    /// in again.
    covered: bool,
    /// What it was opened for, which the shell matches on for Settings and the search results.
    route: Route,
    page: Box<dyn Page>,
}

/// The app's icon over `rect`, taking no room of its own.
fn paint_logo(ui: &Ui, logo: Option<&egui::TextureHandle>, rect: Rect) {
    if let Some(logo) = logo {
        ui.painter().image(
            logo.id(),
            rect,
            Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}

/// One cell of a phone's dock: a tab's index in the bar's tabs, or *More* for the libraries that
/// didn't fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DockCell {
    Tab(usize),
    More,
}

/// The dock's cells and their widths, filling `room`: all the tabs while they fit, otherwise
/// Home, as many libraries as fit, *More* and Favorites. The open tab is wider for its name.
fn dock_cells(ui: &Ui, tabs: &[(String, Route)], open: Option<usize>, room: f32) -> Vec<(DockCell, f32)> {
    let libs = tabs.len().saturating_sub(2);
    for shown in (0..=libs).rev() {
        let mut cells = vec![DockCell::Tab(0)];
        cells.extend((1..=shown).map(DockCell::Tab));
        if shown < libs {
            cells.push(DockCell::More);
        }
        if tabs.len() >= 2 {
            cells.push(DockCell::Tab(tabs.len() - 1));
        }
        let open_w = open
            .filter(|index| cells.contains(&DockCell::Tab(*index)))
            .map_or(0., |index| {
                let font = text::font(ui, "sm");
                let name_w = ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(tabs[index].0.clone(), font, Color32::WHITE)
                        .size()
                        .x
                });
                let max_open = (room * 0.6).max(PHONE_OPEN_ICON + PHONE_OPEN_NAME_ROOM + 40.);
                (PHONE_OPEN_ICON + name_w + PHONE_OPEN_NAME_ROOM).min(max_open)
            });
        let open_drawn = f32::from(u8::from(
            open.is_some_and(|index| cells.contains(&DockCell::Tab(index))),
        ));
        let icons = cells.len() as f32 - open_drawn;
        let gaps = PHONE_TAB_GAP * (cells.len().saturating_sub(1)) as f32;
        let icon_w = (room - open_w - gaps) / icons.max(1.);
        if icon_w >= PHONE_TAB_W || shown == 0 {
            return cells
                .into_iter()
                .map(|cell| {
                    let width = match cell {
                        DockCell::Tab(index) if Some(index) == open => open_w,
                        _ => icon_w.max(PHONE_TAB_W),
                    };
                    (cell, width)
                })
                .collect();
        }
    }
    Vec::new()
}

/// A tab's glyph: its place's kind of library.
fn tab_icon(route: &Route) -> MaterialIcon {
    match route {
        Route::Home => ICON_HOME,
        Route::Favorites | Route::FavoritesOf(_) => ICON_FAVORITE,
        Route::Library { collection_type, .. } => match collection_type {
            Some(jellyfin::models::CollectionType::Movies) => ICON_MOVIE,
            Some(jellyfin::models::CollectionType::TvShows) => ICON_TV,
            Some(jellyfin::models::CollectionType::Music) => ICON_LIBRARY_MUSIC,
            Some(jellyfin::models::CollectionType::HomeVideos) => ICON_HOME_STORAGE,
            Some(jellyfin::models::CollectionType::BoxSets) => ICON_FOLDER,
            Some(jellyfin::models::CollectionType::Playlists) => ICON_PLAYLIST_PLAY,
            _ => ICON_VIDEO_LIBRARY,
        },
        _ => ICON_VIDEO_LIBRARY,
    }
}

/// A row of the account menu: its icon and line, [`ACCOUNT_ROW_H`] tall, filled with
/// `inset_hover` under the pointer or while the menu's keyboard is on it. A button to AccessKit.
fn account_row(
    ui: &mut egui::Ui,
    icon: MaterialIcon,
    label: &str,
    detail: Option<&str>,
    checked: bool,
    highlighted: bool,
) -> Response {
    let tokens = theme::tokens_of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ACCOUNT_ROW_H), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, label));
    if highlighted || response.hovered() {
        ui.painter().rect_filled(rect, 10., tokens.inset_hover);
    }
    crate::widgets::round_button::glyph(
        ui,
        egui::pos2(rect.left() + 22., rect.center().y),
        icon,
        20.,
        if highlighted { tokens.ink } else { tokens.ink_muted },
    );
    // The row's right end: its detail (a saved account's server), and a tick on the account
    // that's signed in.
    let mut right = rect.right() - 16.;
    if checked {
        crate::widgets::round_button::glyph(
            ui,
            egui::pos2(right - 10., rect.center().y),
            egui_material_icons::icons::ICON_CHECK,
            18.,
            tokens.brand,
        );
        right -= 24.;
    }
    if let Some(detail) = detail {
        let mut job = egui::text::LayoutJob::single_section(
            detail.to_owned(),
            egui::TextFormat::simple(text::font(ui, "xs"), tokens.ink_muted),
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - rect.left() - 46.).max(0.));
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter().galley(
            egui::pos2(right - galley.size().x, rect.center().y - galley.size().y / 2.),
            galley,
            tokens.ink_muted,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 46., rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        text::font(ui, "sm"),
        tokens.ink,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// The SyncPlay panel's id in egui's popup memory, where `Popup::is_any_open` looks for it.
fn syncplay_panel_id() -> Id {
    Id::unique(SYNCPLAY_PANEL)
}

/// The cast panel's id in egui's popup memory.
fn cast_panel_id() -> Id {
    Id::unique(CAST_PANEL)
}

/// The name *New group* gives the group: `"{user}'s group"`.
fn new_group_name(session: &Session) -> String {
    tr!("shell-new-group-name", user = session.user.name.as_str())
}

/// What the SyncPlay panel lists, in the order the keyboard walks it: with a group, its queue's
/// toggles and entries and *Leave group*; without one, the server's groups and *New group*.
fn syncplay_entries(group: Option<&GroupInfo>, groups: &[GroupInfo], queue: Option<&PlayQueue>) -> Vec<MenuEntry> {
    match group {
        Some(_) => {
            let mut entries = Vec::new();
            if let Some(queue) = queue.filter(|queue| !queue.playlist.is_empty()) {
                entries.push(MenuEntry::ToggleShuffle);
                entries.push(MenuEntry::CycleRepeat);
                entries.extend(
                    queue
                        .playlist
                        .iter()
                        .map(|entry| MenuEntry::QueueEntry(entry.playlist_item_id.clone())),
                );
            }
            entries.push(MenuEntry::LeaveGroup);
            entries
        }
        None => {
            let mut entries: Vec<MenuEntry> = groups
                .iter()
                .map(|group| MenuEntry::JoinGroup(group.group_id.clone()))
                .collect();
            entries.push(MenuEntry::NewGroup);
            entries
        }
    }
}

/// What [`syncplay_entries`] lists for the panel's current state.
fn entries_of(syncplay: &SyncPlay) -> Vec<MenuEntry> {
    syncplay_entries(syncplay.group.as_ref(), &syncplay.groups, syncplay.queue.as_ref())
}

/// Keeps the panel's highlight on an entry the list still has: the queue can change under it
/// (another member edits it, or a removal just landed). An entry that has gone falls back to a
/// neighbouring queue entry, the one that took its place (the next, else the previous), and
/// otherwise to no highlight at all: never to *Leave group*, *Join* or *New group*.
fn resolve_highlight(highlight: &mut Option<Highlight>, entries: &[MenuEntry]) {
    let Some(current) = highlight else {
        return;
    };
    if let Some(index) = entries.iter().position(|entry| entry == &current.entry) {
        current.index = index;
        return;
    }
    let from = current.index.min(entries.len());
    let next = entries[from..]
        .iter()
        .position(|entry| matches!(entry, MenuEntry::QueueEntry(_)))
        .map(|offset| from + offset);
    *highlight = next
        .or_else(|| {
            entries[..from]
                .iter()
                .rposition(|entry| matches!(entry, MenuEntry::QueueEntry(_)))
        })
        .and_then(|index| Highlight::at(entries, index));
}

/// One step of the panel's keyboard highlight: Down goes to the first entry when none is picked
/// and stops at the last, Up goes to the last and stops at the first.
fn highlight_step(current: Option<usize>, step: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (current, step) {
        (None, 1..) => 0,
        (None, _) => len - 1,
        (Some(index), 1..) => (index + 1).min(len - 1),
        (Some(index), _) => index.saturating_sub(1),
    })
}

/// Where Alt+Up or Alt+Down would move the entry at `from`: only a queue entry swaps with
/// another queue entry, so the toggles before the queue and *Leave group* after it stay put.
fn move_target(entries: &[MenuEntry], from: usize, by: isize) -> Option<usize> {
    if !matches!(entries.get(from), Some(MenuEntry::QueueEntry(_))) {
        return None;
    }
    let target = from.checked_add_signed(by)?;
    matches!(entries.get(target), Some(MenuEntry::QueueEntry(_))).then_some(target)
}

/// Who's in a group, as a sentence: "dev", "dev and ana", "dev, ana and bo".
fn people(names: &[String]) -> String {
    match names {
        [] => tr!("shell-people-nobody"),
        [one] => one.clone(),
        [rest @ .., last] => {
            let others = rest.join(", ");
            tr!("shell-people-and", others = others.as_str(), last = last.as_str())
        }
    }
}

/// A group's state as a note and the colour of the dot beside it.
fn group_status(ui: &Ui, state: GroupState) -> (String, Color32) {
    let tokens = theme::tokens_of(ui);
    match state {
        GroupState::Playing => (tr!("shell-group-status-playing"), tokens.success),
        GroupState::Waiting => (tr!("shell-group-status-waiting"), tokens.warning),
        GroupState::Paused => (tr!("shell-group-status-paused"), tokens.ink_muted),
        GroupState::Idle => (tr!("shell-group-status-idle"), tokens.ink_muted),
    }
}

/// The join list's failed-listing notice with *Retry* beside it; returns whether Retry was
/// pressed.
fn groups_error_row(ui: &mut Ui, message: &str) -> bool {
    let mut retry = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        let retry_width = 96.;
        let notice_width = (ui.available_width() - retry_width - 12.).max(1.);
        ui.allocate_ui_with_layout(vec2(notice_width, 0.), Layout::top_down(Align::Min), |ui| {
            ui.set_width(notice_width);
            surface::notice(ui, surface::Kind::Danger, message);
        });
        if button::quiet(ui, &tr!("widget-retry"), retry_width, State::Ready, Focus::Skip).clicked() {
            retry = true;
        }
    });
    retry
}

/// A group to join: its members' avatars, its name, who's in it and what it's doing, and a
/// `brand` Join at the right end. The whole row joins; clicks only, as the panel reads its own
/// keys.
fn join_row(ui: &mut Ui, group: &GroupInfo, highlight: Option<&MenuEntry>) -> Response {
    let mut names: Vec<&str> = group.participants.iter().map(String::as_str).collect();
    if names.is_empty() {
        names.push(&group.group_name);
    }
    let (status, dot) = group_status(ui, group.state);
    let members = people(&group.participants);
    let subtitle = tr!(
        "shell-group-subtitle",
        people = members.as_str(),
        status = status.as_str()
    );
    let label = tr!(
        "shell-syncplay-join-label",
        group = group.group_name.as_str(),
        people = members.as_str()
    );
    let highlighted = matches!(highlight, Some(MenuEntry::JoinGroup(id)) if id == &group.group_id);
    AvatarRow::new(&names, &group.group_name, &subtitle, &label)
        .status(dot)
        .action(&tr!("shell-syncplay-join"))
        .highlighted(highlighted)
        .focus(Focus::Skip)
        .show(ui, true)
        .row
}

/// Who's in the group, a row each, the user marked "you".
fn group_members(ui: &mut Ui, group: &GroupInfo, user: &str) {
    let watching = tr!("shell-group-watching", count = group.participants.len().to_string());
    popup::panel_section(ui, &watching, QUEUE_TOGGLE, |_| {});
    let you = tr!("shell-group-you");
    for name in &group.participants {
        avatar_row::person(ui, name, (name == user).then_some(you.as_str()));
    }
}

/// The group's queue: its overline with shuffle and repeat beside it, then the entries in one
/// inset block, the playing one marked. `highlight` is the entry the keyboard is on, so a
/// reordered queue keeps it on the same row.
fn group_queue(ui: &mut Ui, state: &SyncPlay, highlight: Option<&MenuEntry>, scroll: bool) -> Option<MenuEntry> {
    let queue = state.queue.as_ref().filter(|queue| !queue.playlist.is_empty())?;
    let mut chosen = None;
    ui.add_space(surface::GAP_GROUP);
    popup::panel_section(ui, &tr!("shell-queue"), QUEUE_TOGGLE, |ui| {
        // Off, all, one: each press moves to the next.
        let (icon, tooltip, on) = match queue.repeat_mode {
            RepeatMode::RepeatNone => (ICON_REPEAT, tr!("shell-queue-repeat-off"), false),
            RepeatMode::RepeatAll => (ICON_REPEAT, tr!("shell-queue-repeat-all"), true),
            RepeatMode::RepeatOne => (ICON_REPEAT_ONE, tr!("shell-queue-repeat-one"), true),
        };
        let repeat_ringed = matches!(highlight, Some(MenuEntry::CycleRepeat));
        if queue_toggle(icon, &tooltip, on, repeat_ringed).show(ui).clicked() {
            chosen = Some(MenuEntry::CycleRepeat);
        }
        let shuffled = queue.shuffle_mode == ShuffleMode::Shuffle;
        let tooltip = if shuffled {
            tr!("shell-queue-shuffle-on")
        } else {
            tr!("shell-queue-shuffle-off")
        };
        let shuffle_ringed = matches!(highlight, Some(MenuEntry::ToggleShuffle));
        if queue_toggle(ICON_SHUFFLE, &tooltip, shuffled, shuffle_ringed)
            .show(ui)
            .clicked()
        {
            chosen = Some(MenuEntry::ToggleShuffle);
        }
    });
    let last = queue.playlist.len() - 1;
    list_row::block(ui, |ui| {
        egui::ScrollArea::vertical()
            .max_height(SYNCPLAY_QUEUE_H)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for (index, entry) in queue.playlist.iter().enumerate() {
                    let name = state.names.get(&entry.item_id).map_or("…", String::as_str);
                    let id = &entry.playlist_item_id;
                    let playing = queue.playing_item_index == index as i32;
                    let highlighted = matches!(highlight, Some(MenuEntry::QueueEntry(on)) if on == id);
                    let moves = Handles {
                        up: index > 0,
                        down: index < last,
                    };
                    let row = queue_row(ui, name, index, playing, moves, highlighted);
                    match row.handle {
                        Some(Handle::Up) => state.move_entry(id.clone(), -1),
                        Some(Handle::Down) => state.move_entry(id.clone(), 1),
                        Some(Handle::Remove) => state.remove_entry(id.clone()),
                        None if row.row.clicked() => chosen = Some(MenuEntry::QueueEntry(id.clone())),
                        None => {}
                    }
                    if highlighted && scroll {
                        row.row.scroll_to_me(Some(Align::Center));
                    }
                }
            });
    });
    chosen
}

/// Shuffle or repeat: a small round toggle, ringed while the keyboard is on it, as the bar's
/// buttons are. Clicks only: the panel reads its own keys.
fn queue_toggle(icon: MaterialIcon, tooltip: &str, on: bool, ringed: bool) -> RoundButton<'_> {
    RoundButton::icon(icon, tooltip)
        .size(QUEUE_TOGGLE, QUEUE_ICON)
        .on(on)
        .ringed(ringed)
        .focus(Focus::Skip)
}

/// One queue entry: a `brand` play mark on the playing one and the others' place in the queue,
/// the name, and (on the row the keyboard or the pointer is on) round buttons to move and remove
/// it. Clicking the row plays it for the group; `highlighted` is the keyboard's, so it's ringed.
fn queue_row(
    ui: &mut Ui,
    name: &str,
    index: usize,
    playing: bool,
    moves: Handles,
    highlighted: bool,
) -> ListRowResponse {
    let label = if playing {
        tr!("shell-queue-playing", name = name)
    } else {
        name.to_owned()
    };
    let leading = if playing {
        Leading::Playing
    } else {
        Leading::Number(index + 1)
    };
    ListRow::new(name)
        .compact()
        .leading(leading)
        .handles(moves, &tr!("shell-queue-remove"))
        .highlighted(highlighted)
        .ringed(highlighted)
        .role(Role::MenuItem)
        .label(&label)
        .show(ui)
}

/// Cancels the focus move egui queued for a key a menu reads itself, before a widget behind the
/// menu can take the focus (Enter would then press that as well).
fn cancel_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
}

/// Takes the plain Left and Right arrows from egui while a top-bar menu is open. egui's
/// `MenuState::handle_keyboard` gives the focus to the menu's anchor button (the SyncPlay or
/// account button) on a Left when nothing in the menu is focused, and from then on egui keeps
/// the keyboard: Space or Backspace would go to that button rather than the menu. Neither menu
/// has anything horizontal to move, so they keep these keys too.
fn take_horizontal_keys(ctx: &egui::Context) -> bool {
    let left = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowLeft);
    let right = keys::take_exact(ctx, Modifiers::NONE, Key::ArrowRight);
    if left | right {
        cancel_focus(ctx);
    }
    left | right
}

/// The account menu's id in egui's popup memory, where `Popup::is_any_open` looks for it.
/// The bar's word for an offline session, a tag where the search box would be: the server
/// couldn't be reached, so only the downloads are here.
struct OfflineTag;

impl egui::Widget for OfflineTag {
    fn ui(self, ui: &mut egui::Ui) -> Response {
        crate::widgets::pill::icon_tag(ui, ICON_CLOUD_OFF, &tr!("shell-offline"))
            .on_hover_text(tr!("shell-offline-hint"))
    }
}

fn account_menu_id() -> Id {
    Id::unique(ACCOUNT_MENU)
}

/// The menu of the tabs *More* holds, in egui's popup memory.
fn more_menu_id() -> Id {
    Id::unique("bar_more_tabs")
}

/// How wide a tab's cell is for `name`: its label with [`TAB_PAD`] either side.
fn tab_label_width(ui: &egui::Ui, name: &str) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(name.to_owned(), text::font(ui, "sm"), egui::Color32::WHITE)
            .size()
            .x
    }) + 2. * TAB_PAD
}

/// How wide *More*'s cell is: its label, the space and the caret after it.
fn more_tab_width(ui: &egui::Ui, name: &str) -> f32 {
    tab_label_width(ui, name) + MORE_CARET_ROOM
}

/// The app icon at the start of the bar: the 128 px copy rather than the 512 px one the
/// packages ship, resized once to twice the 32 px it's drawn at. egui-wgpu uploads one mip
/// level, so a 128 px texture drawn at 32 px would alias.
fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let pixels = image::load_from_memory_with_format(include_bytes!("../../assets/logo.png"), image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    let pixels = image::imageops::resize(&pixels, 64, 64, image::imageops::FilterType::Lanczos3);
    let size = [pixels.width() as usize, pixels.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
    Some(ctx.load_texture("logo", image, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use jellyfin::{GroupInfo, GroupState, PlayQueue, QueueItem};

    use egui::{Event, Key, Modifiers, RawInput};

    use super::{
        BarItem, HidingBar, Highlight, MenuEntry, TabFit, bar_items, bar_step, highlight_step, move_target,
        resolve_highlight, syncplay_entries, tab_icon, take_horizontal_keys,
    };
    use crate::layout::PageScroll;
    use crate::nav::Route;

    /// A bar whose four tabs all fit: Home, two libraries, Favorites.
    const ALL: TabFit = TabFit { shown: 2, more: false };

    /// A bar that hides needs the page to have somewhere to go.
    const ROOM: f32 = crate::layout::PHONE_TOP_H + crate::layout::PHONE_DOCK_ROOM;

    fn scrolled(delta: f32, offset: f32) -> Option<PageScroll> {
        Some(PageScroll {
            delta,
            offset,
            at_end: false,
            max: 2000.,
        })
    }

    /// The captured views are library routes, each with its kind, so the dock's tabs carry
    /// their own icons: Movies a clapperboard, Shows a television, and so on. (A mockup that
    /// served views without their `Type` made them item routes, and their tabs all fell back to
    /// the same video-library glyph; a real `/UserViews` answer names every view's type.)
    #[test]
    fn the_library_tabs_carry_their_own_icons() {
        let views: serde_json::Value = crate::ui_tests::fixture_json("user_views");
        let routes: Vec<Route> = views["Items"]
            .as_array()
            .expect("the views")
            .iter()
            .map(|view| {
                let item: jellyfin::models::BaseItemDto = serde_json::from_value(view.clone()).expect("a view");
                Route::for_item(&item)
            })
            .collect();
        assert!(
            routes.iter().all(|route| matches!(
                route,
                Route::Library {
                    collection_type: Some(_),
                    ..
                }
            )),
            "every view is a library with its kind: {routes:?}"
        );
        let icons: Vec<&str> = routes.iter().map(|route| tab_icon(route).codepoint).collect();
        let distinct: std::collections::HashSet<&str> = icons.iter().copied().collect();
        assert_eq!(distinct.len(), icons.len(), "each library has its own icon: {icons:?}");
    }

    #[test]
    fn the_bottom_bar_hides_while_the_page_scrolls_down() {
        let mut bar = HidingBar::default();
        bar.follow(1, None, ROOM);
        // A small jiggle doesn't move it, a run down does.
        bar.follow(1, scrolled(10., 100.), ROOM);
        assert!(!bar.hidden);
        bar.follow(1, scrolled(20., 120.), ROOM);
        assert!(bar.hidden);
        // A few points up is still a jiggle; more than that brings the bar back at once.
        bar.follow(1, scrolled(40., 160.), ROOM);
        assert!(bar.hidden);
        bar.follow(1, scrolled(-3., 157.), ROOM);
        assert!(bar.hidden);
        bar.follow(1, scrolled(-6., 151.), ROOM);
        assert!(!bar.hidden);
        // So does the page's top, and another page.
        bar.follow(1, scrolled(40., 130.), ROOM);
        assert!(bar.hidden);
        bar.follow(1, scrolled(-1., 0.), ROOM);
        assert!(!bar.hidden);
        bar.follow(1, scrolled(40., 130.), ROOM);
        bar.follow(2, None, ROOM);
        assert!(!bar.hidden);
    }

    #[test]
    fn the_bottom_bar_stays_for_short_pages_and_the_end() {
        let mut bar = HidingBar::default();
        bar.follow(1, None, ROOM);
        // A page that would fit without the bar keeps it.
        let short = PageScroll {
            delta: 60.,
            offset: 60.,
            at_end: true,
            max: 60.,
        };
        bar.follow(1, Some(short), ROOM);
        assert!(!bar.hidden);
        // At the end, the offset moving back as the page grows isn't a scroll up.
        bar.follow(1, scrolled(40., 400.), ROOM);
        assert!(bar.hidden);
        let grown = PageScroll {
            delta: -50.,
            offset: 350.,
            at_end: true,
            max: 350.,
        };
        bar.follow(1, Some(grown), ROOM);
        assert!(bar.hidden);
    }

    #[test]
    fn the_bar_starts_on_back_or_the_first_tab() {
        let items = &bar_items(true, true, false, 4, ALL);
        assert_eq!(items.first(), Some(&BarItem::Back));
        assert_eq!(bar_step(items, None, 0, 4, ALL), Some(BarItem::Back));
        // With nowhere to go back to, Back isn't there: the tabs lead.
        let items = &bar_items(false, true, false, 4, ALL);
        assert_eq!(bar_step(items, None, 0, 4, ALL), Some(BarItem::Tab(0)));
        // A phone has no tabs: Search is first.
        let items = &bar_items(false, true, false, 0, ALL);
        assert_eq!(bar_step(items, None, 0, 0, ALL), Some(BarItem::Search));
    }

    #[test]
    fn left_and_right_walk_the_tabs_and_stop_at_the_ends() {
        let items = &bar_items(true, true, false, 4, ALL);
        assert_eq!(bar_step(items, Some(BarItem::Back), -1, 4, ALL), Some(BarItem::Back));
        assert_eq!(
            bar_step(items, Some(BarItem::Account), 1, 4, ALL),
            Some(BarItem::Account)
        );
        // Home, three libraries, then Search: one step right from the last tab is Search.
        assert_eq!(bar_step(items, Some(BarItem::Tab(3)), 1, 4, ALL), Some(BarItem::Search));
        assert_eq!(
            bar_step(items, Some(BarItem::Tab(3)), -1, 4, ALL),
            Some(BarItem::Tab(2))
        );
        assert_eq!(
            bar_step(items, Some(BarItem::Search), 1, 4, ALL),
            Some(BarItem::SyncPlay)
        );
        assert_eq!(
            bar_step(items, Some(BarItem::SyncPlay), -1, 4, ALL),
            Some(BarItem::Search)
        );
    }

    #[test]
    fn the_cast_button_sits_between_syncplay_and_the_account_once_there_is_a_tv() {
        let items = &bar_items(false, true, true, 4, ALL);
        assert_eq!(bar_step(items, Some(BarItem::SyncPlay), 1, 4, ALL), Some(BarItem::Cast));
        assert_eq!(bar_step(items, Some(BarItem::Cast), 1, 4, ALL), Some(BarItem::Account));
        // The TV went away under the keyboard: it steps on from where the button was.
        let items = &bar_items(false, true, false, 4, ALL);
        assert_eq!(bar_step(items, Some(BarItem::Cast), 0, 4, ALL), Some(BarItem::Account));
        // Offline there's no cast button even with a TV found.
        assert!(!bar_items(false, false, true, 4, ALL).contains(&BarItem::Cast));
    }

    #[test]
    fn a_missing_item_steps_from_its_nearest_place() {
        // Back left the bar with the first page; the first tab is where it was.
        let without_back = &bar_items(false, true, false, 4, ALL);
        assert_eq!(
            bar_step(without_back, Some(BarItem::Back), 0, 4, ALL),
            Some(BarItem::Tab(0))
        );
        // A tab that has gone (its library left the server) steps from the nearest tab there.
        let fewer = &bar_items(false, true, false, 2, ALL);
        assert_eq!(bar_step(fewer, Some(BarItem::Tab(3)), 0, 2, ALL), Some(BarItem::Tab(1)));
        assert_eq!(bar_step(&[], Some(BarItem::Back), 0, 0, ALL), None);
    }

    fn group(id: &str) -> GroupInfo {
        GroupInfo {
            group_id: id.into(),
            group_name: format!("Group {id}"),
            state: GroupState::Idle,
            participants: Vec::new(),
        }
    }

    fn queue(items: &[&str], playing_index: i32) -> PlayQueue {
        PlayQueue {
            reason: "NewPlaylist".into(),
            playlist: items
                .iter()
                .map(|id| QueueItem {
                    item_id: (*id).into(),
                    playlist_item_id: (*id).into(),
                })
                .collect(),
            playing_item_index: playing_index,
            start_position_ticks: Default::default(),
            is_playing: false,
            shuffle_mode: Default::default(),
            repeat_mode: Default::default(),
        }
    }

    #[test]
    fn without_a_group_the_panel_lists_the_groups_then_new_group() {
        let groups = [group("a"), group("b")];
        let entries = syncplay_entries(None, &groups, None);
        assert_eq!(
            entries,
            vec![
                MenuEntry::JoinGroup("a".into()),
                MenuEntry::JoinGroup("b".into()),
                MenuEntry::NewGroup,
            ]
        );
        // *New group* comes last, after a row per group.
        assert_eq!(entries.len() - 1, groups.len());
        assert_eq!(syncplay_entries(None, &[], None), vec![MenuEntry::NewGroup]);
    }

    #[test]
    fn in_a_group_the_queue_sits_between_the_toggles_and_leave() {
        let queue = queue(&["x", "y"], 1);
        let entries = syncplay_entries(Some(&group("g")), &[group("other")], Some(&queue));
        assert_eq!(
            entries,
            vec![
                MenuEntry::ToggleShuffle,
                MenuEntry::CycleRepeat,
                MenuEntry::QueueEntry("x".into()),
                MenuEntry::QueueEntry("y".into()),
                MenuEntry::LeaveGroup,
            ]
        );
        assert_eq!(entries.last(), Some(&MenuEntry::LeaveGroup));
    }

    #[test]
    fn a_group_without_a_queue_lists_only_leave() {
        // No queue at all (not even the toggles) until it has an entry.
        let empty = queue(&[], -1);
        assert_eq!(
            syncplay_entries(Some(&group("g")), &[], Some(&empty)),
            vec![MenuEntry::LeaveGroup]
        );
        assert_eq!(
            syncplay_entries(Some(&group("g")), &[], None),
            vec![MenuEntry::LeaveGroup]
        );
    }

    #[test]
    fn the_panel_highlight_stops_at_the_ends() {
        // Opened with a click, the first Down picks the first entry and the first Up the last.
        assert_eq!(highlight_step(None, 1, 3), Some(0));
        assert_eq!(highlight_step(None, -1, 3), Some(2));
        assert_eq!(highlight_step(Some(0), 1, 3), Some(1));
        assert_eq!(highlight_step(Some(1), 1, 3), Some(2));
        // Up and Down stop rather than wrapping round.
        assert_eq!(highlight_step(Some(2), 1, 3), Some(2));
        assert_eq!(highlight_step(Some(0), -1, 3), Some(0));
        assert_eq!(highlight_step(Some(0), 1, 0), None);
    }

    #[test]
    fn only_queue_entries_move_with_alt_up_and_down() {
        let entries = vec![
            MenuEntry::ToggleShuffle,
            MenuEntry::CycleRepeat,
            MenuEntry::QueueEntry("x".into()),
            MenuEntry::QueueEntry("y".into()),
            MenuEntry::LeaveGroup,
        ];
        assert_eq!(move_target(&entries, 2, 1), Some(3));
        assert_eq!(move_target(&entries, 3, -1), Some(2));
        // The toggles before the queue and *Leave group* after it aren't targets.
        assert_eq!(move_target(&entries, 2, -1), None);
        assert_eq!(move_target(&entries, 3, 1), None);
        assert_eq!(move_target(&entries, 1, 1), None);
    }

    /// The entries of a group with a queue of `ids` (the playing entry first).
    fn group_entries(ids: &[&str]) -> Vec<MenuEntry> {
        syncplay_entries(Some(&group("g")), &[], Some(&queue(ids, 0)))
    }

    fn highlighted(entry: MenuEntry, index: usize) -> Option<Highlight> {
        Some(Highlight { entry, index })
    }

    #[test]
    fn the_highlight_follows_its_entry_through_a_reorder() {
        // The keyboard is on "b"; the server moves it (the list is redrawn in the new order).
        let mut highlight = highlighted(MenuEntry::QueueEntry("b".into()), 3);
        let entries = vec![
            MenuEntry::ToggleShuffle,
            MenuEntry::CycleRepeat,
            MenuEntry::QueueEntry("b".into()),
            MenuEntry::QueueEntry("a".into()),
            MenuEntry::LeaveGroup,
        ];
        resolve_highlight(&mut highlight, &entries);
        assert_eq!(highlight, highlighted(MenuEntry::QueueEntry("b".into()), 2));
    }

    #[test]
    fn a_removed_entry_falls_back_to_its_neighbour_not_to_leave() {
        // "b" was at index 3; the queue update takes it out. "c" took its place: the next one.
        let mut highlight = highlighted(MenuEntry::QueueEntry("b".into()), 3);
        resolve_highlight(&mut highlight, &group_entries(&["a", "c"]));
        assert_eq!(highlight, highlighted(MenuEntry::QueueEntry("c".into()), 3));

        // The last entry went: the highlight goes back to the previous queue entry.
        let mut highlight = highlighted(MenuEntry::QueueEntry("c".into()), 4);
        resolve_highlight(&mut highlight, &group_entries(&["a", "b"]));
        assert_eq!(highlight, highlighted(MenuEntry::QueueEntry("b".into()), 3));

        // The only entry went: nothing to highlight (and *Leave group* is next).
        let mut highlight = highlighted(MenuEntry::QueueEntry("a".into()), 2);
        resolve_highlight(&mut highlight, &group_entries(&[]));
        assert_eq!(highlight, None);
    }

    #[test]
    fn a_highlight_never_lands_on_a_button() {
        // The group ended under the highlight: the list is the server's groups now, and none of
        // them is a queue entry.
        let mut highlight = highlighted(MenuEntry::LeaveGroup, 2);
        let groups = [group("a"), group("b")];
        resolve_highlight(&mut highlight, &syncplay_entries(None, &groups, None));
        assert_eq!(highlight, None);

        // *Shuffle*'s queue went: neither the toggles nor *Leave group* take the highlight.
        let mut highlight = highlighted(MenuEntry::ToggleShuffle, 0);
        resolve_highlight(&mut highlight, &group_entries(&[]));
        assert_eq!(highlight, None);
    }

    #[test]
    fn the_menus_keep_the_horizontal_arrows() {
        // Plain Left and Right are the menus' (egui would otherwise give the focus to the
        // button they hang under); Shift+Left is the page's and stays with egui.
        let ctx = egui::Context::default();
        let left = |modifiers| Event::Key {
            key: Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut taken = false;
        let mut remaining = Vec::new();
        let mut output = ctx.run_ui(
            RawInput {
                events: vec![left(Modifiers::NONE), left(Modifiers::SHIFT)],
                ..Default::default()
            },
            |ctx| {
                taken = take_horizontal_keys(ctx);
                remaining = ctx.input(|input| input.events.clone());
            },
        );
        // No painter here: the pass's (empty) texture updates would panic on drop otherwise.
        output.textures_delta.clear();
        assert!(taken);
        assert_eq!(remaining.len(), 1);
        assert!(
            matches!(&remaining[0], Event::Key { key: Key::ArrowLeft, modifiers, .. } if *modifiers == Modifiers::SHIFT)
        );
    }
}
