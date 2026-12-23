//! The item page's shelves: chapters, cast & crew, extras and "More like this".

use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ChapterInfo, ImageType};
use rune::{El, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::Position;
use tabbyfin_core::item_menu;
use tabbyfin_engine::item_menu::is_played;
use tabbyfin_engine::playback::PlayOptions;
use tabbyfin_i18n::item_text::{card_text, kind_label, landscape_image, timestamp};
use tabbyfin_i18n::tr;

use super::ItemPage;
use super::data::ItemData;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{LANDSCAPE_W, POSTER_W, Shape, Shelf, ShelfScroll, icons, item_card, picture, place_key, shelf};

/// Chapters and extras: landscape cards 260 wide.
const CARD_H: f32 = 146.;
const CARD_GAP: f32 = 16.;
/// Cast: round faces 88 across in 108-wide cells, 8 apart.
const FACE: f32 = 88.;
const FACE_CELL: f32 = 108.;
const FACE_GAP: f32 = 8.;
/// Similar items: posters 112 wide, 18 apart.
const POSTER_SCALE: f32 = 112. / POSTER_W;
const SIMILAR_GAP: f32 = 18.;

/// The chapters worth a shelf: a playable item's, when it has more than one.
pub(super) fn chapters(item: &BaseItemDto) -> &[ChapterInfo] {
    let playable = matches!(
        item.kind,
        BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video
    );
    if playable && item.chapters.len() > 1 {
        &item.chapters
    } else {
        &[]
    }
}

/// The chapters shelf: their image, name and start, or short text tiles when none has an image.
/// Chosen, the item plays from there with the page's version.
pub(super) fn chapters_shelf(scene: Scene, data: &ItemData, scroll: &ShelfScroll, section: usize) -> Option<El> {
    let chapters = chapters(&data.item);
    if chapters.is_empty() {
        return None;
    }
    let any_image = chapters.iter().any(|chapter| chapter.image_tag.is_some());
    let look = scene.look;
    let cards = chapters.iter().enumerate().map(|(index, chapter)| {
        let at = Position { section, index };
        let name = chapter_name(index, chapter);
        let start = chapter.start_position_ticks;
        if any_image {
            chapter_card(scene, data, index, chapter, name, at)
        } else {
            let glyph = text((index + 1).to_string())
                .font(look.text(theme::XXL))
                .color(look.ink_muted)
                .w(34.)
                .shrink_by(0.)
                .align(rune::Align::Center);
            row()
                .key(place_key(at))
                .h(64.)
                .px(12.)
                .gap(12.)
                .items_center()
                .radius(theme::RADIUS)
                .fill(look.inset)
                .hover_fill(look.inset_hover)
                .role("button")
                .label(name.clone())
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 2., look.brand)
                .cursor(rune::Cursor::Pointer)
                .on_press(move |state: &mut State| super::play_page(state, Some(start)))
                .child(glyph)
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(2.)
                        .child(
                            text(name)
                                .font(look.text(theme::SM))
                                .color(look.ink)
                                .truncate()
                                .w_full(),
                        )
                        .child(
                            text(timestamp(start.into()))
                                .font(look.text(theme::XS))
                                .color(look.ink_muted),
                        ),
                )
        }
    });
    Some(shelf(
        scene,
        Shelf {
            key: "shelf-chapters",
            title: tr!("item-chapters"),
            link: None,
            scroll,
            width: scene.width,
            gap: CARD_GAP,
        },
        cards,
    ))
}

fn chapter_card(scene: Scene, data: &ItemData, index: usize, chapter: &ChapterInfo, name: String, at: Position) -> El {
    let look = scene.look;
    let request = chapter.image_tag.clone().map(|tag| ImageRequest {
        index: Some(index as u32),
        ..ImageRequest::new(&data.item.id, ImageType::Chapter, Some(tag))
    });
    let mut image = picture(scene, request.as_ref(), LANDSCAPE_W, CARD_H, theme::RADIUS);
    if request.is_none() {
        image = image.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .center()
                .child(icon(&icons::HIDE_IMAGE, 34.).color(look.ink_muted)),
        );
    }
    let start = chapter.start_position_ticks;
    col()
        .key(place_key(at))
        .w(LANDSCAPE_W)
        .shrink_by(0.)
        .gap(4.)
        .hover_group()
        .role("button")
        .label(name.clone())
        .focusable(true)
        .press_on_return()
        .focus_ring(2.5, 2., look.brand)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |state: &mut State| super::play_page(state, Some(start)))
        .child(image)
        .child(
            text(name)
                .font(look.text(theme::SM))
                .color(look.ink)
                .truncate()
                .w_full(),
        )
        .child(
            text(timestamp(start.into()))
                .font(look.text(theme::XS))
                .color(look.ink_muted),
        )
}

/// A chapter's name, or its number when it has none.
fn chapter_name(index: usize, chapter: &ChapterInfo) -> String {
    chapter
        .name
        .clone()
        .unwrap_or_else(|| tr!("widget-chapter-number", number = (index + 1)))
}

