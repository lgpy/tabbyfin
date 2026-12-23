//! The player's one settings panel: audio, subtitles and general playback, with its tabs.
//!
//! The panel hangs from the gear button and every audio, subtitle and settings button opens it on
//! its tab. Its contents are read from the playing session each frame, so a change shows at once.

use std::time::Duration;

use jellyfin::models::MediaStreamType;
use rune::{Cursor, El, Icon, ScrollSpec, Tx, col, el, icon, row};
use tabbyfin_core::item_menu;
use tabbyfin_core::playback::{Adjustments, Aspect};
use tabbyfin_engine::playback::{NowPlaying, SLEEP_MINUTES, SleepTimer, SubtitleChoice};
use tabbyfin_engine::services::Services;
use tabbyfin_engine::tracks::{self, Choice, SUBTITLES_OFF};
use tabbyfin_i18n::tr;

use super::controls::{aspect_text, speed_text};
use super::subtitle_search::open_search;
use super::subtitle_sync::{open_sync, subtitle_sync_allowed};
use super::{PlayerPage, with};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Step, icons, phrase, select, setting_row, stepper, switch};

/// The key the settings panel hangs from (the gear button), and its open list.
pub(super) const SETTINGS_KEY: &str = "settings";
const SETTINGS_W: f32 = 340.;
const TRACK_ROWS_MAX_H: f32 = 180.;
const DELAY_ZERO: f64 = 0.05;

/// The tabs of the player's settings panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsTab {
    Audio,
    Subtitles,
    General,
}

impl SettingsTab {
    pub(super) const ALL: [Self; 3] = [Self::Audio, Self::Subtitles, Self::General];

    fn label(self) -> String {
        match self {
            Self::Audio => tr!("player-audio"),
            Self::Subtitles => tr!("player-subtitles"),
            Self::General => tr!("player-tab-general"),
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Self::Audio => &icons::AUDIOTRACK,
            Self::Subtitles => &icons::CLOSED_CAPTION,
            Self::General => &icons::SETTINGS,
        }
    }
}

/// The select box that's open in the settings panel, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsList {
    SecondSubtitle,
    Speed,
    Aspect,
}

/// The sleep timer's choices, in the order its stepper goes through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SleepChoice {
    Off,
    Minutes(u64),
    EndOfItem,
}

impl SleepChoice {
    fn stepped(self, step: Step) -> Self {
        let order: Vec<Self> = std::iter::once(Self::Off)
            .chain(SLEEP_MINUTES.map(Self::Minutes))
            .chain(std::iter::once(Self::EndOfItem))
            .collect();
        let at = order.iter().position(|choice| *choice == self).unwrap_or(0);
        match step {
            Step::Reset => Self::Off,
            Step::Down => order[at.saturating_sub(1)],
            Step::Up => order[(at + 1).min(order.len() - 1)],
        }
    }
}

impl PlayerPage {
    /// Where the sleep timer is among its choices.
    pub(super) fn sleep_choice(&self, sleep: Option<&SleepTimer>) -> SleepChoice {
        match sleep {
            None => SleepChoice::Off,
            Some(SleepTimer::EndOfItem(_)) => SleepChoice::EndOfItem,
            Some(SleepTimer::In(_)) => SleepChoice::Minutes(self.sleep_minutes),
        }
    }

    /// Sets or clears the sleep timer, unless a SyncPlay group controls the pause.
    pub(super) fn set_sleep(&mut self, choice: SleepChoice, services: &mut Services) {
        if !services.sleep_timer_offered() {
            return;
        }
        let item = services.playback.now_playing().map(|state| state.item.id.clone());
        let timer = match (choice, item) {
            (SleepChoice::Off, _) | (_, None) => None,
            (SleepChoice::Minutes(minutes), _) => {
                self.sleep_minutes = minutes;
                Some(SleepTimer::In(
                    std::time::Instant::now() + Duration::from_secs(minutes * 60),
                ))
            }
            (SleepChoice::EndOfItem, Some(item)) => Some(SleepTimer::EndOfItem(item)),
        };
        services.playback.set_sleep(timer);
    }
}

