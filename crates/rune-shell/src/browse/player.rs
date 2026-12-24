//! The player: the picture over the whole window, the bars and prompts over it, and its keys.
//! What plays is the engine's ([`NowPlaying`]); the page keeps what belongs to showing it: when
//! the bars hide, where the user drags, which segments were skipped.
//!
//! Its buttons and sliders never take the keyboard, so the player's keys always reach the page.

mod cast;
mod chapters;
mod controls;
mod info;
mod menus;
mod picture;
mod prompt;
mod queue;
mod save_queue;
mod settings;
mod subtitle_search;
mod subtitle_sync;
mod trickplay;

use std::cell::Cell;
use std::time::Duration;

use rune::{Color, Cursor, El, Key, KeyEvent, PointerEvent, Tx, WheelEvent, el};
use tabbyfin_core::config::Config;
use tabbyfin_core::markers::{self, SegmentKind};
use tabbyfin_core::playback::{Adjustments, step_volume};
use tabbyfin_engine::playback::SLEEP_MINUTES;
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_engine::services::{AppEvent, Services};

use self::settings::{SettingsList, SettingsTab};
use self::trickplay::Trickplay;
use super::{Frame, Page, Requests, Work};
use crate::scene::Scene;
use crate::screens::State;
use crate::ui::{mascot, spread};
use crate::video::Video;

/// How much a key or a wheel notch changes the volume, in percent.
const VOLUME_STEP: f64 = 5.;
/// How long a step up rests on 100% before the next goes on into the boost, so a held key stops
/// there.
const BOOST_PAUSE: f64 = 0.4;
/// Points of wheel travel that make one step, and the most steps one scroll makes.
const POINTS_PER_STEP: f32 = 90.;
const MAX_STEPS: f32 = 4.;
/// How long the bars stay after the pointer last moved.
const HIDE_AFTER: f64 = 3.;
/// How long the notice of a segment skipped by itself, with its Undo, shows.
const SKIPPED_FOR: f64 = 6.;

pub struct PlayerPage {
    /// The playing session's video and the session's number. Kept between sessions, so the last
    /// frame stays up while the next one loads.
    video: Option<(u64, Video)>,
    /// The session the state below belongs to.
    session: Option<u64>,
    /// Where the user holds the seek bar, as a fraction: the bar follows the pointer then, and
    /// the seek goes out when it's let go.
    scrub: Option<f32>,
    /// Where on the seek bar the pointer is.
    hover: Option<f32>,
    /// The volume while the user drags its slider.
    volume: Option<f64>,
    /// 100, or the boost Settings allows.
    volume_max: f64,
    /// When a step up last stopped on 100%.
    held_at_full: Option<f64>,
    /// Wheel travel that hasn't made a step yet.
    scrolled: f32,
    /// Whether playback was paused before the last click on the picture, which a double click
    /// restores.
    paused_before_click: bool,
    /// Where each segment skipped by itself starts, so going back into one doesn't skip it
    /// again, and the playthrough they belong to.
    auto_skipped: Vec<Duration>,
    playthrough: Option<u64>,
    /// The segment just skipped by itself, and until when its notice shows.
    skipped: Option<(SegmentKind, Duration, f64)>,
    /// The prompt last offered, to move a change of it.
    offered: Option<&'static str>,
    /// The bars show until this time; `None` once they're hidden.
    controls_until: Option<f64>,
    /// Show the time left instead of the time played.
    show_remaining: bool,
    /// Whether the window was full screen when it was last drawn, for the keys.
    full_screen: Cell<bool>,
    /// The settings panel's open tab, and the select list opened inside it.
    settings_tab: SettingsTab,
    settings_list: Option<SettingsList>,
    /// The playback info overlay, and when to ask the player for its numbers next.
    info_shown: bool,
    info_poll_at: f64,
    /// The minutes the sleep timer last counted, which a step from "off" or the end of the item
    /// goes back to.
    sleep_minutes: u64,
    /// Seek-bar previews, once the session knows the server has tiles for this version.
    trickplay: Option<Trickplay>,
}

impl PlayerPage {
    pub fn new(clock: f64) -> Self {
        let config = Config::load();
        Self {
            video: None,
            session: None,
            scrub: None,
            hover: None,
            volume: None,
            volume_max: config.volume_max(),
            held_at_full: None,
            scrolled: 0.,
            paused_before_click: false,
            auto_skipped: Vec::new(),
            playthrough: None,
            skipped: None,
            offered: None,
            controls_until: Some(clock + HIDE_AFTER),
            show_remaining: config.show_remaining_time.unwrap_or(false),
            full_screen: Cell::new(false),
            settings_tab: SettingsTab::General,
            settings_list: None,
            info_shown: false,
            info_poll_at: 0.,
            sleep_minutes: SLEEP_MINUTES[0],
            trickplay: None,
        }
    }

