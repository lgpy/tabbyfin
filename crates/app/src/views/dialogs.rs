//! Dialogs over the shell's pages: the ones the frame itself owns. Pages own theirs
//! (the item page's playlist dialogs are theirs to port); what lives here is what the
//! shell shows over whatever page is on top.
//!
//! The egui versions drew themselves and read the keyboard inside their show; in Rune a
//! dialog is state plus a mount into the kit layer (a modal kit dialog, see mount_dialog),
//! and its keys reach it two ways: the field's own submit (Enter) and buttons (press
//! handlers on the app state), and the page's overlay_key (typing, the arrows and Enter;
//! Escape is the kit modal's, through on_close, and the app's capture stands aside for
//! it). The code being typed lives in the shell's bar search edit while the authorise
//! dialog is up (the shell swaps it in and out; see shell.rs), so its mount takes that
//! edit to draw.

use rune::{Cx, El, Key, TextEdit, Tx, col, el};

use crate::app::State;
use crate::i18n::tr;
use crate::keys::Press;
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::toasts::Toast;
use crate::widgets::button::State as ButtonState;
use crate::widgets::{dialog, field, label, surface, toggle};

/// A dialog's width.
const WIDTH: f32 = 460.;

/// Mounts one of this module's dialogs into the kit layer (which the kit root in app::view
/// drains) as a modal kit dialog: title in the kit header (description under it when
/// given), body padded to the header's inset, footer in the kit's action band. The panel
/// keeps the old surface's metrics (28pt inset, surface corners, the 2xl heading) under
/// the kit chrome. While busy, close_disabled refuses Esc, outside clicks and the close
/// button, and on_close guards again, so a request in flight is never dropped unreported.
/// Mounting also sets the frame's kit-dialog flag, which lets Escape past the app's key
/// capture to the modal (see app::on_key_capture).
#[allow(clippy::too_many_arguments)]
fn mount_dialog(
    s: &State,
    cx: &mut Cx<State>,
    key: &str,
    title: String,
    description: Option<String>,
    busy: bool,
    body: El,
    footer: Option<El>,
    on_close: impl Fn(&mut State) + Clone + 'static,
) {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    s.kit_dialog_open.set(true);
    let mut k = crate::widgets::kit::kit(&tokens, scale);
    k.metrics.dialog = Some(rune_kit::DialogMetrics {
        padding: surface::PADDING,
        radius: tokens.radius_surface,
        title: Some(text_style::style("2xl", scale)),
    });
    // The old surface capped the width to the window on touch; keep the cap so a phone
    // sees the same panel (the kit layer's own margin would also hold it in).
    let (win_w, _) = cx.window_size();
    let width = if cx.touch_controls() {
        WIDTH.min(win_w - 2. * crate::layout::side(s.layout_size(cx)))
    } else {
        WIDTH
    };
    let mut dialog = rune_kit::Dialog::new(key, title)
        .open(true)
        .modal(true)
        .width(width)
        .fit()
        .body_padded(true)
        .close_disabled(busy)
        .on_close(on_close);
    if let Some(description) = description {
        dialog = dialog.description(description);
    }
    dialog = dialog.child(body);
    if let Some(footer) = footer {
        dialog = dialog.footer(footer);
    }
    let mut layer = s.kit_layer();
    dialog.build(&k, &mut layer);
}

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
            Authorised::Failed(jellyfin::Error::NotFound) => self.error = Some(tr!("dialog-authorise-wrong")),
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

    /// Mounts the dialog into the kit layer. `edit` is the field's edit state (the shell's,
    /// while the dialog is up); its Enter submits through the shell's handler. Esc, a
    /// click outside and the close button reach shell_authorise_cancel through the kit
    /// dialog's on_close (refused while the request is out, as the button is).
    pub fn mount(&self, s: &State, cx: &mut Cx<State>, edit: &TextEdit) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy();
        let ready = code_ready(&edit.text);
        let note = tr!("dialog-authorise-note", name = s.services().session.user.name.as_str());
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
        let footer = dialog::buttons(vec![
            dialog::main_button(&tr!("dialog-authorise"), main_state, &tokens, scale)
                .on_press(|st: &mut State| st.shell_authorise_submit()),
            dialog::cancel_button(busy, &tokens, scale).on_press(|st: &mut State| st.shell_authorise_cancel()),
        ]);
        mount_dialog(
            s,
            cx,
            "authorise-device",
            tr!("dialog-authorise-title"),
            Some(note),
            busy,
            contents,
            Some(footer),
            |st: &mut State| st.shell_authorise_cancel(),
        )
    }
}

