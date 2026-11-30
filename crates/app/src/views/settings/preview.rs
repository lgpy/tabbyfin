//! Spotlight's Settings preview: what the row under the pointer, or the keyboard's focus, does.
//! Beside the column of rows, an overline naming the setting, a picture where it has one, the
//! row's full description and its choices as pills, the current one `brand`; a click sets it, as
//! the row's own control does.
//!
//! The rows are drawn after the pane (so Tab goes through the menu and then the rows), which
//! means the pane draws what the rows recorded in the frame before ([`Frame`]) and a pick it
//! takes is handed to the row's control in the same frame ([`take_pick`]).
//!
//! The pictures are drawn with the painter, not captured: *Home* (the Theme's and the Text
//! size's) is a miniature of the page in the theme and text size chosen, from the same tokens
//! the app draws with, and the subtitle settings share a still with a sample line drawn by the
//! player's own cue renderer (`widgets::subtitles`). Hovering a choice shows the picture with it
//! instead of the current one.

use egui::{
    Align2, Color32, CornerRadius, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use egui_material_icons::icons::{ICON_ARROW_BACK, ICON_NOTIFICATIONS, ICON_SEARCH};

use super::Section;
use crate::config::{Config, SubtitleColor, SubtitleStyle, ThemePreference};
use crate::i18n::tr;
use crate::theme::{self, Tokens};
use crate::widgets::subtitles::Subtitles;
use crate::widgets::{backdrop, label, pill, round_button};

/// The most choices shown as pills; a setting with more (a language) shows its description only.
const MAX_CHOICES: usize = 12;
/// The room between the choices' pills, and between the pane's parts.
const GAP: f32 = 8.;
const PART_GAP: f32 = 16.;
/// The picture's shape: a window of 1000 × 625 points, which is how Home is drawn in it.
const ASPECT: f32 = 0.625;
/// The least height the picture is worth drawing at.
const MIN_PICTURE: f32 = 120.;

/// A row by its place and name, for the pane to know which one it shows.
pub(super) type RowId = (Section, String);

/// A choice's effect on the picture of the settings that have one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    Theme(ThemePreference),
    TextSize(Option<u16>),
    SubtitleColor(SubtitleColor),
    SubtitleStyle(SubtitleStyle),
    SubtitleSize(f64),
    SubtitlePosition(u8),
}

/// What a row can be set to, for the pane's pills.
#[derive(Clone, Debug)]
pub(super) struct Choices {
    /// The row's control, which a pick is handed back to.
    pub id: Id,
    pub labels: Vec<String>,
    /// The one in effect; `None` when the value isn't among the choices (a bitrate set by hand).
    pub current: Option<usize>,
    /// What each choice does to the picture, where the setting has one.
    pub looks: Vec<Option<Look>>,
}

/// A row as it was drawn: its words, where it is, and whether the pointer or the keyboard is on
/// it.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub section: Section,
    pub name: String,
    pub description: String,
    /// The config key (or the server's field), which says which picture the row has.
    pub key: &'static str,
    /// Where the key is saved, as the row's tooltip says.
    pub saved: Option<String>,
    pub hovered: bool,
    pub focused: bool,
    pub choices: Option<Choices>,
}

impl Entry {
    pub fn id(&self) -> RowId {
        (self.section, self.name.clone())
    }
}

/// What the rows and the pane tell each other within a frame, kept in the context since the rows
/// are free functions of a `Ui`.
#[derive(Clone, Default)]
struct Frame {
    /// The pane is on screen: the rows keep to a line of description, the rest is there.
    preview: bool,
    /// The row the pane shows, which the rows mark.
    selected: Option<RowId>,
    rows: Vec<Entry>,
    pick: Option<(Id, usize)>,
}

fn frame_id() -> Id {
    Id::unique("settings_preview_frame")
}

fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut Frame) -> R) -> R {
    ctx.data_mut(|data| f(data.get_temp_mut_or_default::<Frame>(frame_id())))
}

