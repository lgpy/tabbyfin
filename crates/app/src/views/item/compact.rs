//! The item page on a phone in portrait (`layout::Size::Compact`): Spotlight's top, in the
//! phone's own frame.
//!
//! A film's or an episode's page leads with the item's backdrop in a 300-point band, its logo or
//! name and meta line under it and two actions only: Resume (or Play) across the page, its left
//! part darker as far as it has been watched and with what's left and when it ends at its right,
//! and More as a frosted round button beside it. Under that, on the page, the tagline, the
//! synopsis (four lines, then More), the chapters, the cast, More like this and the extras.
//!
//! A show's page is the same top for its series, then its seasons as a shelf of posters, the open
//! season's name and facts and its episodes as one sideways shelf of stills.
//!
//! More opens a bottom sheet (`widgets::sheet`): every action the page doesn't show as a button,
//! in three groups (playing it, keeping track of it, the file) with a hairline between them, and a
//! group of versions when the item has more than one.

use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};
use rune::{Cx, El, col, el, row, text};

use super::children::band_note;
use super::header::{self, DownloadLook};
use super::media_info::MediaInfoSlot;
use super::series;
use super::spotlight;
use super::{ACTIONS, Episodes, ItemAction, ItemData, OpenSeason, Shared, SharedRef};
use crate::app::State;
use crate::browse::Position;
use crate::downloads;
use crate::i18n::tr;
use crate::item_menu::{is_favorite, is_played};
use crate::nav::{NavRequest, Route};
use crate::theme::text as text_style;
use crate::views::dialogs::AddToPlaylistSlot;
use crate::widgets::episode_card;
use crate::widgets::hero::{self, Hero, PHONE_BAND_H, PHONE_NAME};
use crate::widgets::image;
use crate::widgets::sheet;
use crate::widgets::text::{episode_label, runtime_text};
use crate::widgets::{label, shelf};

/// A phone item page's words start this far above the band's bottom.
const WORDS_OVERLAP: f32 = 70.;
/// Resume across the page less this much: the More button's 44 and the gap before it.
const ACTION_LESS: f32 = 58.;
/// The More sheet's padding, and its rows' height and icon.
const SHEET_PAD: f32 = 24.;
const SHEET_ROW_H: f32 = 54.;
const SHEET_ROW_ICON: f32 = 22.;
/// A show page's season posters: 64 x 96, 12 apart.
const SEASON_W: f32 = 64.;
const SEASON_H: f32 = 96.;
const SEASON_GAP: f32 = 12.;
const SEASON_NAME_GAP: f32 = 8.;
/// Its episodes: stills 280 wide, 14 apart.
const EPISODE_W: f32 = 280.;
const EPISODE_GAP: f32 = 14.;
/// How many lines of a film's synopsis a phone shows until *More* opens the rest.
const COMPACT_OVERVIEW_ROWS: usize = 4;
/// How many lines of a show's synopsis the page shows until More.
const SHOW_OVERVIEW_ROWS: usize = 3;
/// The glyphs of the sheet's rows (Material Symbols).
const GLYPH_PLAYLIST_ADD: &str = "\u{e03b}";
const GLYPH_SUBTITLES: &str = "\u{e048}";
const GLYPH_SYNC: &str = "\u{e627}";
const GLYPH_INFO: &str = "\u{e88e}";
const GLYPH_EDIT: &str = "\u{e3c9}";
const GLYPH_DELETE: &str = "\u{e92e}";
const GLYPH_LAYERS: &str = "\u{e53f}";