use std::sync::{Arc, Mutex};

use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, ItemSortBy};
use rune::{ScrollSpec, row, text};

use crate::theme::text as text_style;
use crate::widgets::list_row::{Leading, ListRow};
use crate::widgets::text::Load;

/// The gap between the playlist rows.
const ADD_ROW_GAP: f32 = 6.;
/// The playlist list scrolls once it's this tall.
const ADD_LIST_MAX_H: f32 = 320.;
/// The icons of the dialog's rows: an existing playlist, and a new one.
const PLAYLIST_PLAY: &str = "\u{e05f}";
const ADD_ICON: &str = "\u{e145}";

/// Where an open *Add to playlist* dialog lives: a page keeps one in a slot like this, so its
/// rows' press handlers (which have the app state, not the page) can reach it.
pub type AddToPlaylistSlot = Arc<Mutex<Option<AddToPlaylist>>>;

/// The "Add to playlist" dialog: typing filters the user's playlists, Enter (or a click) adds
/// the item to the highlighted one, or makes a new playlist with the typed name.
///
/// In Rune the typed text is the dialog's own string, drawn in a field-shaped box: the page's
/// `overlay_key` feeds it the keys (typing, Backspace, the arrows and Enter) while the dialog
/// is open, since a page-owned dialog has no TextEdit of its own in the app state to bind a
/// field to. Rows are [`ListRow`]s; a poll drives the requests, as [`AuthoriseDevice::poll`]
/// does.
pub struct AddToPlaylist {
    item_id: String,
    item_name: String,
    /// A movie or episode is looked for in the playlist first, since 12.2 would add it a
    /// second time. (A series or season adds its episodes; the server sorts those out.)
    check_duplicate: bool,
    playlists: Load<Vec<BaseItemDto>>,
    /// What's in the text field: part of a playlist's name, or the name of a new one.
    typed: String,
    highlighted: usize,
    /// A request is running: the field and the list wait for it.
    busy: bool,
    loading: Option<Task<jellyfin::Result<Vec<BaseItemDto>>>>,
    /// The add (or create) request while it runs, and the playlist it was for.
    working: Option<Task<(String, jellyfin::Result<AddOutcome>)>>,
    /// The keyboard moved the highlight last, rather than the pointer: the highlighted row
    /// gets the ring, so it's clear which one Enter picks.
    keyboard: bool,
}

/// How adding to a playlist went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddOutcome {
    Added,
    Created,
    AlreadyThere,
}

/// A line of the list: an existing playlist, or a new one named by what's typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AddRow {
    /// `None` for a new playlist, which is made with the typed name.
    pub(crate) playlist_id: Option<String>,
    pub(crate) name: String,
    /// The playlist's entry count, when the server gave one.
    pub(crate) entries: Option<u32>,
}

/// The list's lines for what's typed: every playlist whose name contains it, then a new
/// playlist named by it unless one already has that name.
pub(crate) fn add_rows(playlists: &[BaseItemDto], typed: &str) -> Vec<AddRow> {
    let typed = typed.trim();
    let needle = typed.to_lowercase();
    let mut rows: Vec<AddRow> = playlists
        .iter()
        .filter(|playlist| playlist.name.to_lowercase().contains(&needle))
        .map(|playlist| AddRow {
            playlist_id: Some(playlist.id.clone()),
            name: playlist.name.clone(),
            entries: playlist.child_count,
        })
        .collect();
    if !typed.is_empty()
        && !playlists
            .iter()
            .any(|playlist| playlist.name.eq_ignore_ascii_case(typed))
    {
        rows.push(AddRow {
            playlist_id: None,
            name: typed.to_owned(),
            entries: None,
        });
    }
    rows
}

fn add_entry_count(count: u32) -> String {
    tr!("dialog-item-count", count = count, digits = count.to_string())
}

impl AddToPlaylist {
    /// Opens the dialog on `item`: the playlists load as it shows.
    pub fn new(item: &BaseItemDto, client: jellyfin::Client, wake: &Wake) -> Self {
        let loading = Some(Task::spawn(wake, async move {
            let query = ItemsQuery {
                include_item_types: vec![BaseItemKind::Playlist],
                recursive: true,
                sort_by: vec![ItemSortBy::SortName],
                ..Default::default()
            };
            Ok(client.items(&query).await?.items)
        }));
        Self {
            item_id: item.id.clone(),
            item_name: item.name.clone(),
            check_duplicate: matches!(
                item.kind,
                BaseItemKind::Movie | BaseItemKind::Episode | BaseItemKind::Video
            ),
            playlists: Load::Loading,
            typed: String::new(),
            highlighted: 0,
            busy: false,
            loading,
            working: None,
            keyboard: true,
        }
    }

