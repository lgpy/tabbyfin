//! The player page while casting: a remote for the TV.

use rune::El;

use super::PlayerPage;
use crate::scene::Scene;
use crate::screens::State;

impl PlayerPage {
    /// The controller, in the app's own theme, while something casts.
    pub(super) fn controller(&self, _: &State, _: Scene) -> Option<El> {
        None
    }
}
