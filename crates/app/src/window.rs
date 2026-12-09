//! The main window as it opens: title, icon, the app id desktops know it by, its size, and the
//! placement saved from the last run.
//!
//! The placement is saved in physical pixels together with the scale factor it was measured
//! at, because on Windows winit converts a position given in points with the scale factor of
//! the monitor the window is created on, which needn't be the one it was saved on; the content
//! size in the config stays in OS points, which the UI zoom doesn't touch. A maximized window
//! keeps its last windowed size and changes only the flag, and fullscreen playback leaves the
//! placement alone, since it's transient.
//!
//! Whether a saved spot is still on a display is settled before the window opens on Windows,
//! where the app places its own window and the OS can be asked. A spot on no monitor there
//! means the window opens centred. Elsewhere the window manager or AppKit keeps a window on
//! screen, and Wayland doesn't let an app place its window at all, so the spot is used as
//! saved. Rune reports later changes through its `on_placement` hook; the app debounces and
//! saves them with the same rules (`remember`).

use rune::WindowPlacement;

use crate::config::{Config, WindowGeometry};

/// The window size used when nothing usable is saved, in points.
pub const DEFAULT_SIZE: (f32, f32) = (1280.0, 800.0);
/// A saved side shorter than this is treated as a corrupt config, not a window.
const MIN_SIDE: f32 = 100.0;
/// The smallest window the layout works in: below it the player's control bar and an item
/// page's title line no longer fit. Restored bounds are grown to it too, since the platform
/// only applies it to resizing.
pub const MIN_SIZE: (f32, f32) = (800.0, 500.0);
/// Positions at or beyond this aren't places: X11 reports about -32768 for a window that's still
/// being mapped, and Windows parks a minimized window at -32000.
const UNPLACED: i32 = -32_000;

/// Makes the process DPI-aware the way winit does (per monitor, version 2), before anything
/// asks Windows about monitors. winit only does it when the event loop starts, and until then
/// Windows hands out monitor rectangles scaled to 96 DPI, which the saved physical position
/// can't be compared with. Doing it again later (winit, or a manifest first) changes nothing.
#[cfg(windows)]
pub fn become_dpi_aware() {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        SetProcessDpiAwarenessContext,
    };
    unsafe {
        // Version 2 needs Windows 10 1703; 1607 has only the first.
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE);
        }
    }
}

/// The Wayland app id (the class on X11), which desktops match to the installed .desktop file
/// for the window's icon and name: `tabbyfin.desktop` from the .deb and the AppImage. A Flatpak
/// installs it under the app's id, which it sets as `FLATPAK_ID`.
pub fn app_id() -> String {
    std::env::var("FLATPAK_ID")
        .ok()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| "tabbyfin".to_owned())
}

/// The placement to reopen with, from the config, when it's sane (and, on Windows, still on a
/// monitor), or `None`: the window opens at the default size, centred.
pub fn placement(config: &Config) -> Option<WindowPlacement> {
    let saved = config.window_bounds.filter(sane)?;
    let scale = saved.scale.unwrap_or(1.);
    if !(scale.is_finite() && scale > 0.) {
        return None;
    }
    #[cfg(windows)]
    if !on_a_monitor(&saved) {
        return None;
    }
    let size = (
        saved.width.max(MIN_SIZE.0) * scale,
        saved.height.max(MIN_SIZE.1) * scale,
    );
    let position = (saved.x.round() as i32, saved.y.round() as i32);
    Some(WindowPlacement {
        position,
        content_position: position,
        content_size: (size.0.round() as u32, size.1.round() as u32),
        scale: f64::from(scale),
        maximized: config.window_maximized,
        minimized: false,
        full_screen: false,
        restore: None,
        display: None,
        work_area: None,
    })
}

/// Folds one reported placement into the config values to save, or `None` when this sighting
/// shouldn't replace what's saved: fullscreen playback is transient, and a minimized window
/// reports a parked position that isn't a place. A maximized window saves its restore bounds
/// (where Rune reports them) with the flag, so reopening it windowed lands where it was.
pub fn remember(placement: &WindowPlacement) -> Option<(WindowGeometry, bool)> {
    if placement.full_screen || placement.minimized {
        return None;
    }
    let scale = if placement.scale.is_finite() && placement.scale > 0. {
        placement.scale as f32
    } else {
        1.
    };
    let (position, content_size) = match (placement.maximized, placement.restore) {
        (true, Some((position, size))) => (position, size),
        _ => (placement.position, placement.content_size),
    };
    if position.0 <= UNPLACED || position.1 <= UNPLACED {
        return None;
    }
    let geometry = WindowGeometry {
        x: position.0 as f32,
        y: position.1 as f32,
        width: content_size.0 as f32 / scale,
        height: content_size.1 as f32 / scale,
        scale: Some(scale),
    };
    sane(&geometry).then_some((geometry, placement.maximized))
}

