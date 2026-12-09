//! The account's downloads, one row each in the order they were asked for: the item's picture,
//! its title, where the download stands (waiting, how far along with a bar, its size once it's
//! here, or why it failed), and round buttons at the right end for what can be done about it.
//! Clicking a row opens the item's page, while online. Offline (Services::online) it's the
//! shell's only page.
//!
//! It reads Downloads each frame and asks the server for nothing, so it shows the same
//! whatever the connection is doing; its poll hook notes transfers for their pace and
//! refreshes the free-space reading.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use jellyfin::models::{BaseItemDto, BaseItemKind, MediaStreamType};
use rune::{Cx, El, ScrollSpec, Tx, col, el, row, text};

use crate::app::State;
use crate::downloads::{self, DownloadState, Offer};
use crate::i18n::tr;
use crate::item_menu::resume_point;
use crate::keys::Scope;
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::services::Services;
use crate::theme::{Tokens, text as text_style};
use crate::views::Page;
use crate::widgets::menu::MenuAction;
use crate::widgets::round_button;
use crate::widgets::{image, label, progress};

/// The round buttons at a row's right end.
const BUTTON: f32 = 36.;
const BUTTON_ICON: f32 = 20.;
const BUTTON_GAP: f32 = 4.;
/// With touch, far enough apart that the targets the buttons grow to don't overlap.
const TOUCH_BUTTON_GAP: f32 = layout::TARGET - BUTTON;
/// A phone's rows: 100 tall, 12 apart, the poster 51 × 76 at 12 in, the name, the quality and
/// size and the state from 14, 38 and 62 down, and round buttons 40 across.
const PHONE_ROW_H: f32 = 100.;
const PHONE_ROW_GAP: f32 = 12.;
const PHONE_PAD: f32 = 12.;
const PHONE_TEXT_GAP: f32 = 14.;
const PHONE_BUTTON: f32 = 40.;
const PHONE_BUTTON_GAP: f32 = layout::TARGET - PHONE_BUTTON;
/// The tick or the mark before a state's words.
const PHONE_MARK: f32 = 16.;

/// How long a transfer has to have run before its time left is worth saying.
const RATE_AFTER: Duration = Duration::from_secs(3);
/// How long the free space read is kept before the disk is asked again.
const FREE_SPACE_FOR: Duration = Duration::from_secs(5);

/// Spotlight's rows: 96 tall, 8 apart, from 28 in from the window's sides.
const SPOT_ROW_H: f32 = 96.;
const SPOT_ROW_GAP: f32 = 8.;
const SPOT_SIDE: f32 = 28.;
/// The widest the page's column gets.
const SPOT_COLUMN: f32 = 1280.;
const SPOT_PAD: f32 = 12.;
/// A poster is 51 × 76, an episode's still 16:9 at the same height.
const SPOT_POSTER: (f32, f32) = (51., 76.);
const SPOT_TRACK_H: f32 = 6.;
/// The bar of a running download, in its row.
const SPOT_BAR_W: f32 = 200.;

#[derive(Default)]
pub struct DownloadsPage {
    /// Where each running transfer was when this page first saw it, which its pace is measured
    /// from for the time it has left.
    seen: HashMap<String, (Instant, u64)>,
    /// The free space last read, and when; `None` inside it where the platform can't say.
    free: Option<(Instant, Option<u64>)>,
    /// The entries as of the last poll: what the view draws.
    shown: Vec<(BaseItemDto, DownloadState)>,
}

/// What a row's button does, before it knows its item.
#[derive(Clone, Copy)]
enum RowAction {
    Play,
    Offer(Offer),
    Pause,
    Resume,
}

impl DownloadsPage {
    /// Notes where each running transfer is, the first time it's seen running, and forgets the
    /// ones that aren't any more.
    fn note_transfers(&mut self, entries: &[(BaseItemDto, DownloadState)]) {
        let now = Instant::now();
        for (item, state) in entries {
            if let DownloadState::Downloading { done, .. } = state {
                self.seen.entry(item.id.clone()).or_insert((now, *done));
            }
        }
        self.seen.retain(|id, _| {
            entries
                .iter()
                .any(|(item, state)| item.id == *id && matches!(state, DownloadState::Downloading { .. }))
        });
    }

