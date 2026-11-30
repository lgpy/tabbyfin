//! A show's season line: the seasons as small posters with their names under them, the open one
//! ringed `brand` and the others veiled, then a rule and the open season's facts filling the rest
//! of the line — its name, a line about it, how far through it is, and Shuffle and *Mark watched*
//! at the right.
//!
//! The numbers are `docs/DESIGN.md`'s (*Spotlight*, "A show's page"): posters 64 × 96, 20 apart,
//! the names `xs` centred under them, the ring 2.5 wide, the others under a 35 % veil of
//! `backdrop_top`, the rule 1 pt, the progress 4 tall and 420 wide.
//!
//! A window too narrow for the facts beside the posters puts them under the rail instead, so the
//! line never squeezes the facts to nothing. More seasons than fit scroll sideways as a shelf
//! does, with the wheel still the page's.

use egui::accesskit::Role;
use egui::containers::scroll_area::{DragScroll, ScrollBarVisibility, ScrollSource};
use egui::{
    Align, CornerRadius, Layout, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo,
    pos2, vec2,
};
use egui_material_icons::icons::{ICON_CHECK, ICON_SHUFFLE};
use jellyfin::models::BaseItemDto;

use crate::i18n::tr;
use crate::images::ImageCache;
use crate::theme::{self, text};
use crate::widgets::hero;
use crate::widgets::text::poster_image;
use crate::widgets::{button, focus, image, progress};

/// A season's poster, the room between two of them, their names under them, and how far the ring
/// reaches past a poster's edge.
pub const POSTER_W: f32 = 64.;
pub const POSTER_H: f32 = 96.;
const GAP: f32 = 20.;
const RADIUS: u8 = 8;
const RING: f32 = 2.5;
const NAME_GAP: f32 = 8.;
const RING_ROOM: f32 = 4.;
/// The narrowest the facts' column may be beside the posters before they move under them.
const FACTS_MIN: f32 = 300.;
/// The narrowest the facts' line may get beside the buttons before they move under it.
const TEXT_MIN: f32 = 240.;
/// From the round of the rail's posters to the rule, and from the rule to the facts' text.
const RULE_GAP: f32 = 32.;
const FACTS_GAP: f32 = 12.;
/// The facts' name, line and progress from the line's top, and the progress' size.
const NAME_TOP: f32 = 4.;
const LINE_GAP: f32 = 4.;
const PROGRESS_GAP: f32 = 12.;
const PROGRESS_W: f32 = 420.;
/// How far under the posters the rule runs.
const RULE_BOTTOM: f32 = 108.;
/// The buttons' place from the line's top, and the room between them.
const ACTIONS_TOP: f32 = 16.;
const ACTION_GAP: f32 = 12.;
/// The room between the posters and the facts when they're under them.
const STACK_GAP: f32 = 16.;

/// What the line says about the open season, from the page that loaded it.
pub struct Facts<'a> {
    /// The season's name, the line's title.
    pub name: &'a str,
    /// `2026 · 19 episodes · 7h 48m · 1 under way, 18 to watch`.
    pub line: String,
    /// How far through the season its progress bar is.
    pub progress: Option<f32>,
}

/// A show's seasons as one line: the rail, the open season's facts, and its two actions.
pub struct SeasonLine<'a> {
    pub seasons: &'a [BaseItemDto],
    /// The open season's id, ringed in `brand`.
    pub open: Option<&'a str>,
    pub facts: Facts<'a>,
    /// The page cursor's place in the line: a poster's index, or past them, one of the two
    /// actions (Shuffle, then *Mark watched*).
    pub selected: Option<usize>,
}

/// What the line drew.
pub struct Shown<'a> {
    /// The whole line, for the page to scroll into view.
    pub rect: Rect,
    /// Each poster's response, in order: the page's clicks, menus and keyboard.
    pub posters: Vec<Response>,
    pub clicked: Option<&'a BaseItemDto>,
    pub shuffle: bool,
    pub mark_watched: bool,
}

