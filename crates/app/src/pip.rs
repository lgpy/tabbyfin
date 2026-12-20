//! Picture-in-picture: the video alone in a small window that stays over everything else, while
//! the user does something else.
//!
//! On the desktop the picture is the app's own window: [`Pip::enter`] takes the decorations
//! away, keeps it on top of other windows and shrinks it to the video's shape in the corner of
//! where it was (or where the last picture was left, this run). [`Pip::leave`] puts back the
//! windowed bounds the placement remembers (`window::windowed`), maximized or fullscreen as it
//! was. The placement treats the small window as transient, like fullscreen ([`settling`]), so
//! it's never saved as the window to open with.
//!
//! On Android it's the system's (`MainActivity.java`): the player page offers it while it plays
//! a video ([`Pip::offer`]), which lets the app go into it by itself when the user leaves for
//! another (Android 12 and newer; before that `onUserLeaveHint` asks), and its button asks
//! straight away. The system's window has its own buttons (back, play/pause, forward), which
//! send the session's commands straight from Java's thread, and closing it pauses playback. The
//! player closing in a picture (the video ended) closes the picture too.

// The desktop's window sizes are no use on Android, where the system sizes the picture.
#![cfg_attr(target_os = "android", allow(dead_code))]

use egui::{Id, Pos2, Rect, Vec2, vec2};
use jellyfin::models::{MediaSourceInfo, MediaStreamType};

use crate::playback::Aspect;

/// The picture's first width: this share of the monitor's, within [`MIN_W`] and [`MAX_W`].
const SHARE: f32 = 0.25;
const MIN_W: f32 = 320.;
const MAX_W: f32 = 560.;
/// The smallest the user can make it: still a picture, and room for its three buttons.
const MIN_SIZE: Vec2 = vec2(200., 112.);
/// The gap between the picture and the corner of the window it came from.
const MARGIN: f32 = 24.;
/// The widest and narrowest shapes the picture takes (Android's limits, 2.39:1 either way): a
/// stranger video is letterboxed in it.
const MAX_ASPECT: f32 = 2.39;
/// How long after leaving the placement still ignores the window: until the platform has put
/// the old bounds back, it reports the small window.
const SETTLE: f64 = 1.;

/// The video's width over its height, when the item has a picture: an audio file has nothing
/// to show in one. The server's probed display ratio first, which differs from the coded width
/// over height for anamorphic video (a 720x480 DVD rip displays 16:9); the coded size is the
/// fallback when the server probed no ratio.
pub fn aspect(source: &MediaSourceInfo) -> Option<f32> {
    let stream = source
        .media_streams
        .iter()
        .find(|stream| stream.kind == MediaStreamType::Video)?;
    let ratio = stream.aspect_ratio.as_deref().and_then(parse_ratio).or_else(|| {
        let (width, height) = (stream.width? as f32, stream.height? as f32);
        (width > 0. && height > 0.).then(|| width / height)
    })?;
    Some(ratio.clamp(1. / MAX_ASPECT, MAX_ASPECT))
}

/// The server's aspect string (`16:9`, `2.35:1`) as a width over height, when it parses.
fn parse_ratio(text: &str) -> Option<f32> {
    let (width, height) = text.split_once(':')?;
    let width = width.trim().parse::<f32>().ok()?;
    let height = height.trim().parse::<f32>().ok()?;
    (width > 0. && height > 0. && width.is_finite() && height.is_finite()).then(|| width / height)
}

/// The shape the picture's window takes for an aspect mode: the video's own for Fit, Fill and
/// Stretch, or the forced 16:9 and 4:3 ratios. None while there's no video stream, whatever
/// the mode: music has no picture to show.
pub fn window_aspect(source: &MediaSourceInfo, mode: Aspect) -> Option<f32> {
    let video = aspect(source)?;
    Some(match mode {
        Aspect::Widescreen => 16. / 9.,
        Aspect::Standard => 4. / 3.,
        Aspect::Fit | Aspect::Fill | Aspect::Stretch => video,
    })
}

/// Whether the window is the picture, or has just stopped being it (desktop): the placement
/// leaves the window's bounds alone then.
pub fn settling(ctx: &egui::Context) -> bool {
    let now = ctx.input(|input| input.time);
    ctx.data(|data| data.get_temp::<Shown>(shown_id()))
        .is_some_and(|shown| shown.until.is_none_or(|until| now < until))
}

/// The picture's state in egui's memory: up (`until` is `None`), or left and settling until then.
#[derive(Clone, Copy)]
struct Shown {
    until: Option<f64>,
}

fn shown_id() -> Id {
    Id::unique("pip_shown")
}

