//! The player page while casting: a remote for the TV.
//!
//! The desktop's controller: one centred column with the item's backdrop, its title and meta,
//! the seek bar, the transport, the TV's volume and a chip per track choice. Every control is
//! the cast's: pause, seeks and the TV's volume go through `Services::control`.

use std::time::Duration;

use jellyfin::models::{BaseItemDto, BaseItemKind, MediaStreamType};
use rune::{Color, Cursor, El, Icon, Key, KeyEvent, Tx, WheelEvent, col, el, icon, row};
use tabbyfin_core::markers::{self, Chapter};
use tabbyfin_core::playback::step_volume;
use tabbyfin_engine::cast::Casting;
use tabbyfin_engine::playback::{PlayOptions, SubtitleChoice, UiCommand};
use tabbyfin_engine::tracks::{self, Choice, SUBTITLES_OFF};
use tabbyfin_i18n::item_text::{episode_label, runtime_text, timestamp};
use tabbyfin_i18n::tr;

use super::super::cast::brand_round;
use super::{POINTS_PER_STEP, PlayerPage, VOLUME_STEP, scroll_steps, with};
use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Entry, Item, Round, Slider, icons, phrase, picture, spinner, spread};

/// The column's width, and the card's height, as a share of its width.
const COLUMN_W: f32 = 560.;
const CARD_W: f32 = 480.;
const CARD_H: f32 = 9. / 16.;
/// The gaps between the column's parts.
const GAP: f32 = 20.;
const TINY: f32 = 4.;

impl PlayerPage {
    /// The controller, in the app's own theme, while something casts.
    pub(super) fn controller(&self, _: &State, scene: Scene) -> Option<El> {
        let session = scene.services.cast.session.as_ref()?;
        let casting = &session.casting;
        let look = scene.look;
        let item = casting.item.as_ref();
        let title = item.map_or_else(|| casting.name.clone(), |item| item.name.clone());
        let meta = item.map(meta_text).unwrap_or_default();
        let loading = !casting.playing;
        let card_w = CARD_W.min((scene.width - 48.).max(240.));
        let card_h = card_w * CARD_H;
        // The controller's buttons and their icons carry the normal ink, not the muted one.
        let mut buttons = look;
        buttons.ink_muted = look.ink;
        let backdrop = item.and_then(BaseItemDto::backdrop_image);
        let radius = theme::SURFACE_RADIUS;
        let mut card = el()
            .key("controller-card")
            .size(card_w, card_h)
            .shrink_by(0.)
            .radius(radius)
            .shadow(10., 36., look.shadow)
            .child(picture(scene, backdrop.as_ref(), card_w, card_h, radius));
        if loading {
            card = card.child(spread(
                el().key("controller-loading")
                    .center()
                    .inert()
                    .child(spinner(look.ink, 56.)),
            ));
        }
        let device_text = if session.reconnecting.is_some() {
            tr!("cast-bar-reconnecting", device = session.device.name.as_str())
        } else {
            session.device.name.clone()
        };
        let pill = row()
            .key("controller-device")
            .h(34.)
            .px(16.)
            .gap(8.)
            .items_center()
            .radius(17.)
            .fill(look.surface)
            .border(1., look.surface_border)
            .child(icon(&icons::CAST_CONNECTED, 18.).color(look.brand))
            .child(phrase(look, theme::SM, look.ink, device_text).nowrap());
        let back_tip = tr!("player-back");
        let back = Round::new("controller-back", &icons::ARROW_BACK, name(&back_tip))
            .tooltip(back_tip)
            .size(40., 24.)
            .build(buttons)
            .focusable(false)
            .on_press(with(|page, services, tx| page.exit(services, tx)));
        let stop = Button::quiet_danger("controller-stop", tr!("cast-stop"))
            .build(look)
            .focusable(false)
            .on_press(|state: &mut State, _: &mut Tx| {
                if let Some(browser) = state.browser_mut() {
                    browser.services.stop_cast();
                }
            });
        let top = row()
            .key("controller-top")
            .w_full()
            .items_center()
            .gap(12.)
            .child(back)
            .child(el().grow(1.).shrink().center().child(pill))
            .child(stop);
        let mut column = col()
            .w(card_w)
            .gap(0.)
            .items_center()
            .child(card)
            .child(spacer(24.))
            .child(
                phrase(look, theme::XXL, look.ink, title)
                    .key("controller-title")
                    .truncate()
                    .max_w(card_w),
            );
        if !meta.is_empty() {
            column = column.child(spacer(TINY)).child(
                phrase(look, theme::SM, look.ink_muted, meta)
                    .key("controller-meta")
                    .truncate()
                    .max_w(card_w),
            );
        }
        if let Some(duration) = casting.duration.filter(|duration| !duration.is_zero()) {
            column = column.child(spacer(GAP)).child(self.seek(look, casting, duration));
        }
        column = column
            .child(spacer(GAP + 4.))
            .child(self.transport(scene, casting, loading));
        let controls = row()
            .key("controller-controls")
            .w_full()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(16.)
            .child(volume_row(buttons, casting))
            .children(self.chips(buttons, casting, item));
        let glow = (0..=10)
            .map(|ring| {
                let at = ring as f32 / 10.;
                let falloff = (1. - at * at).powi(3);
                (at, look.glow_at(falloff))
            })
            .collect::<Vec<(f32, Color)>>();
        Some(
            col()
                .key("controller")
                .w_full()
                .h_full()
                .padding(24.)
                .gap(12.)
                .items_center()
                .gradient(look.backdrop_top, look.backdrop_bottom)
                .radial_gradient(
                    [0.5, (200. / scene.height.max(1.)).clamp(0., 1.)],
                    [420., 420. * 0.85],
                    glow,
                )
                .hit()
                .on_wheel(|state: &mut State, event: WheelEvent, tx: &mut Tx| {
                    with(move |page, services, tx| page.cast_wheel(&event, services, tx))(state, tx);
                    true
                })
                .child(top)
                .child(column)
                .child(spacer(8.))
                .child(controls),
        )
    }