    fn show_controls(&mut self, tx: &mut Tx) {
        if self.controls_until.is_none() {
            tx.animated();
        }
        let until = tx.clock() + HIDE_AFTER;
        self.controls_until = Some(until);
        tx.wake_at(until);
    }

    /// A new session (the next episode, a reconnect, another version): its video, and what
    /// belonged to the last one goes.
    fn follow(&mut self, work: &mut Work) {
        let Some(state) = work.services.playback.now_playing() else {
            return;
        };
        if self.session == Some(state.session) {
            return;
        }
        self.session = Some(state.session);
        self.video = Some((
            state.session,
            Video::new(state.video.clone(), work.requests.wake.clone()),
        ));
        if self.playthrough != Some(state.playthrough) {
            self.auto_skipped.clear();
            self.playthrough = Some(state.playthrough);
        }
        (self.scrub, self.hover, self.volume, self.skipped) = (None, None, None, None);
        self.paused_before_click = false;
        self.trickplay = None;
        self.settings_tab = SettingsTab::General;
        self.settings_list = None;
        work.close_popup();
        // Settings may have changed since the last one.
        let config = Config::load();
        self.show_remaining = config.show_remaining_time.unwrap_or(false);
        self.volume_max = config.volume_max();
        self.show_controls(work.tx);
    }

    /// Skips each segment of a kind set to be skipped once, as it starts. Not in a SyncPlay
    /// group, where every member would ask the group to seek.
    fn auto_skip(&mut self, work: &mut Work) {
        if self.skipped.is_some_and(|(_, _, until)| work.clock >= until) {
            self.skipped = None;
        }
        let Some(state) = work.services.playback.now_playing() else {
            return;
        };
        if state.group_item.is_some() {
            return;
        }
        if let Some(segment) = state.auto_skippable()
            && !self.auto_skipped.contains(&segment.start)
        {
            self.auto_skipped.push(segment.start);
            let until = work.clock + SKIPPED_FOR;
            self.skipped = Some((segment.kind, segment.start, until));
            work.tx.wake_at(until);
            work.services.control(UiCommand::SeekTo(segment.end));
        }
    }

    /// Hides the bars once their time is up, unless playback is paused, a menu is open or the
    /// user holds a slider.
    fn hide_controls(&mut self, work: &mut Work) {
        let Some(until) = self.controls_until else {
            return;
        };
        let paused = work.services.playback.now_playing().is_some_and(|state| state.paused);
        if paused || work.menu_open || self.scrub.is_some() || self.volume.is_some() {
            // The time starts once none of that holds.
            self.controls_until = Some(work.clock + HIDE_AFTER);
        } else if work.clock >= until {
            self.controls_until = None;
            work.tx.animated();
        } else {
            work.tx.wake_at(until);
        }
    }

    /// A step from a key or the wheel. A step up stops on 100% before the boost.
    fn step_volume(&mut self, delta: f64, services: &mut Services, tx: &mut Tx) {
        let Some(volume) = services.playback.now_playing().map(|state| state.volume) else {
            return;
        };
        let (now, max) = (tx.clock(), self.volume_max);
        let mut to = step_volume(volume, delta, max);
        if delta > 0. && volume <= 100. && to >= 100. && max > 100. {
            let rested = self.held_at_full.is_none_or(|held| now - held >= BOOST_PAUSE);
            if volume < 100. || !rested {
                to = 100.;
                self.held_at_full = Some(now);
            } else {
                self.held_at_full = None;
            }
        }
        services.control(UiCommand::SetVolume(to));
        self.show_controls(tx);
    }

    /// Back: leaves full screen first, then dismisses the up-next card, then stops, which closes
    /// the player.
    fn exit(&mut self, services: &mut Services, tx: &mut Tx) {
        if self.full_screen.get() {
            tx.set_full_screen(false);
        } else if services.is_casting() {
            // The cast goes on.
            services.events.push(AppEvent::LeavePlayer);
        } else if services.playback.now_playing().is_some_and(NowPlaying::show_up_next) {
            cancel_next(services);
        } else {
            services.control(UiCommand::Stop);
        }
    }

