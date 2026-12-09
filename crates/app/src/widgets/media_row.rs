//! An item as an inset row of a list: a season's episodes and a playlist's entries
//! ([`MediaRow`]), a playlist's entry ([`entry`]), a series' seasons ([`season`]) and a
//! player's chapter ([`chapter`]). Inset like `AvatarRow`: `inset` at rest, `inset_hover`
//! under the pointer or a page's cursor (with the keyboard's ring inside), `radius_control`,
//! [`GAP`] apart.
//!
//! An episode row has the item's wide image, its heading in `ink`, a muted line under it, up
//! to three lines of overview in `ink_muted`, and at its right end a round Watched toggle. A
//! [`MediaRow::compact`] row is smaller (a 160x90 image, two lines of overview) for lists laid
//! out in columns ([`episode_columns`]), so a long season fits in about a window. A phone's
//! row ([`MediaRow::phone`]) has no fill at rest and its overview under the image and words.
//!
//! Presses are the caller's, chained through the [build](MediaRow::build) closures as
//! `widgets::avatar_row` does: the row's press and the Watched toggle's (the toggle is the
//! inner button, so it takes its own presses). A playlist entry's up/down/remove handles
//! (`widgets::list_row`) are not ported yet, so [`entry`] draws no handles and keeps none of
//! their room; the item page's port adds them with that widget.

use rune::{Color, Cx, El, col, el, row, text};

use jellyfin::ImageRequest;
use jellyfin::models::BaseItemDto;

use crate::app::State;
use crate::i18n::tr;
use crate::item_menu::is_played;
use crate::theme::Tokens;
use crate::theme::text as text_style;
use crate::widgets::focus;
use crate::widgets::image;
use crate::widgets::round_button;
use crate::widgets::surface;
use crate::widgets::text::{LANDSCAPE_H, LANDSCAPE_W, poster_image, runtime_text};

/// Between the rows of a list.
pub const GAP: f32 = surface::GAP_ITEM;
/// The room inside a row, round its image.
const PAD: f32 = 10.;
/// Between the heading, the line under it and the overview.
const LINE_GAP: f32 = 4.;
/// The image's corners, concentric enough with the row's inside its padding.
const IMAGE_RADIUS: f32 = 6.;
/// The check glyphs of the Watched toggle: outlined at rest, a filled circle while watched.
const CHECK: &str = "\u{e668}";
const CHECK_CIRCLE: &str = "\u{f0be}";
/// A season row's chevron, turned up while its episodes show.
#[allow(dead_code)]
const EXPAND_LESS: &str = "\u{e5ce}";
#[allow(dead_code)]
const EXPAND_MORE: &str = "\u{e5cf}";

/// What changes between a full row and a compact one.
struct Size {
    image_w: f32,
    image_h: f32,
    /// Between the image, the text and the toggle.
    gap: f32,
    watched: f32,
    watched_icon: f32,
    /// How many lines of overview show.
    overview_rows: usize,
}

/// A row on a line of its own (its overview clamped to 3 lines).
const FULL: Size = Size {
    image_w: LANDSCAPE_W,
    image_h: LANDSCAPE_H,
    gap: 16.,
    watched: 36.,
    watched_icon: 20.,
    overview_rows: 3,
};

/// A row in a list of columns.
const COMPACT: Size = Size {
    image_w: 160.,
    image_h: 90.,
    gap: 14.,
    watched: 32.,
    watched_icon: 18.,
    overview_rows: 2,
};

/// The narrowest a compact row gets before the list takes fewer columns.
pub const EPISODE_MIN_W: f32 = 420.;

/// A season row's height, and the narrowest one gets before the list takes fewer columns.
#[allow(dead_code)]
const SEASON_H: f32 = 84.;
pub const SEASON_MIN_W: f32 = 300.;

/// A chapter row's thumbnail: its room round it, and the corners of the row and the picture.
pub const CHAPTER_THUMB_W: f32 = 128.;
const CHAPTER_THUMB_H: f32 = 72.;
const CHAPTER_PAD: f32 = 8.;
const CHAPTER_ROW_RADIUS: f32 = 10.;
const CHAPTER_IMAGE_RADIUS: f32 = 6.;
/// Between the thumbnail and the chapter's name.
const CHAPTER_TEXT_GAP: f32 = 14.;

