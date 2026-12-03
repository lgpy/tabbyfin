//! A titled row of cards that scrolls sideways, with a page back and forward.
//!
//! `id` only has to be unique among the page's own rows and scroll areas: the shell scopes every
//! page's ids, so two pages can both have a `"cast"` shelf and keep their scroll positions apart.
//!
//! The title is `xl` in `ink`. The arrows are round buttons at the title row's right end; they
//! show once there's more to see than fits and dim at either end. They need the
//! row's content and viewport widths, which egui only knows after laying it out, so they come
//! from the last frame and the first frame shows none. An arrow glides the row a page over: a
//! second click while it moves aims further, and with the animations setting off it jumps.
//!
//! The row drags like a rail: the wheel keeps scrolling the page (the row takes none of it), a
//! press and a move drags the row with the mouse and the closed hand shows while it moves, a
//! drag doesn't open the card it ends on, and the row follows the pointer 1:1 (no rubber band
//! past the ends). With a mouse it stops with the pointer; with touch a flung row coasts on
//! (`smooth_scroll::Fling`) until it slows down, reaches an end or a touch catches it. The
//! keyboard's `scroll_to_me` still brings a card into view, through egui's own scroll animation.
//!
//! A drag on the row is the row's or the page's, decided once it has moved [`DRAG_LOCK`] points:
//! mostly sideways moves the row, mostly up or down scrolls the page while the row holds still,
//! so one drag never moves both. On a touch screen, where shelves fill most of Home, that's how
//! the page scrolls at all, since the row takes every drag that starts on it.

use std::hash::Hash;

use egui::containers::scroll_area::{DragScroll, ScrollBarVisibility, ScrollSource};
use egui::style::KineticScrollStyle;
use egui::{Align, Layout, Rect, ScrollArea, Ui};
use egui_material_icons::icons::{ICON_CHEVRON_LEFT, ICON_CHEVRON_RIGHT};

use crate::i18n::tr;
use crate::smooth_scroll::{Fling, Glide};
use crate::theme;
use crate::theme::text;
use crate::widgets::label;
use crate::widgets::round_button::RoundButton;

/// A shelf's side padding: the page adds none of its own, so the row can scroll a card to the
/// window's edge. Item pages that already inset their content pass 0.
pub const PADDING: f32 = 24.;
/// Under the row, so the cards keep clear of the next shelf.
const BOTTOM_PADDING: f32 = 8.;
/// The title row's height, the arrows' size, so the shelf keeps it when they hide.
const TITLE_H: f32 = ARROW;
/// The page arrows' diameter and their icon's size.
const ARROW: f32 = 32.;
const ARROW_ICON: f32 = 20.;
/// How far a drag on the row moves before it's the row's or the page's.
const DRAG_LOCK: f32 = 8.;

/// A row of cards that scrolls sideways without a title, for a page whose row names itself
/// elsewhere (a show's posters, then the open season's name). `gap` is between cards and
/// `padding` inside the row, so a card can scroll to the window's edge. Returns the row's
/// rectangle.
pub fn row(ui: &mut Ui, id: impl Hash + std::fmt::Debug, gap: f32, padding: f32, cards: impl FnOnce(&mut Ui)) -> Rect {
    let top = ui.cursor().min;
    let id = ui.make_persistent_id(id);
    let area = ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, true])
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .scroll_source(ScrollSource {
            drag: DragScroll::Always,
            mouse_wheel: false,
            scroll_bar: false,
        })
        .on_drag_cursor(egui::CursorIcon::Grabbing);
    area.show(ui, |ui| {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(padding as i8, 0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    cards(ui);
                });
            });
    });
    ui.add_space(BOTTOM_PADDING);
    Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.min_rect().bottom()))
}

/// A titled row of cards, with the space between its cards and under its title given (Home's
/// shelves are wider apart than the item pages'), inset `padding` from the page's edges. Returns
/// the row's rectangle, for a page that scrolls its shelves into view as the keyboard cursor
/// moves onto them.
pub fn shelf_with_gaps(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    title: &str,
    gap: f32,
    title_gap: f32,
    padding: f32,
    cards: impl FnOnce(&mut Ui),
) -> Rect {
    shelf_inner(ui, id, title, None, None, gap, title_gap, padding, cards)
}

