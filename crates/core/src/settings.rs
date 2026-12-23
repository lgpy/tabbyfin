//! Settings choices, defaults and plugin states shared by every shell's Settings page.
//!
//! Shells draw these; the rules about what an option means, what comes back after saving it and
//! which plugins are running live here so the desktop, Rune and Android shells agree.

use jellyfin::LapseAccess;
use jellyfin::models::{BaseItemDto, CollectionType, Culture, InstalledPlugin};

use crate::config::{Config, ThemePreference};
use crate::markers::{SegmentKind, SkipAction};
use crate::playback::{Adjustments, DEFAULT_SEEK_STEP, SEEK_STEPS, seek_step_or_default};
use crate::track_languages::{MediaKind, Preference};

/// Text sizes Settings offers, in percent of the normal size.
pub const TEXT_SIZES: [u16; 5] = [90, 100, 115, 130, 150];
/// The bitrate choice that measures the connection instead of capping it.
pub const AUTOMATIC_BITRATE: i32 = -1;
/// Streaming bitrate choices in Mbit/s; 0 is no limit.
pub const BITRATES_MBPS: [i32; 10] = [0, 120, 60, 40, 20, 10, 8, 4, 2, 1];
/// Subtitle sizes Settings offers; the player's menu sets any size in 10% steps.
pub const SUBTITLE_SCALES: [f64; 6] = [0.75, 1., 1.25, 1.5, 1.75, 2.];
/// Subtitle positions Settings offers, as mpv's `sub-pos`: the bottom, then higher up.
pub const SUBTITLE_POSITIONS: [u8; 10] = [100, 95, 90, 85, 80, 70, 60, 50, 40, 30];

/// The segment kinds Settings offers skip choices for.
pub const SKIP_KINDS: [SegmentKind; 5] = [
    SegmentKind::Intro,
    SegmentKind::Recap,
    SegmentKind::Preview,
    SegmentKind::Commercial,
    SegmentKind::Outro,
];

/// The media types track languages are kept for.
pub const TRACK_MEDIA: [MediaKind; 3] = [MediaKind::Movie, MediaKind::Series, MediaKind::Anime];

/// The streaming bitrate the config effectively selects: `AUTOMATIC_BITRATE` while it measures
/// the connection, otherwise the cap in Mbit/s (0 for none).
pub fn bitrate_choice(config: &Config) -> i32 {
    match config.automatic_bitrate {
        Some(true) => AUTOMATIC_BITRATE,
        _ => config.max_streaming_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32),
    }
}

/// The config a streaming bitrate choice writes: `AUTOMATIC_BITRATE` turns measuring on and
/// leaves the saved cap alone (it's what turning measuring off goes back to), any other choice
/// turns measuring off and saves the cap in bits per second, none for no limit.
pub fn apply_bitrate(config: &mut Config, mbps: i32) {
    config.automatic_bitrate = Some(mbps == AUTOMATIC_BITRATE);
    if mbps != AUTOMATIC_BITRATE {
        config.max_streaming_bitrate = (mbps > 0).then_some(mbps as u64 * 1_000_000);
    }
}

/// The seek step the config selects.
pub fn seek_step(config: &Config) -> u32 {
    seek_step_or_default(config.seek_step)
}

/// The subtitle sizes the picker offers: the steps, plus a size set in the player when it isn't
/// one of them.
pub fn subtitle_scales(current: f64) -> Vec<f64> {
    let mut scales = SUBTITLE_SCALES.to_vec();
    if !scales.contains(&current) {
        scales.push(current);
        scales.sort_by(f64::total_cmp);
    }
    scales
}

/// The subtitle positions the picker offers: the steps, plus one set in the player when it isn't
/// one of them.
pub fn subtitle_positions(current: u8) -> Vec<u8> {
    let mut positions = SUBTITLE_POSITIONS.to_vec();
    if !positions.contains(&current) {
        positions.push(current);
        positions.sort_by(|a, b| b.cmp(a));
    }
    positions
}

