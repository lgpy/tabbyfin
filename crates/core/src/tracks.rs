//! UI-independent audio/subtitle stream selection from a media source.
//!
//! Shells own picker labels and localized entries such as "Off"; this module only selects the
//! underlying Jellyfin streams.

use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};

/// The streams of `kind` in the source's own order.
pub fn streams(source: &MediaSourceInfo, kind: MediaStreamType) -> impl Iterator<Item = &MediaStream> {
    source.media_streams.iter().filter(move |stream| stream.kind == kind)
}

/// How many tracks of `kind` `source` has.
pub fn count(source: &MediaSourceInfo, kind: MediaStreamType) -> usize {
    streams(source, kind).count()
}

/// Finds an external subtitle after a refresh that may have changed its index.
pub fn external_subtitle<'a>(source: &'a MediaSourceInfo, path: &str) -> Option<&'a MediaStream> {
    source.media_streams.iter().find(|stream| {
        stream.kind == MediaStreamType::Subtitle && stream.is_external_file() && stream.path.as_deref() == Some(path)
    })
}

/// The text subtitles that can be shown second, except the one shown as the first. A bitmap
/// subtitle can't be styled or placed at the top. `files` is the subtitle streams a transcode
/// carries, the only ones it has.
pub fn secondary_streams<'a>(
    source: &'a MediaSourceInfo,
    files: Option<&[i32]>,
    primary: Option<i32>,
) -> Vec<&'a MediaStream> {
    streams(source, MediaStreamType::Subtitle)
        .filter(|stream| stream.is_text_subtitle_stream)
        .filter(|stream| Some(stream.index) != primary)
        .filter(|stream| files.is_none_or(|files| files.contains(&stream.index)))
        .collect()
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};
    use serde_json::json;

    use super::{count, external_subtitle, secondary_streams, streams};

    fn source() -> MediaSourceInfo {
        let sub = |index: i32, text: bool| json!({ "Index": index, "Type": "Subtitle", "IsTextSubtitleStream": text });
        serde_json::from_value(json!({
            "Id": "s",
            "MediaStreams": [
                { "Index": 0, "Type": "Video" },
                sub(1, true),
                sub(2, false),
                sub(3, true),
                sub(4, true),
                { "Index": 5, "Type": "Audio" },
                { "Index": 6, "Type": "Audio" },
            ],
        }))
        .unwrap()
    }

    fn indexes<'a>(streams: impl IntoIterator<Item = &'a MediaStream>) -> Vec<i32> {
        streams.into_iter().map(|stream| stream.index).collect()
    }

    #[test]
    fn streams_filter_by_kind_and_count_without_reordering() {
        let source = source();
        assert_eq!(indexes(streams(&source, MediaStreamType::Audio)), [5, 6]);
        assert_eq!(indexes(streams(&source, MediaStreamType::Video)), [0]);
        assert_eq!(count(&source, MediaStreamType::Audio), 2);
        assert_eq!(count(&source, MediaStreamType::Subtitle), 4);
        assert_eq!(count(&source, MediaStreamType::Video), 1);
    }

    #[test]
    fn secondary_streams_exclude_the_primary_bitmap_and_missing_transcode_files() {
        assert_eq!(indexes(secondary_streams(&source(), None, None)), [1, 3, 4]);
        assert_eq!(indexes(secondary_streams(&source(), None, Some(1))), [3, 4]);
        assert_eq!(indexes(secondary_streams(&source(), Some(&[1, 4]), Some(1))), [4]);
        assert!(secondary_streams(&source(), Some(&[1]), Some(1)).is_empty());
    }

    #[test]
    fn external_subtitle_matches_only_a_file_subtitle_at_the_path() {
        let path = "/media/Movies/Film/Subs/Film.eng.srt";
        let source: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "source",
            "MediaStreams": [
                { "Index": 1, "Path": "/private/media/movie.mkv", "Type": "Video" },
                { "Index": 2, "Path": path, "Type": "Subtitle", "IsExternal": false },
                { "Index": 3, "Type": "Subtitle" },
            ],
        }))
        .unwrap();
        assert_eq!(external_subtitle(&source, path).map(|stream| stream.index), Some(2));
        assert!(external_subtitle(&source, "/media/Movies/Film/Subs/other.srt").is_none());
        assert!(external_subtitle(&source, "/private/media/movie.mkv").is_none());
    }
}
