//! The standalone Tabbyfin component gallery: a normal eframe window that opens directly on
//! every shared widget module under `crates/app/src/widgets/`, with live examples, sample state
//! and no sign-in, server, session, network or playback. It is compiled only with the
//! non-default `gallery` feature and launched by the separate `crates/gallery` executable
//! (`mise run gallery`); the main `tabbyfin` app never routes to it.

mod art;
mod catalogue;
mod cells;
mod sample;
mod state;
#[cfg(test)]
mod tests;

use egui::{Align, CornerRadius, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};

use crate::config::{SubtitleColor, SubtitleStyle};
use crate::downloads::Downloads;
use crate::i18n::{self, Language};
use crate::images::ImageCache;
use crate::theme::{self, SPACE, TEXT_SIZES};
use crate::widgets::{backdrop, button, field, label, menu, segmented, toggle};

use catalogue::{CATALOGUE, CellMeta, Group};
use sample::Sample;
use state::{Appearance, Demo, control_colours};

/// The page's content padding, as pages keep it.
const PAGE_PADDING: f32 = 24.;
/// One grid cell's target width; cells stretch to fill the window's columns.
const CELL_W: f32 = 320.;
/// The gap between cells and groups.
const GAP: f32 = 16.;

/// Opens the gallery in its own eframe window. The separate `gallery` executable is the only
/// caller; it's never linked into the main `tabbyfin` binary.
pub fn run() {
    prepare_temp_config_dir();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tabbyfin component gallery")
            .with_inner_size([1280.0, 900.0])
            .with_min_inner_size([420.0, 560.0]),
        centered: true,
        wgpu_options: crate::wgpu_options(),
        // The mascot's tessellated meshes are smoothed by multisampling.
        multisampling: 4,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Tabbyfin component gallery",
        options,
        Box::new(|cc| Ok(Box::new(GalleryApp::new(cc)))),
    );
    if let Err(err) = result {
        eprintln!("couldn't open the gallery window: {err}");
        std::process::exit(1);
    }
}

/// Keeps the gallery off the user's real config and downloads: the gallery never saves anything,
/// but the shared widgets it calls read their directories from this variable.
fn prepare_temp_config_dir() {
    if std::env::var_os("TABBYFIN_CONFIG_DIR").is_some() {
        return;
    }
    let dir = std::env::temp_dir().join("tabbyfin-gallery");
    let _ = std::fs::create_dir_all(&dir);
    // SAFETY: this is the standalone gallery process before any UI thread or task reads it.
    unsafe { std::env::set_var("TABBYFIN_CONFIG_DIR", dir) };
}

/// The eframe shell around the gallery page.
struct GalleryApp {
    gallery: Gallery,
}

impl GalleryApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            gallery: Gallery::new(&cc.egui_ctx),
        }
    }
}

impl eframe::App for GalleryApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ui, |ui| self.gallery.ui(ui));
    }
}

/// The gallery's page state and resources.
pub(crate) struct Gallery {
    search: String,
    group_filter: Option<Group>,
    appearance: Appearance,
    applied: Appearance,
    images: ImageCache,
    downloads: Downloads,
    frames: Vec<egui::TextureHandle>,
    subtitles: Option<crate::widgets::subtitles::Subtitles>,
    subtitle_style: SubtitleStyle,
    demo: Demo,
    sample: Sample,
}

impl Gallery {
    /// Makes the gallery's self-contained state: one fake loopback client (never asked), generated
    /// textures, sample items and local appearance. No config, account or session is loaded.
    pub(crate) fn new(ctx: &egui::Context) -> Self {
        egui_material_icons::initialize(ctx);
        i18n::apply(Language::English);
        let appearance = Appearance::default();
        appearance.apply(ctx);
        let client = jellyfin::Client::new("http://127.0.0.1:9", crate::session::client_info("gallery"))
            .expect("a loopback server URL");
        let download_client = jellyfin::Client::new("http://127.0.0.1:9", crate::session::client_info("gallery"))
            .expect("a loopback server URL");
        let downloads = Downloads::new(download_client, "gallery", &crate::services::wake(ctx), false);
        menu::set_queueing(ctx, true);
        Self {
            search: String::new(),
            group_filter: None,
            appearance,
            applied: appearance,
            images: ImageCache::new(client, ctx),
            downloads,
            frames: art::frames(ctx),
            subtitles: Some(crate::widgets::subtitles::Subtitles::new(
                SubtitleColor::White,
                SubtitleStyle::Box,
            )),
            subtitle_style: SubtitleStyle::Box,
            demo: Demo::default(),
            sample: Sample::new(),
        }
    }

