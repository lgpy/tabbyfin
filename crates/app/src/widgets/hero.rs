//! The hero at the top of Spotlight's pages: the item's backdrop edge to edge, veiled from the
//! left so its words read on any picture, washed at the top for the floating bar and faded into
//! the page at the bottom, with the name (its logo art where the server has one), the meta line,
//! a tagline and the synopsis over it, then the caller's actions and how far through the item is.
//!
//! Views compose, widgets draw: the picture, the veils, the words and the progress are the
//! hero's; what the actions are is the page's (Home's *Resume* and *Details*, an item's
//! *Play* with its round toggles), so [`Hero::show`] hands its action row to a closure. The
//! buttons over a picture are [`crate::widgets::button`]'s (`brand_note`, `frosted` and
//! `frosted_round`), sized by [`HERO_ACTION`].
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*): the veil solid over the left 360 and clear
//! by 780, the words at x 40, the name at 44 (48 on an item's page) or its logo at most 2.2
//! times that tall and 360 wide, the synopsis 520 wide. A hero takes [`Hero::flow`] of the page's
//! flow and paints [`Hero::height`]: Home's next row rises into its bottom edge, which is why the
//! two differ there.

use std::time::{Duration, SystemTime};

use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, FontId, Layout, Pos2, Rect, Response, Sense, TextFormat, Ui, UiBuilder, pos2, vec2,
};
use egui_material_icons::icons::ICON_STAR;
use jellyfin::ImageRequest;
use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};

use crate::i18n::tr;
use crate::images::ImageCache;
use crate::motion;
use crate::theme::{self, text};
use crate::widgets::text::{episode_label, runtime_text};
use crate::widgets::{backdrop, focus, image, progress, round_button};

/// How wide a hero's backdrop is asked for.
const BACKDROP_W: u32 = 1920;
/// The words' distance from the left edge of the window.
pub const WORDS_X: f32 = 40.;
/// How wide the synopsis, a tagline and the actions are.
pub const OVERVIEW_W: f32 = 520.;
/// The name's size (44), and an item's (48) with [`Hero::name_size`].
pub const NAME: f32 = 44.;
/// How tall a logo is drawn at most: [`LOGO_TIMES`] the name's 44 points, whatever size an item's
/// page draws its fallback name at, and how wide.
const LOGO_TIMES: f32 = 2.2;
const LOGO_MAX_W: f32 = 360.;
/// The room the picture's top is darkened to carry the floating bar, and the hero's bottom that
/// fades into the page at most.
const TOP_WASH: f32 = 110.;
const FADE_MAX: f32 = 220.;
/// A phone's hero: the backdrop in a band at its own shape, the words under it on the page, and
/// its actions 48 tall under them.
pub const PHONE_BAND_H: f32 = 300.;
const PHONE_FADE: f32 = 140.;
/// The words' first logo line starts this far above the band's bottom, on its fade, as the
/// picked mockup has them.
const PHONE_WORDS_OVERLAP: f32 = 50.;
const PHONE_ACTION: f32 = 48.;
pub const PHONE_NAME: f32 = 34.;
/// A phone hero's bars: 10 × 5 each, 8 apart, the shown one 44 wide, each taking clicks over 24
/// points of height.
pub const PHONE_BAR_H: f32 = 5.;
const PHONE_BAR_W: f32 = 10.;
const PHONE_BAR_SHOWN_W: f32 = 44.;
const PHONE_BAR_GAP: f32 = 8.;
const PHONE_BAR_HIT_H: f32 = 24.;
const PHONE_LOGO_MAX_W: f32 = 260.;
const PHONE_LOGO_H: f32 = 84.;
/// The veil over the words: solid over this much of the left, clear by the second.
const VEIL_SOLID: f32 = 360.;
const VEIL_CLEAR: f32 = 780.;
/// The words' first line: under the bar, with room for its own line above the name.
const WORDS_TOP: f32 = 104.;
/// The star before the community rating, its size and the room it takes in the line.
const STAR: f32 = 15.;
const STAR_ROOM: f32 = 18.;
/// How far under the actions the progress bar sits, and how wide it is.
const PROGRESS_BELOW: f32 = 14.;
pub const PROGRESS_W: f32 = 300.;
const PROGRESS_H: f32 = 4.;

/// The height of a hero's actions: the same as [`crate::widgets::button::OVER_PICTURE`], which
/// the buttons over a picture are.
pub const HERO_ACTION: f32 = crate::widgets::button::OVER_PICTURE;

/// What a hero shows, from its item and the page it heads.
pub struct Hero<'a> {
    item: &'a BaseItemDto,
    /// The item whose picture heads the hero where it isn't the hero's own: a collection with no
    /// backdrop of its own leads with a film of its own.
    picture: Option<&'a BaseItemDto>,
    height: f32,
    /// How much of the page's flow it takes: its height, unless the next row rises into it.
    flow: Option<f32>,
    name_size: f32,
    /// The name as these words rather than the item's own (an episode's "S4:E1 · Name").
    name_text: Option<String>,
    /// A line above the name (CONTINUE WATCHING, COLLECTION, MOVIES · 48 FILMS).
    overline: Option<String>,
    /// Whether the overline is a link, which [`Shown::overline`] hands back to its page.
    overline_link: bool,
    /// The item's tagline, under the meta line, where it has one.
    tagline: bool,
    /// How many lines of the synopsis: 2 on Home, 3 on an item's page, none on a collection's
    /// or a playlist's.
    overview_lines: usize,
    /// The meta line's tail after its rating: the genres, or when it ends.
    tail: Option<String>,
    /// The runtime the meta line and `Ends at` say, when the page has a version chosen (an
    /// item's own source otherwise).
    runtime: Option<Ticks>,
    /// The meta line without the runtime and the ratings (a show's: its year, its seasons and
    /// its genres).
    plain_meta: bool,
    /// How far the bottom fades into the page; [`FADE_MAX`] unless the page says otherwise.
    fade: Option<f32>,
    /// How far through the item, for the bar under the actions.
    progress: Option<f32>,
    /// Where the actions' row sits, from the hero's top, when the words are stacked up from it
    /// rather than down from [`WORDS_TOP`]: Home's hero changes items under the pointer, and its
    /// buttons stay put.
    actions_at: Option<f32>,
    /// The item the hero is turning from, and when the turn began: the picture crossfades from
    /// it and the new item's words rise and fade in.
    turning: Option<(&'a BaseItemDto, f64)>,
    /// A phone's hero: the side margin its words and actions keep. `None` for Spotlight's.
    phone: Option<f32>,
    /// How far a phone hero's words start above the band's bottom.
    phone_overlap: f32,
    /// The picture over a hero where it isn't the item's backdrop: an episode's still.
    art: Option<ImageRequest>,
}

