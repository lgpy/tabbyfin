//! Home: a banner of unwatched picks, then *Continue Watching*, Latest Movies and Latest TV Shows,
//! each across the page.

use std::cell::Cell;
use std::time::Duration;

use jellyfin::models::BaseItemDto;
use rune::{Cursor, El, Live, Tx, col, el, row, text};
use tabbyfin_core::browse::{Position, Section};
use tabbyfin_core::config::HomeSettings;
use tabbyfin_core::hero::{BAR_SHOWN_W, CROSSFADE, Crossfade, TURN, Turn, unwatched};
use tabbyfin_core::home::{Home, Latest};
use tabbyfin_core::layout::SPOTLIGHT_BAR_H;
use tabbyfin_core::runtime::Task;
use tabbyfin_i18n::tr;

use super::play::play_button;
use super::{Load, Page, Requests, Work, failure};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{
    BACKDROP_W, Button, LANDSCAPE_W, Link, POSTER_W, SIDE, Shape, Shelf, ShelfScroll, empty, hero_name, hero_picture,
    icons, item_card_playing, item_picture, loading, meta_line, motion, place_key, place_of, shelf,
};

const CARD_GAP: f32 = 18.;
const SHELF_GAP: f32 = 26.;
/// How far the banner's picture runs on under what's below it, and how much of its foot fades.
const BELOW: f32 = 200.;
const HERO_FADE: f32 = 260.;
/// How far above the banner's end its buttons start.
const ACTIONS_UP: f32 = 159.;
const BUTTON_H: f32 = 52.;
/// The most room its buttons take, and the gap after them.
const BUTTONS_W: f32 = 300.;
/// The stills that show each pick.
const PICK_W: f32 = 124.;
const PICK_H: f32 = 70.;
const PICK_GAP: f32 = 12.;
/// The page's sections, as the cursor walks them.
const HERO: usize = 0;
const WATCHING: usize = 1;
const MOVIES: usize = 2;
const SHOWS: usize = 3;

pub struct HomePage {
    settings: HomeSettings,
    data: Load<Loaded>,
    loading: Option<Task<jellyfin::Result<Home>>>,
    turn: Turn,
    /// Crossfades the hero's picture from the item a turn left.
    fade: Crossfade,
    /// The turn under way, while its crossfade lasts.
    turning: Option<Turning>,
    /// How far through its turn the hero is; it holds while the turn waits. Live: the bar fills
    /// without the page being built again.
    progress: Live<f32>,
    /// The pointer is on the hero, which holds its turn.
    hovered: bool,
    /// Animations were off when it was last drawn: the hero turns at once and its bar stays empty.
    still: Cell<bool>,
    watching: ShelfScroll,
    movies: ShelfScroll,
    shows: ShelfScroll,
}

/// A turn's crossfade. Its values are live, so the page is built as it starts and ends, not for
/// each step of it.
struct Turning {
    from: BaseItemDto,
    since: f64,
    leave: Live<f32>,
    enter: Live<f32>,
    rise: Live<[f32; 2]>,
}

impl Turning {
    fn new(from: BaseItemDto, since: f64) -> Self {
        Self {
            from,
            since,
            leave: Live::new(1.),
            enter: Live::new(0.),
            rise: Live::new([0., 12.]),
        }
    }

