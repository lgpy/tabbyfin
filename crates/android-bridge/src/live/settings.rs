//! Settings, as the shell shows and saves them.
//!
//! Device settings are the core config file, changed with the same fresh-load save as every
//! shell; the engine's running playback, downloads and cast follow a change at once. Server
//! settings are the signed-in user's Jellyfin profile, loaded on demand and saved through the
//! engine's one-at-a-time queue. Optional plugin checks read the server and report their state.

use std::collections::HashMap;
use std::path::Path;

use jellyfin::models::{SubtitleMode, UserConfigurationChanges};
use tabbyfin_core::config::{self, AndroidPlayer, Config, SubtitleColor, SubtitleStyle, ThemePreference};
use tabbyfin_core::language::Language;
use tabbyfin_core::markers::{SegmentKind, SkipAction};
use tabbyfin_core::playback::{Adjustments, DEFAULT_SEEK_STEP, SEEK_STEPS};
use tabbyfin_core::settings as rules;
use tabbyfin_core::track_languages::{self, MediaKind, Preference};
use tabbyfin_engine::services::Services;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use super::LiveSession;
use crate::error::BridgeError;

// ---------------------------------------------------------------------------------------------
// Values and records the shell draws.

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsTheme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsLanguage {
    English,
    PortuguesePortugal,
    Spanish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsSubtitleColor {
    White,
    Yellow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsSubtitleStyle {
    Outline,
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsPlayer {
    Media3,
    Mpv,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsSubtitleMode {
    Default,
    Smart,
    OnlyForced,
    Always,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsSegmentKind {
    Intro,
    Recap,
    Preview,
    Commercial,
    Outro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsSkipAction {
    Ask,
    Skip,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsTrackMedia {
    Movie,
    Series,
    Anime,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsTrackPreference {
    Server,
    Original,
    Off,
    Language { code: String },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SettingsSkipChoice {
    pub kind: SettingsSegmentKind,
    pub action: SettingsSkipAction,
    pub reset: bool,
}

/// Every device setting the Settings page shows: its current value, whether it's off its default
/// (so the row offers the undo button), the choices the pickers offer, and what Home leaves out.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DeviceSettings {
    pub theme: SettingsTheme,
    pub theme_reset: bool,
    pub text_size: Option<u16>,
    pub text_size_reset: bool,
    pub text_sizes: Vec<u16>,
    pub animations: bool,
    pub animations_reset: bool,
    pub hide_spoilers: bool,
    pub hide_spoilers_reset: bool,
    pub language: Option<SettingsLanguage>,
    pub language_reset: bool,
    pub autoplay_next_episode: bool,
    pub autoplay_next_episode_reset: bool,
    pub seek_step: u32,
    pub seek_step_reset: bool,
    pub seek_steps: Vec<u32>,
    pub default_speed: f64,
    pub default_speed_reset: bool,
    pub speeds: Vec<f64>,
    pub streaming_bitrate: i32,
    pub streaming_bitrate_reset: bool,
    pub bitrates: Vec<i32>,
    pub cast_bitrate: i32,
    pub cast_bitrate_reset: bool,
    pub prefer_hevc: bool,
    pub prefer_hevc_reset: bool,
    pub prefer_av1: bool,
    pub prefer_av1_reset: bool,
    pub player: SettingsPlayer,
    pub player_reset: bool,
    pub subtitle_color: SettingsSubtitleColor,
    pub subtitle_color_reset: bool,
    pub subtitle_style: SettingsSubtitleStyle,
    pub subtitle_style_reset: bool,
    pub subtitle_scale: f64,
    pub subtitle_scale_reset: bool,
    pub subtitle_scales: Vec<f64>,
    pub subtitle_position: u8,
    pub subtitle_position_reset: bool,
    pub subtitle_positions: Vec<u8>,
    pub subtitle_sync_auto_select: bool,
    pub subtitle_sync_auto_select_reset: bool,
    pub subtitle_sync_reset_delay: bool,
    pub subtitle_sync_reset_delay_reset: bool,
    pub wifi_only: bool,
    pub wifi_only_reset: bool,
    pub hide_watched_in_latest: bool,
    pub hide_watched_in_latest_reset: bool,
    pub home_latest_hidden: Vec<String>,
    pub check_for_updates: bool,
    pub check_for_updates_reset: bool,
    pub skip_actions: Vec<SettingsSkipChoice>,
}

fn theme_of(theme: ThemePreference) -> SettingsTheme {
    match theme {
        ThemePreference::System => SettingsTheme::System,
        ThemePreference::Light => SettingsTheme::Light,
        ThemePreference::Dark => SettingsTheme::Dark,
    }
}

fn theme_from(theme: SettingsTheme) -> ThemePreference {
    match theme {
        SettingsTheme::System => ThemePreference::System,
        SettingsTheme::Light => ThemePreference::Light,
        SettingsTheme::Dark => ThemePreference::Dark,
    }
}

fn language_of(language: Language) -> SettingsLanguage {
    match language {
        Language::English => SettingsLanguage::English,
        Language::PortuguesePortugal => SettingsLanguage::PortuguesePortugal,
        Language::Spanish => SettingsLanguage::Spanish,
    }
}

fn language_from(language: SettingsLanguage) -> Language {
    match language {
        SettingsLanguage::English => Language::English,
        SettingsLanguage::PortuguesePortugal => Language::PortuguesePortugal,
        SettingsLanguage::Spanish => Language::Spanish,
    }
}

fn color_of(color: SubtitleColor) -> SettingsSubtitleColor {
    match color {
        SubtitleColor::White => SettingsSubtitleColor::White,
        SubtitleColor::Yellow => SettingsSubtitleColor::Yellow,
    }
}

fn color_from(color: SettingsSubtitleColor) -> SubtitleColor {
    match color {
        SettingsSubtitleColor::White => SubtitleColor::White,
        SettingsSubtitleColor::Yellow => SubtitleColor::Yellow,
    }
}

fn style_of(style: SubtitleStyle) -> SettingsSubtitleStyle {
    match style {
        SubtitleStyle::Outline => SettingsSubtitleStyle::Outline,
        SubtitleStyle::Box => SettingsSubtitleStyle::Box,
    }
}

fn style_from(style: SettingsSubtitleStyle) -> SubtitleStyle {
    match style {
        SettingsSubtitleStyle::Outline => SubtitleStyle::Outline,
        SettingsSubtitleStyle::Box => SubtitleStyle::Box,
    }
}

fn player_of(player: AndroidPlayer) -> SettingsPlayer {
    match player {
        AndroidPlayer::Media3 => SettingsPlayer::Media3,
        AndroidPlayer::Mpv => SettingsPlayer::Mpv,
    }
}

fn player_from(player: SettingsPlayer) -> AndroidPlayer {
    match player {
        SettingsPlayer::Media3 => AndroidPlayer::Media3,
        SettingsPlayer::Mpv => AndroidPlayer::Mpv,
    }
}

fn subtitle_mode_of(mode: SubtitleMode) -> SettingsSubtitleMode {
    match mode {
        SubtitleMode::Default => SettingsSubtitleMode::Default,
        SubtitleMode::Smart => SettingsSubtitleMode::Smart,
        SubtitleMode::OnlyForced => SettingsSubtitleMode::OnlyForced,
        SubtitleMode::Always => SettingsSubtitleMode::Always,
        SubtitleMode::Off => SettingsSubtitleMode::Off,
        _ => SettingsSubtitleMode::Default,
    }
}

fn subtitle_mode_from(mode: SettingsSubtitleMode) -> SubtitleMode {
    match mode {
        SettingsSubtitleMode::Default => SubtitleMode::Default,
        SettingsSubtitleMode::Smart => SubtitleMode::Smart,
        SettingsSubtitleMode::OnlyForced => SubtitleMode::OnlyForced,
        SettingsSubtitleMode::Always => SubtitleMode::Always,
        SettingsSubtitleMode::Off => SubtitleMode::Off,
    }
}

fn segment_of(kind: SegmentKind) -> SettingsSegmentKind {
    match kind {
        SegmentKind::Intro => SettingsSegmentKind::Intro,
        SegmentKind::Recap => SettingsSegmentKind::Recap,
        SegmentKind::Preview => SettingsSegmentKind::Preview,
        SegmentKind::Commercial => SettingsSegmentKind::Commercial,
        SegmentKind::Outro => SettingsSegmentKind::Outro,
    }
}

fn segment_from(kind: SettingsSegmentKind) -> SegmentKind {
    match kind {
        SettingsSegmentKind::Intro => SegmentKind::Intro,
        SettingsSegmentKind::Recap => SegmentKind::Recap,
        SettingsSegmentKind::Preview => SegmentKind::Preview,
        SettingsSegmentKind::Commercial => SegmentKind::Commercial,
        SettingsSegmentKind::Outro => SegmentKind::Outro,
    }
}

fn skip_of(action: SkipAction) -> SettingsSkipAction {
    match action {
        SkipAction::Ask => SettingsSkipAction::Ask,
        SkipAction::Skip => SettingsSkipAction::Skip,
        SkipAction::Off => SettingsSkipAction::Off,
    }
}

fn skip_from(action: SettingsSkipAction) -> SkipAction {
    match action {
        SettingsSkipAction::Ask => SkipAction::Ask,
        SettingsSkipAction::Skip => SkipAction::Skip,
        SettingsSkipAction::Off => SkipAction::Off,
    }
}

fn media_of(kind: MediaKind) -> SettingsTrackMedia {
    match kind {
        MediaKind::Movie => SettingsTrackMedia::Movie,
        MediaKind::Series => SettingsTrackMedia::Series,
        MediaKind::Anime => SettingsTrackMedia::Anime,
    }
}

fn media_from(kind: SettingsTrackMedia) -> MediaKind {
    match kind {
        SettingsTrackMedia::Movie => MediaKind::Movie,
        SettingsTrackMedia::Series => MediaKind::Series,
        SettingsTrackMedia::Anime => MediaKind::Anime,
    }
}

fn preference_of(preference: Option<&Preference>) -> SettingsTrackPreference {
    match preference {
        None => SettingsTrackPreference::Server,
        Some(Preference::Original) => SettingsTrackPreference::Original,
        Some(Preference::Off) => SettingsTrackPreference::Off,
        Some(Preference::Language(code)) => SettingsTrackPreference::Language { code: code.clone() },
    }
}

fn preference_from(preference: SettingsTrackPreference) -> Option<Preference> {
    match preference {
        SettingsTrackPreference::Server => None,
        SettingsTrackPreference::Original => Some(Preference::Original),
        SettingsTrackPreference::Off => Some(Preference::Off),
        SettingsTrackPreference::Language { code } => Some(Preference::Language(code)),
    }
}

impl DeviceSettings {
    fn of(config: &Config) -> Self {
        Self {
            theme: theme_of(config.theme),
            theme_reset: rules::theme_reset(config),
            text_size: config.text_size,
            text_size_reset: rules::text_size_reset(config),
            text_sizes: rules::TEXT_SIZES.to_vec(),
            animations: config.animations.unwrap_or(true),
            animations_reset: !config.animations.unwrap_or(true),
            hide_spoilers: config.hide_spoilers.unwrap_or(false),
            hide_spoilers_reset: config.hide_spoilers.unwrap_or(false),
            language: config.language.map(language_of),
            language_reset: rules::language_reset(config),
            autoplay_next_episode: config.autoplay_next_episode.unwrap_or(true),
            autoplay_next_episode_reset: !config.autoplay_next_episode.unwrap_or(true),
            seek_step: rules::seek_step(config),
            seek_step_reset: rules::seek_step_reset(config),
            seek_steps: SEEK_STEPS.to_vec(),
            default_speed: rules::default_speed(config),
            default_speed_reset: rules::default_speed_reset(config),
            speeds: Adjustments::SPEEDS.to_vec(),
            streaming_bitrate: rules::bitrate_choice(config),
            streaming_bitrate_reset: rules::bitrate_reset(config),
            bitrates: rules::BITRATES_MBPS.to_vec(),
            cast_bitrate: rules::cast_bitrate_choice(config),
            cast_bitrate_reset: rules::cast_bitrate_reset(config),
            prefer_hevc: config.prefer_hevc.unwrap_or(false),
            prefer_hevc_reset: config.prefer_hevc.unwrap_or(false),
            prefer_av1: config.prefer_av1.unwrap_or(false),
            prefer_av1_reset: config.prefer_av1.unwrap_or(false),
            player: player_of(config.android_player.unwrap_or_default()),
            player_reset: config.android_player.unwrap_or_default() != AndroidPlayer::default(),
            subtitle_color: color_of(config.subtitle_color.unwrap_or_default()),
            subtitle_color_reset: config.subtitle_color.unwrap_or_default() != SubtitleColor::default(),
            subtitle_style: style_of(config.subtitle_style.unwrap_or_default()),
            subtitle_style_reset: config.subtitle_style.unwrap_or_default() != SubtitleStyle::default(),
            subtitle_scale: rules::subtitle_scale(config),
            subtitle_scale_reset: rules::subtitle_scale(config) != 1.,
            subtitle_scales: rules::subtitle_scales(rules::subtitle_scale(config)),
            subtitle_position: rules::subtitle_position(config),
            subtitle_position_reset: rules::subtitle_position(config) != Adjustments::BOTTOM,
            subtitle_positions: rules::subtitle_positions(rules::subtitle_position(config)),
            subtitle_sync_auto_select: config.subtitle_sync_auto_select(),
            subtitle_sync_auto_select_reset: !config.subtitle_sync_auto_select(),
            subtitle_sync_reset_delay: config.subtitle_sync_reset_delay(),
            subtitle_sync_reset_delay_reset: !config.subtitle_sync_reset_delay(),
            wifi_only: config.download_wifi_only_with(tabbyfin_core::config::PlatformCaps::ANDROID),
            wifi_only_reset: !config.download_wifi_only_with(tabbyfin_core::config::PlatformCaps::ANDROID),
            hide_watched_in_latest: config.home.hide_watched_in_latest(),
            hide_watched_in_latest_reset: !config.home.hide_watched_in_latest(),
            home_latest_hidden: config.home.latest_hidden.clone(),
            check_for_updates: config.check_for_updates.unwrap_or(true),
            check_for_updates_reset: !config.check_for_updates.unwrap_or(true),
            skip_actions: rules::SKIP_KINDS
                .iter()
                .map(|&kind| {
                    let (action, reset) = rules::skip_choice(config, kind);
                    SettingsSkipChoice {
                        kind: segment_of(kind),
                        action: skip_of(action),
                        reset,
                    }
                })
                .collect(),
        }
    }
}

/// A change to one device setting, saved into the config file. \`None\` on a value puts the key
/// back to its absence (the undo button); values themselves include the picker's default.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum DeviceChange {
    Theme {
        value: Option<SettingsTheme>,
    },
    TextSize {
        percent: Option<u16>,
    },
    Animations {
        on: Option<bool>,
    },
    HideSpoilers {
        on: Option<bool>,
    },
    Language {
        language: Option<SettingsLanguage>,
        system: SettingsLanguage,
    },
    AutoplayNextEpisode {
        on: Option<bool>,
    },
    SeekStep {
        seconds: Option<u32>,
    },
    DefaultSpeed {
        speed: Option<f64>,
    },
    MaxBitrate {
        mbps: Option<i32>,
    },
    CastBitrate {
        mbps: Option<i32>,
    },
    PreferHevc {
        on: Option<bool>,
    },
    PreferAv1 {
        on: Option<bool>,
    },
    Player {
        player: Option<SettingsPlayer>,
    },
    SubtitleColor {
        color: Option<SettingsSubtitleColor>,
    },
    SubtitleStyle {
        style: Option<SettingsSubtitleStyle>,
    },
    SubtitleScale {
        scale: Option<f64>,
    },
    SubtitlePosition {
        position: Option<u8>,
    },
    SubtitleSyncAutoSelect {
        on: Option<bool>,
    },
    SubtitleSyncResetDelay {
        on: Option<bool>,
    },
    WifiOnly {
        on: Option<bool>,
    },
    HideWatchedInLatest {
        on: Option<bool>,
    },
    HomeLibraryShown {
        id: String,
        shown: Option<bool>,
    },
    CheckForUpdates {
        on: Option<bool>,
    },
    SkipAction {
        kind: SettingsSegmentKind,
        action: Option<SettingsSkipAction>,
    },
    TrackKnown {
        code: String,
    },
    TrackDefault {
        kind: SettingsTrackMedia,
        audio: bool,
        preference: SettingsTrackPreference,
    },
    TrackReset {
        kind: SettingsTrackMedia,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HomeLibrary {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AccountInfo {
    pub user: String,
    pub server: String,
    pub address: String,
    pub server_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageInfo {
    pub image_cache_dir: String,
    pub image_cache_size: String,
    pub logs_dir: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KnownLanguageChoice {
    pub code: String,
    pub label: String,
    pub known: bool,
    pub separated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TrackChoiceRow {
    pub preference: SettingsTrackPreference,
    pub label: String,
    pub separated: bool,
    pub audio_selected: bool,
    pub audio_enabled: bool,
    pub subtitles_selected: bool,
    pub subtitles_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TrackLanguagePicker {
    pub kind: SettingsTrackMedia,
    pub rows: Vec<TrackChoiceRow>,
    pub audio_label: String,
    pub subtitles_label: String,
    pub summary: String,
    pub reset: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TrackLanguageSettings {
    pub known: Vec<String>,
    pub known_summary: String,
    pub known_choices: Vec<KnownLanguageChoice>,
    pub media: Vec<TrackLanguagePicker>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerLanguageChoice {
    pub code: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerLanguageSettings {
    pub audio_language: String,
    pub audio_choices: Vec<ServerLanguageChoice>,
    pub play_default_audio: bool,
    pub remember_audio: bool,
    pub subtitle_language: String,
    pub subtitle_choices: Vec<ServerLanguageChoice>,
    pub subtitle_mode: SettingsSubtitleMode,
    pub remember_subtitles: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ServerChange {
    AudioLanguage { code: String },
    PlayDefaultAudio { on: bool },
    RememberAudio { on: bool },
    SubtitleLanguage { code: String },
    SubtitleMode { mode: SettingsSubtitleMode },
    RememberSubtitles { on: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ServerSaveState {
    pub saved: u32,
    pub failed: u32,
    pub busy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SubtitleSyncStatus {
    Available,
    NoAccess,
    Missing,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum IntroSkipperStatus {
    Available,
    Missing,
    NotActive,
    AdminRequired,
    Failed,
}

// ---------------------------------------------------------------------------------------------
// Free reads and pure choices.

/// The device settings now on this phone.
#[uniffi::export]
pub fn device_settings() -> DeviceSettings {
    DeviceSettings::of(&Config::load())
}

/// The system's interface language from the phone's locale tags, as the engine resolves it.
#[uniffi::export]
pub fn system_interface_language(tags: Vec<String>) -> SettingsLanguage {
    language_of(Language::system_from(tags))
}

/// The app's version.
#[uniffi::export]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// The app's own folder in the image cache. Its image loader keeps an index of the files there, so
/// only that clears it.
const PICTURES: &str = "pictures";

/// Where the app keeps the pictures it loads: in the folder Storage shows the size of.
#[uniffi::export]
pub fn image_cache_folder() -> String {
    config::cache_dir().join("images").join(PICTURES).display().to_string()
}

/// Empties `dir` of all but `keep`. One that isn't there is empty.
fn clear_folder(dir: &std::path::Path, keep: &str) -> std::io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name() == keep {
            continue;
        }
        if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        } else {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Where downloads are kept on this phone.
#[uniffi::export]
pub fn downloads_folder() -> String {
    config::downloads_dir().display().to_string()
}

/// The track-language section's pickers, known languages and summaries.
#[uniffi::export]
pub fn track_language_settings() -> TrackLanguageSettings {
    let config = Config::load();
    let prefs = &config.track_languages;
    let known = prefs.known.clone().unwrap_or_default();
    let saved: Vec<&str> = rules::TRACK_MEDIA
        .iter()
        .flat_map(|&kind| {
            let defaults = prefs.defaults(kind);
            [&defaults.audio, &defaults.subtitles]
                .into_iter()
                .filter_map(|pref| match pref {
                    Some(Preference::Language(code)) => Some(code.as_str()),
                    _ => None,
                })
        })
        .collect();
    let languages = track_languages::choices(&known, saved);
    let known_summary = if known.is_empty() {
        tr!("settings-known-languages-choose")
    } else {
        languages
            .iter()
            .take(known.len())
            .map(|(_, label)| *label)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let known_choices = languages
        .iter()
        .enumerate()
        .map(|(index, &(code, label))| KnownLanguageChoice {
            code: code.to_owned(),
            label: label.to_owned(),
            known: known.iter().any(|known| known == code),
            separated: index == known.len() && index < languages.len(),
        })
        .collect();
    let track_label = |preference: Option<&Preference>| match preference {
        None => tr!("settings-track-language-server"),
        Some(Preference::Original) => tr!("settings-track-language-original"),
        Some(Preference::Off) => tr!("settings-track-language-off"),
        Some(Preference::Language(code)) => rules::language_label(code, &languages),
    };
    let media = rules::TRACK_MEDIA
        .iter()
        .map(|&kind| {
            let defaults = prefs.defaults(kind);
            let rows = rules::track_picker_rows(&languages, known.len(), &defaults.audio, &defaults.subtitles)
                .into_iter()
                .enumerate()
                .map(|(index, row)| {
                    let label = match index {
                        0 => tr!("settings-track-language-server"),
                        1 => tr!("settings-track-language-original"),
                        2 => tr!("settings-track-language-off"),
                        _ => languages[index - 3].1.to_owned(),
                    };
                    TrackChoiceRow {
                        preference: preference_of(row.preference.as_ref()),
                        label,
                        separated: row.separated,
                        audio_selected: row.audio == Some(true),
                        audio_enabled: row.audio.is_some(),
                        subtitles_selected: row.subtitles == Some(true),
                        subtitles_enabled: row.subtitles.is_some(),
                    }
                })
                .collect();
            let audio_label = track_label(defaults.audio.as_ref());
            let subtitles_label = track_label(defaults.subtitles.as_ref());
            let summary = tr!(
                "settings-track-languages-opener-value",
                audio = audio_label.as_str(),
                subtitles = subtitles_label.as_str()
            );
            TrackLanguagePicker {
                kind: media_of(kind),
                rows,
                audio_label,
                subtitles_label,
                summary,
                reset: defaults.audio.is_some() || defaults.subtitles.is_some(),
            }
        })
        .collect();
    TrackLanguageSettings {
        known,
        known_summary,
        known_choices,
        media,
    }
}

// ---------------------------------------------------------------------------------------------
// Saving device settings.

fn save(change: impl FnOnce(&mut Config)) -> Result<Config, BridgeError> {
    Config::update(change).map_err(|err| {
        tracing::warn!("failed to save config: {err:#}");
        BridgeError::Coded {
            code: "config-save".into(),
            message_id: "settings-config-save-failed".into(),
            args: HashMap::new(),
        }
    })
}

fn apply_device_change(services: &mut Services, change: DeviceChange) -> Result<Config, BridgeError> {
    match change {
        DeviceChange::Theme { value } => save(move |config| config.theme = value.map(theme_from).unwrap_or_default()),
        DeviceChange::TextSize { percent } => save(move |config| config.text_size = percent),
        DeviceChange::Animations { on } => save(move |config| config.animations = on),
        DeviceChange::HideSpoilers { on } => save(move |config| config.hide_spoilers = on),
        DeviceChange::Language { language, system } => {
            let chosen = language.map(language_from);
            let config = save(move |config| config.language = chosen)?;
            tabbyfin_i18n::apply(config.language.unwrap_or_else(|| language_from(system)));
            Ok(config)
        }
        DeviceChange::AutoplayNextEpisode { on } => save(move |config| config.autoplay_next_episode = on),
        DeviceChange::SeekStep { seconds } => {
            let stored = seconds.filter(|&seconds| seconds != DEFAULT_SEEK_STEP);
            let config = save(move |config| config.seek_step = stored)?;
            services.playback.set_seek_step(config.seek_step);
            Ok(config)
        }
        DeviceChange::DefaultSpeed { speed } => {
            let stored = speed.filter(|&speed| speed != 1.);
            let config = save(move |config| config.default_speed = stored)?;
            services.playback.set_default_speed(config.default_speed.unwrap_or(1.));
            Ok(config)
        }
        DeviceChange::MaxBitrate { mbps } => match mbps {
            Some(mbps) => save(move |config| rules::apply_bitrate(config, mbps)),
            None => save(|config| {
                config.automatic_bitrate = None;
                config.max_streaming_bitrate = None;
            }),
        },
        DeviceChange::CastBitrate { mbps } => {
            let stored = mbps.filter(|&mbps| mbps > 0).map(|mbps| mbps as u64 * 1_000_000);
            let config = save(move |config| config.cast_max_bitrate = stored)?;
            services.cast.set_max_bitrate(config.cast_max_bitrate);
            Ok(config)
        }
        DeviceChange::PreferHevc { on } => save(move |config| config.prefer_hevc = on),
        DeviceChange::PreferAv1 { on } => save(move |config| config.prefer_av1 = on),
        DeviceChange::Player { player } => save(move |config| config.android_player = player.map(player_from)),
        DeviceChange::SubtitleColor { color } => save(move |config| config.subtitle_color = color.map(color_from)),
        DeviceChange::SubtitleStyle { style } => save(move |config| config.subtitle_style = style.map(style_from)),
        DeviceChange::SubtitleScale { scale } => {
            let effective = scale.unwrap_or(1.);
            let stored = Some(effective).filter(|&scale| scale != 1.);
            let config = save(move |config| config.subtitle_scale = stored)?;
            services.playback.set_subtitle_scale(effective);
            Ok(config)
        }
        DeviceChange::SubtitlePosition { position } => {
            let effective = position.unwrap_or(Adjustments::BOTTOM);
            let stored = Some(effective).filter(|&position| position != Adjustments::BOTTOM);
            let config = save(move |config| config.subtitle_position = stored)?;
            services.playback.set_subtitle_position(effective);
            Ok(config)
        }
        DeviceChange::SubtitleSyncAutoSelect { on } => save(move |config| config.subtitle_sync_auto_select = on),
        DeviceChange::SubtitleSyncResetDelay { on } => save(move |config| config.subtitle_sync_reset_delay = on),
        DeviceChange::WifiOnly { on } => {
            let config = save(move |config| config.download_wifi_only = on)?;
            services
                .downloads
                .set_wifi_only(config.download_wifi_only_with(tabbyfin_core::config::PlatformCaps::ANDROID));
            Ok(config)
        }
        DeviceChange::HideWatchedInLatest { on } => {
            let config = save(move |config| config.home.hide_watched_in_latest = on)?;
            services.user_data += 1;
            Ok(config)
        }
        DeviceChange::HomeLibraryShown { id, shown } => {
            let show = shown.unwrap_or(true);
            let config = save(move |config| {
                config.home.latest_hidden.retain(|hidden| hidden != &id);
                if !show {
                    config.home.latest_hidden.push(id);
                }
            })?;
            services.user_data += 1;
            Ok(config)
        }
        DeviceChange::CheckForUpdates { on } => save(move |config| config.check_for_updates = on),
        DeviceChange::SkipAction { kind, action } => {
            let kind = segment_from(kind);
            let action = action.map(skip_from);
            save(move |config| config.skip_actions.set(kind, action))
        }
        DeviceChange::TrackKnown { code } => save(move |config| {
            let known = config.track_languages.known.get_or_insert_with(Vec::new);
            if let Some(index) = known.iter().position(|known| known == &code) {
                known.remove(index);
            } else {
                known.push(code);
            }
        }),
        DeviceChange::TrackDefault {
            kind,
            audio,
            preference,
        } => {
            let kind = media_from(kind);
            let chosen = preference_from(preference);
            save(move |config| {
                let defaults = config.track_languages.defaults_mut(kind);
                let slot = if audio {
                    &mut defaults.audio
                } else {
                    &mut defaults.subtitles
                };
                if *slot == chosen {
                    *slot = None;
                } else {
                    *slot = chosen;
                }
            })
        }
        DeviceChange::TrackReset { kind } => {
            let kind = media_from(kind);
            save(move |config| {
                let defaults = config.track_languages.defaults_mut(kind);
                defaults.audio = None;
                defaults.subtitles = None;
            })
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Reading the server, storage and jobs.

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let Ok(kind) = entry.file_type() else {
                return 0;
            };
            if kind.is_dir() {
                dir_size(&entry.path())
            } else if kind.is_file() {
                entry.metadata().map(|metadata| metadata.len()).unwrap_or(0)
            } else {
                0
            }
        })
        .sum()
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, BridgeError> {
    let (send, receive) = tokio::sync::oneshot::channel();
    crate::runtime::spawn(async move {
        let result = tokio::task::spawn_blocking(work).await.map_err(|err| {
            tracing::warn!("a settings job didn't finish: {err}");
            BridgeError::coded("task", "shell-error-broken")
        });
        let _ = send.send(result);
    });
    receive.await.map_err(|_| BridgeError::cancelled())?
}

fn language_choices(languages: &[(String, String)], current: &str) -> Vec<ServerLanguageChoice> {
    let mut choices = vec![ServerLanguageChoice {
        code: String::new(),
        label: tr!("settings-any-language"),
    }];
    choices.extend(languages.iter().map(|(code, name)| ServerLanguageChoice {
        code: code.clone(),
        label: name.clone(),
    }));
    if !choices.iter().any(|choice| choice.code == current) {
        choices.push(ServerLanguageChoice {
            code: current.to_owned(),
            label: current.to_owned(),
        });
    }
    choices
}

/// Tracks a language code's name through the server's cultures, its normalised code and the
/// bundled catalog.
fn track_language_name(code: &str, languages: &[(String, String)]) -> String {
    rules::server_language_name(code, languages)
}

fn track_detail(audio: Option<&str>, subtitles: Option<&str>, languages: &[(String, String)]) -> String {
    let audio = audio
        .filter(|code| !code.trim().is_empty())
        .map(|code| track_language_name(code, languages));
    let subtitles = subtitles
        .filter(|code| !code.trim().is_empty())
        .map(|code| track_language_name(code, languages));
    match (audio, subtitles) {
        (Some(audio), Some(subtitles)) => tr!(
            "settings-track-languages-server-both",
            audio = audio,
            subtitles = subtitles
        ),
        (Some(audio), None) => tr!("settings-track-languages-server-audio", audio = audio),
        (None, Some(subtitles)) => {
            tr!("settings-track-languages-server-subtitles", subtitles = subtitles)
        }
        (None, None) => tr!("settings-track-languages-server-none"),
    }
}

fn open_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "android")]
    {
        let _ = path;
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Android has no file manager command to open a folder with",
        ))
    }
    #[cfg(not(target_os = "android"))]
    {
        #[cfg(target_os = "windows")]
        let program = "explorer";
        #[cfg(target_os = "macos")]
        let program = "open";
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let program = "xdg-open";
        let mut child = std::process::Command::new(program).arg(path).spawn()?;
        child.wait().map(|_| ())
    }
}

/// Opens the logs folder. Android has no file-manager command here, so it says it couldn't.
#[uniffi::export]
pub fn open_logs_folder() -> Result<(), BridgeError> {
    let dir = tabbyfin_core::config::log_dir();
    open_folder(&dir).map_err(|err| {
        tracing::warn!("couldn't open {}: {err}", dir.display());
        BridgeError::Coded {
            code: "logs-folder".into(),
            message_id: "settings-logs-folder-failed".into(),
            args: HashMap::from([("path".to_owned(), dir.display().to_string())]),
        }
    })
}

// ---------------------------------------------------------------------------------------------
// Session exports.

#[uniffi::export]
impl LiveSession {
    /// Saves one device setting and returns the settings in effect after it. The engine's
    /// playback, downloads and cast follow at once where the setting applies to them.
    pub async fn change_device_setting(&self, change: DeviceChange) -> Result<DeviceSettings, BridgeError> {
        let config = self
            .see(move |services| apply_device_change(services, change))
            .await??;
        Ok(DeviceSettings::of(&config))
    }

    /// Who's signed in, on what server, and where it is. No token.
    pub async fn account_info(&self) -> Result<AccountInfo, BridgeError> {
        self.see(|services| AccountInfo {
            user: services.session.user.name.clone(),
            server: services
                .session
                .server
                .server_name
                .clone()
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Jellyfin".into()),
            address: services
                .session
                .client
                .base_url()
                .as_str()
                .trim_end_matches('/')
                .to_owned(),
            server_version: services
                .session
                .server
                .version
                .clone()
                .filter(|version| !version.is_empty())
                .unwrap_or_else(|| "?".into()),
        })
        .await
    }

    /// The film and TV libraries Home's switches cover. A server that can't answer leaves the
    /// section with the other rows only.
    pub async fn home_libraries(&self) -> Vec<HomeLibrary> {
        let client = self.client.clone();
        let views = match self.ask(async move { client.user_views().await }).await {
            Ok(views) => rules::home_libraries(views.items),
            Err(err) => {
                tracing::warn!("couldn't list the libraries for Home's settings: {err:?}");
                return Vec::new();
            }
        };
        views
            .into_iter()
            .map(|view| HomeLibrary {
                id: view.id,
                name: view.name,
            })
            .collect()
    }

    /// What the server's own language preferences are set to, for the Jellyfin default row of
    /// the combined track picker.
    pub async fn server_track_detail(&self) -> String {
        let client = self.client.clone();
        let user = match self
            .ask(async move {
                client
                    .current_user()
                    .await
                    .map(|user| user.configuration.unwrap_or_default())
            })
            .await
        {
            Ok(config) => config,
            Err(err) => {
                tracing::warn!("couldn't read the server's track preferences: {err:?}");
                return tr!("settings-track-languages-server-none");
            }
        };
        let client = self.client.clone();
        let cultures = match self.ask(async move { client.cultures().await }).await {
            Ok(cultures) => rules::language_list(cultures),
            Err(err) => {
                tracing::warn!("couldn't read the server's languages: {err:?}");
                Vec::new()
            }
        };
        track_detail(
            user.audio_language_preference.as_deref(),
            user.subtitle_language_preference.as_deref(),
            &cultures,
        )
    }

    /// The user's configuration on the server, with the server's languages offered by the
    /// pickers. Fails with a coded error the section shows with Retry.
    pub async fn server_language_settings(&self) -> Result<ServerLanguageSettings, BridgeError> {
        let client = self.client.clone();
        let user = self
            .ask(async move {
                client
                    .current_user()
                    .await
                    .map(|user| user.configuration.unwrap_or_default())
            })
            .await?;
        let client = self.client.clone();
        let cultures = self.ask(async move { client.cultures().await }).await?;
        let languages = rules::language_list(cultures);
        let audio_language = user.audio_language_preference.clone().unwrap_or_default();
        let subtitle_language = user.subtitle_language_preference.clone().unwrap_or_default();
        Ok(ServerLanguageSettings {
            audio_choices: language_choices(&languages, &audio_language),
            audio_language,
            play_default_audio: user.play_default_audio_track,
            remember_audio: user.remember_audio_selections,
            subtitle_choices: language_choices(&languages, &subtitle_language),
            subtitle_language,
            subtitle_mode: subtitle_mode_of(user.subtitle_mode),
            remember_subtitles: user.remember_subtitle_selections,
        })
    }

    /// Queues one change to the user's configuration on the server. The engine saves one at a
    /// time and says when it fails.
    pub fn change_server(&self, change: ServerChange) {
        let mut changes = UserConfigurationChanges::default();
        match change {
            ServerChange::AudioLanguage { code } => {
                changes.audio_language_preference = Some(code);
            }
            ServerChange::PlayDefaultAudio { on } => {
                changes.play_default_audio_track = Some(on);
            }
            ServerChange::RememberAudio { on } => {
                changes.remember_audio_selections = Some(on);
            }
            ServerChange::SubtitleLanguage { code } => {
                changes.subtitle_language_preference = Some(code);
            }
            ServerChange::SubtitleMode { mode } => {
                changes.subtitle_mode = Some(subtitle_mode_from(mode));
            }
            ServerChange::RememberSubtitles { on } => {
                changes.remember_subtitle_selections = Some(on);
            }
        }
        self.act(move |services| services.save_user_configuration(changes));
    }

    /// How the server-side saves are going, and how many have finished.
    pub async fn server_save_state(&self) -> Result<ServerSaveState, BridgeError> {
        self.see(|services| {
            let (saved, failed) = services.config_saves.outcomes();
            ServerSaveState {
                saved,
                failed,
                busy: services.config_saves.busy(),
            }
        })
        .await
    }

    /// Asks the server whether LAPSE is installed and this account can sync.
    pub async fn check_subtitle_sync(&self) -> SubtitleSyncStatus {
        let client = self.client.clone();
        match self.ask(async move { client.lapse_access().await }).await {
            Ok(access) if access.can_edit_subtitles => SubtitleSyncStatus::Available,
            Ok(_) => SubtitleSyncStatus::NoAccess,
            Err(BridgeError::Coded { code, .. }) if code == "not-found" => SubtitleSyncStatus::Missing,
            Err(err) => {
                tracing::warn!("couldn't check the LAPSE plugin: {err:?}");
                SubtitleSyncStatus::Failed
            }
        }
    }

    /// Asks the server for its installed plugins and reports Intro Skipper's state.
    pub async fn check_intro_skipper(&self) -> IntroSkipperStatus {
        let client = self.client.clone();
        match self.ask(async move { client.installed_plugins().await }).await {
            Ok(plugins) => match rules::intro_skipper_availability(&plugins) {
                rules::IntroSkipperAvailability::Missing => IntroSkipperStatus::Missing,
                rules::IntroSkipperAvailability::Available => IntroSkipperStatus::Available,
                rules::IntroSkipperAvailability::NotActive => IntroSkipperStatus::NotActive,
            },
            Err(BridgeError::Coded { code, .. }) if code == "forbidden" => IntroSkipperStatus::AdminRequired,
            Err(err) => {
                tracing::warn!("couldn't list the server's plugins: {err:?}");
                IntroSkipperStatus::Failed
            }
        }
    }

    /// Where the image cache and logs are, and how much the image cache takes.
    pub async fn storage_info(&self) -> Result<StorageInfo, BridgeError> {
        let cache = config::cache_dir().join("images");
        let logs = config::log_dir();
        let image_cache_dir = cache.display().to_string();
        let logs_dir = logs.display().to_string();
        let bytes = blocking(move || dir_size(&cache)).await?;
        Ok(StorageInfo {
            image_cache_dir,
            image_cache_size: tabbyfin_engine::downloads::bytes(bytes),
            logs_dir,
        })
    }

    /// Deletes the image cache's folder and says how it went, as the desktop's Settings does.
    pub async fn clear_image_cache(&self) -> Result<(), BridgeError> {
        let dir = config::cache_dir().join("images");
        let removed = blocking(move || clear_folder(&dir, PICTURES)).await?;
        match removed {
            Ok(()) => self.act(|services| {
                services.toast(Toast::success(tr!("settings-image-cache-cleared")));
            }),
            Err(err) => {
                tracing::warn!("clearing the image cache failed: {err}");
                self.act(|services| {
                    services.toast(Toast::error(tr!("settings-image-cache-failed")));
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use serde_json::json;
    use tabbyfin_core::config::{AndroidPlayer, Config};
    use tabbyfin_core::language::Language;
    use tabbyfin_core::markers::{SegmentKind, SkipAction};
    use tabbyfin_core::track_languages::Preference;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::*;
    use crate::live::{PlayerState, SessionEvent, SessionListener, Subtitles};

    struct Heard;

    impl SessionListener for Heard {
        fn on_player(&self, _: Option<PlayerState>) {}
        fn on_subtitles(&self, _: Subtitles) {}
        fn on_event(&self, _: SessionEvent) {}
    }

    fn open(server: &FixtureServer) -> Arc<LiveSession> {
        LiveSession::open(session(server), Arc::new(Heard))
    }

    #[test]
    fn device_defaults_are_the_ones_the_page_shows() {
        let _config = ConfigDir::new("bridge-settings-defaults");
        let settings = device_settings();
        assert_eq!(settings.theme, SettingsTheme::System);
        assert!(!settings.theme_reset);
        assert_eq!(settings.text_size, None);
        assert!(!settings.text_size_reset);
        assert!(settings.animations);
        assert!(!settings.animations_reset);
        assert!(!settings.hide_spoilers);
        assert_eq!(settings.language, None);
        assert!(!settings.language_reset);
        assert!(settings.autoplay_next_episode);
        assert_eq!(settings.seek_step, 10);
        assert!(!settings.seek_step_reset);
        assert_eq!(settings.default_speed, 1.);
        assert_eq!(settings.streaming_bitrate, 0);
        assert!(!settings.streaming_bitrate_reset);
        assert_eq!(settings.cast_bitrate, 0);
        assert!(!settings.cast_bitrate_reset);
        assert!(!settings.prefer_hevc && !settings.prefer_av1);
        assert_eq!(settings.player, SettingsPlayer::Media3);
        assert_eq!(settings.subtitle_color, SettingsSubtitleColor::White);
        assert_eq!(settings.subtitle_style, SettingsSubtitleStyle::Outline);
        assert_eq!(settings.subtitle_scale, 1.);
        assert_eq!(settings.subtitle_position, 100);
        assert!(settings.subtitle_sync_auto_select && settings.subtitle_sync_reset_delay);
        assert!(settings.wifi_only);
        assert!(settings.hide_watched_in_latest);
        assert!(settings.check_for_updates);
        assert_eq!(settings.skip_actions.len(), 5);
        assert_eq!(settings.skip_actions[0].action, SettingsSkipAction::Ask);
        assert!(!settings.skip_actions[0].reset);
        assert_eq!(settings.skip_actions[4].action, SettingsSkipAction::Off);
        assert!(!settings.skip_actions[4].reset);
    }

    #[test]
    fn a_device_change_is_saved_like_the_desktop_and_returns_its_effects() {
        let _config = ConfigDir::new("bridge-settings-saves");
        let server = FixtureServer::start();
        let live = open(&server);
        let change = |change| {
            block_on({
                let live = Arc::clone(&live);
                async move { live.change_device_setting(change).await }
            })
        };

        let settings = change(DeviceChange::Animations { on: Some(false) }).unwrap();
        assert!(!settings.animations && settings.animations_reset);
        assert_eq!(Config::load().animations, Some(false));
        let settings = change(DeviceChange::Animations { on: None }).unwrap();
        assert!(settings.animations && !settings.animations_reset);
        assert_eq!(Config::load().animations, None);

        change(DeviceChange::MaxBitrate { mbps: Some(20) }).unwrap();
        assert_eq!(Config::load().max_streaming_bitrate, Some(20_000_000));
        assert_eq!(Config::load().automatic_bitrate, Some(false));
        let settings = change(DeviceChange::MaxBitrate { mbps: Some(-1) }).unwrap();
        assert_eq!(settings.streaming_bitrate, -1);
        assert_eq!(Config::load().automatic_bitrate, Some(true));
        assert_eq!(
            Config::load().max_streaming_bitrate,
            Some(20_000_000),
            "measuring keeps the cap it replaces"
        );
        let settings = change(DeviceChange::MaxBitrate { mbps: None }).unwrap();
        assert_eq!(settings.streaming_bitrate, 0);
        assert_eq!(Config::load().max_streaming_bitrate, None);
        assert_eq!(Config::load().automatic_bitrate, None);

        change(DeviceChange::SubtitlePosition { position: Some(75) }).unwrap();
        assert_eq!(Config::load().subtitle_position, Some(75));
        let settings = change(DeviceChange::SubtitlePosition { position: None }).unwrap();
        assert_eq!(settings.subtitle_position, 100);
        assert_eq!(Config::load().subtitle_position, None);

        change(DeviceChange::Player {
            player: Some(SettingsPlayer::Mpv),
        })
        .unwrap();
        assert_eq!(Config::load().android_player, Some(AndroidPlayer::Mpv));
        let settings = change(DeviceChange::Player {
            player: Some(SettingsPlayer::Media3),
        })
        .unwrap();
        assert_eq!(Config::load().android_player, Some(AndroidPlayer::Media3));
        assert_eq!(settings.player, SettingsPlayer::Media3);
        assert!(!settings.player_reset);

        change(DeviceChange::WifiOnly { on: Some(false) }).unwrap();
        assert_eq!(Config::load().download_wifi_only, Some(false));
        change(DeviceChange::HomeLibraryShown {
            id: "films".into(),
            shown: Some(false),
        })
        .unwrap();
        assert_eq!(Config::load().home.latest_hidden, ["films"]);
        change(DeviceChange::HomeLibraryShown {
            id: "films".into(),
            shown: None,
        })
        .unwrap();
        assert!(Config::load().home.latest_hidden.is_empty());

        change(DeviceChange::SkipAction {
            kind: SettingsSegmentKind::Intro,
            action: Some(SettingsSkipAction::Skip),
        })
        .unwrap();
        assert_eq!(
            Config::load().skip_actions.setting(SegmentKind::Intro),
            Some(SkipAction::Skip)
        );
        change(DeviceChange::SkipAction {
            kind: SettingsSegmentKind::Intro,
            action: None,
        })
        .unwrap();
        assert_eq!(Config::load().skip_actions.setting(SegmentKind::Intro), None);
        assert_eq!(Config::load().skip_actions.get(SegmentKind::Intro), SkipAction::Ask);

        live.end();
    }

    #[test]
    fn track_language_choices_toggle_and_clear_the_way_the_picker_shows() {
        let _config = ConfigDir::new("bridge-settings-tracks");
        Config::update(|config| config.track_languages.known = Some(Vec::new())).unwrap();
        let server = FixtureServer::start();
        let live = open(&server);
        let change = |change| {
            block_on({
                let live = Arc::clone(&live);
                async move { live.change_device_setting(change).await }
            })
        };

        change(DeviceChange::TrackKnown { code: "ja".into() }).unwrap();
        assert_eq!(Config::load().track_languages.known, Some(vec!["ja".into()]));
        change(DeviceChange::TrackKnown { code: "ja".into() }).unwrap();
        assert_eq!(Config::load().track_languages.known, Some(Vec::new()));

        let original = DeviceChange::TrackDefault {
            kind: SettingsTrackMedia::Movie,
            audio: true,
            preference: SettingsTrackPreference::Original,
        };
        change(original.clone()).unwrap();
        assert_eq!(Config::load().track_languages.movie.audio, Some(Preference::Original));
        assert_eq!(Config::load().track_languages.movie.subtitles, None);
        // Choosing the selected button again puts that track back to Jellyfin default.
        change(original).unwrap();
        assert_eq!(Config::load().track_languages.movie.audio, None);

        change(DeviceChange::TrackDefault {
            kind: SettingsTrackMedia::Series,
            audio: false,
            preference: SettingsTrackPreference::Off,
        })
        .unwrap();
        assert_eq!(Config::load().track_languages.series.subtitles, Some(Preference::Off));
        change(DeviceChange::TrackReset {
            kind: SettingsTrackMedia::Movie,
        })
        .unwrap();
        assert_eq!(Config::load().track_languages.movie.audio, None);
        assert_eq!(Config::load().track_languages.movie.subtitles, None);
        assert_eq!(
            Config::load().track_languages.series.subtitles,
            Some(Preference::Off),
            "the reset clears only that media type"
        );

        // The picker's labels and opener summary come from the saved config.
        let settings = track_language_settings();
        let movie = settings
            .media
            .iter()
            .find(|picker| picker.kind == SettingsTrackMedia::Movie)
            .unwrap();
        assert_eq!(movie.rows[0].label, "Jellyfin default");
        assert!(!movie.rows[2].audio_enabled);
        assert!(movie.rows[0].audio_selected);
        assert!(movie.summary.contains("Audio:"));
        live.end();
    }

    #[test]
    fn language_change_persists_and_updates_the_engine_catalog() {
        let _config = ConfigDir::new("bridge-settings-language");
        let server = FixtureServer::start();
        let live = open(&server);
        let settings = block_on({
            let live = Arc::clone(&live);
            async move {
                live.change_device_setting(DeviceChange::Language {
                    language: Some(SettingsLanguage::Spanish),
                    system: SettingsLanguage::English,
                })
                .await
            }
        })
        .unwrap();
        assert_eq!(settings.language, Some(SettingsLanguage::Spanish));
        assert_eq!(Config::load().language, Some(Language::Spanish));
        assert_eq!(tabbyfin_i18n::current(), Language::Spanish);
        block_on({
            let live = Arc::clone(&live);
            async move {
                live.change_device_setting(DeviceChange::Language {
                    language: None,
                    system: SettingsLanguage::English,
                })
                .await
            }
        })
        .unwrap();
        assert_eq!(Config::load().language, None);
        assert_eq!(tabbyfin_i18n::current(), Language::English);
        live.end();
    }

    #[test]
    fn server_settings_load_and_save_through_the_engine_queue() {
        let _config = ConfigDir::new("bridge-settings-server");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Users/Me",
            &json!({
                "Name": "dev",
                "Id": "user",
                "Configuration": {
                    "AudioLanguagePreference": "eng",
                    "PlayDefaultAudioTrack": false,
                    "RememberAudioSelections": true,
                    "SubtitleLanguagePreference": "",
                    "SubtitleMode": "Smart",
                    "RememberSubtitleSelections": false,
                },
            }),
        );
        server.json("GET", "/Localization/Cultures", "cultures");
        server.status("POST", "/Users/Configuration", 204);
        let live = open(&server);

        let loaded = block_on({
            let live = Arc::clone(&live);
            async move { live.server_language_settings().await }
        })
        .unwrap();
        assert_eq!(loaded.audio_language, "eng");
        assert_eq!(loaded.audio_choices[0].code, "");
        assert!(loaded.audio_choices.iter().any(|choice| choice.code == "eng"));
        assert!(!loaded.play_default_audio && loaded.remember_audio);
        assert_eq!(loaded.subtitle_language, "");
        assert_eq!(loaded.subtitle_mode, SettingsSubtitleMode::Smart);
        assert!(!loaded.remember_subtitles);

        live.change_server(ServerChange::SubtitleMode {
            mode: SettingsSubtitleMode::Off,
        });
        let mut state: Option<ServerSaveState> = None;
        for _ in 0..100 {
            let current = block_on({
                let live = Arc::clone(&live);
                async move { live.server_save_state().await }
            })
            .unwrap();
            state = Some(current);
            if !current.busy && current.saved > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let state = state.unwrap();
        assert!(state.saved >= 1, "{state:?}");
        assert_eq!(state.failed, 0);
        assert!(server.requests("POST", "/Users/Configuration") >= 1);
        live.end();
    }

    #[test]
    fn plugin_checks_report_each_state_the_sections_show() {
        let _config = ConfigDir::new("bridge-settings-plugins");
        let server = FixtureServer::start();
        server.json_value("GET", "/Lapse/Access", &json!({"CanEditSubtitles": true}));
        server.json_value(
            "GET",
            "/Plugins",
            &json!([{"Id": "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b", "Status": "Active"}]),
        );
        let live = open(&server);
        assert_eq!(
            block_on({
                let live = Arc::clone(&live);
                async move { live.check_subtitle_sync().await }
            }),
            SubtitleSyncStatus::Available
        );
        assert_eq!(
            block_on({
                let live = Arc::clone(&live);
                async move { live.check_intro_skipper().await }
            }),
            IntroSkipperStatus::Available
        );
        live.end();

        let server = FixtureServer::start();
        server.status("GET", "/Lapse/Access", 404);
        server.status("GET", "/Plugins", 403);
        let live = open(&server);
        assert_eq!(
            block_on({
                let live = Arc::clone(&live);
                async move { live.check_subtitle_sync().await }
            }),
            SubtitleSyncStatus::Missing
        );
        assert_eq!(
            block_on({
                let live = Arc::clone(&live);
                async move { live.check_intro_skipper().await }
            }),
            IntroSkipperStatus::AdminRequired
        );
        live.end();
    }

    #[test]
    fn account_info_never_carries_the_token_and_storage_reads_the_cache_folder() {
        let _config = ConfigDir::new("bridge-settings-account");
        let server = FixtureServer::start();
        let live = open(&server);
        let info = block_on({
            let live = Arc::clone(&live);
            async move { live.account_info().await }
        })
        .unwrap();
        assert_eq!(info.user, "dev");
        assert!(!info.address.contains("token"));
        assert!(!info.address.contains("00000000"));
        let storage = block_on({
            let live = Arc::clone(&live);
            async move { live.storage_info().await }
        })
        .unwrap();
        assert!(storage.image_cache_dir.ends_with("images"));
        assert_eq!(storage.image_cache_size, "0 B");
        live.end();
    }
}
