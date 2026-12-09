//! Search results for the term typed in the search field.
//!
//! **On a desktop (Spotlight)** the field is the shell bar's (the shell's own edit, shown in
//! the floating bar while the keyboard is in it): typing notifies this page
//! (`Page::set_search_term`), Enter or Down inside it hands the keyboard here
//! (`Page::enter_results`), and Up from the first row, or Shift+Tab, goes back to it. The egui
//! page drew its own centred 640 × 52 field under the bar; in Rune the shell owns that edit
//! (see `views/shell.rs`), so this page draws none on the desktop and `focus_search_field`
//! answers `false` — claiming a page-owned field would make the shell unfocus its own edit.
//! **On a phone** the field is this page's, drawn in the floating top row after Back
//! (`Page::phone_top_row`), backed by the same shell edit, so the bar and the top row are one
//! field in two places. Both have the search icon at their left end and *Clear* at their right
//! while they have text. Empty, the page lists the recent searches as pills (a click runs one
//! again) and *Recently added*; with a term, a pill per kind with its count (All, Films &
//! shows, Episodes, People; the chosen one in `brand`) over the results: films and shows as
//! posters (three across on a phone), episodes as stills and people as round faces in a
//! sideways row on a phone, as grids on the desktop. Enter in the field keeps the term among
//! the recent ones (as does opening a result) and, with Down, moves into the results; Up from
//! the first row comes back. Esc leaves the field for the page, and again leaves the page.
//!
//! The page searches the term it was given 300 ms after the last change, so a word typed at
//! speed costs one request; a spinner stands in while the search is out. Results aren't
//! reloaded when watch data changes elsewhere: they're what the user asked for at the time, and
//! a new search is a keystroke away.
//!
//! A card's context menu is the same item menu the library builds, hung from the card on a
//! secondary press, with *Add to playlist…* opening the page's dialog (see the field). Clearing
//! the field to empty is noticed from the shell edit as the page draws (the shell only forwards
//! non-empty terms), and a recent term run from the keyboard cursor cannot rewrite the shell
//! edit (no `State` reaches `activate`); the next typed change resyncs it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ImageType, ItemField, ItemSortBy};
use rune::{Cx, El, PointerPress, ScrollSpec, Tx, col, el, row};

use crate::app::State;
use crate::browse::{self, Browse, Cursor, Move, Position, Section};
use crate::config::Config;
use crate::downloads::{Downloads, Offer};
use crate::i18n::tr;
use crate::item_menu;
use crate::keys::{Action, Scope};
use crate::layout::{self, PageScroll};
use crate::nav::{NavRequest, Route};
use crate::services::Services;
use crate::task::{Deadline, Task, Wake};
use crate::theme::{SPACE, Tokens};
use crate::views::Page;
use crate::views::dialogs::{AddToPlaylist, AddToPlaylistSlot};
use crate::widgets::menu::MenuAction;
use crate::widgets::popup::{Entry, MenuOptions, Opened};
use crate::widgets::shelf;
use crate::widgets::state;
use crate::widgets::text::{CARD_GAP, LANDSCAPE_W, Load, POSTER_W};
use crate::widgets::{card, field, label, pill, round_button};

/// How long the box has to be still before the search goes out.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// How many results to ask for, all kinds together, and how many people.
const LIMIT: u32 = 60;
const PEOPLE_LIMIT: u32 = 24;
/// How many items *Recently added* shows.
const LATEST_LIMIT: u32 = 24;
/// Between a group's title and its first row, and above every group but the first.
const TITLE_GAP: f32 = 12.;
const GROUP_GAP: f32 = 24.;

/// Spotlight's field space at the page's top: the room a centred field took under the bar in
/// the egui version is now the bar room the shell bar itself takes.
const FIELD_TOP: f32 = 18.;
/// Spotlight's words and cards start at x 40.
const SPOT_PADDING: f32 = 40.;
/// Spotlight's cards at a 1000-point window (they grow with the window, `layout::wide_scale`):
/// posters 112 wide, stills 214 × 120, faces 64 across.
const SPOT_POSTER_W: f32 = 112.;
const SPOT_STILL_W: f32 = 214.;
const SPOT_GAP: f32 = 20.;
const FACE: f32 = 64.;
/// A phone's results: posters that fill three across, stills 220 × 124 (as Home's landscape
/// cards), the gap between posters, and the room a people row's cells keep for their names.
const PHONE_POSTER_MIN_W: f32 = 100.;
const PHONE_GAP: f32 = 14.;
const PHONE_STILL_W: f32 = 220.;

/// The search glyph and the clear (close) glyph, as the shell bar's field draws them.
const ICON_SEARCH: &str = "\u{ef7a}";
const ICON_CLOSE: &str = "\u{e5cd}";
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

/// What a search found: films, shows and episodes, and people.
#[derive(Default)]
struct Found {
    items: Vec<BaseItemDto>,
    people: Vec<BaseItemDto>,
}

impl Found {
    fn of(&self, kinds: &[BaseItemKind]) -> Vec<&BaseItemDto> {
        self.items.iter().filter(|item| kinds.contains(&item.kind)).collect()
    }
}

/// Spotlight's kinds of result, a pill each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    All,
    /// Films and shows.
    Titles,
    Episodes,
    People,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::All, Kind::Titles, Kind::Episodes, Kind::People];

    fn name(self) -> String {
        match self {
            Kind::All => tr!("search-kind-all"),
            Kind::Titles => tr!("search-kind-titles"),
            Kind::Episodes => tr!("search-kind-episodes"),
            Kind::People => tr!("search-kind-people"),
        }
    }

    /// How many results the kind has.
    fn count(self, found: &Found) -> usize {
        let titles = found.of(&[BaseItemKind::Movie, BaseItemKind::Series]).len();
        let episodes = found.of(&[BaseItemKind::Episode]).len();
        match self {
            Kind::All => titles + episodes + found.people.len(),
            Kind::Titles => titles,
            Kind::Episodes => episodes,
            Kind::People => found.people.len(),
        }
    }
}

