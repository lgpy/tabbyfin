//! Setting-row descriptions: each row's label, what it does, the config key it saves under,
//! and the default that applies while that key is unset.

use tabbyfin_core::markers::SegmentKind;
use tabbyfin_i18n::tr;

use super::model::{Pane, Row, info_row, note_row, plain, setting};

pub(super) fn language_row() -> Row {
    plain(
        Pane::Appearance,
        "language",
        tr!("settings-language"),
        "language",
        tr!("settings-language-unset"),
    )
    .with_detail(tr!("settings-language-detail"))
}
pub(super) fn theme_row() -> Row {
    plain(
        Pane::Appearance,
        "theme",
        tr!("settings-theme"),
        "theme",
        tr!("settings-theme-unset"),
    )
    .with_detail(tr!("settings-theme-detail"))
}
pub(super) fn text_size_row() -> Row {
    plain(
        Pane::Appearance,
        "text_size",
        tr!("settings-text-size"),
        "text_size",
        tr!("settings-text-size-unset"),
    )
    .with_detail(tr!("settings-text-size-detail"))
}
pub(super) fn animations_row() -> Row {
    plain(
        Pane::Appearance,
        "animations",
        tr!("settings-animations"),
        "animations",
        tr!("settings-animations-unset"),
    )
    .with_detail(tr!("settings-animations-detail"))
}
pub(super) fn spoilers_row() -> Row {
    setting(
        Pane::Appearance,
        "hide_spoilers",
        tr!("settings-spoilers"),
        tr!("settings-spoilers-description"),
        "hide_spoilers",
        tr!("settings-spoilers-unset"),
    )
    .with_detail(tr!("settings-spoilers-detail"))
}

pub(super) fn track_languages_note_row() -> Row {
    note_row(
        Pane::TrackLanguages,
        "track-languages-note",
        tr!("settings-track-languages-note"),
    )
}

pub(super) fn known_languages_row() -> Row {
    setting(
        Pane::TrackLanguages,
        "known_languages",
        tr!("settings-known-languages"),
        tr!("settings-known-languages-description"),
        "track_languages.known",
        String::new(),
    )
}

pub(super) const TRACK_MEDIA: [tabbyfin_core::track_languages::MediaKind; 3] = [
    tabbyfin_core::track_languages::MediaKind::Movie,
    tabbyfin_core::track_languages::MediaKind::Series,
    tabbyfin_core::track_languages::MediaKind::Anime,
];

pub(super) fn track_languages_row(kind: tabbyfin_core::track_languages::MediaKind) -> Row {
    use tabbyfin_core::track_languages::MediaKind;
    let (id, label, description, key) = match kind {
        MediaKind::Movie => (
            "movie_tracks",
            tr!("settings-movie-tracks"),
            tr!("settings-movie-tracks-description"),
            "track_languages.movie.audio, track_languages.movie.subtitles",
        ),
        MediaKind::Series => (
            "series_tracks",
            tr!("settings-series-tracks"),
            tr!("settings-series-tracks-description"),
            "track_languages.series.audio, track_languages.series.subtitles",
        ),
        MediaKind::Anime => (
            "anime_tracks",
            tr!("settings-anime-tracks"),
            tr!("settings-anime-tracks-description"),
            "track_languages.anime.audio, track_languages.anime.subtitles",
        ),
    };
    setting(
        Pane::TrackLanguages,
        id,
        label,
        description,
        key,
        tr!("settings-track-language-server"),
    )
}

