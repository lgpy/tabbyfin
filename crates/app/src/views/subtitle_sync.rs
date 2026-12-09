//! The optional LAPSE subtitle sync dialog, shared by the player and item page.
//!
//! In Rune the dialog is state plus a mount into the kit layer, like `views/dialogs.rs`'s
//! authorise dialog: the owner calls [`SubtitleSync::poll`] each frame for the outcome and
//! [`SubtitleSync::mount`] from its view, and routes keys to [`SubtitleSync::on_key`] while
//! it is up (Up/Down walk the eligible tracks, Enter syncs the selected one; Esc is the kit
//! dialog's dismissal through on_close, refused while a sync is running). Presses on rows,
//! the submit button, Cancel and the kit modal's dismissal set shared flags the next poll
//! carries out, a frame later than the egui version's same-frame handling.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use jellyfin::models::{BaseItemDto, ItemField, MediaSourceInfo};
use jellyfin::{Client, Error, SubtitleOption, SyncOutcome};
use rune::{Cx, El, Key, ScrollSpec, Tx, col, el};

use crate::app::State;
use crate::i18n::tr;
use crate::keys::Press;
use crate::services::Services;
use crate::task::{Task, Wake};
use crate::theme;
use crate::tracks;
use crate::widgets::button::State as ButtonState;
use crate::widgets::dialog;
use crate::widgets::label;
use crate::widgets::list_row::{Leading, ListRow};
use crate::widgets::surface;
use crate::widgets::text::Load;

const WIDTH: f32 = 520.;
const LIST_MAX_H: f32 = 320.;
pub(crate) const LAPSE_GUIDE: &str = "https://github.com/Schwponaco-org/lapse-jellyfin-plugin#install";
/// How many times the refreshed streams are asked for before the corrected track is declared
/// missing: the server's refresh runs in the background.
const POLL_TIMES: usize = 15;
/// How long between those checks. Tests can't wait out the server's real refresh.
#[cfg(not(test))]
const POLL_DELAY: Duration = Duration::from_secs(1);
#[cfg(test)]
const POLL_DELAY: Duration = Duration::from_millis(1);

/// The subtitles glyph and the selected tick glyph (Material Symbols).
const ICON_SUBTITLES: &str = "\u{e048}";
const ICON_CHECK_CIRCLE: &str = "\u{f0be}";

pub enum Finished {
    Open,
    Closed,
    Synced {
        sources: Vec<MediaSourceInfo>,
        output_path: String,
    },
    Unchanged,
}

enum Outcome {
    Synced {
        sources: Vec<MediaSourceInfo>,
        output_path: String,
    },
    Unchanged,
    Review,
    NotChanged,
    NoVerdict,
    Failed,
    EngineMissing,
    MissingTrack,
}

pub struct SubtitleSync {
    item_id: String,
    item_name: String,
    preferred_path: Option<String>,
    subtitles: Load<Vec<SubtitleOption>>,
    /// The row chosen, shared with the rows' press handlers.
    selected: Rc<Cell<Option<usize>>>,
    listing: Option<Task<jellyfin::Result<Vec<SubtitleOption>>>>,
    syncing: Option<Task<jellyfin::Result<Outcome>>>,
    message: Option<String>,
    /// A row was pressed (clearing any message from the last run).
    picked: Rc<Cell<bool>>,
    /// The submit button was pressed.
    submit: Rc<Cell<bool>>,
    /// Cancel or the kit dialog's dismissal asked to close (refused while a sync runs).
    closed: Rc<Cell<bool>>,
    /// Whether a sync is running, shared with the rows and the close handlers.
    busy: Rc<Cell<bool>>,
    /// The wake the dialog's tasks spawn through.
    wake: Wake,
    /// The plugin answered 404: show the setup explanation and guide link.
    plugin_missing: bool,
}

