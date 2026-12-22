//! The bridge-owned, long-lived Tokio runtime.
//!
//! Mirrors `crates/app/src/runtime.rs` and the UniFFI spike (`runtime.rs`): one
//! multi-thread runtime for the life of the process, created lazily. All real
//! async work — probes, sign-ins, restores — is spawned here.
//!
//! The UniFFI export futures themselves only await runtime-agnostic tokio
//! channels (`mpsc::Receiver::recv`), never Tokio-context primitives, because
//! UniFFI 0.33 pull-polls export futures on the CALLER's thread (the Kotlin
//! coroutine), not on a runtime of ours. That is also why the `uniffi` "tokio"
//! feature (async-compat) is not enabled.

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

pub fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tabbyfin-android-bridge")
            .enable_all()
            .build()
            .expect("failed to start the bridge tokio runtime")
    })
}

/// Starts `fut` on the bridge runtime. Dropping the handle leaves it running.
pub fn spawn<F>(fut: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(fut)
}
