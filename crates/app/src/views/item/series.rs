//! A show's page on Spotlight, and a season's: the show's hero, a film's in height and in where its
//! words and actions sit, the seasons as one line
//! under it (a poster each, with the open one's facts and actions beside them), and the open
//! season's episodes as a grid across the page.
//!
//! `docs/DESIGN.md`'s *Spotlight*, "A show's page": the hero's 520, the season posters 64 × 96,
//! 20 apart, the open one ringed `brand`, the rule after them and the facts in what's left, and
//! the episodes five across the content width, 24 apart. A season's own page is laid out the same
//! way with that season open: it leads with its series (`ItemData::series_item`).

use egui::{Rect, Ui, pos2};
use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind};

use super::children::band_note;
use super::{Asked, Episodes, Fills, ItemAction, ItemData, OpenSeason, SeasonAction, Slots, spotlight};
use crate::browse::Cursor;
use crate::downloads::Downloads;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{is_played, resume_point};
use crate::nav::Route;
use crate::widgets::hero::{self, Hero};
use crate::widgets::season_line::{Facts, SeasonLine};
use crate::widgets::text::{episode_label, runtime_text};
use crate::widgets::{episode_card, menu};

/// The name's size on a show's hero.
const NAME_SIZE: f32 = 48.;
/// Between the season line and the episode grid.
const GRID_GAP: f32 = 24.;

/// Whether `kind` has Spotlight's show layout: a series or a season.
pub(super) fn heads(kind: BaseItemKind) -> bool {
    matches!(kind, BaseItemKind::Series | BaseItemKind::Season)
}

/// The season line's place among the page's cursor sections: a poster each and its two actions.
pub(super) fn line_len(data: &ItemData) -> usize {
    let seasons = data.seasons().len();
    match seasons {
        0 => 0,
        _ => seasons + 2,
    }
}

/// The show's hero: its backdrop, logo or name, "2016 · 5 seasons · Horror, Fantasy, Drama", the
/// tagline and synopsis, and the actions the page offers — Resume (or Play) of the next episode
/// with what's left of it and when it ends, as a film's, then the frosted round toggles. Returns the hero's rectangle, for the cursor to
/// scroll the actions back into view.
#[allow(clippy::too_many_arguments)]
pub(super) fn hero(
    ui: &mut Ui,
    data: &ItemData,
    actions: &[ItemAction],
    selected: Option<crate::browse::Position>,
    fills: &Fills,
    download: &super::header::DownloadLook,
    images: &mut ImageCache,
    asked: &mut Asked,
) -> Rect {
    let item = &data.item;
    let shown = data.series_item();
    let next = data.up_next.as_ref();
    // A film's hero, to the point: the same height, fade and room for the words, so the actions
    // are where they are on a film's page.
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
    build
        .show(ui, images, |ui| {
            spotlight::action_row(ui, item, actions, selected, fills, download, &look, asked)
        })
        .rect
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
    parts.join(" · ")
}

/// The season line's places and things the page drew under the hero: the season line, then the
/// open season's episodes.
pub(super) struct Body {
    /// The season line, for the cursor to scroll to.
    pub seasons: Rect,
    /// The episode grid, for the cursor to scroll to.
    pub episodes: Rect,
    /// The cursor's card in the grid.
    pub selected: Option<Rect>,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            seasons: Rect::NOTHING,
            episodes: Rect::NOTHING,
            selected: None,
        }
    }
}

