//! Touch on the video, on Android (docs/android.md, *Touch UI*). A tap shows or hides the
//! controls. A double tap on the left or right third skips back or forward, and each further tap
//! there in quick succession skips again. A drag seeks (sideways, with the seek bar and the
//! preview following), or sets the brightness (up and down on the left half) or the volume (on
//! the right half). With a mouse a click pauses and a double click goes fullscreen instead.
//!
//! While the player page is open the window is the player's: kept on, in landscape and with the
//! system bars hidden ([`Window`]).
//!
//! The egui version read egui's response (clicked, dragged, press origin) each frame; Rune's
//! handlers report taps as any-press events and drags as [`rune::Drag`]s, so the classification
//! here runs from those instead: [`Touch::tap`] for a tap at a point and time, [`Touch::drag`]
//! for a drag's phases. The pure decisions (`side_of`, `decide`) are the old ones, tested below.

use std::time::{Duration, Instant};

use rune::{Drag, Phase};

use super::{PREVIEW_W, PlayerPage, View};
use crate::playback::UiCommand;
use crate::services::Services;
use crate::theme::over_video;
use crate::widgets::round_button;
use crate::widgets::text::timestamp;

/// Material Symbols glyphs (filled set).
const GLYPH_BRIGHTNESS: &str = "\u{e1ae}";
const GLYPH_FAST_FORWARD: &str = "\u{e01f}";
const GLYPH_FAST_REWIND: &str = "\u{e020}";
const GLYPH_VOLUME_OFF: &str = "\u{e04f}";
const GLYPH_VOLUME_UP: &str = "\u{e050}";

/// How long after a skip another tap on the same side skips again; its bubble shows that long.
const STREAK: Duration = Duration::from_millis(800);
/// How long after a tap a second tap counts as its double (the usual double-tap interval).
const DOUBLE_TAP: Duration = Duration::from_millis(300);
/// How far a finger moves before its drag picks a kind (seek, volume or brightness).
const DECIDE: f32 = 12.;
/// The seconds a drag across the whole video seeks by.
const SEEK_ACROSS: f64 = 120.;
/// The share of the video's height a drag goes from silent to full (or dark to bright) in.
const LEVEL_ACROSS: f32 = 0.6;
/// The skip bubble's diameter, and the level pill's size and its track's width.
const BUBBLE: f32 = 88.;
const LEVEL_W: f32 = 220.;
const LEVEL_H: f32 = 44.;
const LEVEL_TRACK_W: f32 = 120.;

/// The touch gestures' state.
#[derive(Default)]
pub(super) struct Touch {
    /// The last tap's time and place, for telling a double tap from two singles.
    last_tap: Option<(Instant, f32, f32)>,
    /// Whether the controls showed before the last tap, which a double tap puts back.
    controls_before_tap: bool,
    /// The skips in a row on one side.
    streak: Option<Streak>,
    drag: Option<DragKind>,
    /// The window while the page is open (Android).
    _window: Window,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Back,
    Forward,
}

struct Streak {
    side: Side,
    /// When the last tap skipped.
    last: Instant,
    /// How many skips: the bubble shows their total.
    skips: u32,
}

enum DragKind {
    /// The finger hasn't moved far enough to tell.
    Undecided,
    /// Seeking from `from`: [`PlayerPage::scrub`] holds where to, so the seek bar follows.
    Seek { from: Duration, duration: Duration },
    /// The volume in percent, from `from`; `value` is what was last asked for.
    Volume { from: f64, value: f64 },
    /// The brightness from 0 to 1.
    Brightness { from: f32, value: f32 },
    /// A drag that does nothing (seeking with no duration known, or from the bars).
    Ignored,
}

/// The `[left, top, width, height]` of the video a gesture is on, in window points.
pub(super) type Rect = [f32; 4];

