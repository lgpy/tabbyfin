//! The app's popup menu: a panel hung from a button, or from a card for a right-click, with
//! rows to pick from. Every list-style popup is one of these (an item's More and context
//! menus, the version pickers, the account menu), so they look and behave alike:
//!
//! - a select's menu opens under its box (the over-anchor alignment of the egui version is
//!   approximated: the panel hangs below the box rather than opening over it),
//! - the pointer and the keyboard share one highlight, a filled row. A menu opened from the
//!   keyboard starts on its checked row, or its first; one opened with a click starts on
//!   none, until the pointer or an arrow picks one,
//! - a long menu (more than FILTER_AT rows) has a filter field over them, which has the
//!   keyboard: there Backspace, Space, Home, End and Left/Right edit it, and Enter picks the
//!   highlighted match, the first after each change,
//! - Up and Down move it, wrapping round, Home and End jump to the ends, Enter or Space picks,
//! - Esc, Backspace (unfiltered), Alt+Left and a click outside close it; Ctrl/Cmd+F closes it
//!   and tells the caller to open the search box,
//! - Tab and the horizontal arrows stay in it, so the page behind doesn't get them.
//!
//! Whether a menu is open is State::overlay_menu's, so the app's key capture routes keys to
//! it first (app.rs). A menu nobody draws any more (its page went) the caller closes by
//! clearing that. Lists that aren't menus (a dialog's playlists, the player's tracks) draw
//! the same rows with `row` and move their highlight with `step`, so they look and move like
//! a menu.
//!
//! Migrated menus (opened from a press point, or with `MenuOptions::kit_trigger` and their
//! button paired through [`kit_trigger`]) render as rune-kit's Menu instead, entries
//! converted to its items. Filtered, stay-open and touch-sheet menus keep the drawing
//! below. Migration is decided at open time and confirmed per view (`kit_rendered`);
//! app key capture stands aside for a live kit menu (see `app::on_key_capture`).
//!
//! With touch, a menu opens as a bottom sheet instead (widgets::sheet), with its rows a
//! finger's height and its title over them: the same open state. The top bar's (the account
//! menu, SyncPlay) stay hung from their buttons, with the sheet's larger rows.

use rune::{Color, Cx, El, ScrollSpec, Side, Tx, col, el, row, text};

use crate::app::State;
use crate::i18n::tr;
use crate::keys::{Action, Press, Scope};
use crate::theme::{Tokens, text as text_style};
use crate::widgets::{field, sheet};

/// A menu's width unless the caller sets one.
pub const WIDTH: f32 = 220.;
/// The panel's corner radius: between a control's (radius_control, 12) and a surface's (22).
pub const RADIUS: f32 = 16.;
/// The room between the panel's edge and its rows.
const PAD: f32 = 6.;
/// A row's height at the default text size; larger text makes the rows taller.
const ROW_H: f32 = 34.;
/// The room left and right of a row's contents, and between its icon and label.
const ROW_INSET: f32 = 10.;
/// The icon or check slot before the labels: kept on every row once one row has an icon, so
/// the labels line up.
pub const SLOT_W: f32 = 18.;
/// The room between the panel and what it hangs from.
const GAP: f32 = 6.;
/// A menu with more rows than this has a field over them that filters them by name.
const FILTER_AT: usize = 12;
/// Past this height the rows scroll.
const MAX_H: f32 = 420.;
/// On a sheet: the room either side of the rows, a row's height at the default text size, the
/// room left and right of its contents, and its icon's slot.
const SHEET_PAD: f32 = 8.;
const SHEET_ROW_H: f32 = 56.;
const SHEET_ROW_INSET: f32 = 16.;
const SHEET_SLOT_W: f32 = 24.;
/// The least a menu hung from its button is wide with touch, for its larger rows.
const HUNG_TOUCH_W: f32 = 280.;
/// The room inside a hung panel of arbitrary content (the SyncPlay panel).
pub const PANEL_PAD: f32 = 12.;

/// How a menu was opened, which decides where its highlight starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Pointer,
    Keyboard,
}