    /// How long a running transfer has left at the pace seen since it was first noted.
    fn time_left(&self, item_id: &str, state: &DownloadState) -> Option<Duration> {
        let (done, total) = match state {
            DownloadState::Downloading {
                done,
                total: Some(total),
            } if *total > *done => (*done, *total),
            _ => return None,
        };
        let (since, first) = self.seen.get(item_id)?;
        let elapsed = since.elapsed();
        let moved = done.checked_sub(*first).filter(|moved| *moved > 0)?;
        if elapsed < RATE_AFTER {
            return None;
        }
        let rate = moved as f64 / elapsed.as_secs_f64();
        Some(Duration::from_secs_f64(total.saturating_sub(done) as f64 / rate))
    }

    /// The disk's free space, asked again every few seconds rather than every poll.
    fn free_space(&mut self, services: &Services) -> Option<u64> {
        match self.free {
            Some((at, free)) if at.elapsed() < FREE_SPACE_FOR => free,
            _ => {
                let free = services.downloads.free_space();
                self.free = Some((Instant::now(), free));
                free
            }
        }
    }
}

impl Page for DownloadsPage {
    fn title(&self) -> String {
        tr!("downloads-title")
    }

    fn scope(&self) -> Option<Scope> {
        // No cursor of its own: the bar-entry keys (Up into the bar) still apply.
        None
    }

    fn poll(&mut self, services: &mut Services, _nav: &mut Vec<NavRequest>, tx: &mut Tx) -> bool {
        let entries: Vec<(BaseItemDto, DownloadState)> = services
            .downloads
            .entries()
            .map(|(item, state)| (item.clone(), state.clone()))
            .collect();
        self.note_transfers(&entries);
        let _ = self.free_space(services);
        let downloading = entries
            .iter()
            .any(|(_, state)| matches!(state, DownloadState::Downloading { .. }));
        self.shown = entries;
        if downloading {
            // The bars and the time left move on their own clock.
            tx.wake_after(Duration::from_secs(1));
            return true;
        }
        false
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        let size = s.layout_size(cx);
        if layout::compact(size) {
            self.phone(s, cx, size)
        } else {
            self.spotlight(s, cx, size)
        }
    }
}

impl DownloadsPage {
    fn free_now(&self) -> Option<u64> {
        self.free.and_then(|(_, free)| free)
    }

    /// The title, what the downloads take and a row each (Spotlight).
    fn spotlight(&self, s: &State, cx: &mut Cx<State>, size: layout::Size) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let services = s.services();
        let wifi = services.downloads.waiting_for_wifi();
        let taken = taken(&self.shown);
        let free = self.free_now();
        let (win_w, win_h) = cx.window_size();
        let column_w = win_w.min(SPOT_COLUMN);
        let side = ((win_w - column_w) / 2.).max(0.);

        let mut column = col().key("downloads-column").w(column_w).gap(0.0).child(
            row().key("downloads-head").w_full().px(40.0).gap(12.0).child(
                col()
                    .key("downloads-title-block")
                    .gap(3.0)
                    .child(label::page_title(tr!("downloads-title"), &tokens))
                    .child(if self.shown.is_empty() {
                        el().key("downloads-no-summary")
                    } else {
                        label::muted(space_summary(self.shown.len(), taken, free), &tokens, scale)
                    }),
            ),
        );
        if self.shown.is_empty() {
            column = column.child(el().h(24.0)).child(empty_state(s, cx, &tokens, scale));
        } else {
            if let Some(free) = free {
                let share = taken as f32 / (taken + free).max(1) as f32;
                let sliver = if taken > 0 { 6. / (column_w - 40.).max(1.) } else { 0. };
                column = column
                    .child(el().h(14.0))
                    .child(row().key("downloads-space-row").w_full().px(40.0).child(progress::bar(
                        share.max(sliver),
                        tokens.surface_border,
                        tokens.brand,
                        SPOT_TRACK_H,
                    )));
            }
            column = column.child(el().h(22.0));
            for (item, state) in &self.shown {
                let left = self.time_left(&item.id, state);
                column = column.child(
                    row()
                        .key("downloads-row-wrap")
                        .w_full()
                        .px(SPOT_SIDE)
                        .child(spotlight_row(item, state, wifi, left, column_w - 2. * SPOT_SIDE, s, cx)),
                );
                column = column.child(el().h(SPOT_ROW_GAP));
            }
        }

