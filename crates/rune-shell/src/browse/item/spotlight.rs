//! Spotlight's top for an item's page: the hero (a collection's 360 tall, a playlist's 296), its
//! words, its actions and notes, and the version picker under it.

use std::time::{Duration, SystemTime};

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, MediaSourceInfo};
use rune::{Cursor, El, Icon, Tx, col, row, text};
use tabbyfin_core::item_menu;
use tabbyfin_engine::downloads::{ChildrenProgress, DownloadState, Downloads};
use tabbyfin_engine::item_menu::{is_favorite, is_played};
use tabbyfin_i18n::item_text::{episode_label, runtime_text, time_left};
use tabbyfin_i18n::tr;

use super::ItemAction;
use super::ItemPage;
use super::data::ItemData;
use super::localtime::hour_minute;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    Button, Entry, Item, SIDE, action, genres, hero_name, hero_picture, icons, meta_line, place_key, select,
};

/// An item's hero on its page, in a window 1080 tall.
const HERO_H: f32 = 666.;
/// A collection's hero.
pub(super) const COLLECTION_H: f32 = 360.;
/// A playlist's hero.
pub(super) const PLAYLIST_H: f32 = 296.;
/// How far a hero's picture runs on under what's below it, and how much of its foot fades.
pub(super) const PICTURE_BELOW: f32 = 130.;
pub(super) const PICTURE_FADE: f32 = 250.;
const NAME_SIZE: f32 = 46.;
const BUTTON_H: f32 = 52.;
const RESUME_W: f32 = 340.;
const VERSION_W: f32 = 260.;

/// What a hero's Play and Resume say where pages differ: their labels (a show's name the
/// episode they start), their notes (when it ends, the time left and when it ends) and how far
/// through it Resume carries on.
pub(super) struct HeroLook {
    pub play: String,
    pub play_note: Option<String>,
    pub resume: String,
    pub resume_note: Option<String>,
    pub progress: Option<f32>,
    /// Which toggles were just turned on.
    pub popped: Popped,
}

/// The toggles turned on since the page opened, whose icons popped in as they were.
#[derive(Clone, Copy, Default)]
pub(super) struct Popped {
    pub played: bool,
    pub favorite: bool,
}

/// The media source a page is showing: the version picked in its picker, or the item's own.
pub(super) fn selected_source(item: &BaseItemDto, version: usize) -> Option<&MediaSourceInfo> {
    let sources = &item.media_sources;
    sources.get(version.min(sources.len().saturating_sub(1)))
}

/// The chosen version's media source id, when the item has more than one.
pub(super) fn selected_version_id(item: &BaseItemDto, version: usize) -> Option<&str> {
    let count = item.media_sources.len();
    (count > 1)
        .then(|| selected_source(item, version).map(|source| source.id.as_str()))
        .flatten()
}

/// A version's name, or its number where the server didn't name it.
pub(super) fn version_label(source: &MediaSourceInfo, index: usize) -> String {
    source
        .name
        .clone()
        .unwrap_or_else(|| tr!("item-version-number", number = (index + 1)))
}

/// The item whose picture heads a collection's or a playlist's hero: its own backdrop where it
/// has one, else the first of its loaded entries with a backdrop, else itself.
pub(super) fn first_art(data: &ItemData) -> &BaseItemDto {
    if data.item.backdrop_image().is_some() {
        return &data.item;
    }
    data.loaded_children()
        .into_iter()
        .find(|child| child.backdrop_image().is_some())
        .unwrap_or(&data.item)
}

