//! Casting: the bar's button and its panel of TVs, and the bar over the pages while a cast goes
//! on. The player's controller for a cast is `player/cast.rs`.

use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType};
use rune::{Color, Cursor, El, FocusGroupAxis, Icon, Key, KeyEvent, Tx, col, el, icon, row};
use tabbyfin_engine::cast::{Casting, Device};
use tabbyfin_engine::playback::UiCommand;
use tabbyfin_engine::services::Services;
use tabbyfin_i18n::item_text::timestamp;
use tabbyfin_i18n::tr;

use crate::scene::Scene;
use crate::screens::State;
use crate::theme::{self, Look};
use crate::ui::{Button, Round, Slider, icons, list_block, phrase, picture, status_dot};

/// The cast panel's width, the room its contents have inside the popover's padding.
const PANEL_W: f32 = 340.;
const PANEL_PAD: f32 = 16.;
const CONTENT_W: f32 = PANEL_W - 2. * PANEL_PAD;
/// The panel card's 16:9 thumbnail, and the TV skips' step in seconds.
const CARD_THUMB_W: f32 = 96.;
const CARD_THUMB_H: f32 = 54.;
const SKIP: f64 = 10.;
/// The now-casting bar: at most this wide, this tall and this far up from the window's bottom.
const BAR_MAX_W: f32 = 640.;
const BAR_H: f32 = 68.;
const BAR_LIFT: f32 = 24.;
const BAR_PAD: f32 = 10.;
const BAR_RADIUS: f32 = 18.;
const PROGRESS_H: f32 = 3.;
/// The gap a page keeps between its last row and the now-casting bar.
const BAR_GAP: f32 = 12.;

/// The cast button: none until a TV has been found. Lit while casting, and off in a SyncPlay
/// group, where casting can't be used.
pub fn button(_: &State, scene: Scene) -> Option<El> {
    let services = scene.services;
    if !services.cast.has_devices() {
        return None;
    }
    let look = scene.look;
    let casting = services.is_casting();
    let glyph = if casting { &icons::CAST_CONNECTED } else { &icons::CAST };
    let label = cast_button_label(services);
    let enabled = casting || !services.in_group();
    let mut round = Round::new("cast", glyph, label).size(42., 22.).frosted();
    if casting {
        round = round.on(true);
    }
    round = round.disabled(!enabled);
    let button = round.build(look);
    Some(if enabled {
        button.on_press(|state: &mut State| state.toggle_panel("cast", panel))
    } else {
        button
    })
}

/// Whether [`button`] shows.
pub fn shows_button(scene: Scene) -> bool {
    scene.services.cast.has_devices()
}

/// What the cast button says, as its tooltip and to a screen reader: in a SyncPlay group, why
/// it's off.
pub(crate) fn cast_button_label(services: &Services) -> String {
    if services.is_casting() {
        tr!("cast-button-casting")
    } else if services.in_group() {
        tr!("cast-button-off-in-group")
    } else {
        tr!("cast-button")
    }
}

fn panel(_: &State, scene: Scene) -> El {
    panel_content(scene)
        .key("cast-panel")
        .w(CONTENT_W)
        .gap(12.)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .on_key(panel_keys)
}

