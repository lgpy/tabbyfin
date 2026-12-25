//! A show's page on Spotlight, and a season's: what to watch next over its own picture, the
//! seasons with a mark for each episode, and the open season's episodes as a grid across the page.

use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};
use rune::{El, PointerKind, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::Position;
use tabbyfin_core::item_menu;
use tabbyfin_engine::item_menu::is_played;
use tabbyfin_i18n::item_text::{episode_label, is_placeholder_episode_name, landscape_image, runtime_text};
use tabbyfin_i18n::tr;

use super::data::ItemData;
use super::{Episodes, ItemAction, ItemPage, OpenSeason, Slots};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{
    BACKDROP_W, SIDE, hero_name, hero_picture_from, icons, item_picture, meta_line, place_key, progress_bar,
};

/// A show's hero in a window 1080 tall.
const HERO_H: f32 = 604.;
const NAME_SIZE: f32 = 46.;
/// An episode's still narrower than this is too soft to fill the page.
const STILL_MIN_W: u32 = 900;
/// Between the seasons and the episode grid.
const GRID_GAP: f32 = 48.;
/// A season's card.
const SEASON_W: f32 = 330.;
const SEASON_PAD: f32 = 18.;
/// The most episodes that each get a mark.
const MARKS_MOST: usize = 40;
/// The episode grid's gaps.
const CARD_GAP: f32 = 20.;
const ROW_GAP: f32 = 28.;
/// A card's width the grid aims for.
const CARD_TARGET_W: f32 = 284.;

/// Whether `kind` has Spotlight's show layout: a series or a season.
pub(super) fn heads(kind: BaseItemKind) -> bool {
    matches!(kind, BaseItemKind::Series | BaseItemKind::Season)
}

/// How many episode cards fit across `width`.
pub(super) fn episode_columns(width: f32) -> usize {
    let fit = (((width + CARD_GAP) / (CARD_TARGET_W + CARD_GAP)).floor() as usize).max(1);
    let off = |columns: usize| (card_width(width, columns) - CARD_TARGET_W).abs();
    if off(fit + 1) < off(fit) { fit + 1 } else { fit }
}

fn card_width(width: f32, columns: usize) -> f32 {
    (width - CARD_GAP * columns.saturating_sub(1) as f32) / columns.max(1) as f32
}

/// The show's hero: what to watch next, over that episode's own picture. A show with nothing next
/// leads with itself.
pub(super) fn hero(
    scene: Scene,
    data: &ItemData,
    actions: &[ItemAction],
    popped: super::spotlight::Popped,
    action_section: usize,
) -> El {
    use super::spotlight::{
        PICTURE_BELOW, PICTURE_FADE, action_rows, hero_room, overview_words, words_column, words_width,
    };
    let item = &data.item;
    let shown = data.series_item();
    let next = data.up_next.as_ref();
    let look = scene.look;
    let words_w = words_width(scene);
    let (words_top, height) = hero_room(scene.height, HERO_H);
    let (play_note, resume_note) = match next {
        Some(episode) => super::spotlight::notes(episode, episode.run_time_ticks),
        None => (None, None),
    };
    let hero_look = super::spotlight::HeroLook {
        play: tr!("item-play"),
        play_note,
        resume: tr!("item-resume"),
        resume_note,
        progress: next.and_then(item_menu::progress),
        popped,
    };
    let mut words;
    let mut overview = shown.overview.as_ref();
    if let Some(episode) = next {
        let label = episode_label(episode);
        let up_next = [tr!("player-up-next"), label]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        // The episode's own year and length, with what the show is rated and about.
        let facts = BaseItemDto {
            production_year: episode.production_year,
            official_rating: episode
                .official_rating
                .clone()
                .or_else(|| shown.official_rating.clone()),
            community_rating: episode.community_rating,
            ..Default::default()
        };
        words = words_column((words_top - 26.).max(88.))
            .child(hero_name(scene, shown, 22., [300., 64.], shown.name.clone()).mb(14.))
            .child(
                col()
                    .gap(4.)
                    .items_start()
                    .child(
                        text(up_next)
                            .key("up-next")
                            .font(look.medium(theme::BASE))
                            .color(look.brand),
                    )
                    .child(
                        text(episode.name.clone())
                            .key("up-next-name")
                            .font(look.medium(NAME_SIZE).tracking(-0.5))
                            .color(look.ink)
                            .max_lines(2)
                            .max_w((scene.width - 2. * SIDE).clamp(1., 760.)),
                    ),
            )
            .child(meta_line(
                look,
                &facts,
                episode.run_time_ticks,
                crate::ui::genres(shown),
            ));
        overview = match &episode.overview {
            _ if scene.hides(episode) => None,
            Some(words) if !words.is_empty() => Some(words),
            _ => overview,
        };
    } else {
        words = words_column(words_top)
            .child(hero_name(scene, shown, NAME_SIZE, [470., 132.], shown.name.clone()).mb(8.))
            .child(meta_line(look, shown, None, Some(meta_tail(shown, data))));
    }
    if let Some(overview) = overview {
        words = words.children(overview_words(look, overview, words_w));
    }
    words = words.child(action_rows(scene, item, actions, &hero_look, action_section).mt(8.));
    let (of, picture) = hero_still(scene, shown, next);
    col()
        .w_full()
        .min_h(height)
        .shrink_by(0.)
        .pb(24.)
        .child(hero_picture_from(
            scene,
            of,
            picture,
            height + PICTURE_BELOW + 46.,
            PICTURE_FADE,
        ))
        .child(words)
}

/// The picture behind a show's words: the next episode's still, unless it would give the episode
/// away or is too small to fill the page, and then the show's own.
fn hero_still<'a>(
    scene: Scene,
    shown: &'a BaseItemDto,
    next: Option<&'a BaseItemDto>,
) -> (&'a BaseItemDto, Option<ImageRequest>) {
    let own = (shown, shown.backdrop_image());
    let Some(episode) = next.filter(|episode| !scene.hides(episode)) else {
        return own;
    };
    let Some(still) = episode.image(ImageType::Primary) else {
        return own;
    };
    let size = scene
        .pictures
        .get(&still.clone().fill_width(BACKDROP_W))
        .map(|image| image.size());
    match size {
        Some(Some([width, height])) if width < STILL_MIN_W || height >= width => own,
        // Failed to load.
        None => own,
        _ => (episode, Some(still)),
    }
}
/// What the hero's meta line ends with: how many seasons the show has and its genres.
fn meta_tail(shown: &BaseItemDto, data: &ItemData) -> String {
    let mut parts = Vec::new();
    let seasons = data.seasons().len();
    if seasons > 0 {
        parts.push(tr!("item-season-count", count = seasons));
    }
    if let Some(genres) = crate::ui::genres(shown) {
        parts.push(genres);
    }
    parts.join(" · ")
}