/// The page's top: the band, the logo or name, the meta line and Resume (or Play) with More.
#[allow(clippy::too_many_arguments)]
pub(super) fn header(
    data: &ItemData,
    selected: Option<Position>,
    version: usize,
    can_search_subtitles: bool,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let (win_w, _) = cx.window_size();
    let size_class = s.layout_size(cx);
    let side = crate::layout::side(size_class);
    let item = &data.item;
    let show = series::heads(item.kind);
    let shown = data.series_item();
    let primary = primary_action(data);
    let target = data.up_next.as_ref().unwrap_or(item);
    let runtime = spotlight::selected_source(item, version)
        .and_then(|source| source.run_time_ticks)
        .or(target.run_time_ticks);
    let episode = match item.kind {
        BaseItemKind::Episode => {
            let label = episode_label(item);
            (!label.is_empty()).then_some(label)
        }
        _ => data
            .up_next
            .as_ref()
            .map(episode_label)
            .filter(|label| !label.is_empty()),
    };
    let label = primary
        .and_then(|action| header::action_look(action, item, episode.as_deref()).label)
        .unwrap_or_default();
    let note = match primary {
        Some(ItemAction::Resume(_)) if show => hero::time_left(target, runtime),
        Some(ItemAction::Resume(_)) => spotlight::notes(target, runtime).1,
        Some(ItemAction::Play) if show => hero::ends_note(target, runtime),
        Some(ItemAction::Play) => spotlight::notes(target, runtime).0,
        _ => None,
    };
    let progress = crate::widgets::card::progress(target);
    let mut build = Hero::new(shown, PHONE_BAND_H)
        .phone(side)
        .phone_overlap(WORDS_OVERLAP)
        .name_size(PHONE_NAME)
        .overview_lines(0)
        .runtime(runtime);
    build = match item.kind {
        BaseItemKind::BoxSet => build
            .overline(tr!("item-collection"))
            .picture_item(spotlight::first_art(data))
            .tail(spotlight::collection_meta(&data.children)),
        BaseItemKind::Playlist => build
            .overline(tr!("item-playlist-overline"))
            .picture_item(spotlight::first_art(data))
            .tail(spotlight::playlist_meta(&data.children)),
        BaseItemKind::Episode => {
            let label = episode_label(item);
            let name = match label.is_empty() {
                true => item.name.clone(),
                false => format!("{label} \u{b7} {}", item.name),
            };
            let build = build.name_text(name).tail(hero::genres(item, 2));
            match item.image(ImageType::Primary) {
                Some(still) => build.art(still),
                None => build,
            }
        }
        _ if show => build.plain_meta().tail(series::meta_tail(shown, data)),
        _ => build.tail(hero::genres(item, 2)),
    };
    let mut actions: Vec<El> = Vec::new();
    if let Some(action) = primary {
        let ringed = selected
            == Some(Position {
                section: ACTIONS,
                index: 0,
            });
        let shared2 = shared.clone();
        let add2 = add_slot.clone();
        let media2 = media_slot.clone();
        actions.push(
            hero::play_button_wide(
                &label,
                note,
                progress,
                (win_w - 2. * side - ACTION_LESS).max(0.),
                ringed,
                &tokens,
                scale,
            )
            .key("item-action-0")
            .on_press_tx(move |st: &mut State, tx| {
                super::run_action_state(st, &shared2, &add2, &media2, action, Some(tx))
            })
            .key("item-action-0"),
        );
    }
    let index = usize::from(primary.is_some());
    if row_actions(data, can_search_subtitles).contains(&ItemAction::More) {
        let ringed = selected
            == Some(Position {
                section: ACTIONS,
                index,
            });
        let shared2 = shared.clone();
        actions.push(
            header::frosted_round(
                header::GLYPH_MORE,
                true,
                &tr!("item-more"),
                44.,
                22.,
                None,
                ringed,
                &tokens,
            )
            .key("item-more-phone")
            .on_press(move |_st: &mut State| {
                if let Ok(mut guard) = shared2.lock() {
                    guard.more_sheet_open = true;
                }
            }),
        );
    }
    build.show(actions, s, cx)
}

/// What a film's, an episode's or a show's page shows in its action row: Play, Resume or Play
/// all, then More while the sheet has anything in it.
pub(super) fn row_actions(data: &ItemData, can_search_subtitles: bool) -> Vec<ItemAction> {
    let mut actions = Vec::new();
    if let Some(primary) = primary_action(data) {
        actions.push(primary);
    }
    if !sheet_groups(data, can_search_subtitles).is_empty() {
        actions.push(ItemAction::More);
    }
    actions
}

