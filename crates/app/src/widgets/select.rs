//! A select: a box sunk into the page like a cozy text field, with the chosen value's name and
//! a caret, which opens a
//! [`PopupMenu`] of the choices with the chosen one checked. Every select in the app is one (the
//! library's toolbar, the Settings pickers, the item page's and the player's version pickers),
//! so they look alike and their lists walk with the keyboard like any menu.
//!
//! The box is painted rather than an egui widget so the page decides whether it takes egui's
//! focus: pages with a cursor of their own (the library, the item page, the player) read their
//! keys themselves, while Settings moves between its controls with Tab. It tells AccessKit it's
//! a combo box, with the chosen name as its value.

use egui::accesskit::Role;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, CornerRadius, Id, Key, Modifiers, Response, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};
use egui_material_icons::icons::ICON_ARROW_DROP_DOWN;

use crate::keys;
use crate::theme::{self, text};
use crate::widgets::popup::{Entry, Opened, PopupMenu};
use crate::widgets::{focus, pill};

/// The caret's size, and the room left and right of the name and caret.
const CARET: f32 = 16.;
pub const INSET: f32 = 12.;

/// A select under `id` over `labels` with `selected` chosen, `width` points wide and as tall as
/// the theme's inputs. A click opens its menu; when `focusable`, egui's focus can rest on it and
/// Enter or Space opens the menu from the keyboard. Returns the box's response and the choice
/// picked in the menu.
pub fn select(
    ui: &mut Ui,
    id: Id,
    width: f32,
    name: &str,
    labels: &[&str],
    selected: usize,
    focusable: bool,
) -> (Response, Option<usize>) {
    let current = labels.get(selected).copied().unwrap_or_default();
    let entries: Vec<Entry> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| Entry::new(*label).checked(index == selected).check_at_end())
        .collect();
    menu(ui, id, width, name, current, &entries, focusable)
}

