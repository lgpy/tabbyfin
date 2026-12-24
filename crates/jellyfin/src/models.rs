//! Hand-written DTOs covering only the fields the app uses. Unknown fields are ignored, and
//! missing or `null` collections decode as empty, so server additions don't break decoding.

use std::collections::HashMap;
use std::hash::Hash;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Ticks;

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct PublicSystemInfo {
    pub id: Option<String>,
    pub server_name: Option<String>,
    pub version: Option<String>,
    pub product_name: Option<String>,
    pub local_address: Option<String>,
    pub startup_wizard_completed: Option<bool>,
}

/// A plugin the server has installed ([`crate::Client::installed_plugins`]). Only the fields
/// the app reads: a status check for an integration, which matches by id or name. An older
/// server may leave any of them out.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct InstalledPlugin {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub id: String,
    /// The server's own status: `Active`, `Restart`, `Disabled`, `Malfunctioned`,
    /// `NotSupported` or `Superseded`.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub configuration_file_name: Option<String>,
    /// Whether the signed-in administrator may remove it.
    #[serde(default)]
    pub can_uninstall: bool,
    #[serde(default)]
    pub has_image: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AuthenticationResult {
    pub user: UserDto,
    pub access_token: String,
    pub server_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserDto {
    pub id: String,
    pub name: String,
    pub server_id: Option<String>,
    pub primary_image_tag: Option<String>,
    #[serde(default)]
    pub configuration: Option<UserConfiguration>,
    /// What the user may do. Missing in sessions saved before it was read.
    #[serde(default)]
    pub policy: Option<UserPolicy>,
}

impl UserDto {
    /// Whether the user may search for subtitles and download them to the library.
    pub fn can_manage_subtitles(&self) -> bool {
        self.policy
            .as_ref()
            .is_some_and(|policy| policy.enable_subtitle_management)
    }
}

/// The parts of a user's policy the app reads (`/Users/Me`'s `Policy`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserPolicy {
    /// The permission `RemoteSearch/Subtitles` requires: administrators don't have it
    /// unless it's switched on for them.
    #[serde(default, deserialize_with = "nullable")]
    pub enable_subtitle_management: bool,
}

/// A subtitle a provider offers for an item (`RemoteSearch/Subtitles`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteSubtitleInfo {
    /// What [`crate::Client::download_subtitle`] takes.
    #[serde(default)]
    pub id: String,
    /// The release or file name the provider lists it under.
    #[serde(default)]
    pub name: String,
    pub provider_name: Option<String>,
    /// The file format, `srt` or `ass`.
    pub format: Option<String>,
    #[serde(rename = "ThreeLetterISOLanguageName")]
    pub three_letter_iso_language_name: Option<String>,
    pub download_count: Option<u32>,
    pub community_rating: Option<f32>,
    /// Matched by the file's hash: made for exactly this file, so its timing fits.
    #[serde(default, deserialize_with = "nullable")]
    pub is_hash_match: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub hearing_impaired: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub forced: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub machine_translated: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub ai_translated: bool,
}

/// The user's preferences kept by the server (the web client's Settings → Home, Display and
/// Playback). The server applies the track ones itself: `PlaybackInfo` picks the default audio
/// and subtitle streams from them. Change them with [`crate::Client::update_user_configuration`].
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserConfiguration {
    /// Library ids left out of "My Media". `/UserViews` already leaves them out.
    #[serde(default, deserialize_with = "nullable")]
    pub my_media_excludes: Vec<String>,
    /// Library ids without a "Latest" row on Home.
    #[serde(default, deserialize_with = "nullable")]
    pub latest_items_excludes: Vec<String>,
    /// The preferred audio language, a three-letter ISO 639-2 code; `None` or empty for the
    /// file's own default.
    pub audio_language_preference: Option<String>,
    /// Plays the file's default audio track rather than one in the preferred language.
    #[serde(default, deserialize_with = "nullable")]
    pub play_default_audio_track: bool,
    /// The preferred subtitle language, as [`Self::audio_language_preference`].
    pub subtitle_language_preference: Option<String>,
    #[serde(default)]
    pub subtitle_mode: SubtitleMode,
    /// Whether an audio or subtitle track picked by hand is picked again for the next episode
    /// of the series.
    #[serde(default, deserialize_with = "nullable")]
    pub remember_audio_selections: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub remember_subtitle_selections: bool,
    /// Leaves watched items out of Home's "Latest" rows (`/Items/Latest` applies it).
    #[serde(default, deserialize_with = "nullable")]
    pub hide_played_in_latest: bool,
    /// The Chromecast receiver app this user casts to (the web client's *Google Cast version*),
    /// one of `/System/Info`'s `CastReceiverApplications`. Missing on older servers.
    pub cast_receiver_id: Option<String>,
}

