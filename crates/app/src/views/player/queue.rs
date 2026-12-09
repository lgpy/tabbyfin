//! The player's queue panel: what's playing and what's queued after it, hanging from the queue
//! button over the video like the chapters menu, with repeat and shuffle beside its label. A
//! click on an entry plays it, its round buttons move or remove it, and the keyboard does the
//! same (it's the player's Q key that opens it): Up and Down walk the toggles and the entries,
//! Enter plays the highlighted entry or flips the toggle, Delete removes an entry, Alt+Up and
//! Alt+Down move it, and Q or Esc close the panel.
//!
//! Only the solo player has one: in a SyncPlay group the group's queue is in its panel, and a
//! cast's is the TV's.
//!
//! The egui version read the panel's keys itself while it was open; here they come through
//! the player's `overlay_key` (raw presses: Delete, Alt+arrows) and, as a fallback for the
//! arrows and Enter that have player bindings, through its `on_key`. The panel's own state
//! (the highlight, the save dialog) lives in [`QueuePanel`].

use rune::{Cx, El, Key, Tx, col, el, row, text};

use super::PlayerPage;
use crate::app::State;
use crate::i18n::tr;
use crate::keys::Press;
use crate::services::Services;
use crate::task::Task;
use crate::theme::over_video;
use crate::theme::{Tokens, text as text_style};
use crate::widgets::button::State as ButtonState;
use crate::widgets::dialog;
use crate::widgets::field;
use crate::widgets::focus::{self, Place};
use crate::widgets::prompt;
use crate::widgets::round_button;
use crate::widgets::surface;

/// The panel's width, and how tall its list grows before it scrolls.
pub(super) const QUEUE_W: f32 = 360.;
const QUEUE_MAX_H: f32 = 420.;
/// The overline's height and the toggles' size, as the SyncPlay panel's.
const HEADING_H: f32 = 30.;
/// A queued row's height.
const ROW_H: f32 = 34.;

/// Material Symbols glyphs (filled set).
const GLYPH_PLAY: &str = "\u{e037}";
const GLYPH_REPEAT: &str = "\u{e040}";
const GLYPH_REPEAT_ONE: &str = "\u{e041}";
const GLYPH_SHUFFLE: &str = "\u{e043}";
const GLYPH_UP: &str = "\u{e5d8}";
const GLYPH_DOWN: &str = "\u{e5db}";
const GLYPH_REMOVE: &str = "\u{e5cd}";

/// What the keyboard can be on, in the order Up and Down walk them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    Repeat,
    Shuffle,
    /// A queued item, by its place among the queued ones.
    Item(usize),
    /// *Save as playlist.*, under the entries, when there are any.
    Save,
}

/// The entries for a queue of `queued` items.
pub(super) fn entries(queued: usize) -> Vec<Entry> {
    [Entry::Repeat, Entry::Shuffle]
        .into_iter()
        .chain((0..queued).map(Entry::Item))
        .chain((queued > 0).then_some(Entry::Save))
        .collect()
}

/// The highlight clamped to a queue that shrank under it: no queued entries left puts it back
/// on the repeat toggle.
pub(super) fn clamp_highlight(highlight: Option<Entry>, queued: usize) -> Option<Entry> {
    match highlight {
        Some(Entry::Item(at)) => Some(if queued == 0 {
            Entry::Repeat
        } else {
            Entry::Item(at.min(queued - 1))
        }),
        other => other,
    }
}

/// The panel's own state: where the keyboard is, and its save dialog.
#[derive(Default)]
pub(super) struct QueuePanel {
    /// `None` when a click opened the panel, until an arrow key picks an entry.
    pub(super) highlight: Option<Entry>,
    /// The *Save as playlist* dialog, while it's open.
    pub(super) saving: Option<SaveQueue>,
}

impl PlayerPage {
    /// Opens the queue panel if it's closed, closes it if it's open: the button's click, and the
    /// Q key (which starts the highlight on the first queued entry). With nothing queued there's
    /// no button, so Q opens nothing either.
    pub(super) fn toggle_queue(&mut self, services: &mut Services, from_keyboard: bool) {
        if self.queue_open {
            self.close_queue();
            return;
        }
        if services.playback.queued().len() == 0 {
            return;
        }
        self.queue.highlight = from_keyboard.then_some(Entry::Item(0));
        self.queue_open = true;
        self.show_controls();
    }

    /// Closes the panel and takes its keyboard highlight off.
    pub(super) fn close_queue(&mut self) {
        self.queue_open = false;
        self.queue.highlight = None;
    }

