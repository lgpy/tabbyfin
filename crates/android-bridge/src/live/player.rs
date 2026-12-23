//! What plays, as the player page and the system's media controls show it, and what they ask.

use std::time::{Duration, Instant};

use jellyfin::RepeatMode;
use tabbyfin_core::config::Config;
use tabbyfin_core::playback::{Aspect, PlayOptions, SleepTimer, SubtitleChoice};
use tabbyfin_engine::playback::{NowPlaying, UiCommand};
use tabbyfin_engine::services::Services;
use tabbyfin_engine::{markers, tracks};

use super::cards::Card;
use super::pages::Track;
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
    pub label: String,
    pub to_ms: u64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChapterMark {
    pub name: Option<String>,
    pub start_ms: u64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PlayerState {
    pub item: Card,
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
    pub skip: Option<Skip>,
    /// Offer going back to the start: it began here.
    pub resumed_from_ms: Option<u64>,
    pub next: Option<Card>,
    /// It's near enough its end to show what's next.
    pub show_next: bool,
    /// `next` starts by itself at the end.
    pub autoplays: bool,
    pub can_previous: bool,
    pub can_next: bool,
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
        Self {
            item: Card::of(client, &playing.item),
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
                })
                .collect(),
            source: source.unwrap_or(0) as i32,
            audio_tracks: Track::all(audio_tracks),
            audio: playing.audio,
            subtitle_tracks: Track::all(subtitle_tracks),
            subtitle: chosen.unwrap_or(tracks::SUBTITLES_OFF),
            second_subtitle_tracks: Track::all(tracks::secondary_choices(&playing.source, files, chosen)),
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
            skip: playing.skippable().map(|segment| Skip {
                label: markers::skip_label(segment.kind),
                to_ms: millis(segment.end),
            }),
            resumed_from_ms: playing.resume_prompt().map(millis),
            next: playing.next.as_ref().map(|next| Card::of(client, next)),
            show_next: playing.show_up_next(),
            autoplays: playing.autoplays(),
            can_previous: services.can_skip(false),
            can_next: services.can_skip(true),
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
        if self.position_ms.abs_diff(expected) > millis(DRIFT) {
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