/// The cast and crew shelf: each one's photo or initials, role and job, opening their page.
pub(super) fn people_shelf(scene: Scene, data: &ItemData, scroll: &ShelfScroll, section: usize) -> Option<El> {
    if data.item.people.is_empty() {
        return None;
    }
    let cards = data
        .item
        .people
        .iter()
        .enumerate()
        .map(|(index, person)| face(scene, person, Position { section, index }));
    Some(shelf(
        scene,
        Shelf {
            key: "shelf-cast",
            title: tr!("item-cast-and-crew"),
            link: None,
            scroll,
            width: scene.width,
            gap: FACE_GAP,
        },
        cards,
    ))
}

/// A cast or crew member: their photo in a circle or their initials on their pastel, their name
/// and part under it.
fn face(scene: Scene, person: &BaseItemPerson, at: Position) -> El {
    let look = scene.look;
    let request = person
        .primary_image_tag
        .clone()
        .map(|tag| ImageRequest::new(&person.id, ImageType::Primary, Some(tag)));
    let photo = if request.is_some() {
        picture(scene, request.as_ref(), FACE, FACE, FACE / 2.)
    } else {
        let initials: String = person
            .name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect();
        el().size(FACE, FACE)
            .center()
            .radius(FACE / 2.)
            .fill(theme::avatar(&person.name))
            .child(text(initials).font(look.text(theme::XL)).color(theme::avatar_ink()))
    };
    let part = match (&person.role, person.kind.as_deref()) {
        (Some(role), _) if !role.is_empty() => role.clone(),
        (_, Some("Actor") | None) => String::new(),
        (_, Some(kind)) => kind_label(kind),
    };
    let line = |words: String, size, ink| text(words).font(look.text(size)).color(ink).truncate().max_w(FACE_CELL);
    let opened = BaseItemDto {
        id: person.id.clone(),
        name: person.name.clone(),
        kind: BaseItemKind::Person,
        ..Default::default()
    };
    col()
        .key(place_key(at))
        .w(FACE_CELL)
        .shrink_by(0.)
        .gap(4.)
        .items_center()
        .hover_group()
        .role("button")
        .label(person.name.clone())
        .focusable(true)
        .press_on_return()
        .focus_ring(2.5, 2., look.brand)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| state.open_item(&opened, tx))
        .child(photo)
        .child(line(person.name.clone(), theme::SM, look.ink))
        .child(line(part, theme::XS, look.ink_muted))
}

/// Trailers and extras, played from the start when chosen.
pub(super) fn extras_shelf(scene: Scene, data: &ItemData, scroll: &ShelfScroll, section: usize) -> Option<El> {
    if data.extras.is_empty() {
        return None;
    }
    let cards = data.extras.iter().enumerate().map(|(index, extra)| {
        let at = Position { section, index };
        let look = scene.look;
        let hidden = scene.hides(extra);
        let request = landscape_image(extra).filter(|_| !hidden);
        let (title, subtitle) = card_text(extra);
        let mut image = picture(scene, request.as_ref(), LANDSCAPE_W, CARD_H, theme::RADIUS);
        if let Some(fraction) = item_menu::progress(extra) {
            image = image.child(crate::ui::progress_bar(fraction, LANDSCAPE_W - 20., 5.).pin(
                Some(10.),
                None,
                None,
                Some(10.),
            ));
        }
        if is_played(extra) {
            image = image.child(
                el().pin(None, Some(8.), Some(8.), None)
                    .size(16., 16.)
                    .center()
                    .shrink_by(0.)
                    .radius(8.)
                    .fill(look.brand)
                    .child(icon(&icons::CHECK, 12.).color(look.brand_foreground)),
            );
        }
        let opened = extra.clone();
        col()
            .key(place_key(at))
            .w(LANDSCAPE_W)
            .shrink_by(0.)
            .gap(4.)
            .hover_group()
            .role("button")
            .label(title.clone())
            .focusable(true)
            .press_on_return()
            .focus_ring(2.5, 2., look.brand)
            .cursor(rune::Cursor::Pointer)
            .on_press(move |state: &mut State| {
                if let Some((_, _, services)) = state.page_mut::<ItemPage>() {
                    services.play(&opened, PlayOptions::default());
                }
            })
            .child(image)
            .child(
                text(title)
                    .font(look.text(theme::SM))
                    .color(look.ink)
                    .truncate()
                    .w_full(),
            )
            .children((!subtitle.is_empty()).then(|| {
                text(subtitle)
                    .font(look.text(theme::XS))
                    .color(look.ink_muted)
                    .truncate()
                    .w_full()
            }))
    });
    Some(shelf(
        scene,
        Shelf {
            key: "shelf-extras",
            title: tr!("item-extras"),
            link: None,
            scroll,
            width: scene.width,
            gap: CARD_GAP,
        },
        cards,
    ))
}

/// "More like this": posters opening their pages, with the item menu.
pub(super) fn similar_shelf(scene: Scene, data: &ItemData, scroll: &ShelfScroll, section: usize) -> Option<El> {
    if data.similar.is_empty() {
        return None;
    }
    let cards = data.similar.iter().enumerate().map(|(index, item)| {
        let at = Position { section, index };
        crate::ui::menu_anchor(
            item_card(scene, item, Shape::Poster, POSTER_SCALE, at),
            crate::browse::item_menu::item_menu(item),
        )
    });
    Some(shelf(
        scene,
        Shelf {
            key: "shelf-similar",
            title: tr!("item-more-like-this"),
            link: None,
            scroll,
            width: scene.width,
            gap: SIMILAR_GAP,
        },
        cards,
    ))
}
