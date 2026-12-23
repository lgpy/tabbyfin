//! The settings page's model: its sections and stores, the rows that describe each setting,
//! and the search that sifts them.

use rune::Icon;
use tabbyfin_core::markers::SegmentKind;
use tabbyfin_i18n::tr;

use crate::ui::icons;

pub(super) use super::defs::*;

/// Where a section's settings are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Store {
    /// This computer's config file.
    Device,
    /// Optional plugins connected to the server.
    Integrations,
    /// The signed-in user's configuration on the server.
    Server,
}

impl Store {
    pub const ALL: [Store; 3] = [Store::Device, Store::Integrations, Store::Server];

    pub fn title(self) -> String {
        match self {
            Store::Device => tr!("settings-store-device"),
            Store::Integrations => tr!("settings-store-integrations"),
            Store::Server => tr!("settings-store-server"),
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Store::Device => &icons::COMPUTER,
            Store::Integrations => &icons::SYNC,
            Store::Server => &icons::DNS,
        }
    }

    /// The one line the first section of a group opens with, when its tag doesn't say it all.
    pub fn kept_line(self) -> Option<String> {
        match self {
            Store::Device => None,
            Store::Integrations => Some(tr!("settings-kept-in-integrations")),
            Store::Server => Some(tr!("settings-kept-on-server")),
        }
    }
}

/// A page of the settings menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Pane {
    Appearance,
    Home,
    Playback,
    TrackLanguages,
    Audio,
    Subtitles,
    Downloads,
    Storage,
    About,
    SubtitleSync,
    IntroSkipper,
    Account,
    Languages,
}

impl Pane {
    /// Every section in the menu's order.
    pub const ALL: [Pane; 13] = [
        Pane::Appearance,
        Pane::Home,
        Pane::Playback,
        Pane::TrackLanguages,
        Pane::Audio,
        Pane::Subtitles,
        Pane::Downloads,
        Pane::Storage,
        Pane::About,
        Pane::SubtitleSync,
        Pane::IntroSkipper,
        Pane::Account,
        Pane::Languages,
    ];

    /// The sections this desktop build shows: Downloads is Android's and Audio is desktop's.
    pub fn shown() -> impl Iterator<Item = Pane> {
        Self::ALL
            .into_iter()
            .filter(|&pane| pane != Pane::Downloads)
            .filter(|&pane| pane != Pane::Audio || !cfg!(target_os = "android"))
    }

    pub fn store(self) -> Store {
        match self {
            Pane::Appearance
            | Pane::Home
            | Pane::Playback
            | Pane::TrackLanguages
            | Pane::Audio
            | Pane::Subtitles
            | Pane::Downloads
            | Pane::Storage
            | Pane::About => Store::Device,
            Pane::SubtitleSync | Pane::IntroSkipper => Store::Integrations,
            Pane::Account | Pane::Languages => Store::Server,
        }
    }

    pub fn title(self) -> String {
        match self {
            Pane::Appearance => tr!("settings-section-appearance"),
            Pane::Home => tr!("settings-section-home"),
            Pane::Playback => tr!("settings-section-playback"),
            Pane::TrackLanguages => tr!("settings-section-track-languages"),
            Pane::Audio => tr!("settings-section-audio"),
            Pane::Subtitles => tr!("settings-section-subtitles"),
            Pane::Downloads => tr!("settings-section-downloads"),
            Pane::Storage => tr!("settings-section-storage"),
            Pane::About => tr!("settings-section-about"),
            Pane::SubtitleSync => tr!("settings-section-subtitle-sync"),
            Pane::IntroSkipper => tr!("settings-section-intro-skipper"),
            Pane::Account => tr!("settings-section-account"),
            Pane::Languages => tr!("settings-section-languages"),
        }
    }

    pub fn icon(self) -> &'static Icon {
        match self {
            Pane::Appearance => &icons::PALETTE,
            Pane::Home => &icons::HOME,
            Pane::Playback => &icons::PLAY_CIRCLE,
            Pane::TrackLanguages => &icons::TRANSLATE,
            Pane::Audio => &icons::VOLUME_UP,
            Pane::Subtitles => &icons::SUBTITLES,
            Pane::Downloads => &icons::DOWNLOAD,
            Pane::Storage => &icons::STORAGE,
            Pane::About => &icons::INFO,
            Pane::SubtitleSync => &icons::SYNC,
            Pane::IntroSkipper => &icons::SKIP_NEXT,
            Pane::Account => &icons::ACCOUNT_CIRCLE,
            Pane::Languages => &icons::TRANSLATE,
        }
    }

    /// The suffix of the section's stable element keys.
    pub fn slug(self) -> &'static str {
        match self {
            Pane::Appearance => "appearance",
            Pane::Home => "home",
            Pane::Playback => "playback",
            Pane::TrackLanguages => "track-languages",
            Pane::Audio => "audio",
            Pane::Subtitles => "subtitles",
            Pane::Downloads => "downloads",
            Pane::Storage => "storage",
            Pane::About => "about",
            Pane::SubtitleSync => "subtitle-sync",
            Pane::IntroSkipper => "intro-skipper",
            Pane::Account => "account",
            Pane::Languages => "languages",
        }
    }
}

/// A description of one setting row: what it's called, what it does, the longer explanation,
/// the key it saves under, and the value in effect while that key is unset.
#[derive(Clone, Debug)]
pub(super) struct Row {
    pub pane: Pane,
    /// A stable element-key name for the row and its controls.
    pub id: String,
    pub label: String,
    pub description: String,
    pub detail: String,
    /// The config key, server field, or subject; empty for a row without one.
    pub key: &'static str,
    pub unset: String,
}

