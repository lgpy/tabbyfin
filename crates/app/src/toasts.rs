//! Notifications in the window's bottom-right corner: info, success and error, each a small
//! surface in the popups' frame. Each goes away by itself after a few seconds (not while the
//! pointer is on it), or with its close button, and can carry one action button at its right
//! end (the update notice's Download). Its buttons are `Sense::CLICK` widgets, not focusable,
//! like the dialogs': a Tab with a toast over the player mustn't give egui the focus, or egui
//! would keep the player's keys (`keys.rs`).
//!
//! Anything can raise one: signed-in code pushes `AppEvent::Toast` into `Services::events`, and
//! the app, which owns [`Toasts`], shows them.

use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{ICON_CHECK_CIRCLE, ICON_CLOSE, ICON_ERROR, ICON_INFO};

use crate::i18n::tr;
use crate::motion;
use crate::theme::{self, SPACE, text};
use crate::widgets::popup;

/// How long a toast stays up.
const SHOWN_FOR: Duration = Duration::from_secs(5);
/// Errors stay longer: they often say what to do next.
const ERROR_SHOWN_FOR: Duration = Duration::from_secs(8);
/// How long a toast stays after the pointer leaves it.
const AFTER_HOVER: Duration = Duration::from_secs(2);
/// The oldest go first when more pile up than this.
const MAX_SHOWN: usize = 4;
const WIDTH: f32 = 340.0;
/// From the window's corner.
const MARGIN: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Error,
}

/// What a toast's button does. The app carries it out when [`Toasts::show`] returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastAction {
    OpenUrl(String),
    /// Puts a resume position back, for the undo of *Remove from Continue Watching*.
    RestoreResume {
        item_id: String,
        name: String,
        position: jellyfin::Ticks,
    },
}

#[derive(Clone, Debug)]
pub struct Toast {
    kind: Kind,
    title: Option<String>,
    text: String,
    action: Option<(String, ToastAction)>,
}

impl Toast {
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(Kind::Info, text.into())
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self::new(Kind::Success, text.into())
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self::new(Kind::Error, text.into())
    }

    fn new(kind: Kind, text: String) -> Self {
        Self {
            kind,
            title: None,
            text,
            action: None,
        }
    }

    /// A bold line above the text.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// A compact button at the toast's right end. Clicking it closes the toast.
    pub fn action(mut self, label: impl Into<String>, action: ToastAction) -> Self {
        self.action = Some((label.into(), action));
        self
    }

    /// The button's action, for tests to read.
    #[cfg(test)]
    pub(crate) fn attached_action(&self) -> Option<&ToastAction> {
        self.action.as_ref().map(|(_, action)| action)
    }

    fn shown_for(&self) -> Duration {
        match self.kind {
            Kind::Error => ERROR_SHOWN_FOR,
            Kind::Info | Kind::Success => SHOWN_FOR,
        }
    }
}

struct Shown {
    /// Keeps each toast's widgets apart.
    id: u64,
    toast: Toast,
    until: Instant,
    /// Where it was drawn last frame, to tell whether the pointer is on it.
    rect: Option<egui::Rect>,
    /// When it first showed, and when it began going (egui's clock): a new toast slides in from
    /// the right, and one on its way out slides back out.
    appeared: Option<f64>,
    leaving: Option<f64>,
    /// The oldest, making way for a newer toast: it starts leaving as it's next drawn.
    due: bool,
    /// The height its words take, measured as it's drawn, and the room it takes up: closed from
    /// nothing as it arrives and to nothing as it goes, so the toasts around it glide instead of
    /// jumping.
    height: f32,
    room: motion::Room,
}

#[derive(Default)]
pub struct Toasts {
    shown: Vec<Shown>,
    next_id: u64,
}

impl Toasts {
    pub fn push(&mut self, toast: Toast) {
        self.push_at(toast, Instant::now());
    }

    fn push_at(&mut self, toast: Toast, now: Instant) {
        match toast.kind {
            Kind::Error => tracing::warn!("toast: {}", toast.text),
            Kind::Info | Kind::Success => tracing::info!("toast: {}", toast.text),
        }
        let until = now + toast.shown_for();
        self.shown.push(Shown {
            id: self.next_id,
            toast,
            until,
            rect: None,
            appeared: None,
            leaving: None,
            due: false,
            height: 0.,
            room: motion::Room::new(0., 0.),
        });
        self.next_id += 1;
        // The oldest makes way for the newest, as it would when its time was up, so it goes
        // through the same way out as the others.
        if self.shown.len() > MAX_SHOWN
            && let Some(oldest) = self
                .shown
                .iter_mut()
                .find(|shown| !shown.due && shown.leaving.is_none())
        {
            oldest.due = true;
        }
    }