/// Which button lights up for `tab`: its own, or the gear for a tab without a button.
pub(super) fn lit_button(tab: SettingsTab, audio_button: bool, subtitles_button: bool) -> SettingsTab {
    match tab {
        SettingsTab::Audio if audio_button => tab,
        SettingsTab::Subtitles if subtitles_button => tab,
        _ => SettingsTab::General,
    }
}

/// The tabs this item offers: no Subtitles without any and no permission to search.
pub(super) fn tabs_for(subtitles_available: bool, can_search: bool) -> Vec<SettingsTab> {
    if !subtitles_available && !can_search {
        vec![SettingsTab::Audio, SettingsTab::General]
    } else {
        SettingsTab::ALL.to_vec()
    }
}

/// Opens the settings panel on `tab`, closing it when that tab's button is pressed while lit.
pub(super) fn press_settings(state: &mut State, tab: SettingsTab) {
    let Some(services) = state.browser().map(|browser| &browser.services) else {
        return;
    };
    let playing = services.playback.now_playing();
    let subtitles_available =
        playing.is_some_and(|playing| tracks::count(&playing.source, MediaStreamType::Subtitle) > 0);
    let can_search = can_search_subtitles(services);
    let tabs = tabs_for(subtitles_available, can_search);
    let Some(open) = state.page::<PlayerPage>().map(|page| page.settings_tab) else {
        return;
    };
    let current = if tabs.contains(&open) {
        open
    } else {
        SettingsTab::General
    };
    let open_panel = state.popup_open(SETTINGS_KEY);
    let audio_button = playing.is_some_and(|playing| tracks::count(&playing.source, MediaStreamType::Audio) > 1);
    let subtitles_button = subtitles_available || can_search;
    if open_panel && lit_button(current, audio_button, subtitles_button) == tab {
        state.close_popup();
        return;
    }
    if let Some((page, _, _)) = state.page_mut::<PlayerPage>() {
        page.settings_tab = tab;
        page.settings_list = None;
    }
    if !open_panel {
        state.toggle_panel_above(SETTINGS_KEY, settings_panel);
    }
}

/// Whether the user may search for subtitles for what plays.
pub(super) fn can_search_subtitles(services: &Services) -> bool {
    services.session.user.can_manage_subtitles()
        && services
            .playback
            .now_playing()
            .is_some_and(|playing| item_menu::can_search_subtitles(&playing.item))
}

/// The settings panel's body: the open tab's rows, a divider, and the tabs at the bottom.
pub(super) fn settings_panel(state: &State, scene: Scene) -> El {
    let look = scene.look;
    let services = scene.services;
    let Some(playing) = services.playback.now_playing() else {
        return col().key("player-settings-panel").w(SETTINGS_W);
    };
    let page = state.page::<PlayerPage>();
    let remembered = page.map_or(SettingsTab::General, |page| page.settings_tab);
    let open_list = page.and_then(|page| page.settings_list);
    let info_shown = page.is_some_and(|page| page.info_shown);
    let can_search = services.session.user.can_manage_subtitles() && item_menu::can_search_subtitles(&playing.item);
    let (audio_choices, subtitle_choices) = tracks::track_choices(&playing.source);
    let available = tabs_for(!subtitle_choices.is_empty(), can_search);
    let tab = if available.contains(&remembered) {
        remembered
    } else {
        SettingsTab::General
    };
    let body = match tab {
        SettingsTab::Audio => audio_tab(look, playing, &audio_choices),
        SettingsTab::Subtitles => subtitles_tab(look, scene, playing, &subtitle_choices, can_search, open_list),
        SettingsTab::General => general_tab(look, scene, playing, info_shown, open_list),
    };
    let index = available.iter().position(|&shown| shown == tab).unwrap_or(0);
    let choices = available.clone();
    let bar = crate::ui::tabs(
        look,
        "player-settings-tabs",
        available
            .iter()
            .map(|tab| (tab.icon(), tab.label()))
            .collect::<Vec<_>>(),
        index,
        move |state: &mut State, picked, tx: &mut Tx| {
            let Some(tab) = choices.get(picked).copied() else {
                return;
            };
            if let Some((page, _, _)) = state.page_mut::<PlayerPage>() {
                page.settings_tab = tab;
                page.settings_list = None;
                page.show_controls(tx);
            }
        },
    );
    col()
        .key("player-settings-panel")
        .w(SETTINGS_W)
        .gap(8.)
        .focus_group()
        .child(body)
        .child(divider(look))
        .child(bar)
}