/// The item's first action that plays it: Resume, Play, or Play all for a collection or a
/// playlist. A show's is its next episode's.
pub(super) fn primary_action(data: &ItemData) -> Option<ItemAction> {
    let episode = data
        .up_next
        .as_ref()
        .map(episode_label)
        .filter(|label| !label.is_empty());
    super::item_actions(&data.item, data.up_next.as_ref(), false)
        .into_iter()
        .find(|&action| {
            let look = header::action_look(action, &data.item, episode.as_deref());
            look.primary && look.label.is_some()
        })
}

/// The tagline and synopsis under the actions: four lines for a film, three for a show, then
/// More (or Less) in `brand`. `open` shows the whole synopsis.
pub(super) fn summary(data: &ItemData, overview_open: bool, shared: &SharedRef, s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let item = &data.item;
    let mut out = col().key("item-summary").w_full().gap(0.0);
    if let Some(tagline) = item.taglines.first().filter(|tagline| !tagline.is_empty()) {
        out = out
            .child(el().key("summary-tagline-gap").h(6.))
            .child(
                text(tagline.clone())
                    .w_full()
                    .truncate()
                    .font(text_style::style("base", scale))
                    .color(tokens.ink_muted),
            )
            .child(el().key("summary-tagline-gap2").h(4.));
    }
    let rows = match series::heads(item.kind) {
        true => SHOW_OVERVIEW_ROWS,
        false => COMPACT_OVERVIEW_ROWS,
    };
    if let Some(overview) = item.overview.as_deref().filter(|text| !text.is_empty()) {
        let mut text_el = text(overview.to_owned())
            .key("summary-overview")
            .w_full()
            .wrap()
            .font(text_style::style("base", scale))
            .color(tokens.ink);
        if !overview_open {
            text_el = text_el.max_lines(rows);
        }
        out = out.child(el().key("summary-gap").h(10.)).child(text_el);
        // Whether the synopsis is cut is the reader's eye in Rune (a view cannot measure):
        // show the toggle while it's open, and while the text is long enough to plausibly
        // run past the lines shown.
        let long = overview.chars().count() > rows * 60;
        if overview_open || long {
            let shared2 = shared.clone();
            let word = if overview_open {
                tr!("item-less")
            } else {
                tr!("item-more")
            };
            out = out.child(
                text(word)
                    .key("summary-more")
                    .font(text_style::style("sm", scale))
                    .color(tokens.brand)
                    .on_press(move |_st: &mut State| {
                        if let Ok(mut guard) = shared2.lock() {
                            guard.overview_open = !guard.overview_open;
                        }
                    }),
            );
        }
    }
    out
}

/// A show's seasons and the open season's episodes. A season's own page is the same with that
/// season open.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_body(
    data: &ItemData,
    shared_state: &SharedRef,
    shared: &Shared,
    episodes: &Episodes<'_>,
    selected: Option<Position>,
    slots_children: usize,
    slots_episodes: usize,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let seasons = data.seasons();
    let open: Option<&OpenSeason> = shared.open_season.as_ref();
    let open_id = open.map(|open| open.id.as_str());
    let season = seasons
        .iter()
        .find(|season| Some(season.id.as_str()) == open_id)
        .unwrap_or(&data.item);
    let mut out = col().key("item-show-body-phone").w_full().gap(0.0);
    if !seasons.is_empty() {
        out = out.child(el().key("phone-season-gap").h(16.));
        out = out.child(season_shelf(
            data,
            seasons,
            open_id,
            slots_children,
            selected,
            shared_state,
            add_slot,
            media_slot,
            s,
            cx,
        ));
        out = out.child(el().key("phone-season-gap2").h(16.));
    }
    let facts = series::facts(data, season, episodes, false);
    out = out.child(
        text(facts.name.to_owned())
            .key("phone-season-name")
            .font(text_style::style("xl", scale))
            .color(tokens.ink),
    );
    if !facts.line.is_empty() {
        out = out
            .child(el().key("phone-season-line-gap").h(2.))
            .child(label::muted(facts.line, &tokens, scale));
    }
    out = out.child(el().key("phone-episodes-gap").h(16.));
    out = out.child(episode_shelf(
        data,
        season,
        episodes,
        slots_episodes,
        selected,
        shared_state,
        add_slot,
        media_slot,
        s,
        cx,
    ));
    out
}

