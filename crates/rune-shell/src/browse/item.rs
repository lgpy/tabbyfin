//! An item's page: its hero, then what it holds (a show's seasons and the open one's episodes, a
//! collection's or a playlist's items), its cast, and more like it.

use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ImageType, ItemField};
use jellyfin::{Client, ImageRequest, ItemsQuery};
use rune::{Cursor, El, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::item_menu;
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::item_text::{episode_label, kind_label, landscape_image, poster_image, runtime_text};
use tabbyfin_i18n::tr;

use super::play::play_button;
use super::{Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    POSTER_W, SIDE, Shape, Shelf, ShelfScroll, genres, hero_name, hero_picture, icons, item_card, loading, meta_line,
    picture, place_key, progress_bar, shelf,
};

const HERO_H: f32 = 520.;
const HERO_FADE: f32 = 200.;
/// Where the words start: under the bar.
const WORDS_TOP: f32 = 104.;
const NAME: f32 = 48.;
const POSTER_SCALE: f32 = 112. / POSTER_W;
const SIMILAR_LIMIT: u32 = 12;
const FACE: f32 = 88.;
const FIELDS: &[ItemField] = &[
    ItemField::Overview,
    ItemField::Genres,
    ItemField::People,
    ItemField::Taglines,
];
const CARD_FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// The page's sections, as the cursor walks them.
const SEASONS: usize = 0;
const EPISODES: usize = 1;
const CHILDREN: usize = 2;
const SIMILAR: usize = 3;

pub struct ItemPage {
    id: String,
    data: Load<Details>,
    loading: Option<Task<jellyfin::Result<Details>>>,
    /// Another season's episodes on their way, and its place among the seasons.
    season: Option<(usize, Task<jellyfin::Result<Vec<BaseItemDto>>>)>,
    seasons: ShelfScroll,
    children: ShelfScroll,
    cast: ShelfScroll,
    similar: ShelfScroll,
}

#[derive(Debug, Default)]
struct Details {
    item: BaseItemDto,
    seasons: Vec<BaseItemDto>,
    /// The season whose episodes are shown.
    open: usize,
    episodes: Vec<BaseItemDto>,
    children: Vec<BaseItemDto>,
    similar: Vec<BaseItemDto>,
}

/// The season a show opens on: the first with something left to watch, specials last.
fn season_to_open(seasons: &[BaseItemDto]) -> usize {
    let left = |season: &BaseItemDto| {
        season
            .user_data
            .as_ref()
            .and_then(|data| data.unplayed_item_count)
            .is_some_and(|count| count > 0)
    };
    let regular = |season: &BaseItemDto| season.index_number != Some(0);
    seasons
        .iter()
        .position(|season| regular(season) && left(season))
        .or_else(|| seasons.iter().position(regular))
        .unwrap_or(0)
}

async fn episodes(client: &Client, series: &str, season: &str) -> jellyfin::Result<Vec<BaseItemDto>> {
    Ok(client
        .episodes(series, Some(season), &[ItemField::Overview])
        .await?
        .items)
}

async fn load(client: Client, id: String) -> jellyfin::Result<Details> {
    let item = client.item(&id, FIELDS).await?;
    let mut details = Details::default();
    match item.kind {
        BaseItemKind::Series => {
            details.seasons = client.seasons(&id, CARD_FIELDS).await?.items;
            details.open = season_to_open(&details.seasons);
            if let Some(season) = details.seasons.get(details.open) {
                details.episodes = episodes(&client, &id, &season.id).await?;
            }
        }
        BaseItemKind::Season => {
            if let Some(series) = &item.series_id {
                details.episodes = episodes(&client, series, &id).await?;
            }
        }
        BaseItemKind::Playlist => details.children = client.playlist_items(&id, CARD_FIELDS).await?.items,
        BaseItemKind::BoxSet => {
            let query = ItemsQuery {
                parent_id: Some(id.clone()),
                fields: CARD_FIELDS.to_vec(),
                ..Default::default()
            };
            details.children = client.items(&query).await?.items;
        }
        _ => {}
    }
    if matches!(item.kind, BaseItemKind::Movie | BaseItemKind::Series) {
        // A nicety: the page is whole without it.
        details.similar = client
            .similar(&id, SIMILAR_LIMIT, CARD_FIELDS)
            .await
            .inspect_err(|err| tracing::warn!("couldn't get what's like an item: {err}"))
            .map(|result| result.items)
            .unwrap_or_default();
    }
    details.item = item;
    Ok(details)
}

impl ItemPage {
    pub fn new(id: String, requests: &Requests) -> Self {
        Self {
            data: Load::Loading,
            loading: Some(requests.spawn(load(requests.client.clone(), id.clone()))),
            id,
            season: None,
            seasons: ShelfScroll::default(),
            children: ShelfScroll::default(),
            cast: ShelfScroll::default(),
            similar: ShelfScroll::default(),
        }
    }
}

impl Page for ItemPage {
    fn loading(&self) -> bool {
        self.loading.is_some() || self.season.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        *self = Self::new(self.id.clone(), requests);
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.data = match result {
                Ok(details) => Load::Loaded(details),
                Err(error) => Load::Failed(work.failed(error)),
            };
            changed = true;
        }
        if let Some((open, task)) = &mut self.season
            && let Some(result) = task.poll()
        {
            let open = *open;
            self.season = None;
            match (result, &mut self.data) {
                (Ok(episodes), Load::Loaded(details)) => {
                    details.open = open;
                    details.episodes = episodes;
                }
                (Ok(_), _) => {}
                (Err(error), data) => *data = Load::Failed(work.failed(error)),
            }
            changed = true;
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        let Load::Loaded(details) = &self.data else {
            return Vec::new();
        };
        vec![
            Section::row(details.seasons.len()),
            Section::grid(details.episodes.len(), 1),
            Section::row(details.children.len()),
            Section::row(details.similar.len()),
        ]
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        let details = match &self.data {
            Load::Loading => return el().w_full().h(scene.height).child(loading(scene.look)),
            Load::Failed(error) => return failure(scene.look, scene.height, error),
            Load::Loaded(details) => details,
        };
        let mut page = col()
            .w_full()
            .shrink_by(0.)
            .pb(32.)
            .gap(24.)
            .child(hero(scene, details));
        if !details.seasons.is_empty() {
            page = page.child(self.season_line(scene, details));
        }
        if !details.episodes.is_empty() {
            let heading = details
                .seasons
                .get(details.open)
                .map_or_else(|| tr!("item-episodes"), |season| season.name.clone());
            page = page.child(
                col()
                    .w_full()
                    .px(SIDE)
                    .gap(8.)
                    .child(
                        text(heading)
                            .key("season-name")
                            .font(scene.look.text(theme::XXL))
                            .color(scene.look.ink),
                    )
                    .children(
                        details
                            .episodes
                            .iter()
                            .enumerate()
                            .map(|(index, episode)| episode_row(scene, episode, index)),
                    ),
            );
        }
        let posters = |items: &[BaseItemDto], section| {
            items
                .iter()
                .enumerate()
                .map(|(index, item)| item_card(scene, item, Shape::Poster, POSTER_SCALE, Position { section, index }))
                .collect::<Vec<_>>()
        };
        if !details.children.is_empty() {
            let title = match details.item.kind {
                BaseItemKind::Playlist => tr!("item-playlist"),
                _ => super::count_text(None, details.children.len()),
            };
            let cards = posters(&details.children, CHILDREN);
            page = page.child(shelf(
                scene,
                Shelf {
                    key: "shelf-children",
                    title,
                    link: None,
                    scroll: &self.children,
                    width: scene.width,
                    gap: 21.,
                },
                cards,
            ));
        }
        if !details.item.people.is_empty() {
            let faces = details.item.people.iter().map(|person| face(scene, person));
            let title = tr!("item-cast-and-crew");
            page = page.child(shelf(
                scene,
                Shelf {
                    key: "shelf-cast",
                    title,
                    link: None,
                    scroll: &self.cast,
                    width: scene.width,
                    gap: 8.,
                },
                faces,
            ));
        }
        if !details.similar.is_empty() {
            let cards = posters(&details.similar, SIMILAR);
            let title = tr!("item-more-like-this");
            page = page.child(shelf(
                scene,
                Shelf {
                    key: "shelf-similar",
                    title,
                    link: None,
                    scroll: &self.similar,
                    width: scene.width,
                    gap: 18.,
                },
                cards,
            ));
        }
        page
    }
}

impl ItemPage {
    /// Shows another season's episodes; the open one's stay until they arrive.
    fn open_season(&mut self, index: usize, requests: &Requests) {
        let Load::Loaded(details) = &self.data else {
            return;
        };
        let Some(season) = details.seasons.get(index) else {
            return;
        };
        if index == details.open {
            self.season = None;
            return;
        }
        let (client, series, season) = (requests.client.clone(), self.id.clone(), season.id.clone());
        let task = requests.spawn(async move { episodes(&client, &series, &season).await });
        self.season = Some((index, task));
    }

    fn season_line(&self, scene: Scene, details: &Details) -> El {
        let look = scene.look;
        // The season just picked is marked at once, before its episodes arrive.
        let open = self.season.as_ref().map_or(details.open, |(index, _)| *index);
        let seasons = details.seasons.iter().enumerate().map(|(index, season)| {
            let on = index == open;
            let request = poster_image(season);
            let mut poster = picture(scene, request.as_ref(), 64., 96., 8.).focus_ring(2., 4., look.brand);
            if on {
                poster = poster.outline(2.5, 1.5, look.brand);
            } else {
                poster = poster.child(
                    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .radius(8.)
                        .fill(look.backdrop_top.alpha(0.35))
                        .group_opacity(1., 0.),
                );
            }
            col()
                .key(place_key(Position {
                    section: SEASONS,
                    index,
                }))
                .w(76.)
                .shrink_by(0.)
                .gap(6.)
                .items_center()
                .hover_group()
                .role("button")
                .label(season.name.clone())
                .a11y_selected(on)
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(move |state: &mut State| {
                    if let Some((page, requests, _)) = state.page_mut::<ItemPage>() {
                        page.open_season(index, requests);
                    }
                })
                .child(poster)
                .child(
                    text(season.name.clone())
                        .font(look.text(theme::XS))
                        .color(if on { look.ink } else { look.ink_muted })
                        .truncate()
                        .max_w(76.),
                )
        });
        shelf(
            scene,
            Shelf {
                key: "shelf-seasons",
                title: tr!("item-seasons"),
                link: None,
                scroll: &self.seasons,
                width: scene.width,
                gap: 8.,
            },
            seasons,
        )
    }
}

fn hero(scene: Scene, details: &Details) -> El {
    let look = scene.look;
    let item = &details.item;
    let words_w = (scene.width - 2. * SIDE).max(1.);
    let name = match item.kind {
        BaseItemKind::Episode => [episode_label(item), item.name.clone()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        _ => item.name.clone(),
    };
    let mut words = col()
        .pin(Some(SIDE), Some(WORDS_TOP), None, None)
        .w(words_w)
        .items_start()
        .gap(10.);
    if let (Some(series), Some(id)) = (&item.series_name, &item.series_id) {
        let id = id.clone();
        words = words.child(
            text(series.to_uppercase())
                .key("series")
                .font(look.text(theme::XS))
                .color(look.brand)
                .role("link")
                .label(series.clone())
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 3., look.brand)
                .cursor(Cursor::Pointer)
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    if let Some(browser) = state.browser_mut() {
                        browser.open_id(id.clone(), tx);
                    }
                }),
        );
    }
    let show = item.kind == BaseItemKind::Series;
    let tail = [
        show.then(|| tr!("item-season-count", count = details.seasons.len())),
        genres(item),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    words = words
        // The room of the tallest logo, the name at its bottom, so what's under it stays put.
        .child(col().min_h(97.).justify_end().child(hero_name(scene, item, NAME, name)))
        .child(meta_line(look, item, !show, Some(tail)));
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
    if let Some(fraction) = item_menu::progress(item) {
        words = words.child(progress_bar(fraction, 300., 4.));
    }
    words = words.children(play_button(scene, "play".into(), item));
    el().w_full()
        .h(HERO_H)
        .shrink_by(0.)
        .child(hero_picture(scene, item, HERO_H, HERO_FADE))
        .child(words)
}