        let room = layout::bar_room(size);
        el().key("downloads-scroll")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(
                col()
                    .key("downloads-spotlight")
                    .w_full()
                    .min_h(win_h)
                    .px(side)
                    .pt(room + 16.)
                    .pb(24. + layout::page_end(size))
                    .child(column),
            )
    }

    /// A phone's page: the title, what the downloads take and its bar, and a row each, all at
    /// the page's side margin under the floating top row.
    fn phone(&self, s: &State, cx: &mut Cx<State>, size: layout::Size) -> El {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let services = s.services();
        let wifi = services.downloads.waiting_for_wifi();
        let taken = taken(&self.shown);
        let free = self.free_now();
        let side = layout::side(size);
        let (_, win_h) = cx.window_size();

        let mut column = col()
            .key("downloads-phone-column")
            .w_full()
            .gap(0.0)
            .child(label::page_title(tr!("downloads-title"), &tokens));
        if self.shown.is_empty() {
            column = column.child(el().h(24.0)).child(empty_state(s, cx, &tokens, scale));
        } else {
            column = column.child(el().h(3.0)).child(label::muted(
                space_summary(self.shown.len(), taken, free),
                &tokens,
                scale,
            ));
            if let Some(free) = free {
                let share = taken as f32 / (taken + free).max(1) as f32;
                let sliver = if taken > 0 { 6. / (win_h).max(1.) } else { 0. };
                column = column.child(el().h(10.0)).child(progress::bar(
                    share.max(sliver),
                    tokens.surface_border,
                    tokens.brand,
                    SPOT_TRACK_H,
                ));
            }
            column = column.child(el().h(22.0));
            for (item, state) in &self.shown {
                let left = self.time_left(&item.id, state);
                column = column.child(phone_row(item, state, wifi, left, s, cx, scale));
                column = column.child(el().h(PHONE_ROW_GAP));
            }
        }

        el().key("downloads-scroll")
            .w_full()
            .h_full()
            .scroll(ScrollSpec { stick_bottom: false })
            .child(
                col()
                    .key("downloads-phone")
                    .w_full()
                    .min_h(win_h)
                    .px(side)
                    .pt(layout::bar_room(size) + 8.)
                    .pb(16. + layout::page_end(size))
                    .child(column),
            )
    }
}

/// The empty-downloads state: a download icon over the muted line.
fn empty_state(s: &State, cx: &mut Cx<State>, tokens: &Tokens, scale: f32) -> El {
    let _ = s;
    let _ = cx;
    col()
        .key("downloads-empty")
        .w_full()
        .center()
        .gap(12.0)
        .child(
            text("\u{f090}")
                .font(text_style::icon_at(48. * scale, false))
                .color(tokens.ink_muted),
        )
        .child(
            text(tr!("downloads-empty"))
                .font(text_style::style("base", scale))
                .color(tokens.ink_muted),
        )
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
                        done = downloads::bytes(*done),
                        total = downloads::bytes(total),
                        percent = format!("{:.0}", share * 100.)
                    ),
                    Some(share),
                )
            }
            None => (tr!("downloads-status-so-far", done = downloads::bytes(*done)), Some(0.)),
        },
        DownloadState::Done { size } => (downloads::bytes(*size), None),
        DownloadState::Failed(message) => (tr!("downloads-status-failed", message = message), None),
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

/// The line under a download's name: its quality and size ("1080p · 3.1 GB"), whichever are
/// known.
fn quality_and_size(item: &BaseItemDto, state: &DownloadState) -> String {
    let size = match state {
        DownloadState::Done { size } => Some(*size),
        DownloadState::Downloading { total, .. } => total.or_else(|| source_size(item)),
        _ => source_size(item),
    }
    .filter(|size| *size > 0);
    [quality(item), size.map(downloads::bytes)]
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

/// How many bytes the downloads take: the finished ones in full, the running ones as far as
/// they've come.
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
            size = downloads::bytes(taken),
            free = downloads::bytes(free)
        ),
        None => tr!("downloads-summary-size", count = count, size = downloads::bytes(taken)),
    }
}

