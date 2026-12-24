//! What a user has watched, kept on this device for [`crate::picks`]: the server forgets a title
//! once it's deleted, and with it that it was ever watched.
//!
//! One file per account holds two lists. The first is what the server said, brought up to date at
//! every look; a title that's gone from the server stays in it, while one that's still there and
//! was marked unwatched goes. The second is the user's Simkl list, if they connected it
//! ([`crate::simkl`]). They're joined only to pick by, so either can be replaced whole.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ItemField, ItemFilter, ItemSortBy, UserItemDataDto};
use jellyfin::{Client, ItemsQuery, SortOrder};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// The most titles kept from the server, the latest watched first.
const MOST: usize = 3000;
/// How many ids fit in one request's address.
const IDS_AT_ONCE: usize = 80;
const SHOWS_SEEN: usize = 60;
const DAY: f32 = 86_400.;

/// What a title is compared by.
pub(crate) const FIELDS: &[ItemField] = &[
    ItemField::Overview,
    ItemField::Genres,
    ItemField::Tags,
    ItemField::People,
    ItemField::DateCreated,
    ItemField::CanDownload,
    ItemField::ProviderIds,
];

/// Reading, changing and writing a record is one step: two looks at once would lose one's news.
static RECORDS: Mutex<()> = Mutex::const_new(());

/// A title and what the user did with it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Title {
    pub id: String,
    pub show: bool,
    pub name: String,
    pub year: Option<i32>,
    pub language: Option<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    /// Names, with what they did.
    pub people: Vec<(String, String)>,
    pub overview: Option<String>,
    /// Its ids in film databases, by the database's name in lower case.
    pub ids: BTreeMap<String, String>,
    /// The server said it has it no more.
    pub gone: bool,
    /// A Simkl title's genres and so on were asked for.
    pub detailed: bool,
    /// The ids of the films Simkl's users recommend to who liked this one. Not asked for yet if
    /// there's no list.
    pub leads: Option<Vec<BTreeMap<String, String>>>,
    pub deed: Deed,
}

/// What they did with it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deed {
    pub finished: bool,
    pub plays: u32,
    /// How far into an unfinished film they got, of 100.
    pub part: f32,
    pub episodes: u32,
    pub favorite: bool,
    /// They said they gave it up.
    pub dropped: bool,
    /// Their own rating, of 10.
    pub rating: Option<u8>,
    /// In seconds since 1970.
    pub last: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub server: Vec<Title>,
    pub simkl: Vec<Title>,
    /// Simkl's activity times as of its list here: see [`crate::simkl::sync`].
    pub simkl_as_of: BTreeMap<String, String>,
}

/// Tastes move: what was watched a year ago counts for half as much more as what was just now, and
/// never for less than 0.4.
fn lately(last: Option<u64>, now: u64) -> f32 {
    let days = last.map_or(365., |then| now.saturating_sub(then) as f32 / DAY);
    0.4 + 0.6 * 0.5_f32.powf(days / 365.)
}

impl Title {
    pub(crate) fn of(item: &BaseItemDto) -> Self {
        let data = item.user_data.clone().unwrap_or_default();
        let mut actors = 0;
        Self {
            id: item.id.clone(),
            show: item.kind == BaseItemKind::Series,
            name: item.name.clone(),
            year: item.production_year,
            language: item.original_language.clone(),
            genres: item.genres.clone(),
            tags: item.tags.clone(),
            people: item
                .people
                .iter()
                .filter_map(|person| {
                    let kind = person.kind.as_deref()?;
                    let keep = match kind {
                        "Director" | "Creator" | "Writer" => true,
                        "Actor" => {
                            actors += 1;
                            actors <= 8
                        }
                        _ => false,
                    };
                    keep.then(|| (person.name.clone(), kind.to_owned()))
                })
                .collect(),
            overview: item.overview.clone(),
            ids: ids_of(item),
            gone: false,
            detailed: true,
            leads: None,
            deed: Deed {
                finished: data.played,
                plays: data.play_count,
                part: data.played_percentage.unwrap_or(0.) as f32,
                favorite: data.is_favorite,
                last: data
                    .last_played_date
                    .as_deref()
                    .and_then(jellyfin::time::parse_utc)
                    .and_then(seconds),
                ..Default::default()
            },
        }
    }