/// Changes to a [`UserConfiguration`]: the fields that are `Some` are written, the rest stay
/// as the server has them.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserConfigurationChanges {
    /// An empty string clears the preference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_language_preference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_default_audio_track: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_language_preference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle_mode: Option<SubtitleMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_audio_selections: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_subtitle_selections: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hide_played_in_latest: Option<bool>,
}

impl UserConfigurationChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Adds `later`'s changes, which win over these where both change a field.
    pub fn merge(&mut self, later: Self) {
        fn take<T>(field: &mut Option<T>, later: Option<T>) {
            if later.is_some() {
                *field = later;
            }
        }
        take(&mut self.audio_language_preference, later.audio_language_preference);
        take(&mut self.play_default_audio_track, later.play_default_audio_track);
        take(
            &mut self.subtitle_language_preference,
            later.subtitle_language_preference,
        );
        take(&mut self.subtitle_mode, later.subtitle_mode);
        take(&mut self.remember_audio_selections, later.remember_audio_selections);
        take(
            &mut self.remember_subtitle_selections,
            later.remember_subtitle_selections,
        );
        take(&mut self.hide_played_in_latest, later.hide_played_in_latest);
    }

    /// Applies the changes to `config`, as the server will once they're saved.
    pub fn apply(&self, config: &mut UserConfiguration) {
        if let Some(language) = &self.audio_language_preference {
            config.audio_language_preference = Some(language.clone());
        }
        if let Some(language) = &self.subtitle_language_preference {
            config.subtitle_language_preference = Some(language.clone());
        }
        let flags = [
            (self.play_default_audio_track, &mut config.play_default_audio_track),
            (self.remember_audio_selections, &mut config.remember_audio_selections),
            (
                self.remember_subtitle_selections,
                &mut config.remember_subtitle_selections,
            ),
            (self.hide_played_in_latest, &mut config.hide_played_in_latest),
        ];
        for (change, field) in flags {
            if let Some(value) = change {
                *field = value;
            }
        }
        if let Some(mode) = self.subtitle_mode {
            config.subtitle_mode = mode;
        }
    }
}

/// A language the server knows, from `/Localization/Cultures`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Culture {
    #[serde(default)]
    pub display_name: String,
    /// The code the language preferences store, as the web client saves it.
    #[serde(rename = "ThreeLetterISOLanguageName")]
    pub three_letter_iso_language_name: Option<String>,
}

