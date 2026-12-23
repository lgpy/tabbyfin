//! What says how things stand: spinners, notices, and what a page shows instead of its content.

use rune::{Color, El, Icon, LoopSpec, Tx, col, el, icon, row};
use tabbyfin_engine::toast::Kind;
use tabbyfin_i18n::tr;

use super::{Button, icons, mascot, owned, phrase, spread};
use crate::screens::State;
use crate::theme::{self, Look};

static ARC: Icon = Icon {
    name: "arc",
    view: 24.,
    body: r#"<path d="M12 3A9 9 0 0 1 21 12" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" fill="none"/>"#,
};
static RING: Icon = Icon {
    name: "ring",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="2.5" fill="none"/>"#,
};

/// Something is on its way.
pub fn spinner(ink: Color, size: f32) -> El {
    el().size(size, size)
        .shrink_by(0.)
        .child(icon(&RING, size).absolute(0., 0.).color(ink.alpha(0.2)))
        .child(
            icon(&ARC, size)
                .absolute(0., 0.)
                .color(ink)
                .looping(LoopSpec::rotation(0.9)),
        )
}

/// A wait the user can't act on.
pub fn waiting(look: Look, words: impl Into<String>) -> El {
    row()
        .gap(8.)
        .center()
        .child(spinner(look.ink_muted, 16.))
        .child(phrase(look, theme::SM, look.ink_muted, words))
}

/// A ring round an icon that closes as `fraction` goes to 1.
pub fn countdown(ink: Color, glyph: &'static Icon, fraction: f32) -> El {
    const SIZE: f32 = 28.;
    const RADIUS: f32 = SIZE / 2. - 1.5;
    use std::f32::consts::TAU;
    // From the top, clockwise.
    let arc = |turn: f32| -> Vec<[f32; 2]> {
        let steps = (64. * turn).ceil().max(1.) as usize;
        (0..=steps)
            .map(|step| {
                let angle = TAU * turn * step as f32 / steps as f32 - TAU / 4.;
                [SIZE / 2. + RADIUS * angle.cos(), SIZE / 2. + RADIUS * angle.sin()]
            })
            .collect()
    };
    let mut ring = rune::Shape::new().stroke(arc(1.), 2., ink.alpha(0.25));
    let turn = fraction.clamp(0., 1.);
    if turn > 0. {
        ring = ring.stroke(arc(turn), 2., ink);
    }
    el().size(SIZE, SIZE)
        .shrink_by(0.)
        .center()
        .shape(ring)
        .child(icon(glyph, 16.).color(ink))
}

/// Something to know before going on, or what went wrong, in the page itself.
pub fn notice(look: Look, kind: Kind, words: impl Into<String>) -> El {
    let (glyph, tint, name) = match kind {
        Kind::Info => (&icons::INFO, look.info, tr!("shell-toast-information")),
        Kind::Success => (&icons::CHECK_CIRCLE, look.success, tr!("shell-toast-success")),
        Kind::Error => (&icons::ERROR, look.danger, tr!("shell-toast-error")),
    };
    row()
        .w_full()
        .px(12.)
        .py(10.)
        .gap(10.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(tint.alpha(0.12))
        .border(1., tint.alpha(0.4))
        .child(icon(glyph, 20.).color(tint).role("img").label(name))
        .child(phrase(look, theme::SM, look.ink, words).shrink())
}

/// A small dot before a status.
pub fn status_dot(colour: Color) -> El {
    el().size(8., 8.).shrink_by(0.).radius(4.).fill(colour)
}

/// An empty part of a page or a panel, and why.
pub fn icon_message(look: Look, key: &str, glyph: &'static Icon, words: impl Into<String>) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.)
        .child(
            el().size(72., 72.)
                .center()
                .radius(36.)
                .fill(look.inset_hover)
                .child(icon(glyph, 34.).color(look.ink_muted)),
        )
        .child(
            phrase(look, theme::BASE, look.ink_muted, words)
                .key(owned(key))
                .max_w(460.)
                .align(rune::Align::Center),
        )
}

/// The mascot's glow, `radius` wide, to sit behind it: pinned round the middle of what it's in,
/// `drop` further down.
pub fn glow(look: Look, radius: f32, drop: f32) -> El {
    /// It's wider than it is tall.
    const SQUASH: f32 = 0.85;
    const STOPS: usize = 10;
    let stops: Vec<(f32, Color)> = (0..=STOPS)
        .map(|stop| {
            let at = stop as f32 / STOPS as f32;
            // Flat as it reaches nothing, so no edge shows.
            (at, look.glow.alpha(look.glow.a * (1. - at * at).powi(3)))
        })
        .collect();
    let (width, height) = (radius, radius * SQUASH);
    let light = rune::ShapeGradient::radial([width, height], [width, height], stops);
    spread(el()).center().inert().child(
        el().size(2. * width, 2. * height)
            .shrink_by(0.)
            .offset(0., drop)
            .shape(rune::Shape::new().rect_gradient([0., 0., 2. * width, 2. * height], light)),
    )
}

/// The page's mascot in its glow, in the middle of the page whatever hangs below it.
fn with_mascot(look: Look, mascot: El, below: Option<El>) -> El {
    el().w_full().h_full().center().child(
        el().size(mascot::PAGE, mascot::PAGE)
            .shrink_by(0.)
            .child(glow(look, 200., 18.))
            .child(mascot)
            .children(below.map(|below| {
                row()
                    .key("page-state")
                    .pin(Some(-300.), Some(mascot::PAGE + 16.), Some(-300.), None)
                    .justify_center()
                    .child(below)
            })),
    )
}

/// A page on its way.
pub fn loading(look: Look) -> El {
    with_mascot(look, mascot::loader(look, mascot::PAGE), None).key("page-loading")
}

/// A page with nothing in it, and why.
pub fn empty(look: Look, key: &str, words: impl Into<String>) -> El {
    with_mascot(
        look,
        mascot::confused(look, mascot::PAGE),
        Some(
            phrase(look, theme::BASE, look.ink_muted, words)
                .key(owned(key))
                .max_w(460.)
                .align(rune::Align::Center),
        ),
    )
}

/// What failed, and another try at it.
pub fn error(look: Look, key: &str, words: impl Into<String>, retry: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    with_mascot(
        look,
        mascot::confused(look, mascot::PAGE),
        Some(
            col()
                .w(420.)
                .gap(12.)
                .items_center()
                .child(notice(look, Kind::Error, words).key(owned(key)))
                .child(
                    Button::brand("page-retry", tr!("widget-retry"))
                        .icon(&icons::REFRESH)
                        .build(look)
                        .on_press(retry),
                ),
        ),
    )
}
