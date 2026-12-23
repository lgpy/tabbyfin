//! The player page: the video, the bars over it, the seek bar, the settings and chapters menus,
//! the skip button, and the up-next and resume cards.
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
//! The page is not on the shell's page stack: playback opens it and closes it. Its
//! keys are `keys::Scope::Player`, routed by the shell; the shell's Back stops playback. The
//! menus are pointer-only (egui's popups take no keys), and every widget here is non-focusable
//! (`Sense::CLICK` without `FOCUSABLE`, like the dialogs): a Tab that gave egui the
//! focus would take every key from the player (`keys.rs`). So none of them draws a focus ring:
//! the player's widgets are clicked, not tabbed to, and Tab stays the app's. They do register
//! AccessKit info (`Response::widget_info`), so a screen reader — and the headless tests that
//! query by label — sees each button's name, a tab's or row's selected state, and a slider's
//! value, even though no keyboard focus ever lands on them.
//!
//! What happens at each kind of segment (`config::SkipActions`) is read when a session starts, and
//! the clock's "time left" when the page opens; the clock saves its choice when clicked. A segment
//! skipped by itself is announced by a notice with Undo.
//!
//! **While casting** the page is a remote for the TV rather than a video player
//! (`controller.rs`): there's no picture here, so it draws in the app's own theme, not over
//! `over_video`. The desktop shows the item's backdrop as a card in one column, with its title,
//! meta, seek bar, transport, the TV's volume and a chip for each track; a phone puts the
//! backdrop across the top and the controls on a sheet under it, with full-width rows for the
//! tracks. Both go through the same `Services` calls, which send them to the TV, and leave out
//! what the receiver has no control for (speed, the delays, subtitle size, fullscreen). Controls
//! stay up: there's no video to watch behind them. Back leaves the page while the cast goes on;
//! the shell's now-casting bar brings it back.

mod controller;
mod phone;
mod pip;
mod queue;
mod touch;

use std::time::Duration;

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Rect, RectAlign, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::{
    ICON_ARROW_BACK, ICON_ASPECT_RATIO, ICON_AUDIOTRACK, ICON_CAST, ICON_CAST_CONNECTED, ICON_CLOSED_CAPTION,
    ICON_FAST_FORWARD, ICON_FAST_REWIND, ICON_FORWARD_5, ICON_FORWARD_10, ICON_FORWARD_30, ICON_FULLSCREEN,
    ICON_FULLSCREEN_EXIT, ICON_PAUSE, ICON_PICTURE_IN_PICTURE_ALT, ICON_PLAY_ARROW, ICON_PLAYLIST_PLAY, ICON_REPLAY_5,
    ICON_REPLAY_10, ICON_REPLAY_30, ICON_RESTART_ALT, ICON_SEARCH, ICON_SETTINGS, ICON_SKIP_NEXT, ICON_SKIP_PREVIOUS,
    ICON_SYNC, ICON_UNDO, ICON_VIEW_LIST, ICON_VOLUME_OFF, ICON_VOLUME_UP,
};
use jellyfin::ImageRequest;
use jellyfin::models::{BaseItemDto, BaseItemKind, ImageType, MediaStreamType};

use crate::cast::Casting;
use crate::i18n::{self, tr};
use crate::info;
use crate::item_menu;
use crate::keys::Action;
use crate::markers::{self, Segment, SegmentKind};
use crate::motion;
use crate::playback::{
    Adjustments, Aspect, NowPlaying, PlayOptions, SLEEP_MINUTES, SleepTimer, SubtitleChoice, UiCommand, Version,
    step_volume,
};
use crate::services::{AppEvent, Services};
use crate::task;
use crate::theme::{self, over_video};
use crate::toasts::Toast;
use crate::tracks::{self, Choice, SUBTITLES_OFF};
use crate::trickplay::Trickplay;
use crate::views::PageCx;
use crate::views::subtitle_search::{Finished, SubtitleSearch};
use crate::views::subtitle_sync::{self, SubtitleSync};
use crate::widgets::badge;
use crate::widgets::button::Focus;
use crate::widgets::countdown_pill;
use crate::widgets::image;
use crate::widgets::label;
use crate::widgets::mascot;
use crate::widgets::media_row;
use crate::widgets::popup::{self, Entry, Opened, PopupMenu};
use crate::widgets::prompt;
use crate::widgets::round_button::{self, RoundButton};
use crate::widgets::segmented;
use crate::widgets::select;
use crate::widgets::stepper::{self, Step};
use crate::widgets::subtitles::Subtitles;
use crate::widgets::tabs;
use crate::widgets::text::{card_text, episode_label, landscape_image, timestamp};
use crate::widgets::video::Video;

/// Volume percent per key press, wheel notch or remote volume step.
pub const VOLUME_STEP: f64 = 5.;

/// How long, in seconds, the volume rests on 100% before a step up takes it into the boost: a
/// held key or a flick of the wheel stops there, and a fresh press after a pause goes on.
const BOOST_PAUSE: f64 = 0.4;

/// The slider's points either side of the 100% mark that all mean 100%, so a drag parks there
/// and has to be pulled on past it. More after the mark than before, since that's the way in.
const BOOST_BAND_BEFORE: f32 = 3.;
const BOOST_BAND_AFTER: f32 = 10.;
/// Trackpad points per wheel notch, for platforms that send pixel deltas (macOS): three lines of
/// 30. egui's line deltas are notches already (X11, Windows and Wayland report one per notch),
/// so only the pixel deltas are divided.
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
const GAP: f32 = theme::SPACE.md;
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
/// The prompt's distance from the window's right edge, and from its bottom: above the
/// controls whether or not they show, so toggling them doesn't move it.
const PROMPT_MARGIN: f32 = 24.;
const PROMPT_ABOVE_CONTROLS: f32 = 120.;
const UP_NEXT_W: f32 = 360.;
const UP_NEXT_PAD: f32 = 12.;
/// The desktop card's still: its height inside the padding, its corner radius, and the room
/// between the words or actions and its sides.
const UP_NEXT_STILL_H: f32 = 168.;
const UP_NEXT_STILL_RADIUS: u8 = 10;
const UP_NEXT_INSET: f32 = 14.;
/// The scrims over the still: down from its top behind the title, and up from its bottom behind
/// the actions.
const UP_NEXT_TOP_SCRIM: f32 = 86.;
const UP_NEXT_BOTTOM_SCRIM: f32 = 96.;
/// The phone card's still, and its corner radius.
const PHONE_STILL_W: f32 = 72.;
const PHONE_STILL_H: f32 = 41.;
const PHONE_STILL_RADIUS: u8 = 6;
/// The chapters menu's width, and how tall it scrolls.
const CHAPTERS_W: f32 = 340.;
/// The room round the chapters' rows inside their menu, as a `PopupMenu`'s, so a row's radius is
/// concentric with the menu's.
const CHAPTERS_PAD: f32 = 6.;
const CHAPTERS_MAX_H: f32 = 420.;
const SETTINGS_W: f32 = 340.;
/// A General tab row's height, a stepper's row's (the sleep timer's), so the tab's lines are
/// even.
const ROW_H: f32 = 36.;
/// How many rows of a settings tab's track list show before it scrolls.
const TRACK_ROWS: f32 = 5.;
/// The room between a select's list and its rows, a menu's.
const SELECT_FRAME: f32 = 6.;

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

/// The player, while a playback session shows.
pub struct PlayerPage {
    /// The playing session's video, with the session's number: a new session (the next episode,
    /// a reconnect, another version) brings a new video output. Kept between sessions, so the
    /// last frame stays up while the next one loads.
    video: Option<(u64, Video)>,
    /// The session the per-item state below belongs to.
    session: Option<u64>,
    /// The user is dragging the seek bar: the bar follows the pointer, not playback.
    scrub: Option<Duration>,
    /// The volume shown while the user drags the slider; playback's updates leave it alone then.
    adjusting_volume: bool,
    volume: f64,
    /// The most the volume reaches here (`Config::volume_max`): 100, or the boost when
    /// Settings allows it. Read with the other settings when a session starts.
    volume_max: f64,
    /// When a step up was last held on 100% ([`BOOST_PAUSE`]).
    held_at_full: Option<f64>,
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
    skipped_notice: task::Deadline,
    /// Seek-bar previews, once the session knows the server has tiles for this version.
    trickplay: Option<Trickplay>,
    controls_visible: bool,
    /// The controls' opacity: they fade in each time they show and out when their timer runs out,
    /// and a turn mid-fade carries on from where it is.
    controls_fade: motion::Fade,
    /// The prompt showing, and when it appeared: each kind slides in when it appears.
    prompt_in: Option<(PromptKind, f64)>,
    hide_controls: task::Deadline,
    /// A menu is open, which keeps the controls up.
    menu_open: bool,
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
    /// Whether playback was going when the phone's settings opened; closing resumes it.
    settings_resume: bool,
    /// The subtitle track the phone's subtitles button last turned off, which it turns back on.
    last_subtitle: Option<i32>,
    /// The queue panel's keyboard highlight.
    queue: queue::QueuePanel,
    /// The *Search for subtitles* dialog, while it's open.
    subtitle_search: Option<SubtitleSearch>,
    subtitle_sync: Option<(u64, SubtitleSync)>,
    /// The playback info overlay shows, and asks the player for its numbers once a second.
    info_shown: bool,
    info_poll: task::Deadline,
    /// The minutes the sleep timer last counted, which a step from "off" or the end of the item
    /// goes back to.
    sleep_minutes: u64,
    /// Picture-in-picture, which the player leaves when it closes.
    pip: crate::pip::Pip,
}

impl PlayerPage {
    pub fn new() -> Self {
        let config = crate::config::Config::load();
        let mut this = Self {
            video: None,
            session: None,
            scrub: None,
            adjusting_volume: false,
            volume: 0.,
            volume_max: config.volume_max(),
            held_at_full: None,
            scroll_pending: 0.,
            paused_before_click: false,
            auto_skipped: Vec::new(),
            auto_skipped_playthrough: None,
            skipped: None,
            skipped_notice: task::Deadline::default(),
            trickplay: None,
            controls_visible: false,
            controls_fade: motion::Fade::default(),
            prompt_in: None,
            hide_controls: task::Deadline::default(),
            menu_open: false,
            settings_tab: SettingsTab::General,
            show_remaining: config.show_remaining_time.unwrap_or(false),
            subtitles: Subtitles::new(
                config.subtitle_color.unwrap_or_default(),
                config.subtitle_style.unwrap_or_default(),
            ),
            touch: touch::Touch::default(),
            sheet: None,
            settings_resume: false,
            last_subtitle: None,
            queue: queue::QueuePanel::default(),
            subtitle_search: None,
            subtitle_sync: None,
            info_shown: false,
            info_poll: task::Deadline::default(),
            sleep_minutes: SLEEP_MINUTES[0],
            pip: crate::pip::Pip::default(),
        };
        this.show_controls();
        this
    }

    /// Sets whether the controls are up (for tests).
    #[cfg(test)]
    pub(crate) fn set_controls_visible_for_test(&mut self, visible: bool) {
        self.controls_visible = visible;
    }

