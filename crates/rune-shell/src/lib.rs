//! The production Rune desktop shell: server-address + password sign-in and the saved-account
//! picker, as a separate binary running beside the egui app and sharing its on-disk state.
//!
//! What it does: probes a typed server address (`server_probe::candidates`/`probe`), signs in
//! with a username and password (`session::sign_in_with_password`) through real Rune text
//! elements, persists the sign-in (`persist_sign_in`) under the same credential service name,
//! account keys and config files the egui app uses, and on
//! launch restores a saved session (`Config::load` → token load → `restore_session` with
//! `classify_restore_failure`), so a sign-in either shell made is recognized by both. When
//! launch finds saved accounts but no current account to restore, a picker lists them — each
//! *user on server*, pressed to restore that account through the same launch logic — with a
//! *Use another server* way back to the address field.
//!
//! Signed in, it browses: Home, a library's grid and an item's page (`browse`).
//!
//! What it deliberately does not do (later slices): playback, search, favorites, settings,
//! signing out or forgetting an account, Quick Connect, offline reconnect UI, startup-progress
//! rendering. The egui app remains the only way to watch anything; rollback is deleting this
//! crate.
//!
//! Shared-state contract with the egui app (see `credentials.rs` and `session.rs`): the
//! credential service name `"tabbyfin"`, core-computed account keys, the `accounts.toml` /
//! `config.toml` files under the same config directory, and the same client identity.
//!
//! Windowed testing: `TABBYFIN_CREDENTIAL_STORE=file` isolates the credential store to the file
//! fallback under the config directory (`TABBYFIN_CONFIG_DIR` isolates that too), so a test
//! sign-in never writes the real OS credential store shared with the egui app. The mode stores
//! tokens as plaintext files and is intended for isolated testing only — see `credentials.rs`.
//!
//! Localization: every string renders through `tabbyfin-i18n`'s `tr!`, so this shell shows the
//! same translations as the egui app. As that crate's docs require, a shell invoking `tr!` keeps
//! its own `i18n.toml` — this crate's pins `fallback_language = "en"`, `domain = "tabbyfin"`
//! (the catalogs' file name, not this package's name) and `[fluent] assets_dir = "../i18n/i18n"`
//! pointing at the shared `crates/i18n/i18n` catalogs, so the compile-time `fl!` check reads the
//! same files. Discovering the operating system's locales stays in this shell (`system` below).

#[allow(
    dead_code,
    reason = "Settings and Downloads open from the account menu, which isn't here yet"
)]
mod browse;
pub mod credentials;
mod pictures;
mod scene;
mod screens;
mod theme;
#[allow(
    dead_code,
    unused_imports,
    reason = "the pages still to come use the rest of the components"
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