    /// The seek bar with the elapsed and remaining times under its ends. Its bar follows the
    /// pointer while dragged, and seeks when let go.
    fn seek(&self, look: Look, casting: &Casting, duration: Duration) -> El {
        let fraction = self
            .scrub
            .unwrap_or_else(|| (casting.position().as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.));
        let shown = self
            .scrub
            .map_or_else(|| casting.position().min(duration), |at| duration.mul_f32(at));
        let mut slider = Slider::new("controller-seek", tr!("player-seek"), fraction)
            .words(timestamp(shown))
            .thickness(4.);
        if casting.can_seek {
            slider = slider.on_slide(move |state, at, done, tx| {
                with(move |page, services, _| {
                    if done {
                        page.scrub = None;
                        services.control(UiCommand::SeekTo(duration.mul_f32(at)));
                    } else {
                        page.scrub = Some(at);
                    }
                })(state, tx);
            });
        }
        col()
            .w_full()
            .gap(4.)
            .child(slider.build(look).w_full().focusable(false))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(phrase(look, theme::XS, look.ink_muted, timestamp(shown)).key("controller-elapsed"))
                    .child(
                        phrase(
                            look,
                            theme::XS,
                            look.ink_muted,
                            format!("-{}", timestamp(duration.saturating_sub(shown))),
                        )
                        .key("controller-remaining"),
                    ),
            )
    }

    /// Previous, back, play/pause, forward and next, centred.
    fn transport(&self, scene: Scene, casting: &Casting, loading: bool) -> El {
        let look = scene.look;
        let mut buttons = look;
        buttons.ink_muted = look.ink;
        let playing = !loading;
        let (play_icon, play_tip) = if casting.paused {
            (&icons::PLAY_ARROW, tr!("player-play"))
        } else {
            (&icons::PAUSE, tr!("player-pause"))
        };
        let play = brand_round(
            look,
            "controller-play",
            play_icon,
            name(&play_tip),
            68.,
            playing,
            |state, _| {
                if let Some(browser) = state.browser_mut() {
                    browser.services.control(UiCommand::TogglePause);
                }
            },
        )
        .focusable(false);
        let seconds = scene.services.playback.seek_step();
        let (back_icon, forward_icon) = seek_icons(seconds);
        let back_tip = tr!("player-back-seconds", seconds = seconds);
        let back = Round::new("controller-back-10", back_icon, name(&back_tip)).tooltip(back_tip);
        let forward_tip = tr!("player-forward-seconds", seconds = seconds);
        let forward = Round::new("controller-forward-10", forward_icon, name(&forward_tip)).tooltip(forward_tip);
        let back = seek_round(buttons, back, -seconds, casting.can_seek);
        let forward = seek_round(buttons, forward, seconds, casting.can_seek);
        let previous = nav_round(
            buttons,
            "controller-previous",
            &icons::SKIP_PREVIOUS,
            tr!("player-previous"),
            playing,
            false,
        );
        let next = nav_round(
            buttons,
            "controller-next",
            &icons::SKIP_NEXT,
            tr!("player-next"),
            playing,
            true,
        );
        row()
            .key("controller-transport")
            .w_full()
            .justify_center()
            .items_center()
            .gap(16.)
            .child(previous)
            .child(back)
            .child(play)
            .child(forward)
            .child(next)
    }

    /// The controller's track chips: each opens its choices under itself.
    fn chips(&self, look: Look, casting: &Casting, item: Option<&BaseItemDto>) -> Option<El> {
        let sources = item.map(|item| item.media_sources.as_slice()).unwrap_or_default();
        let versions: Vec<(String, String)> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let number = index + 1;
                let name = source
                    .name
                    .clone()
                    .unwrap_or_else(|| tr!("player-version-number", number = number));
                (source.id.clone(), name)
            })
            .collect();
        let source = sources
            .iter()
            .find(|source| Some(&source.id) == casting.media_source_id.as_ref())
            .or_else(|| sources.first());
        let source_id = source.map(|source| source.id.clone()).unwrap_or_default();
        let version_name = versions
            .iter()
            .find(|(id, _)| *id == source_id)
            .map(|(_, name)| name.clone());
        let (audio_choices, subtitle_choices) = source.map(tracks::track_choices).unwrap_or_default();
        let default_audio = source.and_then(|source| source.default_audio_stream_index);
        let default_subtitle = source
            .and_then(|source| source.default_subtitle_stream_index)
            .filter(|&index| index >= 0);
        let subtitle = casting.subtitle_choice();
        let subtitle_shown = match subtitle {
            SubtitleChoice::Stream(index) => Some(index),
            SubtitleChoice::Off => None,
            SubtitleChoice::Auto => default_subtitle,
        };
        let chosen = |choices: &[Choice], index: Option<i32>| {
            choices
                .iter()
                .find(|choice| Some(choice.value) == index)
                .map(|choice| choice.label.clone())
        };
        let audio_label = chosen(&audio_choices, casting.audio.or(default_audio))
            .or_else(|| audio_choices.first().map(|choice| choice.label.clone()));
        let subtitle_label = chosen(&subtitle_choices, subtitle_shown.or(Some(SUBTITLES_OFF)));
        let count = |kind| source.map_or(0, |source| tracks::count(source, kind));
        let chapters = item.map(|item| markers::chapters(&item.chapters)).unwrap_or_default();
        let mut chips = Vec::new();
        if count(MediaStreamType::Audio) > 1 {
            let value = audio_label.unwrap_or_else(|| tr!("player-audio"));
            chips.push(chip(
                look,
                "controller-audio",
                &icons::AUDIOTRACK,
                value,
                |state: &mut State, _: &mut Tx| {
                    state.toggle_menu("controller-audio", audio_menu);
                },
            ));
        }
        if count(MediaStreamType::Subtitle) > 0 {
            let value = subtitle_label.unwrap_or_else(|| tr!("player-subtitles"));
            chips.push(chip(
                look,
                "controller-subtitles",
                &icons::CLOSED_CAPTION,
                value,
                |state: &mut State, _: &mut Tx| {
                    state.toggle_menu("controller-subtitles", subtitle_menu);
                },
            ));
        }
        if chapters.len() >= 2 {
            chips.push(chip(
                look,
                "controller-chapters",
                &icons::VIEW_LIST,
                tr!("player-chapters"),
                |state: &mut State, _: &mut Tx| {
                    state.toggle_menu("controller-chapters", chapters_menu);
                },
            ));
        }
        if versions.len() >= 2 {
            let value = version_name.unwrap_or_else(|| tr!("player-version"));
            chips.push(chip(
                look,
                "controller-version",
                &icons::TV,
                value,
                |state: &mut State, _: &mut Tx| {
                    state.toggle_menu("controller-version", versions_menu);
                },
            ));
        }
        (!chips.is_empty()).then(|| row().key("controller-chips").items_center().gap(8.).children(chips))
    }

    /// A key from the player's keys while casting: pause, seeks, the TV's volume and mute, the
    /// TV's queue, and the chapters of what it plays.
    pub(super) fn cast_key(
        &mut self,
        event: &KeyEvent,
        services: &mut tabbyfin_engine::services::Services,
        tx: &mut Tx,
    ) -> bool {
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        if services.cast.casting().is_none() {
            return false;
        }
        match &event.key {
            Key::Text(typed) if typed == " " => services.control(UiCommand::TogglePause),
            Key::Right => services.control(UiCommand::SeekBy(services.playback.seek_step())),
            Key::Left => services.control(UiCommand::SeekBy(-services.playback.seek_step())),
            Key::Up | Key::Down => {
                let Some(volume) = services.cast.casting().map(|casting| casting.volume) else {
                    return false;
                };
                let step = if event.key == Key::Up {
                    VOLUME_STEP
                } else {
                    -VOLUME_STEP
                };
                let to = step_volume(volume, step, 100.);
                services.control(UiCommand::SetVolume(to));
            }
            Key::Text(typed) if typed == "m" => services.control(UiCommand::ToggleMute),
            Key::Text(typed) if typed == "N" => services.play_next(),
            Key::Text(typed) if typed == "P" => services.play_previous(),
            Key::PageDown | Key::PageUp => {
                let Some((chapters, position)) = services.cast.casting().map(|casting| {
                    let chapters = casting
                        .item
                        .as_ref()
                        .map(|item| markers::chapters(&item.chapters))
                        .unwrap_or_default();
                    (chapters, casting.position())
                }) else {
                    return false;
                };
                let start = if event.key == Key::PageDown {
                    markers::next_chapter(&chapters, position)
                } else {
                    markers::prev_chapter(&chapters, position)
                };
                if let Some(start) = start {
                    services.control(UiCommand::SeekTo(start));
                }
            }
            Key::Escape => self.exit(services, tx),
            _ => return false,
        }
        true
    }

    /// A wheel notch over the controller changes the TV's volume by a step, adding up trackpad
    /// travel until it makes a whole notch.
    fn cast_wheel(&mut self, event: &WheelEvent, services: &mut tabbyfin_engine::services::Services, _: &mut Tx) {
        let (left, steps) = scroll_steps(self.scrolled, event.dy / POINTS_PER_STEP);
        self.scrolled = left;
        if steps == 0 {
            return;
        }
        let Some(casting) = services.cast.casting() else {
            return;
        };
        let to = step_volume(casting.volume, f64::from(steps) * VOLUME_STEP, 100.);
        services.control(UiCommand::SetVolume(to));
    }
}