/// The season line and the open season's episodes, in the page's padded column.
#[allow(clippy::too_many_arguments)]
pub(super) fn body(
    ui: &mut Ui,
    data: &ItemData,
    open: Option<&OpenSeason>,
    episodes: Episodes<'_>,
    moved: bool,
    slots: Slots,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Body {
    let mut body = Body::default();
    let seasons = data.seasons();
    let Some(open) = open else {
        return body;
    };
    let season = seasons.iter().find(|season| season.id == open.id);
    if !seasons.is_empty() {
        let facts = match season {
            Some(season) => facts(data, season, &episodes, true),
            None => Facts {
                name: &open.name,
                line: String::new(),
                progress: None,
            },
        };
        let selected = cursor
            .selected()
            .filter(|position| position.section == slots.children)
            .map(|position| position.index);
        let shown = SeasonLine {
            seasons,
            open: Some(open.id.as_str()),
            facts,
            selected,
        }
        .show(ui, images);
        body.seasons = shown.rect;
        for (index, response) in shown.posters.iter().enumerate() {
            let season = &seasons[index];
            if let Some(action) = menu::item_menu(response, season, downloads) {
                asked.menu = Some((action, season.clone()));
            }
        }
        if let Some(clicked) = shown.clicked {
            asked.season = Some(clicked.clone());
        }
        if let Some(season) = season.cloned() {
            if shown.shuffle {
                asked.season_action = Some((SeasonAction::Shuffle, season.clone()));
            }
            if shown.mark_watched {
                asked.season_action = Some((SeasonAction::MarkWatched, season));
            }
        }
    }
    if !seasons.is_empty() {
        ui.add_space(GRID_GAP);
    }
    let top = ui.cursor().min;
    let columns = episode_card::columns(ui.available_width());
    let mut selected = None;
    match &episodes {
        Episodes::Loaded(list) if !list.is_empty() => {
            let width = ui.available_width();
            let card_w = episode_card::card_width(width, columns);
            for (row, chunk) in list.chunks(columns).enumerate() {
                if row > 0 {
                    ui.add_space(episode_card::ROW_GAP);
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = episode_card::GAP;
                    for (column, episode) in chunk.iter().enumerate() {
                        let index = row * columns + column;
                        let chosen = cursor.is_selected(slots.episodes, index);
                        let next = data.up_next.as_ref().is_some_and(|next| next.id == episode.id);
                        let card = episode_card::show(
                            ui,
                            images,
                            episode_card::EpisodeCard {
                                episode,
                                width: card_w,
                                next,
                                selected: chosen,
                            },
                        );
                        if chosen {
                            selected = Some(card.card.rect);
                            if moved {
                                card.card.scroll_to_me(None);
                            }
                        }
                        if card.card.hovered() {
                            asked.hovered = Some(Route::for_item(episode));
                        }
                        let played = card.play.as_ref().is_some_and(egui::Response::clicked);
                        if played {
                            asked.menu = Some((
                                menu::MenuAction::Play {
                                    start: resume_point(episode),
                                },
                                episode.clone(),
                            ));
                        } else if card.card.clicked() {
                            asked.open = Some(Route::for_item(episode));
                        }
                        if let Some(action) = menu::item_menu(&card.card, episode, downloads) {
                            asked.menu = Some((action, episode.clone()));
                        }
                    }
                });
            }
        }
        Episodes::Loaded(_) => {
            band_note(ui, &tr!("item-no-episodes"), false);
        }
        Episodes::Loading => {
            band_note(ui, "", true);
        }
        Episodes::Failed(message) => {
            band_note(ui, message, false);
        }
    }
    let bottom = ui.cursor().min.y.max(top.y);
    body.episodes = Rect::from_min_max(pos2(ui.max_rect().left(), top.y), pos2(ui.max_rect().right(), bottom));
    body.selected = selected;
    body
}

/// The open season's facts: the year its episodes are from, how many there are and what's left
/// of them, how far through it is and, while `runtime` is set, what they run for together.
pub(super) fn facts<'a>(
    data: &ItemData,
    season: &'a BaseItemDto,
    episodes: &Episodes<'_>,
    with_runtime: bool,
) -> Facts<'a> {
    // Whether the season's episodes came back at all: an empty answer is the season's answer
    // (it has none), not a reason to fall back to the season DTO's counts, which can be stale.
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
        // A season with no episodes says "0 episodes" and nothing else: nothing was watched, and
        // there is nothing left to watch.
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
        line: parts.join(" · "),
        progress,
    }
}