/// A select for callers that supply their own menu entries, such as grouped or checked choices.
pub fn menu(
    ui: &mut Ui,
    id: Id,
    width: f32,
    name: &str,
    current: &str,
    entries: &[Entry<'_>],
    focusable: bool,
) -> (Response, Option<usize>) {
    menu_with(ui, id, width, name, current, entries, focusable, false)
}

/// [`menu`] for check boxes: it stays open as each is toggled, so a list of languages can be
/// set in one go.
pub fn toggling(
    ui: &mut Ui,
    id: Id,
    width: f32,
    name: &str,
    current: &str,
    entries: &[Entry<'_>],
    focusable: bool,
) -> (Response, Option<usize>) {
    menu_with(ui, id, width, name, current, entries, focusable, true)
}

#[expect(clippy::too_many_arguments, reason = "the two public shapes differ in one flag")]
fn menu_with(
    ui: &mut Ui,
    id: Id,
    width: f32,
    name: &str,
    current: &str,
    entries: &[Entry<'_>],
    focusable: bool,
    stay_open_on_toggle: bool,
) -> (Response, Option<usize>) {
    let size = vec2(width, ui.spacing().interact_size.y);
    let response = button(ui, size, current, name, focusable);
    show_menu(ui, id, name, response, entries, width, INSET, stay_open_on_toggle)
}

/// `response`'s menu over `entries`, opened by a click, with the checked row chosen: the line
/// picked. `width` is the menu's, at least 160 points. It opens over the box, its labels
/// `text_inset` in from the box's left as the value is, in the dark theme where the box is.
#[expect(clippy::too_many_arguments, reason = "the box's shapes differ in their inset")]
fn show_menu(
    ui: &mut Ui,
    id: Id,
    name: &str,
    response: Response,
    entries: &[Entry<'_>],
    width: f32,
    text_inset: f32,
    stay_open_on_toggle: bool,
) -> (Response, Option<usize>) {
    let by_pointer = response.is_pointer_button_down_on() || response.hovered();
    // The box keeps egui's focus while its menu is open, so Enter or Space there would also
    // click it: those are the menu's, to pick a row, not the box's, to close it.
    let open = PopupMenu::is_open(ui.ctx(), id);
    if response.clicked() && (by_pointer || !open) {
        // A click from the pointer leaves the highlight to it; Enter or Space on a focused box
        // starts it on the first row, as a menu opened from the keyboard does. That key is
        // taken here, or the menu, drawn below in the same frame, would pick its first row with
        // it.
        let opened = if by_pointer {
            Opened::Pointer
        } else {
            keys::take_exact(ui.ctx(), Modifiers::NONE, Key::Enter);
            keys::take_exact(ui.ctx(), Modifiers::NONE, Key::Space);
            Opened::Keyboard
        };
        PopupMenu::toggle(ui.ctx(), id, opened);
    }
    let menu = PopupMenu::new(id)
        .title(name)
        .width(width.max(160.))
        .over_anchor(text_inset)
        .dark(ui.visuals().dark_mode);
    let menu = if stay_open_on_toggle {
        menu.stay_open_on_toggle()
    } else {
        menu
    };
    let chosen = menu.show(&response, entries).chosen;
    (response, chosen)
}

/// A select as a Spotlight control pill ([`pill::control_with`]): `value` is what it says (the
/// chosen name, or what the filter is called while nothing is chosen), `on` makes it `brand` while
/// a filter is applied, and `ringed` is the page's cursor on it. By default it takes no focus: the
/// pages with pills have a cursor, and Enter there steps it instead; Settings' pickers take egui's
/// focus and stay within a width through `options`.
#[allow(clippy::too_many_arguments)]
pub fn pill_with(
    ui: &mut Ui,
    id: Id,
    name: &str,
    value: &str,
    labels: &[&str],
    selected: usize,
    on: bool,
    ringed: bool,
    options: pill::Options,
) -> (Response, Option<usize>) {
    let response = pill::control_with(ui, value, name, Some(value), on, true, ringed, options);
    pill_menu(ui, id, name, labels, selected, response)
}

/// [`pill_with`] whose face says `label` while AccessKit calls the control `name` and reads its
/// value as `value` (a phone's sort pill says `Sort: Name` but is named `Sort` with the value `Name`).
#[allow(clippy::too_many_arguments)]
pub fn pill_with_label(
    ui: &mut Ui,
    id: Id,
    label: &str,
    name: &str,
    value: &str,
    labels: &[&str],
    selected: usize,
    on: bool,
    ringed: bool,
    options: pill::Options,
) -> (Response, Option<usize>) {
    let response = pill::control_with(ui, label, name, Some(value), on, true, ringed, options);
    pill_menu(ui, id, name, labels, selected, response)
}

/// `response`'s menu of `labels`, opened by a click, with `selected` checked: the line picked.
fn pill_menu(
    ui: &mut Ui,
    id: Id,
    name: &str,
    labels: &[&str],
    selected: usize,
    response: Response,
) -> (Response, Option<usize>) {
    let width = response.rect.width();
    let entries: Vec<Entry> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| Entry::new(*label).checked(index == selected).check_at_end())
        .collect();
    show_menu(ui, id, name, response, &entries, width, pill::CONTROL_PAD, false)
}

/// The select's box alone, `size` big, showing `value`; `name` is what AccessKit calls it. For
/// a page that opens and draws its own menu from it.
pub fn button(ui: &mut Ui, size: Vec2, value: &str, name: &str, focusable: bool) -> Response {
    boxed(ui, size, value, name, focusable, false)
}

/// [`button`] frosted, as the hero's actions are: the item page's version picker, in the row
/// under its hero.
pub fn frosted(ui: &mut Ui, size: Vec2, value: &str, name: &str, focusable: bool) -> Response {
    boxed(ui, size, value, name, focusable, true)
}

fn boxed(ui: &mut Ui, size: Vec2, value: &str, name: &str, focusable: bool, over_picture: bool) -> Response {
    let sense = if focusable { Sense::click() } else { Sense::CLICK };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = crate::layout::grow(ui, response, sense);
    response.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.enabled = ui.is_enabled();
        info.label = Some(name.to_owned());
        info.current_text_value = Some(value.to_owned());
        info
    });
    // Sunk like a text field: `inset` with the field's outline, which darkens under the pointer
    // as a field's does. Frosted instead where the caller's row is a hero's.
    let tokens = theme::tokens_of(ui);
    let (fill, outline) = match (over_picture, response.hovered()) {
        (false, false) => (tokens.inset, tokens.surface_border),
        (false, true) => (tokens.inset, tokens.ink_muted),
        (true, false) => (crate::widgets::button::frost(tokens), tokens.surface_border),
        (true, true) => (tokens.surface, tokens.ink_muted),
    };
    let radius = tokens.radius_control;
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        fill,
        Stroke::new(1., outline),
        StrokeKind::Inside,
    );
    if response.has_focus() {
        focus::ring(ui, rect, radius as f32, focus::Place::Outside);
    }

    // Painted rather than a `Label`, which would be a second AccessKit node with the value. A
    // value too long for the box ends in an ellipsis.
    let mut job = LayoutJob::single_section(
        value.to_owned(),
        TextFormat {
            font_id: text::font(ui, "sm"),
            color: tokens.ink,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width((rect.width() - 2. * INSET - CARET).max(0.));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left() + INSET, rect.center().y - galley.size().y / 2.),
        galley,
        tokens.ink,
    );
    ui.painter().text(
        pos2(rect.right() - INSET - CARET / 2. + 4., rect.center().y),
        Align2::CENTER_CENTER,
        ICON_ARROW_DROP_DOWN.codepoint,
        text::icon(ui, ICON_ARROW_DROP_DOWN.font_family()),
        tokens.ink_muted,
    );
    response
}