    /// Ends every toast's time at once, for a test that can't wait a toast's seconds out.
    #[cfg(test)]
    pub(crate) fn expire_now(&mut self, now: Instant) {
        for shown in &mut self.shown {
            shown.until = shown.until.min(now);
        }
    }

    /// Marks the toasts whose time is up as leaving, and drops those whose way out is over (at
    /// once, with animations off). Returns how long until the next one's time is up: the ones on
    /// their way out ask for the frames they need as they're drawn.
    fn expire(&mut self, now: Instant, clock: f64, animated: bool) -> Option<Duration> {
        self.shown.retain_mut(|shown| {
            if shown.leaving.is_none() && (shown.due || shown.until <= now) {
                shown.leaving = Some(clock);
            }
            match shown.leaving {
                Some(_) if !animated => false,
                Some(since) => clock - since < motion::TOAST_OUT + motion::UNFOLD,
                None => true,
            }
        });
        self.shown
            .iter()
            .filter(|shown| shown.leaving.is_none())
            .map(|shown| shown.until.saturating_duration_since(now))
            .min()
    }

    /// Draws the toasts over everything, newest nearest the corner. Returns the action whose
    /// button was clicked, for the app to carry out.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<ToastAction> {
        let now = Instant::now();
        let clock = ctx.input(|input| input.time);
        let animated = theme::animations(ctx);
        // Before expiring: a toast under the pointer stays, even when the pointer hasn't moved
        // since the frame that drew it. One already on its way out doesn't come back for it.
        if let Some(pointer) = ctx.pointer_hover_pos() {
            for shown in &mut self.shown {
                if shown.leaving.is_none() && shown.rect.is_some_and(|rect| rect.contains(pointer)) {
                    shown.until = shown.until.max(now + AFTER_HOVER);
                }
            }
        }
        if let Some(next) = self.expire(now, clock, animated) {
            ctx.request_repaint_after(next);
        }
        if self.shown.is_empty() {
            return None;
        }
        let mut clicked = None;
        egui::Area::new(Id::unique("toasts"))
            .anchor(Align2::RIGHT_BOTTOM, [-MARGIN, -MARGIN])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = GAP;
                for shown in &mut self.shown {
                    let (alpha, slide) = way(shown, clock, animated);
                    // One on its way out takes no clicks: its buttons are hover targets only, so
                    // a vanishing toast can't run its action.
                    let sense = if shown.leaving.is_some() {
                        Sense::hover()
                    } else {
                        Sense::CLICK
                    };
                    let drawn = if animated {
                        // Its room is its own height while it's here, and none once its way out
                        // is over: `motion::Room` eases the difference, as a band's unfold does.
                        let gone = shown.leaving.is_some_and(|since| clock - since >= motion::TOAST_OUT);
                        let height = shown.height;
                        shown.room.aim(if gone { 0. } else { height }, clock);
                        let room = shown.room.at(clock);
                        let (slot, _) = ui.allocate_exact_size(vec2(WIDTH, room), Sense::hover());
                        ui.push_id(shown.id, |ui| {
                            let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(
                                pos2(slot.left() + slide, slot.top()),
                                vec2(WIDTH, f32::INFINITY),
                            )));
                            child.shrink_clip_rect(slot);
                            child.set_opacity(child.painter().opacity() * alpha);
                            draw(&mut child, &shown.toast, sense)
                        })
                        .inner
                    } else {
                        // With animations off a toast is drawn as it is, taking the room it needs.
                        ui.push_id(shown.id, |ui| draw(ui, &shown.toast, sense)).inner
                    };
                    if drawn.acted
                        && let Some((_, action)) = &shown.toast.action
                    {
                        clicked = Some(action.clone());
                        // It goes the way the others do: out, then its room closes.
                        shown.leaving.get_or_insert(clock);
                    }
                    if drawn.closed {
                        shown.leaving.get_or_insert(clock);
                    }
                    shown.height = drawn.rect.height();
                    shown.rect = Some(drawn.rect);
                    shown.appeared.get_or_insert(clock);
                    // A frame each while it moves; none once it's settled. One that has just
                    // begun leaving is still fully drawn, so its way out asks for frames itself:
                    // a toast whose time ran out has no pointer moving to wake the next frame.
                    if animated && (alpha < 1. || shown.leaving.is_some() || shown.room.moving(clock)) {
                        ctx.request_repaint();
                    }
                }
            });
        clicked
    }
}

