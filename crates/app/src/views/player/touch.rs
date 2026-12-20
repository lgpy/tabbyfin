//! Touch on the video, on Android (docs/android.md, *Touch UI*). A tap shows or hides the
//! controls. A double tap on the left or right third skips back or forward, and each further tap
//! there in quick succession skips again. A drag seeks (sideways, with the seek bar and the
//! preview following), or sets the brightness (up and down on the left half) or the volume (on
//! the right half). With a mouse a click pauses and a double click goes fullscreen instead.
//!
//! While the player page is open the window is the player's: kept on, in landscape and with the
//! system bars hidden ([`Window`]).

use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use egui_material_icons::icons::{ICON_BRIGHTNESS_MEDIUM, ICON_VOLUME_OFF, ICON_VOLUME_UP};

use super::{PREVIEW_W, PlayerPage, TRACK_H, View, seek_icons};
use crate::playback::UiCommand;
use crate::theme::{self, over_video};
use crate::views::PageCx;
use crate::widgets::round_button;
use crate::widgets::text::timestamp;

/// Whether the player is driven by touch (`layout::touch`: Android, or a test that says so): the
/// video takes gestures rather than the mouse's clicks, and the controls are the phone's
/// (`phone.rs`).
pub(super) fn on(ctx: &egui::Context) -> bool {
    crate::layout::touch(ctx)
}

/// What the video senses: drags too, for touch.
pub(super) fn sense(ctx: &egui::Context) -> Sense {
    if on(ctx) {
        Sense::CLICK | Sense::DRAG
    } else {
        Sense::CLICK
    }
}

/// How long after a skip another tap on the same side skips again; its bubble shows that long.
const STREAK: f64 = 0.8;
/// How long from a side tap's release a second press on that side still counts as a double
/// tap. While the second finger is down the single tap waits, so a slower second tap still
/// skips rather than toggling the controls.
const DOUBLE_TAP: f64 = 0.35;
/// How long a finger may stay down and still count as a tap.
const TAP_HOLD: f64 = 0.8;
/// How far a finger moves before it stops being a tap and picks a drag kind (seek, volume or
/// brightness). Larger than egui's own click slop, so slightly moving taps still register.
const DECIDE: f32 = 12.;
/// The band at each edge kept for Android's system gestures (Back, Home and Recents, the
/// notification shade), on top of the display cutout's insets: a touch starting there never
/// becomes a player tap or drag.
const SYSTEM_EDGE: f32 = 30.;
/// The seconds a drag across the whole video seeks by.
const SEEK_ACROSS: f64 = 120.;
/// The share of the video's height a drag goes from silent to full (or dark to bright) in.
const LEVEL_ACROSS: f32 = 0.6;
/// The skip pill's size, and the level pill's size and its track's width.
const BUBBLE_W: f32 = 104.;
const BUBBLE_H: f32 = 40.;
const LEVEL_W: f32 = 220.;
const LEVEL_H: f32 = 44.;
const LEVEL_TRACK_W: f32 = 120.;

/// The touch gestures' state.
#[derive(Default)]
pub(super) struct Touch {
    /// A side tap waiting to see whether a second tap makes it a skip.
    pending_tap: Option<PendingTap>,
    /// The skips in a row on one side.
    streak: Option<Streak>,
    /// The finger down on the video: where it went down, where it is, and when it went down.
    press: Option<Press>,
    drag: Option<Drag>,
    /// The window while the page is open (Android).
    _window: Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Back,
    Forward,
}

#[derive(Clone, Copy)]
struct PendingTap {
    side: Side,
    at: f64,
    /// Whether the controls were showing before the tap: a lone tap toggles them from here.
    controls_before: bool,
}

struct Streak {
    side: Side,
    /// When the last tap skipped.
    last: f64,
    /// How many skips: the bubble shows their total.
    skips: u32,
    /// Where the tap that skipped was, for the feedback pill.
    at: Pos2,
}

#[derive(Clone, Copy)]
struct Press {
    origin: Pos2,
    last: Pos2,
    at: f64,
}

