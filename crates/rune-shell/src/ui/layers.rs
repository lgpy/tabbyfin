//! What floats over the page: one open menu or panel, the dialogs, and the toasts. The shell's
//! [`State`] owns them, so a page only says what to open.
//!
//! A menu or panel is given as a function of the state, run for every frame it's open, so what it
//! shows is never older than what it changes. It hangs from the element whose key it was opened
//! with; pressing outside it or Escape closes it, and the focus goes back there.

use std::rc::Rc;

use rune::{Align, El, Side, Tx, col, el, icon, row};
use tabbyfin_engine::toast::{Kind, Toast, ToastAction};
use tabbyfin_i18n::tr;

use super::{Button, Dialog, Entry, Round, icons, menu_panel, phrase, popover, surface};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};

/// How long a toast stays, by how much it matters.
const SHOWN: f64 = 6.;
const ERROR_SHOWN: f64 = 12.;

type MenuOf = Rc<dyn Fn(&State) -> Vec<Entry>>;
type PanelOf = Rc<dyn Fn(&State, Scene) -> El>;

enum Anchor {
    Key(String),
    /// Where the pointer pressed, in the window.
    Point([f32; 2]),
}

enum Content {
    Menu(MenuOf),
    Panel(PanelOf),
}

struct Popup {
    anchor: Anchor,
    content: Content,
    side: Side,
    align: Align,
}

struct Shown {
    id: u64,
    toast: Toast,
    until: f64,
}

#[derive(Default)]
pub struct Layers {
    popup: Option<Popup>,
    dialogs: Vec<Box<dyn Dialog>>,
    toasts: Vec<Shown>,
    next_toast: u64,
}

/// The key of the open menu or panel.
pub const POPUP: &str = "popup";

/// Makes `el`, keyed `key`, open a menu on a right-click where the pointer is.
pub fn menu_anchor(el: El, menu: impl Fn(&State) -> Vec<Entry> + 'static) -> El {
    let menu: MenuOf = Rc::new(menu);
    el.on_secondary_press(move |state: &mut State, press: rune::PointerPress, _: &mut Tx| {
        state.layers.popup = Some(Popup {
            anchor: Anchor::Point([press.x, press.y]),
            content: Content::Menu(menu.clone()),
            side: Side::Bottom,
            align: Align::Start,
        });
    })
}

impl State {
    /// Opens the menu that hangs from `key`, or closes it if it's the open one.
    pub fn toggle_menu(&mut self, key: &str, menu: impl Fn(&State) -> Vec<Entry> + 'static) {
        self.toggle_popup(key, Side::Bottom, Content::Menu(Rc::new(menu)));
    }

    /// Opens the menu over `key`, for a control at the window's bottom.
    pub fn toggle_menu_above(&mut self, key: &str, menu: impl Fn(&State) -> Vec<Entry> + 'static) {
        self.toggle_popup(key, Side::Top, Content::Menu(Rc::new(menu)));
    }

    /// Opens a panel that isn't a list of rows under `key`, or closes it.
    pub fn toggle_panel(&mut self, key: &str, panel: impl Fn(&State, Scene) -> El + 'static) {
        self.toggle_popup(key, Side::Bottom, Content::Panel(Rc::new(panel)));
    }

    /// [`State::toggle_panel`] over `key`.
    pub fn toggle_panel_above(&mut self, key: &str, panel: impl Fn(&State, Scene) -> El + 'static) {
        self.toggle_popup(key, Side::Top, Content::Panel(Rc::new(panel)));
    }

    fn toggle_popup(&mut self, key: &str, side: Side, content: Content) {
        if self.popup_open(key) {
            self.close_popup();
            return;
        }
        self.layers.popup = Some(Popup {
            anchor: Anchor::Key(key.to_owned()),
            content,
            side,
            align: Align::End,
        });
    }

    /// Whether the menu or panel that hangs from `key` is showing.
    pub fn popup_open(&self, key: &str) -> bool {
        self.layers.popup_open(key)
    }

    pub fn close_popup(&mut self) {
        self.layers.popup = None;
    }

