//! What plays, as the player page and the system's media controls show it, and what they ask.

use std::time::{Duration, Instant};

use jellyfin::RepeatMode;
use jellyfin::models::{BaseItemDto, BaseItemKind, TrickplayInfo};
use tabbyfin_core::config::{Config, SubtitleColor as ConfigSubtitleColor, SubtitleStyle as ConfigSubtitleStyle};
use tabbyfin_core::markers::Segment;
use tabbyfin_core::playback::{Aspect, PlayOptions, SleepTimer, SubtitleChoice};
use tabbyfin_core::trickplay::{locate, tile_rect, within_budget};
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_engine::services::Services;
use tabbyfin_engine::{markers, tracks};
use tabbyfin_i18n::item_text::{card_text, episode_label};
use tabbyfin_i18n::tr;

use super::cards::Card;
use super::pages::Track;
use super::subtitles::{SubtitleColor, SubtitleFrame};
use super::{LiveSession, millis};
use crate::error::BridgeError;

/// How far the position may be from where it would have run on to before the shell hears of it.
const DRIFT: Duration = Duration::from_millis(750);

#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct PlayRequest {
    pub item_id: String,
    /// Where to start; `None` starts at the beginning.
    pub start_ms: Option<u64>,
    pub source_id: Option<String>,
    pub audio: Option<i32>,
    /// -1 for none; `None` leaves it to the settings.
    pub subtitle: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Shape {
    Fit,
    Fill,
    Stretch,
    Widescreen,
    Standard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Sleep {
    Minutes { minutes: u32 },
    EndOfItem,
}

/// An intro, a recap or the like, to offer skipping.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Skip {
    /// The skip button's label.
    pub label: String,
    /// The notice's words after it skipped by itself.
    pub skipped_label: String,
    pub from_ms: u64,
    pub to_ms: u64,
}

/// The tile set of the playing version, for the seek bar's preview thumbnails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Trickplay {
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub thumbnail_count: u32,
    pub interval_ms: u64,
}

