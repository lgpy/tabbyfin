//! A collection's posters and a playlist's entries under an item's hero.

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{El, Tx, col, el, row, text};
use tabbyfin_core::browse::Position;
use tabbyfin_engine::item_menu::{is_playable, is_played};
use tabbyfin_i18n::item_text::{episode_label, poster_image, runtime_text};
use tabbyfin_i18n::tr;

use super::data::{CHILDREN_PAGE, ItemData};
use super::{EntryAction, ItemPage, RowPlay};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    POSTER_H, POSTER_W, SIDE, Shape, card_height, handles, icons, item_card, item_picture, picture, place_key,
};

/// Posters on a collection's page: 112 wide, 21 apart.
const POSTER_SCALE: f32 = 112. / POSTER_W;
const POSTER_GAP: f32 = 21.;
/// A playlist entry's row height and the gap between rows.
const ENTRY_H: f32 = 62.;
const ENTRY_GAP: f32 = 8.;
const ENTRY_IMAGE_W: f32 = 36.;
const ENTRY_IMAGE_H: f32 = 50.;
const ENTRY_NUMBER_W: f32 = 44.;

/// How many collection posters fit across `width`.
pub(super) fn collection_columns(width: f32) -> usize {
    let card = POSTER_W * POSTER_SCALE;
    (((width + POSTER_GAP) / (card + POSTER_GAP)).floor() as usize).max(1)
}

/// A collection's posters as a virtual grid, opening their pages.
pub(super) fn posters(scene: Scene, data: &ItemData, columns: usize, section: usize) -> El {
    let look = scene.look;
    let total = data.children_total();
    let columns = columns.max(1);
    let size = (POSTER_W * POSTER_SCALE, card_height(look, POSTER_H * POSTER_SCALE));
    col()
        .w_full()
        .px(SIDE)
        .gap(POSTER_GAP)
        .virtual_grid_cols(columns)
        .virtual_grid(
            total,
            size,
            move |_: &State, index| std::borrow::Cow::Owned(place_key(Position { section, index })),
            move |state: &State, index| {
                let cell = |browser: &crate::browse::Browser| {
                    let page = browser.page::<ItemPage>()?;
                    Some(page.collection_cell(browser.scene(look), index, section))
                };
                state.browser().and_then(cell).unwrap_or_else(el)
            },
        )
}

impl ItemPage {
    /// One cell of a collection's grid, or a grey placeholder that asks for its page.
    pub(super) fn collection_cell(&self, scene: Scene, index: usize, section: usize) -> El {
        let crate::browse::Load::Loaded(data) = &self.data else {
            return el();
        };
        let look = scene.look;
        let at = Position { section, index };
        if let Some(child) = data.child_at(index) {
            return crate::ui::menu_anchor(
                item_card(scene, child, Shape::Poster, POSTER_SCALE, at),
                crate::browse::item_menu::item_menu(child),
            );
        }
        self.ask_for_page(index);
        el().key(place_key(at))
            .w(POSTER_W * POSTER_SCALE)
            .h(card_height(look, POSTER_H * POSTER_SCALE))
            .shrink_by(0.)
            .child(picture(
                scene,
                None,
                POSTER_W * POSTER_SCALE,
                POSTER_H * POSTER_SCALE,
                theme::RADIUS,
            ))
    }

    /// Notes that a slot's page is on screen and wakes the poll to fetch it.
    pub(super) fn ask_for_page(&self, index: usize) {
        let page = index / CHILDREN_PAGE as usize;
        self.wanted.borrow_mut().insert(page);
        if !self.children_pages_requested.contains(&page) && !self.children_failed.contains(&page) {
            (self.wake)();
        }
    }
}

/// A playlist's entries as full rows, one per line, with place, poster, name, detail, runtime,
/// the Watched toggle and the move/remove handles.
pub(super) fn playlist_rows(scene: Scene, page: &ItemPage, data: &ItemData, section: usize) -> El {
    let look: Look = scene.look;
    let total = data.children_total();
    let mut list = col().w_full().px(SIDE).gap(ENTRY_GAP);
    for index in 0..total {
        let at = Position { section, index };
        let Some(item) = data.child_at(index) else {
            page.ask_for_page(index);
            list = list.child(
                el().key(place_key(at))
                    .w_full()
                    .h(ENTRY_H)
                    .shrink_by(0.)
                    .radius(theme::RADIUS)
                    .fill(look.inset_hover),
            );
            continue;
        };
        list = list.child(playlist_row(scene, data, item, index, total, section));
    }
    list
}

