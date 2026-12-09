//! What a page shows besides its content: the mascot while it loads, a line of text, an empty
//! state, and a failed load with *Retry*.
//!
//! The mascot always sits in a small glow (`backdrop::glow`, the sign-in glow scaled to the
//! page mascot), since the glow goes with the mascot. An empty page and a failed load show it
//! confused; a failed load then has a danger notice and a `brand` *Retry*.
//!
//! Each builder fills the room it's given (the caller grows it), centred across it. The egui
//! version measured its block and kept the mascot's place between states exactly; here the
//! block is centred as a whole, so going from the loader to an empty page can nudge it — the
//! mascot's own height is the same in both, which keeps the nudge to the lines under it.

use rune::{Align, El, col, el, text};

use crate::app::State;
use crate::i18n::tr;
use crate::theme::{SPACE, Tokens, text as text_style};
use crate::widgets::button::{self, Focus, State as ButtonState};
use crate::widgets::{backdrop, label, mascot, surface};

/// The glow's radius behind the page mascot: the sign-in glow (360 behind a 160 mascot) at a
/// smaller spread.
const GLOW_RADIUS: f32 = 200.;

/// How far below the mascot's centre the glow is centred, so it pools under the mascot as on
/// sign-in.
const GLOW_DROP: f32 = 18.;

/// The gap under the mascot, before its line or the notice.
const GAP: f32 = 16.;

/// The widest a failed load's notice gets, so a long message wraps to a block under the mascot
/// rather than a line across the page.
const NOTICE_WIDTH: f32 = 420.;

/// The *Retry* button's width.
const RETRY_WIDTH: f32 = 120.;

/// The mascot in its glow: `draw` centred in a page-sized square, with the glow behind it.
fn glowing(mascot_el: El, tokens: &Tokens) -> El {
    el().key("state-mascot")
        .size(mascot::PAGE, mascot::PAGE)
        .center()
        .child(backdrop::glow(GLOW_RADIUS, tokens).absolute(
            (mascot::PAGE - GLOW_RADIUS * 2.) / 2.,
            (mascot::PAGE - GLOW_RADIUS * 2. * 0.85) / 2. + GLOW_DROP,
        ))
        .child(mascot_el)
}

/// Centres `content` in the room the element is given.
fn centred(content: El) -> El {
    el().key("state-centred")
        .w_full()
        .grow(1.0)
        .center()
        .child(col().key("state-block").gap(0.0).align(Align::Center).child(content))
}

/// The state's line: `base` in `ink_muted`.
fn line(message: &str, tokens: &Tokens, scale: f32) -> El {
    text(message.to_owned())
        .font(text_style::style("base", scale))
        .color(tokens.ink_muted)
}

/// The mascot in its glow, centred, for a page that's still loading. `animated` is the app's
/// animation choice (the caller keeps frames coming while one shows).
pub fn spinner(tokens: &Tokens, scale: f32, animated: bool) -> El {
    let _ = scale;
    centred(glowing(
        mascot::show(mascot::Face::Cute, mascot::PAGE, animated, 1.0),
        tokens,
    ))
}

/// A centred line of muted text, for a note that isn't an empty page: "Type in the search box
/// to search.", or a failed load with nothing to retry.
pub fn message(message: &str, tokens: &Tokens, scale: f32) -> El {
    centred(line(message, tokens, scale))
}

/// A page with nothing on it: the confused mascot in its glow over the message. It greets for
/// a few seconds and then holds still (see `widgets::mascot`), so an empty page is idle.
pub fn empty(message: &str, tokens: &Tokens, scale: f32, animated: bool) -> El {
    centred(
        col()
            .key("state-empty")
            .gap(0.0)
            .align(Align::Center)
            .child(glowing(mascot::confused(mascot::PAGE, animated, 1.0), tokens))
            .child(el().h(GAP))
            .child(line(message, tokens, scale)),
    )
}

/// A compact empty state without the mascot, for a panel or a popover: `glyph` in an
/// `inset_hover` circle over `message` in `label::muted`, centred.
#[allow(dead_code)]
pub fn icon_message(glyph: &str, message: &str, tokens: &Tokens, scale: f32) -> El {
    col()
        .key("state-icon-message")
        .w_full()
        .gap(0.0)
        .align(Align::Center)
        .child(el().h(SPACE.sm))
        .child(
            el().key("state-icon-circle")
                .size(48.0, 48.0)
                .radius(24.0)
                .fill(tokens.inset_hover)
                .center()
                .child(
                    text(glyph.to_owned())
                        .font(text_style::icon_at(26.0, true))
                        .color(tokens.ink_muted),
                ),
        )
        .child(el().h(SPACE.sm))
        .child(label::muted(message, tokens, scale))
        .child(el().h(SPACE.sm))
}

/// A failed load: the confused mascot in its glow, the message in a danger notice, and a
/// `brand` *Retry* under it. `on_retry` runs when Retry is pressed; the page loads again then.
pub fn error(
    message: &str,
    tokens: &Tokens,
    scale: f32,
    animated: bool,
    on_retry: impl Fn(&mut State) + 'static,
) -> El {
    centred(
        col()
            .key("state-error")
            .w_full()
            .px(SPACE.lg)
            .gap(0.0)
            .align(Align::Center)
            .child(glowing(mascot::confused(mascot::PAGE, animated, 1.0), tokens))
            .child(el().h(GAP))
            .child(
                el().key("state-error-notice")
                    .w_full()
                    .max_w(NOTICE_WIDTH)
                    .child(surface::notice(surface::Kind::Danger, message, tokens, scale)),
            )
            .child(el().h(surface::GAP_FIELD))
            .child(
                button::brand(
                    &tr!("widget-retry"),
                    Some(RETRY_WIDTH),
                    ButtonState::Ready,
                    Focus::Skip,
                    tokens,
                    scale,
                )
                .on_press(on_retry),
            ),
    )
}
