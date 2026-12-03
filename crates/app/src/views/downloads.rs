//! The account's downloads, one row each in the order they were asked for: the item's picture,
//! its title, where the download stands (waiting, how far along with a bar, its size once it's
//! here, or why it failed), and round buttons at the right end for what can be done about it.
//! With touch the buttons sit a finger's [`layout::TARGET`] apart, so each one's 48-point target
//! is its own.
//! Clicking a row opens the item's page, while online. Offline (`Services::online`) it's the
//! shell's only page.
//!
//! It reads [`Downloads`] each frame and asks the server for nothing, so it shows the same
//! whatever the connection is doing.
//!
//! On a desktop (Spotlight) the page is the title at 34, "4 items · 9.6 GB on this device · 212 GB
//! free" and a 6-tall bar of the space the downloads take of what's theirs and what's free (both
//! left out where the platform can't say how much is free), then a surface row 96 tall for each:
//! its poster, name, quality and size, and at the right where it stands, with the buttons for what
//! can be done about it. A download that is on its way has a *Pause*, which keeps what came for
//! *Resume* to carry on from, as well as *Cancel*.
//!
//! On a phone in portrait (`layout::Size::Compact`) it's the same page at the phone's size: the
//! title, the summary and the bar at the page's 16, then a surface row 100 tall for each with its
//! poster, name, quality and size, where it stands on a line of its own under them (*On this
//! device* with a tick, a bar with how far along and how long it has left, *Paused*, *Couldn't
//! finish*), and two round buttons at the right.

use egui::accesskit::Role;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Rect, RichText, Sense, TextWrapMode, Ui, WidgetInfo, WidgetText, pos2, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_CHECK_CIRCLE, ICON_CLOSE, ICON_DELETE, ICON_DOWNLOAD, ICON_DOWNLOAD_DONE, ICON_ERROR, ICON_PAUSE,
    ICON_PLAY_ARROW, ICON_REFRESH,
};
use jellyfin::models::{BaseItemDto, BaseItemKind, MediaStreamType};

use crate::downloads::{self, DownloadState, Offer};
use crate::i18n::tr;
use crate::item_menu::resume_point;
use crate::layout;
use crate::nav::{NavRequest, Route};
use crate::playback;
use crate::theme::{self, text};
use crate::views::{Page, PageCx};
use crate::widgets::menu::MenuAction;
use crate::widgets::round_button::{self, RoundButton};
use crate::widgets::{backdrop, image, label, progress, state};

/// The round buttons at a row's right end.
const BUTTON: f32 = 36.;
const BUTTON_ICON: f32 = 20.;
const BUTTON_GAP: f32 = 4.;
/// With touch, far enough apart that the targets the buttons grow to don't overlap.
const TOUCH_BUTTON_GAP: f32 = layout::TARGET - BUTTON;
/// A phone's rows: 100 tall, 12 apart, the poster 51 × 76 at 12 in, the name, the quality and size
/// and the state from 14, 38 and 62 down, and round buttons 40 across, a finger's target apart.
const PHONE_ROW_H: f32 = 100.;
const PHONE_ROW_GAP: f32 = 12.;
const PHONE_PAD: f32 = 12.;
const PHONE_TEXT_GAP: f32 = 14.;
const PHONE_LINES: [f32; 3] = [14., 38., 62.];
const PHONE_BUTTON: f32 = 40.;
const PHONE_BUTTON_GAP: f32 = layout::TARGET - PHONE_BUTTON;
/// The tick or the mark before a state's words.
const PHONE_MARK: f32 = 16.;

/// How long a transfer has to have run before its time left is worth saying.
const RATE_AFTER: Duration = Duration::from_secs(3);
/// How long the free space read is kept before the disk is asked again.
const FREE_SPACE_FOR: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct DownloadsPage {
    /// Where each running transfer was when this page first saw it, which its pace is measured
    /// from for the time it has left.
    seen: HashMap<String, (Instant, u64)>,
    /// The free space last read, and when; `None` inside it where the platform can't say.
    free: Option<(Instant, Option<u64>)>,
}

