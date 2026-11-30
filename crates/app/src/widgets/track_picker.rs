//! A combined track picker: one select shows the audio and subtitle choices side by side, and
//! opens a panel where every language has an Audio and a Subtitles button of its own. The two
//! tracks are set independently and each button stays where it is while the other is changed,
//! so a language can be chosen for both without reopening the picker.

use std::borrow::Cow;

use egui::accesskit::Role;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Align2, CornerRadius, Id, Key, Modifiers, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{ICON_ARROW_DROP_DOWN, ICON_SEARCH, ICON_SUBTITLES, ICON_VOLUME_UP};

use crate::i18n::tr;
use crate::keys;
use crate::layout;
use crate::theme::{self, text};
use crate::widgets::button::{self, Focus, State};
use crate::widgets::popup::{self, Opened, PopupMenu};
use crate::widgets::round_button::{Colours, RoundButton};
use crate::widgets::{field, focus, label, sheet};

/// The opener's width on the desktop, and its height everywhere.
pub const WIDTH: f32 = 340.;
pub const HEIGHT: f32 = 40.;
/// The panel's width on the desktop, narrowed to the room beside an opener near the window's
/// edge. With touch it opens as a sheet.
pub const PANEL_WIDTH: f32 = 470.;
/// The least the desktop panel narrows to beside an opener near the window's edge, and the gap
/// egui leaves between them.
const PANEL_MIN_W: f32 = 300.;
const PANEL_GAP: f32 = 8.;

/// The room left and right of the opener's contents, and the caret's slot.
const INSET: f32 = 12.;
const CARET: f32 = 16.;
/// A row button's size on the desktop, the room between the two buttons, and the room at the
/// row's right end.
const BUTTON: f32 = 34.;
const BUTTON_GAP: f32 = 16.;
const BUTTON_INSET: f32 = 4.;
/// The room between a row's text and its buttons.
const TEXT_GAP: f32 = 10.;

/// The panel's rows scroll past this height on the desktop; a sheet scrolls its whole content.
const ROWS_MAX_H: f32 = 340.;
/// What a panel spends on anything but its rows: its padding, the Done button beneath them, and
/// its gap under the opener (with a little slack), so a panel that just fits isn't moved to the
/// fallback position.
const PANEL_FIXED_H: f32 = 2. * popup::PANEL_PAD + button::COZY_HEIGHT + theme::SPACE.lg;

/// Which track a row's button sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Track {
    Audio,
    Subtitles,
}

impl Track {
    fn icon(self) -> MaterialIcon {
        match self {
            Self::Audio => ICON_VOLUME_UP,
            Self::Subtitles => ICON_SUBTITLES,
        }
    }
}

/// One row of the popover: a language, or one of the fixed choices, with the state of each of
/// its buttons. `None` is a button that can't be used (Off has no audio).
pub struct Row<'a> {
    pub label: Cow<'a, str>,
    /// A muted line under the label, as the Jellyfin default row's server preferences.
    pub detail: Option<Cow<'a, str>>,
    /// A line above the row, setting a group apart.
    pub separated: bool,
    /// Each button: `None` disabled, `Some(true)` chosen, `Some(false)` usable and not chosen.
    pub audio: Option<bool>,
    pub subtitles: Option<bool>,
}

/// The picker's text.
pub struct Labels<'a> {
    /// What AccessKit calls the opener.
    pub name: &'a str,
    /// The opener's two current values.
    pub audio: &'a str,
    pub subtitles: &'a str,
    /// What a track says while it's left to Jellyfin, and its short form on a compact opener.
    /// The panel and the opener's tooltip keep the full wording.
    pub default: &'a str,
    pub default_short: &'a str,
    /// The panel's heading and the line saying what its buttons do.
    pub heading: &'a str,
    pub help: &'a str,
    pub search: &'a str,
    pub done: &'a str,
    pub audio_column: &'a str,
    pub subtitles_column: &'a str,
}

