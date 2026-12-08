//! Notifications in the window's bottom-right corner: info, success and error, each a small
//! surface in the popups' frame. Each goes away by itself after a few seconds (not while the
//! pointer is on it; it lingers a little after the pointer leaves), or with its close button,
//! and can carry one action button at its right end (the update notice's Download).
//!
//! Anything can raise one: signed-in code pushes `AppEvent::Toast` into `Services::events`, and
//! the app, which owns [`Toasts`], shows them. Buttons don't act here: they record the action
//! on the app state (`App::toast_press`), which the poll hook carries out.
//!
//! Drawing is the view's ([`Toasts::view`]); expiry is the poll hook's ([`Toasts::tick`]),
//! which also says when to wake the UI next (an expiry, a way out, or the next animation
//! frame while one is sliding).

use std::time::{Duration, Instant};

use rune::{Cx, El, col, el, row, text};

use crate::app::State;
use crate::i18n::tr;
use crate::motion;
use crate::theme::{self, SPACE, Tokens, text as text_style};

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
const PAD: f32 = 14.;
const GAP: f32 = 8.;
const ICON: f32 = 20.;
const ICON_GAP: f32 = 10.;
const CLOSE: f32 = 28.;
const BUTTON_H: f32 = 30.;

/// Frames while a toast is sliding in or out, so its motion reads smooth.
const ANIM_FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Error,
}

/// What a toast's button does. The app carries it out (see the module docs).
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
    /// Keeps each toast's widgets apart, and names its buttons' handlers.
    id: u64,
    toast: Toast,
    until: Instant,
    /// When it first showed.
    appeared: Instant,
    /// When it began going.
    leaving: Option<Instant>,
    /// The oldest, making way for a newer toast: it starts leaving at the next tick.
    due: bool,
    /// The pointer is on it: its time doesn't run out under the reader.
    hovered: bool,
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
            appeared: now,
            leaving: None,
            due: false,
            hovered: false,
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

    /// The pointer came onto toast `id` (or left it): while it's on, its time is held; on
    /// leaving, it gets [`AFTER_HOVER`] more.
    pub fn set_hovered(&mut self, id: u64, hovered: bool) {
        if let Some(shown) = self.shown.iter_mut().find(|shown| shown.id == id) {
            shown.hovered = hovered;
            if !hovered && shown.leaving.is_none() {
                let until = Instant::now() + AFTER_HOVER;
                if until < shown.until {
                    shown.until = until;
                }
            }
        }
    }

    /// Marks the toasts whose time is up as leaving, and drops those whose way out is over (at
    /// once, with animations off). Returns how long until anything needs the UI again: the
    /// next expiry or removal, or the next animation frame while one is sliding.
    pub fn tick(&mut self, animated: bool) -> Option<Duration> {
        self.tick_at(Instant::now(), animated)
    }

    fn tick_at(&mut self, now: Instant, animated: bool) -> Option<Duration> {
        self.shown.retain_mut(|shown| {
            if shown.leaving.is_none() && (shown.due || (!shown.hovered && shown.until <= now)) {
                shown.leaving = Some(now);
            }
            match shown.leaving {
                Some(_) if !animated => false,
                Some(since) => now.duration_since(since) < Duration::from_secs_f64(motion::TOAST_OUT),
                None => true,
            }
        });
        let mut next: Option<Duration> = None;
        let mut sooner = |dur: Duration| next = Some(next.map_or(dur, |n: Duration| n.min(dur)));
        for shown in &self.shown {
            match shown.leaving {
                Some(since) => {
                    sooner(Duration::from_secs_f64(motion::TOAST_OUT).saturating_sub(now.duration_since(since)));
                }
                None => {
                    if !shown.hovered {
                        sooner(shown.until.saturating_duration_since(now));
                    }
                    // Still sliding in: keep frames coming until it settles.
                    if animated && now.duration_since(shown.appeared) < Duration::from_secs_f64(motion::TOAST_IN) {
                        sooner(ANIM_FRAME);
                    }
                }
            }
        }
        next
    }

    /// Begins toast `id`'s way out (its close button, or its action's).
    pub fn dismiss(&mut self, id: u64) {
        if let Some(shown) = self.shown.iter_mut().find(|shown| shown.id == id)
            && shown.leaving.is_none()
        {
            shown.leaving = Some(Instant::now());
        }
    }

    /// The action attached to toast `id`, if it has one.
    pub fn action_of(&self, id: u64) -> Option<ToastAction> {
        self.shown
            .iter()
            .find(|shown| shown.id == id)
            .and_then(|shown| shown.toast.action.as_ref().map(|(_, action)| action.clone()))
    }

    /// Whether any toast is showing or on its way out.
    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// The toasts over everything, newest nearest the corner. The root view layers this over
    /// the page; the buttons record their press on the app state.
    pub fn view(&self, tokens: &Tokens, scale: f32, animated: bool) -> El {
        let now = Instant::now();
        let mut stack = col()
            .key("toasts")
            .align(rune::Align::End)
            .gap(SPACE.sm)
            .padding(MARGIN);
        for shown in self.shown.iter().rev() {
            stack = stack.child(draw(shown, now, tokens, scale, animated));
        }
        // Anchored to the bottom-right by the root view's overlay alignment; the column
        // itself just stacks them.
        stack
    }
}