/// The panel's body: its heading, the now-playing card while something casts, the devices and,
/// while casting, Stop casting with the link that leaves the TV playing.
fn panel_content(scene: Scene) -> El {
    let look = scene.look;
    let services = scene.services;
    let session = services.cast.session.as_ref();
    let casting_on = session.map(|session| session.device.id.clone());
    let device = session.map_or_else(String::new, |session| session.device.name.clone());
    let reconnecting = session.is_some_and(|session| session.reconnecting.is_some());
    let casting = services.cast.casting().filter(|casting| has_item(casting)).cloned();
    let connected = casting_on.is_some();
    let status = match &casting_on {
        Some(_) if reconnecting => Some((tr!("cast-status-reconnecting"), look.warning)),
        Some(_) => Some((tr!("cast-status-casting"), look.success)),
        None => None,
    };
    let mut page = col().w_full().gap(12.).child(heading(look, status));
    if let Some(casting) = &casting {
        page = page.child(card(scene, casting, &device, reconnecting));
    }
    if services.cast.devices.is_empty() {
        page = page.child(
            col()
                .w_full()
                .py(16.)
                .center()
                .gap(10.)
                .child(icon(&icons::TV, 34.).color(look.ink_muted))
                .child(phrase(look, theme::SM, look.ink_muted, tr!("cast-looking")).key("cast-looking")),
        );
    } else {
        page = page
            .child(phrase(look, theme::XS, look.ink_muted, tr!("cast-section-network")).key("cast-section-network"));
        let rows = services.cast.devices.iter().map(|device| {
            let in_use = casting_on.as_deref() == Some(device.id.as_str());
            device_row(look, device, in_use, reconnecting)
        });
        page = page.child(el().w_full().child(list_block(look, rows)));
    }
    if connected {
        page = page
            .child(
                Button::quiet_danger("cast-stop", tr!("cast-stop"))
                    .wide()
                    .build(look)
                    .on_press(|state: &mut State, _: &mut Tx| {
                        state.close_popup();
                        if let Some(browser) = state.browser_mut() {
                            browser.services.stop_cast();
                        }
                    }),
            )
            .child(
                row().w_full().justify_center().child(
                    Button::link("cast-disconnect", tr!("cast-disconnect-leave"))
                        .build(look)
                        .on_press(|state: &mut State, _: &mut Tx| {
                            state.close_popup();
                            if let Some(browser) = state.browser_mut() {
                                browser.services.disconnect_cast();
                            }
                        }),
                ),
            );
    }
    page
}

/// A panel heading: its title with an optional state note and dot at the right, and a muted line.
fn heading(look: Look, status: Option<(String, Color)>) -> El {
    let mut top = row().w_full().items_center().gap(8.).child(
        phrase(look, theme::LG, look.ink, tr!("cast-panel-title"))
            .key("cast-panel-title")
            .grow(1.),
    );
    if let Some((note, dot)) = status {
        top = top
            .child(
                phrase(look, theme::XS, look.ink_muted, note)
                    .key("cast-panel-status")
                    .nowrap(),
            )
            .child(status_dot(dot));
    }
    col().w_full().gap(4.).child(top).child(
        phrase(look, theme::SM, look.ink_muted, tr!("cast-panel-note"))
            .key("cast-panel-note")
            .w_full(),
    )
}

/// A TV on the network: its icon, name and model or state; pressing it casts to it.
fn device_row(look: Look, device: &Device, in_use: bool, reconnecting: bool) -> El {
    let glyph = if in_use {
        &icons::CAST_CONNECTED
    } else if device.is_group() {
        &icons::SPEAKER_GROUP
    } else {
        &icons::TV
    };
    let tint = if in_use { look.brand } else { look.ink_muted };
    let detail = if in_use && reconnecting {
        tr!("cast-status-reconnecting")
    } else if in_use {
        tr!("cast-status-casting")
    } else if device.runs_receiver() {
        tr!("cast-device-running")
    } else if device.is_group() {
        tr!("cast-device-group")
    } else {
        device.model.clone()
    };
    let label = if in_use {
        tr!("cast-device-casting", device = device.name.as_str())
    } else if device.runs_receiver() {
        tr!("cast-device-reconnect", device = device.name.as_str())
    } else {
        tr!("cast-device-cast", device = device.name.as_str())
    };
    let id = device.id.clone();
    row()
        .key(format!("cast-device-{id}"))
        .w_full()
        .min_h(48.)
        .px(10.)
        .gap(10.)
        .items_center()
        .radius(theme::RADIUS)
        .fill(if in_use { look.inset_hover } else { look.inset })
        .hover_fill(look.inset_hover)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(2., -2., look.brand)
        .on_press(move |state: &mut State, _: &mut Tx| {
            // The TV in use is where the cast already is: picking it again does nothing.
            if in_use {
                return;
            }
            state.close_popup();
            if let Some(browser) = state.browser_mut() {
                browser.services.start_cast(&id);
            }
        })
        .child(icon(glyph, 20.).color(tint))
        .child(
            col()
                .grow(1.)
                .shrink()
                .gap(1.)
                .child(phrase(look, theme::SM, look.ink, device.name.clone()).truncate())
                .child(phrase(look, theme::XS, look.ink_muted, detail).truncate()),
        )
}

