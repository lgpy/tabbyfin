//! What shows items: cards, shelves, a hero's picture and its words.
//!
//! Every card is a button keyed by its place on the page ([`place_key`]), so Rune's keyboard focus
//! is the browse cursor: moving it focuses the next card's key, which draws the ring, reads the
//! card out and lets Enter press it.

use std::cell::Cell;
use std::rc::Rc;

use jellyfin::ImageRequest;
use jellyfin::models::BaseItemDto;
use rune::image::Image;
use rune::{Color, Cursor, El, Icon, Pixels, PointerKind, ScrollSource, SurfaceFit, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::Position;
use tabbyfin_core::item_menu;
use tabbyfin_engine::downloads::DownloadState;
use tabbyfin_i18n::item_text::{card_text, landscape_image, left_text, poster_image};
use tabbyfin_i18n::tr;

use super::icons;
use crate::browse::play::play_action;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};

pub const POSTER_W: f32 = 150.;
pub const POSTER_H: f32 = 225.;
pub const LANDSCAPE_W: f32 = 260.;
pub const LANDSCAPE_H: f32 = 146.;
/// Between a card's image and its title, and between its lines.
const CARD_LINE_GAP: f32 = 4.;
/// The distance of a page's content from the window's sides.
pub const SIDE: f32 = 40.;
/// How wide a hero's backdrop is asked for, whatever the window's width.
pub const BACKDROP_W: u32 = 1920;
/// How far down a backdrop taller than its hero is cut, as a share of what doesn't fit: the
/// subject is mostly in the top third.
const BACKDROP_ANCHOR: f32 = 0.15;
/// The veil under a hero's words: solid to the first, clear by the second.
const VEIL_SOLID: f32 = 360.;
const VEIL_CLEAR: f32 = 780.;

/// The key of the button at `position`, which is where the browse cursor finds it.
pub fn place_key(position: Position) -> String {
    format!("at-{}-{}", position.section, position.index)
}

/// The place a [`place_key`] names.
pub fn place_of(key: &str) -> Option<Position> {
    let (section, index) = key.strip_prefix("at-")?.split_once('-')?;
    Some(Position {
        section: section.parse().ok()?,
        index: index.parse().ok()?,
    })
}

/// An image filling a box, cropped to it, on the grey that shows until it loads.
pub fn picture(scene: Scene, request: Option<&ImageRequest>, w: f32, h: f32, radius: f32) -> El {
    let frame = el()
        .size(w, h)
        .shrink_by(0.)
        .radius(radius)
        .fill(scene.look.inset_hover);
    let image = request.and_then(|request| scene.pictures.get(&sized(request, w)));
    match image {
        Some(image) => frame.pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => frame,
    }
}

/// [`picture`] for an item's own picture: blurred while it loads, and blurred for good while
/// spoiler protection hides it, when it isn't even asked for.
pub fn item_picture(
    scene: Scene,
    item: &BaseItemDto,
    request: Option<&ImageRequest>,
    w: f32,
    h: f32,
    radius: f32,
) -> El {
    let shown = request.filter(|_| !scene.hides(item));
    let frame = picture(scene, shown, w, h, radius);
    let here = shown.is_some_and(|request| scene.pictures.has(&sized(request, w)));
    match preview(scene, item, request) {
        // Over the picture, not instead of it: a load no element holds is dropped.
        Some(preview) if !here => frame.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(radius)
                .pixels_fit(&preview, SurfaceFit::Fill),
        ),
        _ => frame,
    }
}

/// The blurred preview of what `request` asks for, from the item's blurhashes.
fn preview(scene: Scene, item: &BaseItemDto, request: Option<&ImageRequest>) -> Option<Pixels> {
    let request = request?;
    let hash = item.blur_hash(request.image_type, request.tag.as_deref()?)?;
    scene.pictures.preview(hash)
}

/// Twice the drawn width, so it's sharp on a high-DPI screen; the server doesn't upscale. The
/// egui app asks for the same sizes, so the two share their disk cache.
fn sized(request: &ImageRequest, w: f32) -> ImageRequest {
    request.clone().fill_width((w * 2.).ceil() as u32)
}

/// How an item's card looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Poster,
    /// A wide still with its title and subtitle under it.
    Landscape,
    /// A wide still, with the time left under it.
    Continue,
}

