//! The app. `main.rs` runs it on the desktop ([`run`]); Android loads it as a shared library
//! and starts it through Rune's Android host (docs/android.md).

// Every module of the app is declared here.
mod app;
mod browse;
mod cast;
mod config;
mod credentials;
#[cfg(debug_assertions)]
mod debug;
mod desktop;
mod downloads;
mod i18n;
mod images;
mod info;
mod item_menu;
mod keyboard;
mod keys;
mod layout;
mod live;
mod local_queue;
mod localtime;
mod markers;
mod motion;
mod nav;
mod playback;
mod remote;
mod runtime;
mod services;
mod session;
mod smooth_scroll;
mod spoilers;
mod syncplay;
mod task;
mod theme;
mod toasts;
mod track_languages;
mod tracks;
mod trickplay;
mod update;
mod views;
mod widgets;
mod window;
// The UI tests: Rune driven headless through its runtime and AccessKit trees (debug builds'
// tests only). Being rewritten onto the new harness; ConfigDir already moved.
#[cfg(test)]
mod ui_tests;

use std::sync::{Arc, Mutex};

use rune::{AppSpec, raw_window_handle::RawWindowHandle};
use tracing_subscriber::EnvFilter;

/// Daily log files kept in [`config::log_dir`].
const LOG_FILES_KEPT: usize = 7;

/// Logs to stderr and to a daily file (release builds on Windows have no console, so the file
/// is what bug reports can attach). `RUST_LOG` sets the filter; the default is `info`. Keep the
/// returned guard alive: dropping it flushes and stops the file writer.
fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::prelude::*;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // The appender prunes old files on start and complains if the folder doesn't exist yet.
    let _ = std::fs::create_dir_all(config::log_dir());
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("tabbyfin")
        .filename_suffix("log")
        .max_log_files(LOG_FILES_KEPT)
        .build(config::log_dir());
    let (file_layer, guard, file_error) = match file {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (
                Some(
                    tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .fmt_fields(PlainFields)
                        .with_writer(writer),
                ),
                Some(guard),
                None,
            )
        }
        Err(err) => (None, None, Some(err)),
    };
    // Android has no terminal; its log is logcat (`adb logcat -s tabbyfin`).
    #[cfg(not(target_os = "android"))]
    let terminal = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
    #[cfg(target_os = "android")]
    let terminal = paranoid_android::layer("tabbyfin").with_ansi(false);
    tracing_subscriber::registry()
        .with(filter)
        .with(terminal)
        .with(file_layer)
        .init();
    if let Some(err) = file_error {
        tracing::warn!("not logging to a file in {}: {err}", config::log_dir().display());
    }
    guard
}

/// The default field format, as a type of its own. Layers cache formatted span fields by
/// formatter type, so with a shared type the file would get the terminal layer's colour codes.
struct PlainFields;

impl<'writer> tracing_subscriber::fmt::FormatFields<'writer> for PlainFields {
    fn format_fields<R: tracing_subscriber::field::RecordFields>(
        &self,
        writer: tracing_subscriber::fmt::format::Writer<'writer>,
        fields: R,
    ) -> std::fmt::Result {
        tracing_subscriber::fmt::format::DefaultFields::new().format_fields(writer, fields)
    }
}

/// The bundled fonts: Inter for the sans slot, IBM Plex Mono for mono, and the two Material
/// Symbols fonts the icons are drawn from (see theme::text).
const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../assets/fonts/MaterialSymbolsRounded.ttf"),
    include_bytes!("../assets/fonts/MaterialSymbolsRoundedFilled.ttf"),
];

/// The desktop app: `main`.
pub fn run() {
    // This executable is also the player host process (`::player::host`).
    if ::player::is_host_process() {
        init_host_logging();
        std::process::exit(::player::host::run());
    }
    let _log_guard = init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting tabbyfin");

    #[cfg(windows)]
    window::become_dpi_aware();
    let config = config::Config::load();
    let placement = window::placement(&config);
    let scheme = theme::color_scheme(&config);
    let hwnd_slot: Arc<Mutex<Option<usize>>> = Arc::new(Mutex::new(None));
    let hwnd_hook = hwnd_slot.clone();
    let spec = AppSpec {
        fonts: FONTS,
        families: ("Inter", "IBM Plex Mono"),
        setup: Some(app::setup),
        poll: Some(app::poll),
        min_size: Some(window::MIN_SIZE),
        ..AppSpec::new(
            "Tabbyfin",
            window::DEFAULT_SIZE,
            || unreachable!("the state comes from App::init below"),
            app::view,
        )
    };
    let mut builder = rune::App::new(spec)
        .color_scheme(scheme)
        .app_id(window::app_id())
        .media_keys()
        .on_key_capture(app::on_key_capture)
        .on_placement(app::on_placement)
        .on_window(move |window| {
            let hwnd = window
                .with_raw_handle(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(win) => win.hwnd.get() as usize,
                    _ => 0,
                })
                .unwrap_or(0);
            if hwnd != 0
                && let Ok(mut slot) = hwnd_hook.lock()
            {
                *slot = Some(hwnd);
            }
        });
    if let Some(placement) = placement {
        builder = builder.window_placement(placement);
    }
    builder.init(move || app::State::new(config, hwnd_slot)).run();
}

/// Logging in the player host process: plain lines on stderr, which the app reads and logs
/// (with its own timestamps) under the `player` target.
fn init_host_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .without_time()
        .with_writer(std::io::stderr)
        .init();
}