/// A spacer in the column.
fn spacer(height: f32) -> El {
    el().h(height).shrink_by(0.)
}

/// A track chip: an icon and its value on the inset surface, opening its choices.
fn chip(
    look: Look,
    key: &str,
    glyph: &'static Icon,
    value: String,
    open: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .h(36.)
        .px(14.)
        .gap(6.)
        .shrink_by(0.)
        .center()
        .radius(18.)
        .fill(look.inset)
        .hover_fill(look.inset_hover)
        .role("button")
        .label(value.clone())
        .focusable(false)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(2., 2., look.brand)
        .on_press(open)
        .child(icon(glyph, 18.).color(look.ink_muted))
        .child(phrase(look, theme::SM, look.ink, value).nowrap())
}

/// A tooltip without the key hint beside it, for a button's screen-reader name.
fn name(tooltip: &str) -> &str {
    tooltip.split(" (").next().unwrap_or(tooltip)
}

/// A skip button that seeks the TV by `seconds`, disabled when the receiver can't seek.
fn seek_round(look: Look, round: Round, seconds: f64, enabled: bool) -> El {
    let button = round.size(48., 30.).disabled(!enabled).build(look).focusable(false);
    if enabled {
        button.on_press(move |state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.control(UiCommand::SeekBy(seconds));
            }
        })
    } else {
        button
    }
}

