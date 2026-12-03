//! A button's contents with a material icon before the label: the SyncPlay panel's toggles. And
//! the app's own buttons: [`brand`] for a screen's main action (or
//! [`danger`] when it deletes something), [`quiet`] for the ones beside it, [`text`] for a small
//! written-out action in a row of controls, and [`brand_icon_wide`] and [`quiet_icon`] for a page's row
//! of actions (the item page's).

use egui::accesskit::Role;
use egui::text::LayoutJob;
use egui::{
    Align, Button, Color32, FontId, Rect, Response, RichText, Sense, Spinner, Stroke, TextFormat, Ui, Vec2, WidgetInfo,
    WidgetText, pos2, vec2,
};
use egui_material_icons::MaterialIcon;

use crate::motion;
use crate::theme::{self, text};
use crate::widgets::focus::{self, Place};
use crate::widgets::round_button;

/// The room between the icon and the label: fixed, where spaces would be the font's width.
const GAP: f32 = 8.;

/// `icon` at `icon_size`, then `label` (none when empty) in `font`, both in `color` and centred
/// on the line's middle: left to the baseline, a large icon would sit low beside its label.
/// Kept as a `LayoutJob` so a selected button doesn't recolour it.
pub fn icon_text(icon: MaterialIcon, icon_size: f32, label: &str, font: FontId, color: Color32) -> WidgetText {
    let format = |font_id| TextFormat {
        font_id,
        color,
        valign: Align::Center,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(icon.codepoint, 0., format(FontId::new(icon_size, icon.font_family())));
    if !label.is_empty() {
        job.append(label, GAP, format(font));
    }
    WidgetText::LayoutJob(job.into())
}

/// The height of the cozy look's buttons: roomier than egui's 32 points.
pub const COZY_HEIGHT: f32 = 42.;

/// Whether a cozy button takes clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    Disabled,
    /// What it started is running: disabled, with a spinner at its right end and its label
    /// where it was.
    Loading,
}

/// Whether a cozy button is a stop for Tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// Tab reaches it and Space or Enter presses it, as on the sign-in form.
    Tab,
    /// Clicks only (`Sense::CLICK`): for a dialog, whose keys are its own (`widgets/dialog.rs`),
    /// and for any screen where egui's focus would take Space or Enter from it.
    Skip,
}

/// The cozy look's main action: a [`theme::Tokens::brand`] button `width` wide, its label
/// centred.
pub fn brand(ui: &mut Ui, label: &str, width: f32, state: State, focus: Focus) -> Response {
    let tokens = theme::tokens_of(ui);
    let colors = [tokens.brand, tokens.brand_hover, tokens.brand_foreground];
    filled(ui, label, width, state, focus, colors)
}

/// [`brand`] for a main action that deletes something, in
/// [`theme::Tokens::danger_action`].
pub fn danger(ui: &mut Ui, label: &str, width: f32, state: State, focus: Focus) -> Response {
    let tokens = theme::tokens_of(ui);
    let colors = [
        tokens.danger_action,
        tokens.danger_action_hover,
        tokens.danger_action_foreground,
    ];
    filled(ui, label, width, state, focus, colors)
}

/// A cozy button filled with `fill`, `hover` under the pointer, its label in `ink`.
fn filled(
    ui: &mut Ui,
    label: &str,
    width: f32,
    state: State,
    focus: Focus,
    [fill, hover, ink]: [Color32; 3],
) -> Response {
    let radius = theme::tokens_of(ui).radius_control;
    let label = RichText::new(label).font(text::font(ui, "base")).color(ink);
    centred(ui, width, |ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for visuals in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            visuals.weak_bg_fill = fill;
            visuals.bg_stroke = Stroke::NONE;
        }
        widgets.hovered.weak_bg_fill = hover;
        widgets.active.weak_bg_fill = hover;
        add(ui, cozy(label, width, radius, focus), state, ink)
    })
}

/// A cozy action that isn't the main one: outlined, on the surface, the same size as [`brand`].
pub fn quiet(ui: &mut Ui, label: &str, width: f32, state: State, focus: Focus) -> Response {
    let color = ui.visuals().widgets.inactive.fg_stroke.color;
    quiet_in(ui, label, None, width, state, focus, color)
}

/// A [`quiet`] button whose label is in [`theme::Tokens::danger`], for an action that leaves or
/// loses something but isn't the view's main one (*Leave group*).
pub fn quiet_danger(ui: &mut Ui, label: &str, width: f32, state: State, focus: Focus) -> Response {
    let danger = theme::tokens_of(ui).danger;
    quiet_in(ui, label, Some(danger), width, state, focus, danger)
}

