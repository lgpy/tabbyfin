//! The item page's shelves under its children: chapters, cast & crew, extras and "More like
//! this". Each returns its rectangle, for the cursor scrolling it into view.

use egui::{Rect, RichText, Ui};
use jellyfin::models::BaseItemDto;

use super::{
    Asked, COMPACT_CARD_GAP, COMPACT_CARD_SCALE, COMPACT_FACE, ItemData, SHELF_TITLE_GAP, SPOTLIGHT_FACE,
    SPOTLIGHT_FACE_GAP, SPOTLIGHT_POSTER_SCALE, SPOTLIGHT_SIMILAR_GAP, chapters,
};
use crate::browse::Cursor;
use crate::downloads::Downloads;
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::nav::Route;
use crate::theme::{self, text};
use crate::widgets::text::CARD_GAP;
use crate::widgets::{card, menu, shelf};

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

/// The item's directors, writers and studios, each row's name and the names, leaving out the
/// rows with nothing in them: Spotlight's crew line and a phone's rows under the synopsis.
pub(super) fn crew(item: &BaseItemDto) -> Vec<(String, String)> {
    let people = |kind: &str| -> String {
        item.people
            .iter()
            .filter(|person| person.kind.as_deref() == Some(kind))
            .map(|person| person.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let studios = item
        .studios
        .iter()
        .map(|studio| studio.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    [
        (tr!("item-director"), people("Director")),
        (tr!("item-writers"), people("Writer")),
        (tr!("item-studio"), studios),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .collect()
}

/// Spotlight's crew line under *Cast & crew*: each row's name in `ink_muted`, then the names in
/// `ink`, at `sm`, 32 between rows, wrapping where the window is narrow.
fn crew_line(ui: &mut Ui, rows: &[(String, String)]) {
    let tokens = theme::tokens_of(ui);
    let font = text::font(ui, "sm");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0., 4.);
        for (index, (name, names)) in rows.iter().enumerate() {
            if index > 0 {
                ui.add_space(32.);
            }
            ui.label(RichText::new(name).font(font.clone()).color(tokens.ink_muted));
            ui.add_space(8.);
            ui.label(RichText::new(names).font(font.clone()).color(tokens.ink));
        }
    });
    ui.add_space(6.);
}

/// The people shelf: each one's photo or initials, role and job, opening their page. On
/// Spotlight the crew line ([`crew`]) sits between its title and the faces.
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
    // Spotlight shows round faces 88 across, 116 apart; a phone's are smaller, closer together.
    let compact = crate::layout::compact(ui.ctx());
    let (face, gap) = match compact {
        true => (COMPACT_FACE, COMPACT_CARD_GAP / 2.),
        false => (SPOTLIGHT_FACE, SPOTLIGHT_FACE_GAP),
    };
    // A phone lists the crew under its synopsis instead.
    let rows = if compact { Vec::new() } else { crew(&data.item) };
    shelf::shelf_with_line(
        ui,
        "people",
        &tr!("item-cast-and-crew"),
        |ui| {
            if !rows.is_empty() {
                crew_line(ui, &rows);
            }
        },
        gap,
        SHELF_TITLE_GAP,
        0.,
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
    // Spotlight's posters are 112 wide, 18 apart; a phone's are smaller, so three and a bit show
    // across.
    let (scale, gap) = match crate::layout::compact(ui.ctx()) {
        true => (COMPACT_CARD_SCALE, COMPACT_CARD_GAP),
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
