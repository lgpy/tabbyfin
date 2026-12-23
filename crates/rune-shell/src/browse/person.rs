//! A person's page: a film of theirs washed down at the top, their portrait beside their name,
//! their role and where and when they were born, their biography (five lines, then *More*), and
//! what of theirs is in the library as posters.

use std::collections::HashSet;

use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};
use rune::{Align, Cursor, El, Tx, col, el, row, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::session::describe_core_error;
use tabbyfin_engine::toast::Kind;
use tabbyfin_i18n::tr;

use super::{Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{
    Button, POSTER_H, POSTER_W, SIDE, Shape, Shelf, ShelfScroll, card_height, hero_picture, item_card, notice, picture,
    place_key, shelf,
};

/// The top's height; the portrait's size and place, and the words beside it.
const HERO_H: f32 = 400.;
/// How much of the top the page's flow takes: the works' heading rises into the fade.
const WORKS_FLOW: f32 = HERO_H - 28.;
const PORTRAIT_W: f32 = 170.;
const PORTRAIT_H: f32 = 255.;
const PORTRAIT_TOP: f32 = 100.;
const PAGE_MARGIN: f32 = SIDE;
const WORDS_GAP: f32 = 32.;
const NAME_SIZE: f32 = 44.;
/// How wide the biography runs, and how many lines show until *More*.
const BIO_W: f32 = 640.;
const BIO_ROWS: usize = 5;
/// The works' posters and the room between them.
const POSTER_SCALE: f32 = 112. / POSTER_W;
const POSTER_GAP: f32 = 21.;

/// How many of the person's works a page of the shelf mounts.
const WORKS_LIMIT: u32 = 24;

/// One page of the works shelf: its items, and how many works the person has altogether.
type WorksPage = (Vec<BaseItemDto>, u32);

struct PersonData {
    person: BaseItemDto,
    works: Vec<BaseItemDto>,
    /// How many works the person has altogether: the shelf mounts [`WORKS_LIMIT`] at a time
    /// and its *Show more* tile asks for the next page.
    works_total: usize,
}

impl PersonData {
    /// Whether the server has more works than the shelf has loaded.
    fn has_more(&self) -> bool {
        self.works.len() < self.works_total
    }
}

/// A page of the person's works, newest first, from `start`.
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

/// The next page of the person's works, for the shelf's *Show more* tile.
async fn works_page(client: Client, id: String, start: usize) -> jellyfin::Result<WorksPage> {
    let result = client.items(&works_query(&id, start)).await?;
    Ok((result.items, result.total_record_count))
}

/// What one load returned: the person's data, and whatever part of it failed.
struct PersonLoad {
    data: PersonData,
    failures: Vec<jellyfin::Error>,
}

/// The person and what they're in, newest first.
async fn load(client: Client, id: String) -> jellyfin::Result<PersonLoad> {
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
            let works_total = (result.total_record_count as usize).max(works.len());
            (works, works_total)
        }
        Err(error) => {
            failures.push(error);
            (Vec::new(), 0)
        }
    };
    Ok(PersonLoad {
        data: PersonData {
            person,
            works,
            works_total,
        },
        failures,
    })
}

/// A person: who they are and what they are in.
pub struct PersonPage {
    id: String,
    data: Load<PersonData>,
    loading: Option<Task<jellyfin::Result<PersonLoad>>>,
    /// The next page of the works shelf, while its *Show more* tile loads it.
    works_load: Option<Task<jellyfin::Result<WorksPage>>>,
    /// What the last load couldn't fetch (the works' next page, or the refresh itself), for the
    /// notice under the person's top. The page keeps drawing what it has.
    notice: Option<String>,
    /// The whole biography rather than its first lines (*More*).
    bio_open: bool,
    /// The biography was cut, so its *More* (or *Less*) is drawn and the cursor can stop on it.
    show_more: std::cell::Cell<bool>,
    works_scroll: ShelfScroll,
}

