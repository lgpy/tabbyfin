//! Settings: a menu of sections on the left, split by where their settings are kept, and every
//! section on the right, one after another in a scrolling column. A menu entry scrolls its
//! section to the top, and the menu marks the section at the top as the column scrolls. A
//! section is its title, a tag naming where its settings are kept, and its rows: each row's
//! label (over a few words on what it does, where that's needed), its control at the right, and
//! the longer explanation and the key it saves in the label's tooltip text (kept for the search;
//! Rune elements here carry no hover tooltip, so the rows themselves don't show it).
//!
//! - **This device** (appearance, home, playback, playback languages, audio, subtitles,
//!   downloads, storage, about) is the config file: one per computer, shared by every account
//!   signed in on it. Every option keeps its config key and value (a change loads the config
//!   fresh, changes it and saves it, so it can't write over what playback or the window saved
//!   meanwhile), its choices in their order, the default that applies while the file leaves the
//!   key out, and what the change takes effect on: the theme, text size, animations and
//!   language apply at once through `AppEvent::AppearanceChanged`, spoiler protection flips on
//!   the services, the subtitle size and position go to the playback manager while a session
//!   runs, and the rest are read when what they configure next starts.
//! - **Integrations** (subtitle sync, intro skipper) are optional server plugins: whether each
//!   is installed and active, how to set it up, and the device preferences that change what it
//!   does. Their state is asked of the server rather than kept ([`Plugins`], [`Lapse`]).
//! - **Jellyfin server** (account, languages) is the signed-in user's configuration on the
//!   server, which the web client and every other app share. It is read when the page opens and
//!   each change is saved in the background, one request at a time ([`ServerSettings`]). The
//!   server applies the track preferences itself, when `PlaybackInfo` picks an item's default
//!   streams, so they take effect from the next item on. (Home's rows are the device's: they
//!   decide what this app's Home shows.)
//!
//! A device setting that's off its default has an undo button left of its control, which leaves
//! the key out of the file again; the server's have no default of the app's to go back to.
//!
//! The page's search field filters it while it's on top: every row of every store by its
//! section, label, description and key, leaving out the sections with nothing left; a menu entry
//! leaves the search. On the desktop (not `layout::Size::Compact`) the field is the page's own,
//! over the menu and level with the title, which heads the column (Ctrl/Cmd+F focuses it,
//! `Page::focus_search_field`); on a phone it is at the top of the list and of what a search
//! finds there.
//!
//! On a phone in portrait (`layout::Size::Compact`) the page is a list of the sections by
//! store instead: the title at 34, the search field, then each store's overline and its sections
//! as rows (icon, name, chevron) split by hairlines, each opening on a page of its own
//! ([`Route::SettingsSection`]). A section's page has the desktop's heading (the icon disc, the
//! name at 2xl and the store's pill) and its rows on the backdrop.
//!
//! The page isn't on the browse cursor: [`Page::scope`] is `None`, so Rune's own focus handles
//! Tab (the menu, then the sections' controls, then the search field), Space or Enter on a
//! control, and Esc still goes back. Left and Right on a focused picker open its list instead
//! of stepping its value (the egui version stepped it; see [`stepped`]).
//!
//! Port notes (Rune): background loads run as [`Task`]s polled in [`Page::poll`], with the
//! app's `Wake` stashed from the first view; a section's heading records where it landed in
//! the column (its drawn top less the container's, plus the scroll offset) so the menu can
//! follow the scroll and a
//! menu click can scroll to it, and the plugin and audio-device checks start once their
//! heading has been drawn in the viewport. The combined audio/subtitle track picker is two
//! pill pickers in one row (see `track_language_row`'s control).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jellyfin::models::{
    BaseItemDto, CollectionType, Culture, InstalledPlugin, SubtitleMode, UserConfiguration,
    UserConfigurationChanges,
};
use jellyfin::{Error, LapseAccess};
use rune::{Cx, El, Live, ScrollSpec, TextEdit, Tx, col, el, row, text};

use crate::app::State;
use crate::config::{
    self, AndroidPlayer, Config, SkipAction, SkipActions, SubtitleColor, SubtitleStyle,
    ThemePreference,
};
use crate::i18n::{self, tr};
use crate::layout::{self, PageScroll};
use crate::markers::SegmentKind;
use crate::nav::{NavRequest, Route};
use crate::playback::{Adjustments, DEFAULT_SEEK_STEP, SEEK_STEPS};
use crate::services::{AppEvent, Services};
use crate::task::{Task, Wake};
use crate::theme::{self, SPACE, Tokens, text as text_style};
use crate::toasts::Toast;
use crate::track_languages::{self, MediaKind, Preference};
use crate::views::Page;
use crate::widgets::avatar_row::AvatarRow;
use crate::widgets::button::{self, Focus, State as ButtonState};
use crate::widgets::field;
use crate::widgets::label;
use crate::widgets::pill;
use crate::widgets::popup::Entry;
use crate::widgets::round_button;
use crate::widgets::select;
use crate::widgets::surface;
use crate::widgets::toggle;

/// The theme choices, in the order the picker lists them.
fn themes() -> [(ThemePreference, String); 3] {
    [
        (ThemePreference::System, tr!("settings-theme-system")),
        (ThemePreference::Light, tr!("settings-theme-light")),
        (ThemePreference::Dark, tr!("settings-theme-dark")),
    ]
}

fn subtitle_colors() -> [(SubtitleColor, String); 2] {
    [
        (SubtitleColor::White, tr!("settings-color-white")),
        (SubtitleColor::Yellow, tr!("settings-color-yellow")),
    ]
}

/// The players' names are their own, so they read the same in every language.
const PLAYERS: [(AndroidPlayer, &str); 2] = [(AndroidPlayer::Media3, "Media3"), (AndroidPlayer::Mpv, "mpv")];

fn subtitle_styles() -> [(SubtitleStyle, String); 2] {
    [
        (SubtitleStyle::Outline, tr!("settings-style-outline")),
        (SubtitleStyle::Box, tr!("settings-style-box")),
    ]
}

/// The server's subtitle modes, in the web client's order.
fn subtitle_modes() -> [(SubtitleMode, String); 5] {
    [
        (SubtitleMode::Default, tr!("settings-mode-default")),
        (SubtitleMode::Smart, tr!("settings-mode-smart")),
        (SubtitleMode::OnlyForced, tr!("settings-mode-only-forced")),
        (SubtitleMode::Always, tr!("settings-mode-always")),
        (SubtitleMode::Off, tr!("settings-mode-none")),
    ]
}

/// Subtitle sizes offered here; the player's menu sets any size in 10 % steps.
const SUBTITLE_SCALES: [f64; 6] = [0.75, 1., 1.25, 1.5, 1.75, 2.];

/// Subtitle positions offered here, as mpv's `sub-pos`: the bottom, then higher up the picture.
/// The player's menu sets any position in 5 % steps.
const SUBTITLE_POSITIONS: [u8; 10] = [100, 95, 90, 85, 80, 70, 60, 50, 40, 30];

/// Max streaming bitrate choices in Mbit/s; 0 is no limit.
const BITRATES_MBPS: [i32; 10] = [0, 120, 60, 40, 20, 10, 8, 4, 2, 1];
/// The bitrate choice that measures the connection instead.
const AUTOMATIC: i32 = -1;

/// The page's bottom padding, and the widths the menu and the column of rows are held to.
const PAGE_PADDING: f32 = 24.;
const PICKER_W: f32 = 220.;
/// The room above and below a row's text, inside the hairlines.
const ROW_PAD: f32 = 12.;
/// The undo button left of a changed setting's control, and its icon.
const RESET_W: f32 = 30.;
const RESET_ICON: f32 = 18.;
/// The storage rows' buttons.
const ROW_BUTTON_W: f32 = 132.;

/// How long the menu keeps marking the section an entry scrolled to before following the
/// column again, should the scroll never get there (it was taken over by the wheel).
const ARRIVAL_WAIT: Duration = Duration::from_secs(1);
/// How far below the column's top a section's start can be and still count as the one at the
/// top: a scroll lands it there within rounding.
const TOP_SLACK: f32 = 8.;

/// The menu's width, a row's height, the column's widest, and the disc before a heading.
const MENU_W: f32 = 232.;
const MENU_ROW_H: f32 = 42.;
const COLUMN_MAX_W: f32 = 760.;
const DISC: f32 = 40.;
/// A picker's widest pill, and what an information row keeps for its value.
const PICK_MAX_W: f32 = 300.;
const INFO_W: f32 = 220.;
/// The gap between sections' rows and the next one's heading, and under a heading.
const SPOT_SECTION_GAP: f32 = 36.;
const SPOT_HEADING_GAP: f32 = 14.;
/// A phone section's room under its heading.
const PHONE_HEADING_GAP: f32 = 20.;

/// The glyphs (Material Symbols, as the egui version's icons).
const ICON_SEARCH: &str = "\u{ef7a}";
const ICON_CLOSE: &str = "\u{e5cd}";
const ICON_UNDO: &str = "\u{e166}";
const ICON_REFRESH: &str = "\u{e5d5}";
const ICON_OPEN_IN_NEW: &str = "\u{e89e}";
const ICON_CHEVRON_RIGHT: &str = "\u{e5cc}";

/// Where a section's settings are kept, which is how the menu groups them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Store {
    /// This computer's config file.
    Device,
    /// Optional plugins connected to the signed-in server.
    Integrations,
    /// The signed-in user's configuration on the server.
    Server,
}

impl Store {
    const ALL: [Store; 3] = [Store::Device, Store::Integrations, Store::Server];

    fn title(self) -> String {
        match self {
            Store::Device => tr!("settings-store-device"),
            Store::Integrations => tr!("settings-store-integrations"),
            Store::Server => tr!("settings-store-server"),
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Store::Device => "\u{e31e}",
            Store::Integrations => "\u{e627}",
            Store::Server => "\u{e875}",
        }
    }
}

/// The one line a group's first section opens with, saying what its tag can't: that the
/// integrations are plugins on the server, and that the server's settings are shared. The
/// device's tag ("This device") says it all, so it gets none.
fn kept_line(store: Store) -> Option<String> {
    match store {
        Store::Device => None,
        Store::Integrations => Some(tr!("settings-kept-in-integrations")),
        Store::Server => Some(tr!("settings-kept-on-server")),
    }
}

/// A page of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Section {
    Appearance,
    Playback,
    TrackLanguages,
    /// Desktop only (Section::shown): Android's audio output is the system's.
    Audio,
    Subtitles,
    /// Android only (Section::shown).
    Downloads,
    Storage,
    About,
    /// Optional server plugins, currently LAPSE subtitle sync.
    SubtitleSync,
    /// The Intro Skipper media-segments plugin's status.
    IntroSkipper,
    Account,
    Languages,
    Home,
}

impl Section {
    /// In the menu's order: the device's, the server's integrations, then the account. Not all
    /// of them are on every platform: Section::shown has the ones this one has.
    pub(crate) const ALL: [Section; 13] = [
        Section::Appearance,
        Section::Home,
        Section::Playback,
        Section::TrackLanguages,
        Section::Audio,
        Section::Subtitles,
        Section::Downloads,
        Section::Storage,
        Section::About,
        Section::SubtitleSync,
        Section::IntroSkipper,
        Section::Account,
        Section::Languages,
    ];

    /// Whether this section is shown on this platform.
    pub(crate) fn shown(self) -> bool {
        match self {
            Section::Audio => !cfg!(target_os = "android"),
            Section::Downloads => cfg!(target_os = "android"),
            _ => true,
        }
    }

    /// The sections this platform has, in the menu's order.
    fn shown_all() -> impl Iterator<Item = Section> {
        Self::ALL.into_iter().filter(|section| section.shown())
    }

    fn store(self) -> Store {
        match self {
            Section::Appearance
            | Section::Home
            | Section::Playback
            | Section::TrackLanguages
            | Section::Audio
            | Section::Subtitles
            | Section::Downloads
            | Section::Storage
            | Section::About => Store::Device,
            Section::SubtitleSync | Section::IntroSkipper => Store::Integrations,
            Section::Account | Section::Languages => Store::Server,
        }
    }

    fn title(self) -> String {
        match self {
            Section::Appearance => tr!("settings-section-appearance"),
            Section::Playback => tr!("settings-section-playback"),
            Section::TrackLanguages => tr!("settings-section-track-languages"),
            Section::Audio => tr!("settings-section-audio"),
            Section::Subtitles => tr!("settings-section-subtitles"),
            Section::Downloads => tr!("settings-section-downloads"),
            Section::Storage => tr!("settings-section-storage"),
            Section::About => tr!("settings-section-about"),
            Section::SubtitleSync => tr!("settings-section-subtitle-sync"),
            Section::IntroSkipper => tr!("settings-section-intro-skipper"),
            Section::Account => tr!("settings-section-account"),
            Section::Languages => tr!("settings-section-languages"),
            Section::Home => tr!("settings-section-home"),
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Section::Appearance => "\u{e40a}",
            Section::Playback => "\u{e1c4}",
            Section::TrackLanguages => "\u{e8e2}",
            Section::Audio => "\u{e050}",
            Section::Subtitles => "\u{e048}",
            Section::Downloads => "\u{f090}",
            Section::Storage => "\u{e1db}",
            Section::About => "\u{e88e}",
            Section::SubtitleSync => "\u{e627}",
            Section::IntroSkipper => "\u{e044}",
            Section::Account => "\u{f20b}",
            Section::Languages => "\u{e8e2}",
            Section::Home => "\u{e9b2}",
        }
    }
}

/// What a row shows besides its control: the setting's name, a few words on what it does, the
/// longer explanation the name's tooltip carries, the key it saves, and the value that applies
/// while the file doesn't have that key. The search reads them all.
///
/// A row with no label is a note (only its description). A setting's description is empty when
/// its label says it all; a row with neither description nor key is information with nothing
/// to change.
///
/// The text is in the interface's language, so a row is made when it's drawn: one kept from an
/// earlier frame would stay in the language it was made in.
struct Row {
    section: Section,
    label: String,
    /// What it does, in a few words, when the label doesn't say it: the detail has the rest.
    description: String,
    /// The rest of the story, in the label's tooltip, for what a row can't say in a line.
    detail: String,
    /// The config key, the server's field, or what the row is about when nothing is saved.
    key: &'static str,
    /// The value while the key is unset; empty for a row with nothing to save, and for the
    /// server's, which always has a value. (The egui tooltip named it; no row here reads it —
    /// the field stays so the row data keeps the old shape.)
    #[allow(dead_code)]
    unset: String,
}

impl Row {
    /// The longer explanation for the label's tooltip, for a row whose description only hints.
    fn with_detail(self, detail: String) -> Self {
        Self { detail, ..self }
    }
}

/// A row for a setting: its name, a few words on what it does, the key it saves and the value
/// while the key is unset.
fn setting(section: Section, label: String, description: String, key: &'static str, unset: String) -> Row {
    Row {
        section,
        label,
        description,
        detail: String::new(),
        key,
        unset,
    }
}

/// A row whose label says it all: no description, just the control and, on hover, the detail
/// and the key.
fn plain(section: Section, label: String, key: &'static str, unset: String) -> Row {
    setting(section, label, String::new(), key, unset)
}

fn language_row() -> Row {
    plain(
        Section::Appearance,
        tr!("settings-language"),
        "language",
        tr!("settings-language-unset"),
    )
    .with_detail(tr!("settings-language-detail"))
}
fn theme_row() -> Row {
    plain(
        Section::Appearance,
        tr!("settings-theme"),
        "theme",
        tr!("settings-theme-unset"),
    )
    .with_detail(tr!("settings-theme-detail"))
}
fn text_size_row() -> Row {
    plain(
        Section::Appearance,
        tr!("settings-text-size"),
        "text_size",
        tr!("settings-text-size-unset"),
    )
    .with_detail(tr!("settings-text-size-detail"))
}
fn animations_row() -> Row {
    plain(
        Section::Appearance,
        tr!("settings-animations"),
        "animations",
        tr!("settings-animations-unset"),
    )
    .with_detail(tr!("settings-animations-detail"))
}

fn spoilers_row() -> Row {
    setting(
        Section::Appearance,
        tr!("settings-spoilers"),
        tr!("settings-spoilers-description"),
        "hide_spoilers",
        tr!("settings-spoilers-unset"),
    )
    .with_detail(tr!("settings-spoilers-detail"))
}

fn track_languages_note_row() -> Row {
    note_row(Section::TrackLanguages, tr!("settings-track-languages-note"))
}

fn known_languages_row() -> Row {
    setting(
        Section::TrackLanguages,
        tr!("settings-known-languages"),
        tr!("settings-known-languages-description"),
        "track_languages.known",
        String::new(),
    )
}

// The three media types the track defaults are kept for.
const TRACK_MEDIA: [MediaKind; 3] = [MediaKind::Movie, MediaKind::Series, MediaKind::Anime];

