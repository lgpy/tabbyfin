//! *Authorise a device*: the Quick Connect code another device shows, approved here for the
//! signed-in user.

use rune::{El, Tx};
use tabbyfin_core::quick_connect::{self, QuickConnectAuthorization};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use super::State;
use crate::browse::Work;
use crate::scene::Scene;
use crate::theme;
use crate::ui::{Button, Dialog, Polled, Ready, dialog_buttons, dialog_heading, input, input_box, labelled, phrase};

/// The Quick Connect approval dialog: a code typed here, Enter or *Authorise* to approve it.
pub(crate) struct AuthoriseDevice {
    typed: rune::TextEdit,
    /// What went wrong with the last try, in words.
    error: Option<String>,
    /// The authorise request while it runs.
    task: Option<Task<QuickConnectAuthorization>>,
}

impl AuthoriseDevice {
    pub(crate) fn new() -> Self {
        Self {
            typed: rune::TextEdit::default(),
            error: None,
            task: None,
        }
    }
}

impl Dialog for AuthoriseDevice {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let busy = self.task.is_some();
        let name = scene.services.session.user.name.clone();
        let code = input(look, "authorise-code", &self.typed, "")
            .labelled_by("label-authorise-code")
            .autofocus()
            .read_only(busy)
            .on_edit(|state: &mut State| {
                &mut state
                    .dialog_mut::<AuthoriseDevice>()
                    .expect("the authorise dialog is open")
                    .typed
            })
            .on_submit(|state: &mut State, _: &mut Tx| state.submit_authorise());
        let mut panel = rune::col()
            .key("authorise-panel")
            .w_full()
            .child(
                dialog_heading(
                    look,
                    tr!("dialog-authorise-title"),
                    Some(tr!("dialog-authorise-note", name = name.as_str())),
                )
                .key("authorise-heading"),
            )
            .child(labelled(
                look,
                "label-authorise-code",
                tr!("dialog-authorise-code"),
                input_box(look, None, code, None),
            ));
        if let Some(error) = &self.error {
            panel = panel.child(
                phrase(look, theme::SM, look.ink_muted, error.clone())
                    .key("authorise-error")
                    .pt(10.),
            );
        }
        let ready = if busy {
            Ready::Loading
        } else if self.typed.text.trim().is_empty() {
            Ready::Disabled
        } else {
            Ready::Usable
        };
        let main = Button::brand("authorise", tr!("dialog-authorise"))
            .ready(ready)
            .build(look)
            .on_press(|state: &mut State, _: &mut Tx| state.submit_authorise());
        panel.child(
            dialog_buttons(look, if busy { Ready::Loading } else { Ready::Usable }, main).key("authorise-buttons"),
        )
    }

    fn poll(&mut self, work: &mut Work) -> Polled {
        let Some(result) = self.task.as_mut().and_then(Task::poll) else {
            return Polled::Same;
        };
        self.task = None;
        match result {
            QuickConnectAuthorization::Done => {
                work.services.toast(Toast::success(tr!("dialog-authorise-done")));
                Polled::Close
            }
            QuickConnectAuthorization::Off => {
                self.error = Some(tr!("dialog-authorise-off"));
                work.tx.focus_when_shown("authorise-code", true);
                Polled::Changed
            }
            QuickConnectAuthorization::Failed(error) => {
                let message = if error.code == "not-found" {
                    tr!("dialog-authorise-wrong")
                } else if error.code == "status" {
                    tr!("dialog-authorise-failed")
                } else {
                    work.services.handle_core_error(&error)
                };
                self.error = Some(message);
                work.tx.focus_when_shown("authorise-code", true);
                Polled::Changed
            }
        }
    }

    fn busy(&self) -> bool {
        self.task.is_some()
    }
}

impl State {
    /// Authorises the another device's Quick Connect code as the signed-in user.
    pub(super) fn submit_authorise(&mut self) {
        let Some(client) = self.browser().map(|browser| browser.services.session.client.clone()) else {
            return;
        };
        let Some(wake) = self.wake.clone() else {
            return;
        };
        let Some(dialog) = self.dialog_mut::<AuthoriseDevice>() else {
            return;
        };
        if dialog.task.is_some() {
            return;
        }
        let typed = dialog.typed.text.trim().to_owned();
        if typed.is_empty() {
            return;
        }
        dialog.error = None;
        dialog.task = Some(Task::spawn(move || wake(), async move {
            quick_connect::authorize_device(client, typed).await
        }));
    }
}
