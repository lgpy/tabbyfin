//! Dialogs: a surface over the dimmed page that has the keyboard until it's closed. What they
//! hold is a type of its own that implements [`Dialog`]; [`Confirm`] is the plain question.

use std::any::Any;
use std::rc::Rc;

use rune::{El, Tx, col, row};
use tabbyfin_i18n::tr;

use super::{Button, Ready, phrase};
use crate::browse::Work;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};

/// What a dialog's poll came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Polled {
    Same,
    Changed,
    /// Its work is done.
    Close,
}

pub trait Dialog: Any {
    /// What's on the surface: a heading, the contents, and [`dialog_buttons`].
    fn view(&self, scene: Scene) -> El;

    /// Takes what finished. Runs whenever the app is woken.
    fn poll(&mut self, _work: &mut Work) -> Polled {
        Polled::Same
    }

    /// Its work can't be walked away from: Escape and a press outside leave it open.
    fn busy(&self) -> bool {
        false
    }

    fn width(&self) -> f32 {
        440.
    }
}

/// A dialog's title, and what it needs to say about it.
pub fn dialog_heading(look: Look, title: impl Into<String>, line: Option<String>) -> El {
    let mut heading = col().w_full().gap(4.).pb(16.).child(
        phrase(look, theme::XXL, look.ink, title)
            .key("dialog-title")
            .role("heading"),
    );
    if let Some(line) = line {
        heading = heading.child(phrase(look, theme::BASE, look.ink_muted, line).key("dialog-line"));
    }
    heading
}

/// A dialog's buttons at its bottom right: Cancel, then what it's for.
pub fn dialog_buttons(look: Look, ready: Ready, main: El) -> El {
    let cancel = if ready == Ready::Loading {
        Ready::Disabled
    } else {
        Ready::Usable
    };
    row()
        .w_full()
        .pt(20.)
        .gap(8.)
        .justify_end()
        .child(
            Button::quiet("dialog-cancel", tr!("widget-cancel"))
                .ready(cancel)
                .build(look)
                .on_press(|state: &mut State| state.close_dialog()),
        )
        .child(main.key("dialog-main"))
}

type Act = Rc<dyn Fn(&mut State, &mut Tx)>;

/// A question with one answer besides Cancel.
pub struct Confirm {
    title: String,
    line: String,
    answer: String,
    danger: bool,
    act: Act,
}

impl Confirm {
    pub fn new(
        title: impl Into<String>,
        line: impl Into<String>,
        answer: impl Into<String>,
        act: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            line: line.into(),
            answer: answer.into(),
            danger: false,
            act: Rc::new(act),
        }
    }

    /// The answer deletes something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

impl Dialog for Confirm {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let act = self.act.clone();
        let main = match self.danger {
            true => Button::danger("dialog-main", self.answer.clone()),
            false => Button::brand("dialog-main", self.answer.clone()),
        };
        let main = main.build(look).on_press(move |state: &mut State, tx: &mut Tx| {
            state.close_dialog();
            act(state, tx);
        });
        col()
            .w_full()
            .child(dialog_heading(look, self.title.clone(), Some(self.line.clone())))
            .child(dialog_buttons(look, Ready::Usable, main))
    }
}