/// A media type's one row: the combined audio and subtitle picker.
fn track_languages_row(kind: MediaKind) -> Row {
    let (label, description, key) = match kind {
        MediaKind::Movie => (
            tr!("settings-movie-tracks"),
            tr!("settings-movie-tracks-description"),
            "track_languages.movie.audio, track_languages.movie.subtitles",
        ),
        MediaKind::Series => (
            tr!("settings-series-tracks"),
            tr!("settings-series-tracks-description"),
            "track_languages.series.audio, track_languages.series.subtitles",
        ),
        MediaKind::Anime => (
            tr!("settings-anime-tracks"),
            tr!("settings-anime-tracks-description"),
            "track_languages.anime.audio, track_languages.anime.subtitles",
        ),
    };
    setting(
        Section::TrackLanguages,
        label,
        description,
        key,
        tr!("settings-track-language-server"),
    )
}
fn autoplay_row() -> Row {
    plain(
        Section::Playback,
        tr!("settings-autoplay"),
        "autoplay_next_episode",
        tr!("settings-autoplay-unset"),
    )
}
/// One row per kind of segment: what to do when it starts.
fn skip_row(kind: SegmentKind) -> Row {
    let (label, key, unset, detail) = match kind {
        SegmentKind::Intro => (
            tr!("settings-skip-intro"),
            "skip_actions.intro",
            tr!("settings-skip-intro-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Recap => (
            tr!("settings-skip-recap"),
            "skip_actions.recap",
            tr!("settings-skip-recap-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Preview => (
            tr!("settings-skip-preview"),
            "skip_actions.preview",
            tr!("settings-skip-preview-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Commercial => (
            tr!("settings-skip-commercial"),
            "skip_actions.commercial",
            tr!("settings-skip-commercial-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Outro => (
            tr!("settings-skip-credits"),
            "skip_actions.outro",
            tr!("settings-skip-credits-unset"),
            tr!("settings-skip-credits-detail"),
        ),
    };
    plain(Section::IntroSkipper, label, key, unset).with_detail(detail)
}
const SKIP_KINDS: [SegmentKind; 5] = [
    SegmentKind::Intro,
    SegmentKind::Recap,
    SegmentKind::Preview,
    SegmentKind::Commercial,
    SegmentKind::Outro,
];
fn seek_step_row() -> Row {
    setting(
        Section::Playback,
        tr!("settings-seek-step"),
        tr!("settings-seek-step-description"),
        "seek_step",
        tr!("settings-seek-step-unset"),
    )
    .with_detail(tr!("settings-seek-step-detail"))
}
fn default_speed_row() -> Row {
    plain(
        Section::Playback,
        tr!("settings-default-speed"),
        "default_speed",
        tr!("settings-default-speed-unset"),
    )
    .with_detail(tr!("settings-default-speed-detail"))
}
fn bitrate_row() -> Row {
    setting(
        Section::Playback,
        tr!("settings-bitrate"),
        tr!("settings-bitrate-description"),
        "max_streaming_bitrate",
        tr!("settings-bitrate-unset"),
    )
    .with_detail(tr!("settings-bitrate-detail"))
}
fn cast_bitrate_row() -> Row {
    setting(
        Section::Playback,
        tr!("settings-cast-bitrate"),
        tr!("settings-cast-bitrate-description"),
        "cast_max_bitrate",
        tr!("settings-cast-bitrate-unset"),
    )
    .with_detail(tr!("settings-cast-bitrate-detail"))
}
fn player_row() -> Row {
    plain(
        Section::Playback,
        tr!("settings-player"),
        "android_player",
        tr!("settings-player-unset"),
    )
    .with_detail(tr!("settings-player-detail"))
}
fn hevc_row() -> Row {
    plain(
        Section::Playback,
        tr!("settings-hevc"),
        "prefer_hevc",
        tr!("settings-hevc-unset"),
    )
    .with_detail(tr!("settings-hevc-detail"))
}

fn audio_device_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-audio-device"),
        "audio_device",
        tr!("settings-audio-device-unset"),
    )
    .with_detail(tr!("settings-audio-device-detail"))
}

fn audio_channels_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-audio-channels"),
        "audio_channels",
        tr!("settings-audio-channels-unset"),
    )
    .with_detail(tr!("settings-audio-channels-detail"))
}

fn passthrough_ac3_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-passthrough-ac3"),
        "passthrough_ac3",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-ac3-detail"))
}
fn passthrough_eac3_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-passthrough-eac3"),
        "passthrough_eac3",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-eac3-detail"))
}
fn passthrough_dts_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-passthrough-dts"),
        "passthrough_dts",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-dts-detail"))
}
fn passthrough_dts_hd_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-passthrough-dts-hd"),
        "passthrough_dts_hd",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-dts-hd-detail"))
}
fn passthrough_truehd_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-passthrough-truehd"),
        "passthrough_truehd",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-truehd-detail"))
}
fn volume_boost_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-volume-boost"),
        "volume_boost",
        tr!("settings-volume-boost-unset"),
    )
    .with_detail(tr!("settings-volume-boost-detail"))
}
fn audio_exclusive_row() -> Row {
    plain(
        Section::Audio,
        tr!("settings-audio-exclusive"),
        "audio_exclusive",
        tr!("settings-audio-exclusive-unset"),
    )
    .with_detail(tr!("settings-audio-exclusive-detail"))
}

fn subtitles_note_row() -> Row {
    note_row(Section::Subtitles, tr!("settings-subtitles-note"))
}
fn subtitle_color_row() -> Row {
    plain(
        Section::Subtitles,
        tr!("settings-subtitle-color"),
        "subtitle_color",
        tr!("settings-subtitle-color-unset"),
    )
    .with_detail(tr!("settings-subtitle-color-detail"))
}
fn subtitle_style_row() -> Row {
    plain(
        Section::Subtitles,
        tr!("settings-subtitle-style"),
        "subtitle_style",
        tr!("settings-subtitle-style-unset"),
    )
    .with_detail(tr!("settings-subtitle-style-detail"))
}
fn subtitle_size_row() -> Row {
    setting(
        Section::Subtitles,
        tr!("settings-subtitle-size"),
        tr!("settings-subtitle-size-description"),
        "subtitle_scale",
        tr!("settings-subtitle-size-unset"),
    )
    .with_detail(tr!("settings-subtitle-size-detail"))
}

fn subtitle_position_row() -> Row {
    plain(
        Section::Subtitles,
        tr!("settings-subtitle-position"),
        "subtitle_position",
        tr!("settings-subtitle-position-unset"),
    )
    .with_detail(tr!("settings-subtitle-position-detail"))
}

/// The LAPSE plugin's state, with *Check again* beside it. Nothing is saved, so no key.
fn subtitle_sync_row() -> Row {
    plain(Section::SubtitleSync, tr!("settings-subtitle-sync"), "", String::new())
        .with_detail(tr!("settings-subtitle-sync-detail"))
}
fn subtitle_sync_guide_row() -> Row {
    plain(
        Section::SubtitleSync,
        tr!("settings-subtitle-sync-guide"),
        "",
        String::new(),
    )
}

/// The Intro Skipper plugin's state, with *Refresh* and *Open Jellyfin* beside it. Nothing is
/// saved, so no key: the skip choices under it save the config's own preferences.
fn intro_skipper_row() -> Row {
    plain(Section::IntroSkipper, tr!("settings-intro-skipper"), "", String::new())
        .with_detail(tr!("settings-intro-skipper-detail"))
}
fn intro_skipper_guide_row() -> Row {
    setting(
        Section::IntroSkipper,
        tr!("settings-intro-skipper-guide"),
        tr!("settings-intro-skipper-guide-description"),
        "",
        String::new(),
    )
}
fn subtitle_sync_auto_select_row() -> Row {
    setting(
        Section::SubtitleSync,
        tr!("settings-subtitle-sync-auto-select"),
        tr!("settings-subtitle-sync-auto-select-description"),
        "subtitle_sync_auto_select",
        tr!("settings-subtitle-sync-auto-select-unset"),
    )
    .with_detail(tr!("settings-subtitle-sync-auto-select-detail"))
}
fn subtitle_sync_reset_delay_row() -> Row {
    plain(
        Section::SubtitleSync,
        tr!("settings-subtitle-sync-reset-delay"),
        "subtitle_sync_reset_delay",
        tr!("settings-subtitle-sync-reset-delay-unset"),
    )
    .with_detail(tr!("settings-subtitle-sync-reset-delay-detail"))
}

