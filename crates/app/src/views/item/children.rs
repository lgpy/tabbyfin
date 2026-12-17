//! What's under an item on its page: a series' seasons, a collection's items, a season's
//! episodes and a playlist's entries, and the open season's episodes under a series' seasons.
//!
//! A series' seasons are inset rows (`media_row::season`) in as many columns as fit; the season
//! chosen lists its episodes under them, as a season's own page lists them: one compact inset
//! `MediaRow` each, with its Watched toggle, in as many columns as fit (`media_row::
//! episode_columns`), so a long season isn't a long scroll. A playlist keeps full rows, one per
//! line, which also move and remove their entry,
//! their handles showing on the row under the pointer or the cursor. A collection keeps its
//! poster cards.

use egui::{Layout, Rect, Ui, pos2, vec2};
use jellyfin::models::{BaseItemDto, BaseItemKind};

use super::{
    Asked, BIG_CARD_GAP, BIG_CARD_SCALE, EntryAction, ItemData, OpenSeason, PlayFromHere, SECTION_GAP,
    SPOTLIGHT_POSTER_GAP, SPOTLIGHT_POSTER_SCALE,
};
use crate::browse::Cursor;
use crate::downloads::Downloads;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::is_played;
use crate::nav::Route;
use crate::widgets::list_row::{Handle, Handles};
use crate::widgets::media_row::{self, MediaRow};
use crate::widgets::text::{
    LANDSCAPE_H, Load, POSTER_W, card_text, episode_label, is_placeholder_episode_name, landscape_image, poster_image,
    runtime_text,
};
use crate::widgets::{card, label, menu, state};
use crate::{motion, theme};

/// Between a list's heading and its first row.
pub(super) const HEADING_GAP: f32 = 12.;

/// The heading over the item's children: a series' seasons, a collection's items, a season's
/// episodes or a playlist's entries. Nothing when there are none.
pub(super) fn children_heading(data: &ItemData) -> Option<String> {
    if data.children_total() == 0 {
        return None;
    }
    Some(match data.item.kind {
        BaseItemKind::Series => tr!("item-seasons"),
        BaseItemKind::BoxSet => tr!("item-in-this-collection"),
        BaseItemKind::Playlist => tr!("item-playlist"),
        _ => tr!("item-episodes"),
    })
}

/// A list's heading, the shelves' size and weight.
pub(super) fn heading(ui: &mut Ui, title: &str) -> Rect {
    ui.label(label::heading(ui, title)).rect
}

/// How many children a row of `available` points holds: a series' season rows, or a
/// collection's poster cards at [`BIG_CARD_SCALE`] ([`SPOTLIGHT_POSTER_SCALE`] on Spotlight's
/// pages), [`BIG_CARD_GAP`] apart ([`SPOTLIGHT_POSTER_GAP`]).
pub(super) fn grid_columns(kind: BaseItemKind, available: f32, compact: bool) -> usize {
    if kind == BaseItemKind::Series {
        return media_row::season_columns(available);
    }
    let (scale, gap) = match compact {
        true => (BIG_CARD_SCALE, BIG_CARD_GAP),
        false => (SPOTLIGHT_POSTER_SCALE, SPOTLIGHT_POSTER_GAP),
    };
    let card = POSTER_W * scale;
    (((available + gap) / (card + gap)).floor() as usize).max(1)
}

/// `rect` with `gap` points added above it, for a scroll that leaves the section's gap.
pub(super) fn with_gap_above(rect: Rect, gap: f32) -> Rect {
    Rect::from_min_max(pos2(rect.left(), rect.top() - gap), rect.max)
}

/// What a season the keyboard just opened scrolls to: the union of the season's row and the
/// top of its episodes (their heading and first row), so the least scroll shows which season
/// opened and where its episodes start (`None` rather than `TOP`, as the children's heading is
/// revealed). A window too short to hold both shows the episodes' top alone, with the section's
/// gap above it, as a move onto them does.
pub(super) fn band_reveal(row: Option<Rect>, band: Rect, visible: f32) -> Rect {
    match row.map(|row| row.union(band)) {
        Some(union) if union.height() <= visible => union,
        _ => with_gap_above(band, SECTION_GAP),
    }
}