/// A hero drawn on a page: its rectangle (all of it, past the flow when the next row rises into
/// it).
pub struct Shown {
    pub rect: Rect,
    /// The overline's response when it's a link ([`Hero::overline_link`]): a click opens the
    /// page it names (an episode's series).
    pub overline: Option<Response>,
}

impl<'a> Hero<'a> {
    /// A hero for `item`, `height` tall.
    pub fn new(item: &'a BaseItemDto, height: f32) -> Self {
        Self {
            item,
            picture: None,
            height,
            flow: None,
            name_size: NAME,
            name_text: None,
            overline: None,
            overline_link: false,
            tagline: false,
            overview_lines: 2,
            tail: None,
            runtime: None,
            plain_meta: false,
            fade: None,
            progress: None,
            actions_at: None,
            turning: None,
            phone: None,
            phone_overlap: PHONE_WORDS_OVERLAP,
            art: None,
        }
    }

    /// A phone's hero: the backdrop in its own 300-point band, the words left-aligned under it
    /// at `side` from the window's edges, and the actions 48 tall under them. The caller draws
    /// the actions; [`phone_bars`] goes under them, centred.
    pub fn phone(mut self, side: f32) -> Self {
        self.phone = Some(side);
        self
    }

    /// How far a phone hero's words start above the band's bottom: Home's 50, an item page's 70.
    pub fn phone_overlap(mut self, overlap: f32) -> Self {
        self.phone_overlap = overlap;
        self
    }

    /// The picture over the hero where it isn't the item's backdrop: an episode's still.
    pub fn art(mut self, request: ImageRequest) -> Self {
        self.art = Some(request);
        self
    }

    /// How much of the page's flow the hero takes, when it isn't all of its height: Home's
    /// *Continue Watching* starts inside the hero's own bottom.
    pub fn flow(mut self, flow: f32) -> Self {
        self.flow = Some(flow);
        self
    }

    /// The item whose picture heads the hero, where it isn't the hero's own: a collection or a
    /// playlist with no backdrop of its own leads with its first entry that has one.
    pub fn picture_item(mut self, item: &'a BaseItemDto) -> Self {
        self.picture = Some(item);
        self
    }

    /// The name at a page's own size: [`NAME`], or [`ITEM_NAME`] on an item's page.
    pub fn name_size(mut self, size: f32) -> Self {
        self.name_size = size;
        self
    }

    /// The name as these words rather than the item's own: an episode's "S4:E1 · Name", which is
    /// where the logo would be. The meta line leaves the episode's label out, since the name has
    /// it.
    pub fn name_text(mut self, text: impl Into<String>) -> Self {
        self.name_text = Some(text.into());
        self
    }

    pub fn overline(mut self, text: impl Into<String>) -> Self {
        self.overline = Some(text.into());
        self
    }

    /// [`Self::overline`] as a link: drawn with a ›, and its response is [`Shown::overline`] for
    /// the page to open what it names.
    pub fn overline_link(mut self, text: impl Into<String>) -> Self {
        self.overline_link = true;
        self.overline(text)
    }

    /// The item's tagline under the meta line, where it has one.
    pub fn tagline(mut self) -> Self {
        self.tagline = true;
        self
    }

    pub fn overview_lines(mut self, lines: usize) -> Self {
        self.overview_lines = lines;
        self
    }

    /// What ends the meta line after its rating ("Thriller, Drama", "Ends at 23:41").
    pub fn tail(mut self, tail: impl Into<String>) -> Self {
        self.tail = Some(tail.into());
        self
    }

    /// The runtime to say in place of the item's own: the chosen version's.
    pub fn runtime(mut self, runtime: Option<Ticks>) -> Self {
        self.runtime = runtime;
        self
    }

    /// The meta line without the runtime and the ratings, for a show's page: its year, its
    /// seasons and its genres.
    pub fn plain_meta(mut self) -> Self {
        self.plain_meta = true;
        self
    }

    /// How far the bottom fades into the page.
    pub fn fade(mut self, fade: f32) -> Self {
        self.fade = Some(fade);
        self
    }

    /// The actions' row at `y` from the hero's top, whatever the words above it take: they're
    /// stacked up from it, a logo, a long name or a missing synopsis moving the words and never
    /// the buttons. Words too tall for the room under [`WORDS_TOP`] (a large text size) still
    /// start there, and push the row down.
    pub fn actions_at(mut self, y: f32) -> Self {
        self.actions_at = Some(y);
        self
    }

    /// A bar under the actions: how far through the item it is.
    pub fn progress(mut self, fraction: f32) -> Self {
        self.progress = Some(fraction);
        self
    }