fn wifi_only_row() -> Row {
    plain(
        Section::Downloads,
        tr!("settings-wifi-only"),
        "download_wifi_only",
        tr!("settings-wifi-only-unset"),
    )
    .with_detail(tr!("settings-wifi-only-detail"))
}
/// Its smaller line shows the folder, as the storage rows do.
fn downloads_folder_row() -> Row {
    setting(
        Section::Downloads,
        tr!("settings-downloads-folder"),
        tr!("settings-downloads-folder-description"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-downloads-folder-detail"))
}

/// The storage rows' smaller line shows the folder, which `storage` fills in.
fn image_cache_row() -> Row {
    setting(
        Section::Storage,
        tr!("settings-image-cache"),
        tr!("settings-image-cache-description"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-image-cache-detail"))
}
fn logs_row() -> Row {
    setting(
        Section::Storage,
        tr!("settings-logs"),
        tr!("settings-logs-description"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-logs-detail"))
}

fn version_row() -> Row {
    info_row(Section::About, tr!("settings-version"))
}
fn check_for_updates_row() -> Row {
    setting(
        Section::About,
        tr!("settings-check-for-updates"),
        tr!("settings-check-for-updates-description"),
        "check_for_updates",
        tr!("settings-check-for-updates-unset"),
    )
    .with_detail(tr!("settings-check-for-updates-detail"))
}

fn user_row() -> Row {
    info_row(Section::Account, tr!("settings-user"))
}
fn server_row() -> Row {
    info_row(Section::Account, tr!("settings-server"))
}
fn address_row() -> Row {
    info_row(Section::Account, tr!("settings-address"))
}
fn server_version_row() -> Row {
    info_row(Section::Account, tr!("settings-server-version"))
}

fn languages_note_row() -> Row {
    note_row(Section::Languages, tr!("settings-languages-note"))
}
fn audio_language_row() -> Row {
    plain(
        Section::Languages,
        tr!("settings-audio-language"),
        "AudioLanguagePreference",
        String::new(),
    )
}
fn play_default_audio_row() -> Row {
    setting(
        Section::Languages,
        tr!("settings-play-default-audio"),
        tr!("settings-play-default-audio-description"),
        "PlayDefaultAudioTrack",
        String::new(),
    )
}
fn remember_audio_row() -> Row {
    setting(
        Section::Languages,
        tr!("settings-remember-audio"),
        tr!("settings-remember-audio-description"),
        "RememberAudioSelections",
        String::new(),
    )
}
fn subtitle_language_row() -> Row {
    setting(
        Section::Languages,
        tr!("settings-subtitle-language"),
        tr!("settings-subtitle-language-description"),
        "SubtitleLanguagePreference",
        String::new(),
    )
}
fn subtitle_mode_row() -> Row {
    setting(
        Section::Languages,
        tr!("settings-subtitle-mode"),
        tr!("settings-subtitle-mode-description"),
        "SubtitleMode",
        String::new(),
    )
    .with_detail(tr!("settings-subtitle-mode-detail"))
}
fn remember_subtitles_row() -> Row {
    setting(
        Section::Languages,
        tr!("settings-remember-subtitles"),
        tr!("settings-remember-subtitles-description"),
        "RememberSubtitleSelections",
        String::new(),
    )
}

fn home_note_row() -> Row {
    note_row(Section::Home, tr!("settings-home-note"))
}

fn hide_watched_in_latest_row() -> Row {
    setting(
        Section::Home,
        tr!("settings-hide-watched-in-latest"),
        String::new(),
        "home.hide_watched_in_latest",
        tr!("settings-hide-watched-in-latest-unset"),
    )
}

/// A library's switch: whether its newest items are in Latest. One per film or TV library, so
/// it isn't in [`all_rows`]; the section's other rows find the section.
fn latest_library_row(library: &str) -> Row {
    setting(
        Section::Home,
        tr!("settings-latest-library", library = library),
        String::new(),
        "home.latest_hidden",
        tr!("settings-on").to_lowercase(),
    )
}

/// Every row, for the search. A row left out of here still shows in its section, but a search
/// would only find it through another row of the same section.
fn all_rows() -> Vec<Row> {
    vec![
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
        // The section headings' own words find the section through these.
        section_row(Section::Storage),
        section_row(Section::SubtitleSync),
        section_row(Section::IntroSkipper),
        section_row(Section::Account),
        section_row(Section::Home),
    ]
    .into_iter()
    .chain(TRACK_MEDIA.map(track_languages_row))
    .collect()
}

/// The known-language menu's rows. `known_count` is where the known group ended when the menu
/// opened; in this port the menu keeps the entries (and this order) it opened with, so a toggle
/// doesn't move rows under the pointer and the next open regroups them.
fn known_language_entries<'a>(
    choices: impl Iterator<Item = (&'a str, &'a str)>,
    known: &[String],
    known_count: usize,
) -> Vec<Entry> {
    choices
        .enumerate()
        .map(|(index, (code, label))| {
            let on = known.iter().any(|known| known == code);
            let entry = Entry::new(label).checked(on);
            if index == known_count { entry.separated() } else { entry }
        })
        .collect()
}

/// What the opener says for a track: the fixed choice's name, or a language's.
fn track_label(
    preference: Option<&Preference>,
    languages: &[(&str, &str)],
    server: &str,
    original: &str,
    off: &str,
) -> String {
    match preference {
        None => server.to_owned(),
        Some(Preference::Original) => original.to_owned(),
        Some(Preference::Off) => off.to_owned(),
        Some(Preference::Language(code)) => languages
            .iter()
            .find(|(language, _)| *language == code.as_str())
            .map(|(_, label)| (*label).to_owned())
            .or_else(|| track_languages::display_name(code).map(str::to_owned))
            .unwrap_or_else(|| code.clone()),
    }
}

/// A note's row: a description with nothing to change, and no label.
fn note_row(section: Section, description: String) -> Row {
    Row {
        section,
        label: String::new(),
        description,
        detail: String::new(),
        key: "",
        unset: String::new(),
    }
}

/// A row that's only information: a label and a value beside it.
fn info_row(section: Section, label: String) -> Row {
    Row {
        section,
        label,
        description: String::new(),
        detail: String::new(),
        key: "",
        unset: String::new(),
    }
}

/// A row that's never drawn, so that a search for a section's title or store finds it even
/// when no row's own words do. The search reads the section's title for every row anyway.
fn section_row(section: Section) -> Row {
    Row {
        section,
        label: String::new(),
        description: String::new(),
        detail: String::new(),
        key: "",
        unset: String::new(),
    }
}

/// The search box's text, and what it matches.
#[derive(Default)]
struct Search {
    text: String,
}

impl Search {
    fn active(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Whether `row` is shown: always without a search, otherwise when every word typed is in
    /// its store's or section's title, its label, its description, its tooltip or its key,
    /// ignoring case.
    fn shows(&self, row: &Row) -> bool {
        if !self.active() {
            return true;
        }
        let haystack = [
            row.section.store().title(),
            row.section.title(),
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

    /// How many of `section`'s rows, of `rows`, the search finds.
    fn matches(&self, section: Section, rows: &[Row]) -> usize {
        rows.iter()
            .filter(|row| row.section == section && self.shows(row))
            .count()
    }
}

/// A change from a device setting's control: a value picked, or back to the default.
#[derive(Clone, Debug, PartialEq)]
enum Edit<T> {
    Set(T),
    Default,
}

impl<T> Edit<T> {
    /// What the config keeps: the value, or `None` to leave the key out, so the default
    /// applies.
    fn or_unset(self) -> Option<T> {
        match self {
            Edit::Set(value) => Some(value),
            Edit::Default => None,
        }
    }
}

/// The choice one step (Left is -1, Right is 1) from `current` in `options`, stopping at either
/// end; `None` when it can't move, or when `current` isn't one of the choices (a bitrate set by
/// hand: the picker shows the first one, and Left and Right stay put). Kept for the stepping the
/// egui page did on a focused picker; this port leaves the arrows to Rune's focus (Space or
/// Enter opens the list), so nothing calls it outside the tests.
#[allow(dead_code)]
fn stepped<T: Copy + PartialEq>(options: &[T], current: T, step: i32) -> Option<T> {
    let index = options.iter().position(|value| *value == current)?;
    let next = (index as i32 + step).clamp(0, options.len() as i32 - 1) as usize;
    (next != index).then(|| options[next])
}

/// The bitrate picker's current choice, from the config: [`AUTOMATIC`] when it measures the
/// connection, otherwise the cap in Mbit/s (`0` for none).
fn bitrate_choice(config: &Config) -> i32 {
    match config.automatic_bitrate {
        Some(true) => AUTOMATIC,
        _ => config.max_streaming_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32),
    }
}

/// The config a bitrate choice writes: *Automatic* turns measuring on and leaves the saved cap
/// alone (the measurement replaces it, and the cap is what turning *Automatic* off goes back
/// to), any other choice turns measuring off and saves the cap in bits per second, `None` for no
/// limit.
fn apply_bitrate(config: &mut Config, mbps: i32) {
    config.automatic_bitrate = Some(mbps == AUTOMATIC);
    if mbps != AUTOMATIC {
        config.max_streaming_bitrate = (mbps > 0).then(|| mbps as u64 * 1_000_000);
    }
}

/// The sizes the picker offers: the steps, plus the size set in the player when it isn't one.
fn subtitle_scales(current: f64) -> Vec<f64> {
    let mut scales = SUBTITLE_SCALES.to_vec();
    if !scales.contains(&current) {
        scales.push(current);
        scales.sort_by(f64::total_cmp);
    }
    scales
}

/// The positions the picker offers: the steps, plus the one set in the player when it isn't one.
fn subtitle_positions(current: u8) -> Vec<u8> {
    let mut positions = SUBTITLE_POSITIONS.to_vec();
    if !positions.contains(&current) {
        positions.push(current);
        positions.sort_by(|a, b| b.cmp(a));
    }
    positions
}

/// A position as the picker names it: the bottom, or how far up from it.
fn subtitle_position_label(position: u8) -> String {
    match Adjustments::BOTTOM.saturating_sub(position) {
        0 => tr!("settings-subtitle-position-bottom"),
        percent => tr!("settings-subtitle-position-raised", percent = percent),
    }
}

/// A speed as the pickers name it (the player's own words, borrowed until the player ports).
fn speed_text(speed: f64) -> String {
    format!("{}×", i18n::decimal(speed.to_string()))
}

/// The server's cultures as (code, name), sorted by name, one per code.
pub(crate) fn language_list(cultures: Vec<Culture>) -> Vec<(String, String)> {
    let mut languages: Vec<(String, String)> = cultures
        .into_iter()
        .filter_map(|culture| {
            let code = culture.three_letter_iso_language_name.filter(|code| !code.is_empty())?;
            Some((code, culture.display_name))
        })
        .collect();
    languages.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    languages.dedup_by(|a, b| a.0 == b.0);
    languages
}

/// Where Intro Skipper's installation steps are.
const INTRO_SKIPPER_GUIDE: &str = "https://github.com/intro-skipper/intro-skipper#installation";
/// Where LAPSE's are. (The subtitle-sync page keeps its own copy of this address; this page
/// reads it from here until that page ports and the two can share it.)
const LAPSE_GUIDE: &str = "https://github.com/Schwponaco-org/lapse-jellyfin-plugin#install";
/// Intro Skipper's plugin id, which stays the same across releases; the name matches too, for a
/// plugin that was installed with an id the server rewrote.
const INTRO_SKIPPER_ID: &str = "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b";

/// Whether `plugin` is Intro Skipper: by its id, or by its name when the server wrote another
/// id (a plugin installed by hand).
fn is_intro_skipper(plugin: &InstalledPlugin) -> bool {
    // Jellyfin's `/Plugins` answers GUIDs without dashes, while the plugin's id is written with
    // them everywhere else. Compare the hex digits, and keep the name for a hand-installed one.
    let id = plugin.id.replace('-', "");
    let expected = INTRO_SKIPPER_ID.replace('-', "");
    id.eq_ignore_ascii_case(&expected) || plugin.name.eq_ignore_ascii_case("Intro Skipper")
}

/// Whether the server says the plugin is running. `Restart` waits for the next server start,
/// which still leaves its segments to be asked for; the rest (`Disabled`, `Malfunctioned`,
/// `NotSupported`, `Superseded`, and anything new) are not running.
fn plugin_is_active(plugin: &InstalledPlugin) -> bool {
    plugin.status.eq_ignore_ascii_case("Active") || plugin.status.eq_ignore_ascii_case("Restart")
}

/// What the Intro Skipper row says: the plugin is there and running, or why it isn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IntroSkipper {
    Checking,
    Available,
    /// No plugin on the server: show the setup guide.
    Missing,
    NotActive,
    AdminRequired,
    Failed,
}

impl IntroSkipper {
    fn text(self) -> String {
        match self {
            IntroSkipper::Checking => tr!("settings-intro-skipper-checking"),
            IntroSkipper::Available => tr!("settings-intro-skipper-available"),
            IntroSkipper::Missing => tr!("settings-intro-skipper-missing"),
            IntroSkipper::NotActive => tr!("settings-intro-skipper-not-active"),
            IntroSkipper::AdminRequired => tr!("settings-intro-skipper-admin"),
            IntroSkipper::Failed => tr!("settings-intro-skipper-failed"),
        }
    }
}

/// The audio devices, asked of mpv the first time the Audio section is drawn in view.
enum Devices {
    Unasked,
    Loading(Task<player::Result<Vec<player::AudioDevice>>>),
    /// Empty when mpv couldn't say.
    Ready(Vec<player::AudioDevice>),
}

/// The optional LAPSE plugin's state, asked of `/Lapse/Access` once the Subtitle sync section
/// is drawn in view and again from its *Check again* button. A missing plugin is a `404`; the
/// plugin itself answers `200` with `CanEditSubtitles` false when sync is off for the account.
enum Lapse {
    Unasked,
    Checking(Task<jellyfin::Result<LapseAccess>>),
    Available,
    NoAccess,
    /// The server has no LAPSE plugin: show the setup guide.
    Missing,
    /// The request failed for some other reason (the session expired, the server errored).
    Failed,
}

impl Lapse {
    fn text(&self) -> String {
        match self {
            Lapse::Unasked | Lapse::Checking(_) => tr!("settings-subtitle-sync-checking"),
            Lapse::Available => tr!("settings-subtitle-sync-available"),
            Lapse::NoAccess => tr!("settings-subtitle-sync-no-access"),
            Lapse::Missing => tr!("settings-subtitle-sync-missing"),
            Lapse::Failed => tr!("settings-subtitle-sync-failed"),
        }
    }

    fn checking(&self) -> bool {
        matches!(self, Lapse::Checking(_))
    }
}

/// The server's installed plugins, asked of `/Plugins` once either Integrations section is
/// drawn in view and again from Intro Skipper's refresh button. The endpoint is the
/// administrator's: an account without the right gets a `403`, which is not a failure but a
/// state of its own.
enum Plugins {
    Unasked,
    Loading(Task<jellyfin::Result<Vec<InstalledPlugin>>>),
    /// Every plugin the server has installed, with the status each is in. Empty is a server
    /// with none.
    Ready(Vec<InstalledPlugin>),
    /// The account may not list the server's plugins, so their state can't be known.
    AdminRequired,
    Failed,
}

impl Plugins {
    fn intro_skipper(&self) -> IntroSkipper {
        match self {
            Plugins::Unasked | Plugins::Loading(_) => IntroSkipper::Checking,
            Plugins::AdminRequired => IntroSkipper::AdminRequired,
            Plugins::Failed => IntroSkipper::Failed,
            Plugins::Ready(plugins) => {
                // A server can keep more than one version of a plugin installed, and the first
                // one listed need not be the running one, so any active match counts. `Restart`
                // is what the server says of a plugin installed since it last started: it's
                // there, and runs once the server restarts.
                let mut installed = plugins.iter().filter(|plugin| is_intro_skipper(plugin)).peekable();
                if installed.peek().is_none() {
                    IntroSkipper::Missing
                } else if installed.any(plugin_is_active) {
                    IntroSkipper::Available
                } else {
                    IntroSkipper::NotActive
                }
            }
        }
    }

    fn checking(&self) -> bool {
        matches!(self, Plugins::Unasked | Plugins::Loading(_))
    }
}

/// What a button on the page asked for, with how it went.
enum Job {
    /// Cleared the image cache's folder.
    Cleared(std::io::Result<()>),
    /// Opened the logs folder in the desktop's file manager.
    Opened(std::io::Result<()>),
}

pub struct SettingsPage {
    /// The config as this page last read or wrote it, for the controls' values. A change reads
    /// the file again rather than writing this copy back.
    config: Config,
    /// The search field's edit: the field itself for typing, the filter's text read from it.
    search_edit: TextEdit,
    /// What a button started (clearing the image cache, opening the logs folder), until its
    /// outcome is a toast.
    job: Option<Task<Job>>,
    /// The audio devices mpv found, for the Audio section's picker.
    devices: Devices,
    /// The LAPSE plugin's state for the Subtitle sync section's status row.
    lapse: Lapse,
    /// The server's plugins, for the Integrations sections' status rows.
    plugins: Plugins,
    /// The film and TV libraries, for Home's switch per library.
    libraries: Libraries,
    /// The section the menu marks: the one at the top of the column when it was last drawn.
    section: Section,
    /// A menu entry's section, scrolled to the top at the next poll.
    pending_scroll: Option<Section>,
    /// The section a menu entry scrolled to and when, marked until the scroll has brought it
    /// there (or stopped short of it for a while).
    arriving: Option<(Section, Instant)>,
    server: ServerSettings,
    /// The one section this page shows, when it's a phone's page for it.
    only: Option<Section>,
    /// Whether the page last drew in the compact layout, the sections each a page of their own.
    /// Handlers read it to know whether opening a section pushes its page or scrolls to it.
    compact: Cell<bool>,
    /// Whether Home's section was drawn (its library list is asked for then, as the egui page
    /// asked when the section drew).
    home_built: Cell<bool>,
    /// Where each drawn section's heading starts in the column's content, recorded from its
    /// drawn top plus the scroll offset when it draws: the menu follows the scroll by it, and
    /// the checks above start once their section's heading is in the viewport.
    section_tops: RefCell<HashMap<Section, f32>>,
    /// The column's scroll offset, its furthest, and its viewport's height, reported by the
    /// scroll container (for [`Page::page_scroll`] and the follow above).
    scroll_offset: Live<f32>,
    scroll_max: Live<f32>,
    scroll_viewport: Live<f32>,
    /// The scroll container's own drawn top in window points, so a heading's drawn top can be
    /// turned into its place in the content (drawn top, less the container's, plus the offset).
    container_top: Live<f32>,
    /// The last [`PageScroll`] handed to the shell, for the next delta.
    prev_scroll: Cell<PageScroll>,
    /// The app's wake, stashed whenever the page draws: spawning the loads above needs it and
    /// `poll` doesn't carry one.
    wake_stash: RefCell<Option<Wake>>,
    /// The device's config couldn't be written: a toast on the next poll, which `save` has no
    /// services to raise itself.
    unsaved: bool,
    /// A save failed and no save has worked since: the toast was raised, so the next failure
    /// doesn't raise another.
    save_failed: bool,
}

impl SettingsPage {
    pub fn new() -> Self {
        Self {
            config: Config::load(),
            search_edit: TextEdit::new(""),
            job: None,
            devices: Devices::Unasked,
            lapse: Lapse::Unasked,
            plugins: Plugins::Unasked,
            libraries: Libraries::default(),
            section: Section::Appearance,
            pending_scroll: None,
            arriving: None,
            server: ServerSettings::default(),
            only: None,
            compact: Cell::new(false),
            home_built: Cell::new(false),
            section_tops: RefCell::new(HashMap::new()),
            scroll_offset: Live::new(0.0),
            scroll_max: Live::new(0.0),
            scroll_viewport: Live::new(0.0),
            container_top: Live::new(0.0),
            prev_scroll: Cell::new(PageScroll::default()),
            wake_stash: RefCell::new(None),
            unsaved: false,
            save_failed: false,
        }
    }

    /// A phone's page for one section.
    pub fn for_section(section: Section) -> Self {
        Self {
            only: Some(section),
            section,
            ..Self::new()
        }
    }

    /// The page's title, or the one section's, in the interface's language.
    fn title_for(only: Option<Section>) -> String {
        only.map_or_else(|| tr!("settings-title"), Section::title)
    }

    /// The search the field currently holds.
    fn search(&self) -> Search {
        Search {
            text: self.search_edit.text.clone(),
        }
    }

    /// Writes a change through the config file: loaded fresh, changed, saved, and kept for the
    /// controls. Returns whether the write succeeded; a caller that acts on the new value (the
    /// running app, a connected TV) does so only then.
    ///
    /// A write that fails (a read-only folder, a full disk) leaves the control, the running app
    /// and the file all on the old value, the one still in effect, and says so once: further
    /// failures stay quiet until a save succeeds or the page is opened again, so a run of
    /// changes doesn't pile up identical toasts. Passwords and tokens never go through here;
    /// they're in `credentials`.
    fn save(&mut self, change: impl FnOnce(&mut Config)) -> bool {
        let mut config = Config::load();
        change(&mut config);
        match config.save() {
            Ok(()) => {
                self.config = config;
                self.save_failed = false;
                true
            }
            Err(err) => {
                tracing::warn!("failed to save config: {err:#}");
                self.unsaved |= !self.save_failed;
                self.save_failed = true;
                false
            }
        }
    }

    /// Saves an appearance setting and asks the app to apply it: the theme, the text size, the
    /// animations and the language are the app's, not the session's, so they apply on every
    /// screen.
    fn save_appearance(&mut self, services: &mut Services, change: impl FnOnce(&mut Config)) {
        if self.save(change) {
            services.events.push(AppEvent::AppearanceChanged);
        }
    }

    /// Opens `section`: scrolls to it on the desktop, leaving the search, or pushes its own
    /// page where the sections are pages of their own (a phone, or this section's page).
    fn open_section(&mut self, section: Section, nav: &mut Vec<NavRequest>) {
        if self.only == Some(section) {
            return;
        }
        if self.only.is_some() || self.compact.get() {
            nav.push(NavRequest::Push(Route::SettingsSection(section)));
            return;
        }
        self.section = section;
        self.pending_scroll = Some(section);
        self.arriving = Some((section, Instant::now()));
        self.search_edit.text.clear();
        self.search_edit.anchor = 0;
        self.search_edit.focus = 0;
    }

    /// Marks the section at the top of the column in the menu; after a menu entry, its section
    /// until the scroll has brought it there (or stopped short of it for a while). Whether the
    /// marked section changed.
    fn follow(&mut self) -> bool {
        let offset = self.scroll_offset.get();
        let top = {
            let tops = self.section_tops.borrow();
            let mut best: Option<(Section, f32)> = None;
            for section in Section::shown_all() {
                if let Some(&y) = tops.get(&section)
                    && y <= offset + TOP_SLACK
                    && best.is_none_or(|(_, best_y)| y >= best_y)
                {
                    best = Some((section, y));
                }
            }
            best.map(|(section, _)| section)
        };
        let Some(top) = top else {
            return false;
        };
        if let Some((section, since)) = self.arriving
            && (top == section || since.elapsed() > ARRIVAL_WAIT)
        {
            self.arriving = None;
        }
        let marked = self.arriving.map_or(top, |(section, _)| section);
        if marked == self.section {
            return false;
        }
        self.section = marked;
        true
    }

    /// Whether `section`'s heading is drawn inside the column's viewport: the moment its checks
    /// (the plugin lists, the audio devices) start, as the egui page started them when the
    /// section came on screen. A heading the scroll container hasn't drawn yet is out of view.
    fn in_viewport(&self, section: Section) -> bool {
        let Some(&y) = self.section_tops.borrow().get(&section) else {
            return false;
        };
        let offset = self.scroll_offset.get();
        y >= offset && y <= offset + self.scroll_viewport.get().max(1.)
    }

    /// Notes `drawn_top` (the heading's top in window points) as its start in the column's
    /// content: the drawn top less the container's drawn top, plus where the column is
    /// scrolled to. Drawn from the heading's layout observer, so it rides along as the column
    /// scrolls.
    fn note_section_top(&self, section: Section, drawn_top: f32) {
        let content_y = drawn_top - self.container_top.get() + self.scroll_offset.get();
        self.section_tops.borrow_mut().insert(section, content_y);
    }

    /// Drops the image cache's memory now and deletes its folder, which a large cache with many
    /// posters in it can take a moment to do: the delete runs on a blocking thread and the page
    /// says how it went. Images reload from the server as pages ask for them again.
    fn clear_image_cache(&mut self, services: &mut Services, wake: &Wake) {
        services.images.borrow_mut().clear_memory();
        let dir = config::cache_dir().join("images");
        self.job = Some(Task::spawn(wake, async move {
            // The blocking delete isn't cancelled if the page goes and drops the task; only its
            // outcome goes unreported.
            let removed = tokio::task::spawn_blocking(move || match std::fs::remove_dir_all(&dir) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
                _ => Ok(()),
            })
            .await;
            Job::Cleared(match removed {
                Ok(result) => result,
                Err(err) => Err(std::io::Error::other(err)),
            })
        }));
    }

    /// Opens the logs folder, where a file is written each day. On a blocking thread, so a
    /// launcher that takes its time can't hold up a frame.
    fn open_logs(&mut self, wake: &Wake) {
        let dir = config::log_dir();
        self.job = Some(Task::spawn(wake, async move {
            let opened = tokio::task::spawn_blocking(move || open_folder(&dir)).await;
            Job::Opened(match opened {
                Ok(result) => result,
                Err(err) => Err(std::io::Error::other(err)),
            })
        }));
    }

    /// Asks the server whether LAPSE is there and this account may sync. The Subtitle sync
    /// section starts it when it comes into view, and its *Check again* button asks again.
    fn check_lapse(&mut self, client: &jellyfin::Client, wake: &Wake) {
        if self.lapse.checking() {
            return;
        }
        let client = client.clone();
        self.lapse = Lapse::Checking(Task::spawn(wake, async move { client.lapse_access().await }));
    }

    /// Takes in the access answer. A missing plugin or an account with no access is an ordinary
    /// state, not a toast; other failures go through `Services::handle_error`, which ends a
    /// session whose token the server rejected. Whether it changed.
    fn poll_lapse(&mut self, services: &mut Services) -> bool {
        let Some(result) = (match &mut self.lapse {
            Lapse::Checking(task) => task.poll(),
            _ => None,
        }) else {
            return false;
        };
        self.lapse = match result {
            Ok(access) if access.can_edit_subtitles => Lapse::Available,
            Ok(_) => Lapse::NoAccess,
            Err(Error::NotFound) => Lapse::Missing,
            Err(err) => {
                tracing::warn!("couldn't check the LAPSE plugin: {err}");
                services.handle_error(&err);
                Lapse::Failed
            }
        };
        true
    }

    /// Asks the server for its installed plugins. The Integrations sections start it when one
    /// of them comes into view; Intro Skipper's refresh button asks again.
    fn check_plugins(&mut self, client: &jellyfin::Client, wake: &Wake) {
        if matches!(self.plugins, Plugins::Loading(_)) {
            return;
        }
        let client = client.clone();
        self.plugins = Plugins::Loading(Task::spawn(wake, async move { client.installed_plugins().await }));
    }

    /// Takes in the plugin list. An account the server won't list plugins for is an ordinary
    /// state (`AdminRequired`), not a toast; other failures go through `Services::handle_error`,
    /// which ends a session whose token the server rejected. Whether it changed.
    fn poll_plugins(&mut self, services: &mut Services) -> bool {
        let Some(result) = (match &mut self.plugins {
            Plugins::Loading(task) => task.poll(),
            _ => None,
        }) else {
            return false;
        };
        self.plugins = match result {
            Ok(plugins) => Plugins::Ready(plugins),
            Err(Error::Forbidden) => Plugins::AdminRequired,
            Err(err) => {
                tracing::warn!("couldn't list the server's plugins: {err}");
                services.handle_error(&err);
                Plugins::Failed
            }
        };
        true
    }

    /// Asks mpv for its audio devices, once, when the Audio section comes into view.
    fn check_devices(&mut self, wake: &Wake) {
        if matches!(self.devices, Devices::Unasked) {
            self.devices = Devices::Loading(Task::spawn(wake, player::list_audio_devices()));
        }
    }

    /// Takes in the device list: empty when mpv couldn't say. Whether it changed.
    fn poll_devices(&mut self) -> bool {
        let Some(result) = (match &mut self.devices {
            Devices::Loading(task) => task.poll(),
            _ => None,
        }) else {
            return false;
        };
        self.devices = match result {
            Ok(devices) => Devices::Ready(devices),
            Err(err) => {
                tracing::warn!("couldn't list the audio devices: {err}");
                Devices::Ready(Vec::new())
            }
        };
        true
    }

    /// A language code's name, from the server's cultures where it has one and the bundled
    /// catalog otherwise.
    fn track_language_name(&self, code: &str) -> String {
        let Some(normalized) = track_languages::normalize(code) else {
            return code.to_owned();
        };
        self.server
            .languages
            .iter()
            .find(|(server, _)| track_languages::normalize(server).as_deref() == Some(normalized.as_str()))
            .map(|(_, name)| name.clone())
            .or_else(|| track_languages::display_name(&normalized).map(str::to_owned))
            .unwrap_or(normalized)
    }

    /// The server's own language preferences under the Jellyfin default row, as a short line:
    /// what the server will look at, not a promise of an exact track.
    fn server_track_detail(&self) -> String {
        let (audio, subtitles) = self.server.config.as_ref().map_or((None, None), |config| {
            (
                config
                    .audio_language_preference
                    .as_deref()
                    .filter(|code| !code.trim().is_empty())
                    .map(|code| self.track_language_name(code)),
                config
                    .subtitle_language_preference
                    .as_deref()
                    .filter(|code| !code.trim().is_empty())
                    .map(|code| self.track_language_name(code)),
            )
        });
        match (audio, subtitles) {
            (Some(audio), Some(subtitles)) => tr!(
                "settings-track-languages-server-both",
                audio = audio,
                subtitles = subtitles
            ),
            (Some(audio), None) => tr!("settings-track-languages-server-audio", audio = audio),
            (None, Some(subtitles)) => tr!("settings-track-languages-server-subtitles", subtitles = subtitles),
            (None, None) => tr!("settings-track-languages-server-none"),
        }
    }

    /// The outcome of [`SettingsPage::job`], as a toast. Whether it changed.
    fn report_job(&mut self, services: &mut Services) -> bool {
        let Some(job) = self.job.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.job = None;
        match job {
            Job::Cleared(Ok(())) => services.toast(Toast::success(tr!("settings-image-cache-cleared"))),
            Job::Cleared(Err(err)) => {
                tracing::warn!("clearing the image cache failed: {err}");
                services.toast(Toast::error(tr!("settings-image-cache-failed")));
            }
            Job::Opened(Ok(())) => {}
            Job::Opened(Err(err)) => {
                tracing::warn!("couldn't open {}: {err}", config::log_dir().display());
                let folder = config::log_dir().display().to_string();
                services.toast(Toast::error(tr!("settings-logs-folder-failed", path = folder)));
            }
        }
        true
    }
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self::new()
    }
}

/// The film and TV libraries, asked of the server once, when Home's section first draws. A
/// failure is logged and leaves the section without its switches per library.
#[derive(Default)]
struct Libraries {
    load: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    asked: bool,
    items: Vec<BaseItemDto>,
}

impl Libraries {
    /// Starts the load when `drawn` and not asked yet (needs the `Wake`), and takes in what
    /// came back. Whether either changed anything visible.
    fn tick(&mut self, client: &jellyfin::Client, wake: &Wake, drawn: bool) -> bool {
        let mut changed = false;
        if drawn && !self.asked {
            self.asked = true;
            let client = client.clone();
            self.load = Some(Task::spawn(wake, async move { Ok(client.user_views().await?.items) }));
        }
        if let Some(result) = self.load.as_mut().and_then(Task::poll) {
            self.load = None;
            changed = true;
            match result {
                Ok(views) => {
                    self.items = views
                        .into_iter()
                        .filter(|view| {
                            matches!(
                                view.collection_type,
                                Some(CollectionType::Movies | CollectionType::TvShows)
                            )
                        })
                        .collect();
                }
                Err(err) => tracing::warn!("couldn't list the libraries for Home's settings: {err}"),
            }
        }
        changed
    }
}

/// The user's configuration on the server, for the server's sections: read when the page
/// opens, shown with the page's changes on top, and saved in the background.
///
/// The saves aren't the page's: they're queued in `Services::config_saves`, one at a time, so a
/// change made just before leaving the page still goes, and a failure is a toast either way.
/// The page keeps what it shows of them (the banner, and a reload after a failure).
#[derive(Default)]
struct ServerSettings {
    /// As the server last gave it, with the changes not yet saved applied.
    config: Option<UserConfiguration>,
    load: Option<Task<jellyfin::Result<UserConfiguration>>>,
    /// The load failed: the sections say so, with *Retry*.
    failed: bool,
    /// The languages to choose from, as (code, name) sorted by name. Empty until they load,
    /// and if they don't: the pickers then offer only "Any language" and the current code.
    languages: Vec<(String, String)>,
    cultures: Option<Task<jellyfin::Result<Vec<Culture>>>>,
    /// Whether the cultures were asked for, so a failure isn't asked again every frame.
    cultures_asked: bool,
    /// The saves' outcomes (`ConfigSaves::outcomes`) as of the last poll, to notice a new one;
    /// `None` until the first poll.
    seen: Option<(u32, u32)>,
    /// Something was saved since the page opened, for the banner.
    saved: bool,
}

impl ServerSettings {
    /// Starts the loads the page needs and takes in what came back. Whether anything visible
    /// changed.
    fn tick(&mut self, services: &mut Services, wake: Option<&Wake>) -> bool {
        let mut changed = false;
        // Not while a save is out or waiting: the server's answer would be from before it, and
        // would show the old values over the new ones.
        if self.config.is_none() && self.load.is_none() && !self.failed && !services.config_saves.busy() {
            if let Some(wake) = wake {
                let client = services.session.client.clone();
                self.load = Some(Task::spawn(wake, async move {
                    Ok(client.current_user().await?.configuration.unwrap_or_default())
                }));
            }
        }
        if !self.cultures_asked {
            if let Some(wake) = wake {
                self.cultures_asked = true;
                let client = services.session.client.clone();
                self.cultures = Some(Task::spawn(wake, async move { client.cultures().await }));
            }
        }

        if let Some(loaded) = self.load.as_mut().and_then(Task::poll) {
            self.load = None;
            changed = true;
            match loaded {
                Ok(config) => self.config = Some(config),
                Err(err) => {
                    tracing::warn!("couldn't read the user's settings: {err}");
                    self.failed = true;
                }
            }
        }
        if let Some(cultures) = self.cultures.as_mut().and_then(Task::poll) {
            self.cultures = None;
            changed = true;
            match cultures {
                Ok(cultures) => self.languages = language_list(cultures),
                Err(err) => tracing::warn!("couldn't read the server's languages: {err}"),
            }
        }
        let (saved, failed) = services.config_saves.outcomes();
        let (seen_saved, seen_failed) = self.seen.replace((saved, failed)).unwrap_or((saved, failed));
        if saved != seen_saved {
            self.saved = true;
            changed = true;
        }
        if failed != seen_failed {
            // The server's copy is the one in effect: read it again (the toast is the services').
            self.config = None;
        }
        changed
    }

    /// Shows `changes` at once and hands them to the services to save.
    fn change(&mut self, services: &mut Services, changes: UserConfigurationChanges) {
        if let Some(config) = &mut self.config {
            changes.apply(config);
        }
        services.save_user_configuration(changes);
    }

    /// A language picker's choices: none first, then the server's languages, and the current
    /// code by itself if the server's list doesn't have it (or didn't load).
    fn language_choices(&self, current: &str) -> Vec<(String, String)> {
        let mut choices: Vec<(String, String)> = std::iter::once((String::new(), tr!("settings-any-language")))
            .chain(self.languages.iter().cloned())
            .collect();
        if !choices.iter().any(|(code, _)| code == current) {
            choices.push((current.to_owned(), current.to_owned()));
        }
        choices
    }

    /// How saving is going, under the server's banner.
    fn status(&self, saving: bool) -> Option<String> {
        if saving {
            Some(tr!("settings-saving"))
        } else if self.saved {
            Some(format!("{} {}", "\u{e2bf}", tr!("settings-saved-to-server")))
        } else {
            None
        }
    }
}

/// Runs `f` with this page, its services and the nav requests, for an element handler (which
/// gets only the app state). Does nothing off this page.
fn with_settings<F>(st: &mut State, f: F)
where
    F: FnOnce(&mut SettingsPage, &mut Services, &mut Vec<NavRequest>),
{
    if let Some((page, services, nav)) = st.top_page_mut() {
        if let Some(page) = page.as_settings_mut() {
            f(page, services, nav);
        }
    }
}

/// Shows a server-side `changes` at once and queues them for the services to save.
fn server_change(st: &mut State, changes: UserConfigurationChanges) {
    with_settings(st, |page, services, _| page.server.change(services, changes));
}

/// Opens a folder in the desktop's file manager. Not the `opener` crate: it's one program per
/// OS, and this is the only place the app opens anything on the desktop. Waits for the launcher,
/// which exits once the file manager has the folder, so a missing one is reported.
fn open_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let program = "xdg-open";
    let mut child = std::process::Command::new(program).arg(path).spawn()?;
    child.wait().map(|_| ())
}

/// The app state from this page's handlers: this page (the element handlers reach the page
/// through the app state, and a trait object has no downcast of its own — see
/// [`Page::as_settings`]).
impl State {
    /// The top settings page, for its handlers' reads.
    pub(crate) fn settings_page(&self) -> Option<&SettingsPage> {
        self.signed_in().shell.top().and_then(|page| page.as_settings())
    }

    /// The top settings page, mutably, for its handlers.
    pub(crate) fn settings_page_mut(&mut self) -> Option<&mut SettingsPage> {
        let (page, _, _) = self.top_page_mut()?;
        page.as_settings_mut()
    }

    /// This page's search field, for its `on_edit`. Panics off this page, like
    /// [`State::services`]: the field is only drawn here.
    pub(crate) fn settings_search_mut(&mut self) -> &mut TextEdit {
        &mut self
            .settings_page_mut()
            .expect("settings search outside the settings page")
            .search_edit
    }
}

/// What row building needs from the frame: the theme, the text scale, whether the layout is a
/// phone's, the column's width, the system's text scale (for the *System* choices), and the
/// search filtering the rows.
#[derive(Clone, Copy)]
struct RowCtx<'a> {
    tokens: &'a Tokens,
    scale: f32,
    compact: bool,
    col_w: f32,
    system_scale: f32,
    search: &'a Search,
}

/// The undo button of a setting that's off its default, naming the default in its label (the
/// egui version's tooltip: reset-to-default with the default's name). It sits left of the
/// control, as it drew there; Rune's Tab order is the element order, so it tabs before the
/// control rather than after it.
fn reset_button(
    tokens: &Tokens,
    scale: f32,
    default_label: &str,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    let name = tr!("settings-reset-default-tooltip", default = default_label);
    round_button::icon_button(ICON_UNDO, &name, RESET_W, RESET_ICON, None, false, true, None, tokens, scale)
        .on_press(on_press)
}

impl SettingsPage {
    /// One setting row: its label over what it does at the left (and its folder line under
    /// that, for the storage rows), its undo button and its control at the right, and a rule
    /// under it. `control_w` is the control's width, for keeping the text clear of it: beside
    /// the words where they fit, under them where they don't (a narrow tablet column, a wide
    /// control on a phone). `key` names the row in the page (`settings-row-<key>`).
    fn row_shell(
        &self,
        ctx: RowCtx,
        meta: &Row,
        key: &str,
        folder: Option<&str>,
        reset: Option<El>,
        control: Option<El>,
        control_w: f32,
    ) -> El {
        let tokens = ctx.tokens;
        let scale = ctx.scale;
        let mut text_col = col().key("row-text").grow(1.0).shrink().gap(SPACE.xxs);
        if !meta.label.is_empty() {
            let mut label = text(meta.label.clone())
                .font(text_style::style("base", scale))
                .color(tokens.ink);
            if !ctx.compact {
                label = label.truncate();
            }
            text_col = text_col.child(label);
        }
        if !meta.description.is_empty() {
            text_col = text_col.child(label::muted(meta.description.clone(), tokens, scale));
        }
        if let Some(folder) = folder {
            text_col = text_col.child(
                text(folder.to_owned())
                    .font(text_style::mono(scale))
                    .color(tokens.ink_muted)
                    .truncate(),
            );
        }
        let stacked = if ctx.compact {
            control_w > 210.
        } else {
            ctx.col_w < control_w + RESET_W + SPACE.sm + 120.
        };
        let inner = if stacked {
            let mut controls = row().key("row-controls").w_full().justify_end().gap(SPACE.sm);
            if let Some(reset) = reset {
                controls = controls.child(reset);
            }
            if let Some(control) = control {
                controls = controls.child(control);
            }
            col()
                .key("row-stacked")
                .w_full()
                .gap(SPACE.sm)
                .child(text_col)
                .child(controls)
        } else {
            let mut inner = row()
                .key("row")
                .w_full()
                .py(ROW_PAD)
                .gap(SPACE.xl)
                .center_y()
                .child(text_col);
            if let Some(reset) = reset {
                inner = inner.child(reset);
            }
            if let Some(control) = control {
                inner = inner.child(control);
            }
            inner
        };
        let key = format!("settings-row-{key}");
        col()
            .key(key)
            .w_full()
            .child(inner)
            .child(el().key("row-rule").w_full().h(1.).fill(tokens.surface_border))
    }

    /// A switch for a flag setting, when the search shows it. `default` is the device setting's
    /// default, for its undo button; `None` for the server's.
    fn toggle_row(
        &self,
        ctx: RowCtx,
        meta: Row,
        current: bool,
        default: Option<bool>,
        key: &str,
        on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync>,
    ) -> Option<El> {
        if !ctx.search.shows(&meta) {
            return None;
        }
        let reset = default.filter(|&default| default != current).map(|default| {
            let label = if default {
                tr!("settings-on")
            } else {
                tr!("settings-off")
            };
            let on_edit = on_edit.clone();
            reset_button(ctx.tokens, ctx.scale, &label, move |st: &mut State| {
                on_edit(st, Edit::Default)
            })
        });
        let on_edit = on_edit.clone();
        let switch = toggle::switch(current, &meta.label, ctx.tokens, ctx.scale)
            .on_press(move |st: &mut State| on_edit(st, Edit::Set(!current)));
        Some(self.row_shell(ctx, &meta, key, None, reset, Some(switch), toggle::SIZE.0))
    }

    /// A picker over `values` (labelled by `labels`, `current` selected), when the search shows
    /// the row: a pill opening its list (Left and Right step it in the egui version; here they
    /// are Rune's focus keys), and an undo button when `current` is off `default` (the device
    /// setting's default; `None` for the server's, which have none). A value outside the
    /// choices shows the first one.
    #[allow(clippy::too_many_arguments)]
    fn picker_row<T: Clone + PartialEq + Send + Sync + 'static>(
        &self,
        ctx: RowCtx,
        meta: Row,
        key: &'static str,
        values: Vec<T>,
        labels: Vec<String>,
        current: T,
        default: Option<T>,
        on_edit: Arc<dyn Fn(&mut State, Edit<T>) + Send + Sync>,
    ) -> Option<El> {
        if !ctx.search.shows(&meta) {
            return None;
        }
        let index = values.iter().position(|value| value == &current).unwrap_or(0);
        let shown = labels.get(index).cloned().unwrap_or_default();
        let label_refs: Vec<&str> = labels.iter().map(|label| label.as_str()).collect();
        let reset_label = default
            .filter(|default| default != &current)
            .and_then(|default| values.iter().position(|value| value == &default))
            .map(|at| labels[at].clone());
        let reset = reset_label.as_ref().map(|label| {
            let on_edit = on_edit.clone();
            reset_button(ctx.tokens, ctx.scale, label, move |st: &mut State| {
                on_edit(st, Edit::Default)
            })
        });
        let max_w = if ctx.compact {
            let room = (ctx.col_w - if reset_label.is_some() { RESET_W + SPACE.sm } else { 0. }).max(90.);
            pill::control_width(&shown, true, ctx.scale).min(room)
        } else {
            PICK_MAX_W
        };
        let values = Arc::new(values);
        let on_edit = on_edit.clone();
        let control = select::pill_with(
            key,
            &meta.label,
            &shown,
            &label_refs,
            index,
            false,
            false,
            pill::Options {
                focusable: true,
                max_width: Some(max_w),
                ..Default::default()
            },
            ctx.tokens,
            ctx.scale,
            move |st: &mut State, picked: usize| {
                if let Some(value) = values.get(picked).cloned() {
                    on_edit(st, Edit::Set(value));
                }
            },
        );
        let control_w = pill::control_width(&shown, true, ctx.scale).min(max_w);
        Some(self.row_shell(ctx, &meta, key, None, reset, Some(control), control_w))
    }

    /// A row that's only information, when the search shows it: a label and its value at the
    /// right, cut short where it's long.
    fn info_row_el(&self, ctx: RowCtx, meta: Row, value: &str, key: &'static str) -> Option<El> {
        if !ctx.search.shows(&meta) {
            return None;
        }
        let w = if ctx.compact {
            (ctx.col_w * 0.45).max(90.)
        } else {
            INFO_W
        };
        let control = el()
            .key("row-info")
            .w(w)
            .child(
                row()
                    .key("row-info-row")
                    .w_full()
                    .justify_end()
                    .child(
                        text(value.to_owned())
                            .font(text_style::style("sm", ctx.scale))
                            .color(ctx.tokens.ink_muted)
                            .truncate(),
                    ),
            );
        Some(self.row_shell(ctx, &meta, key, None, None, Some(control), w))
    }

    /// A paragraph in a group that isn't a setting, when the search shows it, with a link to
    /// `link`'s section under it.
    fn note_row_el(&self, ctx: RowCtx, meta: Row, key: &'static str, link: Option<Section>) -> Option<El> {
        if !ctx.search.shows(&meta) {
            return None;
        }
        let mut body = col()
            .key("row-note")
            .w_full()
            .gap(SPACE.xs)
            .py(ROW_PAD + 2.)
            .child(label::muted(meta.description.clone(), ctx.tokens, ctx.scale));
        if let Some(section) = link {
            body = body.child(
                button::link(&section.title(), "sm", ctx.tokens, ctx.scale)
                    .on_press(move |st: &mut State| {
                        with_settings(st, |page, _services, nav| page.open_section(section, nav));
                    }),
            );
        }
        Some(
            col()
                .key(format!("settings-row-{key}"))
                .w_full()
                .child(body)
                .child(el().key("row-rule").w_full().h(1.).fill(ctx.tokens.surface_border)),
        )
    }

    /// The page's search field: a pill with the search icon in it and a clear button while it
    /// has text. Esc clearing it and handing the keyboard back (the egui version's) is left to
    /// Rune's field: it blurs, and the text stays until cleared.
    fn search_field_el(&self, tokens: &Tokens, scale: f32, hint: &str) -> El {
        let trailing = if self.search_edit.text.is_empty() {
            None
        } else {
            Some(
                round_button::icon_button(
                    ICON_CLOSE,
                    &tr!("shell-clear-search"),
                    30.,
                    18.,
                    None,
                    false,
                    true,
                    None,
                    tokens,
                    scale,
                )
                .focusable(false)
                .on_press(|st: &mut State| {
                    with_settings(st, |page, _services, _nav| {
                        page.search_edit.text.clear();
                        page.search_edit.anchor = 0;
                        page.search_edit.focus = 0;
                    });
                }),
            )
        };
        field::single_line(
            "settings_search",
            hint,
            &self.search_edit,
            |st: &mut State| st.settings_search_mut(),
            hint,
            crate::keyboard::Kind::Search,
            tokens,
            scale,
            Some(round_button::glyph(ICON_SEARCH, 18. * scale, tokens.ink_muted, true)),
            trailing,
            |_st: &mut State, _tx: &mut Tx| {},
        )
    }

    /// A section's heading, the desktop's and a phone's: its icon on a disc, its name at 2xl and
    /// the store as a pill, so device settings, integrations and the server account can't be
    /// mistaken for each other, and, on the first section of each group, the one thing the pill
    /// can't say ([`kept_line`], with how saving to the server is going, for the server's). Its
    /// drawn top is noted for the menu's follow (see [`SettingsPage::note_section_top`]).
    fn heading_el(
        &self,
        tokens: &Tokens,
        scale: f32,
        section: Section,
        explain: bool,
        saving: bool,
    ) -> El {
        let store = section.store();
        let mut words = col()
            .key("heading-words")
            .grow(1.0)
            .shrink()
            .gap(SPACE.xxs)
            .child(
                row()
                    .key("heading-title")
                    .gap(12.)
                    .center_y()
                    .child(
                        text(section.title())
                            .font(text_style::style("2xl", scale))
                            .color(tokens.ink),
                    )
                    .child(pill::icon_tag(store.glyph(), &store.title(), tokens, scale)),
            );
        if explain
            && let Some(line) = kept_line(store)
        {
            words = words.child(label::muted(line, tokens, scale));
        }
        if store == Store::Server
            && let Some(status) = self.server.status(saving)
        {
            words = words.child(label::muted(status, tokens, scale));
        }
        row()
            .key(heading_key(section))
            .w_full()
            .gap(12.)
            .child(
                el()
                    .key("heading-disc")
                    .w(DISC)
                    .h(DISC)
                    .radius(DISC / 2.)
                    .fill(tokens.inset_hover)
                    .center()
                    .child(round_button::glyph(section.glyph(), DISC * 0.5, tokens.brand, true)),
            )
            .child(words)
            .on_drawn_layout(move |st: &mut State, rect: [f32; 4]| {
                if let Some(page) = st.settings_page() {
                    page.note_section_top(section, rect[1]);
                }
            })
    }

    /// The column of sections: every section with a row the search finds (all of them without a
    /// search), each with its heading and its rows. The first server section says what keeping
    /// them on the server means.
    fn sections_content(&self, s: &State, ctx: RowCtx, saving: bool) -> El {
        let search = ctx.search;
        let rows = if search.active() { Some(all_rows()) } else { None };
        let found: Vec<Section> = Section::shown_all()
            .filter(|&section| self.only.is_none_or(|only| only == section))
            .filter(|&section| {
                rows.as_deref()
                    .is_none_or(|rows| search.matches(section, rows) > 0)
            })
            .collect();
        let mut column = col().key("settings-sections").w_full().gap(0.);
        if found.is_empty() {
            let message = tr!("settings-no-match", query = self.search_edit.text.trim());
            return column.child(
                el()
                    .key("settings-no-match")
                    .py(ROW_PAD)
                    .child(label::muted(message, ctx.tokens, ctx.scale)),
            );
        }
        let mut store = None;
        for (index, section) in found.into_iter().enumerate() {
            if index > 0 {
                column = column.child(
                    el()
                        .key(format!("settings-section-gap-{index}"))
                        .h(SPOT_SECTION_GAP),
                );
            }
            let first_of_store = store != Some(section.store());
            store = Some(section.store());
            column = column.child(self.heading_el(ctx.tokens, ctx.scale, section, first_of_store, saving));
            column = column.child(
                el()
                    .key(format!("settings-heading-gap-{index}"))
                    .h(if ctx.compact { PHONE_HEADING_GAP } else { SPOT_HEADING_GAP }),
            );
            column = column.child(self.section_rows(s, ctx, section));
        }
        column
    }

    /// A section's rows, straight on the backdrop.
    fn section_rows(&self, s: &State, ctx: RowCtx, section: Section) -> El {
        if section == Section::Home {
            self.home_built.set(true);
        }
        let mut column = col()
            .key(format!(
                "settings-rows-{}",
                Section::ALL.iter().position(|candidate| *candidate == section).unwrap_or(0)
            ))
            .w_full()
            .gap(0.);
        for row in self.rows_for(s, ctx, section) {
            column = column.child(row);
        }
        column
    }

    /// The column's scroll container, with its offset reported for the follow and the shell's
    /// hiding bar. `content` is the column's contents at its full height.
    fn scroll_container(&self, content: El) -> El {
        let offset = self.scroll_offset.clone();
        let max = self.scroll_max.clone();
        let viewport = self.scroll_viewport.clone();
        el()
            .key("settings-scroll")
            .w_full()
            .grow(1.)
            .scroll(ScrollSpec { stick_bottom: false })
            .scroll_edge_fade(24.)
            .on_drawn_layout(|st: &mut State, rect: [f32; 4]| {
                if let Some(page) = st.settings_page() {
                    page.container_top.set(rect[1]);
                }
            })
            .on_scroll_offset(move |pos: rune::ScrollPos| {
                offset.set(pos.offset[1]);
                max.set(pos.max[1]);
                viewport.set(pos.viewport[1]);
            })
            .child(content)
    }

    /// The desktop's page (Spotlight's): the brand wash across the top, the search field over
    /// the menu at the left, the title heading the column, and the sections scrolling right of
    /// the menu.
    fn desktop_view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let (win_w, _) = cx.window_size();
        let gap = if win_w > 24. + MENU_W + 60. + 280. + 40. { 60. } else { 24. };
        let col_w = (win_w - 24. - MENU_W - gap - 40.).clamp(240., COLUMN_MAX_W);
        let search = self.search();
        let ctx = RowCtx {
            tokens: &tokens,
            scale,
            compact: false,
            col_w,
            system_scale: cx.system_text_scale(),
            search: &search,
        };
        let saving = s.services().config_saves.busy();
        let hint = tr!("shell-search-page", page = self.title().to_lowercase());
        let wash = el()
            .key("settings-wash")
            .w_full()
            .h(260.)
            .fill(rune::Color {
                r: tokens.brand.r,
                g: tokens.brand.g,
                b: tokens.brand.b,
                a: 0.12,
            })
            .absolute(0., 0.);

        // The menu: its stores' overlines and one entry per section.
        let rows = if search.active() { Some(all_rows()) } else { None };
        let mut menu = col().key("settings-menu").w_full().gap(2.);
        for (index, store) in Store::ALL.into_iter().enumerate() {
            if index > 0 {
                menu = menu.child(el().key(format!("settings-menu-gap-{index}")).h(SPACE.lg));
            }
            menu = menu.child(label::overline(&store.title(), &tokens, scale));
            for section in Section::shown_all().filter(|section| section.store() == store) {
                let matches = rows.as_deref().map(|rows| search.matches(section, rows));
                let selected = !search.active() && self.section == section;
                menu = menu.child(self.menu_entry_el(section, selected, matches, &tokens, scale));
            }
        }
        let menu_scroll = el()
            .key("settings-menu-scroll")
            .w_full()
            .grow(1.)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(menu);
        let left = col()
            .key("settings-left")
            .w(MENU_W)
            .h_full()
            .pt(96.)
            .child(
                el()
                    .key("settings-search-box")
                    .w_full()
                    .h(42.)
                    .child(self.search_field_el(&tokens, scale, &hint)),
            )
            .child(el().key("settings-menu-top-gap").h(26.))
            .child(menu_scroll);

        // The column: the title fixed over the scroll, room under the last section for it to
        // scroll to the top too, so its menu entry can bring it there.
        let mut content = col()
            .key("settings-content")
            .w(col_w)
            .pt(8.)
            .pb(PAGE_PADDING)
            .child(self.sections_content(s, ctx, saving));
        if !search.active() {
            content = content.child(el().key("settings-content-tail").h(320.));
        }
        let right = col()
            .key("settings-right")
            .grow(1.)
            .h_full()
            .pt(92.)
            .child(label::page_title(self.title(), &tokens))
            .child(el().key("settings-title-gap").h(30.))
            .child(self.scroll_container(content));

        row()
            .key("settings-desktop")
            .w_full()
            .h_full()
            .child(wash)
            .child(el().key("settings-side").w(24.))
            .child(left)
            .child(el().key("settings-menu-gap").w(gap))
            .child(right)
            .child(el().key("settings-side-right").w(40.))
    }

    /// A section in the menu, 42 tall: its icon and its name (greyed while searching finds
    /// nothing in it), the open one on `inset_hover` with a brand bar at its left end, and the
    /// count of rows a search finds at its right end.
    fn menu_entry_el(
        &self,
        section: Section,
        selected: bool,
        matches: Option<usize>,
        tokens: &Tokens,
        scale: f32,
    ) -> El {
        let title = section.title();
        let found = matches.is_none_or(|count| count > 0);
        let mut entry = el()
            .key(format!(
                "settings-menu-entry-{}",
                Section::ALL.iter().position(|candidate| *candidate == section).unwrap_or(0)
            ))
            .w_full()
            .h(MENU_ROW_H)
            .radius(tokens.radius_control)
            .role("button")
            .label(title.clone())
            .focusable(true)
            .center();
        if selected {
            entry = entry.fill(tokens.inset_hover);
        } else {
            entry = entry.hover(tokens.inset_hover);
        }
        let mut inner = row()
            .key("menu-entry-row")
            .w_full()
            .px(10.)
            .gap(12.)
            .center_y()
            .child(round_button::glyph(
                section.glyph(),
                18.,
                if selected { tokens.brand } else { tokens.ink_muted },
                true,
            ))
            .child(
                text(title)
                    .font(text_style::style("sm", scale))
                    .color(if found { tokens.ink } else { tokens.ink_muted })
                    .grow(1.0)
                    .shrink()
                    .truncate(),
            );
        if let Some(count) = matches.filter(|&count| count > 0) {
            inner = inner.child(
                text(count.to_string())
                    .font(text_style::style("xs", scale))
                    .color(tokens.ink_muted),
            );
        }
        entry = entry.child(inner);
        if selected {
            entry = entry.child(
                el()
                    .key("menu-entry-bar")
                    .w(3.)
                    .h(20.)
                    .fill(tokens.brand)
                    .absolute(0., (MENU_ROW_H - 20.) / 2.),
            );
        }
        entry.on_press(move |st: &mut State| {
            with_settings(st, |page, _services, nav| page.open_section(section, nav));
        })
    }

    /// A phone's page (`layout::Size::Compact`): the list of the sections by store, each
    /// opening its own page; or, for one section (or while searching), that section's heading
    /// and rows.
    fn phone_view(&self, s: &State, cx: &mut Cx<State>, size: layout::Size) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let (win_w, win_h) = cx.window_size();
        let side = layout::side(size);
        let col_w = (win_w - 2. * side).max(0.);
        let search = self.search();
        let ctx = RowCtx {
            tokens: &tokens,
            scale,
            compact: true,
            col_w,
            system_scale: cx.system_text_scale(),
            search: &search,
        };
        let saving = s.services().config_saves.busy();
        let hint = tr!("shell-search-page", page = self.title().to_lowercase());
        let mut inner = col().key("settings-phone-col").w_full().gap(0.);
        if self.only.is_none() && !search.active() {
            inner = inner
                .child(label::page_title(self.title(), &tokens))
                .child(el().key("settings-phone-title-gap").h(16.))
                .child(
                    el()
                        .key("settings-search-box")
                        .w_full()
                        .h(44.)
                        .child(self.search_field_el(&tokens, scale, &hint)),
                )
                .child(el().key("settings-phone-field-gap").h(20.));
            for (index, store) in Store::ALL.into_iter().enumerate() {
                if index > 0 {
                    inner = inner.child(el().key(format!("settings-phone-store-gap-{index}")).h(18.));
                }
                inner = inner.child(label::overline(&store.title(), &tokens, scale));
                let sections: Vec<Section> = Section::shown_all()
                    .filter(|section| section.store() == store)
                    .collect();
                let last_at = sections.len().saturating_sub(1);
                for (at, section) in sections.into_iter().enumerate() {
                    inner = inner.child(self.phone_entry_el(section, at == last_at, &tokens, scale));
                }
            }
        } else {
            if self.only.is_none() {
                inner = inner
                    .child(label::page_title(self.title(), &tokens))
                    .child(el().key("settings-phone-title-gap").h(16.))
                    .child(
                        el()
                            .key("settings-search-box")
                            .w_full()
                            .h(44.)
                            .child(self.search_field_el(&tokens, scale, &hint)),
                    )
                    .child(el().key("settings-phone-field-gap").h(20.));
            }
            inner = inner.child(self.sections_content(s, ctx, saving));
        }
        let content = col()
            .key("settings-phone")
            .w_full()
            .min_h(win_h)
            .px(side)
            .pt(layout::bar_room(size) + 8.)
            .pb(PAGE_PADDING + layout::page_end(size))
            .child(inner);
        self.scroll_container(content)
    }

    /// A section in a phone's list: its icon in brand, its name, and a chevron at the right,
    /// with a hairline under all but a store's last.
    fn phone_entry_el(&self, section: Section, last: bool, tokens: &Tokens, scale: f32) -> El {
        let title = section.title();
        let entry = row()
            .key(format!(
                "settings-phone-entry-{}",
                Section::ALL.iter().position(|candidate| *candidate == section).unwrap_or(0)
            ))
            .w_full()
            .min_h(48.)
            .py(8.)
            .gap(12.)
            .center_y()
            .role("button")
            .label(title.clone())
            .focusable(true)
            .hover(tokens.inset_hover)
            .child(round_button::glyph(section.glyph(), 20., tokens.brand, true))
            .child(
                text(title)
                    .font(text_style::style("base", scale))
                    .color(tokens.ink)
                    .grow(1.0)
                    .shrink(),
            )
            .child(round_button::glyph(ICON_CHEVRON_RIGHT, 20., tokens.ink_muted, true))
            .on_press(move |st: &mut State| {
                st.nav.push(NavRequest::Push(Route::SettingsSection(section)));
            });
        if last {
            entry
        } else {
            col()
                .key(format!(
                    "settings-phone-entry-wrap-{}",
                    Section::ALL.iter().position(|candidate| *candidate == section).unwrap_or(0)
                ))
                .w_full()
                .child(entry)
                .child(
                    el()
                        .key("phone-entry-rule")
                        .w_full()
                        .h(1.)
                        .fill(tokens.surface_border),
                )
        }
    }
}