/// A series' seasons as inset rows in rows of `columns`, the open one marked. A row opens or
/// closes its episodes under the seasons; right-clicking one gives the item menu.
/// Returns the row holding the cursor, for the page to scroll into view with its heading.
#[allow(clippy::too_many_arguments)]
pub(super) fn seasons(
    ui: &mut Ui,
    data: &ItemData,
    columns: usize,
    open: Option<&str>,
    section: usize,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Option<Rect> {
    let columns = columns.max(1);
    let gap = media_row::GAP;
    let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
    let mut selected_rect = None;
    for (row, children) in data.children.chunks(columns).enumerate() {
        if row > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (column, season) in children.iter().enumerate() {
                let index = row * columns + column;
                let selected = cursor.is_selected(section, index);
                let response = media_row::season(
                    ui,
                    images,
                    season,
                    poster_image(season),
                    &season_line(season),
                    width,
                    open == Some(season.id.as_str()),
                    selected,
                );
                if selected {
                    selected_rect = Some(response.rect);
                }
                if response.clicked() {
                    asked.season = Some(season.clone());
                }
                if let Some(action) = menu::item_menu(&response, season, downloads) {
                    asked.menu = Some((action, season.clone()));
                }
            }
        });
    }
    selected_rect
}

/// The line under a season's name: how many episodes it has and how many are left to watch.
fn season_line(season: &BaseItemDto) -> String {
    let mut parts = Vec::new();
    if let Some(count) = season.child_count.filter(|&count| count > 0) {
        parts.push(tr!("item-episode-count", count = (count as usize)));
    }
    match season.user_data.as_ref().and_then(|data| data.unplayed_item_count) {
        Some(0) => parts.push(tr!("item-watched")),
        Some(left) => parts.push(tr!("item-to-watch", count = (left as usize))),
        None => {}
    }
    parts.join(" · ")
}

/// A collection's items as poster cards in rows of `columns`, opening their pages, with the
/// item menu. Unloaded slots hold a placeholder until their page arrives. Returns the row
/// holding the cursor, for the page to scroll into view with its heading.
#[allow(clippy::too_many_arguments)]
pub(super) fn posters(
    ui: &mut Ui,
    data: &ItemData,
    columns: usize,
    section: usize,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Option<Rect> {
    let columns = columns.max(1);
    let (scale, gap) = match crate::layout::compact(ui.ctx()) {
        true => (BIG_CARD_SCALE, BIG_CARD_GAP),
        false => (SPOTLIGHT_POSTER_SCALE, SPOTLIGHT_POSTER_GAP),
    };
    let total = data.children_total();
    let selected_row = cursor
        .selected()
        .filter(|position| position.section == section)
        .map(|position| position.index / columns);
    let mut row_rect = None;
    for row in 0..total.div_ceil(columns) {
        if row > 0 {
            ui.add_space(gap);
        }
        let start = row * columns;
        let end = (start + columns).min(total);
        let drawn = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for index in start..end {
                let selected = cursor.is_selected(section, index);
                let Some(child) = data.child_at(index) else {
                    card::placeholder_scaled(ui, scale);
                    continue;
                };
                let response = card::poster_scaled(ui, images, child, scale, selected);
                if response.hovered() {
                    asked.hovered = Some(Route::for_item(child));
                }
                if response.clicked() {
                    asked.open = Some(Route::for_item(child));
                }
                if let Some(action) = menu::item_menu(&response, child, downloads) {
                    asked.menu = Some((action, child.clone()));
                }
            }
        });
        if ui.is_rect_visible(drawn.response.rect) {
            asked.see_children_rows(start, end);
        }
        if selected_row == Some(row) {
            row_rect = Some(drawn.response.rect);
        }
    }
    row_rect
}

