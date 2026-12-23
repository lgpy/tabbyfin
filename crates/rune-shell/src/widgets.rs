//! What the browse pages are built from: cards, shelves, the hero's picture, round and pill
//! buttons. Sizes and colours are `docs/DESIGN.md`'s, the egui app's.
//!
//! Every card is a button keyed by its place on the page ([`place_key`]), so Rune's keyboard focus
//! is the browse cursor: moving it focuses the next card's key, which draws the ring, reads the
//! card out and lets Enter press it.

use std::cell::Cell;
use std::rc::Rc;

use jellyfin::ImageRequest;
use jellyfin::models::BaseItemDto;
use rune::{Color, Cursor, El, Icon, PointerKind, SurfaceFit, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::Position;
use tabbyfin_core::item_menu;
use tabbyfin_i18n::item_text::{card_text, landscape_image, left_text, poster_image};
use tabbyfin_i18n::tr;

use crate::pictures::Pictures;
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

pub static BACK: Icon = stroked(
    "back",
    r#"<path d="M20 12H5M11 5.5L4.5 12L11 18.5" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);
pub static RIGHT: Icon = stroked(
    "right",
    r#"<path d="M9.5 6L15.5 12L9.5 18" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);
pub static LEFT: Icon = stroked(
    "left",
    r#"<path d="M14.5 6L8.5 12L14.5 18" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);
pub static DOWN: Icon = stroked(
    "down",
    r#"<path d="M6 9.5L12 15.5L18 9.5" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);
pub static CHECK: Icon = stroked(
    "check",
    r#"<path d="M5 12.5L10 17.5L19.5 7" stroke="currentColor" stroke-width="2.5" fill="none"/>"#,
);
pub static ASCENDING: Icon = stroked(
    "ascending",
    r#"<path d="M12 20V5M5.5 11.5L12 5L18.5 11.5" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);
pub static DESCENDING: Icon = stroked(
    "descending",
    r#"<path d="M12 4V19M5.5 12.5L12 19L18.5 12.5" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);
pub static STAR: Icon = stroked(
    "star",
    r#"<path d="M12 2.5L14.9 8.7L21.7 9.5L16.7 14.2L18 20.9L12 17.6L6 20.9L7.3 14.2L2.3 9.5L9.1 8.7Z" fill="currentColor"/>"#,
);
pub static INFO: Icon = stroked(
    "info",
    r#"<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="2" fill="none"/><path d="M12 11V16.5M12 7.2V7.8" stroke="currentColor" stroke-width="2" fill="none"/>"#,
);

const fn stroked(name: &'static str, body: &'static str) -> Icon {
    Icon { name, view: 24., body }
}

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

/// What a page's views share.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub look: Look,
    pub pictures: &'a Pictures,
    /// Unwatched episodes hide their picture and summary.
    pub hide_spoilers: bool,
    /// The window, in points.
    pub width: f32,
    pub height: f32,
}

impl Scene<'_> {
    pub fn hides(&self, item: &BaseItemDto) -> bool {
        self.hide_spoilers && item_menu::is_spoiler(item)
    }
}

/// An image filling a box, cropped to it, on the grey that shows until it loads.
pub fn picture(scene: Scene, request: Option<&ImageRequest>, w: f32, h: f32, radius: f32) -> El {
    let frame = el()
        .size(w, h)
        .shrink_by(0.)
        .radius(radius)
        .fill(scene.look.inset_hover);
    // Twice the drawn width, so it's sharp on a high-DPI screen; the server doesn't upscale. The
    // egui app asks for the same sizes, so the two share their disk cache.
    let image = request.and_then(|request| scene.pictures.get(&request.clone().fill_width((w * 2.).ceil() as u32)));
    match image {
        Some(image) => frame.pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => frame,
    }
}

/// How an item's card looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Poster,
    /// A wide still, with the time left under it.
    Continue,
}

/// How tall a card is: its image and the two lines under it.
pub fn card_height(look: Look, image_h: f32) -> f32 {
    image_h + CARD_LINE_GAP + look.line(theme::SM) + CARD_LINE_GAP + look.line(theme::XS)
}

/// An item's card, `scale` times its shape's size, opening the item when pressed.
pub fn item_card(scene: Scene, item: &BaseItemDto, shape: Shape, scale: f32, at: Position) -> El {
    let (w, h, request) = match shape {
        Shape::Poster => (POSTER_W, POSTER_H, poster_image(item)),
        Shape::Continue => (LANDSCAPE_W, LANDSCAPE_H, landscape_image(item)),
    };
    let (w, h) = (w * scale, h * scale);
    let (title, subtitle) = match shape {
        Shape::Continue => left_text(item),
        Shape::Poster => card_text(item),
    };
    let request = request.filter(|_| !scene.hides(item));
    let mut image = picture(scene, request.as_ref(), w, h, theme::RADIUS)
        .focus_ring(2.5, 2., scene.look.brand)
        // The page's colour over the picture, so it dims on a light theme as well as a dark one.
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(theme::RADIUS)
                .fill(scene.look.backdrop_top.alpha(0.2))
                .group_opacity(0., 1.),
        );
    if item_menu::is_played(item) {
        image = image.child(
            el().pin(None, Some(4.), Some(4.), None)
                .size(16., 16.)
                .center()
                .radius(8.)
                .fill(scene.look.brand)
                .child(icon(&CHECK, 12.).color(scene.look.brand_foreground)),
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
            .child(progress_bar(fraction, w - 20., 5.).pin(Some(10.), None, None, Some(10.)));
    }
    let opened = item.clone();
    let key = place_key(at);
    col()
        .key(key)
        .w(w)
        .h(card_height(scene.look, h))
        .shrink_by(0.)
        .gap(CARD_LINE_GAP)
        .hover_group()
        .role("button")
        .label(format!("{title}, {subtitle}").trim_end_matches(", ").to_owned())
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| state.open_item(&opened, tx))
        .child(image)
        .child(
            text(title)
                .font(scene.look.text(theme::SM))
                .color(scene.look.ink)
                .truncate()
                .w_full(),
        )
        .child(
            text(subtitle)
                .font(scene.look.text(theme::XS))
                .color(scene.look.ink_muted)
                .truncate()
                .w_full(),
        )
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
}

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
            .child(icon(&RIGHT, 18.).color(look.ink_muted).group_color(look.ink));
    }
    let arrow = |forward: bool| {
        let at = scroll.0.clone();
        let (glyph, label) = if forward {
            (&RIGHT, tr!("widget-scroll-right"))
        } else {
            (&LEFT, tr!("widget-scroll-left"))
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
                let ShelfAt { offset, max, viewport } = at.get();
                let page = (viewport - 2. * SIDE).max(0.);
                let to = if forward { offset + page } else { offset - page };
                tx.scroll_to_x(key, to.clamp(0., max));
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
                .child(row().gap(4.).child(arrow(false)).child(arrow(true))),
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
    let image = item
        .backdrop_image()
        .and_then(|request| scene.pictures.get(&request.fill_width(BACKDROP_W)));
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

/// A round button over a picture, `size` across.
pub fn frosted_round(
    look: Look,
    key: &'static str,
    glyph: &'static Icon,
    size: f32,
    icon_size: f32,
    label: String,
) -> El {
    el().key(key)
        .size(size, size)
        .center()
        .radius(size / 2.)
        .fill(look.frost())
        .border(1., look.surface_border)
        .hover_fill(look.surface)
        .hover_border(look.ink_muted)
        .press_scale(0.96)
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., look.brand)
        .cursor(Cursor::Pointer)
        .help(label.clone())
        .label(label)
        .child(icon(glyph, icon_size).color(look.ink))
}

/// A button over a picture with its words written out.
pub fn frosted(look: Look, key: String, glyph: &'static Icon, label: String) -> El {
    row()
        .key(key)
        .h(44.)
        .px(16.)
        .gap(10.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(look.frost())
        .border(1., look.surface_border)
        .hover_fill(look.surface)
        .hover_border(look.ink_muted)
        .press_scale(0.96)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .focus_ring(2., 2., look.brand)
        .cursor(Cursor::Pointer)
        .child(icon(glyph, 20.).color(look.ink))
        .child(text(label).font(look.text(theme::BASE)).color(look.ink))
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
            .child(icon(&STAR, 14.).color(look.warning))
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

/// A page still loading, failed with a retry, or with nothing in it.
pub fn message(look: Look, key: &'static str, words: String, retry: bool) -> El {
    let mut page = col().w_full().h_full().center().gap(12.).child(
        text(words)
            .key(key)
            .font(look.text(theme::BASE))
            .color(look.ink_muted)
            .max_w(520.),
    );
    if retry {
        page = page.child(
            el().key("page-retry")
                .px(16.)
                .h(36.)
                .center()
                .radius(theme::RADIUS)
                .fill(look.surface)
                .border(1., look.surface_border)
                .hover_fill(look.inset_hover)
                .focusable(true)
                .press_on_return()
                .focus_ring(2., 2., look.brand)
                .cursor(Cursor::Pointer)
                .on_press(|state: &mut State| state.retry_page())
                .child(text(tr!("widget-retry")).font(look.text(theme::SM)).color(look.ink)),
        );
    }
    page
}

/// The grey cards a page shows while its first data loads.
pub fn loading(look: Look) -> El {
    let card = |w: f32, h: f32| {
        el().size(w, h)
            .shrink_by(0.)
            .radius(theme::RADIUS)
            .fill(look.inset_hover)
    };
    col()
        .key("page-loading")
        .w_full()
        .h_full()
        .pt(100.)
        .px(SIDE)
        .gap(32.)
        .clip_rounded(0.)
        .child(row().gap(18.).children((0..8).map(|_| card(214., 120.))))
        .child(row().gap(18.).children((0..12).map(|_| card(135., 203.))))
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
