//! Search results for the term typed in the page's field.
//!
//! **On a desktop (Spotlight)** the page has a 640 × 52 field centred under the bar; **on a
//! phone** the field is in the floating top row, after Back, 48 tall. Both have the search icon
//! in their left end and *Clear* in their right while they have text, and take the keyboard as
//! the page opens (and whenever Ctrl/Cmd+F or the bar's Search button asks,
//! `Page::focus_search_field`). Empty, the page lists the recent searches as pills (a click runs
//! one again) and *Recently added*; with a term, a pill per kind with its count (All, Films &
//! shows, Episodes, People; the chosen one in `brand`) over the results: films and shows as
//! posters (three across on a phone), episodes as stills and people as round faces in a sideways
//! row on a phone, as grids on the desktop. Enter in the field keeps the term among the recent
//! ones (as does opening a result) and, with Down, moves into the results; Up from the first row
//! comes back. Esc leaves the page.
//!
//! The page searches the term it was given 300 ms after the last change, so a word typed at speed
//! costs one request; a spinner stands in while the search is out. Results aren't reloaded when watch
//! data changes elsewhere: they're what the user asked for at the time, and a new search is a
//! keystroke away.
//!
//! A phone's field is drawn in the shell's top row (`Page::phone_top_row`), so the page's own
//! content begins under it.

use std::time::Duration;

use egui::{Align, Id, Key, Layout, Margin, Modifiers, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ImageType, ItemField, ItemSortBy};

use crate::browse::{self, Browse, Cursor, Move, Position, Section};
use crate::config::Config;
use crate::i18n::tr;
use crate::keys::{self, Action, Scope};
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::task::{Deadline, Task};
use crate::theme::{self, text};
use crate::views::dialogs::AddToPlaylist;
use crate::views::{Page, PageCx};
use crate::widgets::menu::{self, MenuAction};
use crate::widgets::text::{CARD_GAP, LANDSCAPE_W, Load, POSTER_W};
use crate::widgets::{backdrop, card, field, label, pill, shelf, state};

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

/// Spotlight's field: 640 × 52, 26 under the bar's room.
const FIELD_W: f32 = 640.;
const FIELD_H: f32 = 52.;
const FIELD_TOP: f32 = 18.;
/// A phone's field: 48 tall, in the floating top row between Back and the row's right end.
const PHONE_FIELD_H: f32 = 48.;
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
    width: f32,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_to_playlist: Option<AddToPlaylist>,
    /// Laid out as Spotlight's page last frame (everything but a phone).
    spotlight: bool,
    /// The page's field, as typed.
    text: String,
    /// The field takes the keyboard on the next frame: as the page opens, and when asked.
    want_focus: bool,
    /// The kind pill chosen.
    kind: Kind,
    /// The recent searches, newest first, from the config.
    recent: Vec<String>,
    /// *Recently added*, for the page while the field is empty.
    latest: Load<Vec<BaseItemDto>>,
    latest_task: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
}

impl Default for SearchPage {
    fn default() -> Self {
        Self {
            term: String::new(),
            debounce: Deadline::default(),
            search: None,
            results: Load::Loading,
            cursor: Cursor::default(),
            width: 0.,
            add_to_playlist: None,
            spotlight: true,
            text: String::new(),
            want_focus: true,
            kind: Kind::All,
            recent: Config::load().recent_searches,
            latest: Load::Loading,
            latest_task: None,
        }
    }
}

/// Spotlight's field: its own id, so the shell and the tests can tell where the keyboard is.
pub(crate) fn field_id() -> Id {
    Id::unique("search_page_field")
}