fn audio_tab(look: Look, playing: &NowPlaying, choices: &[Choice]) -> El {
    let delay = playing.adjustments.audio_delay;
    let stepper = stepper(
        look,
        "audio-delay",
        tr!("player-delay"),
        delay_text(delay),
        delay.abs() >= DELAY_ZERO,
        |state, step, tx| {
            if let Some((page, _, services)) = state.page_mut::<PlayerPage>()
                && let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments)
            {
                adjustments.audio_delay = stepped_delay(adjustments.audio_delay, step);
                services.adjust(adjustments);
                page.show_controls(tx);
            }
        },
    );
    let selected = selected_value(choices, playing.audio.or(playing.source.default_audio_stream_index));
    let rows = track_rows(look, "audio-track", choices, selected, |value, state, tx| {
        with(move |page, services, tx| {
            services.change_audio(value);
            page.settings_list = None;
            page.show_controls(tx);
        })(state, tx);
    });
    col()
        .w_full()
        .gap(8.)
        .child(stepper)
        .child(divider(look))
        .child(track_list(look, tr!("player-no-audio-tracks"), rows))
}

fn subtitles_tab(
    look: Look,
    scene: Scene,
    playing: &NowPlaying,
    choices: &[Choice],
    can_search: bool,
    open_list: Option<SettingsList>,
) -> El {
    let mut rows = Vec::new();
    let default_subtitle = playing.source.default_subtitle_stream_index.filter(|&index| index >= 0);
    let subtitle_shown = match playing.subtitle {
        SubtitleChoice::Stream(index) => Some(index),
        SubtitleChoice::Off => None,
        SubtitleChoice::Auto => default_subtitle,
    };
    let secondary = if playing.mpv {
        let files = playing
            .is_transcoding()
            .then_some(playing.stream.subtitle_files.as_slice());
        tracks::secondary_choices(&playing.source, files, subtitle_shown)
    } else {
        Vec::new()
    };
    if !secondary.is_empty() {
        let selected = secondary
            .iter()
            .find(|choice| choice.value == playing.secondary_subtitle.unwrap_or(SUBTITLES_OFF))
            .map(|choice| choice.label.clone())
            .unwrap_or_else(|| tr!("player-subtitles-off"));
        rows.push(action_row(
            look,
            "second-subtitle",
            None,
            tr!("player-second-subtitle"),
            Some(selected),
            with(|page, _, _| {
                page.settings_list = if page.settings_list == Some(SettingsList::SecondSubtitle) {
                    None
                } else {
                    Some(SettingsList::SecondSubtitle)
                };
            }),
        ));
        if open_list == Some(SettingsList::SecondSubtitle) {
            let selected_value = selected_value(&secondary, Some(playing.secondary_subtitle.unwrap_or(SUBTITLES_OFF)));
            let options = track_rows(
                look,
                "second-subtitle-option",
                &secondary,
                selected_value,
                |value, state, tx| {
                    with(move |page, services, tx| {
                        page.settings_list = None;
                        services.change_secondary_subtitle((value != SUBTITLES_OFF).then_some(value));
                        page.show_controls(tx);
                    })(state, tx);
                },
            );
            rows.push(option_list(look, "second-subtitle-options", options));
        }
        rows.push(divider(look));
    }
    let options = !choices.is_empty();
    if options {
        let delay = playing.adjustments.subtitle_delay;
        rows.push(stepper(
            look,
            "subtitle-delay",
            tr!("player-delay"),
            delay_text(delay),
            delay.abs() >= DELAY_ZERO,
            |state, step, tx| {
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>()
                    && let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments)
                {
                    adjustments.subtitle_delay = stepped_delay(adjustments.subtitle_delay, step);
                    services.adjust(adjustments);
                    page.show_controls(tx);
                }
            },
        ));
        let scale = playing.adjustments.subtitle_scale;
        rows.push(stepper(
            look,
            "subtitle-size",
            tr!("player-size"),
            format!("{:.0}%", scale * 100.),
            (scale - 1.).abs() >= 0.005,
            |state, step, tx| {
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>()
                    && let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments)
                {
                    match step {
                        Step::Down => adjustments.subtitle_scale -= Adjustments::SCALE_STEP,
                        Step::Up => adjustments.subtitle_scale += Adjustments::SCALE_STEP,
                        Step::Reset => adjustments.subtitle_scale = 1.,
                    }
                    services.adjust(adjustments);
                    page.show_controls(tx);
                }
            },
        ));
        let position = playing.adjustments.subtitle_position;
        rows.push(stepper(
            look,
            "subtitle-position",
            tr!("player-position"),
            format!("{}%", Adjustments::BOTTOM.saturating_sub(position)),
            position != Adjustments::BOTTOM,
            |state, step, tx| {
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>()
                    && let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments)
                {
                    adjustments.subtitle_position = match step {
                        Step::Up => adjustments.subtitle_position.saturating_sub(Adjustments::POSITION_STEP),
                        Step::Down => adjustments.subtitle_position.saturating_add(Adjustments::POSITION_STEP),
                        Step::Reset => Adjustments::BOTTOM,
                    };
                    services.adjust(adjustments);
                    page.show_controls(tx);
                }
            },
        ));
        rows.push(divider(look));
    }
    let can_sync = !choices.is_empty() && subtitle_sync_allowed(scene.services);
    if can_search || can_sync {
        if can_search {
            rows.push(action_row(
                look,
                "search-subtitles",
                Some(&icons::SEARCH),
                tr!("player-search-subtitles"),
                None,
                |state: &mut State, _: &mut Tx| open_search(state),
            ));
        }
        if can_sync {
            rows.push(action_row(
                look,
                "sync-subtitle",
                Some(&icons::SYNC),
                tr!("subtitle-sync-entry"),
                None,
                |state: &mut State, _: &mut Tx| open_sync(state),
            ));
        }
        rows.push(divider(look));
    }
    let selected = match playing.subtitle {
        SubtitleChoice::Stream(index) => index,
        SubtitleChoice::Off => SUBTITLES_OFF,
        SubtitleChoice::Auto => default_subtitle.unwrap_or(SUBTITLES_OFF),
    };
    let selected = selected_value(choices, Some(selected));
    let tracks = track_rows(look, "subtitle-track", choices, selected, |value, state, tx| {
        with(move |page, services, tx| {
            let choice = match value {
                SUBTITLES_OFF => SubtitleChoice::Off,
                index => SubtitleChoice::Stream(index),
            };
            services.change_subtitle(choice);
            page.settings_list = None;
            page.show_controls(tx);
        })(state, tx);
    });
    rows.push(track_list(look, tr!("player-no-subtitles"), tracks));
    col().w_full().gap(8.).children(rows)
}

