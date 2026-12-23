//! A library's pages: its sort, filters, paging and jump bar.

use std::collections::{HashMap, HashSet};

use jellyfin::ItemsQuery;
use tabbyfin_core::config::LibraryView;
use tabbyfin_core::layout;
use tabbyfin_core::library as core_library;
use tabbyfin_core::library::{FilterValues, Mark as CoreMark, ValueKind as CoreKind};
use tabbyfin_core::library_menu::{Jump, jump_land, jump_target, letter_of};
use tabbyfin_core::library_query::{self, PAGE_SIZE, PROGRESS, RESOLUTIONS, SORTS};
use tabbyfin_engine::library as engine_library;
use tabbyfin_i18n::tr;

use super::LiveSession;
use super::cards::Card;
use super::pages::LibraryFilters;
use crate::error::BridgeError;

/// A sort or filter choice: its config key and the words the phone shows.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryChoice {
    pub key: String,
    pub label: String,
}

/// The kind of a value filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LibraryValueKind {
    Genre,
    Tag,
}

/// Where a value stands in the genres and tags filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LibraryMark {
    Off,
    Included,
    Excluded,
}

/// A chosen genre or tag, as the summary's pills list them.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryChosenValue {
    pub kind: LibraryValueKind,
    pub value: String,
    pub mark: LibraryMark,
}

/// A genre or tag offered by the value filter, with the mark the remembered view gives it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryValue {
    pub kind: LibraryValueKind,
    pub value: String,
    pub mark: LibraryMark,
}

/// A library's sort and filter, as the config remembers it and the toolbar shows it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryViewState {
    pub sort: String,
    pub descending: bool,
    pub progress: String,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub exclude_genres: Vec<String>,
    pub exclude_tags: Vec<String>,
    pub rating: Option<String>,
    pub year: Option<String>,
    pub resolution: Option<String>,
    /// Something is filtered out (the sort aside).
    pub filtered: bool,
    /// What the genres and tags filter says, finished: "Genres and tags", "Comedy", "Not 4K"…
    pub values_summary: String,
    /// The chosen values in the core's order: included before excluded, genres before tags.
    pub values_chosen: Vec<LibraryChosenValue>,
}

/// What a library page opens with: its remembered view, every choice its toolbar offers, the
/// values its filters can list before the server's arrive, and how many items a page holds.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibrarySetup {
    pub view: LibraryViewState,
    pub sorts: Vec<LibraryChoice>,
    pub progress: Vec<LibraryChoice>,
    pub resolutions: Vec<LibraryChoice>,
    pub filters: LibraryFilters,
    pub page_size: u32,
}

/// One slot of a library grid page: its card, or `None` while the item hasn't come.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibrarySlot {
    pub card: Option<Card>,
}

/// One page of a library's grid. `cards` starts at the slot `page * page_size`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LibraryGrid {
    pub total: u32,
    pub cards: Vec<LibrarySlot>,
    /// The alphabet jump bar shows while sorted by name with something listed.
    pub letters: bool,
}

/// A change to a library's sort or filter.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum LibraryChange {
    Sort {
        key: String,
    },
    Order,
    Progress {
        key: String,
    },
    Rating {
        value: Option<String>,
    },
    Year {
        value: Option<String>,
    },
    Resolution {
        key: String,
    },
    Value {
        kind: LibraryValueKind,
        value: String,
        release: bool,
    },
    Clear,
}

#[uniffi::export]
impl LiveSession {
    /// A library's or folder's remembered view and the choices its toolbar offers, with the
    /// filter values its remembered choices already list before the server's arrive.
    pub async fn library_setup(&self, id: String) -> Result<LibrarySetup, BridgeError> {
        let folder = self.item(&id).await?;
        self.keep([&folder]);
        let scope = library_query::folder(&folder.id, folder.collection_type).1;
        let view = library_query::remembered(&id);
        let (values, years) = if scope.is_some() {
            (
                core_library::view_values(&view),
                view.year.iter().cloned().collect::<Vec<_>>(),
            )
        } else {
            (FilterValues::default(), Vec::new())
        };
        let filters = LibraryFilters {
            genres: values.genres,
            tags: values.tags,
            ratings: values.ratings,
            years,
            resolution: scope.as_ref().is_some_and(|scope| scope.resolution),
        };
        Ok(LibrarySetup {
            view: view_state(&view),
            sorts: sorts(),
            progress: progress_choices(),
            resolutions: resolutions(),
            filters,
            page_size: PAGE_SIZE as u32,
        })
    }

