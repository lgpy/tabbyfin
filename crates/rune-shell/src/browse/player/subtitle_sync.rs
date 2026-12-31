//! The optional LAPSE subtitle sync dialog: pick a subtitle the plugin can sync, run it, and
//! apply the corrected sidecar to what plays.

use std::time::Duration;

use jellyfin::models::{ItemField, MediaSourceInfo, MediaStreamType};
use jellyfin::{Client, Error, SubtitleOption, SyncOutcome};
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, Tx, col, icon, row};
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::services::Services;
use tabbyfin_engine::toast::Toast;
use tabbyfin_engine::tracks;
use tabbyfin_i18n::tr;

use crate::browse::Work;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Dialog, Polled, Ready, dialog_heading, icons, phrase, waiting};

const WIDTH: f32 = 520.;
const LIST_MAX_H: f32 = 320.;
const LAPSE_GUIDE: &str = "https://github.com/Schwponaco-org/lapse-jellyfin-plugin#install";
/// How many times the refreshed streams are asked for before the corrected track is declared
/// missing: the server's refresh runs in the background.
const POLL_TIMES: usize = 15;

#[cfg(not(test))]
const POLL_DELAY: Duration = Duration::from_secs(1);
#[cfg(test)]
const POLL_DELAY: Duration = Duration::from_millis(1);

/// Whether the local player can sync a subtitle here: not casting, not in a SyncPlay group,
/// and not playing a downloaded file.
pub(super) fn subtitle_sync_allowed(services: &Services) -> bool {
    !services.is_casting()
        && !services.in_group()
        && services
            .playback
            .now_playing()
            .is_some_and(|state| !state.stream.from_disk && state.group_item.is_none())
}

/// Opens the sync dialog for the item playing, remembering the external subtitle selected.
pub(super) fn open_sync(state: &mut State) {
    let Some((playthrough, item_id, item_name, path)) = state.browser().and_then(|browser| {
        let services = &browser.services;
        if !subtitle_sync_allowed(services) {
            return None;
        }
        let playing = services.playback.now_playing()?;
        let index = match playing.subtitle {
            tabbyfin_engine::playback::SubtitleChoice::Stream(index) => Some(index),
            tabbyfin_engine::playback::SubtitleChoice::Auto => playing.source.default_subtitle_stream_index,
            tabbyfin_engine::playback::SubtitleChoice::Off => None,
        };
        let path = playing
            .source
            .media_streams
            .iter()
            .find(|stream| {
                Some(stream.index) == index && stream.kind == MediaStreamType::Subtitle && stream.is_external_file()
            })
            .and_then(|stream| stream.path.clone());
        Some((
            playing.playthrough,
            playing.item.id.clone(),
            playing.item.name.clone(),
            path,
        ))
    }) else {
        return;
    };
    state.open_dialog(SubtitleSync::new(item_id, item_name, path, playthrough));
}

enum Subtitles {
    Loading,
    Loaded(Vec<SubtitleOption>),
    Failed(String),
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

/// The *Sync subtitle* dialog while it's open.
pub(super) struct SubtitleSync {
    item_id: String,
    item_name: String,
    preferred_path: Option<String>,
    playthrough: u64,
    subtitles: Subtitles,
    selected: Option<usize>,
    listing: Option<Task<jellyfin::Result<Vec<SubtitleOption>>>>,
    syncing: Option<Task<jellyfin::Result<Outcome>>>,
    message: Option<String>,
    plugin_missing: bool,
    wants_fetch: bool,
    submit_requested: bool,
}

impl SubtitleSync {
    fn new(item_id: String, item_name: String, preferred_path: Option<String>, playthrough: u64) -> Self {
        Self {
            item_id,
            item_name,
            preferred_path,
            playthrough,
            subtitles: Subtitles::Loading,
            selected: None,
            listing: None,
            syncing: None,
            message: None,
            plugin_missing: false,
            wants_fetch: true,
            submit_requested: false,
        }
    }

    fn selected_path(&self) -> Option<String> {
        let Subtitles::Loaded(subtitles) = &self.subtitles else {
            return None;
        };
        self.selected
            .and_then(|index| subtitles.get(index))
            .and_then(|subtitle| subtitle.path.clone())
    }

