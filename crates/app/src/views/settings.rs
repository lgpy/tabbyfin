//! Settings: a menu of sections on the left, split by where their settings are kept, and every
//! section on the right, one after another in a scrolling column. A menu entry scrolls its
//! section to the top, and the menu marks the section at the top as the column scrolls. A
//! section is its title, a tag naming where its settings are kept, and its rows: each row's
//! label (over a few words on what it does, where that's needed), its control at the right, and
//! the longer explanation and the key it saves in the label's tooltip. The rows sit straight on the
//! backdrop, each over a rule.
//!
//! - **This device** (appearance, playback, playback languages, audio, subtitles, downloads,
//!   storage, about) is the config file: one per computer, shared by every account signed in on it.
//!   Every option keeps its config key and value (a change loads the config fresh, changes it and
//!   saves it, so it can't write over what playback or the window saved meanwhile), its choices in
//!   their order, the default that applies while the file leaves the key out, and what the change
//!   takes effect on: the theme, text size and animations apply at once through
//!   `AppEvent::AppearanceChanged`, the subtitle size goes to the playback manager while a session
//!   runs, and the rest are read when what they configure next starts (a playback session, the
//!   player page, the update check at launch).
//! - **Integrations** (subtitle sync, intro skipper) are optional server plugins: whether each is
//!   installed and active, how to set it up, and the device preferences that change what it does.
//!   Their state is asked of the server rather than kept ([`Plugins`], [`Lapse`]).
//! - **Jellyfin server** (account, languages, home) is the signed-in user's configuration on the
//!   server, which the web client and every other app share. It's read when the page opens and
//!   each change is saved in the background, one request at a time ([`ServerSettings`]). The
//!   server applies the track preferences itself, when `PlaybackInfo` picks an item's default
//!   streams, so they take effect from the next item on.
//!
//! A device setting that's off its default has an undo button left of its control, which leaves
//! the key out of the file again; the server's have no default of the app's to go back to.
//!
//! The page's search field filters it while it's on top: every row of every store by its
//! section, label, description and key, leaving out the sections with nothing left; a menu entry
//! leaves the search. On the desktop the field is the page's own, over the menu and level with
//! the title, which heads the column (Ctrl/Cmd+F focuses it, `Page::focus_search_field`); on a
//! phone it's at the top of the list and of what a search finds there, and Ctrl/Cmd+F or the top
//! row's Search puts the keyboard in it.
//!
//! On the desktop (not `layout::Size::Compact`) the page is Spotlight's (`docs/DESIGN.md`): a
//! brand wash behind the top, the title and the search field, the menu at the left with each
//! section's name, and the rows straight on the backdrop in the column right of it, the whole
//! block centred once the column is as wide as it gets.
//!
//! On a phone in portrait (`layout::Size::Compact`) the page is a list of the sections by
//! store instead: the title at 34, the search field, then each store's overline and its sections
//! as rows (icon, name, chevron) split by hairlines, each opening on a page of its own
//! ([`Route::SettingsSection`]). A section's page has the desktop's heading (the icon disc, the
//! name at 2xl and the store's pill) and its rows on the backdrop, each control at the right of
//! its name and the description wrapped under it. The field still filters every row, the results
//! replacing the list while there's a term.
//!
//! The page isn't on the browse cursor: [`Page::scope`] is `None`, so egui's own focus handles
//! Tab (the menu, then the sections' controls, scrolling each into view, then the search field),
//! Space or Enter on a menu entry, the arrows in a picker and Space on a switch, and Esc still
//! goes back.

use std::path::Path;

use egui::{Align, Align2, Color32, Rect, RichText, Role, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_ACCOUNT_CIRCLE, ICON_CHECK_BOX, ICON_CHECK_BOX_OUTLINE_BLANK, ICON_CHEVRON_RIGHT, ICON_CLOUD_DONE,
    ICON_COMPUTER, ICON_DNS, ICON_DOWNLOAD, ICON_HOME, ICON_INFO, ICON_OPEN_IN_NEW, ICON_PALETTE, ICON_PLAY_CIRCLE,
    ICON_REFRESH, ICON_SKIP_NEXT, ICON_STORAGE, ICON_SUBTITLES, ICON_SYNC, ICON_TRANSLATE, ICON_UNDO, ICON_VOLUME_UP,
};
use jellyfin::models::{
    BaseItemDto, CollectionType, Culture, InstalledPlugin, SubtitleMode, UserConfiguration, UserConfigurationChanges,
};
use jellyfin::{Error, LapseAccess};

use crate::config::{
    self, AndroidPlayer, Config, SkipAction, SkipActions, SubtitleColor, SubtitleStyle, ThemePreference,
};
use crate::i18n::{self, tr};
use crate::markers::SegmentKind;
use crate::nav::{NavRequest, Route};
use crate::playback::{Adjustments, DEFAULT_SEEK_STEP, SEEK_STEPS};
use crate::services::AppEvent;
use crate::task::Task;
use crate::theme;
use crate::theme::SPACE;
use crate::theme::text;
use crate::toasts::Toast;
use crate::track_languages::{self, MediaKind, Preference};
use crate::views::player::speed_text;
use crate::views::{Page, PageCx};
use crate::widgets::avatar_row::AvatarRow;
use crate::widgets::button::{self, Focus, State};
use crate::widgets::field;
use crate::widgets::focus::{self, Place};
use crate::widgets::label;
use crate::widgets::list_row;
use crate::widgets::popup::{Entry, PopupMenu};
use crate::widgets::round_button::{self, RoundButton};
use crate::widgets::{backdrop, pill, select, surface, toggle, track_picker};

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

/// The page's top and bottom padding, and the width the section's form is held to, centred in
/// what's left: rows of labels and controls stretched over a wide window read badly.
const PAGE_PADDING: f32 = 24.;
const CONTENT_W: f32 = 760.;
/// The pickers' width beside their label (220 px).
const PICKER_W: f32 = 220.;
/// The gap under a menu heading.
const HEADING_GAP: f32 = 4.;
/// The room above and below a row's text, inside the hairlines.
const ROW_PAD: f32 = 12.;
/// The undo button left of a changed setting's control, and its icon.
const RESET_W: f32 = 30.;
const RESET_ICON: f32 = 18.;
/// The least room a row leaves its text before the control goes under it instead.
const TEXT_MIN_W: f32 = 120.;
/// The storage rows' buttons.
const ROW_BUTTON_W: f32 = 132.;

/// How long the menu keeps marking the section an entry scrolled to before following the
/// column again, should the scroll never get there (it was taken over by the wheel).
const ARRIVAL_WAIT: f64 = 1.;
/// How far below the column's top a section's start can be and still count as the one at the
/// top: a scroll lands it there within rounding.
const TOP_SLACK: f32 = 8.;

/// Spotlight's geometry, in points from the window's left and top (`docs/DESIGN.md`).
/// The title's top, and where the menu, the column and the preview start.
const TITLE_Y: f32 = 92.;
const SPOT_TOP: f32 = 164.;
/// The brand wash behind the page's top.
const BAND_H: f32 = 260.;
const BAND_ALPHA: f32 = 0.12;
/// The menu: its left edge, its width, and the rule between it and the rows.
const MENU_X: f32 = 24.;
const MENU_W: f32 = 232.;
/// The room between the menu and the column, narrowed on a small tablet so the column keeps
/// enough of the window to hold a row's control.
const MENU_GAP: f32 = 60.;
const MENU_GAP_MIN: f32 = 24.;
const COLUMN_READABLE_W: f32 = 280.;
const RULE_X: f32 = 276.;
const MENU_ROW_H: f32 = 42.;
/// The column of rows: its widest, and what a row's highlight overhangs it by.
const COLUMN_MAX_W: f32 = 760.;
const BLEED: f32 = 12.;
/// A row's height, and the room above and below its text.
const ROW_H: f32 = 72.;
const SPOT_ROW_PAD: f32 = 12.;
/// The room right of the page's content, and the search field's height.
const SPOT_SIDE: f32 = 40.;
const SEARCH_H: f32 = 42.;
/// A picker's widest pill, and a switch's track.
const PICK_MAX_W: f32 = 300.;
const SWITCH: egui::Vec2 = vec2(44., 24.);
/// The gap between sections' rows and the next one's heading, and under a heading.
const SPOT_SECTION_GAP: f32 = 36.;
const SPOT_HEADING_GAP: f32 = 14.;
/// The room above the first section in the scrolled column (a phone's under its top row), and
/// what an information row keeps for its value.
const SPOT_TOP_PAD: f32 = 8.;
const PHONE_TOP_PAD: f32 = 8.;
const INFO_W: f32 = 220.;
/// The icon disc before a section's name.
const DISC: f32 = 40.;

/// A phone's list (`layout::Size::Compact`): the room under the title and under the search
/// field, a section's row and its icon, where its name starts, and the gap between stores.
const PHONE_TITLE_GAP: f32 = 16.;
const PHONE_FIELD_H: f32 = 44.;
const PHONE_FIELD_GAP: f32 = 20.;
const PHONE_ENTRY_H: f32 = 48.;
const PHONE_ENTRY_ICON: f32 = 20.;
const PHONE_ENTRY_TEXT: f32 = 42.;
const PHONE_STORE_GAP: f32 = 18.;
/// A phone's section: the room under its heading, above and below a row's words, the widest a
/// control sits beside the name (a picker's pill is held to it; wider ones go under the words),
/// and the room the description always leaves the control.
const PHONE_HEADING_GAP: f32 = 20.;
const PHONE_ROW_PAD: f32 = 14.;
const PHONE_BESIDE: f32 = 180.;
const PHONE_CONTROL_ROOM: f32 = 150.;

/// The width of the column of rows, from the room right of the menu: all of it, up to the width
/// a row still reads across, so a label stays near its control.
fn column_width(room: f32) -> f32 {
    room.clamp(0., COLUMN_MAX_W)
}

/// The part of the page the title, the menu, the column and the search field take: all of it
/// until the column reaches its widest, then that much in the window's middle, so a wide
/// window's spare room is shared out at the sides rather than left inside every row.
fn spotlight_block(rect: Rect) -> Rect {
    let widest = MENU_X + MENU_W + MENU_GAP + COLUMN_MAX_W + SPOT_SIDE;
    let width = rect.width().min(widest);
    Rect::from_min_size(
        pos2(rect.center().x - width / 2., rect.top()),
        vec2(width, rect.height()),
    )
}