    /// Whether the playlists are still loading.
    pub fn has_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Whether an add (or create) request is running.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// The list's lines for what's typed, or nothing before the playlists arrived.
    pub fn lines(&self) -> Vec<AddRow> {
        match &self.playlists {
            Load::Loaded(playlists) => add_rows(playlists, &self.typed),
            _ => Vec::new(),
        }
    }

    /// What's typed in the field, for the page's key handling to edit.
    #[allow(dead_code)]
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The highlighted line's index, clamped to the lines there are.
    pub fn highlighted(&self) -> usize {
        self.highlighted.min(self.lines().len().saturating_sub(1))
    }

    /// Types `c` into the field: back to the top line, as a changed filter is.
    pub fn type_char(&mut self, c: char) {
        if self.busy {
            return;
        }
        self.typed.push(c);
        self.highlighted = 0;
        self.keyboard = true;
    }

    /// Deletes the field's last character, if any.
    pub fn backspace(&mut self) {
        if self.busy {
            return;
        }
        if self.typed.pop().is_some() {
            self.highlighted = 0;
            self.keyboard = true;
        }
    }

    /// Moves the highlight by `step`, wrapping round as a menu's does.
    pub fn move_highlight(&mut self, step: i32) {
        if self.busy {
            return;
        }
        let len = self.lines().len();
        if len == 0 {
            return;
        }
        self.highlighted = crate::widgets::popup::step(Some(self.highlighted), step, len).unwrap_or(0);
        self.keyboard = true;
    }

    /// Adds the item to the line at `index`, or makes that playlist and puts the item in it.
    pub fn choose(&mut self, index: usize, client: jellyfin::Client, wake: &Wake) {
        if self.busy {
            return;
        }
        let Some(row) = self.lines().get(index).cloned() else {
            return;
        };
        self.busy = true;
        let item_id = self.item_id.clone();
        let check_duplicate = self.check_duplicate;
        self.working = Some(Task::spawn(wake, async move {
            let name = row.name;
            let ids = [item_id.clone()];
            let outcome: jellyfin::Result<AddOutcome> = async {
                let Some(playlist_id) = row.playlist_id else {
                    client.create_playlist(&name, &ids).await?;
                    return Ok(AddOutcome::Created);
                };
                if check_duplicate {
                    let entries = client.playlist_items(&playlist_id, &[]).await?;
                    if entries.items.iter().any(|entry| entry.id == item_id) {
                        return Ok(AddOutcome::AlreadyThere);
                    }
                }
                client.add_to_playlist(&playlist_id, &ids).await?;
                Ok(AddOutcome::Added)
            }
            .await;
            (name, outcome)
        }));
    }

