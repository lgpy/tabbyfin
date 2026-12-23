//! The panels things sit on.

use rune::{Color, El, col};

use super::phrase;
use crate::theme::{self, Look};

/// A panel raised off the page: the sign-in steps, a dialog.
pub fn surface(look: Look) -> El {
    col()
        .padding(28.)
        .radius(22.)
        .fill(look.surface)
        .border(1., look.surface_border)
        .shadow(12., 40., look.shadow)
        .clip_rounded(22.)
}

/// What a menu, a panel or a toast is drawn on.
pub fn popover(look: Look) -> El {
    col()
        .radius(16.)
        .fill(look.surface)
        .border(1., look.surface_border)
        .shadow(6., 20., look.shadow)
        // Presses between the rows stay on it.
        .hover(Color::TRANSPARENT)
}

/// The top of a centred panel: what this step is, and what to do or where you are.
pub fn heading(look: Look, title: impl Into<String>, line: impl Into<String>) -> El {
    col()
        .w_full()
        .gap(4.)
        .pb(24.)
        .items_center()
        .child(phrase(look, theme::XXL, look.ink, title).key("heading").role("heading"))
        .child(
            phrase(look, theme::BASE, look.ink_muted, line)
                .key("heading-line")
                .align(rune::Align::Center),
        )
}
