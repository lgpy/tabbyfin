//! Subtitles for the shell to draw over the video.

use player::{Cue, Cues};

/// The text subtitles' colour from the user's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SubtitleColor {
    White,
    Yellow,
}

/// How text subtitles are outlined or boxed, from the user's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SubtitleFrame {
    Outline,
    Box,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Subtitles {
    pub shown: Vec<Subtitle>,
    /// The video's width over its height, 0 when unknown. A picture's place is in the video's
    /// rectangle, which may be smaller than the view.
    pub aspect: f32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Subtitle {
    Text {
        text: String,
    },
    /// A picture, `width` by `height`, four bytes a pixel (red, green, blue, alpha), placed at
    /// these fractions of the video. A `high` of 0 keeps the picture's own shape.
    Picture {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
        left: f32,
        top: f32,
        wide: f32,
        high: f32,
    },
}

impl Subtitles {
    pub(super) fn of(cues: &Cues) -> Self {
        let shown = cues.cues.iter().map(|cue| match cue {
            Cue::Text(text) => Subtitle::Text { text: text.clone() },
            Cue::Image(image) => {
                let [left, top, wide, high] = image.rect;
                Subtitle::Picture {
                    width: image.width,
                    height: image.height,
                    rgba: image.rgba.clone(),
                    left,
                    top,
                    wide,
                    high,
                }
            }
        });
        Self {
            shown: shown.collect(),
            aspect: cues.aspect,
        }
    }
}