fn general_tab(
    look: Look,
    scene: Scene,
    playing: &NowPlaying,
    info_shown: bool,
    open_list: Option<SettingsList>,
) -> El {
    let services = scene.services;
    let mut rows = Vec::new();
    let info_key = "settings-info";
    let info =
        switch(look, info_key, tr!("player-info-title"), info_shown).on_press(move |state: &mut State, tx: &mut Tx| {
            let shown = !info_shown;
            if let Some((page, _, _)) = state.page_mut::<PlayerPage>() {
                page.set_info(shown);
                page.show_controls(tx);
            }
        });
    rows.push(setting_row(look, info_key, tr!("player-info-title"), None, info));
    if playing.mpv {
        rows.push(divider(look));
        let on = playing.deinterlace;
        let key = "settings-deinterlace";
        let deinterlace = switch(look, key, tr!("player-deinterlace"), on).on_press(with(move |page, services, tx| {
            services.set_deinterlace(!on);
            page.show_controls(tx);
        }));
        rows.push(setting_row(look, key, tr!("player-deinterlace"), None, deinterlace));
    }
    if playing.mpv {
        rows.push(divider(look));
        let current = playing.aspect;
        let key = "settings-aspect";
        rows.push(setting_row(
            look,
            key,
            tr!("player-aspect"),
            None,
            select(
                look,
                "settings-aspect-select",
                tr!("player-aspect"),
                aspect_text(current),
            )
            .w(150.)
            .on_press(with(|page, _, _| {
                page.settings_list = if page.settings_list == Some(SettingsList::Aspect) {
                    None
                } else {
                    Some(SettingsList::Aspect)
                };
            })),
        ));
        if open_list == Some(SettingsList::Aspect) {
            let options = Aspect::ALL.iter().enumerate().map(|(index, &aspect)| {
                track_row(
                    look,
                    format!("aspect-option-{index}"),
                    aspect_text(aspect),
                    aspect == current,
                    with(move |page, services, tx| {
                        page.settings_list = None;
                        services.set_aspect(aspect);
                        page.show_controls(tx);
                    }),
                )
            });
            rows.push(option_list(look, "aspect-options", options.collect()));
        }
    }
    let sleep = services.playback.sleep();
    let sleep_offered = services.sleep_timer_offered();
    if sleep_offered {
        rows.push(divider(look));
        let text = match sleep {
            None => tr!("player-sleep-off"),
            Some(SleepTimer::EndOfItem(_)) => tr!("player-sleep-end"),
            Some(SleepTimer::In(_)) => {
                let left = services.playback.sleep_left().unwrap_or_default();
                tr!("player-sleep-left", minutes = left.as_secs().div_ceil(60).max(1))
            }
        };
        let shifted = sleep.is_some();
        rows.push(stepper(
            look,
            "settings-sleep",
            tr!("player-sleep"),
            text,
            shifted,
            |state, step, tx| {
                if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
                    let choice = page.sleep_choice(services.playback.sleep()).stepped(step);
                    page.set_sleep(choice, services);
                    page.show_controls(tx);
                }
            },
        ));
    }
    rows.push(divider(look));
    if playing.group_item.is_some() {
        rows.push(setting_row(
            look,
            "settings-speed",
            tr!("player-speed"),
            None,
            phrase(look, theme::SM, look.ink_muted, tr!("player-normal-in-syncplay")),
        ));
    } else {
        let current = playing.adjustments.speed;
        rows.push(setting_row(
            look,
            "settings-speed",
            tr!("player-speed"),
            None,
            select(look, "settings-speed-select", tr!("player-speed"), speed_text(current))
                .w(150.)
                .on_press(with(|page, _, _| {
                    page.settings_list = if page.settings_list == Some(SettingsList::Speed) {
                        None
                    } else {
                        Some(SettingsList::Speed)
                    };
                })),
        ));
        if open_list == Some(SettingsList::Speed) {
            let selected = Adjustments::SPEEDS
                .iter()
                .position(|speed| (speed - current).abs() < 1e-6)
                .unwrap_or(2);
            let options = Adjustments::SPEEDS.iter().enumerate().map(|(index, &speed)| {
                track_row(
                    look,
                    format!("speed-option-{index}"),
                    speed_text(speed),
                    index == selected,
                    with(move |page, services, tx| {
                        page.settings_list = None;
                        if let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments) {
                            adjustments.speed = speed;
                            services.adjust(adjustments);
                            page.show_controls(tx);
                        }
                    }),
                )
            });
            rows.push(option_list(look, "speed-options", options.collect()));
        }
    }
    col().w_full().gap(8.).children(rows)
}

