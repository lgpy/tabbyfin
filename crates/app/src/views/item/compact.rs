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
//! season's name and facts and its episodes as one sideways shelf of stills, scrolled so the next
//! episode is first; then the cast and More like this.
//!
//! More opens [`sheet::show`]'s bottom sheet: every action the page doesn't show as a button, in
//! three groups (playing it, keeping track of it, the file) with a hairline between them, and a
//! group of versions when the item has more than one. A row 54 tall: its icon at 22 in
//! `ink_muted` (`brand` while a toggle is on, which names its state too), its label at `base` in
//! `ink`, and a note at its right (a download's size, an episode's length).

use egui::accesskit::Role;
use egui::containers::scroll_area::{DragScroll, ScrollBarVisibility, ScrollSource};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, CornerRadius, Id, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use egui_material_icons::icons::{
    ICON_CHECK, ICON_CHECK_CIRCLE, ICON_DELETE, ICON_EDIT, ICON_FAVORITE, ICON_INFO, ICON_LAYERS, ICON_MORE_HORIZ,
    ICON_MOVIE, ICON_OPEN_IN_NEW, ICON_PLAY_ARROW, ICON_PLAYLIST_ADD, ICON_REPLAY, ICON_SHUFFLE, ICON_SUBTITLES,
    ICON_SYNC,
};
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};

use super::children;
use super::header::{DownloadLook, version_label};
use super::{
    ACTIONS, Asked, COMPACT_OVERVIEW_ROWS, Episodes, ItemAction, ItemData, OpenSeason, Slots, item_actions,
    more_actions, series, spotlight,
};
use crate::browse::Position;
use crate::downloads::{self, Downloads};
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::item_menu::{is_favorite, is_played};
use crate::nav::Route;
use crate::theme::{self, text};
use crate::widgets::hero::{self, Hero, PHONE_BAND_H, PHONE_NAME};
use crate::widgets::text::{episode_label, is_placeholder_episode_name, landscape_image, poster_image, runtime_text};
use crate::widgets::{button, card, focus, image, label, menu, round_button, sheet, shelf};

/// A phone item page's words start this far above the band's bottom.
const WORDS_OVERLAP: f32 = 70.;
/// Resume across the page less this much: the More button's 44 and the gap before it.
const ACTION_LESS: f32 = 58.;
const ACTION_GAP: f32 = 14.;
const MORE_SIZE: f32 = 44.;
/// The More sheet's padding, and its rows' height and icon.
const SHEET_PAD: f32 = 24.;
const SHEET_ROW_H: f32 = 54.;
const SHEET_ROW_ICON: f32 = 22.;
/// A show page's season posters: 64 × 96, 12 apart, under a 35 % veil except the open one.
const SEASON_W: f32 = 64.;
const SEASON_H: f32 = 96.;
const SEASON_GAP: f32 = 12.;
const SEASON_NAME_GAP: f32 = 8.;
const SEASON_RING: f32 = 2.5;
const SEASON_VEIL: f32 = 0.35;
/// Its episodes: stills 280 × 157.5, 14 apart, with the name, length and three lines under each.
const EPISODE_W: f32 = 280.;
const EPISODE_GAP: f32 = 14.;
const EPISODE_TEXT_GAP: f32 = 10.;
const EPISODE_LINE_GAP: f32 = 2.;
const EPISODE_OVERVIEW_ROWS: usize = 3;
const EPISODE_RING: f32 = 2.;
/// The next episode's play disc, its radius and icon.
const DISC_RADIUS: f32 = 24.;
const DISC_ICON: f32 = 28.;
/// How many lines of a show's synopsis the page shows until More.
const SHOW_OVERVIEW_ROWS: usize = 3;

