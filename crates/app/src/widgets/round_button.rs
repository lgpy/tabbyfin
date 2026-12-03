//! A round button holding an icon or a person's avatar: the top bar's buttons, the SyncPlay
//! panel's toggles and queue buttons, and the button inside a field's right end.
//!
//! No frame at rest; under the pointer an `inset_hover` circle comes up behind it and the icon
//! goes from `ink_muted` to `ink`. A toggle that is on keeps the circle with its icon in `brand`.
//! A [`RoundButton::framed`] one shows its circle at rest too, `inset` with a `surface_border`
//! line, its icon in `ink`: on a phone, where there is no pointer to bring it up.
//! Over the video the caller gives its own colours ([`RoundButton::colours`]).

use egui::accesskit::Role;
use egui::{CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, Ui, Vec2, WidgetInfo};
use egui_material_icons::MaterialIcon;

use crate::widgets::avatar;
use crate::widgets::button::Focus;
use crate::widgets::focus::{self, Place};
use crate::{motion, theme};

/// What the button shows.
#[derive(Clone, Copy)]
enum Content<'a> {
    Icon(MaterialIcon),
    /// This name's avatar, 4 points inside the button so its hover circle shows round it.
    Avatar(&'a str),
}

/// A button's colours when they aren't the theme's: the player's, over the video.
#[derive(Clone, Copy)]
pub struct Colours {
    /// The circle under the pointer, and kept while on.
    pub circle: egui::Color32,
    pub ink: egui::Color32,
    pub ink_hover: egui::Color32,
    /// The icon while on.
    pub on: egui::Color32,
}

pub struct RoundButton<'a> {
    content: Content<'a>,
    /// What a screen reader says, and the tooltip unless it has its own.
    label: &'a str,
    tooltip: Option<&'a str>,
    colours: Option<Colours>,
    size: f32,
    icon_size: f32,
    /// How far inside the button an avatar is drawn: 4 points, so the button's hover circle
    /// shows round it, or 0 where it fills the button (the desktop bar's).
    avatar_inset: f32,
    /// `Some` for a toggle: whether it's on.
    on: Option<bool>,
    ringed: bool,
    enabled: bool,
    focus: Focus,
    /// The circle shows at rest too.
    framed: bool,
}

impl<'a> RoundButton<'a> {
    /// A 40-point button with a 24-point icon, the top bar's size.
    pub fn icon(icon: MaterialIcon, label: &'a str) -> Self {
        Self::new(Content::Icon(icon), label)
    }

    /// A 40-point button showing `name`'s avatar.
    pub fn avatar(name: &'a str, label: &'a str) -> Self {
        Self::new(Content::Avatar(name), label)
    }

    fn new(content: Content<'a>, label: &'a str) -> Self {
        Self {
            content,
            label,
            tooltip: None,
            colours: None,
            size: 40.,
            icon_size: 24.,
            avatar_inset: 4.,
            on: None,
            ringed: false,
            enabled: true,
            focus: Focus::Tab,
            framed: false,
        }
    }

    /// The circle at rest too, `inset` with a `surface_border` line, and the icon in `ink`: a
    /// phone's buttons in a row (Downloads'), which no pointer hovers.
    pub fn framed(mut self) -> Self {
        self.framed = true;
        self
    }

    /// The button's diameter and its icon's size.
    pub fn size(mut self, size: f32, icon_size: f32) -> Self {
        self.size = size;
        self.icon_size = icon_size;
        self
    }

    /// The avatar fills the button, rather than sitting 4 points inside it.
    pub fn avatar_filled(mut self) -> Self {
        self.avatar_inset = 0.;
        self
    }

    /// Makes it a toggle, on or off: on, it keeps its circle and its icon is `brand`.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// The keyboard's ring round it, for a list or bar that keeps its own keyboard rather than
    /// egui's focus. A focused button is ringed anyway.
    pub fn ringed(mut self, ringed: bool) -> Self {
        self.ringed = ringed;
        self
    }

