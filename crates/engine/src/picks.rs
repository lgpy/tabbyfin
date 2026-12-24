//! *Pick for me*: which of the films not watched yet this user would like, and why.
//!
//! It goes by what they did: the films and shows they finished, watched again, made favorites or
//! left halfway. Each unwatched film is compared with those by genre, theme (the server's tags),
//! who made it and who's in it, its synopsis, its years and its language, where what few titles
//! share counts for more. All of it is worked out here from the user's own server; nobody else
//! is asked.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use jellyfin::models::{BaseItemDto, BaseItemKind, ItemField, ItemFilter, ItemSortBy};
use jellyfin::{Client, ItemsQuery, SortOrder};
use tabbyfin_i18n::tr;

/// The most films it chooses among: of a bigger library, another sample each time.
const CANDIDATES: u32 = 600;
/// How far back it looks, in films and in episodes.
const FILMS_SEEN: u32 = 300;
const EPISODES_SEEN: u32 = 400;
const SHOWS_SEEN: usize = 60;
/// The most films dealt, one after another.
const DECK: usize = 60;
const FIELDS: &[ItemField] = &[
    ItemField::Overview,
    ItemField::Genres,
    ItemField::Tags,
    ItemField::People,
    ItemField::DateCreated,
    ItemField::CanDownload,
];
const DAY: f32 = 86_400.;

/// What a film can be asked to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mood {
    Any,
    Funny,
    Tense,
    Cosy,
    Strange,
    Cry,
}

impl Mood {
    pub const ALL: [Self; 6] = [
        Self::Any,
        Self::Funny,
        Self::Tense,
        Self::Cosy,
        Self::Strange,
        Self::Cry,
    ];

    /// What speaks for it and against it, by genre. The server names genres in its own language.
    fn genres(self) -> &'static [(Genre, f32)] {
        use Genre::*;
        match self {
            Self::Any => &[],
            Self::Funny => &[(Comedy, 0.7), (Horror, -0.3), (War, -0.2)],
            Self::Tense => &[
                (Thriller, 0.6),
                (Horror, 0.5),
                (Mystery, 0.35),
                (Crime, 0.3),
                (Comedy, -0.3),
                (Family, -0.4),
            ],
            Self::Cosy => &[
                (Family, 0.5),
                (Romance, 0.4),
                (Animation, 0.3),
                (Comedy, 0.2),
                (Music, 0.2),
                (Horror, -0.8),
                (Thriller, -0.5),
                (War, -0.5),
                (Crime, -0.3),
            ],
            Self::Strange => &[(ScienceFiction, 0.5), (Fantasy, 0.5), (Mystery, 0.2), (Family, -0.2)],
            Self::Cry => &[
                (Drama, 0.4),
                (Romance, 0.2),
                (War, 0.15),
                (Comedy, -0.25),
                (Action, -0.25),
                (Horror, -0.4),
            ],
        }
    }

    /// The themes that speak for it: parts of the tags film databases use, which are in English.
    fn themes(self) -> &'static [&'static str] {
        match self {
            Self::Any => &[],
            Self::Funny => &[
                "comedy",
                "parody",
                "satire",
                "spoof",
                "slapstick",
                "buddy",
                "prank",
                "absurd",
            ],
            Self::Tense => &[
                "suspense",
                "serial killer",
                "psychological",
                "kidnap",
                "heist",
                "survival",
                "revenge",
                "murder",
                "hostage",
                "stalker",
                "conspiracy",
            ],
            Self::Cosy => &[
                "feel good",
                "feel-good",
                "friendship",
                "christmas",
                "holiday",
                "small town",
                "wedding",
                "cooking",
                "falling in love",
                "hopeful",
                "comforting",
            ],
            Self::Strange => &[
                "surreal",
                "dream",
                "time travel",
                "time loop",
                "parallel",
                "alternate",
                "dystopia",
                "supernatural",
                "experimental",
                "absurd",
                "alien",
                "simulation",
                "cult",
            ],
            Self::Cry => &[
                "grief",
                "loss of",
                "death of",
                "dying",
                "terminal",
                "cancer",
                "illness",
                "traged",
                "tragic",
                "suicide",
                "addiction",
                "orphan",
                "heartbreak",
                "melanchol",
                "depression",
                "based on true story",
                "father son",
                "mother daughter",
            ],
        }
    }

    /// How well a film suits it, 0 to 1; `None` when it doesn't.
    fn fit(self, film: &BaseItemDto) -> Option<f32> {
        if self == Self::Any {
            return Some(0.);
        }
        let kinds: HashSet<Genre> = film.genres.iter().filter_map(|name| Genre::of(name)).collect();
        let by_genre: f32 = self
            .genres()
            .iter()
            .filter(|(genre, _)| kinds.contains(genre))
            .map(|(_, weight)| weight)
            .sum();
        let tags: Vec<String> = film.tags.iter().map(|tag| tag.to_lowercase()).collect();
        let themes = self
            .themes()
            .iter()
            .filter(|theme| tags.iter().any(|tag| tag.contains(**theme)))
            .count();
        let fit = by_genre + (themes as f32 * 0.2).min(0.5);
        // With no themes known the genre has to do.
        let enough = if tags.is_empty() { 0.4 } else { 0.5 };
        (fit >= enough - 0.001).then(|| fit.min(1.))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Genre {
    Action,
    Animation,
    Comedy,
    Crime,
    Drama,
    Family,
    Fantasy,
    Horror,
    Music,
    Mystery,
    Romance,
    ScienceFiction,
    Thriller,
    War,
}

impl Genre {
    fn of(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "action" | "acción" | "ação" => Self::Action,
            "animation" | "anime" | "animación" | "animação" => Self::Animation,
            "comedy" | "comedia" | "comédia" => Self::Comedy,
            "crime" | "crimen" => Self::Crime,
            "drama" => Self::Drama,
            "family" | "children" | "familia" | "família" => Self::Family,
            "fantasy" | "fantasía" | "fantasia" => Self::Fantasy,
            "horror" | "terror" => Self::Horror,
            "music" | "musical" | "música" => Self::Music,
            "mystery" | "misterio" | "mistério" => Self::Mystery,
            "romance" => Self::Romance,
            "science fiction" | "sci-fi" | "ciencia ficción" | "ficção científica" | "ficção cientifica" => {
                Self::ScienceFiction
            }
            "thriller" | "suspense" | "suspenso" => Self::Thriller,
            "war" | "bélica" | "guerra" => Self::War,
            _ => return None,
        })
    }
}

