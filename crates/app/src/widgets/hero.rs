//! The hero at the top of Spotlight's pages: the item's backdrop edge to edge, veiled from
//! the left so its words read on any picture, washed at the top for the top bar and faded
//! into the page at the bottom, with the name (its logo art where the server has one), the
//! meta line, a tagline and the synopsis over it, then the caller's actions and how far
//! through the item is.
//!
//! Views compose, widgets draw: the picture, the veils, the words and the progress are the
//! hero's; what the actions are is the page's (Home's *Resume* and *Details*, an item's
//! *Play* with its round toggles), so [`Hero::show`] takes the actions as built elements and
//! lays them on the actions row. The buttons over a picture are this module's
//! ([`play_button`], [`play_button_wide`], [`details_button`]), sized by [`HERO_ACTION`];
//! `widgets::button`'s over-picture set has not been ported yet, so they live here until it
//! is.
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*): the veil solid over the left 360 and
//! clear by 780, the words at x 40, the name at 44 (48 on an item's page) or its logo at
//! most 2.2 times that tall and 360 wide, the synopsis 520 wide. A hero takes [`Hero::flow`]
//! of the page's flow and paints [`Hero::height`]: Home's next row rises into its bottom
//! edge, which is why the two differ there (the painted part past the flow is drawn over
//! what follows, as before).
//!
//! Differences from the egui version, forced by Rune's view model: there is no clock or
//! measured text in a view, so a turn's crossfade is timed from the wall clock at draw time
//! (the old picture fades out over the new one, the words rise and fade in, both by the
//! ages passed to [`Hero::turning`]), and where the words stack up from the actions row
//! their height is estimated from their line counts rather than measured. A white logo in
//! the light theme keeps the server's colours (no tint hook on a fitted image yet).

use std::f32::consts::FRAC_PI_2;
use std::time::SystemTime;

use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};
use jellyfin::{ImageRequest, Ticks};
use rune::{Color, Cx, El, SurfaceFit, col, el, row, text};

use crate::app::State;
use crate::i18n::tr;
use crate::localtime;
use crate::motion;
use crate::theme::Tokens;
use crate::theme::over_video;
use crate::theme::text as text_style;
use crate::widgets::backdrop;
use crate::widgets::focus;
use crate::widgets::image;
use crate::widgets::progress;
use crate::widgets::round_button;
use crate::widgets::text::{episode_label, runtime_text};

/// How wide a hero's backdrop is asked for.
const BACKDROP_W: u32 = 1920;
/// The words' distance from the left edge of the window.
pub const WORDS_X: f32 = 40.;
/// How wide the synopsis, a tagline and the actions are.
pub const OVERVIEW_W: f32 = 520.;
/// The name's size (44), and an item's (48) with [`Hero::name_size`].
pub const NAME: f32 = 44.;
/// How tall a logo is drawn at most: [`LOGO_TIMES`] the name's 44 points, whatever size an
/// item's page draws its fallback name at, and how wide.
const LOGO_TIMES: f32 = 2.2;
const LOGO_MAX_W: f32 = 360.;
/// The room the picture's top is darkened to carry the top bar, and the hero's bottom that
/// fades into the page at most.
const TOP_WASH: f32 = 110.;
const FADE_MAX: f32 = 220.;
/// A phone's hero: the backdrop in a band at its own shape, the words under it on the page,
/// and its actions 48 tall under them.
pub const PHONE_BAND_H: f32 = 300.;
const PHONE_FADE: f32 = 140.;
/// The words' first logo line starts this far above the band's bottom, on its fade, as the
/// picked mockup has them.
const PHONE_WORDS_OVERLAP: f32 = 50.;
pub const PHONE_NAME: f32 = 34.;
/// A phone hero's bars: 10 x 5 each, 8 apart, the shown one 44 wide, each taking clicks
/// over 24 points of height (the desktop's, in [`BAR_W`]).
#[allow(dead_code)]
pub const PHONE_BAR_H: f32 = 5.;
#[allow(dead_code)]
const PHONE_BAR_W: f32 = 10.;
#[allow(dead_code)]
const PHONE_BAR_SHOWN_W: f32 = 44.;
#[allow(dead_code)]
const PHONE_BAR_GAP: f32 = 8.;
#[allow(dead_code)]
const PHONE_BAR_HIT_H: f32 = 24.;
const PHONE_LOGO_MAX_W: f32 = 260.;
const PHONE_LOGO_H: f32 = 84.;
/// The veil over the words: solid over this much of the left, clear by the second.
const VEIL_SOLID: f32 = 360.;
const VEIL_CLEAR: f32 = 780.;
/// The words' first line: under the bar area, with room for its own line above the name.
const WORDS_TOP: f32 = 104.;
/// The star before the community rating, its size in the meta line.
const STAR: f32 = 15.;
/// How far under the actions the progress bar sits, and how wide it is.
const PROGRESS_BELOW: f32 = 14.;
pub const PROGRESS_W: f32 = 300.;
const PROGRESS_H: f32 = 4.;
/// The height of a hero's actions: the same as the button module's over-picture height,
/// which the buttons over a picture are.
pub const HERO_ACTION: f32 = 44.;
/// The hero turn bars' geometry (Home lays desktop bars out with these).
pub const BAR_W: f32 = 10.;
pub const BAR_SHOWN_W: f32 = 44.;
pub const BAR_H: f32 = 5.;
pub const BAR_GAP: f32 = 8.;
pub const BAR_HIT_H: f32 = 24.;
/// How long a hero's picture takes to crossfade to the next item's, and its words to rise
/// and fade in, and how far they rise: the timings the egui version took from
/// `crate::motion` (which now keeps only the toast clock).
const CROSSFADE: f64 = 0.400;
const ENTER: f64 = 0.260;
const LIFT: f32 = 12.;
/// The play and info glyphs of the over-picture buttons.
const PLAY: &str = "\u{e037}";
const INFO: &str = "\u{e88e}";
const STAR_GLYPH: &str = "\u{f09a}";
/// The gap between the actions on a hero's row.
const ACTION_GAP: f32 = 12.;

