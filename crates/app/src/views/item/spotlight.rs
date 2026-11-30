//! Spotlight's top for an item's page: the hero at 560 (the item's logo art or its name, the
//! meta line with when it ends, the tagline and three lines of synopsis), the actions row of
//! `button::brand_note` and the frosted round toggles, and the frosted facts panel at the hero's
//! right. The version picker, where the item has more than one, is the row the page draws under
//! the hero (`header::pickers_row`), out of the panel's way.
//!
//! A collection's hero is shorter (360, with its films rising into its fade at 330) and a
//! playlist's shorter still (280), both with their count and total in the meta line; neither has
//! a facts panel, having no media of its own.
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*): the hero's heights, the panel's 270 wide at
//! the hero's right with its 82-point label column, the words' 40-point margin.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_CHECK, ICON_CHECK_CIRCLE, ICON_FAVORITE, ICON_MORE_HORIZ, ICON_PLAY_ARROW, ICON_SHUFFLE,
};
use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, MediaSourceInfo};

use super::header::{self, DownloadLook};
use super::{ACTIONS, Asked, Fills, ItemAction, ItemData, SPOTLIGHT_PADDING};
use crate::browse::Position;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{is_favorite, is_played};
use crate::theme::{self, text};
use crate::widgets::hero::{self, Hero};
use crate::widgets::text::{episode_label, runtime_text};
use crate::widgets::{button, card};

/// An item's hero on its page, a show's and a playlist's (DESIGN's numbers).
pub(super) const HERO_H: f32 = 560.;
/// A collection's hero, and how far of it its films take before they begin: they rise into its
/// fade from 330, as Home's Continue Watching row does.
pub(super) const COLLECTION_H: f32 = 360.;
pub(super) const COLLECTION_FLOW: f32 = 330.;
pub(super) const PLAYLIST_H: f32 = 280.;
/// The name's size on an item's page.
const NAME_SIZE: f32 = 48.;

/// The facts panel's width, its room inside, its rows' pitch and the label column's width.
const FACTS_W: f32 = 270.;
const FACTS_PAD: f32 = 18.;
const FACTS_TOP_PAD: f32 = 14.;
const FACTS_ROW: f32 = 24.;
const FACTS_LABEL_W: f32 = 82.;
/// How far under the hero's top it sits, opposite the actions.
const FACTS_TOP: f32 = 330.;
/// The narrowest hero that keeps the panel clear of the words and actions.
const FACTS_MIN_W: f32 = 780.;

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
    // The version the page shows: its runtime, its tracks and when it ends are the meta line's,
    // `Ends at`'s, the Resume note's and the facts panel's, as playing it will be.
    let source = selected_source(item, version);
    let runtime = source.and_then(|source| source.run_time_ticks).or(item.run_time_ticks);
    let height = match item.kind {
        BaseItemKind::Playlist => PLAYLIST_H,
        BaseItemKind::BoxSet => COLLECTION_H,
        _ => HERO_H,
    };
    let mut build = Hero::new(item, height)
        .name_size(NAME_SIZE)
        .overview_lines(3)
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
                false => format!("{label} · {}", item.name),
            };
            let build = build
                .fade(200.)
                .name_text(name)
                .tagline()
                .tail(item_tail(item, runtime));
            match &item.series_name {
                Some(series) => build.overline_link(series.clone()),
                None => build,
            }
        }
        _ => build.fade(200.).tagline().tail(item_tail(item, runtime)),
    };
    if let Some(fraction) = card::progress(item) {
        build = build.progress(fraction);
    }
    let look = Look {
        play: tr!("item-play"),
        resume: tr!("item-resume"),
        resume_note: hero::time_left(item, runtime),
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
    facts(ui, item, source, shown.rect);
    shown.rect
}

/// The media source a page is showing: the version picked in its picker, or the item's own.
pub(super) fn selected_source(item: &BaseItemDto, version: usize) -> Option<&MediaSourceInfo> {
    let sources = &item.media_sources;
    sources.get(version.min(sources.len().saturating_sub(1)))
}

/// The item whose picture heads a collection's or a playlist's hero: its own backdrop where it has
/// one, else the first of its entries with a backdrop, else none at all (the window's gradient
/// shows).
fn first_art(data: &ItemData) -> &BaseItemDto {
    if data.item.backdrop_image().is_some() {
        return &data.item;
    }
    data.children
        .iter()
        .find(|child| child.backdrop_image().is_some())
        .unwrap_or(&data.item)
}

