//! The signed-in frame: Spotlight's floating bar (or a phone's top row and dock) over the page
//! stack, the SyncPlay and cast panels hung from it, the account menu, the authorise dialog,
//! and the player taking the whole window while something plays.
//!
//! Pages stay alive on the stack while buried, so Back keeps their state. Requests to open and
//! close pages are NavRequests on the app state, applied here in poll, before the next view.
//!
//! The bar floats over the page and slides away while the page scrolls down (HidingBar, fed by
//! the top page's page_scroll). The keyboard walks it: Up past a page's first row moves into
//! it, Left and Right move along, Enter presses, Down or Esc goes back to the page with its
//! cursor where it was. While the bar has the keyboard, capture_key reads its keys first.
//!
//! Search is the bar's field (the shell's own edit, shown in the bar or a phone's top row):
//! typing notifies the results page (Page::set_search_term), Enter or Down hands the keyboard
//! to it (Page::enter_results), Esc leaves the field for the page's cursor. A page with a
//! field of its own (Settings) takes it instead when Page::focus_search says so.
//!
//! The account menu is a popup menu (State::open_menu) hung from the account button. The
//! SyncPlay and cast panels are hung panels (popup::panel_view) whose open state and keyboard
//! highlight live here, since capture/poll own them and view is shared. A menu opened from a
//! button press opens at once (the handler has the app state); one opened from the bar's
//! keyboard is queued in PendingMenu for the app to open at its next opportunity
//! (Shell::take_pending_menu).
//!
//! Handler-mutated shell state that capture/poll also own lives in Cells and one RefCell:
//! view takes the shell by reference, press handlers reach it through State::signed_in, and both
//! must be able to set what the other reads. Nothing here is touched off the UI thread.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use jellyfin::models::{BaseItemDto, CollectionType};
use jellyfin::{GroupInfo, GroupState, PlayQueue, RepeatMode, ShuffleMode};
use rune::{Cx, El, Key, ScrollSpec, Spring, TextEdit, Tx, col, el, row, text};

use crate::app::State;
use crate::browse::Move;
use crate::config::{Config, SavedServer};
use crate::i18n::tr;
use crate::keys::{Action, Press, Scope};
use crate::layout::{self, PageScroll, Size};
use crate::nav::{NavRequest, Route};
use crate::services::{AppEvent, Services};
use crate::task::{Deadline, Task, Wake};
use crate::theme::{Tokens, text as text_style};
use crate::toasts::{Toast, ToastAction};
use crate::update::Update;
use crate::views::Page;
use crate::views::dialogs::AuthoriseDevice;
use crate::views::player::PlayerPage;
use crate::widgets::avatar_row::AvatarRow;
use crate::widgets::button::{self, Focus, State as ButtonState};
use crate::widgets::dialog as wdialog;
use crate::widgets::popup::{self, Entry, MenuOptions, Opened};
use crate::widgets::round_button::{self, Colours};
use crate::widgets::{badge, field, label, mascot, surface};

/// The bar's buttons and their glyphs.
const BAR_BUTTON: f32 = 40.;
/// Spotlight's bar draws its glyphs a little smaller than the full button icon.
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
/// The room More's caret takes after its word.
const MORE_CARET_ROOM: f32 = 18.;
/// The app icon's size in the bar.
const FLOATING_LOGO: f32 = 32.;
/// A phone's floating row: its buttons 40 across (22-point glyphs), 8 down from the window's
/// top, and the room left under them.
const PHONE_BUTTON: f32 = 40.;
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
/// The account menu's width (desktop, and the hidden-tabs menu's).
const ACCOUNT_MENU_W: f32 = 276.;
/// A phone's account menu, which hangs from the avatar as it always has.
const COMPACT_ACCOUNT_MENU_W: f32 = 240.;
/// The SyncPlay panel's width: room for its avatar rows and padding.
const SYNCPLAY_PANEL_W: f32 = 340.;
/// The cast panel's width.
const CAST_PANEL_W: f32 = 340.;
/// How tall the group's queue may grow before it scrolls: the panel hangs from the bar, so a
/// long queue would otherwise run off the bottom of the window.
const SYNCPLAY_QUEUE_H: f32 = 320.;
/// The queue's shuffle and repeat toggles.
const QUEUE_TOGGLE: f32 = 30.;
/// How long a tab switch's page takes to drift and fade in.
const TAB_ANIM: Duration = Duration::from_millis(280);

/// Material Symbols glyphs (codepoints in the bundled icon fonts).
const ICON_BACK: &str = "\u{e5c4}";
const ICON_SEARCH: &str = "\u{ef7a}";
const ICON_HOME: &str = "\u{e9b2}";
const ICON_FAVORITE: &str = "\u{e87e}";
const ICON_MOVIE: &str = "\u{e404}";
const ICON_TV: &str = "\u{e63b}";
const ICON_MUSIC: &str = "\u{e030}";
const ICON_HOME_STORAGE: &str = "\u{f86c}";
const ICON_FOLDER: &str = "\u{e2c7}";
const ICON_PLAYLIST: &str = "\u{e05f}";
const ICON_VIDEO_LIBRARY: &str = "\u{e04a}";
const ICON_GROUPS: &str = "\u{f233}";
const ICON_CAST: &str = "\u{e307}";
const ICON_CAST_CONNECTED: &str = "\u{e308}";
const ICON_SPEAKER_GROUP: &str = "\u{e32e}";
const ICON_DOWNLOAD: &str = "\u{f090}";
const ICON_SETTINGS: &str = "\u{e8b8}";
const ICON_LOGOUT: &str = "\u{e9ba}";
const ICON_SWAP: &str = "\u{e8d4}";
const ICON_PHONELINK: &str = "\u{e326}";
const ICON_EXPAND_MORE: &str = "\u{e5cf}";
const ICON_EXPAND_LESS: &str = "\u{e5ce}";
const ICON_CLOUD_OFF: &str = "\u{e2c1}";
const ICON_SHUFFLE: &str = "\u{e043}";
const ICON_REPEAT: &str = "\u{e040}";
const ICON_REPEAT_ONE: &str = "\u{e041}";
const ICON_PLAY: &str = "\u{e037}";
const ICON_PAUSE: &str = "\u{e034}";
const ICON_REPLAY_10: &str = "\u{e059}";
const ICON_FORWARD_10: &str = "\u{e056}";
const ICON_VOLUME_UP: &str = "\u{e050}";
const ICON_CLOSE: &str = "\u{e5cd}";

/// A choice in the SyncPlay panel, in the order it lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuEntry {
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
/// onto Leave group or a Join row, and where that entry was last seen, to find its neighbours
/// when it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Highlight {
    entry: MenuEntry,
    index: usize,
}

impl Highlight {
    fn at(entries: &[MenuEntry], index: usize) -> Option<Self> {
        Some(Self {
            entry: entries.get(index)?.clone(),
            index,
        })
    }
}

/// What the SyncPlay panel lists, in the order the keyboard walks it: with a group, its queue's
/// toggles and entries and Leave group; without one, the server's groups and New group.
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

fn entries_of(syncplay: &crate::syncplay::SyncPlay) -> Vec<MenuEntry> {
    syncplay_entries(syncplay.group.as_ref(), &syncplay.groups, syncplay.queue.as_ref())
}

/// Keeps the panel's highlight on an entry the list still has. An entry that has gone falls
/// back to a neighbouring queue entry (the next, else the previous), and otherwise to no
/// highlight at all: never to Leave group, Join or New group.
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
/// another queue entry, so the toggles before the queue and Leave group after it stay put.
fn move_target(entries: &[MenuEntry], from: usize, by: isize) -> Option<usize> {
    if !matches!(entries.get(from), Some(MenuEntry::QueueEntry(_))) {
        return None;
    }
    let target = from.checked_add_signed(by)?;
    matches!(entries.get(target), Some(MenuEntry::QueueEntry(_))).then_some(target)
}

/// A choice in the cast panel, in the order it lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CastEntry {
    /// The panel's now-playing card: goes back to the player (the shell opens it).
    NowPlaying,
    /// A device on the network, by id.
    Device(String),
    Stop,
    Disconnect,
}

/// Whether the cast has an item to show: the bar and the panel's card show for one.
fn cast_has_item(casting: &crate::cast::Casting) -> bool {
    casting.item_id.is_some() || casting.item.is_some()
}

/// What the cast panel lists, in the order the keyboard walks it.
fn cast_entries(cast: &crate::cast::Cast) -> Vec<CastEntry> {
    let mut entries = Vec::new();
    if cast.casting().is_some_and(cast_has_item) {
        entries.push(CastEntry::NowPlaying);
    }
    entries.extend(cast.devices.iter().map(|device| CastEntry::Device(device.id.clone())));
    if cast.is_casting() {
        entries.push(CastEntry::Stop);
        entries.push(CastEntry::Disconnect);
    }
    entries
}

/// The room a page leaves under its contents while the now-casting bar shows.
fn cast_room(compact: bool) -> f32 {
    if compact { 8. + 64. + 12. } else { 24. + 68. + 12. }
}

/// What a SyncPlay choice waits on while a cast is going: casting and SyncPlay don't mix.
#[derive(Clone, Debug)]
enum GroupAction {
    Join(String),
    Create(String),
}

/// The question before joining or starting a SyncPlay group while casting: the cast stops first.
struct StopCastFirst {
    action: GroupAction,
}

/// The bar's controls, in the order the keyboard walks them from the left: Back, the tabs
/// (Home, each library, Favorites), then Search, SyncPlay, the cast button and the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarItem {
    Back,
    Tab(usize),
    More,
    Search,
    SyncPlay,
    Cast,
    Account,
}

/// How the bar's tabs fit their pill: how many of the libraries show after Home, and whether
/// the rest collapsed into the last More tab before Favorites.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TabFit {
    shown: usize,
    more: bool,
}

impl TabFit {
    fn all(libs: usize) -> Self {
        Self {
            shown: libs,
            more: false,
        }
    }
}

/// An estimated label width at `scale`: Rune gives the view no font measurement, so the fit
/// works from character counts (the sm font averages about 7.5 points a character).
fn est_label_w(name: &str, scale: f32) -> f32 {
    name.chars().count() as f32 * 7.5 * scale
}

fn tab_label_w(name: &str, scale: f32) -> f32 {
    est_label_w(name, scale) + 2. * TAB_PAD
}

fn more_label_w(name: &str, scale: f32) -> f32 {
    tab_label_w(name, scale) + MORE_CARET_ROOM
}

