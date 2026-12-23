//! Search, Favorites and people.

use jellyfin::Client;
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};
use tabbyfin_core::avatar;
use tabbyfin_core::config::Config;
use tabbyfin_core::search as core_search;
use tabbyfin_engine::favorites as engine_favorites;
use tabbyfin_engine::person as engine_person;
use tabbyfin_engine::search as engine_search;

use super::LiveSession;
use super::cards::Card;
use crate::dto::CodedFailure;
use crate::error::BridgeError;

/// How wide a person's face is asked for, in pixels.
const PERSON_PX: u32 = 400;

/// The kinds of result a search has, in the order of the chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SearchKind {
    All,
    /// Films and shows together.
    Titles,
    Episodes,
    People,
}

impl From<SearchKind> for core_search::SearchKind {
    fn from(kind: SearchKind) -> Self {
        match kind {
            SearchKind::All => core_search::SearchKind::All,
            SearchKind::Titles => core_search::SearchKind::Titles,
            SearchKind::Episodes => core_search::SearchKind::Episodes,
            SearchKind::People => core_search::SearchKind::People,
        }
    }
}

impl From<core_search::SearchKind> for SearchKind {
    fn from(kind: core_search::SearchKind) -> Self {
        match kind {
            core_search::SearchKind::All => SearchKind::All,
            core_search::SearchKind::Titles => SearchKind::Titles,
            core_search::SearchKind::Episodes => SearchKind::Episodes,
            core_search::SearchKind::People => SearchKind::People,
        }
    }
}

/// One of the search's chips: what it says and how many results it has.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchKindCount {
    pub kind: SearchKind,
    pub label: String,
    pub count: u32,
}

/// Someone a search found.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchPerson {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    pub initials: String,
    /// Which pastel their initials sit on, without a picture.
    pub avatar: u32,
}

/// A group of a search's results: films and shows, episodes, or people.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchGroup {
    pub kind: SearchKind,
    pub title: String,
    /// Films, shows and episodes; empty for people.
    pub cards: Vec<Card>,
    /// People; empty for the other kinds.
    pub people: Vec<SearchPerson>,
}

/// What a search found: the chips' counts and the non-empty groups.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchResults {
    pub kinds: Vec<SearchKindCount>,
    /// Only the groups with something in them, in the page's order.
    pub shelves: Vec<SearchGroup>,
}

/// The kinds Favorites has a shelf for, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FavoritesKind {
    Films,
    Shows,
    Episodes,
}

impl From<FavoritesKind> for BaseItemKind {
    fn from(kind: FavoritesKind) -> Self {
        match kind {
            FavoritesKind::Films => BaseItemKind::Movie,
            FavoritesKind::Shows => BaseItemKind::Series,
            FavoritesKind::Episodes => BaseItemKind::Episode,
        }
    }
}

impl From<BaseItemKind> for FavoritesKind {
    fn from(kind: BaseItemKind) -> Self {
        match kind {
            BaseItemKind::Movie => FavoritesKind::Films,
            BaseItemKind::Series => FavoritesKind::Shows,
            _ => FavoritesKind::Episodes,
        }
    }
}

/// One kind's shelf of favorites: its first cards, and how many there are in all.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesShelf {
    pub kind: FavoritesKind,
    pub title: String,
    pub cards: Vec<Card>,
    pub total: u32,
}

/// The Favorites page: the summary under its title and a shelf per kind with favorites.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesData {
    pub summary: String,
    pub shelves: Vec<FavoritesShelf>,
}

/// One kind's favorites grid: what it is sorted and filtered by.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesQuery {
    pub kind: FavoritesKind,
    /// `name`, `added`, `released`, `rating`, `runtime` or `random`.
    pub sort: String,
    pub descending: bool,
    /// `all`, `unwatched`, `watched` or `in-progress`.
    pub progress: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesSort {
    pub key: String,
    pub label: String,
    /// The order the sort starts in when it's picked.
    pub descending: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesProgress {
    pub key: String,
    pub label: String,
}

/// A kind's favorites grid as it opens: its remembered view and the choices its controls offer.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesView {
    pub kind: FavoritesKind,
    pub title: String,
    pub query: FavoritesQuery,
    pub sorts: Vec<FavoritesSort>,
    pub progress_options: Vec<FavoritesProgress>,
}