/// Where the last picture was left this run, so the next one opens there.
fn last_id() -> Id {
    Id::unique("pip_last")
}

/// What the player offers for a picture (Android).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct Offer {
    /// The picture window's width over its height.
    pub aspect: f32,
    pub playing: bool,
    /// The playback session's skip step, for the picture's back and forward buttons.
    pub seek_step: f64,
    /// The session's commands: the picture's buttons and closing it go straight to the session,
    /// since the app may draw no frame while it's out of sight.
    pub commands: tokio::sync::mpsc::UnboundedSender<crate::playback::UiCommand>,
}

/// The window as it was before the picture (desktop).
#[derive(Clone, Copy)]
struct Before {
    /// The frame's top-left and the content's size, when the platform reports them.
    bounds: Option<Rect>,
    maximized: bool,
    fullscreen: bool,
}

/// Picture-in-picture for the player page, which owns one: dropping it (the player closing)
/// leaves the picture.
#[derive(Default)]
pub struct Pip {
    /// While the window is the picture (desktop), the context to put it back with.
    shown: Option<(egui::Context, Before)>,
    /// What the system was last offered (Android).
    #[cfg(target_os = "android")]
    offered: bool,
    /// Whether the player was in a picture as of [`Pip::just_left`]'s last call.
    was_active: bool,
}

impl Pip {
    /// Whether the player is in a picture: the window is small, and the page draws only the
    /// video and the picture's own controls.
    pub fn active(&self) -> bool {
        #[cfg(target_os = "android")]
        return crate::android::in_pip();
        #[cfg(not(target_os = "android"))]
        self.shown.is_some()
    }

    /// Whether the player came out of a picture since the last call: the system's own button
    /// opens the app again (Android), so the page hears of it here, once.
    pub fn just_left(&mut self) -> bool {
        let active = self.active();
        let left = self.was_active && !active;
        self.was_active = active;
        left
    }

    /// Tells the system what it may put in a picture by itself when the user leaves the app
    /// (Android): the video's aspect, whether it's playing and where its session takes commands,
    /// or `None` while there's no picture to show (casting, music, nothing loaded). Each frame;
    /// only changes reach Java.
    pub fn offer(&mut self, video: Option<Offer>) {
        #[cfg(target_os = "android")]
        {
            self.offered = video.is_some();
            crate::android::pip_params(video);
        }
        #[cfg(not(target_os = "android"))]
        let _ = video;
    }

    /// Puts the video in a picture of `aspect` (width over height).
    pub fn enter(&mut self, ctx: &egui::Context, aspect: f32) {
        #[cfg(target_os = "android")]
        {
            let _ = (ctx, aspect);
            crate::android::enter_pip();
        }
        #[cfg(not(target_os = "android"))]
        self.enter_window(ctx, aspect);
    }

    #[cfg(not(target_os = "android"))]
    fn enter_window(&mut self, ctx: &egui::Context, aspect: f32) {
        use egui::ViewportCommand;
        if self.shown.is_some() {
            return;
        }
        let (outer, inner, monitor, maximized, fullscreen) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.inner_rect,
                viewport.monitor_size,
                viewport.maximized.unwrap_or(false),
                viewport.fullscreen.unwrap_or(false),
            )
        });
        let before = Before {
            bounds: outer
                .zip(inner)
                .map(|(outer, inner)| Rect::from_min_size(outer.min, inner.size())),
            maximized,
            fullscreen,
        };
        let last: Option<Rect> = ctx.data(|data| data.get_temp(last_id()));
        let picture = place(aspect, last, inner, monitor);
        tracing::info!(?picture, maximized, fullscreen, "picture-in-picture");
        if fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        if maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Decorations(false));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(picture.size()));
        // Without a spot to place it at (Wayland), the window manager places it.
        if last.is_some() || inner.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(picture.min));
        }
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        ctx.data_mut(|data| data.insert_temp(shown_id(), Shown { until: None }));
        self.shown = Some((ctx.clone(), before));
    }

    /// Puts the window back as it was (desktop). On Android the system's own button does that.
    pub fn leave(&mut self) {
        use egui::ViewportCommand;
        let Some((ctx, before)) = self.shown.take() else {
            return;
        };
        // Where the picture is now, for the next one.
        if let Some(picture) = ctx.input(|input| {
            let viewport = input.viewport();
            Some(Rect::from_min_size(
                viewport.outer_rect?.min,
                viewport.inner_rect?.size(),
            ))
        }) {
            ctx.data_mut(|data| data.insert_temp(last_id(), picture));
        }
        tracing::info!("leaving picture-in-picture");
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(crate::window::MIN_SIZE));
        // The windowed bounds the placement kept, which a maximized window doesn't report; the
        // window's own before it, where the platform reports none.
        if let Some(bounds) = crate::window::windowed(&ctx).or(before.bounds) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(bounds.size()));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(bounds.min));
        }
        if before.maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
        }
        if before.fullscreen {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
        }
        let until = ctx.input(|input| input.time) + SETTLE;
        ctx.data_mut(|data| data.insert_temp(shown_id(), Shown { until: Some(until) }));
        ctx.request_repaint();
    }
}