fn quiet_in(
    ui: &mut Ui,
    label: &str,
    label_color: Option<Color32>,
    width: f32,
    state: State,
    focus: Focus,
    spinner: Color32,
) -> Response {
    let radius = theme::tokens_of(ui).radius_control;
    let mut label = RichText::new(label).font(text::font(ui, "base"));
    if let Some(color) = label_color {
        label = label.color(color);
    }
    centred(ui, width, |ui| {
        add(ui, cozy(label, width, radius, focus), state, spinner)
    })
}

/// Adds a cozy button in `state`; a loading one's spinner is in `color`, dimmed with the rest
/// of the button, at its right end so the label doesn't move.
fn add(ui: &mut Ui, button: Button<'_>, state: State, color: Color32) -> Response {
    ui.add_enabled_ui(state == State::Ready, |ui| {
        let from = motion::shapes_from(ui);
        let response = ui.add(button);
        motion::sink(ui, from, &response);
        if state == State::Loading {
            let size = 18.;
            let inset = (COZY_HEIGHT - size) / 2.;
            let center = pos2(response.rect.right() - inset - size / 2., response.rect.center().y);
            Spinner::new()
                .size(size)
                .color(color)
                .paint_at(ui, Rect::from_center_size(center, Vec2::splat(size)));
        }
        response
    })
    .inner
}

/// The icon's size on [`brand_icon_wide`] and [`quiet_icon`].
pub const ICON_SIZE: f32 = 22.;
/// [`brand_icon_wide`]'s room each side of its icon and label.
const ICON_PADDING: f32 = 18.;

/// [`brand`] with `icon` before `label`, at least `width` wide with its content centred, for a
/// main action on a page rather than a panel: a phone's item page has Play across the page.
/// Clicks only: the page's keys are its own, so `ringed` draws the keyboard's ring while its
/// cursor is on it.
pub fn brand_icon_wide(ui: &mut Ui, icon: MaterialIcon, label: &str, ringed: bool, width: f32) -> Response {
    let tokens = theme::tokens_of(ui);
    let content = icon_text(icon, ICON_SIZE, label, text::font(ui, "base"), tokens.brand_foreground);
    let from = motion::shapes_from(ui);
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            for visuals in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
                visuals.weak_bg_fill = tokens.brand;
                visuals.bg_stroke = Stroke::NONE;
            }
            widgets.hovered.weak_bg_fill = tokens.brand_hover;
            widgets.active.weak_bg_fill = tokens.brand_hover;
            ui.spacing_mut().button_padding.x = ICON_PADDING;
            ui.add(
                Button::new(content)
                    .corner_radius(tokens.radius_control)
                    .sense(egui::Sense::CLICK)
                    .min_size(vec2(width, COZY_HEIGHT)),
            )
        })
        .inner;
    if ringed {
        focus::ring(ui, response.rect, tokens.radius_control as f32, Place::Outside);
    }
    motion::sink(ui, from, &response);
    response
}