/// One block of Spotlight's page, a section of its cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    /// The kind pills over the results.
    Kinds,
    /// The recent searches' pills, with the field empty.
    Recent,
    /// *Recently added*, with the field empty.
    Latest,
    /// A kind of result: its cards.
    Results(Kind),
}

pub struct SearchPage {
    /// What the results are for, or will be: the box's term, trimmed.
    term: String,
    /// Due 300 ms after the last change to the box; the search starts when it fires.
    debounce: Deadline,
    /// The search in flight. Replacing it cancels the request, so an older term's results can
    /// never land on a newer one's.
    search: Option<Task<jellyfin::Result<Found>>>,
    results: Load<Found>,
    cursor: Cursor,
    /// The page's width from the last frame, which the groups' column counts come from: the
    /// keys use the layout the page last showed.
    width: Cell<f32>,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_slot: AddToPlaylistSlot,
    /// Laid out as Spotlight's page last frame (everything but a phone).
    spotlight: Cell<bool>,
    /// The kind pill chosen.
    kind: Kind,
    /// The recent searches, newest first, from the config.
    recent: Vec<String>,
    /// *Recently added*, for the page while the field is empty.
    latest: Load<Vec<BaseItemDto>>,
    latest_task: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    /// The wake the search tasks need, stashed from the first view (poll gets no State).
    wake: RefCell<Option<Wake>>,
    /// *Retry* was pressed on the failed state; the next poll searches again (shared).
    retry: Rc<Cell<bool>>,
    /// A recent-search pill asked for its search at once rather than after the debounce.
    run_now: Rc<Cell<bool>>,
    /// *Clear* over the recent searches was pressed; the next poll forgets them all.
    clear_recent_flag: Rc<Cell<bool>>,
    /// A kind pill was pressed; the next poll chooses that kind.
    kind_pick: Rc<Cell<Option<Kind>>>,
    /// The shell edit's text as the last view saw it: a change the shell did not forward (it
    /// forwards only non-empty terms, e.g. clearing the field) arrives through `pending_term`.
    seen_shell: Rc<RefCell<String>>,
    /// The shell edit text a view saw change, for the next poll to apply as the term.
    pending_term: Rc<RefCell<Option<String>>>,
    /// A term run from the keyboard cursor: the shell edit still holds the old text, so the
    /// next view resyncs its seen text without applying it over the run term.
    suppress_sync: Rc<Cell<bool>>,
    /// The scroll container's last reported offset and maximum, for the shell's hiding bar.
    scroll_offset: Rc<Cell<f32>>,
    scroll_max: Rc<Cell<f32>>,
    prev_scroll: Cell<PageScroll>,
}

impl Default for SearchPage {
    fn default() -> Self {
        Self {
            term: String::new(),
            debounce: Deadline::default(),
            search: None,
            results: Load::Loading,
            cursor: Cursor::default(),
            width: Cell::new(0.),
            add_slot: std::sync::Arc::new(std::sync::Mutex::new(None)),
            spotlight: Cell::new(true),
            kind: Kind::All,
            recent: Config::load().recent_searches,
            latest: Load::Loading,
            latest_task: None,
            wake: RefCell::new(None),
            retry: Rc::new(Cell::new(false)),
            run_now: Rc::new(Cell::new(false)),
            clear_recent_flag: Rc::new(Cell::new(false)),
            kind_pick: Rc::new(Cell::new(None)),
            seen_shell: Rc::new(RefCell::new(String::new())),
            pending_term: Rc::new(RefCell::new(None)),
            suppress_sync: Rc::new(Cell::new(false)),
            scroll_offset: Rc::new(Cell::new(0.)),
            scroll_max: Rc::new(Cell::new(0.)),
            prev_scroll: Cell::new(PageScroll::default()),
        }
    }
}

impl SearchPage {
    fn found(&self) -> Option<&Found> {
        match &self.results {
            Load::Loaded(found) => Some(found),
            _ => None,
        }
    }

    fn wake_now(&self) -> Option<Wake> {
        self.wake.borrow().clone()
    }

    /// A chosen kind that a new answer has nothing of goes back to *All*, so the pills never
    /// leave the pane blank.
    fn settle_kind(&mut self) {
        if self.kind == Kind::All {
            return;
        }
        if let Some(found) = self.found()
            && self.kind.count(found) == 0
        {
            self.kind = Kind::All;
            self.cursor.hide();
        }
    }

