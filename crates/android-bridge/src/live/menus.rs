//! What the player's menus show and change.
//!
//! The menu records are made from what plays now on the engine's thread: the choices, the words
//! the core and engine format for them, the chapter pictures, the quality of the stream and the
//! playback statistics. Each change goes back to the engine: adjustments through `Services::adjust`,
//! the rest through the playback services, and subtitle search, downloading and sync through
//! `engine::subtitles`.

use jellyfin::ImageRequest;
use jellyfin::models::{ImageType, MediaStreamType};
use tabbyfin_core::playback::{AdjustmentStep, SubtitleChoice};
use tabbyfin_engine::playback::{Adjustments, Aspect, UiCommand};
use tabbyfin_engine::services::Services;
use tabbyfin_engine::toast::Toast;
use tabbyfin_engine::{info, markers, menus as engine_menus, subtitles, tracks};
use tabbyfin_i18n::tr;

use super::pages::Track;
use super::player::Shape;
use super::{LiveSession, millis};
use crate::error::BridgeError;

/// How wide a chapter's picture is asked for, in pixels: twice the 128-point row picture.
const CHAPTER_PX: u32 = 256;

/// One playback statistic, or one line describing what plays now.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct InfoRow {
    pub label: String,
    pub value: String,
}

/// One choice of a speed, with its finished word and whether it's the speed playing.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerSpeed {
    pub speed: f64,
    pub label: String,
    pub chosen: bool,
}

/// One picture shape, with its finished word and whether it's the shape playing.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerShape {
    pub shape: Shape,
    pub label: String,
    pub chosen: bool,
}

/// One chapter of what plays, with its picture and the moment it starts.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerChapter {
    pub name: String,
    pub time: String,
    pub start_ms: u64,
    pub image: Option<String>,
    pub current: bool,
}

/// What the player's menus are built from while something plays.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerMenuData {
    /// The account may search this item for subtitles.
    pub can_search_subtitles: bool,
    /// The subtitles tab offers sync: there are subtitles to sync and this session may sync.
    pub can_sync_subtitle: bool,
    /// The external subtitle file playing now, to pick first in the sync list.
    pub sync_preferred: Option<String>,
    /// A SyncPlay group controls playback: speed, queue and sleep timer are the group's.
    pub in_group: bool,
    /// Deinterlacing, when the player can (libmpv plays this item).
    pub deinterlace: Option<bool>,
    /// The audio track selected: the chosen one, else the default, else the first.
    pub audio_shown: i32,
    /// The subtitle track selected: the chosen one, the default for automatic, or -1 for off.
    pub subtitle_shown: i32,
    /// What can be picked as the second subtitle; empty unless libmpv plays this item.
    pub second_subtitle_tracks: Vec<Track>,
    pub speeds: Vec<PlayerSpeed>,
    pub shapes: Vec<PlayerShape>,
    pub sleep_offered: bool,
    pub sleep_text: String,
    pub sleep_minutes: Vec<u32>,
    pub audio_delay_text: String,
    pub audio_delay_moved: bool,
    pub subtitle_delay_text: String,
    pub subtitle_delay_moved: bool,
    pub subtitle_scale_text: String,
    pub subtitle_scale_moved: bool,
    pub subtitle_position_text: String,
    pub subtitle_position_moved: bool,
    pub chapters: Vec<PlayerChapter>,
    /// What plays now: its version and how the server streams it.
    pub quality: Vec<InfoRow>,
    /// The same in a word: `1080p`, or that it's transcoded.
    pub quality_text: Option<String>,
}

/// One press of a stepper: down, up or back to the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AdjustStep {
    Down,
    Up,
    Reset,
}

/// One language a subtitle search can ask for.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubtitleLanguage {
    pub code: String,
    pub name: String,
}

/// One provider result of a subtitle search.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubtitleSearchResult {
    /// The provider's identifier, passed back to download it.
    pub id: String,
    pub name: String,
    pub detail: String,
    /// The row's name to a screen reader: the name and its detail, or the name alone.
    pub label: String,
    /// Made for this very file (a hash match).
    pub exact: bool,
}

