//! Spotlight's top for an item's page: the hero at 520 (a collection's 360, a playlist's 280),
//! its words, its actions row and notes, and the version picker under it.

use std::time::{Duration, SystemTime};

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, MediaSourceInfo};
use rune::{Cursor, El, Icon, Tx, col, el, icon, row, text};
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
    Button, Entry, Item, Round, SIDE, genres, hero_name, hero_picture, icons, place_key, progress_bar, select,
};

/// An item's hero on its page.
pub(super) const HERO_H: f32 = 520.;
/// How far that hero fades into the page.
pub(super) const HERO_FADE: f32 = 200.;
/// A collection's hero and its fade.
pub(super) const COLLECTION_H: f32 = 360.;
const COLLECTION_FADE: f32 = 140.;
/// A playlist's hero and its fade.
pub(super) const PLAYLIST_H: f32 = 280.;
const PLAYLIST_FADE: f32 = 120.;
const NAME_SIZE: f32 = 48.;
const WORDS_TOP: f32 = 104.;
/// Where a show's hero words start.
pub(super) const HERO_WORDS_TOP: f32 = WORDS_TOP;
const VERSION_W: f32 = 260.;

/// What a hero's Play and Resume say where pages differ: their labels (a show's name the
/// episode they start), their notes (when it ends, the time left and when it ends) and whether
/// Shuffle is written out beside Play all.
pub(super) struct HeroLook {
    pub play: String,
    pub play_note: Option<String>,
    pub resume: String,
    pub resume_note: Option<String>,
    pub shuffle_button: bool,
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

/// An item's hero on its page, and its actions row.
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
    let height = match item.kind {
        BaseItemKind::Playlist => PLAYLIST_H,
        BaseItemKind::BoxSet => COLLECTION_H,
        _ => HERO_H,
    };
    let fade = match item.kind {
        BaseItemKind::Playlist => PLAYLIST_FADE,
        BaseItemKind::BoxSet => COLLECTION_FADE,
        _ => HERO_FADE,
    };
    let words_w = (scene.width - 2. * SIDE).max(1.);
    let name = match item.kind {
        BaseItemKind::Episode => [episode_label(item), item.name.clone()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        _ => item.name.clone(),
    };
    let words_top = match item.kind {
        BaseItemKind::Playlist => 64.,
        BaseItemKind::BoxSet => 84.,
        _ => WORDS_TOP,
    };
    let look = scene.look;
    let mut words = col()
        .pin(Some(SIDE), Some(words_top), None, None)
        .w(words_w)
        .items_start()
        .gap(10.);
    match item.kind {
        BaseItemKind::BoxSet => {
            words = words.child(
                text(tr!("item-collection"))
                    .key("overline")
                    .font(look.text(theme::XS))
                    .color(look.brand),
            );
        }
        BaseItemKind::Playlist => {
            words = words.child(
                text(tr!("item-playlist-overline"))
                    .key("overline")
                    .font(look.text(theme::XS))
                    .color(look.brand),
            );
        }
        BaseItemKind::Episode => {
            if let Some(series) = &item.series_name {
                let mut overline = text(series.to_uppercase())
                    .key("series")
                    .font(look.text(theme::XS))
                    .color(look.brand)
                    .label(series.clone());
                if let Some(id) = &item.series_id {
                    let id = id.clone();
                    overline = overline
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
                words = words.child(overline);
            }
        }
        _ => {}
    }
    let tail = match item.kind {
        BaseItemKind::BoxSet => Some(collection_meta(data)),
        BaseItemKind::Playlist => Some(playlist_meta(data)),
        _ => genres(item),
    };
    words = words
        // The room of the tallest logo, the name at its bottom, so what's under it stays put.
        .child(
            col()
                .min_h(97.)
                .justify_end()
                .child(hero_name(scene, item, NAME_SIZE, name)),
        )
        .child(hero_meta(look, item, runtime, true, tail));
    if !matches!(item.kind, BaseItemKind::BoxSet | BaseItemKind::Playlist) {
        if let Some(tagline) = item.taglines.first() {
            words = words.child(
                text(tagline.clone())
                    .font(look.text(theme::BASE))
                    .color(look.ink_muted)
                    .truncate()
                    .max_w(520_f32.min(words_w)),
            );
        }
        if let Some(overview) = item
            .overview
            .as_ref()
            .filter(|words| !words.is_empty() && !scene.hides(item))
        {
            words = words.child(
                text(overview.clone())
                    .key("overview")
                    .font(look.text(theme::BASE))
                    .color(look.ink)
                    .max_lines(3)
                    .w(520_f32.min(words_w)),
            );
        }
    }
    if let Some(fraction) = item_menu::progress(item) {
        words = words.child(progress_bar(fraction, 300., 4.));
    }
    let (ends, resume_note) = notes(item, runtime);
    let hero_look = HeroLook {
        play: tr!("item-play"),
        play_note: ends,
        resume: tr!("item-resume"),
        resume_note,
        shuffle_button: true,
        popped,
    };
    words = words.child(action_row(scene, item, actions, &hero_look, action_section));
    let picture = match item.kind {
        BaseItemKind::BoxSet | BaseItemKind::Playlist => first_art(data),
        _ => item,
    };
    el().w_full()
        .h(height)
        .shrink_by(0.)
        .child(hero_picture(scene, picture, height, fade))
        .child(words)
}

/// What Play and Resume say at their right: when the item will be over, and what's left and when
/// that will be over.
pub(super) fn notes(item: &BaseItemDto, runtime: Option<Ticks>) -> (Option<String>, Option<String>) {
    let ends = ends_note(item, runtime);
    let resume = match (time_left(item, runtime), &ends) {
        (Some(left), Some(ends)) => Some(format!("{left} · {ends}")),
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

/// The hero's actions row: Play or Resume as the brand button, Play all and Shuffle written out
/// for a list, then the frosted round toggles and More.
pub(super) fn action_row(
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
    let mut line = row().gap(10.).items_center();
    for (index, &action) in actions.iter().enumerate() {
        let key = place_key(tabbyfin_core::browse::Position {
            section: action_section,
            index,
        });
        let pressed = move |state: &mut State, tx: &mut Tx| super::run_action(state, action, tx);
        let button = match action {
            ItemAction::PlayAll => Button::brand(key, tr!("item-play-all"))
                .icon(&icons::PLAY_ARROW)
                .height(44.)
                .build(theme_look)
                .on_press(pressed),
            ItemAction::Resume(_) => Button::brand(key, look.resume.clone())
                .icon(&icons::PLAY_ARROW)
                .height(44.)
                .note(look.resume_note.clone().unwrap_or_default())
                .build(theme_look)
                .on_press(pressed),
            ItemAction::Play => Button::brand(key, look.play.clone())
                .icon(&icons::PLAY_ARROW)
                .height(44.)
                .note(look.play_note.clone().unwrap_or_default())
                .build(theme_look)
                .on_press(pressed),
            ItemAction::Shuffle if look.shuffle_button => Button::frosted(key, tr!("item-shuffle"))
                .icon(&icons::SHUFFLE)
                .height(44.)
                .build(theme_look)
                .on_press(pressed),
            ItemAction::PlayFromStart => {
                round(theme_look, key, &icons::REPLAY, tr!("item-play-from-beginning"), None).on_press(pressed)
            }
            ItemAction::Trailer => {
                let glyph = if item.local_trailer_count.unwrap_or(0) > 0 {
                    &icons::MOVIE
                } else {
                    &icons::OPEN_IN_NEW
                };
                round(theme_look, key, glyph, tr!("item-trailer"), None).on_press(pressed)
            }
            ItemAction::TogglePlayed => {
                let glyph = if played {
                    &icons::CHECK_CIRCLE
                } else {
                    &icons::CHECK_OUTLINE
                };
                hero_round(key, glyph, tr!("item-watched"))
                    .on(played)
                    .popped(played && look.popped.played)
                    .build(theme_look)
                    .on_press(pressed)
            }
            ItemAction::ToggleFavorite => {
                let glyph = if favorite {
                    &icons::FAVORITE
                } else {
                    &icons::FAVORITE_OUTLINE
                };
                hero_round(key, glyph, tr!("item-favorite"))
                    .on(favorite)
                    .popped(favorite && look.popped.favorite)
                    .build(theme_look)
                    .on_press(pressed)
            }
            ItemAction::Download => {
                round(theme_look, key, download.icon, download.tooltip.clone(), download.on).on_press(pressed)
            }
            ItemAction::More => {
                let menu_key = key.clone();
                let menu_item = item.clone();
                round(theme_look, key, &icons::MORE_HORIZ, tr!("item-more"), None).on_press(
                    move |state: &mut State, _: &mut Tx| {
                        state.toggle_menu(&menu_key, super::more_menu(menu_item.clone()));
                    },
                )
            }
            _ => continue,
        };
        line = line.child(button);
    }
    line
}

fn hero_round(key: String, glyph: &'static Icon, label: String) -> Round {
    Round::new(key, glyph, label).size(44., 22.).frosted()
}

/// One of the hero's frosted round toggles, optionally a toggle that's on.
fn round(look: Look, key: String, glyph: &'static Icon, label: String, on: Option<bool>) -> El {
    let mut button = hero_round(key, glyph, label);
    if let Some(on) = on {
        button = button.on(on);
    }
    button.build(look)
}

/// An item's meta line, `2024 · 1h 42m · PG-13 · ★ 7.8 · tail`, with the runtime the page shows
/// (the chosen version's) and without it on a show's page.
pub(super) fn hero_meta(
    look: Look,
    item: &BaseItemDto,
    runtime: Option<Ticks>,
    show_runtime: bool,
    tail: Option<String>,
) -> El {
    let font = look.text(theme::SM);
    let words = |words: String| text(words).font(font).color(look.ink_muted);
    let mut parts = Vec::new();
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(ticks) = runtime.filter(|ticks| show_runtime && ticks.0 > 0) {
        parts.push(runtime_text(ticks));
    }
    if let Some(rating) = item.official_rating.clone().filter(|rating| !rating.is_empty()) {
        parts.push(rating);
    }
    let mut line = row().items_center().gap(4.);
    let mut started = !parts.is_empty();
    if started {
        line = line.child(words(parts.join(" · ")));
    }
    if let Some(score) = item.community_rating {
        if started {
            line = line.child(words("·".into()));
        }
        started = true;
        line = line
            .child(icon(&icons::STAR, 14.).color(look.warning))
            .child(words(tabbyfin_i18n::decimal(format!("{score:.1}"))));
    }
    if let Some(tail) = tail.filter(|tail| !tail.is_empty()) {
        if started {
            line = line.child(words("·".into()));
        }
        line = line.child(words(tail));
    }
    line
}

/// How a Download button looks, from where the item's download stands.
pub(super) struct DownloadLook {
    pub icon: &'static Icon,
    /// What it is now and what a click does, as its tooltip and accessible name.
    pub tooltip: String,
    pub on: Option<bool>,
}

/// The Download button for `item`. A series or season counts its episodes.
pub(super) fn download_look(downloads: &Downloads, item: &BaseItemDto) -> DownloadLook {
    let look = |icon, tooltip: String, on| DownloadLook { icon, tooltip, on };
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
        Some(DownloadState::Failed(message)) => look(
            &icons::ERROR_OUTLINE,
            tr!("item-download-failed", message = message.as_str()),
            None,
        ),
    }
}

fn children_look(children: ChildrenProgress) -> DownloadLook {
    if children.pending > 0 {
        DownloadLook {
            icon: &icons::DOWNLOADING,
            tooltip: tr!("item-downloading-episodes", count = children.pending),
            on: None,
        }
    } else if children.done > 0 {
        DownloadLook {
            icon: &icons::DOWNLOAD_DONE,
            tooltip: tr!("item-downloaded-rest", count = children.done),
            on: Some(true),
        }
    } else {
        DownloadLook {
            icon: &icons::DOWNLOAD,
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
