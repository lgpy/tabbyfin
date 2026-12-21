//! Chapters and skippable segments (intro, recap, credits…) of the playing item.
//!
//! Segments come from the server's segment provider plugins. Without any, they're guessed from
//! chapter names, which many releases set ("Intro", "Opening", "OP", "Credits", "ED"…). This
//! module is UI-independent; shells own the localized skip-button and skip-notice labels.

use std::time::Duration;

use jellyfin::models::{ChapterInfo, MediaSegmentDto, MediaSegmentType};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub start: Duration,
    pub name: Option<String>,
    /// The chapter's image, fetched by its position in the server's list (`index`).
    pub image_tag: Option<String>,
    pub index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Intro,
    Recap,
    Preview,
    Commercial,
    /// Credits: where the next episode is offered.
    Outro,
}

/// What the player does when a segment starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkipAction {
    /// Offer a button to skip it.
    Ask,
    /// Skip it as it starts, with a notice that can undo it.
    Skip,
    /// Leave it alone.
    Off,
}

/// The [`SkipAction`] for each kind of segment; `None` means the kind's default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkipActions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recap: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commercial: Option<SkipAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outro: Option<SkipAction>,
}

impl SkipActions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// What to do at a `kind` segment. Credits default to Off: the up-next card is what
    /// they offer, not a skip button.
    pub fn get(&self, kind: SegmentKind) -> SkipAction {
        self.setting(kind).unwrap_or_else(|| Self::default_for(kind))
    }

    pub fn default_for(kind: SegmentKind) -> SkipAction {
        match kind {
            SegmentKind::Outro => SkipAction::Off,
            _ => SkipAction::Ask,
        }
    }

    pub fn setting(&self, kind: SegmentKind) -> Option<SkipAction> {
        *self.slot_ref(kind)
    }

    pub fn set(&mut self, kind: SegmentKind, action: Option<SkipAction>) {
        *self.slot(kind) = action;
    }

    fn slot_ref(&self, kind: SegmentKind) -> &Option<SkipAction> {
        match kind {
            SegmentKind::Intro => &self.intro,
            SegmentKind::Recap => &self.recap,
            SegmentKind::Preview => &self.preview,
            SegmentKind::Commercial => &self.commercial,
            SegmentKind::Outro => &self.outro,
        }
    }

    fn slot(&mut self, kind: SegmentKind) -> &mut Option<SkipAction> {
        match kind {
            SegmentKind::Intro => &mut self.intro,
            SegmentKind::Recap => &mut self.recap,
            SegmentKind::Preview => &mut self.preview,
            SegmentKind::Commercial => &mut self.commercial,
            SegmentKind::Outro => &mut self.outro,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub kind: SegmentKind,
    pub start: Duration,
    pub end: Duration,
}

pub fn chapters(chapters: &[ChapterInfo]) -> Vec<Chapter> {
    let mut chapters: Vec<Chapter> = chapters
        .iter()
        .enumerate()
        .map(|(index, c)| Chapter {
            start: c.start_position_ticks.into(),
            name: c.name.clone().filter(|n| !n.trim().is_empty()),
            image_tag: c.image_tag.clone(),
            index,
        })
        .collect();
    chapters.sort_by_key(|c| c.start);
    chapters
}

pub fn from_server(segments: &[MediaSegmentDto]) -> Vec<Segment> {
    segments
        .iter()
        .filter_map(|s| {
            let kind = match s.kind {
                MediaSegmentType::Intro => SegmentKind::Intro,
                MediaSegmentType::Recap => SegmentKind::Recap,
                MediaSegmentType::Preview => SegmentKind::Preview,
                MediaSegmentType::Commercial => SegmentKind::Commercial,
                MediaSegmentType::Outro => SegmentKind::Outro,
                MediaSegmentType::Unknown | MediaSegmentType::Other => return None,
            };
            let (start, end): (Duration, Duration) = (s.start_ticks.into(), s.end_ticks.into());
            (end > start).then_some(Segment { kind, start, end })
        })
        .collect()
}

/// Segments guessed from chapter names. Each runs to the next chapter, or to `runtime` for
/// the last one.
pub fn from_chapters(chapters: &[Chapter], runtime: Option<Duration>) -> Vec<Segment> {
    chapters
        .iter()
        .enumerate()
        .filter_map(|(i, chapter)| {
            let kind = kind_for_name(chapter.name.as_deref()?)?;
            let end = chapters.get(i + 1).map(|next| next.start).or(runtime)?;
            (end > chapter.start).then_some(Segment {
                kind,
                start: chapter.start,
                end,
            })
        })
        .collect()
}

fn kind_for_name(name: &str) -> Option<SegmentKind> {
    let name = name.trim().to_lowercase();
    // The first word, so "Opening Credits" and "OP - Song Title" count but "Operation" doesn't.
    let first = name.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
    match first {
        "intro" | "opening" | "op" => Some(SegmentKind::Intro),
        "recap" | "previously" => Some(SegmentKind::Recap),
        "preview" => Some(SegmentKind::Preview),
        "next" if name.starts_with("next episode") => Some(SegmentKind::Preview),
        "credits" | "ending" | "ed" | "outro" => Some(SegmentKind::Outro),
        "end" if name.starts_with("end credits") => Some(SegmentKind::Outro),
        _ => None,
    }
}

/// The segment at `position` whose kind's action is `action`, and not in its last second: with
/// `Ask`, the one to offer skipping; with `Skip`, the one to skip now.
pub fn at(segments: &[Segment], position: Duration, actions: &SkipActions, action: SkipAction) -> Option<Segment> {
    segments
        .iter()
        .find(|s| actions.get(s.kind) == action && s.start <= position && position + Duration::from_secs(1) < s.end)
        .copied()
}

/// The segment the skip button would skip, if one is playing. Credits are the up-next card's
/// while it shows. `up_next_showing` is evaluated only for a credits segment that's actually
/// present, preserving the button path's short-circuit for other segments and empty results.
pub fn skippable(
    segments: &[Segment],
    position: Duration,
    actions: &SkipActions,
    up_next_showing: impl FnOnce() -> bool,
) -> Option<Segment> {
    at(segments, position, actions, SkipAction::Ask)
        .filter(|segment| segment.kind != SegmentKind::Outro || !up_next_showing())
}

/// The segment to skip by itself right now, if the kind's action is `Skip`. Not while loading or
/// before the player has reported a position: a session resuming at 40:00 starts at zero, inside
/// an intro that begins there, and skipping that would seek away from the resume point.
pub fn auto_skippable(
    segments: &[Segment],
    position: Duration,
    actions: &SkipActions,
    loading: bool,
    position_known: bool,
) -> Option<Segment> {
    if loading || !position_known {
        return None;
    }
    at(segments, position, actions, SkipAction::Skip)
}

/// PgDn: the next chapter's start. `None` in the last chapter (rather than ending the file).
pub fn next_chapter(chapters: &[Chapter], position: Duration) -> Option<Duration> {
    chapters
        .iter()
        .map(|c| c.start)
        .find(|&start| start > position + Duration::from_secs(1))
}

/// PgUp: the current chapter's start, or the previous chapter's when just past a start.
pub fn prev_chapter(chapters: &[Chapter], position: Duration) -> Option<Duration> {
    let starts: Vec<Duration> = chapters.iter().map(|c| c.start).filter(|&s| s <= position).collect();
    match starts.as_slice() {
        [] => None,
        [.., previous, current] if position < *current + Duration::from_secs(3) => Some(*previous),
        [.., current] => Some(*current),
    }
}

/// The chapter playing at `position`.
pub fn current_chapter(chapters: &[Chapter], position: Duration) -> Option<&Chapter> {
    chapters.iter().rev().find(|c| c.start <= position)
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, time::Duration};

    use super::{
        Chapter, Segment, SegmentKind, SkipAction, SkipActions, at, auto_skippable, current_chapter, from_chapters,
        kind_for_name, next_chapter, prev_chapter, skippable,
    };

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    fn chapter(start: u64, name: &str) -> Chapter {
        Chapter {
            start: secs(start),
            name: Some(name.into()),
            image_tag: None,
            index: 0,
        }
    }

    #[test]
    fn names() {
        for (name, kind) in [
            ("Intro", Some(SegmentKind::Intro)),
            ("Opening Credits", Some(SegmentKind::Intro)),
            ("OP - Some Song", Some(SegmentKind::Intro)),
            ("Operation", None),
            ("Recap", Some(SegmentKind::Recap)),
            ("Previously on", Some(SegmentKind::Recap)),
            ("Preview", Some(SegmentKind::Preview)),
            ("Next Episode", Some(SegmentKind::Preview)),
            ("Next", None),
            ("Credits", Some(SegmentKind::Outro)),
            ("ED", Some(SegmentKind::Outro)),
            ("Ending", Some(SegmentKind::Outro)),
            ("End Credits", Some(SegmentKind::Outro)),
            ("The End", None),
            ("End", None),
            ("Chapter 1", None),
        ] {
            assert_eq!(kind_for_name(name), kind, "{name}");
        }
    }

    #[test]
    fn segments_run_to_the_next_chapter() {
        let chapters = [chapter(0, "Intro"), chapter(10, "Episode"), chapter(45, "Credits")];
        assert_eq!(
            from_chapters(&chapters, Some(secs(60))),
            [
                Segment {
                    kind: SegmentKind::Intro,
                    start: secs(0),
                    end: secs(10)
                },
                Segment {
                    kind: SegmentKind::Outro,
                    start: secs(45),
                    end: secs(60)
                },
            ]
        );
        // Without a runtime, the last chapter's end is unknown.
        assert_eq!(from_chapters(&chapters, None).len(), 1);
    }

    #[test]
    fn each_kind_has_its_own_action() {
        let segments = from_chapters(
            &[chapter(0, "Intro"), chapter(10, "Episode"), chapter(45, "Credits")],
            Some(secs(60)),
        );
        let ask = SkipActions::default();
        assert_eq!(
            at(&segments, secs(3), &ask, SkipAction::Ask).map(|s| s.end),
            Some(secs(10))
        );
        assert_eq!(at(&segments, Duration::from_millis(9500), &ask, SkipAction::Ask), None);
        assert_eq!(at(&segments, secs(20), &ask, SkipAction::Ask), None);
        // Credits are Off by default: the up-next card's business.
        assert_eq!(at(&segments, secs(50), &ask, SkipAction::Ask), None);

        let mut actions = SkipActions::default();
        actions.set(SegmentKind::Intro, Some(SkipAction::Skip));
        actions.set(SegmentKind::Outro, Some(SkipAction::Ask));
        // An automatic kind has no button, and a button kind isn't skipped by itself.
        assert_eq!(at(&segments, secs(3), &actions, SkipAction::Ask), None);
        assert_eq!(
            at(&segments, secs(3), &actions, SkipAction::Skip).map(|s| s.end),
            Some(secs(10))
        );
        assert_eq!(
            at(&segments, secs(50), &actions, SkipAction::Ask).map(|s| s.end),
            Some(secs(60))
        );
        assert_eq!(at(&segments, secs(50), &actions, SkipAction::Skip), None);

        actions.set(SegmentKind::Intro, Some(SkipAction::Off));
        assert_eq!(at(&segments, secs(3), &actions, SkipAction::Ask), None);
        assert_eq!(at(&segments, secs(3), &actions, SkipAction::Skip), None);
    }

    #[test]
    fn skip_button_lets_up_next_own_credits_without_eager_evaluation() {
        let intro = Segment {
            kind: SegmentKind::Intro,
            start: secs(0),
            end: secs(10),
        };
        let credits = Segment {
            kind: SegmentKind::Outro,
            start: secs(20),
            end: secs(30),
        };
        let segments = [intro, credits];
        let mut actions = SkipActions::default();
        actions.set(SegmentKind::Outro, Some(SkipAction::Ask));

        let other_calls = Cell::new(0);
        assert_eq!(
            skippable(&segments, secs(2), &actions, || {
                other_calls.set(other_calls.get() + 1);
                true
            }),
            Some(intro)
        );
        assert_eq!(other_calls.get(), 0);

        let credit_calls = Cell::new(0);
        assert_eq!(
            skippable(&segments, secs(22), &actions, || {
                credit_calls.set(credit_calls.get() + 1);
                true
            }),
            None
        );
        assert_eq!(credit_calls.get(), 1);
        assert_eq!(
            skippable(&segments, secs(22), &actions, || {
                credit_calls.set(credit_calls.get() + 1);
                false
            }),
            Some(credits)
        );
        assert_eq!(credit_calls.get(), 2);

        actions.set(SegmentKind::Outro, Some(SkipAction::Off));
        let absent_calls = Cell::new(0);
        assert_eq!(
            skippable(&segments, secs(22), &actions, || {
                absent_calls.set(absent_calls.get() + 1);
                true
            }),
            None
        );
        assert_eq!(absent_calls.get(), 0);
    }

    #[test]
    fn auto_skip_waits_for_a_known_position_outside_the_last_second() {
        let segment = Segment {
            kind: SegmentKind::Intro,
            start: secs(10),
            end: secs(20),
        };
        let segments = [segment];
        let mut actions = SkipActions::default();
        actions.set(SegmentKind::Intro, Some(SkipAction::Skip));
        assert_eq!(auto_skippable(&segments, secs(12), &actions, true, true), None);
        assert_eq!(auto_skippable(&segments, secs(12), &actions, false, false), None);
        assert_eq!(
            auto_skippable(&segments, secs(12), &actions, false, true),
            Some(segment)
        );
        assert_eq!(auto_skippable(&segments, secs(19), &actions, false, true), None);
        actions.set(SegmentKind::Intro, Some(SkipAction::Ask));
        assert_eq!(auto_skippable(&segments, secs(12), &actions, false, true), None);
    }

    #[test]
    fn chapter_keys() {
        let chapters = [chapter(0, "Intro"), chapter(10, "Episode"), chapter(45, "Credits")];
        assert_eq!(next_chapter(&chapters, secs(3)), Some(secs(10)));
        assert_eq!(next_chapter(&chapters, Duration::from_millis(9500)), Some(secs(45)));
        assert_eq!(next_chapter(&chapters, secs(50)), None);
        assert_eq!(prev_chapter(&chapters, secs(30)), Some(secs(10)));
        assert_eq!(prev_chapter(&chapters, secs(11)), Some(secs(0)));
        assert_eq!(prev_chapter(&chapters, secs(1)), Some(secs(0)));
        assert_eq!(prev_chapter(&[], secs(1)), None);
    }

    #[test]
    fn current_chapter_at_position() {
        let chapters = [chapter(0, "Intro"), chapter(10, "Episode")];
        assert_eq!(
            current_chapter(&chapters, secs(12)).and_then(|c| c.name.as_deref()),
            Some("Episode")
        );
        assert_eq!(
            current_chapter(&chapters, secs(0)).and_then(|c| c.name.as_deref()),
            Some("Intro")
        );
    }

    #[test]
    fn skip_actions_keep_their_serde_shape() {
        let actions = SkipActions {
            intro: Some(SkipAction::Skip),
            outro: Some(SkipAction::Ask),
            ..SkipActions::default()
        };
        let value = serde_json::to_value(actions).unwrap();
        assert_eq!(value, serde_json::json!({"intro": "skip", "outro": "ask"}));
        assert_eq!(serde_json::from_value::<SkipActions>(value).unwrap(), actions);
        assert_eq!(SkipActions::default_for(SegmentKind::Outro), SkipAction::Off);
        assert_eq!(SkipActions::default_for(SegmentKind::Intro), SkipAction::Ask);
    }
}