/// One page of a kind's favorites grid.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FavoritesGrid {
    pub title: String,
    /// "12 items", for the heading.
    pub count: String,
    pub cards: Vec<Card>,
    pub total: u32,
}

/// A person's page: who they are and the first page of what they are in.
#[derive(Debug, Clone, uniffi::Record)]
pub struct PersonProfile {
    pub id: String,
    pub name: String,
    pub picture: Option<String>,
    pub initials: String,
    pub avatar: u32,
    /// "Actor · Born 17 August 1943 in New York, USA", as far as the item says.
    pub facts: String,
    pub biography: Option<String>,
    /// The film's picture that heads the page, when one of their works has a backdrop.
    pub band: Option<String>,
    pub works: Vec<Card>,
    pub works_total: u32,
    pub has_more: bool,
    /// Why the works couldn't load, when the person itself did.
    pub works_problem: Option<CodedFailure>,
}

/// The next page of a person's works.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PersonWorks {
    pub cards: Vec<Card>,
    pub total: u32,
}

/// What a search found, as records to draw.
pub(super) fn search_results(client: &Client, found: &core_search::Found) -> SearchResults {
    let kinds = core_search::SearchKind::ALL
        .into_iter()
        .map(|kind| SearchKindCount {
            kind: kind.into(),
            label: engine_search::kind_name(kind),
            count: found.count(kind) as u32,
        })
        .collect();
    let shelves = found
        .groups(core_search::SearchKind::All)
        .into_iter()
        .map(|kind| {
            let cards = if kind == core_search::SearchKind::People {
                Vec::new()
            } else {
                found
                    .cards_of(kind)
                    .into_iter()
                    .map(|item| Card::of(client, item))
                    .collect()
            };
            let people = if kind == core_search::SearchKind::People {
                found.people.iter().map(|item| search_person(client, item)).collect()
            } else {
                Vec::new()
            };
            SearchGroup {
                kind: kind.into(),
                title: engine_search::group_title(kind),
                cards,
                people,
            }
        })
        .collect();
    SearchResults { kinds, shelves }
}

fn search_person(client: &Client, item: &BaseItemDto) -> SearchPerson {
    let picture = item
        .image(ImageType::Primary)
        .map(|image| client.image_url(&image.fill_width(PERSON_PX).quality(90)).to_string());
    SearchPerson {
        id: item.id.clone(),
        name: item.name.clone(),
        picture,
        initials: avatar::initials(&item.name),
        avatar: avatar::colour_index(&item.name, avatar::PALETTE) as u32,
    }
}

/// Favorites as records to draw.
pub(super) fn favorites_data(client: &Client, favorites: &engine_favorites::Favorites) -> FavoritesData {
    FavoritesData {
        summary: favorites.summary(),
        shelves: favorites
            .shelves()
            .into_iter()
            .map(|(kind, of_kind)| FavoritesShelf {
                kind: kind.into(),
                title: engine_favorites::kind_title(kind),
                cards: Card::all(client, &of_kind.items),
                total: of_kind.total,
            })
            .collect(),
    }
}

/// A person as records to draw; the works' card's pictures include the film that heads it.
pub(super) fn person_profile(client: &Client, load: &engine_person::PersonLoad) -> PersonProfile {
    let person = &load.person;
    let picture = person
        .image(ImageType::Primary)
        .map(|image| client.image_url(&image.fill_width(PERSON_PX).quality(90)).to_string());
    let cards = Card::all(client, &load.works);
    let band = tabbyfin_core::person::film_with_a_picture(&load.works)
        .and_then(|film| cards.iter().find(|card| card.id == film.id))
        .and_then(|card| card.backdrop.clone());
    PersonProfile {
        id: person.id.clone(),
        name: person.name.clone(),
        picture,
        initials: avatar::initials(&person.name),
        avatar: avatar::colour_index(&person.name, avatar::PALETTE) as u32,
        facts: engine_person::facts_line(person),
        biography: person.overview.clone().filter(|text| !text.is_empty()),
        band,
        works: cards,
        works_total: load.works_total as u32,
        has_more: tabbyfin_core::person::has_more(load.works.len(), load.works_total),
        works_problem: load
            .failures
            .first()
            .map(|err| CodedFailure::from(tabbyfin_core::CoreError::from_jellyfin(err))),
    }
}