/// A client's stored display preferences. Only the free-form `CustomPrefs` are used.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct DisplayPreferences {
    #[serde(default, deserialize_with = "map_skip_nulls")]
    pub custom_prefs: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct QuickConnectResult {
    #[serde(default)]
    pub authenticated: bool,
    /// Kept by the client to poll for approval and to log in.
    pub secret: String,
    /// Shown to the user, who enters it in another signed-in client.
    pub code: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase", bound(deserialize = "T: Deserialize<'de>"))]
pub struct QueryResult<T> {
    #[serde(default, deserialize_with = "nullable")]
    pub items: Vec<T>,
    #[serde(default)]
    pub total_record_count: u32,
    #[serde(default)]
    pub start_index: u32,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct BaseItemDto {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub server_id: Option<String>,
    #[serde(rename = "Type", default)]
    pub kind: BaseItemKind,
    #[serde(default, deserialize_with = "nullable")]
    pub is_folder: bool,
    pub collection_type: Option<CollectionType>,
    pub parent_id: Option<String>,

    pub overview: Option<String>,
    /// Only present when requested with [`crate::models::ItemField::Taglines`].
    #[serde(default, deserialize_with = "nullable")]
    pub taglines: Vec<String>,
    pub production_year: Option<i32>,
    pub premiere_date: Option<String>,
    /// When the item was added to the library (`fields=DateCreated`), as the server writes it.
    pub date_created: Option<String>,
    /// A show's or folder's: when an item was last added under it.
    pub date_last_media_added: Option<String>,
    pub official_rating: Option<String>,
    pub community_rating: Option<f32>,
    pub run_time_ticks: Option<Ticks>,
    /// The production's original language, when the server and metadata provider expose it.
    pub original_language: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub genres: Vec<String>,

    pub series_id: Option<String>,
    pub series_name: Option<String>,
    pub season_id: Option<String>,
    pub season_name: Option<String>,
    /// Episode number, or season number for seasons.
    pub index_number: Option<i32>,
    /// Season number for episodes.
    pub parent_index_number: Option<i32>,
    pub child_count: Option<u32>,
    pub recursive_item_count: Option<u32>,
    /// A playlist entry's id, for moving or removing it. Present on playlist items; on 10.11
    /// and 12.2 it's the item's own id, so duplicate entries can't be told apart.
    pub playlist_item_id: Option<String>,
    /// Only present when requested with [`crate::models::ItemField::CanDelete`]. Not a
    /// permission check for playlists: other users' shared playlists report `true` too.
    pub can_delete: Option<bool>,
    /// Whether the user may download the original file. `/Items/{id}` sends it without asking;
    /// list endpoints (episodes included) need [`crate::models::ItemField::CanDownload`].
    /// Folders such as series and seasons report `false`; their episodes are what downloads.
    #[serde(default, deserialize_with = "nullable")]
    pub can_download: bool,

    pub user_data: Option<UserItemDataDto>,

    #[serde(default, deserialize_with = "map_skip_nulls")]
    pub image_tags: HashMap<ImageType, String>,
    #[serde(default, deserialize_with = "nullable")]
    pub backdrop_image_tags: Vec<String>,
    /// Image type -> image tag -> blurhash.
    #[serde(default, deserialize_with = "nullable")]
    pub image_blur_hashes: HashMap<ImageType, HashMap<String, Option<String>>>,
    pub primary_image_aspect_ratio: Option<f64>,
    pub series_primary_image_tag: Option<String>,
    pub parent_backdrop_item_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub parent_backdrop_image_tags: Vec<String>,
    pub parent_thumb_item_id: Option<String>,
    pub parent_thumb_image_tag: Option<String>,
    pub parent_logo_item_id: Option<String>,
    pub parent_logo_image_tag: Option<String>,

    /// Only present when requested with [`crate::models::ItemField::MediaSources`].
    /// More than one entry means multiple versions (movies, and episodes since 12.0).
    #[serde(default, deserialize_with = "nullable")]
    pub media_sources: Vec<MediaSourceInfo>,
    /// Cast and crew. Only present when requested with [`crate::models::ItemField::People`].
    #[serde(default, deserialize_with = "nullable")]
    pub people: Vec<BaseItemPerson>,
    /// Only present when requested with [`crate::models::ItemField::Chapters`].
    #[serde(default, deserialize_with = "nullable")]
    pub chapters: Vec<ChapterInfo>,
    /// Only present when requested with [`crate::models::ItemField::Studios`].
    #[serde(default, deserialize_with = "nullable")]
    pub studios: Vec<NameGuidPair>,
    /// Only present when requested with [`crate::models::ItemField::Tags`].
    #[serde(default, deserialize_with = "nullable")]
    pub tags: Vec<String>,
    /// Its ids in film databases (`Tmdb`, `Imdb`, ...). Only present when requested with
    /// [`crate::models::ItemField::ProviderIds`].
    /// Left out when empty, so that what was saved without them reads and writes the same.
    #[serde(
        default,
        deserialize_with = "map_skip_nulls",
        skip_serializing_if = "HashMap::is_empty"
    )]
    pub provider_ids: HashMap<String, String>,
    /// Where it was filmed, or for a person where they were born. Only present when requested
    /// with [`crate::models::ItemField::ProductionLocations`].
    #[serde(default, deserialize_with = "nullable")]
    pub production_locations: Vec<String>,
    /// Trailers on the web (usually YouTube). Only present when requested with
    /// [`crate::models::ItemField::RemoteTrailers`].
    #[serde(default, deserialize_with = "nullable")]
    pub remote_trailers: Vec<MediaUrl>,
    /// Trailer files next to the item (`GET /Items/{id}/LocalTrailers`).
    pub local_trailer_count: Option<u32>,
    /// Extras such as featurettes and deleted scenes (`GET /Items/{id}/SpecialFeatures`).
    pub special_feature_count: Option<u32>,
    /// Seek-bar preview tiles, by media source id and then thumbnail width. Only present when
    /// requested with [`crate::models::ItemField::Trickplay`], and generated.
    #[serde(default, deserialize_with = "nullable")]
    pub trickplay: HashMap<String, HashMap<String, TrickplayInfo>>,
}