/// What the picker remembers between frames.
#[derive(Clone, Debug, Default)]
struct PickerState {
    search: String,
    /// The row and side the keyboard is on.
    highlight: Option<(usize, Track)>,
    /// The panel has been drawn since it opened, and starts with an empty field.
    shown: bool,
    /// The search field still has to take the keyboard. The pointer's opening frame can give the
    /// focus up again (egui surrenders a focused widget's focus on a click elsewhere), so it's
    /// asked for until the field has it at the start of a frame.
    want_focus: bool,
}

fn state_id(id: Id) -> Id {
    id.with("track_picker_state")
}

/// The two-column opener, and its panel while it's open. Clicking or Enter/Space on the opener
/// opens the panel; pressing a button returns which row and track it was for, and leaves the
/// panel open. `width` is the opener's width.
pub fn show(ui: &mut Ui, id: Id, width: f32, labels: &Labels<'_>, rows: &[Row<'_>]) -> Option<(usize, Track)> {
    let response = opener(ui, vec2(width, HEIGHT), labels, true);
    let by_pointer = response.is_pointer_button_down_on() || response.hovered();
    let open = PopupMenu::is_open(ui.ctx(), id);
    if response.clicked() && (by_pointer || !open) {
        let opened = if by_pointer {
            Opened::Pointer
        } else {
            keys::take_exact(ui.ctx(), Modifiers::NONE, Key::Enter);
            keys::take_exact(ui.ctx(), Modifiers::NONE, Key::Space);
            Opened::Keyboard
        };
        if !open {
            ui.ctx().data_mut(|data| data.remove_temp::<PickerState>(state_id(id)));
        }
        PopupMenu::toggle(ui.ctx(), id, opened);
    }
    if !PopupMenu::is_open(ui.ctx(), id) {
        let mut state = ui
            .ctx()
            .data(|data| data.get_temp::<PickerState>(state_id(id)).unwrap_or_default());
        if state.shown {
            // A click outside closes the popup without going through the panel: give up the
            // search field's focus too, or egui would keep the keyboard for a field that isn't
            // drawn any more.
            state.shown = false;
            ui.ctx().memory_mut(|memory| memory.surrender_focus(id.with("search")));
            ui.ctx().data_mut(|data| data.insert_temp(state_id(id), state));
        }
        return None;
    }

    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<PickerState>(state_id(id)).unwrap_or_default());
    let first = !state.shown;
    if first {
        state = PickerState {
            shown: true,
            want_focus: !layout::touch(ui.ctx()),
            ..PickerState::default()
        };
    }
    let mut pressed = None;
    let mut close = false;
    let ctx = ui.ctx().clone();
    let search_id = id.with("search");
    let was_focused = ctx.memory(|memory| memory.focused()) == Some(search_id);
    // Ask before the field is added, so its own frame gives it the focus (and AccessKit says so).
    if state.want_focus && !was_focused {
        ctx.memory_mut(|memory| memory.request_focus(search_id));
    }
    if was_focused {
        state.want_focus = false;
    }
    let field_focused = was_focused || state.want_focus;

    // The keyboard stays in the panel: the opener's buttons take no focus, so Tab must not move
    // it to a widget behind the panel. Tab toggles between the search field and the rows, so the
    // field can be reached again after the arrows have moved the highlight.
    let take = |modifiers, key| keys::take_exact(&ctx, modifiers, key);
    let tab = take(Modifiers::NONE, Key::Tab) | take(Modifiers::SHIFT, Key::Tab);
    if tab {
        ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
        if field_focused {
            ctx.memory_mut(|memory| memory.surrender_focus(search_id));
            let visible = matching(rows, &state.search);
            if state.highlight.is_none() {
                state.highlight = visible
                    .first()
                    .copied()
                    .and_then(|index| enabled_side(&rows[index], Track::Audio).map(|side| (index, side)));
            }
        } else {
            ctx.memory_mut(|memory| memory.request_focus(search_id));
        }
    }
    if take(Modifiers::NONE, Key::Escape) | take(Modifiers::ALT, Key::ArrowLeft) {
        close = true;
    }
    if state.search.trim().is_empty() && take(Modifiers::NONE, Key::Backspace) {
        close = true;
    }

    let visible = matching(rows, &state.search);
    let mut moved = false;
    let down = take(Modifiers::NONE, Key::ArrowDown);
    let up = take(Modifiers::NONE, Key::ArrowUp);
    if down | up {
        let side = state.highlight.map_or(Track::Audio, |(_, side)| side);
        let at = state
            .highlight
            .and_then(|(index, _)| visible.iter().position(|&row| row == index));
        state.highlight = popup::step(at, if down { 1 } else { -1 }, visible.len()).and_then(|at| {
            let index = visible[at];
            enabled_side(&rows[index], side).map(|side| (index, side))
        });
        moved = true;
        if field_focused {
            ctx.memory_mut(|memory| memory.surrender_focus(search_id));
        }
    }
    // The caret keys stay the focused field's; only on the rows do they switch tracks.
    let left = !field_focused && take(Modifiers::NONE, Key::ArrowLeft);
    let right = !field_focused && take(Modifiers::NONE, Key::ArrowRight);
    if left | right {
        let wanted = if left { Track::Audio } else { Track::Subtitles };
        let index = state
            .highlight
            .map(|(index, _)| index)
            .or_else(|| visible.first().copied());
        if let Some(index) = index
            && let Some(side) = enabled_side(&rows[index], wanted)
        {
            state.highlight = Some((index, side));
        }
        moved = true;
    }
    let activate = take(Modifiers::NONE, Key::Enter) | (!field_focused && take(Modifiers::NONE, Key::Space));

    let touch = layout::touch(&ctx);
    let search = &mut state.search;
    let highlight = &mut state.highlight;
    // Keep the desktop panel beside its opener instead of letting egui move it to the left when
    // the full list would run past the window. The side with more room wins; the header is
    // measured as it's drawn, so the rows take exactly what it leaves. The sheet has its own
    // pinned layout.
    let (align, room, panel_width) = if touch {
        (egui::RectAlign::BOTTOM_START, ROWS_MAX_H, PANEL_WIDTH)
    } else {
        let screen = ctx.content_rect();
        let below = screen.bottom() - response.rect.bottom();
        let above = response.rect.top() - screen.top();
        let room_right = screen.right() - response.rect.left() - PANEL_GAP;
        let room_left = response.rect.right() - screen.left() - PANEL_GAP;
        // A row's control sits at the column's right edge, so the panel narrows to the room
        // beside it rather than opening off the window; it goes to the other side only when that
        // is the wider one.
        let end = room_right < PANEL_MIN_W && room_left > room_right;
        let width = if end {
            PANEL_WIDTH.min(room_left.max(PANEL_MIN_W))
        } else {
            PANEL_WIDTH.min(room_right.max(PANEL_MIN_W))
        };
        let top = above > below;
        let align = match (top, end) {
            (true, false) => egui::RectAlign::TOP_START,
            (true, true) => egui::RectAlign::TOP_END,
            (false, false) => egui::RectAlign::BOTTOM_START,
            (false, true) => egui::RectAlign::BOTTOM_END,
        };
        (align, if top { above } else { below }, width)
    };
    if touch {
        // A sheet pins the heading, help, search field and column titles, and only the languages
        // scroll under them: the Done button sits in the pinned header too, where a finger can
        // always reach it.
        sheet::show_pinned(
            &ctx,
            id,
            None,
            popup::PANEL_PAD,
            popup::PANEL_PAD,
            |ui| panel_header(ui, id, labels, rows, search, true, &mut close),
            |ui, header| {
                panel_rows(
                    ui,
                    id,
                    rows,
                    highlight,
                    header,
                    moved,
                    activate,
                    &mut pressed,
                    false,
                    ROWS_MAX_H,
                );
            },
        );
    } else {
        popup::panel(id, &response, align, panel_width, popup::OnTouch::Sheet(None), |ui| {
            let before = ui.cursor().top();
            let header = panel_header(ui, id, labels, rows, search, false, &mut close);
            // The heading, the help line (which wraps) and the search field all grow with the
            // text size, so their height is measured rather than assumed.
            let rows_max = (room - (ui.cursor().top() - before) - PANEL_FIXED_H).clamp(120., ROWS_MAX_H);
            panel_rows(
                ui,
                id,
                rows,
                highlight,
                header,
                moved,
                activate,
                &mut pressed,
                true,
                rows_max,
            );
            ui.add_space(theme::SPACE.sm);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let brand = button::brand(ui, labels.done, 110., State::Ready, Focus::Skip);
                let done = layout::grow(ui, brand, Sense::click());
                if done.clicked() {
                    close = true;
                }
            });
        });
    }
    if close {
        PopupMenu::close(&ctx, id);
        response.request_focus();
    }
    ctx.data_mut(|data| data.insert_temp(state_id(id), state));
    pressed
}