impl SubtitleSync {
    pub fn new(services: &Services, wake: &Wake, item: &BaseItemDto, preferred_path: Option<String>) -> Self {
        let mut dialog = Self {
            item_id: item.id.clone(),
            item_name: item.name.clone(),
            preferred_path,
            subtitles: Load::Loading,
            selected: Rc::new(Cell::new(None)),
            listing: None,
            syncing: None,
            message: None,
            picked: Rc::new(Cell::new(false)),
            submit: Rc::new(Cell::new(false)),
            closed: Rc::new(Cell::new(false)),
            busy: Rc::new(Cell::new(false)),
            wake: wake.clone(),
            plugin_missing: false,
        };
        dialog.fetch(&services.session.client);
        dialog
    }

    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    /// Whether a sync is running: the dialog's rows and close are busy then.
    pub fn busy(&self) -> bool {
        self.syncing.is_some()
    }

    /// A key while the dialog is up: Up/Down walk the eligible tracks, Enter syncs the
    /// selected one. Esc never reaches here: it is the kit dialog's dismissal (see mount).
    /// Returns whether the key was used.
    pub fn on_key(&mut self, press: &Press, services: &mut Services) -> bool {
        let busy = self.busy();
        match press.key {
            Key::Down if !busy => self.step_selection(1),
            Key::Up if !busy => self.step_selection(-1),
            Key::Enter if !busy && self.selected_path().is_some() => {
                self.submit.set(true);
                let _ = services;
                true
            }
            _ => false,
        }
    }

    /// Up/Down: the selection moves to the next eligible track in `step`'s direction,
    /// wrapping round. Returns whether there was a track to move to.
    fn step_selection(&self, step: i32) -> bool {
        let Load::Loaded(subtitles) = &self.subtitles else {
            return false;
        };
        let Some(selected) = self.selected.get() else {
            return false;
        };
        match next_eligible(subtitles, selected, step) {
            Some(index) => {
                self.selected.set(Some(index));
                true
            }
            None => false,
        }
    }

    /// Polls the dialog's listing and sync tasks, and the flags its rows and buttons set:
    /// the outcome for the owner this frame.
    pub fn poll(&mut self, services: &mut Services) -> Finished {
        self.poll_listing(services);
        let mut refresh_list = false;
        if let Some(result) = self.syncing.as_mut().and_then(Task::poll) {
            self.syncing = None;
            let message = match result {
                Ok(Outcome::Synced { sources, output_path }) => return Finished::Synced { sources, output_path },
                Ok(Outcome::Unchanged) => return Finished::Unchanged,
                Ok(Outcome::Review) => tr!("subtitle-sync-review"),
                Ok(Outcome::NotChanged) => tr!("subtitle-sync-not-changed"),
                Ok(Outcome::NoVerdict) => tr!("subtitle-sync-no-verdict"),
                Ok(Outcome::Failed) => tr!("subtitle-sync-failed"),
                Ok(Outcome::EngineMissing) => tr!("subtitle-sync-engine-missing"),
                Ok(Outcome::MissingTrack) => {
                    // The refreshed streams don't carry the corrected track yet. Ask the plugin
                    // again rather than leave the old list up, which invites another run.
                    refresh_list = true;
                    tr!("subtitle-sync-missing-track")
                }
                Err(Error::Forbidden) => tr!("subtitle-sync-forbidden"),
                Err(err) => services.handle_error(&err),
            };
            self.message = Some(message);
        }
        if refresh_list {
            self.preferred_path = self.selected_path();
            self.selected.set(None);
            let client = services.session.client.clone();
            self.fetch(&client);
        }
        self.busy.set(self.syncing.is_some());

        if self.picked.take() {
            self.message = None;
        }
        if self.submit.take() && !self.busy() {
            self.start_sync(services);
        }
        if self.closed.take() && !self.busy() {
            return Finished::Closed;
        }
        Finished::Open
    }

    /// Starts a sync of the selected track, unless one is running or none is selected.
    fn start_sync(&mut self, services: &Services) {
        if self.syncing.is_some() {
            return;
        }
        let Load::Loaded(subtitles) = &self.subtitles else {
            return;
        };
        let Some(path) = self
            .selected
            .get()
            .and_then(|index| subtitles.get(index))
            .and_then(|subtitle| subtitle.path.clone())
        else {
            return;
        };
        self.message = None;
        let client = services.session.client.clone();
        let item_id = self.item_id.clone();
        self.syncing = Some(Task::spawn(
            &self.wake,
            async move { sync(&client, &item_id, &path).await },
        ));
        self.busy.set(true);
    }

