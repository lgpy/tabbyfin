//! Pure Home hero selection, crossfade, timing, and Spotlight sizing policy.
//!
//! Shells own crossfade presentation, the animation setting, frame scheduling, and actual layout.
//! This module owns item selection, crossfade state, shared constants, turn timing, and geometry.

use jellyfin::models::{BaseItemDto, BaseItemKind};

/// How many items the hero takes turns with.
pub const ITEM_LIMIT: usize = 5;
/// How long each hero item's turn lasts, in seconds.
pub const TURN: f64 = 10.;
/// How long a hero's picture takes to crossfade to the next item's: long enough that a bright
/// backdrop doesn't read as a flash, short enough that the words are up early in a turn.
pub const CROSSFADE: f64 = 0.400;
/// The shown hero bar's width in points; its fill advances one physical pixel per frame deadline.
pub const BAR_SHOWN_W: f32 = 44.;

/// Spotlight's hero: *Continue Watching* starts inside its bottom edge, at its flow, so the cards
/// rise into its fade, which runs on for `HERO_FADE` under them. Its flow is what the window has
/// left over `BELOW_HERO` (Continue Watching and the Latest band, with the page's bottom padding),
/// between the two limits: at 900 points tall that's 330.
const HERO_FLOW_MAX: f32 = 394.;
const HERO_FLOW_MIN: f32 = 280.;
const HERO_FADE: f32 = 126.;
const BELOW_HERO: f32 = 570.;
/// Where the hero's Play and Details sit: this far above its flow, the same place for every item,
/// the words stacked up from them, so they don't move as the hero changes items; the progress bar
/// under them stays clear of *Continue Watching*.
const ACTIONS_ABOVE_FLOW: f32 = 80.;

/// How tall Spotlight's hero is in a window of `height`, how much of the page's flow it takes,
/// and where its buttons sit. All fields are in logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeroSize {
    pub height: f32,
    pub flow: f32,
    pub actions: f32,
}

impl HeroSize {
    pub fn for_window(height: f32) -> Self {
        let flow = (height - BELOW_HERO).clamp(HERO_FLOW_MIN, HERO_FLOW_MAX);
        Self {
            height: flow + HERO_FADE,
            flow,
            actions: flow - ACTIONS_ABOVE_FLOW,
        }
    }
}

/// Where an item in the hero comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroFrom {
    /// Latest Movies.
    Movie,
    /// Latest TV Shows.
    Show,
    /// A film or show not watched yet, picked at random.
    Unwatched,
}

/// The items the hero takes turns with, up to [`ITEM_LIMIT`]: one just added (a film, then a
/// show, and so on), one not watched yet, and round again. What's under way and what's next have
/// their own row; the hero is for something to start. It takes only what it can show well: an
/// item with a backdrop (its own, or its show's), not a special (season 0), and not another of a
/// show it already has.
pub fn select<'a>(
    movies: &'a [BaseItemDto],
    shows: &'a [BaseItemDto],
    unwatched: &'a [BaseItemDto],
) -> Vec<(&'a BaseItemDto, HeroFrom)> {
    let deepest = movies.len().max(shows.len());
    let latest = (0..deepest).flat_map(|depth| {
        let movie = movies.get(depth).map(|item| (item, HeroFrom::Movie));
        let show = shows.get(depth).map(|item| (item, HeroFrom::Show));
        movie.into_iter().chain(show)
    });
    let mut sources: [Box<dyn Iterator<Item = (&'a BaseItemDto, HeroFrom)> + 'a>; 2] = [
        Box::new(latest),
        Box::new(unwatched.iter().map(|item| (item, HeroFrom::Unwatched))),
    ];
    let show = |item: &BaseItemDto| item.series_id.clone().unwrap_or_else(|| item.id.clone());
    let shows_well = |item: &BaseItemDto| {
        let special =
            item.parent_index_number == Some(0) || (item.kind == BaseItemKind::Season && item.index_number == Some(0));
        item.backdrop_image().is_some() && !special
    };
    let mut chosen: Vec<(&BaseItemDto, HeroFrom)> = Vec::new();
    let mut dry = [false; 2];
    while chosen.len() < ITEM_LIMIT && !dry.iter().all(|&dry| dry) {
        for (source, dry) in sources.iter_mut().zip(dry.iter_mut()) {
            if chosen.len() == ITEM_LIMIT {
                break;
            }
            let next =
                source.find(|(item, _)| shows_well(item) && chosen.iter().all(|(other, _)| show(other) != show(item)));
            match next {
                Some(entry) => chosen.push(entry),
                None => *dry = true,
            }
        }
    }
    chosen
}

/// A phone's hero, and the desktop's: up to [`ITEM_LIMIT`] things to start, all of them not watched
/// yet. It leaves out what's in `watching`, or has an episode there: a film half seen counts as
/// unwatched.
pub fn unwatched<'a>(unwatched: &'a [BaseItemDto], watching: &[BaseItemDto]) -> Vec<&'a BaseItemDto> {
    let under_way = |item: &BaseItemDto| {
        watching
            .iter()
            .any(|other| other.id == item.id || other.series_id.as_ref() == Some(&item.id))
    };
    unwatched
        .iter()
        .filter(|item| item.backdrop_image().is_some() && !under_way(item))
        .take(ITEM_LIMIT)
        .collect()
}

