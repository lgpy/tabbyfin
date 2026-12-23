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
//! the library by person, newest first, a page of the shelf at a time.

use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use std::collections::HashSet;
use std::sync::Arc;

use egui::{Align2, CornerRadius, Galley, Label, Rect, Response, RichText, Sense, Ui, pos2, vec2};
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::keys::{Action, Scope};
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::task::Task;
use crate::theme::{self, text};
use crate::views::dialogs::AddToPlaylist;
use crate::views::{Page, PageCx};
use crate::widgets::text::{Load, POSTER_H, POSTER_W};
use crate::widgets::{avatar, backdrop, button, card, focus, hero, image, menu, shelf, state, surface};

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
const PHONE_PORTRAIT: egui::Vec2 = vec2(110., 165.);
const PHONE_PORTRAIT_RISE: f32 = 110.;
const PHONE_WORDS_GAP: f32 = 16.;
/// The name's top, down from the portrait's.
const PHONE_NAME_TOP: f32 = 64.;
const PHONE_NAME_SIZE: f32 = 26.;
/// The works' posters, 10 apart so three fill the page's width.
const PHONE_POSTER_GAP: f32 = 10.;

struct PersonData {
    person: BaseItemDto,
    works: Vec<BaseItemDto>,
    /// How many works the person has altogether: the shelf mounts [`WORKS_LIMIT`] at a time and
    /// its *Show more* tile asks for the next page, so the heading never claims the shelf holds
    /// them all.
    works_total: usize,
    /// The film or show the page was opened from, which heads a phone's page.
    from: Option<BaseItemDto>,
}

impl PersonData {
    /// Whether the server has more works than the shelf has loaded: its *Show more* tile shows,
    /// and the heading counts what's shown against the total.
    fn has_more(&self) -> bool {
        self.works.len() < self.works_total
    }
}

/// How many of the person's works a page of the shelf mounts: every card of a page mounts
/// eagerly, so a person with hundreds of credits arrives a page at a time.
const WORKS_LIMIT: u32 = 24;

/// One page of the works shelf: its items, and how many works the person has altogether.
type WorksPage = (Vec<BaseItemDto>, u32);

/// A page of the person's works, newest first, from `start`: the page's first and the *Show
/// more* tile's next.
fn works_query(id: &str, start: usize) -> ItemsQuery {
    ItemsQuery {
        person_ids: vec![id.to_owned()],
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        recursive: true,
        sort_by: vec![ItemSortBy::PremiereDate, ItemSortBy::SortName],
        sort_order: Some(SortOrder::Descending),
        fields: vec![ItemField::PrimaryImageAspectRatio, ItemField::CanDownload],
        start_index: (start > 0).then_some(start as u32),
        limit: Some(WORKS_LIMIT),
        ..Default::default()
    }
}

/// The next page of the person's works, for the shelf's *Show more* tile: the items and the
/// server's count of them all.
async fn works_page(client: Client, id: String, start: usize) -> jellyfin::Result<WorksPage> {
    let result = client.items(&works_query(&id, start)).await?;
    Ok((result.items, result.total_record_count))
}

/// What one load returned: the person's data, and whatever part of it failed (the raw errors:
/// the show turns the first into the notice's message, and the person itself is what makes the
/// page fail — a works-only failure leaves the person and biography up).
struct PersonLoad {
    data: PersonData,
    failures: Vec<jellyfin::Error>,
}

/// The person and what they're in, newest first, and the item it was opened from where that's one
/// of the works (no request of its own). An item that isn't among them arrives separately
/// (`PersonPage::request_from`), so neither the biography nor the works wait for it, and no layout
/// but the phone asks for it.
async fn load(client: Client, id: String, from: Option<String>) -> jellyfin::Result<PersonLoad> {
    let person = client.item(
        &id,
        &[ItemField::Overview, ItemField::ProductionLocations, ItemField::Tags],
    );
    let query = works_query(&id, 0);
    let works = client.items(&query);
    // The person and the first works page settle separately: a works-only failure leaves the
    // person and biography on screen, with the notice and Retry under the top.
    let (person, works) = tokio::join!(person, works);
    let person = person?;
    let mut failures = Vec::new();
    let (works, works_total) = match works {
        Ok(result) => {
            let works = result.items;
            // The server's count can be missing or short (a fixture): what came is the floor.
            let works_total = (result.total_record_count as usize).max(works.len());
            (works, works_total)
        }
        Err(err) => {
            failures.push(err);
            (Vec::new(), 0)
        }
    };
    let from = from.and_then(|from| works.iter().find(|work| work.id == from).cloned());
    Ok(PersonLoad {
        data: PersonData {
            person,
            works,
            works_total,
            from,
        },
        failures,
    })
}