/// A show's seasons as a shelf of posters: 64 x 96, 12 apart, the open one ringed `brand` with
/// its name in `brand`, the others under a 35 % veil.
#[allow(clippy::too_many_arguments)]
fn season_shelf(
    _data: &ItemData,
    seasons: &[BaseItemDto],
    open: Option<&str>,
    section: usize,
    selected: Option<Position>,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let mut cards: Vec<El> = Vec::with_capacity(seasons.len());
    for (index, season) in seasons.iter().enumerate() {
        let is_open = open == Some(season.id.as_str());
        let is_selected = selected == Some(Position { section, index });
        let mut poster = el()
            .key("phone-season-poster")
            .size(SEASON_W, SEASON_H)
            .radius(image::RADIUS)
            .child(image::show(
                crate::widgets::text::poster_image(season).as_ref(),
                Some(season),
                SEASON_W,
                SEASON_H,
                image::RADIUS,
                s,
                cx,
            ));
        if !is_open {
            poster = poster.child(
                el().key("phone-season-veil")
                    .size(SEASON_W, SEASON_H)
                    .radius(image::RADIUS)
                    .fill(tokens.backdrop_top.alpha(0.35))
                    .absolute(0., 0.),
            );
        }
        if is_open {
            poster = poster.child(
                el().key("phone-season-ring")
                    .size(SEASON_W, SEASON_H)
                    .radius(image::RADIUS)
                    .border(2.5, tokens.brand)
                    .absolute(0., 0.),
            );
        } else if is_selected {
            poster = poster.child(
                crate::widgets::focus::ring_el(
                    SEASON_W,
                    SEASON_H,
                    image::RADIUS,
                    crate::widgets::focus::Place::Inside,
                    &tokens,
                )
                .absolute(0., 0.),
            );
        }
        let colour = if is_open { tokens.brand } else { tokens.ink_muted };
        let season_press = season.clone();
        let press_shared = shared.clone();
        let menu_shared = shared.clone();
        let menu_add = add_slot.clone();
        let menu_media = media_slot.clone();
        let menu_season = season.clone();
        cards.push(
            col()
                .key(format!("season-line-{index}"))
                .w(SEASON_W)
                .gap(SEASON_NAME_GAP)
                .role("button")
                .label(season.name.clone())
                .focusable(false)
                .on_press(move |st: &mut State| {
                    let wake = st.wake();
                    let client = st.services().session.client.clone();
                    super::open_season_in(&press_shared, &season_press, &client, &wake);
                })
                .on_secondary_press(move |st: &mut State, press: rune::PointerPress, _tx: &mut rune::Tx| {
                    let anchor = format!("season-line-{index}");
                    super::open_item_menu_state(
                        st,
                        &menu_shared,
                        &menu_add,
                        &menu_media,
                        menu_season.clone(),
                        anchor,
                        tokens,
                        false,
                        Vec::new(),
                        Some((press.x, press.y)),
                    );
                })
                .child(poster)
                .child(
                    text(season.name.clone())
                        .w_full()
                        .truncate()
                        .font(text_style::style("xs", scale))
                        .color(colour),
                ),
        );
    }
    let size = s.layout_size(cx);
    let padding = crate::layout::side(size);
    shelf::row("phone-seasons", SEASON_GAP, padding, cards)
}