    /// Starts the search for the page's term, now that the box has been still for
    /// [`DEBOUNCE`]. Returns whether one started (a wake must have been stashed by a view).
    fn search_now(&mut self, services: &Services) -> bool {
        if self.term.is_empty() {
            return false;
        }
        let Some(wake) = self.wake_now() else {
            return false;
        };
        let client = services.session.client.clone();
        let query = ItemsQuery {
            search_term: Some(self.term.clone()),
            include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode],
            recursive: true,
            sort_by: vec![ItemSortBy::SortName],
            fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
            limit: Some(LIMIT),
            ..Default::default()
        };
        let people = self.term.clone();
        self.search = Some(Task::spawn(&wake, async move {
            let items = client.items(&query).await?.items;
            // People are a nicety: a server that can't list them still has its films and shows.
            let people = client
                .persons(&people, PEOPLE_LIMIT)
                .await
                .map(|result| result.items)
                .inspect_err(|err| tracing::warn!("couldn't search for people: {err}"))
                .unwrap_or_default();
            Ok(Found { items, people })
        }));
        true
    }

    /// Loads *Recently added*, once, for the page while the field is empty (either layout).
    /// Returns whether a load was started or finished.
    fn load_latest(&mut self, services: &Services) -> bool {
        let mut started = false;
        if self.latest_task.is_none()
            && matches!(self.latest, Load::Loading)
            && let Some(wake) = self.wake_now()
        {
            let client = services.session.client.clone();
            let query = ItemsQuery {
                include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
                recursive: true,
                sort_by: vec![ItemSortBy::DateCreated],
                sort_order: Some(jellyfin::SortOrder::Descending),
                fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
                limit: Some(LATEST_LIMIT),
                ..Default::default()
            };
            self.latest_task = Some(Task::spawn(&wake, async move {
                client.items(&query).await.map(|result| result.items)
            }));
            started = true;
        }
        if let Some(result) = self.latest_task.as_mut().and_then(Task::poll) {
            self.latest_task = None;
            // Without them the page is the field and the recent searches.
            self.latest = Load::Loaded(result.unwrap_or_default());
            started = true;
        }
        started
    }

    /// Keeps `term` first among the recent searches.
    fn remember(&mut self, term: &str) {
        remember_term(term);
        self.recent = Config::load().recent_searches;
    }

    /// Forgets every recent search, in the config and on the page.
    fn clear_recent(&mut self) {
        let mut config = Config::load();
        config.recent_searches.clear();
        if let Err(err) = config.save() {
            tracing::warn!("failed to save config: {err:#}");
        }
        self.recent.clear();
        self.cursor.hide();
    }

    /// A new term: the old results go, the search waits for the box to be still, and the cursor
    /// goes with them (the box has the keyboard). An unchanged term is only Enter reporting a
    /// change: searching again would drop the cursor for nothing. Returns whether it changed.
    fn apply_term(&mut self, term: &str) -> bool {
        if term == self.term {
            return false;
        }
        self.term = term.to_owned();
        self.results = Load::Loading;
        // The term that request was for is gone; the box's next pause starts a new one.
        self.search = None;
        self.cursor.hide();
        self.kind = Kind::All;
        self.debounce.set(DEBOUNCE);
        true
    }

    /// Runs `term` as typed from the keyboard cursor: the search goes out at once, and the
    /// shell edit (which this path cannot rewrite) is not applied back over it.
    fn run(&mut self, term: &str) {
        self.apply_term(term.trim());
        self.debounce.set(Duration::ZERO);
        self.suppress_sync.set(true);
    }

    /// Spotlight's blocks as they are now, in order: the cursor's sections.
    fn blocks(&self) -> Vec<Block> {
        if self.term.is_empty() {
            let mut blocks = Vec::new();
            if !self.recent.is_empty() {
                blocks.push(Block::Recent);
            }
            if matches!(&self.latest, Load::Loaded(items) if !items.is_empty()) {
                blocks.push(Block::Latest);
            }
            return blocks;
        }
        let Some(found) = self.found() else {
            return Vec::new();
        };
        let mut blocks = vec![Block::Kinds];
        for kind in [Kind::Titles, Kind::Episodes, Kind::People] {
            if (self.kind == Kind::All || self.kind == kind) && kind.count(found) > 0 {
                blocks.push(Block::Results(kind));
            }
        }
        blocks
    }

    /// The cards of a kind of result, as what the page opens: its route and its item.
    fn cards_of(&self, kind: Kind) -> Vec<&BaseItemDto> {
        let Some(found) = self.found() else {
            return Vec::new();
        };
        match kind {
            Kind::Titles => found.of(&[BaseItemKind::Movie, BaseItemKind::Series]),
            Kind::Episodes => found.of(&[BaseItemKind::Episode]),
            Kind::People => found.people.iter().collect(),
            Kind::All => Vec::new(),
        }
    }

    /// How many cards of a kind fit a row at the page's width from the last frame.
    fn columns_of(&self, kind: Kind) -> usize {
        if !self.spotlight.get() {
            // A phone: posters three across; stills and faces are sideways rows.
            return match kind {
                Kind::Titles => phone_columns(self.width.get(), PHONE_POSTER_MIN_W, PHONE_GAP).0,
                _ => self.cards_of(kind).len().max(1),
            };
        }
        let scale = layout::wide_scale(self.width.get());
        let available = (self.width.get() - 2. * SPOT_PADDING).max(0.);
        let (card_w, gap) = match kind {
            Kind::People => (FACE + 20., SPOT_GAP),
            Kind::Episodes => (SPOT_STILL_W * scale, SPOT_GAP * scale),
            _ => (SPOT_POSTER_W * scale, SPOT_GAP * scale),
        };
        columns(available, card_w, gap)
    }

    /// The number of items a block has, for the cursor.
    fn section_of(&self, block: Block) -> Section {
        match block {
            Block::Kinds => Section::row(Kind::ALL.len()),
            Block::Recent => Section::row(self.recent.len() + 1),
            Block::Latest => match &self.latest {
                Load::Loaded(items) => Section::grid(items.len(), self.columns_of(Kind::Titles)),
                _ => Section::row(0),
            },
            Block::Results(kind) => self.section_of_kind(kind),
        }
    }

    /// A kind's results as a cursor section: a grid of posters on a phone, a sideways row for
    /// its stills and faces.
    fn section_of_kind(&self, kind: Kind) -> Section {
        let len = self.cards_of(kind).len();
        if !self.spotlight.get() && kind != Kind::Titles {
            return Section::row(len);
        }
        Section::grid(len, self.columns_of(kind))
    }

    /// What Enter or Down in the field does: the cursor goes to the first result (or recent
    /// search or *Recently added* card). Returns whether there was one.
    fn enter_spotlight_results(&mut self) -> bool {
        let blocks = self.blocks();
        let first = blocks.iter().position(|block| *block != Block::Kinds);
        match first {
            Some(section) if self.section_of(blocks[section]).len > 0 => {
                self.cursor.show_at(Position { section, index: 0 });
                true
            }
            _ => false,
        }
    }

    /// The element the cursor's selected control carries, for the reveal.
    fn reveal_key(&self, position: Position) -> String {
        match self.blocks().get(position.section) {
            Some(Block::Kinds) => format!("search-kind-{}", position.index),
            Some(Block::Recent) if position.index == 0 => "search-clear-recent".to_owned(),
            Some(Block::Recent) => format!("search-recent-{}", position.index - 1),
            _ => format!("search-card-{}-{}", position.section, position.index),
        }
    }
}

/// Keeps `term` first among the recent searches, in the config.
fn remember_term(term: &str) {
    let mut config = Config::load();
    config.remember_search(term);
    if let Err(err) = config.save() {
        tracing::warn!("failed to save config: {err:#}");
    }
}

impl Page for SearchPage {
    fn title(&self) -> String {
        tr!("search-title")
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, services: &mut Services, nav: &mut Vec<NavRequest>, _tx: &mut Tx) -> bool {
        browse::on_key(self, action, services, nav)
    }

