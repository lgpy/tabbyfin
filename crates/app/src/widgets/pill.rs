//! A fully round pill, sunk like an inset: a tag on the item page ([`tag`] and [`icon_tag`], small
//! and static), a value in the library's filters ([`filter`], regular and clickable), and
//! Spotlight's control pills ([`control`]: 36 tall, the library's sorts and filters, a search's
//! kinds and recent terms).

use egui::accesskit::Role;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{ICON_CHECK, ICON_EXPAND_MORE, ICON_REMOVE};

use crate::i18n::tr;
use crate::theme::{self, text};
use crate::widgets::focus::{self, Place};
use crate::widgets::round_button;

/// A tag's room either side of its text, and above and below it, 1 point of each its outline.
const TAG_PAD_X: f32 = 11.;
const TAG_PAD_Y: f32 = 4.;
/// Between a tag's icon and its text.
const TAG_ICON_GAP: f32 = 4.;
/// A filter's room left and right of its contents, and between its icon and text.
const FILTER_INSET: f32 = 12.;
const ICON_GAP: f32 = 4.;
/// A filter's room above and below its text at the larger text sizes, and its least height.
const FILTER_PAD_Y: f32 = 7.;
const FILTER_MIN_H: f32 = 28.;

/// Where a value stands in a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Off,
    Included,
    Excluded,
}

/// The shape both sizes share.
fn shape(ui: &Ui, rect: Rect, fill: Color32, stroke: Stroke) {
    let radius = CornerRadius::same((rect.height() / 2.).round() as u8);
    ui.painter().rect(rect, radius, fill, stroke, StrokeKind::Inside);
}

/// How wide [`tag`] draws `name`, so a wrapping row can start a new line before a pill that
/// wouldn't fit. The gallery draws tags; no page carries them since the item page's line went.
#[cfg(test)]
pub fn tag_width(ui: &Ui, name: &str) -> f32 {
    text_width(ui, name) + 2. * TAG_PAD_X
}

/// How tall [`tag`] draws, so a wrapping row of tags can be made just that tall.
pub fn tag_height(ui: &Ui) -> f32 {
    let font = text::font(ui, "xs");
    ui.fonts_mut(|fonts| fonts.row_height(&font)) + 2. * TAG_PAD_Y
}

/// How wide `name` lays out in a tag's `xs`.
fn text_width(ui: &Ui, name: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(name.to_owned(), text::font(ui, "xs"), Color32::WHITE)
        .size()
        .x
}