    /// The item the hero is turning from, and when the turn began (egui's clock): the picture
    /// crossfades from `from`'s over [`motion::CROSSFADE`], and the new item's words rise and
    /// fade in over [`motion::ENTER`]. The new item's buttons take clicks from the first frame.
    /// With animations off the hero is drawn at its end state, as a hard cut.
    pub fn turning(mut self, from: &'a BaseItemDto, since: f64) -> Self {
        self.turning = Some((from, since));
        self
    }

    /// Draws the hero at the top of `ui`, taking its flow, and hands `actions` a `Ui` on the row
    /// under the synopsis (a horizontal layout [`HERO_ACTION`] tall). Returns the hero's
    /// rectangle.
    pub fn show(self, ui: &mut Ui, images: &mut ImageCache, actions: impl FnOnce(&mut Ui)) -> Shown {
        if let Some(side) = self.phone {
            return self.show_phone(ui, images, side, actions);
        }
        let tokens = theme::tokens_of(ui);
        let ctx = ui.ctx().clone();
        let now = ctx.input(|input| input.time);
        let width = ui.available_width();
        let flow = self.flow.unwrap_or(self.height);
        let (space, _) = ui.allocate_exact_size(vec2(width, flow), Sense::hover());
        let rect = Rect::from_min_size(space.min, vec2(width, self.height));
        let fade = self.fade.unwrap_or(FADE_MAX);
        let art = self.picture.unwrap_or(self.item);
        // A turn from the item before this one: its backdrop fades out over this one, and the
        // words below rise and fade in. Only the backdrops crossfade: the veils, the wash and
        // the fade into the page are the same for both and go over them once, since a faded
        // copy of the old one's veils would let its backdrop show through them.
        let turning = self
            .turning
            .filter(|(_, since)| theme::animations(&ctx) && now - since < motion::CROSSFADE);
        ui.painter()
            .extend(backdrop_of(ui, images, rect, art, self.art.as_ref()));
        if let Some((from, since)) = turning {
            let old = backdrop_of(ui, images, rect, from, None);
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(1. - motion::moved(since, now, motion::CROSSFADE));
            painter.extend(old);
            ctx.request_repaint();
        }
        ui.painter().extend(veils(ui, rect, fade));
        let (words_alpha, lift) = match turning {
            Some((_, since)) => {
                let t = motion::progress(since, now, 0., motion::ENTER);
                (t, motion::LIFT * (1. - t))
            }
            None => (1., 0.),
        };
        if words_alpha < 1. {
            ctx.request_repaint();
        }

        let left = rect.left() + WORDS_X;
        // What's left of the line beside the words' 40-point margin either side: a long name or
        // synopsis wraps or ends in an ellipsis inside the window rather than running past it.
        let words_w = (rect.right() - left - WORDS_X).max(1.);
        let (overline, bottom) = motion::faded(ui, words_alpha, |ui| {
            let mut y = rect.top() + WORDS_TOP + lift;
            if let Some(actions) = self.actions_at {
                y = y.max(rect.top() + actions - self.words_height(ui, images, words_w) + lift);
            } else {
                // Stacked down, the name gets the room of the tallest logo and sits at its
                // bottom, so a wide logo or a short name doesn't pull the meta line and the
                // actions up: they're where they are on every item's page. A name taller than
                // that (two lines at a large text size) still pushes them down.
                y += (NAME * LOGO_TIMES + 14. - self.name_height(ui, images, words_w)).max(0.);
            }
            let mut overline = None;
            if let Some(text) = &self.overline {
                let label = text.to_uppercase();
                if self.overline_link {
                    overline = Some(link(
                        ui,
                        pos2(left, y),
                        &label,
                        text,
                        text::font(ui, "xs"),
                        tokens.brand,
                    ));
                } else {
                    let rect = line(ui, pos2(left, y), &label, text::font(ui, "xs"), tokens.brand);
                    painted_label(ui, rect, text, "hero overline");
                }
                y += ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "xs"))) + 4.;
            }
            y = self.name(ui, images, pos2(left - 2., y), tokens, words_w);
            let (meta, spoken) = meta_line(
                ui,
                pos2(left, y),
                self.item,
                self.runtime,
                self.tail.as_deref(),
                self.name_text.is_some(),
                self.plain_meta,
                tokens,
            );
            if !spoken.is_empty() {
                painted_label(ui, meta, &spoken, "hero meta");
            }
            y = meta.bottom() + 10.;
            // Stacked down, the actions sit under the room of a full tagline and synopsis, so a
            // short synopsis or a missing tagline leaves the gap above the buttons rather than
            // moving them.
            let words_end = self.actions_at.is_none().then(|| {
                let base = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "base")));
                let tagline = if self.tagline { base + 8. } else { 0. };
                let overview = match self.overview_lines {
                    0 => 0.,
                    lines => lines as f32 * base + 16.,
                };
                y + tagline + overview
            });
            if self.tagline
                && let Some(tagline) = self.item.taglines.first()
            {
                y = paragraph(
                    ui,
                    pos2(left, y),
                    tagline,
                    text::font(ui, "base"),
                    tokens.ink_muted,
                    words_w.min(OVERVIEW_W),
                    1,
                )
                .bottom()
                    + 8.;
            }
            let overview = self.item.overview.as_deref().unwrap_or_default();
            if self.overview_lines > 0 && !overview.is_empty() {
                let rect = paragraph(
                    ui,
                    pos2(left, y),
                    overview,
                    text::font(ui, "base"),
                    tokens.ink,
                    words_w.min(OVERVIEW_W),
                    self.overview_lines,
                );
                painted_label(ui, rect, overview, "hero overview");
                y = rect.bottom() + 16.;
            }
            if let Some(end) = words_end {
                y = y.max(end);
            }
            let row = Rect::from_min_size(pos2(left, y), vec2(width - 2. * WORDS_X, HERO_ACTION));
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    actions(ui);
                },
            );
            if let Some(fraction) = self.progress {
                let bar = Rect::from_min_size(
                    pos2(left, y + HERO_ACTION + PROGRESS_BELOW),
                    vec2(PROGRESS_W, PROGRESS_H),
                );
                progress::paint(ui, bar, fraction, progress::PICTURE_TRACK, tokens.brand);
            }
            // The page goes on from under the hero: at the end of its flow, or past it where the
            // words and the progress bar took more room (a larger text size), so the next row's
            // title never runs into the hero's own.
            let bottom = match self.progress {
                Some(_) => y + HERO_ACTION + PROGRESS_BELOW + PROGRESS_H,
                None => y + HERO_ACTION,
            };
            (overline, bottom)
        });
        let cursor = ui.cursor().min.y;
        let end = cursor.max(bottom).max(rect.top() + flow);
        if end > cursor {
            ui.add_space(end - cursor);
        }
        Shown { rect, overline }
    }

    /// A phone's hero: the backdrop in a [`PHONE_BAND_H`] band edge to edge, faded into the page
    /// over its bottom [`PHONE_FADE`], the words left-aligned under it at `side`, then the
    /// actions in a `Ui` [`PHONE_ACTION`] tall. A turn crossfades the picture from the item it
    /// left and rises the new words in, as Spotlight's does.
    fn show_phone(self, ui: &mut Ui, images: &mut ImageCache, side: f32, actions: impl FnOnce(&mut Ui)) -> Shown {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|input| input.time);
        let width = ui.available_width();
        let start = ui.cursor().min;
        let band = Rect::from_min_size(start, vec2(width, PHONE_BAND_H));
        let art = self.picture.unwrap_or(self.item);
        ui.painter()
            .extend(backdrop_of(ui, images, band, art, self.art.as_ref()));
        let turning = self
            .turning
            .filter(|(_, since)| theme::animations(&ctx) && now - since < motion::CROSSFADE);
        if let Some((from, since)) = turning {
            let old = backdrop_of(ui, images, band, from, None);
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(1. - motion::moved(since, now, motion::CROSSFADE));
            painter.extend(old);
            ctx.request_repaint();
        }
        ui.painter().extend(phone_veils(ui, band, PHONE_FADE));
        ui.allocate_exact_size(vec2(width, PHONE_BAND_H), Sense::hover());
        let (words_alpha, lift) = match turning {
            Some((_, since)) => {
                let t = motion::progress(since, now, 0., motion::ENTER);
                (t, motion::LIFT * (1. - t))
            }
            None => (1., 0.),
        };
        if words_alpha < 1. {
            ctx.request_repaint();
        }
        let tokens = theme::tokens_of(ui);
        let left = start.x + side;
        let words_w = (width - 2. * side).max(1.);
        let (_, bottom) = motion::faded(ui, words_alpha, |ui| {
            let mut y = ui.cursor().min.y - self.phone_overlap + lift;
            y = self.phone_name(ui, images, pos2(left, y), tokens, words_w);
            let (meta, spoken) = meta_line(
                ui,
                pos2(left, y),
                self.item,
                self.runtime,
                self.tail.as_deref(),
                self.name_text.is_some(),
                self.plain_meta,
                tokens,
            );
            if !spoken.is_empty() {
                painted_label(ui, meta, &spoken, "hero meta");
            }
            y = meta.bottom() + 10.;
            let overview = self.item.overview.as_deref().unwrap_or_default();
            if self.overview_lines > 0 && !overview.is_empty() {
                let rect = paragraph(
                    ui,
                    pos2(left, y),
                    overview,
                    text::font(ui, "base"),
                    tokens.ink,
                    words_w,
                    self.overview_lines,
                );
                painted_label(ui, rect, overview, "hero overview");
                y = rect.bottom() + 16.;
            }
            let row = Rect::from_min_size(pos2(left, y), vec2(words_w, PHONE_ACTION));
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.;
                    actions(ui);
                },
            );
            ((), y + PHONE_ACTION)
        });
        let cursor = ui.cursor().min.y;
        let bottom = bottom.max(cursor);
        if bottom > cursor {
            ui.add_space(bottom - cursor);
        }
        let rect = Rect::from_min_max(start, pos2(start.x + width, bottom));
        Shown { rect, overline: None }
    }

    /// A phone's name: the item's logo art at most 260 × 84, or the name at 34, at `at`.
    /// Returns the y under it.
    fn phone_name(&self, ui: &mut Ui, images: &mut ImageCache, at: Pos2, tokens: &theme::Tokens, words_w: f32) -> f32 {
        if let Some(text) = &self.name_text {
            let rect = paragraph(
                ui,
                at,
                text,
                FontId::proportional(self.name_size),
                tokens.ink,
                words_w.min(600.),
                2,
            );
            painted_label(ui, rect, text, "hero name");
            return rect.bottom() + 10.;
        }
        if let Some(request) = self.item.image(ImageType::Logo) {
            // Twice the 260 points it's drawn at most, so it stays sharp on a high-DPI screen.
            let request = request.fill_width(2 * PHONE_LOGO_MAX_W as u32);
            if let Some(texture) = images.get(&request) {
                let size = texture.size_vec2();
                let ratio = (size.x / size.y.max(1.)).max(0.05);
                let height = PHONE_LOGO_H.min(PHONE_LOGO_MAX_W / ratio);
                let rect = Rect::from_min_size(at, vec2(height * ratio, height));
                let tint = if !tokens.dark && images.is_white_logo(&request).unwrap_or(false) {
                    tokens.ink
                } else {
                    Color32::WHITE
                };
                egui::Image::new(&texture).tint(tint).paint_at(ui, rect);
                painted_label(ui, rect, &self.item.name, "hero name");
                return rect.bottom() + 12.;
            }
        }
        let rect = paragraph(
            ui,
            at,
            &self.item.name,
            FontId::proportional(self.name_size),
            tokens.ink,
            words_w.min(600.),
            2,
        );
        painted_label(ui, rect, &self.item.name, "hero name");
        rect.bottom() + 10.
    }

    /// How tall the words above the actions are, with the room under each: what [`Self::show`]
    /// draws from the overline to the synopsis, measured the same way.
    fn words_height(&self, ui: &Ui, images: &mut ImageCache, words_w: f32) -> f32 {
        let row = |ui: &Ui, size: &str| ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, size)));
        let mut height = 0.;
        if self.overline.is_some() {
            height += row(ui, "xs") + 4.;
        }
        height += self.name_height(ui, images, words_w);
        height += row(ui, "sm") + 10.;
        if self.tagline
            && let Some(tagline) = self.item.taglines.first()
        {
            let font = text::font(ui, "base");
            height += wrapped(ui, tagline, font, Color32::WHITE, words_w.min(OVERVIEW_W), 1)
                .size()
                .y
                + 8.;
        }
        let overview = self.item.overview.as_deref().unwrap_or_default();
        if self.overview_lines > 0 && !overview.is_empty() {
            let font = text::font(ui, "base");
            let lines = self.overview_lines;
            height += wrapped(ui, overview, font, Color32::WHITE, words_w.min(OVERVIEW_W), lines)
                .size()
                .y
                + 16.;
        }
        height
    }

    /// How much room [`Self::name`] takes, with the room under it.
    fn name_height(&self, ui: &Ui, images: &mut ImageCache, words_w: f32) -> f32 {
        let font = FontId::proportional(self.name_size);
        if let Some(text) = &self.name_text {
            return wrapped(ui, text, font, Color32::WHITE, words_w.min(600.), 2).size().y + 10.;
        }
        if let Some(request) = self.item.image(ImageType::Logo) {
            let request = request.fill_width(2 * LOGO_MAX_W as u32);
            if let Some(texture) = images.get(&request) {
                let size = texture.size_vec2();
                let ratio = (size.x / size.y.max(1.)).max(0.05);
                return (NAME * LOGO_TIMES).min(LOGO_MAX_W / ratio) + 14.;
            }
        }
        wrapped(ui, &self.item.name, font, Color32::WHITE, words_w.min(600.), 2)
            .size()
            .y
            + 10.
    }

    /// The name: the item's logo art where it has one, drawn at its own proportions, otherwise
    /// the name as words at [`Self::name_size`]. Returns the y under it.
    fn name(&self, ui: &mut Ui, images: &mut ImageCache, at: Pos2, tokens: &theme::Tokens, words_w: f32) -> f32 {
        if let Some(text) = &self.name_text {
            let rect = paragraph(
                ui,
                at,
                text,
                FontId::proportional(self.name_size),
                tokens.ink,
                words_w.min(600.),
                2,
            );
            painted_label(ui, rect, text, "hero name");
            return rect.bottom() + 10.;
        }
        if let Some(request) = self.item.image(ImageType::Logo) {
            // Twice the 360 points it's drawn at most, so it stays sharp on a high-DPI screen.
            let request = request.fill_width(2 * LOGO_MAX_W as u32);
            if let Some(texture) = images.get(&request) {
                let size = texture.size_vec2();
                let ratio = (size.x / size.y.max(1.)).max(0.05);
                let height = (NAME * LOGO_TIMES).min(LOGO_MAX_W / ratio);
                let rect = Rect::from_min_size(at, vec2(height * ratio, height));
                // Logos are nearly always white art: in the light theme that's drawn in the ink,
                // where a coloured one is left as the server has it.
                let tint = if !tokens.dark && images.is_white_logo(&request).unwrap_or(false) {
                    tokens.ink
                } else {
                    Color32::WHITE
                };
                egui::Image::new(&texture).tint(tint).paint_at(ui, rect);
                // Logo art is a picture of the name: the page's title is still read out.
                painted_label(ui, rect, &self.item.name, "hero name");
                return rect.bottom() + 14.;
            }
        }
        let rect = paragraph(
            ui,
            at,
            &self.item.name,
            FontId::proportional(self.name_size),
            tokens.ink,
            words_w.min(600.),
            2,
        );
        painted_label(ui, rect, &self.item.name, "hero name");
        rect.bottom() + 10.
    }
}