/// The open season's episodes as one sideways shelf.
#[allow(clippy::too_many_arguments)]
fn episode_shelf(
    data: &ItemData,
    season: &BaseItemDto,
    episodes: &Episodes<'_>,
    section: usize,
    selected: Option<Position>,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let _ = season;
    match episodes {
        Episodes::Loaded(list) if !list.is_empty() => {
            let tokens = s.tokens(cx);
            let mut cards: Vec<El> = Vec::with_capacity(list.len());
            for (index, episode) in list.iter().enumerate() {
                let is_next = data.up_next.as_ref().is_some_and(|next| next.id == episode.id);
                let is_selected = selected == Some(Position { section, index });
                let open_episode = episode.clone();
                let play_episode = episode.clone();
                let menu_episode = episode.clone();
                let menu_shared = shared.clone();
                let menu_add = add_slot.clone();
                let menu_media = media_slot.clone();
                let start = crate::item_menu::resume_point(episode);
                let card_el = episode_card::show(
                    episode_card::EpisodeCard {
                        episode,
                        width: EPISODE_W,
                        next: is_next,
                        selected: is_selected,
                    },
                    move |st: &mut State| {
                        st.nav.push(NavRequest::Push(Route::for_item(&open_episode)));
                    },
                    move |st: &mut State| {
                        st.services_mut().play(
                            &play_episode,
                            crate::playback::PlayOptions {
                                start,
                                ..Default::default()
                            },
                        );
                    },
                    s,
                    cx,
                );
                cards.push(
                    el().key(format!("item-episode-{index}"))
                        .focusable(false)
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
            let size = s.layout_size(cx);
            let padding = crate::layout::side(size);
            shelf::row("phone-episodes", EPISODE_GAP, padding, cards)
        }
        Episodes::Loaded(_) => band_note(&tr!("item-no-episodes"), false, s, cx),
        Episodes::Loading => band_note("", true, s, cx),
        Episodes::Failed(message) => band_note(message, false, s, cx),
    }
}

/// What the More sheet can be asked for.
pub(super) enum SheetChoice {
    Action(ItemAction),
    Version(usize),
}

/// One row of the More sheet.
#[derive(Clone, Copy)]
pub(super) enum SheetEntry {
    Action(ItemAction),
    Version(usize),
}

/// More's bottom sheet: the item's actions in three groups (playing it, keeping track of it, the
/// file), and a group of versions when it has more than one. Drawn while the sheet is open;
/// a pick closes it.
#[allow(clippy::too_many_arguments)]
pub(super) fn more_sheet(
    data: &ItemData,
    version: usize,
    download: &DownloadLook,
    can_search_subtitles: bool,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> Option<El> {
    let groups = sheet_groups(data, can_search_subtitles);
    if groups.is_empty() {
        return None;
    }
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let item = &data.item;
    let detail = sheet_detail(data, version);
    let sources = &item.media_sources;
    let current = version.min(sources.len().saturating_sub(1));
    let mut content = col().key("item-more-sheet").w_full().gap(0.0);
    for (group_index, group) in groups.iter().enumerate() {
        if group_index > 0 {
            content = content.child(sheet::separator(SHEET_PAD, tokens.surface_border));
        }
        for entry in group {
            content = content.child(sheet_row(
                data, *entry, current, version, download, shared, add_slot, media_slot, &tokens, scale, s, cx,
            ));
        }
    }
    content = content.child(el().key("more-sheet-gap").h(6.));
    let close_shared = shared.clone();
    Some(sheet::sheet(
        Some(&item.name),
        Some(&detail),
        &tokens,
        scale,
        content,
        move |_st: &mut State| {
            if let Ok(mut guard) = close_shared.lock() {
                guard.more_sheet_open = false;
            }
        },
        s,
        cx,
    ))
}

/// One of [`more_sheet`]'s rows.
#[allow(clippy::too_many_arguments)]
fn sheet_row(
    data: &ItemData,
    entry: SheetEntry,
    current: usize,
    version: usize,
    download: &DownloadLook,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    tokens: &crate::theme::Tokens,
    scale: f32,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let _ = (s, cx);
    let item = &data.item;
    let (glyph, name, on, note, danger) = match entry {
        SheetEntry::Action(ItemAction::PlayFromStart) => {
            (header::GLYPH_REPLAY, tr!("item-from-start"), None, None, false)
        }
        SheetEntry::Action(ItemAction::Shuffle) => (header::GLYPH_SHUFFLE, tr!("item-shuffle"), None, None, false),
        SheetEntry::Action(ItemAction::Trailer) => {
            let glyph = if item.local_trailer_count.unwrap_or(0) > 0 {
                header::GLYPH_MOVIE
            } else {
                header::GLYPH_OPEN_IN_NEW
            };
            (glyph, tr!("item-trailer"), None, None, false)
        }
        SheetEntry::Action(ItemAction::TogglePlayed) => {
            let played = is_played(item);
            let glyph = if played {
                header::GLYPH_CHECK_CIRCLE
            } else {
                header::GLYPH_CHECK
            };
            let name = if played {
                tr!("item-sheet-mark-unwatched")
            } else {
                tr!("item-sheet-mark-watched")
            };
            (glyph, name, Some(played), None, false)
        }
        SheetEntry::Action(ItemAction::ToggleFavorite) => {
            let favorite = is_favorite(item);
            let name = if favorite {
                tr!("item-sheet-remove-favorite")
            } else {
                tr!("item-sheet-add-favorite")
            };
            (header::GLYPH_FAVORITE, name, Some(favorite), None, false)
        }
        SheetEntry::Action(ItemAction::AddToPlaylist) => {
            (GLYPH_PLAYLIST_ADD, tr!("item-sheet-add-to-playlist"), None, None, false)
        }
        SheetEntry::Action(ItemAction::Download) => (
            download.glyph,
            download.short.clone(),
            download.on,
            download_size(data, version),
            false,
        ),
        SheetEntry::Action(ItemAction::SearchSubtitles) => {
            (GLYPH_SUBTITLES, tr!("item-sheet-search-subtitles"), None, None, false)
        }
        SheetEntry::Action(ItemAction::SyncSubtitles) => {
            (GLYPH_SYNC, tr!("item-sheet-sync-subtitles"), None, None, false)
        }
        SheetEntry::Action(ItemAction::MediaInfo) => (GLYPH_INFO, tr!("item-media-info"), None, None, false),
        SheetEntry::Action(ItemAction::EditPlaylist) => {
            (GLYPH_EDIT, tr!("item-sheet-edit-playlist"), None, None, false)
        }
        SheetEntry::Action(ItemAction::DeletePlaylist) => {
            (GLYPH_DELETE, tr!("item-sheet-delete-playlist"), None, None, true)
        }
        SheetEntry::Action(_) => (header::GLYPH_MORE, tr!("item-more"), None, None, false),
        SheetEntry::Version(index) => {
            let source = &item.media_sources[index];
            (
                GLYPH_LAYERS,
                header::version_label(source, index),
                Some(index == current),
                source.run_time_ticks.map(runtime_text),
                false,
            )
        }
    };
    let icon_colour = if on == Some(true) {
        tokens.brand
    } else {
        tokens.ink_muted
    };
    let label_colour = if danger { tokens.red } else { tokens.ink };
    let mut row_el = row()
        .key("more-sheet-row")
        .role("button")
        .label(name.clone())
        .w_full()
        .h(SHEET_ROW_H)
        .px(SHEET_PAD)
        .gap(16.)
        .center_y()
        .focusable(false)
        .child(
            text(glyph.to_owned())
                .font(text_style::icon_at(SHEET_ROW_ICON * scale, true))
                .color(icon_colour),
        )
        .child(
            text(name)
                .key("more-sheet-label")
                .grow(1.0)
                .shrink()
                .truncate()
                .font(text_style::style("base", scale))
                .color(label_colour),
        );
    if let Some(note) = note {
        row_el = row_el.child(text(note).font(text_style::style("sm", scale)).color(tokens.ink_muted));
    }
    let press_shared = shared.clone();
    let press_add = add_slot.clone();
    let press_media = media_slot.clone();
    let choice = match entry {
        SheetEntry::Action(action) => SheetChoice::Action(action),
        SheetEntry::Version(index) => SheetChoice::Version(index),
    };
    row_el.on_press_tx(move |st: &mut State, tx| {
        if let Ok(mut guard) = press_shared.lock() {
            guard.more_sheet_open = false;
        }
        match choice {
            SheetChoice::Action(action) => {
                super::run_action_state(st, &press_shared, &press_add, &press_media, action, Some(tx))
            }
            SheetChoice::Version(index) => {
                if let Ok(mut guard) = press_shared.lock() {
                    guard.version = index;
                }
            }
        }
    })
}

/// The item's actions in the sheet's groups, in order: playing it (From start, Shuffle, Trailer),
/// keeping track of it (Watched, Favorite, a playlist, and a playlist's editing), the file
/// (Download, subtitles, Media info), then its versions where it has more than one.
pub(super) fn sheet_groups(data: &ItemData, can_search_subtitles: bool) -> Vec<Vec<SheetEntry>> {
    let item = &data.item;
    let offered = super::item_actions(item, data.up_next.as_ref(), can_search_subtitles);
    let more = super::more_actions(item, can_search_subtitles, true);
    let has = |action: ItemAction| offered.contains(&action) || more.contains(&action);
    let mut groups: Vec<Vec<SheetEntry>> = Vec::new();
    let play = [ItemAction::PlayFromStart, ItemAction::Shuffle, ItemAction::Trailer]
        .into_iter()
        .filter(|&action| has(action))
        .map(SheetEntry::Action)
        .collect::<Vec<_>>();
    groups.push(play);
    let mut track = Vec::new();
    for action in [
        ItemAction::TogglePlayed,
        ItemAction::ToggleFavorite,
        ItemAction::AddToPlaylist,
        ItemAction::EditPlaylist,
        ItemAction::DeletePlaylist,
    ] {
        if has(action) {
            track.push(SheetEntry::Action(action));
        }
    }
    groups.push(track);
    let mut file = Vec::new();
    for action in [
        ItemAction::Download,
        ItemAction::SearchSubtitles,
        ItemAction::SyncSubtitles,
        ItemAction::MediaInfo,
    ] {
        if has(action) {
            file.push(SheetEntry::Action(action));
        }
    }
    groups.push(file);
    if item.media_sources.len() > 1 {
        groups.push((0..item.media_sources.len()).map(SheetEntry::Version).collect());
    }
    groups.retain(|group| !group.is_empty());
    groups
}

/// What the sheet's header says at its right: `1995 . 2h 50m`, a show's year and seasons
/// (with a middot).
fn sheet_detail(data: &ItemData, version: usize) -> String {
    let mut parts = Vec::new();
    if let Some(year) = data.item.production_year {
        parts.push(year.to_string());
    }
    match series::heads(data.item.kind) {
        true => {
            let seasons = data.seasons().len();
            if seasons > 1 {
                parts.push(tr!("item-season-count", count = seasons));
            }
        }
        false => {
            let runtime = spotlight::selected_source(&data.item, version)
                .and_then(|source| source.run_time_ticks)
                .or(data.item.run_time_ticks);
            if let Some(ticks) = runtime.filter(|ticks| ticks.0 > 0) {
                parts.push(runtime_text(ticks));
            }
        }
    }
    parts.join(" \u{b7} ")
}

/// The size of the version the page shows, for Download's note.
fn download_size(data: &ItemData, version: usize) -> Option<String> {
    let sources = &data.item.media_sources;
    let seen = sources.get(version.min(sources.len().saturating_sub(1)))?.size?;
    Some(downloads::bytes(seen.max(0) as u64))
}