    /// Asks the plugin for the item's subtitles now; the row chosen before (by path) is picked
    /// again when the list is back.
    fn fetch(&mut self, client: &Client) {
        let client = client.clone();
        let item_id = self.item_id.clone();
        self.subtitles = Load::Loading;
        self.plugin_missing = false;
        self.listing = Some(Task::spawn(&self.wake, async move {
            client.lapse_subtitles(&item_id).await
        }));
    }

    fn poll_listing(&mut self, services: &mut Services) {
        if let Some(result) = self.listing.as_mut().and_then(Task::poll) {
            self.listing = None;
            self.subtitles = match result {
                Ok(subtitles) => {
                    let preferred = self.preferred_path.take();
                    let chosen = preferred
                        .and_then(|path| {
                            subtitles.iter().position(|subtitle| {
                                eligible(subtitle) && subtitle.path.as_deref() == Some(path.as_str())
                            })
                        })
                        .or_else(|| subtitles.iter().position(eligible));
                    self.selected.set(chosen);
                    Load::Loaded(subtitles)
                }
                Err(Error::NotFound) => {
                    self.plugin_missing = true;
                    Load::Failed(tr!("subtitle-sync-unavailable"))
                }
                Err(Error::Forbidden) => Load::Failed(tr!("subtitle-sync-forbidden")),
                Err(err) => Load::Failed(services.handle_error(&err)),
            };
        }
    }

    fn selected_path(&self) -> Option<String> {
        let Load::Loaded(subtitles) = &self.subtitles else {
            return None;
        };
        self.selected
            .get()
            .and_then(|index| subtitles.get(index))
            .and_then(|subtitle| subtitle.path.clone())
    }

    /// Mounts the dialog into the kit layer (see `widgets::dialog::mount_dialog`): Esc, a
    /// click outside and the close button set `closed` through on_close (refused while a
    /// sync runs, as Cancel is). The track list keeps its own scroll (max LIST_MAX_H).
    pub fn mount(&self, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let busy = self.busy();
        self.busy.set(busy);
        let closed = self.closed.clone();
        let busy_flag = self.busy.clone();
        let on_close = move |_st: &mut State| {
            if !busy_flag.get() {
                closed.set(true);
            }
        };

        let mut contents = col().key("subtitle-sync-contents").w_full().gap(0.0);
        match &self.subtitles {
            Load::Loading => {
                contents = contents.child(surface::waiting(&tr!("subtitle-sync-loading"), &tokens, scale));
            }
            Load::Failed(message) => {
                contents = contents.child(label::muted(message.clone(), &tokens, scale));
                if self.plugin_missing {
                    let guide = tr!("subtitle-sync-setup-guide");
                    contents = contents
                        .child(el().key("subtitle-sync-guide-gap").h(surface::GAP_FIELD))
                        .child(crate::widgets::button::link(&guide, "sm", &tokens, scale).on_press_tx(
                            |_st: &mut State, tx: &mut Tx| {
                                let _ = tx.open_url(LAPSE_GUIDE);
                            },
                        ));
                }
            }
            Load::Loaded(subtitles) if subtitles.is_empty() => {
                contents = contents.child(label::muted(tr!("subtitle-sync-none"), &tokens, scale));
            }
            Load::Loaded(subtitles) => {
                contents = contents.child(self.list(subtitles, busy, &tokens, scale, s, cx));
            }
        }
        if busy {
            contents = contents
                .child(el().key("subtitle-sync-busy-gap").h(surface::GAP_FIELD))
                .child(surface::waiting(&tr!("subtitle-sync-working"), &tokens, scale));
        }
        if let Some(message) = &self.message {
            contents = contents
                .child(el().key("subtitle-sync-message-gap").h(surface::GAP_FIELD))
                .child(label::muted(message.clone(), &tokens, scale));
        }

        let ready = !busy && self.selected.get().is_some();
        let mut buttons: Vec<El> = Vec::new();
        if matches!(self.subtitles, Load::Loaded(ref subtitles) if !subtitles.is_empty()) {
            let state = if ready {
                ButtonState::Ready
            } else {
                ButtonState::Disabled
            };
            let submit = self.submit.clone();
            buttons.push(
                dialog::main_button(&tr!("subtitle-sync-submit"), state, &tokens, scale)
                    .on_press(move |_st: &mut State| submit.set(true)),
            );
        }
        // Esc and a click outside are refused while the run is out as well: the plugin doesn't
        // stop its engine when the request goes away.
        let close_on_press = self.closed.clone();
        let busy_on_press = self.busy.clone();
        buttons.push(
            dialog::cancel_button(busy, &tokens, scale).on_press(move |_st: &mut State| {
                if !busy_on_press.get() {
                    close_on_press.set(true);
                }
            }),
        );
        dialog::mount_dialog(
            s,
            cx,
            "subtitle-sync",
            tr!("subtitle-sync-title"),
            Some(self.item_name.clone()),
            busy,
            WIDTH,
            false,
            contents,
            Some(dialog::buttons(buttons)),
            on_close,
        );
    }

