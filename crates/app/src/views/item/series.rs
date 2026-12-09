//! A show's page on Spotlight, and a season's: the show's hero, a film's in height and in where its
//! words and actions sit, the seasons as one line under it (a poster each, with the open one's
//! facts and actions beside them), and the open season's episodes as a grid across the page.
//!
//! `docs/DESIGN.md`'s *Spotlight*, "A show's page": the hero's 520, the season posters 64 x 96,
//! 20 apart, the open one ringed `brand`, the rule after them and the facts in what's left, and
//! the episodes five across the content width, 24 apart. A season's own page is laid out the same
//! way with that season open: it leads with its series (`ItemData::series_item`).

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{Cx, El, col, el, row};

use super::children::band_note;
use super::header;
use super::spotlight;
use super::{Episodes, ItemAction, ItemData, Shared, SharedRef};
use crate::app::State;
use crate::browse::Position;
use crate::i18n::tr;
use crate::item_menu::is_played;
use crate::nav::{NavRequest, Route};
use crate::views::dialogs::AddToPlaylistSlot;
use crate::widgets::episode_card;
use crate::widgets::hero::{self, Hero};
use crate::widgets::season_line::{self, Facts};
use crate::widgets::text::{episode_label, runtime_text};

/// The name's size on a show's hero.
const NAME_SIZE: f32 = 48.;
/// Between the season line and the episode grid.
const GRID_GAP: f32 = 24.;

/// Whether `kind` has Spotlight's show layout: a series or a season.
pub(super) fn heads(kind: BaseItemKind) -> bool {
    matches!(kind, BaseItemKind::Series | BaseItemKind::Season)
}

/// The show's hero: its backdrop, logo or name, the tagline and synopsis, and the actions the page
/// offers - Resume (or Play) of the next episode with what's left of it and when it ends, as a
/// film's, then the frosted round toggles.
#[allow(clippy::too_many_arguments)]
pub(super) fn hero(
    data: &ItemData,
    actions: &[ItemAction],
    selected: Option<Position>,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &super::media_info::MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let item = &data.item;
    let shown = data.series_item();
    let next = data.up_next.as_ref();
    let mut build = Hero::new(shown, spotlight::HERO_H)
        .name_size(NAME_SIZE)
        .tagline()
        .overview_lines(spotlight::OVERVIEW_LINES)
        .plain_meta()
        .fade(spotlight::HERO_FADE)
        .tail(meta_tail(shown, data));
    if let Some(fraction) = next.and_then(crate::widgets::card::progress) {
        build = build.progress(fraction);
    }
    let episode = next.map(episode_label).filter(|label| !label.is_empty());
    let (play, resume) = match episode.as_deref() {
        Some(episode) => (
            tr!("item-play-episode", episode = episode),
            tr!("item-resume-episode", episode = episode),
        ),
        None => (tr!("item-play"), tr!("item-resume")),
    };
    let (play_note, resume_note) = match next {
        Some(episode) => spotlight::notes(episode, episode.run_time_ticks),
        None => (None, None),
    };
    let look = spotlight::Look {
        play,
        play_note,
        resume,
        resume_note,
        shuffle_button: false,
    };
    let download = header::download_look(&s.services().downloads, item);
    let action_els = spotlight::action_row(
        item, actions, selected, &look, &download, shared, add_slot, media_slot, &tokens, s, cx,
    );
    build.show(action_els, s, cx)
}

/// What the hero's meta line ends with: how many seasons the show has and its genres, the year
/// being the item's own.
pub(super) fn meta_tail(shown: &BaseItemDto, data: &ItemData) -> String {
    let mut parts = Vec::new();
    let seasons = data.seasons().len();
    if seasons > 0 {
        parts.push(tr!("item-season-count", count = seasons));
    }
    let genres = hero::genres(shown, 3);
    if !genres.is_empty() {
        parts.push(genres);
    }
    parts.join(" \u{b7} ")
}

/// The season line and the open season's episodes, in the page's padded column.
#[allow(clippy::too_many_arguments)]
pub(super) fn body(
    data: &ItemData,
    shared_state: &SharedRef,
    shared: &Shared,
    episodes: &Episodes<'_>,
    selected: Option<Position>,
    slots_children: usize,
    slots_episodes: usize,
    content_w: f32,
    add_slot: &AddToPlaylistSlot,
    media_slot: &super::media_info::MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let seasons = data.seasons();
    let mut out = col().key("item-show-body").w_full().gap(0.0);
    let Some(open) = &shared.open_season else {
        return out;
    };
    let season = seasons.iter().find(|season| season.id == open.id);
    if !seasons.is_empty() {
        let facts = match season {
            Some(season) => facts(data, season, episodes, true),
            None => Facts {
                name: &open.name,
                line: String::new(),
                progress: None,
            },
        };
        let selected_season = selected
            .filter(|position| position.section == slots_children)
            .map(|position| position.index);
        let seasons_snapshot = std::sync::Arc::new(seasons.to_vec());
        let shared_press = shared_state.clone();
        let shared_menu = shared_state.clone();
        let add_menu_slot = add_slot.clone();
        let media_menu_slot = media_slot.clone();
        let press_seasons = seasons_snapshot.clone();
        let menu_seasons = seasons_snapshot.clone();
        let add_menu = season_line::show(
            seasons,
            Some(&open.id),
            &facts,
            selected_season,
            content_w,
            move |st: &mut State, index: usize| {
                if let Some(season) = press_seasons.get(index).cloned() {
                    let wake = st.wake();
                    let client = st.services().session.client.clone();
                    super::open_season_in(&shared_press, &season, &client, &wake);
                }
            },
            move |st: &mut State, index: usize| {
                if let Some(season) = menu_seasons.get(index).cloned() {
                    let anchor = format!("season-line-{index}");
                    super::open_item_menu_state(
                        st,
                        &shared_menu,
                        &add_menu_slot,
                        &media_menu_slot,
                        season,
                        anchor,
                        tokens,
                        false,
                        Vec::new(),
                        // season_line's menu closure carries no press point: kept on the
                        // anchored hand-drawn rendering.
                        None,
                    );
                }
            },
            s,
            cx,
        );
        out = out.child(add_menu);
        let _ = slots_episodes;
    }
    if !seasons.is_empty() {
        out = out.child(el().key("item-season-grid-gap").h(GRID_GAP));
    }
    let episodes_el = episodes_grid(
        data,
        episodes,
        selected,
        slots_episodes,
        content_w,
        shared_state,
        add_slot,
        media_slot,
        s,
        cx,
    );
    out = out.child(episodes_el);
    out
}

