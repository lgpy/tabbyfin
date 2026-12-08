//! Settings: a menu of sections on the left, split by where their settings are kept, and every
//! section on the right, one after another in a scrolling column. (Being ported page by page;
//! see git history for the egui version.)

use rune::{Cx, El};

use crate::app::State;
use crate::views::{Page, placeholder};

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
}

pub struct SettingsPage {
    #[allow(dead_code)]
    section: Option<Section>,
}

impl SettingsPage {
    pub fn new() -> Self {
        Self { section: None }
    }

    pub fn for_section(section: Section) -> Self {
        Self {
            section: Some(section),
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
        "Settings".to_owned()
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        placeholder(s, cx, "Settings")
    }
}