    /// Polls the loads: `false` once the dialog should be dropped (added). A refusal is a
    /// toast and the dialog stays, so another playlist can be picked.
    pub fn poll(&mut self, services: &mut Services) -> bool {
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.playlists = match result {
                Ok(playlists) => Load::Loaded(playlists),
                Err(err) => Load::Failed(services.handle_error(&err)),
            };
        }
        if let Some((name, result)) = self.working.as_mut().and_then(Task::poll) {
            self.working = None;
            self.busy = false;
            match result {
                Ok(outcome) => {
                    let toast = match outcome {
                        AddOutcome::Added => Toast::success(tr!("dialog-added", name = name.as_str())),
                        AddOutcome::Created => Toast::success(tr!("dialog-created", name = name.as_str())),
                        AddOutcome::AlreadyThere => Toast::info(tr!(
                            "dialog-already-there",
                            item = self.item_name.as_str(),
                            name = name.as_str()
                        )),
                    };
                    services.toast(toast);
                    // Open playlist pages reload with the new entry.
                    services.user_data += 1;
                    return false;
                }
                // Someone else's playlist, shared for viewing only.
                Err(jellyfin::Error::Forbidden) => {
                    let message = tr!("dialog-cant-change", name = name.as_str());
                    services.toast(Toast::error(message));
                }
                Err(err) => {
                    let message = services.handle_error(&err);
                    services.toast(Toast::error(message));
                }
            }
        }
        true
    }

    /// Mounts the dialog into the kit layer. `slot` is where the dialog lives, for its
    /// rows' presses and the on_close dismissal to reach it.
    pub fn mount(&self, slot: &AddToPlaylistSlot, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy;
        let subtitle = tr!("dialog-add-subtitle");
        // The field, drawn rather than bound: what's typed, in a box like a field's, with the
        // block cursor at its end while the dialog takes the keys.
        let shown = if self.typed.is_empty() {
            text(subtitle.clone())
                .key("add-playlist-field-text")
                .font(text_style::style("base", scale))
                .color(tokens.ink_muted)
        } else {
            text(self.typed.clone())
                .key("add-playlist-field-text")
                .font(text_style::style("base", scale))
                .color(tokens.ink)
        };
        let mut field_row = row()
            .key("add-playlist-field")
            .w_full()
            .center_y()
            .fill(tokens.inset)
            .border(
                if busy { 1. } else { 2. },
                if busy { tokens.surface_border } else { tokens.brand },
            )
            .radius(tokens.radius_control)
            .py(9.)
            .px(12.)
            .child(shown);
        if !busy {
            field_row = field_row.child(
                text("\u{258d}".to_owned())
                    .font(text_style::style("base", scale))
                    .color(tokens.brand),
            );
        }
        let mut contents = col()
            .key("add-playlist-contents")
            .w_full()
            .gap(0.0)
            .child(field_row)
            .child(el().key("add-playlist-gap").h(surface::GAP_FIELD));
        let lines = self.lines();
        let list_el: El = match &self.playlists {
            Load::Loading => label::muted(tr!("dialog-loading-playlists"), &tokens, scale),
            Load::Failed(error) => label::muted(error.clone(), &tokens, scale),
            Load::Loaded(_) if lines.is_empty() => {
                let line = if self.typed.trim().is_empty() {
                    tr!("dialog-no-playlists")
                } else {
                    tr!("dialog-no-playlist-named")
                };
                label::muted(line, &tokens, scale)
            }
            Load::Loaded(_) => {
                let highlighted = self.highlighted();
                let mut list = col().key("add-playlist-rows").w_full().gap(ADD_ROW_GAP);
                for (index, row) in lines.iter().enumerate() {
                    let is_row = row.playlist_id.is_some();
                    let (name, glyph, colour) = if is_row {
                        (row.name.clone(), PLAYLIST_PLAY, tokens.ink_muted)
                    } else {
                        (
                            tr!("dialog-new-playlist", name = row.name.as_str()),
                            ADD_ICON,
                            tokens.brand,
                        )
                    };
                    let detail = row.entries.map(add_entry_count);
                    let label_text = match &detail {
                        Some(detail) => tr!("dialog-row-label", name = name.as_str(), detail = detail.as_str()),
                        None => name.clone(),
                    };
                    let press_slot = slot.clone();
                    let hover_slot = slot.clone();
                    let row_el = ListRow::new(&name)
                        .sunk()
                        .leading(Leading::Icon(glyph, colour))
                        .detail(detail.as_deref())
                        .highlighted(index == highlighted)
                        .ringed(index == highlighted && self.keyboard)
                        .no_hover()
                        .label(&label_text)
                        .build(
                            move |st: &mut State| {
                                let client = st.services().session.client.clone();
                                let wake = st.wake();
                                if let Ok(mut guard) = press_slot.lock()
                                    && let Some(dialog) = guard.as_mut()
                                {
                                    dialog.choose(index, client, &wake);
                                }
                            },
                            s,
                            cx,
                        )
                        .key(format!("add-playlist-row-{index}"))
                        .on_hover_change(move |st: &mut State, hovered: bool, _tx: &mut Tx| {
                            let _ = st;
                            if hovered
                                && let Ok(mut guard) = hover_slot.lock()
                                && let Some(dialog) = guard.as_mut()
                                && !dialog.busy
                            {
                                dialog.highlighted = index;
                                dialog.keyboard = false;
                            }
                        });
                    list = list.child(row_el);
                }
                el().key("add-playlist-list")
                    .w_full()
                    .max_h(ADD_LIST_MAX_H)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(list)
            }
        };
        contents = contents.child(list_el);
        let close_slot = slot.clone();
        // No buttons row of its own (it never had one): the kit header's close button,
        // Esc and a click outside dismiss it, and picking a row adds and closes.
        mount_dialog(
            s,
            cx,
            "add-to-playlist",
            tr!("dialog-add-to-playlist"),
            Some(subtitle),
            busy,
            contents,
            None,
            move |_st: &mut State| {
                if let Ok(mut guard) = close_slot.lock()
                    && !guard.as_ref().is_some_and(AddToPlaylist::busy)
                {
                    *guard = None;
                }
            },
        )
    }
}