/// A row of a menu. Icons are Material Symbols glyphs (codepoint text, filled or outlined).
#[derive(Clone)]
pub struct Entry {
    label: String,
    /// What the row stands for, across frames: a list that changes under the highlight keeps
    /// it on the same entry by this, where a row's index would land on another.
    key: Option<String>,
    icon: Option<(&'static str, bool)>,
    tint: Option<Color>,
    checked: Option<bool>,
    toggled: Option<bool>,
    detail: Option<String>,
    danger: bool,
    separated: bool,
    check_at_end: bool,
}

impl Entry {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            key: None,
            icon: None,
            tint: None,
            checked: None,
            toggled: None,
            detail: None,
            danger: false,
            separated: false,
            check_at_end: false,
        }
    }

    /// What the row stands for, for a list whose rows change while the menu is open.
    pub fn keyed(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// An icon before the label (a Material Symbols glyph, filled or outlined).
    pub fn icon(mut self, glyph: &'static str, filled: bool) -> Self {
        self.icon = Some((glyph, filled));
        self
    }

    /// The icon in a colour of its own (a watched tick's green, a favorite's red).
    pub fn tint(mut self, color: Color) -> Self {
        self.tint = Some(color);
        self
    }

    /// One of a set of choices, with a check before the chosen one: a version, an account.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// The check of a checked row at its end rather than before its label, as a select's list
    /// has it.
    pub fn check_at_end(mut self) -> Self {
        self.check_at_end = true;
        self
    }

    /// A state turned on or off by picking it (Watched, Favorite), which its icon shows.
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    /// Muted text at the row's end.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Something that can't be taken back, in the danger colour.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// A line above the row, setting it apart from the ones before.
    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    fn has_slot(&self) -> bool {
        self.icon.is_some() || (self.checked.is_some() && !self.check_at_end)
    }

    fn has_check(&self) -> bool {
        self.checked == Some(true)
    }
}

/// What happened with a menu key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Nothing: the key belongs to the filter field or the page behind.
    None,
    /// The key was the menu's, used or just swallowed (Tab, a sideways arrow).
    Handled,
    /// Pick this entry index: the menu closes unless the row is a toggle that stays.
    Pick(usize),
    /// Close the menu.
    Close,
    /// Ctrl/Cmd+F: close and open the search box.
    Search,
}

/// Options for an open menu, set by the caller at open time.
#[derive(Clone, Default)]
pub struct MenuOptions {
    pub width: Option<f32>,
    pub title: Option<String>,
    /// Hung from its button with touch too, rather than a sheet.
    pub hung: bool,
    /// Stays open when a toggle row is picked.
    pub stay_open_on_toggle: bool,
    /// Drawn in the dark theme whichever is chosen: for a menu over the video.
    pub dark: bool,
    /// Hang from the anchor's end rather than its start.
    pub align_end: bool,
    /// Rendered by rune-kit's Menu, paired with a trigger element at the button site
    /// (see `kit_trigger`): only set where that pairing exists. A press point passed to
    /// `open_menu` migrates a menu without it; filtered and stay-open menus never migrate.
    pub kit_trigger: bool,
}

/// What picking a menu entry does.
pub(crate) type MenuPick = Box<dyn Fn(&mut State, usize) + 'static>;

/// An open menu's state, in State::overlay_menu.
pub struct MenuState {
    entries: Vec<Entry>,
    anchor_key: String,
    options: MenuOptions,
    highlight: Option<usize>,
    highlight_key: Option<String>,
    by_pointer: bool,
    filter: rune::TextEdit,
    filter_seen: String,
    pick: MenuPick,
    /// Where the press that opened the menu landed, in window points (a card's secondary
    /// press): the kit menu anchors there. None for a button menu.
    point: Option<(f32, f32)>,
    /// Decided at open time: this menu renders as a kit Menu (not filtered, not
    /// stay-open-on-toggle, and opened from a press point or a paired trigger).
    migrated: bool,
    /// The last `view` actually mounted the kit menu (false on the touch sheet path,
    /// which is the hand-drawn rendering kept for finger menus): app key capture reads
    /// this to stand aside only for a menu the kit modal stack owns.
    kit_rendered: std::cell::Cell<bool>,
}

