//! The words the player's menus show for their values: speeds, delays, sizes, positions,
//! sleep timers, aspect modes and chapters.

use std::time::Duration;

use tabbyfin_core::playback::{Aspect, SleepTimer};

use crate::i18n::{self, tr};
use crate::markers::Chapter;

/// Under this many seconds a delay reads as zero.
const DELAY_ZERO: f64 = 0.05;
/// Under this much a subtitle scale reads as 100%.
const SCALE_ZERO: f64 = 0.005;

/// A speed as the player writes it: "1.5×", "0.75×", with the language's decimal mark.
pub fn speed_text(speed: f64) -> String {
    format!("{}×", i18n::decimal(speed.to_string()))
}

/// A delay's value: "0.0 s" at zero, "+0.3 s" and "-0.1 s" otherwise.
pub fn delay_text(seconds: f64) -> String {
    let text = if seconds.abs() < DELAY_ZERO {
        "0.0".to_owned()
    } else {
        format!("{seconds:+.1}")
    };
    format!("{} s", i18n::decimal(text))
}

/// Whether a delay has moved far enough from zero to offer its reset.
pub fn delay_moved(seconds: f64) -> bool {
    seconds.abs() >= DELAY_ZERO
}

/// The subtitle size as a percentage of the subtitles' own size.
pub fn scale_text(scale: f64) -> String {
    format!("{:.0}%", scale * 100.)
}

/// Whether the subtitle size has moved from 100%.
pub fn scale_moved(scale: f64) -> bool {
    (scale - 1.).abs() >= SCALE_ZERO
}

/// How far the subtitles are lifted from the bottom of the picture, as a percentage.
pub fn position_text(position: u8) -> String {
    format!(
        "{}%",
        tabbyfin_core::playback::Adjustments::BOTTOM.saturating_sub(position)
    )
}

/// Whether the subtitles have moved from the bottom of the picture.
pub fn position_moved(position: u8) -> bool {
    position != tabbyfin_core::playback::Adjustments::BOTTOM
}

/// The sleep timer's words: off, the minutes left, or held to the end of the item.
pub fn sleep_text(sleep: Option<&SleepTimer>, left: Option<Duration>) -> String {
    match sleep {
        None => tr!("player-sleep-off"),
        Some(SleepTimer::EndOfItem(_)) => tr!("player-sleep-end"),
        Some(SleepTimer::In(_)) => {
            let minutes = left.unwrap_or_default().as_secs().div_ceil(60).max(1);
            tr!("player-sleep-left", minutes = minutes)
        }
    }
}

/// How an aspect mode is named in the player's menu.
pub fn aspect_text(aspect: Aspect) -> String {
    match aspect {
        Aspect::Fit => tr!("player-aspect-fit"),
        Aspect::Fill => tr!("player-aspect-fill"),
        Aspect::Stretch => tr!("player-aspect-stretch"),
        Aspect::Widescreen => "16:9".into(),
        Aspect::Standard => "4:3".into(),
    }
}

/// A chapter's name, or its number when the file didn't name it.
pub fn chapter_name(chapter: &Chapter) -> String {
    let number = chapter.index + 1;
    chapter
        .name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| tr!("player-chapter-number", number = number))
}

/// A chapter's start as the player's clock writes it.
pub fn chapter_time(start: Duration) -> String {
    i18n::item_text::timestamp(start)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use tabbyfin_core::playback::{AdjustmentStep, Adjustments, Aspect, SleepTimer};

    use super::{
        aspect_text, chapter_name, chapter_time, delay_moved, delay_text, position_moved, position_text, scale_moved,
        scale_text, sleep_text, speed_text,
    };
    use crate::markers::Chapter;

    #[test]
    fn speeds_and_delays_are_written_for_people() {
        assert_eq!(speed_text(1.5), "1.5×");
        assert_eq!(delay_text(0.), "0.0 s");
        assert_eq!(delay_text(0.3), "+0.3 s");
        assert_eq!(delay_text(-0.1), "-0.1 s");
        assert!(delay_moved(0.3) && !delay_moved(0.01));
    }

    #[test]
    fn subtitle_size_and_position_show_their_steps_and_moved_state() {
        assert_eq!(scale_text(1.2), "120%");
        assert!(scale_moved(1.2) && !scale_moved(1.001));
        assert_eq!(position_text(Adjustments::BOTTOM), "0%");
        assert_eq!(position_text(Adjustments::BOTTOM - 15), "15%");
        assert!(position_moved(95) && !position_moved(Adjustments::BOTTOM));
        // The steppers go the way the text moves.
        let lower = Adjustments {
            subtitle_position: 95,
            ..Adjustments::default()
        }
        .step_subtitle_position(AdjustmentStep::Down);
        assert_eq!(lower.subtitle_position, 100);
    }

    #[test]
    fn the_sleep_timer_reads_as_off_left_or_at_the_end() {
        assert_eq!(sleep_text(None, None), "Off");
        let due = Instant::now() + Duration::from_secs(45 * 60);
        assert_eq!(
            sleep_text(Some(&SleepTimer::In(due)), Some(Duration::from_secs(44 * 60 + 5))),
            "45 min"
        );
        assert_eq!(sleep_text(Some(&SleepTimer::EndOfItem("film".into())), None), "At end");
    }

    #[test]
    fn aspects_and_chapters_have_their_words() {
        assert_eq!(aspect_text(Aspect::Fit), "Fit");
        assert_eq!(aspect_text(Aspect::Widescreen), "16:9");
        assert_eq!(aspect_text(Aspect::Standard), "4:3");
        let named = Chapter {
            start: Duration::from_secs(65),
            name: Some("Opening".into()),
            image_tag: None,
            index: 0,
        };
        let unnamed = Chapter {
            name: None,
            index: 2,
            ..named.clone()
        };
        assert_eq!(chapter_name(&named), "Opening");
        assert_eq!(chapter_name(&unnamed), "Chapter 3");
        assert_eq!(chapter_time(named.start), "1:05");
    }
}