    /// Opens the dialog for what plays and what's queued, named for the show or the item.
    fn save_queue(&mut self, services: &Services) {
        let Some(state) = services.playback.now_playing() else {
            return;
        };
        let name = state
            .item
            .series_name
            .clone()
            .unwrap_or_else(|| state.item.name.clone());
        let ids: Vec<String> = std::iter::once(&state.item)
            .chain(services.playback.queued())
            .map(|item| item.id.clone())
            .collect();
        self.queue.saving = Some(SaveQueue::new(ids, name));
    }

    /// The panel's keys from a raw press, while the panel is open (routed by the player's
    /// `overlay_key`). Returns whether the key was the panel's.
    pub(super) fn queue_press(&mut self, services: &mut Services, press: &Press) -> bool {
        if !self.queue_open {
            return false;
        }
        let typed_q = matches!(&press.key, Key::Text(t) if t == "q");
        if press.key == Key::Escape || typed_q {
            self.close_queue();
            return true;
        }
        let len = services.playback.queued().len();
        self.queue.highlight = clamp_highlight(self.queue.highlight, len);
        if press.mods.alt && matches!(press.key, Key::Up | Key::Down) {
            let by = if press.key == Key::Up { -1 } else { 1 };
            if let Some(Entry::Item(at)) = self.queue.highlight
                && let Some(to) = services.queue_move(at, by)
            {
                self.queue.highlight = Some(Entry::Item(to));
            }
            return true;
        }
        if press.key == Key::Delete {
            if let Some(Entry::Item(at)) = self.queue.highlight {
                services.queue_remove(at);
            }
            return true;
        }
        match press.key {
            Key::Down | Key::Up => {
                let step = if press.key == Key::Down { 1 } else { -1 };
                let all = entries(len);
                let here = self
                    .queue
                    .highlight
                    .and_then(|entry| all.iter().position(|candidate| *candidate == entry));
                self.queue.highlight = crate::widgets::popup::step(here, step, all.len()).map(|at| all[at]);
                true
            }
            Key::Enter => {
                self.queue_enter(services);
                true
            }
            _ => false,
        }
    }

    /// Enter on the highlighted entry: flip a toggle, play an entry, or open the save dialog.
    pub(super) fn queue_enter(&mut self, services: &mut Services) {
        match self.queue.highlight {
            Some(Entry::Repeat) => services.cycle_repeat(),
            Some(Entry::Shuffle) => services.toggle_shuffle(),
            Some(Entry::Item(at)) => {
                self.close_queue();
                services.queue_jump(at);
            }
            Some(Entry::Save) => {
                self.close_queue();
                self.save_queue(services);
            }
            None => {}
        }
    }
}

impl State {
    /// The queue button (and Q, from the player's keys): toggle the panel.
    pub(crate) fn player_toggle_queue(&mut self, from_keyboard: bool) {
        if let Some((player, services)) = self.player_and_services() {
            player.toggle_queue(services, from_keyboard);
        }
    }

    /// A queued entry's press: play it, closing the panel.
    pub(crate) fn player_queue_jump(&mut self, at: usize) {
        if let Some((player, services)) = self.player_and_services() {
            player.close_queue();
            services.queue_jump(at);
        }
    }

    /// A queued entry's move/remove buttons, and the panel's toggles.
    pub(crate) fn player_queue_move(&mut self, at: usize, by: isize) {
        if let Some((player, services)) = self.player_and_services()
            && let Some(to) = services.queue_move(at, by)
            && player.queue.highlight == Some(Entry::Item(at))
        {
            player.queue.highlight = Some(Entry::Item(to));
        }
    }

    pub(crate) fn player_queue_remove(&mut self, at: usize) {
        if let Some((player, services)) = self.player_and_services() {
            services.queue_remove(at);
            let len = services.playback.queued().len();
            player.queue.highlight = clamp_highlight(player.queue.highlight, len);
        }
    }

    pub(crate) fn player_queue_repeat(&mut self) {
        self.services_mut().cycle_repeat();
    }

    pub(crate) fn player_queue_shuffle(&mut self) {
        self.services_mut().toggle_shuffle();
    }

    /// *Save as playlist.*: close the panel and open its dialog.
    pub(crate) fn player_queue_save(&mut self) {
        if let Some((player, services)) = self.player_and_services() {
            player.close_queue();
            player.save_queue(services);
        }
    }

    /// The save dialog's field, for its on_edit handler.
    pub(crate) fn player_save_queue_edit_mut(&mut self) -> &mut rune::TextEdit {
        let player = self.player_page_mut().expect("the save dialog is drawn by the player");
        &mut player.queue.saving.as_mut().expect("the save dialog is open").edit
    }