/// What a Spotlight row's buttons are, rightmost last: glyph, name, action.
fn spotlight_actions(state: &DownloadState) -> Vec<(&'static str, String, Option<RowAction>)> {
    match state {
        DownloadState::Done { .. } => vec![
            ("\u{e037}", tr!("downloads-action-play"), Some(RowAction::Play)),
            (
                "\u{e92e}",
                tr!("downloads-delete"),
                Some(RowAction::Offer(Offer::Remove)),
            ),
        ],
        DownloadState::Failed(_) => vec![
            (
                "\u{e5d5}",
                tr!("downloads-action-retry"),
                Some(RowAction::Offer(Offer::Retry)),
            ),
            (
                "\u{e5cd}",
                tr!("downloads-action-remove-queued"),
                Some(RowAction::Offer(Offer::Cancel)),
            ),
        ],
        DownloadState::Paused => vec![
            ("\u{e037}", tr!("downloads-resume"), Some(RowAction::Resume)),
            (
                "\u{e5cd}",
                tr!("downloads-action-cancel"),
                Some(RowAction::Offer(Offer::Cancel)),
            ),
        ],
        DownloadState::Queued | DownloadState::Downloading { .. } => vec![
            ("\u{e034}", tr!("downloads-pause"), Some(RowAction::Pause)),
            (
                "\u{e5cd}",
                tr!("downloads-action-cancel"),
                Some(RowAction::Offer(Offer::Cancel)),
            ),
        ],
    }
}

/// A row's picture: the poster saved with the download, which needs no server, or the
/// server's while it's on its way. Spoiler protection leaves an unwatched episode its
/// placeholder: the saved file is the real thumbnail, so it isn't even loaded.
fn row_picture(
    item: &BaseItemDto,
    poster: Option<&std::path::Path>,
    w: f32,
    h: f32,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    if let Some(path) = poster.filter(|_| !s.services().hides_spoiler(item))
        && let Some(picture) = s.services().images.borrow_mut().get_file(path)
    {
        return el()
            .key("download-poster")
            .size(w, h)
            .radius(6.0)
            .clip_rounded(6.0)
            .fill(s.tokens(cx).inset_hover)
            .child(
                el().key("download-poster-img")
                    .size(w, h)
                    .pixels_fit(picture.pixels(), rune::SurfaceFit::Fill),
            );
    }
    let request = item.primary_image().map(|req| req.fill_width((2. * w) as u32));
    image::show_item(request.as_ref(), item, w, h, 6., s, cx)
}

fn row_buttons(
    item: &BaseItemDto,
    state: &DownloadState,
    size: f32,
    gap: f32,
    framed: bool,
    tokens: &Tokens,
    scale: f32,
) -> El {
    let mut buttons = row().key("download-buttons").gap(gap).center_y();
    for (glyph, name, action) in spotlight_actions(state) {
        let item = item.clone();
        let name = name.clone();
        buttons = buttons.child(
            round_button::icon_button(
                glyph,
                &name,
                size,
                BUTTON_ICON * scale,
                None,
                framed,
                true,
                None,
                tokens,
                scale,
            )
            .on_press(move |st: &mut State| {
                let _ = name;
                match action {
                    Some(RowAction::Play) => st.download_play(&item),
                    Some(RowAction::Offer(offer)) => st.download_offer(offer, &item),
                    Some(RowAction::Pause) => st.download_pause(&item.id),
                    Some(RowAction::Resume) => st.download_resume(&item.id),
                    None => {}
                }
            }),
        );
    }
    buttons
}

