//! Generation and ownership bookkeeping for one active playback session.
//!
//! The shell keeps its session values and event loop. This module owns active generation
//! retirement, current-slot ownership, and the stop mark, so duplicate or superseded work cannot
//! repeat side effects, commit current-state mutations, or release a successor's slot.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard};

use crate::{CoreError, RequestSlot, SlotOwner};

/// Active playback generations, the current ownership slot, and generation-scoped stop marks.
#[derive(Debug, Default)]
pub struct SessionBook {
    generation: u64,
    stopped: Option<u64>,
    active: Mutex<HashSet<u64>>,
    slot: RequestSlot,
}

impl SessionBook {
    pub fn new() -> Self {
        Self::default()
    }

    fn active_lock(&self) -> MutexGuard<'_, HashSet<u64>> {
        self.active.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Starts the next session, registers it as active, and claims the single current slot. The
    /// caller cancels the previous session after this claim; the returned ID is never reused.
    pub fn start(&mut self) -> u64 {
        self.generation = self.generation.checked_add(1).expect("playback generation overflow");
        self.slot.claim(Self::owner(self.generation));
        self.active_lock().insert(self.generation);
        self.generation
    }

    /// Atomically retires an active generation, whether current or already superseded. Only the
    /// first call returns `true`. This does not release current-slot ownership: the caller keeps
    /// it through end handling and releases it afterward.
    pub fn retire(&self, generation: u64) -> bool {
        self.active_lock().remove(&generation)
    }

    /// The latest session ID, including one whose ownership has already been released.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether `generation` still owns the active slot.
    pub fn is_current(&self, generation: u64) -> bool {
        self.slot.is_current(Self::owner(generation))
    }

    /// Runs `commit` only while `generation` is active and owns the current slot. Retirement
    /// rejects new commits immediately, while `is_current` remains available for end-handling
    /// reads. The active check and mutation share their locks; keep the closure short and do not
    /// re-enter this book from it.
    pub fn commit_if_current<T>(&self, generation: u64, commit: impl FnOnce() -> T) -> Result<T, CoreError> {
        let active = self.active_lock();
        if !active.contains(&generation) {
            return Err(CoreError::new("superseded", "shell-error-superseded"));
        }
        self.slot.commit_if_current(Self::owner(generation), commit)
    }

    /// Marks a user stop only for the session that is active and owns the slot. Returns whether
    /// the mark was recorded; a retired or superseded session cannot mark its successor.
    pub fn note_stop(&mut self, generation: u64) -> bool {
        let Self {
            active, slot, stopped, ..
        } = self;
        let active = active.get_mut().unwrap_or_else(|error| error.into_inner());
        if !active.contains(&generation) {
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

    /// Retires `generation` and releases its slot only if it still owns that slot. Retirement also
    /// happens for an already-superseded session, so cancellation cannot leave a stale active ID.
    /// Returns whether this call released the slot.
    pub fn release(&self, generation: u64) -> bool {
        let released = self.slot.release_if_current(Self::owner(generation));
        self.retire(generation);
        released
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

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::thread;

    use super::SessionBook;

    #[test]
    fn a_superseded_session_cannot_commit_or_release_its_successor() {
        let mut book = SessionBook::new();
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
        assert!(!book.release(first), "the old session cannot release the new slot");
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
    fn retirement_is_exactly_once_and_preserves_current_until_release() {
        let mut book = SessionBook::new();
        let first = book.start();
        let second = book.start();
        assert!(book.retire(first));
        assert!(!book.retire(first), "duplicate retirement is a no-op");
        assert!(book.is_current(second), "retiring A cannot release B");

        assert!(book.retire(second));
        assert!(book.is_current(second), "B stays current throughout its end handling");
        let mut mutations = 0;
        assert!(book.commit_if_current(second, || mutations += 1).is_err());
        assert_eq!(mutations, 0, "retirement rejects new commits before slot release");
        assert!(!book.note_stop(second));
        assert!(!book.was_stopped(second));
        assert!(book.release(second));
        assert!(!book.is_current(second));
        assert!(!book.retire(second));
    }

    #[test]
    fn concurrent_duplicate_retirement_has_exactly_one_winner() {
        let mut book = SessionBook::new();
        let generation = book.start();
        let barrier = Barrier::new(8);
        thread::scope(|scope| {
            let mut retries = Vec::new();
            for _ in 0..8 {
                let barrier = &barrier;
                let book = &book;
                retries.push(scope.spawn(move || {
                    barrier.wait();
                    book.retire(generation)
                }));
            }
            let winners = retries
                .into_iter()
                .map(|retry| retry.join().expect("retirement does not panic"))
                .filter(|won| *won)
                .count();
            assert_eq!(winners, 1, "only one duplicate completion may retire the session");
        });
    }

    #[test]
    fn stop_marks_are_generation_scoped_and_stale_stops_are_rejected() {
        let mut book = SessionBook::new();
        let first = book.start();
        assert!(book.note_stop(first));
        assert!(book.was_stopped(first));

        let second = book.start();
        assert!(book.was_stopped(first), "the retiring session keeps its own mark");
        assert!(!book.was_stopped(second));
        assert!(!book.note_stop(first), "a stale stop cannot mark the current session");
        assert!(!book.was_stopped(second));
        assert!(book.note_stop(second));
        assert!(book.was_stopped(second));
        assert!(!book.was_stopped(first), "only the latest stop mark is retained");
    }
}