impl PersonPage {
    /// Opens the page and asks for the person and the first page of their works.
    pub fn new(id: String, requests: &Requests) -> Self {
        let loading = Some(requests.spawn(load(requests.client.clone(), id.clone())));
        Self {
            id,
            data: Load::Loading,
            loading,
            works_load: None,
            notice: None,
            bio_open: false,
            show_more: std::cell::Cell::new(false),
            works_scroll: ShelfScroll::default(),
        }
    }

    fn spawn_load(&mut self, requests: &Requests) {
        self.loading = Some(requests.spawn(load(requests.client.clone(), self.id.clone())));
    }

    /// Asks for the next page of the works shelf, keeping what's shown.
    fn request_more(&mut self, requests: &Requests) {
        if self.works_load.is_some() {
            return;
        }
        let Load::Loaded(data) = &self.data else {
            return;
        };
        if !data.has_more() {
            return;
        }
        let start = data.works.len();
        let client = requests.client.clone();
        let id = self.id.clone();
        self.works_load = Some(requests.spawn(works_page(client, id, start)));
    }

    /// Retries what the notice says failed, keeping the person on screen.
    fn retry_notice(&mut self, requests: &Requests) {
        self.notice = None;
        self.works_load = None;
        if matches!(self.data, Load::Loaded(_)) {
            self.spawn_load(requests);
        } else {
            self.reload(requests);
        }
    }
}

impl Page for PersonPage {
    fn loading(&self) -> bool {
        self.loading.is_some() || self.works_load.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        self.data = Load::Loading;
        self.notice = None;
        self.works_load = None;
        self.spawn_load(requests);
    }

    fn refresh(&mut self, requests: &Requests) {
        self.works_load = None;
        self.spawn_load(requests);
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let mut changed = false;
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            changed = true;
            match result {
                Ok(PersonLoad { data, failures }) => {
                    self.data = Load::Loaded(data);
                    self.notice = failures.into_iter().next().map(|error| {
                        let message = describe_core_error(&work.failed(error));
                        tr!("page-parts-failed", message = message)
                    });
                }
                Err(error) => {
                    let error = work.failed(error);
                    let message = describe_core_error(&error);
                    if matches!(self.data, Load::Loaded(_)) {
                        // A refresh that failed keeps the person on screen; its notice (with
                        // Retry) says the new data didn't land.
                        self.notice = Some(tr!("page-refresh-failed", message = message));
                    } else {
                        self.data = Load::Failed(error);
                    }
                }
            }
        }
        if let Some(result) = self.works_load.as_mut().and_then(Task::poll) {
            self.works_load = None;
            changed = true;
            match result {
                Ok((items, total)) => {
                    if let Load::Loaded(data) = &mut self.data {
                        let known: HashSet<String> = data.works.iter().map(|work| work.id.clone()).collect();
                        data.works
                            .extend(items.into_iter().filter(|work| !known.contains(&work.id)));
                        data.works_total = data.works_total.max(total as usize).max(data.works.len());
                    }
                }
                Err(error) => {
                    // The shelf keeps the works it has; the notice says the next page didn't
                    // come, and its Retry loads the page again.
                    let message = describe_core_error(&work.failed(error));
                    self.notice = Some(tr!("page-parts-failed", message = message));
                }
            }
        }
        changed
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
        // The *Show more* tile is one more stop at the end of the works.
        sections.push(Section::row(data.works.len() + usize::from(data.has_more())));
        sections
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        let look = scene.look;
        match &self.data {
            Load::Loading => el().w_full().h(scene.height).child(crate::ui::loading(look)),
            Load::Failed(error) => failure(look, scene.height, error),
            Load::Loaded(data) => self.loaded_view(scene, data),
        }
    }
}