    /// As the server would tell it, to be compared with what it has.
    pub(crate) fn to_item(&self) -> BaseItemDto {
        BaseItemDto {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: if self.show {
                BaseItemKind::Series
            } else {
                BaseItemKind::Movie
            },
            production_year: self.year,
            original_language: self.language.clone(),
            genres: self.genres.clone(),
            tags: self.tags.clone(),
            overview: self.overview.clone(),
            people: self
                .people
                .iter()
                .map(|(name, kind)| BaseItemPerson {
                    id: String::new(),
                    name: name.clone(),
                    role: None,
                    kind: Some(kind.clone()),
                    primary_image_tag: None,
                })
                .collect(),
            user_data: Some(UserItemDataDto {
                played: self.deed.finished,
                is_favorite: self.deed.favorite,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// How much it says they like what's like it: 1 for a film watched once lately, below 0 for
    /// one they left.
    pub(crate) fn liking(&self, now: u64) -> f32 {
        let deed = &self.deed;
        // What they say of it goes over what they did with it.
        if let Some(rating) = deed.rating {
            let said = match rating {
                0..=4 => -0.8,
                5 => -0.2,
                6 => 0.4,
                7 => 1.,
                8 => 1.5,
                _ => 2.,
            };
            return if said > 0. { said * lately(deed.last, now) } else { said };
        }
        if deed.dropped {
            return -0.7;
        }
        let days = deed.last.map(|then| now.saturating_sub(then) as f32 / DAY);
        let favorite = if deed.favorite { 1. } else { 0. };
        if self.show {
            if deed.episodes == 0 && !deed.finished {
                return if deed.favorite { 0.8 } else { 0. };
            }
            // An episode or two and never again: tried, and left.
            if deed.episodes <= 2 && !deed.finished && !deed.favorite && days.is_some_and(|days| days > 45.) {
                return -0.3;
            }
            let much = ((1 + deed.episodes) as f32).ln() / 11_f32.ln();
            let much = if deed.finished { much.max(0.8) } else { much };
            return (much.min(1.3) + favorite) * lately(deed.last, now);
        }
        if !deed.finished {
            // Left partway, and weeks ago: it didn't hold them. One left at its end was watched.
            return match deed.part {
                2.0..70.0 if days.is_some_and(|days| days > 21.) => -0.6,
                70.0.. => 0.8,
                // A favorite they haven't watched says what they like too.
                _ if deed.favorite => 0.8,
                _ => 0.,
            };
        }
        let again = 0.4 * deed.plays.saturating_sub(1).min(2) as f32;
        (1. + again + favorite) * lately(deed.last, now)
    }

    /// Whether a film database has them down as the same.
    pub(crate) fn is(&self, show: bool, ids: &BTreeMap<String, String>) -> bool {
        self.show == show && ids.iter().any(|(name, id)| self.ids.get(name) == Some(id))
    }

    /// Adds what another list has of the same title.
    fn join(&mut self, other: &Self) {
        let (mine, theirs) = (&mut self.deed, &other.deed);
        mine.finished |= theirs.finished;
        mine.plays = mine.plays.max(theirs.plays);
        mine.episodes = mine.episodes.max(theirs.episodes);
        mine.favorite |= theirs.favorite;
        mine.dropped |= theirs.dropped;
        mine.rating = mine.rating.or(theirs.rating);
        mine.last = mine.last.max(theirs.last);
        for (name, id) in &other.ids {
            self.ids.entry(name.clone()).or_insert_with(|| id.clone());
        }
        if self.genres.is_empty() {
            self.genres.clone_from(&other.genres);
        }
        if self.people.is_empty() {
            self.people.clone_from(&other.people);
        }
        if self.overview.is_none() {
            self.overview.clone_from(&other.overview);
        }
        if self.leads.is_none() {
            self.leads.clone_from(&other.leads);
        }
    }
}

/// The ids that name one title in the databases both the server and Simkl know.
pub(crate) fn known_ids<'a>(ids: impl IntoIterator<Item = (&'a String, &'a String)>) -> BTreeMap<String, String> {
    ids.into_iter()
        .filter_map(|(name, id)| {
            let name = match name.to_lowercase().as_str() {
                "myanimelist" => "mal".to_owned(),
                name @ ("imdb" | "tmdb" | "tvdb" | "anidb" | "anilist" | "mal" | "kitsu") => name.to_owned(),
                _ => return None,
            };
            (!id.is_empty() && id != "0").then(|| (name, id.clone()))
        })
        .collect()
}

pub(crate) fn ids_of(item: &BaseItemDto) -> BTreeMap<String, String> {
    known_ids(&item.provider_ids)
}

fn seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|since| since.as_secs())
}

pub(crate) fn now() -> u64 {
    seconds(SystemTime::now()).unwrap_or(0)
}

impl Record {
    /// Brings the server's list up to date with `seen`, what it says was watched. `there` is what
    /// it has of the titles it didn't speak of; without an answer they're all kept as they were.
    fn learn(&mut self, seen: Vec<Title>, asked: &HashSet<String>, there: Option<&[Title]>) {
        if let Some(there) = there {
            self.server.retain_mut(|title| {
                if !asked.contains(&title.id) {
                    return true;
                }
                let Some(now) = there.iter().find(|now| now.id == title.id) else {
                    title.gone = true;
                    return true;
                };
                // A show stays: its episodes are deleted one by one, and take their marks along.
                if title.show {
                    title.deed.favorite = now.deed.favorite;
                    return title.deed.episodes > 0 || title.deed.favorite;
                }
                now.deed.finished || now.deed.favorite || now.deed.part > 0.
            });
        }
        for mut title in seen {
            // The same id, or the same title fetched again under another.
            let known = |old: &Title| old.id == title.id || (old.gone && old.is(title.show, &title.ids));
            if let Some(at) = self.server.iter().position(known) {
                let old = self.server.swap_remove(at);
                title.deed.last = title.deed.last.max(old.deed.last);
                title.deed.episodes = title.deed.episodes.max(old.deed.episodes);
                title.deed.plays = title.deed.plays.max(old.deed.plays);
            }
            self.server.push(title);
        }
        self.server
            .sort_by(|a, b| b.deed.last.cmp(&a.deed.last).then_with(|| a.id.cmp(&b.id)));
        self.server.truncate(MOST);
    }