/// What a row asked for this frame.
enum Asked {
    Open(BaseItemDto),
    Play(BaseItemDto),
    Download(Offer, BaseItemDto),
    Pause(BaseItemDto),
    Resume(BaseItemDto),
}

impl Page for DownloadsPage {
    fn title(&self) -> String {
        tr!("downloads-title")
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut PageCx) {
        let entries: Vec<(BaseItemDto, DownloadState)> = cx
            .services
            .downloads
            .entries()
            .map(|(item, state)| (item.clone(), state.clone()))
            .collect();
        if !layout::compact(ui.ctx()) {
            return self.spotlight(ui, cx, &entries);
        }
        self.phone(ui, cx, &entries);
    }
}

/// What a row asked for: the item's page (while online), playing it, or what to do with its
/// download.
fn carry_out(asked: Option<Asked>, cx: &mut PageCx) {
    match asked {
        // An item's page needs the server.
        Some(Asked::Open(_)) if !cx.services.online => {}
        Some(Asked::Open(item)) => cx.nav.push(NavRequest::Push(Route::for_item(&item))),
        Some(Asked::Play(item)) => {
            cx.services.carry_out(
                MenuAction::Play {
                    start: resume_point(&item),
                },
                &item,
            );
        }
        Some(Asked::Download(offer, item)) => cx.services.download(offer, &item),
        Some(Asked::Pause(item)) => cx.services.downloads.pause_item(&item.id),
        Some(Asked::Resume(item)) => cx.services.downloads.resume_item(&item.id),
        None => {}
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

/// Spotlight's rows: 96 tall, 8 apart, from 28 in from the window's sides so a poster lines up with
/// the title's 40.
const SPOT_ROW_H: f32 = 96.;
const SPOT_ROW_GAP: f32 = 8.;
const SPOT_SIDE: f32 = 28.;
/// The widest the page's column gets.
const SPOT_COLUMN: f32 = 1280.;
const SPOT_PAD: f32 = 12.;
/// A poster is 51 × 76, an episode's still 16:9 at the same height.
const SPOT_POSTER: egui::Vec2 = vec2(51., 76.);
const SPOT_TRACK_H: f32 = 6.;
/// The bar of a running download, in its row.
const SPOT_BAR_W: f32 = 200.;

impl DownloadsPage {
    /// The title, what the downloads take and a row each.
    fn spotlight(&mut self, ui: &mut Ui, cx: &mut PageCx, entries: &[(BaseItemDto, DownloadState)]) {
        self.note_transfers(entries);
        let free = self.free_space(cx);
        let wifi = cx.services.downloads.waiting_for_wifi();
        let taken = taken(entries);
        let tokens = theme::tokens_of(ui);
        let mut asked = None;
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Spotlight's bar's room, at the top of the content so it scrolls away with it.
            ui.add_space(layout::bar_room(ui.ctx()));
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 16,
                    bottom: (24. + layout::page_end(ui.ctx())) as i8,
                })
                .show(ui, |ui| {
                    // A wide window keeps the page in a column, so a row's name and its state
                    // aren't a window's width apart.
                    let column = ui.available_width().min(SPOT_COLUMN);
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(vec2(column, 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.;
                            ui.horizontal(|ui| {
                                ui.add_space(40.);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.;
                                    ui.label(label::page_title(ui, tr!("downloads-title")));
                                    if !entries.is_empty() {
                                        ui.label(label::muted(ui, space_summary(entries.len(), taken, free)));
                                    }
                                });
                            });
                            if entries.is_empty() {
                                ui.add_space(24.);
                                return state::icon_message(ui, ICON_DOWNLOAD, &tr!("downloads-empty"));
                            }
                            if let Some(free) = free {
                                ui.add_space(14.);
                                ui.horizontal(|ui| {
                                    ui.add_space(40.);
                                    let (track, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width() - 40., SPOT_TRACK_H),
                                        Sense::hover(),
                                    );
                                    let share = taken as f32 / (taken + free).max(1) as f32;
                                    // A sliver at least, so some space taken shows.
                                    let sliver = if taken > 0 { 6. / track.width().max(1.) } else { 0. };
                                    progress::paint(ui, track, share.max(sliver), tokens.surface_border, tokens.brand);
                                });
                            }
                            ui.add_space(22.);
                            let width = ui.available_width() - 2. * SPOT_SIDE;
                            for (item, state) in entries {
                                let poster = cx.services.downloads.primary_image_path(&item.id);
                                let left = self.time_left(&item.id, state);
                                let shown = SpotShown {
                                    state,
                                    wifi,
                                    left,
                                    width,
                                };
                                let images = &mut cx.services.images;
                                ui.horizontal(|ui| {
                                    ui.add_space(SPOT_SIDE);
                                    if let Some(row_asked) = spotlight_row(ui, images, item, poster.as_deref(), shown) {
                                        asked = Some(row_asked);
                                    }
                                });
                                ui.add_space(SPOT_ROW_GAP);
                            }
                        });
                    });
                });
        });
        backdrop::scroll_edge(ui, &area);
        carry_out(asked, cx);
    }

    /// A phone's page: the title, what the downloads take and its bar, and a row each, all at the
    /// page's 16 under the floating top row.
    fn phone(&mut self, ui: &mut Ui, cx: &mut PageCx, entries: &[(BaseItemDto, DownloadState)]) {
        self.note_transfers(entries);
        let free = self.free_space(cx);
        let wifi = cx.services.downloads.waiting_for_wifi();
        let taken = taken(entries);
        let tokens = theme::tokens_of(ui);
        let side = layout::side(ui.ctx());
        let mut asked = None;
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // The top row's room, in the content so it scrolls away with the page.
            ui.add_space(layout::bar_room(ui.ctx()));
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: side as i8,
                    right: side as i8,
                    top: 8,
                    bottom: (16. + layout::page_end(ui.ctx())) as i8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.;
                    ui.label(label::page_title(ui, tr!("downloads-title")));
                    if entries.is_empty() {
                        ui.add_space(24.);
                        return state::icon_message(ui, ICON_DOWNLOAD, &tr!("downloads-empty"));
                    }
                    ui.label(label::muted(ui, space_summary(entries.len(), taken, free)));
                    ui.spacing_mut().item_spacing.y = 0.;
                    if let Some(free) = free {
                        ui.add_space(10.);
                        let (track, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), SPOT_TRACK_H), Sense::hover());
                        let share = taken as f32 / (taken + free).max(1) as f32;
                        // A sliver at least, so some space taken shows.
                        let sliver = if taken > 0 { 6. / track.width().max(1.) } else { 0. };
                        progress::paint(ui, track, share.max(sliver), tokens.surface_border, tokens.brand);
                    }
                    ui.add_space(22.);
                    let width = ui.available_width();
                    for (item, state) in entries {
                        let poster = cx.services.downloads.primary_image_path(&item.id);
                        let left = self.time_left(&item.id, state);
                        let shown = SpotShown {
                            state,
                            wifi,
                            left,
                            width,
                        };
                        let images = &mut cx.services.images;
                        if let Some(row_asked) = phone_row(ui, images, item, poster.as_deref(), shown) {
                            asked = Some(row_asked);
                        }
                        ui.add_space(PHONE_ROW_GAP);
                    }
                });
        });
        backdrop::scroll_edge(ui, &area);
        carry_out(asked, cx);
    }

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
        let elapsed = since.elapsed();
        let moved = done.checked_sub(*first).filter(|moved| *moved > 0)?;
        if elapsed < RATE_AFTER {
            return None;
        }
        let rate = moved as f64 / elapsed.as_secs_f64();
        Some(Duration::from_secs_f64(total.saturating_sub(*done) as f64 / rate))
    }

    /// The disk's free space, asked again every few seconds rather than every frame.
    fn free_space(&mut self, cx: &mut PageCx) -> Option<u64> {
        match self.free {
            Some((at, free)) if at.elapsed() < FREE_SPACE_FOR => free,
            _ => {
                let free = cx.services.downloads.free_space();
                self.free = Some((Instant::now(), free));
                cx.ctx.request_repaint_after(FREE_SPACE_FOR);
                free
            }
        }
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
            size = downloads::bytes(taken),
            free = downloads::bytes(free)
        ),
        None => tr!("downloads-summary-size", count = count, size = downloads::bytes(taken)),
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