/// A section heading's key in the column, for a menu click's scroll.
fn heading_key(section: Section) -> String {
    let index = Section::ALL.iter().position(|candidate| *candidate == section).unwrap_or(0);
    format!("settings-heading-{index}")
}

impl Page for SettingsPage {
    fn title(&self) -> String {
        Self::title_for(self.only)
    }

    fn scope(&self) -> Option<crate::keys::Scope> {
        // No cursor of its own: Rune's focus handles Tab, the arrows, Space and Enter.
        None
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        *self.wake_stash.borrow_mut() = Some(s.wake());
        let size = s.layout_size(cx);
        let compact = layout::compact(size);
        self.compact.set(compact);
        if self.only.is_some() || compact {
            self.phone_view(s, cx, size)
        } else {
            self.desktop_view(s, cx)
        }
    }

    fn poll(&mut self, services: &mut Services, _nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let mut changed = false;
        if std::mem::take(&mut self.unsaved) {
            services.toast(Toast::error(tr!("settings-config-save-failed")));
            changed = true;
        }
        changed |= self.report_job(services);
        let wake = self.wake_stash.borrow().clone();
        changed |= self.server.tick(services, wake.as_ref());
        if let Some(wake) = &wake {
            let client = &services.session.client;
            // The checks start when their section's heading is drawn in view, as the egui page
            // started them when the section came on screen.
            if matches!(self.lapse, Lapse::Unasked) && self.in_viewport(Section::SubtitleSync) {
                self.check_lapse(client, wake);
            }
            if matches!(self.plugins, Plugins::Unasked)
                && (self.in_viewport(Section::SubtitleSync) || self.in_viewport(Section::IntroSkipper))
            {
                self.check_plugins(client, wake);
            }
            if matches!(self.devices, Devices::Unasked) && self.in_viewport(Section::Audio) {
                self.check_devices(wake);
            }
            changed |= self.libraries.tick(client, wake, self.home_built.get());
        } else {
            // No wake stashed yet (before the first view): ask again shortly.
            tx.wake_after(Duration::from_millis(16));
            changed = true;
        }
        changed |= self.poll_lapse(services);
        changed |= self.poll_plugins(services);
        changed |= self.poll_devices();
        if !self.compact.get() && self.only.is_none() && !self.search().active() {
            changed |= self.follow();
        }
        if let Some(section) = self.pending_scroll.take() {
            match self.section_tops.borrow().get(&section).copied() {
                Some(y) => tx.scroll_to("settings-scroll", 0., y.max(0.)),
                None => tx.scroll_into_view_in("settings-scroll", heading_key(section)),
            }
            changed = true;
        }
        changed
    }

