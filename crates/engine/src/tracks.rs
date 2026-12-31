//! Audio and subtitle track choices of a media source, for the player's settings menu, and the
//! versions of an item for its page's picker.

use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};

use crate::i18n::tr;

pub use tabbyfin_core::tracks::{count, external_subtitle, secondary_streams, streams};

/// Subtitle picker value for "Off".
pub const SUBTITLES_OFF: i32 = -1;

/// One entry in a version or track picker.
#[derive(Clone)]
pub struct Choice {
    pub label: String,
    /// Media source position for versions; Jellyfin stream index for tracks.
    pub value: i32,
}

fn label(stream: &MediaStream) -> String {
    stream
        .display_title
        .clone()
        .or_else(|| stream.language.clone())
        .unwrap_or_else(|| tr!("player-track-number", index = stream.index))
}

/// A track in two lines, for a phone: its language (and whether it's for the hearing impaired),
/// then the rest of what the server says of it. The server's own title has all of it in one,
/// `English - Hearing Impaired - SUBRIP - External`, in no fixed order.
pub fn words(stream: &MediaStream) -> (String, Option<String>) {
    let title = label(stream);
    let language = stream
        .language
        .as_deref()
        .filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("und"))
        .map(crate::item_page::language_name);
    let mut impaired = false;
    let mut parts: Vec<String> = Vec::new();
    for part in title.split(" - ").map(str::trim).filter(|part| !part.is_empty()) {
        let known = |name: &str| part.eq_ignore_ascii_case(name);
        if known("Hearing Impaired") || known("SDH") {
            impaired = true;
        } else if known("Default")
            || known("Und")
            || known("Undefined")
            || language.as_deref().is_some_and(known)
            || stream.language.as_deref().is_some_and(known)
        {
            // Said by the name, or nothing to tell tracks apart by.
        } else if known("SUBRIP") {
            parts.push("SRT".into());
        } else {
            parts.push(part.to_owned());
        }
    }
    let name = match language {
        Some(language) => language,
        None if parts.is_empty() => title,
        None => parts.remove(0),
    };
    let name = if impaired {
        tr!("player-track-hearing-impaired", name = name)
    } else {
        name
    };
    (name, (!parts.is_empty()).then(|| parts.join(" · ")))
}

/// The tracks that can be shown as a second subtitle: "Off" and the text subtitles except the one
/// shown as the first (a bitmap one can't be styled or placed at the top). `files` is the
/// subtitle streams a transcode carries, the only ones it has. Empty when there's none to pick.
pub fn secondary_choices(source: &MediaSourceInfo, files: Option<&[i32]>, primary: Option<i32>) -> Vec<Choice> {
    let mut choices: Vec<Choice> = secondary_streams(source, files, primary)
        .into_iter()
        .map(|stream| Choice {
            label: label(stream),
            value: stream.index,
        })
        .collect();
    if !choices.is_empty() {
        choices.insert(
            0,
            Choice {
                label: tr!("player-subtitles-off"),
                value: SUBTITLES_OFF,
            },
        );
    }
    choices
}

/// The audio and subtitle choices of a media source: its audio tracks, and "Off" followed by
/// its subtitle tracks. Empty for a kind the source lacks.
pub fn track_choices(source: &MediaSourceInfo) -> (Vec<Choice>, Vec<Choice>) {
    let choices = |kind| -> Vec<Choice> {
        streams(source, kind)
            .map(|stream| Choice {
                label: label(stream),
                value: stream.index,
            })
            .collect()
    };
    let audio = choices(MediaStreamType::Audio);
    let mut subtitles = choices(MediaStreamType::Subtitle);
    if !subtitles.is_empty() {
        subtitles.insert(
            0,
            Choice {
                label: tr!("player-subtitles-off"),
                value: SUBTITLES_OFF,
            },
        );
    }
    (audio, subtitles)
}

#[cfg(test)]
mod tests {
    use jellyfin::models::MediaSourceInfo;
    use serde_json::json;

    use super::{SUBTITLES_OFF, secondary_choices};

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
            ],
        }))
        .unwrap()
    }

    #[test]
    fn a_track_is_named_by_its_language_with_the_rest_beside_it() {
        let words = |language: Option<&str>, title: &str| {
            let stream = serde_json::from_value(json!({
                "Index": 2, "Type": "Subtitle", "Language": language, "DisplayTitle": title,
            }))
            .unwrap();
            super::words(&stream)
        };
        let two = |name: &str, detail: &str| (name.to_owned(), Some(detail.to_owned()));
        assert_eq!(
            words(Some("eng"), "English - Hearing Impaired - SUBRIP - External"),
            two("English (hearing impaired)", "SRT · External")
        );
        assert_eq!(
            words(Some("eng"), "SDH - English - Hearing Impaired - SUBRIP"),
            two("English (hearing impaired)", "SRT")
        );
        assert_eq!(
            words(Some("eng"), "DTS-HD MA 5.1 - English - Default"),
            two("English", "DTS-HD MA 5.1")
        );
        assert_eq!(words(Some("por"), "Portuguese"), ("Portuguese".into(), None));
        assert_eq!(words(None, "Commentary - AC3"), two("Commentary", "AC3"));
        assert_eq!(words(None, "Und"), ("Und".into(), None));
    }

    #[test]
    fn the_second_subtitle_is_off_or_another_text_track() {
        let values = |choices: Vec<super::Choice>| choices.iter().map(|c| c.value).collect::<Vec<_>>();
        // Bitmap tracks (2) can't be the second, and the first track can't be both.
        assert_eq!(
            values(secondary_choices(&source(), None, Some(1))),
            [SUBTITLES_OFF, 3, 4]
        );
        // A transcode has only the tracks it sends as files.
        assert_eq!(
            values(secondary_choices(&source(), Some(&[1, 4]), Some(1))),
            [SUBTITLES_OFF, 4]
        );
        // With nothing to pick there's no list at all.
        assert!(secondary_choices(&source(), Some(&[1]), Some(1)).is_empty());
    }
}
