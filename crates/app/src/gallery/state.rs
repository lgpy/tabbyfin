//! The gallery's local state: appearance choices and the small demo values every live example
//! presses against. None of it is saved; the gallery never reads or writes the user's config.

use crate::config::ThemePreference;
use crate::theme::{self, TEXT_SIZES, Tokens};
use crate::widgets::{list_row, pill};

/// The appearance controls' state, local to the gallery window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    /// 0 system, 1 light, 2 dark.
    pub theme: usize,
    /// Index into `theme::TEXT_SIZES`.
    pub text_size: usize,
    pub animations: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: 0,
            text_size: 1,
            animations: true,
        }
    }
}

impl Appearance {
    pub fn preference(self) -> ThemePreference {
        match self.theme {
            1 => ThemePreference::Light,
            2 => ThemePreference::Dark,
            _ => ThemePreference::System,
        }
    }

    pub fn text_size_percent(self) -> u16 {
        TEXT_SIZES.get(self.text_size).copied().unwrap_or(100)
    }

    /// Applies the gallery's local appearance to `ctx` without reading or saving a config.
    pub fn apply(self, ctx: &egui::Context) {
        let config = crate::config::Config {
            theme: self.preference(),
            text_size: Some(self.text_size_percent()),
            animations: Some(self.animations),
            ..Default::default()
        };
        theme::apply(ctx, &config);
    }
}

/// Everything a live example can change. The page pumps each control's result back here.
pub struct Demo {
    pub button_presses: usize,
    pub toggle_on: bool,
    pub toggle_row_on: bool,
    pub segmented: usize,
    pub step_value: i32,
    pub tab: usize,
    pub select_choice: usize,
    pub pill_marks: [pill::Mark; 3],
    pub pill_control_on: bool,
    pub round_favorite_on: bool,
    pub name: String,
    pub password: String,
    pub password_visible: bool,
    pub token: String,
    pub search_inline: String,
    pub progress: f32,
    pub card_selected: bool,
    pub card_presses: usize,
    pub watched: bool,
    pub episode_play_presses: usize,
    pub season_open: usize,
    pub hero_presses: usize,
    pub list_highlighted: bool,
    pub list_clicks: usize,
    pub list_handle: Option<list_row::Handle>,
    pub avatar_row_presses: usize,
    pub dialog_open: bool,
    pub dialog_saved: usize,
    pub menu_pick: Option<String>,
    pub popup_pick: Option<usize>,
    pub sheet_open: bool,
    pub sheet_pick: Option<String>,
    pub state_retries: usize,
    pub state_mode: usize,
    pub mascot_shut: bool,
    pub mascot_puzzled: bool,
    pub track_audio: usize,
    pub track_subtitles: usize,
    pub track_pick: Option<(usize, crate::widgets::track_picker::Track)>,
    pub countdown_presses: usize,
    pub countdown_fraction: f32,
    pub prompt_presses: usize,
    pub video_playing: bool,
    pub video_progress: f32,
    pub subtitle_box: bool,
    pub subtitles_changed: u64,
}

impl Default for Demo {
    fn default() -> Self {
        Self {
            button_presses: 0,
            toggle_on: false,
            toggle_row_on: false,
            segmented: 1,
            step_value: 0,
            tab: 0,
            select_choice: 0,
            pill_marks: [pill::Mark::Off, pill::Mark::Included, pill::Mark::Excluded],
            pill_control_on: true,
            round_favorite_on: true,
            name: "dev".to_owned(),
            password: "correct horse".to_owned(),
            password_visible: false,
            token: String::new(),
            search_inline: String::new(),
            progress: 0.42,
            card_selected: true,
            card_presses: 0,
            watched: false,
            episode_play_presses: 0,
            season_open: 0,
            hero_presses: 0,
            list_highlighted: true,
            list_clicks: 0,
            list_handle: None,
            avatar_row_presses: 0,
            dialog_open: false,
            dialog_saved: 0,
            menu_pick: None,
            popup_pick: None,
            sheet_open: false,
            sheet_pick: None,
            state_retries: 0,
            state_mode: 0,
            mascot_shut: false,
            mascot_puzzled: false,
            track_audio: 0,
            track_subtitles: 0,
            track_pick: None,
            countdown_presses: 0,
            countdown_fraction: 0.62,
            prompt_presses: 0,
            video_playing: true,
            video_progress: 0.35,
            subtitle_box: true,
            subtitles_changed: 1,
        }
    }
}

/// Colours for controls used in live examples: the theme's own inset track and brand fill.
pub fn control_colours(tokens: &Tokens) -> crate::widgets::segmented::Colours {
    crate::widgets::segmented::Colours {
        track: tokens.inset,
        hover: tokens.inset_hover,
        ink: tokens.ink,
        chosen: tokens.brand,
        chosen_ink: tokens.brand_foreground,
    }
}

/// Colours for the player's controls over a generated dark frame.
pub fn over_video_round() -> crate::widgets::round_button::Colours {
    crate::widgets::round_button::Colours {
        circle: theme::over_video::ROUND_HOVER,
        ink: theme::over_video::FOREGROUND,
        ink_hover: theme::over_video::FOREGROUND,
        on: theme::over_video::BRAND,
    }
}
