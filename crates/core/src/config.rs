//! Persistent app settings, stored as TOML in the platform config dir, and the sign-ins in
//! `accounts.toml` beside it (see [`SignIns`]). Never holds secrets: access tokens live in
//! [`crate::credentials`].

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::markers::SegmentKind;
pub use crate::markers::{SkipAction, SkipActions};
use crate::playback::VolumeOwner;

/// Platform behavior that differs between shells. Shells set this once before the first config
/// load; deterministic tests pass it directly to the `_with` methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCaps {
    pub wifi_only_applies: bool,
    pub volume_boost_allowed: bool,
    pub volume_owner: VolumeOwner,
}

impl PlatformCaps {
    pub const DESKTOP: Self = Self {
        wifi_only_applies: false,
        volume_boost_allowed: true,
        volume_owner: VolumeOwner::Player,
    };
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub const ANDROID: Self = Self {
        wifi_only_applies: true,
        volume_boost_allowed: false,
        volume_owner: VolumeOwner::SystemStream,
    };
}

static PLATFORM_CAPS: OnceLock<PlatformCaps> = OnceLock::new();

/// Sets the process-wide capabilities used by the legacy no-arg config methods. Calling again
/// with the same value is harmless; changing them after initialization is a programming error.
/// If a shell does not set them, the desktop value preserves the existing desktop/test behavior.
pub fn set_platform_caps(caps: PlatformCaps) {
    let current = PLATFORM_CAPS.get_or_init(|| caps);
    assert_eq!(
        *current, caps,
        "platform capabilities must not change during the process"
    );
}

/// The process-wide capabilities used by legacy no-arg config methods and shell adapters.
pub fn platform_caps() -> PlatformCaps {
    PLATFORM_CAPS.get().copied().unwrap_or(PlatformCaps::DESKTOP)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    /// Generated once per install. Jellyfin ties sessions to it. Written here for builds that
    /// predate `accounts.toml`, which is the one read.
    pub device_id: String,
    /// The account restored at launch: the one used last, until it signs out. A copy: see
    /// [`SignIns`], which is what [`Config::load`] reads.
    pub server: Option<SavedServer>,
    /// Saved sign-ins, most recently used first. Their tokens are in the credential store. A
    /// copy too: see [`SignIns`].
    #[serde(default)]
    pub accounts: Vec<SavedServer>,
    /// Player volume in percent, remembered between sessions.
    #[serde(default)]
    pub volume: Option<f64>,
    /// Light, dark, or following the system.
    #[serde(default)]
    pub theme: ThemePreference,
    /// Text size in percent of the normal size. `None` follows the system's setting.
    #[serde(default)]
    pub text_size: Option<u16>,
    /// The player's clock shows the time left instead of the time played. `None` means no.
    #[serde(default)]
    pub show_remaining_time: Option<bool>,
    /// Look for a newer release on launch. `None` means yes.
    #[serde(default)]
    pub check_for_updates: Option<bool>,
    /// When the update check last ran, in seconds since the Unix epoch.
    #[serde(default)]
    pub update_checked_at: Option<u64>,
    /// Text subtitle colour. `None` means white.
    #[serde(default)]
    pub subtitle_color: Option<SubtitleColor>,
    /// Text subtitle outline or box. `None` means an outline.
    #[serde(default)]
    pub subtitle_style: Option<SubtitleStyle>,
    /// Subtitle size from the player's settings menu, 1.0 being the subtitles' own. `None`
    /// means 1.0.
    #[serde(default)]
    pub subtitle_scale: Option<f64>,
    /// Where subtitles sit, as mpv's `sub-pos`: a percentage of the picture's height from the
    /// top, so 100 is the bottom and less is higher. `None` means 100. Set in Settings and in
    /// the player's menu, like the size.
    #[serde(default)]
    pub subtitle_position: Option<u8>,
    /// After a LAPSE sync, select the corrected track and remember it for the next play of the
    /// item. `None` means yes.
    #[serde(default)]
    pub subtitle_sync_auto_select: Option<bool>,
    /// Clear a manual subtitle delay when the corrected track is selected. `None` means yes: the
    /// delay made up for the old file's timing. Audio delay is never touched.
    #[serde(default)]
    pub subtitle_sync_reset_delay: Option<bool>,
    /// The player on Android: Media3 or mpv. `None` means Media3. mpv everywhere else.
    #[serde(default)]
    pub android_player: Option<AndroidPlayer>,
    /// Android: downloads wait while the phone has no unmetered network (Wi-Fi, Ethernet).
    /// `None` means yes. Never on elsewhere, where the network isn't known to be metered.
    #[serde(default)]
    pub download_wifi_only: Option<bool>,
    /// Bits per second; the server transcodes anything above it. `None` means no limit.
    #[serde(default)]
    pub max_streaming_bitrate: Option<u64>,
    /// Measure the connection before playing and cap the bitrate to it, instead of
    /// `max_streaming_bitrate`. `None` means no.
    #[serde(default)]
    pub automatic_bitrate: Option<bool>,
    /// Ask for HEVC rather than H.264 when the server transcodes (if it allows HEVC encoding).
    /// `None` means no.
    #[serde(default)]
    pub prefer_hevc: Option<bool>,
    /// Ask for AV1 rather than H.264 when the server transcodes (if it allows AV1 encoding),
    /// ahead of HEVC when both are on. `None` means no.
    #[serde(default)]
    pub prefer_av1: Option<bool>,
    /// The Chromecast cast to last (its mDNS `id`), listed first in the cast panel.
    #[serde(default)]
    pub cast_device: Option<String>,
    /// Bits per second, sent to the Chromecast receiver as its `maxBitrate`. `None` leaves it
    /// to the receiver, which measures the connection itself.
    #[serde(default)]
    pub cast_max_bitrate: Option<u64>,
    /// The audio output's mpv device name (`audio-device`). `None` is automatic. A device
    /// that's gone plays through the automatic one.
    #[serde(default)]
    pub audio_device: Option<String>,
    /// The channel layout sent to the device. `None` is automatic (mpv's `auto-safe`).
    #[serde(default)]
    pub audio_channels: Option<crate::Channels>,
    /// Formats passed through to a receiver undecoded. `None` means no, for each.
    #[serde(default)]
    pub passthrough_ac3: Option<bool>,
    #[serde(default)]
    pub passthrough_eac3: Option<bool>,
    #[serde(default)]
    pub passthrough_dts: Option<bool>,
    #[serde(default)]
    pub passthrough_dts_hd: Option<bool>,
    #[serde(default)]
    pub passthrough_truehd: Option<bool>,
    /// Exclusive access to the audio device, where the output has such a mode. `None` means no.
    #[serde(default)]
    pub audio_exclusive: Option<bool>,
    /// Let the volume go past 100% (mpv's boost, up to `crate::MAX_VOLUME`), which can
    /// distort. `None` means no.
    #[serde(default)]
    pub volume_boost: Option<bool>,
    /// Play the next episode when one ends. `None` means yes.
    #[serde(default)]
    pub autoplay_next_episode: Option<bool>,
    /// Seconds a seek key, skip button or double tap jumps: 5, 10, 15 or 30. `None` means 10.
    #[serde(default)]
    pub seek_step: Option<u32>,
    /// The speed playback starts at, one of the player menu's. `None` means 1.0.
    #[serde(default)]
    pub default_speed: Option<f64>,
    /// The old "skip intros and recaps automatically" switch. Only read: [`Config::load`] turns
    /// it into [`Config::skip_actions`] and it's never written back.
    #[serde(default, skip_serializing)]
    pub auto_skip_intro: Option<bool>,
    /// What the player does at each kind of segment (intro, credits…).
    #[serde(default, skip_serializing_if = "SkipActions::is_default")]
    pub skip_actions: SkipActions,
    /// What Home shows (Settings → Home).
    #[serde(default, skip_serializing_if = "HomeSettings::is_default")]
    pub home: HomeSettings,
    /// Animations, smooth scrolling included. `None` means on.
    #[serde(default)]
    pub animations: Option<bool>,
    /// Unwatched episodes show a blurred picture and no summary in lists (`spoilers.rs`).
    /// `None` means off.
    #[serde(default)]
    pub hide_spoilers: Option<bool>,
    /// The interface's language. `None` lets the shell follow the system's.
    #[serde(default)]
    pub language: Option<crate::Language>,
    /// Language defaults for tracks on this device, independent of the interface language.
    #[serde(default)]
    pub track_languages: crate::track_languages::TrackLanguages,
    /// UI zoom from Ctrl+= and Ctrl+-, 1.0 being 100%. `None` means 1.0.
    #[serde(default)]
    pub ui_zoom: Option<f32>,
    /// The playback in progress, saved every few seconds. Still set on launch means the app
    /// didn't exit cleanly (e.g. mpv or a driver crashed), so its stop gets reported then.
    #[serde(default)]
    pub unfinished_playback: Option<UnfinishedPlayback>,
    /// Sort and filter per library, by library id.
    #[serde(default)]
    pub library_views: BTreeMap<String, LibraryView>,
    /// What was searched for lately, newest first, for the search page's recent pills
    /// ([`RECENT_SEARCHES`] at most).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_searches: Vec<String>,
    /// The main window's last placement (frame position, content size and scale factor);
    /// restored at launch when it still lands on a display.
    #[serde(default)]
    pub window_bounds: Option<WindowGeometry>,
    /// Whether the main window was maximized; restored on top of `window_bounds`.
    #[serde(default)]
    pub window_maximized: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// Follows the system's light or dark appearance, also when it changes.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleColor {
    #[default]
    White,
    Yellow,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleStyle {
    /// A dark outline and shadow, mpv's default.
    #[default]
    Outline,
    /// A translucent dark box behind the text.
    Box,
}

/// What Home shows, set in Settings → Home on this device: the app's own layout, whatever the
/// account's Jellyfin profile says about the web client's Home.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeSettings {
    /// Leave films and shows already watched out of Latest (and the hero's new items). `None`
    /// means yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_watched_in_latest: Option<bool>,
    /// The libraries, by id, left out of Latest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub latest_hidden: Vec<String>,
}