impl MenuState {
    pub fn new(
        anchor_key: impl Into<String>,
        entries: Vec<Entry>,
        opened: Opened,
        options: MenuOptions,
        pick: impl Fn(&mut State, usize) + 'static,
    ) -> Self {
        let filtering = entries.len() > FILTER_AT;
        let mut filter = rune::TextEdit::new("");
        // A long menu's filter field takes the keyboard as the menu opens.
        filter.focused = filtering;
        let highlight = match opened {
            Opened::Keyboard => entries
                .iter()
                .position(|entry| entry.checked == Some(true))
                .or(if entries.is_empty() { None } else { Some(0) }),
            Opened::Pointer => None,
        };
        Self {
            entries,
            anchor_key: anchor_key.into(),
            options,
            highlight,
            highlight_key: None,
            by_pointer: false,
            filter,
            filter_seen: String::new(),
            pick: Box::new(pick),
            point: None,
            migrated: false,
            kit_rendered: std::cell::Cell::new(false),
        }
    }

    pub(crate) fn filtering(&self) -> bool {
        self.entries.len() > FILTER_AT
    }

    /// Whether app key capture must stand aside for this menu: it migrated at open time
    /// and the last `view` mounted it as a kit Menu (see the `kit_rendered` field).
    pub(crate) fn kit_live(&self) -> bool {
        self.migrated && self.kit_rendered.get()
    }

    /// The entry indices the filter shows.
    fn shown(&self) -> Vec<usize> {
        matching(&self.entries, &self.filter.text)
    }

    /// Per-poll upkeep: when the filter text changed, the highlight jumps to the first match
    /// (as the old menu's change handler did).
    pub fn tick(&mut self) {
        if self.filter.text != self.filter_seen {
            self.filter_seen = self.filter.text.clone();
            self.highlight = self.shown().first().copied();
            self.by_pointer = false;
        }
        // The highlight follows its entry by key if the row moved.
        if let Some(key) = self.highlight_key.as_deref()
            && self
                .highlight
                .and_then(|index| self.entries.get(index))
                .and_then(Entry::key)
                != Some(key)
        {
            self.highlight = self.entries.iter().position(|entry| entry.key() == Some(key));
            self.by_pointer = false;
        }
        self.highlight_key = self
            .highlight
            .and_then(|index| self.entries.get(index))
            .and_then(Entry::key)
            .map(str::to_owned);
    }