/// The genres, tags, official ratings and years found among a library's items
/// (`GET /Items/Filters`), to filter by.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemFilterValues {
    #[serde(default, deserialize_with = "nullable")]
    pub genres: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub official_ratings: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub years: Vec<i32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NameGuidPair {
    pub name: String,
    pub id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaUrl {
    pub url: String,
    pub name: Option<String>,
}

/// One set of trickplay tiles: JPEG sheets of `tile_width` × `tile_height` thumbnails, each
/// `width` × `height`, one every `interval` ms. Sheet `n` holds thumbnails from
/// `n × tile_width × tile_height`, row by row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct TrickplayInfo {
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub thumbnail_count: u32,
    /// Milliseconds between thumbnails.
    pub interval: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct BaseItemPerson {
    pub id: String,
    pub name: String,
    /// The character, for actors.
    pub role: Option<String>,
    /// `Actor`, `Director`, `Writer`, `Producer`, `GuestStar`…
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    pub primary_image_tag: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ChapterInfo {
    #[serde(default, deserialize_with = "nullable")]
    pub start_position_ticks: Ticks,
    pub name: Option<String>,
    /// Set once the server extracted the chapter's image (a library option, off by default);
    /// fetched as `ImageType::Chapter` with the chapter's index.
    pub image_tag: Option<String>,
}

/// A stretch of an item marked by a segment provider plugin (e.g. Intro Skipper).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSegmentDto {
    #[serde(rename = "Type", default)]
    pub kind: MediaSegmentType,
    pub start_ticks: Ticks,
    pub end_ticks: Ticks,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserItemDataDto {
    /// Resume position. Since 12.0 this is the only place it is reported
    /// (`MediaSourceInfo.PlaybackPositionTicks` was removed).
    #[serde(default, deserialize_with = "nullable")]
    pub playback_position_ticks: Ticks,
    pub played_percentage: Option<f64>,
    #[serde(default, deserialize_with = "nullable")]
    pub play_count: u32,
    #[serde(default, deserialize_with = "nullable")]
    pub is_favorite: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub played: bool,
    pub unplayed_item_count: Option<u32>,
    pub last_played_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSourceInfo {
    pub id: String,
    /// Version label, e.g. `1080p`.
    pub name: Option<String>,
    pub container: Option<String>,
    pub size: Option<i64>,
    pub bitrate: Option<i64>,
    pub run_time_ticks: Option<Ticks>,
    #[serde(default, deserialize_with = "nullable")]
    pub supports_direct_play: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub supports_direct_stream: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub supports_transcoding: bool,
    /// Server-relative HLS URL, set when the server will only transcode (see `PlaybackInfo`).
    /// Carries an `ApiKey`; use [`crate::Client::transcode_url`], which removes it.
    pub transcoding_url: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub media_streams: Vec<MediaStream>,
    pub default_audio_stream_index: Option<i32>,
    pub default_subtitle_stream_index: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaStream {
    pub index: i32,
    #[serde(rename = "Type", default)]
    pub kind: MediaStreamType,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub display_title: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub is_default: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub is_forced: bool,
    /// The file marks this stream as original. Older servers omit it.
    #[serde(default, deserialize_with = "nullable")]
    pub is_original: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub is_external: bool,
    #[serde(default, deserialize_with = "nullable")]
    pub is_text_subtitle_stream: bool,
    /// A video stream whose frames are interlaced.
    #[serde(default, deserialize_with = "nullable")]
    pub is_interlaced: bool,
    /// How the server delivers a subtitle in this playback (`PlaybackInfo` responses only):
    /// `External` as a file at `delivery_url`, `Encode` burned into a transcode, `Embed`.
    pub delivery_method: Option<String>,
    /// Server-relative URL for subtitles delivered as files.
    pub delivery_url: Option<String>,
    /// Where the file is on the server, which identifies an external subtitle across refreshes
    /// (its `index` can move when another is added beside it).
    pub path: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// The display aspect ratio as the server probed it (`16:9`), which differs from the coded
    /// width over height for anamorphic video.
    pub aspect_ratio: Option<String>,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    /// Bits per second.
    pub bit_rate: Option<i64>,
    pub real_frame_rate: Option<f32>,
    pub average_frame_rate: Option<f32>,
    /// `SDR`, `HDR10`, `HDR10Plus`, `HLG`, `DOVI`…
    pub video_range_type: Option<String>,
}

impl MediaStream {
    /// Whether this stream is a file beside the media, which the app loads or downloads itself.
    /// Jellyfin and LAPSE can report one with `Path` set and `IsExternal` false, notably a
    /// subtitle in a `Subs` folder, so the path counts as well as the flag.
    pub fn is_external_file(&self) -> bool {
        self.is_external || self.path.is_some()
    }
}

/// Defines an enum that decodes from Jellyfin's string values, maps anything unrecognized to
/// `Other`, and can be turned back into the wire string for query parameters.
///
/// `Other` has no wire string of its own: it writes as an empty string, which any `other`
/// variant reads back as `Other` again, so a saved item never grows a value the server can't
/// have sent.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $wire)] $variant,)+
            #[default]
            #[serde(other)]
            Other,
        }

        impl $name {
            /// The wire string, or `None` for `Other`.
            pub fn as_str(self) -> Option<&'static str> {
                match self {
                    $(Self::$variant => Some($wire),)+
                    Self::Other => None,
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str().unwrap_or_default())
            }
        }
    };
}