impl PlayerPage {
    /// A tap at (`x`, `y`) in the video `rect`, at `now`: the streak logic of the old
    /// `touch_input`. A second tap within the double-tap interval (and a few points of
    /// the first) is the double the old response reported; the tap's own double-ness is
    /// tracked here from the last tap.
    pub(super) fn touch_tap(
        &mut self,
        services: &mut Services,
        rect: Rect,
        x: f32,
        y: f32,
        now: Instant,
        seek_step: f64,
    ) {
        let double = self.touch.last_tap.is_some_and(|(last, lx, ly)| {
            now.duration_since(last) < DOUBLE_TAP && (x - lx).abs() < 24. && (y - ly).abs() < 24.
        });
        self.touch.last_tap = Some((now, x, y));
        let side = side_of(rect, x, y);
        let streaking = self
            .touch
            .streak
            .as_ref()
            .is_some_and(|streak| now.duration_since(streak.last) < STREAK && Some(streak.side) == side);
        if streaking && let (Some(streak), Some(side)) = (&mut self.touch.streak, side) {
            streak.last = now;
            streak.skips += 1;
            skip(services, side, seek_step);
        } else if double {
            // The first tap showed or hid the controls; a skip leaves them as they were.
            self.set_touch_controls(self.touch.controls_before_tap);
            if let Some(side) = side {
                self.touch.streak = Some(Streak {
                    side,
                    last: now,
                    skips: 1,
                });
                skip(services, side, seek_step);
            }
        } else {
            self.touch.streak = None;
            self.touch.controls_before_tap = self.controls_visible;
            self.set_touch_controls(!self.controls_visible);
        }
    }

    /// A drag phase on the video: decide its kind once it has moved far enough, then seek,
    /// set the volume or the brightness as it moves, and seek (or set the volume once more)
    /// when it ends. `view_position`, `view_duration` and `view_volume` are the session values
    /// the view captured for this frame.
    pub(super) fn touch_drag(
        &mut self,
        services: &mut Services,
        rect: Rect,
        drag: &Drag,
        view_position: Duration,
        view_duration: Option<Duration>,
        view_volume: f64,
    ) {
        match drag.phase {
            Phase::Down => {
                self.touch.drag = Some(DragKind::Undecided);
            }
            Phase::Move => {
                let moved = (drag.x - drag.start_x, drag.y - drag.start_y);
                let mut seeking_began = false;
                {
                    let Some(kind) = &mut self.touch.drag else { return };
                    if matches!(kind, DragKind::Undecided) && (moved.0 * moved.0 + moved.1 * moved.1).sqrt() >= DECIDE {
                        *kind = decide(rect, drag.start_x, moved, view_position, view_duration, view_volume);
                        seeking_began = matches!(kind, DragKind::Seek { .. });
                    }
                    match kind {
                        DragKind::Seek { from, duration } => {
                            let by = f64::from(moved.0 / rect[2].max(1.)) * SEEK_ACROSS;
                            let to = (from.as_secs_f64() + by).clamp(0., duration.as_secs_f64());
                            self.scrub = Some(Duration::from_secs_f64(to.max(0.)));
                        }
                        DragKind::Volume { from, value } => {
                            let to = (*from + f64::from(-moved.1 / (rect[3].max(1.) * LEVEL_ACROSS)) * 100.)
                                .clamp(0., 100.)
                                .round();
                            if to != *value {
                                *value = to;
                                services.control(UiCommand::SetVolume(to));
                            }
                        }
                        DragKind::Brightness { from, value } => {
                            let to = (*from - moved.1 / (rect[3].max(1.) * LEVEL_ACROSS)).clamp(0.01, 1.);
                            if (to - *value).abs() >= 0.005 {
                                *value = to;
                                set_brightness(to);
                            }
                        }
                        DragKind::Undecided | DragKind::Ignored => {}
                    }
                }
                if seeking_began {
                    self.show_controls();
                }
            }
            Phase::Up => match self.touch.drag.take() {
                Some(DragKind::Seek { .. }) => {
                    if let Some(time) = self.scrub.take() {
                        services.control(UiCommand::SeekTo(time));
                    }
                    self.show_controls();
                }
                Some(DragKind::Volume { value, .. }) => services.control(UiCommand::SetVolume(value)),
                _ => {}
            },
        }
    }

    /// Drops the skip streak once its bubble's time is up (from poll: the view only reads).
    pub(super) fn expire_streak(&mut self) {
        if self
            .touch
            .streak
            .as_ref()
            .is_some_and(|streak| Instant::now().duration_since(streak.last) >= STREAK)
        {
            self.touch.streak = None;
        }
    }

    /// Shows the controls, or hides them now.
    fn set_touch_controls(&mut self, visible: bool) {
        if visible {
            self.show_controls();
        } else {
            self.controls_visible = false;
        }
    }