impl HomeSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn hide_watched_in_latest(&self) -> bool {
        self.hide_watched_in_latest.unwrap_or(true)
    }
}

/// The player on Android (docs/android.md, *Decision*).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AndroidPlayer {
    /// Media3's ExoPlayer: Android's own decoders, HDR, the least power at 4K.
    #[default]
    Media3,
    /// mpv: ASS subtitles with their styling, and what Android's decoders can't play.
    Mpv,
}

impl AndroidPlayer {
    pub fn engine(self) -> crate::Engine {
        match self {
            AndroidPlayer::Media3 => crate::Engine::Media3,
            AndroidPlayer::Mpv => crate::Engine::Mpv,
        }
    }
}

/// The main window's last placement: the frame's top-left in physical pixels (or in points in
/// configs saved before `scale`), the content area's size in OS points, and the scale factor the
/// position was measured at.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The monitor scale factor `x` and `y` were saved with. `None` in configs from before it
    /// was kept, whose position is in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfinishedPlayback {
    /// The account that was playing ([`SavedServer::credential_account`]); only that one
    /// reports the stop. Missing in configs from before multiple accounts.
    #[serde(default)]
    pub account: Option<String>,
    pub item_id: String,
    pub media_source_id: String,
    pub play_session_id: Option<String>,
    pub position_ticks: i64,
}

/// How a library grid is sorted and filtered. Keys are the library page's own names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryView {
    pub sort: String,
    pub descending: bool,
    pub filter: String,
    /// Genre names: items with all of them show (and with all of the tags, when those are set
    /// too). Empty shows everything.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Genres and tags whose items are left out, whatever else they have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_tags: Vec<String>,
    /// An official rating (PG-13…); `None` shows every rating.
    #[serde(default)]
    pub rating: Option<String>,
    /// The ratings earlier versions ticked any number of; [`LibraryView::upgrade`] keeps the
    /// first as `rating`.
    #[serde(default, skip_serializing)]
    pub ratings: Vec<String>,
    /// The one genre earlier versions saved; [`LibraryView::upgrade`] moves it to `genres`.
    #[serde(default, skip_serializing)]
    pub genre: Option<String>,
    /// A year ("2024") or a decade ("2020s"); `None` shows every year.
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub resolution: Option<String>,
}

impl LibraryView {
    /// Moves what older versions saved into the current fields.
    pub fn upgrade(&mut self) {
        if let Some(genre) = self.genre.take()
            && !self.genres.contains(&genre)
        {
            self.genres.push(genre);
        }
        if self.rating.is_none() {
            self.rating = self.ratings.first().cloned();
        }
        self.ratings.clear();
        // Favorites was a progress filter once; it has its own shelf and page now.
        if self.filter == "favorites" {
            self.filter = "all".into();
        }
    }
}

/// A sign-in: a user on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServer {
    pub url: String,
    pub server_id: String,
    pub user_id: String,
    pub username: String,
    /// The server's name, to tell accounts apart. Missing in configs from before multiple
    /// accounts.
    #[serde(default)]
    pub server_name: Option<String>,
}

impl SavedServer {
    /// Key for this sign-in's token in the credential store, and its identity.
    pub fn credential_account(&self) -> String {
        account_key(&self.server_id, &self.user_id)
    }

    /// "dev on tabbyfin dev", or the address without a server name. For logs only: what the UI
    /// shows is the `shell-account-on` message.
    pub fn label(&self) -> String {
        let server = self.server_name.clone().unwrap_or_else(|| self.url.clone());
        format!("{} on {server}", self.username)
    }
}

/// The identity of a user on a server, as [`SavedServer::credential_account`].
pub fn account_key(server_id: &str, user_id: &str) -> String {
    format!("{server_id}/{user_id}")
}

/// Who the app is, in its own file (`accounts.toml` beside the settings): the device id Jellyfin
/// knows it by, the account restored at launch and the ones to offer.
///
/// It's kept apart from [`Config`] so that a settings file losing its way can't sign the app out.
/// Settings change with every version and with every checkout; a build that can't read one
/// replaces it with defaults, which used to take the saved accounts with it. What's here is a
/// handful of stable fields, so add to it with `#[serde(default)]` and expect to read files
/// written by older builds.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SignIns {
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    server: Option<SavedServer>,
    #[serde(default)]
    accounts: Vec<SavedServer>,
}

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "tabbyfin")
}

/// The folder everything goes under instead of the platform's: `TABBYFIN_CONFIG_DIR`. Tests that
/// don't set it get a temporary one, so none of them can touch the developer's own settings.
fn own_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("TABBYFIN_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    // Never in a release, whatever features it was built with.
    if cfg!(all(debug_assertions, any(test, feature = "test-support"))) {
        return Some(std::env::temp_dir().join(format!("tabbyfin-tests-{}", std::process::id())));
    }
    None
}

/// The config folder. `TABBYFIN_CONFIG_DIR` overrides it, e.g. so test runs
/// (`dev/win-run.sh`) don't touch the real sign-in.
pub fn dir() -> PathBuf {
    if let Some(dir) = own_dir() {
        return dir;
    }
    project_dirs()
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".tabbyfin"))
}

/// Log files. Under the config folder when `TABBYFIN_CONFIG_DIR` is set, so test runs keep
/// their logs to themselves; otherwise the platform's local data dir.
pub fn log_dir() -> PathBuf {
    if let Some(dir) = own_dir() {
        return dir.join("logs");
    }
    project_dirs()
        .map(|d| d.data_local_dir().join("logs"))
        .unwrap_or_else(|| PathBuf::from(".tabbyfin/logs"))
}

/// Platform cache dir, for data that can be deleted at any time (e.g. images).
/// The image cache. Under the config folder when `TABBYFIN_CONFIG_DIR` is set, so test runs
/// don't fill the real cache.
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = own_dir() {
        return dir.join("cache");
    }
    project_dirs()
        .map(|d| d.cache_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".tabbyfin/cache"))
}

/// Downloaded media, per account (`downloads.rs`). `TABBYFIN_DOWNLOADS_DIR` when it's set, which
/// on Android `android_main` sets to the app's external files dir (big files belong on shared
/// storage, not in the app's internal data; they still go with the app). Otherwise under the
/// config folder when `TABBYFIN_CONFIG_DIR` is set, so test runs keep their downloads to
/// themselves, and the platform's local data dir without it. Not [`cache_dir`]: a download is
/// the user's file, kept until they remove it, while anything may delete the cache.
pub fn downloads_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TABBYFIN_DOWNLOADS_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = own_dir() {
        return dir.join("downloads");
    }
    project_dirs()
        .map(|d| d.data_local_dir().join("downloads"))
        .unwrap_or_else(|| PathBuf::from(".tabbyfin/downloads"))
}

fn path() -> PathBuf {
    dir().join("config.toml")
}

/// How many searches the config remembers.
pub const RECENT_SEARCHES: usize = 6;

/// The sign-ins' file. See [`SignIns`].
fn sign_ins_path() -> PathBuf {
    dir().join("accounts.toml")
}

/// Serializes writes to the config files, so a synchronous `save` and a background `store`
/// never interleave their temp file write/rename.
static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// The settings as last loaded or saved, and the folder they're from (tests change it): what
/// [`Config::load`] and [`Config::update_store`] answer from, so the frame loop reads no file.
/// Taken after `WRITE_LOCK` where both are needed, and never held while a file is written in the
/// background.
static CACHE: std::sync::Mutex<Option<(PathBuf, Config)>> = std::sync::Mutex::new(None);

fn lock_cache() -> std::sync::MutexGuard<'static, Option<(PathBuf, Config)>> {
    CACHE.lock().unwrap_or_else(|err| err.into_inner())
}

/// The cached settings, if they're from the folder in use.
fn cached(cache: &mut Option<(PathBuf, Config)>) -> Option<&mut Config> {
    let folder = dir();
    cache
        .as_mut()
        .filter(|(from, _)| *from == folder)
        .map(|(_, config)| config)
}