    /// One captured key press, as the old menu read its keys itself. `None` hands the key
    /// back (to the filter field, during filtering, for the keys that edit text).
    pub fn on_key(&mut self, press: &Press) -> MenuOutcome {
        let filtering = self.filtering();
        // Ctrl/Cmd+F closes the menu and opens the search box, filtering or not.
        if press.action(Scope::Shell) == Some(Action::OpenSearch) {
            return MenuOutcome::Search;
        }
        let shown = self.shown();
        let at = self
            .highlight
            .and_then(|index| shown.iter().position(|&row| row == index));
        // Sideways keys stay in the menu, so the keyboard behind can't take them.
        if !filtering && matches!(press.key, rune::Key::Left | rune::Key::Right | rune::Key::Tab) {
            return MenuOutcome::Handled;
        }
        if filtering {
            match &press.key {
                rune::Key::Down => {
                    self.highlight = step(at, 1, shown.len()).map(|a| shown[a]);
                    self.by_pointer = false;
                    return MenuOutcome::Handled;
                }
                rune::Key::Up => {
                    self.highlight = step(at, -1, shown.len()).map(|a| shown[a]);
                    self.by_pointer = false;
                    return MenuOutcome::Handled;
                }
                rune::Key::Enter => {
                    return match self.highlight.filter(|index| shown.contains(index)) {
                        Some(index) => MenuOutcome::Pick(index),
                        None => MenuOutcome::Handled,
                    };
                }
                rune::Key::Escape => return MenuOutcome::Close,
                _ => return MenuOutcome::None,
            }
        }
        if let Some(Action::Back) = press.action(Scope::Shell) {
            return MenuOutcome::Close;
        }
        if matches!(press.key, rune::Key::Backspace) {
            return MenuOutcome::Close;
        }
        if press.mods.alt && press.key == rune::Key::Left {
            return MenuOutcome::Close;
        }
        match &press.key {
            rune::Key::Down => {
                self.highlight = step(at, 1, shown.len()).map(|a| shown[a]);
                self.by_pointer = false;
                MenuOutcome::Handled
            }
            rune::Key::Up => {
                self.highlight = step(at, -1, shown.len()).map(|a| shown[a]);
                self.by_pointer = false;
                MenuOutcome::Handled
            }
            rune::Key::Home => {
                self.highlight = shown.first().copied();
                self.by_pointer = false;
                MenuOutcome::Handled
            }
            rune::Key::End => {
                self.highlight = shown.last().copied();
                self.by_pointer = false;
                MenuOutcome::Handled
            }
            rune::Key::Enter => match self.highlight.filter(|i| shown.contains(i)) {
                Some(index) => MenuOutcome::Pick(index),
                None => MenuOutcome::Handled,
            },
            rune::Key::Text(t) if t.as_str() == " " => match self.highlight.filter(|i| shown.contains(i)) {
                Some(index) => MenuOutcome::Pick(index),
                None => MenuOutcome::Handled,
            },
            _ => MenuOutcome::None,
        }
    }

    fn stays_open_on(&self, index: usize) -> bool {
        self.options.stay_open_on_toggle && self.entries[index].toggled.is_some()
    }
}

/// The indices of the `entries` whose labels contain `filter`, ignoring case: all of them
/// while it's empty.
fn matching(entries: &[Entry], filter: &str) -> Vec<usize> {
    let filter = filter.trim().to_lowercase();
    (0..entries.len())
        .filter(|&index| filter.is_empty() || entries[index].label.to_lowercase().contains(&filter))
        .collect()
}

/// One step from `at` (shown position) in `dir`, wrapping round; `None` when the list is empty.
pub fn step(at: Option<usize>, dir: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let len = len as i32;
    Some(match at {
        Some(at) => (at as i32 + dir).rem_euclid(len) as usize,
        None => {
            if dir >= 0 {
                0
            } else {
                (len - 1) as usize
            }
        }
    })
}

impl State {
    /// Opens a popup menu hung from the element keyed `anchor_key`, with `entries` to pick
    /// from; `pick` runs on the app state with the entry's index.
    pub fn open_menu(
        &mut self,
        anchor_key: impl Into<String>,
        entries: Vec<Entry>,
        opened: Opened,
        options: MenuOptions,
        point: Option<(f32, f32)>,
        pick: impl Fn(&mut State, usize) + 'static,
    ) {
        let stay_open = options.stay_open_on_toggle;
        let paired = options.kit_trigger;
        let filtering = entries.len() > FILTER_AT;
        let mut menu = MenuState::new(anchor_key, entries, opened, options, pick);
        menu.point = point;
        // Migration is decided here, at open time, so key capture (which runs before
        // the next view) already knows: a press point or a paired trigger, and never a
        // filtered or stay-open menu (the kit Menu has neither a filter field nor a
        // stay-open pick).
        menu.migrated = !filtering && !stay_open && (point.is_some() || paired);
        self.overlay_menu = Some(menu);
    }

    /// Opens a plain popup menu (the common options).
    pub fn open_popup_menu(
        &mut self,
        anchor_key: impl Into<String>,
        entries: Vec<Entry>,
        opened: Opened,
        point: Option<(f32, f32)>,
        pick: impl Fn(&mut State, usize) + 'static,
    ) {
        self.open_menu(anchor_key, entries, opened, MenuOptions::default(), point, pick)
    }

    pub fn close_menu(&mut self) {
        self.overlay_menu = None;
    }

