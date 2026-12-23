//! The bars' menus: versions, the queue, chapters, audio, subtitles and the player's settings.

use jellyfin::models::MediaStreamType;
use rune::El;
use tabbyfin_engine::playback::{NowPlaying, PlayOptions};
use tabbyfin_engine::tracks;
use tabbyfin_i18n::tr;

use super::chapters::{CHAPTERS_KEY, chapters_panel};
use super::controls::control;
use super::queue::{QUEUE_KEY, toggle_queue};
use super::settings::{SETTINGS_KEY, SettingsTab, can_search_subtitles, lit_button, press_settings, tabs_for};
use super::{PlayerPage, with};
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{Entry, Item, icons, select};

/// The key the version menu hangs from.
const VERSIONS_KEY: &str = "version";

impl PlayerPage {
    /// Their buttons, left to right, between Next and full screen. Each opens a menu or a panel
    /// over the bar.
    pub(super) fn menu_buttons(&self, state: &State, scene: Scene, playing: &NowPlaying) -> Vec<El> {
        let look = scene.look;
        let services = scene.services;
        let (audio_choices, subtitle_choices) = tracks::track_choices(&playing.source);
        let audio_button = tracks::count(&playing.source, MediaStreamType::Audio) > 1 || audio_choices.len() > 1;
        let subtitles_button = tracks::count(&playing.source, MediaStreamType::Subtitle) > 0;
        let can_search = can_search_subtitles(services);
        let settings_open = state.popup_open(SETTINGS_KEY);
        let remembered = state
            .page::<PlayerPage>()
            .map_or(SettingsTab::General, |page| page.settings_tab);
        let tabs = tabs_for(!subtitle_choices.is_empty(), can_search);
        let current = if tabs.contains(&remembered) {
            remembered
        } else {
            SettingsTab::General
        };
        let lit = settings_open.then(|| lit_button(current, audio_button, subtitles_button || can_search));
        let mut buttons = Vec::new();
        if playing.versions.len() >= 2 {
            let name = playing
                .versions
                .iter()
                .find(|version| version.id == playing.source.id)
                .or_else(|| playing.versions.first())
                .map_or_else(|| tr!("player-version"), |version| version.name.clone());
            buttons.push(
                select(look, VERSIONS_KEY, tr!("player-version"), name)
                    .w(140.)
                    .focusable(false)
                    .on_press(|state: &mut State, _: &mut rune::Tx| {
                        state.toggle_menu_above(VERSIONS_KEY, versions_menu);
                    }),
            );
        }
        let group = playing.group_item.is_some();
        let queue_open = state.popup_open(QUEUE_KEY);
        if !group && (queue_open || services.playback.queued().len() > 0) {
            buttons.push(
                control(
                    scene,
                    QUEUE_KEY,
                    &icons::PLAYLIST_PLAY,
                    tr!("player-queue"),
                    Some(queue_open),
                )
                .on_press(|state: &mut State, tx: &mut rune::Tx| toggle_queue(state, tx)),
            );
        }
        let chapters_open = state.popup_open(CHAPTERS_KEY);
        if playing.chapters.len() >= 2 {
            buttons.push(
                control(
                    scene,
                    CHAPTERS_KEY,
                    &icons::VIEW_LIST,
                    tr!("player-chapters"),
                    Some(chapters_open),
                )
                .on_press(|state: &mut State, _: &mut rune::Tx| {
                    state.toggle_panel_above(CHAPTERS_KEY, chapters_panel);
                }),
            );
        }
        if audio_button {
            buttons.push(
                control(
                    scene,
                    "audio",
                    &icons::AUDIOTRACK,
                    tr!("player-audio"),
                    Some(lit == Some(SettingsTab::Audio)),
                )
                .on_press(|state: &mut State, _: &mut rune::Tx| {
                    press_settings(state, SettingsTab::Audio);
                }),
            );
        }
        if subtitles_button || can_search {
            buttons.push(
                control(
                    scene,
                    "subtitles",
                    &icons::CLOSED_CAPTION,
                    tr!("player-subtitles"),
                    Some(lit == Some(SettingsTab::Subtitles)),
                )
                .on_press(|state: &mut State, _: &mut rune::Tx| {
                    press_settings(state, SettingsTab::Subtitles);
                }),
            );
        }
        buttons.push(
            control(
                scene,
                SETTINGS_KEY,
                &icons::SETTINGS,
                tr!("player-settings"),
                Some(lit == Some(SettingsTab::General)),
            )
            .on_press(|state: &mut State, _: &mut rune::Tx| {
                press_settings(state, SettingsTab::General);
            }),
        );
        buttons
    }
}

fn versions_menu(state: &State) -> Vec<Entry> {
    let Some(playing) = state
        .browser()
        .and_then(|browser| browser.services.playback.now_playing())
    else {
        return Vec::new();
    };
    let mut entries = vec![Entry::Heading(tr!("player-version"))];
    for (index, version) in playing.versions.iter().enumerate() {
        let id = version.id.clone();
        entries.push(Entry::Item(
            Item::new(
                format!("version-{index}"),
                version.name.clone(),
                move |state: &mut State, tx: &mut rune::Tx| {
                    let id = id.clone();
                    with(move |page, services, tx| {
                        services.reload(PlayOptions {
                            media_source_id: Some(id.clone()),
                            ..Default::default()
                        });
                        page.show_controls(tx);
                    })(state, tx);
                },
            )
            .checked(version.id == playing.source.id),
        ));
    }
    entries
}