/// A painted line's node for AccessKit: text drawn on the page (a hero's name, its overline) is
/// part of what a screen reader reads, and what a test can find it by. `id` keeps two of a
/// page's labels apart.
pub fn painted_label(ui: &Ui, rect: Rect, name: &str, id: &str) {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, name));
}

/// Asks the image cache for what a hero of `item` will draw (its backdrop and its logo, at the
/// sizes [`picture`] and the name ask for), so a hero that changes items has the next one ready
/// rather than showing its blurhash while it loads.
pub fn preload(images: &mut ImageCache, item: &BaseItemDto) {
    if let Some(request) = item.backdrop_image() {
        images.get(&request.fill_width(BACKDROP_W));
    }
    if let Some(request) = item.image(ImageType::Logo) {
        images.get(&request.fill_width(2 * LOGO_MAX_W as u32));
    }
}

/// The picture under a hero's words, for a page laying its own words over one: `item`'s backdrop
/// (or its parent's, for an episode) covering `rect`, the veil solid over the left and clear by
/// [`VEIL_CLEAR`], the wash under the floating bar and the fade into the page over the bottom
/// `fade` points. A person's page washes a film of theirs down further on top of it.
pub fn picture(ui: &Ui, images: &mut ImageCache, rect: Rect, item: &BaseItemDto, fade: f32) -> Vec<egui::Shape> {
    let mut shapes = backdrop_of(ui, images, rect, item, None);
    shapes.extend(veils(ui, rect, fade));
    shapes
}