    /// Moves the crossfade to where it is at `now`.
    fn at(&self, now: f64) {
        let through = ((now - self.since) / CROSSFADE).clamp(0., 1.) as f32;
        let enter = motion::EASE_OUT.eval(through);
        self.leave.set(1. - motion::EASE_IN_OUT.eval(through));
        self.enter.set(enter);
        self.rise.set([0., 12. * (1. - enter)]);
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
            progress: Live::new(0.),
            hovered: false,
            still: Cell::new(false),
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
            progress: Live::new(0.),
            hovered: false,
            still: Cell::new(false),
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
                let hero = unwatched(&home.unwatched, &home.watching)
                    .into_iter()
                    .cloned()
                    .collect();
                self.fade = Crossfade::default();
                self.turning = None;
                self.progress.set(0.);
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
        // No one sees it turn while the window is hidden or minimized.
        let waiting = self.hovered || on_hero || !work.tx.window_visible();
        // A turn that waited goes on from where it was.
        if !waiting && self.turn.started().is_none() {
            self.turn.resume(work.clock - f64::from(self.progress.get()) * TURN);
        }
        let tick = self.turn.tick(
            work.clock,
            data.hero.len(),
            waiting,
            // The turn runs along a still, a frame for each of its pixels.
            (!still).then(|| work.tx.scale() * PICK_W / BAR_SHOWN_W),
        );
        if let Some(next_frame) = tick.next_frame() {
            work.tx.wake_after(Duration::from_secs_f64(next_frame));
        }
        if still {
            self.progress.set(0.);
        } else if !waiting {
            self.progress.set(tick.progress().unwrap_or(0.));
        }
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
                turning.at(work.clock);
                work.tx.wake_after(Duration::from_secs_f64(1. / 60.));
            }
        }
        changed
    }

    fn sections(&self) -> Vec<Section> {
        let Load::Loaded(data) = &self.data else {
            return Vec::new();
        };
        let picks = if data.hero.len() > 1 { data.hero.len() } else { 0 };
        vec![
            Section::row(if data.hero.is_empty() { 0 } else { 2 + picks }),
            Section::row(data.home.watching.len()),
            Section::row(data.home.movies.items.len()),
            Section::row(data.home.shows.items.len()),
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
            top = top.pt(SPOTLIGHT_BAR_H + 24.);
        } else {
            top = top.child(self.hero(scene, data));
        }
        let inner = scene.width - 2. * SIDE;
        if !home.watching.is_empty() {
            let scale = across(inner, watching_columns(scene.width)) / LANDSCAPE_W;
            let cards = home.watching.iter().enumerate().map(|(index, item)| {
                let at = Position {
                    section: WATCHING,
                    index,
                };
                item_card_playing(scene, item, Shape::Continue, scale, at)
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
        let scale = across(inner, poster_columns(scene.width)) / POSTER_W;
        let rows = [
            (
                "shelf-movies",
                tr!("home-latest-movies"),
                &home.movies,
                &self.movies,
                MOVIES,
            ),
            ("shelf-shows", tr!("home-latest-shows"), &home.shows, &self.shows, SHOWS),
        ];
        for (key, title, items, scroll, section) in rows {
            if !items.items.is_empty() {
                page = page.child(latest(scene, key, title, items, scroll, scale, section));
            }
        }
        page
    }
}

impl HomePage {
    fn hero(&self, scene: Scene, data: &Loaded) -> El {
        let look = scene.look;
        let size = Banner::of(scene);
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
            .child(hero_picture(scene, item, size.flow + BELOW, HERO_FADE));
        if let Some(turning) = turning {
            hero = hero.child(
                hero_picture(scene, &turning.from, size.flow + BELOW, HERO_FADE)
                    .key("hero-leaving")
                    .live_opacity(&turning.leave)
                    .instant_changes(),
            );
        }
        let words_w = (scene.width * 0.42).clamp(1., 540.);
        let words = col()
            .pin(Some(SIDE), None, None, Some(size.flow - size.actions + 22.))
            .max_w((scene.width - 2. * SIDE).max(1.))
            .items_start()
            .gap(12.)
            .child(hero_name(scene, item, 44., [380., size.logo], item.name.clone()).mb(8.))
            .child(meta_line(look, item, item.run_time_ticks, hero_genres(item)))
            .children(item.overview.as_ref().filter(|words| !words.is_empty()).map(|words| {
                text(words.clone())
                    .font(look.text(theme::BASE).lh(1.5 * look.text(theme::BASE).size))
                    .color(look.ink)
                    .max_lines(2)
                    .w(words_w)
            }));
        let actions = row()
            .pin(Some(SIDE), Some(size.actions), None, None)
            .gap(12.)
            .items_center()
            .children(play_button(scene, action_key(0), item))
            .child(
                Button::frosted(action_key(1), tr!("home-details"))
                    .icon(&icons::INFO)
                    .height(BUTTON_H)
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
        hero = hero.child(front);
        if data.hero.len() > 1 {
            // Beside the buttons, however narrow the window is.
            let beside = scene.width - 2. * SIDE - look.grown(BUTTONS_W) - 4. * PICK_GAP;
            let w = PICK_W.min(beside / 5.).max(24.);
            let picks = data
                .hero
                .iter()
                .enumerate()
                .map(|(index, item)| self.pick(scene, item, index, (w, w * PICK_H / PICK_W), index == shown));
            hero = hero.child(
                row()
                    .pin(None, None, Some(SIDE), Some(38.))
                    .gap(PICK_GAP)
                    .children(picks),
            );
        }
        hero
    }

    /// A still of one of the hero's items, which shows it. The one on show has the ring, and its
    /// turn running along its foot.
    fn pick(&self, scene: Scene, item: &BaseItemDto, index: usize, (w, h): (f32, f32), on: bool) -> El {
        let look = scene.look;
        let request = item.backdrop_image();
        let still = item_picture(scene, item, request.as_ref(), w, h, 9.)
            .key(place_key(Position {
                section: HERO,
                index: index + 2,
            }))
            .role("button")
            .label(tr!("home-hero-show", name = item.name.clone()))
            .help(item.name.clone())
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .focus_ring(2.5, 6., look.brand)
            .on_press(move |state: &mut State| {
                if let Some(browser) = state.browser_mut() {
                    browser.home.turn.show(index);
                    browser.home.progress.set(0.);
                }
            });
        if on {
            still.outline(2., 3., look.brand).child(
                el().pin(Some(0.), Some(0.), Some(0.), Some(0.)).clip_rounded(9.).child(
                    el().key("hero-progress")
                        .pin(Some(0.), None, None, Some(0.))
                        .size(w, 4.)
                        .fill(look.brand)
                        .origin(0., 0.5)
                        .live_w_frac(&self.progress),
                ),
            )
        } else {
            still.hover_group().child(
                el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(9.)
                    .fill(look.backdrop_top.alpha(0.25))
                    .group_opacity(1., 0.),
            )
        }
    }
}

/// How the banner sits in the window: what it takes of the page, where its buttons are, and how
/// tall a logo over the words can be.
struct Banner {
    flow: f32,
    actions: f32,
    logo: f32,
}

impl Banner {
    fn of(scene: Scene) -> Self {
        Self::fitted(scene.height, scene.look.line(theme::BASE) / 20.)
    }

    /// For a window `height` tall with words `scale` times their size.
    fn fitted(height: f32, scale: f32) -> Self {
        let words = (92. * scale + 42.).max(134.);
        let flow = (height * 0.52)
            .clamp(440., 600.)
            .max(SPOTLIGHT_BAR_H + 64. + words + ACTIONS_UP);
        let actions = flow - ACTIONS_UP;
        Self {
            flow,
            actions,
            logo: (actions - words - SPOTLIGHT_BAR_H).clamp(56., 140.),
        }
    }
}

/// How many cards go across a row of Home `inner` wide, and how wide each is.
fn across(inner: f32, columns: usize) -> f32 {
    ((inner - CARD_GAP * columns.saturating_sub(1) as f32) / columns.max(1) as f32).max(1.)
}

/// The Continue Watching cards across a window `width` wide.
fn watching_columns(width: f32) -> usize {
    match width {
        w if w >= 1600. => 5,
        w if w >= 1150. => 4,
        w if w >= 850. => 3,
        _ => 2,
    }
}

/// The posters across a window `width` wide.
fn poster_columns(width: f32) -> usize {
    let target = (width * 0.096).clamp(140., 190.);
    (((width - 2. * SIDE + CARD_GAP) / (target + CARD_GAP)).round() as usize).max(2)
}
/// An item's genres, at most two, for the hero's meta line.
fn hero_genres(item: &BaseItemDto) -> Option<String> {
    (!item.genres.is_empty()).then(|| item.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "))
}

/// A Latest shelf, its title leading to the library it's from, newest first.
fn latest(
    scene: Scene,
    key: &'static str,
    title: String,
    latest: &Latest,
    scroll: &ShelfScroll,
    scale: f32,
    section: usize,
) -> El {
    let link = latest.library.clone().map(|library| -> Link {
        Box::new(move |state, tx| {
            if let Some(browser) = state.browser_mut() {
                browser.open_library(&library, true, tx);
            }
        })
    });
    let cards = latest
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| item_card_playing(scene, item, Shape::Poster, scale, Position { section, index }));
    shelf(
        scene,
        Shelf {
            key,
            title,
            link,
            scroll,
            width: scene.width,
            gap: CARD_GAP,
        },
        cards,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The banner's words fit between the bar and its buttons in a short window, a tall one, and
    /// with the text at its biggest.
    #[test]
    fn the_banner_has_room_for_its_words() {
        for height in [500., 720., 860., 1080., 1440.] {
            for scale in [0.75, 1., 1.5, 2.] {
                let banner = Banner::fitted(height, scale);
                let words = 92. * scale + 42.;
                assert!(
                    banner.actions - words - banner.logo >= SPOTLIGHT_BAR_H - 0.5,
                    "{height} tall at {scale}: the logo is under the bar"
                );
            }
        }
        assert_eq!(Banner::fitted(1080., 1.).logo, 140.);
    }

    /// Five wide cards and nine posters across a 1920-point window, fewer in a narrower one, and
    /// the row always filled.
    #[test]
    fn rows_fill_the_window() {
        assert_eq!((watching_columns(1920.), poster_columns(1920.)), (5, 9));
        assert_eq!((watching_columns(1280.), poster_columns(1280.)), (4, 8));
        for width in [700., 1000., 1280., 1920., 2560.] {
            let inner = width - 2. * SIDE;
            for columns in [watching_columns(width), poster_columns(width)] {
                let taken = across(inner, columns) * columns as f32 + CARD_GAP * (columns - 1) as f32;
                assert!((taken - inner).abs() < 0.5, "{width}: {columns} take {taken}");
            }
        }
    }
}