/// How long until the hero needs its next frame, `elapsed` into a turn: the moment the shown
/// bar's fill reaches its next physical pixel at `pixels_per_point` (`None` with animations
/// off, when the bar doesn't fill), and never past the turn's end. At least a millisecond, so a
/// frame landing right on a step doesn't ask for itself again at once.
pub fn next_frame(elapsed: f64, pixels_per_point: Option<f32>) -> f64 {
    let left = TURN - elapsed;
    let next = match pixels_per_point {
        Some(scale) => {
            let pixel = TURN / f64::from(BAR_SHOWN_W * scale).max(1.);
            ((elapsed / pixel).floor() + 1.) * pixel - elapsed
        }
        None => left,
    };
    // Not `clamp`: near the turn's end `left` is under the floor, which `clamp` panics on.
    next.min(left).max(0.001)
}

/// The result of advancing a hero turn at one shell-supplied clock reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TurnTick {
    /// Fewer than two items, or the shell is waiting: no frame is scheduled and the next start
    /// begins a fresh turn.
    Waiting { index: usize },
    /// An active turn, with seconds and a unitless progress fraction explicit at the interface.
    Running {
        index: usize,
        elapsed: f64,
        progress: f32,
        next_frame: f64,
    },
}

impl TurnTick {
    pub fn index(&self) -> usize {
        match *self {
            Self::Waiting { index } | Self::Running { index, .. } => index,
        }
    }

    pub fn elapsed(&self) -> Option<f64> {
        match *self {
            Self::Waiting { .. } => None,
            Self::Running { elapsed, .. } => Some(elapsed),
        }
    }

    pub fn progress(&self) -> Option<f32> {
        match *self {
            Self::Waiting { .. } => None,
            Self::Running { progress, .. } => Some(progress),
        }
    }

    pub fn next_frame(&self) -> Option<f64> {
        match *self {
            Self::Waiting { .. } => None,
            Self::Running { next_frame, .. } => Some(next_frame),
        }
    }
}

/// Shell-clock-independent hero turn state. Crossfade presentation stays in the shell; this type
/// owns only index, start time, waiting, and rollover.
#[derive(Debug, Default)]
pub struct Turn {
    index: usize,
    started: Option<f64>,
}

impl Turn {
    /// Advances at `now` in the shell's clock units (seconds for the existing shells). Waiting or
    /// fewer than two items clears the start; otherwise the next frame comes from [`next_frame`].
    pub fn tick(&mut self, now: f64, count: usize, waiting: bool, pixels_per_point: Option<f32>) -> TurnTick {
        self.index %= count.max(1);
        if count < 2 || waiting {
            self.started = None;
            return TurnTick::Waiting { index: self.index };
        }
        let mut elapsed = now - *self.started.get_or_insert(now);
        if elapsed >= TURN {
            self.index = (self.index + 1) % count;
            self.started = Some(now);
            elapsed = 0.;
        }
        TurnTick::Running {
            index: self.index,
            elapsed,
            progress: (elapsed / TURN) as f32,
            next_frame: next_frame(elapsed, pixels_per_point),
        }
    }

    /// Shows the item at `index` now, with a full turn ahead of it.
    pub fn show(&mut self, index: usize) {
        self.index = index;
        self.started = None;
    }

