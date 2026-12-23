//! Playing an item from a page: what its Play button does and says, and the options a page
//! hands the engine (its version, start point and synced subtitle).

use std::time::Duration;

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{El, Tx};
use tabbyfin_engine::item_actions::MenuAction;
use tabbyfin_engine::item_menu::{is_playable, resume_point};
use tabbyfin_engine::playback::{PlayOptions, SubtitleChoice};
use tabbyfin_engine::tracks;
use tabbyfin_i18n::item_text::time_left;
use tabbyfin_i18n::tr;

use super::playlists::AddToPlaylist;
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{Button, icons};

/// What a Play button does with an item: plays it from where it was left, or a series' or
/// season's next episode. Nothing for what can't be played (a library).
pub fn play_action(item: &BaseItemDto) -> Option<MenuAction> {
    if is_playable(item) {
        let start = resume_point(item);
        Some(MenuAction::Play { start })
    } else {
        matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season).then_some(MenuAction::UpNext)
    }
}

/// The hero's main button for an item that plays: Play, or Resume with the time left.
pub fn play_button(scene: Scene, key: String, item: &BaseItemDto) -> Option<El> {
    let action = play_action(item)?;
    let resume = resume_point(item).is_some();
    let words = if resume { tr!("item-resume") } else { tr!("item-play") };
    let mut button = Button::brand(key, words).icon(&icons::PLAY_ARROW).height(44.);
    if let Some(left) = resume.then(|| time_left(item, item.run_time_ticks)).flatten() {
        button = button.note(left);
    }
    let item = item.clone();
    Some(
        button
            .build(scene.look)
            .on_press(move |state: &mut State, _: &mut Tx| state.carry_out(action, &item)),
    )
}

/// The options to play `item` with: from `start` when a chapter or resume point was chosen, on
/// `media_source_id` when the version was picked, and with a synced subtitle at `synced_subtitle`
/// unless the item is downloaded or automatic selection is on. Unset choices stay the server's
/// defaults.
pub fn play_options(
    item: &BaseItemDto,
    media_source_id: Option<String>,
    start: Option<Ticks>,
    synced_subtitle: Option<&str>,
    downloaded: bool,
) -> PlayOptions {
    let subtitle = synced_subtitle
        .filter(|_| !downloaded)
        .and_then(|path| {
            item.media_sources
                .iter()
                .find(|source| media_source_id.as_deref().is_none_or(|id| source.id == id))
                .and_then(|source| tracks::external_subtitle(source, path))
                .map(|stream| SubtitleChoice::Stream(stream.index))
        })
        .unwrap_or_default();
    PlayOptions {
        start: start.map(Duration::from),
        media_source_id,
        subtitle,
        ..Default::default()
    }
}

impl State {
    /// Does what a menu or a button chose for an item. *Add to playlist…* opens the dialog;
    /// *Play from here* with no list behind it plays the item alone.
    pub(crate) fn carry_out(&mut self, action: MenuAction, item: &BaseItemDto) {
        let dialog = if let Some(browser) = self.browser_mut() {
            match browser.services.carry_out(action, item) {
                Some(MenuAction::AddToPlaylist) => Some(AddToPlaylist::new(item, &browser.requests)),
                Some(MenuAction::PlayFromHere) => {
                    browser.services.play_from_here(vec![item.clone()]);
                    None
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(dialog) = dialog {
            self.open_dialog(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn film(sources: &serde_json::Value) -> BaseItemDto {
        serde_json::from_value(json!({
            "Id": "film",
            "Name": "Film",
            "Type": "Movie",
            "MediaSources": sources,
        }))
        .expect("a film")
    }

    /// The page's picked version and the chapter's start become the request's options; without
    /// a picked version the server chooses.
    #[test]
    fn the_chosen_version_and_start_go_to_playback() {
        let item = film(&json!([
            { "Id": "one" },
            { "Id": "two" }
        ]));
        let options = play_options(&item, Some("two".into()), Some(Ticks(10_000_000)), None, false);
        assert_eq!(options.media_source_id.as_deref(), Some("two"));
        assert_eq!(options.start, Some(Duration::from_secs(1)));
        assert_eq!(options.subtitle, SubtitleChoice::Auto);
        // A single version is left to the server's default source.
        let options = play_options(&item, None, None, None, false);
        assert_eq!(options.media_source_id, None);
        assert_eq!(options.start, None);
    }

    /// A synced subtitle plays on the chosen version, unless the file is downloaded or its
    /// stream is gone.
    #[test]
    fn a_synced_subtitle_plays_with_its_track() {
        let item = film(&json!([
            {
                "Id": "one",
                "MediaStreams": [
                    { "Index": 3, "Type": "Subtitle", "IsExternal": true, "Path": "/subs/film.srt" }
                ]
            },
            {
                "Id": "two",
                "MediaStreams": []
            }
        ]));
        let options = play_options(&item, Some("one".into()), None, Some("/subs/film.srt"), false);
        assert_eq!(options.subtitle, SubtitleChoice::Stream(3));
        let options = play_options(&item, Some("two".into()), None, Some("/subs/film.srt"), false);
        assert_eq!(options.subtitle, SubtitleChoice::Auto);
        let options = play_options(&item, Some("one".into()), None, Some("/subs/film.srt"), true);
        assert_eq!(options.subtitle, SubtitleChoice::Auto);
    }
}