fn draw(shown: &Shown, now: Instant, tokens: &Tokens, scale: f32, animated: bool) -> El {
    let t = tokens;
    let (opacity, slide) = way(shown, now, animated);
    let (glyph, color) = icon(shown.toast.kind, t);

    let mut words = col().key("words").grow(1.0).shrink().gap(SPACE.xxs);
    if let Some(title) = &shown.toast.title {
        words = words.child(
            text(title.clone())
                .font(text_style::style("sm", scale))
                .color(t.ink),
        );
    }
    words = words.child(
        text(shown.toast.text.clone())
            .font(text_style::style("sm", scale))
            .color(t.ink_muted),
    );

    let id = shown.id;
    let icon_el = text(glyph)
        .key("icon")
        .font(text_style::icon_at(ICON * scale, true))
        .color(color);
    // The close button: a hoverable round target with the close glyph.
    let close = el()
        .key("close")
        .size(CLOSE, CLOSE)
        .radius(CLOSE / 2.)
        .center()
        .child(
            text("\u{e5cd}")
                .font(text_style::icon_at(ICON * scale, true))
                .color(t.ink_muted),
        )
        .on_press(move |s: &mut State| s.toast_close(id));

    let mut card = row()
        .key(format!("toast:{id}"))
        .role("status")
        .label(kind_label(shown.toast.kind))
        .w(WIDTH * scale)
        .padding(PAD)
        .gap(ICON_GAP)
        .radius(t.radius_lg)
        .fill(t.surface)
        .border(1.0, t.surface_border)
        .shadow(8.0, 24.0, t.surface_shadow)
        .on_hover_change(move |s: &mut State, hovered: bool, _tx| s.toast_hovered(id, hovered))
        .child(icon_el)
        .child(words);

    if let Some((label, _)) = &shown.toast.action {
        let action_id = id;
        card = card.child(
            el()
                .key("action")
                .h(BUTTON_H * scale)
                .px(SPACE.sm)
                .radius(BUTTON_H / 2.)
                .center()
                .fill(t.inset)
                .child(
                    text(label.clone())
                        .font(text_style::style("sm", scale))
                        .color(t.ink),
                )
                .on_press(move |s: &mut State| s.toast_press(action_id)),
        );
    }
    card = card.child(close);

    if animated {
        card = card.opacity(opacity).offset(slide, 0.0);
    }
    card
}

/// A toast's fade and slide at `now`: sliding in from the right as it arrives, back out as it
/// goes. With animations off it's fully there.
fn way(shown: &Shown, now: Instant, animated: bool) -> (f32, f32) {
    if !animated {
        return (1.0, 0.0);
    }
    if let Some(leaving) = shown.leaving {
        let since = now.duration_since(leaving).as_secs_f64();
        let t = motion::progress(0., since, 0., motion::TOAST_OUT);
        return (1.0 - t, motion::TOAST_SLIDE * t);
    }
    let elapsed = now.duration_since(shown.appeared).as_secs_f64();
    let t = motion::progress(0., elapsed, 0., motion::TOAST_IN);
    (t, motion::TOAST_SLIDE * (1.0 - t))
}