pub struct PersonPage {
    id: String,
    /// The item the page was opened from (`Route::Person`'s `from`).
    from: Option<String>,
    /// The top bar's title: the route's name until the person loads.
    name: String,
    data: Load<PersonData>,
    loading: Option<Task<jellyfin::Result<PersonLoad>>>,
    /// The next page of the works shelf, while its *Show more* tile loads it.
    works_load: Option<Task<jellyfin::Result<WorksPage>>>,
    /// The works' *Show more* was pressed: the next show asks for the next page.
    more_requested: bool,
    /// What the last load couldn't fetch (the works' next page, or the refresh itself), for the
    /// notice under the person's top. The page keeps drawing what it has.
    notice: Option<String>,
    /// The item a phone's band heads with, when it isn't among the works: asked for after the
    /// page shows, so the biography and works don't wait for it.
    from_load: Option<Task<jellyfin::Result<BaseItemDto>>>,
    /// The band's item was asked for (it may have been refused).
    from_requested: bool,
    /// The `services.user_data` the data was loaded at; `None` before the first load or after
    /// Retry.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// The whole biography rather than its first lines (*More*).
    bio_open: bool,
    /// The biography was cut this frame, so its *More* (or *Less*) is drawn and the cursor can
    /// stop on it.
    show_more: bool,
    /// The *Add to playlist* dialog a card's menu opened.
    add_to_playlist: Option<AddToPlaylist>,
}

impl PersonPage {
    pub fn new(id: String, name: String, from: Option<String>) -> Self {
        Self {
            id,
            from,
            name,
            data: Load::Loading,
            loading: None,
            works_load: None,
            more_requested: false,
            notice: None,
            from_load: None,
            from_requested: false,
            loaded_at: None,
            cursor: Cursor::default(),
            bio_open: false,
            show_more: false,
            add_to_playlist: None,
        }
    }

    fn reload(&mut self, cx: &mut PageCx) {
        self.loaded_at = Some(cx.services.user_data);
        self.from_load = None;
        self.from_requested = false;
        self.works_load = None;
        let client = cx.services.session.client.clone();
        self.loading = Some(Task::spawn(cx.ctx, load(client, self.id.clone(), self.from.clone())));
    }

    /// Asks for the item the band heads with, when it isn't among the works: only on a phone
    /// (other layouts don't draw it), and once per load, so the page shows without waiting.
    fn request_from(&mut self, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        if !layout::compact(cx.ctx) || data.from.is_some() || self.from_requested {
            return;
        }
        let Some(from) = self.from.clone() else {
            return;
        };
        self.from_requested = true;
        let client = cx.services.session.client.clone();
        self.from_load = Some(Task::spawn(cx.ctx, async move { client.item(&from, &[]).await }));
    }