/// The page's top: the band, the logo or name, the meta line and Resume (or Play) with More.
#[allow(clippy::too_many_arguments)]
pub(super) fn header(
    ui: &mut Ui,
    data: &ItemData,
    selected: Option<Position>,
    version: usize,
    can_search_subtitles: bool,
    images: &mut ImageCache,
    asked: &mut Asked,
) -> Rect {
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
        .and_then(|action| super::header::action_look(action, item, episode.as_deref()).label)
        .unwrap_or_default();
    let note = match primary {
        Some(ItemAction::Resume(_)) if show => hero::time_left(target, runtime),
        Some(ItemAction::Resume(_)) => spotlight::notes(target, runtime).1,
        Some(ItemAction::Play) if show => hero::ends_note(target, runtime),
        Some(ItemAction::Play) => spotlight::notes(target, runtime).0,
        _ => None,
    };
    let progress = card::progress(target);

    let mut build = Hero::new(shown, PHONE_BAND_H)
        .phone(crate::layout::side(ui.ctx()))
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
                false => format!("{label} · {}", item.name),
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

    let shown_hero = build.show(ui, images, |ui| {
        let width = ui.available_width();
        ui.spacing_mut().item_spacing.x = ACTION_GAP;
        if let Some(action) = primary {
            let ringed = selected
                == Some(Position {
                    section: ACTIONS,
                    index: 0,
                });
            let response = button::brand_wide(
                ui,
                ICON_PLAY_ARROW,
                &label,
                note.as_deref(),
                progress,
                (width - ACTION_LESS).max(0.),
                ringed,
            );
            if response.clicked() {
                asked.action = Some(action);
            }
        }
        let index = usize::from(primary.is_some());
        let ringed = selected
            == Some(Position {
                section: ACTIONS,
                index,
            });
        if row_actions(data, can_search_subtitles).contains(&ItemAction::More) {
            let response = button::frosted_round(ui, ICON_MORE_HORIZ, &tr!("item-more"), MORE_SIZE, 22., None, ringed);
            asked.more = Some(response.clone());
            if response.clicked() {
                asked.action = Some(ItemAction::More);
            }
        }
    });
    shown_hero.rect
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
fn primary_action(data: &ItemData) -> Option<ItemAction> {
    let episode = data
        .up_next
        .as_ref()
        .map(episode_label)
        .filter(|label| !label.is_empty());
    item_actions(&data.item, data.up_next.as_ref(), false)
        .into_iter()
        .find(|&action| {
            let look = super::header::action_look(action, &data.item, episode.as_deref());
            look.primary && look.label.is_some()
        })
}

/// The tagline and synopsis under the actions: four lines for a film, three for a show, then
/// More (or Less) in `brand`.
pub(super) fn summary(ui: &mut Ui, data: &ItemData, overview_open: bool, asked: &mut Asked) {
    let item = &data.item;
    let tokens = theme::tokens_of(ui);
    if let Some(tagline) = item.taglines.first().filter(|tagline| !tagline.is_empty()) {
        ui.add_space(6.);
        let mut job = LayoutJob::single_section(
            tagline.to_owned(),
            TextFormat {
                font_id: text::font(ui, "base"),
                color: tokens.ink_muted,
                ..Default::default()
            },
        );
        job.wrap = TextWrapping {
            max_width: ui.available_width(),
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        ui.add(egui::Label::new(ui.fonts_mut(|fonts| fonts.layout_job(job))).selectable(false));
        ui.add_space(4.);
    }
    let rows = match series::heads(item.kind) {
        true => SHOW_OVERVIEW_ROWS,
        false => COMPACT_OVERVIEW_ROWS,
    };
    overview(ui, item, rows, overview_open, asked);
}

/// The synopsis: its first `rows` lines, and More (or Less) when there's more than that.
fn overview(ui: &mut Ui, item: &BaseItemDto, rows: usize, open: bool, asked: &mut Asked) {
    let Some(overview) = item.overview.as_deref().filter(|text| !text.is_empty()) else {
        return;
    };
    let tokens = theme::tokens_of(ui);
    ui.add_space(10.);
    let mut job = LayoutJob::single_section(
        overview.to_owned(),
        TextFormat {
            font_id: text::font(ui, "base"),
            color: tokens.ink,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: ui.available_width(),
        max_rows: if open { usize::MAX } else { rows },
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let cut = galley.elided;
    ui.add(egui::Label::new(galley).selectable(false));
    if cut || open {
        let word = if open { tr!("item-less") } else { tr!("item-more") };
        let label = egui::RichText::new(word)
            .font(text::font(ui, "sm"))
            .strong()
            .color(tokens.brand);
        let response = ui.add(egui::Label::new(label).sense(Sense::CLICK).selectable(false));
        // Named apart from the More button's sheet.
        let name = if open {
            tr!("item-show-less")
        } else {
            tr!("item-show-more")
        };
        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name.as_str()));
        let response = crate::layout::grow(ui, response, Sense::CLICK);
        if response.clicked() {
            asked.toggle_overview = true;
        }
    }
}

/// A show's seasons and the open season's episodes. A season's own page is the same with that
/// season open.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_body(
    ui: &mut Ui,
    data: &ItemData,
    open: Option<&OpenSeason>,
    episodes: Episodes<'_>,
    moved: bool,
    slots: Slots,
    cursor: &mut crate::browse::Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> series::Body {
    let mut body = series::Body::default();
    let seasons = data.seasons();
    let open_id = open.map(|open| open.id.as_str());
    let season = seasons
        .iter()
        .find(|season| Some(season.id.as_str()) == open_id)
        .unwrap_or(&data.item);
    if !seasons.is_empty() {
        // Clear of the synopsis and its More, as the season's name is of the posters.
        ui.add_space(16.);
        body.seasons = season_shelf(
            ui,
            seasons,
            open_id,
            slots.children,
            moved,
            cursor,
            images,
            downloads,
            asked,
        );
        ui.add_space(16.);
    }
    let facts = series::facts(data, season, &episodes, false);
    ui.label(
        egui::RichText::new(facts.name)
            .font(text::font(ui, "xl"))
            .color(theme::tokens_of(ui).ink),
    );
    if !facts.line.is_empty() {
        ui.add_space(2.);
        ui.label(label::muted(ui, facts.line));
    }
    ui.add_space(16.);
    body.episodes = episode_shelf(
        ui,
        data,
        season,
        &episodes,
        slots.episodes,
        moved,
        cursor,
        images,
        downloads,
        asked,
        &mut body.selected,
    );
    body
}

/// A show's seasons as a shelf of posters: 64 × 96, 12 apart, the open one ringed `brand` with
/// its name in `brand`, the others under a 35 % veil. Returns the shelf's rectangle.
#[allow(clippy::too_many_arguments)]
fn season_shelf(
    ui: &mut Ui,
    seasons: &[BaseItemDto],
    open: Option<&str>,
    section: usize,
    moved: bool,
    cursor: &mut crate::browse::Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Rect {
    let tokens = theme::tokens_of(ui);
    let name_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "xs")));
    let cell_h = SEASON_H + SEASON_NAME_GAP + name_h;
    super::shelves::across(ui, "phone-seasons", |ui, padding| {
        shelf::row(ui, "phone-seasons", SEASON_GAP, padding, |ui| {
            for (index, season) in seasons.iter().enumerate() {
                let is_open = open == Some(season.id.as_str());
                let selected = cursor.is_selected(section, index);
                let (cell, response) = ui.allocate_exact_size(vec2(SEASON_W, cell_h), Sense::click());
                response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_open, &season.name));
                let poster = Rect::from_min_size(cell.min, vec2(SEASON_W, SEASON_H));
                image::show(
                    ui,
                    images,
                    poster,
                    poster_image(season).as_ref(),
                    Some(season),
                    image::RADIUS,
                );
                if !is_open {
                    ui.painter().rect_filled(
                        poster,
                        CornerRadius::same(image::RADIUS),
                        tokens.backdrop_top.gamma_multiply(SEASON_VEIL),
                    );
                }
                if response.is_pointer_button_down_on() {
                    image::dim(ui, poster, image::RADIUS);
                }
                if is_open {
                    ui.painter().rect_stroke(
                        poster,
                        CornerRadius::same(image::RADIUS),
                        Stroke::new(SEASON_RING, tokens.brand),
                        StrokeKind::Inside,
                    );
                } else if selected {
                    focus::ring(ui, poster, image::RADIUS as f32, focus::Place::Inside);
                }
                let color = match is_open {
                    true => tokens.brand,
                    false => tokens.ink_muted,
                };
                let mut job = LayoutJob::single_section(
                    season.name.clone(),
                    TextFormat {
                        font_id: text::font(ui, "xs"),
                        color,
                        ..Default::default()
                    },
                );
                job.wrap = TextWrapping {
                    max_width: SEASON_W,
                    max_rows: 1,
                    break_anywhere: false,
                    overflow_character: Some('…'),
                };
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                ui.painter().galley(
                    pos2(
                        cell.center().x - galley.size().x / 2.,
                        poster.bottom() + SEASON_NAME_GAP,
                    ),
                    galley,
                    color,
                );
                if selected && moved {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    asked.season = Some(season.clone());
                }
                if let Some(action) = menu::item_menu(&response, season, downloads) {
                    asked.menu = Some((action, season.clone()));
                }
            }
        })
    })
}

