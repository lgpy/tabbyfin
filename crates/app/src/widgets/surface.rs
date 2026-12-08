//! The raised panel: the theme's surface lifted off the backdrop by a soft shadow, with the
//! larger radius. The sign-in form, the dialogs and Settings' sections sit in one. Also what
//! goes on one: its heading, a waiting line, a notice, and the gaps between them.

use rune::{Color, El, col, el, row, text};

use crate::i18n::tr;
use crate::theme::{SPACE, Tokens, text as text_style};

/// The room inside a surface.
pub const PADDING: f32 = 28.;

/// The vertical gaps on a surface, named by what they separate so a screen picks one rather
/// than a number. A field's label sits SPACE.xxs above its field (field::label).
///
/// Under the heading, before the step's content.
pub const GAP_HEADING: f32 = SPACE.xl;
/// Between groups: the saved accounts and the address under them, the last field and the main
/// button, a code and its waiting line, and the panel and the aside under it.
pub const GAP_GROUP: f32 = SPACE.lg;
/// Between fields, and under a notice or a waiting line.
pub const GAP_FIELD: f32 = SPACE.md;
/// Between the items of a list: rows, and buttons stacked under each other.
pub const GAP_ITEM: f32 = SPACE.sm;

/// A surface panel in `tokens`: fill, outline, radius, padding and shadow. The caller adds
/// its column of content as a child.
pub fn panel(tokens: &Tokens) -> El {
    el()
        .key("surface")
        .fill(tokens.surface)
        .border(1.0, tokens.surface_border)
        .radius(tokens.radius_surface)
        .shadow(12.0, 40.0, tokens.surface_shadow)
        .padding(PADDING)
}

/// A centred title in the surface's ink, with a quieter line under it: the top of a surface.
pub fn heading(title: &str, subtitle: &str, tokens: &Tokens, scale: f32) -> El {
    heading_lines(title, Some(subtitle), tokens, scale).center().w_full()
}

/// A heading against the surface's left edge, for a surface that isn't a centred form (a
/// dialog), with the quieter line only when there's one to say.
pub fn heading_left(title: &str, subtitle: Option<&str>, tokens: &Tokens, scale: f32) -> El {
    heading_lines(title, subtitle, tokens, scale)
}

fn heading_lines(title: &str, subtitle: Option<&str>, tokens: &Tokens, scale: f32) -> El {
    let mut lines = col()
        .key("heading")
        .gap(SPACE.xs)
        .child(text(title.to_owned()).font(text_style::style("2xl", scale)).color(tokens.ink));
    if let Some(subtitle) = subtitle {
        lines = lines.child(
            text(subtitle.to_owned())
                .font(text_style::style("base", scale))
                .color(tokens.ink_muted),
        );
    }
    lines
}

/// A small spinner and a muted line beside it, centred together on the panel's width: what
/// the surface is waiting for ("Waiting for approval…").
pub fn waiting(line: &str, tokens: &Tokens, scale: f32) -> El {
    row()
        .key("waiting")
        .w_full()
        .center()
        .gap(SPACE.sm)
        .child(spinner(14.0, tokens.ink_muted))
        .child(text(line.to_owned()).font(text_style::style("sm", scale)).color(tokens.ink_muted))
}

/// A spinning arc of `size`, in `color`. It turns by the wall clock, so it only moves when
/// something else keeps frames coming (a busy login polls at 20 Hz while it waits).
pub fn spinner(size: f32, color: Color) -> El {
    rune::canvas_with(move |_size, _scale| spinner_shape(size, color))
        .key("spinner")
        .size(size, size)
}

fn spinner_shape(size: f32, color: Color) -> rune::Shape {
    use std::f32::consts::TAU;
    // A three-quarter arc, turning by the wall clock's sub-second fraction.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64()) as f32;
    let start = (now * TAU) % TAU;
    let r = size / 2.;
    let c = [r, r];
    let mut path = rune::Path::new();
    let steps = 24;
    for i in 0..=steps {
        let a = start + (i as f32 / steps as f32) * TAU * 0.75;
        let p = [c[0] + r * a.cos(), c[1] + r * a.sin()];
        if i == 0 {
            path = path.move_to(p);
        } else {
            path = path.line_to(p);
        }
    }
    rune::Shape::new().stroke_path(&path, (size / 7.).max(1.5), rune::LineCap::Round, color)
}

/// What a notice tells the user, which picks its colour and icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something failed ("Wrong username or password.").
    Danger,
    /// Something to know that isn't a failure (a server starting up).
    Info,
    /// Something worked.
    Success,
    /// Something to weigh before going on (a connection that isn't encrypted).
    Warning,
}

impl Kind {
    /// What a screen reader says for the notice's icon.
    fn spoken(self) -> String {
        match self {
            Self::Danger => tr!("widget-error"),
            Self::Info => tr!("widget-information"),
            Self::Success => tr!("widget-success"),
            Self::Warning => tr!("widget-warning"),
        }
    }

    /// Kind::spoken in English, which the UI tests look the icon up by.
    #[cfg(test)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Danger => "Error",
            Self::Info => "Information",
            Self::Success => "Success",
            Self::Warning => "Warning",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Kind::Danger => "\u{f8b6}",
            Kind::Info => "\u{e88e}",
            Kind::Success => "\u{f0be}",
            Kind::Warning => "\u{e002}",
        }
    }

    fn colour(self, tokens: &Tokens) -> Color {
        match self {
            Kind::Danger => tokens.danger,
            Kind::Info => tokens.info,
            Kind::Success => tokens.success,
            Kind::Warning => tokens.warning,
        }
    }
}

/// A message boxed on the surface, under its heading: tinted and outlined in `kind`'s colour,
/// with that colour's icon before the message. The message itself is in the ink, since the
/// status colours are too pale for text on a light surface.
pub fn notice(kind: Kind, message: &str, tokens: &Tokens, scale: f32) -> El {
    let color = kind.colour(tokens);
    row()
        .key("notice")
        .role("status")
        .label(kind.spoken())
        .w_full()
        .gap(SPACE.sm)
        .padding(12.0)
        .radius(tokens.radius_control)
        .fill(color.alpha(0.1))
        .border(1.0, color)
        .child(
            text(kind.glyph())
                .font(text_style::icon_at(text_style::LG * scale, true))
                .color(color),
        )
        .child(text(message.to_owned()).font(text_style::style("base", scale)).color(tokens.ink))
}