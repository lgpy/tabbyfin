//! What's under an item on its page, outside a show's own layout: a collection's items, a
//! playlist's entries, and the open season's episodes under a collection's season child.
//!
//! A playlist keeps full rows, one per line, which also move and remove their entry, their
//! handles showing on the row the cursor is on. A collection keeps its poster cards. A season's
//! episodes (a season page's own are its show body, in `series.rs`) are compact inset
//! `MediaRow`s in as many columns as fit.

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{Cx, El, col, el, row};

use super::media_info::MediaInfoSlot;
use super::{ItemData, SharedRef};
use crate::app::State;
use crate::browse::Position;
use crate::i18n::tr;
use crate::item_menu::is_played;
use crate::nav::{NavRequest, Route};
use crate::theme::text as text_style;
use crate::views::dialogs::AddToPlaylistSlot;
use crate::widgets::list_row::{self, Handles};
use crate::widgets::media_row::{self, MediaRow};
use crate::widgets::state;
use crate::widgets::text::{
    LANDSCAPE_H, card_text, episode_label, is_placeholder_episode_name, landscape_image, runtime_text,
};

/// Between a list's heading and its first row.
pub(super) const HEADING_GAP: f32 = 12.;
/// Cast & crew, "More like this" and the seasons: larger cards on a phone, like Home's.
pub(super) const BIG_CARD_SCALE: f32 = 1.2;
pub(super) const BIG_CARD_GAP: f32 = 24.;