/// What a hero's actions say where pages differ: the Play and Resume labels (a show's name the
/// episode they start), the time left beside Resume, and whether Shuffle is a button beside Play
/// all (a collection's, a playlist's) or a round toggle.
pub(super) struct Look {
    pub play: String,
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
            ItemAction::Play => button::brand_note(ui, ICON_PLAY_ARROW, &look.play, None, ringed),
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

/// The frosted facts panel at the hero's right: genres, studio, audio and subtitles as `sm` rows
/// with their names muted in an 82-point column. Rows with nothing to say are left out, and the
/// panel with them; a window too narrow for it beside the words has none either.
fn facts(ui: &Ui, item: &BaseItemDto, source: Option<&MediaSourceInfo>, hero: Rect) -> Rect {
    let tokens = theme::tokens_of(ui);
    let mut rows: Vec<(String, String)> = Vec::new();
    let genres = item.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if !genres.is_empty() {
        rows.push((tr!("item-facts-genres"), genres));
    }
    let studios = item
        .studios
        .iter()
        .take(2)
        .map(|studio| studio.name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    if !studios.is_empty() {
        rows.push((tr!("item-facts-studio"), studios));
    }
    let (audio, subtitles) = hero::tracks(source);
    if !audio.is_empty() {
        rows.push((tr!("item-facts-audio"), audio.join(", ")));
    }
    if !subtitles.is_empty() {
        rows.push((tr!("item-facts-subtitles"), subtitles));
    }
    if rows.is_empty() || hero.width() < FACTS_MIN_W {
        return Rect::NOTHING;
    }
    let panel = Rect::from_min_size(
        pos2(hero.right() - SPOTLIGHT_PADDING - FACTS_W, hero.top() + FACTS_TOP),
        vec2(FACTS_W, 2. * FACTS_TOP_PAD + FACTS_ROW * rows.len() as f32),
    );
    ui.painter().rect(
        panel,
        tokens.radius_surface,
        button::frost(tokens),
        Stroke::new(1., tokens.surface_border),
        StrokeKind::Inside,
    );
    let font = text::font(ui, "sm");
    for (index, (label, value)) in rows.iter().enumerate() {
        let y = panel.top() + FACTS_TOP_PAD + FACTS_ROW * index as f32;
        ui.painter().text(
            pos2(panel.left() + FACTS_PAD, y),
            Align2::LEFT_TOP,
            label,
            font.clone(),
            tokens.ink_muted,
        );
        // The value is one line, cut with an ellipsis where the column is full.
        let mut job = LayoutJob::single_section(
            value.clone(),
            TextFormat {
                font_id: font.clone(),
                color: tokens.ink,
                ..Default::default()
            },
        );
        job.wrap = TextWrapping::truncate_at_width(FACTS_W - FACTS_PAD - FACTS_LABEL_W - FACTS_PAD);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter()
            .galley(pos2(panel.left() + FACTS_LABEL_W, y), galley, tokens.ink);
        // The row is painted text: a reader still gets "Audio: English · 5.1".
        let row = Rect::from_min_size(
            pos2(panel.left() + FACTS_PAD, y),
            vec2(FACTS_W - 2. * FACTS_PAD, FACTS_ROW),
        );
        let response = ui.interact(row, ui.scope_id().with(("fact", index)), Sense::hover());
        let name = format!("{label}: {value}");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, &name));
    }
    panel
}

/// What ends the meta line after its rating: when it will be over, else its genres.
fn item_tail(item: &BaseItemDto, runtime: Option<Ticks>) -> String {
    hero::ends_at_in(item, runtime).unwrap_or_else(|| hero::genres(item, 3))
}

/// A collection's line: `7 films · 1993–2023 · 15h 40m`.
fn collection_meta(children: &[BaseItemDto]) -> String {
    let mut parts = vec![count_line(children)];
    let years: Vec<i32> = children.iter().filter_map(|child| child.production_year).collect();
    match (years.iter().min(), years.iter().max()) {
        (Some(first), Some(last)) if first == last => parts.push(first.to_string()),
        (Some(first), Some(last)) => parts.push(format!("{first}–{last}")),
        _ => {}
    }
    if let Some(total) = total_runtime(children) {
        parts.push(total);
    }
    parts.join(" · ")
}

/// A playlist's line: `5 films · 10h 25m`.
fn playlist_meta(children: &[BaseItemDto]) -> String {
    let mut parts = vec![count_line(children)];
    if let Some(total) = total_runtime(children) {
        parts.push(total);
    }
    parts.join(" · ")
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
        // A version that's gone goes to the last the item has.
        assert_eq!(selected_source(&item, 9).map(|source| source.id.as_str()), Some("two"));
        assert!(selected_source(&film("bare", false), 0).is_none(), "no versions at all");
    }
}