/// An episode in a season's list: its still, name, runtime and summary.
fn episode_row(scene: Scene, episode: &BaseItemDto, index: usize) -> El {
    let look: Look = scene.look;
    let hidden = scene.hides(episode);
    let request = landscape_image(episode).filter(|_| !hidden);
    let mut still = picture(scene, request.as_ref(), 160., 90., 6.);
    if let Some(fraction) = item_menu::progress(episode) {
        still = still.child(progress_bar(fraction, 144., 4.).pin(Some(8.), None, None, Some(8.)));
    }
    let heading = match episode.index_number {
        Some(number) => format!("{number}. {}", episode.name),
        None => episode.name.clone(),
    };
    let mut words = col().grow(1.).min_w(0.).gap(4.).child(
        text(heading.clone())
            .font(look.text(theme::BASE))
            .color(look.ink)
            .truncate()
            .w_full(),
    );
    if let Some(ticks) = episode.run_time_ticks.filter(|ticks| ticks.0 > 0) {
        words = words.child(
            text(runtime_text(ticks))
                .font(look.text(theme::SM))
                .color(look.ink_muted),
        );
    }
    if let Some(overview) = episode.overview.as_ref().filter(|words| !words.is_empty() && !hidden) {
        words = words.child(
            text(overview.clone())
                .font(look.text(theme::SM))
                .color(look.ink_muted)
                .max_lines(2)
                .w_full(),
        );
    }
    let opened = episode.clone();
    let mut line = row()
        .key(place_key(Position {
            section: EPISODES,
            index,
        }))
        .w_full()
        .padding(10.)
        .gap(14.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(look.inset)
        .hover_fill(look.inset_hover)
        .role("button")
        .label(heading)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 0., look.brand)
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| state.open_item(&opened, tx))
        .child(still)
        .child(words);
    if item_menu::is_played(episode) {
        line = line.child(icon(&icons::CHECK, 20.).color(look.brand));
    }
    line
}