/// A link written at the right of a shelf's title row, for the page that lists everything the
/// shelf is a part of (Favorites' *See all*).
pub struct SeeAll<'a> {
    /// What it says, and what it's named to AccessKit (a page with several says which).
    pub label: &'a str,
    pub name: &'a str,
    /// Set when it's clicked.
    pub opened: &'a mut bool,
    /// The keyboard cursor is on it: it takes the focus ring, as the cards do.
    pub selected: bool,
}

/// [`shelf_with_gaps`] with a [`SeeAll`] link at the title row's right end, before the arrows.
#[allow(clippy::too_many_arguments)]
pub fn shelf_see_all(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    title: &str,
    see_all: SeeAll<'_>,
    gap: f32,
    title_gap: f32,
    padding: f32,
    cards: impl FnOnce(&mut Ui),
) -> Rect {
    shelf_inner(ui, id, title, None, Some(see_all), gap, title_gap, padding, cards)
}

/// [`shelf_with_gaps`] with a title that is a link: `opened` is set when it's clicked, for a
/// row that is a page's front (Home's "Latest Movies" leads to the library).
#[allow(clippy::too_many_arguments)]
pub fn shelf_linked(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    title: &str,
    opened: &mut bool,
    gap: f32,
    title_gap: f32,
    padding: f32,
    cards: impl FnOnce(&mut Ui),
) -> Rect {
    shelf_inner(ui, id, title, Some(opened), None, gap, title_gap, padding, cards)
}