/// The search field's own id, so the shell and the tests can tell where the keyboard is.
pub(crate) fn field_id() -> egui::Id {
    egui::Id::unique("settings_search_field")
}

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

    fn icon(self) -> MaterialIcon {
        match self {
            Store::Device => ICON_COMPUTER,
            Store::Integrations => ICON_SYNC,
            Store::Server => ICON_DNS,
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
    /// Desktop only ([`Section::shown`]): Android's audio output is the system's.
    Audio,
    Subtitles,
    /// Android only ([`Section::shown`]).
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
    /// of them are on every platform: [`Section::shown`] has the ones this one has.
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

    /// The sections this platform has, in the menu's order: *Downloads* holds only Android's
    /// settings, and *Audio* only the desktop's.
    pub(crate) fn shown() -> impl Iterator<Item = Section> {
        Self::ALL
            .into_iter()
            .filter(|&section| section != Section::Downloads || cfg!(target_os = "android"))
            .filter(|&section| section != Section::Audio || !cfg!(target_os = "android"))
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

    fn icon(self) -> MaterialIcon {
        match self {
            Section::Appearance => ICON_PALETTE,
            Section::Playback => ICON_PLAY_CIRCLE,
            Section::TrackLanguages => ICON_TRANSLATE,
            Section::Audio => ICON_VOLUME_UP,
            Section::Subtitles => ICON_SUBTITLES,
            Section::Downloads => ICON_DOWNLOAD,
            Section::Storage => ICON_STORAGE,
            Section::About => ICON_INFO,
            Section::SubtitleSync => ICON_SYNC,
            Section::IntroSkipper => ICON_SKIP_NEXT,
            Section::Account => ICON_ACCOUNT_CIRCLE,
            Section::Languages => ICON_TRANSLATE,
            Section::Home => ICON_HOME,
        }
    }
}

/// What a row shows besides its control: the setting's name, a few words on what it does, the
/// longer explanation the name's tooltip carries, the key it saves, and the value that applies
/// while the file doesn't have that key. [`row`] draws them around the control; the search
/// reads them all.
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
    /// server's, which always has a value.
    unset: String,
}

impl Row {
    /// The longer explanation for the label's tooltip, for a row whose description only hints.
    fn with_detail(self, detail: String) -> Self {
        Self { detail, ..self }
    }

    /// The words under the label: the description, or on a touch screen the detail, which
    /// hover would otherwise be the only way to read.
    fn words(&self, touch: bool) -> &str {
        if touch && self.description.is_empty() {
            &self.detail
        } else {
            &self.description
        }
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
fn av1_row() -> Row {
    plain(
        Section::Playback,
        tr!("settings-av1"),
        "prefer_av1",
        tr!("settings-av1-unset"),
    )
    .with_detail(tr!("settings-av1-detail"))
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

/// The storage rows' smaller line shows the folder, which [`SettingsPage::storage`] fills in.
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
/// opened; keeping that boundary and the order fixed stops a toggle from moving rows under the
/// pointer. The next open regroups them with the updated known list.
fn known_language_entries<'a>(
    choices: impl Iterator<Item = (&'a str, &'a str)>,
    known: &[String],
    known_count: usize,
) -> Vec<Entry<'a>> {
    choices
        .enumerate()
        .map(|(index, (code, label))| {
            let on = known.iter().any(|known| known == code);
            let icon = if on {
                ICON_CHECK_BOX
            } else {
                ICON_CHECK_BOX_OUTLINE_BLANK
            };
            let entry = Entry::new(label).toggled(on).icon(icon);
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

/// The known-language menu's order while it is open. Toggling a language must not move the next
/// row under the pointer; the grouped order returns when the menu closes.
struct KnownLanguageMenu {
    choices: Vec<(String, String)>,
    known_count: usize,
}

pub struct SettingsPage {
    /// The config as this page last read or wrote it, for the controls' values. A change reads
    /// the file again rather than writing this copy back.
    config: Config,
    known_languages_menu: Option<KnownLanguageMenu>,
    /// What a button started (clearing the image cache, opening the logs folder), until its
    /// outcome is a toast.
    job: Option<Task<Job>>,
    /// Left and Right on a focused picker.
    pickers: Pickers,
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
    /// A menu entry's section, scrolled to the top when the column draws next.
    scroll_to: Option<Section>,
    /// The section a menu entry scrolled to and when (`InputState::time`), marked until the
    /// scroll gets there rather than each section it passes on the way.
    arriving: Option<(Section, f64)>,
    search: Search,
    server: ServerSettings,
    /// The one section this page shows, when it's a phone's page for it.
    only: Option<Section>,
    /// Whether the page drew in the compact layout, the sections each a page of their own.
    compact: bool,
    /// A section a note's link asked for, opened as its own page after the frame when the
    /// sections are pages of their own.
    push: Option<Section>,
    /// The device's config couldn't be written: a toast on the next frame, which `save` has no
    /// page context to raise itself.
    unsaved: bool,
    /// A save failed and no save has worked since: the toast was raised, so the next failure
    /// doesn't raise another.
    save_failed: bool,
    /// The search field takes the keyboard when it draws next (Ctrl/Cmd+F).
    want_field_focus: bool,
}

// How many times a test's page asked for the audio devices (the page asks none in tests, and
// lists none): per thread, so tests don't count each other's.
#[cfg(test)]
thread_local! {
    pub(crate) static DEVICES_ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The audio devices, asked of mpv the first time the Audio section is on screen.
enum Devices {
    Unasked,
    Loading(Task<player::Result<Vec<player::AudioDevice>>>),
    /// Empty when mpv couldn't say.
    Ready(Vec<player::AudioDevice>),
}

/// The optional LAPSE plugin's state, asked of `/Lapse/Access` once the Subtitle sync section is
/// on screen and again from its *Check again* button. A missing plugin is a `404`; the plugin itself
/// answers `200` with `CanEditSubtitles` false when sync is off for the account.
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

/// Where Intro Skipper's installation steps are.
const INTRO_SKIPPER_GUIDE: &str = "https://github.com/intro-skipper/intro-skipper#installation";
/// Intro Skipper's plugin id, which stays the same across releases; the name matches too, for a
/// plugin that was installed with an id the server rewrote.
const INTRO_SKIPPER_ID: &str = "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b";

/// The server's installed plugins, asked of `/Plugins` once either Integrations section is on
/// screen and again from Intro Skipper's refresh button. The endpoint is the administrator's:
/// an account without the right gets a `403`, which is not a failure but a state of its own.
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

/// What a button on the page asked for, with how it went.
enum Job {
    /// Cleared the image cache's folder.
    Cleared(std::io::Result<()>),
    /// Opened the logs folder in the desktop's file manager.
    Opened(std::io::Result<()>),
}

impl SettingsPage {
    pub fn new() -> Self {
        Self {
            config: Config::load(),
            job: None,
            pickers: Pickers::default(),
            devices: Devices::Unasked,
            known_languages_menu: None,
            lapse: Lapse::Unasked,
            plugins: Plugins::Unasked,
            libraries: Libraries::default(),
            section: Section::Appearance,
            scroll_to: None,
            arriving: None,
            search: Search::default(),
            server: ServerSettings::default(),
            only: None,
            compact: false,
            push: None,
            unsaved: false,
            save_failed: false,
            want_field_focus: false,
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
        match Config::update(change) {
            Ok(config) => {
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

    /// Saves an appearance setting and asks the app to apply it: the theme, the text size and
    /// the animations are the app's, not the session's, so they apply on every screen.
    fn save_appearance(&mut self, cx: &mut PageCx, change: impl FnOnce(&mut Config)) {
        if self.save(change) {
            cx.services.events.push(AppEvent::AppearanceChanged);
        }
    }

    /// Scrolls to `section`, from the menu or a note's link, leaving the search; or opens its
    /// page when the sections are pages of their own.
    fn open(&mut self, ctx: &egui::Context, section: Section) {
        if self.only.is_some() || self.compact {
            self.push = Some(section);
            return;
        }
        self.section = section;
        self.scroll_to = Some(section);
        self.arriving = Some((section, ctx.input(|input| input.time)));
        self.search.text.clear();
    }

    /// Marks the section at the top of the column, `top`, in the menu; after a menu entry, its
    /// section until the scroll has brought it there (or stopped short of it for a while).
    fn follow(&mut self, ctx: &egui::Context, top: Section) {
        if let Some((section, since)) = self.arriving {
            let now = ctx.input(|input| input.time);
            if top == section || now - since > ARRIVAL_WAIT {
                self.arriving = None;
            }
        }
        let marked = self.arriving.map_or(top, |(section, _)| section);
        self.section = marked;
    }

    /// Drops the image cache's memory now and deletes its folder, which a large cache with many
    /// posters in it can take a moment to do: the delete runs on a blocking thread and the page
    /// says how it went. Images reload from the server as pages ask for them again.
    fn clear_image_cache(&mut self, cx: &mut PageCx) {
        cx.services.images.clear_memory();
        let dir = config::cache_dir().join("images");
        self.job = Some(Task::spawn(cx.ctx, async move {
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
    fn open_logs(&mut self, cx: &mut PageCx) {
        let dir = config::log_dir();
        self.job = Some(Task::spawn(cx.ctx, async move {
            let opened = tokio::task::spawn_blocking(move || open_folder(&dir)).await;
            Job::Opened(match opened {
                Ok(result) => result,
                Err(err) => Err(std::io::Error::other(err)),
            })
        }));
    }

    /// Asks the server whether LAPSE is there and this account may sync. The Subtitle sync section
    /// starts it when it comes on screen, and its *Check again* button asks again.
    fn check_lapse(&mut self, cx: &mut PageCx) {
        if self.lapse.checking() {
            return;
        }
        let client = cx.services.session.client.clone();
        self.lapse = Lapse::Checking(Task::spawn(cx.ctx, async move { client.lapse_access().await }));
    }

    /// Takes in the access answer. A missing plugin or an account with no access is an ordinary
    /// state, not a toast; other failures go through `Services::handle_error`, which ends a
    /// session whose token the server rejected.
    fn poll_lapse(&mut self, cx: &mut PageCx) {
        let Some(result) = (match &mut self.lapse {
            Lapse::Checking(task) => task.poll(),
            _ => None,
        }) else {
            return;
        };
        self.lapse = match result {
            Ok(access) if access.can_edit_subtitles => Lapse::Available,
            Ok(_) => Lapse::NoAccess,
            Err(Error::NotFound) => Lapse::Missing,
            Err(err) => {
                tracing::warn!("couldn't check the LAPSE plugin: {err}");
                cx.services.handle_error(&err);
                Lapse::Failed
            }
        };
    }

    /// Asks the server for its installed plugins. The Integrations sections start it when one
    /// of them comes on screen; Intro Skipper's refresh button asks again.
    fn check_plugins(&mut self, cx: &mut PageCx) {
        if matches!(self.plugins, Plugins::Loading(_)) {
            return;
        }
        let client = cx.services.session.client.clone();
        self.plugins = Plugins::Loading(Task::spawn(cx.ctx, async move { client.installed_plugins().await }));
    }

    /// Takes in the plugin list. An account the server won't list plugins for is an ordinary
    /// state (`AdminRequired`), not a toast; other failures go through `Services::handle_error`,
    /// which ends a session whose token the server rejected.
    fn poll_plugins(&mut self, cx: &mut PageCx) {
        let Some(result) = (match &mut self.plugins {
            Plugins::Loading(task) => task.poll(),
            _ => None,
        }) else {
            return;
        };
        self.plugins = match result {
            Ok(plugins) => Plugins::Ready(plugins),
            Err(Error::Forbidden) => Plugins::AdminRequired,
            Err(err) => {
                tracing::warn!("couldn't list the server's plugins: {err}");
                cx.services.handle_error(&err);
                Plugins::Failed
            }
        };
    }

    /// The LAPSE status row: what the check found and *Check again*, which is disabled while it
    /// runs.
    fn lapse_status(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let row = subtitle_sync_row();
        if !self.search.shows(&row) {
            return;
        }
        let tokens = theme::tokens_of(ui);
        let colour = match self.lapse {
            Lapse::Available => tokens.success,
            Lapse::Failed => tokens.danger,
            _ => tokens.ink_muted,
        };
        let status = self.lapse.text();
        let busy = self.lapse.checking();
        let mut again = false;
        self::row(ui, row, None, Control { width: PICKER_W }, |ui| {
            ui.allocate_ui_with_layout(vec2(PICKER_W, 0.), egui::Layout::right_to_left(Align::Center), |ui| {
                let label = tr!("settings-subtitle-sync-check-again");
                ui.add_enabled_ui(!busy, |ui| {
                    again = RoundButton::icon(ICON_REFRESH, &label)
                        .size(30., 18.)
                        .tooltip(&label)
                        .show(ui)
                        .clicked();
                });
                ui.add_space(SPACE.sm);
                ui.label(RichText::new(status.as_str()).font(text::font(ui, "sm")).color(colour));
            });
        });
        if again {
            self.check_lapse(cx);
        }
    }

    /// The setup guide, only while the server is missing the plugin. Once it is available the
    /// status row is enough; an account without access can ask its administrator to enable it.
    fn lapse_guide(&mut self, ui: &mut Ui) {
        if !matches!(self.lapse, Lapse::Missing) {
            return;
        }
        let row = subtitle_sync_guide_row();
        if !self.search.shows(&row) {
            return;
        }
        self::row(ui, row, None, Control { width: PICKER_W }, |ui| {
            ui.hyperlink_to(
                tr!("settings-subtitle-sync-guide-open"),
                crate::views::subtitle_sync::LAPSE_GUIDE,
            );
        });
    }

    /// The outcome of [`SettingsPage::job`], as a toast.
    fn report_job(&mut self, cx: &mut PageCx) {
        let Some(job) = self.job.as_mut().and_then(Task::poll) else {
            return;
        };
        self.job = None;
        match job {
            Job::Cleared(Ok(())) => cx.services.toast(Toast::success(tr!("settings-image-cache-cleared"))),
            Job::Cleared(Err(err)) => {
                tracing::warn!("clearing the image cache failed: {err}");
                cx.services.toast(Toast::error(tr!("settings-image-cache-failed")));
            }
            Job::Opened(Ok(())) => {}
            Job::Opened(Err(err)) => {
                tracing::warn!("couldn't open {}: {err}", config::log_dir().display());
                let folder = config::log_dir().display().to_string();
                cx.services
                    .toast(Toast::error(tr!("settings-logs-folder-failed", path = folder)));
            }
        }
    }
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self::new()
    }
}

impl Page for SettingsPage {
    fn title(&self) -> String {
        Self::title_for(self.only)
    }

    /// The tests' way to type into the field without a keyboard.
    #[cfg(test)]
    fn set_test_search(&mut self, text: &str) {
        self.search.text = text.to_owned();
    }

    /// The page's own search field takes the keyboard (Ctrl/Cmd+F, the bar's Search): the list of
    /// sections on a phone or the desktop's, and none on a section's own page.
    fn focus_search_field(&mut self, ctx: &egui::Context) -> bool {
        if self.only.is_some() {
            return false;
        }
        self.want_field_focus = true;
        ctx.request_repaint();
        true
    }

    fn show(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        self.pickers.begin_frame(cx.ctx);
        self.report_job(cx);
        if std::mem::take(&mut self.unsaved) {
            cx.services.toast(Toast::error(tr!("settings-config-save-failed")));
        }
        self.server.tick(cx);
        self.poll_plugins(cx);

        // The menu and the sections side by side on the backdrop, with no line between them:
        // the sections' surfaces set the column apart. Drawn in that order, so Tab goes through
        // the menu before the sections' controls.
        let rect = ui.available_rect_before_wrap();
        self.compact = crate::layout::compact(ui.ctx());
        // A section's own page, and a phone's: the list of sections, or what a search finds in
        // them.
        if self.only.is_some() || self.compact {
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                if self.only.is_none() && !self.search.active() {
                    self.list(ui, cx);
                } else {
                    self.content(ui, cx, None);
                }
            });
            ui.advance_cursor_after_rect(rect);
            if let Some(section) = self.push.take()
                && self.only != Some(section)
            {
                cx.nav.push(NavRequest::Push(Route::SettingsSection(section)));
            }
            return;
        }
        self.spotlight(ui, cx, rect);
        ui.advance_cursor_after_rect(rect);
    }
}

impl SettingsPage {
    /// The desktop's page, Spotlight's: the brand wash across the window, then, centred once the
    /// window is wide ([`spotlight_block`]), the title and the search field, the menu, and the
    /// column of rows.
    fn spotlight(&mut self, ui: &mut Ui, cx: &mut PageCx, rect: Rect) {
        let tokens = theme::tokens_of(ui);
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), BAND_H));
        ui.painter().add(backdrop::gradient(
            band,
            tokens.brand.gamma_multiply(BAND_ALPHA),
            Color32::TRANSPARENT,
        ));
        let window = rect;
        let rect = spotlight_block(rect);
        let right = rect.right() - SPOT_SIDE;
        let gap = (right - rect.left() - MENU_X - MENU_W - COLUMN_READABLE_W).clamp(MENU_GAP_MIN, MENU_GAP);
        let left = rect.left() + MENU_X + MENU_W + gap;
        let column_w = column_width((right - left).max(0.));

        // The title heads the column, over the sections it names.
        let title = RichText::new(self.title())
            .font(egui::FontId::proportional(38.))
            .color(tokens.ink);
        let title_rect = Rect::from_min_size(pos2(left, rect.top() + TITLE_Y), vec2((right - left).max(0.), 48.));
        ui.scope_builder(UiBuilder::new().max_rect(title_rect), |ui| ui.label(title));
        let top = rect.top() + SPOT_TOP;
        let bottom = (rect.bottom() - PAGE_PADDING).max(top);

        let menu = Rect::from_min_max(
            pos2(rect.left() + MENU_X, top),
            pos2(rect.left() + MENU_X + MENU_W, bottom),
        );
        ui.scope_builder(UiBuilder::new().max_rect(menu), |ui| self.menu(ui));
        let rule = Stroke::new(1., tokens.surface_border);
        ui.painter().vline(rect.left() + RULE_X, top..=bottom, rule);
        // The scroll area runs on to the window's right edge, so its scroll bar sits there rather
        // than against the rows' controls, and the wheel scrolls the column anywhere right of the
        // menu.
        let area = Rect::from_min_max(pos2(left - BLEED, top), pos2(window.right(), rect.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            self.content(ui, cx, Some(column_w));
        });
        self.search_field(ui, rect);
    }

    /// The search field: a pill 42 tall over the menu it filters, as wide as the menu and level
    /// with the title, with the search icon in it and a clear button while it has text. Esc clears
    /// it and gives the keyboard back.
    fn search_field(&mut self, ui: &mut Ui, rect: Rect) {
        let pill = Rect::from_min_size(
            pos2(rect.left() + MENU_X, rect.top() + TITLE_Y + 4.),
            vec2(MENU_W, SEARCH_H),
        );
        let hint = tr!("shell-search-page", page = self.title().to_lowercase());
        self.search_in(ui, pill, &hint);
    }

    /// A phone's top of the list (and of what a search finds there): the title at 34, then the
    /// search field across the page, 44 tall, a pill, the search icon in it and a clear button
    /// while it has text.
    fn phone_search_field(&mut self, ui: &mut Ui) {
        ui.label(label::page_title(ui, self.title()));
        ui.add_space(PHONE_TITLE_GAP);
        let pill = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), PHONE_FIELD_H));
        ui.allocate_rect(pill, Sense::hover());
        let hint = tr!("shell-search-page", page = self.title().to_lowercase());
        self.search_in(ui, pill, &hint);
        ui.add_space(PHONE_FIELD_GAP);
    }

    /// The field drawn in `pill`, its keys read before it draws: Esc clears it and gives the
    /// keyboard back. It takes the keyboard when `want_field_focus` asks (Ctrl/Cmd+F and the
    /// bar's Search).
    fn search_in(&mut self, ui: &mut Ui, pill: Rect, hint: &str) {
        let ctx = ui.ctx().clone();
        let id = field_id();
        if ctx.memory(|memory| memory.has_focus(id))
            && crate::keys::take_exact(&ctx, egui::Modifiers::NONE, egui::Key::Escape)
        {
            self.search.text.clear();
            ctx.memory_mut(|memory| memory.surrender_focus(id));
        }
        let field::Searched { response, cleared } =
            field::search(ui, id, pill, &mut self.search.text, hint, &field::SEARCH_INLINE);
        if cleared {
            self.search.text.clear();
            self.want_field_focus = true;
        }
        if std::mem::take(&mut self.want_field_focus) {
            response.request_focus();
        }
    }

    /// The three groups of sections (this device, integrations, the server account), as
    /// Spotlight's menu: an overline per store, then a row per section with its icon, its name
    /// over what it holds, and the open one on `inset_hover`.
    fn menu(&mut self, ui: &mut Ui) {
        let searching = self.search.active();
        // The rows only matter while they're being searched through.
        let rows = searching.then(all_rows);
        egui::ScrollArea::vertical()
            .id_salt("settings_menu")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = SPACE.xs;
                for (index, store) in Store::ALL.into_iter().enumerate() {
                    if index > 0 {
                        ui.add_space(SPACE.lg);
                    }
                    menu_heading(ui, store, 16.);
                    for section in Section::shown().filter(|section| section.store() == store) {
                        let matches = rows.as_deref().map(|rows| self.search.matches(section, rows));
                        let selected = !searching && self.section == section;
                        if menu_entry(ui, section, selected, matches).clicked() {
                            self.open(ui.ctx(), section);
                        }
                    }
                }
            });
    }

    /// A phone's list of sections, by store: an overline, then each section as a row of its icon,
    /// its name and a chevron, opening its own page.
    fn list(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let area = egui::ScrollArea::vertical()
            .id_salt("settings_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let side = crate::layout::side(ui.ctx());
                egui::Frame::NONE
                    .inner_margin(egui::Margin {
                        left: side as i8,
                        right: side as i8,
                        top: (PHONE_TOP_PAD + crate::layout::bar_room(ui.ctx())) as i8,
                        bottom: (PAGE_PADDING + crate::layout::page_end(ui.ctx())) as i8,
                    })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.;
                        self.phone_search_field(ui);
                        for (index, store) in Store::ALL.into_iter().enumerate() {
                            if index > 0 {
                                ui.add_space(PHONE_STORE_GAP);
                            }
                            ui.label(label::overline(ui, &store.title()));
                            let sections: Vec<Section> =
                                Section::shown().filter(|section| section.store() == store).collect();
                            for (index, &section) in sections.iter().enumerate() {
                                let last = index + 1 == sections.len();
                                if section_entry(ui, section, last).clicked() {
                                    cx.nav.push(NavRequest::Push(Route::SettingsSection(section)));
                                }
                            }
                        }
                    });
            });
        if crate::layout::solid_bar(ui.ctx()) {
            backdrop::note_scroll(ui, &area);
        } else {
            backdrop::scroll_edge(ui, &area);
        }
    }

    /// The column of sections, scrolling under the top bar. A search's results keep a scroll
    /// position of their own, so leaving the search puts the column back where it was.
    ///
    /// On the desktop `spotlight` is the column's width: the rows sit straight on the backdrop
    /// in it, with room round it for a highlighted row to overhang.
    fn content(&mut self, ui: &mut Ui, cx: &mut PageCx, spotlight: Option<f32>) {
        let searching = self.search.active();
        let area = egui::ScrollArea::vertical()
            .id_salt(("settings_content", searching))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let viewport = ui.clip_rect();
                let full = ui.available_width();
                let (column, side) = match spotlight {
                    // Against the area's left, past the room a highlighted row overhangs by.
                    Some(column) => (column.min((full - BLEED).max(0.)), BLEED),
                    None => {
                        let column = (full - 2. * crate::layout::side(ui.ctx())).clamp(0., CONTENT_W);
                        (column, ((full - column) * 0.5).max(0.))
                    }
                };
                let pad = if spotlight.is_some() {
                    SPOT_TOP_PAD
                } else {
                    // A phone's top row floats over the page: a section's own page (or what a
                    // search finds) gives it its room at the top, where the page's own scroll
                    // takes it away.
                    PHONE_TOP_PAD + crate::layout::bar_room(ui.ctx())
                };
                // A nested `vertical` Ui, not `with_layout` around the whole column: a frame's
                // contents lay out the way its parent does, and they have to stack downwards.
                ui.horizontal_top(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(column);
                        ui.add_space(pad);
                        if spotlight.is_none() && self.only.is_none() {
                            self.phone_search_field(ui);
                        }
                        let starts = self.sections(ui, cx, pad, spotlight.is_some());
                        ui.add_space(PAGE_PADDING + crate::layout::page_end(ui.ctx()));
                        if searching {
                            return;
                        }
                        // Room under the last section for it to scroll to the top too, so its
                        // menu entry can bring it there and the menu then marks it.
                        if let Some(&(_, last)) = starts.last() {
                            let below = ui.cursor().top() - last;
                            ui.add_space((viewport.height() - below).max(0.));
                        }
                        let top = starts
                            .iter()
                            .rev()
                            .find(|(_, start)| *start <= viewport.top() + TOP_SLACK)
                            .or(starts.first())
                            .map(|&(section, _)| section);
                        if let Some(top) = top {
                            self.follow(ui.ctx(), top);
                        }
                    });
                });
            });
        // Spotlight's title, search field and menu stay put above and beside the column, so the
        // room the floating bar would give back as it slides away is never used: the column's
        // scroll doesn't hide it. A phone's solid bar already draws its hairline under the title;
        // without one the floating row's line comes in with the scroll.
        if spotlight.is_none() {
            if crate::layout::solid_bar(ui.ctx()) {
                backdrop::note_scroll(ui, &area);
            } else {
                backdrop::scroll_edge(ui, &area);
            }
        }
    }

    /// Every section with a row the search finds (all of them without a search), and the
    /// section a menu entry asked for scrolled to the top. The first server section says what
    /// keeping them on the server means. Returns where each section starts: the page's padding
    /// above the first one, otherwise the gap above its title.
    fn sections(&mut self, ui: &mut Ui, cx: &mut PageCx, pad: f32, spotlight: bool) -> Vec<(Section, f32)> {
        // The rows only matter while they're being searched through.
        let rows = self.search.active().then(all_rows);
        let found: Vec<Section> = Section::shown()
            .filter(|&section| self.only.is_none_or(|only| only == section))
            .filter(|&section| {
                rows.as_deref()
                    .is_none_or(|rows| self.search.matches(section, rows) > 0)
            })
            .collect();
        let mut starts = Vec::with_capacity(found.len());
        if found.is_empty() {
            let message = tr!("settings-no-match", query = self.search.text.trim());
            ui.label(label::muted(ui, message));
            return starts;
        }
        let mut store = None;
        for (index, section) in found.into_iter().enumerate() {
            let start = if index == 0 {
                ui.cursor().top() - pad
            } else {
                // The heading is what a scroll brings to the top, with no gap above it.
                ui.add_space(SPOT_SECTION_GAP);
                ui.cursor().top()
            };
            let first_of_store = store != Some(section.store());
            store = Some(section.store());
            self.spotlight_heading(ui, cx, section, first_of_store);
            ui.add_space(if spotlight { SPOT_HEADING_GAP } else { PHONE_HEADING_GAP });
            self.section(ui, cx, section);
            starts.push((section, start));
            if self.scroll_to == Some(section) {
                self.scroll_to = None;
                // A section brought to the top of a page under the floating bar keeps the bar's
                // room, so its heading lands below the bar rather than under it.
                let room = if spotlight {
                    0.
                } else {
                    crate::layout::bar_room(ui.ctx())
                };
                let anchor = Rect::from_min_size(pos2(ui.min_rect().left(), start - room), vec2(1., 1.));
                ui.scroll_to_rect(anchor, Some(Align::TOP));
            }
        }
        starts
    }

    /// A section's heading, the desktop's and a phone's: its icon on a disc, its name at 2xl and
    /// the store as a pill, so device settings, integrations and the server account can't be
    /// mistaken for each other, and, on the first section of each group, the one thing the pill
    /// can't say ([`kept_line`], with how saving to the server is going, for the server's).
    fn spotlight_heading(&self, ui: &mut Ui, cx: &PageCx, section: Section, explain: bool) {
        let tokens = theme::tokens_of(ui);
        let store = section.store();
        let store_title = store.title();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            let (disc, _) = ui.allocate_exact_size(vec2(DISC, DISC), Sense::hover());
            ui.painter().circle_filled(disc.center(), DISC / 2., tokens.inset_hover);
            round_button::glyph(ui, disc.center(), section.icon(), DISC * 0.5, tokens.brand);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = SPACE.xxs;
                // Wrapped, so a narrow tablet's column puts the store's tag under a long name
                // rather than widening the column past the window.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    ui.add(
                        egui::Label::new(
                            RichText::new(section.title())
                                .font(text::font(ui, "2xl"))
                                .color(tokens.ink),
                        )
                        .truncate(),
                    );
                    pill::icon_tag(ui, store.icon(), &store_title);
                });
                if let Some(line) = kept_line(store).filter(|_| explain) {
                    ui.label(label::muted(ui, line));
                }
                if store == Store::Server
                    && let Some(status) = self.server.status(cx.services.config_saves.busy())
                {
                    ui.label(label::muted(ui, status));
                }
            });
        });
    }

    /// A section's rows.
    fn section(&mut self, ui: &mut Ui, cx: &mut PageCx, section: Section) {
        rows(ui, |ui| match section {
            Section::Appearance => self.appearance(ui, cx),
            Section::Playback => self.playback(ui, cx),
            Section::TrackLanguages => self.track_languages(ui),
            Section::Audio => self.audio(ui, cx),
            Section::Subtitles => self.subtitles(ui, cx),
            Section::Downloads => self.downloads(ui, cx),
            Section::Storage => self.storage(ui, cx),
            Section::About => self.about(ui),
            Section::SubtitleSync => self.subtitle_sync_section(ui, cx),
            Section::IntroSkipper => self.intro_skipper(ui, cx),
            Section::Account => self.account(ui, cx),
            Section::Languages => self.languages(ui, cx),
            Section::Home => self.home(ui, cx),
        });
    }

    fn appearance(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let current = self.config.theme;
        let default = Some(ThemePreference::default());
        let picked = self.pickers.choose(
            ui,
            &self.search,
            theme_row(),
            "settings_theme",
            &themes(),
            current,
            default,
        );
        if let Some(edit) = picked {
            self.save_appearance(cx, |config| config.theme = edit.or_unset().unwrap_or_default());
        }

        // `None` follows the system, whose size can differ from 100 %.
        let scale = format!("{:.0}", theme::system_text_scale() * 100.);
        let system = tr!("settings-text-size-system", scale = scale);
        let text_sizes: Vec<(Option<u16>, String)> = std::iter::once((None, system))
            .chain(
                theme::TEXT_SIZES
                    .iter()
                    .map(|&percent| (Some(percent), format!("{percent}%"))),
            )
            .collect();
        let current = self.config.text_size;
        let picked = self.pickers.choose(
            ui,
            &self.search,
            text_size_row(),
            "settings_text_size",
            &text_sizes,
            current,
            Some(None),
        );
        if let Some(edit) = picked {
            self.save_appearance(cx, |config| config.text_size = edit.or_unset().flatten());
        }

        let current = self.config.animations.unwrap_or(true);
        if let Some(edit) = toggle(ui, &self.search, animations_row(), current, Some(true)) {
            self.save_appearance(cx, |config| config.animations = edit.or_unset());
        }

        let current = self.config.hide_spoilers.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, spoilers_row(), current, Some(false)) {
            let hide = edit.or_unset();
            self.save(|config| config.hide_spoilers = hide);
            crate::spoilers::set(cx.ctx, hide.unwrap_or(false));
        }

        // Each language by its own name; following the system says which one that is.
        let system = tr!("settings-language-system", language = i18n::Language::system().name());
        let languages: Vec<(Option<i18n::Language>, String)> = std::iter::once((None, system))
            .chain(i18n::Language::ALL.map(|language| (Some(language), language.name().to_owned())))
            .collect();
        let current = self.config.language;
        let picked = self.pickers.choose(
            ui,
            &self.search,
            language_row(),
            "settings_language",
            &languages,
            current,
            Some(None),
        );
        if let Some(edit) = picked {
            self.save_appearance(cx, |config| config.language = edit.or_unset().flatten());
        }
    }

    fn playback(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let current = self.config.autoplay_next_episode.unwrap_or(true);
        if let Some(edit) = toggle(ui, &self.search, autoplay_row(), current, Some(true)) {
            self.save(|config| config.autoplay_next_episode = edit.or_unset());
        }

        let steps: Vec<(u32, String)> = SEEK_STEPS
            .iter()
            .map(|&seconds| (seconds, format!("{seconds} s")))
            .collect();
        let current = self
            .config
            .seek_step
            .filter(|s| SEEK_STEPS.contains(s))
            .unwrap_or(DEFAULT_SEEK_STEP);
        let picked = self.pickers.choose(
            ui,
            &self.search,
            seek_step_row(),
            "settings_seek_step",
            &steps,
            current,
            Some(DEFAULT_SEEK_STEP),
        );
        if let Some(edit) = picked {
            let seconds = edit.or_unset().filter(|&seconds| seconds != DEFAULT_SEEK_STEP);
            self.save(|config| config.seek_step = seconds);
            cx.services.playback.set_seek_step(seconds);
        }

        let speeds: Vec<(f64, String)> = Adjustments::SPEEDS
            .iter()
            .map(|&speed| (speed, speed_text(speed)))
            .collect();
        let current = self.config.default_speed.unwrap_or(1.);
        let picked = self.pickers.choose(
            ui,
            &self.search,
            default_speed_row(),
            "settings_default_speed",
            &speeds,
            current,
            Some(1.),
        );
        if let Some(edit) = picked {
            let speed = edit.or_unset().filter(|&speed| speed != 1.);
            self.save(|config| config.default_speed = speed);
            cx.services.playback.set_default_speed(speed.unwrap_or(1.));
        }

        // `AUTOMATIC` measures the connection before playing instead.
        let bitrates: Vec<(i32, String)> = std::iter::once((AUTOMATIC, tr!("settings-bitrate-auto-measured")))
            .chain(BITRATES_MBPS.iter().map(|&mbps| match mbps {
                0 => (mbps, tr!("settings-bitrate-unlimited")),
                mbps => (mbps, format!("{mbps} Mbit/s")),
            }))
            .collect();
        let current = bitrate_choice(&self.config);
        let default = Some(bitrate_choice(&Config::default()));
        let picked = self.pickers.choose(
            ui,
            &self.search,
            bitrate_row(),
            "settings_bitrate",
            &bitrates,
            current,
            default,
        );
        match picked {
            Some(Edit::Set(mbps)) => {
                self.save(|config| apply_bitrate(config, mbps));
            }
            Some(Edit::Default) => {
                self.save(|config| {
                    config.automatic_bitrate = None;
                    config.max_streaming_bitrate = None;
                });
            }
            None => {}
        }

        // 0 leaves it to the TV.
        let cast_bitrates: Vec<(i32, String)> = BITRATES_MBPS
            .iter()
            .map(|&mbps| match mbps {
                0 => (mbps, tr!("settings-bitrate-auto")),
                mbps => (mbps, format!("{mbps} Mbit/s")),
            })
            .collect();
        let current = self.config.cast_max_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32);
        let picked = self.pickers.choose(
            ui,
            &self.search,
            cast_bitrate_row(),
            "settings_cast_bitrate",
            &cast_bitrates,
            current,
            Some(0),
        );
        if let Some(edit) = picked {
            let bitrate = match edit {
                Edit::Set(mbps) if mbps > 0 => Some(mbps as u64 * 1_000_000),
                Edit::Set(_) | Edit::Default => None,
            };
            if self.save(|config| config.cast_max_bitrate = bitrate) {
                cx.services.cast.set_max_bitrate(bitrate);
            }
        }

        let current = self.config.prefer_hevc.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, hevc_row(), current, Some(false)) {
            self.save(|config| config.prefer_hevc = edit.or_unset());
        }

        let current = self.config.prefer_av1.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, av1_row(), current, Some(false)) {
            self.save(|config| config.prefer_av1 = edit.or_unset());
        }

        // Only Android has a second player.
        if !cfg!(target_os = "android") {
            return;
        }
        let current = self.config.android_player.unwrap_or_default();
        let picked = self.pickers.choose(
            ui,
            &self.search,
            player_row(),
            "settings_player",
            &PLAYERS,
            current,
            Some(AndroidPlayer::default()),
        );
        if let Some(edit) = picked {
            self.save(|config| config.android_player = edit.or_unset());
        }
    }

    fn audio(&mut self, ui: &mut Ui, _cx: &mut PageCx) {
        // Asked once per visit, and only when the section is on screen: the list is mpv's, which
        // runs in a process of its own, and every section is in the one column.
        let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 1.));
        if matches!(self.devices, Devices::Unasked) && ui.is_rect_visible(top) {
            self.devices = if cfg!(test) {
                #[cfg(test)]
                DEVICES_ASKED.with(|asked| asked.set(asked.get() + 1));
                Devices::Ready(Vec::new())
            } else {
                Devices::Loading(Task::spawn(ui.ctx(), player::list_audio_devices()))
            };
        }
        if let Devices::Loading(task) = &mut self.devices
            && let Some(result) = task.poll()
        {
            self.devices = match result {
                Ok(devices) => Devices::Ready(devices),
                Err(err) => {
                    tracing::warn!("couldn't list the audio devices: {err}");
                    Devices::Ready(Vec::new())
                }
            };
        }

        // Automatic first, then what mpv found. A saved device that's gone stays listed, so the
        // picker shows what's saved; playback goes to Automatic without it.
        let saved = self.config.audio_device.clone();
        let mut choices: Vec<(Option<&str>, String)> = vec![(None, tr!("settings-audio-device-auto"))];
        if let Devices::Ready(devices) = &self.devices {
            choices.extend(
                devices
                    .iter()
                    .map(|device| (Some(device.name.as_str()), device.description.clone())),
            );
            if let Some(name) = saved.as_deref()
                && !devices.iter().any(|device| device.name == name)
            {
                choices.push((Some(name), tr!("settings-audio-device-missing", name = name)));
            }
        } else if let Some(name) = saved.as_deref() {
            choices.push((Some(name), name.to_owned()));
        }
        let picked = self.pickers.choose(
            ui,
            &self.search,
            audio_device_row(),
            "settings_audio_device",
            &choices,
            saved.as_deref(),
            Some(None),
        );
        if let Some(edit) = picked {
            let device = edit.or_unset().flatten().map(str::to_owned);
            self.save(|config| config.audio_device = device);
        }

        let channels = [
            (player::Channels::Auto, tr!("settings-audio-channels-auto")),
            (player::Channels::Stereo, tr!("settings-audio-channels-stereo")),
            (player::Channels::Surround5_1, "5.1".to_owned()),
            (player::Channels::Surround7_1, "7.1".to_owned()),
        ];
        let current = self.config.audio_channels.unwrap_or_default();
        let picked = self.pickers.choose(
            ui,
            &self.search,
            audio_channels_row(),
            "settings_audio_channels",
            &channels,
            current,
            Some(player::Channels::Auto),
        );
        if let Some(edit) = picked {
            self.save(|config| config.audio_channels = edit.or_unset());
        }

        let current = self.config.passthrough_ac3.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, passthrough_ac3_row(), current, Some(false)) {
            self.save(|config| config.passthrough_ac3 = edit.or_unset());
        }

        let current = self.config.passthrough_eac3.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, passthrough_eac3_row(), current, Some(false)) {
            self.save(|config| config.passthrough_eac3 = edit.or_unset());
        }

        let current = self.config.passthrough_dts.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, passthrough_dts_row(), current, Some(false)) {
            self.save(|config| config.passthrough_dts = edit.or_unset());
        }

        let current = self.config.passthrough_dts_hd.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, passthrough_dts_hd_row(), current, Some(false)) {
            self.save(|config| config.passthrough_dts_hd = edit.or_unset());
        }

        let current = self.config.passthrough_truehd.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, passthrough_truehd_row(), current, Some(false)) {
            self.save(|config| config.passthrough_truehd = edit.or_unset());
        }

        let current = self.config.audio_exclusive.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, audio_exclusive_row(), current, Some(false)) {
            self.save(|config| config.audio_exclusive = edit.or_unset());
        }

        let current = self.config.volume_boost.unwrap_or(false);
        if let Some(edit) = toggle(ui, &self.search, volume_boost_row(), current, Some(false)) {
            self.save(|config| config.volume_boost = edit.or_unset());
        }
    }

    /// Optional server plugins. The checks start when a section is on screen, not when Settings
    /// opens: the column draws every section each frame.
    fn subtitle_sync_section(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 1.));
        if matches!(self.lapse, Lapse::Unasked) && ui.is_rect_visible(top) {
            self.check_lapse(cx);
        }
        // Either Integrations section brings the plugin list, which says what Intro Skipper is.
        if matches!(self.plugins, Plugins::Unasked) && ui.is_rect_visible(top) {
            self.check_plugins(cx);
        }
        self.poll_lapse(cx);
        self.lapse_status(ui, cx);
        self.lapse_guide(ui);
        // The corrected track's two device preferences, kept beside the plugin that writes it.
        let current = self.config.subtitle_sync_auto_select.unwrap_or(true);
        if let Some(edit) = toggle(ui, &self.search, subtitle_sync_auto_select_row(), current, Some(true)) {
            self.save(|config| config.subtitle_sync_auto_select = edit.or_unset());
        }

        let current = self.config.subtitle_sync_reset_delay.unwrap_or(true);
        if let Some(edit) = toggle(ui, &self.search, subtitle_sync_reset_delay_row(), current, Some(true)) {
            self.save(|config| config.subtitle_sync_reset_delay = edit.or_unset());
        }
    }

    /// Intro Skipper: whether the server has the plugin that writes the media segments
    /// Tabbyfin already skips with, a way to its server, and what skipping does per kind of
    /// segment (a device preference, saved in the config).
    fn intro_skipper(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let top = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 1.));
        if matches!(self.plugins, Plugins::Unasked) && ui.is_rect_visible(top) {
            self.check_plugins(cx);
        }
        self.intro_skipper_status(ui, cx);
        self.intro_skipper_guide(ui);

        let actions = [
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
            let current = self.config.skip_actions.get(kind);
            let default = Some(SkipActions::default_for(kind));
            let picked = self
                .pickers
                .choose(ui, &self.search, skip_row(kind), id, &actions, current, default);
            if let Some(edit) = picked {
                self.save(|config| config.skip_actions.set(kind, edit.or_unset()));
            }
        }
    }

    /// The Intro Skipper status row: what the check found, *Refresh* to ask again, and *Open
    /// Jellyfin* for the server's web root, where the plugin is installed and configured. The
    /// two buttons share the room [`row`] keeps for an undo button, which this row hasn't got.
    fn intro_skipper_status(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let row = intro_skipper_row();
        if !self.search.shows(&row) {
            return;
        }
        let tokens = theme::tokens_of(ui);
        let status = self.plugins.intro_skipper();
        let colour = match status {
            IntroSkipper::Available => tokens.success,
            IntroSkipper::Failed => tokens.danger,
            _ => tokens.ink_muted,
        };
        let text = status.text();
        let busy = self.plugins.checking();
        let refresh = tr!("settings-intro-skipper-refresh");
        let open = tr!("settings-intro-skipper-open");
        let mut again = false;
        let mut jellyfin = false;
        self::row(
            ui,
            row,
            None,
            Control {
                width: PICKER_W + RESET_W,
            },
            |ui| {
                ui.allocate_ui_with_layout(
                    vec2(PICKER_W + RESET_W, 0.),
                    egui::Layout::right_to_left(Align::Center),
                    |ui| {
                        jellyfin = RoundButton::icon(ICON_OPEN_IN_NEW, &open)
                            .size(30., 18.)
                            .tooltip(&open)
                            .show(ui)
                            .clicked();
                        ui.add_space(SPACE.xs);
                        ui.add_enabled_ui(!busy, |ui| {
                            again = RoundButton::icon(ICON_REFRESH, &refresh)
                                .size(30., 18.)
                                .tooltip(&refresh)
                                .show(ui)
                                .clicked();
                        });
                        ui.add_space(SPACE.sm);
                        ui.label(RichText::new(text.as_str()).font(text::font(ui, "sm")).color(colour));
                    },
                );
            },
        );
        if again {
            self.check_plugins(cx);
        }
        if jellyfin {
            let url = cx.services.session.client.base_url().as_str().to_owned();
            cx.ctx.open_url(egui::OpenUrl::new_tab(url));
        }
    }

    /// Where to install Intro Skipper, only while the server has no plugin: an available one
    /// needs no setup, and the row above already opens the server.
    fn intro_skipper_guide(&mut self, ui: &mut Ui) {
        if self.plugins.intro_skipper() != IntroSkipper::Missing {
            return;
        }
        let row = intro_skipper_guide_row();
        if !self.search.shows(&row) {
            return;
        }
        self::row(ui, row, None, Control { width: PICKER_W }, |ui| {
            ui.hyperlink_to(tr!("settings-intro-skipper-guide-open"), INTRO_SKIPPER_GUIDE);
        });
    }

    fn subtitles(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        note(ui, &self.search, subtitles_note_row(), None);

        let current = self.config.subtitle_color.unwrap_or_default();
        let picked = self.pickers.choose(
            ui,
            &self.search,
            subtitle_color_row(),
            "settings_subtitle_color",
            &subtitle_colors(),
            current,
            Some(SubtitleColor::default()),
        );
        if let Some(edit) = picked {
            self.save(|config| config.subtitle_color = edit.or_unset());
        }

        let current = self.config.subtitle_style.unwrap_or_default();
        let picked = self.pickers.choose(
            ui,
            &self.search,
            subtitle_style_row(),
            "settings_subtitle_style",
            &subtitle_styles(),
            current,
            Some(SubtitleStyle::default()),
        );
        if let Some(edit) = picked {
            self.save(|config| config.subtitle_style = edit.or_unset());
        }

        // A size set in the player that isn't one of the steps here is listed too.
        let current = self.config.subtitle_scale.unwrap_or(1.);
        let scales: Vec<(f64, String)> = subtitle_scales(current)
            .into_iter()
            .map(|scale| (scale, format!("{:.0} %", scale * 100.)))
            .collect();
        let picked = self.pickers.choose(
            ui,
            &self.search,
            subtitle_size_row(),
            "settings_subtitle_size",
            &scales,
            current,
            Some(1.),
        );
        if let Some(edit) = picked {
            let scale = edit.or_unset().unwrap_or(1.);
            if self.save(|config| config.subtitle_scale = Some(scale).filter(|&scale| scale != 1.)) {
                cx.services.playback.set_subtitle_scale(scale);
            }
        }

        // A position set in the player that isn't one of the steps here is listed too.
        let current = self.config.subtitle_position.unwrap_or(Adjustments::BOTTOM);
        let positions: Vec<(u8, String)> = subtitle_positions(current)
            .into_iter()
            .map(|position| (position, subtitle_position_label(position)))
            .collect();
        let picked = self.pickers.choose(
            ui,
            &self.search,
            subtitle_position_row(),
            "settings_subtitle_position",
            &positions,
            current,
            Some(Adjustments::BOTTOM),
        );
        if let Some(edit) = picked {
            let position = edit.or_unset().unwrap_or(Adjustments::BOTTOM);
            self.save(|config| config.subtitle_position = Some(position).filter(|&p| p != Adjustments::BOTTOM));
            cx.services.playback.set_subtitle_position(position);
        }
    }

    fn downloads(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let current = self.config.download_wifi_only.unwrap_or(true);
        if let Some(edit) = toggle(ui, &self.search, wifi_only_row(), current, Some(true)) {
            let wifi_only = edit.or_unset();
            if self.save(|config| config.download_wifi_only = wifi_only) {
                cx.services.downloads.set_wifi_only(wifi_only.unwrap_or(true));
            }
        }
        if self.search.shows(&downloads_folder_row()) {
            let folder = config::downloads_dir().display().to_string();
            row_with_folder(
                ui,
                downloads_folder_row(),
                Some(&folder),
                None,
                Control::default(),
                |_| {},
            );
        }
    }

    fn storage(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        // Nothing to save for these two, so the row shows its folder instead of a default.
        let busy = self.job.is_some();
        if self.search.shows(&image_cache_row()) {
            let images = config::cache_dir().join("images").display().to_string();
            let mut clear = false;
            let spec = Control { width: ROW_BUTTON_W };
            row_with_folder(ui, image_cache_row(), Some(&images), None, spec, |ui| {
                clear = button::quiet(ui, &tr!("settings-clear"), ROW_BUTTON_W, ready(busy), Focus::Tab).clicked();
            });
            if clear {
                self.clear_image_cache(cx);
            }
        }

        if self.search.shows(&logs_row()) {
            let logs = config::log_dir().display().to_string();
            let mut open = false;
            let spec = Control { width: ROW_BUTTON_W };
            row_with_folder(ui, logs_row(), Some(&logs), None, spec, |ui| {
                open = button::quiet(ui, &tr!("settings-open-folder"), ROW_BUTTON_W, ready(busy), Focus::Tab).clicked();
            });
            if open {
                self.open_logs(cx);
            }
        }
    }

    fn about(&mut self, ui: &mut Ui) {
        info(ui, &self.search, version_row(), env!("CARGO_PKG_VERSION"));

        // The store updates the app on Android, so there's no check to turn off.
        if cfg!(target_os = "android") {
            return;
        }
        let current = self.config.check_for_updates.unwrap_or(true);
        if let Some(edit) = toggle(ui, &self.search, check_for_updates_row(), current, Some(true)) {
            self.save(|config| config.check_for_updates = edit.or_unset());
        }
    }

    fn account(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let session = &cx.services.session;
        // Who's signed in, as the sign-in screen lists accounts: one row for the user, the
        // server and its address, found by a search for any of the three.
        if [user_row(), server_row(), address_row()]
            .iter()
            .any(|row| self.search.shows(row))
        {
            let server = session.server.server_name.clone().unwrap_or_else(|| "Jellyfin".into());
            let address = session.client.base_url().as_str().trim_end_matches('/').to_owned();
            let subtitle = format!("{server} · {address}");
            let user = session.user.name.as_str();
            let label = tr!("settings-signed-in-as", user = user, server = subtitle.as_str());
            let names = [session.user.name.as_str()];
            ui.add_space(ROW_PAD);
            AvatarRow::new(&names, &session.user.name, &subtitle, &label).show(ui, false);
            ui.add_space(ROW_PAD);
            rule(ui);
        }
        let version = session.server.version.clone().unwrap_or_else(|| "?".into());
        info(ui, &self.search, server_version_row(), &version);
    }

    fn track_languages(&mut self, ui: &mut Ui) {
        let prefs = self.config.track_languages.clone();
        let known = prefs.known.as_deref().unwrap_or_default();
        let saved = TRACK_MEDIA.iter().flat_map(|&kind| {
            let defaults = prefs.defaults(kind);
            [&defaults.audio, &defaults.subtitles]
                .into_iter()
                .filter_map(|pref| match pref {
                    Some(Preference::Language(code)) => Some(code.as_str()),
                    _ => None,
                })
        });
        let languages = track_languages::choices(known, saved);
        let setting = known_languages_row();
        if self.search.shows(&setting) {
            let name = setting.label.clone();
            let menu = ui.make_persistent_id("settings_known_languages");
            if PopupMenu::is_open(ui.ctx(), menu) {
                if self.known_languages_menu.is_none() {
                    self.known_languages_menu = Some(KnownLanguageMenu {
                        choices: languages
                            .iter()
                            .map(|&(code, label)| (code.to_owned(), label.to_owned()))
                            .collect(),
                        known_count: known.len(),
                    });
                }
            } else {
                self.known_languages_menu = None;
            }
            row(ui, setting, None, Control { width: PICKER_W }, |ui| {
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
                let entries = if let Some(menu) = &self.known_languages_menu {
                    known_language_entries(
                        menu.choices.iter().map(|(code, label)| (code.as_str(), label.as_str())),
                        known,
                        menu.known_count,
                    )
                } else {
                    known_language_entries(languages.iter().copied(), known, known.len())
                };
                let (response, picked) = select::toggling(ui, menu, PICKER_W, &name, &summary, &entries, true);
                response.on_hover_text(summary);
                if let Some(index) = picked {
                    let code = if let Some(menu) = &self.known_languages_menu {
                        menu.choices[index].0.clone()
                    } else {
                        languages[index].0.to_owned()
                    };
                    self.save(|config| {
                        let known = config.track_languages.known.get_or_insert_default();
                        if let Some(index) = known.iter().position(|known| known == &code) {
                            known.remove(index);
                        } else {
                            known.push(code);
                        }
                    });
                }
            });
        }
        if note(ui, &self.search, track_languages_note_row(), Some(Section::Languages)) {
            self.open(ui.ctx(), Section::Languages);
        }

        let server_detail = self.server_track_detail();
        for kind in TRACK_MEDIA {
            if self.search.shows(&track_languages_row(kind)) {
                self.track_language_picker(ui, kind, &prefs, &languages, &server_detail);
            }
        }
    }

    /// One media type's combined picker: the audio and subtitle choices side by side in the
    /// opener, and a panel where each language has a button for each track.
    fn track_language_picker(
        &mut self,
        ui: &mut Ui,
        kind: MediaKind,
        prefs: &crate::track_languages::TrackLanguages,
        languages: &[(&str, &str)],
        server_detail: &str,
    ) {
        let defaults = prefs.defaults(kind);
        let current_audio = defaults.audio.clone();
        let current_subtitles = defaults.subtitles.clone();
        let server_label = tr!("settings-track-language-server");
        let original_label = tr!("settings-track-language-original");
        let off_label = tr!("settings-track-language-off");
        let known = prefs.known.as_deref().unwrap_or_default();

        let mut specs = vec![None, Some(Preference::Original), Some(Preference::Off)];
        specs.extend(
            languages
                .iter()
                .map(|&(code, _)| Some(Preference::Language(code.to_owned()))),
        );
        let mark =
            |current: &Option<Preference>, spec: &Option<Preference>, enabled: bool| enabled.then(|| current == spec);
        let mut rows: Vec<track_picker::Row> = Vec::with_capacity(specs.len());
        for (index, spec) in specs.iter().enumerate() {
            let label = match (index, spec) {
                (0, _) => server_label.clone(),
                (1, _) => original_label.clone(),
                (2, _) => off_label.clone(),
                _ => languages[index - 3].1.to_owned(),
            };
            let detail = (index == 0).then(|| server_detail.to_owned());
            let separated =
                (index == 3 && !known.is_empty()) || (index == 3 + known.len() && languages.len() > known.len());
            rows.push(track_picker::Row {
                label: label.into(),
                detail: detail.map(Into::into),
                separated,
                audio: mark(&current_audio, spec, index != 2),
                subtitles: mark(&current_subtitles, spec, true),
            });
        }

        let row = track_languages_row(kind);
        let name = row.label.clone();
        let reset = (current_audio.is_some() || current_subtitles.is_some()).then_some(server_label.as_str());
        let key = match kind {
            MediaKind::Movie => "settings_track_languages_movie",
            MediaKind::Series => "settings_track_languages_series",
            MediaKind::Anime => "settings_track_languages_anime",
        };
        let audio = track_label(
            current_audio.as_ref(),
            languages,
            &server_label,
            &original_label,
            &off_label,
        );
        let subtitles = track_label(
            current_subtitles.as_ref(),
            languages,
            &server_label,
            &original_label,
            &off_label,
        );
        let help = tr!("settings-track-languages-picker-help");
        let search = tr!("settings-track-languages-search");
        let done = tr!("settings-track-languages-done");
        let audio_column = tr!("settings-track-languages-column-audio");
        let subtitles_column = tr!("settings-track-languages-column-subtitles");
        let default_short = tr!("settings-track-language-jellyfin-short");
        let labels = track_picker::Labels {
            name: &name,
            audio: &audio,
            subtitles: &subtitles,
            default: &server_label,
            default_short: &default_short,
            heading: &name,
            help: &help,
            search: &search,
            done: &done,
            audio_column: &audio_column,
            subtitles_column: &subtitles_column,
        };
        let mut pressed = None;
        let reset_clicked = row_wide(ui, row, reset, track_picker::WIDTH, |ui| {
            // The room the row left for it: the control's column beside the text, or the whole
            // column when the row stacked. Below the full width the opener takes its compact form.
            let reserved = if reset.is_some() { RESET_W + SPACE.sm } else { 0. };
            let width = (ui.available_width() - reserved).clamp(TEXT_MIN_W, track_picker::WIDTH);
            pressed = track_picker::show(ui, ui.make_persistent_id(key), width, &labels, &rows);
        });

        if reset_clicked {
            self.save(|config| {
                let defaults = config.track_languages.defaults_mut(kind);
                defaults.audio = None;
                defaults.subtitles = None;
            });
        } else if let Some((index, track)) = pressed {
            let spec = specs[index].clone();
            let current = match track {
                track_picker::Track::Audio => &current_audio,
                track_picker::Track::Subtitles => &current_subtitles,
            };
            let value = if current == &spec { None } else { spec };
            self.save(move |config| {
                let defaults = config.track_languages.defaults_mut(kind);
                match track {
                    track_picker::Track::Audio => defaults.audio = value,
                    track_picker::Track::Subtitles => defaults.subtitles = value,
                }
            });
        }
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

    fn languages(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let Some(config) = self.server.loaded(ui) else {
            return;
        };
        note(ui, &self.search, languages_note_row(), None);

        let current = config.audio_language_preference.as_deref().unwrap_or("");
        let languages = self.server.language_choices(current);
        let picked = self.pickers.choose(
            ui,
            &self.search,
            audio_language_row(),
            "settings_audio_language",
            &languages,
            current,
            None,
        );
        if let Some(Edit::Set(code)) = picked {
            let changes = UserConfigurationChanges {
                audio_language_preference: Some(code.to_string()),
                ..Default::default()
            };
            self.server.change(cx, changes);
        }

        if let Some(Edit::Set(on)) = toggle(
            ui,
            &self.search,
            play_default_audio_row(),
            config.play_default_audio_track,
            None,
        ) {
            let changes = UserConfigurationChanges {
                play_default_audio_track: Some(on),
                ..Default::default()
            };
            self.server.change(cx, changes);
        }

        if let Some(Edit::Set(on)) = toggle(
            ui,
            &self.search,
            remember_audio_row(),
            config.remember_audio_selections,
            None,
        ) {
            let changes = UserConfigurationChanges {
                remember_audio_selections: Some(on),
                ..Default::default()
            };
            self.server.change(cx, changes);
        }

        let current = config.subtitle_language_preference.as_deref().unwrap_or("");
        let languages = self.server.language_choices(current);
        let picked = self.pickers.choose(
            ui,
            &self.search,
            subtitle_language_row(),
            "settings_subtitle_language",
            &languages,
            current,
            None,
        );
        if let Some(Edit::Set(code)) = picked {
            let changes = UserConfigurationChanges {
                subtitle_language_preference: Some(code.to_string()),
                ..Default::default()
            };
            self.server.change(cx, changes);
        }

        let picked = self.pickers.choose(
            ui,
            &self.search,
            subtitle_mode_row(),
            "settings_subtitle_mode",
            &subtitle_modes(),
            config.subtitle_mode,
            None,
        );
        if let Some(Edit::Set(mode)) = picked {
            let changes = UserConfigurationChanges {
                subtitle_mode: Some(mode),
                ..Default::default()
            };
            self.server.change(cx, changes);
        }

        if let Some(Edit::Set(on)) = toggle(
            ui,
            &self.search,
            remember_subtitles_row(),
            config.remember_subtitle_selections,
            None,
        ) {
            let changes = UserConfigurationChanges {
                remember_subtitle_selections: Some(on),
                ..Default::default()
            };
            self.server.change(cx, changes);
        }
    }

    /// Home's own settings: whether Latest leaves out what's been watched, and a switch per film
    /// or TV library for whether it's in Latest. A change bumps `user_data`, so Home loads again
    /// with it when it's back on top.
    fn home(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        note(ui, &self.search, home_note_row(), None);
        let current = self.config.home.hide_watched_in_latest();
        if let Some(edit) = toggle(ui, &self.search, hide_watched_in_latest_row(), current, Some(true)) {
            let hide = edit.or_unset();
            if self.save(|config| config.home.hide_watched_in_latest = hide) {
                cx.services.user_data += 1;
            }
        }
        self.libraries.tick(cx);
        for library in self.libraries.items.clone() {
            let shown = !self.config.home.latest_hidden.contains(&library.id);
            if let Some(edit) = toggle(ui, &self.search, latest_library_row(&library.name), shown, Some(true)) {
                let show = edit.or_unset().unwrap_or(true);
                let saved = self.save(|config| {
                    config.home.latest_hidden.retain(|id| *id != library.id);
                    if !show {
                        config.home.latest_hidden.push(library.id.clone());
                    }
                });
                if saved {
                    cx.services.user_data += 1;
                }
            }
        }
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
    fn tick(&mut self, cx: &mut PageCx) {
        if !self.asked {
            self.asked = true;
            let client = cx.services.session.client.clone();
            self.load = Some(Task::spawn(cx.ctx, async move { Ok(client.user_views().await?.items) }));
        }
        if let Some(result) = self.load.as_mut().and_then(Task::poll) {
            self.load = None;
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
    /// The saves' outcomes (`ConfigSaves::outcomes`) as of the last frame, to notice a new one;
    /// `None` until the first frame.
    seen: Option<(u32, u32)>,
    /// Something was saved since the page opened, for the banner.
    saved: bool,
}

impl ServerSettings {
    /// Starts the loads the page needs and takes in what came back.
    fn tick(&mut self, cx: &mut PageCx) {
        // Not while a save is out or waiting: the server's answer would be from before it, and
        // would show the old values over the new ones.
        if self.config.is_none() && self.load.is_none() && !self.failed && !cx.services.config_saves.busy() {
            let client = cx.services.session.client.clone();
            self.load = Some(Task::spawn(cx.ctx, async move {
                Ok(client.current_user().await?.configuration.unwrap_or_default())
            }));
        }
        if !self.cultures_asked {
            self.cultures_asked = true;
            let client = cx.services.session.client.clone();
            self.cultures = Some(Task::spawn(cx.ctx, async move { client.cultures().await }));
        }

        if let Some(loaded) = self.load.as_mut().and_then(Task::poll) {
            self.load = None;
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
            match cultures {
                Ok(cultures) => self.languages = language_list(cultures),
                Err(err) => tracing::warn!("couldn't read the server's languages: {err}"),
            }
        }
        let (saved, failed) = cx.services.config_saves.outcomes();
        let (seen_saved, seen_failed) = self.seen.replace((saved, failed)).unwrap_or((saved, failed));
        if saved != seen_saved {
            self.saved = true;
        }
        if failed != seen_failed {
            // The server's copy is the one in effect: read it again (the toast is the services').
            self.config = None;
        }
    }

    /// Shows `changes` at once and hands them to the services to save.
    fn change(&mut self, cx: &mut PageCx, changes: UserConfigurationChanges) {
        if let Some(config) = &mut self.config {
            changes.apply(config);
        }
        cx.services.save_user_configuration(changes);
    }

    /// The configuration to draw the rows with, or, while it isn't there, a line saying why
    /// (with *Retry* after a failure).
    fn loaded(&mut self, ui: &mut Ui) -> Option<UserConfiguration> {
        if let Some(config) = &self.config {
            return Some(config.clone());
        }
        ui.add_space(ROW_PAD);
        if self.failed {
            surface::notice(ui, surface::Kind::Danger, &tr!("settings-load-failed"));
            ui.add_space(surface::GAP_FIELD);
            let retry = button::quiet(ui, &tr!("settings-retry"), ROW_BUTTON_W, State::Ready, Focus::Tab).clicked();
            if retry {
                self.failed = false;
                self.cultures_asked = !self.languages.is_empty();
            }
        } else {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.).color(theme::tokens_of(ui).ink_muted));
                ui.label(label::muted(ui, tr!("settings-loading")));
            });
        }
        ui.add_space(ROW_PAD);
        None
    }

    /// A language picker's choices: none first, then the server's languages, and the current
    /// code by itself if the server's list doesn't have it (or didn't load).
    fn language_choices<'a>(&'a self, current: &'a str) -> Vec<(&'a str, String)> {
        let mut choices: Vec<(&str, String)> = std::iter::once(("", tr!("settings-any-language")))
            .chain(self.languages.iter().map(|(code, name)| (code.as_str(), name.clone())))
            .collect();
        if !choices.iter().any(|(code, _)| *code == current) {
            choices.push((current, current.to_owned()));
        }
        choices
    }

    /// How saving is going, under the server's banner.
    fn status(&self, saving: bool) -> Option<String> {
        if saving {
            Some(tr!("settings-saving"))
        } else if self.saved {
            Some(format!(
                "{} {}",
                ICON_CLOUD_DONE.codepoint,
                tr!("settings-saved-to-server")
            ))
        } else {
            None
        }
    }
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

