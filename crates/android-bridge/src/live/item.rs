//! An item's page on a phone: its records, its seasons and playlist pages, and its playlist's
//! reorder and remove.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};
use jellyfin::{Client, ImageRequest};
use tabbyfin_core::config::Config;
use tabbyfin_core::item_menu::{first_unwatched, is_playable};
use tabbyfin_core::playback::{LanguageTracks, PlayOptions};
use tabbyfin_core::track_languages::MediaLanguage;
use tabbyfin_engine::downloads::bytes;
use tabbyfin_engine::item_menu::PlaylistEdit;
use tabbyfin_engine::item_page::{self, CompactNote, MediaInfo as EngineMediaInfo, PrimaryAction};
use tabbyfin_engine::toast::Toast;
use tabbyfin_engine::tracks;
use tabbyfin_i18n::item_text;
use tabbyfin_i18n::tr;

use super::cards::{Card, Person};
use super::pages::{ItemPage, Source, Track};
use super::{LiveSession, millis};
use crate::error::BridgeError;

/// What the main button says at its right: what's left and when the item will be over, as an
/// absolute moment the shell formats in the reader's own clock.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct Note {
    pub left: Option<String>,
    pub ends_at_ms: Option<u64>,
}

/// What the item page's one main button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PrimaryKind {
    Play,
    Resume,
    PlayAll,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Primary {
    pub kind: PrimaryKind,
    pub label: String,
    /// What it plays: the item, or a show's next episode; for Play all the list itself.
    pub target_id: String,
    pub start_ms: Option<u64>,
}

/// What the phone More sheet offers, from the engine's rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SheetActions {
    pub from_start: bool,
    pub shuffle: bool,
    pub trailer: bool,
    pub toggle_played: bool,
    pub toggle_favorite: bool,
    pub add_to_playlist: bool,
    pub edit_playlist: bool,
    pub delete_playlist: bool,
    pub download: bool,
    pub search_subtitles: bool,
    pub sync_subtitles: bool,
    pub media_info: bool,
    pub versions: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MediaSection {
    pub name: String,
    pub lines: Vec<String>,
}

/// A version's Media info, its heading and sections with finished lines.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MediaInfo {
    pub subtitle: String,
    pub sections: Vec<MediaSection>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Chapter {
    pub name: String,
    pub start_ms: u64,
    /// The start as `1:02:03`.
    pub start_text: String,
    pub picture: Option<String>,
}

/// An episode card of the open season's shelf.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Episode {
    pub card: Card,
    /// `2. Name`, or the name where Jellyfin only numbered it `Episode 3`.
    pub title: String,
    /// What's left when it's the next one, otherwise its runtime.
    pub length: Option<String>,
}

/// A playlist's row, with its entry id for moving or removing it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlaylistEntry {
    pub card: Card,
    pub entry_id: Option<String>,
    pub heading: String,
    pub detail: String,
}

/// One season's facts and episodes, loaded when a show's season is opened.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SeasonPage {
    pub facts: String,
    pub progress: Option<f32>,
    pub episodes: Vec<Episode>,
    pub next: Option<Card>,
}

/// A card for a list, with its picture and summary hidden while spoiler protection asks.
pub(super) fn card_of(client: &Client, item: &BaseItemDto, hide_spoilers: bool) -> Card {
    let mut card = Card::of(client, item);
    if tabbyfin_core::item_menu::hides_spoiler(item, hide_spoilers) {
        card.poster = None;
        card.landscape = None;
        card.backdrop = None;
        card.logo = None;
        card.overview = None;
    }
    card
}

fn cards_of(client: &Client, items: &[BaseItemDto], hide_spoilers: bool) -> Vec<Card> {
    items.iter().map(|item| card_of(client, item, hide_spoilers)).collect()
}

fn image_url(client: &Client, request: &ImageRequest) -> String {
    client
        .image_url(&request.clone().fill_width(1920).quality(90))
        .to_string()
}

fn note_of(note: CompactNote) -> Note {
    Note {
        left: note.left,
        ends_at_ms: note
            .ends_at
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .and_then(|since| u64::try_from(since.as_millis()).ok()),
    }
}

