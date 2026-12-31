//! Client-side language preferences, applied to the selected version before playback.

use std::collections::HashMap;
use std::sync::LazyLock;

use jellyfin::Client;
use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, MediaSourceInfo, MediaStream, MediaStreamType};
use serde::{Deserialize, Serialize};

struct LanguageCode {
    canonical: &'static str,
    /// The catalog's first name for the language, without its alternates.
    name: &'static str,
    /// An ISO 639-2 family (`Slavic languages`) rather than one language: not something a
    /// track can be in, so the pickers leave it out.
    collective: bool,
}

struct Catalog {
    codes: HashMap<&'static str, LanguageCode>,
    /// Names, lowercased, to the code they select a language by.
    names: HashMap<String, &'static str>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let mut catalog = Catalog {
        codes: HashMap::new(),
        names: HashMap::new(),
    };
    for line in include_str!("language_codes.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let mut fields = line.split('|');
        let (Some(bib), Some(term), Some(short), Some(name)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let canonical = [short, term, bib]
            .into_iter()
            .find(|code| !code.is_empty())
            .unwrap_or(bib);
        let display = name.split(';').next().unwrap_or(name).trim();
        let language = LanguageCode {
            canonical,
            name: display,
            collective: is_collective(display),
        };
        for code in [bib, term, short].into_iter().filter(|code| !code.is_empty()) {
            catalog.codes.insert(code, LanguageCode { ..language });
        }
        for alternative in name.split(';') {
            catalog.names.insert(alternative.trim().to_lowercase(), canonical);
        }
    }
    for (code, canonical, name) in EXTRA_CODES {
        catalog.codes.insert(
            code,
            LanguageCode {
                canonical,
                name,
                collective: false,
            },
        );
    }
    catalog
});

/// An ISO 639-2 collection code names a family, a group of languages or no language at all.
fn is_collective(name: &str) -> bool {
    let lowercase = name.to_lowercase();
    lowercase.contains("languages") || lowercase.starts_with("creoles and pidgins") || lowercase == "zapotec"
}

/// Codes the ISO 639-2 catalog leaves out but that system locales and stream tags use. Cantonese
/// is a language of its own, not a variety of Chinese; Mandarin is a variety of Chinese, so it
/// shares `zh`.
const EXTRA_CODES: [(&str, &str, &str); 2] = [("cmn", "zh", "Chinese"), ("yue", "yue", "Cantonese")];

/// Two-letter tags that older systems and metadata still use for a language.
const LEGACY_TAGS: [(&str, &str); 3] = [("iw", "he"), ("in", "id"), ("ji", "yi")];

/// Compare a system locale, metadata language, catalog name or stream tag as a base language.
/// Keep valid three-letter tags outside ISO 639-2 too, so the user can still use a language the
/// OS knows. A tag that is a valid code wins over a language name it spells (`ga` is Irish, not
/// the Ga language `gaa`).
pub fn normalize(tag: &str) -> Option<String> {
    let tag = tag.trim();
    let mut code = tag.split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
    if let Some((_, modern)) = LEGACY_TAGS.iter().find(|(legacy, _)| *legacy == code) {
        code = (*modern).to_owned();
    }
    if (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase()) {
        if matches!(code.as_str(), "und" | "mul" | "mis" | "zxx") {
            return None;
        }
        return Some(
            CATALOG
                .codes
                .get(code.as_str())
                .map_or(code.as_str(), |code| code.canonical)
                .to_owned(),
        );
    }
    CATALOG
        .names
        .get(&tag.to_lowercase())
        .map(|canonical| (*canonical).to_owned())
}

/// Whether a stream's tag, already normalized, is the language a preference asked for. A generic
/// tag covers its varieties: `nor` is `no`, so it matches a Bokmål (`nb`) or Nynorsk (`nn`)
/// preference too, and Filipino (`fil`) and Tagalog (`tl`) name the same tracks. Cantonese
/// (`yue`) is not Chinese (`zh`) and they never match each other.
fn same_language(preference: &str, tag: &str) -> bool {
    preference == tag
        || matches!(
            (preference, tag),
            ("no", "nb" | "nn") | ("nb" | "nn", "no") | ("fil", "tl") | ("tl", "fil")
        )
}

