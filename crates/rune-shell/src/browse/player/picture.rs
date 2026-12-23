//! The player in picture-in-picture (`window.rs`): the video alone, in a small window without a
//! frame. A drag moves it and its edges resize it. A click pauses, as on the full player, and a
//! double click goes back to the full window. With the pointer over it, play/pause sits in the
//! middle, the way back and Stop at the top right, and how far it has played along the bottom.

use rune::{El, Key, KeyEvent, ResizeEdge, Tx, el, row};
use tabbyfin_core::pip;
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_i18n::tr;

use super::controls::control;
use super::{PlayerPage, with};
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{icons, spread};

/// The buttons' distance from the window's edges.
const PAD: f32 = 8.;
/// How far in from the window's edge the pointer resizes it.
const EDGE: f32 = 6.;
/// The height of the line that shows how far it has played.
const PROGRESS_H: f32 = 3.;

/// The shape of the picture `playing` would be in. None without a video.
fn shape(playing: Option<&NowPlaying>) -> Option<f32> {
    let playing = playing?;
    pip::window_aspect(&playing.source, playing.aspect)
}

/// The button that puts the video in a picture, when there's a video.
pub(super) fn button(scene: Scene, playing: &NowPlaying) -> Option<El> {
    shape(Some(playing))?;
    let button = control(
        scene,
        "picture-in-picture",
        &icons::PICTURE_IN_PICTURE_ALT,
        tr!("player-pip"),
        None,
    );
    Some(button.on_press(State::enter_picture))
}

impl State {
    fn enter_picture(&mut self, tx: &mut Tx) {
        let Some(browser) = self.browser() else {
            return;
        };
        if browser.services.is_casting() {
            return;
        }
        if let Some(aspect) = shape(browser.services.playback.now_playing()) {
            self.close_popup();
            self.window.enter_picture(aspect, tx);
        }
    }

    fn leave_picture(&mut self, tx: &mut Tx) {
        self.window.leave_picture(tx);
        with(|page, _, tx| page.show_controls(tx))(self, tx);
    }

    /// The keys that go in and out of the picture. The player has the others, in a picture too.
    pub(crate) fn picture_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let mods = event.mods;
        if self.page::<PlayerPage>().is_none() || mods.cmd || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let letter = |key: &str| matches!(&event.key, Key::Text(typed) if typed == key);
        if self.window.is_picture() {
            let leaves = event.key == Key::Escape || letter("f") || letter("p");
            if leaves {
                self.leave_picture(tx);
            }
            leaves
        } else if letter("p") {
            self.enter_picture(tx);
            true
        } else {
            false
        }
    }
}

/// The strips along the window's edges that resize it, over everything else in the picture.
fn edges() -> impl Iterator<Item = El> {
    let (from, across, corner) = (Some(0.), None, EDGE * 2.);
    let strip = |key: &'static str, edge| el().key(key).hit().window_resize(edge);
    [
        strip("resize-n", ResizeEdge::North)
            .pin(from, from, from, across)
            .h(EDGE),
        strip("resize-s", ResizeEdge::South)
            .pin(from, across, from, from)
            .h(EDGE),
        strip("resize-w", ResizeEdge::West)
            .pin(from, from, across, from)
            .w(EDGE),
        strip("resize-e", ResizeEdge::East)
            .pin(across, from, from, from)
            .w(EDGE),
        strip("resize-nw", ResizeEdge::NorthWest)
            .pin(from, from, across, across)
            .size(corner, corner),
        strip("resize-ne", ResizeEdge::NorthEast)
            .pin(across, from, from, across)
            .size(corner, corner),
        strip("resize-sw", ResizeEdge::SouthWest)
            .pin(from, across, across, from)
            .size(corner, corner),
        strip("resize-se", ResizeEdge::SouthEast)
            .pin(across, across, from, from)
            .size(corner, corner),
    ]
    .into_iter()
}

impl PlayerPage {
    /// What's over the video in a picture.
    pub(super) fn picture(&self, scene: Scene, playing: Option<&NowPlaying>) -> El {
        spread(el())
            .key("picture-layers")
            .child(self.picture_controls(scene, playing))
            .children(edges())
    }

    fn picture_controls(&self, scene: Scene, playing: Option<&NowPlaying>) -> El {
        let mut over = spread(el())
            .key("picture")
            .window_drag_thresholded()
            .on_hover_change(|state: &mut State, inside, tx: &mut Tx| {
                if !inside {
                    // The controls are for the pointer over the picture, paused or not.
                    with(|page, _, _| page.controls_until = None)(state, tx);
                }
            })
            .on_press(|state: &mut State, tx: &mut Tx| match tx.press_clicks() {
                0 | 1 => with(|page, services, tx| page.click(services, tx))(state, tx),
                2 => {
                    with(|page, services, _| services.control(UiCommand::SetPause(page.paused_before_click)))(
                        state, tx,
                    );
                    state.leave_picture(tx);
                }
                _ => {}
            });
        if self.controls_until.is_none() {
            return over;
        }
        let look = scene.look;
        over = over.fill(look.backdrop_top.alpha(0.25)).child(
            row()
                .key("picture-top")
                .pin(Some(0.), Some(0.), Some(0.), None)
                .px(PAD)
                .pt(PAD)
                .pb(PAD + 16.)
                .gap(PAD / 2.)
                .justify_end()
                .gradient(look.backdrop_top.alpha(0.7), look.backdrop_top.alpha(0.))
                .child(
                    control(
                        scene,
                        "picture-leave",
                        &icons::OPEN_IN_FULL,
                        tr!("player-pip-leave"),
                        None,
                    )
                    .no_window_drag()
                    .on_press(State::leave_picture),
                )
                .child(
                    control(scene, "picture-stop", &icons::CLOSE, tr!("player-pip-stop"), None)
                        .no_window_drag()
                        .on_press(with(|_, services, _| services.control(UiCommand::Stop))),
                ),
        );
        let Some(playing) = playing else {
            return over;
        };
        let (icon, tip) = if playing.paused {
            (&icons::PLAY_ARROW, tr!("player-play"))
        } else {
            (&icons::PAUSE, tr!("player-pause"))
        };
        over = over.child(
            spread(el()).key("picture-middle").center().child(
                control(scene, "play-pause", icon, tip, None)
                    .no_window_drag()
                    .on_press(with(|page, services, tx| {
                        services.control(UiCommand::TogglePause);
                        page.show_controls(tx);
                    })),
            ),
        );
        let Some(duration) = playing.duration.filter(|duration| !duration.is_zero()) else {
            return over;
        };
        let played = (playing.position.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
        over.child(
            el().key("picture-progress")
                .pin(Some(0.), None, Some(0.), Some(0.))
                .h(PROGRESS_H)
                .fill(look.ink.alpha(0.2))
                .inert()
                .child(el().h_full().w(scene.width * played).fill(look.brand)),
        )
    }
}
