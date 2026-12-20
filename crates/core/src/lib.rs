//! Domain logic shared by Tabbyfin's desktop and Android shells.
//!
//! This crate must stay independent of UI toolkits and player implementations. Shells inject
//! platform services and render the state and events exposed here.

pub mod local_queue;
mod shuffle;
pub mod track_languages;

pub use shuffle::shuffle;