/// What a Spotlight row's right end says of the download, and the buttons it has, rightmost last.
fn spotlight_actions(state: &DownloadState) -> Vec<(MaterialIcon, String, Option<RowAction>)> {
    match state {
        DownloadState::Done { .. } => vec![
            (ICON_PLAY_ARROW, tr!("downloads-action-play"), Some(RowAction::Play)),
            (
                ICON_DELETE.outlined(),
                tr!("downloads-delete"),
                Some(RowAction::Offer(Offer::Remove)),
            ),
        ],
        DownloadState::Failed(_) => vec![
            (
                ICON_REFRESH,
                tr!("downloads-action-retry"),
                Some(RowAction::Offer(Offer::Retry)),
            ),
            (
                ICON_CLOSE,
                tr!("downloads-action-remove-queued"),
                Some(RowAction::Offer(Offer::Cancel)),
            ),
        ],
        DownloadState::Paused => vec![
            (ICON_PLAY_ARROW, tr!("downloads-resume"), Some(RowAction::Resume)),
            (
                ICON_CLOSE,
                tr!("downloads-action-cancel"),
                Some(RowAction::Offer(Offer::Cancel)),
            ),
        ],
        DownloadState::Queued | DownloadState::Downloading { .. } => vec![
            (ICON_PAUSE, tr!("downloads-pause"), Some(RowAction::Pause)),
            (
                ICON_CLOSE,
                tr!("downloads-action-cancel"),
                Some(RowAction::Offer(Offer::Cancel)),
            ),
        ],
    }
}