    /// Draws the player into the whole window and handles its mouse and wheel input.
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut PageCx) {
        // Dark over the video in either theme.
        ui.style_mut().visuals = egui::Visuals::dark();
        ui.style_mut().visuals.override_text_color = Some(over_video::FOREGROUND);
        // Any mouse movement brings the controls (and the cursor) back. A touch screen has taps
        // for that, and a finger's movement is a gesture.
        let touch = touch::on(ui.ctx());
        if !touch && ui.input(|input| input.pointer.delta() != Vec2::ZERO) {
            self.show_controls();
        }
        self.subtitle_sync(cx);
        if cx.services.is_casting() {
            // The TV has the picture now.
            self.pip.leave();
            self.pip.offer(None);
            self.show_casting(ui, cx);
            return;
        }
        let seek_step = cx.services.playback.seek_step();
        let offer = cx.services.playback.now_playing().and_then(|state| {
            Some(crate::pip::Offer {
                aspect: crate::pip::window_aspect(&state.source, state.aspect)?,
                playing: !state.paused,
                seek_step,
                commands: state.commands(),
            })
        });
        self.pip.offer(offer);
        self.subtitle_search(cx);
        self.sync_video(cx);
        self.queue_keys(cx);
        self.queue_dialog(cx);
        if let Some((session, playthrough)) = cx
            .services
            .playback
            .now_playing()
            .map(|state| (state.session, state.playthrough))
        {
            self.follow_session(ui.ctx(), session, playthrough);
            self.auto_skip(cx);
            self.poll_info(cx);
            self.ensure_trickplay(cx);
            if let Some(trickplay) = &mut self.trickplay {
                trickplay.poll();
            }
        }
        let menus = Menus {
            chapters: egui::Popup::is_id_open(ui.ctx(), chapters_id()) || self.sheet == Some(phone::Sheet::Chapters),
            settings: egui::Popup::is_id_open(ui.ctx(), settings_id()) || self.sheet == Some(phone::Sheet::Settings),
        };
        let can_search = cx.services.session.user.can_manage_subtitles()
            && cx
                .services
                .playback
                .now_playing()
                .is_some_and(|state| item_menu::can_search_subtitles(&state.item));
        let skip = Skip::read(cx.services);
        let mut view = cx
            .services
            .playback
            .now_playing()
            .map(|state| View::read(state, menus, self.show_remaining, can_search, seek_step, skip));
        if let Some(menu) = view.as_mut().and_then(|view| view.settings.as_mut()) {
            self.fill_menu(menu, cx);
        }

        let now = ui.input(|input| input.time);
        self.controls_fade.turn(self.controls_visible, now);

        // On a touch screen the video runs edge to edge, under the system's bars and the display
        // cutout, while the controls keep to the safe area (`phone::safe_area`). Elsewhere both
        // are the page's rectangle.
        let rect = ui.max_rect();
        let pip = self.pip.active();
        if self.pip.just_left() {
            // The controls were the picture's; back in the full player they show again.
            self.show_controls();
        }
        let (window, safe) = if touch {
            let window = ui.ctx().viewport_rect();
            (window, phone::safe_area(window, ui.ctx().content_rect()))
        } else {
            (rect, rect)
        };
        let top = Rect::from_min_size(safe.min, vec2(safe.width(), TOP_BAR_H));
        let bottom = Rect::from_min_max(pos2(rect.left(), rect.bottom() - BOTTOM_BAR_H), rect.right_bottom());
        let (response, has_frame, import_failed) = self.draw_video(ui, window, pip);
        if import_failed {
            cx.services.fall_back_to_pixels();
        }
        if let Some(state) = cx.services.playback.now_playing()
            && !state.cues.cues.is_empty()
        {
            let scale = state.adjustments.subtitle_scale as f32;
            let position = state.adjustments.subtitle_position;
            self.subtitles
                .show(ui, safe, &state.cues, state.cues_changed, scale, position);
        }
        if pip {
            if view.as_ref().is_none_or(|view| view.loading) || !has_frame {
                loader(ui, window);
            }
            self.pip_overlay(ui, view.as_ref(), cx, window, response);
            return;
        }
        let Some(view) = view else {
            // Between sessions (a reconnect, or the next item still loading): the last frame
            // stays, with the loader over it and a bar to leave by.
            loader(ui, window);
            self.reconnecting_bar(ui, cx, top);
            self.sheet = None;
            self.settle(ui, false);
            return;
        };
        if view.loading || !has_frame {
            loader(ui, window);
        }
        let settings_open = self.sheet == Some(phone::Sheet::Settings);
        let mut bars = None;
        // They're drawn while they fade out too (their timer up, `controls_visible` false), and
        // once they're gone the window takes the click again, as it does today. The phone's
        // settings screen replaces the controls and the picture.
        let alpha = self.controls_fade.alpha(ui.ctx(), now, motion::FADE, motion::FADE_OUT);
        if alpha > 0. && !settings_open {
            motion::faded(ui, alpha, |ui| {
                if touch {
                    bars = Some(self.phone_controls(ui, &view, cx, window, safe));
                } else {
                    self.top_bar(ui, &view, cx, top);
                    self.controls(ui, &view, cx, bottom);
                    bars = Some([top, bottom]);
                }
            });
        }
        if !settings_open {
            self.touch_feedback(ui, safe, &view);
            self.prompt(ui, &view, cx, safe);
            self.info_panel(ui, cx, safe);
        }
        if touch {
            if settings_open {
                self.phone_settings(ui, &view, cx);
            } else {
                self.phone_sheet(ui, &view, cx);
            }
        }
        if !settings_open && let Some(response) = response {
            self.video_input(&response, ui, &view, cx, bars);
        }
        self.settle(ui, view.paused);
    }

    /// Whether the player draws the video itself, under the window: the page's backdrop is
    /// then clear (see `Video::draws_itself`).
    pub fn video_draws_itself(&self) -> bool {
        self.video.as_ref().is_some_and(|(_, video)| video.draws_itself())
    }

    /// The video widget for the playing session, made when the session changes.
    fn sync_video(&mut self, cx: &mut PageCx) {
        let Some(render_state) = cx.render_state else { return };
        let Some(state) = cx.services.playback.now_playing() else {
            return;
        };
        if self.video.as_ref().map(|(session, _)| *session) != Some(state.session) {
            self.video = Some((state.session, Video::new(cx.ctx, state.video.clone(), render_state)));
        }
    }

    /// Draws the video (or the last session's last frame) into `window`, reporting whether a
    /// frame shows and whether a GPU frame couldn't be imported.
    /// In a desktop picture-in-picture (`pip`) the video is dragged to move the window.
    fn draw_video(&mut self, ui: &mut egui::Ui, window: Rect, pip: bool) -> (Option<Response>, bool, bool) {
        let Some((_, video)) = &mut self.video else {
            return (None, false, false);
        };
        let mut area = ui.new_child(UiBuilder::new().max_rect(window));
        area.set_clip_rect(window);
        let sense = if pip {
            Sense::CLICK | Sense::DRAG
        } else {
            touch::sense(ui.ctx())
        };
        let response = video.show(&mut area, sense);
        (Some(response), video.has_frame(), video.import_failed())
    }

    /// The bar while no session is running (a reconnect, or the next item loading): Back stops
    /// playback, cancelling the reconnect, as Esc does.
    fn reconnecting_bar(&mut self, ui: &mut egui::Ui, cx: &mut PageCx, rect: Rect) {
        let painter = ui.painter();
        gradient(painter, rect, over_video::SCRIM, over_video::CLEAR);
        ui.interact(rect, Id::unique("player_top_bar"), Sense::CLICK);
        let inner = rect.shrink2(vec2(PADDING, 0.));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let back = tr!("player-back");
                if control(ICON_ARROW_BACK, CONTROL, &back).show(ui).clicked() {
                    self.exit(cx);
                }
                ui.label(tr!("player-starting"));
            },
        );
    }

    /// The session changed: what belongs to one session starts over, and the menus close. What
    /// belongs to the playthrough (the segments already skipped) does only for another one.
    fn follow_session(&mut self, ctx: &egui::Context, session: u64, playthrough: u64) {
        if self.session == Some(session) {
            return;
        }
        self.session = Some(session);
        self.scrub = None;
        self.trickplay = None;
        if self.auto_skipped_playthrough != Some(playthrough) {
            self.auto_skipped.clear();
            self.auto_skipped_playthrough = Some(playthrough);
        }
        self.skipped = None;
        self.skipped_notice.cancel();
        self.adjusting_volume = false;
        self.paused_before_click = false;
        self.settings_tab = SettingsTab::General;
        egui::Popup::close_id(ctx, settings_id());
        egui::Popup::close_id(ctx, chapters_id());
        egui::Popup::close_id(ctx, versions_id());
        self.sheet = None;
        self.settings_resume = false;
        self.menu_open = false;
        // The settings belong to the player, not to one item: read them again for a new
        // session.
        let config = crate::config::Config::load();
        self.show_remaining = config.show_remaining_time.unwrap_or(false);
        self.volume_max = config.volume_max();
        self.show_controls();
        // A new item's prompt slides in again.
        self.prompt_in = None;
    }

    /// Skips each segment of a kind set to Skip once, as it starts, and announces it. Not in a
    /// SyncPlay group, where every member would ask the group to seek.
    fn auto_skip(&mut self, cx: &mut PageCx) {
        if self.skipped.is_some() && self.skipped_notice.fire(cx.ctx) {
            self.skipped = None;
        }
        let segment = {
            let Some(state) = cx.services.playback.now_playing() else {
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
            cx.services.control(UiCommand::SeekTo(segment.end));
        }
    }

    /// While the info overlay shows, asks the player for its numbers once a second.
    fn poll_info(&mut self, cx: &mut PageCx) {
        if !self.info_shown {
            return;
        }
        if self.info_poll.fire(cx.ctx) || !self.info_poll.is_set() {
            if let Some(state) = cx.services.playback.now_playing() {
                state.send(UiCommand::PollInfo);
            }
            self.info_poll.set(INFO_EVERY);
        }
    }

    fn set_info(&mut self, shown: bool, ctx: &egui::Context) {
        self.info_shown = shown;
        self.info_poll.cancel();
        ctx.request_repaint();
    }

    /// What the settings menu shows of the sleep timer and the overlay.
    fn fill_menu(&self, menu: &mut SettingsMenu, cx: &PageCx) {
        menu.can_sync = !menu.subtitle_choices.is_empty() && subtitle_sync_allowed(cx.services);
        menu.info = self.info_shown;
        menu.sleep_offered = cx.services.sleep_timer_offered();
        let sleep = cx.services.playback.sleep();
        menu.sleep = self.sleep_choice(sleep);
        menu.sleep_text = match sleep {
            None => tr!("player-sleep-off"),
            Some(SleepTimer::EndOfItem(_)) => tr!("player-sleep-end"),
            Some(SleepTimer::In(_)) => {
                let left = cx.services.playback.sleep_left().unwrap_or_default();
                tr!("player-sleep-left", minutes = left.as_secs().div_ceil(60).max(1))
            }
        };
        if matches!(sleep, Some(SleepTimer::In(_))) {
            cx.ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    /// Where the sleep timer is among its choices.
    fn sleep_choice(&self, sleep: Option<&SleepTimer>) -> SleepChoice {
        match sleep {
            None => SleepChoice::Off,
            Some(SleepTimer::EndOfItem(_)) => SleepChoice::EndOfItem,
            Some(SleepTimer::In(_)) => SleepChoice::Minutes(self.sleep_minutes),
        }
    }

    fn set_sleep(&mut self, choice: SleepChoice, cx: &mut PageCx) {
        // Not in a SyncPlay group: a pause there is every member's.
        if !cx.services.sleep_timer_offered() {
            return;
        }
        let item = cx.services.playback.now_playing().map(|state| state.item.id.clone());
        let timer = match (choice, item) {
            (SleepChoice::Off, _) | (_, None) => None,
            (SleepChoice::Minutes(minutes), _) => {
                self.sleep_minutes = minutes;
                Some(SleepTimer::In(
                    std::time::Instant::now() + Duration::from_secs(minutes * 60),
                ))
            }
            (SleepChoice::EndOfItem, Some(item)) => Some(SleepTimer::EndOfItem(item)),
        };
        cx.services.playback.set_sleep(timer);
    }

    /// The playback info overlay: top left, under the top bar while the controls show. It lets
    /// clicks through to the video.
    fn info_panel(&mut self, ui: &mut egui::Ui, cx: &mut PageCx, safe: Rect) {
        if !self.info_shown {
            return;
        }
        let path = self.video.as_ref().and_then(|(_, video)| video.output_path());
        let Some(rows) = cx.services.playback.now_playing().map(|state| info::rows(state, path)) else {
            return;
        };
        let top = if self.controls_visible { TOP_BAR_H } else { 0. } + PADDING;
        egui::Area::new(Id::unique("player_info"))
            .anchor(Align2::LEFT_TOP, vec2(safe.left() + PADDING, safe.top() + top))
            .order(egui::Order::Middle)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                ui.style_mut().visuals = egui::Visuals::dark();
                ui.style_mut().visuals.override_text_color = Some(over_video::FOREGROUND);
                popup::over_video_frame(12).show(ui, |ui| {
                    // It takes no pointer, so it can't scroll: on a screen too short for one
                    // column of rows (a phone on its side) they go side by side instead.
                    let font = theme::text::font(ui, "sm");
                    // A grid's rows are at least as tall as a control.
                    let row_height = ui
                        .fonts_mut(|fonts| fonts.row_height(&font))
                        .max(ui.spacing().interact_size.y)
                        + 2.;
                    let room = (safe.bottom() - safe.top() - top - PADDING - 60.).max(row_height);
                    let columns = ((rows.len() as f32 * row_height / room).ceil() as usize).clamp(1, 3);
                    let per_column = rows.len().div_ceil(columns);
                    ui.set_max_width(INFO_W * columns as f32);
                    ui.label(label::overline(ui, &tr!("player-info-title")).color(over_video::MUTED_FOREGROUND));
                    ui.add_space(4.);
                    egui::Grid::new("player_info_rows")
                        .num_columns(2 * columns)
                        .spacing(vec2(16., 2.))
                        .show(ui, |ui| {
                            for line in 0..per_column {
                                for column in 0..columns {
                                    let Some(row) = rows.get(line + column * per_column) else {
                                        continue;
                                    };
                                    ui.label(
                                        RichText::new(&row.label)
                                            .font(font.clone())
                                            .color(over_video::MUTED_FOREGROUND),
                                    );
                                    ui.label(
                                        RichText::new(&row.value)
                                            .font(font.clone())
                                            .color(over_video::FOREGROUND),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
            });
    }

    /// Undo on the skip notice: back to where the segment started, which isn't skipped again.
    fn undo_skip(&mut self, cx: &mut PageCx) {
        if let Some((_, start)) = self.skipped.take() {
            self.skipped_notice.cancel();
            cx.services.control(UiCommand::SeekTo(start));
        }
    }

    /// The preview thumbnails, once the session knows the playing version's tiles. The
    /// narrowest set is used: they're shown small.
    fn ensure_trickplay(&mut self, cx: &mut PageCx) {
        if self.trickplay.is_some() {
            return;
        }
        let Some(state) = cx.services.playback.now_playing() else {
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
        let client = cx.services.playback.client().clone();
        let (item_id, source_id) = (state.item.id.clone(), state.source.id.clone());
        self.trickplay = Some(Trickplay::new(client, item_id, source_id, info, cx.ctx));
    }

    /// Shows the controls, and hides them again after a few seconds without the mouse moving,
    /// unless paused or a menu is open.
    fn show_controls(&mut self) {
        self.controls_visible = true;
        self.hide_controls.set(HIDE_CONTROLS_AFTER);
    }

    /// Hides the controls once their timer is up, keeps egui from drawing the cursor then, and
    /// follows the menus opening and closing (which keep the controls up).
    fn settle(&mut self, ui: &egui::Ui, paused: bool) {
        let ctx = ui.ctx();
        let open = egui::Popup::is_id_open(ctx, settings_id())
            || egui::Popup::is_id_open(ctx, chapters_id())
            || egui::Popup::is_id_open(ctx, versions_id())
            || egui::Popup::is_id_open(ctx, queue_id())
            || self.sheet.is_some();
        if open != self.menu_open {
            self.menu_open = open;
            self.show_controls();
        }
        // A scrub whose release never reached the bar (the window lost the pointer) mustn't
        // leave the bar at the pointer's last time for ever.
        if self.scrub.is_some() && !ui.input(|input| input.pointer.any_down()) {
            self.scrub = None;
        }
        if self.hide_controls.fire(ctx) {
            if self.scrub.is_some() || self.adjusting_volume {
                // Hiding the controls would drop the drag under the user's hand.
                self.hide_controls.set(HIDE_CONTROLS_AFTER);
            } else if !paused && !self.menu_open {
                self.controls_visible = false;
            }
        }
        if !self.controls_visible {
            ctx.set_cursor_icon(CursorIcon::None);
        }
    }

    /// A click on the video toggles pause; a double click toggles fullscreen and puts pause
    /// back. The wheel changes the volume, except over the bars: `bars` is `None` while they're
    /// hidden, so the whole window is the video then.
    fn video_input(&mut self, response: &Response, ui: &Ui, view: &View, cx: &mut PageCx, bars: Option<[Rect; 2]>) {
        if touch::on(ui.ctx()) {
            self.touch_input(response, ui, view, cx, bars);
            return;
        }
        let over_bar = ui
            .input(|input| input.pointer.interact_pos())
            .is_some_and(|pos| bars.is_some_and(|bars| bars.iter().any(|bar| bar.contains(pos))));
        if !over_bar && response.double_clicked() {
            // The first click already toggled pause: the second restores it. Not a second
            // toggle: in a SyncPlay group the first pause hasn't come back from the server
            // yet, so both toggles would ask the group to pause.
            cx.services.control(UiCommand::SetPause(self.paused_before_click));
            toggle_fullscreen(cx.ctx);
            self.show_controls();
        } else if !over_bar && response.triple_clicked() {
            // A third click does nothing.
        } else if !over_bar && response.clicked() {
            self.paused_before_click = view.paused;
            cx.services.control(UiCommand::TogglePause);
            self.show_controls();
        }
        self.scroll_volume(ui, over_bar, cx);
    }

    /// A wheel notch over the video changes the volume by one step; trackpad deltas add up
    /// until they make a whole notch. A menu over the video or the bars keep the wheel.
    fn scroll_volume(&mut self, ui: &Ui, over_bar: bool, cx: &mut PageCx) {
        if over_bar {
            return;
        }
        let over_area = ui.input(|input| input.pointer.hover_pos()).is_some_and(|pos| {
            ui.ctx()
                .layer_id_at(pos)
                .is_some_and(|layer| layer != egui::LayerId::background())
        });
        if over_area {
            return;
        }
        let notches: f32 = ui.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::MouseWheel { unit, delta, .. } => Some(wheel_notches(*unit, delta.y)),
                    _ => None,
                })
                .sum()
        });
        if notches == 0. {
            return;
        }
        let (pending, steps) = scroll_steps(self.scroll_pending, notches);
        self.scroll_pending = pending;
        if steps != 0 {
            self.change_volume(f64::from(steps) * VOLUME_STEP, cx);
        }
    }

    /// A step from a key or the wheel. A step up stops on 100% before the boost, and it takes a
    /// pause there ([`BOOST_PAUSE`]) before the next one goes past, so a held key parks on 100%.
    fn change_volume(&mut self, delta: f64, cx: &mut PageCx) {
        let (volume, max) = match cx.services.cast.casting() {
            Some(casting) => (Some(casting.volume), 100.),
            None => (
                cx.services.playback.now_playing().map(|state| state.volume),
                self.volume_max,
            ),
        };
        let Some(volume) = volume else {
            return;
        };
        let now = cx.ctx.input(|input| input.time);
        let mut to = step_volume(volume, delta, max);
        if delta > 0. && volume <= 100. && to >= 100. && max > 100. {
            let resting = self.held_at_full.is_none_or(|held| now - held >= BOOST_PAUSE);
            if volume < 100. || !resting {
                to = 100.;
                self.held_at_full = Some(now);
            } else {
                self.held_at_full = None;
            }
        }
        cx.services.control(UiCommand::SetVolume(to));
        self.show_controls();
    }

    /// Opens the phone's full-screen settings on `tab`, pausing playback for as long as they
    /// stay open (see [`Self::close_settings`]).
    fn open_settings(&mut self, tab: Option<SettingsTab>, cx: &mut PageCx) {
        self.forget_tap();
        if let Some(tab) = tab {
            self.settings_tab = tab;
        }
        if self.sheet != Some(phone::Sheet::Settings) {
            self.sheet = Some(phone::Sheet::Settings);
            let playing = cx.services.playback.now_playing().is_some_and(|state| !state.paused);
            self.settings_resume = playing;
            if playing {
                cx.services.control(UiCommand::SetPause(true));
            }
        }
        self.show_controls();
    }

    /// Closes the phone's settings, resuming playback when opening them paused it.
    fn close_settings(&mut self, cx: &mut PageCx) {
        if self.sheet == Some(phone::Sheet::Settings) {
            self.sheet = None;
            if std::mem::take(&mut self.settings_resume) {
                cx.services.control(UiCommand::SetPause(false));
            }
            self.show_controls();
        }
    }

    /// Esc (or Back): leave picture-in-picture or fullscreen first, then dismiss the up-next
    /// card, then stop playback (which closes the player).
    fn exit(&mut self, cx: &mut PageCx) {
        if self.pip.active() {
            self.pip.leave();
        } else if fullscreen(cx.ctx) {
            cx.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        } else if cx.services.is_casting() {
            // The cast goes on; the now-casting bar brings the player back.
            cx.services.events.push(AppEvent::LeavePlayer);
        } else if cx
            .services
            .playback
            .now_playing()
            .is_some_and(|state| state.show_up_next())
        {
            if let Some(state) = cx.services.playback.now_playing_mut() {
                state.next_cancelled = true;
            }
        } else {
            cx.services.control(UiCommand::Stop);
        }
        cx.ctx.request_repaint();
    }

    /// Applies a change to the adjustments, as the settings menu and the speed and delay keys
    /// do; the playback manager clamps it and tells the session.
    fn adjust(&mut self, cx: &mut PageCx, change: impl FnOnce(&mut Adjustments)) {
        let Some(mut adjustments) = cx.services.playback.now_playing().map(|state| state.adjustments) else {
            return;
        };
        change(&mut adjustments);
        cx.services.adjust(adjustments);
        self.show_controls();
    }

    /// Switches the clock between the time played and the time left, and remembers the choice.
    /// The page follows the file: a save that fails leaves the clock as it was, so the two don't
    /// disagree until the next launch.
    fn toggle_remaining(&mut self) {
        let show_remaining = !self.show_remaining;
        match crate::config::Config::update(|config| config.show_remaining_time = Some(show_remaining)) {
            Ok(_) => self.show_remaining = show_remaining,
            Err(err) => tracing::warn!("failed to save config: {err:#}"),
        }
    }

    /// The player's keys (`keys::Scope::Player`), acting on the running session. Returns whether
    /// the key was used.
    pub fn on_key(&mut self, action: Action, cx: &mut PageCx) -> bool {
        if self.pip.active()
            && matches!(
                action,
                Action::ExitPlayer | Action::ToggleFullscreen | Action::TogglePip
            )
        {
            self.pip.leave();
            self.show_controls();
            return true;
        }
        if let Some(keys) = cx.services.cast.casting().map(Keys::read_cast) {
            return self.casting_key(action, keys, cx);
        }
        if self.sheet == Some(phone::Sheet::Settings) {
            if action == Action::ExitPlayer {
                self.close_settings(cx);
            }
            return true;
        }
        let Some(state) = cx.services.playback.now_playing().map(Keys::read) else {
            // Between sessions or waiting to reconnect: Esc still leaves fullscreen, then stops
            // (cancelling a reconnect).
            return match action {
                Action::ExitPlayer if fullscreen(cx.ctx) => {
                    cx.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    true
                }
                Action::ExitPlayer => {
                    cx.services.control(UiCommand::Stop);
                    true
                }
                Action::ToggleFullscreen => {
                    toggle_fullscreen(cx.ctx);
                    true
                }
                _ => false,
            };
        };
        match action {
            Action::TogglePause => {
                cx.services.control(UiCommand::TogglePause);
                self.show_controls();
            }
            Action::SeekForward => {
                cx.services
                    .engine
                    .control(UiCommand::SeekBy(cx.services.engine.playback.seek_step()));
                self.show_controls();
            }
            Action::SeekBackward => {
                cx.services
                    .engine
                    .control(UiCommand::SeekBy(-cx.services.engine.playback.seek_step()));
                self.show_controls();
            }
            Action::VolumeUp => self.change_volume(VOLUME_STEP, cx),
            Action::VolumeDown => self.change_volume(-VOLUME_STEP, cx),
            Action::ToggleMute => {
                cx.services.control(UiCommand::ToggleMute);
                self.show_controls();
            }
            // Shift+N: the next episode, collection movie or queued item.
            Action::NextEpisode => cx.services.play_next(),
            // Shift+P: the previous episode or collection movie.
            Action::PreviousEpisode => cx.services.play_previous(),
            Action::NextChapter => {
                if let Some(start) = state.next_chapter {
                    cx.services.control(UiCommand::SeekTo(start));
                }
                self.show_controls();
            }
            Action::PrevChapter => {
                if let Some(start) = state.prev_chapter {
                    cx.services.control(UiCommand::SeekTo(start));
                }
                self.show_controls();
            }
            // Enter or S: skip the intro (or recap, preview…), or play the next episode from
            // the up-next card, or start over from the resume prompt.
            Action::Skip => {
                if let Some(segment) = state.skippable {
                    cx.services.control(UiCommand::SeekTo(segment.end));
                } else if state.show_up_next {
                    cx.services.play_next();
                } else if state.resume.is_some() {
                    cx.services.start_over();
                }
            }
            Action::ToggleFullscreen => toggle_fullscreen(cx.ctx),
            Action::TogglePip => self.enter_pip(cx),
            Action::ToggleInfo => self.set_info(!self.info_shown, cx.ctx),
            Action::ExitPlayer => self.exit(cx),
            // Q: the queue panel, for the solo player (a group's queue is in its own panel).
            Action::ToggleQueue if cx.services.in_group() => return false,
            Action::ToggleQueue => self.toggle_queue(cx, true),
            Action::SpeedUp | Action::SpeedDown => {
                self.adjust(cx, |a| a.speed = a.step_speed(action == Action::SpeedUp));
            }
            Action::SubtitleDelayUp => {
                self.adjust(cx, |a| a.subtitle_delay += Adjustments::DELAY_STEP);
            }
            Action::SubtitleDelayDown => {
                self.adjust(cx, |a| a.subtitle_delay -= Adjustments::DELAY_STEP);
            }
            Action::FrameForward | Action::FrameBack => {
                cx.services.frame_step(action == Action::FrameForward);
                self.show_controls();
            }
            Action::CycleAbLoop => {
                cx.services.cycle_ab_loop();
                self.show_controls();
            }
            Action::CycleAspect => {
                cx.services.set_aspect(state.aspect.next());
                self.show_controls();
            }
            _ => return false,
        }
        true
    }

    /// The player's keys while casting: the ones the receiver has controls for.
    fn casting_key(&mut self, action: Action, keys: Keys, cx: &mut PageCx) -> bool {
        match action {
            Action::TogglePause => cx.services.control(UiCommand::TogglePause),
            Action::SeekForward => cx
                .services
                .engine
                .control(UiCommand::SeekBy(cx.services.engine.playback.seek_step())),
            Action::SeekBackward => cx
                .services
                .engine
                .control(UiCommand::SeekBy(-cx.services.engine.playback.seek_step())),
            Action::VolumeUp => self.change_volume(VOLUME_STEP, cx),
            Action::VolumeDown => self.change_volume(-VOLUME_STEP, cx),
            Action::ToggleMute => cx.services.control(UiCommand::ToggleMute),
            Action::NextEpisode => cx.services.play_next(),
            Action::PreviousEpisode => cx.services.play_previous(),
            Action::NextChapter | Action::PrevChapter => {
                let start = if action == Action::NextChapter {
                    keys.next_chapter
                } else {
                    keys.prev_chapter
                };
                if let Some(start) = start {
                    cx.services.control(UiCommand::SeekTo(start));
                }
            }
            Action::ExitPlayer => self.exit(cx),
            _ => return false,
        }
        self.show_controls();
        true
    }

    /// The bar at the top: Back, the title, and whether a group or the transcoder is in charge.
    fn top_bar(&mut self, ui: &mut egui::Ui, view: &View, cx: &mut PageCx, rect: Rect) {
        let painter = ui.painter();
        gradient(painter, rect, over_video::SCRIM, over_video::CLEAR);
        // The bar takes clicks meant for the video below it, while its buttons, drawn after
        // it, still get theirs.
        ui.interact(rect, Id::unique("player_top_bar"), Sense::CLICK);
        let badges = view.badges();
        let mut badge_w: f32 = badges.iter().map(|text| badge::label_width(ui, text) + GAP).sum();
        if view.cast.is_some() {
            badge_w += CONTROL + GAP;
        }
        let inner = rect.shrink2(vec2(PADDING, 0.));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let back = tr!("player-back");
                if control(ICON_ARROW_BACK, CONTROL, &back).show(ui).clicked() {
                    self.exit(cx);
                }
                let title_w = (ui.available_width() - badge_w).max(0.);
                ui.allocate_ui_with_layout(vec2(title_w, TOP_BAR_H), Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    let title = RichText::new(&view.title)
                        .font(theme::text::font(ui, "lg"))
                        .color(over_video::FOREGROUND);
                    ui.add(egui::Label::new(title).truncate().selectable(false));
                    if let Some(aside) = &view.title_aside {
                        let aside = RichText::new(aside)
                            .font(theme::text::font(ui, "sm"))
                            .color(over_video::MUTED_FOREGROUND);
                        ui.add(egui::Label::new(aside).truncate().selectable(false));
                    }
                });
                for name in &badges {
                    label_badge(ui, name);
                }
                if let Some(cast) = &view.cast {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let tip = tr!("player-cast-to-device", device = cast.device.as_str());
                        // Lit: `brand` on its circle, as a toggle that's on.
                        if control(ICON_CAST_CONNECTED, CONTROL, &tip).on(true).show(ui).clicked() {
                            // Back to the pages, where the cast panel is.
                            self.exit(cx);
                        }
                    });
                } else if cx.services.cast.has_devices() && !cx.services.in_group() {
                    // Playing here with a TV around: the same place, unlit, hands what plays over.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let tip = tr!("player-cast");
                        let button = control(ICON_CAST, CONTROL, &tip).show(ui);
                        if button.clicked() {
                            PopupMenu::toggle(ui.ctx(), cast_menu_id(), Opened::Pointer);
                        }
                        self.cast_menu(&button, cx);
                    });
                }
            },
        );
    }

    /// The bar at the bottom: the seek bar (with the hover preview) and the controls.
    fn controls(&mut self, ui: &mut egui::Ui, view: &View, cx: &mut PageCx, rect: Rect) {
        let painter = ui.painter();
        gradient(painter, rect, over_video::CLEAR, over_video::SCRIM_STRONG);
        ui.interact(rect, Id::unique("player_controls"), Sense::CLICK);
        let inner = rect.shrink2(vec2(PADDING, 0.));
        let seek = Rect::from_min_size(pos2(inner.left(), rect.top() + 32.), vec2(inner.width(), SEEK_H));
        self.seek_bar(ui, view, cx, seek);
        let row = Rect::from_min_size(
            pos2(inner.left(), seek.bottom() + 8.),
            vec2(inner.width(), PLAY_CONTROL),
        );

        ui.scope_builder(
            UiBuilder::new()
                .max_rect(row)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let tip = if view.paused {
                    tr!("player-play")
                } else {
                    tr!("player-pause")
                };
                let icon = if view.paused { ICON_PLAY_ARROW } else { ICON_PAUSE };
                if control(icon, PLAY_CONTROL, &tip).show(ui).clicked() {
                    cx.services.control(UiCommand::TogglePause);
                    self.show_controls();
                }
                let seconds = view.seek_step;
                let back = tr!("player-back-seconds", seconds = seconds);
                if control(ICON_FAST_REWIND, CONTROL, &back).show(ui).clicked() {
                    cx.services
                        .engine
                        .control(UiCommand::SeekBy(-cx.services.engine.playback.seek_step()));
                    self.show_controls();
                }
                let forward = tr!("player-forward-seconds", seconds = seconds);
                if control(ICON_FAST_FORWARD, CONTROL, &forward).show(ui).clicked() {
                    cx.services
                        .engine
                        .control(UiCommand::SeekBy(cx.services.engine.playback.seek_step()));
                    self.show_controls();
                }
                let muted = view.muted || view.volume == 0.;
                let icon = if muted { ICON_VOLUME_OFF } else { ICON_VOLUME_UP };
                let tip = if muted {
                    tr!("player-unmute")
                } else {
                    tr!("player-mute")
                };
                if control(icon, CONTROL, &tip).show(ui).clicked() {
                    cx.services.control(UiCommand::ToggleMute);
                    self.show_controls();
                }
                self.volume_slider(ui, view, cx);
                // The clock's own 8 points, on top of the bar's gap.
                ui.add_space(8.);
                let clock = ui.add(
                    egui::Label::new(RichText::new(&view.time).font(theme::text::font(ui, "sm")))
                        .sense(Sense::CLICK)
                        .selectable(false),
                );
                if clock.clicked() {
                    self.toggle_remaining();
                }
                if (view.speed - 1.).abs() > 1e-6 {
                    label_badge(ui, &speed_text(view.speed));
                }
                if view.aspect != Aspect::Fit {
                    label_badge(ui, &aspect_text(view.aspect));
                }
            },
        );

        let mut chapters_button = None;
        let mut queue_button = None;
        let mut settings_button = None;
        let mut versions_button = None;
        let mut pressed = None;
        let mut reopen = false;
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(row)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let casting = view.cast.is_some();
                if !casting {
                    let tip = tr!("player-aspect");
                    if control(ICON_ASPECT_RATIO, CONTROL, &tip)
                        .on(view.aspect != Aspect::Fit)
                        .show(ui)
                        .clicked()
                    {
                        cx.services.set_aspect(view.aspect.next());
                        self.show_controls();
                    }
                    let fullscreen = fullscreen(ui.ctx());
                    let icon = if fullscreen {
                        ICON_FULLSCREEN_EXIT
                    } else {
                        ICON_FULLSCREEN
                    };
                    let tip = if fullscreen {
                        tr!("player-exit-fullscreen")
                    } else {
                        tr!("player-fullscreen")
                    };
                    if control(icon, CONTROL, &tip).show(ui).clicked() {
                        toggle_fullscreen(ui.ctx());
                    }
                    let tip = tr!("player-pip");
                    if view.picture.is_some() && control(ICON_PICTURE_IN_PICTURE_ALT, CONTROL, &tip).show(ui).clicked()
                    {
                        self.enter_pip(cx);
                    }
                }
                let open = egui::Popup::is_id_open(ui.ctx(), settings_id());
                let lit = open.then(|| view.lit_button(self.settings_tab));
                let is_lit = |button| lit == Some(button);
                if !casting {
                    let tip = tr!("player-settings");
                    let settings = menu_button(ui, ICON_SETTINGS, &tip, is_lit(SettingsTab::General));
                    if settings.clicked() {
                        pressed = Some(SettingsTab::General);
                    }
                    settings_button = Some(settings);
                }
                let subtitles = SettingsTab::Subtitles;
                if view.subtitles_button || view.can_search_subtitles {
                    let tip = tr!("player-subtitles");
                    let button = menu_button(ui, ICON_CLOSED_CAPTION, &tip, is_lit(subtitles));
                    if button.clicked() {
                        pressed = Some(subtitles);
                    }
                    // While casting the menu hangs from the rightmost of the track buttons.
                    if casting && settings_button.is_none() {
                        settings_button = Some(button);
                    }
                }
                let audio = SettingsTab::Audio;
                if view.audio_button {
                    let tip = tr!("player-audio");
                    let button = menu_button(ui, ICON_AUDIOTRACK, &tip, is_lit(audio));
                    if button.clicked() {
                        pressed = Some(audio);
                    }
                    if casting && settings_button.is_none() {
                        settings_button = Some(button);
                    }
                }
                if let Some(button) = pressed {
                    reopen = press_settings(ui.ctx(), &mut self.settings_tab, button, is_lit(button));
                }
                if view.chapter_count >= 2 {
                    let open = egui::Popup::is_id_open(ui.ctx(), chapters_id());
                    let tip = tr!("player-chapters");
                    let chapters = menu_button(ui, ICON_VIEW_LIST, &tip, open);
                    if chapters.clicked() {
                        toggle_menu(ui.ctx(), chapters_id());
                    }
                    chapters_button = Some(chapters);
                }
                let open = egui::Popup::is_id_open(ui.ctx(), queue_id());
                // A queue of only the playing item has nothing to show; the next episode is
                // autoplay's, with the skip button and the up-next card. An open panel keeps its
                // button while the last entry is removed from it.
                let queued = open || cx.services.playback.queued().len() > 0;
                if !casting && !view.group && queued {
                    let tip = tr!("player-queue");
                    let queue = menu_button(ui, ICON_PLAYLIST_PLAY, &tip, open);
                    if queue.clicked() {
                        self.toggle_queue(cx, false);
                    }
                    queue_button = Some(queue);
                }
                if let Some(name) = view.version_picker() {
                    let picker = version_picker(ui, &name);
                    if picker.clicked() {
                        PopupMenu::toggle(ui.ctx(), versions_id(), Opened::Pointer);
                    }
                    versions_button = Some(picker);
                }
                if let Some(tip) = &view.next_tip
                    && control(ICON_SKIP_NEXT, CONTROL, tip).show(ui).clicked()
                {
                    cx.services.play_next();
                }
                if let Some(tip) = &view.previous_tip
                    && control(ICON_SKIP_PREVIOUS, CONTROL, tip).show(ui).clicked()
                {
                    cx.services.play_previous();
                }
            },
        );

        if let Some(response) = &chapters_button {
            self.chapters_menu(response, view, cx);
        }
        if let Some(response) = &queue_button {
            self.queue_menu(response, cx);
        }
        if let Some(response) = &settings_button {
            self.settings_menu(response, view, cx);
        }
        if let Some(response) = &versions_button {
            self.versions_menu(response, view, cx);
        }
        // After the menus: a click on another settings button is a click outside the open menu,
        // which closes it just above.
        if reopen {
            egui::Popup::open_id(ui.ctx(), settings_id());
            ui.ctx().request_repaint();
        }
    }

    /// The seek bar: chapter marks, the hover time and thumbnail, and dragging to seek. The bar
    /// follows the pointer while it's dragged, not playback, and seeks when it's released.
    fn seek_bar(&mut self, ui: &mut egui::Ui, view: &View, cx: &mut PageCx, rect: Rect) {
        let Some(duration) = view.duration.filter(|duration| !duration.is_zero()) else {
            return;
        };
        let response = ui.allocate_rect(rect, Sense::CLICK | Sense::DRAG);
        let shown = self.scrub.unwrap_or(view.position);
        // A slider to AccessKit, in seconds; the player's keys and the pointer are how it moves.
        let name = tr!("player-seek");
        response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), shown.as_secs_f64(), &name));
        let fraction = (shown.as_secs_f64() / duration.as_secs_f64()).clamp(0., 1.) as f32;
        let track = Rect::from_center_size(rect.center(), vec2(rect.width(), TRACK_H));
        let painter = ui.painter();
        painter.rect_filled(track, CornerRadius::same(TRACK_H as u8 / 2), over_video::SEEK_TRACK);
        let filled = Rect::from_min_max(track.min, pos2(track.left() + track.width() * fraction, track.bottom()));
        painter.rect_filled(filled, CornerRadius::same(TRACK_H as u8 / 2), over_video::BRAND);
        // The A–B loop: the stretch between its points lit, and a tick at each.
        if let Some((a, b)) = view.ab_loop {
            let x = |fraction: f32| track.left() + track.width() * fraction;
            if let Some(b) = b {
                let span = Rect::from_min_max(pos2(x(a), track.top()), pos2(x(b), track.bottom()));
                painter.rect_filled(span, 0., over_video::FOREGROUND.gamma_multiply(0.45));
            }
            for fraction in std::iter::once(a).chain(b) {
                let half = CHAPTER_MARK_H;
                painter.line_segment(
                    [
                        pos2(x(fraction), track.center().y - half),
                        pos2(x(fraction), track.center().y + half),
                    ],
                    Stroke::new(3., over_video::FOREGROUND),
                );
            }
        }
        for mark in &view.chapter_marks {
            let x = track.left() + track.width() * mark;
            let half = CHAPTER_MARK_H / 2.;
            painter.line_segment(
                [pos2(x, track.center().y - half), pos2(x, track.center().y + half)],
                Stroke::new(2., over_video::MARK),
            );
        }
        // A white dot on the lilac fill, which stands out on bright pictures as well as dark ones.
        painter.circle_filled(pos2(filled.right(), track.center().y), THUMB_R, over_video::FOREGROUND);

        // Dragging: the bar follows the pointer. The seek goes out when the button comes up, so
        // playback doesn't fight the bar.
        if let Some(pos) = response.interact_pointer_pos()
            && (response.is_pointer_button_down_on() || response.clicked())
        {
            self.scrub = Some(time_at(rect, duration, pos.x));
        }
        if response.clicked() || response.drag_stopped() {
            if let Some(time) = self.scrub.take() {
                cx.services.control(UiCommand::SeekTo(time));
            }
            self.show_controls();
        }

        let hover = response.hover_pos();
        let Some(pos) = hover else { return };
        let offset = (pos.x - rect.left()).clamp(0., rect.width());
        let time = time_at(rect, duration, rect.left() + offset);
        let preview = self.trickplay.as_mut().and_then(|trickplay| {
            let aspect = trickplay.aspect_ratio();
            trickplay.thumbnail(time).map(|texture| (texture, aspect))
        });
        // Centred on the mouse, but kept over the bar.
        let half = if preview.is_some() { PREVIEW_W / 2. } else { 24. };
        let max = (rect.width() - half).max(half);
        let center_x = rect.left() + offset.clamp(half, max);
        let painter = ui.painter();
        // The time sits just over the track, and the thumbnail above the time.
        let galley = painter.layout_no_wrap(timestamp(time), theme::text::font(ui, "xs"), over_video::FOREGROUND);
        let time_h = galley.size().y;
        let label = Rect::from_min_size(
            pos2(center_x - galley.size().x / 2. - 4., rect.top() + 6. - time_h),
            galley.size() + vec2(8., 0.),
        );
        if let Some((texture, aspect)) = preview {
            let height = PREVIEW_W / aspect;
            let image = Rect::from_min_size(
                pos2(center_x - PREVIEW_W / 2., label.top() - 4. - height),
                vec2(PREVIEW_W, height),
            );
            painter.image(
                texture.id(),
                image,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            painter.rect_stroke(
                image,
                CornerRadius::same(4),
                Stroke::new(1., over_video::MARK),
                StrokeKind::Outside,
            );
        }
        painter.rect_filled(label, CornerRadius::same(4), over_video::SURFACE);
        painter.galley(label.center() - galley.size() / 2., galley, over_video::FOREGROUND);
    }

    /// The volume slider: a drag bar from 0 to the most the volume reaches (150% on the
    /// desktop's mpv, with a mark at 100%; a cast's TV stops at 100). egui's `Slider` is
    /// focusable, which would let Tab take the player's keys from it.
    fn volume_slider(&mut self, ui: &mut egui::Ui, view: &View, cx: &mut PageCx) {
        let (rect, response) = ui.allocate_exact_size(vec2(VOLUME_W, VOLUME_H), Sense::CLICK | Sense::DRAG);
        let volume = if self.adjusting_volume {
            self.volume
        } else {
            view.volume
        };
        // A slider to AccessKit, in percent.
        let name = tr!("player-volume");
        response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), volume, &name));
        let max = if cx.services.cast.casting().is_some() {
            100.
        } else {
            self.volume_max
        };
        let fraction = (volume / max).clamp(0., 1.) as f32;
        let track = Rect::from_center_size(rect.center(), vec2(rect.width(), TRACK_H));
        let painter = ui.painter();
        let radius = CornerRadius::same(TRACK_H as u8 / 2);
        painter.rect_filled(track, radius, over_video::SEEK_TRACK);
        let x_at = |fraction: f32| track.left() + track.width() * fraction;
        let filled = Rect::from_min_max(track.min, pos2(x_at(fraction), track.bottom()));
        // Where 100% is, when the slider goes past it. The fill past it is amber, a warning that
        // the sound is boosted and may distort; the lilac up to the mark is square where they meet.
        let full = (max > 100.).then(|| x_at((100. / max) as f32));
        match full {
            Some(x) if filled.right() > x => {
                let lilac = Rect::from_min_max(track.min, pos2(x, track.bottom()));
                let amber = Rect::from_min_max(pos2(x, track.top()), filled.max);
                painter.rect_filled(lilac, CornerRadius { ne: 0, se: 0, ..radius }, over_video::BRAND);
                painter.rect_filled(amber, CornerRadius { nw: 0, sw: 0, ..radius }, over_video::BOOST);
            }
            _ => {
                painter.rect_filled(filled, radius, over_video::BRAND);
            }
        }
        if let Some(x) = full {
            let mark = Rect::from_center_size(pos2(x, track.center().y), vec2(2., TRACK_H + 4.));
            painter.rect_filled(mark, CornerRadius::ZERO, over_video::MUTED_FOREGROUND);
        }
        // The seek bar's white dot, so the two sliders read as one kind.
        painter.circle_filled(pos2(filled.right(), track.center().y), THUMB_R, over_video::FOREGROUND);

        let pressed = response.is_pointer_button_down_on();
        let released = response.clicked() || response.drag_stopped();
        if !self.adjusting_volume {
            self.volume = view.volume;
        }
        // Applied while dragging, so the change is audible right away, but only when the value
        // moved, and once more on release.
        if let Some(pos) = response.interact_pointer_pos()
            && (pressed || released)
        {
            let value = slider_volume(pos.x - rect.left(), rect.width(), max).round();
            if value != self.volume {
                self.volume = value;
                cx.services.control(UiCommand::SetVolume(value));
            }
            if released {
                cx.services.control(UiCommand::SetVolume(self.volume));
            }
            self.adjusting_volume = true;
        }
        if !pressed && !response.dragged() {
            self.adjusting_volume = false;
        }
    }

    /// The skip button or the up-next card, bottom right, above the controls whether or not
    /// they show. Each kind slides in when it appears. On a touch screen it keeps to the
    /// controls' `safe` area.
    fn prompt(&mut self, ui: &mut egui::Ui, view: &View, cx: &mut PageCx, safe: Rect) {
        let kind = if self.skipped.is_some() {
            PromptKind::Skipped
        } else if view.skippable.is_some() {
            PromptKind::Skip
        } else if view.show_up_next {
            PromptKind::UpNext
        } else if view.resume.is_some() {
            PromptKind::Resume
        } else {
            self.prompt_in = None;
            return;
        };
        let now = ui.input(|input| input.time);
        let started = match self.prompt_in {
            Some((shown, started)) if shown == kind => started,
            _ => now,
        };
        self.prompt_in = Some((kind, started));
        // Sliding in from the right while it fades.
        let (slide, alpha) = if theme::animations(ui.ctx()) {
            let t = motion::progress(started, now, 0., motion::ENTER);
            if t < 1. {
                ui.ctx().request_repaint();
            }
            (motion::LIFT * 2. * (1. - t), t)
        } else {
            (0., 1.)
        };
        let (right, bottom) = if touch::on(ui.ctx()) {
            // The area's anchor is the content rectangle's corner.
            let content = ui.ctx().content_rect();
            (
                content.right() - safe.right(),
                content.bottom() - safe.bottom() + phone::PROMPT_ABOVE,
            )
        } else {
            (PROMPT_MARGIN, PROMPT_ABOVE_CONTROLS)
        };
        egui::Area::new(prompt_id())
            .anchor(Align2::RIGHT_BOTTOM, vec2(-right + slide, -bottom))
            .order(egui::Order::Middle)
            // The slide starts off the window's edge; without this egui holds the card on
            // screen and nothing moves.
            .constrain(false)
            // Takes clicks meant for the video behind it.
            .sense(Sense::CLICK)
            .show(ui.ctx(), |ui| {
                ui.style_mut().visuals = egui::Visuals::dark();
                ui.style_mut().visuals.override_text_color = Some(over_video::FOREGROUND);
                if alpha < 1. {
                    ui.set_opacity(alpha);
                }
                if let Some((kind, _)) = self.skipped {
                    let note = markers::skipped_label(kind);
                    if prompt::note(ui, &note, ICON_UNDO, &tr!("player-undo"), note_colours()).clicked() {
                        self.undo_skip(cx);
                    }
                } else if let Some(segment) = view.skippable {
                    let fraction = countdown_pill::progress(
                        view.position.as_secs_f64(),
                        segment.start.as_secs_f64(),
                        segment.end.as_secs_f64(),
                    );
                    let colours = pill_colours();
                    let label = markers::skip_label(segment.kind);
                    if countdown_pill::show(ui, &label, ICON_SKIP_NEXT, Some(fraction), colours).clicked() {
                        cx.services.control(UiCommand::SeekTo(segment.end));
                    }
                } else if view.show_up_next {
                    self.up_next_card(ui, view, cx);
                } else if let Some(from) = view.resume {
                    let note = tr!("player-resumed-from", time = timestamp(from));
                    let start_over = tr!("player-start-over");
                    if prompt::note(ui, &note, ICON_RESTART_ALT, &start_over, note_colours()).clicked() {
                        cx.services.start_over();
                    }
                }
            });
    }

    /// What plays next. On a desktop the still spans a 360 × 192 card in a 2:1 crop, the title
    /// over a scrim at its upper left and Play now and Cancel together at its lower right. On a
    /// phone it's one row: a small still beside the name and the buttons, low enough to fit
    /// between the middle's buttons and the clock. Play now counts down to autoplay with its
    /// ring; the card's still goes through spoiler protection like any card's picture.
    fn up_next_card(&mut self, ui: &mut egui::Ui, view: &View, cx: &mut PageCx) {
        let (Some(label), Some(next)) = (&view.next_label, &view.next) else {
            return;
        };
        let phone = touch::on(ui.ctx());
        let pad = if phone { phone::UP_NEXT_PAD } else { UP_NEXT_PAD };
        popup::over_video_frame(pad as i8).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8., 4.);
            let names = |ui: &mut egui::Ui| {
                ui.label(label::overline(ui, &tr!("player-up-next")).color(over_video::MUTED_FOREGROUND));
                let name = RichText::new(label)
                    .font(theme::text::font(ui, "base"))
                    .strong()
                    .color(over_video::FOREGROUND);
                ui.add(egui::Label::new(name).truncate().selectable(false));
            };
            let play_now = |ui: &mut egui::Ui, cx: &mut PageCx| {
                let play_now = tr!("player-play-now");
                if countdown_pill::show(ui, &play_now, ICON_PLAY_ARROW, view.autoplay_in, pill_colours()).clicked() {
                    cx.services.play_next();
                }
            };
            let dismiss = |ui: &mut egui::Ui, cx: &mut PageCx| {
                let close = prompt::Close {
                    ink: over_video::FOREGROUND,
                    outline: over_video::QUIET_OUTLINE,
                    hover: over_video::ROUND_HOVER,
                };
                let cancel = tr!("player-cancel");
                if prompt::close(ui, &cancel, close).clicked()
                    && let Some(state) = cx.services.playback.now_playing_mut()
                {
                    state.next_cancelled = true;
                }
            };
            if phone {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (still, _) = ui.allocate_exact_size(vec2(PHONE_STILL_W, PHONE_STILL_H), Sense::hover());
                    image::show_item(
                        ui,
                        &mut cx.services.images,
                        still,
                        view.next_image.as_ref(),
                        next,
                        PHONE_STILL_RADIUS,
                    );
                    ui.vertical(|ui| {
                        ui.set_width(phone::UP_NEXT_NAME_W);
                        names(ui);
                    });
                    play_now(ui, cx);
                    dismiss(ui, cx);
                });
            } else {
                // The card's width with its padding included.
                ui.set_width(UP_NEXT_W - 2. * UP_NEXT_PAD);
                ui.spacing_mut().item_spacing = vec2(8., 0.);
                let (still, _) =
                    ui.allocate_exact_size(vec2(UP_NEXT_W - 2. * UP_NEXT_PAD, UP_NEXT_STILL_H), Sense::hover());
                image::show_item(
                    ui,
                    &mut cx.services.images,
                    still,
                    view.next_image.as_ref(),
                    next,
                    UP_NEXT_STILL_RADIUS,
                );
                gradient(
                    ui.painter(),
                    Rect::from_min_max(still.min, pos2(still.right(), still.top() + UP_NEXT_TOP_SCRIM)),
                    Color32::from_black_alpha(180),
                    Color32::from_black_alpha(0),
                );
                gradient(
                    ui.painter(),
                    Rect::from_min_max(pos2(still.left(), still.bottom() - UP_NEXT_BOTTOM_SCRIM), still.max),
                    Color32::from_black_alpha(0),
                    Color32::from_black_alpha(205),
                );
                let words = Rect::from_min_max(
                    pos2(still.left() + UP_NEXT_INSET, still.top() + 12.),
                    pos2(still.right() - UP_NEXT_INSET, still.top() + 52.),
                );
                let mut title = ui.new_child(UiBuilder::new().max_rect(words).layout(Layout::top_down(Align::Min)));
                title.set_width(words.width());
                title.spacing_mut().item_spacing.y = 2.;
                names(&mut title);
                let actions = Rect::from_min_max(
                    pos2(still.left() + UP_NEXT_INSET, still.bottom() - 12. - prompt::HEIGHT),
                    pos2(still.right() - UP_NEXT_INSET, still.bottom() - 12.),
                );
                let mut row = ui.new_child(
                    UiBuilder::new()
                        .max_rect(actions)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                row.spacing_mut().item_spacing = vec2(8., 0.);
                dismiss(&mut row, cx);
                play_now(&mut row, cx);
            }
        });
    }

    /// The chapters list: each chapter's image (when the server extracted them), name and start,
    /// the current one highlighted. A click seeks there and closes the menu.
    fn chapters_menu(&mut self, response: &Response, view: &View, cx: &mut PageCx) {
        let Some(menu) = &view.chapters else { return };
        let mut chosen = None;
        egui::Popup::menu(response)
            .id(chapters_id())
            .open_memory(None::<egui::SetOpenCommand>)
            .align(egui::RectAlign::TOP_END)
            .align_alternatives(&[])
            .gap(4.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(CHAPTERS_W + 24.)
            .frame(popup::over_video_frame(CHAPTERS_PAD as i8))
            .show(|ui| {
                ui.set_width(CHAPTERS_W + 24. - 2. * CHAPTERS_PAD);
                ui.spacing_mut().item_spacing.y = 2.;
                egui::ScrollArea::vertical().max_height(CHAPTERS_MAX_H).show(ui, |ui| {
                    for chapter in &menu.rows {
                        let request = chapter.image_tag.as_ref().map(|tag| ImageRequest {
                            index: Some(chapter.index as u32),
                            ..ImageRequest::new(&menu.item_id, ImageType::Chapter, Some(tag.clone()))
                                .fill_width((media_row::CHAPTER_THUMB_W * 2.) as u32)
                        });
                        let current = menu.current == Some(chapter.index);
                        let number = chapter.index + 1;
                        let name = chapter
                            .name
                            .clone()
                            .unwrap_or_else(|| tr!("player-chapter-number", number = number));
                        let start = timestamp(chapter.start);
                        let row = media_row::chapter(
                            ui,
                            &mut cx.services.images,
                            request.as_ref(),
                            &name,
                            &start,
                            current,
                            chapter_colours(),
                        );
                        if row.clicked() {
                            chosen = Some(chapter.start);
                        }
                    }
                });
            });
        if let Some(start) = chosen {
            egui::Popup::close_id(cx.ctx, chapters_id());
            cx.services.control(UiCommand::SeekTo(start));
        }
    }

    /// The settings menu: the open tab's rows (the tracks, the delays, the subtitle size, the
    /// speeds) with the tabs under them. It has no header over a track list, since the tab names
    /// it. It hangs from the gear whichever button opened it, so it stays put when another shows
    /// its tab. Without subtitles there is no subtitle tab: a delay and a size would do nothing.
    fn settings_menu(&mut self, response: &Response, view: &View, cx: &mut PageCx) {
        let Some(menu) = &view.settings else { return };
        let tabs = menu.tabs();
        let mut tab = menu.tab(self.settings_tab);
        let mut choice = SettingsChoice::default();
        egui::Popup::menu(response)
            .id(settings_id())
            .open_memory(None::<egui::SetOpenCommand>)
            .align(egui::RectAlign::TOP_END)
            .align_alternatives(&[])
            .gap(4.)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(SETTINGS_W + 24.)
            .frame(popup::over_video_frame(12))
            .show(|ui| choice = settings_popover(ui, menu, tabs, &mut tab));
        self.settings_tab = tab;
        self.apply_settings(choice, cx);
    }

    /// Carries out what the settings menu (or the phone's sheet) picked.
    fn apply_settings(&mut self, choice: SettingsChoice, cx: &mut PageCx) {
        if let Some(index) = choice.audio {
            cx.services.change_audio(index);
        }
        if let Some(subtitle) = choice.subtitle {
            cx.services.change_subtitle(subtitle);
        }
        if let Some(index) = choice.secondary {
            cx.services
                .change_secondary_subtitle((index != SUBTITLES_OFF).then_some(index));
        }
        if let Some(on) = choice.deinterlace {
            cx.services.set_deinterlace(on);
        }
        if let Some(aspect) = choice.aspect {
            cx.services.set_aspect(aspect);
            self.show_controls();
        }
        if let Some(adjustments) = choice.adjustments {
            cx.services.adjust(adjustments);
            self.show_controls();
        }
        if choice.search
            && let Some(item) = cx.services.playback.now_playing().map(|state| state.item.clone())
        {
            egui::Popup::close_id(cx.ctx, settings_id());
            self.close_settings(cx);
            self.subtitle_search = Some(SubtitleSearch::new(cx, &item));
        }
        if choice.sync_subtitle
            && subtitle_sync_allowed(cx.services)
            && let Some((playthrough, item, path)) = cx.services.playback.now_playing().map(|state| {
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
                        Some(stream.index) == index
                            && stream.kind == MediaStreamType::Subtitle
                            && stream.is_external_file()
                    })
                    .and_then(|stream| stream.path.clone());
                (state.playthrough, state.item.clone(), path)
            })
        {
            let sync = SubtitleSync::new(cx, &item, path);
            egui::Popup::close_id(cx.ctx, settings_id());
            self.close_settings(cx);
            self.subtitle_sync = Some((playthrough, sync));
        }
        if let Some(sleep) = choice.sleep {
            self.set_sleep(sleep, cx);
        }
        if let Some(shown) = choice.info {
            self.set_info(shown, cx.ctx);
        }
    }

    /// The subtitle search while it's open. A subtitle it added to what still plays is loaded
    /// into the player and selected.
    fn subtitle_search(&mut self, cx: &mut PageCx) {
        let Some(dialog) = &mut self.subtitle_search else {
            return;
        };
        let item_id = dialog.item_id().to_owned();
        match dialog.show(cx) {
            Finished::Open => {}
            Finished::Closed => self.subtitle_search = None,
            Finished::Added(sources) => {
                self.subtitle_search = None;
                cx.services.add_downloaded_subtitle(&item_id, &sources);
            }
        }
    }

    fn subtitle_sync(&mut self, cx: &mut PageCx) {
        let Some((playthrough, dialog)) = &mut self.subtitle_sync else {
            return;
        };
        let still_playing = cx
            .services
            .playback
            .now_playing()
            .is_some_and(|state| state.playthrough == *playthrough);
        if !still_playing || !subtitle_sync_allowed(cx.services) {
            self.subtitle_sync = None;
            return;
        }
        let item_id = dialog.item_id().to_owned();
        match dialog.show(cx) {
            subtitle_sync::Finished::Open => {}
            subtitle_sync::Finished::Closed => self.subtitle_sync = None,
            subtitle_sync::Finished::Unchanged => {
                self.subtitle_sync = None;
                cx.services.toast(Toast::info(tr!("subtitle-sync-unchanged")));
            }
            subtitle_sync::Finished::Synced { sources, output_path } => {
                self.subtitle_sync = None;
                let toast = if cx.services.apply_synced_subtitle(&item_id, &sources, &output_path) {
                    Toast::success(tr!("subtitle-sync-added"))
                } else {
                    Toast::info(tr!("subtitle-sync-other-version"))
                };
                cx.services.toast(toast);
            }
        }
    }

    /// The cast button's menu while playing here: the TVs found, the one cast to last first.
    /// Picking one hands what plays over to it, at the same spot.
    fn cast_menu(&mut self, response: &Response, cx: &mut PageCx) {
        let devices: Vec<(String, String)> = cx
            .services
            .cast
            .devices
            .iter()
            .map(|device| (device.id.clone(), device.name.clone()))
            .collect();
        let entries: Vec<Entry> = devices.iter().map(|(_, name)| Entry::new(name)).collect();
        let title = tr!("player-cast");
        let shown = PopupMenu::new(cast_menu_id())
            .title(&title)
            .align(RectAlign::BOTTOM_END)
            .width(240.)
            .show(response, &entries);
        if let Some(index) = shown.chosen {
            cx.services.start_cast(&devices[index].0);
        }
    }

    /// The version picker's menu: the item's versions, the playing one checked. Another version
    /// restarts the stream at the current position.
    fn versions_menu(&mut self, response: &Response, view: &View, cx: &mut PageCx) {
        let entries: Vec<Entry> = view
            .versions
            .iter()
            .map(|version| {
                Entry::new(&version.name)
                    .checked(version.id == view.source_id)
                    .check_at_end()
            })
            .collect();
        let title = tr!("player-version");
        let shown = PopupMenu::new(versions_id())
            .title(&title)
            .align(egui::RectAlign::TOP_END)
            .width(240.)
            .over_anchor(select::INSET)
            .dark(true)
            .show(response, &entries);
        if let Some(index) = shown.chosen {
            cx.services.reload(PlayOptions {
                media_source_id: Some(view.versions[index].id.clone()),
                ..Default::default()
            });
        }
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
    /// How the picture fills the window.
    aspect: Aspect,
}

