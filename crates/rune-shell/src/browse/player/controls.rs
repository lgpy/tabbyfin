//! The bars over the picture: what plays, the seek bar, and the buttons under it.

use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind};
use rune::{El, Icon, Pixels, PointerEvent, Tx, col, el, row};
use tabbyfin_core::markers;
use tabbyfin_core::playback::Aspect;
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_i18n::item_text::{card_text, episode_label, timestamp};
use tabbyfin_i18n::tr;

use super::{PlayerPage, picture, with};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{Round, Slider, icons, motion, phrase, tag};

/// The edge of the bars, and the space between their buttons.
pub(super) const PADDING: f32 = 16.;
const GAP: f32 = 12.;
pub(super) const TOP_H: f32 = 72.;
const BOTTOM_H: f32 = 128.;
const SEEK_H: f32 = 24.;

/// A button of the bars. Like all of them it leaves the keyboard to the page.
pub(super) fn control(scene: Scene, key: &str, icon: &'static Icon, tip: impl Into<String>, on: Option<bool>) -> El {
    let size = if key == "play-pause" { 48. } else { 40. };
    let mut round = Round::new(key, icon, tip).size(size, size * 0.55);
    if let Some(on) = on {
        round = round.on(on);
    }
    // The bars' buttons are at full strength over a picture.
    let mut look = scene.look;
    look.ink_muted = look.ink;
    round.build(look).focusable(false)
}

fn command(
    command: impl Fn(&tabbyfin_engine::services::Services) -> UiCommand + 'static,
) -> impl Fn(&mut State, &mut Tx) {
    with(move |page, services, tx| {
        let command = command(services);
        services.control(command);
        page.show_controls(tx);
    })
}

impl PlayerPage {
    /// The bar while no session is running (a reconnect, or the next item still loading): Back
    /// stops playback, cancelling the reconnect, as Esc does.
    pub(super) fn reconnecting_bar(&self, scene: Scene) -> El {
        let look = scene.look;
        row()
            .key("player-reconnecting")
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(TOP_H)
            .px(PADDING)
            .gap(GAP)
            .items_center()
            .gradient(look.backdrop_top.alpha(0.7), look.backdrop_top.alpha(0.))
            .hit()
            .child(
                control(scene, "player-back", &icons::ARROW_BACK, tr!("player-back"), None)
                    .on_press(with(|page, services, tx| page.exit(services, tx))),
            )
            .child(phrase(look, theme::BASE, look.ink, tr!("player-starting")))
    }

    pub(super) fn top_bar(&self, scene: Scene, playing: Option<&NowPlaying>) -> El {
        let look = scene.look;
        let mut names = row().grow(1.).min_w(0.).gap(10.).items_center();
        let mut badges = Vec::new();
        if let Some(state) = playing {
            names = names.child(
                phrase(look, theme::LG, look.ink, state.item.name.clone())
                    .key("player-title")
                    .truncate(),
            );
            if let Some(aside) = aside(&state.item) {
                names = names.child(phrase(look, theme::SM, look.ink_muted, aside).truncate());
            }
            if state.group_item.is_some() {
                badges.push(tr!("player-badge-syncplay"));
            }
            if state.is_transcoding() {
                badges.push(tr!("player-badge-transcoding"));
            }
        }
        motion::bars(row())
            .key("player-top")
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(TOP_H)
            .px(PADDING)
            .gap(GAP)
            .items_center()
            .gradient(look.backdrop_top.alpha(0.7), look.backdrop_top.alpha(0.))
            // Presses between the buttons aren't for the picture.
            .hit()
            .child(
                control(scene, "player-back", &icons::ARROW_BACK, tr!("player-back"), None)
                    .on_press(with(|page, services, tx| page.exit(services, tx))),
            )
            .child(names)
            .children(badges.into_iter().map(|words| tag(look, None, words)))
    }