impl<'a> SeasonLine<'a> {
    /// Draws the line at the `Ui`'s next place.
    pub fn show(self, ui: &mut Ui, images: &mut ImageCache) -> Shown<'a> {
        let tokens = theme::tokens_of(ui);
        let left = ui.cursor().min.x;
        let top = ui.cursor().min.y;
        let width = ui.available_width();
        let name_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "xs")));
        let block_h = POSTER_H + NAME_GAP + name_h;
        let facts_name_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "2xl")));
        let facts_line_h = ui.fonts_mut(|fonts| fonts.row_height(&text::font(ui, "sm")));
        let facts_base_h = NAME_TOP + facts_name_h + LINE_GAP + facts_line_h + PROGRESS_GAP + 4.;
        let actions_w = button::frosted_width(ui, &tr!("item-mark-watched"))
            + ACTION_GAP
            + button::frosted_width(ui, &tr!("item-shuffle"));
        let rail_needed = match self.seasons.is_empty() {
            true => 0.,
            false => self.seasons.len() as f32 * (POSTER_W + GAP) - GAP + 2. * RING_ROOM,
        };
        let beside = rail_needed + RULE_GAP + FACTS_MIN <= width;
        let facts_x = match beside {
            true => left + rail_needed.min(width) + RULE_GAP + FACTS_GAP,
            false => left,
        };
        // The buttons take the line's right end beside the facts where the text keeps a readable
        // width; where it wouldn't (a narrow window), they go under the line instead, so the
        // facts' line isn't cut down to a word or two.
        let text_room = (left + width - facts_x) - actions_w - ACTION_GAP;
        let beside_actions = text_room >= TEXT_MIN;
        let facts_h = facts_base_h
            + match beside_actions {
                true => 0.,
                false => ACTION_GAP + button::OVER_PICTURE,
            };
        let total_h = match beside {
            true => block_h.max(facts_h),
            false => block_h + STACK_GAP + facts_h,
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());

        // The rail: the posters, each with its name under it. Sideways scrolling only when the
        // seasons are more than the line has room for; the wheel stays the page's.
        let rail_w = match beside {
            true => rail_needed.min(width),
            false => width,
        };
        let rail = Rect::from_min_size(pos2(left, top), vec2(rail_w, block_h));
        let mut posters = Vec::with_capacity(self.seasons.len());
        let mut clicked = None;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rail)
                .layout(Layout::left_to_right(Align::Min)),
            |ui| {
                ScrollArea::horizontal()
                    .id_salt(ui.make_persistent_id("season-line"))
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                    .scroll_source(ScrollSource {
                        drag: DragScroll::Always,
                        mouse_wheel: false,
                        scroll_bar: false,
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.add_space(RING_ROOM);
                        for (index, season) in self.seasons.iter().enumerate() {
                            let open = self.open == Some(season.id.as_str());
                            let selected = self.selected == Some(index);
                            let (cell, response) = ui.allocate_exact_size(vec2(POSTER_W, block_h), Sense::click());
                            response.widget_info(|| WidgetInfo::selected(Role::Button, true, open, &season.name));
                            let poster = Rect::from_min_size(cell.min, vec2(POSTER_W, POSTER_H));
                            image::show(ui, images, poster, poster_image(season).as_ref(), Some(season), RADIUS);
                            if !open {
                                ui.painter().rect_filled(
                                    poster,
                                    CornerRadius::same(RADIUS),
                                    tokens.backdrop_top.gamma_multiply(0.35),
                                );
                            }
                            if response.is_pointer_button_down_on() {
                                image::dim(ui, poster, RADIUS);
                            }
                            if open {
                                ui.painter().rect_stroke(
                                    poster.expand(RING),
                                    CornerRadius::same(RADIUS + RING.ceil() as u8),
                                    Stroke::new(RING, tokens.brand),
                                    StrokeKind::Inside,
                                );
                            } else if selected {
                                focus::ring(ui, poster, RADIUS as f32, focus::Place::Inside);
                            }
                            // The name, centred under the poster and cut to its width.
                            let color = match open {
                                true => tokens.brand,
                                false => tokens.ink_muted,
                            };
                            let mut job = egui::text::LayoutJob::single_section(
                                season.name.clone(),
                                egui::TextFormat::simple(text::font(ui, "xs"), color),
                            );
                            job.wrap.max_width = POSTER_W;
                            job.wrap.max_rows = 1;
                            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                            ui.painter().galley(
                                pos2(cell.center().x - galley.size().x / 2., poster.bottom() + NAME_GAP),
                                galley,
                                color,
                            );
                            if response.clicked() {
                                clicked = Some(season);
                            }
                            if selected {
                                // A key brought the cursor here: its poster scrolls into the
                                // rail's view, while the scroll area is still laying out (a
                                // reveal asked for after it closes would be the page's).
                                response.scroll_to_me(None);
                            }
                            posters.push(response);
                        }
                    });
            },
        );

        // The facts: at the rail's right end, or under the rail when it left no room.
        let facts_y = match beside {
            true => top,
            false => top + block_h + STACK_GAP,
        };
        if beside {
            ui.painter().vline(
                facts_x - FACTS_GAP,
                (top + NAME_TOP)..=(top + RULE_BOTTOM),
                Stroke::new(1., tokens.surface_border),
            );
        }
        // The buttons take the line's right end beside the facts, or the facts' last row where
        // they wouldn't leave the text room.
        let actions_y = facts_y
            + match beside_actions {
                true => ACTIONS_TOP,
                false => facts_h - button::OVER_PICTURE,
            };
        let actions_x = left + width - actions_w;
        let text_w = match beside_actions {
            true => (actions_x - ACTION_GAP - facts_x).max(60.),
            false => (left + width - facts_x).max(60.),
        };
        let name = one_line(ui, self.facts.name, "2xl", tokens.ink, text_w);
        let name_rect = Rect::from_min_size(pos2(facts_x, facts_y + NAME_TOP), name.size());
        ui.painter().galley(name_rect.min, name, tokens.ink);
        let line_top = name_rect.bottom() + LINE_GAP;
        let line = one_line(ui, &self.facts.line, "sm", tokens.ink_muted, text_w);
        let line_rect = Rect::from_min_size(pos2(facts_x, line_top), line.size());
        ui.painter().galley(line_rect.min, line, tokens.ink_muted);
        if let Some(fraction) = self.facts.progress {
            let bar = Rect::from_min_size(
                pos2(facts_x, line_rect.bottom() + PROGRESS_GAP),
                vec2(PROGRESS_W.min(left + width - facts_x), 4.),
            );
            // The season's page is plainly the theme's, not a picture: its track is the surface's
            // own border, so the bar reads in the light theme too.
            progress::paint(ui, bar, fraction, tokens.surface_border, tokens.brand);
        }
        // What the facts say, for a reader: the season and its line as one label.
        let facts = Rect::from_min_max(pos2(facts_x, facts_y), pos2(left + width, facts_y + facts_h));
        let label = match self.facts.line.is_empty() {
            true => self.facts.name.to_owned(),
            false => format!("{} · {}", self.facts.name, self.facts.line),
        };
        hero::painted_label(ui, facts, &label, "season facts");

        let shuffle = ringed(self.selected, self.seasons.len());
        let mark = ringed(self.selected, self.seasons.len() + 1);
        let mut pressed = (false, false);
        let row = Rect::from_min_size(pos2(actions_x, actions_y), vec2(actions_w, button::OVER_PICTURE));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(row)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = ACTION_GAP;
                pressed.1 = button::frosted(ui, ICON_CHECK, &tr!("item-mark-watched"), mark).clicked();
                pressed.0 = button::frosted(ui, ICON_SHUFFLE, &tr!("item-shuffle"), shuffle).clicked();
            },
        );
        // A child `Ui` (the rail's and the buttons') leaves the parent's cursor at its own
        // bottom, which is above the line's end: put it back there, so the page goes on under
        // the whole line.
        let end = top + total_h;
        let drawn_to = ui.cursor().min.y;
        if drawn_to < end {
            ui.add_space(end - drawn_to);
        }
        Shown {
            rect,
            posters,
            clicked,
            shuffle: pressed.0,
            mark_watched: pressed.1,
        }
    }
}

/// The facts' title: the season's name, drawn as one line.
fn one_line(ui: &Ui, text: &str, style: &str, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job =
        egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(text::font(ui, style), color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    job.wrap.max_rows = 1;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Whether the page's cursor is on the action at `index`.
fn ringed(selected: Option<usize>, index: usize) -> bool {
    selected == Some(index)
}
