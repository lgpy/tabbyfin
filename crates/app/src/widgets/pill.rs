//! A fully round pill, sunk like an inset: a tag on the item page ([`tag`] and [`icon_tag`],
//! small and static), a value in the library's filters ([`filter`], regular and clickable), and
//! Spotlight's control pills ([`control`]: 36 tall, the library's sorts and filters, a search's
//! kinds and recent terms).
//!
//! Deviation from the egui version: Rune has no pre-layout text measure available to a view
//! (the measure APIs are runtime-internal), so widths are estimated from the character count
//! ([`text_width`]). Pills clamp to their `min_width`/`max_width` options, so steady widths
//! hold approximately; a label too long for its pill truncates.

use rune::{El, el, row, text};

use crate::i18n::tr;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::focus;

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
/// The average character's width as a fraction of the font size, for [`text_width`].
const CHAR_W: f32 = 0.51;
/// A text line's height as a fraction of its font size, for [`tag_height`].
const LINE_H: f32 = 1.4;

/// Material Symbols glyphs: check, remove, expand-more (filled set).
const GLYPH_CHECK: &str = "\u{e668}";
const GLYPH_REMOVE: &str = "\u{e15b}";
const GLYPH_EXPAND_MORE: &str = "\u{e5cf}";

/// Where a value stands in a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Off,
    Included,
    Excluded,
}

/// How wide `label` lays out at `size` points, estimated by character count (see the module
/// doc for why this is an estimate, not a measure).
pub fn text_width(label: &str, size: f32) -> f32 {
    label.chars().count() as f32 * size * CHAR_W
}

/// How wide [`tag`] draws `name`, so a wrapping row can start a new line before a pill that
/// wouldn't fit.
#[allow(dead_code)]
pub fn tag_width(name: &str, scale: f32) -> f32 {
    text_width(name, text_style::XS * scale) + 2. * TAG_PAD_X
}

/// How tall [`tag`] draws.
pub fn tag_height(scale: f32) -> f32 {
    text_style::XS * scale * LINE_H + 2. * TAG_PAD_Y
}

/// A tag: `inset`, a 1 pt `surface_border` outline, its text `xs` in `ink_muted`.
#[allow(dead_code)]
pub fn tag(name: &str, tokens: &Tokens, scale: f32) -> El {
    el().key("pill-tag")
        .h(tag_height(scale))
        .radius(tag_height(scale) / 2.)
        .fill(tokens.inset)
        .border(1.0, tokens.surface_border)
        .px(TAG_PAD_X)
        .center()
        .child(
            text(name.to_owned())
                .font(text_style::style("xs", scale))
                .color(tokens.ink_muted),
        )
}

/// [`tag`] with an icon before its name, for a tag that says what kind of thing it names.
pub fn icon_tag(glyph: &str, name: &str, tokens: &Tokens, scale: f32) -> El {
    let icon_size = text_style::XS * scale + 2.;
    el().key("pill-icon-tag")
        .h(tag_height(scale))
        .radius(tag_height(scale) / 2.)
        .fill(tokens.inset)
        .border(1.0, tokens.surface_border)
        .px(TAG_PAD_X)
        .center()
        .child(
            row()
                .key("pill-icon-tag-row")
                .gap(TAG_ICON_GAP)
                .center_y()
                .child(
                    text(glyph.to_owned())
                        .font(text_style::icon_at(icon_size, true))
                        .color(tokens.ink_muted),
                )
                .child(
                    text(name.to_owned())
                        .font(text_style::style("xs", scale))
                        .color(tokens.ink_muted),
                ),
        )
}

/// A value to filter by: sunk in `inset` with the field's outline while off, filled `brand` with
/// a tick while included, and outlined in `danger` with a minus while excluded. `highlighted`
/// rings it for the keyboard. The caller chains `.on_press` (and `.on_secondary_press` for a
/// right-click release).
pub fn filter(label: &str, mark: Mark, highlighted: bool, tokens: &Tokens, scale: f32) -> El {
    let font_size = text_style::SM * scale;
    let icon = match mark {
        Mark::Off => None,
        Mark::Included => Some(GLYPH_CHECK),
        Mark::Excluded => Some(GLYPH_REMOVE),
    };
    let icon_size = text_style::BASE * scale;
    let icon_w = if icon.is_some() { icon_size + ICON_GAP } else { 0. };
    let height = (font_size + 2. * FILTER_PAD_Y).max(FILTER_MIN_H);
    let width = text_width(label, font_size) + icon_w + 2. * FILTER_INSET;
    let spoken = match mark {
        Mark::Off => label.to_owned(),
        Mark::Included => tr!("widget-included", label = label),
        Mark::Excluded => tr!("widget-excluded", label = label),
    };
    let (fill, stroke, color, hover) = match mark {
        Mark::Off => (
            tokens.inset,
            Some(tokens.surface_border),
            tokens.ink,
            tokens.inset_hover,
        ),
        Mark::Included => (tokens.brand, None, tokens.brand_foreground, tokens.brand_hover),
        Mark::Excluded => (tokens.inset, Some(tokens.danger), tokens.danger, tokens.inset_hover),
    };
    let mut pill = el()
        .key("pill-filter")
        .w(width)
        .h(height)
        .radius(height / 2.)
        .fill(fill)
        .hover(hover)
        .role("button")
        .label(spoken)
        .focusable(false)
        .center();
    if let Some(stroke) = stroke {
        pill = pill.border(1.0, stroke);
    }
    let mut inner = row()
        .key("pill-filter-row")
        .w_full()
        .px(FILTER_INSET)
        .center_y()
        .gap(ICON_GAP);
    if let Some(glyph) = icon {
        inner = inner.child(
            text(glyph.to_owned())
                .font(text_style::icon_at(icon_size, true))
                .color(color),
        );
    }
    inner = inner.child(
        text(label.to_owned())
            .key("pill-filter-label")
            .grow(1.0)
            .shrink()
            .truncate()
            .font(text_style::style("sm", scale))
            .color(color),
    );
    pill = pill.child(inner);
    if highlighted {
        pill = pill.child(
            focus::ring_el(width, height, height / 2., focus::Place::Outside, tokens)
                .absolute(-focus::GAP, -focus::GAP),
        );
    }
    pill
}

