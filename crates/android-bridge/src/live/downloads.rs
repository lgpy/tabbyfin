//! Downloads, as the shell shows and changes them: the page's rows, the sheet's choices, the
//! item's control, and the session opened from downloads when the server can't be reached.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField};
use tabbyfin_core::config::Config;
use tabbyfin_core::downloads as store;
use tabbyfin_core::item_menu;
use tabbyfin_core::session::Session;
use tabbyfin_engine::downloads::{self, DownloadState, Offer};
use tabbyfin_engine::services::Services;
use tabbyfin_engine::wake::Wake;
use tabbyfin_i18n::tr;

use super::cards::{Card, CardKind};
use super::{LiveSession, Message, SessionListener};
use crate::dto::{SavedAccount, SessionInfo};
use crate::error::BridgeError;

/// How often mere progress of a running download is told; anything else at once.
const PROGRESS_NOTIFY_EVERY: Duration = Duration::from_millis(500);

const DOWNLOAD_FIELDS: &[ItemField] = &[ItemField::CanDownload, ItemField::MediaSources];

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadPhase {
    Queued,
    Paused,
    Downloading,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadOffer {
    Download,
    Cancel,
    Remove,
    Retry,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadRow {
    pub id: String,
    pub card: Card,
    /// The title as a row says it: an episode carries its series and number.
    pub title: String,
    /// The poster saved with the download, which needs no server, unless spoilers hide it.
    pub poster_path: Option<String>,
    /// The server's picture while the download is on its way.
    pub picture: Option<String>,
    /// For an episode, its show and season, so a run of one show's rows can share a heading.
    pub group: Option<String>,
    /// An episode's name without its show's, for under the heading its group has.
    pub episode: Option<String>,
    /// The quality and size ("1080p · 3.1 GB"), whichever are known.
    pub detail: String,
    /// Where it stands in the row's words.
    pub status: String,
    /// Why it failed, when it did.
    pub message: Option<String>,
    pub phase: DownloadPhase,
    /// A running download's progress, 0 to 1; none for any other state.
    pub fraction: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Downloads {
    /// False for a session opened from downloads while the server can't be reached.
    pub online: bool,
    pub entries: Vec<DownloadRow>,
    /// "4 items · 9.6 GB on this device · 212 GB free"; empty when there are no downloads.
    pub summary: String,
    pub taken_bytes: u64,
    pub free_bytes: Option<u64>,
    pub space_fraction: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadVersion {
    pub id: String,
    pub name: String,
    /// Quality, runtime and size, whichever are known.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadEpisode {
    pub id: String,
    pub title: String,
    /// "S1:E2", or empty when the server gives no numbering.
    pub label: String,
    pub can_download: bool,
    pub phase: Option<DownloadPhase>,
    pub status: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadSeason {
    /// Empty for a single season's own page; a show groups its episodes by season.
    pub title: String,
    pub episodes: Vec<DownloadEpisode>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadOptions {
    pub item_id: String,
    pub kind: CardKind,
    pub can_download: bool,
    pub offer: Option<DownloadOffer>,
    pub phase: Option<DownloadPhase>,
    pub detail: String,
    pub status: String,
    pub message: Option<String>,
    /// "3 episodes downloaded. Download the rest", when some of a show's are here.
    pub note: String,
    pub versions: Vec<DownloadVersion>,
    pub seasons: Vec<DownloadSeason>,
    pub children_done: u32,
    pub children_pending: u32,
    pub children_failed: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DownloadInfo {
    pub offer: Option<DownloadOffer>,
    pub phase: Option<DownloadPhase>,
    pub can_download: bool,
    /// The item's short download state ("Download", "Downloading", "Downloaded").
    pub label: String,
    /// The longer state, with progress or failure.
    pub detail: String,
    /// Drawn as a toggle that's on once the file is here; None while it's on its way.
    pub on: Option<bool>,
    pub fraction: Option<f32>,
    pub children_done: u32,
    pub children_pending: u32,
    pub children_failed: u32,
}

fn phase(state: &DownloadState) -> DownloadPhase {
    match state {
        DownloadState::Queued => DownloadPhase::Queued,
        DownloadState::Paused => DownloadPhase::Paused,
        DownloadState::Downloading { .. } => DownloadPhase::Downloading,
        DownloadState::Done { .. } => DownloadPhase::Done,
        DownloadState::Failed(_) => DownloadPhase::Failed,
    }
}

impl From<Offer> for DownloadOffer {
    fn from(offer: Offer) -> Self {
        match offer {
            Offer::Download => Self::Download,
            Offer::Cancel => Self::Cancel,
            Offer::Remove => Self::Remove,
            Offer::Retry => Self::Retry,
        }
    }
}

/// When the page first saw each running transfer, to measure its pace from.
type Seen = (Instant, u64);
static SEEN: LazyLock<Mutex<HashMap<String, Seen>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn left_for(item_id: &str, state: &DownloadState) -> Option<Duration> {
    let DownloadState::Downloading { done, total } = state else {
        return None;
    };
    let total = total.filter(|&total| total > 0)?;
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let (since, first) = *seen.entry(item_id.to_owned()).or_insert((Instant::now(), *done));
    downloads::time_left(*done, total, since.elapsed(), first)
}

fn prune_seen(entries: &[(BaseItemDto, DownloadState)]) {
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    seen.retain(|id, _| {
        entries
            .iter()
            .any(|(item, state)| item.id == *id && matches!(state, DownloadState::Downloading { .. }))
    });
}

fn hide_spoilers() -> bool {
    Config::load().hide_spoilers.unwrap_or(false)
}

fn build_row(
    services: &Services,
    item: &BaseItemDto,
    state: &DownloadState,
    wifi: bool,
    spoilers: bool,
) -> DownloadRow {
    let client = &services.session.client;
    let card = Card::of(client, item);
    let picture = if item.kind == BaseItemKind::Episode {
        card.landscape.clone().or_else(|| card.poster.clone())
    } else {
        card.poster.clone()
    };
    let group = if item.kind == BaseItemKind::Episode {
        let series = item.series_name.as_deref().filter(|name| !name.is_empty());
        let season = item.season_name.as_deref().filter(|name| !name.is_empty());
        match (series, season) {
            (Some(series), Some(season)) => Some(format!("{series} · {season}")),
            (Some(series), None) => Some(series.to_owned()),
            (None, Some(season)) => Some(season.to_owned()),
            (None, None) => None,
        }
    } else {
        None
    };
    let poster_path = services
        .downloads
        .primary_image_path(&item.id)
        .filter(|_| !(spoilers && item_menu::is_spoiler(item)))
        .map(|path| path.to_string_lossy().into_owned());
    let left = left_for(&item.id, state);
    DownloadRow {
        id: item.id.clone(),
        card,
        title: tabbyfin_engine::playback::title(item),
        poster_path,
        picture,
        episode: (item.kind == BaseItemKind::Episode).then(|| tabbyfin_engine::item_page::episode_title(item)),
        group,
        detail: downloads::quality_and_size(item, Some(state)),
        status: downloads::row_status(state, wifi, left),
        message: match state {
            DownloadState::Failed(message) => Some(message.clone()),
            _ => None,
        },
        phase: phase(state),
        fraction: downloads::progress_fraction(state),
    }
}

fn build_downloads(services: &Services) -> Downloads {
    let entries: Vec<(BaseItemDto, DownloadState)> = services
        .downloads
        .entries()
        .map(|(item, state)| (item.clone(), state.clone()))
        .collect();
    prune_seen(&entries);
    let wifi = services.downloads.waiting_for_wifi();
    let free = services.downloads.free_space();
    // One that stopped keeps what came, to carry on from.
    let stopped: u64 = entries
        .iter()
        .filter(|(_, state)| {
            matches!(
                state,
                DownloadState::Queued | DownloadState::Paused | DownloadState::Failed(_)
            )
        })
        .map(|(item, _)| services.downloads.partial_size(&item.id))
        .sum();
    let taken = downloads::taken(entries.iter().map(|(_, state)| state)) + stopped;
    let summary = if entries.is_empty() {
        String::new()
    } else {
        downloads::space_summary(entries.len(), taken, free)
    };
    let spoilers = hide_spoilers();
    let rows = entries
        .iter()
        .map(|(item, state)| build_row(services, item, state, wifi, spoilers))
        .collect();
    Downloads {
        online: services.online,
        entries: rows,
        summary,
        taken_bytes: taken,
        free_bytes: free,
        space_fraction: downloads::space_fraction(taken, free),
    }
}

fn build_sheet(services: &Services, item: BaseItemDto, episodes: Vec<BaseItemDto>) -> DownloadOptions {
    let client = &services.session.client;
    let card = Card::of(client, &item);
    let kind = card.kind;
    let wifi = services.downloads.waiting_for_wifi();
    let state = services.downloads.state(&item.id);
    let detail = downloads::quality_and_size(&item, state.as_ref());
    let status = state
        .as_ref()
        .map(|state| downloads::row_status(state, wifi, left_for(&item.id, state)))
        .unwrap_or_default();
    let message = match &state {
        Some(DownloadState::Failed(message)) => Some(message.clone()),
        _ => None,
    };
    let is_show = matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season);
    let progress = services.downloads.children_progress(&item);
    let (children_done, children_pending, children_failed) = progress
        .map(|progress| (progress.done as u32, progress.pending as u32, progress.failed as u32))
        .unwrap_or((0, 0, 0));

    let mut versions = Vec::new();
    if !is_show {
        for (index, source) in item.media_sources.iter().enumerate() {
            versions.push(DownloadVersion {
                id: source.id.clone(),
                name: downloads::source_label(source, index),
                detail: downloads::source_detail(source),
            });
        }
    }

    let mut grouped: Vec<(Option<String>, DownloadSeason)> = Vec::new();
    if is_show {
        for episode in &episodes {
            let key = if item.kind == BaseItemKind::Series {
                episode.season_id.clone()
            } else {
                None
            };
            let title = if item.kind == BaseItemKind::Series {
                episode
                    .season_name
                    .clone()
                    .or_else(|| episode.season_id.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let index = match grouped.iter().position(|(seen, _)| *seen == key) {
                Some(index) => index,
                None => {
                    grouped.push((
                        key,
                        DownloadSeason {
                            title,
                            episodes: Vec::new(),
                        },
                    ));
                    grouped.len() - 1
                }
            };
            let state = services.downloads.state(&episode.id);
            let status = state
                .as_ref()
                .map(|state| downloads::row_status(state, wifi, left_for(&episode.id, state)))
                .unwrap_or_default();
            let message = match &state {
                Some(DownloadState::Failed(message)) => Some(message.clone()),
                _ => None,
            };
            grouped[index].1.episodes.push(DownloadEpisode {
                id: episode.id.clone(),
                title: episode.name.clone(),
                label: tabbyfin_i18n::item_text::episode_label(episode),
                can_download: episode.can_download,
                phase: state.as_ref().map(phase),
                status,
                message,
            });
        }
    }
    let seasons = grouped.into_iter().map(|(_, season)| season).collect::<Vec<_>>();

    let can_download = if is_show {
        episodes.iter().any(|episode| episode.can_download) || children_done > 0
    } else {
        item.can_download
    };
    let offer = if is_show {
        if children_done > 0 && children_pending == 0 && children_failed == 0 {
            Some(DownloadOffer::Remove)
        } else if can_download {
            Some(DownloadOffer::Download)
        } else {
            None
        }
    } else {
        services.downloads.offer(&item).map(DownloadOffer::from)
    };
    let note = match progress {
        Some(progress) if progress.done > 0 && (progress.pending > 0 || progress.failed > 0) => {
            tr!("item-downloaded-rest", count = progress.done)
        }
        _ => String::new(),
    };
    DownloadOptions {
        item_id: item.id.clone(),
        kind,
        can_download,
        offer,
        phase: state.as_ref().map(phase),
        detail,
        status,
        message,
        note,
        versions,
        seasons,
        children_done,
        children_pending,
        children_failed,
    }
}

fn build_info(services: &Services, item: BaseItemDto) -> DownloadInfo {
    let badge = services.downloads.badge(&item);
    let state = services.downloads.state(&item.id);
    let offer = services.downloads.offer(&item);
    let can_download = offer.is_some();
    let children = services.downloads.children_progress(&item);
    DownloadInfo {
        offer: offer.map(DownloadOffer::from),
        phase: state.as_ref().map(phase),
        can_download,
        label: badge.label,
        detail: badge.detail,
        on: badge.on,
        fraction: badge.fraction,
        children_done: children.map_or(0, |children| children.done as u32),
        children_pending: children.map_or(0, |children| children.pending as u32),
        children_failed: children.map_or(0, |children| children.failed as u32),
    }
}

fn offline_session(account: &SavedAccount) -> Option<Session> {
    let key = tabbyfin_core::config::account_key(&account.server_id, &account.user_id);
    if !store::has_downloads(&key) {
        return None;
    }
    let saved = store::saved_session(&key)?;
    let info = tabbyfin_engine::session::client_info(&crate::device_id());
    let client = jellyfin::Client::new(&account.url, info).ok()?;
    Some(Session::from_saved_session(client, saved))
}

fn info(session: &Session) -> SessionInfo {
    SessionInfo {
        request_id: 0,
        session_handle: 0,
        user_id: session.user.id.clone(),
        username: session.user.name.clone(),
        server_id: session.server.id.clone().unwrap_or_default(),
        server_name: session.server.server_name.clone(),
        url: session.client.base_url().to_string(),
        account_key: session.account_key(),
    }
}

fn open_offline(session: Session, listener: Arc<dyn SessionListener>) -> Arc<LiveSession> {
    let (jobs, queue) = std::sync::mpsc::channel();
    let client = session.client.clone();
    let account = session.account_key();
    let waker = jobs.clone();
    let wake = Wake::from_waker(move || {
        let _ = waker.send(Message::Wake);
    });
    std::thread::Builder::new()
        .name("tabbyfin-session".into())
        .spawn(move || super::run(Services::offline(session, &wake), &queue, &*listener))
        .expect("a thread for the session");
    Arc::new(LiveSession {
        jobs,
        client,
        account,
        items: Arc::default(),
    })
}

#[uniffi::export]
impl LiveSession {
    /// What's downloaded and on its way, in the queue's order.
    pub async fn downloads(&self) -> Result<Downloads, BridgeError> {
        let (page, items) = self
            .see(|services| {
                let items: Vec<BaseItemDto> = services.downloads.entries().map(|(item, _)| item.clone()).collect();
                (build_downloads(services), items)
            })
            .await?;
        // Playing one looks it up, and there's no server to ask then.
        if !page.online {
            self.keep(&items);
        }
        Ok(page)
    }

    /// What the item page's Download control says for `item_id`.
    pub async fn download_info(&self, item_id: String) -> Result<DownloadInfo, BridgeError> {
        let item = self.item(&item_id).await?;
        self.see(move |services| build_info(services, item)).await
    }

    /// The DownloadSheet's choices for `item_id`: its versions, or a show's or season's
    /// episodes, and where its download stands.
    pub async fn download_sheet(&self, item_id: String) -> Result<DownloadOptions, BridgeError> {
        let client = self.client.clone();
        let id = item_id.clone();
        let item = self.ask(async move { client.item(&id, DOWNLOAD_FIELDS).await }).await?;
        let episodes = if matches!(item.kind, BaseItemKind::Series | BaseItemKind::Season) {
            let client = self.client.clone();
            let item = item.clone();
            self.ask(async move { tabbyfin_engine::item_menu::episodes_of(&client, &item).await })
                .await?
        } else {
            Vec::new()
        };
        self.keep(std::iter::once(&item).chain(episodes.iter()));
        self.see(move |services| build_sheet(services, item, episodes)).await
    }

    /// Queues `item_id` for download, with the chosen version when one was picked.
    pub async fn download(&self, item_id: String, media_source_id: Option<String>) -> Result<(), BridgeError> {
        let client = self.client.clone();
        let id = item_id;
        let item = self.ask(async move { client.item(&id, DOWNLOAD_FIELDS).await }).await?;
        self.keep(std::iter::once(&item));
        self.act(move |services| services.download_source(Offer::Download, &item, media_source_id));
        Ok(())
    }

    pub fn pause_download(&self, item_id: String) {
        self.act(move |services| services.downloads.pause_item(&item_id));
    }

    pub fn resume_download(&self, item_id: String) {
        self.act(move |services| services.downloads.resume_item(&item_id));
    }

    pub fn cancel_download(&self, item_id: String) {
        self.act(move |services| services.downloads.cancel(&item_id));
    }

    pub fn retry_download(&self, item_id: String) {
        self.act(move |services| services.downloads.retry(&item_id));
    }

    /// Removes a download, or every episode of a show or season when given its id.
    pub fn remove_download(&self, item_id: String) {
        self.act(move |services| {
            services.downloads.remove_group(&item_id);
        });
    }
}

/// The account of an offline session that can be opened: only when it has downloads to show and
/// a saved session from its last online launch. None otherwise.
#[uniffi::export]
pub fn offline_session_info(account: SavedAccount) -> Option<SessionInfo> {
    offline_session(&account).map(|session| info(&session))
}

/// Opens a session for `account` without the server: its downloads play from disk and its
/// queue waits for the next online sign-in. None when there is nothing to open.
#[uniffi::export]
pub fn open_offline_session(account: SavedAccount, listener: Arc<dyn SessionListener>) -> Option<Arc<LiveSession>> {
    offline_session(&account).map(|session| open_offline(session, listener))
}

/// Whether two lists of downloads differ only in running transfers' progress.
fn progress_only(old: &[(String, DownloadState)], new: &[(String, DownloadState)]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|((old_id, old_state), (new_id, new_state))| {
            old_id == new_id
                && (old_state == new_state
                    || matches!(
                        (old_state, new_state),
                        (DownloadState::Downloading { .. }, DownloadState::Downloading { .. })
                    ))
        })
}

/// What the shell has heard of the downloads.
#[derive(Default)]
pub(super) struct Heard {
    seen: Vec<(String, DownloadState)>,
    waiting_wifi: bool,
    primed: bool,
    last_progress: Option<Instant>,
}

impl Heard {
    /// Whether something about them changed since this was last asked. Mere progress of a
    /// running download is told at most twice a second.
    pub(super) fn changed(&mut self, services: &Services) -> bool {
        let entries: Vec<(String, DownloadState)> = services
            .downloads
            .entries()
            .map(|(item, state)| (item.id.clone(), state.clone()))
            .collect();
        let wifi = services.downloads.waiting_for_wifi();
        if !self.primed {
            self.primed = true;
            self.seen = entries;
            self.waiting_wifi = wifi;
            self.last_progress = Some(Instant::now());
            return false;
        }
        let structural = self.waiting_wifi != wifi || !progress_only(&self.seen, &entries);
        if structural {
            self.seen = entries;
            self.waiting_wifi = wifi;
            self.last_progress = Some(Instant::now());
            return true;
        }
        if self.seen == entries {
            return false;
        }
        let now = Instant::now();
        if self
            .last_progress
            .is_some_and(|at| now.duration_since(at) < PROGRESS_NOTIFY_EVERY)
        {
            return false;
        }
        self.seen = entries;
        self.last_progress = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use serde_json::json;
    use tabbyfin_core::downloads::{ITEM_FILE, LocalItem, item_dir, save_session, write_json};
    use tabbyfin_core::session::SavedSession;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::super::{PlayerState, SessionEvent, Subtitles};
    use super::*;

    struct HeardEvents(Mutex<mpsc::Sender<SessionEvent>>);

    impl SessionListener for HeardEvents {
        fn on_player(&self, _: Option<PlayerState>) {}
        fn on_subtitles(&self, _: Subtitles) {}
        fn on_event(&self, event: SessionEvent) {
            let _ = self.0.lock().unwrap().send(event);
        }
    }

    fn film(id: &str) -> BaseItemDto {
        serde_json::from_value(json!({
            "Id": id, "Name": "A Film", "Type": "Movie", "ProductionYear": 2001,
            "CanDownload": true,
            "ImageTags": {"Primary": "tag"},
            "MediaSources": [{
                "Id": "source", "Name": "1080p", "Size": 2_000_000_000_i64,
                "MediaStreams": [{"Index": 0, "Type": "Video", "Height": 1080}],
            }],
        }))
        .expect("a film")
    }

    fn episode(id: &str, series: &str, season: &str) -> BaseItemDto {
        serde_json::from_value(json!({
            "Id": id, "Name": id, "Type": "Episode", "CanDownload": true,
            "SeriesId": series, "SeriesName": "Show", "SeasonId": season, "SeasonName": "Season 1",
        }))
        .expect("an episode")
    }

    fn open(server: &FixtureServer) -> Arc<LiveSession> {
        let (heard, _events) = mpsc::channel();
        LiveSession::open(session(server), Arc::new(HeardEvents(Mutex::new(heard))))
    }

    #[test]
    fn downloads_are_rows_with_finished_words() {
        let _config = ConfigDir::new("bridge-downloads-rows");
        let server = FixtureServer::start();
        let live = open(&server);
        let seed = Arc::clone(&live);
        block_on(async move {
            seed.see(|services| {
                services.downloads.seed(
                    film("one"),
                    DownloadState::Downloading {
                        done: 500_000_000,
                        total: Some(2_000_000_000),
                    },
                );
                services
                    .downloads
                    .seed(film("two"), DownloadState::Done { size: 2_000_000_000 });
                services
                    .downloads
                    .seed(film("three"), DownloadState::Failed("no space".into()));
            })
            .await
            .unwrap()
        });
        let call = Arc::clone(&live);
        let page = block_on(async move { call.downloads().await }).unwrap();
        assert!(page.online);
        assert_eq!(page.entries.len(), 3);
        assert_eq!(page.entries[0].title, "A Film");
        assert_eq!(page.entries[0].detail, "1080p · 2.0 GB");
        assert_eq!(page.entries[0].phase, DownloadPhase::Downloading);
        assert_eq!(page.entries[0].fraction, Some(0.25));
        assert!(page.entries[0].status.starts_with("25%"), "{}", page.entries[0].status);
        assert_eq!(page.entries[1].phase, DownloadPhase::Done);
        assert_eq!(page.entries[1].status, "On this device");
        assert_eq!(page.entries[2].phase, DownloadPhase::Failed);
        assert_eq!(page.entries[2].status, "Couldn't finish");
        assert_eq!(page.entries[2].message.as_deref(), Some("no space"));
        assert!(page.summary.starts_with("3 items · "), "{}", page.summary);
        assert_eq!(page.taken_bytes, 2_500_000_000);
        assert!(page.free_bytes.is_some());
        assert!(page.space_fraction.is_some());
        live.end();
    }

    #[test]
    fn a_show_sheet_groups_its_episodes_and_offers_removal_when_done() {
        let _config = ConfigDir::new("bridge-downloads-sheet");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/show",
            &json!({"Id": "show", "Name": "Show", "Type": "Series"}),
        );
        server.json_value(
            "GET",
            "/Shows/show/Episodes",
            &json!({"Items": [
                {"Id": "e1", "Name": "First", "Type": "Episode", "SeriesId": "show",
                 "SeriesName": "Show", "SeasonId": "s1", "SeasonName": "Season 1",
                 "ParentIndexNumber": 1, "IndexNumber": 1, "CanDownload": true},
                {"Id": "e2", "Name": "Second", "Type": "Episode", "SeriesId": "show",
                 "SeriesName": "Show", "SeasonId": "s1", "SeasonName": "Season 1",
                 "ParentIndexNumber": 1, "IndexNumber": 2, "CanDownload": true}
            ], "TotalRecordCount": 2}),
        );
        let live = open(&server);
        let seed = Arc::clone(&live);
        block_on(async move {
            seed.see(|services| {
                services
                    .downloads
                    .seed(episode("e1", "show", "s1"), DownloadState::Done { size: 10 });
                services
                    .downloads
                    .seed(episode("e2", "show", "s1"), DownloadState::Done { size: 10 });
            })
            .await
            .unwrap()
        });
        let call = Arc::clone(&live);
        let options = block_on(async move { call.download_sheet("show".into()).await }).unwrap();
        assert_eq!(options.kind, CardKind::Series);
        assert_eq!(options.seasons.len(), 1);
        assert_eq!(options.seasons[0].title, "Season 1");
        assert_eq!(options.seasons[0].episodes.len(), 2);
        assert_eq!(options.seasons[0].episodes[0].label, "S1:E1");
        assert_eq!(options.offer, Some(DownloadOffer::Remove));
        assert_eq!(options.children_done, 2);
        assert_eq!(options.phase, None);
        live.end();
    }

    #[test]
    fn a_film_sheet_offers_its_versions_then_removal_once_done() {
        let _config = ConfigDir::new("bridge-downloads-film-sheet");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/film",
            &json!({
                "Id": "film", "Name": "Film", "Type": "Movie", "CanDownload": true,
                "MediaSources": [
                    {"Id": "a", "Name": "1080p", "Size": 1_000_000_000_i64,
                     "MediaStreams": [{"Index": 0, "Type": "Video", "Height": 1080}]},
                    {"Id": "b", "Size": 500_000_000_i64,
                     "MediaStreams": [{"Index": 0, "Type": "Video", "Height": 720}]}
                ],
            }),
        );
        let live = open(&server);
        let call = Arc::clone(&live);
        let options = block_on(async move { call.download_sheet("film".into()).await }).unwrap();
        assert_eq!(options.versions.len(), 2);
        assert_eq!(options.versions[0].name, "1080p");
        assert_eq!(options.versions[0].detail, "1080p · 1.0 GB");
        assert_eq!(options.versions[1].name, "Version 2");
        assert_eq!(options.versions[1].detail, "720p · 500.0 MB");
        assert_eq!(options.offer, Some(DownloadOffer::Download));
        live.end();

        let live = open(&server);
        let seed = Arc::clone(&live);
        block_on(async move {
            seed.see(|services| {
                services.downloads.seed(film("film"), DownloadState::Done { size: 10 });
            })
            .await
            .unwrap()
        });
        let call = Arc::clone(&live);
        let options = block_on(async move { call.download_sheet("film".into()).await }).unwrap();
        assert_eq!(options.offer, Some(DownloadOffer::Remove));
        assert_eq!(options.phase, Some(DownloadPhase::Done));
        live.end();
    }

    #[test]
    fn progress_is_only_told_twice_a_second() {
        let at = |done| vec![("a".to_owned(), DownloadState::Downloading { done, total: Some(100) })];
        assert!(progress_only(&at(10), &at(20)));
        assert!(!progress_only(
            &at(10),
            &[("a".to_owned(), DownloadState::Done { size: 100 })]
        ));
        assert!(!progress_only(&at(10), &[]));
        assert!(!progress_only(
            &[(
                "a".to_owned(),
                DownloadState::Downloading {
                    done: 10,
                    total: Some(100)
                },
            )],
            &[(
                "b".to_owned(),
                DownloadState::Downloading {
                    done: 10,
                    total: Some(100)
                },
            )]
        ));
    }

    #[test]
    fn an_offline_session_opens_only_when_there_are_downloads() {
        let _config = ConfigDir::new("bridge-downloads-offline");
        let account = SavedAccount {
            url: "http://127.0.0.1:1/".into(),
            server_id: "server".into(),
            user_id: "user".into(),
            username: "User".into(),
            server_name: Some("Server".into()),
            account_key: tabbyfin_core::config::account_key("server", "user"),
        };
        assert!(offline_session_info(account.clone()).is_none());

        let key = tabbyfin_core::config::account_key(&account.server_id, &account.user_id);
        let saved: SavedSession = serde_json::from_value(json!({
            "user": {"Id": "user", "Name": "User"},
            "server": {"Id": "server", "Name": "Server", "Version": "12.2.0"},
        }))
        .expect("a saved session");
        save_session(&key, &saved);
        let local: LocalItem = serde_json::from_value(json!({
            "item": film("one"),
            "source": {"Id": "source", "Container": "mkv", "MediaStreams": []},
            "file": "media.mkv",
            "size": 5,
            "verified_size": 5,
        }))
        .expect("a local item");
        let dir = item_dir(&key, "one");
        std::fs::create_dir_all(&dir).unwrap();
        write_json(&dir.join(ITEM_FILE), &local).unwrap();
        std::fs::write(dir.join("media.mkv"), b"hello").unwrap();

        let info = offline_session_info(account.clone()).expect("the account opens offline");
        assert_eq!(info.account_key, "server/user");
        assert_eq!(info.username, "User");
        let (heard, _events) = mpsc::channel();
        let live =
            open_offline_session(account, Arc::new(HeardEvents(Mutex::new(heard)))).expect("a live offline session");
        let call = Arc::clone(&live);
        let page = block_on(async move { call.downloads().await }).unwrap();
        assert!(!page.online);
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].id, "one");
        assert_eq!(page.entries[0].phase, DownloadPhase::Done);
        live.end();
    }
}
