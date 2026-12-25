//! Buttons: the view's main action and its alternatives, and the round ones that hold an icon.

use rune::{Color, El, Icon, Transition, el, icon, row};

use super::{control, motion, phrase, ring, spinner, spread, unavailable};
use crate::theme::{self, Look};

/// Whether a button can be pressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Ready {
    #[default]
    Usable,
    Disabled,
    /// Its work is running: it shows a spinner and takes no press.
    Loading,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Brand,
    Danger,
    Quiet,
    QuietDanger,
    Frosted,
    Link,
    Text,
}

/// A button with its words written out. The caller adds what it does with `on_press`.
#[must_use]
pub struct Button {
    key: String,
    label: String,
    kind: Kind,
    icon: Option<&'static Icon>,
    note: Option<String>,
    filled: Option<f32>,
    min_w: f32,
    ready: Ready,
    height: f32,
    wide: bool,
}

impl Button {
    fn new(kind: Kind, key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            kind,
            icon: None,
            note: None,
            filled: None,
            min_w: 0.,
            ready: Ready::Usable,
            height: 42.,
            wide: false,
        }
    }

    /// The view's one main action.
    pub fn brand(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::Brand, key, label)
    }

    /// A main action that deletes something.
    pub fn danger(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::Danger, key, label)
    }

    /// A real alternative to the main action.
    pub fn quiet(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::Quiet, key, label)
    }

    /// Leaving or losing something that isn't the view's main action.
    pub fn quiet_danger(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::QuietDanger, key, label)
    }

    /// Over a picture.
    pub fn frosted(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::Frosted, key, label).height(44.)
    }

    /// A way out or aside, under a panel.
    pub fn link(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::Link, key, label).height(28.)
    }

    /// A small action in a row of controls, with no frame.
    pub fn text(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(Kind::Text, key, label).height(28.)
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Smaller words after the label: a resume point's time left.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into()).filter(|note: &String| !note.is_empty());
        self
    }

    /// How far through it is what the button carries on: that much of it is darker.
    pub fn filled(mut self, fraction: Option<f32>) -> Self {
        self.filled = fraction;
        self
    }

    pub fn min_w(mut self, width: f32) -> Self {
        self.min_w = width;
        self
    }

    pub fn ready(mut self, ready: Ready) -> Self {
        self.ready = ready;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// The small one inside a row or a toast.
    pub fn compact(self) -> Self {
        self.height(30.)
    }

    /// Across the width it's given.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    pub fn build(self, look: Look) -> El {
        let compact = self.height < 36.;
        let bare = matches!(self.kind, Kind::Link | Kind::Text);
        let ink = match self.kind {
            Kind::Brand => look.brand_foreground,
            Kind::Danger => look.danger_foreground,
            Kind::Quiet | Kind::Frosted => look.ink,
            Kind::QuietDanger => look.danger,
            Kind::Link => look.ink_muted,
            Kind::Text => look.brand,
        };
        let size = if compact { theme::SM } else { theme::BASE };
        let mut words = phrase(look, size, ink, self.label.clone()).nowrap();
        if matches!(self.kind, Kind::Brand | Kind::Danger) {
            words = words.font(look.medium(size));
        }
        if self.kind == Kind::Link {
            words = words.border_sides([0., 0., 1., 0.], ink.alpha(0.5));
        }
        let words = match self.note.clone() {
            Some(note) => row()
                .items_center()
                .gap(14.)
                .child(words)
                .child(phrase(look, 13., ink.alpha(0.85), note).nowrap()),
            None => words,
        };
        let mut button = row()
            .key(self.key)
            .h(self.height)
            .shrink_by(0.)
            .center()
            .gap(if compact { 6. } else { 10. })
            .radius(if compact { 10. } else { theme::RADIUS });
        button = if self.wide { button.w_full() } else { button };
        if self.min_w > 0. {
            button = button.min_w(self.min_w).justify_start();
        }
        button = match (bare, compact) {
            (true, _) => button.px(4.),
            (_, true) => button.px(12.),
            _ => button.px(18.),
        };
        button = match self.kind {
            Kind::Brand => button.fill(look.brand).hover_fill(look.brand_hover),
            Kind::Danger => button.fill(look.danger_action).hover_fill(look.danger_action_hover),
            Kind::Quiet | Kind::QuietDanger => button
                .fill(look.surface)
                .border(1., look.surface_border)
                .hover_fill(look.inset_hover),
            Kind::Frosted => button
                .fill(look.frost())
                .border(1., look.surface_border)
                .hover_fill(look.surface)
                .hover_border(look.ink_muted),
            Kind::Link | Kind::Text => button,
        };
        if let Some(filled) = self.filled.map(|filled| filled.clamp(0., 1.)) {
            let done = Color::BLACK.alpha(0.18);
            let left = Color::BLACK.alpha(0.);
            button = button.child(spread(el()).radius(theme::RADIUS).linear_gradient(
                std::f32::consts::FRAC_PI_2,
                [(0., done), (filled, done), (filled, left), (1., left)],
            ));
        }
        if let Some(glyph) = self.icon {
            button = button.child(icon(glyph, if compact { 16. } else { 20. }).color(ink));
        }
        let loading = self.ready == Ready::Loading;
        let words = if loading { words.opacity(0.) } else { words };
        button = ring(control(button.child(words), "button", self.label), look);
        match self.ready {
            Ready::Usable if bare => button,
            Ready::Usable => button.press_scale(motion::PRESS),
            Ready::Disabled => unavailable(button),
            // In the label's place, so the button keeps its width.
            Ready::Loading => unavailable(button).busy(true).child(
                el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .center()
                    .child(spinner(ink, 18.)),
            ),
        }
    }
}

