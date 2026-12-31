//! What the player offers in the corner: skipping an intro, taking an automatic skip back, the
//! next episode, starting over.

use std::time::Duration;

use jellyfin::models::BaseItemKind;
use rune::{El, Icon, Tx, col, el, row};
use tabbyfin_engine::markers;
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_i18n::item_text::{card_text, landscape_image, timestamp};
use tabbyfin_i18n::tr;

use super::{PlayerPage, cancel_next, with};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme;
use crate::ui::{Round, countdown, icons, item_picture, motion, phrase, popover};

const UP_NEXT_W: f32 = 360.;
const STILL_H: f32 = 168.;

impl PlayerPage {
    /// Which prompt shows, if any.
    pub(super) fn offered(&self, playing: &NowPlaying) -> Option<&'static str> {
        if self.skipped.is_some() {
            Some("skipped")
        } else if playing.skippable().is_some() {
            Some("skip")
        } else if playing.show_up_next() {
            Some("up-next")
        } else {
            playing.resume_prompt().map(|_| "resumed")
        }
    }

    pub(super) fn prompt(&self, scene: Scene, playing: &NowPlaying) -> Option<El> {
        let offered = self.offered(playing)?;
        let prompt = if let Some((kind, _, _)) = self.skipped {
            note(
                scene,
                markers::skipped_label(kind),
                &icons::UNDO,
                tr!("player-undo"),
                with(|page, services, _| page.undo_skip(services)),
            )
            .key("prompt-skipped")
        } else if let Some(segment) = playing.skippable() {
            let gone = progress(playing.position, segment.start, segment.end);
            pill(
                scene,
                "skip",
                markers::skip_label(segment.kind),
                &icons::SKIP_NEXT,
                Some(gone),
            )
            .on_press(with(move |_, services, _| {
                services.control(UiCommand::SeekTo(segment.end))
            }))
        } else if playing.show_up_next() {
            self.up_next(scene, playing)?
        } else {
            let from = playing.resume_prompt()?;
            note(
                scene,
                tr!("player-resumed-from", time = timestamp(from)),
                &icons::RESTART_ALT,
                tr!("player-start-over"),
                with(|_, services, _| services.start_over()),
            )
            .key("prompt-resumed")
        };
        Some(
            motion::prompt(el())
                .key(format!("corner-{offered}"))
                .pin(None, None, Some(24.), Some(120.))
                .hit()
                .child(prompt),
        )
    }

    fn undo_skip(&mut self, services: &mut tabbyfin_engine::services::Services) {
        if let Some((_, start, _)) = self.skipped.take() {
            services.control(UiCommand::SeekTo(start));
        }
    }

    /// What plays next: its picture, with its name over the top and Play now, which counts down
    /// to autoplay, and Cancel over the bottom.
    fn up_next(&self, scene: Scene, playing: &NowPlaying) -> Option<El> {
        let look = scene.look;
        let next = playing.next.as_ref()?;
        let (name, episode) = card_text(next);
        let label = if next.kind == BaseItemKind::Episode {
            episode
        } else {
            name
        };
        let counted = playing
            .autoplays()
            .then(|| playing.up_next_from().zip(playing.duration))
            .flatten()
            .map(|(from, end)| progress(playing.position, from, end));
        let still = landscape_image(next);
        let names = col()
            .pin(Some(0.), Some(0.), Some(0.), None)
            .h(86.)
            .px(14.)
            .pt(12.)
            .gap(2.)
            .gradient(rune::Color::BLACK.alpha(0.7), rune::Color::TRANSPARENT)
            .child(phrase(look, theme::XS, look.ink_muted, tr!("player-up-next")))
            .child(
                phrase(look, theme::BASE, look.ink, label)
                    .key("up-next-name")
                    .truncate(),
            );
        let actions = row()
            .pin(Some(0.), None, Some(0.), Some(0.))
            .h(96.)
            .px(14.)
            .pb(12.)
            .gap(8.)
            .items_end()
            .justify_end()
            .gradient(rune::Color::TRANSPARENT, rune::Color::BLACK.alpha(0.8))
            .child(
                pill(scene, "play-now", tr!("player-play-now"), &icons::PLAY_ARROW, counted)
                    .on_press(with(|_, services, _| services.play_next())),
            )
            .child(
                Round::new("cancel-next", &icons::CLOSE, tr!("player-cancel"))
                    .size(40., 20.)
                    .frosted()
                    .build(look)
                    .focusable(false)
                    .on_press(with(|_, services, _| cancel_next(services))),
            );
        Some(
            popover(look).key("up-next").padding(12.).child(
                el().w(UP_NEXT_W - 24.)
                    .h(STILL_H)
                    .radius(10.)
                    .clip_rounded(10.)
                    .child(item_picture(scene, next, still.as_ref(), UP_NEXT_W - 24., STILL_H, 10.))
                    .child(names)
                    .child(actions),
            ),
        )
    }
}

/// How far `at` is from `from` to `to`.
fn progress(at: Duration, from: Duration, to: Duration) -> f32 {
    let whole = to.saturating_sub(from).as_secs_f32();
    if whole > 0. {
        (at.saturating_sub(from).as_secs_f32() / whole).clamp(0., 1.)
    } else {
        1.
    }
}

/// The prompts' main button, its icon in a ring that closes as `counted` goes to 1.
fn pill(scene: Scene, key: &str, words: String, glyph: &'static Icon, counted: Option<f32>) -> El {
    let look = scene.look;
    row()
        .key(key)
        .h(44.)
        .pl(8.)
        .pr(18.)
        .gap(8.)
        .items_center()
        .radius(22.)
        .fill(look.brand)
        .hover_fill(look.brand_hover)
        .role("button")
        .label(words.clone())
        .cursor(rune::Cursor::Pointer)
        .child(countdown(look.brand_foreground, glyph, counted.unwrap_or(0.)))
        .child(phrase(look, theme::BASE, look.brand_foreground, words).nowrap())
}

/// Something that happened, with the button that takes it back.
fn note(
    scene: Scene,
    words: String,
    glyph: &'static Icon,
    action: String,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let look = scene.look;
    popover(look).child(
        row()
            .h(48.)
            .pl(18.)
            .pr(6.)
            .gap(14.)
            .items_center()
            .child(phrase(look, theme::SM, look.ink, words).nowrap())
            .child(
                crate::ui::Button::quiet("prompt-action", action)
                    .icon(glyph)
                    .compact()
                    .build(look)
                    .focusable(false)
                    .on_press(act),
            ),
    )
}