/// A film to offer, and what to say of the choice.
#[derive(Debug, Clone)]
pub struct Pick<'a> {
    pub film: &'a BaseItemDto,
    pub why: Option<String>,
}

/// The unwatched films, ranked for the user.
#[derive(Debug, Default)]
pub struct Picks {
    films: Vec<Ranked>,
    seen: Vec<BaseItemDto>,
    /// The genres the user watches most, with how much of what they watch each is in.
    top_genres: Vec<(String, f32)>,
    /// What a film has to be rated to be among the best of them: the best tenth, and good.
    best: f32,
}

#[derive(Debug)]
struct Ranked {
    item: BaseItemDto,
    traits: Traits,
    score: f32,
    /// What they liked that's most like it: which of `seen`, and how alike.
    near: Vec<(usize, f32)>,
}

/// The user's history with one title.
#[derive(Debug, Clone)]
pub struct Seen {
    pub item: BaseItemDto,
    /// How much it says they like what's like it: 1 for a film watched once lately, below 0 for
    /// one they left.
    pub liking: f32,
}

/// Asks the server for the unwatched films and the user's history, and ranks the first by the
/// second. `passed` is when each film was last waved away here, in seconds since 1970.
pub async fn load(client: Client, passed: HashMap<String, u64>) -> jellyfin::Result<Picks> {
    let films = |filters: Vec<ItemFilter>, sort: ItemSortBy, limit: u32| ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie],
        recursive: true,
        filters,
        sort_by: vec![sort],
        sort_order: Some(SortOrder::Descending),
        fields: FIELDS.to_vec(),
        limit: Some(limit),
        ..Default::default()
    };
    let unwatched = films(vec![ItemFilter::IsUnplayed], ItemSortBy::Random, CANDIDATES);
    let watched = films(vec![ItemFilter::IsPlayed], ItemSortBy::DatePlayed, FILMS_SEEN);
    let started = films(vec![ItemFilter::IsResumable], ItemSortBy::DatePlayed, 50);
    let favorites = ItemsQuery {
        include_item_types: vec![BaseItemKind::Movie, BaseItemKind::Series],
        ..films(vec![ItemFilter::IsFavorite], ItemSortBy::DateCreated, 200)
    };
    let episodes = ItemsQuery {
        include_item_types: vec![BaseItemKind::Episode],
        fields: Vec::new(),
        ..films(vec![ItemFilter::IsPlayed], ItemSortBy::DatePlayed, EPISODES_SEEN)
    };
    // Without some of the history it still chooses, only less well.
    let history = async |query: ItemsQuery| {
        client
            .items(&query)
            .await
            .map(|result| result.items)
            .inspect_err(|err| tracing::warn!("couldn't load what was watched, to pick by: {err}"))
            .unwrap_or_default()
    };
    let (unwatched, watched, started, favorites, episodes) = tokio::join!(
        client.items(&unwatched),
        history(watched),
        history(started),
        history(favorites),
        history(episodes),
    );
    let unwatched = unwatched?.items;

    let mut shows: HashMap<String, (u32, Option<SystemTime>)> = HashMap::new();
    for episode in &episodes {
        if let Some(id) = &episode.series_id {
            let show = shows.entry(id.clone()).or_default();
            show.0 += 1;
            show.1 = show.1.max(last_played(episode));
        }
    }
    let mut most: Vec<(&String, u32)> = shows.iter().map(|(id, show)| (id, show.0)).collect();
    most.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let ids: Vec<String> = most.into_iter().take(SHOWS_SEEN).map(|(id, _)| id.clone()).collect();
    let series = match ids.is_empty() {
        true => Vec::new(),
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

    let now = SystemTime::now();
    let mut seen: Vec<Seen> = Vec::new();
    let mut known = HashSet::new();
    let films = watched
        .into_iter()
        .chain(started)
        .map(|film| (liking_of_film(&film, now), film));
    let series = series.into_iter().map(|show| {
        let (count, last) = shows.get(&show.id).copied().unwrap_or_default();
        (liking_of_show(&show, count, last, now), show)
    });
    // A favorite they haven't watched says what they like too.
    let favorites = favorites.into_iter().map(|item| (0.8, item));
    for (liking, item) in films.chain(series).chain(favorites) {
        if liking != 0. && known.insert(item.id.clone()) {
            seen.push(Seen { item, liking });
        }
    }
    let seed = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(1, |since| since.as_nanos() as u64);
    Ok(Picks::rank(unwatched, seen, &passed, now, Some(seed)))
}