/// A phone's band of `item`'s backdrop (or its parent's, for an episode) across `rect`, at the
/// page's colour at `wash` opacity all over (a person's page washes a film of theirs down, so it
/// reads as a backdrop rather than the film), then the wash under the floating top row and the
/// fade into the page over its bottom `fade` points.
pub fn phone_picture(
    ui: &Ui,
    images: &mut ImageCache,
    rect: Rect,
    item: &BaseItemDto,
    wash: f32,
    fade: f32,
) -> Vec<egui::Shape> {
    let mut shapes = backdrop_of(ui, images, rect, item, None);
    if wash > 0. {
        let tokens = theme::tokens_of(ui);
        let colour = backdrop::color_at(ui.ctx().viewport_rect(), rect.center().y, tokens).gamma_multiply(wash);
        shapes.push(egui::Shape::rect_filled(rect, 0, colour));
    }
    shapes.extend(phone_veils(ui, rect, fade));
    shapes
}

/// `item`'s backdrop (or its parent's, for an episode) covering `rect`, without the veils. `art`
/// is the picture where the page has one of its own (an episode's still) rather than the item's
/// backdrop.
fn backdrop_of(
    ui: &Ui,
    images: &mut ImageCache,
    rect: Rect,
    item: &BaseItemDto,
    art: Option<&ImageRequest>,
) -> Vec<egui::Shape> {
    let backdrop_request = art.cloned().or_else(|| item.backdrop_image());
    image::banner(ui, images, rect, backdrop_request.as_ref(), Some(item), BACKDROP_W)
}

