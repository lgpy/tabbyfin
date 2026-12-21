//! Generation ownership and the values belonging to live playback sessions.
//!
//! A start claims its generation's commit slot and inserts a pending entry. The owner then
//! registers the session value before any of its updates are drained. Retirement removes the
//! entry and returns its value at most once, so completion side effects have one authority.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::{CoreError, RequestSlot, SlotOwner};

/// What retiring a generation found in the book.
#[derive(Debug, PartialEq)]
pub enum Retirement<T> {
    /// The first retirement of a registered session, with its value.
    Registered(T),
    /// The first retirement of a start whose value was not registered.
    Pending,
    /// The generation was already retired or never started here.
    Absent,
}

/// Live session values and their generation-owned commit slot.
///
/// Values are kept in generation order. The registry lock is held while a commit closure runs,
/// and the slot lock is only ever taken after it; value access never takes the slot lock first.
#[derive(Debug)]
pub struct SessionBook<T> {
    generation: u64,
    stopped: Option<u64>,
    values: Mutex<BTreeMap<u64, Option<T>>>,
    slot: RequestSlot,
}

impl<T> Default for SessionBook<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> SessionBook<T> {
    pub fn new() -> Self {
        Self {
            generation: 0,
            stopped: None,
            values: Mutex::new(BTreeMap::new()),
            slot: RequestSlot::default(),
        }
    }

    fn values_lock(&self) -> MutexGuard<'_, BTreeMap<u64, Option<T>>> {
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a generation as pending and claims the single current slot. The caller cancels the
    /// previous session after this claim; the returned ID is never reused.
    pub fn start(&mut self) -> u64 {
        self.generation = self.generation.checked_add(1).expect("playback generation overflow");
        let generation = self.generation;
        self.slot.claim(Self::owner(generation));
        self.values_lock().insert(generation, None);
        generation
    }

    /// Registers a pending start's value. Returns false for an absent or already registered one.
    pub fn register(&self, generation: u64, value: T) -> bool {
        let mut values = self.values_lock();
        let Some(entry) = values.get_mut(&generation) else {
            return false;
        };
        if entry.is_some() {
            return false;
        }
        *entry = Some(value);
        true
    }

    /// Removes a generation and returns its registered value at most once.
    pub fn retire(&self, generation: u64) -> Retirement<T> {
        match self.values_lock().remove(&generation) {
            Some(Some(value)) => Retirement::Registered(value),
            Some(None) => Retirement::Pending,
            None => Retirement::Absent,
        }
    }

    /// Drains every pending and registered entry in generation order.
    pub fn retire_all(&self) -> Vec<(u64, Retirement<T>)> {
        std::mem::take(&mut *self.values_lock())
            .into_iter()
            .map(|(generation, value)| {
                let retirement = match value {
                    Some(value) => Retirement::Registered(value),
                    None => Retirement::Pending,
                };
                (generation, retirement)
            })
            .collect()
    }

    /// All live generation IDs, including pending starts, in generation order.
    pub fn generations(&self) -> Vec<u64> {
        self.values_lock().keys().copied().collect()
    }

    /// Whether any live start has registered its value.
    pub fn has_registered(&self) -> bool {
        self.values_lock().values().any(Option::is_some)
    }

    /// Runs a closure with a registered value. Pending and absent generations return `None`.
    pub fn with_mut<R>(&self, generation: u64, update: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.values_lock().get_mut(&generation)?.as_mut().map(update)
    }

    /// The latest session ID, including one whose ownership has already been released.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether `generation` still owns the active slot.
    pub fn is_current(&self, generation: u64) -> bool {
        self.slot.is_current(Self::owner(generation))
    }

    /// Runs `commit` only while `generation` is live and owns the current slot. Retirement
    /// rejects new commits immediately, while `is_current` remains available for end-handling
    /// reads. The registry check and mutation share their locks; keep the closure short and do
    /// not re-enter this book from it.
    pub fn commit_if_current<R>(&self, generation: u64, commit: impl FnOnce() -> R) -> Result<R, CoreError> {
        let values = self.values_lock();
        if !values.contains_key(&generation) {
            return Err(superseded());
        }
        self.slot.commit_if_current(Self::owner(generation), commit)
    }

    /// Commits with the registered value only while its generation is live and owns the slot.
    /// The value and ownership checks share their lock hold; do not re-enter this book from the
    /// closure.
    pub fn commit_with_current<R>(&self, generation: u64, commit: impl FnOnce(&T) -> R) -> Result<R, CoreError> {
        let values = self.values_lock();
        let Some(value) = values.get(&generation).and_then(Option::as_ref) else {
            return Err(superseded());
        };
        self.slot.commit_if_current(Self::owner(generation), || commit(value))
    }

    /// Marks a user stop only for the session that is live and owns the slot. Returns whether
    /// the mark was recorded; a retired or superseded session cannot mark its successor.
    pub fn note_stop(&mut self, generation: u64) -> bool {
        let Self {
            values, slot, stopped, ..
        } = self;
        let values = values.get_mut().unwrap_or_else(PoisonError::into_inner);
        if !values.contains_key(&generation) {
            return false;
        }
        slot.commit_if_current(Self::owner(generation), || *stopped = Some(generation))
            .is_ok()
    }

    /// Whether this generation is the remembered user stop. Starting a new session does not clear
    /// the mark; noting a newer stop replaces it, matching the shell's single latest-stop mark.
    pub fn was_stopped(&self, generation: u64) -> bool {
        self.stopped == Some(generation)
    }