    /// Applies a change to the view remembered per library, saves it to the config, and returns
    /// the view now remembered.
    pub fn library_change(&self, id: String, change: LibraryChange) -> LibraryViewState {
        let view = library_query::update_remembered(&id, |view| apply_change(view, &change))
            .unwrap_or_else(|| library_query::remembered(&id));
        view_state(&view)
    }

    /// One page of a library or folder, with the remembered sort and filters applied.
    pub async fn library_page(&self, id: String, page: u32) -> Result<LibraryGrid, BridgeError> {
        let folder = self.item(&id).await?;
        self.keep([&folder]);
        let (mut query, scope) = library_query::folder(&folder.id, folder.collection_type);
        let view = library_query::remembered(&folder.id);
        library_query::apply_view(&mut query, &view, &[], scope.as_ref());
        let (total, cards) = if library_query::ordered(&view, scope.as_ref()) {
            let client = self.client.clone();
            let base = query.clone();
            let ordered_view = view.clone();
            let ordered = self
                .ask(async move { engine_library::order(&client, &base, &ordered_view).await })
                .await?;
            let total = ordered.len();
            let start = usize::try_from(page).unwrap_or(usize::MAX).saturating_mul(PAGE_SIZE);
            let end = start.saturating_add(PAGE_SIZE).min(total);
            if start >= end {
                (total, Vec::new())
            } else {
                let slice = ordered[start..end].to_vec();
                let position: HashMap<String, usize> = slice
                    .iter()
                    .enumerate()
                    .map(|(offset, id)| (id.clone(), offset))
                    .collect();
                let ids_query = ItemsQuery {
                    ids: slice,
                    start_index: None,
                    limit: None,
                    ..query
                };
                let client = self.client.clone();
                let answer = self.ask(async move { client.items(&ids_query).await }).await?;
                self.keep(&answer.items);
                let mut slots: Vec<Option<Card>> = vec![None; end - start];
                for item in &answer.items {
                    if let Some(&offset) = position.get(&item.id) {
                        slots[offset] = Some(Card::of(&self.client, item));
                    }
                }
                (total, slots.into_iter().map(|card| LibrarySlot { card }).collect())
            }
        } else {
            query.start_index = Some(page.saturating_mul(PAGE_SIZE as u32));
            query.limit = Some(PAGE_SIZE as u32);
            let client = self.client.clone();
            let answer = self.ask(async move { client.items(&query).await }).await?;
            self.keep(&answer.items);
            let total = (answer.total_record_count as usize).max(answer.items.len());
            let cards = answer
                .items
                .iter()
                .map(|item| LibrarySlot {
                    card: Some(Card::of(&self.client, item)),
                })
                .collect();
            (total, cards)
        };
        Ok(LibraryGrid {
            total: u32::try_from(total).unwrap_or(u32::MAX),
            cards,
            letters: library_query::letters_shown(&view, Some(total)),
        })
    }

    /// Where the jump bar's `letter` lands: the index of the first item sorting at or past it,
    /// out of `total`, in the remembered sort and order.
    pub async fn library_jump(&self, id: String, letter: String, total: u32) -> Result<u32, BridgeError> {
        let folder = self.item(&id).await?;
        self.keep([&folder]);
        let (mut query, scope) = library_query::folder(&folder.id, folder.collection_type);
        let view = library_query::remembered(&folder.id);
        library_query::apply_view(&mut query, &view, &[], scope.as_ref());
        let Some(ch) = letter.chars().next() else {
            return Ok(0);
        };
        let ch = ch.to_ascii_uppercase();
        if ch != '#' && !ch.is_ascii_uppercase() {
            return Ok(0);
        }
        let total = total as usize;
        let index = match jump_target(ch, view.descending) {
            Jump::Top => return Ok(0),
            Jump::Bottom => total.saturating_sub(1),
            Jump::After(bound) => {
                let kept: Option<HashSet<String>> = if library_query::ordered(&view, scope.as_ref()) {
                    let client = self.client.clone();
                    let base = query.clone();
                    let ordered_view = view.clone();
                    let ordered = self
                        .ask(async move { engine_library::order(&client, &base, &ordered_view).await })
                        .await?;
                    Some(ordered.into_iter().collect())
                } else {
                    None
                };
                let client = self.client.clone();
                let before = self
                    .ask(async move { engine_library::jump_before(&client, &query, bound, kept.as_ref()).await })
                    .await?;
                jump_land(before, total, view.descending)
            }
        };
        Ok(u32::try_from(index.min(total.saturating_sub(1))).unwrap_or(0))
    }