impl PersonPage {
    fn loaded_view(&self, scene: Scene, data: &PersonData) -> El {
        let look = scene.look;
        let left = PAGE_MARGIN + PORTRAIT_W + WORDS_GAP;
        let words_w = (scene.width - left - PAGE_MARGIN).max(1.);
        let bio_w = BIO_W.min(words_w);
        let overview = data.person.overview.as_deref().filter(|overview| !overview.is_empty());
        let bio_lines = overview.map_or(0, |bio| text_lines(bio, bio_w, font_px(look, theme::BASE)));
        let more = overview.is_some_and(|_| self.bio_open || bio_lines > BIO_ROWS);
        self.show_more.set(more);

        // The words flow under the top as tall as they are; an opened biography grows the top
        // rather than running into the works shelf.
        let name_lines = text_lines(&data.person.name, words_w, font_px(look, NAME_SIZE)).min(2);
        let facts_lines = text_lines(&facts_line(&data.person), words_w, font_px(look, theme::SM)).min(2);
        let mut words_bottom =
            110. + name_lines as f32 * look.line(NAME_SIZE) + 12. + facts_lines as f32 * look.line(theme::SM);
        if overview.is_some() {
            let shown = if self.bio_open {
                bio_lines
            } else {
                bio_lines.min(BIO_ROWS)
            };
            words_bottom += 12. + shown as f32 * look.line(theme::BASE);
            if more {
                words_bottom += 6. + 28.;
            }
        }
        let top_height = WORKS_FLOW.max(words_bottom);

        let mut top = el().key("person-top").w_full().h(top_height).shrink_by(0.);
        if let Some(film) = film_with_a_picture(&data.works) {
            top = top.child(hero_picture(scene, film, HERO_H, 160.)).child(
                el().pin(Some(0.), Some(0.), None, None)
                    .size(scene.width, HERO_H)
                    .fill(look.backdrop_top.alpha(0.55)),
            );
        }
        top = top.child(draw_portrait(scene, &data.person).key("person-portrait").pin(
            Some(PAGE_MARGIN),
            Some(PORTRAIT_TOP),
            None,
            None,
        ));

        let facts = facts_line(&data.person);
        let mut words = col()
            .pin(Some(left), Some(110.), None, None)
            .w(words_w)
            .items_start()
            .gap(12.)
            .child(
                text(data.person.name.clone())
                    .key("person-name")
                    .font(look.text(NAME_SIZE))
                    .color(look.ink)
                    .max_lines(2)
                    .max_w(words_w),
            )
            .child(
                text(facts)
                    .key("person-facts")
                    .font(look.text(theme::SM))
                    .color(look.ink_muted)
                    .max_lines(2)
                    .max_w(words_w),
            );
        if let Some(overview) = overview {
            let mut bio = text(overview.to_owned())
                .key("person-biography")
                .font(look.text(theme::BASE))
                .color(look.ink)
                .w(bio_w);
            if !self.bio_open {
                bio = bio.max_lines(BIO_ROWS);
            }
            let mut block = col().w(bio_w).items_start().gap(6.).child(bio);
            if more {
                let word = if self.bio_open {
                    tr!("item-less")
                } else {
                    tr!("item-more")
                };
                let button = Button::text(place_key(Position { section: 0, index: 0 }), word)
                    .build(look)
                    .on_press(|state: &mut State, _: &mut Tx| {
                        if let Some((page, _, _)) = state.page_mut::<PersonPage>() {
                            page.bio_open = !page.bio_open;
                            page.show_more.set(true);
                        }
                    });
                block = block.child(button);
            }
            words = words.child(block);
        }
        top = top.child(words);

        let mut body = col().w_full().shrink_by(0.).pb(32.).gap(0.).child(top);
        if let Some(message) = &self.notice {
            body = body
                .child(el().h(12.))
                .child(notice_row(scene, message))
                .child(el().h(12.));
        }
        if !data.works.is_empty() {
            body = body.child(el().h(24.)).child(self.works_shelf(scene, data, more));
        }
        body
    }

    fn works_shelf(&self, scene: Scene, data: &PersonData, more: bool) -> El {
        let works_section = usize::from(more);
        let title = if data.has_more() {
            tr!(
                "person-in-library-of",
                shown = data.works.len(),
                count = data.works_total
            )
        } else {
            tr!("person-in-library", count = data.works_total)
        };
        let cards = data.works.iter().enumerate().map(|(index, work)| {
            item_card(
                scene,
                work,
                Shape::Poster,
                POSTER_SCALE,
                Position {
                    section: works_section,
                    index,
                },
            )
        });
        let cards: Vec<El> = cards
            .chain(data.has_more().then(|| {
                more_tile(
                    scene,
                    Position {
                        section: works_section,
                        index: data.works.len(),
                    },
                )
            }))
            .collect();
        shelf(
            scene,
            Shelf {
                key: "shelf-works",
                title,
                link: None,
                scroll: &self.works_scroll,
                width: scene.width,
                gap: POSTER_GAP,
            },
            cards,
        )
    }
}