/// The seasons and the open season's episodes.
pub(super) fn body(
    scene: Scene,
    data: &ItemData,
    open: Option<&OpenSeason>,
    episodes: Episodes<'_>,
    slots: Slots,
    episode_columns: usize,
) -> El {
    let Some(open) = open else {
        return col().w_full();
    };
    let mut body = col().w_full().shrink_by(0.).gap(GRID_GAP);
    let seasons = data.seasons();
    if !seasons.is_empty() {
        let next = data.up_next.as_ref().map(|next| next.id.as_str());
        let cards = seasons.iter().enumerate().map(|(index, season)| {
            let at = Position {
                section: slots.children,
                index,
            };
            let on = open.id == season.id;
            let listed: Option<&[BaseItemDto]> = match &episodes {
                Episodes::Loaded(list) if on => Some(list),
                _ => None,
            };
            season_card(scene, season, Watched::of(season, listed, next), on, at)
        });
        body = body.child(
            row()
                .key("shelf-seasons")
                .w_full()
                .px(SIDE)
                // Room for a focused card's ring, which the viewport would cut.
                .py(5.)
                .my(-5.)
                .gap(10.)
                .scroll_x()
                .scroll_margin(SIDE)
                .scroll_drag_pointer_kinds([PointerKind::Mouse, PointerKind::Touch, PointerKind::Pen])
                .children(cards),
        );
    }
    body.child(
        el().w_full()
            .px(SIDE)
            .child(episodes_grid(scene, data, &episodes, episode_columns, slots.episodes)),
    )
}