/// One subtitle LAPSE can sync.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubtitleSyncTrack {
    /// The opaque server path the sync request takes.
    pub id: String,
    pub name: String,
    pub detail: Option<String>,
    pub enabled: bool,
}

/// The subtitles LAPSE lists for the item playing, and the track to pick first.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubtitleSyncList {
    /// The server doesn't have the LAPSE plugin: show how to install it.
    pub unavailable: bool,
    pub tracks: Vec<SubtitleSyncTrack>,
    pub selected: Option<u32>,
}

/// What asking LAPSE to sync a subtitle just did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SubtitleSyncDone {
    /// Close the dialog: the subtitle was synced and added, or was already in sync.
    pub closed: bool,
    /// What stays on the dialog while it remains open.
    pub message: Option<String>,
    /// Ask for the list of subtitles again: the corrected track isn't listed yet.
    pub refresh: bool,
}

fn shape_of(aspect: Aspect) -> Shape {
    match aspect {
        Aspect::Fit => Shape::Fit,
        Aspect::Fill => Shape::Fill,
        Aspect::Stretch => Shape::Stretch,
        Aspect::Widescreen => Shape::Widescreen,
        Aspect::Standard => Shape::Standard,
    }
}

fn adjustment_step(step: AdjustStep) -> AdjustmentStep {
    match step {
        AdjustStep::Down => AdjustmentStep::Down,
        AdjustStep::Up => AdjustmentStep::Up,
        AdjustStep::Reset => AdjustmentStep::Reset,
    }
}

fn info_row(row: info::Row) -> InfoRow {
    InfoRow {
        label: row.label,
        value: row.value,
    }
}

