//! Generation/stop gates for asynchronous playback-open work.
//!
//! Creating a resource or running an engine mutation is not itself cancellable here. The gate
//! checks before and after the awaited work so a superseded open drops successful results and
//! suppresses stale errors instead of using them. Requested transcodes are cleaned up at the
//! Jellyfin edge; no player, UI, or app session type crosses this interface.

use futures_util::FutureExt;
use jellyfin::{Client, PlayMethod};
use tokio::sync::oneshot;

use super::FencedSender;

/// Samples generation ownership and a replacement/sign-out stop without waiting, before proxy or
/// player creation. Supersession or a requested stop cleans up any negotiated transcode and
/// returns true; no playback report exists yet. A pending stop on a current generation leaves the
/// receiver untouched for the event loop's quit-and-drain path.
pub async fn cancel_open_before_player<R, C>(
    stop: &mut oneshot::Receiver<()>,
    fence: &FencedSender<R, C>,
    client: &Client,
    method: PlayMethod,
    play_session_id: Option<&str>,
) -> bool {
    let stopped = stop.now_or_never().is_some();
    if fence.is_live_current() && !stopped {
        return false;
    }
    if let (PlayMethod::Transcode, Some(id)) = (method, play_session_id) {
        report_or_log(client.stop_transcoding(id).await, "transcode stop");
    }
    true
}

/// The result of creating an open resource and then checking its generation.
pub enum OpenResource<T> {
    Ready(T),
    Stopped,
}

/// Gates a created resource before its first use. Creation has already happened when the gate
/// runs: supersession drops a successful resource and suppresses a stale creation error, while a
/// current generation keeps the resource or returns the original error unchanged.
pub async fn open_resource<T, E, R, C>(
    create: impl std::future::Future<Output = Result<T, E>>,
    stop: &mut oneshot::Receiver<()>,
    fence: &FencedSender<R, C>,
    client: &Client,
    method: PlayMethod,
    play_session_id: Option<&str>,
) -> Result<OpenResource<T>, E> {
    let resource = create.await;
    if cancel_open_before_player(stop, fence, client, method, play_session_id).await {
        return Ok(OpenResource::Stopped);
    }
    match resource {
        Ok(resource) => Ok(OpenResource::Ready(resource)),
        Err(error) => Err(error),
    }
}

/// Generation/stop checks around one player-open mutation.
pub struct OpenGate<'a, R, C> {
    pub stop: &'a mut oneshot::Receiver<()>,
    pub fence: &'a FencedSender<R, C>,
    pub client: &'a Client,
    pub method: PlayMethod,
    pub play_session_id: Option<&'a str>,
}

impl<R, C> OpenGate<'_, R, C> {
    /// Runs a mutation only while this open is current. The post-check discards a result or
    /// suppresses an error when supersession or a stop arrived during the mutation itself.
    pub async fn run<T, E>(
        &mut self,
        mutation: impl std::future::Future<Output = Result<T, E>>,
    ) -> Result<OpenResource<T>, E> {
        if self.stopped().await {
            return Ok(OpenResource::Stopped);
        }
        let result = mutation.await;
        if self.stopped().await {
            return Ok(OpenResource::Stopped);
        }
        result.map(OpenResource::Ready)
    }

    /// Whether this open was superseded or stopped, including any negotiated-transcode cleanup.
    pub async fn stopped(&mut self) -> bool {
        cancel_open_before_player(self.stop, self.fence, self.client, self.method, self.play_session_id).await
    }
}

fn report_or_log(result: jellyfin::Result<()>, what: &str) {
    if let Err(err) = result {
        tracing::warn!("playback {what} report failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use jellyfin::{Client, ClientInfo, PlayMethod};
    use tokio::sync::{mpsc, oneshot};

    use super::{OpenGate, OpenResource, open_resource};
    use crate::playback::SessionBook;

    fn client_info() -> ClientInfo {
        ClientInfo {
            client: "Tabbyfin".into(),
            device: "test".into(),
            device_id: "open-gate-contract".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    #[tokio::test]
    async fn gates_preserve_current_results_and_fence_stale_work_without_app_types() {
        let client = Client::new("http://127.0.0.1:1", client_info()).unwrap();
        let mut book = SessionBook::<()>::new();
        let first = book.start();
        let (stale_tx, _stale_rx) = mpsc::unbounded_channel::<()>();
        let stale_fence = book.fenced_sender(first, stale_tx);
        let second = book.start();
        let (current_tx, _current_rx) = mpsc::unbounded_channel::<()>();
        let current_fence = book.fenced_sender(second, current_tx);
        let (_stop_tx, mut stop_rx) = oneshot::channel();

        let stale = open_resource(
            async { Err::<(), String>("stale creation error".into()) },
            &mut stop_rx,
            &stale_fence,
            &client,
            PlayMethod::DirectPlay,
            None,
        )
        .await;
        assert!(matches!(stale, Ok(OpenResource::Stopped)));

        let current = open_resource(
            async { Err::<(), String>("current creation error".into()) },
            &mut stop_rx,
            &current_fence,
            &client,
            PlayMethod::DirectPlay,
            None,
        )
        .await;
        assert!(matches!(current, Err(error) if error == "current creation error"));

        let ready = open_resource(
            async { Ok::<_, String>(42) },
            &mut stop_rx,
            &current_fence,
            &client,
            PlayMethod::DirectPlay,
            None,
        )
        .await;
        assert!(matches!(ready, Ok(OpenResource::Ready(42))));

        let mut called = false;
        {
            let mut open = OpenGate {
                stop: &mut stop_rx,
                fence: &stale_fence,
                client: &client,
                method: PlayMethod::DirectPlay,
                play_session_id: None,
            };
            let result = open
                .run(async {
                    called = true;
                    Ok::<(), String>(())
                })
                .await;
            assert!(matches!(result, Ok(OpenResource::Stopped)));
        }
        assert!(!called, "the stale pre-check skipped the mutation");

        let mut open = OpenGate {
            stop: &mut stop_rx,
            fence: &current_fence,
            client: &client,
            method: PlayMethod::DirectPlay,
            play_session_id: None,
        };
        let error = open
            .run(async { Err::<(), String>("current mutation error".into()) })
            .await;
        assert!(matches!(error, Err(error) if error == "current mutation error"));
    }
}