/// How far through a season is: a mark for each episode, and how many there are.
struct Watched {
    marks: Vec<Mark>,
    done: usize,
    total: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Watched,
    /// The one to watch next, or one under way.
    Next,
    Left,
}

impl Watched {
    /// From the season's `episodes` where they're loaded, else from the server's count of what's
    /// left in it, which is taken to be its end.
    fn of(season: &BaseItemDto, episodes: Option<&[BaseItemDto]>, next: Option<&str>) -> Self {
        if let Some(episodes) = episodes {
            let marks: Vec<Mark> = episodes
                .iter()
                .map(|episode| match episode {
                    // Watched again, it's under way.
                    _ if next == Some(episode.id.as_str()) => Mark::Next,
                    _ if is_played(episode) => Mark::Watched,
                    _ if item_menu::progress(episode).is_some() => Mark::Next,
                    _ => Mark::Left,
                })
                .collect();
            return Self {
                done: episodes.iter().filter(|episode| is_played(episode)).count(),
                total: episodes.len(),
                marks,
            };
        }
        let left = season
            .user_data
            .as_ref()
            .and_then(|data| data.unplayed_item_count)
            .map_or(0, |left| left as usize);
        let total = season.child_count.map_or(left, |count| count as usize).max(left);
        let done = total - left;
        Self {
            marks: (0..total)
                .map(|index| if index < done { Mark::Watched } else { Mark::Left })
                .collect(),
            done,
            total,
        }
    }

    fn words(&self) -> String {
        match (self.done, self.total) {
            (_, 0) => String::new(),
            (0, total) => tr!("item-episode-count", count = total),
            (done, total) => tr!("item-watched-of", done = done, total = total),
        }
    }
}

/// A season: its name, how much of it has been watched, and a mark for each episode.
fn season_card(scene: Scene, season: &BaseItemDto, watched: Watched, open: bool, at: Position) -> El {
    let look = scene.look;
    let words = watched.words();
    let mut name = text(season.name.clone())
        .font(look.medium(theme::BASE))
        .color(look.ink)
        .truncate()
        .grow(1.)
        .min_w(0.);
    if open {
        name = name.key("season-name");
    }
    let mut count = text(words.clone())
        .font(look.text(13.))
        .color(look.ink_muted)
        .nowrap()
        .shrink_by(0.);
    if open {
        count = count.key("season-facts");
    }
    let inner = SEASON_W - 2. * SEASON_PAD;
    let marks = if watched.total > MARKS_MOST {
        // Too many to tell apart: one bar for all of them.
        let done = watched.done as f32 / watched.total as f32;
        row()
            .h(7.)
            .w_full()
            .radius(3.)
            .fill(look.track)
            .child(el().size(inner * done, 7.).radius(3.).fill(look.brand))
    } else {
        let gap = if watched.total > 24 { 2. } else { 4. };
        let marks = watched.marks.iter().map(|mark| {
            let bar = el().grow(1.).w(0.).min_w(0.).h(7.).radius(3.);
            match mark {
                Mark::Watched => bar.fill(look.brand),
                Mark::Next => bar.border(2., look.brand),
                Mark::Left => bar.fill(look.track),
            }
        });
        row().h(7.).w_full().gap(gap).children(marks)
    };
    let card = col()
        .key(place_key(at))
        .w(SEASON_W)
        .shrink_by(0.)
        .px(SEASON_PAD)
        .pt(14.)
        .pb(16.)
        .gap(11.)
        .radius(theme::RADIUS)
        .role("button")
        .label(format!("{}, {words}", season.name).trim_end_matches(", ").to_owned())
        .a11y_selected(open)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., look.brand)
        .cursor(rune::Cursor::Pointer)
        .on_press({
            let season = season.clone();
            move |state: &mut State| {
                if let Some((page, requests, _)) = state.page_mut::<ItemPage>() {
                    page.open_season_episodes(&season, requests);
                }
            }
        })
        .child(row().w_full().gap(16.).items_center().child(name).child(count))
        .child(marks);
    let card = if open {
        card.fill(look.inset_hover).border(1., look.brand)
    } else {
        card.fill(look.frost())
            .border(1., look.surface_border)
            .hover_fill(look.inset_hover)
    };
    crate::ui::menu_anchor(card, crate::browse::item_menu::item_menu(season))
}
/// The open season's episodes as a grid of cards.
fn episodes_grid(scene: Scene, data: &ItemData, episodes: &Episodes<'_>, columns: usize, section: usize) -> El {
    let columns = columns.max(1);
    let width = (scene.width - 2. * SIDE).max(1.);
    match episodes {
        Episodes::Loaded(list) if !list.is_empty() => {
            let card_w = card_width(width, columns);
            let rows = list.chunks(columns).enumerate().map(|(line, chunk)| {
                let cards = chunk.iter().enumerate().map(|(column, episode)| {
                    let index = line * columns + column;
                    let next = data.up_next.as_ref().is_some_and(|next| next.id == episode.id);
                    episode_card(
                        scene,
                        episode,
                        card_w,
                        next,
                        Position { section, index },
                        list[index + 1..].to_vec(),
                    )
                });
                row().gap(CARD_GAP).items_start().children(cards)
            });
            col().w_full().gap(ROW_GAP).children(rows)
        }
        Episodes::Loaded(_) => band_note(scene, tr!("item-no-episodes"), false),
        Episodes::Loading => band_note(scene, String::new(), true),
        Episodes::Failed(error) => band_note(scene, crate::browse::item::describe_error(error), false),
    }
}