/// Where an open *Edit playlist* dialog lives: the item page keeps the slot in its shared
/// state (next to its subtitle dialogs), so its buttons' press handlers — which have the app
/// state, not the page — can reach it, and so the action dispatch that opens it needs no new
/// plumbing through the page's other builders.
pub type EditPlaylistSlot = Arc<Mutex<Option<EditPlaylist>>>;

/// Where an open *Delete playlist* confirmation lives, as [`EditPlaylistSlot`].
pub type DeletePlaylistSlot = Arc<Mutex<Option<DeletePlaylist>>>;

/// The naming of a playlist request's failure: another user's playlist (which the server
/// refuses a change to with a `404` or a `403`) in the dialog's words, anything else as the
/// services word it.
fn playlist_error(services: &mut Services, err: &jellyfin::Error) -> String {
    match err {
        jellyfin::Error::NotFound | jellyfin::Error::Forbidden => tr!("dialog-playlist-forbidden"),
        err => services.handle_error(err),
    }
}

/// The "Edit playlist" dialog: rename a playlist, and share it with everyone on the server or
/// keep it to yourself. Down moves from the name to the sharing switch (Space, Left or Right
/// flip it), Up goes back, and Enter saves only what changed.
///
/// As in [`AddToPlaylist`], the typed name is the dialog's own string drawn in a field-shaped
/// box and the page's `overlay_key` feeds it the keys while the dialog is open: a page-owned
/// dialog has no `TextEdit` of its own in the app state for a bound field to write to.
pub struct EditPlaylist {
    playlist_id: String,
    /// The name the dialog opened with, to send it only if it changed.
    name: String,
    /// What's typed in the name field.
    typed: String,
    /// Shared with everyone on the server; read from the server when the dialog opens.
    public: Load<bool>,
    /// Which of the dialog's two controls the keyboard is on.
    field: EditField,
    busy: bool,
    loading: Option<Task<jellyfin::Result<bool>>>,
    /// The save request while it runs.
    saving: Option<Task<jellyfin::Result<()>>>,
}

/// Which of the dialog's two controls the keyboard is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditField {
    Name,
    Sharing,
}

impl EditPlaylist {
    /// Opens the dialog on `playlist`: who can see it is fetched as it shows.
    pub fn new(playlist: &BaseItemDto, client: jellyfin::Client, wake: &Wake) -> Self {
        let playlist_id = playlist.id.clone();
        let loading = Some(Task::spawn(wake, async move {
            client.playlist_is_public(&playlist_id).await
        }));
        Self {
            playlist_id: playlist.id.clone(),
            name: playlist.name.clone(),
            typed: playlist.name.clone(),
            public: Load::Loading,
            field: EditField::Name,
            busy: false,
            loading,
            saving: None,
        }
    }

    /// Whether the save request is running: the field, switch and buttons wait for it.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Whether who can see the playlist is still being read.
    pub fn has_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Whether there's a name to save: something typed and nothing running.
    fn ready(&self) -> bool {
        !self.busy && !self.typed.trim().is_empty()
    }

    /// Saves only what changed; sharing stays as it is if it couldn't be read.
    pub fn save(&mut self, client: jellyfin::Client, wake: &Wake) {
        if !self.ready() {
            return;
        }
        let typed = self.typed.trim().to_owned();
        let name = (typed != self.name).then_some(typed);
        let public = match &self.public {
            Load::Loaded(public) => Some(*public),
            _ => None,
        };
        self.busy = true;
        let playlist_id = self.playlist_id.clone();
        self.saving = Some(Task::spawn(wake, async move {
            client.update_playlist(&playlist_id, name.as_deref(), public).await
        }));
    }