#[allow(clippy::too_many_arguments)]
fn shelf_inner(
    ui: &mut Ui,
    id: impl Hash + std::fmt::Debug,
    title: &str,
    opened: Option<&mut bool>,
    see_all: Option<SeeAll<'_>>,
    gap: f32,
    title_gap: f32,
    padding: f32,
    cards: impl FnOnce(&mut Ui),
) -> Rect {
    // The row's top before the title takes its place: a page scrolls the whole row into view
    // (its title and cards together).
    let top = ui.cursor().min;
    let id = ui.make_persistent_id(id);
    let mut state: State = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let now = ui.input(|input| input.time);
    let animations = theme::animations(ui.ctx());
    // One page is what shows at once, so no card is ever skipped. The arrows move what shows
    // between the row's side paddings.
    let page = (state.viewport - 2. * padding).max(0.);
    let max = (state.content - state.viewport).max(0.);
    let arrows = Arrows::of(state);
    // How far an arrow asks the row to go this frame.
    let mut distance = 0.;
    ui.horizontal(|ui| {
        // As tall as the arrows, so the row keeps its height when they hide.
        ui.set_min_height(TITLE_H);
        if padding > 0. {
            ui.add_space(padding);
        }
        match opened {
            Some(opened) => {
                let heading = text::font(ui, "xl");
                let tokens = theme::tokens_of(ui);
                // A chevron after the title says it leads somewhere. It's the icon font's
                // outlined chevron, the row's own paging arrows' glyph, centred on the title's
                // line and a little smaller, so its stroke stays as light as the heading's.
                let centred = |font_id, color| egui::text::TextFormat {
                    font_id,
                    color,
                    valign: Align::Center,
                    ..Default::default()
                };
                let mut job = egui::text::LayoutJob::default();
                job.append(title, 0., centred(heading.clone(), tokens.ink));
                job.append(
                    ICON_CHEVRON_RIGHT.codepoint,
                    2.,
                    centred(
                        egui::FontId::new(heading.size * 0.9, ICON_CHEVRON_RIGHT.outlined().font_family()),
                        tokens.ink_muted,
                    ),
                );
                let response = ui
                    .add(egui::Label::new(job).sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.hovered() {
                    // The underline says it's a link.
                    let rect = response.rect;
                    let y = rect.bottom() - 2.;
                    let stroke = egui::Stroke::new(1., ui.visuals().text_color());
                    ui.painter().hline(rect.x_range(), y, stroke);
                }
                *opened |= response.clicked();
            }
            None => {
                ui.label(label::heading(ui, title));
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if padding > 0. {
                ui.add_space(padding);
            }
            // With touch the row is dragged instead: the arrows are for a pointer.
            if arrows.shown && !crate::layout::touch(ui.ctx()) {
                ui.spacing_mut().item_spacing.x = 4.;
                if arrow(ICON_CHEVRON_RIGHT, &tr!("widget-scroll-right"), !arrows.at_end)
                    .show(ui)
                    .clicked()
                {
                    distance = page;
                }
                if arrow(ICON_CHEVRON_LEFT, &tr!("widget-scroll-left"), !arrows.at_start)
                    .show(ui)
                    .clicked()
                {
                    distance = -page;
                }
                ui.add_space(4.);
            }
            // *See all* sits to the left of the arrows.
            if let Some(see_all) = see_all {
                let tokens = theme::tokens_of(ui);
                let label = egui::RichText::new(see_all.label)
                    .font(text::font(ui, "sm"))
                    .color(tokens.brand);
                let response = ui
                    .add(egui::Label::new(label).sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Link, true, see_all.name));
                if see_all.selected {
                    crate::widgets::focus::ring(
                        ui,
                        response.rect.expand(4.),
                        6.,
                        crate::widgets::focus::Place::Outside,
                    );
                    response.scroll_to_me(None);
                }
                if response.hovered() {
                    let y = response.rect.bottom() - 1.;
                    ui.painter()
                        .hline(response.rect.x_range(), y, egui::Stroke::new(1., tokens.brand));
                }
                *see_all.opened |= response.clicked();
                ui.add_space(12.);
            }
        });
    });
    ui.add_space(title_gap);

    // The glide: a click starts one (or aims a running one further), and each frame of one moves
    // the row on. It also stops when something else has scrolled the row since its last step
    // (`glide.last_set`); that check comes after the area is drawn, where egui has applied a
    // drag or the keyboard.
    let mut jump = None;
    if distance != 0. {
        if animations {
            match &mut state.glide {
                Some(glide) if glide.last_set == state.offset => glide.aim(distance, max),
                _ => state.glide = Some(Glide::new(state.offset, distance, max, now)),
            }
        } else {
            // With animations off, it jumps.
            state.glide = None;
            jump = Some((state.offset + distance).clamp(0., max));
        }
    } else if !animations {
        state.glide = None;
    }
    let mut offset = jump;
    if let Some(glide) = &mut state.glide {
        let (next, done) = glide.step(now);
        offset = Some(next.clamp(0., max));
        if done {
            state.glide = None;
        }
    }

    // A drag on the row: the row holds still until it's decided, and while it's the page's,
    // which scrolls by the pointer's vertical movement instead. The cards are laid out at the
    // offset set here, and egui takes the drag off it only after that, so the row is held at
    // its offset as it is: adding this frame's sideways movement to make up for egui would draw
    // the cards that far off each frame, a jitter under the finger. What egui leaves in its
    // state is off by the last frame's movement, so the release puts the row back too.
    let dragged = state
        .area
        .is_some_and(|area| ui.ctx().is_being_dragged(area.with("area")));
    state.drag = match (dragged, state.drag) {
        // A drag the page took keeps the page going at the release, as a drag on the page's
        // own area would; with touch, the row's own drag flings the row.
        (false, Some(drag)) => {
            if drag.axis != Some(DragAxis::Row) {
                offset = Some(drag.held_at);
            }
            match drag.axis {
                Some(DragAxis::Page) => crate::smooth_scroll::Coast::start(ui.ctx()),
                Some(DragAxis::Row) if crate::layout::touch(ui.ctx()) => {
                    // The offset grows as the cards move left, against the pointer.
                    let velocity = -ui.input(|input| input.pointer.velocity().x);
                    state.fling = Fling::new(velocity);
                    state.glide = None;
                }
                _ => {}
            }
            None
        }
        (false, None) => None,
        (true, None) => Some(Drag {
            held_at: state.offset,
            axis: None,
        }),
        (true, Some(mut drag)) => {
            if drag.axis.is_none() {
                let moved = ui.input(|input| {
                    input
                        .pointer
                        .press_origin()
                        .zip(input.pointer.latest_pos())
                        .map_or(egui::Vec2::ZERO, |(from, to)| to - from)
                });
                if moved.length() > DRAG_LOCK {
                    drag.axis = Some(if moved.y.abs() > moved.x.abs() {
                        DragAxis::Page
                    } else {
                        DragAxis::Row
                    });
                }
            }
            Some(drag)
        }
    };
    // A fling carries the row on after the release until it slows to a stop or reaches an end,
    // and a touch anywhere catches it, so it never moves under a drag of the page.
    if let Some(fling) = &mut state.fling {
        let dt = ui.input(|input| input.stable_dt).min(0.1);
        let (delta, moving) = fling.step(dt);
        let next = (state.offset + delta).clamp(0., max);
        let at_end = next != state.offset + delta;
        if crate::smooth_scroll::caught(ui) || !moving || at_end {
            state.fling = None;
        }
        if !crate::smooth_scroll::caught(ui) {
            offset = Some(next);
        }
    }
    if let Some(drag) = state.drag
        && drag.axis != Some(DragAxis::Row)
    {
        offset = Some(drag.held_at);
        if drag.axis == Some(DragAxis::Page) {
            let delta = ui.input(|input| input.pointer.delta());
            ui.scroll_with_delta_animation(egui::vec2(0., delta.y), egui::style::ScrollAnimation::none());
        }
    }

    let mut area = ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, true])
        // The arrows show where the row is; a bar under every shelf would not.
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        // Rail dragging: a press on the row and a move scrolls it with the mouse. The wheel is
        // the page's, so only the arrows and a drag move the row sideways.
        .scroll_source(ScrollSource {
            drag: DragScroll::Always,
            mouse_wheel: false,
            scroll_bar: false,
        })
        // The closed hand while a row is being dragged.
        .on_drag_cursor(egui::CursorIcon::Grabbing);
    if let Some(offset) = offset {
        // Clamped here: egui would take the overshoot and spring back, which reads as the row
        // jumping past its end.
        area = area.horizontal_scroll_offset(offset);
    }
    // The row follows the pointer 1:1 and stops with it: no coasting after a release, no rubber
    // band past the ends (which are egui's defaults).
    let kinetic = ui.style().spacing.scroll.kinetic;
    ui.style_mut().spacing.scroll.kinetic = KineticScrollStyle {
        decay_time: 0.,
        rubber_band: false,
        ..kinetic
    };
    let out = area.show(ui, |ui| {
        // The padding is inside the row, so a card scrolls to the window's edge and the arrows'
        // page is what shows between the paddings.
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(padding as i8, 0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    cards(ui);
                });
            });
    });
    ui.style_mut().spacing.scroll.kinetic = kinetic;
    let mut measured = State {
        offset: out.state.clamped_offset().x,
        content: out.content_size.x,
        viewport: out.inner_rect.width(),
        glide: state.glide,
        area: Some(out.id),
        drag: state.drag,
        fling: state.fling,
        // The viewport's own height can be 0 here; the cards are the content's height.
        cards: Some(Rect::from_min_size(
            out.inner_rect.min,
            egui::vec2(out.inner_rect.width(), out.content_size.y),
        )),
    };
    if measured
        .glide
        .is_some_and(|glide| (glide.last_set - measured.offset).abs() > 0.01)
    {
        // A drag, a scroll bar or the keyboard's reveal moved the row: the glide stops there,
        // since the offset isn't the one it set.
        measured.glide = None;
    }
    if measured != state || measured.glide.is_some() || measured.fling.is_some() {
        // The arrows were drawn from the previous frame's widths: a row that just grew, or that
        // a key or a flung drag scrolled to an end, needs one more frame to show or grey them.
        // A running glide needs each frame too. Only a change or a glide asks for it, so an idle
        // row costs nothing.
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, measured));
    // The gap under the row.
    ui.add_space(BOTTOM_PADDING);
    // The row's own height, not its viewport's: the viewport is clipped to what's on screen, so
    // a row half below the page's edge would look like it ends at the edge and never scroll.
    Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.min_rect().bottom()))
}