    /// What the gestures show over the video: the skip bubble, the seek time with its preview,
    /// or the volume or brightness, in the window `rect`.
    pub(super) fn touch_feedback(&self, view: &View, rect: Rect, scale: f32) -> rune::El {
        let mut frame = rune::el().key("touch-feedback");
        let now = Instant::now();
        if let Some(streak) = &self.touch.streak {
            let age = now.duration_since(streak.last);
            if age < STREAK {
                frame = frame.child(skip_bubble(rect, streak, age, view.seek_step, scale));
            }
        }
        match &self.touch.drag {
            Some(DragKind::Seek { from, .. }) => {
                let to = self.scrub.unwrap_or(view.position);
                let preview = self
                    .trickplay
                    .borrow_mut()
                    .as_mut()
                    .and_then(|trickplay| trickplay.thumbnail(to).map(|image| (image, trickplay.aspect_ratio())));
                frame = frame.child(seek_label(rect, *from, to, preview, scale));
            }
            Some(DragKind::Volume { value, .. }) => {
                let icon = if *value == 0. {
                    GLYPH_VOLUME_OFF
                } else {
                    GLYPH_VOLUME_UP
                };
                frame = frame.child(level(rect, icon, (*value / 100.) as f32, scale));
            }
            Some(DragKind::Brightness { value, .. }) => {
                frame = frame.child(level(rect, GLYPH_BRIGHTNESS, *value, scale));
            }
            _ => {}
        }
        frame
    }
}

/// The side a tap at (`x`, `y`) skips to: the left or right third, or `None` in the middle.
fn side_of(rect: Rect, x: f32, _y: f32) -> Option<Side> {
    let third = rect[2] / 3.;
    if x < rect[0] + third {
        Some(Side::Back)
    } else if x > rect[0] + rect[2] - third {
        Some(Side::Forward)
    } else {
        None
    }
}

fn skip(services: &mut Services, side: Side, seek_step: f64) {
    let by = match side {
        Side::Back => -seek_step,
        Side::Forward => seek_step,
    };
    services.control(UiCommand::SeekBy(by));
}

/// A drag's kind, once it has moved far enough: sideways seeks, up and down sets the brightness
/// on the left half and the volume on the right. `moved` is the travel from the press.
fn decide(
    rect: Rect,
    start_x: f32,
    moved: (f32, f32),
    position: Duration,
    duration: Option<Duration>,
    volume: f64,
) -> DragKind {
    if moved.0.abs() > moved.1.abs() {
        return match duration.filter(|duration| !duration.is_zero()) {
            Some(duration) => DragKind::Seek {
                from: position,
                duration,
            },
            None => DragKind::Ignored,
        };
    }
    if start_x < rect[0] + rect[2] / 2. {
        let from = brightness();
        DragKind::Brightness { from, value: from }
    } else {
        DragKind::Volume {
            from: volume,
            value: volume,
        }
    }
}

/// The round bubble on the skipping side: the arrows over the seconds skipped, fading out.
fn skip_bubble(rect: Rect, streak: &Streak, age: Duration, step: f64, scale: f32) -> rune::El {
    use crate::theme::text as text_style;
    use rune::{el, text};
    let fade = ((STREAK - age).as_secs_f32() / (STREAK.as_secs_f32() * 0.25)).clamp(0., 1.);
    let (x, icon, sign) = match streak.side {
        Side::Back => (rect[0] + rect[2] / 6., GLYPH_FAST_REWIND, "-"),
        Side::Forward => (rect[0] + rect[2] * 5. / 6., GLYPH_FAST_FORWARD, "+"),
    };
    let seconds = f64::from(streak.skips) * step;
    el().key("touch-skip-bubble")
        .absolute(x - BUBBLE / 2., rect[1] + rect[3] / 2. - BUBBLE / 2.)
        .size(BUBBLE, BUBBLE)
        .radius(BUBBLE / 2.)
        .fill(over_video::SURFACE_SUBTLE.alpha(over_video::SURFACE_SUBTLE.a * fade))
        .child(
            rune::col()
                .key("touch-skip-bubble-col")
                .w_full()
                .h_full()
                .center()
                .gap(2.)
                .child(round_button::glyph(icon, 28., over_video::FOREGROUND, true))
                .child(
                    text(format!("{sign}{seconds:.0} s"))
                        .key("touch-skip-bubble-text")
                        .font(text_style::style("sm", scale))
                        .color(over_video::FOREGROUND),
                ),
        )
}

