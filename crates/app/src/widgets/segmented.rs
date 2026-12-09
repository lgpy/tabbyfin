//! One choice out of a few short ones, side by side on a sunk track, the chosen one a pill on it.
//! The player's on/off rows are one. Its colours are the caller's, since it may sit over the video.
//!
//! Hand-rolled, not kit's SegmentedControl: `show` takes no `Tokens`, so the foundation's
//! `kit()` cannot be built here, and the kit builder has no per-instance colour setters — its
//! track, chosen pill and inks come from the palette alone, which cannot give the player's
//! over-video brand pill. Its metrics (a 28pt box, palette radius, no inset or gap, larger
//! labels) and its focusable, roving-focus segments would also change this click-only row.
//! Revisit only if the kit gains per-instance colours and segmented metrics for this pill.

use std::sync::Arc;

use rune::{Color, El, el, row, text};

use crate::app::State;
use crate::theme::text as text_style;

/// The room between the chosen pill and the track; also between two choices.
const INSET: f32 = 2.;

#[derive(Clone, Copy)]
pub struct Colours {
    pub track: Color,
    /// A choice under the pointer.
    pub hover: Color,
    pub ink: Color,
    pub chosen: Color,
    pub chosen_ink: Color,
}

/// The choices across the width it's given (the caller sizes the row), the chosen pill on the
/// sunk track. A press runs `on_pick` with the choice's index.
pub fn show(
    labels: &[&str],
    current: Option<usize>,
    colours: Colours,
    scale: f32,
    on_pick: impl Fn(&mut State, usize) + Send + Sync + 'static,
) -> El {
    let on_pick = Arc::new(on_pick);
    let height = 32.0_f32.max(text_style::style("sm", scale).size + 12.);
    let mut track = row()
        .key("segmented")
        .w_full()
        .h(height)
        .radius(height / 2.)
        .fill(colours.track)
        .padding(INSET)
        .gap(INSET);
    for (index, label) in labels.iter().enumerate() {
        let selected = current == Some(index);
        let mut cell = el()
            .key(format!("segmented-{index}"))
            .role("radio")
            .label(label.to_string())
            .grow(1.0)
            .h_full()
            .radius((height - 2. * INSET) / 2.)
            .center();
        if selected {
            cell = cell.fill(colours.chosen);
        } else {
            cell = cell.hover(colours.hover);
        }
        cell = cell.child(
            text(label.to_string())
                .key("segmented-label")
                .font(text_style::style("sm", scale))
                .color(if selected { colours.chosen_ink } else { colours.ink }),
        );
        let pick = on_pick.clone();
        track = track.child(cell.on_press(move |s: &mut State| pick(s, index)));
    }
    track
}
