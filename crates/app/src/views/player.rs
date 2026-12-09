//! The player page: the video, the bars over it, the seek bar, the settings and chapters menus, the
//! skip button, and the up-next and resume cards.
//!
//! The session state and commands it draws are `playback.rs`'s: pause, seek and stop go through
//! [`Services::control`], so a SyncPlay group gets them as group requests, and tracks, speed and
//! delays through [`Services::change_audio`], [`Services::change_subtitle`] and
//! [`Services::adjust`].
//!
//! The shell makes the page on `AppEvent::PlaybackStarted` and drops it on `PlaybackEnded`, so it
//! lives through autoplay and reconnects; what belongs to one item (the trickplay sheets, the
//! auto-skipped segment, a scrub in progress) starts over when the session changes. The video
//! widget is keyed by `NowPlaying::session`, and the last frame stays up while the next session
//! loads.
//!
//! The page is not on the shell's page stack: playback opens it and closes it. Its keys are
//! `keys::Scope::Player`, routed by the shell; the shell's Back stops playback. The menus hang
//! from their buttons as anchored panels ([`panel`]) or popup menus, and every widget here is
//! non-focusable, like the dialogs: the player's keys are `keys.rs`'s. The subtitle search and
//! sync dialogs draw over the player while open; their keys come through [`Page::overlay_key`]
//! (see the note there on the shell routing it needs).
//!
//! What happens at each kind of segment (`config::SkipActions`) is read when a session starts, and
//! the clock's "time left" when the page opens; the clock saves its choice when clicked. A segment
//! skipped by itself is announced by a notice with Undo.
//!
//! **While casting** the page is a remote for the TV rather than a video player (`controller.rs`):
//! there's no picture here, so it draws in the app's own theme, not over `over_video`. The desktop
//! shows the item's backdrop as a card in one column, with its title, meta, seek bar, transport,
//! the TV's volume and a chip for each track; a phone puts the backdrop across the top and the
//! controls over a sheet under it, with full-width rows for the tracks. Both go through the same
//! `Services` calls, which send them to the TV, and leave out what the receiver has no control for
//! (speed, the delays, subtitle size, fullscreen). Controls stay up: there's no video to watch
//! behind them. Back leaves the page while the cast goes on; the shell's now-casting bar brings
//! it back.
//!
//! Rune's frame model shapes a few things the egui version did in `show`: the page's per-session
//! resets, auto-skip, trickplay polling and the controls' hide timer run from [`Page::poll`];
//! the video widget (created per session, needing the wake `poll` hasn't) and the fullscreen
//! state (read from the view's `Cx`) are stashed from [`Page::view`] in cells; and the controls'
//! fade is computed in the view from when they last turned (`Fade` below), with `poll` waking
//! the UI while it runs.

mod controller;
mod phone;
mod queue;
mod touch;

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemKind, MediaStreamType};
use rune::{Cx, El, Key, Side, Tx, col, el, row, text};

use crate::app::{SignedIn, State};
use crate::config::Config;
use crate::i18n::{self, tr};
use crate::info;
use crate::item_menu;
use crate::keys::{Action, Press, Scope};
use crate::markers::{self, Segment, SegmentKind};
use crate::motion;
use crate::playback::{
    Adjustments, Aspect, NowPlaying, PlayOptions, SLEEP_MINUTES, SleepTimer, SubtitleChoice, UiCommand, Version,
    step_volume,
};
use crate::services::{AppEvent, Services};
use crate::task::{self, Deadline, Wake, wake_after};
use crate::theme::over_video;
use crate::theme::{Tokens, text as text_style};
use crate::toasts::Toast;
use crate::tracks::{self, Choice, SUBTITLES_OFF};
use crate::trickplay::Trickplay;
use crate::views::Page;
use crate::views::subtitle_search::{Finished as SearchFinished, SubtitleSearch};
use crate::views::subtitle_sync::{self, SubtitleSync};
use crate::widgets::badge;
use crate::widgets::countdown_pill;
use crate::widgets::mascot;
use crate::widgets::media_row;
use crate::widgets::prompt;
use crate::widgets::round_button;
use crate::widgets::segmented;
use crate::widgets::stepper::{self, Step};
use crate::widgets::subtitles::Subtitles;
use crate::widgets::tabs;
use crate::widgets::text::{card_text, episode_label, timestamp};
use crate::widgets::track_picker;
use crate::widgets::video::Video;

/// Volume percent per key press, wheel notch or remote volume step.
pub const VOLUME_STEP: f64 = 5.;

/// How long the volume rests on 100% before a step up takes it into the boost: a held key or a
/// flick of the wheel stops there, and a fresh press after a pause goes on.
const BOOST_PAUSE: Duration = Duration::from_millis(400);

/// The slider's points either side of the 100% mark that all mean 100%, so a drag parks there
/// and has to be pulled on past it. More after the mark than before, since that's the way in.
const BOOST_BAND_BEFORE: f32 = 3.;
const BOOST_BAND_AFTER: f32 = 10.;
/// Trackpad points per wheel notch, for platforms that send pixel deltas (macOS): three lines of
/// 30. Line deltas are notches already (X11, Windows and Wayland report one per notch), so only
/// the precise deltas are divided.
pub const PIXELS_PER_NOTCH: f32 = 90.;
/// The most volume steps one wheel event makes, so a fast flick on a free-spinning wheel or a
/// trackpad's burst of pixels can't jump the volume from silent to full.
pub const MAX_STEPS_PER_SCROLL: f32 = 4.;

/// The mascot's size over the video.
const LOADER_SIZE: f32 = 128.;

/// How long the controls stay up without the mouse moving (and while nothing is paused).
const HIDE_CONTROLS_AFTER: Duration = Duration::from_secs(3);
/// The top bar's height: its padding and a control button.
const TOP_BAR_H: f32 = 2. * PADDING + CONTROL;
const PADDING: f32 = 16.;
/// The gap between a bar's controls.
const GAP: f32 = crate::theme::SPACE.md;
/// The seek bar's row: 24 points high around its track.
const SEEK_H: f32 = 24.;
/// The slider track inside that row, and its thumb: a 16-point white dot.
const TRACK_H: f32 = 6.;
const THUMB_R: f32 = 8.;
/// The bottom bar's height: its top padding, the seek bar, the gap below it, the controls and
/// the bottom padding.
const BOTTOM_BAR_H: f32 = 32. + SEEK_H + 8. + PLAY_CONTROL + PADDING;
/// A control's square, and play/pause's larger one; icons are this share of a side.
const CONTROL: f32 = 40.;
const PLAY_CONTROL: f32 = 48.;
const CONTROL_ICON: f32 = 0.55;
/// The volume slider's width, and the row it sits in (a slider's 24-point track).
const VOLUME_W: f32 = 96.;
const VOLUME_H: f32 = 24.;
/// The version picker: a small select, 140 points wide.
const VERSION_W: f32 = 140.;
const VERSION_H: f32 = 24.;
/// The chapter marks' height, and the width of the seek-bar preview thumbnail.
const CHAPTER_MARK_H: f32 = 8.;
const PREVIEW_W: f32 = 192.;
/// The prompt's distance from the window's right edge, and from its bottom: above the controls
/// when they show, near the bottom edge otherwise.
const PROMPT_MARGIN: f32 = 24.;
const PROMPT_ABOVE_CONTROLS: f32 = 120.;
const PROMPT_AT_THE_EDGE: f32 = 32.;
const UP_NEXT_W: f32 = 320.;
const UP_NEXT_PAD: f32 = 16.;
/// The chapters menu's width, and how tall it scrolls.
const CHAPTERS_W: f32 = 340.;
/// The room round the chapters' rows inside their menu, symmetric with the panel's padding.
const CHAPTERS_PAD: f32 = 12.;
const CHAPTERS_MAX_H: f32 = 420.;
const SETTINGS_W: f32 = 340.;
/// A General tab row's height, a stepper's row's (the sleep timer's), so the tab's lines are
/// even.
const ROW_H: f32 = 36.;

/// Material Symbols glyphs for the player's icons (filled set; the codepoints the egui version's
/// MaterialIcon names stood for, matching the app's other pages where they have one).
const GLYPH_ARROW_BACK: &str = "\u{e5c4}";
const GLYPH_AUDIOTRACK: &str = "\u{e405}";
const GLYPH_CAST: &str = "\u{e307}";
const GLYPH_CLOSED_CAPTION: &str = "\u{e996}";
const GLYPH_FAST_FORWARD: &str = "\u{e01f}";
const GLYPH_FAST_REWIND: &str = "\u{e020}";
const GLYPH_FORWARD_5: &str = "\u{e058}";
const GLYPH_FORWARD_10: &str = "\u{e056}";
const GLYPH_FORWARD_30: &str = "\u{e057}";
const GLYPH_FULLSCREEN: &str = "\u{e5d0}";
const GLYPH_FULLSCREEN_EXIT: &str = "\u{e5d1}";
const GLYPH_PAUSE: &str = "\u{e034}";
const GLYPH_PLAY: &str = "\u{e037}";
const GLYPH_PLAYLIST_PLAY: &str = "\u{e05f}";
const GLYPH_REPLAY_5: &str = "\u{e05b}";
const GLYPH_REPLAY_10: &str = "\u{e059}";
const GLYPH_REPLAY_30: &str = "\u{e05a}";
const GLYPH_RESTART_ALT: &str = "\u{f053}";
const GLYPH_SEARCH: &str = "\u{ef7a}";
const GLYPH_SETTINGS: &str = "\u{e8b8}";
const GLYPH_SKIP_NEXT: &str = "\u{e044}";
const GLYPH_SKIP_PREVIOUS: &str = "\u{e045}";
const GLYPH_SYNC: &str = "\u{e627}";
const GLYPH_TUNE: &str = "\u{e429}";
const GLYPH_UNDO: &str = "\u{e166}";
const GLYPH_VIEW_LIST: &str = "\u{e8ef}";
const GLYPH_VOLUME_OFF: &str = "\u{e04f}";
const GLYPH_VOLUME_UP: &str = "\u{e050}";

/// What the player's one prompt shows. Each kind slides in when it appears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptKind {
    Skip,
    /// A segment was just skipped by itself, with Undo.
    Skipped,
    UpNext,
    Resume,
}

/// How often the info overlay asks the player for its numbers, and how wide its panel is.
const INFO_EVERY: Duration = Duration::from_secs(1);
const INFO_W: f32 = 360.;

/// How long the notice about an automatic skip stays.
const SKIPPED_NOTICE_FOR: Duration = Duration::from_secs(6);

/// The controls' fade: in over FADE_IN, out over FADE_OUT, turning from wherever it is. The
/// egui version kept this in `motion::Fade`; here the view computes the alpha from the turn's
/// start and `poll` wakes the UI while it runs.
struct Fade {
    from: f32,
    to: f32,
    start: Option<Instant>,
}

const FADE_IN: Duration = Duration::from_millis(150);
const FADE_OUT: Duration = Duration::from_millis(250);

impl Default for Fade {
    fn default() -> Self {
        Self {
            from: 0.,
            to: 1.,
            start: None,
        }
    }
}

impl Fade {
    fn alpha_at(&self, now: Instant, animations: bool) -> f32 {
        if !animations {
            return self.to;
        }
        let Some(start) = self.start else {
            return self.to;
        };
        let dur = if self.to > self.from { FADE_IN } else { FADE_OUT };
        let t = (now.duration_since(start).as_secs_f32() / dur.as_secs_f32()).clamp(0., 1.);
        self.from + (self.to - self.from) * t
    }

    fn turn(&mut self, shown: bool, now: Instant) {
        let target = if shown { 1. } else { 0. };
        if self.to != target {
            self.from = self.alpha_at(now, true);
            self.to = target;
            self.start = Some(now);
        }
    }

    fn animating(&self, now: Instant, animations: bool) -> bool {
        animations && self.start.is_some() && self.alpha_at(now, true) != self.to
    }
}

/// The player, while a playback session shows.
pub struct PlayerPage {
    /// The playing session's video, with the session's number: a new session (the next episode, a
    /// reconnect, another version) brings a new video output. Kept between sessions, so the last
    /// frame stays up while the next one loads. In a RefCell: the view (`&self`) creates it
    /// when the session changes, with the wake stashed in `wake` (poll has none).
    video: RefCell<Option<(u64, Video)>>,
    /// The wake from the last view, for the deadlines and tasks poll drives.
    wake: Cell<Option<Wake>>,
    /// Whether the window is fullscreen, as the last view read it from its Cx: the keys and
    /// handlers (which have no Cx) flip and leave it from there.
    fullscreen: Cell<bool>,
    /// The session the per-item state below belongs to.
    session: Option<u64>,
    /// The user is dragging the seek bar (or a touch drag seeks): the bar follows the pointer,
    /// not playback.
    scrub: Option<Duration>,
    /// Where the pointer is along the seek bar, as a fraction, for the hover preview bubble.
    hover_fraction: Option<f32>,
    /// The volume shown while the user drags the slider; playback's updates leave it alone then.
    adjusting_volume: bool,
    volume: f64,
    /// The most the volume reaches here (`Config::volume_max`): 100, or the boost when Settings
    /// allows it. Read with the other settings when a session starts.
    volume_max: f64,
    /// When a step up was last held on 100% ([`BOOST_PAUSE`]).
    held_at_full: Option<Instant>,
    /// Wheel lines not yet turned into a volume step, so trackpad deltas add up instead of
    /// being ignored.
    scroll_pending: f32,
    /// Whether playback was paused before the last single click on the video, which a double
    /// click restores.
    paused_before_click: bool,
    /// The start of each segment skipped automatically, so seeking back into one (Undo included)
    /// doesn't skip it again, and the playthrough they belong to: a restart that continues it (a
    /// reconnect, another track) keeps them, the item starting over (repeat, played again) doesn't.
    auto_skipped: Vec<Duration>,
    auto_skipped_playthrough: Option<u64>,
    /// The segment just skipped by itself, while its notice shows.
    skipped: Option<(SegmentKind, Duration)>,
    skipped_notice: Deadline,
    /// Seek-bar previews, once the session knows the server has tiles for this version. In a
    /// RefCell: the view draws the preview bubble from `&self`.
    trickplay: RefCell<Option<Trickplay>>,
    controls_visible: bool,
    /// The controls' opacity and offset history (see `Fade`).
    fade: RefCell<Fade>,
    /// The prompt showing, and when it appeared: each kind slides in when it appears. In a
    /// RefCell: the view tracks it.
    prompt_in: RefCell<Option<(PromptKind, Instant)>>,
    hide_controls: Deadline,
    /// A menu is open, which keeps the controls up.
    menu_open: bool,
    settings_open: bool,
    chapters_open: bool,
    queue_open: bool,
    /// The settings menu's tab, kept while the player is open.
    settings_tab: SettingsTab,
    /// Show the time left instead of the time played (a setting, toggled by clicking the clock).
    show_remaining: bool,
    /// Subtitle cues, from a player that leaves drawing them to the UI (Media3).
    subtitles: Subtitles,
    /// Taps and drags on the video, on a touch screen.
    touch: touch::Touch,
    /// The phone's sheet that's open: the settings or the chapters (`phone.rs`).
    sheet: Option<phone::Sheet>,
    /// The subtitle track the phone's subtitles button last turned off, which it turns back on.
    last_subtitle: Option<i32>,
    /// The queue panel's keyboard highlight and save dialog.
    queue: queue::QueuePanel,
    /// The *Search for subtitles* dialog, while it's open.
    subtitle_search: Option<SubtitleSearch>,
    subtitle_sync: Option<(u64, SubtitleSync)>,
    /// The playback info overlay shows, and asks the player for its numbers once a second.
    info_shown: bool,
    info_poll: Deadline,
    /// The minutes the sleep timer last counted, which a step from "off" or the end of the item
    /// goes back to.
    sleep_minutes: u64,
}

impl PlayerPage {
    pub fn new() -> Self {
        let config = Config::load();
        let mut this = Self {
            video: RefCell::new(None),
            wake: Cell::new(None),
            fullscreen: Cell::new(false),
            session: None,
            scrub: None,
            hover_fraction: None,
            adjusting_volume: false,
            volume: 0.,
            volume_max: config.volume_max(),
            held_at_full: None,
            scroll_pending: 0.,
            paused_before_click: false,
            auto_skipped: Vec::new(),
            auto_skipped_playthrough: None,
            skipped: None,
            skipped_notice: Deadline::default(),
            trickplay: RefCell::new(None),
            controls_visible: false,
            fade: RefCell::new(Fade::default()),
            prompt_in: RefCell::new(None),
            hide_controls: Deadline::default(),
            menu_open: false,
            settings_open: false,
            chapters_open: false,
            queue_open: false,
            settings_tab: SettingsTab::General,
            show_remaining: config.show_remaining_time.unwrap_or(false),
            subtitles: Subtitles::new(
                config.subtitle_color.unwrap_or_default(),
                config.subtitle_style.unwrap_or_default(),
            ),
            touch: touch::Touch::default(),
            sheet: None,
            last_subtitle: None,
            queue: queue::QueuePanel::default(),
            subtitle_search: None,
            subtitle_sync: None,
            info_shown: false,
            info_poll: Deadline::default(),
            sleep_minutes: SLEEP_MINUTES[0],
        };
        this.show_controls();
        this
    }

    /// Whether the player draws the video itself, under the window: the page's backdrop is then
    /// clear (see `Video::draws_itself`). For the shell's player frame.
    #[allow(dead_code)]
    pub fn video_draws_itself(&self) -> bool {
        self.video
            .borrow()
            .as_ref()
            .is_some_and(|(_, video)| video.draws_itself())
    }

    /// The video widget for the playing session, made when the session changes (in the view,
    /// which has the state's wake to stash for poll).
    fn sync_video(&self, state: &NowPlaying) {
        let mut video = self.video.borrow_mut();
        if video.as_ref().map(|(session, _)| *session) == Some(state.session) {
            return;
        }
        let wake = self.wake.take();
        let fallback = task::noop_wake();
        let waker = wake.as_ref().unwrap_or(&fallback);
        *video = Some((state.session, Video::new(waker, state.video.clone())));
        self.wake.set(wake);
    }

    /// Whether a frame shows, whether a GPU frame couldn't be imported, and how the picture
    /// reaches the window.
    fn video_state(&self) -> (bool, bool, Option<crate::info::OutputPath>) {
        self.video.borrow().as_ref().map_or((false, false, None), |(_, video)| {
            (video.has_frame(), video.import_failed(), video.output_path())
        })
    }