fn selected_value(choices: &[Choice], wanted: Option<i32>) -> Option<i32> {
    wanted
        .filter(|value| choices.iter().any(|choice| choice.value == *value))
        .or_else(|| choices.first().map(|choice| choice.value))
}

fn track_rows(
    look: Look,
    prefix: &'static str,
    choices: &[Choice],
    selected: Option<i32>,
    act: impl Fn(i32, &mut State, &mut Tx) + 'static,
) -> Vec<El> {
    let act = std::rc::Rc::new(act);
    choices
        .iter()
        .map(|choice| {
            let value = choice.value;
            let act = act.clone();
            let key = if value == SUBTITLES_OFF {
                format!("{prefix}-off")
            } else {
                format!("{prefix}-{value}")
            };
            track_row(
                look,
                key,
                choice.label.clone(),
                selected == Some(value),
                move |state, tx| act(value, state, tx),
            )
        })
        .collect()
}

/// A row picking one track or option, ticked while it's the chosen one.
pub(super) fn track_row(
    look: Look,
    key: impl Into<String>,
    label: String,
    checked: bool,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let tick = icon(&icons::CHECK, 16.)
        .color(look.brand)
        .opacity(if checked { 1. } else { 0. });
    let key: String = key.into();
    row()
        .key(key)
        .w_full()
        .min_h(36.)
        .shrink_by(0.)
        .px(10.)
        .gap(8.)
        .items_center()
        .radius(10.)
        .hover_fill(look.inset_hover)
        .role("menuitemradio")
        .label(label.clone())
        .checked(checked)
        .focusable(true)
        .press_on_return()
        .focus_highlight(look.inset_hover)
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| act(state, tx))
        .child(phrase(look, theme::SM, look.ink, label).grow(1.).truncate())
        .child(tick)
}

