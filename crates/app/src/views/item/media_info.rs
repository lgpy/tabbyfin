//! *Media info*, from an item's More menu: what the version the page has chosen is made of. Its
//! video, audio and subtitle tracks a row each and the file's container, size and bitrate, in a
//! muted column of section names. It only shows, so it has a Close button and nothing else; Esc
//! or a click outside closes it too.
//!
//! The egui version drew itself in a modal; here it is state over a slot like
//! `views::dialogs::AddToPlaylist`'s, mounted into the kit layer, and the page's
//! `overlay_key` closes it on Enter (Esc is the kit dialog's dismissal).

use std::sync::{Arc, Mutex};

use jellyfin::models::{MediaSourceInfo, MediaStream, MediaStreamType};
use rune::{Cx, El, col, el, row, text};

use crate::app::State;
use crate::i18n::{self, tr};
use crate::theme::text as text_style;
use crate::widgets::button::State as ButtonState;
use crate::widgets::dialog;
use crate::widgets::hero::language_name;

/// The dialog's width outside: room for a track's line beside the section names.
const WIDTH: f32 = 560.;
/// The section names' column.
const LABEL_W: f32 = 96.;
/// Where an open *Media info* lives, for the page's Close handler to reach it.
pub(crate) type MediaInfoSlot = Arc<Mutex<Option<MediaInfo>>>;

pub(crate) struct MediaInfo {
    /// The item's name and the version's, when it has one: the dialog's subtitle.
    subtitle: String,
    /// Each section's name and its lines, sections with nothing to say left out.
    sections: Vec<(String, Vec<String>)>,
}

impl MediaInfo {
    pub(super) fn new(name: &str, source: &MediaSourceInfo) -> Self {
        let subtitle = match source
            .name
            .as_deref()
            .filter(|version| !version.is_empty() && *version != name)
        {
            Some(version) => format!("{name} \u{b7} {version}"),
            None => name.to_owned(),
        };
        Self {
            subtitle,
            sections: sections(source),
        }
    }

    /// Mounts the dialog into the kit layer (see `widgets::dialog::mount_dialog`). `slot` is
    /// where it lives, for its Close button and the kit modal's on_close to clear it. The
    /// body scrolls as a whole: the sections have no scroll of their own.
    pub(super) fn mount(&self, slot: &MediaInfoSlot, s: &State, cx: &mut Cx<State>) {
        let tokens = s.tokens(cx);
        let scale = s.text_scale(cx);
        let mut contents = col().key("media-info-contents").w_full().gap(0.0);
        if self.sections.is_empty() {
            contents = contents.child(
                text(tr!("media-info-none"))
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink),
            );
        }
        for (index, (name, lines)) in self.sections.iter().enumerate() {
            if index > 0 {
                contents = contents.child(el().key(format!("media-info-gap-{index}")).h(14.));
            }
            contents = contents.child(section(name, lines, s, cx));
        }
        let close_slot = slot.clone();
        let footer = dialog::buttons(vec![
            dialog::main_button(&tr!("player-close"), ButtonState::Ready, &tokens, scale).on_press(
                move |_st: &mut State| {
                    if let Ok(mut guard) = close_slot.lock() {
                        *guard = None;
                    }
                },
            ),
        ]);
        let close_slot = slot.clone();
        dialog::mount_dialog(
            s,
            cx,
            "media-info",
            tr!("media-info"),
            Some(self.subtitle.clone()),
            false,
            WIDTH,
            true,
            contents,
            Some(footer),
            move |_st: &mut State| {
                if let Ok(mut guard) = close_slot.lock() {
                    *guard = None;
                }
            },
        );
    }
}

/// A section: its name in the muted column, its lines beside it.
fn section(name: &str, lines: &[String], s: &State, cx: &mut Cx<State>) -> El {
    let tokens = s.tokens(cx);
    let scale = s.text_scale(cx);
    let mut words = col().key("media-info-lines").grow(1.0).shrink().gap(4.);
    for line in lines {
        words = words.child(
            text(line.clone())
                .w_full()
                .wrap()
                .font(text_style::style("sm", scale))
                .color(tokens.ink),
        );
    }
    row()
        .key("media-info-section")
        .w_full()
        .child(
            el().key("media-info-label").w(LABEL_W).child(
                text(name.to_owned())
                    .w_full()
                    .font(text_style::style("sm", scale))
                    .color(tokens.ink_muted),
            ),
        )
        .child(words)
}

