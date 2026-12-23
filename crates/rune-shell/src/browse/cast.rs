//! Casting: the bar's button and its panel of TVs, and the bar over the pages while a cast goes
//! on. The player's controller for a cast is `player/cast.rs`.

use rune::El;

use crate::scene::Scene;
use crate::screens::State;

/// The button, which opens the panel. None until a TV has been found.
pub fn button(_: &State, _: Scene) -> Option<El> {
    None
}

/// What's casting, floating over the pages, to go back to the player with.
pub fn now_casting(_: &State, _: Scene) -> Option<El> {
    None
}
