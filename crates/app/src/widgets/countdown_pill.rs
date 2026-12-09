//! A pill-shaped button that counts something down: its label, and a ring at the right end that
//! closes round a mark as the time runs out. The player's skip button is one, so the ring says
//! how long is left to skip, and so is the up-next card's *Play now* while autoplay counts down
//! (without autoplay it keeps its place for the ring but draws only the mark).

use rune::{Color, El, LineCap, Path, Shape, canvas_with, el, row, text};

use crate::theme::text as text_style;
use crate::widgets::pill;
use crate::widgets::round_button;

/// The pill's height, shared with the prompt's other pills (see `prompt.rs`).
pub const HEIGHT: f32 = 44.;
/// The room left of the label, and between the label and the ring.
const PAD_LEFT: f32 = 20.;
const GAP: f32 = 12.;
/// The ring's radius, its stroke, and the room between it and the pill's right end.
const RING_RADIUS: f32 = 14.;
const RING_WIDTH: f32 = 3.;
const PAD_RIGHT: f32 = 8.;
const ICON: f32 = 16.;
/// Straight lines in a full ring: enough for it to read as a curve at the render's scale.
const RING_STEPS: f32 = 64.;

/// The colours of a pill, which are the caller's since a pill may sit over the video.
#[derive(Clone, Copy)]
pub struct Colours {
    pub fill: Color,
    pub hover: Color,
    /// The label, the mark and the ring's closed part.
    pub ink: Color,
    /// The ring's open part.
    pub track: Color,
}

/// A countdown pill for `label` with `icon` in its ring, `fraction` of the ring closed (from
/// the top, clockwise), or no ring for `None`. The caller chains its press handler. `scale`
/// is the text size factor, for the label's font and width.
pub fn show(label: &str, icon: &str, fraction: Option<f32>, colours: Colours, scale: f32) -> El {
    let width = PAD_LEFT
        + pill::text_width(label, text_style::BASE * scale)
        + GAP
        + 2. * RING_RADIUS
        + RING_WIDTH
        + PAD_RIGHT;
    row()
        .key("countdown-pill")
        .role("button")
        .label(label.to_owned())
        .w(width)
        .h(HEIGHT)
        .radius(HEIGHT / 2.)
        .fill(colours.fill)
        .hover(colours.hover)
        .pl(PAD_LEFT)
        .pr(PAD_RIGHT)
        .gap(GAP)
        .center_y()
        .child(
            text(label.to_owned())
                .key("countdown-pill-label")
                .font(text_style::style("base", scale))
                .color(colours.ink),
        )
        .child(el().grow(1.0))
        .child(ring(fraction, icon, colours))
}

fn ring(fraction: Option<f32>, icon: &str, colours: Colours) -> El {
    let size = 2. * RING_RADIUS + RING_WIDTH;
    let (track, ink) = (colours.track, colours.ink);
    let closed = fraction.map(|f| f.clamp(0., 1.));
    let disc = canvas_with(move |[w, h], _scale| {
        let center = [w / 2., h / 2.];
        let mut shape = Shape::new();
        if let Some(fraction) = closed {
            shape = shape.stroke_path(&arc(center, RING_RADIUS, 1.), RING_WIDTH, LineCap::Round, track);
            if fraction > 0. {
                shape = shape.stroke_path(&arc(center, RING_RADIUS, fraction), RING_WIDTH, LineCap::Round, ink);
            }
        }
        shape
    })
    .key("countdown-ring")
    .size(size, size)
    .center()
    .child(round_button::glyph(icon, ICON, colours.ink, true));
    el().key("countdown-ring-cell").size(size, size).center().child(disc)
}

/// The points of `fraction` of the ring round `center`, clockwise from the top.
fn arc(center: [f32; 2], radius: f32, fraction: f32) -> Path {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let steps = (RING_STEPS * fraction).ceil().max(1.) as usize;
    let mut path = Path::new();
    for step in 0..=steps {
        let angle = TAU * fraction * step as f32 / steps as f32 - FRAC_PI_2;
        let p = [center[0] + radius * angle.cos(), center[1] + radius * angle.sin()];
        if step == 0 {
            path = path.move_to(p);
        } else {
            path = path.line_to(p);
        }
    }
    path
}

/// How far `position` is through a span from `start` to `end`, for a pill's ring.
pub fn progress(position: f64, start: f64, end: f64) -> f32 {
    if end <= start {
        return 1.;
    }
    (((position - start) / (end - start)) as f32).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::progress;

    #[test]
    fn progress_runs_from_start_to_end() {
        assert_eq!(progress(10., 10., 20.), 0.);
        assert_eq!(progress(15., 10., 20.), 0.5);
        assert_eq!(progress(20., 10., 20.), 1.);
        assert_eq!(progress(25., 10., 20.), 1., "past the end stays closed");
        assert_eq!(progress(5., 10., 20.), 0., "before the start stays open");
    }

    #[test]
    fn a_span_with_no_length_is_already_closed() {
        assert_eq!(progress(10., 10., 10.), 1.);
        assert_eq!(progress(10., 20., 10.), 1.);
    }
}