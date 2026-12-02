//! The app's animations: a page entering, the shelves' stagger, an image fading in, a toggle's
//! pop, the player's prompt sliding in and its controls fading in and out, a band unfolding under
//! what opened it (a series' season episodes), a toast sliding in and closing its room as it
//! leaves, a hero crossfading to the next item's picture, the tab being left fading out before
//! the new tab's page drifts in from the side of the tab picked, the player's settings rows doing
//! the same within their popover, and a chosen pill (the segmented control's, the top bar's open
//! tab, the settings menu's) gliding to the choice clicked.
//!
//! egui can't move what a `Ui` lays out without moving the layout, so a lift is the room above
//! the content closing as it rises, and a fade is the painter's opacity. An animation plays when
//! what it wraps appears: a page opened, a shelf drawn for the first time, an image loaded, the
//! player's controls shown, a prompt appearing. Each helper asks for frames only while it runs,
//! so an idle page costs nothing.
//!
//! The animations setting is egui's own animation time ([`theme::animations`], set by
//! `theme::apply_animations`): with it off every helper draws its content at the end state, at
//! once, and asks for no frames.

use egui::{Id, Rect, Ui, UiBuilder, vec2};

use crate::theme;

/// How far an element rises as it fades in.
pub const LIFT: f32 = 12.;
/// How long an element takes to rise and fade in.
pub const ENTER: f64 = 0.260;
/// How long a loaded image fades in.
pub const FADE: f64 = 0.220;
/// How long the player's controls take to fade out once their timer is up: quicker than they come
/// in ([`FADE`]), since they're on their way out of the picture.
pub const FADE_OUT: f64 = 0.200;
/// How long a toast takes to slide in from the right and fade in. Past the 300 ms the rest keep
/// to: a notice arrives while the eyes are elsewhere, so it shouldn't flash, and a toast stays up
/// for seconds anyway.
pub const TOAST_IN: f64 = 0.400;
/// How long a toast takes to fade and slide out to the right.
pub const TOAST_OUT: f64 = 0.200;
/// How far, in points, a toast slides in from and out to the window's right edge.
pub const TOAST_SLIDE: f32 = 16.;
/// How long a hero's picture takes to crossfade to the next item's: long enough that a bright
/// backdrop doesn't read as a flash, short enough that the words are up early in a turn.
pub const CROSSFADE: f64 = 0.400;
/// How long a chosen pill (the segmented control's, the top bar's open tab) takes to glide to
/// the choice clicked.
pub const PILL: f64 = 0.200;
/// How long the page of the tab being left takes to fade out before the new tab's page rises in
/// (`ENTER`): one after the other, so two pages' words are never drawn over each other.
pub const TAB_OUT: f64 = 0.120;
/// How far a tab's page drifts sideways as it comes in, from the side of the tab picked, and as
/// the page it replaces goes, toward the other: the tabs are side by side, so the pages move
/// across, not up.
pub const TAB_SLIDE: f32 = 24.;
/// How long a menu's rows take to drift in from the side of the tab picked (the player's
/// settings): a small popover's budget, and the time the tab's own pill takes to get there.
pub const MENU_TAB: f64 = 0.200;
/// How far a menu's rows drift in from: no more than the popover's margin, so they never cross
/// its edge.
pub const MENU_TAB_SLIDE: f32 = 12.;
/// How long a toggle's icon pops: inside the 300 ms a control's feedback has, so a quick second
/// click isn't waiting on the first one's flourish.
pub const POP: f64 = 0.260;
/// How long a pressed button takes to sink to [`PRESS_SCALE`], and to come back up on release.
pub const PRESS: f32 = 0.120;
/// The size a button sinks to while the pointer holds it down: enough to feel, too little to
/// read as the button moving.
pub const PRESS_SCALE: f32 = 0.96;
/// The delay between one shelf appearing and the next.
pub const SHELF_STAGGER: f64 = 0.060;

/// How long a band takes to unfold to its height (or fold away, or follow its content's).
pub const UNFOLD: f64 = 0.340;
/// How far a band's content slides down from under what opened it as it unfolds.
pub const UNFOLD_SLIDE: f32 = 32.;
/// The delay between one line of an unfolded band's rows and the next.
pub const ROW_STAGGER: f64 = 0.045;
/// The most lines a stagger waits for: a long season's last rows don't trail in.
const STAGGER_LINES: usize = 6;

/// Quick off the mark, settling gently (`ease_out_quint`).
fn ease_out_quint(t: f32) -> f32 {
    1. - (1. - t).powi(5)
}

/// How far into its animation something that appeared at `started` is, `delay` after it appeared:
/// 0 until the delay is over, 1 once `duration` is, eased the same way.
pub fn progress(started: f64, now: f64, delay: f64, duration: f64) -> f32 {
    let t = ((now - started - delay) / duration).clamp(0., 1.) as f32;
    ease_out_quint(t)
}

/// How far into an animation that moves something already on screen (a crossfade, a pill
/// gliding to another cell) something that started at `started` is, `ease_in_out_cubic`: gentle
/// at both ends, so nothing entering is involved and nothing jolts as the move starts or stops.
pub fn moved(started: f64, now: f64, duration: f64) -> f32 {
    ease_in_out_cubic(((now - started) / duration).clamp(0., 1.) as f32)
}

