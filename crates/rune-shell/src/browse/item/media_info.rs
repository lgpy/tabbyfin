//! *Media info*, from an item's More menu: what the version the page has chosen is made of.

use jellyfin::models::{BaseItemDto, MediaSourceInfo, MediaStream, MediaStreamType};
use rune::{El, col, row};
use tabbyfin_i18n::tr;

use super::ItemPage;
use super::spotlight::selected_source;
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{Button, Dialog, dialog_heading, phrase};

/// A version's tracks and file, in sections that have something to say.
pub(crate) struct MediaInfo {
    /// The item's name and the version's, when it has one: the dialog's subtitle.
    subtitle: String,
    sections: Vec<(String, Vec<String>)>,
}

impl MediaInfo {
    pub(crate) fn new(name: &str, source: &MediaSourceInfo) -> Self {
        let subtitle = match source
            .name
            .as_deref()
            .filter(|version| !version.is_empty() && *version != name)
        {
            Some(version) => format!("{name} · {version}"),
            None => name.to_owned(),
        };
        Self {
            subtitle,
            sections: sections(source),
        }
    }
}

impl Dialog for MediaInfo {
    fn width(&self) -> f32 {
        560.
    }

    fn view(&self, scene: Scene) -> El {
        let look = scene.look;
        let mut body = col().w_full().gap(14.);
        if self.sections.is_empty() {
            body = body.child(phrase(look, theme::SM, look.ink_muted, tr!("media-info-none")).key("media-info-none"));
        }
        for (index, (name, lines)) in self.sections.iter().enumerate() {
            body = body.child(section(look, index, name, lines));
        }
        col()
            .w_full()
            .child(dialog_heading(look, tr!("media-info"), Some(self.subtitle.clone())))
            .child(body)
            .child(
                row().w_full().pt(20.).justify_end().child(
                    Button::brand("media-info-close", tr!("player-close"))
                        .build(look)
                        .default_button()
                        .on_press(|state: &mut State| state.close_dialog()),
                ),
            )
    }
}

/// A section: its name in the muted column, its lines beside it.
fn section(look: crate::theme::Look, index: usize, name: &str, lines: &[String]) -> El {
    let label = phrase(look, theme::SM, look.ink_muted, name)
        .key(format!("media-info-section-{index}"))
        .w(96.)
        .shrink_by(0.);
    let lines = col()
        .grow(1.)
        .min_w(0.)
        .gap(4.)
        .children(lines.iter().map(|line| phrase(look, theme::SM, look.ink, line.clone())));
    row().w_full().items_start().child(label).child(lines)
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

/// `1080p · H264 · SDR · 23.976 fps · 8.2 Mb/s`.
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
        parts.push(format!("{} fps", tabbyfin_i18n::decimal(rate)));
    }
    parts.extend(stream.bit_rate.and_then(bitrate));
    parts.join(" · ")
}

/// `English · 5.1 · AC3 · 640 kb/s · Default`.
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
    parts.join(" · ")
}

/// The subtitle tracks, those of the same format and flags on one line.
fn subtitle_lines(source: &MediaSourceInfo) -> Vec<String> {
    // Each format's tail (`SRT · External`) and its languages, in the order they first appear.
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
            .join(" · ");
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
                .into_iter()
                .map(|(name, count)| if count > 1 { format!("{name} x{count}") } else { name })
                .collect::<Vec<_>>()
                .join(", ");
            if tail.is_empty() {
                names
            } else {
                format!("{names} · {tail}")
            }
        })
        .collect()
}

/// The short name players use for a subtitle format, where FFmpeg's is long: `subrip` is SRT.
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

/// `MKV · 6.1 GB · 9.1 Mb/s`, or `None` when the server says none of it.
fn file_line(source: &MediaSourceInfo) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(container) = source.container.as_deref().filter(|container| !container.is_empty()) {
        // A container the server lists several names for (`mov,mp4,m4a`) is its first.
        parts.push(container.split(',').next().unwrap_or(container).to_uppercase());
    }
    if let Some(size) = source.size.filter(|size| *size > 0) {
        parts.push(tabbyfin_engine::downloads::bytes(size as u64));
    }
    parts.extend(source.bitrate.and_then(bitrate));
    (!parts.is_empty()).then(|| parts.join(" · "))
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