    pub fn open_dialog(&mut self, dialog: impl Dialog) {
        self.close_popup();
        self.layers.dialogs.push(Box::new(dialog));
    }

    pub fn close_dialog(&mut self) {
        self.layers.dialogs.pop();
    }

    /// The open dialog, if it's a `D`.
    pub fn dialog_mut<D: Dialog>(&mut self) -> Option<&mut D> {
        let dialog: &mut dyn std::any::Any = self.layers.dialogs.last_mut()?.as_mut();
        dialog.downcast_mut()
    }

    pub fn toast(&mut self, toast: Toast) {
        self.layers.toast(toast);
    }
}

impl Layers {
    /// Opens the menu over `key`, for a control at the window's bottom, or closes it.
    pub fn toggle_menu_above(&mut self, key: &str, menu: impl Fn(&State) -> Vec<Entry> + 'static) {
        if self.popup_open(key) {
            self.close_popup();
            return;
        }
        self.popup = Some(Popup {
            anchor: Anchor::Key(key.to_owned()),
            content: Content::Menu(Rc::new(menu)),
            side: Side::Top,
            align: Align::End,
        });
    }

    /// Opens a panel over `key`, closing it if it's already the open one.
    pub fn toggle_panel_above(&mut self, key: &str, panel: impl Fn(&State, Scene) -> El + 'static) {
        if self.popup_open(key) {
            self.close_popup();
            return;
        }
        self.popup = Some(Popup {
            anchor: Anchor::Key(key.to_owned()),
            content: Content::Panel(Rc::new(panel)),
            side: Side::Top,
            align: Align::End,
        });
    }

    /// Closes the open menu or panel, if any.
    pub fn close_popup(&mut self) {
        self.popup = None;
    }

    pub fn popup_open(&self, key: &str) -> bool {
        self.popup
            .as_ref()
            .is_some_and(|popup| matches!(&popup.anchor, Anchor::Key(open) if open == key))
    }

    /// Whether something has the keyboard before the page does.
    pub fn modal(&self) -> bool {
        self.popup.is_some() || !self.dialogs.is_empty()
    }

    pub fn dialogs(&mut self) -> &mut Vec<Box<dyn Dialog>> {
        &mut self.dialogs
    }

    /// Everything goes with the session it was about, but what it had to say.
    pub fn clear(&mut self) {
        self.popup = None;
        self.dialogs.clear();
    }

    pub fn toast(&mut self, toast: Toast) {
        // The same words again only stay longer.
        self.toasts.retain(|shown| shown.toast.text != toast.text);
        self.toasts.push(Shown {
            id: self.next_toast,
            toast,
            until: 0.,
        });
        self.next_toast += 1;
    }

    /// Starts new toasts' time and takes away the ones whose time is up.
    pub fn tick(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let before = self.toasts.len();
        let mut changed = false;
        for shown in &mut self.toasts {
            if shown.until == 0. {
                let stay = match shown.toast.kind {
                    Kind::Error => ERROR_SHOWN,
                    Kind::Info | Kind::Success => SHOWN,
                };
                shown.until = clock + stay;
                changed = true;
            }
        }
        self.toasts.retain(|shown| shown.until > clock);
        if let Some(next) = self.toasts.iter().map(|shown| shown.until - clock).reduce(f64::min) {
            tx.wake_after(std::time::Duration::from_secs_f64(next.max(0.001)));
        }
        changed || self.toasts.len() != before
    }

    /// The toasts alone, for a screen with no session to build a `Scene` from.
    pub fn toasts_view(&self, look: Look) -> Option<El> {
        if self.toasts.is_empty() {
            return None;
        }
        Some(
            col()
                .key("toasts")
                .pin(None, None, Some(20.), Some(20.))
                .w(340.)
                .gap(8.)
                .children(self.toasts.iter().map(|shown| toast_card(look, shown))),
        )
    }