    /// The item's subtitle tracks, the selected one ticked; ineligible ones dimmed and inert.
    fn list(
        &self,
        subtitles: &[SubtitleOption],
        busy: bool,
        tokens: &theme::Tokens,
        scale: f32,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        let selected = self.selected.get();
        let mut lines = col().key("subtitle-sync-lines").w_full().gap(6.);
        for (index, subtitle) in subtitles.iter().enumerate() {
            let is_selected = selected == Some(index);
            let is_eligible = eligible(subtitle);
            let leading = if is_selected {
                Leading::Icon(ICON_CHECK_CIRCLE, tokens.brand)
            } else {
                Leading::Icon(ICON_SUBTITLES, tokens.ink_muted)
            };
            let number = index + 1;
            let name = track_name(subtitle, number);
            let detail = track_detail(subtitle);
            let picked = self.picked.clone();
            let selected_cell = self.selected.clone();
            let busy_flag = self.busy.clone();
            let row_el = ListRow::new(&name)
                .sunk()
                .leading(leading)
                .detail(detail.as_deref())
                .highlighted(is_selected)
                .ringed(is_selected)
                .build(
                    move |_st: &mut State| {
                        if !busy_flag.get() && is_eligible {
                            selected_cell.set(Some(index));
                            picked.set(true);
                        }
                    },
                    s,
                    cx,
                );
            let _ = (busy, scale);
            lines = lines.child(row_el);
        }
        el().key("subtitle-sync-list")
            .w_full()
            .max_h(LIST_MAX_H)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(lines)
    }
}

/// Whether the plugin may sync this track: it supports it, and it has a path to hand over.
fn eligible(subtitle: &SubtitleOption) -> bool {
    subtitle.supported != Some(false) && subtitle.path.as_deref().is_some_and(|path| !path.trim().is_empty())
}

/// The next eligible track from `selected` in `step`'s direction, wrapping round; `None` when
/// none is eligible (the selected one itself counts, a full turn on).
fn next_eligible(subtitles: &[SubtitleOption], selected: usize, step: i32) -> Option<usize> {
    let len = subtitles.len() as i32;
    if len == 0 {
        return None;
    }
    (1..=len)
        .map(|distance| (selected as i32 + step * distance).rem_euclid(len) as usize)
        .find(|&index| eligible(&subtitles[index]))
}

/// What a track is called: its display name where the server gave a plain one, else its
/// number. A name carrying a path separator is server path data, never shown.
fn track_name(subtitle: &SubtitleOption, number: usize) -> String {
    subtitle
        .display_name
        .as_deref()
        .filter(|name| !name.trim().is_empty() && !name.contains(['/', '\\']))
        .map(str::to_owned)
        .unwrap_or_else(|| tr!("subtitle-sync-track", number = number))
}

/// What a track says about itself: unsupported, already synced, or its format.
fn track_detail(subtitle: &SubtitleOption) -> Option<String> {
    if !eligible(subtitle) {
        Some(tr!("subtitle-sync-unsupported"))
    } else if subtitle.synced == Some(true) {
        Some(tr!("subtitle-sync-unchanged"))
    } else {
        subtitle
            .format
            .as_deref()
            .filter(|format| !format.contains(['/', '\\']))
            .map(str::to_uppercase)
    }
}