/// A tag: `inset`, a 1 pt `surface_border` outline, its text `xs` in `ink_muted`.
#[cfg(test)]
pub fn tag(ui: &mut Ui, name: &str) -> Response {
    let tokens = theme::tokens_of(ui);
    let font = text::font(ui, "xs");
    let (rect, response) = ui.allocate_exact_size(vec2(tag_width(ui, name), tag_height(ui)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    shape(ui, rect, tokens.inset, Stroke::new(1., tokens.surface_border));
    let at = pos2(rect.left() + TAG_PAD_X, rect.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, name, font, tokens.ink_muted);
    response
}

/// [`tag`] with an icon before its name, for a tag that says what kind of thing it names (where
/// a Settings section's settings are kept).
pub fn icon_tag(ui: &mut Ui, icon: MaterialIcon, name: &str) -> Response {
    let tokens = theme::tokens_of(ui);
    let font = text::font(ui, "xs");
    let icon_size = font.size + 2.;
    let width = text_width(ui, name) + icon_size + TAG_ICON_GAP + 2. * TAG_PAD_X;
    let (rect, response) = ui.allocate_exact_size(vec2(width, tag_height(ui)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, name));
    shape(ui, rect, tokens.inset, Stroke::new(1., tokens.surface_border));
    let left = rect.left() + TAG_PAD_X;
    round_button::glyph(
        ui,
        pos2(left + icon_size / 2., rect.center().y),
        icon,
        icon_size,
        tokens.ink_muted,
    );
    let at = pos2(left + icon_size + TAG_ICON_GAP, rect.center().y);
    ui.painter().text(at, Align2::LEFT_CENTER, name, font, tokens.ink_muted);
    response
}

/// A value to filter by: sunk in `inset` with the field's outline while off, filled `brand` with
/// a tick while included, and outlined in `danger` with a minus while excluded. `highlighted`
/// rings it for the keyboard. A name too long for `ui` ends in an ellipsis.
pub fn filter(ui: &mut Ui, label: &str, mark: Mark, highlighted: bool) -> Response {
    let tokens = theme::tokens_of(ui);
    let font = text::font(ui, "sm");
    let icon = match mark {
        Mark::Off => None,
        Mark::Included => Some(ICON_CHECK),
        Mark::Excluded => Some(ICON_REMOVE),
    };
    let icon_font = text::icon(ui, ICON_CHECK.font_family());
    let icon_w = icon.map_or(0., |_| icon_font.size + ICON_GAP);
    let painter = ui.painter().clone();
    let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), tokens.ink);
    let height = (font.size + 2. * FILTER_PAD_Y).max(FILTER_MIN_H);
    let max_w = ui.available_width().max(height);
    let width = (galley.size().x + icon_w + 2. * FILTER_INSET).min(max_w);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::CLICK);
    let response = crate::layout::grow(ui, response, Sense::CLICK);
    response.widget_info(|| {
        let name = match mark {
            Mark::Off => label.to_owned(),
            Mark::Included => tr!("widget-included", label = label),
            Mark::Excluded => tr!("widget-excluded", label = label),
        };
        WidgetInfo::labeled(Role::Button, true, name)
    });

    // Under the pointer, the inset ones take `inset_hover` and the included one `brand_hover`.
    let hovered = response.hovered();
    let inset = if hovered { tokens.inset_hover } else { tokens.inset };
    let (fill, stroke, color) = match mark {
        Mark::Off => (inset, Stroke::new(1., tokens.surface_border), tokens.ink),
        Mark::Included => (
            if hovered { tokens.brand_hover } else { tokens.brand },
            Stroke::NONE,
            tokens.brand_foreground,
        ),
        Mark::Excluded => (inset, Stroke::new(1., tokens.danger), tokens.danger),
    };
    shape(ui, rect, fill, stroke);
    if highlighted {
        focus::ring(ui, rect, height / 2., Place::Outside);
    }

    let mut x = rect.left() + FILTER_INSET;
    if let Some(icon) = icon {
        painter.text(
            pos2(x + icon_font.size / 2., rect.center().y),
            Align2::CENTER_CENTER,
            icon.codepoint,
            icon_font.clone(),
            color,
        );
        x += icon_w;
    }
    let mut job = LayoutJob::single_section(
        label.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width((rect.right() - FILTER_INSET - x).max(0.));
    let galley = painter.layout_job(job);
    painter.galley(pos2(x, rect.center().y - galley.size().y / 2.), galley, color);
    response
}

/// A control pill's height and radius, and the room either side of its label: 16, or 16 and 36 where
/// a caret follows it.
pub const CONTROL_H: f32 = 36.;
pub const CONTROL_PAD: f32 = 16.;
const CONTROL_CARET_ROOM: f32 = 36.;

/// How wide [`control`] draws `label`.
pub fn control_width(ui: &Ui, label: &str, caret: bool) -> f32 {
    let font = text::font(ui, "sm");
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::WHITE)
        .size()
        .x;
    text + CONTROL_PAD + if caret { CONTROL_CARET_ROOM } else { CONTROL_PAD }
}

/// A control pill of Spotlight's pages: `inset` with a `surface_border` outline, or `brand` while
/// it's `on` (a filter is applied, the kind is chosen), `sm` text and, where it opens a menu, a
/// caret. `ringed` is the page's cursor on it. A click is the caller's.
pub fn control(ui: &mut Ui, label: &str, on: bool, caret: bool, ringed: bool) -> Response {
    control_as(ui, label, label, None, on, caret, ringed)
}