    /// The band's item, once it arrives (or why it didn't, which leaves the band on a work of
    /// theirs).
    fn poll_from(&mut self) {
        let Some(result) = self.from_load.as_mut().and_then(Task::poll) else {
            return;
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
    }

    /// The person's top and the works under it, then what they asked for. Returns the page's
    /// scroll area.
    fn show_page(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let moved = self.cursor.take_reveal();
        let selected = self.cursor.selected();
        let bio_open = &mut self.bio_open;
        let show_more = &mut self.show_more;
        let notice = self.notice.clone();
        let mut open = None;
        let mut chosen = None;
        let mut more_requested = false;
        let mut notice_retry = false;
        let services = &mut *cx.services;
        let images = &mut services.images;
        let downloads = &services.engine.downloads;
        let compact = layout::compact(ui.ctx());
        let (margin, poster_gap) = match compact {
            true => (layout::side(ui.ctx()), PHONE_POSTER_GAP),
            false => (PAGE_MARGIN, POSTER_GAP),
        };
        let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
            let on_more = selected == Some(Position { section: 0, index: 0 });
            match compact {
                true => phone_top(ui, data, images, bio_open, show_more, on_more),
                false => top(ui, data, images, bio_open, show_more, on_more),
            }
            if let Some(message) = notice.as_deref()
                && notice_row(ui, message, margin)
            {
                notice_retry = true;
            }
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: margin as i8,
                    right: margin as i8,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.add_space(if compact { 28. } else { 24. });
                    let works_section = usize::from(*show_more);
                    let mut row = None;
                    if !data.works.is_empty() {
                        // Truncated: say how many of them the shelf shows, rather than the total
                        // alone.
                        let title = if data.has_more() {
                            tr!(
                                "person-in-library-of",
                                shown = data.works.len(),
                                count = data.works_total
                            )
                        } else {
                            tr!("person-in-library", count = data.works_total)
                        };
                        row = Some(shelf::shelf_with_gaps(
                            ui,
                            "person-works",
                            &title,
                            poster_gap,
                            TITLE_GAP,
                            0.,
                            |ui| {
                                for (index, work) in data.works.iter().enumerate() {
                                    let is_selected = selected
                                        == Some(Position {
                                            section: works_section,
                                            index,
                                        });
                                    let response = card::poster_scaled(ui, images, work, POSTER_SCALE, is_selected);
                                    if is_selected && moved {
                                        response.scroll_to_me(None);
                                    }
                                    if response.hovered() {
                                        services.prefetch.hover(Route::for_item(work));
                                    }
                                    if response.clicked() {
                                        open = Some(Route::for_item(work));
                                    }
                                    if let Some(action) = menu::item_menu(&response, work, downloads) {
                                        chosen = Some((action, work.clone()));
                                    }
                                }
                                // The works come a page at a time (every card mounts eagerly): the
                                // tile at the end asks for the next one.
                                if data.has_more() {
                                    let index = data.works.len();
                                    let is_selected = selected
                                        == Some(Position {
                                            section: works_section,
                                            index,
                                        });
                                    let response = more_card(ui, is_selected);
                                    if is_selected && moved {
                                        response.scroll_to_me(None);
                                    }
                                    if response.clicked() {
                                        more_requested = true;
                                    }
                                }
                            },
                        ));
                    }
                    // The dock floats over a phone's page; the shelf keeps room at the end so
                    // its last row scrolls clear of it.
                    ui.add_space(32. + if compact { layout::PHONE_DOCK_ROOM } else { 0. });
                    if moved && let Some(row) = row {
                        crate::layout::reveal(ui, row, None);
                    }
                });
        });
        backdrop::note_scroll(ui, &area);
        if notice_retry {
            self.notice = None;
            self.loaded_at = None;
            cx.ctx.request_repaint();
        }
        if more_requested {
            self.more_requested = true;
            cx.ctx.request_repaint();
        }
        if let Some(route) = open {
            cx.nav.push(NavRequest::Push(route));
        }
        if let Some((action, item)) = chosen
            && let Some(menu::MenuAction::AddToPlaylist) = cx.services.carry_out(action, &item)
        {
            self.add_to_playlist = Some(AddToPlaylist::new(cx, &item));
        }
    }
}