    /// The open menu's filter field, for its on_edit handler.
    pub fn menu_filter_mut(&mut self) -> &mut rune::TextEdit {
        &mut self.overlay_menu.as_mut().expect("a menu is open").filter
    }

    /// The pointer put the highlight on `index` (or took it off the rows with None).
    pub fn menu_set_highlight(&mut self, index: Option<usize>) {
        if let Some(menu) = &mut self.overlay_menu {
            menu.highlight = index;
            menu.by_pointer = index.is_some();
        }
    }

    /// Carries out a pick on the open menu: runs its pick closure, and closes the menu unless
    /// the row is a toggle that stays.
    pub fn menu_pick(&mut self, index: usize) {
        if let Some(menu) = self.overlay_menu.take() {
            let stays = menu.stays_open_on(index);
            (menu.pick)(self, index);
            if stays {
                self.overlay_menu = Some(menu);
            }
        }
    }
}

/// Draws the open menu (call only while State::overlay_menu is some).
pub fn view(state: &MenuState, s: &State, cx: &mut Cx<State>) -> El {
    let tokens = if state.options.dark {
        crate::theme::Tokens::DARK
    } else {
        s.tokens(cx)
    };
    let scale = s.text_scale(cx);
    let touch = cx.touch_controls();
    let shown = state.shown();
    let slot = state.entries.iter().any(Entry::has_slot);
    let on_sheet = touch && !state.options.hung;

    if state.migrated && !on_sheet {
        state.kit_rendered.set(true);
        return kit_view(state, s, cx, &tokens, scale);
    }
    state.kit_rendered.set(false);

    let rows = {
        let mut list = col().key("menu-rows").w_full().gap(0.0);
        for &index in &shown {
            let entry = &state.entries[index];
            if entry.separated && index != shown[0] {
                list = list.child(separator(if on_sheet { SHEET_PAD } else { PAD }, tokens.surface_border));
            }
            let highlighted = state.highlight == Some(index);
            list = list.child(row_el(
                entry,
                index,
                slot,
                highlighted,
                if on_sheet { SHEET_ROW_H } else { ROW_H },
                if on_sheet { SHEET_ROW_INSET } else { ROW_INSET },
                if on_sheet { SHEET_SLOT_W } else { SLOT_W },
                &tokens,
                scale,
            ));
        }
        if shown.is_empty() {
            let message = tr!("menu-no-matches", search = state.filter.text.trim());
            list = list.child(
                el().key("menu-no-matches").px(ROW_INSET).py(8.0).child(
                    text(message)
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink_muted),
                ),
            );
        }
        list
    };

    let header = if state.filtering() {
        field::single_line(
            "menu-filter",
            &tr!("menu-filter"),
            &state.filter,
            |st: &mut State| st.menu_filter_mut(),
            &tr!("menu-filter"),
            crate::keyboard::Kind::Search,
            &tokens,
            scale,
            Some(crate::widgets::round_button::glyph(
                "\u{ef7a}",
                18.0 * scale,
                tokens.ink_muted,
                true,
            )),
            None,
            |_st: &mut State, _tx: &mut Tx| {},
        )
    } else {
        el().key("menu-no-filter")
    };

    if on_sheet {
        let content = col().key("menu-sheet-content").w_full().gap(0.0).child(header).child(
            el().key("menu-scroll")
                .w_full()
                .max_h(cx.window_size().1 * 0.85)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(rows),
        );
        // The sheet's inset and title: the rows' own padding is the sheet's.
        return sheet::sheet(
            state.options.title.as_deref(),
            None,
            &tokens,
            scale,
            content,
            |st: &mut State| st.close_menu(),
            s,
            cx,
        );
    }

    let width = state.options.width.unwrap_or(WIDTH);
    let width = if touch {
        width.max(HUNG_TOUCH_W).min(cx.window_size().0 - 2. * GAP)
    } else {
        width
    };
    let align = if state.options.align_end {
        rune::Align::End
    } else {
        rune::Align::Start
    };
    el().key("menu-panel")
        .w(width)
        .radius(RADIUS)
        .fill(tokens.surface)
        .border(1.0, tokens.surface_border)
        .shadow(8.0, 24.0, tokens.surface_shadow)
        .padding(PAD)
        .anchored(state.anchor_key.clone(), Side::Bottom, align, GAP)
        .child(
            col().key("menu-panel-col").w_full().gap(0.0).child(header).child(
                el().key("menu-scroll")
                    .w_full()
                    .max_h(MAX_H)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(rows),
            ),
        )
}