    /// The session changed: what belongs to one session starts over, and the menus close. What
    /// belongs to the playthrough (the segments already skipped) does only for another one.
    fn follow_session(&mut self, session: u64, playthrough: u64) {
        if self.session == Some(session) {
            return;
        }
        self.session = Some(session);
        self.scrub = None;
        self.hover_fraction = None;
        *self.trickplay.borrow_mut() = None;
        if self.auto_skipped_playthrough != Some(playthrough) {
            self.auto_skipped.clear();
            self.auto_skipped_playthrough = Some(playthrough);
        }
        self.skipped = None;
        self.skipped_notice.cancel();
        self.adjusting_volume = false;
        self.paused_before_click = false;
        self.settings_tab = SettingsTab::General;
        self.settings_open = false;
        self.chapters_open = false;
        self.sheet = None;
        self.menu_open = false;
        // The settings belong to the player, not to one item: read them again for a new session.
        let config = Config::load();
        self.show_remaining = config.show_remaining_time.unwrap_or(false);
        self.volume_max = config.volume_max();
        self.show_controls();
        // A new item's prompt slides in again.
        *self.prompt_in.borrow_mut() = None;
    }

    /// Skips each segment of a kind set to Skip once, as it starts, and announces it. Not in a
    /// SyncPlay group, where every member would ask the group to seek.
    fn auto_skip(&mut self, services: &mut Services, wake: &Wake) {
        if self.skipped.is_some() && self.skipped_notice.fire(wake) {
            self.skipped = None;
        }
        let segment = {
            let Some(state) = services.playback.now_playing() else {
                return;
            };
            if state.group_item.is_some() {
                return;
            }
            state.auto_skippable()
        };
        if let Some(segment) = segment
            && !self.auto_skipped.contains(&segment.start)
        {
            self.auto_skipped.push(segment.start);
            self.skipped = Some((segment.kind, segment.start));
            self.skipped_notice.set(SKIPPED_NOTICE_FOR);
            services.control(UiCommand::SeekTo(segment.end));
        }
    }

    /// While the info overlay shows, asks the player for its numbers once a second.
    fn poll_info(&mut self, services: &mut Services, wake: &Wake) {
        if !self.info_shown {
            return;
        }
        if self.info_poll.fire(wake) || !self.info_poll.is_set() {
            if let Some(state) = services.playback.now_playing() {
                state.send(UiCommand::PollInfo);
            }
            self.info_poll.set(INFO_EVERY);
        }
    }

    fn set_info(&mut self, shown: bool) {
        self.info_shown = shown;
        self.info_poll.cancel();
    }

    /// The preview thumbnails, once the session knows the playing version's tiles. The
    /// narrowest set is used: they're shown small.
    fn ensure_trickplay(&mut self, services: &Services) {
        if self.trickplay.borrow().is_some() {
            return;
        }
        let Some(state) = services.playback.now_playing() else {
            return;
        };
        let Some(info) = state
            .trickplay
            .get(&state.source.id)
            .and_then(|sets| sets.values().min_by_key(|info| info.width))
            .copied()
        else {
            return;
        };
        let Some(wake) = self.wake.take() else { return };
        let client = services.playback.client().clone();
        let (item_id, source_id) = (state.item.id.clone(), state.source.id.clone());
        *self.trickplay.borrow_mut() = Some(Trickplay::new(client, item_id, source_id, info, &wake));
        self.wake.set(Some(wake));
    }

    /// Shows the controls, and hides them again after a few seconds without the mouse moving,
    /// unless paused or a menu is open.
    fn show_controls(&mut self) {
        self.controls_visible = true;
        self.hide_controls.set(HIDE_CONTROLS_AFTER);
    }

    /// What the settings menu shows of the sleep timer and the overlay.
    fn fill_menu(&self, menu: &mut SettingsMenu, services: &Services) {
        menu.can_sync = !menu.subtitle_choices.is_empty() && subtitle_sync_allowed(services);
        menu.info = self.info_shown;
        menu.sleep_offered = services.sleep_timer_offered();
        let sleep = services.playback.sleep();
        menu.sleep = self.sleep_choice(sleep);
        menu.sleep_text = match sleep {
            None => tr!("player-sleep-off"),
            Some(SleepTimer::EndOfItem(_)) => tr!("player-sleep-end"),
            Some(SleepTimer::In(_)) => {
                let left = services.playback.sleep_left().unwrap_or_default();
                tr!("player-sleep-left", minutes = left.as_secs().div_ceil(60).max(1))
            }
        };
    }

    /// Where the sleep timer is among its choices.
    fn sleep_choice(&self, sleep: Option<&SleepTimer>) -> SleepChoice {
        match sleep {
            None => SleepChoice::Off,
            Some(SleepTimer::EndOfItem(_)) => SleepChoice::EndOfItem,
            Some(SleepTimer::In(_)) => SleepChoice::Minutes(self.sleep_minutes),
        }
    }

    fn set_sleep(&mut self, choice: SleepChoice, services: &mut Services) {
        // Not in a SyncPlay group: a pause there is every member's.
        if !services.sleep_timer_offered() {
            return;
        }
        let item = services.playback.now_playing().map(|state| state.item.id.clone());
        let timer = match (choice, item) {
            (SleepChoice::Off, _) | (_, None) => None,
            (SleepChoice::Minutes(minutes), _) => {
                self.sleep_minutes = minutes;
                Some(SleepTimer::In(Instant::now() + Duration::from_secs(minutes * 60)))
            }
            (SleepChoice::EndOfItem, Some(item)) => Some(SleepTimer::EndOfItem(item)),
        };
        services.playback.set_sleep(timer);
    }

    /// Undo on the skip notice: back to where the segment started, which isn't skipped again.
    fn undo_skip(&mut self, services: &mut Services) {
        if let Some((_, start)) = self.skipped.take() {
            self.skipped_notice.cancel();
            services.control(UiCommand::SeekTo(start));
        }
    }

    /// A step from a key or the wheel. A step up stops on 100% before the boost, and it takes a
    /// pause there ([`BOOST_PAUSE`]) before the next one goes past, so a held key parks on 100%.
    fn change_volume(&mut self, services: &mut Services, delta: f64) {
        let (volume, max) = match services.cast.casting() {
            Some(casting) => (Some(casting.volume), 100.),
            None => (
                services.playback.now_playing().map(|state| state.volume),
                self.volume_max,
            ),
        };
        let Some(volume) = volume else {
            return;
        };
        let now = Instant::now();
        let mut to = step_volume(volume, delta, max);
        if delta > 0. && volume <= 100. && to >= 100. && max > 100. {
            let resting = self
                .held_at_full
                .is_none_or(|held| now.duration_since(held) >= BOOST_PAUSE);
            if volume < 100. || !resting {
                to = 100.;
                self.held_at_full = Some(now);
            } else {
                self.held_at_full = None;
            }
        }
        services.control(UiCommand::SetVolume(to));
        self.show_controls();
    }

    /// Wheel deltas over the video (or the whole cast page): a notch is one volume step, and
    /// trackpad deltas add up until they make a whole notch.
    fn scroll_volume(&mut self, services: &mut Services, delta_y: f32, precise: bool) {
        let notches = wheel_notches(precise, delta_y);
        if notches == 0. {
            return;
        }
        let (pending, steps) = scroll_steps(self.scroll_pending, notches);
        self.scroll_pending = pending;
        if steps != 0 {
            self.change_volume(services, f64::from(steps) * VOLUME_STEP);
        }
    }

    /// Esc (or Back): leave fullscreen first, then dismiss the up-next card, then stop playback
    /// (which closes the player). While casting the cast goes on, with the now-casting bar to
    /// come back by.
    fn exit(&mut self, services: &mut Services, tx: &mut Tx) {
        if self.fullscreen.get() {
            tx.set_full_screen(false);
        } else if services.is_casting() {
            services.events.push(AppEvent::LeavePlayer);
        } else if services
            .playback
            .now_playing()
            .is_some_and(|state| state.show_up_next())
        {
            if let Some(state) = services.playback.now_playing_mut() {
                state.next_cancelled = true;
            }
        } else {
            services.control(UiCommand::Stop);
        }
    }

    /// Applies a change to the adjustments, as the settings menu and the speed and delay keys
    /// do; the playback manager clamps it and tells the session.
    fn adjust(&mut self, services: &mut Services, change: impl FnOnce(&mut Adjustments)) {
        let Some(mut adjustments) = services.playback.now_playing().map(|state| state.adjustments) else {
            return;
        };
        change(&mut adjustments);
        services.adjust(adjustments);
        self.show_controls();
    }

    /// Switches the clock between the time played and the time left, and remembers the choice.
    fn toggle_remaining(&mut self) {
        self.show_remaining = !self.show_remaining;
        let mut config = Config::load();
        config.show_remaining_time = Some(self.show_remaining);
        if let Err(err) = config.save() {
            tracing::warn!("failed to save config: {err:#}");
        }
    }

    /// Whether any of the player's own menus, sheets or dialogs are open (which keeps the
    /// controls up). The app-level popup menu (State's) isn't visible from here; see `poll`.
    fn any_menu_open(&self) -> bool {
        self.settings_open
            || self.chapters_open
            || self.queue_open
            || self.sheet.is_some()
            || self.subtitle_search.is_some()
            || self.subtitle_sync.is_some()
            || self.queue.saving.is_some()
    }

    fn menus(&self) -> Menus {
        Menus {
            chapters: self.chapters_open || self.sheet == Some(phone::Sheet::Chapters),
            settings: self.settings_open || self.sheet == Some(phone::Sheet::Settings),
        }
    }

    /// Opens the subtitle search dialog (the settings menu's *Search for subtitles.* row).
    fn open_subtitle_search(&mut self, services: &Services, wake: &Wake) {
        if let Some(item) = services.playback.now_playing().map(|state| state.item.clone()) {
            self.settings_open = false;
            self.sheet = None;
            self.subtitle_search = Some(SubtitleSearch::new(services, wake, &item));
        }
    }

    /// Opens the subtitle sync dialog for the track showing (the Subtitles tab's *Sync* row).
    fn open_subtitle_sync(&mut self, services: &Services, wake: &Wake) {
        if !subtitle_sync_allowed(services) {
            return;
        }
        let Some(state) = services.playback.now_playing() else {
            return;
        };
        let index = match state.subtitle {
            SubtitleChoice::Stream(index) => Some(index),
            SubtitleChoice::Auto => state.source.default_subtitle_stream_index,
            SubtitleChoice::Off => None,
        };
        let path = state
            .source
            .media_streams
            .iter()
            .find(|stream| {
                Some(stream.index) == index && stream.kind == MediaStreamType::Subtitle && stream.is_external_file()
            })
            .and_then(|stream| stream.path.clone());
        self.settings_open = false;
        self.sheet = None;
        let item = state.item.clone();
        let playthrough = state.playthrough;
        self.subtitle_sync = Some((playthrough, SubtitleSync::new(services, wake, &item, path)));
    }

    /// The subtitle search while it's open. A subtitle it added to what still plays is loaded
    /// into the player and selected.
    fn poll_subtitle_search(&mut self, services: &mut Services) {
        let Some(dialog) = &mut self.subtitle_search else {
            return;
        };
        let item_id = dialog.item_id().to_owned();
        match dialog.poll(services) {
            SearchFinished::Open => {}
            SearchFinished::Closed => self.subtitle_search = None,
            SearchFinished::Added(sources) => {
                self.subtitle_search = None;
                services.add_downloaded_subtitle(&item_id, &sources);
            }
        }
    }

    fn poll_subtitle_sync(&mut self, services: &mut Services) {
        let Some((playthrough, dialog)) = &mut self.subtitle_sync else {
            return;
        };
        let still_playing = services
            .playback
            .now_playing()
            .is_some_and(|state| state.playthrough == *playthrough);
        if !still_playing || !subtitle_sync_allowed(services) {
            self.subtitle_sync = None;
            return;
        }
        let item_id = dialog.item_id().to_owned();
        match dialog.poll(services) {
            subtitle_sync::Finished::Open => {}
            subtitle_sync::Finished::Closed => self.subtitle_sync = None,
            subtitle_sync::Finished::Unchanged => {
                self.subtitle_sync = None;
                services.toast(Toast::info(tr!("subtitle-sync-unchanged")));
            }
            subtitle_sync::Finished::Synced { sources, output_path } => {
                self.subtitle_sync = None;
                let toast = if services.apply_synced_subtitle(&item_id, &sources, &output_path) {
                    Toast::success(tr!("subtitle-sync-added"))
                } else {
                    Toast::info(tr!("subtitle-sync-other-version"))
                };
                services.toast(toast);
            }
        }
    }
}
impl State {
    /// The player page, for its handlers (they only ever get &mut State).
    pub(crate) fn player_page(&self) -> Option<&PlayerPage> {
        self.signed_in().shell.player()
    }

    /// The player page mutably, for its handlers.
    pub(crate) fn player_page_mut(&mut self) -> Option<&mut PlayerPage> {
        self.signed_in_mut().shell.player_mut()
    }

    /// The player and the services together, split: most of the player's handlers act on both.
    pub(crate) fn player_and_services(&mut self) -> Option<(&mut PlayerPage, &mut Services)> {
        let SignedIn { services, shell, .. } = self.signed_in_mut();
        Some((shell.player_mut()?, services))
    }

    pub(crate) fn player_show_controls(&mut self) {
        if let Some(player) = self.player_page_mut() {
            player.show_controls();
        }
    }

    pub(crate) fn player_toggle_pause(&mut self) {
        if let Some((player, services)) = self.player_and_services() {
            services.control(UiCommand::TogglePause);
            player.show_controls();
        }
    }

    pub(crate) fn player_seek_by(&mut self, seconds: f64) {
        if let Some((player, services)) = self.player_and_services() {
            services.control(UiCommand::SeekBy(seconds));
            player.show_controls();
        }
    }

    pub(crate) fn player_seek_to(&mut self, at: Duration) {
        if let Some((player, services)) = self.player_and_services() {
            services.control(UiCommand::SeekTo(at));
            player.show_controls();
        }
    }

    pub(crate) fn player_play_next(&mut self) {
        self.services_mut().play_next();
    }

    pub(crate) fn player_play_previous(&mut self) {
        self.services_mut().play_previous();
    }

    pub(crate) fn player_toggle_remaining(&mut self) {
        if let Some(player) = self.player_page_mut() {
            player.toggle_remaining();
        }
    }

    pub(crate) fn player_undo_skip(&mut self) {
        if let Some((player, services)) = self.player_and_services() {
            player.undo_skip(services);
        }
    }

    /// The up-next card's Cancel: don't play the next item at the end.
    pub(crate) fn player_cancel_up_next(&mut self) {
        if let Some(state) = self.services_mut().playback.now_playing_mut() {
            state.next_cancelled = true;
        }
    }

    pub(crate) fn player_exit(&mut self, tx: &mut Tx) {
        if let Some((player, services)) = self.player_and_services() {
            player.exit(services, tx);
        }
    }

    /// One of the settings buttons, standing for `tab`'s tab, was pressed: the lit one (the menu
    /// is open on its tab) closes the menu, and any other shows its tab. `lit` is computed by
    /// the view that drew the button.
    pub(crate) fn player_press_settings_button(&mut self, tab: SettingsTab, lit: bool) {
        if let Some(player) = self.player_page_mut() {
            player.settings_open = press_settings(&mut player.settings_tab, tab, lit);
            player.show_controls();
        }
    }

    pub(crate) fn player_set_tab(&mut self, tab: SettingsTab) {
        if let Some(player) = self.player_page_mut() {
            player.settings_tab = tab;
        }
    }

    pub(crate) fn player_toggle_chapters(&mut self) {
        if let Some(player) = self.player_page_mut() {
            player.chapters_open = !player.chapters_open;
            player.show_controls();
        }
    }

    pub(crate) fn player_close_chapters(&mut self) {
        if let Some(player) = self.player_page_mut() {
            player.chapters_open = false;
        }
    }

    /// Closes every panel the player hangs over the video (a press on the scrim behind them).
    pub(crate) fn player_close_panels(&mut self) {
        if let Some(player) = self.player_page_mut() {
            player.settings_open = false;
            player.chapters_open = false;
            player.close_queue();
        }
    }

    pub(crate) fn player_change_audio(&mut self, index: i32) {
        self.services_mut().change_audio(index);
    }

    pub(crate) fn player_change_subtitle_value(&mut self, value: i32) {
        let choice = if value == SUBTITLES_OFF {
            SubtitleChoice::Off
        } else {
            SubtitleChoice::Stream(value)
        };
        self.services_mut().change_subtitle(choice);
    }

    pub(crate) fn player_change_secondary_value(&mut self, value: i32) {
        self.services_mut()
            .change_secondary_subtitle((value != SUBTITLES_OFF).then_some(value));
    }

    pub(crate) fn player_set_aspect(&mut self, aspect: Aspect) {
        self.services_mut().set_aspect(aspect);
        self.player_show_controls();
    }

    pub(crate) fn player_set_deinterlace(&mut self, on: bool) {
        self.services_mut().set_deinterlace(on);
    }

    pub(crate) fn player_set_info(&mut self, shown: bool) {
        if let Some(player) = self.player_page_mut() {
            player.set_info(shown);
        }
    }

    pub(crate) fn player_set_speed(&mut self, speed: f64) {
        if let Some((player, services)) = self.player_and_services() {
            player.adjust(services, |a| a.speed = speed);
        }
    }

    pub(crate) fn player_adjust_audio_delay(&mut self, step: Step) {
        if let Some((player, services)) = self.player_and_services() {
            player.adjust(services, |a| a.audio_delay = stepped_delay(a.audio_delay, step));
        }
    }

    pub(crate) fn player_adjust_subtitle_delay(&mut self, step: Step) {
        if let Some((player, services)) = self.player_and_services() {
            player.adjust(services, |a| a.subtitle_delay = stepped_delay(a.subtitle_delay, step));
        }
    }

    pub(crate) fn player_adjust_subtitle_scale(&mut self, step: Step) {
        if let Some((player, services)) = self.player_and_services() {
            player.adjust(services, |a| match step {
                Step::Down => a.subtitle_scale -= Adjustments::SCALE_STEP,
                Step::Up => a.subtitle_scale += Adjustments::SCALE_STEP,
                Step::Reset => a.subtitle_scale = 1.,
            });
        }
    }

    pub(crate) fn player_adjust_subtitle_position(&mut self, step: Step) {
        if let Some((player, services)) = self.player_and_services() {
            player.adjust(services, |a| {
                a.subtitle_position = match step {
                    Step::Up => a.subtitle_position.saturating_sub(Adjustments::POSITION_STEP),
                    Step::Down => a.subtitle_position.saturating_add(Adjustments::POSITION_STEP),
                    Step::Reset => Adjustments::BOTTOM,
                }
            });
        }
    }