/// The open season's episodes as one sideways shelf, scrolled so the next one is first. The next
/// episode is ringed `brand` with a play disc and its progress. Returns the shelf's rectangle.
#[allow(clippy::too_many_arguments)]
fn episode_shelf(
    ui: &mut Ui,
    data: &ItemData,
    season: &BaseItemDto,
    episodes: &Episodes<'_>,
    section: usize,
    moved: bool,
    cursor: &mut crate::browse::Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
    selected: &mut Option<Rect>,
) -> Rect {
    let top = ui.cursor().min;
    let list = match episodes {
        Episodes::Loaded(list) => *list,
        Episodes::Loading => {
            children::band_note(ui, "", true);
            return Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().min.y));
        }
        Episodes::Failed(message) => {
            children::band_note(ui, message, false);
            return Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().min.y));
        }
    };
    if list.is_empty() {
        children::band_note(ui, &tr!("item-no-episodes"), false);
        return Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().min.y));
    }
    let still_h = EPISODE_W * 9. / 16.;
    let name_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "base")));
    let line_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "xs")));
    let overview_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "sm")));
    let height = still_h + EPISODE_TEXT_GAP + name_h + EPISODE_LINE_GAP + EPISODE_OVERVIEW_ROWS as f32 * overview_h;
    let next = data
        .up_next
        .as_ref()
        .and_then(|next| list.iter().position(|episode| episode.id == next.id))
        .unwrap_or(0);
    // The shelf starts at the next episode once, when its season first shows; a scroll after
    // that is the reader's.
    let scrolled = ui.make_persistent_id(("phone-episodes", season.id.as_str()));
    let first = ui.data(|data| data.get_temp::<bool>(scrolled).is_none());
    let id = ui.make_persistent_id(("phone-episodes-row", season.id.as_str()));
    let kinetic = ui.style().spacing.scroll.kinetic;
    ui.style_mut().spacing.scroll.kinetic = egui::style::KineticScrollStyle {
        decay_time: 0.,
        rubber_band: false,
        ..kinetic
    };
    let mut area = ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, true])
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .scroll_source(ScrollSource {
            drag: DragScroll::Always,
            mouse_wheel: false,
            scroll_bar: false,
        });
    if first {
        area = area.horizontal_scroll_offset(next as f32 * (EPISODE_W + EPISODE_GAP));
    }
    // Across the window, the page's margin inside the row: the first card starts at the margin and
    // the row scrolls out to the screen's edges.
    super::shelves::across(ui, "phone-episodes", |ui, padding| {
        area.show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(padding as i8, 0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = EPISODE_GAP;
                        for (index, episode) in list.iter().enumerate() {
                            let is_next = data.up_next.as_ref().is_some_and(|next| next.id == episode.id);
                            let chosen = cursor.is_selected(section, index);
                            let card = episode_card(
                                ui, images, episode, is_next, chosen, still_h, name_h, line_h, overview_h,
                            );
                            if chosen {
                                *selected = Some(card.card.rect);
                                if moved {
                                    card.card.scroll_to_me(None);
                                }
                            }
                            if card.card.hovered() {
                                asked.hovered = Some(Route::for_item(episode));
                            }
                            let played = card.play.as_ref().is_some_and(Response::clicked);
                            if played {
                                asked.play_episode = Some(episode.clone());
                            } else if card.card.clicked() {
                                asked.open = Some(Route::for_item(episode));
                            }
                            if let Some(action) = menu::item_menu(&card.card, episode, downloads) {
                                asked.menu = Some((action, episode.clone()));
                            }
                        }
                    });
                });
        });
    });
    ui.style_mut().spacing.scroll.kinetic = kinetic;
    if first {
        ui.data_mut(|data| data.insert_temp(scrolled, true));
    }
    ui.add_space(8.);
    Rect::from_min_max(
        top,
        pos2(ui.max_rect().right(), (top.y + height + 8.).max(ui.cursor().min.y)),
    )
}

