//! The pages' requests, as records to draw.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use jellyfin::models::{BaseItemDto, BaseItemKind, CollectionType, MediaSourceInfo};
use jellyfin::{Client, ItemsQuery};
use tabbyfin_core::config::{Config, LibraryView};
use tabbyfin_core::item_menu::Mark;
use tabbyfin_core::{hero, home, library as core_library, library_query};
use tabbyfin_engine::picks::{self, Mood, Picks};
use tabbyfin_engine::{
    favorites as engine_favorites, item_page, person as engine_person, search as engine_search, tracks,
};
use tabbyfin_i18n::tr;

use super::LiveSession;
use super::cards::{Card, Person};
use super::{find, item};
use crate::error::BridgeError;

/// A titled row of cards.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Shelf {
    pub title: String,
    pub cards: Vec<Card>,
    /// The library its title opens, if there's one.
    pub library: Option<LibraryInfo>,
    /// Shown as wide pictures rather than posters.
    pub landscape: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryInfo {
    pub id: String,
    pub name: String,
    /// It takes the genre, year and rating filters.
    pub filters: bool,
    /// It holds shows, rather than films or folders.
    pub shows: bool,
    pub picture: Option<String>,
}

impl LibraryInfo {
    fn of(client: &Client, view: &BaseItemDto) -> Self {
        Self {
            id: view.id.clone(),
            name: view.name.clone(),
            filters: library_query::folder(&view.id, view.collection_type).1.is_some(),
            shows: view.collection_type == Some(CollectionType::TvShows),
            picture: Card::of(client, view).landscape,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HomePage {
    pub hero: Vec<Card>,
    /// Only the rows with something in them.
    pub shelves: Vec<Shelf>,
    pub libraries: Vec<LibraryInfo>,
}

/// What a film can be asked to be, in *Pick for me*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PickMood {
    Any,
    Funny,
    Tense,
    Cosy,
    Strange,
    Cry,
}

impl PickMood {
    fn mood(self) -> Mood {
        match self {
            Self::Any => Mood::Any,
            Self::Funny => Mood::Funny,
            Self::Tense => Mood::Tense,
            Self::Cosy => Mood::Cosy,
            Self::Strange => Mood::Strange,
            Self::Cry => Mood::Cry,
        }
    }

    fn of(mood: Mood) -> Self {
        match mood {
            Mood::Any => Self::Any,
            Mood::Funny => Self::Funny,
            Mood::Tense => Self::Tense,
            Mood::Cosy => Self::Cosy,
            Mood::Strange => Self::Strange,
            Mood::Cry => Self::Cry,
        }
    }
}

/// A film *Pick for me* offers.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PickedFilm {
    pub card: Card,
    /// What about the user it was chosen by, in the interface's language.
    pub why: Option<String>,
}

/// The films not watched yet, ranked by what the user has watched. It stays as it is: Back finds
/// the same cards.
#[derive(uniffi::Object)]
pub struct FilmPicks {
    client: Client,
    picks: Picks,
}

#[uniffi::export]
impl FilmPicks {
    /// The moods there's a film for.
    pub fn moods(&self) -> Vec<PickMood> {
        self.picks.moods().into_iter().map(PickMood::of).collect()
    }

    /// How many films suit `mood` and are over within `room_ms`.
    pub fn count(&self, mood: PickMood, room_ms: u64) -> u32 {
        self.picks.count(mood.mood(), Duration::from_millis(room_ms)) as u32
    }