impl Keys {
    fn read_cast(casting: &Casting) -> Self {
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
            aspect: state.aspect,
        }
    }
}

/// What the page draws this frame, read from the session once: strings and numbers, so drawing
/// can borrow the page's own state (the menus, the video) and the services (the image cache) at
/// the same time. The heavy parts of a menu's data are read only while it's open.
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
    /// The A–B loop's points as fractions of the seek bar: the start, and the end once set.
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
    /// The item that plays next, for the card's still, and its image request.
    next: Option<BaseItemDto>,
    next_image: Option<ImageRequest>,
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
    /// The user may search for more (the Subtitles tab ends with *Search for subtitles…*, so it
    /// is there even with no subtitles to choose).
    can_search_subtitles: bool,
    /// The subtitle track showing, if one is.
    subtitle_shown: Option<i32>,
    /// The track turning subtitles on would show without one remembered: the source's default,
    /// or its first.
    subtitle_default: Option<i32>,
    /// What's casting, while the page draws a cast.
    cast: Option<CastView>,
    /// The video's aspect, when there's a picture to put in picture-in-picture.
    picture: Option<f32>,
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
    /// Offers *Search for subtitles…* at the end of the Subtitles tab.
    can_search: bool,
    can_sync: bool,
    /// The playback info overlay shows.
    info: bool,
    /// The menu has the sleep timer (`Services::sleep_timer_offered`, the page's own `set_sleep`
    /// refuses it otherwise).
    sleep_offered: bool,
    /// Where the sleep timer is, and its words ("off", "12 min left").
    sleep: SleepChoice,
    sleep_text: String,
    /// The second subtitle shown, and what can be picked for it (empty: no second subtitle here).
    secondary: Option<i32>,
    secondary_choices: Vec<Choice>,
    /// How the picture fills the window, on either local player (none while casting).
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
                label => format!("{series} · {label}"),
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
            time = format!("{time} · {name}");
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
            next: state.next.clone(),
            next_image: state.next.as_ref().and_then(landscape_image),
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
                    aspect: Some(state.aspect),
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
            picture: crate::pip::aspect(&state.source),
        }
    }

    /// The view of a cast: what the TV reported, with the item's versions, tracks and chapters
    /// once it's fetched from the server.
    fn read_cast(
        casting: &Casting,
        device: &crate::cast::Device,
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
                    label => format!("{series} · {label}"),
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
            next: None,
            next_image: None,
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
                device: device.name.clone(),
                backdrop: item.and_then(|item| item.backdrop_image()),
                item: item.cloned(),
                reconnecting,
                can_seek: casting.can_seek,
                audio: audio_label,
                subtitle: subtitle_label,
                chapter: markers::current_chapter(&chapters, position).and_then(|chapter| chapter.name.clone()),
            }),
            picture: None,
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
enum SettingsTab {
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

