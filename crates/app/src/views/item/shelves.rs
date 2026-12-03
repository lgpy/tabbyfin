//! The item page's shelves under its children: chapters, cast & crew, extras and "More like
//! this". Each returns its rectangle, for the cursor scrolling it into view.

use egui::{Rect, Ui};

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

/// The room a phone's round face has either side in its 84-wide cell (`card::person_round`);
/// the cast shelf starts the cell that far out of the page's margin, so the first face is flush.
const COMPACT_FACE_ROOM: f32 = 10.;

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
    shelf::shelf_with_gaps(
        ui,
        "chapters",
        &tr!("item-chapters"),
        CARD_GAP,
        SHELF_TITLE_GAP,
        0.,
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
    // as the picked mockup has them, the first face flush with the page's margin.
    let compact = crate::layout::compact(ui.ctx());
    let (face, gap, padding) = match compact {
        true => (COMPACT_FACE, 0., -COMPACT_FACE_ROOM),
        false => (SPOTLIGHT_FACE, SPOTLIGHT_FACE_GAP, 0.),
    };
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
                let response = card::person_round(ui, images, person, face, is_selected);
                if is_selected && moved {
                    response.scroll_to_me(None);
                }
                if response.clicked() {
                    asked.open = Some(Route::Person {
                        id: person.id.clone(),
                        name: person.name.clone(),
                    });
                }
            }
        },
    )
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
    shelf::shelf_with_gaps(
        ui,
        "extras",
        &tr!("item-extras"),
        crate::widgets::text::CARD_GAP,
        SHELF_TITLE_GAP,
        // The page already insets its content.
        0.,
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
    shelf::shelf_with_gaps(
        ui,
        "similar",
        &tr!("item-more-like-this"),
        gap,
        SHELF_TITLE_GAP,
        0.,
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
}
