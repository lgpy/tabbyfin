//! The app's own window, around whatever screen it shows: where it opens and that being
//! remembered, the picture-in-picture it shrinks to, its zoom, and what the OS shows of what
//! plays (the title, the media overlay, the taskbar button).

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Cx, Key, KeyEvent, Tx, WindowHandle, WindowPlacement};
use tabbyfin_core::config::{Config, WindowGeometry};
use tabbyfin_engine::desktop::Desktop;
use tabbyfin_engine::services::Services;
use tabbyfin_engine::wake::Wake;

/// The window's size when nothing usable is saved.
pub const DEFAULT_SIZE: (f32, f32) = (1280., 800.);
/// The smallest window the layout works in.
pub const MIN_SIZE: (f32, f32) = (800., 500.);
/// A saved side shorter than this is a corrupt config, not a window.
const MIN_SIDE: f32 = 100.;
/// Dragging gives a stream of placements, and only the last of them matters.
const SAVE_AFTER: Duration = Duration::from_millis(500);
/// How long after a picture the window's placement is still on its way back.
const SETTLE: Duration = Duration::from_secs(1);
/// How long the window gets to take its old bounds before it's maximized or full screen again.
const RETURN_AFTER: Duration = Duration::from_millis(150);

/// The picture's first width: this share of the display's, within [`PICTURE_W`].
const SHARE: f32 = 0.25;
const PICTURE_W: (f32, f32) = (320., 560.);
/// The smallest the user can make it: still a picture, with room for its three buttons.
const PICTURE_MIN: (f32, f32) = (200., 112.);
/// The gap between the picture and the corner of the window it came from.
const MARGIN: f32 = 24.;

/// The steps the zoom keys go through.
const ZOOM_LEVELS: [f32; 10] = [0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2.];

thread_local! {
    // Rune hands the native window to a hook that can't see the app's state.
    static HANDLE: RefCell<Option<WindowHandle>> = const { RefCell::new(None) };
}

/// Rune's `App::on_window`.
pub fn opened(handle: &WindowHandle) {
    HANDLE.set(Some(handle.clone()));
}

fn handle() -> Option<WindowHandle> {
    HANDLE.with_borrow(Clone::clone)
}

/// `x`, `y`, width and height, in desktop points.
type Rect = [f32; 4];

/// The window as it was before the picture, and where the picture goes.
struct Before {
    picture: Rect,
    /// The window is the picture by now.
    shown: bool,
    content: Option<Rect>,
    /// Found out, and undone, once it isn't full screen: that hides it.
    maximized: bool,
    full_screen: bool,
}

pub struct Window {
    desktop: Option<Desktop>,
    /// The placement to open with next time.
    placed: Option<(WindowGeometry, bool)>,
    save_at: Option<Instant>,
    /// Where the content was when the window last had a size of its own: what a picture goes
    /// back to.
    content: Option<Rect>,
    picture: Option<Before>,
    /// The window the picture came from was maximized or full screen, and is again from then
    /// on: its bounds have to be back first, or they undo that.
    returning: Option<(Instant, Before)>,
    /// Where the last picture was left this run, so the next one opens there.
    last_picture: Option<Rect>,
    /// Until when placements are the picture's way back, not the user's.
    settling: Option<Instant>,
    zoom: f32,
}

impl Window {
    pub fn new(config: &Config) -> Self {
        Self {
            desktop: None,
            placed: config.window_bounds.map(|bounds| (bounds, config.window_maximized)),
            save_at: None,
            content: None,
            picture: None,
            returning: None,
            last_picture: None,
            settling: None,
            zoom: config.ui_zoom.map_or(1., nearest),
        }
    }

    /// Once the app runs: starts telling the OS what plays.
    pub fn start(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.desktop = Some(Desktop::new(Wake::from_waker(move || wake())));
    }

    /// With every poll: the title and media controls, and the placement once it rests.
    pub fn tick(&mut self, services: Option<&mut Services>, tx: &mut Tx) {
        if let Some(desktop) = &mut self.desktop
            && let Some(title) = desktop.update(native(), services)
        {
            tx.set_title(title);
        }
        self.hold_picture(tx);
        self.finish_return(tx);
        if self.save_at.is_some_and(|at| at <= Instant::now())
            && let Some((bounds, maximized)) = self.take_unsaved()
        {
            Config::update_store(move |config| {
                config.window_bounds = Some(bounds);
                config.window_maximized = maximized;
            });
        }
    }