    fn icon(self) -> MaterialIcon {
        match self {
            Self::Audio => ICON_AUDIOTRACK,
            Self::Subtitles => ICON_CLOSED_CAPTION,
            Self::General => ICON_SETTINGS,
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
fn seek_icons(step: f64) -> (MaterialIcon, MaterialIcon) {
    match step.round() as u32 {
        5 => (ICON_REPLAY_5, ICON_FORWARD_5),
        10 => (ICON_REPLAY_10, ICON_FORWARD_10),
        30 => (ICON_REPLAY_30, ICON_FORWARD_30),
        _ => (ICON_FAST_REWIND, ICON_FAST_FORWARD),
    }
}

/// Under this many seconds a delay reads as zero.
const DELAY_ZERO: f64 = 0.05;

/// A playback speed as the player writes it: "1.5×", "0.75×", with the language's decimal mark.
pub(crate) fn speed_text(speed: f64) -> String {
    format!("{}×", i18n::decimal(speed.to_string()))
}

/// A settings value's step: "0.0 s" at zero, "+0.3 s" and "−0.1 s" otherwise.
fn delay_text(seconds: f64) -> String {
    let text = if seconds.abs() < DELAY_ZERO {
        "0.0".to_owned()
    } else {
        format!("{seconds:+.1}")
    };
    format!("{} s", i18n::decimal(text))
}

/// The player's settings menu, in egui's popup memory.
fn settings_id() -> Id {
    Id::unique("player_settings")
}

/// The player's chapters menu.
fn chapters_id() -> Id {
    Id::unique("player_chapters")
}

/// A chapter row's colours, in the player's dark set over the video.
fn chapter_colours() -> media_row::ChapterColours {
    media_row::ChapterColours {
        current: over_video::BRAND.gamma_multiply(0.16),
        ink_current: over_video::BRAND,
        hover: over_video::ROW_HOVER,
        ink: over_video::FOREGROUND,
        ink_muted: over_video::MUTED_FOREGROUND,
    }
}

/// The queue panel, in egui's popup memory.
fn queue_id() -> Id {
    Id::unique("player_queue")
}

/// The version picker's menu.
fn versions_id() -> Id {
    Id::unique("player_versions")
}

fn cast_menu_id() -> Id {
    Id::unique("player_cast")
}

/// The skip button's, up-next card's or resume card's area.
fn prompt_id() -> Id {
    Id::unique("player_prompt")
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
/// closes the menu, and any other shows its tab. Returns whether the menu has to be open after
/// this frame (see `controls`).
fn press_settings(ctx: &egui::Context, tab: &mut SettingsTab, button: SettingsTab, lit: bool) -> bool {
    if lit {
        egui::Popup::close_id(ctx, settings_id());
        return false;
    }
    *tab = button;
    true
}

/// `egui::Popup` with a fixed id: clicking the button opens it, or closes it when it's open.
fn toggle_menu(ctx: &egui::Context, id: Id) {
    if egui::Popup::is_id_open(ctx, id) {
        egui::Popup::close_id(ctx, id);
    } else {
        // One menu at a time, as egui's popups keep it.
        egui::Popup::open_id(ctx, id);
    }
    ctx.request_repaint();
}

/// Whether the window is fullscreen.
fn fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().fullscreen).unwrap_or(false)
}

fn toggle_fullscreen(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen(ctx)));
}