    fn adjust(&mut self, services: &mut Services, tx: &mut Tx, change: impl FnOnce(&mut Adjustments)) {
        if let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments) {
            change(&mut adjustments);
            services.adjust(adjustments);
            self.show_controls(tx);
        }
    }

    /// Switches the clock between the time played and the time left, and remembers the choice.
    fn toggle_remaining(&mut self) {
        let show = !self.show_remaining;
        match Config::update(|config| config.show_remaining_time = Some(show)) {
            Ok(_) => self.show_remaining = show,
            Err(err) => tracing::warn!("failed to save config: {err:#}"),
        }
    }

    fn moved(&mut self, tx: &mut Tx) {
        self.show_controls(tx);
    }

    fn click(&mut self, services: &mut Services, tx: &mut Tx) {
        let Some(paused) = services.playback.now_playing().map(|state| state.paused) else {
            return;
        };
        self.paused_before_click = paused;
        services.control(UiCommand::TogglePause);
        self.show_controls(tx);
    }

    fn double_click(&mut self, services: &mut Services, tx: &mut Tx) {
        // The first click toggled pause. Set rather than toggled back: in a SyncPlay group the
        // first change may not have come back from the server yet.
        services.control(UiCommand::SetPause(self.paused_before_click));
        tx.toggle_full_screen();
        self.show_controls(tx);
    }

    fn wheel(&mut self, event: &WheelEvent, services: &mut Services, tx: &mut Tx) {
        let (left, steps) = scroll_steps(self.scrolled, event.dy / POINTS_PER_STEP);
        self.scrolled = left;
        if steps != 0 {
            self.step_volume(f64::from(steps) * VOLUME_STEP, services, tx);
        }
    }
}

/// Adds a scroll to what's `pending`, both in steps: what's left over, and the whole steps. A
/// turn the other way drops what was pending.
fn scroll_steps(pending: f32, moved: f32) -> (f32, i32) {
    let pending = if pending * moved < 0. { 0. } else { pending };
    let total = (pending + moved).clamp(-MAX_STEPS, MAX_STEPS);
    (total.fract(), total.trunc() as i32)
}

fn cancel_next(services: &mut Services) {
    if let Some(state) = services.playback.now_playing_mut() {
        state.next_cancelled = true;
    }
}

/// A handler that needs the page and the services.
fn with(act: impl Fn(&mut PlayerPage, &mut Services, &mut Tx) + 'static) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |state, tx| {
        if let Some((page, _, services)) = state.page_mut::<PlayerPage>() {
            act(page, services, tx);
        }
    }
}

impl Page for PlayerPage {
    fn loading(&self) -> bool {
        false
    }

    fn reload(&mut self, _: &Requests) {}

    fn poll(&mut self, work: &mut Work) -> bool {
        self.follow(work);
        let failed = self.video.as_mut().is_some_and(|(_, video)| video.failed(work.clock));
        if failed {
            self.video = None;
            work.services.fall_back_to_pixels();
        }
        self.ensure_trickplay(work);
        let trickplay = self.poll_trickplay(work);
        failed || trickplay
    }

    fn tick(&mut self, work: &mut Work) -> bool {
        self.auto_skip(work);
        let playing = work.services.playback.now_playing();
        let offered = playing.and_then(|playing| self.offered(playing));
        if offered != self.offered {
            self.offered = offered;
            work.tx.animated();
        }
        self.hide_controls(work);
        self.poll_info(work);
        if matches!(
            work.services.playback.sleep(),
            Some(tabbyfin_engine::playback::SleepTimer::In(_))
        ) {
            work.tx.wake_after(Duration::from_secs(1));
        }
        // The engine's wakes are rare enough to draw for, and nothing else comes here.
        true
    }

    fn frame(&self) -> Frame {
        Frame::Bare
    }

    fn on_key(&mut self, event: &KeyEvent, work: &mut Work) -> bool {
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        if work.services.is_casting() {
            return self.cast_key(event, work.services, work.tx);
        }
        if work.services.playback.now_playing().is_some()
            && let Key::Text(typed) = &event.key
        {
            if typed == "i" {
                let shown = !self.info_shown;
                self.set_info(shown);
                self.show_controls(work.tx);
                return true;
            }
            if typed == "q" {
                return self.queue_key(work);
            }
        }
        let (services, tx) = (&mut *work.services, &mut *work.tx);
        let Some(state) = services.playback.now_playing() else {
            // Between sessions, or waiting to reconnect.
            match &event.key {
                Key::Escape => self.exit(services, tx),
                Key::Text(typed) if typed == "f" => tx.toggle_full_screen(),
                _ => return false,
            }
            return true;
        };
        let chapter =
            |find: fn(&[markers::Chapter], Duration) -> Option<Duration>| find(&state.chapters, state.position);
        let command = match &event.key {
            Key::Text(typed) if typed == " " => UiCommand::TogglePause,
            Key::Right => UiCommand::SeekBy(services.playback.seek_step()),
            Key::Left => UiCommand::SeekBy(-services.playback.seek_step()),
            Key::Up | Key::Down => {
                let step = if event.key == Key::Up {
                    VOLUME_STEP
                } else {
                    -VOLUME_STEP
                };
                self.step_volume(step, services, tx);
                return true;
            }
            Key::PageDown | Key::PageUp => {
                let find = if event.key == Key::PageDown {
                    markers::next_chapter
                } else {
                    markers::prev_chapter
                };
                let start = chapter(find);
                self.show_controls(tx);
                match start {
                    Some(start) => UiCommand::SeekTo(start),
                    None => return true,
                }
            }
            Key::Enter => return self.skip(services),
            Key::Escape => {
                self.exit(services, tx);
                return true;
            }
            Key::Text(typed) => return self.on_letter(typed, services, tx),
            _ => return false,
        };
        services.control(command);
        self.show_controls(tx);
        true
    }