impl Page for PersonPage {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Browse)
    }

    fn on_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        browse::on_key(self, action, cx)
    }

    fn hide_cursor(&mut self) {
        self.cursor.hide();
    }

    fn show(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        if self.loaded_at != Some(cx.services.user_data) {
            self.reload(cx);
        }
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            match result {
                Ok(PersonLoad { data, failures }) => {
                    if !data.person.name.is_empty() {
                        self.name = data.person.name.clone();
                    }
                    self.data = Load::Loaded(data);
                    self.notice = failures
                        .first()
                        .map(|err| tr!("page-parts-failed", message = cx.services.handle_error(err)));
                }
                Err(err) => {
                    let message = cx.services.handle_error(&err);
                    if matches!(self.data, Load::Loaded(_)) {
                        // A refresh that failed keeps the person on screen; its notice (with
                        // Retry) says the new data didn't land.
                        self.notice = Some(tr!("page-refresh-failed", message = message));
                    } else {
                        self.data = Load::Failed(message);
                    }
                }
            }
        }
        // The works shelf's next page, from its *Show more* tile.
        if std::mem::take(&mut self.more_requested) && self.works_load.is_none() {
            let next = match &self.data {
                Load::Loaded(data) if data.has_more() => Some(data.works.len()),
                _ => None,
            };
            if let Some(start) = next {
                let client = cx.services.session.client.clone();
                let id = self.id.clone();
                self.works_load = Some(Task::spawn(cx.ctx, works_page(client, id, start)));
            }
        }
        if let Some(result) = self.works_load.as_mut().and_then(Task::poll) {
            self.works_load = None;
            match result {
                Ok((items, total)) => {
                    if let Load::Loaded(data) = &mut self.data {
                        let known: HashSet<String> = data.works.iter().map(|work| work.id.clone()).collect();
                        data.works
                            .extend(items.into_iter().filter(|work| !known.contains(&work.id)));
                        data.works_total = data.works_total.max(total as usize).max(data.works.len());
                    }
                }
                Err(err) => {
                    // The shelf keeps the works it has; the notice says the next page didn't
                    // come, and its Retry loads the page again.
                    self.notice = Some(tr!("page-parts-failed", message = cx.services.handle_error(&err)));
                }
            }
        }
        browse::hide_on_click(&mut self.cursor, ui);
        match &self.data {
            Load::Loading => state::spinner(ui),
            Load::Failed(message) => {
                let retry = state::error(ui, message.clone());
                if retry {
                    self.data = Load::Loading;
                    self.notice = None;
                    self.loaded_at = None;
                }
            }
            Load::Loaded(_) => {}
        }
        if matches!(self.data, Load::Loaded(_)) {
            self.request_from(cx);
            self.poll_from();
            self.show_page(ui, cx);
        }
        if let Some(dialog) = &mut self.add_to_playlist
            && !dialog.show(cx)
        {
            self.add_to_playlist = None;
        }
    }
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
        if self.show_more {
            sections.push(Section::row(1));
        }
        // The *Show more* tile is one more stop at the end of the works.
        sections.push(Section::row(data.works.len() + usize::from(data.has_more())));
        sections
    }

    fn activate(&mut self, position: Position, cx: &mut PageCx) {
        let Load::Loaded(data) = &self.data else {
            return;
        };
        let works_section = usize::from(self.show_more);
        if self.show_more && position.section == 0 {
            self.bio_open = !self.bio_open;
            cx.ctx.request_repaint();
            return;
        }
        if position.section != works_section {
            return;
        }
        if position.index >= data.works.len() {
            // The *Show more* tile: the next show asks for the shelf's next page.
            self.more_requested = true;
            cx.ctx.request_repaint();
            return;
        }
        if let Some(work) = data.works.get(position.index) {
            cx.nav.push(NavRequest::Push(Route::for_item(work)));
        }
    }
}

/// The notice under the person's top: what the last load couldn't fetch (the works' next page,
/// or the whole refresh), with a *Retry* that loads the page again. It never replaces what did
/// load. Returns whether Retry was pressed.
fn notice_row(ui: &mut Ui, message: &str, margin: f32) -> bool {
    let mut retry = false;
    ui.add_space(12.);
    ui.horizontal(|ui| {
        ui.add_space(margin);
        ui.spacing_mut().item_spacing.x = 12.;
        let button_w = 96.;
        let gap = 12.;
        let notice_w = (ui.available_width() - margin - button_w - gap).max(0.);
        ui.allocate_ui_with_layout(vec2(notice_w, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
            surface::notice(ui, surface::Kind::Danger, message)
        });
        if button::quiet(
            ui,
            &tr!("widget-retry"),
            button_w,
            button::State::Ready,
            button::Focus::Skip,
        )
        .clicked()
        {
            retry = true;
        }
    });
    ui.add_space(12.);
    retry
}

/// The *Show more* tile at the end of the works shelf: a poster's cell that asks for the next
/// page of the person's works (the cursor stops on it as it does a card).
fn more_card(ui: &mut Ui, selected: bool) -> Response {
    let tokens = theme::tokens_of(ui);
    let label = tr!("item-show-more");
    let poster = vec2(POSTER_W * POSTER_SCALE, POSTER_H * POSTER_SCALE);
    let (rect, response) = ui.allocate_exact_size(vec2(poster.x, poster.y + card::text_height(ui)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &label));
    // The same image cell as a poster card, top-aligned with its picture; the text block under
    // it stays empty so the row's cards keep their height.
    let tile = Rect::from_min_size(rect.min, poster);
    ui.painter().rect_filled(tile, image::RADIUS, tokens.inset_hover);
    let mut job = LayoutJob::simple(label, text::font(ui, "xs"), tokens.ink, (tile.width() - 16.).max(1.));
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(
        pos2(tile.center().x, tile.center().y - galley.size().y / 2.),
        galley,
        tokens.ink,
    );
    if selected {
        focus::ring(ui, tile, image::RADIUS as f32, focus::Place::Inside);
    }
    response
}