/// The server's cultures as (code, name), sorted by name, one per code.
pub fn language_list(cultures: Vec<Culture>) -> Vec<(String, String)> {
    let mut languages: Vec<(String, String)> = cultures
        .into_iter()
        .filter_map(|culture| {
            let code = culture.three_letter_iso_language_name.filter(|code| !code.is_empty())?;
            Some((code, culture.display_name))
        })
        .collect();
    languages.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
    languages.dedup_by(|a, b| a.0 == b.0);
    languages
}

/// A language code's name from the server's cultures when they have it, else the bundled catalog,
/// else the code itself.
pub fn language_label(code: &str, languages: &[(&str, &str)]) -> String {
    languages
        .iter()
        .find(|(language, _)| *language == code)
        .map(|(_, label)| (*label).to_owned())
        .or_else(|| crate::track_languages::display_name(code).map(str::to_owned))
        .unwrap_or_else(|| code.to_owned())
}

/// A language code's name from the server's cultures where one matches after normalising,
/// else the bundled catalog, else the normalised code (or the given code when it isn't one).
pub fn server_language_name(code: &str, languages: &[(String, String)]) -> String {
    let Some(normalized) = crate::track_languages::normalize(code) else {
        return code.to_owned();
    };
    languages
        .iter()
        .find(|(server, _)| crate::track_languages::normalize(server).as_deref() == Some(normalized.as_str()))
        .map(|(_, name)| name.clone())
        .or_else(|| crate::track_languages::display_name(&normalized).map(str::to_owned))
        .unwrap_or(normalized)
}

/// Whether a server's plugin is Intro Skipper: by its id (the server answers GUIDs without
/// dashes, and may capitalise them), or by its name for one installed another way.
pub fn is_intro_skipper(plugin: &InstalledPlugin) -> bool {
    const INTRO_SKIPPER_ID: &str = "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b";
    let id = plugin.id.replace('-', "");
    let expected = INTRO_SKIPPER_ID.replace('-', "");
    id.eq_ignore_ascii_case(&expected) || plugin.name.eq_ignore_ascii_case("Intro Skipper")
}

/// Whether the server says the plugin is running. `Restart` waits for the next server start,
/// which still leaves its segments to be asked for; the other statuses aren't running.
pub fn plugin_is_active(plugin: &InstalledPlugin) -> bool {
    plugin.status.eq_ignore_ascii_case("Active") || plugin.status.eq_ignore_ascii_case("Restart")
}

/// What the server's installed plugins say of Intro Skipper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntroSkipperAvailability {
    /// No plugin on the server.
    Missing,
    /// The plugin is there and running.
    Available,
    /// The plugin is there but not running.
    NotActive,
}

/// Reads the plugin list for Intro Skipper. Several versions may be installed; any active match
/// counts.
pub fn intro_skipper_availability(plugins: &[InstalledPlugin]) -> IntroSkipperAvailability {
    let mut installed = plugins.iter().filter(|plugin| is_intro_skipper(plugin)).peekable();
    if installed.peek().is_none() {
        IntroSkipperAvailability::Missing
    } else if installed.any(plugin_is_active) {
        IntroSkipperAvailability::Available
    } else {
        IntroSkipperAvailability::NotActive
    }
}

/// What the LAPSE access check says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LapseAvailability {
    Available,
    NoAccess,
    /// The server has no LAPSE plugin.
    Missing,
    /// Any other failure (the session expired, the server errored).
    Failed,
}

/// Classifies the LAPSE access check's answer.
pub fn lapse_availability(result: &jellyfin::Result<LapseAccess>) -> LapseAvailability {
    match result {
        Ok(access) if access.can_edit_subtitles => LapseAvailability::Available,
        Ok(_) => LapseAvailability::NoAccess,
        Err(jellyfin::Error::NotFound) => LapseAvailability::Missing,
        Err(_) => LapseAvailability::Failed,
    }
}

/// The film and TV libraries Home's per-library switches apply to.
pub fn home_libraries(views: Vec<BaseItemDto>) -> Vec<BaseItemDto> {
    views
        .into_iter()
        .filter(|view| {
            matches!(
                view.collection_type,
                Some(CollectionType::Movies) | Some(CollectionType::TvShows)
            )
        })
        .collect()
}