/// The source's sections: Video, Audio, Subtitles and File.
fn sections(source: &MediaSourceInfo) -> Vec<(String, Vec<String>)> {
    let of = |kind: MediaStreamType, line: fn(&MediaStream) -> String| -> Vec<String> {
        source
            .media_streams
            .iter()
            .filter(|stream| stream.kind == kind)
            .map(line)
            .collect()
    };
    let file = file_line(source);
    [
        (tr!("media-info-video"), of(MediaStreamType::Video, video_line)),
        (tr!("media-info-audio"), of(MediaStreamType::Audio, audio_line)),
        (tr!("media-info-subtitles"), subtitle_lines(source)),
        (tr!("media-info-file"), file.into_iter().collect()),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .collect()
}

/// `1080p . H264 . SDR . 23.976 fps . 8.2 Mb/s` (with middots).
fn video_line(stream: &MediaStream) -> String {
    let mut parts = Vec::new();
    if let Some(resolution) = resolution(stream) {
        parts.push(resolution);
    }
    parts.extend(codec(stream));
    if let Some(range) = stream.video_range_type.as_deref().filter(|range| !range.is_empty()) {
        parts.push(range.to_owned());
    }
    if let Some(rate) = stream
        .real_frame_rate
        .or(stream.average_frame_rate)
        .filter(|rate| *rate > 0.)
    {
        // 23.976 keeps its decimals, 24 and 25 have none.
        let rate = format!("{rate:.3}");
        let rate = rate.trim_end_matches('0').trim_end_matches('.');
        parts.push(format!("{} fps", i18n::decimal(rate)));
    }
    parts.extend(stream.bit_rate.and_then(bitrate));
    parts.join(" \u{b7} ")
}

/// `English . 5.1 . AC3 . 640 kb/s . Default` (with middots).
fn audio_line(stream: &MediaStream) -> String {
    let mut parts = Vec::new();
    parts.extend(language(stream));
    if let Some(layout) = stream.channel_layout.as_deref().filter(|layout| !layout.is_empty()) {
        parts.push(layout.to_owned());
    } else if let Some(channels) = stream.channels {
        parts.push(tr!("media-info-channels", count = channels));
    }
    parts.extend(codec(stream));
    parts.extend(stream.bit_rate.and_then(bitrate));
    parts.extend(flags(stream));
    if parts.is_empty() {
        parts.push(tr!("player-track-number", index = stream.index));
    }
    parts.join(" \u{b7} ")
}

/// The subtitle tracks, those of the same format and flags on one line. A release with
/// forty embedded languages would otherwise be forty lines, taller than the window.
fn subtitle_lines(source: &MediaSourceInfo) -> Vec<String> {
    // Each format's tail (`SRT . External`) and its languages, in the order they first appear.
    let mut groups: Vec<(String, Vec<(String, usize)>)> = Vec::new();
    for stream in source
        .media_streams
        .iter()
        .filter(|stream| stream.kind == MediaStreamType::Subtitle)
    {
        let tail = codec(stream)
            .into_iter()
            .chain(flags(stream))
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        let name = language(stream).unwrap_or_else(|| tr!("player-track-number", index = stream.index));
        let index = match groups.iter().position(|(other, _)| *other == tail) {
            Some(index) => index,
            None => {
                groups.push((tail, Vec::new()));
                groups.len() - 1
            }
        };
        let names = &mut groups[index].1;
        match names.iter_mut().find(|(other, _)| *other == name) {
            Some((_, count)) => *count += 1,
            None => names.push((name, 1)),
        }
    }
    groups
        .into_iter()
        .map(|(tail, names)| {
            let names = names
                .iter()
                .map(|(name, count)| {
                    if *count > 1 {
                        format!("{name} \u{d7}{count}")
                    } else {
                        name.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            if tail.is_empty() {
                names
            } else {
                format!("{names} \u{b7} {tail}")
            }
        })
        .collect()
}

/// The short name players use for a subtitle format, where FFmpeg's (which the server passes
/// on) is long: `subrip` is SRT.
fn subtitle_codec(codec: &str) -> &str {
    match codec {
        "subrip" => "srt",
        "hdmv_pgs_subtitle" | "pgssub" => "pgs",
        "dvd_subtitle" | "dvdsub" => "vobsub",
        "webvtt" => "vtt",
        "mov_text" => "tx3g",
        other => other,
    }
}

/// `MKV . 6.1 GB . 9.1 Mb/s`, or `None` when the server says none of it (with middots).
fn file_line(source: &MediaSourceInfo) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(container) = source.container.as_deref().filter(|container| !container.is_empty()) {
        // A container the server lists several names for (`mov,mp4,m4a`) is its first.
        parts.push(container.split(',').next().unwrap_or(container).to_uppercase());
    }
    if let Some(size) = source.size.filter(|size| *size > 0) {
        parts.push(crate::downloads::bytes(size as u64));
    }
    parts.extend(source.bitrate.and_then(bitrate));
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// The track's language in its own words, or its title where it has none.
fn language(stream: &MediaStream) -> Option<String> {
    stream
        .language
        .as_deref()
        .filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("und"))
        .map(language_name)
        .or_else(|| stream.title.clone().filter(|title| !title.is_empty()))
}

fn codec(stream: &MediaStream) -> Option<String> {
    stream
        .codec
        .as_deref()
        .filter(|codec| !codec.is_empty())
        .map(|codec| subtitle_codec(&codec.to_ascii_lowercase()).to_uppercase())
}

/// What the file marks the track as: default, forced, a file beside the media.
fn flags(stream: &MediaStream) -> Vec<String> {
    let mut flags = Vec::new();
    if stream.is_default {
        flags.push(tr!("media-info-default"));
    }
    if stream.is_forced {
        flags.push(tr!("media-info-forced"));
    }
    if stream.is_external {
        flags.push(tr!("media-info-external"));
    }
    flags
}

/// `2160p`, `1080p`, `720p`, `480i`: the height a screen of that name has, from the width as
/// well, since a widescreen 1080p film is often 1920 x 800.
fn resolution(stream: &MediaStream) -> Option<String> {
    let (width, height) = (stream.width.unwrap_or(0), stream.height.unwrap_or(0));
    let lines = match (width, height) {
        (0, 0) => return None,
        (w, _) if w >= 3800 => 2160,
        (w, _) if w >= 2500 => 1440,
        (w, _) if w >= 1900 => 1080,
        (w, _) if w >= 1200 => 720,
        (_, h) => h,
    };
    let scan = if stream.is_interlaced { "i" } else { "p" };
    Some(format!("{lines}{scan}"))
}

/// Bits per second as `8.2 Mb/s` or `640 kb/s`.
fn bitrate(bits: i64) -> Option<String> {
    match bits {
        ..=0 => None,
        1_000_000.. => Some(format!(
            "{} Mb/s",
            i18n::decimal(format!("{:.1}", bits as f64 / 1_000_000.))
        )),
        _ => Some(format!("{} kb/s", (bits as f64 / 1000.).round())),
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::MediaSourceInfo;

    use super::sections;

    /// Each kind of track is a line of what the server says about it, the flags last, and a
    /// section the version has nothing for is left out.
    #[test]
    fn the_sections_describe_the_version() {
        let source: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Id": "film",
            "Container": "mov,mp4,m4a",
            "Size": 6_100_000_000i64,
            "Bitrate": 9_100_000,
            "MediaStreams": [
                { "Type": "Video", "Index": 0, "Codec": "h264", "Width": 1920, "Height": 800,
                  "VideoRangeType": "SDR", "RealFrameRate": 23.976, "BitRate": 8_200_000 },
                { "Type": "Audio", "Index": 1, "Language": "eng", "ChannelLayout": "5.1",
                  "Codec": "ac3", "BitRate": 640_000, "IsDefault": true },
                { "Type": "Subtitle", "Index": 2, "Language": "por", "Codec": "srt",
                  "IsForced": true, "IsExternal": true },
                { "Type": "Subtitle", "Index": 3, "Language": "eng", "Codec": "subrip" },
                { "Type": "Subtitle", "Index": 4, "Language": "bul", "Codec": "subrip" },
                { "Type": "Subtitle", "Index": 5, "Language": "eng", "Codec": "subrip" },
                { "Type": "Subtitle", "Index": 6, "Codec": "hdmv_pgs_subtitle" }
            ]
        }))
        .expect("a version");
        let described = sections(&source);
        let lines: Vec<(&str, Vec<&str>)> = described
            .iter()
            .map(|(name, lines)| (name.as_str(), lines.iter().map(String::as_str).collect()))
            .collect();
        let dot = "\u{b7}";
        assert_eq!(
            lines,
            [
                (
                    "Video",
                    vec![format!("1080p {dot} H264 {dot} SDR {dot} 23.976 fps {dot} 8.2 Mb/s").leak() as &str]
                ),
                (
                    "Audio",
                    vec![format!("English {dot} 5.1 {dot} AC3 {dot} 640 kb/s {dot} Default").leak() as &str]
                ),
                (
                    "Subtitles",
                    vec![
                        format!("Portuguese {dot} SRT {dot} Forced {dot} External").leak() as &str,
                        format!("English \u{d7}2, Bulgarian {dot} SRT").leak() as &str,
                        format!("Track 6 {dot} PGS").leak() as &str,
                    ]
                ),
                ("File", vec![format!("MOV {dot} 6.1 GB {dot} 9.1 Mb/s").leak() as &str]),
            ]
        );

        let bare: MediaSourceInfo = serde_json::from_value(serde_json::json!({
            "Id": "bare",
            "MediaStreams": [{ "Type": "Audio", "Index": 3 }]
        }))
        .expect("a bare version");
        let described = sections(&bare);
        assert_eq!(described.len(), 1, "only the audio has anything to say");
        assert_eq!(described[0].1, ["Track 3"], "a track with nothing else is its number");
    }
}