/// The chosen pill of a row of cells (the segmented control's, the top bar's tabs), its left and
/// right edges gliding to `to`, the chosen cell's rect, inside `track`, the row it slides along.
///
/// The edges glide in the track's own coordinates, so a page scrolling the row moves the pill
/// with it rather than leaving it to catch up; the track's width is part of the key, so a resize
/// (every cell moves) puts the pill in place at once instead of sliding it.
pub fn glide_pill(ctx: &egui::Context, id: Id, track: Rect, to: Rect) -> Rect {
    let key = (id, track.width().round() as i32);
    let left = track.left() + glide(ctx, ("pill-left", key), to.left() - track.left());
    let right = track.left() + glide(ctx, ("pill-right", key), to.right() - track.left());
    Rect::from_min_max(egui::pos2(left, to.top()), egui::pos2(right, to.bottom()))
}

/// How much of `cell` the gliding `pill` covers, 0 to 1 across: a label's ink turns to the
/// chosen ink as the pill arrives under it, and back as it leaves, so it never sits on the
/// wrong ground (white words on a light track) while the pill is on its way.
pub fn pill_cover(pill: Rect, cell: Rect) -> f32 {
    if cell.width() <= 0. {
        return 0.;
    }
    let overlap = pill.right().min(cell.right()) - pill.left().max(cell.left());
    (overlap / cell.width()).clamp(0., 1.)
}

/// A value on its way to a new one, keyed on `id`: the chosen pill glides between its cells this
/// way ([`glide_pill`]). A new value is eased to from wherever the old one had got to, so a change
/// while it's moving carries on from there rather than jumping back.
///
/// The first time something asks, it's at once where it's asked to be. Asks for frames only
/// while it moves.
pub fn glide(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug, to: f32) -> f32 {
    #[derive(Clone, Copy)]
    struct Glide {
        from: f32,
        to: f32,
        started: f64,
    }

    impl Glide {
        fn at(&self, now: f64) -> f32 {
            // Quick off the mark, settling gently, as the pill shouldn't trail the click.
            self.from + (self.to - self.from) * progress(self.started, now, 0., PILL)
        }
    }

    let id = Id::unique(("motion-glide", id));
    let now = ctx.input(|input| input.time);
    if !theme::animations(ctx) {
        let settled = Glide {
            from: to,
            to,
            started: now,
        };
        ctx.data_mut(|data| data.insert_temp(id, settled));
        return to;
    }
    let mut glide = ctx.data(|data| data.get_temp::<Glide>(id)).unwrap_or(Glide {
        from: to,
        to,
        started: now,
    });
    if glide.to != to {
        glide = Glide {
            from: glide.at(now),
            to,
            started: now,
        };
    }
    let value = glide.at(now);
    // A glide that's arrived (or was never going anywhere) asks for nothing.
    let moving = (glide.to - glide.from).abs() > f32::EPSILON && now - glide.started < PILL;
    ctx.data_mut(|data| data.insert_temp(id, glide));
    if moving {
        ctx.request_repaint();
    }
    value
}

/// An opacity on its way in or out, `ease_out_quint` over the duration of the way it's going. A
/// turn reverses from the opacity currently drawn rather than from either end, so the player's
/// controls never jump when the pointer brings them back mid-fade.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fade {
    /// The opacity the current move began from, and when it did.
    from: f32,
    started: f64,
    /// The opacity last drawn, which a turn starts from.
    alpha: f32,
    shown: bool,
}

impl Fade {
    /// Whether it's heading for shown, for a test to read.
    #[cfg(test)]
    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Turns toward `shown`, from the opacity last drawn, unless it's already going that way.
    pub fn turn(&mut self, shown: bool, now: f64) {
        if self.shown == shown {
            return;
        }
        self.from = self.alpha;
        self.started = now;
        self.shown = shown;
    }

    /// The opacity at `now`, over `fade_in` on its way in or `fade_out` on its way out.
    pub fn at(&self, now: f64, fade_in: f64, fade_out: f64) -> f32 {
        let target = if self.shown { 1. } else { 0. };
        let duration = if self.shown { fade_in } else { fade_out };
        let t = ((now - self.started) / duration.max(f64::EPSILON)).clamp(0., 1.) as f32;
        self.from + (target - self.from) * ease_out_quint(t)
    }

    /// The opacity at `now` (see [`Self::at`]), asking `ctx` for frames while it moves and none
    /// once it's settled. With animations off it's at its target at once.
    pub fn alpha(&mut self, ctx: &egui::Context, now: f64, fade_in: f64, fade_out: f64) -> f32 {
        self.alpha = if theme::animations(ctx) {
            self.at(now, fade_in, fade_out)
        } else if self.shown {
            1.
        } else {
            0.
        };
        if (self.alpha - if self.shown { 1. } else { 0. }).abs() > f32::EPSILON {
            ctx.request_repaint();
        }
        self.alpha
    }
}

/// How long line `line` of a band's rows waits after the rows appear, so they come in one after
/// another; lines past the first few come in together.
pub fn row_delay(line: usize) -> f64 {
    ROW_STAGGER * line.min(STAGGER_LINES) as f64
}

