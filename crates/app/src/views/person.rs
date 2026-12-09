//! A person's page: a film of theirs washed down at the top, their portrait beside their name,
//! their role and where and when they were born, their biography (five lines, then *More*), and
//! what of theirs is in the library as posters.
//!
//! The picture is a film's rather than a banner of their own: a person has no backdrop, and one
//! of their films leads into *In your library* better than a blank panel. Without a film of
//! theirs with a picture the page keeps the plain backdrop under its words.
//!
//! On a phone in portrait (`layout::Size::Compact`) the film is the one the person was opened
//! from (the route's `from`, an item page's cast), else one of theirs, as a 220-point band under
//! the floating top row; the portrait overlaps the band's bottom at the left with the name and the
//! born line beside it, and the biography and the works' shelf run under them at the page's 16.
//!
//! The person's item comes from `/Items/{id}` (the biography in `Overview`, the birth date in
//! `PremiereDate`, the birth place in `ProductionLocations`); what they're in is a query over
//! the library by person, newest first.
//!
//! Differences from the egui version, forced by Rune's view model: there is no measured text in
//! a view, so whether the biography is cut at five lines (and *More* shows) is estimated from
//! its length and width ([`bio_needs_more`]) instead of from a laid-out galley, and the *More*
//! link sits in the words' column rather than in a centred 120-wide place on the desktop. A
//! card's context menu is the same item menu the library builds, hung from the card on a
//! secondary press, with *Add to playlist…* opening the page's dialog (see the field).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};
use rune::{Cx, El, PointerPress, ScrollSpec, Tx, col, el, row, text};

use crate::app::State;
use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::downloads::{Downloads, Offer};
use crate::i18n::tr;
use crate::item_menu;
use crate::keys::{Action, Scope};
use crate::layout::{self, PageScroll};
use crate::nav::{NavRequest, Route};
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::theme::{Tokens, text as text_style};
use crate::views::Page;
use crate::views::dialogs::{AddToPlaylist, AddToPlaylistSlot};
use crate::widgets::menu::MenuAction;
use crate::widgets::popup::{Entry, MenuOptions, Opened};
use crate::widgets::shelf;
use crate::widgets::state;
use crate::widgets::text::{Load, POSTER_W};
use crate::widgets::{avatar, card, hero, image};

/// The top's height; the portrait's size and place, and the words beside it.
const HERO_H: f32 = 400.;
/// How much of the top the page's flow takes: its picture runs to 400, while the works' heading
/// starts at 396 (28 points under this flow, with the shelf's gap), rising into the fade.
const WORKS_FLOW: f32 = HERO_H - 28.;
const PORTRAIT_W: f32 = 170.;
const PORTRAIT_H: f32 = 255.;
const PORTRAIT_TOP: f32 = 100.;
const PAGE_MARGIN: f32 = 40.;
const WORDS_GAP: f32 = 32.;
const NAME_SIZE: f32 = 44.;
/// How wide the biography runs, and how many lines show until *More*.
const BIO_W: f32 = 640.;
const BIO_ROWS: usize = 5;
/// The works' posters (the library grid's size) and the room between them.
const POSTER_SCALE: f32 = 112. / POSTER_W;
const POSTER_GAP: f32 = 21.;
const TITLE_GAP: f32 = 4.;

/// A phone's page: the band of the film it heads with and how much of it fades into the page.
const PHONE_BAND_H: f32 = 220.;
const PHONE_FADE: f32 = 110.;
/// The page's colour over the band, so the portrait and the words read on any film.
const PHONE_WASH: f32 = 0.55;
/// The portrait, overlapping the band's bottom by [`PHONE_PORTRAIT_RISE`], and the words beside it.
const PHONE_PORTRAIT_W: f32 = 110.;
const PHONE_PORTRAIT_H: f32 = 165.;
const PHONE_PORTRAIT_RISE: f32 = 110.;
const PHONE_WORDS_GAP: f32 = 16.;
/// The name's top, down from the portrait's.
const PHONE_NAME_TOP: f32 = 64.;
const PHONE_NAME_SIZE: f32 = 26.;
/// The works' posters, 10 apart so three fill the page's width.
const PHONE_POSTER_GAP: f32 = 10.;

