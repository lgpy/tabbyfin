//! Dialogs over a page: *Add to playlist*, *Edit playlist*, the confirmation before
//! deleting a playlist, and the player's *Save queue as playlist*.
//!
//! A page keeps the dialog it opened and draws it every frame; [`show`](AddToPlaylist::show)
//! returns `false` once it's done, and the page drops it. They're `egui::Modal`s, so their
//! backdrop blocks the page, and egui keeps the keyboard while one is open (`keys.rs`): each
//! dialog reads the keys it uses itself. That's also why its buttons and rows take no focus
//! (`Sense::CLICK`): Space and Enter belong to the dialog, not to whatever egui would focus.
//! The frame they share (backdrop, width, title, buttons) is `widgets::dialog`.
//!
//! Requests run as `Task`s and report as toasts; a change that worked bumps
//! `services.user_data`, so the pages showing playlists load again.

use egui::{Key, Modifiers, Response, Ui, Vec2, vec2};
use egui_material_icons::icons::{ICON_ADD, ICON_PLAYLIST_PLAY};
use jellyfin::ItemsQuery;
use jellyfin::models::{BaseItemDto, BaseItemKind, ItemSortBy};
use tabbyfin_core::quick_connect::{
    self, QuickConnectAuthorization, QuickConnectAuthorizationStep, QuickConnectEnabled,
};

use crate::i18n::tr;
use crate::keyboard::Kind;
use crate::nav::NavRequest;
use crate::task::Task;
use crate::theme;
use crate::toasts::Toast;
use crate::views::PageCx;
use crate::widgets::button::{Focus, State};
use crate::widgets::list_row::{self, Leading, ListRow};
use crate::widgets::popup;
use crate::widgets::text::Load;
use crate::widgets::{dialog, field, label, surface, toggle};

/// How wide the dialogs are outside: 420 points inside, give or take, with the surface's
/// padding round it.
const WIDTH: f32 = 460.;
/// The playlist list scrolls once it's this tall.
const LIST_MAX_H: f32 = 320.;
/// The gap between playlist rows.
const ROW_GAP: f32 = 6.;

/// The "Add to playlist" dialog: typing filters the user's playlists, Enter (or a click) adds
/// the item to the highlighted one, or makes a new playlist with the typed name.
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
    working: Option<Task<(String, jellyfin::Result<Outcome>)>>,
    /// The text field asks for the keyboard on the next frame, once it exists.
    focus: bool,
    /// The highlight moved: bring it back on screen.
    scroll_to_highlight: bool,
    /// The keyboard moved the highlight last, rather than the pointer: the highlighted row
    /// gets the focus ring, so it's clear which one Enter picks.
    keyboard: bool,
}

/// How adding to a playlist went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Added,
    Created,
    AlreadyThere,
}

/// A line of the list: an existing playlist, or a new one named by what's typed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    /// `None` for a new playlist, which is made with the typed name.
    playlist_id: Option<String>,
    name: String,
    /// The playlist's entry count, when the server gave one.
    entries: Option<u32>,
}