/// How tall a card is: its image and the two lines under it.
pub fn card_height(look: Look, image_h: f32) -> f32 {
    image_h + CARD_LINE_GAP + look.line(theme::SM) + CARD_LINE_GAP + look.line(theme::XS)
}

/// The radius of a card's play disc: a share of its picture, kept a comfortable target.
fn play_radius(w: f32, h: f32) -> f32 {
    (w.min(h) * 0.16).clamp(16., 28.)
}

/// A small state badge over a card's picture: a favourite heart, a download.
fn badge(look: Look, key: String, glyph: &'static Icon, ink: Color, label: String) -> El {
    el().key(key)
        .size(16., 16.)
        .center()
        .radius(8.)
        .fill(look.surface.alpha(0.85))
        .shadow(1., 4., Color::BLACK.alpha(0.25))
        .role("img")
        .label(label)
        .child(icon(glyph, 11.).color(ink))
}

/// The badge for an item's download, where it has one on its way or on disk; a series' or
/// season's counts its episodes.
fn download_badge(scene: Scene, key: String, item: &BaseItemDto) -> Option<El> {
    let look = scene.look;
    let downloads = &scene.services.downloads;
    let (glyph, ink, label) = if let Some(children) = downloads.children_progress(item) {
        if children.pending > 0 {
            (&icons::DOWNLOADING, look.brand, tr!("item-downloading"))
        } else if children.failed > 0 {
            (&icons::ERROR_OUTLINE, look.danger, tr!("item-retry-download"))
        } else if children.done > 0 {
            (&icons::DOWNLOAD_DONE, look.success, tr!("item-downloaded"))
        } else {
            return None;
        }
    } else {
        match downloads.state(&item.id)? {
            DownloadState::Queued | DownloadState::Paused | DownloadState::Downloading { .. } => {
                (&icons::DOWNLOADING, look.brand, tr!("item-downloading"))
            }
            DownloadState::Done { .. } => (&icons::DOWNLOAD_DONE, look.success, tr!("item-downloaded")),
            DownloadState::Failed(_) => (&icons::ERROR_OUTLINE, look.danger, tr!("item-retry-download")),
        }
    };
    Some(badge(look, key, glyph, ink, label))
}

/// An item's card, `scale` times its shape's size, opening the item when pressed. A
/// right-click opens its item menu.
pub fn item_card(scene: Scene, item: &BaseItemDto, shape: Shape, scale: f32, at: Position) -> El {
    item_card_with(scene, item, shape, scale, at, false)
}

/// An item's card on Home, with a play disc over its picture under the pointer: pressing the
/// disc plays the item (or a series' or season's next episode), the rest of the card opens it.
pub fn item_card_playing(scene: Scene, item: &BaseItemDto, shape: Shape, scale: f32, at: Position) -> El {
    item_card_with(scene, item, shape, scale, at, true)
}