/// The card at the top of the panel while something casts: the item's picture, name and
/// position, then play/pause, the 10 s skips and the TV's volume. Its body opens the player.
fn card(scene: Scene, casting: &Casting, device: &str, reconnecting: bool) -> El {
    let look = scene.look;
    let request = casting.item.as_ref().and_then(thumbnail);
    let name = bar_title(casting);
    let label = bar_label(casting, device, reconnecting);
    let time = time_text(casting);
    let thumb = picture(scene, request.as_ref(), CARD_THUMB_W, CARD_THUMB_H, 6.);
    let mut info = col()
        .grow(1.)
        .shrink()
        .gap(2.)
        .child(
            phrase(look, theme::SM, look.ink, name)
                .key("cast-card-title")
                .truncate(),
        )
        .child(
            phrase(look, theme::XS, look.ink_muted, time)
                .key("cast-card-time")
                .nowrap(),
        );
    if let Some(duration) = casting.duration.filter(|duration| !duration.is_zero()) {
        let done = (casting.position().as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
        info = info.child(progress(look, done, 4., look.inset_hover));
    }
    let body = row()
        .key("cast-now-playing")
        .w_full()
        .gap(10.)
        .items_center()
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(2., 2., look.brand)
        .on_press(|state: &mut State, tx: &mut Tx| {
            state.close_popup();
            if let Some(browser) = state.browser_mut() {
                browser.player_started(tx);
            }
        })
        .child(thumb)
        .child(info);
    let (play_icon, play_tip) = if casting.paused {
        (&icons::PLAY_ARROW, tr!("cast-bar-play"))
    } else {
        (&icons::PAUSE, tr!("cast-bar-pause"))
    };
    let play = brand_round(look, "cast-card-play", play_icon, play_tip, 40., true, |state, _| {
        if let Some(browser) = state.browser_mut() {
            browser.services.control(UiCommand::TogglePause);
        }
    });
    let back = Round::new("cast-card-back", &icons::REPLAY_10, tr!("cast-back-10s"))
        .size(36., 20.)
        .build(look)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.control(UiCommand::SeekBy(-SKIP));
            }
        });
    let forward = Round::new("cast-card-forward", &icons::FORWARD_10, tr!("cast-forward-10s"))
        .size(36., 20.)
        .build(look)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.control(UiCommand::SeekBy(SKIP));
            }
        });
    let muted = casting.muted || casting.volume <= 0.;
    let volume_icon = if muted { &icons::VOLUME_OFF } else { &icons::VOLUME_UP };
    let volume = Slider::new("cast-card-volume", tr!("cast-volume"), (casting.volume / 100.) as f32)
        .words(format!("{:.0}", casting.volume))
        .thickness(4.)
        .on_slide(|state, at, _done, _tx| {
            let Some(browser) = state.browser_mut() else {
                return;
            };
            let target = (f64::from(at) * 100.).round();
            let current = browser.services.cast.casting().map_or(0., |casting| casting.volume);
            if (target - current).abs() >= 0.5 {
                browser.services.control(UiCommand::SetVolume(target));
            }
        })
        .build(look)
        .grow(1.);
    let volume_row = row()
        .grow(1.)
        .min_w(0.)
        .gap(4.)
        .items_center()
        .child(icon(volume_icon, 18.).color(look.ink_muted))
        .child(volume)
        .child(
            phrase(look, theme::SM, look.ink_muted, format!("{:.0}", casting.volume))
                .key("cast-card-volume-level")
                .nowrap(),
        );
    let controls = row()
        .w_full()
        .gap(4.)
        .items_center()
        .child(play)
        .child(back)
        .child(forward)
        .child(volume_row);
    col()
        .w_full()
        .padding(12.)
        .gap(10.)
        .radius(theme::RADIUS)
        .fill(look.inset)
        .border(1., look.surface_border)
        .child(body)
        .child(controls)
}

