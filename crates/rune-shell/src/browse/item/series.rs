//! A show's page on Spotlight, and a season's: the show's hero, the seasons as one line with the
//! open one's facts beside them, and the open season's episodes as a grid across the page.

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{El, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::Position;
use tabbyfin_core::item_menu;
use tabbyfin_engine::item_menu::is_played;
use tabbyfin_i18n::item_text::{
    episode_label, is_placeholder_episode_name, landscape_image, poster_image, runtime_text,
};
use tabbyfin_i18n::tr;

use super::data::ItemData;
use super::{Episodes, ItemAction, ItemPage, OpenSeason, Slots};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{SIDE, icons, item_picture, place_key, progress_bar};

/// Between the season line and the episode grid.
const GRID_GAP: f32 = 24.;
/// The season poster's size.
const POSTER_W: f32 = 64.;
const POSTER_H: f32 = 96.;
/// Between a season's poster and its name, and its cell's width.
const POSTER_NAME_GAP: f32 = 8.;
const SEASON_CELL_W: f32 = 84.;
const SEASON_GAP: f32 = 20.;
/// The episode grid's gaps.
const CARD_GAP: f32 = 24.;
const ROW_GAP: f32 = 28.;
/// A card's width the grid aims for.
const CARD_TARGET_W: f32 = 348.;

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

/// The show's hero: its backdrop, logo or name, seasons and genres, tagline and synopsis, and
/// the actions.
pub(super) fn hero(
    scene: Scene,
    data: &ItemData,
    actions: &[ItemAction],
    popped: super::spotlight::Popped,
    action_section: usize,
) -> El {
    let item = &data.item;
    let shown = data.series_item();
    let next = data.up_next.as_ref();
    let look = scene.look;
    let words_w = (scene.width - 2. * SIDE).max(1.);
    let episode = next.map(episode_label).filter(|label| !label.is_empty());
    let (play, resume) = match episode.as_deref() {
        Some(episode) => (
            tr!("item-play-episode", episode = episode),
            tr!("item-resume-episode", episode = episode),
        ),
        None => (tr!("item-play"), tr!("item-resume")),
    };
    let (play_note, resume_note) = match next {
        Some(episode) => super::spotlight::notes(episode, episode.run_time_ticks),
        None => (None, None),
    };
    let hero_look = super::spotlight::HeroLook {
        play,
        play_note,
        resume,
        resume_note,
        shuffle_button: false,
        popped,
    };
    let mut words = col()
        .pin(Some(SIDE), Some(super::spotlight::HERO_WORDS_TOP), None, None)
        .w(words_w)
        .items_start()
        .gap(10.)
        .child(
            col()
                .min_h(97.)
                .justify_end()
                .child(crate::ui::hero_name(scene, shown, 48., shown.name.clone())),
        )
        .child(super::spotlight::hero_meta(
            look,
            shown,
            None,
            false,
            Some(meta_tail(shown, data)),
        ));
    if let Some(tagline) = shown.taglines.first() {
        words = words.child(
            text(tagline.clone())
                .font(look.text(theme::BASE))
                .color(look.ink_muted)
                .truncate()
                .max_w(520_f32.min(words_w)),
        );
    }
    if let Some(overview) = shown.overview.as_ref().filter(|words| !words.is_empty()) {
        words = words.child(
            text(overview.clone())
                .key("overview")
                .font(look.text(theme::BASE))
                .color(look.ink)
                .max_lines(3)
                .w(520_f32.min(words_w)),
        );
    }
    if let Some(fraction) = next.and_then(item_menu::progress) {
        words = words.child(progress_bar(fraction, 300., 4.));
    }
    words = words.child(super::spotlight::action_row(
        scene,
        item,
        actions,
        &hero_look,
        action_section,
    ));
    el().w_full()
        .h(super::spotlight::HERO_H)
        .shrink_by(0.)
        .child(crate::ui::hero_picture(
            scene,
            shown,
            super::spotlight::HERO_H,
            super::spotlight::HERO_FADE,
        ))
        .child(words)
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

/// The season line and the open season's episodes.
pub(super) fn body(
    scene: Scene,
    data: &ItemData,
    open: Option<&OpenSeason>,
    episodes: Episodes<'_>,
    slots: Slots,
    episode_columns: usize,
) -> El {
    let look = scene.look;
    if open.is_none() {
        return col().w_full();
    }
    let mut body = col().w_full().shrink_by(0.).px(SIDE).gap(GRID_GAP);
    let seasons = data.seasons();
    if !seasons.is_empty() {
        let season = open.and_then(|open| seasons.iter().find(|season| season.id == open.id));
        let facts = match (open, season) {
            (Some(_), Some(season)) => facts(data, season, &episodes, true),
            (Some(open), None) => Facts {
                name: open.name.clone(),
                line: String::new(),
                progress: None,
            },
            (None, Some(season)) => facts(data, season, &episodes, true),
            (None, None) => Facts {
                name: String::new(),
                line: String::new(),
                progress: None,
            },
        };
        let mut posters = row().gap(SEASON_GAP).items_start();
        for (index, season) in seasons.iter().enumerate() {
            posters = posters.child(season_card(
                scene,
                season,
                open.is_some_and(|open| open.id == season.id),
                Position {
                    section: slots.children,
                    index,
                },
            ));
        }
        let mut line = row().w_full().gap(20.).items_center().flex_wrap().child(posters);
        if !facts.name.is_empty() {
            let mut fact_col = col().grow(1.).min_w(300.).gap(4.).items_start().child(
                text(facts.name.clone())
                    .key("season-name")
                    .font(look.text(theme::XXL))
                    .color(look.ink),
            );
            if !facts.line.is_empty() {
                fact_col = fact_col.child(
                    text(facts.line.clone())
                        .key("season-facts")
                        .font(look.text(theme::SM))
                        .color(look.ink_muted),
                );
            }
            if let Some(fraction) = facts.progress {
                fact_col = fact_col.child(progress_bar(fraction, 420., 4.));
            }
            line = line
                .child(el().w(1.).h(96.).shrink_by(0.).fill(look.surface_border))
                .child(fact_col);
        }
        body = body.child(line.key("shelf-seasons"));
    }
    body.child(episodes_grid(scene, data, &episodes, episode_columns, slots.episodes))
}

/// A season poster on the show's season line, ringed while open.
fn season_card(scene: Scene, season: &BaseItemDto, open: bool, at: Position) -> El {
    let look = scene.look;
    let request = poster_image(season);
    let mut poster =
        item_picture(scene, season, request.as_ref(), POSTER_W, POSTER_H, 8.).focus_ring(2., 4., look.brand);
    if open {
        poster = poster.outline(2.5, 1.5, look.brand);
    } else {
        poster = poster.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .fill(look.backdrop_top.alpha(0.35)),
        );
    }
    let card = col()
        .key(place_key(at))
        .w(SEASON_CELL_W)
        .shrink_by(0.)
        .gap(POSTER_NAME_GAP)
        .items_center()
        .hover_group()
        .role("button")
        .label(season.name.clone())
        .a11y_selected(open)
        .focusable(true)
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .on_press({
            let season = season.clone();
            move |state: &mut State| {
                if let Some((page, requests, _)) = state.page_mut::<ItemPage>() {
                    page.open_season_episodes(&season, requests);
                }
            }
        })
        .child(poster)
        .child(
            text(season.name.clone())
                .font(look.text(theme::XS))
                .color(if open { look.ink } else { look.ink_muted })
                .truncate()
                .max_w(SEASON_CELL_W),
        );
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

/// An episode's card: its still, number and name with its length, and two lines of synopsis.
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
                .size(16., 16.)
                .center()
                .shrink_by(0.)
                .radius(8.)
                .fill(look.brand)
                .child(icon(&icons::CHECK, 12.).color(look.brand_foreground)),
        );
    }
    if next {
        still = still
            .outline(2.5, 1.5, look.brand)
            .children(item_menu::progress(episode).map(|fraction| {
                progress_bar(fraction, (width - 20.).max(1.), 5.).pin(Some(10.), None, None, Some(10.))
            }))
            .child(
                el().key(format!("episode-play-{}", episode.id))
                    .pin(Some((width - 48.) / 2.), Some((still_h - 48.) / 2.), None, None)
                    .size(48., 48.)
                    .shrink_by(0.)
                    .center()
                    .radius(24.)
                    .fill(look.brand)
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
    let still = still.child(el().pin(Some(8.), Some(8.), None, None).child(watched));
    let heading = title(episode);
    let length = episode.run_time_ticks.map(runtime_text).unwrap_or_default();
    let mut name_line = row().w_full().items_center().gap(8.).child(
        text(heading.clone())
            .font(look.text(theme::BASE))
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
        .gap(8.)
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
        .child(name_line);
    let card = match episode.overview.as_ref().filter(|words| !words.is_empty() && !hidden) {
        Some(overview) => card.child(
            text(overview.clone())
                .font(look.text(theme::SM))
                .color(look.ink_muted)
                .max_lines(2)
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

/// The open season's facts: year, count, total runtime, what's under way and left to watch, and
/// how far through it is.
struct Facts {
    name: String,
    line: String,
    progress: Option<f32>,
}

fn facts(data: &ItemData, season: &BaseItemDto, episodes: &Episodes<'_>, with_runtime: bool) -> Facts {
    let answered = matches!(episodes, Episodes::Loaded(_));
    let loaded: &[BaseItemDto] = match episodes {
        Episodes::Loaded(list) => list,
        _ => &[],
    };
    let year = loaded
        .iter()
        .filter_map(|episode| episode.production_year)
        .max()
        .or(season.production_year)
        .or(data.series_item().production_year);
    let count = match answered {
        true => Some(loaded.len()),
        false => season.child_count.map(|count| count as usize).or_else(|| {
            season
                .user_data
                .as_ref()
                .and_then(|data| data.unplayed_item_count)
                .map(|n| n as usize)
        }),
    };
    let total = match answered {
        true => {
            let total: i64 = loaded
                .iter()
                .filter_map(|episode| episode.run_time_ticks)
                .map(|ticks| ticks.0.max(0))
                .sum();
            (total > 0).then_some(Ticks(total))
        }
        false => season.run_time_ticks,
    };
    let under_way = answered.then(|| {
        loaded
            .iter()
            .filter(|episode| item_menu::progress(episode).is_some())
            .count()
    });
    let to_watch = match answered {
        true if loaded.is_empty() => None,
        true => Some(
            loaded
                .iter()
                .filter(|episode| !is_played(episode) && item_menu::progress(episode).is_none())
                .count(),
        ),
        false => season
            .user_data
            .as_ref()
            .and_then(|data| data.unplayed_item_count)
            .map(|count| count as usize),
    };
    let progress = match answered {
        true if loaded.is_empty() => None,
        true => {
            let played = loaded.iter().filter(|episode| is_played(episode)).count() as f32;
            let partial: f32 = loaded.iter().filter_map(item_menu::progress).sum();
            Some(((played + partial) / loaded.len() as f32).clamp(0., 1.))
        }
        false => season
            .user_data
            .as_ref()
            .and_then(|data| data.played_percentage)
            .map(|percentage| percentage as f32 / 100.),
    };
    let mut parts = Vec::new();
    if let Some(year) = year {
        parts.push(year.to_string());
    }
    if let Some(count) = count {
        parts.push(tr!("item-episode-count", count = count));
    }
    if let Some(ticks) = total.filter(|ticks| ticks.0 > 0).filter(|_| with_runtime) {
        parts.push(runtime_text(ticks));
    }
    let mut watching = Vec::new();
    if let Some(under_way) = under_way.filter(|&count| count > 0) {
        watching.push(tr!("item-under-way", count = under_way));
    }
    match to_watch {
        Some(0) if watching.is_empty() => watching.push(tr!("item-watched")),
        Some(0) => {}
        Some(left) => watching.push(tr!("item-to-watch", count = left)),
        None => {}
    }
    if !watching.is_empty() {
        parts.push(watching.join(", "));
    }
    Facts {
        name: season.name.clone(),
        line: parts.join(" · "),
        progress,
    }
}

#[cfg(test)]
mod tests {
    use super::{card_width, episode_columns};

    /// Five cards fit a 1920-point window's content (1840), three a 1000-point one's (920).
    #[test]
    fn the_column_count_follows_the_content_width() {
        assert_eq!(episode_columns(1840.), 5);
        assert_eq!(episode_columns(920.), 3);
        assert_eq!(episode_columns(400.), 1);
        for width in [700., 920., 1200., 1840., 2400.] {
            let width_of_card = card_width(width, episode_columns(width));
            assert!(
                (280. ..=390.).contains(&width_of_card),
                "{width}: {} cards {width_of_card} wide",
                episode_columns(width)
            );
        }
    }
}
