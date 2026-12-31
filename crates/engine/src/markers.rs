//! Localized labels for the UI-independent chapters and skippable segments in `tabbyfin-core`.

pub use tabbyfin_core::markers::{
    Chapter, Segment, SegmentKind, auto_skippable, chapters, current_chapter, from_chapters, from_server, next_chapter,
    prev_chapter, skippable,
};

use crate::i18n::tr;

/// The skip button's label.
pub fn skip_label(kind: SegmentKind) -> String {
    match kind {
        SegmentKind::Intro => tr!("player-skip-intro"),
        SegmentKind::Recap => tr!("player-skip-recap"),
        SegmentKind::Preview => tr!("player-skip-preview"),
        SegmentKind::Commercial => tr!("player-skip-ad"),
        SegmentKind::Outro => tr!("player-skip-credits"),
    }
}

/// The skip notice's words: "Skipped intro".
pub fn skipped_label(kind: SegmentKind) -> String {
    match kind {
        SegmentKind::Intro => tr!("player-skipped-intro"),
        SegmentKind::Recap => tr!("player-skipped-recap"),
        SegmentKind::Preview => tr!("player-skipped-preview"),
        SegmentKind::Commercial => tr!("player-skipped-ad"),
        SegmentKind::Outro => tr!("player-skipped-credits"),
    }
}