    /// Before the view.
    pub fn dress<S>(&self, cx: &mut Cx<S>) {
        cx.zoom(self.zoom);
    }

    /// Rune's `App::on_placement`.
    pub fn moved(&mut self, now: WindowPlacement, tx: &mut Tx) {
        self.hold_picture(tx);
        let settling = self.settling.is_some_and(|until| Instant::now() < until);
        if self.picture.is_some() || settling || now.minimized || now.full_screen {
            return;
        }
        if !now.maximized {
            self.content = content_rect(&now);
        }
        let placed = remember(self.placed, &now);
        if placed != self.placed {
            self.placed = placed;
            self.save_at = Some(Instant::now() + SAVE_AFTER);
            tx.wake_after(SAVE_AFTER);
        }
    }

    /// Makes the window the picture, as soon as it's neither full screen nor maximized any more.
    fn hold_picture(&mut self, tx: &mut Tx) {
        let (Some(before), Some(window)) = (&mut self.picture, handle()) else {
            return;
        };
        // Wayland tells no placement.
        let now = window.placement().unwrap_or_default();
        if before.shown || now.full_screen {
            return;
        }
        if !now.maximized {
            before.shown = frame::open(&window, before.picture);
        } else if !before.maximized {
            before.maximized = true;
            tx.toggle_maximized();
        }
    }

    fn take_unsaved(&mut self) -> Option<(WindowGeometry, bool)> {
        self.save_at.take()?;
        self.placed
    }

    /// The app is quitting: the OS forgets the controls, and a placement still waiting is saved
    /// before the process ends.
    pub fn shut_down(&mut self) {
        if let Some(desktop) = &mut self.desktop {
            desktop.shut_down();
        }
        let Some((bounds, maximized)) = self.take_unsaved() else {
            return;
        };
        let saved = Config::update_save(|config| {
            config.window_bounds = Some(bounds);
            config.window_maximized = maximized;
        });
        if let Err(err) = saved {
            tracing::warn!("couldn't save the window placement: {err}");
        }
    }

    /// Whether the window is a picture: the page draws only the video and the picture's
    /// controls.
    pub fn is_picture(&self) -> bool {
        self.picture.is_some()
    }

    /// Shrinks the window to a picture of `aspect` (width over height) over everything else.
    pub fn enter_picture(&mut self, aspect: f32, tx: &mut Tx) {
        if self.picture.is_some() {
            return;
        }
        self.returning = None;
        let window = handle();
        let now = window.as_ref().and_then(WindowHandle::placement);
        let (maximized, full_screen) = now.map_or((false, false), |now| (now.maximized, now.full_screen));
        let from = now.as_ref().and_then(content_rect);
        let display = now.and_then(|now| Some(now.logical_work_area()?.1.0));
        let picture = place(aspect, self.last_picture, from, display);
        tracing::info!(?picture, maximized, full_screen, "picture-in-picture");
        self.picture = Some(Before {
            picture,
            shown: false,
            content: self.content.or(from.filter(|_| !maximized && !full_screen)),
            maximized: false,
            full_screen,
        });
        if full_screen {
            tx.set_full_screen(false);
        }
        tx.set_window_size_limits(Some(PICTURE_MIN), None);
        self.hold_picture(tx);
        // A maximized or full-screen window takes a moment to be itself again.
        tx.wake_after(Duration::from_millis(100));
    }

    /// Puts the window back as it was.
    pub fn leave_picture(&mut self, tx: &mut Tx) {
        let Some(before) = self.picture.take() else {
            return;
        };
        tracing::info!("leaving picture-in-picture");
        self.settling = Some(Instant::now() + SETTLE);
        tx.set_window_size_limits(Some(MIN_SIZE), None);
        if let Some(window) = handle() {
            self.last_picture = window.placement().as_ref().and_then(content_rect);
            frame::close(&window);
            if let Some(content) = before.content {
                window.set_frame(content, None);
            }
        }
        if before.maximized || before.full_screen {
            self.returning = Some((Instant::now() + RETURN_AFTER, before));
            tx.wake_after(RETURN_AFTER);
        }
    }

    fn finish_return(&mut self, tx: &mut Tx) {
        let Some((_, before)) = self.returning.take_if(|(at, _)| *at <= Instant::now()) else {
            return;
        };
        if before.maximized {
            tx.toggle_maximized();
        }
        if before.full_screen {
            tx.set_full_screen(true);
        }
    }

