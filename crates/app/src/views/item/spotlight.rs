//! Spotlight's top for an item's page: the hero at 560 (the item's logo art or its name, the
//! meta line ending with its genres, the tagline and three lines of synopsis) and the actions row
//! whose note says when the item will be over, and the frosted round toggles. The picture's right
//! is left to the picture: the item's tracks are More's *Media info* (`media_info.rs`). The version
//! picker, where the item has more than one, is the row the page draws under the hero
//! (`widgets::select::menu`).
//!
//! A collection's hero is shorter (360, with its films rising into its fade at 330) and a
//! playlist's shorter still (280), both with their count and total in the meta line.
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*): the hero's heights and the words' 40-point
//! margin. Actions are elements with their own press handlers, as `widgets::hero` lays them out;
//! a press runs the page's action on the app state (`super::run_action_state`).

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, MediaSourceInfo};
use rune::{Cx, El};

use super::header::{self, DownloadLook};
use super::{ACTIONS, ItemAction, ItemData, SharedRef, run_action_state};
use crate::app::State;
use crate::browse::Position;
use crate::i18n::tr;
use crate::item_menu::{is_favorite, is_played};
use crate::nav::{NavRequest, Route};
use crate::theme::Tokens;
use crate::views::dialogs::AddToPlaylistSlot;
use crate::widgets::hero::{self, Hero};
use crate::widgets::text::{POSTER_W, episode_label, runtime_text};

/// An item's hero on its page, a film's, an episode's and a show's alike, so
/// the name, the meta line and the actions are in the same places on every one of them.
pub(super) const HERO_H: f32 = 520.;
/// How far that hero fades into the page.
pub(super) const HERO_FADE: f32 = 200.;
/// The synopsis' lines on that hero.
pub(super) const OVERVIEW_LINES: usize = 3;
/// A collection's hero, and how far of it its films take before they begin: they rise into its
/// fade from 330.
pub(super) const COLLECTION_H: f32 = 360.;
pub(super) const COLLECTION_FLOW: f32 = 330.;
pub(super) const PLAYLIST_H: f32 = 280.;
/// The name's size on an item's page.
pub(super) const NAME_SIZE: f32 = 48.;
/// Spotlight's posters on an item's page: 112 wide, 21 apart in a collection, 18 apart in More
/// like this.
pub(super) const SPOTLIGHT_POSTER_SCALE: f32 = 112. / POSTER_W;
pub(super) const SPOTLIGHT_POSTER_GAP: f32 = 21.;
pub(super) const SPOTLIGHT_SIMILAR_GAP: f32 = 18.;
/// Spotlight's cast: round faces 88 across in 108-wide cells, 8 apart.
pub(super) const SPOTLIGHT_FACE: f32 = 88.;
pub(super) const SPOTLIGHT_FACE_GAP: f32 = 8.;
/// The More menu's width.
pub(super) const MENU_W: f32 = 220.;

/// The hero for `data` and its actions.
#[allow(clippy::too_many_arguments)]
pub(super) fn top(
    data: &ItemData,
    actions: &[ItemAction],
    selected: Option<Position>,
    version: usize,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &super::media_info::MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let item = &data.item;
    let source = selected_source(item, version);
    let runtime = source.and_then(|source| source.run_time_ticks).or(item.run_time_ticks);
    let height = match item.kind {
        BaseItemKind::Playlist => PLAYLIST_H,
        BaseItemKind::BoxSet => COLLECTION_H,
        _ => HERO_H,
    };
    let mut build = Hero::new(item, height)
        .name_size(NAME_SIZE)
        .overview_lines(OVERVIEW_LINES)
        .runtime(runtime);
    build = match item.kind {
        BaseItemKind::BoxSet => build
            .overview_lines(0)
            .flow(COLLECTION_FLOW)
            .fade(140.)
            .picture_item(first_art(data))
            .overline(tr!("item-collection"))
            .tail(collection_meta(&data.children)),
        BaseItemKind::Playlist => build
            .overview_lines(0)
            .fade(120.)
            .picture_item(first_art(data))
            .overline(tr!("item-playlist-overline"))
            .tail(playlist_meta(&data.children)),
        BaseItemKind::Episode => {
            let label = episode_label(item);
            let name = match label.is_empty() {
                true => item.name.clone(),
                false => format!("{label} \u{b7} {}", item.name),
            };
            let build = build
                .fade(HERO_FADE)
                .name_text(name)
                .tagline()
                .tail(hero::genres(item, 3));
            match &item.series_name {
                Some(series) => match &item.series_id {
                    Some(id) => {
                        let route = Route::Item {
                            id: id.clone(),
                            name: series.clone(),
                        };
                        build.overline_link(series.clone(), move |st: &mut State| {
                            st.nav.push(NavRequest::Push(route.clone()));
                        })
                    }
                    None => build,
                },
                None => build,
            }
        }
        _ => build.fade(HERO_FADE).tagline().tail(hero::genres(item, 3)),
    };
    if let Some(fraction) = crate::widgets::card::progress(item) {
        build = build.progress(fraction);
    }
    let (ends, resume_note) = notes(item, runtime);
    let look = Look {
        play: tr!("item-play"),
        play_note: ends,
        resume: tr!("item-resume"),
        resume_note,
        shuffle_button: true,
    };
    let download = header::download_look(&s.services().downloads, item);
    let action_els = action_row(
        item, actions, selected, &look, &download, shared, add_slot, media_slot, &tokens, s, cx,
    );
    build.show(action_els, s, cx)
}