/// Fades the right end of row `id`, drawn in this `ui` just before, into the backdrop over
/// `width` while there are more cards past it: a row cut short by another beside it (Home's
/// Latest band), whose cut poster would otherwise read as a crop. The fade goes as the row
/// reaches its end, so the last card is drawn whole.
pub fn fade_end(ui: &Ui, id: impl Hash + std::fmt::Debug, width: f32) {
    let id = ui.make_persistent_id(id);
    let Some(state) = ui.data(|data| data.get_temp::<State>(id)) else {
        return;
    };
    let Some(cards) = state.cards else {
        return;
    };
    let arrows = Arrows::of(state);
    let shown = ui.ctx().animate_bool(id.with("fade"), arrows.shown && !arrows.at_end);
    if shown <= 0. {
        return;
    }
    let tokens = theme::tokens_of(ui);
    let window = ui.ctx().viewport_rect();
    let rect = Rect::from_min_max(egui::pos2(cards.right() - width, cards.top()), cards.right_bottom());
    let top = crate::widgets::backdrop::color_at(window, rect.top(), tokens).gamma_multiply(shown);
    let bottom = crate::widgets::backdrop::color_at(window, rect.bottom(), tokens).gamma_multiply(shown);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), egui::Color32::TRANSPARENT);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), egui::Color32::TRANSPARENT);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
}