fn media_of(info: EngineMediaInfo) -> MediaInfo {
    MediaInfo {
        subtitle: info.subtitle,
        sections: info
            .sections
            .into_iter()
            .map(|(name, lines)| MediaSection { name, lines })
            .collect(),
    }
}

fn chapter_of(client: &Client, item_id: &str, index: usize, chapter: &jellyfin::models::ChapterInfo) -> Chapter {
    let start = Duration::from(chapter.start_position_ticks);
    let name = chapter
        .name
        .clone()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| tr!("widget-chapter-number", number = (index + 1)));
    let picture = chapter.image_tag.as_ref().map(|tag| {
        let request = ImageRequest {
            index: Some(index as u32),
            ..ImageRequest::new(item_id, ImageType::Chapter, Some(tag.clone()))
        };
        image_url(client, &request)
    });
    Chapter {
        name,
        start_ms: millis(start),
        start_text: item_text::timestamp(start),
        picture,
    }
}

fn episode_of(client: &Client, item: &BaseItemDto, hide_spoilers: bool, next_id: Option<&str>) -> Episode {
    Episode {
        card: card_of(client, item, hide_spoilers),
        title: item_page::episode_title(item),
        length: item_page::episode_length(item, next_id == Some(item.id.as_str())),
    }
}

fn entry_of(client: &Client, item: &BaseItemDto, hide_spoilers: bool) -> PlaylistEntry {
    let (heading, detail) = item_page::playlist_row_text(item);
    PlaylistEntry {
        card: card_of(client, item, hide_spoilers),
        entry_id: item.playlist_item_id.clone(),
        heading,
        detail,
    }
}

fn entries_of(client: &Client, items: &[BaseItemDto], hide_spoilers: bool) -> Vec<PlaylistEntry> {
    items.iter().map(|item| entry_of(client, item, hide_spoilers)).collect()
}