    /// Goes on with a turn that waited, as if it had started at `started`.
    pub fn resume(&mut self, started: f64) {
        self.started = Some(started);
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// The current turn's start in the shell clock, or `None` while turns wait.
    pub fn started(&self) -> Option<f64> {
        self.started
    }
}

/// The item on show and the one it turned from with when, while a hero crossfade lasts.
#[derive(Debug, Default)]
pub struct Crossfade {
    shown: Option<BaseItemDto>,
    turning: Option<(BaseItemDto, f64)>,
}

impl Crossfade {
    /// Notes the item on show and returns the one the hero is turning from with when it started,
    /// while that lasts. The first item and repeated visits to the same item return `None`; a new
    /// item starts a fade from its predecessor, and the fade is forgotten after [`CROSSFADE`].
    pub fn update(&mut self, item: &BaseItemDto, now: f64) -> Option<(&BaseItemDto, f64)> {
        if self.shown.as_ref().is_none_or(|shown| shown.id != item.id) {
            self.turning = self.shown.replace(item.clone()).map(|shown| (shown, now));
        }
        if self.turning.as_ref().is_some_and(|(_, since)| now - since >= CROSSFADE) {
            self.turning = None;
        }
        self.turning.as_ref().map(|(from, since)| (from, *since))
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;

    use super::{
        BAR_SHOWN_W, CROSSFADE, Crossfade, HeroFrom, HeroSize, TURN, Turn, TurnTick, next_frame, select, unwatched,
    };

    fn item(id: &str) -> BaseItemDto {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": "Movie" })).expect("item")
    }

    fn with_backdrop(id: &str) -> BaseItemDto {
        let mut item = item(id);
        item.backdrop_image_tags = vec!["tag".into()];
        item
    }

    /// The hero's next frame is the bar's next pixel, cut at the turn's end, and never zero or
    /// a panic, even in the turn's last instant.
    #[test]
    fn the_heros_next_frame() {
        // 44 points over 10 s at 100 %: a pixel every 10 / 44 s.
        let pixel = TURN / f64::from(BAR_SHOWN_W);
        assert!((next_frame(0., Some(1.)) - pixel).abs() < 1e-9);
        assert!((next_frame(pixel / 2., Some(1.)) - pixel / 2.).abs() < 1e-9);
        // At 200 % twice as often.
        assert!((next_frame(0., Some(2.)) - pixel / 2.).abs() < 1e-9);
        // Animations off: the turn's end.
        assert!((next_frame(4., None) - 6.).abs() < 1e-9);
        // The last instant of a turn, where the floor is past the end.
        assert_eq!(next_frame(TURN - 0.0006, Some(1.)), 0.001);
        assert_eq!(next_frame(TURN - 0.0006, None), 0.001);
    }

    /// The hero gives the window's height over what goes under it, between its limits, and its
    /// buttons keep their place above its flow.
    #[test]
    fn the_hero_fits_the_window() {
        let at_900 = HeroSize::for_window(900.);
        assert_eq!(at_900.flow, 330.);
        assert_eq!(at_900.actions, 250.);
        assert_eq!(at_900.height, 456.);
        assert_eq!(HeroSize::for_window(1400.).flow, 394.);
        assert_eq!(HeroSize::for_window(600.).flow, 280.);
    }

    #[test]
    fn turn_rollover_and_show_keep_index_start_and_progress_consistent() {
        let mut turn = Turn::default();
        let first = turn.tick(2., 3, false, None);
        assert_eq!(first.index(), 0);
        assert_eq!(first.elapsed(), Some(0.));
        assert_eq!(first.progress(), Some(0.));
        assert_eq!(first.next_frame(), Some(TURN));
        assert_eq!(turn.started(), Some(2.));

        let rolled = turn.tick(12., 3, false, None);
        assert_eq!(rolled.index(), 1);
        assert_eq!(rolled.elapsed(), Some(0.));
        assert_eq!(rolled.next_frame(), Some(TURN));
        assert_eq!(turn.started(), Some(12.));

        let later = turn.tick(13.5, 3, false, None);
        assert_eq!(later.index(), 1);
        assert_eq!(later.elapsed(), Some(1.5));
        assert_eq!(later.progress(), Some(0.15));
        assert_eq!(later.next_frame(), Some(8.5));

        turn.show(2);
        assert_eq!(turn.index(), 2);
        assert_eq!(turn.started(), None);
        let shown = turn.tick(20., 3, false, None);
        assert_eq!(shown.index(), 2);
        assert_eq!(shown.elapsed(), Some(0.));
    }

    #[test]
    fn waiting_and_single_item_clear_the_start_and_restart_cleanly() {
        let mut turn = Turn::default();
        turn.tick(1., 2, false, Some(1.));
        let waiting = turn.tick(2., 2, true, Some(1.));
        assert!(matches!(waiting, TurnTick::Waiting { index: 0 }));
        assert_eq!(waiting.elapsed(), None);
        assert_eq!(waiting.progress(), None);
        assert_eq!(waiting.next_frame(), None);
        assert_eq!(turn.started(), None);

        let restarted = turn.tick(5., 2, false, Some(1.));
        assert_eq!(restarted.elapsed(), Some(0.));
        assert_eq!(turn.started(), Some(5.));
        let single = turn.tick(6., 1, false, Some(1.));
        assert!(matches!(single, TurnTick::Waiting { index: 0 }));
        assert_eq!(turn.started(), None);

        turn.show(7);
        let shrunk = turn.tick(8., 3, false, None);
        assert_eq!(shrunk.index(), 1, "the index is reduced modulo the new count");
        let empty = turn.tick(9., 0, false, None);
        assert!(matches!(empty, TurnTick::Waiting { index: 0 }));
    }

    #[test]
    fn turn_rollover_preserves_the_near_end_millisecond_floor() {
        let mut turn = Turn::default();
        turn.tick(0., 2, false, None);
        let near = turn.tick(TURN - 0.0006, 2, false, None);
        assert_eq!(near.index(), 0);
        assert_eq!(near.next_frame(), Some(0.001));

        let rolled = turn.tick(TURN + 0.0004, 2, false, None);
        assert_eq!(rolled.index(), 1);
        assert_eq!(rolled.elapsed(), Some(0.));
        assert_eq!(rolled.next_frame(), Some(TURN));
        assert_eq!(turn.started(), Some(TURN + 0.0004));
    }

    /// The hero takes turns between what was just added (a film, then a show) and what hasn't
    /// been watched, five at most, passing over what it can't show well: no backdrop, a special,
    /// another of a show it already has. Continue Watching and Next Up stay in their row.
    #[test]
    fn the_hero_takes_turns_with_new_and_unwatched() {
        let mut special = with_backdrop("special");
        special.parent_index_number = Some(0);
        let mut same_show = with_backdrop("show-again");
        same_show.series_id = Some("show".into());
        let movies = vec![with_backdrop("film-1"), item("no-backdrop"), with_backdrop("film-2")];
        let shows = vec![special, with_backdrop("show")];
        let unwatched = vec![same_show, with_backdrop("film-1"), with_backdrop("old-film")];
        let chosen: Vec<(&str, HeroFrom)> = select(&movies, &shows, &unwatched)
            .into_iter()
            .map(|(item, from)| (item.id.as_str(), from))
            .collect();
        assert_eq!(
            chosen,
            [
                ("film-1", HeroFrom::Movie),
                ("show-again", HeroFrom::Unwatched),
                ("film-2", HeroFrom::Movie),
                ("old-film", HeroFrom::Unwatched),
            ]
        );
    }

    /// A phone's hero has only what hasn't been started, five at most.
    #[test]
    fn a_phones_hero_is_what_hasnt_been_started() {
        let mut episode = item("episode");
        episode.series_id = Some("show".into());
        let watching = vec![with_backdrop("half-seen"), episode];
        let random: Vec<BaseItemDto> = ["half-seen", "a", "show", "b", "c", "d", "e", "f"]
            .into_iter()
            .map(with_backdrop)
            .chain([item("no-backdrop")])
            .collect();
        let ids = |items: Vec<&BaseItemDto>| items.iter().map(|item| item.id.to_string()).collect::<Vec<_>>();
        assert_eq!(ids(unwatched(&random, &watching)), ["a", "b", "c", "d", "e"]);
        assert!(unwatched(&[item("no-backdrop")], &[]).is_empty());
    }

    #[test]
    fn nothing_to_show_no_hero() {
        let movies = vec![item("film")];
        let shows = vec![item("show")];
        let unwatched = vec![item("no-backdrop-either")];
        assert!(select(&movies, &shows, &unwatched).is_empty(), "nothing it can show");
        let unwatched = vec![with_backdrop("film")];
        assert_eq!(select(&[], &[], &unwatched).len(), 1, "the unwatched alone");
    }

    /// A turn — the timer's or a bar's — crossfades from the item it left, and once that's over
    /// the hero is simply the new item: no fade is left to draw.
    #[test]
    fn a_turn_crossfades_from_the_item_it_left() {
        let (first, second) = (with_backdrop("first"), with_backdrop("second"));
        let mut turn = Crossfade::default();
        assert!(turn.update(&first, 0.).is_none(), "the first item just shows");
        assert!(turn.update(&first, 1.).is_none(), "the same item keeps its place");
        let (from, since) = turn.update(&second, 2.).expect("a turn crossfades");
        assert_eq!(from.id, first.id);
        assert_eq!(since, 2.);
        // Still turning from it halfway through, then simply there.
        let (from, _) = turn.update(&second, 2. + CROSSFADE / 2.).expect("still crossfading");
        assert_eq!(from.id, first.id);
        // A hair past the crossfade's end (floating point keeps 2. + 0.4 just under 0.4 over).
        assert!(turn.update(&second, 2. + CROSSFADE + 0.01).is_none());
        assert!(turn.update(&second, 3.).is_none());
        // A bar's click turns the same way, from whatever was showing.
        let (from, _) = turn.update(&first, 4.).expect("a click crossfades too");
        assert_eq!(from.id, second.id);
    }
}