    /// Ctrl with `+`, `-` or `0`. Whether `event` was one of them.
    pub fn zoom_key(&mut self, event: &KeyEvent) -> bool {
        let level = ZOOM_LEVELS.iter().position(|level| *level == self.zoom).unwrap_or(4);
        let zoom = match event.key {
            Key::Command('+' | '=') => ZOOM_LEVELS[(level + 1).min(ZOOM_LEVELS.len() - 1)],
            Key::Command('-') => ZOOM_LEVELS[level.saturating_sub(1)],
            Key::Command('0') => 1.,
            _ => return false,
        };
        if zoom != self.zoom {
            self.zoom = zoom;
            Config::update_store(move |config| config.ui_zoom = Some(zoom));
        }
        true
    }
}

/// The zoom step closest to a saved one.
fn nearest(zoom: f32) -> f32 {
    let distance = |level: &f32| (level - zoom).abs();
    ZOOM_LEVELS
        .into_iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(1.)
}

/// Where the window opens. The OS is asked whether the spot is still on a display.
pub fn launch(config: &Config) -> Option<WindowPlacement> {
    let saved = config.window_bounds.filter(sane)?;
    // A config from before the scale factor was saved has points: the same numbers at 100 %.
    let scale = saved.scale.unwrap_or(1.);
    if !(scale.is_finite() && scale > 0.) {
        return None;
    }
    let pixels = |side: f32, min: f32| (side.max(min) * scale).round() as u32;
    let position = (saved.x.round() as i32, saved.y.round() as i32);
    Some(WindowPlacement {
        position,
        content_position: position,
        content_size: (pixels(saved.width, MIN_SIZE.0), pixels(saved.height, MIN_SIZE.1)),
        scale: f64::from(scale),
        maximized: config.window_maximized,
        ..Default::default()
    })
}

fn sane(saved: &WindowGeometry) -> bool {
    [saved.x, saved.y, saved.width, saved.height]
        .iter()
        .all(|value| value.is_finite())
        && saved.width >= MIN_SIDE
        && saved.height >= MIN_SIDE
}

/// The placement to keep once the window is at `now`. A maximized window keeps the bounds
/// restoring it returns to, the system's own record where there is one.
fn remember(previous: Option<(WindowGeometry, bool)>, now: &WindowPlacement) -> Option<(WindowGeometry, bool)> {
    let bounds = match (now.maximized, now.restore) {
        (false, _) => Some((now.position, now.content_size)),
        (true, restore) => restore,
    };
    let Some(((x, y), (width, height))) = bounds else {
        return previous.map(|(bounds, _)| (bounds, true));
    };
    let scale = now.scale as f32;
    let geometry = WindowGeometry {
        x: x as f32,
        y: y as f32,
        width: width as f32 / scale,
        height: height as f32 / scale,
        scale: Some(scale),
    };
    sane(&geometry).then_some((geometry, now.maximized)).or(previous)
}

fn content_rect(now: &WindowPlacement) -> Option<Rect> {
    let (width, height) = now.logical_content_size();
    let scale = now.scale as f32;
    let (x, y) = now.content_position;
    (width > 0. && height > 0. && scale > 0.).then(|| [x as f32 / scale, y as f32 / scale, width, height])
}

/// Where the picture goes: at the last picture's spot and width, or a [`SHARE`] of the display's
/// width in the bottom-right corner of the window it comes from, [`MARGIN`] inside it. Its height
/// follows `aspect`.
fn place(aspect: f32, last: Option<Rect>, window: Option<Rect>, display: Option<f32>) -> Rect {
    let width = match last {
        Some([_, _, width, _]) => width,
        None => display.map_or(400., |display| (display * SHARE).clamp(PICTURE_W.0, PICTURE_W.1)),
    };
    let (mut width, mut height) = (width, width / aspect);
    // A tall video in a narrow picture: its height has the same bound.
    if height > PICTURE_W.1 {
        (width, height) = (PICTURE_W.1 * aspect, PICTURE_W.1);
    }
    let (width, height) = (width.max(PICTURE_MIN.0), height.max(PICTURE_MIN.1));
    let (x, y) = match (last, window) {
        (Some([x, y, ..]), _) => (x, y),
        (None, Some([x, y, w, h])) => (x + w - width - MARGIN, y + h - height - MARGIN),
        (None, None) => (0., 0.),
    };
    [x, y, width, height]
}

/// The window's `HWND`, for the media overlay and the taskbar button.
#[cfg(windows)]
fn native() -> Option<*mut c_void> {
    use rune::raw_window_handle::RawWindowHandle;
    handle()?
        .with_raw_handle(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut c_void),
            _ => None,
        })
        .ok()
        .flatten()
}