/// What goes over a phone hero's backdrop: the wash under the floating top row, and the fade
/// into the page over its bottom `fade` points. No left veil: the words sit under the picture,
/// not on it.
fn phone_veils(ui: &Ui, band: Rect, fade: f32) -> [egui::Shape; 2] {
    let tokens = theme::tokens_of(ui);
    let window = ui.ctx().viewport_rect();
    [
        backdrop::wash(
            Rect::from_min_max(band.min, pos2(band.right(), band.top() + TOP_WASH)),
            window,
            0.8,
            0.,
            tokens,
        ),
        backdrop::fade_into(
            Rect::from_min_max(pos2(band.left(), band.bottom() - fade), band.max),
            window,
            0.,
            tokens,
        ),
    ]
}

/// A phone hero's turn bars, centred under its actions at `y`, `2` below them: the desktop's 10
/// × 5 bars, the shown one 44 wide and filling with `over_video::BRAND` as its turn runs, the
/// others white at 59 % (92 % under the pointer) in the dark theme and `ink_muted` at 50 % in
/// the light. `titles` names a bar to AccessKit and its tooltip. Returns the one clicked.
pub fn phone_bars(
    ui: &mut Ui,
    centre: f32,
    y: f32,
    titles: &[String],
    shown: usize,
    through: Option<f32>,
    ringed: Option<usize>,
) -> Option<usize> {
    if titles.is_empty() {
        return None;
    }
    let tokens = theme::tokens_of(ui);
    let width = (titles.len() - 1) as f32 * (PHONE_BAR_W + PHONE_BAR_GAP) + PHONE_BAR_SHOWN_W;
    let mut x = centre - width / 2.;
    let mut clicked = None;
    for (index, title) in titles.iter().enumerate() {
        let is_shown = index == shown;
        let w = if is_shown { PHONE_BAR_SHOWN_W } else { PHONE_BAR_W };
        let bar = Rect::from_min_size(pos2(x, y), vec2(w, PHONE_BAR_H));
        let hit = Rect::from_center_size(bar.center(), vec2(w + PHONE_BAR_GAP, PHONE_BAR_HIT_H));
        let response = ui.interact(hit, ui.scope_id().with(("phone_hero_bar", index)), Sense::CLICK);
        let name = tr!("home-hero-show", name = title.as_str());
        response.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, is_shown, &name));
        let response = response.on_hover_text(title);
        if is_shown {
            progress::paint(
                ui,
                bar,
                through.unwrap_or(1.),
                progress::PICTURE_TRACK,
                crate::theme::over_video::BRAND,
            );
        } else if tokens.dark {
            let alpha = if response.hovered() { 235 } else { 150 };
            ui.painter().rect_filled(
                bar,
                egui::CornerRadius::same((PHONE_BAR_H / 2.).round() as u8),
                Color32::from_white_alpha(alpha),
            );
        } else {
            let track = tokens.ink_muted.gamma_multiply(0.5);
            ui.painter()
                .rect_filled(bar, egui::CornerRadius::same((PHONE_BAR_H / 2.).round() as u8), track);
        }
        if ringed == Some(index) {
            focus::ring(ui, bar, PHONE_BAR_H / 2., focus::Place::Outside);
        }
        if response.clicked() {
            clicked = Some(index);
        }
        x += w + PHONE_BAR_GAP;
    }
    clicked
}

/// What goes over a hero's backdrop: the veil solid over the left and clear by [`VEIL_CLEAR`],
/// the wash under the floating bar, and the fade into the page over the bottom `fade` points.
fn veils(ui: &Ui, rect: Rect, fade: f32) -> Vec<egui::Shape> {
    let tokens = theme::tokens_of(ui);
    let window = ui.ctx().viewport_rect();
    let mut shapes = Vec::new();
    // The veil: the window's colour at the hero's own height, solid under the words and clear
    // well before the picture's middle, so it reads on a bright backdrop too.
    let base = backdrop::color_at(window, rect.center().y, tokens);
    let veil = base.gamma_multiply(0.9);
    shapes.push(egui::Shape::rect_filled(
        Rect::from_min_max(rect.min, pos2(rect.left() + VEIL_SOLID, rect.bottom())),
        0.,
        veil,
    ));
    shapes.push(backdrop::horizontal(
        Rect::from_min_max(
            pos2(rect.left() + VEIL_SOLID, rect.top()),
            pos2(rect.left() + VEIL_CLEAR, rect.bottom()),
        ),
        veil,
        Color32::TRANSPARENT,
    ));
    // The top for the floating bar, and the bottom into the page.
    shapes.push(backdrop::wash(
        Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + TOP_WASH)),
        window,
        0.8,
        0.,
        tokens,
    ));
    shapes.push(backdrop::fade_into(
        Rect::from_min_max(pos2(rect.left(), rect.bottom() - fade), rect.max),
        window,
        0.,
        tokens,
    ));
    shapes
}

