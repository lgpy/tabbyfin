//! The optional LAPSE subtitle sync dialog, shared by the player and item page.

use std::time::Duration;

use egui::{Key, Modifiers, Ui};
use egui_material_icons::icons::{ICON_CHECK_CIRCLE, ICON_SUBTITLES};
use jellyfin::models::{BaseItemDto, ItemField, MediaSourceInfo};
use jellyfin::{Client, Error, SubtitleOption, SyncOutcome};

use crate::i18n::tr;
use crate::task::Task;
use crate::theme;
use crate::tracks;
use crate::views::PageCx;
use crate::widgets::button::State;
use crate::widgets::list_row::{Leading, ListRow};
use crate::widgets::text::Load;
use crate::widgets::{dialog, label, surface};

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
    id: egui::Id,
    item_id: String,
    item_name: String,
    preferred_path: Option<String>,
    subtitles: Load<Vec<SubtitleOption>>,
    selected: Option<usize>,
    listing: Option<Task<jellyfin::Result<Vec<SubtitleOption>>>>,
    syncing: Option<Task<jellyfin::Result<Outcome>>>,
    message: Option<String>,
    scroll_to_selection: bool,
    /// The plugin answered 404: show the setup explanation and guide link.
    plugin_missing: bool,
}

impl SubtitleSync {
    pub fn new(cx: &PageCx, item: &BaseItemDto, preferred_path: Option<String>) -> Self {
        let mut dialog = Self {
            id: egui::Id::unique("subtitle_sync"),
            item_id: item.id.clone(),
            item_name: item.name.clone(),
            preferred_path,
            subtitles: Load::Loading,
            selected: None,
            listing: None,
            syncing: None,
            message: None,
            scroll_to_selection: false,
            plugin_missing: false,
        };
        dialog.fetch(cx);
        dialog
    }

    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    pub fn show(&mut self, cx: &mut PageCx) -> Finished {
        self.poll_listing(cx);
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
                Err(err) => cx.services.handle_error(&err),
            };
            self.message = Some(message);
        }
        if refresh_list {
            self.preferred_path = self.selected_path();
            self.selected = None;
            self.fetch(cx);
        }

        let busy = self.syncing.is_some();
        let mut submit = false;
        let title = self.item_name.clone();
        let modal = dialog::show(
            cx.ctx,
            self.id,
            WIDTH,
            &tr!("subtitle-sync-title"),
            Some(&title),
            |ui| {
                match &self.subtitles {
                    Load::Loading => surface::waiting(ui, &tr!("subtitle-sync-loading")),
                    Load::Failed(message) => {
                        ui.label(label::muted(ui, message));
                        if self.plugin_missing {
                            ui.add_space(surface::GAP_FIELD);
                            ui.hyperlink_to(tr!("subtitle-sync-setup-guide"), LAPSE_GUIDE);
                        }
                    }
                    Load::Loaded(subtitles) if subtitles.is_empty() => {
                        ui.label(label::muted(ui, tr!("subtitle-sync-none")));
                    }
                    Load::Loaded(_) => self.list(ui, busy),
                }
                if busy {
                    ui.add_space(surface::GAP_FIELD);
                    surface::waiting(ui, &tr!("subtitle-sync-working"));
                }
                if let Some(message) = &self.message {
                    ui.add_space(surface::GAP_FIELD);
                    ui.label(label::muted(ui, message));
                }
                let ready = !busy && self.selected.is_some();
                if ready {
                    submit = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
                }
                dialog::buttons(ui, |ui| {
                    if matches!(self.subtitles, Load::Loaded(ref subtitles) if !subtitles.is_empty()) {
                        let state = if ready { State::Ready } else { State::Disabled };
                        submit |= dialog::main(ui, &tr!("subtitle-sync-submit"), state).clicked();
                    }
                    // Esc and the backdrop are refused while the run is out as well: the plugin
                    // doesn't stop its engine when the request goes away.
                    dialog::cancel_unless(ui, busy);
                });
            },
        );
        if !dialog::keep_open(&modal, busy) {
            return Finished::Closed;
        }
        if submit
            && !busy
            && let Load::Loaded(subtitles) = &self.subtitles
            && let Some(path) = self.selected.and_then(|i| subtitles[i].path.clone())
        {
            self.message = None;
            let client = cx.services.session.client.clone();
            let item_id = self.item_id.clone();
            self.syncing = Some(Task::spawn(cx.ctx, async move { sync(&client, &item_id, &path).await }));
        }
        Finished::Open
    }

    /// Asks the plugin for the item's subtitles now; the row chosen before (by path) is picked
    /// again when the list is back.
    fn fetch(&mut self, cx: &PageCx) {
        let client = cx.services.session.client.clone();
        let item_id = self.item_id.clone();
        self.subtitles = Load::Loading;
        self.plugin_missing = false;
        self.listing = Some(Task::spawn(
            cx.ctx,
            async move { client.lapse_subtitles(&item_id).await },
        ));
    }

    fn poll_listing(&mut self, cx: &mut PageCx) {
        if let Some(result) = self.listing.as_mut().and_then(Task::poll) {
            self.listing = None;
            self.subtitles = match result {
                Ok(subtitles) => {
                    let preferred = self.preferred_path.take();
                    self.selected = preferred
                        .and_then(|path| {
                            subtitles.iter().position(|subtitle| {
                                eligible(subtitle) && subtitle.path.as_deref() == Some(path.as_str())
                            })
                        })
                        .or_else(|| subtitles.iter().position(eligible));
                    self.scroll_to_selection = self.selected.is_some();
                    Load::Loaded(subtitles)
                }
                Err(Error::NotFound) => {
                    self.plugin_missing = true;
                    Load::Failed(tr!("subtitle-sync-unavailable"))
                }
                Err(Error::Forbidden) => Load::Failed(tr!("subtitle-sync-forbidden")),
                Err(err) => Load::Failed(cx.services.handle_error(&err)),
            };
        }
    }

    fn selected_path(&self) -> Option<String> {
        let Load::Loaded(subtitles) = &self.subtitles else {
            return None;
        };
        self.selected
            .and_then(|index| subtitles.get(index))
            .and_then(|subtitle| subtitle.path.clone())
    }

    fn list(&mut self, ui: &mut Ui, busy: bool) {
        let Load::Loaded(subtitles) = &self.subtitles else {
            return;
        };
        if !busy && let Some(selected) = self.selected {
            let step = ui.input_mut(|input| {
                i32::from(input.consume_key(Modifiers::NONE, Key::ArrowDown))
                    - i32::from(input.consume_key(Modifiers::NONE, Key::ArrowUp))
            });
            if step != 0 {
                let len = subtitles.len() as i32;
                self.selected = (1..=len)
                    .map(|distance| (selected as i32 + step * distance).rem_euclid(len) as usize)
                    .find(|&index| eligible(&subtitles[index]));
                self.scroll_to_selection = true;
            }
        }
        egui::ScrollArea::vertical().max_height(LIST_MAX_H).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            for (i, subtitle) in subtitles.iter().enumerate() {
                let selected = self.selected == Some(i);
                let enabled = !busy && eligible(subtitle);
                let tokens = theme::tokens_of(ui);
                let leading = if selected {
                    Leading::Icon(ICON_CHECK_CIRCLE, tokens.brand)
                } else {
                    Leading::Icon(ICON_SUBTITLES, tokens.ink_muted)
                };
                let number = i + 1;
                let name = subtitle
                    .display_name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty() && !name.contains(['/', '\\']))
                    .map(str::to_owned)
                    .unwrap_or_else(|| tr!("subtitle-sync-track", number = number));
                let detail = if !eligible(subtitle) {
                    Some(tr!("subtitle-sync-unsupported"))
                } else if subtitle.synced == Some(true) {
                    Some(tr!("subtitle-sync-unchanged"))
                } else {
                    subtitle
                        .format
                        .as_deref()
                        .filter(|format| !format.contains(['/', '\\']))
                        .map(str::to_uppercase)
                };
                let row = ui
                    .add_enabled_ui(enabled, |ui| {
                        ListRow::new(&name)
                            .sunk()
                            .leading(leading)
                            .detail(detail.as_deref())
                            .highlighted(selected)
                            .ringed(selected)
                            .show(ui)
                            .row
                    })
                    .inner;
                if selected && std::mem::take(&mut self.scroll_to_selection) {
                    row.scroll_to_me(Some(egui::Align::Center));
                }
                if row.clicked() {
                    self.selected = Some(i);
                    self.message = None;
                }
            }
        });
    }
}

fn eligible(subtitle: &SubtitleOption) -> bool {
    subtitle.supported != Some(false) && subtitle.path.as_deref().is_some_and(|path| !path.trim().is_empty())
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
