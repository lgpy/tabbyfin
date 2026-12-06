//! The app's popup menu: a panel hung from a button, or from the pointer for a right-click, with
//! rows to pick from. Every list-style popup is one of these (an item's More and context menus,
//! the version pickers, the account menu), so they look and behave alike:
//!
//! - a select's menu ([`PopupMenu::over_anchor`]) opens over its box rather than under it, as
//!   wide as the box, its chosen row lying where the box shows the value, with the tick at the
//!   row's end;
//! - the pointer and the keyboard share one highlight, a filled row. A menu opened from the
//!   keyboard starts on its checked row, or its first; one opened with a click starts on none,
//!   until the pointer or an arrow picks one. A list taller than its panel or sheet opens
//!   scrolled to its checked row;
//! - a long menu (more than [`FILTER_AT`] rows) has a filter field over them, which has the
//!   keyboard: there Backspace, Space, Home, End and Left/Right edit it, and Enter picks the
//!   highlighted match, the first after each change;
//! - Up and Down move it, wrapping round, Home and End jump to the ends, Enter or Space picks;
//! - Esc, Backspace, Alt+Left and a click outside close it; Ctrl/Cmd+F closes it and tells the
//!   caller to open the search box;
//! - Tab and the horizontal arrows stay in it, so egui's focus pass can't hand the keyboard to a
//!   widget behind it (Enter would then press that as well).
//!
//! Whether a menu is open is egui's popup memory's, so `keys::egui_wants_keys` leaves the
//! keyboard to egui, and so to the menu, while it is. The highlight is kept in egui's temp data
//! under the menu's id: pages keep no menu state of their own. A menu nobody draws any more (its
//! page went, its card scrolled away) is closed by egui at the end of the pass.
//!
//! The rows are painted rather than egui buttons, so none of them takes egui's focus (the menu
//! reads its keys itself), and each tells AccessKit what it is. Lists that aren't menus (a
//! dialog's playlists, the player's tracks) draw the same rows with [`row`] and move their
//! highlight with [`step`], so they look and move like a menu.
//!
//! With touch, a menu or [`panel`] opens as a bottom sheet instead ([`sheet`]), with its rows a
//! finger's height and its title over them: the same calls, the same open state. The top bar's
//! (the account menu, SyncPlay) stay hung from their buttons, with the sheet's larger rows.

use std::borrow::Cow;

use egui::accesskit::Role;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Color32, CornerRadius, Id, Key, Layout, Margin, Modifiers, PopupAnchor, Rect, RectAlign, Response,
    Sense, SetOpenCommand, Stroke, TextFormat, Ui, WidgetInfo, pos2, vec2,
};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{ICON_CHECK, ICON_SEARCH};

use crate::i18n::tr;
use crate::keyboard;
use crate::keys;
use crate::motion;
use crate::theme::{self, text};
use crate::widgets::focus;
use crate::widgets::{badge, field, label, sheet};

/// A menu's width unless the caller sets one.
pub const WIDTH: f32 = 220.;
/// The panel's corner radius: between a control's (`radius_control`, 12) and a surface's (22).
pub const RADIUS: u8 = 16;
/// The room between the panel's edge and its rows. A row's corners are the panel's radius less
/// this, so they sit concentric inside the panel's.
const PAD: f32 = 6.;
/// A row's height at the default text size; larger text makes the rows taller.
const ROW_H: f32 = 34.;
/// The room left and right of a row's contents, and between its icon and label.
const ROW_INSET: f32 = 10.;
/// The icon or check slot before the labels: kept on every row once one row has an icon, so the
/// labels line up.
pub const SLOT_W: f32 = 18.;
/// The room between the panel and what it hangs from.
const GAP: f32 = 6.;
/// How far the panel travels out of its button as it opens, and how long it takes.
const SLIDE: f32 = 4.;
const OPEN: f64 = 0.120;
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
/// How a menu was opened, which decides where its highlight starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Pointer,
    Keyboard,
}

/// A row of a [`PopupMenu`].
pub struct Entry<'a> {
    label: Cow<'a, str>,
    /// What the row stands for, across frames: a list that changes under the highlight (the
    /// libraries a *More* menu hides as the window resizes) keeps it on the same entry by this,
    /// where a row's index would land on another.
    key: Option<Cow<'a, str>>,
    icon: Option<MaterialIcon>,
    tint: Option<Color32>,
    checked: Option<bool>,
    toggled: Option<bool>,
    detail: Option<Cow<'a, str>>,
    danger: bool,
    separated: bool,
    check_at_end: bool,
}