    fn list(&self, look: Look, subtitles: &[SubtitleOption], busy: bool) -> El {
        let rows = subtitles.iter().enumerate().map(|(index, subtitle)| {
            let selected = self.selected == Some(index);
            let supported = !busy && eligible(subtitle);
            let leading = if selected {
                icon(&icons::CHECK_CIRCLE, 18.).color(look.brand)
            } else {
                icon(&icons::SUBTITLES, 18.).color(look.ink_muted)
            };
            let number = index + 1;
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
            let label = match &detail {
                Some(detail) => format!("{name}, {detail}"),
                None => name.clone(),
            };
            let mut words = col()
                .grow(1.)
                .shrink()
                .child(phrase(look, theme::SM, look.ink, name).truncate());
            if let Some(detail) = detail {
                words = words.child(phrase(look, theme::XS, look.ink_muted, detail).truncate());
            }
            let mut line = row()
                .key(format!("subtitle-sync-{index}"))
                .w_full()
                .min_h(44.)
                .shrink_by(0.)
                .px(12.)
                .py(6.)
                .gap(10.)
                .items_center()
                .radius(theme::RADIUS)
                .hover_fill(look.inset_hover)
                .role("menuitemradio")
                .label(label)
                .checked(selected)
                .focusable(supported)
                .press_on_return()
                .focus_highlight(look.inset_hover)
                .focus_ring(2., -2., look.brand)
                .cursor(if supported { Cursor::Pointer } else { Cursor::Default })
                .opacity(if supported || selected { 1. } else { 0.45 })
                .child(leading)
                .child(words);
            if supported {
                line = line.on_press(move |state: &mut State, _: &mut Tx| {
                    if let Some(dialog) = state.dialog_mut::<SubtitleSync>() {
                        dialog.selected = Some(index);
                        dialog.message = None;
                    }
                });
            }
            line
        });
        col()
            .w_full()
            .max_h(LIST_MAX_H)
            .gap(6.)
            .padding(4.)
            .radius(theme::RADIUS)
            .fill(look.inset)
            .border(1., look.surface_border)
            .scroll(ScrollSpec::default())
            .focus_group()
            .children(rows)
    }
}

impl Dialog for SubtitleSync {
    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let busy = self.syncing.is_some();
        let mut body = col().w_full().gap(12.).child(dialog_heading(
            look,
            tr!("subtitle-sync-title"),
            Some(self.item_name.clone()),
        ));
        let content = match &self.subtitles {
            Subtitles::Loading => waiting(look, tr!("subtitle-sync-loading")),
            Subtitles::Failed(message) => {
                let mut column = col()
                    .w_full()
                    .gap(8.)
                    .child(phrase(look, theme::SM, look.ink_muted, message.clone()));
                if self.plugin_missing {
                    column = column.child(
                        Button::link("subtitle-sync-guide", tr!("subtitle-sync-setup-guide"))
                            .build(look)
                            .href(LAPSE_GUIDE),
                    );
                }
                column
            }
            Subtitles::Loaded(subtitles) if subtitles.is_empty() => {
                phrase(look, theme::SM, look.ink_muted, tr!("subtitle-sync-none"))
            }
            Subtitles::Loaded(subtitles) => self.list(look, subtitles, busy),
        };
        body = body.child(content);
        if busy {
            body = body.child(waiting(look, tr!("subtitle-sync-working")));
        }
        if let Some(message) = &self.message {
            body = body.child(phrase(look, theme::SM, look.ink_muted, message.clone()));
        }
        let ready = !busy && self.selected.is_some();
        let cancel_ready = if busy { Ready::Disabled } else { Ready::Usable };
        let mut buttons = row().w_full().pt(20.).gap(8.).justify_end().child(
            Button::quiet("dialog-cancel", tr!("widget-cancel"))
                .ready(cancel_ready)
                .build(look)
                .on_press(|state: &mut State, _: &mut Tx| {
                    if !state
                        .dialog_mut::<SubtitleSync>()
                        .is_some_and(|dialog| dialog.syncing.is_some())
                    {
                        state.close_dialog();
                    }
                }),
        );
        if matches!(&self.subtitles, Subtitles::Loaded(subtitles) if !subtitles.is_empty()) {
            let main_ready = if busy {
                Ready::Loading
            } else if ready {
                Ready::Usable
            } else {
                Ready::Disabled
            };
            buttons = buttons.child(
                Button::brand("dialog-main", tr!("subtitle-sync-submit"))
                    .ready(main_ready)
                    .build(look)
                    .on_press(|state: &mut State, _: &mut Tx| {
                        if let Some(dialog) = state.dialog_mut::<SubtitleSync>()
                            && dialog.syncing.is_none()
                            && dialog.selected.is_some()
                        {
                            dialog.submit_requested = true;
                        }
                    }),
            );
        }
        body.child(buttons)
            .on_key(|state: &mut State, event: &KeyEvent, tx: &mut Tx| {
                let mods = event.mods;
                if mods.cmd || mods.ctrl || mods.alt || mods.logo {
                    return false;
                }
                let Some(dialog) = state.dialog_mut::<SubtitleSync>() else {
                    return false;
                };
                if dialog.syncing.is_some() {
                    return false;
                }
                let count = match &dialog.subtitles {
                    Subtitles::Loaded(subtitles) => subtitles.len(),
                    _ => 0,
                };
                if count == 0 {
                    return false;
                }
                match event.key {
                    Key::Enter => {
                        if dialog.selected.is_some() {
                            dialog.submit_requested = true;
                            true
                        } else {
                            false
                        }
                    }
                    Key::Up | Key::Down => {
                        let Some(selected) = dialog.selected else {
                            return false;
                        };
                        let step = if event.key == Key::Down { 1 } else { -1 };
                        let next = {
                            let Subtitles::Loaded(subtitles) = &dialog.subtitles else {
                                return false;
                            };
                            (1..=count)
                                .map(|distance| {
                                    (selected as i32 + step * distance as i32).rem_euclid(count as i32) as usize
                                })
                                .find(|&index| eligible(&subtitles[index]))
                        };
                        if let Some(next) = next {
                            dialog.selected = Some(next);
                            tx.scroll_into_view(format!("subtitle-sync-{next}"));
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            })
    }

    fn poll(&mut self, work: &mut Work) -> Polled {
        let still_playing = work
            .services
            .playback
            .now_playing()
            .is_some_and(|state| state.playthrough == self.playthrough);
        if !still_playing || !subtitle_sync_allowed(work.services) {
            return Polled::Close;
        }
        let mut changed = false;
        if self.wants_fetch {
            self.wants_fetch = false;
            let client = work.services.session.client.clone();
            let item_id = self.item_id.clone();
            self.subtitles = Subtitles::Loading;
            self.plugin_missing = false;
            self.listing = Some(
                work.requests
                    .spawn(async move { client.lapse_subtitles(&item_id).await }),
            );
            changed = true;
        }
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
                    Subtitles::Loaded(subtitles)
                }
                Err(Error::NotFound) => {
                    self.plugin_missing = true;
                    Subtitles::Failed(tr!("subtitle-sync-unavailable"))
                }
                Err(Error::Forbidden) => Subtitles::Failed(tr!("subtitle-sync-forbidden")),
                Err(err) => Subtitles::Failed(work.services.handle_error(&err)),
            };
            changed = true;
        }
        if self.submit_requested {
            self.submit_requested = false;
            if self.syncing.is_none()
                && let Some(path) = self.selected_path()
            {
                self.message = None;
                let client = work.services.session.client.clone();
                let item_id = self.item_id.clone();
                self.syncing = Some(work.requests.spawn(async move { sync(&client, &item_id, &path).await }));
                changed = true;
            }
        }
        if let Some(result) = self.syncing.as_mut().and_then(Task::poll) {
            self.syncing = None;
            let mut refresh_list = false;
            let message = match result {
                Ok(Outcome::Synced { sources, output_path }) => {
                    let toast = if work
                        .services
                        .apply_synced_subtitle(&self.item_id, &sources, &output_path)
                    {
                        Toast::success(tr!("subtitle-sync-added"))
                    } else {
                        Toast::info(tr!("subtitle-sync-other-version"))
                    };
                    work.services.toast(toast);
                    return Polled::Close;
                }
                Ok(Outcome::Unchanged) => {
                    work.services.toast(Toast::info(tr!("subtitle-sync-unchanged")));
                    return Polled::Close;
                }
                Ok(Outcome::Review) => tr!("subtitle-sync-review"),
                Ok(Outcome::NotChanged) => tr!("subtitle-sync-not-changed"),
                Ok(Outcome::NoVerdict) => tr!("subtitle-sync-no-verdict"),
                Ok(Outcome::Failed) => tr!("subtitle-sync-failed"),
                Ok(Outcome::EngineMissing) => tr!("subtitle-sync-engine-missing"),
                Ok(Outcome::MissingTrack) => {
                    refresh_list = true;
                    tr!("subtitle-sync-missing-track")
                }
                Err(Error::Forbidden) => tr!("subtitle-sync-forbidden"),
                Err(err) => work.services.handle_error(&err),
            };
            self.message = Some(message);
            changed = true;
            if refresh_list {
                self.preferred_path = self.selected_path();
                self.selected = None;
                self.wants_fetch = true;
            }
        }
        if changed { Polled::Changed } else { Polled::Same }
    }

    fn busy(&self) -> bool {
        self.syncing.is_some()
    }

    fn width(&self) -> f32 {
        WIDTH
    }
}

fn eligible(subtitle: &SubtitleOption) -> bool {
    subtitle.supported != Some(false) && subtitle.path.as_deref().is_some_and(|path| !path.trim().is_empty())
}

async fn sync(client: &Client, item_id: &str, path: &str) -> jellyfin::Result<Outcome> {
    let result = client.lapse_sync(item_id, path).await?;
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