/// The now-casting bar, floating over the bottom of the pages while a cast goes on and the player
/// is closed: the picture, what plays and where, the time and a pause; its body brings the
/// player back.
pub fn now_casting(_: &State, scene: Scene) -> Option<El> {
    let services = scene.services;
    if !has_bar(services) {
        return None;
    }
    let session = services.cast.session.as_ref()?;
    let casting = &session.casting;
    let look = scene.look;
    let device = session.device.name.clone();
    let reconnecting = session.reconnecting.is_some();
    let name = bar_title(casting);
    let label = bar_label(casting, &device, reconnecting);
    let place = if reconnecting {
        tr!("cast-bar-reconnecting", device = device.as_str())
    } else if let Some(series) = casting.series_name.as_deref() {
        tr!("cast-bar-series", series = series, device = device.as_str())
    } else {
        tr!("cast-bar-on", device = device.as_str())
    };
    let thumb_h = BAR_H - 2. * BAR_PAD;
    let thumb_w = thumb_h * 16. / 9.;
    let request = casting.item.as_ref().and_then(thumbnail);
    let body = row()
        .key("now-casting")
        .grow(1.)
        .shrink()
        .h_full()
        .min_w(0.)
        .gap(12.)
        .items_center()
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .focus_ring(2., 2., look.brand)
        .on_press(|state: &mut State, tx: &mut Tx| {
            state.close_popup();
            if let Some(browser) = state.browser_mut() {
                browser.player_started(tx);
            }
        })
        .child(picture(scene, request.as_ref(), thumb_w, thumb_h, 8.))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(2.)
                .child(
                    phrase(look, theme::SM, look.ink, name)
                        .key("now-casting-title")
                        .truncate(),
                )
                .child(
                    row()
                        .gap(4.)
                        .items_center()
                        .child(icon(&icons::CAST_CONNECTED, 14.).color(look.brand))
                        .child(
                            phrase(look, theme::XS, look.ink_muted, place)
                                .key("now-casting-place")
                                .truncate(),
                        ),
                ),
        );
    let (pause_icon, pause_tip) = if casting.paused {
        (&icons::PLAY_ARROW, tr!("cast-bar-play"))
    } else {
        (&icons::PAUSE, tr!("cast-bar-pause"))
    };
    let pause = Round::new("now-casting-pause", pause_icon, pause_tip)
        .size(40., 24.)
        .build(look)
        .on_press(|state: &mut State, _: &mut Tx| {
            if let Some(browser) = state.browser_mut() {
                browser.services.control(UiCommand::TogglePause);
            }
        });
    let mut bar_row = row()
        .w_full()
        .h(BAR_H)
        .padding(BAR_PAD)
        .gap(12.)
        .items_center()
        .child(body);
    if casting.duration.is_some_and(|duration| !duration.is_zero()) {
        let time = time_text(casting);
        bar_row = bar_row.child(
            phrase(look, theme::SM, look.ink_muted, time)
                .key("now-casting-time")
                .nowrap(),
        );
    }
    bar_row = bar_row.child(pause);
    // On the pale page a white bar's outline and popup shadow are too faint to read: in the
    // light theme it takes a lavender edge and a deeper shadow.
    let (border, shadow) = if look.is_dark() {
        (look.surface_border, look.shadow)
    } else {
        (look.brand.alpha(0.45), look.ink_muted.alpha(0.24))
    };
    let mut bar = el()
        .key("now-casting-bar")
        .w_full()
        .max_w(BAR_MAX_W)
        .h(BAR_H)
        .shrink_by(0.)
        .radius(BAR_RADIUS)
        .fill(look.surface)
        .border(1., border)
        .shadow(8., 28., shadow)
        .child(bar_row);
    if let Some(duration) = casting.duration.filter(|duration| !duration.is_zero()) {
        let done = (casting.position().as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
        bar = bar.child(progress(look, done, PROGRESS_H, look.inset).pin(
            Some(BAR_RADIUS),
            None,
            Some(BAR_RADIUS),
            Some(1.),
        ));
    }
    Some(
        row()
            .pin(Some(BAR_LIFT), None, Some(BAR_LIFT), Some(BAR_LIFT))
            .h(BAR_H)
            .justify_center()
            .items_center()
            .child(bar),
    )
}