    /// The search field typed a new term (the shell's bar search handing its term over, and
    /// the tests' way to type without a keyboard): this page's own field takes it as its text.
    fn set_search_term(&mut self, term: &str, _services: &mut Services) {
        self.search_edit.text = term.to_owned();
        let end = self.search_edit.text.len();
        self.search_edit.anchor = end;
        self.search_edit.focus = end;
    }

    /// The page's own search field takes the keyboard (Ctrl/Cmd+F, the bar's Search): the list
    /// of sections on a phone or the desktop's, and none on a section's own page.
    fn focus_search(&mut self) -> bool {
        if self.only.is_some() {
            return false;
        }
        self.search_edit.focused = true;
        true
    }

    fn focus_search_field(&mut self, _services: &mut Services) -> bool {
        self.focus_search()
    }

    fn text_focused(&self) -> bool {
        self.search_edit.focused
    }

    fn page_scroll(&self) -> Option<PageScroll> {
        let current = PageScroll::note(
            self.prev_scroll.get(),
            self.scroll_offset.get(),
            self.scroll_max.get(),
        );
        self.prev_scroll.set(current);
        Some(current)
    }

    fn as_settings(&self) -> Option<&SettingsPage> {
        Some(self)
    }

    fn as_settings_mut(&mut self) -> Option<&mut SettingsPage> {
        Some(self)
    }
}

