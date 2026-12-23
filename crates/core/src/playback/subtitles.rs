//! Subtitle selection shared by local playback and casting.

/// A subtitle track choice. Stream indexes are Jellyfin's `MediaStream.Index`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SubtitleChoice {
    /// Leave the choice to the server's and user's automatic defaults.
    #[default]
    Auto,
    /// Turn subtitles off.
    Off,
    /// Select this subtitle stream.
    Stream(i32),
}

/// The Jellyfin/receiver subtitle stream index for a choice: `-1` turns subtitles off and `None`
/// leaves the choice automatic.
pub fn subtitle_index(choice: SubtitleChoice) -> Option<i32> {
    match choice {
        SubtitleChoice::Stream(index) => Some(index),
        SubtitleChoice::Off => Some(-1),
        SubtitleChoice::Auto => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{SubtitleChoice, subtitle_index};

    #[test]
    fn subtitle_choices_keep_their_jellyfin_index_meaning() {
        assert_eq!(SubtitleChoice::default(), SubtitleChoice::Auto);
        assert_eq!(subtitle_index(SubtitleChoice::Auto), None);
        assert_eq!(subtitle_index(SubtitleChoice::Off), Some(-1));
        assert_eq!(subtitle_index(SubtitleChoice::Stream(4)), Some(4));
    }
}
