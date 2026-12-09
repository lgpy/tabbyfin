//! Cards: a cover image with the item's title under it, in the app's sizes and scales: poster,
//! landscape, episode, chapter and person cards, and the grey placeholder a grid shows while
//! it loads.
//!
//! A card is one element (image plus its text block): the caller chains its press handler,
//! and reads the cursor's selected card from the page state to ring it. Over the image come
//! the played badge, the progress bar, dimming under the pointer, an optional play button,
//! and the cursor's ring. The play button's fade-and-grow on hover is not carried over yet:
//! it shows whenever `play` is set.

use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ChapterInfo, ImageType};
use rune::{Color, Cx, El, col, el, row, text};

use crate::app::State;
use crate::i18n::tr;
use crate::item_menu::is_played;
use crate::theme::Tokens;
use crate::theme::over_video;
use crate::theme::text as text_style;
use crate::widgets::text::{
    CARD_TEXT_H, LANDSCAPE_H, LANDSCAPE_W, POSTER_H, POSTER_W, card_text, episode_label, landscape_image, poster_image,
    timestamp,
};
use crate::widgets::{avatar, badge, focus, image, progress};

/// Between a card's image and its title, and between its lines.
const GAP: f32 = 4.;
/// How big the play button is under the pointer, against the image's smaller side.
pub const PLAY_RATIO: f32 = 0.32;
/// The progress bar's height and its distance from the image's sides and bottom.
const BAR_H: f32 = 5.;
const BAR_INSET: f32 = 10.;
/// The dark wash behind the bar: how far up the image it reaches.
const SCRIM_H: f32 = 48.;

/// A poster-shaped card.
pub fn poster(item: &BaseItemDto, scale: f32, selected: bool, play: bool, s: &State, cx: &mut Cx<State>) -> El {
    let size = (POSTER_W * scale, POSTER_H * scale);
    item_card(
        item,
        size,
        poster_image(item).as_ref(),
        selected,
        play,
        card_text(item),
        s,
        cx,
    )
}

/// A wide card.
pub fn landscape(item: &BaseItemDto, selected: bool, play: bool, s: &State, cx: &mut Cx<State>) -> El {
    landscape_scaled(item, 1., selected, play, s, cx)
}

/// landscape, `scale` times the size.
pub fn landscape_scaled(
    item: &BaseItemDto,
    scale: f32,
    selected: bool,
    play: bool,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let size = (LANDSCAPE_W * scale, LANDSCAPE_H * scale);
    item_card(
        item,
        size,
        landscape_image(item).as_ref(),
        selected,
        play,
        card_text(item),
        s,
        cx,
    )
}

/// A wide card with how much is left under it, as Spotlight's Continue Watching row has them.
/// (The time-left line arrives with the hero widget's port; until then this is landscape.)
pub fn landscape_left(item: &BaseItemDto, scale: f32, selected: bool, play: bool, s: &State, cx: &mut Cx<State>) -> El {
    let size = (LANDSCAPE_W * scale, LANDSCAPE_H * scale);
    item_card(
        item,
        size,
        landscape_image(item).as_ref(),
        selected,
        play,
        left_text(item),
        s,
        cx,
    )
}

/// An item's card: its image, then card_text's title and subtitle under it.
#[allow(clippy::too_many_arguments)]
fn item_card(
    item: &BaseItemDto,
    size: (f32, f32),
    request: Option<&ImageRequest>,
    selected: bool,
    play: bool,
    (title, subtitle): (String, String),
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    col()
        .key("card")
        .role("button")
        .label(item.name.clone())
        .w(size.0)
        .gap(GAP)
        .child(picture(Some(item), request, size, selected, play, s, cx))
        .child(
            text(title)
                .key("card-title")
                .w_full()
                .truncate_fade()
                .font(text_style::style("sm", scale))
                .color(tokens.ink),
        )
        .child(
            text(subtitle)
                .key("card-subtitle")
                .w_full()
                .truncate_fade()
                .font(text_style::style("xs", scale))
                .color(tokens.ink_muted),
        )
}

/// A chapter of `item_id`: its image when the server extracted one (a crossed-out picture
/// when it didn't for this one), its name and start.
pub fn chapter(
    item_id: &str,
    index: usize,
    chapter: &ChapterInfo,
    selected: bool,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let request = chapter.image_tag.clone().map(|tag| ImageRequest {
        index: Some(index as u32),
        ..ImageRequest::new(item_id, ImageType::Chapter, Some(tag))
    });
    let size = (LANDSCAPE_W, LANDSCAPE_H);
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let name = chapter_name(index, chapter);
    let mut card = col()
        .key("card")
        .role("button")
        .label(name.clone())
        .w(size.0)
        .gap(GAP)
        .child(picture(None, request.as_ref(), size, selected, false, s, cx))
        .child(
            text(name)
                .key("card-title")
                .w_full()
                .truncate_fade()
                .font(text_style::style("sm", scale))
                .color(tokens.ink),
        )
        .child(
            text(timestamp(chapter.start_position_ticks.into()))
                .key("card-subtitle")
                .w_full()
                .truncate_fade()
                .font(text_style::style("xs", scale))
                .color(tokens.ink_muted),
        );
    if request.is_none() {
        // The crossed-out picture over the grey box (picture() already drew the grey).
        let icon_size = (size.1 * 0.3).clamp(20., 40.);
        card = card.child(
            el().key("missing-image")
                .absolute(size.0 / 2. - icon_size / 2., size.1 / 2. - icon_size / 2.)
                .child(
                    text("\u{f022}")
                        .font(text_style::icon_at(icon_size, true))
                        .color(tokens.ink_muted),
                ),
        );
    }
    card
}

