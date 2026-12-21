//! Generation and ownership bookkeeping for one active playback session.
//!
//! The shell keeps its session values and event loop. This module owns the identity of the
//! current session and the stop mark, so a superseded session cannot commit current-state
//! mutations or release its successor's slot.

use crate::{CoreError, RequestSlot, SlotOwner};

/// The current playback generation, its ownership slot, and generation-scoped stop marks.
#[derive(Debug, Default)]
pub struct SessionBook {
    generation: u64,
    stopped: Option<u64>,
    slot: RequestSlot,
}

impl SessionBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts the next session and claims the single active slot. The caller cancels the previous
    /// session after this claim; the returned ID is stable even after the session is released.
    pub fn start(&mut self) -> u64 {
        self.generation = self.generation.checked_add(1).expect("playback generation overflow");
        self.slot.claim(Self::owner(self.generation));
        self.generation
    }

    /// The latest session ID, including one whose ownership has already been released.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether `generation` still owns the active slot.
    pub fn is_current(&self, generation: u64) -> bool {
        self.slot.is_current(Self::owner(generation))
    }

    /// Runs `commit` only while `generation` owns the active slot. The check and mutation share
    /// the slot lock; keep the closure short and do not re-enter this book from it.
    pub fn commit_if_current<T>(&self, generation: u64, commit: impl FnOnce() -> T) -> Result<T, CoreError> {
        self.slot.commit_if_current(Self::owner(generation), commit)
    }

    /// Marks a user stop only for the session that still owns the slot. Returns whether the mark
    /// was recorded; a superseded session cannot mark its successor.
    pub fn note_stop(&mut self, generation: u64) -> bool {
        let Self { slot, stopped, .. } = self;
        slot.commit_if_current(Self::owner(generation), || *stopped = Some(generation))
            .is_ok()
    }

    /// Whether this generation is the remembered user stop. Starting a new session does not clear
    /// the mark; noting a newer stop replaces it, matching the shell's single latest-stop mark.
    pub fn was_stopped(&self, generation: u64) -> bool {
        self.stopped == Some(generation)
    }

    /// Releases `generation` only if it still owns the slot. Returns whether this call released it.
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

#[cfg(test)]
mod tests {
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
