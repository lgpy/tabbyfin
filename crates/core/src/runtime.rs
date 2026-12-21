//! The process-long Tokio runtime shared by core services and their shells.
//!
//! Shells spawn asynchronous work here and consume results through their own event/repaint
//! bridge; UI threads never need to await Jellyfin calls directly.

mod channel;
mod task;

pub use channel::{Receiver, Sender, channel};
pub use task::Task;

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tokio")
            .enable_all()
            .build()
            .expect("failed to start tokio runtime")
    })
}

/// Starts `fut` on the tokio runtime. Dropping the handle leaves it running; aborting it stops
/// the future at its next await.
pub fn start<F>(fut: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(fut)
}

/// Runs `fut` on the tokio runtime without waiting for it.
pub fn detach<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    drop(runtime().spawn(fut));
}