/// A smooth start and stop (`ease_in_out_cubic`), for a height whose change moves the page
/// under it: it neither jolts the content below nor overshoots.
fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4. * t * t * t
    } else {
        1. - (-2. * t + 2.).powi(3) / 2.
    }
}

/// The scale a toggle's icon has `elapsed` after it turned on: from 0.7 of its size, a little
/// past it and back, within [`POP`]; 1 before and after, so an older toggle is drawn as it is.
pub fn pop_scale(elapsed: f64) -> f32 {
    if elapsed < 0. || elapsed >= POP {
        return 1.;
    }
    let t = ease_out_quint((elapsed / POP) as f32);
    0.7 + 0.3 * t + 0.2 * (std::f32::consts::PI * t).sin()
}

/// Where a button's shapes will start in `ui`'s layer: mark it before painting the button, and
/// hand it to [`sink`] once it's painted.
pub fn shapes_from(ui: &Ui) -> egui::layers::ShapeIdx {
    ui.painter().add(egui::Shape::Noop)
}

/// Shrinks what a button painted since `from` (its fill, outline, icon, label and ring) about
/// its centre while the pointer holds it down ([`press`]). Painting it smaller would mean
/// teaching every widget a scale, egui's own `Button` included; scaling the shapes it left
/// covers them all the same way.
pub fn sink(ui: &Ui, from: egui::layers::ShapeIdx, response: &egui::Response) {
    let scale = press(ui.ctx(), response.id, response.is_pointer_button_down_on());
    if scale >= 1. {
        return;
    }
    let centre = response.rect.center().to_vec2();
    let transform = egui::emath::TSTransform::new(centre * (1. - scale), scale);
    let layer = ui.painter().layer_id();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let end = list.next_idx();
        list.transform_range(from, end, transform);
    });
}

/// Moves what was painted in `ui`'s layer since `from` by `offset`: a slide that leaves the
/// layout where it is, so a popover around it keeps its size.
pub fn shift(ui: &Ui, from: egui::layers::ShapeIdx, offset: egui::Vec2) {
    if offset == egui::Vec2::ZERO {
        return;
    }
    let layer = ui.painter().layer_id();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let end = list.next_idx();
        list.transform_range(from, end, egui::emath::TSTransform::from_translation(offset));
    });
}

/// The scale a button is drawn at while `pressed` (the pointer held down on it): it sinks to
/// [`PRESS_SCALE`] over [`PRESS`] and comes back up the same way on release, from wherever it
/// was, so a quick click still shows. Only the pointer presses: a key's press is instant, as a
/// key is used too often to wait on. With animations off it's always 1.
pub fn press(ctx: &egui::Context, id: Id, pressed: bool) -> f32 {
    if !theme::animations(ctx) {
        return 1.;
    }
    let sunk = ctx.animate_bool_with_time_and_easing(id.with("press"), pressed, PRESS, egui::emath::easing::cubic_out);
    1. - (1. - PRESS_SCALE) * sunk
}

/// How long a shelf at `index` waits after the page appears, so the shelves come in one after
/// another, down the page.
pub fn shelf_delay(index: usize) -> f64 {
    SHELF_STAGGER * index as f64
}

/// The time `id` last appeared: now, unless it was drawn in the previous pass. A page that comes
/// back on top, a card scrolled out and back, an image that finished loading after its card went
/// away: each starts its animation again.
///
/// Passes, not frames: egui can run several passes in one frame (a discard pass for a `Grid` or a
/// popup's sizing, say), and an element drawn in both is one appearance. Counting frames, the
/// second pass would read as the same frame and start the animation over. An element drawn only
/// in the second pass of a frame is still drawn in consecutive passes, so it keeps its start too.
pub fn appear(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug) -> f64 {
    #[derive(Clone, Copy)]
    struct Seen {
        started: f64,
        pass: u64,
    }

    let id = Id::unique(("motion-appear", id));
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|input| input.time);
    let seen = ctx.data(|data| data.get_temp::<Seen>(id));
    // Drawn again in the same pass counts too: two cards for one person (an actor who also
    // produced) share an image, and the second would otherwise restart the fade the first had
    // just continued, leaving both stuck near transparent.
    // On a page coming back on top, what was there is there already: it appeared long ago.
    let started = if is_returning(ctx) { f64::NEG_INFINITY } else { now };
    let mut seen = match seen.filter(|seen| seen.pass == pass || seen.pass + 1 == pass) {
        Some(seen) => seen,
        None => Seen { started, pass },
    };
    seen.pass = pass;
    ctx.data_mut(|data| data.insert_temp(id, seen));
    seen.started
}

/// Runs `content` as a page coming back on top (Back, the results closed): everything in it that
/// [`appear`]s, the page's own entry, its shelves' stagger and its images' fades, is drawn as
/// it was, at its end, rather than playing again. Going back is too frequent to wait on.
pub fn returning<R>(ctx: &egui::Context, content: impl FnOnce() -> R) -> R {
    ctx.data_mut(|data| data.insert_temp(returning_id(), true));
    let drawn = content();
    ctx.data_mut(|data| data.insert_temp(returning_id(), false));
    drawn
}