    /// The layers over `scene`'s page, bottom first.
    pub fn view(&self, state: &State, scene: Scene) -> Vec<El> {
        let mut layers = Vec::new();
        if let Some(popup) = &self.popup {
            layers.push(popup.view(state, scene));
        }
        for (index, dialog) in self.dialogs.iter().enumerate() {
            layers.push(dialog_layer(scene, index, dialog.as_ref()));
        }
        if !self.toasts.is_empty() {
            layers.push(
                col()
                    .key("toasts")
                    .pin(None, None, Some(20.), Some(20.))
                    .w(340.)
                    .gap(8.)
                    .children(self.toasts.iter().map(|shown| toast_card(scene.look, shown))),
            );
        }
        layers
    }
}

impl Popup {
    fn view(&self, state: &State, scene: Scene) -> El {
        let look = scene.look;
        let content = match &self.content {
            Content::Menu(menu) => menu_panel(look, menu(state)),
            Content::Panel(panel) => popover(look).padding(16.).child(panel(state, scene)),
        };
        let content = content.key(POPUP).modal(true, |state: &mut State| state.close_popup());
        match &self.anchor {
            Anchor::Key(key) => content
                .anchored_fit(key.clone(), self.side, self.align, 8.)
                .focus_return(key.clone()),
            Anchor::Point([x, y]) => content.anchored_rect_fit([*x, *y, 1., 1.], self.side, self.align, 2.),
        }
    }
}

fn dialog_layer(scene: Scene, index: usize, dialog: &dyn Dialog) -> El {
    let look = scene.look;
    let busy = dialog.busy();
    let panel = surface(look)
        .key("dialog")
        .w(dialog.width().min(scene.width - 48.))
        .max_h(scene.height - 48.)
        .role("dialog")
        .child(dialog.view(scene))
        .modal(!busy, move |state: &mut State| {
            if !busy {
                state.close_dialog();
            }
        });
    el().key(format!("dialog-{index}"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .fill(look.scrim)
        .child(panel)
}

fn toast_card(look: Look, shown: &Shown) -> El {
    let toast = &shown.toast;
    let id = shown.id;
    let (glyph, tint, kind) = match toast.kind {
        Kind::Info => (&icons::INFO, look.info, tr!("shell-toast-information")),
        Kind::Success => (&icons::CHECK_CIRCLE, look.success, tr!("shell-toast-success")),
        Kind::Error => (&icons::ERROR, look.danger, tr!("shell-toast-error")),
    };
    let mut words = col().grow(1.).shrink().gap(2.);
    if let Some(title) = &toast.title {
        words = words.child(phrase(look, theme::BASE, look.ink, title.clone()));
    }
    let ink = if toast.title.is_some() {
        look.ink_muted
    } else {
        look.ink
    };
    words = words.child(phrase(look, theme::SM, ink, toast.text.clone()));
    let mut card = row()
        .w_full()
        .gap(10.)
        .items_center()
        .child(icon(glyph, 20.).color(tint).role("img").label(kind))
        .child(words);
    if let Some((label, action)) = &toast.action {
        let action = action.clone();
        card = card.child(
            Button::brand(format!("toast-{id}-action"), label.clone())
                .compact()
                .build(look)
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    state.layers.toasts.retain(|shown| shown.id != id);
                    state.toast_action(action.clone(), tx);
                }),
        );
    }
    card = card.child(
        Round::new(format!("toast-{id}-close"), &icons::CLOSE, tr!("shell-toast-close"))
            .size(28., 16.)
            .build(look)
            .on_press(move |state: &mut State| state.layers.toasts.retain(|shown| shown.id != id)),
    );
    popover(look)
        .key(format!("toast-{id}"))
        .w_full()
        .padding(14.)
        .live_region(rune::LiveRegion::Polite)
        .child(card)
}

impl State {
    fn toast_action(&mut self, action: ToastAction, tx: &mut Tx) {
        match action {
            ToastAction::OpenUrl(url) => {
                if let Err(err) = tx.open_url(&url) {
                    tracing::warn!("couldn't open a link: {err:?}");
                }
            }
            ToastAction::RestoreResume {
                item_id,
                name,
                position,
            } => {
                if let Some(browser) = self.browser_mut() {
                    browser.services.restore_resume(item_id, name, position);
                }
            }
        }
    }
}