/// The wall clock in seconds, for a turn's ages (a view has no other clock).
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0., |d| d.as_secs_f64())
}

/// How long a hero's crossfade lasts, for the page turning items to keep frames coming
/// while one runs (and for its tests). Seconds.
pub const CROSSFADE_SECS: f64 = CROSSFADE;

/// What a hero shows, from its item and the page it heads.
/// A hero's overline link handler.
pub(crate) type LinkFn = std::rc::Rc<dyn Fn(&mut State) + 'static>;

pub struct Hero<'a> {
    item: &'a BaseItemDto,
    /// The item whose picture heads the hero where it isn't the hero's own: a collection
    /// with no backdrop of its own leads with a film of its own.
    picture: Option<&'a BaseItemDto>,
    height: f32,
    /// How much of the page's flow it takes: its height, unless the next row rises into it.
    flow: Option<f32>,
    name_size: f32,
    /// The name as these words rather than the item's own (an episode's "S4:E1 . Name").
    name_text: Option<String>,
    /// A line above the name (CONTINUE WATCHING, COLLECTION, MOVIES . 48 FILMS).
    overline: Option<String>,
    /// Whether the overline is a link (see [`Hero::overline_link`]).
    overline_link: Option<LinkFn>,
    /// The item's tagline, under the meta line, where it has one.
    tagline: bool,
    /// How many lines of the synopsis: 2 on Home, 3 on an item's page, none on a
    /// collection's or a playlist's.
    overview_lines: usize,
    /// The meta line's tail after its rating: the genres, or when it ends.
    tail: Option<String>,
    /// The runtime the meta line and `Ends at` say, when the page has a version chosen (an
    /// item's own source otherwise).
    runtime: Option<Ticks>,
    /// The meta line without the runtime (a show's: its year, ratings, seasons and genres).
    plain_meta: bool,
    /// How far the bottom fades into the page; [`FADE_MAX`] unless the page says otherwise.
    fade: Option<f32>,
    /// How far through the item, for the bar under the actions.
    progress: Option<f32>,
    /// Where the actions' row sits, from the hero's top, when the words are stacked up from
    /// it rather than down from WORDS_TOP: Home's hero changes items under the pointer, and
    /// its buttons stay put.
    actions_at: Option<f32>,
    /// The item the hero is turning from, and when the turn began (seconds, wall clock):
    /// the picture crossfades from it and the new item's words rise and fade in.
    turning: Option<(&'a BaseItemDto, f64)>,
    /// A phone's hero: the side margin its words and actions keep. `None` for Spotlight's.
    phone: Option<f32>,
    /// How far a phone hero's words start above the band's bottom.
    phone_overlap: f32,
    /// The picture over a hero where it isn't the item's backdrop: an episode's still.
    art: Option<ImageRequest>,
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
            overline_link: None,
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

    /// A phone's hero: the backdrop in its own 300-point band, the words left-aligned under
    /// it at `side` from the window's edges, and the actions under them. The caller draws
    /// the actions; [`phone_bars`] goes under them, centred.
    pub fn phone(mut self, side: f32) -> Self {
        self.phone = Some(side);
        self
    }

    /// How far a phone hero's words start above the band's bottom: Home's 50, an item
    /// page's 70.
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

    /// The item whose picture heads the hero, where it isn't the hero's own: a collection
    /// or a playlist with no backdrop of its own leads with its first entry that has one.
    pub fn picture_item(mut self, item: &'a BaseItemDto) -> Self {
        self.picture = Some(item);
        self
    }

    /// The name at a page's own size: [`NAME`], or 48 on an item's page.
    pub fn name_size(mut self, size: f32) -> Self {
        self.name_size = size;
        self
    }

    /// The name as these words rather than the item's own: an episode's label and name,
    /// which is where the logo would be. The meta line leaves the episode's label out,
    /// since the name has it.
    pub fn name_text(mut self, text: impl Into<String>) -> Self {
        self.name_text = Some(text.into());
        self
    }

    pub fn overline(mut self, text: impl Into<String>) -> Self {
        self.overline = Some(text.into());
        self
    }

    /// [`Self::overline`] as a link: drawn with a chevron, and `on_press` runs when it is
    /// pressed (an episode's series, say). The egui version handed the click back in a
    /// `Shown`; here the handler is the builder's, as everywhere in the Rune port.
    pub fn overline_link(mut self, text: impl Into<String>, on_press: impl Fn(&mut State) + 'static) -> Self {
        self.overline_link = Some(std::rc::Rc::new(on_press));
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

    /// The meta line without the runtime, for a show's page, whose runtime is an episode's:
    /// its year, ratings, seasons and genres.
    pub fn plain_meta(mut self) -> Self {
        self.plain_meta = true;
        self
    }

    /// How far the bottom fades into the page.
    pub fn fade(mut self, fade: f32) -> Self {
        self.fade = Some(fade);
        self
    }

    /// The actions' row at `y` from the hero's top, whatever the words above it take: they
    /// are stacked up from it, a logo, a long name or a missing synopsis moving the words
    /// and never the buttons. Words too tall for the room under WORDS_TOP (a large text
    /// size) still start there, and push against the row.
    pub fn actions_at(mut self, y: f32) -> Self {
        self.actions_at = Some(y);
        self
    }

    /// A bar under the actions: how far through the item it is.
    pub fn progress(mut self, fraction: f32) -> Self {
        self.progress = Some(fraction);
        self
    }

    /// The item the hero is turning from, and when the turn began (seconds): the picture
    /// crossfades from `from`'s over [`CROSSFADE_SECS`], and the new item's words rise and
    /// fade in over [`ENTER`]. The new item's buttons take clicks from the first frame.
    /// With animations off the hero is drawn at its end state, as a hard cut.
    pub fn turning(mut self, from: &'a BaseItemDto, since: f64) -> Self {
        self.turning = Some((from, since));
        self
    }

    /// Draws the hero, taking its flow, with `actions` on the row under the synopsis.
    /// Returns the hero's element (painted `height` tall, its flow taken in the page).
    pub fn show(self, actions: Vec<El>, s: &State, cx: &mut Cx<State>) -> El {
        if let Some(side) = self.phone {
            return self.show_phone(actions, side, s, cx);
        }
        self.show_spotlight(actions, s, cx)
    }

    fn show_spotlight(self, actions: Vec<El>, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let (win_w, win_h) = cx.window_size();
        let flow = self.flow.unwrap_or(self.height);
        let fade = self.fade.unwrap_or(FADE_MAX);
        let art_item = self.picture.unwrap_or(self.item);
        let (old_opacity, words_alpha, lift) = self.turning_state(s, cx);
        let mut hero = el()
            .key("hero")
            .w_full()
            .h(flow)
            .child(self.backdrop_el(art_item, win_w, self.height, s, cx).absolute(0., 0.));
        if let Some((from, _)) = self.turning.filter(|_| old_opacity > 0.) {
            hero = hero.child(
                self.backdrop_of(from, None, win_w, self.height, s, cx)
                    .absolute(0., 0.)
                    .opacity(old_opacity),
            );
        }
        for veil in veils(win_w, self.height, fade, win_h, &tokens) {
            hero = hero.child(veil);
        }
        // The words: stacked up from the actions row where the page fixes it, else down
        // from WORDS_TOP with a logo's room kept under the name's line.
        let words_w = (win_w - 2. * WORDS_X).max(1.);
        let (name_el, name_h) = self.name_block(words_w, LOGO_MAX_W, NAME * LOGO_TIMES, s, cx);
        let words_h = self.words_height(name_h, scale);
        let words_top = match self.actions_at {
            Some(actions) => WORDS_TOP.max(actions - words_h),
            None => WORDS_TOP + (NAME * LOGO_TIMES + 14. - name_h).max(0.),
        } + lift;
        let words = self
            .words(name_el, words_w, scale, &tokens)
            .absolute(WORDS_X, words_top);
        hero = hero.child(words.opacity(words_alpha));
        let actions_y = self.actions_at.unwrap_or(words_top - lift + words_h) + lift;
        let actions_row = row()
            .key("hero-actions")
            .gap(ACTION_GAP)
            .center_y()
            .children(actions)
            .absolute(WORDS_X, actions_y)
            .opacity(words_alpha);
        hero = hero.child(actions_row);
        if let Some(fraction) = self.progress {
            hero = hero.child(
                el().key("hero-progress")
                    .w(PROGRESS_W)
                    .absolute(WORDS_X, actions_y + HERO_ACTION + PROGRESS_BELOW)
                    .child(progress::bar(
                        fraction,
                        progress::PICTURE_TRACK,
                        tokens.brand,
                        PROGRESS_H,
                    )),
            );
        }
        hero
    }

    /// A phone's hero: the backdrop in a [`PHONE_BAND_H`] band edge to edge, faded into the
    /// page over its bottom [`PHONE_FADE`], the words left-aligned under it at `side`, then
    /// the actions under them. A turn crossfades the picture from the item it left and
    /// rises the new words in, as Spotlight's does.
    fn show_phone(self, actions: Vec<El>, side: f32, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let (win_w, win_h) = cx.window_size();
        let art_item = self.picture.unwrap_or(self.item);
        let (old_opacity, words_alpha, lift) = self.turning_state(s, cx);
        let mut band = el()
            .key("hero-band")
            .w_full()
            .h(PHONE_BAND_H)
            .child(self.backdrop_el(art_item, win_w, PHONE_BAND_H, s, cx).absolute(0., 0.));
        if let Some((from, _)) = self.turning.filter(|_| old_opacity > 0.) {
            band = band.child(
                self.backdrop_of(from, None, win_w, PHONE_BAND_H, s, cx)
                    .absolute(0., 0.)
                    .opacity(old_opacity),
            );
        }
        for veil in phone_veils(win_w, PHONE_BAND_H, PHONE_FADE, win_h, &tokens) {
            band = band.child(veil);
        }
        let words_w = (win_w - 2. * side).max(1.);
        let (name_el, _) = self.name_block(words_w, PHONE_LOGO_MAX_W, PHONE_LOGO_H, s, cx);
        let mut words = self
            .words(name_el, words_w, scale, &tokens)
            .ml(side)
            .mt(-self.phone_overlap + lift);
        if !actions.is_empty() {
            words = words.child(el().key("hero-actions-gap").h(16.)).child(
                row()
                    .key("hero-actions")
                    .w_full()
                    .gap(ACTION_GAP)
                    .center_y()
                    .children(actions),
            );
        }
        col().key("hero").w_full().child(band).child(words.opacity(words_alpha))
    }

    /// The backdrop picture covering a `width` x `height` rect, without the veils.
    fn backdrop_el(&self, item: &BaseItemDto, width: f32, height: f32, s: &State, cx: &mut Cx<State>) -> El {
        self.backdrop_of(item, self.art.as_ref(), width, height, s, cx)
    }

    /// `item`'s backdrop (or `art` where the page has a picture of its own) covering
    /// `width` x `height`, without the veils.
    fn backdrop_of(
        &self,
        item: &BaseItemDto,
        art: Option<&ImageRequest>,
        width: f32,
        height: f32,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let request = art.cloned().or_else(|| item.backdrop_image());
        image::banner(request.as_ref(), Some(item), BACKDROP_W, width, height, s, cx)
    }

    /// A turn in flight at draw time: the old picture's remaining opacity, the new words'
    /// fade and lift. All at rest (full, no lift) once the turn is over or with animations
    /// off.
    fn turning_state(&self, s: &State, cx: &Cx<State>) -> (f32, f32, f32) {
        let Some((_, since)) = self.turning else {
            return (0., 1., 0.);
        };
        if !s.animations(cx) {
            return (0., 1., 0.);
        }
        let now = now_secs();
        let old = 1. - motion::progress(since, now, 0., CROSSFADE);
        let words = motion::progress(since, now, 0., ENTER);
        (old, words, LIFT * (1. - words))
    }

    /// The words block: overline, name, meta line, tagline and synopsis, at the hero's
    /// metrics and the overview's width.
    fn words(&self, name_el: El, words_w: f32, scale: f32, tokens: &Tokens) -> El {
        let mut block = col().key("hero-words").w(words_w);
        if let Some(over) = &self.overline {
            let label = over.to_uppercase();
            let overline = match &self.overline_link {
                Some(on_press) => {
                    let on_press = on_press.clone();
                    el().key("hero-overline")
                        .role("link")
                        .label(over.clone())
                        .focusable(false)
                        .child(
                            text(format!("{label} \u{203a}"))
                                .font(text_style::style("xs", scale))
                                .color(tokens.brand),
                        )
                        .on_press(move |st: &mut State| on_press(st))
                }
                None => text(label)
                    .key("hero-overline")
                    .font(text_style::style("xs", scale))
                    .color(tokens.brand),
            };
            block = block.child(overline).child(el().key("hero-overline-gap").h(4.));
        }
        block = block
            .child(name_el)
            .child(el().key("hero-name-gap").h(10.))
            .child(meta_line(
                self.item,
                self.runtime,
                self.tail.as_deref(),
                self.name_text.is_some(),
                self.plain_meta,
                tokens,
                scale,
            ))
            .child(el().key("hero-meta-gap").h(10.));
        if self.tagline
            && let Some(tagline) = self.item.taglines.first()
        {
            block = block
                .child(
                    text(tagline.clone())
                        .w(OVERVIEW_W.min(words_w))
                        .wrap()
                        .max_lines(1)
                        .font(text_style::style("base", scale))
                        .color(tokens.ink_muted),
                )
                .child(el().key("hero-tagline-gap").h(8.));
        }
        let overview = self.item.overview.as_deref().unwrap_or_default();
        if self.overview_lines > 0 && !overview.is_empty() {
            block = block.child(
                text(overview.to_owned())
                    .w(OVERVIEW_W.min(words_w))
                    .wrap()
                    .max_lines(self.overview_lines)
                    .font(text_style::style("base", scale))
                    .color(tokens.ink),
            );
        }
        block
    }

    /// How tall the words above the actions are, with the room under each, estimated from
    /// their line counts (a view cannot measure its text): the overline's line, the name's,
    /// the meta line's, a tagline's and the synopsis's, with the gaps between them.
    fn words_height(&self, name_h: f32, scale: f32) -> f32 {
        let mut height = 0.;
        if self.overline.is_some() {
            height += 12. * scale * 1.25 + 4.;
        }
        height += name_h + 10.;
        height += 14. * scale * 1.25 + 10.;
        if self.tagline && !self.item.taglines.is_empty() {
            height += 16. * scale * 1.25 + 8.;
        }
        let overview = self.item.overview.as_deref().unwrap_or_default();
        if self.overview_lines > 0 && !overview.is_empty() {
            height += self.overview_lines as f32 * 16. * scale * 1.25 + 16.;
        }
        height
    }

    /// The name: the item's logo art where it has one, fitted in a `max_w` x `max_h` box at
    /// its own proportions, otherwise the name as words at [`Hero::name_size`]. Returns the
    /// element and its estimated height (without the gap under it).
    fn name_block(&self, words_w: f32, max_w: f32, max_h: f32, s: &State, cx: &mut Cx<State>) -> (El, f32) {
        let tokens = s.tokens(cx);
        let text_name = |words: &str, est_lines: usize| {
            let mut style = text_style::style("base", 1.);
            style.size = self.name_size;
            let el = text(words.to_owned())
                .key("hero-name")
                .w(words_w.min(600.))
                .wrap()
                .max_lines(2)
                .font(style)
                .color(tokens.ink);
            (el, est_lines as f32 * self.name_size * 1.25)
        };
        if let Some(text) = &self.name_text {
            let lines = if text.chars().count() > 28 { 2 } else { 1 };
            return text_name(text, lines);
        }
        if let Some(request0) = self.item.image(ImageType::Logo) {
            // Twice the width it is drawn at most, so it stays sharp on a high-DPI screen.
            let request = request0.fill_width(2 * max_w as u32);
            // A pale logo on the light veil is unreadable: the name as words instead
            // (the egui hero tinted white logos to ink; Rune has no fitted-image tint yet).
            let white_logo = !tokens.dark && s.services().images.borrow().is_white_logo(&request) == Some(true);
            let texture = if white_logo {
                None
            } else {
                s.services().images.borrow_mut().get(&request)
            };
            if let Some(texture) = texture {
                let (pw, ph) = texture.pixels().size();
                let ratio = (pw as f32 / ph.max(1) as f32).max(0.05);
                let height = max_h.min(max_w / ratio);
                let el = el()
                    .key("hero-logo")
                    .size(height * ratio, height)
                    .pixels_fit(texture.pixels(), SurfaceFit::Fit);
                return (el, height);
            }
        }
        let name = &self.item.name;
        let lines = if name.chars().count() > 28 { 2 } else { 1 };
        text_name(name, lines)
    }
}

/// The picture under a hero's words, for a page laying its own words over one: `item`'s
/// backdrop (or its parent's, for an episode) at `width` x `height`, the veil solid over
/// the left and clear by [`VEIL_CLEAR`], the wash under the top bar and the fade into the
/// page over the bottom `fade` points.
pub fn picture(item: &BaseItemDto, width: f32, height: f32, fade: f32, s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let (_, win_h) = cx.window_size();
    let request = item.backdrop_image();
    let mut frame = el()
        .key("hero-picture")
        .size(width, height)
        .child(image::banner(request.as_ref(), Some(item), BACKDROP_W, width, height, s, cx).absolute(0., 0.));
    for veil in veils(width, height, fade, win_h, &tokens) {
        frame = frame.child(veil);
    }
    frame
}

/// A phone's band of `item`'s backdrop across `width` x `height`, washed at `wash`
/// opacity all over (a person's page washes a film of theirs down, so it reads as a
/// backdrop rather than the film), then the wash under the floating top row and the fade
/// into the page over its bottom `fade` points.
pub fn phone_picture(
    item: &BaseItemDto,
    width: f32,
    height: f32,
    wash: f32,
    fade: f32,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let (_, win_h) = cx.window_size();
    let request = item.backdrop_image();
    let mut frame = el()
        .key("hero-phone-picture")
        .size(width, height)
        .child(image::banner(request.as_ref(), Some(item), BACKDROP_W, width, height, s, cx).absolute(0., 0.));
    if wash > 0. {
        let colour = backdrop::color_at(height / 2., win_h, &tokens).alpha(wash);
        frame = frame.child(
            el().key("phone-picture-wash")
                .size(width, height)
                .fill(colour)
                .absolute(0., 0.),
        );
    }
    for veil in phone_veils(width, height, fade, win_h, &tokens) {
        frame = frame.child(veil);
    }
    frame
}

/// What goes over a phone hero's backdrop: the wash under the floating top row, and the
/// fade into the page over its bottom `fade` points. No left veil: the words sit under the
/// picture, not on it.
fn phone_veils(width: f32, height: f32, fade: f32, win_h: f32, tokens: &Tokens) -> Vec<El> {
    let top = backdrop::color_at(0., win_h, tokens);
    let bottom = backdrop::color_at(height, win_h, tokens);
    vec![
        el().key("hero-top-wash")
            .size(width, TOP_WASH)
            .gradient(top.alpha(0.8), Color::TRANSPARENT)
            .absolute(0., 0.),
        el().key("hero-bottom-fade")
            .size(width, fade)
            .gradient(Color::TRANSPARENT, bottom)
            .absolute(0., height - fade),
    ]
}

/// What goes over a hero's backdrop: the veil solid over the left and clear by
/// [`VEIL_CLEAR`], the wash under the top bar, and the fade into the page over the bottom
/// `fade` points.
fn veils(width: f32, height: f32, fade: f32, win_h: f32, tokens: &Tokens) -> Vec<El> {
    // The veil: the page's colour at the hero's own height, solid under the words and clear
    // well before the picture's middle, so it reads on a bright backdrop too.
    let base = backdrop::color_at(height / 2., win_h, tokens);
    let veil = base.alpha(0.9);
    let top = backdrop::color_at(0., win_h, tokens);
    let bottom = backdrop::color_at(height, win_h, tokens);
    vec![
        el().key("hero-veil")
            .size(VEIL_SOLID.min(width), height)
            .fill(veil)
            .absolute(0., 0.),
        el().key("hero-veil-fade")
            .size((VEIL_CLEAR - VEIL_SOLID).min((width - VEIL_SOLID).max(0.)), height)
            .linear_gradient(FRAC_PI_2, [(0., veil), (1., veil.alpha(0.))])
            .absolute(VEIL_SOLID, 0.),
        el().key("hero-top-wash")
            .size(width, TOP_WASH)
            .gradient(top.alpha(0.8), Color::TRANSPARENT)
            .absolute(0., 0.),
        el().key("hero-bottom-fade")
            .size(width, fade)
            .gradient(Color::TRANSPARENT, bottom)
            .absolute(0., height - fade),
    ]
}

/// Asks the image cache for what a hero of `item` will draw (its backdrop and its logo, at
/// the sizes the picture and the name ask for), so a hero that changes items has the next
/// one ready rather than showing its blurhash while it loads.
pub fn preload(s: &State, item: &BaseItemDto) {
    let mut cache = s.services().images.borrow_mut();
    if let Some(request) = item.backdrop_image() {
        cache.get(&request.fill_width(BACKDROP_W));
    }
    if let Some(request) = item.image(ImageType::Logo) {
        cache.get(&request.fill_width(2 * LOGO_MAX_W as u32));
    }
}

/// The hero's action buttons over a picture, as on an item page: a brand *Play* (or
/// *Resume*) with its icon, label and an optional note under the label (the time left),
/// 44 tall; a wide one across a phone's width with the note at its right end and the
/// watched share darkened into its fill; and a round frosted *Details*. Clicks only: a
/// page's own keyboard (the browse cursor) owns Space and Enter, so none is a Tab stop.
/// `ringed` draws the cursor's ring round the button.
fn ring_wrap(button: El, radius: f32, ringed: bool, tokens: &Tokens) -> El {
    if ringed {
        // Round the outside of the button, inside a little padding so the ring clears its
        // fill on a brand button.
        el().key("hero-button-ring")
            .padding(2.)
            .radius(radius + 2.)
            .border(focus::WIDTH, tokens.brand)
            .child(button)
    } else {
        button
    }
}

/// A hero's brand action: its play icon, label and (where it has one) the note under the
/// label, the two centred together in [`HERO_ACTION`].
pub fn play_button(label: &str, note: Option<String>, ringed: bool, tokens: &Tokens, scale: f32) -> El {
    let mut words = col().key("play-words").gap(0.).child(
        text(label.to_owned())
            .font(text_style::style("base", scale))
            .color(tokens.brand_foreground),
    );
    if let Some(note) = &note {
        words = words.child(
            text(note.clone())
                .font(text_style::style("xs", scale))
                .color(tokens.brand_foreground.alpha(0.75)),
        );
    }
    let button = row()
        .key("hero-play")
        .h(HERO_ACTION)
        .px(20.)
        .gap(8.)
        .center_y()
        .radius(tokens.radius_control)
        .fill(tokens.brand)
        .hover(tokens.brand_hover)
        .role("button")
        .label(label.to_owned())
        .focusable(false)
        .child(round_button::glyph(PLAY, 24., tokens.brand_foreground, true))
        .child(words);
    ring_wrap(button, tokens.radius_control, ringed, tokens)
}

/// A phone hero's main action: `width` x 48, brand, its icon and label centred together, a
/// note at its right end (the time left) and, while `progress` is given, the watched share
/// of it darkened from the left (black at 18% in the dark theme, 24% in the light): the
/// progress is the button's own fill, with no separate bar.
pub fn play_button_wide(
    label: &str,
    note: Option<String>,
    progress: Option<f32>,
    width: f32,
    ringed: bool,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let height = 48.;
    let mut button = el()
        .key("hero-play")
        .w(width)
        .h(height)
        .radius(tokens.radius_control)
        .fill(tokens.brand)
        .hover(tokens.brand_hover)
        .role("button")
        .label(label.to_owned())
        .focusable(false);
    if let Some(fraction) = progress {
        let shade_alpha = if tokens.dark { 46. / 255. } else { 60. / 255. };
        button = button.child(
            el().key("play-progress-shade")
                .w(width * fraction.clamp(0., 1.))
                .h(height)
                .radius(tokens.radius_control)
                .fill(Color {
                    r: 0.,
                    g: 0.,
                    b: 0.,
                    a: shade_alpha,
                })
                .absolute(0., 0.),
        );
    }
    button = button.child(
        el().key("play-centre")
            .size(width, height)
            .center()
            .absolute(0., 0.)
            .child(
                row()
                    .key("play-centre-row")
                    .gap(8.)
                    .center_y()
                    .child(round_button::glyph(PLAY, 24., tokens.brand_foreground, true))
                    .child(
                        text(label.to_owned())
                            .font(text_style::style("base", scale))
                            .color(tokens.brand_foreground),
                    ),
            ),
    );
    if let Some(note) = &note {
        // Right-aligned: its width estimated from its characters (a view cannot measure).
        let est_w = note.chars().count() as f32 * 6.5 * scale;
        button = button.child(
            text(note.clone())
                .key("play-note")
                .font(text_style::style("xs", scale))
                .color(tokens.brand_foreground.alpha(0.8))
                .absolute((width - 16. - est_w).max(0.), (height - 15. * scale) / 2.),
        );
    }
    ring_wrap(button, tokens.radius_control, ringed, tokens)
}

/// A hero's round frosted button (the *Details* info button): `size` across with its icon,
/// frosted with a `surface_border` outline at rest, `surface` under the pointer. Clicks
/// only.
pub fn details_button(label: &str, size: f32, ringed: bool, tokens: &Tokens, scale: f32) -> El {
    let _ = scale;
    let mut button = el()
        .key("hero-details")
        .size(size, size)
        .radius(size / 2.)
        .fill(tokens.surface.alpha(0.82))
        .hover(tokens.surface)
        .border(1., tokens.surface_border)
        .center()
        .role("button")
        .label(label.to_owned())
        .focusable(false)
        .child(round_button::glyph(INFO, 20., tokens.ink, true));
    if ringed {
        button = button.border(focus::WIDTH, tokens.brand);
    }
    button
}

/// A hero's turn bars: the shown item's longer and filling with its turn (`through`; full
/// while the turns wait), the others short. Each is a button named after its item after
/// `tr!("home-hero-show")`; `ringed` is the one the cursor is on. `on_show` runs with the
/// chosen bar's index. For Spotlight's hero, at its bottom right (the page positions it).
pub fn bars<F>(
    titles: &[String],
    shown: usize,
    through: Option<f32>,
    ringed: Option<usize>,
    tokens: &Tokens,
    on_show: F,
) -> El
where
    F: Fn(&mut State, usize) + 'static,
{
    turn_bars(titles, shown, through, ringed, false, tokens, on_show)
}

/// A phone hero's turn bars, centred under its actions: the desktop's bars, the others in
/// the light theme `ink_muted` at 50% rather than white.
pub fn phone_bars<F>(
    titles: &[String],
    shown: usize,
    through: Option<f32>,
    ringed: Option<usize>,
    tokens: &Tokens,
    on_show: F,
) -> El
where
    F: Fn(&mut State, usize) + 'static,
{
    turn_bars(titles, shown, through, ringed, true, tokens, on_show)
}

fn turn_bars<F>(
    titles: &[String],
    shown: usize,
    through: Option<f32>,
    ringed: Option<usize>,
    _phone: bool,
    tokens: &Tokens,
    on_show: F,
) -> El
where
    F: Fn(&mut State, usize) + 'static,
{
    let on_show = std::rc::Rc::new(on_show);
    let mut row_el = row().key("hero-bars").gap(0.).center_y();
    if titles.is_empty() {
        return row_el;
    }
    for (index, title) in titles.iter().enumerate() {
        let is_shown = index == shown;
        let w = if is_shown { BAR_SHOWN_W } else { BAR_W };
        let visual = if is_shown {
            el().key("hero-bar-shown").w(w).child(progress::bar(
                through.unwrap_or(1.),
                progress::PICTURE_TRACK,
                over_video::BRAND,
                BAR_H,
            ))
        } else {
            let fill = if !tokens.dark {
                tokens.ink_muted.alpha(0.5)
            } else {
                Color {
                    r: 1.,
                    g: 1.,
                    b: 1.,
                    a: 150. / 255.,
                }
            };
            el().key("hero-bar").size(w, BAR_H).radius(BAR_H / 2.).fill(fill)
        };
        let on_show = on_show.clone();
        let mut hit = el()
            .key(format!("hero-bar-{index}"))
            .h(BAR_HIT_H)
            .px(BAR_GAP / 2.)
            .center()
            .role("button")
            .label(tr!("home-hero-show", name = title.as_str()))
            .focusable(false)
            .child(visual)
            .on_press(move |s: &mut State| on_show(s, index));
        if ringed == Some(index) {
            hit = hit.py(2.).radius(6.).border(focus::WIDTH, over_video::BRAND);
        }
        row_el = row_el.child(hit);
    }
    row_el
}

/// How long the item has left at its resume point ("1h 2m left"), for a Resume button's
/// note, counted from `runtime` (the chosen version's, when it has one).
pub fn time_left(item: &BaseItemDto, runtime: Option<Ticks>) -> Option<String> {
    let position = item.user_data.as_ref()?.playback_position_ticks;
    let runtime = runtime.filter(|ticks| ticks.0 > 0)?;
    let remaining = Ticks((runtime.0 - position.0).max(0));
    Some(tr!("item-left", time = runtime_text(remaining)))
}

/// When the item will be over if it's started now, in the reader's own time, as a Play or
/// Resume button's note: `ends 23:41`, from what is left of it, counted from `runtime`
/// (the chosen version's, when it has one). `None` without a runtime, or where the system
/// can't say the time.
pub fn ends_note(item: &BaseItemDto, runtime: Option<Ticks>) -> Option<String> {
    let runtime = runtime.filter(|ticks| ticks.0 > 0)?;
    let position = item
        .user_data
        .as_ref()
        .map_or(Ticks(0), |data| data.playback_position_ticks.min(Ticks(runtime.0)));
    let left = std::time::Duration::from(Ticks((runtime.0 - position.0).max(0)));
    let (hour, minute) = localtime::hour_minute(SystemTime::now() + left)?;
    Some(tr!("item-ends-note", time = format!("{hour:02}:{minute:02}")))
}

/// A stream language code in its own name: `eng` is English, `pt-br` Brazilian Portuguese
/// (the server's own spelling is kept). A code this doesn't know is upper-cased.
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

/// The meta line: `S4:E1 . 2026 . 1h 50m . R . star 6.8 . <tail>`, the star in `warning`
/// and the rest in `ink_muted`. `runtime` says how long it runs (the item's own unless a
/// version is chosen); `episode_label_in_name` leaves the episode's label out where the
/// name already carries it; `plain` leaves out the runtime.
pub fn meta_line(
    item: &BaseItemDto,
    runtime: Option<Ticks>,
    tail: Option<&str>,
    episode_label_in_name: bool,
    plain: bool,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let font = text_style::style("sm", scale);
    let mut parts: Vec<String> = Vec::new();
    if item.kind == BaseItemKind::Episode && !episode_label_in_name {
        let label = episode_label(item);
        if !label.is_empty() {
            parts.push(label);
        }
    }
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(ticks) = runtime.filter(|ticks| ticks.0 > 0).filter(|_| !plain) {
        parts.push(runtime_text(ticks));
    }
    if let Some(rating) = &item.official_rating {
        parts.push(rating.clone());
    }
    let mut line = row().key("hero-meta").gap(0.).center_y();
    let mut started = false;
    let separator = |line: El, started: bool| {
        if started {
            line.child(text(" . ").font(font).color(tokens.ink_muted))
        } else {
            line
        }
    };
    for part in &parts {
        line = separator(line, started);
        started = true;
        line = line.child(text(part.clone()).font(font).color(tokens.ink_muted));
    }
    if let Some(score) = item.community_rating {
        line = separator(line, started);
        started = true;
        let score = crate::i18n::decimal(format!("{score:.1}"));
        line = line
            .child(
                text(STAR_GLYPH.to_owned())
                    .font(text_style::icon_at(STAR, true))
                    .color(tokens.warning),
            )
            .child(text(score).font(font).color(tokens.ink_muted));
    }
    if let Some(tail) = tail.filter(|tail| !tail.is_empty()) {
        line = separator(line, started);
        let _ = started;
        line = line.child(text(tail.to_owned()).font(font).color(tokens.ink_muted));
    }
    line
}

#[cfg(test)]
mod tests {
    use jellyfin::Ticks;
    use jellyfin::models::BaseItemDto;

    use super::{ends_note, language_name, time_left};

    /// When it ends follows the version the page picked: an item whose own runtime the
    /// server doesn't give still says when the chosen source will be over. (The egui
    /// version's shapes test for a turning hero's single fade does not port: the crossfade
    /// is now an opacity layer drawn here, with no shapes to count.)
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

    /// The Resume note comes from the version the page picked, as playing it would: a
    /// shorter cut says less time is left.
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

    #[test]
    fn language_names() {
        assert_eq!(language_name("eng"), "English");
        assert_eq!(language_name("pt-br"), "Brazilian Portuguese");
        assert_eq!(language_name("xx"), "XX");
    }
}