/// [`control`] named `name` to AccessKit; with a `value` it's a combo box showing it (the menu a
/// select opens), otherwise a button.
pub fn control_as(
    ui: &mut Ui,
    label: &str,
    name: &str,
    value: Option<&str>,
    on: bool,
    caret: bool,
    ringed: bool,
) -> Response {
    control_with(ui, label, name, value, on, caret, ringed, Options::default())
}

/// How a control pill differs from the library's: whether egui's focus can rest on it (Tab, and
/// Enter or Space press it), for a page without a cursor of its own (Settings), the narrowest it
/// draws (room kept for its other choices, so the pills after it don't move as it changes), the
/// widest it grows, its label ending in an ellipsis past that, and whether it's disabled (muted,
/// and taking no clicks: a search kind with nothing in it).
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub focusable: bool,
    pub min_width: Option<f32>,
    pub max_width: Option<f32>,
    pub disabled: bool,
}

/// [`control_as`] with [`Options`].
#[allow(clippy::too_many_arguments)]
pub fn control_with(
    ui: &mut Ui,
    label: &str,
    name: &str,
    value: Option<&str>,
    on: bool,
    caret: bool,
    ringed: bool,
    options: Options,
) -> Response {
    let tokens = theme::tokens_of(ui);
    let font = text::font(ui, "sm");
    let width = control_width(ui, label, caret)
        .max(options.min_width.unwrap_or(0.))
        .min(options.max_width.unwrap_or(f32::INFINITY));
    let sense = if options.disabled {
        Sense::hover()
    } else if options.focusable {
        Sense::click()
    } else {
        Sense::CLICK
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL_H), sense);
    let response = match options.disabled {
        true => response,
        false => crate::layout::grow(ui, response, sense),
    };
    response.widget_info(|| match value {
        Some(value) => {
            let mut info = WidgetInfo::new(Role::ComboBox);
            info.enabled = !options.disabled && ui.is_enabled();
            info.label = Some(name.to_owned());
            info.current_text_value = Some(value.to_owned());
            // A filter that's applied says so, as the `brand` fill does.
            info.selected = on.then_some(true);
            info
        }
        None if on => WidgetInfo::selected(Role::Button, true, true, name),
        None => {
            let mut info = WidgetInfo::labeled(Role::Button, !options.disabled, name);
            info.enabled = !options.disabled && ui.is_enabled();
            info
        }
    });
    let hovered = response.hovered() && !options.disabled;
    let (fill, stroke, color) = if on {
        (
            if hovered { tokens.brand_hover } else { tokens.brand },
            Stroke::NONE,
            tokens.brand_foreground,
        )
    } else if options.disabled {
        (
            tokens.inset,
            Stroke::new(1., tokens.surface_border),
            tokens.ink_muted.gamma_multiply(0.6),
        )
    } else {
        (
            if hovered { tokens.inset_hover } else { tokens.inset },
            Stroke::new(1., tokens.surface_border),
            tokens.ink,
        )
    };
    shape(ui, rect, fill, stroke);
    if ringed || ui.memory(|memory| memory.has_focus(response.id)) {
        focus::ring(ui, rect, CONTROL_H / 2., Place::Outside);
    }
    let room = rect.width() - CONTROL_PAD - if caret { CONTROL_CARET_ROOM } else { CONTROL_PAD };
    let mut job = LayoutJob::single_section(
        label.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping::truncate_at_width(room.max(0.));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left() + CONTROL_PAD, rect.center().y - galley.size().y / 2.),
        galley,
        color,
    );
    if caret {
        round_button::glyph(
            ui,
            pos2(rect.right() - 20., rect.center().y),
            ICON_EXPAND_MORE,
            18.,
            color,
        );
    }
    if options.disabled {
        response
    } else {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}