/// The opener alone: one sunk control with the audio choice on its left and the subtitles on
/// its right, a hairline between them, and the caret at its far end. Narrower than [`WIDTH`] it
/// keeps a smaller footprint, and an unset track shows [`Labels::default_short`].
pub fn opener(ui: &mut Ui, size: Vec2, labels: &Labels<'_>, focusable: bool) -> Response {
    let sense = if focusable { Sense::click() } else { Sense::CLICK };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = layout::grow(ui, response, sense);
    let compact = size.x < WIDTH;
    let value = tr!(
        "settings-track-languages-opener-value",
        audio = labels.audio,
        subtitles = labels.subtitles
    );
    response.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.enabled = ui.is_enabled();
        info.label = Some(labels.name.to_owned());
        info.current_text_value = Some(value.clone());
        info
    });
    let tokens = theme::tokens_of(ui);
    let outline = if response.hovered() {
        tokens.ink_muted
    } else {
        tokens.surface_border
    };
    let radius = tokens.radius_control;
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        tokens.inset,
        Stroke::new(1., outline),
        StrokeKind::Inside,
    );
    // The focus by id, not `Response::has_focus`, which is false while the window lacks the OS's
    // focus (`docs/DESIGN.md`, *Behaviour*).
    if ui.memory(|memory| memory.focused()) == Some(response.id) {
        focus::ring(ui, rect, radius as f32, focus::Place::Outside);
    }

    let inset = if compact { 8. } else { INSET };
    let caret = if compact { 12. } else { CARET };
    let icon_size = text::font(ui, if compact { "base" } else { "lg" }).size;
    let caret_room = inset + caret;
    let half = (rect.width() - caret_room) / 2.;
    let left = Rect::from_min_size(rect.min, vec2(half, rect.height()));
    let right = Rect::from_min_size(pos2(rect.left() + half, rect.top()), vec2(half, rect.height()));
    let font = text::font(ui, if compact { "xs" } else { "sm" });
    let mut icon_font = text::icon(ui, ICON_ARROW_DROP_DOWN.font_family());
    if compact {
        icon_font.size = text::font(ui, "sm").size;
    }

    // The hairline between the two halves, with room at the top and bottom.
    ui.painter().vline(
        rect.left() + half,
        (rect.top() + 8.)..=(rect.bottom() - 8.),
        Stroke::new(1., tokens.surface_border),
    );

    let audio = opener_text(labels.audio, compact, labels.default, labels.default_short);
    let subtitles = opener_text(labels.subtitles, compact, labels.default, labels.default_short);
    paint_half(
        ui,
        left,
        ICON_VOLUME_UP,
        icon_size,
        audio,
        tokens.ink,
        font.clone(),
        inset,
        compact,
    );
    paint_half(
        ui,
        right,
        ICON_SUBTITLES,
        icon_size,
        subtitles,
        tokens.ink,
        font,
        inset,
        compact,
    );
    ui.painter().text(
        pos2(rect.right() - inset - caret / 2. + 2., rect.center().y),
        Align2::CENTER_CENTER,
        ICON_ARROW_DROP_DOWN.codepoint,
        icon_font,
        tokens.ink_muted,
    );
    response.on_hover_text(value)
}