    pub(crate) fn player_sleep_step(&mut self, step: Step) {
        if let Some((player, services)) = self.player_and_services() {
            let choice = player.sleep_choice(services.playback.sleep()).stepped(step);
            player.set_sleep(choice, services);
        }
    }

    /// The settings menu's *Search for subtitles.* row.
    pub(crate) fn player_open_search(&mut self) {
        let wake = self.wake();
        if let Some((player, services)) = self.player_and_services() {
            player.open_subtitle_search(services, &wake);
        }
    }

    /// The settings menu's *Sync subtitle.* row.
    pub(crate) fn player_open_sync(&mut self) {
        let wake = self.wake();
        if let Some((player, services)) = self.player_and_services() {
            player.open_subtitle_sync(services, &wake);
        }
    }

    /// A seek-bar drag (or hover): the bar follows the pointer. `fraction` is the pointer's
    /// place along the bar.
    pub(crate) fn player_scrub_to(&mut self, fraction: f32, duration: Duration) {
        if let Some(player) = self.player_page_mut() {
            player.hover_fraction = Some(fraction.clamp(0., 1.));
            player.scrub = Some(time_at(0., 1., duration, fraction));
        }
    }

    /// The seek-bar drag ended (or it was clicked): seek to where it left the bar.
    pub(crate) fn player_scrub_end(&mut self) {
        if let Some((player, services)) = self.player_and_services()
            && let Some(time) = player.scrub.take()
        {
            services.control(UiCommand::SeekTo(time));
            player.show_controls();
        }
    }

    /// The hover's fraction along the seek bar (its preview bubble), from a pointer move.
    pub(crate) fn player_seek_hover(&mut self, fraction: f32) {
        if let Some(player) = self.player_page_mut() {
            player.hover_fraction = Some(fraction.clamp(0., 1.));
        }
    }

    /// The pointer left the seek bar: its preview bubble goes (unless a scrub holds it).
    pub(crate) fn player_seek_hover_clear(&mut self) {
        if let Some(player) = self.player_page_mut()
            && player.scrub.is_none()
        {
            player.hover_fraction = None;
        }
    }

    /// A volume-slider drag: the value at `x` along a slider `width` wide. Applied while
    /// dragging, so the change is audible right away, but only when the value moved.
    pub(crate) fn player_volume_drag(&mut self, x: f32, width: f32, max: f64) {
        if let Some((player, services)) = self.player_and_services() {
            let value = slider_volume(x, width, max).round();
            if value != player.volume {
                player.volume = value;
                services.control(UiCommand::SetVolume(value));
            }
            player.adjusting_volume = true;
        }
    }

    pub(crate) fn player_volume_drag_end(&mut self) {
        if let Some((player, services)) = self.player_and_services() {
            services.control(UiCommand::SetVolume(player.volume));
            player.adjusting_volume = false;
        }
    }

    /// The cast seek bar's drag (the controller's).
    pub(crate) fn player_cast_scrub(&mut self, drag: &rune::Drag, duration: Duration, width: f32) {
        if let Some((player, services)) = self.player_and_services() {
            let fraction = (drag.x / width.max(1.)).clamp(0., 1.);
            let secs = f64::from(fraction) * duration.as_secs_f64();
            player.scrub = Some(Duration::from_secs_f64(secs.max(0.)));
            if drag.phase == rune::Phase::Up
                && let Some(time) = player.scrub.take()
            {
                services.control(UiCommand::SeekTo(time));
            }
        }
    }

    /// The cast volume slider's drag.
    pub(crate) fn player_cast_volume_drag(&mut self, drag: &rune::Drag, slider_w: f32) {
        if let Some((player, services)) = self.player_and_services() {
            let value = ((drag.x / slider_w.max(1.)).clamp(0., 1.) * 100.).round() as f64;
            if value != player.volume {
                player.volume = value;
                services.control(UiCommand::SetVolume(value));
            }
            player.adjusting_volume = true;
            if drag.phase == rune::Phase::Up {
                player.adjusting_volume = false;
            }
        }
    }

    /// A wheel turn over the video (desktop) or the cast page: volume steps.
    pub(crate) fn player_wheel_volume(&mut self, event: rune::WheelEvent) {
        if let Some((player, services)) = self.player_and_services() {
            player.scroll_volume(services, event.dy, event.precise);
        }
    }

    /// A tap on the video (touch): toggles the controls, or skips from the outer thirds. A tap
    /// on a bar while the controls show, or anywhere while a menu or sheet is open, is not
    /// the video's (the bars and sheets keep their own taps, as the egui version's bar rects
    /// did): the passive press observer also sees presses on the buttons over the video.
    pub(crate) fn player_touch_tap(&mut self, x: f32, y: f32, rect: [f32; 4]) {
        let now = Instant::now();
        let seek_step = self.services().playback.seek_step();
        let Some((player, services)) = self.player_and_services() else {
            return;
        };
        if player.any_menu_open() {
            return;
        }
        if player.controls_visible && (y < 96. || y > rect[1] + rect[3] - 120.) {
            return;
        }
        player.touch_tap(services, rect, x, y, now, seek_step);
    }

    /// A drag on the video (touch): seek, volume or brightness by where and how it moves.
    pub(crate) fn player_touch_drag(&mut self, drag: &rune::Drag, rect: [f32; 4]) {
        let (position, duration, volume) = match self.services().playback.now_playing() {
            Some(state) => (state.position, state.duration, state.volume),
            None => return,
        };
        if let Some((player, services)) = self.player_and_services() {
            player.touch_drag(services, rect, drag, position, duration, volume);
        }
    }
}

impl Page for PlayerPage {
    fn title(&self) -> String {
        "Player".to_owned()
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope::Player)
    }

    fn view(&self, s: &State, cx: &mut Cx<State>) -> El {
        self.wake.set(Some(s.wake()));
        self.fullscreen.set(cx.is_full_screen());
        let services = s.services();
        let (win_w, win_h) = cx.window_size();
        let touch = cx.touch_controls();
        if services.is_casting() {
            return self.casting_view(s, cx, touch, win_w, win_h);
        }
        self.playing_view(s, cx, touch, win_w, win_h)
    }

    fn poll(&mut self, services: &mut Services, _nav: &mut Vec<crate::nav::NavRequest>, _tx: &mut Tx) -> bool {
        let mut changed = false;
        let wake = self.wake.take().unwrap_or_else(task::noop_wake);
        self.poll_subtitle_sync(services);
        self.poll_subtitle_search(services);
        if let Some(dialog) = &mut self.queue.saving
            && !dialog.poll(services)
        {
            self.queue.saving = None;
        }
        let casting = services.is_casting();
        if let Some(state) = services.playback.now_playing() {
            let (session, playthrough) = (state.session, state.playthrough);
            self.follow_session(session, playthrough);
        } else if !casting {
            // Between sessions (a reconnect, or the next item still loading): the sheets and
            // panels belong to the item that isn't there any more.
            self.sheet = None;
            self.settings_open = false;
            self.chapters_open = false;
        }
        self.auto_skip(services, &wake);
        self.poll_info(services, &wake);
        self.expire_streak();
        self.ensure_trickplay(services);
        if let Some(trickplay) = &mut *self.trickplay.borrow_mut() {
            trickplay.poll();
        }
        if let Some((_, video)) = &mut *self.video.borrow_mut() {
            changed |= video.poll();
        }
        if self.video_state().1 {
            services.fall_back_to_pixels();
        }
        let open = self.any_menu_open();
        if open != self.menu_open {
            self.menu_open = open;
            self.show_controls();
            changed = true;
        }
        let now = Instant::now();
        self.fade.borrow_mut().turn(self.controls_visible || casting, now);
        if self.hide_controls.fire(&wake) {
            if self.scrub.is_some() || self.adjusting_volume {
                // Hiding the controls would drop the drag under the user's hand.
                self.hide_controls.set(HIDE_CONTROLS_AFTER);
            } else {
                let paused = casting || services.playback.now_playing().is_some_and(|state| state.paused);
                if !paused && !self.menu_open {
                    self.controls_visible = false;
                }
            }
            changed = true;
        }
        if self.fade.borrow().animating(now, true) {
            wake_after(&wake, Duration::from_millis(16));
            changed = true;
        }
        // The sleep timer's countdown text (in the settings menu) ticks once a second.
        if self.settings_open && matches!(services.playback.sleep(), Some(SleepTimer::In(_))) {
            wake_after(&wake, Duration::from_secs(1));
            changed = true;
        }
        self.wake.set(Some(wake));
        changed
    }

    fn on_key(
        &mut self,
        action: Action,
        services: &mut Services,
        _nav: &mut Vec<crate::nav::NavRequest>,
        tx: &mut Tx,
    ) -> bool {
        // While a subtitle dialog is open it has the keyboard (its own keys come through
        // overlay_key; Esc is the kit dialog's dismissal, through on_close and poll).
        // Swallow the rest so the shell's Back can't stop playback from under the dialog.
        if self.subtitle_search.is_some() || self.subtitle_sync.is_some() {
            if action == Action::ExitPlayer {
                let busy = self.subtitle_search.as_ref().is_some_and(|d| d.busy())
                    || self.subtitle_sync.as_ref().is_some_and(|(_, d)| d.busy());
                if !busy {
                    self.subtitle_search = None;
                    self.subtitle_sync = None;
                }
            }
            return true;
        }
        if self.queue_open {
            return self.queue_action(action, services);
        }
        if let Some(keys) = services.cast.casting().map(Keys::read_cast) {
            return self.casting_key(action, keys, services, tx);
        }
        let Some(state) = services.playback.now_playing().map(Keys::read) else {
            // Between sessions or waiting to reconnect: Esc still leaves fullscreen, then stops
            // (cancelling a reconnect).
            return match action {
                Action::ExitPlayer => {
                    self.exit(services, tx);
                    true
                }
                Action::ToggleFullscreen => {
                    tx.toggle_full_screen();
                    true
                }
                _ => false,
            };
        };
        match action {
            Action::TogglePause => {
                services.control(UiCommand::TogglePause);
                self.show_controls();
            }
            Action::SeekForward => {
                services.control(UiCommand::SeekBy(services.playback.seek_step()));
                self.show_controls();
            }
            Action::SeekBackward => {
                services.control(UiCommand::SeekBy(-services.playback.seek_step()));
                self.show_controls();
            }
            Action::VolumeUp => self.change_volume(services, VOLUME_STEP),
            Action::VolumeDown => self.change_volume(services, -VOLUME_STEP),
            Action::ToggleMute => {
                services.control(UiCommand::ToggleMute);
                self.show_controls();
            }
            // Shift+N: the next episode, collection movie or queued item.
            Action::NextEpisode => services.play_next(),
            // Shift+P: the previous episode or collection movie.
            Action::PreviousEpisode => services.play_previous(),
            Action::NextChapter => {
                if let Some(start) = state.next_chapter {
                    services.control(UiCommand::SeekTo(start));
                }
                self.show_controls();
            }
            Action::PrevChapter => {
                if let Some(start) = state.prev_chapter {
                    services.control(UiCommand::SeekTo(start));
                }
                self.show_controls();
            }
            // Enter or S: skip the intro (or recap, preview), or play the next episode from the
            // up-next card, or start over from the resume prompt.
            Action::Skip => {
                if let Some(segment) = state.skippable {
                    services.control(UiCommand::SeekTo(segment.end));
                } else if state.show_up_next {
                    services.play_next();
                } else if state.resume.is_some() {
                    services.start_over();
                }
            }
            Action::ToggleFullscreen => tx.toggle_full_screen(),
            Action::ToggleInfo => self.set_info(!self.info_shown),
            Action::ExitPlayer => self.exit(services, tx),
            // Q: the queue panel, for the solo player (a group's queue is in its own panel).
            Action::ToggleQueue if services.in_group() => return false,
            Action::ToggleQueue => self.toggle_queue(services, true),
            Action::SpeedUp | Action::SpeedDown => {
                let up = action == Action::SpeedUp;
                self.adjust(services, |a| a.speed = a.step_speed(up));
            }
            Action::SubtitleDelayUp => {
                self.adjust(services, |a| a.subtitle_delay += Adjustments::DELAY_STEP);
            }
            Action::SubtitleDelayDown => {
                self.adjust(services, |a| a.subtitle_delay -= Adjustments::DELAY_STEP);
            }
            Action::FrameForward | Action::FrameBack => {
                services.frame_step(action == Action::FrameForward);
                self.show_controls();
            }
            Action::CycleAbLoop => {
                services.cycle_ab_loop();
                self.show_controls();
            }
            Action::CycleAspect if state.mpv => {
                services.set_aspect(state.aspect.next());
                self.show_controls();
            }
            _ => return false,
        }
        true
    }

    /// A key while one of the player's own dialogs or the queue panel is open, read before the
    /// page's bound scope. Returns whether the page used it.
    ///
    fn overlay_key(
        &mut self,
        press: &Press,
        services: &mut Services,
        _nav: &mut Vec<crate::nav::NavRequest>,
        _tx: &mut Tx,
    ) -> bool {
        if let Some((_, dialog)) = &mut self.subtitle_sync {
            // Esc is the kit dialog's dismissal (its on_close sets the dialog's closed
            // flag, refused while syncing): capture must stand aside for it, or the
            // shell's Back stops playback from under the dialog.
            if press.key == Key::Escape {
                return false;
            }
            // A modal: keys it doesn't use are swallowed here, not routed behind it.
            let _ = dialog.on_key(press, services);
            return true;
        }
        if let Some(dialog) = &mut self.subtitle_search {
            if press.key == Key::Escape {
                return false;
            }
            let _ = dialog.on_key(press, services);
            return true;
        }
        if self.queue.saving.is_some() {
            // Esc is the kit dialog's dismissal (its on_close clears this, refused while
            // saving).
            if press.key == Key::Escape {
                return false;
            }
            let wake = self.wake.take().unwrap_or_else(task::noop_wake);
            let client = services.session.client.clone();
            let used = self
                .queue
                .saving
                .as_mut()
                .is_some_and(|d| d.on_key(press, &wake, client));
            self.wake.set(Some(wake));
            if used {
                return true;
            }
        }
        if self.queue_open {
            return self.queue_press(services, press);
        }
        false
    }
}

impl PlayerPage {
    /// The player's keys while the queue panel is open, for the actions that have player
    /// bindings (the arrows are volume and seek keys): Down and Up walk the entries, Enter
    /// plays or flips, Q and Esc close. Delete and Alt+arrows have no binding and come
    /// through `overlay_key`.
    fn queue_action(&mut self, action: Action, services: &mut Services) -> bool {
        match action {
            Action::VolumeDown => self.queue_step(services, 1),
            Action::VolumeUp => self.queue_step(services, -1),
            Action::Skip => {
                self.queue_enter(services);
            }
            Action::ExitPlayer | Action::ToggleQueue => self.close_queue(),
            // Sideways arrows and everything else: the panel owns the keyboard.
            _ => {}
        }
        true
    }

    fn queue_step(&mut self, services: &mut Services, step: i32) {
        let len = services.playback.queued().len();
        self.queue.highlight = queue::clamp_highlight(self.queue.highlight, len);
        let all = queue::entries(len);
        let here = self
            .queue
            .highlight
            .and_then(|entry| all.iter().position(|candidate| *candidate == entry));
        self.queue.highlight = crate::widgets::popup::step(here, step, all.len()).map(|at| all[at]);
    }

    /// The player's keys while casting: the ones the receiver has controls for.
    fn casting_key(&mut self, action: Action, keys: Keys, services: &mut Services, tx: &mut Tx) -> bool {
        match action {
            Action::TogglePause => services.control(UiCommand::TogglePause),
            Action::SeekForward => services.control(UiCommand::SeekBy(services.playback.seek_step())),
            Action::SeekBackward => services.control(UiCommand::SeekBy(-services.playback.seek_step())),
            Action::VolumeUp => self.change_volume(services, VOLUME_STEP),
            Action::VolumeDown => self.change_volume(services, -VOLUME_STEP),
            Action::ToggleMute => services.control(UiCommand::ToggleMute),
            Action::NextEpisode => services.play_next(),
            Action::PreviousEpisode => services.play_previous(),
            Action::NextChapter | Action::PrevChapter => {
                let start = if action == Action::NextChapter {
                    keys.next_chapter
                } else {
                    keys.prev_chapter
                };
                if let Some(start) = start {
                    services.control(UiCommand::SeekTo(start));
                }
            }
            Action::ExitPlayer => self.exit(services, tx),
            _ => return false,
        }
        self.show_controls();
        true
    }

    /// The casting controller (see `controller.rs`): the desktop column, or a phone's backdrop
    /// and sheet. On touch the phone's sheets draw over it too.
    fn casting_view(&self, s: &State, cx: &mut Cx<State>, touch: bool, win_w: f32, win_h: f32) -> El {
        let services = s.services();
        let Some(session) = services.cast.session.as_ref() else {
            // Casting, but the receiver hasn't reported a session yet: a way back.
            let scale = s.text_scale(cx);
            let tip = tr!("player-back");
            return col()
                .key("player-cast-loading")
                .w_full()
                .h_full()
                .fill(over_video::BACKDROP)
                .child(
                    control_button(GLYPH_ARROW_BACK, CONTROL, &tip, None, &Tokens::DARK, scale)
                        .absolute(PADDING, PADDING)
                        .on_press_tx(|st: &mut State, tx: &mut Tx| st.player_exit(tx)),
                );
        };
        let menus = self.menus();
        let view = View::read_cast(
            &session.casting,
            &session.device.name,
            session.reconnecting.is_some(),
            menus,
            services.playback.seek_step(),
        );
        let bounds = if touch {
            phone::safe_rect([win_w, win_h], cx.safe_area())
        } else {
            [0., 0., win_w, win_h]
        };
        let mut frame = self.cast_view(&view, s, cx, bounds, touch);
        if touch {
            frame = frame.child(self.phone_sheet(&view, s, cx));
        } else {
            frame = frame.on_wheel(|st: &mut State, event: rune::WheelEvent, _tx: &mut Tx| {
                st.player_wheel_volume(event);
                true
            });
        }
        frame
    }