/// Previous or next in the TV's queue, disabled while the item is still loading.
fn nav_round(look: Look, key: &str, glyph: &'static Icon, label: String, enabled: bool, forward: bool) -> El {
    let button = Round::new(key, glyph, name(&label))
        .tooltip(label)
        .size(44., 28.)
        .disabled(!enabled)
        .build(look)
        .focusable(false);
    if enabled {
        button.on_press(move |state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                if forward {
                    browser.services.play_next();
                } else {
                    browser.services.play_previous();
                }
            }
        })
    } else {
        button
    }
}

/// The TV's volume: mute, a slider applied while dragging, and the level.
fn volume_row(look: Look, casting: &Casting) -> El {
    let muted = casting.muted || casting.volume <= 0.;
    let (glyph, tip) = if muted {
        (&icons::VOLUME_OFF, tr!("player-unmute"))
    } else {
        (&icons::VOLUME_UP, tr!("player-mute"))
    };
    let mute = Round::new("controller-mute", glyph, name(&tip))
        .tooltip(tip)
        .size(32., 20.)
        .build(look)
        .focusable(false)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.control(UiCommand::ToggleMute);
            }
        });
    let volume = Slider::new(
        "controller-volume",
        tr!("player-volume"),
        (casting.volume / 100.).clamp(0., 1.) as f32,
    )
    .words(format!("{:.0}", casting.volume))
    .thickness(4.)
    .on_slide(|state, at, _done, _tx| {
        if let Some(browser) = state.browser_mut() {
            browser
                .services
                .control(UiCommand::SetVolume((f64::from(at) * 100.).round()));
        }
    })
    .build(look)
    .w(200.)
    .focusable(false);
    row()
        .key("controller-volume-row")
        .items_center()
        .gap(8.)
        .child(mute)
        .child(volume)
        .child(
            phrase(look, theme::SM, look.ink_muted, format!("{:.0}", casting.volume))
                .key("controller-volume-level")
                .w(34.),
        )
}

