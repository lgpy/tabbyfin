//! Engine-specific translation of the core's subtitle appearance choices.

use tabbyfin_core::config::{SubtitleColor, SubtitleStyle};

/// The mpv properties for text subtitle appearance. ASS subtitles keep their own styling; mpv
/// only scales them. Callers treat these as cosmetic because older mpv versions lack
/// `sub-border-style`, and a visible `sub-back-color` can draw the box on its own.
pub fn subtitle_properties(color: SubtitleColor, style: SubtitleStyle) -> [(&'static str, &'static str); 3] {
    let color = match color {
        SubtitleColor::White => "#FFFFFFFF",
        SubtitleColor::Yellow => "#FFFFE14D",
    };
    let (border_style, back_color) = match style {
        SubtitleStyle::Outline => ("outline-and-shadow", "#00000000"),
        SubtitleStyle::Box => ("background-box", "#B0000000"),
    };
    [
        ("sub-color", color),
        ("sub-border-style", border_style),
        ("sub-back-color", back_color),
    ]
}

#[cfg(test)]
mod tests {
    use tabbyfin_core::config::{SubtitleColor, SubtitleStyle};

    use super::subtitle_properties;

    #[test]
    fn every_color_and_style_keeps_its_exact_mpv_properties() {
        for (color, color_value) in [
            (SubtitleColor::White, "#FFFFFFFF"),
            (SubtitleColor::Yellow, "#FFFFE14D"),
        ] {
            for (style, border_style, back_color) in [
                (SubtitleStyle::Outline, "outline-and-shadow", "#00000000"),
                (SubtitleStyle::Box, "background-box", "#B0000000"),
            ] {
                assert_eq!(
                    subtitle_properties(color, style),
                    [
                        ("sub-color", color_value),
                        ("sub-border-style", border_style),
                        ("sub-back-color", back_color),
                    ]
                );
            }
        }
    }
}