impl AddToPlaylist {
    /// Opens the dialog on `item`: the playlists load as it shows.
    pub fn new(cx: &mut PageCx, item: &BaseItemDto) -> Self {
        let client = cx.services.session.client.clone();
        let loading = Some(Task::spawn(cx.ctx, async move {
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
            focus: true,
            scroll_to_highlight: false,
            keyboard: true,
        }
    }

    /// Draws the dialog: `false` once it should be dropped (added, or closed).
    pub fn show(&mut self, cx: &mut PageCx) -> bool {
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.playlists = match result {
                Ok(playlists) => Load::Loaded(playlists),
                Err(err) => Load::Failed(cx.services.handle_error(&err)),
            };
        }
        if let Some((name, result)) = self.working.as_mut().and_then(Task::poll) {
            self.working = None;
            self.busy = false;
            match result {
                Ok(outcome) => {
                    let toast = match outcome {
                        Outcome::Added => Toast::success(tr!("dialog-added", name = name.as_str())),
                        Outcome::Created => Toast::success(tr!("dialog-created", name = name.as_str())),
                        Outcome::AlreadyThere => Toast::info(tr!(
                            "dialog-already-there",
                            item = self.item_name.as_str(),
                            name = name.as_str()
                        )),
                    };
                    cx.services.toast(toast);
                    // Open playlist pages reload with the new entry.
                    cx.services.user_data += 1;
                    return false;
                }
                // Someone else's playlist, shared for viewing only.
                Err(jellyfin::Error::Forbidden) => {
                    let message = tr!("dialog-cant-change", name = name.as_str());
                    cx.services.toast(Toast::error(message));
                }
                Err(err) => {
                    let message = cx.services.handle_error(&err);
                    cx.services.toast(Toast::error(message));
                }
            }
        }

        let ctx = cx.ctx;
        let mut chosen = None;
        let id = egui::Id::unique("add_to_playlist");
        // What to type goes under the title rather than in the field, which has the keyboard
        // from the start and so never shows a hint (`field::single_line`).
        let subtitle = tr!("dialog-add-subtitle");
        let modal = dialog::show(ctx, id, WIDTH, &tr!("dialog-add-to-playlist"), Some(&subtitle), |ui| {
            // Enter picks the highlighted line; the field never sees it, or it would only give
            // up the focus.
            let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
            let field = ui.add(field::single_line(ui, id.with("field"), &mut self.typed, "").interactive(!self.busy));
            field::shown(&field, Kind::Name);
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            if field.changed() {
                // A different filter: back to the top line.
                self.highlighted = 0;
                self.scroll_to_highlight = true;
                self.keyboard = true;
            }

            // Up and Down move the highlight, wrapping round as a menu's does; the field has
            // nothing to move to on one line, and its own focus filter keeps egui from moving
            // focus with them (`TextEdit` locks the vertical arrows).
            let rows = self.rows();
            self.highlighted = self.highlighted.min(rows.len().saturating_sub(1));
            let (up, down) = ui.input_mut(|input| {
                (
                    input.consume_key(Modifiers::NONE, Key::ArrowUp),
                    input.consume_key(Modifiers::NONE, Key::ArrowDown),
                )
            });
            if !rows.is_empty() && !self.busy {
                if up || down {
                    let step = if down { 1 } else { -1 };
                    self.highlighted = popup::step(Some(self.highlighted), step, rows.len()).unwrap_or(0);
                    self.scroll_to_highlight = true;
                    self.keyboard = true;
                }
                if enter {
                    chosen = Some(self.highlighted);
                }
            }
            ui.add_space(surface::GAP_FIELD);
            self.list(ui, &rows, &mut chosen);
        });

        if let Some(index) = chosen {
            self.choose(index, cx);
        }
        dialog::keep_open(&modal, self.busy)
    }

    /// The list under the field: a status line, or the rows, scrolling once it's long. Its
    /// height is worked out from the rows', since a `ScrollArea` given the modal's leftover
    /// height would keep it at the first frame's.
    fn list(&mut self, ui: &mut Ui, rows: &[Row], chosen: &mut Option<usize>) {
        let row_height = list_row::regular_height(ui);
        let height = (rows.len() as f32 * (row_height + ROW_GAP) - ROW_GAP)
            .min(LIST_MAX_H)
            .max(row_height);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                egui::ScrollArea::vertical().show(ui, |ui| self.lines(ui, rows, chosen));
            },
        );
    }

    /// The list's contents, in the space [`Self::list`] gives it.
    fn lines(&mut self, ui: &mut Ui, rows: &[Row], chosen: &mut Option<usize>) {
        match &self.playlists {
            Load::Loading => {
                ui.label(label::muted(ui, tr!("dialog-loading-playlists")));
            }
            Load::Failed(error) => {
                ui.label(label::muted(ui, error.clone()));
            }
            Load::Loaded(_) if rows.is_empty() => {
                let typed = !self.typed.trim().is_empty();
                let line = if typed {
                    tr!("dialog-no-playlist-named")
                } else {
                    tr!("dialog-no-playlists")
                };
                ui.label(label::muted(ui, line));
            }
            Load::Loaded(_) => {
                let pointer_moved = ui.input(|input| input.pointer.delta() != Vec2::ZERO);
                for (index, row) in rows.iter().enumerate() {
                    let highlighted = index == self.highlighted;
                    let response = playlist_row(ui, row, highlighted, highlighted && self.keyboard);
                    // The pointer takes the highlight, as it does in a menu, so Enter picks the
                    // row under it.
                    if response.hovered() && pointer_moved {
                        self.highlighted = index;
                        self.keyboard = false;
                    }
                    if highlighted && std::mem::take(&mut self.scroll_to_highlight) {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    if response.clicked() && !self.busy {
                        *chosen = Some(index);
                    }
                }
            }
        }
    }

    /// The list's lines for what's typed, or nothing before the playlists arrived.
    fn rows(&self) -> Vec<Row> {
        match &self.playlists {
            Load::Loaded(playlists) => rows(playlists, &self.typed),
            _ => Vec::new(),
        }
    }

    /// Adds the item to the line at `index`, or makes that playlist and puts the item in it.
    fn choose(&mut self, index: usize, cx: &mut PageCx) {
        if self.busy {
            return;
        }
        let Some(row) = self.rows().get(index).cloned() else {
            return;
        };
        self.busy = true;
        let client = cx.services.session.client.clone();
        let item_id = self.item_id.clone();
        let check_duplicate = self.check_duplicate;
        self.working = Some(Task::spawn(cx.ctx, async move {
            let name = row.name;
            let ids = [item_id.clone()];
            let outcome: jellyfin::Result<Outcome> = async {
                let Some(playlist_id) = row.playlist_id else {
                    client.create_playlist(&name, &ids).await?;
                    return Ok(Outcome::Created);
                };
                if check_duplicate {
                    let entries = client.playlist_items(&playlist_id, &[]).await?;
                    if entries.items.iter().any(|entry| entry.id == item_id) {
                        return Ok(Outcome::AlreadyThere);
                    }
                }
                client.add_to_playlist(&playlist_id, &ids).await?;
                Ok(Outcome::Added)
            }
            .await;
            (name, outcome)
        }));
    }
}