/// A track's label on the opener: the short form while it's left to Jellyfin and the opener is
/// too narrow for the full wording.
fn opener_text<'a>(value: &'a str, compact: bool, default: &str, default_short: &'a str) -> &'a str {
    if compact && value == default {
        default_short
    } else {
        value
    }
}

#[expect(clippy::too_many_arguments, reason = "one half of the opener's few pieces")]
fn paint_half(
    ui: &Ui,
    rect: Rect,
    icon: MaterialIcon,
    icon_size: f32,
    value: &str,
    color: egui::Color32,
    font: egui::FontId,
    inset: f32,
    compact: bool,
) {
    let tokens = theme::tokens_of(ui);
    let x = rect.left() + inset;
    crate::widgets::round_button::glyph(
        ui,
        pos2(x + icon_size / 2., rect.center().y),
        icon,
        icon_size,
        tokens.ink_muted,
    );
    let gap = if compact { 4. } else { 6. };
    let text_left = x + icon_size + gap;
    let available = (rect.right() - inset - text_left).max(0.);
    let mut job = LayoutJob::single_section(
        value.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width(available);
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(text_left, rect.center().y - galley.size().y / 2.), galley, color);
}

/// What the pinned part of the panel leaves the rows: the filter after this frame's typing, and
/// whether the field changed, so the rows can follow their first match.
struct PanelHeader {
    changed: bool,
    visible: Vec<usize>,
    /// The line saying nothing matches, made while the field's text is at hand.
    no_matches: Option<String>,
}