/// `items` as inset rows, the cursor's `section`: a season's episodes as compact rows in rows of
/// `columns`, or a playlist's entries as full rows one per line, with their handles. A click (or
/// Enter) opens the item; the toggle and the handles don't. Returns the rows of the
/// first item and of the cursor's, for the page to scroll into view.
#[allow(clippy::too_many_arguments)]
pub(super) fn rows(
    ui: &mut Ui,
    items: &[BaseItemDto],
    section: usize,
    playlist: bool,
    columns: usize,
    stagger: Option<f64>,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Rows {
    let columns = if playlist { 1 } else { columns.max(1) };
    // A phone's rows have no fill, so they sit further apart.
    let phone = !playlist && crate::layout::compact(ui.ctx());
    let gap = if phone { media_row::PHONE_GAP } else { media_row::GAP };
    let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
    let mut drawn = Rows::default();
    let now = ui.input(|input| input.time);
    let mut fading = false;
    for (line, chunk) in items.chunks(columns).enumerate() {
        if line > 0 {
            ui.add_space(gap);
        }
        let alpha = stagger.map_or(1., |started| {
            motion::progress(started, now, motion::row_delay(line), motion::ENTER)
        });
        fading |= alpha < 1.;
        motion::faded(ui, alpha, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (column, item) in chunk.iter().enumerate() {
                    let index = line * columns + column;
                    ui.allocate_ui(vec2(width, 0.), |ui| {
                        ui.set_width(width);
                        row(
                            ui,
                            index,
                            items.len(),
                            item,
                            PlayFromHere::Entries(items[index..].to_vec()),
                            section,
                            playlist,
                            cursor,
                            images,
                            downloads,
                            asked,
                            &mut drawn,
                        );
                    });
                }
            });
        });
    }
    if fading {
        ui.ctx().request_repaint();
    }
    drawn
}

/// A playlist's entries as full rows, one per line, with a quiet placeholder for an entry
/// whose page hasn't loaded yet. Returns the rows of the first entry and the cursor's.
#[allow(clippy::too_many_arguments)]
pub(super) fn playlist_rows(
    ui: &mut Ui,
    data: &ItemData,
    section: usize,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Rows {
    let total = data.children_total();
    let gap = media_row::GAP;
    let width = ui.available_width();
    let mut drawn = Rows::default();
    for index in 0..total {
        if index > 0 {
            ui.add_space(gap);
        }
        let selected = cursor.is_selected(section, index);
        let Some(item) = data.child_at(index) else {
            let line = ui.horizontal_top(|ui| {
                ui.allocate_ui(vec2(width, 0.), |ui| {
                    ui.set_width(width);
                    let tokens = theme::tokens_of(ui);
                    let (rect, _) = ui.allocate_exact_size(vec2(width, media_row::ENTRY_H), egui::Sense::hover());
                    ui.painter()
                        .rect_filled(rect, tokens.radius_control, tokens.inset_hover);
                    if index == 0 {
                        drawn.first = Some(rect);
                    }
                    if selected {
                        drawn.selected = Some(rect);
                    }
                });
            });
            if ui.is_rect_visible(line.response.rect) {
                asked.see_children_rows(index, index + 1);
            }
            continue;
        };
        let from_here = match data.children_paged.as_ref() {
            Some(paged) if !paged.missing_after(index) => PlayFromHere::Entries(
                paged.slots[index.min(paged.slots.len())..]
                    .iter()
                    .flatten()
                    .cloned()
                    .collect(),
            ),
            Some(_) => PlayFromHere::Rest { from: index },
            None => PlayFromHere::Entries(
                data.children
                    .get(index..)
                    .map(|entries| entries.to_vec())
                    .unwrap_or_default(),
            ),
        };
        let line = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui(vec2(width, 0.), |ui| {
                ui.set_width(width);
                row(
                    ui, index, total, item, from_here, section, true, cursor, images, downloads, asked, &mut drawn,
                );
            });
        });
        if ui.is_rect_visible(line.response.rect) {
            asked.see_children_rows(index, index + 1);
        }
    }
    drawn
}