/// The open season's episodes as a grid of episode cards.
#[allow(clippy::too_many_arguments)]
fn episodes_grid(
    data: &ItemData,
    episodes: &Episodes<'_>,
    selected: Option<Position>,
    section: usize,
    content_w: f32,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &super::media_info::MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let pad_el = |inner: El| el().key("item-episodes-band").w_full().child(inner);
    match episodes {
        Episodes::Loaded(list) if !list.is_empty() => {
            let columns = episode_card::columns(content_w).max(1);
            let card_w = episode_card::card_width(content_w, columns);
            let mut col_el = col().key("item-episodes").w_full().gap(0.0);
            for (row_index, chunk) in list.chunks(columns).enumerate() {
                if row_index > 0 {
                    col_el = col_el.child(
                        el().key(format!("item-episode-row-gap-{row_index}"))
                            .h(episode_card::ROW_GAP),
                    );
                }
                let mut row_el = row()
                    .key(format!("item-episode-row-{row_index}"))
                    .w_full()
                    .gap(episode_card::GAP);
                for (column, episode) in chunk.iter().enumerate() {
                    let index = row_index * columns + column;
                    let chosen = selected == Some(Position { section, index });
                    let next = data.up_next.as_ref().is_some_and(|next| next.id == episode.id);
                    let open_episode = episode.clone();
                    let play_episode = episode.clone();
                    let hover_episode = episode.clone();
                    let menu_episode = episode.clone();
                    let menu_shared = shared.clone();
                    let menu_add = add_slot.clone();
                    let menu_media = media_slot.clone();
                    let played_start = crate::item_menu::resume_point(episode);
                    let card_el = episode_card::show(
                        episode_card::EpisodeCard {
                            episode,
                            width: card_w,
                            next,
                            selected: chosen,
                        },
                        move |st: &mut State| {
                            st.nav.push(NavRequest::Push(Route::for_item(&open_episode)));
                        },
                        move |st: &mut State| {
                            st.services_mut().play(
                                &play_episode,
                                crate::playback::PlayOptions {
                                    start: played_start,
                                    ..Default::default()
                                },
                            );
                        },
                        s,
                        cx,
                    );
                    row_el = row_el.child(
                        el().key(format!("item-episode-{index}"))
                            .focusable(false)
                            .on_hover_change(move |st: &mut State, hovered: bool, _tx: &mut rune::Tx| {
                                if hovered {
                                    let route = Route::for_item(&hover_episode);
                                    st.services_mut().prefetch.hover(route);
                                }
                            })
                            .on_secondary_press(move |st: &mut State, press: rune::PointerPress, _tx: &mut rune::Tx| {
                                let anchor = format!("item-episode-{index}");
                                super::open_item_menu_state(
                                    st,
                                    &menu_shared,
                                    &menu_add,
                                    &menu_media,
                                    menu_episode.clone(),
                                    anchor,
                                    tokens,
                                    false,
                                    Vec::new(),
                                    Some((press.x, press.y)),
                                );
                            })
                            .child(card_el),
                    );
                }
                col_el = col_el.child(row_el);
            }
            pad_el(col_el)
        }
        Episodes::Loaded(_) => pad_el(band_note(&tr!("item-no-episodes"), false, s, cx)),
        Episodes::Loading => pad_el(band_note("", true, s, cx)),
        Episodes::Failed(message) => pad_el(band_note(message, false, s, cx)),
    }
}

/// The open season's facts: the year its episodes are from, how many there are and what's left
/// of them, how far through it is and, while `runtime` is set, what they run for together.
pub(super) fn facts<'a>(
    data: &ItemData,
    season: &'a BaseItemDto,
    episodes: &Episodes<'_>,
    with_runtime: bool,
) -> Facts<'a> {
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
            .filter(|episode| crate::widgets::card::progress(episode).is_some())
            .count()
    });
    let to_watch = match answered {
        true if loaded.is_empty() => None,
        true => Some(
            loaded
                .iter()
                .filter(|episode| !is_played(episode) && crate::widgets::card::progress(episode).is_none())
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
            let partial: f32 = loaded.iter().filter_map(crate::widgets::card::progress).sum();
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
        name: &season.name,
        line: parts.join(" \u{b7} "),
        progress,
    }
}
