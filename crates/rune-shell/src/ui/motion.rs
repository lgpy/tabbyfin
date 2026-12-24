//! How things move: the times and curves every part of the shell shares.
//!
//! Rune fades whatever comes or goes when a press or a key caused it, and lands it at once when
//! nothing did (a poll, a wake). So what should be instant says `tx.instant()`, as a page change
//! does, and what moves by itself says `tx.animated()`.

use rune::{Align, Curve, Easing, El, Side, Transition};

/// Coming, going and answering a press: most of the way at once, then it settles.
pub const EASE_OUT: Easing = Easing::cubic(0.23, 1., 0.32, 1.);
/// One thing turning into another in place.
pub const EASE_IN_OUT: Easing = Easing::cubic(0.77, 0., 0.175, 1.);

/// How far a button sinks while the pointer holds it.
pub const PRESS: f32 = 0.96;

/// How big what floats over the page starts.
const FROM: f32 = 0.97;

/// A menu or a panel, growing out of what it hangs from.
pub fn popup(el: El, side: Side, align: Align) -> El {
    let x = match align {
        Align::Start => 0.,
        Align::End => 1.,
        _ => 0.5,
    };
    let y = if matches!(side, Side::Top) { 1. } else { 0. };
    el.transition(Transition::scale_anchor(FROM, rune::Vec2::new(x, y)))
        .transition_motion(Curve::tween(0.16, EASE_OUT), Curve::tween(0.12, EASE_OUT))
}

/// A dialog's surface, from the middle.
pub fn dialog(el: El) -> El {
    el.transition(Transition::scale(FROM))
        .transition_motion(Curve::tween(0.2, EASE_OUT), Curve::tween(0.15, EASE_OUT))
}

/// The dimming under a dialog, which comes and goes with it.
pub fn scrim(el: El) -> El {
    el.transition(Transition::opacity())
        .transition_motion(Curve::tween(0.2, EASE_OUT), Curve::tween(0.15, EASE_OUT))
}

/// The player's bars, which come at the pointer's first move and leave by themselves.
pub fn bars(el: El) -> El {
    el.transition(Transition::opacity())
        .transition_motion(Curve::tween(0.15, EASE_OUT), Curve::tween(0.2, EASE_OUT))
}

/// What the player offers over the picture: it rises in, and fades where it is.
pub fn prompt(el: El) -> El {
    let rise = Transition::offset(0., 12.).combined(Transition::opacity());
    el.transition(Transition::asymmetric(rise, Transition::opacity()))
        .transition_motion(Curve::tween(0.2, EASE_OUT), Curve::tween(0.15, EASE_OUT))
}

/// A toast, from the window's side. It takes its time: the eyes are elsewhere.
pub fn toast(el: El) -> El {
    el.transition(Transition::offset(16., 0.).combined(Transition::opacity()))
        .transition_motion(Curve::tween(0.4, EASE_OUT), Curve::tween(0.2, EASE_OUT))
}
