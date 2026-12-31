//! What the engine needs from the operating system where it isn't the same everywhere: a phone's
//! own media volume, its notice for running downloads, its multicast lock and its model name.
//! A desktop needs none of it and installs nothing.

use std::sync::OnceLock;

pub trait Platform: Send + Sync {
    /// The media volume in percent (0-100), where the system owns it.
    fn system_volume(&self) -> Option<f64> {
        None
    }

    /// The media volume, if it changed since the last call.
    fn take_system_volume(&self) -> Option<f64> {
        None
    }

    fn set_system_volume(&self, _percent: f64) {}

    /// Shows, updates or (`None`) takes away the notice that keeps downloads running in the
    /// background. Called from the download workers, in order.
    fn downloads_notice(&self, _activity: Option<&crate::downloads::Activity>) {}

    /// Holds or lets go of what finding cast devices needs.
    fn multicast_lock(&self, _held: bool) {}

    /// The device's name for the server, where it isn't the host's.
    fn device_name(&self) -> Option<String> {
        None
    }
}

struct Desktop;

impl Platform for Desktop {}

static PLATFORM: OnceLock<Box<dyn Platform>> = OnceLock::new();

/// Installs the shell's platform, before the first session. Only the first call counts.
pub fn install(platform: impl Platform + 'static) {
    let _ = PLATFORM.set(Box::new(platform));
}

pub(crate) fn get() -> &'static dyn Platform {
    PLATFORM.get().map_or(&Desktop, |platform| &**platform)
}