impl SearchPage {
    fn found(&self) -> Option<&Found> {
        match &self.results {
            Load::Loaded(found) => Some(found),
            _ => None,
        }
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
    /// [`DEBOUNCE`].
    fn search_now(&mut self, cx: &mut PageCx) {
        if self.term.is_empty() {
            return;
        }
        let client = cx.services.session.client.clone();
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
        self.search = Some(Task::spawn(cx.ctx, async move {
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
    }

    /// Keeps `term` first among the recent searches. `Config::update_store` merges into the
    /// latest settings (so a store queued elsewhere isn't overwritten) and writes off the
    /// thread, so a submit doesn't block the view.
    fn remember(&mut self, term: &str) {
        let config = Config::update_store(|config| config.remember_search(term));
        self.recent = config.recent_searches;
    }

    /// Forgets every recent search, in the config and on the page. `Config::update_store`
    /// merges into the latest settings and writes off the thread, so this never blocks the view.
    fn clear_recent(&mut self, cx: &mut PageCx) {
        Config::update_store(|config| config.recent_searches.clear());
        self.recent.clear();
        self.cursor.hide();
        cx.ctx.request_repaint();
    }

    /// Runs `term` as typed: the field shows it, the search goes out at once.
    fn run(&mut self, term: &str, cx: &mut PageCx) {
        self.text = term.to_owned();
        self.set_search_term(term.trim(), cx);
        self.debounce.set(Duration::ZERO);
        cx.ctx.request_repaint();
        self.want_focus = true;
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
        if !self.spotlight {
            // A phone: posters three across; stills and faces are sideways rows.
            return match kind {
                Kind::Titles => phone_columns(self.width, PHONE_POSTER_MIN_W, PHONE_GAP).0,
                _ => self.cards_of(kind).len().max(1),
            };
        }
        let scale = layout::wide_scale(self.width);
        let available = (self.width - 2. * SPOT_PADDING).max(0.);
        let (card, gap) = match kind {
            Kind::People => (FACE + 20., SPOT_GAP),
            Kind::Episodes => (SPOT_STILL_W * scale, SPOT_GAP * scale),
            _ => (SPOT_POSTER_W * scale, SPOT_GAP * scale),
        };
        columns(available, card, gap)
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
        if !self.spotlight && kind != Kind::Titles {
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
}

impl Page for SearchPage {
    fn title(&self) -> String {
        tr!("search-title")
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        browse::on_key(self, action, cx)
    }

    /// A new term: the old results go, the search waits for the box to be still, and the cursor
    /// goes with them (the box has the keyboard). An unchanged term is only Enter reporting a
    /// change: searching again would drop the cursor for nothing.
    fn set_search_term(&mut self, term: &str, cx: &mut PageCx) {
        if term == self.term {
            return;
        }
        self.term = term.to_owned();
        // The field shows what was typed (the shell's own request could have another term).
        if self.text.trim() != term {
            self.text = term.to_owned();
        }
        self.results = Load::Loading;
        // The term that request was for is gone; the box's next pause starts a new one.
        self.search = None;
        self.cursor.hide();
        self.kind = Kind::All;
        self.debounce.set(DEBOUNCE);
        // The deadline is only checked in `show`, so ask for the frame that fires it.
        cx.ctx.request_repaint_after(DEBOUNCE);
    }

    fn enter_results(&mut self, _cx: &mut PageCx) -> bool {
        self.enter_spotlight_results()
    }

    /// Puts the keyboard in the page's field: Ctrl/Cmd+F and the bar's Search on either layout.
    fn focus_search_field(&mut self, ctx: &egui::Context) -> bool {
        self.want_focus = true;
        ctx.request_repaint();
        true
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    /// A phone's field sits in the shell's floating top row, after Back.
    fn phone_top_row(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) -> bool {
        if !layout::compact(ui.ctx()) {
            return false;
        }
        self.phone_field(ui, cx);
        true
    }

    fn show(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        let spotlight = !layout::compact(ui.ctx());
        self.spotlight = spotlight;
        self.load_latest(cx);
        if self.debounce.fire(cx.ctx) {
            self.search_now(cx);
        }
        if let Some(result) = self.search.as_mut().and_then(Task::poll) {
            self.search = None;
            self.results = match result {
                Ok(found) => Load::Loaded(found),
                Err(err) => Load::Failed(cx.services.handle_error(&err)),
            };
            self.settle_kind();
        }
        self.width = ui.available_width();
        browse::hide_on_click(&mut self.cursor, ui);

        if self.spotlight {
            self.show_spotlight(ui, cx);
        } else {
            self.show_phone(ui, cx);
        }

        if let Some(dialog) = &mut self.add_to_playlist
            && !dialog.show(cx)
        {
            self.add_to_playlist = None;
        }
    }
}

impl SearchPage {
    /// A phone's field, in the floating top row after Back: 48 tall across the row's rest, the
    /// search icon inside it and *Clear* while it has text. Its keys are read before it draws,
    /// as Spotlight's are: Esc leaves the page, Enter and Down move into the results, and Tab
    /// stays in the field.
    fn phone_field(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let ctx = ui.ctx().clone();
        let id = field_id();
        let focused = ctx.memory(|memory| memory.has_focus(id));
        if focused {
            if keys::take_exact(&ctx, Modifiers::NONE, Key::Escape) {
                cx.nav.push(NavRequest::Back);
            }
            keys::take_exact(&ctx, Modifiers::NONE, Key::Tab);
            keys::take_exact(&ctx, Modifiers::SHIFT, Key::Tab);
            let enter = keys::take_exact(&ctx, Modifiers::NONE, Key::Enter);
            let down = keys::take_exact(&ctx, Modifiers::NONE, Key::ArrowDown);
            if enter && !self.term.is_empty() {
                let term = self.term.clone();
                self.remember(&term);
            }
            if (enter || down) && self.enter_results(cx) {
                ctx.memory_mut(|memory| memory.surrender_focus(id));
            }
        }
        let top = ui.cursor().top() + (layout::PHONE_TOP_H - PHONE_FIELD_H) / 2.;
        let rect = Rect::from_min_size(pos2(ui.cursor().left(), top), vec2(ui.available_width(), PHONE_FIELD_H));
        ui.allocate_rect(rect, Sense::hover());
        let hint = tr!("search-field-hint");
        let field::Searched { response, cleared } =
            field::search(ui, id, rect, &mut self.text, &hint, &field::SEARCH_PHONE);
        if cleared {
            self.text.clear();
            self.want_focus = true;
        }
        if std::mem::take(&mut self.want_focus) {
            response.request_focus();
            self.cursor.hide();
        }
        if response.changed() || cleared {
            let term = self.text.trim().to_owned();
            self.set_search_term(&term, cx);
        }
    }

    /// Loads *Recently added*, once, for the page while the field is empty (either layout).
    fn load_latest(&mut self, cx: &mut PageCx) {
        if self.latest_task.is_none() && matches!(self.latest, Load::Loading) {
            let client = cx.services.session.client.clone();
            let query = ItemsQuery {
                include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
                recursive: true,
                sort_by: vec![ItemSortBy::DateCreated],
                sort_order: Some(jellyfin::SortOrder::Descending),
                fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
                limit: Some(LATEST_LIMIT),
                ..Default::default()
            };
            self.latest_task = Some(Task::spawn(cx.ctx, async move {
                client.items(&query).await.map(|result| result.items)
            }));
        }
        if let Some(result) = self.latest_task.as_mut().and_then(Task::poll) {
            self.latest_task = None;
            // Without them the page is the field and the recent searches.
            self.latest = Load::Loaded(result.unwrap_or_default());
        }
    }

    /// Spotlight's page: the field, then what the term has found (or the recent searches and
    /// *Recently added* while it's empty).
    fn show_spotlight(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        // Spotlight's bar floats over the page, and the field stays under it: the room is the
        // page's, above the field.
        ui.add_space(layout::bar_room(ui.ctx()) + FIELD_TOP);
        let field = self.field(ui, cx);
        ui.add_space(26.);

        let blocks = self.blocks();
        let moved = self.cursor.take_reveal();
        let selected = self.cursor.selected();
        let mut asked = Asked::default();
        let scale = layout::wide_scale(ui.available_width());
        let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
            if self.term.is_empty() {
                self.recent_block(ui, field, &blocks, selected, &mut asked);
                self.latest_block(ui, &blocks, scale, moved, selected, &mut asked, cx);
            } else {
                match &self.results {
                    Load::Loading => state::spinner(ui),
                    Load::Failed(message) => {
                        if state::error(ui, message.clone()) {
                            self.results = Load::Loading;
                            self.search_now(cx);
                        }
                    }
                    Load::Loaded(found) if Kind::All.count(found) == 0 => state::empty(ui, tr!("search-no-results")),
                    Load::Loaded(_) => self.results_blocks(ui, &blocks, scale, moved, selected, &mut asked, cx),
                }
            }
            ui.add_space(theme::SPACE.xl + layout::page_end(ui.ctx()));
        });
        backdrop::scroll_edge(ui, &area);
        self.carry_asked(asked, cx);
    }

    /// A phone's page under the field: the recent searches as pills and *Recently added* while
    /// the field is empty, otherwise the kind pills and their results, laid out for one column.
    fn show_phone(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        // The top row floats over the page, and the field is in it: the page starts under it,
        // with the room the picked design keeps above the pills.
        ui.add_space(layout::PHONE_TOP_H + 12.);
        let blocks = self.blocks();
        let moved = self.cursor.take_reveal();
        let selected = self.cursor.selected();
        let mut asked = Asked::default();
        let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
            if self.term.is_empty() {
                self.phone_recent(ui, &blocks, selected, &mut asked);
                self.phone_latest(ui, &blocks, moved, selected, &mut asked, cx);
                if blocks.is_empty() {
                    state::message(ui, tr!("search-type-to-search"));
                }
            } else {
                match &self.results {
                    Load::Loading => state::spinner(ui),
                    Load::Failed(message) => {
                        if state::error(ui, message.clone()) {
                            self.results = Load::Loading;
                            self.search_now(cx);
                        }
                    }
                    Load::Loaded(found) if Kind::All.count(found) == 0 => state::empty(ui, tr!("search-no-results")),
                    Load::Loaded(_) => self.phone_results(ui, &blocks, moved, selected, &mut asked, cx),
                }
            }
            ui.add_space(theme::SPACE.xl + layout::page_end(ui.ctx()));
        });
        backdrop::scroll_edge(ui, &area);
        self.carry_asked(asked, cx);
    }

    /// Carries out what a phone's or Spotlight's page asked for this frame.
    fn carry_asked(&mut self, asked: Asked, cx: &mut PageCx) {
        if let Some(term) = asked.run {
            self.run(&term, cx);
        }
        if asked.clear_recent {
            self.clear_recent(cx);
        }
        if let Some(kind) = asked.kind {
            self.kind = kind;
            self.cursor.hide();
        }
        if let Some(route) = asked.open {
            if !self.term.is_empty() {
                let term = self.term.clone();
                self.remember(&term);
            }
            cx.nav.push(NavRequest::Push(route));
        }
        if let Some((action, item)) = asked.menu
            && let Some(MenuAction::AddToPlaylist) = cx.services.carry_out(action, &item)
        {
            self.add_to_playlist = Some(AddToPlaylist::new(cx, &item));
        }
    }

    /// The field: the 640 × 52 pill centred under the bar, with the search icon inside its left end
    /// and *Clear* inside its right while it has text. Returns its rectangle.
    fn field(&mut self, ui: &mut Ui, cx: &mut PageCx) -> Rect {
        let ctx = ui.ctx().clone();
        let id = field_id();
        let focused = ctx.memory(|memory| memory.has_focus(id));
        // The field's keys, read before it draws so its `TextEdit` doesn't also take them: Esc
        // leaves the page, Enter and Down move into the results, and Tab stays.
        if focused {
            if keys::take_exact(&ctx, Modifiers::NONE, Key::Escape) {
                cx.nav.push(NavRequest::Back);
            }
            keys::take_exact(&ctx, Modifiers::NONE, Key::Tab);
            keys::take_exact(&ctx, Modifiers::SHIFT, Key::Tab);
            let enter = keys::take_exact(&ctx, Modifiers::NONE, Key::Enter);
            let down = keys::take_exact(&ctx, Modifiers::NONE, Key::ArrowDown);
            if enter && !self.term.is_empty() {
                let term = self.term.clone();
                self.remember(&term);
            }
            if (enter || down) && self.enter_spotlight_results() {
                ctx.memory_mut(|memory| memory.surrender_focus(id));
            }
        }

        let width = FIELD_W.min(ui.available_width() - 2. * SPOT_PADDING).max(120.);
        let rect = Rect::from_center_size(
            pos2(ui.max_rect().center().x, ui.cursor().top() + FIELD_H / 2.),
            vec2(width, FIELD_H),
        );
        ui.allocate_rect(rect, Sense::hover());
        let hint = tr!("search-field-hint");
        let field::Searched { response, cleared } =
            field::search(ui, id, rect, &mut self.text, &hint, &field::SEARCH_PAGE);
        if cleared {
            self.text.clear();
            self.want_focus = true;
        }
        if std::mem::take(&mut self.want_focus) {
            response.request_focus();
            // A frame with the cursor on a card has it off the page now.
            self.cursor.hide();
        }
        if response.changed() || cleared {
            let term = self.text.trim().to_owned();
            self.set_search_term(&term, cx);
        }
        rect
    }

    /// Empty field: *Recent searches* as pills under the field's left edge, with *Clear* at its
    /// right.
    fn recent_block(&self, ui: &mut Ui, field: Rect, blocks: &[Block], selected: Option<Position>, asked: &mut Asked) {
        let Some(section) = blocks.iter().position(|block| *block == Block::Recent) else {
            return;
        };
        let at = pos2(field.left(), ui.cursor().top());
        ui.scope_builder(
            UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(field.width(), 400.))),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(label::overline(ui, &tr!("search-recent")));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let tokens = theme::tokens_of(ui);
                        let clear = ui
                            .add(
                                egui::Label::new(
                                    egui::RichText::new(tr!("library-clear"))
                                        .font(text::font(ui, "sm"))
                                        .color(tokens.brand),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        clear.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, tr!("search-clear-recent"))
                        });
                        // The cursor's first stop in this block: *Clear*.
                        if selected == Some(Position { section, index: 0 }) {
                            crate::widgets::focus::ring(
                                ui,
                                clear.rect.expand(4.),
                                6.,
                                crate::widgets::focus::Place::Outside,
                            );
                        }
                        asked.clear_recent |= clear.clicked();
                    });
                });
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    for (index, term) in self.recent.iter().enumerate() {
                        let on = selected
                            == Some(Position {
                                section,
                                index: index + 1,
                            });
                        if pill::control(ui, term, false, false, on).clicked() {
                            asked.run = Some(term.clone());
                        }
                    }
                });
            },
        );
        ui.add_space(24.);
    }

    /// Empty field: *Recently added* as a grid of posters.
    #[allow(clippy::too_many_arguments)]
    fn latest_block(
        &self,
        ui: &mut Ui,
        blocks: &[Block],
        scale: f32,
        moved: bool,
        selected: Option<Position>,
        asked: &mut Asked,
        cx: &mut PageCx,
    ) {
        let Some(section) = blocks.iter().position(|block| *block == Block::Latest) else {
            return;
        };
        let Load::Loaded(items) = &self.latest else {
            return;
        };
        let cards: Vec<&BaseItemDto> = items.iter().collect();
        ui.horizontal(|ui| {
            ui.add_space(SPOT_PADDING);
            ui.label(label::heading(ui, tr!("search-recently-added")));
        });
        ui.add_space(TITLE_GAP);
        let top = ui.cursor().top();
        self.card_rows(ui, Kind::Titles, &cards, section, scale, moved, selected, asked, cx);
        if moved && selected.is_some_and(|position| position.section == section) {
            crate::layout::reveal(ui, Rect::from_min_max(pos2(0., top), ui.cursor().min), None);
        }
    }

    /// `cards` of a kind as rows of cards as wide as the window holds, in cursor section `section`.
    #[allow(clippy::too_many_arguments)]
    fn card_rows(
        &self,
        ui: &mut Ui,
        kind: Kind,
        cards: &[&BaseItemDto],
        section: usize,
        scale: f32,
        moved: bool,
        selected: Option<Position>,
        asked: &mut Asked,
        cx: &mut PageCx,
    ) {
        let columns = self.columns_of(kind);
        let gap = if kind == Kind::People {
            SPOT_GAP
        } else {
            SPOT_GAP * scale
        };
        for (row, chunk) in cards.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(SPOT_PADDING);
                ui.spacing_mut().item_spacing.x = gap;
                for (column, item) in chunk.iter().enumerate() {
                    let on = selected
                        == Some(Position {
                            section,
                            index: row * columns + column,
                        });
                    let response = match kind {
                        Kind::People => card::person_round(ui, &mut cx.services.images, &person_of(item), FACE, on),
                        Kind::Episodes => card::landscape_scaled(
                            ui,
                            &mut cx.services.images,
                            item,
                            scale * SPOT_STILL_W / LANDSCAPE_W,
                            on,
                        ),
                        _ => {
                            card::poster_scaled(ui, &mut cx.services.images, item, scale * SPOT_POSTER_W / POSTER_W, on)
                        }
                    };
                    if on && moved {
                        response.scroll_to_me(None);
                    }
                    asked.card(
                        &response,
                        item,
                        &cx.services.engine.downloads,
                        &mut cx.services.prefetch,
                    );
                }
            });
            ui.add_space(gap.min(CARD_GAP));
        }
    }

    /// With a term: the kind pills, then a block per kind of result.
    #[allow(clippy::too_many_arguments)]
    fn results_blocks(
        &self,
        ui: &mut Ui,
        blocks: &[Block],
        scale: f32,
        moved: bool,
        selected: Option<Position>,
        asked: &mut Asked,
        cx: &mut PageCx,
    ) {
        let Some(found) = self.found() else {
            return;
        };
        ui.horizontal(|ui| {
            ui.add_space(SPOT_PADDING);
            ui.spacing_mut().item_spacing.x = 8.;
            for (index, kind) in Kind::ALL.into_iter().enumerate() {
                let on = selected == Some(Position { section: 0, index });
                let count = kind.count(found);
                let label = format!("{} {}", kind.name(), count);
                // A kind with nothing in it is muted and takes no click: choosing it would
                // leave a blank pane under the pills.
                let options = pill::Options {
                    disabled: count == 0,
                    ..Default::default()
                };
                let response = pill::control_with(ui, &label, &label, None, self.kind == kind, false, on, options);
                if response.clicked() && count > 0 {
                    asked.kind = Some(kind);
                }
            }
        });
        ui.add_space(20.);
        for (section, block) in blocks.iter().enumerate() {
            let Block::Results(kind) = block else {
                continue;
            };
            let cards = self.cards_of(*kind);
            if section > 1 {
                ui.add_space(GROUP_GAP);
            }
            ui.horizontal(|ui| {
                ui.add_space(SPOT_PADDING);
                ui.label(label::heading(
                    ui,
                    match kind {
                        Kind::People => tr!("search-kind-people"),
                        Kind::Episodes => tr!("search-kind-episodes"),
                        _ => tr!("search-kind-titles"),
                    },
                ));
            });
            ui.add_space(TITLE_GAP);
            self.card_rows(ui, *kind, &cards, section, scale, moved, selected, asked, cx);
        }
    }
    /// Empty field: the recent searches as pills, *Clear* at the right of their heading, wrapped
    /// across the page's 16-point sides.
    fn phone_recent(&self, ui: &mut Ui, blocks: &[Block], selected: Option<Position>, asked: &mut Asked) {
        let Some(section) = blocks.iter().position(|block| *block == Block::Recent) else {
            return;
        };
        let side = layout::side(ui.ctx());
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(side as i8, 0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(label::overline(ui, &tr!("search-recent")));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let tokens = theme::tokens_of(ui);
                        let clear = ui
                            .add(
                                egui::Label::new(
                                    egui::RichText::new(tr!("library-clear"))
                                        .font(text::font(ui, "sm"))
                                        .color(tokens.brand),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        clear.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, tr!("search-clear-recent"))
                        });
                        // The cursor's first stop in this block: *Clear*.
                        if selected == Some(Position { section, index: 0 }) {
                            crate::widgets::focus::ring(
                                ui,
                                clear.rect.expand(4.),
                                6.,
                                crate::widgets::focus::Place::Outside,
                            );
                        }
                        asked.clear_recent |= clear.clicked();
                    });
                });
                ui.add_space(8.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    for (index, term) in self.recent.iter().enumerate() {
                        let on = selected
                            == Some(Position {
                                section,
                                index: index + 1,
                            });
                        if pill::control(ui, term, false, false, on).clicked() {
                            asked.run = Some(term.clone());
                        }
                    }
                });
            });
        ui.add_space(24.);
    }

    /// Empty field: *Recently added* as posters three across, a phone's version of Spotlight's
    /// grid.
    #[allow(clippy::too_many_arguments)]
    fn phone_latest(
        &self,
        ui: &mut Ui,
        blocks: &[Block],
        moved: bool,
        selected: Option<Position>,
        asked: &mut Asked,
        cx: &mut PageCx,
    ) {
        let Some(section) = blocks.iter().position(|block| *block == Block::Latest) else {
            return;
        };
        let Load::Loaded(items) = &self.latest else {
            return;
        };
        let cards: Vec<&BaseItemDto> = items.iter().collect();
        phone_heading(ui, tr!("search-recently-added"));
        let top = ui.cursor().min;
        self.phone_poster_grid(ui, &cards, section, moved, selected, asked, cx);
        if moved && selected.is_some_and(|position| position.section == section) {
            layout::reveal(ui, Rect::from_min_max(top, ui.cursor().min), None);
        }
    }

    /// With a term: a phone's kind pills (a sideways row, the chosen one `brand`) then a heading
    /// and a block per kind of result.
    #[allow(clippy::too_many_arguments)]
    fn phone_results(
        &self,
        ui: &mut Ui,
        blocks: &[Block],
        moved: bool,
        selected: Option<Position>,
        asked: &mut Asked,
        cx: &mut PageCx,
    ) {
        let Some(found) = self.found() else {
            return;
        };
        let side = layout::side(ui.ctx());
        shelf::row(ui, "search_phone_kinds", 8., side, |ui| {
            for (index, kind) in Kind::ALL.into_iter().enumerate() {
                let on = selected == Some(Position { section: 0, index });
                let count = kind.count(found);
                let label = format!("{} {}", kind.name(), count);
                // A kind with nothing in it is muted and takes no click: choosing it would
                // leave a blank pane under the pills.
                let options = pill::Options {
                    disabled: count == 0,
                    ..Default::default()
                };
                let response = pill::control_with(ui, &label, &label, None, self.kind == kind, false, on, options);
                if response.clicked() && count > 0 {
                    asked.kind = Some(kind);
                }
            }
        });
        ui.add_space(12.);
        for (section, block) in blocks.iter().enumerate() {
            let Block::Results(kind) = block else {
                continue;
            };
            let cards = self.cards_of(*kind);
            if section > 1 {
                ui.add_space(GROUP_GAP);
            }
            phone_heading(
                ui,
                match kind {
                    Kind::People => tr!("search-kind-people"),
                    Kind::Episodes => tr!("search-kind-episodes"),
                    _ => tr!("search-kind-titles"),
                },
            );
            let top = ui.cursor().min;
            match kind {
                Kind::People => phone_people(ui, &cards, section, moved, selected, asked, cx),
                Kind::Episodes => phone_episodes(ui, &cards, section, moved, selected, asked, cx),
                _ => self.phone_poster_grid(ui, &cards, section, moved, selected, asked, cx),
            }
            if moved && selected.is_some_and(|position| position.section == section) {
                layout::reveal(ui, Rect::from_min_max(top, ui.cursor().min), None);
            }
        }
    }

    /// `cards` as posters filling three across the phone, `section`'s rows of the cursor.
    #[allow(clippy::too_many_arguments)]
    fn phone_poster_grid(
        &self,
        ui: &mut Ui,
        cards: &[&BaseItemDto],
        section: usize,
        moved: bool,
        selected: Option<Position>,
        asked: &mut Asked,
        cx: &mut PageCx,
    ) {
        let side = layout::side(ui.ctx());
        let (columns, card) = phone_columns(self.width, PHONE_POSTER_MIN_W, PHONE_GAP);
        let scale = card / POSTER_W;
        for (row, chunk) in cards.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.spacing_mut().item_spacing.x = PHONE_GAP;
                for (column, item) in chunk.iter().enumerate() {
                    let on = selected
                        == Some(Position {
                            section,
                            index: row * columns + column,
                        });
                    let response = card::poster_scaled(ui, &mut cx.services.images, item, scale, on);
                    if on && moved {
                        response.scroll_to_me(None);
                    }
                    asked.card(
                        &response,
                        item,
                        &cx.services.engine.downloads,
                        &mut cx.services.prefetch,
                    );
                }
            });
            ui.add_space(PHONE_GAP);
        }
    }
}