    /// A new term: the old results go, the search waits for the box to be still, and the cursor
    /// goes with them (the box has the keyboard). An unchanged term is only Enter reporting a
    /// change: searching again would drop the cursor for nothing.
    fn set_search_term(&mut self, term: &str, _services: &mut Services) {
        self.apply_term(term);
    }

    fn enter_results(&mut self, _services: &mut Services) -> bool {
        // Enter in the field keeps the term among the recent ones; the shell does not tell
        // Enter and Down apart, so Down remembers too.
        if !self.term.is_empty() {
            let term = self.term.clone();
            self.remember(&term);
        }
        self.enter_spotlight_results()
    }

    /// Puts the keyboard in the page's own search field, for Ctrl/Cmd+F and the bar's Search
    /// button. This page has none of its own in Rune: the field is the shell's edit (in the
    /// bar on the desktop, in this page's phone top row on a phone), and the shell focuses it
    /// when this answers false — answering true would make the shell unfocus that very edit.
    fn focus_search_field(&mut self, _services: &mut Services) -> bool {
        false
    }

    /// The same, without the app state (see [`Page::focus_search_field`]).
    fn focus_search(&mut self) -> bool {
        false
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
            let wake = self.wake_now().unwrap_or_else(crate::task::noop_wake);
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

    /// A phone's field sits in the shell's floating top row, after Back: the shell bar's edit
    /// (its search icon inside the left end, *Clear* in its right while it has text), so typing
    /// in it sets this page's term through the shell's own notify, and Enter submits into the
    /// results through the shell's enter handling.
    fn phone_top_row(&self, s: &State, cx: &mut Cx<State>) -> Option<El> {
        if !layout::compact(s.layout_size(cx)) {
            return None;
        }
        self.spotlight.set(false);
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let edit = &s.signed_in().shell.search;
        let hint = tr!("search-field-hint");
        let trailing = if edit.text.is_empty() {
            None
        } else {
            Some(
                round_button::icon_button(
                    ICON_CLOSE,
                    &tr!("shell-clear-search"),
                    30.,
                    18.,
                    None,
                    false,
                    true,
                    None,
                    &tokens,
                    scale,
                )
                .focusable(false)
                .on_press(|st: &mut State| {
                    let edit = st.shell_search_mut();
                    edit.text.clear();
                    edit.anchor = 0;
                    edit.focus = 0;
                    edit.focused = true;
                }),
            )
        };
        Some(field::single_line(
            "search-phone-field",
            &hint,
            edit,
            |st: &mut State| {
                st.shell_search_notify();
                st.shell_search_mut()
            },
            &hint,
            crate::keyboard::Kind::Search,
            &tokens,
            scale,
            Some(round_button::glyph(ICON_SEARCH, 18. * scale, tokens.ink_muted, true)),
            trailing,
            |st: &mut State, _tx: &mut Tx| st.shell_search_enter(),
        ))
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        if self.wake.borrow().is_none() {
            *self.wake.borrow_mut() = Some(s.wake());
        }
        let size = s.layout_size(cx);
        let spotlight = !layout::compact(size);
        self.spotlight.set(spotlight);
        let (win_w, _) = cx.window_size();
        self.width.set(win_w);
        // The shell forwards only non-empty terms; a cleared field (or a term typed in the bar
        // while this page was buried) is noticed here, as the page draws, for the next poll.
        let shell_text = s.signed_in().shell.search.text.clone();
        {
            let mut seen = self.seen_shell.borrow_mut();
            if self.suppress_sync.take() {
                *seen = shell_text;
            } else if *seen != shell_text {
                *seen = shell_text.clone();
                *self.pending_term.borrow_mut() = Some(shell_text.trim().to_owned());
            }
        }

        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let animated = s.animations(cx);
        let content = if self.term.is_empty() {
            self.scroll_el(
                match spotlight {
                    true => self.spotlight_empty(s, cx),
                    false => self.phone_empty(tokens, scale, animated, s, cx),
                },
                s,
                cx,
            )
        } else {
            match &self.results {
                Load::Loading => col()
                    .key("search-loading")
                    .w_full()
                    .h_full()
                    .child(el().key("search-top-room").h(layout::bar_room(size) + FIELD_TOP))
                    .child(state::spinner(&tokens, scale, animated)),
                Load::Failed(message) => {
                    let message = message.clone();
                    let retry = self.retry.clone();
                    col()
                        .key("search-failed")
                        .w_full()
                        .h_full()
                        .child(el().key("search-top-room").h(layout::bar_room(size) + FIELD_TOP))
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
                Load::Loaded(found) if Kind::All.count(found) == 0 => col()
                    .key("search-empty")
                    .w_full()
                    .h_full()
                    .child(el().key("search-top-room").h(layout::bar_room(size) + FIELD_TOP))
                    .child(state::empty(&tr!("search-no-results"), &tokens, scale, animated)),
                Load::Loaded(_) => self.scroll_el(
                    match spotlight {
                        true => self.spotlight_results(tokens, scale, s, cx),
                        false => self.phone_results(tokens, scale, s, cx),
                    },
                    s,
                    cx,
                ),
            }
        };
        let root = el().key("search-root").w_full().h_full().child(content);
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
            self.results = Load::Loading;
            self.debounce.set(Duration::ZERO);
            changed = true;
        }
        let pending = self.pending_term.borrow_mut().take();
        if let Some(term) = pending {
            changed |= self.apply_term(&term);
        }
        if let Some(kind) = self.kind_pick.take()
            && kind != self.kind
        {
            self.kind = kind;
            self.cursor.hide();
            changed = true;
        }
        if self.clear_recent_flag.take() {
            self.clear_recent();
            changed = true;
        }
        if self.run_now.take() {
            self.debounce.set(Duration::ZERO);
            changed = true;
        }
        changed |= self.load_latest(services);
        if let Some(wake) = self.wake_now() {
            if self.debounce.fire(&wake) {
                changed |= self.search_now(services);
            }
        } else if self.debounce.is_set() {
            // No wake stashed yet (before the first view): ask again shortly.
            tx.wake_after(Duration::from_millis(16));
        }
        if let Some(result) = self.search.as_mut().and_then(|task| task.poll()) {
            self.search = None;
            self.results = match result {
                Ok(found) => Load::Loaded(found),
                Err(err) => Load::Failed(services.handle_error(&err)),
            };
            self.settle_kind();
            changed = true;
        }
        if self.cursor.take_reveal() {
            if let Some(position) = self.cursor.selected() {
                tx.scroll_into_view_in("search-scroll", self.reveal_key(position));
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

impl SearchPage {
    /// The page's scroll container, with its offset reported for the shell's hiding bar.
    fn scroll_el(&self, content: El, _s: &State, _cx: &mut Cx<State>) -> El {
        let offset = self.scroll_offset.clone();
        let max = self.scroll_max.clone();
        el().key("search-scroll")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |pos: rune::ScrollPos| {
                offset.set(pos.offset[1]);
                max.set(pos.max[1]);
            })
            .child(content)
    }

    /// Spotlight's page with the field empty: the recent searches and *Recently added* under
    /// the bar's room.
    fn spotlight_empty(&self, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let size = s.layout_size(cx);
        let blocks = self.blocks();
        let mut content = col()
            .key("search-spotlight-empty")
            .w_full()
            .gap(0.0)
            .child(el().key("search-bar-room").h(layout::bar_room(size) + FIELD_TOP));
        content = content.child(self.recent_block(&blocks, SPOT_PADDING, &tokens, scale, s, cx));
        content = content.child(self.latest_block(&blocks, s, cx));
        content.child(el().key("search-end").h(SPACE.xl + layout::page_end(size)))
    }

    /// A phone's page with the field empty: the recent searches as pills and *Recently added*
    /// while the field is empty, under the floating top row.
    fn phone_empty(&self, tokens: Tokens, scale: f32, _animated: bool, s: &State, cx: &mut Cx<State>) -> El {
        let size = s.layout_size(cx);
        let side = layout::side(size);
        let blocks = self.blocks();
        let mut content = col()
            .key("search-phone-empty")
            .w_full()
            .gap(0.0)
            .child(el().key("search-phone-room").h(layout::PHONE_TOP_H + 12.));
        content = content.child(self.recent_block(&blocks, side, &tokens, scale, s, cx));
        content = content.child(self.phone_latest(&blocks, s, cx));
        if blocks.is_empty() {
            content = content.child(state::message(&tr!("search-type-to-search"), &tokens, scale));
        }
        content.child(el().key("search-end").h(SPACE.xl + layout::page_end(size)))
    }

    /// Empty field: *Recent searches* as pills, with *Clear* at the right of their heading.
    /// The cursor's first stop in this block is *Clear*; then a recent term each.
    fn recent_block(
        &self,
        blocks: &[Block],
        padding: f32,
        tokens: &Tokens,
        scale: f32,
        _s: &State,
        _cx: &mut Cx<State>,
    ) -> El {
        let Some(section) = blocks.iter().position(|block| *block == Block::Recent) else {
            return el().key("search-recent-none");
        };
        let clear_flag = self.clear_recent_flag.clone();
        let clear_selected = self.cursor.is_selected(section, 0);
        let mut clear = el()
            .key("search-clear-recent")
            .role("button")
            .label(tr!("search-clear-recent"))
            .px(4.)
            .py(2.)
            .radius(6.)
            .focusable(false)
            .child(
                rune::text(tr!("library-clear"))
                    .font(crate::theme::text::style("sm", scale))
                    .color(tokens.brand),
            )
            .on_press(move |_st: &mut State| clear_flag.set(true));
        if clear_selected {
            clear = clear.border(2.0, tokens.brand);
        }
        let mut pills = row().key("search-recent-pills").w_full().gap(8.).flex_wrap();
        let run_cell = self.run_now.clone();
        for (index, term) in self.recent.iter().enumerate() {
            let on = self.cursor.is_selected(section, index + 1);
            let pill_run = run_cell.clone();
            let pill_term = term.clone();
            pills = pills.child(
                pill::control(term, false, false, on, tokens, scale)
                    .key(format!("search-recent-{index}"))
                    .on_press(move |st: &mut State| {
                        {
                            let edit = st.shell_search_mut();
                            edit.text = pill_term.clone();
                            let end = edit.text.len();
                            edit.anchor = end;
                            edit.focus = end;
                            edit.focused = true;
                        }
                        st.shell_search_notify();
                        pill_run.set(true);
                    }),
            );
        }
        col()
            .key("search-recent")
            .w_full()
            .gap(0.0)
            .child(
                row()
                    .key("search-recent-heading")
                    .w_full()
                    .px(padding)
                    .center_y()
                    .child(label::overline(&tr!("search-recent"), tokens, scale))
                    .child(el().key("search-recent-grow").grow(1.0))
                    .child(clear),
            )
            .child(el().key("search-recent-gap").h(8.))
            .child(el().key("search-recent-pills-pad").w_full().px(padding).child(pills))
            .child(el().key("search-recent-end").h(24.))
    }

    /// Empty field: *Recently added* as a grid of posters (Spotlight).
    fn latest_block(&self, blocks: &[Block], s: &State, cx: &mut Cx<State>) -> El {
        let Some(section) = blocks.iter().position(|block| *block == Block::Latest) else {
            return el().key("search-latest-none");
        };
        let Load::Loaded(items) = &self.latest else {
            return el().key("search-latest-none");
        };
        let tokens = s.tokens(cx);
        let scale = layout::wide_scale(self.width.get());
        let cards: Vec<&BaseItemDto> = items.iter().collect();
        let mut content = col().key("search-latest").w_full().gap(0.0);
        content = content.child(
            row()
                .key("search-latest-heading")
                .w_full()
                .px(SPOT_PADDING)
                .child(label::heading(tr!("search-recently-added"), &tokens, s.text_scale(cx))),
        );
        content = content.child(el().key("search-latest-gap").h(TITLE_GAP));
        content = content.child(self.card_rows(Kind::Titles, &cards, section, scale, &tokens, s, cx));
        content
    }

    /// `cards` of a kind as rows of cards as wide as the window holds, in cursor section
    /// `section` (Spotlight).
    #[allow(clippy::too_many_arguments)]
    fn card_rows(
        &self,
        kind: Kind,
        cards: &[&BaseItemDto],
        section: usize,
        scale: f32,
        tokens: &Tokens,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let columns = self.columns_of(kind);
        let gap = if kind == Kind::People {
            SPOT_GAP
        } else {
            SPOT_GAP * scale
        };
        let mut rows = col().key(format!("search-rows-{section}")).w_full().gap(0.0);
        for (r, chunk) in cards.chunks(columns.max(1)).enumerate() {
            let mut row_el = row()
                .key(format!("search-row-{section}-{r}"))
                .w_full()
                .px(SPOT_PADDING)
                .gap(gap);
            for (c, item) in chunk.iter().enumerate() {
                let index = r * columns + c;
                let on = self.cursor.is_selected(section, index);
                let inner = match kind {
                    Kind::People => card::person_round(&person_of(item), FACE, on, s, cx),
                    Kind::Episodes => {
                        card::landscape_scaled(item, scale * SPOT_STILL_W / LANDSCAPE_W, on, false, s, cx)
                    }
                    _ => card::poster(item, scale * SPOT_POSTER_W / POSTER_W, on, false, s, cx),
                };
                row_el = row_el.child(self.result_card(item, inner, section, index, tokens, s, cx));
            }
            rows = rows.child(row_el);
            rows = rows.child(el().key(format!("search-row-gap-{section}-{r}")).h(gap.min(CARD_GAP)));
        }
        rows
    }

    /// With a term (Spotlight): the kind pills, then a block per kind of result.
    fn spotlight_results(&self, tokens: Tokens, scale: f32, s: &State, cx: &mut Cx<State>) -> El {
        let size = s.layout_size(cx);
        let blocks = self.blocks();
        let Some(found) = self.found() else {
            return el().key("search-results-none");
        };
        let wide = layout::wide_scale(self.width.get());
        let mut content = col()
            .key("search-spotlight-results")
            .w_full()
            .gap(0.0)
            .child(el().key("search-bar-room").h(layout::bar_room(size) + FIELD_TOP));
        content = content.child(self.kind_pills_row(found, SPOT_PADDING, &tokens, scale));
        content = content.child(el().key("search-kinds-gap").h(20.));
        for (section, block) in blocks.iter().enumerate() {
            let Block::Results(kind) = block else {
                continue;
            };
            let cards = self.cards_of(*kind);
            if section > 1 {
                content = content.child(el().key(format!("search-group-gap-{section}")).h(GROUP_GAP));
            }
            let heading = match kind {
                Kind::People => tr!("search-kind-people"),
                Kind::Episodes => tr!("search-kind-episodes"),
                _ => tr!("search-kind-titles"),
            };
            content = content.child(
                row()
                    .key(format!("search-heading-{section}"))
                    .w_full()
                    .px(SPOT_PADDING)
                    .child(label::heading(heading, &tokens, scale)),
            );
            content = content.child(el().key(format!("search-heading-gap-{section}")).h(TITLE_GAP));
            content = content.child(self.card_rows(*kind, &cards, section, wide, &tokens, s, cx));
        }
        content.child(el().key("search-end").h(SPACE.xl + layout::page_end(size)))
    }

    /// Empty field: *Recently added* as posters three across, a phone's version of Spotlight's
    /// grid.
    fn phone_latest(&self, blocks: &[Block], s: &State, cx: &mut Cx<State>) -> El {
        let Some(section) = blocks.iter().position(|block| *block == Block::Latest) else {
            return el().key("search-latest-none");
        };
        let Load::Loaded(items) = &self.latest else {
            return el().key("search-latest-none");
        };
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let side = layout::side(s.layout_size(cx));
        let cards: Vec<&BaseItemDto> = items.iter().collect();
        let mut content = col().key("search-phone-latest").w_full().gap(0.0);
        content = content.child(
            row()
                .key("search-phone-latest-heading")
                .w_full()
                .px(side)
                .child(label::heading(tr!("search-recently-added"), &tokens, scale)),
        );
        content = content.child(el().key("search-phone-latest-gap").h(TITLE_GAP));
        content = content.child(self.phone_poster_grid(&cards, section, &tokens, s, cx));
        content
    }

    /// With a term (a phone): a phone's kind pills (a sideways row, the chosen one `brand`)
    /// then a heading and a block per kind of result.
    fn phone_results(&self, tokens: Tokens, scale: f32, s: &State, cx: &mut Cx<State>) -> El {
        let size = s.layout_size(cx);
        let side = layout::side(size);
        let blocks = self.blocks();
        let Some(found) = self.found() else {
            return el().key("search-results-none");
        };
        let mut content = col()
            .key("search-phone-results")
            .w_full()
            .gap(0.0)
            .child(el().key("search-phone-room").h(layout::PHONE_TOP_H + 12.));
        // The kind pills as a sideways row (the same pills as Spotlight's, in a scroll row).
        let pills: Vec<El> = Kind::ALL
            .into_iter()
            .enumerate()
            .map(|(index, kind)| self.kind_pill(kind, found, index, &tokens, scale))
            .collect();
        content = content.child(shelf::row("search_phone_kinds", 8., side, pills));
        content = content.child(el().key("search-phone-kinds-gap").h(12.));
        for (section, block) in blocks.iter().enumerate() {
            let Block::Results(kind) = block else {
                continue;
            };
            let cards = self.cards_of(*kind);
            if section > 1 {
                content = content.child(el().key(format!("search-phone-group-gap-{section}")).h(GROUP_GAP));
            }
            let heading = match kind {
                Kind::People => tr!("search-kind-people"),
                Kind::Episodes => tr!("search-kind-episodes"),
                _ => tr!("search-kind-titles"),
            };
            content = content.child(
                row()
                    .key(format!("search-phone-heading-{section}"))
                    .w_full()
                    .px(side)
                    .child(label::heading(heading, &tokens, scale)),
            );
            content = content.child(el().key(format!("search-phone-heading-gap-{section}")).h(TITLE_GAP));
            let block_el = match kind {
                Kind::People => self.phone_people(&cards, section, &tokens, s, cx),
                Kind::Episodes => self.phone_episodes(&cards, section, &tokens, s, cx),
                _ => self.phone_poster_grid(&cards, section, &tokens, s, cx),
            };
            content = content.child(block_el);
        }
        content.child(el().key("search-end").h(SPACE.xl + layout::page_end(size)))
    }

    /// `cards` as posters filling three across the phone, `section`'s rows of the cursor.
    fn phone_poster_grid(
        &self,
        cards: &[&BaseItemDto],
        section: usize,
        tokens: &Tokens,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let side = layout::side(s.layout_size(cx));
        let (columns, card_w) = phone_columns(self.width.get(), PHONE_POSTER_MIN_W, PHONE_GAP);
        let scale = card_w / POSTER_W;
        let mut rows = col().key(format!("search-phone-rows-{section}")).w_full().gap(0.0);
        for (r, chunk) in cards.chunks(columns.max(1)).enumerate() {
            let mut row_el = row()
                .key(format!("search-phone-row-{section}-{r}"))
                .w_full()
                .px(side)
                .gap(PHONE_GAP);
            for (c, item) in chunk.iter().enumerate() {
                let index = r * columns + c;
                let on = self.cursor.is_selected(section, index);
                let inner = card::poster(item, scale, on, false, s, cx);
                row_el = row_el.child(self.result_card(item, inner, section, index, tokens, s, cx));
            }
            rows = rows.child(row_el);
            rows = rows.child(el().key(format!("search-phone-row-gap-{section}-{r}")).h(PHONE_GAP));
        }
        rows
    }

    /// A phone's people: round faces 64 across, a sideways row, their names under them.
    fn phone_people(
        &self,
        cards: &[&BaseItemDto],
        section: usize,
        tokens: &Tokens,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let side = layout::side(s.layout_size(cx));
        let faces: Vec<El> = cards
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let on = self.cursor.is_selected(section, index);
                let inner = card::person_round_flush(&person_of(item), FACE, on, s, cx);
                self.result_card(item, inner, section, index, tokens, s, cx)
            })
            .collect();
        shelf::row("search_phone_people", 0., side, faces)
    }

    /// A phone's episodes: stills 220 × 124 (Home's landscape cards), a sideways row.
    fn phone_episodes(
        &self,
        cards: &[&BaseItemDto],
        section: usize,
        tokens: &Tokens,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let side = layout::side(s.layout_size(cx));
        let scale = PHONE_STILL_W / LANDSCAPE_W;
        let stills: Vec<El> = cards
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let on = self.cursor.is_selected(section, index);
                let inner = card::landscape_scaled(item, scale, on, false, s, cx);
                self.result_card(item, inner, section, index, tokens, s, cx)
            })
            .collect();
        shelf::row("search_phone_episodes", PHONE_GAP, side, stills)
    }