/// Pairs a button element with the kit menu hung from it: wraps `trigger` in the kit's
/// `{anchor}-trigger` anchor row (the button's own key and press handlers stay on the
/// inner element, so chaining `.on_press` before this call keeps working), and stamps
/// its expanded/has-popup state from whether the open menu is this one. The button site
/// calls this on its element; `popup::view` mounts the overlay with
/// `Menu::new(anchor_key)` under the same anchor, pointer- or keyboard-opened alike.
/// Do not `.key(..)` the result: that would rename the anchor row the overlay hangs from.
pub fn kit_trigger(s: &State, anchor: &str, trigger: El, tokens: &Tokens, scale: f32) -> El {
    let k = crate::widgets::kit::kit(tokens, scale);
    let open = s.overlay_menu.as_ref().is_some_and(|menu| menu.anchor_key == anchor);
    rune_kit::Menu::new(anchor)
        .trigger(trigger)
        .open(open)
        .build_trigger(&k)
}

/// A migrated menu as a kit Menu mounted into the kit layer: entries converted to kit
/// items (see the `Entry` fields), picks routed back through `State::menu_pick` so the
/// store's close/stay semantics are the one behaviour, and dismissal (`on_close`)
/// clearing the store. The view returns a placeholder: the overlay lives in the kit
/// layer `app::view` drains into the kit root.
fn kit_view(state: &MenuState, s: &State, cx: &mut Cx<State>, tokens: &Tokens, scale: f32) -> El {
    let k = crate::widgets::kit::kit(tokens, scale);
    let width = state.options.width.unwrap_or(WIDTH);
    let width = if cx.touch_controls() {
        width.max(HUNG_TOUCH_W).min(cx.window_size().0 - 2. * GAP)
    } else {
        width
    };
    let mut menu = rune_kit::Menu::new(state.anchor_key.clone())
        .open(true)
        .gutter(GAP)
        .padding(PAD)
        .placement(if state.options.align_end {
            rune_kit::Placement::BottomEnd
        } else {
            rune_kit::Placement::BottomStart
        })
        .min_width(width)
        .max_width(width)
        .on_close(|st: &mut State| st.close_menu());
    // The title is the menu's accessible name in the kit (role="menu" aria-label); the
    // hand-drawn panel showed it only as a sheet title, never as a desktop header.
    if let Some(title) = &state.options.title {
        menu = menu.label(title.clone());
    }
    if let Some((x, y)) = state.point {
        menu = menu.at(x, y);
    }
    let any_icon = state.entries.iter().any(|entry| entry.icon.is_some());
    for (index, entry) in state.entries.iter().enumerate() {
        if entry.separated && index > 0 {
            menu = menu.separator();
        }
        let mut item = rune_kit::MenuItem::new(entry.label.clone());
        if let Some(key) = &entry.key {
            item = item.key(key.clone());
        }
        if let Some((glyph, filled)) = entry.icon {
            // Our icon-font glyph, as the entry's lead: filled follows the toggle state
            // exactly as the hand-drawn row drew it, in the entry's tint or the muted
            // ink (brand while toggled on).
            let toggled_on = entry.toggled == Some(true);
            let colour = entry
                .tint
                .unwrap_or(if toggled_on { tokens.brand } else { tokens.ink_muted });
            item = item.lead(
                el().key("row-slot").w(SLOT_W * scale).h(18.0 * scale).center().child(
                    text(glyph)
                        .font(text_style::icon_at(
                            18.0 * scale,
                            filled && (entry.toggled.is_none() || toggled_on),
                        ))
                        .color(colour),
                ),
            );
        } else if any_icon {
            // Keep the labels lined up past an empty slot, as the hand-drawn rows did.
            item = item.lead(el().key("row-slot").w(SLOT_W * scale).h(18.0 * scale));
        }
        // The kit check is its own trailing indicator: set it only where the entry has
        // no icon of its own (an icon row keeps the lead above and no kit check).
        if entry.icon.is_none()
            && let Some(checked) = entry.checked
        {
            item = item.checked(checked);
        }
        if entry.danger {
            item = item.danger(true);
        }
        if let Some(detail) = &entry.detail {
            item = item.description(detail.clone());
        }
        item = item.on_select(move |st: &mut State| st.menu_pick(index));
        menu = menu.item(item);
    }
    let mut layer = s.kit_layer();
    menu.build_overlay(&k, &mut layer);
    drop(layer);
    el().key("menu-kit-layer")
}