/// The panel's heading, help line, search field and column titles, all pinned above the rows on
/// a touch sheet. On a sheet `done` puts the Done button in the heading's row, at the right; on
/// the desktop the caller draws it under the list.
fn panel_header(
    ui: &mut Ui,
    id: Id,
    labels: &Labels<'_>,
    rows: &[Row<'_>],
    search: &mut String,
    done: bool,
    close: &mut bool,
) -> PanelHeader {
    let ctx = ui.ctx().clone();
    let tokens = theme::tokens_of(ui);
    let heading_text = labels.heading;
    let heading_font = text::font(ui, "lg");
    let heading = || {
        RichText::new(heading_text)
            .font(heading_font.clone())
            .color(tokens.ink)
            .strong()
    };
    if done {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let brand = button::brand(ui, labels.done, 110., State::Ready, Focus::Skip);
                let response = layout::grow(ui, brand, Sense::click());
                if response.clicked() {
                    *close = true;
                }
                ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(heading()).truncate().selectable(false));
                });
            });
        });
    } else {
        ui.label(heading());
    }
    ui.add_space(theme::SPACE.xxs);
    ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
        ui.label(label::muted(ui, labels.help));
    });
    ui.add_space(theme::SPACE.sm);

    let search_id = id.with("search");
    let edit = field::with_leading(ui, search_id, search, labels.search);
    let response = ui.add(edit);
    // A finger's target, while the field keeps its drawn size. A tap in the grown margin focuses
    // it too, so the soft keyboard comes up from anywhere a finger aims.
    let response = layout::grow(ui, response, Sense::click());
    if response.clicked() && ui.memory(|memory| memory.focused()) != Some(search_id) {
        response.request_focus();
    }
    field::shown(&response, crate::keyboard::Kind::Search);
    field::leading(ui, &response, ICON_SEARCH);
    ui.add_space(theme::SPACE.sm);
    let changed = response.changed();

    // The field may have changed this frame: filter what's drawn with what it holds now.
    let visible = matching(rows, search);
    let header = ui
        .allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover())
        .0;
    let touch = layout::touch(&ctx);
    let button = if touch { layout::TARGET } else { BUTTON };
    let (audio_x, subtitles_x) = button_centers(header.right(), button);
    let font = text::font(ui, "xs");
    for (track, x, title) in [
        (Track::Audio, audio_x, labels.audio_column),
        (Track::Subtitles, subtitles_x, labels.subtitles_column),
    ] {
        // Painted, so it lines up with its buttons; given a node of its own for AccessKit.
        let rect = Rect::from_center_size(pos2(x, header.center().y), vec2(button, header.height()));
        let column = ui.interact(rect, id.with(("column", track)), Sense::hover());
        column.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), title));
        ui.painter().text(
            pos2(x, header.center().y),
            Align2::CENTER_CENTER,
            title,
            font.clone(),
            tokens.ink_muted,
        );
    }

    PanelHeader {
        changed,
        no_matches: visible
            .is_empty()
            .then(|| tr!("menu-no-matches", search = search.trim())),
        visible,
    }
}