fn menu_data(services: &mut Services) -> PlayerMenuData {
    let playing = services.playback.now_playing();
    let adjustments = playing.map(|playing| playing.adjustments).unwrap_or_default();
    let speeds = Adjustments::SPEEDS
        .into_iter()
        .map(|speed| PlayerSpeed {
            speed,
            label: engine_menus::speed_text(speed),
            chosen: (adjustments.speed - speed).abs() < 1e-6,
        })
        .collect();
    let shapes = Aspect::ALL
        .into_iter()
        .map(|aspect| PlayerShape {
            shape: shape_of(aspect),
            label: engine_menus::aspect_text(aspect),
            chosen: playing.is_some_and(|playing| playing.aspect == aspect),
        })
        .collect();
    let sleep = services.playback.sleep();
    let sleep_text = engine_menus::sleep_text(sleep, services.playback.sleep_left());
    let sleep_minutes = tabbyfin_engine::playback::SLEEP_MINUTES
        .into_iter()
        .map(|minutes| u32::try_from(minutes).unwrap_or(u32::MAX))
        .collect();
    let mut data = PlayerMenuData {
        can_search_subtitles: false,
        can_sync_subtitle: false,
        sync_preferred: None,
        in_group: services.in_group(),
        deinterlace: None,
        audio_shown: -1,
        subtitle_shown: tracks::SUBTITLES_OFF,
        second_subtitle_tracks: Vec::new(),
        speeds,
        shapes,
        sleep_offered: services.sleep_timer_offered(),
        sleep_text,
        sleep_minutes,
        audio_delay_text: engine_menus::delay_text(adjustments.audio_delay),
        audio_delay_moved: engine_menus::delay_moved(adjustments.audio_delay),
        subtitle_delay_text: engine_menus::delay_text(adjustments.subtitle_delay),
        subtitle_delay_moved: engine_menus::delay_moved(adjustments.subtitle_delay),
        subtitle_scale_text: engine_menus::scale_text(adjustments.subtitle_scale),
        subtitle_scale_moved: engine_menus::scale_moved(adjustments.subtitle_scale),
        subtitle_position_text: engine_menus::position_text(adjustments.subtitle_position),
        subtitle_position_moved: engine_menus::position_moved(adjustments.subtitle_position),
        chapters: Vec::new(),
        quality: Vec::new(),
        quality_text: None,
    };
    let Some(playing) = playing else {
        return data;
    };
    data.can_search_subtitles = subtitles::can_search(&services.session.user, &playing.item);
    let (audio_choices, subtitle_choices) = tracks::track_choices(&playing.source);
    data.can_sync_subtitle = !subtitle_choices.is_empty() && subtitles::sync_allowed(services);
    data.deinterlace = playing.mpv.then_some(playing.deinterlace);
    data.audio_shown = playing
        .audio
        .or(playing.source.default_audio_stream_index)
        .filter(|index| audio_choices.iter().any(|choice| choice.value == *index))
        .or_else(|| audio_choices.first().map(|choice| choice.value))
        .unwrap_or(-1);
    let default_subtitle = playing.source.default_subtitle_stream_index.filter(|&index| index >= 0);
    data.subtitle_shown = match playing.subtitle {
        SubtitleChoice::Stream(index) => index,
        SubtitleChoice::Off => tracks::SUBTITLES_OFF,
        SubtitleChoice::Auto => default_subtitle.unwrap_or(tracks::SUBTITLES_OFF),
    };
    if playing.mpv {
        let chosen = match playing.subtitle {
            SubtitleChoice::Stream(index) => Some(index),
            SubtitleChoice::Auto | SubtitleChoice::Off => None,
        };
        let files = playing
            .is_transcoding()
            .then_some(playing.stream.subtitle_files.as_slice());
        data.second_subtitle_tracks = Track::all(
            &playing.source,
            tracks::secondary_choices(&playing.source, files, chosen),
        );
    }
    let current_subtitle = match playing.subtitle {
        SubtitleChoice::Stream(index) => Some(index),
        SubtitleChoice::Auto => playing.source.default_subtitle_stream_index,
        SubtitleChoice::Off => None,
    };
    data.sync_preferred = playing
        .source
        .media_streams
        .iter()
        .find(|stream| {
            Some(stream.index) == current_subtitle
                && stream.kind == MediaStreamType::Subtitle
                && stream.is_external_file()
        })
        .and_then(|stream| stream.path.clone());
    let current = markers::current_chapter(&playing.chapters, playing.position).map(|chapter| chapter.index);
    let client = &services.session.client;
    data.chapters = playing
        .chapters
        .iter()
        .map(|chapter| {
            let image = chapter.image_tag.as_ref().map(|tag| {
                let request = ImageRequest {
                    index: u32::try_from(chapter.index).ok(),
                    ..ImageRequest::new(&playing.item.id, ImageType::Chapter, Some(tag.clone())).fill_width(CHAPTER_PX)
                };
                client.image_url(&request).to_string()
            });
            PlayerChapter {
                name: engine_menus::chapter_name(chapter),
                time: engine_menus::chapter_time(chapter.start),
                start_ms: millis(chapter.start),
                image,
                current: Some(chapter.index) == current,
            }
        })
        .collect();
    let version = playing
        .versions
        .iter()
        .find(|version| version.id == playing.source.id)
        .or_else(|| playing.versions.first())
        .map(|version| version.name.clone());
    let mut quality = Vec::new();
    if let Some(version) = version {
        quality.push(InfoRow {
            label: tr!("player-version"),
            value: version,
        });
    }
    quality.extend(info::quality_rows(playing).into_iter().map(info_row));
    data.quality = quality;
    data.quality_text = [
        tabbyfin_engine::downloads::quality_of(&playing.source),
        playing.is_transcoding().then(|| tr!("player-info-transcoding")),
    ]
    .into_iter()
    .flatten()
    .reduce(|quality, how| format!("{quality} · {how}"));
    data
}

fn adjust(services: &mut Services, change: impl FnOnce(Adjustments) -> Adjustments) {
    let Some(state) = services.playback.now_playing() else {
        return;
    };
    let next = change(state.adjustments);
    services.adjust(next);
}

/// A core refusal to let the account do something is worded for the dialog that asked.
fn forbidden(error: BridgeError, message_id: &str) -> BridgeError {
    if let BridgeError::Coded { code, .. } = &error
        && code == "forbidden"
    {
        return BridgeError::coded("forbidden", message_id);
    }
    error
}

