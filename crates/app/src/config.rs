//! Persistent app settings, stored as TOML in the platform config dir, and the sign-ins in
//! `accounts.toml` beside it (see [`SignIns`]). Never holds secrets: access tokens live in
//! [`crate::credentials`].

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::markers::SegmentKind;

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
    pub audio_channels: Option<player::Channels>,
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
    /// Let the volume go past 100% (mpv's boost, up to `player::MAX_VOLUME`), which can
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
    /// The interface's language. `None` follows the system's (`i18n.rs`).
    #[serde(default)]
    pub language: Option<crate::i18n::Language>,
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

/// What the player does when a segment starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkipAction {
    /// Offer a button to skip it.
    Ask,
    /// Skip it as it starts, with a notice that can undo it.
    Skip,
    /// Leave it alone.
    Off,
}

/// The [`SkipAction`] for each kind of segment; `None` means the kind's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkipActions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recap: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commercial: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outro: Option<SkipAction>,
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

impl SkipActions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// What to do at a `kind` segment. Credits default to Off: the up-next card is what
    /// they offer, not a skip button.
    pub fn get(&self, kind: SegmentKind) -> SkipAction {
        self.setting(kind).unwrap_or_else(|| Self::default_for(kind))
    }

    pub fn default_for(kind: SegmentKind) -> SkipAction {
        match kind {
            SegmentKind::Outro => SkipAction::Off,
            _ => SkipAction::Ask,
        }
    }

    pub fn setting(&self, kind: SegmentKind) -> Option<SkipAction> {
        *self.slot_ref(kind)
    }

    pub fn set(&mut self, kind: SegmentKind, action: Option<SkipAction>) {
        *self.slot(kind) = action;
    }

    fn slot_ref(&self, kind: SegmentKind) -> &Option<SkipAction> {
        match kind {
            SegmentKind::Intro => &self.intro,
            SegmentKind::Recap => &self.recap,
            SegmentKind::Preview => &self.preview,
            SegmentKind::Commercial => &self.commercial,
            SegmentKind::Outro => &self.outro,
        }
    }

    fn slot(&mut self, kind: SegmentKind) -> &mut Option<SkipAction> {
        match kind {
            SegmentKind::Intro => &mut self.intro,
            SegmentKind::Recap => &mut self.recap,
            SegmentKind::Preview => &mut self.preview,
            SegmentKind::Commercial => &mut self.commercial,
            SegmentKind::Outro => &mut self.outro,
        }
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
    pub fn engine(self) -> player::Engine {
        match self {
            AndroidPlayer::Media3 => player::Engine::Media3,
            AndroidPlayer::Mpv => player::Engine::Mpv,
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

/// The config folder. `TABBYFIN_CONFIG_DIR` overrides it, e.g. so test runs
/// (`dev/win-run.sh`) don't touch the real sign-in.
pub fn dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TABBYFIN_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    project_dirs()
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".tabbyfin"))
}

/// Log files. Under the config folder when `TABBYFIN_CONFIG_DIR` is set, so test runs keep
/// their logs to themselves; otherwise the platform's local data dir.
pub fn log_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TABBYFIN_CONFIG_DIR") {
        return PathBuf::from(dir).join("logs");
    }
    project_dirs()
        .map(|d| d.data_local_dir().join("logs"))
        .unwrap_or_else(|| PathBuf::from(".tabbyfin/logs"))
}

/// Platform cache dir, for data that can be deleted at any time (e.g. images).
/// The image cache. Under the config folder when `TABBYFIN_CONFIG_DIR` is set, so test runs
/// don't fill the real cache.
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TABBYFIN_CONFIG_DIR") {
        return PathBuf::from(dir).join("cache");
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
    if let Some(dir) = std::env::var_os("TABBYFIN_CONFIG_DIR") {
        return PathBuf::from(dir).join("downloads");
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

/// Writes `text` aside and renames it over `path`, so a crash mid-write can't leave half a file
/// (which would read as unreadable).
fn write_atomic(path: &std::path::Path, text: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir()).context("creating config dir")?;
    let temp = path.with_extension("toml.tmp");
    std::fs::write(&temp, text).with_context(|| format!("writing {}", temp.display()))?;
    std::fs::rename(&temp, path).with_context(|| format!("replacing {}", path.display()))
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
        cfg!(target_os = "android") && self.download_wifi_only.unwrap_or(true)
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
        if !cfg!(target_os = "android") && self.volume_boost.unwrap_or(false) {
            player::MAX_VOLUME
        } else {
            100.
        }
    }

    pub fn audio_settings(&self) -> player::AudioSettings {
        let on = |setting: Option<bool>| setting.unwrap_or(false);
        player::AudioSettings {
            device: self.audio_device.clone(),
            channels: self.audio_channels.unwrap_or_default(),
            passthrough: player::Passthrough {
                ac3: on(self.passthrough_ac3),
                eac3: on(self.passthrough_eac3),
                dts: on(self.passthrough_dts),
                dts_hd: on(self.passthrough_dts_hd),
                truehd: on(self.passthrough_truehd),
            },
            exclusive: on(self.audio_exclusive),
        }
    }

    /// Loads the config, creating it (with a fresh device id) if missing or unreadable.
    pub fn load() -> Self {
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
        let seeded_languages = config.seed_known_languages(sys_locale::get_locales);
        let needs_device_id = config.device_id.is_empty();
        if needs_device_id {
            config.device_id = uuid::Uuid::new_v4().simple().to_string();
        }
        if (needs_device_id || seeded_languages)
            && let Err(err) = config.save()
        {
            tracing::warn!("failed to save config: {err:#}");
        }
        // The sign-ins' file is written only when it's missing and the settings have sign-ins to
        // move, so the next reset of the settings can't sign the app out. A fresh install writes
        // nothing: an empty file would shadow the accounts an older build leaves in the settings.
        if !sign_ins_kept
            && !config.accounts.is_empty()
            && let Err(err) = config.save_sign_ins()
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

    pub fn save(&self) -> anyhow::Result<()> {
        write_atomic(&path(), &toml::to_string_pretty(self)?)
    }

    /// Writes the sign-ins' own file. Called when they change (signing in, signing out), not from
    /// [`Config::save`]: a settings copy that's lost its way mustn't take them with it.
    pub fn save_sign_ins(&self) -> anyhow::Result<()> {
        let sign_ins = SignIns {
            device_id: self.device_id.clone(),
            server: self.server.clone(),
            accounts: self.accounts.clone(),
        };
        write_atomic(&sign_ins_path(), &toml::to_string_pretty(&sign_ins)?)
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, LibraryView, SavedServer, SkipAction};
    use crate::markers::SegmentKind;
    use crate::track_languages::Preference;
    use crate::ui_tests::ConfigDir;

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
    fn a_config_from_before_the_audio_settings_plays_as_mpv_does() {
        let config: Config = toml::from_str(
            "device_id = \"d\"
volume = 80.0
",
        )
        .expect("parses");
        assert_eq!(config.audio_settings(), player::AudioSettings::default());
    }

    #[test]
    fn the_audio_settings_are_saved_and_read_back() {
        let config = Config {
            audio_device: Some("wasapi/{abc}".into()),
            audio_channels: Some(player::Channels::Surround5_1),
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
        assert_eq!(settings.channels, player::Channels::Surround5_1);
        assert_eq!(settings.passthrough.mpv(), "eac3,truehd");
        assert!(settings.exclusive);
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
}