/// A [`quiet`] square holding an icon, [`COZY_HEIGHT`] across: outlined on the surface, the
/// icon in `ink_muted` (`ink` under the pointer). `on` makes it a toggle, which while on is
/// `inset_hover` with its outline and icon in `brand`. `icon_scale` grows the icon (a pop as a
/// toggle turns on). Clicks only, named and tooltipped by `label`; `ringed` draws the
/// keyboard's ring for a page that keeps its own cursor.
pub fn quiet_icon(
    ui: &mut Ui,
    icon: MaterialIcon,
    label: &str,
    on: Option<bool>,
    icon_scale: f32,
    ringed: bool,
) -> Response {
    let tokens = theme::tokens_of(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(COZY_HEIGHT), egui::Sense::CLICK);
    let from = motion::shapes_from(ui);
    match on {
        Some(on) => response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label)),
        None => response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label)),
    }
    let on = on == Some(true);
    let hovered = response.hovered();
    let fill = if on || hovered {
        tokens.inset_hover
    } else {
        tokens.surface
    };
    let outline = if on { tokens.brand } else { tokens.surface_border };
    ui.painter().rect(
        rect,
        tokens.radius_control,
        fill,
        Stroke::new(1., outline),
        egui::StrokeKind::Inside,
    );
    let color = if on {
        tokens.brand
    } else if hovered {
        tokens.ink
    } else {
        tokens.ink_muted
    };
    round_button::glyph(ui, rect.center(), icon, ICON_SIZE * icon_scale, color);
    if ringed {
        focus::ring(ui, rect, tokens.radius_control as f32, Place::Outside);
    }
    motion::sink(ui, from, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// The frosted fill of the floating bar and a hero's actions over a picture: the surface colour
/// at 82 %, so the picture shows through as a tint and bright art doesn't swallow the controls.
pub fn frost(tokens: &theme::Tokens) -> Color32 {
    tokens.surface.gamma_multiply(0.82)
}

/// The height of the buttons that sit over a picture: the hero's actions and the floating bar's
/// account menu. A little taller than [`COZY_HEIGHT`], so they read as one size beside a 44-point
/// round toggle.
pub const OVER_PICTURE: f32 = 44.;

/// How wide [`frosted`] draws `label`: the icon's and the paddings' 62 points and the label's
/// own width, for a row that lays itself out before drawing.
pub fn frosted_width(ui: &Ui, label: &str) -> f32 {
    62. + ui
        .painter()
        .layout_no_wrap(label.to_owned(), text::font(ui, "base"), theme::tokens_of(ui).ink)
        .size()
        .x
}

/// A frosted button over a picture: [`OVER_PICTURE`] tall, as wide as its icon and label need,
/// `radius_control`, the frosted fill with a `surface_border` outline, the icon in `ink`. Under
/// the pointer it fills with `surface` and its outline goes to `ink_muted`. Clicks only, named
/// and tooltipped by `label`; `ringed` draws a page cursor's ring.
pub fn frosted(ui: &mut Ui, icon: MaterialIcon, label: &str, ringed: bool) -> Response {
    let tokens = theme::tokens_of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(frosted_width(ui, label), OVER_PICTURE), Sense::CLICK);
    // A finger's 48 points on a touch screen, whatever the button's drawn size.
    let response = crate::layout::grow(ui, response, Sense::CLICK);
    let from = motion::shapes_from(ui);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let hovered = response.hovered();
    let fill = if hovered { tokens.surface } else { frost(tokens) };
    let outline = if hovered {
        tokens.ink_muted
    } else {
        tokens.surface_border
    };
    ui.painter().rect(
        rect,
        tokens.radius_control,
        fill,
        Stroke::new(1., outline),
        egui::StrokeKind::Inside,
    );
    round_button::glyph(ui, pos2(rect.left() + 24., rect.center().y), icon, 20., tokens.ink);
    ui.painter().text(
        pos2(rect.left() + 42., rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        text::font(ui, "base"),
        tokens.ink,
    );
    if ringed {
        focus::ring(ui, rect, tokens.radius_control as f32, Place::Outside);
    }
    motion::sink(ui, from, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// A round frosted button over a picture: the bar's Search, SyncPlay and cast buttons and a
/// hero's round toggles. `size` across with an `icon_size` icon; frosted with a `surface_border`
/// outline at rest, `surface` under the pointer. `on` makes it a toggle: `inset_hover` with a
/// `brand` outline and icon while on, and off it says so to AccessKit, where `None` is a plain
/// button. Clicks only, named and tooltipped by `label`; `ringed` draws a page cursor's ring
/// outside it.
#[allow(clippy::too_many_arguments)]
pub fn frosted_round(
    ui: &mut Ui,
    icon: MaterialIcon,
    label: &str,
    size: f32,
    icon_size: f32,
    on: Option<bool>,
    ringed: bool,
) -> Response {
    frosted_round_in(ui, icon, label, size, icon_size, on, ringed, true)
}

/// [`frosted_round`] that is there but can't be used just now (the cast button while a SyncPlay
/// group has the room): dimmed, and taking no clicks.
pub fn frosted_round_disabled(ui: &mut Ui, icon: MaterialIcon, label: &str, size: f32, icon_size: f32) -> Response {
    frosted_round_in(ui, icon, label, size, icon_size, None, false, false)
}

/// [`frosted_round`]'s look painted over `rect` without a widget of its own, for a control that
/// is something else at rest (the bar's app icon, which is Back under the pointer): `surface`
/// with an `ink_muted` outline while `hovered`, frosted otherwise, and the page cursor's ring
/// when `ringed`.
pub fn frosted_disc(ui: &Ui, rect: Rect, icon: MaterialIcon, icon_size: f32, hovered: bool, ringed: bool) {
    let tokens = theme::tokens_of(ui);
    let (fill, outline) = if hovered {
        (tokens.surface, tokens.ink_muted)
    } else {
        (frost(tokens), tokens.surface_border)
    };
    let radius = rect.width().min(rect.height()) / 2.;
    ui.painter()
        .circle(rect.center(), radius, fill, Stroke::new(1., outline));
    round_button::glyph(ui, rect.center(), icon, icon_size, tokens.ink);
    if ringed {
        focus::ring(ui, rect, radius, Place::Outside);
    }
}

#[allow(clippy::too_many_arguments)]
fn frosted_round_in(
    ui: &mut Ui,
    icon: MaterialIcon,
    label: &str,
    size: f32,
    icon_size: f32,
    on: Option<bool>,
    ringed: bool,
    enabled: bool,
) -> Response {
    let tokens = theme::tokens_of(ui);
    let sense = if enabled { Sense::CLICK } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let response = crate::layout::grow(ui, response, sense);
    let from = motion::shapes_from(ui);
    match on {
        Some(on) => response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, label)),
        None => response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label)),
    }
    let hovered = enabled && response.hovered();
    let lit = on == Some(true);
    if lit {
        ui.painter().circle(
            rect.center(),
            size / 2.,
            tokens.inset_hover,
            Stroke::new(1., tokens.brand),
        );
        round_button::glyph(ui, rect.center(), icon, icon_size, tokens.brand);
        if ringed {
            focus::ring(ui, rect, size / 2., Place::Outside);
        }
    } else if !enabled {
        ui.painter().circle(
            rect.center(),
            size / 2.,
            frost(tokens),
            Stroke::new(1., tokens.surface_border),
        );
        round_button::glyph(ui, rect.center(), icon, icon_size, tokens.ink.gamma_multiply(0.45));
        if ringed {
            focus::ring(ui, rect, size / 2., Place::Outside);
        }
    } else {
        frosted_disc(ui, rect, icon, icon_size, hovered, ringed);
    }
    if !enabled {
        return response.on_hover_text(label);
    }
    motion::sink(ui, from, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// A phone hero's main action: `width` × 48, `brand`, its icon and label centred together, a
/// note at its right end (the time left) and, while `progress` is given, the watched share of
/// it darkened from the left (black at 18 % in the dark theme, 24 % in the light): the progress
/// is the button's own fill, with no separate bar. Clicks only; `ringed` draws a page cursor's
/// ring.
pub fn brand_wide(
    ui: &mut Ui,
    icon: MaterialIcon,
    label: &str,
    note: Option<&str>,
    progress: Option<f32>,
    width: f32,
    ringed: bool,
) -> Response {
    let tokens = theme::tokens_of(ui);
    let height = 48.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::CLICK);
    let response = crate::layout::grow(ui, response, Sense::CLICK);
    let from = motion::shapes_from(ui);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let fill = if response.hovered() {
        tokens.brand_hover
    } else {
        tokens.brand
    };
    ui.painter().rect_filled(rect, tokens.radius_control, fill);
    if let Some(fraction) = progress {
        let mut done = rect;
        done.set_width(rect.width() * fraction.clamp(0., 1.));
        let radius = tokens.radius_control;
        let corners = egui::CornerRadius {
            nw: radius,
            sw: radius,
            ne: 0,
            se: 0,
        };
        let shade = if tokens.dark {
            Color32::from_black_alpha(46)
        } else {
            Color32::from_black_alpha(60)
        };
        ui.painter().rect_filled(done, corners, shade);
    }
    let label_w = ui
        .painter()
        .layout_no_wrap(label.to_owned(), text::font(ui, "base"), tokens.brand_foreground)
        .size()
        .x;
    let note_w = note.map_or(0., |note| {
        ui.painter()
            .layout_no_wrap(note.to_owned(), text::font(ui, "xs"), tokens.brand_foreground)
            .size()
            .x
            + 14.
    });
    let content = 30. + label_w;
    let x = rect.center().x - (content + note_w) / 2. + 2.;
    round_button::glyph(ui, pos2(x + 12., rect.center().y), icon, 24., tokens.brand_foreground);
    ui.painter().text(
        pos2(x + 30., rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        text::font(ui, "base"),
        tokens.brand_foreground,
    );
    if let Some(note) = note {
        ui.painter().text(
            pos2(rect.right() - 16., rect.center().y),
            egui::Align2::RIGHT_CENTER,
            note,
            text::font(ui, "xs"),
            tokens.brand_foreground.gamma_multiply(0.8),
        );
    }
    if ringed {
        focus::ring(ui, rect, tokens.radius_control as f32, Place::Outside);
    }
    motion::sink(ui, from, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// [`brand_icon_wide`] for a hero, over a picture: [`OVER_PICTURE`] tall, as wide as its icon and
/// label need plus room for `note` at its right end (a resume point's "1h 2m left", in `xs` at
/// 75 % of the label's colour). Clicks only; `ringed` draws a page cursor's ring.
pub fn brand_note(ui: &mut Ui, icon: MaterialIcon, label: &str, note: Option<&str>, ringed: bool) -> Response {
    let tokens = theme::tokens_of(ui);
    let label_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), text::font(ui, "base"), tokens.brand_foreground)
        .size()
        .x;
    let note_width = note.map_or(0., |note| {
        ui.painter()
            .layout_no_wrap(note.to_owned(), text::font(ui, "xs"), tokens.brand_foreground)
            .size()
            .x
            + 14.
    });
    let (rect, response) = ui.allocate_exact_size(vec2(64. + label_width + note_width, OVER_PICTURE), Sense::CLICK);
    let response = crate::layout::grow(ui, response, Sense::CLICK);
    let from = motion::shapes_from(ui);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let fill = if response.hovered() {
        tokens.brand_hover
    } else {
        tokens.brand
    };
    ui.painter().rect_filled(rect, tokens.radius_control, fill);
    round_button::glyph(
        ui,
        pos2(rect.left() + 26., rect.center().y),
        icon,
        24.,
        tokens.brand_foreground,
    );
    ui.painter().text(
        pos2(rect.left() + 44., rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        text::font(ui, "base"),
        tokens.brand_foreground,
    );
    if let Some(note) = note {
        ui.painter().text(
            pos2(rect.right() - 16., rect.center().y),
            egui::Align2::RIGHT_CENTER,
            note,
            text::font(ui, "xs"),
            tokens.brand_foreground.gamma_multiply(0.75),
        );
    }
    if ringed {
        focus::ring(ui, rect, tokens.radius_control as f32, Place::Outside);
    }
    motion::sink(ui, from, &response);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// A link-like button in the muted ink, for an aside under a panel ("Use another server").
pub fn subtle(ui: &mut Ui, label: &str) -> Response {
    let tokens = theme::tokens_of(ui);
    let label = RichText::new(label)
        .font(text::font(ui, "sm"))
        .color(tokens.ink_muted)
        .underline();
    ui.add(Button::new(label).frame(false))
}

/// A link in the text it sits in: `label` then a ›, and under the pointer an underline
/// across it, so it reads as a link without a colour of its own. `size` is a key of the text
/// table; named to AccessKit by `label`, without the ›.
pub fn link(ui: &mut Ui, label: &str, size: &str) -> Response {
    let tokens = theme::tokens_of(ui);
    let font = text::font(ui, size);
    let galley = ui
        .painter()
        .layout_no_wrap(format!("{label} ›"), font, tokens.ink_muted);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, label));
    if response.hovered() {
        let stroke = Stroke::new(1., tokens.ink_muted);
        ui.painter().hline(rect.x_range(), rect.bottom() - 1., stroke);
    }
    ui.painter().galley(rect.min, galley, tokens.ink_muted);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A small action written out in [`theme::Tokens::brand`], with no frame, for a row of
/// controls where a button would be one box too many (*Clear filters* in the library's
/// toolbar). Disabled, it's dimmed like any disabled widget. Clicks only, like the toolbar it
/// sits in: a page with a cursor rings it itself.
pub fn text(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let tokens = theme::tokens_of(ui);
    let label = RichText::new(label).font(text::font(ui, "sm")).color(tokens.brand);
    ui.add_enabled(enabled, Button::new(label).frame(false).sense(egui::Sense::CLICK))
}

/// The app's rounder, taller button, with its own radius so a `Ui` that changed the
/// widgets' radius doesn't change it.
fn cozy(label: RichText, width: f32, radius: u8, focus: Focus) -> Button<'static> {
    let button = Button::new(label)
        .corner_radius(radius)
        .min_size(vec2(width, COZY_HEIGHT));
    match focus {
        Focus::Tab => button,
        Focus::Skip => button.sense(egui::Sense::CLICK),
    }
}

/// A button centres its contents with the layout of the `Ui` drawing it.
fn centred(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    ui.allocate_ui_with_layout(vec2(width, COZY_HEIGHT), egui::Layout::top_down(Align::Center), add)
        .inner
}
