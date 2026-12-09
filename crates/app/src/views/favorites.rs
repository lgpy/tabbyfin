//! Favorites: what the user marked as theirs, the desktop bar's last tab.
//!
//! The title at 34 and "6 films · 4 shows" under it, then a shelf per kind (*Films* as posters,
//! *Shows* as backdrop cards, *Episodes* as stills), each with *See all*, which opens that kind's
//! favorites as a grid (`Route::FavoritesOf`, the library page with a favorites source). A kind
//! with nothing marked has no shelf; with nothing at all the page says so. On a phone the shelves
//! are the same, one column of sideways rows at the page's 16-point sides: posters 112 wide,
//! shows and episodes 220 × 124, 12 apart.
//!
//! It's built like Home (`views/home.rs`): a `Task` polled in `poll`, the loader's palette for
//! what it waits for and what it shows when there's nothing, and the browse cursor over its
//! shelves, one section each. The cards grow with the window (`layout::wide_scale`), so a wide
//! window isn't a few cards and a lot of nothing.
//!
//! Differences from the egui version: a card's context menu is the same item menu the library
//! builds (see `item_menu_entries` below), hung from the card on a secondary press and carried
//! out by the services, with *Add to playlist…* opening the page's dialog (see the field). The
//! cursor's reveal scrolls the selected card (or its shelf, for *See all*) into view from `poll`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery};
use rune::{Cx, El, PointerPress, ScrollSpec, Tx, col, el};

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
use crate::theme::{SPACE, Tokens};
use crate::views::Page;
use crate::views::dialogs::{AddToPlaylist, AddToPlaylistSlot};
use crate::widgets::menu::MenuAction;
use crate::widgets::popup::{Entry, MenuOptions, Opened};
use crate::widgets::shelf::{self, SeeAll};
use crate::widgets::state;
use crate::widgets::text::{LANDSCAPE_W, Load, POSTER_W};
use crate::widgets::{card, label};

/// How many of each kind a shelf asks for.
const LIMIT: u32 = 24;
const FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];
/// The page's words and shelves start at x 40, and a shelf's cards sit 4 under its title.
const PADDING: f32 = 40.;
const TITLE_GAP: f32 = 4.;
/// Between a shelf and the next one's title.
const SHELF_GAP: f32 = 14.;
/// Posters are 112 wide, 21 apart; the backdrops and stills 214 × 120, 18 apart (at 1000 points).
const POSTER_SHELF_W: f32 = 112.;
const POSTER_GAP: f32 = 21.;
const LANDSCAPE_SHELF_W: f32 = 214.;
const LANDSCAPE_GAP: f32 = 18.;
/// A phone's shelves: posters 112 wide, shows and episodes 220 × 124, 12 apart, 12 under a title.
const PHONE_POSTER_GAP: f32 = 12.;
const PHONE_LANDSCAPE_W: f32 = 220.;
const PHONE_LANDSCAPE_GAP: f32 = 12.;
const PHONE_TITLE_GAP: f32 = 12.;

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

/// The kinds the page has a shelf for, in order.
const KINDS: [BaseItemKind; 3] = [BaseItemKind::Movie, BaseItemKind::Series, BaseItemKind::Episode];

/// A shelf's title, and the title of its *See all* grid.
pub fn kind_title(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-films"),
        BaseItemKind::Series => tr!("favorites-shows"),
        _ => tr!("favorites-episodes"),
    }
}

/// What one kind's favorites are: the first few for its shelf, and how many there are in all.
#[derive(Default)]
struct OfKind {
    items: Vec<BaseItemDto>,
    total: u32,
}

/// What the page loads.
struct Favorites {
    /// In [`KINDS`]' order.
    kinds: [OfKind; 3],
}

impl Favorites {
    /// The shelves to draw: the kinds that have favorites.
    fn shelves(&self) -> Vec<(BaseItemKind, &OfKind)> {
        KINDS
            .into_iter()
            .zip(&self.kinds)
            .filter(|(_, of_kind)| !of_kind.items.is_empty())
            .collect()
    }