/// The heading over the item's children: a series' seasons, a collection's items, a season's
/// episodes or a playlist's entries. Nothing when there are none.
pub(super) fn children_heading(data: &ItemData) -> Option<String> {
    if data.children.is_empty() {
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
pub(super) fn heading_el(title: &str, s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    text_style_text(title.to_owned(), scale, tokens.ink)
}

fn text_style_text(line: String, scale: f32, colour: rune::Color) -> El {
    rune::text(line).font(text_style::style("xl", scale)).color(colour)
}

/// How many children a row of `available` points holds: a series' season rows, or a
/// collection's poster cards at [`BIG_CARD_SCALE`] ([`super::spotlight::SPOTLIGHT_POSTER_SCALE`]
/// on Spotlight's pages), [`BIG_CARD_GAP`] apart ([`super::spotlight::SPOTLIGHT_POSTER_GAP`]).
pub(super) fn grid_columns(kind: BaseItemKind, available: f32, compact: bool) -> usize {
    if kind == BaseItemKind::Series {
        return media_row::season_columns(available);
    }
    let (scale, gap) = match compact {
        true => (BIG_CARD_SCALE, BIG_CARD_GAP),
        false => (
            super::spotlight::SPOTLIGHT_POSTER_SCALE,
            super::spotlight::SPOTLIGHT_POSTER_GAP,
        ),
    };
    let card = crate::widgets::text::POSTER_W * scale;
    (((available + gap) / (card + gap)).floor() as usize).max(1)
}

/// A note where episodes go, at least a row's height: the page's loader while they load, or a
/// message (`widgets::state`).
pub(super) fn band_note(message: &str, loading: bool, s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let animated = s.animations(cx);
    el().key("band-note")
        .w_full()
        .h(LANDSCAPE_H)
        .center()
        .child(if loading {
            state::spinner(&tokens, scale, animated)
        } else {
            state::message(message, &tokens, scale)
        })
}

/// A row's heading and the line under it: episodes read "S1:E2 . Name" over their runtime (just
/// "S1:E3" when Jellyfin only numbered it "Episode 3"); a movie in a playlist its name over its
/// year and runtime. (With middots.)
pub(super) fn row_text(item: &BaseItemDto) -> (String, String) {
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
    .join(" \u{b7} ");
    (heading, detail)
}

/// A phone row's heading and detail: an episode's number and name ("2. The Long Tide", or just
/// "Episode 3" when Jellyfin only numbered it) over its runtime, as the season around it already
/// says which season it is.
pub(super) fn phone_row_text(item: &BaseItemDto) -> (String, String) {
    if item.kind != BaseItemKind::Episode {
        return row_text(item);
    }
    let heading = match item.index_number {
        Some(number) if !is_placeholder_episode_name(&item.name) => format!("{number}. {}", item.name),
        _ => item.name.clone(),
    };
    (heading, item.run_time_ticks.map(runtime_text).unwrap_or_default())
}

/// A playlist entry's line under its name: its year and its genres, or its episode label for an
/// episode.
pub(super) fn entry_detail(item: &BaseItemDto) -> String {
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
    parts.join(" \u{b7} ")
}

/// A collection's items as poster cards in rows of `columns`, opening their pages, with the
/// item menu.
#[allow(clippy::too_many_arguments)]
pub(super) fn posters(
    data: &ItemData,
    columns: usize,
    section: usize,
    selected: Option<Position>,
    compact: bool,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let columns = columns.max(1);
    let (scale, gap) = match compact {
        true => (BIG_CARD_SCALE, BIG_CARD_GAP),
        false => (
            super::spotlight::SPOTLIGHT_POSTER_SCALE,
            super::spotlight::SPOTLIGHT_POSTER_GAP,
        ),
    };
    let mut out = col().key("item-children-posters").w_full().gap(0.0);
    for (row_index, chunk) in data.children.chunks(columns).enumerate() {
        if row_index > 0 {
            out = out.child(el().key(format!("item-posters-gap-{row_index}")).h(gap));
        }
        let mut row_el = row().key(format!("item-posters-row-{row_index}")).w_full().gap(gap);
        for (column, child) in chunk.iter().enumerate() {
            let index = row_index * columns + column;
            let is_selected = selected == Some(Position { section, index });
            let open_item = child.clone();
            let hover_item = child.clone();
            let menu_item = child.clone();
            let menu_shared = shared.clone();
            let menu_add = add_slot.clone();
            let menu_media = media_slot.clone();
            let card_el = crate::widgets::card::poster(child, scale, is_selected, false, s, cx);
            row_el = row_el.child(
                el().key(format!("item-child-{index}"))
                    .focusable(false)
                    .on_press(move |st: &mut State| {
                        st.nav.push(NavRequest::Push(Route::for_item(&open_item)));
                    })
                    .on_hover_change(move |st: &mut State, hovered: bool, _tx: &mut rune::Tx| {
                        if hovered {
                            let route = Route::for_item(&hover_item);
                            st.services_mut().prefetch.hover(route);
                        }
                    })
                    .on_secondary_press(move |st: &mut State, press: rune::PointerPress, _tx: &mut rune::Tx| {
                        let anchor = format!("item-child-{index}");
                        super::open_item_menu_state(
                            st,
                            &menu_shared,
                            &menu_add,
                            &menu_media,
                            menu_item.clone(),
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
        out = out.child(row_el);
    }
    out
}

/// `items` as inset rows: a season's episodes as compact rows in rows of `columns`, or a
/// playlist's entries as full rows one per line, with their handles while the cursor is on a
/// row. A press (or Enter) opens the item; the Watched toggle and the handles don't. Rows are
/// keyed `{key_prefix}-{index}` for the cursor's reveal.
#[allow(clippy::too_many_arguments)]
pub(super) fn rows(
    items: &[BaseItemDto],
    section: usize,
    playlist: bool,
    columns: usize,
    phone: bool,
    key_prefix: &str,
    selected: Option<Position>,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    item_id: &str,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let columns = if playlist { 1 } else { columns.max(1) };
    let gap = if phone && !playlist {
        media_row::PHONE_GAP
    } else {
        media_row::GAP
    };
    let mut out = col().key("item-rows").w_full().gap(0.0);
    for (line, chunk) in items.chunks(columns).enumerate() {
        if line > 0 {
            out = out.child(el().key(format!("item-rows-gap-{line}")).h(gap));
        }
        let mut row_line = row().key(format!("item-rows-line-{line}")).w_full().gap(gap);
        for (column, item) in chunk.iter().enumerate() {
            let index = line * columns + column;
            let is_selected = selected == Some(Position { section, index });
            row_line = row_line.child(row_el(
                items,
                index,
                item,
                is_selected,
                playlist,
                phone,
                key_prefix,
                shared,
                add_slot,
                media_slot,
                item_id,
                &tokens,
                scale,
                s,
                cx,
            ));
        }
        out = out.child(row_line);
    }
    out
}

/// One of [`rows`]' rows.
#[allow(clippy::too_many_arguments)]
fn row_el(
    items: &[BaseItemDto],
    index: usize,
    item: &BaseItemDto,
    selected: bool,
    playlist: bool,
    phone: bool,
    key_prefix: &str,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    item_id: &str,
    tokens: &crate::theme::Tokens,
    scale: f32,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let len = items.len();
    let tokens_value = *tokens;
    let open_item = item.clone();
    let hover_item = item.clone();
    let menu_item = item.clone();
    let watched_id = item.id.clone();
    let watched_to = !is_played(item);
    let menu_shared = shared.clone();
    let menu_add = add_slot.clone();
    let menu_media = media_slot.clone();
    let from_here: Vec<BaseItemDto> = if playlist { items[index..].to_vec() } else { Vec::new() };
    let anchor = format!("{key_prefix}-{index}");
    let press_shared = shared.clone();
    let watched_shared = shared.clone();
    let inner: El = if playlist && !phone {
        // Spotlight's playlist entry: its place, poster, name, runtime and Watched toggle,
        // with its handles in the room they take while the row is active.
        let entry_el = media_row::entry(
            item,
            index + 1,
            &entry_detail(item),
            selected,
            move |st: &mut State| {
                st.nav.push(NavRequest::Push(Route::for_item(&open_item)));
            },
            move |st: &mut State| {
                super::mark_item_state(
                    st,
                    &watched_shared,
                    watched_id.clone(),
                    crate::item_menu::Mark::Played(watched_to),
                );
            },
            s,
            cx,
        );
        entry_with_handles(entry_el, playlist, selected, index, len, shared, item_id, tokens, scale)
    } else {
        let (heading, detail) = if phone { phone_row_text(item) } else { row_text(item) };
        let overview = item.overview.as_deref().filter(|_| !s.services().hides_spoiler(item));
        let row = MediaRow::new(item, landscape_image(item), &heading, &detail)
            .overview(overview)
            .played(is_played(item))
            .highlighted(selected)
            .compact(!playlist)
            .phone(phone);
        let row_built = row.build(
            move |st: &mut State| {
                st.nav.push(NavRequest::Push(Route::for_item(&open_item)));
            },
            move |st: &mut State| {
                super::mark_item_state(
                    st,
                    &watched_shared,
                    watched_id.clone(),
                    crate::item_menu::Mark::Played(watched_to),
                );
            },
            s,
            cx,
        );
        entry_with_handles(
            row_built, playlist, selected, index, len, shared, item_id, tokens, scale,
        )
    };
    let _ = press_shared;
    el().key(anchor.clone())
        .w_full()
        .grow(1.0)
        .focusable(false)
        .on_hover_change(move |st: &mut State, hovered: bool, _tx: &mut rune::Tx| {
            if hovered {
                let route = Route::for_item(&hover_item);
                st.services_mut().prefetch.hover(route);
            }
        })
        .on_secondary_press(move |st: &mut State, press: rune::PointerPress, _tx: &mut rune::Tx| {
            super::open_item_menu_state(
                st,
                &menu_shared,
                &menu_add,
                &menu_media,
                menu_item.clone(),
                anchor.clone(),
                tokens_value,
                playlist,
                from_here.clone(),
                Some((press.x, press.y)),
            );
        })
        .child(inner)
}

/// A playlist row with its handles in their room while the row is active (the cursor is on
/// it); otherwise the row alone.
#[allow(clippy::too_many_arguments)]
fn entry_with_handles(
    row_el: El,
    playlist: bool,
    selected: bool,
    index: usize,
    len: usize,
    shared: &SharedRef,
    item_id: &str,
    tokens: &crate::theme::Tokens,
    scale: f32,
) -> El {
    if !playlist || !selected {
        return row_el;
    }
    let moves = Handles {
        up: index > 0,
        down: index + 1 < len,
    };
    let handle_shared = shared.clone();
    let page_id = item_id.to_owned();
    row()
        .key("playlist-entry-handles")
        .w_full()
        .gap(8.)
        .center_y()
        .child(el().key("playlist-entry-grow").grow(1.0).shrink().child(row_el))
        .child(list_row::handles(
            moves,
            &tr!("widget-remove-from-playlist"),
            tokens,
            scale,
            move |st: &mut State, handle| {
                let action = match handle {
                    list_row::Handle::Up => super::EntryAction::Up,
                    list_row::Handle::Down => super::EntryAction::Down,
                    list_row::Handle::Remove => super::EntryAction::Remove,
                };
                super::edit_entry_state(st, &handle_shared, &page_id, index, action);
            },
        ))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn episodes_band(
    open_name: &str,
    open_id: &str,
    episodes: &super::Episodes<'_>,
    columns: usize,
    section: usize,
    phone: bool,
    selected: Option<Position>,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    item_id: &str,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let mut out = col()
        .key("item-episodes-band")
        .w_full()
        .gap(0.0)
        .child(heading_el(open_name, s, cx));
    let _ = open_id;
    out = out.child(el().key("item-band-gap").h(HEADING_GAP));
    match episodes {
        super::Episodes::Loaded(list) if !list.is_empty() => {
            out = out.child(rows(
                list,
                section,
                false,
                columns,
                phone,
                "item-episode",
                selected,
                shared,
                add_slot,
                media_slot,
                item_id,
                s,
                cx,
            ));
        }
        super::Episodes::Loaded(_) => {
            out = out.child(band_note(&tr!("item-no-episodes"), false, s, cx));
        }
        super::Episodes::Loading => {
            out = out.child(band_note("", true, s, cx));
        }
        super::Episodes::Failed(message) => {
            out = out.child(band_note(message, false, s, cx));
        }
    }
    out
}