/// Material Symbols glyphs for the item menu entries (the library's set).
const GLYPH_PLAY: &str = "\u{e037}";
const GLYPH_REPLAY: &str = "\u{e042}";
const GLYPH_QUEUE_NEXT: &str = "\u{e066}";
const GLYPH_ADD_QUEUE: &str = "\u{e05c}";
const GLYPH_CLOSE: &str = "\u{e5cd}";
const GLYPH_CHECK_CIRCLE: &str = "\u{f0be}";
const GLYPH_CHECK: &str = "\u{e668}";
const GLYPH_FAVORITE: &str = "\u{e87e}";
const GLYPH_PLAYLIST_ADD: &str = "\u{e03b}";
const GLYPH_DOWNLOAD: &str = "\u{f090}";
const GLYPH_DELETE: &str = "\u{e92e}";
const GLYPH_REFRESH: &str = "\u{e5d5}";

struct PersonData {
    person: BaseItemDto,
    works: Vec<BaseItemDto>,
    /// The film or show the page was opened from, which heads a phone's page.
    from: Option<BaseItemDto>,
}

/// The person and what they're in, newest first, and the item it was opened from where that's one
/// of the works (no request of its own). An item that isn't among them arrives separately
/// (`PersonPage::request_from`), so neither the biography nor the works wait for it, and no layout
/// but the phone asks for it.
async fn load(client: Client, id: String, from: Option<String>) -> jellyfin::Result<PersonData> {
    let person = client
        .item(
            &id,
            &[ItemField::Overview, ItemField::ProductionLocations, ItemField::Tags],
        )
        .await?;
    let query = ItemsQuery {
        person_ids: vec![id],
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        recursive: true,
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        sort_order: Some(SortOrder::Descending),
        fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
        ..Default::default()
    };
    let works = client.items(&query).await?.items;
    let from = from.and_then(|from| works.iter().find(|work| work.id == from).cloned());
    Ok(PersonData { person, works, from })
}

pub struct PersonPage {
    id: String,
    /// The item the page was opened from (`Route::Person`'s `from`).
    from: Option<String>,
    /// The top bar's title: the route's name until the person loads.
    name: String,
    data: Load<PersonData>,
    loading: Option<Task<jellyfin::Result<PersonData>>>,
    /// The item a phone's band heads with, when it isn't among the works: asked for after the
    /// page shows, so the biography and works don't wait for it.
    from_load: Option<Task<jellyfin::Result<BaseItemDto>>>,
    /// The band's item was asked for (it may have been refused).
    from_requested: bool,
    /// The `services.user_data` the data was loaded at; `None` before the first load or after
    /// Retry.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// The whole biography rather than its first lines (*More*). Shared with the *More* link's
    /// press handler (a view borrows the page).
    bio_open: Rc<Cell<bool>>,
    /// The biography value the last poll saw, for reporting the toggle as a change.
    bio_seen: Cell<bool>,
    /// The biography was cut this frame (estimated, see [`bio_needs_more`]), so its *More* (or
    /// *Less*) is drawn and the cursor can stop on it. Set as the page draws.
    show_more: Cell<bool>,
    /// Whether the last view was a phone's, for the band item's separate request (poll has no
    /// layout). Set as the page draws.
    compact: Cell<bool>,
    /// *Retry* was pressed on the failed state; the next poll reloads (shared with its handler).
    retry: Rc<Cell<bool>>,
    /// The wake the load tasks need, stashed from the first view (poll gets no State).
    wake: RefCell<Option<Wake>>,
    /// The scroll container's last reported offset and maximum, for the shell's hiding bar.
    scroll_offset: Rc<Cell<f32>>,
    scroll_max: Rc<Cell<f32>>,
    prev_scroll: Cell<PageScroll>,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_slot: AddToPlaylistSlot,
}