/// One download as a surface row (radius lg, 96 tall): its picture, name, quality and size,
/// and at the right where it stands.
#[allow(clippy::too_many_arguments)]
fn spotlight_row(
    item: &BaseItemDto,
    state: &DownloadState,
    wifi: bool,
    left: Option<Duration>,
    width: f32,
    s: &State,
    cx: &mut Cx<State>,
) -> El {
    let item = item.clone();
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let title = crate::playback::title(&item);
    let episode = item.kind == BaseItemKind::Episode;
    let poster = s.services().downloads.primary_image_path(&item.id);
    let (pw, ph) = if episode {
        (SPOT_POSTER.1 * 16. / 9., SPOT_POSTER.1)
    } else {
        SPOT_POSTER
    };
    let failed = matches!(state, DownloadState::Failed(_));
    let detail = if failed {
        status(state, wifi).0
    } else {
        quality_and_size(&item, state)
    };

    let mut right_side = row().key("download-status").gap(12.0).center_y();
    match state {
        DownloadState::Done { .. } => {
            right_side = right_side
                .child(
                    text("\u{f091}")
                        .font(text_style::icon_at(20. * scale, false))
                        .color(tokens.success),
                )
                .child(
                    text(tr!("downloads-on-device"))
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink_muted),
                );
        }
        DownloadState::Downloading { done, total } => {
            let share = total
                .filter(|total| *total > 0)
                .map(|total| (*done as f32 / total as f32).clamp(0., 1.));
            let line = match (share, left) {
                (Some(share), Some(left)) => tr!(
                    "downloads-percent-left",
                    percent = format!("{:.0}", share * 100.),
                    time = left_text(left)
                ),
                (Some(share), None) => tr!("downloads-percent", percent = format!("{:.0}", share * 100.)),
                (None, _) => tr!("downloads-status-so-far", done = downloads::bytes(*done)),
            };
            right_side = right_side
                .child(progress::bar(
                    share.unwrap_or(0.),
                    tokens.surface_border,
                    tokens.brand,
                    4.,
                ))
                .child(text(line).font(text_style::style("sm", scale)).color(tokens.ink_muted));
            right_side = right_side.w(SPOT_BAR_W + 120.);
        }
        DownloadState::Queued | DownloadState::Paused => {
            right_side = right_side.child(
                text(status(state, wifi).0)
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            );
        }
        DownloadState::Failed(_) => {}
    }
    if failed {
        right_side = right_side.child(
            text(status(state, wifi).0)
                .font(text_style::style("sm", scale))
                .color(tokens.danger),
        );
    }

    let gap = if cx.touch_controls() {
        TOUCH_BUTTON_GAP
    } else {
        BUTTON_GAP
    };
    let open_item = item.clone();
    row()
        .key("download-row")
        .role("button")
        .label(title.clone())
        .w(width)
        .h(SPOT_ROW_H)
        .radius(tokens.radius_lg)
        .fill(tokens.surface)
        .border(1.0, tokens.surface_border)
        .px(SPOT_PAD)
        .gap(16.0)
        .center_y()
        .on_press(move |st: &mut State| st.download_open(&open_item))
        .child(row_picture(&item, poster.as_deref(), pw, ph, s, cx))
        .child(
            col()
                .key("download-words")
                .grow(1.0)
                .shrink()
                .gap(5.0)
                .child(
                    text(title)
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("base", scale))
                        .color(tokens.ink),
                )
                .child(
                    text(detail)
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("sm", scale))
                        .color(if failed { tokens.danger } else { tokens.ink_muted }),
                ),
        )
        .child(right_side)
        .child(row_buttons(&item, state, BUTTON * scale, gap, false, &tokens, scale))
}

/// One download as a phone's surface row (radius lg, 100 tall): its poster, name, quality and
/// size, where it stands on a line under them, and its two round buttons at the right.
fn phone_row(
    item: &BaseItemDto,
    state: &DownloadState,
    wifi: bool,
    left: Option<Duration>,
    s: &State,
    cx: &mut Cx<State>,
    scale: f32,
) -> El {
    let item = item.clone();
    let tokens = s.tokens(cx);
    let title = crate::playback::title(&item);
    let poster = s.services().downloads.primary_image_path(&item.id);

    let state_line = match state {
        DownloadState::Done { .. } => row()
            .key("download-state")
            .center_y()
            .gap(6.0)
            .child(
                text("\u{f0be}")
                    .font(text_style::icon_at(PHONE_MARK * scale, true))
                    .color(tokens.success),
            )
            .child(
                text(tr!("downloads-on-device"))
                    .font(text_style::style("sm", scale))
                    .color(tokens.success),
            ),
        DownloadState::Failed(_) => row()
            .key("download-state")
            .center_y()
            .gap(6.0)
            .child(
                text("\u{f8b6}")
                    .font(text_style::icon_at(PHONE_MARK * scale, true))
                    .color(tokens.danger),
            )
            .child(
                text(tr!("downloads-failed-short"))
                    .font(text_style::style("sm", scale))
                    .color(tokens.danger),
            ),
        DownloadState::Downloading { done, total } => {
            let share = total
                .filter(|total| *total > 0)
                .map(|total| (*done as f32 / total as f32).clamp(0., 1.));
            let note = match (share, left) {
                (Some(share), Some(left)) => tr!(
                    "downloads-percent-left",
                    percent = format!("{:.0}", share * 100.),
                    time = left_text(left)
                ),
                (Some(share), None) => tr!("downloads-percent", percent = format!("{:.0}", share * 100.)),
                (None, _) => tr!("downloads-status-so-far", done = downloads::bytes(*done)),
            };
            row()
                .key("download-state")
                .center_y()
                .gap(8.0)
                .child(el().grow(1.0).child(progress::bar(
                    share.unwrap_or(0.),
                    tokens.surface_border,
                    tokens.brand,
                    4.,
                )))
                .child(text(note).font(text_style::style("xs", scale)).color(tokens.ink_muted))
        }
        DownloadState::Queued | DownloadState::Paused => row().key("download-state").child(
            text(status(state, wifi).0)
                .font(text_style::style("sm", scale))
                .color(tokens.ink_muted),
        ),
    };

    let open_item = item.clone();
    row()
        .key("download-row")
        .role("button")
        .label(title.clone())
        .w_full()
        .h(PHONE_ROW_H)
        .radius(tokens.radius_lg)
        .fill(tokens.surface)
        .border(1.0, tokens.surface_border)
        .px(PHONE_PAD)
        .py(PHONE_PAD)
        .gap(PHONE_TEXT_GAP)
        .center_y()
        .on_press(move |st: &mut State| st.download_open(&open_item))
        .child(row_picture(
            &item,
            poster.as_deref(),
            SPOT_POSTER.0,
            SPOT_POSTER.1,
            s,
            cx,
        ))
        .child(
            col()
                .key("download-words")
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(
                    text(title)
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("base", scale))
                        .color(tokens.ink),
                )
                .child(
                    text(quality_and_size(&item, state))
                        .w_full()
                        .truncate_fade()
                        .font(text_style::style("sm", scale))
                        .color(tokens.ink_muted),
                )
                .child(state_line),
        )
        .child(row_buttons(
            &item,
            state,
            PHONE_BUTTON * scale,
            PHONE_BUTTON_GAP,
            true,
            &tokens,
            scale,
        ))
}