impl<'a> Entry<'a> {
    pub fn new(label: impl Into<Cow<'a, str>>) -> Self {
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

    /// What the row stands for, for a list whose rows change while the menu is open: the
    /// highlight follows the entry with this key rather than staying on its row's index.
    pub fn keyed(mut self, key: impl Into<Cow<'a, str>>) -> Self {
        self.key = Some(key.into());
        self
    }

    fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: MaterialIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The icon in a colour of its own (a watched tick's green, a favorite's red).
    pub fn tint(mut self, color: Color32) -> Self {
        self.tint = Some(color);
        self
    }

    /// One of a set of choices, with a check before the chosen one: a version, an account.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// The check of a [`checked`](Self::checked) row at its end rather than before its label, as
    /// a select's list has it: the labels then start where the select's box shows its value.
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
    pub fn detail(mut self, detail: impl Into<Cow<'a, str>>) -> Self {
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

/// What happened in a menu this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuResponse {
    /// The index of the entry picked; the menu has closed.
    pub chosen: Option<usize>,
    /// Ctrl/Cmd+F closed the menu: the caller opens the search box.
    pub search: bool,
}

/// What a menu remembers between frames, in egui's temp data.
#[derive(Clone, Debug, Default)]
struct State {
    highlight: Option<usize>,
    /// The key of the entry the highlight is on, where the entries have keys: the highlight
    /// follows it as the rows change.
    highlight_key: Option<String>,
    /// The pointer put the highlight where it is, so it goes when the pointer leaves the rows.
    by_pointer: bool,
    /// The menu has been drawn since it opened. On its first frame a long list (the Settings
    /// languages) scrolls to its checked row, so the choice isn't a scroll away.
    shown: bool,
    /// What's typed in a long menu's filter field.
    filter: String,
    /// The anchor had egui's focus as the menu opened (a Settings picker opened from the
    /// keyboard). A filter field takes it while the menu is open; it goes back when it closes.
    anchor_focused: bool,
}

/// A popup menu under `id`, opened with [`PopupMenu::open`] or [`PopupMenu::toggle`] (or
/// [`PopupMenu::opening_at_pointer`] for a right-click) and drawn every frame with
/// [`PopupMenu::show`], which does nothing while it's closed.
pub struct PopupMenu<'a> {
    id: Id,
    align: RectAlign,
    width: f32,
    at_pointer: bool,
    opening: bool,
    title: Option<&'a str>,
    hung: bool,
    stay_open_on_toggle: bool,
    over_anchor: Option<f32>,
    dark: bool,
}

impl<'a> PopupMenu<'a> {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            align: RectAlign::BOTTOM_START,
            width: WIDTH,
            at_pointer: false,
            opening: false,
            title: None,
            hung: false,
            stay_open_on_toggle: false,
            over_anchor: None,
            dark: false,
        }
    }

    /// Stays open when a row is toggled (a check box), so a list of them can be set in one go.
    /// Other rows still close it, and Esc and a click outside always do.
    pub fn stay_open_on_toggle(mut self) -> Self {
        self.stay_open_on_toggle = true;
        self
    }

    /// Hung from its button with touch too, rather than a sheet: for a button in the top bar,
    /// where a sheet rising from the other end of the screen would seem to come from nowhere. Its
    /// rows are a sheet's, for a finger.
    pub fn hung(mut self) -> Self {
        self.hung = true;
        self
    }

    /// A select's menu: it opens over its box, at least as wide, with its checked row where the
    /// box shows the value and the labels lined up with it, `text_inset` being how far in from
    /// the box's left edge the value starts. The pointer is then already on the chosen value,
    /// and the others are a short move up or down. A long menu (one with a filter field, or one
    /// that scrolls) hangs under its box as other menus do.
    pub fn over_anchor(mut self, text_inset: f32) -> Self {
        self.over_anchor = Some(text_inset);
        self
    }

    /// Drawn in the dark theme whichever is chosen: for a menu over the video.
    pub fn dark(mut self, dark: bool) -> Self {
        self.dark = dark;
        self
    }

    /// What the menu is for, over its rows when it opens as a sheet (with touch), where no
    /// button points at it.
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// Where the panel goes against what it hangs from, when it fits there; egui tries the
    /// other sides when it doesn't.
    pub fn align(mut self, align: RectAlign) -> Self {
        self.align = align;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// A context menu: it hangs from where the pointer was when it opened, and opens this frame
    /// when `open` (the anchor was right-clicked).
    pub fn opening_at_pointer(mut self, open: bool) -> Self {
        self.at_pointer = true;
        self.opening = open;
        self
    }

    pub fn is_open(ctx: &egui::Context, id: Id) -> bool {
        egui::Popup::is_id_open(ctx, id)
    }

    pub fn open(ctx: &egui::Context, id: Id, opened: Opened) {
        reset(ctx, id, opened);
        egui::Popup::open_id(ctx, id);
        ctx.request_repaint();
    }

    pub fn close(ctx: &egui::Context, id: Id) {
        egui::Popup::close_id(ctx, id);
    }

    /// Opens the menu, or closes it when it's open: what clicking its button does.
    pub fn toggle(ctx: &egui::Context, id: Id, opened: Opened) {
        if Self::is_open(ctx, id) {
            Self::close(ctx, id);
        } else {
            Self::open(ctx, id, opened);
        }
    }

    /// Draws the menu hung from `anchor` while it's open, with `entries`, and reads its keys.
    pub fn show(self, anchor: &Response, entries: &[Entry]) -> MenuResponse {
        let ctx = anchor.ctx.clone();
        let id = self.id;
        let mut out = MenuResponse::default();
        if self.opening {
            reset(&ctx, id, Opened::Pointer);
        } else if !Self::is_open(&ctx, id) {
            closed(anchor, id);
            return out;
        }
        let mut state = ctx.data(|data| data.get_temp::<State>(state_id(id)).unwrap_or_default());
        let first_frame = !state.shown;
        if first_frame {
            state.anchor_focused = anchor.has_focus();
            state.shown = true;
            ctx.data_mut(|data| data.insert_temp(state_id(id), state.clone()));
        }
        // A long menu has a filter field over its rows, which takes the keys that edit text.
        let filtering = entries.len() > FILTER_AT;

        // The menu's keys. egui gives them to nothing else while a popup is open, but would still
        // move its focus behind the menu with Tab or an arrow.
        let take = |modifiers, key| keys::take_exact(&ctx, modifiers, key);
        let sideways = !filtering && (take(Modifiers::NONE, Key::ArrowLeft) | take(Modifiers::NONE, Key::ArrowRight));
        if take(Modifiers::NONE, Key::Tab) | take(Modifiers::SHIFT, Key::Tab) | sideways {
            cancel_focus(&ctx);
        }
        if (!filtering && take(Modifiers::NONE, Key::Backspace)) | take(Modifiers::ALT, Key::ArrowLeft) {
            Self::close(&ctx, id);
            closed(anchor, id);
            return out;
        }
        if take(Modifiers::COMMAND, Key::F) {
            Self::close(&ctx, id);
            closed(anchor, id);
            out.search = true;
            return out;
        }
        // Opened from the keyboard, the highlight starts on the checked row rather than the first.
        let checked = entries.iter().position(|entry| entry.checked == Some(true));
        if first_frame && state.highlight.is_some() && checked.is_some() {
            state.highlight = checked;
        }
        // The highlight follows its entry, not its row: a list whose rows changed under it (the
        // libraries a *More* menu hides as the window narrows) keeps it on the same entry, and
        // loses it once that entry's row is gone (the window grew and the library shows as a tab).
        if let Some(key) = state.highlight_key.as_deref()
            && state
                .highlight
                .and_then(|index| entries.get(index))
                .and_then(Entry::key)
                != Some(key)
        {
            state.highlight = entries.iter().position(|entry| entry.key() == Some(key));
            state.by_pointer = false;
        }
        // The keys walk the rows the filter showed last frame: none of them change it.
        let shown = matching(entries, &state.filter);
        let mut moved = false;
        let down = take(Modifiers::NONE, Key::ArrowDown);
        let up = take(Modifiers::NONE, Key::ArrowUp);
        if down | up {
            let at = state
                .highlight
                .and_then(|index| shown.iter().position(|&row| row == index));
            state.highlight = step(at, if down { 1 } else { -1 }, shown.len()).map(|at| shown[at]);
            moved = true;
        }
        if !filtering && take(Modifiers::NONE, Key::Home) {
            state.highlight = shown.first().copied();
            moved = true;
        }
        if !filtering && take(Modifiers::NONE, Key::End) {
            state.highlight = shown.last().copied();
            moved = true;
        }
        if moved {
            state.by_pointer = false;
            cancel_focus(&ctx);
        }
        let pick = take(Modifiers::NONE, Key::Enter) | (!filtering && take(Modifiers::NONE, Key::Space));
        if pick && let Some(index) = state.highlight.filter(|index| shown.contains(index)) {
            out.chosen = Some(index);
        }

        let slot = entries.iter().any(Entry::has_slot);
        let touch = crate::layout::touch(&ctx);
        let on_sheet = touch && !self.hung;
        // The filter field, pinned over the rows. It takes the keyboard as the menu opens, but
        // not with touch, where that would raise the soft keyboard over the list: a tap does.
        let filter = std::mem::take(&mut state.filter);
        let focus_filter = first_frame && !touch;
        let header = move |ui: &mut Ui| {
            let mut filter = filter;
            let changed = filtering && filter_field(ui, id.with("filter"), &mut filter, focus_filter);
            (filter, changed)
        };
        // The rows, in a menu's panel or on a sheet. With touch they're a finger's size, and a
        // row is filled while a finger is on it, not by hover: the pointer stays where the last
        // tap left it.
        let mut rows = |ui: &mut Ui, (filter, changed): (String, bool)| {
            let shown = matching(entries, &filter);
            if changed {
                // A different filter: the highlight goes to its first match, for Enter to pick.
                state.highlight = shown.first().copied();
                state.by_pointer = false;
                ui.ctx().request_repaint();
            }
            let reveal = moved || changed;
            let inner = ui.available_width();
            let pointer_moved = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
            let mut hovered = None;
            for (at, &index) in shown.iter().enumerate() {
                let entry = &entries[index];
                if entry.separated && at > 0 {
                    if on_sheet {
                        sheet::separator(ui, SHEET_PAD, theme::tokens_of(ui).surface_border);
                    } else {
                        separator(ui);
                    }
                }
                let height = if touch { sheet_row_height(ui) } else { row_height(ui) };
                let (rect, response) = ui.allocate_exact_size(vec2(inner, height), Sense::CLICK);
                if response.hovered() && !touch {
                    hovered = Some(index);
                    if pointer_moved {
                        state.highlight = Some(index);
                        state.by_pointer = true;
                    }
                }
                let highlighted = state.highlight == Some(index) || (touch && response.is_pointer_button_down_on());
                if highlighted && reveal {
                    ui.scroll_to_rect(rect, None);
                } else if first_frame && checked == Some(index) {
                    ui.scroll_to_rect(rect, Some(Align::Center));
                }
                paint_row(
                    ui,
                    rect,
                    entry,
                    slot,
                    highlighted.then(|| theme::tokens_of(ui).inset_hover),
                    touch,
                );
                response.widget_info(|| row_info(entry, true));
                if response.clicked() {
                    out.chosen = Some(index);
                }
            }
            if shown.is_empty() {
                let message = tr!("menu-no-matches", search = filter.trim());
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(ROW_INSET as i8, 8))
                    .show(ui, |ui| ui.label(label::muted(ui, message)));
            }
            if hovered.is_none() && pointer_moved && state.by_pointer {
                state.highlight = None;
            }
            state.filter = filter;
        };

        if on_sheet {
            if self.opening {
                egui::Popup::open_id(&ctx, id);
            }
            let inset = SHEET_PAD + SHEET_ROW_INSET;
            sheet::show_pinned(&ctx, id, self.title, SHEET_PAD, inset, header, rows);
        } else {
            // Larger rows need more room, though never more than the window has.
            let width = if touch {
                self.width.max(HUNG_TOUCH_W).min(ctx.content_rect().width() - 2. * GAP)
            } else {
                self.width
            };
            let style = ctx.global_style();
            let row_h = row_height_in(&style, touch);
            let separated: Vec<bool> = entries.iter().map(|entry| entry.separated).collect();
            let over = self
                .over_anchor
                .filter(|_| !self.at_pointer && !filtering)
                .map(|text_inset| text_inset - if slot { SLOT_W + ROW_INSET } else { 0. })
                .and_then(|text_inset| over_anchor(anchor.rect, text_inset, width, &separated, checked, row_h));
            let width = over.map_or(width, |rect| rect.width());
            let (anchor_at, align) = match (over, self.at_pointer) {
                (Some(rect), _) => (PopupAnchor::ParentRect(rect), OVER),
                (None, true) => (PopupAnchor::PointerFixed, self.align),
                (None, false) => (PopupAnchor::from(anchor), self.align),
            };
            let open_memory = if self.opening {
                Some(SetOpenCommand::Bool(true))
            } else {
                None
            };
            show_panel(
                id,
                anchor,
                anchor_at,
                open_memory,
                align,
                over.is_some(),
                self.dark,
                width,
                PAD,
                |ui| {
                    let filter = header(ui);
                    egui::ScrollArea::vertical().max_height(MAX_H).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        rows(ui, filter);
                    });
                },
            );
        }

        // Remember what the highlight is on, by key, for the next frame's rows.
        state.highlight_key = state
            .highlight
            .and_then(|index| entries.get(index))
            .and_then(Entry::key)
            .map(str::to_owned);
        ctx.data_mut(|data| data.insert_temp(state_id(id), state));
        let stays_open = out
            .chosen
            .is_some_and(|index| self.stay_open_on_toggle && entries[index].toggled.is_some());
        if out.chosen.is_some() && !stays_open {
            Self::close(&ctx, id);
            closed(anchor, id);
        }
        out
    }
}

