//! The item page's shelves: chapters, cast & crew, extras and "More like this".

use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ChapterInfo, ImageType};
use jellyfin::{ImageRequest, Ticks};
use rune::{El, SurfaceFit, Tx, col, el, icon, row, text};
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
use crate::ui::{
    LANDSCAPE_W, POSTER_W, SIDE, Shape, Shelf, ShelfScroll, icons, item_card, item_picture, picture, place_key, shelf,
};

/// Chapters and extras: landscape cards 260 wide.
const CARD_H: f32 = 146.;
const CARD_GAP: f32 = 16.;
/// The chapters' strip, with pictures and without, and the gap between two of them.
const STRIP_H: f32 = 148.;
const STRIP_BARE_H: f32 = 40.;
const STRIP_GAP: f32 = 2.;
/// The strip is for chapters at least this wide on average.
const SEGMENT_MIN_MEAN: f32 = 44.;
/// Cast: round faces 88 across in 120-wide cells, 10 apart.
const FACE: f32 = 88.;
const FACE_CELL: f32 = 120.;
const FACE_GAP: f32 = 10.;
/// Similar items: posters 137 wide, 18 apart.
const POSTER_SCALE: f32 = 137. / POSTER_W;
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

/// The chapters: the whole film as one strip, each as wide as it is long, with a line where it was
/// left. Chosen, the item plays from there with the page's version. With too many to tell apart
/// they're a row of cards.
pub(super) fn chapters_shelf(
    scene: Scene,
    data: &ItemData,
    runtime: Option<Ticks>,
    scroll: &ShelfScroll,
    section: usize,
) -> Option<El> {
    let chapters = chapters(&data.item);
    if chapters.is_empty() {
        return None;
    }
    let width = (scene.width - 2. * SIDE).max(1.);
    if width / chapters.len() as f32 >= SEGMENT_MIN_MEAN {
        return Some(chapter_strip(scene, data, chapters, runtime, width, section));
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

/// Where each chapter starts and ends along a strip `width` wide, from their start times and the
/// film's length.
fn segments(starts: &[i64], runtime: Option<i64>, width: f32) -> Vec<(f32, f32)> {
    let last = starts.last().copied().unwrap_or(0);
    // Without a length that makes sense, the last chapter is as long as the others are on average.
    let end = runtime
        .filter(|&runtime| runtime > last)
        .unwrap_or_else(|| last + (last / starts.len().max(2) as i64).max(1));
    let along = |ticks: i64| (ticks.max(0) as f64 / end as f64) as f32 * width;
    (0..starts.len())
        .map(|index| {
            let from = if index == 0 { 0. } else { along(starts[index]) };
            (from, starts.get(index + 1).map_or(width, |&next| along(next)))
        })
        .collect()
}

fn chapter_strip(
    scene: Scene,
    data: &ItemData,
    chapters: &[ChapterInfo],
    runtime: Option<Ticks>,
    width: f32,
    section: usize,
) -> El {
    let look = scene.look;
    let starts: Vec<i64> = chapters.iter().map(|chapter| chapter.start_position_ticks.0).collect();
    let runtime = runtime.map(|ticks| ticks.0);
    let places = segments(&starts, runtime, width);
    let pictured = chapters.iter().any(|chapter| chapter.image_tag.is_some());
    let height = if pictured { STRIP_H } else { STRIP_BARE_H };
    let left_at = item_menu::progress(&data.item).map(|fraction| fraction * width);
    let count = chapters.len();
    let mut strip = el().w(width).h(height);
    let mut names = el().w(width).h(look.line(theme::SM) + look.line(theme::XS) + 2.);
    for (index, (chapter, &(from, to))) in chapters.iter().zip(&places).enumerate() {
        let name = chapter_name(index, chapter);
        let start = chapter.start_position_ticks;
        let time = timestamp(start.into());
        let w = (to - from - if index + 1 < count { STRIP_GAP } else { 0. }).max(1.);
        let seen = left_at.is_some_and(|left| to <= left);
        let first = if index == 0 { theme::RADIUS } else { 0. };
        let last = if index + 1 == count { theme::RADIUS } else { 0. };
        let corners = [first, last, last, first];
        let request = chapter.image_tag.clone().map(|tag| {
            ImageRequest {
                index: Some(index as u32),
                ..ImageRequest::new(&data.item.id, ImageType::Chapter, Some(tag))
            }
            .fill_width((2. * w.max(height * 16. / 9.)).ceil() as u32)
        });
        let mut still = el()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .corners(corners)
            .opacity(if seen { 0.42 } else { 1. });
        if let Some(image) = request.and_then(|request| scene.pictures.get(&request)) {
            still = still.pixels_fit(image.pixels(), SurfaceFit::Fill);
        } else if seen {
            still = still.fill(look.brand);
        }
        strip = strip.child(
            el().key(place_key(Position { section, index }))
                .pin(Some(from), Some(0.), None, None)
                .size(w, height)
                .corners(corners)
                .fill(look.inset_hover)
                .hover_group()
                .role("button")
                .label(format!("{name}, {time}"))
                .help(format!("{name}, {time}"))
                .focusable(true)
                .press_on_return()
                .focus_ring(2.5, 2., look.brand)
                .cursor(rune::Cursor::Pointer)
                .on_press(move |state: &mut State| super::play_page(state, Some(start)))
                .child(still)
                .child(
                    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                        .corners(corners)
                        .fill(look.ink.alpha(0.16))
                        .group_opacity(0., 1.),
                ),
        );
        // The number where the name has no room, and nothing where that hasn't either.
        let words = if w >= look.grown(92.) {
            name
        } else {
            (index + 1).to_string()
        };
        if w >= look.grown(34.) {
            names = names.child(
                col()
                    .pin(Some(from + 2.), Some(0.), None, None)
                    .w(w - 6.)
                    .gap(1.)
                    .child(
                        text(words)
                            .font(look.text(theme::SM))
                            .color(look.ink)
                            .truncate()
                            .w_full(),
                    )
                    .child(text(time).font(look.text(theme::XS)).color(look.ink_muted).nowrap()),
            );
        }
    }
    if let Some(left) = left_at {
        strip = strip.child(
            el().key("left-at")
                .pin(Some(left - 1.5), Some(-8.), None, None)
                .size(3., height + 16.)
                .radius(1.5)
                .fill(look.brand),
        );
    }
    col()
        .key("shelf-chapters")
        .w_full()
        .px(SIDE)
        .child(text(tr!("item-chapters")).font(look.medium(theme::XL)).color(look.ink))
        .child(strip.mt(18.))
        .child(names.mt(12.))
        .pb(20.)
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
pub(super) fn people_shelf(
    scene: Scene,
    data: &ItemData,
    scroll: &ShelfScroll,
    section: usize,
    width: f32,
) -> Option<El> {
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
            width,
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
        let request = landscape_image(extra);
        let (title, subtitle) = card_text(extra);
        let mut image = item_picture(scene, extra, request.as_ref(), LANDSCAPE_W, CARD_H, theme::RADIUS);
        if let Some(fraction) = item_menu::progress(extra) {
            image = image.child(crate::ui::progress_bar(look, fraction, LANDSCAPE_W - 20., 5.).pin(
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
pub(super) fn similar_shelf(
    scene: Scene,
    data: &ItemData,
    scroll: &ShelfScroll,
    section: usize,
    width: f32,
) -> Option<El> {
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
            width,
            gap: SIMILAR_GAP,
        },
        cards,
    ))
}

#[cfg(test)]
mod tests {
    use super::segments;

    /// A chapter takes as much of the strip as it does of the film, the first from the very start
    /// and the last to the very end, whatever the server says about the film's length.
    #[test]
    fn chapters_are_as_wide_as_they_are_long() {
        assert_eq!(
            segments(&[0, 25, 75], Some(100), 200.),
            [(0., 50.), (50., 150.), (150., 200.)]
        );
        assert_eq!(segments(&[5, 50], Some(100), 100.)[0].0, 0., "it starts at the start");
        for runtime in [None, Some(0), Some(60)] {
            let places = segments(&[0, 30, 60], runtime, 100.);
            assert_eq!(places[2].1, 100.);
            assert!(places.iter().all(|(from, to)| to > from), "{places:?}");
        }
    }
}
