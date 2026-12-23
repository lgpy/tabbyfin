//! Timing policy for the player's resume and up-next prompts.

use std::time::Duration;

use crate::markers::{Segment, SegmentKind};

/// How long into playback from a resume point the player offers to start over.
const RESUME_PROMPT_FOR: Duration = Duration::from_secs(10);
/// When the up-next card shows without an Outro segment: this long before the end.
const UP_NEXT_BEFORE_END: Duration = Duration::from_secs(20);

/// Where the up-next card comes up: the first credits segment's start, or a little before the end.
pub fn up_next_from(segments: &[Segment], duration: Option<Duration>) -> Option<Duration> {
    let credits = segments
        .iter()
        .find(|segment| segment.kind == SegmentKind::Outro)
        .map(|segment| segment.start);
    credits.or_else(|| duration.map(|duration| duration.saturating_sub(UP_NEXT_BEFORE_END)))
}

/// Whether to show the up-next card: there is a next item, it wasn't dismissed, the player isn't
/// loading, and playback reached the credits or near-end start in [`up_next_from`].
pub fn up_next_visible(
    has_next: bool,
    cancelled: bool,
    loading: bool,
    position: Duration,
    from: Option<Duration>,
) -> bool {
    if !has_next || cancelled || loading {
        return false;
    }
    from.is_some_and(|from| position >= from)
}

/// The resume point to offer starting over from: shown for the first ten seconds of playback
/// from it, beginning two seconds early, and gone while loading or after a seek elsewhere.
pub fn resume_prompt(resumed_from: Option<Duration>, position: Duration, loading: bool) -> Option<Duration> {
    let from = resumed_from.filter(|_| !loading)?;
    let window = from.saturating_sub(Duration::from_secs(2))..from + RESUME_PROMPT_FOR;
    window.contains(&position).then_some(from)
}

/// Whether the next item starts by itself at the end: the setting allows it, and it isn't a
/// collection's next movie. A queued item is an explicit choice and autoplays even when the
/// following item would otherwise be a collection sequel.
pub fn autoplay_allowed(enabled: bool, next_queued: bool, following_in_collection: bool) -> bool {
    enabled && (next_queued || !following_in_collection)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::markers::{Segment, SegmentKind};

    use super::{autoplay_allowed, resume_prompt, up_next_from, up_next_visible};

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn segment(kind: SegmentKind, start: u64) -> Segment {
        Segment {
            kind,
            start: secs(start),
            end: secs(start + 1),
        }
    }

    #[test]
    fn up_next_prompt_prefers_credits_and_falls_back_to_near_the_end() {
        let credits = [segment(SegmentKind::Outro, 90), segment(SegmentKind::Outro, 80)];
        assert_eq!(up_next_from(&credits, Some(secs(120))), Some(secs(90)));
        assert_eq!(
            up_next_from(&[segment(SegmentKind::Intro, 0)], Some(secs(120))),
            Some(secs(100))
        );
        assert_eq!(up_next_from(&[], Some(secs(120))), Some(secs(100)));
        assert_eq!(up_next_from(&[], Some(secs(10))), Some(Duration::ZERO));
        assert_eq!(up_next_from(&[], None), None);
    }

    #[test]
    fn up_next_visibility_requires_an_active_next_item_and_reaches_its_start() {
        let from = Some(secs(40));
        assert!(up_next_visible(true, false, false, secs(40), from));
        assert!(!up_next_visible(true, false, false, secs(39), from));
        assert!(!up_next_visible(true, false, false, secs(40), None));
        assert!(!up_next_visible(false, false, false, secs(40), from));
        assert!(!up_next_visible(true, true, false, secs(40), from));
        assert!(!up_next_visible(true, false, true, secs(40), from));
    }

    #[test]
    fn autoplay_requires_the_setting_and_excludes_collection_sequels() {
        assert!(!autoplay_allowed(false, true, false));
        assert!(!autoplay_allowed(false, false, false));
        assert!(autoplay_allowed(true, true, true));
        assert!(autoplay_allowed(true, false, false));
        assert!(!autoplay_allowed(true, false, true));
    }

    #[test]
    fn resume_prompt_obeys_loading_and_the_window_boundaries() {
        let from = secs(40);
        let lower = from.saturating_sub(secs(2));
        let upper = from + secs(10);
        assert_eq!(resume_prompt(None, from, false), None);
        assert_eq!(resume_prompt(Some(from), from, true), None);
        assert_eq!(resume_prompt(Some(from), lower, false), Some(from));
        assert_eq!(resume_prompt(Some(from), lower - Duration::from_millis(1), false), None);
        assert_eq!(
            resume_prompt(Some(from), upper - Duration::from_millis(1), false),
            Some(from)
        );
        assert_eq!(resume_prompt(Some(from), upper, false), None);
        assert_eq!(
            resume_prompt(Some(Duration::ZERO), Duration::ZERO, false),
            Some(Duration::ZERO)
        );
    }
}
