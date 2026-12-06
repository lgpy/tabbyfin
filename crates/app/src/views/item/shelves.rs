//! The item page's shelves under its children: chapters, cast & crew, extras and "More like
//! this". Each returns its rectangle, for the cursor scrolling it into view.

use egui::{Rect, Ui, UiBuilder, pos2};

use super::{
    Asked, COMPACT_FACE, ItemData, SHELF_TITLE_GAP, SPOTLIGHT_FACE, SPOTLIGHT_FACE_GAP, SPOTLIGHT_POSTER_SCALE,
    SPOTLIGHT_SIMILAR_GAP, chapters,
};
use crate::browse::Cursor;
use crate::downloads::Downloads;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::nav::Route;
use crate::widgets::text::CARD_GAP;
use crate::widgets::{card, menu, shelf};

/// Draws a sideways row across the window on a phone, where the page's margins would cut its
/// cards off short of the screen's edge: `add` gets a `Ui` that reaches both edges and the
/// padding its row keeps inside, so the row starts at the margin and scrolls out to the edges, as
/// Home's shelves do. Spotlight's rows stay between the margins (`add` gets the page's `Ui` and
/// no padding), under their arrows. `salt` names the row, so its scroll keeps its place.
pub(super) fn across<R>(ui: &mut Ui, salt: &str, add: impl FnOnce(&mut Ui, f32) -> R) -> R {
    if !crate::layout::compact(ui.ctx()) {
        return add(ui, 0.);
    }
    let side = crate::layout::side(ui.ctx());
    let rect = ui.available_rect_before_wrap();
    let wide = Rect::from_min_max(
        pos2(rect.left() - side, rect.top()),
        pos2(rect.right() + side, rect.bottom()),
    );
    // A child of its own, since a row allocated past the page's margins would widen the page
    // for everything under it; the page takes only the row's height.
    let mut row = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(wide).layout(*ui.layout()));
    let out = add(&mut row, side);
    ui.add_space((row.min_rect().bottom() - rect.top()).max(0.));
    out
}

/// The chapters shelf: their image, name and start, or short text tiles when none of them has an
/// image. Chosen, the item plays from there with the version picked below its title.
pub(super) fn chapters_shelf(
    ui: &mut Ui,
    data: &ItemData,
    section: usize,
    moved: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    asked: &mut Asked,
) -> Rect {
    let chapters = chapters(&data.item);
    let any_image = chapters.iter().any(|chapter| chapter.image_tag.is_some());
    across(ui, "chapters", |ui, padding| {
        shelf::shelf_with_gaps(
            ui,
            "chapters",
            &tr!("item-chapters"),
            CARD_GAP,
            SHELF_TITLE_GAP,
            padding,
            |ui| {
                for (index, chapter) in chapters.iter().enumerate() {
                    let is_selected = cursor.is_selected(section, index);
                    let response = if any_image {
                        card::chapter(ui, images, &data.item.id, index, chapter, is_selected)
                    } else {
                        card::chapter_without_image(ui, index, chapter, is_selected)
                    };
                    if is_selected && moved {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        asked.play_from = Some(chapter.start_position_ticks);
                    }
                }
            },
        )
    })
}

/// The people shelf: each one's photo or initials, role and job, opening their page.
pub(super) fn people_shelf(
    ui: &mut Ui,
    data: &ItemData,
    section: usize,
    moved: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    asked: &mut Asked,
) -> Rect {
    let people = &data.item.people;
    // Spotlight shows round faces 88 across, 116 apart; a phone's are 64 across in 84-wide cells,
    // as the picked mockup has them, the first face flush with the page's margin because its cell
    // starts there.
    let compact = crate::layout::compact(ui.ctx());
    let (face, gap) = match compact {
        true => (COMPACT_FACE, 0.),
        false => (SPOTLIGHT_FACE, SPOTLIGHT_FACE_GAP),
    };
    across(ui, "people", |ui, padding| {
        shelf::shelf_with_gaps(
            ui,
            "people",
            &tr!("item-cast-and-crew"),
            gap,
            SHELF_TITLE_GAP,
            padding,
            |ui| {
                for (index, person) in people.iter().enumerate() {
                    let is_selected = cursor.is_selected(section, index);
                    let response = match compact {
                        true => card::person_round_flush(ui, images, person, face, is_selected),
                        false => card::person_round(ui, images, person, face, is_selected),
                    };
                    if is_selected && moved {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        asked.open = Some(Route::person(&person.id, &person.name, Some(&data.item)));
                    }
                }
            },
        )
    })
}

/// Trailers and extras, played from the start when chosen.
pub(super) fn extras_shelf(
    ui: &mut Ui,
    data: &ItemData,
    section: usize,
    moved: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    asked: &mut Asked,
) -> Rect {
    let extras = &data.extras;
    across(ui, "extras", |ui, padding| {
        shelf::shelf_with_gaps(
            ui,
            "extras",
            &tr!("item-extras"),
            CARD_GAP,
            SHELF_TITLE_GAP,
            padding,
            |ui| {
                for (index, extra) in extras.iter().enumerate() {
                    let is_selected = cursor.is_selected(section, index);
                    let response = card::landscape(ui, images, extra, is_selected);
                    if is_selected && moved {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        asked.extra = Some(extra.clone());
                    }
                }
            },
        )
    })
}

/// "More like this": larger cards, opening their pages, with the item menu.
#[allow(clippy::too_many_arguments)]
pub(super) fn similar_shelf(
    ui: &mut Ui,
    data: &ItemData,
    section: usize,
    moved: bool,
    cursor: &mut Cursor,
    images: &mut ImageCache,
    downloads: &Downloads,
    asked: &mut Asked,
) -> Rect {
    let similar = &data.similar;
    // Spotlight's posters are 112 wide, 18 apart; a phone's are 112 too, 10 apart, so three
    // fill the page's width.
    let (scale, gap) = match crate::layout::compact(ui.ctx()) {
        true => (SPOTLIGHT_POSTER_SCALE, 10.),
        false => (SPOTLIGHT_POSTER_SCALE, SPOTLIGHT_SIMILAR_GAP),
    };
    across(ui, "similar", |ui, padding| {
        shelf::shelf_with_gaps(
            ui,
            "similar",
            &tr!("item-more-like-this"),
            gap,
            SHELF_TITLE_GAP,
            padding,
            |ui| {
                for (index, item) in similar.iter().enumerate() {
                    let is_selected = cursor.is_selected(section, index);
                    let response = card::poster_scaled(ui, images, item, scale, is_selected);
                    if is_selected && moved {
                        response.scroll_to_me(None);
                    }
                    if response.hovered() {
                        asked.hovered = Some(Route::for_item(item));
                    }
                    if response.clicked() {
                        asked.open = Some(Route::for_item(item));
                    }
                    if let Some(action) = menu::item_menu(&response, item, downloads) {
                        asked.menu = Some((action, item.clone()));
                    }
                }
            },
        )
    })
}