    pub(super) fn controls(&self, state: &State, scene: Scene, playing: &NowPlaying) -> El {
        let look = scene.look;
        let paused = playing.paused;
        let (icon, tip) = if paused {
            (&icons::PLAY_ARROW, tr!("player-play"))
        } else {
            (&icons::PAUSE, tr!("player-pause"))
        };
        let seconds = scene.services.playback.seek_step();
        let silent = playing.muted || playing.volume == 0.;
        let (sound, sound_tip) = if silent {
            (&icons::VOLUME_OFF, tr!("player-unmute"))
        } else {
            (&icons::VOLUME_UP, tr!("player-mute"))
        };
        let mut left = row()
            .gap(GAP)
            .items_center()
            .child(control(scene, "play-pause", icon, tip, None).on_press(command(|_| UiCommand::TogglePause)))
            .child(
                control(
                    scene,
                    "rewind",
                    &icons::FAST_REWIND,
                    tr!("player-back-seconds", seconds = seconds),
                    None,
                )
                .on_press(command(|services| UiCommand::SeekBy(-services.playback.seek_step()))),
            )
            .child(
                control(
                    scene,
                    "forward",
                    &icons::FAST_FORWARD,
                    tr!("player-forward-seconds", seconds = seconds),
                    None,
                )
                .on_press(command(|services| UiCommand::SeekBy(services.playback.seek_step()))),
            )
            .child(control(scene, "mute", sound, sound_tip, None).on_press(command(|_| UiCommand::ToggleMute)))
            .child(self.volume_slider(scene, playing))
            .child(
                phrase(look, theme::SM, look.ink, self.clock(playing))
                    .key("player-clock")
                    .pl(8.)
                    .nowrap()
                    .on_press(with(|page, _, _| page.toggle_remaining()))
                    .focusable(false),
            );
        if (playing.adjustments.speed - 1.).abs() > 1e-6 {
            left = left.child(tag(look, None, speed_text(playing.adjustments.speed)));
        }
        if playing.aspect != Aspect::Fit {
            left = left.child(tag(look, None, aspect_text(playing.aspect)));
        }
        motion::bars(col())
            .key("player-controls")
            .pin(Some(0.), None, Some(0.), Some(0.))
            .h(BOTTOM_H)
            .px(PADDING)
            .pb(PADDING)
            .gap(8.)
            .justify_end()
            .gradient(look.backdrop_top.alpha(0.), look.backdrop_top.alpha(0.8))
            .hit()
            .children(self.seek_bar(scene, playing))
            .child(
                row()
                    .key("player-buttons")
                    .w_full()
                    .h(48.)
                    .items_center()
                    .justify_between()
                    .child(left)
                    .child(self.right_buttons(state, scene, playing)),
            )
    }

    fn right_buttons(&self, state: &State, scene: Scene, playing: &NowPlaying) -> El {
        let mut right = row().gap(GAP).items_center();
        let services = scene.services;
        let alone = playing.group_item.is_none();
        if services.can_skip(false) {
            let tip = playing.previous.as_ref().filter(|_| alone).map_or_else(
                || tr!("player-previous"),
                |item| match item.kind {
                    BaseItemKind::Episode => tr!("player-previous-episode"),
                    BaseItemKind::Movie => tr!("player-previous-movie"),
                    _ => tr!("player-previous"),
                },
            );
            right = right.child(
                control(scene, "previous", &icons::SKIP_PREVIOUS, tip, None)
                    .on_press(with(|_, services, _| services.play_previous())),
            );
        }
        if services.can_skip(true) {
            let tip = playing.next.as_ref().filter(|_| alone).map_or_else(
                || tr!("player-next"),
                |item| match item.kind {
                    BaseItemKind::Episode => tr!("player-next-episode"),
                    BaseItemKind::Movie => tr!("player-next-movie"),
                    _ => tr!("player-next"),
                },
            );
            right = right.child(
                control(scene, "next", &icons::SKIP_NEXT, tip, None)
                    .on_press(with(|_, services, _| services.play_next())),
            );
        }
        let (full, full_tip) = if scene.full_screen {
            (&icons::FULLSCREEN_EXIT, tr!("player-exit-fullscreen"))
        } else {
            (&icons::FULLSCREEN, tr!("player-fullscreen"))
        };
        right
            .children(self.menu_buttons(state, scene, playing))
            .children(picture::button(scene, playing))
            .child(
                control(scene, "full-screen", full, full_tip, None).on_press(|_: &mut State, tx: &mut Tx| {
                    tx.toggle_full_screen();
                }),
            )
            .child(
                control(
                    scene,
                    "aspect",
                    &icons::ASPECT_RATIO,
                    tr!("player-aspect"),
                    Some(playing.aspect != Aspect::Fit),
                )
                .on_press(with(|page, services, tx| {
                    page.on_letter("a", services, tx);
                })),
            )
    }

    /// The time played (or left) of the whole, and the chapter.
    fn clock(&self, playing: &NowPlaying) -> String {
        let whole = playing.duration.map_or_else(|| "--:--".into(), timestamp);
        let mut time = match playing.duration {
            Some(duration) if self.show_remaining => {
                format!("-{} / {whole}", timestamp(duration.saturating_sub(playing.position)))
            }
            _ => format!("{} / {whole}", timestamp(playing.position)),
        };
        let chapter = markers::current_chapter(&playing.chapters, playing.position);
        if let Some(name) = chapter.and_then(|chapter| chapter.name.as_ref()) {
            time = format!("{time} · {name}");
        }
        time
    }