/// The previous and next icons for a seek step: Material has 5, 10 and 30; others get the plain
/// arrows.
fn seek_icons(seconds: f64) -> (&'static Icon, &'static Icon) {
    match seconds.round() as u32 {
        5 => (&icons::REPLAY_5, &icons::FORWARD_5),
        10 => (&icons::REPLAY_10, &icons::FORWARD_10),
        30 => (&icons::REPLAY_30, &icons::FORWARD_30),
        _ => (&icons::FAST_REWIND, &icons::FAST_FORWARD),
    }
}

/// The item's meta line (year, runtime, ratings), with an episode's series before it.
fn meta_text(item: &BaseItemDto) -> String {
    let mut parts = Vec::new();
    if item.kind == BaseItemKind::Episode {
        let label = episode_label(item);
        if !label.is_empty() {
            parts.push(label);
        }
    }
    if let Some(year) = item.production_year {
        parts.push(year.to_string());
    }
    if let Some(ticks) = item.run_time_ticks.filter(|ticks| ticks.0 > 0) {
        parts.push(runtime_text(ticks));
    }
    if let Some(rating) = &item.official_rating {
        parts.push(rating.clone());
    }
    if let Some(score) = item.community_rating {
        parts.push(format!("★ {}", tabbyfin_i18n::decimal(format!("{score:.1}"))));
    }
    let line = parts.join(" · ");
    match (&item.series_name, item.kind) {
        (Some(series), BaseItemKind::Episode) if !series.is_empty() => format!("{series} · {line}"),
        _ => line,
    }
}

/// The cast's item, its selected version and the chapters of the playing item.
fn cast_source(state: &State) -> Option<(&Casting, &BaseItemDto, Option<&jellyfin::models::MediaSourceInfo>)> {
    let services = state.browser().map(|browser| &browser.services)?;
    let casting = services.cast.casting()?;
    let item = casting.item.as_ref()?;
    let source = item
        .media_sources
        .iter()
        .find(|source| Some(&source.id) == casting.media_source_id.as_ref())
        .or_else(|| item.media_sources.first());
    Some((casting, item, source))
}