/// The control bars' buttons over the video: white icons with no frame at rest, a white circle
/// at 16 % under the pointer, and while a button's menu is open the circle stays with its icon in
/// `BRAND` (as SyncPlay's button is while in a group). White rather than a muted ink, so the
/// icons read on bright pictures.
const CONTROLS: round_button::Colours = round_button::Colours {
    circle: over_video::ROUND_HOVER,
    ink: over_video::FOREGROUND,
    ink_hover: over_video::FOREGROUND,
    on: over_video::BRAND,
};

/// A control-bar button, `size` across. Not focusable: egui's focus would take every key from
/// the player (`keys.rs`). Its AccessKit name is the tooltip's text without the key hint, so a
/// screen reader reads "Back" rather than "Back (Esc)".
fn control(icon: MaterialIcon, size: f32, tooltip: &str) -> RoundButton<'_> {
    let name = tooltip.split(" (").next().unwrap_or(tooltip);
    RoundButton::icon(icon, name)
        .size(size, (size * CONTROL_ICON).round())
        .tooltip(tooltip)
        .colours(CONTROLS)
        .focus(Focus::Skip)
}

/// A button that opens a menu, lit while it's `open`.
fn menu_button(ui: &mut egui::Ui, icon: MaterialIcon, tooltip: &str, open: bool) -> Response {
    control(icon, CONTROL, tooltip).on(open).show(ui)
}