/// A page button: a round button, dimmed at its end of the row.
fn arrow(icon: egui_material_icons::MaterialIcon, label: &str, enabled: bool) -> RoundButton<'_> {
    RoundButton::icon(icon.outlined(), label)
        .size(ARROW, ARROW_ICON)
        .enabled(enabled)
}

/// The row's scroll offset and widths, from the last frame it was drawn.
#[derive(Clone, Copy, Default, PartialEq)]
struct State {
    offset: f32,
    content: f32,
    viewport: f32,
    /// The arrows' glide, while it runs.
    glide: Option<Glide>,
    /// The row's scroll area, whose drags are watched.
    area: Option<egui::Id>,
    /// A drag on the row, while it lasts.
    drag: Option<Drag>,
    /// The row coasting after a touch let go of it.
    fling: Option<Fling>,
    /// Where the row's cards show, for [`fade_end`].
    cards: Option<Rect>,
}

#[derive(Clone, Copy, PartialEq)]
struct Drag {
    /// The row's offset when the drag began, where it stays unless the drag is the row's.
    held_at: f32,
    /// Whose drag it is, once it has moved far enough to tell.
    axis: Option<DragAxis>,
}

#[derive(Clone, Copy, PartialEq)]
enum DragAxis {
    Row,
    Page,
}

/// Which page arrows to draw: none when the cards fit, and each one greyed out at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Arrows {
    shown: bool,
    at_start: bool,
    at_end: bool,
}

impl Arrows {
    fn of(state: State) -> Self {
        // Half a point of slack: egui's offsets are fractional.
        Self {
            shown: state.content > state.viewport + 0.5,
            at_start: state.offset <= 0.5,
            at_end: state.offset + state.viewport >= state.content - 0.5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Arrows, State};

    fn arrows(offset: f32, content: f32, viewport: f32) -> Arrows {
        Arrows::of(State {
            offset,
            content,
            viewport,
            ..Default::default()
        })
    }

    #[test]
    fn no_arrows_while_the_cards_fit() {
        let fits = arrows(0., 1000., 1200.);
        assert!(!fits.shown);
        // A row exactly as wide as the viewport has nothing to page.
        assert!(!arrows(0., 1200., 1200.).shown);
    }

    #[test]
    fn arrows_grey_out_at_each_end() {
        let start = arrows(0., 2000., 1200.);
        assert!(start.shown);
        assert!(start.at_start);
        assert!(!start.at_end);
        let middle = arrows(400., 2000., 1200.);
        assert!(!middle.at_start);
        assert!(!middle.at_end);
        // A page past the end is clamped by the scroll area, which lands here.
        let end = arrows(800., 2000., 1200.);
        assert!(!end.at_start);
        assert!(end.at_end);
    }
}