    /// The kind pills in a row (Spotlight): a kind with nothing in it is muted and takes no
    /// click.
    fn kind_pills_row(&self, found: &Found, padding: f32, tokens: &Tokens, scale: f32) -> El {
        let mut pills = row().key("search-kind-pills").w_full().px(padding).gap(8.);
        for (index, kind) in Kind::ALL.into_iter().enumerate() {
            pills = pills.child(self.kind_pill(kind, found, index, tokens, scale));
        }
        pills
    }

    /// One kind's pill, labelled with its count. A kind with nothing in it is muted and takes
    /// no click: choosing it would leave a blank pane under the pills.
    fn kind_pill(&self, kind: Kind, found: &Found, index: usize, tokens: &Tokens, scale: f32) -> El {
        let on = self.cursor.is_selected(0, index);
        let count = kind.count(found);
        let label = format!("{} {}", kind.name(), count);
        let mut pill_el = pill::control_with(
            &label,
            &label,
            None,
            self.kind == kind,
            false,
            on,
            pill::Options {
                disabled: count == 0,
                ..Default::default()
            },
            tokens,
            scale,
        )
        .key(format!("search-kind-{index}"));
        if count > 0 {
            let pick = self.kind_pick.clone();
            pill_el = pill_el.on_press(move |_st: &mut State| pick.set(Some(kind)));
        }
        pill_el
    }

