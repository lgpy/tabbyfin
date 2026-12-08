//! A person, an account or a group as one row of a list: their avatars, a title and a quieter
//! line under it, and at the right end an optional ✕ to remove them or a compact brand action.
//! The sign-in screen lists its saved accounts this way and the SyncPlay panel the groups to join.
//!
//! The row is one button; the ✕ is a second one after it. Presses come back through the
//! caller's handlers, chained onto the returned element's parts by the builder's closures.

use rune::{Color, El, Tx, el, row, text};

use crate::app::State;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::{avatar, badge};

const HEIGHT: f32 = 56.;
const AVATAR_RADIUS: f32 = 18.;
/// The avatars of a row with several people: smaller, so three fit, and overlapping.
const STACK_RADIUS: f32 = 14.;
/// How far each avatar of a stack sits from the one before it.
const STACK_STEP: f32 = 18.;
/// At most this many avatars in a stack.
const STACK_MAX: usize = 3;
/// The room left of the avatar, and between it and the text.
const INSET: f32 = 12.;
/// The ✕'s square at the row's right end.
const REMOVE_SIZE: f32 = 32.;
/// The action's compact button, the toasts' size.
const ACTION_H: f32 = 30.;

pub struct AvatarRow<'a> {
    /// Whose avatars it shows: one for a person, up to three overlapping for a group.
    names: &'a [&'a str],
    title: &'a str,
    subtitle: &'a str,
    /// What a screen reader says for the row.
    label: &'a str,
    /// A dot in this colour before the subtitle: the state of what the row stands for.
    status: Option<Color>,
    /// The ✕'s tooltip, or None for a row that can't be removed.
    remove: Option<&'a str>,
    /// A compact brand button's label at the row's right end, saying what the row does.
    action: Option<&'a str>,
    /// The keyboard is on it, for a list that keeps its own keyboard rather than focus.
    highlighted: bool,
}

impl<'a> AvatarRow<'a> {
    pub fn new(names: &'a [&'a str], title: &'a str, subtitle: &'a str, label: &'a str) -> Self {
        Self {
            names,
            title,
            subtitle,
            label,
            status: None,
            remove: None,
            action: None,
            highlighted: false,
        }
    }

    pub fn status(mut self, color: Color) -> Self {
        self.status = Some(color);
        self
    }

    /// A ✕ at the right end with this tooltip.
    pub fn remove(mut self, tooltip: &'a str) -> Self {
        self.remove = Some(tooltip);
        self
    }

    /// A compact brand button with this label at the right end, in place of a ✕.
    pub fn action(mut self, label: &'a str) -> Self {
        self.action = Some(label);
        self
    }

    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    /// Draws the row across the width it's given. `on_press` is the row's press, `on_remove`
    /// the ✕'s (ignored unless .remove was set).
    pub fn build<F, G>(self, tokens: &Tokens, scale: f32, enabled: bool, on_press: F, on_remove: G) -> El
    where
        F: Fn(&mut State) + 'static,
        G: Fn(&mut State) + 'static,
    {
        let t = tokens;
        let fill = if self.highlighted { t.inset_hover } else { t.inset };
        let mut avatars = row().key("avatars").center_y();
        match self.names {
            [name] => {
                avatars = avatars.child(avatar::circle(name, AVATAR_RADIUS * scale, t));
            }
            names => {
                let shown = &names[..names.len().min(STACK_MAX)];
                for name in shown {
                    avatars = avatars.child(
                        el()
                            .key("stack-ring")
                            .size((STACK_RADIUS + 2.) * 2. * scale, (STACK_RADIUS + 2.) * 2. * scale)
                            .radius((STACK_RADIUS + 2.) * scale)
                            .fill(fill)
                            .center()
                            .child(avatar::circle(name, STACK_RADIUS * scale, t)),
                    );
                }
                let _ = STACK_STEP;
            }
        }
        let mut words = rune::col()
            .key("words")
            .grow(1.0)
            .shrink()
            .gap(2.0)
            .child(text(self.title.to_owned()).font(text_style::style("base", scale)).color(t.ink));
        let mut subtitle = row().key("subtitle").center_y().gap(6.0);
        if let Some(color) = self.status {
            subtitle = subtitle.child(badge::dot(badge::DOT_SMALL * scale, color));
        }
        subtitle = subtitle.child(
            text(self.subtitle.to_owned())
                .font(text_style::style("xs", scale))
                .color(t.ink_muted),
        );
        words = words.child(subtitle);

        let mut row_el = row()
            .key("avatar-row")
            .role("button")
            .label(self.label.to_owned())
            .w_full()
            .h(HEIGHT * scale)
            .radius(t.radius_control)
            .fill(fill)
            .hover(t.inset_hover)
            .px(INSET)
            .gap(INSET)
            .center_y()
            .focusable(enabled)
            .child(avatars)
            .child(words);
        if let Some(action) = self.action {
            let label = action.to_owned();
            row_el = row_el.child(
                el()
                    .key("row-action")
                    .h(ACTION_H * scale)
                    .px(INSET)
                    .radius(10.0)
                    .fill(t.brand)
                    .center()
                    .child(
                        text(label)
                            .font(text_style::style("sm", scale))
                            .color(t.brand_foreground),
                    ),
            );
        }
        if self.remove.is_some() {
            row_el = row_el.child(
                el()
                    .key("row-remove")
                    .size(REMOVE_SIZE * scale, REMOVE_SIZE * scale)
                    .radius(REMOVE_SIZE * scale / 2.)
                    .center()
                    .role("button")
                    .label(self.remove.unwrap_or_default().to_owned())
                    .child(
                        text("\u{e5cd}")
                            .font(text_style::icon_at(20.0 * scale, true))
                            .color(t.ink_muted),
                    )
                    .on_press(on_remove),
            );
        }
        row_el.on_press(on_press)
    }
}