/// The page's top: the film of theirs washed down, the portrait beside the name, the born line
/// and the biography.
fn top(
    ui: &mut Ui,
    data: &PersonData,
    images: &mut ImageCache,
    bio_open: &mut bool,
    show_more: &mut bool,
    cursor_on_more: bool,
) {
    let tokens = theme::tokens_of(ui);
    let window = ui.ctx().viewport_rect();
    let width = ui.available_width();
    let (space, _) = ui.allocate_exact_size(vec2(width, WORKS_FLOW), Sense::hover());
    let rect = Rect::from_min_size(space.min, vec2(width, HERO_H));
    // A film of theirs with a picture, washed down further than a hero's veil: the page's colour
    // at 55 % over all of it, so the portrait and the words read on any film. Without one the
    // window's own gradient shows through, as it does behind the rest of the work.
    let film = film_with_a_picture(&data.works);
    let shapes = match film {
        Some(film) => {
            let mut shapes = hero::picture(ui, images, rect, film, 160.);
            let wash = backdrop::color_at(window, rect.center().y, tokens).gamma_multiply(0.55);
            shapes.push(egui::Shape::rect_filled(rect, 0, wash));
            shapes
        }
        None => Vec::new(),
    };
    ui.painter().extend(shapes);

    // The portrait, or their initials on their avatar's pastel: a soft shadow lifts it off the
    // picture.
    let portrait = Rect::from_min_size(
        pos2(rect.left() + PAGE_MARGIN, rect.top() + PORTRAIT_TOP),
        vec2(PORTRAIT_W, PORTRAIT_H),
    );
    let shadow = Shadow {
        offset: [0, 10],
        blur: 30,
        spread: 0,
        color: tokens.surface_shadow,
    };
    draw_portrait(ui, images, &data.person, portrait, shadow);

    let left = portrait.right() + WORDS_GAP;
    let mut y = rect.top() + 110.;
    let name_font = egui::FontId::proportional(NAME_SIZE);
    // The words run to the page's right margin, or the edge when the window leaves less: a long
    // name wraps (two lines at most, then an ellipsis) rather than running past the window.
    let words_w = (rect.right() - left - PAGE_MARGIN).max(1.);
    let mut name_job = LayoutJob::single_section(
        data.person.name.clone(),
        TextFormat {
            font_id: name_font.clone(),
            color: tokens.ink,
            ..Default::default()
        },
    );
    name_job.wrap = TextWrapping {
        max_width: words_w,
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let name = ui.fonts_mut(|fonts| fonts.layout_job(name_job));
    let name_rect = Rect::from_min_size(pos2(left - 2., y), name.size());
    ui.painter().galley(name_rect.min, name.clone(), tokens.ink);
    hero::painted_label(ui, name_rect, &data.person.name, "person name");
    y += name.size().y + 12.;
    let small = text::font(ui, "sm");
    let facts = facts_line(&data.person);
    let mut facts_job = LayoutJob::single_section(
        facts.clone(),
        TextFormat {
            font_id: small.clone(),
            color: tokens.ink_muted,
            ..Default::default()
        },
    );
    facts_job.wrap = TextWrapping {
        max_width: words_w,
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let facts_galley = ui.fonts_mut(|fonts| fonts.layout_job(facts_job));
    let facts_rect = Rect::from_min_size(pos2(left, y), facts_galley.size());
    ui.painter()
        .galley(facts_rect.min, facts_galley.clone(), tokens.ink_muted);
    hero::painted_label(ui, facts_rect, &facts, "person facts");
    y += facts_galley.size().y + 12.;

    // The biography: its first lines, and *More* (or *Less*) when there's more.
    if let Some(overview) = data.person.overview.as_deref().filter(|text| !text.is_empty()) {
        let mut job = LayoutJob::single_section(
            overview.to_owned(),
            TextFormat {
                font_id: text::font(ui, "base"),
                color: tokens.ink,
                ..Default::default()
            },
        );
        job.wrap = TextWrapping {
            max_width: BIO_W.min(width - left - PAGE_MARGIN),
            max_rows: match *bio_open {
                true => usize::MAX,
                false => BIO_ROWS,
            },
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let height = galley.size().y;
        let cut = galley.elided;
        let open = *bio_open;
        ui.painter().galley(pos2(left, y), galley, tokens.ink);
        hero::painted_label(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(BIO_W.min(width - left - PAGE_MARGIN), height)),
            overview,
            "person biography",
        );
        y += height + 6.;
        *show_more = cut || open;
        if cut || open {
            more_link(ui, pos2(left, y), bio_open, cursor_on_more, false);
        }
    }
    // A child `Ui` (the *More* label) leaves the parent's cursor at its own bottom, which is
    // inside the top: put it back, so the page goes on under the top. The works rise into the
    // picture's fade, their heading at 396 of the window's points, unless the biography needs
    // more room than that.
    let flow = rect.top() + WORKS_FLOW;
    let drawn_to = ui.cursor().min.y;
    if drawn_to < flow {
        ui.add_space(flow - drawn_to);
    }
}

/// The person's portrait in `rect` (radius `lg`) over `shadow`, or their initials on their
/// avatar's pastel where they have none.
fn draw_portrait(ui: &mut Ui, images: &mut ImageCache, person: &BaseItemDto, rect: Rect, shadow: Shadow) {
    let tokens = theme::tokens_of(ui);
    ui.painter()
        .add(shadow.as_shape(rect, CornerRadius::same(tokens.radius_lg)));
    let request = person.image(ImageType::Primary);
    if request.is_some() {
        image::show(ui, images, rect, request.as_ref(), Some(person), tokens.radius_lg);
        return;
    }
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(tokens.radius_lg),
        avatar::colour(tokens, &person.name),
    );
    let initials: String = person
        .name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        initials,
        text::font(ui, "2xl"),
        tokens.avatar_foreground,
    );
}