fn is_code(error: &BridgeError, wanted: &str) -> bool {
    matches!(error, BridgeError::Coded { code, .. } if code == wanted)
}

fn sync_list(list: subtitles::SyncList) -> SubtitleSyncList {
    SubtitleSyncList {
        unavailable: list.unavailable,
        tracks: list
            .tracks
            .into_iter()
            .map(|track| SubtitleSyncTrack {
                id: track.id,
                name: track.name,
                detail: track.detail,
                enabled: track.enabled,
            })
            .collect(),
        selected: list.selected.and_then(|index| u32::try_from(index).ok()),
    }
}

#[uniffi::export]
impl LiveSession {
    /// What the player's menus show now.
    pub async fn player_menus(&self) -> Result<PlayerMenuData, BridgeError> {
        self.see(menu_data).await
    }

    /// The playback statistics, asking the player for new numbers each time.
    pub async fn player_info(&self) -> Result<Vec<InfoRow>, BridgeError> {
        self.see(|services| {
            let rows: Vec<InfoRow> = services
                .playback
                .now_playing()
                .map(|playing| {
                    info::rows(playing, Some(info::OutputPath::Surface))
                        .into_iter()
                        .map(info_row)
                        .collect()
                })
                .unwrap_or_default();
            if let Some(playing) = services.playback.now_playing() {
                playing.send(UiCommand::PollInfo);
            }
            rows
        })
        .await
    }

    /// Picks a speed for what plays now.
    pub fn player_set_speed(&self, speed: f64) {
        self.act(move |services| {
            adjust(services, |current| Adjustments { speed, ..current });
        });
    }

    /// Steps the subtitles' delay.
    pub fn player_step_subtitle_delay(&self, step: AdjustStep) {
        let step = adjustment_step(step);
        self.act(move |services| {
            adjust(services, |current| current.step_subtitle_delay(step));
        });
    }

    /// Steps the audio's delay.
    pub fn player_step_audio_delay(&self, step: AdjustStep) {
        let step = adjustment_step(step);
        self.act(move |services| {
            adjust(services, |current| current.step_audio_delay(step));
        });
    }

    /// Steps the subtitles' size.
    pub fn player_step_subtitle_scale(&self, step: AdjustStep) {
        let step = adjustment_step(step);
        self.act(move |services| {
            adjust(services, |current| current.step_subtitle_scale(step));
        });
    }

    /// Steps the subtitles' position.
    pub fn player_step_subtitle_position(&self, step: AdjustStep) {
        let step = adjustment_step(step);
        self.act(move |services| {
            adjust(services, |current| current.step_subtitle_position(step));
        });
    }

    /// Turns deinterlacing on or off (libmpv only).
    pub fn player_set_deinterlace(&self, on: bool) {
        self.act(move |services| services.set_deinterlace(on));
    }

    /// Moves the queue's repeat on: off, all, one, off.
    pub fn cycle_repeat(&self) {
        self.act(|services| services.cycle_repeat());
    }

    /// Turns the queue's shuffle on or off.
    pub fn toggle_shuffle(&self) {
        self.act(|services| services.toggle_shuffle());
    }

    /// The language a subtitle search starts in.
    pub async fn subtitle_search_language(&self) -> Result<String, BridgeError> {
        self.see(|services| subtitles::search_language(&services.session.user))
            .await
    }

    /// The languages a subtitle search can ask for, sorted by name.
    pub async fn subtitle_search_languages(&self) -> Result<Vec<SubtitleLanguage>, BridgeError> {
        let client = self.client.clone();
        let cultures = self.ask(async move { client.cultures().await }).await?;
        Ok(subtitles::language_list(cultures)
            .into_iter()
            .map(|(code, name)| SubtitleLanguage { code, name })
            .collect())
    }