/// What Play and Resume say at their right for `item` running `runtime`: when it will be over,
/// and what's left and when that will be over.
pub(super) fn notes(item: &BaseItemDto, runtime: Option<Ticks>) -> (Option<String>, Option<String>) {
    let ends = hero::ends_note(item, runtime);
    let resume = match (hero::time_left(item, runtime), &ends) {
        (Some(left), Some(ends)) => Some(format!("{left} \u{b7} {ends}")),
        (left, ends) => left.or_else(|| ends.clone()),
    };
    (ends, resume)
}

/// The media source a page is showing: the version picked in its picker, or the item's own.
pub(super) fn selected_source(item: &BaseItemDto, version: usize) -> Option<&MediaSourceInfo> {
    let sources = &item.media_sources;
    sources.get(version.min(sources.len().saturating_sub(1)))
}

/// The item whose picture heads a collection's or a playlist's hero: its own backdrop where it has
/// one, else the first of its entries with a backdrop, else none at all.
pub(super) fn first_art(data: &ItemData) -> &BaseItemDto {
    if data.item.backdrop_image().is_some() {
        return &data.item;
    }
    data.children
        .iter()
        .find(|child| child.backdrop_image().is_some())
        .unwrap_or(&data.item)
}

/// What a hero's actions say where pages differ: the Play and Resume labels, their notes, and
/// whether Shuffle is a button beside Play all (a collection's, a playlist's) or a round toggle.
pub(super) struct Look {
    pub play: String,
    pub play_note: Option<String>,
    pub resume: String,
    pub resume_note: Option<String>,
    pub shuffle_button: bool,
}

/// The hero's actions row, which an item's page and a show's both draw: Play or Resume as the
/// brand button, then the frosted round toggles, the download's state and More.
#[allow(clippy::too_many_arguments)]
pub(super) fn action_row(
    item: &BaseItemDto,
    actions: &[ItemAction],
    selected: Option<Position>,
    look: &Look,
    download: &DownloadLook,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &super::media_info::MediaInfoSlot,
    tokens: &Tokens,
    s: &State,
    cx: &mut Cx<State>,
) -> Vec<El> {
    let scale = s.text_scale(cx);
    let played = is_played(item);
    let favorite = is_favorite(item);
    let mut els: Vec<El> = Vec::new();
    for (index, &action) in actions.iter().enumerate() {
        let ringed = selected
            == Some(Position {
                section: ACTIONS,
                index,
            });
        let shared2 = shared.clone();
        let add2 = add_slot.clone();
        let media2 = media_slot.clone();
        let key = format!("item-action-{index}");
        let el = match action {
            ItemAction::TogglePlayed => {
                let (glyph, filled) = if played {
                    (header::GLYPH_CHECK_CIRCLE, true)
                } else {
                    (header::GLYPH_CHECK, false)
                };
                header::frosted_round(
                    glyph,
                    filled,
                    &tr!("item-watched"),
                    44.,
                    20.,
                    Some(played),
                    ringed,
                    tokens,
                )
                .key(key.clone())
                .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
                .key(key.clone())
            }
            ItemAction::ToggleFavorite => {
                let (glyph, filled) = if favorite {
                    (header::GLYPH_FAVORITE, true)
                } else {
                    (header::GLYPH_FAVORITE, false)
                };
                header::frosted_round(
                    glyph,
                    filled,
                    &tr!("item-favorite"),
                    44.,
                    20.,
                    Some(favorite),
                    ringed,
                    tokens,
                )
                .key(key.clone())
                .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
                .key(key.clone())
            }
            ItemAction::Download => header::frosted_round(
                download.glyph,
                download.filled,
                &download.tooltip,
                44.,
                20.,
                download.on,
                ringed,
                tokens,
            )
            .key(key.clone())
            .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
            .key(key.clone()),
            ItemAction::More => {
                let shared2 = shared.clone();
                let add2 = add_slot.clone();
                let media2 = media_slot.clone();
                crate::widgets::popup::kit_trigger(
                    s,
                    "item-more",
                    header::frosted_round(
                        header::GLYPH_MORE,
                        true,
                        &tr!("item-more"),
                        44.,
                        20.,
                        None,
                        ringed,
                        tokens,
                    )
                    .key("item-more")
                    .on_press(move |st: &mut State| {
                        super::open_more_menu(st, &shared2, &add2, &media2, crate::widgets::popup::Opened::Pointer)
                    }),
                    tokens,
                    scale,
                )
            }
            ItemAction::Shuffle if look.shuffle_button => header::frosted_round(
                header::GLYPH_SHUFFLE,
                true,
                &tr!("item-shuffle"),
                44.,
                20.,
                None,
                ringed,
                tokens,
            )
            .key(key.clone())
            .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
            .key(key.clone()),
            ItemAction::PlayAll => hero::play_button(&tr!("item-play-all"), None, ringed, tokens, scale)
                .key(key.clone())
                .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
                .key(key.clone()),
            ItemAction::Resume(_) => hero::play_button(&look.resume, look.resume_note.clone(), ringed, tokens, scale)
                .key(key.clone())
                .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
                .key(key.clone()),
            ItemAction::Play => hero::play_button(&look.play, look.play_note.clone(), ringed, tokens, scale)
                .key(key.clone())
                .on_press_tx(move |st: &mut State, tx| run_action_state(st, &shared2, &add2, &media2, action, Some(tx)))
                .key(key.clone()),
            _ => {
                let look = header::action_look(action, item, None);
                header::frosted_round(look.glyph, look.filled, &look.tooltip, 44., 20., None, ringed, tokens)
                    .key(key.clone())
                    .on_press_tx(move |st: &mut State, tx| {
                        run_action_state(st, &shared2, &add2, &media2, action, Some(tx))
                    })
                    .key(key.clone())
            }
        };
        els.push(el);
    }
    els
}