/// The tab pill's fit inside `room`: every library while they fit, otherwise as many as fit
/// after Home with More for the rest, Favorites always last.
fn fit_tabs(labels: &[String], room: f32, scale: f32) -> TabFit {
    let libs = labels.len().saturating_sub(2);
    if labels.is_empty() {
        return TabFit::all(0);
    }
    let home = tab_label_w(&labels[0], scale);
    let favorites = labels.last().map_or(0., |name| tab_label_w(name, scale));
    let more = more_label_w(&tr!("shell-more-tabs"), scale);
    let inset = 2. * TAB_INSET;
    let lib_widths: Vec<f32> = labels
        .iter()
        .skip(1)
        .take(libs)
        .map(|name| tab_label_w(name, scale))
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

/// Where a bar item sits in the bar's order.
fn bar_place(item: BarItem, tabs: usize, fit: TabFit) -> usize {
    match item {
        BarItem::Back => 0,
        BarItem::Tab(index) => 1 + index.min(tabs.saturating_sub(1)),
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
/// in the bar's order when it has left the bar, so a step from it lands next to where it was.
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

/// Whether two routes lead to the same tab: a library's page whatever it first sorts by, and
/// Home or Favorites as they are.
fn same_tab(one: &Route, other: &Route) -> bool {
    match (one, other) {
        (Route::Library { id: one, .. }, Route::Library { id: other, .. }) => one == other,
        (one, other) => one == other,
    }
}

/// How long to wait before asking again for the bar's views after `failures` failures in a
/// row: half a second, doubling, at most half a minute.
fn views_retry_delay(failures: u32) -> Duration {
    let millis = 500u64.saturating_mul(1u64 << failures.saturating_sub(1).min(6));
    Duration::from_millis(millis.min(30_000))
}

/// What an account-menu entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccountAction {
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

/// One row of the desktop account menu: its icon, what it says, and what picking it does.
struct AccountEntry {
    icon: &'static str,
    label: String,
    action: AccountAction,
}

/// What the desktop account menu lists, in order. Authorise a device is there only while the
/// server says it has Quick Connect on.
fn account_actions(online: bool, quick_connect: Option<bool>) -> Vec<AccountEntry> {
    let mut actions = vec![
        AccountEntry {
            icon: ICON_DOWNLOAD,
            label: tr!("shell-downloads"),
            action: AccountAction::Downloads,
        },
        AccountEntry {
            icon: ICON_SETTINGS,
            label: tr!("shell-settings"),
            action: AccountAction::Settings,
        },
    ];
    if online && quick_connect == Some(true) {
        actions.push(AccountEntry {
            icon: ICON_PHONELINK,
            label: tr!("shell-authorise-device"),
            action: AccountAction::AuthoriseDevice,
        });
    }
    actions.push(AccountEntry {
        icon: ICON_SWAP,
        label: tr!("shell-switch-user"),
        action: AccountAction::SwitchUser,
    });
    actions.push(AccountEntry {
        icon: ICON_LOGOUT,
        label: tr!("shell-sign-out"),
        action: AccountAction::SignOut,
    });
    actions
}

/// A tab's glyph: its place's kind of library.
fn tab_icon(route: &Route) -> &'static str {
    match route {
        Route::Home => ICON_HOME,
        Route::Favorites | Route::FavoritesOf(_) => ICON_FAVORITE,
        Route::Library { collection_type, .. } => match collection_type {
            Some(CollectionType::Movies) => ICON_MOVIE,
            Some(CollectionType::TvShows) => ICON_TV,
            Some(CollectionType::Music) => ICON_MUSIC,
            Some(CollectionType::HomeVideos) => ICON_HOME_STORAGE,
            Some(CollectionType::BoxSets) => ICON_FOLDER,
            Some(CollectionType::Playlists) => ICON_PLAYLIST,
            _ => ICON_VIDEO_LIBRARY,
        },
        _ => ICON_VIDEO_LIBRARY,
    }
}

/// One cell of a phone's dock: a tab's index in the bar's tabs, or More for the libraries that
/// didn't fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DockCell {
    Tab(usize),
    More,
}

/// The dock's cells and their widths, filling `room`: all the tabs while they fit, otherwise
/// Home, as many libraries as fit, More and Favorites. The open tab is wider for its name.
/// Widths are estimated from character counts (see est_label_w).
fn dock_cells(tabs: &[(String, Route)], open: Option<usize>, room: f32, scale: f32) -> Vec<(DockCell, f32)> {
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
                let name_w = est_label_w(&tabs[index].0, scale);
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

/// The name New group gives the group: user, apostrophe s, group.
fn new_group_name(session: &crate::session::Session) -> String {
    tr!("shell-new-group-name", user = session.user.name.as_str())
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
fn group_status(state: GroupState, tokens: &Tokens) -> (String, rune::Color) {
    match state {
        GroupState::Playing => (tr!("shell-group-status-playing"), tokens.success),
        GroupState::Waiting => (tr!("shell-group-status-waiting"), tokens.warning),
        GroupState::Paused => (tr!("shell-group-status-paused"), tokens.ink_muted),
        GroupState::Idle => (tr!("shell-group-status-idle"), tokens.ink_muted),
    }
}

/// A duration as m:ss (h:mm:ss past the hour), for the cast bar and card.
fn fmt_dur(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Whether a bar that rides on the scroll is out of the way: the phone's bar slides down as the
/// page scrolls down and back up as it scrolls up; Spotlight's floating bar does the same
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
    /// How long the slide takes, in seconds (the spring on the bar's offset).
    const SLIDE: f32 = 0.2;

    /// Follows the page on top, `page`, and how it scrolled last frame. `room` is how far a
    /// page must scroll at all before the bar moves: one that would fit once the bar's room is
    /// given back would scroll back to its top and bring it up again.
    fn follow(&mut self, page: u64, scroll: Option<PageScroll>, room: f32) {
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

/// A page on the stack and the number that scopes its ids.
struct StackEntry {
    serial: u64,
    route: Route,
    page: Box<dyn Page>,
}

/// A page's StackEntry::serial. Counted for the whole process rather than per shell, so a page
/// never shares ids with an earlier one, not even with the last account's Home after a switch.
fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A popup menu to open from a context that has no app state (the bar's keyboard): the entries,
/// where it hangs, and what a pick does. The click paths open theirs at once; the app drains
/// this queue with Shell::take_pending_menu and opens it (see the module docs).
/// What picking a pending menu entry does.
pub(crate) type MenuPick = Box<dyn Fn(&mut State, usize) + Send + 'static>;

pub struct PendingMenu {
    pub anchor: String,
    pub entries: Vec<Entry>,
    pub opened: Opened,
    pub options: MenuOptions,
    /// Where a press opened it (window points): the kit menu anchors there. The shell
    /// queues only button menus, so this is None today.
    pub point: Option<(f32, f32)>,
    pub pick: MenuPick,
}

/// The shell state press handlers (which have the app state but no shell) and the shared view
/// both touch. Kept behind one RefCell so handlers can reach it through State::signed_in;
/// capture and poll, which own the shell outright, take it with get_mut.
#[derive(Default)]
struct Inner {
    syncplay_highlight: Option<Highlight>,
    /// The panel scrolls its queue to the highlighted entry next time it draws (noted here;
    /// the scroll itself is the page's container's, and approximating it is documented in
    /// syncplay_panel_view).
    syncplay_scroll: bool,
    cast_highlight: Option<CastEntry>,
    authorise: Option<AuthoriseDevice>,
    /// The bar search edit's text and focus to put back when the authorise dialog closes (the
    /// dialog borrows that edit while it is up).
    saved_search: Option<(String, bool)>,
    /// A handler closed the dialog: poll puts the saved search back.
    authorise_restore: bool,
    stop_cast_first: Option<StopCastFirst>,
    /// A phone's account menu: the saved accounts, read from the config when the menu opens.
    #[allow(dead_code)]
    accounts: Vec<SavedServer>,
    /// The page that came in by a tab switch, the side it comes from, and when: it drifts in
    /// from there while it fades in.
    tab_entry: Option<(u64, f32, Instant)>,
    /// A tab switch queued by a handler (through the nav requests): poll stamps the entry
    /// once the new top page is on the stack.
    pending_tab_side: Option<f32>,
    /// A handler asked for the bar search field: poll focuses it once the search page is up.
    pending_open_search: bool,
    /// The results page took the keyboard from the bar field: poll leaves the field.
    pending_leave_bar_search: bool,
    pending_menu: Option<PendingMenu>,
}

pub struct Shell {
    /// Never empty: Home is at the bottom, or Downloads offline.
    stack: Vec<StackEntry>,
    /// The player page, shown instead of the stack while something plays.
    player: Option<PlayerPage>,
    /// The keyboard is in the top bar's search field.
    pub keyboard_in_bar: bool,
    /// The top bar's search field (borrowed by the authorise dialog while it is up).
    pub search: TextEdit,
    /// The session is offline: Downloads is the only place, with no search, SyncPlay, cast
    /// button or dock. A session coming back online gets a new shell.
    online: bool,
    /// Wakes the UI: the shell's tasks and retry deadlines spawn through it.
    wake: Wake,
    /// The session client, for opening library pages (their loads need it at construction).
    client: jellyfin::Client,
    /// The user's library views, the bar's tabs after Home. Loaded when the shell opens; the
    /// tabs are just Home and Favorites until they arrive, or until a retry after a failure
    /// does.
    views: Vec<BaseItemDto>,
    views_load: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    views_started: bool,
    /// The views requests that failed in a row, for the retry's backoff.
    views_failures: u32,
    /// When to ask for the views again after a failure.
    views_retry: Deadline,
    update_check: Option<Task<Option<Update>>>,
    /// Whether the server has Quick Connect on, asked once when the shell opens: the account
    /// menu offers Authorise a device only when it does. None while it's unknown.
    quick_connect: Option<bool>,
    quick_connect_check: Option<Task<bool>>,
    quick_connect_started: bool,
    /// The bar that slides away while the page scrolls down.
    hiding: HidingBar,
    /// The layout size and text scale as last drawn (capture and poll have no Cx).
    size_cell: Cell<Size>,
    scale_cell: Cell<f32>,
    /// How the bar's tabs fitted its last drawing. The keyboard's walk follows what was drawn.
    tab_fit_cell: Cell<TabFit>,
    /// The room the dock's cells were laid out in last frame, for its More menu.
    dock_room_cell: Cell<f32>,
    /// The bar item the keyboard is on; None while the page has the keyboard.
    bar_key_cell: Cell<Option<BarItem>>,
    /// The SyncPlay and cast panels, hung from their buttons.
    syncplay_open: Cell<bool>,
    cast_open: Cell<bool>,
    inner: RefCell<Inner>,
}

impl Shell {
    /// The signed-in frame for a fresh session: the home page online, the downloads offline
    /// (the one page an offline session opens). `wake` is the app waker every task spawns
    /// through; the client-bound loads start on the first poll, which has the services.
    pub fn new(online: bool, wake: &Wake, client: jellyfin::Client) -> Self {
        let root = if online { Route::Home } else { Route::Downloads };
        let page = crate::views::open(root.clone(), &client, 0);
        Self {
            stack: vec![StackEntry {
                serial: next_serial(),
                route: root,
                page,
            }],
            client,
            player: None,
            keyboard_in_bar: false,
            search: TextEdit::new(""),
            online,
            wake: wake.clone(),
            views: Vec::new(),
            views_load: None,
            views_started: false,
            views_failures: 0,
            views_retry: Deadline::default(),
            update_check: Some(Task::spawn(wake, crate::update::check())),
            quick_connect: None,
            quick_connect_check: None,
            quick_connect_started: false,
            hiding: HidingBar::default(),
            size_cell: Cell::new(Size::Expanded),
            scale_cell: Cell::new(1.),
            tab_fit_cell: Cell::new(TabFit { shown: 0, more: false }),
            dock_room_cell: Cell::new(0.),
            bar_key_cell: Cell::new(None),
            syncplay_open: Cell::new(false),
            cast_open: Cell::new(false),
            inner: RefCell::new(Inner::default()),
        }
    }

    pub fn is_player(&self) -> bool {
        self.player.is_some()
    }

    /// The player page, for its handlers (they only ever get &mut State).
    pub(crate) fn player(&self) -> Option<&PlayerPage> {
        self.player.as_ref()
    }

    pub(crate) fn player_mut(&mut self) -> Option<&mut PlayerPage> {
        self.player.as_mut()
    }

    pub(crate) fn top(&self) -> Option<&(dyn Page + '_)> {
        self.stack.last().map(|entry| entry.page.as_ref())
    }

    pub(crate) fn top_mut(&mut self) -> Option<&mut (dyn Page + '_)> {
        match self.stack.last_mut() {
            Some(entry) => Some(entry.page.as_mut()),
            None => None,
        }
    }

    /// Whether a dialog or a shell panel is up over the pages: while one is, Rune's element
    /// handlers keep the keys (the app's capture stands aside except for the zoom), and the
    /// shell's own capture reads the dialog's and panels' keys first when it is reached.
    pub fn overlay_open(&self) -> bool {
        self.syncplay_open.get()
            || self.cast_open.get()
            || self
                .inner
                .try_borrow()
                .is_ok_and(|inner| inner.authorise.is_some() || inner.stop_cast_first.is_some())
    }

    /// Whether a text field owns the keyboard: the bar's search field (which the authorise
    /// dialog borrows while it is up), or the top page's own.
    pub fn text_focused(&self) -> bool {
        self.search.focused || self.top().is_some_and(|page| page.text_focused())
    }

    /// Puts the keyboard in the bar's search field, opening the results page where the page on
    /// top has no field of its own.
    /// A playback session started: the player takes the window (or a new session replaces the
    /// one showing), and the bar's keyboard and panels leave with the bar.
    pub fn player_started(&mut self) {
        self.player = Some(PlayerPage::new());
        self.bar_key_cell.set(None);
        self.syncplay_open.set(false);
        self.cast_open.set(false);
        self.keyboard_in_bar = false;
        if self.inner.get_mut().authorise.is_none() {
            self.search.focused = false;
        }
        let inner = self.inner.get_mut();
        inner.syncplay_highlight = None;
        inner.syncplay_scroll = false;
        inner.cast_highlight = None;
    }

    /// Playback ended for good: back to the page stack.
    pub fn player_ended(&mut self) {
        self.player = None;
        self.keyboard_in_bar = false;
    }

    /// Takes a menu queued from a context without the app state (the bar's keyboard), for the
    /// app to open at its next opportunity.
    pub fn take_pending_menu(&mut self) -> Option<PendingMenu> {
        self.inner.get_mut().pending_menu.take()
    }

    fn top_route(&self) -> Option<Route> {
        self.stack.last().map(|entry| entry.route.clone())
    }

    fn can_go_back(&self) -> bool {
        self.stack.len() > 1
    }

    /// The results page's place on the stack, if it's there.
    fn search_page(&self) -> Option<usize> {
        self.stack
            .iter()
            .rposition(|entry| matches!(entry.route, Route::Search))
    }

    fn top_is_search(&self) -> bool {
        self.search_page() == Some(self.stack.len() - 1)
    }

    fn route_in_stack(&self, route: &Route) -> bool {
        self.stack.iter().any(|entry| &entry.route == route)
    }

    /// The tabs of the bar, in order: Home, each of the user's library views, Favorites. None
    /// offline.
    fn tabs(&self) -> Vec<(String, Route)> {
        if !self.online {
            return Vec::new();
        }
        let mut tabs = vec![(tr!("shell-home"), Route::Home)];
        tabs.extend(self.views.iter().map(|view| (view.name.clone(), Route::for_item(view))));
        tabs.push((tr!("home-favorites"), Route::Favorites));
        tabs
    }

    /// How many tabs the bar's keyboard has: none on a phone (the dock's tabs are Rune's own
    /// controls) or offline, where the bar has no tabs.
    fn tab_count(&self) -> usize {
        if layout::compact(self.size_cell.get()) {
            return 0;
        }
        self.tabs().len()
    }

    /// How the tabs fit the bar's last drawing: all of them until it has drawn.
    fn tab_fit(&self, tabs: usize) -> TabFit {
        let drawn = self.tab_fit_cell.get();
        if drawn.shown == 0 && !drawn.more {
            TabFit::all(tabs.saturating_sub(2))
        } else {
            drawn
        }
    }

    /// The route of the tab that's open, if any: Home on Home, a library's while the page on
    /// top is its grid or a page opened from it, Favorites on Favorites. Nothing on Search, a
    /// person, Settings or Downloads.
    fn open_tab(&self) -> Option<Route> {
        self.tab_under(false)
    }

    /// The dock's open tab: open_tab, except that a person's page keeps the tab it was opened
    /// under, as an item's does (a phone's picked design), where the desktop bar's has none
    /// open.
    fn dock_tab(&self) -> Option<Route> {
        self.tab_under(true)
    }

    fn tab_under(&self, people: bool) -> Option<Route> {
        let opened =
            |route: &Route| matches!(route, Route::Item { .. }) || people && matches!(route, Route::Person { .. });
        let top = &self.stack.last().expect("the page stack is never empty").route;
        match top {
            Route::Home => Some(Route::Home),
            Route::Favorites | Route::FavoritesOf(_) => Some(Route::Favorites),
            Route::Library { .. } => Some(top.clone()),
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
            _ => None,
        }
    }

    fn push_stack(&mut self, route: Route) {
        let page = crate::views::open(route.clone(), &self.client, 0);
        self.stack.push(StackEntry {
            serial: next_serial(),
            route,
            page,
        });
    }

    /// Closes the top page, unless it's the root. Coming back to the results (from an item
    /// opened there) puts the keyboard in their field again.
    fn pop_page(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        if self.top_is_search() {
            self.focus_page_search(None);
        }
    }

    /// Opens the tab at `route`: Home closes every page above it, a library or Favorites goes
    /// back to it (its first page) if it's already open, otherwise opens it on top of Home.
    /// The page that was on top drifts in over the side the tab was picked from.
    fn go_to_tab(&mut self, route: Route) {
        self.bar_key_cell.set(None);
        let root = self.stack[0].route.clone();
        let tabs = self.tabs();
        let place =
            |route: Option<Route>| route.and_then(|route| tabs.iter().position(|(_, tab)| same_tab(tab, &route)));
        let from = place(self.open_tab());
        let keep = if same_tab(&route, &root) {
            1
        } else if self.stack.get(1).is_some_and(|entry| same_tab(&entry.route, &route)) {
            2
        } else {
            1
        };
        let old_top = self.stack.last().map(|entry| entry.serial);
        self.stack.truncate(keep);
        if keep == 1 && !same_tab(&route, &root) {
            self.push_stack(route);
        }
        let side = match (from, place(self.open_tab())) {
            (Some(from), Some(to)) if to > from => 1.,
            (Some(from), Some(to)) if to < from => -1.,
            _ => 0.,
        };
        let new_top = self.stack.last().map(|entry| entry.serial);
        let inner = self.inner.get_mut();
        inner.pending_tab_side = None;
        inner.tab_entry = match (old_top, new_top) {
            (Some(old), Some(new)) if old != new => Some((new, side, Instant::now())),
            _ => None,
        };
    }

    /// Puts the keyboard in the top page's own search field where it has one (Search,
    /// Settings), otherwise the bar's field over the results page.
    fn open_search_direct(&mut self, services: Option<&mut Services>) {
        if !self.online {
            return;
        }
        self.bar_key_cell.set(None);
        self.hiding.hidden = false;
        let own_field = self
            .top_mut()
            .is_some_and(|page| page.focus_search() || services.is_some_and(|s| page.focus_search_field(s)));
        if own_field {
            self.keyboard_in_bar = false;
            self.search.focused = false;
            if let Some(page) = self.top_mut() {
                page.hide_cursor();
            }
            return;
        }
        if !self.top_is_search() {
            self.push_stack(Route::Search);
        }
        self.keyboard_in_bar = true;
        self.search.focused = true;
        if let Some(page) = self.top_mut() {
            page.hide_cursor();
        }
    }

    /// Puts the keyboard in the top page's search field, for coming back to the results and
    /// for the results page handing Up from its first row back to its field.
    fn focus_page_search(&mut self, services: Option<&mut Services>) {
        self.bar_key_cell.set(None);
        self.hiding.hidden = false;
        if let Some(page) = self.top_mut() {
            page.hide_cursor();
        }
        let own_field = self
            .top_mut()
            .is_some_and(|page| page.focus_search() || services.is_some_and(|s| page.focus_search_field(s)));
        if own_field {
            self.keyboard_in_bar = false;
            self.search.focused = false;
        } else if self.top_is_search() {
            self.keyboard_in_bar = true;
            self.search.focused = true;
        }
    }

    /// Applies the nav requests pages and buttons queued since the last frame.
    pub fn apply_nav(&mut self, nav: &mut Vec<NavRequest>) {
        let requests: Vec<NavRequest> = std::mem::take(nav);
        for request in requests {
            match request {
                NavRequest::Push(route) => self.push_stack(route),
                NavRequest::Back => self.pop_page(),
                NavRequest::OpenSearch => self.open_search_direct(None),
            }
        }
        if let Some(side) = self.inner.get_mut().pending_tab_side.take()
            && let Some(top) = self.stack.last()
        {
            let serial = top.serial;
            self.inner.get_mut().tab_entry = Some((serial, side, Instant::now()));
        }
    }

    /// Polls the showing page (or the player), the shell's own loads (views, update check,
    /// Quick Connect), and applies queued navigation. Returns whether anything visible changed.
    pub fn poll(&mut self, services: &mut Services, nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let mut changed = !nav.is_empty();
        self.apply_nav(nav);

        // Handler-queued field and dialog housekeeping, applied here where the shell's own
        // fields can be set. The flags come out first, so the inner borrow is not held
        // across the shell's own field writes.
        let (pending_open, pending_leave, restore, tab_entry) = {
            let inner = self.inner.get_mut();
            let flags = (
                inner.pending_open_search,
                inner.pending_leave_bar_search,
                inner.authorise_restore,
                inner.tab_entry,
            );
            inner.pending_open_search = false;
            inner.pending_leave_bar_search = false;
            inner.authorise_restore = false;
            if let Some((_, _, since)) = inner.tab_entry
                && since.elapsed() >= TAB_ANIM
            {
                inner.tab_entry = None;
            }
            flags
        };
        if pending_open {
            self.keyboard_in_bar = true;
            self.search.focused = true;
            if let Some(page) = self.top_mut() {
                page.hide_cursor();
            }
            changed = true;
        }
        if pending_leave {
            self.keyboard_in_bar = false;
            self.search.focused = false;
            changed = true;
        }
        if restore {
            self.restore_search();
            changed = true;
        }
        if let Some((_, _, since)) = tab_entry {
            if since.elapsed() < TAB_ANIM {
                // The entering page drifts in by the clock: keep frames coming.
                tx.wake_after(Duration::from_millis(16));
            }
            changed = true;
        }

        changed |= self.poll_views(services);
        changed |= self.poll_update(services);
        changed |= self.poll_quick_connect(services);
        changed |= self.poll_authorise(services);

        // The hiding bar follows the top page's scroll (the player's page has none to ride).
        if self.player.is_none() {
            let serial = self.stack.last().expect("never empty").serial;
            let room = if layout::compact(self.size_cell.get()) {
                layout::PHONE_TOP_H + layout::PHONE_DOCK_ROOM
            } else {
                2. * FLOATING_H
            };
            let scroll = self.top().and_then(|page| page.page_scroll());
            let was_hidden = self.hiding.hidden;
            self.hiding.follow(serial, scroll, room);
            if self.bar_key_cell.get().is_some() {
                self.hiding.hidden = false;
            }
            changed |= self.hiding.hidden != was_hidden;
        }

        if let Some(player) = self.player.as_mut() {
            changed |= player.poll(services, nav, tx);
        } else if let Some(page) = self.top_mut() {
            changed |= page.poll(services, nav, tx);
        }
        changed
    }

    /// Takes the bar's library views when they arrive: the tabs after Home, in the server's
    /// order. A failure leaves the bar with Home and Favorites only and asks again, backing
    /// off, so the tabs come back on their own once the server answers.
    fn poll_views(&mut self, services: &Services) -> bool {
        let mut changed = false;
        if let Some(result) = self.views_load.as_mut().and_then(Task::poll) {
            self.views_load = None;
            changed = true;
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
        if self.online && !self.views_started {
            self.views_started = true;
            self.spawn_views(services);
        }
        if self.views_load.is_none() && self.online && self.views_retry.fire(&self.wake) {
            self.spawn_views(services);
        }
        changed
    }

    fn spawn_views(&mut self, services: &Services) {
        let client = services.session.client.clone();
        self.views_load = Some(Task::spawn(&self.wake, async move {
            client.user_views().await.map(|views| views.items)
        }));
    }

    /// When the update check finds a newer release, says so with a link to it.
    fn poll_update(&mut self, services: &mut Services) -> bool {
        let Some(result) = self.update_check.as_mut().and_then(Task::poll) else {
            return false;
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
            services.toast(toast);
        }
        true
    }

    /// The one Quick Connect check, started on the first poll: whether the server has it on
    /// gates the account menu's Authorise entry.
    fn poll_quick_connect(&mut self, services: &Services) -> bool {
        if self.online && !self.quick_connect_started {
            self.quick_connect_started = true;
            let client = services.session.client.clone();
            self.quick_connect_check = Some(Task::spawn(&self.wake, async move {
                client.quick_connect_enabled().await.unwrap_or(false)
            }));
        }
        let Some(result) = self.quick_connect_check.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.quick_connect_check = None;
        self.quick_connect = Some(result);
        true
    }

    /// The authorise dialog's request, when it finishes. Authorised closes it (and puts the
    /// bar search edit back); a refusal keeps it and refocuses the field.
    fn poll_authorise(&mut self, services: &mut Services) -> bool {
        let outcome = {
            let inner = self.inner.get_mut();
            match inner.authorise.as_mut() {
                Some(dialog) => {
                    let open = dialog.poll(services);
                    let refocus = open && dialog.take_focus();
                    Some((open, refocus))
                }
                None => None,
            }
        };
        let Some((open, refocus)) = outcome else {
            return false;
        };
        if !open {
            self.inner.get_mut().authorise = None;
            self.restore_search();
        } else if refocus {
            self.search.focused = true;
        }
        true
    }

    /// Puts the bar search edit back after the authorise dialog borrowed it.
    fn restore_search(&mut self) {
        if let Some((text, focused)) = self.inner.get_mut().saved_search.take() {
            self.search.text = text;
            self.search.focused = focused && self.keyboard_in_bar;
        }
    }

    /// Closes the authorise dialog (capture path) and puts the search edit back.
    fn close_authorise(&mut self) {
        self.inner.get_mut().authorise = None;
        self.restore_search();
    }

    /// Starts the authorise request for the typed code (capture path).
    fn start_authorise(&mut self, services: &Services) {
        let code = self.search.text.clone();
        let client = services.session.client.clone();
        let wake = self.wake.clone();
        if let Some(dialog) = self.inner.get_mut().authorise.as_mut() {
            dialog.start(&wake, client, &code);
        }
    }

    /// A captured key. Routing inside, in order: the player's keys while it shows; the
    /// authorise dialog's and the stop-cast question's keys while they are open; the
    /// SyncPlay and cast panels' keys while their panel is open; the bar's keys while the
    /// keyboard is in it; the top page's overlay and bound scope; then the shell's (in
    /// shell_key, the caller's next step). An Up the page leaves at its top edge moves into
    /// the bar, as the old shell did. Keys a dialog's or panel's field owns are left alone
    /// (false) so Rune's focus handling keeps them.
    pub fn capture_key(
        &mut self,
        services: &mut Services,
        nav: &mut Vec<NavRequest>,
        press: &Press,
        tx: &mut Tx,
    ) -> bool {
        if let Some(player) = self.player.as_mut() {
            if player.overlay_key(press, services, nav, tx) {
                return true;
            }
            if press
                .action(Scope::Player)
                .is_some_and(|action| player.on_key(action, services, nav, tx))
            {
                return true;
            }
            // Leaving the player stops playback; it closes when the session ends.
            if press.action(Scope::Shell) == Some(Action::Back) {
                services.stop_playback();
                return true;
            }
            return false;
        }

        // The authorise dialog: Esc closes, Enter authorises, the rest is the field's.
        {
            let inner = self.inner.get_mut();
            if inner.authorise.is_some() {
                let busy = inner.authorise.as_ref().is_some_and(|d| d.busy());
                let ready = crate::views::dialogs::code_ready(&self.search.text);
                return match crate::views::dialogs::authorise_key(press, ready, busy) {
                    Some(crate::views::dialogs::AuthoriseKey::Close) => {
                        let _ = inner;
                        self.close_authorise();
                        true
                    }
                    Some(crate::views::dialogs::AuthoriseKey::Submit) => {
                        let _ = inner;
                        self.start_authorise(services);
                        true
                    }
                    None => false,
                };
            }
            // The question before joining a SyncPlay group while casting: Enter stops the
            // cast first, and it holds the keyboard meanwhile. Esc is the kit dialog's
            // dismissal (its on_close clears this; capture stands aside for it).
            if inner.stop_cast_first.is_some() {
                if press.key == Key::Escape {
                    return false;
                }
                if press.key == Key::Enter {
                    let question = inner.stop_cast_first.take().expect("checked above");
                    let _ = inner;
                    services.stop_cast();
                    match question.action {
                        GroupAction::Join(id) => services.syncplay.join(id),
                        GroupAction::Create(name) => services.syncplay.create(name),
                    }
                }
                return true;
            }
        }

        if self.syncplay_open.get() {
            return self.syncplay_panel_key(services, nav, tx, press);
        }
        if self.cast_open.get() {
            return self.cast_panel_key(services, nav, tx, press);
        }

        // An item the bar lost (Back on the first page) can't keep the keyboard.
        if let Some(current) = self.bar_key_cell.get() {
            let tabs = self.tab_count();
            let fit = self.tab_fit(tabs);
            let items = bar_items(self.can_go_back(), self.online, services.cast.has_devices(), tabs, fit);
            if !items.contains(&current) {
                self.bar_key_cell.set(None);
            }
        }
        if self.bar_key_cell.get().is_some() {
            // The bar has the keys, so the page keeps still even for the ones the bar ignores.
            if let Some(action) = press.action(Scope::Browse) {
                self.bar_key_action(action, services, nav, tx);
            } else if let Some(action) = press.action(Scope::Shell) {
                match action {
                    Action::Back => self.leave_top_bar(services, nav, tx),
                    Action::OpenSearch => self.open_search_direct(Some(services)),
                    _ => {}
                }
            }
            return true;
        }

        // The bar search field: Esc leaves it for the page (cursor shown where it was), and
        // Enter or Down hands the keyboard to the results. Typing stays the field's.
        if self.keyboard_in_bar {
            match press.key {
                Key::Escape => {
                    self.keyboard_in_bar = false;
                    self.search.focused = false;
                    if let Some(page) = self.top_mut() {
                        page.on_key(Action::Move(Move::Down), services, nav, tx);
                    }
                    return true;
                }
                Key::Enter | Key::Down => {
                    if self.top_mut().is_some_and(|page| page.enter_results(services)) {
                        self.keyboard_in_bar = false;
                        self.search.focused = false;
                    }
                    return true;
                }
                _ => return false,
            }
        }

        // A page dialog's own keys, before the page's bound scope.
        if self
            .top_mut()
            .is_some_and(|page| page.overlay_key(press, services, nav, tx))
        {
            return true;
        }

        // A page's own field has the keyboard: its keys are the field's, not the page's
        // bound scope. (The shell's own fields above have already had their say.)
        if self.top().is_some_and(|page| page.text_focused()) {
            return false;
        }

        let Some(scope) = self.top().and_then(|page| page.scope()) else {
            // A page with no keyboard cursor of its own (Settings, Downloads): Up (and
            // Shift+Tab) leaves for the bar, which is how the bar's Back, tabs and buttons
            // are reached from there. A phone has no bar the keyboard walks.
            if !layout::compact(self.size_cell.get())
                && matches!(
                    press.action(Scope::BarEntry),
                    Some(Action::Move(Move::Up | Move::PrevSection))
                )
            {
                self.enter_top_bar(services.cast.has_devices());
                return true;
            }
            return false;
        };
        let Some(action) = press.action(scope) else {
            return false;
        };
        let used = self
            .top_mut()
            .is_some_and(|page| page.on_key(action, services, nav, tx));
        if used {
            return true;
        }
        match action {
            // The results page hands Up and Shift+Tab from its first row back to its field.
            Action::Move(Move::Up | Move::PrevSection) if self.top_is_search() => {
                self.focus_page_search(Some(services));
                true
            }
            // Up past the page's first row moves into the top bar.
            Action::Move(Move::Up) => {
                self.enter_top_bar(services.cast.has_devices());
                true
            }
            _ => false,
        }
    }

    /// Moves the keyboard into the top bar, from Up past the page's first row; the floating
    /// bar comes back into the window for it.
    fn enter_top_bar(&mut self, cast: bool) {
        let tabs = self.tab_count();
        let fit = self.tab_fit(tabs);
        let items = bar_items(self.can_go_back(), self.online, cast, tabs, fit);
        self.bar_key_cell
            .set(bar_step(&items, self.bar_key_cell.get(), 0, tabs, fit));
        self.hiding.hidden = false;
    }

    /// Back to the page from the bar, with its cursor shown where it was: a Down on the page
    /// only shows a hidden cursor, it doesn't move it.
    fn leave_top_bar(&mut self, services: &mut Services, nav: &mut Vec<NavRequest>, tx: &mut Tx) {
        self.bar_key_cell.set(None);
        if let Some(page) = self.top_mut() {
            page.on_key(Action::Move(Move::Down), services, nav, tx);
        }
    }

    /// A key in the top bar (keys.rs's Scope::Browse, which the bar borrows): along it,
    /// pressing what it's on, or back down to the page.
    fn bar_key_action(&mut self, action: Action, services: &mut Services, nav: &mut Vec<NavRequest>, tx: &mut Tx) {
        let tabs = self.tab_count();
        let fit = self.tab_fit(tabs);
        let items = bar_items(self.can_go_back(), self.online, services.cast.has_devices(), tabs, fit);
        match action {
            Action::Move(Move::Left) => {
                self.bar_key_cell
                    .set(bar_step(&items, self.bar_key_cell.get(), -1, tabs, fit));
            }
            Action::Move(Move::Right) => {
                self.bar_key_cell
                    .set(bar_step(&items, self.bar_key_cell.get(), 1, tabs, fit));
            }
            Action::Move(Move::Down) => self.leave_top_bar(services, nav, tx),
            // Up stays in the bar and Tab isn't the bar's; both are swallowed rather than
            // moving the page's cursor behind the bar's highlight.
            Action::Move(Move::Up | Move::NextSection | Move::PrevSection) => {}
            Action::Activate => {
                if let Some(item) = self.bar_key_cell.get() {
                    self.press_bar_item(item, services, nav, tx);
                }
            }
            _ => {}
        }
    }

    /// Does what a bar item does when it's pressed from the keyboard.
    fn press_bar_item(&mut self, item: BarItem, services: &mut Services, nav: &mut Vec<NavRequest>, tx: &mut Tx) {
        match item {
            BarItem::Back => {
                self.bar_key_cell.set(None);
                nav.push(NavRequest::Back);
            }
            BarItem::Tab(index) => {
                if let Some((_, route)) = self.tabs().get(index).cloned() {
                    self.go_to_tab(route);
                }
            }
            BarItem::More => {
                // No app state here to open the menu with: queue it for the app to open.
                let compact = layout::compact(self.size_cell.get());
                let pending = self.build_more_menu("bar-more", Opened::Keyboard, compact);
                self.inner.get_mut().pending_menu = Some(pending);
            }
            BarItem::Search => self.open_search_direct(Some(services)),
            BarItem::Cast => self.open_cast_panel(services, true),
            BarItem::SyncPlay => self.open_syncplay_panel(services, true),
            BarItem::Account => {
                let compact = layout::compact(self.size_cell.get());
                let pending = self.build_account_menu(services, compact, Opened::Keyboard);
                self.inner.get_mut().pending_menu = Some(pending);
            }
        }
        let _ = tx;
    }

    /// The SyncPlay panel's keys, read before the page's: Up and Down move the highlight,
    /// Enter picks, Alt+Up/Alt+Down move the highlighted queue entry, Delete removes it,
    /// Tab and the horizontal arrows stay in it, Backspace and Alt+Left close it like Esc,
    /// and Ctrl/Cmd+F closes it and opens the search box.
    fn syncplay_panel_key(
        &mut self,
        services: &mut Services,
        nav: &mut Vec<NavRequest>,
        tx: &mut Tx,
        press: &Press,
    ) -> bool {
        if press.action(Scope::Shell) == Some(Action::OpenSearch) {
            self.close_syncplay_panel();
            self.open_search_direct(Some(services));
            let _ = nav;
            return true;
        }
        // Sideways keys and Tab stay in the panel, so the keyboard behind can't take them.
        if matches!(press.key, Key::Tab) || (press.key == Key::Left || press.key == Key::Right) && !press.mods.alt {
            return true;
        }
        if press.action(Scope::Shell) == Some(Action::Back) {
            self.close_syncplay_panel();
            return true;
        }
        let entries = entries_of(&services.syncplay);
        // The queue can change under the highlight (another member edits it, or a removal just
        // landed): keep it on an entry that's there, and off Leave group or a Join row when
        // its own entry has gone.
        {
            let inner = self.inner.get_mut();
            resolve_highlight(&mut inner.syncplay_highlight, &entries);
        }
        let highlighted = self
            .inner
            .get_mut()
            .syncplay_highlight
            .as_ref()
            .map(|highlight| highlight.entry.clone());
        let position = highlighted
            .as_ref()
            .and_then(|entry| entries.iter().position(|candidate| candidate == entry));

        if press.mods.alt && (press.key == Key::Up || press.key == Key::Down) {
            let step = if press.key == Key::Up { -1 } else { 1 };
            if let Some(index) = position
                && let Some(MenuEntry::QueueEntry(id)) = entries.get(index).cloned()
                && move_target(&entries, index, step).is_some()
            {
                services.syncplay.move_entry(id, step);
                self.inner.get_mut().syncplay_scroll = true;
            }
            return true;
        }
        if press.key == Key::Delete {
            if let Some(MenuEntry::QueueEntry(id)) = highlighted.clone() {
                services.syncplay.remove_entry(id);
                // The highlight stays on the entry until the queue update takes it away; then
                // it falls back to a neighbouring queue entry, never to Leave group.
                self.inner.get_mut().syncplay_scroll = true;
            }
            return true;
        }
        if press.key == Key::Down || press.key == Key::Up {
            let step = if press.key == Key::Down { 1 } else { -1 };
            let inner = self.inner.get_mut();
            inner.syncplay_highlight =
                highlight_step(position, step, entries.len()).and_then(|index| Highlight::at(&entries, index));
            inner.syncplay_scroll = true;
            return true;
        }
        if press.key == Key::Enter {
            if let Some(entry) = highlighted {
                self.choose_syncplay_entry(entry, true, services, nav, tx);
            }
            return true;
        }
        // Nothing else is the panel's; it holds the keyboard while open.
        let _ = tx;
        true
    }

    /// Opens the SyncPlay panel under its button, with fresh groups from the server. From the
    /// keyboard the first entry is highlighted; from a click none is, until an arrow picks
    /// one, as the account menu does.
    fn open_syncplay_panel(&mut self, services: &mut Services, from_keyboard: bool) {
        let first = entries_of(&services.syncplay).into_iter().next();
        services.syncplay.refresh_groups();
        self.syncplay_open.set(true);
        let inner = self.inner.get_mut();
        inner.syncplay_highlight = if from_keyboard {
            first.map(|entry| Highlight { entry, index: 0 })
        } else {
            None
        };
        inner.syncplay_scroll = true;
    }

    fn close_syncplay_panel(&mut self) {
        self.syncplay_open.set(false);
        let inner = self.inner.get_mut();
        inner.syncplay_highlight = None;
        inner.syncplay_scroll = false;
    }

    /// Does what a SyncPlay entry says. Shuffle and repeat leave the panel open, to see the
    /// change; anything else closes it, and a choice made with the keyboard gives the keyboard
    /// back to the page.
    fn choose_syncplay_entry(
        &mut self,
        entry: MenuEntry,
        from_keyboard: bool,
        services: &mut Services,
        nav: &mut Vec<NavRequest>,
        tx: &mut Tx,
    ) {
        match entry {
            MenuEntry::ToggleShuffle => return services.syncplay.toggle_shuffle(),
            MenuEntry::CycleRepeat => return services.syncplay.cycle_repeat(),
            _ => {}
        }
        self.close_syncplay_panel();
        if from_keyboard {
            self.leave_top_bar(services, nav, tx);
        }
        match entry {
            MenuEntry::JoinGroup(id) if services.is_casting() => {
                self.inner.get_mut().stop_cast_first = Some(StopCastFirst {
                    action: GroupAction::Join(id),
                });
            }
            MenuEntry::NewGroup if services.is_casting() => {
                let name = new_group_name(&services.session);
                self.inner.get_mut().stop_cast_first = Some(StopCastFirst {
                    action: GroupAction::Create(name),
                });
            }
            MenuEntry::JoinGroup(id) => services.syncplay.join(id),
            MenuEntry::NewGroup => {
                let name = new_group_name(&services.session);
                services.syncplay.create(name);
            }
            MenuEntry::QueueEntry(id) => services.syncplay.play_entry(id),
            MenuEntry::LeaveGroup => services.syncplay.leave(),
            MenuEntry::ToggleShuffle | MenuEntry::CycleRepeat => {}
        }
    }

    /// The cast panel's keys, read before the page's as the SyncPlay panel's are: Up and Down
    /// move the highlight, Enter picks, Backspace and Alt+Left close it like Esc, and Tab and
    /// the horizontal arrows stay in it.
    fn cast_panel_key(
        &mut self,
        services: &mut Services,
        nav: &mut Vec<NavRequest>,
        tx: &mut Tx,
        press: &Press,
    ) -> bool {
        if matches!(press.key, Key::Tab) || (press.key == Key::Left || press.key == Key::Right) && !press.mods.alt {
            return true;
        }
        if press.action(Scope::Shell) == Some(Action::Back) {
            self.close_cast_panel();
            return true;
        }
        let entries = cast_entries(&services.cast);
        let position = self
            .inner
            .get_mut()
            .cast_highlight
            .as_ref()
            .and_then(|entry| entries.iter().position(|candidate| candidate == entry));
        if press.key == Key::Down || press.key == Key::Up {
            let step = if press.key == Key::Down { 1 } else { -1 };
            self.inner.get_mut().cast_highlight =
                highlight_step(position, step, entries.len()).and_then(|index| entries.get(index).cloned());
            return true;
        }
        if press.key == Key::Enter {
            if let Some(entry) = position.and_then(|index| entries.get(index).cloned()) {
                self.choose_cast_entry(entry, true, services, nav, tx);
            }
            return true;
        }
        true
    }

    /// Opens the cast panel under its button. From the keyboard the first entry is highlighted.
    fn open_cast_panel(&mut self, services: &Services, from_keyboard: bool) {
        self.cast_open.set(true);
        self.inner.get_mut().cast_highlight = if from_keyboard {
            cast_entries(&services.cast).into_iter().next()
        } else {
            None
        };
    }

    fn close_cast_panel(&mut self) {
        self.cast_open.set(false);
        self.inner.get_mut().cast_highlight = None;
    }

    /// Does what a cast entry says, closing the panel; a choice made with the keyboard gives
    /// the keyboard back to the page. The now-playing card goes back to the player, which is
    /// the app's to open (the PlaybackStarted event the app drains into player_started).
    fn choose_cast_entry(
        &mut self,
        entry: CastEntry,
        from_keyboard: bool,
        services: &mut Services,
        nav: &mut Vec<NavRequest>,
        tx: &mut Tx,
    ) {
        self.close_cast_panel();
        if from_keyboard {
            self.leave_top_bar(services, nav, tx);
        }
        match entry {
            CastEntry::NowPlaying => services.events.push(AppEvent::PlaybackStarted),
            CastEntry::Device(id) => services.start_cast(&id),
            CastEntry::Stop => services.stop_cast(),
            CastEntry::Disconnect => services.disconnect_cast(),
        }
    }

    /// The shell's own keys after the page: Back pops (or leaves the search field), OpenSearch
    /// focuses the bar's field. Returns whether it acted.
    pub fn shell_key(&mut self, _nav: &mut Vec<NavRequest>, press: &Press) -> bool {
        match press.action(Scope::Shell) {
            Some(Action::Back) => {
                if self.keyboard_in_bar {
                    self.keyboard_in_bar = false;
                    self.search.focused = false;
                    true
                } else if self.stack.len() > 1 {
                    self.pop_page();
                    true
                } else {
                    false
                }
            }
            Some(Action::OpenSearch) => {
                self.open_search_direct(None);
                true
            }
            _ => false,
        }
    }

    /// Text typed with no field owning the keyboard, for the top page's letter jump.
    pub fn on_text(&mut self, services: &mut Services, nav: &mut Vec<NavRequest>, tx: &mut Tx, press: &Press) -> bool {
        if self.player.is_some()
            || self.bar_key_cell.get().is_some()
            || self.syncplay_open.get()
            || self.cast_open.get()
            || self.inner.get_mut().authorise.is_some()
        {
            return false;
        }
        let Some(c) = press.typed_char() else {
            return false;
        };
        let text = c.to_string();
        self.top_mut()
            .is_some_and(|page| page.on_text(&text, services, nav, tx))
    }

    // -- menus built for the popup system -----------------------------------------------

    /// The account menu as a popup menu hung from its button: a phone's lists the saved
    /// accounts to switch between, the desktop's offers Switch user instead. The pick closure
    /// carries the actions (and, on a phone, the accounts) with it.
    fn build_account_menu(&self, services: &Services, compact: bool, opened: Opened) -> PendingMenu {
        let mut entries: Vec<Entry> = Vec::new();
        let mut actions: Vec<AccountAction> = Vec::new();
        let mut accounts: Vec<SavedServer> = Vec::new();
        let (width, anchor) = if compact {
            accounts = Config::load().accounts;
            let current = services.session.account_key();
            for (index, account) in accounts.iter().enumerate() {
                let server = account.server_name.clone().unwrap_or_else(|| account.url.clone());
                entries.push(
                    Entry::new(account.username.clone())
                        .detail(server)
                        .checked(account.credential_account() == current),
                );
                actions.push(AccountAction::Account(index));
            }
            entries.push(Entry::new(tr!("shell-downloads")).separated());
            actions.push(AccountAction::Downloads);
            if self.online && self.quick_connect == Some(true) {
                entries.push(Entry::new(tr!("shell-authorise-device")));
                actions.push(AccountAction::AuthoriseDevice);
            }
            entries.push(Entry::new(tr!("shell-add-account")).separated());
            actions.push(AccountAction::AddAccount);
            entries.push(Entry::new(tr!("shell-settings")).separated());
            actions.push(AccountAction::Settings);
            entries.push(Entry::new(tr!("shell-sign-out")));
            actions.push(AccountAction::SignOut);
            (COMPACT_ACCOUNT_MENU_W, "phone-account")
        } else {
            for entry in account_actions(self.online, self.quick_connect) {
                entries.push(Entry::new(entry.label).icon(entry.icon, true));
                actions.push(entry.action);
            }
            (ACCOUNT_MENU_W, "bar-account")
        };
        PendingMenu {
            anchor: anchor.to_owned(),
            entries,
            opened,
            options: MenuOptions {
                width: Some(width),
                hung: true,
                align_end: true,
                kit_trigger: true,
                ..Default::default()
            },
            point: None,
            pick: Box::new(move |st: &mut State, index: usize| {
                if let Some(action) = actions.get(index).copied() {
                    st.shell_choose_account(action, accounts.clone());
                }
            }),
        }
    }

    /// The hidden-tabs (More) menu: the libraries the bar or dock had no room for, the open
    /// one marked. Keyed by the tab, not the row, so a resize keeps the highlight on its
    /// library.
    fn build_more_menu(&self, anchor: &str, opened: Opened, compact: bool) -> PendingMenu {
        let tabs = self.tabs();
        let hidden: Vec<usize> = if compact {
            let open_index = self
                .dock_tab()
                .and_then(|open| tabs.iter().position(|(_, route)| same_tab(&open, route)));
            let room = self.dock_room_cell.get();
            let cells = dock_cells(&tabs, open_index, room, self.scale_cell.get());
            (1..tabs.len().saturating_sub(1))
                .filter(|index| !cells.iter().any(|(cell, _)| *cell == DockCell::Tab(*index)))
                .collect()
        } else {
            let fit = self.tab_fit(tabs.len());
            let libs = tabs.len().saturating_sub(2);
            (fit.shown + 1..=libs).collect()
        };
        let open = if compact { self.dock_tab() } else { self.open_tab() };
        let entries: Vec<Entry> = hidden
            .iter()
            .map(|&index| {
                let (name, route) = &tabs[index];
                let checked = open.as_ref().is_some_and(|open| same_tab(open, route));
                Entry::new(name.clone()).keyed(format!("tab:{index}")).checked(checked)
            })
            .collect();
        PendingMenu {
            anchor: anchor.to_owned(),
            entries,
            opened,
            options: MenuOptions {
                width: Some(ACCOUNT_MENU_W),
                hung: true,
                align_end: true,
                title: Some(tr!("shell-more-tabs")),
                kit_trigger: true,
                ..Default::default()
            },
            point: None,
            pick: Box::new(move |st: &mut State, index: usize| {
                if let Some(&tab_index) = hidden.get(index)
                    && let Some((_, route)) = tabs.get(tab_index)
                {
                    st.shell_go_tab(route.clone());
                }
            }),
        }
    }

    // -- drawing ------------------------------------------------------------------------

    /// Draws the frame: the backdrop gradient, the top page under the floating bar (or a
    /// phone's top row and dock), the panels and dialogs over it, and the player taking the
    /// window while something plays.
    pub fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let t = s.tokens(cx);
        let scale = s.text_scale(cx);
        let size = s.layout_size(cx);
        self.size_cell.set(size);
        self.scale_cell.set(scale);
        let animated = s.animations(cx);
        if let Some(player) = &self.player {
            // Android's player draws its own surface under the window: leave the frame
            // transparent over the video's rectangle, or the fill would cover it.
            let mut frame = col().key("player-page").w_full().h_full().child(player.view(s, cx));
            if !player.video_draws_itself() {
                frame = frame.fill(crate::theme::over_video::BACKDROP);
            }
            return frame;
        }
        let services = s.services();
        let compact = layout::compact(size);
        let (win_w, win_h) = cx.window_size();

        let page_view = self.top().map_or_else(el, |page| page.view(s, cx));
        let cast_shows = services.cast.casting().is_some_and(cast_has_item);
        let mut page_wrap = el()
            .key("page")
            .w_full()
            .h_full()
            .pb(if cast_shows { cast_room(compact) } else { 0. })
            .child(page_view)
            .on_any_press(|st: &mut State, _btn, _ev, _tx| {
                // A press anywhere on the page hides the browse cursor, as egui did.
                if let Some((page, _, _)) = st.top_page_mut() {
                    page.hide_cursor();
                }
            });
        // A tab switch's page drifts in from its side and fades in (no leaving page is kept:
        // the switch restacks at once, as the brief allows).
        if let Some((serial, side, since)) = self.inner.borrow().tab_entry
            && self.stack.last().is_some_and(|entry| entry.serial == serial)
        {
            let t = (since.elapsed().as_secs_f32() / TAB_ANIM.as_secs_f32()).clamp(0., 1.);
            let ease = t * t * (3. - 2. * t);
            if t < 1. {
                page_wrap = page_wrap
                    .offset(side * 36. * (1. - ease), 0.)
                    .opacity(0.15 + 0.85 * ease);
            }
        }

        let bar = if compact {
            self.phone_frame(s, cx, services, &t, scale, animated, win_w, win_h)
        } else {
            self.floating_bar(s, services, &t, scale, size, animated, win_w)
        };

        let mut root = el()
            .key("shell")
            .w_full()
            .h_full()
            .gradient(t.backdrop_top, t.backdrop_bottom)
            .child(page_wrap)
            .child(bar);

        if self.syncplay_open.get() {
            let anchor = if compact { "phone-syncplay" } else { "bar-syncplay" };
            root = root.child(self.syncplay_panel_view(anchor, services, &t, scale));
        }
        if self.cast_open.get() {
            let anchor = if compact { "phone-cast" } else { "bar-cast" };
            root = root.child(self.cast_panel_view(anchor, services, &t, scale));
        }
        if cast_shows {
            root = root.child(self.now_casting_bar(s, services, &t, scale, size, win_w, win_h));
        }
        {
            let inner = self.inner.borrow();
            if let Some(dialog) = inner.authorise.as_ref() {
                // A modal kit dialog in the kit layer: Escape, a click outside and
                // the close button reach shell_authorise_cancel through its on_close
                // (the app's capture stands aside for Escape; see app::on_key_capture).
                dialog.mount(s, cx, &self.search);
            }
            if inner.stop_cast_first.is_some() {
                let _ = inner;
                self.stop_cast_dialog(s, cx, services, &t, scale);
            }
        }
        root
    }

    /// The bar's frosted look over a page picture: a translucent surface disc.
    fn frost_colours(t: &Tokens) -> Colours {
        Colours {
            circle: t.surface.alpha(0.65),
            ink: t.ink,
            ink_hover: t.ink,
            on: t.brand,
        }
    }

    /// A bar round button (frosted, so its disc reads over the page).
    #[allow(clippy::too_many_arguments)]
    fn bar_button(
        &self,
        icon: &str,
        label: &str,
        size: f32,
        on: Option<bool>,
        enabled: bool,
        t: &Tokens,
        scale: f32,
    ) -> El {
        round_button::icon_button(
            icon,
            label,
            size,
            BAR_GLYPH * scale,
            on,
            true,
            enabled,
            Some(Self::frost_colours(t)),
            t,
            scale,
        )
    }

    /// The account button: the user's avatar, opening the account menu under it.
    #[allow(clippy::too_many_arguments)]
    fn account_button(
        &self,
        s: &State,
        services: &Services,
        t: &Tokens,
        scale: f32,
        btn: f32,
        filled: bool,
        anchor: &'static str,
    ) -> El {
        let name = &services.session.user.name;
        let tooltip = match &services.session.server.server_name {
            Some(server) => tr!("shell-account-on", name = name.as_str(), server = server.as_str()),
            None => name.clone(),
        };
        let mut button = round_button::avatar_button(name, &tooltip, btn, filled, t, scale).key(anchor);
        if self.bar_key_cell.get() == Some(BarItem::Account) {
            button = button.border(2.0, t.brand);
        }
        let button = button.on_press(|st: &mut State| st.shell_open_account(Opened::Pointer));
        popup::kit_trigger(s, anchor, button, t, scale)
    }

    /// The SyncPlay button: lit while in a group, opening the panel under it.
    fn syncplay_button(
        &self,
        services: &Services,
        t: &Tokens,
        scale: f32,
        btn: f32,
        anchor: &'static str,
        compact: bool,
    ) -> El {
        let _ = compact;
        let on = services.in_group();
        let mut button = self
            .bar_button(ICON_GROUPS, &tr!("shell-syncplay"), btn, Some(on), true, t, scale)
            .key(anchor);
        if self.bar_key_cell.get() == Some(BarItem::SyncPlay) {
            button = button.border(2.0, t.brand);
        }
        button.on_press(|st: &mut State| st.shell_toggle_syncplay())
    }

    /// The cast button, while there's a TV to cast to: lit while casting, and off (saying why)
    /// in a SyncPlay group.
    fn cast_button(&self, services: &Services, t: &Tokens, scale: f32, btn: f32, anchor: &'static str) -> El {
        let casting = services.is_casting();
        let icon = if casting { ICON_CAST_CONNECTED } else { ICON_CAST };
        let label = if casting {
            tr!("cast-button-casting")
        } else if services.in_group() {
            tr!("cast-button-off-in-group")
        } else {
            tr!("cast-button")
        };
        let enabled = casting || !services.in_group();
        let mut button = self
            .bar_button(icon, &label, btn, Some(casting), enabled, t, scale)
            .key(anchor);
        if self.bar_key_cell.get() == Some(BarItem::Cast) {
            button = button.border(2.0, t.brand);
        }
        button.on_press(|st: &mut State| st.shell_toggle_cast())
    }

    /// The search button: the bar's field, or the page's own where it has one.
    fn search_button(&self, t: &Tokens, scale: f32, btn: f32) -> El {
        let mut button = self
            .bar_button(ICON_SEARCH, &tr!("shell-search"), btn, None, true, t, scale)
            .key("bar-search-button");
        if self.bar_key_cell.get() == Some(BarItem::Search) {
            button = button.border(2.0, t.brand);
        }
        button.on_press(|st: &mut State| st.shell_open_search())
    }

    /// The bar's search field, wired to the results page: typing sets its term, Enter or Down
    /// (its submit) hands it the keyboard.
    fn search_field(&self, t: &Tokens, scale: f32) -> El {
        field::single_line(
            "bar-search",
            &tr!("shell-search"),
            &self.search,
            |st: &mut State| {
                st.shell_search_notify();
                st.shell_search_mut()
            },
            &tr!("shell-search"),
            crate::keyboard::Kind::Search,
            t,
            scale,
            Some(round_button::glyph(ICON_SEARCH, 18. * scale, t.ink_muted, true)),
            None,
            |st: &mut State, _tx: &mut Tx| st.shell_search_enter(),
        )
    }

    /// Back, or the app icon where there's nowhere to go back to: a masthead that never moves.
    fn back_or_logo(&self, t: &Tokens, scale: f32, animated: bool, btn: f32) -> El {
        if self.can_go_back() {
            let mut button = self
                .bar_button(ICON_BACK, &tr!("shell-back"), btn, None, true, t, scale)
                .key("bar-back");
            if self.bar_key_cell.get() == Some(BarItem::Back) {
                button = button.border(2.0, t.brand);
            }
            button.on_press(|st: &mut State| {
                st.signed_in().shell.bar_key_cell.set(None);
                st.nav.push(NavRequest::Back);
            })
        } else {
            el().key("bar-logo").size(btn, btn).center().child(mascot::show(
                mascot::Face::Cute,
                FLOATING_LOGO,
                animated,
                scale,
            ))
        }
    }

    /// Spotlight's floating bar over the page: Back (or the logo) at the left, the tabs in a
    /// frosted pill in the middle (or the search field while the keyboard is in it), and
    /// Search, SyncPlay, the cast button and the account at the right. It takes no room from
    /// the page and slides up out of the window while the page scrolls down.
    #[allow(clippy::too_many_arguments)]
    fn floating_bar(
        &self,
        s: &State,
        services: &Services,
        t: &Tokens,
        scale: f32,
        size: Size,
        animated: bool,
        win_w: f32,
    ) -> El {
        let btn = if size == Size::Medium {
            layout::TARGET
        } else {
            BAR_BUTTON
        };
        let cast = services.cast.has_devices();
        let n_right: usize = 1 + if self.online { 2 + usize::from(cast) } else { 0 };
        let right_w = n_right as f32 * btn + (n_right - 1) as f32 * 8.;
        let left = row()
            .key("bar-left")
            .w(right_w)
            .h(FLOATING_H)
            .gap(8.)
            .center_y()
            .child(self.back_or_logo(t, scale, animated, BAR_BUTTON));
        let right = {
            let mut cluster = row()
                .key("bar-right")
                .w(right_w)
                .h(FLOATING_H)
                .gap(8.)
                .center_y()
                .justify_end();
            if self.online {
                cluster = cluster.child(self.search_button(t, scale, btn));
                cluster = cluster.child(self.syncplay_button(services, t, scale, btn, "bar-syncplay", false));
                if cast {
                    cluster = cluster.child(self.cast_button(services, t, scale, btn, "bar-cast"));
                }
            }
            cluster = cluster.child(self.account_button(s, services, t, scale, btn, true, "bar-account"));
            cluster
        };
        let centre = if self.keyboard_in_bar {
            el().key("bar-search-zone")
                .grow(1.0)
                .center_y()
                .child(self.search_field(t, scale))
        } else if self.online {
            // The pill is centred on the window: the mirrored left cluster keeps it there, and
            // the nearer cluster caps its room (the room between the clusters, less margins).
            let room = (win_w - 2. * FLOATING_INSET - 2. * right_w - 2. * TAB_SIDE_GAP).max(0.);
            el().key("bar-tabs-zone")
                .grow(1.0)
                .center()
                .child(self.tabs_pill(s, t, scale, room))
        } else {
            el().key("bar-tabs-zone").grow(1.0)
        };
        row()
            .key("floating-bar")
            .absolute(0., 0.)
            .w_full()
            .h(FLOATING_H)
            .px(FLOATING_INSET)
            .gap(8.)
            .center_y()
            .offset(0., if self.hiding.hidden { -FLOATING_H } else { 0. })
            .motion(Spring::new(HidingBar::SLIDE, 0.))
            .child(left)
            .child(centre)
            .child(right)
    }

    /// The tabs' frosted pill in the bar's middle: Home, the libraries that fit, More while
    /// some are hidden, then Favorites. The open tab is the brand pill.
    fn tabs_pill(&self, s: &State, t: &Tokens, scale: f32, room: f32) -> El {
        let tabs = self.tabs();
        if tabs.is_empty() {
            return el().key("tabs-pill-empty");
        }
        let labels: Vec<String> = tabs.iter().map(|(name, _)| name.clone()).collect();
        let fit = fit_tabs(&labels, room, scale);
        self.tab_fit_cell.set(fit);
        self.tabs_pill_with(s, &tabs, fit, t, scale)
    }

    fn tabs_pill_with(&self, s: &State, tabs: &[(String, Route)], fit: TabFit, t: &Tokens, scale: f32) -> El {
        let libs = tabs.len().saturating_sub(2);
        let open = self.open_tab();
        let keyboard = self.bar_key_cell.get();
        let mut pill = row()
            .key("tabs-pill")
            .h(TAB_H)
            .px(TAB_INSET)
            .gap(0.)
            .center_y()
            .radius(TAB_H / 2.)
            .fill(t.surface.alpha(0.65))
            .border(1., t.surface_border);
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
        for (tab, name) in drawn {
            let (index, on, focused) = match tab {
                Some(index) => {
                    let is_on = tabs
                        .get(index)
                        .is_some_and(|(_, route)| open.as_ref().is_some_and(|open| same_tab(open, route)));
                    (Some(index), is_on, keyboard == Some(BarItem::Tab(index)))
                }
                None => (None, false, keyboard == Some(BarItem::More)),
            };
            let colour = if on { t.brand_foreground } else { t.ink };
            let mut cell = el()
                .key(match index {
                    Some(i) => format!("bar-tab-{i}"),
                    None => "bar-more".to_owned(),
                })
                .h(TAB_H - 2. * TAB_INSET)
                .px(TAB_PAD)
                .radius(TAB_H / 2. - TAB_INSET)
                .center()
                .role("tab")
                .label(name.clone());
            if on {
                cell = cell.fill(t.brand);
            } else if focused {
                cell = cell.fill(t.inset_hover);
            }
            let text_el = text(name.clone()).font(text_style::style("sm", scale)).color(colour);
            cell = match index {
                Some(i) => {
                    let route = tabs[i].1.clone();
                    cell.child(text_el)
                        .on_press(move |st: &mut State| st.shell_go_tab(route.clone()))
                }
                None => cell
                    .child(
                        row()
                            .key("more-cell-content")
                            .gap(2.)
                            .center_y()
                            .child(text_el)
                            .child(round_button::glyph(ICON_EXPAND_MORE, 18. * scale, colour, true)),
                    )
                    .on_press(|st: &mut State| st.shell_open_more("bar-more", Opened::Pointer)),
            };
            if index.is_none() {
                cell = popup::kit_trigger(s, "bar-more", cell, t, scale);
            }
            pill = pill.child(cell);
        }
        pill
    }

    /// A phone's frame over the page: its floating top row of a mascot (or Back) and the round
    /// buttons, and the frosted dock at the bottom. Both slide with the hiding bar.
    #[allow(clippy::too_many_arguments)]
    fn phone_frame(
        &self,
        s: &State,
        cx: &mut Cx<State>,
        services: &Services,
        t: &Tokens,
        scale: f32,
        animated: bool,
        win_w: f32,
        win_h: f32,
    ) -> El {
        let top = self.phone_top_row(s, cx, services, t, scale, animated);
        let dock = if self.online && cx.keyboard_inset() <= 0. {
            self.phone_dock(s, services, t, scale, win_w, win_h)
        } else {
            el().key("phone-dock-none")
        };
        el().key("phone-frame")
            .absolute(0., 0.)
            .w_full()
            .h_full()
            .child(top)
            .child(dock)
    }

    fn phone_top_row(
        &self,
        s: &State,
        cx: &mut Cx<State>,
        services: &Services,
        t: &Tokens,
        scale: f32,
        animated: bool,
    ) -> El {
        let on_tab = self
            .top_route()
            .is_some_and(|route| self.tabs().iter().any(|(_, tab)| same_tab(&route, tab)));
        let mut top_row = row()
            .key("phone-top-row")
            .absolute(0., 0.)
            .w_full()
            .h(layout::PHONE_TOP_H)
            .px(PHONE_SIDE)
            .gap(8.)
            .center_y()
            .offset(0., if self.hiding.hidden { -layout::PHONE_TOP_H } else { 0. })
            .motion(Spring::new(HidingBar::SLIDE, 0.));
        if self.can_go_back() && !on_tab {
            top_row = top_row.child(self.back_or_logo(t, scale, animated, PHONE_BUTTON));
        } else {
            top_row = top_row.child(
                el().key("phone-logo")
                    .size(PHONE_BUTTON, PHONE_BUTTON)
                    .center()
                    .child(mascot::show(mascot::Face::Cute, FLOATING_LOGO, animated, scale)),
            );
        }
        // The page's own field (the search page's) or the bar's takes the rest of the row,
        // with the buttons beside it gone: it's what the row is for while it's open.
        if let Some(field_el) = self.top().and_then(|page| page.phone_top_row(s, cx)) {
            return top_row.child(el().key("phone-top-field").grow(1.0).child(field_el));
        }
        if self.keyboard_in_bar {
            return top_row.child(
                el().key("phone-search-zone")
                    .grow(1.0)
                    .child(self.search_field(t, scale)),
            );
        }
        let mut right = row().key("phone-top-right").gap(8.).center_y();
        if self.online {
            right = right.child(self.search_button(t, scale, PHONE_BUTTON));
            right = right.child(self.syncplay_button(services, t, scale, PHONE_BUTTON, "phone-syncplay", true));
            if services.cast.has_devices() {
                right = right.child(self.cast_button(services, t, scale, PHONE_BUTTON, "phone-cast"));
            }
        } else {
            right = right.child(
                el().key("offline-tag")
                    .h(28.)
                    .px(10.)
                    .radius(14.)
                    .fill(t.inset)
                    .border(1., t.surface_border)
                    .center_y()
                    .child(
                        row()
                            .key("offline-tag-row")
                            .gap(6.)
                            .center_y()
                            .child(round_button::glyph(ICON_CLOUD_OFF, 16. * scale, t.ink_muted, true))
                            .child(
                                text(tr!("shell-offline"))
                                    .font(text_style::style("xs", scale))
                                    .color(t.ink_muted),
                            ),
                    ),
            );
        }
        right = right.child(self.account_button(s, services, t, scale, PHONE_BUTTON, false, "phone-account"));
        top_row.child(el().key("phone-top-spacer").grow(1.0)).child(right)
    }

    /// A phone's dock: a frosted pill floating 8 above the gesture bar, 24 in from each side,
    /// 60 tall, radius 30, with a soft shadow. Its tabs are the desktop bar's; the open one is
    /// a brand pill with its icon and name, the rest icons in ink_muted, sharing the width.
    /// Libraries that don't fit fold into More, which opens a menu of them.
    fn phone_dock(&self, s: &State, services: &Services, t: &Tokens, scale: f32, win_w: f32, win_h: f32) -> El {
        let _ = services;
        let tabs = self.tabs();
        if tabs.is_empty() {
            return el().key("phone-dock-empty").absolute(0., 0.);
        }
        let open = self.dock_tab();
        let open_index = open
            .as_ref()
            .and_then(|open| tabs.iter().position(|(_, route)| same_tab(open, route)));
        let room = win_w - 2. * PHONE_DOCK_SIDE - 2. * PHONE_DOCK_INSET;
        self.dock_room_cell.set(room);
        let cells = dock_cells(&tabs, open_index, room, scale);
        let mut pill = row()
            .key("dock-pill")
            .w_full()
            .h(layout::PHONE_DOCK_H)
            .px(PHONE_DOCK_INSET)
            .gap(PHONE_TAB_GAP)
            .center()
            .radius(30.)
            .fill(t.surface.alpha(0.65))
            .border(1., t.surface_border)
            .shadow(8.0, 24.0, t.surface_shadow);
        for (cell, width) in &cells {
            match cell {
                DockCell::Tab(index) => {
                    let (name, route) = &tabs[*index];
                    let on = Some(*index) == open_index;
                    let glyph = tab_icon(route);
                    let mut tab = el()
                        .key(format!("dock-tab-{index}"))
                        .w(*width)
                        .h(PHONE_TAB_H)
                        .radius(24.)
                        .center()
                        .role("tab")
                        .label(name.clone());
                    if on {
                        tab = tab.fill(t.brand).child(
                            row()
                                .key("dock-tab-open-row")
                                .gap(8.)
                                .center_y()
                                .child(round_button::glyph(
                                    glyph,
                                    PHONE_TAB_ICON * scale,
                                    t.brand_foreground,
                                    true,
                                ))
                                .child(
                                    text(name.clone())
                                        .font(text_style::style("sm", scale))
                                        .color(t.brand_foreground)
                                        .truncate(),
                                ),
                        );
                    } else {
                        tab = tab.child(round_button::glyph(glyph, PHONE_TAB_ICON * scale, t.ink_muted, true));
                    }
                    let route = route.clone();
                    pill = pill.child(tab.on_press(move |st: &mut State| st.shell_go_tab(route.clone())));
                }
                DockCell::More => {
                    pill = pill.child(popup::kit_trigger(
                        s,
                        "dock-more",
                        el().key("dock-more")
                            .w(PHONE_TAB_W)
                            .h(PHONE_TAB_H)
                            .radius(24.)
                            .center()
                            .role("tab")
                            .label(tr!("shell-more-tabs"))
                            .child(round_button::glyph(
                                ICON_EXPAND_MORE,
                                PHONE_TAB_ICON * scale,
                                t.ink_muted,
                                true,
                            ))
                            .on_press(|st: &mut State| st.shell_open_more("dock-more", Opened::Pointer)),
                        t,
                        scale,
                    ));
                }
            }
        }
        el().key("phone-dock")
            .absolute(0., win_h - layout::PHONE_DOCK_LIFT - layout::PHONE_DOCK_H)
            .w_full()
            .px(PHONE_DOCK_SIDE)
            .offset(
                0.,
                if self.hiding.hidden {
                    layout::PHONE_DOCK_ROOM + 24.
                } else {
                    0.
                },
            )
            .motion(Spring::new(HidingBar::SLIDE, 0.))
            .child(pill)
    }

    /// The SyncPlay panel hung from its button: the server's groups to join, or the group this
    /// session is in with its queue. Drawn from the button it hangs under, so it follows the
    /// bar. (The queue's scroll-to-highlighted is not carried over: the container scrolls, and
    /// the highlight is read from the state each frame; see syncplay_scroll's note.)
    fn syncplay_panel_view(&self, anchor: &str, services: &Services, t: &Tokens, scale: f32) -> El {
        let highlight = self
            .inner
            .borrow()
            .syncplay_highlight
            .as_ref()
            .map(|highlight| highlight.entry.clone());
        let user = services.session.user.name.clone();
        let mut content = col().key("syncplay-panel-content").w_full().gap(0.);
        match &services.syncplay.group {
            Some(group) => {
                let (status, dot) = group_status(group.state, t);
                content = content
                    .child(
                        col()
                            .key("syncplay-group-heading")
                            .gap(2.)
                            .child(label::title(group.group_name.clone(), t, scale))
                            .child(
                                row()
                                    .key("syncplay-group-status")
                                    .gap(6.)
                                    .center_y()
                                    .child(badge::dot(badge::DOT_SMALL * scale, dot))
                                    .child(text(status).font(text_style::style("xs", scale)).color(t.ink_muted)),
                            )
                            .child(label::muted(tr!("shell-syncplay-anything"), t, scale)),
                    )
                    .child(el().key("syncplay-gap-1").h(surface::GAP_GROUP));
                // Who's in the group, a row each, the user marked "you".
                let watching = tr!("shell-group-watching", count = group.participants.len().to_string());
                content = content.child(label::overline(&watching, t, scale));
                for name in &group.participants {
                    let names = vec![name.as_str()];
                    let subtitle = if name == &user {
                        tr!("shell-group-you")
                    } else {
                        String::new()
                    };
                    content = content.child(AvatarRow::new(&names, name, &subtitle, name).build(
                        t,
                        scale,
                        true,
                        |_| {},
                        |_| {},
                    ));
                }
                if let Some(queue) = services
                    .syncplay
                    .queue
                    .as_ref()
                    .filter(|queue| !queue.playlist.is_empty())
                {
                    content = content.child(el().key("syncplay-gap-2").h(surface::GAP_GROUP));
                    let shuffled = queue.shuffle_mode == ShuffleMode::Shuffle;
                    let (repeat_icon, repeat_tooltip, repeat_on) = match queue.repeat_mode {
                        RepeatMode::RepeatNone => (ICON_REPEAT, tr!("shell-queue-repeat-off"), false),
                        RepeatMode::RepeatAll => (ICON_REPEAT, tr!("shell-queue-repeat-all"), true),
                        RepeatMode::RepeatOne => (ICON_REPEAT_ONE, tr!("shell-queue-repeat-one"), true),
                    };
                    let shuffle_tooltip = if shuffled {
                        tr!("shell-queue-shuffle-on")
                    } else {
                        tr!("shell-queue-shuffle-off")
                    };
                    let highlight_shuffle = matches!(&highlight, Some(MenuEntry::ToggleShuffle));
                    let highlight_repeat = matches!(&highlight, Some(MenuEntry::CycleRepeat));
                    content = content.child(
                        row()
                            .key("queue-section-row")
                            .w_full()
                            .center_y()
                            .child(el().grow(1.0).child(label::overline(&tr!("shell-queue"), t, scale)))
                            .child(
                                round_button::icon_button(
                                    repeat_icon,
                                    &repeat_tooltip,
                                    QUEUE_TOGGLE,
                                    18. * scale,
                                    Some(repeat_on),
                                    highlight_repeat,
                                    true,
                                    None,
                                    t,
                                    scale,
                                )
                                .on_press(|st: &mut State| st.shell_syncplay_cycle_repeat()),
                            )
                            .child(
                                round_button::icon_button(
                                    ICON_SHUFFLE,
                                    &shuffle_tooltip,
                                    QUEUE_TOGGLE,
                                    18. * scale,
                                    Some(shuffled),
                                    highlight_shuffle,
                                    true,
                                    None,
                                    t,
                                    scale,
                                )
                                .on_press(|st: &mut State| st.shell_syncplay_toggle_shuffle()),
                            ),
                    );
                    let last = queue.playlist.len() - 1;
                    let mut rows = col().key("queue-rows").w_full().gap(0.);
                    for (index, entry) in queue.playlist.iter().enumerate() {
                        let name = services
                            .syncplay
                            .names
                            .get(&entry.item_id)
                            .map_or("\u{2026}", String::as_str)
                            .to_owned();
                        let id = entry.playlist_item_id.clone();
                        let playing = queue.playing_item_index == index as i32;
                        let highlighted = matches!(&highlight, Some(MenuEntry::QueueEntry(on)) if on == &id);
                        let mut row_el = row()
                            .key("queue-row")
                            .w_full()
                            .h(40.)
                            .px(10.)
                            .gap(10.)
                            .center_y()
                            .radius(10.);
                        if highlighted || playing {
                            row_el = row_el.fill(t.inset_hover);
                        }
                        if playing {
                            row_el = row_el.child(
                                el().key("queue-leading")
                                    .w(18. * scale)
                                    .center()
                                    .child(round_button::glyph(ICON_PLAY, 18. * scale, t.brand, true)),
                            );
                        } else {
                            row_el = row_el.child(
                                el().key("queue-leading").w(18. * scale).center().child(
                                    text((index + 1).to_string())
                                        .font(text_style::style("xs", scale))
                                        .color(t.ink_muted),
                                ),
                            );
                        }
                        row_el = row_el.child(
                            text(name)
                                .key("queue-name")
                                .grow(1.0)
                                .shrink()
                                .truncate()
                                .font(text_style::style("base", scale))
                                .color(t.ink),
                        );
                        let up_id = id.clone();
                        let down_id = id.clone();
                        let remove_id = id.clone();
                        row_el = row_el
                            .child(
                                round_button::icon_button(
                                    ICON_EXPAND_LESS,
                                    &tr!("widget-move-up"),
                                    QUEUE_TOGGLE,
                                    18. * scale,
                                    None,
                                    false,
                                    index > 0,
                                    None,
                                    t,
                                    scale,
                                )
                                .on_press(move |st: &mut State| st.shell_syncplay_move(up_id.clone(), -1)),
                            )
                            .child(
                                round_button::icon_button(
                                    ICON_EXPAND_MORE,
                                    &tr!("widget-move-down"),
                                    QUEUE_TOGGLE,
                                    18. * scale,
                                    None,
                                    false,
                                    index < last,
                                    None,
                                    t,
                                    scale,
                                )
                                .on_press(move |st: &mut State| st.shell_syncplay_move(down_id.clone(), 1)),
                            )
                            .child(
                                round_button::icon_button(
                                    ICON_CLOSE,
                                    &tr!("shell-queue-remove"),
                                    QUEUE_TOGGLE,
                                    18. * scale,
                                    None,
                                    false,
                                    true,
                                    None,
                                    t,
                                    scale,
                                )
                                .on_press(move |st: &mut State| st.shell_syncplay_remove(remove_id.clone())),
                            );
                        let press_id = id.clone();
                        row_el = row_el.on_press(move |st: &mut State| {
                            st.shell_choose_syncplay(MenuEntry::QueueEntry(press_id.clone()))
                        });
                        rows = rows.child(row_el);
                    }
                    content = content.child(
                        el().key("queue-block")
                            .w_full()
                            .radius(t.radius_control)
                            .fill(t.inset)
                            .padding(6.)
                            .child(
                                el().key("queue-scroll")
                                    .w_full()
                                    .max_h(SYNCPLAY_QUEUE_H)
                                    .scroll(ScrollSpec { stick_bottom: false })
                                    .child(rows),
                            ),
                    );
                }
                content = content.child(el().key("syncplay-gap-3").h(surface::GAP_GROUP));
                let mut leave = button::quiet_danger(
                    &tr!("shell-syncplay-leave"),
                    Some(SYNCPLAY_PANEL_W - 2. * popup::PANEL_PAD),
                    ButtonState::Ready,
                    Focus::Skip,
                    t,
                    scale,
                );
                if matches!(&highlight, Some(MenuEntry::LeaveGroup)) {
                    leave = leave.border(2.0, t.brand);
                }
                content =
                    content.child(leave.on_press(|st: &mut State| st.shell_choose_syncplay(MenuEntry::LeaveGroup)));
            }
            None => {
                content = content
                    .child(
                        col()
                            .key("syncplay-none-heading")
                            .gap(2.)
                            .child(label::title(tr!("shell-syncplay-title"), t, scale))
                            .child(label::muted(tr!("shell-syncplay-description"), t, scale)),
                    )
                    .child(el().key("syncplay-gap-4").h(surface::GAP_GROUP));
                if services.syncplay.groups.is_empty() {
                    content = content.child(
                        row()
                            .key("syncplay-empty")
                            .gap(8.)
                            .center_y()
                            .child(round_button::glyph(ICON_GROUPS, 20. * scale, t.ink_muted, true))
                            .child(label::muted(tr!("shell-syncplay-empty"), t, scale)),
                    );
                } else {
                    content = content.child(label::overline(&tr!("shell-syncplay-join-section"), t, scale));
                }
                for (index, group) in services.syncplay.groups.iter().enumerate() {
                    if index > 0 {
                        content = content.child(el().h(surface::GAP_ITEM));
                    }
                    let mut names: Vec<&str> = group.participants.iter().map(String::as_str).collect();
                    if names.is_empty() {
                        names.push(&group.group_name);
                    }
                    let (status, dot) = group_status(group.state, t);
                    let members = people(&group.participants);
                    let subtitle = tr!(
                        "shell-group-subtitle",
                        people = members.as_str(),
                        status = status.as_str()
                    );
                    let row_label = tr!(
                        "shell-syncplay-join-label",
                        group = group.group_name.as_str(),
                        people = members.as_str()
                    );
                    let highlighted = matches!(&highlight, Some(MenuEntry::JoinGroup(id)) if id == &group.group_id);
                    let id = group.group_id.clone();
                    content = content.child(
                        AvatarRow::new(&names, &group.group_name, &subtitle, &row_label)
                            .status(dot)
                            .action(&tr!("shell-syncplay-join"))
                            .highlighted(highlighted)
                            .build(
                                t,
                                scale,
                                true,
                                move |st: &mut State| st.shell_choose_syncplay(MenuEntry::JoinGroup(id.clone())),
                                |_| {},
                            ),
                    );
                }
                content = content.child(el().key("syncplay-gap-5").h(surface::GAP_GROUP));
                let width = Some(SYNCPLAY_PANEL_W - 2. * popup::PANEL_PAD);
                let mut new_group = if services.syncplay.groups.is_empty() {
                    button::brand(
                        &tr!("shell-syncplay-new-group"),
                        width,
                        ButtonState::Ready,
                        Focus::Skip,
                        t,
                        scale,
                    )
                } else {
                    button::quiet(
                        &tr!("shell-syncplay-new-group"),
                        width,
                        ButtonState::Ready,
                        Focus::Skip,
                        t,
                        scale,
                    )
                };
                if matches!(highlight, Some(MenuEntry::NewGroup)) {
                    new_group = new_group.border(2.0, t.brand);
                }
                content =
                    content.child(new_group.on_press(|st: &mut State| st.shell_choose_syncplay(MenuEntry::NewGroup)));
            }
        }
        popup::panel_view(anchor, SYNCPLAY_PANEL_W, true, false, t, content)
    }

    /// The cast panel hung from its button: its heading, the now-playing card while something
    /// casts, the devices on the network, and while casting Stop casting under them and the
    /// link that leaves the TV playing.
    fn cast_panel_view(&self, anchor: &str, services: &Services, t: &Tokens, scale: f32) -> El {
        let highlight = self.inner.borrow().cast_highlight.clone();
        let session = services.cast.session.as_ref();
        let casting_on = session.map(|session| session.device.id.clone());
        let device_name = session.map_or_else(String::new, |session| session.device.name.clone());
        let reconnecting = session.is_some_and(|session| session.reconnecting.is_some());
        let casting = services.cast.casting().filter(|cast| cast_has_item(cast)).cloned();
        let (casting_note, reconnecting_note) = (tr!("cast-status-casting"), tr!("cast-status-reconnecting"));
        let mut content = col()
            .key("cast-panel-content")
            .w_full()
            .gap(0.)
            .child(
                col()
                    .key("cast-panel-heading")
                    .gap(2.)
                    .child(label::title(tr!("cast-panel-title"), t, scale))
                    .child(
                        row()
                            .key("cast-panel-status")
                            .gap(6.)
                            .center_y()
                            .child(match &casting_on {
                                Some(_) if reconnecting => badge::dot(badge::DOT_SMALL * scale, t.warning),
                                Some(_) => badge::dot(badge::DOT_SMALL * scale, t.success),
                                None => el().key("cast-panel-status-none"),
                            })
                            .child(
                                text(match &casting_on {
                                    Some(_) if reconnecting => reconnecting_note.clone(),
                                    Some(_) => casting_note.clone(),
                                    None => String::new(),
                                })
                                .font(text_style::style("xs", scale))
                                .color(t.ink_muted),
                            ),
                    )
                    .child(label::muted(tr!("cast-panel-note"), t, scale)),
            )
            .child(el().key("cast-gap-1").h(surface::GAP_GROUP));
        if let Some(casting) = &casting {
            let title = casting
                .item
                .as_ref()
                .map_or_else(|| casting.name.clone(), |item| item.name.clone());
            let frac = casting
                .duration
                .filter(|duration| !duration.is_zero())
                .map_or(0., |duration| {
                    (casting.position().as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.)
                });
            let inner_w = CAST_PANEL_W - 2. * popup::PANEL_PAD - 24.;
            let mut card = col()
                .key("cast-now-playing")
                .w_full()
                .gap(6.)
                .padding(12.)
                .radius(t.radius_control)
                .fill(t.inset)
                .child(
                    text(title)
                        .font(text_style::style("base", scale))
                        .color(t.ink)
                        .truncate(),
                )
                .child(
                    text(tr!("cast-bar-on", device = device_name.as_str()))
                        .font(text_style::style("xs", scale))
                        .color(t.ink_muted),
                )
                .child(
                    el().key("cast-card-track")
                        .w_full()
                        .h(3.)
                        .radius(2.)
                        .fill(t.inset_hover)
                        .child(
                            el().key("cast-card-fill")
                                .w(inner_w * frac)
                                .h(3.)
                                .radius(2.)
                                .fill(t.brand),
                        ),
                )
                .child(
                    row()
                        .key("cast-card-controls")
                        .gap(8.)
                        .center_y()
                        .child(
                            round_button::icon_button(
                                ICON_REPLAY_10,
                                &tr!("cast-back-10s"),
                                36.,
                                20. * scale,
                                None,
                                false,
                                true,
                                None,
                                t,
                                scale,
                            )
                            .on_press(|st: &mut State| st.shell_cast_seek(-10.)),
                        )
                        .child(
                            round_button::icon_button(
                                if casting.paused { ICON_PLAY } else { ICON_PAUSE },
                                if casting.paused {
                                    tr!("cast-bar-play")
                                } else {
                                    tr!("cast-bar-pause")
                                }
                                .as_str(),
                                40.,
                                22. * scale,
                                None,
                                false,
                                true,
                                None,
                                t,
                                scale,
                            )
                            .on_press(|st: &mut State| st.shell_cast_toggle_pause()),
                        )
                        .child(
                            round_button::icon_button(
                                ICON_FORWARD_10,
                                &tr!("cast-forward-10s"),
                                36.,
                                20. * scale,
                                None,
                                false,
                                true,
                                None,
                                t,
                                scale,
                            )
                            .on_press(|st: &mut State| st.shell_cast_seek(10.)),
                        )
                        .child(el().key("cast-card-spacer").grow(1.0))
                        .child(
                            round_button::icon_button(
                                ICON_VOLUME_UP,
                                &tr!("cast-volume"),
                                36.,
                                20. * scale,
                                None,
                                false,
                                true,
                                None,
                                t,
                                scale,
                            )
                            .on_press(|st: &mut State| st.shell_cast_volume(-5.)),
                        )
                        .child(
                            round_button::icon_button(
                                ICON_VOLUME_UP,
                                &tr!("cast-volume"),
                                36.,
                                20. * scale,
                                None,
                                false,
                                true,
                                None,
                                t,
                                scale,
                            )
                            .on_press(|st: &mut State| st.shell_cast_volume(5.)),
                        ),
                );
            if highlight == Some(CastEntry::NowPlaying) {
                card = card.border(2.0, t.brand);
            }
            content = content
                .child(card.on_press(|st: &mut State| st.shell_choose_cast(CastEntry::NowPlaying)))
                .child(el().key("cast-gap-2").h(surface::GAP_GROUP));
        }
        if services.cast.devices.is_empty() {
            content = content.child(
                row()
                    .key("cast-looking")
                    .gap(8.)
                    .center_y()
                    .child(round_button::glyph(ICON_TV, 20. * scale, t.ink_muted, true))
                    .child(label::muted(tr!("cast-looking"), t, scale)),
            );
        } else {
            content = content.child(label::overline(&tr!("cast-section-network"), t, scale));
            for device in &services.cast.devices {
                let entry = CastEntry::Device(device.id.clone());
                let in_use = casting_on.as_deref() == Some(device.id.as_str());
                let detail = if in_use && reconnecting {
                    reconnecting_note.clone()
                } else if in_use {
                    casting_note.clone()
                } else if device.runs_receiver() {
                    tr!("cast-device-running")
                } else if device.is_group() {
                    tr!("cast-device-group")
                } else {
                    device.model.clone()
                };
                let (glyph, glyph_colour) = if in_use {
                    (ICON_CAST_CONNECTED, t.brand)
                } else if device.is_group() {
                    (ICON_SPEAKER_GROUP, t.ink_muted)
                } else {
                    (ICON_TV, t.ink_muted)
                };
                let highlighted = highlight.as_ref() == Some(&entry);
                let mut row_el = row()
                    .key("cast-device-row")
                    .w_full()
                    .h(48.)
                    .px(10.)
                    .gap(10.)
                    .center_y()
                    .radius(10.);
                if in_use || highlighted {
                    row_el = row_el.fill(t.inset_hover);
                }
                row_el = row_el
                    .child(round_button::glyph(glyph, 20. * scale, glyph_colour, true))
                    .child(
                        text(device.name.clone())
                            .key("cast-device-name")
                            .grow(1.0)
                            .shrink()
                            .truncate()
                            .font(text_style::style("base", scale))
                            .color(t.ink),
                    )
                    .child(text(detail).font(text_style::style("xs", scale)).color(t.ink_muted));
                if !in_use {
                    let id = device.id.clone();
                    row_el = row_el.on_press(move |st: &mut State| st.shell_choose_cast(CastEntry::Device(id.clone())));
                }
                content = content.child(row_el);
            }
        }
        if casting_on.is_some() {
            content = content.child(el().key("cast-gap-3").h(surface::GAP_GROUP));
            let mut stop = button::quiet_danger(
                &tr!("cast-stop"),
                Some(CAST_PANEL_W - 2. * popup::PANEL_PAD),
                ButtonState::Ready,
                Focus::Skip,
                t,
                scale,
            );
            if highlight == Some(CastEntry::Stop) {
                stop = stop.border(2.0, t.brand);
            }
            let mut disconnect = button::link(&tr!("cast-disconnect-leave"), "sm", t, scale);
            if highlight == Some(CastEntry::Disconnect) {
                disconnect = disconnect.border(2.0, t.brand);
            }
            content = content
                .child(stop.on_press(|st: &mut State| st.shell_choose_cast(CastEntry::Stop)))
                .child(el().key("cast-gap-4").h(4.))
                .child(
                    row()
                        .key("cast-disconnect-row")
                        .w_full()
                        .center()
                        .child(disconnect.on_press(|st: &mut State| st.shell_choose_cast(CastEntry::Disconnect))),
                );
        }
        popup::panel_view(anchor, CAST_PANEL_W, true, false, t, content)
    }

    /// The now-casting bar over the pages while a cast goes on and the player is closed: the
    /// item's name, where it plays, its progress, and pause; anywhere else on it opens the
    /// player. (Its thumbnail is a placeholder disc: the image widget takes a server request
    /// sized to its rect, which the bar's fixed height makes awkward; see casting-old.)
    #[allow(clippy::too_many_arguments)]
    fn now_casting_bar(
        &self,
        s: &State,
        services: &Services,
        t: &Tokens,
        scale: f32,
        size: Size,
        win_w: f32,
        win_h: f32,
    ) -> El {
        let _ = s;
        let Some(session) = services.cast.session.as_ref() else {
            return el().key("now-casting-none").absolute(0., 0.);
        };
        let casting = &session.casting;
        let device = &session.device.name;
        let reconnecting = session.reconnecting.is_some();
        let compact = layout::compact(size);
        let (height, width) = if compact {
            (64., (win_w - 16.).max(0.))
        } else {
            (68., 640f32.min((win_w - 48.).max(0.)))
        };
        let x = ((win_w - width) / 2.).max(0.);
        let y = if compact {
            let floor = win_h
                - if self.hiding.hidden {
                    0.
                } else {
                    layout::PHONE_DOCK_ROOM
                };
            floor - 8. - height
        } else {
            win_h - 24. - height
        };
        let title = casting
            .item
            .as_ref()
            .map_or_else(|| casting.name.clone(), |item| item.name.clone());
        let place = if reconnecting {
            tr!("cast-bar-reconnecting", device = device.as_str())
        } else {
            match (&casting.series_name, compact) {
                (Some(series), false) => tr!("cast-bar-series", series = series.as_str(), device = device.as_str()),
                _ => tr!("cast-bar-on", device = device.as_str()),
            }
        };
        let frac = casting
            .duration
            .filter(|duration| !duration.is_zero())
            .map_or(0., |duration| {
                (casting.position().as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.)
            });
        let thumb_h = height - 20.;
        let bar = el()
            .key("now-casting-bar")
            .absolute(x, y)
            .w(width)
            .h(height)
            .radius(18.)
            .fill(t.surface)
            .border(1., t.surface_border)
            .shadow(8.0, 24.0, t.surface_shadow)
            .padding(10.)
            .on_press(|st: &mut State| st.shell_open_player());
        let mut inner_col = col().key("now-casting-col").w_full().h_full().gap(6.);
        let mut main_row = row().key("now-casting-main").w_full().grow(1.0).gap(12.).center_y();
        main_row = main_row.child(
            el().key("now-casting-thumb")
                .w(thumb_h * 16. / 9.)
                .h(thumb_h)
                .radius(8.)
                .fill(t.inset)
                .center()
                .child(round_button::glyph(ICON_TV, 20. * scale, t.ink_muted, true)),
        );
        main_row = main_row.child(
            col()
                .key("now-casting-words")
                .grow(1.0)
                .shrink()
                .gap(2.)
                .child(text(title).font(text_style::style("sm", scale)).color(t.ink).truncate())
                .child(
                    row()
                        .key("now-casting-place")
                        .gap(6.)
                        .center_y()
                        .child(round_button::glyph(ICON_CAST_CONNECTED, 14. * scale, t.brand, true))
                        .child(
                            text(place)
                                .font(text_style::style("xs", scale))
                                .color(t.ink_muted)
                                .truncate(),
                        ),
                ),
        );
        if !compact && let Some(duration) = casting.duration {
            main_row = main_row.child(
                text(format!("{} / {}", fmt_dur(casting.position()), fmt_dur(duration)))
                    .font(text_style::style("sm", scale))
                    .color(t.ink_muted),
            );
        }
        main_row = main_row.child(
            round_button::icon_button(
                if casting.paused { ICON_PLAY } else { ICON_PAUSE },
                if casting.paused {
                    tr!("cast-bar-play")
                } else {
                    tr!("cast-bar-pause")
                }
                .as_str(),
                40.,
                24. * scale,
                None,
                false,
                true,
                None,
                t,
                scale,
            )
            .on_press(|st: &mut State| st.shell_cast_toggle_pause()),
        );
        inner_col = inner_col.child(main_row);
        if casting.duration.is_some_and(|duration| !duration.is_zero()) {
            inner_col = inner_col.child(
                el().key("now-casting-track")
                    .w_full()
                    .h(3.)
                    .radius(2.)
                    .fill(t.inset)
                    .child(
                        el().key("now-casting-fill")
                            .w(width * frac)
                            .h(3.)
                            .radius(2.)
                            .fill(t.brand),
                    ),
            );
        }
        bar.child(inner_col)
    }

    /// The question before joining a SyncPlay group while casting: the cast stops first.
    /// Mounts a modal kit dialog into the kit layer (see `widgets::dialog::mount_dialog`):
    /// Esc, a click outside and the close button reach shell_stop_cast_cancel through
    /// on_close.
    fn stop_cast_dialog(&self, s: &State, cx: &mut Cx<State>, services: &Services, t: &Tokens, scale: f32) {
        let inner = self.inner.borrow();
        let Some(question) = inner.stop_cast_first.as_ref() else {
            return;
        };
        let device = services
            .cast
            .session
            .as_ref()
            .map_or_else(String::new, |session| session.device.name.clone());
        let title = match &question.action {
            GroupAction::Join(_) => tr!("cast-stop-join-title"),
            GroupAction::Create(_) => tr!("cast-stop-create-title"),
        };
        let note = tr!("cast-stop-note", device = device.as_str());
        let body = col()
            .key("stop-cast-contents")
            .w_full()
            .gap(0.)
            .child(text(note).font(text_style::style("base", scale)).color(t.ink));
        let footer = wdialog::buttons(vec![
            wdialog::danger_button(&tr!("cast-stop"), ButtonState::Ready, t, scale)
                .on_press(|st: &mut State| st.shell_stop_cast_confirm()),
            wdialog::cancel_button(false, t, scale).on_press(|st: &mut State| st.shell_stop_cast_cancel()),
        ]);
        wdialog::mount_dialog(
            s,
            cx,
            "stop-cast",
            title,
            None,
            false,
            460.,
            false,
            body,
            Some(footer),
            |st: &mut State| st.shell_stop_cast_cancel(),
        );
    }
}

#[allow(clippy::too_many_arguments)]
impl State {
    /// The Search button and Ctrl/Cmd+F from a press handler: the page's own field where it
    /// has one, otherwise the results page with the bar's field taking the keyboard (applied
    /// at the next poll, once the page is up).
    pub(crate) fn shell_open_search(&mut self) {
        self.signed_in().shell.bar_key_cell.set(None);
        self.signed_in().shell.syncplay_open.set(false);
        self.signed_in().shell.cast_open.set(false);
        self.close_menu();
        let own_field = self
            .top_page_mut()
            .is_some_and(|(page, services, _)| page.focus_search() || page.focus_search_field(services));
        if own_field {
            // The page's cursor goes, so Esc back shows it where it was.
            if let Some((page, _, _)) = self.top_page_mut() {
                page.hide_cursor();
            }
            return;
        }
        if !self.signed_in().shell.top_is_search() {
            self.nav.push(NavRequest::Push(Route::Search));
        }
        self.signed_in().shell.inner.borrow_mut().pending_open_search = true;
    }

    /// Opens a tab (a tab or dock press, a More pick): the nav requests that pop to the tab's
    /// root (and push it over Home where it isn't open), with the entry side for the drift-in.
    pub(crate) fn shell_go_tab(&mut self, route: Route) {
        let (keep, backs, side) = {
            let shell = &self.signed_in().shell;
            let root = &shell.stack[0].route;
            let same_root = same_tab(&route, root);
            let keep = if same_root {
                1
            } else if shell.stack.get(1).is_some_and(|entry| same_tab(&entry.route, &route)) {
                2
            } else {
                1
            };
            let tabs = shell.tabs();
            let place =
                |route: Option<Route>| route.and_then(|route| tabs.iter().position(|(_, tab)| same_tab(tab, &route)));
            let from = place(shell.open_tab());
            let to = place(Some(route.clone()));
            let side = match (from, to) {
                (Some(from), Some(to)) if to > from => 1.,
                (Some(from), Some(to)) if to < from => -1.,
                _ => 0.,
            };
            (keep, shell.stack.len() - keep, side)
        };
        let _ = keep;
        for _ in 0..backs {
            self.nav.push(NavRequest::Back);
        }
        {
            let shell = &self.signed_in().shell;
            let root = shell.stack[0].route.clone();
            if keep == 1 && !same_tab(&route, &root) {
                self.nav.push(NavRequest::Push(route));
            }
        }
        self.signed_in().shell.inner.borrow_mut().pending_tab_side = Some(side);
        self.signed_in().shell.bar_key_cell.set(None);
        self.close_menu();
    }

    /// Opens `route` on the stack, unless it's there already (the account menu's Downloads
    /// and Settings).
    fn shell_open_once(&mut self, route: Route) {
        if !self.signed_in().shell.route_in_stack(&route) {
            self.nav.push(NavRequest::Push(route));
        }
    }

    /// Toggles the SyncPlay panel from its button (a click: no highlight until an arrow).
    pub(crate) fn shell_toggle_syncplay(&mut self) {
        self.signed_in().shell.bar_key_cell.set(None);
        let open = !self.signed_in().shell.syncplay_open.get();
        self.signed_in().shell.syncplay_open.set(open);
        {
            let mut inner = self.signed_in().shell.inner.borrow_mut();
            inner.syncplay_highlight = None;
            inner.syncplay_scroll = open;
        }
        if open && let Some((_, services, _)) = self.top_page_mut() {
            services.syncplay.refresh_groups();
        }
    }

    /// Toggles the cast panel from its button (a click: no highlight until an arrow).
    pub(crate) fn shell_toggle_cast(&mut self) {
        self.signed_in().shell.bar_key_cell.set(None);
        let open = !self.signed_in().shell.cast_open.get();
        self.signed_in().shell.cast_open.set(open);
        if !open {
            self.signed_in().shell.inner.borrow_mut().cast_highlight = None;
        }
    }

    /// Opens the account menu from its button: from the keyboard its first row is highlighted
    /// (the popup system's Keyboard opening), from a click none is.
    pub(crate) fn shell_open_account(&mut self, opened: Opened) {
        let compact = layout::compact(self.signed_in().shell.size_cell.get());
        let pending = {
            let shell = &self.signed_in().shell;
            shell.build_account_menu(self.services(), compact, opened)
        };
        self.signed_in().shell.bar_key_cell.set(None);
        self.open_menu(
            pending.anchor,
            pending.entries,
            pending.opened,
            pending.options,
            pending.point,
            pending.pick,
        );
    }

    /// Opens the More menu of the tabs the bar or dock folded away, from its cell.
    pub(crate) fn shell_open_more(&mut self, anchor: &str, opened: Opened) {
        let compact = layout::compact(self.signed_in().shell.size_cell.get());
        let pending = {
            let shell = &self.signed_in().shell;
            shell.build_more_menu(anchor, opened, compact)
        };
        self.signed_in().shell.bar_key_cell.set(None);
        self.open_menu(
            pending.anchor,
            pending.entries,
            pending.opened,
            pending.options,
            pending.point,
            pending.pick,
        );
    }

    /// Does what an account-menu entry says. The app carries the account events out after the
    /// frame; a page already on the stack isn't opened twice.
    pub(crate) fn shell_choose_account(&mut self, action: AccountAction, accounts: Vec<SavedServer>) {
        self.close_menu();
        self.signed_in().shell.bar_key_cell.set(None);
        match action {
            AccountAction::Account(index) => {
                let Some(account) = accounts.get(index).cloned() else {
                    return;
                };
                // Choosing the account already signed in just closes the menu: switching to
                // it would end the session and lose the page stack.
                if account.credential_account() != self.services().session.account_key()
                    && let Some((_, services, _)) = self.top_page_mut()
                {
                    services.events.push(AppEvent::SwitchAccount(account));
                }
            }
            AccountAction::Downloads => self.shell_open_once(Route::Downloads),
            AccountAction::Settings => self.shell_open_once(Route::Settings),
            AccountAction::AuthoriseDevice => self.shell_open_authorise(),
            // The screen changes: the bar's keyboard goes with it.
            AccountAction::SwitchUser | AccountAction::AddAccount => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.events.push(AppEvent::AddAccount);
                }
            }
            AccountAction::SignOut => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.events.push(AppEvent::SignOut);
                }
            }
        }
    }

    /// Opens the authorise dialog: the bar search edit (saved, then cleared) is its field
    /// while it is up.
    pub(crate) fn shell_open_authorise(&mut self) {
        let saved = {
            let search = self.shell_search_mut();
            let saved = (search.text.clone(), search.focused);
            search.text.clear();
            search.focused = true;
            saved
        };
        let mut inner = self.signed_in().shell.inner.borrow_mut();
        inner.saved_search = Some(saved);
        inner.authorise_restore = false;
        inner.authorise = Some(AuthoriseDevice::new());
    }

    /// Enter (the field's submit, the dialog's button): authorise the typed code.
    pub(crate) fn shell_authorise_submit(&mut self) {
        let wake = self.wake();
        let client = self.services().session.client.clone();
        let code = self.shell_search_mut().text.clone();
        if let Some(dialog) = self.signed_in().shell.inner.borrow_mut().authorise.as_mut() {
            dialog.start(&wake, client, &code);
        }
    }

    /// Cancel, Esc and a click on the scrim: close, unless the request is out (the dialog
    /// turns those away while busy, as the egui modal did; poll puts the search edit back).
    pub(crate) fn shell_authorise_cancel(&mut self) {
        let mut inner = self.signed_in().shell.inner.borrow_mut();
        match inner.authorise.as_ref() {
            Some(dialog) if dialog.busy() => {}
            Some(_) => {
                inner.authorise = None;
                inner.authorise_restore = true;
            }
            None => {}
        }
    }

    /// The bar search field typed: tell the results page its (trimmed, non-empty) term.
    pub(crate) fn shell_search_notify(&mut self) {
        let term = self.shell_search_mut().text.trim().to_owned();
        if term.is_empty() {
            return;
        }
        if let Some((page, services, _)) = self.top_page_mut() {
            page.set_search_term(&term, services);
        }
    }

    /// Enter in the bar search field: the results page takes the keyboard where it can;
    /// poll leaves the field when it does.
    pub(crate) fn shell_search_enter(&mut self) {
        let entered = self
            .top_page_mut()
            .is_some_and(|(page, services, _)| page.enter_results(services));
        if entered {
            self.signed_in().shell.inner.borrow_mut().pending_leave_bar_search = true;
        }
    }

    /// Does what a SyncPlay panel entry picked by click says. Shuffle and repeat leave the
    /// panel open; anything else closes it (the page's cursor stays where it was).
    pub(crate) fn shell_choose_syncplay(&mut self, entry: MenuEntry) {
        match entry {
            MenuEntry::ToggleShuffle => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.syncplay.toggle_shuffle();
                }
                return;
            }
            MenuEntry::CycleRepeat => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.syncplay.cycle_repeat();
                }
                return;
            }
            _ => {}
        }
        self.signed_in().shell.syncplay_open.set(false);
        {
            let mut inner = self.signed_in().shell.inner.borrow_mut();
            inner.syncplay_highlight = None;
            inner.syncplay_scroll = false;
        }
        let casting = self.services().is_casting();
        match entry {
            MenuEntry::JoinGroup(id) if casting => {
                self.signed_in().shell.inner.borrow_mut().stop_cast_first = Some(StopCastFirst {
                    action: GroupAction::Join(id),
                });
            }
            MenuEntry::NewGroup if casting => {
                let name = new_group_name(&self.services().session);
                self.signed_in().shell.inner.borrow_mut().stop_cast_first = Some(StopCastFirst {
                    action: GroupAction::Create(name),
                });
            }
            MenuEntry::JoinGroup(id) => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.syncplay.join(id);
                }
            }
            MenuEntry::NewGroup => {
                let name = new_group_name(&self.services().session);
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.syncplay.create(name);
                }
            }
            MenuEntry::QueueEntry(id) => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.syncplay.play_entry(id);
                }
            }
            MenuEntry::LeaveGroup => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.syncplay.leave();
                }
            }
            MenuEntry::ToggleShuffle | MenuEntry::CycleRepeat => {}
        }
    }

    /// Moves a queue entry up or down (its row's buttons).
    pub(crate) fn shell_syncplay_move(&mut self, id: String, step: isize) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.syncplay.move_entry(id, step);
        }
    }

    /// Removes a queue entry (its row's button).
    pub(crate) fn shell_syncplay_remove(&mut self, id: String) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.syncplay.remove_entry(id);
        }
    }

    pub(crate) fn shell_syncplay_toggle_shuffle(&mut self) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.syncplay.toggle_shuffle();
        }
    }

    pub(crate) fn shell_syncplay_cycle_repeat(&mut self) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.syncplay.cycle_repeat();
        }
    }

    /// Does what a cast panel entry picked by click says, closing the panel. The
    /// now-playing card goes back to the player (through the app's PlaybackStarted event).
    pub(crate) fn shell_choose_cast(&mut self, entry: CastEntry) {
        self.signed_in().shell.cast_open.set(false);
        self.signed_in().shell.inner.borrow_mut().cast_highlight = None;
        match entry {
            CastEntry::NowPlaying => self.shell_open_player(),
            CastEntry::Device(id) => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.start_cast(&id);
                }
            }
            CastEntry::Stop => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.stop_cast();
                }
            }
            CastEntry::Disconnect => {
                if let Some((_, services, _)) = self.top_page_mut() {
                    services.disconnect_cast();
                }
            }
        }
    }

    /// Back to the player from the now-casting bar or the cast panel's card.
    pub(crate) fn shell_open_player(&mut self) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.events.push(AppEvent::PlaybackStarted);
        }
    }

    /// Play or pause what the TV plays (the cast card and bar).
    pub(crate) fn shell_cast_toggle_pause(&mut self) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.control(crate::playback::UiCommand::TogglePause);
        }
    }

    /// Skips the TV by seconds (the cast card's 10-second skips).
    pub(crate) fn shell_cast_seek(&mut self, seconds: f64) {
        if let Some((_, services, _)) = self.top_page_mut() {
            services.control(crate::playback::UiCommand::SeekBy(seconds));
        }
    }

    /// Steps the TV's volume, clamped to 0..100 (the cast card's buttons).
    pub(crate) fn shell_cast_volume(&mut self, delta: f64) {
        let volume = self.services().cast.casting().map_or(50., |casting| casting.volume);
        if let Some((_, services, _)) = self.top_page_mut() {
            services.control(crate::playback::UiCommand::SetVolume((volume + delta).clamp(0., 100.)));
        }
    }

    /// Stop casting first, then the SyncPlay choice the question was asked for.
    pub(crate) fn shell_stop_cast_confirm(&mut self) {
        let question = self.signed_in().shell.inner.borrow_mut().stop_cast_first.take();
        if let Some(question) = question
            && let Some((_, services, _)) = self.top_page_mut()
        {
            services.stop_cast();
            match question.action {
                GroupAction::Join(id) => services.syncplay.join(id),
                GroupAction::Create(name) => services.syncplay.create(name),
            }
        }
    }

    /// Backs out of the stop-cast question (its Cancel button, Esc and a click outside,
    /// through the kit dialog's on_close).
    pub(crate) fn shell_stop_cast_cancel(&mut self) {
        self.signed_in().shell.inner.borrow_mut().stop_cast_first = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::{GroupInfo, GroupState, PlayQueue, QueueItem};

    use super::{
        AccountAction, BarItem, DockCell, HidingBar, Highlight, MenuEntry, TabFit, account_actions, bar_items,
        bar_step, dock_cells, fit_tabs, highlight_step, move_target, resolve_highlight, syncplay_entries, tab_icon,
        views_retry_delay,
    };
    use crate::layout::{self, PageScroll};
    use crate::nav::Route;

    /// A bar whose four tabs all fit: Home, two libraries, Favorites.
    const ALL: TabFit = TabFit { shown: 2, more: false };

    /// A bar that hides needs the page to have somewhere to go.
    const ROOM: f32 = layout::PHONE_TOP_H + layout::PHONE_DOCK_ROOM;

    fn scrolled(delta: f32, offset: f32) -> Option<PageScroll> {
        Some(PageScroll {
            delta,
            offset,
            at_end: false,
            max: 2000.,
        })
    }

    #[test]
    fn the_library_tabs_carry_their_own_icons() {
        let library = |collection_type| Route::Library {
            id: "x".into(),
            name: "x".into(),
            collection_type,
            newest_first: false,
        };
        use jellyfin::models::CollectionType;
        let routes = [
            Route::Home,
            library(Some(CollectionType::Movies)),
            library(Some(CollectionType::TvShows)),
            library(Some(CollectionType::Music)),
            library(Some(CollectionType::HomeVideos)),
            library(Some(CollectionType::BoxSets)),
            library(Some(CollectionType::Playlists)),
            library(None),
            Route::Favorites,
        ];
        let icons: Vec<&str> = routes.iter().map(tab_icon).collect();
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

    #[test]
    fn the_tabs_fold_into_more_when_they_do_not_fit() {
        let labels: Vec<String> = ["Home", "Movies", "Shows", "Favorites"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(fit_tabs(&labels, 400., 1.), TabFit { shown: 2, more: false });
        assert_eq!(fit_tabs(&labels, 330., 1.), TabFit { shown: 2, more: false });
        assert_eq!(fit_tabs(&labels, 310., 1.), TabFit { shown: 0, more: true });
        assert_eq!(fit_tabs(&labels, 260., 1.), TabFit { shown: 0, more: true });
        // Even a room too narrow for Home, More and Favorites keeps those three.
        assert_eq!(fit_tabs(&labels, 10., 1.), TabFit { shown: 0, more: true });
    }

    #[test]
    fn the_dock_folds_libraries_into_more_when_they_do_not_fit() {
        let tabs: Vec<(String, Route)> = [
            ("Home".to_string(), Route::Home),
            ("Movies".to_string(), Route::Downloads),
            ("Shows".to_string(), Route::Downloads),
            ("Favorites".to_string(), Route::Favorites),
        ]
        .into();
        let cells = dock_cells(&tabs, None, 400., 1.);
        assert!(!cells.iter().any(|(cell, _)| *cell == DockCell::More));
        assert_eq!(cells.len(), 4);
        // Narrow: even the open tab (wider for its name) folds into More before Favorites.
        let cells = dock_cells(&tabs, Some(1), 200., 1.);
        let kinds: Vec<DockCell> = cells.iter().map(|(cell, _)| *cell).collect();
        assert_eq!(kinds, vec![DockCell::Tab(0), DockCell::More, DockCell::Tab(3)]);
    }

    #[test]
    fn the_account_menu_gates_authorise_on_quick_connect() {
        let actions = |online, quick| {
            account_actions(online, quick)
                .iter()
                .map(|e| e.action)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            actions(true, Some(true)),
            vec![
                AccountAction::Downloads,
                AccountAction::Settings,
                AccountAction::AuthoriseDevice,
                AccountAction::SwitchUser,
                AccountAction::SignOut,
            ]
        );
        assert!(!actions(true, Some(false)).contains(&AccountAction::AuthoriseDevice));
        assert!(!actions(true, None).contains(&AccountAction::AuthoriseDevice));
        assert!(
            !actions(false, Some(true)).contains(&AccountAction::AuthoriseDevice),
            "offline has no authorise"
        );
    }

    #[test]
    fn views_retry_backs_off_and_clamps() {
        assert_eq!(views_retry_delay(1), Duration::from_millis(500));
        assert_eq!(views_retry_delay(2), Duration::from_millis(1000));
        assert_eq!(views_retry_delay(3), Duration::from_millis(2000));
        assert_eq!(views_retry_delay(100), Duration::from_millis(30_000));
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
        // The toggles before the queue and Leave group after it aren't targets.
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

        // The only entry went: nothing to highlight (and Leave group is next).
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

        // Shuffle's queue went: neither the toggles nor Leave group take the highlight.
        let mut highlight = highlighted(MenuEntry::ToggleShuffle, 0);
        resolve_highlight(&mut highlight, &group_entries(&[]));
        assert_eq!(highlight, None);
    }
}