/// An item's hero on its page, and its actions.
pub(super) fn top(
    scene: Scene,
    data: &ItemData,
    actions: &[ItemAction],
    version: usize,
    popped: Popped,
    action_section: usize,
) -> El {
    let item = &data.item;
    let source = selected_source(item, version);
    let runtime = source.and_then(|source| source.run_time_ticks).or(item.run_time_ticks);
    let list = matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist);
    let (words_top, height) = match item.kind {
        BaseItemKind::Playlist => (84., PLAYLIST_H),
        BaseItemKind::BoxSet => (84., COLLECTION_H),
        _ => hero_room(scene.height, HERO_H),
    };
    let name = match item.kind {
        BaseItemKind::Episode => [episode_label(item), item.name.clone()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        _ => item.name.clone(),
    };
    let look = scene.look;
    let words_w = words_width(scene);
    let mut words = words_column(words_top);
    let overline = |words: String| text(words).font(look.medium(theme::SM)).color(look.brand);
    match item.kind {
        BaseItemKind::BoxSet => words = words.child(overline(tr!("item-collection")).key("overline")),
        BaseItemKind::Playlist => words = words.child(overline(tr!("item-playlist-overline")).key("overline")),
        BaseItemKind::Episode => {
            if let Some(series) = &item.series_name {
                let mut line = overline(series.clone()).key("series");
                if let Some(id) = &item.series_id {
                    let id = id.clone();
                    line = line
                        .role("link")
                        .focusable(true)
                        .press_on_return()
                        .focus_ring(2., 3., look.brand)
                        .cursor(Cursor::Pointer)
                        .on_press(move |state: &mut State, tx: &mut Tx| {
                            if let Some(browser) = state.browser_mut() {
                                browser.open_id(id.clone(), tx);
                            }
                        });
                }
                words = words.child(line);
            }
        }
        _ => {}
    }
    let tail = match item.kind {
        BaseItemKind::BoxSet => Some(collection_meta(data)),
        BaseItemKind::Playlist => Some(playlist_meta(data)),
        _ => genres(item),
    };
    let logo = if list { [360., 80.] } else { [470., 132.] };
    words = words
        .child(hero_name(scene, item, NAME_SIZE, logo, name).mb(if list { 0. } else { 8. }))
        .child(meta_line(look, item, runtime, tail));
    if !list && let Some(overview) = item.overview.as_ref().filter(|_| !scene.hides(item)) {
        words = words.children(overview_words(look, overview, words_w));
    }
    let (ends, resume_note) = notes(item, runtime);
    let hero_look = HeroLook {
        play: tr!("item-play"),
        play_note: ends,
        resume: tr!("item-resume"),
        resume_note,
        progress: item_menu::progress(item),
        popped,
    };
    words = words.child(action_rows(scene, item, actions, &hero_look, action_section).mt(10.));
    let picture = if list { first_art(data) } else { item };
    let (below, fade) = if list {
        (0., 160.)
    } else {
        (PICTURE_BELOW, PICTURE_FADE)
    };
    col()
        .w_full()
        .min_h(height)
        .shrink_by(0.)
        .child(hero_picture(scene, picture, height + below, fade))
        .child(words)
}

/// Where a hero's words start and how tall it is in a window `height` tall, `most` at the tallest.
pub(super) fn hero_room(height: f32, most: f32) -> (f32, f32) {
    let top = (height * 0.139).clamp(96., 150.);
    (top, (height * most / 1080.).clamp(540., most))
}

/// How wide the words over a hero's picture are.
pub(super) fn words_width(scene: Scene) -> f32 {
    (scene.width * 0.42)
        .clamp(1., 560.)
        .min((scene.width - 2. * SIDE).max(1.))
}

/// The column a hero's words stand in, `top` down from the window's.
pub(super) fn words_column(top: f32) -> El {
    col().w_full().px(SIDE).pt(top).shrink_by(0.).items_start().gap(12.)
}

/// An item's overview over its picture, four lines of it.
pub(super) fn overview_words(look: Look, overview: &str, width: f32) -> Option<El> {
    (!overview.is_empty()).then(|| {
        text(overview.to_owned())
            .key("overview")
            .font(look.text(theme::BASE).lh(1.5 * look.text(theme::BASE).size))
            .color(look.ink)
            .max_lines(4)
            .w(width)
    })
}

/// What Play and Resume say at their right: when the item will be over, and what's left and when
/// that will be over.
pub(super) fn notes(item: &BaseItemDto, runtime: Option<Ticks>) -> (Option<String>, Option<String>) {
    let ends = ends_note(item, runtime);
    let resume = match (time_left(item, runtime), &ends) {
        (Some(left), Some(ends)) => Some(format!("{left}, {ends}")),
        (left, ends) => left.or_else(|| ends.clone()),
    };
    (ends, resume)
}
/// When the item will be over: `ends 23:41`, from `runtime` and its position.
fn ends_note(item: &BaseItemDto, runtime: Option<Ticks>) -> Option<String> {
    let runtime = runtime.filter(|ticks| ticks.0 > 0)?;
    let position = item
        .user_data
        .as_ref()
        .map_or(Ticks(0), |data| data.playback_position_ticks.min(Ticks(runtime.0)));
    let left = Duration::from(Ticks((runtime.0 - position.0).max(0)));
    let (hour, minute) = hour_minute(SystemTime::now() + left)?;
    Some(tr!("item-ends-note", time = format!("{hour:02}:{minute:02}")))
}

