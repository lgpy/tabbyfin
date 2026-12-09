//! A titled row of cards that scrolls sideways, with a page back and forward.
//!
//! The title is `xl` in `ink` (a linked title gets a chevron after it, a see-all link sits
//! before the arrows). The row itself is a horizontal scroll viewport: the wheel, a trackpad,
//! touch and a drag move it with Rune's own momentum, and [`El::scroll_edge_fade`] fades its
//! edges where content hides under them, which also covers what the egui version's `fade_end`
//! painted at the right end of a split row.
//!
//! The page arrows page the row by one viewport through `Tx::scroll_page`. Unlike the egui
//! version they cannot grey out at each end: Rune reports no scroll offset to a view, so the
//! caller says whether the row overflows at all (`arrows`), and the arrows are always enabled
//! (paging past an end is a no-op). With touch controls they hide, as before, since the row is
//! dragged instead. [`Arrows::of`] keeps the old geometry for a caller that tracks an offset.
//!
//! Cards arrive built: the caller lays out each one (its press, hover and selected ring are
//! its own) and hands them over, so a shelf is only the title row and the scrolling row.
//! `padding` is inside the row, so a card can scroll to the page's edge.

use rune::{Cx, El, col, el, text};

use crate::app::State;
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::theme::text as text_style;
use crate::widgets::{focus, label, round_button};

/// A shelf's side padding: the page adds none of its own, so the row can scroll a card to the
/// window's edge. Item pages that already inset their content pass 0.
pub const PADDING: f32 = 24.;
/// Under the row, so the cards keep clear of the next shelf.
pub const BOTTOM_PADDING: f32 = 8.;
/// The title row's height, the arrows' size, so the shelf keeps it when they hide.
const TITLE_H: f32 = ARROW;
/// The page arrows' diameter and their icon's size.
const ARROW: f32 = 32.;
const ARROW_ICON: f32 = 20.;
/// The chevron after a linked title, and the paging arrows' glyphs.
const CHEVRON_LEFT: &str = "\u{e5cb}";
const CHEVRON_RIGHT: &str = "\u{e5cc}";
/// How far a horizontal viewport's edges fade where content hides under them.
const EDGE_FADE: f32 = 24.;

/// Which page arrows to draw: none when the cards fit, and each one greyed out at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub struct Arrows {
    pub shown: bool,
    pub at_start: bool,
    pub at_end: bool,
}

impl Arrows {
    /// The arrows for a row scrolled `offset` points into `content` shown `viewport` wide.
    /// Half a point of slack: scroll offsets are fractional.
    #[allow(dead_code)]
    pub fn of(offset: f32, content: f32, viewport: f32) -> Self {
        Self {
            shown: content > viewport + 0.5,
            at_start: offset <= 0.5,
            at_end: offset + viewport >= content - 0.5,
        }
    }
}

/// A link written at the right of a shelf's title row, for the page that lists everything the
/// shelf is a part of (Favorites' *See all*).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeeAll {
    /// What it says.
    pub label: String,
    /// What it's named to AccessKit (a page with several says which).
    pub name: String,
    /// The keyboard cursor is on it: it takes the focus ring, as the cards do.
    pub selected: bool,
}