/// One of [`episode_shelf`]'s cards.
#[allow(clippy::too_many_arguments)]
fn episode_card(
    ui: &mut Ui,
    images: &mut ImageCache,
    episode: &BaseItemDto,
    next: bool,
    selected: bool,
    still_h: f32,
    name_h: f32,
    line_h: f32,
    overview_h: f32,
) -> EpisodeCardDrawn {
    let tokens = theme::tokens_of(ui);
    let height = still_h + EPISODE_TEXT_GAP + name_h + EPISODE_LINE_GAP + EPISODE_OVERVIEW_ROWS as f32 * overview_h;
    let (rect, response) = ui.allocate_exact_size(vec2(EPISODE_W, height), Sense::click());
    let title = episode_title(episode);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
    let still = Rect::from_min_size(rect.min, vec2(EPISODE_W, still_h));
    image::show_item(
        ui,
        images,
        still,
        landscape_image(episode).as_ref(),
        episode,
        image::RADIUS,
    );
    if response.hovered() && ui.rect_contains_pointer(still) {
        image::dim(ui, still, image::RADIUS);
    }
    let mut play = None;
    if next {
        ui.painter().rect_stroke(
            still,
            CornerRadius::same(image::RADIUS),
            Stroke::new(EPISODE_RING, tokens.brand),
            StrokeKind::Inside,
        );
        if let Some(fraction) = card::progress(episode) {
            card::progress_bar(ui, still, fraction);
        }
        let centre = still.center();
        ui.painter().circle_filled(centre, DISC_RADIUS, tokens.brand);
        round_button::glyph(ui, centre, ICON_PLAY_ARROW, DISC_ICON, tokens.brand_foreground);
        let disc = ui.interact(
            Rect::from_center_size(centre, vec2(2. * DISC_RADIUS, 2. * DISC_RADIUS)),
            response.id.with("play"),
            Sense::click(),
        );
        disc.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, tr!("item-play-episode", episode = title.as_str()))
        });
        if disc.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        play = Some(disc);
    }
    if selected {
        focus::ring(ui, still, image::RADIUS as f32, focus::Place::Inside);
    }
    // "2. The Long Tide", its length (or what's left) at the card's right end.
    let length = next
        .then(|| hero::time_left(episode, episode.run_time_ticks))
        .flatten()
        .or_else(|| episode.run_time_ticks.map(runtime_text))
        .unwrap_or_default();
    let length_font = text::font(ui, "xs");
    let length_w = ui
        .painter()
        .layout_no_wrap(length.clone(), length_font.clone(), tokens.ink_muted)
        .size()
        .x;
    let title_rect = Rect::from_min_size(
        pos2(rect.left(), still.bottom() + EPISODE_TEXT_GAP),
        vec2(EPISODE_W - length_w - EPISODE_GAP, name_h),
    );
    truncated(ui, title_rect, &title, text::font(ui, "base"), tokens.ink);
    if !length.is_empty() {
        ui.painter().text(
            pos2(rect.right(), title_rect.top() + (name_h - line_h) / 2.),
            Align2::RIGHT_TOP,
            length,
            length_font,
            tokens.ink_muted,
        );
    }
    let overview = match crate::spoilers::hides(ui.ctx(), episode) {
        true => String::new(),
        false => episode.overview.clone().unwrap_or_default(),
    };
    if !overview.is_empty() {
        let rect = Rect::from_min_size(
            pos2(rect.left(), title_rect.bottom() + EPISODE_LINE_GAP),
            vec2(EPISODE_W, EPISODE_OVERVIEW_ROWS as f32 * overview_h),
        );
        paragraph(ui, rect, &overview, text::font(ui, "sm"), tokens.ink_muted);
    }
    EpisodeCardDrawn { card: response, play }
}