fn returning_id() -> Id {
    Id::unique("motion-returning")
}

fn is_returning(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(returning_id())).unwrap_or(false)
}

/// Draws `content` faded in while it rises into place, starting `delay` after it appears.
/// Returns what `content` returned.
pub fn enter<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    delay: f64,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let ctx = ui.ctx().clone();
    if !theme::animations(&ctx) {
        return content(ui);
    }
    let started = appear(&ctx, id);
    let now = ctx.input(|input| input.time);
    let t = progress(started, now, delay, ENTER);
    if t >= 1. {
        return content(ui);
    }
    // egui can only move what it lays out, so the room the element takes above itself closes as
    // it rises instead.
    ui.add_space(LIFT * (1. - t));
    let drawn = faded(ui, t, content);
    ctx.request_repaint();
    drawn
}

/// The opacity a loaded image has: it fades in when it first shows, over its blurhash.
pub fn image_alpha(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug) -> f32 {
    let ctx = ui.ctx();
    if !theme::animations(ctx) {
        return 1.;
    }
    let started = appear(ctx, id);
    let now = ui.input(|input| input.time);
    let t = progress(started, now, 0., FADE);
    if t < 1. {
        ctx.request_repaint();
    }
    t
}

/// What [`unfold`] drew: `content`'s result, and whether the band has stopped moving (at its
/// content's height, or folded away).
pub struct Unfolded<R> {
    pub inner: R,
    pub settled: bool,
}

/// A height on its way to a new one, `ease_in_out_cubic` over [`UNFOLD`], as [`unfold`]'s band
/// eases: what's below it moves with it rather than jumping, and it neither jolts as it starts nor
/// overshoots. The toasts' rooms close this way, so the toasts above glide down.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    from: f32,
    to: f32,
    started: f64,
}

impl Room {
    /// A room already `height` tall.
    pub fn new(height: f32, now: f64) -> Self {
        Self {
            from: height,
            to: height,
            started: now,
        }
    }

    /// Heads for `height` from wherever it is at `now`, unless that's already where it's going.
    pub fn aim(&mut self, height: f32, now: f64) {
        if (height - self.to).abs() <= 0.5 {
            return;
        }
        self.from = self.at(now);
        self.to = height;
        self.started = now;
    }

    /// Its height at `now`.
    pub fn at(&self, now: f64) -> f32 {
        self.from + (self.to - self.from) * ease_in_out_cubic(((now - self.started) / UNFOLD).clamp(0., 1.) as f32)
    }

    /// Whether it's still moving at `now`.
    pub fn moving(&self, now: f64) -> bool {
        now - self.started < UNFOLD
    }
}

/// Draws `content` in a band that unfolds under what's above it while `open`, and folds away
/// once it isn't: its height eases to its content's, so what's below moves down (or up) with it
/// instead of jumping, while the content slides down from under the band's top edge and fades
/// in. Its height follows its content's afterwards too (a loader giving way to a season's rows,
/// another season opening in its place). `id` is the band's, not its content's, so a season
/// opening in place of another resizes the band rather than unfolding a new one.
///
/// A folded band takes no room and its content, clipped away, takes no clicks.
pub fn unfold<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    open: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Unfolded<R> {
    #[derive(Clone, Copy)]
    struct Fold {
        /// The height the band eases from, to its content's (see [`Room`]).
        room: Room,
        /// When it began unfolding, or folding away.
        turned: f64,
        open: bool,
        pass: u64,
    }

    let ctx = ui.ctx().clone();
    if !theme::animations(&ctx) {
        let inner = match open {
            true => content(ui),
            false => content(&mut ui.new_child(UiBuilder::new().invisible())),
        };
        return Unfolded { inner, settled: true };
    }

    let id = Id::unique(("motion-unfold", id));
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|input| input.time);
    // A band that wasn't drawn in the previous pass unfolds from nothing again.
    let fold = ctx.data(|data| data.get_temp::<Fold>(id));
    let mut fold = fold
        .filter(|fold| fold.pass == pass || fold.pass + 1 == pass)
        .unwrap_or(Fold {
            room: Room::new(0., now),
            turned: now,
            open,
            pass,
        });
    if fold.open != open {
        fold.room = Room {
            from: fold.room.at(now),
            to: if open { fold.room.to } else { 0. },
            started: now,
        };
        fold.turned = now;
        fold.open = open;
    }
    fold.pass = pass;
    let shown = fold.room.at(now);
    // How open it looks: the slide and the fade, quick to come in and gentle to go.
    let turned = progress(fold.turned, now, 0., UNFOLD);
    let openness = if open { turned } else { 1. - turned };

    let top = ui.cursor().min;
    let width = ui.available_width();
    let slide = UNFOLD_SLIDE * (1. - openness);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(top - vec2(0., slide), vec2(width, f32::INFINITY)))
            .layout(*ui.layout()),
    );
    child.shrink_clip_rect(Rect::from_min_size(top, vec2(width, shown)));
    child.set_opacity(child.painter().opacity() * openness);
    let inner = content(&mut child);
    let measured = child.min_rect().bottom() - (top.y - slide);

    // The content's height moved (it loaded, or another took its place): ease on to it from
    // where the band is now, so it doesn't jump.
    fold.room.aim(if open { measured } else { 0. }, now);
    ctx.data_mut(|data| data.insert_temp(id, fold));
    if shown > 0. {
        ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(width, shown)));
    }
    let settled = !fold.room.moving(now) && now - fold.turned >= UNFOLD;
    if !settled {
        ctx.request_repaint();
    }
    Unfolded { inner, settled }
}

