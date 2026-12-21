//! Picture choices carried across a restart of the same item.

use jellyfin::{PlayMethod, models::MediaSourceInfo};

use crate::tracks::secondary_streams;

use super::{AbLoop, Aspect, StreamInfo, SubtitleChoice, deinterlaces_by_default};

/// What a restart of the same item keeps of the picture choices, which belong to the item and
/// are applied to the new player again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picture {
    /// The media source (version) these choices were made on.
    pub source_id: String,
    pub aspect: Aspect,
    pub deinterlace: bool,
    /// The user turned deinterlacing on or off, rather than it being what the stream asks for.
    pub deinterlace_chosen: bool,
    /// A stream index of the second subtitle.
    pub secondary_subtitle: Option<i32>,
    pub ab_loop: AbLoop,
}

impl Picture {
    /// The choices a new session of `source` starts with. Those `carried` over from the same
    /// version stay (the second subtitle only if that track is still there and still a text
    /// track other than the first; the tracks of a transcode are the ones sent as files), and
    /// deinterlacing is worked out again unless the user set it. Another version of the item
    /// keeps only the aspect: its tracks, length and interlacing are its own. Without anything
    /// carried, the defaults of a new item.
    pub fn starting(
        carried: Option<&Picture>,
        source: &MediaSourceInfo,
        stream: &StreamInfo,
        subtitle: SubtitleChoice,
    ) -> Self {
        let by_default = deinterlaces_by_default(source, stream.method);
        let fresh = Self {
            source_id: source.id.clone(),
            deinterlace: by_default,
            ..Self::default()
        };
        let Some(carried) = carried else {
            return fresh;
        };
        if carried.source_id != source.id {
            return Self {
                aspect: carried.aspect,
                ..fresh
            };
        }
        let primary = match subtitle {
            SubtitleChoice::Stream(index) => Some(index),
            SubtitleChoice::Off => None,
            SubtitleChoice::Auto => source.default_subtitle_stream_index.filter(|&index| index >= 0),
        };
        let files = (stream.method == PlayMethod::Transcode).then_some(stream.subtitle_files.as_slice());
        let secondary_subtitle = carried.secondary_subtitle.filter(|&wanted| {
            secondary_streams(source, files, primary)
                .iter()
                .any(|stream| stream.index == wanted)
        });
        Self {
            deinterlace: if carried.deinterlace_chosen {
                carried.deinterlace
            } else {
                by_default
            },
            secondary_subtitle,
            ..carried.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jellyfin::{
        PlayMethod,
        models::{MediaSourceInfo, MediaStream},
    };
    use serde_json::json;

    use super::{AbLoop, Aspect, Picture, StreamInfo, SubtitleChoice};

    fn text(index: i32) -> MediaStream {
        serde_json::from_value(json!({
            "Index": index,
            "Type": "Subtitle",
            "IsTextSubtitleStream": true,
        }))
        .unwrap()
    }

    fn source_with(streams: Vec<MediaStream>) -> MediaSourceInfo {
        let source: MediaSourceInfo = serde_json::from_value(json!({ "Id": "s" })).unwrap();
        MediaSourceInfo {
            media_streams: streams,
            ..source
        }
    }

    fn interlaced_source(id: &str) -> MediaSourceInfo {
        serde_json::from_value(json!({
            "Id": id,
            "MediaStreams": [{ "Index": 0, "Type": "Video", "IsInterlaced": true }],
        }))
        .unwrap()
    }

    #[test]
    fn a_restart_keeps_the_picture_choices_and_a_new_item_starts_fresh() {
        let source = source_with(vec![text(7), text(8)]);
        let direct = StreamInfo::default();
        let at = Duration::from_secs;
        let carried = Picture {
            source_id: "s".into(),
            aspect: Aspect::Fill,
            deinterlace: false,
            deinterlace_chosen: true,
            secondary_subtitle: Some(8),
            ab_loop: AbLoop::Loop(at(30), at(60)),
        };

        // Everything comes back, the second subtitle too while its track is there.
        let again = Picture::starting(Some(&carried), &source, &direct, SubtitleChoice::Stream(7));
        assert_eq!(again, carried);
        // Not when it's the first subtitle now, or the track is gone.
        let first = Picture::starting(Some(&carried), &source, &direct, SubtitleChoice::Stream(8));
        assert_eq!(first.secondary_subtitle, None);
        assert_eq!(first.aspect, Aspect::Fill);
        let gone = source_with(vec![text(7)]);
        assert_eq!(
            Picture::starting(Some(&carried), &gone, &direct, SubtitleChoice::Off).secondary_subtitle,
            None
        );
        // A transcode only has the tracks it sends as files.
        let transcode = StreamInfo {
            method: PlayMethod::Transcode,
            subtitle_files: vec![7],
            ..StreamInfo::default()
        };
        let sent = Picture::starting(Some(&carried), &source, &transcode, SubtitleChoice::Off);
        assert_eq!(sent.secondary_subtitle, None);
        // The deinterlace choice is the user's, even when the video is interlaced.
        let interlaced = interlaced_source("s");
        assert!(!Picture::starting(Some(&carried), &interlaced, &direct, SubtitleChoice::Off).deinterlace);
        // One the user never made is worked out again, and follows the stream.
        let unchosen = Picture {
            deinterlace_chosen: false,
            ..carried.clone()
        };
        let worked_out = Picture::starting(Some(&unchosen), &interlaced, &direct, SubtitleChoice::Off);
        assert!(worked_out.deinterlace && !worked_out.deinterlace_chosen);

        // Without anything carried (another item), the defaults, and the stream's own deinterlacing.
        let fresh = Picture::starting(None, &interlaced, &direct, SubtitleChoice::Off);
        assert_eq!(
            fresh,
            Picture {
                source_id: "s".into(),
                deinterlace: true,
                ..Picture::default()
            }
        );
    }

    #[test]
    fn a_version_switch_carries_only_the_aspect() {
        let direct = StreamInfo::default();
        let at = Duration::from_secs;
        // Version "s" was progressive, and the user never touched deinterlacing.
        let carried = Picture {
            source_id: "s".into(),
            aspect: Aspect::Fill,
            deinterlace: false,
            deinterlace_chosen: false,
            secondary_subtitle: Some(8),
            ab_loop: AbLoop::Loop(at(30), at(60)),
        };
        // Version "t" is interlaced and has a text track under the same index.
        let other: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "t",
            "MediaStreams": [
                { "Index": 0, "Type": "Video", "IsInterlaced": true },
                { "Index": 8, "Type": "Subtitle", "IsTextSubtitleStream": true },
            ],
        }))
        .unwrap();
        let started = Picture::starting(Some(&carried), &other, &direct, SubtitleChoice::Off);
        assert_eq!(started.aspect, Aspect::Fill);
        assert!(started.deinterlace, "worked out afresh for the new version");
        assert_eq!(started.secondary_subtitle, None);
        assert_eq!(started.ab_loop, AbLoop::Off);
        assert_eq!(started.source_id, "t");

        // Even a deinterlace choice the user made belongs to the old file.
        let chosen = Picture {
            deinterlace_chosen: true,
            ..carried
        };
        let started = Picture::starting(Some(&chosen), &other, &direct, SubtitleChoice::Off);
        assert!(started.deinterlace && !started.deinterlace_chosen);
    }
}