/// What [`episode_card`] drew: the card (a click opens the episode) and its play disc.
struct EpisodeCardDrawn {
    card: Response,
    play: Option<Response>,
}

/// The card's title: its number and name, or its name where Jellyfin only numbered it
/// "Episode 3".
fn episode_title(episode: &BaseItemDto) -> String {
    match episode.index_number {
        Some(number) if !is_placeholder_episode_name(&episode.name) => format!("{number}. {}", episode.name),
        _ => episode.name.clone(),
    }
}

/// `text` on one line at `rect`'s top left, cut with … past the rectangle.
fn truncated(ui: &Ui, rect: Rect, text: &str, font: egui::FontId, color: egui::Color32) {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping::truncate_at_width(rect.width());
    job.wrap.max_rows = 1;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(rect.min, galley, color);
}

/// `text` at `rect`'s top left in at most as many lines as fit, ending in … where it's cut.
fn paragraph(ui: &Ui, rect: Rect, text: &str, font: egui::FontId, color: egui::Color32) {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = EPISODE_OVERVIEW_ROWS;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(rect.min, galley, color);
}

/// What the More sheet can be asked for.
pub(super) enum SheetChoice {
    Action(ItemAction),
    Version(usize),
}

/// One row of the More sheet.
#[derive(Clone, Copy)]
enum SheetEntry {
    Action(ItemAction),
    Version(usize),
}