/// Runs `content` with the painter's opacity multiplied by `alpha`, and puts the opacity back
/// afterwards so what's drawn next isn't faded with it.
pub fn faded<R>(ui: &mut Ui, alpha: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    if alpha >= 1. {
        return content(ui);
    }
    let previous = ui.painter().opacity();
    ui.set_opacity(previous * alpha);
    let drawn = content(ui);
    ui.set_opacity(previous);
    drawn
}

#[cfg(test)]
mod tests {
    use egui::{Context, RawInput};

    use super::{
        CROSSFADE, ENTER, FADE, FADE_OUT, Fade, LIFT, PILL, POP, Room, SHELF_STAGGER, UNFOLD, appear, glide, moved,
        pill_cover, pop_scale, progress, shelf_delay,
    };

    #[test]
    fn a_label_turns_as_the_pill_covers_it() {
        use egui::{Rect, pos2};
        let cell = Rect::from_min_max(pos2(100., 0.), pos2(200., 30.));
        assert_eq!(pill_cover(cell, cell), 1.);
        assert_eq!(
            pill_cover(cell.translate(egui::vec2(150., 0.)), cell),
            0.,
            "a pill elsewhere"
        );
        let halfway = cell.translate(egui::vec2(-50., 0.));
        assert!((pill_cover(halfway, cell) - 0.5).abs() < 1e-6);
        assert_eq!(pill_cover(halfway, Rect::NOTHING), 0., "a cell with no width");
    }

    #[test]
    fn an_entry_holds_still_through_its_delay_then_ends() {
        // A shelf waits its stagger out, invisible, then rises and fades.
        let delay = shelf_delay(3);
        assert_eq!(delay, 3. * SHELF_STAGGER);
        assert_eq!(progress(100., 100., delay, ENTER), 0.);
        assert_eq!(progress(100., 100. + delay, delay, ENTER), 0.);
        assert_eq!(progress(100., 100. + delay + ENTER, delay, ENTER), 1.);
        // Once it's over it stays over, however long the page is up.
        assert_eq!(progress(100., 3600., delay, ENTER), 1.);
        // Eased out: more than halfway there after half the time, but never past the end.
        let half = progress(100., 100. + delay + ENTER / 2., delay, ENTER);
        assert!(half > 0.5 && half < 1., "{half}");
    }

    #[test]
    fn shelves_come_in_one_after_another() {
        assert_eq!(shelf_delay(0), 0.);
        assert_eq!(shelf_delay(1), SHELF_STAGGER);
        // The second shelf has started while the third is still waiting, and the first has
        // finished before the second has.
        let now = SHELF_STAGGER * 1.5;
        assert!(progress(0., now, shelf_delay(0), ENTER) > 0.);
        assert!(progress(0., now, shelf_delay(1), ENTER) > 0.);
        assert_eq!(progress(0., now, shelf_delay(2), ENTER), 0.);
        assert_eq!(progress(0., ENTER, shelf_delay(0), ENTER), 1.);
        assert!(progress(0., ENTER, shelf_delay(1), ENTER) < 1.);
    }

    #[test]
    fn a_fade_is_done_when_its_time_is() {
        assert_eq!(progress(10., 10., 0., FADE), 0.);
        assert_eq!(progress(10., 10. + FADE, 0., FADE), 1.);
        assert!(progress(10., 10. + FADE / 2., 0., FADE) > 0.5);
    }

    #[test]
    fn a_move_starts_and_stops_gently() {
        // Nothing moves before its time, and it's at its end after.
        assert_eq!(moved(10., 10., CROSSFADE), 0.);
        assert_eq!(moved(10., 10. + CROSSFADE, CROSSFADE), 1.);
        assert_eq!(moved(10., 10. + 2. * CROSSFADE, CROSSFADE), 1.);
        // Eased in and out: barely off the mark early, nearly there late, halfway halfway.
        let early = moved(10., 10. + CROSSFADE * 0.1, CROSSFADE);
        let late = moved(10., 10. + CROSSFADE * 0.9, CROSSFADE);
        let half = moved(10., 10. + CROSSFADE / 2., CROSSFADE);
        assert!(early < 0.01 && late > 0.99, "{early} {late}");
        assert!((half - 0.5).abs() < 1e-6, "{half}");
    }