pub(super) fn autoplay_row() -> Row {
    plain(
        Pane::Playback,
        "autoplay_next_episode",
        tr!("settings-autoplay"),
        "autoplay_next_episode",
        tr!("settings-autoplay-unset"),
    )
}
pub(super) const SKIP_KINDS: [SegmentKind; 5] = [
    SegmentKind::Intro,
    SegmentKind::Recap,
    SegmentKind::Preview,
    SegmentKind::Commercial,
    SegmentKind::Outro,
];
pub(super) fn skip_row(kind: SegmentKind) -> Row {
    let (id, label, key, unset, detail) = match kind {
        SegmentKind::Intro => (
            "skip_intro",
            tr!("settings-skip-intro"),
            "skip_actions.intro",
            tr!("settings-skip-intro-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Recap => (
            "skip_recap",
            tr!("settings-skip-recap"),
            "skip_actions.recap",
            tr!("settings-skip-recap-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Preview => (
            "skip_preview",
            tr!("settings-skip-preview"),
            "skip_actions.preview",
            tr!("settings-skip-preview-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Commercial => (
            "skip_commercial",
            tr!("settings-skip-commercial"),
            "skip_actions.commercial",
            tr!("settings-skip-commercial-unset"),
            tr!("settings-skip-detail"),
        ),
        SegmentKind::Outro => (
            "skip_outro",
            tr!("settings-skip-credits"),
            "skip_actions.outro",
            tr!("settings-skip-credits-unset"),
            tr!("settings-skip-credits-detail"),
        ),
    };
    plain(Pane::IntroSkipper, id, label, key, unset).with_detail(detail)
}
pub(super) fn seek_step_row() -> Row {
    setting(
        Pane::Playback,
        "seek_step",
        tr!("settings-seek-step"),
        tr!("settings-seek-step-description"),
        "seek_step",
        tr!("settings-seek-step-unset"),
    )
    .with_detail(tr!("settings-seek-step-detail"))
}
pub(super) fn default_speed_row() -> Row {
    plain(
        Pane::Playback,
        "default_speed",
        tr!("settings-default-speed"),
        "default_speed",
        tr!("settings-default-speed-unset"),
    )
    .with_detail(tr!("settings-default-speed-detail"))
}
pub(super) fn bitrate_row() -> Row {
    setting(
        Pane::Playback,
        "bitrate",
        tr!("settings-bitrate"),
        tr!("settings-bitrate-description"),
        "max_streaming_bitrate",
        tr!("settings-bitrate-unset"),
    )
    .with_detail(tr!("settings-bitrate-detail"))
}
pub(super) fn cast_bitrate_row() -> Row {
    setting(
        Pane::Playback,
        "cast_bitrate",
        tr!("settings-cast-bitrate"),
        tr!("settings-cast-bitrate-description"),
        "cast_max_bitrate",
        tr!("settings-cast-bitrate-unset"),
    )
    .with_detail(tr!("settings-cast-bitrate-detail"))
}
pub(super) fn hevc_row() -> Row {
    plain(
        Pane::Playback,
        "prefer_hevc",
        tr!("settings-hevc"),
        "prefer_hevc",
        tr!("settings-hevc-unset"),
    )
    .with_detail(tr!("settings-hevc-detail"))
}
pub(super) fn av1_row() -> Row {
    plain(
        Pane::Playback,
        "prefer_av1",
        tr!("settings-av1"),
        "prefer_av1",
        tr!("settings-av1-unset"),
    )
    .with_detail(tr!("settings-av1-detail"))
}

pub(super) fn player_row() -> Row {
    plain(
        Pane::Playback,
        "player",
        tr!("settings-player"),
        "android_player",
        tr!("settings-player-unset"),
    )
    .with_detail(tr!("settings-player-detail"))
}

pub(super) fn audio_device_row() -> Row {
    plain(
        Pane::Audio,
        "audio_device",
        tr!("settings-audio-device"),
        "audio_device",
        tr!("settings-audio-device-unset"),
    )
    .with_detail(tr!("settings-audio-device-detail"))
}
pub(super) fn audio_channels_row() -> Row {
    plain(
        Pane::Audio,
        "audio_channels",
        tr!("settings-audio-channels"),
        "audio_channels",
        tr!("settings-audio-channels-unset"),
    )
    .with_detail(tr!("settings-audio-channels-detail"))
}
pub(super) fn passthrough_ac3_row() -> Row {
    plain(
        Pane::Audio,
        "passthrough_ac3",
        tr!("settings-passthrough-ac3"),
        "passthrough_ac3",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-ac3-detail"))
}
pub(super) fn passthrough_eac3_row() -> Row {
    plain(
        Pane::Audio,
        "passthrough_eac3",
        tr!("settings-passthrough-eac3"),
        "passthrough_eac3",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-eac3-detail"))
}
pub(super) fn passthrough_dts_row() -> Row {
    plain(
        Pane::Audio,
        "passthrough_dts",
        tr!("settings-passthrough-dts"),
        "passthrough_dts",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-dts-detail"))
}
pub(super) fn passthrough_dts_hd_row() -> Row {
    plain(
        Pane::Audio,
        "passthrough_dts_hd",
        tr!("settings-passthrough-dts-hd"),
        "passthrough_dts_hd",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-dts-hd-detail"))
}
pub(super) fn passthrough_truehd_row() -> Row {
    plain(
        Pane::Audio,
        "passthrough_truehd",
        tr!("settings-passthrough-truehd"),
        "passthrough_truehd",
        tr!("settings-passthrough-unset"),
    )
    .with_detail(tr!("settings-passthrough-truehd-detail"))
}
pub(super) fn volume_boost_row() -> Row {
    plain(
        Pane::Audio,
        "volume_boost",
        tr!("settings-volume-boost"),
        "volume_boost",
        tr!("settings-volume-boost-unset"),
    )
    .with_detail(tr!("settings-volume-boost-detail"))
}
pub(super) fn audio_exclusive_row() -> Row {
    plain(
        Pane::Audio,
        "audio_exclusive",
        tr!("settings-audio-exclusive"),
        "audio_exclusive",
        tr!("settings-audio-exclusive-unset"),
    )
    .with_detail(tr!("settings-audio-exclusive-detail"))
}

pub(super) fn subtitles_note_row() -> Row {
    note_row(Pane::Subtitles, "subtitles-note", tr!("settings-subtitles-note"))
}
pub(super) fn subtitle_color_row() -> Row {
    plain(
        Pane::Subtitles,
        "subtitle_color",
        tr!("settings-subtitle-color"),
        "subtitle_color",
        tr!("settings-subtitle-color-unset"),
    )
    .with_detail(tr!("settings-subtitle-color-detail"))
}
pub(super) fn subtitle_style_row() -> Row {
    plain(
        Pane::Subtitles,
        "subtitle_style",
        tr!("settings-subtitle-style"),
        "subtitle_style",
        tr!("settings-subtitle-style-unset"),
    )
    .with_detail(tr!("settings-subtitle-style-detail"))
}
pub(super) fn subtitle_size_row() -> Row {
    setting(
        Pane::Subtitles,
        "subtitle_size",
        tr!("settings-subtitle-size"),
        tr!("settings-subtitle-size-description"),
        "subtitle_scale",
        tr!("settings-subtitle-size-unset"),
    )
    .with_detail(tr!("settings-subtitle-size-detail"))
}
pub(super) fn subtitle_position_row() -> Row {
    plain(
        Pane::Subtitles,
        "subtitle_position",
        tr!("settings-subtitle-position"),
        "subtitle_position",
        tr!("settings-subtitle-position-unset"),
    )
    .with_detail(tr!("settings-subtitle-position-detail"))
}

pub(super) fn subtitle_sync_row() -> Row {
    plain(
        Pane::SubtitleSync,
        "subtitle_sync",
        tr!("settings-subtitle-sync"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-subtitle-sync-detail"))
}
pub(super) fn subtitle_sync_guide_row() -> Row {
    plain(
        Pane::SubtitleSync,
        "subtitle_sync_guide",
        tr!("settings-subtitle-sync-guide"),
        "",
        String::new(),
    )
}
pub(super) fn intro_skipper_row() -> Row {
    plain(
        Pane::IntroSkipper,
        "intro_skipper",
        tr!("settings-intro-skipper"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-intro-skipper-detail"))
}
pub(super) fn intro_skipper_guide_row() -> Row {
    setting(
        Pane::IntroSkipper,
        "intro_skipper_guide",
        tr!("settings-intro-skipper-guide"),
        tr!("settings-intro-skipper-guide-description"),
        "",
        String::new(),
    )
}
pub(super) fn subtitle_sync_auto_select_row() -> Row {
    setting(
        Pane::SubtitleSync,
        "subtitle_sync_auto_select",
        tr!("settings-subtitle-sync-auto-select"),
        tr!("settings-subtitle-sync-auto-select-description"),
        "subtitle_sync_auto_select",
        tr!("settings-subtitle-sync-auto-select-unset"),
    )
    .with_detail(tr!("settings-subtitle-sync-auto-select-detail"))
}
pub(super) fn subtitle_sync_reset_delay_row() -> Row {
    plain(
        Pane::SubtitleSync,
        "subtitle_sync_reset_delay",
        tr!("settings-subtitle-sync-reset-delay"),
        "subtitle_sync_reset_delay",
        tr!("settings-subtitle-sync-reset-delay-unset"),
    )
    .with_detail(tr!("settings-subtitle-sync-reset-delay-detail"))
}

pub(super) fn wifi_only_row() -> Row {
    plain(
        Pane::Downloads,
        "download_wifi_only",
        tr!("settings-wifi-only"),
        "download_wifi_only",
        tr!("settings-wifi-only-unset"),
    )
    .with_detail(tr!("settings-wifi-only-detail"))
}
pub(super) fn downloads_folder_row() -> Row {
    setting(
        Pane::Downloads,
        "downloads_folder",
        tr!("settings-downloads-folder"),
        tr!("settings-downloads-folder-description"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-downloads-folder-detail"))
}

pub(super) fn image_cache_row() -> Row {
    setting(
        Pane::Storage,
        "image_cache",
        tr!("settings-image-cache"),
        tr!("settings-image-cache-description"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-image-cache-detail"))
}
pub(super) fn logs_row() -> Row {
    setting(
        Pane::Storage,
        "logs",
        tr!("settings-logs"),
        tr!("settings-logs-description"),
        "",
        String::new(),
    )
    .with_detail(tr!("settings-logs-detail"))
}

pub(super) fn version_row() -> Row {
    info_row(Pane::About, "version", tr!("settings-version"))
}
pub(super) fn check_for_updates_row() -> Row {
    setting(
        Pane::About,
        "check_for_updates",
        tr!("settings-check-for-updates"),
        tr!("settings-check-for-updates-description"),
        "check_for_updates",
        tr!("settings-check-for-updates-unset"),
    )
    .with_detail(tr!("settings-check-for-updates-detail"))
}

pub(super) fn user_row() -> Row {
    info_row(Pane::Account, "user", tr!("settings-user"))
}
pub(super) fn server_row() -> Row {
    info_row(Pane::Account, "server", tr!("settings-server"))
}
pub(super) fn address_row() -> Row {
    info_row(Pane::Account, "address", tr!("settings-address"))
}
pub(super) fn server_version_row() -> Row {
    info_row(Pane::Account, "server_version", tr!("settings-server-version"))
}

pub(super) fn languages_note_row() -> Row {
    note_row(Pane::Languages, "languages-note", tr!("settings-languages-note"))
}
pub(super) fn audio_language_row() -> Row {
    plain(
        Pane::Languages,
        "audio_language",
        tr!("settings-audio-language"),
        "AudioLanguagePreference",
        String::new(),
    )
}
pub(super) fn play_default_audio_row() -> Row {
    setting(
        Pane::Languages,
        "play_default_audio",
        tr!("settings-play-default-audio"),
        tr!("settings-play-default-audio-description"),
        "PlayDefaultAudioTrack",
        String::new(),
    )
}
pub(super) fn remember_audio_row() -> Row {
    setting(
        Pane::Languages,
        "remember_audio",
        tr!("settings-remember-audio"),
        tr!("settings-remember-audio-description"),
        "RememberAudioSelections",
        String::new(),
    )
}
pub(super) fn subtitle_language_row() -> Row {
    setting(
        Pane::Languages,
        "subtitle_language",
        tr!("settings-subtitle-language"),
        tr!("settings-subtitle-language-description"),
        "SubtitleLanguagePreference",
        String::new(),
    )
}
pub(super) fn subtitle_mode_row() -> Row {
    setting(
        Pane::Languages,
        "subtitle_mode",
        tr!("settings-subtitle-mode"),
        tr!("settings-subtitle-mode-description"),
        "SubtitleMode",
        String::new(),
    )
    .with_detail(tr!("settings-subtitle-mode-detail"))
}
pub(super) fn remember_subtitles_row() -> Row {
    setting(
        Pane::Languages,
        "remember_subtitles",
        tr!("settings-remember-subtitles"),
        tr!("settings-remember-subtitles-description"),
        "RememberSubtitleSelections",
        String::new(),
    )
}

pub(super) fn home_note_row() -> Row {
    note_row(Pane::Home, "home-note", tr!("settings-home-note"))
}
pub(super) fn hide_watched_in_latest_row() -> Row {
    setting(
        Pane::Home,
        "hide_watched_in_latest",
        tr!("settings-hide-watched-in-latest"),
        String::new(),
        "home.hide_watched_in_latest",
        tr!("settings-hide-watched-in-latest-unset"),
    )
}
pub(super) fn latest_library_row(library: &jellyfin::models::BaseItemDto) -> Row {
    setting(
        Pane::Home,
        format!("latest_library_{}", library.id),
        tr!("settings-latest-library", library = library.name.clone()),
        String::new(),
        "home.latest_hidden",
        tr!("settings-on").to_lowercase(),
    )
}
