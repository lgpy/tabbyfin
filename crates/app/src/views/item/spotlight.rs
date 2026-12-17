//! Spotlight's top for an item's page: the hero at 560 (the item's logo art or its name, the
//! meta line ending with its genres, the tagline and three lines of synopsis) and the actions row
//! of `button::brand_note`, whose note says when the item will be over, and the frosted round
//! toggles. The picture's right is left to the picture: the item's tracks are More's *Media
//! info* (`media_info.rs`). The version
//! picker, where the item has more than one, is the row the page draws under the hero
//! (`header::pickers_row`).
//!
//! A collection's hero is shorter (360, with its films rising into its fade at 330) and a
//! playlist's shorter still (280), both with their count and total in the meta line.
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*): the hero's heights and the words' 40-point
//! margin.

use egui::{Rect, Response, Ui};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_CHECK, ICON_CHECK_CIRCLE, ICON_FAVORITE, ICON_MORE_HORIZ, ICON_PLAY_ARROW, ICON_SHUFFLE,
};
use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, MediaSourceInfo};

use super::header::{self, DownloadLook};
use super::{ACTIONS, Asked, Fills, ItemAction, ItemData};
use crate::browse::Position;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{is_favorite, is_played};
use crate::theme;
use crate::widgets::hero::{self, Hero};
use crate::widgets::text::{episode_label, runtime_text};
use crate::widgets::{button, card};

/// An item's hero on its page, a film's, an episode's and a show's alike (DESIGN's numbers), so
/// the name, the meta line and the actions are in the same places on every one of them.
pub(super) const HERO_H: f32 = 520.;
/// How far that hero fades into the page.
pub(super) const HERO_FADE: f32 = 200.;
/// The synopsis' lines on that hero.
pub(super) const OVERVIEW_LINES: usize = 3;
/// A collection's hero, and how far of it its films take before they begin: they rise into its
/// fade from 330, as Home's Continue Watching row does.
pub(super) const COLLECTION_H: f32 = 360.;
pub(super) const COLLECTION_FLOW: f32 = 330.;
pub(super) const PLAYLIST_H: f32 = 280.;
/// The name's size on an item's page.
const NAME_SIZE: f32 = 48.;

/// The hero for `data` and its actions. Returns the hero's rectangle, for the cursor scrolling
/// back to the actions.
#[allow(clippy::too_many_arguments)]
pub(super) fn top(
    ui: &mut Ui,
    data: &ItemData,
    actions: &[ItemAction],
    selected: Option<Position>,
    fills: &Fills,
    download: &DownloadLook,
    version: usize,
    images: &mut ImageCache,
    asked: &mut Asked,
) -> Rect {
    let item = &data.item;
    // The version the page shows: its runtime and when it ends are the meta line's and the Play
    // and Resume notes', as playing it will be.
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
            .tail(collection_meta(data)),
        BaseItemKind::Playlist => build
            .overview_lines(0)
            .fade(120.)
            .picture_item(first_art(data))
            .overline(tr!("item-playlist-overline"))
            .tail(playlist_meta(data)),
        BaseItemKind::Episode => {
            let label = episode_label(item);
            let name = match label.is_empty() {
                true => item.name.clone(),
                false => format!("{label} · {}", item.name),
            };
            let build = build
                .fade(HERO_FADE)
                .name_text(name)
                .tagline()
                .tail(hero::genres(item, 3));
            match &item.series_name {
                Some(series) => build.overline_link(series.clone()),
                None => build,
            }
        }
        _ => build.fade(HERO_FADE).tagline().tail(hero::genres(item, 3)),
    };
    if let Some(fraction) = card::progress(item) {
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
    let shown = build.show(ui, images, |ui| {
        action_row(ui, item, actions, selected, fills, download, &look, asked)
    });
    if let Some(overline) = shown.overline
        && overline.clicked()
        && let Some(id) = &item.series_id
    {
        asked.open = Some(crate::nav::Route::Item {
            id: id.clone(),
            name: item.series_name.clone().unwrap_or_default(),
        });
    }
    shown.rect
}