    #[test]
    fn a_room_eases_to_its_new_height_from_where_it_is() {
        let mut room = Room::new(0., 0.);
        room.aim(200., 1.);
        assert_eq!(room.at(1.), 0., "it starts where it was");
        let half = room.at(1. + UNFOLD / 2.);
        assert!(half > 50. && half < 150., "{half}");
        assert!(room.moving(1. + UNFOLD / 2.));
        assert_eq!(room.at(1. + UNFOLD), 200.);
        assert!(!room.moving(1. + UNFOLD));
        // Closing again mid-way starts from the height it has reached, so nothing jumps.
        let mid = room.at(1.5);
        room.aim(0., 1.5);
        assert!((room.at(1.5) - mid).abs() < 1e-3, "a new aim starts where it is");
        assert!(room.at(1.5 + UNFOLD / 2.) < mid);
        assert_eq!(room.at(1.5 + UNFOLD), 0.);
        // Aiming where it's already going changes nothing.
        let mut room = Room::new(10., 0.);
        room.aim(10.5, 1.);
        assert_eq!(room.at(0.), 10.);
        assert!(!room.moving(1.));
    }

    #[test]
    fn a_fade_turns_from_the_opacity_it_is_at() {
        let ctx = animated();
        let mut fade = Fade::default();
        // Coming in from nothing over FADE.
        fade.turn(true, 0.);
        let part = fade.alpha(&ctx, FADE / 2., FADE, FADE_OUT);
        assert!(part > 0. && part < 1., "{part}");
        // Turned back mid-way, it carries on from there: no jump to either end.
        fade.turn(false, FADE / 2.);
        assert!((fade.alpha(&ctx, FADE / 2., FADE, FADE_OUT) - part).abs() < 1e-6);
        // Out over FADE_OUT, which is quicker than FADE.
        assert!(fade.alpha(&ctx, FADE / 2. + FADE_OUT / 2., FADE, FADE_OUT) < part);
        assert_eq!(fade.alpha(&ctx, FADE / 2. + FADE_OUT, FADE, FADE_OUT), 0.);
        assert_eq!(fade.alpha(&ctx, 10., FADE, FADE_OUT), 0.);
    }

