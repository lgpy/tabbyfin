//! Tabbyfin on the desktop, drawn with Rune (`docs/rune-shell.md`).
//!
//! `screens` signs in and restores accounts; `browse` is every page behind that, the player
//! included; `ui` is what they're built from. What a session does (playback, downloads,
//! SyncPlay, casting) is `tabbyfin-engine`'s, and the rules under it `tabbyfin-core`'s.
//!
//! The egui app the comments mention is the one before this (0.4.0 and older). This one still
//! reads its config folder, accounts and credentials (`credentials.rs`), so an update keeps them.
//!
//! For tests on a real screen, `TABBYFIN_CONFIG_DIR` moves the config folder and
//! `TABBYFIN_CREDENTIAL_STORE=file` keeps tokens in it, as plain text, away from the system's
//! credential store.
//!
//! Every string goes through `tabbyfin-i18n`'s `tr!`; this crate's `i18n.toml` points its
//! compile-time check at the shared catalogs.

mod browse;
pub mod credentials;
mod pictures;
mod scene;
mod screens;
mod theme;
#[cfg_attr(
    not(feature = "snap"),
    allow(dead_code, unused_imports, reason = "only the gallery shows some of the components")
)]
mod ui;
mod video;
mod window;

use tabbyfin_core::config::{Config, PlatformCaps, set_platform_caps};
use tabbyfin_i18n::Language;

pub use screens::{Screen, State, spec};

/// The production entry: platform capabilities, the interface's language, then the window.
pub fn run() {
    tabbyfin_engine::startup::run_player_host();
    let _log_guard = tabbyfin_engine::startup::init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting tabbyfin");
    // The first task otherwise builds the core's Tokio runtime inside a button press.
    std::thread::spawn(|| tabbyfin_core::runtime::detach(async {}));
    set_platform_caps(PlatformCaps::DESKTOP);
    let config = Config::load();
    tabbyfin_i18n::apply(config.language.unwrap_or_else(system));
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    let app = rune::App::new(spec())
        .app_id(app_id())
        .on_window(window::opened)
        .on_placement(screens::moved)
        .on_close(screens::quit)
        .on_quit(screens::quit);
    let app = match window::launch(&config) {
        Some(placement) => app.window_placement(placement),
        None => app.centered(),
    };
    // A snapshot waits for what the page still loads.
    #[cfg(feature = "snap")]
    let app = app.settle_ready(std::time::Duration::from_secs(20), State::settled);
    app.run();
}

/// The Wayland app id (the class on X11), which desktops match to the installed .desktop file. A
/// Flatpak installs it under the app's id, which it sets as `FLATPAK_ID`.
fn app_id() -> String {
    std::env::var("FLATPAK_ID")
        .ok()
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| "tabbyfin".to_owned())
}

/// The first of the system's preferred languages the app has, else English. Tests always get
/// English, whatever the machine running them speaks. The OS locale list stays in this shell.
fn system() -> Language {
    if cfg!(test) {
        return Language::English;
    }
    Language::system_from(sys_locale::get_locales())
}

#[cfg(test)]
pub(crate) mod test_env {
    //! Test-only serialization for process-wide environment mutations. `TABBYFIN_CONFIG_DIR`
    //! and `TABBYFIN_CREDENTIAL_STORE` are process-wide: every test module that sets one holds
    //! this single mutex for as long as the variable is set, so two modules never race on the
    //! same variable through different mutexes.
    pub static MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());
}
