//! UI-independent audio/subtitle stream selection from a media source.
//!
//! Shells own picker labels, localized entries such as "Off", and engine-specific track IDs;
//! this module selects the underlying Jellyfin streams and their semantic numbers.

use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};

/// The streams of `kind` in the source's own order.
pub fn streams(source: &MediaSourceInfo, kind: MediaStreamType) -> impl Iterator<Item = &MediaStream> {
    source.media_streams.iter().filter(move |stream| stream.kind == kind)
}

/// How many tracks of `kind` `source` has.
pub fn count(source: &MediaSourceInfo, kind: MediaStreamType) -> usize {
    streams(source, kind).count()
}

/// The 1-based position of an embedded stream among streams of `kind`, sorted by Jellyfin
/// index. External files are numbered separately by the shell.
pub fn track_number(source: &MediaSourceInfo, kind: MediaStreamType, index: i32) -> Option<usize> {
    let mut embedded: Vec<&MediaStream> = source
        .media_streams
        .iter()
        .filter(|s| s.kind == kind && !s.is_external_file())
        .collect();
    embedded.sort_by_key(|s| s.index);
    embedded.iter().position(|s| s.index == index).map(|i| i + 1)
}

/// The 1-based subtitle position after the embedded tracks, with external files in the order
/// the shell loaded them.
pub fn subtitle_number(source: &MediaSourceInfo, files: &[i32], index: i32) -> Option<usize> {
    if let Some(id) = track_number(source, MediaStreamType::Subtitle, index) {
        return Some(id);
    }
    let embedded = source
        .media_streams
        .iter()
        .filter(|s| s.kind == MediaStreamType::Subtitle && !s.is_external_file())
        .count();
    let position = files.iter().position(|&file| file == index)?;
    Some(embedded + position + 1)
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

    use super::{count, external_subtitle, secondary_streams, streams, subtitle_number, track_number};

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

    fn numbered_stream(index: i32, kind: MediaStreamType, is_external: bool) -> MediaStream {
        serde_json::from_value(json!({
            "Index": index,
            "Type": kind.as_str(),
            "IsExternal": is_external,
        }))
        .unwrap()
    }

    fn numbered_source_with(media_streams: Vec<MediaStream>) -> MediaSourceInfo {
        let source: MediaSourceInfo = serde_json::from_value(json!({ "Id": "s" })).unwrap();
        MediaSourceInfo {
            media_streams,
            ..source
        }
    }

    fn numbered_source() -> MediaSourceInfo {
        numbered_source_with(vec![
            numbered_stream(0, MediaStreamType::Subtitle, true),
            numbered_stream(1, MediaStreamType::Video, false),
            numbered_stream(2, MediaStreamType::Audio, false),
            numbered_stream(3, MediaStreamType::Audio, false),
            numbered_stream(4, MediaStreamType::Subtitle, false),
            numbered_stream(5, MediaStreamType::Subtitle, true),
        ])
    }

    #[test]
    fn jellyfin_indexes_map_to_embedded_track_numbers() {
        let source = numbered_source();
        assert_eq!(track_number(&source, MediaStreamType::Audio, 2), Some(1));
        assert_eq!(track_number(&source, MediaStreamType::Audio, 3), Some(2));
        assert_eq!(track_number(&source, MediaStreamType::Subtitle, 4), Some(1));
        // External streams aren't in the file.
        assert_eq!(track_number(&source, MediaStreamType::Subtitle, 0), None);
    }

    /// A subtitle in a `Subs` folder can come with its path but `IsExternal` false: it's loaded
    /// as a file, so it doesn't count among the file's own subtitles.
    #[test]
    fn a_path_makes_a_subtitle_an_external_file_for_numbering() {
        let source: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "s",
            "MediaStreams": [
                { "Index": 0, "Type": "Video" },
                { "Index": 1, "Type": "Subtitle", "Path": "/media/movie.eng.srt" }
            ]
        }))
        .unwrap();
        assert_eq!(track_number(&source, MediaStreamType::Subtitle, 1), None);
        assert_eq!(subtitle_number(&source, &[1], 1), Some(1));
    }

    #[test]
    fn external_subtitles_follow_embedded_ones() {
        let source = numbered_source();
        let files = [0, 5];
        assert_eq!(subtitle_number(&source, &files, 4), Some(1));
        assert_eq!(subtitle_number(&source, &files, 0), Some(2));
        assert_eq!(subtitle_number(&source, &files, 5), Some(3));
        assert_eq!(subtitle_number(&source, &files, 9), None);
        // The shell's load order wins, not the streams' order.
        assert_eq!(subtitle_number(&source, &[5, 0], 5), Some(2));
    }

    #[test]
    fn track_numbers_use_index_order_not_source_order() {
        let source = numbered_source_with(vec![
            numbered_stream(9, MediaStreamType::Audio, false),
            numbered_stream(1, MediaStreamType::Audio, true),
            numbered_stream(2, MediaStreamType::Audio, false),
            numbered_stream(5, MediaStreamType::Audio, false),
        ]);
        assert_eq!(track_number(&source, MediaStreamType::Audio, 1), None);
        assert_eq!(track_number(&source, MediaStreamType::Audio, 2), Some(1));
        assert_eq!(track_number(&source, MediaStreamType::Audio, 5), Some(2));
        assert_eq!(track_number(&source, MediaStreamType::Audio, 9), Some(3));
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