    /// One result's card, wrapped: press opens its page (a person's for a person, remembering
    /// the term first), hover prefetches it, and a secondary press opens its menu — people
    /// have none. The wrapper carries the card's key.
    #[allow(clippy::too_many_arguments)]
    fn result_card(
        &self,
        item: &BaseItemDto,
        inner: El,
        section: usize,
        index: usize,
        tokens: &Tokens,
        _s: &State,
        _cx: &mut Cx<State>,
    ) -> El {
        let route = route_of(item);
        let hover_route = route.clone();
        let press_route = route.clone();
        let remember = self.term.clone();
        let anchor = format!("search-card-{section}-{index}");
        let mut wrap = el()
            .key(anchor.clone())
            .focusable(false)
            .on_hover(move |st: &mut State| {
                st.services_mut().prefetch.hover(hover_route.clone());
            })
            .on_press(move |st: &mut State| {
                if !remember.is_empty() {
                    remember_term(&remember);
                }
                st.nav.push(NavRequest::Push(press_route.clone()));
            })
            .child(inner);
        if item.kind != BaseItemKind::Person {
            let menu_item = item.clone();
            let menu_add = self.add_slot.clone();
            let menu_tokens = *tokens;
            wrap = wrap.on_secondary_press(move |st: &mut State, press: PointerPress, _tx: &mut Tx| {
                open_item_menu(
                    st,
                    &menu_item,
                    &anchor,
                    menu_tokens,
                    &menu_add,
                    Some((press.x, press.y)),
                );
            });
        }
        wrap
    }
}

