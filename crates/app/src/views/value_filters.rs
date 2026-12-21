//! The library's genres and tags popover, hung from the toolbar's pill: a search box, the
//! filters chosen so far, and every genre and tag as a pill. A click on a pill includes its value,
//! a second excludes it, a third, or a right click, lets it go. Items with every included genre and tag show
//! (the two kinds must both match), and items with any excluded value are left out, whatever
//! else they have. Each click reloads the grid behind the popover.
//!
//! With touch it opens as a sheet from the bottom ([`popup::OnTouch::Sheet`]), as every phone menu
//! does.
//!
//! The search box takes the keyboard while the popover is open: typing narrows the pills, Up
//! and Down move a highlight through them, Enter cycles the highlighted one, and Esc or a click
//! outside closes it (egui's popup). The popover's open state is egui's popup memory, so
//! `keys::egui_wants_keys` leaves the keyboard to it.

use egui::{Align, Id, Key, Modifiers, RectAlign, Response, ScrollArea, Ui, vec2};
use egui_material_icons::icons::ICON_SEARCH;
use tabbyfin_core::library::{chosen, matching, set_off};
pub use tabbyfin_core::library::{cycle, mark};

use crate::config::LibraryView;
use crate::i18n::tr;
use crate::keyboard::Kind;
use crate::views::library::{FilterValues, ValueKind};
use crate::widgets::pill::{self, Mark};
use crate::widgets::popup;
use crate::widgets::{field, label};

/// The popover's width.
const WIDTH: f32 = 380.;
/// How tall the pills may get before they scroll.
const LIST_MAX_H: f32 = 320.;
/// The room between pills, across and down.
const PILL_GAP: f32 = 6.;
/// The room around the popover's contents, inside the panel's own padding.
const PAD: f32 = 8.;

/// The popover's own state, kept by the page between frames.
#[derive(Default)]
pub struct ValueFilters {
    /// What the search box holds; cleared each time the popover opens.
    search: String,
    /// Index into the pills the search leaves, for the keyboard.
    highlighted: Option<usize>,
    /// Put the keyboard in the search box on the next frame.
    focus_search: bool,
    /// Up or Down moved the highlight: bring it on screen.
    scroll_to_highlight: bool,
}

impl ValueFilters {
    fn id() -> Id {
        Id::unique("library_value_filters")
    }

    pub fn is_open(ctx: &egui::Context) -> bool {
        egui::Popup::is_id_open(ctx, Self::id())
    }

    /// Opens the popover with an empty search box holding the keyboard. With touch the box waits
    /// for a tap: the soft keyboard would come up over the pills before anyone asked to search.
    pub fn open(&mut self, ctx: &egui::Context) {
        *self = Self {
            focus_search: !crate::layout::touch(ctx),
            ..Default::default()
        };
        egui::Popup::open_id(ctx, Self::id());
        ctx.request_repaint();
    }

    /// What clicking its button does.
    pub fn toggle(&mut self, ctx: &egui::Context) {
        if Self::is_open(ctx) {
            egui::Popup::close_id(ctx, Self::id());
        } else {
            self.open(ctx);
        }
    }

    /// Draws the popover hung from `anchor` while it's open. `values` is what the library offers
    /// and `view` what's chosen; a click changes `view` and returns true.
    pub fn show(&mut self, anchor: &Response, values: &FilterValues, view: &mut LibraryView) -> bool {
        let mut cycled: Option<(ValueKind, String, bool)> = None;
        let title = tr!("library-filter-values");
        let touch = popup::OnTouch::Sheet(Some(&title));
        popup::panel(Self::id(), anchor, RectAlign::BOTTOM_START, WIDTH, touch, |ui| {
            // A frame, not a `horizontal`, which would cap the scroll area's room at one row.
            egui::Frame::new()
                .inner_margin(egui::Margin::same(PAD as i8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    cycled = self.contents(ui, values, view);
                });
        });
        apply(&anchor.ctx, view, cycled)
    }