/// The player's "Save queue as playlist" dialog: a name to start with the show's or item's, and
/// Enter (or *Save*) makes a playlist of what's playing and what's queued.
pub struct SaveQueue {
    /// The items to put in it, in order.
    ids: Vec<String>,
    typed: String,
    busy: bool,
    /// The create request while it runs, with the name it was made under.
    saving: Option<Task<(String, jellyfin::Result<String>)>>,
    /// The text field asks for the keyboard on the next frame.
    focus: bool,
}

impl SaveQueue {
    /// Opens the dialog for `ids`, with `name` typed in already.
    pub fn new(ids: Vec<String>, name: String) -> Self {
        Self {
            ids,
            typed: name,
            busy: false,
            saving: None,
            focus: true,
        }
    }

    /// Draws the dialog: `false` once it should be dropped (saved, or closed).
    pub fn show(&mut self, cx: &mut PageCx) -> bool {
        if let Some((name, result)) = self.saving.as_mut().and_then(Task::poll) {
            self.saving = None;
            self.busy = false;
            match result {
                Ok(_) => {
                    cx.services
                        .toast(Toast::success(tr!("dialog-created", name = name.as_str())));
                    // Playlist pages and libraries show the new one.
                    cx.services.user_data += 1;
                    return false;
                }
                Err(err) => {
                    let message = cx.services.handle_error(&err);
                    cx.services.toast(Toast::error(message));
                }
            }
        }

        let ctx = cx.ctx;
        let mut save = false;
        let id = egui::Id::unique("save_queue");
        let subtitle = tr!("dialog-save-queue-count", count = self.ids.len());
        let modal = dialog::show(ctx, id, WIDTH, &tr!("dialog-save-queue"), Some(&subtitle), |ui| {
            // Enter saves; the field never sees it.
            let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
            field::label(ui, &tr!("dialog-name"));
            let field = ui.add(field::single_line(ui, id.with("name"), &mut self.typed, "").interactive(!self.busy));
            field::shown(&field, Kind::Name);
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            ui.add_space(surface::GAP_FIELD);
            dialog::buttons(ui, |ui| {
                let state = if self.busy {
                    State::Loading
                } else if self.typed.trim().is_empty() {
                    State::Disabled
                } else {
                    State::Ready
                };
                if dialog::main(ui, &tr!("dialog-save"), state).clicked() {
                    save = true;
                }
                dialog::cancel(ui);
            });
            if enter && !self.busy && !self.typed.trim().is_empty() {
                save = true;
            }
        });

        if save {
            self.save(cx);
        }
        !modal.should_close()
    }

