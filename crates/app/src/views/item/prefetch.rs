//! Starts loading an item's page while the pointer rests on its card, so a click lands on
//! data that's there, or at least on its way. (Being ported with the item page; the dwell and
//! freshness rules carry over, the load itself is the page's.)

use std::time::Duration;

use jellyfin::Client;

use crate::nav::Route;
use crate::task::{Deadline, Task};

/// How long the pointer has to stay on a card before its page starts loading.
const DWELL: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Prefetch {
    /// The item whose card the pointer is on.
    hovered: Option<String>,
    /// A page reported being hovered in the frame since the last tick; when none did, the
    /// pointer has left.
    reported: bool,
    dwell: Deadline,
}

impl Prefetch {
    /// The pointer is on a card leading to route, this frame. Only item pages are loaded ahead.
    pub fn hover(&mut self, route: Route) {
        let Route::Item { id, .. } = route else {
            return;
        };
        self.reported = true;
        if self.hovered.as_ref() != Some(&id) {
            self.hovered = Some(id);
            self.dwell.set(DWELL);
        }
    }

    /// Forgets a card the last frame didn't report, and starts the one the pointer stayed on.
    pub fn tick(&mut self, wake: &crate::task::Wake, _client: &Client, _user_data: u64) {
        if !std::mem::take(&mut self.reported) {
            self.hovered = None;
            self.dwell.cancel();
            return;
        }
        // The load starts here once the item page's port lands; the dwell is tracked so the
        // hover bookkeeping (and its tests) already matches.
        let _ = self.dwell.fire(wake);
    }

    /// The load started ahead for item_id, for its page to take over, if a good one is held.
    /// None until the real load lands with the item page.
    pub(super) fn take(&mut self, _item_id: &str, _user_data: u64) -> Option<Task<jellyfin::Result<super::ItemData>>> {
        None
    }
}

#[cfg(test)]
impl Prefetch {
    /// Starts item_id's load straight away, for a test that's not about the dwell. (Stub.)
    pub(crate) fn start_now(&mut self, _item_id: &str, _wake: &crate::task::Wake, _client: &Client, _user_data: u64) {}
}