/// How shown a toast is at `clock`: its opacity, and how far right of its place it sits. It slides
/// in over [`motion::TOAST_IN`] as it fades in, and back out over [`motion::TOAST_OUT`] as it
/// fades out.
fn way(shown: &Shown, clock: f64, animated: bool) -> (f32, f32) {
    if !animated {
        return (1., 0.);
    }
    match shown.leaving {
        Some(since) => {
            let t = motion::progress(since, clock, 0., motion::TOAST_OUT);
            (1. - t, motion::TOAST_SLIDE * t)
        }
        None => {
            let t = motion::progress(shown.appeared.unwrap_or(clock), clock, 0., motion::TOAST_IN);
            (t, motion::TOAST_SLIDE * (1. - t))
        }
    }
}

/// The room inside a toast, and between toasts.
const PAD: f32 = 14.;
const GAP: f32 = 8.;
/// A toast's corner radius: a popup's (`widgets::popup::RADIUS`).
const RADIUS: u8 = popup::RADIUS;
/// The kind's icon, and the room after it.
const ICON: f32 = 20.;
const ICON_GAP: f32 = 10.;
/// The close button's circle, and the action button's height and corners.
const CLOSE: f32 = 28.;
const BUTTON_H: f32 = 30.;
const BUTTON_RADIUS: u8 = 10;

/// What a toast's buttons did this frame, and where it was drawn.
struct Drawn {
    rect: Rect,
    acted: bool,
    closed: bool,
}

/// One toast: a small surface with the kind's icon on its first line, the title in the ink and
/// the text under it in the muted ink (the text alone is in the ink), and at its right end the
/// action as a compact brand button and a round close button. Laid out by hand so the buttons
/// centre on the toast however many lines the text takes, and a short text centres on them.
/// `sense` is what its buttons take: clicks while it's up, hover only on its way out.
fn draw(ui: &mut Ui, toast: &Toast, sense: Sense) -> Drawn {
    let tokens = theme::tokens_of(ui);
    let painter = ui.painter().clone();
    let action = toast
        .action
        .as_ref()
        .map(|(label, _)| painter.layout_no_wrap(label.clone(), text::font(ui, "sm"), tokens.brand_foreground));
    let button_w = action.as_ref().map(|galley| galley.size().x + 2. * SPACE.md);
    // The close button's circle reaches into the padding, so its icon lines up with the text's
    // edge rather than the circle's.
    let close_in = 4.;
    let right = PAD - close_in + CLOSE;
    let text_w = WIDTH - PAD - ICON - ICON_GAP - right - button_w.map_or(0., |w| w + ICON_GAP) - ICON_GAP;
    let title = toast
        .title
        .as_ref()
        .map(|title| painter.layout(title.clone(), text::font(ui, "base"), tokens.ink, text_w));
    let body_color = if title.is_some() { tokens.ink_muted } else { tokens.ink };
    let body = painter.layout(toast.text.clone(), text::font(ui, "sm"), body_color, text_w);
    let title_h = title.as_ref().map_or(0., |galley| galley.size().y + SPACE.xxs);
    let text_h = title_h + body.size().y;
    let content_h = text_h.max(CLOSE).max(if action.is_some() { BUTTON_H } else { 0. });
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, content_h + 2. * PAD), Sense::hover());
    // Text shorter than the buttons centres on them, like the buttons on the toast.
    let text_top = rect.top() + PAD + (content_h - text_h) / 2.;

    let radius = CornerRadius::same(RADIUS);
    painter.add(theme::popup_shadow(tokens).as_shape(rect, radius));
    painter.rect(
        rect,
        radius,
        tokens.surface,
        Stroke::new(1., tokens.surface_border),
        StrokeKind::Inside,
    );

    let (glyph, color) = icon(toast.kind, tokens);
    let first_line = title
        .as_ref()
        .unwrap_or(&body)
        .rows
        .first()
        .map_or(ICON, |row| row.height());
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + PAD, text_top + (first_line - ICON) / 2.),
        Vec2::splat(ICON),
    );
    let icon_response = ui.interact(icon_rect, ui.scope_id().with("icon"), Sense::hover());
    icon_response.widget_info(|| WidgetInfo::labeled(Role::Image, true, kind_label(toast.kind)));
    paint_icon(&painter, icon_rect.center(), glyph, ICON, color);

    let x = icon_rect.right() + ICON_GAP;
    let mut y = text_top;
    if let Some(title) = title {
        let height = title.size().y;
        line(ui, "title", Rect::from_min_size(pos2(x, y), title.size()), title.text());
        painter.galley(pos2(x, y), title, tokens.ink);
        y += height + SPACE.xxs;
    }
    line(ui, "text", Rect::from_min_size(pos2(x, y), body.size()), body.text());
    painter.galley(pos2(x, y), body, body_color);

    let close_rect = Rect::from_center_size(
        pos2(rect.right() - PAD + close_in - CLOSE / 2., rect.center().y),
        Vec2::splat(CLOSE),
    );
    let close = ui
        .interact(close_rect, ui.scope_id().with("close"), sense)
        .on_hover_cursor(CursorIcon::PointingHand);
    close.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr!("shell-toast-close")));
    let close = close.on_hover_text(tr!("shell-toast-close"));
    if close.hovered() {
        painter.circle_filled(close_rect.center(), CLOSE / 2., tokens.inset_hover);
    }
    let close_color = if close.hovered() { tokens.ink } else { tokens.ink_muted };
    paint_icon(&painter, close_rect.center(), ICON_CLOSE, 18., close_color);

    let mut acted = false;
    if let (Some(galley), Some(width), Some((label, _))) = (action, button_w, &toast.action) {
        let button_rect = Rect::from_center_size(
            pos2(close_rect.left() - SPACE.xs - width / 2., rect.center().y),
            vec2(width, BUTTON_H),
        );
        // `Sense::CLICK` without `FOCUSABLE`, like the close button (see the module's note).
        let button = ui
            .interact(button_rect, ui.scope_id().with("action"), sense)
            .on_hover_cursor(CursorIcon::PointingHand);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let fill = if button.hovered() {
            tokens.brand_hover
        } else {
            tokens.brand
        };
        painter.rect_filled(button_rect, CornerRadius::same(BUTTON_RADIUS), fill);
        painter.galley(
            button_rect.center() - galley.size() / 2.,
            galley,
            tokens.brand_foreground,
        );
        acted = button.clicked();
    }

    Drawn {
        rect,
        acted,
        closed: close.clicked(),
    }
}