    fn save(&mut self, cx: &mut PageCx) {
        let name = self.typed.trim().to_owned();
        if self.busy || name.is_empty() {
            return;
        }
        self.busy = true;
        let client = cx.services.session.client.clone();
        let ids = self.ids.clone();
        self.saving = Some(Task::spawn(cx.ctx, async move {
            let result = client.create_playlist(&name, &ids).await;
            (name, result)
        }));
    }
}

/// The "Edit playlist" dialog: rename a playlist, and share it with everyone on the server or
/// keep it to yourself. Down moves from the name to the sharing switch (Space, Left or Right
/// flip it), Up goes back, and Enter saves only what changed.
pub struct EditPlaylist {
    playlist_id: String,
    /// The name the dialog opened with, to send it only if it changed.
    name: String,
    typed: String,
    /// Shared with everyone on the server; read from the server when the dialog opens.
    public: Load<bool>,
    /// Where the dialog's own keyboard is.
    field: Field,
    busy: bool,
    loading: Option<Task<jellyfin::Result<bool>>>,
    /// The save request while it runs.
    saving: Option<Task<jellyfin::Result<()>>>,
    /// The text field asks for the keyboard on the next frame.
    focus: bool,
}

/// Which of the dialog's two controls the keyboard is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Sharing,
}

impl EditPlaylist {
    /// Opens the dialog on `playlist`: who can see it is fetched as it shows.
    pub fn new(cx: &mut PageCx, playlist: &BaseItemDto) -> Self {
        let client = cx.services.session.client.clone();
        let playlist_id = playlist.id.clone();
        let loading = Some(Task::spawn(cx.ctx, async move {
            client.playlist_is_public(&playlist_id).await
        }));
        Self {
            playlist_id: playlist.id.clone(),
            name: playlist.name.clone(),
            typed: playlist.name.clone(),
            public: Load::Loading,
            field: Field::Name,
            busy: false,
            loading,
            saving: None,
            focus: true,
        }
    }

    /// Draws the dialog: `false` once it should be dropped (saved, or closed).
    pub fn show(&mut self, cx: &mut PageCx) -> bool {
        if let Some(result) = self.loading.as_mut().and_then(Task::poll) {
            self.loading = None;
            self.public = match result {
                Ok(public) => Load::Loaded(public),
                Err(err) => Load::Failed(describe(&err, cx)),
            };
        }
        if let Some(result) = self.saving.as_mut().and_then(Task::poll) {
            self.saving = None;
            self.busy = false;
            match result {
                Ok(()) => {
                    // The playlist's page and library grid show the new name.
                    cx.services.user_data += 1;
                    return false;
                }
                Err(err) => {
                    let message = describe(&err, cx);
                    cx.services.toast(Toast::error(message));
                }
            }
        }

        let ctx = cx.ctx;
        let mut save = false;
        let id = egui::Id::unique("edit_playlist");
        let modal = dialog::show(ctx, id, WIDTH, &tr!("dialog-edit-playlist"), None, |ui| {
            // Enter saves; the field never sees it.
            let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
            if !self.busy {
                self.keys(ui);
            }

            field::label(ui, &tr!("dialog-name"));
            let field = ui.add(field::single_line(ui, id.with("name"), &mut self.typed, "").interactive(!self.busy));
            field::shown(&field, Kind::Name);
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            // A click into the name takes the keyboard back from the sharing switch.
            if field.gained_focus() {
                self.field = Field::Name;
            }
            ui.add_space(surface::GAP_FIELD);
            match &self.public {
                Load::Loading => {
                    ui.label(label::muted(ui, tr!("dialog-checking-sharing")));
                }
                Load::Failed(message) => {
                    ui.label(label::muted(ui, message.clone()));
                }
                Load::Loaded(public) => {
                    let on = *public;
                    let ringed = self.field == Field::Sharing;
                    let row = toggle::row(ui, on, &tr!("dialog-sharing"), Focus::Skip, ringed);
                    if row.clicked() && !self.busy {
                        self.field = Field::Sharing;
                        let_keyboard_go(ui);
                        self.public = Load::Loaded(!on);
                    }
                }
            }
            dialog::buttons(ui, |ui| {
                let state = if self.busy {
                    State::Loading
                } else if self.typed.trim().is_empty() {
                    State::Disabled
                } else {
                    State::Ready
                };
                if dialog::main(ui, &tr!("dialog-save"), state).clicked() {
                    save = true;
                }
                dialog::cancel_unless(ui, self.busy);
            });
            if enter && !self.busy && !self.typed.trim().is_empty() {
                save = true;
            }
        });

        if save {
            self.save(cx);
        }
        dialog::keep_open(&modal, self.busy)
    }