/// The hero's actions: Play or Resume on a line of its own (Play all beside Shuffle, for a list),
/// and under it the rest, each with its name, and More.
pub(super) fn action_rows(
    scene: Scene,
    item: &BaseItemDto,
    actions: &[ItemAction],
    look: &HeroLook,
    action_section: usize,
) -> El {
    let theme_look = scene.look;
    let played = is_played(item);
    let favorite = is_favorite(item);
    let download = download_look(&scene.services.downloads, item);
    let mut main = row().gap(12.).items_center();
    let mut rest = row().gap(10.).items_center().flex_wrap();
    let (mut mains, mut others) = (0, 0);
    for (index, &chosen) in actions.iter().enumerate() {
        let key = place_key(tabbyfin_core::browse::Position {
            section: action_section,
            index,
        });
        let pressed = move |state: &mut State, tx: &mut Tx| super::run_action(state, chosen, tx);
        let first = |label: String| {
            Button::brand(key.clone(), label)
                .icon(&icons::PLAY_ARROW)
                .height(theme_look.grown(BUTTON_H))
        };
        let main_button = match chosen {
            ItemAction::PlayAll => Some(first(tr!("item-play-all"))),
            ItemAction::Resume(_) => Some(
                first(look.resume.clone())
                    .note(look.resume_note.clone().unwrap_or_default())
                    .filled(look.progress)
                    .min_w(RESUME_W),
            ),
            ItemAction::Play => Some(first(look.play.clone()).note(look.play_note.clone().unwrap_or_default())),
            ItemAction::Shuffle => Some(
                Button::frosted(key.clone(), tr!("item-shuffle"))
                    .icon(&icons::SHUFFLE)
                    .height(theme_look.grown(BUTTON_H)),
            ),
            _ => None,
        };
        if let Some(button) = main_button {
            main = main.child(button.build(theme_look).on_press(pressed));
            mains += 1;
            continue;
        }
        let plain =
            |glyph, label: String| action(theme_look, key.clone(), glyph, Some(label.clone()), label, None, false);
        let button = match chosen {
            ItemAction::PlayFromStart => action(
                theme_look,
                key.clone(),
                &icons::REPLAY,
                Some(tr!("item-from-start")),
                tr!("item-play-from-beginning"),
                None,
                false,
            ),
            ItemAction::Trailer => {
                let own = item.local_trailer_count.unwrap_or(0) > 0;
                plain(
                    if own { &icons::MOVIE } else { &icons::OPEN_IN_NEW },
                    tr!("item-trailer"),
                )
            }
            ItemAction::TogglePlayed => action(
                theme_look,
                key.clone(),
                if played { &icons::CHECK_CIRCLE } else { &icons::CHECK },
                Some(tr!("item-watched")),
                tr!("item-watched"),
                Some(played),
                played && look.popped.played,
            ),
            ItemAction::ToggleFavorite => action(
                theme_look,
                key.clone(),
                if favorite {
                    &icons::FAVORITE
                } else {
                    &icons::FAVORITE_OUTLINE
                },
                Some(tr!("item-favorite")),
                tr!("item-favorite"),
                Some(favorite),
                favorite && look.popped.favorite,
            ),
            ItemAction::Download => action(
                theme_look,
                key.clone(),
                download.icon,
                Some(download.label.clone()),
                download.tooltip.clone(),
                download.on,
                false,
            ),
            ItemAction::More => {
                let menu_key = key.clone();
                let menu_item = item.clone();
                action(
                    theme_look,
                    key.clone(),
                    &icons::MORE_HORIZ,
                    None,
                    tr!("item-more"),
                    None,
                    false,
                )
                .on_press(move |state: &mut State, _: &mut Tx| {
                    state.toggle_menu(&menu_key, super::more_menu(menu_item.clone()));
                })
            }
            _ => continue,
        };
        let button = if chosen == ItemAction::More {
            button
        } else {
            button.on_press(pressed)
        };
        rest = rest.child(button);
        others += 1;
    }
    // A list has only More besides, which goes on the same line.
    if mains > 0 && others == 1 {
        return main.child(rest);
    }
    let mut lines = col().items_start().gap(12.);
    if mains > 0 {
        lines = lines.child(main);
    }
    if others > 0 {
        lines = lines.child(rest);
    }
    lines
}
/// How a Download button looks, from where the item's download stands.
pub(super) struct DownloadLook {
    pub icon: &'static Icon,
    /// Where it stands, in a word.
    pub label: String,
    /// What it is now and what a click does, as its tooltip and accessible name.
    pub tooltip: String,
    pub on: Option<bool>,
}