/// The picture's window, whose frame Rune can't take away once it's open.
#[cfg(windows)]
mod frame {
    use rune::WindowHandle;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_THICKFRAME,
    };

    const FRAME: isize = (WS_CAPTION.0 | WS_THICKFRAME.0) as isize;

    /// Takes the frame off and puts the picture at `to`, over everything else. False while the
    /// window has no frame yet, on its way out of full screen.
    pub fn open(window: &WindowHandle, to: super::Rect) -> bool {
        let Some(hwnd) = super::native().map(HWND) else {
            return false;
        };
        let scale = window.scale().unwrap_or(1.) as f32;
        let [x, y, width, height] = to.map(|side| (side * scale).round() as i32);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if style & FRAME == 0 || IsZoomed(hwnd).as_bool() {
                return false;
            }
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !FRAME);
            let flags = SWP_FRAMECHANGED | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, width, height, flags);
        }
        true
    }

    pub fn close(_: &WindowHandle) {
        let Some(hwnd) = super::native().map(HWND) else {
            return;
        };
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SetWindowLongPtrW(hwnd, GWL_STYLE, style | FRAME);
            let flags = SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        }
    }
}

/// The picture's window. It keeps the system's frame: Rune can't take it away once it's open.
#[cfg(not(windows))]
mod frame {
    use rune::WindowHandle;

    pub fn open(window: &WindowHandle, to: super::Rect) -> bool {
        window.set_always_on_top(true);
        window.set_frame(to, None);
        true
    }

    pub fn close(window: &WindowHandle) {
        window.set_always_on_top(false);
    }
}

#[cfg(not(windows))]
fn native() -> Option<*mut c_void> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32, width: u32, height: u32) -> WindowPlacement {
        WindowPlacement {
            position: (x, y),
            content_position: (x + 8, y + 31),
            content_size: (width, height),
            scale: 1.5,
            ..Default::default()
        }
    }

    #[test]
    fn a_placement_comes_back_as_it_was_saved() {
        let (bounds, maximized) = remember(None, &at(-300, 60, 1500, 900)).expect("a placement");
        assert_eq!((bounds.width, bounds.height), (1000., 600.), "the size is in points");
        let config = Config {
            window_bounds: Some(bounds),
            window_maximized: maximized,
            ..Default::default()
        };
        let opened = launch(&config).expect("a placement");
        assert_eq!(opened.position, (-300, 60));
        assert_eq!(opened.content_size, (1500, 900));
        assert!(!opened.maximized);
    }

    #[test]
    fn a_maximized_window_keeps_the_bounds_it_returns_to() {
        let before = remember(None, &at(10, 20, 1500, 900));
        let mut now = at(0, 0, 3840, 2100);
        now.maximized = true;
        let kept = remember(before, &now).expect("a placement");
        assert_eq!((kept.0.x, kept.0.width, kept.1), (10., 1000., true));
        now.restore = Some(((70, 80), (1200, 900)));
        let kept = remember(before, &now).expect("a placement");
        assert_eq!((kept.0.x, kept.0.width, kept.1), (70., 800., true));
    }

    #[test]
    fn a_corrupt_placement_opens_the_default_window() {
        let mut config = Config::default();
        assert!(launch(&config).is_none());
        let bounds = |width, scale| WindowGeometry {
            x: 0.,
            y: 0.,
            width,
            height: 700.,
            scale: Some(scale),
        };
        for broken in [bounds(f32::NAN, 1.), bounds(3., 1.), bounds(900., 0.)] {
            config.window_bounds = Some(broken);
            assert!(launch(&config).is_none(), "{broken:?}");
        }
        config.window_bounds = Some(bounds(300., 1.));
        assert_eq!(launch(&config).expect("grown to the smallest").content_size, (800, 700));
    }

    #[test]
    fn the_first_picture_sits_in_the_windows_corner_and_the_next_where_it_was_left() {
        let window = Some([100., 50., 1280., 800.]);
        let picture = place(16. / 9., None, window, Some(1920.));
        assert_eq!(picture, [1380. - 480. - 24., 850. - 270. - 24., 480., 270.]);
        let again = place(4. / 3., Some([5., 6., 400., 225.]), window, Some(1920.));
        assert_eq!(again, [5., 6., 400., 300.]);
        let [_, _, width, height] = place(0.5, None, window, Some(1920.));
        assert_eq!((width, height), (280., 560.), "a tall video is no taller than this");
    }
}