/// What Play and Resume say at their right for `item` running `runtime`: when it will be over
/// (`ends 23:41`), and what's left and when that will be over (`1h 2m left · ends 22:24`).
pub(super) fn notes(item: &BaseItemDto, runtime: Option<Ticks>) -> (Option<String>, Option<String>) {
    let ends = hero::ends_note(item, runtime);
    let resume = match (hero::time_left(item, runtime), &ends) {
        (Some(left), Some(ends)) => Some(format!("{left} · {ends}")),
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
/// one, else the first of its loaded entries with a backdrop (a paged list's pages past the first
/// haven't arrived when the hero first draws; the hero falls back to its own picture until one
/// does), else none at all (the window's gradient shows).
pub(super) fn first_art(data: &ItemData) -> &BaseItemDto {
    if data.item.backdrop_image().is_some() {
        return &data.item;
    }
    data.loaded_children()
        .into_iter()
        .find(|child| child.backdrop_image().is_some())
        .unwrap_or(&data.item)
}

/// What a hero's actions say where pages differ: the Play and Resume labels (a show's name the
/// episode they start), their notes (when it ends beside Play, the time left and when it ends
/// beside Resume), and whether Shuffle is a button beside Play all (a collection's, a
/// playlist's) or a round toggle.
pub(super) struct Look {
    pub play: String,
    pub play_note: Option<String>,
    pub resume: String,
    pub resume_note: Option<String>,
    pub shuffle_button: bool,
}

/// The hero's actions row, which an item's page and a show's both draw: Play or Resume as the
/// brand button, then the frosted round toggles with their fill animations, the download's state
/// and More, whose button the page anchors its menu to.
#[allow(clippy::too_many_arguments)]
pub(super) fn action_row(
    ui: &mut Ui,
    item: &BaseItemDto,
    actions: &[ItemAction],
    selected: Option<Position>,
    fills: &Fills,
    download: &DownloadLook,
    look: &Look,
    asked: &mut Asked,
) {
    let played = is_played(item);
    let favorite = is_favorite(item);
    let now = ui.input(|input| input.time);
    // With the animations setting off the icons are drawn at their size, at once.
    let animations = theme::animations(ui.ctx());
    for (index, &action) in actions.iter().enumerate() {
        let ringed = selected
            == Some(Position {
                section: ACTIONS,
                index,
            });
        let response = match action {
            ItemAction::TogglePlayed => {
                let icon = match played {
                    true => ICON_CHECK_CIRCLE,
                    false => ICON_CHECK.outlined(),
                };
                let scale = if animations { fills.played.scale(now) } else { 1. };
                toggle(ui, icon, &tr!("item-watched"), played, scale, ringed)
            }
            ItemAction::ToggleFavorite => {
                let icon = match favorite {
                    true => ICON_FAVORITE,
                    false => ICON_FAVORITE.outlined(),
                };
                let scale = if animations { fills.favorite.scale(now) } else { 1. };
                toggle(ui, icon, &tr!("item-favorite"), favorite, scale, ringed)
            }
            ItemAction::Download => toggle(
                ui,
                download.icon,
                &download.tooltip,
                download.on == Some(true),
                1.,
                ringed,
            ),
            ItemAction::More => {
                let response = toggled_off(ui, ICON_MORE_HORIZ, &tr!("item-more"), ringed);
                asked.more = Some(response.clone());
                response
            }
            ItemAction::Shuffle if look.shuffle_button => {
                button::frosted(ui, ICON_SHUFFLE, &tr!("item-shuffle"), ringed)
            }
            ItemAction::PlayAll => button::brand_note(ui, ICON_PLAY_ARROW, &tr!("item-play-all"), None, ringed),
            ItemAction::Resume(_) => {
                button::brand_note(ui, ICON_PLAY_ARROW, &look.resume, look.resume_note.as_deref(), ringed)
            }
            ItemAction::Play => button::brand_note(ui, ICON_PLAY_ARROW, &look.play, look.play_note.as_deref(), ringed),
            _ => {
                let look = header::action_look(action, item, None);
                toggled_off(ui, look.icon, &look.tooltip, ringed)
            }
        };
        if response.clicked() {
            asked.action = Some(action);
        }
    }
    if animations && (fills.played.popping(now) || fills.favorite.popping(now)) {
        ui.ctx().request_repaint();
    }
}

/// A frosted round toggle, `on` or off.
pub(super) fn toggle(ui: &mut Ui, icon: MaterialIcon, label: &str, on: bool, scale: f32, ringed: bool) -> Response {
    button::frosted_round(
        ui,
        icon,
        label,
        button::OVER_PICTURE,
        button::ICON_SIZE * scale,
        Some(on),
        ringed,
    )
}

/// A frosted round button that isn't a toggle.
pub(super) fn toggled_off(ui: &mut Ui, icon: MaterialIcon, label: &str, ringed: bool) -> Response {
    button::frosted_round(ui, icon, label, button::OVER_PICTURE, button::ICON_SIZE, None, ringed)
}

/// A collection's line: `7 films · 1993–2023 · 15h 40m`. The count is the whole list (a paged
/// collection counts the entries whose pages haven't loaded); the years and the runtime come from
/// the entries that have.
pub(super) fn collection_meta(data: &ItemData) -> String {
    let loaded = data.loaded_children();
    let mut parts = vec![count_line(&loaded, data.children_total())];
    let years: Vec<i32> = loaded.iter().filter_map(|child| child.production_year).collect();
    match (years.iter().min(), years.iter().max()) {
        (Some(first), Some(last)) if first == last => parts.push(first.to_string()),
        (Some(first), Some(last)) => parts.push(format!("{first}–{last}")),
        _ => {}
    }
    if let Some(total) = total_runtime(&loaded) {
        parts.push(total);
    }
    parts.join(" · ")
}

/// A playlist's line: `5 films · 10h 25m`, counting the entries whose pages haven't loaded too.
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
            children_paged: None,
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
        // A version that's gone goes to the last the item has.
        assert_eq!(selected_source(&item, 9).map(|source| source.id.as_str()), Some("two"));
        assert!(selected_source(&film("bare", false), 0).is_none(), "no versions at all");
    }
}