/// What a finished tap did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TapOutcome {
    /// Show or hide the controls.
    Controls(bool),
    /// Skip `side` by `skips` steps.
    Skip { side: Side, skips: u32 },
}

enum Drag {
    /// Seeking from `from`: [`PlayerPage::scrub`] holds where to, so the seek bar follows.
    Seek { from: Duration, duration: Duration },
    /// The volume in percent, from `from`; `value` is what was last asked for.
    Volume { from: f64, value: f64 },
    /// The brightness from 0 to 1.
    Brightness { from: f32, value: f32 },
    /// A drag that does nothing (seeking with no duration known, or from the bars).
    Ignored,
}

impl Touch {
    /// A tap released at `now` after a finger went down at `press.at`. A second press on the
    /// same side within [`DOUBLE_TAP`] of the first tap's release skips; a single side tap
    /// waits for its window before toggling the controls; a middle tap toggles them at once.
    fn on_tap(&mut self, side: Option<Side>, press: Press, now: f64, controls_visible: bool) -> Option<TapOutcome> {
        let double = side.is_some()
            && self
                .pending_tap
                .is_some_and(|pending| Some(pending.side) == side && press.at - pending.at <= DOUBLE_TAP);
        if double {
            let side = side.expect("a double tap has a side");
            self.pending_tap = None;
            self.streak = Some(Streak {
                side,
                last: now,
                skips: 1,
                at: press.origin,
            });
            return Some(TapOutcome::Skip { side, skips: 1 });
        }
        let Some(side) = side else {
            self.pending_tap = None;
            self.streak = None;
            return Some(TapOutcome::Controls(!controls_visible));
        };
        if let Some(pending) = self.pending_tap.take() {
            let visible = !pending.controls_before;
            self.streak = None;
            self.pending_tap = Some(PendingTap {
                side,
                at: now,
                controls_before: visible,
            });
            return Some(TapOutcome::Controls(visible));
        }
        let streaking = self
            .streak
            .as_ref()
            .is_some_and(|streak| now - streak.last < STREAK && streak.side == side);
        if streaking {
            let streak = self.streak.as_mut().expect("a streak");
            streak.last = now;
            streak.skips += 1;
            streak.at = press.origin;
            return Some(TapOutcome::Skip {
                side,
                skips: streak.skips,
            });
        }
        self.streak = None;
        self.pending_tap = Some(PendingTap {
            side,
            at: now,
            controls_before: controls_visible,
        });
        None
    }
}