impl PersonPage {
    pub fn new(id: String, name: String, from: Option<String>) -> Self {
        Self {
            id,
            from,
            name,
            data: Load::Loading,
            loading: None,
            from_load: None,
            from_requested: false,
            loaded_at: None,
            cursor: Cursor::default(),
            bio_open: Rc::new(Cell::new(false)),
            bio_seen: Cell::new(false),
            show_more: Cell::new(false),
            compact: Cell::new(false),
            retry: Rc::new(Cell::new(false)),
            wake: RefCell::new(None),
            scroll_offset: Rc::new(Cell::new(0.)),
            scroll_max: Rc::new(Cell::new(0.)),
            prev_scroll: Cell::new(PageScroll::default()),
            add_slot: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Fetches the person and their works again. What's on screen stays up until it arrives; a
    /// load still running is replaced, which cancels it. Returns whether a load started (it
    /// cannot until a view has stashed the wake).
    fn reload(&mut self, services: &Services) -> bool {
        let Some(wake) = self.wake.borrow().clone() else {
            return false;
        };
        self.loaded_at = Some(services.user_data);
        self.from_load = None;
        self.from_requested = false;
        let client = services.session.client.clone();
        self.loading = Some(Task::spawn(&wake, load(client, self.id.clone(), self.from.clone())));
        true
    }

    /// Asks for the item the band heads with, when it isn't among the works: only on a phone
    /// (other layouts don't draw it), and once per load, so the page shows without waiting.
    /// Returns whether a request started.
    fn request_from(&mut self, services: &Services) -> bool {
        let Load::Loaded(data) = &self.data else {
            return false;
        };
        if !self.compact.get() || data.from.is_some() || self.from_requested {
            return false;
        }
        let Some(from) = self.from.clone() else {
            return false;
        };
        let Some(wake) = self.wake.borrow().clone() else {
            return false;
        };
        self.from_requested = true;
        let client = services.session.client.clone();
        self.from_load = Some(Task::spawn(&wake, async move { client.item(&from, &[]).await }));
        true
    }

    /// The band's item, once it arrives (or why it didn't, which leaves the band on a work of
    /// theirs). Returns whether it arrived.
    fn poll_from(&mut self) -> bool {
        let Some(result) = self.from_load.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.from_load = None;
        match result {
            Ok(item) => {
                if let Load::Loaded(data) = &mut self.data {
                    data.from = Some(item);
                }
            }
            Err(err) => tracing::debug!("the film a person was opened from didn't load: {err}"),
        }
        true
    }

    /// The element the cursor's selected card (or the *More* link) carries, for the reveal.
    fn reveal_key(&self, position: Position) -> String {
        if self.show_more.get() && position.section == 0 {
            "person-more".to_owned()
        } else {
            format!("person-work-{}", position.index)
        }
    }

    /// The biography about `overview` at `width`: its text element, cut at [`BIO_ROWS`] lines
    /// unless it is open, and the *More* link where it is cut or open.
    fn bio_el(&self, overview: &str, width: f32, more_selected: bool, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let open = self.bio_open.get();
        let cut = bio_needs_more(overview, width, scale);
        self.show_more.set(cut || open);
        let mut bio = text(overview.to_owned())
            .key("person-bio")
            .w(width)
            .font(text_style::style("base", scale))
            .color(tokens.ink);
        if !open {
            bio = bio.max_lines(BIO_ROWS);
        }
        let mut words = col().key("person-bio-words").gap(6.).child(bio);
        if cut || open {
            words = words.child(self.more_link(more_selected && (cut || open), &tokens, scale));
        }
        words
    }

    /// The biography's *More* (or *Less*, while open): flipping it on a press; the keyboard's
    /// cursor stops on it too (`ringed`, approximated with a border round the words).
    fn more_link(&self, ringed: bool, tokens: &Tokens, scale: f32) -> El {
        let word = match self.bio_open.get() {
            true => tr!("item-less"),
            false => tr!("item-more"),
        };
        let mut style = text_style::style("sm", scale);
        style.weight = 600.;
        let cell = self.bio_open.clone();
        let mut link = el()
            .key("person-more")
            .role("button")
            .label(word.clone())
            .px(4.)
            .py(2.)
            .radius(6.)
            .focusable(false)
            .child(text(word).font(style).color(tokens.brand))
            .on_press_tx(move |_st: &mut State, tx: &mut Tx| {
                cell.set(!cell.get());
                tx.wake_after(Duration::from_millis(1));
            });
        if ringed {
            link = link.border(2.0, tokens.brand);
        }
        link
    }
}

impl Page for PersonPage {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, services: &mut Services, nav: &mut Vec<NavRequest>, _tx: &mut Tx) -> bool {
        browse::on_key(self, action, services, nav)
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn overlay_key(
        &mut self,
        press: &crate::keys::Press,
        services: &mut Services,
        _nav: &mut Vec<NavRequest>,
        _tx: &mut Tx,
    ) -> bool {
        // The *Add to playlist* dialog's keys, before the page's bound scope.
        if let Ok(mut guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_mut()
        {
            let wake = self.wake.borrow().clone().unwrap_or_else(crate::task::noop_wake);
            match press.key {
                // Esc is the kit dialog's dismissal (its on_close clears this slot):
                // capture must stand aside for it, or the shell's Back pops this page.
                rune::Key::Escape => return false,
                rune::Key::Enter => {
                    let index = dialog.highlighted();
                    let client = services.session.client.clone();
                    dialog.choose(index, client, &wake);
                }
                rune::Key::Up => dialog.move_highlight(-1),
                rune::Key::Down => dialog.move_highlight(1),
                rune::Key::Backspace => dialog.backspace(),
                _ => {
                    if let Some(c) = press.typed_char() {
                        dialog.type_char(c);
                    }
                }
            }
            return true;
        }
        false
    }

    fn page_scroll(&self) -> Option<PageScroll> {
        let current = PageScroll::note(self.prev_scroll.get(), self.scroll_offset.get(), self.scroll_max.get());
        self.prev_scroll.set(current);
        Some(current)
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        if self.wake.borrow().is_none() {
            *self.wake.borrow_mut() = Some(s.wake());
        }
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let animated = s.animations(cx);
        let size = s.layout_size(cx);
        let compact = layout::compact(size);
        self.compact.set(compact);
        let content = match &self.data {
            Load::Loading => col()
                .key("person-loading")
                .w_full()
                .h_full()
                .child(el().key("person-top-room").h(layout::bar_room(size)))
                .child(state::spinner(&tokens, scale, animated)),
            Load::Failed(message) => {
                let message = message.clone();
                let retry = self.retry.clone();
                col()
                    .key("person-failed")
                    .w_full()
                    .h_full()
                    .child(el().key("person-top-room").h(layout::bar_room(size)))
                    .child(state::error(
                        &message,
                        &tokens,
                        scale,
                        animated,
                        move |_st: &mut State| {
                            retry.set(true);
                        },
                    ))
            }
            Load::Loaded(data) => self.show_page(data, compact, s, cx),
        };
        let root = el().key("person-root").w_full().h_full().child(content);
        if let Ok(guard) = self.add_slot.lock()
            && let Some(dialog) = guard.as_ref()
        {
            dialog.mount(&self.add_slot, s, cx);
        }
        root
    }

    fn poll(&mut self, services: &mut Services, _nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let mut changed = false;
        if self.retry.take() {
            if matches!(self.data, Load::Failed(_)) {
                self.data = Load::Loading;
            }
            self.loaded_at = None;
            changed = true;
        }
        if self.loaded_at != Some(services.user_data) {
            if self.reload(services) {
                changed = true;
            } else {
                // No wake stashed yet (before the first view): ask again shortly.
                tx.wake_after(Duration::from_millis(16));
            }
        }
        if let Some(result) = self.loading.as_mut().and_then(|task| task.poll()) {
            self.loading = None;
            match result {
                Ok(data) => {
                    if !data.person.name.is_empty() {
                        self.name = data.person.name.clone();
                    }
                    self.data = Load::Loaded(data);
                }
                Err(err) => self.data = Load::Failed(services.handle_error(&err)),
            }
            changed = true;
        }
        changed |= self.request_from(services);
        changed |= self.poll_from();
        if self.bio_open.get() != self.bio_seen.get() {
            self.bio_seen.set(self.bio_open.get());
            changed = true;
        }
        if self.cursor.take_reveal() {
            if let Some(position) = self.cursor.selected() {
                tx.scroll_into_view_in("person-scroll", self.reveal_key(position));
            }
            changed = true;
        }
        // The *Add to playlist* dialog's request.
        {
            let mut guard = match self.add_slot.lock() {
                Ok(guard) => guard,
                Err(_) => return changed,
            };
            if let Some(dialog) = guard.as_mut() {
                let was_busy = dialog.busy() || dialog.has_loading();
                if !dialog.poll(services) {
                    *guard = None;
                }
                changed |= was_busy;
            }
        }
        changed
    }
}

impl PersonPage {
    /// The person's top and the works under it, in the page's scroll container.
    fn show_page(&self, data: &PersonData, compact: bool, s: &State, cx: &mut Cx<State>) -> El {
        let size = s.layout_size(cx);
        let (margin, poster_gap) = match compact {
            true => (layout::side(size), PHONE_POSTER_GAP),
            false => (PAGE_MARGIN, POSTER_GAP),
        };
        let works_section = usize::from(self.show_more.get());
        let on_more = self.cursor.is_selected(0, 0) && self.show_more.get();
        let (win_w, _) = cx.window_size();
        let cards: Vec<El> = data
            .works
            .iter()
            .enumerate()
            .map(|(index, work)| {
                poster_card(
                    work,
                    POSTER_SCALE,
                    self.cursor.is_selected(works_section, index),
                    index,
                    &self.add_slot,
                    s,
                    cx,
                )
            })
            .collect();
        let shown_w = POSTER_W * POSTER_SCALE;
        let n = data.works.len() as f32;
        let content_w = if data.works.is_empty() {
            0.
        } else {
            2. * margin + n * shown_w + (n - 1.).max(0.) * poster_gap
        };
        let arrows = content_w > win_w + 0.5;

        let mut content = col().key("person-content").w_full().gap(0.0);
        content = match compact {
            true => content.child(self.phone_top(data, on_more, s, cx)),
            false => content.child(self.top(data, on_more, s, cx)),
        };
        content = content.child(el().key("person-works-gap").h(if compact { 28. } else { 24. }));
        if !data.works.is_empty() {
            let title = tr!("person-in-library", count = data.works.len());
            content = content.child(shelf::shelf(
                "person-works",
                &title,
                poster_gap,
                TITLE_GAP,
                margin,
                arrows,
                cards,
                s,
                cx,
            ));
        }
        // The dock floats over a phone's page; the shelf keeps room at the end so its last row
        // scrolls clear of it.
        content = content.child(el().key("person-end").h(32. + layout::page_end(size)));

        let offset = self.scroll_offset.clone();
        let max = self.scroll_max.clone();
        el().key("person-scroll")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |pos: rune::ScrollPos| {
                offset.set(pos.offset[1]);
                max.set(pos.max[1]);
            })
            .child(content)
    }

    /// The page's top (desktop): the film of theirs washed down, the portrait beside the name,
    /// the born line and the biography.
    fn top(&self, data: &PersonData, on_more: bool, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let (win_w, _) = cx.window_size();
        // A film of theirs with a picture, washed down further than a hero's veil, so the
        // portrait and the words read on any film. Without one the window's own gradient shows
        // through, as it does behind the rest of the work.
        let mut top = el().key("person-top").w_full().h(WORKS_FLOW);
        if let Some(film) = film_with_a_picture(&data.works) {
            top = top.child(hero::picture(film, win_w, HERO_H, 160., s, cx).absolute(0., 0.));
        }
        let portrait = portrait_el(&data.person, PORTRAIT_W, PORTRAIT_H, &tokens, scale, s, cx)
            .absolute(PAGE_MARGIN, PORTRAIT_TOP);
        top = top.child(portrait);

        let left = PAGE_MARGIN + PORTRAIT_W + WORDS_GAP;
        let words_w = (win_w - left - PAGE_MARGIN).max(1.);
        let mut name_style = text_style::style("2xl", scale);
        name_style.size = NAME_SIZE;
        let mut words = col()
            .key("person-words")
            .w(words_w)
            .gap(0.0)
            .child(
                text(data.person.name.clone())
                    .key("person-name")
                    .w_full()
                    .max_lines(2)
                    .font(name_style)
                    .color(tokens.ink),
            )
            .child(el().key("person-name-gap").h(12.))
            .child(
                text(facts_line(&data.person))
                    .key("person-facts")
                    .w_full()
                    .max_lines(2)
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            )
            .child(el().key("person-facts-gap").h(12.));
        if let Some(overview) = data.person.overview.as_deref().filter(|text| !text.is_empty()) {
            let bio_w = BIO_W.min(words_w);
            words = words.child(self.bio_el(overview, bio_w, on_more, s, cx));
        } else {
            self.show_more.set(false);
        }
        top.child(words.absolute(left, PORTRAIT_TOP + 10.))
    }

    /// A phone's top: the band of the film the page was opened from (else one of theirs) washed
    /// down and faded into the page, the portrait overlapping its bottom at the left with the
    /// name and the born line beside it, then the biography across the page with *More* (or
    /// *Less*).
    fn phone_top(&self, data: &PersonData, on_more: bool, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let size = s.layout_size(cx);
        let side = layout::side(size);
        let (win_w, _) = cx.window_size();
        let mut band = el().key("person-phone-band").w_full().h(PHONE_BAND_H);
        if let Some(film) = band_item(data) {
            band = band.child(hero::phone_picture(
                film,
                win_w,
                PHONE_BAND_H,
                PHONE_WASH,
                PHONE_FADE,
                s,
                cx,
            ));
        }
        let portrait = portrait_el(&data.person, PHONE_PORTRAIT_W, PHONE_PORTRAIT_H, &tokens, scale, s, cx);
        let mut name_style = text_style::style("2xl", scale);
        name_style.size = PHONE_NAME_SIZE;
        let beside = col()
            .key("person-phone-words")
            .grow(1.0)
            .shrink()
            .gap(0.0)
            .child(el().key("person-phone-name-top").h(PHONE_NAME_TOP))
            .child(
                text(data.person.name.clone())
                    .key("person-name")
                    .w_full()
                    .max_lines(2)
                    .font(name_style)
                    .color(tokens.ink),
            )
            .child(el().key("person-phone-facts-gap").h(6.))
            .child(
                text(facts_line(&data.person))
                    .key("person-facts")
                    .w_full()
                    .max_lines(3)
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        let mut top = col().key("person-phone-top").w_full().gap(0.0).child(band).child(
            row()
                .key("person-phone-head")
                .w_full()
                .px(side)
                .gap(PHONE_WORDS_GAP)
                .mt(-PHONE_PORTRAIT_RISE)
                .child(portrait)
                .child(beside),
        );
        if let Some(overview) = data.person.overview.as_deref().filter(|text| !text.is_empty()) {
            let bio_w = win_w - 2. * side;
            top = top.child(
                el().key("person-phone-bio-wrap")
                    .w_full()
                    .px(side)
                    .child(self.bio_el(overview, bio_w, on_more, s, cx)),
            );
        } else {
            self.show_more.set(false);
        }
        top
    }
}

/// The person's portrait (\`w\` × \`h\`, radius \`lg\`) over a soft shadow, or their initials on
/// their avatar's pastel where they have none.
fn portrait_el(person: &BaseItemDto, w: f32, h: f32, tokens: &Tokens, scale: f32, s: &State, cx: &mut Cx<State>) -> El {
    let request = person.image(ImageType::Primary);
    if request.is_some() {
        return image::show(request.as_ref(), Some(person), w, h, tokens.radius_lg, s, cx).shadow(
            6.0,
            20.0,
            tokens.surface_shadow,
        );
    }
    let initials: String = person
        .name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    let mut style = text_style::style("2xl", scale);
    style.size = (w * 0.22).max(16.);
    el().key("person-portrait")
        .size(w, h)
        .radius(tokens.radius_lg)
        .fill(avatar::colour(tokens, &person.name))
        .shadow(6.0, 20.0, tokens.surface_shadow)
        .center()
        .child(text(initials).font(style).color(tokens.avatar_foreground))
}

/// One work's poster card, wrapped: press opens the item, hover prefetches its page, and a
/// secondary press opens its context menu hung from the card. The wrapper carries its key.
fn poster_card(
    item: &BaseItemDto,
    card_scale: f32,
    selected: bool,
    index: usize,
    add_slot: &AddToPlaylistSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let inner = card::poster(item, card_scale, selected, false, s, cx);
    let route = Route::for_item(item);
    let hover_route = route.clone();
    let press_route = route.clone();
    let anchor = format!("person-work-{index}");
    let menu_item = item.clone();
    let menu_anchor = anchor.clone();
    let menu_add = add_slot.clone();
    el().key(anchor)
        .focusable(false)
        .on_hover(move |st: &mut State| {
            st.services_mut().prefetch.hover(hover_route.clone());
        })
        .on_press(move |st: &mut State| st.nav.push(NavRequest::Push(press_route.clone())))
        .on_secondary_press(move |st: &mut State, press: PointerPress, _tx: &mut Tx| {
            open_item_menu(
                st,
                &menu_item,
                &menu_anchor,
                tokens,
                &menu_add,
                Some((press.x, press.y)),
            );
        })
        .child(inner)
}

/// A card's context menu, hung from its anchor: built from the item menu's rules, and carried
/// out by the services, with *Add to playlist…* opening the page's dialog (see the field).
fn open_item_menu(
    st: &mut State,
    item: &BaseItemDto,
    anchor_key: &str,
    tokens: Tokens,
    add_slot: &AddToPlaylistSlot,
    point: Option<(f32, f32)>,
) {
    let queue = st.services().queueing();
    let Some((entries, actions)) = item_menu_entries(item, &st.services().downloads, queue, &tokens) else {
        return;
    };
    let pick_item = item.clone();
    let pick_add = add_slot.clone();
    st.open_menu(
        anchor_key.to_owned(),
        entries,
        Opened::Pointer,
        MenuOptions {
            title: Some(item.name.clone()),
            ..Default::default()
        },
        point,
        move |s: &mut State, index: usize| {
            let Some(action) = actions.get(index).copied() else {
                return;
            };
            if matches!(action, MenuAction::AddToPlaylist) {
                let client = s.services().session.client.clone();
                let wake = s.wake();
                let dialog = AddToPlaylist::new(&pick_item, client, &wake);
                if let Ok(mut slot) = pick_add.lock() {
                    *slot = Some(dialog);
                }
            } else if let Some((_, services, _)) = s.top_page_mut() {
                let _ = services.carry_out(action, &pick_item);
            }
        },
    );
}

/// A card's context menu entries and what each asks for, the rules `item_menu` had in the egui
/// version (mirroring the library page's builder): play or resume (a series or season from its
/// next episode), play next/add to queue while something plays, remove from Continue Watching,
/// watched/favorite toggles, add to playlist, and its download offer. `None` for kinds with
/// none of the entries (libraries, people).
fn item_menu_entries(
    item: &BaseItemDto,
    downloads: &Downloads,
    queue: bool,
    tokens: &Tokens,
) -> Option<(Vec<Entry>, Vec<MenuAction>)> {
    let mut actions = Vec::new();
    let mut entries = Vec::new();
    if item_menu::is_playable(item) {
        match item_menu::resume_point(item) {
            Some(position) => {
                actions.push(MenuAction::Play { start: Some(position) });
                entries.push(
                    Entry::new(tr!(
                        "item-resume-from",
                        time = crate::widgets::text::timestamp(position.into())
                    ))
                    .icon(GLYPH_PLAY, true),
                );
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play-from-beginning")).icon(GLYPH_REPLAY, true));
            }
            None => {
                actions.push(MenuAction::Play { start: None });
                entries.push(Entry::new(tr!("item-play")).icon(GLYPH_PLAY, true));
            }
        }
    } else if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
        actions.push(MenuAction::UpNext);
        entries.push(Entry::new(tr!("item-play")).icon(GLYPH_PLAY, true));
    }
    if queue && item_menu::can_queue(item) {
        actions.push(MenuAction::PlayNext);
        entries.push(Entry::new(tr!("item-play-next")).icon(GLYPH_QUEUE_NEXT, true));
        actions.push(MenuAction::AddToQueue);
        entries.push(Entry::new(tr!("item-add-to-queue")).icon(GLYPH_ADD_QUEUE, true));
    }
    if item_menu::resume_point(item).is_some() {
        actions.push(MenuAction::RemoveFromContinue);
        entries.push(
            Entry::new(tr!("item-remove-from-continue"))
                .icon(GLYPH_CLOSE, true)
                .separated(),
        );
    }
    if !item_menu::can_mark(item) {
        return (!entries.is_empty()).then_some((entries, actions));
    }
    let played = item_menu::is_played(item);
    actions.push(MenuAction::Mark(item_menu::Mark::Played(!played)));
    let watched = if played {
        Entry::new(tr!("item-watched"))
            .icon(GLYPH_CHECK_CIRCLE, true)
            .tint(tokens.success)
    } else {
        Entry::new(tr!("item-watched")).icon(GLYPH_CHECK, false)
    };
    entries.push(watched.toggled(played).separated());
    let favorite = item_menu::is_favorite(item);
    actions.push(MenuAction::Mark(item_menu::Mark::Favorite(!favorite)));
    let heart = if favorite {
        Entry::new(tr!("item-favorite"))
            .icon(GLYPH_FAVORITE, true)
            .tint(tokens.red)
    } else {
        Entry::new(tr!("item-favorite")).icon(GLYPH_FAVORITE, false)
    };
    entries.push(heart.toggled(favorite));
    if item_menu::can_add_to_playlist(item) {
        actions.push(MenuAction::AddToPlaylist);
        entries.push(
            Entry::new(tr!("item-add-to-playlist"))
                .icon(GLYPH_PLAYLIST_ADD, true)
                .separated(),
        );
    }
    if let Some(offer) = downloads.offer(item) {
        let folder = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
        let entry = match offer {
            Offer::Download if folder => Entry::new(tr!("item-download-all-episodes")).icon(GLYPH_DOWNLOAD, true),
            Offer::Download => Entry::new(tr!("item-download")).icon(GLYPH_DOWNLOAD, true),
            Offer::Cancel => Entry::new(tr!("item-cancel-download")).icon(GLYPH_CLOSE, true),
            Offer::Remove => Entry::new(tr!("item-remove-download")).icon(GLYPH_DELETE, false),
            Offer::Retry => Entry::new(tr!("item-retry-download")).icon(GLYPH_REFRESH, true),
        };
        actions.push(MenuAction::Download(offer));
        entries.push(if item_menu::can_add_to_playlist(item) {
            entry
        } else {
            entry.separated()
        });
    }
    Some((entries, actions))
}

/// Whether `overview` runs past [`BIO_ROWS`] lines at `width`: estimated from its length, as
/// Rune views have no measured text (the egui version read the laid-out galley's elision). An
/// average body character is about eight points at 100%, so the estimate errs on the side of
/// offering *More* for a long biography rather than hiding its end.
fn bio_needs_more(overview: &str, width: f32, scale: f32) -> bool {
    // Paragraphs wrap independently: count each one's lines and add them.
    let chars_per_line = (width / (8. * scale.max(0.1))).max(8.);
    let lines: f32 = overview
        .split('\n')
        .map(|paragraph| (paragraph.chars().count() as f32 / chars_per_line).ceil().max(1.))
        .sum();
    lines > BIO_ROWS as f32
}

/// The film that heads a phone's page: the one it was opened from, where it has a picture, else
/// the first of their works that has one.
fn band_item(data: &PersonData) -> Option<&BaseItemDto> {
    data.from
        .as_ref()
        .filter(|from| from.backdrop_image().is_some())
        .or_else(|| film_with_a_picture(&data.works))
}

/// The film of theirs that heads the page: the first of their works with a backdrop. `None` where
/// none has one, and the window's gradient shows instead.
fn film_with_a_picture(works: &[BaseItemDto]) -> Option<&BaseItemDto> {
    works.iter().find(|work| work.backdrop_image().is_some())
}

/// "Actor · Born 17 August 1943 in New York, USA", as far as the person's item says.
fn facts_line(person: &BaseItemDto) -> String {
    let mut facts = vec![tr!("person-actor")];
    if let Some(born_text) = born(person) {
        facts.push(born_text);
    }
    facts.join(" · ")
}

/// "Born 17 August 1943 in New York, USA", from the person's birth date and place.
fn born(person: &BaseItemDto) -> Option<String> {
    let date = person.premiere_date.as_deref().and_then(date_text);
    let place = person
        .production_locations
        .iter()
        .find(|place| !place.is_empty())
        .map(String::as_str);
    match (date, place) {
        (Some(date), Some(place)) => Some(tr!("person-born-in", date = date, place = place)),
        (Some(date), None) => Some(tr!("person-born", date = date)),
        _ => None,
    }
}

/// `1943-08-17` (as a timestamp, with a `T`) as "17 August 1943", in the interface's language.
fn date_text(iso: &str) -> Option<String> {
    let date = iso.split_once('T').map_or(iso, |(date, _)| date);
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    Some(tr!("date-format", day = day, month = month_name(month)?, year = year))
}

/// The month's name in the interface's language.
fn month_name(month: u32) -> Option<String> {
    Some(match month {
        1 => tr!("date-january"),
        2 => tr!("date-february"),
        3 => tr!("date-march"),
        4 => tr!("date-april"),
        5 => tr!("date-may"),
        6 => tr!("date-june"),
        7 => tr!("date-july"),
        8 => tr!("date-august"),
        9 => tr!("date-september"),
        10 => tr!("date-october"),
        11 => tr!("date-november"),
        12 => tr!("date-december"),
        _ => return None,
    })
}

impl Browse for PersonPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    fn sections(&self) -> Vec<Section> {
        let Load::Loaded(data) = &self.data else {
            return Vec::new();
        };
        let mut sections = Vec::new();
        // The biography's *More* (or *Less*) stops the cursor before the works.
        if self.show_more.get() {
            sections.push(Section::row(1));
        }
        sections.push(Section::row(data.works.len()));
        sections
    }

    fn activate(&mut self, position: Position, _services: &mut Services, _nav: &mut Vec<NavRequest>) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let works_section = usize::from(self.show_more.get());
        if self.show_more.get() && position.section == 0 {
            self.bio_open.set(!self.bio_open.get());
            return;
        }
        if position.section != works_section {
            return;
        }
        if let Some(work) = data.works.get(position.index) {
            _nav.push(NavRequest::Push(Route::for_item(work)));
        }
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{bio_needs_more, date_text, film_with_a_picture};

    fn film(id: &str, backdrop: bool) -> BaseItemDto {
        let mut film: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": id,
            "Type": "Movie",
        }))
        .expect("a film");
        if backdrop {
            film.backdrop_image_tags = vec![format!("{id}-tag")];
        }
        film
    }

    /// The page heads with the first film of theirs that has a picture; with none the window's
    /// gradient shows, rather than a flat fill.
    #[test]
    fn a_persons_top_takes_the_first_film_with_a_picture() {
        let works = [film("one", false), film("two", true), film("three", true)];
        assert_eq!(film_with_a_picture(&works).map(|film| film.id.as_str()), Some("two"));
        assert!(film_with_a_picture(&[film("one", false)]).is_none());
        assert!(film_with_a_picture(&[]).is_none());
    }

    #[test]
    fn a_short_biography_needs_no_more_and_a_long_one_does() {
        assert!(!bio_needs_more("Born in a small town.", 640., 1.));
        assert!(bio_needs_more(&"word ".repeat(300), 640., 1.));
        // A narrow phone column cuts sooner than the desktop's 640.
        let text = "word ".repeat(80);
        assert!(bio_needs_more(&text, 358., 1.));
        assert!(!bio_needs_more(&text, 640., 1.));
    }

    #[test]
    fn a_birth_date_reads_as_a_date() {
        let text = date_text("1943-08-17T00:00:00Z").expect("a date");
        assert!(text.contains("17") && text.contains("1943"), "{text}");
        assert!(date_text("not-a-date").is_none());
        assert!(date_text("1943-13-01").is_none());
    }
}