/// The rows under the header. `scrolling` wraps them in the desktop's own scroll area; a touch
/// sheet already scrolls this content under its pinned header.
#[expect(clippy::too_many_arguments, reason = "the rows need the panel's state")]
fn panel_rows(
    ui: &mut Ui,
    id: Id,
    rows: &[Row<'_>],
    highlight: &mut Option<(usize, Track)>,
    header: PanelHeader,
    moved: bool,
    activate: bool,
    pressed: &mut Option<(usize, Track)>,
    scrolling: bool,
    rows_max: f32,
) {
    let PanelHeader {
        changed,
        visible,
        no_matches,
    } = header;
    if changed {
        // A different filter: the highlight goes to its first match, or nowhere. A hidden row
        // must not stay armed for Enter.
        let side = highlight.map_or(Track::Audio, |(_, side)| side);
        *highlight = visible
            .first()
            .copied()
            .and_then(|index| enabled_side(&rows[index], side).map(|side| (index, side)));
    }
    let reveal = moved || changed;
    let mut paint = |ui: &mut Ui| {
        if let Some(message) = &no_matches {
            ui.add_space(theme::SPACE.xs);
            ui.label(label::muted(ui, message));
        }
        let mut painted = false;
        for &index in &visible {
            let row = &rows[index];
            if row.separated && painted {
                popup::separator(ui);
            }
            painted = true;
            row_button(ui, id, index, row, highlight, reveal, pressed);
        }
    };
    if scrolling {
        egui::ScrollArea::vertical()
            .id_salt(id.with("rows"))
            .max_height(rows_max)
            .show(ui, &mut paint);
    } else {
        paint(ui);
    }
    // Only a row that's still shown, and whose button can be used, is what Enter presses.
    if activate
        && let Some((index, track)) = *highlight
        && visible.contains(&index)
        && button_state(&rows[index], track).is_some()
    {
        *pressed = Some((index, track));
    }
}

fn matching(rows: &[Row<'_>], filter: &str) -> Vec<usize> {
    let filter = filter.trim().to_lowercase();
    (0..rows.len())
        .filter(|&index| filter.is_empty() || rows[index].label.to_lowercase().contains(&filter))
        .collect()
}

fn button_state(row: &Row<'_>, track: Track) -> Option<bool> {
    match track {
        Track::Audio => row.audio,
        Track::Subtitles => row.subtitles,
    }
}

/// The side the keyboard can use on `row`: the wanted one, or the other if only it is enabled
/// (Off has no audio track). `None` when the row has neither.
fn enabled_side(row: &Row<'_>, wanted: Track) -> Option<Track> {
    if button_state(row, wanted).is_some() {
        return Some(wanted);
    }
    let other = match wanted {
        Track::Audio => Track::Subtitles,
        Track::Subtitles => Track::Audio,
    };
    button_state(row, other).is_some().then_some(other)
}

fn button_centers(right: f32, button: f32) -> (f32, f32) {
    let subtitles = right - BUTTON_INSET - button / 2.;
    let audio = subtitles - button - BUTTON_GAP;
    (audio, subtitles)
}

fn row_button(
    ui: &mut Ui,
    id: Id,
    index: usize,
    row: &Row<'_>,
    highlight: &mut Option<(usize, Track)>,
    reveal: bool,
    pressed: &mut Option<(usize, Track)>,
) {
    let tokens = theme::tokens_of(ui);
    let touch = layout::touch(ui.ctx());
    let base = if touch { 56. } else { popup::row_height(ui).max(40.) };
    let has_detail = row.detail.is_some();
    let detail_h = if has_detail { text::font(ui, "xs").size + 2. } else { 0. };
    let height = base + detail_h;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if reveal && highlight.is_some_and(|(at, _)| at == index) {
        ui.scroll_to_rect(rect, None);
    }
    let detail = row.detail.as_deref();
    // The detail alone wouldn't say what it is about: two rows can share a detail, and a screen
    // reader should hear the row's own name too.
    let name = match detail {
        Some(detail) => format!("{}, {detail}", row.label),
        None => row.label.to_string(),
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name.as_str()));

    let chosen = usize::from(row.audio == Some(true)) + usize::from(row.subtitles == Some(true));
    if chosen > 0 {
        let fill = tokens.brand.gamma_multiply(if chosen == 2 { 0.22 } else { 0.12 });
        ui.painter()
            .rect_filled(rect, CornerRadius::same(tokens.radius_control), fill);
    }

    let button = if touch { layout::TARGET } else { BUTTON };
    let (audio_x, subtitles_x) = button_centers(rect.right(), button);
    let right = audio_x - button / 2. - TEXT_GAP;
    let left = rect.left() + if touch { 12. } else { 8. };
    let label_font = text::font(ui, if touch { "base" } else { "sm" });
    let detail_font = text::font(ui, "xs");
    let center_y = rect.center().y;
    let (label_y, detail_y) = if detail.is_some() {
        (center_y - detail_h / 2., center_y + detail_h / 2.)
    } else {
        (center_y, center_y)
    };
    let mut job = LayoutJob::single_section(
        row.label.to_string(),
        TextFormat {
            font_id: label_font,
            color: tokens.ink,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width((right - left).max(0.));
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(left, label_y - galley.size().y / 2.), galley, tokens.ink);
    if let Some(detail) = &row.detail {
        let mut job = LayoutJob::single_section(
            detail.to_string(),
            TextFormat {
                font_id: detail_font,
                color: tokens.ink_muted,
                ..Default::default()
            },
        );
        job.wrap = TextWrapping::truncate_at_width((right - left).max(0.));
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(pos2(left, detail_y - galley.size().y / 2.), galley, tokens.ink_muted);
    }

    let colours = Colours {
        circle: tokens.brand.gamma_multiply(0.16),
        ink: tokens.ink.gamma_multiply(0.48),
        ink_hover: tokens.ink.gamma_multiply(0.62),
        on: tokens.brand,
    };
    for (track, center) in [
        (Track::Audio, pos2(audio_x, center_y)),
        (Track::Subtitles, pos2(subtitles_x, center_y)),
    ] {
        let selected = button_state(row, track) == Some(true);
        let enabled = button_state(row, track).is_some();
        let name = match track {
            Track::Audio => tr!("settings-track-languages-use-audio", language = row.label.as_ref()),
            Track::Subtitles => tr!("settings-track-languages-use-subtitles", language = row.label.as_ref()),
        };
        let response = RoundButton::icon(track.icon(), &name)
            .size(button, if touch { 24. } else { 20. })
            .on(selected)
            .enabled(enabled)
            .ringed(*highlight == Some((index, track)))
            .colours(colours)
            .focus(Focus::Skip)
            .show_at(ui, center, id.with(("button", index, track)));
        if response.clicked() {
            *pressed = Some((index, track));
            *highlight = Some((index, track));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Row, Track, enabled_side, opener_text};

    #[test]
    fn a_compact_opener_shortens_an_unset_track() {
        assert_eq!(
            opener_text("Jellyfin default", true, "Jellyfin default", "Jellyfin"),
            "Jellyfin"
        );
        // The full wording stays on a desktop-width opener and in the panel.
        assert_eq!(
            opener_text("Jellyfin default", false, "Jellyfin default", "Jellyfin"),
            "Jellyfin default"
        );
        // A language is never shortened.
        assert_eq!(opener_text("French", true, "Jellyfin default", "Jellyfin"), "French");
    }

    #[test]
    fn a_disabled_side_falls_to_the_enabled_one() {
        let off = Row {
            label: "Off".into(),
            detail: None,
            separated: false,
            audio: None,
            subtitles: Some(false),
        };
        assert_eq!(enabled_side(&off, Track::Audio), Some(Track::Subtitles));
        assert_eq!(enabled_side(&off, Track::Subtitles), Some(Track::Subtitles));
        let language = Row {
            audio: Some(false),
            ..off
        };
        assert_eq!(enabled_side(&language, Track::Subtitles), Some(Track::Subtitles));
        assert_eq!(enabled_side(&language, Track::Audio), Some(Track::Audio));
    }
}
