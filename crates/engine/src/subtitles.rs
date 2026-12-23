//! Searching for subtitles, downloading one, and the LAPSE subtitle sync: the rules the
//! player's and the item's dialogs share, without any dialog's state.

use std::time::Duration;

use jellyfin::models::{
    BaseItemDto, Culture, ItemField, MediaSourceInfo, MediaStreamType, RemoteSubtitleInfo, UserDto,
};
use jellyfin::{Client, SubtitleOption, SyncOutcome};

use crate::i18n::{self, Language, tr};
use crate::item_menu;
use crate::services::Services;
use crate::tracks;

/// How often, and how many times, a refreshed item is read for a new stream the server added in
/// the background.
const POLL_EVERY: Duration = Duration::from_secs(1);
const POLL_TIMES: usize = 15;

/// One provider result, with the words its row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    pub id: String,
    pub name: String,
    pub detail: String,
    /// What a screen reader reads: the name and its detail, or the name alone.
    pub label: String,
    /// Made for this very file (a hash match).
    pub exact: bool,
}

/// What downloading a subtitle did.
#[derive(Debug, Clone)]
pub enum Downloaded {
    /// The item's versions now carry the new subtitle.
    Added(Vec<MediaSourceInfo>),
    /// The server took the request but no new stream appeared.
    Missing,
}

/// One subtitle LAPSE can sync, with the words its row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncTrack {
    /// The opaque server path the sync request takes.
    pub id: String,
    pub name: String,
    pub detail: Option<String>,
    pub enabled: bool,
}

/// The subtitles LAPSE lists for an item, and the one picked first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncList {
    pub unavailable: bool,
    pub tracks: Vec<SyncTrack>,
    pub selected: Option<usize>,
}

/// What a LAPSE sync run says.
#[derive(Debug, Clone)]
pub enum SyncFinished {
    Synced {
        sources: Vec<MediaSourceInfo>,
        output_path: String,
    },
    /// Already aligned: nothing to apply.
    Unchanged,
    /// Wrote a candidate LAPSE couldn't confirm.
    Review,
    NotChanged,
    NoVerdict,
    Failed,
    EngineMissing,
    MissingTrack,
}

/// The language a search starts in: the user's subtitle language, else the interface's. The
/// server wants three-letter codes, which is also how the preference is stored.
pub fn initial_language(user: &UserDto, interface: Language) -> String {
    let preferred = user
        .configuration
        .as_ref()
        .and_then(|config| config.subtitle_language_preference.as_deref())
        .map(str::trim)
        .filter(|code| !code.is_empty());
    match preferred {
        Some(code) => code.to_owned(),
        None => match interface {
            Language::English => "eng",
            Language::PortuguesePortugal => "por",
            Language::Spanish => "spa",
        }
        .to_owned(),
    }
}