    /// The titles of both lists, each once.
    pub(crate) fn all(&self) -> Vec<Title> {
        let mut all = self.server.clone();
        let mut at: HashMap<(bool, String), usize> = HashMap::new();
        let keys = |title: &Title| -> Vec<(bool, String)> {
            title
                .ids
                .iter()
                .map(|(name, id)| (title.show, format!("{name}:{id}")))
                .collect()
        };
        for (index, title) in all.iter().enumerate() {
            for key in keys(title) {
                at.entry(key).or_insert(index);
            }
        }
        for title in &self.simkl {
            let keys = keys(title);
            let index = match keys.iter().find_map(|key| at.get(key)) {
                Some(index) => {
                    all[*index].join(title);
                    *index
                }
                None => {
                    all.push(title.clone());
                    all.len() - 1
                }
            };
            for key in keys {
                at.entry(key).or_insert(index);
            }
        }
        all
    }

    /// How many titles it knows of that the server has no more.
    pub fn gone(&self) -> usize {
        self.server.iter().filter(|title| title.gone).count()
    }
}

fn path(account: &str) -> PathBuf {
    let file: String = account
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    crate::config::dir().join("watched").join(format!("{file}.json"))
}

async fn read(account: &str) -> Record {
    match tokio::fs::read(path(account)).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|err| {
            tracing::warn!("the record of what was watched can't be read, starting over: {err}");
            Record::default()
        }),
        Err(_) => Record::default(),
    }
}

async fn write(account: &str, record: &Record) {
    let path = path(account);
    let saved = async {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let part = path.with_extension("part");
        tokio::fs::write(&part, serde_json::to_vec(record)?).await?;
        tokio::fs::rename(&part, &path).await
    };
    if let Err(err) = saved.await {
        tracing::warn!("couldn't keep what was watched: {err}");
    }
}

/// The account's record as it's kept.
pub async fn load(account: &str) -> Record {
    let _one = RECORDS.lock().await;
    read(account).await
}

/// Changes the account's record.
pub(crate) async fn change<T>(account: &str, change: impl FnOnce(&mut Record) -> T) -> T {
    let _one = RECORDS.lock().await;
    let mut record = read(account).await;
    let result = change(&mut record);
    write(account, &record).await;
    result
}