fn sane(saved: &WindowGeometry) -> bool {
    [saved.x, saved.y, saved.width, saved.height]
        .iter()
        .all(|value| value.is_finite())
        && saved.width >= MIN_SIDE
        && saved.height >= MIN_SIDE
}

/// The saved placement as a physical rectangle, when it's sane and its centre lands on one of
/// `monitors` (physical rectangles too). The centre decides because that is what Windows
/// matches a window against; a window straddling two monitors comes back centred instead.
/// Only Windows has the monitors before the window opens.
#[cfg_attr(not(windows), allow(dead_code))]
fn placed_on_a_monitor(saved: &WindowGeometry, monitors: &[(i32, i32, u32, u32)]) -> bool {
    if !sane(saved) {
        return false;
    }
    // A config from before the scale factor is in points; at 100 % they are the same numbers.
    let scale = saved.scale.unwrap_or(1.);
    let centre = (
        saved.x + saved.width.max(MIN_SIZE.0) * scale / 2.,
        saved.y + saved.height.max(MIN_SIZE.1) * scale / 2.,
    );
    monitors.iter().any(|&(x, y, w, h)| {
        centre.0 >= x as f32
            && centre.0 < (x + w as i32) as f32
            && centre.1 >= y as f32
            && centre.1 < (y + h as i32) as f32
    })
}

/// Whether the saved placement's centre still lands on a monitor, asked of the OS before the
/// window opens. Needs [`become_dpi_aware`] first, for physical monitor rectangles.
#[cfg(windows)]
fn on_a_monitor(saved: &WindowGeometry) -> bool {
    if placed_on_a_monitor(saved, &monitors()) {
        tracing::info!("the saved window placement is on a monitor");
        true
    } else {
        tracing::info!("the saved window placement is on no monitor; centring the window");
        false
    }
}

/// The monitors' rectangles in physical pixels, as (x, y, width, height).
#[cfg(windows)]
fn monitors() -> Vec<(i32, i32, u32, u32)> {
    use windows::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    use windows::core::BOOL;

    unsafe extern "system" fn collect(monitor: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> BOOL {
        // The callback only borrows the list for the length of `EnumDisplayMonitors`.
        let monitors = unsafe { &mut *(data.0 as *mut Vec<(i32, i32, u32, u32)>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let rect = info.rcMonitor;
            monitors.push((
                rect.left,
                rect.top,
                (rect.right - rect.left).max(0) as u32,
                (rect.bottom - rect.top).max(0) as u32,
            ));
        }
        TRUE
    }

    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut monitors as isize));
    }
    monitors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[allow(clippy::field_reassign_with_default)]
    fn config(x: f32, y: f32, w: f32, h: f32, maximized: bool) -> Config {
        let mut config = Config::default();
        config.window_bounds = Some(WindowGeometry {
            x,
            y,
            width: w,
            height: h,
            scale: Some(1.5),
        });
        config.window_maximized = maximized;
        config
    }

    #[test]
    fn a_sane_saved_placement_reopens_physical() {
        let placement = placement(&config(100., 50., 1200., 700., true)).expect("a placement");
        assert_eq!(placement.position, (100, 50));
        assert_eq!(placement.content_size, (1800, 1050));
        assert!(placement.maximized);
    }

    #[test]
    fn an_insane_saved_placement_is_dropped() {
        assert!(placement(&config(0., 0., 10., 700., false)).is_none());
        let mut bad = config(0., 0., 1200., 700., false);
        bad.window_bounds.as_mut().unwrap().x = f32::NAN;
        assert!(placement(&bad).is_none());
    }

    #[test]
    fn remember_keeps_the_windowed_bounds_of_a_maximized_window() {
        let mut placement = placement(&config(100., 50., 1200., 700., true)).expect("a placement");
        // Maximized: the visible rect is the whole screen, the restore rect is the window's.
        placement.content_size = (2880, 1620);
        placement.restore = Some(((100, 50), (1800, 1050)));
        let (geometry, maximized) = remember(&placement).expect("remembered");
        assert!(maximized);
        assert_eq!((geometry.x, geometry.y), (100., 50.));
        assert_eq!((geometry.width, geometry.height), (1200., 700.));
        assert_eq!(geometry.scale, Some(1.5));
    }

    #[test]
    fn remember_skips_fullscreen_and_minimized() {
        let mut placement = placement(&config(100., 50., 1200., 700., false)).expect("a placement");
        placement.full_screen = true;
        assert!(remember(&placement).is_none());
        placement.full_screen = false;
        placement.minimized = true;
        assert!(remember(&placement).is_none());
    }
}