    /// A disabled button is dimmed and takes no clicks.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// A tooltip other than the label, such as one with the button's key ("Back (Esc)").
    pub fn tooltip(mut self, tooltip: &'a str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Paints it in `colours` rather than the theme's.
    pub fn colours(mut self, colours: Colours) -> Self {
        self.colours = Some(colours);
        self
    }

    pub fn focus(mut self, focus: Focus) -> Self {
        self.focus = focus;
        self
    }

    /// Adds the button to `ui`'s layout.
    pub fn show(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(self.size), self.sense());
        // A finger's 48 points, whatever the button's drawn size (`layout::grow`).
        let response = crate::layout::grow(ui, response, self.sense());
        self.paint(ui, rect, response)
    }

    /// The button centred on `center` without taking room in `ui`'s layout, so it can sit over
    /// something else (a field, a row); `id` tells it apart from the others there.
    pub fn show_at(self, ui: &mut Ui, center: Pos2, id: Id) -> Response {
        let rect = Rect::from_center_size(center, Vec2::splat(self.size));
        let response = ui.interact(rect, id, self.sense());
        let response = crate::layout::grow(ui, response, self.sense());
        self.paint(ui, rect, response)
    }

    fn sense(&self) -> Sense {
        match (self.enabled, self.focus) {
            (false, _) => Sense::hover(),
            (true, Focus::Tab) => Sense::click(),
            (true, Focus::Skip) => Sense::CLICK,
        }
    }

    fn paint(self, ui: &Ui, rect: Rect, response: Response) -> Response {
        let tokens = theme::tokens_of(ui);
        let colours = self.colours.unwrap_or(Colours {
            circle: tokens.inset_hover,
            ink: tokens.ink_muted,
            ink_hover: tokens.ink,
            on: tokens.brand,
        });
        let (label, enabled) = (self.label, self.enabled);
        match self.on {
            Some(on) => response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, label)),
            None => response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label)),
        }
        let on = self.on == Some(true);
        let hovered = enabled && response.hovered();
        // Held down by the pointer, the button sinks a little (`motion::sink`).
        let from = motion::shapes_from(ui);
        let painter = ui.painter();
        if self.framed && !(hovered || on) {
            let stroke = egui::Stroke::new(1., tokens.surface_border);
            painter.circle(rect.center(), self.size / 2. - 0.5, tokens.inset, stroke);
        } else if hovered || on {
            painter.circle_filled(rect.center(), self.size / 2., colours.circle);
        }
        // The focus by id, not `Response::has_focus`, which is false while the window lacks the
        // OS's focus (`docs/DESIGN.md`, *Behaviour*).
        let focused = ui.memory(|memory| memory.focused()) == Some(response.id);
        let ring = match self.content {
            Content::Icon(icon) => {
                let color = if !enabled {
                    colours.ink.gamma_multiply(0.45)
                } else if on {
                    colours.on
                } else if hovered || self.framed {
                    colours.ink_hover
                } else {
                    colours.ink
                };
                glyph(ui, rect.center(), icon, self.icon_size, color);
                rect
            }
            Content::Avatar(name) => {
                let radius = self.size / 2. - self.avatar_inset;
                avatar::paint(ui, rect.center(), radius, name);
                Rect::from_center_size(rect.center(), Vec2::splat(2. * radius))
            }
        };
        if self.ringed || focused {
            focus::ring(ui, ring, ring.width() / 2., Place::Outside);
        }
        if !enabled {
            return response;
        }
        motion::sink(ui, from, &response);
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(self.tooltip.unwrap_or(self.label))
    }
}

/// `icon` centred on `center` by its own bounds: the icon font's glyphs sit low in their line,
/// so centring the line would put them below the middle.
pub fn glyph(ui: &Ui, center: Pos2, icon: MaterialIcon, size: f32, color: egui::Color32) {
    let font = FontId::new(size, icon.font_family());
    let galley = ui.painter().layout_no_wrap(icon.codepoint.to_owned(), font, color);
    let bounds = if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds
    } else {
        galley.rect
    };
    ui.painter().galley(center - bounds.center().to_vec2(), galley, color);
}
