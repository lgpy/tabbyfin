//! Opening a session with the server unreachable: its downloads alone, and the retries that bring
//! it back online. What the app does at launch when the account has downloads and the server
//! can't be reached: the downloads page is the signed-in screen (no Home, no tabs), the saved
//! account is restored again on core's backoff, and once the server answers the shell is swapped
//! for an online one; an expired token goes back to sign-in.

use std::time::Duration;

use jellyfin::{Client, Error};
use rune::{Tx, Waker};
use tabbyfin_core::config::SavedServer;
use tabbyfin_core::downloads::{has_downloads, saved_session};
use tabbyfin_core::runtime::Task;
use tabbyfin_core::session::{ReconnectBackoff, RestoreFailure, Session, classify_restore_failure, restore_session};

use tabbyfin_core::credentials::Credentials;

/// The session an unreachable launch opens, from what the account left on disk, when it has a
/// finished download to show. `client` carries the saved token so reports go out once the server
/// is back.
pub(crate) fn offline_session(client: Client, saved: &SavedServer) -> Option<Session> {
    let account = saved.credential_account();
    if !has_downloads(&account) {
        return None;
    }
    let saved = saved_session(&account)?;
    Some(Session::from_saved_session(client, saved))
}

/// What a reconnect attempt found.
pub(crate) enum Reconnected {
    /// The server answered: the online session.
    Online(Box<Session>),
    /// The server answered but no longer takes the token.
    Expired,
}

/// An offline session's way back: the saved account's restore, tried again on a timer until the
/// server answers. A session that comes back while something plays waits for it to end, since
/// swapping the browser would stop it.
pub(crate) struct Reconnect {
    saved: SavedServer,
    credentials: Credentials,
    device_id: String,
    wake: Waker,
    backoff: ReconnectBackoff,
    /// When the next attempt is due, on the shell's clock.
    due: Option<f64>,
    task: Option<Task<Result<Box<Session>, Option<Error>>>>,
    /// The server answered while something played: the online session waits for it to end.
    back: Option<Box<Session>>,
}

impl Reconnect {
    pub(crate) fn new(saved: SavedServer, credentials: Credentials, device_id: String, wake: Waker) -> Self {
        Self {
            saved,
            credentials,
            device_id,
            wake,
            backoff: ReconnectBackoff::new(),
            due: None,
            task: None,
            back: None,
        }
    }

    /// Moves the retries on. `playing` holds an answered session back until playback ends.
    pub(crate) fn tick(&mut self, clock: f64, playing: bool, tx: &mut Tx) -> Option<Reconnected> {
        if self.task.is_none() && self.back.is_none() {
            let due = *self.due.get_or_insert(clock + self.backoff.wait().as_secs_f64());
            if clock >= due {
                self.due = None;
                let (credentials, saved, device_id, wake) = (
                    self.credentials.clone(),
                    self.saved.clone(),
                    self.device_id.clone(),
                    self.wake.clone(),
                );
                self.task = Some(Task::spawn(move || wake(), async move {
                    restore(credentials, saved, device_id).await
                }));
            }
        }
        if let Some(result) = self.task.as_mut().and_then(Task::poll) {
            self.task = None;
            match result {
                Ok(session) => self.back = Some(session),
                Err(error) => {
                    if matches!(classify_restore_failure(error.as_ref()), RestoreFailure::Expired(_)) {
                        return Some(Reconnected::Expired);
                    }
                    let wait = self.backoff.failed().as_secs_f64();
                    self.due = Some(clock + wait);
                }
            }
        }
        if let Some(due) = self.due
            && self.task.is_none()
            && self.back.is_none()
        {
            tx.wake_after(Duration::from_secs_f64((due - clock).max(0.001)));
        }
        if playing {
            return None;
        }
        self.back.take().map(Reconnected::Online)
    }
}

/// Signs the saved account back in with its stored token.
async fn restore(
    credentials: Credentials,
    saved: SavedServer,
    device_id: String,
) -> Result<Box<Session>, Option<Error>> {
    let account = saved.credential_account();
    let token = tokio::task::spawn_blocking(move || credentials.load(&account))
        .await
        .ok()
        .flatten();
    let Some(token) = token else {
        return Err(None);
    };
    let client = match Client::new(&saved.url, tabbyfin_engine::session::client_info(&device_id)) {
        Ok(client) => client.with_token(token),
        Err(error) => return Err(Some(error)),
    };
    restore_session(client).await.map(Box::new).map_err(Some)
}