/// "Actor · Born 17 August 1943 in New York, USA", as far as the person's item says.
fn facts_line(person: &BaseItemDto) -> String {
    let mut facts = vec![tr!("person-actor")];
    if let Some(born) = born(person) {
        facts.push(born);
    }
    facts.join(" · ")
}

/// `text` at `font` in `color`, wrapped at `width` to `rows` lines at most, then an ellipsis.
fn wrapped(ui: &Ui, text: &str, font: egui::FontId, color: egui::Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: width.max(1.),
        max_rows: rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// A phone's top: the band of the film the page was opened from (else one of theirs) washed down
/// and faded into the page, the portrait overlapping its bottom at the left with the name and the
/// born line beside it, then the biography across the page with *More* (or *Less*).
fn phone_top(
    ui: &mut Ui,
    data: &PersonData,
    images: &mut ImageCache,
    bio_open: &mut bool,
    show_more: &mut bool,
    cursor_on_more: bool,
) {
    let tokens = theme::tokens_of(ui);
    let side = layout::side(ui.ctx());
    let width = ui.available_width();
    let band = Rect::from_min_size(ui.cursor().min, vec2(width, PHONE_BAND_H));
    if let Some(film) = band_item(data) {
        let shapes = hero::phone_picture(ui, images, band, film, PHONE_WASH, PHONE_FADE);
        ui.painter().extend(shapes);
    }

    let portrait = Rect::from_min_size(
        pos2(band.left() + side, band.bottom() - PHONE_PORTRAIT_RISE),
        PHONE_PORTRAIT,
    );
    let shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: tokens.surface_shadow,
    };
    draw_portrait(ui, images, &data.person, portrait, shadow);

    // The name (two lines at most) and the born line beside the portrait.
    let left = portrait.right() + PHONE_WORDS_GAP;
    let words_w = band.right() - side - left;
    let name_font = egui::FontId::proportional(PHONE_NAME_SIZE);
    let name = wrapped(ui, &data.person.name, name_font, tokens.ink, words_w, 2);
    let name_rect = Rect::from_min_size(pos2(left, portrait.top() + PHONE_NAME_TOP), name.size());
    ui.painter().galley(name_rect.min, name, tokens.ink);
    hero::painted_label(ui, name_rect, &data.person.name, "person name");
    let facts = facts_line(&data.person);
    let facts_galley = wrapped(ui, &facts, text::font(ui, "sm"), tokens.ink_muted, words_w, 3);
    let facts_rect = Rect::from_min_size(pos2(left, name_rect.bottom() + 6.), facts_galley.size());
    ui.painter().galley(facts_rect.min, facts_galley, tokens.ink_muted);
    hero::painted_label(ui, facts_rect, &facts, "person facts");

    // The biography across the page under them, its first lines and *More* when there's more.
    let mut bottom = portrait.bottom().max(facts_rect.bottom());
    if let Some(overview) = data.person.overview.as_deref().filter(|text| !text.is_empty()) {
        let bio_w = width - 2. * side;
        let rows = if *bio_open { usize::MAX } else { BIO_ROWS };
        let galley = wrapped(ui, overview, text::font(ui, "base"), tokens.ink, bio_w, rows);
        let bio = Rect::from_min_size(pos2(band.left() + side, bottom + 20.), vec2(bio_w, galley.size().y));
        let cut = galley.elided;
        ui.painter().galley(bio.min, galley, tokens.ink);
        hero::painted_label(ui, bio, overview, "person biography");
        bottom = bio.bottom();
        *show_more = cut || *bio_open;
        if *show_more {
            bottom = more_link(ui, pos2(bio.left(), bio.bottom() + 4.), bio_open, cursor_on_more, true).bottom();
        }
    }
    // The page goes on under the words: a child `Ui` (the *More* label) leaves the cursor at its
    // own bottom, so put it under all that was painted.
    let drawn_to = ui.cursor().min.y;
    if drawn_to < bottom {
        ui.add_space(bottom - drawn_to);
    }
}