    /// Starts the save dialog's request (its *Save* button, or Enter through the overlay key).
    pub(crate) fn player_save_queue_start(&mut self) {
        let wake = self.wake();
        if let Some((player, services)) = self.player_and_services() {
            let client = services.session.client.clone();
            if let Some(dialog) = player.queue.saving.as_mut() {
                dialog.start(&wake, client);
            }
        }
    }

    /// Closes the save dialog (its Cancel button, and the kit dialog's on_close): refused
    /// while the create request is out, as the button is.
    pub(crate) fn player_close_save_queue(&mut self) {
        if let Some(player) = self.player_page_mut()
            && !player.queue.saving.as_ref().is_some_and(|d| d.busy())
        {
            player.queue.saving = None;
        }
    }
}

/// The panel itself, hanging from the queue button (the caller draws it anchored there while
/// open): the heading with its toggles, the playing item, the numbered queue, and *Save as
/// playlist.* under them. Clicks go through `State` helpers; the keyboard's through
/// [`PlayerPage::queue_press`].
pub(super) fn panel_view(page: &PlayerPage, services: &Services, scale: f32) -> El {
    let tokens = &Tokens::DARK;
    let playing = services
        .playback
        .now_playing()
        .map(|state| crate::playback::title(&state.item));
    let queued: Vec<String> = services.playback.queued().map(crate::playback::title).collect();
    let (repeat, shuffled) = services.playback.modes();
    let highlight = page.queue.highlight;
    let mut content = col().key("queue-panel-col").w(QUEUE_W).gap(0.0);
    // The heading: *Queue* with the repeat and shuffle toggles at its right end.
    let (repeat_icon, repeat_tip, repeat_on) = match repeat {
        jellyfin::RepeatMode::RepeatNone => (GLYPH_REPEAT, tr!("shell-queue-repeat-off"), false),
        jellyfin::RepeatMode::RepeatAll => (GLYPH_REPEAT, tr!("shell-queue-repeat-all"), true),
        jellyfin::RepeatMode::RepeatOne => (GLYPH_REPEAT_ONE, tr!("shell-queue-repeat-one"), true),
    };
    let mut heading = row()
        .key("queue-heading")
        .w_full()
        .h(HEADING_H)
        .center_y()
        .child(
            text(tr!("shell-queue"))
                .key("queue-heading-label")
                .font(text_style::style("xs", scale))
                .color(tokens.ink_muted),
        )
        .child(el().grow(1.0));
    heading = heading.child(
        toggle_button(
            repeat_icon,
            &repeat_tip,
            repeat_on,
            highlight == Some(Entry::Repeat),
            tokens,
            scale,
        )
        .on_press(|s: &mut State| s.player_queue_repeat()),
    );
    let shuffle_tip = if shuffled {
        tr!("shell-queue-shuffle-on")
    } else {
        tr!("shell-queue-shuffle-off")
    };
    heading = heading.child(
        toggle_button(
            GLYPH_SHUFFLE,
            &shuffle_tip,
            shuffled,
            highlight == Some(Entry::Shuffle),
            tokens,
            scale,
        )
        .on_press(|s: &mut State| s.player_queue_shuffle()),
    );
    content = content.child(heading);
    if let Some(name) = &playing {
        content = content.child(playing_row(
            tr!("shell-queue-playing", name = name.as_str()),
            tokens,
            scale,
        ));
    }
    let last = queued.len().saturating_sub(1);
    for (at, name) in queued.iter().enumerate() {
        let highlighted = highlight == Some(Entry::Item(at));
        content = content.child(queued_row(at, name, at > 0, at < last, highlighted, tokens, scale));
    }
    if queued.is_empty() {
        content = content.child(
            text(tr!("player-queue-empty"))
                .key("queue-empty")
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted)
                .px(10.),
        );
    } else {
        let colours = prompt::Quiet {
            ink: over_video::FOREGROUND,
            outline: over_video::QUIET_OUTLINE,
            hover: over_video::ROUND_HOVER,
        };
        let save_label = tr!("player-queue-save");
        let save_w = crate::widgets::pill::text_width(&save_label, text_style::BASE * scale) + 40.;
        let mut save = prompt::quiet(&save_label, colours, scale).on_press(|s: &mut State| s.player_queue_save());
        if highlight == Some(Entry::Save) {
            save = save.child(
                focus::ring_el(save_w, prompt::HEIGHT, prompt::HEIGHT / 2., Place::Outside, tokens)
                    .absolute(-focus::GAP, -focus::GAP),
            );
        }
        content = content.child(el().key("queue-save-wrap").pt(surface::GAP_ITEM).child(save));
    }
    el().key("queue-list-scroll")
        .w_full()
        .max_h(QUEUE_MAX_H)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(content)
}