/// A separator line between a menu's groups.
pub fn separator(pad: f32, color: Color) -> El {
    el().key("menu-separator").w_full().h(1.0).fill(color).mx(pad).my(6.0)
}

/// One menu row. `index` is its entry's index (for the pick and highlight handlers).
#[allow(clippy::too_many_arguments)]
pub fn row_el(
    entry: &Entry,
    index: usize,
    slot: bool,
    highlighted: bool,
    height: f32,
    inset: f32,
    slot_w: f32,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let t = tokens;
    let label_color = if entry.danger { t.danger } else { t.ink };
    let mut content = row()
        .key("menu-row-content")
        .w_full()
        .h(height * scale)
        .px(inset)
        .gap(10.0)
        .center_y();
    if slot {
        let mut slot_el = el().key("row-slot").w(slot_w * scale).center();
        if entry.has_check() {
            slot_el = slot_el.child(
                text("\u{e5ca}")
                    .font(text_style::icon_at(18.0 * scale, true))
                    .color(t.ink),
            );
        } else if let Some((glyph, filled)) = entry.icon {
            let toggled_on = entry.toggled == Some(true);
            let icon_color = entry.tint.unwrap_or(if toggled_on { t.brand } else { t.ink_muted });
            slot_el = slot_el.child(
                text(glyph)
                    .font(text_style::icon_at(
                        18.0 * scale,
                        filled && (entry.toggled.is_none() || toggled_on),
                    ))
                    .color(icon_color),
            );
        }
        content = content.child(slot_el);
    }
    content = content.child(
        text(entry.label.clone())
            .key("row-label")
            .grow(1.0)
            .shrink()
            .truncate()
            .font(text_style::style("sm", scale))
            .color(label_color),
    );
    if let Some(detail) = &entry.detail {
        content = content.child(
            text(detail.clone())
                .font(text_style::style("xs", scale))
                .color(t.ink_muted),
        );
    }
    if entry.check_at_end && entry.has_check() {
        content = content.child(
            text("\u{e5ca}")
                .font(text_style::icon_at(18.0 * scale, true))
                .color(t.ink),
        );
    }
    let mut row_el = el()
        .key("menu-row")
        .role("menuitem")
        .label(entry.label.clone())
        .w_full()
        .radius(if height > ROW_H + 1.0 { 10.0 } else { RADIUS - PAD })
        .child(content)
        .on_press(move |s: &mut State| s.menu_pick(index))
        .on_hover_change(move |s: &mut State, hovered: bool, _tx: &mut Tx| {
            s.menu_set_highlight(hovered.then_some(index));
        });
    if highlighted {
        row_el = row_el.fill(t.inset_hover);
    }
    row_el
}