/// A store's name over its sections in the menu.
fn menu_heading(ui: &mut Ui, store: Store, inset: f32) {
    let title = store.title();
    ui.horizontal(|ui| {
        ui.add_space(inset);
        ui.label(label::overline(ui, &title));
    });
    ui.add_space(HEADING_GAP);
}

/// A section in Spotlight's menu, 42 tall at least: its icon (18) and its name (`sm`, `ink`), on an
/// `inset_hover` pill while it's open (with a `brand` bar at its left end and its icon in `brand`)
/// or under the pointer or the keyboard. While searching, `matches` is how many of its rows the
/// search finds, shown at the right end; one with none is greyed.
fn menu_entry(ui: &mut Ui, section: Section, selected: bool, matches: Option<usize>) -> egui::Response {
    let tokens = theme::tokens_of(ui);
    let title_font = text::font(ui, "sm");
    let height = MENU_ROW_H;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let title = section.title();
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &title));
    let focused = ui.memory(|memory| memory.has_focus(response.id));
    let radius = egui::CornerRadius::same(tokens.radius_control);
    if selected || response.hovered() || focused {
        ui.painter().rect_filled(rect, radius, tokens.inset_hover);
    }
    if selected {
        list_row::open_bar(ui, rect);
    }
    if focused {
        focus::ring(ui, rect, tokens.radius_control as f32, Place::Inside);
    }
    let found = matches.is_none_or(|count| count > 0);
    let name_color = if found { tokens.ink } else { tokens.ink_muted };
    let icon_color = if selected { tokens.brand } else { tokens.ink_muted };
    round_button::glyph(
        ui,
        pos2(rect.left() + 22., rect.center().y),
        section.icon(),
        18.,
        icon_color,
    );
    let count = matches.filter(|&count| count > 0);
    let left = rect.left() + 44.;
    let width = (rect.right() - left - if count.is_some() { 36. } else { 10. }).max(0.);
    let title_galley = {
        let mut job = egui::text::LayoutJob::simple_singleline(title.clone(), title_font, name_color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let top = rect.center().y - title_galley.size().y / 2.;
    let painter = ui.painter();
    painter.galley(pos2(left, top), title_galley, name_color);
    if let Some(count) = count {
        painter.text(
            pos2(rect.right() - 12., rect.center().y),
            Align2::RIGHT_CENTER,
            count.to_string(),
            text::font(ui, "xs"),
            tokens.ink_muted,
        );
    }
    response
}

/// A section in a phone's list, at least 48 tall, with room for its name to wrap. Its icon (20)
/// is in `brand`, with its name (`base`, `ink`) and a
/// chevron at the right, with a hairline under all but a store's `last` from the name's edge.
/// `inset_hover` while pressed.
fn section_entry(ui: &mut Ui, section: Section, last: bool) -> egui::Response {
    let tokens = theme::tokens_of(ui);
    let width = ui.available_width();
    let title = section.title();
    let text_width = (width - PHONE_ENTRY_TEXT - 10. - PHONE_ENTRY_ICON / 2. - 8.).max(0.);
    let font = text::font(ui, "base");
    let galley = ui.fonts_mut(|fonts| fonts.layout(title.clone(), font, tokens.ink, text_width));
    let height = PHONE_ENTRY_H.max(galley.size().y + 2. * SPACE.sm);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
    let focused = ui.memory(|memory| memory.has_focus(response.id));
    if response.is_pointer_button_down_on() || response.hovered() || focused {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(tokens.radius_control),
            tokens.inset_hover,
        );
    }
    if focused {
        focus::ring(ui, rect, tokens.radius_control as f32, Place::Inside);
    }
    let left = rect.left() + PHONE_ENTRY_TEXT;
    if !last {
        let stroke = egui::Stroke::new(1., tokens.surface_border);
        ui.painter().hline(left..=rect.right(), rect.bottom() - 0.5, stroke);
    }
    let middle = rect.center().y;
    round_button::glyph(
        ui,
        pos2(rect.left() + 12., middle),
        section.icon(),
        PHONE_ENTRY_ICON,
        tokens.brand,
    );
    let chevron_x = rect.right() - 10.;
    round_button::glyph(
        ui,
        pos2(chevron_x, middle),
        ICON_CHEVRON_RIGHT,
        PHONE_ENTRY_ICON,
        tokens.ink_muted,
    );
    ui.painter()
        .galley(pos2(left, middle - galley.size().y / 2.), galley, tokens.ink);
    response
}