wire_enum!(BaseItemKind {
    Movie = "Movie",
    Series = "Series",
    Season = "Season",
    Episode = "Episode",
    BoxSet = "BoxSet",
    Video = "Video",
    Trailer = "Trailer",
    MusicVideo = "MusicVideo",
    Playlist = "Playlist",
    Person = "Person",
    Folder = "Folder",
    CollectionFolder = "CollectionFolder",
    UserView = "UserView",
});

wire_enum!(CollectionType {
    Movies = "movies",
    TvShows = "tvshows",
    Music = "music",
    MusicVideos = "musicvideos",
    HomeVideos = "homevideos",
    BoxSets = "boxsets",
    Playlists = "playlists",
    LiveTv = "livetv",
    Books = "books",
    Photos = "photos",
    Folders = "folders",
});

wire_enum!(ImageType {
    Primary = "Primary",
    Art = "Art",
    Backdrop = "Backdrop",
    Banner = "Banner",
    Logo = "Logo",
    Thumb = "Thumb",
    Disc = "Disc",
    Box = "Box",
    Screenshot = "Screenshot",
    Menu = "Menu",
    Chapter = "Chapter",
    BoxRear = "BoxRear",
    Profile = "Profile",
});

wire_enum!(MediaStreamType {
    Audio = "Audio",
    Video = "Video",
    Subtitle = "Subtitle",
    EmbeddedImage = "EmbeddedImage",
    Data = "Data",
    Lyric = "Lyric",
});

wire_enum!(
    /// Extra fields to include in item responses (`fields=` query parameter).
    ItemField {
        Overview = "Overview",
        Genres = "Genres",
        People = "People",
        Studios = "Studios",
        Taglines = "Taglines",
        MediaSources = "MediaSources",
        MediaStreams = "MediaStreams",
        PrimaryImageAspectRatio = "PrimaryImageAspectRatio",
        ChildCount = "ChildCount",
        RecursiveItemCount = "RecursiveItemCount",
        DateCreated = "DateCreated",
        ParentId = "ParentId",
        ProviderIds = "ProviderIds",
        SortName = "SortName",
        Chapters = "Chapters",
        Trickplay = "Trickplay",
        Tags = "Tags",
        RemoteTrailers = "RemoteTrailers",
        CanDelete = "CanDelete",
        CanDownload = "CanDownload",
        ProductionLocations = "ProductionLocations",
    }
);

wire_enum!(
    MediaSegmentType {
        Unknown = "Unknown",
        Commercial = "Commercial",
        Preview = "Preview",
        Recap = "Recap",
        Outro = "Outro",
        Intro = "Intro",
    }
);

