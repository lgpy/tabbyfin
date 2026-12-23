//! The panels things sit on.

use rune::{Color, El, col};

use crate::theme::Look;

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