impl SeeAll {
    pub fn new(label: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
            selected: false,
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

/// The scroll viewport's key for shelf `key`: the page arrows page it by this key.
fn scroll_key(key: &str) -> String {
    format!("{key}-scroll")
}

/// A row of cards that scrolls sideways without a title, for a page whose row names itself
/// elsewhere (a show's posters, then the open season's name). `gap` is between cards and
/// `padding` inside the row, so a card can scroll to the window's edge.
pub fn row(key: &str, gap: f32, padding: f32, cards: Vec<El>) -> El {
    el().key(scroll_key(key))
        .w_full()
        .scroll_x()
        .scroll_edge_fade(EDGE_FADE)
        .child(
            rune::row()
                .key(format!("{key}-row"))
                .gap(gap)
                .px(padding)
                .pb(BOTTOM_PADDING)
                .children(cards),
        )
}

/// A titled row of cards, with the space between its cards and under its title given (Home's
/// shelves are wider apart than the item pages'), inset `padding` from the page's edges.
/// `arrows` says the row overflows its shelf and wants the page arrows (hidden under touch).
#[allow(clippy::too_many_arguments)]
pub fn shelf(
    key: &str,
    title: &str,
    gap: f32,
    title_gap: f32,
    padding: f32,
    arrows: bool,
    cards: Vec<El>,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    shelf_inner::<fn(&mut State), fn(&mut State)>(key, title, None, None, arrows, gap, title_gap, padding, cards, s, cx)
}

/// [`shelf`] with a title that is a link: `on_title` runs when it's pressed, for a row that is
/// a page's front (Home's "Latest Movies" leads to the library).
#[allow(clippy::too_many_arguments)]
pub fn shelf_linked<F>(
    key: &str,
    title: &str,
    gap: f32,
    title_gap: f32,
    padding: f32,
    arrows: bool,
    on_title: F,
    cards: Vec<El>,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    shelf_inner::<F, fn(&mut State)>(
        key,
        title,
        Some(on_title),
        None,
        arrows,
        gap,
        title_gap,
        padding,
        cards,
        s,
        cx,
    )
}

/// [`shelf`] with a [`SeeAll`] link at the title row's right end, before the arrows.
#[allow(clippy::too_many_arguments)]
pub fn shelf_see_all<F>(
    key: &str,
    title: &str,
    see_all: SeeAll,
    on_see_all: F,
    gap: f32,
    title_gap: f32,
    padding: f32,
    arrows: bool,
    cards: Vec<El>,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    shelf_inner::<fn(&mut State), F>(
        key,
        title,
        None,
        Some((see_all, on_see_all)),
        arrows,
        gap,
        title_gap,
        padding,
        cards,
        s,
        cx,
    )
}

#[allow(clippy::too_many_arguments)]
fn shelf_inner<F, G>(
    key: &str,
    title: &str,
    on_title: Option<F>,
    see_all: Option<(SeeAll, G)>,
    arrows: bool,
    gap: f32,
    title_gap: f32,
    padding: f32,
    cards: Vec<El>,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
    G: Fn(&mut State) + 'static,
{
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let mut title_row = rune::row()
        .key(format!("{key}-title-row"))
        .w_full()
        .h(TITLE_H)
        .px(padding)
        .gap(4.)
        .center_y();
    title_row = match on_title {
        Some(on_title) => title_row.child(
            rune::row()
                .key("shelf-title-link")
                .gap(2.)
                .center_y()
                .role("link")
                .label(title.to_owned())
                .focusable(false)
                .child(label::heading(title, &tokens, scale))
                .child(
                    text(CHEVRON_RIGHT.to_owned())
                        .font(text_style::icon_at(text_style::XL * scale * 0.9, false))
                        .color(tokens.ink_muted),
                )
                .on_press(on_title),
        ),
        None => title_row.child(label::heading(title, &tokens, scale)),
    };
    title_row = title_row.child(el().key("shelf-title-grow").grow(1.0));
    if let Some((see_all, on_see_all)) = see_all {
        title_row = title_row.child(see_all_el(see_all, on_see_all, &tokens, scale));
    }
    // With touch the row is dragged instead: the arrows are for a pointer.
    if arrows && !cx.touch_controls() {
        let scroll = scroll_key(key);
        title_row = title_row
            .child(arrow(
                CHEVRON_LEFT,
                &tr!("widget-scroll-left"),
                scroll.clone(),
                -1,
                &tokens,
                scale,
            ))
            .child(arrow(
                CHEVRON_RIGHT,
                &tr!("widget-scroll-right"),
                scroll,
                1,
                &tokens,
                scale,
            ));
    }
    col()
        .key(key.to_owned())
        .w_full()
        .child(title_row)
        .child(el().key(format!("{key}-title-gap")).h(title_gap))
        .child(row(key, gap, padding, cards))
}

/// A page button: a round button paging the row one viewport over.
fn arrow(icon: &str, label: &str, scroll: String, pages: i32, tokens: &Tokens, scale: f32) -> El {
    round_button::icon_button(icon, label, ARROW, ARROW_ICON, None, false, true, None, tokens, scale)
        .key(format!("shelf-arrow-{pages}"))
        .focusable(false)
        .on_press_tx(move |_s: &mut State, tx| tx.scroll_page(scroll.clone(), pages))
}

/// The *See all* link: the label in brand, ringed while the keyboard cursor is on it.
fn see_all_el<F>(see_all: SeeAll, on_see_all: F, tokens: &Tokens, scale: f32) -> El
where
    F: Fn(&mut State) + 'static,
{
    let mut link = el()
        .key("see-all")
        .role("link")
        .label(see_all.name.clone())
        .center()
        .px(4.)
        .focusable(false)
        .child(
            text(see_all.label)
                .font(text_style::style("sm", scale))
                .color(tokens.brand),
        )
        .on_press(on_see_all);
    if see_all.selected {
        // The ring round the words: an approximation of the ring drawn outside the label's
        // rect, sized to the padded link instead.
        link = link.py(2.).radius(6.).border(focus::WIDTH, tokens.brand);
    }
    link
}

#[cfg(test)]
mod tests {
    use super::{Arrows, SeeAll};

    fn arrows(offset: f32, content: f32, viewport: f32) -> Arrows {
        Arrows::of(offset, content, viewport)
    }

    #[test]
    fn no_arrows_while_the_cards_fit() {
        let fits = arrows(0., 1000., 1200.);
        assert!(!fits.shown);
        // A row exactly as wide as the viewport has nothing to page.
        assert!(!arrows(0., 1200., 1200.).shown);
    }

    #[test]
    fn arrows_grey_out_at_each_end() {
        let start = arrows(0., 2000., 1200.);
        assert!(start.shown);
        assert!(start.at_start);
        assert!(!start.at_end);
        let middle = arrows(400., 2000., 1200.);
        assert!(!middle.at_start);
        assert!(!middle.at_end);
        // A page past the end is clamped by the scroll area, which lands here.
        let end = arrows(800., 2000., 1200.);
        assert!(!end.at_start);
        assert!(end.at_end);
    }

    #[test]
    fn see_all_defaults_unselected() {
        let see_all = SeeAll::new("See all", "See all films");
        assert_eq!(see_all.label, "See all");
        assert_eq!(see_all.name, "See all films");
        assert!(!see_all.selected);
        assert!(see_all.selected(true).selected);
    }
}