impl SettingsPage {
    /// A device flag saved straight to the config, with its undo button off its default.
    fn config_toggle(
        &self,
        ctx: RowCtx,
        meta: Row,
        current: bool,
        default: bool,
        key: &str,
        set: fn(&mut Config, Option<bool>),
    ) -> Option<El> {
        let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> =
            Arc::new(move |st: &mut State, edit: Edit<bool>| {
                with_settings(st, |page, _services, _nav| {
                    page.save(|config| set(config, edit.or_unset()));
                });
            });
        self.toggle_row(ctx, meta, current, Some(default), key, on_edit)
    }

    /// An appearance flag: saved and applied at once (see [`SettingsPage::save_appearance`]).
    fn appearance_toggle(
        &self,
        ctx: RowCtx,
        meta: Row,
        current: bool,
        default: bool,
        key: &str,
        set: fn(&mut Config, Option<bool>),
    ) -> Option<El> {
        let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> =
            Arc::new(move |st: &mut State, edit: Edit<bool>| {
                with_settings(st, |page, services, _nav| {
                    page.save_appearance(services, |config| set(config, edit.or_unset()));
                });
            });
        self.toggle_row(ctx, meta, current, Some(default), key, on_edit)
    }

    /// Every row of `section` the search shows.
    fn rows_for(&self, s: &State, ctx: RowCtx, section: Section) -> Vec<El> {
        match section {
            Section::Appearance => self.appearance_rows(ctx),
            Section::Home => self.home_rows(ctx),
            Section::Playback => self.playback_rows(ctx),
            Section::TrackLanguages => self.track_languages_rows(ctx),
            Section::Audio => self.audio_rows(ctx),
            Section::Subtitles => self.subtitles_rows(ctx),
            Section::Downloads => self.downloads_rows(ctx),
            Section::Storage => self.storage_rows(ctx),
            Section::About => self.about_rows(ctx),
            Section::SubtitleSync => self.subtitle_sync_rows(ctx),
            Section::IntroSkipper => self.intro_skipper_rows(s, ctx),
            Section::Account => self.account_rows(s, ctx),
            Section::Languages => self.languages_rows(ctx),
        }
    }