/// The language a search starts in in the interface's current language.
pub fn search_language(user: &UserDto) -> String {
    initial_language(user, i18n::current())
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

/// Whether the signed-in user may search this item for subtitles.
pub fn can_search(user: &UserDto, item: &BaseItemDto) -> bool {
    user.can_manage_subtitles() && item_menu::can_search_subtitles(item)
}

/// Whether the player offers Sync subtitle for what plays now: not casting, not in a SyncPlay
/// group, and playing a stream from the server rather than a downloaded file.
pub fn sync_allowed(services: &Services) -> bool {
    !services.is_casting()
        && !services.in_group()
        && services
            .playback
            .now_playing()
            .is_some_and(|state| !state.stream.from_disk && state.group_item.is_none())
}

/// What a search result says about itself after its name: whether it's made for this very file,
/// the provider, the format, and how often it was downloaded (or its rating).
pub fn detail(subtitle: &RemoteSubtitleInfo) -> String {
    let mut parts: Vec<String> = Vec::new();
    if subtitle.is_hash_match {
        parts.push(tr!("subtitle-search-exact"));
    }
    parts.extend(subtitle.provider_name.clone().filter(|name| !name.is_empty()));
    parts.extend(subtitle.format.as_ref().map(|format| format.to_uppercase()));
    match (subtitle.download_count, subtitle.community_rating) {
        (Some(count), _) if count > 0 => parts.push(tr!(
            "subtitle-search-downloads",
            count = count,
            digits = i18n::grouped(count.into())
        )),
        (_, Some(rating)) if rating > 0. => {
            parts.push(tr!(
                "subtitle-search-rating",
                rating = i18n::decimal(format!("{rating:.1}"))
            ));
        }
        _ => {}
    }
    parts.join(" · ")
}

/// A result's row as a record shows it: exact matches first, then the provider's own order.
pub fn search_results(found: Vec<RemoteSubtitleInfo>) -> Vec<SearchResult> {
    let mut found = found;
    found.sort_by_key(|subtitle| !subtitle.is_hash_match);
    found
        .into_iter()
        .map(|subtitle| {
            let detail = detail(&subtitle);
            let label = if detail.is_empty() {
                subtitle.name.clone()
            } else {
                tr!(
                    "subtitle-search-row-label",
                    name = subtitle.name.as_str(),
                    detail = detail.as_str()
                )
            };
            SearchResult {
                id: subtitle.id,
                name: subtitle.name,
                detail,
                label,
                exact: subtitle.is_hash_match,
            }
        })
        .collect()
}

/// Asks the server's subtitle providers for an item's subtitles in one language.
pub async fn search(client: &Client, item_id: &str, language: &str) -> jellyfin::Result<Vec<RemoteSubtitleInfo>> {
    client.search_subtitles(item_id, language, false).await
}

/// How many external subtitle streams an item's versions have between them.
pub fn external_subtitles(sources: &[MediaSourceInfo]) -> usize {
    sources
        .iter()
        .flat_map(|source| &source.media_streams)
        .filter(|stream| stream.kind == MediaStreamType::Subtitle && stream.is_external_file())
        .count()
}

/// Has the server download a result, then waits for the new stream to appear.
pub async fn download(client: &Client, item_id: &str, subtitle_id: &str) -> jellyfin::Result<Downloaded> {
    download_with_poll(client, item_id, subtitle_id, POLL_EVERY, POLL_TIMES).await
}

async fn download_with_poll(
    client: &Client,
    item_id: &str,
    subtitle_id: &str,
    every: Duration,
    times: usize,
) -> jellyfin::Result<Downloaded> {
    let before = external_subtitles(&client.item(item_id, &[ItemField::MediaSources]).await?.media_sources);
    client.download_subtitle(item_id, subtitle_id).await?;
    for _ in 0..times {
        if !every.is_zero() {
            tokio::time::sleep(every).await;
        }
        let item = client.item(item_id, &[ItemField::MediaSources]).await?;
        if external_subtitles(&item.media_sources) > before {
            return Ok(Downloaded::Added(item.media_sources));
        }
    }
    Ok(Downloaded::Missing)
}

/// The subtitles LAPSE lists for an item.
pub async fn lapse_tracks(client: &Client, item_id: &str) -> jellyfin::Result<Vec<SubtitleOption>> {
    client.lapse_subtitles(item_id).await
}

/// A LAPSE option the sync can run on: supported and with a path.
fn eligible(subtitle: &SubtitleOption) -> bool {
    subtitle.supported != Some(false) && subtitle.path.as_deref().is_some_and(|path| !path.trim().is_empty())
}

/// The LAPSE tracks as the sync dialog lists them, with the track picked first: the preferred
/// path when it's still offered, else the first eligible one.
pub fn sync_list(subtitles: Vec<SubtitleOption>, preferred: Option<&str>) -> SyncList {
    let tracks: Vec<SyncTrack> = subtitles
        .iter()
        .enumerate()
        .map(|(i, subtitle)| {
            let number = i + 1;
            let enabled = eligible(subtitle);
            let name = subtitle
                .display_name
                .as_deref()
                .filter(|name| !name.trim().is_empty() && !name.contains(['/', '\\']))
                .map(str::to_owned)
                .unwrap_or_else(|| tr!("subtitle-sync-track", number = number));
            let detail = if !enabled {
                Some(tr!("subtitle-sync-unsupported"))
            } else if subtitle.synced == Some(true) {
                Some(tr!("subtitle-sync-unchanged"))
            } else {
                subtitle
                    .format
                    .as_deref()
                    .filter(|format| !format.contains(['/', '\\']))
                    .map(str::to_uppercase)
            };
            SyncTrack {
                id: subtitle.path.clone().unwrap_or_default(),
                name,
                detail,
                enabled,
            }
        })
        .collect();
    let selected = preferred
        .and_then(|path| tracks.iter().position(|track| track.enabled && track.id == path))
        .or_else(|| tracks.iter().position(|track| track.enabled));
    SyncList {
        unavailable: false,
        tracks,
        selected,
    }
}

/// What a finished sync says while the dialog stays open. Synced and Unchanged close the dialog
/// and are announced by a toast instead.
pub fn sync_message(finished: &SyncFinished) -> Option<String> {
    match finished {
        SyncFinished::Synced { .. } | SyncFinished::Unchanged => None,
        SyncFinished::Review => Some(tr!("subtitle-sync-review")),
        SyncFinished::NotChanged => Some(tr!("subtitle-sync-not-changed")),
        SyncFinished::NoVerdict => Some(tr!("subtitle-sync-no-verdict")),
        SyncFinished::Failed => Some(tr!("subtitle-sync-failed")),
        SyncFinished::EngineMissing => Some(tr!("subtitle-sync-engine-missing")),
        SyncFinished::MissingTrack => Some(tr!("subtitle-sync-missing-track")),
    }
}

/// Asks LAPSE to sync an item's subtitle, then waits for the corrected track to be listed.
pub async fn sync(client: &Client, item_id: &str, path: &str) -> jellyfin::Result<SyncFinished> {
    sync_with_poll(client, item_id, path, POLL_EVERY, POLL_TIMES).await
}

async fn sync_with_poll(
    client: &Client,
    item_id: &str,
    path: &str,
    every: Duration,
    times: usize,
) -> jellyfin::Result<SyncFinished> {
    let result = client.lapse_sync(item_id, path).await?;
    // LAPSE reports a missing engine as a failed run. Keep its raw error out of the UI.
    if !result.success
        && result
            .error
            .as_deref()
            .is_some_and(|error| error.ends_with(" is not installed. Install it from the LAPSE dashboard first."))
    {
        return Ok(SyncFinished::EngineMissing);
    }
    match result.outcome() {
        SyncOutcome::AlreadyInSync => return Ok(SyncFinished::Unchanged),
        SyncOutcome::Solid => {}
        SyncOutcome::Review => return Ok(SyncFinished::Review),
        SyncOutcome::Unchanged => return Ok(SyncFinished::NotChanged),
        SyncOutcome::NoVerdict => return Ok(SyncFinished::NoVerdict),
        SyncOutcome::Failed => return Ok(SyncFinished::Failed),
    }
    let Some(output_path) = result.output_path.filter(|output| !output.trim().is_empty()) else {
        return Ok(SyncFinished::Failed);
    };
    client.lapse_rescan(item_id).await?;
    for _ in 0..times {
        if !every.is_zero() {
            tokio::time::sleep(every).await;
        }
        let item = client.item(item_id, &[ItemField::MediaSources]).await?;
        if item
            .media_sources
            .iter()
            .any(|source| tracks::external_subtitle(source, &output_path).is_some())
        {
            return Ok(SyncFinished::Synced {
                sources: item.media_sources,
                output_path,
            });
        }
    }
    Ok(SyncFinished::MissingTrack)
}

#[cfg(test)]
mod tests {
    use jellyfin::SubtitleOption;
    use jellyfin::models::{Culture, RemoteSubtitleInfo, UserDto};
    use serde_json::json;

    use super::{
        Language, SyncFinished, SyncTrack, detail, initial_language, language_list, search_results, sync_list,
        sync_message,
    };

    fn user(preference: Option<&str>) -> UserDto {
        serde_json::from_value(json!({
            "Id": "u", "Name": "dev",
            "Configuration": { "SubtitleLanguagePreference": preference },
        }))
        .unwrap()
    }

    fn subtitle(id: &str, exact: bool, json: serde_json::Value) -> RemoteSubtitleInfo {
        let mut value = json;
        value["Id"] = json!(id);
        value["IsHashMatch"] = json!(exact);
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_search_starts_in_the_users_language_or_the_interfaces() {
        assert_eq!(initial_language(&user(Some("fra")), Language::English), "fra");
        assert_eq!(initial_language(&user(Some("")), Language::PortuguesePortugal), "por");
        assert_eq!(initial_language(&user(None), Language::Spanish), "spa");
        assert_eq!(initial_language(&user(None), Language::English), "eng");
    }

    #[test]
    fn the_servers_cultures_are_sorted_by_name_and_deduplicated() {
        let culture = |code: Option<&str>, name: &str| -> Culture {
            serde_json::from_value(json!({
                "ThreeLetterISOLanguageName": code,
                "DisplayName": name,
            }))
            .unwrap()
        };
        let list = language_list(vec![
            culture(Some("spa"), "Spanish"),
            culture(None, "No code"),
            culture(Some("eng"), "English"),
            culture(Some("spa"), "Spanish (duplicate)"),
            culture(Some("por"), "Portuguese"),
        ]);
        assert_eq!(
            list,
            vec![
                ("eng".into(), "English".into()),
                ("por".into(), "Portuguese".into()),
                ("spa".into(), "Spanish".into()),
            ]
        );
    }

    #[test]
    fn results_put_exact_matches_first_and_read_their_details() {
        let found = vec![
            subtitle(
                "a",
                false,
                json!({ "Name": "Film.720p", "ProviderName": "Open Subtitles", "Format": "SRT", "DownloadCount": 40 }),
            ),
            subtitle(
                "b",
                true,
                json!({ "Name": "Film.1080p", "ProviderName": "Open Subtitles", "Format": "ass", "DownloadCount": 1200 }),
            ),
            subtitle("c", false, json!({ "Name": "Film.rating", "CommunityRating": 7.5 })),
            subtitle("d", false, json!({ "Name": "Bare" })),
        ];
        let results = search_results(found);
        assert_eq!(
            results.iter().map(|result| result.id.as_str()).collect::<Vec<_>>(),
            ["b", "a", "c", "d"]
        );
        assert!(results[0].exact);
        assert_eq!(
            results[0].detail,
            "Exact match · Open Subtitles · ASS · 1,200 downloads"
        );
        assert_eq!(
            results[0].label,
            "Film.1080p, Exact match · Open Subtitles · ASS · 1,200 downloads"
        );
        assert_eq!(results[1].detail, "Open Subtitles · SRT · 40 downloads");
        assert_eq!(results[2].detail, "Rated 7.5");
        assert_eq!(results[3].detail, "");
        assert_eq!(results[3].label, "Bare");
    }

    #[test]
    fn a_bare_provider_result_has_no_detail() {
        let bare = serde_json::from_value(json!({ "Id": "x", "Name": "Bare" })).unwrap();
        assert_eq!(detail(&bare), "");
    }

    fn option(path: Option<&str>, name: Option<&str>, supported: Option<bool>, synced: Option<bool>) -> SubtitleOption {
        serde_json::from_value(json!({
            "Path": path,
            "DisplayName": name,
            "Format": "srt",
            "Supported": supported,
            "Synced": synced,
        }))
        .unwrap()
    }

    #[test]
    fn the_sync_list_marks_unsupported_tracks_and_picks_an_eligible_one() {
        let options = vec![
            option(None, Some("Missing path"), None, None),
            option(Some("/a.srt"), Some("First"), Some(false), None),
            option(Some("/b.ass"), Some("a/b"), None, None),
            option(Some("/c.srt"), Some("Synced"), Some(true), Some(true)),
        ];
        let list = sync_list(options, None);
        assert!(!list.unavailable);
        assert_eq!(
            list.tracks,
            vec![
                SyncTrack {
                    id: String::new(),
                    name: "Missing path".into(),
                    detail: Some("Unsupported".into()),
                    enabled: false,
                },
                SyncTrack {
                    id: "/a.srt".into(),
                    name: "First".into(),
                    detail: Some("Unsupported".into()),
                    enabled: false,
                },
                SyncTrack {
                    id: "/b.ass".into(),
                    name: "Subtitle 3".into(),
                    detail: Some("SRT".into()),
                    enabled: true,
                },
                SyncTrack {
                    id: "/c.srt".into(),
                    name: "Synced".into(),
                    detail: Some("Subtitle is already in sync".into()),
                    enabled: true,
                },
            ]
        );
        assert_eq!(list.selected, Some(2));
        // A preferred track wins when it's still offered; one gone falls back to the first.
        let preferred = sync_list(
            vec![
                option(Some("/a.srt"), Some("A"), None, None),
                option(Some("/b.srt"), Some("B"), None, None),
            ],
            Some("/b.srt"),
        );
        assert_eq!(preferred.selected, Some(1));
        let gone = sync_list(vec![option(Some("/a.srt"), Some("A"), None, None)], Some("/gone.srt"));
        assert_eq!(gone.selected, Some(0));
    }

    #[test]
    fn finished_syncs_have_their_words_or_close_the_dialog() {
        assert_eq!(sync_message(&SyncFinished::Unchanged), None);
        let synced = SyncFinished::Synced {
            sources: Vec::new(),
            output_path: "/c.srt".into(),
        };
        assert_eq!(sync_message(&synced), None);
        assert_eq!(
            sync_message(&SyncFinished::Review).as_deref(),
            Some(
                "LAPSE wrote a candidate file but couldn't confirm its timing. Review it in the LAPSE dashboard before using it."
            )
        );
        assert!(
            sync_message(&SyncFinished::MissingTrack)
                .unwrap()
                .contains("hasn't listed the corrected track")
        );
    }
}
