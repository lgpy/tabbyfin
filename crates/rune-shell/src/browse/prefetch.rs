//! Starts loading an item's page while the pointer rests on its card, so a click lands on data
//! that's there, or at least on its way.
//!
//! A load costs the server up to half a dozen requests, so a pointer crossing a shelf starts
//! none, and at most [`KEPT`] are held, the oldest cancelled for the next. What's fetched is only
//! good for the `user_data` it started at: anything that changes watch data discards it, and
//! [`FRESH_FOR`] bounds the rest (a title edited on the server, say).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use rune::Tx;
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::item_page::{ItemData, load};

use super::page::Requests;

/// How long the pointer has to stay on a card before its page starts loading: long enough to
/// skip the cards it crosses, short enough to run ahead of most clicks.
const DWELL: Duration = Duration::from_millis(150);
/// How many loads are held at a time.
const KEPT: usize = 4;
/// How long a page may open on a load started earlier.
const FRESH_FOR: Duration = Duration::from_secs(60);

pub type Loading = Task<jellyfin::Result<ItemData>>;

/// A page's load, started ahead of the page.
struct Fetch {
    id: String,
    /// The engine's `user_data` it started at.
    user_data: u64,
    started: Instant,
    task: Loading,
}

impl Fetch {
    fn fresh(&self, user_data: u64) -> bool {
        self.user_data == user_data && self.started.elapsed() < FRESH_FOR
    }
}

#[derive(Default)]
pub struct Prefetch {
    /// The item whose card the pointer is on, and since when; taken once its load starts.
    hovered: Option<(String, Instant)>,
    /// Oldest first.
    fetches: VecDeque<Fetch>,
}

impl Prefetch {
    /// The pointer came onto `id`'s card, or left it.
    pub fn hover(&mut self, id: &str, on: bool, tx: &mut Tx) {
        if on {
            self.hovered = Some((id.to_owned(), Instant::now()));
            tx.wake_after(DWELL);
        } else if self.hovered.as_ref().is_some_and(|(hovered, _)| hovered == id) {
            self.hovered = None;
        }
    }

    /// Starts the load of the card the pointer stayed on.
    pub fn tick(&mut self, requests: &Requests, user_data: u64) {
        if let Some((id, _)) = self.hovered.take_if(|(_, since)| since.elapsed() >= DWELL) {
            self.start(id, requests, user_data);
        }
    }

    /// Starts `id`'s load, unless a good one is already held.
    fn start(&mut self, id: String, requests: &Requests, user_data: u64) {
        self.fetches.retain(|fetch| fetch.fresh(user_data));
        if self.fetches.iter().any(|fetch| fetch.id == id) {
            return;
        }
        if self.fetches.len() == KEPT {
            self.fetches.pop_front();
        }
        let task = requests.spawn(load(requests.client.clone(), id.clone()));
        self.fetches.push_back(Fetch {
            id,
            user_data,
            started: Instant::now(),
            task,
        });
    }

    /// `id`'s load, for its page to take over, if a good one is held.
    pub fn take(&mut self, id: &str, user_data: u64) -> Option<Loading> {
        let index = self.fetches.iter().position(|fetch| fetch.id == id)?;
        let fetch = self.fetches.remove(index)?;
        fetch.fresh(user_data).then_some(fetch.task)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use jellyfin::Client;

    use super::{FRESH_FOR, KEPT, Prefetch, Requests};

    /// Nothing listens there, so a load started here never brings anything back.
    fn requests() -> Requests {
        Requests {
            client: Client::new(
                "http://127.0.0.1:9",
                tabbyfin_engine::session::client_info("prefetch-tests"),
            )
            .expect("the URL"),
            wake: Arc::new(|| {}),
        }
    }

    #[test]
    fn only_a_fresh_load_of_the_same_item_is_handed_over_and_once() {
        let mut prefetch = Prefetch::default();
        let requests = requests();
        prefetch.start("a".into(), &requests, 0);
        assert!(prefetch.take("b", 0).is_none());
        assert!(prefetch.take("a", 0).is_some());
        assert!(prefetch.take("a", 0).is_none());

        prefetch.start("a".into(), &requests, 0);
        assert!(prefetch.take("a", 1).is_none(), "the watch data changed since");

        prefetch.start("a".into(), &requests, 1);
        prefetch.fetches[0].started -= FRESH_FOR + Duration::from_secs(1);
        assert!(prefetch.take("a", 1).is_none(), "too old");
    }

    #[test]
    fn a_few_loads_are_held_and_none_twice() {
        let mut prefetch = Prefetch::default();
        let requests = requests();
        for id in ["a", "a", "b", "c", "d", "e"] {
            prefetch.start(id.into(), &requests, 0);
        }
        let held: Vec<&str> = prefetch.fetches.iter().map(|fetch| fetch.id.as_str()).collect();
        assert_eq!(held.len(), KEPT);
        assert_eq!(held, ["b", "c", "d", "e"]);
    }
}