/// Forgets the titles the server has no more. What it still has it'd only tell again.
pub async fn forget_gone(account: &str) {
    change(account, |record| record.server.retain(|title| !title.gone)).await;
}

/// Deletes the account's record, with the account.
pub fn delete(account: &str) {
    let _ = std::fs::remove_file(path(account));
}

/// How far back to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    All,
    /// What was watched just now, asked after each change.
    Latest,
}

/// Asks the server what was watched and keeps it.
pub async fn refresh(client: &Client, account: &str, back: Back) -> Record {
    let _one = RECORDS.lock().await;
    let mut record = read(account).await;
    let Some(seen) = ask(client, back).await else {
        return record;
    };
    // Those it didn't speak of: deleted, marked unwatched, or from too long ago to be told.
    let mut asked = HashSet::new();
    let mut there = Some(Vec::new());
    if back == Back::All {
        let spoken: HashSet<&str> = seen.iter().map(|title| title.id.as_str()).collect();
        let quiet: Vec<String> = record
            .server
            .iter()
            .filter(|title| !title.gone && !spoken.contains(title.id.as_str()))
            .map(|title| title.id.clone())
            .collect();
        for ids in quiet.chunks(IDS_AT_ONCE) {
            let query = ItemsQuery {
                recursive: true,
                ids: ids.to_vec(),
                ..Default::default()
            };
            match (client.items(&query).await, &mut there) {
                (Ok(found), Some(there)) => there.extend(found.items.iter().map(Title::of)),
                (Err(err), there) => {
                    tracing::warn!("couldn't check what's still on the server: {err}");
                    *there = None;
                    break;
                }
                _ => {}
            }
        }
        asked.extend(quiet);
    }
    record.learn(seen, &asked, there.as_deref());
    write(account, &record).await;
    record
}

/// What the server says was watched, `None` if it said nothing at all.
async fn ask(client: &Client, back: Back) -> Option<Vec<Title>> {
    let (films_back, episodes_back) = match back {
        Back::All => (300, 400),
        Back::Latest => (10, 30),
    };
    let films = |filter: ItemFilter, sort: ItemSortBy, limit: u32| ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie],
        recursive: true,
        filters: vec![filter],
        sort_by: vec![sort],
        sort_order: Some(SortOrder::Descending),
        fields: FIELDS.to_vec(),
        limit: Some(limit),
        ..Default::default()
    };
    let watched = films(ItemFilter::IsPlayed, ItemSortBy::DatePlayed, films_back);
    let started = films(ItemFilter::IsResumable, ItemSortBy::DatePlayed, 50.min(films_back));
    let favorites = ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        ..films(ItemFilter::IsFavorite, ItemSortBy::DateCreated, 200.min(films_back))
    };
    let episodes = ItemsQuery {
        include_item_types: vec![BaseItemKind::Episode],
        fields: Vec::new(),
        ..films(ItemFilter::IsPlayed, ItemSortBy::DatePlayed, episodes_back)
    };
    // Without some of the history the rest still counts.
    let history = async |query: ItemsQuery| {
        client
            .items(&query)
            .await
            .map(|result| result.items)
            .inspect_err(|err| tracing::warn!("couldn't load what was watched: {err}"))
            .ok()
    };
    let (watched, started, favorites, episodes) = tokio::join!(
        history(watched),
        history(started),
        history(favorites),
        history(episodes)
    );
    if watched.is_none() && episodes.is_none() {
        return None;
    }

    let mut shows: HashMap<String, (u32, Option<u64>)> = HashMap::new();
    for episode in episodes.iter().flatten() {
        if let Some(id) = &episode.series_id {
            let show = shows.entry(id.clone()).or_default();
            show.0 += 1;
            show.1 = show.1.max(Title::of(episode).deed.last);
        }
    }
    let mut most: Vec<(&String, u32)> = shows.iter().map(|(id, show)| (id, show.0)).collect();
    most.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let ids: Vec<String> = most.into_iter().take(SHOWS_SEEN).map(|(id, _)| id.clone()).collect();
    let series = match ids.is_empty() {
        true => None,
        false => {
            history(ItemsQuery {
                include_item_types: vec![BaseItemKind::Series],
                recursive: true,
                ids,
                fields: FIELDS.to_vec(),
                ..Default::default()
            })
            .await
        }
    };

    let mut known = HashSet::new();
    let items = [watched, started, series, favorites].into_iter().flatten().flatten();
    Some(
        items
            .filter(|item| known.insert(item.id.clone()))
            .map(|item| {
                let mut title = Title::of(&item);
                if let Some((episodes, last)) = shows.get(&item.id) {
                    title.deed.episodes = *episodes;
                    title.deed.last = title.deed.last.max(*last);
                }
                title
            })
            .collect(),
    )
}

