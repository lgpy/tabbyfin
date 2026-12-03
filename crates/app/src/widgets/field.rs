//! The app's text fields: a muted label above a roomy single-line field, sunk into the
//! surface (the fill and outline come from the theme's visuals, `theme::visuals`).

use egui::{
    Align, EventFilter, Id, Layout, Margin, Pos2, Rect, Response, RichText, Stroke, StrokeKind, TextBuffer, TextEdit,
    Ui, UiBuilder, pos2,
};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{ICON_CLOSE, ICON_SEARCH};

use crate::i18n::tr;
use crate::keyboard;
use crate::theme::{self, text};
use crate::widgets::button::Focus;
use crate::widgets::round_button::{self, RoundButton};

/// A field's name above it, in the muted ink.
pub fn label(ui: &mut Ui, label: &str) {
    ui.label(
        RichText::new(label)
            .font(text::font(ui, "sm"))
            .color(theme::tokens_of(ui).ink_muted),
    );
    ui.add_space(theme::SPACE.xxs);
}

/// A single-line field over the width it's given, in the body's larger size with room around
/// the text; the caller adds the rest (password, interactivity) before showing it.
///
/// `hint` shows only while the field is empty and doesn't have the keyboard: egui keeps it
/// next to the caret until something is typed, which reads as text already in the field.
pub fn single_line<'t>(ui: &Ui, id: Id, text: &'t mut dyn TextBuffer, hint: &str) -> TextEdit<'t> {
    let edit = TextEdit::singleline(text)
        .id(id)
        .font(text::font(ui, "base"))
        .text_color(theme::tokens_of(ui).ink)
        .margin(Margin::symmetric(12, 9))
        .desired_width(f32::INFINITY);
    if hint.is_empty() || ui.memory(|memory| memory.focused()) == Some(id) {
        edit
    } else {
        edit.hint_text(hint.to_owned())
    }
}

/// The room a [`trailing`] button takes at a field's right end: what [`single_line`]'s
/// margin has to leave, so the text doesn't run under it.
pub const TRAILING: f32 = 36.;

/// [`single_line`] with room at its right end for a [`trailing`] button.
pub fn with_trailing<'t>(ui: &Ui, id: Id, text: &'t mut dyn TextBuffer, hint: &str) -> TextEdit<'t> {
    single_line(ui, id, text, hint).margin(Margin {
        left: 12,
        right: TRAILING as i8,
        top: 9,
        bottom: 9,
    })
}

/// An icon inside `field`'s right end that acts as a button, such as a password's show/hide
/// toggle, named and tooltipped by `label`. A [`RoundButton`] rather than an `egui::Button`,
/// whose hover frame drew a box inside the field. Not allocated, so it sits over the field
/// rather than after it.
pub fn trailing(ui: &mut Ui, field: &Response, icon: MaterialIcon, label: &str, enabled: bool) -> Response {
    trailing_button(ui, icon, label)
        .enabled(enabled)
        .show_at(ui, trailing_center(field), field.id.with("trailing"))
}

/// A [`trailing`] button sized for `ui`'s text, for a caller that sets more of it (its focus)
/// before showing it at [`trailing_center`].
pub fn trailing_button<'a>(ui: &Ui, icon: MaterialIcon, label: &'a str) -> RoundButton<'a> {
    RoundButton::icon(icon, label).size(TRAILING - 8., text::font(ui, "lg").size)
}

/// Where a [`trailing`] button's centre is in `field`.
pub fn trailing_center(field: &Response) -> Pos2 {
    pos2(field.rect.right() - TRAILING / 2., field.rect.center().y)
}

/// The room a [`leading`] icon takes at a field's left end: what [`single_line`]'s margin has
/// to leave, so the text starts after it.
pub fn leading_room(ui: &Ui) -> f32 {
    12. + text::font(ui, "lg").size + 8.
}

/// [`single_line`] with room at its left end for a [`leading`] icon.
pub fn with_leading<'t>(ui: &Ui, id: Id, text: &'t mut dyn TextBuffer, hint: &str) -> TextEdit<'t> {
    single_line(ui, id, text, hint).margin(Margin {
        left: leading_room(ui).round() as i8,
        right: 12,
        top: 9,
        bottom: 9,
    })
}

/// An icon inside `field`'s left end, such as a search box's magnifier. Painted, so it takes no
/// room in `ui`'s layout and sits over the field: draw it after the field is added, or the
/// field's own background covers it.
pub fn leading(ui: &Ui, field: &Response, icon: MaterialIcon) {
    let size = text::font(ui, "lg").size;
    round_button::glyph(
        ui,
        pos2(field.rect.left() + 12. + size / 2., field.rect.center().y),
        icon,
        size,
        theme::tokens_of(ui).ink_muted,
    );
}

/// What a field holds, for the soft keyboard, and the field's own scrolling when the keyboard
/// opens over it. These helpers return the field's builder rather than its response, so the page
/// that shows one hands the response here, once it has it.
pub fn shown(response: &Response, kind: keyboard::Kind) {
    keyboard::kind(response, kind);
    keyboard::reveal(response);
}