    /// The dialog's own keys: Down to the switch, Up back to the name, Space, Left and Right to
    /// flip it. The name keeps the keys it needs itself, or its cursor couldn't be moved.
    fn keys(&mut self, ui: &mut Ui) {
        match self.field {
            Field::Name => {
                let down = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown));
                if down && matches!(self.public, Load::Loaded(_)) {
                    self.field = Field::Sharing;
                    let_keyboard_go(ui);
                }
            }
            Field::Sharing => {
                let (up, left, right, space) = ui.input_mut(|input| {
                    (
                        input.consume_key(Modifiers::NONE, Key::ArrowUp),
                        input.consume_key(Modifiers::NONE, Key::ArrowLeft),
                        input.consume_key(Modifiers::NONE, Key::ArrowRight),
                        input.consume_key(Modifiers::NONE, Key::Space),
                    )
                });
                if up {
                    self.field = Field::Name;
                    self.focus = true;
                }
                let flip = space || left || right;
                if flip && let Load::Loaded(public) = &mut self.public {
                    if left {
                        *public = false;
                    } else if right {
                        *public = true;
                    } else {
                        *public = !*public;
                    }
                }
            }
        }
    }

    /// Saves only what changed; sharing stays as it is if it couldn't be read.
    fn save(&mut self, cx: &mut PageCx) {
        if self.busy {
            return;
        }
        let typed = self.typed.trim().to_owned();
        if typed.is_empty() {
            return;
        }
        let name = (typed != self.name).then_some(typed);
        let public = match self.public {
            Load::Loaded(public) => Some(public),
            _ => None,
        };
        self.busy = true;
        let client = cx.services.session.client.clone();
        let playlist_id = self.playlist_id.clone();
        self.saving = Some(Task::spawn(cx.ctx, async move {
            client.update_playlist(&playlist_id, name.as_deref(), public).await
        }));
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
}

impl DeletePlaylist {
    /// Opens the confirmation on `playlist`.
    pub fn new(playlist: &BaseItemDto) -> Self {
        Self {
            playlist_id: playlist.id.clone(),
            name: playlist.name.clone(),
            busy: false,
            deleting: None,
        }
    }

    /// Draws the confirmation: `false` once it should be dropped (deleted, or closed).
    pub fn show(&mut self, cx: &mut PageCx) -> bool {
        if let Some(result) = self.deleting.as_mut().and_then(Task::poll) {
            self.deleting = None;
            self.busy = false;
            match result {
                Ok(()) => {
                    cx.services
                        .toast(Toast::success(tr!("dialog-deleted", name = self.name.as_str())));
                    cx.services.user_data += 1;
                    // Back to the page before the playlist's, which is gone.
                    cx.nav.push(NavRequest::Back);
                    return false;
                }
                Err(jellyfin::Error::Forbidden) => {
                    let message = tr!("dialog-delete-forbidden", name = self.name.as_str());
                    cx.services.toast(Toast::error(message));
                }
                Err(err) => {
                    let message = cx.services.handle_error(&err);
                    cx.services.toast(Toast::error(message));
                }
            }
        }

        let ctx = cx.ctx;
        let mut delete = false;
        let title = tr!("dialog-delete-title", name = self.name.as_str());
        let modal = dialog::show(ctx, egui::Id::unique("delete_playlist"), WIDTH, &title, None, |ui| {
            ui.label(tr!("dialog-delete-note"));
            dialog::buttons(ui, |ui| {
                let state = if self.busy { State::Loading } else { State::Ready };
                if dialog::danger(ui, &tr!("dialog-delete"), state).clicked() {
                    delete = true;
                }
                dialog::cancel_unless(ui, self.busy);
            });
            // Enter is the confirmation's Delete.
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) && !self.busy {
                delete = true;
            }
        });

        if delete {
            self.delete(cx);
        }
        dialog::keep_open(&modal, self.busy)
    }

    fn delete(&mut self, cx: &mut PageCx) {
        if self.busy {
            return;
        }
        self.busy = true;
        let client = cx.services.session.client.clone();
        let playlist_id = self.playlist_id.clone();
        self.deleting = Some(Task::spawn(
            cx.ctx,
            async move { client.delete_item(&playlist_id).await },
        ));
    }
}