fn icon(kind: Kind, tokens: &Tokens) -> (&'static str, rune::Color) {
    match kind {
        Kind::Success => ("\u{f0be}", tokens.success),
        Kind::Error => ("\u{f8b6}", tokens.danger),
        Kind::Info => ("\u{e88e}", tokens.info),
    }
}

/// The kind's name, for the screen reader's status announcement.
fn kind_label(kind: Kind) -> String {
    match kind {
        Kind::Success => tr!("shell-toast-success"),
        Kind::Error => tr!("shell-toast-error"),
        Kind::Info => tr!("shell-toast-information"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{AFTER_HOVER, MAX_SHOWN, Toast, ToastAction, Toasts};

    fn at(secs: u64) -> Instant {
        Instant::now() + Duration::from_secs(secs)
    }

    #[test]
    fn a_toast_waits_for_its_time_then_goes() {
        let mut toasts = Toasts::default();
        let t0 = Instant::now();
        toasts.push_at(Toast::info("hi"), t0);
        assert!(toasts.tick_at(t0 + Duration::from_secs(4), true).is_some());
        assert_eq!(toasts.shown.len(), 1, "still up at 4 s");
        // Time's up: leaving, but kept while its way out runs.
        toasts.tick_at(t0 + Duration::from_secs(5), true);
        assert_eq!(toasts.shown.len(), 1);
        assert!(toasts.shown[0].leaving.is_some());
        // Way out over: gone.
        toasts.tick_at(t0 + Duration::from_secs(5) + Duration::from_secs(1), true);
        assert!(toasts.shown.is_empty());
    }

    #[test]
    fn without_animation_a_due_toast_goes_at_once() {
        let mut toasts = Toasts::default();
        let t0 = Instant::now();
        toasts.push_at(Toast::info("hi"), t0);
        toasts.tick_at(t0 + Duration::from_secs(9), false);
        assert!(toasts.shown.is_empty());
    }

    #[test]
    fn errors_stay_longer_than_notices() {
        let mut toasts = Toasts::default();
        let t0 = Instant::now();
        toasts.push_at(Toast::error("bad"), t0);
        toasts.tick_at(t0 + Duration::from_secs(7), true);
        assert_eq!(toasts.shown.len(), 1);
        assert!(toasts.shown[0].leaving.is_none());
    }

    #[test]
    fn the_oldest_makes_way_when_more_than_max_show() {
        let mut toasts = Toasts::default();
        let t0 = Instant::now();
        for index in 0..(MAX_SHOWN + 1) {
            toasts.push_at(Toast::info(format!("{index}")), t0);
        }
        toasts.tick_at(t0, true);
        assert!(toasts.shown[0].due || toasts.shown[0].leaving.is_some(), "the oldest is going");
        assert!(toasts.shown.iter().all(|shown| shown.toast.text != "0" || shown.leaving.is_some()));
    }

    #[test]
    fn hover_holds_a_toast_past_its_time() {
        let mut toasts = Toasts::default();
        let t0 = Instant::now();
        let id = toasts.next_id;
        toasts.push_at(Toast::info("hi"), t0);
        toasts.set_hovered(id, true);
        toasts.tick_at(t0 + Duration::from_secs(30), true);
        assert_eq!(toasts.shown.len(), 1, "held by the pointer");
        assert!(toasts.shown[0].leaving.is_none());
        toasts.set_hovered(id, false);
        // After leaving the pointer it gets AFTER_HOVER, not its original full span.
        assert!(toasts.shown[0].until <= Instant::now() + AFTER_HOVER);
    }

    #[test]
    fn an_action_rides_along() {
        let toast = Toast::info("update").action(
            "Download",
            ToastAction::OpenUrl("https://example.invalid".into()),
        );
        assert_eq!(
            toast.attached_action(),
            Some(&ToastAction::OpenUrl("https://example.invalid".into()))
        );
    }

    #[test]
    fn expiry_times_are_in_the_future() {
        // `at` is only here to keep Instant arithmetic honest in these tests.
        assert!(at(1) > Instant::now());
    }
}