    /// A key while the dialog is up, as the egui version read them itself: in the name, Down
    /// (once sharing is known) goes to the switch and typing edits the name; on the switch, Up
    /// goes back and Space, Left and Right flip it. Enter saves from either, as the modal did.
    /// Esc never reaches here: it is the kit dialog's dismissal (see mount_dialog).
    pub fn on_key(&mut self, press: &Press, client: jellyfin::Client, wake: &Wake) -> bool {
        if self.busy {
            return true;
        }
        match self.field {
            EditField::Name => match &press.key {
                Key::Enter => self.save(client, wake),
                Key::Down if matches!(&self.public, Load::Loaded(_)) => {
                    self.field = EditField::Sharing;
                }
                Key::Backspace => {
                    self.typed.pop();
                }
                _ => {
                    if let Some(c) = press.typed_char() {
                        self.typed.push(c);
                    }
                }
            },
            EditField::Sharing => match &press.key {
                Key::Enter => self.save(client, wake),
                Key::Up => self.field = EditField::Name,
                Key::Left => self.set_public(false),
                Key::Right => self.set_public(true),
                Key::Text(text) if text.as_str() == " " => self.flip_public(),
                _ => {}
            },
        }
        true
    }

    /// Sets sharing directly (Left and Right on the switch).
    fn set_public(&mut self, public: bool) {
        if let Load::Loaded(current) = &mut self.public {
            *current = public;
        }
    }

    /// Flips sharing (Space on the switch, or pressing it).
    fn flip_public(&mut self) {
        if let Load::Loaded(current) = &mut self.public {
            *current = !*current;
        }
    }

    /// Polls the sharing read and the save: `false` once the dialog should be dropped
    /// (saved). A refusal is a toast and the dialog stays, so the name can be fixed.
    pub fn poll(&mut self, services: &mut Services) -> bool {
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.public = match result {
                Ok(public) => Load::Loaded(public),
                Err(err) => Load::Failed(playlist_error(services, &err)),
            };
        }
        if let Some(result) = self.saving.as_mut().and_then(Task::poll) {
            self.saving = None;
            self.busy = false;
            match result {
                Ok(()) => {
                    // The playlist's page and library grid show the new name.
                    services.user_data += 1;
                    return false;
                }
                Err(err) => {
                    let message = playlist_error(services, &err);
                    services.toast(Toast::error(message));
                }
            }
        }
        true
    }

    /// Mounts the dialog into the kit layer. `slot` is where the dialog lives, for its
    /// field's, switch's and buttons' presses and the on_close dismissal to reach it.
    pub fn mount(&self, slot: &EditPlaylistSlot, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy;
        // The name field, drawn rather than bound, as [`AddToPlaylist`] draws its field: the
        // typed name in a box like a field's, with the block cursor at its end while the
        // keyboard is in it. A click into it takes the keyboard back from the switch.
        let name_focused = !busy && self.field == EditField::Name;
        let mut field_row = row()
            .key("edit-playlist-field")
            .w_full()
            .center_y()
            .fill(tokens.inset)
            .border(
                if name_focused { 2. } else { 1. },
                if name_focused {
                    tokens.brand
                } else {
                    tokens.surface_border
                },
            )
            .radius(tokens.radius_control)
            .py(9.)
            .px(12.)
            .child(
                text(self.typed.clone())
                    .key("edit-playlist-field-text")
                    .font(text_style::style("base", scale))
                    .color(tokens.ink),
            );
        if name_focused {
            field_row = field_row.child(
                text("\u{258d}".to_owned())
                    .font(text_style::style("base", scale))
                    .color(tokens.brand),
            );
        }
        let field_slot = slot.clone();
        field_row = field_row.on_press(move |_st: &mut State| {
            if let Ok(mut guard) = field_slot.lock()
                && let Some(dialog) = guard.as_mut()
                && !dialog.busy
            {
                dialog.field = EditField::Name;
            }
        });
        let mut contents = col()
            .key("edit-playlist-contents")
            .w_full()
            .gap(0.0)
            .child(field::label(&tr!("dialog-name"), &tokens, scale))
            .child(field_row)
            .child(el().key("edit-playlist-gap").h(surface::GAP_FIELD));
        let sharing_el: El = match &self.public {
            Load::Loading => label::muted(tr!("dialog-checking-sharing"), &tokens, scale),
            Load::Failed(message) => label::muted(message.clone(), &tokens, scale),
            Load::Loaded(on) => {
                let on = *on;
                let switch_slot = slot.clone();
                let switch =
                    toggle::switch(on, &tr!("dialog-sharing"), &tokens, scale).on_press(move |_st: &mut State| {
                        if let Ok(mut guard) = switch_slot.lock()
                            && let Some(dialog) = guard.as_mut()
                            && !dialog.busy
                        {
                            dialog.field = EditField::Sharing;
                            dialog.flip_public();
                        }
                    });
                let ringed = !busy && self.field == EditField::Sharing;
                let mut sharing_row = row()
                    .key("edit-playlist-sharing")
                    .w_full()
                    .center_y()
                    .gap(surface::GAP_ITEM)
                    .child(
                        text(tr!("dialog-sharing"))
                            .font(text_style::style("base", scale))
                            .color(tokens.ink)
                            .grow(1.0)
                            .shrink(),
                    )
                    .child(switch);
                if ringed {
                    sharing_row = sharing_row.border(2., tokens.brand).radius(tokens.radius_control);
                }
                sharing_row
            }
        };
        contents = contents.child(sharing_el);
        let state = if busy {
            ButtonState::Loading
        } else if self.typed.trim().is_empty() {
            ButtonState::Disabled
        } else {
            ButtonState::Ready
        };
        let save_slot = slot.clone();
        let main = dialog::main_button(&tr!("dialog-save"), state, &tokens, scale).on_press(move |st: &mut State| {
            let client = st.services().session.client.clone();
            let wake = st.wake();
            if let Ok(mut guard) = save_slot.lock()
                && let Some(dialog) = guard.as_mut()
            {
                dialog.save(client, &wake);
            }
        });
        let cancel_slot = slot.clone();
        let cancel = dialog::cancel_button(busy, &tokens, scale).on_press(move |_st: &mut State| {
            if let Ok(mut guard) = cancel_slot.lock()
                && !guard.as_ref().is_some_and(EditPlaylist::busy)
            {
                *guard = None;
            }
        });
        let close_slot = slot.clone();
        mount_dialog(
            s,
            cx,
            "edit-playlist",
            tr!("dialog-edit-playlist"),
            None,
            busy,
            contents,
            Some(dialog::buttons(vec![main, cancel])),
            move |_st: &mut State| {
                if let Ok(mut guard) = close_slot.lock()
                    && !guard.as_ref().is_some_and(EditPlaylist::busy)
                {
                    *guard = None;
                }
            },
        )
    }
}

