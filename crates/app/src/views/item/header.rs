//! The item page's shared pieces: how each action looks ([`action_look`]), how a download
//! stands ([`download_look`]), and the version picker's row under Spotlight's hero.
//!
//! A phone's header is `compact.rs`'s, and Spotlight's is `spotlight.rs`'s and `series.rs`'s, so
//! there's no single header here any more.

use egui::{Align, Layout, Rect, Response, Sense, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_DOWNLOAD, ICON_DOWNLOAD_DONE, ICON_DOWNLOADING, ICON_ERROR, ICON_MORE_HORIZ, ICON_MOVIE, ICON_OPEN_IN_NEW,
    ICON_PLAY_ARROW, ICON_REPLAY, ICON_SHUFFLE,
};
use jellyfin::models::{BaseItemDto, MediaSourceInfo};

use super::{
    Asked, COMPACT_PICKER_H, COMPACT_PICKER_LABEL_W, ItemAction, ItemData, PICKER_H, PICKER_LABEL_W, PICKER_W, PICKERS,
};
use crate::browse::Position;
use crate::downloads::{self, DownloadState, Downloads};
use crate::i18n::tr;
use crate::layout;
use crate::widgets::focus;
use crate::widgets::{label, select};

/// What an action button shows: its icon, its tooltip, and the label playing it carries.
pub(super) struct ActionLook {
    pub icon: MaterialIcon,
    pub tooltip: String,
    pub label: Option<String>,
    pub primary: bool,
}

pub(super) fn action_look(action: ItemAction, item: &BaseItemDto, episode: Option<&str>) -> ActionLook {
    match action {
        ItemAction::Resume(position) => ActionLook {
            icon: ICON_PLAY_ARROW,
            tooltip: tr!(
                "item-resume-from",
                time = crate::widgets::text::timestamp(position.into())
            ),
            label: Some(match episode {
                Some(episode) => tr!("item-resume-episode", episode = episode),
                None => tr!("item-resume"),
            }),
            primary: true,
        },
        ItemAction::PlayFromStart => ActionLook {
            icon: ICON_REPLAY,
            tooltip: tr!("item-play-from-beginning"),
            label: None,
            primary: false,
        },
        ItemAction::Play => ActionLook {
            icon: ICON_PLAY_ARROW,
            tooltip: tr!("item-play"),
            label: Some(match episode {
                Some(episode) => tr!("item-play-episode", episode = episode),
                None => tr!("item-play"),
            }),
            primary: true,
        },
        ItemAction::PlayAll => ActionLook {
            icon: ICON_PLAY_ARROW,
            tooltip: tr!("item-play-all"),
            label: Some(tr!("item-play-all")),
            primary: true,
        },
        ItemAction::Shuffle => ActionLook {
            icon: ICON_SHUFFLE,
            tooltip: tr!("item-shuffle"),
            label: None,
            primary: false,
        },
        ItemAction::Trailer => ActionLook {
            icon: if item.local_trailer_count.unwrap_or(0) > 0 {
                ICON_MOVIE
            } else {
                ICON_OPEN_IN_NEW
            },
            tooltip: tr!("item-trailer"),
            label: None,
            primary: false,
        },
        ItemAction::More => ActionLook {
            icon: ICON_MORE_HORIZ,
            tooltip: tr!("item-more"),
            label: None,
            primary: false,
        },
        // Drawn as toggles, which take their icon from the item's state, and the More menu's
        // entries, which have their own icons.
        ItemAction::TogglePlayed
        | ItemAction::ToggleFavorite
        | ItemAction::Download
        | ItemAction::AddToPlaylist
        | ItemAction::SearchSubtitles
        | ItemAction::SyncSubtitles
        | ItemAction::MediaInfo
        | ItemAction::EditPlaylist
        | ItemAction::DeletePlaylist => ActionLook {
            icon: ICON_MORE_HORIZ,
            tooltip: String::new(),
            label: None,
            primary: false,
        },
    }
}

/// How the Download button looks, from where the item's download stands.
pub(super) struct DownloadLook {
    pub icon: MaterialIcon,
    /// What it is now and what a click does, as its tooltip and AccessKit name.
    pub tooltip: String,
    /// Its name on the More sheet's row.
    pub short: String,
    /// Drawn as a toggle that's on once the file is here, so the row reads like Watched.
    pub on: Option<bool>,
}