impl Row {
    pub fn with_detail(mut self, detail: String) -> Self {
        self.detail = detail;
        self
    }

    /// What the label's tooltip says: the longer story, then the key and where it lives.
    pub fn tooltip(&self) -> Option<String> {
        let saved = (!self.key.is_empty()).then(|| match self.pane.store() {
            Store::Device | Store::Integrations if self.unset.is_empty() => {
                tr!("settings-key-config", key = self.key)
            }
            Store::Device | Store::Integrations => {
                tr!("settings-key-config-unset", key = self.key, unset = self.unset.as_str())
            }
            Store::Server => tr!("settings-key-profile", key = self.key),
        });
        match (saved, self.detail.is_empty()) {
            (None, true) => None,
            (None, false) => Some(self.detail.clone()),
            (Some(saved), true) => Some(saved),
            (Some(saved), false) => Some(format!("{}\n\n{saved}", self.detail)),
        }
    }
}

pub(super) fn setting(
    pane: Pane,
    id: impl Into<String>,
    label: String,
    description: String,
    key: &'static str,
    unset: String,
) -> Row {
    Row {
        pane,
        id: id.into(),
        label,
        description,
        detail: String::new(),
        key,
        unset,
    }
}

pub(super) fn plain(pane: Pane, id: impl Into<String>, label: String, key: &'static str, unset: String) -> Row {
    setting(pane, id, label, String::new(), key, unset)
}

pub(super) fn note_row(pane: Pane, id: impl Into<String>, description: String) -> Row {
    Row {
        pane,
        id: id.into(),
        label: String::new(),
        description,
        detail: String::new(),
        key: "",
        unset: String::new(),
    }
}

pub(super) fn info_row(pane: Pane, id: impl Into<String>, label: String) -> Row {
    Row {
        pane,
        id: id.into(),
        label,
        description: String::new(),
        detail: String::new(),
        key: "",
        unset: String::new(),
    }
}

/// Every static row, for the search.
pub(super) fn all_rows() -> Vec<Row> {
    let mut rows = vec![
        theme_row(),
        text_size_row(),
        animations_row(),
        spoilers_row(),
        language_row(),
        known_languages_row(),
        track_languages_note_row(),
        autoplay_row(),
        skip_row(SegmentKind::Intro),
        skip_row(SegmentKind::Recap),
        skip_row(SegmentKind::Preview),
        skip_row(SegmentKind::Commercial),
        skip_row(SegmentKind::Outro),
        seek_step_row(),
        default_speed_row(),
        bitrate_row(),
        cast_bitrate_row(),
        hevc_row(),
        av1_row(),
        player_row(),
        audio_device_row(),
        audio_channels_row(),
        passthrough_ac3_row(),
        passthrough_eac3_row(),
        passthrough_dts_row(),
        passthrough_dts_hd_row(),
        passthrough_truehd_row(),
        audio_exclusive_row(),
        volume_boost_row(),
        subtitles_note_row(),
        subtitle_color_row(),
        subtitle_style_row(),
        subtitle_size_row(),
        subtitle_position_row(),
        subtitle_sync_auto_select_row(),
        subtitle_sync_reset_delay_row(),
        wifi_only_row(),
        downloads_folder_row(),
        image_cache_row(),
        logs_row(),
        version_row(),
        check_for_updates_row(),
        subtitle_sync_row(),
        subtitle_sync_guide_row(),
        intro_skipper_row(),
        intro_skipper_guide_row(),
        user_row(),
        server_row(),
        address_row(),
        server_version_row(),
        languages_note_row(),
        audio_language_row(),
        play_default_audio_row(),
        remember_audio_row(),
        subtitle_language_row(),
        subtitle_mode_row(),
        remember_subtitles_row(),
        home_note_row(),
        hide_watched_in_latest_row(),
    ];
    rows.extend(TRACK_MEDIA.map(track_languages_row));
    rows
}

/// The search box's text and what it matches.
pub(super) struct Search<'a> {
    pub text: &'a str,
}

impl<'a> Search<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text }
    }

    pub fn active(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Whether a row is shown: without a search always, otherwise when every typed word is in
    /// its store's or section's title, its label, description, tooltip or key, ignoring case.
    pub fn shows(&self, row: &Row) -> bool {
        if !self.active() {
            return true;
        }
        let haystack = [
            row.pane.store().title(),
            row.pane.title(),
            row.label.clone(),
            row.description.clone(),
            row.detail.clone(),
            row.key.to_owned(),
        ]
        .join(" ")
        .to_lowercase();
        self.text
            .to_lowercase()
            .split_whitespace()
            .all(|word| haystack.contains(word))
    }

    pub fn matches(&self, pane: Pane, rows: &[Row]) -> usize {
        rows.iter().filter(|row| row.pane == pane && self.shows(row)).count()
    }
}

/// The bitrate picker's current choice: automatic measuring, otherwise the cap in Mbit/s.
pub(super) const AUTOMATIC: i32 = -1;
pub(super) const BITRATES_MBPS: [i32; 10] = [0, 120, 60, 40, 20, 10, 8, 4, 2, 1];

pub(super) fn bitrate_choice(config: &tabbyfin_core::config::Config) -> i32 {
    match config.automatic_bitrate {
        Some(true) => AUTOMATIC,
        _ => config.max_streaming_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32),
    }
}

pub(super) fn apply_bitrate(config: &mut tabbyfin_core::config::Config, mbps: i32) {
    config.automatic_bitrate = Some(mbps == AUTOMATIC);
    if mbps != AUTOMATIC {
        config.max_streaming_bitrate = (mbps > 0).then(|| mbps as u64 * 1_000_000);
    }
}