/// Starts a frame of rows: the pane is on screen or not, and `selected` is the row it shows.
pub(super) fn begin(ctx: &egui::Context, preview: bool, selected: Option<RowId>) {
    with(ctx, |frame| {
        *frame = Frame {
            preview,
            selected,
            ..Frame::default()
        };
    });
}

/// Whether the pane is on screen this frame.
pub(super) fn on_screen(ctx: &egui::Context) -> bool {
    with(ctx, |frame| frame.preview)
}

/// Whether `row` is the one the pane shows.
pub(super) fn is_selected(ctx: &egui::Context, section: Section, name: &str) -> bool {
    with(ctx, |frame| {
        frame
            .selected
            .as_ref()
            .is_some_and(|(selected, row)| *selected == section && row == name)
    })
}

/// A row, as drawn.
pub(super) fn record(ctx: &egui::Context, entry: Entry) {
    with(ctx, |frame| frame.rows.push(entry));
}

/// The rows this frame drew, in order.
pub(super) fn finish(ctx: &egui::Context) -> Vec<Entry> {
    with(ctx, |frame| std::mem::take(&mut frame.rows))
}

/// The choice the pane's pills picked for the control `id`, once.
pub(super) fn take_pick(ctx: &egui::Context, id: Id) -> Option<usize> {
    with(ctx, |frame| {
        let (picked, index) = frame.pick?;
        (picked == id).then(|| {
            frame.pick = None;
            index
        })
    })
}

/// The pane in `rect` for `entry`. `hover` is the choice under the pointer, which the picture
/// shows in place of the current one; it's updated from this frame's pills.
pub(super) fn show(ui: &mut Ui, rect: Rect, entry: &Entry, config: &Config, hover: &mut Option<usize>) {
    let mut hovered = None;
    let mut picked = None;
    ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt("settings_preview"), |ui| {
        ui.set_clip_rect(rect.expand2(vec2(8., 0.)).intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        ui.label(label::overline(
            ui,
            &tr!("settings-preview", name = entry.name.as_str()),
        ));
        ui.add_space(PART_GAP - GAP);

        let look = hover.and_then(|index| entry.choices.as_ref()?.looks.get(index).copied().flatten());
        if let Some(picture) = Picture::of(entry.key) {
            // Room under the picture for the description and a row or two of choices.
            let height = (rect.width() * ASPECT).min(rect.bottom() - ui.cursor().top() - 190.);
            if height >= MIN_PICTURE {
                let width = height / ASPECT;
                let (picture_rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                picture.draw(ui, picture_rect, config, look);
                ui.add_space(PART_GAP - GAP);
            }
        }

        if !entry.description.is_empty() {
            ui.label(label::muted(ui, entry.description.as_str()));
        }
        if let Some(choices) = entry
            .choices
            .as_ref()
            .filter(|choices| choices.labels.len() <= MAX_CHOICES)
        {
            ui.add_space(PART_GAP - GAP);
            ui.horizontal_wrapped(|ui| {
                for (index, name) in choices.labels.iter().enumerate() {
                    let on = choices.current == Some(index);
                    let response = pill::control(ui, name, on, false, false);
                    if response.hovered() {
                        hovered = Some(index);
                    }
                    if response.clicked() {
                        picked = Some((choices.id, index));
                    }
                }
            });
        }
        if let Some(saved) = &entry.saved {
            ui.add_space(PART_GAP - GAP);
            ui.label(label::note(ui, saved.as_str()));
        }
    });
    if *hover != hovered {
        *hover = hovered;
        ui.ctx().request_repaint();
    }
    if let Some(picked) = picked {
        with(ui.ctx(), |frame| frame.pick = Some(picked));
    }
}

/// The picture a setting has.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Picture {
    /// Home, drawn small in the theme and the text size.
    Home,
    /// A still of a film with a line of subtitles.
    Subtitles,
}

