//! Fabricated items and people for the gallery's rows and cards. They are ordinary Jellyfin
//! models, so the real widgets draw them exactly as they draw server data; none carries an image
//! tag, so nothing ever asks the network for a picture.

use jellyfin::Ticks;
use jellyfin::models::{BaseItemDto, BaseItemKind, BaseItemPerson, ChapterInfo, UserItemDataDto};

/// The hand-built items the cells draw from.
pub struct Sample {
    /// A movie with a resume point, rating, genres and synopsis: the hero and card sample.
    pub movie: BaseItemDto,
    /// A set of movies for the shelf and card rows.
    pub movies: Vec<BaseItemDto>,
    /// Three episodes: the episode-card row uses watched, next and selected states.
    pub episodes: Vec<BaseItemDto>,
    /// A show's fabricated seasons for the season line.
    pub seasons: Vec<BaseItemDto>,
    pub person: BaseItemPerson,
    pub person_second: BaseItemPerson,
    pub chapter: ChapterInfo,
}

impl Sample {
    pub fn new() -> Self {
        let movie = BaseItemDto {
            id: "gallery-movie".to_owned(),
            name: "The Sample Movie".to_owned(),
            kind: BaseItemKind::Movie,
            overview: Some(
                "A lighthouse keeper receives a broadcast from a shore that should not exist. \
                 A quiet science-fiction story about listening, distance and coming home."
                    .to_owned(),
            ),
            taglines: vec!["Some signals only arrive at night.".to_owned()],
            production_year: Some(2026),
            official_rating: Some("PG".to_owned()),
            community_rating: Some(7.8),
            run_time_ticks: Some(Ticks(7_200_000_000)),
            genres: vec!["Adventure".to_owned(), "Science Fiction".to_owned()],
            can_download: true,
            user_data: Some(UserItemDataDto {
                playback_position_ticks: Ticks(2_000_000_000),
                played_percentage: Some(42.0),
                is_favorite: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let titles = [
            "The Sample Movie",
            "Second Feature",
            "A Quiet Orbit",
            "Night Ferry",
            "Paper Lanterns",
            "The Long Way Home",
            "Northern Lights",
            "After the Rain",
        ];
        let movies = titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let mut item = movie.clone();
                item.id = format!("gallery-movie-{index}");
                item.name = (*title).to_owned();
                item.production_year = Some(2021 + index as i32 % 6);
                item.run_time_ticks = Some(Ticks(5_400_000_000 + index as i64 * 120_000_000));
                item.user_data = Some(UserItemDataDto {
                    played: index == 2,
                    is_favorite: index == 0,
                    playback_position_ticks: if index == 0 { Ticks(2_000_000_000) } else { Ticks(0) },
                    played_percentage: if index == 0 { Some(42.0) } else { None },
                    ..Default::default()
                });
                item
            })
            .collect();
        let make_episode =
            |id: &str, number: i32, name: &str, overview: &str, played: bool, position: i64| BaseItemDto {
                id: id.to_owned(),
                name: name.to_owned(),
                kind: BaseItemKind::Episode,
                series_name: Some("Sample Show".to_owned()),
                parent_index_number: Some(1),
                index_number: Some(number),
                run_time_ticks: Some(Ticks(1_500_000_000)),
                overview: Some(overview.to_owned()),
                user_data: Some(UserItemDataDto {
                    played,
                    playback_position_ticks: Ticks(position),
                    played_percentage: (position > 0).then_some(35.0),
                    ..Default::default()
                }),
                ..Default::default()
            };
        let episodes = vec![
            make_episode(
                "gallery-episode-1",
                1,
                "A White Sky Asterism",
                "The crew wakes to a sky full of unfamiliar stars and a message that seems to be addressed to them.",
                true,
                0,
            ),
            make_episode(
                "gallery-episode-2",
                2,
                "The Signal Garden",
                "A strange transmission leads the crew to a garden growing in the shadow of the station.",
                false,
                900_000_000,
            ),
            make_episode(
                "gallery-episode-3",
                3,
                "The Long Way Round",
                "With the storm closing in, the team has one last chance to answer the voice from the shore.",
                false,
                0,
            ),
        ];
        let seasons = (1..=3)
            .map(|number| BaseItemDto {
                id: format!("gallery-season-{number}"),
                name: format!("Season {number}"),
                kind: BaseItemKind::Season,
                index_number: Some(number),
                series_name: Some("Sample Show".to_owned()),
                user_data: Some(UserItemDataDto {
                    unplayed_item_count: Some((4 - number) as u32),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .collect();
        Self {
            movie,
            movies,
            episodes,
            seasons,
            person: BaseItemPerson {
                id: "gallery-person-1".to_owned(),
                name: "Mira Vale".to_owned(),
                role: Some("Captain".to_owned()),
                kind: Some("Actor".to_owned()),
                primary_image_tag: None,
            },
            person_second: BaseItemPerson {
                id: "gallery-person-2".to_owned(),
                name: "Jonah Reed".to_owned(),
                role: Some("Director".to_owned()),
                kind: Some("Director".to_owned()),
                primary_image_tag: None,
            },
            chapter: ChapterInfo {
                start_position_ticks: Ticks(0),
                name: Some("Intro".to_owned()),
                image_tag: None,
            },
        }
    }
}