/// An episode's card: its still, number and name with its length, and three lines of synopsis. Its
/// Watched toggle, and Play on the one that's next, show under the pointer.
#[allow(clippy::too_many_arguments)]
fn episode_card(
    scene: Scene,
    episode: &BaseItemDto,
    width: f32,
    next: bool,
    at: Position,
    rest: Vec<BaseItemDto>,
) -> El {
    let look = scene.look;
    let hidden = scene.hides(episode);
    let still_h = width * 9. / 16.;
    let request = landscape_image(episode);
    let mut still =
        item_picture(scene, episode, request.as_ref(), width, still_h, theme::RADIUS).focus_ring(2.5, 2., look.brand);
    if is_played(episode) {
        still = still.child(
            el().pin(None, Some(8.), Some(8.), None)
                .size(22., 22.)
                .center()
                .shrink_by(0.)
                .radius(11.)
                .fill(look.brand)
                .child(icon(&icons::CHECK, 16.).color(look.brand_foreground)),
        );
    }
    if next {
        still = still
            .outline(2., 3., look.brand)
            .children(item_menu::progress(episode).map(|fraction| {
                progress_bar(look, fraction, (width - 20.).max(1.), 5.).pin(Some(10.), None, None, Some(10.))
            }))
            .child(
                el().key(format!("episode-play-{}", episode.id))
                    .pin(Some((width - 48.) / 2.), Some((still_h - 48.) / 2.), None, None)
                    .size(48., 48.)
                    .shrink_by(0.)
                    .center()
                    .radius(24.)
                    .fill(look.brand)
                    .group_opacity(0., 1.)
                    .role("button")
                    .label(tr!("item-play-episode", episode = title(episode)))
                    .focusable(true)
                    .press_on_return()
                    .cursor(rune::Cursor::Pointer)
                    .on_press({
                        let episode = episode.clone();
                        move |state: &mut State| super::play_episode(state, &episode)
                    })
                    .child(icon(&icons::PLAY_ARROW, 28.).color(look.brand_foreground)),
            );
    }
    let watched_key = format!("episode-watched-{}", episode.id);
    let watched = crate::ui::Round::new(
        watched_key,
        if is_played(episode) {
            &icons::CHECK_CIRCLE
        } else {
            &icons::CHECK_OUTLINE
        },
        tr!("item-watched"),
    )
    .size(32., 18.)
    .on(is_played(episode))
    .build(look)
    .on_press({
        let id = episode.id.clone();
        let played = is_played(episode);
        move |state: &mut State| super::toggle_played(state, id.clone(), !played)
    });
    let still = still.child(
        el().pin(Some(8.), Some(8.), None, None)
            .radius(16.)
            .fill(look.frost())
            .group_opacity(0., 1.)
            .child(watched),
    );
    let heading = title(episode);
    let length = episode.run_time_ticks.map(runtime_text).unwrap_or_default();
    let mut name_line = row().w_full().items_center().gap(10.).child(
        text(heading.clone())
            .font(look.medium(15.))
            .color(look.ink)
            .truncate()
            .grow(1.)
            .min_w(0.),
    );
    if !length.is_empty() {
        name_line = name_line.child(text(length).font(look.text(theme::XS)).color(look.ink_muted).nowrap());
    }
    let card = col()
        .key(place_key(at))
        .w(width)
        .shrink_by(0.)
        .gap(4.)
        .hover_group()
        .role("button")
        .label(heading.clone())
        .focusable(true)
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .on_press({
            let episode = episode.clone();
            move |state: &mut State, tx: &mut Tx| state.open_item(&episode, tx)
        })
        .child(still)
        .child(name_line.mt(7.));
    let card = match episode.overview.as_ref().filter(|words| !words.is_empty() && !hidden) {
        Some(overview) => card.child(
            text(overview.clone())
                .font(look.text(13.).lh(1.46 * look.text(13.).size))
                .color(look.ink_muted)
                .max_lines(3)
                .w_full(),
        ),
        None => card,
    };
    crate::ui::menu_anchor(card, super::row_menu(episode.clone(), super::RowPlay::Entries(rest)))
}