/// Which of the avatar pastels a person's initial sits on.
#[uniffi::export]
pub fn avatar_colour(name: String) -> u32 {
    avatar::colour_index(&name, avatar::PALETTE) as u32
}

#[uniffi::export]
impl LiveSession {
    /// The recent searches, newest first.
    pub async fn recent_searches(&self) -> Result<Vec<String>, BridgeError> {
        self.see(|_| Config::load().recent_searches).await
    }

    /// Keeps `term` first among the recent searches, and returns them.
    pub async fn remember_search(&self, term: String) -> Result<Vec<String>, BridgeError> {
        self.see(move |_| Config::update_store(|config| config.remember_search(&term)).recent_searches)
            .await
    }

    /// Forgets every recent search.
    pub async fn clear_recent_searches(&self) -> Result<Vec<String>, BridgeError> {
        self.see(|_| Config::update_store(|config| config.recent_searches.clear()).recent_searches)
            .await
    }

    /// *Recently added*, for the search page while the field is empty.
    pub async fn search_latest(&self) -> Result<Vec<Card>, BridgeError> {
        let client = self.client.clone();
        let items = self
            .ask(async move { Ok::<_, jellyfin::Error>(engine_search::latest(&client).await) })
            .await?;
        self.keep(&items);
        Ok(Card::all(&self.client, &items))
    }

    /// A kind's favorites grid as it opens: its remembered sort and filter, and the choices.
    pub async fn favorites_view(&self, kind: FavoritesKind) -> Result<FavoritesView, BridgeError> {
        self.see(move |_| {
            let kind: BaseItemKind = kind.into();
            let view = engine_favorites::view(kind);
            FavoritesView {
                kind: kind.into(),
                title: engine_favorites::kind_title(kind),
                query: FavoritesQuery {
                    kind: kind.into(),
                    sort: view.sort,
                    descending: view.descending,
                    progress: view.filter,
                },
                sorts: engine_favorites::sort_choices()
                    .into_iter()
                    .map(|(key, label, descending)| FavoritesSort {
                        key: key.to_owned(),
                        label,
                        descending,
                    })
                    .collect(),
                progress_options: engine_favorites::progress_choices()
                    .into_iter()
                    .map(|(key, label)| FavoritesProgress {
                        key: key.to_owned(),
                        label,
                    })
                    .collect(),
            }
        })
        .await
    }

    /// Remembers a kind's favorites grid sort and filter.
    pub async fn favorites_save_view(&self, query: FavoritesQuery) -> Result<(), BridgeError> {
        self.see(move |_| {
            let kind: BaseItemKind = query.kind.into();
            let view = engine_favorites::view_from(kind, &query.sort, query.descending, &query.progress);
            engine_favorites::save_view(kind, &view);
        })
        .await
    }

    /// One page of a kind's favorites grid, from `start`.
    pub async fn favorites_of(&self, query: FavoritesQuery, start: u32) -> Result<FavoritesGrid, BridgeError> {
        let kind: BaseItemKind = query.kind.into();
        let view = engine_favorites::view_from(kind, &query.sort, query.descending, &query.progress);
        let title = engine_favorites::kind_title(kind);
        let client = self.client.clone();
        let result = self
            .ask(async move { engine_favorites::page(&client, kind, &view, start).await })
            .await?;
        self.keep(&result.items);
        let total = result.total_record_count.max(result.items.len() as u32);
        Ok(FavoritesGrid {
            title,
            count: engine_favorites::count_text(total),
            cards: Card::all(&self.client, &result.items),
            total,
        })
    }