fn action_row(
    look: Look,
    key: &str,
    glyph: Option<&'static Icon>,
    label: String,
    detail: Option<String>,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let mut words = col()
        .grow(1.)
        .shrink()
        .child(phrase(look, theme::SM, look.ink, label.clone()).truncate());
    if let Some(detail) = detail {
        words = words.child(phrase(look, theme::XS, look.ink_muted, detail).truncate());
    }
    let mut line = row()
        .key(key.to_owned())
        .w_full()
        .min_h(36.)
        .shrink_by(0.)
        .px(10.)
        .py(4.)
        .gap(10.)
        .items_center()
        .radius(10.)
        .hover_fill(look.inset_hover)
        .role("menuitem")
        .label(label)
        .focusable(true)
        .press_on_return()
        .focus_highlight(look.inset_hover)
        .focus_ring(2., -2., look.brand)
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| act(state, tx));
    if let Some(glyph) = glyph {
        line = line.child(icon(glyph, 18.).color(look.ink_muted));
    }
    line.child(words)
}

fn track_list(look: Look, empty: impl Into<String>, rows: Vec<El>) -> El {
    if rows.is_empty() {
        return phrase(look, theme::SM, look.ink_muted, empty.into());
    }
    col()
        .w_full()
        .max_h(TRACK_ROWS_MAX_H)
        .gap(2.)
        .scroll(ScrollSpec::default())
        .focus_group()
        .children(rows)
}

fn option_list(look: Look, key: &str, rows: Vec<El>) -> El {
    col()
        .key(key.to_owned())
        .w_full()
        .max_h(TRACK_ROWS_MAX_H)
        .gap(2.)
        .padding(4.)
        .radius(10.)
        .fill(look.inset)
        .border(1., look.surface_border)
        .scroll(ScrollSpec::default())
        .focus_group()
        .children(rows)
}

fn divider(look: Look) -> El {
    el().w_full().h(1.).shrink_by(0.).fill(look.surface_border)
}

fn delay_text(seconds: f64) -> String {
    let text = if seconds.abs() < DELAY_ZERO {
        "0.0".to_owned()
    } else {
        format!("{seconds:+.1}")
    };
    format!("{} s", tabbyfin_i18n::decimal(text))
}

fn stepped_delay(delay: f64, step: Step) -> f64 {
    match step {
        Step::Down => delay - Adjustments::DELAY_STEP,
        Step::Up => delay + Adjustments::DELAY_STEP,
        Step::Reset => 0.,
    }
}
