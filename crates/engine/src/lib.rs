//! What a signed-in session does, whatever draws it: playback, the play queue, downloads,
//! SyncPlay, casting, remote control and the changes made from an item's menu.
//!
//! A shell owns one [`services::Services`] per session, calls [`services::Services::tick`] when
//! the [`wake::Wake`] it gave says there's something new, acts on the
//! [`services::AppEvent`]s it raised, and draws from its fields. Nothing here knows a UI
//! toolkit; what only one operating system has is behind [`platform::Platform`].

pub mod cast;
#[cfg(not(target_os = "android"))]
pub mod desktop;
pub mod downloads;
pub mod favorites;
pub mod history;
pub mod info;
pub mod item_actions;
pub mod item_menu;
pub mod item_page;
pub mod library;
pub mod live;
pub mod markers;
pub mod menus;
pub mod person;
pub mod picks;
pub mod platform;
pub mod playback;
pub mod playlists;
pub mod remote;
pub mod search;
pub mod services;
pub mod session;
pub mod simkl;
pub mod startup;
pub mod subtitles;
pub mod syncplay;
pub mod task;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod toast;
pub mod tracks;
pub mod update;
pub mod wake;

pub(crate) use tabbyfin_core::{config, local_queue, runtime, track_languages};
pub(crate) use tabbyfin_i18n as i18n;