    /// The next page of a person's works, from `start`.
    pub async fn person_works(&self, id: String, start: u32) -> Result<PersonWorks, BridgeError> {
        let client = self.client.clone();
        let (items, total) = self
            .ask(async move { engine_person::works_page(client, id, start as usize).await })
            .await?;
        self.keep(&items);
        let cards = Card::all(&self.client, &items);
        let total = total.max(cards.len() as u32);
        Ok(PersonWorks { cards, total })
    }

    /// A search kind settled on *All* when the results have nothing of it.
    pub fn settle_search_kind(&self, chosen: SearchKind, kinds: Vec<SearchKindCount>) -> SearchKind {
        let chosen = chosen.into();
        let counts = kinds
            .into_iter()
            .map(|kind| (core_search::SearchKind::from(kind.kind), kind.count as usize))
            .collect::<Vec<_>>();
        let settled = core_search::settle(chosen, |kind| {
            counts
                .iter()
                .find(|(candidate, _)| *candidate == kind)
                .map_or(0, |(_, count)| *count)
        });
        settled.into()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::super::{LiveSession, SessionListener};
    use super::{FavoritesKind, FavoritesQuery, SearchKind};

    struct Listener;

    impl SessionListener for Listener {
        fn on_player(&self, _: Option<super::super::PlayerState>) {}

        fn on_subtitles(&self, _: super::super::Subtitles) {}

        fn on_event(&self, _: super::super::SessionEvent) {}
    }

    fn open(server: &FixtureServer) -> Arc<LiveSession> {
        LiveSession::open(session(server), Arc::new(Listener))
    }

    fn film(id: &str, name: &str) -> serde_json::Value {
        json!({
            "Id": id, "Name": name, "Type": "Movie", "ProductionYear": 2001,
            "ImageTags": {"Primary": "tag"}, "BackdropImageTags": ["backdrop"],
            "RunTimeTicks": 72_000_000_000_i64,
            "UserData": {"PlaybackPositionTicks": 36_000_000_000_i64, "PlayedPercentage": 50.0, "IsFavorite": true, "Played": false},
        })
    }

    #[test]
    fn a_search_groups_results_by_kind_and_counts_them() {
        let _config = ConfigDir::new("bridge-find-search-groups");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items",
            &json!({
                "Items": [
                    film("movie", "A Film"),
                    {"Id": "series", "Name": "A Show", "Type": "Series"},
                    {"Id": "episode", "Name": "Pilot", "Type": "Episode", "SeriesName": "A Show"},
                ],
                "TotalRecordCount": 3,
            }),
        );
        server.json_value(
            "GET",
            "/Persons",
            &json!({"Items": [{"Id": "person", "Name": "Ada Lovelace", "Type": "Person"}], "TotalRecordCount": 1}),
        );
        let live = open(&server);
        let searching = Arc::clone(&live);
        let found = block_on(async move { searching.search("film".into()).await }).unwrap();
        let counts = found
            .kinds
            .iter()
            .map(|kind| (kind.kind, kind.count))
            .collect::<Vec<_>>();
        assert_eq!(
            counts,
            [
                (SearchKind::All, 4),
                (SearchKind::Titles, 2),
                (SearchKind::Episodes, 1),
                (SearchKind::People, 1),
            ]
        );
        assert_eq!(found.kinds[0].label, "All");
        assert_eq!(
            found.shelves.iter().map(|group| group.kind).collect::<Vec<_>>(),
            [SearchKind::Titles, SearchKind::Episodes, SearchKind::People]
        );
        let titles = &found.shelves[0];
        assert_eq!(titles.title, "Films & shows");
        assert_eq!(titles.cards.len(), 2);
        assert_eq!(titles.cards[0].title, "A Film");
        assert_eq!(titles.cards[0].progress, Some(0.5));
        let poster = titles.cards[0].poster.as_deref().unwrap();
        assert!(poster.contains("/Items/movie/Images/Primary"), "{poster}");
        assert!(!poster.to_lowercase().contains("key"));
        let people = &found.shelves[2];
        assert_eq!(people.people.len(), 1);
        assert_eq!(people.people[0].name, "Ada Lovelace");
        assert_eq!(people.people[0].initials, "AL");
        assert!(people.people[0].avatar < 5);
        assert_eq!(
            live.settle_search_kind(SearchKind::People, found.kinds.clone()),
            SearchKind::People
        );
        let only_films: Vec<super::SearchKindCount> = found
            .kinds
            .iter()
            .map(|kind| super::SearchKindCount {
                count: if kind.kind == SearchKind::People { 0 } else { kind.count },
                ..kind.clone()
            })
            .collect();
        assert_eq!(live.settle_search_kind(SearchKind::People, only_films), SearchKind::All);
    }

