//! The pages' requests, as records to draw.

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField};
use jellyfin::{Client, ItemsQuery};
use tabbyfin_core::config::{Config, LibraryView};
use tabbyfin_core::item_menu::Mark;
use tabbyfin_core::{hero, home, library as core_library, library_query};
use tabbyfin_engine::{item_page, tracks};
use tabbyfin_i18n::tr;

use super::LiveSession;
use super::cards::{Card, Person};
use crate::error::BridgeError;

/// How many of each kind a search shows.
const SEARCH_LIMIT: u32 = 24;
const CARD_FIELDS: &[ItemField] = &[ItemField::PrimaryImageAspectRatio, ItemField::CanDownload];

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
    pub picture: Option<String>,
}

impl LibraryInfo {
    fn of(client: &Client, view: &BaseItemDto) -> Self {
        Self {
            id: view.id.clone(),
            name: view.name.clone(),
            filters: library_query::folder(&view.id, view.collection_type).1.is_some(),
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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SearchPage {
    /// Films, shows, episodes, people: only those with a match.
    pub shelves: Vec<Shelf>,
}

/// An audio or subtitle track, by the stream index the server knows it by; -1 is no subtitles.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Track {
    pub index: i32,
    pub label: String,
}

impl Track {
    pub(super) fn all(choices: Vec<tracks::Choice>) -> Vec<Self> {
        let track = |choice: tracks::Choice| Self {
            index: choice.value,
            label: choice.label,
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
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ItemPage {
    pub card: Card,
    pub score: Option<f32>,
    pub tagline: Option<String>,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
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
        let hero = self.with_words(hero.iter().map(|(item, _)| *item).collect()).await;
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

    /// The user's favourites, a row for each kind there is.
    pub async fn favorites(&self) -> Result<SearchPage, BridgeError> {
        let mut shelves = Vec::new();
        for (title, kind) in [
            (tr!("favorites-films"), BaseItemKind::Movie),
            (tr!("favorites-shows"), BaseItemKind::Series),
            (tr!("favorites-episodes"), BaseItemKind::Episode),
        ] {
            let page = self.listing(title, library_query::favorites(kind)).await?;
            shelves.push(shelf(page, kind));
        }
        shelves.retain(|shelf| !shelf.cards.is_empty());
        Ok(SearchPage { shelves })
    }

    pub async fn search(&self, term: String) -> Result<SearchPage, BridgeError> {
        let term = term.trim().to_owned();
        if term.is_empty() {
            return Ok(SearchPage { shelves: Vec::new() });
        }
        let query = |kind| ItemsQuery {
            search_term: Some(term.clone()),
            include_item_types: vec![kind],
            recursive: true,
            fields: CARD_FIELDS.to_vec(),
            limit: Some(SEARCH_LIMIT),
            ..ItemsQuery::default()
        };
        let people = async {
            let (client, term) = (self.client.clone(), term.clone());
            let people = self
                .ask(async move { client.persons(&term, SEARCH_LIMIT).await })
                .await?;
            Ok(self.page(tr!("search-kind-people"), &people.items, people.total_record_count))
        };
        let (movies, shows, episodes, people) = tokio::try_join!(
            self.listing(tr!("search-movies"), query(BaseItemKind::Movie)),
            self.listing(tr!("search-shows"), query(BaseItemKind::Series)),
            self.listing(tr!("search-kind-episodes"), query(BaseItemKind::Episode)),
            people,
        )?;
        let mut shelves = vec![
            shelf(movies, BaseItemKind::Movie),
            shelf(shows, BaseItemKind::Series),
            shelf(episodes, BaseItemKind::Episode),
            shelf(people, BaseItemKind::Person),
        ];
        shelves.retain(|shelf| !shelf.cards.is_empty());
        Ok(SearchPage { shelves })
    }

    /// What someone acted in or made.
    pub async fn person(&self, id: String) -> Result<LibraryPage, BridgeError> {
        let person = self.item(&id).await?;
        let query = ItemsQuery {
            person_ids: vec![id],
            include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
            recursive: true,
            fields: CARD_FIELDS.to_vec(),
            ..ItemsQuery::default()
        };
        self.listing(person.name, query).await
    }

    pub async fn item_page(&self, id: String) -> Result<ItemPage, BridgeError> {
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
        Ok(page(&self.client, &data))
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
        Ok(Card::all(&self.client, &children))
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
    /// These items' cards with their overview and genres, which a row's items come without. The
    /// rows' own cards if the server won't say.
    async fn with_words(&self, items: Vec<&BaseItemDto>) -> Vec<Card> {
        let cards = || items.iter().map(|item| Card::of(&self.client, item)).collect();
        if items.is_empty() {
            return cards();
        }
        let query = ItemsQuery {
            ids: items.iter().map(|item| item.id.clone()).collect(),
            fields: vec![ItemField::Overview, ItemField::Genres],
            ..ItemsQuery::default()
        };
        let client = self.client.clone();
        let full = self.ask(async move { client.items(&query).await }).await;
        let Ok(full) = full else {
            return cards();
        };
        // The server gives them in an order of its own.
        let full = |item: &&BaseItemDto| full.items.iter().find(|full| full.id == item.id);
        items
            .iter()
            .map(|item| Card::of(&self.client, full(item).unwrap_or(item)))
            .collect()
    }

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

fn shelf(page: LibraryPage, kind: BaseItemKind) -> Shelf {
    Shelf {
        title: page.name,
        cards: page.cards,
        library: None,
        landscape: kind == BaseItemKind::Episode,
    }
}

fn page(client: &Client, data: &item_page::ItemData) -> ItemPage {
    let item = &data.item;
    let (children, children_total): (Vec<&BaseItemDto>, usize) = match (&data.children_paged, &data.preloaded) {
        (Some(paged), _) => (paged.slots.iter().flatten().collect(), paged.total),
        (None, Some((_, _, episodes))) => (episodes.iter().collect(), episodes.len()),
        // A show with no season open: its children are the seasons, told as those.
        (None, None) if item.kind == BaseItemKind::Series => (Vec::new(), 0),
        (None, None) => (data.children.iter().collect(), data.children.len()),
    };
    let seasons = match item.kind {
        BaseItemKind::Series => &data.children,
        _ => &data.seasons,
    };
    let sources = item.media_sources.iter().map(|source| {
        let (audio, subtitles) = tracks::track_choices(source);
        Source {
            id: source.id.clone(),
            name: source.name.clone().unwrap_or_default(),
            audio: Track::all(audio),
            subtitles: Track::all(subtitles),
        }
    });
    ItemPage {
        card: Card::of(client, item),
        score: item.community_rating,
        tagline: item.taglines.first().cloned(),
        genres: item.genres.clone(),
        studios: item.studios.iter().map(|studio| studio.name.clone()).collect(),
        cast: item.people.iter().map(|person| Person::of(client, person)).collect(),
        sources: sources.collect(),
        up_next: data.up_next.as_ref().map(|next| Card::of(client, next)),
        seasons: Card::all(client, seasons),
        season_id: match item.kind {
            BaseItemKind::Season => Some(item.id.clone()),
            _ => data.preloaded.as_ref().map(|(id, _, _)| id.clone()),
        },
        children: children.into_iter().map(|child| Card::of(client, child)).collect(),
        children_total: children_total as u32,
        extras: Card::all(client, &data.extras),
        similar: Card::all(client, &data.similar),
        trailer_url: item.remote_trailers.first().map(|trailer| trailer.url.clone()),
        can_download: item.can_download,
        can_delete: item.can_delete.unwrap_or(false),
    }
}