/// A section's rows, straight on the backdrop. The rows space themselves and draw the rules under
/// them, so this adds no gap of its own between them.
fn rows(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.;
        contents(ui);
    });
}

/// The line between two stacked rows (a narrow tablet's), across the column: drawn above every
/// row but the first, which is at the column's top with nothing yet above it.
fn hairline(ui: &mut Ui) {
    let y = ui.cursor().top();
    if y <= ui.min_rect().top() + 0.5 {
        return;
    }
    let stroke = egui::Stroke::new(1., theme::tokens_of(ui).surface_border);
    ui.painter().hline(ui.max_rect().x_range(), y, stroke);
}

/// One setting: its label over what it does at the left, and its control at the right,
/// centred on them. The label's tooltip names the key it saves and, for the device's, the
/// value while the key is unset. `reset` is the default's name for a device setting that's off
/// it: an undo button left of the control then puts it back. Returns whether that was clicked.
fn row(ui: &mut Ui, row: Row, reset: Option<&str>, spec: Control, control: impl FnOnce(&mut Ui)) -> bool {
    row_with_folder(ui, row, None, reset, spec, control)
}

/// [`row`], with a folder under the description in monospace (the storage rows').
fn row_with_folder(
    ui: &mut Ui,
    row: Row,
    folder: Option<&str>,
    reset: Option<&str>,
    spec: Control,
    control: impl FnOnce(&mut Ui),
) -> bool {
    if crate::layout::compact(ui.ctx()) {
        return phone_row(ui, row, folder, reset, spec, control);
    }
    if spotlight_fits(ui, spec.width) {
        return spot_row(ui, row, folder, reset, spec, control);
    }
    row_with_width(ui, row, folder, reset, PICKER_W, control)
}