/// The Download button for `item`. A series or season counts its episodes.
pub(super) fn download_look(downloads: &Downloads, item: &BaseItemDto) -> DownloadLook {
    let look = |icon, tooltip: String, on| {
        let label = match on {
            Some(true) => tr!("item-downloaded"),
            Some(false) => tr!("item-download"),
            None => tr!("item-downloading"),
        };
        DownloadLook {
            icon,
            label,
            tooltip,
            on,
        }
    };
    if let Some(children) = downloads.children_progress(item) {
        return children_look(children);
    }
    match downloads.state(&item.id) {
        None => look(&icons::DOWNLOAD, tr!("item-download"), Some(false)),
        Some(DownloadState::Queued | DownloadState::Paused) => {
            look(&icons::DOWNLOADING, tr!("item-waiting-to-download"), None)
        }
        Some(DownloadState::Downloading { done, total }) => {
            let share = total.filter(|&total| total > 0).map(|total| done as f32 / total as f32);
            let so_far = match share {
                Some(share) => format!("{:.0}%", share * 100.),
                None => tabbyfin_engine::downloads::bytes(done),
            };
            look(
                &icons::DOWNLOADING,
                tr!("item-downloading-progress", progress = so_far.as_str()),
                None,
            )
        }
        Some(DownloadState::Done { size }) => look(
            &icons::DOWNLOAD_DONE,
            tr!("item-downloaded-size", size = tabbyfin_engine::downloads::bytes(size)),
            Some(true),
        ),
        Some(DownloadState::Failed(message)) => DownloadLook {
            icon: &icons::ERROR_OUTLINE,
            label: tr!("item-retry-download"),
            tooltip: tr!("item-download-failed", message = message.as_str()),
            on: None,
        },
    }
}

fn children_look(children: ChildrenProgress) -> DownloadLook {
    if children.pending > 0 {
        DownloadLook {
            icon: &icons::DOWNLOADING,
            label: tr!("item-downloading"),
            tooltip: tr!("item-downloading-episodes", count = children.pending),
            on: None,
        }
    } else if children.done > 0 {
        DownloadLook {
            icon: &icons::DOWNLOAD_DONE,
            label: tr!("item-downloaded"),
            tooltip: tr!("item-downloaded-rest", count = children.done),
            on: Some(true),
        }
    } else {
        DownloadLook {
            icon: &icons::DOWNLOAD,
            label: tr!("item-download"),
            tooltip: tr!("item-download-all-episodes"),
            on: Some(false),
        }
    }
}

/// The version picker's row under the hero, when the item has more than one version.
pub(super) fn version_picker(scene: Scene, item: &BaseItemDto, version: usize, section: usize) -> El {
    let look = scene.look;
    let sources = &item.media_sources;
    let current = version.min(sources.len().saturating_sub(1));
    let key = place_key(tabbyfin_core::browse::Position { section, index: 0 });
    let name = version_label(&sources[current], current);
    let item_id = item.id.clone();
    let source_list = sources.clone();
    let menu_key = key.clone();
    row()
        .key("version-row")
        .w_full()
        .px(SIDE)
        .gap(16.)
        .items_center()
        .child(
            text(tr!("item-version"))
                .key("version-label")
                .font(look.text(theme::SM))
                .color(look.ink_muted)
                .w(90.)
                .shrink_by(0.),
        )
        .child(
            select(look, key, tr!("item-version"), name)
                .w(VERSION_W)
                .h(28.)
                .no_press_on_return()
                .on_press(move |state: &mut State| {
                    state.toggle_menu(&menu_key, version_menu(item_id.clone(), source_list.clone()));
                }),
        )
}

/// The version picker's menu: an item's versions, the chosen one checked.
fn version_menu(item_id: String, sources: Vec<MediaSourceInfo>) -> impl Fn(&State) -> Vec<Entry> + 'static {
    move |state: &State| {
        let current = state
            .page::<ItemPage>()
            .filter(|page| page.id == item_id)
            .map_or(0, |page| page.version.min(sources.len().saturating_sub(1)));
        let mut entries = vec![Entry::Heading(tr!("item-version"))];
        entries.extend(sources.iter().enumerate().map(|(index, source)| {
            let id = item_id.clone();
            Entry::Item(
                Item::new(
                    format!("version-{index}"),
                    version_label(source, index),
                    move |state, _| {
                        if let Some((page, _, _)) = state.page_mut::<ItemPage>()
                            && page.id == id
                        {
                            page.version = index;
                        }
                    },
                )
                .checked(index == current),
            )
        }));
        entries
    }
}