/// A collection's line: `7 films . 1993-2023 . 15h 40m` (with middots and an en dash).
pub(super) fn collection_meta(children: &[BaseItemDto]) -> String {
    let mut parts = vec![count_line(children)];
    let years: Vec<i32> = children.iter().filter_map(|child| child.production_year).collect();
    match (years.iter().min(), years.iter().max()) {
        (Some(first), Some(last)) if first == last => parts.push(first.to_string()),
        (Some(first), Some(last)) => parts.push(format!("{first}\u{2013}{last}")),
        _ => {}
    }
    if let Some(total) = total_runtime(children) {
        parts.push(total);
    }
    parts.join(" \u{b7} ")
}

/// A playlist's line: `5 films . 10h 25m` (with a middot).
pub(super) fn playlist_meta(children: &[BaseItemDto]) -> String {
    let mut parts = vec![count_line(children)];
    if let Some(total) = total_runtime(children) {
        parts.push(total);
    }
    parts.join(" \u{b7} ")
}

/// "7 films" when everything in it is a film, "7 items" otherwise.
fn count_line(children: &[BaseItemDto]) -> String {
    let films = children.iter().all(|child| child.kind == BaseItemKind::Movie);
    match films {
        true => tr!("item-film-count", count = children.len()),
        false => tr!("library-item-count", count = children.len()),
    }
}

/// What the items run for together, `15h 40m`.
fn total_runtime(items: &[BaseItemDto]) -> Option<String> {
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

    use super::{first_art, selected_source};
    use crate::views::item::ItemData;

    fn film(id: &str, backdrop: bool) -> BaseItemDto {
        let mut film: BaseItemDto = serde_json::from_value(serde_json::json!({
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
            extras: Vec::new(),
            similar: Vec::new(),
            up_next: None,
            series: None,
            seasons: Vec::new(),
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
        item.media_sources = serde_json::from_value(serde_json::json!([
            { "Id": "one", "RunTimeTicks": 66_000_000_000i64 },
            { "Id": "two", "RunTimeTicks": 36_000_000_000i64 }
        ]))
        .expect("two sources");
        assert_eq!(selected_source(&item, 0).map(|source| source.id.as_str()), Some("one"));
        assert_eq!(selected_source(&item, 1).map(|source| source.id.as_str()), Some("two"));
        assert_eq!(
            selected_source(&item, 9).map(|source| source.id.as_str()),
            Some("two"),
            "past the end is the last"
        );
        let bare = film("bare", false);
        assert!(selected_source(&bare, 0).is_none());
    }
}