impl Drop for Pip {
    fn drop(&mut self) {
        self.leave();
        #[cfg(target_os = "android")]
        {
            if self.offered {
                crate::android::pip_params(None);
            }
            // The video ended in the picture: the pages behind the player don't belong in it.
            if crate::android::in_pip() {
                crate::android::close_pip();
            }
        }
    }
}

/// Where the picture goes: at the last picture's spot and width, or [`SHARE`] of the monitor's
/// width in the bottom-right corner of the window it comes from, `MARGIN` inside it; its height
/// follows `aspect`. Without the window's rect (Wayland reports none) only the size counts.
fn place(aspect: f32, last: Option<Rect>, window: Option<Rect>, monitor: Option<Vec2>) -> Rect {
    let width = match last {
        Some(last) => last.width(),
        None => monitor.map_or(400., |monitor| (monitor.x * SHARE).clamp(MIN_W, MAX_W)),
    };
    let mut size = vec2(width, width / aspect);
    // A tall video in a narrow picture: its height has the same bounds.
    if size.y > MAX_W {
        size = vec2(MAX_W * aspect, MAX_W);
    }
    let size = size.max(MIN_SIZE);
    let min = match (last, window) {
        (Some(last), _) => last.min,
        (None, Some(window)) => window.max - size - Vec2::splat(MARGIN),
        (None, None) => Pos2::ZERO,
    };
    Rect::from_min_size(min, size)
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};
    use jellyfin::models::MediaSourceInfo;

    use super::{aspect, parse_ratio, place};

    fn source_with_video(stream: serde_json::Value) -> MediaSourceInfo {
        serde_json::from_value(serde_json::json!({
            "Id": "s",
            "MediaStreams": [stream],
        }))
        .unwrap()
    }

    #[test]
    fn the_display_ratio_wins_over_the_coded_size() {
        // An anamorphic file: coded 720x480, displayed 16:9.
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 720, "Height": 480, "AspectRatio": "16:9",
        }));
        assert_eq!(aspect(&source), Some(16. / 9.));
    }

    #[test]
    fn the_coded_size_is_the_fallback_without_a_probed_ratio() {
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 1920, "Height": 1080,
        }));
        assert_eq!(aspect(&source), Some(16. / 9.));
    }

    #[test]
    fn a_junk_aspect_string_falls_back_to_the_coded_size() {
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 1920, "Height": 800, "AspectRatio": "unknown",
        }));
        // 2.4, clamped to the widest shape the picture's window takes.
        assert_eq!(aspect(&source), Some(2.39));
    }

    #[test]
    fn the_aspect_string_parses_only_as_a_positive_ratio() {
        assert_eq!(parse_ratio("16:9"), Some(16. / 9.));
        assert_eq!(parse_ratio("2.35:1"), Some(2.35));
        assert_eq!(parse_ratio(" 4 : 3 "), Some(4. / 3.));
        assert_eq!(parse_ratio("16"), None);
        assert_eq!(parse_ratio("0:9"), None);
        assert_eq!(parse_ratio("16:0"), None);
        assert_eq!(parse_ratio("a:b"), None);
        assert_eq!(parse_ratio(""), None);
    }

    #[test]
    fn the_first_picture_sits_in_the_windows_corner() {
        let window = Rect::from_min_size(pos2(100., 50.), vec2(1280., 800.));
        let picture = place(16. / 9., None, Some(window), Some(vec2(1920., 1080.)));
        assert_eq!(picture.size(), vec2(480., 270.));
        assert_eq!(picture.max, window.max - vec2(24., 24.));
    }

    #[test]
    fn the_next_picture_opens_where_the_last_was_left() {
        let last = Rect::from_min_size(pos2(40., 30.), vec2(600., 400.));
        let picture = place(2., Some(last), None, Some(vec2(1920., 1080.)));
        assert_eq!(picture, Rect::from_min_size(pos2(40., 30.), vec2(600., 300.)));
    }

    #[test]
    fn a_portrait_video_keeps_its_height_in_bounds() {
        let picture = place(9. / 16., None, None, Some(vec2(1920., 1080.)));
        assert_eq!(picture.height(), 560.);
        assert!((picture.width() - 315.).abs() < 0.01);
    }
}
