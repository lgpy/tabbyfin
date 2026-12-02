//! The item page's header on a phone in portrait (`layout::Size::Compact`): the backdrop fading
//! into the window's gradient, the poster (or an episode's still), and beside it the title with
//! its actions, the meta lines, the synopsis and the tags; then the version picker under it.
//! Spotlight's desktop page heads every item kind with its own hero (`super::spotlight` and
//! `super::series`), so this is the phone's alone.
//!
//! Playing the item is the one `brand` button (`button::brand_icon_wide`); every other action is a
//! `button::quiet_icon` square, Watched and Favorite among them as toggles that turn `brand`
//! when on.

use egui::text::LayoutJob;
use egui::{Align, FontId, Layout, Rect, Response, Sense, TextFormat, Ui, UiBuilder, pos2, vec2};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_DOWNLOAD, ICON_DOWNLOAD_DONE, ICON_DOWNLOADING, ICON_ERROR, ICON_MORE_HORIZ, ICON_MOVIE, ICON_OPEN_IN_NEW,
    ICON_PLAY_ARROW, ICON_REPLAY, ICON_SHUFFLE, ICON_STAR,
};
use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, MediaSourceInfo};

use super::{
    Asked, COMPACT_PICKER_H, COMPACT_PICKER_LABEL_W, DETAIL_POSTER_H, DETAIL_POSTER_W, DETAIL_STILL_H, Fills,
    ItemAction, ItemData, PICKER_H, PICKER_LABEL_W, PICKER_W, PICKERS, compact,
};
use crate::browse::Position;
use crate::downloads::{self, DownloadState, Downloads};
use crate::i18n::tr;
use crate::images::ImageCache;
use crate::layout;
use crate::theme::{self, text};
use crate::views::UnderBar;
use crate::widgets::focus;
use crate::widgets::text::{poster_image, timestamp};
use crate::widgets::{backdrop, label, select};

/// The header: the backdrop with its fade, the poster, and the item's title, actions and text.
/// Returns its rectangle, for the cursor scrolling back to the actions.
///
/// In the shell the backdrop runs up behind the top bar (`under_bar`), scrolling with the page;
/// without one (the UI tests) it starts at the page's top.
#[allow(clippy::too_many_arguments)]
pub(super) fn header(
    ui: &mut Ui,
    data: &ItemData,
    actions: &[ItemAction],
    selected: Option<Position>,
    fills: &Fills,
    download: &DownloadLook,
    images: &mut ImageCache,
    under_bar: Option<&UnderBar>,
    overview_open: bool,
    asked: &mut Asked,
) -> Rect {
    // A phone in portrait has a header of its own: beside the poster the title would be a few
    // letters wide. A desktop's page heads every kind with Spotlight's hero, so this is all the
    // classic header that's left.
    debug_assert!(
        layout::compact(ui.ctx()),
        "the desktop heads items with Spotlight's hero"
    );
    compact::header(
        ui,
        data,
        actions,
        selected,
        fills,
        download,
        images,
        under_bar,
        overview_open,
        asked,
    )
}

/// The header's picture and its size: the item's poster, or for an episode its own still in a
/// wide frame (an episode's image is a screen grab, which a tall poster would crop), and its
/// series' poster when it has no image of its own.
pub(super) fn header_image(item: &BaseItemDto) -> (Option<ImageRequest>, egui::Vec2) {
    let poster = vec2(DETAIL_POSTER_W, DETAIL_POSTER_H);
    if item.kind != BaseItemKind::Episode {
        return (item.primary_image(), poster);
    }
    match item.image(ImageType::Primary) {
        // A tall image is a poster after all, and goes in the poster's frame.
        Some(own) => match item.primary_image_aspect_ratio {
            Some(ratio) if ratio < 1. => (Some(own), poster),
            // Episode stills are 16:9 when the server doesn't say.
            ratio => {
                let ratio = ratio.unwrap_or(16. / 9.).clamp(1., 2.4) as f32;
                (Some(own), vec2(DETAIL_STILL_H * ratio, DETAIL_STILL_H))
            }
        },
        None => (poster_image(item), poster),
    }
}