    /// Those films, the best for the user first.
    pub fn deal(&self, mood: PickMood, room_ms: u64) -> Vec<PickedFilm> {
        self.picks
            .deal(mood.mood(), Duration::from_millis(room_ms))
            .into_iter()
            .map(|pick| PickedFilm {
                card: Card::of(&self.client, pick.film),
                why: pick.why,
            })
            .collect()
    }
}

/// What a library or folder lists. The keys are the config's: see `sort_keys` and the like.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryQuery {
    pub id: String,
    /// `name`, `added`, `released`, `rating`, `runtime` or `random`.
    pub sort: String,
    pub descending: bool,
    /// `all`, `unwatched`, `watched` or `in-progress`.
    pub progress: String,
    pub genre: Option<String>,
    pub tag: Option<String>,
    pub rating: Option<String>,
    pub year: Option<String>,
    /// `4k`, `hd` or `sd`.
    pub resolution: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryPage {
    pub name: String,
    pub cards: Vec<Card>,
    /// How many there are in all, past this page.
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryFilters {
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub ratings: Vec<String>,
    /// The year menu's keys, newest first, with decades where there's more than one year.
    pub years: Vec<String>,
    /// Whether the resolution filter applies (film libraries).
    pub resolution: bool,
}

/// An audio or subtitle track, by the stream index the server knows it by; -1 is no subtitles.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Track {
    pub index: i32,
    /// Its language, or its name.
    pub label: String,
    /// The rest the server says of it, `Dolby Digital+ · 5.1`, for a quieter line.
    pub detail: Option<String>,
}

impl Track {
    pub(super) fn all(source: &MediaSourceInfo, choices: Vec<tracks::Choice>) -> Vec<Self> {
        let track = |choice: tracks::Choice| {
            let words = source
                .media_streams
                .iter()
                .find(|stream| stream.index == choice.value)
                .map(tracks::words);
            match words {
                Some((label, detail)) => Self {
                    index: choice.value,
                    label,
                    detail,
                },
                None => Self {
                    index: choice.value,
                    label: choice.label,
                    detail: None,
                },
            }
        };
        choices.into_iter().map(track).collect()
    }
}

/// A version of an item: a file to play.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
    /// The tracks it plays with until others are picked; -1 is no subtitles.
    pub default_audio: Option<i32>,
    pub default_subtitle: i32,
    /// What the main button says at its right on this version.
    pub note: item::Note,
    /// The meta line's parts before the star and genres on this version.
    pub meta_parts: Vec<String>,
    /// The More sheet's header line on this version: `1995 · 2h 50m`.
    pub sheet_detail: String,
    /// The version's size as words, for its Download row.
    pub size_text: Option<String>,
    /// What Media info says of it.
    pub media: item::MediaInfo,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ItemPage {
    pub card: Card,
    pub score: Option<f32>,
    pub tagline: Option<String>,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
    pub tags: Vec<String>,
    pub cast: Vec<Person>,
    pub sources: Vec<Source>,
    /// What Play plays on a show or a season.
    pub up_next: Option<Card>,
    /// A show's seasons; on a season's page, the ones beside it.
    pub seasons: Vec<Card>,
    /// The season `children` belongs to.
    pub season_id: Option<String>,
    /// Episodes, or what a collection or a playlist holds.
    pub children: Vec<Card>,
    /// How many of those there are in all; ask `item_children` for the rest.
    pub children_total: u32,
    pub extras: Vec<Card>,
    pub similar: Vec<Card>,
    pub trailer_url: Option<String>,
    pub can_download: bool,
    pub can_delete: bool,
    /// The item's own name, for the More sheet's title.
    pub name: String,
    /// The item's heading where its name includes the episode label (`S4:E1 · Name`).
    pub name_text: String,
    /// The season page's series, whose picture, logo and facts it leads with.
    pub series: Option<Card>,
    pub series_genres: Vec<String>,
    /// The open season's episodes, one card each.
    pub episodes: Vec<item::Episode>,
    pub season_facts: Option<String>,
    pub season_progress: Option<f32>,
    /// A collection's or a playlist's chapters, cast, ..., as records.
    pub chapters: Vec<item::Chapter>,
    /// A playlist's loaded entries, with their ids for reordering and removal.
    pub entries: Vec<item::PlaylistEntry>,
    /// The main button, and its note on the version shown.
    pub primary: Option<item::Primary>,
    pub note: item::Note,
    /// The More sheet's actions.
    pub actions: item::SheetActions,
    /// The picture heading the page (an episode's still, else the shown item's backdrop).
    pub hero_picture: Option<String>,
    pub hero_blur_hash: Option<String>,
    /// The shown item's meta line: its parts before the star and its tail after it.
    pub meta_parts: Vec<String>,
    pub tail: String,
    /// The More sheet's header line on the version shown.
    pub sheet_detail: String,
    /// The item's first local trailer, which plays here rather than opening `trailer_url`.
    pub local_trailer: Option<Card>,
}

#[uniffi::export]
impl LiveSession {
    pub async fn home(&self) -> Result<HomePage, BridgeError> {
        let client = self.client.clone();
        let settings = Config::load().home;
        let home = self.ask(async move { home::load(&client, &settings).await }).await?;
        self.keep(
            home.watching
                .iter()
                .chain(&home.movies.items)
                .chain(&home.shows.items)
                .chain(&home.unwatched)
                .chain(&home.libraries),
        );
        let hero = hero::select(&home.movies.items, &home.shows.items, &home.unwatched);
        let hero = hero.iter().map(|(item, _)| Card::of(&self.client, item)).collect();
        let shelf = |title: String, items: &[BaseItemDto], library: Option<&BaseItemDto>, landscape| Shelf {
            title,
            cards: Card::all(&self.client, items),
            library: library.map(|view| LibraryInfo::of(&self.client, view)),
            landscape,
        };
        let mut shelves = vec![
            shelf(tr!("home-continue-watching"), &home.watching, None, true),
            shelf(
                tr!("home-latest-movies"),
                &home.movies.items,
                home.movies.library.as_ref(),
                false,
            ),
            shelf(
                tr!("home-latest-shows"),
                &home.shows.items,
                home.shows.library.as_ref(),
                false,
            ),
        ];
        shelves.retain(|shelf| !shelf.cards.is_empty());
        Ok(HomePage {
            hero,
            shelves,
            libraries: home
                .libraries
                .iter()
                .map(|view| LibraryInfo::of(&self.client, view))
                .collect(),
        })
    }