fn item_card_with(scene: Scene, item: &BaseItemDto, shape: Shape, scale: f32, at: Position, playing: bool) -> El {
    let (w, h, request) = match shape {
        Shape::Poster => (POSTER_W, POSTER_H, poster_image(item)),
        Shape::Landscape | Shape::Continue => (LANDSCAPE_W, LANDSCAPE_H, landscape_image(item)),
    };
    let (w, h) = (w * scale, h * scale);
    let (title, subtitle) = match shape {
        Shape::Continue => left_text(item),
        Shape::Poster | Shape::Landscape => card_text(item),
    };
    let look = scene.look;
    let key = place_key(at);
    let mut image = item_picture(scene, item, request.as_ref(), w, h, theme::RADIUS)
        .hover_group()
        .focus_ring(2.5, 2., look.brand)
        // The page's colour over the picture, so it dims on a light theme as well as a dark one.
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(theme::RADIUS)
                .fill(look.backdrop_top.alpha(0.2))
                .group_opacity(0., 1.),
        );
    if item_menu::is_played(item) {
        image = image.child(
            el().key(format!("{key}-watched"))
                .pin(None, Some(4.), Some(4.), None)
                .size(16., 16.)
                .center()
                .radius(8.)
                .fill(look.brand)
                .role("img")
                .label(tr!("item-watched"))
                .child(icon(&icons::CHECK, 12.).color(look.brand_foreground)),
        );
    }
    let mut marks = Vec::new();
    if item_menu::is_favorite(item) {
        marks.push(badge(
            look,
            format!("{key}-favorite"),
            &icons::FAVORITE,
            look.red,
            tr!("item-favorite"),
        ));
    }
    if let Some(download) = download_badge(scene, format!("{key}-download"), item) {
        marks.push(download);
    }
    if !marks.is_empty() {
        image = image.child(
            row()
                .key(format!("{key}-badges"))
                .pin(Some(4.), Some(4.), None, None)
                .gap(4.)
                .children(marks),
        );
    }
    if let Some(fraction) = item_menu::progress(item) {
        image = image
            .child(
                el().pin(Some(0.), None, Some(0.), Some(0.))
                    .h(48.)
                    .corners([0., 0., theme::RADIUS, theme::RADIUS])
                    .gradient(Color::BLACK.alpha(0.), Color::BLACK.alpha(0.43)),
            )
            .child(progress_bar(fraction, w - 20., 5.).key(format!("{key}-progress")).pin(
                Some(10.),
                None,
                None,
                Some(10.),
            ));
    }
    let play = if playing { play_action(item) } else { None };
    let resume = item_menu::resume_point(item).is_some();
    let words = if resume { tr!("item-resume") } else { tr!("item-play") };
    if play.is_some() {
        let radius = play_radius(w, h);
        image = image.child(
            el().key(format!("{key}-play"))
                .pin(Some(w / 2. - radius), Some(h / 2. - radius), None, None)
                .size(radius * 2., radius * 2.)
                .center()
                .radius(radius)
                .fill(look.brand)
                .hover_fill(look.brand_hover)
                .hover_scale(1.1)
                .shadow(4., 16., Color::BLACK.alpha(90. / 255.))
                .group_opacity(0., 1.)
                .role("img")
                .label(words)
                .child(icon(&icons::PLAY_ARROW, radius * 1.25).color(look.brand_foreground)),
        );
    }
    let clicked = item.clone();
    let hovered = item.clone();
    // The disc reads as the target, and clicks on it play; the rest of the card opens it.
    let reach = play_radius(w, h);
    let card = col()
        .key(key.clone())
        .w(w)
        .h(card_height(look, h))
        .shrink_by(0.)
        .gap(CARD_LINE_GAP)
        .role("button")
        .label(format!("{title}, {subtitle}").trim_end_matches(", ").to_owned())
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_hover_change(move |state: &mut State, on: bool, tx: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.hover(&hovered, on, tx);
            }
        })
        .on_press(move |state: &mut State, tx: &mut Tx| {
            let on_play = play.is_some()
                && tx.press_point().is_some_and(|point| {
                    let (dx, dy) = (point.x - w / 2., point.y - h / 2.);
                    dx * dx + dy * dy <= reach * reach
                });
            if on_play && let Some(action) = play {
                state.carry_out(action, &clicked);
            } else {
                state.open_item(&clicked, tx);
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
        .child(
            text(subtitle)
                .font(look.text(theme::XS))
                .color(look.ink_muted)
                .truncate()
                .w_full(),
        );
    let has_menu = item_menu::can_mark(item) || (item_menu::can_queue(item) && scene.services.queueing());
    if has_menu {
        crate::ui::menu_anchor(card, crate::browse::item_menu::item_menu(item))
    } else {
        card
    }
}

/// A round bar with `fraction` of it filled, for over a picture.
pub fn progress_bar(fraction: f32, w: f32, h: f32) -> El {
    el().size(w, h).radius(h / 2.).fill(theme::picture_track()).child(
        el().size(w * fraction.clamp(0., 1.), h)
            .radius(h / 2.)
            .fill(theme::picture_brand()),
    )
}

/// How far each shelf is scrolled, kept by its page so the arrows know where they are.
#[derive(Debug, Clone, Default)]
pub struct ShelfScroll(Rc<Cell<ShelfAt>>);

#[derive(Debug, Clone, Copy, Default)]
struct ShelfAt {
    offset: f32,
    max: f32,
    viewport: f32,
    /// Where an arrow is taking it, and until when: a second press goes on from there.
    going: Option<(f32, f64)>,
}

/// How long an arrow's glide counts as under way.
const GLIDING: f64 = 0.4;

/// What pressing a shelf's title does.
pub type Link = Box<dyn Fn(&mut State, &mut Tx)>;

pub struct Shelf<'a> {
    pub key: &'static str,
    pub title: String,
    pub link: Option<Link>,
    pub scroll: &'a ShelfScroll,
    pub width: f32,
    pub gap: f32,
}

/// A titled row of cards that scrolls sideways: dragged, or a page at a time with its arrows. The
/// wheel keeps scrolling the page.
pub fn shelf(scene: Scene, spec: Shelf, cards: impl IntoIterator<Item = El>) -> El {
    shelf_inner(scene, spec, None, cards)
}

/// Like [`shelf`], with `action` at the right end of its title row before the arrows (a
/// *See all* link).
pub fn shelf_with_action(scene: Scene, spec: Shelf, action: Option<El>, cards: impl IntoIterator<Item = El>) -> El {
    shelf_inner(scene, spec, action, cards)
}

fn shelf_inner(scene: Scene, spec: Shelf, action: Option<El>, cards: impl IntoIterator<Item = El>) -> El {
    let Shelf {
        key,
        title,
        link,
        scroll,
        width,
        gap,
    } = spec;
    let look = scene.look;
    let mut heading = row()
        .items_center()
        .gap(2.)
        .child(text(title.clone()).font(look.text(theme::XL)).color(look.ink));
    if let Some(open) = link {
        heading = heading
            .key(format!("{key}-title"))
            .role("link")
            .label(title)
            .cursor(Cursor::Pointer)
            .hover_group()
            .radius(6.)
            .on_press(move |state: &mut State, tx: &mut Tx| open(state, tx))
            .child(
                icon(&icons::CHEVRON_RIGHT, 18.)
                    .color(look.ink_muted)
                    .group_color(look.ink),
            );
    }
    let arrow = |forward: bool| {
        let at = scroll.0.clone();
        let (glyph, label) = if forward {
            (&icons::CHEVRON_RIGHT, tr!("widget-scroll-right"))
        } else {
            (&icons::CHEVRON_LEFT, tr!("widget-scroll-left"))
        };
        el().key(format!("{key}-{}", if forward { "forward" } else { "back" }))
            .size(32., 32.)
            .center()
            .radius(16.)
            .hover(look.ink.alpha(0.1))
            .cursor(Cursor::Pointer)
            // Arrows are for a pointer: the keyboard walks the cards.
            .focusable(false)
            .label(label)
            .on_press(move |_: &mut State, tx: &mut Tx| {
                let mut shelf = at.get();
                let page = (shelf.viewport - 2. * SIDE).max(0.);
                let going = shelf.going.filter(|(_, until)| tx.clock() < *until);
                let from = going.map_or(shelf.offset, |(to, _)| to);
                let to = if forward { from + page } else { from - page }.clamp(0., shelf.max);
                shelf.going = Some((to, tx.clock() + GLIDING));
                at.set(shelf);
                tx.scroll_to(key, to, 0.);
            })
            .child(icon(glyph, 20.).color(look.ink))
    };
    let seen = scroll.0.clone();
    col()
        .w(width)
        .gap(4.)
        .child(
            row()
                .h(32.)
                .px(SIDE)
                .w_full()
                .items_center()
                .justify_between()
                .child(heading)
                .child(row().gap(4.).children(action).child(arrow(false)).child(arrow(true))),
        )
        .child(
            row()
                .key(key)
                .w_full()
                .px(SIDE)
                // Room for a focused card's ring, which the viewport would cut.
                .pt(5.)
                .pb(5.)
                .gap(gap)
                .scroll_x()
                .scroll_margin(SIDE)
                .scroll_drag_pointer_kinds([PointerKind::Mouse, PointerKind::Touch, PointerKind::Pen])
                .on_scroll_offset(move |pos| {
                    seen.set(ShelfAt {
                        offset: pos.offset[0],
                        max: pos.max[0],
                        viewport: pos.viewport[0],
                        // A drag takes over from the arrow.
                        going: seen.get().going.filter(|_| pos.source == ScrollSource::Programmatic),
                    });
                })
                .children(cards),
        )
}

/// A hero's picture: the item's backdrop edge to edge, veiled under the words and faded into the
/// page at the bottom. `h` tall, and it takes no room.
pub fn hero_picture(scene: Scene, item: &BaseItemDto, h: f32, fade: f32) -> El {
    let w = scene.width;
    let veil = scene.look.backdrop_top.alpha(0.9);
    let clear = scene.look.backdrop_top.alpha(0.);
    let request = item.backdrop_image();
    let image = request
        .clone()
        .and_then(|request| scene.pictures.get(&request.fill_width(BACKDROP_W)));
    let here = image.as_ref().is_some_and(Image::is_ready);
    let mut frame = el()
        .pin(Some(0.), Some(0.), None, None)
        .size(w, h)
        .clip_rounded(0.)
        .mask_fade_y(0., (fade / h).clamp(0., 1.));
    if let Some(image) = image {
        let [image_w, image_h] = image.size().unwrap_or([16, 9]);
        let tall = (w * image_h as f32 / (image_w as f32).max(1.)).max(h);
        frame = frame.child(
            el().key(item.id.clone())
                .pin(Some(0.), Some((h - tall) * BACKDROP_ANCHOR), None, None)
                .size(w, tall)
                .pixels_fit(image.pixels(), SurfaceFit::Fill),
        );
    }
    if !here && let Some(preview) = preview(scene, item, request.as_ref()) {
        frame = frame.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .pixels_fit(&preview, SurfaceFit::Fill),
        );
    }
    let solid = (VEIL_SOLID / w).min(1.);
    let end = (VEIL_CLEAR / w).clamp(solid, 1.);
    frame
        .child(
            el().pin(Some(0.), Some(0.), None, None)
                .size(w, h)
                .linear_gradient(std::f32::consts::FRAC_PI_2, [(0., veil), (solid, veil), (end, clear)]),
        )
        // The top, for the floating bar.
        .child(
            el().pin(Some(0.), Some(0.), None, None)
                .size(w, 110.)
                .gradient(scene.look.backdrop_top.alpha(0.8), clear),
        )
}

