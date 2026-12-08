//! Dialogs over the shell's pages: the ones the frame itself owns. Pages own theirs
//! (the item page's playlist dialogs are theirs to port); what lives here is what the
//! shell shows over whatever page is on top.
//!
//! The egui versions drew themselves and read the keyboard inside their `show`; in Rune a
//! dialog is state plus a `view`, and its keys reach it two ways: the field's own submit
//! (Enter) and buttons (press handlers on the app state), and the shell's capture, which
//! asks [`AuthoriseDevice::key_action`] what a press means while the dialog is open. The
//! code being typed lives in the shell's bar search edit while the dialog is up (the shell
//! swaps it in and out; see shell.rs), so this file's view takes that edit to draw.

use rune::{Cx, El, Key, TextEdit, Tx, col, el};

use crate::app::State;
use crate::i18n::tr;
use crate::keys::Press;
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::toasts::Toast;
use crate::widgets::button::State as ButtonState;
use crate::widgets::{dialog, field, label, surface};

/// A dialog's width.
const WIDTH: f32 = 460.;

/// *Authorise a device…*: the Quick Connect code another device shows, typed here and approved
/// for the signed-in user, which signs that device in as them. Enter authorises. A refusal is
/// worded under the field and keeps the dialog open, so a mistyped code can be fixed.
pub struct AuthoriseDevice {
    /// What went wrong with the last try, in words.
    error: Option<String>,
    /// The field should take the keyboard again (after a refusal).
    focus: bool,
    /// The authorise request while it runs.
    authorising: Option<Task<Authorised>>,
}

/// How the authorise request ended.
enum Authorised {
    Done,
    /// A `401` and the server says Quick Connect is off.
    Off,
    /// The request failed, or the `401` was a dead token, or asking whether Quick Connect is off
    /// failed (with its own error).
    Failed(jellyfin::Error),
}

/// What a key means while the authorise dialog is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoriseKey {
    /// Esc: close (unless the request is out; closing would drop it unreported).
    Close,
    /// Enter: authorise, when there's a code and nothing is running.
    Submit,
}

/// The code's spaces stripped: it's often read out in groups ("123 456"), and none of that is
/// part of it.
pub fn cleaned_code(code: &str) -> String {
    code.split_whitespace().collect()
}

/// Whether `code` has anything to authorise.
pub fn code_ready(code: &str) -> bool {
    !code.trim().is_empty()
}

/// What `press` means in the dialog: Esc closes, Enter submits, everything else (typing,
/// Backspace) belongs to the field.
pub fn authorise_key(press: &Press, ready: bool, busy: bool) -> Option<AuthoriseKey> {
    match press.key {
        Key::Escape if !busy => Some(AuthoriseKey::Close),
        Key::Enter if ready && !busy => Some(AuthoriseKey::Submit),
        _ => None,
    }
}

impl AuthoriseDevice {
    pub fn new() -> Self {
        Self {
            error: None,
            focus: true,
            authorising: None,
        }
    }

    /// Whether the authorise request is running: the field and buttons are busy then.
    pub fn busy(&self) -> bool {
        self.authorising.is_some()
    }

    /// Whether the field should take the keyboard again (once, after a refusal).
    pub fn take_focus(&mut self) -> bool {
        std::mem::take(&mut self.focus)
    }

    /// Starts the authorise request for `code` (cleaned first), unless one is running or
    /// there's nothing to send.
    pub fn start(&mut self, wake: &Wake, client: jellyfin::Client, code: &str) {
        if self.busy() || !code_ready(code) {
            return;
        }
        self.error = None;
        let code = cleaned_code(code);
        self.authorising = Some(Task::spawn(wake, async move {
            match client.quick_connect_authorize(&code).await {
                Ok(()) => Authorised::Done,
                // The server answers `401` when Quick Connect is off, and for a dead token
                // too: ask which. If asking fails, that failure is the answer (the network
                // may have dropped), not a reason to end the session.
                Err(jellyfin::Error::Unauthorized) => match client.quick_connect_enabled().await {
                    Ok(false) => Authorised::Off,
                    Ok(true) => Authorised::Failed(jellyfin::Error::Unauthorized),
                    Err(err) => Authorised::Failed(err),
                },
                Err(err) => Authorised::Failed(err),
            }
        }));
    }