/// One row of the combined audio-and-subtitles picker: the choice, whether a separator comes
/// above it, and each button's state (`None` when disabled, as Off's audio is).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackPickerRow {
    pub preference: Option<Preference>,
    pub separated: bool,
    pub audio: Option<bool>,
    pub subtitles: Option<bool>,
}

/// The rows of a combined track picker, in order: Jellyfin default, Original, Off, then the
/// languages with known ones first. Separators before the first known language and before other
/// languages keep the groups apart.
pub fn track_picker_rows(
    languages: &[(&str, &str)],
    known_len: usize,
    current_audio: &Option<Preference>,
    current_subtitles: &Option<Preference>,
) -> Vec<TrackPickerRow> {
    let mut specs = vec![None, Some(Preference::Original), Some(Preference::Off)];
    specs.extend(
        languages
            .iter()
            .map(|&(code, _)| Some(Preference::Language(code.to_owned()))),
    );
    specs
        .into_iter()
        .enumerate()
        .map(|(index, preference)| {
            let separated =
                (index == 3 && known_len > 0) || (index == 3 + known_len && languages.len() > known_len);
            let audio_enabled = index != 2;
            TrackPickerRow {
                audio: audio_enabled.then_some(current_audio == &preference),
                subtitles: Some(current_subtitles == &preference),
                preference,
                separated,
            }
        })
        .collect()
}

/// Whether the config holds a value other than the default for this appearance setting.
pub fn theme_reset(config: &Config) -> bool {
    config.theme != ThemePreference::default()
}

/// Whether the configured seek step differs from the default.
pub fn seek_step_reset(config: &Config) -> bool {
    seek_step(config) != DEFAULT_SEEK_STEP
}

/// Whether the configured default speed differs from 1x.
pub fn default_speed_reset(config: &Config) -> bool {
    config.default_speed.unwrap_or(1.) != 1.
}

/// Whether the configured streaming bitrate differs from no limit.
pub fn bitrate_reset(config: &Config) -> bool {
    bitrate_choice(config) != bitrate_choice(&Config::default())
}

/// Whether the configured cast bitrate differs from automatic.
pub fn cast_bitrate_reset(config: &Config) -> bool {
    config.cast_max_bitrate.is_some_and(|bps| bps > 0)
}

/// The cast bitrate in Mbit/s as the picker shows it: 0 leaves it to the TV.
pub fn cast_bitrate_choice(config: &Config) -> i32 {
    config.cast_max_bitrate.map_or(0, |bps| (bps / 1_000_000) as i32)
}

/// The skip action Settings offers for a segment kind, and whether it's off its default.
pub fn skip_choice(config: &Config, kind: SegmentKind) -> (SkipAction, bool) {
    let action = config.skip_actions.get(kind);
    (action, action != crate::markers::SkipActions::default_for(kind))
}

/// The subtitle position in effect, with `Adjustments::BOTTOM` when unset.
pub fn subtitle_position(config: &Config) -> u8 {
    config.subtitle_position.unwrap_or(Adjustments::BOTTOM)
}

/// The subtitle scale in effect, with 1.0 when unset.
pub fn subtitle_scale(config: &Config) -> f64 {
    config.subtitle_scale.unwrap_or(1.)
}

/// The default speed in effect, with 1x when unset.
pub fn default_speed(config: &Config) -> f64 {
    config.default_speed.unwrap_or(1.)
}

/// Whether the config's text size is set rather than following the system's.
pub fn text_size_reset(config: &Config) -> bool {
    config.text_size.is_some()
}