/// A phone's row ([`MediaRow::phone`]): the image's size, the Watched toggle's, and how many
/// lines the heading and the overview take.
const PHONE_IMAGE_W: f32 = 136.;
const PHONE_IMAGE_H: f32 = 76.5;
const PHONE_WATCHED: f32 = 36.;
const PHONE_WATCHED_ICON: f32 = 20.;
const PHONE_HEADING_ROWS: usize = 2;
const PHONE_OVERVIEW_ROWS: usize = 2;
/// Between a phone's rows, which have no fill to set them apart.
pub const PHONE_GAP: f32 = 18.;

/// An episode (or playlist entry) as an inset row. Build it with [`MediaRow::build`], giving
/// the row's press and the Watched toggle's.
pub struct MediaRow<'a> {
    item: &'a BaseItemDto,
    image: Option<ImageRequest>,
    heading: &'a str,
    detail: &'a str,
    overview: Option<&'a str>,
    played: bool,
    highlighted: bool,
    compact: bool,
    phone: bool,
}

impl<'a> MediaRow<'a> {
    /// `item` is what the image's placeholder comes from; `heading` names the row.
    pub fn new(item: &'a BaseItemDto, image: Option<ImageRequest>, heading: &'a str, detail: &'a str) -> Self {
        Self {
            item,
            image,
            heading,
            detail,
            overview: None,
            played: false,
            highlighted: false,
            compact: false,
            phone: false,
        }
    }

    /// A phone's row (`layout::Size::Compact`): no fill at rest, the image and beside it the
    /// heading on up to two lines, the detail under it and the Watched toggle at the right;
    /// the overview's first two lines under them across the width.
    pub fn phone(mut self, phone: bool) -> Self {
        self.phone = phone;
        self
    }

    pub fn overview(mut self, overview: Option<&'a str>) -> Self {
        self.overview = overview.filter(|text| !text.is_empty());
        self
    }

    pub fn played(mut self, played: bool) -> Self {
        self.played = played;
        self
    }