/// The ghost button under the pointer: the menu inset at half strength, which the settings
/// menu's tabs hover with.
fn ghost_hover() -> Color32 {
    let [r, g, b, _] = over_video::MENU_INSET.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, 128)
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
        frame: popup::over_video_frame(0),
        ink: over_video::FOREGROUND,
        action: over_video::BRAND,
        action_hover: over_video::BRAND_HOVER,
        action_ink: over_video::BRAND_FOREGROUND,
    }
}

/// A small label in the player's bars (SyncPlay, Transcoding, the speed).
fn label_badge(ui: &mut egui::Ui, text: &str) {
    badge::label(ui, text, over_video::SURFACE_SUBTLE, over_video::MUTED_FOREGROUND);
}

fn subtitle_sync_allowed(services: &Services) -> bool {
    !services.is_casting()
        && !services.in_group()
        && services
            .playback
            .now_playing()
            .is_some_and(|state| !state.stream.from_disk && state.group_item.is_none())
}

/// What the settings menu picked this frame: a track, or new adjustments.
#[derive(Default)]
struct SettingsChoice {
    audio: Option<i32>,
    subtitle: Option<SubtitleChoice>,
    /// The second subtitle: a stream index, or `SUBTITLES_OFF`.
    secondary: Option<i32>,
    aspect: Option<Aspect>,
    deinterlace: Option<bool>,
    adjustments: Option<Adjustments>,
    /// *Search for subtitles…* was picked.
    search: bool,
    sync_subtitle: bool,
    sleep: Option<SleepChoice>,
    info: Option<bool>,
}

/// The settings menu's open tab's rows: the tracks with their delay, the subtitle size, and the
/// speeds. `primary_last` keeps the tab's main choice (its tracks, the speed) nearest the tabs at
/// the popover's bottom, where the pointer already is; the phone's sheet keeps it first, since its
/// tabs are at the top and its rows scroll.
fn settings_body(ui: &mut egui::Ui, menu: &SettingsMenu, tab: SettingsTab, primary_last: bool) -> SettingsChoice {
    let mut choice = SettingsChoice::default();
    let mut adjustments = menu.adjustments;
    let mut adjusted = false;
    ui.spacing_mut().item_spacing.y = 0.;
    // The keys' hints, which a phone has no keyboard for.
    let keys = !crate::layout::touch(ui.ctx());
    match tab {
        SettingsTab::Audio => {
            if primary_last {
                if !menu.casting {
                    adjusted |= audio_options(ui, &mut adjustments);
                    divider(ui);
                }
                choice.audio = audio_tracks(ui, menu);
            } else {
                choice.audio = audio_tracks(ui, menu);
                // The TV has no delay or size of its own: a cast's menu is the tracks only.
                if !menu.casting {
                    divider(ui);
                    adjusted |= audio_options(ui, &mut adjustments);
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
            if primary_last {
                // The second subtitle is the picker used least, so it goes furthest from the tabs.
                if second {
                    choice.secondary = second_subtitle(ui, menu);
                    divider(ui);
                }
                if options {
                    adjusted |= subtitle_options(ui, &mut adjustments, keys);
                    divider(ui);
                }
                if menu.can_search || menu.can_sync {
                    if menu.can_search {
                        choice.search = search_row(ui);
                    }
                    if menu.can_sync {
                        choice.sync_subtitle = sync_row(ui);
                    }
                    divider(ui);
                }
                choice.subtitle = subtitle_tracks(ui, menu, selected);
            } else {
                choice.subtitle = subtitle_tracks(ui, menu, selected);
                if menu.can_search || menu.can_sync {
                    divider(ui);
                    if menu.can_search {
                        choice.search = search_row(ui);
                    }
                    if menu.can_sync {
                        choice.sync_subtitle = sync_row(ui);
                    }
                }
                if options {
                    divider(ui);
                    adjusted |= subtitle_options(ui, &mut adjustments, keys);
                }
                if second {
                    divider(ui);
                    ui.add_space(8.);
                    choice.secondary = second_subtitle(ui, menu);
                }
            }
        }
        SettingsTab::General => {
            if primary_last {
                // The overlay's toggle is the diagnostic, so it goes furthest from the tabs.
                choice.info = info_row(ui, menu, keys);
                if let Some(on) = menu.deinterlace {
                    divider(ui);
                    choice.deinterlace = deinterlace_row(ui, on);
                }
                if let Some(aspect) = menu.aspect {
                    divider(ui);
                    choice.aspect = aspect_row(ui, aspect, keys);
                }
                // A group's pause is every member's, so its menu has no timer.
                if menu.sleep_offered {
                    divider(ui);
                    choice.sleep = sleep_row(ui, menu);
                }
                divider(ui);
                adjusted |= speed_options(ui, menu, &mut adjustments, keys);
            } else {
                adjusted |= speed_options(ui, menu, &mut adjustments, keys);
                if let Some(aspect) = menu.aspect {
                    divider(ui);
                    choice.aspect = aspect_row(ui, aspect, keys);
                }
                if let Some(on) = menu.deinterlace {
                    divider(ui);
                    choice.deinterlace = deinterlace_row(ui, on);
                }
                if menu.sleep_offered {
                    divider(ui);
                    choice.sleep = sleep_row(ui, menu);
                }
                divider(ui);
                choice.info = info_row(ui, menu, keys);
            }
        }
    }
    if adjusted {
        choice.adjustments = Some(adjustments);
    }
    choice
}

/// The settings menu's popover: the open tab's rows, drifting in from the side of a tab just
/// picked, and the tabs under them, which may change `tab`.
fn settings_popover(
    ui: &mut egui::Ui,
    menu: &SettingsMenu,
    tabs: &[SettingsTab],
    tab: &mut SettingsTab,
) -> SettingsChoice {
    ui.set_width(SETTINGS_W);
    let (alpha, offset) = tab_turn(ui, tabs, *tab);
    let from = motion::shapes_from(ui);
    let choice = motion::faded(ui, alpha, |ui| settings_body(ui, menu, *tab, true));
    motion::shift(ui, from, vec2(offset, 0.));
    ui.add_space(8.);
    popup::separator_in(ui, over_video::MENU_BORDER);
    if let Some(picked) = settings_tabs(ui, tabs, *tab) {
        *tab = picked;
    }
    choice
}

/// How far the settings menu's rows are into coming in from the side of the tab picked: their
/// opacity and their offset across. The menu hangs above its button by the size it had in the last
/// pass, so a new tab, taller or shorter, asks for the pass again; drawn as it is, its first frame
/// would hang out of place, over the bar. Opening the menu on a tab isn't a turn.
fn tab_turn(ui: &egui::Ui, tabs: &[SettingsTab], tab: SettingsTab) -> (f32, f32) {
    #[derive(Clone, Copy)]
    struct Turn {
        tab: SettingsTab,
        pass: u64,
        started: f64,
        side: f32,
    }

    let ctx = ui.ctx();
    let id = settings_id().with("turn");
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|input| input.time);
    let last = ctx
        .data(|data| data.get_temp::<Turn>(id))
        .filter(|turn| turn.pass + 1 >= pass);
    let turn = match last {
        Some(turn) if turn.tab != tab => {
            ctx.request_discard("the settings menu changed tabs");
            let index = |tab| tabs.iter().position(|&shown| shown == tab);
            let side = if index(tab) > index(turn.tab) { 1. } else { -1. };
            Turn {
                tab,
                pass,
                started: now,
                side,
            }
        }
        Some(turn) => Turn { pass, ..turn },
        None => Turn {
            tab,
            pass,
            started: f64::NEG_INFINITY,
            side: 0.,
        },
    };
    ctx.data_mut(|data| data.insert_temp(id, turn));
    if !theme::animations(ctx) {
        return (1., 0.);
    }
    let t = motion::progress(turn.started, now, 0., motion::MENU_TAB);
    if t < 1. {
        ctx.request_repaint();
    }
    (t, turn.side * motion::MENU_TAB_SLIDE * (1. - t))
}

/// The line between the settings menu's sections.
fn divider(ui: &mut egui::Ui) {
    popup::separator_in(ui, over_video::MENU_BORDER);
}

/// The Audio tab's tracks. Returns the one picked.
fn audio_tracks(ui: &mut egui::Ui, menu: &SettingsMenu) -> Option<i32> {
    track_list(
        ui,
        "player-audio",
        &tr!("player-no-audio-tracks"),
        &menu.audio_choices,
        menu.audio.or(menu.default_audio),
    )
}

/// The Audio tab's delay. Returns whether it moved.
fn audio_options(ui: &mut egui::Ui, adjustments: &mut Adjustments) -> bool {
    let delay = adjustments.audio_delay;
    let Some(step) = delay_stepper(ui, None, delay) else {
        return false;
    };
    adjustments.audio_delay = stepped_delay(delay, step);
    true
}

/// The Subtitles tab's tracks. Returns the one picked.
fn subtitle_tracks(ui: &mut egui::Ui, menu: &SettingsMenu, selected: i32) -> Option<SubtitleChoice> {
    track_list(
        ui,
        "player-subtitles",
        &tr!("player-no-subtitles"),
        &menu.subtitle_choices,
        Some(selected),
    )
    .map(|value| match value {
        SUBTITLES_OFF => SubtitleChoice::Off,
        index => SubtitleChoice::Stream(index),
    })
}

/// The Subtitles tab's delay, size and position. Returns whether one moved.
fn subtitle_options(ui: &mut egui::Ui, adjustments: &mut Adjustments, keys: bool) -> bool {
    let mut adjusted = false;
    let delay = adjustments.subtitle_delay;
    if let Some(step) = delay_stepper(ui, keys.then_some("z  x"), delay) {
        adjustments.subtitle_delay = stepped_delay(delay, step);
        adjusted = true;
    }
    let scale = adjustments.subtitle_scale;
    let size = format!("{:.0}%", scale * 100.);
    let moved = (scale - 1.).abs() >= 0.005;
    let label = tr!("player-size");
    if let Some(step) = stepper::row(ui, &label, None, &size, moved, stepper_colours()) {
        match step {
            Step::Down => adjustments.subtitle_scale -= Adjustments::SCALE_STEP,
            Step::Up => adjustments.subtitle_scale += Adjustments::SCALE_STEP,
            Step::Reset => adjustments.subtitle_scale = 1.,
        }
        adjusted = true;
    }
    // How far up from the bottom, in percent of the picture: Up lifts them, which is a smaller
    // `sub-pos`.
    let position = adjustments.subtitle_position;
    let lifted = format!("{}%", Adjustments::BOTTOM.saturating_sub(position));
    let label = tr!("player-position");
    let moved = position != Adjustments::BOTTOM;
    if let Some(step) = stepper::row(ui, &label, None, &lifted, moved, stepper_colours()) {
        adjustments.subtitle_position = match step {
            Step::Up => position.saturating_sub(Adjustments::POSITION_STEP),
            Step::Down => position.saturating_add(Adjustments::POSITION_STEP),
            Step::Reset => Adjustments::BOTTOM,
        };
        adjusted = true;
    }
    adjusted
}

/// The Subtitles tab's *Search for subtitles…* row. Returns whether it was picked.
fn search_row(ui: &mut egui::Ui) -> bool {
    let entry = Entry::new(tr!("player-search-subtitles")).icon(ICON_SEARCH);
    popup::row(ui, &entry, true, false, over_video::ROW_HOVER).clicked()
}

/// The Subtitles tab's *Sync subtitle.* row. Returns whether it was picked.
fn sync_row(ui: &mut egui::Ui) -> bool {
    let entry = Entry::new(tr!("subtitle-sync-entry")).icon(ICON_SYNC);
    popup::row(ui, &entry, true, false, over_video::ROW_HOVER).clicked()
}

/// The General tab's speed: a row naming it that opens the speeds beside the menu, or the note
/// in a SyncPlay group. Returns whether it moved.
fn speed_options(ui: &mut egui::Ui, menu: &SettingsMenu, adjustments: &mut Adjustments, keys: bool) -> bool {
    if menu.in_group {
        return labelled(ui, &tr!("player-speed"), None, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.);
                ui.label(
                    RichText::new(tr!("player-normal-in-syncplay"))
                        .font(theme::text::font(ui, "sm"))
                        .color(over_video::MUTED_FOREGROUND),
                );
            });
            false
        });
    }
    let current = adjustments.speed;
    let selected = Adjustments::SPEEDS
        .iter()
        .position(|speed| (speed - current).abs() < 1e-6)
        .unwrap_or(2);
    let speeds = Adjustments::SPEEDS.map(speed_text);
    let keys = keys.then_some("[  ]");
    let Some(index) = select(ui, "speed", &tr!("player-speed"), keys, &speeds, selected) else {
        return false;
    };
    adjustments.speed = Adjustments::SPEEDS[index];
    true
}

