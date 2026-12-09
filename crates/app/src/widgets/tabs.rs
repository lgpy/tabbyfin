//! A row of equal tabs, each an icon and a label, with the open one lifted off a sunk track.
//! The player's settings menu has one. Its colours are the caller's, since it may sit over the
//! video.

use std::sync::Arc;

use rune::{Color, El, row, text};

use crate::app::State;
use crate::theme::text as text_style;
use crate::widgets::round_button;

/// The room between the track's edge and a tab, the track's radius and a tab's.
const INSET: f32 = 3.;
const RADIUS: u8 = 12;
const ICON: f32 = 18.;
const ICON_GAP: f32 = 6.;

#[derive(Clone, Copy)]
pub struct Colours {
    pub track: Color,
    /// The open tab's fill, and the tab under the pointer's.
    pub selected: Color,
    pub hover: Color,
    pub ink: Color,
    pub ink_muted: Color,
}

/// One tab: what it stands for, its icon glyph and its label.
pub struct Tab<'a, T> {
    pub value: T,
    pub icon: &'static str,
    pub label: &'a str,
}

/// The tabs across the width it's given, the current one lifted on the track. A press runs
/// `on_pick` with the tab's value.
pub fn bar<T: Copy + PartialEq + Send + Sync + 'static>(
    tabs: &[Tab<'_, T>],
    current: T,
    colours: Colours,
    scale: f32,
    on_pick: impl Fn(&mut State, T) + Send + Sync + 'static,
) -> El {
    let on_pick = Arc::new(on_pick);
    let height = 40.0_f32.max(text_style::style("sm", scale).size + 22.);
    let mut track = row()
        .key("tabs")
        .w_full()
        .h(height)
        .radius(RADIUS as f32)
        .fill(colours.track)
        .padding(INSET)
        .gap(INSET);
    for (index, tab) in tabs.iter().enumerate() {
        let selected = tab.value == current;
        let ink = if selected { colours.ink } else { colours.ink_muted };
        let mut cell = row()
            .key(format!("tab-{index}"))
            .role("tab")
            .label(tab.label.to_owned())
            .grow(1.0)
            .h_full()
            .radius((RADIUS as f32) - INSET)
            .center()
            .gap(ICON_GAP)
            .child(round_button::glyph(tab.icon, ICON, ink, true))
            .child(
                text(tab.label.to_owned())
                    .key("tab-label")
                    .font(text_style::style("sm", scale))
                    .color(ink),
            );
        if selected {
            cell = cell.fill(colours.selected);
        } else {
            cell = cell.hover(colours.hover);
        }
        let value = tab.value;
        let pick = on_pick.clone();
        track = track.child(cell.on_press(move |s: &mut State| pick(s, value)));
    }
    track
}