/// The confirmation before deleting a playlist: its name, what deleting means, and *Delete* or
/// *Cancel*.
pub struct DeletePlaylist {
    playlist_id: String,
    name: String,
    busy: bool,
    /// The delete request while it runs.
    deleting: Option<Task<jellyfin::Result<()>>>,
    /// The delete went through: the page drops the dialog and goes back, the playlist being
    /// gone. Read by the page's poll, which owns the nav.
    deleted: bool,
}

impl DeletePlaylist {
    /// Opens the confirmation on `playlist`.
    pub fn new(playlist: &BaseItemDto) -> Self {
        Self {
            playlist_id: playlist.id.clone(),
            name: playlist.name.clone(),
            busy: false,
            deleting: None,
            deleted: false,
        }
    }

    /// Whether the delete request is running: *Delete* and *Cancel* wait for it.
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Whether the playlist was deleted, for the page to go back on.
    pub fn deleted(&self) -> bool {
        self.deleted
    }

    /// Starts the delete request, unless one is already running.
    pub fn delete(&mut self, client: jellyfin::Client, wake: &Wake) {
        if self.busy {
            return;
        }
        self.busy = true;
        let playlist_id = self.playlist_id.clone();
        self.deleting = Some(Task::spawn(wake, async move { client.delete_item(&playlist_id).await }));
    }

    /// A key while the confirmation is up: Enter is its *Delete*. Esc never reaches here:
    /// it is the kit dialog's dismissal (see mount_dialog).
    pub fn on_key(&mut self, press: &Press, client: jellyfin::Client, wake: &Wake) -> bool {
        if press.key == Key::Enter && !self.busy {
            self.delete(client, wake);
        }
        true
    }

    /// Polls the delete request: `false` once the dialog should be dropped (deleted, with
    /// `deleted` set for the page to go back on). A refusal is a toast and the dialog stays.
    pub fn poll(&mut self, services: &mut Services) -> bool {
        if let Some(result) = self.deleting.as_mut().and_then(Task::poll) {
            self.deleting = None;
            self.busy = false;
            match result {
                Ok(()) => {
                    services.toast(Toast::success(tr!("dialog-deleted", name = self.name.as_str())));
                    services.user_data += 1;
                    self.deleted = true;
                    return false;
                }
                Err(jellyfin::Error::Forbidden) => {
                    let message = tr!("dialog-delete-forbidden", name = self.name.as_str());
                    services.toast(Toast::error(message));
                }
                Err(err) => {
                    let message = services.handle_error(&err);
                    services.toast(Toast::error(message));
                }
            }
        }
        true
    }