    fn view(&self, state: &State, scene: Scene) -> El {
        self.full_screen.set(scene.full_screen);
        if let Some(controller) = self.controller(state, scene) {
            return controller;
        }
        let look = scene.look.over_video();
        let scene = Scene { look, ..scene };
        let playing = scene.services.playback.now_playing();
        let shown = self.controls_until.is_some();
        let small = state.window.is_picture();
        let mut stage = el()
            .key("player")
            .w_full()
            .h_full()
            .fill(Color::BLACK)
            .cursor(if shown { Cursor::Default } else { Cursor::Hidden })
            .on_pointer_move_local(|state: &mut State, _: PointerEvent, tx: &mut Tx| {
                with(|page, _, tx| page.moved(tx))(state, tx);
            })
            .on_wheel(|state: &mut State, event: WheelEvent, tx: &mut Tx| {
                with(move |page, services, tx| page.wheel(&event, services, tx))(state, tx);
                true
            })
            .children((!small).then(|| {
                spread(el())
                    .key("picture")
                    .on_press(with(|page, services, tx| match tx.press_clicks() {
                        0 | 1 => page.click(services, tx),
                        2 => page.double_click(services, tx),
                        // A third click does nothing.
                        _ => {}
                    }))
            }));
        if let Some((_, video)) = &self.video {
            let size = (scene.width * scene.scale, scene.height * scene.scale);
            stage = stage.child(spread(video.view(size)).inert());
        }
        let has_frame = self.video.as_ref().is_some_and(|(_, video)| video.has_frame());
        if !has_frame || playing.is_none_or(|state| state.loading) {
            stage = stage.child(
                spread(el())
                    .key("player-loading")
                    .center()
                    .inert()
                    .child(mascot::loader(look, 128.)),
            );
        }
        if small {
            return stage.child(self.picture(scene, playing));
        }
        if playing.is_none() {
            stage = stage.child(self.reconnecting_bar(scene));
        } else if shown {
            stage = stage
                .child(self.top_bar(scene, playing))
                .children(playing.map(|playing| self.controls(state, scene, playing)));
        }
        stage = stage.children(playing.and_then(|playing| self.prompt(scene, playing)));
        stage.children(playing.and_then(|playing| self.info_panel(scene, playing)))
    }
}

impl PlayerPage {
    /// Enter or S: skips the intro, or plays the next episode from the up-next card, or starts
    /// over from the resume prompt.
    fn skip(&mut self, services: &mut Services) -> bool {
        let Some(state) = services.playback.now_playing() else {
            return false;
        };
        if let Some(segment) = state.skippable() {
            services.control(UiCommand::SeekTo(segment.end));
        } else if state.show_up_next() {
            services.play_next();
        } else if state.resume_prompt().is_some() {
            services.start_over();
        }
        true
    }

    fn on_letter(&mut self, typed: &str, services: &mut Services, tx: &mut Tx) -> bool {
        match typed {
            "N" => services.play_next(),
            "P" => services.play_previous(),
            "m" => services.control(UiCommand::ToggleMute),
            "s" => return self.skip(services),
            "f" => tx.toggle_full_screen(),
            "]" | "[" => self.adjust(services, tx, |a| a.speed = a.step_speed(typed == "]")),
            "x" => self.adjust(services, tx, |a| a.subtitle_delay += Adjustments::DELAY_STEP),
            "z" => self.adjust(services, tx, |a| a.subtitle_delay -= Adjustments::DELAY_STEP),
            "." | "," => services.frame_step(typed == "."),
            "l" => services.cycle_ab_loop(),
            "a" => {
                if let Some(aspect) = services.playback.now_playing().map(|state| state.aspect) {
                    services.set_aspect(aspect.next());
                }
            }
            _ => return false,
        }
        self.show_controls(tx);
        true
    }
}

#[cfg(test)]
mod tests;