/// A hung panel of arbitrary content (the SyncPlay panel, an account menu's custom panel):
/// the menu's frame, placement and opening look. `content` is the caller's column. Opening,
/// closing and keys are the caller's (State::overlay_menu is for row menus; a panel's open
/// state lives with its owner, and its keys come through the owner's overlay_key).
pub fn panel_view(anchor_key: &str, width: f32, align_end: bool, dark: bool, tokens: &Tokens, content: El) -> El {
    let t = if dark { &crate::theme::Tokens::DARK } else { tokens };
    el().key("popup-panel")
        .w(width)
        .radius(RADIUS)
        .fill(t.surface)
        .border(1.0, t.surface_border)
        .shadow(8.0, 24.0, t.surface_shadow)
        .padding(PANEL_PAD)
        .anchored(
            anchor_key.to_owned(),
            Side::Bottom,
            if align_end {
                rune::Align::End
            } else {
                rune::Align::Start
            },
            GAP,
        )
        .child(content)
}

#[cfg(test)]
mod tests {
    use super::{Entry, MenuOutcome, MenuState, Opened, matching, step};
    use crate::keys::Press;
    use rune::{Key, Mods};

    fn entries(labels: &[&str]) -> Vec<Entry> {
        labels.iter().map(|label| Entry::new(*label)).collect()
    }

    fn press(key: Key) -> Press {
        Press {
            key,
            mods: Mods::default(),
        }
    }

    #[test]
    fn matching_is_case_insensitive_substring() {
        let list = entries(&["Movies", "Shows", "movies again"]);
        assert_eq!(matching(&list, ""), vec![0, 1, 2]);
        assert_eq!(matching(&list, "MOV"), vec![0, 2]);
        assert_eq!(matching(&list, "shows"), vec![1]);
        assert_eq!(matching(&list, "  x  "), Vec::<usize>::new());
    }

    #[test]
    fn step_wraps_and_starts_at_the_ends() {
        assert_eq!(step(None, 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
        assert_eq!(step(Some(2), 1, 3), Some(0));
        assert_eq!(step(Some(0), -1, 3), Some(2));
        assert_eq!(step(None, 1, 0), None);
    }

    #[test]
    fn keyboard_opening_starts_on_the_checked_row() {
        let list = vec![Entry::new("a"), Entry::new("b").checked(true), Entry::new("c")];
        let menu = MenuState::new("anchor", list, Opened::Keyboard, Default::default(), |_, _| {});
        assert_eq!(menu.highlight, Some(1));
        let menu = MenuState::new(
            "anchor",
            entries(&["a"]),
            Opened::Pointer,
            Default::default(),
            |_, _| {},
        );
        assert_eq!(menu.highlight, None);
    }

    #[test]
    fn arrows_move_and_wrap_enter_picks_escape_closes() {
        let mut menu = MenuState::new(
            "anchor",
            entries(&["a", "b"]),
            Opened::Keyboard,
            Default::default(),
            |_, _| {},
        );
        assert_eq!(menu.on_key(&press(Key::Down)), MenuOutcome::Handled);
        assert_eq!(menu.highlight, Some(1));
        assert_eq!(menu.on_key(&press(Key::Down)), MenuOutcome::Handled);
        assert_eq!(menu.highlight, Some(0), "wraps round");
        assert_eq!(menu.on_key(&press(Key::Enter)), MenuOutcome::Pick(0));
        assert_eq!(menu.on_key(&press(Key::Escape)), MenuOutcome::Close);
        assert_eq!(menu.on_key(&press(Key::Backspace)), MenuOutcome::Close);
    }

    #[test]
    fn filtering_hands_text_keys_back_but_keeps_navigation() {
        let labels: Vec<String> = (0..20).map(|i| format!("row {i}")).collect();
        let list: Vec<Entry> = labels.iter().map(|l| Entry::new(l.as_str())).collect();
        let mut menu = MenuState::new("anchor", list, Opened::Pointer, Default::default(), |_, _| {});
        menu.filter.text = "row 1".into();
        menu.tick();
        assert_eq!(
            menu.on_key(&press(Key::Text("x".into()))),
            MenuOutcome::None,
            "typing edits the filter"
        );
        assert_eq!(menu.on_key(&press(Key::Down)), MenuOutcome::Handled);
        assert!(menu.highlight.is_some_and(|i| menu.shown().contains(&i)));
    }
}