/// What a result's card opens: its page (a person's for a person).
fn route_of(item: &BaseItemDto) -> Route {
    if item.kind == BaseItemKind::Person {
        Route::person(&item.id, &item.name, None)
    } else {
        Route::for_item(item)
    }
}

/// A person as the people cards draw them.
fn person_of(item: &BaseItemDto) -> BaseItemPerson {
    BaseItemPerson {
        id: item.id.clone(),
        name: item.name.clone(),
        role: None,
        kind: None,
        primary_image_tag: item.image_tags.get(&ImageType::Primary).cloned(),
    }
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

impl Browse for SearchPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    /// One group per kind of result, in the order they're drawn; the blocks of either layout
    /// (a phone's sideways rows are one row each).
    fn sections(&self) -> Vec<Section> {
        self.blocks().into_iter().map(|block| self.section_of(block)).collect()
    }

    fn activate(&mut self, position: Position, _services: &mut Services, nav: &mut Vec<NavRequest>) {
        let Some(block) = self.blocks().get(position.section).copied() else {
            return;
        };
        match block {
            Block::Kinds => {
                if let Some(kind) = Kind::ALL.get(position.index)
                    && self.found().is_some_and(|found| kind.count(found) > 0)
                {
                    self.kind = *kind;
                    self.cursor.hide();
                }
            }
            Block::Recent => {
                // The block's first stop is *Clear*, then a recent term each.
                match position
                    .index
                    .checked_sub(1)
                    .and_then(|index| self.recent.get(index))
                    .cloned()
                {
                    Some(term) => self.run(&term),
                    None if position.index == 0 => self.clear_recent(),
                    None => {}
                }
            }
            Block::Latest => {
                if let Load::Loaded(items) = &self.latest
                    && let Some(item) = items.get(position.index)
                {
                    nav.push(NavRequest::Push(Route::for_item(item)));
                }
            }
            Block::Results(kind) => {
                let found_item = self.cards_of(kind).get(position.index).cloned();
                if let Some(item) = found_item {
                    let route = route_of(item);
                    let term = self.term.clone();
                    self.remember(&term);
                    nav.push(NavRequest::Push(route));
                }
            }
        }
    }

    /// Up from the first row goes back to the search box: the shell focuses it when the page
    /// leaves the key unused, which it does with the cursor out of the way.
    fn at_edge(&mut self, mv: Move, _services: &mut Services, _nav: &mut Vec<NavRequest>) -> bool {
        if matches!(mv, Move::Up | Move::PrevSection) {
            self.cursor.hide();
            return false;
        }
        true
    }
}