/// How long the item has left at its resume point ("1h 2m left"), for a Resume button's note,
/// counted from `runtime` (the chosen version's, when it has one).
pub fn time_left(item: &BaseItemDto, runtime: Option<Ticks>) -> Option<String> {
    let position = item.user_data.as_ref()?.playback_position_ticks;
    let runtime = runtime.filter(|ticks| ticks.0 > 0)?;
    let remaining = Ticks((runtime.0 - position.0).max(0));
    Some(tr!("item-left", time = runtime_text(remaining)))
}

/// When the item will be over if it's started now, in the reader's own time, as a Play or
/// Resume button's note: `ends 23:41`, from what is left of it, counted from `runtime` (the
/// chosen version's, when it has one). `None` without a runtime, or where the system can't say
/// the time.
pub fn ends_note(item: &BaseItemDto, runtime: Option<Ticks>) -> Option<String> {
    let runtime = runtime.filter(|ticks| ticks.0 > 0)?;
    let position = item
        .user_data
        .as_ref()
        .map_or(Ticks(0), |data| data.playback_position_ticks.min(Ticks(runtime.0)));
    let left = Duration::from(Ticks((runtime.0 - position.0).max(0)));
    let (hour, minute) = crate::localtime::hour_minute(SystemTime::now() + left)?;
    Some(tr!("item-ends-note", time = format!("{hour:02}:{minute:02}")))
}

/// A stream language code in its own name: `eng` is English, `pt-br` Brazilian Portuguese (the
/// server's own spelling is kept). A code this doesn't know is upper-cased.
pub fn language_name(code: &str) -> String {
    match code.to_ascii_lowercase().as_str() {
        "eng" | "en" | "en-us" | "en-gb" => "English",
        "spa" | "es" | "es-es" => "Spanish",
        "por" | "pt" => "Portuguese",
        "pt-br" => "Brazilian Portuguese",
        "fra" | "fre" | "fr" => "French",
        "deu" | "ger" | "de" => "German",
        "ita" | "it" => "Italian",
        "jpn" | "ja" => "Japanese",
        "kor" | "ko" => "Korean",
        "zho" | "chi" | "zh" => "Chinese",
        "rus" | "ru" => "Russian",
        "nld" | "dut" | "nl" => "Dutch",
        "swe" | "sv" => "Swedish",
        "nor" | "no" => "Norwegian",
        "dan" | "da" => "Danish",
        "fin" | "fi" => "Finnish",
        "pol" | "pl" => "Polish",
        "tur" | "tr" => "Turkish",
        "ara" | "ar" => "Arabic",
        "hin" | "hi" => "Hindi",
        "heb" | "he" => "Hebrew",
        "ell" | "gre" | "el" => "Greek",
        "ces" | "cze" | "cs" => "Czech",
        "hun" | "hu" => "Hungarian",
        "ron" | "rum" | "ro" => "Romanian",
        "ukr" | "uk" => "Ukrainian",
        "cat" | "ca" => "Catalan",
        "glg" | "gl" => "Galician",
        "eus" | "baq" | "eu" => "Basque",
        "bul" | "bg" => "Bulgarian",
        "hrv" | "scr" | "hr" => "Croatian",
        "srp" | "scc" | "sr" => "Serbian",
        "slk" | "slo" | "sk" => "Slovak",
        "slv" | "sl" => "Slovenian",
        "est" | "et" => "Estonian",
        "lav" | "lv" => "Latvian",
        "lit" | "lt" => "Lithuanian",
        "isl" | "ice" | "is" => "Icelandic",
        "ind" | "id" => "Indonesian",
        "msa" | "may" | "ms" => "Malay",
        "tha" | "th" => "Thai",
        "vie" | "vi" => "Vietnamese",
        "fil" | "tl" | "tgl" => "Filipino",
        "fas" | "per" | "fa" => "Persian",
        "ben" | "bn" => "Bengali",
        "tam" | "ta" => "Tamil",
        "tel" | "te" => "Telugu",
        other => return other.to_uppercase(),
    }
    .to_owned()
}

/// The genres of an item, the first `n` of them, for a meta line's tail.
pub fn genres(item: &BaseItemDto, n: usize) -> String {
    item.genres.iter().take(n).cloned().collect::<Vec<_>>().join(", ")
}