    /// The video player (see the module doc): the video, its cues, the bars, the prompt, the
    /// panels and the dialogs, over the whole window.
    fn playing_view(&self, s: &State, cx: &mut Cx<State>, touch: bool, win_w: f32, win_h: f32) -> El {
        let services = s.services();
        let scale = s.text_scale(cx);
        let animations = s.animations(cx);
        let safe = if touch {
            phone::safe_rect([win_w, win_h], cx.safe_area())
        } else {
            [0., 0., win_w, win_h]
        };
        let now_playing = services.playback.now_playing();
        if let Some(state) = now_playing {
            self.sync_video(state);
        }
        let (has_frame, _import_failed, output_path) = self.video_state();
        let mut frame = col().key("player").w_full().h_full().fill(over_video::BACKDROP);
        if let Some((_, video)) = &*self.video.borrow() {
            let mut video_el = video.view(s, cx, [0., 0., win_w, win_h]);
            video_el = self.video_handlers(video_el, s, cx, touch, win_w, win_h);
            frame = frame.child(video_el);
        }
        if let Some(state) = now_playing
            && !state.cues.cues.is_empty()
        {
            let subtitle_scale = state.adjustments.subtitle_scale as f32;
            let subtitle_position = state.adjustments.subtitle_position;
            frame = frame.child(self.subtitles.view(
                &state.cues,
                state.cues_changed,
                subtitle_scale,
                subtitle_position,
                safe,
            ));
        }
        let Some(state) = now_playing else {
            // Between sessions (a reconnect, or the next item still loading): the last frame
            // stays, with the loader over it and a bar to leave by.
            frame = frame.child(self.loader_el(s, cx, win_w, win_h));
            frame = frame.child(self.reconnecting_bar(s, cx, safe));
            return frame;
        };
        let menus = self.menus();
        let can_search = services.session.user.can_manage_subtitles() && item_menu::can_search_subtitles(&state.item);
        let seek_step = services.playback.seek_step();
        let skip = Skip::read(services);
        let mut view = View::read(state, menus, self.show_remaining, can_search, seek_step, skip);
        if let Some(menu) = view.settings.as_mut() {
            self.fill_menu(menu, services);
        }
        if view.loading || !has_frame {
            frame = frame.child(self.loader_el(s, cx, win_w, win_h));
        }
        let alpha = self.fade.borrow().alpha_at(Instant::now(), animations);
        if alpha > 0.001 {
            let bars = if touch {
                self.phone_controls(&view, s, cx, safe)
            } else {
                col()
                    .key("player-bars")
                    .absolute(0., 0.)
                    .w(win_w)
                    .h(win_h)
                    .child(self.top_bar(&view, s, cx, safe, win_w))
                    .child(self.bottom_bar(&view, s, cx, safe, win_w))
            };
            frame = frame.child(bars.opacity(alpha));
        }
        if touch {
            frame = frame.child(self.touch_feedback(&view, safe, scale));
        }
        frame = frame.child(self.prompt_el(&view, s, cx, safe, win_w, win_h, animations));
        if self.info_shown {
            frame = frame.child(self.info_panel(s, cx, safe, output_path));
        }
        if touch {
            frame = frame.child(self.phone_sheet(&view, s, cx));
        } else {
            frame = self.panels_el(frame, &view, s, cx, win_w);
        }
        if let Some(dialog) = &self.subtitle_search {
            dialog.mount(s, cx);
        }
        if let Some((_, dialog)) = &self.subtitle_sync {
            dialog.mount(s, cx);
        }
        if let Some(dialog) = &self.queue.saving {
            dialog.mount(s, cx);
        }
        frame
    }