/// A control pill's height and radius, and the room either side of its label: 16, or 16 and 36 where
/// a caret follows it.
pub const CONTROL_H: f32 = 36.;
pub const CONTROL_PAD: f32 = 16.;
const CONTROL_CARET_ROOM: f32 = 36.;

/// How wide [`control`] draws `label` (estimated; see [`text_width`]).
pub fn control_width(label: &str, caret: bool, scale: f32) -> f32 {
    text_width(label, text_style::SM * scale) + CONTROL_PAD + if caret { CONTROL_CARET_ROOM } else { CONTROL_PAD }
}

/// How a control pill differs from the library's: whether Rune's focus can rest on it (Tab, and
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

/// A control pill of Spotlight's pages: `inset` with a `surface_border` outline, or `brand` while
/// it's `on` (a filter is applied, the kind is chosen), `sm` text and, where it opens a menu, a
/// caret. `ringed` is the page's cursor on it. The caller chains `.on_press` for the click.
pub fn control(label: &str, on: bool, caret: bool, ringed: bool, tokens: &Tokens, scale: f32) -> El {
    control_as(label, label, None, on, caret, ringed, tokens, scale)
}

/// [`control`] named `name` for accessibility; with a `value` it's a combo box showing it (the
/// menu a select opens), otherwise a button.
#[allow(clippy::too_many_arguments)]
pub fn control_as(
    label: &str,
    name: &str,
    value: Option<&str>,
    on: bool,
    caret: bool,
    ringed: bool,
    tokens: &Tokens,
    scale: f32,
) -> El {
    control_with(label, name, value, on, caret, ringed, Options::default(), tokens, scale)
}

/// [`control_as`] with [`Options`].
#[allow(clippy::too_many_arguments)]
pub fn control_with(
    label: &str,
    name: &str,
    value: Option<&str>,
    on: bool,
    caret: bool,
    ringed: bool,
    options: Options,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let width = control_width(label, caret, scale)
        .max(options.min_width.unwrap_or(0.))
        .min(options.max_width.unwrap_or(f32::INFINITY));
    let (fill, stroke, color) = if on {
        (tokens.brand, None, tokens.brand_foreground)
    } else if options.disabled {
        (tokens.inset, Some(tokens.surface_border), tokens.ink_muted)
    } else {
        (tokens.inset, Some(tokens.surface_border), tokens.ink)
    };
    let mut pill = el()
        .key("pill-control")
        .w(width)
        .h(CONTROL_H)
        .radius(CONTROL_H / 2.)
        .fill(fill)
        .role(if value.is_some() { "combobox" } else { "button" })
        .label(name.to_owned())
        .focusable(options.focusable && !options.disabled)
        .center();
    if let Some(stroke) = stroke {
        pill = pill.border(1.0, stroke);
    }
    if !options.disabled {
        pill = pill.hover(if on { tokens.brand_hover } else { tokens.inset_hover });
    }
    let mut inner = row()
        .key("pill-control-row")
        .w_full()
        .px(CONTROL_PAD)
        .center_y()
        .gap(ICON_GAP);
    inner = inner.child(
        text(label.to_owned())
            .key("pill-control-label")
            .grow(1.0)
            .shrink()
            .truncate()
            .font(text_style::style("sm", scale))
            .color(color),
    );
    if caret {
        inner = inner.child(
            text(GLYPH_EXPAND_MORE.to_owned())
                .font(text_style::icon_at(18.0, true))
                .color(color),
        );
    }
    pill = pill.child(inner);
    if ringed {
        pill = pill.child(
            focus::ring_el(width, CONTROL_H, CONTROL_H / 2., focus::Place::Outside, tokens)
                .absolute(-focus::GAP, -focus::GAP),
        );
    }
    pill
}