/// The General tab's aspect row. Returns the mode picked.
fn aspect_row(ui: &mut egui::Ui, aspect: Aspect, keys: bool) -> Option<Aspect> {
    let selected = Aspect::ALL.iter().position(|&mode| mode == aspect).unwrap_or(0);
    let modes = Aspect::ALL.map(aspect_text);
    select(
        ui,
        "aspect",
        &tr!("player-aspect"),
        keys.then_some("a"),
        &modes,
        selected,
    )
    .map(|index| Aspect::ALL[index])
}

/// A General tab row: `label` and the keys that do the same on the left, and `add`'s control in
/// the rest of the line. Returns what `add` does.
fn labelled<R>(ui: &mut egui::Ui, label: &str, keys: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = |text: &str, size| {
        let font = theme::text::font(ui, size);
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
            .size()
            .x
    };
    let keys_w = keys.map_or(0., |keys| width(keys, "xs") + 8.);
    let label_w = 8. + width(label, "sm") + keys_w + 4.;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(label_w, ROW_H), Sense::hover());
        labelled_in(ui, rect, label, keys);
        add(ui)
    })
    .inner
}

/// Paints a General tab row's `label` and keys at the left of `rect`.
fn labelled_in(ui: &egui::Ui, rect: Rect, label: &str, keys: Option<&str>) {
    let name = ui.painter().text(
        pos2(rect.left() + 8., rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::text::font(ui, "sm"),
        over_video::MENU_INK,
    );
    if let Some(keys) = keys {
        ui.painter().text(
            pos2(name.right() + 8., rect.center().y),
            Align2::LEFT_CENTER,
            keys,
            theme::text::font(ui, "xs"),
            over_video::MUTED_FOREGROUND,
        );
    }
}

/// The General tab's deinterlacing toggle. Returns the state clicked.
fn deinterlace_row(ui: &mut egui::Ui, on: bool) -> Option<bool> {
    labelled(ui, &tr!("player-deinterlace"), None, |ui| on_off(ui, on))
}

/// The General tab's sleep timer. Returns the choice clicked.
fn sleep_row(ui: &mut egui::Ui, menu: &SettingsMenu) -> Option<SleepChoice> {
    let label = tr!("player-sleep");
    let moved = menu.sleep != SleepChoice::Off;
    stepper::row(ui, &label, None, &menu.sleep_text, moved, stepper_colours()).map(|step| menu.sleep.stepped(step))
}

/// The General tab's playback info toggle. Returns the state clicked.
fn info_row(ui: &mut egui::Ui, menu: &SettingsMenu, keys: bool) -> Option<bool> {
    labelled(ui, &tr!("player-info-title"), keys.then_some("i"), |ui| {
        on_off(ui, menu.info)
    })
}

/// Off and On, the one that's true chosen, at the right as wide as a stepper's pill, so the
/// General tab's short controls line up. Returns the state clicked.
fn on_off(ui: &mut egui::Ui, on: bool) -> Option<bool> {
    ui.add_space((ui.available_width() - stepper::PILL_W).max(0.));
    let labels = [tr!("settings-off"), tr!("settings-on")];
    segmented::show(ui, &labels, Some(usize::from(on)), segmented_colours()).map(|index| index == 1)
}

/// The settings menu's tabs. Returns the tab clicked.
fn settings_tabs(ui: &mut egui::Ui, shown: &[SettingsTab], current: SettingsTab) -> Option<SettingsTab> {
    let labels: Vec<String> = shown.iter().map(|tab| tab.label()).collect();
    let shown: Vec<_> = shown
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
    tabs::bar(ui, &shown, current, colours)
}

/// The second subtitle's row, which names the one showing, and the menu of tracks it opens beside
/// it: a row rather than a second list, so it doesn't take the height of one in the popover.
/// Returns the track picked.
fn second_subtitle(ui: &mut egui::Ui, menu: &SettingsMenu) -> Option<i32> {
    let selected = menu.secondary.unwrap_or(SUBTITLES_OFF);
    let name = menu
        .secondary_choices
        .iter()
        .find(|choice| choice.value == selected)
        .map(|choice| choice.label.clone())
        .unwrap_or_else(|| tr!("player-subtitles-off"));
    let title = tr!("player-second-subtitle");
    let entry = Entry::new(title.as_str()).detail(name);
    let row = popup::row(ui, &entry, false, false, over_video::ROW_HOVER);
    side_menu(ui, &row, "second_subtitle", &menu.secondary_choices, selected)
}

/// The list a settings row opens beside the menu, `name` telling it from the others, its
/// choices with the `selected` one ticked. Returns the choice picked.
fn side_menu(ui: &mut egui::Ui, row: &Response, name: &str, choices: &[Choice], selected: i32) -> Option<i32> {
    let id = settings_id().with(name);
    let list = egui::Popup::menu(row)
        .id(id)
        .align(RectAlign::LEFT_START)
        .gap(4.)
        .width(SETTINGS_W + 12.)
        .frame(popup::over_video_frame(6));
    hanging(ui, id, row, list, |ui| {
        ui.set_width(SETTINGS_W);
        track_list(ui, name, "", choices, Some(selected))
    })
}

/// A General tab row that picks one of a few values: its label and keys at the left, and in the
/// column the other rows have their controls the app's select box. Its list opens over the box as
/// every select's does ([`popup::over_anchor`]), though hung by hand: egui keeps one popup open at
/// a time, and the settings menu is it. Returns the index picked.
fn select(
    ui: &mut egui::Ui,
    name: &str,
    label: &str,
    keys: Option<&str>,
    values: &[String],
    selected: usize,
) -> Option<usize> {
    let id = settings_id().with(name);
    labelled(ui, label, keys, |ui| {
        ui.add_space((ui.available_width() - stepper::PILL_W).max(0.));
        let size = vec2(stepper::PILL_W, ui.spacing().interact_size.y);
        let button = select::button(ui, size, &values[selected], label, false);
        let row_h = popup::row_height(ui);
        let separated = vec![false; values.len()];
        // Too many values to lie over the box, the list hangs under it.
        let at = popup::over_anchor(button.rect, select::INSET, 0., &separated, Some(selected), row_h)
            .unwrap_or_else(|| Rect::from_min_size(button.rect.left_bottom(), vec2(button.rect.width(), 0.)));
        let list = egui::Popup::menu(&button)
            .id(id)
            .anchor(at)
            .align(RectAlign {
                parent: Align2::LEFT_TOP,
                child: Align2::LEFT_TOP,
            })
            .align_alternatives(&[])
            .gap(0.)
            .width(at.width())
            .frame(popup::over_video_frame(SELECT_FRAME as i8));
        hanging(ui, id, &button, list, |ui| {
            ui.set_width(at.width() - 2. * SELECT_FRAME);
            ui.spacing_mut().item_spacing.y = 0.;
            let mut picked = None;
            for (index, value) in values.iter().enumerate() {
                let entry = Entry::new(value.as_str()).checked(index == selected).check_at_end();
                if popup::row(ui, &entry, false, false, over_video::ROW_HOVER).clicked() {
                    picked = Some(index);
                }
            }
            picked
        })
    })
}

/// A list hung from `trigger` while the settings menu is open: `list`, opened and closed by the
/// trigger, closed by a pick or a click outside. Returns what `content` picked.
fn hanging<R>(
    ui: &mut egui::Ui,
    id: Id,
    trigger: &Response,
    list: egui::Popup<'_>,
    content: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    // egui keeps one popup open at a time, and the settings menu is it: a hung list has a state
    // of its own, which closes when it isn't drawn for a pass (another tab, the settings menu
    // closed).
    let pass = ui.ctx().cumulative_pass_nr();
    let mut state = ui.ctx().data(|data| data.get_temp::<SideMenu>(id).unwrap_or_default());
    if state.pass + 1 < pass {
        state.open = false;
    }
    if trigger.clicked() {
        state.open = !state.open;
    }
    let mut picked = None;
    let mut clicked_outside = false;
    if state.open
        && let Some(shown) = list
            .open(true)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| picked = content(ui))
    {
        clicked_outside = shown.response.clicked_elsewhere();
    }
    // The settings menu stays open while a hung list is: it sees a click in it as a click
    // outside.
    popup::mark_submenu(ui, id, state.open);
    if picked.is_some() || (clicked_outside && !trigger.clicked()) {
        state.open = false;
    }
    state.pass = pass;
    ui.ctx().data_mut(|data| data.insert_temp(id, state));
    picked
}

/// Whether a side list is open, and the pass it was last drawn in.
#[derive(Clone, Copy, Default)]
struct SideMenu {
    open: bool,
    pass: u64,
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

/// A delay's stepper, with the keys that do the same, if it has any. A delay is "moved" past what
/// its text rounds to zero.
fn delay_stepper(ui: &mut egui::Ui, keys: Option<&str>, delay: f64) -> Option<Step> {
    let moved = delay.abs() >= DELAY_ZERO;
    let label = tr!("player-delay");
    stepper::row(ui, &label, keys, &delay_text(delay), moved, stepper_colours())
}

fn stepped_delay(delay: f64, step: Step) -> f64 {
    match step {
        Step::Down => delay - Adjustments::DELAY_STEP,
        Step::Up => delay + Adjustments::DELAY_STEP,
        Step::Reset => 0.,
    }
}

/// The version picker's button: the app's select (`widgets::select`), small to fit the control
/// bar. It takes no focus: the player's keys are `keys.rs`'s.
fn version_picker(ui: &mut egui::Ui, name: &str) -> Response {
    let version = tr!("player-version");
    select::button(ui, vec2(VERSION_W, VERSION_H), name, &version, false).on_hover_text(&version)
}

/// A settings tab's list of tracks to pick from, the selected one ticked in the player's lilac.
/// A plain list rather than a select: a select's menu would count as a click outside the
/// settings popup and close it.
fn track_list(ui: &mut egui::Ui, id: &str, empty: &str, choices: &[Choice], selected: Option<i32>) -> Option<i32> {
    if choices.is_empty() {
        ui.label(RichText::new(empty).small().color(over_video::MUTED_FOREGROUND));
        return None;
    }
    // Without a track saved or a default, the first one plays.
    let selected = selected
        .filter(|value| choices.iter().any(|choice| choice.value == *value))
        .unwrap_or(choices[0].value);
    let mut chosen = None;
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(popup::row_height(ui) * TRACK_ROWS)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for choice in choices {
                let entry = Entry::new(choice.label.as_str())
                    .checked(choice.value == selected)
                    .tint(over_video::BRAND);
                if popup::row(ui, &entry, true, false, over_video::ROW_HOVER).clicked() {
                    chosen = Some(choice.value);
                }
            }
        });
    chosen
}

/// A vertical gradient behind a bar, from `top` at its top edge to `bottom` at its bottom.
fn gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// The mascot in the middle of the video, until the first frame has loaded.
fn loader(ui: &mut egui::Ui, rect: Rect) {
    let loader = Rect::from_center_size(rect.center(), Vec2::splat(LOADER_SIZE));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(loader)
            .layout(Layout::top_down(Align::Center)),
    );
    mascot::loader(&mut child, LOADER_SIZE);
}

/// The time `x` along `rect` names, clamped to the bar's ends.
fn time_at(rect: Rect, duration: Duration, x: f32) -> Duration {
    if rect.width() <= 0. {
        return Duration::ZERO;
    }
    let fraction = ((x - rect.left()) / rect.width()).clamp(0., 1.);
    Duration::from_secs_f64(fraction as f64 * duration.as_secs_f64())
}

/// egui's wheel delta in wheel notches, positive upwards. One `Line` is one notch: X11,
/// Windows and Wayland all normalise a notch to it.
/// Pixel deltas are a trackpad's, at `PIXELS_PER_NOTCH` points per notch; a page counts as one.
fn wheel_notches(unit: egui::MouseWheelUnit, delta: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Line => delta,
        egui::MouseWheelUnit::Point => delta / PIXELS_PER_NOTCH,
        egui::MouseWheelUnit::Page => delta,
    }
}