/// One of [`rows`]' rows, `item` at `index` in a list of `len`.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    index: usize,
    len: usize,
    item: &BaseItemDto,
    from_here: PlayFromHere,
    section: usize,
    playlist: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
    drawn: &mut Rows,
) {
    let selected = cursor.is_selected(section, index);
    let phone = !playlist && crate::layout::compact(ui.ctx());
    // Spotlight's playlist entry: its place, poster, name, runtime and handles, rather than the
    // full row's picture and synopsis. A phone keeps its rows as they are.
    if playlist && !crate::layout::compact(ui.ctx()) {
        let moves = Handles {
            up: index > 0,
            down: index + 1 < len,
        };
        let response = media_row::entry(ui, images, item, index + 1, &entry_detail(item), Some(moves), selected);
        if index == 0 {
            drawn.first = Some(response.row.rect);
        }
        if selected {
            drawn.selected = Some(response.row.rect);
        }
        if response.row.hovered() {
            asked.hovered = Some(Route::for_item(item));
        }
        if let Some(handle) = response.handle {
            let action = match handle {
                Handle::Up => EntryAction::Up,
                Handle::Down => EntryAction::Down,
                Handle::Remove => EntryAction::Remove,
            };
            asked.entry = Some((index, action));
        } else if response.watched.clicked() {
            asked.played = Some((item.id.clone(), !is_played(item)));
        } else if response.row.clicked() {
            asked.open = Some(Route::for_item(item));
        }
        if let Some(action) = menu::item_menu_in(&response.row, item, downloads, true) {
            if matches!(action, menu::MenuAction::PlayFromHere) {
                asked.play_from_here = Some(from_here.clone());
            } else {
                asked.menu = Some((action, item.clone()));
            }
        }
        return;
    }
    let (heading, detail) = if phone { phone_row_text(item) } else { row_text(item) };
    // An unwatched episode's summary waits behind spoiler protection, as its picture does.
    let overview = item
        .overview
        .as_deref()
        .filter(|_| !crate::spoilers::hides(ui.ctx(), item));
    let mut row = MediaRow::new(item, landscape_image(item), &heading, &detail)
        .overview(overview)
        .played(is_played(item))
        .highlighted(selected)
        .compact(!playlist)
        .phone(phone);
    if playlist {
        row = row.handles(Handles {
            up: index > 0,
            down: index + 1 < len,
        });
    }
    let response = row.show(ui, images);
    if index == 0 {
        drawn.first = Some(response.row.rect);
    }
    if selected {
        drawn.selected = Some(response.row.rect);
    }
    if response.row.hovered() {
        asked.hovered = Some(Route::for_item(item));
    }
    if let Some(handle) = response.handle {
        let action = match handle {
            Handle::Up => EntryAction::Up,
            Handle::Down => EntryAction::Down,
            Handle::Remove => EntryAction::Remove,
        };
        asked.entry = Some((index, action));
    } else if response.watched.clicked() {
        asked.played = Some((item.id.clone(), !is_played(item)));
    } else if response.row.clicked() {
        asked.open = Some(Route::for_item(item));
    }
    if let Some(action) = menu::item_menu_in(&response.row, item, downloads, true) {
        if matches!(action, menu::MenuAction::PlayFromHere) {
            asked.play_from_here = Some(from_here.clone());
        } else {
            asked.menu = Some((action, item.clone()));
        }
    }
}

/// Where [`rows`] drew the first row and the cursor's.
#[derive(Default)]
pub(super) struct Rows {
    pub first: Option<Rect>,
    pub selected: Option<Rect>,
}