    /// The video area's handlers: clicks (pause, double-click fullscreen) and the wheel with a
    /// mouse; taps and drags on touch (`touch.rs`). The bars draw after it, so their buttons
    /// keep their own presses.
    fn video_handlers(&self, video_el: El, s: &State, cx: &mut Cx<State>, touch: bool, win_w: f32, win_h: f32) -> El {
        let _ = (s, cx);
        if touch {
            let rect: [f32; 4] = [0., 0., win_w, win_h];
            return video_el
                .on_any_press(
                    move |st: &mut State, button: rune::PointerButton, event: rune::PointerEvent, _tx: &mut Tx| {
                        if button == rune::PointerButton::Primary && !event.pressing {
                            st.player_touch_tap(event.x, event.y, rect);
                        }
                    },
                )
                .on_drag(move |st: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
                    st.player_touch_drag(drag, rect);
                });
        }
        let paused = s.services().playback.now_playing().is_some_and(|state| state.paused);
        let before = paused;
        video_el
            .on_press(move |st: &mut State| {
                if let Some(player) = st.player_page_mut() {
                    player.paused_before_click = before;
                }
                st.player_toggle_pause();
            })
            .on_double_press_tx(move |st: &mut State, tx: &mut Tx| {
                let was = st.player_page().map_or(before, |p| p.paused_before_click);
                st.services_mut().control(UiCommand::SetPause(was));
                tx.toggle_full_screen();
                st.player_show_controls();
            })
            .on_pointer_move_local(|st: &mut State, _event: rune::PointerEvent, _tx: &mut Tx| {
                st.player_show_controls();
            })
            .on_wheel(|st: &mut State, event: rune::WheelEvent, _tx: &mut Tx| {
                st.player_wheel_volume(event);
                true
            })
    }

    /// The mascot in the middle of the video, until the first frame has loaded.
    fn loader_el(&self, s: &State, cx: &mut Cx<State>, win_w: f32, win_h: f32) -> El {
        let scale = s.text_scale(cx);
        el().key("player-loader-anchor")
            .absolute(win_w / 2. - LOADER_SIZE / 2., win_h / 2. - LOADER_SIZE / 2.)
            .size(LOADER_SIZE, LOADER_SIZE)
            .center()
            .child(mascot::show(mascot::Face::Cute, LOADER_SIZE, s.animations(cx), scale))
    }

    /// The bar while no session is running (a reconnect, or the next item loading): Back stops
    /// playback, cancelling the reconnect, as Esc does.
    fn reconnecting_bar(&self, s: &State, cx: &mut Cx<State>, safe: [f32; 4]) -> El {
        let scale = s.text_scale(cx);
        let tip = tr!("player-back");
        el().key("player-reconnecting-bar")
            .absolute(safe[0], safe[1])
            .w(safe[2])
            .h(TOP_BAR_H)
            .gradient(over_video::SCRIM, over_video::CLEAR)
            .child(
                row()
                    .key("player-reconnecting-row")
                    .w_full()
                    .h_full()
                    .px(PADDING)
                    .gap(GAP)
                    .center_y()
                    .child(
                        control_button(GLYPH_ARROW_BACK, CONTROL, &tip, None, &Tokens::DARK, scale)
                            .on_press_tx(|st: &mut State, tx: &mut Tx| st.player_exit(tx)),
                    )
                    .child(
                        text(tr!("player-starting"))
                            .key("player-starting")
                            .font(text_style::style("base", scale))
                            .color(over_video::FOREGROUND),
                    ),
            )
    }

    /// The bars' container when a panel is open: panels hang from their buttons over a scrim
    /// that a press anywhere else closes them through (the egui popups' click-outside).
    fn panels_el(&self, frame: El, view: &View, s: &State, cx: &mut Cx<State>, win_w: f32) -> El {
        if !(self.settings_open || self.chapters_open || self.queue_open) {
            return frame;
        }
        let scale = s.text_scale(cx);
        let mut frame = frame.child(
            el().key("player-panel-scrim")
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .on_press(|st: &mut State| st.player_close_panels()),
        );
        if self.settings_open
            && let Some(menu) = &view.settings
        {
            frame = frame.child(self.settings_panel_el(menu, s, cx, "player-settings-gear", scale));
        }
        if self.chapters_open {
            frame = frame.child(self.chapters_panel_el(view, s, cx, "player-chapters-button", scale));
        }
        if self.queue_open {
            frame = frame.child(self.queue_panel_el(s, cx, win_w));
        }
        frame
    }

    /// The queue panel: hung from its button over the video (see `queue.rs`).
    fn queue_panel_el(&self, s: &State, cx: &mut Cx<State>, _win_w: f32) -> El {
        let scale = s.text_scale(cx);
        panel(
            "player-queue-button",
            queue::QUEUE_W + 2. * CHAPTERS_PAD,
            queue::panel_view(self, s.services(), scale),
        )
    }

    /// The settings panel: the open tab's rows with the tabs under them, hung from the gear.
    fn settings_panel_el(&self, menu: &SettingsMenu, s: &State, cx: &mut Cx<State>, anchor: &str, scale: f32) -> El {
        let tab = menu.tab(self.settings_tab);
        let content = col()
            .key("player-settings-body")
            .w(SETTINGS_W)
            .gap(0.)
            .child(self.settings_body_el(menu, tab, true, &Tokens::DARK, scale, s, cx))
            .child(el().h(8.))
            .child(crate::widgets::popup::separator(0., over_video::MENU_BORDER))
            .child(el().h(8.))
            .child(self.settings_tabs_el(menu, scale));
        panel(anchor, SETTINGS_W + 2. * CHAPTERS_PAD, content)
    }

    /// The settings menu's tabs, under its rows. A press moves the remembered tab.
    fn settings_tabs_el(&self, menu: &SettingsMenu, scale: f32) -> El {
        let shown = menu.tabs();
        let labels: Vec<String> = shown.iter().map(|tab| tab.label()).collect();
        let tab_list: Vec<tabs::Tab<'_, SettingsTab>> = shown
            .iter()
            .zip(&labels)
            .map(|(&tab, label)| tabs::Tab {
                value: tab,
                icon: tab.icon(),
                label: label.as_str(),
            })
            .collect();
        let colours = tabs::Colours {
            track: over_video::TAB_TRACK,
            selected: over_video::MENU_INSET_HOVER,
            hover: ghost_hover(),
            ink: over_video::MENU_INK,
            ink_muted: over_video::MUTED_FOREGROUND,
        };
        tabs::bar(
            &tab_list,
            self.settings_tab,
            colours,
            scale,
            |st: &mut State, tab: SettingsTab| {
                st.player_set_tab(tab);
                st.player_show_controls();
            },
        )
    }

    /// The chapters panel: each chapter's image (when the server extracted them), name and
    /// start, the current one highlighted. A click seeks there and closes the panel.
    fn chapters_panel_el(&self, view: &View, s: &State, cx: &mut Cx<State>, anchor: &str, scale: f32) -> El {
        let content = el()
            .key("player-chapters-scroll")
            .w(CHAPTERS_W)
            .max_h(CHAPTERS_MAX_H)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .child(self.chapters_el(view, s, cx));
        let _ = scale;
        panel(anchor, CHAPTERS_W + 2. * CHAPTERS_PAD, content)
    }

    /// The bar at the top: Back, the title, and whether a group or the transcoder is in charge.
    fn top_bar(&self, view: &View, s: &State, cx: &mut Cx<State>, safe: [f32; 4], _win_w: f32) -> El {
        let services = s.services();
        let scale = s.text_scale(cx);
        let back_tip = tr!("player-back");
        let mut titles = row().key("player-titles").grow(1.0).gap(10.).center_y().child(
            text(view.title.clone())
                .key("player-title")
                .font(text_style::style("lg", scale))
                .color(over_video::FOREGROUND)
                .grow(1.0)
                .shrink()
                .truncate(),
        );
        if let Some(aside) = &view.title_aside {
            titles = titles.child(
                text(aside.clone())
                    .key("player-title-aside")
                    .font(text_style::style("sm", scale))
                    .color(over_video::MUTED_FOREGROUND)
                    .shrink()
                    .truncate(),
            );
        }
        let mut bar = row()
            .key("player-top-row")
            .w_full()
            .h_full()
            .px(PADDING)
            .gap(GAP)
            .center_y()
            .child(
                control_button(GLYPH_ARROW_BACK, CONTROL, &back_tip, None, &Tokens::DARK, scale)
                    .on_press_tx(|st: &mut State, tx: &mut Tx| st.player_exit(tx)),
            )
            .child(titles);
        for name in view.badges() {
            bar = bar.child(label_badge(&name, scale));
        }
        if services.cast.has_devices() && !services.in_group() {
            let tip = tr!("player-cast");
            let devices: Vec<(String, String)> = services
                .cast
                .devices
                .iter()
                .map(|device| (device.id.clone(), device.name.clone()))
                .collect();
            let cast_button = control_button(GLYPH_CAST, CONTROL, &tip, None, &Tokens::DARK, scale)
                .key("player-cast-button")
                .on_press(move |st: &mut State| {
                    let entries: Vec<crate::widgets::popup::Entry> = devices
                        .iter()
                        .map(|(_, name)| crate::widgets::popup::Entry::new(name.clone()))
                        .collect();
                    let owned = devices.clone();
                    st.open_menu(
                        "player-cast-button",
                        entries,
                        crate::widgets::popup::Opened::Pointer,
                        crate::widgets::popup::MenuOptions {
                            width: Some(240.),
                            title: Some(tr!("player-cast")),
                            dark: true,
                            kit_trigger: true,
                            ..Default::default()
                        },
                        None,
                        move |st: &mut State, index: usize| {
                            if let Some((id, _)) = owned.get(index) {
                                st.services_mut().start_cast(id);
                            }
                        },
                    );
                });
            bar = bar.child(crate::widgets::popup::kit_trigger(
                s,
                "player-cast-button",
                cast_button,
                &Tokens::DARK,
                scale,
            ));
        }
        el().key("player-top-bar")
            .absolute(safe[0], safe[1])
            .w(safe[2])
            .h(TOP_BAR_H)
            .gradient(over_video::SCRIM, over_video::CLEAR)
            .child(bar)
    }

    /// The bar at the bottom: the seek bar (with the hover preview) and the controls.
    fn bottom_bar(&self, view: &View, s: &State, cx: &mut Cx<State>, safe: [f32; 4], _win_w: f32) -> El {
        let services = s.services();
        let scale = s.text_scale(cx);
        let bar_w = safe[2] - 2. * PADDING;
        let top = safe[1] + safe[3] - BOTTOM_BAR_H;
        let seek = self.seek_bar_el(view, s, cx, PADDING, bar_w, 32., SEEK_H);
        let bubble = self.seek_bubble_el(view, safe, 32., bar_w);
        let mut left = row().key("player-controls-left").gap(GAP).center_y();
        let (play_icon, play_tip) = if view.paused {
            (GLYPH_PLAY, tr!("player-play"))
        } else {
            (GLYPH_PAUSE, tr!("player-pause"))
        };
        left = left.child(
            control_button(play_icon, PLAY_CONTROL, &play_tip, None, &Tokens::DARK, scale)
                .on_press(|st: &mut State| st.player_toggle_pause()),
        );
        let seconds = view.seek_step;
        let back_tip = tr!("player-back-seconds", seconds = seconds);
        let fwd_tip = tr!("player-forward-seconds", seconds = seconds);
        left = left.child(
            control_button(GLYPH_FAST_REWIND, CONTROL, &back_tip, None, &Tokens::DARK, scale)
                .on_press(|st: &mut State| st.player_seek_by(-st.services().playback.seek_step())),
        );
        left = left.child(
            control_button(GLYPH_FAST_FORWARD, CONTROL, &fwd_tip, None, &Tokens::DARK, scale)
                .on_press(|st: &mut State| st.player_seek_by(st.services().playback.seek_step())),
        );
        let muted = view.muted || view.volume == 0.;
        let (mute_icon, mute_tip) = if muted {
            (GLYPH_VOLUME_OFF, tr!("player-unmute"))
        } else {
            (GLYPH_VOLUME_UP, tr!("player-mute"))
        };
        left = left
            .child(
                control_button(mute_icon, CONTROL, &mute_tip, None, &Tokens::DARK, scale).on_press(|st: &mut State| {
                    st.services_mut().control(UiCommand::ToggleMute);
                    st.player_show_controls();
                }),
            )
            .child(self.volume_slider_el(view, self.volume_max, scale))
            .child(el().key("player-clock-gap").w(8.));
        left = left.child(
            text(view.time.clone())
                .key("player-clock")
                .role("button")
                .font(text_style::style("sm", scale))
                .color(over_video::FOREGROUND)
                .on_press(|st: &mut State| st.player_toggle_remaining()),
        );
        if (view.speed - 1.).abs() > 1e-6 {
            left = left.child(label_badge(&speed_text(view.speed), scale));
        }
        if view.aspect != Aspect::Fit {
            left = left.child(label_badge(&aspect_text(view.aspect), scale));
        }
        // The right group, left to right: previous, next, version, queue, chapters, audio,
        // subtitles, gear, fullscreen (the egui bar placed them right to left).
        let mut right = row().key("player-controls-right").gap(GAP).center_y();
        if let Some(tip) = &view.previous_tip {
            right = right.child(
                control_button(GLYPH_SKIP_PREVIOUS, CONTROL, tip, None, &Tokens::DARK, scale)
                    .on_press(|st: &mut State| st.player_play_previous()),
            );
        }
        if let Some(tip) = &view.next_tip {
            right = right.child(
                control_button(GLYPH_SKIP_NEXT, CONTROL, tip, None, &Tokens::DARK, scale)
                    .on_press(|st: &mut State| st.player_play_next()),
            );
        }
        if let Some(name) = view.version_picker() {
            right = right.child(self.version_picker_el(&name, view, s, scale));
        }
        let queue_open = self.queue_open;
        let queued = queue_open || services.playback.queued().len() > 0;
        if !view.group && queued {
            let tip = tr!("player-queue");
            right = right.child(
                control_button(
                    GLYPH_PLAYLIST_PLAY,
                    CONTROL,
                    &tip,
                    Some(queue_open),
                    &Tokens::DARK,
                    scale,
                )
                .key("player-queue-button")
                .on_press(|st: &mut State| st.player_toggle_queue(false)),
            );
        }
        if view.chapter_count >= 2 {
            let tip = tr!("player-chapters");
            let open = self.chapters_open;
            right = right.child(
                control_button(GLYPH_VIEW_LIST, CONTROL, &tip, Some(open), &Tokens::DARK, scale)
                    .key("player-chapters-button")
                    .on_press(|st: &mut State| st.player_toggle_chapters()),
            );
        }
        let lit = |tab: SettingsTab| self.settings_open && view.lit_button(self.settings_tab) == tab;
        if view.audio_button {
            let tip = tr!("player-audio");
            let is_lit = lit(SettingsTab::Audio);
            right = right.child(
                control_button(GLYPH_AUDIOTRACK, CONTROL, &tip, Some(is_lit), &Tokens::DARK, scale)
                    .on_press(move |st: &mut State| st.player_press_settings_button(SettingsTab::Audio, is_lit)),
            );
        }
        if view.subtitles_button || view.can_search_subtitles {
            let tip = tr!("player-subtitles");
            let is_lit = lit(SettingsTab::Subtitles);
            right = right.child(
                control_button(GLYPH_CLOSED_CAPTION, CONTROL, &tip, Some(is_lit), &Tokens::DARK, scale)
                    .on_press(move |st: &mut State| st.player_press_settings_button(SettingsTab::Subtitles, is_lit)),
            );
        }
        let gear_tip = tr!("player-settings");
        let gear_lit = lit(SettingsTab::General);
        right = right.child(
            control_button(GLYPH_SETTINGS, CONTROL, &gear_tip, Some(gear_lit), &Tokens::DARK, scale)
                .key("player-settings-gear")
                .on_press(move |st: &mut State| st.player_press_settings_button(SettingsTab::General, gear_lit)),
        );
        let full = cx.is_full_screen();
        let (fs_icon, fs_tip) = if full {
            (GLYPH_FULLSCREEN_EXIT, tr!("player-exit-fullscreen"))
        } else {
            (GLYPH_FULLSCREEN, tr!("player-fullscreen"))
        };
        right = right.child(
            control_button(fs_icon, CONTROL, &fs_tip, None, &Tokens::DARK, scale)
                .on_press_tx(|_st: &mut State, tx: &mut Tx| tx.toggle_full_screen()),
        );
        let controls_row = row()
            .key("player-controls-row")
            .w(bar_w.max(0.))
            .h(PLAY_CONTROL)
            .gap(GAP)
            .center_y()
            .child(left)
            .child(el().grow(1.0))
            .child(right);
        col()
            .key("player-bottom-bar")
            .absolute(safe[0], top)
            .w(safe[2])
            .h(BOTTOM_BAR_H)
            .gradient(over_video::CLEAR, over_video::SCRIM_STRONG)
            .child(el().key("player-bottom-pad").h(32.).child(seek))
            .child(el().key("player-controls-wrap").px(PADDING).child(controls_row))
            .child(bubble)
    }

    /// The version picker's button: a small select box. A press opens the versions as a dark
    /// popup menu; another version restarts the stream at the current position.
    fn version_picker_el(&self, name: &str, view: &View, s: &State, scale: f32) -> El {
        let versions = view.versions.clone();
        let source_id = view.source_id.clone();
        let label = tr!("player-version");
        let picker = el()
            .key("player-version-picker")
            .role("combobox")
            .label(label.clone())
            .w(VERSION_W)
            .h(VERSION_H)
            .radius(6.)
            .fill(over_video::MENU_INSET)
            .center()
            .focusable(false)
            .child(
                row()
                    .key("player-version-row")
                    .w_full()
                    .px(10.)
                    .gap(6.)
                    .center_y()
                    .child(
                        text(name.to_owned())
                            .key("player-version-name")
                            .grow(1.0)
                            .shrink()
                            .truncate()
                            .font(text_style::style("sm", scale))
                            .color(over_video::FOREGROUND),
                    )
                    .child(
                        text("\u{e5c5}")
                            .key("player-version-caret")
                            .font(text_style::icon_at(16. * scale, true))
                            .color(over_video::MUTED_FOREGROUND),
                    ),
            )
            .on_press(move |st: &mut State| {
                let entries: Vec<crate::widgets::popup::Entry> = versions
                    .iter()
                    .map(|v| {
                        crate::widgets::popup::Entry::new(v.name.clone())
                            .checked(v.id == source_id)
                            .check_at_end()
                    })
                    .collect();
                let owned = versions.clone();
                st.open_menu(
                    "player-version-picker",
                    entries,
                    crate::widgets::popup::Opened::Pointer,
                    crate::widgets::popup::MenuOptions {
                        width: Some(240.),
                        title: Some(tr!("player-version")),
                        dark: true,
                        kit_trigger: true,
                        ..Default::default()
                    },
                    None,
                    move |st: &mut State, index: usize| {
                        if let Some(v) = owned.get(index) {
                            st.services_mut().reload(PlayOptions {
                                media_source_id: Some(v.id.clone()),
                                ..Default::default()
                            });
                        }
                    },
                );
            });
        crate::widgets::popup::kit_trigger(s, "player-version-picker", picker, &Tokens::DARK, scale)
    }

    /// The seek bar: chapter marks, the A-B loop, and dragging to seek. The bar follows the
    /// pointer while it's dragged, not playback, and seeks when it's released. At
    /// (`left`, `top`) of its parent, `width` wide and `height` tall.
    #[allow(clippy::too_many_arguments)]
    fn seek_bar_el(
        &self,
        view: &View,
        s: &State,
        cx: &mut Cx<State>,
        left: f32,
        width: f32,
        top: f32,
        height: f32,
    ) -> El {
        let _ = (s, cx);
        let Some(duration) = view.duration.filter(|d| !d.is_zero()) else {
            return el().key("player-seek-none").size(width, height);
        };
        let shown = self.scrub.unwrap_or(view.position);
        let fraction = (shown.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.) as f32;
        let center_y = height / 2.;
        let mut bar = el()
            .key("player-seek-bar")
            .absolute(left, top)
            .size(width, height)
            .role("slider")
            .label(tr!("player-seek"));
        bar = bar.child(
            el().key("player-seek-track")
                .absolute(0., center_y - TRACK_H / 2.)
                .w(width)
                .h(TRACK_H)
                .radius(TRACK_H / 2.)
                .fill(over_video::SEEK_TRACK)
                .child(
                    row()
                        .key("player-seek-fillrow")
                        .w_full()
                        .h_full()
                        .child(
                            el().key("player-seek-filled")
                                .grow(fraction)
                                .h_full()
                                .fill(over_video::BRAND),
                        )
                        .child(el().key("player-seek-rest").grow((1. - fraction).max(0.)).h_full()),
                ),
        );
        if let Some((a, b)) = view.ab_loop {
            if let Some(b) = b {
                bar = bar.child(
                    el().key("player-ab-span")
                        .absolute(a * width, center_y - TRACK_H / 2.)
                        .w((b - a).max(0.) * width)
                        .h(TRACK_H)
                        .fill(over_video::FOREGROUND.alpha(0.45)),
                );
            }
            for point in std::iter::once(a).chain(b) {
                bar = bar.child(
                    el().key("player-ab-tick")
                        .absolute(point * width - 1.5, center_y - CHAPTER_MARK_H)
                        .w(3.)
                        .h(CHAPTER_MARK_H * 2.)
                        .fill(over_video::FOREGROUND),
                );
            }
        }
        for mark in &view.chapter_marks {
            bar = bar.child(
                el().key("player-chapter-mark")
                    .absolute(mark * width - 1., center_y - CHAPTER_MARK_H / 2.)
                    .w(2.)
                    .h(CHAPTER_MARK_H)
                    .fill(over_video::MARK),
            );
        }
        bar = bar.child(
            el().key("player-seek-thumb")
                .absolute(fraction * width - THUMB_R, center_y - THUMB_R)
                .size(2. * THUMB_R, 2. * THUMB_R)
                .radius(THUMB_R)
                .fill(over_video::FOREGROUND),
        );
        bar = bar
            .on_pointer_move_local(move |st: &mut State, event: rune::PointerEvent, _tx: &mut Tx| {
                if event.w > 0. {
                    st.player_seek_hover(event.x / event.w);
                }
            })
            .on_hover_change(|st: &mut State, inside: bool, _tx: &mut Tx| {
                if !inside {
                    st.player_seek_hover_clear();
                }
            })
            .on_drag(move |st: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
                if drag.w > 0. {
                    st.player_scrub_to(drag.x / drag.w, duration);
                }
                if drag.phase == rune::Phase::Up {
                    st.player_scrub_end();
                }
            });
        bar
    }

    /// The hover/scrub preview bubble over the seek bar: the time, and the thumbnail when the
    /// server has tiles. Centred on the pointer, kept over the bar.
    fn seek_bubble_el(&self, view: &View, safe: [f32; 4], seek_top: f32, bar_w: f32) -> El {
        let fraction = self.scrub_fraction(view).or(self.hover_fraction);
        let Some(fraction) = fraction else {
            return el().key("player-seek-bubble-none");
        };
        let Some(duration) = view.duration.filter(|d| !d.is_zero()) else {
            return el().key("player-seek-bubble-none");
        };
        let time = Duration::from_secs_f64(f64::from(fraction.clamp(0., 1.)) * duration.as_secs_f64());
        let preview = self
            .trickplay
            .borrow_mut()
            .as_mut()
            .and_then(|trickplay| trickplay.thumbnail(time).map(|image| (image, trickplay.aspect_ratio())));
        let half = if preview.is_some() { PREVIEW_W / 2. } else { 24. };
        let center_x = PADDING + (fraction * bar_w).clamp(half, (bar_w - half).max(half));
        let mut bubble_col = col().key("player-seek-bubble").center().gap(4.);
        if let Some((image, aspect)) = preview {
            let h = PREVIEW_W / aspect.max(0.1);
            bubble_col = bubble_col.child(
                el().key("player-seek-preview")
                    .size(PREVIEW_W, h)
                    .radius(4.)
                    .clip_rounded(4.)
                    .border(1., over_video::MARK)
                    .pixels_fit(image.pixels(), rune::SurfaceFit::Fill),
            );
        }
        bubble_col = bubble_col.child(
            el().key("player-seek-time")
                .radius(4.)
                .fill(over_video::SURFACE)
                .px(4.)
                .center()
                .child(
                    text(timestamp(time))
                        .key("player-seek-time-text")
                        .font(text_style::style("xs", 1.))
                        .color(over_video::FOREGROUND),
                ),
        );
        let _ = safe;
        // Anchored over the seek row (which starts at seek_top in the bar), bottom-aligned
        // so the time sits just over the track and the thumbnail above it.
        col()
            .key("player-seek-bubble-anchor")
            .absolute(center_x - half, seek_top - 150.)
            .w(half * 2.)
            .h(150.)
            .justify_end()
            .align(rune::Align::Center)
            .child(bubble_col)
    }

    fn scrub_fraction(&self, view: &View) -> Option<f32> {
        let duration = view.duration.filter(|d| !d.is_zero())?;
        self.scrub
            .map(|scrub| (scrub.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.) as f32)
    }

    /// The volume slider: a drag bar from 0 to the most the volume reaches (150% on the
    /// desktop's mpv, with a mark at 100%, the fill past it amber).
    fn volume_slider_el(&self, view: &View, max: f64, _scale: f32) -> El {
        let volume = if self.adjusting_volume {
            self.volume
        } else {
            view.volume
        };
        let fraction = (volume / max).clamp(0., 1.) as f32;
        let full = (max > 100.).then_some((100. / max) as f32);
        let (lilac, amber) = match full {
            Some(full) if fraction > full => (full, fraction - full),
            _ => (fraction, 0.),
        };
        let center_y = VOLUME_H / 2.;
        let mut slider = el()
            .key("player-volume-slider")
            .role("slider")
            .label(tr!("player-volume"))
            .w(VOLUME_W)
            .h(VOLUME_H);
        slider = slider.child(
            el().key("player-volume-track")
                .absolute(0., center_y - TRACK_H / 2.)
                .w(VOLUME_W)
                .h(TRACK_H)
                .radius(TRACK_H / 2.)
                .clip_rounded(TRACK_H / 2.)
                .child(
                    row()
                        .key("player-volume-fillrow")
                        .w_full()
                        .h_full()
                        .child(
                            el().key("player-volume-lilac")
                                .grow(lilac)
                                .h_full()
                                .fill(over_video::BRAND),
                        )
                        .child(
                            el().key("player-volume-amber")
                                .grow(amber)
                                .h_full()
                                .fill(over_video::BOOST),
                        )
                        .child(
                            el().key("player-volume-rest")
                                .grow((1. - lilac - amber).max(0.))
                                .h_full()
                                .fill(over_video::SEEK_TRACK),
                        ),
                ),
        );
        if let Some(full) = full {
            slider = slider.child(
                el().key("player-volume-mark")
                    .absolute(full * VOLUME_W - 1., center_y - TRACK_H / 2. - 2.)
                    .w(2.)
                    .h(TRACK_H + 4.)
                    .fill(over_video::MUTED_FOREGROUND),
            );
        }
        slider = slider.child(
            el().key("player-volume-thumb")
                .absolute(fraction * VOLUME_W - THUMB_R, center_y - THUMB_R)
                .size(2. * THUMB_R, 2. * THUMB_R)
                .radius(THUMB_R)
                .fill(over_video::FOREGROUND),
        );
        slider
            .on_drag(move |st: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
                if drag.phase == rune::Phase::Up {
                    st.player_volume_drag_end();
                } else {
                    st.player_volume_drag(drag.x, drag.w, max);
                }
            })
            .on_drag_end(|st: &mut State, _outcome: rune::DragOutcome, _tx: &mut Tx| {
                st.player_volume_drag_end();
            })
    }

    /// The skip button or the up-next card or the resume note, bottom right, above the controls
    /// when they show. Each kind slides in when it appears.
    #[allow(clippy::too_many_arguments)]
    fn prompt_el(
        &self,
        view: &View,
        s: &State,
        cx: &mut Cx<State>,
        safe: [f32; 4],
        win_w: f32,
        win_h: f32,
        animations: bool,
    ) -> El {
        let scale = s.text_scale(cx);
        let kind = if self.skipped.is_some() {
            PromptKind::Skipped
        } else if view.skippable.is_some() {
            PromptKind::Skip
        } else if view.show_up_next {
            PromptKind::UpNext
        } else if view.resume.is_some() {
            PromptKind::Resume
        } else {
            *self.prompt_in.borrow_mut() = None;
            return el().key("player-prompt-none");
        };
        let now = Instant::now();
        let started = {
            let mut prompt_in = self.prompt_in.borrow_mut();
            match *prompt_in {
                Some((shown, started)) if shown == kind => started,
                _ => {
                    *prompt_in = Some((kind, now));
                    now
                }
            }
        };
        let (slide, alpha) = if animations {
            let t = motion::progress(0., now.duration_since(started).as_secs_f64(), 0., 0.25);
            (48. * (1. - t), t)
        } else {
            (0., 1.)
        };
        let touch = cx.touch_controls();
        let bottom_inset = win_h - (safe[1] + safe[3]);
        let (right, bottom) = if touch {
            let above = if self.controls_visible { phone::PROMPT_ABOVE } else { 0. };
            (PROMPT_MARGIN, bottom_inset + above)
        } else if self.controls_visible {
            (PROMPT_MARGIN, PROMPT_ABOVE_CONTROLS)
        } else {
            (PROMPT_MARGIN, PROMPT_AT_THE_EDGE)
        };
        let content = match kind {
            PromptKind::Skipped => {
                let (skind, _) = self.skipped.expect("the kind checked above");
                let note = markers::skipped_label(skind);
                prompt::note(
                    &note,
                    GLYPH_UNDO,
                    &tr!("player-undo"),
                    note_colours(),
                    scale,
                    |st: &mut State| st.player_undo_skip(),
                )
            }
            PromptKind::Skip => {
                let segment = view.skippable.expect("the kind checked above");
                let fraction = countdown_pill::progress(
                    view.position.as_secs_f64(),
                    segment.start.as_secs_f64(),
                    segment.end.as_secs_f64(),
                );
                let label = segment.kind.skip_label();
                let end = segment.end;
                countdown_pill::show(&label, GLYPH_SKIP_NEXT, Some(fraction), pill_colours(), scale)
                    .on_press(move |st: &mut State| st.player_seek_to(end))
            }
            PromptKind::UpNext => self.up_next_card(view, scale, touch),
            PromptKind::Resume => {
                let from = view.resume.expect("the kind checked above");
                let note = tr!("player-resumed-from", time = timestamp(from));
                prompt::note(
                    &note,
                    GLYPH_RESTART_ALT,
                    &tr!("player-start-over"),
                    note_colours(),
                    scale,
                    |st: &mut State| {
                        st.services_mut().start_over();
                    },
                )
            }
        };
        col()
            .key("player-prompt")
            .absolute(0., 0.)
            .w(win_w)
            .h(win_h)
            .justify_end()
            .align(rune::Align::End)
            .pr(right)
            .pb(bottom)
            .child(content.offset(slide, 0.).opacity(alpha))
    }

    /// What plays next: its name, Play now (counting down to autoplay with its ring) and Cancel.
    fn up_next_card(&self, view: &View, scale: f32, phone_layout: bool) -> El {
        let Some(label) = &view.next_label else {
            return el().key("player-up-next-none");
        };
        let pad = if phone_layout { phone::UP_NEXT_PAD } else { UP_NEXT_PAD };
        let names = col()
            .key("player-up-next-names")
            .gap(4.)
            .child(
                text(tr!("player-up-next").to_uppercase())
                    .key("player-up-next-overline")
                    .font(text_style::style("xs", scale))
                    .color(over_video::MUTED_FOREGROUND),
            )
            .child(
                text(label.clone())
                    .key("player-up-next-name")
                    .font({
                        let mut style = text_style::style("base", scale);
                        style.weight = 600.;
                        style
                    })
                    .color(over_video::FOREGROUND)
                    .shrink()
                    .truncate(),
            );
        let play_now = tr!("player-play-now");
        let quiet = prompt::Quiet {
            ink: over_video::FOREGROUND,
            outline: over_video::QUIET_OUTLINE,
            hover: over_video::ROUND_HOVER,
        };
        let cancel = tr!("player-cancel");
        let buttons = row()
            .key("player-up-next-buttons")
            .gap(8.)
            .child(
                countdown_pill::show(&play_now, GLYPH_PLAY, view.autoplay_in, pill_colours(), scale)
                    .on_press(|st: &mut State| st.player_play_next()),
            )
            .child(prompt::quiet(&cancel, quiet, scale).on_press(|st: &mut State| st.player_cancel_up_next()));
        let body = if phone_layout {
            row()
                .key("player-up-next-row")
                .gap(4.)
                .center_y()
                .child(el().key("player-up-next-namecol").w(phone::UP_NEXT_NAME_W).child(names))
                .child(buttons)
        } else {
            col()
                .key("player-up-next-col")
                .w(UP_NEXT_W - 2. * UP_NEXT_PAD)
                .gap(10.)
                .child(names)
                .child(buttons)
        };
        el().key("player-up-next-card")
            .radius(12.)
            .fill(over_video::MENU)
            .border(1., over_video::MENU_BORDER)
            .shadow(8., 24., Tokens::DARK.surface_shadow)
            .padding(pad)
            .child(body)
    }

    /// The playback info overlay: top left, under the top bar while the controls show. It takes
    /// no presses.
    fn info_panel(&self, s: &State, cx: &mut Cx<State>, safe: [f32; 4], path: Option<crate::info::OutputPath>) -> El {
        let scale = s.text_scale(cx);
        let services = s.services();
        let Some(state) = services.playback.now_playing() else {
            return el().key("player-info-none");
        };
        let rows = info::rows(state, path);
        let top = (if self.controls_visible { TOP_BAR_H } else { 0. }) + PADDING;
        let row_h = (text_style::style("sm", scale).size * 1.4 + 2.).max(20.);
        let room = (safe[3] - top - PADDING - 60.).max(row_h);
        let columns = ((rows.len() as f32 * row_h / room).ceil() as usize).clamp(1, 3);
        let per_column = rows.len().div_ceil(columns).max(1);
        let mut grid = row().key("player-info-grid").gap(16.);
        for column in 0..columns {
            let mut col_el = col().key("player-info-col").gap(2.);
            for line in 0..per_column {
                let Some(info_row) = rows.get(line + column * per_column) else {
                    continue;
                };
                col_el = col_el.child(
                    row()
                        .key("player-info-row")
                        .gap(16.)
                        .child(
                            text(info_row.label.clone())
                                .key("player-info-label")
                                .font(text_style::style("sm", scale))
                                .color(over_video::MUTED_FOREGROUND),
                        )
                        .child(
                            text(info_row.value.clone())
                                .key("player-info-value")
                                .font(text_style::style("sm", scale))
                                .color(over_video::FOREGROUND),
                        ),
                );
            }
            grid = grid.child(col_el);
        }
        el().key("player-info")
            .max_w(INFO_W * columns as f32)
            .absolute(safe[0] + PADDING, safe[1] + top)
            .radius(12.)
            .fill(over_video::MENU)
            .border(1., over_video::MENU_BORDER)
            .padding(12.)
            .child(
                col()
                    .key("player-info-col2")
                    .gap(4.)
                    .child(
                        text(tr!("player-info-title").to_uppercase())
                            .key("player-info-title")
                            .font(text_style::style("xs", scale))
                            .color(over_video::MUTED_FOREGROUND),
                    )
                    .child(grid),
            )
    }

    /// The settings menu's open tab's rows (see `settings_body` in the egui version): the tracks
    /// with their delay, the subtitle size, the speeds. `primary_last` keeps the tab's main
    /// choice nearest the tabs at the popover's bottom; the phone's sheet keeps it first.
    #[allow(clippy::too_many_arguments)]
    fn settings_body_el(
        &self,
        menu: &SettingsMenu,
        tab: SettingsTab,
        primary_last: bool,
        tokens: &Tokens,
        scale: f32,
        s: &State,
        cx: &mut Cx<State>,
    ) -> El {
        // The keys' hints, which a phone has no keyboard for.
        let keys = !cx.touch_controls();
        let mut body = col().key("player-settings-rows").w_full().gap(0.);
        let divider = || crate::widgets::popup::separator(0., over_video::MENU_BORDER);
        match tab {
            SettingsTab::Audio => {
                if primary_last {
                    if !menu.casting {
                        let delay = menu.adjustments.audio_delay;
                        body = body
                            .child(delay_stepper_el(
                                delay,
                                None,
                                scale,
                                |st: &mut State, step: Step| st.player_adjust_audio_delay(step),
                                tokens,
                            ))
                            .child(divider());
                    }
                    body = body.child(audio_tracks_el(menu, tokens, scale));
                } else {
                    body = body.child(audio_tracks_el(menu, tokens, scale));
                    if !menu.casting {
                        body = body.child(divider()).child(delay_stepper_el(
                            menu.adjustments.audio_delay,
                            None,
                            scale,
                            |st: &mut State, step: Step| st.player_adjust_audio_delay(step),
                            tokens,
                        ));
                    }
                }
            }
            SettingsTab::Subtitles => {
                let selected = match menu.subtitle {
                    SubtitleChoice::Stream(index) => index,
                    SubtitleChoice::Off => SUBTITLES_OFF,
                    SubtitleChoice::Auto => menu.default_subtitle.unwrap_or(SUBTITLES_OFF),
                };
                let options = !menu.casting && !menu.subtitle_choices.is_empty();
                let second = !menu.casting && !menu.secondary_choices.is_empty();
                let subtitle_options = |body: El| {
                    let mut body = body;
                    let delay = menu.adjustments.subtitle_delay;
                    body = body.child(delay_stepper_el(
                        delay,
                        keys.then_some("z  x"),
                        scale,
                        |st: &mut State, step: Step| st.player_adjust_subtitle_delay(step),
                        tokens,
                    ));
                    let scale_value = menu.adjustments.subtitle_scale;
                    let size = format!("{:.0}%", scale_value * 100.);
                    let moved = (scale_value - 1.).abs() >= 0.005;
                    body = body.child(stepper::row(
                        &tr!("player-size"),
                        None,
                        &size,
                        moved,
                        stepper_colours(),
                        tokens,
                        scale,
                        |st: &mut State, step: Step| st.player_adjust_subtitle_scale(step),
                    ));
                    let position = menu.adjustments.subtitle_position;
                    let lifted = format!("{}%", Adjustments::BOTTOM.saturating_sub(position));
                    body = body.child(stepper::row(
                        &tr!("player-position"),
                        None,
                        &lifted,
                        position != Adjustments::BOTTOM,
                        stepper_colours(),
                        tokens,
                        scale,
                        |st: &mut State, step: Step| st.player_adjust_subtitle_position(step),
                    ));
                    body
                };
                let search_sync = |body: El| {
                    let mut body = body;
                    if menu.can_search {
                        body = body.child(search_row_el(scale));
                    }
                    if menu.can_sync {
                        body = body.child(sync_row_el(scale));
                    }
                    body
                };
                if primary_last {
                    if second {
                        body = body.child(second_subtitle_el(menu, s, tokens, scale)).child(divider());
                    }
                    if options {
                        body = subtitle_options(body).child(divider());
                    }
                    if menu.can_search || menu.can_sync {
                        body = search_sync(body).child(divider());
                    }
                    body = body.child(subtitle_tracks_el(menu, selected, tokens, scale));
                } else {
                    body = body.child(subtitle_tracks_el(menu, selected, tokens, scale));
                    if menu.can_search || menu.can_sync {
                        body = body.child(divider());
                        body = search_sync(body);
                    }
                    if options {
                        body = subtitle_options(body.child(divider()));
                    }
                    if second {
                        body = body
                            .child(divider())
                            .child(el().h(8.))
                            .child(second_subtitle_el(menu, s, tokens, scale));
                    }
                }
            }
            SettingsTab::General => {
                let speed = speed_options_el(menu, s, keys, tokens, scale);
                let aspect = menu.aspect.map(|aspect| aspect_row_el(aspect, s, keys, tokens, scale));
                let deinterlace = menu.deinterlace.map(|on| {
                    labelled_el(
                        &tr!("player-deinterlace"),
                        None,
                        on_off_el(on, scale, |st: &mut State, index: usize| {
                            st.player_set_deinterlace(index == 1);
                        }),
                        scale,
                    )
                });
                let sleep = menu.sleep_offered.then(|| {
                    let moved = menu.sleep != SleepChoice::Off;
                    stepper::row(
                        &tr!("player-sleep"),
                        None,
                        &menu.sleep_text,
                        moved,
                        stepper_colours(),
                        tokens,
                        scale,
                        |st: &mut State, step: Step| st.player_sleep_step(step),
                    )
                });
                let info = labelled_el(
                    &tr!("player-info-title"),
                    keys.then_some("i"),
                    on_off_el(menu.info, scale, |st: &mut State, index: usize| {
                        st.player_set_info(index == 1);
                    }),
                    scale,
                );
                if primary_last {
                    body = body.child(info);
                    if let Some(deinterlace) = deinterlace {
                        body = body.child(divider()).child(deinterlace);
                    }
                    if let Some(aspect) = aspect {
                        body = body.child(divider()).child(aspect);
                    }
                    if let Some(sleep) = sleep {
                        body = body.child(divider()).child(sleep);
                    }
                    body = body.child(divider()).child(speed);
                } else {
                    body = body.child(speed);
                    if let Some(aspect) = aspect {
                        body = body.child(divider()).child(aspect);
                    }
                    if let Some(deinterlace) = deinterlace {
                        body = body.child(divider()).child(deinterlace);
                    }
                    if let Some(sleep) = sleep {
                        body = body.child(divider()).child(sleep);
                    }
                    body = body.child(divider()).child(info);
                }
            }
        }
        body
    }
}