    /// Releases slot ownership after `retire` or `retire_all` has removed the registry entry.
    /// This deliberately does not retire or drop a registered value itself.
    pub fn release(&self, generation: u64) -> bool {
        self.slot.release_if_current(Self::owner(generation))
    }

    /// Maps the shell's stable session ID to the slot identity. Request and generation are 1:1 for
    /// this single-active-playback slot; keeping the mapping here avoids a second authority.
    fn owner(generation: u64) -> SlotOwner {
        SlotOwner {
            request_id: generation,
            generation,
        }
    }
}

fn superseded() -> CoreError {
    CoreError::new("superseded", "shell-error-superseded")
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier};
    use std::thread;

    use super::{Retirement, SessionBook};

    #[test]
    fn a_superseded_session_cannot_commit_or_release_its_successor() {
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        let second = book.start();
        assert_eq!((first, second), (1, 2));
        assert!(!book.is_current(first));
        assert!(book.is_current(second));

        let mut mutations = Vec::new();
        assert!(book.commit_if_current(first, || mutations.push(first)).is_err());
        assert!(mutations.is_empty(), "a stale commit must not mutate state");
        book.commit_if_current(second, || mutations.push(second))
            .expect("the current session commits");
        assert_eq!(book.retire(first), Retirement::Pending);
        assert_eq!(book.retire(first), Retirement::Absent);
        assert!(!book.release(first), "the old session cannot release the new slot");
        assert!(book.is_current(second));
        assert_eq!(book.retire(second), Retirement::Pending);
        assert!(book.is_current(second));
        assert!(book.release(second));
        assert!(!book.is_current(second));
        assert!(book.commit_if_current(second, || mutations.push(99)).is_err());
        assert_eq!(mutations, [second]);

        let third = book.start();
        assert_eq!(third, 3, "released IDs are never reused");
        assert!(!book.is_current(first));
        assert!(book.is_current(third));
    }

    #[test]
    fn retirement_returns_a_registered_value_exactly_once() {
        let mut book = SessionBook::<&str>::new();
        let first = book.start();
        assert!(book.register(first, "first"));
        let second = book.start();
        assert!(book.register(second, "second"));

        assert_eq!(book.retire(first), Retirement::Registered("first"));
        assert_eq!(book.retire(first), Retirement::Absent);
        assert!(book.is_current(second));
        assert_eq!(book.retire(second), Retirement::Registered("second"));
        assert!(book.is_current(second), "B stays current throughout its end handling");
        let mut mutations = 0;
        assert!(book.commit_if_current(second, || mutations += 1).is_err());
        assert_eq!(mutations, 0, "retirement rejects new commits before slot release");
        assert!(!book.note_stop(second));
        assert!(!book.was_stopped(second));
        assert!(book.release(second));
        assert!(!book.is_current(second));
        assert_eq!(book.retire(second), Retirement::Absent);
    }

    #[test]
    fn concurrent_duplicate_retirement_has_one_registered_winner() {
        let mut book = SessionBook::<()>::new();
        let generation = book.start();
        assert!(book.register(generation, ()));
        let book = Arc::new(book);
        let barrier = Arc::new(Barrier::new(8));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let book = Arc::clone(&book);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    book.retire(generation)
                })
            })
            .collect();
        let retirements: Vec<_> = threads.into_iter().map(|thread| thread.join().unwrap()).collect();
        assert_eq!(
            retirements
                .iter()
                .filter(|retirement| matches!(retirement, Retirement::Registered(())))
                .count(),
            1
        );
        assert_eq!(
            retirements
                .iter()
                .filter(|retirement| matches!(retirement, Retirement::Absent))
                .count(),
            7
        );
        assert_eq!(book.retire(generation), Retirement::Absent);
        assert!(book.release(generation));
    }

    #[test]
    fn stop_marks_are_generation_scoped_and_stale_stops_are_rejected() {
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        assert!(!book.was_stopped(first));
        assert!(book.note_stop(first));
        assert!(book.was_stopped(first));
        let second = book.start();
        assert!(book.was_stopped(first), "the retiring session keeps its own mark");
        assert!(!book.was_stopped(second));
        assert!(!book.note_stop(first), "a stale stop cannot mark the current session");
        assert!(!book.was_stopped(second));
        assert!(book.note_stop(second));
        assert!(book.was_stopped(second));
        assert!(!book.was_stopped(first));
    }

    #[test]
    fn registered_values_commit_and_retire_in_generation_order() {
        let mut book = SessionBook::<&str>::new();
        let first = book.start();
        assert!(book.register(first, "first"));
        let second = book.start();
        assert!(book.register(second, "second"));
        assert!(!book.register(first, "duplicate"));
        assert!(!book.register(100, "absent"));

        let mut committed = Vec::new();
        assert!(book.commit_with_current(first, |value| committed.push(*value)).is_err());
        book.commit_with_current(second, |value| committed.push(*value))
            .unwrap();
        assert_eq!(committed, ["second"]);
        assert_eq!(book.generations(), vec![first, second]);
        assert!(book.has_registered());

        assert_eq!(
            book.retire_all(),
            vec![
                (first, Retirement::Registered("first")),
                (second, Retirement::Registered("second")),
            ]
        );
        assert!(book.generations().is_empty());
        assert!(!book.has_registered());
        assert!(book.retire_all().is_empty());
        assert!(book.release(second));
    }
}
