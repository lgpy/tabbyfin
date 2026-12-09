//! The app's text styles beyond plain body text, as elements: each is a size from the text
//! table (theme::text, so the text-size setting scales it) and a cozy ink. Where the ink
//! differs (the player, which stays on theme::over_video), the caller recolours it by
//! rebuilding with its own colour helper or chaining .color on the returned element's text.

use rune::{El, text};

use crate::theme::{Tokens, text as text_style};

/// A line of secondary text: what a view is waiting for, why there's nothing to show, a field's
/// label, an aside. `sm` in `ink_muted`.
pub fn muted(line: impl Into<String>, tokens: &Tokens, scale: f32) -> El {
    text(line).font(text_style::style("sm", scale)).color(tokens.ink_muted)
}

/// A small note under a title or a list: a panel's status, a hint. `xs` in `ink_muted`.
pub fn note(line: impl Into<String>, tokens: &Tokens, scale: f32) -> El {
    text(line).font(text_style::style("xs", scale)).color(tokens.ink_muted)
}

/// A panel's or a group's title. `base`, strong, in `ink`.
pub fn title(line: impl Into<String>, tokens: &Tokens, scale: f32) -> El {
    let mut style = text_style::style("base", scale);
    style.weight = 600.;
    text(line).font(style).color(tokens.ink)
}

/// A page's section heading: a shelf's title, a list's heading. `xl` in `ink`.
pub fn heading(line: impl Into<String>, tokens: &Tokens, scale: f32) -> El {
    text(line).font(text_style::style("xl", scale)).color(tokens.ink)
}

/// A small heading over a section of a menu or a panel: `xs`, strong and in capitals, in
/// `ink_muted`.
pub fn overline(line: &str, tokens: &Tokens, scale: f32) -> El {
    let mut style = text_style::style("xs", scale);
    style.weight = 600.;
    text(line.to_uppercase()).font(style).color(tokens.ink_muted)
}

/// Spotlight's page title (the library's name, *Favorites*, *Downloads*): 34 points in `ink`, a
/// fixed size like the hero's name, which the text size setting doesn't scale.
pub fn page_title(line: impl Into<String>, tokens: &Tokens) -> El {
    text(line).font(page_title_font()).color(tokens.ink)
}

/// page_title's font.
pub fn page_title_font() -> rune::TextStyle {
    let mut style = rune::tok::type_::BODY;
    style.size = 34.;
    style
}