    fn appearance_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        {
            let choices = themes();
            let values: Vec<ThemePreference> = choices.iter().map(|(value, _)| *value).collect();
            let labels: Vec<String> = choices.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<ThemePreference>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<ThemePreference>| {
                    let value = edit.or_unset().unwrap_or_default();
                    with_settings(st, |page, services, _nav| {
                        page.save_appearance(services, |config| config.theme = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                theme_row(),
                "settings_theme",
                values,
                labels,
                self.config.theme,
                Some(ThemePreference::default()),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            // `None` follows the system, whose size can differ from 100 %.
            let scale = format!("{:.0}", ctx.system_scale * 100.);
            let mut values: Vec<Option<u16>> = vec![None];
            let mut labels: Vec<String> = vec![tr!("settings-text-size-system", scale = scale)];
            for percent in theme::TEXT_SIZES {
                values.push(Some(percent));
                labels.push(format!("{percent}%"));
            }
            let on_edit: Arc<dyn Fn(&mut State, Edit<Option<u16>>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<Option<u16>>| {
                    let value = edit.or_unset().flatten();
                    with_settings(st, |page, services, _nav| {
                        page.save_appearance(services, |config| config.text_size = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                text_size_row(),
                "settings_text_size",
                values,
                labels,
                self.config.text_size,
                Some(None),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        if let Some(row) = self.appearance_toggle(
            ctx,
            animations_row(),
            self.config.animations.unwrap_or(true),
            true,
            "animations",
            |config, value| config.animations = value,
        ) {
            rows.push(row);
        }
        {
            let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<bool>| {
                    let hide = edit.or_unset();
                    with_settings(st, |page, services, _nav| {
                        page.save(|config| config.hide_spoilers = hide);
                        services.spoiler_protection = hide.unwrap_or(false);
                    });
                });
            if let Some(row) = self.toggle_row(
                ctx,
                spoilers_row(),
                self.config.hide_spoilers.unwrap_or(false),
                Some(false),
                "spoilers",
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            // Each language by its own name; following the system says which one that is.
            let system = tr!("settings-language-system", language = i18n::Language::system().name());
            let mut values: Vec<Option<i18n::Language>> = vec![None];
            let mut labels: Vec<String> = vec![system];
            for language in i18n::Language::ALL {
                values.push(Some(language));
                labels.push(language.name().to_owned());
            }
            let on_edit: Arc<dyn Fn(&mut State, Edit<Option<i18n::Language>>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<Option<i18n::Language>>| {
                    let value = edit.or_unset().flatten();
                    with_settings(st, |page, services, _nav| {
                        page.save_appearance(services, |config| config.language = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                language_row(),
                "settings_language",
                values,
                labels,
                self.config.language,
                Some(None),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        rows
    }

    fn playback_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        if let Some(row) = self.config_toggle(
            ctx,
            autoplay_row(),
            self.config.autoplay_next_episode.unwrap_or(true),
            true,
            "autoplay",
            |config, value| config.autoplay_next_episode = value,
        ) {
            rows.push(row);
        }
        {
            let values: Vec<u32> = SEEK_STEPS.to_vec();
            let labels: Vec<String> = SEEK_STEPS.iter().map(|seconds| format!("{seconds} s")).collect();
            let current = self
                .config
                .seek_step
                .filter(|step| SEEK_STEPS.contains(step))
                .unwrap_or(DEFAULT_SEEK_STEP);
            let on_edit: Arc<dyn Fn(&mut State, Edit<u32>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<u32>| {
                    let seconds = edit.or_unset().filter(|&step| step != DEFAULT_SEEK_STEP);
                    with_settings(st, |page, services, _nav| {
                        page.save(|config| config.seek_step = seconds);
                        services.playback.set_seek_step(seconds);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                seek_step_row(),
                "settings_seek_step",
                values,
                labels,
                current,
                Some(DEFAULT_SEEK_STEP),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            let values: Vec<f64> = Adjustments::SPEEDS.to_vec();
            let labels: Vec<String> = Adjustments::SPEEDS.iter().map(|&speed| speed_text(speed)).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<f64>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<f64>| {
                    let speed = edit.or_unset().filter(|&speed| speed != 1.);
                    with_settings(st, |page, services, _nav| {
                        page.save(|config| config.default_speed = speed);
                        services.playback.set_default_speed(speed.unwrap_or(1.));
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                default_speed_row(),
                "settings_default_speed",
                values,
                labels,
                self.config.default_speed.unwrap_or(1.),
                Some(1.),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            // `AUTOMATIC` measures the connection before playing instead.
            let mut values: Vec<i32> = vec![AUTOMATIC];
            let mut labels: Vec<String> = vec![tr!("settings-bitrate-auto-measured")];
            for mbps in BITRATES_MBPS {
                values.push(mbps);
                labels.push(if mbps == 0 {
                    tr!("settings-bitrate-unlimited")
                } else {
                    format!("{mbps} Mbit/s")
                });
            }
            let on_edit: Arc<dyn Fn(&mut State, Edit<i32>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<i32>| {
                    with_settings(st, |page, _services, _nav| match edit {
                        Edit::Set(mbps) => {
                            page.save(|config| apply_bitrate(config, mbps));
                        }
                        Edit::Default => {
                            page.save(|config| {
                                config.automatic_bitrate = None;
                                config.max_streaming_bitrate = None;
                            });
                        }
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                bitrate_row(),
                "settings_bitrate",
                values,
                labels,
                bitrate_choice(&self.config),
                Some(bitrate_choice(&Config::default())),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            // 0 leaves it to the TV.
            let values: Vec<i32> = BITRATES_MBPS.to_vec();
            let labels: Vec<String> = BITRATES_MBPS
                .iter()
                .map(|&mbps| {
                    if mbps == 0 {
                        tr!("settings-bitrate-auto")
                    } else {
                        format!("{mbps} Mbit/s")
                    }
                })
                .collect();
            let current = self.config.cast_max_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32);
            let on_edit: Arc<dyn Fn(&mut State, Edit<i32>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<i32>| {
                    let bitrate = match edit {
                        Edit::Set(mbps) if mbps > 0 => Some(mbps as u64 * 1_000_000),
                        Edit::Set(_) | Edit::Default => None,
                    };
                    with_settings(st, |page, services, _nav| {
                        if page.save(|config| config.cast_max_bitrate = bitrate) {
                            services.cast.set_max_bitrate(bitrate);
                        }
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                cast_bitrate_row(),
                "settings_cast_bitrate",
                values,
                labels,
                current,
                Some(0),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        if let Some(row) = self.config_toggle(
            ctx,
            hevc_row(),
            self.config.prefer_hevc.unwrap_or(false),
            false,
            "hevc",
            |config, value| config.prefer_hevc = value,
        ) {
            rows.push(row);
        }
        // Only Android has a second player.
        if cfg!(target_os = "android") {
            let values: Vec<AndroidPlayer> = PLAYERS.iter().map(|(value, _)| *value).collect();
            let labels: Vec<String> = PLAYERS.iter().map(|(_, label)| (*label).to_owned()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<AndroidPlayer>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<AndroidPlayer>| {
                    let value = edit.or_unset();
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.android_player = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                player_row(),
                "settings_player",
                values,
                labels,
                self.config.android_player.unwrap_or_default(),
                Some(AndroidPlayer::default()),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        rows
    }

    fn audio_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        {
            // Automatic first, then what mpv found. A saved device that's gone stays listed, so
            // the picker shows what's saved; playback goes to Automatic without it.
            let saved = self.config.audio_device.clone();
            let mut values: Vec<Option<String>> = vec![None];
            let mut labels: Vec<String> = vec![tr!("settings-audio-device-auto")];
            if let Devices::Ready(devices) = &self.devices {
                for device in devices {
                    values.push(Some(device.name.clone()));
                    labels.push(device.description.clone());
                }
                if let Some(name) = saved.as_deref()
                    && !devices.iter().any(|device| device.name == name)
                {
                    values.push(Some(name.to_owned()));
                    labels.push(tr!("settings-audio-device-missing", name = name));
                }
            } else if let Some(name) = saved.as_deref() {
                values.push(Some(name.to_owned()));
                labels.push(name.to_owned());
            }
            let on_edit: Arc<dyn Fn(&mut State, Edit<Option<String>>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<Option<String>>| {
                    let device = edit.or_unset().flatten();
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.audio_device = device);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                audio_device_row(),
                "settings_audio_device",
                values,
                labels,
                saved,
                Some(None),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            let values: Vec<player::Channels> = vec![
                player::Channels::Auto,
                player::Channels::Stereo,
                player::Channels::Surround5_1,
                player::Channels::Surround7_1,
            ];
            let labels: Vec<String> = vec![
                tr!("settings-audio-channels-auto"),
                tr!("settings-audio-channels-stereo"),
                "5.1".to_owned(),
                "7.1".to_owned(),
            ];
            let on_edit: Arc<dyn Fn(&mut State, Edit<player::Channels>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<player::Channels>| {
                    let value = edit.or_unset();
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.audio_channels = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                audio_channels_row(),
                "settings_audio_channels",
                values,
                labels,
                self.config.audio_channels.unwrap_or_default(),
                Some(player::Channels::Auto),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        for (meta, current, key, set) in [
            (
                passthrough_ac3_row(),
                self.config.passthrough_ac3.unwrap_or(false),
                "passthrough_ac3",
                (|config: &mut Config, value: Option<bool>| config.passthrough_ac3 = value) as fn(&mut Config, Option<bool>),
            ),
            (
                passthrough_eac3_row(),
                self.config.passthrough_eac3.unwrap_or(false),
                "passthrough_eac3",
                (|config: &mut Config, value: Option<bool>| config.passthrough_eac3 = value) as fn(&mut Config, Option<bool>),
            ),
            (
                passthrough_dts_row(),
                self.config.passthrough_dts.unwrap_or(false),
                "passthrough_dts",
                (|config: &mut Config, value: Option<bool>| config.passthrough_dts = value) as fn(&mut Config, Option<bool>),
            ),
            (
                passthrough_dts_hd_row(),
                self.config.passthrough_dts_hd.unwrap_or(false),
                "passthrough_dts_hd",
                (|config: &mut Config, value: Option<bool>| config.passthrough_dts_hd = value) as fn(&mut Config, Option<bool>),
            ),
            (
                passthrough_truehd_row(),
                self.config.passthrough_truehd.unwrap_or(false),
                "passthrough_truehd",
                (|config: &mut Config, value: Option<bool>| config.passthrough_truehd = value) as fn(&mut Config, Option<bool>),
            ),
            (
                audio_exclusive_row(),
                self.config.audio_exclusive.unwrap_or(false),
                "audio_exclusive",
                (|config: &mut Config, value: Option<bool>| config.audio_exclusive = value) as fn(&mut Config, Option<bool>),
            ),
            (
                volume_boost_row(),
                self.config.volume_boost.unwrap_or(false),
                "volume_boost",
                (|config: &mut Config, value: Option<bool>| config.volume_boost = value) as fn(&mut Config, Option<bool>),
            ),
        ] {
            if let Some(row) = self.config_toggle(ctx, meta, current, false, key, set) {
                rows.push(row);
            }
        }
        rows
    }

    fn subtitles_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        if let Some(row) = self.note_row_el(ctx, subtitles_note_row(), "subtitles_note", None) {
            rows.push(row);
        }
        {
            let choices = subtitle_colors();
            let values: Vec<SubtitleColor> = choices.iter().map(|(value, _)| *value).collect();
            let labels: Vec<String> = choices.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<SubtitleColor>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<SubtitleColor>| {
                    let value = edit.or_unset();
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.subtitle_color = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                subtitle_color_row(),
                "settings_subtitle_color",
                values,
                labels,
                self.config.subtitle_color.unwrap_or_default(),
                Some(SubtitleColor::default()),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            let choices = subtitle_styles();
            let values: Vec<SubtitleStyle> = choices.iter().map(|(value, _)| *value).collect();
            let labels: Vec<String> = choices.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<SubtitleStyle>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<SubtitleStyle>| {
                    let value = edit.or_unset();
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.subtitle_style = value);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                subtitle_style_row(),
                "settings_subtitle_style",
                values,
                labels,
                self.config.subtitle_style.unwrap_or_default(),
                Some(SubtitleStyle::default()),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            // A size set in the player that isn't one of the steps here is listed too.
            let current = self.config.subtitle_scale.unwrap_or(1.);
            let values = subtitle_scales(current);
            let labels: Vec<String> = values.iter().map(|scale| format!("{:.0} %", scale * 100.)).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<f64>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<f64>| {
                    let scale = edit.or_unset().unwrap_or(1.);
                    with_settings(st, |page, services, _nav| {
                        if page.save(|config| config.subtitle_scale = Some(scale).filter(|&scale| scale != 1.)) {
                            services.playback.set_subtitle_scale(scale);
                        }
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                subtitle_size_row(),
                "settings_subtitle_size",
                values,
                labels,
                current,
                Some(1.),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        {
            // A position set in the player that isn't one of the steps here is listed too.
            let current = self.config.subtitle_position.unwrap_or(Adjustments::BOTTOM);
            let values = subtitle_positions(current);
            let labels: Vec<String> = values.iter().map(|&position| subtitle_position_label(position)).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<u8>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<u8>| {
                    let position = edit.or_unset().unwrap_or(Adjustments::BOTTOM);
                    with_settings(st, |page, services, _nav| {
                        page.save(|config| {
                            config.subtitle_position = Some(position).filter(|&p| p != Adjustments::BOTTOM)
                        });
                        services.playback.set_subtitle_position(position);
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                subtitle_position_row(),
                "settings_subtitle_position",
                values,
                labels,
                current,
                Some(Adjustments::BOTTOM),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        rows
    }

    fn downloads_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        {
            let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<bool>| {
                    let wifi_only = edit.or_unset();
                    with_settings(st, |page, services, _nav| {
                        if page.save(|config| config.download_wifi_only = wifi_only) {
                            services.downloads.set_wifi_only(wifi_only.unwrap_or(true));
                        }
                    });
                });
            if let Some(row) = self.toggle_row(
                ctx,
                wifi_only_row(),
                self.config.download_wifi_only.unwrap_or(true),
                Some(true),
                "wifi_only",
                on_edit,
            ) {
                rows.push(row);
            }
        }
        let meta = downloads_folder_row();
        if ctx.search.shows(&meta) {
            let folder = config::downloads_dir().display().to_string();
            rows.push(self.row_shell(ctx, &meta, "downloads_folder", Some(&folder), None, None, 0.));
        }
        rows
    }

    fn storage_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        let busy = self.job.is_some();
        let state = if busy { ButtonState::Disabled } else { ButtonState::Ready };
        {
            let meta = image_cache_row();
            if ctx.search.shows(&meta) {
                let folder = config::cache_dir().join("images").display().to_string();
                let clear = button::quiet(&tr!("settings-clear"), Some(ROW_BUTTON_W), state, Focus::Tab, ctx.tokens, ctx.scale)
                    .on_press(|st: &mut State| {
                        let wake = st.wake();
                        with_settings(st, |page, services, _nav| page.clear_image_cache(services, &wake));
                    });
                rows.push(self.row_shell(ctx, &meta, "image_cache", Some(&folder), None, Some(clear), ROW_BUTTON_W));
            }
        }
        {
            let meta = logs_row();
            if ctx.search.shows(&meta) {
                let folder = config::log_dir().display().to_string();
                let open = button::quiet(&tr!("settings-open-folder"), Some(ROW_BUTTON_W), state, Focus::Tab, ctx.tokens, ctx.scale)
                    .on_press(|st: &mut State| {
                        let wake = st.wake();
                        with_settings(st, |page, _services, _nav| page.open_logs(&wake));
                    });
                rows.push(self.row_shell(ctx, &meta, "logs", Some(&folder), None, Some(open), ROW_BUTTON_W));
            }
        }
        rows
    }

    fn about_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        if let Some(row) = self.info_row_el(ctx, version_row(), env!("CARGO_PKG_VERSION"), "version") {
            rows.push(row);
        }
        // The store updates the app on Android, so there's no check to turn off.
        if !cfg!(target_os = "android")
            && let Some(row) = self.config_toggle(
                ctx,
                check_for_updates_row(),
                self.config.check_for_updates.unwrap_or(true),
                true,
                "check_for_updates",
                |config, value| config.check_for_updates = value,
            )
        {
            rows.push(row);
        }
        rows
    }

    fn account_rows(&self, s: &State, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        let session = &s.services().session;
        // Who's signed in, as the sign-in screen lists accounts: one row for the user, the
        // server and its address, found by a search for any of the three.
        if [user_row(), server_row(), address_row()]
            .iter()
            .any(|row| ctx.search.shows(row))
        {
            let server = session.server.server_name.clone().unwrap_or_else(|| "Jellyfin".into());
            let address = session.client.base_url().as_str().trim_end_matches('/').to_owned();
            let subtitle = format!("{server} · {address}");
            let label = tr!("settings-signed-in-as", user = session.user.name.as_str(), server = subtitle.as_str());
            let names = [session.user.name.as_str()];
            let avatar = AvatarRow::new(&names, &session.user.name, &subtitle, &label)
                .build(ctx.tokens, ctx.scale, true, |_st: &mut State| {}, |_st: &mut State| {});
            rows.push(
                col()
                    .key("settings-account-signed-in")
                    .w_full()
                    .child(col().key("settings-account-avatar").w_full().py(ROW_PAD).child(avatar))
                    .child(el().key("row-rule").w_full().h(1.).fill(ctx.tokens.surface_border)),
            );
        }
        let version = session.server.version.clone().unwrap_or_else(|| "?".into());
        if let Some(row) = self.info_row_el(ctx, server_version_row(), &version, "server_version") {
            rows.push(row);
        }
        rows
    }

    fn subtitle_sync_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        {
            let meta = subtitle_sync_row();
            if ctx.search.shows(&meta) {
                let colour = match self.lapse {
                    Lapse::Available => ctx.tokens.success,
                    Lapse::Failed => ctx.tokens.danger,
                    _ => ctx.tokens.ink_muted,
                };
                let control = row()
                    .key("lapse-status")
                    .w(PICKER_W)
                    .gap(SPACE.sm)
                    .center_y()
                    .child(
                        text(self.lapse.text())
                            .font(text_style::style("sm", ctx.scale))
                            .color(colour)
                            .grow(1.0)
                            .shrink()
                            .truncate(),
                    )
                    .child(
                        round_button::icon_button(
                            ICON_REFRESH,
                            &tr!("settings-subtitle-sync-check-again"),
                            30.,
                            18.,
                            None,
                            false,
                            !self.lapse.checking(),
                            None,
                            ctx.tokens,
                            ctx.scale,
                        )
                        .on_press(|st: &mut State| {
                            let wake = st.wake();
                            let client = st.services().session.client.clone();
                            with_settings(st, |page, _services, _nav| page.check_lapse(&client, &wake));
                        }),
                    );
                rows.push(self.row_shell(ctx, &meta, "subtitle_sync_status", None, None, Some(control), PICKER_W));
            }
        }
        // The setup guide, only while the server is missing the plugin.
        if matches!(self.lapse, Lapse::Missing) {
            let meta = subtitle_sync_guide_row();
            if ctx.search.shows(&meta) {
                let control = button::subtle(&tr!("settings-subtitle-sync-guide-open"), ctx.tokens, ctx.scale)
                    .on_press_tx(|_st: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url(LAPSE_GUIDE);
                    });
                rows.push(self.row_shell(ctx, &meta, "subtitle_sync_guide", None, None, Some(control), PICKER_W));
            }
        }
        if let Some(row) = self.config_toggle(
            ctx,
            subtitle_sync_auto_select_row(),
            self.config.subtitle_sync_auto_select.unwrap_or(true),
            true,
            "subtitle_sync_auto_select",
            |config, value| config.subtitle_sync_auto_select = value,
        ) {
            rows.push(row);
        }
        if let Some(row) = self.config_toggle(
            ctx,
            subtitle_sync_reset_delay_row(),
            self.config.subtitle_sync_reset_delay.unwrap_or(true),
            true,
            "subtitle_sync_reset_delay",
            |config, value| config.subtitle_sync_reset_delay = value,
        ) {
            rows.push(row);
        }
        rows
    }

    fn intro_skipper_rows(&self, s: &State, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        {
            let meta = intro_skipper_row();
            if ctx.search.shows(&meta) {
                let status = self.plugins.intro_skipper();
                let colour = match status {
                    IntroSkipper::Available => ctx.tokens.success,
                    IntroSkipper::Failed => ctx.tokens.danger,
                    _ => ctx.tokens.ink_muted,
                };
                let url = s.services().session.client.base_url().as_str().to_owned();
                let control = row()
                    .key("intro-skipper-status")
                    .w(PICKER_W + RESET_W)
                    .gap(SPACE.sm)
                    .center_y()
                    .child(
                        text(status.text())
                            .font(text_style::style("sm", ctx.scale))
                            .color(colour)
                            .grow(1.0)
                            .shrink()
                            .truncate(),
                    )
                    .child(
                        round_button::icon_button(
                            ICON_REFRESH,
                            &tr!("settings-intro-skipper-refresh"),
                            30.,
                            18.,
                            None,
                            false,
                            !self.plugins.checking(),
                            None,
                            ctx.tokens,
                            ctx.scale,
                        )
                        .on_press(|st: &mut State| {
                            let wake = st.wake();
                            let client = st.services().session.client.clone();
                            with_settings(st, |page, _services, _nav| page.check_plugins(&client, &wake));
                        }),
                    )
                    .child(
                        round_button::icon_button(
                            ICON_OPEN_IN_NEW,
                            &tr!("settings-intro-skipper-open"),
                            30.,
                            18.,
                            None,
                            false,
                            true,
                            None,
                            ctx.tokens,
                            ctx.scale,
                        )
                        .on_press_tx(move |_st: &mut State, tx: &mut Tx| {
                            let _ = tx.open_url(&url);
                        }),
                    );
                rows.push(self.row_shell(
                    ctx,
                    &meta,
                    "intro_skipper_status",
                    None,
                    None,
                    Some(control),
                    PICKER_W + RESET_W,
                ));
            }
        }
        // Where to install Intro Skipper, only while the server has no plugin.
        if self.plugins.intro_skipper() == IntroSkipper::Missing {
            let meta = intro_skipper_guide_row();
            if ctx.search.shows(&meta) {
                let control = button::subtle(&tr!("settings-intro-skipper-guide-open"), ctx.tokens, ctx.scale)
                    .on_press_tx(|_st: &mut State, tx: &mut Tx| {
                        let _ = tx.open_url(INTRO_SKIPPER_GUIDE);
                    });
                rows.push(self.row_shell(ctx, &meta, "intro_skipper_guide", None, None, Some(control), PICKER_W));
            }
        }
        let actions: [(SkipAction, String); 3] = [
            (SkipAction::Ask, tr!("settings-skip-ask")),
            (SkipAction::Skip, tr!("settings-skip-skip")),
            (SkipAction::Off, tr!("settings-skip-off")),
        ];
        for (kind, id) in SKIP_KINDS.into_iter().zip([
            "settings_skip_intro",
            "settings_skip_recap",
            "settings_skip_preview",
            "settings_skip_commercial",
            "settings_skip_outro",
        ]) {
            let values: Vec<SkipAction> = actions.iter().map(|(value, _)| *value).collect();
            let labels: Vec<String> = actions.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<SkipAction>) + Send + Sync> =
                Arc::new(move |st: &mut State, edit: Edit<SkipAction>| {
                    let value = edit.or_unset();
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.skip_actions.set(kind, value));
                    });
                });
            if let Some(row) = self.picker_row(
                ctx,
                skip_row(kind),
                id,
                values,
                labels,
                self.config.skip_actions.get(kind),
                Some(SkipActions::default_for(kind)),
                on_edit,
            ) {
                rows.push(row);
            }
        }
        rows
    }

    fn track_languages_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        let prefs = self.config.track_languages.clone();
        let known: &[String] = prefs.known.as_deref().unwrap_or(&[]);
        let saved: Vec<&str> = TRACK_MEDIA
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
        let languages = track_languages::choices(known, saved.iter().copied());
        {
            let meta = known_languages_row();
            if ctx.search.shows(&meta) {
                let summary = if known.is_empty() {
                    tr!("settings-known-languages-choose")
                } else {
                    languages
                        .iter()
                        .take(known.len())
                        .map(|&(_, label)| label)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let entries = known_language_entries(languages.iter().copied(), known, known.len());
                let codes: Arc<Vec<String>> =
                    Arc::new(languages.iter().map(|(code, _)| (*code).to_owned()).collect());
                let width = if ctx.compact { PICKER_W.min(ctx.col_w) } else { PICKER_W };
                let control = select::toggling(
                    "settings_known_languages",
                    width,
                    &meta.label,
                    &summary,
                    entries,
                    true,
                    ctx.tokens,
                    ctx.scale,
                    move |st: &mut State, picked: usize| {
                        if let Some(code) = codes.get(picked).cloned() {
                            with_settings(st, |page, _services, _nav| {
                                page.save(|config| {
                                    let known = config.track_languages.known.get_or_insert_default();
                                    if let Some(at) = known.iter().position(|known| known == &code) {
                                        known.remove(at);
                                    } else {
                                        known.push(code.clone());
                                    }
                                });
                            });
                        }
                    },
                );
                rows.push(self.row_shell(ctx, &meta, "known_languages", None, None, Some(control), width));
            }
        }
        if let Some(row) = self.note_row_el(ctx, track_languages_note_row(), "track_languages_note", Some(Section::Languages)) {
            rows.push(row);
        }
        let server_detail = self.server_track_detail();
        for kind in TRACK_MEDIA {
            if ctx.search.shows(&track_languages_row(kind)) {
                rows.push(self.track_row(ctx, kind, &prefs, &languages, &server_detail));
            }
        }
        rows
    }

    /// One media type's row: the audio and subtitle choices side by side as two pills (the
    /// egui version's combined panel had a button per track per language, with *Off* disabled
    /// for audio; here audio simply doesn't offer it). Picking the choice already in effect
    /// goes back to the server's default, as the panel's toggles did.
    fn track_row(
        &self,
        ctx: RowCtx,
        kind: MediaKind,
        prefs: &track_languages::TrackLanguages,
        languages: &[(&str, &str)],
        server_detail: &str,
    ) -> El {
        let defaults = prefs.defaults(kind);
        let current_audio = defaults.audio.clone();
        let current_subtitles = defaults.subtitles.clone();
        let server_label = tr!("settings-track-language-server");
        let original_label = tr!("settings-track-language-original");
        let off_label = tr!("settings-track-language-off");

        let mut audio_specs: Vec<Option<Preference>> = vec![None, Some(Preference::Original)];
        audio_specs.extend(languages.iter().map(|&(code, _)| Some(Preference::Language(code.to_owned()))));
        let mut subtitle_specs: Vec<Option<Preference>> =
            vec![None, Some(Preference::Original), Some(Preference::Off)];
        subtitle_specs.extend(languages.iter().map(|&(code, _)| Some(Preference::Language(code.to_owned()))));
        let label_of = |spec: &Option<Preference>| track_label(spec.as_ref(), languages, &server_label, &original_label, &off_label);
        let audio_labels: Vec<String> = audio_specs.iter().map(&label_of).collect();
        let subtitle_labels: Vec<String> = subtitle_specs.iter().map(&label_of).collect();
        let audio_refs: Vec<&str> = audio_labels.iter().map(|label| label.as_str()).collect();
        let subtitle_refs: Vec<&str> = subtitle_labels.iter().map(|label| label.as_str()).collect();

        let mut meta = track_languages_row(kind);
        meta.description = format!("{} {}", meta.description, server_detail);
        let row_label = meta.label.clone();
        let (audio_key, subtitle_key, slug) = match kind {
            MediaKind::Movie => (
                "settings_track_movie_audio",
                "settings_track_movie_subtitles",
                "track_movie",
            ),
            MediaKind::Series => (
                "settings_track_series_audio",
                "settings_track_series_subtitles",
                "track_series",
            ),
            MediaKind::Anime => (
                "settings_track_anime_audio",
                "settings_track_anime_subtitles",
                "track_anime",
            ),
        };
        let audio_name = format!("{}: {}", row_label, tr!("settings-track-languages-column-audio"));
        let subtitle_name = format!("{}: {}", row_label, tr!("settings-track-languages-column-subtitles"));
        let pill_max = if ctx.compact { 150. } else { 190. };
        let options = pill::Options {
            focusable: true,
            max_width: Some(pill_max),
            ..Default::default()
        };
        let audio_at = audio_specs.iter().position(|spec| *spec == current_audio).unwrap_or(0);
        let subtitle_at = subtitle_specs.iter().position(|spec| *spec == current_subtitles).unwrap_or(0);
        let audio_specs = Arc::new(audio_specs);
        let subtitle_specs = Arc::new(subtitle_specs);
        let pick_audio = {
            let specs = audio_specs.clone();
            let current = current_audio.clone();
            move |st: &mut State, picked: usize| {
                if let Some(spec) = specs.get(picked).cloned() {
                    let value = if current == spec { None } else { spec };
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.track_languages.defaults_mut(kind).audio = value.clone());
                    });
                }
            }
        };
        let pick_subtitles = {
            let specs = subtitle_specs.clone();
            let current = current_subtitles.clone();
            move |st: &mut State, picked: usize| {
                if let Some(spec) = specs.get(picked).cloned() {
                    let value = if current == spec { None } else { spec };
                    with_settings(st, |page, _services, _nav| {
                        page.save(|config| config.track_languages.defaults_mut(kind).subtitles = value.clone());
                    });
                }
            }
        };
        let reset = (current_audio.is_some() || current_subtitles.is_some()).then(|| {
            reset_button(ctx.tokens, ctx.scale, &server_label, move |st: &mut State| {
                with_settings(st, |page, _services, _nav| {
                    page.save(|config| {
                        let defaults = config.track_languages.defaults_mut(kind);
                        defaults.audio = None;
                        defaults.subtitles = None;
                    });
                });
            })
        });
        let control = row()
            .key("track-pickers")
            .gap(SPACE.sm)
            .center_y()
            .child(select::pill_with(
                audio_key,
                &audio_name,
                &audio_labels[audio_at],
                &audio_refs,
                audio_at,
                false,
                false,
                options,
                ctx.tokens,
                ctx.scale,
                pick_audio,
            ))
            .child(select::pill_with(
                subtitle_key,
                &subtitle_name,
                &subtitle_labels[subtitle_at],
                &subtitle_refs,
                subtitle_at,
                false,
                false,
                options,
                ctx.tokens,
                ctx.scale,
                pick_subtitles,
            ));
        self.row_shell(ctx, &meta, slug, None, reset, Some(control), 340.)
    }

    /// The server's configuration still loading (or failed): the rows wait for it.
    fn server_loading_el(&self, ctx: RowCtx) -> El {
        if self.server.failed {
            col()
                .key("settings-server-failed")
                .w_full()
                .py(ROW_PAD)
                .gap(surface::GAP_FIELD)
                .child(surface::notice(
                    surface::Kind::Danger,
                    &tr!("settings-load-failed"),
                    ctx.tokens,
                    ctx.scale,
                ))
                .child(
                    button::quiet(&tr!("settings-retry"), Some(ROW_BUTTON_W), ButtonState::Ready, Focus::Tab, ctx.tokens, ctx.scale)
                        .on_press(|st: &mut State| {
                            with_settings(st, |page, _services, _nav| {
                                page.server.failed = false;
                                page.server.cultures_asked = !page.server.languages.is_empty();
                            });
                        }),
                )
        } else {
            el()
                .key("settings-server-loading")
                .w_full()
                .py(ROW_PAD)
                .child(surface::waiting(&tr!("settings-loading"), ctx.tokens, ctx.scale))
        }
    }

    fn languages_rows(&self, ctx: RowCtx) -> Vec<El> {
        let Some(config) = self.server.config.clone() else {
            return vec![self.server_loading_el(ctx)];
        };
        let mut rows = Vec::new();
        if let Some(row) = self.note_row_el(ctx, languages_note_row(), "languages_note", None) {
            rows.push(row);
        }
        // A server flag: picked or flipped, shown at once and saved in the background.
        fn server_toggle(
            page: &SettingsPage,
            ctx: RowCtx,
            meta: Row,
            current: bool,
            key: &str,
            change: fn(bool) -> UserConfigurationChanges,
        ) -> Option<El> {
            let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> =
                Arc::new(move |st: &mut State, edit: Edit<bool>| {
                    if let Edit::Set(on) = edit {
                        server_change(st, change(on));
                    }
                });
            page.toggle_row(ctx, meta, current, None, key, on_edit)
        }
        {
            let current = config.audio_language_preference.as_deref().unwrap_or("").to_owned();
            let choices = self.server.language_choices(&current);
            let values: Vec<String> = choices.iter().map(|(code, _)| code.clone()).collect();
            let labels: Vec<String> = choices.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<String>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<String>| {
                    if let Edit::Set(code) = edit {
                        server_change(
                            st,
                            UserConfigurationChanges {
                                audio_language_preference: Some(code),
                                ..Default::default()
                            },
                        );
                    }
                });
            if let Some(row) = self.picker_row(ctx, audio_language_row(), "settings_audio_language", values, labels, current, None, on_edit) {
                rows.push(row);
            }
        }
        if let Some(row) = server_toggle(self, ctx, play_default_audio_row(), config.play_default_audio_track, "play_default_audio", |on| {
            UserConfigurationChanges {
                play_default_audio_track: Some(on),
                ..Default::default()
            }
        }) {
            rows.push(row);
        }
        if let Some(row) = server_toggle(self, ctx, remember_audio_row(), config.remember_audio_selections, "remember_audio", |on| {
            UserConfigurationChanges {
                remember_audio_selections: Some(on),
                ..Default::default()
            }
        }) {
            rows.push(row);
        }
        {
            let current = config.subtitle_language_preference.as_deref().unwrap_or("").to_owned();
            let choices = self.server.language_choices(&current);
            let values: Vec<String> = choices.iter().map(|(code, _)| code.clone()).collect();
            let labels: Vec<String> = choices.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<String>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<String>| {
                    if let Edit::Set(code) = edit {
                        server_change(
                            st,
                            UserConfigurationChanges {
                                subtitle_language_preference: Some(code),
                                ..Default::default()
                            },
                        );
                    }
                });
            if let Some(row) = self.picker_row(ctx, subtitle_language_row(), "settings_subtitle_language", values, labels, current, None, on_edit) {
                rows.push(row);
            }
        }
        {
            let choices = subtitle_modes();
            let values: Vec<SubtitleMode> = choices.iter().map(|(value, _)| *value).collect();
            let labels: Vec<String> = choices.iter().map(|(_, label)| label.clone()).collect();
            let on_edit: Arc<dyn Fn(&mut State, Edit<SubtitleMode>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<SubtitleMode>| {
                    if let Edit::Set(mode) = edit {
                        server_change(
                            st,
                            UserConfigurationChanges {
                                subtitle_mode: Some(mode),
                                ..Default::default()
                            },
                        );
                    }
                });
            if let Some(row) = self.picker_row(ctx, subtitle_mode_row(), "settings_subtitle_mode", values, labels, config.subtitle_mode, None, on_edit) {
                rows.push(row);
            }
        }
        if let Some(row) = server_toggle(self, ctx, remember_subtitles_row(), config.remember_subtitle_selections, "remember_subtitles", |on| {
            UserConfigurationChanges {
                remember_subtitle_selections: Some(on),
                ..Default::default()
            }
        }) {
            rows.push(row);
        }
        rows
    }

    fn home_rows(&self, ctx: RowCtx) -> Vec<El> {
        let mut rows = Vec::new();
        if let Some(row) = self.note_row_el(ctx, home_note_row(), "home_note", None) {
            rows.push(row);
        }
        {
            // A change bumps `user_data`, so Home loads again with it when it's back on top.
            let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> =
                Arc::new(|st: &mut State, edit: Edit<bool>| {
                    let hide = edit.or_unset();
                    with_settings(st, |page, services, _nav| {
                        if page.save(|config| config.home.hide_watched_in_latest = hide) {
                            services.user_data += 1;
                        }
                    });
                });
            if let Some(row) = self.toggle_row(
                ctx,
                hide_watched_in_latest_row(),
                self.config.home.hide_watched_in_latest(),
                Some(true),
                "hide_watched_in_latest",
                on_edit,
            ) {
                rows.push(row);
            }
        }
        for library in self.libraries.items.clone() {
            let shown = !self.config.home.latest_hidden.contains(&library.id);
            let on_edit: Arc<dyn Fn(&mut State, Edit<bool>) + Send + Sync> = {
                let id = library.id.clone();
                Arc::new(move |st: &mut State, edit: Edit<bool>| {
                    let show = edit.or_unset().unwrap_or(true);
                    let id = id.clone();
                    with_settings(st, |page, services, _nav| {
                        let saved = page.save(|config| {
                            config.home.latest_hidden.retain(|hidden| *hidden != id);
                            if !show {
                                config.home.latest_hidden.push(id.clone());
                            }
                        });
                        if saved {
                            services.user_data += 1;
                        }
                    });
                })
            };
            let key = format!("latest_library_{}", library.id);
            if let Some(row) = self.toggle_row(ctx, latest_library_row(&library.name), shown, Some(true), &key, on_edit) {
                rows.push(row);
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{Culture, InstalledPlugin};

    use crate::config::{Config, ThemePreference};

    use super::{
        AUTOMATIC, BITRATES_MBPS, INTRO_SKIPPER_ID, IntroSkipper, Plugins, SKIP_KINDS, SUBTITLE_POSITIONS,
        SUBTITLE_SCALES, Search, Section, Store, all_rows, apply_bitrate, bitrate_choice, is_intro_skipper,
        language_list, plugin_is_active, skip_row, stepped, subtitle_positions, subtitle_scales,
        subtitle_sync_auto_select_row, subtitle_sync_reset_delay_row, themes,
    };

    #[test]
    fn every_bitrate_choice_reads_back() {
        for mbps in std::iter::once(AUTOMATIC).chain(BITRATES_MBPS) {
            let mut config = Config::default();
            apply_bitrate(&mut config, mbps);
            assert_eq!(bitrate_choice(&config), mbps, "{mbps} Mbit/s");
        }
    }

    #[test]
    fn automatic_keeps_the_cap_it_replaces() {
        let mut config = Config {
            max_streaming_bitrate: Some(20_000_000),
            ..Default::default()
        };
        apply_bitrate(&mut config, AUTOMATIC);
        assert_eq!(config.automatic_bitrate, Some(true));
        assert_eq!(config.max_streaming_bitrate, Some(20_000_000));
    }

    #[test]
    fn a_cap_turns_measuring_off() {
        let mut config = Config {
            automatic_bitrate: Some(true),
            ..Default::default()
        };
        apply_bitrate(&mut config, 8);
        assert_eq!(config.automatic_bitrate, Some(false));
        assert_eq!(config.max_streaming_bitrate, Some(8_000_000));
        apply_bitrate(&mut config, 0);
        assert_eq!(config.automatic_bitrate, Some(false));
        assert_eq!(config.max_streaming_bitrate, None);
    }

    #[test]
    fn left_and_right_step_a_picker_and_stop_at_the_ends() {
        let themes: Vec<ThemePreference> = themes().iter().map(|(theme, _)| *theme).collect();
        assert_eq!(
            stepped(&themes, ThemePreference::System, 1),
            Some(ThemePreference::Light)
        );
        assert_eq!(
            stepped(&themes, ThemePreference::Light, -1),
            Some(ThemePreference::System)
        );
        assert_eq!(stepped(&themes, ThemePreference::Dark, 1), None);
        assert_eq!(stepped(&themes, ThemePreference::System, -1), None);
        // A value that isn't one of the choices doesn't step: the picker shows the first one.
        assert_eq!(stepped(&[0, 120], 15, 1), None);
    }

    #[test]
    fn the_players_subtitle_position_joins_the_steps() {
        assert_eq!(subtitle_positions(100), SUBTITLE_POSITIONS.to_vec());
        assert_eq!(subtitle_positions(75), [100, 95, 90, 85, 80, 75, 70, 60, 50, 40, 30]);
    }

    #[test]
    fn the_players_subtitle_size_joins_the_steps() {
        assert_eq!(subtitle_scales(1.), SUBTITLE_SCALES.to_vec());
        assert_eq!(subtitle_scales(1.15), [0.75, 1., 1.15, 1.25, 1.5, 1.75, 2.]);
    }

    /// The page says what each key means when it's unset; this is that value taken from the
    /// config itself, so the two can't drift apart.
    #[test]
    fn the_defaults_the_page_shows() {
        let config = Config::default();
        assert_eq!(config.theme, ThemePreference::System);
        assert_eq!(config.text_size, None); // the system's
        assert_eq!(config.animations, None); // on
        assert_eq!(config.hide_spoilers, None); // off
        assert_eq!(config.autoplay_next_episode, None); // on
        assert!(config.skip_actions.is_default()); // ask, credits off
        assert_eq!(config.seek_step, None); // 10 s
        assert_eq!(config.default_speed, None); // 1×
        assert_eq!(config.prefer_hevc, None); // off
        assert_eq!(config.check_for_updates, None); // on
        assert_eq!(config.subtitle_color, None); // white
        assert_eq!(config.subtitle_style, None); // outline
        assert_eq!(config.subtitle_scale, None); // 100 %
        assert_eq!(config.subtitle_position, None); // the bottom
        assert_eq!(bitrate_choice(&config), 0); // no limit
    }

    /// The player preferences go to the config file and come back as they were saved.
    #[test]
    fn the_seek_step_and_default_speed_are_saved() {
        use crate::playback::{Adjustments, DEFAULT_SEEK_STEP, SEEK_STEPS};

        assert!(SEEK_STEPS.contains(&DEFAULT_SEEK_STEP));
        assert!(Adjustments::SPEEDS.contains(&1.));
        let config = Config {
            seek_step: Some(30),
            default_speed: Some(1.5),
            ..Default::default()
        };
        let text = toml::to_string(&config).unwrap();
        let read: Config = toml::from_str(&text).unwrap();
        assert_eq!((read.seek_step, read.default_speed), (Some(30), Some(1.5)));
    }

    #[test]
    fn integrations_sit_between_device_and_server() {
        assert_eq!(Store::ALL, [Store::Device, Store::Integrations, Store::Server]);
        assert_eq!(Section::SubtitleSync.store(), Store::Integrations);
        assert_eq!(Section::IntroSkipper.store(), Store::Integrations);
        let sections = Section::ALL;
        let subtitle_sync = sections
            .iter()
            .position(|&section| section == Section::SubtitleSync)
            .unwrap();
        let intro_skipper = sections
            .iter()
            .position(|&section| section == Section::IntroSkipper)
            .unwrap();
        assert_eq!(sections[..subtitle_sync].last(), Some(&Section::About));
        assert_eq!(intro_skipper, subtitle_sync + 1);
        assert_eq!(sections[intro_skipper + 1], Section::Account);
    }

    /// Intro Skipper is the plugin whose id stays the same across its releases, or whose name
    /// does when it was installed another way; only `Active` and `Restart` mean it runs.
    #[test]
    fn intro_skipper_is_found_by_id_or_name_and_must_be_active() {
        let plugin = |id: &str, name: &str, status: &str| InstalledPlugin {
            id: id.into(),
            name: name.into(),
            status: status.into(),
            ..Default::default()
        };
        assert!(is_intro_skipper(&plugin(INTRO_SKIPPER_ID, "Intro Skipper", "Active")));
        // `/Plugins` returns GUIDs without dashes, and may capitalize their hex digits.
        assert!(is_intro_skipper(&plugin(
            &INTRO_SKIPPER_ID.replace('-', "").to_uppercase(),
            "",
            "Active"
        )));
        assert!(is_intro_skipper(&plugin("", "intro skipper", "Active")));
        assert!(!is_intro_skipper(&plugin("", "Intro Skipper Legacy", "Active")));
        assert!(!is_intro_skipper(&plugin("other", "Other", "Active")));

        assert!(plugin_is_active(&plugin("", "", "Active")));
        assert!(plugin_is_active(&plugin("", "", "Restart")));
        for status in ["Disabled", "Malfunctioned", "NotSupported", "Superseded"] {
            assert!(!plugin_is_active(&plugin("", "", status)), "{status}");
        }
    }

    /// The status row reads the plugin list: an empty one has no plugin, a listed one is there
    /// and active or not, and a refused or failed check says so instead.
    #[test]
    fn the_intro_skipper_row_reads_the_plugin_list() {
        let listed = |status: &str| InstalledPlugin {
            id: INTRO_SKIPPER_ID.into(),
            status: status.into(),
            ..Default::default()
        };
        assert_eq!(Plugins::Unasked.intro_skipper(), IntroSkipper::Checking);
        assert_eq!(Plugins::Ready(Vec::new()).intro_skipper(), IntroSkipper::Missing);
        assert_eq!(
            Plugins::Ready(vec![listed("Active")]).intro_skipper(),
            IntroSkipper::Available
        );
        assert_eq!(
            Plugins::Ready(vec![listed("Restart")]).intro_skipper(),
            IntroSkipper::Available
        );
        assert_eq!(
            Plugins::Ready(vec![listed("Disabled")]).intro_skipper(),
            IntroSkipper::NotActive
        );
        // Two versions installed: the older, superseded copy is listed first, and the newer one
        // is the plugin that actually runs.
        assert_eq!(
            Plugins::Ready(vec![listed("Superseded"), listed("Active")]).intro_skipper(),
            IntroSkipper::Available
        );
        assert_eq!(
            Plugins::Ready(vec![listed("Disabled"), listed("Malfunctioned")]).intro_skipper(),
            IntroSkipper::NotActive
        );
        assert_eq!(Plugins::AdminRequired.intro_skipper(), IntroSkipper::AdminRequired);
        assert_eq!(Plugins::Failed.intro_skipper(), IntroSkipper::Failed);
    }

    fn search(text: &str) -> Search {
        Search { text: text.into() }
    }

    /// The sections a search finds, in the menu's order.
    fn found(text: &str) -> Vec<Section> {
        let search = search(text);
        let rows = all_rows();
        Section::shown_all()
            .filter(|&section| search.matches(section, &rows) > 0)
            .collect()
    }

    #[test]
    fn every_section_has_rows_for_the_search() {
        let rows = all_rows();
        for section in Section::ALL {
            assert!(rows.iter().any(|row| row.section == section), "{section:?}");
        }
    }

    /// A plugin's preferences live with the plugin they belong to, not in the device sections
    /// whose playback they change.
    #[test]
    fn plugin_preferences_sit_in_their_integration() {
        for kind in SKIP_KINDS {
            assert_eq!(skip_row(kind).section, Section::IntroSkipper, "{kind:?}");
        }
        assert_eq!(subtitle_sync_auto_select_row().section, Section::SubtitleSync);
        assert_eq!(subtitle_sync_reset_delay_row().section, Section::SubtitleSync);
    }

    /// A word finds rows by their label, description or key, in every group, ignoring case;
    /// every word has to be there.
    #[test]
    fn the_search_finds_rows_in_every_group() {
        assert_eq!(
            found("SUBTITLE"),
            [
                Section::Playback,
                Section::TrackLanguages,
                Section::Subtitles,
                Section::SubtitleSync,
                Section::Languages
            ]
        );
        assert_eq!(found("bitrate"), [Section::Playback]);
        assert_eq!(found("passthrough"), [Section::Audio]);
        assert_eq!(found("subtitle mode"), [Section::Languages]);
        assert_eq!(found("hevc transcodes"), [Section::Playback]);
        // The playback language rows name both of their special choices.
        assert_eq!(found("original"), [Section::TrackLanguages]);
        assert_eq!(found("jellyfin default"), [Section::TrackLanguages, Section::Languages]);
        // A config key, and a server field.
        assert_eq!(found("skip_actions.intro"), [Section::IntroSkipper]);
        assert_eq!(found("home.hide_watched_in_latest"), [Section::Home]);
        // The plugin's rows are its own section, with the skip choices they set.
        assert_eq!(found("intro skipper"), [Section::IntroSkipper]);
        // LAPSE's two switches sit beside its status.
        assert_eq!(found("subtitle_sync_reset_delay"), [Section::SubtitleSync]);
        assert!(found("nothing like this").is_empty());
    }

    /// A store's or a section's name finds all of its rows.
    #[test]
    fn the_search_finds_a_whole_section_or_store() {
        let storage = search("storage");
        assert_eq!(found("storage"), [Section::Storage]);
        let rows = all_rows();
        assert!(
            rows.iter()
                .filter(|row| row.section == Section::Storage)
                .all(|row| storage.shows(row))
        );
        let integrations: Vec<Section> = Section::shown_all()
            .filter(|section| section.store() == Store::Integrations)
            .collect();
        assert_eq!(found("integrations"), integrations);
        let server: Vec<Section> = Section::shown_all()
            .filter(|section| section.store() == Store::Server)
            .collect();
        assert_eq!(found("jellyfin server"), server);
        assert!(!search("").active() && !search("  ").active());
    }

    #[test]
    fn languages_are_sorted_by_name_once_each() {
        let culture = |name: &str, code: Option<&str>| Culture {
            display_name: name.into(),
            three_letter_iso_language_name: code.map(Into::into),
        };
        let languages = language_list(vec![
            culture("Japanese", Some("jpn")),
            culture("english", Some("eng")),
            culture("Unknown", None),
            culture("Japanese (Japan)", Some("jpn")),
            culture("Empty", Some("")),
        ]);
        assert_eq!(
            languages,
            [
                ("eng".to_string(), "english".to_string()),
                ("jpn".to_string(), "Japanese".to_string())
            ]
        );
    }
}