/// [`row`] whose control is `control_width` wide rather than a picker's: the combined track
/// picker is one wide control.
fn row_wide(ui: &mut Ui, row: Row, reset: Option<&str>, control_width: f32, control: impl FnOnce(&mut Ui)) -> bool {
    let spec = Control { width: control_width };
    if crate::layout::compact(ui.ctx()) {
        return phone_row(ui, row, None, reset, spec, control);
    }
    if spotlight_fits(ui, control_width) {
        return spot_row(ui, row, None, reset, spec, control);
    }
    row_with_width(ui, row, None, reset, control_width, control)
}
/// Whether the row has room for Spotlight's shape: the words and its control side by side. A
/// small tablet's column is too narrow and stacks the control under the text ([`row_with_width`]).
fn spotlight_fits(ui: &Ui, control_width: f32) -> bool {
    !crate::layout::compact(ui.ctx())
        && ui.available_rect_before_wrap().width() >= control_width + RESET_W + TEXT_MIN_W + 2. * SPACE.sm
}

fn row_with_width(
    ui: &mut Ui,
    row: Row,
    folder: Option<&str>,
    reset: Option<&str>,
    control_width: f32,
    control: impl FnOnce(&mut Ui),
) -> bool {
    let tokens = theme::tokens_of(ui);
    hairline(ui);
    let full = ui.available_rect_before_wrap();
    let top = full.top() + ROW_PAD;
    // The text keeps clear of the widest control and its undo button, so every row wraps at the
    // same width. A row too narrow for both puts the control under the text: a tablet's column,
    // or a window the control wouldn't fit in beside the text.
    let stacked = full.width() < control_width + RESET_W + TEXT_MIN_W + 2. * SPACE.sm;

    let text_w = if stacked {
        full.width()
    } else {
        (full.width() - control_width - RESET_W - 2. * SPACE.sm).max(TEXT_MIN_W)
    };
    // A row whose label is its only line sits on the control's middle, rather than at the top of
    // the row where a description would start it. A longer line than the control's leaves them
    // centred on each other anyway, the control's rect growing to the text's height below.
    let words = row.words(crate::layout::touch(ui.ctx()));
    let one_line = !stacked && words.is_empty() && folder.is_none();
    let text_top = if one_line {
        let line = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "base")));
        top + ((ui.spacing().interact_size.y - line) / 2.).max(0.)
    } else {
        top
    };
    let text_rect = Rect::from_min_size(pos2(full.left(), text_top), vec2(text_w, f32::INFINITY));
    let text = ui
        .scope_builder(UiBuilder::new().max_rect(text_rect), |ui| {
            ui.spacing_mut().item_spacing.y = SPACE.xxs;
            let name = ui.label(
                RichText::new(row.label.as_str())
                    .font(text::font(ui, "base"))
                    .color(tokens.ink),
            );
            if let Some(tip) = key_tooltip(&row) {
                name.on_hover_text(tip);
            }
            if !words.is_empty() {
                ui.label(label::muted(ui, words));
            }
            if let Some(folder) = folder {
                // Monospace, as a path: `RichText::monospace` would apply its family after the
                // table's font, so the font id is built directly.
                let mut font = text::font(ui, "xs");
                font.family = egui::FontFamily::Monospace;
                ui.label(RichText::new(folder).font(font).color(tokens.ink_muted));
            }
        })
        .response
        .rect;
    let controls = if stacked {
        let below = text.bottom() + SPACE.sm;
        Rect::from_min_max(
            pos2(full.left(), below),
            pos2(full.right(), below + ui.spacing().interact_size.y),
        )
    } else {
        Rect::from_min_max(
            pos2(text.right() + SPACE.sm, top),
            pos2(full.right(), text.bottom().max(top + ui.spacing().interact_size.y)),
        )
    };
    let mut reset_clicked = false;
    let drawn = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(controls)
                .layout(egui::Layout::right_to_left(Align::Center)),
            |ui| {
                control(ui);
                if let Some(default) = reset {
                    reset_clicked = reset_button(ui, default).clicked();
                }
            },
        )
        .response
        .rect;
    let bottom = text.bottom().max(drawn.bottom()) + ROW_PAD;
    ui.advance_cursor_after_rect(Rect::from_min_max(full.min, pos2(full.right(), bottom)));
    reset_clicked
}