/// The biography's *More* (or *Less*, while `open`) at `at`, flipping `open` on a click; the
/// keyboard's cursor stops on it too (`ringed`). The desktop's sits in the middle of a 120-wide
/// place; a phone's starts at `at`, under the biography's first letter. Returns its rectangle.
fn more_link(ui: &mut Ui, at: egui::Pos2, open: &mut bool, ringed: bool, flush: bool) -> Rect {
    let tokens = theme::tokens_of(ui);
    let word = match *open {
        true => tr!("item-less"),
        false => tr!("item-more"),
    };
    let label = Label::new(
        RichText::new(word)
            .font(text::font(ui, "sm"))
            .strong()
            .color(tokens.brand),
    )
    .sense(Sense::CLICK)
    .selectable(false);
    let place = Rect::from_min_size(at, vec2(120., 22.));
    let response = match flush {
        true => {
            let builder = egui::UiBuilder::new()
                .max_rect(place)
                .layout(egui::Layout::top_down(egui::Align::Min));
            ui.scope_builder(builder, |ui| ui.add(label)).inner
        }
        false => ui.put(place, label),
    };
    if ringed {
        crate::widgets::focus::ring(ui, response.rect.expand(4.), 6., crate::widgets::focus::Place::Outside);
        response.scroll_to_me(None);
    }
    if response.clicked() {
        *open = !*open;
        ui.ctx().request_repaint();
    }
    response.rect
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

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{PersonData, WORKS_LIMIT, film_with_a_picture, works_query};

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

    /// The works shelf is paginated: the heading counts what it shows against the server's total
    /// only while there is more to ask for.
    #[test]
    fn the_works_shelf_knows_when_it_has_more() {
        let person: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "person",
            "Name": "Someone",
            "Type": "Person",
        }))
        .expect("a person");
        let mut data = PersonData {
            person,
            works: vec![film("one", false)],
            works_total: 2,
            from: None,
        };
        assert!(data.has_more(), "one of two shown");
        data.works.push(film("two", false));
        assert!(!data.has_more(), "the whole library is up");
        // A server that under-reports its total still shows what came, with nothing to ask for.
        data.works_total = 1;
        assert!(!data.has_more());
    }

    /// The works query asks for one page at a time, using the start only past the first page.
    #[test]
    fn the_works_shelf_asks_for_a_page_at_a_time() {
        let first = works_query("person", 0);
        assert_eq!(first.person_ids, vec!["person".to_owned()]);
        assert!(first.recursive);
        assert_eq!(first.start_index, None);
        assert_eq!(first.limit, Some(WORKS_LIMIT));
        let next = works_query("person", WORKS_LIMIT as usize);
        assert_eq!(next.start_index, Some(WORKS_LIMIT));
        assert_eq!(next.limit, Some(WORKS_LIMIT));
        assert_eq!(next.person_ids, vec!["person".to_owned()]);
    }
}