/// Marks the popup `id` as the submenu of the menu `ui` draws in, while `open`. A click in a
/// popup of its own is a click outside the menu that holds it, which egui would close: it spares
/// only a submenu the menu's state names. A menu with several submenus names the open one: a
/// closed one clears the name only when it's its own.
pub fn mark_submenu(ui: &Ui, id: Id, open: bool) {
    egui::menu::MenuState::from_id(ui.ctx(), ui.layer_id().id, |state| {
        if open {
            state.open_item = Some(id);
        } else if state.open_item == Some(id) {
            state.open_item = None;
        }
    });
}

/// A long menu's filter field, `ui`'s width with room under it, focused when `focus`. Returns
/// whether its text changed.
fn filter_field(ui: &mut Ui, id: Id, filter: &mut String, focus: bool) -> bool {
    let edit = field::with_leading(ui, id, filter, &tr!("menu-filter"));
    let response = ui.add(edit);
    field::shown(&response, keyboard::Kind::Search);
    if focus {
        response.request_focus();
    }
    field::leading(ui, &response, ICON_SEARCH);
    ui.add_space(PAD);
    response.changed()
}

/// The indices of the `entries` whose labels contain `filter`, ignoring case: all of them while
/// it's empty.
fn matching(entries: &[Entry], filter: &str) -> Vec<usize> {
    let filter = filter.trim().to_lowercase();
    (0..entries.len())
        .filter(|&index| filter.is_empty() || entries[index].label.to_lowercase().contains(&filter))
        .collect()
}

