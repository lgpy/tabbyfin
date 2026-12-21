//! Download file-naming policy shared by playback shells.
//!
//! Directory selection, transfers, and index persistence stay at the shell edge. These rules
//! define existing on-disk names, so changing them requires persisted-data compatibility evidence.

use url::Url;

/// A single safe child folder name. No dots either: `..` would name the parent folder. A value
/// that sanitises to nothing (an empty id or account key) still names a child of the parent,
/// never the parent itself.
pub fn safe_name(value: &str) -> String {
    let name: String = value
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    if name.is_empty() { "unknown".to_owned() } else { name }
}

/// The file extension for a media source's container (`mkv`); `bin` when the server doesn't say,
/// which mpv still plays (it sniffs the content).
pub fn extension(container: Option<&str>) -> String {
    let name = container
        .unwrap_or_default()
        .split(',')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>();
    if name.is_empty() {
        "bin".to_owned()
    } else {
        name.to_ascii_lowercase()
    }
}

/// The extension in a subtitle URL, which `Client::subtitle_url` builds with the format in its
/// path (`Stream.ass`).
pub fn file_extension(url: &Url) -> String {
    url.path()
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, ext)| ext)
        .filter(|ext| (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("srt")
        .to_ascii_lowercase()
}

/// The image's format from its magic bytes, for the file name (the server sends no name).
pub fn image_extension(body: &[u8]) -> &'static str {
    match body {
        [0xFF, 0xD8, 0xFF, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        _ => "img",
    }
}

#[cfg(test)]
mod tests {
    use url::Url;

    use super::{extension, file_extension, image_extension, safe_name};

    #[test]
    fn safe_names_stay_in_one_child_folder() {
        assert_eq!(safe_name("Ab-09"), "Ab-09");
        assert_eq!(safe_name("a b/c"), "a_b_c");
        assert_eq!(safe_name("../../etc"), "______etc");
        assert_eq!(safe_name(""), "unknown");
    }

    #[test]
    fn container_extensions_are_sanitized() {
        assert_eq!(extension(Some("MKV")), "mkv");
        assert_eq!(extension(Some("mp4,webm")), "mp4");
        assert_eq!(extension(Some("M-K_V!")), "mkv");
        assert_eq!(extension(Some("!!!")), "bin");
        assert_eq!(extension(Some(",mkv")), "bin");
        assert_eq!(extension(None), "bin");
    }

    #[test]
    fn subtitle_url_extensions_are_bounded() {
        let url = |value| Url::parse(value).expect("a valid URL");
        assert_eq!(file_extension(&url("http://localhost/Stream.ASS")), "ass");
        assert_eq!(
            file_extension(&url("http://localhost/Stream.vtt?download=.jpeg")),
            "vtt"
        );
        assert_eq!(file_extension(&url("http://localhost/Stream")), "srt");
        assert_eq!(file_extension(&url("http://localhost/Stream.abcdef")), "srt");
        assert_eq!(file_extension(&url("http://localhost/Stream.s_rt")), "srt");
        assert_eq!(file_extension(&url("http://localhost/")), "srt");
    }

    #[test]
    fn image_extensions_come_from_magic_bytes() {
        assert_eq!(image_extension(&[0xFF, 0xD8, 0xFF, 0x00]), "jpg");
        assert_eq!(image_extension(&[0x89, b'P', b'N', b'G', 0x00]), "png");
        assert_eq!(image_extension(b"RIFF\x00\x00\x00\x00WEBP"), "webp");
        assert_eq!(image_extension(b"GIF89a"), "gif");
        assert_eq!(image_extension(b"not an image"), "img");
        assert_eq!(image_extension(&[]), "img");
    }
}