    #[test]
    fn an_empty_search_asks_for_nothing() {
        let _config = ConfigDir::new("bridge-find-empty-search");
        let server = FixtureServer::start();
        let live = open(&server);
        let found = block_on(async move { live.search("  ".into()).await }).unwrap();
        assert!(found.shelves.is_empty());
        assert_eq!(found.kinds.len(), 4);
        assert!(found.kinds.iter().all(|kind| kind.count == 0));
        assert_eq!(server.requests("GET", "/Items"), 0);
        assert_eq!(server.requests("GET", "/Persons"), 0);
    }

    #[test]
    fn recent_searches_are_remembered_and_cleared() {
        let _config = ConfigDir::new("bridge-find-recent");
        let server = FixtureServer::start();
        let live = open(&server);
        let recent = block_on(async move {
            let first = live.remember_search("Dune".into()).await.unwrap();
            let second = live.remember_search("Arrival".into()).await.unwrap();
            let third = live.remember_search("dune".into()).await.unwrap();
            let read = live.recent_searches().await.unwrap();
            let cleared = live.clear_recent_searches().await.unwrap();
            (first, second, third, read, cleared)
        });
        let list = |items: &[&str]| items.iter().map(|text| (*text).to_owned()).collect::<Vec<_>>();
        assert_eq!(recent.0, list(&["Dune"]));
        assert_eq!(recent.1, list(&["Arrival", "Dune"]));
        assert_eq!(recent.2, list(&["dune", "Arrival"]));
        assert_eq!(recent.3, list(&["dune", "Arrival"]));
        assert!(recent.4.is_empty());
    }