    /// Polls the request: `false` once it should be dropped (authorised). A refusal words
    /// itself under the field and the dialog stays.
    pub fn poll(&mut self, services: &mut Services) -> bool {
        let Some(result) = self.authorising.as_mut().and_then(Task::poll) else {
            return true;
        };
        self.authorising = None;
        match result {
            Authorised::Done => {
                services.toast(Toast::success(tr!("dialog-authorise-done")));
                return false;
            }
            Authorised::Off => self.error = Some(tr!("dialog-authorise-off")),
            Authorised::Failed(jellyfin::Error::NotFound) => {
                self.error = Some(tr!("dialog-authorise-wrong"))
            }
            Authorised::Failed(jellyfin::Error::Status { .. }) => {
                self.error = Some(tr!("dialog-authorise-failed"));
            }
            // A `401` that Quick Connect being on doesn't explain is a dead token, and ends
            // the session here as anywhere.
            Authorised::Failed(err) => self.error = Some(services.handle_error(&err)),
        }
        self.focus = true;
        true
    }

    /// Draws the dialog over the page. `edit` is the field's edit state (the shell's, while
    /// the dialog is up); its Enter submits through the shell's handler.
    pub fn view(&self, s: &State, cx: &mut Cx<State>, edit: &TextEdit) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy();
        let ready = code_ready(&edit.text);
        let note = tr!(
            "dialog-authorise-note",
            name = s.services().session.user.name.as_str()
        );
        let mut contents = col()
            .key("authorise-contents")
            .w_full()
            .gap(0.0)
            .child(field::label(&tr!("dialog-authorise-code"), &tokens, scale))
            .child(field::single_line(
                "authorise-code",
                &tr!("dialog-authorise-code"),
                edit,
                |st: &mut State| st.shell_search_mut(),
                "",
                crate::keyboard::Kind::Text,
                &tokens,
                scale,
                None,
                None,
                |st: &mut State, _tx: &mut Tx| st.shell_authorise_submit(),
            ));
        if let Some(error) = &self.error {
            contents = contents
                .child(el().key("authorise-error-gap").h(surface::GAP_FIELD))
                .child(label::muted(error.clone(), &tokens, scale));
        }
        let main_state = if busy {
            ButtonState::Loading
        } else if ready {
            ButtonState::Ready
        } else {
            ButtonState::Disabled
        };
        contents = contents.child(dialog::buttons(vec![
            dialog::main_button(&tr!("dialog-authorise"), main_state, &tokens, scale)
                .on_press(|st: &mut State| st.shell_authorise_submit()),
            dialog::cancel_button(busy, &tokens, scale)
                .on_press(|st: &mut State| st.shell_authorise_cancel()),
        ]));
        dialog::dialog(
            WIDTH,
            &tr!("dialog-authorise-title"),
            Some(&note),
            &tokens,
            scale,
            contents,
            |st: &mut State| st.shell_authorise_cancel(),
            s,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use rune::{Key, Mods};

    use super::{AuthoriseKey, authorise_key, cleaned_code, code_ready};
    use crate::keys::Press;

    fn press(key: Key) -> Press {
        Press {
            key,
            mods: Mods::default(),
        }
    }

    #[test]
    fn the_code_loses_its_grouping_spaces() {
        assert_eq!(cleaned_code("123 456"), "123456");
        assert_eq!(cleaned_code("  ab\tc\n"), "abc");
        assert_eq!(cleaned_code(""), "");
        assert_eq!(cleaned_code("   "), "");
    }

    #[test]
    fn a_code_is_ready_when_something_is_typed() {
        assert!(!code_ready(""));
        assert!(!code_ready("   "));
        assert!(code_ready(" x "));
        assert!(code_ready("1234"));
    }

    #[test]
    fn esc_closes_and_enter_submits_only_when_they_may() {
        assert_eq!(authorise_key(&press(Key::Escape), true, false), Some(AuthoriseKey::Close));
        assert_eq!(authorise_key(&press(Key::Escape), true, true), None, "busy: a request is out");
        assert_eq!(authorise_key(&press(Key::Enter), true, false), Some(AuthoriseKey::Submit));
        assert_eq!(authorise_key(&press(Key::Enter), false, false), None, "nothing to authorise");
        assert_eq!(authorise_key(&press(Key::Enter), true, true), None);
        // Typing and Backspace belong to the field.
        assert_eq!(authorise_key(&press(Key::Backspace), true, false), None);
        assert_eq!(authorise_key(&press(Key::Text("1".into())), true, false), None);
    }
}