//! The Search page: its field, the results by kind and the discovery page under an empty field.
//!
//! The field takes the keyboard when the page opens, searches the trimmed term 300 ms after the
//! last change, and Enter or Down moves into the results while Up from the top returns to it.
//! Empty, it lists the recent searches (which can be run again or cleared) and *Recently added*.

use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, ItemField, ItemSortBy};
use jellyfin::{ItemsQuery, SortOrder};
use rune::{Align, Cursor, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::config::Config;
use tabbyfin_core::layout::{SPOTLIGHT_BAR_H, wide_scale};
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::{Frame, Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{
    Button, LANDSCAPE_W, POSTER_W, SIDE, Shape, empty, icons, input, item_card, phrase, picture, pill, place_key,
    place_of, search_box, spinner,
};

/// How long the box has to be still before the search goes out.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// How many results to ask for, all kinds together, and how many people.
const LIMIT: u32 = 60;
const PEOPLE_LIMIT: u32 = 24;
/// How many items *Recently added* shows.
const LATEST_LIMIT: u32 = 24;
/// Spotlight's field: 640 x 52, 18 under the bar's room.
const FIELD_W: f32 = 640.;
const FIELD_TOP: f32 = 18.;
/// Spotlight's cards at a 1000-point window (they grow with the window).
const SPOT_POSTER_W: f32 = 112.;
const SPOT_STILL_W: f32 = 214.;
const SPOT_GAP: f32 = 20.;
const FACE: f32 = 64.;
const FIELD_KEY: &str = "search-field";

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

/// The Search page: its field, the results by kind and the discovery page under an empty field.
pub struct SearchPage {
    /// What the results are for, or will be: the box's term, trimmed.
    term: String,
    /// Due 300 ms after the last change to the box; the search starts when it fires.
    debounce_due: Option<f64>,
    /// The search in flight. Replacing it cancels the request, so an older term's results can
    /// never land on a newer one's.
    search: Option<Task<jellyfin::Result<Found>>>,
    results: Load<Found>,
    /// The page's width from the last frame, for the groups' column counts.
    width: std::cell::Cell<f32>,
    /// The page's field, as typed.
    field: TextEdit,
    /// The field takes the keyboard as the page opens, and when asked again.
    want_focus: bool,
    /// The kind pill chosen.
    kind: Kind,
    /// The recent searches, newest first, from the config.
    recent: Vec<String>,
    /// *Recently added*, for the page while the field is empty.
    latest: Load<Vec<BaseItemDto>>,
    latest_task: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
}

impl SearchPage {
    /// Opens the page with the *Recently added* request already started.
    pub fn new(requests: &Requests) -> Self {
        let mut page = Self {
            term: String::new(),
            debounce_due: None,
            search: None,
            results: Load::Loading,
            width: std::cell::Cell::new(0.),
            field: TextEdit::default(),
            want_focus: true,
            kind: Kind::All,
            recent: Config::load().recent_searches,
            latest: Load::Loading,
            latest_task: None,
        };
        page.start_latest(requests);
        page
    }

    /// Puts the keyboard in the page's field.
    pub(super) fn focus(&mut self, tx: &mut Tx) {
        self.want_focus = true;
        tx.focus_when_shown(FIELD_KEY, true);
    }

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
        }
    }

    fn start_latest(&mut self, requests: &Requests) {
        let client = requests.client.clone();
        let query = ItemsQuery {
            include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
            recursive: true,
            sort_by: vec![ItemSortBy::DateCreated],
            sort_order: Some(SortOrder::Descending),
            fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
            limit: Some(LATEST_LIMIT),
            ..Default::default()
        };
        self.latest = Load::Loading;
        self.latest_task = Some(requests.spawn(async move { client.items(&query).await.map(|result| result.items) }));
    }

    /// Starts the search for the page's term, now that the box has been still for [`DEBOUNCE`].
    fn start_search(&mut self, requests: &Requests) {
        if self.term.is_empty() {
            return;
        }
        let client = requests.client.clone();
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
        self.search = Some(requests.spawn(async move {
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

    /// A new term: the old results go, the search waits for the box to be still, and the chosen
    /// kind goes back to *All*. An unchanged term keeps what's shown.
    fn text_changed(&mut self, tx: &mut Tx) {
        let term = self.field.text.trim().to_owned();
        if term == self.term {
            return;
        }
        self.term = term;
        self.results = Load::Loading;
        self.search = None;
        self.kind = Kind::All;
        self.debounce_due = Some(tx.clock() + DEBOUNCE.as_secs_f64());
        tx.wake_after(DEBOUNCE);
    }

    /// Forgets every recent search, in the config and on the page.
    fn clear_recent(&mut self, tx: &mut Tx) {
        Config::update_store(|config| config.recent_searches.clear());
        self.recent.clear();
        tx.focus_when_shown(FIELD_KEY, true);
    }

    /// Runs `term` as typed: the field shows it, the search goes out at once.
    fn run(&mut self, term: &str, tx: &mut Tx) {
        self.field = TextEdit::new(term);
        self.term = term.trim().to_owned();
        self.results = Load::Loading;
        self.search = None;
        self.kind = Kind::All;
        self.debounce_due = Some(tx.clock());
        self.want_focus = true;
        tx.wake_after(Duration::ZERO);
        tx.focus_when_shown(FIELD_KEY, true);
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

    /// The cards of a kind of result.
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
        let scale = wide_scale(self.width.get());
        let available = (self.width.get() - 2. * SIDE).max(0.);
        let (card, gap) = match kind {
            Kind::People => (FACE + 20., SPOT_GAP),
            Kind::Episodes => (SPOT_STILL_W * scale, SPOT_GAP * scale),
            Kind::Titles | Kind::All => (SPOT_POSTER_W * scale, SPOT_GAP * scale),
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
            Block::Results(kind) => Section::grid(self.cards_of(kind).len(), self.columns_of(kind)),
        }
    }

    /// What Enter or Down in the field does: the first result (or recent search or *Recently
    /// added* card). Returns its key, when there is one.
    fn enter_results(&self) -> Option<String> {
        let blocks = self.blocks();
        let first = blocks.iter().position(|block| *block != Block::Kinds)?;
        (self.section_of(blocks[first]).len > 0).then(|| {
            place_key(Position {
                section: first,
                index: 0,
            })
        })
    }
}

/// Remembers `term` first among the recent searches, in the config and on any search page kept
/// on the stack.
fn remember_term(state: &mut State, term: &str) {
    let recent = Config::update_store(|config| config.remember_search(term)).recent_searches;
    if let Some(browser) = state.browser_mut() {
        browser.update_page::<SearchPage>(|page| page.recent = recent.clone());
    }
}

impl Page for SearchPage {
    fn loading(&self) -> bool {
        self.search.is_some() || self.latest_task.is_some() || self.debounce_due.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        self.search = None;
        self.debounce_due = None;
        if self.term.is_empty() {
            if self.latest_task.is_none() && matches!(self.latest, Load::Loading) {
                self.start_latest(requests);
            }
        } else {
            self.results = Load::Loading;
            self.start_search(requests);
        }
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        if self.want_focus {
            self.want_focus = false;
            work.tx.focus_when_shown(FIELD_KEY, true);
            changed = true;
        }
        if let Some(result) = self.search.as_mut().and_then(Task::poll) {
            self.search = None;
            changed = true;
            self.results = match result {
                Ok(found) => Load::Loaded(found),
                Err(error) => Load::Failed(work.failed(error)),
            };
            self.settle_kind();
        }
        if let Some(result) = self.latest_task.as_mut().and_then(Task::poll) {
            self.latest_task = None;
            changed = true;
            // Without them the page is the field and the recent searches.
            self.latest = Load::Loaded(result.unwrap_or_default());
        }
        if let Some(due) = self.debounce_due {
            if work.clock >= due {
                self.debounce_due = None;
                if !self.term.is_empty() && self.search.is_none() {
                    self.start_search(work.requests);
                    changed = true;
                }
            } else {
                work.tx
                    .wake_after(Duration::from_secs_f64((due - work.clock).max(0.001)));
            }
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        self.blocks().into_iter().map(|block| self.section_of(block)).collect()
    }

    fn frame(&self) -> Frame {
        Frame::Fixed
    }

    fn on_key(&mut self, event: &KeyEvent, work: &mut Work) -> bool {
        let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
        if !plain || event.key != Key::Up {
            return false;
        }
        let Some(at) = work.tx.focused().and_then(place_of) else {
            return false;
        };
        let sections = self.sections();
        let top_row = sections
            .first()
            .is_some_and(|first| at.section == 0 && at.index < first.columns);
        if top_row {
            self.want_focus = true;
            work.tx.focus_when_shown(FIELD_KEY, true);
            return true;
        }
        false
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        let look = scene.look;
        let width = scene.width;
        self.width.set(width);
        let field_w = FIELD_W.min((width - 2. * SIDE).max(120.));
        let edit = input(look, FIELD_KEY, &self.field, tr!("search-field-hint"))
            .on_edit_opt(|state: &mut State| {
                let (page, _, _) = state.page_mut::<SearchPage>()?;
                Some(&mut page.field)
            })
            .on_input_change(|state: &mut State, tx: &mut Tx| {
                if let Some((page, _, _)) = state.page_mut::<SearchPage>() {
                    page.text_changed(tx);
                }
            })
            .on_input_key(|state: &mut State, event: &KeyEvent, tx: &mut Tx| {
                let plain = !(event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo);
                match event.key {
                    Key::Escape if plain => {
                        state.back(tx);
                        true
                    }
                    Key::Tab => true,
                    Key::Enter if plain => {
                        let term = state
                            .page_mut::<SearchPage>()
                            .map(|(page, _, _)| page.term.clone())
                            .unwrap_or_default();
                        if !term.is_empty() {
                            remember_term(state, &term);
                        }
                        if let Some(key) = state
                            .page_mut::<SearchPage>()
                            .and_then(|(page, _, _)| page.enter_results())
                        {
                            tx.scroll_into_view(key.clone());
                            tx.focus_when_shown(key, true);
                        }
                        true
                    }
                    Key::Down if plain => {
                        if let Some(key) = state
                            .page_mut::<SearchPage>()
                            .and_then(|(page, _, _)| page.enter_results())
                        {
                            tx.scroll_into_view(key.clone());
                            tx.focus_when_shown(key, true);
                        }
                        true
                    }
                    _ => false,
                }
            });
        let field = search_box(
            look,
            FIELD_KEY,
            edit,
            !self.field.text.is_empty(),
            |state: &mut State, tx: &mut Tx| {
                if let Some((page, _, _)) = state.page_mut::<SearchPage>() {
                    page.field.clear();
                    page.text_changed(tx);
                    page.focus(tx);
                }
            },
        );
        let top = col()
            .w_full()
            .pt(SPOTLIGHT_BAR_H + FIELD_TOP)
            .pb(26.)
            .items_center()
            .child(el().w(field_w).child(field));

        let content = if self.term.is_empty() {
            self.empty_content(scene, field_w)
        } else {
            match &self.results {
                Load::Loading => el()
                    .key("search-loading")
                    .w_full()
                    .h(320.)
                    .center()
                    .child(spinner(look.brand, 32.)),
                Load::Failed(error) => failure(look, 320., error),
                Load::Loaded(found) if Kind::All.count(found) == 0 => el().w_full().h(360.).child(empty(
                    look,
                    "search-no-results",
                    &icons::SEARCH,
                    tr!("search-no-results"),
                )),
                Load::Loaded(_) => self.results_content(scene),
            }
        };
        col().w_full().h_full().shrink_by(0.).child(top).child(
            col()
                .key("search-scroll")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default())
                .child(content),
        )
    }
}

impl SearchPage {
    fn empty_content(&self, scene: Scene, field_w: f32) -> El {
        let look = scene.look;
        let blocks = self.blocks();
        let mut body = col().w_full().pb(32.).gap(0.);
        if blocks.is_empty() {
            body = body.child(el().w_full().h(300.).child(empty(
                look,
                "search-type-to-search",
                &icons::SEARCH,
                tr!("search-type-to-search"),
            )));
            return body;
        }
        let field_left = ((scene.width - field_w) / 2.).max(SIDE);
        for (section, block) in blocks.iter().enumerate() {
            match block {
                Block::Recent => {
                    body = body.child(self.recent_block(scene, section, field_left));
                }
                Block::Latest => {
                    body = body.child(self.latest_block(scene, section));
                }
                _ => {}
            }
        }
        body
    }

    fn recent_block(&self, scene: Scene, section: usize, left: f32) -> El {
        let look = scene.look;
        let clear = Button::text(place_key(Position { section, index: 0 }), tr!("library-clear"))
            .build(look)
            .label(tr!("search-clear-recent"))
            .on_press(|state: &mut State, tx: &mut Tx| {
                if let Some((page, _, _)) = state.page_mut::<SearchPage>() {
                    page.clear_recent(tx);
                }
            });
        let pills = self.recent.iter().enumerate().map(|(index, term)| {
            let run = term.clone();
            pill(
                look,
                place_key(Position {
                    section,
                    index: index + 1,
                }),
                term.clone(),
                false,
            )
            .on_press(move |state: &mut State, tx: &mut Tx| {
                if let Some((page, _, _)) = state.page_mut::<SearchPage>() {
                    page.run(&run, tx);
                }
            })
        });
        col()
            .w_full()
            .pl(left)
            .pr(left)
            .pb(24.)
            .gap(8.)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(phrase(
                        look,
                        theme::XS,
                        look.ink_muted,
                        tr!("search-recent").to_uppercase(),
                    ))
                    .child(clear),
            )
            .child(row().w_full().flex_wrap().gap(8.).children(pills))
    }

    fn latest_block(&self, scene: Scene, section: usize) -> El {
        let look = scene.look;
        let Load::Loaded(items) = &self.latest else {
            return el();
        };
        let cards: Vec<&BaseItemDto> = items.iter().collect();
        col()
            .w_full()
            .pb(24.)
            .gap(0.)
            .child(
                row().w_full().px(SIDE).child(
                    text(tr!("search-recently-added"))
                        .font(look.text(theme::XL))
                        .color(look.ink),
                ),
            )
            .child(el().h(12.))
            .child(self.card_grid(scene, Kind::Titles, &cards, section, None))
    }

    fn results_content(&self, scene: Scene) -> El {
        let look = scene.look;
        let Some(found) = self.found() else {
            return el();
        };
        let blocks = self.blocks();
        let pills = Kind::ALL.iter().enumerate().map(|(index, &kind)| {
            let count = kind.count(found);
            let chosen = self.kind == kind;
            self.kind_pill(scene, 0, index, kind, count, chosen)
        });
        let mut body = col()
            .w_full()
            .pb(32.)
            .gap(0.)
            .child(row().w_full().px(SIDE).gap(8.).items_center().children(pills))
            .child(el().h(20.));
        for (section, block) in blocks.iter().enumerate() {
            let Block::Results(kind) = block else {
                continue;
            };
            let cards = self.cards_of(*kind);
            if section > 1 {
                body = body.child(el().h(24.));
            }
            body = body
                .child(
                    row().w_full().px(SIDE).child(
                        text(kind.name())
                            .key(format!("search-group-{}", result_key(*kind)))
                            .font(look.text(theme::XL))
                            .color(look.ink),
                    ),
                )
                .child(el().h(12.))
                .child(self.card_grid(scene, *kind, &cards, section, Some(self.term.clone())));
        }
        body
    }

    fn kind_pill(&self, scene: Scene, section: usize, index: usize, kind: Kind, count: usize, chosen: bool) -> El {
        let look = scene.look;
        let label = format!("{} {}", kind.name(), count);
        let disabled = count == 0;
        let key = place_key(Position { section, index });
        let fill = if chosen { look.brand } else { look.inset };
        let border = if chosen { look.brand } else { look.surface_border };
        let ink = if chosen { look.brand_foreground } else { look.ink };
        let mut button = row()
            .key(key)
            .h(36.)
            .px(14.)
            .gap(6.)
            .shrink_by(0.)
            .center()
            .radius(18.)
            .fill(fill)
            .border(1., border)
            .role("button")
            .label(label.clone())
            .a11y_selected(chosen)
            .checked(chosen)
            .cursor(if disabled { Cursor::Default } else { Cursor::Pointer })
            .child(phrase(look, theme::SM, ink, label).nowrap());
        if chosen {
            button = button
                .focus_ring(2., 2., look.brand)
                .focusable(true)
                .press_on_return()
                .on_press(move |state: &mut State, _: &mut Tx| {
                    if let Some((page, _, _)) = state.page_mut::<SearchPage>() {
                        page.kind = kind;
                        page.want_focus = false;
                    }
                });
        } else if disabled {
            button = button.opacity(0.45).aria_disabled(true);
        } else {
            button = button
                .hover_fill(look.inset_hover)
                .focus_ring(2., 2., look.brand)
                .focusable(true)
                .press_on_return()
                .on_press(move |state: &mut State, _: &mut Tx| {
                    if let Some((page, _, _)) = state.page_mut::<SearchPage>() {
                        page.kind = kind;
                        page.want_focus = false;
                    }
                });
        }
        button
    }

    /// `cards` as rows of cards as wide as the window holds, in cursor section `section`.
    fn card_grid(
        &self,
        scene: Scene,
        kind: Kind,
        cards: &[&BaseItemDto],
        section: usize,
        remember: Option<String>,
    ) -> El {
        let scale = wide_scale(scene.width);
        let columns = self.columns_of(kind);
        let (gap, card_scale) = match kind {
            Kind::People => (SPOT_GAP, 1.),
            Kind::Episodes => (SPOT_GAP * scale, SPOT_STILL_W * scale / LANDSCAPE_W),
            Kind::Titles | Kind::All => (SPOT_GAP * scale, SPOT_POSTER_W * scale / POSTER_W),
        };
        let rows = cards.chunks(columns.max(1)).enumerate().map(|(row_index, chunk)| {
            let cells = chunk.iter().enumerate().map(|(column, item)| {
                let at = Position {
                    section,
                    index: row_index * columns + column,
                };
                self.result_card(scene, kind, item, at, card_scale, remember.as_deref())
            });
            row().w_full().px(SIDE).gap(gap).items_start().children(cells)
        });
        col().w_full().gap(gap.min(18.)).children(rows)
    }

    fn result_card(
        &self,
        scene: Scene,
        kind: Kind,
        item: &BaseItemDto,
        at: Position,
        card_scale: f32,
        remember: Option<&str>,
    ) -> El {
        if kind == Kind::People {
            return person_card(scene, item, at, remember.map(str::to_owned));
        }
        let shape = if kind == Kind::Episodes {
            Shape::Landscape
        } else {
            Shape::Poster
        };
        let card = item_card(scene, item, shape, card_scale, at);
        match remember {
            Some(term) if !term.is_empty() => {
                let term = term.to_owned();
                card.chain_on_press(move |state: &mut State, _: &mut Tx| remember_term(state, &term))
            }
            _ => card,
        }
    }
}

/// A person in a search's people grid: their face or initials, and their name under it.
fn person_card(scene: Scene, item: &BaseItemDto, at: Position, remember: Option<String>) -> El {
    let look = scene.look;
    let request = item.image(ImageType::Primary);
    let photo = if request.is_some() {
        picture(scene, request.as_ref(), FACE, FACE, FACE / 2.)
    } else {
        let initials: String = item
            .name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect();
        el().size(FACE, FACE)
            .center()
            .radius(FACE / 2.)
            .fill(theme::avatar(&item.name))
            .child(text(initials).font(look.text(theme::XL)).color(theme::avatar_ink()))
    }
    .focus_ring(2., 2., look.brand);
    let opened = item.clone();
    col()
        .key(place_key(at))
        .w(FACE + 20.)
        .shrink_by(0.)
        .gap(4.)
        .items_center()
        .hover_group()
        .role("button")
        .label(item.name.clone())
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .on_press(move |state: &mut State, tx: &mut Tx| {
            if let Some(term) = &remember
                && !term.is_empty()
            {
                remember_term(state, term);
            }
            state.open_item(&opened, tx);
        })
        .child(photo)
        .child(
            text(item.name.clone())
                .font(look.text(theme::SM))
                .color(look.ink)
                .truncate()
                .w(FACE + 20.)
                .align(Align::Center),
        )
}

fn result_key(kind: Kind) -> &'static str {
    match kind {
        Kind::All => "all",
        Kind::Titles => "titles",
        Kind::Episodes => "episodes",
        Kind::People => "people",
    }
}

/// Cards of `card` width that fit `available` px in a row, with `gap` between them.
fn columns(available: f32, card: f32, gap: f32) -> usize {
    (((available + gap) / (card + gap)).floor() as usize).max(1)
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