/// How a [`search`] pill is sized: the numbers that differ between Spotlight's search page and the
/// field Settings has beside its title.
pub struct SearchLook {
    /// The text's size style, and its room above and below.
    pub font: &'static str,
    pub pad_y: i8,
    /// The magnifier's centre from the pill's left end, and its size.
    pub glyph_x: f32,
    pub glyph_size: f32,
    /// The room the text leaves at its left and, without and with the clear button, at its right.
    pub left: i8,
    pub right: i8,
    pub right_clear: i8,
    /// The clear button's size, its icon's, and its centre from the pill's right end.
    pub clear_size: f32,
    pub clear_icon: f32,
    pub clear_x: f32,
    /// Whether the field takes Tab and the up and down arrows itself (the page reads them) or
    /// leaves them to egui.
    pub keeps_tab: bool,
    pub keeps_vertical: bool,
}

/// The search page's field: 52 tall, a 22-point magnifier, text in `lg`.
pub const SEARCH_PAGE: SearchLook = SearchLook {
    font: "lg",
    pad_y: 16,
    glyph_x: 30.,
    glyph_size: 22.,
    left: 54,
    right: 20,
    right_clear: 52,
    clear_size: 36.,
    clear_icon: 20.,
    clear_x: 28.,
    keeps_tab: true,
    keeps_vertical: true,
};

/// Settings' field beside its title: 42 tall, an 18-point magnifier, text in `base`.
pub const SEARCH_INLINE: SearchLook = SearchLook {
    font: "base",
    pad_y: 11,
    glyph_x: 22.,
    glyph_size: 18.,
    left: 44,
    right: 16,
    right_clear: 44,
    clear_size: 30.,
    clear_icon: 18.,
    clear_x: 24.,
    keeps_tab: false,
    keeps_vertical: false,
};

/// A phone's search page field: 48 tall across the page, a 20-point magnifier, text in `base`,
/// and the keys the page reads kept from egui, as Spotlight's field keeps them.
pub const SEARCH_PHONE: SearchLook = SearchLook {
    font: "base",
    pad_y: 13,
    glyph_x: 26.,
    glyph_size: 20.,
    left: 48,
    right: 18,
    right_clear: 48,
    clear_size: 34.,
    clear_icon: 19.,
    clear_x: 26.,
    keeps_tab: true,
    keeps_vertical: true,
};

/// What [`search`] drew: the text edit's response, and whether the clear button was clicked, for
/// the page to empty its text and take the keyboard.
pub struct Searched {
    pub response: Response,
    pub cleared: bool,
}

/// A pill-shaped search field in `rect`: `inset`, outlined `surface_border` (a 2-point `brand`
/// while it has the keyboard), the magnifier inside its left end, and a clear button inside its
/// right while there's text. Escape, Tab and what the text does are the page's, which reads them
/// before this draws; the field only keeps the keys `look` says, so its `TextEdit` doesn't hand
/// them to egui's focus.
pub fn search(ui: &mut Ui, id: Id, rect: Rect, text: &mut String, hint: &str, look: &SearchLook) -> Searched {
    let tokens = theme::tokens_of(ui);
    let focused = ui.memory(|memory| memory.has_focus(id));
    let (outline, color) = if focused {
        (2., tokens.brand)
    } else {
        (1., tokens.surface_border)
    };
    ui.painter().rect(
        rect,
        (rect.height() / 2.) as u8,
        tokens.inset,
        Stroke::new(outline, color),
        StrokeKind::Inside,
    );
    round_button::glyph(
        ui,
        pos2(rect.left() + look.glyph_x, rect.center().y),
        ICON_SEARCH,
        look.glyph_size,
        tokens.ink_muted,
    );
    let clear = !text.is_empty();
    let response = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.add(
                    TextEdit::singleline(text)
                        .id(id)
                        .frame(egui::Frame::NONE.inner_margin(Margin {
                            left: look.left,
                            right: if clear { look.right_clear } else { look.right },
                            top: look.pad_y,
                            bottom: look.pad_y,
                        }))
                        .font(text::font(ui, look.font))
                        .text_color(tokens.ink)
                        .hint_text(RichText::new(hint).color(tokens.ink_muted))
                        .desired_width(rect.width())
                        .event_filter(EventFilter {
                            tab: look.keeps_tab,
                            horizontal_arrows: true,
                            vertical_arrows: look.keeps_vertical,
                            escape: true,
                        }),
                )
            },
        )
        .inner;
    shown(&response, keyboard::Kind::Search);
    // Not focusable, like the app's other painted controls: a Tab that gave egui the keyboard
    // would take the field's keys.
    let cleared = clear
        && RoundButton::icon(ICON_CLOSE, &tr!("shell-clear-search"))
            .size(look.clear_size, look.clear_icon)
            .focus(Focus::Skip)
            .show_at(ui, pos2(rect.right() - look.clear_x, rect.center().y), id.with("clear"))
            .clicked();
    Searched { response, cleared }
}