/// Once a menu has closed, however it closed (a pick, Esc, a click outside), the keyboard goes
/// back to its anchor if that had it when the menu opened, as it would from a short menu: a long
/// menu's filter field took it.
fn closed(anchor: &Response, id: Id) {
    let ctx = &anchor.ctx;
    let Some(mut state) = ctx.data(|data| data.get_temp::<State>(state_id(id))) else {
        return;
    };
    if !state.shown {
        return;
    }
    if state.anchor_focused {
        anchor.request_focus();
    } else {
        ctx.memory_mut(|memory| memory.surrender_focus(id.with("filter")));
    }
    state.shown = false;
    ctx.data_mut(|data| data.insert_temp(state_id(id), state));
}

/// A menu's panel hung from `anchor` while popup `id` is open, with contents of the caller's own
/// laid out like a small surface (headings, inset rows, buttons): for a popup that is more
/// than a list of rows (the SyncPlay panel). It has the menu's frame, placement and opening
/// motion, with [`PANEL_PAD`] of room inside, closes on Esc or a click outside, and `content`
/// gets a `Ui` of the panel's inner width with no room between rows. `touch` says how it opens
/// with touch. Opening, closing and keys are the caller's (egui's `Popup::open_id` and friends).
/// Returns what `content` returned, or `None` while it's closed.
pub fn panel<R>(
    id: Id,
    anchor: &Response,
    align: RectAlign,
    width: f32,
    touch: OnTouch,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    if !egui::Popup::is_id_open(&anchor.ctx, id) {
        return None;
    }
    let mut width = width;
    let mut anchor_at = PopupAnchor::from(anchor);
    if crate::layout::touch(&anchor.ctx) {
        match touch {
            OnTouch::Sheet(title) => return sheet::show(&anchor.ctx, id, title, PANEL_PAD, PANEL_PAD, content),
            OnTouch::Hung => {
                // On a phone a panel is nearly the window's width, wider than the room to the
                // left of a button that isn't the bar's last: hung by that button's right edge it
                // would run off the screen and be pushed flat against its left edge. It keeps
                // the page's margin from both sides instead, hung as far right as that lets it.
                let window = anchor.ctx.content_rect();
                let side = crate::layout::side(&anchor.ctx);
                width = width.min(window.width() - 2. * side);
                if align == RectAlign::BOTTOM_END
                    && let PopupAnchor::ParentRect(button) = anchor_at
                {
                    let right = button
                        .right()
                        .max(window.left() + side + width)
                        .min(window.right() - side);
                    anchor_at = PopupAnchor::ParentRect(button.translate(egui::vec2(right - button.right(), 0.)));
                }
            }
        }
    }
    show_panel(
        id, anchor, anchor_at, None, align, true, false, width, PANEL_PAD, content,
    )
}

