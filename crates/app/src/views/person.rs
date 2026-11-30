//! A person's page: a film of theirs washed down at the top, their portrait beside their name,
//! their role and where and when they were born, their biography (five lines, then *More*), and
//! what of theirs is in the library as posters.
//!
//! The picture is a film's rather than a banner of their own: a person has no backdrop, and one
//! of their films leads into *In your library* better than a blank panel. Without a film of
//! theirs with a picture the page keeps the plain backdrop under its words.
//!
//! The person's item comes from `/Items/{id}` (the biography in `Overview`, the birth date in
//! `PremiereDate`, the birth place in `ProductionLocations`); what they're in is a query over
//! the library by person, newest first.

use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, CornerRadius, Label, Rect, RichText, Sense, Ui, pos2, vec2};
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, ItemField, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};

use crate::browse::{self, Browse, Cursor, Position, Section};
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::keys::{Action, Scope};
use crate::nav::{NavRequest, Route};
use crate::task::Task;
use crate::theme::{self, text};
use crate::views::{Page, PageCx};
use crate::widgets::text::{Load, POSTER_W};
use crate::widgets::{avatar, backdrop, card, hero, image, shelf, state};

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

struct PersonData {
    person: BaseItemDto,
    works: Vec<BaseItemDto>,
}

/// The person, and what they're in, newest first.
async fn load(client: Client, id: String) -> jellyfin::Result<PersonData> {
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
    Ok(PersonData { person, works })
}

pub struct PersonPage {
    id: String,
    /// The top bar's title: the route's name until the person loads.
    name: String,
    data: Load<PersonData>,
    loading: Option<Task<jellyfin::Result<PersonData>>>,
    /// The `services.user_data` the data was loaded at; `None` before the first load or after
    /// Retry.
    loaded_at: Option<u64>,
    cursor: Cursor,
    /// The whole biography rather than its first lines (*More*).
    bio_open: bool,
    /// The biography was cut this frame, so its *More* (or *Less*) is drawn and the cursor can
    /// stop on it.
    show_more: bool,
}

impl PersonPage {
    pub fn new(id: String, name: String) -> Self {
        Self {
            id,
            name,
            data: Load::Loading,
            loading: None,
            loaded_at: None,
            cursor: Cursor::default(),
            bio_open: false,
            show_more: false,
        }
    }

    fn reload(&mut self, cx: &mut PageCx) {
        self.loaded_at = Some(cx.services.user_data);
        let client = cx.services.session.client.clone();
        self.loading = Some(Task::spawn(cx.ctx, load(client, self.id.clone())));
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
        let mut open = None;
        let services = &mut *cx.services;
        let images = &mut services.images;
        let area = crate::smooth_scroll::page(ui, egui::ScrollArea::vertical(), |ui| {
            let on_more = selected == Some(Position { section: 0, index: 0 });
            top(ui, data, images, bio_open, show_more, on_more);
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: PAGE_MARGIN as i8,
                    right: PAGE_MARGIN as i8,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.add_space(24.);
                    let works_section = usize::from(*show_more);
                    let mut row = None;
                    if !data.works.is_empty() {
                        let title = tr!("person-in-library", count = data.works.len());
                        row = Some(shelf::shelf_with_gaps(
                            ui,
                            "person-works",
                            &title,
                            POSTER_GAP,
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
                                }
                            },
                        ));
                    }
                    ui.add_space(32.);
                    if moved && let Some(row) = row {
                        crate::layout::reveal(ui, row, None);
                    }
                });
        });
        backdrop::note_scroll(ui, &area);
        if let Some(route) = open {
            cx.nav.push(NavRequest::Push(route));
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
                Ok(data) => {
                    if !data.person.name.is_empty() {
                        self.name = data.person.name.clone();
                    }
                    self.data = Load::Loaded(data);
                }
                Err(err) => self.data = Load::Failed(cx.services.handle_error(&err)),
            }
        }
        browse::hide_on_click(&mut self.cursor, ui);
        match &self.data {
            Load::Loading => state::spinner(ui),
            Load::Failed(message) => {
                let retry = state::error(ui, message.clone());
                if retry {
                    self.data = Load::Loading;
                    self.loaded_at = None;
                }
            }
            Load::Loaded(_) => {}
        }
        if matches!(self.data, Load::Loaded(_)) {
            self.show_page(ui, cx);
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
        sections.push(Section::row(data.works.len()));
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
        if let Some(work) = data.works.get(position.index) {
            cx.nav.push(NavRequest::Push(Route::for_item(work)));
        }
    }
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
    ui.painter()
        .add(shadow.as_shape(portrait, CornerRadius::same(tokens.radius_lg)));
    let request = data.person.image(ImageType::Primary);
    if request.is_some() {
        image::show(
            ui,
            images,
            portrait,
            request.as_ref(),
            Some(&data.person),
            tokens.radius_lg,
        );
    } else {
        ui.painter().rect_filled(
            portrait,
            CornerRadius::same(tokens.radius_lg),
            avatar::colour(tokens, &data.person.name),
        );
        let initials: String = data
            .person
            .name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect();
        ui.painter().text(
            portrait.center(),
            Align2::CENTER_CENTER,
            initials,
            text::font(ui, "2xl"),
            tokens.avatar_foreground,
        );
    }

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
    // "Actor · Born 17 August 1943 in New York, USA"
    let mut facts = vec![tr!("person-actor")];
    if let Some(born) = born(&data.person) {
        facts.push(born);
    }
    let small = text::font(ui, "sm");
    let facts = facts.join(" · ");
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
            let word = match open {
                true => tr!("item-less"),
                false => tr!("item-more"),
            };
            let response = ui.put(
                Rect::from_min_size(pos2(left, y), vec2(120., 22.)),
                Label::new(
                    RichText::new(word)
                        .font(text::font(ui, "sm"))
                        .strong()
                        .color(tokens.brand),
                )
                .sense(Sense::CLICK)
                .selectable(false),
            );
            // The keyboard's cursor stops here too: later, below it, the works.
            if cursor_on_more {
                crate::widgets::focus::ring(ui, response.rect.expand(4.), 6., crate::widgets::focus::Place::Outside);
                response.scroll_to_me(None);
            }
            if response.clicked() {
                *bio_open = !*bio_open;
                ui.ctx().request_repaint();
            }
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

    use super::film_with_a_picture;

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
}