/// *Authorise a device…*: the Quick Connect code another device shows, typed here and approved
/// for the signed-in user, which signs that device in as them. Enter authorises. A refusal is
/// worded under the field and keeps the dialog open, so a mistyped code can be fixed.
pub struct AuthoriseDevice {
    typed: String,
    /// What went wrong with the last try, in words.
    error: Option<String>,
    focus: bool,
    /// The authorise request while it runs.
    authorising: Option<Task<QuickConnectAuthorization>>,
}

impl AuthoriseDevice {
    pub fn new() -> Self {
        Self {
            typed: String::new(),
            error: None,
            focus: true,
            authorising: None,
        }
    }

    /// Draws the dialog: `false` once it should be dropped (authorised, or closed).
    pub fn show(&mut self, cx: &mut PageCx) -> bool {
        if let Some(result) = self.authorising.as_mut().and_then(Task::poll) {
            self.authorising = None;
            match result {
                QuickConnectAuthorization::Done => {
                    cx.services.toast(Toast::success(tr!("dialog-authorise-done")));
                    return false;
                }
                QuickConnectAuthorization::Off => self.error = Some(tr!("dialog-authorise-off")),
                QuickConnectAuthorization::Failed(error) => {
                    if error.code == "not-found" {
                        self.error = Some(tr!("dialog-authorise-wrong"));
                    } else if error.code == "status" {
                        self.error = Some(tr!("dialog-authorise-failed"));
                    } else {
                        // A `401` that Quick Connect being on doesn't explain is a dead token,
                        // and ends the session here as anywhere.
                        self.error = Some(cx.services.handle_core_error(&error));
                    }
                }
            }
            self.focus = true;
        }

        let ctx = cx.ctx;
        let busy = self.authorising.is_some();
        let mut authorise = false;
        let id = egui::Id::unique("authorise_device");
        let note = tr!("dialog-authorise-note", name = cx.services.session.user.name.as_str());
        let modal = dialog::show(ctx, id, WIDTH, &tr!("dialog-authorise-title"), Some(&note), |ui| {
            // Enter authorises; the field never sees it.
            let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
            field::label(ui, &tr!("dialog-authorise-code"));
            let field = ui.add(field::single_line(ui, id.with("code"), &mut self.typed, "").interactive(!busy));
            field::shown(&field, Kind::Text);
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            if let Some(error) = &self.error {
                ui.add_space(surface::GAP_FIELD);
                ui.label(label::muted(ui, error.clone()));
            }
            let ready = !self.typed.trim().is_empty();
            dialog::buttons(ui, |ui| {
                let state = if busy {
                    State::Loading
                } else if ready {
                    State::Ready
                } else {
                    State::Disabled
                };
                if dialog::main(ui, &tr!("dialog-authorise"), state).clicked() {
                    authorise = true;
                }
                dialog::cancel(ui);
            });
            if enter && ready && !busy {
                authorise = true;
            }
        });

        if authorise {
            self.error = None;
            let client = cx.services.session.client.clone();
            // The code's spaces (it's often read out in groups) aren't part of it.
            let code = quick_connect::normalize_code(&self.typed);
            self.authorising = Some(Task::spawn(cx.ctx, async move {
                match quick_connect::authorize(client.quick_connect_authorize(&code).await) {
                    QuickConnectAuthorizationStep::Done => QuickConnectAuthorization::Done,
                    // The server answers `401` when Quick Connect is off, and for a dead token
                    // too: ask which. If asking fails, that failure is the answer (the network
                    // may have dropped), not a reason to end the session.
                    QuickConnectAuthorizationStep::CheckEnabled => {
                        match quick_connect::enabled_after_unauthorized(client.quick_connect_enabled().await) {
                            QuickConnectEnabled::Off => QuickConnectAuthorization::Off,
                            QuickConnectEnabled::Failed(error) => QuickConnectAuthorization::Failed(error),
                        }
                    }
                    QuickConnectAuthorizationStep::Failed(error) => QuickConnectAuthorization::Failed(error),
                }
            }));
        }
        !modal.should_close()
    }
}