fn last_played(item: &BaseItemDto) -> Option<SystemTime> {
    jellyfin::time::parse_utc(item.user_data.as_ref()?.last_played_date.as_deref()?)
}

/// How long ago, in days.
fn days_since(then: SystemTime, now: SystemTime) -> f32 {
    now.duration_since(then).unwrap_or(Duration::ZERO).as_secs_f32() / DAY
}

/// Tastes move: what was watched a year ago counts for half as much more as what was just now, and
/// never for less than 0.4.
fn lately(then: Option<SystemTime>, now: SystemTime) -> f32 {
    let days = then.map_or(365., |then| days_since(then, now));
    0.4 + 0.6 * 0.5_f32.powf(days / 365.)
}

fn liking_of_film(film: &BaseItemDto, now: SystemTime) -> f32 {
    let Some(data) = &film.user_data else { return 0. };
    let last = last_played(film);
    if !data.played {
        // Left partway, and weeks ago: it didn't hold them. One left at its end was watched.
        let left = data.played_percentage.unwrap_or(0.);
        let long_ago = last.is_some_and(|then| days_since(then, now) > 21.);
        return match left {
            2.0..70.0 if long_ago => -0.6,
            70.0.. => 0.8,
            _ => 0.,
        };
    }
    let again = 0.4 * data.play_count.saturating_sub(1).min(2) as f32;
    (1. + again + if data.is_favorite { 1. } else { 0. }) * lately(last, now)
}

fn liking_of_show(show: &BaseItemDto, episodes: u32, last: Option<SystemTime>, now: SystemTime) -> f32 {
    let favorite = show.user_data.as_ref().is_some_and(|data| data.is_favorite);
    // An episode or two and never again: tried, and left.
    if episodes <= 2 && !favorite && last.is_some_and(|then| days_since(then, now) > 45.) {
        return -0.3;
    }
    let much = ((1 + episodes) as f32).ln() / 11_f32.ln();
    (much.min(1.3) + if favorite { 1. } else { 0. }) * lately(last, now)
}

/// What a title is, as weights over things titles share, each list of length 1 and by key.
#[derive(Debug, Clone, Default)]
struct Traits {
    genres: Weights,
    tags: Weights,
    people: Weights,
    words: Weights,
    year: Option<i32>,
    language: Option<String>,
}

type Weights = Vec<(u64, f32)>;

/// How much each way of being alike counts. They add up to 1.
const GENRES: f32 = 0.27;
const TAGS: f32 = 0.28;
const PEOPLE: f32 = 0.24;
const WORDS: f32 = 0.09;
const YEARS: f32 = 0.07;
const LANGUAGE: f32 = 0.05;

impl Traits {
    /// How alike two titles are, 0 to 1.
    fn like(&self, other: &Self) -> f32 {
        let years = match (self.year, other.year) {
            (Some(a), Some(b)) => (-(a - b).abs() as f32 / 10.).exp(),
            _ => 0.,
        };
        let language = self.language.is_some() && self.language == other.language;
        GENRES * dot(&self.genres, &other.genres)
            + TAGS * dot(&self.tags, &other.tags)
            + PEOPLE * dot(&self.people, &other.people)
            + WORDS * dot(&self.words, &other.words)
            + YEARS * years
            + if language { LANGUAGE } else { 0. }
    }
}