/// How a [`panel`] opens with touch.
#[derive(Clone, Copy, Debug)]
pub enum OnTouch<'a> {
    /// As a bottom sheet, titled when it has no heading of its own.
    Sheet(Option<&'a str>),
    /// Hung from its button as on the desktop: for a button in the top bar, where a sheet rising
    /// from the other end of the screen would seem to come from nowhere.
    Hung,
}

/// The room inside a [`panel`]: a surface's padding scaled down to a popup.
pub const PANEL_PAD: f32 = 16.;

/// A [`panel`]'s top: its title, with `status` at the right end as a dot and a note, over a
/// muted line saying what the panel is for.
pub fn panel_heading(ui: &mut Ui, title: &str, status: Option<(&str, Color32)>, line: &str) {
    // A row is wrapped in `ui.horizontal` so that it measures only itself: a `with_layout`
    // directly in a vertical `Ui` would take the height left in the panel.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            if let Some((note, dot)) = status {
                ui.label(label::note(ui, note));
                badge::dot(ui, dot);
            }
            // The title takes what's left, so a long one truncates rather than pushing the
            // state out of the panel.
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let title = label::title(ui, title).font(text::font(ui, "lg"));
                ui.add(egui::Label::new(title).truncate());
            });
        });
    });
    ui.add_space(theme::SPACE.xs);
    // Left aligned: in the panel's justified layout a wrapped line would be stretched to both
    // edges.
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        ui.label(label::muted(ui, line));
    });
}

/// A [`panel`]'s section: its overline `height` tall, with `right` (its controls) at the other
/// end.
pub fn panel_section(ui: &mut Ui, title: &str, height: f32, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_height(height);
        ui.label(label::overline(ui, title));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            // Room for the keyboard's ring inside the panel's edge.
            ui.add_space(focus::GAP + focus::WIDTH);
            right(ui);
        });
    });
    ui.add_space(theme::SPACE.xs);
}

#[expect(clippy::too_many_arguments, reason = "one caller each for menus and panels")]
fn show_panel<R>(
    id: Id,
    anchor: &Response,
    anchor_at: PopupAnchor,
    open_memory: Option<SetOpenCommand>,
    align: RectAlign,
    pin_align: bool,
    dark: bool,
    width: f32,
    pad: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let ctx = anchor.ctx.clone();
    // A menu over its box (pinned there) lies where it is from its first frame: it doesn't move
    // out of anything.
    let over = align == OVER;
    // Opening, the panel fades in and moves out of what it hangs from.
    let t = if theme::animations(&ctx) {
        let now = ctx.input(|input| input.time);
        let t = motion::progress(motion::appear(&ctx, id), now, 0., OPEN);
        if t < 1. {
            ctx.request_repaint();
        }
        t
    } else {
        1.
    };
    let tokens = if dark {
        &theme::Tokens::DARK
    } else {
        theme::tokens(&ctx.global_style().visuals)
    };
    let frame = frame(tokens)
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::same(pad as i8));
    let popup = egui::Popup::new(id, ctx, anchor_at, anchor.layer_id)
        .kind(egui::PopupKind::Popup)
        .open_memory(open_memory)
        .align(align)
        .gap(if over { 0. } else { GAP - SLIDE * (1. - t) })
        .width(width)
        .layout(Layout::top_down_justified(Align::Min))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(frame);
    // A panel's caller chose its side (the track picker keeps its panel beside its opener), so
    // egui mustn't move it to the other side when the window is short. A menu leaves it to egui,
    // which flips menus that would run past the window.
    let popup = if pin_align {
        popup.align_alternatives(&[])
    } else {
        popup
    };
    popup
        .show(|ui| {
            if dark {
                ui.style_mut().visuals = egui::Visuals::dark();
            }
            ui.set_opacity(t);
            // An `Area` shrinks to its contents; the panel keeps its width as they change.
            ui.set_width(width - 2. * pad);
            ui.spacing_mut().item_spacing.y = 0.;
            content(ui)
        })
        .map(|shown| shown.inner)
}
/// A popup's frame, without its radius and margin: a surface with its outline and a smaller
/// version of its shadow ([`theme::popup_shadow`]). Menus and toasts draw in it, and tooltips in
/// egui's `Frame::popup`, which `theme::visuals` gives the same fill, outline and shadow.
pub fn frame(tokens: &theme::Tokens) -> egui::Frame {
    egui::Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1., tokens.surface_border))
        .shadow(theme::popup_shadow(tokens))
}

