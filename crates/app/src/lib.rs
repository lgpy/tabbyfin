//! The app. `main.rs` runs it on the desktop ([`run`]); Android loads it as a shared library
//! and starts it through Rune's Android host (docs/android.md).

// Every module of the app is declared here.
#[cfg(target_os = "android")]
mod android;
mod app;
mod browse;
mod cast;
mod config;
mod credentials;
#[cfg(debug_assertions)]
mod debug;
// The desktop integrations (media controls, keeping the display awake): each OS module
// exists only on its own platform, and Android has none of them (the player page keeps
// its own screen on), so the module does not exist there at all.
#[cfg(not(target_os = "android"))]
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
    #[cfg(windows)]
    window::become_dpi_aware();
    start();
}

/// Starts the app on the desktop and on Android (through Rune's host, [`android_start`]):
/// logging, the config, and the one window. Android differs only in having no saved
/// placement to restore and in a transparent surface, so the video's SurfaceView under it
/// (docs/android.md, *Decision*) shows wherever the app draws nothing.
fn start() {
    let _log_guard = init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting tabbyfin");

    let config = config::Config::load();
    // The saved language from the first frame (Settings re-applies it on change).
    crate::i18n::apply(crate::i18n::resolve(config.language));
    #[cfg(not(target_os = "android"))]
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
        .on_close(app::on_close)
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
    #[cfg(not(target_os = "android"))]
    if let Some(placement) = placement {
        builder = builder.window_placement(placement);
    }
    #[cfg(target_os = "android")]
    {
        builder = builder.window_options(rune::WindowOptions {
            transparent: true,
            ..Default::default()
        });
    }
    builder.init(move || app::State::new(config, hwnd_slot)).run();
}

/// Android's entry, run by Rune's host when the `RuneView` initializes (`nativeInit`).
/// `MainActivity` has already loaded the library, handed this module the JavaVM and the
/// app's directories through `android::init`, and only then built that view, so the config
/// this reads is the one in the app's private storage (docs/android.md).
#[cfg(target_os = "android")]
pub fn android_start() {
    start();
}

/// Loads Rune's JNI host (`dev.rune.RuneView`'s natives, with [`android_start`] as the entry
/// it runs at RuneView init) and registers `MainActivity`'s own natives (`android.rs`).
/// Writing this ourselves, instead of `rune::android_main!`, is what gets the JavaVM stored
/// and the directories handed over before that entry runs.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut std::ffi::c_void, _reserved: *mut std::ffi::c_void) -> i32 {
    // SAFETY: ART passes a valid `JavaVM*` to `JNI_OnLoad` when loading this library.
    let rc = unsafe { rune::__android::jni_on_load(vm, android_start) };
    if rc != jni_sys::JNI_VERSION_1_6 {
        return rc;
    }
    android::set_vm(vm);
    let vm = vm.cast::<jni_sys::JavaVM>();
    let mut env_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `vm` is non-null and valid per the caller contract above.
    let get_rc = unsafe { ((**vm).v1_2.GetEnv)(vm, &mut env_ptr, jni_sys::JNI_VERSION_1_6) };
    if get_rc != jni_sys::JNI_OK || env_ptr.is_null() {
        return jni_sys::JNI_ERR;
    }
    // SAFETY: `env_ptr` is a valid `JNIEnv` for this thread, per `GetEnv` just above.
    let rc = unsafe { android::register_natives(env_ptr.cast::<jni_sys::JNIEnv>()) };
    // `register_natives` answers JNI_OK/JNI_ERR; ART wants the version back from here.
    if rc != jni_sys::JNI_OK {
        return jni_sys::JNI_ERR;
    }
    jni_sys::JNI_VERSION_1_6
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