fn dot(a: &Weights, b: &Weights) -> f32 {
    let (mut i, mut j, mut sum) = (0, 0, 0.);
    while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
        match x.0.cmp(&y.0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                sum += x.1 * y.1;
                i += 1;
                j += 1;
            }
        }
    }
    sum
}

fn unit(mut weights: Weights) -> Weights {
    weights.sort_unstable_by_key(|(key, _)| *key);
    weights.dedup_by(|b, a| {
        let same = a.0 == b.0;
        if same {
            a.1 += b.1;
        }
        same
    });
    let length = weights.iter().map(|(_, w)| w * w).sum::<f32>().sqrt();
    if length > 0. {
        weights.iter_mut().for_each(|(_, w)| *w /= length);
    }
    weights
}

/// The titles' lists of `what`, where a value few of them have weighs more. One that nobody else
/// has is left out, unless `alone` keeps it: it can't make two alike.
fn weigh(lists: &[Vec<(String, f32)>], most: f32, alone: bool) -> Vec<Weights> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let key = |text: &str| {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        hasher.finish()
    };
    let mut having: HashMap<u64, u32> = HashMap::new();
    for list in lists {
        let keys: HashSet<u64> = list.iter().map(|(text, _)| key(text)).collect();
        keys.into_iter().for_each(|key| *having.entry(key).or_default() += 1);
    }
    let all = lists.len() as f32;
    lists
        .iter()
        .map(|list| {
            unit(
                list.iter()
                    .filter_map(|(text, weight)| {
                        let key = key(text);
                        let having = having[&key] as f32;
                        let counts = having / all <= most && (alone || having > 1.);
                        counts.then(|| (key, weight * (((1. + all) / (1. + having)).ln() + 0.15)))
                    })
                    .collect(),
            )
        })
        .collect()
}

fn people_of(item: &BaseItemDto) -> Vec<(String, f32)> {
    let mut billed = 0;
    item.people
        .iter()
        .filter_map(|person| {
            let weight = match person.kind.as_deref()? {
                "Director" | "Creator" => 2.,
                "Writer" => 1.,
                "Actor" if billed < 8 => {
                    billed += 1;
                    1.2 / (1. + 0.15 * billed as f32)
                }
                _ => return None,
            };
            Some((person.id.clone(), weight))
        })
        .collect()
}

fn words_of(item: &BaseItemDto) -> Vec<(String, f32)> {
    let words: HashSet<String> = item
        .overview
        .iter()
        .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| word.chars().count() >= 4)
        .map(str::to_lowercase)
        .collect();
    words.into_iter().map(|word| (word, 1.)).collect()
}

fn traits_of(items: &[&BaseItemDto]) -> Vec<Traits> {
    let list = |of: &dyn Fn(&BaseItemDto) -> Vec<(String, f32)>| items.iter().map(|item| of(item)).collect::<Vec<_>>();
    let named = |names: &[String]| names.iter().map(|name| (name.to_lowercase(), 1.)).collect::<Vec<_>>();
    let genres = weigh(&list(&|item| named(&item.genres)), 1., true);
    let tags = weigh(&list(&|item| named(&item.tags)), 0.6, false);
    let people = weigh(&list(&people_of), 1., true);
    let words = weigh(&list(&words_of), 0.15, false);
    let lists = genres.into_iter().zip(tags).zip(people.into_iter().zip(words));
    items
        .iter()
        .zip(lists)
        .map(|(item, ((genres, tags), (people, words)))| Traits {
            genres,
            tags,
            people,
            words,
            year: item.production_year,
            language: item.original_language.clone(),
        })
        .collect()
}

/// Where each of `values` stands among them: 0 is the middle one, 1 a deviation above.
fn standing(values: &[f32]) -> Vec<f32> {
    let count = values.len().max(1) as f32;
    let mean = values.iter().sum::<f32>() / count;
    let spread = (values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / count).sqrt();
    if spread < 1e-4 {
        return vec![0.; values.len()];
    }
    values.iter().map(|v| ((v - mean) / spread).clamp(-2.5, 2.5)).collect()
}

/// The middle direction of the titles' traits, each by its weight.
fn middle<'a>(of: impl Iterator<Item = (&'a Weights, f32)>) -> Weights {
    unit(
        of.flat_map(|(weights, by)| weights.iter().map(move |(key, w)| (*key, w * by)))
            .collect(),
    )
}