/// A phone's group heading, at the page's 16.
fn phone_heading(ui: &mut Ui, title: String) {
    ui.horizontal(|ui| {
        ui.add_space(layout::side(ui.ctx()));
        ui.label(label::heading(ui, title));
    });
    ui.add_space(TITLE_GAP);
}

/// A phone's people: round faces 64 across, a sideways row, their names under them.
#[allow(clippy::too_many_arguments)]
fn phone_people(
    ui: &mut Ui,
    cards: &[&BaseItemDto],
    section: usize,
    moved: bool,
    selected: Option<Position>,
    asked: &mut Asked,
    cx: &mut PageCx,
) {
    shelf::row(ui, "search_phone_people", 0., layout::side(ui.ctx()), |ui| {
        for (index, item) in cards.iter().enumerate() {
            let on = selected == Some(Position { section, index });
            let response = card::person_round_flush(ui, &mut cx.services.images, &person_of(item), FACE, on);
            if on && moved {
                response.scroll_to_me(None);
            }
            asked.card(
                &response,
                item,
                &cx.services.engine.downloads,
                &mut cx.services.prefetch,
            );
        }
    });
}

/// A phone's episodes: stills 220 × 124 (Home's landscape cards), a sideways row.
#[allow(clippy::too_many_arguments)]
fn phone_episodes(
    ui: &mut Ui,
    cards: &[&BaseItemDto],
    section: usize,
    moved: bool,
    selected: Option<Position>,
    asked: &mut Asked,
    cx: &mut PageCx,
) {
    let scale = PHONE_STILL_W / LANDSCAPE_W;
    shelf::row(ui, "search_phone_episodes", PHONE_GAP, layout::side(ui.ctx()), |ui| {
        for (index, item) in cards.iter().enumerate() {
            let on = selected == Some(Position { section, index });
            let response = card::landscape_scaled(ui, &mut cx.services.images, item, scale, on);
            if on && moved {
                response.scroll_to_me(None);
            }
            asked.card(
                &response,
                item,
                &cx.services.engine.downloads,
                &mut cx.services.prefetch,
            );
        }
    });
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

impl Browse for SearchPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    /// One group per kind of result, in the order they're drawn; the blocks of either layout
    /// (a phone's sideways rows are one row each).
    fn sections(&self) -> Vec<Section> {
        self.blocks().into_iter().map(|block| self.section_of(block)).collect()
    }

    fn activate(&mut self, position: Position, cx: &mut PageCx) {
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
                    Some(term) => self.run(&term, cx),
                    None if position.index == 0 => self.clear_recent(cx),
                    None => {}
                }
            }
            Block::Latest => {
                if let Load::Loaded(items) = &self.latest
                    && let Some(item) = items.get(position.index)
                {
                    cx.nav.push(NavRequest::Push(Route::for_item(item)));
                }
            }
            Block::Results(kind) => {
                let route = self.cards_of(kind).get(position.index).map(|item| {
                    if item.kind == BaseItemKind::Person {
                        Route::person(&item.id, &item.name, None)
                    } else {
                        Route::for_item(item)
                    }
                });
                if let Some(route) = route {
                    let term = self.term.clone();
                    self.remember(&term);
                    cx.nav.push(NavRequest::Push(route));
                }
            }
        }
    }

    /// Up from the first row goes back to the search box: the shell focuses it when the page
    /// leaves the key unused, which it does with the cursor out of the way.
    fn at_edge(&mut self, mv: Move, _cx: &mut PageCx) -> bool {
        if matches!(mv, Move::Up | Move::PrevSection) {
            self.cursor.hide();
            return false;
        }
        true
    }
}

/// What a card asked for this frame, carried out once the page is drawn.
#[derive(Default)]
struct Asked {
    open: Option<Route>,
    menu: Option<(MenuAction, BaseItemDto)>,
    /// Spotlight: a recent search to run again, a kind pill, *Clear* over the recent searches.
    run: Option<String>,
    kind: Option<Kind>,
    clear_recent: bool,
}

impl Asked {
    /// What a result's card asked: its page (a person's for a person), its menu.
    fn card(
        &mut self,
        response: &egui::Response,
        item: &BaseItemDto,
        downloads: &crate::downloads::Downloads,
        prefetch: &mut crate::views::item::prefetch::Prefetch,
    ) {
        let route = if item.kind == BaseItemKind::Person {
            Route::person(&item.id, &item.name, None)
        } else {
            Route::for_item(item)
        };
        if response.hovered() {
            prefetch.hover(route.clone());
        }
        if response.clicked() {
            self.open = Some(route);
        }
        if item.kind != BaseItemKind::Person
            && let Some(action) = menu::item_menu(response, item, downloads)
        {
            self.menu = Some((action, item.clone()));
        }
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
}