/// Gives every write its own temp file name: nothing can share or overwrite another writer's
/// half-written file.
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Writes `text` aside and renames it over `path`, so a crash mid-write can't leave half a file
/// (which would read as unreadable). Caller holds `WRITE_LOCK`.
fn write_atomic_locked(path: &std::path::Path, text: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(path)).context("creating config dir")?;
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("config.toml");
    let seq = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&temp, text).with_context(|| format!("writing {}", temp.display()))?;
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(err).with_context(|| format!("replacing {}", path.display()));
    }
    Ok(())
}

/// Takes the config write lock, recovering a poisoned mutex: every writer only touches files.
fn lock_writes() -> std::sync::MutexGuard<'static, ()> {
    WRITE_LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

/// Writes `text` as the newest version of `path`: bumps the file's generation so an older
/// background `store` snapshot that hasn't started writing is skipped. Caller holds `WRITE_LOCK`.
fn write_latest_locked(generation: &AtomicU64, path: &std::path::Path, text: &str) -> anyhow::Result<()> {
    generation.fetch_add(1, Ordering::SeqCst);
    write_atomic_locked(path, text)
}

impl Config {
    /// Notes that `term` was searched for: first in the recent searches, any earlier copy of it
    /// (whatever its case) gone, and only the last [`RECENT_SEARCHES`] kept.
    pub fn remember_search(&mut self, term: &str) {
        let term = term.trim();
        if term.is_empty() {
            return;
        }
        let lower = term.to_lowercase();
        self.recent_searches.retain(|recent| recent.to_lowercase() != lower);
        self.recent_searches.insert(0, term.to_owned());
        self.recent_searches.truncate(RECENT_SEARCHES);
    }

    /// Whether downloads wait for Wi-Fi: the setting on Android, never elsewhere.
    pub fn download_wifi_only(&self) -> bool {
        self.download_wifi_only_with(platform_caps())
    }

    /// The Wi-Fi policy for an explicit platform, without reading process-wide state.
    pub fn download_wifi_only_with(&self, caps: PlatformCaps) -> bool {
        caps.wifi_only_applies && self.download_wifi_only.unwrap_or(true)
    }

    /// Whether a sync's corrected track is selected and kept for later plays. The default is on.
    pub fn subtitle_sync_auto_select(&self) -> bool {
        self.subtitle_sync_auto_select.unwrap_or(true)
    }

    /// Whether selecting a corrected track clears the manual subtitle delay. The default is on.
    pub fn subtitle_sync_reset_delay(&self) -> bool {
        self.subtitle_sync_reset_delay.unwrap_or(true)
    }

    /// The audio output's settings for a player.
    /// The most the volume reaches, in percent: 100, or mpv's boost when Settings allows it on
    /// the desktop. Android's players have no boost.
    pub fn volume_max(&self) -> f64 {
        self.volume_max_with(platform_caps())
    }

    /// The volume ceiling for an explicit platform, without reading process-wide state.
    pub fn volume_max_with(&self, caps: PlatformCaps) -> f64 {
        if caps.volume_boost_allowed && self.volume_boost.unwrap_or(false) {
            crate::MAX_VOLUME
        } else {
            100.
        }
    }

    pub fn audio_settings(&self) -> crate::AudioSettings {
        let on = |setting: Option<bool>| setting.unwrap_or(false);
        crate::AudioSettings {
            device: self.audio_device.clone(),
            channels: self.audio_channels.unwrap_or_default(),
            passthrough: crate::Passthrough {
                ac3: on(self.passthrough_ac3),
                eac3: on(self.passthrough_eac3),
                dts: on(self.passthrough_dts),
                dts_hd: on(self.passthrough_dts_hd),
                truehd: on(self.passthrough_truehd),
            },
            exclusive: on(self.audio_exclusive),
        }
    }

    /// Loads the config, creating it (with a fresh device id) if missing or unreadable. Missing
    /// track-language knowledge is seeded from the operating system's locales. Only the first
    /// load reads the files; later ones are what was last loaded or saved.
    pub fn load() -> Self {
        Self::load_with(sys_locale::get_locales)
    }

    /// Loads with an explicit locale provider, for deterministic shells and tests. The provider
    /// is consulted only when the saved track-language knowledge is missing. A background store
    /// still pending is written first, so what was just saved is what's read.
    pub fn load_with<I: IntoIterator<Item = String>>(locales: impl FnOnce() -> I) -> Self {
        if let Some(config) = cached(&mut lock_cache()) {
            return config.clone();
        }
        let _guard = lock_writes();
        let mut cache = lock_cache();
        if let Err(err) = Self::drain_stores_locked() {
            tracing::warn!("failed to save config: {err:#}");
        }
        let config = Self::load_locked(locales);
        *cache = Some((dir(), config.clone()));
        config
    }

    /// Has the next [`Config::load`] read the files again, for a test that wrote them itself.
    #[doc(hidden)]
    pub fn forget_loaded() {
        *lock_cache() = None;
    }

    /// Loads the config while holding `WRITE_LOCK`. Saves only through the locked writers.
    fn load_locked<I: IntoIterator<Item = String>>(locales: impl FnOnce() -> I) -> Self {
        let mut config = match std::fs::read_to_string(path()) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
                // The defaults get saved over it soon (a new device id at once), so keep a copy:
                // the saved accounts are in there.
                let backup = path().with_extension("toml.unreadable");
                let kept = std::fs::write(&backup, &text).is_ok();
                tracing::warn!(
                    "ignoring unreadable config {}{}: {err}",
                    path().display(),
                    if kept {
                        format!(" (kept as {})", backup.display())
                    } else {
                        String::new()
                    }
                );
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        config.list_current_account();
        config.upgrade_skip_actions();
        // The views older versions saved keep their one genre in `genre`, which is never written
        // back out: upgrade them here, before anything saves the config again (the restore, the
        // window's placement and the library pages all save it).
        for view in config.library_views.values_mut() {
            view.upgrade();
        }
        // Who the app is comes from the sign-ins' own file before anything reads it, so a
        // settings file that was reset can't sign the app out.
        let sign_ins_kept = config.adopt_sign_ins();
        let seeded_languages = config.seed_known_languages(locales);
        let needs_device_id = config.device_id.is_empty();
        if needs_device_id {
            config.device_id = uuid::Uuid::new_v4().simple().to_string();
        }
        if (needs_device_id || seeded_languages)
            && let Err(err) = config.save_locked()
        {
            tracing::warn!("failed to save config: {err:#}");
        }
        // Moves the settings' sign-ins to their own file once. A fresh install writes nothing: an
        // empty file would shadow the accounts an older build leaves in the settings.
        if !sign_ins_kept
            && !config.accounts.is_empty()
            && let Err(err) = config.save_sign_ins_locked()
        {
            tracing::warn!("failed to save sign-ins: {err:#}");
        }
        config
    }

    fn seed_known_languages<I: IntoIterator<Item = String>>(&mut self, locales: impl FnOnce() -> I) -> bool {
        if self.track_languages.known.is_some() {
            return false;
        }
        let known = crate::track_languages::known_from_locales(locales());
        if known.is_empty() {
            // No usable locale (`LANG=C`, or Android's property is missing): leave the list
            // unset so a later launch can try again. A list the user cleared is `Some(Vec::new())`
            // and stays that way.
            return false;
        }
        self.track_languages.known = Some(known);
        true
    }

