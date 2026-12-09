//! The item page's shared pieces: how each action looks ([`action_look`]), how a download
//! stands ([`download_look`]), the version picker's label ([`version_label`]), and the frosted
//! round buttons over a hero's picture ([`frosted_round`]).
//!
//! A phone's header is `compact.rs`'s, and Spotlight's is `spotlight.rs`'s and `series.rs`'s, so
//! there's no single header here any more. The egui version's pickers row is now
//! `widgets::select::menu` at the same place.

use jellyfin::models::{BaseItemDto, MediaSourceInfo};
use rune::El;

use super::ItemAction;
use crate::downloads::{self, DownloadState, Downloads};
use crate::i18n::tr;
use crate::theme::Tokens;
use crate::widgets::focus;
use crate::widgets::round_button;

/// The glyphs of the header's buttons (Material Symbols codepoints).
pub(super) const GLYPH_PLAY: &str = "\u{e037}";
pub(super) const GLYPH_REPLAY: &str = "\u{e042}";
pub(super) const GLYPH_SHUFFLE: &str = "\u{e043}";
pub(super) const GLYPH_MOVIE: &str = "\u{e04a}";
pub(super) const GLYPH_OPEN_IN_NEW: &str = "\u{e89e}";
pub(super) const GLYPH_MORE: &str = "\u{e5d3}";
pub(super) const GLYPH_DOWNLOAD: &str = "\u{f090}";
pub(super) const GLYPH_DOWNLOADED: &str = "\u{f0be}";
pub(super) const GLYPH_ERROR: &str = "\u{e000}";
pub(super) const GLYPH_CHECK: &str = "\u{e668}";
pub(super) const GLYPH_CHECK_CIRCLE: &str = "\u{f0be}";
pub(super) const GLYPH_FAVORITE: &str = "\u{e87e}";

/// What an action button shows: its icon, its tooltip, and the label playing it carries.
pub(super) struct ActionLook {
    pub glyph: &'static str,
    pub filled: bool,
    pub tooltip: String,
    pub label: Option<String>,
    pub primary: bool,
}

pub(super) fn action_look(action: ItemAction, item: &BaseItemDto, episode: Option<&str>) -> ActionLook {
    match action {
        ItemAction::Resume(position) => ActionLook {
            glyph: GLYPH_PLAY,
            filled: true,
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
            glyph: GLYPH_REPLAY,
            filled: true,
            tooltip: tr!("item-play-from-beginning"),
            label: None,
            primary: false,
        },
        ItemAction::Play => ActionLook {
            glyph: GLYPH_PLAY,
            filled: true,
            tooltip: tr!("item-play"),
            label: Some(match episode {
                Some(episode) => tr!("item-play-episode", episode = episode),
                None => tr!("item-play"),
            }),
            primary: true,
        },
        ItemAction::PlayAll => ActionLook {
            glyph: GLYPH_PLAY,
            filled: true,
            tooltip: tr!("item-play-all"),
            label: Some(tr!("item-play-all")),
            primary: true,
        },
        ItemAction::Shuffle => ActionLook {
            glyph: GLYPH_SHUFFLE,
            filled: true,
            tooltip: tr!("item-shuffle"),
            label: None,
            primary: false,
        },
        ItemAction::Trailer => ActionLook {
            glyph: if item.local_trailer_count.unwrap_or(0) > 0 {
                GLYPH_MOVIE
            } else {
                GLYPH_OPEN_IN_NEW
            },
            filled: true,
            tooltip: tr!("item-trailer"),
            label: None,
            primary: false,
        },
        ItemAction::More => ActionLook {
            glyph: GLYPH_MORE,
            filled: true,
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
            glyph: GLYPH_MORE,
            filled: true,
            tooltip: String::new(),
            label: None,
            primary: false,
        },
    }
}

/// How the Download button looks, from where the item's download stands.
pub(super) struct DownloadLook {
    pub glyph: &'static str,
    pub filled: bool,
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
    let look = |glyph, filled, tooltip: String, short: &str, on| DownloadLook {
        glyph,
        filled,
        tooltip,
        short: short.to_owned(),
        on,
    };
    if let Some(children) = downloads.children_progress(item) {
        return if children.pending > 0 {
            look(
                GLYPH_DOWNLOAD,
                false,
                tr!("item-downloading-episodes", count = children.pending),
                &tr!("item-downloading"),
                None,
            )
        } else if children.done > 0 {
            look(
                GLYPH_DOWNLOADED,
                true,
                tr!("item-downloaded-rest", count = children.done),
                &tr!("item-downloaded"),
                Some(true),
            )
        } else {
            look(
                GLYPH_DOWNLOAD,
                true,
                tr!("item-download-all-episodes"),
                &tr!("item-download"),
                Some(false),
            )
        };
    }
    match downloads.state(&item.id) {
        None => look(
            GLYPH_DOWNLOAD,
            true,
            tr!("item-download"),
            &tr!("item-download"),
            Some(false),
        ),
        Some(DownloadState::Queued | DownloadState::Paused) => look(
            GLYPH_DOWNLOAD,
            false,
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
                GLYPH_DOWNLOAD,
                false,
                tr!("item-downloading-progress", progress = so_far.as_str()),
                &so_far,
                None,
            )
        }
        Some(DownloadState::Done { size }) => look(
            GLYPH_DOWNLOADED,
            true,
            tr!("item-downloaded-size", size = downloads::bytes(size)),
            &tr!("item-downloaded"),
            Some(true),
        ),
        Some(DownloadState::Failed(message)) => look(
            GLYPH_ERROR,
            false,
            tr!("item-download-failed", message = message.as_str()),
            &tr!("item-retry"),
            None,
        ),
    }
}

/// A version's name in the picker: the name the server gave it, or its number.
pub(super) fn version_label(source: &MediaSourceInfo, index: usize) -> String {
    source
        .name
        .clone()
        .unwrap_or_else(|| tr!("item-version-number", number = (index + 1)))
}

/// A frosted round button over a picture: `size` across with its icon at `icon_size`, frosted
/// with a `surface_border` outline at rest (the hero's round toggles). `on` makes it a toggle
/// (its glyph filled, in brand). The caller chains its press; `ringed` draws the cursor's ring.
#[allow(clippy::too_many_arguments)]
pub(super) fn frosted_round(
    glyph: &str,
    filled: bool,
    label: &str,
    size: f32,
    icon_size: f32,
    on: Option<bool>,
    ringed: bool,
    tokens: &Tokens,
) -> El {
    let toggled = on == Some(true);
    let ink = if toggled { tokens.brand } else { tokens.ink };
    let mut button = rune::el()
        .key("item-round")
        .size(size, size)
        .radius(size / 2.)
        .fill(tokens.surface.alpha(0.82))
        .hover(tokens.surface)
        .border(1., tokens.surface_border)
        .center()
        .role("button")
        .label(label.to_owned())
        .focusable(false)
        .child(round_button::glyph(glyph, icon_size, ink, filled || toggled));
    if ringed {
        button = button.border(focus::WIDTH, tokens.brand);
    }
    button
}
