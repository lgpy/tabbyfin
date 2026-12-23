//! Home: the hero, *Continue Watching* rising into its bottom edge, then Latest Movies and
//! Latest TV Shows side by side.

use std::cell::Cell;
use std::time::Duration;

use jellyfin::models::BaseItemDto;
use rune::{Color, Cursor, El, Live, Tween, Tx, col, el, row, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::config::HomeSettings;
use tabbyfin_core::hero::{CROSSFADE, Crossfade, HeroSize, Turn, select};
use tabbyfin_core::home::{Home, Latest};
use tabbyfin_core::item_menu;
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::play::play_button;
use super::{Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{
    BACKDROP_W, LANDSCAPE_W, Link, Round, SIDE, Shape, Shelf, ShelfScroll, empty, hero_name, hero_picture, icons,
    item_card_playing, loading, meta_line, place_key, place_of, progress_bar, shelf,
};

const CONTINUE_SCALE: f32 = 214. / LANDSCAPE_W;
const LATEST_SCALE: f32 = 0.9;
const CARD_GAP: f32 = 18.;
const SHELF_GAP: f32 = 32.;
/// Between Latest Movies and Latest TV Shows.
const GUTTER: f32 = 48.;
const HERO_FADE: f32 = 220.;
/// The page's sections, as the cursor walks them.
const HERO: usize = 0;
const WATCHING: usize = 1;
const LATEST: usize = 2;

pub struct HomePage {
    settings: HomeSettings,
    data: Load<Loaded>,
    loading: Option<Task<jellyfin::Result<Home>>>,
    turn: Turn,
    /// Crossfades the hero's picture from the item a turn left.
    fade: Crossfade,
    /// The turn under way, while its crossfade lasts.
    turning: Option<Turning>,
    /// How far through its turn the hero is, full while it waits. Live: the bar fills without
    /// the page being built again.
    progress: Live<f32>,
    /// Animations were off when the page was last drawn.
    still: Cell<bool>,
    /// The pointer is on the hero, which holds its turn.
    hovered: bool,
    watching: ShelfScroll,
    movies: ShelfScroll,
    shows: ShelfScroll,
}

/// A turn's crossfade, which Rune plays by itself: the page is built as it starts and ends.
struct Turning {
    from: BaseItemDto,
    since: f64,
    leave: Tween<f32>,
    enter: Tween<f32>,
    rise: Tween<[f32; 2]>,
}

impl Turning {
    fn new(from: BaseItemDto, since: f64) -> Self {
        let time = Duration::from_secs_f64(CROSSFADE);
        Self {
            from,
            since,
            leave: Tween::linear(1., 0., time),
            enter: Tween::linear(0., 1., time),
            rise: Tween::linear([0., 12.], [0., 0.], time),
        }
    }
}

struct Loaded {
    home: Home,
    /// What the hero takes turns with.
    hero: Vec<BaseItemDto>,
}

fn request(settings: &HomeSettings, requests: &Requests) -> Task<jellyfin::Result<Home>> {
    let (client, wanted) = (requests.client.clone(), settings.clone());
    requests.spawn(async move { tabbyfin_core::home::load(&client, &wanted).await })
}

impl HomePage {
    pub fn new(settings: HomeSettings, requests: &Requests) -> Self {
        Self {
            data: Load::Loading,
            loading: Some(request(&settings, requests)),
            settings,
            turn: Turn::default(),
            fade: Crossfade::default(),
            turning: None,
            progress: Live::new(1.),
            still: Cell::new(false),
            hovered: false,
            watching: ShelfScroll::default(),
            movies: ShelfScroll::default(),
            shows: ShelfScroll::default(),
        }
    }

    /// Home without a server: no request and nothing to show. An offline session opens Downloads
    /// as its root instead.
    pub(super) fn idle(settings: HomeSettings) -> Self {
        Self {
            data: Load::Loaded(Loaded {
                home: Home::default(),
                hero: Vec::new(),
            }),
            loading: None,
            settings,
            turn: Turn::default(),
            fade: Crossfade::default(),
            turning: None,
            progress: Live::new(1.),
            still: Cell::new(false),
            hovered: false,
            watching: ShelfScroll::default(),
            movies: ShelfScroll::default(),
            shows: ShelfScroll::default(),
        }
    }

    pub fn settings(&self) -> &HomeSettings {
        &self.settings
    }

    pub fn libraries(&self) -> &[BaseItemDto] {
        match &self.data {
            Load::Loaded(data) => &data.home.libraries,
            Load::Loading | Load::Failed(_) => &[],
        }
    }
}

impl Page for HomePage {
    fn loading(&self) -> bool {
        self.loading.is_some()
    }

    fn reload(&mut self, requests: &Requests) {
        *self = Self::new(self.settings.clone(), requests);
    }

    fn refresh(&mut self, requests: &Requests) {
        self.loading = Some(request(&self.settings, requests));
    }

    fn poll(&mut self, work: &mut Work) -> bool {
        let Some(result) = self.loading.as_mut().and_then(Task::poll) else {
            return false;
        };
        self.loading = None;
        self.data = match result {
            Ok(home) => {
                let hero = select(&home.movies.items, &home.shows.items, &home.unwatched)
                    .into_iter()
                    .map(|(item, _)| item.clone())
                    .collect();
                self.fade = Crossfade::default();
                self.turning = None;
                self.progress.set(1.);
                Load::Loaded(Loaded { home, hero })
            }
            // What's shown stays when asking again for it failed.
            Err(error) => match (work.failed(error), &self.data) {
                (_, Load::Loaded(_)) => return false,
                (error, _) => Load::Failed(error),
            },
        };
        true
    }

    /// Advances the hero's turn. Returns whether the page has to be built again: when it turns and
    /// as a crossfade ends, not for each step of the bar or the fade.
    fn tick(&mut self, work: &mut Work) -> bool {
        let Load::Loaded(data) = &self.data else {
            return false;
        };
        let on_hero = work
            .tx
            .focused()
            .and_then(place_of)
            .is_some_and(|at| at.section == HERO);
        let before = self.turn.index();
        let still = self.still.get();
        let tick = self.turn.tick(
            work.clock,
            data.hero.len(),
            // No one sees it turn while the window is hidden or minimized.
            self.hovered || on_hero || !work.tx.window_visible(),
            (!still).then(|| work.tx.scale()),
        );
        if let Some(next_frame) = tick.next_frame() {
            work.tx.wake_after(Duration::from_secs_f64(next_frame));
        }
        self.progress.set(tick.progress().filter(|_| !still).unwrap_or(1.));
        let mut changed = tick.index() != before;
        if !data.hero.is_empty()
            && let Some(item) = data.hero.get(tick.index() % data.hero.len())
        {
            let fading = self.fade.update(item, work.clock).filter(|_| !still);
            let shown = self.turning.as_ref().map(|turning| turning.since);
            if fading.map(|(_, since)| since) != shown {
                self.turning = fading.map(|(from, since)| Turning::new(from.clone(), since));
                changed = true;
            }
            if let Some(turning) = &self.turning {
                let left = turning.since + CROSSFADE - work.clock;
                work.tx.wake_after(Duration::from_secs_f64(left.max(0.001)));
            }
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        let Load::Loaded(data) = &self.data else {
            return Vec::new();
        };
        let bars = if data.hero.len() > 1 { data.hero.len() } else { 0 };
        vec![
            Section::row(if data.hero.is_empty() { 0 } else { 2 + bars }),
            Section::row(data.home.watching.len()),
            Section::row(data.home.movies.items.len() + data.home.shows.items.len()),
        ]
    }

    fn view(&self, _state: &State, scene: Scene) -> El {
        self.still.set(scene.look.still);
        let data = match &self.data {
            Load::Loading => return el().w_full().h(scene.height).child(loading(scene.look)),
            Load::Failed(error) => return failure(scene.look, scene.height, error),
            Load::Loaded(data) => data,
        };
        let home = &data.home;
        if data.hero.is_empty()
            && home.watching.is_empty()
            && home.movies.items.is_empty()
            && home.shows.items.is_empty()
        {
            return el()
                .w_full()
                .h(scene.height)
                .child(empty(scene.look, "page-empty", tr!("library-empty")));
        }
        let mut page = col().w_full().shrink_by(0.).pb(24.).gap(SHELF_GAP);
        // The hero's flow ends where Continue Watching starts, with no gap between.
        let mut top = col().w_full();
        if data.hero.is_empty() {
            top = top.pt(tabbyfin_core::layout::SPOTLIGHT_BAR_H + 24.);
        } else {
            top = top.child(self.hero(scene, data));
        }
        if !home.watching.is_empty() {
            let cards = home.watching.iter().enumerate().map(|(index, item)| {
                let at = Position {
                    section: WATCHING,
                    index,
                };
                item_card_playing(scene, item, Shape::Continue, CONTINUE_SCALE, at)
            });
            top = top.child(shelf(
                scene,
                Shelf {
                    key: "shelf-watching",
                    title: tr!("home-continue-watching"),
                    link: None,
                    scroll: &self.watching,
                    width: scene.width,
                    gap: CARD_GAP,
                },
                cards,
            ));
        }
        page = page.child(top);
        let movies = !home.movies.items.is_empty();
        let shows = !home.shows.items.is_empty();
        if movies || shows {
            let both = movies && shows;
            let left = if both { (scene.width - GUTTER) / 2. } else { scene.width };
            let inset = GUTTER - SIDE;
            let right = if both { scene.width - left - inset } else { scene.width };
            let mut band = row().w_full().gap(inset);
            if movies {
                band = band.child(latest(
                    scene,
                    "shelf-movies",
                    tr!("home-latest-movies"),
                    &home.movies,
                    &self.movies,
                    left,
                    0,
                ));
            }
            if shows {
                let start = home.movies.items.len();
                band = band.child(latest(
                    scene,
                    "shelf-shows",
                    tr!("home-latest-shows"),
                    &home.shows,
                    &self.shows,
                    right,
                    start,
                ));
            }
            page = page.child(band);
        }
        page
    }
}

impl HomePage {
    fn hero(&self, scene: Scene, data: &Loaded) -> El {
        let look = scene.look;
        let size = HeroSize::for_window(scene.height);
        let shown = self.turn.index() % data.hero.len();
        let item = &data.hero[shown];
        // Ask for the others' pictures, the next one first, so a turn doesn't start on a blank.
        if data.hero.len() > 1 {
            let requests: Vec<_> = (1..data.hero.len())
                .filter_map(|offset| {
                    data.hero[(shown + offset) % data.hero.len()]
                        .backdrop_image()
                        .map(|request| request.fill_width(BACKDROP_W))
                })
                .collect();
            scene.pictures.preload(&requests);
        }
        let opened = item.clone();
        let action_key = |index| place_key(Position { section: HERO, index });
        let turning = self.turning.as_ref().filter(|turning| turning.from.id != item.id);
        let mut hero = el()
            .key("hero")
            .w_full()
            .h(size.flow)
            .shrink_by(0.)
            .on_hover_change(|state: &mut State, on: bool, _: &mut Tx| {
                if let Some(browser) = state.browser_mut() {
                    browser.home.hovered = on;
                }
            })
            .child(hero_picture(scene, item, size.height, HERO_FADE));
        if let Some(turning) = turning {
            hero = hero.child(
                hero_picture(scene, &turning.from, size.height, HERO_FADE)
                    .key("hero-leaving")
                    .live_opacity(&turning.leave)
                    .instant_changes(),
            );
        }
        let words = col()
            .pin(Some(SIDE), None, None, Some(size.flow - size.actions + 16.))
            .max_w((scene.width - 2. * SIDE).max(1.))
            .gap(10.)
            .child(hero_name(scene, item, 44., item.name.clone()))
            .child(meta_line(look, item, true, hero_genres(item)))
            .children(item.overview.as_ref().filter(|words| !words.is_empty()).map(|words| {
                text(words.clone())
                    .font(look.text(theme::BASE))
                    .color(look.ink)
                    .max_lines(2)
                    .w(520_f32.min(scene.width - 2. * SIDE))
            }));
        let actions = row()
            .pin(Some(SIDE), Some(size.actions), None, None)
            .gap(10.)
            .items_center()
            .children(play_button(scene, action_key(0), item))
            .child(
                Round::new(action_key(1), &icons::INFO, tr!("home-details"))
                    .size(44., 22.)
                    .frosted()
                    .build(look)
                    .on_press(move |state: &mut State, tx: &mut Tx| state.open_item(&opened, tx)),
            );
        let mut front = el()
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .key("hero-front")
            .instant_changes()
            .child(words)
            .child(actions);
        if let Some(turning) = turning {
            front = front.live_opacity(&turning.enter).live_offset(&turning.rise);
        }
        if let Some(fraction) = item_menu::progress(item) {
            front = front.child(progress_bar(fraction, 300., 4.).key("hero-progress").pin(
                Some(SIDE),
                Some(size.actions + 44. + 14.),
                None,
                None,
            ));
        }
        hero = hero.child(front);
        if data.hero.len() > 1 {
            let bars = data.hero.iter().enumerate().map(|(index, item)| {
                let on = index == shown;
                let name = item.name.clone();
                el().key(place_key(Position {
                    section: HERO,
                    index: index + 2,
                }))
                .h(24.)
                .px(4.)
                .center()
                .hover_group()
                .role("button")
                .label(tr!("home-hero-show", name = name))
                .focusable(true)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .on_press(move |state: &mut State| {
                    if let Some(browser) = state.browser_mut() {
                        browser.home.turn.show(index);
                    }
                })
                .child(if on {
                    el().size(44., 5.)
                        .radius(2.5)
                        .fill(theme::picture_track())
                        .focus_ring(2., 2., look.brand)
                        .child(
                            el().size(44., 5.)
                                .radius(2.5)
                                .fill(theme::picture_brand())
                                .origin(0., 0.5)
                                .live_w_frac(&self.progress),
                        )
                } else {
                    el().size(10., 5.)
                        .radius(2.5)
                        .focus_ring(2., 2., look.brand)
                        .fill(Color::WHITE.alpha(0.59))
                        .group_fill(Color::WHITE.alpha(0.92))
                })
            });
            hero = hero.child(
                row()
                    .pin(None, Some(size.actions + 10.), Some(SIDE - 4.), None)
                    .children(bars),
            );
        }
        hero
    }
}

/// An item's genres, at most two, for the hero's meta line.
fn hero_genres(item: &BaseItemDto) -> Option<String> {
    (!item.genres.is_empty()).then(|| item.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "))
}

/// A Latest shelf, its title leading to the library it's from, newest first. `start` is how many
/// cards the cursor's row has before it.
fn latest(
    scene: Scene,
    key: &'static str,
    title: String,
    latest: &Latest,
    scroll: &ShelfScroll,
    width: f32,
    start: usize,
) -> El {
    let link = latest.library.clone().map(|library| -> Link {
        Box::new(move |state, tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_library(&library, true, tx);
            }
        })
    });
    let cards = latest.items.iter().enumerate().map(|(index, item)| {
        let at = Position {
            section: LATEST,
            index: start + index,
        };
        item_card_playing(scene, item, Shape::Poster, LATEST_SCALE, at)
    });
    shelf(
        scene,
        Shelf {
            key,
            title,
            link,
            scroll,
            width,
            gap: CARD_GAP,
        },
        cards,
    )
}