    /// The films not watched yet, for *Pick for me*.
    pub async fn film_picks(&self) -> Result<Arc<FilmPicks>, BridgeError> {
        let passed = self.see(|_| Config::load().passed_picks).await?;
        let (client, account) = (self.client.clone(), self.account.clone());
        let picks = self
            .ask(async move { picks::load(client, account, passed.into_iter().collect()).await })
            .await?;
        self.keep(picks.films());
        Ok(Arc::new(FilmPicks {
            client: self.client.clone(),
            picks,
        }))
    }

    /// Notes that *Pick for me*'s film was waved away: it's offered later for some days.
    pub fn pass_pick(&self, id: String) {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        self.act(move |_| {
            Config::update_store(|config| config.pass_pick(id, now));
        });
    }

    /// One page of a library or folder, from the item at `start`.
    pub async fn library(&self, query: LibraryQuery, start: u32) -> Result<LibraryPage, BridgeError> {
        let folder = self.item(&query.id).await?;
        let (mut items, scope) = library_query::folder(&folder.id, folder.collection_type);
        let view = LibraryView {
            sort: query.sort,
            descending: query.descending,
            filter: query.progress,
            genres: query.genre.into_iter().collect(),
            tags: query.tag.into_iter().collect(),
            rating: query.rating,
            year: query.year,
            resolution: query.resolution,
            ..library_query::default_view()
        };
        library_query::apply_view(&mut items, &view, &[], scope.as_ref());
        items.start_index = Some(start);
        items.limit = Some(library_query::PAGE_SIZE as u32);
        self.listing(folder.name, items).await
    }

    /// What a library's filters can be set to. Nothing for one that takes none.
    pub async fn library_filters(&self, id: String) -> Result<LibraryFilters, BridgeError> {
        let folder = self.item(&id).await?;
        let Some(scope) = library_query::folder(&folder.id, folder.collection_type).1 else {
            return Ok(LibraryFilters {
                genres: Vec::new(),
                tags: Vec::new(),
                ratings: Vec::new(),
                years: Vec::new(),
                resolution: false,
            });
        };
        let client = self.client.clone();
        let values = self
            .ask(async move { client.item_filter_values(&scope.parent_id, &scope.item_types).await })
            .await?;
        let view = library_query::remembered(&folder.id);
        let offered = core_library::offered(
            core_library::FilterValues {
                genres: values.genres,
                tags: values.tags,
                ratings: values.official_ratings,
            },
            &view,
        );
        let years = core_library::offered_years(&values.years, &view);
        Ok(LibraryFilters {
            genres: offered.genres,
            tags: offered.tags,
            ratings: offered.ratings,
            years,
            resolution: scope.resolution,
        })
    }