/// Cards of `card` width that fit `available` px in a row, with `gap` between them.
fn columns(available: f32, card: f32, gap: f32) -> usize {
    (((available + gap) / (card + gap)).floor() as usize).max(1)
}

/// A phone's posters across the page's sides, and how wide each is: three across a 390-point
/// phone, filling what's left between the 16-point margins.
fn phone_columns(width: f32, narrowest: f32, gap: f32) -> (usize, f32) {
    let inner = (width - 2. * 16.).max(0.);
    let columns = (((inner + gap) / (narrowest + gap)).floor() as usize).max(1);
    let card = (inner - gap * (columns - 1) as f32) / columns as f32;
    (columns, card)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_fits_as_many_cards_as_the_width_holds() {
        assert_eq!(columns(0., 150., 16.), 1);
        assert_eq!(columns(2. * 150. + 16., 150., 16.), 2);
        assert_eq!(columns(2. * 150. + 15., 150., 16.), 1);
    }

    #[test]
    fn a_phone_fills_its_row_with_three_posters() {
        // 390 points less the 16 either side: three 110-point posters with 14 between.
        let (columns, card) = phone_columns(390., PHONE_POSTER_MIN_W, PHONE_GAP);
        assert_eq!(columns, 3);
        assert!((card - 110.).abs() < 0.5, "{card}");
    }

    #[test]
    fn the_kinds_count_what_they_hold() {
        let item = |kind| BaseItemDto {
            kind,
            ..Default::default()
        };
        let found = Found {
            items: vec![
                item(BaseItemKind::Movie),
                item(BaseItemKind::Series),
                item(BaseItemKind::Episode),
            ],
            people: vec![item(BaseItemKind::Person), item(BaseItemKind::Person)],
        };
        assert_eq!(Kind::All.count(&found), 5);
        assert_eq!(Kind::Titles.count(&found), 2);
        assert_eq!(Kind::Episodes.count(&found), 1);
        assert_eq!(Kind::People.count(&found), 2);
    }

    #[test]
    fn a_wide_window_fits_more_stills_in_a_row() {
        assert!(columns(1840., SPOT_STILL_W * 1.5, SPOT_GAP * 1.5) >= 4);
    }

    /// With a term and results, the blocks a cursor walks are the kind pills, then each kind
    /// that has anything — in the order the results_blocks draw them.
    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn the_blocks_follow_the_kinds_that_have_results() {
        let mut page = SearchPage::default();
        page.term = "x".to_owned();
        let item = |kind| BaseItemDto {
            kind,
            ..Default::default()
        };
        page.results = Load::Loaded(Found {
            items: vec![item(BaseItemKind::Movie), item(BaseItemKind::Episode)],
            people: Vec::new(),
        });
        assert_eq!(
            page.blocks(),
            vec![
                Block::Kinds,
                Block::Results(Kind::Titles),
                Block::Results(Kind::Episodes)
            ]
        );
        page.kind = Kind::Episodes;
        assert_eq!(page.blocks(), vec![Block::Kinds, Block::Results(Kind::Episodes)]);
        // A chosen kind a fresh answer has nothing of settles back to All.
        page.results = Load::Loaded(Found {
            items: vec![item(BaseItemKind::Movie)],
            people: Vec::new(),
        });
        page.settle_kind();
        assert_eq!(page.kind, Kind::All);
    }

    /// With the field empty, the blocks are the recent searches (with their *Clear* stop) and
    /// *Recently added*.
    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn the_empty_field_blocks_are_recent_then_latest() {
        let mut page = SearchPage::default();
        page.recent = vec!["one".to_owned(), "two".to_owned()];
        page.latest = Load::Loaded(vec![BaseItemDto::default()]);
        assert_eq!(page.blocks(), vec![Block::Recent, Block::Latest]);
        let sections = page.sections();
        assert_eq!(sections[0].len, 3);
        page.clear_recent_flag.set(false);
        page.recent.clear();
        page.latest = Load::Loaded(Vec::new());
        assert!(page.blocks().is_empty());
    }
}