/// The list's lines for what's typed: every playlist whose name contains it, then a new
/// playlist named by it unless one already has that name.
fn rows(playlists: &[BaseItemDto], typed: &str) -> Vec<Row> {
    let typed = typed.trim();
    let needle = typed.to_lowercase();
    let mut rows: Vec<Row> = playlists
        .iter()
        .filter(|playlist| playlist.name.to_lowercase().contains(&needle))
        .map(|playlist| Row {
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
        rows.push(Row {
            playlist_id: None,
            name: typed.to_owned(),
            entries: None,
        });
    }
    rows
}

/// One line of the playlist list: the icon, the name, and the entry count at the right end. The
/// dialog keeps the keyboard and moves `highlighted` with the pointer itself; `ring` says the
/// keyboard put it there.
fn playlist_row(ui: &mut Ui, row: &Row, highlighted: bool, ring: bool) -> Response {
    let tokens = theme::tokens_of(ui);
    let (name, icon, colour) = match row.playlist_id {
        Some(_) => (row.name.clone(), ICON_PLAYLIST_PLAY, tokens.ink_muted),
        None => (
            tr!("dialog-new-playlist", name = row.name.as_str()),
            ICON_ADD,
            tokens.brand,
        ),
    };
    let detail = row.entries.map(entry_count);
    let label = match &detail {
        Some(detail) => tr!("dialog-row-label", name = name.as_str(), detail = detail.as_str()),
        None => name.clone(),
    };
    ListRow::new(&name)
        .sunk()
        .leading(Leading::Icon(icon, colour))
        .detail(detail.as_deref())
        .highlighted(highlighted)
        .ringed(ring)
        .no_hover()
        .label(&label)
        .show(ui)
        .row
}

/// The sharing switch takes no widget focus, so the name must let go of the keyboard on the way
/// to it; otherwise Space would type into the name instead of flipping the switch.
fn let_keyboard_go(ui: &Ui) {
    ui.memory_mut(|memory| memory.stop_text_input());
}

fn entry_count(count: u32) -> String {
    // A second, plain argument: Fluent formats a number with the locale's digit grouping, which
    // would add a separator the count never had.
    tr!("dialog-item-count", count = count, digits = count.to_string())
}

/// Another user's playlist answers 404 to changes (and 403 to some reads).
fn describe(err: &jellyfin::Error, cx: &mut PageCx) -> String {
    match err {
        jellyfin::Error::NotFound | jellyfin::Error::Forbidden => tr!("dialog-playlist-forbidden"),
        err => cx.services.handle_error(err),
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{Row, rows};

    fn playlist(id: &str, name: &str, entries: u32) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({
            "Id": id,
            "Name": name,
            "Type": "Playlist",
            "ChildCount": entries,
        }))
        .expect("playlist")
    }

    fn lines(rows: &[Row]) -> Vec<(&str, Option<&str>, Option<u32>)> {
        rows.iter()
            .map(|row| (row.name.as_str(), row.playlist_id.as_deref(), row.entries))
            .collect()
    }

    #[test]
    fn every_playlist_until_something_is_typed() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&rows(&playlists, "")),
            [("Action", Some("a"), Some(3)), ("Best of", Some("b"), Some(1))]
        );
    }

    #[test]
    fn typing_filters_without_regard_to_case() {
        let playlists = [playlist("a", "Action", 3), playlist("b", "Best of", 1)];
        assert_eq!(
            lines(&rows(&playlists, "  be ")),
            [("Best of", Some("b"), Some(1)), ("be", None, None)],
            "a filter that names no playlist also offers to make one"
        );
        assert_eq!(
            lines(&rows(&playlists, "ACT")),
            [("Action", Some("a"), Some(3)), ("ACT", None, None)]
        );
    }

    #[test]
    fn a_name_nobody_has_offers_a_new_playlist() {
        let playlists = [playlist("a", "Action", 3)];
        assert_eq!(
            lines(&rows(&playlists, " Watch later ")),
            // The typed name is trimmed.
            [("Watch later", None, None)]
        );
    }

    #[test]
    fn a_name_a_playlist_already_has_offers_no_second_one() {
        let playlists = [playlist("a", "Action", 3)];
        assert_eq!(lines(&rows(&playlists, "action")), [("Action", Some("a"), Some(3))]);
    }

    #[test]
    fn nothing_but_a_new_playlist_before_any_exist() {
        assert_eq!(
            lines(&rows(&[], "First")),
            [("First", None, None)],
            "typing makes the first playlist"
        );
        assert!(rows(&[], "").is_empty());
    }
}