    /// The genres and tags of `filters` whose names contain `search`, in the core's order, with
    /// the mark the remembered view gives each.
    pub fn library_match_values(&self, id: String, filters: LibraryFilters, search: String) -> Vec<LibraryValue> {
        let view = library_query::remembered(&id);
        let values = FilterValues {
            genres: filters.genres,
            tags: filters.tags,
            ratings: Vec::new(),
        };
        core_library::matching(&values, &search)
            .into_iter()
            .map(|(kind, value)| LibraryValue {
                kind: bridge_kind(kind),
                mark: bridge_mark(core_library::mark(&view, kind, &value)),
                value,
            })
            .collect()
    }

    /// How many cards a phone's library grid puts across `width` points, keeping the jump bar's
    /// room while `letters` is shown.
    pub fn library_grid_columns(&self, width: f32, letters: bool) -> u32 {
        layout::compact_library_columns(width, letters).0 as u32
    }

    /// The jump bar's letter for a name: its first letter past a leading article, in capitals,
    /// or `#`.
    pub fn library_letter_of(&self, name: String) -> String {
        letter_of(&name).to_string()
    }
}

fn view_state(view: &LibraryView) -> LibraryViewState {
    let resolution_key = library_query::resolution_key(view);
    LibraryViewState {
        sort: library_query::sort_choice(view).key.to_owned(),
        descending: view.descending,
        progress: library_query::progress_key(view).to_owned(),
        genres: view.genres.clone(),
        tags: view.tags.clone(),
        exclude_genres: view.exclude_genres.clone(),
        exclude_tags: view.exclude_tags.clone(),
        rating: view.rating.clone(),
        year: view.year.clone(),
        resolution: if resolution_key == RESOLUTIONS[0].0 {
            None
        } else {
            Some(resolution_key.to_owned())
        },
        filtered: library_query::filtered(view),
        values_summary: values_summary(view),
        values_chosen: core_library::chosen(view)
            .into_iter()
            .map(|(kind, value, mark)| LibraryChosenValue {
                kind: bridge_kind(kind),
                value,
                mark: bridge_mark(mark),
            })
            .collect(),
    }
}

fn values_summary(view: &LibraryView) -> String {
    let describe = |part: core_library::ValueSummary| {
        if part.excluded {
            tr!("library-values-not", value = part.value.as_str())
        } else {
            part.value
        }
    };
    match core_library::summary(view) {
        core_library::Summary::Empty => tr!("library-filter-values"),
        core_library::Summary::One(one) => describe(one),
        core_library::Summary::Two(first, second) => {
            tr!("library-values-two", first = describe(first), second = describe(second))
        }
        core_library::Summary::Many(count) => tr!("library-values-count", count = count),
    }
}

fn apply_change(view: &mut LibraryView, change: &LibraryChange) -> bool {
    match change {
        LibraryChange::Sort { key } => library_query::set_sort(view, key),
        LibraryChange::Order => library_query::toggle_order(view),
        LibraryChange::Progress { key } => library_query::set_progress(view, key),
        LibraryChange::Rating { value } => library_query::set_rating(view, value.clone()),
        LibraryChange::Year { value } => library_query::set_year(view, value.clone()),
        LibraryChange::Resolution { key } => library_query::set_resolution(view, key),
        LibraryChange::Value { kind, value, release } => {
            let kind = core_kind(*kind);
            if *release {
                core_library::set_off(view, kind, value);
            } else {
                core_library::cycle(view, kind, value);
            }
            true
        }
        LibraryChange::Clear => library_query::clear_filters(view),
    }
}

fn bridge_kind(kind: CoreKind) -> LibraryValueKind {
    match kind {
        CoreKind::Genre => LibraryValueKind::Genre,
        CoreKind::Tag => LibraryValueKind::Tag,
    }
}

fn core_kind(kind: LibraryValueKind) -> CoreKind {
    match kind {
        LibraryValueKind::Genre => CoreKind::Genre,
        LibraryValueKind::Tag => CoreKind::Tag,
    }
}

fn bridge_mark(mark: CoreMark) -> LibraryMark {
    match mark {
        CoreMark::Off => LibraryMark::Off,
        CoreMark::Included => LibraryMark::Included,
        CoreMark::Excluded => LibraryMark::Excluded,
    }
}