/// A chapter with no image to show, for a shelf none of whose chapters has one: a short tile
/// with its number, name and start, rather than a row of empty pictures.
pub fn chapter_without_image(index: usize, chapter: &ChapterInfo, selected: bool, s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let name = chapter_name(index, chapter);
    row()
        .key("card")
        .role("button")
        .label(name.clone())
        .w(LANDSCAPE_W)
        .h(64. * scale)
        .radius(image::RADIUS)
        .fill(tokens.inset_hover)
        .hover(dim_color())
        .px(12.)
        .py(12.)
        .gap(12.)
        .center_y()
        .child(
            el().key("chapter-number").w(36. * scale).center().child(
                text((index + 1).to_string())
                    .font(text_style::style("2xl", scale))
                    .color(tokens.ink_muted),
            ),
        )
        .child(
            col()
                .key("chapter-words")
                .grow(1.0)
                .shrink()
                .gap(GAP)
                .child(
                    text(name)
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink),
                )
                .child(
                    text(timestamp(chapter.start_position_ticks.into()))
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("xs", scale))
                        .color(tokens.ink_muted),
                ),
        )
        .child(ring_overlay(LANDSCAPE_W, 64. * scale, image::RADIUS, selected, &tokens))
}

/// A chapter's name, or its number when it has none.
fn chapter_name(index: usize, chapter: &ChapterInfo) -> String {
    chapter
        .name
        .clone()
        .unwrap_or_else(|| tr!("widget-chapter-number", number = (index + 1)))
}

/// A cast or crew member as a phone shows them: their photo in a circle `diameter` across (or
/// their initials on their avatar's pastel), their name and role centred under it.
pub fn person_round(person: &BaseItemPerson, diameter: f32, selected: bool, s: &State, cx: &mut Cx<State>) -> El {
    person_round_in(person, diameter, false, selected, s, cx)
}

/// person_round with its face at the cell's left edge rather than in its middle.
pub fn person_round_flush(person: &BaseItemPerson, diameter: f32, selected: bool, s: &State, cx: &mut Cx<State>) -> El {
    person_round_in(person, diameter, true, selected, s, cx)
}

fn person_round_in(
    person: &BaseItemPerson,
    diameter: f32,
    flush: bool,
    selected: bool,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let width = diameter + 20.;
    let request = person
        .primary_image_tag
        .clone()
        .map(|tag| ImageRequest::new(&person.id, ImageType::Primary, Some(tag)));
    let face = if let Some(req) = &request {
        image::show(Some(req), None, diameter, diameter, diameter / 2., s, cx)
    } else {
        let initials: String = person
            .name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect();
        let mut style = text_style::style("xl", scale);
        el().key("person-initials")
            .size(diameter, diameter)
            .radius(diameter / 2.)
            .fill(avatar::colour(&tokens, &person.name))
            .center()
            .child(
                text(initials)
                    .font({
                        style.size = diameter * 0.32;
                        style
                    })
                    .color(tokens.avatar_foreground),
            )
    };
    let face_x = if flush { 0. } else { (width - diameter) / 2. };
    let mut cell = el()
        .key("person-round")
        .role("button")
        .label(person.name.clone())
        .w(width)
        .child(
            el().key("person-face")
                .w_full()
                .h(diameter)
                .child(face.absolute(face_x, 0.)),
        );
    if selected {
        // The ring around the face, outside it.
        cell = cell.child(
            focus::ring_el(diameter, diameter, diameter / 2., focus::Place::Outside, &tokens)
                .absolute(face_x - focus::GAP, -focus::GAP),
        );
    }
    let detail = match (&person.role, person.kind.as_deref()) {
        (Some(role), _) if !role.is_empty() => role.clone(),
        (_, Some("Actor")) | (_, None) => String::new(),
        (_, Some(kind)) => crate::widgets::text::kind_label(kind),
    };
    cell.child(
        col()
            .key("person-words")
            .w_full()
            .gap(GAP)
            .center()
            .child(
                text(person.name.clone())
                    .w_full()
                    .truncate_fade()
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink),
            )
            .child(
                text(detail)
                    .w_full()
                    .truncate_fade()
                    .font(text_style::style("xs", scale))
                    .color(tokens.ink_muted),
            ),
    )
}