impl State {
    /// Opens a download's item page (needs the server).
    fn download_open(&mut self, item: &BaseItemDto) {
        if self.signed_in().services.online {
            self.nav.push(NavRequest::Push(Route::for_item(item)));
        }
    }

    fn download_play(&mut self, item: &BaseItemDto) {
        self.signed_in_mut().services.carry_out(
            MenuAction::Play {
                start: resume_point(item),
            },
            item,
        );
    }

    fn download_offer(&mut self, offer: Offer, item: &BaseItemDto) {
        self.signed_in_mut().services.download(offer, item);
    }

    fn download_pause(&mut self, item_id: &str) {
        self.signed_in_mut().services.downloads.pause_item(item_id);
    }

    fn download_resume(&mut self, item_id: &str) {
        self.signed_in_mut().services.downloads.resume_item(item_id);
    }
}

#[cfg(test)]
mod tests {
    use super::{left_text, quality_and_size, space_summary, status, taken};
    use crate::downloads::DownloadState;
    use jellyfin::models::BaseItemDto;
    use std::time::Duration;

    #[test]
    fn a_transfer_shows_how_far_along_it_is() {
        let (line, bar) = status(
            &DownloadState::Downloading {
                done: 500_000_000,
                total: Some(2_000_000_000),
            },
            false,
        );
        assert_eq!(line, "500.0 MB of 2.0 GB · 25%");
        assert_eq!(bar, Some(0.25));
    }

    #[test]
    fn a_queued_download_says_when_it_waits_for_wifi() {
        assert_eq!(status(&DownloadState::Queued, true).0, "Waiting for Wi-Fi");
        assert_eq!(status(&DownloadState::Queued, false).0, "Waiting to download");
    }

    #[test]
    fn taken_counts_finished_in_full_and_running_as_far_as_they_came() {
        let done = DownloadState::Done { size: 10 };
        let running = DownloadState::Downloading {
            done: 3,
            total: Some(9),
        };
        let entries = vec![
            (BaseItemDto::default(), done),
            (BaseItemDto::default(), DownloadState::Queued),
            (BaseItemDto::default(), running),
        ];
        assert_eq!(taken(&entries), 13);
    }

    #[test]
    fn left_text_rounds_minutes_up() {
        assert_eq!(left_text(Duration::from_secs(30)), "30 s");
        assert_eq!(left_text(Duration::from_secs(61)), "2 min");
    }

    #[test]
    fn the_space_summary_names_what_is_taken_and_free() {
        let summary = space_summary(2, 1_500_000_000, Some(2_000_000_000));
        assert!(summary.contains("1.5 GB") && summary.contains("2.0 GB"), "{summary}");
        let _ = quality_and_size(&BaseItemDto::default(), &DownloadState::Queued);
    }
}
