//! Domain logic shared by Tabbyfin's desktop and Android shells.
//!
//! This crate must stay independent of UI toolkits and player implementations. Shells inject
//! platform services and render the state and events exposed here.

pub mod audio;
pub mod avatar;
pub mod browse;
pub mod cast;
pub mod config;
pub mod credentials;
pub mod downloads;
pub mod error;
pub mod hero;
pub mod home;
pub mod images;
pub mod item_menu;
pub mod language;
pub mod layout;
pub mod library;
pub mod library_menu;
pub mod library_query;
pub mod live;
pub mod local_queue;
pub mod markers;
pub mod person;
pub mod pip;
pub mod playback;
pub mod quick_connect;
pub mod remote;
pub mod request_slot;
pub mod runtime;
pub mod search;
pub mod server_probe;
pub mod session;
pub mod settings;
mod shuffle;
pub mod syncplay;
pub mod track_languages;
pub mod tracks;
pub mod trickplay;
pub mod update;

pub use audio::{AudioDevice, AudioSettings, Channels, MAX_VOLUME, Passthrough};
pub use credentials::{CredentialStore, Credentials};
pub use error::CoreError;
pub use language::Language;
pub use playback::Engine;
pub use request_slot::{RequestSlot, SlotOwner};
pub use shuffle::shuffle;