/// The item page's record from what `item_page::load` fetched.
pub(super) fn page(client: &Client, data: &item_page::ItemData, can_search_subtitles: bool) -> ItemPage {
    let item = &data.item;
    let config = Config::load();
    let hide_spoilers = config.hide_spoilers.unwrap_or(false);
    let languages = MediaLanguage::from_items(item, data.series.as_ref());
    let now = SystemTime::now();
    let shown = data.series_item();
    let up_next = data.up_next.as_ref();
    let card = Card::of(client, item);
    let shown_card = match item.kind {
        BaseItemKind::Season => data
            .series
            .as_ref()
            .map(|series| Card::of(client, series))
            .unwrap_or_else(|| card.clone()),
        _ => card.clone(),
    };
    let primary_action = item_page::primary_action(item, up_next);
    let primary = primary_action.map(|action| {
        let (kind, target_id, start_ms) = match action {
            PrimaryAction::PlayAll => (PrimaryKind::PlayAll, item.id.clone(), None),
            PrimaryAction::Resume(position) => (
                PrimaryKind::Resume,
                up_next
                    .map(|episode| episode.id.clone())
                    .unwrap_or_else(|| item.id.clone()),
                Some(millis(Duration::from(position))),
            ),
            PrimaryAction::Play => (
                PrimaryKind::Play,
                up_next
                    .map(|episode| episode.id.clone())
                    .unwrap_or_else(|| item.id.clone()),
                None,
            ),
        };
        Primary {
            kind,
            label: item_page::primary_label(item, up_next, action),
            target_id,
            start_ms,
        }
    });
    let target = up_next.unwrap_or(item);
    let default_runtime = target.run_time_ticks;
    let plain = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
    let seasons = data.seasons();
    let default_meta = item_page::meta_parts(shown, default_runtime, plain);
    let default_detail = item_page::sheet_detail(item, seasons.len(), item.run_time_ticks);
    let default_note = note_of(item_page::compact_note(
        item,
        up_next,
        primary_action,
        default_runtime,
        now,
    ));

    let sources: Vec<Source> = item
        .media_sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let (audio, subtitles) = tracks::track_choices(source);
            // What playing it without a choice would pick: this device's languages, then the server's.
            let picked = LanguageTracks::select(
                &config.track_languages,
                languages.as_ref(),
                source,
                &PlayOptions::default(),
                |_| true,
            );
            let meta_runtime = source.run_time_ticks.or(default_runtime);
            let sheet_runtime = source.run_time_ticks.or(item.run_time_ticks);
            Source {
                id: source.id.clone(),
                name: item_page::version_label(source, index),
                default_audio: picked
                    .audio
                    .or(source.default_audio_stream_index)
                    .or_else(|| audio.first().map(|choice| choice.value)),
                default_subtitle: picked
                    .subtitle
                    .or(source.default_subtitle_stream_index)
                    .unwrap_or(tracks::SUBTITLES_OFF),
                audio: Track::all(source, audio),
                subtitles: Track::all(source, subtitles),
                note: note_of(item_page::compact_note(
                    item,
                    up_next,
                    primary_action,
                    meta_runtime,
                    now,
                )),
                meta_parts: item_page::meta_parts(shown, meta_runtime, plain),
                sheet_detail: item_page::sheet_detail(item, seasons.len(), sheet_runtime),
                size_text: source.size.map(|size| bytes(size.max(0) as u64)),
                media: media_of(item_page::media_info(&item.name, source)),
            }
        })
        .collect();

    let loaded = data.loaded_children();
    let tail = match item.kind {
        BaseItemKind::BoxSet => item_page::collection_meta(&loaded, data.children_total()),
        BaseItemKind::Playlist => item_page::playlist_meta(&loaded, data.children_total()),
        BaseItemKind::Series | BaseItemKind::Season => item_page::series_tail(seasons.len()),
        // The genres are under the synopsis.
        _ => String::new(),
    };

    let (child_items, children_total): (Vec<&BaseItemDto>, usize) = match (&data.children_paged, &data.preloaded) {
        (Some(paged), _) => (paged.slots.iter().flatten().collect(), paged.total),
        (None, Some((_, _, episodes))) => (episodes.iter().collect(), episodes.len()),
        (None, None) if item.kind == BaseItemKind::Series => (Vec::new(), 0),
        (None, None) => (data.children.iter().collect(), data.children.len()),
    };

    let (episode_items, season_id, season_next): (&[BaseItemDto], Option<String>, Option<&BaseItemDto>) =
        match item.kind {
            BaseItemKind::Series => match &data.preloaded {
                Some((id, _, episodes)) => (episodes.as_slice(), Some(id.clone()), up_next),
                None => (&[], None, None),
            },
            BaseItemKind::Season => (data.children.as_slice(), Some(item.id.clone()), up_next),
            _ => (&[], None, None),
        };
    let next_id = season_next.map(|episode| episode.id.as_str());
    let episodes: Vec<Episode> = episode_items
        .iter()
        .map(|episode| episode_of(client, episode, hide_spoilers, next_id))
        .collect();
    let (season_facts, season_progress) = match &season_id {
        Some(id) => {
            let season = match item.kind {
                BaseItemKind::Season => item,
                _ => seasons.iter().find(|season| &season.id == id).unwrap_or(item),
            };
            let series_year = match item.kind {
                BaseItemKind::Season => data.series.as_ref().and_then(|series| series.production_year),
                _ => item.production_year,
            };
            let facts = item_page::season_facts(season, episode_items, series_year, false);
            (Some(facts.line), facts.progress)
        }
        None => (None, None),
    };

    let entries = match (&data.children_paged, item.kind) {
        (Some(paged), BaseItemKind::Playlist) => paged
            .slots
            .iter()
            .flatten()
            .map(|entry| entry_of(client, entry, hide_spoilers))
            .collect(),
        _ => Vec::new(),
    };

    let chapters: Vec<Chapter> = item_page::chapters(item)
        .iter()
        .enumerate()
        .map(|(index, chapter)| chapter_of(client, &item.id, index, chapter))
        .collect();

    let local_trailer = data
        .extras
        .iter()
        .find(|extra| extra.kind == BaseItemKind::Trailer)
        .map(|trailer| card_of(client, trailer, hide_spoilers));
    let hero_picture = match item.kind {
        BaseItemKind::Episode => item
            .image(ImageType::Primary)
            .map(|request| image_url(client, &request))
            .or_else(|| shown_card.backdrop.clone()),
        BaseItemKind::BoxSet | BaseItemKind::Playlist => {
            if let Some(request) = item.backdrop_image() {
                Some(image_url(client, &request))
            } else {
                data.loaded_children()
                    .into_iter()
                    .find(|child| child.backdrop_image().is_some())
                    .and_then(|child| child.backdrop_image())
                    .map(|request| image_url(client, &request))
                    .or_else(|| shown_card.backdrop.clone())
            }
        }
        _ => shown_card.backdrop.clone(),
    };
    let hero_blur_hash = match item.kind {
        BaseItemKind::Episode => card.blur_hash.clone(),
        _ => shown_card.blur_hash.clone(),
    };

    let actions = item_page::sheet_actions(item, up_next, can_search_subtitles);
    ItemPage {
        card,
        score: item.community_rating,
        tagline: item.taglines.first().cloned(),
        genres: item.genres.clone(),
        studios: item.studios.iter().map(|studio| studio.name.clone()).collect(),
        tags: item.tags.clone(),
        cast: Person::all(client, &item.people),
        sources,
        up_next: data
            .up_next
            .as_ref()
            .map(|episode| card_of(client, episode, hide_spoilers)),
        seasons: cards_of(client, seasons, false),
        season_id,
        children: child_items
            .iter()
            .map(|child| card_of(client, child, hide_spoilers))
            .collect(),
        children_total: children_total as u32,
        extras: cards_of(client, &data.extras, hide_spoilers),
        similar: cards_of(client, &data.similar, hide_spoilers),
        trailer_url: item.remote_trailers.first().map(|trailer| trailer.url.clone()),
        can_download: item.can_download,
        can_delete: item.can_delete.unwrap_or(false),
        name: item.name.clone(),
        name_text: item_page::episode_heading(item),
        series: data.series.as_ref().map(|series| Card::of(client, series)),
        series_genres: data
            .series
            .as_ref()
            .map(|series| series.genres.clone())
            .unwrap_or_default(),
        episodes,
        season_facts,
        season_progress,
        chapters,
        entries,
        primary,
        note: default_note,
        actions: SheetActions {
            from_start: actions.from_start,
            shuffle: actions.shuffle,
            trailer: actions.trailer,
            toggle_played: actions.toggle_played,
            toggle_favorite: actions.toggle_favorite,
            add_to_playlist: actions.add_to_playlist,
            edit_playlist: actions.edit_playlist,
            delete_playlist: actions.delete_playlist,
            download: actions.download,
            search_subtitles: actions.search_subtitles,
            sync_subtitles: actions.sync_subtitles,
            media_info: actions.media_info,
            versions: actions.versions,
        },
        hero_picture,
        hero_blur_hash,
        meta_parts: default_meta,
        tail,
        sheet_detail: default_detail,
        local_trailer,
    }
}