/// How long to wait after something was watched for the server to have it down.
pub const SETTLE: Duration = Duration::from_secs(4);

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn film(id: &str, tmdb: &str) -> Title {
        Title {
            id: id.into(),
            name: id.into(),
            ids: BTreeMap::from([("tmdb".into(), tmdb.into())]),
            deed: Deed {
                finished: true,
                plays: 1,
                last: Some(NOW),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn show(id: &str, episodes: u32) -> Title {
        let mut show = film(id, id);
        show.show = true;
        show.deed.finished = false;
        show.deed.episodes = episodes;
        show
    }

    fn asked(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn names(record: &Record) -> Vec<&str> {
        let mut names: Vec<&str> = record.server.iter().map(|title| title.id.as_str()).collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn a_deleted_film_is_kept_and_one_marked_unwatched_goes() {
        let mut record = Record::default();
        record.learn(vec![film("deleted", "1"), film("unmarked", "2")], &asked(&[]), None);
        let mut unmarked = film("unmarked", "2");
        unmarked.deed = Deed::default();
        record.learn(vec![], &asked(&["deleted", "unmarked"]), Some(&[unmarked]));
        assert_eq!(names(&record), ["deleted"]);
        assert_eq!(record.gone(), 1);
        assert!(record.server[0].liking(NOW) > 0.9);
    }

    #[test]
    fn without_an_answer_nothing_is_dropped() {
        let mut record = Record::default();
        record.learn(vec![film("a", "1")], &asked(&[]), None);
        record.learn(vec![], &asked(&["a"]), None);
        assert_eq!(names(&record), ["a"]);
        assert_eq!(record.gone(), 0);
    }

    #[test]
    fn a_show_whose_episodes_are_deleted_as_watched_counts_them_all() {
        let mut record = Record::default();
        record.learn(vec![show("s", 9)], &asked(&[]), None);
        record.learn(vec![show("s", 2)], &asked(&[]), None);
        assert_eq!(record.server[0].deed.episodes, 9);
        // None left, but the show's folder still there.
        record.learn(vec![], &asked(&["s"]), Some(&[show("s", 0)]));
        assert_eq!(names(&record), ["s"]);
    }

    #[test]
    fn a_film_fetched_again_is_the_same_one() {
        let mut record = Record::default();
        record.learn(vec![film("old", "7")], &asked(&[]), None);
        record.learn(vec![], &asked(&["old"]), Some(&[]));
        record.learn(vec![film("new", "7")], &asked(&[]), None);
        assert_eq!(names(&record), ["new"]);
        assert_eq!(record.gone(), 0);
    }

    #[test]
    fn simkls_word_on_a_title_joins_the_servers() {
        let mut rated = film("simkl:1", "1");
        rated.deed.rating = Some(2);
        // The same number in another database, or for a show, is another title.
        let mut other = film("simkl:2", "9");
        other.ids = BTreeMap::from([("tvdb".into(), "1".into())]);
        let series = show("1", 5);
        let record = Record {
            server: vec![film("a", "1")],
            simkl: vec![rated, other, series],
            ..Default::default()
        };
        let all = record.all();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].id, "a");
        assert!(
            all[0].liking(NOW) < 0.,
            "their low rating counts over having finished it"
        );
    }

    #[test]
    fn what_was_given_up_counts_against() {
        let mut left = film("a", "1");
        left.deed = Deed {
            part: 30.,
            last: Some(NOW - 40 * 86_400),
            ..Default::default()
        };
        assert!(left.liking(NOW) < 0.);
        left.deed.last = Some(NOW);
        assert_eq!(left.liking(NOW), 0.);
        let mut dropped = show("b", 12);
        dropped.deed.dropped = true;
        assert!(dropped.liking(NOW) < 0.);
    }
}