/// The session values the keys act on, read before any command is sent (which borrows the
/// playback manager mutably).
struct Keys {
    skippable: Option<Segment>,
    show_up_next: bool,
    resume: Option<Duration>,
    next_chapter: Option<Duration>,
    prev_chapter: Option<Duration>,
    /// libmpv plays, and how the picture fills the window.
    mpv: bool,
    aspect: Aspect,
}

impl Keys {
    fn read_cast(casting: &crate::cast::Casting) -> Self {
        let chapters = casting
            .item
            .as_ref()
            .map(|item| markers::chapters(&item.chapters))
            .unwrap_or_default();
        let position = casting.position();
        Self {
            skippable: None,
            show_up_next: false,
            resume: None,
            next_chapter: markers::next_chapter(&chapters, position),
            prev_chapter: markers::prev_chapter(&chapters, position),
            mpv: false,
            aspect: Aspect::Fit,
        }
    }

    fn read(state: &NowPlaying) -> Self {
        Self {
            skippable: state.skippable(),
            show_up_next: state.show_up_next(),
            resume: state.resume_prompt(),
            next_chapter: markers::next_chapter(&state.chapters, state.position),
            prev_chapter: markers::prev_chapter(&state.chapters, state.position),
            mpv: state.mpv,
            aspect: state.aspect,
        }
    }
}

/// What the page draws this frame, read from the session once: strings and numbers, so drawing
/// can borrow the page's own state and the services at the same time. The heavy parts of a
/// menu's data are read only while it's open.
struct View {
    title: String,
    /// Beside the title, muted: an episode's series and number.
    title_aside: Option<String>,
    paused: bool,
    muted: bool,
    loading: bool,
    position: Duration,
    duration: Option<Duration>,
    volume: f64,
    speed: f64,
    /// The A-B loop's points as fractions of the seek bar: the start, and the end once set.
    ab_loop: Option<(f32, Option<f32>)>,
    /// How the picture fills the window; the bar names a mode other than the default.
    aspect: Aspect,
    /// Seconds the skip buttons and keys jump (a setting).
    seek_step: f64,
    /// A SyncPlay group controls playback for this session.
    group: bool,
    transcoding: bool,
    /// The clock's text: played (or left) and the total, and the chapter's name.
    time: String,
    /// Chapter starts as fractions of the duration, for the seek bar's marks.
    chapter_marks: Vec<f32>,
    chapter_count: usize,
    previous_tip: Option<String>,
    next_tip: Option<String>,
    versions: Vec<Version>,
    source_id: String,
    version_name: Option<String>,
    skippable: Option<Segment>,
    show_up_next: bool,
    next_label: Option<String>,
    /// How far the up-next card is through its countdown to autoplay, for *Play now*'s ring;
    /// `None` without autoplay.
    autoplay_in: Option<f32>,
    resume: Option<Duration>,
    chapters: Option<ChaptersMenu>,
    settings: Option<SettingsMenu>,
    /// More than one audio track to choose from.
    audio_button: bool,
    /// Any subtitles to choose from.
    subtitles_button: bool,
    /// The user may search for more (the Subtitles tab ends with *Search for subtitles.*).
    can_search_subtitles: bool,
    /// The subtitle track showing, if one is.
    subtitle_shown: Option<i32>,
    /// The track turning subtitles on would show without one remembered: the source's default,
    /// or its first.
    subtitle_default: Option<i32>,
    /// What's casting, while the page draws a cast.
    cast: Option<CastView>,
}

/// What the page shows of a cast beyond the controls.
#[derive(Clone, Default)]
struct CastView {
    /// The TV's name.
    device: String,
    backdrop: Option<ImageRequest>,
    /// The casting item, for its backdrop's blurhash.
    item: Option<jellyfin::models::BaseItemDto>,
    /// The connection dropped and is being retried.
    reconnecting: bool,
    /// The receiver can seek the stream it plays.
    can_seek: bool,
    /// The audio and subtitle choices' labels for the track showing, for the controller's chips
    /// and rows.
    audio: Option<String>,
    subtitle: Option<String>,
    /// The chapter playing, for the phone's row.
    chapter: Option<String>,
}

struct ChaptersMenu {
    item_id: String,
    rows: Vec<markers::Chapter>,
    /// The index of the chapter being played, if any.
    current: Option<usize>,
}

struct SettingsMenu {
    adjustments: Adjustments,
    in_group: bool,
    /// The menu of a cast: the tracks only, since the receiver has no speed or delays.
    casting: bool,
    audio: Option<i32>,
    subtitle: SubtitleChoice,
    audio_choices: Vec<Choice>,
    subtitle_choices: Vec<Choice>,
    default_audio: Option<i32>,
    default_subtitle: Option<i32>,
    /// Offers *Search for subtitles.* at the end of the Subtitles tab.
    can_search: bool,
    can_sync: bool,
    /// The playback info overlay shows.
    info: bool,
    /// The menu has the sleep timer (`Services::sleep_timer_offered`).
    sleep_offered: bool,
    /// Where the sleep timer is, and its words ("off", "12 min left").
    sleep: SleepChoice,
    sleep_text: String,
    /// The second subtitle shown, and what can be picked for it (empty: no second subtitle here).
    secondary: Option<i32>,
    secondary_choices: Vec<Choice>,
    /// How the picture fills the window, when libmpv plays (Media3 can't change it).
    aspect: Option<Aspect>,
    /// Deinterlacing on or off, when libmpv plays.
    deinterlace: Option<bool>,
}

/// The sleep timer's choices, in the order its stepper goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SleepChoice {
    Off,
    Minutes(u64),
    EndOfItem,
}

impl SleepChoice {
    /// The choice a step moves to: off, the minutes, then the end of the item. Reset is off.
    fn stepped(self, step: Step) -> Self {
        let order: Vec<SleepChoice> = std::iter::once(SleepChoice::Off)
            .chain(SLEEP_MINUTES.map(SleepChoice::Minutes))
            .chain(std::iter::once(SleepChoice::EndOfItem))
            .collect();
        let at = order.iter().position(|choice| *choice == self).unwrap_or(0);
        match step {
            Step::Reset => SleepChoice::Off,
            Step::Down => order[at.saturating_sub(1)],
            Step::Up => order[(at + 1).min(order.len() - 1)],
        }
    }
}

impl SettingsMenu {
    /// The tabs: no Subtitles without any, since a delay and a size would do nothing.
    fn tabs(&self) -> &'static [SettingsTab] {
        if self.casting {
            return if self.subtitle_choices.is_empty() {
                &[SettingsTab::Audio]
            } else {
                &[SettingsTab::Audio, SettingsTab::Subtitles]
            };
        }
        if self.subtitle_choices.is_empty() && !self.can_search {
            &[SettingsTab::Audio, SettingsTab::General]
        } else {
            &SettingsTab::ALL
        }
    }

    /// The tab to show for the one remembered: a version without subtitles can take over while
    /// their tab is it.
    fn tab(&self, remembered: SettingsTab) -> SettingsTab {
        let fallback = if self.casting {
            SettingsTab::Audio
        } else {
            SettingsTab::General
        };
        Some(remembered)
            .filter(|tab| self.tabs().contains(tab))
            .unwrap_or(fallback)
    }
}

/// Whether Previous and Next have somewhere to go, as `Services::can_skip` answers it (the
/// group's queue in a SyncPlay group, the neighbouring episodes otherwise), read once for all
/// three layouts. In a group the buttons name no episode, since the queue's entry may be
/// anything.
#[derive(Clone, Copy)]
struct Skip {
    previous: bool,
    next: bool,
    in_group: bool,
}