/// A stream language code in its own name: `eng` is English, `pt-br` Brazilian Portuguese. A
/// code this doesn't know is upper-cased.
fn language_name(code: &str) -> String {
    match code.to_ascii_lowercase().as_str() {
        "eng" | "en" | "en-us" | "en-gb" => "English",
        "spa" | "es" | "es-es" => "Spanish",
        "por" | "pt" => "Portuguese",
        "pt-br" => "Brazilian Portuguese",
        "fra" | "fre" | "fr" => "French",
        "deu" | "ger" | "de" => "German",
        "ita" | "it" => "Italian",
        "jpn" | "ja" => "Japanese",
        "kor" | "ko" => "Korean",
        "zho" | "chi" | "zh" => "Chinese",
        "rus" | "ru" => "Russian",
        "nld" | "dut" | "nl" => "Dutch",
        "swe" | "sv" => "Swedish",
        "nor" | "no" => "Norwegian",
        "dan" | "da" => "Danish",
        "fin" | "fi" => "Finnish",
        "pol" | "pl" => "Polish",
        "tur" | "tr" => "Turkish",
        "ara" | "ar" => "Arabic",
        "hin" | "hi" => "Hindi",
        "heb" | "he" => "Hebrew",
        "ell" | "gre" | "el" => "Greek",
        "ces" | "cze" | "cs" => "Czech",
        "hun" | "hu" => "Hungarian",
        "ron" | "rum" | "ro" => "Romanian",
        "ukr" | "uk" => "Ukrainian",
        "cat" | "ca" => "Catalan",
        "glg" | "gl" => "Galician",
        "eus" | "baq" | "eu" => "Basque",
        "bul" | "bg" => "Bulgarian",
        "hrv" | "scr" | "hr" => "Croatian",
        "srp" | "scc" | "sr" => "Serbian",
        "slk" | "slo" | "sk" => "Slovak",
        "slv" | "sl" => "Slovenian",
        "est" | "et" => "Estonian",
        "lav" | "lv" => "Latvian",
        "lit" | "lt" => "Lithuanian",
        "isl" | "ice" | "is" => "Icelandic",
        "ind" | "id" => "Indonesian",
        "msa" | "may" | "ms" => "Malay",
        "tha" | "th" => "Thai",
        "vie" | "vi" => "Vietnamese",
        "fil" | "tl" | "tgl" => "Filipino",
        "fas" | "per" | "fa" => "Persian",
        "ben" | "bn" => "Bengali",
        "tam" | "ta" => "Tamil",
        "tel" | "te" => "Telugu",
        other => return other.to_uppercase(),
    }
    .to_owned()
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
            tabbyfin_i18n::decimal(format!("{:.1}", bits as f64 / 1_000_000.))
        )),
        _ => Some(format!("{} kb/s", (bits as f64 / 1000.).round())),
    }
}

impl State {
    /// Opens *Media info* for `item`, on the version its page shows when that page is open.
    pub(crate) fn open_media_info(&mut self, item: &BaseItemDto) {
        let version = self
            .page::<ItemPage>()
            .filter(|page| matches!(&page.data, crate::browse::Load::Loaded(data) if data.item.id == item.id))
            .map_or(0, |page| page.version);
        if let Some(source) = selected_source(item, version) {
            self.open_dialog(MediaInfo::new(&item.name, source));
        }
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
        assert_eq!(
            lines,
            [
                ("Video", vec!["1080p · H264 · SDR · 23.976 fps · 8.2 Mb/s"]),
                ("Audio", vec!["English · 5.1 · AC3 · 640 kb/s · Default"]),
                (
                    "Subtitles",
                    vec![
                        "Portuguese · SRT · Forced · External",
                        "English x2, Bulgarian · SRT",
                        "Track 6 · PGS",
                    ]
                ),
                ("File", vec!["MOV · 6.1 GB · 9.1 Mb/s"]),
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
