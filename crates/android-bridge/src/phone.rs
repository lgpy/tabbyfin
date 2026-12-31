//! The app's start on Android, and what the engine asks of the phone.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use tabbyfin_core::config::{self, Config};
use tabbyfin_core::language::Language;
use tabbyfin_engine::downloads::Activity;
use tabbyfin_engine::platform::{self, Platform};

/// What Kotlin does for the engine. Called on the engine's threads.
#[uniffi::export(with_foreign)]
pub trait Phone: Send + Sync {
    /// Sets the media volume, in percent. A change by any means comes back through
    /// [`system_volume_changed`].
    fn set_system_volume(&self, percent: f64);

    /// Shows or updates the notice that keeps downloads running in the background, or with
    /// `None` takes it away.
    fn downloads_notice(&self, notice: Option<DownloadsNotice>);

    /// Holds or lets go of the Wi-Fi multicast lock that finding cast devices needs.
    fn multicast_lock(&self, held: bool);
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadsNotice {
    pub title: String,
    pub text: String,
    /// From 0 to 1; `None` while it isn't known.
    pub progress: Option<f32>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Start {
    /// The app's private files, where the config and the log go.
    pub files_dir: String,
    /// The app's own folder on shared storage, for downloads.
    pub external_dir: Option<String>,
    /// The phone's model, which the server shows as the device's name.
    pub device_name: String,
    /// The phone's languages as tags, the preferred first.
    pub languages: Vec<String>,
    /// The media volume, in percent.
    pub volume: f64,
}

struct Volume {
    percent: f64,
    changed: bool,
}

static VOLUME: Mutex<Volume> = Mutex::new(Volume {
    percent: 100.0,
    changed: false,
});

fn volume() -> std::sync::MutexGuard<'static, Volume> {
    VOLUME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts the app: call it once, before anything else here, with no other thread of the app's
/// running yet.
#[uniffi::export]
pub fn start(with: Start, phone: Arc<dyn Phone>) {
    config::set_platform_caps(config::PlatformCaps::ANDROID);
    tabbyfin_engine::startup::use_folders(Path::new(&with.files_dir), with.external_dir.as_deref().map(Path::new));
    start_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting tabbyfin");
    volume().percent = with.volume;
    platform::install(Engine {
        device_name: with.device_name,
        phone,
    });
    let chosen = Config::load().language;
    tabbyfin_i18n::apply(chosen.unwrap_or_else(|| Language::system_from(&with.languages)));
}

/// The media volume changed, by its keys or anything else.
#[uniffi::export]
pub fn system_volume_changed(percent: f64) {
    *volume() = Volume { percent, changed: true };
}

/// Whether the network is unmetered, for downloads that wait for Wi-Fi.
#[uniffi::export]
pub fn network_changed(unmetered: bool) {
    tabbyfin_engine::downloads::set_unmetered(unmetered);
}

fn start_logging() {
    // The log's writer lives as long as the process.
    #[cfg(target_os = "android")]
    std::mem::forget(tabbyfin_engine::startup::init_logging_to(Box::new(
        paranoid_android::layer("tabbyfin").with_ansi(false),
    )));
}

struct Engine {
    device_name: String,
    phone: Arc<dyn Phone>,
}

impl Platform for Engine {
    fn system_volume(&self) -> Option<f64> {
        Some(volume().percent)
    }

    fn take_system_volume(&self) -> Option<f64> {
        let mut volume = volume();
        std::mem::take(&mut volume.changed).then_some(volume.percent)
    }

    fn set_system_volume(&self, percent: f64) {
        self.phone.set_system_volume(percent);
    }

    fn downloads_notice(&self, activity: Option<&Activity>) {
        self.phone.downloads_notice(activity.map(|activity| DownloadsNotice {
            title: activity.title.clone(),
            text: activity.text.clone(),
            progress: activity.progress,
        }));
    }

    fn multicast_lock(&self, held: bool) {
        self.phone.multicast_lock(held);
    }

    fn device_name(&self) -> Option<String> {
        Some(self.device_name.clone()).filter(|name| !name.is_empty())
    }
}