    /// Draws the gallery page into `ui`; used by the eframe window and headless tests.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        if self.appearance != self.applied {
            self.applied = self.appearance;
            self.appearance.apply(ui.ctx());
        }
        let tokens = theme::tokens_of(ui);
        backdrop::fill(ui.painter(), ui.max_rect(), tokens);
        ScrollArea::vertical()
            .id_salt("gallery-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin::same(PAGE_PADDING as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.content(ui);
                    });
            });
        self.overlays(ui.ctx());
    }

    fn content(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(SPACE.sm, SPACE.sm);
        self.header(ui);
        ui.add_space(SPACE.xs);
        let needle = self.search.trim().to_lowercase();
        self.chips(ui, &needle);
        ui.add_space(SPACE.xl);
        let counts = catalogue::counts(&needle);
        let mut drawn = 0;
        for group in Group::ALL {
            let count = counts[group.index()];
            if self.group_filter.is_some_and(|picked| picked != group) || count == 0 {
                continue;
            }
            self.group(ui, group, count, &needle);
            ui.add_space(SPACE.xl);
            drawn += 1;
        }
        if drawn == 0 {
            let query = self.search.trim().to_owned();
            let detail = match query.is_empty() {
                true => "This group has no cells. Pick All to see every widget.".to_owned(),
                false => format!("Nothing matches \"{query}\". Try another name or description."),
            };
            ui.add_space(SPACE.xl);
            ui.vertical_centered(|ui| {
                ui.label(label::heading(ui, "No widgets match"));
                ui.label(label::muted(ui, detail));
                ui.add_space(SPACE.sm);
                if button::text(ui, "Clear search and filters", true).clicked() {
                    self.search.clear();
                    self.group_filter = None;
                }
            });
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.label(label::page_title(ui, "Tabbyfin component gallery"));
        ui.label(label::muted(
            ui,
            "Every widget module under crates/app/src/widgets/, with live examples and clearly \
             marked sample state. Standalone: no sign-in, server, session or playback.",
        ));
        ui.add_space(SPACE.sm);
        let tokens = theme::tokens_of(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE.sm, SPACE.sm);
            ui.label(label::overline(ui, "Theme"));
            ui.allocate_ui_with_layout(vec2(200., 0.), Layout::left_to_right(Align::Center), |ui| {
                if let Some(index) = segmented::show(
                    ui,
                    &["System", "Light", "Dark"],
                    Some(self.appearance.theme),
                    control_colours(tokens),
                ) {
                    self.appearance.theme = index;
                    ui.ctx().request_repaint();
                }
            });
            ui.label(label::overline(ui, "Text"));
            let sizes: Vec<String> = TEXT_SIZES.iter().map(|percent| format!("{percent}%")).collect();
            ui.allocate_ui_with_layout(vec2(320., 0.), Layout::left_to_right(Align::Center), |ui| {
                if let Some(index) =
                    segmented::show(ui, &sizes, Some(self.appearance.text_size), control_colours(tokens))
                {
                    self.appearance.text_size = index;
                    ui.ctx().request_repaint();
                }
            });
            let mut animations = self.appearance.animations;
            if toggle::switch_sized(ui, &mut animations, "Animations", toggle::SIZE).changed() {
                self.appearance.animations = animations;
                ui.ctx().request_repaint();
            }
            ui.label(label::note(ui, "Animations"));
        });
        ui.add_space(SPACE.sm);
        let search_width = 440.0_f32.min(ui.available_width());
        let (rect, _) = ui.allocate_exact_size(vec2(search_width, 42.), Sense::hover());
        let searched = field::search(
            ui,
            Id::unique("gallery-search"),
            rect,
            &mut self.search,
            "Search widgets by name or description…",
            &field::SEARCH_INLINE,
        );
        if searched.cleared {
            self.search.clear();
            searched.response.request_focus();
        }
        ui.label(label::note(
            ui,
            format!(
                "{} widget modules in {} groups — type to filter as you search.",
                CATALOGUE.len(),
                Group::ALL.len()
            ),
        ));
    }

    fn chips(&mut self, ui: &mut Ui, needle: &str) {
        let counts = catalogue::counts(needle);
        let total: usize = counts.iter().sum();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACE.xs, SPACE.xs);
            let all_label = format!("All {total}");
            let all = pill_control(ui, &all_label, self.group_filter.is_none());
            if all.clicked() {
                self.group_filter = None;
            }
            for group in Group::ALL {
                let label = format!("{} {}", group.title(), counts[group.index()]);
                let chosen = self.group_filter == Some(group);
                let chip = pill_control(ui, &label, chosen);
                if chip.clicked() {
                    self.group_filter = match chosen {
                        true => None,
                        false => Some(group),
                    };
                }
            }
        });
    }

    fn group(&mut self, ui: &mut Ui, group: Group, count: usize, needle: &str) {
        let total = CATALOGUE.iter().filter(|cell| cell.group == group).count();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = SPACE.sm;
            ui.label(label::overline(ui, group.title()));
            ui.label(label::note(
                ui,
                match count == total {
                    true => format!("{count} widgets"),
                    false => format!("{count} of {total} widgets"),
                },
            ));
        });
        ui.add_space(SPACE.xs);
        let cells: Vec<&'static CellMeta> = catalogue::visible(group, needle).collect();
        let avail = ui.available_width();
        let cols = (((avail + GAP) / (CELL_W + GAP)).floor() as usize).max(1);
        let cell_w = ((avail - GAP * cols.saturating_sub(1) as f32) / cols as f32).max(160.);
        let mut run: Vec<&'static CellMeta> = Vec::new();
        for meta in cells {
            if meta.wide {
                self.flush_grid(ui, &run, cols, cell_w);
                run.clear();
                self.wide_cell(ui, meta, avail);
                ui.add_space(GAP);
            } else {
                run.push(meta);
                if run.len() == cols {
                    self.flush_grid(ui, &run, cols, cell_w);
                    run.clear();
                }
            }
        }
        if !run.is_empty() {
            self.flush_grid(ui, &run, cols, cell_w);
        }
    }

    fn flush_grid(&mut self, ui: &mut Ui, cells: &[&'static CellMeta], cols: usize, width: f32) {
        for row in cells.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for meta in row {
                    ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = vec2(SPACE.sm, SPACE.sm);
                        self.cell(ui, meta, width);
                    });
                }
            });
            ui.add_space(GAP);
        }
    }

    fn wide_cell(&mut self, ui: &mut Ui, meta: &CellMeta, width: f32) {
        ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(SPACE.sm, SPACE.sm);
            self.cell(ui, meta, width);
        });
    }

    fn cell(&mut self, ui: &mut Ui, meta: &CellMeta, width: f32) {
        let tokens = theme::tokens_of(ui);
        let pad = SPACE.lg;
        let inner = (width - 2. * pad).max(80.);
        Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1., tokens.surface_border))
            .corner_radius(CornerRadius::same(tokens.radius_control))
            .inner_margin(Margin::same(pad as i8))
            .show(ui, |ui| {
                ui.set_width(inner);
                ui.spacing_mut().item_spacing = vec2(SPACE.xs, SPACE.xs);
                ui.horizontal_wrapped(|ui| {
                    ui.label(label::title(ui, meta.human_name()));
                    ui.label(mono(ui, meta.module));
                });
                ui.label(label::note(ui, meta.summary));
                ui.label(label::note(ui, format!("States: {}", meta.states)));
                ui.add_space(SPACE.sm);
                ui.scope(|ui| {
                    ui.set_width(inner);
                    self.render_cell(ui, meta.module);
                });
                ui.add_space(SPACE.sm);
                ui.label(mono(ui, meta.path()));
            });
    }
}

fn mono(ui: &Ui, line: impl Into<String>) -> RichText {
    let mut font = theme::text::font(ui, "xs");
    font.family = egui::FontFamily::Monospace;
    RichText::new(line).font(font).color(theme::tokens_of(ui).ink_muted)
}

fn pill_control(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    crate::widgets::pill::control_with(
        ui,
        label,
        label,
        None,
        on,
        false,
        false,
        crate::widgets::pill::Options {
            focusable: true,
            ..Default::default()
        },
    )
}
