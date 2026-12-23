//! Generation ownership and the values belonging to live playback sessions.
//!
//! A start claims its generation's commit slot and inserts a pending entry. Only its current
//! owner can register the session value, before any updates are drained; a superseded pending
//! start stays unregistered. Retirement removes the entry and returns its value at most once, so
//! completion side effects have one authority.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use tokio::sync::mpsc;

use super::subscription::FencedSubscription;
use crate::{CoreError, RequestSlot, SlotOwner, runtime::Receiver};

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
    values: Arc<Mutex<BTreeMap<u64, Option<T>>>>,
    slot: Arc<RequestSlot>,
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
            values: Arc::new(Mutex::new(BTreeMap::new())),
            slot: Arc::new(RequestSlot::default()),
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

    /// Registers a pending start's value only while its generation owns the current slot. Returns
    /// false for an absent, already registered, or superseded start; the registry check and value
    /// installation share the same current-slot commit as every other mutation.
    pub fn register(&self, generation: u64, value: T) -> bool {
        let mut values = self.values_lock();
        let Some(entry) = values.get_mut(&generation) else {
            return false;
        };
        if entry.is_some() {
            return false;
        }
        self.slot
            .commit_if_current(Self::owner(generation), || *entry = Some(value))
            .is_ok()
    }

    /// Creates a command sender fenced by this book. Creation takes no lock and is valid inside
    /// a commit closure; `send` rechecks that the generation is live and owns the current slot.
    /// Weak references keep the sender from extending the book's lifetime.
    pub fn fenced_sender<C>(&self, generation: u64, sender: mpsc::UnboundedSender<C>) -> FencedSender<T, C> {
        FencedSender {
            values: Arc::downgrade(&self.values),
            slot: Arc::downgrade(&self.slot),
            generation,
            sender,
        }
    }

    /// Creates a generation-tagged update receiver with the same weak ownership references.
    /// Delivery remains lossless through supersession and retirement; see [`FencedSubscription`].
    pub fn fenced_subscription<E>(&self, generation: u64, receiver: Receiver<E>) -> FencedSubscription<T, E> {
        FencedSubscription {
            values: Arc::downgrade(&self.values),
            slot: Arc::downgrade(&self.slot),
            generation,
            receiver,
        }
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
        let values = values.lock().unwrap_or_else(PoisonError::into_inner);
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

/// Starts a session in the shell's documented order: claim, then cancel, then spawn and
/// register.
///
/// 1. [`SessionBook::start`] claims the next generation and the current slot, inserting a
///    pending entry.
/// 2. `cancel_previous` runs only after that claim, so the session it cancels already observes
///    the new ownership: its mutations are fenced out, while its follow-only sends and update
///    delivery still reach the shell. Claim first, then cancel — cancellation must never open a
///    window where the old owner can commit after the new claim (see [`RequestSlot::claim`]).
/// 3. `spawn` builds the session value from the claimed generation and the book (for its
///    fences); the value is registered before this returns.
///
/// Neither closure may re-enter the book's own mutations (`register`, `retire`, `release`): the
/// book is mid-start. A fresh claim always registers, so a failed registration panics, as the
/// shell's own assert did. Returns the claimed generation.
pub fn start_claim<T>(
    book: &mut SessionBook<T>,
    cancel_previous: impl FnOnce(&SessionBook<T>),
    spawn: impl FnOnce(u64, &SessionBook<T>) -> T,
) -> u64 {
    let generation = book.start();
    cancel_previous(book);
    let value = spawn(generation, book);
    assert!(
        book.register(generation, value),
        "a fresh claim always registers its session value"
    );
    generation
}

/// Shares the registry-through-slot liveness check between senders and subscriptions.
pub(super) fn live_current<R>(
    values: &Weak<Mutex<BTreeMap<u64, Option<R>>>>,
    slot: &Weak<RequestSlot>,
    generation: u64,
) -> bool {
    let Some(values) = values.upgrade() else {
        return false;
    };
    let registry = values.lock().unwrap_or_else(PoisonError::into_inner);
    if !registry.contains_key(&generation) {
        return false;
    }
    let Some(slot) = slot.upgrade() else {
        return false;
    };
    slot.is_current(SessionBook::<R>::owner(generation))
}

/// A command sender fenced by its originating [`SessionBook`]. Mutations require a live generation
/// that owns the current slot; [`FencedSender::send_live`] also allows follow-only observations to
/// a superseded but live session. The registry lock stays held through each check and send, so
/// retirement cannot open a stale-send window.
pub struct FencedSender<R, C> {
    values: Weak<Mutex<BTreeMap<u64, Option<R>>>>,
    slot: Weak<RequestSlot>,
    generation: u64,
    sender: mpsc::UnboundedSender<C>,
}

impl<R, C> Clone for FencedSender<R, C> {
    fn clone(&self) -> Self {
        Self {
            values: Weak::clone(&self.values),
            slot: Weak::clone(&self.slot),
            generation: self.generation,
            sender: self.sender.clone(),
        }
    }
}

impl<R, C> FencedSender<R, C> {
    /// Whether this generation is still live and owns the current slot.
    ///
    /// This is an ownership observation for open/start work, not a command delivery: receiver
    /// closure is irrelevant. The registry lock stays held through the slot check, using the same
    /// lock order as sends and commits so retirement or supersession cannot interleave.
    pub fn is_live_current(&self) -> bool {
        live_current(&self.values, &self.slot, self.generation)
    }

    /// Sends a mutating `command`, or returns it when the book is gone, the generation is retired
    /// or superseded, or the receiver is closed. Clones share the same fencing and queue.
    pub fn send(&self, command: C) -> Result<(), C> {
        self.send_while(command, true)
    }

    /// Sends a follow-only observation to any live generation, even a superseded one whose final
    /// report must include it. Retirement, book drop, and receiver closure still return the value.
    /// This is not for player mutations: those use [`FencedSender::send`].
    pub fn send_live(&self, command: C) -> Result<(), C> {
        self.send_while(command, false)
    }

    fn send_while(&self, command: C, current: bool) -> Result<(), C> {
        let Some(values) = self.values.upgrade() else {
            return Err(command);
        };
        let registry = values.lock().unwrap_or_else(PoisonError::into_inner);
        if !registry.contains_key(&self.generation) {
            return Err(command);
        }
        if !current {
            return self.sender.send(command).map_err(|error| error.0);
        }
        let Some(slot) = self.slot.upgrade() else {
            return Err(command);
        };
        let mut command = Some(command);
        let sent = slot.commit_if_current(SessionBook::<R>::owner(self.generation), || {
            self.sender
                .send(command.take().expect("the command is present before sending"))
        });
        match sent {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(error.0),
            Err(_) => Err(command.take().expect("a stale slot does not take the command")),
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

    use tokio::sync::mpsc;

    use super::{Retirement, SessionBook, start_claim};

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
    fn a_superseded_pending_start_cannot_register() {
        let mut book = SessionBook::<&str>::new();
        let first = book.start();
        let second = book.start();

        assert!(!book.register(first, "stale"));
        assert!(book.with_mut(first, |_| ()).is_none());
        assert!(book.register(second, "current"));
        assert_eq!(book.retire(first), Retirement::Pending);
        assert_eq!(book.retire(second), Retirement::Registered("current"));
        assert!(book.release(second));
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

    #[test]
    fn a_fenced_sender_delivers_only_while_its_generation_is_live() {
        let mut book = SessionBook::<()>::new();
        let generation = book.start();
        assert!(book.register(generation, ()));
        let (sender, mut received) = mpsc::unbounded_channel();
        let sender = book.fenced_sender(generation, sender);
        sender.send("pause").unwrap();
        assert!(matches!(received.try_recv(), Ok("pause")));

        assert_eq!(book.retire(generation), Retirement::Registered(()));
        assert!(book.is_current(generation), "end handling still owns the slot");
        assert_eq!(sender.send("seek"), Err("seek"));
        assert!(received.try_recv().is_err());
        assert!(book.release(generation));
    }

    #[test]
    fn a_superseded_fenced_sender_cannot_reach_its_old_session() {
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        assert!(book.register(first, ()));
        let (first_sender, mut first_received) = mpsc::unbounded_channel();
        let first_sender = book.fenced_sender(first, first_sender);
        let second = book.start();
        assert!(book.register(second, ()));
        let (second_sender, mut second_received) = mpsc::unbounded_channel();
        let second_sender = book.fenced_sender(second, second_sender);

        assert_eq!(first_sender.send("stale"), Err("stale"));
        second_sender.send("current").unwrap();
        assert!(first_received.try_recv().is_err());
        assert!(matches!(second_received.try_recv(), Ok("current")));
        assert_eq!(book.retire_all().len(), 2);
        assert!(book.release(second));
    }

    #[test]
    fn a_follow_only_send_reaches_a_superseded_but_live_session() {
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        assert!(book.register(first, ()));
        let (first_sender, mut first_received) = mpsc::unbounded_channel();
        let first_sender = book.fenced_sender(first, first_sender);
        let second = book.start();
        assert!(book.register(second, ()));

        first_sender.send_live("volume").unwrap();
        assert_eq!(first_sender.send("pause"), Err("pause"));
        assert!(matches!(first_received.try_recv(), Ok("volume")));
        assert!(first_received.try_recv().is_err());
        assert_eq!(book.retire(first), Retirement::Registered(()));
        assert_eq!(first_sender.send_live("late"), Err("late"));
        assert_eq!(book.retire_all().len(), 1);
        assert!(book.release(second));
    }

    #[test]
    fn a_fenced_sender_reports_only_live_current_ownership() {
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        let (first_sender, _first_received) = mpsc::unbounded_channel::<()>();
        let first_sender = book.fenced_sender(first, first_sender);
        assert!(first_sender.is_live_current());

        let second = book.start();
        let (second_sender, _second_received) = mpsc::unbounded_channel::<()>();
        let second_sender = book.fenced_sender(second, second_sender);
        assert!(!first_sender.is_live_current(), "supersession closes the old open gate");
        assert!(
            second_sender.is_live_current(),
            "a pending start can open before its value is registered"
        );
        assert!(book.register(second, ()));
        assert_eq!(book.retire(second), Retirement::Registered(()));
        assert!(
            !second_sender.is_live_current(),
            "retirement closes the gate even before slot release"
        );
        assert!(book.release(second));
        drop(book);
        assert!(!first_sender.is_live_current());
        assert!(!second_sender.is_live_current());
    }

    #[test]
    fn a_fenced_sender_returns_the_command_when_its_receiver_is_closed() {
        let mut book = SessionBook::<()>::new();
        let generation = book.start();
        assert!(book.register(generation, ()));
        let (sender, received) = mpsc::unbounded_channel();
        let sender = book.fenced_sender(generation, sender);
        drop(received);
        assert_eq!(sender.send("command"), Err("command"));
        assert_eq!(book.retire(generation), Retirement::Registered(()));
        assert!(book.release(generation));
    }

    #[test]
    fn a_fenced_sender_does_not_keep_its_book_alive() {
        let (sender, mut received) = mpsc::unbounded_channel();
        let sender = {
            let mut book = SessionBook::<()>::new();
            let generation = book.start();
            assert!(book.register(generation, ()));
            book.fenced_sender(generation, sender)
        };
        assert_eq!(sender.send("late"), Err("late"));
        assert!(matches!(received.try_recv(), Err(mpsc::error::TryRecvError::Empty)));
    }

    #[test]
    fn start_claim_claims_before_cancelling_then_spawns_and_registers() {
        use std::cell::RefCell;

        let mut book = SessionBook::<&'static str>::new();
        let previous = book.start();
        assert!(book.register(previous, "previous"));

        let order: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
        let cancel_view: RefCell<Option<(u64, bool)>> = RefCell::new(None);
        let spawn_view: RefCell<Option<(bool, bool)>> = RefCell::new(None);
        let generation = start_claim(
            &mut book,
            |book| {
                order.borrow_mut().push("cancel");
                *cancel_view.borrow_mut() = Some((book.generation(), book.is_current(previous)));
            },
            |generation, book| {
                order.borrow_mut().push("spawn");
                *spawn_view.borrow_mut() =
                    Some((book.is_current(generation), book.with_mut(generation, |_| ()).is_none()));
                "current"
            },
        );

        assert_eq!(generation, 2);
        assert_eq!(*order.borrow(), ["cancel", "spawn"]);
        // Claim before cancel: the cancellation already observes the new generation holding the
        // slot and the previous session superseded.
        assert_eq!(*cancel_view.borrow(), Some((2, false)));
        // Spawn after the claim and before the registration: current, still pending.
        assert_eq!(*spawn_view.borrow(), Some((true, true)));
        // Register after spawn: the spawned value is the registered one.
        assert_eq!(book.with_mut(generation, |value| *value), Some("current"));
        assert!(book.is_current(generation));

        // A start superseded while still pending behaves exactly as before: it never registers,
        // retires as Pending, and the next claim's cancellation already observes it superseded.
        let pending = book.start();
        let pending_view: RefCell<Option<bool>> = RefCell::new(None);
        let next = start_claim(
            &mut book,
            |book| *pending_view.borrow_mut() = Some(book.is_current(pending)),
            |_, _| "next",
        );
        assert_eq!(next, 4);
        assert_eq!(*pending_view.borrow(), Some(false));
        assert_eq!(book.retire(pending), Retirement::Pending);
        assert_eq!(book.retire(pending), Retirement::Absent);
        assert_eq!(book.with_mut(next, |value| *value), Some("next"));
    }
}