/// More's bottom sheet: the item's actions in three groups (playing it, keeping track of it, the
/// file), and a group of versions when it has more than one. Returns what was picked, or `None`
/// while it's closed.
#[allow(clippy::too_many_arguments)]
pub(super) fn more_sheet(
    ctx: &egui::Context,
    id: Id,
    data: &ItemData,
    version: usize,
    download: &DownloadLook,
    can_search_subtitles: bool,
) -> Option<SheetChoice> {
    let groups = sheet_groups(data, can_search_subtitles);
    if groups.is_empty() {
        return None;
    }
    let tokens = theme::tokens(&ctx.global_style().visuals);
    let item = &data.item;
    let detail = sheet_detail(data, version);
    let sources = &item.media_sources;
    let current = version.min(sources.len().saturating_sub(1));
    // The first arrow or Tab pressed with nothing focused puts the keyboard on the first row, so
    // arrows and Enter pick a row as the menu it replaced did. Not on opening: a tap would show
    // the keyboard's ring on a phone that has no keyboard.
    let mut focus_first = ctx.memory(|memory| memory.focused()).is_none()
        && ctx.input(|input| {
            [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Tab]
                .into_iter()
                .any(|key| input.key_pressed(key))
        });
    if focus_first {
        // That press lands on the first row rather than also moving past it.
        ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
    }
    let chosen = sheet::show_detailed(
        ctx,
        id,
        Some(item.name.as_str()),
        Some(detail.as_str()),
        SHEET_PAD,
        SHEET_PAD,
        |ui| {
            let mut chosen = None;
            for (group, entries) in groups.iter().enumerate() {
                if group > 0 {
                    sheet::separator(ui, SHEET_PAD, tokens.surface_border);
                }
                for entry in entries {
                    if row(
                        ui,
                        data,
                        *entry,
                        current,
                        version,
                        download,
                        &mut chosen,
                        &mut focus_first,
                    ) {
                        ui.ctx().request_repaint();
                    }
                }
            }
            ui.add_space(6.);
            chosen
        },
    );
    chosen.flatten()
}