/// The sheet to fetch and the tile's rectangle in it, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct TrickplaySlot {
    pub sheet: u32,
    pub slot: u32,
    pub left_px: u32,
    pub top_px: u32,
    pub width_px: u32,
    pub height_px: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChapterMark {
    pub name: Option<String>,
    pub start_ms: u64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerState {
    pub item: Card,
    /// The item's own name, or an episode's name (the card names its series).
    pub title: String,
    /// An episode's series and number beside the title.
    pub aside: Option<String>,
    pub position_ms: u64,
    /// The position is the player's rather than a guess from before it opened.
    pub position_known: bool,
    pub duration_ms: Option<u64>,
    pub paused: bool,
    pub loading: bool,
    pub speed: f64,
    pub volume: f64,
    pub muted: bool,
    pub sources: Vec<Track>,
    /// Among `sources`.
    pub source: i32,
    pub audio_tracks: Vec<Track>,
    pub audio: Option<i32>,
    pub subtitle_tracks: Vec<Track>,
    pub subtitle: i32,
    pub second_subtitle_tracks: Vec<Track>,
    pub second_subtitle: i32,
    pub subtitle_delay: f64,
    pub audio_delay: f64,
    pub subtitle_scale: f64,
    pub subtitle_position: u8,
    pub shape: Shape,
    pub chapters: Vec<ChapterMark>,
    /// The chapter playing, for the clock.
    pub current_chapter: Option<String>,
    /// How many milliseconds have been buffered, once the player reported it.
    pub buffered_ms: Option<u64>,
    pub skip: Option<Skip>,
    /// A segment set to skip that starts now, skipped automatically; not in a group.
    pub auto_skip: Option<Skip>,
    /// The user's subtitle colour and frame, from the config.
    pub subtitle_color: SubtitleColor,
    pub subtitle_frame: SubtitleFrame,
    /// The clock opens showing the time left.
    pub show_remaining_time: bool,
    /// Offer going back to the start: it began here.
    pub resumed_from_ms: Option<u64>,
    pub next: Option<Card>,
    /// The next item's name for the up-next card.
    pub next_label: Option<String>,
    /// Where the up-next card comes up, as a time in the item.
    pub up_next_from_ms: Option<u64>,
    /// It's near enough its end to show what's next.
    pub show_next: bool,
    /// `next` starts by itself at the end.
    pub autoplays: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub previous_tip: Option<String>,
    pub next_tip: Option<String>,
    pub seek_step_seconds: f64,
    /// The playing version's trickplay tiles, when the server has any.
    pub trickplay: Option<Trickplay>,
    pub queue: Vec<Card>,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub sleep_left_ms: Option<u64>,
    pub sleep_at_end: bool,
    pub sleep_offered: bool,
    pub transcoding: bool,
}

impl PlayerState {
    pub(super) fn of(playing: &NowPlaying, services: &Services) -> Self {
        let playback = &services.playback;
        let client = playback.client();
        let (audio_tracks, subtitle_tracks) = tracks::track_choices(&playing.source);
        let chosen = match playing.subtitle {
            SubtitleChoice::Stream(index) => Some(index),
            SubtitleChoice::Auto | SubtitleChoice::Off => None,
        };
        let files = playing
            .is_transcoding()
            .then_some(playing.stream.subtitle_files.as_slice());
        let source = playing
            .versions
            .iter()
            .position(|version| version.id == playing.source.id);
        let (repeat, shuffle) = playback.modes();
        let (series, _) = card_text(&playing.item);
        let aside = (playing.item.kind == BaseItemKind::Episode).then(|| match episode_label(&playing.item) {
            label if label.is_empty() => series,
            label => format!("{series} · {label}"),
        });
        let title = playing.item.name.clone();
        let in_group = playing.group_item.is_some();
        let previous_tip = services
            .can_skip(false)
            .then(|| match (in_group, playing.previous.as_ref()) {
                (false, Some(previous)) => previous_tip(previous),
                _ => tr!("player-previous"),
            });
        let next_tip = services
            .can_skip(true)
            .then(|| match (in_group, playing.next.as_ref()) {
                (false, Some(next)) => next_tip(next),
                _ => tr!("player-next"),
            });
        let next_label = playing.next.as_ref().map(|next| {
            let (series, episode) = card_text(next);
            if next.kind == BaseItemKind::Episode {
                episode
            } else {
                series
            }
        });
        let config = Config::load();
        let (subtitle_color, subtitle_frame) = subtitle_look(config.subtitle_color, config.subtitle_style);
        let show_remaining_time = config.show_remaining_time.unwrap_or(false);
        Self {
            item: Card::of(client, &playing.item),
            title,
            aside,
            position_ms: millis(playing.position_now()),
            position_known: playing.position_known,
            duration_ms: playing.duration.map(millis),
            paused: playing.paused,
            loading: playing.loading,
            speed: playing.adjustments.speed,
            volume: playing.volume,
            muted: playing.muted,
            sources: (0..)
                .zip(&playing.versions)
                .map(|(index, version)| Track {
                    index,
                    label: version.name.clone(),
                    detail: None,
                })
                .collect(),
            source: source.unwrap_or(0) as i32,
            audio_tracks: Track::all(&playing.source, audio_tracks),
            audio: playing.audio,
            subtitle_tracks: Track::all(&playing.source, subtitle_tracks),
            subtitle: chosen.unwrap_or(tracks::SUBTITLES_OFF),
            second_subtitle_tracks: Track::all(
                &playing.source,
                tracks::secondary_choices(&playing.source, files, chosen),
            ),
            second_subtitle: playing.secondary_subtitle.unwrap_or(tracks::SUBTITLES_OFF),
            subtitle_delay: playing.adjustments.subtitle_delay,
            audio_delay: playing.adjustments.audio_delay,
            subtitle_scale: playing.adjustments.subtitle_scale,
            subtitle_position: playing.adjustments.subtitle_position,
            shape: match playing.aspect {
                Aspect::Fit => Shape::Fit,
                Aspect::Fill => Shape::Fill,
                Aspect::Stretch => Shape::Stretch,
                Aspect::Widescreen => Shape::Widescreen,
                Aspect::Standard => Shape::Standard,
            },
            chapters: playing
                .chapters
                .iter()
                .map(|chapter| ChapterMark {
                    name: chapter.name.clone(),
                    start_ms: millis(chapter.start),
                })
                .collect(),
            current_chapter: markers::current_chapter(&playing.chapters, playing.position)
                .and_then(|chapter| chapter.name.clone()),
            buffered_ms: playing
                .player_stats
                .as_ref()
                .and_then(|stats| stats.buffered)
                .filter(|&buffered| buffered > 0.)
                .map(|buffered| (buffered * 1000.).round() as u64),
            skip: playing.skippable().map(skip_of),
            auto_skip: if in_group {
                None
            } else {
                playing.auto_skippable().map(skip_of)
            },
            subtitle_color,
            subtitle_frame,
            show_remaining_time,
            resumed_from_ms: playing.resume_prompt().map(millis),
            next: playing.next.as_ref().map(|next| Card::of(client, next)),
            next_label,
            up_next_from_ms: playing.up_next_from().map(millis),
            show_next: playing.show_up_next(),
            autoplays: playing.autoplays(),
            can_previous: services.can_skip(false),
            can_next: services.can_skip(true),
            previous_tip,
            next_tip,
            seek_step_seconds: services.playback.seek_step(),
            trickplay: trickplay_of(playing),
            queue: playback.queued().map(|item| Card::of(client, item)).collect(),
            repeat: match repeat {
                RepeatMode::RepeatNone => Repeat::Off,
                RepeatMode::RepeatAll => Repeat::All,
                RepeatMode::RepeatOne => Repeat::One,
            },
            shuffle,
            // In whole minutes: it's told again when that changes.
            sleep_left_ms: playback.sleep_left().map(|left| millis(left).div_ceil(60_000) * 60_000),
            sleep_at_end: matches!(playback.sleep(), Some(SleepTimer::EndOfItem(_))),
            sleep_offered: services.sleep_timer_offered(),
            transcoding: playing.is_transcoding(),
        }
    }

    /// Whether the shell has something to hear, `since` after it heard `told`: more than the
    /// position running on by itself.
    pub(super) fn news_since(&self, told: &Self, since: Duration) -> bool {
        let running = !told.paused && !told.loading;
        let ran = if running {
            since.mul_f64(told.speed.max(0.0))
        } else {
            Duration::ZERO
        };
        let expected = told.position_ms.saturating_add(millis(ran));
        // Paused, it only moves when it's sent somewhere, however near.
        let drift = if told.paused && !told.loading {
            Duration::ZERO
        } else {
            DRIFT
        };
        if self.position_ms.abs_diff(expected) > millis(drift) {
            return true;
        }
        let same_time = Self {
            position_ms: told.position_ms,
            ..self.clone()
        };
        same_time != *told
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PlayerCommand {
    TogglePause,
    SetPaused {
        paused: bool,
    },
    SeekTo {
        position_ms: u64,
    },
    SeekBy {
        seconds: f64,
    },
    Next,
    Previous,
    StartOver,
    Stop,
    SetAudio {
        index: i32,
    },
    /// -1 for none.
    SetSubtitle {
        index: i32,
    },
    /// -1 for none.
    SetSecondSubtitle {
        index: i32,
    },
    /// By its place in [`PlayerState::sources`].
    SetSource {
        index: i32,
    },
    SetSpeed {
        speed: f64,
    },
    SetVolume {
        volume: f64,
    },
    SetSubtitleDelay {
        seconds: f64,
    },
    SetAudioDelay {
        seconds: f64,
    },
    SetSubtitleScale {
        scale: f64,
    },
    SetSubtitlePosition {
        percent: u8,
    },
    SetShape {
        shape: Shape,
    },
    SetRepeat {
        repeat: Repeat,
    },
    SetShuffle {
        on: bool,
    },
    SetSleep {
        sleep: Option<Sleep>,
    },
    /// Doesn't play what's next at the end.
    CancelNext,
    /// Plays what's queued at `index` now.
    QueueJump {
        index: u32,
    },
    QueueRemove {
        index: u32,
    },
    QueueMove {
        index: u32,
        by: i32,
    },
    QueueClear,
}

#[uniffi::export]
impl LiveSession {
    pub async fn play(&self, request: PlayRequest) -> Result<(), BridgeError> {
        let item = self.item(&request.item_id).await?;
        let options = PlayOptions {
            start: request.start_ms.map(Duration::from_millis),
            media_source_id: request.source_id,
            audio_stream_index: request.audio,
            subtitle: subtitle(request.subtitle),
            ..PlayOptions::default()
        };
        self.act(move |services| services.play(&item, options));
        Ok(())
    }

    /// Plays these one after the other.
    pub async fn play_all(&self, item_ids: Vec<String>) -> Result<(), BridgeError> {
        let mut items = Vec::with_capacity(item_ids.len());
        for id in item_ids {
            items.push(self.item(&id).await?);
        }
        self.act(move |services| services.play_all(items));
        Ok(())
    }

    pub fn player(&self, command: PlayerCommand) {
        self.act(move |services| carry_out(services, command));
    }

    /// Cycles the picture to the next aspect mode.
    pub fn next_shape(&self) {
        self.act(|services| {
            if let Some(aspect) = services.playback.now_playing().map(|playing| playing.aspect.next()) {
                services.set_aspect(aspect);
            }
        });
    }

    /// Which trickplay sheet and tile the preview at `position_ms` shows, if the playing
    /// version has tiles that fit the shell's budget.
    pub async fn trickplay_slot(&self, position_ms: u64) -> Result<Option<TrickplaySlot>, BridgeError> {
        let info = self
            .see(|services| playing_trickplay(services).map(|(info, _, _)| info))
            .await?;
        Ok(info.and_then(|info| trickplay_slot_for(&info, position_ms)))
    }

    /// The JPEG sheet `sheet` of the playing version's trickplay tiles. Empty when the version
    /// has none or its sheets are over the budget.
    pub async fn trickplay_sheet(&self, sheet: u32) -> Result<Vec<u8>, BridgeError> {
        let Some((info, item_id, source_id)) = self.see(|services| playing_trickplay(services)).await? else {
            return Ok(Vec::new());
        };
        if info.width == 0 || info.thumbnail_count == 0 || !within_budget(&info) {
            return Ok(Vec::new());
        }
        let client = self.client.clone();
        self.ask(async move { client.trickplay_sheet(&item_id, &source_id, info.width, sheet).await })
            .await
    }
}

/// The trickplay tile set of the playing version: the narrowest, shown small.
fn trickplay_of(playing: &NowPlaying) -> Option<Trickplay> {
    let info = playing
        .trickplay
        .get(&playing.source.id)?
        .values()
        .min_by_key(|info| (info.width, info.height))?;
    Some(Trickplay {
        width: info.width,
        height: info.height,
        tile_width: info.tile_width,
        tile_height: info.tile_height,
        thumbnail_count: info.thumbnail_count,
        interval_ms: u64::from(info.interval),
    })
}

/// The playing item's trickplay tiles, its item id and its source id.
fn playing_trickplay(services: &Services) -> Option<(TrickplayInfo, String, String)> {
    let playing = services.playback.now_playing()?;
    let info = *playing
        .trickplay
        .get(&playing.source.id)?
        .values()
        .min_by_key(|info| (info.width, info.height))?;
    Some((info, playing.item.id.clone(), playing.source.id.clone()))
}

/// The sheet and tile rect `position_ms` lands on, when the metadata's sheets fit the budget.
fn trickplay_slot_for(info: &TrickplayInfo, position_ms: u64) -> Option<TrickplaySlot> {
    if !within_budget(info) {
        return None;
    }
    let (sheet, slot) = locate(info, Duration::from_millis(position_ms))?;
    let slot = u32::try_from(slot).ok()?;
    let (left_px, top_px, width_px, height_px) = tile_rect(info, slot)?;
    Some(TrickplaySlot {
        sheet,
        slot,
        left_px,
        top_px,
        width_px,
        height_px,
    })
}

/// The subtitle colour and frame the config asks for.
fn subtitle_look(
    color: Option<ConfigSubtitleColor>,
    style: Option<ConfigSubtitleStyle>,
) -> (SubtitleColor, SubtitleFrame) {
    let color = match color.unwrap_or_default() {
        ConfigSubtitleColor::White => SubtitleColor::White,
        ConfigSubtitleColor::Yellow => SubtitleColor::Yellow,
    };
    let frame = match style.unwrap_or_default() {
        ConfigSubtitleStyle::Outline => SubtitleFrame::Outline,
        ConfigSubtitleStyle::Box => SubtitleFrame::Box,
    };
    (color, frame)
}

fn skip_of(segment: Segment) -> Skip {
    Skip {
        label: markers::skip_label(segment.kind),
        skipped_label: markers::skipped_label(segment.kind),
        from_ms: millis(segment.start),
        to_ms: millis(segment.end),
    }
}

fn previous_tip(item: &BaseItemDto) -> String {
    match item.kind {
        BaseItemKind::Episode => tr!("player-previous-episode"),
        BaseItemKind::Movie => tr!("player-previous-movie"),
        _ => tr!("player-previous"),
    }
}

fn next_tip(item: &BaseItemDto) -> String {
    match item.kind {
        BaseItemKind::Episode => tr!("player-next-episode"),
        BaseItemKind::Movie => tr!("player-next-movie"),
        _ => tr!("player-next"),
    }
}

fn subtitle(index: Option<i32>) -> SubtitleChoice {
    match index {
        None => SubtitleChoice::Auto,
        Some(tracks::SUBTITLES_OFF) => SubtitleChoice::Off,
        Some(index) => SubtitleChoice::Stream(index),
    }
}

fn carry_out(services: &mut Services, command: PlayerCommand) {
    match command {
        PlayerCommand::TogglePause => services.control(UiCommand::TogglePause),
        PlayerCommand::SetPaused { paused } => services.control(UiCommand::SetPause(paused)),
        PlayerCommand::SeekTo { position_ms } => {
            services.control(UiCommand::SeekTo(Duration::from_millis(position_ms)));
        }
        PlayerCommand::SeekBy { seconds } => services.control(UiCommand::SeekBy(seconds)),
        PlayerCommand::Next => services.play_next(),
        PlayerCommand::Previous => services.play_previous(),
        PlayerCommand::StartOver => services.start_over(),
        PlayerCommand::Stop => services.stop_playback(),
        PlayerCommand::SetAudio { index } => services.change_audio(index),
        PlayerCommand::SetSubtitle { index } => services.change_subtitle(subtitle(Some(index))),
        PlayerCommand::SetSecondSubtitle { index } => {
            services.change_secondary_subtitle((index != tracks::SUBTITLES_OFF).then_some(index));
        }
        PlayerCommand::SetSource { index } => {
            let version = services.playback.now_playing().and_then(|playing| {
                let version = playing.versions.get(usize::try_from(index).ok()?)?;
                Some((version.id.clone(), playing.position_now()))
            });
            if let Some((id, position)) = version {
                services.reload(PlayOptions {
                    start: Some(position),
                    media_source_id: Some(id),
                    ..PlayOptions::default()
                });
            }
        }
        PlayerCommand::SetSpeed { speed } => services.control(UiCommand::SetSpeed(speed)),
        PlayerCommand::SetVolume { volume } => services.control(UiCommand::SetVolume(volume)),
        PlayerCommand::SetSubtitleDelay { seconds } => services.control(UiCommand::SetSubtitleDelay(seconds)),
        PlayerCommand::SetAudioDelay { seconds } => services.control(UiCommand::SetAudioDelay(seconds)),
        PlayerCommand::SetSubtitleScale { scale } => {
            services.control(UiCommand::SetSubtitleScale(scale));
            services.playback.set_subtitle_scale(scale);
            Config::update_store(|config| config.subtitle_scale = Some(scale));
        }
        PlayerCommand::SetSubtitlePosition { percent } => {
            services.control(UiCommand::SetSubtitlePosition(percent));
            services.playback.set_subtitle_position(percent);
            Config::update_store(|config| config.subtitle_position = Some(percent));
        }
        PlayerCommand::SetShape { shape } => services.set_aspect(match shape {
            Shape::Fit => Aspect::Fit,
            Shape::Fill => Aspect::Fill,
            Shape::Stretch => Aspect::Stretch,
            Shape::Widescreen => Aspect::Widescreen,
            Shape::Standard => Aspect::Standard,
        }),
        PlayerCommand::SetRepeat { repeat } => services.set_repeat(match repeat {
            Repeat::Off => RepeatMode::RepeatNone,
            Repeat::All => RepeatMode::RepeatAll,
            Repeat::One => RepeatMode::RepeatOne,
        }),
        PlayerCommand::SetShuffle { on } => services.set_shuffle(on),
        PlayerCommand::SetSleep { sleep } => {
            let playing = services.playback.now_playing().map(|playing| playing.item.id.clone());
            services.playback.set_sleep(match sleep {
                Some(Sleep::Minutes { minutes }) => Some(SleepTimer::In(
                    Instant::now() + Duration::from_secs(u64::from(minutes) * 60),
                )),
                Some(Sleep::EndOfItem) => playing.map(SleepTimer::EndOfItem),
                None => None,
            });
        }
        PlayerCommand::CancelNext => {
            if let Some(playing) = services.playback.now_playing_mut() {
                playing.next_cancelled = true;
            }
        }
        PlayerCommand::QueueJump { index } => services.queue_jump(index as usize),
        PlayerCommand::QueueRemove { index } => services.queue_remove(index as usize),
        PlayerCommand::QueueMove { index, by } => {
            services.queue_move(index as usize, by as isize);
        }
        PlayerCommand::QueueClear => services.playback.clear_queue(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> TrickplayInfo {
        TrickplayInfo {
            width: 320,
            height: 180,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count: 250,
            interval: 10_000,
        }
    }

    #[test]
    fn a_trickplay_slot_names_its_sheet_and_pixel_rectangle() {
        let info = info();
        assert_eq!(
            trickplay_slot_for(&info, 0),
            Some(TrickplaySlot {
                sheet: 0,
                slot: 0,
                left_px: 0,
                top_px: 0,
                width_px: 320,
                height_px: 180,
            })
        );
        assert_eq!(
            trickplay_slot_for(&info, 1_000_000),
            Some(TrickplaySlot {
                sheet: 1,
                slot: 0,
                left_px: 0,
                top_px: 0,
                width_px: 320,
                height_px: 180,
            })
        );
        assert_eq!(
            trickplay_slot_for(&info, 2_345_000),
            Some(TrickplaySlot {
                sheet: 2,
                slot: 34,
                left_px: 1280,
                top_px: 540,
                width_px: 320,
                height_px: 180,
            })
        );
        // Past the last thumbnail: the last one.
        let last = trickplay_slot_for(&info, 99_999_000).expect("the last tile");
        assert_eq!((last.sheet, last.slot), (2, 49));
    }

    #[test]
    fn trickplay_slots_refuse_broken_or_oversized_sheets() {
        let mut no_interval = info();
        no_interval.interval = 0;
        assert_eq!(trickplay_slot_for(&no_interval, 5_000), None);
        let mut no_grid = info();
        no_grid.tile_width = 0;
        assert_eq!(trickplay_slot_for(&no_grid, 5_000), None);
        let huge = TrickplayInfo {
            width: 8192,
            height: 8192,
            tile_width: 10,
            tile_height: 10,
            thumbnail_count: 100,
            interval: 10_000,
        };
        assert_eq!(
            trickplay_slot_for(&huge, 5_000),
            None,
            "a sheet over the decoded-memory budget is never fetched"
        );
    }

    #[test]
    fn the_subtitle_look_maps_the_config_and_defaults() {
        assert_eq!(
            subtitle_look(None, None),
            (SubtitleColor::White, SubtitleFrame::Outline)
        );
        assert_eq!(
            subtitle_look(Some(ConfigSubtitleColor::Yellow), Some(ConfigSubtitleStyle::Box)),
            (SubtitleColor::Yellow, SubtitleFrame::Box)
        );
        assert_eq!(
            subtitle_look(Some(ConfigSubtitleColor::White), Some(ConfigSubtitleStyle::Box)),
            (SubtitleColor::White, SubtitleFrame::Box)
        );
    }
}