wire_enum!(
    /// Which subtitle track `PlaybackInfo` turns on by default, from
    /// [`UserConfiguration::subtitle_language_preference`]: `Default` the ones flagged default
    /// or forced, `Always` the preferred language's whatever the audio, `Smart` the preferred
    /// language's when the audio is in another, `Off` (`None` on the wire) none until one is
    /// picked.
    SubtitleMode {
        Default = "Default",
        Always = "Always",
        OnlyForced = "OnlyForced",
        Off = "None",
        Smart = "Smart",
    }
);

wire_enum!(ItemSortBy {
    Default = "Default",
    SortName = "SortName",
    DateCreated = "DateCreated",
    DateLastContentAdded = "DateLastContentAdded",
    DatePlayed = "DatePlayed",
    PremiereDate = "PremiereDate",
    ProductionYear = "ProductionYear",
    CommunityRating = "CommunityRating",
    Runtime = "Runtime",
    Random = "Random",
    ParentIndexNumber = "ParentIndexNumber",
    IndexNumber = "IndexNumber",
});

wire_enum!(ItemFilter {
    IsFolder = "IsFolder",
    IsNotFolder = "IsNotFolder",
    IsPlayed = "IsPlayed",
    IsUnplayed = "IsUnplayed",
    IsFavorite = "IsFavorite",
    IsResumable = "IsResumable",
});

/// Wire strings for a list of enum values, dropping `Other`.
pub(crate) fn wire_list<T: Copy>(values: &[T], as_str: fn(T) -> Option<&'static str>) -> Vec<&'static str> {
    values.iter().filter_map(|v| as_str(*v)).collect()
}

/// Treats an explicit `null` like a missing field.
fn nullable<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(de)?.unwrap_or_default())
}

/// Decodes a map whose values may be `null`, dropping those entries.
fn map_skip_nulls<'de, D, K, V>(de: D) -> Result<HashMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: Eq + Hash + Deserialize<'de>,
    V: Deserialize<'de>,
{
    let map = Option::<HashMap<K, Option<V>>>::deserialize(de)?.unwrap_or_default();
    Ok(map.into_iter().filter_map(|(k, v)| Some((k, v?))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_with_nulls_and_unknown_values() {
        let json = r#"{
            "Id": "abc", "Name": "Pilot", "Type": "Episode", "IsFolder": null,
            "CollectionType": "something-new", "Genres": null,
            "ImageTags": {"Primary": "t1", "Logo": null, "FutureType": "x"},
            "UserData": {"PlaybackPositionTicks": 150000000, "Played": false},
            "MediaSources": [{"Id": "ms", "Name": "1080p", "MediaStreams": [
                {"Index": 0, "Type": "Video", "Width": 1920},
                {"Index": 1, "Type": "Hologram"}
            ]}],
            "SomeFieldFromTheFuture": 1
        }"#;
        let item: BaseItemDto = serde_json::from_str(json).unwrap();
        assert_eq!(item.kind, BaseItemKind::Episode);
        assert_eq!(item.collection_type, Some(CollectionType::Other));
        assert!(!item.is_folder && item.genres.is_empty());
        assert_eq!(item.image_tags.get(&ImageType::Primary).map(String::as_str), Some("t1"));
        assert!(!item.image_tags.contains_key(&ImageType::Logo));
        assert_eq!(item.user_data.unwrap().playback_position_ticks, Ticks(150_000_000));
        let streams = &item.media_sources[0].media_streams;
        assert_eq!(streams[0].kind, MediaStreamType::Video);
        assert_eq!(streams[1].kind, MediaStreamType::Other);
    }

    /// Jellyfin (and LAPSE through it) can list a subtitle file in a `Subs` folder with its
    /// `Path` set but `IsExternal` false; it's still a file beside the media, not an embedded
    /// track, so the app loads it as one.
    #[test]
    fn a_path_makes_a_subtitle_a_file() {
        let json = r#"{"Index": 2, "Type": "Subtitle", "IsExternal": false,
            "Path": "/media/Movies/Film/Subs/Film.eng.srt"}"#;
        let stream: MediaStream = serde_json::from_str(json).unwrap();
        assert!(stream.is_external_file());
        let flag_only: MediaStream =
            serde_json::from_str(r#"{"Index": 3, "Type": "Subtitle", "IsExternal": true}"#).unwrap();
        assert!(flag_only.is_external_file());
        let embedded: MediaStream = serde_json::from_str(r#"{"Index": 4, "Type": "Subtitle"}"#).unwrap();
        assert!(!embedded.is_external_file());
    }
}