impl PlayerPage {
    /// The video's taps and drags. `bars` are the controls' bars while they show, which keep
    /// their own taps and drags.
    pub(super) fn touch_input(
        &mut self,
        response: &Response,
        ui: &Ui,
        view: &View,
        cx: &mut PageCx,
        bars: Option<[Rect; 2]>,
    ) {
        let now = ui.input(|input| input.time);
        let (pressed, released, down, origin, interact, press_start) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.any_pressed(),
                pointer.any_released(),
                pointer.any_down(),
                pointer.press_origin(),
                pointer.interact_pos(),
                pointer.press_start_time(),
            )
        });
        let over_bars = |pos: egui::Pos2| bars.is_some_and(|bars| bars.iter().any(|bar| bar.contains(pos)));
        let window = ui.ctx().viewport_rect();
        let content = ui.ctx().content_rect();
        let in_edge = |pos: Pos2| in_system_edge(pos, window, content);
        let rect = response.rect;

        // A touch that starts on the video becomes ours (not one on a bar, button or prompt).
        if pressed
            && response.is_pointer_button_down_on()
            && let Some(origin) = origin.or(interact)
        {
            let reserved = over_bars(origin) || in_edge(origin);
            self.touch.press = Some(Press {
                origin,
                last: origin,
                at: press_start.unwrap_or(now),
            });
            self.touch.drag = if reserved { Some(Drag::Ignored) } else { None };
        }
        if let Some(press) = &mut self.touch.press
            && let Some(pos) = interact
        {
            press.last = pos;
        }

        let mut seeking_began = false;
        if let Some(press) = self.touch.press {
            let moved = press.last - press.origin;
            if self.touch.drag.is_none() && moved.length() >= DECIDE {
                self.touch.pending_tap = None;
                self.touch.streak = None;
                let drag = decide(rect, press.origin, moved, view);
                seeking_began = matches!(drag, Drag::Seek { .. });
                self.touch.drag = Some(drag);
            }
            if let Some(drag) = &mut self.touch.drag {
                match drag {
                    Drag::Seek { from, duration } => {
                        let by = f64::from(moved.x / rect.width()) * SEEK_ACROSS;
                        let to = (from.as_secs_f64() + by).clamp(0., duration.as_secs_f64());
                        self.scrub = Some(Duration::from_secs_f64(to));
                    }
                    Drag::Volume { from, value } => {
                        let to = (*from + f64::from(-moved.y / (rect.height() * LEVEL_ACROSS)) * 100.)
                            .clamp(0., 100.)
                            .round();
                        if to != *value {
                            *value = to;
                            cx.services.control(UiCommand::SetVolume(to));
                        }
                    }
                    Drag::Brightness { from, value } => {
                        let to = (*from - moved.y / (rect.height() * LEVEL_ACROSS)).clamp(0.01, 1.);
                        if (to - *value).abs() >= 0.005 {
                            *value = to;
                            set_brightness(to);
                        }
                    }
                    Drag::Ignored => {}
                }
            }
        }
        // The seek bar shows while a drag seeks.
        if seeking_began {
            self.show_controls();
        }
        if released {
            if let Some(press) = self.touch.press.take() {
                match self.touch.drag.take() {
                    Some(Drag::Seek { .. }) => {
                        if let Some(time) = self.scrub.take() {
                            cx.services.control(UiCommand::SeekTo(time));
                        }
                        self.show_controls();
                    }
                    Some(Drag::Volume { value, .. }) => cx.services.control(UiCommand::SetVolume(value)),
                    Some(Drag::Brightness { .. }) | Some(Drag::Ignored) => {}
                    None if now - press.at <= TAP_HOLD => {
                        let side = side_of(rect, press.origin);
                        self.tap(side, press, now, cx);
                    }
                    None => {}
                }
            } else if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && !over_bars(pos)
                && !in_edge(pos)
            {
                // A tap that went down and up between two frames wasn't tracked as a press:
                // egui's own click still saw it.
                let press = Press {
                    origin: pos,
                    last: pos,
                    at: now,
                };
                let side = side_of(rect, pos);
                self.tap(side, press, now, cx);
            }
        }
        // Android took the touch away for a system gesture: drop the drag without applying it.
        if self.touch.press.is_some() && !down && !released {
            self.touch.press = None;
            self.touch.drag = None;
            self.scrub = None;
        }
        // A side tap that didn't become a double tap toggles the controls once its window
        // passes, unless a second finger is down waiting to see whether it skips.
        if self.touch.press.is_none()
            && let Some(pending) = self.touch.pending_tap
            && now - pending.at >= DOUBLE_TAP
        {
            self.touch.pending_tap = None;
            self.set_controls(!pending.controls_before);
            ui.ctx().request_repaint();
        }
        if self.touch.press.is_none()
            && let Some(pending) = self.touch.pending_tap
        {
            let wait = (pending.at + DOUBLE_TAP - now).max(0.);
            ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
        }
    }

    /// Finishes a tap by its outcome.
    fn tap(&mut self, side: Option<Side>, press: Press, now: f64, cx: &mut PageCx) {
        if let Some(outcome) = self.touch.on_tap(side, press, now, self.controls_visible) {
            match outcome {
                TapOutcome::Controls(visible) => self.set_controls(visible),
                TapOutcome::Skip { side, .. } => skip(cx, side),
            }
        }
    }

    /// Forgets a tap that was waiting to see whether it was a double tap (a button took over).
    pub(super) fn forget_tap(&mut self) {
        self.touch.pending_tap = None;
    }

    /// Shows the controls, or hides them now.
    fn set_controls(&mut self, visible: bool) {
        if visible {
            self.show_controls();
        } else {
            self.controls_visible = false;
        }
    }

    /// What the gestures show over the video: the skip bubble, the seek time with its preview,
    /// or the volume or brightness.
    pub(super) fn touch_feedback(&mut self, ui: &Ui, rect: Rect, view: &View) {
        let now = ui.input(|input| input.time);
        if let Some(streak) = &self.touch.streak {
            let age = now - streak.last;
            if age < STREAK {
                skip_bubble(ui, rect, streak, age, view.seek_step);
                ui.ctx().request_repaint();
            } else {
                self.touch.streak = None;
            }
        }
        match &self.touch.drag {
            Some(Drag::Seek { from, .. }) => {
                let to = self.scrub.unwrap_or(view.position);
                let preview = self.trickplay.as_mut().and_then(|trickplay| {
                    let aspect = trickplay.aspect_ratio();
                    trickplay.thumbnail(to).map(|texture| (texture.id(), aspect))
                });
                seek_label(ui, rect, *from, to, preview);
            }
            Some(Drag::Volume { value, .. }) => {
                let icon = if *value == 0. { ICON_VOLUME_OFF } else { ICON_VOLUME_UP };
                level(ui, rect, icon, (*value / 100.) as f32);
            }
            Some(Drag::Brightness { value, .. }) => level(ui, rect, ICON_BRIGHTNESS_MEDIUM, *value),
            _ => {}
        }
    }
}