/// A popup's frame over the video, `margin` inside: the player's menus and its up-next card. It
/// draws in `theme::over_video`, the dark theme's surface whichever theme is chosen, with a popup's
/// radius and a shadow dark enough to lift it off a dark frame.
pub fn over_video_frame(margin: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(theme::over_video::MENU)
        .stroke(Stroke::new(1., theme::over_video::MENU_BORDER))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(margin))
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: theme::over_video::SHADOW,
        })
}

fn state_id(id: Id) -> Id {
    id.with("popup_menu_state")
}

/// Puts the highlight where a menu opened `opened` starts.
fn reset(ctx: &egui::Context, id: Id, opened: Opened) {
    let state = State {
        highlight: (opened == Opened::Keyboard).then_some(0),
        by_pointer: false,
        ..State::default()
    };
    ctx.data_mut(|data| data.insert_temp(state_id(id), state));
}

/// One of a menu's rows in a list of the caller's own, `ui`'s width, filled with `fill` while
/// `highlighted` or under the pointer (the player's menus pass the dark theme's, whichever theme
/// is chosen). It takes no focus: the list reads its keys itself. `slot` keeps the icon's room on a
/// row without one, as a menu does once any of its rows has one.
pub fn row(ui: &mut Ui, entry: &Entry, slot: bool, highlighted: bool, fill: Color32) -> Response {
    let height = row_height(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::CLICK);
    let highlight = (highlighted || response.hovered()).then_some(fill);
    paint_row(ui, rect, entry, slot || entry.has_slot(), highlight, false);
    response.widget_info(|| row_info(entry, false));
    response
}

/// A row's height, taller with larger text.
///
/// A finger's height with touch.
pub fn row_height(ui: &Ui) -> f32 {
    row_height_in(ui.style(), crate::layout::touch(ui.ctx()))
}

fn row_height_in(style: &egui::Style, touch: bool) -> f32 {
    let height = ROW_H.max(text::font_of(style, "sm").size + 20.);
    if touch {
        height.max(crate::layout::TARGET)
    } else {
        height
    }
}

/// A panel's top left on the top left of the rect it hangs from: a menu over its box.
const OVER: RectAlign = RectAlign {
    parent: Align2::LEFT_TOP,
    child: Align2::LEFT_TOP,
};

/// Where a select's list goes over its box `anchor`, rows `row_h` tall (`separated` saying which
/// have a line above them): its `checked` row (or its first) lies on the box, middle on middle,
/// and its labels start `text_inset` in from the box's left as the value does. It's the box's
/// width, the labels' room kept either side, or `min_width` if that's wider, growing to the
/// right. `None` when the list would scroll, and so hangs under its box.
pub fn over_anchor(
    anchor: Rect,
    text_inset: f32,
    min_width: f32,
    separated: &[bool],
    checked: Option<usize>,
    row_h: f32,
) -> Option<Rect> {
    if separated.is_empty() {
        return None;
    }
    let line = 2. * PAD + 1.;
    let lines = |rows: &[bool]| rows.iter().skip(1).filter(|&&separated| separated).count() as f32;
    let height = row_h * separated.len() as f32 + line * lines(separated) + 2. * PAD;
    if height > MAX_H + 2. * PAD {
        return None;
    }
    let chosen = checked.unwrap_or(0).min(separated.len() - 1);
    let above = row_h * chosen as f32 + line * lines(&separated[..=chosen]);
    let shift = PAD + ROW_INSET - text_inset;
    let top = anchor.center().y - row_h / 2. - above - PAD;
    let width = (anchor.width() + 2. * shift).max(min_width);
    Some(Rect::from_min_size(pos2(anchor.left() - shift, top), vec2(width, 0.)))
}

/// A sheet's row: a list row's height on a phone, taller with larger text.
fn sheet_row_height(ui: &Ui) -> f32 {
    SHEET_ROW_H.max(text::font(ui, "base").size + 32.)
}

/// Up and Down wrap round. In a menu opened with a click, Down starts at the top and Up at the
/// bottom.
pub fn step(current: Option<usize>, step: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match current {
        Some(index) => (index as i32 + step).rem_euclid(len as i32) as usize,
        None if step > 0 => 0,
        None => len - 1,
    })
}

/// Cancels the focus move egui queued for a Tab or an arrow pressed while a menu is open.
fn cancel_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
}

/// A line across the panel, edge to edge, with room above and below.
pub fn separator(ui: &mut Ui) {
    separator_in(ui, theme::tokens_of(ui).surface_border);
}

/// [`separator`] in the caller's colour, for a panel over the video.
pub fn separator_in(ui: &mut Ui, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2. * PAD + 1.), Sense::hover());
    let y = rect.center().y;
    ui.painter()
        .hline((rect.left() - PAD)..=(rect.right() + PAD), y, Stroke::new(1., colour));
}

