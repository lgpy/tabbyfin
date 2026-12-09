//! A round button holding an icon or a person's avatar: the top bar's buttons, the SyncPlay
//! panel's toggles and queue buttons, and the button inside a field's right end.
//!
//! No circle at rest; under the pointer an inset_hover circle comes up behind it and the icon
//! goes from ink_muted to ink. A toggle that is on keeps the circle with its icon in brand. A
//! framed one shows its circle at rest too (a phone's buttons, which no pointer hovers). Over
//! the video the caller gives its own colours (Colours).

use rune::{Color, El, el, text};
use rune_kit::{IconButton, IconButtonVariant};

use crate::theme::{Tokens, text as text_style};
use crate::widgets::avatar;

/// A button's colours when they aren't the theme's: the player's, over the video.
#[derive(Clone, Copy)]
pub struct Colours {
    /// The circle under the pointer, and kept while on.
    pub circle: Color,
    pub ink: Color,
    pub ink_hover: Color,
    /// The icon while on.
    pub on: Color,
}

/// An icon glyph of `size` points, centred in a `size` square: the loose end of an icon (a
/// field's leading magnifier, a card's badge tick).
pub fn glyph(icon: &str, size: f32, color: Color, filled: bool) -> El {
    el().key("glyph").size(size, size).center().child(
        text(icon.to_owned())
            .font(text_style::icon_at(size, filled))
            .color(color),
    )
}

/// A round icon button: `size` across with its icon at `icon_size`. `on` makes it a toggle
/// (keeps the circle, icon in brand); `framed` shows the circle at rest. The caller chains
/// .on_press.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    icon: &str,
    label: &str,
    size: f32,
    icon_size: f32,
    on: Option<bool>,
    framed: bool,
    enabled: bool,
    colours: Option<Colours>,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let (circle, ink, ink_hover, on_color) = match colours {
        Some(c) => (c.circle, c.ink, c.ink_hover, c.on),
        None => (tokens.inset_hover, tokens.ink_muted, tokens.ink, tokens.brand),
    };
    let _ = ink_hover;
    let toggled = on == Some(true);
    // The glyph's ink is this, not the kit-resolved ink the closure is handed: the kit's comes
    // from the tokens, and over the video (or frosted, or toggled on) the caller's colours win.
    let glyph_color = if toggled { on_color } else { ink };
    let icon = icon.to_owned();
    let k = crate::widgets::kit::kit(tokens, scale);
    let mut button = IconButton::from_el_with(move |_ink| glyph(&icon, icon_size, glyph_color, true))
        .variant(IconButtonVariant::GhostMuted)
        .label(label.to_owned())
        .disabled(!enabled)
        .build(&k);
    // Laid over the kit build, as button.rs lays its width and focus rules over it: our box
    // sizes are the caller's own, scaled and shrunk between callers — past the kit's table — the
    // circle is a full disc rather than the kit's hover wash, and `round-button` is the key
    // callers re-key when they need an anchor. Disabled needs no extra dim here: the kit
    // layer-dims it, and a second opacity would multiply onto that.
    button = button
        .size(size, size)
        .radius(size / 2.)
        .key("round-button")
        .hover(circle);
    if toggled || framed {
        button = button.fill(circle);
    }
    button
}

/// The top bar's size: a 40-point button with a 24-point icon.
#[allow(dead_code)]
pub fn bar_icon(icon: &str, label: &str, tokens: &Tokens, scale: f32) -> El {
    icon_button(icon, label, 40., 24., None, false, true, None, tokens, scale)
}

/// A round button showing `name`'s avatar, 4 points inside so its hover circle shows round
/// it (or filling it with `filled`).
pub fn avatar_button(name: &str, label: &str, size: f32, filled: bool, tokens: &Tokens, scale: f32) -> El {
    let inset = if filled { 0. } else { 4. };
    let k = crate::widgets::kit::kit(tokens, scale);
    IconButton::from_el(avatar::circle(name, (size - inset * 2.) / 2., tokens))
        .variant(IconButtonVariant::Ghost)
        .label(label.to_owned())
        .build(&k)
        .size(size, size)
        .radius(size / 2.)
        .key("round-avatar")
        .hover(tokens.inset_hover)
}