    /// "6 films · 4 shows": the count of each kind there is.
    fn summary(&self) -> String {
        let counts = [
            tr!("item-film-count", count = self.kinds[0].total),
            tr!("favorites-count-shows", count = self.kinds[1].total),
            tr!("item-episode-count", count = self.kinds[2].total),
        ];
        counts
            .into_iter()
            .zip(&self.kinds)
            .filter(|(_, of_kind)| of_kind.total > 0)
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

async fn load(client: Client) -> jellyfin::Result<Favorites> {
    let ask = |kind: BaseItemKind| {
        let client = client.clone();
        async move {
            let query = ItemsQuery {
                include_item_types: vec![kind],
                recursive: true,
                filters: vec![ItemFilter::IsFavorite],
                sort_by: vec![ItemSortBy::SortName],
                fields: FIELDS.to_vec(),
                limit: Some(LIMIT),
                ..Default::default()
            };
            client.items(&query).await.map(|result| OfKind {
                items: result.items,
                total: result.total_record_count,
            })
        }
    };
    let (films, shows, episodes) = tokio::try_join!(ask(KINDS[0]), ask(KINDS[1]), ask(KINDS[2]))?;
    Ok(Favorites {
        kinds: [films, shows, episodes],
    })
}

pub struct FavoritesPage {
    data: Load<Favorites>,
    loading: Option<Task<jellyfin::Result<Favorites>>>,
    /// The `services.user_data` the data was loaded at.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// *Add to playlist…* from a card's menu, while it's open.
    add_slot: AddToPlaylistSlot,
    /// *Retry* was pressed on the failed state; the next poll reloads (shared with its handler).
    retry: Rc<Cell<bool>>,
    /// The wake the load task needs, stashed from the first view (poll gets no State).
    wake: RefCell<Option<Wake>>,
    /// The scroll container's last reported offset and maximum, for the shell's hiding bar.
    scroll_offset: Rc<Cell<f32>>,
    scroll_max: Rc<Cell<f32>>,
    prev_scroll: Cell<PageScroll>,
}

impl Default for FavoritesPage {
    fn default() -> Self {
        Self {
            data: Load::Loading,
            loading: None,
            loaded_at: None,
            cursor: Cursor::default(),
            add_slot: std::sync::Arc::new(std::sync::Mutex::new(None)),
            retry: Rc::new(Cell::new(false)),
            wake: RefCell::new(None),
            scroll_offset: Rc::new(Cell::new(0.)),
            scroll_max: Rc::new(Cell::new(0.)),
            prev_scroll: Cell::new(PageScroll::default()),
        }
    }
}

impl FavoritesPage {
    /// Fetches everything again. What's on screen stays up until it arrives; a load still
    /// running is replaced, which cancels it. Returns whether a load started (it cannot until a
    /// view has stashed the wake).
    fn reload(&mut self, services: &Services) -> bool {
        let Some(wake) = self.wake.borrow().clone() else {
            return false;
        };
        self.loaded_at = Some(services.user_data);
        let client = services.session.client.clone();
        self.loading = Some(Task::spawn(&wake, load(client)));
        true
    }

    /// The element the cursor's selected card (or shelf) carries, for the reveal.
    fn reveal_key(&self, position: Position) -> Option<String> {
        let Load::Loaded(favorites) = &self.data else {
            return None;
        };
        let shelves = favorites.shelves();
        let (kind, _) = shelves.get(position.section)?;
        Some(match position.index {
            // *See all* has no key of its own in the shelf widget; its shelf does.
            0 => kind.as_str().unwrap_or_default().to_owned(),
            index => card_key(position.section, index - 1),
        })
    }
}

/// A card's unique key in the page, for the cursor's reveal and its menu's anchor.
fn card_key(section: usize, index: usize) -> String {
    format!("favorites-card-{section}-{index}")
}

impl Page for FavoritesPage {
    fn title(&self) -> String {
        tr!("home-favorites")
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
        let content = match &self.data {
            Load::Loading => col()
                .key("favorites-loading")
                .w_full()
                .h_full()
                .child(el().key("favorites-top-room").h(layout::bar_room(size) + 16.))
                .child(state::spinner(&tokens, scale, animated)),
            Load::Failed(message) => {
                let message = message.clone();
                let retry = self.retry.clone();
                col()
                    .key("favorites-failed")
                    .w_full()
                    .h_full()
                    .child(el().key("favorites-top-room").h(layout::bar_room(size) + 16.))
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
            Load::Loaded(favorites) if favorites.shelves().is_empty() => col()
                .key("favorites-empty-page")
                .w_full()
                .h_full()
                .child(el().key("favorites-top-room").h(layout::bar_room(size) + 16.))
                .child(state::empty(&tr!("favorites-empty"), &tokens, scale, animated)),
            Load::Loaded(favorites) => self.show_shelves(favorites, s, cx),
        };
        let root = el().key("favorites-root").w_full().h_full().child(content);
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
            self.data = match result {
                Ok(favorites) => Load::Loaded(favorites),
                Err(err) => Load::Failed(services.handle_error(&err)),
            };
            changed = true;
        }
        if self.cursor.take_reveal() {
            if let Some(key) = self.cursor.selected().and_then(|position| self.reveal_key(position)) {
                tx.scroll_into_view_in("favorites-scroll", key);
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

impl FavoritesPage {
    /// The page's title, its count and its shelves, in its scroll container.
    fn show_shelves(&self, favorites: &Favorites, s: &State, cx: &mut Cx<State>) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let size = s.layout_size(cx);
        let compact = layout::compact(size);
        let (win_w, _) = cx.window_size();
        let side = if compact { layout::side(size) } else { PADDING };
        let wide = layout::wide_scale(win_w);

        let mut content = col()
            .key("favorites-content")
            .w_full()
            .gap(0.0)
            .child(
                el().key("favorites-bar-room")
                    .h(layout::bar_room(size) + if compact { 8. } else { 16. }),
            )
            .child(
                rune::row().key("favorites-heading").w_full().px(side).child(
                    col()
                        .key("favorites-heading-words")
                        .gap(3.)
                        .child(label::page_title(tr!("home-favorites"), &tokens))
                        .child(label::muted(favorites.summary(), &tokens, scale)),
                ),
            )
            .child(el().key("favorites-heading-gap").h(20.));

        for (section, (kind, of_kind)) in favorites.shelves().into_iter().enumerate() {
            if section > 0 {
                content = content.child(el().key(format!("favorites-shelf-gap-{section}")).h(SHELF_GAP));
            }
            let poster = kind == BaseItemKind::Movie;
            let (card_w, gap, title_gap) = match (compact, poster) {
                (true, true) => (POSTER_SHELF_W, PHONE_POSTER_GAP, PHONE_TITLE_GAP),
                (true, false) => (PHONE_LANDSCAPE_W, PHONE_LANDSCAPE_GAP, PHONE_TITLE_GAP),
                (false, true) => (POSTER_SHELF_W, POSTER_GAP, TITLE_GAP),
                (false, false) => (LANDSCAPE_SHELF_W, LANDSCAPE_GAP, TITLE_GAP),
            };
            let card_scale = wide * card_w / if poster { POSTER_W } else { LANDSCAPE_W };
            let cards: Vec<El> = of_kind
                .items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    card_el(
                        item,
                        poster,
                        card_scale,
                        self.cursor.is_selected(section, index + 1),
                        section,
                        index,
                        &self.add_slot,
                        s,
                        cx,
                    )
                })
                .collect();
            // Whether the row overflows its shelf (the page arrows' cue), from its card widths.
            let shown_w = (if poster { POSTER_W } else { LANDSCAPE_W }) * card_scale;
            let n = of_kind.items.len() as f32;
            let content_w = if of_kind.items.is_empty() {
                0.
            } else {
                2. * side + n * shown_w + (n - 1.).max(0.) * gap * wide
            };
            let arrows = content_w > win_w + 0.5;
            let see_all =
                SeeAll::new(tr!("favorites-see-all"), see_all_name(kind)).selected(self.cursor.is_selected(section, 0));
            let on_see_all = move |st: &mut State| {
                st.nav.push(NavRequest::Push(Route::FavoritesOf(kind)));
            };
            content = content.child(shelf::shelf_see_all(
                kind.as_str().unwrap_or_default(),
                &kind_title(kind),
                see_all,
                on_see_all,
                gap * wide,
                title_gap,
                side,
                arrows,
                cards,
                s,
                cx,
            ));
        }
        content = content.child(el().key("favorites-end").h(SPACE.xl + layout::page_end(size)));

        let offset = self.scroll_offset.clone();
        let max = self.scroll_max.clone();
        el().key("favorites-scroll")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .on_scroll_offset(move |pos: rune::ScrollPos| {
                offset.set(pos.offset[1]);
                max.set(pos.max[1]);
            })
            .child(content)
    }
}

/// One shelf's card, wrapped: press opens the item, hover prefetches its page, and a secondary
/// press opens its context menu hung from the card. The wrapper carries the card's key.
#[allow(clippy::too_many_arguments)]
fn card_el(
    item: &BaseItemDto,
    poster: bool,
    card_scale: f32,
    selected: bool,
    section: usize,
    index: usize,
    add_slot: &AddToPlaylistSlot,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let inner = if poster {
        card::poster(item, card_scale, selected, false, s, cx)
    } else {
        card::landscape_scaled(item, card_scale, selected, false, s, cx)
    };
    let route = Route::for_item(item);
    let hover_route = route.clone();
    let press_route = route.clone();
    let anchor = card_key(section, index);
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

/// What *See all* is called to AccessKit: which kind it lists.
fn see_all_name(kind: BaseItemKind) -> String {
    match kind {
        BaseItemKind::Movie => tr!("favorites-see-all-films"),
        BaseItemKind::Series => tr!("favorites-see-all-shows"),
        _ => tr!("favorites-see-all-episodes"),
    }
}

impl Browse for FavoritesPage {
    fn cursor(&mut self) -> &mut Cursor {
        &mut self.cursor
    }

    /// One row per shelf: its *See all*, then its cards.
    fn sections(&self) -> Vec<Section> {
        match &self.data {
            Load::Loaded(favorites) => favorites
                .shelves()
                .iter()
                .map(|(_, of_kind)| Section::row(of_kind.items.len() + 1))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn activate(&mut self, position: Position, _services: &mut Services, nav: &mut Vec<NavRequest>) {
        if let Load::Loaded(favorites) = &self.data
            && let Some((kind, of_kind)) = favorites.shelves().get(position.section)
        {
            if position.index == 0 {
                nav.push(NavRequest::Push(Route::FavoritesOf(*kind)));
                return;
            }
            if let Some(item) = of_kind.items.get(position.index - 1) {
                nav.push(NavRequest::Push(Route::for_item(item)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, BaseItemKind};

    use super::{Favorites, FavoritesPage, OfKind, kind_title};
    use crate::browse::Browse;

    fn item(kind: BaseItemKind) -> BaseItemDto {
        BaseItemDto {
            kind,
            ..Default::default()
        }
    }

    fn favorites(films: usize, shows: usize, episodes: usize) -> Favorites {
        let of = |kind: BaseItemKind, n: usize| OfKind {
            items: (0..n).map(|_| item(kind)).collect(),
            total: n as u32,
        };
        Favorites {
            kinds: [
                of(BaseItemKind::Movie, films),
                of(BaseItemKind::Series, shows),
                of(BaseItemKind::Episode, episodes),
            ],
        }
    }

    /// Kinds with nothing marked have no shelf, and the cursor skips them: a shelf is *See
    /// all* plus its cards.
    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn an_empty_kind_has_no_shelf() {
        let loaded = favorites(2, 0, 1);
        let shelves = loaded.shelves();
        assert_eq!(shelves.len(), 2);
        assert_eq!(shelves[0].0, BaseItemKind::Movie);
        assert_eq!(shelves[1].0, BaseItemKind::Episode);

        let mut page = FavoritesPage::default();
        page.data = crate::widgets::text::Load::Loaded(loaded);
        let sections = page.sections();
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].len, 3);
        assert_eq!(sections[1].len, 2);
    }

    #[test]
    fn the_summary_counts_only_kinds_with_favorites() {
        let summary = favorites(6, 0, 2).summary();
        assert!(
            summary.contains('6') && summary.contains('2') && summary.contains(" · "),
            "{summary}"
        );
        assert!(!summary.contains("shows") && !summary.contains("Shows"), "{summary}");
        assert!(favorites(0, 0, 0).summary().is_empty());
    }

    #[test]
    fn the_titles_name_their_kind() {
        assert!(!kind_title(BaseItemKind::Movie).is_empty());
        assert!(!kind_title(BaseItemKind::Series).is_empty());
        assert!(!kind_title(BaseItemKind::Episode).is_empty());
    }
}