/// The card's title: its number and name, or its name where Jellyfin only numbered it.
fn title(episode: &BaseItemDto) -> String {
    match episode.index_number {
        Some(number) if !is_placeholder_episode_name(&episode.name) => format!("{number}. {}", episode.name),
        _ => episode.name.clone(),
    }
}

/// A note where the episodes go: the loader while they load, or a message.
fn band_note(scene: Scene, message: String, loading: bool) -> El {
    let look = scene.look;
    let mut note = el().w_full().h(crate::ui::LANDSCAPE_H).center().child(if loading {
        crate::ui::spinner(look.brand, 32.)
    } else {
        text(message)
            .key("episodes-note")
            .font(look.text(theme::SM))
            .color(look.ink_muted)
    });
    if loading {
        note = note.child(el().key("episodes-loading").size(1., 1.));
    }
    note
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;
    use serde_json::json;

    use super::{Mark, Watched, card_width, episode_columns};

    /// Six cards fit a 1920-point window's content (1808), three a 1000-point one's (888).
    #[test]
    fn the_column_count_follows_the_content_width() {
        assert_eq!(episode_columns(1808.), 6);
        assert_eq!(episode_columns(888.), 3);
        assert_eq!(episode_columns(300.), 1);
        for width in [700., 888., 1168., 1808., 2400.] {
            let width_of_card = card_width(width, episode_columns(width));
            assert!(
                (230. ..=345.).contains(&width_of_card),
                "{width}: {} cards {width_of_card} wide",
                episode_columns(width)
            );
        }
    }

    /// A loaded season marks each episode as it is; one that isn't counts what the server says is
    /// left at its end.
    #[test]
    fn a_season_marks_its_episodes() {
        let item = |value| serde_json::from_value::<BaseItemDto>(value).expect("an item");
        let season = item(json!({
            "Id": "s", "Name": "Season 1", "Type": "Season", "ChildCount": 5, "UserData": { "UnplayedItemCount": 3 }
        }));
        let closed = Watched::of(&season, None, None);
        assert_eq!((closed.done, closed.total), (2, 5));
        assert_eq!(closed.marks[1..3], [Mark::Watched, Mark::Left]);
        assert_eq!(closed.words(), "2 of 5 watched");
        let episode = |id: &str, played: bool| {
            item(json!({ "Id": id, "Name": id, "Type": "Episode", "UserData": { "Played": played } }))
        };
        let list = [episode("a", true), episode("b", false), episode("c", false)];
        let open = Watched::of(&season, Some(&list), Some("b"));
        assert_eq!(open.marks, [Mark::Watched, Mark::Next, Mark::Left]);
        assert_eq!((open.done, open.total), (1, 3));
        let bare = item(json!({ "Id": "s", "Name": "Season 1", "Type": "Season" }));
        assert_eq!(Watched::of(&bare, None, None).words(), "", "nothing known about it");
    }
}
