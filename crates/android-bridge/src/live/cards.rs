//! What a card shows of an item.

use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ImageType};
use jellyfin::{Client, ImageRequest};
use tabbyfin_core::item_menu;
use tabbyfin_i18n::item_text;

/// How wide a card's pictures are asked for, in pixels: a phone's or a TV's are no wider.
const POSTER_PX: u32 = 400;
const LANDSCAPE_PX: u32 = 640;
const BACKDROP_PX: u32 = 1920;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CardKind {
    Movie,
    Series,
    Season,
    Episode,
    Collection,
    Playlist,
    Person,
    /// A library or a folder in one.
    Folder,
    Other,
}

/// An item as a card or a hero shows it. The texts are in the app's language. The pictures'
/// addresses carry no token: the server gives pictures to anyone.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Card {
    pub id: String,
    pub kind: CardKind,
    pub title: String,
    /// The line under the title: the year, or an episode's number and name.
    pub line: String,
    pub overview: Option<String>,
    pub poster: Option<String>,
    pub landscape: Option<String>,
    pub backdrop: Option<String>,
    /// The title as the item's own lettering, on a clear ground.
    pub logo: Option<String>,
    /// The poster's blurhash, to show while it loads.
    pub blur_hash: Option<String>,
    /// The year, how long it is, its age rating and up to two genres: what a hero says of it.
    pub facts: Vec<String>,
    /// Where it resumes from, while it's under way.
    pub resume_ms: Option<u64>,
    /// "12m left" while it's under way, else how long it is.
    pub left: Option<String>,
    /// How long it is, all of it.
    pub runtime_ms: Option<u64>,
    /// How far it's been watched, 0 to 1, while it's under way.
    pub progress: Option<f32>,
    pub watched: bool,
    pub favorite: bool,
    /// Episodes still to watch, in a show or a season.
    pub unwatched: u32,
    /// How many episodes there are in all in a season, where that was asked for.
    pub episodes: Option<u32>,
    /// An unwatched episode: its picture and overview give the story away.
    pub spoiler: bool,
    /// It plays by itself, rather than opening on what's in it.
    pub playable: bool,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub index: Option<i32>,
}

impl Card {
    pub fn of(client: &Client, item: &BaseItemDto) -> Self {
        let (title, line) = item_text::card_text(item);
        let url = |image: Option<ImageRequest>, width| {
            image.map(|image| client.image_url(&image.fill_width(width).quality(90)).to_string())
        };
        Self {
            id: item.id.clone(),
            kind: kind(item.kind),
            title,
            line,
            overview: item.overview.clone(),
            poster: url(item_text::poster_image(item), POSTER_PX),
            landscape: url(item_text::landscape_image(item), LANDSCAPE_PX),
            backdrop: url(item.backdrop_image(), BACKDROP_PX),
            logo: url(item.image(ImageType::Logo), LANDSCAPE_PX),
            blur_hash: item
                .image_tags
                .get(&ImageType::Primary)
                .and_then(|tag| item.blur_hash(ImageType::Primary, tag))
                .map(str::to_owned),
            facts: facts(item),
            resume_ms: item_menu::resume_point(item).map(|ticks| super::millis(ticks.into())),
            left: match item_menu::resume_point(item) {
                Some(_) => item_text::time_left(item, item.run_time_ticks),
                None => item
                    .run_time_ticks
                    .filter(|ticks| ticks.0 > 0)
                    .map(item_text::runtime_text),
            },
            runtime_ms: item
                .run_time_ticks
                .filter(|ticks| ticks.0 > 0)
                .map(|ticks| super::millis(ticks.into())),
            progress: item_menu::progress(item),
            watched: item_menu::is_played(item),
            favorite: item_menu::is_favorite(item),
            unwatched: item
                .user_data
                .as_ref()
                .and_then(|data| data.unplayed_item_count)
                .unwrap_or(0),
            episodes: item.child_count.filter(|_| item.kind == BaseItemKind::Season),
            spoiler: item_menu::is_spoiler(item),
            playable: item_menu::is_playable(item),
            series_id: item.series_id.clone(),
            season_id: item.season_id.clone(),
            index: item.index_number,
        }
    }

    pub fn all(client: &Client, items: &[BaseItemDto]) -> Vec<Self> {
        items.iter().map(|item| Self::of(client, item)).collect()
    }
}

/// The year, how long it is, its age rating, and up to two genres.
pub(super) fn facts(item: &BaseItemDto) -> Vec<String> {
    let mut facts = Vec::new();
    facts.extend(item.production_year.map(|year| year.to_string()));
    facts.extend(item.run_time_ticks.map(item_text::runtime_text));
    facts.extend(item.official_rating.clone());
    facts.extend(item.genres.iter().take(2).cloned());
    facts.retain(|fact| !fact.is_empty());
    facts
}

fn kind(kind: BaseItemKind) -> CardKind {
    match kind {
        BaseItemKind::Movie | BaseItemKind::Video => CardKind::Movie,
        BaseItemKind::Series => CardKind::Series,
        BaseItemKind::Season => CardKind::Season,
        BaseItemKind::Episode => CardKind::Episode,
        BaseItemKind::BoxSet => CardKind::Collection,
        BaseItemKind::Playlist => CardKind::Playlist,
        BaseItemKind::Person => CardKind::Person,
        BaseItemKind::CollectionFolder | BaseItemKind::Folder | BaseItemKind::UserView => CardKind::Folder,
        _ => CardKind::Other,
    }
}

/// Someone in an item's cast or crew.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Who they play, or what they did.
    pub role: Option<String>,
    pub picture: Option<String>,
}

impl Person {
    pub fn of(client: &Client, person: &BaseItemPerson) -> Self {
        let picture = person.primary_image_tag.clone().map(|tag| {
            let image = ImageRequest::new(&person.id, ImageType::Primary, Some(tag)).fill_width(POSTER_PX);
            client.image_url(&image).to_string()
        });
        let role = person.role.clone().filter(|role| !role.is_empty());
        // The server says `Unknown` of someone it has no part for.
        let kind = person.kind.as_deref().filter(|kind| *kind != "Unknown");
        Self {
            id: person.id.clone(),
            name: person.name.clone(),
            role: role.or_else(|| kind.map(item_text::kind_label)),
            picture,
        }
    }

    /// An item's people in its order, each once: whoever acts in it and wrote it has both parts.
    pub fn all(client: &Client, people: &[BaseItemPerson]) -> Vec<Self> {
        let mut cast: Vec<Self> = Vec::new();
        for person in people.iter().map(|person| Self::of(client, person)) {
            let Some(known) = cast.iter_mut().find(|known| known.id == person.id) else {
                cast.push(person);
                continue;
            };
            known.picture = known.picture.take().or(person.picture);
            known.role = match (known.role.take(), person.role) {
                (Some(role), Some(other)) if !role.split(", ").any(|part| part == other) => {
                    Some(format!("{role}, {other}"))
                }
                (role, other) => role.or(other),
            };
        }
        cast
    }
}