impl Picture {
    fn of(key: &str) -> Option<Self> {
        match key {
            "theme" | "text_size" => Some(Picture::Home),
            "subtitle_color" | "subtitle_style" | "subtitle_scale" | "subtitle_position" => Some(Picture::Subtitles),
            _ => None,
        }
    }

    /// Draws it in `rect` with `config`'s settings, `look` standing in for the one it sets.
    fn draw(self, ui: &mut Ui, rect: Rect, config: &Config, look: Option<Look>) {
        match self {
            Picture::Home => {
                let theme = match look {
                    Some(Look::Theme(theme)) => theme,
                    _ => config.theme,
                };
                let size = match look {
                    Some(Look::TextSize(size)) => size,
                    _ => config.text_size,
                };
                let dark = match theme {
                    ThemePreference::Dark => true,
                    ThemePreference::Light => false,
                    ThemePreference::System => ui
                        .ctx()
                        .system_theme()
                        .map_or(ui.visuals().dark_mode, |theme| theme == egui::Theme::Dark),
                };
                let tokens = if dark { &Tokens::DARK } else { &Tokens::LIGHT };
                home(ui, rect, tokens, theme::text_scale(size));
            }
            Picture::Subtitles => {
                let color = match look {
                    Some(Look::SubtitleColor(color)) => color,
                    _ => config.subtitle_color.unwrap_or_default(),
                };
                let style = match look {
                    Some(Look::SubtitleStyle(style)) => style,
                    _ => config.subtitle_style.unwrap_or_default(),
                };
                let scale = match look {
                    Some(Look::SubtitleSize(scale)) => scale,
                    _ => config.subtitle_scale.unwrap_or(1.),
                };
                let position = match look {
                    Some(Look::SubtitlePosition(position)) => position,
                    _ => config.subtitle_position.unwrap_or(crate::playback::Adjustments::BOTTOM),
                };
                still(ui, rect, color, style, scale as f32, position);
            }
        }
    }
}

/// The corners of `rect` rounded by `radius`, by covering what a rounded rectangle would leave
/// out with the page's own colour (the backdrop is a gradient, so the colour is read at the
/// corner's height).
fn round_corners(ui: &Ui, rect: Rect, radius: f32) {
    let tokens = theme::tokens_of(ui);
    let window = ui.ctx().viewport_rect();
    let steps = 8;
    for (corner, along) in [
        (rect.left_top(), vec2(1., 1.)),
        (rect.right_top(), vec2(-1., 1.)),
        (rect.right_bottom(), vec2(-1., -1.)),
        (rect.left_bottom(), vec2(1., -1.)),
    ] {
        let colour = backdrop::color_at(window, corner.y, tokens);
        let centre = corner + along * radius;
        let mut mesh = Mesh::default();
        mesh.colored_vertex(corner, colour);
        for step in 0..=steps {
            let angle = std::f32::consts::FRAC_PI_2 * step as f32 / steps as f32;
            // From the corner's two edges round the quarter circle towards it.
            let point = centre - vec2(along.x * angle.sin(), along.y * angle.cos()) * radius;
            mesh.colored_vertex(point, colour);
        }
        for step in 0..steps {
            mesh.add_triangle(0, step as u32 + 1, step as u32 + 2);
        }
        ui.painter().add(Shape::mesh(mesh));
    }
}

/// A frame for a picture: its outline over the picture's edge, the corners rounded.
fn frame_picture(ui: &Ui, rect: Rect) {
    let tokens = theme::tokens_of(ui);
    let radius = f32::from(tokens.radius_lg);
    round_corners(ui, rect, radius);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(tokens.radius_lg),
        Stroke::new(1., tokens.surface_border),
        StrokeKind::Inside,
    );
}

