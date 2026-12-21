//! Core-side supersession for one logical request slot.
//!
//! A shell may fence a stale response, but that alone cannot stop stale work from changing core
//! state. Each controller claims its slot for a new request and commits mutations only while it
//! still owns that slot. The ownership check and mutation share one lock hold.

use std::sync::{Mutex, MutexGuard};

use crate::error::CoreError;

/// The unique identity of one request's ownership of a [`RequestSlot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotOwner {
    pub request_id: u64,
    pub generation: u64,
}

/// One logical operation slot, such as the single active playback request.
#[derive(Debug, Default)]
pub struct RequestSlot {
    owner: Mutex<Option<SlotOwner>>,
}

impl RequestSlot {
    pub fn new() -> Self {
        Self::default()
    }

    /// Locks the owner even after a panicking commit, preserving the ownership state for the
    /// next claim or completion path.
    fn lock(&self) -> MutexGuard<'_, Option<SlotOwner>> {
        self.owner.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Claims the slot for `owner`, returning the previous owner so its work can be cancelled
    /// after this lock is released. Claim first, then cancel: cancellation must never open a
    /// window where the old owner can commit after the new claim.
    pub fn claim(&self, owner: SlotOwner) -> Option<SlotOwner> {
        self.lock().replace(owner)
    }

    /// Runs `commit` only if `owner` still owns the slot. The check and mutation are atomic with
    /// respect to [`RequestSlot::claim`] and [`RequestSlot::release_if_current`].
    ///
    /// The closure runs under the slot lock: keep it short, non-panicking, and do not re-enter
    /// this slot from it. A fallible mutation can return its own `Result` as the closure's value.
    pub fn commit_if_current<T>(&self, owner: SlotOwner, commit: impl FnOnce() -> T) -> Result<T, CoreError> {
        let current = self.lock();
        if current.as_ref() == Some(&owner) {
            Ok(commit())
        } else {
            Err(CoreError::new("superseded", "shell-error-superseded"))
        }
    }

    /// Whether `owner` still owns the slot, without running a mutation.
    pub fn is_current(&self, owner: SlotOwner) -> bool {
        self.lock().as_ref() == Some(&owner)
    }

    /// Releases the slot on request exit, but only if `owner` still owns it. Returns whether this
    /// call released it. Every completion/cancellation path should release its own owner so a
    /// late or duplicate commit cannot succeed after the request is over.
    pub fn release_if_current(&self, owner: SlotOwner) -> bool {
        let mut current = self.lock();
        if current.as_ref() == Some(&owner) {
            *current = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Barrier, Mutex};
    use std::thread;

    use super::{RequestSlot, SlotOwner};

    #[test]
    fn stale_and_released_owners_never_commit() {
        let slot = RequestSlot::new();
        let stale = SlotOwner {
            request_id: 1,
            generation: 100,
        };
        let current = SlotOwner {
            request_id: 2,
            generation: 200,
        };
        assert_eq!(slot.claim(stale), None);
        assert_eq!(slot.claim(current), Some(stale));

        let mut mutations = 0;
        let rejected = slot.commit_if_current(stale, || mutations += 1);
        let error = rejected.unwrap_err();
        assert_eq!(error.code, "superseded");
        assert_eq!(error.message_id, "shell-error-superseded");
        assert_eq!(mutations, 0);

        slot.commit_if_current(current, || mutations += 1).unwrap();
        assert_eq!(mutations, 1);
        assert!(!slot.release_if_current(stale));
        assert!(slot.release_if_current(current));
        assert!(slot.commit_if_current(current, || mutations += 1).is_err());
        assert_eq!(mutations, 1);
    }

    #[test]
    fn a_panicking_commit_does_not_poison_the_slot() {
        let slot = RequestSlot::new();
        let first = SlotOwner {
            request_id: 1,
            generation: 1,
        };
        let second = SlotOwner {
            request_id: 2,
            generation: 2,
        };
        slot.claim(first);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = slot.commit_if_current(first, || panic!("commit panic"));
        }));
        assert!(panicked.is_err());
        assert!(slot.is_current(first), "the owner survives a panicking commit");
        assert_eq!(slot.claim(second), Some(first));
        assert!(slot.is_current(second));
        assert!(!slot.is_current(first));
    }

    #[test]
    fn concurrent_claims_and_commits_keep_the_latest_mutation_last() {
        for generation in 0..64 {
            let slot = RequestSlot::new();
            let previous = SlotOwner {
                request_id: 1,
                generation,
            };
            let latest = SlotOwner {
                request_id: 2,
                generation: generation + 1_000,
            };
            assert_eq!(slot.claim(previous), None);

            let mutations = Mutex::new(Vec::new());
            let barrier = Barrier::new(2);
            thread::scope(|scope| {
                scope.spawn(|| {
                    barrier.wait();
                    let _ = slot.commit_if_current(previous, || mutations.lock().unwrap().push(1));
                });
                scope.spawn(|| {
                    barrier.wait();
                    let _ = slot.claim(latest);
                    let _ = slot.commit_if_current(latest, || mutations.lock().unwrap().push(2));
                });
            });

            let mutations = mutations.into_inner().unwrap();
            // The old commit may linearize before the new claim ([1, 2]). Once the new claim wins,
            // the old commit is rejected ([2]). A stale mutation after the new one ([2, 1]) is
            // never a legal ordering.
            assert!(
                mutations == [2] || mutations == [1, 2],
                "generation {generation}: illegal mutation order {mutations:?}"
            );
        }
    }
}