/// Grey card used while a grid page is still loading. It takes a real card's place without
/// asking for anything. `scale` times a poster card's size, as the grid's cards are.
pub fn placeholder_scaled(scale: f32, tokens: &Tokens) -> El {
    col()
        .key("card-placeholder")
        .w(POSTER_W * scale)
        .gap(GAP)
        .child(
            el().key("placeholder-box")
                .w(POSTER_W * scale)
                .h(POSTER_H * scale)
                .radius(image::RADIUS)
                .fill(tokens.inset_hover),
        )
        .child(el().key("placeholder-text").h(text_height(scale)))
}

/// The room a card takes under its image: the gap down from the image, the title, the gap
/// between the lines and the subtitle — 4 + 20 + 4 + 16 at 100 %. CARD_TEXT_H is the floor,
/// so a grid's rows keep their height whatever the text size.
pub fn text_height(scale: f32) -> f32 {
    CARD_TEXT_H.max(GAP + 20. * scale + GAP + 16. * scale)
}

/// A card's image, with its blurhash while it loads, the played badge and progress bar, the
/// dim and play button under the pointer, and the cursor's ring when selected.
fn picture(
    item: Option<&BaseItemDto>,
    request: Option<&ImageRequest>,
    size: (f32, f32),
    selected: bool,
    play: bool,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let (w, h) = size;
    let base = match item {
        Some(item) => image::show_item(request, item, w, h, image::RADIUS, s, cx),
        None => image::show(request, None, w, h, image::RADIUS, s, cx),
    };
    let mut stack = el()
        .key("card-picture")
        .size(w, h)
        .radius(image::RADIUS)
        .clip_rounded(image::RADIUS)
        .fill(tokens.inset_hover)
        .child(base)
        .child(dim_overlay(w, h, image::RADIUS));
    if let Some(item) = item {
        if is_played(item) {
            stack = stack.child(badge::check(tokens.brand, tokens.brand_foreground).absolute(w - 20., 4.));
        }
        if let Some(fraction) = progress(item) {
            stack = stack.child(progress_stack(w, h, fraction));
        }
    }
    if play {
        stack = stack.child(play_disc(w, h, &tokens, scale));
    }
    if selected {
        stack = stack.child(focus::ring_el(w, h, image::RADIUS, focus::Place::Inside, &tokens).absolute(0., 0.));
    }
    stack
}

/// The dim that comes up under the pointer (and while pressed).
fn dim_overlay(w: f32, h: f32, radius: f32) -> El {
    el().key("card-dim")
        .size(w, h)
        .radius(radius)
        .fill(Color::TRANSPARENT)
        .hover(dim_color())
        .absolute(0., 0.)
}

fn dim_color() -> Color {
    Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.18,
    }
}

/// The cursor's ring, inside the element's edge so scrolling containers don't clip it, as an
/// overlay to anchor over the card (in chapter_without_image's row).
fn ring_overlay(w: f32, h: f32, radius: f32, selected: bool, tokens: &Tokens) -> El {
    if selected {
        focus::ring_el(w, h, radius, focus::Place::Inside, tokens).absolute(0., 0.)
    } else {
        el().key("ring-none")
    }
}

/// The play disc in the image's middle.
fn play_disc(w: f32, h: f32, tokens: &Tokens, scale: f32) -> El {
    let d = (w.min(h) * PLAY_RATIO).clamp(32., 56.);
    el().key("play-disc")
        .size(d, d)
        .radius(d / 2.)
        .fill(tokens.brand)
        .hover(tokens.brand_hover)
        .shadow(
            4.0,
            16.0,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 90. / 255.,
            },
        )
        .center()
        .child(
            text("\u{e037}")
                .font(text_style::icon_at(d * 0.625 * scale, true))
                .color(tokens.brand_foreground),
        )
        .absolute((w - d) / 2., (h - d) / 2.)
}

/// How far through it is, for the bar along the bottom of its card.
pub(crate) fn progress(item: &BaseItemDto) -> Option<f32> {
    let percentage = item.user_data.as_ref()?.played_percentage?;
    (percentage > 0. && percentage < 100.).then_some((percentage / 100.) as f32)
}

/// A round bar along the bottom of the image, inset clear of the rounded corners, on a frosted
/// track over a dark wash up from the edge. The fill is the player's lavender in both themes.
fn progress_stack(w: f32, h: f32, fraction: f32) -> El {
    el().key("card-progress")
        .w(w)
        .h(SCRIM_H)
        .absolute(0., h - SCRIM_H)
        .gradient(
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            },
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 110. / 255.,
            },
        )
        .child(
            row()
                .key("card-progress-row")
                .w_full()
                .h_full()
                .px(BAR_INSET)
                .pb(BAR_INSET)
                .justify_end()
                .child(progress::bar(
                    fraction,
                    progress::PICTURE_TRACK,
                    over_video::BRAND,
                    BAR_H,
                )),
        )
}

/// card_text, with the time left in the subtitle where the item has a resume point.
fn left_text(item: &BaseItemDto) -> (String, String) {
    let (title, subtitle) = card_text(item);
    let Some(left) = crate::widgets::hero::time_left(item, item.run_time_ticks) else {
        return (title, subtitle);
    };
    if item.kind == BaseItemKind::Episode {
        (title, format!("{} · {left}", episode_label(item)))
    } else {
        (title, left)
    }
}