/// A line of a toast's text to AccessKit: the galleys are painted, so each gets a node of its own.
fn line(ui: &Ui, salt: &str, rect: Rect, text: &str) {
    ui.interact(rect, ui.scope_id().with(salt), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// A glyph centred by its own bounds: the icon font's glyphs sit low in their line.
fn paint_icon(painter: &egui::Painter, center: Pos2, icon: MaterialIcon, size: f32, color: Color32) {
    let galley = painter.layout_no_wrap(icon.codepoint.to_owned(), FontId::new(size, icon.font_family()), color);
    let glyph = galley.rows.first().map_or(galley.rect, |row| row.rect());
    painter.galley(center - glyph.center().to_vec2(), galley, color);
}

/// A toast's icon and colour: the theme's info, success and danger colours.
fn icon(kind: Kind, tokens: &theme::Tokens) -> (MaterialIcon, Color32) {
    match kind {
        Kind::Info => (ICON_INFO, tokens.info),
        Kind::Success => (ICON_CHECK_CIRCLE, tokens.success),
        Kind::Error => (ICON_ERROR, tokens.danger),
    }
}

/// What a screen reader says for a toast's icon.
fn kind_label(kind: Kind) -> String {
    match kind {
        Kind::Info => tr!("shell-toast-information"),
        Kind::Success => tr!("shell-toast-success"),
        Kind::Error => tr!("shell-toast-error"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{ERROR_SHOWN_FOR, MAX_SHOWN, SHOWN_FOR, Toast, Toasts};

    #[test]
    fn errors_stay_longer() {
        let now = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push_at(Toast::info("saved"), now);
        toasts.push_at(Toast::error("failed"), now);
        // With animations off a toast whose time is up goes at once.
        assert_eq!(toasts.expire(now, 0., false), Some(SHOWN_FOR));
        assert_eq!(
            toasts.expire(now + SHOWN_FOR, 0., false),
            Some(ERROR_SHOWN_FOR - SHOWN_FOR),
            "the info toast went"
        );
        assert_eq!(toasts.shown.len(), 1);
        assert_eq!(toasts.expire(now + ERROR_SHOWN_FOR, 0., false), None);
        assert!(toasts.shown.is_empty());
    }

    /// With animations on a toast whose time is up stays drawn while it slides out, and only then
    /// goes.
    #[test]
    fn an_expired_toast_goes_once_its_way_out_is_over() {
        let now = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push_at(Toast::info("saved"), now);
        assert_eq!(
            toasts.expire(now, 0., true),
            Some(SHOWN_FOR),
            "it's up until its time is"
        );
        assert_eq!(
            toasts.expire(now + SHOWN_FOR, 5., true),
            None,
            "nothing left to wait for"
        );
        assert_eq!(toasts.shown.len(), 1, "it's still going");
        assert!(toasts.shown[0].leaving.is_some());
        toasts.expire(now + SHOWN_FOR, 5. + crate::motion::TOAST_OUT, true);
        assert_eq!(toasts.shown.len(), 1, "its room is still closing");
        toasts.expire(
            now + SHOWN_FOR,
            5. + crate::motion::TOAST_OUT + crate::motion::UNFOLD,
            true,
        );
        assert!(toasts.shown.is_empty(), "its way out is over");
    }

    /// A toast that goes on hover holds its own: the pointer doesn't push its time up again.
    #[test]
    fn a_leaving_toast_is_not_kept_by_the_pointer() {
        let now = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push_at(Toast::info("saved"), now);
        toasts.expire(now + SHOWN_FOR, 1., true);
        assert!(toasts.shown[0].leaving.is_some());
        // What `show` does to a toast the pointer is on, skipping the ones leaving.
        for shown in &mut toasts.shown {
            if shown.leaving.is_none() && shown.rect.is_some_and(|rect| rect.contains(egui::pos2(0., 0.))) {
                shown.until = shown.until.max(now + Duration::from_secs(2));
            }
        }
        assert_eq!(toasts.shown[0].until, now + SHOWN_FOR);
    }

    #[test]
    fn the_oldest_go_when_too_many_pile_up() {
        let now = Instant::now();
        let mut toasts = Toasts::default();
        for i in 0..MAX_SHOWN + 2 {
            toasts.push_at(Toast::info(i.to_string()), now + Duration::from_millis(i as u64));
        }
        // The oldest two make way at once: they're due, and with animations off they go.
        toasts.expire(now + Duration::from_millis(10), 0., false);
        let texts: Vec<_> = toasts.shown.iter().map(|shown| shown.toast.text.as_str()).collect();
        assert_eq!(texts, ["2", "3", "4", "5"]);
    }

    /// A toast that's up and still asks for no frames: it waits for its time, it doesn't animate.
    #[test]
    fn a_settled_toast_asks_for_no_frames() {
        use egui::{Context, RawInput};

        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = egui::Style::default().animation_time);
        let toasts = std::cell::RefCell::new(Toasts::default());
        toasts.borrow_mut().push_at(Toast::info("saved"), Instant::now());
        let mut delay = Duration::ZERO;
        // Two seconds of frames at 60 fps: its way in and its room are long over by then.
        for step in 0..120 {
            let time = f64::from(step) / 60.;
            let mut output = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    toasts.borrow_mut().show(ui.ctx());
                },
            );
            output.textures_delta.clear();
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(
            delay > Duration::from_secs(1) && delay != Duration::MAX,
            "a toast at rest waits for its time, not for a frame: {delay:?}"
        );
    }

    /// A toast whose time runs out goes its way out on its own: the frame that finds it expired
    /// asks for the next, though nothing else (a pointer, a key) would wake one.
    #[test]
    fn an_expired_toast_asks_for_the_frames_of_its_way_out() {
        use egui::{Context, RawInput};

        let ctx = Context::default();
        ctx.all_styles_mut(|style| style.animation_time = egui::Style::default().animation_time);
        let toasts = std::cell::RefCell::new(Toasts::default());
        toasts.borrow_mut().push_at(Toast::info("saved"), Instant::now());
        let frame = |time: f64| {
            let mut output = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    toasts.borrow_mut().show(ui.ctx());
                },
            );
            output.textures_delta.clear();
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        for step in 0..120 {
            frame(f64::from(step) / 60.);
        }
        toasts.borrow_mut().expire_now(Instant::now());
        assert_eq!(frame(2.), Duration::ZERO, "its way out starts with a frame asked for");
        assert_eq!(frame(2. + 1. / 60.), Duration::ZERO);
        // Once it's gone, and its room closed, nothing is left to ask for.
        frame(3.);
        assert_eq!(frame(3. + 1. / 60.), Duration::MAX);
        assert!(toasts.borrow().shown.is_empty());
    }
}