    /// The popover's contents: its search box, the chosen pills and every genre and tag as a
    /// pill, as tall as it may get.
    fn contents(
        &mut self,
        ui: &mut Ui,
        values: &FilterValues,
        view: &LibraryView,
    ) -> Option<(ValueKind, String, bool)> {
        let mut cycled = None;
        let shown = matching(values, &self.search);

        // The search box keeps the keyboard; the popover reads the keys it moves the pills with.
        let (up, down, enter) = ui.input_mut(|input| {
            (
                input.consume_key(Modifiers::NONE, Key::ArrowUp),
                input.consume_key(Modifiers::NONE, Key::ArrowDown),
                input.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if up || down {
            self.highlighted = popup::step(self.highlighted, if down { 1 } else { -1 }, shown.len());
            self.scroll_to_highlight = true;
        }
        if enter && let Some((kind, value)) = self.highlighted.and_then(|index| shown.get(index)) {
            cycled = Some((*kind, value.clone(), false));
        }

        if self.search_box(ui) {
            // A different search: the highlight starts over.
            self.highlighted = None;
        }
        self.highlighted = self.highlighted.filter(|&index| index < shown.len());

        let chosen = chosen(view);
        if !chosen.is_empty() {
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(PILL_GAP, PILL_GAP);
                for (kind, value, mark) in &chosen {
                    let response = pill::filter(ui, value, *mark, false);
                    if response.clicked() || excludes(&response) {
                        cycled = Some((*kind, value.clone(), excludes(&response)));
                    }
                }
            });
        }

        ui.add_space(12.);
        let list = ScrollArea::vertical().max_height(LIST_MAX_H);
        list.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if shown.is_empty() {
                let message = tr!("library-values-none-match", search = self.search.trim());
                ui.label(label::muted(ui, message));
                return;
            }
            let mut index = 0;
            for (kind, title) in [
                (ValueKind::Genre, tr!("library-values-genres")),
                (ValueKind::Tag, tr!("library-values-tags")),
            ] {
                let group: Vec<&String> = shown
                    .iter()
                    .filter(|(k, _)| *k == kind)
                    .map(|(_, value)| value)
                    .collect();
                if group.is_empty() {
                    continue;
                }
                if index > 0 {
                    ui.add_space(12.);
                }
                ui.label(label::overline(ui, &title));
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(PILL_GAP, PILL_GAP);
                    for value in group {
                        let highlighted = self.highlighted == Some(index);
                        let response = pill::filter(ui, value, mark(view, kind, value), highlighted);
                        if response.clicked() || excludes(&response) {
                            cycled = Some((kind, value.clone(), excludes(&response)));
                            self.highlighted = Some(index);
                        }
                        if highlighted && self.scroll_to_highlight {
                            response.scroll_to_me(Some(Align::Center));
                            self.scroll_to_highlight = false;
                        }
                        index += 1;
                    }
                });
            }
        });

        ui.add_space(10.);
        let hint = if crate::layout::touch(ui.ctx()) {
            tr!("library-values-hint-touch")
        } else {
            tr!("library-values-hint-mouse")
        };
        ui.label(label::note(ui, hint));
        cycled
    }

    /// The search box: the cozy field, with its icon inside the left padding as the top bar's
    /// and Settings' have it. Returns whether its text changed.
    fn search_box(&mut self, ui: &mut Ui) -> bool {
        let edit = field::with_leading(
            ui,
            Self::id().with("search"),
            &mut self.search,
            &tr!("library-values-find"),
        );
        let response = ui.add(edit);
        field::shown(&response, Kind::Search);
        if std::mem::take(&mut self.focus_search) {
            response.request_focus();
        }
        field::leading(ui, &response, ICON_SEARCH);
        response.changed()
    }
}

/// Carries out a tap on a pill (`release`: a long press or right click, letting it go). Returns
/// whether anything changed.
fn apply(ctx: &egui::Context, view: &mut LibraryView, cycled: Option<(ValueKind, String, bool)>) -> bool {
    let Some((kind, value, release)) = cycled else {
        return false;
    };
    if release {
        set_off(view, kind, &value);
    } else {
        cycle(view, kind, &value);
    }
    // The chosen pills above the list come and go: the panel sizes itself again next frame.
    ctx.request_repaint();
    true
}

/// How many genres and tags are chosen, included or excluded.
pub fn chosen_count(view: &LibraryView) -> usize {
    view.genres.len() + view.tags.len() + view.exclude_genres.len() + view.exclude_tags.len()
}

/// What the toolbar's button says: what's chosen, or what it's for.
pub fn summary(view: &LibraryView) -> String {
    let chosen = chosen(view);
    match chosen.as_slice() {
        [] => tr!("library-filter-values"),
        [one] => describe(one),
        [one, two] => tr!("library-values-two", first = describe(one), second = describe(two)),
        many => tr!("library-values-count", count = many.len()),
    }
}

fn describe((_, value, mark): &(ValueKind, String, Mark)) -> String {
    match mark {
        Mark::Excluded => tr!("library-values-not", value = value.as_str()),
        _ => value.clone(),
    }
}

/// Whether a pill's value is let go: a right click, or a long press with touch.
fn excludes(response: &egui::Response) -> bool {
    response.secondary_clicked() || response.long_touched()
}

#[cfg(test)]
mod tests {
    use super::summary;
    use crate::config::LibraryView;

    #[test]
    fn the_button_says_whats_chosen() {
        let mut view = LibraryView::default();
        assert_eq!(summary(&view), "Genres and tags");
        view.genres.push("Comedy".to_owned());
        view.exclude_tags.push("4K".to_owned());
        assert_eq!(summary(&view), "Comedy, Not 4K");
        view.tags.push("Kids".to_owned());
        assert_eq!(summary(&view), "3 filters");
    }
}