/// Whether `pos` is in one of the bands Android keeps for its own edge gestures: the system
/// gesture strip at each edge, grown to the display cutout's (or system bar's) inset where that
/// is wider.
fn in_system_edge(pos: Pos2, window: Rect, content: Rect) -> bool {
    let left = (content.left() - window.left()).max(SYSTEM_EDGE);
    let right = (window.right() - content.right()).max(SYSTEM_EDGE);
    let top = (content.top() - window.top()).max(SYSTEM_EDGE);
    let bottom = (window.bottom() - content.bottom()).max(SYSTEM_EDGE);
    pos.x < window.left() + left
        || pos.x > window.right() - right
        || pos.y < window.top() + top
        || pos.y > window.bottom() - bottom
}

/// The side a tap at `pos` skips to: the left or right third, or `None` in the middle.
fn side_of(rect: Rect, pos: egui::Pos2) -> Option<Side> {
    let third = rect.width() / 3.;
    if pos.x < rect.left() + third {
        Some(Side::Back)
    } else if pos.x > rect.right() - third {
        Some(Side::Forward)
    } else {
        None
    }
}

fn skip(cx: &mut PageCx, side: Side) {
    let step = cx.services.playback.seek_step();
    let by = match side {
        Side::Back => -step,
        Side::Forward => step,
    };
    cx.services.control(UiCommand::SeekBy(by));
}

/// A drag's kind, once it has moved far enough: sideways seeks, up and down sets the brightness
/// on the left half and the volume on the right.
fn decide(rect: Rect, origin: egui::Pos2, moved: Vec2, view: &View) -> Drag {
    if moved.x.abs() > moved.y.abs() {
        return match view.duration.filter(|duration| !duration.is_zero()) {
            Some(duration) => Drag::Seek {
                from: view.position,
                duration,
            },
            None => Drag::Ignored,
        };
    }
    if origin.x < rect.center().x {
        let from = brightness();
        Drag::Brightness { from, value: from }
    } else {
        Drag::Volume {
            from: view.volume,
            value: view.volume,
        }
    }
}

