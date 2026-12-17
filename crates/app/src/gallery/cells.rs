//! Every widget module's live example. Each cell is a small page of its own: real widget calls
//! wired to the gallery's demo state, with fabricated data where a server would normally answer.

use std::time::Duration;

use egui::{Align, Align2, Color32, Frame, Id, Layout, Margin, Rect, RichText, Sense, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::icons::{
    ICON_ARROW_BACK, ICON_AUDIOTRACK, ICON_CHECK, ICON_CLOSE, ICON_CLOSED_CAPTION, ICON_DOWNLOAD, ICON_FAVORITE,
    ICON_MORE_VERT, ICON_PAUSE, ICON_PLAY_ARROW, ICON_SEARCH, ICON_SKIP_NEXT, ICON_SUBTITLES, ICON_TUNE,
    ICON_VISIBILITY, ICON_VISIBILITY_OFF, ICON_WATCH_LATER,
};
use player::{Cue, Cues};

use crate::config::{SubtitleColor, SubtitleStyle};
use crate::theme::{self, SPACE, over_video, text};
use crate::widgets::track_picker::Track;
use crate::widgets::{
    avatar, avatar_row, backdrop, badge, button, card, code, countdown_pill, dialog, episode_card, field, focus, hero,
    image, label, list_row, mascot, media_row, menu, pill, popup, progress, prompt, round_button, season_line,
    segmented, select, sheet, shelf, state, stepper, subtitles, surface, tabs, text as card_text, toggle, track_picker,
};

use super::Gallery;
use super::state::{control_colours, over_video_round};

/// The dialog's stable id.
pub(super) fn dialog_id() -> Id {
    Id::unique("gallery-dialog")
}

/// The sheet's stable id.
pub(super) fn sheet_id() -> Id {
    Id::unique("gallery-sheet")
}

impl Gallery {
    /// Draws the live example for one widget module.
    pub(super) fn render_cell(&mut self, ui: &mut Ui, module: &str) {
        match module {
            "avatar" => self.avatar_cell(ui),
            "avatar_row" => self.avatar_row_cell(ui),
            "backdrop" => self.backdrop_cell(ui),
            "badge" => self.badge_cell(ui),
            "button" => self.button_cell(ui),
            "card" => self.card_cell(ui),
            "code" => self.code_cell(ui),
            "countdown_pill" => self.countdown_pill_cell(ui),
            "dialog" => self.dialog_cell(ui),
            "episode_card" => self.episode_card_cell(ui),
            "field" => self.field_cell(ui),
            "focus" => self.focus_cell(ui),
            "hero" => self.hero_cell(ui),
            "image" => self.image_cell(ui),
            "label" => self.label_cell(ui),
            "list_row" => self.list_row_cell(ui),
            "mascot" => self.mascot_cell(ui),
            "media_row" => self.media_row_cell(ui),
            "menu" => self.menu_cell(ui),
            "pill" => self.pill_cell(ui),
            "popup" => self.popup_cell(ui),
            "progress" => self.progress_cell(ui),
            "prompt" => self.prompt_cell(ui),
            "round_button" => self.round_button_cell(ui),
            "season_line" => self.season_line_cell(ui),
            "segmented" => self.segmented_cell(ui),
            "select" => self.select_cell(ui),
            "sheet" => self.sheet_cell(ui),
            "shelf" => self.shelf_cell(ui),
            "state" => self.state_cell(ui),
            "stepper" => self.stepper_cell(ui),
            "subtitles" => self.subtitles_cell(ui),
            "surface" => self.surface_cell(ui),
            "tabs" => self.tabs_cell(ui),
            "text" => self.text_cell(ui),
            "toggle" => self.toggle_cell(ui),
            "track_picker" => self.track_picker_cell(ui),
            "video" => self.video_cell(ui),
            other => {
                ui.label(label::muted(
                    ui,
                    format!("No live example has been registered for widgets/{other}.rs yet."),
                ));
            }
        }
    }

    /// The dialog and sheet layers, drawn at the root of the gallery after the page scroll.
    pub(super) fn overlays(&mut self, ctx: &egui::Context) {
        if self.demo.dialog_open {
            let movie_name = self.sample.movie.name.clone();
            let mut saved = false;
            let modal = dialog::show(
                ctx,
                dialog_id(),
                440.,
                "Gallery dialog",
                Some("A modal over the page with a heading, body and actions."),
                |ui| {
                    ui.label(label::muted(
                        ui,
                        "A dialog's body is whatever its page passes: a form, a list, a warning.",
                    ));
                    ui.add_space(surface::GAP_FIELD);
                    surface::notice(ui, surface::Kind::Info, "Mounted with dialog::show.");
                    ui.add_space(surface::GAP_FIELD);
                    list_row::ListRow::new(&movie_name)
                        .sunk()
                        .detail(Some("in the dialog"))
                        .no_hover()
                        .show(ui);
                    dialog::buttons(ui, |ui| {
                        if dialog::main(ui, "Save", button::State::Ready).clicked() {
                            saved = true;
                            ui.close();
                        }
                        dialog::cancel(ui);
                    });
                },
            );
            if saved {
                self.demo.dialog_saved += 1;
            }
            self.demo.dialog_open = dialog::keep_open(&modal, false);
        }

        if egui::Popup::is_id_open(ctx, sheet_id()) {
            let mut picked: Option<&'static str> = None;
            let _ = sheet::show(ctx, sheet_id(), Some("Sheet example"), 8., 16., |ui| {
                for name in ["Play from start", "Add to favourites", "Remove from list"] {
                    let row = list_row::ListRow::new(name)
                        .sunk()
                        .no_hover()
                        .leading(list_row::Leading::Icon(
                            match name {
                                "Play from start" => ICON_PLAY_ARROW,
                                "Add to favourites" => ICON_FAVORITE,
                                _ => ICON_CLOSE,
                            },
                            theme::tokens_of(ui).ink_muted,
                        ))
                        .show(ui);
                    if row.row.clicked() {
                        picked = Some(name);
                    }
                }
            });
            if let Some(name) = picked {
                self.demo.sheet_pick = Some(name.to_owned());
                egui::Popup::close_id(ctx, sheet_id());
            }
            self.demo.sheet_open = egui::Popup::is_id_open(ctx, sheet_id());
        }
    }

    fn avatar_cell(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for name in ["dev", "ana", "bo", "Mira Vale", ""] {
                ui.vertical(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(52., 52.), Sense::hover());
                    avatar::paint(ui, rect.center(), 24., name);
                    ui.label(label::note(ui, if name.is_empty() { "empty" } else { name }));
                });
            }
        });
        let tokens = theme::tokens_of(ui);
        ui.label(label::note(
            ui,
            format!(
                "Stable pastel from the name; avatar::colour(\"dev\") = {:?}",
                avatar::colour(tokens, "dev")
            ),
        ));
    }

    fn avatar_row_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        let group = ["ana", "bo", "dev"];
        let join = avatar_row::AvatarRow::new(&group, "Movie night", "ana and bo · Playing", "Join Movie night")
            .status(tokens.success)
            .action("Join")
            .focus(button::Focus::Skip)
            .show(ui, true);
        if join.row.clicked() {
            self.demo.avatar_row_presses += 1;
        }
        let account = avatar_row::AvatarRow::new(&["dev"], "dev", "Jellyfin · signed in", "dev account")
            .remove("Remove account")
            .show(ui, true);
        if account.remove.map(|remove| remove.clicked()).unwrap_or(false) {
            self.demo.avatar_row_presses += 1;
        }
        avatar_row::AvatarRow::new(&["Mira Vale"], "Mira Vale", "Captain", "Mira Vale")
            .status(tokens.info)
            .show(ui, false);
        avatar_row::person(ui, "dev", Some("you"));
        avatar_row::person(ui, "ana", None);
        ui.label(label::note(
            ui,
            format!("Row presses: {}", self.demo.avatar_row_presses),
        ));
    }

    fn backdrop_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        let width = ui.available_width().min(280.);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 88.), Sense::hover());
        let inner = rect.shrink(1.);
        backdrop::fill(ui.painter(), inner, tokens);
        backdrop::glow(ui.painter(), inner.center(), 76., tokens);
        let gradient = Rect::from_min_size(
            pos2(inner.left() + 10., inner.bottom() - 20.),
            vec2(inner.width() - 20., 8.),
        );
        ui.painter()
            .add(backdrop::gradient(gradient, tokens.brand, tokens.surface_border));
        let horizontal = Rect::from_min_size(
            pos2(inner.left() + 10., inner.top() + 12.),
            vec2(inner.width() - 20., 8.),
        );
        ui.painter()
            .add(backdrop::horizontal(horizontal, tokens.brand, Color32::TRANSPARENT));
        ui.label(label::note(ui, "fill, glow, gradient and horizontal"));

        let (swatch, _) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
        ui.painter().rect_filled(swatch, 8, tokens.brand);
        ui.painter()
            .add(backdrop::fade_into(swatch, ui.max_rect(), 0.25, tokens));
        let (wash, _) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
        ui.painter().rect_filled(wash, 8, tokens.brand);
        ui.painter()
            .add(backdrop::wash(wash, ui.max_rect(), 0.35, 0.65, tokens));
        ui.label(label::note(ui, "fade_into and wash"));
    }

    fn badge_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        ui.horizontal_wrapped(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(128., 76.), Sense::hover());
            ui.painter().rect_filled(rect, image::RADIUS, tokens.inset_hover);
            badge::check(ui, rect);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    for colour in [tokens.success, tokens.warning, tokens.danger] {
                        badge::dot(ui, colour);
                    }
                });
                badge::label(ui, "Transcoding", over_video::SURFACE_SUBTLE, over_video::FOREGROUND);
            });
        });
        let (rect, _) = ui.allocate_exact_size(vec2(60., 16.), Sense::hover());
        badge::dot_at(ui, rect.center(), badge::DOT_SMALL, tokens.info);
        ui.label(label::note(ui, "check on a picture, status dots and badge::label"));
    }

    fn button_cell(&mut self, ui: &mut Ui) {
        let width = ui.available_width().min(230.);
        if button::brand(ui, "Press brand", width, button::State::Ready, button::Focus::Tab).clicked() {
            self.demo.button_presses += 1;
        }
        ui.horizontal_wrapped(|ui| {
            if button::quiet(ui, "Quiet", 108., button::State::Ready, button::Focus::Tab).clicked() {
                self.demo.button_presses += 1;
            }
            if button::quiet_danger(ui, "Leave group", 122., button::State::Ready, button::Focus::Tab).clicked() {
                self.demo.button_presses += 1;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if button::danger(ui, "Delete", 108., button::State::Ready, button::Focus::Tab).clicked() {
                self.demo.button_presses += 1;
            }
            button::quiet(ui, "Disabled", 108., button::State::Disabled, button::Focus::Skip);
            button::quiet(ui, "Loading…", 108., button::State::Loading, button::Focus::Skip);
        });
        ui.horizontal_wrapped(|ui| {
            if button::subtle(ui, "Subtle aside").clicked() {
                self.demo.button_presses += 1;
            }
            if button::link(ui, "All movies", "base").clicked() {
                self.demo.button_presses += 1;
            }
            if button::text(ui, "Clear filters", true).clicked() {
                self.demo.button_presses += 1;
            }
            button::text(ui, "Disabled text", false);
        });
        let tokens = theme::tokens_of(ui);
        let focused = button::quiet(ui, "Focus ring", 126., button::State::Ready, button::Focus::Tab);
        focus::ring(ui, focused.rect, tokens.radius_control as f32, focus::Place::Outside);
        if focused.clicked() {
            self.demo.button_presses += 1;
        }
        ui.add_space(SPACE.xs);
        Frame::new()
            .fill(tokens.inset)
            .corner_radius(tokens.radius_control)
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if button::frosted(ui, ICON_SEARCH, "Details", false).clicked() {
                        self.demo.button_presses += 1;
                    }
                    let on = self.demo.round_favorite_on;
                    if button::frosted_round(ui, ICON_FAVORITE, "Favorite", 40., 20., Some(on), false).clicked() {
                        self.demo.round_favorite_on = !on;
                        self.demo.button_presses += 1;
                    }
                    button::frosted_round_disabled(ui, ICON_WATCH_LATER, "Watch later", 40., 20.);
                });
            });
        if button::brand_wide(
            ui,
            ICON_PLAY_ARROW,
            "Resume",
            Some("1h 12m left"),
            Some(0.42),
            width,
            false,
        )
        .clicked()
        {
            self.demo.button_presses += 1;
        }
        ui.label(label::note(ui, format!("Button presses: {}", self.demo.button_presses)));
    }

    fn card_cell(&mut self, ui: &mut Ui) {
        let movies = self.sample.movies.clone();
        let person = self.sample.person.clone();
        let person_second = self.sample.person_second.clone();
        let chapter = self.sample.chapter.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE.md, SPACE.md);
            let poster = card::poster_scaled(ui, &mut self.images, &movies[0], 0.85, self.demo.card_selected);
            if poster.clicked() {
                self.demo.card_selected = !self.demo.card_selected;
                self.demo.card_presses += 1;
            }
            let _ = card::landscape(ui, &mut self.images, &movies[1], false);
            let _ = card::landscape_left(ui, &mut self.images, &movies[2], 0.8, false);
            let _ = card::person_round(ui, &mut self.images, &person, 64., false);
            let _ = card::person_round(ui, &mut self.images, &person_second, 64., false);
            card::chapter_without_image(ui, 0, &chapter, false);
            card::placeholder_scaled(ui, 0.6);
        });
        ui.label(label::note(
            ui,
            format!(
                "Fabricated items with no server pictures; poster selected: {} (presses {})",
                self.demo.card_selected, self.demo.card_presses
            ),
        ));
    }

    fn code_cell(&mut self, ui: &mut Ui) {
        code::show(ui, "A1B2C3D4");
        ui.label(label::note(
            ui,
            "The copy button copies the code and shows a check mark.",
        ));
    }

    fn countdown_pill_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        Frame::new()
            .fill(over_video::BACKDROP)
            .corner_radius(tokens.radius_control)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let colours = countdown_pill::Colours {
                    fill: over_video::BRAND,
                    hover: over_video::BRAND_HOVER,
                    ink: over_video::BRAND_FOREGROUND,
                    track: over_video::BRAND_TRACK,
                };
                if countdown_pill::show(
                    ui,
                    "Skip intro",
                    ICON_SKIP_NEXT,
                    Some(self.demo.countdown_fraction),
                    colours,
                )
                .clicked()
                {
                    self.demo.countdown_presses += 1;
                    self.demo.countdown_fraction = if self.demo.countdown_fraction > 0.2 {
                        self.demo.countdown_fraction - 0.2
                    } else {
                        1.0
                    };
                }
                ui.add_space(SPACE.sm);
                let mapped = countdown_pill::progress(3.0, 0.0, 5.0);
                ui.label(
                    RichText::new(format!(
                        "Sample ring {:.2}; progress(3, 0, 5) = {:.2}; presses {}",
                        self.demo.countdown_fraction, mapped, self.demo.countdown_presses
                    ))
                    .font(text::font(ui, "xs"))
                    .color(over_video::MUTED_FOREGROUND),
                );
            });
    }

    fn dialog_cell(&mut self, ui: &mut Ui) {
        if button::brand(
            ui,
            "Open dialog",
            ui.available_width().min(220.),
            button::State::Ready,
            button::Focus::Tab,
        )
        .clicked()
        {
            self.demo.dialog_open = true;
        }
        ui.label(label::note(
            ui,
            format!(
                "Modal mounted at the root; saved {}×, open: {}",
                self.demo.dialog_saved, self.demo.dialog_open
            ),
        ));
    }

    fn episode_card_cell(&mut self, ui: &mut Ui) {
        let episodes = self.sample.episodes.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = episode_card::GAP;
            for (index, episode) in episodes.iter().enumerate() {
                let shown = episode_card::show(
                    ui,
                    &mut self.images,
                    episode_card::EpisodeCard {
                        episode,
                        width: 260.,
                        next: index == 1,
                        selected: index == 2,
                    },
                );
                if shown.card.clicked() {
                    self.demo.card_presses += 1;
                }
                if index == 1 && shown.play.is_some_and(|play| play.clicked()) {
                    self.demo.episode_play_presses += 1;
                }
            }
        });
        ui.label(label::note(
            ui,
            format!(
                "watched, next with play disc, selected ring; play presses {}",
                self.demo.episode_play_presses
            ),
        ));
    }

    fn field_cell(&mut self, ui: &mut Ui) {
        let width = ui.available_width().min(280.);
        field::label(ui, "Username");
        ui.add(field::single_line(
            ui,
            ui.make_persistent_id("gallery-field-name"),
            &mut self.demo.name,
            "Type a name",
        ));
        field::label(ui, "Password");
        let visible = self.demo.password_visible;
        let edit = field::with_trailing(
            ui,
            ui.make_persistent_id("gallery-field-password"),
            &mut self.demo.password,
            "Password",
        );
        let edit = if visible { edit } else { edit.password(true) };
        let password = ui.add(edit);
        let eye = if visible { ICON_VISIBILITY_OFF } else { ICON_VISIBILITY };
        let eye_label = if visible { "Hide password" } else { "Show password" };
        if field::trailing(ui, &password, eye, eye_label, true).clicked() {
            self.demo.password_visible = !self.demo.password_visible;
        }
        field::label(ui, "Token");
        let token = ui.add(field::with_trailing(
            ui,
            ui.make_persistent_id("gallery-field-token"),
            &mut self.demo.token,
            "Token",
        ));
        field::trailing(ui, &token, ICON_VISIBILITY, "Show token", false);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
        let cleared = field::search(
            ui,
            ui.make_persistent_id("gallery-field-search"),
            rect,
            &mut self.demo.search_inline,
            "Search inline",
            &field::SEARCH_INLINE,
        );
        if cleared.cleared {
            self.demo.search_inline.clear();
            cleared.response.request_focus();
        }
        ui.label(label::note(
            ui,
            format!(
                "Name: {}; password {}; inline search: {}",
                if self.demo.name.is_empty() {
                    "empty"
                } else {
                    &self.demo.name
                },
                if self.demo.password_visible { "shown" } else { "hidden" },
                if self.demo.search_inline.is_empty() {
                    "empty"
                } else {
                    &self.demo.search_inline
                }
            ),
        ));
    }

    fn focus_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        ui.horizontal_wrapped(|ui| {
            for (name, place) in [("Outside", focus::Place::Outside), ("Inside", focus::Place::Inside)] {
                ui.vertical(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(146., 38.), Sense::hover());
                    ui.painter().rect_filled(rect, tokens.radius_control, tokens.inset);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        name,
                        text::font(ui, "sm"),
                        tokens.ink,
                    );
                    focus::ring(ui, rect, tokens.radius_control as f32, place);
                    ui.label(label::note(ui, name));
                });
            }
        });
        let response = ui.add(egui::Button::new("Ring an egui widget"));
        focus::ring_widget(ui, &response);
        ui.label(label::note(ui, "focus::ring_widget on an egui Button"));
    }

    fn hero_cell(&mut self, ui: &mut Ui) {
        let movie = self.sample.movie.clone();
        let height = 300.;
        let mut pressed = false;
        let _ = hero::Hero::new(&movie, height)
            .overline("Continue watching")
            .tail(hero::genres(&movie, 2))
            .progress(0.42)
            .show(ui, &mut self.images, |ui| {
                if button::brand_note(ui, ICON_PLAY_ARROW, "Resume", Some("1h 12m left"), false).clicked() {
                    pressed = true;
                }
                if button::frosted(ui, ICON_SEARCH, "Details", false).clicked() {
                    pressed = true;
                }
            });
        if pressed {
            self.demo.hero_presses += 1;
        }
        ui.label(label::note(
            ui,
            format!(
                "Sample movie without server artwork; action presses {}",
                self.demo.hero_presses
            ),
        ));
    }

    fn image_cell(&mut self, ui: &mut Ui) {
        let frame = self.frames.first().cloned();
        let second = self.frames.get(2).cloned();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE.md, SPACE.md);
            if let Some(frame) = &frame {
                let (rect, _) = ui.allocate_exact_size(vec2(112., 168.), Sense::hover());
                image::texture(ui, rect, frame, image::RADIUS);
                ui.vertical(|ui| {
                    let (landscape, _) = ui.allocate_exact_size(vec2(184., 108.), Sense::hover());
                    image::texture(ui, landscape, frame, image::RADIUS);
                    ui.label(label::note(ui, "generated poster and landscape"));
                });
            }
            if let Some(second) = &second {
                let (rect, _) = ui.allocate_exact_size(vec2(140., 84.), Sense::hover());
                image::texture(ui, rect, second, image::RADIUS);
                image::dim(ui, rect, image::RADIUS);
                ui.label(label::note(ui, "dimmed under the pointer"));
            }
        });
    }

    fn label_cell(&mut self, ui: &mut Ui) {
        ui.vertical(|ui| {
            ui.label(label::page_title(ui, "Page title"));
            ui.label(label::heading(ui, "Section heading"));
            ui.label(label::title(ui, "Panel title"));
            ui.label(label::muted(ui, "Muted secondary line"));
            ui.label(label::note(ui, "A small muted note under an item"));
            ui.label(label::overline(ui, "Overline"));
        });
    }

    fn list_row_cell(&mut self, ui: &mut Ui) {
        let sunk = list_row::ListRow::new("A sunk list row")
            .sunk()
            .leading(list_row::Leading::Number(1))
            .detail(Some("12 items"))
            .show(ui);
        if sunk.row.clicked() {
            self.demo.list_clicks += 1;
        }
        let playing = list_row::ListRow::new("Playing now")
            .compact()
            .leading(list_row::Leading::Playing)
            .detail(Some("1:42"))
            .highlighted(false)
            .show(ui);
        if playing.row.clicked() {
            self.demo.list_clicks += 1;
        }
        list_row::block(ui, |ui| {
            let first = list_row::ListRow::new("Sintel")
                .compact()
                .leading(list_row::Leading::Number(2))
                .handles(list_row::Handles { up: false, down: true }, "Remove from queue")
                .highlighted(self.demo.list_highlighted)
                .show(ui);
            if let Some(handle) = first.handle {
                self.demo.list_handle = Some(handle);
            }
            if first.row.clicked() {
                self.demo.list_highlighted = !self.demo.list_highlighted;
                self.demo.list_clicks += 1;
            }
            let second = list_row::ListRow::new("Tears of Steel")
                .compact()
                .leading(list_row::Leading::Number(3))
                .handles(list_row::Handles { up: true, down: false }, "Remove from queue")
                .show(ui);
            if let Some(handle) = second.handle {
                self.demo.list_handle = Some(handle);
            }
            if second.row.clicked() {
                self.demo.list_clicks += 1;
            }
        });
        let ringed = list_row::ListRow::new("A ringed row")
            .sunk()
            .ringed(true)
            .compact()
            .show(ui);
        if ringed.row.clicked() {
            self.demo.list_clicks += 1;
        }
        ui.label(label::note(
            ui,
            format!("Clicks: {}; handle: {:?}", self.demo.list_clicks, self.demo.list_handle),
        ));
    }

    fn mascot_cell(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE.md;
            ui.vertical(|ui| {
                mascot::loader(ui, 72.);
                ui.label(label::note(ui, "loader"));
            });
            ui.vertical(|ui| {
                mascot::confused(ui, 72.);
                ui.label(label::note(ui, "confused"));
            });
            ui.vertical(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(72., 72.), Sense::hover());
                mascot::watching(
                    ui,
                    rect,
                    mascot::Watch {
                        look_at: None,
                        eyes_shut: self.demo.mascot_shut,
                        puzzled: self.demo.mascot_puzzled,
                    },
                    true,
                );
                ui.label(label::note(ui, "watching"));
            });
        });
        ui.horizontal_wrapped(|ui| {
            toggle::switch_sized(ui, &mut self.demo.mascot_shut, "Mascot eyes shut", toggle::SIZE);
            ui.label(label::note(ui, "eyes shut"));
            toggle::switch_sized(ui, &mut self.demo.mascot_puzzled, "Mascot puzzled", toggle::SIZE);
            ui.label(label::note(ui, "puzzled"));
        });
    }

    fn media_row_cell(&mut self, ui: &mut Ui) {
        let episode = self.sample.episodes[1].clone();
        let movie = self.sample.movies[0].clone();
        let season = self.sample.seasons[0].clone();
        let tokens = theme::tokens_of(ui);
        let chapter_colours = || media_row::ChapterColours {
            current: tokens.brand.gamma_multiply(0.16),
            ink_current: tokens.brand,
            hover: tokens.inset_hover,
            ink: tokens.ink,
            ink_muted: tokens.ink_muted,
        };
        let overview = episode.overview.clone();
        let row = media_row::MediaRow::new(&episode, None, &episode.name, "S1:E2 · 15m left")
            .overview(overview.as_deref())
            .played(self.demo.watched)
            .show(ui, &mut self.images);
        if row.watched.clicked() {
            self.demo.watched = !self.demo.watched;
        }
        if row.row.clicked() {
            self.demo.card_presses += 1;
        }
        ui.label(label::note(
            ui,
            format!(
                "Episode watched: {}; row presses {}",
                self.demo.watched, self.demo.card_presses
            ),
        ));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE.md;
            ui.allocate_ui_with_layout(vec2(270., 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(270.);
                let entry = media_row::entry(
                    ui,
                    &mut self.images,
                    &movie,
                    1,
                    "2026 · Adventure, Science Fiction",
                    None,
                    false,
                );
                if entry.row.clicked() {
                    self.demo.card_presses += 1;
                }
                ui.label(label::note(ui, "media_row::entry"));
            });
            ui.allocate_ui_with_layout(vec2(300., 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(300.);
                let season_row = media_row::season(
                    ui,
                    &mut self.images,
                    &season,
                    None,
                    "2026 · 4 episodes · 1 to watch",
                    300.,
                    true,
                    false,
                );
                if season_row.clicked() {
                    self.demo.card_presses += 1;
                }
                ui.label(label::note(ui, "media_row::season, open"));
            });
            ui.allocate_ui_with_layout(vec2(300., 0.), Layout::top_down(Align::Min), |ui| {
                ui.set_width(300.);
                let intro = media_row::chapter(ui, &mut self.images, None, "Intro", "0:00", true, chapter_colours());
                let credits =
                    media_row::chapter(ui, &mut self.images, None, "Credits", "45:00", false, chapter_colours());
                if intro.clicked() || credits.clicked() {
                    self.demo.card_presses += 1;
                }
                ui.label(label::note(ui, "media_row::chapter, current and not"));
            });
        });
    }

    fn menu_cell(&mut self, ui: &mut Ui) {
        let item = self.sample.movie.clone();
        let response = card::poster_scaled(ui, &mut self.images, &item, 0.55, false);
        if response.clicked() {
            self.demo.card_presses += 1;
        }
        ui.label(label::note(ui, "Right-click the card to open menu::item_menu."));
        if let Some(action) = menu::item_menu(&response, &item, &self.downloads) {
            self.demo.menu_pick = Some(format!("{action:?}"));
        }
        ui.label(label::note(
            ui,
            match &self.demo.menu_pick {
                Some(pick) => format!("Last menu action: {pick}"),
                None => "No item-menu action picked yet.".to_owned(),
            },
        ));
    }

    fn pill_cell(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            pill::icon_tag(ui, ICON_CHECK, "Local");
            pill::icon_tag(ui, ICON_DOWNLOAD, "Downloaded");
            for (index, name) in ["Drama", "Comedy", "Horror"].into_iter().enumerate() {
                let mark = self.demo.pill_marks[index];
                if pill::filter(ui, name, mark, false).clicked() {
                    self.demo.pill_marks[index] = match mark {
                        pill::Mark::Off => pill::Mark::Included,
                        pill::Mark::Included => pill::Mark::Excluded,
                        pill::Mark::Excluded => pill::Mark::Off,
                    };
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let control = pill::control_with(
                ui,
                "Applied filter",
                "Applied filter",
                None,
                self.demo.pill_control_on,
                true,
                false,
                pill::Options {
                    focusable: true,
                    ..Default::default()
                },
            );
            if control.clicked() {
                self.demo.pill_control_on = !self.demo.pill_control_on;
            }
            pill::control_with(
                ui,
                "Disabled pill",
                "Disabled pill",
                None,
                false,
                false,
                false,
                pill::Options {
                    disabled: true,
                    ..Default::default()
                },
            );
            pill::control(ui, "Ringed pill", false, false, true);
        });
        ui.label(label::note(ui, "Click a filter to cycle off, included and excluded."));
    }

    fn popup_cell(&mut self, ui: &mut Ui) {
        let id = ui.make_persistent_id("gallery-popup-menu");
        let anchor = button::quiet(
            ui,
            "Open popup menu",
            ui.available_width().min(220.),
            button::State::Ready,
            button::Focus::Tab,
        );
        if anchor.clicked() {
            popup::PopupMenu::toggle(ui.ctx(), id, popup::Opened::Pointer);
        }
        let entries = [
            popup::Entry::new("Shuffle").icon(ICON_PLAY_ARROW),
            popup::Entry::new("Sort by name").checked(true).check_at_end(),
            popup::Entry::new("Sort by date").check_at_end(),
            popup::Entry::new("Watch later").toggled(self.demo.round_favorite_on),
            popup::Entry::new("Details").detail("Info"),
            popup::Entry::new("Remove").danger().separated(),
        ];
        let menu = popup::PopupMenu::new(id).title("Sample menu").show(&anchor, &entries);
        if let Some(index) = menu.chosen {
            self.demo.popup_pick = Some(index);
        }
        ui.label(label::note(
            ui,
            match self.demo.popup_pick {
                Some(index) => format!("Last popup pick: {index}"),
                None => "Open the menu and pick an entry.".to_owned(),
            },
        ));
    }

    fn progress_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        let width = ui.available_width().min(280.);
        let (rect, response) = ui.allocate_exact_size(vec2(width, 26.), Sense::click_and_drag());
        if (response.clicked() || response.dragged())
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.demo.progress = ((pos.x - rect.left()) / rect.width()).clamp(0., 1.);
        }
        let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), 8.));
        progress::paint(ui, bar, self.demo.progress, tokens.surface_border, tokens.brand);
        ui.label(label::note(
            ui,
            format!("fraction {:.2} — click or drag the bar", self.demo.progress),
        ));
        let (picture, _) = ui.allocate_exact_size(vec2(width, 12.), Sense::hover());
        progress::paint(ui, picture, 0.65, progress::PICTURE_TRACK, over_video::BRAND);
        ui.label(label::note(ui, "The frosted picture track used over cards."));
    }

    fn prompt_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        Frame::new()
            .fill(over_video::BACKDROP)
            .corner_radius(tokens.radius_control)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let quiet = prompt::Quiet {
                    ink: over_video::FOREGROUND,
                    outline: over_video::QUIET_OUTLINE,
                    hover: over_video::ROUND_HOVER,
                };
                if prompt::quiet(ui, "Cancel", quiet).clicked() {
                    self.demo.prompt_presses += 1;
                }
                ui.add_space(SPACE.sm);
                let note_colours = prompt::Note {
                    frame: popup::over_video_frame(0),
                    ink: over_video::FOREGROUND,
                    action: over_video::BRAND,
                    action_hover: over_video::BRAND_HOVER,
                    action_ink: over_video::BRAND_FOREGROUND,
                };
                if prompt::note(ui, "Resume from 12:04?", ICON_PLAY_ARROW, "Start over", note_colours).clicked() {
                    self.demo.prompt_presses += 1;
                }
                ui.add_space(SPACE.sm);
                ui.label(
                    RichText::new(format!("Prompt presses: {}", self.demo.prompt_presses))
                        .font(text::font(ui, "xs"))
                        .color(over_video::MUTED_FOREGROUND),
                );
            });
    }

    fn round_button_cell(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let on = self.demo.round_favorite_on;
            if round_button::RoundButton::icon(ICON_FAVORITE, "Favorite")
                .on(on)
                .show(ui)
                .clicked()
            {
                self.demo.round_favorite_on = !on;
            }
            round_button::RoundButton::icon(ICON_MORE_VERT, "More")
                .ringed(true)
                .show(ui);
            round_button::RoundButton::icon(ICON_WATCH_LATER, "Watch later")
                .enabled(false)
                .show(ui);
            round_button::RoundButton::avatar("dev", "dev account").show(ui);
            round_button::RoundButton::icon(ICON_SEARCH, "Search").framed().show(ui);
        });
        ui.label(label::note(
            ui,
            format!("Favorite toggle: {}", self.demo.round_favorite_on),
        ));
    }

    fn season_line_cell(&mut self, ui: &mut Ui) {
        let seasons = self.sample.seasons.clone();
        let open_index = self.demo.season_open.min(seasons.len().saturating_sub(1));
        let open = &seasons[open_index];
        let (line, progress) = match open_index {
            0 => ("2026 · 4 episodes · 1 to watch", Some(0.35)),
            1 => ("2026 · 3 episodes · 2 to watch", Some(0.12)),
            _ => ("2026 · 2 episodes · 2 to watch", None),
        };
        let facts = season_line::Facts {
            name: open.name.as_str(),
            line: line.to_owned(),
            progress,
        };
        let shown = season_line::SeasonLine {
            seasons: &seasons,
            open: Some(open.id.as_str()),
            facts,
            selected: Some(open_index),
        }
        .show(ui, &mut self.images);
        if let Some(clicked) = shown.clicked
            && let Some(index) = seasons.iter().position(|season| season.id == clicked.id)
        {
            self.demo.season_open = index;
        }
        ui.label(label::note(
            ui,
            format!(
                "Fabricated seasons; click a poster to open it (open: {})",
                seasons[open_index].name
            ),
        ));
    }

    fn segmented_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        let labels = ["Off", "1×", "1.5×", "2×"];
        if let Some(index) = segmented::show(ui, &labels, Some(self.demo.segmented), control_colours(tokens)) {
            self.demo.segmented = index;
        }
        ui.label(label::note(ui, format!("Chosen: {}", labels[self.demo.segmented])));
    }

    fn select_cell(&mut self, ui: &mut Ui) {
        let labels = ["Recently added", "Title", "Year"];
        let id = ui.make_persistent_id("gallery-select");
        let (_, chosen) = select::select(
            ui,
            id,
            ui.available_width().min(240.),
            "Sort by",
            &labels,
            self.demo.select_choice,
            true,
        );
        if let Some(index) = chosen {
            self.demo.select_choice = index;
        }
        ui.label(label::note(
            ui,
            format!("Selected: {}", labels[self.demo.select_choice]),
        ));
        ui.horizontal_wrapped(|ui| {
            select::frosted(ui, vec2(112., 36.), "1080p", "Version", false);
            select::button(ui, vec2(112., 36.), "A–Z", "Order", false);
        });
        ui.label(label::note(ui, "frosted and plain select boxes"));
    }

    fn sheet_cell(&mut self, ui: &mut Ui) {
        if button::quiet(
            ui,
            "Open sheet",
            ui.available_width().min(210.),
            button::State::Ready,
            button::Focus::Tab,
        )
        .clicked()
        {
            egui::Popup::open_id(ui.ctx(), sheet_id());
            ui.ctx().request_repaint();
        }
        ui.label(label::note(
            ui,
            match &self.demo.sheet_pick {
                Some(pick) => format!("Sheet row picked: {pick}"),
                None => "Open the sheet, then press a row or dismiss it.".to_owned(),
            },
        ));
    }

    fn shelf_cell(&mut self, ui: &mut Ui) {
        let movies = self.sample.movies.clone();
        let mut see_all = false;
        let mut card_pressed = false;
        let _ = shelf::shelf_see_all(
            ui,
            "gallery-shelf",
            "Continue watching",
            shelf::SeeAll {
                label: "See all",
                name: "See all on the gallery shelf",
                opened: &mut see_all,
                selected: false,
            },
            16.,
            12.,
            0.,
            |ui| {
                for item in &movies {
                    let response = card::poster_scaled(ui, &mut self.images, item, 0.75, false);
                    if response.clicked() {
                        card_pressed = true;
                    }
                }
            },
        );
        if see_all || card_pressed {
            self.demo.card_presses += 1;
        }
        ui.label(label::note(
            ui,
            format!(
                "Fabricated posters in a shelf; see-all or card presses {}",
                self.demo.card_presses
            ),
        ));
    }

    fn state_cell(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (index, name) in ["Empty", "Error", "Spinner", "Message"].into_iter().enumerate() {
                let active = self.demo.state_mode == index;
                if button::text(ui, name, !active).clicked() {
                    self.demo.state_mode = index;
                }
            }
        });
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 250.),
            Layout::top_down(Align::Center),
            |ui| {
                ui.set_width(ui.available_width());
                match self.demo.state_mode {
                    0 => state::empty(ui, "Nothing here yet."),
                    1 => {
                        if state::error(ui, "The server couldn't be reached.") {
                            self.demo.state_retries += 1;
                        }
                    }
                    2 => state::spinner(ui),
                    _ => state::message(ui, "Type in the search box to search."),
                }
            },
        );
        state::icon_message(ui, ICON_SEARCH, "No results");
        ui.label(label::note(
            ui,
            format!("Error Retry pressed {}×", self.demo.state_retries),
        ));
    }

    fn stepper_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        let value = if self.demo.step_value == 0 {
            "0.0 s".to_owned()
        } else {
            format!("{:+.1} s", self.demo.step_value as f32 * 0.5)
        };
        let colours = stepper::Colours {
            fill: tokens.inset,
            hover: tokens.inset_hover,
            ink: tokens.ink,
            ink_muted: tokens.ink_muted,
        };
        if let Some(step) = stepper::row(
            ui,
            "Delay",
            Some("Shift + Left/Right"),
            &value,
            self.demo.step_value != 0,
            colours,
        ) {
            match step {
                stepper::Step::Up => self.demo.step_value += 1,
                stepper::Step::Down => self.demo.step_value -= 1,
                stepper::Step::Reset => self.demo.step_value = 0,
            }
        }
        ui.label(label::note(ui, format!("Value: {value}")));
    }

    fn subtitles_cell(&mut self, ui: &mut Ui) {
        let style = if self.demo.subtitle_box {
            SubtitleStyle::Box
        } else {
            SubtitleStyle::Outline
        };
        if self.subtitle_style != style {
            self.subtitle_style = style;
            self.subtitles = Some(subtitles::Subtitles::new(SubtitleColor::White, style));
            self.demo.subtitles_changed += 1;
        }
        ui.horizontal_wrapped(|ui| {
            if button::text(ui, "Box", self.demo.subtitle_box).clicked() {
                self.demo.subtitle_box = true;
            }
            if button::text(ui, "Outline", !self.demo.subtitle_box).clicked() {
                self.demo.subtitle_box = false;
            }
            ui.label(label::note(ui, "Subtitle style over a generated frame (sample cues)."));
        });
        let width = ui.available_width().min(520.);
        let height = width * 9. / 16.;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        if let Some(frame) = self.frames.first() {
            image::texture(ui, rect, frame, image::RADIUS);
        }
        let cues = Cues {
            cues: vec![Cue::Text(
                "This is a sample subtitle over generated artwork.".to_owned(),
            )],
            aspect: 16. / 9.,
        };
        if let Some(subtitles) = self.subtitles.as_mut() {
            subtitles.show(ui, rect, &cues, self.demo.subtitles_changed, 1.0, 95);
        }
    }

    fn surface_cell(&mut self, ui: &mut Ui) {
        surface::frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            surface::heading_left(ui, "Surface panel", Some("A raised surface with its heading."));
            ui.add_space(surface::GAP_FIELD);
            surface::waiting(ui, "Waiting for the server to answer…");
            ui.add_space(surface::GAP_FIELD);
            surface::notice(ui, surface::Kind::Danger, "Something failed.");
            ui.add_space(surface::GAP_FIELD);
            surface::notice(ui, surface::Kind::Info, "Information for you.");
            ui.add_space(surface::GAP_FIELD);
            surface::notice(ui, surface::Kind::Success, "That worked.");
            ui.add_space(surface::GAP_FIELD);
            surface::notice(ui, surface::Kind::Warning, "Weigh this before going on.");
            ui.add_space(surface::GAP_FIELD);
            if button::quiet(
                ui,
                "A button on the surface",
                ui.available_width().min(220.),
                button::State::Ready,
                button::Focus::Tab,
            )
            .clicked()
            {
                self.demo.button_presses += 1;
            }
        });
        surface::frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            surface::heading(ui, "Centred heading", "with its subtitle");
        });
    }

    fn tabs_cell(&mut self, ui: &mut Ui) {
        let tokens = theme::tokens_of(ui);
        let tabs = [
            tabs::Tab {
                value: 0usize,
                icon: ICON_TUNE,
                label: "General",
            },
            tabs::Tab {
                value: 1,
                icon: ICON_AUDIOTRACK,
                label: "Audio",
            },
            tabs::Tab {
                value: 2,
                icon: ICON_SUBTITLES,
                label: "Subtitles",
            },
        ];
        let colours = tabs::Colours {
            track: tokens.inset,
            selected: tokens.surface,
            hover: tokens.inset_hover,
            ink: tokens.ink,
            ink_muted: tokens.ink_muted,
        };
        if let Some(chosen) = tabs::bar(ui, &tabs, self.demo.tab, colours) {
            self.demo.tab = chosen;
        }
        ui.label(label::note(ui, format!("Open tab: {}", tabs[self.demo.tab].label)));
    }

    fn text_cell(&mut self, ui: &mut Ui) {
        let movie = &self.sample.movie;
        let episode = &self.sample.episodes[1];
        let (title, subtitle) = card_text::card_text(movie);
        ui.vertical(|ui| {
            ui.label(label::title(ui, title));
            ui.label(label::muted(ui, subtitle));
            ui.label(label::note(
                ui,
                format!("episode_label: {}", card_text::episode_label(episode)),
            ));
            ui.label(label::note(
                ui,
                format!("timestamp: {}", card_text::timestamp(Duration::from_secs(3723))),
            ));
            if let Some(ticks) = movie.run_time_ticks {
                ui.label(label::note(ui, format!("runtime: {}", card_text::runtime_text(ticks))));
            }
            ui.label(label::note(
                ui,
                format!("kind_label: {}", card_text::kind_label("Director")),
            ));
        });
    }

    fn toggle_cell(&mut self, ui: &mut Ui) {
        toggle::switch_sized(ui, &mut self.demo.toggle_on, "Autoplay", toggle::SIZE);
        ui.label(label::note(ui, format!("Switch: {}", self.demo.toggle_on)));
        let row = toggle::row(
            ui,
            self.demo.toggle_row_on,
            "Autoplay next episode",
            button::Focus::Tab,
            false,
        );
        if row.clicked() {
            self.demo.toggle_row_on = !self.demo.toggle_row_on;
        }
        ui.label(label::note(ui, format!("Row: {}", self.demo.toggle_row_on)));
        toggle::row(ui, self.demo.toggle_row_on, "Ringed row", button::Focus::Skip, true);
    }

    fn track_picker_cell(&mut self, ui: &mut Ui) {
        const NAMES: [&str; 5] = ["Jellyfin default", "Original", "English", "French", "Off"];
        let audio_label = NAMES[self.demo.track_audio.min(3)];
        let subtitle_label = NAMES[self.demo.track_subtitles.min(4)];
        let labels = track_picker::Labels {
            name: "Movie tracks",
            audio: audio_label,
            subtitles: subtitle_label,
            default: "Jellyfin default",
            default_short: "Jellyfin",
            heading: "Movie tracks",
            help: "Use the Audio or Subtitles button on each language.",
            search: "Search languages",
            done: "Done",
            audio_column: "Audio",
            subtitles_column: "Subtitles",
        };
        let rows = [
            track_picker::Row {
                label: "Jellyfin default".into(),
                detail: Some("Server: Japanese audio, English subtitles".into()),
                separated: false,
                audio: Some(self.demo.track_audio == 0),
                subtitles: Some(self.demo.track_subtitles == 0),
            },
            track_picker::Row {
                label: "Original".into(),
                detail: None,
                separated: false,
                audio: Some(self.demo.track_audio == 1),
                subtitles: Some(self.demo.track_subtitles == 1),
            },
            track_picker::Row {
                label: "English".into(),
                detail: None,
                separated: false,
                audio: Some(self.demo.track_audio == 2),
                subtitles: Some(self.demo.track_subtitles == 2),
            },
            track_picker::Row {
                label: "French".into(),
                detail: None,
                separated: false,
                audio: Some(self.demo.track_audio == 3),
                subtitles: Some(self.demo.track_subtitles == 3),
            },
            track_picker::Row {
                label: "Off".into(),
                detail: None,
                separated: true,
                audio: None,
                subtitles: Some(self.demo.track_subtitles == 4),
            },
        ];
        let id = ui.make_persistent_id("gallery-track-picker");
        let width = ui.available_width().min(track_picker::WIDTH);
        if let Some((row, track)) = track_picker::show(ui, id, width, &labels, &rows) {
            match track {
                Track::Audio => self.demo.track_audio = row,
                Track::Subtitles => self.demo.track_subtitles = row,
            }
            self.demo.track_pick = Some((row, track));
        }
        ui.label(label::note(
            ui,
            format!(
                "Audio: {audio_label}; Subtitles: {subtitle_label}; last pick: {}",
                match self.demo.track_pick {
                    Some((row, Track::Audio)) => format!("row {row} audio"),
                    Some((row, Track::Subtitles)) => format!("row {row} subtitles"),
                    None => "none".to_owned(),
                }
            ),
        ));
    }

    fn video_cell(&mut self, ui: &mut Ui) {
        let frame_count = self.frames.len().max(1);
        if self.demo.video_playing {
            ui.ctx().request_repaint_after(Duration::from_millis(160));
            let now = ui.input(|input| input.time);
            let index = ((now * 6.0) as usize) % frame_count;
            self.demo.video_progress = (index as f32 + 0.35) / frame_count as f32;
        }
        let index =
            ((self.demo.video_progress.clamp(0., 1.) * (frame_count - 1) as f32).round() as usize).min(frame_count - 1);
        let width = ui.available_width().min(580.);
        let height = width * 9. / 16.;
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        if let Some(frame) = self.frames.get(index) {
            image::texture(ui, rect, frame, image::RADIUS);
        }
        let bar = Rect::from_min_max(
            pos2(rect.left() + 16., rect.bottom() - 62.),
            pos2(rect.right() - 16., rect.bottom() - 57.),
        );
        progress::paint(
            ui,
            bar,
            self.demo.video_progress,
            over_video::SEEK_TRACK,
            over_video::BRAND,
        );
        if (response.clicked() || response.dragged())
            && let Some(pos) = response.interact_pointer_pos()
            && pos.y > rect.bottom() - 82.
        {
            self.demo.video_progress = ((pos.x - rect.left()) / rect.width()).clamp(0., 1.);
            self.demo.video_playing = false;
        } else if response.clicked() {
            self.demo.video_playing = !self.demo.video_playing;
        }
        let controls = Rect::from_min_max(
            pos2(rect.left() + 12., rect.bottom() - 48.),
            pos2(rect.right() - 12., rect.bottom() - 8.),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(controls)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = SPACE.sm;
        let play_label = if self.demo.video_playing {
            "Pause sample"
        } else {
            "Play sample"
        };
        let play_icon = if self.demo.video_playing {
            ICON_PAUSE
        } else {
            ICON_PLAY_ARROW
        };
        if round_button::RoundButton::icon(play_icon, play_label)
            .colours(over_video_round())
            .show(&mut child)
            .clicked()
        {
            self.demo.video_playing = !self.demo.video_playing;
        }
        if round_button::RoundButton::icon(ICON_ARROW_BACK, "Previous frame")
            .colours(over_video_round())
            .show(&mut child)
            .clicked()
        {
            self.demo.video_playing = false;
            self.demo.video_progress = (self.demo.video_progress - 1.0 / frame_count as f32).rem_euclid(1.0);
        }
        let next = round_button::RoundButton::icon(ICON_PLAY_ARROW, "Next frame")
            .colours(over_video_round())
            .show(&mut child);
        if next.clicked() {
            self.demo.video_playing = false;
            self.demo.video_progress = (self.demo.video_progress + 1.0 / frame_count as f32).rem_euclid(1.0);
        }
        round_button::RoundButton::icon(ICON_CLOSED_CAPTION, "Subtitles")
            .colours(over_video_round())
            .on(false)
            .show(&mut child);
        let import = crate::widgets::video::import(None);
        ui.label(label::note(
            ui,
            format!(
                "Sample controller over generated frames — no session or playback. frame {}/{}; video::import(None) = {import:?}",
                index + 1,
                frame_count
            ),
        ));
    }
}