/// A heading toggle: lit while on, ringed while the keyboard is on it.
fn toggle_button(icon: &str, tip: &str, on: bool, ringed: bool, tokens: &Tokens, scale: f32) -> El {
    let mut button = row()
        .key("queue-toggle")
        .size(HEADING_H, HEADING_H)
        .radius(HEADING_H / 2.)
        .center()
        .role("button")
        .label(tip.to_owned());
    if on {
        button =
            button
                .fill(over_video::BRAND)
                .child(round_button::glyph(icon, 20., over_video::BRAND_FOREGROUND, true));
    } else {
        button = button.hover(over_video::ROUND_HOVER).child(round_button::glyph(
            icon,
            20.,
            over_video::MUTED_FOREGROUND,
            true,
        ));
    }
    let _ = tokens;
    let _ = scale;
    if ringed {
        button = button.child(
            focus::ring_el(HEADING_H, HEADING_H, HEADING_H / 2., Place::Outside, &Tokens::DARK)
                .absolute(-focus::GAP, -focus::GAP),
        );
    }
    button
}

/// The playing item's row: marked, not a button.
fn playing_row(name: String, tokens: &Tokens, scale: f32) -> El {
    row()
        .key("queue-playing")
        .role("menuitem")
        .label(name.clone())
        .w_full()
        .h(ROW_H)
        .px(10.)
        .gap(10.)
        .center_y()
        .child(round_button::glyph(GLYPH_PLAY, 16., tokens.brand, true))
        .child(
            text(name)
                .key("queue-playing-name")
                .grow(1.0)
                .shrink()
                .truncate()
                .font(text_style::style("sm", scale))
                .color(tokens.ink),
        )
}

/// A queued entry: its number, name, and the move/remove buttons at its right end.
fn queued_row(
    at: usize,
    name: &str,
    can_up: bool,
    can_down: bool,
    highlighted: bool,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let mut body = row()
        .key("queue-row-content")
        .w_full()
        .h(ROW_H)
        .px(10.)
        .gap(10.)
        .center_y()
        .child(
            text(format!("{}", at + 1))
                .key("queue-row-number")
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted),
        )
        .child(
            text(name.to_owned())
                .key("queue-row-name")
                .grow(1.0)
                .shrink()
                .truncate()
                .font(text_style::style("sm", scale))
                .color(tokens.ink),
        );
    if can_up {
        body = body.child(handle_button(GLYPH_UP, &tr!("widget-move-up"), move |s: &mut State| {
            s.player_queue_move(at, -1)
        }));
    }
    if can_down {
        body = body.child(handle_button(
            GLYPH_DOWN,
            &tr!("widget-move-down"),
            move |s: &mut State| s.player_queue_move(at, 1),
        ));
    }
    body = body.child(handle_button(
        GLYPH_REMOVE,
        &tr!("shell-queue-remove"),
        move |s: &mut State| s.player_queue_remove(at),
    ));
    let mut row = el()
        .key("queue-row")
        .role("menuitem")
        .label(name.to_owned())
        .w_full()
        .radius(10.)
        .child(body)
        .on_press(move |s: &mut State| s.player_queue_jump(at));
    if highlighted {
        row = row
            .fill(over_video::ROW_HOVER)
            .child(focus::ring_el(QUEUE_W, ROW_H, 10., Place::Inside, tokens).absolute(0., 0.));
    }
    row
}

fn handle_button(icon: &str, tip: &str, on_press: impl Fn(&mut State) + Send + Sync + 'static) -> El {
    round_button::icon_button(
        icon,
        tip,
        28.,
        17.,
        None,
        false,
        true,
        Some(round_button::Colours {
            circle: over_video::ROUND_HOVER,
            ink: over_video::MUTED_FOREGROUND,
            ink_hover: over_video::FOREGROUND,
            on: over_video::BRAND,
        }),
        &Tokens::DARK,
        1.,
    )
    .on_press(on_press)
}

/// The player's "Save queue as playlist" dialog: a name to start with the show's or item's, and
/// Enter (or *Save*) makes a playlist of what's playing and what's queued. (The egui version
/// lived in `views/dialogs.rs`; it comes here with the panel that opens it, as that dialog has
/// no other caller yet.)
pub(super) struct SaveQueue {
    /// The items to put in it, in order.
    ids: Vec<String>,
    edit: rune::TextEdit,
    busy: bool,
    /// The create request while it runs, with the name it was made under.
    saving: Option<Task<(String, jellyfin::Result<String>)>>,
}

