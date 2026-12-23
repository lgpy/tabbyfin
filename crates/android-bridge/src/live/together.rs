//! Casting and watching together, as the shell shows and changes them.

use tabbyfin_engine::services::Services;

/// What the shell has heard of the cast and the group.
#[derive(Default)]
pub(super) struct Heard {
    news: bool,
}

impl Heard {
    /// Whether something about them changed since this was last asked.
    pub(super) fn changed(&mut self, _services: &Services) -> bool {
        std::mem::take(&mut self.news)
    }
}