/// A cast or crew member: their photo in a circle or their initials on their pastel, their name
/// and part under it.
fn face(scene: Scene, person: &BaseItemPerson) -> El {
    let look = scene.look;
    let request = person
        .primary_image_tag
        .clone()
        .map(|tag| ImageRequest::new(&person.id, ImageType::Primary, Some(tag)));
    let photo = if request.is_some() {
        picture(scene, request.as_ref(), FACE, FACE, FACE / 2.)
    } else {
        let initials: String = person
            .name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect();
        el().size(FACE, FACE)
            .center()
            .radius(FACE / 2.)
            .fill(theme::avatar(&person.name))
            .child(text(initials).font(look.text(theme::XL)).color(theme::avatar_ink()))
    };
    let part = match (&person.role, person.kind.as_deref()) {
        (Some(role), _) if !role.is_empty() => role.clone(),
        (_, Some("Actor") | None) => String::new(),
        (_, Some(kind)) => kind_label(kind),
    };
    let line = |words: String, size, ink| text(words).font(look.text(size)).color(ink).truncate().max_w(108.);
    col()
        .w(108.)
        .shrink_by(0.)
        .gap(4.)
        .items_center()
        .child(photo)
        .child(line(person.name.clone(), theme::SM, look.ink))
        .child(line(part, theme::XS, look.ink_muted))
}

#[cfg(test)]
mod tests {
    use jellyfin::models::UserItemDataDto;

    use super::*;

    fn season(number: i32, left: u32) -> BaseItemDto {
        BaseItemDto {
            index_number: Some(number),
            user_data: Some(UserItemDataDto {
                unplayed_item_count: Some(left),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_show_opens_on_the_season_with_something_left() {
        assert_eq!(season_to_open(&[season(0, 4), season(1, 0), season(2, 3)]), 2);
        assert_eq!(season_to_open(&[season(0, 4), season(1, 0)]), 1, "all watched");
        assert_eq!(season_to_open(&[season(0, 4)]), 0, "only specials");
        assert_eq!(season_to_open(&[]), 0);
    }
}