/// `highlight` is the row's fill while it's highlighted (a danger row has its own). `on_sheet`
/// draws it a size up, for a finger: larger text and icon, more room.
fn paint_row(ui: &Ui, rect: Rect, entry: &Entry, slot: bool, highlight: Option<Color32>, on_sheet: bool) {
    let tokens = theme::tokens_of(ui);
    let painter = ui.painter();
    let color = if entry.danger { tokens.danger } else { tokens.ink };
    let (inset, slot_w, radius) = if on_sheet {
        (SHEET_ROW_INSET, SHEET_SLOT_W, tokens.radius_control)
    } else {
        (ROW_INSET, SLOT_W, RADIUS - PAD as u8)
    };
    let (label_font, detail_font) = if on_sheet {
        (text::font(ui, "base"), text::font(ui, "sm"))
    } else {
        (text::font(ui, "sm"), text::font(ui, "xs"))
    };
    if let Some(fill) = highlight {
        let fill = if entry.danger {
            tokens.danger.gamma_multiply(0.14)
        } else {
            fill
        };
        painter.rect_filled(rect, CornerRadius::same(radius), fill);
    }

    let mut x = rect.left() + inset;
    if slot {
        let icon = if entry.has_check() && !entry.check_at_end {
            Some(ICON_CHECK)
        } else {
            entry.icon
        };
        if let Some(icon) = icon {
            let mut font = text::icon(ui, icon.font_family());
            if on_sheet {
                font.size = text::font(ui, "xl").size;
            }
            // On a sheet the chosen one's tick is the brand's, so it reads at a glance.
            let tint = match entry.tint {
                Some(tint) => tint,
                None if on_sheet && entry.has_check() && !entry.danger => tokens.brand,
                None => color,
            };
            painter.text(
                pos2(x + slot_w / 2., rect.center().y),
                Align2::CENTER_CENTER,
                icon.codepoint,
                font,
                tint,
            );
        }
        x += slot_w + inset;
    }

    let mut right = rect.right() - inset;
    if entry.check_at_end && entry.has_check() {
        let font = text::icon(ui, ICON_CHECK.font_family());
        let tint = entry.tint.unwrap_or(tokens.brand);
        painter.text(
            pos2(right - slot_w / 2., rect.center().y),
            Align2::CENTER_CENTER,
            ICON_CHECK.codepoint,
            font,
            tint,
        );
    }
    if entry.check_at_end {
        right -= slot_w + inset;
    }
    if let Some(detail) = &entry.detail {
        let galley = painter.layout_no_wrap(detail.to_string(), detail_font, tokens.ink_muted);
        right -= galley.size().x;
        painter.galley(
            pos2(right, rect.center().y - galley.size().y / 2.),
            galley,
            tokens.ink_muted,
        );
        right -= inset;
    }

    // A label too long for the row ends in an ellipsis.
    let mut job = LayoutJob::single_section(
        entry.label.to_string(),
        TextFormat {
            font_id: label_font,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width((right - x).max(0.));
    let galley = painter.layout_job(job);
    painter.galley(pos2(x, rect.center().y - galley.size().y / 2.), galley, color);
}

/// What a row is to AccessKit: a menu item in a menu, a radio button, check box or button in a
/// list of its own. Its name has the detail too: two accounts with the same name on different
/// servers differ only there.
fn row_info(entry: &Entry, in_menu: bool) -> WidgetInfo {
    let name = match &entry.detail {
        Some(detail) => format!("{}, {detail}", entry.label),
        None => entry.label.to_string(),
    };
    let (radio, check_box, item) = if in_menu {
        (Role::MenuItemRadio, Role::MenuItemCheckBox, Role::MenuItem)
    } else {
        (Role::RadioButton, Role::CheckBox, Role::Button)
    };
    match (entry.checked, entry.toggled) {
        (Some(checked), _) => WidgetInfo::selected(radio, true, checked, name),
        (None, Some(on)) => WidgetInfo::selected(check_box, true, on, name),
        (None, None) => WidgetInfo::labeled(item, true, name),
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event, Key, Modifiers};

    use super::{Entry, MenuResponse, Opened, PopupMenu, step};

    #[test]
    fn the_highlight_wraps_round() {
        assert_eq!(step(Some(0), 1, 3), Some(1));
        assert_eq!(step(Some(2), 1, 3), Some(0));
        assert_eq!(step(Some(0), -1, 3), Some(2));
        // A menu opened with a click: Down starts at the top, Up at the bottom.
        assert_eq!(step(None, 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
        assert_eq!(step(Some(0), 1, 0), None);
    }

    /// Runs one frame with `keys` pressed, a button and its menu of three rows in it, the menu
    /// opened before the frame as `opened` (or left closed).
    fn frame(ctx: &egui::Context, opened: Option<Opened>, keys: &[(Modifiers, Key)]) -> (MenuResponse, Vec<Event>) {
        let id = egui::Id::unique("menu");
        if let Some(opened) = opened {
            PopupMenu::open(ctx, id, opened);
        }
        let mut input = egui::RawInput::default();
        for &(modifiers, key) in keys {
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
        }
        let mut response = MenuResponse::default();
        let mut left = Vec::new();
        let mut output = ctx.run_ui(input, |ui| {
            let button = ui.button("More");
            let entries = [Entry::new("One"), Entry::new("Two"), Entry::new("Three").separated()];
            response = PopupMenu::new(id).show(&button, &entries);
            left = ui.input(|input| input.events.clone());
        });
        // The deltas are the renderer's to apply; a test has none.
        output.textures_delta.clear();
        (response, left)
    }

    /// Runs one frame with `keys` pressed over `entries`, the menu opened before the frame as
    /// `opened` (or left closed).
    fn frame_with(
        ctx: &egui::Context,
        opened: Option<Opened>,
        keys: &[(Modifiers, Key)],
        entries: &[Entry<'static>],
    ) -> MenuResponse {
        let id = egui::Id::unique("keyed");
        if let Some(opened) = opened {
            PopupMenu::open(ctx, id, opened);
        }
        let mut input = egui::RawInput::default();
        for &(modifiers, key) in keys {
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
        }
        let mut response = MenuResponse::default();
        let mut output = ctx.run_ui(input, |ui| {
            let button = ui.button("More");
            response = PopupMenu::new(id).show(&button, entries);
        });
        output.textures_delta.clear();
        response
    }

    /// The highlight follows its entry, not its row: a list whose rows change under it (the
    /// libraries a *More* menu hides as the window narrows) keeps it on the same entry, and loses
    /// it once that entry has no row any more.
    #[test]
    fn the_highlight_follows_its_entry_as_the_rows_change() {
        let ctx = egui::Context::default();
        let keyed = |names: &[&'static str]| -> Vec<Entry<'static>> {
            names.iter().map(|name| Entry::new(*name).keyed(*name)).collect()
        };
        let down = (Modifiers::NONE, Key::ArrowDown);
        let enter = (Modifiers::NONE, Key::Enter);

        // Opened from the keyboard, the highlight starts on the first row; Down moves it to B.
        frame_with(&ctx, Some(Opened::Keyboard), &[], &keyed(&["A", "B", "C"]));
        frame_with(&ctx, None, &[down], &keyed(&["A", "B", "C"]));
        // A row appears above it: its row moved, its entry didn't.
        frame_with(&ctx, None, &[], &keyed(&["X", "A", "B", "C"]));
        let response = frame_with(&ctx, None, &[enter], &keyed(&["X", "A", "B", "C"]));
        assert_eq!(response.chosen, Some(2), "still on B");

        // B's row goes (the window grew and B shows as a tab): the highlight goes with it.
        frame_with(&ctx, Some(Opened::Keyboard), &[], &keyed(&["A", "B", "C"]));
        frame_with(&ctx, None, &[down], &keyed(&["A", "B", "C"]));
        frame_with(&ctx, None, &[], &keyed(&["A", "C"]));
        let response = frame_with(&ctx, None, &[enter], &keyed(&["A", "C"]));
        assert_eq!(response.chosen, None, "nothing to pick");
    }

    #[test]
    fn the_keyboard_walks_and_picks() {
        let ctx = egui::Context::default();
        // Opened from the keyboard it starts on the first row: two Downs and Enter pick the third.
        let down = (Modifiers::NONE, Key::ArrowDown);
        let (response, _) = frame(&ctx, Some(Opened::Keyboard), &[down]);
        assert_eq!(response.chosen, None);
        let (response, left) = frame(&ctx, None, &[down, (Modifiers::NONE, Key::Enter)]);
        assert_eq!(response.chosen, Some(2));
        assert!(left.is_empty());
        assert!(!PopupMenu::is_open(&ctx, egui::Id::unique("menu")));
    }

    #[test]
    fn enter_in_a_clicked_open_menu_waits_for_a_highlight() {
        let ctx = egui::Context::default();
        let (response, _) = frame(&ctx, Some(Opened::Pointer), &[(Modifiers::NONE, Key::Enter)]);
        assert_eq!(response.chosen, None);
        // Up from nothing is the last row.
        let (response, _) = frame(
            &ctx,
            None,
            &[(Modifiers::NONE, Key::ArrowUp), (Modifiers::NONE, Key::Enter)],
        );
        assert_eq!(response.chosen, Some(2));
    }

    #[test]
    fn back_keys_close_it_and_ctrl_f_asks_for_search() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("menu");
        let (_, left) = frame(&ctx, Some(Opened::Keyboard), &[(Modifiers::NONE, Key::Backspace)]);
        assert!(left.is_empty());
        assert!(!PopupMenu::is_open(&ctx, id));

        let (_, _) = frame(&ctx, Some(Opened::Keyboard), &[(Modifiers::ALT, Key::ArrowLeft)]);
        assert!(!PopupMenu::is_open(&ctx, id));

        let command = Modifiers {
            ctrl: !cfg!(target_os = "macos"),
            mac_cmd: cfg!(target_os = "macos"),
            command: true,
            ..Default::default()
        };
        let (response, left) = frame(&ctx, Some(Opened::Keyboard), &[(command, Key::F)]);
        assert!(response.search);
        assert!(left.is_empty());
        assert!(!PopupMenu::is_open(&ctx, id));
    }

    #[test]
    fn rows_outside_a_menu_say_what_they_are() {
        use egui::accesskit::Role;

        let info = |entry: &Entry| super::row_info(entry, false);
        assert_eq!(info(&Entry::new("Drama").toggled(true)).role, Role::CheckBox);
        assert_eq!(info(&Entry::new("Drama").toggled(true)).selected, Some(true));
        assert_eq!(info(&Entry::new("English").checked(false)).role, Role::RadioButton);
        assert_eq!(info(&Entry::new("Watch later")).role, Role::Button);
        assert_eq!(
            super::row_info(&Entry::new("Drama").toggled(false), true).role,
            Role::MenuItemCheckBox
        );
    }

    #[test]
    fn a_closed_menu_leaves_the_keys_alone() {
        let ctx = egui::Context::default();
        let keys = [(Modifiers::NONE, Key::Tab), (Modifiers::NONE, Key::Backspace)];
        let (response, left) = frame(&ctx, None, &keys);
        assert_eq!(response, MenuResponse::default());
        assert_eq!(left.len(), 2);
    }

    #[test]
    fn tab_and_the_horizontal_arrows_stay_in_an_open_menu() {
        let ctx = egui::Context::default();
        let keys = [
            (Modifiers::NONE, Key::Tab),
            (Modifiers::SHIFT, Key::Tab),
            (Modifiers::NONE, Key::ArrowLeft),
            (Modifiers::NONE, Key::ArrowRight),
        ];
        let (_, left) = frame(&ctx, Some(Opened::Pointer), &keys);
        assert!(left.is_empty());
        assert!(PopupMenu::is_open(&ctx, egui::Id::unique("menu")));
    }
}
