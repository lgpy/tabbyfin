//! The item page's shelves under its children: chapters, cast & crew, extras and "More like
//! this". Each is a sideways row at the page's padding, scrolling to the window's edges.

use rune::{Cx, El, el};

use super::media_info::MediaInfoSlot;
use super::{ItemData, SharedRef, chapters as chapter_list};
use crate::app::State;
use crate::browse::Position;
use crate::i18n::tr;
use crate::nav::{NavRequest, Route};
use crate::views::dialogs::AddToPlaylistSlot;
use crate::widgets::text::CARD_GAP;
use crate::widgets::{card, shelf};

/// Between a shelf's title and its cards.
pub(super) const SHELF_TITLE_GAP: f32 = 16.;
/// A phone's cast: round faces this wide.
pub(super) const COMPACT_FACE: f32 = 64.;

/// Whether a shelf of `count` cards `card_w` wide with `gap` between them overflows `available`.
fn overflows(count: usize, card_w: f32, gap: f32, available: f32) -> bool {
    count as f32 * card_w + (count.saturating_sub(1) as f32) * gap > available + 0.5
}

/// The chapters shelf: their image, name and start, or short text tiles when none of them has an
/// image. Chosen, the item plays from there with the version picked below its title.
#[allow(clippy::too_many_arguments)]
pub(super) fn chapters_shelf(
    data: &ItemData,
    section: usize,
    selected: Option<Position>,
    padding: f32,
    available: f32,
    shared: &SharedRef,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let chapters = chapter_list(&data.item);
    let any_image = chapters.iter().any(|chapter| chapter.image_tag.is_some());
    let tokens = s.tokens(cx);
    let _ = tokens;
    let mut cards: Vec<El> = Vec::with_capacity(chapters.len());
    for (index, chapter) in chapters.iter().enumerate() {
        let is_selected = selected == Some(Position { section, index });
        let card_el = if any_image {
            card::chapter(&data.item.id, index, chapter, is_selected, s, cx)
        } else {
            card::chapter_without_image(index, chapter, is_selected, s, cx)
        };
        let shared2 = shared.clone();
        let start = chapter.start_position_ticks;
        cards.push(
            el().key(format!("item-chapter-{index}"))
                .focusable(false)
                .on_press(move |st: &mut State| {
                    super::play_item_state(st, &shared2, Some(start));
                })
                .child(card_el),
        );
    }
    let arrows = overflows(cards.len(), crate::widgets::text::LANDSCAPE_W, CARD_GAP, available);
    shelf::shelf(
        "chapters",
        &tr!("item-chapters"),
        CARD_GAP,
        SHELF_TITLE_GAP,
        padding,
        arrows,
        cards,
        s,
        cx,
    )
}

/// The people shelf: each one's photo or initials, role and job, opening their page.
pub(super) fn people_shelf(
    data: &ItemData,
    section: usize,
    selected: Option<Position>,
    padding: f32,
    compact: bool,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let people = &data.item.people;
    let (face, gap) = match compact {
        true => (COMPACT_FACE, 0.),
        false => (super::spotlight::SPOTLIGHT_FACE, super::spotlight::SPOTLIGHT_FACE_GAP),
    };
    let mut cards: Vec<El> = Vec::with_capacity(people.len());
    for (index, person) in people.iter().enumerate() {
        let is_selected = selected == Some(Position { section, index });
        let card_el = if compact {
            card::person_round_flush(person, face, is_selected, s, cx)
        } else {
            card::person_round(person, face, is_selected, s, cx)
        };
        let person_id = person.id.clone();
        let person_name = person.name.clone();
        let from_id = data.item.id.clone();
        let from_item = data.item.clone();
        cards.push(
            el().key(format!("item-person-{index}"))
                .focusable(false)
                .on_press(move |st: &mut State| {
                    let _ = from_id;
                    st.nav.push(NavRequest::Push(Route::person(
                        &person_id,
                        &person_name,
                        Some(&from_item),
                    )));
                })
                .child(card_el),
        );
    }
    let arrows = false;
    shelf::shelf(
        "people",
        &tr!("item-cast-and-crew"),
        gap,
        SHELF_TITLE_GAP,
        padding,
        arrows,
        cards,
        s,
        cx,
    )
}

/// Trailers and extras, played from the start when chosen.
pub(super) fn extras_shelf(
    data: &ItemData,
    section: usize,
    selected: Option<Position>,
    padding: f32,
    available: f32,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let mut cards: Vec<El> = Vec::with_capacity(data.extras.len());
    for (index, extra) in data.extras.iter().enumerate() {
        let is_selected = selected == Some(Position { section, index });
        let card_el = card::landscape(extra, is_selected, false, s, cx);
        let play = extra.clone();
        cards.push(
            el().key(format!("item-extra-{index}"))
                .focusable(false)
                .on_press(move |st: &mut State| {
                    st.services_mut().play(&play, Default::default());
                })
                .child(card_el),
        );
    }
    let arrows = overflows(cards.len(), crate::widgets::text::LANDSCAPE_W, CARD_GAP, available);
    shelf::shelf(
        "extras",
        &tr!("item-extras"),
        CARD_GAP,
        SHELF_TITLE_GAP,
        padding,
        arrows,
        cards,
        s,
        cx,
    )
}

/// "More like this": larger cards, opening their pages, with the item menu.
#[allow(clippy::too_many_arguments)]
pub(super) fn similar_shelf(
    data: &ItemData,
    section: usize,
    selected: Option<Position>,
    padding: f32,
    available: f32,
    compact: bool,
    shared: &SharedRef,
    add_slot: &AddToPlaylistSlot,
    media_slot: &MediaInfoSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let (scale, gap) = match compact {
        true => (super::spotlight::SPOTLIGHT_POSTER_SCALE, 10.),
        false => (
            super::spotlight::SPOTLIGHT_POSTER_SCALE,
            super::spotlight::SPOTLIGHT_SIMILAR_GAP,
        ),
    };
    let mut cards: Vec<El> = Vec::with_capacity(data.similar.len());
    for (index, item) in data.similar.iter().enumerate() {
        let is_selected = selected == Some(Position { section, index });
        let card_el = card::poster(item, scale, is_selected, false, s, cx);
        let open_item = item.clone();
        let hover_item = item.clone();
        let menu_item = item.clone();
        let menu_shared = shared.clone();
        let menu_add = add_slot.clone();
        let menu_media = media_slot.clone();
        cards.push(
            el().key(format!("item-similar-{index}"))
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
                    let anchor = format!("item-similar-{index}");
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
    let arrows = overflows(cards.len(), crate::widgets::text::POSTER_W * scale, gap, available);
    shelf::shelf(
        "similar",
        &tr!("item-more-like-this"),
        gap,
        SHELF_TITLE_GAP,
        padding,
        arrows,
        cards,
        s,
        cx,
    )
}
