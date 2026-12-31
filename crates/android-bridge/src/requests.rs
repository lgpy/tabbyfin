//! In-flight request registry: caller-issued IDs, explicit cancellation, and
//! the bridge-side half of stale-response fencing.
//!
//! Mirrors the UniFFI spike (`requests.rs`), which proved this shape on host
//! and emulator. Request IDs are issued by the CALLER (Kotlin) and passed into
//! each async export, so the caller can fence responses against the latest ID
//! it issued before they even arrive. The bridge adds three rules:
//! - a duplicate in-flight ID is rejected (a caller bug; without this, two
//!   requests could share one cancellation signal),
//! - every entry carries a generation tag and completion is generation-
//!   checked, so a finished request can never remove a NEWER request's entry
//!   that reused the same ID,
//! - completion happens exactly once, inside `run_request` (api.rs), on every
//!   exit path — normal, cancelled, listener-gone, panic — via a
//!   generation-checked call plus a drop guard. It must NOT happen in the
//!   export future: UniFFI drops that future when the Kotlin coroutine is
//!   cancelled, and a dropped future cannot run cleanup.
//!
//! Cancellation signals carry a `CancelReason` so core-side supersession (a
//! newer sign-in/restore claiming the session slot, see api.rs) is
//! distinguishable from an explicit shell `cancel_request` — both complete
//! the request with a coded error, never a hang.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::oneshot;

use crate::error::BridgeError;

/// Why an in-flight request's cancellation signal was fired. Internal — not
/// part of the public contract; it only selects the coded error the request
/// completes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReason {
    /// `cancel_request(request_id)` from the shell.
    Explicit,
    /// A newer sign-in/restore claimed the session slot (bridge-side
    /// supersession — the shell does not need to cancel first).
    Superseded,
}

impl CancelReason {
    pub fn into_error(self) -> BridgeError {
        match self {
            CancelReason::Explicit => BridgeError::cancelled(),
            // Same code/message id core `RequestSlot::commit_if_current` uses,
            // so both supersession paths render identically.
            CancelReason::Superseded => BridgeError::coded("superseded", "shell-error-superseded"),
        }
    }
}

struct Entry {
    generation: u64,
    cancel_tx: oneshot::Sender<CancelReason>,
}

/// What `register` hands back: the cancellation signal's receiving half and
/// the generation tag that completion must match.
pub struct Registration {
    pub cancel_rx: oneshot::Receiver<CancelReason>,
    pub generation: u64,
}

#[derive(Default)]
pub struct RequestRegistry {
    next_generation: AtomicU64,
    in_flight: Mutex<HashMap<u64, Entry>>,
}

impl RequestRegistry {
    /// Registers `request_id`; returns the cancellation receiver and the
    /// generation tag. A duplicate in-flight ID is rejected.
    pub fn register(&self, request_id: u64) -> Result<Registration, BridgeError> {
        let mut in_flight = self.in_flight.lock().unwrap();
        if in_flight.contains_key(&request_id) {
            return Err(
                BridgeError::coded("duplicate_request_id", "bridge-error-duplicate-request")
                    .with_arg("request_id", &request_id.to_string()),
            );
        }
        let generation = self.next_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let (cancel_tx, cancel_rx) = oneshot::channel();
        in_flight.insert(request_id, Entry { generation, cancel_tx });
        Ok(Registration { cancel_rx, generation })
    }

    /// Explicit shell cancellation: removes the entry and fires
    /// `CancelReason::Explicit`. False when no such request is in flight
    /// (already completed, reaped after listener-gone, or never existed).
    /// Known tiny window: between the export future being dropped and
    /// `run_request` reaping the entry, a cancel can still return true — the
    /// request was still registered and its work not yet stopped.
    pub fn cancel(&self, request_id: u64) -> bool {
        let entry = self.in_flight.lock().unwrap().remove(&request_id);
        entry.is_some_and(|entry| entry.cancel_tx.send(CancelReason::Explicit).is_ok())
    }

    /// Generation-checked cancellation for bridge-side supersession: removes
    /// and fires only if the entry still carries `generation`, so a
    /// superseded request can never cancel a newer request that reused the
    /// same ID. False when the entry is gone or belongs to another generation.
    pub fn cancel_if_current(&self, request_id: u64, generation: u64, reason: CancelReason) -> bool {
        let mut in_flight = self.in_flight.lock().unwrap();
        match in_flight.get(&request_id) {
            Some(entry) if entry.generation == generation => {
                let entry = in_flight.remove(&request_id).expect("checked above");
                entry.cancel_tx.send(reason).is_ok()
            }
            _ => false,
        }
    }

    /// Forgets the entry for (`request_id`, `generation`) — only while the
    /// entry still carries that generation, so a completed request can never
    /// remove a newer request's entry that reused the ID. Idempotent.
    pub fn complete(&self, request_id: u64, generation: u64) {
        let mut in_flight = self.in_flight.lock().unwrap();
        if in_flight
            .get(&request_id)
            .is_some_and(|entry| entry.generation == generation)
        {
            in_flight.remove(&request_id);
        }
    }

    /// Test probe: how many requests are registered right now.
    #[cfg(test)]
    pub fn in_flight_len(&self) -> usize {
        self.in_flight.lock().unwrap().len()
    }
}