/// What a Spotlight row's button does, before it knows its item.
#[derive(Clone, Copy)]
enum RowAction {
    Play,
    Offer(Offer),
    Pause,
    Resume,
}

/// How a Spotlight row shows its download.
struct SpotShown<'a> {
    state: &'a DownloadState,
    wifi: bool,
    /// How long a running transfer has left, once it can say.
    left: Option<Duration>,
    width: f32,
}

/// A row's picture in `rect`: the poster saved with the download, which needs no server, or the
/// server's while it's on its way. Spoiler protection leaves an unwatched episode its placeholder:
/// the saved file is the real thumbnail, so it isn't even loaded.
fn row_picture(
    ui: &mut Ui,
    images: &mut crate::images::ImageCache,
    item: &BaseItemDto,
    poster: Option<&std::path::Path>,
    rect: Rect,
) {
    let saved = poster
        .filter(|_| !crate::spoilers::hides(ui.ctx(), item))
        .and_then(|path| images.get_file(path));
    match saved {
        Some(texture) => image::texture(ui, rect, &texture, 6),
        None => {
            let request = item
                .primary_image()
                .map(|req| req.fill_width((2. * rect.width()) as u32));
            image::show_item(ui, images, rect, request.as_ref(), item, 6);
        }
    }
}

/// One download as a surface row (radius `lg`, 96 tall): its picture, name, quality and size, and at
/// the right where it stands.
fn spotlight_row(
    ui: &mut Ui,
    images: &mut crate::images::ImageCache,
    item: &BaseItemDto,
    poster: Option<&std::path::Path>,
    shown: SpotShown,
) -> Option<Asked> {
    let SpotShown {
        state,
        wifi,
        left,
        width,
    } = shown;
    let tokens = theme::tokens_of(ui);
    let title = playback::title(item);
    let (rect, response) = ui.allocate_exact_size(vec2(width, SPOT_ROW_H), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
    ui.painter().rect(
        rect,
        tokens.radius_lg,
        tokens.surface,
        egui::Stroke::new(1., tokens.surface_border),
        egui::StrokeKind::Inside,
    );

    let episode = item.kind == BaseItemKind::Episode;
    let picture = Rect::from_min_size(
        rect.min + vec2(SPOT_PAD, (SPOT_ROW_H - SPOT_POSTER.y) / 2.),
        if episode {
            vec2(SPOT_POSTER.y * 16. / 9., SPOT_POSTER.y)
        } else {
            SPOT_POSTER
        },
    );
    row_picture(ui, images, item, poster, picture);

    // The buttons at the right end, then what the row says to their left.
    let actions = spotlight_actions(state);
    let gap = if layout::touch(ui.ctx()) {
        TOUCH_BUTTON_GAP
    } else {
        BUTTON_GAP
    };
    let mut asked = None;
    let mut center = pos2(rect.right() - SPOT_PAD - BUTTON / 2., rect.center().y);
    for (icon, name, action) in actions.iter().rev() {
        let clicked = RoundButton::icon(*icon, name)
            .size(BUTTON, BUTTON_ICON)
            .tooltip(name)
            .show_at(ui, center, response.id.with(name))
            .clicked();
        if clicked && let Some(action) = action {
            asked = Some(match action {
                RowAction::Play => Asked::Play(item.clone()),
                RowAction::Offer(offer) => Asked::Download(*offer, item.clone()),
                RowAction::Pause => Asked::Pause(item.clone()),
                RowAction::Resume => Asked::Resume(item.clone()),
            });
        }
        center.x -= BUTTON + gap;
    }
    let mut right = center.x + BUTTON / 2. + gap - 12.;
    let sm = text::font(ui, "sm");
    let say = |ui: &Ui, right: f32, line: &str, color| {
        let galley = ui.painter().layout_no_wrap(line.to_owned(), sm.clone(), color);
        let left = right - galley.size().x;
        ui.painter()
            .galley(pos2(left, rect.center().y - galley.size().y / 2.), galley, color);
        left
    };
    let failed = matches!(state, DownloadState::Failed(_));
    match state {
        DownloadState::Done { .. } => {
            let left = say(ui, right, &tr!("downloads-on-device"), tokens.ink_muted);
            round_button::glyph(
                ui,
                pos2(left - 14., rect.center().y),
                ICON_DOWNLOAD_DONE,
                20.,
                tokens.success,
            );
            right = left - 28.;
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
            let text_left = say(ui, right, &line, tokens.ink_muted);
            let bar = Rect::from_min_size(
                pos2(text_left - 12. - SPOT_BAR_W, rect.center().y - 2.),
                vec2(SPOT_BAR_W, 4.),
            );
            progress::paint(ui, bar, share.unwrap_or(0.), tokens.surface_border, tokens.brand);
            right = bar.left() - 16.;
        }
        DownloadState::Queued | DownloadState::Paused => {
            let (line, _) = status(state, wifi);
            right = say(ui, right, &line, tokens.ink_muted) - 16.;
        }
        DownloadState::Failed(_) => {}
    }

    // The name and, under it, the quality and size (or why it failed), in what the right end
    // leaves.
    let text_left = picture.right() + 16.;
    let text_w = (right - text_left).max(0.);
    let line = |text: String, size: &str, color| {
        WidgetText::from(RichText::new(text).font(text::font(ui, size)).color(color)).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            text_w,
            egui::TextStyle::Body,
        )
    };
    let heading = line(title.clone(), "base", tokens.ink);
    let detail = if failed {
        line(status(state, wifi).0, "sm", tokens.danger)
    } else {
        line(quality_and_size(item, state), "sm", tokens.ink_muted)
    };
    let block_h = heading.size().y + 5. + detail.size().y;
    let y = rect.center().y - block_h / 2.;
    ui.painter().galley(pos2(text_left, y), heading.clone(), tokens.ink);
    ui.painter()
        .galley(pos2(text_left, y + heading.size().y + 5.), detail, tokens.ink_muted);

    if asked.is_none() && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        asked = Some(Asked::Open(item.clone()));
    }
    asked
}