/// Home as a window of 1000 × 625 points in `rect`, in `tokens`' colours with its text at `scale`
/// (the text size setting): the floating bar, the hero with its words and actions, and
/// *Continue Watching* rising into it. The words that scale are drawn; the lines whose words are
/// the server's (the meta line, the overview, the cards' captions) are bars of the height of their
/// text, which grow with it.
fn home(ui: &Ui, rect: Rect, tokens: &Tokens, scale: f32) {
    let painter = ui.painter().with_clip_rect(rect);
    let s = rect.width() / 1000.;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let area = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at(x, y), vec2(w, h) * s);
    let font = |size: f32| egui::FontId::proportional((size * scale * s).max(5.));
    let bar_height = |size: f32| (size * scale * 0.62 * s).max(2.);
    let rounded = |r: f32| CornerRadius::same((r * s).round().clamp(0., 255.) as u8);

    // The window: the backdrop, and a hero picture 520 tall under its veils.
    painter.add(backdrop::gradient(rect, tokens.backdrop_top, tokens.backdrop_bottom));
    let hero = area(0., 0., 1000., 520.);
    painter.add(backdrop::gradient(
        hero,
        tokens.brand.gamma_multiply(0.55),
        tokens.brand.gamma_multiply(0.2),
    ));
    let veil = tokens.backdrop_top.gamma_multiply(0.92);
    painter.add(backdrop::horizontal(
        area(0., 0., 780., 520.),
        veil,
        Color32::TRANSPARENT,
    ));
    painter.add(backdrop::wash(area(0., 0., 1000., 110.), rect, 0.8, 0., tokens));
    painter.add(backdrop::wash(area(0., 300., 1000., 220.), rect, 0., 1., tokens));

    // The floating bar: Back and the app's icon, the tabs, and the round buttons.
    let centre_y = 38.;
    let frosted = tokens.surface.gamma_multiply(0.82);
    for x in [52., 936., 886.] {
        let disc = at(x, centre_y);
        painter.circle(disc, 20. * s, frosted, Stroke::new(1., tokens.surface_border));
    }
    let glyph_at = |icon, x: f32, size: f32| {
        round_button::glyph(ui, at(x, centre_y), icon, size * s, tokens.ink);
    };
    glyph_at(ICON_ARROW_BACK, 52., 22.);
    glyph_at(ICON_SEARCH, 886., 22.);
    glyph_at(ICON_NOTIFICATIONS, 936., 22.);
    let tabs = area(330., centre_y - 21., 340., 42.);
    painter.rect(
        tabs,
        rounded(21.),
        frosted,
        Stroke::new(1., tokens.surface_border),
        StrokeKind::Inside,
    );
    let home_tab = area(334., centre_y - 17., 76., 34.);
    painter.rect_filled(home_tab, rounded(17.), tokens.brand);
    painter.text(
        home_tab.center(),
        Align2::CENTER_CENTER,
        tr!("shell-home"),
        font(14.),
        tokens.brand_foreground,
    );
    for x in [434., 520., 606.] {
        let tab = area(x, centre_y - 3., 52., 6.);
        painter.rect_filled(tab, rounded(3.), tokens.ink_muted.gamma_multiply(0.6));
    }

    // The hero's words at x 40.
    painter.text(
        at(40., 104.),
        Align2::LEFT_TOP,
        tr!("home-continue-watching").to_uppercase(),
        font(12.),
        tokens.brand,
    );
    painter.text(
        at(40., 124.),
        Align2::LEFT_TOP,
        tr!("settings-preview-show"),
        egui::FontId::proportional(44. * s),
        tokens.ink,
    );
    painter.rect_filled(
        area(40., 186., 230., bar_height(14.)),
        rounded(4.),
        tokens.ink_muted.gamma_multiply(0.8),
    );
    let mut y = 214.;
    for width in [470., 360.] {
        painter.rect_filled(
            area(40., y, width, bar_height(16.)),
            rounded(4.),
            tokens.ink.gamma_multiply(0.55),
        );
        y += 16. * scale * 0.62 + 8.;
    }
    let actions = y + 10.;
    let play = area(40., actions, 124. + (scale - 1.) * 80., 44.);
    painter.rect_filled(play, rounded(22.), tokens.brand);
    painter.text(
        play.center(),
        Align2::CENTER_CENTER,
        tr!("item-resume"),
        font(14.),
        tokens.brand_foreground,
    );
    let details = Rect::from_min_size(
        pos2(play.right() + 12. * s, play.top()),
        vec2((120. + (scale - 1.) * 80.) * s, 44. * s),
    );
    painter.rect(
        details,
        rounded(22.),
        frosted,
        Stroke::new(1., tokens.surface_border),
        StrokeKind::Inside,
    );
    painter.text(
        details.center(),
        Align2::CENTER_CENTER,
        tr!("home-details"),
        font(14.),
        tokens.ink,
    );

    // Continue Watching, rising into the hero's bottom edge as landscape cards.
    painter.text(
        at(40., 372.),
        Align2::LEFT_TOP,
        tr!("home-continue-watching"),
        font(20.),
        tokens.ink,
    );
    let tints = [0.5, 0.3, 0.42, 0.25];
    for (index, tint) in tints.into_iter().enumerate() {
        let x = 40. + index as f32 * 232.;
        let card = area(x, 412., 214., 120.);
        painter.rect_filled(card, rounded(12.), tokens.inset);
        painter.rect_filled(card, rounded(12.), tokens.brand.gamma_multiply(tint * 0.6));
        painter.rect_filled(area(x + 10., 412. + 106., 150., 4.), rounded(2.), tokens.brand);
        painter.rect_filled(
            area(x, 412. + 130., 150., bar_height(14.)),
            rounded(4.),
            tokens.ink.gamma_multiply(0.7),
        );
        painter.rect_filled(
            area(x, 412. + 130. + 14. * scale * 0.62 + 6., 96., bar_height(12.)),
            rounded(4.),
            tokens.ink_muted.gamma_multiply(0.7),
        );
    }
    frame_picture(ui, rect);
}