/// What a row's control is: how wide it can be, so the description keeps clear of it.
#[derive(Default)]
struct Control {
    width: f32,
}

/// A row's rule: a 1 pt line across the column under it.
fn rule(ui: &mut Ui) {
    let width = ui.available_rect_before_wrap().x_range();
    let stroke = egui::Stroke::new(1., theme::tokens_of(ui).surface_border);
    ui.painter().hline(width, ui.cursor().top() - 0.5, stroke);
}

/// `label` in `rect`, at its left edge (`Ui::put` would centre it).
fn put_left(ui: &mut Ui, rect: Rect, label: egui::Label) -> egui::Response {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(Align::LEFT)),
        |ui| ui.add(label),
    )
    .inner
}

/// A desktop row (Spotlight's): 72 tall at least, straight on the backdrop. Its name (`base`)
/// over its description (`sm` muted, wrapped), its control at the column's right edge with the
/// undo button left of it, and a rule under it.
fn spot_row(
    ui: &mut Ui,
    row: Row,
    folder: Option<&str>,
    reset: Option<&str>,
    spec: Control,
    control: impl FnOnce(&mut Ui),
) -> bool {
    let tokens = theme::tokens_of(ui);
    let full = ui.available_rect_before_wrap();
    // The words keep clear of the widest the control and its undo button get, so every row's
    // wrap at the same width.
    let controls_w = spec.width + RESET_W + SPACE.sm;
    let text_w = (full.width() - controls_w - SPACE.xl).max(160.);
    let name_font = text::font(ui, "base");
    let description_font = text::font(ui, "sm");
    let mut folder_font = text::font(ui, "xs");
    folder_font.family = egui::FontFamily::Monospace;
    let muted = tokens.ink_muted;
    let words = row.words(crate::layout::touch(ui.ctx()));
    let (name_h, description_h, folder_h) = ui.fonts_mut(|fonts| {
        let description = if words.is_empty() {
            0.
        } else {
            fonts
                .layout(words.to_owned(), description_font.clone(), muted, text_w)
                .size()
                .y
        };
        let folder = folder.map_or(0., |_| fonts.row_height(&folder_font));
        (fonts.row_height(&name_font), description, folder)
    });
    let gap = SPACE.xxs;
    let block = name_h
        + if description_h > 0. { gap + description_h } else { 0. }
        + if folder_h > 0. { gap + folder_h } else { 0. };
    let height = (block + 2. * SPOT_ROW_PAD).max(ROW_H);
    let rect = Rect::from_min_size(full.min, vec2(full.width(), height));

    let left = full.left();
    let mut y = full.top() + (height - block) / 2.;
    let name = put_left(
        ui,
        Rect::from_min_size(pos2(left, y), vec2(text_w, name_h)),
        egui::Label::new(RichText::new(row.label.as_str()).font(name_font).color(tokens.ink)).truncate(),
    );
    if let Some(tip) = key_tooltip(&row) {
        name.on_hover_text(tip);
    }
    y += name_h + gap;
    if description_h > 0. {
        let description = RichText::new(words).font(description_font).color(muted);
        put_left(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(text_w, description_h)),
            egui::Label::new(description).wrap(),
        );
        y += description_h + gap;
    }
    if let Some(folder) = folder {
        put_left(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(text_w, folder_h)),
            egui::Label::new(RichText::new(folder).font(folder_font).color(muted)).truncate(),
        );
    }

    let controls = Rect::from_min_max(
        pos2(full.right() - controls_w, rect.top()),
        pos2(full.right(), rect.bottom()),
    );
    let mut reset_clicked = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(controls)
            .layout(egui::Layout::right_to_left(Align::Center)),
        |ui| {
            control(ui);
            if let Some(default) = reset {
                reset_clicked = reset_button(ui, default).clicked();
            }
        },
    );

    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1., tokens.surface_border),
    );
    ui.advance_cursor_after_rect(rect);
    reset_clicked
}