    /// Mounts the confirmation into the kit layer. `slot` is where it lives, for its
    /// buttons' presses and the on_close dismissal to reach it.
    pub fn mount(&self, slot: &DeletePlaylistSlot, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy;
        let state = if busy { ButtonState::Loading } else { ButtonState::Ready };
        let delete_slot = slot.clone();
        let main =
            dialog::danger_button(&tr!("dialog-delete"), state, &tokens, scale).on_press(move |st: &mut State| {
                let client = st.services().session.client.clone();
                let wake = st.wake();
                if let Ok(mut guard) = delete_slot.lock()
                    && let Some(dialog) = guard.as_mut()
                {
                    dialog.delete(client, &wake);
                }
            });
        let cancel_slot = slot.clone();
        let cancel = dialog::cancel_button(busy, &tokens, scale).on_press(move |_st: &mut State| {
            if let Ok(mut guard) = cancel_slot.lock()
                && !guard.as_ref().is_some_and(DeletePlaylist::busy)
            {
                *guard = None;
            }
        });
        let contents = col().key("delete-playlist-contents").w_full().gap(0.0).child(
            text(tr!("dialog-delete-note"))
                .font(text_style::style("base", scale))
                .color(tokens.ink),
        );
        let title = tr!("dialog-delete-title", name = self.name.as_str());
        let close_slot = slot.clone();
        mount_dialog(
            s,
            cx,
            "delete-playlist",
            title,
            None,
            busy,
            contents,
            Some(dialog::buttons(vec![main, cancel])),
            move |_st: &mut State| {
                if let Ok(mut guard) = close_slot.lock()
                    && !guard.as_ref().is_some_and(DeletePlaylist::busy)
                {
                    *guard = None;
                }
            },
        )
    }
}

#[cfg(test)]
mod add_playlist_tests {
    use jellyfin::models::BaseItemDto;

    use super::{AddRow, add_rows};

    fn playlist(id: &str, name: &str, entries: u32) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": name,
            "Type": "Playlist",
            "ChildCount": entries,
        }))
        .expect("playlist")
    }

    fn lines(rows: &[AddRow]) -> Vec<(&str, Option<&str>, Option<u32>)> {
        rows.iter()
            .map(|row| (row.name.as_str(), row.playlist_id.as_deref(), row.entries))
            .collect()
    }

    #[test]
    fn every_playlist_until_something_is_typed() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&add_rows(&playlists, "")),
            [("Action", Some("a"), Some(3)), ("Best of", Some("b"), Some(1))]
        );
    }

    #[test]
    fn typing_filters_without_regard_to_case() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&add_rows(&playlists, "  be ")),
            [("Best of", Some("b"), Some(1)), ("be", None, None)],
            "a filter that names no playlist also offers to make one"
        );
        assert_eq!(
            lines(&add_rows(&playlists, "ACT")),
            [("Action", Some("a"), Some(3)), ("ACT", None, None)]
        );
    }

    #[test]
    fn a_name_nobody_has_offers_a_new_playlist() {
        let playlists = [playlist("a", "Action", 3)];
        assert_eq!(
            lines(&add_rows(&playlists, " Watch later ")),
            [("Watch later", None, None)]
        );
    }

    #[test]
    fn a_name_a_playlist_already_has_offers_no_second_one() {
        let playlists = [playlist("a", "Action", 3)];
        assert_eq!(lines(&add_rows(&playlists, "action")), [("Action", Some("a"), Some(3))]);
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
        assert_eq!(
            authorise_key(&press(Key::Escape), true, false),
            Some(AuthoriseKey::Close)
        );
        assert_eq!(
            authorise_key(&press(Key::Escape), true, true),
            None,
            "busy: a request is out"
        );
        assert_eq!(
            authorise_key(&press(Key::Enter), true, false),
            Some(AuthoriseKey::Submit)
        );
        assert_eq!(
            authorise_key(&press(Key::Enter), false, false),
            None,
            "nothing to authorise"
        );
        assert_eq!(authorise_key(&press(Key::Enter), true, true), None);
        // Typing and Backspace belong to the field.
        assert_eq!(authorise_key(&press(Key::Backspace), true, false), None);
        assert_eq!(authorise_key(&press(Key::Text("1".into())), true, false), None);
    }
}
