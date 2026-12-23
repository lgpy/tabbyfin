//! What a shell's `main` does before its window: the player's own process, and the log.

use std::path::Path;

use tabbyfin_core::config;
use tracing_subscriber::fmt::FormatFields;
use tracing_subscriber::fmt::format::{DefaultFields, Writer};
use tracing_subscriber::layer::Layered;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{EnvFilter, Layer, Registry};

/// Daily log files kept in [`config::log_dir`].
const LOG_FILES_KEPT: usize = 7;

/// Keeps the log file's writer going: dropping it flushes and stops the writer.
pub type LogGuard = tracing_appender::non_blocking::WorkerGuard;

/// Where the log goes besides the file.
pub type Terminal = Box<dyn Layer<Layered<EnvFilter, Registry>> + Send + Sync>;

/// A desktop executable is also the player host process (`player::host`), started again with an
/// argument that says so: call this first in `main`. In that process it plays, and never returns.
pub fn run_player_host() {
    if !player::is_host_process() {
        return;
    }
    // Plain lines on stderr, which the app reads and logs (with its own timestamps) under the
    // `player` target.
    tracing_subscriber::fmt()
        .with_env_filter(filter())
        .with_ansi(false)
        .without_time()
        .with_writer(std::io::stderr)
        .init();
    std::process::exit(player::host::run());
}

fn filter() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
}

/// Logs to stderr and a daily file. See [`init_logging_to`].
pub fn init_logging() -> Option<LogGuard> {
    init_logging_to(tracing_subscriber::fmt::layer().with_writer(std::io::stderr).boxed())
}

/// Logs to `terminal` and to a daily file (release builds on Windows have no console, so the
/// file is what bug reports can attach). `RUST_LOG` sets the filter; the default is `info`. Keep
/// the returned guard alive.
pub fn init_logging_to(terminal: Terminal) -> Option<LogGuard> {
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
            let layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .fmt_fields(PlainFields)
                .with_writer(writer);
            (Some(layer), Some(guard), None)
        }
        Err(err) => (None, None, Some(err)),
    };
    tracing_subscriber::registry()
        .with(filter())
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

impl<'writer> FormatFields<'writer> for PlainFields {
    fn format_fields<R: tracing_subscriber::field::RecordFields>(
        &self,
        writer: Writer<'writer>,
        fields: R,
    ) -> std::fmt::Result {
        DefaultFields::new().format_fields(writer, fields)
    }
}

/// Points the config, the log, the downloads and mpv's fonts at a phone app's folders, which
/// `directories` knows nothing of. `external` is the app's own folder on shared storage, with
/// the room for films; without one, downloads go in `files` too. Call it before any other thread
/// of the app's starts.
pub fn use_folders(files: &Path, external: Option<&Path>) {
    // libass (mpv's subtitles) finds the system's fonts through fontconfig, which has no
    // configuration on Android: point it at one listing them, as Findroid does.
    let fonts = files.join("fonts.conf");
    if let Err(err) = std::fs::write(&fonts, fonts_conf(&files.join("fontconfig-cache"))) {
        eprintln!("couldn't write {}: {err}", fonts.display());
    }
    // SAFETY: the caller starts no thread before this; nothing reads them meanwhile.
    unsafe {
        std::env::set_var("TABBYFIN_CONFIG_DIR", files);
        std::env::set_var("FONTCONFIG_FILE", &fonts);
        if let Some(external) = external {
            std::env::set_var("TABBYFIN_DOWNLOADS_DIR", external.join("downloads"));
        }
    }
}

/// A fontconfig configuration for the system's fonts on Android, with its cache in `cache`.
fn fonts_conf(cache: &Path) -> String {
    format!(
        r#"<fontconfig>
    <dir>/system/fonts/</dir>
    <dir>/product/fonts/</dir>
    <cachedir>{}</cachedir>
    <alias><family>serif</family><prefer><family>Noto Serif</family></prefer></alias>
    <alias><family>sans-serif</family><prefer><family>Roboto</family><family>Noto Sans</family></prefer></alias>
    <alias><family>monospace</family><prefer><family>Droid Sans Mono</family></prefer></alias>
</fontconfig>
"#,
        cache.display()
    )
}