/// A phone's row, straight on the backdrop as the desktop's: its name (`base`) with its control at
/// the right, level with the name, the description (`sm` muted) wrapped under the name clear of
/// the control, the folder under that, and a rule under it all. Wide controls go below the
/// text when they need more room.
fn phone_row(
    ui: &mut Ui,
    row: Row,
    folder: Option<&str>,
    reset: Option<&str>,
    spec: Control,
    control: impl FnOnce(&mut Ui),
) -> bool {
    let tokens = theme::tokens_of(ui);
    let full = ui.available_rect_before_wrap();
    let left = full.left();
    let top = full.top() + PHONE_ROW_PAD;
    let name_font = text::font(ui, "base");
    let name_h = ui.fonts_mut(|fonts| fonts.row_height(&name_font));
    let control_h = ui.spacing().interact_size.y;
    let mut control = Some(control);
    let mut reset_clicked = false;
    let mut draw_control = |ui: &mut Ui, rect: Rect| {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(Align::Center)),
            |ui| {
                if let Some(control) = control.take() {
                    control(ui);
                }
                if let Some(default) = reset {
                    reset_clicked = reset_button(ui, default).clicked();
                }
            },
        )
        .response
        .rect
    };

    // A narrow control first, level with the name, so the words can keep clear of it.
    let control_width = spec.width + if reset.is_some() { RESET_W + SPACE.sm } else { 0. };
    let beside = control_width <= phone_beside(ui, &row);
    let drawn = beside.then(|| {
        let middle = top + name_h / 2.;
        let rect = Rect::from_min_max(
            pos2(full.right() - control_width, middle - control_h / 2.),
            pos2(full.right(), middle + control_h / 2.),
        );
        draw_control(ui, rect)
    });
    let name_w = drawn
        .map_or(full.width(), |drawn| drawn.left() - SPACE.sm - left)
        .max(0.);
    // A name too long for the room beside its control wraps: a phone has no tooltip to read the
    // rest of a cut one in.
    let name = put_left(
        ui,
        Rect::from_min_size(pos2(left, top), vec2(name_w, f32::INFINITY)),
        egui::Label::new(RichText::new(row.label.as_str()).font(name_font).color(tokens.ink)).wrap(),
    );
    let name_bottom = name.rect.bottom();
    if let Some(tip) = key_tooltip(&row) {
        name.on_hover_text(tip);
    }
    // The description wraps clear of the control's column, however narrow the control.
    let room = drawn.map_or(0., |drawn| {
        (full.right() - drawn.left() + SPACE.sm).max(PHONE_CONTROL_ROOM)
    });
    let text_w = (full.width() - room).max(0.);
    let mut bottom = name_bottom.max(top + name_h);
    let words = row.words(crate::layout::touch(ui.ctx()));
    if !words.is_empty() {
        let description = RichText::new(words).font(text::font(ui, "sm")).color(tokens.ink_muted);
        let rect = Rect::from_min_size(pos2(left, bottom + SPACE.xxs), vec2(text_w, f32::INFINITY));
        bottom = put_left(ui, rect, egui::Label::new(description).wrap()).rect.bottom();
    }
    if let Some(folder) = folder {
        let mut font = text::font(ui, "xs");
        font.family = egui::FontFamily::Monospace;
        let rect = Rect::from_min_size(pos2(left, bottom + SPACE.xxs), vec2(text_w, f32::INFINITY));
        let label = egui::Label::new(RichText::new(folder).font(font).color(tokens.ink_muted)).truncate();
        bottom = put_left(ui, rect, label).rect.bottom();
    }
    if let Some(drawn) = drawn {
        bottom = bottom.max(drawn.bottom());
    } else {
        let below = bottom + SPACE.sm;
        let rect = Rect::from_min_max(pos2(left, below), pos2(full.right(), below + control_h));
        bottom = draw_control(ui, rect).bottom().max(below + control_h);
    }
    let rect = Rect::from_min_max(full.min, pos2(full.right(), bottom + PHONE_ROW_PAD));
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1., tokens.surface_border),
    );
    ui.advance_cursor_after_rect(rect);
    reset_clicked
}