/// The time a seek drag goes to, and by how much, in the middle: under the preview when the
/// server has one.
fn seek_label(rect: Rect, from: Duration, to: Duration, preview: Option<(rune::Image, f32)>, scale: f32) -> rune::El {
    use crate::theme::text as text_style;
    use rune::{SurfaceFit, col, el, text};
    let by = to.as_secs_f64() - from.as_secs_f64();
    let sign = if by < 0. { "-" } else { "+" };
    let words = col()
        .key("touch-seek-label")
        .center()
        .gap(2.)
        .child(
            text(timestamp(to))
                .key("touch-seek-to")
                .font(text_style::style("xl", scale))
                .color(over_video::FOREGROUND),
        )
        .child(
            text(format!("{sign}{}", timestamp(Duration::from_secs_f64(by.abs()))))
                .key("touch-seek-by")
                .font(text_style::style("sm", scale))
                .color(over_video::MUTED_FOREGROUND),
        );
    let pad_x = 16.;
    let label = el()
        .key("touch-seek-box")
        .radius(12.)
        .fill(over_video::SURFACE)
        .px(pad_x)
        .py(8.)
        .child(words);
    let mut column = col().key("touch-seek-column").center().gap(8.);
    if let Some((image, aspect)) = preview {
        let h = PREVIEW_W / aspect.max(0.1);
        column = column.child(
            el().key("touch-seek-preview")
                .size(PREVIEW_W, h)
                .radius(4.)
                .clip_rounded(4.)
                .pixels_fit(image.pixels(), SurfaceFit::Fill),
        );
    }
    column = column.child(label);
    el().key("touch-seek")
        .absolute(rect[0], rect[1])
        .size(rect[2], rect[3])
        .center()
        .child(column)
}

/// The volume or brightness while a drag sets it: a pill at the top middle with the icon, a
/// bar and the percentage.
fn level(rect: Rect, icon: &str, fraction: f32, scale: f32) -> rune::El {
    use crate::theme::text as text_style;
    use crate::widgets::progress;
    use rune::{el, row, text};
    let fraction = fraction.clamp(0., 1.);
    let pill = row()
        .key("touch-level")
        .w(LEVEL_W)
        .h(LEVEL_H)
        .radius(LEVEL_H / 2.)
        .fill(over_video::SURFACE)
        .px(10.)
        .gap(12.)
        .center_y()
        .child(round_button::glyph(icon, 22., over_video::FOREGROUND, true))
        .child(
            el().key("touch-level-track")
                .w(LEVEL_TRACK_W)
                .h(super::TRACK_H)
                .child(progress::bar(
                    fraction,
                    over_video::SEEK_TRACK,
                    over_video::BRAND,
                    super::TRACK_H,
                )),
        )
        .child(
            text(format!("{:.0}", fraction * 100.))
                .key("touch-level-value")
                .font(text_style::style("sm", scale))
                .color(over_video::FOREGROUND),
        );
    rune::col()
        .key("touch-level-anchor")
        .absolute(rect[0], rect[1] + 72. - LEVEL_H / 2.)
        .w(rect[2])
        .align(rune::Align::Center)
        .child(pill)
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
    use super::{DragKind, Rect, Side, decide, side_of};
    use std::time::Duration;

    #[test]
    fn a_tap_skips_from_the_outer_thirds_only() {
        let rect: Rect = [0., 0., 900., 400.];
        assert_eq!(side_of(rect, 10., 200.), Some(Side::Back));
        assert_eq!(side_of(rect, 299., 200.), Some(Side::Back));
        assert_eq!(side_of(rect, 450., 200.), None);
        assert_eq!(side_of(rect, 601., 200.), Some(Side::Forward));
    }

    #[test]
    fn a_sideways_drag_seeks_and_an_up_drag_on_the_right_sets_the_volume() {
        let rect: Rect = [0., 0., 900., 400.];
        let seek = decide(
            rect,
            450.,
            (40., 2.),
            Duration::from_secs(60),
            Some(Duration::from_secs(600)),
            50.,
        );
        assert!(matches!(seek, DragKind::Seek { .. }));
        let volume = decide(
            rect,
            800.,
            (2., -40.),
            Duration::from_secs(60),
            Some(Duration::from_secs(600)),
            50.,
        );
        assert!(matches!(volume, DragKind::Volume { .. }));
        let bright = decide(
            rect,
            100.,
            (2., -40.),
            Duration::from_secs(60),
            Some(Duration::from_secs(600)),
            50.,
        );
        assert!(matches!(bright, DragKind::Brightness { .. }));
        let ignored = decide(rect, 450., (40., 2.), Duration::from_secs(60), None, 50.);
        assert!(matches!(ignored, DragKind::Ignored));
    }
}