    #[test]
    fn a_fade_asks_for_frames_only_while_it_moves() {
        let ctx = animated();
        let fade = std::cell::RefCell::new(Fade::default());
        let shown = std::cell::Cell::new(false);
        let mut frame = |ui: &mut egui::Ui| {
            let now = ui.input(|input| input.time);
            let mut fade = fade.borrow_mut();
            fade.turn(shown.get(), now);
            fade.alpha(ui.ctx(), now, FADE, FADE_OUT);
        };
        // The first frames ask once anyway (fonts, the first pass).
        assert_eq!(repaint_delay(&ctx, 0., &mut frame), std::time::Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 0.1, &mut frame), std::time::Duration::ZERO);
        // At rest, no frames are asked for.
        assert_eq!(repaint_delay(&ctx, 0.2, &mut frame), std::time::Duration::MAX);
        // Shown: a frame each while they fade in...
        shown.set(true);
        assert_eq!(repaint_delay(&ctx, 1., &mut frame), std::time::Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 1.1, &mut frame), std::time::Duration::ZERO);
        // ...and none once they're there.
        repaint_delay(&ctx, 1.5, &mut frame);
        assert_eq!(repaint_delay(&ctx, 2., &mut frame), std::time::Duration::MAX);
        // Hidden again: a frame each while they fade out, and none once they're gone.
        shown.set(false);
        assert_eq!(repaint_delay(&ctx, 3., &mut frame), std::time::Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 3.1, &mut frame), std::time::Duration::ZERO);
        repaint_delay(&ctx, 3.5, &mut frame);
        assert_eq!(repaint_delay(&ctx, 4., &mut frame), std::time::Duration::MAX);
    }

    #[test]
    fn with_animations_off_a_fade_is_at_its_target_at_once() {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        let mut fade = Fade::default();
        fade.turn(true, 0.);
        assert_eq!(fade.alpha(&ctx, 0., FADE, FADE_OUT), 1.);
        fade.turn(false, 1.);
        assert_eq!(fade.alpha(&ctx, 1., FADE, FADE_OUT), 0.);
    }

    #[test]
    fn a_glide_is_in_place_first_then_eases_to_the_new_value() {
        let ctx = animated();
        // The first time it's asked, it's where it's asked to be.
        assert_eq!(one_glide(&ctx, 0., 10.), 10.);
        // Asked for another value, it starts from the one shown.
        assert_eq!(one_glide(&ctx, 1., 20.), 10.);
        let half = one_glide(&ctx, 1. + PILL / 2., 20.);
        assert!(half > 10. && half < 20., "{half}");
        assert_eq!(one_glide(&ctx, 1. + PILL, 20.), 20.);
        // Asked for the same value again, it stays.
        assert_eq!(one_glide(&ctx, 5., 20.), 20.);
    }

    #[test]
    fn a_glide_asks_for_frames_only_while_it_moves() {
        let ctx = animated();
        let at = |time: f64, to: f32| {
            repaint_delay(&ctx, time, move |ui: &mut egui::Ui| {
                glide(ui.ctx(), "pill", to);
            })
        };
        // The first frames ask once anyway.
        assert_eq!(at(0., 0.), std::time::Duration::ZERO);
        assert_eq!(at(0.1, 0.), std::time::Duration::ZERO);
        assert_eq!(at(0.2, 0.), std::time::Duration::MAX, "nothing moved");
        // A new value asks for the frames while it moves...
        assert_eq!(at(0.3, 100.), std::time::Duration::ZERO);
        assert_eq!(at(0.4, 100.), std::time::Duration::ZERO);
        assert_eq!(at(0.5, 100.), std::time::Duration::ZERO);
        // ...and none once it's there.
        assert_eq!(at(0.6, 100.), std::time::Duration::MAX);
        assert_eq!(at(1., 100.), std::time::Duration::MAX);
        assert_eq!(at(2., 100.), std::time::Duration::MAX);
    }

    #[test]
    fn with_animations_off_a_glide_jumps() {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        assert_eq!(one_glide(&ctx, 0., 10.), 10.);
        assert_eq!(one_glide(&ctx, 1., 20.), 20., "no glide without animations");
        assert_eq!(one_glide(&ctx, 1. + PILL / 2., 20.), 20.);
    }

    /// What one glide reads at `time`, asked for `to`.
    fn one_glide(ctx: &Context, time: f64, to: f32) -> f32 {
        let mut value = f32::NAN;
        let mut output = ctx.run_ui(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ui| value = glide(ui.ctx(), "pill", to),
        );
        output.textures_delta.clear();
        value
    }

    #[test]
    fn a_toggle_pops_from_half_size_and_settles() {
        assert_eq!(pop_scale(-0.1), 1., "before it turned on, nothing pops");
        assert!((pop_scale(0.) - 0.7).abs() < 1e-6, "a pop starts a little small");
        assert!((pop_scale(POP) - 1.).abs() < 1e-6);
        assert_eq!(pop_scale(POP + 1.), 1., "an older toggle is drawn as it is");
        // A little past its size partway through.
        let overshoot = (1..100)
            .map(|i| pop_scale(POP * f64::from(i) / 100.))
            .fold(0.7_f32, f32::max);
        assert!(overshoot > 1.03 && overshoot < 1.12, "{overshoot}");
    }

    /// The delay egui asks for the next frame after drawing `contents` at `time`.
    fn repaint_delay(ctx: &Context, time: f64, contents: impl FnMut(&mut egui::Ui)) -> std::time::Duration {
        let mut output = ctx.run_ui(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            contents,
        );
        // The deltas are the renderer's to apply; a test has none.
        output.textures_delta.clear();
        output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    #[test]
    fn an_entry_asks_for_frames_only_while_it_runs() {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = egui::Style::default().animation_time);
        let entry = |ui: &mut egui::Ui| {
            super::enter(ui, "page", 0., |_| {});
        };
        // A pass's delay is what the pass before it asked for: the entry asks for each frame
        // while it runs, and the first frames ask once anyway (fonts, the first pass).
        assert_eq!(repaint_delay(&ctx, 0., entry), std::time::Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 0.1, entry), std::time::Duration::ZERO);
        assert_eq!(repaint_delay(&ctx, 1., entry), std::time::Duration::ZERO);
        // Done: an idle page that drew nothing moving asks for no frame.
        assert_eq!(repaint_delay(&ctx, 2., entry), std::time::Duration::MAX);
        assert_eq!(repaint_delay(&ctx, 10., entry), std::time::Duration::MAX);
    }

    #[test]
    fn with_animations_off_an_entry_is_drawn_at_once_and_asks_for_nothing() {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| {
            style.animation_time = 0.;
            // No scroll animation either, as `theme::apply_animations` leaves it.
            style.scroll_animation = egui::style::ScrollAnimation::none();
        });
        let drawn = std::cell::Cell::new(0);
        let entry = |ui: &mut egui::Ui| {
            super::enter(ui, "page", 0., |_| drawn.set(drawn.get() + 1));
        };
        repaint_delay(&ctx, 0., entry);
        assert_eq!(drawn.get(), 1, "the content is drawn on its first frame");
        repaint_delay(&ctx, 0.05, entry);
        assert_eq!(drawn.get(), 2);
        // It's at its end state, so nothing is left to ask for.
        assert_eq!(repaint_delay(&ctx, 0.1, entry), std::time::Duration::MAX);
        assert_eq!(drawn.get(), 3);
    }

    /// On a page coming back on top, what appears is already at its end; outside it, the next
    /// thing to appear starts afresh.
    #[test]
    fn a_returning_page_appears_settled() {
        let ctx = animated();
        let mut started = 0.;
        pass_at(&ctx, 5., |ui| {
            started = super::returning(&ctx, || appear(ui.ctx(), "shelf"));
        });
        assert_eq!(progress(started, 5., 0., ENTER), 1., "already in place");
        pass_at(&ctx, 6., |ui| started = appear(ui.ctx(), "card"));
        assert_eq!(started, 6., "the flag is gone once the page has drawn");
    }

    /// A held button sinks to its pressed size over its frames and comes back up on release;
    /// with animations off it never moves.
    #[test]
    fn a_pressed_button_sinks_and_comes_back() {
        let ctx = animated();
        let id = egui::Id::unique("button");
        let mut scale = 1.;
        pass_at(&ctx, 0., |ui| scale = super::press(ui.ctx(), id, false));
        assert_eq!(scale, 1.);
        for step in 1..=20 {
            pass_at(&ctx, f64::from(step) / 60., |ui| {
                scale = super::press(ui.ctx(), id, true)
            });
        }
        assert!((scale - super::PRESS_SCALE).abs() < 1e-4, "held: {scale}");
        for step in 21..=40 {
            pass_at(&ctx, f64::from(step) / 60., |ui| {
                scale = super::press(ui.ctx(), id, false)
            });
        }
        assert!((scale - 1.).abs() < 1e-4, "released: {scale}");

        let still = Context::default();
        still.all_styles_mut(|style| style.animation_time = 0.);
        pass_at(&still, 0., |ui| scale = super::press(ui.ctx(), id, true));
        assert_eq!(scale, 1., "no sinking with animations off");
    }

    #[test]
    fn the_lift_is_main_s_twelve_points() {
        assert_eq!(LIFT, 12.);
    }

    /// Draws `contents` for one pass at `time`.
    fn pass_at(ctx: &Context, time: f64, contents: impl FnMut(&mut egui::Ui)) {
        let input = RawInput {
            time: Some(time),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, contents);
        output.textures_delta.clear();
    }

    #[test]
    fn what_keeps_drawing_keeps_its_start() {
        let ctx = Context::default();
        let mut seen = Vec::new();
        for time in [0., 0.1, 0.2] {
            pass_at(&ctx, time, |ui| seen.push(appear(ui.ctx(), "page")));
        }
        assert_eq!(seen, [0., 0., 0.]);
    }

    #[test]
    fn a_discard_pass_is_the_same_appearance() {
        let ctx = Context::default();
        let mut seen = Vec::new();
        let mut first = ctx.run_ui(
            RawInput {
                time: Some(0.),
                ..Default::default()
            },
            |ui| seen.push(appear(ui.ctx(), "page")),
        );
        first.textures_delta.clear();
        // A frame that asks for a second pass, as a Grid's or a popup's sizing does.
        let mut second = ctx.run_ui(
            RawInput {
                time: Some(0.1),
                ..Default::default()
            },
            |ui| {
                seen.push(appear(ui.ctx(), "page"));
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("test");
                }
            },
        );
        second.textures_delta.clear();
        assert_eq!(seen.len(), 3, "the second frame ran two passes");
        assert_eq!(seen, [0., 0., 0.], "one appearance across the frame's passes");
    }

    /// The room a band takes below where it starts, drawn at `time`, `open` or not, around a
    /// block of content `content` tall.
    fn band_height(ctx: &Context, time: f64, open: bool, content: f32) -> (f32, bool) {
        let mut out = (0., false);
        pass_at(ctx, time, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let top = ui.cursor().min.y;
            let unfolded = super::unfold(ui, "band", open, |ui| {
                ui.allocate_space(egui::vec2(100., content));
            });
            out = (ui.cursor().min.y - top, unfolded.settled);
        });
        out
    }

    fn animated() -> Context {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = egui::Style::default().animation_time);
        ctx
    }

    #[test]
    fn a_band_unfolds_to_its_content_and_settles() {
        let ctx = animated();
        assert_eq!(band_height(&ctx, 0., true, 200.), (0., false), "it starts folded");
        let (half, settled) = band_height(&ctx, super::UNFOLD / 2., true, 200.);
        assert!(half > 50. && half < 150. && !settled, "{half}");
        assert_eq!(band_height(&ctx, super::UNFOLD + 0.01, true, 200.), (200., true));
    }

    #[test]
    fn a_band_follows_its_content_from_where_it_is() {
        let ctx = animated();
        band_height(&ctx, 0., true, 100.);
        band_height(&ctx, 1., true, 100.);
        // Its rows arrived: it grows from the loader's height, not from nothing.
        let (start, _) = band_height(&ctx, 2., true, 300.);
        assert_eq!(start, 100.);
        let (grown, _) = band_height(&ctx, 2. + super::UNFOLD / 2., true, 300.);
        assert!(grown > 150. && grown < 250., "{grown}");
        assert_eq!(band_height(&ctx, 3., true, 300.), (300., true));
    }

    #[test]
    fn a_closed_band_folds_away_to_nothing() {
        let ctx = animated();
        band_height(&ctx, 0., true, 200.);
        // Closed: it starts folding from its full height.
        assert_eq!(band_height(&ctx, 1., false, 200.), (200., false));
        let (folding, settled) = band_height(&ctx, 1. + super::UNFOLD / 2., false, 200.);
        assert!(folding > 0. && folding < 200. && !settled, "{folding}");
        assert_eq!(band_height(&ctx, 2., false, 200.), (0., true));
    }

    #[test]
    fn with_animations_off_a_band_is_at_once_open_or_gone() {
        let ctx = Context::default();
        ctx.all_styles_mut(|style| {
            style.animation_time = 0.;
            style.scroll_animation = egui::style::ScrollAnimation::none();
        });
        assert_eq!(band_height(&ctx, 0., true, 200.), (200., true));
        assert_eq!(band_height(&ctx, 0.05, false, 200.), (0., true));
    }

    #[test]
    fn what_goes_away_and_comes_back_starts_over() {
        let ctx = Context::default();
        pass_at(&ctx, 0., |ui| {
            assert_eq!(appear(ui.ctx(), "page"), 0.);
        });
        pass_at(&ctx, 1., |_| {});
        pass_at(&ctx, 2., |ui| {
            assert_eq!(appear(ui.ctx(), "page"), 2.);
        });
    }
}