impl SaveQueue {
    /// Opens the dialog for `ids`, with `name` typed in already.
    pub(super) fn new(ids: Vec<String>, name: String) -> Self {
        let mut edit = rune::TextEdit::new(name);
        edit.focused = true;
        Self {
            ids,
            edit,
            busy: false,
            saving: None,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.busy
    }

    fn start(&mut self, wake: &crate::task::Wake, client: jellyfin::Client) {
        let name = self.edit.text.trim().to_owned();
        if self.busy || name.is_empty() {
            return;
        }
        self.busy = true;
        let ids = self.ids.clone();
        self.saving = Some(Task::spawn(wake, async move {
            let result = client.create_playlist(&name, &ids).await;
            (name, result)
        }));
    }

    /// Enter saves (through the player's overlay key); the field never sees it.
    pub(super) fn on_key(&mut self, press: &Press, wake: &crate::task::Wake, client: jellyfin::Client) -> bool {
        if press.key == Key::Enter && !self.busy && !self.edit.text.trim().is_empty() {
            self.start(wake, client);
            true
        } else {
            false
        }
    }

    /// Polls the create request. Returns whether the dialog stays open.
    pub(super) fn poll(&mut self, services: &mut Services) -> bool {
        if let Some((name, result)) = self.saving.as_mut().and_then(Task::poll) {
            self.saving = None;
            self.busy = false;
            match result {
                Ok(_) => {
                    services.toast(crate::toasts::Toast::success(tr!(
                        "dialog-created",
                        name = name.as_str()
                    )));
                    // Playlist pages and libraries show the new one.
                    services.user_data += 1;
                    return false;
                }
                Err(err) => {
                    let message = services.handle_error(&err);
                    services.toast(crate::toasts::Toast::error(message));
                }
            }
        }
        true
    }

    /// Mounts the dialog into the kit layer (see `widgets::dialog::mount_dialog`): Esc, a
    /// click outside and the close button reach player_close_save_queue through on_close
    /// (refused while saving, as Cancel is).
    pub(super) fn mount(&self, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let subtitle = tr!("dialog-save-queue-count", count = self.ids.len());
        let state = if self.busy {
            ButtonState::Loading
        } else if self.edit.text.trim().is_empty() {
            ButtonState::Disabled
        } else {
            ButtonState::Ready
        };
        let contents = col()
            .key("save-queue-content")
            .w_full()
            .gap(surface::GAP_FIELD)
            .child(field::label(&tr!("dialog-name"), &tokens, scale))
            .child(field::single_line(
                "save-queue-name",
                &tr!("dialog-name"),
                &self.edit,
                |st: &mut State| st.player_save_queue_edit_mut(),
                "",
                crate::keyboard::Kind::Name,
                &tokens,
                scale,
                None,
                None,
                |st: &mut State, _tx: &mut Tx| st.player_save_queue_start(),
            ));
        let footer = dialog::buttons(vec![
            dialog::main_button(&tr!("dialog-save"), state, &tokens, scale)
                .on_press(|st: &mut State| st.player_save_queue_start()),
            dialog::cancel_button(self.busy, &tokens, scale).on_press(|st: &mut State| st.player_close_save_queue()),
        ]);
        dialog::mount_dialog(
            s,
            cx,
            "save-queue",
            tr!("dialog-save-queue"),
            Some(subtitle),
            self.busy,
            400.,
            false,
            contents,
            Some(footer),
            |st: &mut State| st.player_close_save_queue(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, clamp_highlight, entries};

    #[test]
    fn entries_walk_toggles_then_items_then_save() {
        assert_eq!(entries(0), vec![Entry::Repeat, Entry::Shuffle]);
        assert_eq!(
            entries(2),
            vec![
                Entry::Repeat,
                Entry::Shuffle,
                Entry::Item(0),
                Entry::Item(1),
                Entry::Save
            ]
        );
    }

    #[test]
    fn a_highlight_past_the_end_of_a_shrunk_queue_clamps() {
        assert_eq!(clamp_highlight(Some(Entry::Item(5)), 3), Some(Entry::Item(2)));
        assert_eq!(clamp_highlight(Some(Entry::Item(1)), 0), Some(Entry::Repeat));
        assert_eq!(clamp_highlight(Some(Entry::Save), 3), Some(Entry::Save));
        assert_eq!(clamp_highlight(None, 3), None);
        assert_eq!(clamp_highlight(Some(Entry::Shuffle), 0), Some(Entry::Shuffle));
    }
}