/// One download as a phone's surface row (radius `lg`, 100 tall): its poster, name, quality and
/// size, where it stands on a line under them, and its two round buttons at the right.
fn phone_row(
    ui: &mut Ui,
    images: &mut crate::images::ImageCache,
    item: &BaseItemDto,
    poster: Option<&std::path::Path>,
    shown: SpotShown,
) -> Option<Asked> {
    let SpotShown {
        state,
        wifi,
        left,
        width,
    } = shown;
    let tokens = theme::tokens_of(ui);
    let title = playback::title(item);
    let (rect, response) = ui.allocate_exact_size(vec2(width, PHONE_ROW_H), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &title));
    ui.painter().rect(
        rect,
        tokens.radius_lg,
        tokens.surface,
        egui::Stroke::new(1., tokens.surface_border),
        egui::StrokeKind::Inside,
    );
    let picture = Rect::from_min_size(rect.min + vec2(PHONE_PAD, PHONE_PAD), SPOT_POSTER);
    row_picture(ui, images, item, poster, picture);

    // The buttons at the right end, then the words in what they leave.
    let mut asked = None;
    let mut center = pos2(rect.right() - PHONE_PAD - PHONE_BUTTON / 2., rect.center().y);
    for (icon, name, action) in spotlight_actions(state).iter().rev() {
        let clicked = RoundButton::icon(*icon, name)
            .size(PHONE_BUTTON, BUTTON_ICON)
            .framed()
            .tooltip(name)
            .show_at(ui, center, response.id.with(name))
            .clicked();
        if clicked && let Some(action) = action {
            asked = Some(match action {
                RowAction::Play => Asked::Play(item.clone()),
                RowAction::Offer(offer) => Asked::Download(*offer, item.clone()),
                RowAction::Pause => Asked::Pause(item.clone()),
                RowAction::Resume => Asked::Resume(item.clone()),
            });
        }
        center.x -= PHONE_BUTTON + PHONE_BUTTON_GAP;
    }
    let text_left = picture.right() + PHONE_TEXT_GAP;
    let text_right = center.x + PHONE_BUTTON / 2. + PHONE_BUTTON_GAP - 12.;
    let text_w = (text_right - text_left).max(0.);
    let line = |text: String, size: &str, color| {
        WidgetText::from(RichText::new(text).font(text::font(ui, size)).color(color)).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            text_w,
            egui::TextStyle::Body,
        )
    };
    let [name_y, detail_y, state_y] = PHONE_LINES.map(|y| rect.top() + y);
    let heading = line(title.clone(), "base", tokens.ink);
    ui.painter().galley(pos2(text_left, name_y), heading, tokens.ink);
    let detail = line(quality_and_size(item, state), "sm", tokens.ink_muted);
    ui.painter().galley(pos2(text_left, detail_y), detail, tokens.ink_muted);

    // Where it stands: a tick or a mark before a word, or the transfer's bar and how far along.
    let marked = |ui: &Ui, icon: MaterialIcon, words: String, color| {
        let galley = line(words, "sm", color);
        let mid = state_y + galley.size().y / 2.;
        round_button::glyph(ui, pos2(text_left + PHONE_MARK / 2., mid), icon, PHONE_MARK, color);
        ui.painter()
            .galley(pos2(text_left + PHONE_MARK + 6., state_y), galley, color);
    };
    match state {
        DownloadState::Done { .. } => marked(ui, ICON_CHECK_CIRCLE, tr!("downloads-on-device"), tokens.success),
        DownloadState::Failed(_) => marked(ui, ICON_ERROR, tr!("downloads-failed-short"), tokens.danger),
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
            let note = line(note, "xs", tokens.ink_muted);
            let mid = state_y + note.size().y / 2.;
            let bar_w = (text_w - note.size().x - 8.).max(0.);
            let bar = Rect::from_min_size(pos2(text_left, mid - 2.), vec2(bar_w, 4.));
            progress::paint(ui, bar, share.unwrap_or(0.), tokens.surface_border, tokens.brand);
            ui.painter()
                .galley(pos2(text_right - note.size().x, state_y), note, tokens.ink_muted);
        }
        DownloadState::Queued | DownloadState::Paused => {
            let words = line(status(state, wifi).0, "sm", tokens.ink_muted);
            ui.painter().galley(pos2(text_left, state_y), words, tokens.ink_muted);
        }
    }

    // Why it failed is the row's tooltip; the line only says it didn't finish.
    let response = match state {
        DownloadState::Failed(message) => response.on_hover_text(message),
        _ => response,
    };
    if asked.is_none() && response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        asked = Some(Asked::Open(item.clone()));
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(status(&DownloadState::Queued, false).0, "Waiting to download");
        assert_eq!(status(&DownloadState::Queued, true).0, "Waiting for Wi-Fi");
    }
}