/// The audio tracks of the casting item, ticked on the one playing.
fn audio_menu(state: &State) -> Vec<Entry> {
    let Some((casting, _, source)) = cast_source(state) else {
        return Vec::new();
    };
    let Some(source) = source else {
        return Vec::new();
    };
    let selected = casting.audio.or(source.default_audio_stream_index);
    let (choices, _) = tracks::track_choices(source);
    choices
        .into_iter()
        .map(|choice| {
            let value = choice.value;
            Entry::Item(
                Item::new(
                    format!("controller-audio-{value}"),
                    choice.label,
                    move |state: &mut State, _: &mut Tx| {
                        if let Some(browser) = state.browser_mut() {
                            browser.services.change_audio(value);
                        }
                    },
                )
                .checked(selected == Some(value)),
            )
        })
        .collect()
}

/// The subtitle tracks plus Off, ticked on the one playing.
fn subtitle_menu(state: &State) -> Vec<Entry> {
    let Some((casting, _, source)) = cast_source(state) else {
        return Vec::new();
    };
    let Some(source) = source else {
        return Vec::new();
    };
    let selected = match casting.subtitle_choice() {
        SubtitleChoice::Stream(index) => index,
        SubtitleChoice::Off => SUBTITLES_OFF,
        SubtitleChoice::Auto => source
            .default_subtitle_stream_index
            .filter(|&index| index >= 0)
            .unwrap_or(SUBTITLES_OFF),
    };
    let (_, choices) = tracks::track_choices(source);
    choices
        .into_iter()
        .map(|choice| {
            let value = choice.value;
            let pick = if value == SUBTITLES_OFF {
                SubtitleChoice::Off
            } else {
                SubtitleChoice::Stream(value)
            };
            Entry::Item(
                Item::new(
                    format!("controller-subtitle-{value}"),
                    choice.label,
                    move |state: &mut State, _: &mut Tx| {
                        if let Some(browser) = state.browser_mut() {
                            browser.services.change_subtitle(pick);
                        }
                    },
                )
                .checked(value == selected),
            )
        })
        .collect()
}

/// The chapters of the casting item, ticked on the one playing.
fn chapters_menu(state: &State) -> Vec<Entry> {
    let Some(casting) = state.browser().and_then(|browser| browser.services.cast.casting()) else {
        return Vec::new();
    };
    let Some(item) = casting.item.as_ref() else {
        return Vec::new();
    };
    let chapters: Vec<Chapter> = markers::chapters(&item.chapters);
    let current = markers::current_chapter(&chapters, casting.position()).map(|chapter| chapter.index);
    chapters
        .into_iter()
        .map(|chapter| {
            let number = chapter.index + 1;
            let label = chapter
                .name
                .clone()
                .unwrap_or_else(|| tr!("player-chapter-number", number = number));
            let start = chapter.start;
            Entry::Item(
                Item::new(
                    format!("controller-chapter-{}", chapter.index),
                    label,
                    move |state: &mut State, _: &mut Tx| {
                        if let Some(browser) = state.browser_mut() {
                            browser.services.control(UiCommand::SeekTo(start));
                        }
                    },
                )
                .note(timestamp(start))
                .checked(current == Some(chapter.index)),
            )
        })
        .collect()
}

/// The item's versions, ticked on the one playing; choosing another reloads the TV's item.
fn versions_menu(state: &State) -> Vec<Entry> {
    let Some((casting, item, _)) = cast_source(state) else {
        return Vec::new();
    };
    let selected = item
        .media_sources
        .iter()
        .find(|source| Some(&source.id) == casting.media_source_id.as_ref())
        .or_else(|| item.media_sources.first())
        .map(|source| source.id.clone())
        .unwrap_or_default();
    let mut entries = vec![Entry::Heading(tr!("player-version"))];
    entries.extend(item.media_sources.iter().enumerate().map(|(index, source)| {
        let id = source.id.clone();
        let number = index + 1;
        let name = source
            .name
            .clone()
            .unwrap_or_else(|| tr!("player-version-number", number = number));
        let chosen = id.clone();
        Entry::Item(
            Item::new(
                format!("controller-version-{index}"),
                name,
                move |state: &mut State, _: &mut Tx| {
                    if let Some(browser) = state.browser_mut() {
                        browser.services.reload(PlayOptions {
                            media_source_id: Some(chosen.clone()),
                            ..Default::default()
                        });
                    }
                },
            )
            .checked(id == selected),
        )
    }));
    entries
}
