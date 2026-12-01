//! One choice out of a few short ones, side by side on a sunk track, the chosen one a pill on it.
//! The player's speeds are one. It takes no keyboard focus, as the player's keys are `keys.rs`'s,
//! and its colours are the caller's, since it may sit over the video.

use egui::accesskit::Role;
use egui::{Color32, CursorIcon, Rect, Sense, Ui, WidgetInfo, pos2, vec2};

use crate::motion;
use crate::theme::text;

const MIN_HEIGHT: f32 = 32.;
/// The room between the chosen pill and the track.
const INSET: f32 = 2.;

#[derive(Clone, Copy)]
pub struct Colours {
    pub track: Color32,
    /// A choice under the pointer.
    pub hover: Color32,
    pub ink: Color32,
    pub chosen: Color32,
    pub chosen_ink: Color32,
}

/// Adds the choices across `ui`'s width. Each is as wide as its label plus an equal share of the
/// room left, so long labels still fit at a large text size. Returns the index clicked.
///
/// The chosen pill's edges glide to a new choice over [`motion::PILL`], from wherever they were;
/// a label's ink turns as the pill comes under it, and the first draw is in place.
pub fn show<S: AsRef<str>>(ui: &mut Ui, labels: &[S], current: Option<usize>, colours: Colours) -> Option<usize> {
    let font = text::font(ui, "sm");
    let height = MIN_HEIGHT.max(font.size + 12.);
    // The track's own id is the segments' parent: two groups in one `Ui` (the player's speed and
    // playback info rows) would otherwise share their ids.
    let (rect, track) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let radius = (height / 2.) as u8;
    ui.painter().rect_filled(rect, radius, colours.track);
    let galleys: Vec<_> = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.as_ref().to_owned(), font.clone(), Color32::PLACEHOLDER)
        })
        .collect();
    let used: f32 = galleys.iter().map(|galley| galley.size().x).sum();
    let share = (rect.width() - used).max(0.) / labels.len() as f32;
    let mut cells = Vec::with_capacity(labels.len());
    let mut left = rect.left();
    for galley in &galleys {
        let cell = Rect::from_min_size(pos2(left, rect.top()), vec2(galley.size().x + share, height));
        left = cell.right();
        cells.push(cell);
    }
    let pill_radius = radius.saturating_sub(INSET as u8);
    // The chosen pill, under every label: it glides to the cell that was clicked from wherever it
    // was, so a fast second click carries on from there (`motion::glide_pill`).
    let pill = current.and_then(|index| cells.get(index)).map(|cell| {
        let pill = motion::glide_pill(ui.ctx(), track.id, rect, cell.shrink(INSET));
        ui.painter().rect_filled(pill, pill_radius, colours.chosen);
        pill
    });
    let mut chosen = None;
    for (index, galley) in galleys.into_iter().enumerate() {
        let cell = cells[index];
        let response = ui.interact(cell, track.id.with(("segment", index)), Sense::CLICK);
        let response = crate::layout::grow(ui, response, Sense::CLICK);
        let selected = current == Some(index);
        let name = labels[index].as_ref();
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), selected, name));
        if !selected && response.hovered() {
            ui.painter().rect_filled(cell.shrink(INSET), pill_radius, colours.hover);
        }
        // The ink turns as the pill comes under the label, not before it gets there.
        let cover = pill.map_or(0., |pill| motion::pill_cover(pill, cell.shrink(INSET)));
        let color = colours.ink.lerp_to_gamma(colours.chosen_ink, cover);
        ui.painter()
            .galley_with_override_text_color(cell.center() - galley.size() / 2., galley, color);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            chosen = Some(index);
        }
    }
    chosen
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use egui::{Color32, Context, RawInput};

    use super::{Colours, show};
    use crate::motion::PILL;

    fn colours() -> Colours {
        Colours {
            track: Color32::from_gray(20),
            hover: Color32::from_gray(40),
            ink: Color32::WHITE,
            chosen: Color32::WHITE,
            chosen_ink: Color32::BLACK,
        }
    }

    /// The delay the frame at `time` asks for, with the choice `current`.
    fn repaint_delay(ctx: &Context, time: f64, current: Option<usize>) -> Duration {
        repaint_delay_at(ctx, time, current, 0.)
    }

    /// As [`repaint_delay`], with the control `top` points down the window, as a scrolled page
    /// moves it.
    fn repaint_delay_at(ctx: &Context, time: f64, current: Option<usize>, top: f32) -> Duration {
        let mut output = ctx.run_ui(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ui| {
                ui.add_space(top);
                show(ui, &["Off", "On"], current, colours());
            },
        );
        output.textures_delta.clear();
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    fn animated() -> Context {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = egui::Style::default().animation_time);
        ctx
    }

    /// Scrolling moves the pill with its track: a control that moved without its choice changing
    /// asks for no frames.
    #[test]
    fn a_scrolled_pill_moves_with_its_track() {
        let ctx = animated();
        repaint_delay_at(&ctx, 0., Some(1), 0.);
        repaint_delay_at(&ctx, 0.1, Some(1), 0.);
        assert_eq!(repaint_delay_at(&ctx, 0.2, Some(1), 0.), Duration::MAX);
        assert_eq!(repaint_delay_at(&ctx, 0.3, Some(1), 40.), Duration::MAX);
        assert_eq!(repaint_delay_at(&ctx, 0.4, Some(1), 120.), Duration::MAX);
    }

    /// The pill glides to a new choice, asking for the frames while it does and none after.
    #[test]
    fn the_pill_asks_for_frames_only_while_it_glides() {
        let ctx = animated();
        // The first frames ask once anyway (fonts, the first pass).
        assert_eq!(repaint_delay(&ctx, 0., Some(0)), Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 0.1, Some(0)), Duration::ZERO);
        // At rest, the control asks for nothing.
        assert_eq!(repaint_delay(&ctx, 0.2, Some(0)), Duration::MAX);
        // Another choice glides over PILL, a frame each...
        assert_eq!(repaint_delay(&ctx, 0.5, Some(1)), Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 0.6, Some(1)), Duration::ZERO);
        // ...and then it's still.
        assert_eq!(repaint_delay(&ctx, 1., Some(1)), Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 1. + PILL, Some(1)), Duration::MAX);
        assert_eq!(repaint_delay(&ctx, 2., Some(1)), Duration::MAX);
    }

    /// With animations off the pill jumps to the choice, and the control asks for no frames.
    #[test]
    fn with_animations_off_the_pill_jumps() {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        assert_eq!(repaint_delay(&ctx, 0., Some(0)), Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 0.1, Some(0)), Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 0.2, Some(1)), Duration::MAX);
        assert_eq!(repaint_delay(&ctx, 0.3, Some(1)), Duration::MAX);
    }
}