/// One of a page's smaller actions over its picture: an icon and what it does. `help` says more,
/// `on` is for a toggle, and `popped` for one just turned on, whose icon pops in.
pub fn action(
    look: Look,
    key: String,
    glyph: &'static Icon,
    label: Option<String>,
    help: String,
    on: Option<bool>,
    popped: bool,
) -> El {
    let lit = on == Some(true);
    let ink = if lit { look.brand } else { look.ink };
    let mut mark = icon(glyph, 20.).color(ink);
    if popped && !look.still {
        mark = mark
            .key(format!("{key}-popped"))
            .transition(Transition::scale(0.7).allow_small_scale());
    }
    let mut button = row()
        .key(key)
        .h(look.grown(44.))
        .px(if label.is_some() { 14. } else { 12. })
        .gap(8.)
        .shrink_by(0.)
        .center()
        .radius(theme::RADIUS)
        .press_scale(motion::PRESS)
        .child(mark);
    if let Some(label) = label {
        button = button.child(phrase(look, theme::SM, look.ink, label).nowrap());
    }
    button = if lit {
        button.fill(look.inset_hover).border(1., look.brand)
    } else {
        button
            .fill(look.frost())
            .border(1., look.surface_border)
            .hover_fill(look.surface)
            .hover_border(look.ink_muted)
    };
    button = ring(control(button, "button", help.clone()), look).help(help);
    match on {
        Some(on) => button.a11y_selected(on),
        None => button,
    }
}
/// A round button holding an icon, named by its label, which is also its tooltip.
#[must_use]
pub struct Round {
    key: String,
    icon: &'static Icon,
    label: String,
    tooltip: Option<String>,
    size: f32,
    icon_size: f32,
    on: Option<bool>,
    frosted: bool,
    plain: bool,
    disabled: bool,
}

impl Round {
    pub fn new(key: impl Into<String>, icon: &'static Icon, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            icon,
            label: label.into(),
            tooltip: None,
            size: 40.,
            icon_size: 24.,
            on: None,
            frosted: false,
            plain: false,
            disabled: false,
        }
    }

    pub fn size(mut self, size: f32, icon_size: f32) -> Self {
        (self.size, self.icon_size) = (size, icon_size);
        self
    }

    /// A toggle, on or off.
    pub fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    /// Over a picture: it keeps a see-through surface behind it.
    pub fn frosted(mut self) -> Self {
        self.frosted = true;
        self
    }

    /// Over a picture with nothing behind it, its icon in ink.
    pub fn on_picture(mut self) -> Self {
        self.plain = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Something more than the label to show the pointer: its key, say.
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn build(self, look: Look) -> El {
        let on = self.on == Some(true);
        let rest = if self.frosted || self.plain {
            look.ink
        } else {
            look.ink_muted
        };
        let ink = if on { look.brand } else { rest };
        let mut glyph = icon(self.icon, self.icon_size).color(ink);
        if !on {
            glyph = glyph.group_color(look.ink);
        }
        let mut button = el()
            .key(self.key)
            .size(self.size, self.size)
            .shrink_by(0.)
            .center()
            .radius(self.size / 2.)
            .hover_group()
            .press_scale(motion::PRESS)
            .child(glyph);
        button = match (self.frosted, on) {
            (true, false) => button
                .fill(look.frost())
                .border(1., look.surface_border)
                .hover_fill(look.surface)
                .hover_border(look.ink_muted),
            (true, true) => button.fill(look.inset_hover).border(1., look.brand),
            (false, true) => button.fill(look.round_hover),
            (false, false) => button.hover(look.round_hover),
        };
        button = ring(control(button, "button", self.label.clone()), look).help(self.tooltip.unwrap_or(self.label));
        if let Some(on) = self.on {
            button = button.a11y_selected(on);
        }
        if self.disabled { unavailable(button) } else { button }
    }
}