/// The panel's own keys: Backspace and Alt+Left close it, as Escape does.
fn panel_keys(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    if (event.mods.is_empty() && event.key == Key::Backspace) || (event.mods.alt && event.key == Key::Left) {
        state.close_popup();
        return true;
    }
    false
}

/// A thin track with its done part in the brand colour.
fn progress(look: Look, done: f32, height: f32, track: Color) -> El {
    el().w_full()
        .h(height)
        .shrink_by(0.)
        .radius(height / 2.)
        .fill(track)
        .child(
            el().h_full()
                .w_frac(done.clamp(0., 1.))
                .radius(height / 2.)
                .fill(look.brand),
        )
}

/// A round `brand` button: the panel's main control and the controller's big play/pause.
pub(crate) fn brand_round(
    look: Look,
    key: &str,
    glyph: &'static Icon,
    label: impl Into<String>,
    size: f32,
    enabled: bool,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let label = label.into();
    let button = el()
        .key(key)
        .size(size, size)
        .shrink_by(0.)
        .center()
        .radius(size / 2.)
        .fill(look.brand)
        .role("button")
        .label(label);
    if enabled {
        button
            .hover_fill(look.brand_hover)
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .focus_ring(2., 2., look.brand)
            .on_press(act)
            .child(icon(glyph, size * 0.5).color(look.brand_foreground))
    } else {
        button
            .opacity(0.45)
            .aria_disabled(true)
            .focusable(false)
            .child(icon(glyph, size * 0.5).color(look.brand_foreground))
    }
}

/// Whether the now-casting bar shows: something casts and there's an item to show.
pub(crate) fn has_bar(services: &Services) -> bool {
    services.cast.casting().is_some_and(has_item)
}

/// The room a page leaves under its contents while the now-casting bar floats over it.
pub(crate) fn room() -> f32 {
    BAR_LIFT + BAR_H + BAR_GAP
}

/// Whether the cast has an item to show: the bar and the panel's card show for one.
pub(crate) fn has_item(casting: &Casting) -> bool {
    casting.item_id.is_some() || casting.item.is_some()
}

/// What's casting: the item's name, or what the receiver reported before the server's item.
pub(crate) fn bar_title(casting: &Casting) -> String {
    casting
        .item
        .as_ref()
        .map_or_else(|| casting.name.clone(), |item| item.name.clone())
}

/// What the now-casting bar and the panel's card are called to a screen reader.
pub(crate) fn bar_label(casting: &Casting, device: &str, reconnecting: bool) -> String {
    let name = bar_title(casting);
    if reconnecting {
        tr!("cast-bar-label-reconnecting", name = name.as_str(), device = device)
    } else {
        tr!("cast-bar-label-on", name = name.as_str(), device = device)
    }
}

/// The time played and the total, as the card and bar show it.
fn time_text(casting: &Casting) -> String {
    match casting.duration {
        Some(duration) => format!("{} / {}", timestamp(casting.position()), timestamp(duration)),
        None => timestamp(casting.position()),
    }
}

/// A 16:9 picture of the item: an episode's own still, otherwise a thumb or the backdrop.
pub(crate) fn thumbnail(item: &BaseItemDto) -> Option<ImageRequest> {
    if item.kind == BaseItemKind::Episode
        && let Some(still) = item.image(ImageType::Primary)
    {
        return Some(still);
    }
    item.image(ImageType::Thumb)
        .or_else(|| {
            let parent = item.parent_thumb_item_id.as_ref()?;
            let tag = item.parent_thumb_image_tag.clone()?;
            Some(ImageRequest::new(parent, ImageType::Thumb, Some(tag)))
        })
        .or_else(|| item.backdrop_image())
}

#[cfg(test)]
mod tests;