/// A name without its article, up to its colon and its number: "The Matrix: Reloaded" is a matrix.
fn saga(name: &str) -> String {
    let name = name.to_lowercase();
    let name = name.split([':', '–']).next().unwrap_or_default();
    name.split_whitespace()
        .filter(|word| !matches!(*word, "the" | "a" | "an" | "part" | "chapter" | "vol." | "volume"))
        .enumerate()
        .filter(|(at, word)| {
            *at == 0 || !(word.len() <= 2 && word.chars().all(|c| c.is_ascii_digit() || "ivx".contains(c)))
        })
        .map(|(_, word)| word)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A small repeatable source of chance.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1_u64 << 24) as f32
    }

    /// Around 0, mostly within 1 of it.
    fn about(&mut self) -> f32 {
        (self.next() + self.next() + self.next() - 1.5) * 2.
    }
}

impl Picks {
    /// Ranks `films` by what `seen` says. A `seed` varies the order a little, so that the same
    /// evening's second try isn't the first one's.
    pub fn rank(
        films: Vec<BaseItemDto>,
        seen: Vec<Seen>,
        passed: &HashMap<String, u64>,
        now: SystemTime,
        seed: Option<u64>,
    ) -> Self {
        // One that's under way is on Home already.
        let films: Vec<BaseItemDto> = films
            .into_iter()
            .filter(|film| {
                let data = film.user_data.as_ref();
                film.run_time_ticks.is_some()
                    && !data.is_some_and(|data| data.played || data.played_percentage.unwrap_or(0.) > 2.)
            })
            .collect();
        let items: Vec<&BaseItemDto> = films.iter().chain(seen.iter().map(|seen| &seen.item)).collect();
        let mut traits = traits_of(&items);
        let seen_traits = traits.split_off(films.len());

        // The taste as a whole, against what the library has anyway.
        let liked = || seen.iter().zip(&seen_traits).filter(|(seen, _)| seen.liking > 0.);
        let taste = |of: fn(&Traits) -> &Weights| {
            (
                middle(liked().map(|(seen, traits)| (of(traits), seen.liking))),
                middle(traits.iter().map(|traits| (of(traits), 1.))),
            )
        };
        let tastes = [
            (0.5, taste(|t| &t.genres), (|t| &t.genres) as fn(&Traits) -> &Weights),
            (0.35, taste(|t| &t.tags), |t| &t.tags),
            (0.15, taste(|t| &t.people), |t| &t.people),
        ];
        let sagas: HashSet<String> = liked().map(|(seen, _)| saga(&seen.item.name)).collect();

        let mut near = Vec::with_capacity(films.len());
        let (mut close, mut overall, mut rated) = (Vec::new(), Vec::new(), Vec::new());
        let mut away = Vec::new();
        for (film, own) in films.iter().zip(&traits) {
            let mut alike: Vec<(usize, f32, f32)> = Vec::new();
            let mut off = 0_f32;
            for (at, (seen, theirs)) in seen.iter().zip(&seen_traits).enumerate() {
                if seen.item.id == film.id {
                    continue;
                }
                let like = own.like(theirs);
                if seen.liking > 0. {
                    alike.push((at, like, like * seen.liking));
                } else {
                    off = off.max(like * -seen.liking);
                }
            }
            alike.sort_by(|a, b| b.2.total_cmp(&a.2));
            alike.truncate(5);
            // A few it's very like say more than many it's a bit like.
            const BY: [f32; 5] = [1., 0.7, 0.5, 0.35, 0.25];
            close.push(alike.iter().zip(BY).map(|((.., worth), by)| worth * by).sum::<f32>());
            away.push(off);
            overall.push(
                tastes
                    .iter()
                    .map(|(by, (theirs, all), of)| by * (dot(of(own), theirs) - 0.6 * dot(of(own), all)))
                    .sum(),
            );
            // Unrated isn't bad: it's unknown.
            rated.push(film.community_rating.filter(|r| *r > 0.).unwrap_or(6.2).clamp(4., 8.5));
            near.push(alike.into_iter().map(|(at, like, _)| (at, like)).collect::<Vec<_>>());
        }
        let mut ratings: Vec<f32> = films.iter().filter_map(|film| film.community_rating).collect();
        ratings.sort_by(|a, b| b.total_cmp(a));
        let best = ratings.get(ratings.len() / 10).copied().unwrap_or(10.).max(7.8);
        let (close, overall, rated) = (standing(&close), standing(&overall), standing(&rated));

        // With little history the ratings lead.
        let count = liked().count() as f32;
        let sure = count / (count + 5.);
        let mut chance = seed.map(Chance);
        let secs = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let films: Vec<Ranked> = films
            .into_iter()
            .zip(traits)
            .zip(near)
            .enumerate()
            .map(|(at, ((item, traits), near))| {
                let mut score = sure * (0.95 * close[at] + 0.7 * overall[at]) + (1.2 - 0.9 * sure) * rated[at];
                score -= 2.5 * away[at];
                if item.user_data.as_ref().is_some_and(|data| data.is_favorite) {
                    score += 1.6;
                }
                let added = item.date_created.as_deref().and_then(jellyfin::time::parse_utc);
                if added.is_some_and(|then| days_since(then, now) < 30.) {
                    score += 0.25;
                }
                // The second of something is for who has seen the first.
                if item.tags.iter().any(|tag| tag.eq_ignore_ascii_case("sequel")) {
                    score += if sagas.contains(&saga(&item.name)) { 0.8 } else { -0.9 };
                }
                // "Not this one" is about tonight, and wears off.
                if let Some(then) = passed.get(&item.id) {
                    score -= 1.6 * 0.5_f32.powf(secs.saturating_sub(*then) as f32 / DAY / 6.);
                }
                if let Some(chance) = &mut chance {
                    score += 0.35 * chance.about();
                }
                Ranked {
                    item,
                    traits,
                    score,
                    near,
                }
            })
            .collect();

        let total: f32 = liked().map(|(seen, _)| seen.liking).sum();
        let mut genres: HashMap<String, f32> = HashMap::new();
        for (seen, _) in liked() {
            for genre in &seen.item.genres {
                *genres.entry(genre.clone()).or_default() += seen.liking / total;
            }
        }
        let mut top_genres: Vec<(String, f32)> = genres.into_iter().collect();
        top_genres.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        top_genres.truncate(4);
        Self {
            films,
            seen: seen.into_iter().map(|seen| seen.item).collect(),
            top_genres,
            best,
        }
    }

