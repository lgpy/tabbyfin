//! What a menu lists. Opening one, and closing it again, is [`super::layers`]'.

use std::rc::Rc;

use rune::{El, Icon, Tx, col, el, icon, row};

use super::{icons, phrase, popover, unavailable};
use crate::screens::State;
use crate::theme::{self, Look};

type Act = Rc<dyn Fn(&mut State, &mut Tx)>;

/// A colour an icon can take beyond the muted default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// A watched tick's green.
    Success,
    /// A favorite's red.
    Red,
}

/// A line of a menu.
pub enum Entry {
    Item(Item),
    /// A muted title over the rows under it.
    Heading(String),
    Separator,
}

impl Entry {
    /// The label of a row, or nothing for a heading or separator.
    pub fn label(&self) -> Option<&str> {
        match self {
            Entry::Item(item) => Some(&item.label),
            Entry::Heading(_) | Entry::Separator => None,
        }
    }
}

/// A row that does something, or that is one of the choices.
#[must_use]
pub struct Item {
    pub(super) key: String,
    pub(super) label: String,
    icon: Option<&'static Icon>,
    tint: Option<Tint>,
    note: Option<String>,
    detail: Option<String>,
    checked: Option<bool>,
    toggled: Option<bool>,
    danger: bool,
    disabled: bool,
    pub(super) stays: bool,
    pub(super) act: Act,
}

impl Item {
    pub fn new(key: impl Into<String>, label: impl Into<String>, act: impl Fn(&mut State, &mut Tx) + 'static) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon: None,
            tint: None,
            note: None,
            detail: None,
            checked: None,
            toggled: None,
            danger: false,
            disabled: false,
            stays: false,
            act: Rc::new(act),
        }
    }

    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The icon in a colour of its own: a watched tick's green, a favorite's red.
    pub fn tint(mut self, tint: Tint) -> Self {
        self.tint = Some(tint);
        self
    }

    /// A few muted words at the row's end.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// A muted line under the label.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// One of the choices, ticked while it's the one.
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    /// A state turned on or off by picking it (Watched, Favorite), which its icon shows.
    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Picking it leaves the menu open, for a list that ticks several.
    pub fn stays(mut self) -> Self {
        self.stays = true;
        self
    }

    fn build(self, look: Look) -> El {
        let ink = if self.danger { look.danger } else { look.ink };
        let lit = if self.danger {
            look.danger.alpha(0.14)
        } else {
            look.inset_hover
        };
        let mut words = col()
            .grow(1.)
            .shrink()
            .child(phrase(look, theme::SM, ink, self.label.clone()).truncate());
        if let Some(detail) = self.detail {
            words = words.child(phrase(look, theme::XS, look.ink_muted, detail).truncate());
        }
        let mut line = row()
            .key(self.key)
            .w_full()
            .min_h(36.)
            .shrink_by(0.)
            .px(10.)
            .py(4.)
            .gap(10.)
            .items_center()
            .radius(10.);
        if let Some(glyph) = self.icon {
            let colour = if self.danger {
                ink
            } else {
                match self.tint {
                    Some(Tint::Success) => look.success,
                    Some(Tint::Red) => look.red,
                    None => look.ink_muted,
                }
            };
            line = line.child(icon(glyph, 18.).color(colour));
        }
        line = line.child(words);
        if let Some(note) = self.note {
            line = line.child(phrase(look, theme::XS, look.ink_muted, note).nowrap());
        }
        if self.checked.is_some() {
            // The room stays, so the words don't move as the tick does.
            let tick = icon(&icons::CHECK, 16.).color(look.brand);
            line = line.child(tick.opacity(if self.checked == Some(true) { 1. } else { 0. }));
        }
        let (act, stays) = (self.act, self.stays);
        line = line
            .role(if self.checked.is_some() || self.toggled.is_some() {
                "menuitemcheckbox"
            } else {
                "menuitem"
            })
            .label(self.label)
            .focusable(true)
            .press_on_return()
            .focus_highlight(lit)
            .on_press(move |state: &mut State, tx: &mut Tx| {
                if !stays {
                    state.close_popup();
                }
                act(state, tx);
            });
        if let Some(on) = self.checked.or(self.toggled) {
            line = line.checked(on);
        }
        if self.disabled { unavailable(line) } else { line }
    }
}

/// The panel a menu's rows sit in, walked with the arrows.
pub fn menu_panel(look: Look, entries: Vec<Entry>) -> El {
    let rows = entries.into_iter().map(|entry| match entry {
        Entry::Item(item) => item.build(look),
        Entry::Heading(words) => phrase(look, theme::XS, look.ink_muted, words).px(10.).pt(6.).pb(2.),
        Entry::Separator => el().w_full().h(1.).my(4.).shrink_by(0.).fill(look.surface_border),
    });
    popover(look)
        .min_w(220.)
        .max_w(420.)
        .padding(6.)
        .gap(1.)
        .scroll(rune::ScrollSpec::default())
        .role("menu")
        .focus_group()
        .children(rows)
}