/// The Download button for `item`. A series or season counts its episodes: the click always
/// queues the ones that aren't here yet.
pub(super) fn download_look(downloads: &Downloads, item: &BaseItemDto) -> DownloadLook {
    let look = |icon, tooltip: String, short: &str, on| DownloadLook {
        icon,
        tooltip,
        short: short.to_owned(),
        on,
    };
    if let Some(children) = downloads.children_progress(item) {
        return if children.pending > 0 {
            look(
                ICON_DOWNLOADING,
                tr!("item-downloading-episodes", count = children.pending),
                &tr!("item-downloading"),
                None,
            )
        } else if children.done > 0 {
            look(
                ICON_DOWNLOAD_DONE,
                tr!("item-downloaded-rest", count = children.done),
                &tr!("item-downloaded"),
                Some(true),
            )
        } else {
            look(
                ICON_DOWNLOAD,
                tr!("item-download-all-episodes"),
                &tr!("item-download"),
                Some(false),
            )
        };
    }
    match downloads.state(&item.id) {
        None => look(ICON_DOWNLOAD, tr!("item-download"), &tr!("item-download"), Some(false)),
        Some(DownloadState::Queued | DownloadState::Paused) => look(
            ICON_DOWNLOADING,
            tr!("item-waiting-to-download"),
            &tr!("item-waiting"),
            None,
        ),
        Some(DownloadState::Downloading { done, total }) => {
            let share = total.filter(|&total| total > 0).map(|total| done as f32 / total as f32);
            let so_far = match share {
                Some(share) => format!("{:.0}%", share * 100.),
                None => downloads::bytes(done),
            };
            look(
                ICON_DOWNLOADING,
                tr!("item-downloading-progress", progress = so_far.as_str()),
                &so_far,
                None,
            )
        }
        Some(DownloadState::Done { size }) => look(
            ICON_DOWNLOAD_DONE,
            tr!("item-downloaded-size", size = downloads::bytes(size)),
            &tr!("item-downloaded"),
            Some(true),
        ),
        Some(DownloadState::Failed(message)) => look(
            ICON_ERROR.outlined(),
            tr!("item-download-failed", message = message.as_str()),
            &tr!("item-retry"),
            None,
        ),
    }
}

/// The version label's column and the picker, when the item has more than one version.
pub(super) fn pickers_row(
    ui: &mut Ui,
    data: &ItemData,
    selected: Option<Position>,
    version: usize,
    frosted: bool,
    asked: &mut Asked,
) -> Rect {
    let top = ui.cursor().min;
    let sources = &data.item.media_sources;
    let current = version.min(sources.len() - 1);
    // A phone's picker runs across the rest of the row, as tall as a finger.
    let compact = layout::compact(ui.ctx());
    let (label_w, height) = if compact {
        (COMPACT_PICKER_LABEL_W, COMPACT_PICKER_H)
    } else {
        (PICKER_LABEL_W, PICKER_H)
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if compact { 0. } else { 16. };
        let (cell, _) = ui.allocate_exact_size(vec2(label_w, height), Sense::hover());
        let mut cell = ui.new_child(
            UiBuilder::new()
                .max_rect(cell)
                .layout(Layout::left_to_right(Align::Center)),
        );
        let version_text = label::muted(&cell, tr!("item-version"));
        cell.label(version_text);
        let ringed = selected
            == Some(Position {
                section: PICKERS,
                index: 0,
            });
        let name = version_label(&sources[current], current);
        let width = if compact { ui.available_width() } else { PICKER_W };
        let response = picker(ui, &name, ringed, vec2(width, height), frosted);
        asked.version_picker = Some(response);
    });
    Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().min.y))
}

/// The version select (`widgets::select`), with the cursor's ring round it. Clicking it opens
/// the list of versions; the keyboard changes the choice on the cursor instead. `frosted` is
/// the item page's, over its hero's picture.
fn picker(ui: &mut Ui, name: &str, ringed: bool, size: egui::Vec2, frosted: bool) -> Response {
    // No wider than what's left of the row.
    let size = vec2(size.x.min(ui.available_width()), size.y);
    let label = tr!("item-version");
    let response = match frosted {
        true => select::frosted(ui, size, name, &label, false),
        false => select::button(ui, size, name, &label, false),
    };
    if ringed {
        focus::ring_widget(ui, &response);
    }
    response
}

pub(super) fn version_label(source: &MediaSourceInfo, index: usize) -> String {
    source
        .name
        .clone()
        .unwrap_or_else(|| tr!("item-version-number", number = (index + 1)))
}
