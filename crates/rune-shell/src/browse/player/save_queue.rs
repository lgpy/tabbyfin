//! The player's *Save the queue as a playlist* dialog: a name, and one create request with
//! what plays and what's queued.

use rune::{El, TextEdit, Tx, col, row};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::toast::Toast;
use tabbyfin_i18n::tr;

use crate::browse::Work;
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{Button, Dialog, Polled, Ready, dialog_heading, input, labelled};

const WIDTH: f32 = 460.;

/// Opens the dialog for the playing item and the queue, named for the show or the item.
pub(super) fn open_save_queue(state: &mut State) {
    let Some((ids, name)) = state.browser().and_then(|browser| {
        let services = &browser.services;
        let state = services.playback.now_playing()?;
        let name = state
            .item
            .series_name
            .clone()
            .unwrap_or_else(|| state.item.name.clone());
        let ids = std::iter::once(&state.item)
            .chain(services.playback.queued())
            .map(|item| item.id.clone())
            .collect();
        Some((ids, name))
    }) else {
        return;
    };
    state.open_dialog(SaveQueue::new(ids, name));
}

/// The dialog while it's open.
pub(super) struct SaveQueue {
    ids: Vec<String>,
    name: TextEdit,
    busy: bool,
    saving: Option<Task<(String, jellyfin::Result<String>)>>,
    save_requested: bool,
}

impl SaveQueue {
    fn new(ids: Vec<String>, name: String) -> Self {
        Self {
            ids,
            name: TextEdit::new(name),
            busy: false,
            saving: None,
            save_requested: false,
        }
    }
}

impl Dialog for SaveQueue {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let field = input(look, "save-queue-name", &self.name, tr!("dialog-name"))
            .read_only(self.busy)
            .autofocus()
            .on_edit_opt(|state: &mut State| state.dialog_mut::<SaveQueue>().map(|dialog| &mut dialog.name))
            .on_submit(|state: &mut State, _: &mut Tx| {
                if let Some(dialog) = state.dialog_mut::<SaveQueue>()
                    && !dialog.busy
                    && !dialog.name.text.trim().is_empty()
                {
                    dialog.save_requested = true;
                }
            });
        let ready = if self.busy {
            Ready::Loading
        } else if self.name.text.trim().is_empty() {
            Ready::Disabled
        } else {
            Ready::Usable
        };
        let cancel = Button::quiet("dialog-cancel", tr!("widget-cancel"))
            .build(look)
            .on_press(|state: &mut State, _: &mut Tx| state.close_dialog());
        let save = Button::brand("dialog-main", tr!("dialog-save"))
            .ready(ready)
            .build(look)
            .on_press(|state: &mut State, _: &mut Tx| {
                if let Some(dialog) = state.dialog_mut::<SaveQueue>()
                    && !dialog.busy
                    && !dialog.name.text.trim().is_empty()
                {
                    dialog.save_requested = true;
                }
            });
        col()
            .w_full()
            .gap(12.)
            .child(dialog_heading(
                look,
                tr!("dialog-save-queue"),
                Some(tr!("dialog-save-queue-count", count = self.ids.len())),
            ))
            .child(labelled(look, "save-queue-name-label", tr!("dialog-name"), field))
            .child(row().w_full().pt(8.).gap(8.).justify_end().child(cancel).child(save))
    }

    fn poll(&mut self, work: &mut Work) -> Polled {
        let mut changed = false;
        if self.save_requested {
            self.save_requested = false;
            let name = self.name.text.trim().to_owned();
            if !self.busy && !name.is_empty() {
                self.busy = true;
                let client = work.services.session.client.clone();
                let ids = self.ids.clone();
                self.saving = Some(work.requests.spawn(async move {
                    let result = client.create_playlist(&name, &ids).await;
                    (name, result)
                }));
                changed = true;
            }
        }
        if let Some((name, result)) = self.saving.as_mut().and_then(Task::poll) {
            self.saving = None;
            self.busy = false;
            match result {
                Ok(_) => {
                    work.services
                        .toast(Toast::success(tr!("dialog-created", name = name.as_str())));
                    work.services.user_data += 1;
                    return Polled::Close;
                }
                Err(err) => {
                    let message = work.services.handle_error(&err);
                    work.services.toast(Toast::error(message));
                    changed = true;
                }
            }
        }
        if changed { Polled::Changed } else { Polled::Same }
    }

    fn width(&self) -> f32 {
        WIDTH
    }
}
