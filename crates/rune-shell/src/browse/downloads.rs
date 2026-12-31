//! Downloads: what is on this device and what is on its way, one surface row each: the item's
//! picture (the poster saved with the download where there is one), its title, quality and size,
//! where it stands, and the round buttons for what can be done about it. The title says how many
//! and how much space they take, with a bar of the space they take of what's free when the
//! platform can say. Offline, this is the shell's only page: a row opens no item page, while a
//! downloaded item still plays from disk.

mod offline;
#[cfg(test)]
mod tests;

pub(crate) use offline::{Reconnect, Reconnected, offline_session};

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, MediaStreamType};
use rune::{Cursor, El, Icon, SurfaceFit, Tx, col, el, icon, row, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_engine::downloads::{DownloadState, Offer, bytes};
use tabbyfin_engine::item_actions::MenuAction;
use tabbyfin_engine::item_menu::resume_point;
use tabbyfin_engine::playback;
use tabbyfin_i18n::tr;

use super::{Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Round, icon_message, icons, item_picture, phrase, place_key};

/// How far the page keeps from the window's sides.
const SIDE: f32 = 28.;
/// The widest the page's column gets.
const COLUMN: f32 = 1280.;
/// Row heights and gaps: 96 tall, 8 apart.
const ROW_H: f32 = 96.;
const ROW_GAP: f32 = 8.;
const ROW_PAD: f32 = 12.;
/// A poster is 51 × 76; an episode's still is 16:9 at the same height.
const POSTER_W: f32 = 51.;
const POSTER_H: f32 = 76.;
/// The round buttons at a row's right end.
const BUTTON: f32 = 36.;
const BUTTON_ICON: f32 = 20.;
const BUTTON_GAP: f32 = 4.;
/// The bar of a running download, in its row.
const BAR_W: f32 = 200.;
/// The bar of the space the downloads take, under the title.
const SPACE_H: f32 = 6.;
/// How long a transfer has to have run before its time left is worth saying.
const RATE_AFTER: f64 = 3.;
/// How long the free space read is kept before the disk is asked again.
const FREE_SPACE_FOR: f64 = 5.;
/// The page's one section, as the cursor walks its rows.
const ROWS: usize = 0;

/// The downloads page: no requests of its own, it reads the engine's downloads every frame.
pub struct DownloadsPage {
    /// Where each running transfer was when this page first saw it, which its pace is measured
    /// from for the time it has left: the shell's clock and how many bytes had arrived.
    seen: HashMap<String, (f64, u64)>,
    /// The free space last read, and when; `None` inside it where the platform can't say.
    free: Option<(f64, Option<u64>)>,
    /// The shell's clock at the last tick, for the pace's elapsed time.
    now: f64,
    /// How many entries there were at the last tick, for the cursor's section.
    count: usize,
}

impl DownloadsPage {
    pub fn new(_: &Requests) -> Self {
        Self {
            seen: HashMap::new(),
            free: None,
            now: 0.,
            count: 0,
        }
    }

    /// Notes where each running transfer is, the first time it's seen running, and forgets the
    /// ones that aren't any more.
    fn note_transfers(&mut self, entries: &[(BaseItemDto, DownloadState)]) {
        for (item, state) in entries {
            if let DownloadState::Downloading { done, .. } = state {
                self.seen.entry(item.id.clone()).or_insert((self.now, *done));
            }
        }
        self.seen.retain(|id, _| {
            entries
                .iter()
                .any(|(item, state)| item.id == *id && matches!(state, DownloadState::Downloading { .. }))
        });
    }

    /// How long a running transfer has left at the pace it has kept since this page first saw it,
    /// once it has run long enough to say.
    fn time_left(&self, item_id: &str, state: &DownloadState) -> Option<Duration> {
        let DownloadState::Downloading {
            done,
            total: Some(total),
        } = state
        else {
            return None;
        };
        let (since, first) = self.seen.get(item_id)?;
        let elapsed = self.now - since;
        let moved = done.checked_sub(*first).filter(|moved| *moved > 0)?;
        if elapsed < RATE_AFTER {
            return None;
        }
        let rate = moved as f64 / elapsed;
        Some(Duration::from_secs_f64(total.saturating_sub(*done) as f64 / rate))
    }

    fn row(&self, scene: Scene, item: &BaseItemDto, state: &DownloadState, index: usize, width: f32) -> El {
        let look = scene.look;
        let wifi = scene.services.downloads.waiting_for_wifi();
        let online = scene.services.online;
        let title = playback::title(item);
        let poster = scene.services.downloads.primary_image_path(&item.id);
        let picture_w = match item.kind {
            BaseItemKind::Episode => POSTER_H * 16. / 9.,
            _ => POSTER_W,
        };
        let picture = download_picture(scene, item, poster.as_deref(), picture_w);
        let failed = matches!(state, DownloadState::Failed(_));
        let detail = if failed {
            status(state, wifi).0
        } else {
            quality_and_size(item, state)
        };
        let detail_ink = if failed { look.danger } else { look.ink_muted };
        let words = col()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .gap(5.)
            .child(
                text(title.clone())
                    .font(look.text(theme::BASE))
                    .color(look.ink)
                    .truncate()
                    .w_full(),
            )
            .child(
                text(detail)
                    .key(format!("download-detail-{}", item.id))
                    .font(look.text(theme::SM))
                    .color(detail_ink)
                    .truncate()
                    .w_full(),
            );
        let mut right = row().gap(16.).items_center().shrink_by(0.);
        match state {
            DownloadState::Done { .. } => {
                right = right.child(
                    row()
                        .gap(6.)
                        .items_center()
                        .child(icon(&icons::DOWNLOAD_DONE, 20.).color(look.success))
                        .child(phrase(look, theme::SM, look.ink_muted, tr!("downloads-on-device")).nowrap()),
                );
            }
            DownloadState::Downloading { done, total } => {
                let share = total
                    .filter(|total| *total > 0)
                    .map(|total| (*done as f32 / total as f32).clamp(0., 1.));
                let left = self.time_left(&item.id, state);
                let line = match (share, left) {
                    (Some(share), Some(left)) => tr!(
                        "downloads-percent-left",
                        percent = format!("{:.0}", share * 100.),
                        time = left_text(left)
                    ),
                    (Some(share), None) => tr!("downloads-percent", percent = format!("{:.0}", share * 100.)),
                    (None, _) => tr!("downloads-status-so-far", done = bytes(*done)),
                };
                right = right.child(meter(look, share.unwrap_or(0.), BAR_W, 4.)).child(
                    phrase(look, theme::SM, look.ink_muted, line)
                        .key(format!("download-progress-{}", item.id))
                        .nowrap(),
                );
            }
            DownloadState::Queued | DownloadState::Paused => {
                right = right.child(
                    phrase(look, theme::SM, look.ink_muted, status(state, wifi).0)
                        .key(format!("download-state-{}", item.id))
                        .nowrap(),
                );
            }
            DownloadState::Failed(_) => {}
        }
        right = right.child(actions(look, item, state));
        let opened = item.clone();
        row()
            .key(place_key(Position { section: ROWS, index }))
            .w(width)
            .h(ROW_H)
            .shrink_by(0.)
            .px(ROW_PAD)
            .gap(16.)
            .items_center()
            .radius(theme::RADIUS)
            .fill(look.surface)
            .border(1., look.surface_border)
            .role("button")
            .label(title)
            .focusable(true)
            .press_on_return()
            .focus_ring(2., 0., look.brand)
            .cursor(Cursor::Pointer)
            .on_press(move |state: &mut State, tx: &mut Tx| {
                if online {
                    state.open_item(&opened, tx);
                }
            })
            .child(picture)
            .child(words)
            .child(right)
    }
}

impl Page for DownloadsPage {
    fn loading(&self) -> bool {
        false
    }

    fn reload(&mut self, _: &Requests) {}

    fn poll(&mut self, _: &mut Work) -> bool {
        false
    }

    fn tick(&mut self, work: &mut Work) -> bool {
        self.now = work.clock;
        let entries: Vec<(BaseItemDto, DownloadState)> = work
            .services
            .downloads
            .entries()
            .map(|(item, state)| (item.clone(), state.clone()))
            .collect();
        let mut changed = self.count != entries.len();
        self.count = entries.len();
        self.note_transfers(&entries);
        let stale = match self.free {
            Some((at, _)) => work.clock - at >= FREE_SPACE_FOR,
            None => true,
        };
        if stale {
            let free = work.services.downloads.free_space();
            changed |= self.free.map(|(_, free)| free) != Some(free);
            self.free = Some((work.clock, free));
        }
        if let Some((at, _)) = self.free {
            let left = (at + FREE_SPACE_FOR - work.clock).max(0.001);
            work.tx.wake_after(Duration::from_secs_f64(left));
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        if self.count == 0 {
            Vec::new()
        } else {
            vec![Section::row(self.count)]
        }
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        let look = scene.look;
        let entries: Vec<(BaseItemDto, DownloadState)> = scene
            .services
            .downloads
            .entries()
            .map(|(item, state)| (item.clone(), state.clone()))
            .collect();
        let free = self.free.and_then(|(_, free)| free);
        let taken = taken(&entries);
        let column = (scene.width - 2. * SIDE).clamp(1., COLUMN);
        let mut title = col().gap(3.).child(
            text(tr!("downloads-title"))
                .key("downloads-title")
                .font(look.text(34.))
                .color(look.ink)
                .role("heading"),
        );
        if !entries.is_empty() {
            title = title.child(
                phrase(
                    look,
                    theme::SM,
                    look.ink_muted,
                    space_summary(entries.len(), taken, free),
                )
                .key("downloads-summary"),
            );
        }
        let mut page = col()
            .w_full()
            .shrink_by(0.)
            .pt(SPOTLIGHT_BAR_H + 16.)
            .pb(32.)
            .items_center()
            .child(
                col()
                    .w(column)
                    .shrink_by(0.)
                    .gap(0.)
                    .child(col().w_full().px(ROW_PAD).child(title)),
            );
        if entries.is_empty() {
            return page.child(
                col()
                    .w(column)
                    .shrink_by(0.)
                    .pt(24.)
                    .child(el().w_full().h(220.).child(icon_message(
                        look,
                        "page-empty",
                        &icons::DOWNLOAD,
                        tr!("downloads-empty"),
                    ))),
            );
        }
        if let Some(free) = free {
            let share = taken as f32 / (taken + free).max(1) as f32;
            let width = (column - 2. * ROW_PAD).max(1.);
            // A sliver at least, so some space taken shows.
            let sliver = if taken > 0 { 6. / width } else { 0. };
            page = page.child(
                col().w(column).shrink_by(0.).pt(14.).child(
                    meter(look, share.max(sliver), width, SPACE_H)
                        .key("downloads-space")
                        .ml(ROW_PAD),
                ),
            );
        }
        let rows = entries
            .iter()
            .enumerate()
            .map(|(index, (item, state))| self.row(scene, item, state, index, column));
        page.child(col().w(column).shrink_by(0.).pt(22.).gap(ROW_GAP).children(rows))
    }
}

/// A round bar with `fraction` of it filled, on a surface.
fn meter(look: Look, fraction: f32, w: f32, h: f32) -> El {
    let fraction = fraction.clamp(0., 1.);
    el().size(w, h)
        .shrink_by(0.)
        .radius(h / 2.)
        .fill(look.surface_border)
        .child(el().size(w * fraction, h).radius(h / 2.).fill(look.brand))
}

/// A row's picture: the poster saved with the download, which needs no server, or the server's
/// while it's on its way. Spoiler protection leaves an unwatched episode its placeholder: the
/// saved file is the real thumbnail, so it isn't even loaded.
fn download_picture(scene: Scene, item: &BaseItemDto, saved: Option<&Path>, width: f32) -> El {
    let hidden = scene.hides(item);
    let image = saved.filter(|_| !hidden).and_then(|path| scene.pictures.file(path));
    match image {
        Some(image) => el()
            .size(width, POSTER_H)
            .shrink_by(0.)
            .radius(6.)
            .fill(scene.look.inset_hover)
            .pixels_fit(image.pixels(), SurfaceFit::Fill),
        None => {
            let request = item.primary_image();
            item_picture(scene, item, request.as_ref(), width, POSTER_H, 6.)
        }
    }
}

/// What a row's button does, before it knows its item.
#[derive(Clone, Copy)]
enum RowAction {
    Play,
    Offer(Offer),
    Pause,
    Resume,
}

/// The buttons at a row's right end, left to right: what can be done about the download.
fn actions(look: Look, item: &BaseItemDto, state: &DownloadState) -> El {
    let list: Vec<(&str, &'static Icon, String, RowAction)> = match state {
        DownloadState::Done { .. } => vec![
            (
                "play",
                &icons::PLAY_ARROW,
                tr!("downloads-action-play"),
                RowAction::Play,
            ),
            (
                "delete",
                &icons::DELETE_OUTLINE,
                tr!("downloads-delete"),
                RowAction::Offer(Offer::Remove),
            ),
        ],
        DownloadState::Failed(_) => vec![
            (
                "retry",
                &icons::REFRESH,
                tr!("downloads-action-retry"),
                RowAction::Offer(Offer::Retry),
            ),
            (
                "remove",
                &icons::CLOSE,
                tr!("downloads-action-remove-queued"),
                RowAction::Offer(Offer::Cancel),
            ),
        ],
        DownloadState::Paused => vec![
            ("resume", &icons::PLAY_ARROW, tr!("downloads-resume"), RowAction::Resume),
            (
                "cancel",
                &icons::CLOSE,
                tr!("downloads-action-cancel"),
                RowAction::Offer(Offer::Cancel),
            ),
        ],
        DownloadState::Queued | DownloadState::Downloading { .. } => vec![
            ("pause", &icons::PAUSE, tr!("downloads-pause"), RowAction::Pause),
            (
                "cancel",
                &icons::CLOSE,
                tr!("downloads-action-cancel"),
                RowAction::Offer(Offer::Cancel),
            ),
        ],
    };
    row()
        .gap(BUTTON_GAP)
        .items_center()
        .shrink_by(0.)
        .children(list.into_iter().map(|(kind, glyph, label, action)| {
            let key = format!("download-{kind}-{}", item.id);
            let item = item.clone();
            Round::new(key, glyph, label)
                .size(BUTTON, BUTTON_ICON)
                .build(look)
                .on_press(move |state: &mut State| act(state, action, &item))
        }))
}

/// Carries out a row's button.
fn act(state: &mut State, action: RowAction, item: &BaseItemDto) {
    match action {
        RowAction::Play => state.carry_out(
            MenuAction::Play {
                start: resume_point(item),
            },
            item,
        ),
        RowAction::Offer(offer) => {
            if let Some(browser) = state.browser_mut() {
                browser.services.download(offer, item);
            }
        }
        RowAction::Pause => {
            if let Some(browser) = state.browser_mut() {
                browser.services.downloads.pause_item(&item.id);
            }
        }
        RowAction::Resume => {
            if let Some(browser) = state.browser_mut() {
                browser.services.downloads.resume_item(&item.id);
            }
        }
    }
}

/// Where a download stands, for the line under its title, and how far along its bar is.
/// `wifi`: the queue waits for an unmetered network (*Download over Wi-Fi only*).
fn status(state: &DownloadState, wifi: bool) -> (String, Option<f32>) {
    match state {
        DownloadState::Queued if wifi => (tr!("downloads-status-waiting-wifi"), Some(0.)),
        DownloadState::Queued => (tr!("downloads-status-waiting"), Some(0.)),
        DownloadState::Paused => (tr!("downloads-status-paused"), None),
        DownloadState::Downloading { done, total } => match total.filter(|&total| total > 0) {
            Some(total) => {
                let share = *done as f32 / total as f32;
                (
                    tr!(
                        "downloads-status-progress",
                        done = bytes(*done),
                        total = bytes(total),
                        percent = format!("{:.0}", share * 100.)
                    ),
                    Some(share),
                )
            }
            None => (tr!("downloads-status-so-far", done = bytes(*done)), Some(0.)),
        },
        DownloadState::Done { size } => (bytes(*size), None),
        DownloadState::Failed(message) => (tr!("downloads-status-failed", message = message), None),
    }
}

/// How many bytes the downloads take: the finished ones in full, the running ones as far as they've
/// come.
fn taken(entries: &[(BaseItemDto, DownloadState)]) -> u64 {
    entries
        .iter()
        .map(|(_, state)| match state {
            DownloadState::Done { size } => *size,
            DownloadState::Downloading { done, .. } => *done,
            _ => 0,
        })
        .sum()
}

/// "4 items · 9.6 GB on this device · 212 GB free", without the free space where it can't be read.
fn space_summary(count: usize, taken: u64, free: Option<u64>) -> String {
    match free {
        Some(free) => tr!(
            "downloads-summary-space",
            count = count,
            size = bytes(taken),
            free = bytes(free)
        ),
        None => tr!("downloads-summary-size", count = count, size = bytes(taken)),
    }
}

/// A time as the row says it: seconds under a minute, else minutes rounded up.
fn left_text(left: Duration) -> String {
    let seconds = left.as_secs().max(1);
    if seconds < 60 {
        tr!("downloads-time-seconds", count = seconds)
    } else {
        tr!("downloads-time-minutes", count = seconds.div_ceil(60))
    }
}

/// A video's quality as a name: its height's usual one (`1080p`, `4K`).
fn quality(item: &BaseItemDto) -> Option<String> {
    let height = item
        .media_sources
        .first()?
        .media_streams
        .iter()
        .find(|stream| stream.kind == MediaStreamType::Video)?
        .height?;
    Some(match height {
        2000.. => "4K".to_owned(),
        1400.. => "1440p".to_owned(),
        1000.. => "1080p".to_owned(),
        700.. => "720p".to_owned(),
        560.. => "576p".to_owned(),
        460.. => "480p".to_owned(),
        _ => "SD".to_owned(),
    })
}

/// The line under a download's name: its quality and size ("1080p · 3.1 GB"), whichever are known.
fn quality_and_size(item: &BaseItemDto, state: &DownloadState) -> String {
    let size = match state {
        DownloadState::Done { size } => Some(*size),
        DownloadState::Downloading { total, .. } => total.or_else(|| source_size(item)),
        _ => source_size(item),
    }
    .filter(|size| *size > 0);
    [quality(item), size.map(bytes)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The size the item's own first source gives.
fn source_size(item: &BaseItemDto) -> Option<u64> {
    item.media_sources
        .first()
        .and_then(|source| source.size)
        .map(|size| size as u64)
}