/// A still of a film in `rect` with a sample line of subtitles, drawn as the player draws a cue.
fn still(ui: &mut Ui, rect: Rect, color: SubtitleColor, style: SubtitleStyle, scale: f32, position: u8) {
    let painter = ui.painter().with_clip_rect(rect);
    // Dusk over a dark ridge, with a low sun: busy enough behind the text that the outline and
    // the box each have something to do.
    let horizon = rect.top() + rect.height() * 0.62;
    let sky = Rect::from_min_max(rect.min, pos2(rect.right(), horizon));
    painter.add(backdrop::gradient(
        sky,
        Color32::from_rgb(0x2a, 0x20, 0x4d),
        Color32::from_rgb(0xd9, 0x7a, 0x6a),
    ));
    painter.circle_filled(
        pos2(rect.left() + rect.width() * 0.68, horizon - rect.height() * 0.06),
        rect.height() * 0.1,
        Color32::from_rgb(0xff, 0xd9, 0xa8),
    );
    let ground = Rect::from_min_max(pos2(rect.left(), horizon), rect.max);
    painter.add(backdrop::gradient(
        ground,
        Color32::from_rgb(0x1c, 0x14, 0x2e),
        Color32::from_rgb(0x0b, 0x08, 0x12),
    ));
    let ridge: Vec<Pos2> = (0..=24)
        .map(|step| {
            let t = step as f32 / 24.;
            let rise = (t * 9.).sin() * 0.025 + (t * 3.1).sin() * 0.04;
            pos2(rect.left() + rect.width() * t, horizon - rect.height() * rise)
        })
        .chain([ground.right_bottom(), ground.left_bottom()])
        .collect();
    painter.add(Shape::convex_polygon(
        ridge,
        Color32::from_rgb(0x1c, 0x14, 0x2e),
        Stroke::NONE,
    ));

    let subtitles = Subtitles::new(color, style);
    let outer = ui.clip_rect();
    ui.set_clip_rect(rect.intersect(outer));
    subtitles.sample(ui, rect, &tr!("settings-preview-subtitle"), scale, position);
    ui.set_clip_rect(outer);
    frame_picture(ui, rect);
}