    /// Takes who the app is from its own file, when it's there. Returns whether it could be
    /// read: `false` leaves the settings file's sign-ins in place, to be written out.
    fn adopt_sign_ins(&mut self) -> bool {
        let path = sign_ins_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return false;
        };
        match toml::from_str::<SignIns>(&text) {
            Ok(sign_ins) => {
                self.device_id = sign_ins.device_id;
                self.server = sign_ins.server;
                self.accounts = sign_ins.accounts;
                self.list_current_account();
                true
            }
            Err(err) => {
                tracing::warn!("ignoring unreadable sign-ins {}: {err}", path.display());
                false
            }
        }
    }

    /// The old switch for skipping intros and recaps automatically becomes those two kinds'
    /// action, unless they were set already.
    fn upgrade_skip_actions(&mut self) {
        if self.auto_skip_intro.take() == Some(true) {
            for kind in [SegmentKind::Intro, SegmentKind::Recap] {
                if self.skip_actions.setting(kind).is_none() {
                    self.skip_actions.set(kind, Some(SkipAction::Skip));
                }
            }
        }
    }

    /// Configs from before multiple accounts have only the current one; it joins the list.
    fn list_current_account(&mut self) {
        if let Some(current) = self.server.clone()
            && !self
                .accounts
                .iter()
                .any(|a| a.credential_account() == current.credential_account())
        {
            self.accounts.insert(0, current);
        }
    }

    /// Makes `account` the current one and the first in the list.
    pub fn use_account(&mut self, account: SavedServer) {
        self.accounts
            .retain(|a| a.credential_account() != account.credential_account());
        self.accounts.insert(0, account.clone());
        self.server = Some(account);
    }

    /// Drops an account from the list, and as the current one.
    pub fn forget_account(&mut self, key: &str) {
        self.accounts.retain(|a| a.credential_account() != key);
        if self.server.as_ref().is_some_and(|s| s.credential_account() == key) {
            self.server = None;
        }
    }

    /// Writes the settings file synchronously for shell tests and barriers that need a write to
    /// land at once. Production saves through [`Config::update`] and [`Config::update_store`],
    /// which write under `WRITE_LOCK`; the test-only `store` method is the stale-snapshot helper.
    #[doc(hidden)]
    pub fn save(&self) -> anyhow::Result<()> {
        let _guard = lock_writes();
        *lock_cache() = None;
        self.save_locked()
    }

    /// [`Config::save`] with `WRITE_LOCK` held.
    fn save_locked(&self) -> anyhow::Result<()> {
        write_latest_locked(&SETTINGS_WRITE_GEN, &path(), &toml::to_string_pretty(self)?)
    }

    /// Loads the settings fresh from the files, so what another copy of the app saved is kept,
    /// applies `change`, and writes the result synchronously, all
    /// while holding `WRITE_LOCK`, so overlapping fresh-load cycles can't lose each other's
    /// changes. Pending background stores are written into the loaded file first, so their
    /// changes aren't overwritten by the update.
    pub fn update(change: impl FnOnce(&mut Self)) -> anyhow::Result<Self> {
        let _guard = lock_writes();
        // Held throughout: an `update_store` in between would be overwritten.
        let mut cache = lock_cache();
        Self::drain_stores_locked()?;
        let mut config = Self::load_locked(sys_locale::get_locales);
        change(&mut config);
        config.save_locked()?;
        *cache = Some((dir(), config.clone()));
        Ok(config)
    }

    /// Applies an account change to the latest settings and queues the sign-ins' own file.
    ///
    /// If the settings write fails, the change is applied to a fresh load and sign-ins are still
    /// queued: a settings failure must neither lose a sign-in nor bring back a forgotten account.
    /// The closure can therefore run twice.
    pub fn update_and_store_sign_ins(change: impl Fn(&mut Self)) {
        match Self::update(|config| change(config)) {
            Ok(config) => config.store_sign_ins(),
            Err(err) => {
                tracing::warn!("failed to save config: {err:#}");
                let mut config = Self::load();
                change(&mut config);
                config.store_sign_ins();
            }
        }
    }

    /// Applies `change` to the settings as they are now and stores the result off the UI thread.
    /// For saves from launch-time state (zoom, window placement), so settings and playback
    /// preferences saved since launch are kept instead of overwritten by a stale copy.
    pub fn update_store(change: impl FnOnce(&mut Self)) -> Self {
        // Reads the files if nothing has yet.
        let loaded = Self::load();
        let mut cache = lock_cache();
        let mut config = cached(&mut cache).cloned().unwrap_or(loaded);
        change(&mut config);
        config.store_text();
        *cache = Some((dir(), config.clone()));
        config
    }

    /// [`Config::update`] synchronously, for the close hook's final save.
    pub fn update_save(change: impl FnOnce(&mut Self)) -> anyhow::Result<Self> {
        Self::update(change)
    }

    /// Writes the settings file atomically, off the UI thread: serialize here, write there. The
    /// frame loop does no file I/O: on Windows every open and the `MoveFileExW` rename behind
    /// `write_atomic_locked` runs antivirus filter callbacks and can fail with a sharing violation.
    /// Latest-wins, single-flight: one writer per file, and a newer store replaces the text it
    /// will write next, so superseded writes never land after the newer one. A store made just
    /// before the process exits may not land — the close hook's save is the synchronous one.
    ///
    /// The app's saves all go through [`Config::update`] or [`Config::update_store`] (fresh
    /// load, drain pending stores, write), never through a stale copy: only the tests' generation
    /// checks still need this one.
    #[cfg(test)]
    pub fn store(&self) {
        *lock_cache() = None;
        self.store_text();
    }

    /// Queues the settings file's new text for the background writer.
    fn store_text(&self) {
        match toml::to_string_pretty(self) {
            Ok(text) => store_text(&SETTINGS_WRITE, &SETTINGS_WRITE_GEN, path(), text),
            Err(err) => tracing::warn!("couldn't serialize the config: {err}"),
        }
    }

    /// Writes the sign-ins' own file at once, for tests. The app stores sign-in changes off the
    /// UI thread; a settings copy that's lost its way mustn't take them with it.
    #[cfg(test)]
    pub fn save_sign_ins(&self) -> anyhow::Result<()> {
        let _guard = lock_writes();
        *lock_cache() = None;
        self.save_sign_ins_locked()
    }

    fn save_sign_ins_locked(&self) -> anyhow::Result<()> {
        let sign_ins = SignIns {
            device_id: self.device_id.clone(),
            server: self.server.clone(),
            accounts: self.accounts.clone(),
        };
        write_latest_locked(
            &SIGN_INS_WRITE_GEN,
            &sign_ins_path(),
            &toml::to_string_pretty(&sign_ins)?,
        )
    }

    /// Writes any pending settings and sign-ins snapshots to their files before a fresh-load
    /// update reads them. Caller holds `WRITE_LOCK`; a background writer's in-flight snapshot is
    /// included too and is superseded by the update's final write. Draining sign-ins first keeps
    /// `load_locked`'s adoption from reading an older `accounts.toml` than the one just queued.
    fn drain_stores_locked() -> anyhow::Result<()> {
        Self::drain_sign_ins_stores_locked()?;
        Self::drain_settings_stores_locked()?;
        Ok(())
    }

    /// Drains the SETTINGS_WRITE slot to `config.toml`.
    fn drain_settings_stores_locked() -> anyhow::Result<()> {
        Self::drain_store_locked(&SETTINGS_WRITE)
    }

    /// Drains the SIGN_INS_WRITE slot to `accounts.toml`.
    fn drain_sign_ins_stores_locked() -> anyhow::Result<()> {
        Self::drain_store_locked(&SIGN_INS_WRITE)
    }

    fn drain_store_locked(slot: &'static std::sync::Mutex<Option<StoreWrite>>) -> anyhow::Result<()> {
        loop {
            let next = {
                let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
                let Some(write) = guard.as_mut() else {
                    return Ok(());
                };
                match (write.pending.take(), write.inflight.take()) {
                    (Some(pending), Some(inflight)) if inflight.version > pending.version => (inflight, true),
                    (Some(pending), _) => (pending, false),
                    (None, Some(inflight)) => (inflight, true),
                    (None, None) => return Ok(()),
                }
            };
            let (snapshot, from_inflight) = next;
            if let Err(err) = write_atomic_locked(&snapshot.path, &snapshot.text) {
                let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
                if let Some(write) = guard.as_mut() {
                    if from_inflight {
                        write.inflight = Some(snapshot);
                    } else {
                        write.pending = Some(snapshot);
                    }
                }
                return Err(err);
            }
        }
    }

    /// [`Config::store`], for the sign-ins' own file.
    pub fn store_sign_ins(&self) {
        let sign_ins = SignIns {
            device_id: self.device_id.clone(),
            server: self.server.clone(),
            accounts: self.accounts.clone(),
        };
        let mut cache = lock_cache();
        if let Some(config) = cached(&mut cache) {
            config.device_id = self.device_id.clone();
            config.server = self.server.clone();
            config.accounts = self.accounts.clone();
        }
        match toml::to_string_pretty(&sign_ins) {
            Ok(text) => store_text(&SIGN_INS_WRITE, &SIGN_INS_WRITE_GEN, sign_ins_path(), text),
            Err(err) => tracing::warn!("couldn't serialize the sign-ins: {err}"),
        }
    }

    /// Waits for the `store` writers and the ordered credential writes, bounded, so that an older
    /// config still being written can't replace the close hook's final save and a sign-in token
    /// still being stored isn't lost on the way out.
    pub fn flush_stores() {
        for slot in [&SETTINGS_WRITE, &SIGN_INS_WRITE] {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                let busy = slot
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .as_ref()
                    .is_some_and(|write| write.writing || write.pending.is_some() || write.inflight.is_some());
                if !busy || std::time::Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        crate::credentials::flush_queue();
    }
}

/// One file's writer state behind the `store` methods: the newest text waiting to be written,
/// the snapshot a writer has taken and is trying to write, and whether a writer is out.
struct StoreWrite {
    pending: Option<Snapshot>,
    inflight: Option<Snapshot>,
    writing: bool,
}

/// What a file is to hold, and which file that was when it was stored: tests change the folder.
#[derive(Clone)]
struct Snapshot {
    version: u64,
    path: PathBuf,
    text: String,
}

static SETTINGS_WRITE: std::sync::Mutex<Option<StoreWrite>> = std::sync::Mutex::new(None);
static SIGN_INS_WRITE: std::sync::Mutex<Option<StoreWrite>> = std::sync::Mutex::new(None);
static SETTINGS_WRITE_GEN: AtomicU64 = AtomicU64::new(0);
static SIGN_INS_WRITE_GEN: AtomicU64 = AtomicU64::new(0);