/// A row's heading and the line under it: episodes read "S1:E2 · Name" over their runtime (just
/// "S1:E3" when Jellyfin only named it "Episode 3"); a movie in a playlist its name over its
/// year and runtime.
fn row_text(item: &BaseItemDto) -> (String, String) {
    let (name, episode_line) = card_text(item);
    let is_episode = item.kind == BaseItemKind::Episode;
    let label = episode_label(item);
    let heading = match is_episode {
        true if is_placeholder_episode_name(&item.name) && !label.is_empty() => label,
        true => episode_line,
        false => name,
    };
    let detail = [
        item.production_year
            .filter(|_| !is_episode)
            .map(|year| year.to_string()),
        item.run_time_ticks.map(runtime_text),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");
    (heading, detail)
}

/// A phone row's heading and detail: an episode's number and name ("2. The Long Tide", or just
/// "Episode 3" when Jellyfin only numbered it) over its runtime, as the season around it already
/// says which season it is.
fn phone_row_text(item: &BaseItemDto) -> (String, String) {
    if item.kind != BaseItemKind::Episode {
        return row_text(item);
    }
    let heading = match item.index_number {
        Some(number) if !is_placeholder_episode_name(&item.name) => format!("{number}. {}", item.name),
        _ => item.name.clone(),
    };
    (heading, item.run_time_ticks.map(runtime_text).unwrap_or_default())
}

/// A playlist entry's line under its name: its year and its genres (`2013 · Drama, Romance`),
/// or its episode label for an episode.
fn entry_detail(item: &BaseItemDto) -> String {
    let mut parts = Vec::new();
    if item.kind == BaseItemKind::Episode {
        let label = episode_label(item);
        if !label.is_empty() {
            parts.push(label);
        }
    } else if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    let genres = item.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
    if !genres.is_empty() {
        parts.push(genres);
    }
    parts.join(" · ")
}

/// Where the open season's episodes went: their top (the heading and the first row, which
/// opening a season scrolls to) and the cursor's row.
pub(super) struct Band {
    pub top: Rect,
    pub selected: Option<Rect>,
}

/// The open season's episodes under the seasons: the season's name, then its episodes as rows
/// in rows of `columns`,
/// the mascot while they load or a line when there are none.
#[allow(clippy::too_many_arguments)]
pub(super) fn episodes_band(
    ui: &mut Ui,
    open: &OpenSeason,
    columns: usize,
    section: usize,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Band {
    let top = ui.cursor().min;
    let ctx = ui.ctx().clone();
    // The season's name fades in as it opens (another season opening in its place included),
    // then what's under it, its rows one line after another as they arrive.
    let animations = theme::animations(&ctx);
    let now = ctx.input(|input| input.time);
    let opened = motion::appear(&ctx, ("season-band", open.id.as_str()));
    let name_alpha = if animations {
        motion::progress(opened, now, 0., motion::FADE)
    } else {
        1.
    };
    motion::faded(ui, name_alpha, |ui| heading(ui, &open.name));
    ui.add_space(HEADING_GAP);
    let (first, selected) = match &open.episodes {
        Load::Loaded(episodes) if !episodes.is_empty() => {
            let stagger = animations.then(|| motion::appear(&ctx, ("season-rows", open.id.as_str())));
            let drawn = rows(
                ui, episodes, section, false, columns, stagger, cursor, images, downloads, asked,
            );
            (drawn.first, drawn.selected)
        }
        Load::Loaded(_) => (Some(band_note(ui, &tr!("item-no-episodes"), false)), None),
        Load::Loading => (Some(band_note(ui, "", true)), None),
        Load::Failed(message) => (Some(band_note(ui, message, false)), None),
    };
    if name_alpha < 1. {
        ctx.request_repaint();
    }
    let right = ui.max_rect().right();
    let first_bottom = first.map_or(ui.cursor().min.y, |first| first.bottom());
    Band {
        top: Rect::from_min_max(top, pos2(right, first_bottom)),
        selected,
    }
}

/// A note where the episodes go, at least a row's height: the page's loader (the mascot in its
/// glow) while they load, or a message (`widgets::state`).
pub(super) fn band_note(ui: &mut Ui, message: &str, loading: bool) -> Rect {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), LANDSCAPE_H),
        Layout::top_down(egui::Align::Center),
        |ui| {
            ui.set_min_height(LANDSCAPE_H);
            if loading {
                state::spinner(ui);
            } else {
                state::message(ui, message);
            }
        },
    )
    .response
    .rect
}