fn sorts() -> Vec<LibraryChoice> {
    SORTS
        .iter()
        .map(|sort| LibraryChoice {
            key: sort.key.to_owned(),
            label: sort_label(sort.key),
        })
        .collect()
}

fn sort_label(key: &str) -> String {
    match key {
        "name" => tr!("library-sort-name"),
        "added" => tr!("library-sort-added"),
        "released" => tr!("library-sort-released"),
        "rating" => tr!("library-sort-rating"),
        "runtime" => tr!("library-sort-runtime"),
        "random" => tr!("library-sort-random"),
        other => other.to_owned(),
    }
}

fn progress_choices() -> Vec<LibraryChoice> {
    PROGRESS
        .iter()
        .map(|(key, _)| LibraryChoice {
            key: (*key).to_owned(),
            label: progress_label(key),
        })
        .collect()
}

fn progress_label(key: &str) -> String {
    match key {
        "unwatched" => tr!("library-progress-unwatched"),
        "watched" => tr!("library-progress-watched"),
        "in-progress" => tr!("library-progress-in-progress"),
        _ => tr!("library-progress-any"),
    }
}

fn resolutions() -> Vec<LibraryChoice> {
    RESOLUTIONS
        .iter()
        .map(|(key, ..)| LibraryChoice {
            key: (*key).to_owned(),
            label: resolution_label(key),
        })
        .collect()
}

