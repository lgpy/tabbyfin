//! UI-independent picture-in-picture source policy. Shells own the actual window or Android
//! system picture; this module decides whether a source has a picture and which width-over-height
//! ratio that picture should use.

use jellyfin::models::{MediaSourceInfo, MediaStreamType};

use crate::playback::Aspect;

/// The widest and narrowest shapes the picture takes (Android's limits, 2.39:1 either way): a
/// stranger video is letterboxed in it.
const MAX_ASPECT: f32 = 2.39;

/// The video's width over its height, when the item has a picture: an audio file has nothing
/// to show in one. The server's probed display ratio first, which differs from the coded width
/// over height for anamorphic video (a 720x480 DVD rip displays 16:9); the coded size is the
/// fallback when the server probed no ratio.
pub fn aspect(source: &MediaSourceInfo) -> Option<f32> {
    let stream = source
        .media_streams
        .iter()
        .find(|stream| stream.kind == MediaStreamType::Video)?;
    let ratio = stream.aspect_ratio.as_deref().and_then(parse_ratio).or_else(|| {
        let (width, height) = (stream.width? as f32, stream.height? as f32);
        (width > 0. && height > 0.).then(|| width / height)
    })?;
    Some(ratio.clamp(1. / MAX_ASPECT, MAX_ASPECT))
}

/// The server's aspect string (`16:9`, `2.35:1`) as a width over height, when it parses.
fn parse_ratio(text: &str) -> Option<f32> {
    let (width, height) = text.split_once(':')?;
    let width = width.trim().parse::<f32>().ok()?;
    let height = height.trim().parse::<f32>().ok()?;
    (width > 0. && height > 0. && width.is_finite() && height.is_finite()).then(|| width / height)
}

/// The shape the picture takes for an aspect mode: the video's own for Fit, Fill and Stretch,
/// or the forced 16:9 and 4:3 ratios. None while there's no video stream, whatever the mode:
/// music has no picture to show.
pub fn window_aspect(source: &MediaSourceInfo, mode: Aspect) -> Option<f32> {
    let video = aspect(source)?;
    Some(match mode {
        Aspect::Widescreen => 16. / 9.,
        Aspect::Standard => 4. / 3.,
        Aspect::Fit | Aspect::Fill | Aspect::Stretch => video,
    })
}

#[cfg(test)]
mod tests {
    use jellyfin::models::MediaSourceInfo;

    use super::{aspect, parse_ratio, window_aspect};
    use crate::playback::Aspect;

    fn source_with_video(stream: serde_json::Value) -> MediaSourceInfo {
        serde_json::from_value(serde_json::json!({
            "Id": "s",
            "MediaStreams": [stream],
        }))
        .unwrap()
    }

    #[test]
    fn the_display_ratio_wins_over_the_coded_size() {
        // An anamorphic file: coded 720x480, displayed 16:9.
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 720, "Height": 480, "AspectRatio": "16:9",
        }));
        assert_eq!(aspect(&source), Some(16. / 9.));
    }

    #[test]
    fn the_coded_size_is_the_fallback_without_a_probed_ratio() {
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 1920, "Height": 1080,
        }));
        assert_eq!(aspect(&source), Some(16. / 9.));
    }

    #[test]
    fn a_junk_aspect_string_falls_back_to_the_coded_size() {
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 1920, "Height": 800, "AspectRatio": "unknown",
        }));
        // 2.4, clamped to the widest shape the picture's window takes.
        assert_eq!(aspect(&source), Some(2.39));
    }

    #[test]
    fn the_aspect_string_parses_only_as_a_positive_finite_ratio() {
        assert_eq!(parse_ratio("16:9"), Some(16. / 9.));
        assert_eq!(parse_ratio("2.35:1"), Some(2.35));
        assert_eq!(parse_ratio(" 4 : 3 "), Some(4. / 3.));
        assert_eq!(parse_ratio("16"), None);
        assert_eq!(parse_ratio("0:9"), None);
        assert_eq!(parse_ratio("16:0"), None);
        assert_eq!(parse_ratio("a:b"), None);
        assert_eq!(parse_ratio(""), None);
        assert_eq!(parse_ratio("NaN:9"), None);
        assert_eq!(parse_ratio("16:inf"), None);
    }

    #[test]
    fn window_modes_choose_the_video_or_forced_ratio() {
        let source = source_with_video(serde_json::json!({
            "Index": 0, "Type": "Video", "Width": 1920, "Height": 800,
        }));
        for mode in [Aspect::Fit, Aspect::Fill, Aspect::Stretch] {
            assert_eq!(window_aspect(&source, mode), Some(2.39));
        }
        assert_eq!(window_aspect(&source, Aspect::Widescreen), Some(16. / 9.));
        assert_eq!(window_aspect(&source, Aspect::Standard), Some(4. / 3.));
    }

    #[test]
    fn no_video_means_no_picture_for_any_mode() {
        let source: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Id": "s",
            "MediaStreams": [],
        }))
        .unwrap();
        assert_eq!(aspect(&source), None);
        for mode in Aspect::ALL {
            assert_eq!(window_aspect(&source, mode), None);
        }
    }
}