    fn seek_bar(&self, scene: Scene, playing: &NowPlaying) -> Option<El> {
        let look = scene.look;
        let duration = playing.duration.filter(|duration| !duration.is_zero())?;
        let fraction = |at: Duration| (at.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
        let shown = self.scrub.unwrap_or_else(|| fraction(playing.position));
        let chapters = playing.chapters.iter().map(|chapter| chapter.start);
        let marks = chapters
            .filter(|start| !start.is_zero() && *start < duration)
            .map(fraction)
            .collect();
        let width = scene.width - 2. * PADDING;
        let bar = Slider::new("seek", tr!("player-seek"), shown)
            .words(timestamp(duration.mul_f32(shown)))
            .thickness(6.)
            .marks(marks)
            .span(playing.ab_loop.points().map(|(a, b)| (fraction(a), b.map(fraction))))
            .on_slide(move |state, at, done, tx| {
                with(move |page, services, tx| {
                    if done {
                        page.scrub = None;
                        services.control(UiCommand::SeekTo(duration.mul_f32(at)));
                    } else {
                        page.scrub = Some(at);
                    }
                    page.show_controls(tx);
                })(state, tx);
            })
            .build(look)
            .w_full()
            .focusable(false)
            .on_pointer_move_local(|state: &mut State, event: PointerEvent, tx: &mut Tx| {
                with(move |page, _, tx| {
                    page.hover = Some((event.x / event.w.max(1.)).clamp(0., 1.));
                    page.moved(tx);
                })(state, tx);
            })
            .on_hover_change(|state: &mut State, inside: bool, tx: &mut Tx| {
                if !inside {
                    with(|page, _, _| page.hover = None)(state, tx);
                }
            });
        let mut seek = el().key("seek-row").w_full().h(SEEK_H).shrink_by(0.).child(bar);
        if let Some(at) = self.hover {
            let time = duration.mul_f32(at);
            let preview = self.trickplay.as_ref().and_then(|trickplay| trickplay.thumbnail(time));
            seek = seek.child(self.seek_preview(scene, time, at * width, width, preview));
        }
        Some(seek)
    }

    /// The time under the pointer, over the bar and kept inside it, with its trickplay thumbnail
    /// above it when one is ready.
    fn seek_preview(&self, scene: Scene, time: Duration, x: f32, width: f32, preview: Option<Pixels>) -> El {
        const HALF: f32 = 32.;
        const PREVIEW_W: f32 = 192.;
        let look = scene.look;
        let half = if preview.is_some() { PREVIEW_W / 2. } else { HALF };
        let mut column = col()
            .key("seek-preview")
            .pin(
                Some(x.clamp(half, (width - half).max(half)) - half),
                None,
                None,
                Some(SEEK_H),
            )
            .w(2. * half)
            .items_center()
            .gap(2.)
            .inert();
        if let Some(pixels) = preview {
            let aspect = self
                .trickplay
                .as_ref()
                .map_or(16. / 9., |trickplay| trickplay.aspect_ratio())
                .max(0.01);
            let height = PREVIEW_W / aspect;
            column = column.child(
                el().key("seek-preview-picture")
                    .size(PREVIEW_W, height)
                    .radius(4.)
                    .clip_rounded(4.)
                    .pixels(&pixels)
                    .border(1., look.ink_muted.alpha(0.5)),
            );
        }
        column.child(
            phrase(look, theme::XS, look.ink, timestamp(time))
                .px(6.)
                .py(2.)
                .radius(6.)
                .fill(look.surface),
        )
    }

    fn volume_slider(&self, scene: Scene, playing: &NowPlaying) -> El {
        let max = self.volume_max;
        let volume = self.volume.unwrap_or(playing.volume);
        let slider = Slider::new("volume", tr!("player-volume"), (volume / max) as f32)
            .words(format!("{volume:.0} %"))
            .thickness(6.)
            // Past 100% the sound is boosted, and may distort.
            .warns_past((max > 100.).then(|| (100. / max) as f32))
            .on_slide(move |state, at, done, tx| {
                with(move |page, services, tx| {
                    let volume = (f64::from(at) * max).round();
                    // Heard while it's dragged.
                    if done || page.volume != Some(volume) {
                        services.control(UiCommand::SetVolume(volume));
                    }
                    page.volume = (!done).then_some(volume);
                    page.show_controls(tx);
                })(state, tx);
            });
        slider.build(scene.look).w(96.).focusable(false)
    }
}

/// Beside an episode's name: its series and number.
fn aside(item: &BaseItemDto) -> Option<String> {
    (item.kind == BaseItemKind::Episode).then(|| {
        let (series, _) = card_text(item);
        match episode_label(item) {
            label if label.is_empty() => series,
            label => format!("{series} · {label}"),
        }
    })
}

pub(super) fn speed_text(speed: f64) -> String {
    format!("{}×", tabbyfin_i18n::decimal(speed.to_string()))
}

pub(super) fn aspect_text(aspect: Aspect) -> String {
    match aspect {
        Aspect::Fit => tr!("player-aspect-fit"),
        Aspect::Fill => tr!("player-aspect-fill"),
        Aspect::Stretch => tr!("player-aspect-stretch"),
        Aspect::Widescreen => "16:9".into(),
        Aspect::Standard => "4:3".into(),
    }
}