    /// The page's cursor is on it.
    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    /// The smaller row, for a list in columns.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Draws the row across the width it's given. `on_press` is the row's press and
    /// `on_watched` the toggle's.
    pub fn build<F, G>(self, on_press: F, on_watched: G, s: &State, cx: &mut Cx<State>) -> El
    where
        F: Fn(&mut State) + 'static,
        G: Fn(&mut State) + 'static,
    {
        if self.phone {
            return self.build_phone(on_press, on_watched, s, cx);
        }
        let size = if self.compact { &COMPACT } else { &FULL };
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let fill = if self.highlighted {
            tokens.inset_hover
        } else {
            tokens.inset
        };
        // The row is as tall as its picture or its words, whichever is more (the egui version
        // measured the wrapped overview; here the line count is the caller's own cap).
        let text_h = 20. * scale
            + if self.detail.is_empty() {
                0.
            } else {
                LINE_GAP + 18. * scale
            }
            + self
                .overview
                .map_or(0., |_| LINE_GAP + size.overview_rows as f32 * 18. * scale);
        let height = size.image_h.max(text_h) + 2. * PAD;
        let mut words = col().key("media-row-words").grow(1.0).shrink().gap(LINE_GAP).child(
            text(self.heading.to_owned())
                .w_full()
                .truncate_fade()
                .font(text_style::style("base", scale))
                .color(tokens.ink),
        );
        if !self.detail.is_empty() {
            words = words.child(
                text(self.detail.to_owned())
                    .w_full()
                    .truncate_fade()
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        if let Some(overview) = self.overview {
            words = words.child(
                text(overview.to_owned())
                    .w_full()
                    .wrap()
                    .max_lines(size.overview_rows)
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        let mut row_el = row()
            .key("media-row")
            .role("button")
            .label(self.heading.to_owned())
            .w_full()
            .h(height)
            .radius(tokens.radius_control)
            .fill(fill)
            .hover(tokens.inset_hover)
            .px(PAD)
            .py(PAD)
            .gap(size.gap)
            .center_y()
            .focusable(false)
            .child(image::show_item(
                self.image.as_ref(),
                self.item,
                size.image_w,
                size.image_h,
                IMAGE_RADIUS,
                s,
                cx,
            ))
            .child(words)
            .child(watched_toggle(
                self.played,
                size.watched,
                size.watched_icon,
                &tokens,
                scale,
                on_watched,
            ));
        if self.highlighted {
            // The cursor's ring, as a brand border inside the row's own edge (the egui
            // version drew the shared focus ring there; a full-width row has no measured
            // rect to ring here).
            row_el = row_el.border(focus::WIDTH, tokens.brand);
        }
        row_el.on_press(on_press)
    }

    /// [`MediaRow::phone`]'s row across the width it's given.
    fn build_phone<F, G>(self, on_press: F, on_watched: G, s: &State, cx: &mut Cx<State>) -> El
    where
        F: Fn(&mut State) + 'static,
        G: Fn(&mut State) + 'static,
    {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let mut words = col().key("media-row-words").grow(1.0).shrink().gap(LINE_GAP).child(
            text(self.heading.to_owned())
                .w_full()
                .wrap()
                .max_lines(PHONE_HEADING_ROWS)
                .font(text_style::style("base", scale))
                .color(tokens.ink),
        );
        if !self.detail.is_empty() {
            words = words.child(
                text(self.detail.to_owned())
                    .w_full()
                    .truncate_fade()
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        let mut row_el = col()
            .key("media-row")
            .role("button")
            .label(self.heading.to_owned())
            .w_full()
            .radius(tokens.radius_control)
            .hover(tokens.inset_hover)
            .focusable(false)
            .child(
                row()
                    .key("media-row-top")
                    .w_full()
                    .gap(12.)
                    .center_y()
                    .child(image::show_item(
                        self.image.as_ref(),
                        self.item,
                        PHONE_IMAGE_W,
                        PHONE_IMAGE_H,
                        IMAGE_RADIUS,
                        s,
                        cx,
                    ))
                    .child(words)
                    .child(watched_toggle(
                        self.played,
                        PHONE_WATCHED,
                        PHONE_WATCHED_ICON,
                        &tokens,
                        scale,
                        on_watched,
                    )),
            );
        if let Some(overview) = self.overview {
            row_el = row_el.child(
                text(overview.to_owned())
                    .w_full()
                    .wrap()
                    .max_lines(PHONE_OVERVIEW_ROWS)
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        if self.highlighted {
            row_el = row_el.fill(tokens.inset_hover).border(focus::WIDTH, tokens.brand);
        }
        row_el.on_press(on_press)
    }
}

/// The round Watched toggle at a row's right end: a filled check circle in brand while the
/// item is watched, an outlined check in the muted ink otherwise. Clicks only (a page's own
/// keyboard owns Space and Enter), so it is never a Tab stop.
fn watched_toggle<G>(played: bool, size: f32, icon_size: f32, tokens: &Tokens, scale: f32, on_watched: G) -> El
where
    G: Fn(&mut State) + 'static,
{
    round_button::icon_button(
        if played { CHECK_CIRCLE } else { CHECK },
        &tr!("widget-watched-key"),
        size,
        icon_size,
        Some(played),
        false,
        true,
        None,
        tokens,
        scale,
    )
    .key("watched-toggle")
    .focusable(false)
    .on_press(on_watched)
}

/// A playlist entry's row: this tall, and its poster's size.
pub const ENTRY_H: f32 = 62.;
const ENTRY_IMAGE_W: f32 = 36.;
const ENTRY_IMAGE_H: f32 = 50.;
/// The number's column at the row's left, and where the poster and its text begin.
const ENTRY_NUMBER_W: f32 = 44.;
#[allow(dead_code)]
const ENTRY_TEXT_GAP: f32 = 14.;
/// The room at the row's right end, the Watched toggle's size, and the gap before it.
const ENTRY_RIGHT: f32 = 14.;
const ENTRY_WATCHED: f32 = 32.;
const ENTRY_WATCHED_ICON: f32 = 18.;
const ENTRY_GAP: f32 = 12.;
/// Between an entry's name and its year and genres.
const DETAIL_GAP: f32 = 2.;

/// A playlist's entry as a row (Spotlight's): its place's number, its poster 36x50, the name
/// over `detail` (the year and genres), the runtime at the right and the Watched toggle
/// beside it. No fill at rest, so a long playlist reads as a list. `on_press` is the row's
/// press and `on_watched` the toggle's. (The up/down/remove handles arrive with
/// `widgets::list_row`'s port.)
#[allow(clippy::too_many_arguments)]
pub fn entry<F, G>(
    item: &BaseItemDto,
    number: usize,
    detail: &str,
    highlighted: bool,
    on_press: F,
    on_watched: G,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
    G: Fn(&mut State) + 'static,
{
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let mut words = col().key("entry-words").grow(1.0).shrink().gap(DETAIL_GAP).child(
        text(item.name.clone())
            .w_full()
            .truncate_fade()
            .font(text_style::style("base", scale))
            .color(tokens.ink),
    );
    if !detail.is_empty() {
        words = words.child(
            text(detail.to_owned())
                .w_full()
                .truncate_fade()
                .font(text_style::style("xs", scale))
                .color(tokens.ink_muted),
        );
    }
    let runtime = item.run_time_ticks.map(runtime_text).unwrap_or_default();
    let mut row_el = row()
        .key("playlist-entry")
        .role("button")
        .label(item.name.clone())
        .w_full()
        .h(ENTRY_H)
        .radius(tokens.radius_control)
        .hover(tokens.inset_hover)
        .pr(ENTRY_RIGHT)
        .gap(ENTRY_GAP)
        .center_y()
        .focusable(false)
        .child(
            el().key("entry-number").w(ENTRY_NUMBER_W).center().child(
                text(number.to_string())
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            ),
        )
        .child(image::show_item(
            poster_image(item).as_ref(),
            item,
            ENTRY_IMAGE_W,
            ENTRY_IMAGE_H,
            IMAGE_RADIUS,
            s,
            cx,
        ))
        .child(words);
    if !runtime.is_empty() {
        row_el = row_el.child(
            text(runtime)
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted),
        );
    }
    row_el = row_el
        .child(watched_toggle(
            is_played(item),
            ENTRY_WATCHED,
            ENTRY_WATCHED_ICON,
            &tokens,
            scale,
            on_watched,
        ))
        .on_press(on_press);
    if highlighted {
        row_el = row_el.fill(tokens.inset_hover).border(focus::WIDTH, tokens.brand);
    }
    row_el
}

/// How many compact rows fit across `width`, each at least [`EPISODE_MIN_W`] wide.
pub fn episode_columns(width: f32) -> usize {
    (((width + GAP) / (EPISODE_MIN_W + GAP)).floor() as usize).max(1)
}

/// How many season rows fit across `width`, each at least [`SEASON_MIN_W`] wide.
pub fn season_columns(width: f32) -> usize {
    (((width + GAP) / (SEASON_MIN_W + GAP)).floor() as usize).max(1)
}

/// A series' season as an inset row `width` wide: its poster, its name, `line` under it in
/// `ink_muted` (how many episodes, how many are left), and a chevron at the right end. `open`
/// says its episodes are showing: the row stays `inset_hover`, with a `brand` bar at its left
/// and the chevron turned up in `brand`. `on_press` is the row's press.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn season<F>(
    item: &BaseItemDto,
    poster: Option<ImageRequest>,
    line: &str,
    width: f32,
    open: bool,
    highlighted: bool,
    on_press: F,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let fill = if highlighted || open {
        tokens.inset_hover
    } else {
        tokens.inset
    };
    let poster_h = SEASON_H - 2. * PAD;
    let (chevron, chevron_color) = if open {
        (EXPAND_LESS, tokens.brand)
    } else {
        (EXPAND_MORE, tokens.ink_muted)
    };
    let mut row_el = row()
        .key("season-row")
        .role("button")
        .label(item.name.clone())
        .w(width)
        .h(SEASON_H)
        .radius(tokens.radius_control)
        .fill(fill)
        .hover(tokens.inset_hover)
        .px(PAD + 4.)
        .py(PAD)
        .gap(14.)
        .center_y()
        .focusable(false)
        .child(image::show(
            poster.as_ref(),
            Some(item),
            poster_h * 2. / 3.,
            poster_h,
            IMAGE_RADIUS,
            s,
            cx,
        ))
        .child(
            col()
                .key("season-words")
                .grow(1.0)
                .shrink()
                .gap(2.)
                .child(
                    text(item.name.clone())
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("base", scale))
                        .color(tokens.ink),
                )
                .child(
                    text(line.to_owned())
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink_muted),
                ),
        )
        .child(round_button::glyph(chevron, 24., chevron_color, true))
        .on_press(on_press);
    if open {
        // The brand bar at the row's left edge (list_row::open_bar's port).
        row_el = row_el.child(
            el().key("season-open-bar")
                .w(3.)
                .h(SEASON_H)
                .fill(tokens.brand)
                .absolute(0., 0.),
        );
    }
    if highlighted {
        row_el = row_el.border(focus::WIDTH, tokens.brand);
    }
    row_el
}

/// A chapter row's colours, from the caller: the player draws it over the video, in its own
/// dark set.
pub struct ChapterColours {
    /// The current chapter's row, and its name.
    pub current: Color,
    pub ink_current: Color,
    /// A row under the pointer.
    pub hover: Color,
    pub ink: Color,
    pub ink_muted: Color,
}

/// A chapter of the player's chapters menu: its thumbnail (when the server extracted them),
/// its name over its start, centred on the thumbnail. The current one is tinted
/// `colours.current` with its name in `colours.ink_current`; a row under the pointer takes
/// `colours.hover`. `on_press` is the row's press. (Distinct from
/// `widgets::card::chapter`, the wide chapter *card* an item page shows.)
#[allow(clippy::too_many_arguments)]
pub fn chapter<F>(
    image: Option<&ImageRequest>,
    name: &str,
    start: &str,
    current: bool,
    colours: ChapterColours,
    on_press: F,
    s: &State,
    cx: &mut Cx<State>,
) -> El
where
    F: Fn(&mut State) + 'static,
{
    let scale = s.text_scale(cx);
    let name_color = if current { colours.ink_current } else { colours.ink };
    let mut row_el = row()
        .key("chapter-row")
        .role("button")
        .label(format!("{name}, {start}"))
        .w_full()
        .h(CHAPTER_THUMB_H + 2. * CHAPTER_PAD)
        .radius(CHAPTER_ROW_RADIUS)
        .hover(colours.hover)
        .px(CHAPTER_PAD)
        .py(CHAPTER_PAD)
        .gap(CHAPTER_TEXT_GAP)
        .center_y()
        .focusable(false)
        .child(image::show(
            image,
            None,
            CHAPTER_THUMB_W,
            CHAPTER_THUMB_H,
            CHAPTER_IMAGE_RADIUS,
            s,
            cx,
        ))
        .child(
            col()
                .key("chapter-words")
                .grow(1.0)
                .shrink()
                .gap(2.)
                .child(
                    text(name.to_owned())
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("base", scale))
                        .color(name_color),
                )
                .child(
                    text(start.to_owned())
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("sm", scale))
                        .color(colours.ink_muted),
                ),
        )
        .on_press(on_press);
    if current {
        row_el = row_el.fill(colours.current);
    }
    row_el
}

#[cfg(test)]
mod tests {
    use super::{EPISODE_MIN_W, GAP, SEASON_MIN_W, episode_columns, season_columns};

    /// The column counts the old egui layout test pinned: each column at least its minimum
    /// wide, gaps between them, and never fewer than one.
    #[test]
    fn columns_fit_their_minimum_widths() {
        // One column until two minima (plus the gap between them) fit.
        assert_eq!(episode_columns(EPISODE_MIN_W), 1);
        assert_eq!(episode_columns(2. * EPISODE_MIN_W + GAP - 1.), 1);
        assert_eq!(episode_columns(2. * EPISODE_MIN_W + GAP), 2);
        assert_eq!(episode_columns(3. * EPISODE_MIN_W + 2. * GAP), 3);
        assert_eq!(episode_columns(0.), 1);
        assert_eq!(season_columns(SEASON_MIN_W), 1);
        assert_eq!(season_columns(2. * SEASON_MIN_W + GAP), 2);
        assert_eq!(season_columns(4. * SEASON_MIN_W + 3. * GAP), 4);
    }
}
