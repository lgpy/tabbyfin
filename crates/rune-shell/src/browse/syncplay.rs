//! Watching together: the bar's button and its panel, with the server's groups or the group this
//! session is in.

use rune::El;

use crate::scene::Scene;
use crate::screens::State;

/// The button, which opens the panel. None while SyncPlay can't be used (offline).
pub fn button(_: &State, _: Scene) -> Option<El> {
    None
}