    /// Searches the server's providers for the item's subtitles in a language.
    pub async fn search_subtitles(
        &self,
        item_id: String,
        language: String,
    ) -> Result<Vec<SubtitleSearchResult>, BridgeError> {
        let client = self.client.clone();
        let found = self
            .ask(async move { subtitles::search(&client, &item_id, &language).await })
            .await
            .map_err(|error| forbidden(error, "subtitle-search-forbidden"))?;
        Ok(subtitles::search_results(found)
            .into_iter()
            .map(|result| SubtitleSearchResult {
                id: result.id,
                name: result.name,
                detail: result.detail,
                label: result.label,
                exact: result.exact,
            })
            .collect())
    }

    /// Has the server download a result and add it to the item; whether it was added.
    pub async fn download_subtitle(&self, item_id: String, subtitle_id: String) -> Result<bool, BridgeError> {
        let client = self.client.clone();
        let lookup = item_id.clone();
        let downloaded = self
            .ask(async move { subtitles::download(&client, &lookup, &subtitle_id).await })
            .await
            .map_err(|error| forbidden(error, "subtitle-search-forbidden"))?;
        match downloaded {
            subtitles::Downloaded::Added(sources) => {
                self.act(move |services| {
                    services.add_downloaded_subtitle(&item_id, &sources);
                    services.toast(Toast::success(tr!("subtitle-search-added")));
                });
                Ok(true)
            }
            subtitles::Downloaded::Missing => {
                self.act(|services| services.toast(Toast::error(tr!("subtitle-search-not-downloaded"))));
                Ok(false)
            }
        }
    }

    /// The subtitles LAPSE lists for the item playing, with one picked first.
    pub async fn subtitle_sync_tracks(
        &self,
        item_id: String,
        preferred: Option<String>,
    ) -> Result<SubtitleSyncList, BridgeError> {
        let client = self.client.clone();
        let lookup = item_id.clone();
        match self
            .ask(async move { subtitles::lapse_tracks(&client, &lookup).await })
            .await
        {
            Ok(options) => Ok(sync_list(subtitles::sync_list(options, preferred.as_deref()))),
            Err(error) if is_code(&error, "not-found") => Ok(SubtitleSyncList {
                unavailable: true,
                tracks: Vec::new(),
                selected: None,
            }),
            Err(error) => Err(forbidden(error, "subtitle-sync-forbidden")),
        }
    }