/// An item's year, runtime, ratings and `tail` in a muted line, the star in its own colour.
pub fn meta_line(look: Look, item: &BaseItemDto, runtime: bool, tail: Option<String>) -> El {
    let font = look.text(theme::SM);
    let words = |words: String| text(words).font(font).color(look.ink_muted);
    let mut parts = Vec::new();
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(ticks) = item.run_time_ticks.filter(|ticks| runtime && ticks.0 > 0) {
        parts.push(tabbyfin_i18n::item_text::runtime_text(ticks));
    }
    parts.extend(item.official_rating.clone());
    let mut line = row().items_center().gap(4.);
    let mut started = !parts.is_empty();
    if started {
        line = line.child(words(parts.join(" · ")));
    }
    if let Some(score) = item.community_rating {
        if started {
            line = line.child(words("·".into()));
        }
        started = true;
        line = line
            .child(icon(&icons::STAR, 14.).color(look.warning))
            .child(words(tabbyfin_i18n::decimal(format!("{score:.1}"))));
    }
    if let Some(tail) = tail.filter(|tail| !tail.is_empty()) {
        if started {
            line = line.child(words("·".into()));
        }
        line = line.child(words(tail));
    }
    line
}

/// An item's genres, at most three, for the end of its meta line.
pub fn genres(item: &BaseItemDto) -> Option<String> {
    (!item.genres.is_empty()).then(|| item.genres.iter().take(3).cloned().collect::<Vec<_>>().join(", "))
}