#[uniffi::export]
impl LiveSession {
    /// One season's episodes and its facts, loaded when a show's season is opened.
    pub async fn season_page(&self, season_id: String) -> Result<SeasonPage, BridgeError> {
        let season = self.item(&season_id).await?;
        let client = self.client.clone();
        let series_id = season.series_id.clone().unwrap_or_default();
        let id = season_id.clone();
        let episodes = self
            .ask(async move { item_page::season_episodes(&client, &series_id, &id).await })
            .await?;
        self.keep(&episodes);
        let next = first_unwatched(&episodes).cloned();
        if let Some(next) = &next {
            self.keep(std::iter::once(next));
        }
        let hide_spoilers = Config::load().hide_spoilers.unwrap_or(false);
        let next_id = next.as_ref().map(|episode| episode.id.as_str());
        let shown: Vec<Episode> = episodes
            .iter()
            .map(|episode| episode_of(&self.client, episode, hide_spoilers, next_id))
            .collect();
        let facts = item_page::season_facts(&season, &episodes, None, false);
        Ok(SeasonPage {
            facts: facts.line,
            progress: facts.progress,
            episodes: shown,
            next: next
                .as_ref()
                .map(|episode| card_of(&self.client, episode, hide_spoilers)),
        })
    }

    /// One page of a playlist's entries, with their ids for reordering and removal.
    pub async fn playlist_page(&self, id: String, page: u32) -> Result<Vec<PlaylistEntry>, BridgeError> {
        let playlist = self.item(&id).await?;
        let client = self.client.clone();
        let items = self
            .ask(async move { item_page::children_page(&client, playlist.kind, &id, page as usize).await })
            .await?;
        self.keep(&items);
        let hide_spoilers = Config::load().hide_spoilers.unwrap_or(false);
        Ok(entries_of(&self.client, &items, hide_spoilers))
    }

