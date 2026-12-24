//! What *Pick for me* learns from beyond the server: the record of what was watched, and Simkl.

use std::future::Future;
use std::sync::Arc;

use tabbyfin_core::credentials::Credentials;
use tabbyfin_engine::history::{self, Back};
use tabbyfin_engine::simkl::{self, Simkl};
use tokio::sync::oneshot;

use super::LiveSession;
use crate::error::BridgeError;
use crate::store::platform_credential_store;

/// What's kept to pick by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct WatchedInfo {
    /// How many titles it remembers that the server has no more.
    pub gone: u32,
    pub simkl: SimklStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SimklStatus {
    /// This build has no way to connect to it.
    Unavailable,
    Off,
    /// Connected, with this many watched titles read from it.
    On {
        titles: u32,
    },
}

/// A connection to Simkl waiting for the user to approve it.
#[derive(uniffi::Object)]
pub struct SimklCode {
    code: simkl::Code,
}

#[uniffi::export]
impl SimklCode {
    /// The page to approve it on.
    pub fn url(&self) -> String {
        self.code.url().to_owned()
    }

    /// What that page may ask for.
    pub fn code(&self) -> String {
        self.code.user_code.clone()
    }
}

impl From<simkl::Error> for BridgeError {
    fn from(error: simkl::Error) -> Self {
        tracing::warn!("Simkl: {error}");
        match error {
            simkl::Error::Expired => Self::coded("simkl-expired", "simkl-error-expired"),
            simkl::Error::SignedOut => Self::coded("simkl-signed-out", "simkl-error-signed-out"),
            simkl::Error::Http(_) | simkl::Error::Refused(_) => Self::coded("simkl-failed", "simkl-error-failed"),
        }
    }
}

fn simkl_of(account: &str) -> Option<Simkl> {
    Simkl::new(account, Credentials::new(platform_credential_store()))
}

/// Forgets what's kept of an account that's removed.
pub(crate) fn forget(account: &str) {
    history::delete(account);
    if let Some(simkl) = simkl_of(account) {
        tabbyfin_core::runtime::detach(async move { simkl.disconnect().await });
    }
}

/// Runs `work` on the runtime until it's done or the shell stops waiting for it.
async fn run<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Result<T, BridgeError> {
    let (mut answers, answer) = oneshot::channel();
    tabbyfin_core::runtime::detach(async move {
        tokio::select! {
            result = work => {
                let _ = answers.send(result);
            }
            () = answers.closed() => {}
        }
    });
    answer.await.map_err(|_| BridgeError::cancelled())
}

impl LiveSession {
    fn simkl(&self) -> Result<Simkl, BridgeError> {
        simkl_of(&self.account).ok_or_else(|| BridgeError::coded("simkl-failed", "simkl-error-failed"))
    }
}

#[uniffi::export]
impl LiveSession {
    /// Notes what was watched, before it can be deleted: all the server tells as the app opens,
    /// with the Simkl list, and only the latest after a change. It fails silently.
    pub async fn keep_watched(&self, opening: bool) {
        let (client, account) = (self.client.clone(), self.account.clone());
        let _ = run(async move {
            if !opening {
                tokio::time::sleep(history::SETTLE).await;
                history::refresh(&client, &account, Back::Latest).await;
                return;
            }
            history::refresh(&client, &account, Back::All).await;
            let Some(simkl) = simkl_of(&account) else { return };
            match simkl.sync().await {
                Ok(()) => simkl.detail().await,
                Err(simkl::Error::SignedOut) => {}
                Err(err) => tracing::warn!("couldn't read the Simkl list: {err}"),
            }
        })
        .await;
    }

    pub async fn watched_info(&self) -> Result<WatchedInfo, BridgeError> {
        let account = self.account.clone();
        run(async move {
            let record = history::load(&account).await;
            let count = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
            WatchedInfo {
                gone: count(record.gone()),
                simkl: match simkl_of(&account) {
                    None => SimklStatus::Unavailable,
                    Some(simkl) if simkl.connected().await => SimklStatus::On {
                        titles: count(record.simkl.len()),
                    },
                    Some(_) => SimklStatus::Off,
                },
            }
        })
        .await
    }

    /// Forgets the titles the server has no more.
    pub async fn forget_deleted(&self) -> Result<(), BridgeError> {
        let account = self.account.clone();
        run(async move { history::forget_gone(&account).await }).await
    }

    /// Starts connecting to Simkl: open the code's page, and [`Self::finish_simkl`].
    pub async fn connect_simkl(&self) -> Result<Arc<SimklCode>, BridgeError> {
        let simkl = self.simkl()?;
        let code = run(async move { simkl.connect().await }).await??;
        Ok(Arc::new(SimklCode { code }))
    }

    /// Waits for the code to be approved, then reads the user's list.
    pub async fn finish_simkl(&self, code: Arc<SimklCode>) -> Result<(), BridgeError> {
        let simkl = self.simkl()?;
        run(async move {
            simkl.approved(&code.code).await?;
            simkl.sync().await?;
            // It takes a while, and there's no need to wait for it.
            tabbyfin_core::runtime::detach(async move { simkl.detail().await });
            Ok::<(), simkl::Error>(())
        })
        .await??;
        Ok(())
    }

    pub async fn disconnect_simkl(&self) -> Result<(), BridgeError> {
        let simkl = self.simkl()?;
        run(async move { simkl.disconnect().await }).await
    }
}