/// A hero's name: the item's logo where the server has one, else its name at `size`.
pub fn hero_name(scene: Scene, item: &BaseItemDto, size: f32, name: String) -> El {
    const LOGO_W: f32 = 360.;
    const LOGO_H: f32 = 97.;
    let logo = item
        .image(jellyfin::models::ImageType::Logo)
        .filter(|_| item.kind != jellyfin::models::BaseItemKind::Episode)
        .and_then(|request| scene.pictures.get(&request.fill_width(2 * LOGO_W as u32)));
    if let Some(logo) = logo
        && let Some([w, h]) = logo.size()
    {
        let scale = (LOGO_W / w as f32).min(LOGO_H / h as f32);
        return el()
            .key("hero-name")
            .size(w as f32 * scale, h as f32 * scale)
            .role("heading")
            .label(name)
            .pixels_fit(logo.pixels(), SurfaceFit::Fit);
    }
    text(name)
        .key("hero-name")
        .font(scene.look.text(size))
        .color(scene.look.ink)
        .max_lines(2)
        .max_w((scene.width - 2. * SIDE).max(1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_survives_its_key() {
        let at = Position { section: 3, index: 41 };
        assert_eq!(place_of(&place_key(at)), Some(at));
        assert_eq!(place_of("tab-home"), None);
        assert_eq!(place_of("at-x-1"), None);
    }
}