pub fn known_from_locales(locales: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    let mut known = Vec::new();
    for code in locales.into_iter().filter_map(|tag| normalize(tag.as_ref())) {
        if !known.contains(&code) {
            known.push(code);
        }
    }
    known
}

/// A language's name from the bundled catalog, for a code from the config or the server.
pub fn display_name(code: &str) -> Option<&'static str> {
    let code = normalize(code)?;
    CATALOG.codes.get(code.as_str()).map(|code| code.name)
}

/// Known languages first, keeping their order. Include saved codes outside the catalog so
/// their controls still show the current value and the user can remove them, but leave out the
/// ISO 639-2 families: a track is never in "Slavic languages".
pub fn choices<'a>(known: &'a [String], saved: impl IntoIterator<Item = &'a str>) -> Vec<(&'a str, &'a str)> {
    let label = |code| CATALOG.codes.get(code).map_or(code, |code| code.name);
    let mut other: Vec<_> = CATALOG
        .codes
        .iter()
        .filter_map(|(&key, code)| (key == code.canonical && !code.collective).then_some((key, code.name)))
        .collect();
    for code in saved {
        if !other.iter().any(|&(existing, _)| code == existing) {
            other.push((code, label(code)));
        }
    }
    other.retain(|&(code, _)| !known.iter().any(|known| known == code));
    other.sort_unstable_by_key(|&(code, name)| (name, code));
    known
        .iter()
        .map(|code| (code.as_str(), label(code.as_str())))
        .chain(other)
        .collect()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackLanguages {
    /// Missing until the first load. An empty, saved list is a choice.
    pub known: Option<Vec<String>>,
    pub movie: TrackDefaults,
    pub series: TrackDefaults,
    pub anime: TrackDefaults,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackDefaults {
    pub audio: Option<Preference>,
    pub subtitles: Option<Preference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preference {
    Original,
    Language(String),
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Movie,
    Series,
    Anime,
}

impl MediaKind {
    fn of(item: &BaseItemDto) -> Option<Self> {
        match item.kind {
            BaseItemKind::Movie => Some(Self::Movie),
            BaseItemKind::Episode => Some(Self::Series),
            _ => None,
        }
    }
}

impl TrackLanguages {
    pub fn defaults(&self, kind: MediaKind) -> &TrackDefaults {
        match kind {
            MediaKind::Movie => &self.movie,
            MediaKind::Series => &self.series,
            MediaKind::Anime => &self.anime,
        }
    }

    pub fn defaults_mut(&mut self, kind: MediaKind) -> &mut TrackDefaults {
        match kind {
            MediaKind::Movie => &mut self.movie,
            MediaKind::Series => &mut self.series,
            MediaKind::Anime => &mut self.anime,
        }
    }

    /// Look up metadata only for items and automatic tracks a device preference can affect.
    pub fn applies_to(&self, item: &BaseItemDto, audio: bool, subtitles: bool) -> bool {
        let Some(kind) = MediaKind::of(item) else { return false };
        [self.defaults(kind), &self.anime]
            .into_iter()
            .any(|defaults| (audio && defaults.audio.is_some()) || (subtitles && defaults.subtitles.is_some()))
    }
}

#[derive(Debug)]
pub struct MediaLanguage {
    pub kind: MediaKind,
    original: Option<String>,
}

impl MediaLanguage {
    pub fn from_items(item: &BaseItemDto, series: Option<&BaseItemDto>) -> Option<Self> {
        let original = [Some(item), series]
            .into_iter()
            .flatten()
            .find_map(|item| item.original_language.as_deref().and_then(normalize));
        let mut kind = MediaKind::of(item)?;
        let matches = |name: &str| {
            [Some(item), series].into_iter().flatten().any(|item| {
                item.tags
                    .iter()
                    .chain(&item.genres)
                    .any(|tag| tag.trim().eq_ignore_ascii_case(name))
            })
        };
        if matches("anime")
            || matches("japanese animation")
            || (original.as_deref() == Some("ja") && matches("animation"))
        {
            kind = MediaKind::Anime;
        }
        Some(Self { kind, original })
    }

    /// Fetches the item and, for an episode, its series. `saved_series` is a downloaded copy's
    /// parent metadata, used when the server can't supply it offline or the series fetch fails.
    pub async fn load(client: &Client, item: &BaseItemDto, saved_series: Option<&BaseItemDto>) -> Option<Self> {
        // A DTO that already calls the item anime and names its original language answers both
        // of the defaults' questions; no request can add to that.
        let from_dto = Self::from_items(item, saved_series);
        if from_dto
            .as_ref()
            .is_some_and(|media| media.kind == MediaKind::Anime && media.original.is_some())
        {
            return from_dto;
        }
        let fields = [ItemField::Tags, ItemField::Genres];
        let (full, series) = tokio::join!(client.item(&item.id, &fields), async {
            if item.kind == BaseItemKind::Episode
                && let Some(id) = item.series_id.as_deref()
            {
                client.item(id, &fields).await.ok()
            } else {
                None
            }
        });
        let full = full.as_ref().unwrap_or(item);
        let series = if series.is_none()
            && item.series_id.is_none()
            && full.kind == BaseItemKind::Episode
            && let Some(id) = full.series_id.as_deref()
        {
            client.item(id, &fields).await.ok()
        } else {
            series
        };
        Self::from_items(full, series.as_ref().or(saved_series))
    }

    /// The index to request, or `None` to keep Jellyfin's selection. For Original, item
    /// metadata takes precedence over file flags. A known original audio language can also
    /// identify matching subtitles, but a file's default flag alone never identifies Original.
    pub fn select(
        &self,
        source: &MediaSourceInfo,
        kind: MediaStreamType,
        preference: &Preference,
        available: impl Fn(&MediaStream) -> bool,
    ) -> Option<i32> {
        let original = *preference == Preference::Original;
        let language = |stream: &MediaStream| stream.language.as_deref().and_then(normalize);
        let original_audio = || {
            source
                .media_streams
                .iter()
                .filter(|s| s.kind == MediaStreamType::Audio && s.is_original)
                .find_map(language)
        };
        let target = match preference {
            Preference::Language(code) => Some(normalize(code)?),
            Preference::Original => self.original.clone().or_else(original_audio),
            Preference::Off => return (kind == MediaStreamType::Subtitle).then_some(-1),
        };
        source
            .media_streams
            .iter()
            .filter(|stream| {
                stream.kind == kind
                    && stream.index >= 0
                    && available(stream)
                    && match (target.as_ref(), language(stream).as_ref()) {
                        (Some(target), Some(language)) => same_language(target, language),
                        (_, None) | (None, _) => original && stream.is_original,
                    }
            })
            .min_by_key(|stream| {
                (
                    stream.is_forced,
                    language(stream).is_none(),
                    original && !stream.is_original,
                    !stream.is_default,
                    stream.index,
                )
            })
            .map(|stream| stream.index)
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemDto, MediaSourceInfo, MediaStreamType};
    use serde_json::json;

    use super::{MediaKind, MediaLanguage, Preference, choices, display_name, known_from_locales, normalize};

    #[test]
    fn locales_names_and_legacy_tags_normalize_to_the_same_code() {
        assert_eq!(
            known_from_locales(["pt_PT.UTF-8", "PT-br", "fre", "FRA", "yue-HK", "C"]),
            ["pt", "fr", "yue"]
        );
        assert_eq!(normalize("zho-Hant").as_deref(), Some("zh"));
        assert_eq!(normalize("chi").as_deref(), Some("zh"));
        // Mandarin is a variety of Chinese; Cantonese is a language of its own.
        assert_eq!(normalize("cmn-Hans").as_deref(), Some("zh"));
        assert_eq!(normalize("yue-HK").as_deref(), Some("yue"));
        // Full catalog names, in any case, and the alternates they list.
        assert_eq!(normalize("Japanese").as_deref(), Some("ja"));
        assert_eq!(normalize("PORTUGUESE").as_deref(), Some("pt"));
        assert_eq!(normalize("Pilipino").as_deref(), Some("fil"));
        // Older two-letter tags some systems and metadata still use.
        assert_eq!(normalize("iw").as_deref(), Some("he"));
        assert_eq!(normalize("iw-IL").as_deref(), Some("he"));
        assert_eq!(normalize("in").as_deref(), Some("id"));
        assert_eq!(normalize("ji").as_deref(), Some("yi"));
        assert_eq!(normalize("und"), None);
        assert_eq!(normalize("POSIX"), None);
    }

    #[test]
    fn catalog_names_resolve_from_codes_and_tags() {
        assert_eq!(display_name("jpn"), Some("Japanese"));
        assert_eq!(display_name("ja-JP"), Some("Japanese"));
        assert_eq!(display_name("Japanese"), Some("Japanese"));
        assert_eq!(display_name("xx"), None);
    }

    #[test]
    fn language_choices_start_with_the_known_languages_in_order() {
        let known = ["ja".to_owned(), "pt".to_owned(), "yue".to_owned()];
        let options = choices(&known, ["pt"]);
        assert_eq!(
            &options[..3],
            &[("ja", "Japanese"), ("pt", "Portuguese"), ("yue", "Cantonese")]
        );
        assert!(options[3..].windows(2).all(|pair| pair[0].1 <= pair[1].1));
        assert_eq!(options.iter().filter(|(code, _)| *code == "pt").count(), 1);
        assert_eq!(options.iter().filter(|&(_, label)| *label == "Chinese").count(), 1);
        // Cantonese can be picked on a system that knows only English.
        let english = ["en".to_owned()];
        let english_only = choices(&english, []);
        assert!(english_only.contains(&("yue", "Cantonese")));
    }

    #[test]
    fn language_choices_leave_out_iso_families_and_show_one_name_each() {
        let known = ["ja".to_owned()];
        let options = choices(&known, []);
        assert!(
            !options
                .iter()
                .any(|&(code, _)| matches!(code, "sla" | "afa" | "sgn" | "roa" | "crp" | "cpe" | "zap")),
            "{options:?}"
        );
        assert!(
            !options
                .iter()
                .any(|&(_, name)| name.to_lowercase().contains("languages")),
            "{options:?}"
        );
        assert!(options.contains(&("ja", "Japanese")));
        assert!(options.contains(&("yue", "Cantonese")));
        assert!(options.contains(&("he", "Hebrew")));
        assert!(options.contains(&("tl", "Tagalog")));
        assert!(options.contains(&("fil", "Filipino")));
        // A saved family stays visible so the row can clear it.
        let saved = choices(&known, ["sla", "zap"]);
        assert!(saved.contains(&("sla", "Slavic languages")));
        assert!(saved.contains(&("zap", "Zapotec")));
        // Alternates are the catalog's own separators, never shown.
        assert!(!saved.iter().any(|&(_, name)| name.contains(';')), "{saved:?}");
    }

    #[test]
    fn generic_and_regional_tags_match_their_language() {
        let item: BaseItemDto = serde_json::from_value(json!({"Id": "m", "Type": "Movie"})).unwrap();
        let source: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "version", "MediaStreams": [
                { "Index": 1, "Type": "Audio", "Language": "cmn" },
                { "Index": 2, "Type": "Audio", "Language": "nor" },
                { "Index": 3, "Type": "Subtitle", "Language": "yue" },
                { "Index": 4, "Type": "Subtitle", "Language": "zho-Hant" },
                { "Index": 5, "Type": "Subtitle", "Language": "tgl" },
            ]
        }))
        .unwrap();
        let media = MediaLanguage::from_items(&item, None).unwrap();
        let select = |kind: MediaStreamType, preference: &str| {
            media.select(&source, kind, &Preference::Language(preference.into()), |_| true)
        };
        assert_eq!(select(MediaStreamType::Audio, "zh"), Some(1), "Mandarin is Chinese");
        assert_eq!(
            select(MediaStreamType::Audio, "nb"),
            Some(2),
            "a generic nor tag fits Bokmål"
        );
        assert_eq!(select(MediaStreamType::Audio, "no"), Some(2));
        assert_eq!(select(MediaStreamType::Subtitle, "yue"), Some(3));
        assert_eq!(
            select(MediaStreamType::Subtitle, "zh"),
            Some(4),
            "Cantonese isn't Chinese"
        );
        assert_eq!(
            select(MediaStreamType::Subtitle, "fil"),
            Some(5),
            "Filipino and Tagalog name the same tracks"
        );
    }

    /// A DTO that already marks the item anime and names its original language answers
    /// everything the defaults ask, so the lookup must not request the item again.
    #[tokio::test]
    async fn an_anime_dto_with_an_original_language_asks_the_server_nothing() {
        use jellyfin::Client;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/Items/movie"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;
        let info = jellyfin::ClientInfo {
            client: "Tabbyfin".into(),
            device: "test".into(),
            device_id: "track-defaults".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        };
        let client = Client::new(&server.uri(), info).unwrap();
        let item: BaseItemDto = serde_json::from_value(json!({
            "Id": "movie", "Type": "Movie", "Tags": ["Anime"], "OriginalLanguage": "ja"
        }))
        .unwrap();
        let media = MediaLanguage::load(&client, &item, None)
            .await
            .expect("the DTO's classification");
        assert_eq!(media.kind, MediaKind::Anime);
        assert_eq!(media.original.as_deref(), Some("ja"));
    }

    #[test]
    fn an_episode_uses_its_series_metadata_to_classify_anime_and_resolve_original() {
        let episode: BaseItemDto = serde_json::from_value(json!({"Id": "e", "Type": "Episode"})).unwrap();
        let series = serde_json::from_value(json!({
            "Id": "s", "Type": "Series", "Genres": ["Animation"], "OriginalLanguage": "ja-JP"
        }))
        .unwrap();
        assert_eq!(
            MediaLanguage::from_items(&episode, None).unwrap().kind,
            MediaKind::Series
        );
        let anime = MediaLanguage::from_items(&episode, Some(&series)).unwrap();
        assert_eq!(anime.kind, MediaKind::Anime);
        assert_eq!(anime.original.as_deref(), Some("ja"));
        let film = serde_json::from_value(json!({"Id": "m", "Type": "Movie", "Tags": ["Anime"]})).unwrap();
        assert_eq!(MediaLanguage::from_items(&film, None).unwrap().kind, MediaKind::Anime);
    }

    #[test]
    fn original_and_language_preferences_resolve_only_when_the_track_is_available() {
        let item: BaseItemDto = serde_json::from_value(json!({"Id": "m", "Type": "Movie"})).unwrap();
        let source: MediaSourceInfo = serde_json::from_value(json!({
            "Id": "version", "DefaultAudioStreamIndex": 1, "MediaStreams": [
                { "Index": 1, "Type": "Audio", "Language": "eng", "IsDefault": true },
                { "Index": 2, "Type": "Audio", "Language": "jpn", "IsOriginal": true },
                { "Index": 3, "Type": "Subtitle", "Language": "jpn", "IsForced": true, "IsDefault": true },
                { "Index": 4, "Type": "Subtitle", "Language": "ja-JP" },
                { "Index": 5, "Type": "Subtitle", "Language": "fre", "IsExternal": true },
            ]
        }))
        .unwrap();
        let media = MediaLanguage::from_items(&item, None).unwrap();
        assert_eq!(
            media.select(&source, MediaStreamType::Audio, &Preference::Original, |_| true),
            Some(2)
        );
        assert_eq!(
            media.select(&source, MediaStreamType::Subtitle, &Preference::Original, |_| true),
            Some(4)
        );
        let french = Preference::Language("fr".into());
        assert_eq!(
            media.select(&source, MediaStreamType::Subtitle, &french, |_| true),
            Some(5)
        );
        assert_eq!(
            media.select(&source, MediaStreamType::Subtitle, &french, |s| !s.is_external),
            None
        );
        let dubbed = BaseItemDto {
            original_language: Some("pt".into()),
            ..item
        };
        let media = MediaLanguage::from_items(&dubbed, None).unwrap();
        assert_eq!(
            media.select(&source, MediaStreamType::Audio, &Preference::Original, |_| true),
            None
        );
        assert_eq!(
            media.select(&source, MediaStreamType::Subtitle, &Preference::Off, |_| true),
            Some(-1)
        );
    }
}