fn playlist_row(scene: Scene, data: &ItemData, item: &BaseItemDto, index: usize, total: usize, section: usize) -> El {
    let look = scene.look;
    let played = is_played(item);
    let at = Position { section, index };
    let key = place_key(at);
    let heading = item.name.clone();
    let detail = entry_detail(item);
    let mut words = col().grow(1.).min_w(0.).gap(2.).child(
        text(heading.clone())
            .font(look.text(theme::BASE))
            .color(look.ink)
            .truncate()
            .w_full(),
    );
    if !detail.is_empty() {
        words = words.child(
            text(detail)
                .font(look.text(theme::XS))
                .color(look.ink_muted)
                .truncate()
                .w_full(),
        );
    }
    let watched = crate::ui::Round::new(
        format!("playlist-watched-{index}"),
        if played {
            &icons::CHECK_CIRCLE
        } else {
            &icons::CHECK_OUTLINE
        },
        tr!("item-watched"),
    )
    .size(32., 18.)
    .on(played)
    .build(look)
    .on_press({
        let id = item.id.clone();
        move |state: &mut State| super::toggle_played(state, id.clone(), !played)
    });
    let remove_label = tr!("widget-remove-from-playlist");
    let moves = handles(
        look,
        &format!("playlist-handles-{index}"),
        index > 0,
        index + 1 < total,
        remove_label,
        move |state, by, _| {
            let action = match by {
                0 => EntryAction::Remove,
                by if by < 0 => EntryAction::Up,
                _ => EntryAction::Down,
            };
            if let Some((page, _, services)) = state.page_mut::<ItemPage>() {
                page.edit_entry(index, action, None, services);
            }
        },
    )
    .group_opacity(0., 1.);
    let from_here = match &data.children_paged {
        Some(paged) if !paged.missing_after(index) => RowPlay::Entries(
            paged.slots[index.min(paged.slots.len())..]
                .iter()
                .flatten()
                .filter(|child| is_playable(child))
                .cloned()
                .collect(),
        ),
        Some(_) => RowPlay::Rest { from: index },
        None => RowPlay::Entries(
            data.children
                .get(index..)
                .map(|entries| entries.iter().filter(|child| is_playable(child)).cloned().collect())
                .unwrap_or_default(),
        ),
    };
    let mut line = row()
        .key(key.clone())
        .w_full()
        .min_h(ENTRY_H)
        .shrink_by(0.)
        .px(10.)
        .gap(12.)
        .items_center()
        .radius(theme::RADIUS)
        .hover_group()
        .group_focus_within(key)
        .hover_fill(look.inset_hover)
        .role("button")
        .label(heading)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., -2., look.brand)
        .cursor(rune::Cursor::Pointer)
        .on_press({
            let item = item.clone();
            move |state: &mut State, tx: &mut Tx| state.open_item(&item, tx)
        })
        .child(
            text((index + 1).to_string())
                .font(look.text(theme::SM))
                .color(look.ink_muted)
                .w(ENTRY_NUMBER_W)
                .shrink_by(0.)
                .align(rune::Align::Center),
        )
        .child(item_picture(
            scene,
            item,
            poster_image(item).as_ref(),
            ENTRY_IMAGE_W,
            ENTRY_IMAGE_H,
            6.,
        ))
        .child(words);
    if let Some(ticks) = item.run_time_ticks.filter(|ticks| ticks.0 > 0) {
        line = line.child(
            text(runtime_text(ticks))
                .font(look.text(theme::SM))
                .color(look.ink_muted)
                .nowrap(),
        );
    }
    line = line.child(watched).child(moves);
    crate::ui::menu_anchor(line, super::row_menu(item.clone(), from_here))
}

/// A playlist entry's line under its name: its year and genres, or its episode label.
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