    #[test]
    fn a_search_start_lists_recently_added() {
        let _config = ConfigDir::new("bridge-find-latest");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items",
            &json!({"Items": [film("movie", "New Film")], "TotalRecordCount": 1}),
        );
        let live = open(&server);
        let latest = block_on(async move { live.search_latest().await }).unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0].title, "New Film");
        assert!(latest[0].backdrop.is_some());
    }

    #[test]
    fn favorites_lists_a_shelf_per_kind_with_its_summary() {
        let _config = ConfigDir::new("bridge-find-favorites");
        let server = FixtureServer::start();
        server.json_value_for_query(
            "GET",
            "/Items",
            "includeItemTypes",
            "Movie",
            &json!({"Items": [film("movie1", "One"), film("movie2", "Two")], "TotalRecordCount": 2}),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "includeItemTypes",
            "Series",
            &json!({"Items": [{"Id": "show", "Name": "A Show", "Type": "Series"}], "TotalRecordCount": 1}),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "includeItemTypes",
            "Episode",
            &json!({"Items": [], "TotalRecordCount": 0}),
        );
        let live = open(&server);
        let favorites = block_on(async move { live.favorites().await }).unwrap();
        assert_eq!(favorites.summary, "2 films · 1 show");
        assert_eq!(favorites.shelves.len(), 2);
        assert_eq!(favorites.shelves[0].kind, FavoritesKind::Films);
        assert_eq!(favorites.shelves[0].title, "Films");
        assert_eq!(favorites.shelves[0].total, 2);
        assert_eq!(favorites.shelves[1].kind, FavoritesKind::Shows);
        assert_eq!(favorites.shelves[1].cards[0].title, "A Show");
        assert!(server.requests("GET", "/Items") >= 3);
    }

    #[test]
    fn a_kinds_favorites_grid_remembers_its_view_and_pages() {
        let _config = ConfigDir::new("bridge-find-favorites-grid");
        let server = FixtureServer::start();
        server.json_value_for_query(
            "GET",
            "/Items",
            "includeItemTypes",
            "Movie",
            &json!({"Items": [film("movie1", "One")], "TotalRecordCount": 1}),
        );
        let live = open(&server);
        let grid = block_on(async move {
            let view = live.favorites_view(FavoritesKind::Films).await.unwrap();
            assert_eq!(view.title, "Films");
            assert_eq!(view.query.sort, "name");
            assert!(!view.query.descending);
            assert_eq!(view.query.progress, "all");
            assert!(view.sorts.iter().any(|sort| sort.key == "rating"));
            assert!(view.progress_options.iter().any(|choice| choice.key == "watched"));
            let changed = FavoritesQuery {
                kind: FavoritesKind::Films,
                sort: "rating".into(),
                descending: true,
                progress: "watched".into(),
            };
            live.favorites_save_view(changed.clone()).await.unwrap();
            let remembered = live.favorites_view(FavoritesKind::Films).await.unwrap();
            assert_eq!(remembered.query, changed);
            live.favorites_of(changed, 0).await.unwrap()
        });
        assert_eq!(grid.title, "Films");
        assert_eq!(grid.count, "1 item");
        assert_eq!(grid.total, 1);
        assert_eq!(grid.cards.len(), 1);
        assert_eq!(grid.cards[0].id, "movie1");
    }

    #[test]
    fn a_person_has_their_dates_works_and_band() {
        let _config = ConfigDir::new("bridge-find-person");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/person",
            &json!({
                "Id": "person", "Name": "Ada Lovelace", "Type": "Person",
                "Overview": "A mathematician.",
                "PremiereDate": "1943-08-17T00:00:00Z",
                "ProductionLocations": ["New York, USA"],
                "ImageTags": {"Primary": "face"},
            }),
        );
        server.json_value(
            "GET",
            "/Items",
            &json!({
                "Items": [
                    film("movie", "A Film"),
                    {"Id": "show", "Name": "A Show", "Type": "Series"},
                ],
                "TotalRecordCount": 26,
            }),
        );
        let live = open(&server);
        let loading = Arc::clone(&live);
        let profile = block_on(async move { loading.person("person".into()).await }).unwrap();
        assert_eq!(profile.name, "Ada Lovelace");
        assert_eq!(profile.initials, "AL");
        assert!(
            profile
                .picture
                .as_deref()
                .is_some_and(|url| url.contains("/Items/person/Images/Primary"))
        );
        assert_eq!(profile.facts, "Actor · Born 17 August 1943 in New York, USA");
        assert_eq!(profile.biography.as_deref(), Some("A mathematician."));
        assert!(profile.band.is_some());
        assert_eq!(profile.works.len(), 2);
        assert_eq!(profile.works_total, 26);
        assert!(profile.has_more);
        assert!(profile.works_problem.is_none());
        let next = block_on(async move { live.person_works("person".into(), 24).await }).unwrap();
        assert_eq!(next.cards.len(), 2);
        assert_eq!(next.total, 26);
    }

    #[test]
    fn a_person_stays_up_when_only_the_works_fail() {
        let _config = ConfigDir::new("bridge-find-person-works-fail");
        let server = FixtureServer::start();
        server.json_value(
            "GET",
            "/Items/person",
            &json!({"Id": "person", "Name": "Ada", "Type": "Person", "Overview": "Bio"}),
        );
        server.status("GET", "/Items", 500);
        let live = open(&server);
        let profile = block_on(async move { live.person("person".into()).await }).unwrap();
        assert_eq!(profile.name, "Ada");
        assert!(profile.works.is_empty());
        assert_eq!(profile.works_total, 0);
        let problem = profile.works_problem.expect("the works' failure is told");
        assert_eq!(problem.message_id, "shell-error-status");
        assert_eq!(problem.args.get("status").map(String::as_str), Some("500"));
    }
}