/// One of [`more_sheet`]'s rows; returns whether it was picked, and sets `chosen`. `focus_first`
/// puts egui's focus on the first row drawn (the sheet's keyboard starts there), once.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    data: &ItemData,
    entry: SheetEntry,
    current: usize,
    version: usize,
    download: &DownloadLook,
    chosen: &mut Option<SheetChoice>,
    focus_first: &mut bool,
) -> bool {
    let tokens = theme::tokens_of(ui);
    let item = &data.item;
    let (icon, name, on, note, danger) = match entry {
        SheetEntry::Action(ItemAction::PlayFromStart) => (ICON_REPLAY, tr!("item-from-start"), None, None, false),
        SheetEntry::Action(ItemAction::Shuffle) => (ICON_SHUFFLE, tr!("item-shuffle"), None, None, false),
        SheetEntry::Action(ItemAction::Trailer) => {
            let icon = match item.local_trailer_count.unwrap_or(0) > 0 {
                true => ICON_MOVIE,
                false => ICON_OPEN_IN_NEW,
            };
            (icon, tr!("item-trailer"), None, None, false)
        }
        SheetEntry::Action(ItemAction::TogglePlayed) => {
            let played = is_played(item);
            let icon = match played {
                true => ICON_CHECK_CIRCLE,
                false => ICON_CHECK.outlined(),
            };
            let name = match played {
                true => tr!("item-sheet-mark-unwatched"),
                false => tr!("item-sheet-mark-watched"),
            };
            (icon, name, Some(played), None, false)
        }
        SheetEntry::Action(ItemAction::ToggleFavorite) => {
            let favorite = is_favorite(item);
            let name = match favorite {
                true => tr!("item-sheet-remove-favorite"),
                false => tr!("item-sheet-add-favorite"),
            };
            (ICON_FAVORITE, name, Some(favorite), None, false)
        }
        SheetEntry::Action(ItemAction::AddToPlaylist) => {
            (ICON_PLAYLIST_ADD, tr!("item-sheet-add-to-playlist"), None, None, false)
        }
        SheetEntry::Action(ItemAction::Download) => {
            let note = download_size(data, version);
            (download.icon, download.short.clone(), download.on, note, false)
        }
        SheetEntry::Action(ItemAction::SearchSubtitles) => {
            (ICON_SUBTITLES, tr!("item-sheet-search-subtitles"), None, None, false)
        }
        SheetEntry::Action(ItemAction::SyncSubtitles) => {
            (ICON_SYNC, tr!("item-sheet-sync-subtitles"), None, None, false)
        }
        SheetEntry::Action(ItemAction::MediaInfo) => (ICON_INFO, tr!("item-media-info"), None, None, false),
        SheetEntry::Action(ItemAction::EditPlaylist) => (ICON_EDIT, tr!("item-sheet-edit-playlist"), None, None, false),
        SheetEntry::Action(ItemAction::DeletePlaylist) => {
            (ICON_DELETE, tr!("item-sheet-delete-playlist"), None, None, true)
        }
        // Only the versions are offered as themselves; a row is never another action.
        SheetEntry::Action(_) => (ICON_MORE_HORIZ, tr!("item-more"), None, None, false),
        SheetEntry::Version(index) => {
            let source = &item.media_sources[index];
            let note = source.run_time_ticks.map(runtime_text);
            (
                ICON_LAYERS,
                version_label(source, index),
                Some(index == current),
                note,
                false,
            )
        }
    };
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, SHEET_ROW_H), Sense::click());
    match on {
        Some(on) => response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name.as_str())),
        None => response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.as_str())),
    }
    if std::mem::take(focus_first) {
        response.request_focus();
    }
    let focused = ui.memory(|memory| memory.focused()) == Some(response.id);
    if response.is_pointer_button_down_on() || response.hovered() || focused {
        ui.painter()
            .rect_filled(rect, tokens.radius_control, tokens.inset_hover);
    }
    if focused {
        focus::ring(ui, rect, tokens.radius_control as f32, focus::Place::Inside);
    }
    let lit = on == Some(true);
    let icon_color = match (lit, danger) {
        (true, _) => tokens.brand,
        (_, true) => tokens.danger,
        _ => tokens.ink_muted,
    };
    round_button::glyph(
        ui,
        pos2(rect.left() + 12., rect.center().y),
        icon,
        SHEET_ROW_ICON,
        icon_color,
    );
    let color = match danger {
        true => tokens.danger,
        false => tokens.ink,
    };
    ui.painter().text(
        pos2(rect.left() + 44., rect.center().y),
        Align2::LEFT_CENTER,
        name,
        text::font(ui, "base"),
        color,
    );
    if let Some(note) = note.filter(|note| !note.is_empty()) {
        ui.painter().text(
            pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            note,
            text::font(ui, "sm"),
            tokens.ink_muted,
        );
    }
    if response.clicked() {
        *chosen = Some(match entry {
            SheetEntry::Action(action) => SheetChoice::Action(action),
            SheetEntry::Version(index) => SheetChoice::Version(index),
        });
        true
    } else {
        false
    }
}

/// The item's actions in the sheet's groups, in order: playing it (From start, Shuffle, Trailer),
/// keeping track of it (Watched, Favorite, a playlist, and a playlist's editing), the file
/// (Download, subtitles, Media info), then its versions where it has more than one.
fn sheet_groups(data: &ItemData, can_search_subtitles: bool) -> Vec<Vec<SheetEntry>> {
    let item = &data.item;
    let offered = item_actions(item, data.up_next.as_ref(), can_search_subtitles);
    let more = more_actions(item, can_search_subtitles, true);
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

/// What the sheet's header says at its right: `1995 · 2h 50m`, a show's year and seasons.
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
    parts.join(" · ")
}

/// The size of the version the page shows, for Download's note.
fn download_size(data: &ItemData, version: usize) -> Option<String> {
    let sources = &data.item.media_sources;
    let seen = sources.get(version.min(sources.len().saturating_sub(1)))?.size?;
    Some(downloads::bytes(seen.max(0) as u64))
}