/// Turns wheel notches (positive is scrolling up) into whole volume steps, one notch per step,
/// keeping the leftover notches for the next event. One event makes at most
/// `MAX_STEPS_PER_SCROLL`.
pub fn scroll_steps(pending: f32, notches: f32) -> (f32, i32) {
    let total = (pending + notches).clamp(-MAX_STEPS_PER_SCROLL, MAX_STEPS_PER_SCROLL);
    let steps = total.trunc() as i32;
    (total - steps as f32, steps)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        CONTROL, ICON_SETTINGS, MAX_STEPS_PER_SCROLL, PIXELS_PER_NOTCH, PlayerPage, SETTINGS_W, SettingsTab,
        VOLUME_STEP, control, delay_stepper, delay_text, lit_button, menu_button, press_settings, scroll_steps,
        settings_id, settings_tabs, slider_volume, stepped_delay, time_at, toggle_menu, wheel_notches,
    };
    use crate::widgets::popup::{self, Entry};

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
    /// one moves to its tab rather than closing the menu, though a click on it is a click
    /// outside the menu. The buttons and the menu are in the order `controls` has them.
    #[test]
    fn the_settings_buttons_open_switch_and_close() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;

        let mut harness = Harness::builder()
            .with_size(egui::vec2(480., 320.))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                egui_material_icons::initialize(ctx);
                crate::theme::apply(ctx, &crate::config::Config::default());
            })
            .build_ui_state(
                |ui, tab: &mut SettingsTab| {
                    ui.add_space(200.);
                    let open = egui::Popup::is_id_open(ui.ctx(), settings_id());
                    let mut pressed = None;
                    let mut anchor = None;
                    ui.horizontal(|ui| {
                        for (button, name) in [(SettingsTab::Audio, "Audio button"), (SettingsTab::General, "Gear")] {
                            let response = control(ICON_SETTINGS, CONTROL, name).show(ui);
                            if response.clicked() {
                                pressed = Some(button);
                            }
                            anchor = Some(response);
                        }
                    });
                    let reopen =
                        pressed.is_some_and(|button| press_settings(ui.ctx(), tab, button, open && *tab == button));
                    egui::Popup::menu(anchor.as_ref().unwrap())
                        .id(settings_id())
                        .open_memory(None::<egui::SetOpenCommand>)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| ui.label("Inside the menu"));
                    if reopen {
                        egui::Popup::open_id(ui.ctx(), settings_id());
                    }
                },
                SettingsTab::General,
            );
        harness.run();
        let open = |harness: &Harness<'_, SettingsTab>| harness.query_by_label("Inside the menu").is_some();
        assert!(!open(&harness));

        harness.get_by_label("Audio button").click();
        harness.run();
        assert!(open(&harness), "the button didn't open the menu");
        assert_eq!(*harness.state(), SettingsTab::Audio);

        harness.get_by_label("Gear").click();
        harness.run();
        assert!(open(&harness), "moving to another tab closed the menu");
        assert_eq!(*harness.state(), SettingsTab::General);

        harness.get_by_label("Gear").click();
        harness.run();
        assert!(!open(&harness), "the lit button didn't close the menu");
    }

    /// The menu's painted widgets still say what they are to assistive technology: an open
    /// settings menu's tabs and track rows expose their labels and their selected state through
    /// AccessKit, and an AccessKit click still picks one, even though none of them is
    /// keyboard-focusable (the player's keys are `keys.rs`'s, not egui's).
    #[test]
    fn an_open_menu_exposes_its_tabs_and_rows() {
        use egui::accesskit::{Role, Toggled};
        use egui_kittest::Harness;
        use egui_kittest::kittest::{NodeT as _, Queryable as _};

        struct Menu {
            tab: SettingsTab,
            track: usize,
        }

        let mut harness = Harness::builder()
            .with_size(egui::vec2(480., 320.))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                egui_material_icons::initialize(ctx);
                crate::theme::apply(ctx, &crate::config::Config::default());
            })
            .build_ui_state(
                |ui, menu: &mut Menu| {
                    let trigger = menu_button(ui, ICON_SETTINGS, "Playback settings", true);
                    if trigger.clicked() {
                        // As the player's own triggers do: a popup remembered by id is toggled
                        // by the page rather than by `Popup::menu`'s click handling.
                        toggle_menu(ui.ctx(), settings_id());
                    }
                    egui::Popup::menu(&trigger)
                        .id(settings_id())
                        .open_memory(None::<egui::SetOpenCommand>)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .width(SETTINGS_W + 24.)
                        .frame(popup::over_video_frame(12))
                        .show(|ui| {
                            ui.set_width(SETTINGS_W);
                            if let Some(choice) = settings_tabs(ui, &SettingsTab::ALL, menu.tab) {
                                menu.tab = choice;
                            }
                            let entry = Entry::new("English - AAC - Mono - Default").checked(menu.track == 0);
                            if popup::row(ui, &entry, true, false, crate::theme::over_video::ROW_HOVER).clicked() {
                                menu.track = 0;
                            }
                            let entry = Entry::new("Japanese - AAC - Mono").checked(menu.track == 1);
                            if popup::row(ui, &entry, true, false, crate::theme::over_video::ROW_HOVER).clicked() {
                                menu.track = 1;
                            }
                        });
                },
                Menu {
                    tab: SettingsTab::Audio,
                    track: 0,
                },
            );
        harness.step();

        // The trigger is a labelled button; its tooltip's key hint isn't part of the name.
        let trigger = harness.get_by_label("Playback settings");
        assert_eq!(trigger.accesskit_node().role(), Role::Button);
        trigger.click();
        // A frame per queued event (hover, press, release), then one for the menu to draw: its
        // AccessKit nodes are registered with its first full frame.
        harness.step();
        harness.step();

        // The open menu's tab bar: each tab's name, exactly one selected.
        let audio = harness.get_by_label("Audio");
        assert_eq!(audio.accesskit_node().role(), Role::Tab);
        assert_eq!(audio.accesskit_node().toggled(), Some(Toggled::True));
        assert_eq!(
            harness.get_by_label("Subtitles").accesskit_node().toggled(),
            Some(Toggled::False)
        );
        // Its track rows: the playing one checked, the others not.
        let english = harness.get_by_label("English - AAC - Mono - Default");
        assert_eq!(english.accesskit_node().role(), Role::RadioButton);
        assert_eq!(english.accesskit_node().toggled(), Some(Toggled::True));
        assert_eq!(
            harness.get_by_label("Japanese - AAC - Mono").accesskit_node().toggled(),
            Some(Toggled::False)
        );

        // An AccessKit click on a tab and then on a row still selects it, and the menu reports it.
        harness.get_by_label("Subtitles").click();
        harness.step();
        harness.step();
        assert_eq!(harness.state().tab, SettingsTab::Subtitles);
        assert_eq!(
            harness.get_by_label("Audio").accesskit_node().toggled(),
            Some(Toggled::False)
        );
        assert_eq!(
            harness.get_by_label("Subtitles").accesskit_node().toggled(),
            Some(Toggled::True)
        );
        harness.get_by_label("Japanese - AAC - Mono").click();
        harness.step();
        harness.step();
        assert_eq!(harness.state().track, 1);
        assert_eq!(
            harness
                .get_by_label("English - AAC - Mono - Default")
                .accesskit_node()
                .toggled(),
            Some(Toggled::False)
        );
        assert_eq!(
            harness.get_by_label("Japanese - AAC - Mono").accesskit_node().toggled(),
            Some(Toggled::True)
        );
    }

    /// The second subtitle is a row in the Subtitles tab, whose menu opens beside the settings
    /// popover: a pick there closes the second subtitle's list, not the settings menu.
    #[test]
    fn the_second_subtitles_menu_leaves_the_settings_menu_open() {
        use crate::playback::SubtitleChoice;
        use crate::tracks::Choice;
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;

        struct State {
            tab: SettingsTab,
            picked: Option<i32>,
        }

        let menu = super::SettingsMenu {
            adjustments: super::Adjustments::default(),
            in_group: false,
            casting: false,
            audio: None,
            subtitle: SubtitleChoice::Off,
            audio_choices: Vec::new(),
            subtitle_choices: Vec::new(),
            default_audio: None,
            default_subtitle: None,
            can_search: false,
            can_sync: false,
            info: false,
            sleep_offered: false,
            sleep: super::SleepChoice::Off,
            sleep_text: String::new(),
            secondary: None,
            secondary_choices: vec![
                Choice {
                    label: "Off".into(),
                    value: super::SUBTITLES_OFF,
                },
                Choice {
                    label: "Second - English".into(),
                    value: 3,
                },
            ],
            aspect: None,
            deinterlace: None,
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(480., 320.))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                egui_material_icons::initialize(ctx);
                crate::theme::apply(ctx, &crate::config::Config::default());
            })
            .build_ui_state(
                move |ui, state: &mut State| {
                    let trigger = menu_button(ui, ICON_SETTINGS, "Playback settings", true);
                    if trigger.clicked() {
                        toggle_menu(ui.ctx(), settings_id());
                    }
                    egui::Popup::menu(&trigger)
                        .id(settings_id())
                        .open_memory(None::<egui::SetOpenCommand>)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .width(SETTINGS_W + 24.)
                        .frame(popup::over_video_frame(12))
                        .show(|ui| {
                            ui.set_width(SETTINGS_W);
                            let choice = super::settings_body(ui, &menu, state.tab, true);
                            if let Some(picked) = choice.secondary {
                                state.picked = Some(picked);
                            }
                            ui.label("settings marker");
                        });
                },
                State {
                    tab: SettingsTab::Subtitles,
                    picked: None,
                },
            );
        harness.step();
        harness.get_by_label("Playback settings").click();
        harness.step();
        harness.step();
        // The row names the track showing, and opens the list of the ones that can.
        harness.get_by_label_contains("Second subtitle").click();
        harness.step();
        harness.step();
        harness.get_by_label("Second - English").click();
        harness.step();
        harness.step();
        assert_eq!(harness.state().picked, Some(3));
        // Both the pick and the settings menu itself are still there.
        assert!(harness.query_by_label("settings marker").is_some());
        assert!(harness.query_by_label("Second - English").is_none());
    }

    /// The popover hangs above its button. Switching from a short tab to a tall one, no frame
    /// draws it at the short tab's height, which would hang its tabs down over the button.
    #[test]
    fn a_taller_tab_never_hangs_the_menu_over_its_button() {
        use crate::playback::SubtitleChoice;
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;

        let menu = super::SettingsMenu {
            adjustments: super::Adjustments::default(),
            in_group: false,
            casting: true,
            audio: None,
            subtitle: SubtitleChoice::Off,
            audio_choices: Vec::new(),
            subtitle_choices: Vec::new(),
            default_audio: None,
            default_subtitle: None,
            can_search: false,
            can_sync: false,
            info: false,
            sleep_offered: true,
            sleep: super::SleepChoice::Off,
            sleep_text: "Off".into(),
            secondary: None,
            secondary_choices: Vec::new(),
            aspect: Some(super::Aspect::Fit),
            deinterlace: Some(false),
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(480., 600.))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                egui_material_icons::initialize(ctx);
                crate::theme::apply(ctx, &crate::config::Config::default());
            })
            .build_ui_state(
                move |ui, tab: &mut SettingsTab| {
                    ui.add_space(520.);
                    let trigger = menu_button(ui, ICON_SETTINGS, "Playback settings", true);
                    if trigger.clicked() {
                        toggle_menu(ui.ctx(), settings_id());
                    }
                    egui::Popup::menu(&trigger)
                        .id(settings_id())
                        .open_memory(None::<egui::SetOpenCommand>)
                        .align(egui::RectAlign::TOP_END)
                        .align_alternatives(&[])
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .width(SETTINGS_W + 24.)
                        .frame(popup::over_video_frame(12))
                        .show(|ui| super::settings_popover(ui, &menu, &SettingsTab::ALL, tab));
                },
                SettingsTab::Audio,
            );
        harness.step();
        harness.get_by_label("Playback settings").click();
        for _ in 0..4 {
            harness.step();
        }
        let button_top = harness.get_by_label("Playback settings").rect().top();
        let tabs_bottom = |harness: &Harness<'_, SettingsTab>| harness.get_by_label("General").rect().bottom();
        assert!(tabs_bottom(&harness) <= button_top);
        harness.get_by_label("General").click();
        for frame in 0..6 {
            harness.step();
            assert!(
                tabs_bottom(&harness) <= button_top,
                "frame {frame} hung the menu over its button"
            );
        }
        assert_eq!(*harness.state(), SettingsTab::General);
    }

    #[test]
    fn a_stepper_offers_its_reset_only_away_from_the_default() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable as _;

        let mut harness = Harness::builder()
            .with_size(egui::vec2(340., 60.))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .with_context_setup(egui_material_icons::initialize)
            .build_ui_state(
                |ui, delay: &mut f64| {
                    if let Some(step) = delay_stepper(ui, None, *delay) {
                        *delay = stepped_delay(*delay, step);
                    }
                },
                0.,
            );
        harness.step();
        assert!(harness.query_by_label("Reset delay").is_none());

        harness.get_by_label("Increase delay").click();
        harness.step();
        harness.step();
        assert!((*harness.state() - 0.1).abs() < 1e-9);

        // A step back lands a float's error off zero, which still counts as zero.
        harness.get_by_label("Decrease delay").click();
        harness.step();
        harness.step();
        assert!(harness.query_by_label("Reset delay").is_none());

        harness.get_by_label("Increase delay").click();
        harness.step();
        harness.step();
        harness.get_by_label("Reset delay").click();
        harness.step();
        harness.step();
        assert_eq!(*harness.state(), 0.);
    }

    #[test]
    fn the_sleep_timer_steps_from_off_through_the_minutes_to_the_end_of_the_item() {
        use super::SleepChoice::{EndOfItem, Minutes, Off};
        use crate::widgets::stepper::Step;

        assert_eq!(Off.stepped(Step::Up), Minutes(15));
        assert_eq!(Minutes(15).stepped(Step::Up), Minutes(30));
        assert_eq!(Minutes(60).stepped(Step::Up), EndOfItem);
        assert_eq!(EndOfItem.stepped(Step::Up), EndOfItem);
        assert_eq!(EndOfItem.stepped(Step::Down), Minutes(60));
        assert_eq!(Minutes(15).stepped(Step::Down), Off);
        assert_eq!(Off.stepped(Step::Down), Off);
        assert_eq!(Minutes(45).stepped(Step::Reset), Off);
    }

    /// The speed row's select opens the speeds over its box; a pick sets it and closes the list.
    #[test]
    fn the_speed_row_opens_its_speeds_over_its_box() {
        use crate::playback::SubtitleChoice;
        use egui::accesskit::{Role, Toggled};
        use egui_kittest::Harness;
        use egui_kittest::kittest::{NodeT as _, Queryable as _};

        let menu = super::SettingsMenu {
            adjustments: super::Adjustments::default(),
            in_group: false,
            casting: false,
            audio: None,
            subtitle: SubtitleChoice::Off,
            audio_choices: Vec::new(),
            subtitle_choices: Vec::new(),
            default_audio: None,
            default_subtitle: None,
            can_search: false,
            can_sync: false,
            info: false,
            sleep_offered: false,
            sleep: super::SleepChoice::Off,
            sleep_text: String::new(),
            secondary: None,
            secondary_choices: Vec::new(),
            aspect: None,
            deinterlace: None,
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(800., 400.))
            .allow_missing_glyphs()
            .with_accessibility_check(false)
            .build_ui_state(
                move |ui, adjustments: &mut super::Adjustments| {
                    let rect = egui::Rect::from_min_size(egui::pos2(420., 300.), egui::vec2(SETTINGS_W, 40.));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        super::speed_options(ui, &menu, adjustments, false);
                    });
                },
                super::Adjustments::default(),
            );
        harness.step();
        let row = harness.get_by_label("Speed");
        assert_eq!(row.accesskit_node().role(), Role::ComboBox);
        assert!(harness.query_by_label("1.5×").is_none());

        row.click();
        harness.step();
        harness.step();
        let normal = harness.get_by_label("1×");
        assert_eq!(normal.accesskit_node().toggled(), Some(Toggled::True));
        harness.get_by_label("1.5×").click();
        harness.step();
        harness.step();
        assert_eq!(harness.state().speed, 1.5);
        assert!(harness.query_by_label("1.5×").is_none(), "the list stayed open");
    }

    #[test]
    fn the_controls_are_up_on_the_players_first_frame() {
        // `new` reads the player's settings from the config, so it needs a directory of its own.
        let _config = crate::ui_tests::ConfigDir::new("player-first-frame");
        let page = PlayerPage::new();
        // The page opens with them up (and the timer running), so the first session shows them
        // on its first frame; the fade turns toward shown there.
        assert!(page.controls_visible);
        assert!(!page.controls_fade.shown(), "the fade starts on the first frame drawn");
    }

    // egui gives one line per notch, so these tests count notches.

    #[test]
    fn a_wheel_notch_is_one_volume_step() {
        let (pending, steps) = scroll_steps(0., 1.);
        assert_eq!(steps, 1);
        assert_eq!(pending, 0.);
    }

    #[test]
    fn one_egui_notch_is_one_volume_step() {
        // What egui-winit reports for a notch on X11, Windows and Wayland.
        let notch = wheel_notches(egui::MouseWheelUnit::Line, 1.);
        assert_eq!(notch, 1.);
        assert_eq!(scroll_steps(0., notch), (0., 1));
        // A macOS trackpad's 90 points are one notch too, and its smaller deltas add up.
        assert_eq!(wheel_notches(egui::MouseWheelUnit::Point, PIXELS_PER_NOTCH), 1.);
        assert_eq!(wheel_notches(egui::MouseWheelUnit::Point, PIXELS_PER_NOTCH / 2.), 0.5);
        assert_eq!(wheel_notches(egui::MouseWheelUnit::Page, 1.), 1.);
        assert_eq!(wheel_notches(egui::MouseWheelUnit::Line, -1.), -1.);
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
    }

    #[test]
    fn a_click_on_the_seek_bar_names_that_time() {
        let bar = egui::Rect::from_min_size(egui::pos2(10., 0.), egui::vec2(200., 20.));
        let duration = Duration::from_secs(100);
        assert_eq!(time_at(bar, duration, 10.), Duration::ZERO);
        assert_eq!(time_at(bar, duration, 110.), Duration::from_secs(50));
        assert_eq!(time_at(bar, duration, 210.), duration);
        // Dragged past either end: the first or last moment.
        assert_eq!(time_at(bar, duration, -50.), Duration::ZERO);
        assert_eq!(time_at(bar, duration, 999.), duration);
        assert_eq!(time_at(egui::Rect::NOTHING, duration, 10.), Duration::ZERO);
    }

    #[test]
    fn the_seek_and_volume_steps_are_the_ones_remote_control_uses() {
        assert_eq!(crate::playback::DEFAULT_SEEK_STEP, 10);
        assert_eq!(VOLUME_STEP, 5.);
    }
}