/// Whether the config's language is set rather than following the system's.
pub fn language_reset(config: &Config) -> bool {
    config.language.is_some()
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, CollectionType, Culture, InstalledPlugin};

    use super::{
        AUTOMATIC_BITRATE, BITRATES_MBPS, LapseAvailability, SUBTITLE_POSITIONS, SUBTITLE_SCALES,
        TrackPickerRow, apply_bitrate, bitrate_choice, home_libraries, intro_skipper_availability,
        is_intro_skipper, lapse_availability, language_list, plugin_is_active, subtitle_positions,
        subtitle_scales, track_picker_rows,
    };
    use crate::config::{Config, ThemePreference};
    use crate::track_languages::Preference;

    #[test]
    fn every_bitrate_choice_reads_back() {
        for mbps in std::iter::once(AUTOMATIC_BITRATE).chain(BITRATES_MBPS) {
            let mut config = Config::default();
            apply_bitrate(&mut config, mbps);
            assert_eq!(bitrate_choice(&config), mbps, "{mbps} Mbit/s");
        }
    }

    #[test]
    fn automatic_keeps_the_cap_it_replaces() {
        let mut config = Config {
            max_streaming_bitrate: Some(20_000_000),
            ..Default::default()
        };
        apply_bitrate(&mut config, AUTOMATIC_BITRATE);
        assert_eq!(config.automatic_bitrate, Some(true));
        assert_eq!(config.max_streaming_bitrate, Some(20_000_000));
    }

    #[test]
    fn a_cap_turns_measuring_off() {
        let mut config = Config {
            automatic_bitrate: Some(true),
            ..Default::default()
        };
        apply_bitrate(&mut config, 8);
        assert_eq!(config.automatic_bitrate, Some(false));
        assert_eq!(config.max_streaming_bitrate, Some(8_000_000));
        apply_bitrate(&mut config, 0);
        assert_eq!(config.max_streaming_bitrate, None);
    }

    #[test]
    fn the_players_subtitle_position_joins_the_steps() {
        assert_eq!(subtitle_positions(100), SUBTITLE_POSITIONS.to_vec());
        assert_eq!(subtitle_positions(75), [100, 95, 90, 85, 80, 75, 70, 60, 50, 40, 30]);
    }

    #[test]
    fn the_players_subtitle_size_joins_the_steps() {
        assert_eq!(subtitle_scales(1.), SUBTITLE_SCALES.to_vec());
        assert_eq!(subtitle_scales(1.15), [0.75, 1., 1.15, 1.25, 1.5, 1.75, 2.]);
    }

    #[test]
    fn the_defaults_the_page_shows() {
        let config = Config::default();
        assert_eq!(config.theme, ThemePreference::System);
        assert_eq!(config.text_size, None);
        assert_eq!(config.animations, None);
        assert_eq!(config.hide_spoilers, None);
        assert_eq!(config.autoplay_next_episode, None);
        assert!(config.skip_actions.is_default());
        assert_eq!(config.seek_step, None);
        assert_eq!(config.default_speed, None);
        assert_eq!(config.prefer_hevc, None);
        assert_eq!(config.check_for_updates, None);
        assert_eq!(config.subtitle_color, None);
        assert_eq!(config.subtitle_style, None);
        assert_eq!(config.subtitle_scale, None);
        assert_eq!(config.subtitle_position, None);
        assert_eq!(bitrate_choice(&config), 0);
    }

    #[test]
    fn intro_skipper_is_found_by_id_or_name_and_must_be_active() {
        const INTRO_SKIPPER_ID: &str = "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b";
        let plugin = |id: &str, name: &str, status: &str| InstalledPlugin {
            id: id.into(),
            name: name.into(),
            status: status.into(),
            ..Default::default()
        };
        assert!(is_intro_skipper(&plugin(INTRO_SKIPPER_ID, "Intro Skipper", "Active")));
        assert!(is_intro_skipper(&plugin(
            &INTRO_SKIPPER_ID.replace('-', "").to_uppercase(),
            "",
            "Active"
        )));
        assert!(is_intro_skipper(&plugin("", "intro skipper", "Active")));
        assert!(!is_intro_skipper(&plugin("", "Intro Skipper Legacy", "Active")));
        assert!(!is_intro_skipper(&plugin("other", "Other", "Active")));

        assert!(plugin_is_active(&plugin("", "", "Active")));
        assert!(plugin_is_active(&plugin("", "", "Restart")));
        for status in ["Disabled", "Malfunctioned", "NotSupported", "Superseded"] {
            assert!(!plugin_is_active(&plugin("", "", status)), "{status}");
        }
    }

    #[test]
    fn the_intro_skipper_status_reads_the_plugin_list() {
        let listed = |status: &str| InstalledPlugin {
            id: "c83d86bb-a1e0-4c35-a113-e2101cf4ee6b".into(),
            status: status.into(),
            ..Default::default()
        };
        assert_eq!(
            intro_skipper_availability(&[]),
            super::IntroSkipperAvailability::Missing
        );
        assert_eq!(
            intro_skipper_availability(&[listed("Active")]),
            super::IntroSkipperAvailability::Available
        );
        assert_eq!(
            intro_skipper_availability(&[listed("Restart")]),
            super::IntroSkipperAvailability::Available
        );
        assert_eq!(
            intro_skipper_availability(&[listed("Disabled")]),
            super::IntroSkipperAvailability::NotActive
        );
        assert_eq!(
            intro_skipper_availability(&[listed("Superseded"), listed("Active")]),
            super::IntroSkipperAvailability::Available
        );
        assert_eq!(
            intro_skipper_availability(&[listed("Disabled"), listed("Malfunctioned")]),
            super::IntroSkipperAvailability::NotActive
        );
    }

    #[test]
    fn lapse_access_results_become_the_states_the_section_shows() {
        assert_eq!(
            lapse_availability(&Ok(jellyfin::LapseAccess {
                can_edit_subtitles: true,
                is_administrator: false,
            })),
            LapseAvailability::Available
        );
        assert_eq!(
            lapse_availability(&Ok(jellyfin::LapseAccess {
                can_edit_subtitles: false,
                is_administrator: true,
            })),
            LapseAvailability::NoAccess
        );
        assert_eq!(
            lapse_availability(&Err(jellyfin::Error::NotFound)),
            LapseAvailability::Missing
        );
        assert_eq!(
            lapse_availability(&Err(jellyfin::Error::Forbidden)),
            LapseAvailability::Failed
        );
    }

    #[test]
    fn languages_are_sorted_by_name_once_each() {
        let culture = |name: &str, code: Option<&str>| Culture {
            display_name: name.into(),
            three_letter_iso_language_name: code.map(Into::into),
        };
        let languages = language_list(vec![
            culture("Japanese", Some("jpn")),
            culture("english", Some("eng")),
            culture("Unknown", None),
            culture("Japanese (Japan)", Some("jpn")),
            culture("Empty", Some("")),
        ]);
        assert_eq!(
            languages,
            [
                ("eng".to_string(), "english".to_string()),
                ("jpn".to_string(), "Japanese".to_string())
            ]
        );
    }

    #[test]
    fn home_libraries_keep_only_film_and_tv_views() {
        let view = |kind: Option<CollectionType>| BaseItemDto {
            collection_type: kind,
            ..BaseItemDto::default()
        };
        let kept = home_libraries(vec![
            view(Some(CollectionType::Movies)),
            view(Some(CollectionType::Music)),
            view(Some(CollectionType::TvShows)),
            view(None),
        ]);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn the_track_picker_marks_each_side_and_separates_the_language_groups() {
        let languages = [("ja", "Japanese"), ("pt", "Portuguese"), ("fr", "French")];
        let audio = Some(Preference::Original);
        let subtitles = Some(Preference::Language("fr".into()));
        let rows = track_picker_rows(&languages, 2, &audio, &subtitles);
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows[0],
            TrackPickerRow {
                preference: None,
                separated: false,
                audio: Some(false),
                subtitles: Some(false),
            }
        );
        assert_eq!(rows[1].audio, Some(true));
        assert_eq!(rows[2].audio, None, "Off has no audio track");
        assert!(rows[3].separated, "separator before the known languages");
        assert!(!rows[4].separated);
        assert!(rows[5].separated, "separator before the other languages");
        assert_eq!(rows[5].preference, Some(Preference::Language("fr".into())));
        assert_eq!(rows[5].subtitles, Some(true));
        assert_ne!(rows[3].audio, Some(true));

        // With no known languages the first language still starts a group.
        let rows = track_picker_rows(&languages, 0, &None, &None);
        assert!(rows[3].separated);
        assert!(!rows[1].separated);
    }
}