/// The small pill where the skipping tap landed: the seek icon over the seconds skipped,
/// fading out.
fn skip_bubble(ui: &Ui, rect: Rect, streak: &Streak, age: f64, step: f64) {
    let (back, forward) = seek_icons(step);
    let (icon, sign) = match streak.side {
        Side::Back => (back, "−"),
        Side::Forward => (forward, "+"),
    };
    // Full until the last quarter of its time, then fading.
    let fade = ((STREAK - age) / (STREAK * 0.25)).clamp(0., 1.) as f32;
    let center = pos2(
        streak.at.x.clamp(
            rect.left() + BUBBLE_W / 2. + 8.,
            (rect.right() - BUBBLE_W / 2. - 8.).max(rect.left() + BUBBLE_W / 2. + 8.),
        ),
        streak.at.y.clamp(
            rect.top() + BUBBLE_H / 2. + 8.,
            (rect.bottom() - BUBBLE_H / 2. - 8.).max(rect.top() + BUBBLE_H / 2. + 8.),
        ),
    );
    let pill = Rect::from_center_size(center, vec2(BUBBLE_W, BUBBLE_H));
    let painter = ui.painter();
    painter.rect_filled(
        pill,
        CornerRadius::same((BUBBLE_H / 2.) as u8),
        over_video::SURFACE_SUBTLE.gamma_multiply(fade),
    );
    let ink = over_video::FOREGROUND.gamma_multiply(fade);
    round_button::glyph(ui, pos2(pill.left() + 24., center.y), icon, 22., ink);
    let seconds = f64::from(streak.skips) * step;
    painter.text(
        pos2(pill.left() + 46., center.y),
        Align2::LEFT_CENTER,
        format!("{sign}{seconds:.0} s"),
        theme::text::font(ui, "sm"),
        ink,
    );
}