    /// The user's favorites, a shelf for each kind there is.
    pub async fn favorites(&self) -> Result<find::FavoritesData, BridgeError> {
        let client = self.client.clone();
        let favorites = self.ask(async move { engine_favorites::load(&client).await }).await?;
        self.keep(favorites.kinds.iter().flat_map(|of_kind| of_kind.items.iter()));
        Ok(find::favorites_data(&self.client, &favorites))
    }

    /// Films, shows, episodes and people matching `term`, grouped by kind.
    pub async fn search(&self, term: String) -> Result<find::SearchResults, BridgeError> {
        let client = self.client.clone();
        let found = self
            .ask(async move { engine_search::search(&client, &term).await })
            .await?;
        self.keep(&found.items);
        Ok(find::search_results(&self.client, &found))
    }

    /// A person: who they are, the first page of their works, and why those failed if they did.
    pub async fn person(&self, id: String) -> Result<find::PersonProfile, BridgeError> {
        let client = self.client.clone();
        let loaded = self.ask(async move { engine_person::load(client, id).await }).await?;
        self.keep(std::iter::once(&loaded.person).chain(&loaded.works));
        Ok(find::person_profile(&self.client, &loaded))
    }

    pub async fn item_page(&self, id: String) -> Result<ItemPage, BridgeError> {
        let can_search_subtitles = self
            .see(|services| services.session.user.can_manage_subtitles())
            .await?;
        let client = self.client.clone();
        let data = self.ask(item_page::load(client, id)).await?;
        self.keep(
            [&data.item]
                .into_iter()
                .chain(&data.children)
                .chain(
                    data.children_paged
                        .iter()
                        .flat_map(|paged| paged.slots.iter().flatten()),
                )
                .chain(&data.extras)
                .chain(&data.similar)
                .chain(&data.up_next)
                .chain(&data.series)
                .chain(&data.seasons)
                .chain(data.preloaded.iter().flat_map(|(_, _, episodes)| episodes)),
        );
        Ok(super::item::page(&self.client, &data, can_search_subtitles))
    }

    /// A season's episodes, or one page (from 0) of what a collection or a playlist holds.
    pub async fn item_children(&self, id: String, page: u32) -> Result<Vec<Card>, BridgeError> {
        let item = self.item(&id).await?;
        let client = self.client.clone();
        let children = self
            .ask(async move {
                if item.kind == BaseItemKind::Season {
                    let series = item.series_id.as_deref().unwrap_or_default();
                    return item_page::season_episodes(&client, series, &item.id).await;
                }
                item_page::children_page(&client, item.kind, &item.id, page as usize).await
            })
            .await?;
        self.keep(&children);
        let hide = Config::load().hide_spoilers.unwrap_or(false);
        Ok(children
            .iter()
            .map(|child| super::item::card_of(&self.client, child, hide))
            .collect())
    }

    pub fn set_watched(&self, id: String, watched: bool) {
        self.act(move |services| services.mark(id, Mark::Played(watched)));
    }

    pub fn set_favorite(&self, id: String, favorite: bool) {
        self.act(move |services| services.mark(id, Mark::Favorite(favorite)));
    }

    /// Takes it out of Continue Watching. The listener hears of it, with a way back.
    pub async fn clear_resume(&self, id: String) -> Result<(), BridgeError> {
        let item = self.item(&id).await?;
        self.act(move |services| services.clear_resume(&item));
        Ok(())
    }

    /// Plays it after what's playing, or after everything queued.
    pub async fn enqueue(&self, id: String, next: bool) -> Result<(), BridgeError> {
        let item = self.item(&id).await?;
        self.act(move |services| services.queue_item(&item, next));
        Ok(())
    }
}

impl LiveSession {
    async fn listing(&self, name: String, query: ItemsQuery) -> Result<LibraryPage, BridgeError> {
        let client = self.client.clone();
        let result = self.ask(async move { client.items(&query).await }).await?;
        self.keep(&result.items);
        Ok(self.page(name, &result.items, result.total_record_count))
    }

    fn page(&self, name: String, items: &[BaseItemDto], total: u32) -> LibraryPage {
        LibraryPage {
            name,
            cards: Card::all(&self.client, items),
            // Some of the server's lists leave the total out.
            total: total.max(items.len() as u32),
        }
    }
}