/// A collection's line: `7 films · 1993-2023 · 15h 40m`.
pub(super) fn collection_meta(data: &ItemData) -> String {
    let loaded = data.loaded_children();
    let mut parts = vec![count_line(&loaded, data.children_total())];
    let years: Vec<i32> = loaded.iter().filter_map(|child| child.production_year).collect();
    match (years.iter().min(), years.iter().max()) {
        (Some(first), Some(last)) if first == last => parts.push(first.to_string()),
        (Some(first), Some(last)) => parts.push(format!("{first}-{last}")),
        _ => {}
    }
    if let Some(total) = total_runtime(&loaded) {
        parts.push(total);
    }
    parts.join(" · ")
}

/// A playlist's line: `5 films · 10h 25m`.
pub(super) fn playlist_meta(data: &ItemData) -> String {
    let loaded = data.loaded_children();
    let mut parts = vec![count_line(&loaded, data.children_total())];
    if let Some(total) = total_runtime(&loaded) {
        parts.push(total);
    }
    parts.join(" · ")
}

/// "7 films" when everything in it is a film, "7 items" otherwise.
fn count_line(children: &[&BaseItemDto], total: usize) -> String {
    let films = children.iter().all(|child| child.kind == BaseItemKind::Movie);
    match films {
        true => tr!("item-film-count", count = total),
        false => tr!("library-item-count", count = total),
    }
}

/// What the items run for together, `15h 40m`.
fn total_runtime(items: &[&BaseItemDto]) -> Option<String> {
    let total: i64 = items
        .iter()
        .filter_map(|item| item.run_time_ticks)
        .map(|ticks| ticks.0.max(0))
        .sum();
    (total > 0).then(|| runtime_text(Ticks(total)))
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, BaseItemKind};
    use serde_json::json;

    use super::{first_art, selected_source, selected_version_id};
    use crate::browse::item::data::ItemData;

    fn film(id: &str, backdrop: bool) -> BaseItemDto {
        let mut film: BaseItemDto = serde_json::from_value(json!({
            "Id": id,
            "Name": id,
            "Type": "Movie",
        }))
        .expect("a film");
        if backdrop {
            film.backdrop_image_tags = vec![format!("{id}-tag")];
        }
        film
    }

    fn data(item: BaseItemDto, children: Vec<BaseItemDto>) -> ItemData {
        ItemData {
            item,
            children,
            ..Default::default()
        }
    }

    /// A collection or a playlist heads its page with its own backdrop, else its first entry's
    /// that has one; with none anywhere the window's gradient shows.
    #[test]
    fn a_lists_picture_is_its_own_or_its_first_entrys() {
        let mut collection = film("collection", false);
        collection.kind = BaseItemKind::BoxSet;
        let entries = vec![film("first", false), film("second", true)];
        let with_entries = data(collection.clone(), entries.clone());
        assert_eq!(first_art(&with_entries).id, "second", "the first entry with a picture");

        let mut own = collection.clone();
        own.backdrop_image_tags = vec!["own-tag".into()];
        let with_own = data(own, entries);
        assert_eq!(first_art(&with_own).id, "collection", "its own picture first");

        let bare = data(collection, vec![film("first", false)]);
        assert_eq!(
            first_art(&bare).id,
            "collection",
            "nothing to show but the window's gradient"
        );
    }

    /// The page's runtime and tracks come from the version the picker chose.
    #[test]
    fn the_chosen_version_is_the_one_the_page_reads() {
        let mut item = film("film", false);
        item.media_sources = serde_json::from_value(json!([
            { "Id": "one", "RunTimeTicks": 66_000_000_000i64 },
            { "Id": "two", "RunTimeTicks": 36_000_000_000i64 }
        ]))
        .expect("two sources");
        assert_eq!(selected_source(&item, 0).map(|source| source.id.as_str()), Some("one"));
        assert_eq!(selected_source(&item, 1).map(|source| source.id.as_str()), Some("two"));
        // A version that's gone goes to the last the item has.
        assert_eq!(selected_source(&item, 9).map(|source| source.id.as_str()), Some("two"));
        assert!(selected_source(&film("bare", false), 0).is_none(), "no versions at all");
        assert_eq!(selected_version_id(&item, 1), Some("two"));
        assert_eq!(selected_version_id(&film("bare", false), 0), None);
    }
}