/// The meta line (`meta_line`) at `sm` in `color`. The text font has no ★, so the rating's star
/// is drawn from the icon font.
pub(super) fn meta_job(ui: &Ui, meta: &str, color: egui::Color32) -> LayoutJob {
    let font = text::font(ui, "sm");
    let mut job = LayoutJob::default();
    let format = |font_id| TextFormat {
        font_id,
        color,
        valign: Align::Center,
        ..Default::default()
    };
    for (index, part) in meta.split('★').enumerate() {
        if index > 0 {
            job.append(
                ICON_STAR.codepoint,
                0.,
                format(FontId::new(font.size, ICON_STAR.font_family())),
            );
        }
        job.append(part, 0., format(font.clone()));
    }
    job
}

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
            tooltip: tr!("item-resume-from", time = timestamp(position.into())),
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
    /// Its name under a phone's round button.
    pub short: String,
    /// Drawn as a toggle that's on once the file is here, so the button reads like Watched.
    pub on: Option<bool>,
    /// How much of the file has come, while it's on its way (0 while it waits its turn).
    pub progress: Option<f32>,
}

/// The Download button for `item`. A series or season counts its episodes: the click always
/// queues the ones that aren't here yet.
pub(super) fn download_look(downloads: &Downloads, item: &BaseItemDto) -> DownloadLook {
    let look = |icon, tooltip: String, short: &str, on, progress| DownloadLook {
        icon,
        tooltip,
        short: short.to_owned(),
        on,
        progress,
    };
    if let Some(children) = downloads.children_progress(item) {
        return if children.pending > 0 {
            look(
                ICON_DOWNLOADING,
                tr!("item-downloading-episodes", count = children.pending),
                &tr!("item-downloading"),
                None,
                None,
            )
        } else if children.done > 0 {
            look(
                ICON_DOWNLOAD_DONE,
                tr!("item-downloaded-rest", count = children.done),
                &tr!("item-downloaded"),
                Some(true),
                None,
            )
        } else {
            look(
                ICON_DOWNLOAD,
                tr!("item-download-all-episodes"),
                &tr!("item-download"),
                Some(false),
                None,
            )
        };
    }
    match downloads.state(&item.id) {
        None => look(
            ICON_DOWNLOAD,
            tr!("item-download"),
            &tr!("item-download"),
            Some(false),
            None,
        ),
        Some(DownloadState::Queued | DownloadState::Paused) => look(
            ICON_DOWNLOADING,
            tr!("item-waiting-to-download"),
            &tr!("item-waiting"),
            None,
            Some(0.),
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
                Some(share.unwrap_or(0.)),
            )
        }
        Some(DownloadState::Done { size }) => look(
            ICON_DOWNLOAD_DONE,
            tr!("item-downloaded-size", size = downloads::bytes(size)),
            &tr!("item-downloaded"),
            Some(true),
            None,
        ),
        Some(DownloadState::Failed(message)) => look(
            ICON_ERROR.outlined(),
            tr!("item-download-failed", message = message.as_str()),
            &tr!("item-retry"),
            None,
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

/// Fades the backdrop image into the page at its bottom: into the window's backdrop at that
/// height, so the picture melts into the gradient rather than ending on a flat band of colour.
/// A soft wash of the window's colour over the picture behind the top bar, so the bar's thin
/// icons and title read on any backdrop, bright or dark: strong at the window's top, still
/// [`WASH_UNDER_BAR`] at the bar's bottom, then gone [`WASH_TAIL`] points lower. It stays with
/// the bar as the page scrolls, and over the plain backdrop it's the backdrop's own colour, so
/// it only shows on the picture.
pub(super) fn bar_wash(ui: &Ui, bar: Rect) -> [egui::Shape; 2] {
    let (window, tokens) = (ui.ctx().content_rect(), theme::tokens_of(ui));
    let tail = Rect::from_min_size(bar.left_bottom(), vec2(bar.width(), WASH_TAIL));
    [
        backdrop::wash(bar, window, WASH_TOP, WASH_UNDER_BAR, tokens),
        backdrop::wash(tail, window, WASH_UNDER_BAR, 0., tokens),
    ]
}

/// [`bar_wash`]'s opacity at the window's top edge.
const WASH_TOP: f32 = 0.85;
/// [`bar_wash`]'s opacity at the bar's bottom edge.
const WASH_UNDER_BAR: f32 = 0.6;
/// How far below the bar [`bar_wash`] fades out.
const WASH_TAIL: f32 = 64.;
