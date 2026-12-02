//! The app's text styles beyond plain body text, as `RichText` for `ui.label` (or a `Label`
//! that truncates). Each is a size from the text table (`theme::text`, so the text-size setting
//! scales it) and a cozy ink. Where the ink differs (the player, which stays on
//! `theme::over_video`), the caller recolours it with `.color(…)`.

use egui::{Color32, FontId, RichText, Ui};

use crate::theme::{self, text};

/// A line of secondary text: what a view is waiting for, why there's nothing to show, a field's
/// label, an aside. `sm` in `ink_muted`.
pub fn muted(ui: &Ui, line: impl Into<String>) -> RichText {
    RichText::new(line)
        .font(text::font(ui, "sm"))
        .color(theme::tokens_of(ui).ink_muted)
}

/// A small note under a title or a list: a panel's status, a hint. `xs` in `ink_muted`.
pub fn note(ui: &Ui, line: impl Into<String>) -> RichText {
    RichText::new(line)
        .font(text::font(ui, "xs"))
        .color(theme::tokens_of(ui).ink_muted)
}

/// A panel's or a group's title. `base`, strong, in `ink`.
pub fn title(ui: &Ui, line: impl Into<String>) -> RichText {
    RichText::new(line)
        .font(text::font(ui, "base"))
        .color(theme::tokens_of(ui).ink)
        .strong()
}

/// A page's section heading: a shelf's title, a list's heading. `xl` in `ink`.
pub fn heading(ui: &Ui, line: impl Into<String>) -> RichText {
    RichText::new(line)
        .font(text::font(ui, "xl"))
        .color(theme::tokens_of(ui).ink)
}

/// A small heading over a section of a menu or a panel: `xs`, strong and in capitals, in
/// `ink_muted`.
pub fn overline(ui: &Ui, line: &str) -> RichText {
    RichText::new(line.to_uppercase())
        .font(text::font(ui, "xs"))
        .color(theme::tokens_of(ui).ink_muted)
        .strong()
}

/// Spotlight's page title (the library's name, *Favorites*, *Downloads*): 34 points in `ink`, a
/// fixed size like the hero's name, which the text size setting doesn't scale.
pub fn page_title(ui: &Ui, line: impl Into<String>) -> RichText {
    RichText::new(line)
        .font(page_title_font())
        .color(theme::tokens_of(ui).ink)
}

/// [`page_title`]'s font.
pub fn page_title_font() -> FontId {
    FontId::proportional(34.)
}

/// How far below the top of its line `font`'s baseline sits, so text of two sizes on one line
/// (a page title and its count) can stand on the same baseline rather than share a centre.
pub fn baseline(ui: &Ui, font: FontId) -> f32 {
    let galley = ui.painter().layout_no_wrap("x".to_owned(), font, Color32::WHITE);
    galley
        .rows
        .first()
        .and_then(|row| row.row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
        .unwrap_or_default()
}