/// Queues `text` for `path`: replaces what the running writer will write next, or starts one.
fn store_text(
    slot: &'static std::sync::Mutex<Option<StoreWrite>>,
    generation: &'static AtomicU64,
    path: std::path::PathBuf,
    text: String,
) {
    let version = generation.fetch_add(1, Ordering::SeqCst) + 1;
    {
        let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
        let write = guard.get_or_insert_with(|| StoreWrite {
            pending: None,
            inflight: None,
            writing: false,
        });
        write.pending = Some(Snapshot { version, path, text });
        if write.writing {
            return;
        }
        write.writing = true;
    }
    crate::runtime::detach(async move {
        loop {
            // Take the newest pending text, and stop once nothing is left to write.
            let snapshot = {
                let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
                match guard.as_mut().and_then(|write| {
                    let taken = write.pending.take()?;
                    write.inflight = Some(taken.clone());
                    Some(taken)
                }) {
                    Some(pending) => pending,
                    None => {
                        if let Some(write) = guard.as_mut() {
                            write.writing = false;
                        }
                        return;
                    }
                }
            };
            let version = snapshot.version;
            let path = snapshot.path.clone();
            let write = tokio::task::spawn_blocking({
                move || -> anyhow::Result<()> {
                    let _guard = lock_writes();
                    // A newer store or synchronous save superseded this snapshot before it
                    // got the write lock: don't let it land after the newer text.
                    if generation.load(Ordering::SeqCst) != version {
                        return Ok(());
                    }
                    write_atomic_locked(&snapshot.path, &snapshot.text)
                }
            })
            .await;
            {
                let mut guard = slot.lock().unwrap_or_else(|err| err.into_inner());
                if let Some(write) = guard.as_mut()
                    && write
                        .inflight
                        .as_ref()
                        .is_some_and(|inflight| inflight.version == version)
                {
                    write.inflight = None;
                }
            }
            match write {
                Ok(Ok(())) => {}
                Ok(Err(err)) => tracing::warn!("couldn't save {}: {err:#}", path.display()),
                Err(err) => tracing::warn!("the config save task didn't run: {err}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        AndroidPlayer, Config, HomeSettings, LibraryView, PlatformCaps, SavedServer, SignIns, SkipAction, SkipActions,
        SubtitleColor, SubtitleStyle, ThemePreference, UnfinishedPlayback, WindowGeometry,
    };
    use jellyfin::models::{PublicSystemInfo, UserDto};
    use jellyfin::{Client, ClientInfo};

    use crate::credentials::{CredentialStore, Credentials};
    use crate::markers::SegmentKind;
    use crate::playback::VolumeOwner;
    use crate::session::{Session, persist_account, persist_sign_in, remove_account};
    use crate::track_languages::{Preference, TrackDefaults, TrackLanguages};
    use crate::{CoreError, Language};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, MutexGuard};

    /// Serializes tests that point the process-wide config-directory override at a temp dir.
    struct ConfigDir {
        _serial: MutexGuard<'static, ()>,
        dir: PathBuf,
    }

    static CONFIG_DIR: Mutex<()> = Mutex::new(());

    impl ConfigDir {
        fn new(name: &str) -> Self {
            let serial = CONFIG_DIR.lock().unwrap_or_else(|err| err.into_inner());
            let dir = std::env::temp_dir().join(format!("tabbyfin-core-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a temporary config directory");
            // SAFETY: every test that reads the config holds this guard for as long as the
            // variable is set, and no background thread reads it in between.
            unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", &dir) };
            Self { _serial: serial, dir }
        }
    }

    impl Drop for ConfigDir {
        fn drop(&mut self) {
            // SAFETY: see `new`; the guard is still held here.
            unsafe { std::env::remove_var("TABBYFIN_CONFIG_DIR") };
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_config_seeds_known_languages_only_when_the_list_is_missing() {
        let mut config: Config = toml::from_str("device_id = \"existing\"\nvolume = 37.0").unwrap();
        assert!(config.track_languages.known.is_none());
        assert!(config.seed_known_languages(|| ["pt-PT".into(), "en-US".into(), "pt-BR".into()]));
        assert_eq!(config.track_languages.known.as_deref().unwrap(), ["pt", "en"]);
        assert_eq!(config.device_id, "existing");
        assert_eq!(config.volume, Some(37.));
        assert!(config.track_languages.movie.audio.is_none());
        assert!(config.track_languages.series.subtitles.is_none());
        assert!(config.track_languages.anime.audio.is_none());
        assert!(!config.seed_known_languages::<Vec<_>>(|| panic!("already seeded")));
    }

    #[test]
    fn load_with_uses_the_provider_only_until_the_knowledge_is_saved() {
        let _config_dir = ConfigDir::new("config-load-with-locales");
        std::fs::write(super::path(), "device_id = \"existing\"\n").unwrap();

        let loaded = Config::load_with(|| ["pt-PT".into(), "en-US".into()]);
        assert_eq!(loaded.device_id, "existing");
        assert_eq!(loaded.track_languages.known.as_deref().unwrap(), ["pt", "en"]);

        let reloaded =
            Config::load_with::<Vec<String>>(|| panic!("a saved language list must not consult the provider"));
        assert_eq!(reloaded.track_languages.known, loaded.track_languages.known);
    }

    #[test]
    fn empty_and_edited_playback_languages_survive_reloading() {
        let mut config = Config::default();
        assert!(
            !config.seed_known_languages(|| ["C".into(), "POSIX".into()]),
            "nothing usable to seed from"
        );
        assert_eq!(config.track_languages.known, None, "a later launch can retry");
        config.track_languages.known = Some(Vec::new());
        config.track_languages.movie.audio = Some(Preference::Original);
        config.track_languages.series.audio = Some(Preference::Language("fr".into()));
        config.track_languages.anime.subtitles = Some(Preference::Off);
        let saved = toml::to_string(&config).unwrap();
        let mut read: Config = toml::from_str(&saved).unwrap();
        assert!(!read.seed_known_languages::<Vec<_>>(|| panic!("the saved list is empty")));
        assert_eq!(read.track_languages.known, Some(Vec::new()));
        assert_eq!(read.track_languages.movie.audio, Some(Preference::Original));
        assert_eq!(
            read.track_languages.series.audio,
            Some(Preference::Language("fr".into()))
        );
        assert_eq!(read.track_languages.anime.subtitles, Some(Preference::Off));
    }

    #[test]
    fn the_old_auto_skip_switch_becomes_the_intro_and_recap_actions() {
        let mut on: Config = toml::from_str(
            "device_id = \"d\"
auto_skip_intro = true
",
        )
        .expect("parses");
        on.upgrade_skip_actions();
        assert_eq!(on.skip_actions.get(SegmentKind::Intro), SkipAction::Skip);
        assert_eq!(on.skip_actions.get(SegmentKind::Recap), SkipAction::Skip);
        assert_eq!(on.skip_actions.get(SegmentKind::Preview), SkipAction::Ask);
        assert_eq!(on.skip_actions.get(SegmentKind::Outro), SkipAction::Off);
        // Never written back, so it can't override a later choice.
        let saved = toml::to_string(&on).expect("serializes");
        assert!(!saved.contains("auto_skip_intro"), "{saved}");
        assert!(saved.contains("intro = \"skip\""), "{saved}");

        let mut off: Config = toml::from_str(
            "device_id = \"d\"
auto_skip_intro = false
",
        )
        .expect("parses");
        off.upgrade_skip_actions();
        assert!(off.skip_actions.is_default());

        // A choice made since wins over the old switch.
        let mut both: Config = toml::from_str(
            "device_id = \"d\"
auto_skip_intro = true
[skip_actions]
intro = \"off\"
",
        )
        .expect("parses");
        both.upgrade_skip_actions();
        assert_eq!(both.skip_actions.get(SegmentKind::Intro), SkipAction::Off);
        assert_eq!(both.skip_actions.get(SegmentKind::Recap), SkipAction::Skip);
    }

    #[test]
    fn a_library_view_with_one_genre_upgrades_to_the_list() {
        let mut view: LibraryView =
            toml::from_str("sort = \"name\"\ndescending = false\nfilter = \"all\"\ngenre = \"Comedy\"\n")
                .expect("parses");
        view.upgrade();
        assert_eq!(view.genres, ["Comedy"]);
        assert_eq!(view.genre, None);
        let saved = toml::to_string(&view).expect("serializes");
        assert!(saved.contains("genres") && !saved.contains("genre ="), "{saved}");
    }

    fn account(server: &str, user: &str) -> SavedServer {
        SavedServer {
            url: format!("http://{server}"),
            server_id: server.into(),
            user_id: user.into(),
            username: user.into(),
            server_name: None,
        }
    }

    #[derive(Default)]
    struct RecordingStore {
        stores: Mutex<Vec<(String, String)>>,
    }

    impl RecordingStore {
        fn stores(&self) -> Vec<(String, String)> {
            self.stores.lock().expect("the store log is not poisoned").clone()
        }
    }

    impl CredentialStore for RecordingStore {
        fn load(&self, _account: &str) -> Option<String> {
            None
        }

        fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
            self.stores
                .lock()
                .expect("the store log is not poisoned")
                .push((account.to_owned(), token.to_owned()));
            Ok(())
        }

        fn delete(&self, _account: &str) {}
    }

    struct RemovalStore {
        token: Mutex<Option<String>>,
        events: Arc<Mutex<Vec<String>>>,
    }

    impl RemovalStore {
        fn new(token: &str, events: Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                token: Mutex::new(Some(token.to_owned())),
                events,
            }
        }

        fn token(&self) -> Option<String> {
            self.token.lock().expect("the token is not poisoned").clone()
        }
    }

    impl CredentialStore for RemovalStore {
        fn load(&self, account: &str) -> Option<String> {
            self.events
                .lock()
                .expect("the event log is not poisoned")
                .push(format!("load:{account}"));
            self.token.lock().expect("the token is not poisoned").clone()
        }

        fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
            self.events
                .lock()
                .expect("the event log is not poisoned")
                .push(format!("store:{account}"));
            *self.token.lock().expect("the token is not poisoned") = Some(token.to_owned());
            Ok(())
        }

        fn delete(&self, account: &str) {
            self.events
                .lock()
                .expect("the event log is not poisoned")
                .push(format!("delete:{account}"));
            *self.token.lock().expect("the token is not poisoned") = None;
        }
    }

    fn session(url: &str, token: &str, server: &str, user: &str, username: &str) -> Session {
        let client = Client::new(
            url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "config-session-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the session URL parses")
        .with_token(token);
        Session {
            client,
            user: UserDto {
                id: user.into(),
                name: username.into(),
                server_id: Some(server.into()),
                primary_image_tag: None,
                configuration: None,
                policy: None,
            },
            server: PublicSystemInfo {
                id: Some(server.into()),
                server_name: Some(format!("{server} server")),
                version: Some("12.2.0".into()),
                product_name: None,
                local_address: None,
                startup_wizard_completed: Some(true),
            },
        }
    }

    #[test]
    fn an_old_config_lists_its_account() {
        let mut config = Config {
            server: Some(account("s1", "u1")),
            ..Default::default()
        };
        config.list_current_account();
        config.list_current_account();
        assert_eq!(config.accounts, [account("s1", "u1")]);
    }

    #[test]
    fn platform_caps_name_the_volume_owner() {
        assert_eq!(PlatformCaps::DESKTOP.volume_owner, VolumeOwner::Player);
        assert_eq!(PlatformCaps::ANDROID.volume_owner, VolumeOwner::SystemStream);
    }

    #[test]
    fn wifi_only_policy_is_explicit_per_platform() {
        for (setting, desktop, android) in [
            (None, false, true),
            (Some(true), false, true),
            (Some(false), false, false),
        ] {
            let config = Config {
                download_wifi_only: setting,
                ..Default::default()
            };
            assert_eq!(
                config.download_wifi_only_with(PlatformCaps::DESKTOP),
                desktop,
                "desktop setting {setting:?}"
            );
            assert_eq!(
                config.download_wifi_only_with(PlatformCaps::ANDROID),
                android,
                "Android setting {setting:?}"
            );
        }
    }

    #[test]
    fn volume_boost_is_explicit_per_platform() {
        for (setting, desktop, android) in [
            (None, 100., 100.),
            (Some(false), 100., 100.),
            (Some(true), crate::MAX_VOLUME, 100.),
        ] {
            let config = Config {
                volume_boost: setting,
                ..Default::default()
            };
            assert_eq!(
                config.volume_max_with(PlatformCaps::DESKTOP),
                desktop,
                "desktop setting {setting:?}"
            );
            assert_eq!(
                config.volume_max_with(PlatformCaps::ANDROID),
                android,
                "Android setting {setting:?}"
            );
        }
    }

    #[test]
    fn a_config_from_before_the_audio_settings_plays_as_mpv_does() {
        let config: Config = toml::from_str(
            "device_id = \"d\"
volume = 80.0
",
        )
        .expect("parses");
        assert_eq!(config.audio_settings(), crate::AudioSettings::default());
    }

    #[test]
    fn the_audio_settings_are_saved_and_read_back() {
        let config = Config {
            audio_device: Some("wasapi/{abc}".into()),
            audio_channels: Some(crate::Channels::Surround5_1),
            passthrough_eac3: Some(true),
            passthrough_truehd: Some(true),
            audio_exclusive: Some(true),
            ..Default::default()
        };
        let saved = toml::to_string(&config).expect("serializes");
        assert!(saved.contains("audio_channels = \"5.1\""), "{saved}");
        let read: Config = toml::from_str(&saved).expect("parses");
        let settings = read.audio_settings();
        assert_eq!(settings.device.as_deref(), Some("wasapi/{abc}"));
        assert_eq!(settings.channels, crate::Channels::Surround5_1);
        assert_eq!(
            settings.passthrough,
            crate::Passthrough {
                eac3: true,
                truehd: true,
                ..Default::default()
            }
        );
        assert!(settings.exclusive);
        assert_eq!(toml::to_string(&read).expect("serializes"), saved);
    }

    /// Both LAPSE sync choices are on while the file leaves them out, and either can be turned
    /// off and read back.
    #[test]
    fn the_subtitle_sync_choices_default_to_on_and_save() {
        let config: Config = toml::from_str("device_id = \"d\"\n").expect("parses");
        assert!(config.subtitle_sync_auto_select());
        assert!(config.subtitle_sync_reset_delay());
        assert_eq!(config.subtitle_sync_auto_select, None);
        assert_eq!(config.subtitle_sync_reset_delay, None);

        let off = Config {
            subtitle_sync_auto_select: Some(false),
            subtitle_sync_reset_delay: Some(false),
            ..Default::default()
        };
        assert!(!off.subtitle_sync_auto_select());
        assert!(!off.subtitle_sync_reset_delay());
        let saved = toml::to_string(&off).expect("serializes");
        assert!(saved.contains("subtitle_sync_auto_select = false"), "{saved}");
        assert!(saved.contains("subtitle_sync_reset_delay = false"), "{saved}");
        let read: Config = toml::from_str(&saved).expect("parses");
        assert_eq!(read.subtitle_sync_auto_select, Some(false));
        assert_eq!(read.subtitle_sync_reset_delay, Some(false));
    }

    #[test]
    fn the_account_used_last_comes_first() {
        let mut config = Config::default();
        config.use_account(account("s1", "u1"));
        config.use_account(account("s2", "u2"));
        config.use_account(account("s1", "u1"));
        assert_eq!(config.accounts, [account("s1", "u1"), account("s2", "u2")]);
        assert_eq!(config.server, Some(account("s1", "u1")));
    }

    #[test]
    fn a_settings_file_that_gets_reset_keeps_the_sign_ins() {
        let _config_dir = ConfigDir::new("config-keeps-sign-ins");
        let mut config = Config::load();
        config.use_account(account("s1", "u1"));
        config.save_sign_ins().unwrap();
        config.save().unwrap();
        let device_id = config.device_id.clone();
        // Another build, or a fresh install, replaces the settings: what's left is the defaults.
        std::fs::write(super::path(), "device_id = \"\"\n").unwrap();
        let loaded = Config::load();
        assert_eq!(loaded.accounts, [account("s1", "u1")]);
        assert_eq!(loaded.server, Some(account("s1", "u1")));
        assert_eq!(loaded.device_id, device_id);
    }

    #[test]
    fn a_stale_settings_file_does_not_bring_back_a_signed_out_account() {
        let _config_dir = ConfigDir::new("config-signs-out");
        let mut config = Config::load();
        config.use_account(account("s1", "u1"));
        config.save_sign_ins().unwrap();
        config.forget_account(&account("s1", "u1").credential_account());
        config.save_sign_ins().unwrap();
        config.save().unwrap();
        // A settings copy that still has it, as an older build would have written it.
        let mut stale = Config::load();
        stale.use_account(account("s1", "u1"));
        stale.save().unwrap();
        let loaded = Config::load();
        assert!(loaded.accounts.is_empty());
        assert_eq!(loaded.server, None);
    }

    #[test]
    fn the_first_load_moves_the_settings_accounts_to_their_own_file() {
        let _config_dir = ConfigDir::new("config-moves-sign-ins");
        let config = Config {
            device_id: "d".into(),
            server: Some(account("s1", "u1")),
            accounts: vec![account("s1", "u1")],
            ..Default::default()
        };
        config.save().unwrap();
        assert_eq!(Config::load().accounts, [account("s1", "u1")]);
        assert!(super::sign_ins_path().exists());
        std::fs::write(super::path(), "").unwrap();
        assert_eq!(Config::load().accounts, [account("s1", "u1")]);
    }

    #[test]
    fn a_fresh_config_writes_no_sign_ins_file_to_shadow_the_settings() {
        let _config_dir = ConfigDir::new("config-fresh-install");
        assert!(Config::load().accounts.is_empty());
        assert!(
            !super::sign_ins_path().exists(),
            "nothing to move writes no sign-ins file"
        );
        // An older build keeps its accounts in the settings file, and this one still sees them.
        let mut config = Config::load();
        config.use_account(account("s1", "u1"));
        config.save().unwrap();
        assert_eq!(Config::load().accounts, [account("s1", "u1")]);
    }

    #[test]
    fn an_earlier_async_store_cannot_overwrite_a_newer_save() {
        let _config_dir = ConfigDir::new("config-store-save-race");
        let mut old = Config::load();
        old.volume = Some(10.0);
        old.store();
        let mut fresh = Config::load();
        fresh.volume = Some(90.0);
        fresh.save().unwrap();
        Config::flush_stores();
        assert_eq!(Config::load().volume, Some(90.0));
        assert!(
            !std::fs::read_dir(super::dir())
                .unwrap()
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp")),
            "atomic writes clean up their unique temp files"
        );
    }

    #[test]
    fn a_later_stale_store_cannot_overwrite_a_fresh_setting() {
        let _config_dir = ConfigDir::new("config-stale-later-store");
        // A fresh setting and playback volume saved after this launch's state was loaded.
        let mut fresh = Config::load();
        fresh.volume = Some(90.0);
        fresh.animations = Some(false);
        fresh.save().unwrap();
        // A later placement save from the launch-time state merges with the file.
        let placement = super::WindowGeometry {
            x: 10.0,
            y: 20.0,
            width: 800.0,
            height: 600.0,
            scale: Some(1.0),
        };
        Config::update_store(|config| {
            config.window_bounds = Some(placement);
            config.window_maximized = true;
        });
        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.animations, Some(false));
        assert_eq!(loaded.window_bounds, Some(placement));
        assert!(loaded.window_maximized);
        // And the close hook's synchronous zoom save also keeps them.
        Config::update_save(|config| config.ui_zoom = Some(1.5)).unwrap();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.animations, Some(false));
        assert_eq!(loaded.window_bounds, Some(placement));
        assert!(loaded.window_maximized);
        assert_eq!(loaded.ui_zoom, Some(1.5));
    }

    #[test]
    fn overlapping_updates_keep_every_change() {
        let _config_dir = ConfigDir::new("config-update-atomic");
        let mut initial = Config::load();
        initial.update_checked_at = Some(0);
        initial.save().unwrap();

        let workers = 4;
        let bumps = 25;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(workers));
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    for _ in 0..bumps {
                        Config::update(|config| {
                            config.update_checked_at = Some(config.update_checked_at.unwrap_or(0) + 1);
                        })
                        .unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(Config::load().update_checked_at, Some((workers * bumps) as u64));
    }

    #[test]
    fn an_update_keeps_a_pending_background_store() {
        let _config_dir = ConfigDir::new("config-update-pending-store");
        let mut config = Config::load();
        config.volume = Some(10.0);
        config.save().unwrap();

        let mut pending = Config::load();
        pending.volume = Some(45.0);
        pending.animations = Some(false);
        pending.store();

        Config::update(|config| config.theme = ThemePreference::Dark).unwrap();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(45.0), "the queued volume store wasn't overwritten");
        assert_eq!(
            loaded.animations,
            Some(false),
            "the queued animation store wasn't overwritten"
        );
        assert_eq!(loaded.theme, ThemePreference::Dark, "the update landed too");
        Config::flush_stores();
    }

    #[test]
    fn updates_drain_a_pending_sign_ins_store_before_adopting_it() {
        let _config_dir = ConfigDir::new("config-update-pending-sign-ins");
        let mut base = Config::load();
        base.use_account(account("s1", "u1"));
        base.save_sign_ins().unwrap();
        base.save().unwrap();

        // A just-remembered account is queued but not written yet when an update runs: the
        // settings save must adopt it, not the older accounts.toml on disk.
        let mut remembered = Config::load();
        remembered.use_account(account("s2", "u2"));
        remembered.store_sign_ins();
        let updated = Config::update(|config| config.theme = ThemePreference::Dark).unwrap();
        assert_eq!(updated.accounts.first(), Some(&account("s2", "u2")));
        let loaded = Config::load();
        assert_eq!(loaded.accounts, [account("s2", "u2"), account("s1", "u1")]);
        assert_eq!(loaded.server, Some(account("s2", "u2")));
        assert_eq!(loaded.theme, ThemePreference::Dark);

        // A just-forgotten account is queued the same way: update_store mustn't bring it back.
        let mut forgotten = Config::load();
        forgotten.forget_account(&account("s2", "u2").credential_account());
        forgotten.store_sign_ins();
        let stored = Config::update_store(|config| config.animations = Some(false));
        assert_eq!(stored.accounts, [account("s1", "u1")]);
        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.accounts, [account("s1", "u1")]);
        assert_eq!(loaded.server, None);
        assert_eq!(loaded.animations, Some(false));
    }

    #[test]
    fn account_updates_keep_latest_settings_and_queue_sign_ins() {
        let _config_dir = ConfigDir::new("config-account-update");
        Config::update(|config| {
            config.volume = Some(90.0);
            config.animations = Some(false);
        })
        .expect("the newer settings save");

        Config::update_and_store_sign_ins(|config| config.use_account(account("s1", "u1")));
        Config::flush_stores();

        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.animations, Some(false));
        assert_eq!(loaded.accounts, [account("s1", "u1")]);
        assert_eq!(loaded.server, Some(account("s1", "u1")));
    }

    #[test]
    fn session_persistence_coordinates_credentials_and_latest_accounts() {
        let _config_dir = ConfigDir::new("config-session-persistence");
        Config::update(|config| config.volume = Some(90.0)).expect("the newer settings save");
        Config::update_and_store_sign_ins(|config| config.use_account(account("old", "old")));
        Config::flush_stores();

        let store = Arc::new(RecordingStore::default());
        let credentials = Credentials::new(store.clone());
        let first_session = session("https://s1.example.com/jellyfin", "secret-one", "s1", "u1", "alice");
        let first = persist_sign_in(&first_session, &credentials);
        assert_eq!(first, first_session.saved_server());
        // A blocking load is a FIFO barrier: the preceding ordered token store has finished.
        assert_eq!(credentials.load("barrier"), None);
        assert_eq!(store.stores(), [("s1/u1".to_owned(), "secret-one".to_owned())]);

        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0), "sign-in keeps newer settings");
        assert_eq!(loaded.server, Some(first.clone()));
        assert_eq!(loaded.accounts, [first.clone(), account("old", "old")]);

        // Reconnect/restore remembers the account without writing its existing token again.
        let second_session = session("https://s2.example.com/jellyfin", "secret-two", "s2", "u2", "bob");
        let second = persist_account(&second_session);
        assert_eq!(second, second_session.saved_server());
        assert_eq!(credentials.load("barrier"), None);
        assert_eq!(store.stores().len(), 1, "reconnect stored a token again");

        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.server, Some(second.clone()));
        assert_eq!(
            loaded.accounts,
            [second, first, account("old", "old")],
            "the latest account is first and older accounts remain"
        );
        for path in [super::path(), super::sign_ins_path()] {
            let text = std::fs::read_to_string(&path).expect("the persisted file is readable");
            for secret in ["secret-one", "secret-two"] {
                assert!(!text.contains(secret), "{} leaked into {}", secret, path.display());
            }
        }
    }

    #[test]
    fn account_removal_preserves_settings_then_deletes_the_ordered_token() {
        let _config_dir = ConfigDir::new("config-account-removal");
        Config::update(|config| config.volume = Some(90.0)).expect("the newer settings save");
        Config::update_and_store_sign_ins(|config| {
            config.use_account(account("keep", "keep"));
            config.use_account(account("s1", "u1"));
        });
        Config::flush_stores();

        let events = Arc::new(Mutex::new(Vec::new()));
        let store = Arc::new(RemovalStore::new("secret-one", events.clone()));
        let credentials = Credentials::new(store.clone());
        let callback_events = events.clone();
        remove_account(
            &account("s1", "u1"),
            &credentials,
            |key| {
                // The synchronous settings write is visible before the shell callback runs.
                let settings: Config =
                    toml::from_str(&std::fs::read_to_string(super::path()).expect("the settings file is readable"))
                        .expect("the settings file still parses");
                assert_eq!(settings.volume, Some(90.0));
                assert_eq!(settings.accounts, [account("keep", "keep")]);
                assert_eq!(settings.server, None);
                assert!(
                    settings
                        .accounts
                        .iter()
                        .all(|account| account.credential_account() != key)
                );
                callback_events
                    .lock()
                    .expect("the event log is not poisoned")
                    .push("shell".into());
            },
            {
                let events = events.clone();
                move |token| {
                    events
                        .lock()
                        .expect("the event log is not poisoned")
                        .push(format!("token:{}", token.as_deref().unwrap_or("missing")));
                }
            },
        );

        // The FIFO barrier waits for the load/delete and its token callback to finish.
        assert_eq!(credentials.load("barrier"), None);
        assert_eq!(store.token(), None);
        let recorded = events.lock().expect("the event log is not poisoned").clone();
        assert_eq!(
            recorded,
            [
                "shell",
                "load:s1/u1",
                "delete:s1/u1",
                "token:secret-one",
                "load:barrier",
            ]
        );

        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.volume, Some(90.0));
        assert_eq!(loaded.accounts, [account("keep", "keep")]);
        assert_eq!(
            loaded.server, None,
            "removing the current account does not silently promote another"
        );
        for path in [super::path(), super::sign_ins_path()] {
            let text = std::fs::read_to_string(&path).expect("the persisted file is readable");
            assert!(!text.contains("secret-one"), "the token leaked into {}", path.display());
        }
    }

    #[test]
    fn account_updates_keep_sign_ins_when_settings_cannot_be_written() {
        let _config_dir = ConfigDir::new("config-account-write-failure");
        std::fs::create_dir(super::path()).expect("a directory at config.toml forces write failures");

        Config::update_and_store_sign_ins(|config| config.use_account(account("s1", "u1")));
        Config::flush_stores();
        let loaded = Config::load();
        assert_eq!(loaded.accounts, [account("s1", "u1")]);
        assert_eq!(loaded.server, Some(account("s1", "u1")));

        Config::update_and_store_sign_ins(|config| config.forget_account("s1/u1"));
        Config::flush_stores();
        let loaded = Config::load();
        assert!(loaded.accounts.is_empty(), "the forgotten account stays forgotten");
        assert_eq!(loaded.server, None);
    }

    #[test]
    fn forgetting_the_current_account_leaves_none_current() {
        let mut config = Config::default();
        config.use_account(account("s2", "u2"));
        config.use_account(account("s1", "u1"));
        config.forget_account(&account("s1", "u1").credential_account());
        assert_eq!(config.accounts, [account("s2", "u2")]);
        assert_eq!(config.server, None);
        // Forgetting another account keeps the current one.
        config.use_account(account("s1", "u1"));
        config.forget_account(&account("s2", "u2").credential_account());
        assert_eq!(config.server, Some(account("s1", "u1")));
    }

    const CANONICAL_CONFIG_FIXTURE: &str = include_str!("../tests/fixtures/config.toml");
    const CANONICAL_SIGN_INS_FIXTURE: &str = include_str!("../tests/fixtures/accounts.toml");

    fn canonical_account(server_id: &str, user_id: &str, username: &str, server_name: &str) -> SavedServer {
        SavedServer {
            url: format!("https://{server_id}.example.test"),
            server_id: server_id.into(),
            user_id: user_id.into(),
            username: username.into(),
            server_name: Some(server_name.into()),
        }
    }

    /// Every field is explicit: adding a persisted field requires a deliberate fixture update.
    fn canonical_config() -> Config {
        let current = canonical_account("server-one", "user-one", "alice", "Primary");
        let other = canonical_account("server-two", "user-two", "bob", "Second");
        let unfinished_account = current.credential_account();
        Config {
            device_id: "0123456789abcdef0123456789abcdef".into(),
            server: Some(current.clone()),
            accounts: vec![current, other],
            volume: Some(72.5),
            theme: ThemePreference::Dark,
            text_size: Some(110),
            show_remaining_time: Some(true),
            check_for_updates: Some(false),
            update_checked_at: Some(1_767_225_600),
            subtitle_color: Some(SubtitleColor::Yellow),
            subtitle_style: Some(SubtitleStyle::Box),
            subtitle_scale: Some(1.25),
            subtitle_position: Some(88),
            subtitle_sync_auto_select: Some(false),
            subtitle_sync_reset_delay: Some(false),
            android_player: Some(AndroidPlayer::Mpv),
            download_wifi_only: Some(false),
            max_streaming_bitrate: Some(20_000_000),
            automatic_bitrate: Some(true),
            prefer_hevc: Some(true),
            prefer_av1: Some(false),
            cast_device: Some("cast-living-room".into()),
            cast_max_bitrate: Some(8_000_000),
            audio_device: Some("wasapi/{synthetic}".into()),
            audio_channels: Some(crate::Channels::Surround7_1),
            passthrough_ac3: Some(true),
            passthrough_eac3: Some(false),
            passthrough_dts: Some(true),
            passthrough_dts_hd: Some(false),
            passthrough_truehd: Some(true),
            audio_exclusive: Some(true),
            volume_boost: Some(true),
            autoplay_next_episode: Some(false),
            seek_step: Some(30),
            default_speed: Some(1.25),
            auto_skip_intro: None,
            skip_actions: SkipActions {
                intro: Some(SkipAction::Skip),
                recap: Some(SkipAction::Ask),
                preview: Some(SkipAction::Off),
                commercial: Some(SkipAction::Skip),
                outro: Some(SkipAction::Ask),
            },
            home: HomeSettings {
                hide_watched_in_latest: Some(false),
                latest_hidden: vec!["library-hidden".into()],
            },
            animations: Some(false),
            hide_spoilers: Some(true),
            language: Some(Language::Spanish),
            track_languages: TrackLanguages {
                known: Some(vec!["en".into(), "pt".into(), "fr".into()]),
                movie: TrackDefaults {
                    audio: Some(Preference::Original),
                    subtitles: Some(Preference::Language("en".into())),
                },
                series: TrackDefaults {
                    audio: Some(Preference::Language("pt".into())),
                    subtitles: Some(Preference::Off),
                },
                anime: TrackDefaults {
                    audio: Some(Preference::Language("ja".into())),
                    subtitles: Some(Preference::Original),
                },
            },
            ui_zoom: Some(1.1),
            unfinished_playback: Some(UnfinishedPlayback {
                account: Some(unfinished_account),
                item_id: "item-one".into(),
                media_source_id: "source-one".into(),
                play_session_id: Some("play-session-one".into()),
                position_ticks: 12_345_678,
            }),
            library_views: std::collections::BTreeMap::from([(
                "library-one".into(),
                LibraryView {
                    sort: "name".into(),
                    descending: true,
                    filter: "all".into(),
                    genres: vec!["Drama".into()],
                    tags: vec!["favorite".into()],
                    exclude_genres: vec!["Horror".into()],
                    exclude_tags: vec!["watched".into()],
                    rating: Some("PG-13".into()),
                    ratings: Vec::new(),
                    genre: None,
                    year: Some("2020s".into()),
                    resolution: Some("1080p".into()),
                },
            )]),
            recent_searches: vec!["Dune".into(), "Arrival".into()],
            window_bounds: Some(WindowGeometry {
                x: 10.5,
                y: 20.25,
                width: 1280.0,
                height: 720.0,
                scale: Some(1.5),
            }),
            window_maximized: true,
        }
    }

    fn canonical_sign_ins(config: &Config) -> SignIns {
        SignIns {
            device_id: config.device_id.clone(),
            server: config.server.clone(),
            accounts: config.accounts.clone(),
        }
    }

    #[test]
    fn canonical_config_and_sign_ins_fixtures_are_byte_stable() {
        let config = canonical_config();
        let sign_ins = canonical_sign_ins(&config);
        assert_eq!(toml::to_string_pretty(&config).unwrap(), CANONICAL_CONFIG_FIXTURE);
        assert_eq!(toml::to_string_pretty(&sign_ins).unwrap(), CANONICAL_SIGN_INS_FIXTURE);

        let _config_dir = ConfigDir::new("config-canonical-golden");
        std::fs::write(super::path(), CANONICAL_CONFIG_FIXTURE).unwrap();
        std::fs::write(super::sign_ins_path(), CANONICAL_SIGN_INS_FIXTURE).unwrap();
        let loaded = Config::load();
        loaded.save().unwrap();
        loaded.save_sign_ins().unwrap();
        assert_eq!(
            std::fs::read_to_string(super::path()).unwrap(),
            CANONICAL_CONFIG_FIXTURE
        );
        assert_eq!(
            std::fs::read_to_string(super::sign_ins_path()).unwrap(),
            CANONICAL_SIGN_INS_FIXTURE
        );
    }

    #[test]
    fn settings_are_read_from_disk_once_and_every_kind_of_save_is_seen() {
        let _dir = ConfigDir::new("cache");
        let device = Config::load().device_id;
        Config::update_store(|config| config.ui_zoom = Some(1.5));
        Config::flush_stores();
        std::fs::remove_file(super::path()).expect("the settings file");
        assert_eq!(Config::load().ui_zoom, Some(1.5), "no file was read");
        assert_eq!(Config::load().device_id, device);
        Config::update_store(|config| config.show_remaining_time = Some(true));
        Config::flush_stores();
        Config::forget_loaded();
        let saved = Config::load();
        assert_eq!((saved.ui_zoom, saved.show_remaining_time), (Some(1.5), Some(true)));

        // Another copy of the app saved something: an update keeps it.
        let text = std::fs::read_to_string(super::path()).expect("the settings");
        std::fs::write(super::path(), text.replace("ui_zoom = 1.5", "ui_zoom = 1.25")).expect("written");
        Config::update(|config| config.show_remaining_time = Some(false)).expect("saved");
        assert_eq!(Config::load().ui_zoom, Some(1.25));
    }
}