    pub fn films(&self) -> impl Iterator<Item = &BaseItemDto> {
        self.films.iter().map(|film| &film.item)
    }

    /// The moods there's a film for.
    pub fn moods(&self) -> Vec<Mood> {
        Mood::ALL
            .into_iter()
            .filter(|mood| *mood == Mood::Any || self.films().any(|film| mood.fit(film).is_some()))
            .collect()
    }

    fn fitting(&self, mood: Mood, room: Duration) -> impl Iterator<Item = (&Ranked, f32)> {
        self.films.iter().filter_map(move |film| {
            let long = Duration::from_nanos(film.item.run_time_ticks?.0.max(0) as u64 * 100);
            let fit = mood.fit(&film.item)?;
            (long <= room).then_some((film, fit))
        })
    }

    /// How many films suit `mood` and are over within `room`.
    pub fn count(&self, mood: Mood, room: Duration) -> usize {
        self.fitting(mood, room).count()
    }

    /// The films that suit `mood` and are over within `room`, the best for the user first, each
    /// unlike the few before it.
    pub fn deal(&self, mood: Mood, room: Duration) -> Vec<Pick<'_>> {
        let mut left: Vec<(&Ranked, f32)> = self
            .fitting(mood, room)
            .map(|(film, fit)| (film, film.score + 1.2 * fit))
            .collect();
        let mut dealt: Vec<&Ranked> = Vec::new();
        let mut told: Vec<usize> = Vec::new();
        let mut picks = Vec::new();
        while dealt.len() < DECK && !left.is_empty() {
            let last = &dealt[dealt.len().saturating_sub(3)..];
            let worth = |(film, score): &(&Ranked, f32)| {
                let like = last.iter().map(|one| film.traits.like(&one.traits)).fold(0., f32::max);
                score - 1.8 * like
            };
            let best = left
                .iter()
                .enumerate()
                .map(|(at, film)| (at, worth(film)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(0, |(at, _)| at);
            let (film, _) = left.swap_remove(best);
            picks.push(Pick {
                film: &film.item,
                why: self.why(film, &mut told),
            });
            dealt.push(film);
        }
        picks
    }

    /// The best reason there is for a film, if there's a good one. `told` is the titles the last
    /// ones were put down to: not the same one each time.
    fn why(&self, film: &Ranked, told: &mut Vec<usize>) -> Option<String> {
        if film.item.user_data.as_ref().is_some_and(|data| data.is_favorite) {
            return Some(tr!("pick-why-favorite"));
        }
        let recent = told[told.len().saturating_sub(4)..].to_vec();
        let fresh = || film.near.iter().filter(|(at, _)| !recent.contains(at));
        let watched = |at: usize| {
            let item = &self.seen[at];
            item.kind == BaseItemKind::Series || item.user_data.as_ref().is_some_and(|data| data.played)
        };
        for (at, _) in fresh().filter(|(at, _)| watched(*at)) {
            let theirs = &self.seen[*at];
            if let Some(name) = shared(&film.item, theirs, "Director", 3) {
                told.push(*at);
                return Some(tr!("pick-why-director", name = name, title = theirs.name.clone()));
            }
        }
        for (at, _) in fresh().filter(|(at, _)| watched(*at)) {
            let theirs = &self.seen[*at];
            if let Some(name) = shared(&film.item, theirs, "Actor", 4) {
                told.push(*at);
                return Some(tr!("pick-why-actor", name = name, title = theirs.name.clone()));
            }
        }
        if let Some((at, _)) = fresh().find(|(at, like)| *like >= 0.15 && watched(*at)) {
            told.push(*at);
            return Some(tr!("pick-why-like", title = self.seen[*at].name.clone()));
        }
        if film.item.community_rating.is_some_and(|rating| rating >= self.best) {
            return Some(tr!("pick-why-rated"));
        }
        self.top_genres
            .iter()
            .find(|(genre, share)| *share >= 0.3 && film.item.genres.contains(genre))
            .map(|(genre, _)| tr!("pick-why-genre", genre = genre.clone()))
    }
}

/// Someone who did `job` on both, among the first `most` who did.
fn shared(film: &BaseItemDto, other: &BaseItemDto, job: &str, most: usize) -> Option<String> {
    let of = |item: &BaseItemDto| {
        item.people
            .iter()
            .filter(|person| person.kind.as_deref() == Some(job))
            .take(most)
            .map(|person| (person.id.clone(), person.name.clone()))
            .collect::<Vec<_>>()
    };
    let theirs = of(other);
    of(film)
        .into_iter()
        .find(|(id, _)| theirs.iter().any(|(other, _)| other == id))
        .map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use jellyfin::models::{BaseItemPerson, UserItemDataDto};

    use super::*;

    const HOUR: u64 = 3600;

    fn film(name: &str, genres: &[&str], tags: &[&str], people: &[(&str, &str)]) -> BaseItemDto {
        BaseItemDto {
            id: name.to_lowercase(),
            name: name.into(),
            kind: BaseItemKind::Movie,
            genres: genres.iter().map(|g| (*g).to_owned()).collect(),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            people: people
                .iter()
                .map(|(name, job)| BaseItemPerson {
                    id: (*name).into(),
                    name: (*name).into(),
                    role: None,
                    kind: Some((*job).into()),
                    primary_image_tag: None,
                })
                .collect(),
            production_year: Some(2010),
            community_rating: Some(7.),
            run_time_ticks: Some(jellyfin::Ticks(100 * 60 * 10_000_000)),
            user_data: Some(UserItemDataDto::default()),
            ..Default::default()
        }
    }

    fn seen(mut item: BaseItemDto, liking: f32) -> Seen {
        item.user_data = Some(UserItemDataDto {
            played: true,
            ..Default::default()
        });
        Seen { item, liking }
    }

    fn library() -> Vec<BaseItemDto> {
        vec![
            film("Rom", &["Romance", "Comedy"], &["wedding"], &[("Ann", "Actor")]),
            film(
                "Space",
                &["Science Fiction"],
                &["space", "time travel"],
                &[("Nolan", "Director")],
            ),
            film(
                "Robots",
                &["Science Fiction", "Action"],
                &["space", "robot"],
                &[("Bo", "Actor")],
            ),
            film("Farm", &["Documentary"], &["farm"], &[("Cy", "Director")]),
            film("Weepie", &["Drama"], &["grief", "cancer"], &[("Di", "Actor")]),
        ]
    }

    fn names(picks: &[Pick<'_>]) -> Vec<String> {
        picks.iter().map(|pick| pick.film.name.clone()).collect()
    }

    fn rank(films: Vec<BaseItemDto>, history: Vec<Seen>) -> Picks {
        Picks::rank(films, history, &HashMap::new(), SystemTime::now(), None)
    }

    const EVENING: Duration = Duration::from_secs(5 * HOUR);

    #[test]
    fn what_was_liked_leads_and_says_so() {
        let old = film(
            "Dreams",
            &["Science Fiction"],
            &["time travel", "dream"],
            &[("Nolan", "Director")],
        );
        let picks = rank(
            library(),
            vec![
                seen(old, 2.),
                seen(film("Ships", &["Science Fiction"], &["space"], &[]), 1.),
            ],
        );
        let dealt = picks.deal(Mood::Any, EVENING);
        assert_eq!(dealt.len(), 5);
        assert_eq!(dealt[0].film.name, "Space");
        let why = dealt[0].why.as_deref().unwrap();
        assert!(why.contains("Nolan") && why.contains("Dreams"), "{why}");
    }

    #[test]
    fn what_was_left_halfway_counts_against_its_like() {
        let left = film(
            "Dull",
            &["Science Fiction", "Action"],
            &["space", "robot"],
            &[("Bo", "Actor")],
        );
        let liked = film("Ships", &["Science Fiction"], &["space"], &[]);
        let dealt = |liking| {
            let picks = rank(
                library(),
                vec![
                    seen(liked.clone(), 1.),
                    Seen {
                        item: left.clone(),
                        liking,
                    },
                ],
            );
            names(&picks.deal(Mood::Any, EVENING))
                .iter()
                .position(|name| name == "Robots")
                .unwrap()
        };
        assert!(dealt(-0.6) > dealt(1.));
    }

    #[test]
    fn moods_go_by_theme_as_well_as_genre() {
        let picks = rank(library(), Vec::new());
        assert_eq!(names(&picks.deal(Mood::Cry, EVENING)), ["Weepie"]);
        assert_eq!(names(&picks.deal(Mood::Funny, EVENING)), ["Rom"]);
        assert_eq!(picks.count(Mood::Strange, EVENING), 2);
        assert!(!picks.moods().contains(&Mood::Tense));
        let plain = film("Talk", &["Drama"], &["office"], &[]);
        assert_eq!(Mood::Cry.fit(&plain), None);
    }

    #[test]
    fn only_what_is_over_in_time_is_dealt() {
        let mut long = film("Epic", &["Drama"], &[], &[]);
        long.run_time_ticks = Some(jellyfin::Ticks(200 * 60 * 10_000_000));
        let picks = rank(vec![long, film("Short", &["Drama"], &[], &[])], Vec::new());
        assert_eq!(names(&picks.deal(Mood::Any, Duration::from_secs(2 * HOUR))), ["Short"]);
    }

    #[test]
    fn waved_away_films_come_back_later() {
        let now = SystemTime::now();
        let secs = now.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        let films = || vec![film("One", &["Drama"], &[], &[]), film("Two", &["Comedy"], &[], &[])];
        let first = |days: u64| {
            let passed = HashMap::from([("one".to_owned(), secs - days * 86_400)]);
            let mut films = films();
            films[0].community_rating = Some(7.5);
            names(&Picks::rank(films, Vec::new(), &passed, now, None).deal(Mood::Any, EVENING))[0].clone()
        };
        assert_eq!(first(60), "One");
        let passed = HashMap::from([("one".to_owned(), secs)]);
        let dealt = Picks::rank(films(), Vec::new(), &passed, now, None);
        assert_eq!(names(&dealt.deal(Mood::Any, EVENING))[0], "Two");
    }

    #[test]
    fn a_sequel_waits_for_the_first() {
        let films = || {
            vec![
                film("Saga 2", &["Action"], &["sequel"], &[]),
                film("Alone", &["Action"], &[], &[]),
            ]
        };
        assert_eq!(names(&rank(films(), Vec::new()).deal(Mood::Any, EVENING))[0], "Alone");
        let picks = rank(films(), vec![seen(film("Saga", &["Action"], &[], &[]), 1.)]);
        assert_eq!(names(&picks.deal(Mood::Any, EVENING))[0], "Saga 2");
        assert_eq!(saga("The Matrix: Reloaded"), saga("Matrix"));
        assert_eq!(saga("28 Years Later: The Bone Temple"), saga("28 Years Later"));
    }

    #[test]
    fn three_alike_are_not_dealt_together() {
        let twin = |name: &str| film(name, &["Science Fiction"], &["space", "robot"], &[("Bo", "Director")]);
        let mut films = vec![twin("A"), twin("B"), twin("C")];
        films.push(film("Other", &["Science Fiction"], &["dream"], &[("Al", "Director")]));
        let picks = rank(
            films,
            vec![seen(film("Ships", &["Science Fiction"], &["space"], &[]), 1.)],
        );
        assert!(names(&picks.deal(Mood::Any, EVENING))[..3].contains(&"Other".to_owned()));
    }

    #[test]
    fn one_under_way_is_left_out() {
        let mut started = film("Half", &["Drama"], &[], &[]);
        started.user_data = Some(UserItemDataDto {
            played_percentage: Some(40.),
            ..Default::default()
        });
        assert_eq!(rank(vec![started], Vec::new()).count(Mood::Any, EVENING), 0);
    }

    #[test]
    fn history_says_how_much_something_was_liked() {
        let now = SystemTime::now();
        let ago = |days: u64| jellyfin::time::format_utc(now - Duration::from_secs(days * 86_400));
        let film = |played, percent, count, favorite, days| {
            let mut film = film("X", &[], &[], &[]);
            film.user_data = Some(UserItemDataDto {
                played,
                played_percentage: percent,
                play_count: count,
                is_favorite: favorite,
                last_played_date: Some(ago(days)),
                ..Default::default()
            });
            liking_of_film(&film, now)
        };
        assert!(film(true, None, 1, true, 5) > film(true, None, 3, false, 5));
        assert!(film(true, None, 3, false, 5) > film(true, None, 1, false, 5));
        assert!(film(true, None, 1, false, 5) > film(true, None, 1, false, 900));
        assert!(film(false, Some(30.), 0, false, 60) < 0.);
        assert_eq!(film(false, Some(30.), 0, false, 2), 0.);
    }
}