    /// Asks LAPSE to sync a subtitle and, when it's solid, selects the corrected track.
    pub async fn sync_subtitle(&self, item_id: String, track_id: String) -> Result<SubtitleSyncDone, BridgeError> {
        let client = self.client.clone();
        let lookup = item_id.clone();
        let finished = self
            .ask(async move { subtitles::sync(&client, &lookup, &track_id).await })
            .await
            .map_err(|error| forbidden(error, "subtitle-sync-forbidden"))?;
        Ok(match finished {
            subtitles::SyncFinished::Synced { sources, output_path } => {
                let target = item_id;
                self.act(move |services| {
                    let added = services.apply_synced_subtitle(&target, &sources, &output_path);
                    let toast = if added {
                        Toast::success(tr!("subtitle-sync-added"))
                    } else {
                        Toast::info(tr!("subtitle-sync-other-version"))
                    };
                    services.toast(toast);
                });
                SubtitleSyncDone {
                    closed: true,
                    message: None,
                    refresh: false,
                }
            }
            subtitles::SyncFinished::Unchanged => {
                self.act(|services| services.toast(Toast::info(tr!("subtitle-sync-unchanged"))));
                SubtitleSyncDone {
                    closed: true,
                    message: None,
                    refresh: false,
                }
            }
            other => SubtitleSyncDone {
                closed: false,
                message: subtitles::sync_message(&other),
                refresh: matches!(&other, subtitles::SyncFinished::MissingTrack),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::*;
    use crate::live::{PlayerState, SessionEvent, SessionListener, Subtitles};

    struct Silent;

    impl SessionListener for Silent {
        fn on_player(&self, _: Option<PlayerState>) {}

        fn on_subtitles(&self, _: Subtitles) {}

        fn on_event(&self, _: SessionEvent) {}
    }

    fn open(server: &FixtureServer) -> Arc<LiveSession> {
        LiveSession::open(session(server), Arc::new(Silent))
    }

    #[test]
    fn a_subtitle_search_lists_exact_matches_first_with_their_words() {
        let _config = ConfigDir::new("bridge-subtitle-search-words");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/film/RemoteSearch/Subtitles/eng",
            &serde_json::json!([
                { "Id": "a", "Name": "Film.720p", "ProviderName": "Open Subtitles", "Format": "srt",
                  "DownloadCount": 40, "IsHashMatch": false },
                { "Id": "b/1", "Name": "Film.1080p", "ProviderName": "Open Subtitles", "Format": "ass",
                  "DownloadCount": 1200, "IsHashMatch": true },
                { "Id": "c", "Name": "Film rating", "CommunityRating": 7.5 }
            ]),
        );
        let live = open(&server);
        let found = block_on(async move { live.search_subtitles("film".into(), "eng".into()).await }).unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].id, "b/1");
        assert!(found[0].exact);
        assert_eq!(found[0].name, "Film.1080p");
        assert_eq!(found[0].detail, "Exact match · Open Subtitles · ASS · 1,200 downloads");
        assert_eq!(
            found[0].label,
            "Film.1080p, Exact match · Open Subtitles · ASS · 1,200 downloads"
        );
        assert_eq!(found[1].detail, "Open Subtitles · SRT · 40 downloads");
        assert_eq!(found[2].detail, "Rated 7.5");
    }

    #[test]
    fn a_forbidden_subtitle_search_says_so_for_the_search() {
        let _config = ConfigDir::new("bridge-subtitle-search-forbidden");
        let server = FixtureServer::start();
        server.status("GET", "/Items/film/RemoteSearch/Subtitles/eng", 403);
        let live = open(&server);
        let error = block_on(async move { live.search_subtitles("film".into(), "eng".into()).await }).unwrap_err();
        assert!(matches!(
            error,
            BridgeError::Coded { ref code, ref message_id, .. }
                if code == "forbidden" && message_id == "subtitle-search-forbidden"
        ));
    }

    #[test]
    fn a_missing_sync_plugin_is_unavailable_and_a_listed_sync_has_its_pick() {
        let _config = ConfigDir::new("bridge-subtitle-sync-list");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Lapse/Items/film/Subtitles",
            &serde_json::json!([
                { "Path": "/media/a.srt", "DisplayName": "English", "Supported": true, "Format": "srt" },
                { "Path": "/media/b.srt", "DisplayName": "Portuguese", "Supported": true }
            ]),
        );
        let live = open(&server);
        let list = block_on(async move {
            live.subtitle_sync_tracks("film".into(), Some("/media/b.srt".into()))
                .await
        })
        .unwrap();
        assert!(!list.unavailable);
        assert_eq!(list.tracks.len(), 2);
        assert_eq!(list.tracks[0].id, "/media/a.srt");
        assert_eq!(list.tracks[0].detail.as_deref(), Some("SRT"));
        assert!(list.tracks[0].enabled);
        assert_eq!(list.selected, Some(1));

        let missing = FixtureServer::start();
        missing.status("GET", "/Lapse/Items/film/Subtitles", 404);
        let live = open(&missing);
        let list = block_on(async move { live.subtitle_sync_tracks("film".into(), None).await }).unwrap();
        assert!(list.unavailable);
        assert!(list.tracks.is_empty());
    }

    #[test]
    fn subtitle_languages_come_from_the_servers_cultures() {
        let _config = ConfigDir::new("bridge-subtitle-languages");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Localization/Cultures",
            &serde_json::json!([
                { "ThreeLetterISOLanguageName": "spa", "DisplayName": "Spanish" },
                { "ThreeLetterISOLanguageName": "eng", "DisplayName": "English" }
            ]),
        );
        let live = open(&server);
        let languages = block_on(async move { live.subtitle_search_languages().await }).unwrap();
        assert_eq!(
            languages,
            vec![
                SubtitleLanguage {
                    code: "eng".into(),
                    name: "English".into(),
                },
                SubtitleLanguage {
                    code: "spa".into(),
                    name: "Spanish".into(),
                },
            ]
        );
    }
}