/// The *Show more* tile at the end of the works shelf.
fn more_tile(scene: Scene, at: Position) -> El {
    let look = scene.look;
    let label = tr!("item-show-more");
    let w = POSTER_W * POSTER_SCALE;
    let h = POSTER_H * POSTER_SCALE;
    el().key(place_key(at))
        .w(w)
        .h(card_height(look, h))
        .shrink_by(0.)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(2., 2., look.brand)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some((page, requests, _)) = state.page_mut::<PersonPage>() {
                page.request_more(requests);
            }
        })
        .child(
            el().size(w, h)
                .radius(theme::RADIUS)
                .fill(look.inset_hover)
                .center()
                .child(
                    text(label)
                        .font(look.text(theme::XS))
                        .color(look.ink)
                        .max_lines(2)
                        .align(Align::Center)
                        .max_w(w - 16.),
                ),
        )
}

/// The notice under the person's top, with Retry that loads the page again.
fn notice_row(scene: Scene, message: &str) -> El {
    let look = scene.look;
    row()
        .w_full()
        .px(SIDE)
        .gap(12.)
        .items_center()
        .child(
            el().grow(1.)
                .child(notice(look, Kind::Error, message).key("person-notice")),
        )
        .child(
            Button::quiet("person-notice-retry", tr!("widget-retry"))
                .compact()
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| {
                    if let Some((page, requests, _)) = state.page_mut::<PersonPage>() {
                        page.retry_notice(requests);
                    }
                }),
        )
}

/// The person's portrait, or their initials on their avatar's pastel where they have none.
fn draw_portrait(scene: Scene, person: &BaseItemDto) -> El {
    let look = scene.look;
    let request = person.image(ImageType::Primary);
    if request.is_some() {
        return picture(scene, request.as_ref(), PORTRAIT_W, PORTRAIT_H, theme::RADIUS).shadow(10., 30., look.shadow);
    }
    let initials: String = person
        .name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    el().size(PORTRAIT_W, PORTRAIT_H)
        .center()
        .radius(theme::RADIUS)
        .fill(theme::avatar(&person.name))
        .shadow(10., 30., look.shadow)
        .child(text(initials).font(look.text(theme::XXL)).color(theme::avatar_ink()))
}

/// The font's size in points from its line height.
fn font_px(look: Look, size: f32) -> f32 {
    (look.line(size) / 1.25).max(1.)
}

/// How many lines `words` wraps to at `width` points, estimated from the font's size.
fn text_lines(words: &str, width: f32, font_px: f32) -> usize {
    let per_line = ((width / (font_px * 0.52)).floor() as usize).max(1);
    let mut lines = 0;
    for paragraph in words.split('\n') {
        if paragraph.trim().is_empty() {
            lines += 1;
            continue;
        }
        let mut used = 0;
        lines += 1;
        for word in paragraph.split_whitespace() {
            let len = word.chars().count();
            if used == 0 {
                used = len;
            } else if used + 1 + len <= per_line {
                used += 1 + len;
            } else {
                lines += 1;
                used = len;
            }
        }
    }
    lines
}

/// "Actor · Born 17 August 1943 in New York, USA", as far as the person's item says.
fn facts_line(person: &BaseItemDto) -> String {
    let mut facts = vec![tr!("person-actor")];
    if let Some(born) = born(person) {
        facts.push(born);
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

/// The film of theirs that heads the page: the first of their works with a backdrop.
fn film_with_a_picture(works: &[BaseItemDto]) -> Option<&BaseItemDto> {
    works.iter().find(|work| work.backdrop_image().is_some())
}

#[cfg(test)]
mod tests;