impl Skip {
    fn read(services: &Services) -> Self {
        Self {
            previous: services.can_skip(false),
            next: services.can_skip(true),
            in_group: services.in_group(),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Menus {
    chapters: bool,
    settings: bool,
}

impl View {
    fn read(
        state: &NowPlaying,
        menus: Menus,
        show_remaining: bool,
        can_search: bool,
        seek_step: f64,
        skip: Skip,
    ) -> Self {
        let title = state.item.name.clone();
        let title_aside = (state.item.kind == BaseItemKind::Episode).then(|| {
            let (series, _) = card_text(&state.item);
            match episode_label(&state.item) {
                label if label.is_empty() => series,
                label => format!("{series} \u{00b7} {label}"),
            }
        });
        let mut time = match state.duration {
            Some(duration) if show_remaining => format!(
                "-{} / {}",
                timestamp(duration.saturating_sub(state.position)),
                timestamp(duration)
            ),
            duration => format!(
                "{} / {}",
                timestamp(state.position),
                duration.map(timestamp).unwrap_or_else(|| "--:--".into())
            ),
        };
        if let Some(name) = markers::current_chapter(&state.chapters, state.position).and_then(|c| c.name.as_ref()) {
            time = format!("{time} \u{00b7} {name}");
        }
        // Chapter starts as fractions of the seek bar.
        let chapter_marks = match state.duration.filter(|duration| !duration.is_zero()) {
            Some(duration) => state
                .chapters
                .iter()
                .filter(|chapter| !chapter.start.is_zero() && chapter.start < duration)
                .map(|chapter| chapter.start.as_secs_f32() / duration.as_secs_f32())
                .collect(),
            None => Vec::new(),
        };
        let version_name = state
            .versions
            .iter()
            .find(|version| version.id == state.source.id)
            .or_else(|| state.versions.first())
            .map(|version| version.name.clone());
        let next_label = state.next.as_ref().map(|next| {
            let (series, episode) = card_text(next);
            if next.kind == BaseItemKind::Episode {
                episode
            } else {
                series
            }
        });
        Self {
            title,
            title_aside,
            paused: state.paused,
            muted: state.muted,
            loading: state.loading,
            position: state.position,
            duration: state.duration,
            volume: state.volume,
            speed: state.adjustments.speed,
            aspect: state.aspect,
            ab_loop: state.duration.filter(|d| !d.is_zero()).and_then(|duration| {
                let fraction = |at: Duration| (at.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
                let (a, b) = state.ab_loop.points()?;
                Some((fraction(a), b.map(fraction)))
            }),
            seek_step,
            group: state.group_item.is_some(),
            transcoding: state.is_transcoding(),
            time,
            chapter_marks,
            chapter_count: state.chapters.len(),
            previous_tip: skip.previous.then(|| match (skip.in_group, &state.previous) {
                (false, Some(previous)) => previous_tip(previous),
                _ => tr!("player-previous"),
            }),
            next_tip: skip.next.then(|| match (skip.in_group, &state.next) {
                (false, Some(next)) => next_tip(next),
                _ => tr!("player-next"),
            }),
            versions: state.versions.clone(),
            source_id: state.source.id.clone(),
            version_name,
            skippable: state.skippable(),
            show_up_next: state.show_up_next(),
            next_label,
            autoplay_in: state
                .autoplays()
                .then(|| state.up_next_from().zip(state.duration))
                .flatten()
                .map(|(from, end)| {
                    countdown_pill::progress(state.position.as_secs_f64(), from.as_secs_f64(), end.as_secs_f64())
                }),
            resume: state.resume_prompt(),
            chapters: menus.chapters.then(|| ChaptersMenu {
                item_id: state.item.id.clone(),
                rows: state.chapters.clone(),
                current: markers::current_chapter(&state.chapters, state.position).map(|chapter| chapter.index),
            }),
            settings: menus.settings.then(|| {
                let (audio_choices, subtitle_choices) = tracks::track_choices(&state.source);
                let subtitle_shown = match state.subtitle {
                    SubtitleChoice::Stream(index) => Some(index),
                    SubtitleChoice::Off => None,
                    SubtitleChoice::Auto => state.source.default_subtitle_stream_index.filter(|&index| index >= 0),
                };
                SettingsMenu {
                    adjustments: state.adjustments,
                    in_group: state.group_item.is_some(),
                    casting: false,
                    audio: state.audio,
                    subtitle: state.subtitle,
                    audio_choices,
                    subtitle_choices,
                    default_audio: state.source.default_audio_stream_index,
                    default_subtitle: state.source.default_subtitle_stream_index,
                    can_search,
                    can_sync: false,
                    info: false,
                    sleep_offered: true,
                    sleep: SleepChoice::Off,
                    sleep_text: String::new(),
                    secondary: state.secondary_subtitle,
                    aspect: state.mpv.then_some(state.aspect),
                    deinterlace: state.mpv.then_some(state.deinterlace),
                    secondary_choices: if state.mpv {
                        let files = state.is_transcoding().then_some(state.stream.subtitle_files.as_slice());
                        tracks::secondary_choices(&state.source, files, subtitle_shown)
                    } else {
                        Vec::new()
                    },
                }
            }),
            audio_button: tracks::count(&state.source, MediaStreamType::Audio) > 1,
            subtitles_button: tracks::count(&state.source, MediaStreamType::Subtitle) > 0,
            can_search_subtitles: can_search,
            subtitle_shown: match state.subtitle {
                SubtitleChoice::Stream(index) => Some(index),
                SubtitleChoice::Off => None,
                SubtitleChoice::Auto => state.source.default_subtitle_stream_index.filter(|&index| index >= 0),
            },
            subtitle_default: state
                .source
                .default_subtitle_stream_index
                .filter(|&index| index >= 0)
                .or_else(|| {
                    state
                        .source
                        .media_streams
                        .iter()
                        .find(|stream| stream.kind == MediaStreamType::Subtitle)
                        .map(|stream| stream.index)
                }),
            cast: None,
        }
    }

    /// The view of a cast: what the TV reported, with the item's versions, tracks and chapters
    /// once it's fetched from the server.
    fn read_cast(
        casting: &crate::cast::Casting,
        device_name: &str,
        reconnecting: bool,
        menus: Menus,
        seek_step: f64,
    ) -> Self {
        let item = casting.item.as_ref();
        let position = casting.position();
        let title = item.map_or_else(|| casting.name.clone(), |item| item.name.clone());
        let title_aside = match item {
            Some(item) if item.kind == BaseItemKind::Episode => {
                let (series, _) = card_text(item);
                Some(match episode_label(item) {
                    label if label.is_empty() => series,
                    label => format!("{series} \u{00b7} {label}"),
                })
            }
            Some(_) => None,
            None => casting.series_name.clone(),
        };
        let chapters = item.map(|item| markers::chapters(&item.chapters)).unwrap_or_default();
        let sources = item.map(|item| item.media_sources.as_slice()).unwrap_or_default();
        let versions: Vec<Version> = sources
            .iter()
            .enumerate()
            .map(|(i, source)| {
                let number = i + 1;
                Version {
                    id: source.id.clone(),
                    name: source
                        .name
                        .clone()
                        .unwrap_or_else(|| tr!("player-version-number", number = number)),
                }
            })
            .collect();
        let source = sources
            .iter()
            .find(|source| Some(&source.id) == casting.media_source_id.as_ref())
            .or_else(|| sources.first());
        let source_id = source.map(|source| source.id.clone()).unwrap_or_default();
        let version_name = versions
            .iter()
            .find(|version| version.id == source_id)
            .map(|version| version.name.clone());
        let subtitle = casting.subtitle_choice();
        let (audio_choices, subtitle_choices) = source.map(tracks::track_choices).unwrap_or_default();
        let count = |kind| source.map_or(0, |source| tracks::count(source, kind));
        let default_audio = source.and_then(|source| source.default_audio_stream_index);
        let default_subtitle = source
            .and_then(|source| source.default_subtitle_stream_index)
            .filter(|&index| index >= 0);
        let subtitle_shown = match subtitle {
            SubtitleChoice::Stream(index) => Some(index),
            SubtitleChoice::Off => None,
            SubtitleChoice::Auto => default_subtitle,
        };
        // The labels the controller's chips and rows show for what plays now: the same lists the
        // menus offer, so they name the chosen track the way it's listed there.
        let chosen = |choices: &[Choice], index: Option<i32>| {
            choices
                .iter()
                .find(|choice| Some(choice.value) == index)
                .map(|choice| choice.label.clone())
        };
        let audio_label = chosen(&audio_choices, casting.audio.or(default_audio))
            .or_else(|| audio_choices.first().map(|choice| choice.label.clone()));
        let subtitle_label = chosen(&subtitle_choices, subtitle_shown.or(Some(SUBTITLES_OFF)));
        Self {
            title,
            title_aside,
            paused: casting.paused,
            muted: casting.muted,
            // Until the TV reports the item playing.
            loading: !casting.playing,
            position,
            duration: casting.duration,
            volume: casting.volume,
            speed: 1.,
            aspect: Aspect::Fit,
            ab_loop: None,
            seek_step,
            group: false,
            transcoding: false,
            // The controller draws its own seek bar's times, so the clock's text and the bar's
            // chapter marks are the video player's.
            time: String::new(),
            chapter_marks: Vec::new(),
            chapter_count: chapters.len(),
            // The receiver keeps its own queue, which it doesn't report: the buttons are always
            // there, and it ignores what it has nothing for.
            previous_tip: Some(tr!("player-previous")),
            next_tip: Some(tr!("player-next")),
            versions,
            source_id,
            version_name,
            skippable: None,
            show_up_next: false,
            next_label: None,
            autoplay_in: None,
            resume: None,
            chapters: menus.chapters.then(|| ChaptersMenu {
                item_id: item.map(|item| item.id.clone()).unwrap_or_default(),
                current: markers::current_chapter(&chapters, position).map(|chapter| chapter.index),
                rows: chapters.clone(),
            }),
            settings: menus.settings.then(|| SettingsMenu {
                adjustments: Adjustments::default(),
                in_group: false,
                casting: true,
                audio: casting.audio,
                subtitle,
                audio_choices,
                subtitle_choices,
                default_audio,
                default_subtitle,
                can_search: false,
                can_sync: false,
                info: false,
                sleep_offered: true,
                sleep: SleepChoice::Off,
                sleep_text: String::new(),
                secondary: None,
                secondary_choices: Vec::new(),
                aspect: None,
                deinterlace: None,
            }),
            audio_button: count(MediaStreamType::Audio) > 1,
            subtitles_button: count(MediaStreamType::Subtitle) > 0,
            can_search_subtitles: false,
            subtitle_shown,
            subtitle_default: default_subtitle,
            cast: Some(CastView {
                device: device_name.to_owned(),
                backdrop: item.and_then(|item| item.backdrop_image()),
                item: item.cloned(),
                reconnecting,
                can_seek: casting.can_seek,
                audio: audio_label,
                subtitle: subtitle_label,
                chapter: markers::current_chapter(&chapters, position).and_then(|chapter| chapter.name.clone()),
            }),
        }
    }

    /// Which button stays lit while the menu shows `tab`: the tab's own, or the gear for a tab
    /// whose button this item doesn't have.
    fn lit_button(&self, tab: SettingsTab) -> SettingsTab {
        lit_button(
            tab,
            self.audio_button,
            self.subtitles_button || self.can_search_subtitles,
        )
    }

    /// The labels at the end of the top bar, in order.
    fn badges(&self) -> Vec<String> {
        let mut badges = Vec::new();
        if self.group {
            badges.push(tr!("player-badge-syncplay"));
        }
        if self.transcoding {
            badges.push(tr!("player-badge-transcoding"));
        }
        badges
    }

    /// The version picker's label, when there's a version to switch to.
    fn version_picker(&self) -> Option<String> {
        (self.versions.len() >= 2).then(|| self.version_name.clone().unwrap_or_else(|| tr!("player-version")))
    }
}

/// The tabs of the player's settings menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    Audio,
    Subtitles,
    General,
}

impl SettingsTab {
    const ALL: [Self; 3] = [Self::Audio, Self::Subtitles, Self::General];

    fn label(self) -> String {
        match self {
            Self::Audio => tr!("player-audio"),
            Self::Subtitles => tr!("player-subtitles"),
            Self::General => tr!("player-tab-general"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Audio => GLYPH_AUDIOTRACK,
            Self::Subtitles => GLYPH_CLOSED_CAPTION,
            Self::General => GLYPH_SETTINGS,
        }
    }
}

/// The previous and next buttons' tooltips: what each one plays, or just the direction for the
/// kinds of item neither names.
fn previous_tip(item: &jellyfin::models::BaseItemDto) -> String {
    match item.kind {
        BaseItemKind::Episode => tr!("player-previous-episode"),
        BaseItemKind::Movie => tr!("player-previous-movie"),
        _ => tr!("player-previous"),
    }
}

fn next_tip(item: &jellyfin::models::BaseItemDto) -> String {
    match item.kind {
        BaseItemKind::Episode => tr!("player-next-episode"),
        BaseItemKind::Movie => tr!("player-next-movie"),
        _ => tr!("player-next"),
    }
}

/// The skip buttons' icons for a step in seconds: Material has them for 5, 10 and 30; a step
/// without one (15) gets the plain arrows.
fn seek_icons(step: f64) -> (&'static str, &'static str) {
    match step.round() as u32 {
        5 => (GLYPH_REPLAY_5, GLYPH_FORWARD_5),
        10 => (GLYPH_REPLAY_10, GLYPH_FORWARD_10),
        30 => (GLYPH_REPLAY_30, GLYPH_FORWARD_30),
        _ => (GLYPH_FAST_REWIND, GLYPH_FAST_FORWARD),
    }
}

/// Under this many seconds a delay reads as zero.
const DELAY_ZERO: f64 = 0.05;

/// Whether a delay has left its zero by enough to read as moved (its stepper's reset shows).
fn delay_moved(seconds: f64) -> bool {
    seconds.abs() >= DELAY_ZERO
}

/// A playback speed as the player writes it: "1.5x", "0.75x", with the language's decimal mark.
pub(crate) fn speed_text(speed: f64) -> String {
    format!("{}x", i18n::decimal(speed.to_string()))
}

/// A settings value's step: "0.0 s" at zero, "+0.3 s" and "-0.1 s" otherwise.
fn delay_text(seconds: f64) -> String {
    let text = if seconds.abs() < DELAY_ZERO {
        "0.0".to_owned()
    } else {
        format!("{seconds:+.1}")
    };
    format!("{} s", i18n::decimal(text))
}

/// See [`View::lit_button`].
fn lit_button(tab: SettingsTab, audio_button: bool, subtitles_button: bool) -> SettingsTab {
    match tab {
        SettingsTab::Audio if audio_button => tab,
        SettingsTab::Subtitles if subtitles_button => tab,
        _ => SettingsTab::General,
    }
}

/// One of the settings menu's buttons, standing for `button`'s tab, was pressed: the lit one
/// closes the menu, and any other shows its tab. Returns whether the menu is open afterwards.
fn press_settings(tab: &mut SettingsTab, button: SettingsTab, lit: bool) -> bool {
    if lit {
        return false;
    }
    *tab = button;
    true
}

/// The control bars' buttons over the video: white icons with no frame at rest, a white circle
/// at 16 % under the pointer, and while a button's menu is open the circle stays with its icon
/// in `BRAND`. White rather than a muted ink, so the icons read on bright pictures.
const CONTROLS: round_button::Colours = round_button::Colours {
    circle: over_video::ROUND_HOVER,
    ink: over_video::FOREGROUND,
    ink_hover: over_video::FOREGROUND,
    on: over_video::BRAND,
};

/// A control-bar button, `size` across. Not focusable: the player's keys are `keys.rs`'s. Its
/// accessible name is the tooltip's text without the key hint, so a screen reader reads "Back"
/// rather than "Back (Esc)". `tokens` is accepted for the call sites that draw in the app's
/// theme (the cast controller); the over-video colours are the caller's dark set either way
/// (the controller's own buttons use `round_button::icon_button` with no colours).
fn control_button(icon: &str, size: f32, label: &str, on: Option<bool>, _tokens: &Tokens, scale: f32) -> El {
    let name = label.split(" (").next().unwrap_or(label);
    round_button::icon_button(
        icon,
        name,
        size,
        (size * CONTROL_ICON).round(),
        on,
        false,
        true,
        Some(CONTROLS),
        &Tokens::DARK,
        scale,
    )
    .focusable(false)
}

/// A small label in the player's bars (SyncPlay, Transcoding, the speed).
fn label_badge(text: &str, scale: f32) -> El {
    badge::label(text, over_video::SURFACE_SUBTLE, over_video::MUTED_FOREGROUND, scale)
}

/// A panel hung from the element keyed `anchor_key`, over the design's right end, above it:
/// the settings, chapters and queue panels. `content` is the caller's column; the panel's
/// width includes its padding, as `popup::panel_view`'s does.
fn panel(anchor_key: &str, width: f32, content: El) -> El {
    let tokens = &Tokens::DARK;
    el().key("player-panel")
        .w(width)
        .radius(16.)
        .fill(tokens.surface)
        .border(1.0, tokens.surface_border)
        .shadow(8.0, 24.0, tokens.surface_shadow)
        .padding(CHAPTERS_PAD)
        .anchored(anchor_key.to_owned(), Side::Top, rune::Align::End, 4.)
        .child(content)
}

/// The ghost button under the pointer: the menu inset at half strength, which the settings
/// menu's tabs hover with.
fn ghost_hover() -> rune::Color {
    let inset = over_video::MENU_INSET;
    rune::Color {
        r: inset.r,
        g: inset.g,
        b: inset.b,
        a: 0.5,
    }
}

/// The volume at `x` points along a slider `width` wide that reaches `max`. Past 100% the 100%
/// mark holds a band of its own ([`BOOST_BAND_BEFORE`], [`BOOST_BAND_AFTER`]), and the stretches
/// either side share out the rest, so a drag parks on 100% and is pulled on past it.
fn slider_volume(x: f32, width: f32, max: f64) -> f64 {
    let x = x.clamp(0., width);
    if max <= 100. {
        return f64::from(x / width) * max;
    }
    let mark = width * (100. / max) as f32;
    let (below, above) = (mark - BOOST_BAND_BEFORE, mark + BOOST_BAND_AFTER);
    if x < below {
        f64::from(x / below) * 100.
    } else if x <= above {
        100.
    } else {
        100. + f64::from((x - above) / (width - above)) * (max - 100.)
    }
}

/// A prompt's countdown pill (Skip intro, Play now): `BRAND` with the dark ink on it.
fn pill_colours() -> countdown_pill::Colours {
    countdown_pill::Colours {
        fill: over_video::BRAND,
        hover: over_video::BRAND_HOVER,
        ink: over_video::BRAND_FOREGROUND,
        track: over_video::BRAND_TRACK,
    }
}

/// The resume prompt's pill: the menus' surface, its *Start over* in `BRAND`.
fn note_colours() -> prompt::Note {
    prompt::Note {
        fill: over_video::MENU,
        border: over_video::MENU_BORDER,
        ink: over_video::FOREGROUND,
        action: over_video::BRAND,
        action_hover: over_video::BRAND_HOVER,
        action_ink: over_video::BRAND_FOREGROUND,
    }
}

fn subtitle_sync_allowed(services: &Services) -> bool {
    !services.is_casting()
        && !services.in_group()
        && services
            .playback
            .now_playing()
            .is_some_and(|state| !state.stream.from_disk && state.group_item.is_none())
}

/// How an aspect mode is named in the menu and the bar.
fn aspect_text(aspect: Aspect) -> String {
    match aspect {
        Aspect::Fit => tr!("player-aspect-fit"),
        Aspect::Fill => tr!("player-aspect-fill"),
        Aspect::Stretch => tr!("player-aspect-stretch"),
        Aspect::Widescreen => "16:9".into(),
        Aspect::Standard => "4:3".into(),
    }
}

fn segmented_colours() -> segmented::Colours {
    segmented::Colours {
        track: over_video::MENU_INSET,
        hover: over_video::MENU_INSET_HOVER,
        ink: over_video::MENU_INK,
        chosen: over_video::BRAND,
        chosen_ink: over_video::BRAND_FOREGROUND,
    }
}

fn stepper_colours() -> stepper::Colours {
    stepper::Colours {
        fill: over_video::MENU_INSET,
        hover: over_video::MENU_INSET_HOVER,
        ink: over_video::MENU_INK,
        ink_muted: over_video::MUTED_FOREGROUND,
    }
}

fn stepped_delay(delay: f64, step: Step) -> f64 {
    match step {
        Step::Down => delay - Adjustments::DELAY_STEP,
        Step::Up => delay + Adjustments::DELAY_STEP,
        Step::Reset => 0.,
    }
}

/// A chapter row's colours, in the player's dark set over the video.
fn chapter_colours() -> media_row::ChapterColours {
    media_row::ChapterColours {
        current: over_video::BRAND.alpha(0.16),
        ink_current: over_video::BRAND,
        hover: over_video::ROW_HOVER,
        ink: over_video::FOREGROUND,
        ink_muted: over_video::MUTED_FOREGROUND,
    }
}

/// The time `x` along a bar from `left`, `width` wide, names, clamped to the bar's ends.
fn time_at(left: f32, width: f32, duration: Duration, x: f32) -> Duration {
    if width <= 0. {
        return Duration::ZERO;
    }
    let fraction = ((x - left) / width).clamp(0., 1.);
    Duration::from_secs_f64(f64::from(fraction) * duration.as_secs_f64())
}

/// Rune's wheel delta in wheel notches, positive upwards (volume up). One line delta is one
/// notch: X11, Windows and Wayland normalise a notch to it. Precise (point) deltas are a
/// trackpad's, at [`PIXELS_PER_NOTCH`] points per notch. Rune's `dy` is positive downwards, so
/// the sign flips from egui's.
fn wheel_notches(precise: bool, dy: f32) -> f32 {
    if precise { -dy / PIXELS_PER_NOTCH } else { -dy }
}

/// Turns wheel notches (positive is scrolling up) into whole volume steps, one notch per step,
/// keeping the leftover notches for the next event. One event makes at most
/// `MAX_STEPS_PER_SCROLL`.
pub fn scroll_steps(pending: f32, notches: f32) -> (f32, i32) {
    let total = (pending + notches).clamp(-MAX_STEPS_PER_SCROLL, MAX_STEPS_PER_SCROLL);
    let steps = total.trunc() as i32;
    (total - steps as f32, steps)
}

/// A settings row: `label` and the keys that do the same at the left, and `control` at the
/// right, as wide as a stepper's pill where the old row fixed it.
fn labelled_el(label: &str, keys: Option<&str>, control: El, scale: f32) -> El {
    let mut line = row()
        .key("player-labelled-row")
        .w_full()
        .h(ROW_H)
        .pl(8.)
        .gap(8.)
        .center_y()
        .child(
            text(label.to_owned())
                .key("player-labelled-label")
                .font(text_style::style("sm", scale))
                .color(over_video::MENU_INK),
        );
    if let Some(keys) = keys {
        line = line.child(
            text(keys.to_owned())
                .key("player-labelled-keys")
                .font(text_style::style("xs", scale))
                .color(over_video::MUTED_FOREGROUND),
        );
    }
    line.child(el().grow(1.0)).child(control)
}

/// Off and On, the one that's true chosen, at the right as wide as a stepper's pill, so the
/// General tab's short controls line up.
fn on_off_el(on: bool, scale: f32, on_pick: impl Fn(&mut State, usize) + Send + Sync + 'static) -> El {
    let off = tr!("settings-off");
    let on_label = tr!("settings-on");
    el().key("player-on-off").w(stepper::PILL_W).child(segmented::show(
        &[off.as_str(), on_label.as_str()],
        Some(usize::from(on)),
        segmented_colours(),
        scale,
        on_pick,
    ))
}

/// A delay's stepper, with the keys that do the same, if it has any. A delay is "moved" past
/// what its text rounds to zero.
fn delay_stepper_el(
    delay: f64,
    keys: Option<&str>,
    scale: f32,
    on_step: impl Fn(&mut State, Step) + Send + Sync + 'static,
    tokens: &Tokens,
) -> El {
    stepper::row(
        &tr!("player-delay"),
        keys,
        &delay_text(delay),
        delay_moved(delay),
        stepper_colours(),
        tokens,
        scale,
        on_step,
    )
}

/// The Audio tab's tracks. A pick changes the audio track at once.
fn audio_tracks_el(menu: &SettingsMenu, tokens: &Tokens, scale: f32) -> El {
    track_picker::list(
        &menu.audio_choices,
        menu.audio.or(menu.default_audio),
        &tr!("player-no-audio-tracks"),
        tokens,
        scale,
        |s: &mut State, value: i32| s.player_change_audio(value),
    )
}

/// The Subtitles tab's tracks.
fn subtitle_tracks_el(menu: &SettingsMenu, selected: i32, tokens: &Tokens, scale: f32) -> El {
    track_picker::list(
        &menu.subtitle_choices,
        Some(selected),
        &tr!("player-no-subtitles"),
        tokens,
        scale,
        |s: &mut State, value: i32| s.player_change_subtitle_value(value),
    )
}

/// A menu row with an icon and a label at the menu's rows, boxed like the on/off rows are not:
/// the *Search for subtitles.* and *Sync subtitle.* rows.
fn menu_icon_row(icon: &str, label: &str, scale: f32, on_press: impl Fn(&mut State) + Send + Sync + 'static) -> El {
    row()
        .key("player-menu-icon-row")
        .role("menuitem")
        .label(label.to_owned())
        .w_full()
        .h(34. * scale)
        .px(10.)
        .gap(10.)
        .center_y()
        .hover(over_video::ROW_HOVER)
        .child(
            el().key("player-menu-icon-slot").w(18. * scale).center().child(
                text(icon.to_owned())
                    .key("player-menu-icon")
                    .font(text_style::icon_at(18. * scale, true))
                    .color(over_video::MENU_INK),
            ),
        )
        .child(
            text(label.to_owned())
                .key("player-menu-icon-label")
                .grow(1.0)
                .shrink()
                .truncate()
                .font(text_style::style("sm", scale))
                .color(over_video::MENU_INK),
        )
        .on_press(on_press)
        .focusable(false)
}

fn search_row_el(scale: f32) -> El {
    menu_icon_row(GLYPH_SEARCH, &tr!("player-search-subtitles"), scale, |s: &mut State| {
        s.player_open_search()
    })
}

fn sync_row_el(scale: f32) -> El {
    menu_icon_row(GLYPH_SYNC, &tr!("subtitle-sync-entry"), scale, |s: &mut State| {
        s.player_open_sync()
    })
}

/// The second subtitle's row, which names the one showing and opens the tracks as a dark popup
/// menu beside the settings panel. Returns nothing: a pick applies at once.
fn second_subtitle_el(menu: &SettingsMenu, s: &State, tokens: &Tokens, scale: f32) -> El {
    let selected = menu.secondary.unwrap_or(SUBTITLES_OFF);
    let name = menu
        .secondary_choices
        .iter()
        .find(|choice| choice.value == selected)
        .map(|choice| choice.label.clone())
        .unwrap_or_else(|| tr!("player-subtitles-off"));
    let choices = menu.secondary_choices.clone();
    let row_el = row()
        .key("player-second-subtitle-row")
        .role("button")
        .label(format!("{}, {}", tr!("player-second-subtitle"), name))
        .w_full()
        .h(34. * scale)
        .px(10.)
        .gap(10.)
        .center_y()
        .hover(over_video::ROW_HOVER)
        .child(
            text(tr!("player-second-subtitle"))
                .key("player-second-subtitle-label")
                .grow(1.0)
                .shrink()
                .truncate()
                .font(text_style::style("sm", scale))
                .color(over_video::MENU_INK),
        )
        .child(
            text(name)
                .key("player-second-subtitle-value")
                .font(text_style::style("xs", scale))
                .color(over_video::MUTED_FOREGROUND)
                .truncate(),
        )
        .on_press(move |s: &mut State| {
            let entries = track_picker::menu_entries(&choices, Some(selected));
            let owned = choices.clone();
            s.open_menu(
                "player-second-subtitle-row",
                entries,
                crate::widgets::popup::Opened::Pointer,
                crate::widgets::popup::MenuOptions {
                    width: Some(SETTINGS_W),
                    dark: true,
                    kit_trigger: true,
                    ..Default::default()
                },
                None,
                move |st: &mut State, index: usize| {
                    if let Some(choice) = owned.get(index) {
                        st.player_change_secondary_value(choice.value);
                    }
                },
            );
        })
        .focusable(false);
    crate::widgets::popup::kit_trigger(s, "player-second-subtitle-row", row_el, tokens, scale)
}

/// The General tab's speed: a row naming it that opens the speeds (or the note in a SyncPlay
/// group).
fn speed_options_el(menu: &SettingsMenu, s: &State, keys: bool, tokens: &Tokens, scale: f32) -> El {
    if menu.in_group {
        return labelled_el(
            &tr!("player-speed"),
            None,
            text(tr!("player-normal-in-syncplay"))
                .key("player-speed-note")
                .font(text_style::style("sm", scale))
                .color(over_video::MUTED_FOREGROUND),
            scale,
        );
    }
    let current = menu.adjustments.speed;
    let selected = Adjustments::SPEEDS
        .iter()
        .position(|speed| (speed - current).abs() < 1e-6)
        .unwrap_or(2);
    let choices: Vec<Choice> = Adjustments::SPEEDS
        .iter()
        .enumerate()
        .map(|(index, speed)| Choice {
            label: speed_text(*speed),
            value: index as i32,
        })
        .collect();
    labelled_el(
        &tr!("player-speed"),
        keys.then_some("[  ]"),
        track_picker::opener(
            s,
            "player-speed-box",
            &speed_text(current),
            &tr!("player-speed"),
            &choices,
            Some(selected as i32),
            stepper::PILL_W,
            tokens,
            scale,
            |s: &mut State, index: i32| {
                if let Some(speed) = Adjustments::SPEEDS.get(index as usize) {
                    s.player_set_speed(*speed);
                }
            },
        ),
        scale,
    )
}

/// The General tab's aspect row.
fn aspect_row_el(aspect: Aspect, s: &State, keys: bool, tokens: &Tokens, scale: f32) -> El {
    let selected = Aspect::ALL.iter().position(|&mode| mode == aspect).unwrap_or(0);
    let choices: Vec<Choice> = Aspect::ALL
        .iter()
        .enumerate()
        .map(|(index, mode)| Choice {
            label: aspect_text(*mode),
            value: index as i32,
        })
        .collect();
    labelled_el(
        &tr!("player-aspect"),
        keys.then_some("a"),
        track_picker::opener(
            s,
            "player-aspect-box",
            &aspect_text(aspect),
            &tr!("player-aspect"),
            &choices,
            Some(selected as i32),
            stepper::PILL_W,
            tokens,
            scale,
            |s: &mut State, index: i32| {
                if let Some(mode) = Aspect::ALL.get(index as usize) {
                    s.player_set_aspect(*mode);
                }
            },
        ),
        scale,
    )
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{
        BOOST_PAUSE, DELAY_ZERO, Fade, MAX_STEPS_PER_SCROLL, PIXELS_PER_NOTCH, PlayerPage, SettingsTab, SleepChoice,
        VOLUME_STEP, delay_moved, delay_text, lit_button, press_settings, scroll_steps, slider_volume, speed_text,
        stepped_delay, time_at, wheel_notches,
    };
    use crate::playback::{Adjustments, DEFAULT_SEEK_STEP};
    use crate::widgets::stepper::Step;

    /// With the boost, the points round the 100% mark all mean 100%, and the ends still reach 0
    /// and the top; without it the slider is a straight line to 100.
    #[test]
    fn the_volume_slider_parks_on_100() {
        let (width, max) = (96., 150.);
        let mark = width * 100. / 150.;
        assert_eq!(slider_volume(0., width, max), 0.);
        assert_eq!(slider_volume(width, width, max), max);
        for x in [mark - 2., mark, mark + 5., mark + 9.] {
            assert_eq!(slider_volume(x, width, max), 100., "at {x}");
        }
        assert!(slider_volume(mark - 4., width, max) < 100.);
        assert!(slider_volume(mark + 11., width, max) > 100.);
        assert_eq!(slider_volume(width / 2., width, 100.), 50.);
    }

    /// The gear stands in for a tab whose button this item doesn't have.
    #[test]
    fn the_gear_lights_up_for_a_tab_without_a_button() {
        use SettingsTab::{Audio, General, Subtitles};
        assert_eq!(lit_button(Audio, true, true), Audio);
        assert_eq!(lit_button(Subtitles, true, true), Subtitles);
        assert_eq!(lit_button(General, true, true), General);
        assert_eq!(lit_button(Audio, false, true), General);
        assert_eq!(lit_button(Subtitles, true, false), General);
    }

    /// Each settings button opens the menu on its own tab; the lit one closes it; and another
    /// one moves to its tab rather than closing the menu.
    #[test]
    fn the_settings_buttons_open_switch_and_close() {
        use SettingsTab::{Audio, General};
        let mut tab = General;
        // Pressing Audio's button (not lit) opens the menu on Audio.
        assert!(press_settings(&mut tab, Audio, false));
        assert_eq!(tab, Audio);
        // Pressing the gear (not lit for Audio) moves to General and stays open.
        assert!(press_settings(&mut tab, General, false));
        assert_eq!(tab, General);
        // Pressing the lit gear closes it.
        assert!(!press_settings(&mut tab, General, true));
        assert_eq!(tab, General);
    }

    #[test]
    fn the_sleep_timer_steps_from_off_through_the_minutes_to_the_end_of_the_item() {
        use SleepChoice::{EndOfItem, Minutes, Off};
        assert_eq!(Off.stepped(Step::Up), Minutes(15));
        assert_eq!(Minutes(15).stepped(Step::Up), Minutes(30));
        assert_eq!(Minutes(60).stepped(Step::Up), EndOfItem);
        assert_eq!(EndOfItem.stepped(Step::Up), EndOfItem);
        assert_eq!(EndOfItem.stepped(Step::Down), Minutes(60));
        assert_eq!(Minutes(15).stepped(Step::Down), Off);
        assert_eq!(Off.stepped(Step::Down), Off);
        assert_eq!(Minutes(45).stepped(Step::Reset), Off);
    }

    #[test]
    fn a_stepper_offers_its_reset_only_away_from_the_default() {
        // The moved test the delay stepper rows use: at (or rounding to) zero, no reset.
        assert!(!delay_moved(0.));
        assert!(!delay_moved(0.04));
        assert!(delay_moved(0.1));
        assert!(delay_moved(-0.3));
        // A step back lands a float's error off zero, which still counts as zero.
        let back = stepped_delay(0.1, Step::Down);
        assert!(!delay_moved(back));
        assert_eq!(stepped_delay(0.3, Step::Reset), 0.);
    }

    #[test]
    fn the_controls_are_up_on_the_players_first_frame() {
        // `new` reads the player's settings from the config (read-only here).
        let page = PlayerPage::new();
        // The page opens with them up (and the timer running), so the first session shows them
        // on its first frame; the fade turns toward shown there.
        assert!(page.controls_visible);
        assert_eq!(page.fade.borrow().to, 1.);
        assert_eq!(page.fade.borrow().alpha_at(Instant::now(), true), 1.);
    }

    #[test]
    fn the_fade_turns_from_where_it_is() {
        let mut fade = Fade::default();
        let t0 = Instant::now();
        fade.turn(false, t0);
        assert!((fade.alpha_at(t0, true) - 1.).abs() < 0.01);
        let mid = t0 + Duration::from_millis(125);
        let alpha = fade.alpha_at(mid, true);
        assert!(alpha > 0.3 && alpha < 0.7, "mid-fade out: {alpha}");
        // Turning back mid-fade carries on from there, not from 0.
        fade.turn(true, mid);
        assert!((fade.alpha_at(mid, true) - alpha).abs() < 0.01);
        assert_eq!(fade.alpha_at(t0 + Duration::from_secs(5), true), 1.);
        // With animations off the alpha is the target at once.
        assert_eq!(fade.alpha_at(mid, false), 1.);
    }

    #[test]
    fn boost_pause_is_the_older_fourseconds_tenth() {
        // The boost rest in seconds, as change_volume compares it.
        assert_eq!(BOOST_PAUSE.as_millis(), 400);
    }

    // Rune's wheel gives line deltas as notches and precise deltas in points (positive down);
    // these tests count notches, positive up.

    #[test]
    fn a_wheel_notch_is_one_volume_step() {
        let (pending, steps) = scroll_steps(0., 1.);
        assert_eq!(steps, 1);
        assert_eq!(pending, 0.);
    }

    #[test]
    fn one_line_notch_is_one_volume_step_and_points_add_up() {
        // A notched wheel turn up: Rune reports dy = -1 (one line up).
        assert_eq!(wheel_notches(false, -1.), 1.);
        assert_eq!(scroll_steps(0., wheel_notches(false, -1.)), (0., 1));
        // A trackpad: PIXELS_PER_NOTCH points up is one notch; halves add up.
        assert_eq!(wheel_notches(true, -PIXELS_PER_NOTCH), 1.);
        assert_eq!(wheel_notches(true, -PIXELS_PER_NOTCH / 2.), 0.5);
        assert_eq!(scroll_steps(0., wheel_notches(true, PIXELS_PER_NOTCH / 2.)), (-0.5, 0));
    }

    #[test]
    fn a_fast_flick_keeps_every_step() {
        let (pending, steps) = scroll_steps(0., 4.);
        assert_eq!(steps, 4);
        assert_eq!(pending, 0.);
    }

    #[test]
    fn small_deltas_add_up() {
        let (pending, steps) = scroll_steps(0., 0.5);
        assert_eq!((pending, steps), (0.5, 0));
        let (pending, steps) = scroll_steps(pending, 0.5);
        assert_eq!((pending, steps), (0., 1));
    }

    #[test]
    fn scrolling_down_is_negative() {
        let (pending, steps) = scroll_steps(0., -2.);
        assert_eq!(steps, -2);
        assert_eq!(pending, 0.);
    }

    #[test]
    fn a_huge_delta_is_capped() {
        let (pending, steps) = scroll_steps(0., 4_294_967_295.);
        assert_eq!(steps, MAX_STEPS_PER_SCROLL as i32);
        assert_eq!(pending, 0.);
        let (_, steps) = scroll_steps(0., -4_294_967_295.);
        assert_eq!(steps, -(MAX_STEPS_PER_SCROLL as i32));
    }

    #[test]
    fn scrolling_back_cancels() {
        let (pending, steps) = scroll_steps(0., -0.5);
        assert_eq!(steps, 0);
        let (_, steps) = scroll_steps(pending, 0.5);
        assert_eq!(steps, 0);
    }

    #[test]
    fn delays_read_as_steps() {
        assert_eq!(delay_text(0.), "0.0 s");
        assert_eq!(delay_text(0.3), "+0.3 s");
        assert_eq!(delay_text(-0.1), "-0.1 s");
        assert_eq!(DELAY_ZERO, 0.05);
    }

    #[test]
    fn a_click_on_the_seek_bar_names_that_time() {
        let duration = Duration::from_secs(100);
        assert_eq!(time_at(10., 200., duration, 10.), Duration::ZERO);
        assert_eq!(time_at(10., 200., duration, 110.), Duration::from_secs(50));
        assert_eq!(time_at(10., 200., duration, 210.), duration);
        // Dragged past either end: the first or last moment.
        assert_eq!(time_at(10., 200., duration, -50.), Duration::ZERO);
        assert_eq!(time_at(10., 200., duration, 999.), duration);
        assert_eq!(time_at(0., 0., duration, 10.), Duration::ZERO);
    }

    #[test]
    fn speeds_read_as_the_player_writes_them() {
        assert_eq!(speed_text(1.), crate::i18n::decimal("1") + "x");
        assert_eq!(speed_text(1.5), crate::i18n::decimal("1.5") + "x");
        assert_eq!(Adjustments::SPEEDS[2], 1.);
    }

    #[test]
    fn the_seek_and_volume_steps_are_the_ones_remote_control_uses() {
        assert_eq!(DEFAULT_SEEK_STEP, 10);
        assert_eq!(VOLUME_STEP, 5.);
    }
}
