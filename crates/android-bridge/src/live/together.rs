//! Casting and watching together, as the shell shows and changes them.

use std::time::{Duration, Instant};

use jellyfin::models::MediaStreamType;
use jellyfin::{Client, GroupState, RepeatMode, ShuffleMode};
use tabbyfin_core::playback::{PlayOptions, SubtitleChoice};
use tabbyfin_engine::cast::{Casting, Device, cast_button_label, cast_meta, cast_title, thumbnail};
use tabbyfin_engine::markers;
use tabbyfin_engine::playback::UiCommand;
use tabbyfin_engine::services::Services;
use tabbyfin_engine::syncplay::{StatusTone as EngineTone, group_status, new_group_name, people};
use tabbyfin_engine::tracks;
use tabbyfin_i18n::tr;

use super::{LiveSession, millis};
use crate::error::BridgeError;

/// How far the TV's position may be from where it would have run on to before the shell hears of
/// it.
const DRIFT_MS: u64 = 750;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Tone {
    Success,
    Warning,
    Muted,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StatusNote {
    pub text: String,
    pub tone: Tone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CastDeviceIcon {
    Tv,
    Group,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CastDevice {
    pub id: String,
    pub name: String,
    /// What the row says at its end: the model, "Group", "Casting"...
    pub detail: String,
    /// What a screen reader says for the row.
    pub label: String,
    pub icon: CastDeviceIcon,
    pub in_use: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CastChapter {
    pub name: String,
    pub start_ms: u64,
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CastTrack {
    pub index: i32,
    pub label: String,
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CastVersion {
    pub id: String,
    pub name: String,
    pub chosen: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SeekIcon {
    Five,
    Ten,
    Thirty,
    Fast,
}

/// What the TV plays, for the cast panel's card, the now-casting bar and the remote.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CastNow {
    pub title: String,
    pub meta: String,
    pub thumbnail: Option<String>,
    pub backdrop: Option<String>,
    pub blur_hash: Option<String>,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub paused: bool,
    pub playing: bool,
    pub can_seek: bool,
    pub volume: f64,
    pub muted: bool,
    pub device: String,
    /// "Reconnecting to <TV>…" or the TV's name, for the remote's top pill.
    pub device_text: String,
    pub reconnecting: bool,
    pub audio_label: Option<String>,
    pub subtitle_label: Option<String>,
    /// The current chapter's name, or "Chapters".
    pub chapter_label: String,
    pub version_label: String,
    pub show_audio: bool,
    pub show_subtitles: bool,
    pub show_chapters: bool,
    pub show_version: bool,
    pub audio_choices: Vec<CastTrack>,
    pub subtitle_choices: Vec<CastTrack>,
    pub chapters: Vec<CastChapter>,
    pub versions: Vec<CastVersion>,
    pub seek_step_ms: u64,
    pub seek_icon: SeekIcon,
    pub seek_back_label: String,
    pub seek_forward_label: String,
    /// The bar's second line: "on <TV>" or "Reconnecting to <TV>…".
    pub place: String,
    /// What the bar and the panel's card say to a screen reader.
    pub bar_label: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CastState {
    /// The cast button is there (online, with a device found or a cast under way).
    pub visible: bool,
    pub casting: bool,
    pub connected: bool,
    pub reconnecting: bool,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    /// The button's label to a screen reader.
    pub label: String,
    pub enabled: bool,
    pub status: Option<StatusNote>,
    pub devices: Vec<CastDevice>,
    pub now: Option<CastNow>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum QueueRepeat {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupMember {
    pub name: String,
    /// "you" on the signed-in user's row.
    pub aside: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QueueEntry {
    pub id: String,
    pub name: String,
    pub playing: bool,
    pub can_up: bool,
    pub can_down: bool,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupQueue {
    pub entries: Vec<QueueEntry>,
    pub shuffle: bool,
    pub shuffle_label: String,
    pub repeat: QueueRepeat,
    pub repeat_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupView {
    pub title: String,
    pub status: StatusNote,
    /// "Watching · 2".
    pub members_title: String,
    pub members: Vec<GroupMember>,
    pub queue: Option<GroupQueue>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupSummary {
    pub id: String,
    pub name: String,
    pub avatars: Vec<String>,
    pub subtitle: String,
    pub label: String,
    pub status: StatusNote,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncPlayState {
    pub in_group: bool,
    pub group: Option<GroupView>,
    pub groups: Vec<GroupSummary>,
    /// The listing failed, in words; the sheet offers Retry.
    pub groups_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Together {
    /// Offline there is no casting and no watching together.
    pub online: bool,
    pub cast: CastState,
    pub syncplay: SyncPlayState,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum CastCommand {
    TogglePause,
    SeekTo {
        position_ms: u64,
    },
    SeekBy {
        seconds: f64,
    },
    Previous,
    Next,
    SetVolume {
        volume: f64,
    },
    SetMuted {
        muted: bool,
    },
    ToggleMute,
    SetAudio {
        index: i32,
    },
    /// -1 for none.
    SetSubtitle {
        index: i32,
    },
    SetVersion {
        source_id: String,
    },
}

/// What the shell has heard of the cast and the group.
#[derive(Default)]
pub(super) struct Heard {
    seen: Option<(Together, Instant)>,
}

impl Heard {
    /// Whether something about them changed since this was last asked.
    pub(super) fn changed(&mut self, services: &Services) -> bool {
        let now = Instant::now();
        let snapshot = Together::of(services);
        let news = self
            .seen
            .as_ref()
            .is_some_and(|(seen, at)| differs(seen, &snapshot, now.saturating_duration_since(*at)));
        self.seen = Some((snapshot, now));
        news
    }
}

/// Whether `now` differs from `seen` in more than the position running on by itself.
fn differs(seen: &Together, now: &Together, elapsed: Duration) -> bool {
    if let (Some(older), Some(newer)) = (&seen.cast.now, &now.cast.now) {
        let expected = if older.playing && !older.paused {
            older.position_ms.saturating_add(millis(elapsed))
        } else {
            older.position_ms
        };
        if newer.position_ms.abs_diff(expected) > DRIFT_MS {
            return true;
        }
    }
    let mut comparable = now.clone();
    if let (Some(newer), Some(older)) = (comparable.cast.now.as_mut(), &seen.cast.now) {
        newer.position_ms = older.position_ms;
    }
    comparable != *seen
}

impl Together {
    pub(super) fn of(services: &Services) -> Self {
        Self {
            online: services.online,
            cast: cast_state(services),
            syncplay: syncplay_state(services),
        }
    }
}

fn cast_state(services: &Services) -> CastState {
    let session = services.cast.session.as_ref();
    let casting = session.is_some();
    let reconnecting = session.is_some_and(|session| session.reconnecting.is_some());
    let device_id = session.map(|session| session.device.id.clone());
    let device_name = session.map(|session| session.device.name.clone());
    let devices = services
        .cast
        .devices
        .iter()
        .map(|device| cast_device(device, device_id.as_deref(), reconnecting))
        .collect();
    let now = session.filter(|session| session.casting.has_item()).map(|session| {
        cast_now(
            &services.session.client,
            &session.casting,
            &session.device,
            reconnecting,
            services,
        )
    });
    let status = session.map(|_| StatusNote {
        text: if reconnecting {
            tr!("cast-status-reconnecting")
        } else {
            tr!("cast-status-casting")
        },
        tone: if reconnecting { Tone::Warning } else { Tone::Success },
    });
    CastState {
        visible: services.online && services.cast.has_devices(),
        casting,
        connected: session.is_some_and(|session| session.connected),
        reconnecting,
        device_id,
        device_name,
        label: cast_button_label(services),
        enabled: casting || !services.in_group(),
        status,
        devices,
        now,
    }
}

fn cast_device(device: &Device, in_use_id: Option<&str>, reconnecting: bool) -> CastDevice {
    let in_use = in_use_id == Some(device.id.as_str());
    let icon = if in_use {
        CastDeviceIcon::Connected
    } else if device.is_group() {
        CastDeviceIcon::Group
    } else {
        CastDeviceIcon::Tv
    };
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
    CastDevice {
        id: device.id.clone(),
        name: device.name.clone(),
        detail,
        label,
        icon,
        in_use,
    }
}

fn cast_now(client: &Client, casting: &Casting, device: &Device, reconnecting: bool, services: &Services) -> CastNow {
    let item = casting.item.as_ref();
    let position = casting.position();
    let title = cast_title(casting);
    let meta = item.map(cast_meta).unwrap_or_default();
    let thumb = item.and_then(thumbnail);
    let backdrop = item.and_then(|item| item.backdrop_image());
    let blur_hash = item.and_then(|item| {
        let request = backdrop.as_ref().or(thumb.as_ref())?;
        let tag = request.tag.as_deref()?;
        item.blur_hash(request.image_type, tag).map(str::to_owned)
    });
    let thumbnail = thumb.map(|request| client.image_url(&request.fill_width(480).quality(90)).to_string());
    let backdrop = backdrop.map(|request| client.image_url(&request.fill_width(1920).quality(90)).to_string());

    let sources = item.map(|item| item.media_sources.as_slice()).unwrap_or(&[]);
    let source = sources
        .iter()
        .find(|source| Some(&source.id) == casting.media_source_id.as_ref())
        .or_else(|| sources.first());
    let source_id = source.map(|source| source.id.as_str()).unwrap_or_default();
    let versions: Vec<CastVersion> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let number = index + 1;
            CastVersion {
                id: source.id.clone(),
                name: source
                    .name
                    .clone()
                    .unwrap_or_else(|| tr!("player-version-number", number = number)),
                chosen: source.id == source_id,
            }
        })
        .collect();
    let version_label = versions
        .iter()
        .find(|version| version.chosen)
        .map(|version| version.name.clone())
        .unwrap_or_else(|| tr!("player-version"));

    let subtitle = casting.subtitle_choice();
    let (audio_choices_all, subtitle_choices_all) = source.map(tracks::track_choices).unwrap_or_default();
    let default_audio = source.and_then(|source| source.default_audio_stream_index);
    let default_subtitle = source
        .and_then(|source| source.default_subtitle_stream_index)
        .filter(|&index| index >= 0);
    let subtitle_shown = match subtitle {
        SubtitleChoice::Stream(index) => Some(index),
        SubtitleChoice::Off => None,
        SubtitleChoice::Auto => default_subtitle,
    };
    let subtitle_chosen = subtitle_shown.unwrap_or(tracks::SUBTITLES_OFF);
    let audio_chosen = casting.audio.or(default_audio);
    let audio_label = audio_choices_all
        .iter()
        .find(|choice| Some(choice.value) == audio_chosen)
        .map(|choice| choice.label.clone())
        .or_else(|| audio_choices_all.first().map(|choice| choice.label.clone()));
    let subtitle_label = subtitle_choices_all
        .iter()
        .find(|choice| choice.value == subtitle_chosen)
        .map(|choice| choice.label.clone());
    let audio_choices: Vec<CastTrack> = audio_choices_all
        .into_iter()
        .map(|choice| CastTrack {
            index: choice.value,
            label: choice.label,
            chosen: Some(choice.value) == audio_chosen,
        })
        .collect();
    let subtitle_choices: Vec<CastTrack> = subtitle_choices_all
        .into_iter()
        .map(|choice| CastTrack {
            index: choice.value,
            label: choice.label,
            chosen: choice.value == subtitle_chosen,
        })
        .collect();
    let show_audio = source.map_or(0, |source| tracks::count(source, MediaStreamType::Audio)) > 1;
    let show_subtitles = source.map_or(0, |source| tracks::count(source, MediaStreamType::Subtitle)) > 0;

    let chapters_all = item.map(|item| markers::chapters(&item.chapters)).unwrap_or_default();
    let current_index = markers::current_chapter(&chapters_all, position).map(|chapter| chapter.index);
    let chapters: Vec<CastChapter> = chapters_all
        .iter()
        .map(|chapter| {
            let number = chapter.index + 1;
            CastChapter {
                name: chapter
                    .name
                    .clone()
                    .unwrap_or_else(|| tr!("player-chapter-number", number = number)),
                start_ms: millis(chapter.start),
                current: current_index == Some(chapter.index),
            }
        })
        .collect();
    let chapter_label = chapters_all
        .iter()
        .find(|chapter| current_index == Some(chapter.index))
        .and_then(|chapter| chapter.name.clone())
        .unwrap_or_else(|| tr!("player-chapters"));
    let show_chapters = chapters.len() >= 2;
    let show_version = versions.len() >= 2;

    let seek_step = services.playback.seek_step();
    let seek_icon = match seek_step.round() as u32 {
        5 => SeekIcon::Five,
        10 => SeekIcon::Ten,
        30 => SeekIcon::Thirty,
        _ => SeekIcon::Fast,
    };
    let device_text = if reconnecting {
        tr!("cast-bar-reconnecting", device = device.name.as_str())
    } else {
        device.name.clone()
    };
    let place = if reconnecting {
        tr!("cast-bar-reconnecting", device = device.name.as_str())
    } else {
        tr!("cast-bar-on", device = device.name.as_str())
    };
    let bar_label = if reconnecting {
        tr!(
            "cast-bar-label-reconnecting",
            name = title.as_str(),
            device = device.name.as_str()
        )
    } else {
        tr!(
            "cast-bar-label-on",
            name = title.as_str(),
            device = device.name.as_str()
        )
    };
    CastNow {
        title,
        meta,
        thumbnail,
        backdrop,
        blur_hash,
        position_ms: millis(position),
        duration_ms: casting.duration.map(millis),
        paused: casting.paused,
        playing: casting.playing,
        can_seek: casting.can_seek,
        volume: casting.volume,
        muted: casting.muted,
        device: device.name.clone(),
        device_text,
        reconnecting,
        audio_label,
        subtitle_label,
        chapter_label,
        version_label,
        show_audio,
        show_subtitles,
        show_chapters,
        show_version,
        audio_choices,
        subtitle_choices,
        chapters,
        versions,
        seek_step_ms: (seek_step * 1000.).round() as u64,
        seek_icon,
        seek_back_label: tr!("player-back-seconds", seconds = seek_step),
        seek_forward_label: tr!("player-forward-seconds", seconds = seek_step),
        place,
        bar_label,
    }
}

fn status_note(state: GroupState) -> StatusNote {
    let (text, tone) = group_status(state);
    StatusNote {
        text,
        tone: match tone {
            EngineTone::Success => Tone::Success,
            EngineTone::Warning => Tone::Warning,
            EngineTone::Muted => Tone::Muted,
        },
    }
}

fn group_summary(group: &jellyfin::GroupInfo) -> GroupSummary {
    let mut avatars = group.participants.clone();
    if avatars.is_empty() {
        avatars.push(group.group_name.clone());
    }
    let members = people(&group.participants);
    let status = status_note(group.state);
    GroupSummary {
        id: group.group_id.clone(),
        name: group.group_name.clone(),
        avatars,
        subtitle: tr!(
            "shell-group-subtitle",
            people = members.as_str(),
            status = status.text.as_str()
        ),
        label: tr!(
            "shell-syncplay-join-label",
            group = group.group_name.as_str(),
            people = members.as_str()
        ),
        status,
    }
}

fn group_queue(syncplay: &tabbyfin_engine::syncplay::SyncPlay) -> Option<GroupQueue> {
    let queue = syncplay.queue.as_ref().filter(|queue| !queue.playlist.is_empty())?;
    let last = queue.playlist.len() - 1;
    let entries = queue
        .playlist
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let name = syncplay
                .names
                .get(&entry.item_id)
                .cloned()
                .unwrap_or_else(|| "…".to_owned());
            let playing = queue.playing_item_index == index as i32;
            let label = if playing {
                tr!("shell-queue-playing", name = name.as_str())
            } else {
                name.clone()
            };
            QueueEntry {
                id: entry.playlist_item_id.clone(),
                name,
                playing,
                can_up: index > 0,
                can_down: index < last,
                label,
            }
        })
        .collect();
    let repeat = match queue.repeat_mode {
        RepeatMode::RepeatNone => QueueRepeat::Off,
        RepeatMode::RepeatAll => QueueRepeat::All,
        RepeatMode::RepeatOne => QueueRepeat::One,
    };
    let repeat_label = match repeat {
        QueueRepeat::Off => tr!("shell-queue-repeat-off"),
        QueueRepeat::All => tr!("shell-queue-repeat-all"),
        QueueRepeat::One => tr!("shell-queue-repeat-one"),
    };
    let shuffle = queue.shuffle_mode == ShuffleMode::Shuffle;
    let shuffle_label = if shuffle {
        tr!("shell-queue-shuffle-on")
    } else {
        tr!("shell-queue-shuffle-off")
    };
    Some(GroupQueue {
        entries,
        shuffle,
        shuffle_label,
        repeat,
        repeat_label,
    })
}

fn syncplay_state(services: &Services) -> SyncPlayState {
    let syncplay = &services.syncplay;
    let user = services.session.user.name.as_str();
    let group = syncplay.group.as_ref().map(|group| GroupView {
        title: group.group_name.clone(),
        status: status_note(group.state),
        members_title: tr!("shell-group-watching", count = group.participants.len().to_string()),
        members: group
            .participants
            .iter()
            .map(|name| GroupMember {
                name: name.clone(),
                aside: (name == user).then(|| tr!("shell-group-you")),
            })
            .collect(),
        queue: group_queue(syncplay),
    });
    SyncPlayState {
        in_group: syncplay.group.is_some(),
        group,
        groups: syncplay.groups.iter().map(group_summary).collect(),
        groups_error: syncplay
            .groups_error
            .as_ref()
            .map(|error| tr!("shell-syncplay-groups-error", message = error.as_str())),
    }
}

fn carry_out(services: &mut Services, command: CastCommand) {
    match command {
        CastCommand::TogglePause => services.control(UiCommand::TogglePause),
        CastCommand::SeekTo { position_ms } => {
            services.control(UiCommand::SeekTo(Duration::from_millis(position_ms)));
        }
        CastCommand::SeekBy { seconds } => services.control(UiCommand::SeekBy(seconds)),
        CastCommand::Previous => services.play_previous(),
        CastCommand::Next => services.play_next(),
        CastCommand::SetVolume { volume } => services.control(UiCommand::SetVolume(volume)),
        CastCommand::SetMuted { muted } => services.control(UiCommand::SetMute(muted)),
        CastCommand::ToggleMute => services.control(UiCommand::ToggleMute),
        CastCommand::SetAudio { index } => services.change_audio(index),
        CastCommand::SetSubtitle { index } => {
            let choice = if index == tracks::SUBTITLES_OFF {
                SubtitleChoice::Off
            } else {
                SubtitleChoice::Stream(index)
            };
            services.change_subtitle(choice);
        }
        CastCommand::SetVersion { source_id } => {
            services.reload(PlayOptions {
                media_source_id: Some(source_id),
                ..PlayOptions::default()
            });
        }
    }
}

#[uniffi::export]
impl LiveSession {
    /// The cast and the SyncPlay group as they are now, for the button, the sheets, the bar and
    /// the remote.
    pub async fn together(&self) -> Result<Together, BridgeError> {
        self.see(|services| Together::of(services)).await
    }

    pub fn cast_start(&self, device_id: String) {
        self.act(move |services| services.start_cast(&device_id));
    }

    pub fn cast_stop(&self) {
        self.act(|services| services.stop_cast());
    }

    pub fn cast_disconnect(&self) {
        self.act(|services| services.disconnect_cast());
    }

    pub fn cast_command(&self, command: CastCommand) {
        self.act(move |services| carry_out(services, command));
    }

    pub fn syncplay_refresh_groups(&self) {
        self.act(|services| services.syncplay.refresh_groups());
    }

    /// Joins a group. The caller asks first when casting: this stops the cast.
    pub fn syncplay_join(&self, group_id: String) {
        self.act(move |services| {
            if services.is_casting() {
                services.stop_cast();
            }
            services.syncplay.join(group_id);
        });
    }

    /// Starts a group named for the user. The caller asks first when casting: this stops the cast.
    pub fn syncplay_new_group(&self) {
        self.act(|services| {
            if services.is_casting() {
                services.stop_cast();
            }
            let name = new_group_name(&services.session);
            services.syncplay.create(name);
        });
    }

    pub fn syncplay_leave(&self) {
        self.act(|services| services.syncplay.leave());
    }

    pub fn syncplay_toggle_shuffle(&self) {
        self.act(|services| services.syncplay.toggle_shuffle());
    }

    pub fn syncplay_cycle_repeat(&self) {
        self.act(|services| services.syncplay.cycle_repeat());
    }

    pub fn syncplay_play_entry(&self, playlist_item_id: String) {
        self.act(move |services| services.syncplay.play_entry(playlist_item_id));
    }

    pub fn syncplay_move_entry(&self, playlist_item_id: String, by: i32) {
        self.act(move |services| services.syncplay.move_entry(playlist_item_id, by as isize));
    }

    pub fn syncplay_remove_entry(&self, playlist_item_id: String) {
        self.act(move |services| services.syncplay.remove_entry(playlist_item_id));
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::models::BaseItemDto;
    use jellyfin::{GroupInfo, GroupState, PlayQueue, QueueItem, RepeatMode};
    use serde_json::json;
    use tabbyfin_engine::cast::Device;
    use tabbyfin_engine::testing::{ConfigDir, FixtureServer, session};
    use tabbyfin_engine::wake::Wake;

    use super::*;

    fn services(name: &str) -> (ConfigDir, Services) {
        let config = ConfigDir::new(name);
        let server = FixtureServer::start();
        let loaded = session(&server);
        let wake = Wake::default();
        (config, Services::offline(loaded, &wake))
    }

    fn device(id: &str, name: &str) -> Device {
        Device {
            id: id.into(),
            name: name.into(),
            model: "Chromecast Ultra".into(),
            address: "127.0.0.1".parse().unwrap(),
            port: 8009,
            running_app: None,
        }
    }

    fn item() -> BaseItemDto {
        serde_json::from_value(json!({
            "Id": "episode",
            "Name": "Pilot",
            "Type": "Episode",
            "SeriesName": "Show",
            "ParentIndexNumber": 1,
            "IndexNumber": 2,
            "ProductionYear": 2020,
            "RunTimeTicks": 36_000_000_000_i64,
            "OfficialRating": "TV-14",
            "CommunityRating": 8.0,
            "ImageTags": {"Primary": "still-tag"},
            "BackdropImageTags": ["backdrop-tag"],
            "MediaSources": [{
                "Id": "source",
                "Name": "1080p",
                "DefaultAudioStreamIndex": 1,
                "DefaultSubtitleStreamIndex": 2,
                "MediaStreams": [
                    {"Index": 0, "Type": "Video"},
                    {"Index": 1, "Type": "Audio", "DisplayTitle": "English 5.1"},
                    {"Index": 2, "Type": "Subtitle", "DisplayTitle": "English"},
                    {"Index": 3, "Type": "Audio", "DisplayTitle": "Spanish"},
                    {"Index": 4, "Type": "Subtitle", "DisplayTitle": "Spanish"}
                ]
            }],
            "Chapters": [
                {"StartPositionTicks": 0, "Name": "Opening"},
                {"StartPositionTicks": 600_000_000_i64, "Name": null}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_cast_item_is_a_remote_with_tracks_chapters_and_clean_pictures() {
        let (_config, services) = services("bridge-together-cast-record");
        let casting = Casting {
            item_id: Some("episode".into()),
            name: "Pilot".into(),
            item: Some(item()),
            position: Duration::from_secs(30),
            position_at: None,
            duration: Some(Duration::from_secs(600)),
            paused: false,
            playing: true,
            can_seek: true,
            media_source_id: Some("source".into()),
            audio: Some(1),
            subtitle: Some(4),
            volume: 55.,
            muted: false,
            ..Casting::default()
        };
        let tv = device("tv", "Living Room");
        let now = cast_now(&services.session.client, &casting, &tv, false, &services);
        assert_eq!(now.title, "Pilot");
        assert_eq!(now.meta, "Show · S1:E2 · 2020 · 1h · TV-14 · ★ 8.0");
        assert_eq!(now.device, "Living Room");
        assert_eq!(now.device_text, "Living Room");
        assert_eq!(now.place, "on Living Room");
        assert_eq!(now.bar_label, "Pilot, on Living Room");
        assert_eq!(now.audio_label.as_deref(), Some("English 5.1"));
        assert_eq!(now.subtitle_label.as_deref(), Some("Spanish"));
        assert_eq!(now.audio_choices.len(), 2);
        assert!(
            now.audio_choices
                .iter()
                .any(|choice| choice.index == 1 && choice.chosen)
        );
        assert_eq!(now.subtitle_choices.len(), 3, "Off and the two subtitle tracks");
        assert!(
            now.subtitle_choices
                .iter()
                .any(|choice| choice.index == 4 && choice.chosen)
        );
        assert!(now.show_audio && now.show_subtitles && now.show_chapters);
        assert_eq!(now.chapters.len(), 2);
        assert_eq!(now.chapters[0].name, "Opening");
        assert_eq!(now.chapters[1].name, "Chapter 2");
        assert!(now.chapters[0].current);
        assert!(!now.chapters[1].current);
        assert_eq!(now.chapter_label, "Opening");
        assert_eq!(now.version_label, "1080p");
        assert_eq!(now.position_ms, 30_000);
        assert_eq!(now.duration_ms, Some(600_000));
        assert_eq!(now.seek_step_ms, 10_000);
        assert_eq!(now.seek_icon, SeekIcon::Ten);
        assert_eq!(now.seek_back_label, "Back 10 s (Left)");
        for url in [now.thumbnail.as_deref(), now.backdrop.as_deref()]
            .into_iter()
            .flatten()
        {
            assert!(
                !url.to_lowercase().contains("token"),
                "a picture carries no token: {url}"
            );
            assert!(
                !url.to_lowercase().contains("api_key"),
                "a picture carries no key: {url}"
            );
        }
        assert!(
            now.thumbnail
                .as_deref()
                .unwrap()
                .contains("/Items/episode/Images/Primary")
        );
        assert!(
            now.backdrop
                .as_deref()
                .unwrap()
                .contains("/Items/episode/Images/Backdrop")
        );

        let reconnecting = cast_now(&services.session.client, &casting, &tv, true, &services);
        assert_eq!(reconnecting.device_text, "Reconnecting to Living Room…");
        assert_eq!(reconnecting.place, "Reconnecting to Living Room…");
        assert_eq!(reconnecting.bar_label, "Pilot, reconnecting to Living Room");
    }

    #[test]
    fn devices_say_whether_they_run_jellyfin_or_are_in_use() {
        let mut tv = device("tv", "Living Room");
        let plain = cast_device(&tv, None, false);
        assert_eq!(plain.icon, CastDeviceIcon::Tv);
        assert_eq!(plain.detail, "Chromecast Ultra");
        assert_eq!(plain.label, "Cast to Living Room");
        assert!(!plain.in_use);

        tv.running_app = Some("Jellyfin".into());
        let receiver = cast_device(&tv, None, false);
        assert_eq!(receiver.detail, "Jellyfin is running");
        assert_eq!(receiver.label, "Reconnect to Living Room");

        let in_use = cast_device(&tv, Some("tv"), true);
        assert_eq!(in_use.icon, CastDeviceIcon::Connected);
        assert_eq!(in_use.detail, "Reconnecting");
        assert_eq!(in_use.label, "Living Room, casting");
        assert!(in_use.in_use);

        let mut group = device("group", "All TVs");
        group.model = "Google Cast Group".into();
        let group = cast_device(&group, None, false);
        assert_eq!(group.icon, CastDeviceIcon::Group);
        assert_eq!(group.detail, "Group");
    }

    #[test]
    fn a_group_shows_its_members_state_and_queue() {
        let (_config, mut services) = services("bridge-together-syncplay-record");
        services.session.user.name = "dev".into();
        services.syncplay.groups = vec![GroupInfo {
            group_id: "g1".into(),
            group_name: "Movie night".into(),
            state: GroupState::Waiting,
            participants: vec!["dev".into(), "ana".into()],
        }];
        let listed = syncplay_state(&services);
        assert!(!listed.in_group);
        let summary = &listed.groups[0];
        assert_eq!(summary.name, "Movie night");
        assert_eq!(summary.avatars, ["dev", "ana"]);
        assert_eq!(summary.subtitle, "dev and ana · Waiting for everyone");
        assert_eq!(summary.label, "Join Movie night, with dev and ana");
        assert_eq!(summary.status.tone, Tone::Warning);

        let queue = PlayQueue {
            reason: "NewPlaylist".into(),
            playlist: vec![
                QueueItem {
                    item_id: "a".into(),
                    playlist_item_id: "entry-a".into(),
                },
                QueueItem {
                    item_id: "b".into(),
                    playlist_item_id: "entry-b".into(),
                },
            ],
            playing_item_index: 0,
            start_position_ticks: Default::default(),
            is_playing: true,
            shuffle_mode: Default::default(),
            repeat_mode: RepeatMode::RepeatAll,
        };
        services.syncplay.join_for_test(queue, "entry-a");
        services.syncplay.names.insert("a".into(), "First".into());
        services.syncplay.group.as_mut().unwrap().participants = vec!["dev".into(), "ana".into()];
        services.syncplay.group.as_mut().unwrap().state = GroupState::Playing;
        let state = syncplay_state(&services);
        assert!(state.in_group);
        let group = state.group.unwrap();
        assert_eq!(group.title, "Movie night");
        assert_eq!(group.status.text, "Playing");
        assert_eq!(group.status.tone, Tone::Success);
        assert_eq!(group.members_title, "Watching · 2");
        assert_eq!(group.members[0].aside.as_deref(), Some("you"));
        assert_eq!(group.members[1].aside, None);
        let queue = group.queue.unwrap();
        assert_eq!(queue.repeat, QueueRepeat::All);
        assert_eq!(queue.repeat_label, "Repeating the queue");
        assert!(!queue.shuffle);
        assert_eq!(queue.shuffle_label, "Shuffle is off");
        assert_eq!(queue.entries.len(), 2);
        assert_eq!(queue.entries[0].name, "First");
        assert_eq!(queue.entries[0].label, "First, playing");
        assert!(queue.entries[0].playing && !queue.entries[0].can_up && queue.entries[0].can_down);
        assert_eq!(queue.entries[1].name, "…");
        assert!(!queue.entries[1].playing && queue.entries[1].can_up && !queue.entries[1].can_down);
    }

    #[test]
    fn the_heard_news_is_device_and_group_changes_not_every_tick() {
        let (_config, mut services) = services("bridge-together-heard");
        let mut heard = Heard::default();
        assert!(!heard.changed(&services), "the first look isn't news");
        assert!(!heard.changed(&services));

        services.cast.add_device(device("tv", "Living Room"));
        services.tick();
        assert!(heard.changed(&services), "a device found");
        assert!(!heard.changed(&services), "nothing else changed");

        let queue = PlayQueue {
            reason: "NewPlaylist".into(),
            playlist: vec![QueueItem {
                item_id: "a".into(),
                playlist_item_id: "entry-a".into(),
            }],
            playing_item_index: 0,
            start_position_ticks: Default::default(),
            is_playing: true,
            shuffle_mode: Default::default(),
            repeat_mode: RepeatMode::RepeatAll,
        };
        services.syncplay.join_for_test(queue, "entry-a");
        assert!(heard.changed(&services), "a group joined");
        assert!(!heard.changed(&services));
        services.syncplay.names.insert("a".into(), "First".into());
        assert!(heard.changed(&services), "the queue's name arrived");
        assert!(!heard.changed(&services));
        services.syncplay.groups_error = Some("offline".into());
        assert!(heard.changed(&services), "the listing failed");
        assert!(!heard.changed(&services));
    }

    fn cast_now_at(position_ms: u64) -> CastNow {
        CastNow {
            title: "Film".into(),
            meta: String::new(),
            thumbnail: None,
            backdrop: None,
            blur_hash: None,
            position_ms,
            duration_ms: Some(600_000),
            paused: false,
            playing: true,
            can_seek: true,
            volume: 50.,
            muted: false,
            device: "TV".into(),
            device_text: "TV".into(),
            reconnecting: false,
            audio_label: None,
            subtitle_label: None,
            chapter_label: "Chapters".into(),
            version_label: "Version".into(),
            show_audio: false,
            show_subtitles: false,
            show_chapters: false,
            show_version: false,
            audio_choices: Vec::new(),
            subtitle_choices: Vec::new(),
            chapters: Vec::new(),
            versions: Vec::new(),
            seek_step_ms: 10_000,
            seek_icon: SeekIcon::Ten,
            seek_back_label: "Back 10 s (Left)".into(),
            seek_forward_label: "Forward 10 s (Right)".into(),
            place: "on TV".into(),
            bar_label: "Film, on TV".into(),
        }
    }

    fn together_at(position_ms: u64) -> Together {
        Together {
            online: true,
            cast: CastState {
                visible: true,
                casting: true,
                connected: true,
                reconnecting: false,
                device_id: Some("tv".into()),
                device_name: Some("TV".into()),
                label: "Casting (cast to a TV)".into(),
                enabled: true,
                status: Some(StatusNote {
                    text: "Casting".into(),
                    tone: Tone::Success,
                }),
                devices: Vec::new(),
                now: Some(cast_now_at(position_ms)),
            },
            syncplay: SyncPlayState {
                in_group: false,
                group: None,
                groups: Vec::new(),
                groups_error: None,
            },
        }
    }

    #[test]
    fn running_position_is_no_news_but_a_seek_is() {
        let seen = together_at(30_000);
        assert!(!differs(&seen, &together_at(60_000), Duration::from_secs(30)));
        assert!(differs(&seen, &together_at(45_000), Duration::from_secs(30)));
        let mut paused = together_at(30_000);
        paused.cast.now.as_mut().unwrap().paused = true;
        assert!(differs(&seen, &paused, Duration::from_secs(1)));
    }
}