/// The meta line: `S4:E1 · 2026 · 1h 50m · R · ★ 6.8 · <tail>`, the star in `warning` and the
/// rest in `ink_muted`. `runtime` says how long it runs (the item's own unless a version is
/// chosen); `episode` is whether the episode's label starts it, which a name that already
/// carries the label leaves out; `plain` leaves out the runtime and the ratings. Returns its
/// rectangle and the line as words, for AccessKit (the star is a glyph, so the words have it).
#[expect(clippy::too_many_arguments)]
fn meta_line(
    ui: &Ui,
    at: Pos2,
    item: &BaseItemDto,
    runtime: Option<Ticks>,
    tail: Option<&str>,
    episode_label_in_name: bool,
    plain: bool,
    tokens: &theme::Tokens,
) -> (Rect, String) {
    let font = text::font(ui, "sm");
    let row = ui.fonts_mut(|fonts| fonts.row_height(&font));
    let mut x = at.x;
    let put = |x: &mut f32, part: &str| {
        let rect = ui
            .painter()
            .text(pos2(*x, at.y), Align2::LEFT_TOP, part, font.clone(), tokens.ink_muted);
        *x = rect.right();
    };
    let mut parts = Vec::new();
    let mut spoken = Vec::new();
    if item.kind == BaseItemKind::Episode && !episode_label_in_name {
        let label = episode_label(item);
        if !label.is_empty() {
            parts.push(label.clone());
            spoken.push(label);
        }
    }
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
        spoken.push(year.to_string());
    }
    if let Some(ticks) = runtime.filter(|ticks| ticks.0 > 0).filter(|_| !plain) {
        let text = runtime_text(ticks);
        parts.push(text.clone());
        spoken.push(text);
    }
    if let Some(rating) = item.official_rating.as_ref().filter(|_| !plain) {
        parts.push(rating.clone());
        spoken.push(rating.clone());
    }
    if !parts.is_empty() {
        put(&mut x, &parts.join(" · "));
    }
    if let Some(score) = item.community_rating.filter(|_| !plain) {
        if x > at.x {
            put(&mut x, " · ");
        }
        round_button::glyph(ui, pos2(x + 8., at.y + row / 2.), ICON_STAR, STAR, tokens.warning);
        x += STAR_ROOM;
        let score = crate::i18n::decimal(format!("{score:.1}"));
        put(&mut x, &score);
        spoken.push(format!("★ {score}"));
    }
    if let Some(tail) = tail.filter(|tail| !tail.is_empty()) {
        if x > at.x {
            put(&mut x, " · ");
        }
        put(&mut x, tail);
        spoken.push(tail.to_owned());
    }
    (Rect::from_min_size(at, vec2(x - at.x, row)), spoken.join(" · "))
}

/// A line at `pos`, cut with … past `width` points.
fn line(ui: &Ui, at: Pos2, text: &str, font: FontId, color: Color32) -> Rect {
    paragraph(ui, at, text, font, color, f32::INFINITY, 1)
}

/// [`line`] as a link: `label` then a ›, underlined while the pointer is on it, named to
/// AccessKit by `name`. A click is the page's to carry out.
fn link(ui: &Ui, at: Pos2, label: &str, name: &str, font: FontId, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(format!("{label} ›"), font, color);
    let rect = Rect::from_min_size(at, galley.size());
    let response = ui.interact(rect, ui.scope_id().with(("hero overline", at.y as i32)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Link, true, name));
    if response.hovered() {
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 1., egui::Stroke::new(1., color));
    }
    ui.painter().galley(rect.min, galley, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Wrapped text at `at`, at most `width` wide and `rows` lines, ending in … when it's cut.
/// Returns its rectangle.
fn paragraph(ui: &Ui, at: Pos2, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Rect {
    let galley = wrapped(ui, text, font, color, width, rows);
    let rect = Rect::from_min_size(at, galley.size());
    ui.painter().galley(at, galley, color);
    rect
}

/// [`paragraph`]'s text laid out and not drawn, for measuring it first.
fn wrapped(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap.max_width = width;
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// While a hero turns, only the backdrops crossfade: the fade into the page is drawn once,
    /// over both, so the old backdrop can't show through a faded copy of its own.
    #[test]
    fn a_turning_hero_fades_into_the_page_once() {
        let item = |id: &str| -> BaseItemDto {
            serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": "Movie" })).expect("an item")
        };
        let (old, new) = (item("old"), item("new"));
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = egui::Style::default().animation_time);
        let client = jellyfin::Client::new("http://localhost:8096", crate::session::client_info("hero-test"))
            .expect("a server URL");
        let mut images = ImageCache::new(client, &ctx);
        let mut hero_rect = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                time: Some(1.),
                ..Default::default()
            },
            |ui| {
                hero_rect = Hero::new(&new, 400.)
                    .turning(&old, 0.9)
                    .show(ui, &mut images, |_| {})
                    .rect;
            },
        );
        output.textures_delta.clear();
        let fade = Rect::from_min_max(pos2(hero_rect.left(), hero_rect.bottom() - FADE_MAX), hero_rect.max);
        let fades = output
            .shapes
            .iter()
            .filter(|clipped| clipped.shape.visual_bounding_rect() == fade)
            .count();
        assert_eq!(fades, 1, "the fade into the page, once over both backdrops");
    }

    /// When it ends follows the version the page picked: an item whose own runtime the server
    /// doesn't give still says when the chosen source will be over.
    #[test]
    fn the_end_follows_the_chosen_versions_runtime() {
        let item = BaseItemDto {
            name: "Film".into(),
            ..Default::default()
        };
        assert_eq!(ends_note(&item, item.run_time_ticks), None, "no runtime to count from");
        assert_eq!(ends_note(&item, Some(Ticks(0))), None);
        assert!(
            ends_note(&item, Some(Ticks(600_000_000))).is_some(),
            "a version that says how long it runs"
        );
    }

    /// The Resume note comes from the version the page picked, as playing it would: a shorter
    /// cut says less time is left.
    #[test]
    fn the_resume_note_follows_the_chosen_version() {
        let item: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "film",
            "Name": "Film",
            "RunTimeTicks": 66_000_000_000i64,
            "UserData": { "PlaybackPositionTicks": 0 },
            "MediaSources": [
                { "Id": "long", "RunTimeTicks": 66_000_000_000i64 },
                { "Id": "short", "RunTimeTicks": 36_000_000_000i64 }
            ]
        }))
        .expect("a film with two versions");

        let long = &item.media_sources[0];
        let short = &item.media_sources[1];
        assert_eq!(time_left(&item, long.run_time_ticks).as_deref(), Some("1h 50m left"));
        assert_eq!(time_left(&item, short.run_time_ticks).as_deref(), Some("1h left"));
    }
}