fn resolution_label(key: &str) -> String {
    match key {
        "4k" => "4K".to_owned(),
        "hd" => "HD".to_owned(),
        "sd" => "SD".to_owned(),
        _ => tr!("library-resolution-any"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use tabbyfin_core::config::Config;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, block_on, session};

    use super::*;
    use crate::live::{PlayerState, SessionListener, Subtitles};

    struct Heard;

    impl SessionListener for Heard {
        fn on_player(&self, _: Option<PlayerState>) {}

        fn on_subtitles(&self, _: Subtitles) {}

        fn on_event(&self, _: crate::live::SessionEvent) {}
    }

    fn open(server: &FixtureServer) -> Arc<LiveSession> {
        LiveSession::open(session(server), Arc::new(Heard))
    }

    fn folder(id: &str, collection_type: &str) -> Value {
        json!({
            "Id": id,
            "Name": "Films",
            "Type": "CollectionFolder",
            "CollectionType": collection_type,
        })
    }

    fn movie(id: &str, name: &str, year: i32) -> Value {
        json!({
            "Id": id,
            "Name": name,
            "Type": "Movie",
            "ProductionYear": year,
        })
    }

    #[test]
    fn a_library_remembers_its_sort_and_filters_per_id() {
        let _config = ConfigDir::new("bridge-a-library-remembers-its-sort-and-filters");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/lib", &folder("lib", "movies"));
        let live = open(&server);
        let setup = block_on({
            let live = Arc::clone(&live);
            async move { live.library_setup("lib".into()).await }
        })
        .unwrap();
        assert_eq!(setup.view.sort, "name");
        assert!(!setup.view.descending);
        assert_eq!(setup.progress[0].key, "all");
        assert_eq!(setup.sorts[1].key, "added");
        assert_eq!(setup.sorts[1].label, "Date added");
        assert_eq!(setup.resolutions[1].key, "4k");
        assert_eq!(setup.resolutions[1].label, "4K");
        assert!(setup.filters.resolution);
        assert!(setup.filters.ratings.is_empty());
        assert_eq!(setup.page_size as usize, PAGE_SIZE);

        let changed = live.library_change("lib".into(), LibraryChange::Sort { key: "added".into() });
        assert_eq!(changed.sort, "added");
        assert!(changed.descending);
        assert_eq!(Config::load().library_views.get("lib").unwrap().sort, "added");

        let changed = live.library_change(
            "lib".into(),
            LibraryChange::Progress {
                key: "unwatched".into(),
            },
        );
        assert_eq!(changed.progress, "unwatched");
        assert!(changed.filtered);

        let changed = live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Drama".into(),
                release: false,
            },
        );
        assert_eq!(changed.genres, ["Drama"]);
        assert_eq!(changed.values_summary, "Drama");
        assert_eq!(changed.values_chosen.len(), 1);

        let changed = live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Drama".into(),
                release: false,
            },
        );
        assert!(changed.genres.is_empty());
        assert_eq!(changed.exclude_genres, ["Drama"]);
        assert_eq!(changed.values_summary, "Not Drama");

        let changed = live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Drama".into(),
                release: true,
            },
        );
        assert!(changed.exclude_genres.is_empty());
        assert_eq!(changed.values_summary, "Genres and tags");

        let changed = live.library_change(
            "lib".into(),
            LibraryChange::Rating {
                value: Some("PG-13".into()),
            },
        );
        assert_eq!(changed.rating.as_deref(), Some("PG-13"));
        let changed = live.library_change("lib".into(), LibraryChange::Order);
        assert!(!changed.descending);
        let changed = live.library_change("lib".into(), LibraryChange::Clear);
        assert_eq!(changed.progress, "all");
        assert_eq!(changed.rating, None);
        assert!(!changed.filtered);
        assert_eq!(Config::load().library_views.get("lib").unwrap().sort, "added");

        let other = live.library_change("other".into(), LibraryChange::Sort { key: "runtime".into() });
        assert_eq!(other.sort, "runtime");
        assert_eq!(library_query::remembered("lib").sort, "added");
        assert_eq!(library_query::remembered("other").sort, "runtime");

        assert_eq!(live.library_letter_of("The Matrix".into()), "M");
        assert_eq!(live.library_grid_columns(369., true), 3);
    }

    #[test]
    fn pages_load_where_asked_with_the_view_applied() {
        let _config = ConfigDir::new("bridge-pages-load-where-asked");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/lib", &folder("lib", "movies"));
        let first: Vec<Value> = (0..100)
            .map(|index| movie(&format!("f{index}"), &format!("Film {index}"), 2001))
            .collect();
        server.json_value_for_query(
            "GET",
            "/Items",
            "startIndex",
            "0",
            &json!({ "Items": first, "TotalRecordCount": 101 }),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "startIndex",
            "100",
            &json!({ "Items": [movie("f100", "Film 100", 2002)], "TotalRecordCount": 101 }),
        );
        let live = open(&server);
        block_on({
            let live = Arc::clone(&live);
            async move { live.library_setup("lib".into()).await }
        })
        .unwrap();
        live.library_change(
            "lib".into(),
            LibraryChange::Progress {
                key: "unwatched".into(),
            },
        );
        live.library_change("lib".into(), LibraryChange::Resolution { key: "hd".into() });
        let page = block_on({
            let live = Arc::clone(&live);
            async move { live.library_page("lib".into(), 0).await }
        })
        .unwrap();
        assert_eq!(page.total, 101);
        assert_eq!(page.cards.len(), 100);
        assert_eq!(page.cards[0].card.as_ref().unwrap().title, "Film 0");
        assert!(page.letters);
        let second = block_on({
            let live = Arc::clone(&live);
            async move { live.library_page("lib".into(), 1).await }
        })
        .unwrap();
        assert_eq!(second.cards.len(), 1);
        assert_eq!(second.cards[0].card.as_ref().unwrap().title, "Film 100");
        let queries = server.queries("GET", "/Items");
        assert!(queries.iter().any(|query| query.contains("startIndex=0")
            && query.contains("minWidth=1200")
            && query.contains("filters=IsUnplayed")));
        assert!(queries.iter().any(|query| query.contains("startIndex=100")));

        let changed = live.library_change("lib".into(), LibraryChange::Sort { key: "random".into() });
        assert_eq!(changed.sort, "random");
        let page = block_on({
            let live = Arc::clone(&live);
            async move { live.library_page("lib".into(), 0).await }
        })
        .unwrap();
        assert!(!page.letters);
        assert!(
            server
                .queries("GET", "/Items")
                .iter()
                .any(|query| query.contains("sortBy=Random"))
        );
    }

    #[test]
    fn filters_offer_server_values_and_keep_remembered_ones_listed() {
        let _config = ConfigDir::new("bridge-filters-offer-and-keep");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/lib", &folder("lib", "movies"));
        server.json_value(
            "GET",
            "/Items/folder",
            &json!({
                "Id": "folder",
                "Name": "A Folder",
                "Type": "Folder",
            }),
        );
        server.json_value(
            "GET",
            "/Items/Filters",
            &json!({
                "Genres": ["Drama", "Comedy"],
                "Tags": ["Tag"],
                "OfficialRatings": ["PG-13"],
                "Years": [2024, 2019],
            }),
        );
        let live = open(&server);
        live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Western".into(),
                release: false,
            },
        );
        live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Tag,
                value: "Old".into(),
                release: false,
            },
        );
        live.library_change(
            "lib".into(),
            LibraryChange::Rating {
                value: Some("R".into()),
            },
        );
        live.library_change(
            "lib".into(),
            LibraryChange::Year {
                value: Some("1990s".into()),
            },
        );
        let filters = block_on({
            let live = Arc::clone(&live);
            async move { live.library_filters("lib".into()).await }
        })
        .unwrap();
        assert_eq!(filters.genres, ["Comedy", "Drama", "Western"]);
        assert_eq!(filters.tags, ["Old", "Tag"]);
        assert_eq!(filters.ratings, ["PG-13", "R"]);
        assert_eq!(filters.years, ["2024", "2019", "1990s"]);
        assert!(filters.resolution);

        let matched = live.library_match_values("lib".into(), filters, "west".into());
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].kind, LibraryValueKind::Genre);
        assert_eq!(matched[0].value, "Western");
        assert_eq!(matched[0].mark, LibraryMark::Included);

        // A folder inside a library takes no value filters, remembered or not.
        live.library_change(
            "folder".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Western".into(),
                release: false,
            },
        );
        let none = block_on({
            let live = Arc::clone(&live);
            async move { live.library_filters("folder".into()).await }
        })
        .unwrap();
        assert!(none.genres.is_empty() && none.tags.is_empty() && none.ratings.is_empty());
        assert!(none.years.is_empty() && !none.resolution);
    }

    #[test]
    fn several_or_excluded_values_order_the_grid_by_id() {
        let _config = ConfigDir::new("bridge-values-order-the-grid");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/lib", &folder("lib", "movies"));
        server.json_value_for_query(
            "GET",
            "/Items",
            "genres",
            "Comedy",
            &json!({
                "Items": [
                    movie("c1", "C1", 2001),
                    movie("c2", "C2", 2002),
                    movie("c3", "C3", 2003),
                ],
                "TotalRecordCount": 3,
            }),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "genres",
            "Drama",
            &json!({
                "Items": [movie("c1", "C1", 2001), movie("c3", "C3", 2003)],
                "TotalRecordCount": 2,
            }),
        );
        let live = open(&server);
        live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Comedy".into(),
                release: false,
            },
        );
        live.library_change(
            "lib".into(),
            LibraryChange::Value {
                kind: LibraryValueKind::Genre,
                value: "Drama".into(),
                release: false,
            },
        );
        let grid = block_on({
            let live = Arc::clone(&live);
            async move { live.library_page("lib".into(), 0).await }
        })
        .unwrap();
        assert_eq!(grid.total, 2);
        let titles: Vec<_> = grid
            .cards
            .iter()
            .map(|slot| slot.card.as_ref().unwrap().title.as_str())
            .collect();
        assert_eq!(titles, ["C1", "C3"]);
        let queries = server.queries("GET", "/Items");
        assert!(
            queries
                .iter()
                .any(|query| query.contains("genres=Comedy") && query.contains("ids=c1"))
        );
        assert!(queries.iter().any(|query| query.contains("genres=Drama")));
    }

    #[test]
    fn a_jump_counts_the_names_before_the_letter() {
        let _config = ConfigDir::new("bridge-a-jump-counts-names");
        let server = FixtureServer::start();
        server.json_value("GET", "/Items/lib", &folder("lib", "movies"));
        server.json_value_for_query(
            "GET",
            "/Items",
            "nameLessThan",
            "M",
            &json!({ "Items": [], "TotalRecordCount": 5 }),
        );
        server.json_value_for_query(
            "GET",
            "/Items",
            "nameLessThan",
            "N",
            &json!({ "Items": [], "TotalRecordCount": 6 }),
        );
        let live = open(&server);
        let index = block_on({
            let live = Arc::clone(&live);
            async move { live.library_jump("lib".into(), "M".into(), 20).await }
        })
        .unwrap();
        assert_eq!(index, 5);
        live.library_change("lib".into(), LibraryChange::Order);
        let index = block_on({
            let live = Arc::clone(&live);
            async move { live.library_jump("lib".into(), "M".into(), 20).await }
        })
        .unwrap();
        assert_eq!(index, 14);
        let top = block_on({
            let live = Arc::clone(&live);
            async move { live.library_jump("lib".into(), "Z".into(), 20).await }
        })
        .unwrap();
        assert_eq!(top, 0);
        let bottom = block_on({
            let live = Arc::clone(&live);
            async move { live.library_jump("lib".into(), "#".into(), 20).await }
        })
        .unwrap();
        assert_eq!(bottom, 19);
    }
}