async fn sync(client: &Client, item_id: &str, path: &str) -> jellyfin::Result<Outcome> {
    let result = client.lapse_sync(item_id, path).await?;
    // LAPSE reports a missing engine as a failed run. Keep its raw error out of the UI.
    if !result.success
        && result
            .error
            .as_deref()
            .is_some_and(|error| error.ends_with(" is not installed. Install it from the LAPSE dashboard first."))
    {
        return Ok(Outcome::EngineMissing);
    }
    match result.outcome() {
        SyncOutcome::AlreadyInSync => return Ok(Outcome::Unchanged),
        SyncOutcome::Solid => {}
        SyncOutcome::Review => return Ok(Outcome::Review),
        SyncOutcome::Unchanged => return Ok(Outcome::NotChanged),
        SyncOutcome::NoVerdict => return Ok(Outcome::NoVerdict),
        SyncOutcome::Failed => return Ok(Outcome::Failed),
    }
    let Some(output_path) = result.output_path.filter(|output| !output.trim().is_empty()) else {
        return Ok(Outcome::Failed);
    };

    client.lapse_rescan(item_id).await?;
    for _ in 0..POLL_TIMES {
        tokio::time::sleep(POLL_DELAY).await;
        let item = client.item(item_id, &[ItemField::MediaSources]).await?;
        if item
            .media_sources
            .iter()
            .any(|source| tracks::external_subtitle(source, &output_path).is_some())
        {
            return Ok(Outcome::Synced {
                sources: item.media_sources,
                output_path,
            });
        }
    }
    Ok(Outcome::MissingTrack)
}

#[cfg(test)]
mod tests {
    use jellyfin::SubtitleOption;

    use super::{eligible, next_eligible, track_detail, track_name};

    fn option(path: Option<&str>, supported: Option<bool>) -> SubtitleOption {
        SubtitleOption {
            path: path.map(str::to_owned),
            display_name: None,
            language: None,
            format: None,
            needs_conversion: None,
            supported,
            text_based: None,
            is_embedded: None,
            codec: None,
            synced: None,
        }
    }

    #[test]
    fn only_supported_tracks_with_a_path_are_eligible() {
        assert!(eligible(&option(Some("a.srt"), None)));
        assert!(eligible(&option(Some("a.srt"), Some(true))));
        assert!(!eligible(&option(Some("a.srt"), Some(false))));
        assert!(!eligible(&option(None, None)));
        assert!(!eligible(&option(Some("  "), None)));
    }

    #[test]
    fn stepping_wraps_and_skips_ineligible_tracks() {
        let tracks = [
            option(Some("a.srt"), None),
            option(Some("b.srt"), Some(false)),
            option(Some("c.srt"), None),
            option(None, None),
        ];
        assert_eq!(next_eligible(&tracks, 0, 1), Some(2));
        assert_eq!(next_eligible(&tracks, 2, 1), Some(0));
        assert_eq!(next_eligible(&tracks, 0, -1), Some(2));
        assert_eq!(next_eligible(&tracks, 2, -1), Some(0));
        // Nothing eligible at all: no step lands.
        let none = [option(None, None)];
        assert_eq!(next_eligible(&none, 0, 1), None);
        assert_eq!(next_eligible(&[], 0, 1), None);
    }

    #[test]
    fn a_track_names_itself_or_falls_back_to_its_number() {
        let mut named = option(Some("a.srt"), None);
        named.display_name = Some("English".to_owned());
        assert_eq!(track_name(&named, 3), "English");
        // A path-like display name is not shown.
        named.display_name = Some("/media/a.srt".to_owned());
        assert!(!track_name(&named, 3).contains('/'));
        let unnamed = option(Some("a.srt"), None);
        assert!(track_name(&unnamed, 3).contains('3'));
    }

    #[test]
    fn a_track_says_unsupported_synced_or_its_format() {
        assert!(track_detail(&option(Some("a.srt"), Some(false))).is_some_and(|text| !text.is_empty()));
        let mut synced = option(Some("a.srt"), None);
        synced.synced = Some(true);
        synced.format = Some("ass".to_owned());
        // Already synced wins over the format.
        assert_eq!(track_detail(&synced), Some(tr_text_synced()));
        let mut formatted = option(Some("a.srt"), None);
        formatted.format = Some("ass".to_owned());
        assert_eq!(track_detail(&formatted).as_deref(), Some("ASS"));
    }

    fn tr_text_synced() -> String {
        crate::i18n::tr!("subtitle-sync-unchanged")
    }
}