/// The widest a phone's control sits beside its row's words: [`PHONE_BESIDE`], or all the room a
/// shorter name and description leave it, so a picker's value isn't cut short beside a name of a
/// word or two.
fn phone_beside(ui: &Ui, row: &Row) -> f32 {
    let name = text::font(ui, "base");
    let description = text::font(ui, "sm");
    let words_text = row.words(crate::layout::touch(ui.ctx()));
    let words = ui.fonts_mut(|fonts| {
        let mut width = |text: &str, font: &egui::FontId| {
            fonts
                .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::PLACEHOLDER)
                .size()
                .x
        };
        width(&row.label, &name).max(width(words_text, &description))
    });
    let available = ui.available_rect_before_wrap().width();
    let narrow_control = PHONE_BESIDE.min(available - TEXT_MIN_W - SPACE.sm);
    (available - words - SPACE.sm).floor().max(narrow_control).max(0.)
}

/// What a row's label says under the pointer: the longer story its description only hints at
/// ([`Row::detail`]), then the key it saves and where, with, for the device's and the
/// integrations', the value that applies while the file leaves it out. `None` for a row with
/// neither.
fn key_tooltip(row: &Row) -> Option<String> {
    let saved = (!row.key.is_empty()).then(|| match row.section.store() {
        Store::Device | Store::Integrations if row.unset.is_empty() => {
            tr!("settings-key-config", key = row.key)
        }
        Store::Device | Store::Integrations => {
            tr!("settings-key-config-unset", key = row.key, unset = row.unset.as_str())
        }
        Store::Server => tr!("settings-key-profile", key = row.key),
    });
    match (saved, row.detail.is_empty()) {
        (None, true) => None,
        (None, false) => Some(row.detail.clone()),
        (Some(saved), true) => Some(saved),
        (Some(saved), false) => Some(format!("{}\n\n{saved}", row.detail)),
    }
}

/// The undo button of a setting that's off its default, naming the default in its tooltip.
/// Tab stops on it after the setting's control.
fn reset_button(ui: &mut Ui, default: &str) -> egui::Response {
    let tooltip = tr!("settings-reset-default-tooltip", default = default);
    let label = tr!("settings-reset-default");
    RoundButton::icon(ICON_UNDO, &label)
        .size(RESET_W, RESET_ICON)
        .tooltip(&tooltip)
        .show(ui)
}

/// A change from a device setting's control: a value picked, or back to the default.
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// A switch for a flag setting, when the search shows it: returns the edit, if there was one.
/// `default` is the device setting's default, for its undo button; `None` for the server's.
fn toggle(ui: &mut Ui, search: &Search, row: Row, value: bool, default: Option<bool>) -> Option<Edit<bool>> {
    if !search.shows(&row) {
        return None;
    }
    let reset = default.filter(|&default| default != value).map(|default| {
        if default {
            tr!("settings-on")
        } else {
            tr!("settings-off")
        }
    });
    let label = row.label.clone();
    let mut flipped = None;
    let spec = Control { width: SWITCH.x };
    let reset_clicked = self::row(ui, row, reset.as_deref(), spec, |ui| {
        let mut on = value;
        if toggle::switch_sized(ui, &mut on, &label, SWITCH).changed() {
            flipped = Some(Edit::Set(on));
        }
    });
    if reset_clicked { Some(Edit::Default) } else { flipped }
}

/// The pickers' keys: egui's focus (Tab) puts it on a select (`widgets::select`), and Left and
/// Right there step its value to the previous or next choice, stopping at the ends, without
/// opening its list (Enter or Space does that). The step comes back from [`Pickers::choose`] as
/// the same value a pick from the list gives, so the page saves it the same way.
#[derive(Default)]
struct Pickers {
    /// The picker egui had the focus on at the end of the last frame, and the `Id` egui knows
    /// it by (the page knows it by its id salt).
    focused: Option<(&'static str, egui::Id)>,
    /// The Left (-1) or Right (1) taken for that picker this frame.
    step: Option<i32>,
}

impl Pickers {
    /// Takes Left and Right out of egui's input while a picker has the focus, so nothing else
    /// sees them, and keeps which way to step. Judged from the end of the last frame, as egui
    /// judges its own focus.
    fn begin_frame(&mut self, ctx: &egui::Context) {
        self.step = None;
        let Some(focused_widget) = ctx.memory(|memory| memory.focused()) else {
            self.focused = None;
            return;
        };
        if self.focused.is_none_or(|(_, id)| id != focused_widget) {
            self.focused = None;
            return;
        }
        // A list is open (opened with the pointer): the keys are egui's until it closes.
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        for (key, step) in [(egui::Key::ArrowLeft, -1), (egui::Key::ArrowRight, 1)] {
            if crate::keys::take_exact(ctx, egui::Modifiers::NONE, key) {
                self.step = Some(step);
            }
        }
    }

    /// A picker over `options`, with `current` selected, when the search shows it: returns the
    /// choice when one was picked in the list or stepped to with Left or Right, or
    /// [`Edit::Default`] from the undo button. `default` is the device setting's default, for
    /// that button; `None` for the server's.
    #[allow(clippy::too_many_arguments)]
    fn choose<T: Copy + PartialEq, L: AsRef<str>>(
        &mut self,
        ui: &mut Ui,
        search: &Search,
        row: Row,
        id: &'static str,
        options: &[(T, L)],
        current: T,
        default: Option<T>,
    ) -> Option<Edit<T>> {
        if !search.shows(&row) {
            return None;
        }
        let index = options.iter().position(|(value, _)| *value == current);
        let labels: Vec<&str> = options.iter().map(|(_, label)| label.as_ref()).collect();
        let mut picked = None;
        let menu = ui.make_persistent_id(id);
        // Left or Right on the focused picker steps it, as picking it from the list would.
        if self.focused.is_some_and(|(focused, _)| focused == id)
            && let Some(step) = self.step.take()
        {
            let values: Vec<T> = options.iter().map(|(value, _)| *value).collect();
            picked = stepped(&values, current, step);
        }
        let reset = default
            .filter(|default| *default != current)
            .and_then(|default| options.iter().find(|(value, _)| *value == default))
            .map(|(_, label)| label.as_ref());
        let mut focused = None;
        let name = row.label.clone();
        // A value outside the choices (a bitrate set by hand) shows the first one.
        let shown = index.unwrap_or(0);
        let value = labels.get(shown).copied().unwrap_or_default();
        let widest = if crate::layout::compact(ui.ctx()) {
            let reset_room = if reset.is_some() { RESET_W + SPACE.sm } else { 0. };
            let available = (ui.available_width() - reset_room).max(0.);
            pill::control_width(ui, value, true).min(available)
        } else {
            PICK_MAX_W
        };
        let spec = Control { width: widest };
        let reset_clicked = self::row(ui, row, reset, spec, |ui| {
            let look = pill::Options {
                focusable: true,
                max_width: Some(widest),
                ..Default::default()
            };
            let (response, chosen) = select::pill_with(ui, menu, &name, value, &labels, shown, false, false, look);
            if let Some(chosen) = chosen {
                picked = Some(options[chosen].0);
            }
            // egui's focus is what Tab moves. `Response::has_focus` also wants the window
            // itself to be focused, which never happened on the window-manager-less test
            // display (and adds nothing for a real keyboard: keys need the focus anyway).
            if ui.ctx().memory(|memory| memory.has_focus(response.id)) {
                focused = Some(response.id);
                // Left and Right are the picker's own while it has the focus, not egui's focus
                // movement to the widget beside it. The lock holds from the frame after the
                // picker gains the focus, as the search box's does (`views/shell.rs`).
                ui.memory_mut(|memory| {
                    memory.set_focus_lock_filter(
                        response.id,
                        egui::EventFilter {
                            tab: false,
                            horizontal_arrows: true,
                            vertical_arrows: false,
                            escape: false,
                        },
                    );
                });
            }
        });
        if let Some(focused_id) = focused {
            self.focused = Some((id, focused_id));
        }
        if reset_clicked {
            return Some(Edit::Default);
        }
        picked.map(Edit::Set)
    }
}

/// The choice one step (Left is -1, Right is 1) from `current` in `options`, stopping at either
/// end; `None` when it can't move, or when `current` isn't one of the choices (a bitrate set by
/// hand: the picker shows the first one, and Left and Right stay put).
fn stepped<T: Copy + PartialEq>(options: &[T], current: T, step: i32) -> Option<T> {
    let index = options.iter().position(|value| *value == current)?;
    let next = (index as i32 + step).clamp(0, options.len() as i32 - 1) as usize;
    (next != index).then(|| options[next])
}

/// A row that's only information, when the search shows it: there's nothing to change, so no
/// control and no key.
fn info(ui: &mut Ui, search: &Search, row: Row, value: &str) {
    if !search.shows(&row) {
        return;
    }
    // A phone keeps the value beside the name too, cut short where it's long.
    let width = match crate::layout::compact(ui.ctx()) {
        true => phone_beside(ui, &row),
        false => INFO_W,
    };
    self::row(ui, row, None, Control { width }, |ui| {
        ui.add(egui::Label::new(RichText::new(value).color(theme::tokens_of(ui).ink_muted)).truncate());
    });
}

/// A paragraph in a group that isn't a setting, when the search shows it, with a link to
/// `link`'s section after it. Returns whether the link was clicked.
fn note(ui: &mut Ui, search: &Search, row: Row, link: Option<Section>) -> bool {
    if !search.shows(&row) {
        return false;
    }
    ui.add_space(SPOT_ROW_PAD + 2.);
    let description = label::muted(ui, row.description.as_str());
    let mut clicked = false;
    match link {
        // Wrapped with the link at the end of its last line. A wrapped row's lines are a
        // control's height apart, so a note without a link is a plain label.
        Some(section) => {
            let title = section.title();
            ui.horizontal_wrapped(|ui| {
                ui.label(description);
                clicked = button::link(ui, &title, "sm").clicked();
            });
        }
        None => {
            ui.label(description);
        }
    }
    ui.add_space(SPOT_ROW_PAD + 2.);
    rule(ui);
    clicked
}

/// A row button's state: disabled while a storage job runs.
fn ready(busy: bool) -> State {
    if busy { State::Disabled } else { State::Ready }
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
        Section::shown()
            .filter(|&section| search.matches(section, &rows) > 0)
            .collect()
    }

    #[test]
    fn a_phone_section_entry_grows_to_fit_a_wrapped_name() {
        let _harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(130., 100.))
            .with_context_setup(|ctx| {
                egui_material_icons::initialize(ctx);
                crate::theme::apply(ctx, &Config::default());
            })
            .build_ui(|ui| {
                ui.set_width(110.);
                let entry = super::section_entry(ui, Section::TrackLanguages, true);
                assert!(entry.rect.height() > super::PHONE_ENTRY_H);
            });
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
        let integrations: Vec<Section> = Section::shown()
            .filter(|section| section.store() == Store::Integrations)
            .collect();
        assert_eq!(found("integrations"), integrations);
        let server: Vec<Section> = Section::shown()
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