    /// Moves a playlist entry to `to` in the whole playlist's order.
    pub fn move_playlist_entry(&self, playlist_id: String, entry_id: String, to: u32) {
        self.act(move |services| {
            services.edit_playlist(
                playlist_id,
                PlaylistEdit::Move {
                    entry_id,
                    to: to as usize,
                },
            );
        });
    }

    /// Removes a playlist entry from the playlist.
    pub fn remove_playlist_entry(&self, playlist_id: String, entry_id: String) {
        self.act(move |services| {
            services.edit_playlist(playlist_id, PlaylistEdit::Remove { entry_id });
        });
    }

    /// Plays every playable child of a collection or a playlist, from the first page on in its
    /// order (or shuffled).
    pub async fn play_children(&self, id: String, shuffle: bool) -> Result<(), BridgeError> {
        let list = self.item(&id).await?;
        let client = self.client.clone();
        let kind = list.kind;
        let items = self
            .ask(async move { item_page::all_children(&client, kind, &id, 0).await })
            .await?;
        let mut items: Vec<BaseItemDto> = items.into_iter().filter(is_playable).collect();
        if shuffle {
            tabbyfin_core::shuffle(&mut items);
        }
        self.act(move |services| {
            if items.is_empty() {
                services.toast(Toast::info(tr!("item-nothing-to-play")));
            } else {
                services.play_all(items);
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tabbyfin_core::config::Config;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::*;
    use crate::live::{PlayerState, SessionEvent, SessionListener, Subtitles};

    struct Quiet;

    impl SessionListener for Quiet {
        fn on_player(&self, _: Option<PlayerState>) {}
        fn on_subtitles(&self, _: Subtitles) {}
        fn on_event(&self, _: SessionEvent) {}
    }

    fn open(server: &FixtureServer) -> Arc<LiveSession> {
        LiveSession::open(session(server), Arc::new(Quiet))
    }

    fn movie() -> serde_json::Value {
        json!({
            "Id": "film", "Name": "A Film", "Type": "Movie", "ProductionYear": 2001,
            "OfficialRating": "PG-13", "CommunityRating": 7.8,
            "RunTimeTicks": 72_000_000_000_i64, "CanDownload": true,
            "Genres": ["Drama", "Romance", "Extra"],
            "Studios": [{ "Name": "A Studio" }],
            "Tags": ["indie"],
            "ImageTags": { "Primary": "p", "Backdrop": "b", "Logo": "l" },
            "BackdropImageTags": ["b"],
            "ImageBlurHashes": { "Primary": { "p": "LEHV6nWB2yk8pyo0adR*.7kCMdnj" } },
            "MediaSources": [
                {
                    "Id": "v1", "Name": "1080p", "RunTimeTicks": 72_000_000_000_i64,
                    "Size": 6_100_000_000_i64,
                    "MediaStreams": [
                        { "Type": "Video", "Index": 0, "Codec": "h264", "Width": 1920, "Height": 1080 },
                        { "Type": "Audio", "Index": 1, "Language": "eng", "Codec": "ac3", "DisplayTitle": "English" },
                        { "Type": "Subtitle", "Index": 2, "Language": "eng", "Codec": "subrip" }
                    ]
                },
                {
                    "Id": "v2", "Name": "720p", "RunTimeTicks": 66_000_000_000_i64,
                    "Size": 1_000_000_000_i64,
                    "MediaStreams": [{ "Type": "Audio", "Index": 1, "Language": "eng" }]
                }
            ],
            "Chapters": [
                { "Name": "Opening", "StartPositionTicks": 0_i64, "ImageTag": "c0" },
                { "Name": "Middle", "StartPositionTicks": 600_000_000_i64 }
            ],
            "LocalTrailerCount": 1,
            "RemoteTrailers": [{ "Url": "https://example.test/trailer" }],
            "UserData": { "PlaybackPositionTicks": 36_000_000_000_i64, "PlayedPercentage": 50.0 },
        })
    }

    #[test]
    fn an_item_page_records_its_versions_actions_and_chapters() {
        let _config = ConfigDir::new("bridge-item-page-records");
        Config::update_store(|config| config.hide_spoilers = Some(false));
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/film", &movie());
        server.json_value(
            "GET",
            "/Items/film/LocalTrailers",
            &json!([
                { "Id": "trailer", "Name": "Trailer", "Type": "Trailer" }
            ]),
        );
        server.json_value(
            "GET",
            "/Items/film/Similar",
            &json!({ "Items": [], "TotalRecordCount": 0 }),
        );
        let live = open(&server);
        let page = {
            let live = Arc::clone(&live);
            block_on(async move { live.item_page("film".into()).await })
        }
        .unwrap();

        assert_eq!(page.card.title, "A Film");
        assert_eq!(page.meta_parts, ["2001", "2h", "PG-13"]);
        assert_eq!(page.tail, "");
        assert_eq!(page.genres, ["Drama", "Romance", "Extra"]);
        assert_eq!(page.score, Some(7.8));
        assert_eq!(page.tags, ["indie"]);
        assert_eq!(page.studios, ["A Studio"]);

        let primary = page.primary.expect("a main button");
        assert_eq!(primary.kind, PrimaryKind::Resume);
        assert_eq!(primary.label, "Resume");
        assert_eq!(primary.target_id, "film");
        assert_eq!(primary.start_ms, Some(3_600_000));
        assert_eq!(page.note.left.as_deref(), Some("1h left"));
        assert!(page.note.ends_at_ms.is_some());

        assert_eq!(page.sources.len(), 2);
        assert_eq!(page.sources[0].name, "1080p");
        assert_eq!(page.sources[0].audio[0].label, "English");
        assert_eq!(page.sources[0].default_audio, Some(1));
        assert_eq!(page.sources[0].default_subtitle, -1);
        assert_eq!(page.sources[0].subtitles[0].label, "Off");
        assert_eq!(page.sources[0].subtitles[0].index, -1);
        assert_eq!(page.sources[0].size_text.as_deref(), Some("6.1 GB"));
        assert_eq!(page.sources[0].sheet_detail, "2001 · 2h");
        assert_eq!(page.sources[1].name, "720p");
        assert_eq!(
            page.sources[1]
                .note
                .ends_at_ms
                .map(|at| at < page.sources[0].note.ends_at_ms.unwrap()),
            Some(true)
        );
        let sections = &page.sources[0].media.sections;
        assert_eq!(sections[0].name, "Video");
        assert!(
            sections[0].lines[0].contains("1080p · H264"),
            "{}",
            sections[0].lines[0]
        );
        assert_eq!(page.sources[0].media.subtitle, "1080p");

        assert!(page.actions.from_start && page.actions.download && page.actions.versions);
        assert!(page.actions.trailer && page.actions.media_info);
        assert!(!page.actions.search_subtitles, "this user may not manage subtitles");
        assert!(!page.actions.shuffle && !page.actions.edit_playlist);

        assert_eq!(page.chapters.len(), 2);
        assert_eq!(page.chapters[0].name, "Opening");
        assert_eq!(page.chapters[0].start_text, "0:00");
        assert_eq!(page.chapters[1].name, "Middle");
        assert_eq!(page.chapters[1].start_ms, 60_000);
        assert_eq!(page.chapters[1].start_text, "1:00");
        assert!(page.chapters[0].picture.as_deref().unwrap().contains("Images/Chapter"));
        assert!(page.hero_picture.as_deref().unwrap().contains("Images/Backdrop"));
        assert_eq!(
            page.local_trailer.as_ref().map(|card| card.id.as_str()),
            Some("trailer")
        );
        assert_eq!(page.trailer_url.as_deref(), Some("https://example.test/trailer"));
        live.end();
    }

    #[test]
    fn someone_with_two_parts_is_in_the_cast_once() {
        let _config = ConfigDir::new("bridge-item-page-cast");
        let server = FixtureServer::start();
        let mut film = movie();
        film["People"] = json!([
            { "Id": "a", "Name": "Ada", "Type": "Writer" },
            { "Id": "b", "Name": "Bo", "Type": "Actor", "Role": "The Cat" },
            { "Id": "a", "Name": "Ada", "Type": "Unknown" },
            { "Id": "a", "Name": "Ada", "Type": "Actor", "Role": "Herself" },
            { "Id": "c", "Name": "Cy", "Type": "Unknown" },
        ]);
        server.json_value("GET", "/Items/film", &film);
        server.json_value("GET", "/Items/film/LocalTrailers", &json!([]));
        server.json_value(
            "GET",
            "/Items/film/Similar",
            &json!({ "Items": [], "TotalRecordCount": 0 }),
        );
        let live = open(&server);
        let page = {
            let live = Arc::clone(&live);
            block_on(async move { live.item_page("film".into()).await })
        }
        .unwrap();
        let cast: Vec<(&str, Option<&str>)> = page
            .cast
            .iter()
            .map(|person| (person.name.as_str(), person.role.as_deref()))
            .collect();
        assert_eq!(
            cast,
            [("Ada", Some("Writer, Herself")), ("Bo", Some("The Cat")), ("Cy", None)]
        );
        live.end();
    }

    #[test]
    fn spoiler_protection_hides_unwatched_episodes_in_lists() {
        let _config = ConfigDir::new("bridge-item-page-spoilers");
        Config::update_store(|config| config.hide_spoilers = Some(true));
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Shows/show/Seasons",
            &json!({ "Items": [
                { "Id": "s1", "Name": "Season 1", "Type": "Season", "SeriesId": "show", "IndexNumber": 1 }
            ], "TotalRecordCount": 1 }),
        );
        server.json_value(
            "GET",
            "/Items/show",
            &json!({ "Id": "show", "Name": "A Show", "Type": "Series", "ImageTags": { "Primary": "p" } }),
        );
        server.json_value(
            "GET",
            "/Shows/show/Episodes",
            &json!({ "Items": [
                {
                    "Id": "e1", "Name": "The Long Tide", "Type": "Episode",
                    "SeriesId": "show", "SeasonId": "s1", "ParentIndexNumber": 1, "IndexNumber": 1,
                    "RunTimeTicks": 36_000_000_000_i64, "Overview": "A spoiler summary.",
                    "ImageTags": { "Primary": "still" }, "ImageBlurHashes": { "Primary": { "still": "hash" } },
                    "UserData": { "Played": false, "PlaybackPositionTicks": 0 },
                }
            ], "TotalRecordCount": 1 }),
        );
        server.json_value(
            "GET",
            "/Shows/show/Seasons",
            &json!({
                "Items": [{ "Id": "s1", "Name": "Season 1", "Type": "Season", "SeriesId": "show", "IndexNumber": 1 }],
                "TotalRecordCount": 1
            }),
        );
        let live = open(&server);
        let page = {
            let live = Arc::clone(&live);
            block_on(async move { live.item_page("show".into()).await })
        }
        .unwrap();
        let episode = &page.episodes[0];
        assert_eq!(episode.title, "1. The Long Tide");
        assert_eq!(episode.card.overview, None, "a spoiler's summary is hidden");
        assert_eq!(episode.card.poster, None);
        assert_eq!(episode.card.landscape, None);
        assert_eq!(episode.card.backdrop, None);
        assert!(episode.card.blur_hash.is_some(), "its blurhash stands in");
        assert_eq!(episode.length.as_deref(), Some("1h"), "it isn't under way");
        assert_eq!(page.up_next.as_ref().map(|card| card.overview.is_none()), Some(true));
        assert!(
            page.season_facts.as_deref().unwrap().contains("1 to watch"),
            "{:?}",
            page.season_facts
        );
        assert_eq!(page.primary.as_ref().map(|p| p.label.as_str()), Some("Play S1:E1"));
        assert_eq!(page.episodes[0].card.id, "e1");
        live.end();
    }

    #[test]
    fn a_playlists_entries_carry_their_ids_and_edits_go_to_the_server() {
        let _config = ConfigDir::new("bridge-item-page-playlist");
        Config::update_store(|config| config.hide_spoilers = Some(false));
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/list",
            &json!({
                "Id": "list", "Name": "My List", "Type": "Playlist",
                "CanDelete": true, "ProductionYear": 2020,
                "MediaSources": [],
            }),
        );
        server.json_value(
            "GET",
            "/Playlists/list/Items",
            &json!({
                "Items": [
                    {
                        "Id": "film", "Name": "A Film", "Type": "Movie",
                        "PlaylistItemId": "entry-a", "ProductionYear": 2001,
                        "RunTimeTicks": 72_000_000_000_i64,
                        "UserData": { "Played": true },
                    },
                    {
                        "Id": "ep", "Name": "Pilot", "Type": "Episode",
                        "PlaylistItemId": "entry-b", "ParentIndexNumber": 1, "IndexNumber": 1,
                        "RunTimeTicks": 36_000_000_000_i64,
                        "UserData": { "Played": false },
                    }
                ],
                "TotalRecordCount": 2,
            }),
        );
        server.json_value("POST", "/Playlists/list/Items/entry-a/Move/1", &json!({}));
        let live = open(&server);
        let page = block_on({
            let live = Arc::clone(&live);
            async move { live.item_page("list".into()).await }
        })
        .unwrap();
        assert_eq!(page.primary.as_ref().map(|p| p.kind), Some(PrimaryKind::PlayAll));
        assert_eq!(page.sources.len(), 0);
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[0].entry_id.as_deref(), Some("entry-a"));
        assert_eq!(page.entries[0].heading, "A Film");
        assert_eq!(page.entries[0].detail, "2001 · 2h");
        assert_eq!(page.entries[1].heading, "1. Pilot");
        assert_eq!(page.entries[1].detail, "1h");
        assert_eq!(page.name, "My List");
        assert_eq!(page.sheet_detail, "2020");
        assert!(page.actions.shuffle && page.actions.edit_playlist && page.actions.delete_playlist);
        assert!(!page.actions.from_start && !page.actions.download);

        live.move_playlist_entry("list".into(), "entry-a".into(), 1);
        // Wait for the queued edit to reach the mock.
        for _ in 0..100 {
            if server.requests("POST", "/Playlists/list/Items/entry-a/Move/1") > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(server.requests("POST", "/Playlists/list/Items/entry-a/Move/1"), 1);
        live.end();
    }

    #[test]
    fn a_season_page_reloads_its_episodes_with_their_next() {
        let _config = ConfigDir::new("bridge-item-page-season-page");
        Config::update_store(|config| config.hide_spoilers = Some(false));
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/s1",
            &json!({ "Id": "s1", "Name": "Season 1", "Type": "Season", "SeriesId": "show", "ProductionYear": 2026 }),
        );
        server.json_value(
            "GET",
            "/Shows/show/Episodes",
            &json!({ "Items": [
                {
                    "Id": "e1", "Name": "First", "Type": "Episode", "SeriesId": "show", "SeasonId": "s1",
                    "ParentIndexNumber": 1, "IndexNumber": 1, "RunTimeTicks": 36_000_000_000_i64,
                    "UserData": { "Played": true },
                },
                {
                    "Id": "e2", "Name": "Second", "Type": "Episode", "SeriesId": "show", "SeasonId": "s1",
                    "ParentIndexNumber": 1, "IndexNumber": 2, "RunTimeTicks": 18_000_000_000_i64,
                    "UserData": { "Played": false, "PlaybackPositionTicks": 9_000_000_000_i64, "PlayedPercentage": 50.0 },
                }
            ], "TotalRecordCount": 2 }),
        );
        let live = open(&server);
        let season = {
            let live = Arc::clone(&live);
            block_on(async move { live.season_page("s1".into()).await })
        }
        .unwrap();
        assert_eq!(season.episodes.len(), 2);
        assert_eq!(season.next.as_ref().map(|card| card.id.as_str()), Some("e2"));
        assert_eq!(season.facts, "2026 · 2 episodes · 1 under way");
        assert_eq!(season.episodes[1].length.as_deref(), Some("15m left"));
        assert_eq!(season.progress, Some(0.75));
        live.end();
    }
}