/// The time a seek drag goes to, and by how much, in the middle: under the preview when the
/// server has one.
fn seek_label(ui: &Ui, rect: Rect, from: Duration, to: Duration, preview: Option<(egui::TextureId, f32)>) {
    let painter = ui.painter();
    let time = painter.layout_no_wrap(timestamp(to), theme::text::font(ui, "xl"), over_video::FOREGROUND);
    let by = to.as_secs_f64() - from.as_secs_f64();
    let sign = if by < 0. { "−" } else { "+" };
    let delta = painter.layout_no_wrap(
        format!("{sign}{}", timestamp(Duration::from_secs_f64(by.abs()))),
        theme::text::font(ui, "sm"),
        over_video::MUTED_FOREGROUND,
    );
    let pad = vec2(16., 8.);
    let size = vec2(time.size().x.max(delta.size().x), time.size().y + 2. + delta.size().y) + pad * 2.;
    let label = Rect::from_center_size(rect.center(), size);
    if let Some((texture, aspect)) = preview {
        let image = Rect::from_min_size(
            pos2(rect.center().x - PREVIEW_W / 2., label.top() - 8. - PREVIEW_W / aspect),
            vec2(PREVIEW_W, PREVIEW_W / aspect),
        );
        painter.image(
            texture,
            image,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    painter.rect_filled(label, CornerRadius::same(12), over_video::SURFACE);
    let top = label.top() + pad.y;
    painter.galley(
        pos2(label.center().x - time.size().x / 2., top),
        time.clone(),
        over_video::FOREGROUND,
    );
    painter.galley(
        pos2(label.center().x - delta.size().x / 2., top + time.size().y + 2.),
        delta,
        over_video::MUTED_FOREGROUND,
    );
}

/// The volume or brightness while a drag sets it: a pill at the top middle with the icon, a
/// bar and the percentage.
fn level(ui: &Ui, rect: Rect, icon: egui_material_icons::MaterialIcon, fraction: f32) {
    let fraction = fraction.clamp(0., 1.);
    let pill = Rect::from_center_size(pos2(rect.center().x, rect.top() + 72.), vec2(LEVEL_W, LEVEL_H));
    let painter = ui.painter();
    painter.rect_filled(pill, CornerRadius::same((LEVEL_H / 2.) as u8), over_video::SURFACE);
    round_button::glyph(
        ui,
        pos2(pill.left() + 28., pill.center().y),
        icon,
        22.,
        over_video::FOREGROUND,
    );
    let track = Rect::from_center_size(
        pos2(pill.left() + 52. + LEVEL_TRACK_W / 2., pill.center().y),
        vec2(LEVEL_TRACK_W, TRACK_H),
    );
    let radius = CornerRadius::same(TRACK_H as u8 / 2);
    painter.rect_filled(track, radius, over_video::SEEK_TRACK);
    let filled = Rect::from_min_max(track.min, pos2(track.left() + track.width() * fraction, track.bottom()));
    painter.rect_filled(filled, radius, over_video::BRAND);
    painter.text(
        pos2(pill.right() - 18., pill.center().y),
        Align2::RIGHT_CENTER,
        format!("{:.0}", fraction * 100.),
        theme::text::font(ui, "sm"),
        over_video::FOREGROUND,
    );
}

/// The screen's brightness, from 0 to 1.
fn brightness() -> f32 {
    #[cfg(target_os = "android")]
    if let Some(value) = player::android::brightness() {
        return value;
    }
    0.5
}

fn set_brightness(value: f32) {
    #[cfg(target_os = "android")]
    player::android::set_brightness(value);
    #[cfg(not(target_os = "android"))]
    let _ = value;
}

/// The window while the player page is open, from its first item to its last (Android): kept
/// on, landscape and full screen, then put back, with the system's brightness, when the page
/// closes. Nothing elsewhere.
struct Window;

impl Default for Window {
    fn default() -> Self {
        #[cfg(target_os = "android")]
        player::android::watching(true);
        Window
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        player::android::watching(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_edge_bands_keep_android_gestures() {
        let window = Rect::from_min_size(pos2(0., 0.), vec2(820., 369.));
        // A phone's left cutout inset (40) widens the left band past the 30-point gesture band.
        let content = Rect::from_min_max(pos2(40., 0.), pos2(820., 369.));
        assert!(in_system_edge(pos2(10., 180.), window, content), "left cutout edge");
        assert!(in_system_edge(pos2(39., 180.), window, content), "left cutout edge");
        assert!(!in_system_edge(pos2(41., 180.), window, content), "inside the picture");
        assert!(in_system_edge(pos2(805., 180.), window, content), "right edge");
        assert!(!in_system_edge(pos2(789., 180.), window, content), "inside the right");
        assert!(in_system_edge(pos2(400., 10.), window, content), "top edge");
        assert!(!in_system_edge(pos2(400., 31.), window, content), "under the top band");
        assert!(in_system_edge(pos2(400., 350.), window, content), "bottom edge");
        assert!(
            !in_system_edge(pos2(400., 330.), window, content),
            "above the bottom band"
        );
    }

    #[test]
    fn a_tap_skips_from_the_outer_thirds_only() {
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(900., 400.));
        assert_eq!(side_of(rect, pos2(10., 200.)), Some(Side::Back));
        assert_eq!(side_of(rect, pos2(299., 200.)), Some(Side::Back));
        assert_eq!(side_of(rect, pos2(450., 200.)), None);
        assert_eq!(side_of(rect, pos2(601., 200.)), Some(Side::Forward));
    }

    fn press_at(at: f64) -> Press {
        let origin = pos2(100., 150.);
        Press {
            origin,
            last: origin,
            at,
        }
    }

    #[test]
    fn a_second_tap_on_the_same_side_skips_even_after_a_slower_release() {
        let mut touch = Touch::default();
        // First tap released at 1.0: it waits.
        assert_eq!(touch.on_tap(Some(Side::Back), press_at(1.0), 1.0, false), None);
        // The next press comes 0.3 s later and is held longer than the window: it still skips.
        let skip = touch.on_tap(Some(Side::Back), press_at(1.3), 1.5, false);
        assert_eq!(
            skip,
            Some(TapOutcome::Skip {
                side: Side::Back,
                skips: 1
            })
        );
        // A third tap in the streak skips again and counts both.
        let skip = touch.on_tap(Some(Side::Back), press_at(1.7), 1.72, false);
        assert_eq!(
            skip,
            Some(TapOutcome::Skip {
                side: Side::Back,
                skips: 2
            })
        );
    }

    #[test]
    fn a_late_second_tap_toggles_the_controls_instead_of_skipping() {
        let mut touch = Touch::default();
        assert_eq!(touch.on_tap(Some(Side::Forward), press_at(1.0), 1.0, false), None);
        let outcome = touch.on_tap(Some(Side::Forward), press_at(1.5), 1.55, false);
        assert_eq!(outcome, Some(TapOutcome::Controls(true)));
    }

    #[test]
    fn a_tap_in_the_middle_toggles_the_controls_at_once() {
        let mut touch = Touch::default();
        assert_eq!(
            touch.on_tap(None, press_at(1.0), 1.05, true),
            Some(TapOutcome::Controls(false))
        );
    }
}
