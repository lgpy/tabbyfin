//! The exported bridge object and its host tests.
//!
//! The shell constructs one [`AndroidBridge`] per process; it owns the
//! bridge-owned clients and sessions (behind opaque handles), the request
//! registry, the session slot, the platform credential store and the
//! client identity, and spawns all real work on the bridge-owned runtime.
//!
//! Export pattern (proven by the UniFFI spike, see the crate doc): an async
//! export validates and registers synchronously, spawns the real work on the
//! bridge-owned runtime, and itself only awaits a runtime-agnostic
//! `mpsc::Receiver` — so the export future needs no Tokio context on whatever
//! thread UniFFI polls it from. Three ways out of every request
//! ([`run_request`]): the work finishes, `cancel_request` (or bridge-side
//! supersession) fires, or the shell's listener went away (its coroutine was
//! cancelled and UniFFI dropped the export future — then the work stops,
//! mirroring `task.rs`'s `Sender::closed`).
//!
//! Registry completion is owned by `run_request`, exactly once on every exit
//! path (normal, cancelled, listener-gone, panic) via a generation-checked
//! call plus a drop guard — never by the export future, which UniFFI drops on
//! Kotlin coroutine cancellation.
//!
//! Stale-mutation fencing (fixes the spike's emulator-found bug class): a
//! newer sign-in/restore claims the one logical session slot IN THE BRIDGE
//! (core [`RequestSlot`]), cancelling the older in-flight request's work with
//! reason `Superseded` — the shell does not need to cancel first. The
//! session-install mutation runs inside `slot.commit_if_current`, which
//! checks ownership and mutates under ONE lock hold, so a superseded request
//! never installs its session, even when old and new complete concurrently.
//! Caller-side response fencing (the echoed `request_id`) is preserved on top.
//!
//! Lock ordering: the slot lock may be held while taking the state lock
//! (commit path only); no path takes them in reverse, so no deadlock.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, ClientInfo};
use tabbyfin_core::session::{self, RestoreFailure, Session};
use tabbyfin_core::{CoreError, CredentialStore, RequestSlot, SlotOwner, config, server_probe};
use tokio::sync::{mpsc, oneshot};

use crate::dto::{CodedFailure, RestoreOutcome, RestoreResult, SavedAccount, ServerInfo, SessionInfo};
use crate::error::BridgeError;
use crate::live::{LiveSession, SessionListener};
use crate::requests::{CancelReason, Registration, RequestRegistry};
use crate::runtime;
use crate::store::platform_credential_store;

/// A probed server: the bridge-owned client plus the public info the probe
/// validated, which sign-in needs.
struct ProbedServer {
    client: Client,
    info: PublicSystemInfo,
}

/// All bridge-owned state under ONE lock. Clients and sessions never leave
/// the bridge; only their opaque handles cross the FFI.
struct State {
    next_handle: u64,
    clients: HashMap<u64, ProbedServer>,
    sessions: HashMap<u64, Session>,
    current: Option<u64>,
}

impl State {
    fn new() -> Self {
        Self {
            next_handle: 1,
            clients: HashMap::new(),
            sessions: HashMap::new(),
            current: None,
        }
    }

    fn alloc_handle(&mut self) -> u64 {
        let handle = self.next_handle;
        self.next_handle += 1;
        handle
    }
}

/// Builds the mirrored session DTO. Contains no token.
fn session_info(request_id: u64, session_handle: u64, session: &Session) -> SessionInfo {
    SessionInfo {
        request_id,
        session_handle,
        user_id: session.user.id.clone(),
        username: session.user.name.clone(),
        server_id: session.server.id.clone().unwrap_or_default(),
        server_name: session.server.server_name.clone(),
        url: session.client.base_url().to_string(),
        account_key: session.account_key(),
    }
}

/// The bridge object the shell constructs one of per process.
#[derive(uniffi::Object)]
pub struct AndroidBridge {
    state: Arc<Mutex<State>>,
    slot: Arc<RequestSlot>,
    requests: Arc<RequestRegistry>,
    credentials: Arc<dyn CredentialStore>,
    client_info: ClientInfo,
}

impl AndroidBridge {
    /// Rust-side constructor with an injected credential store; host tests use
    /// this. The exported constructor (`new`) wires the platform store.
    pub fn with_store(credentials: Arc<dyn CredentialStore>, device_name: String, device_id: String) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::new(Mutex::new(State::new())),
            slot: Arc::new(RequestSlot::new()),
            requests: Arc::new(RequestRegistry::default()),
            credentials,
            client_info: ClientInfo {
                client: "Tabbyfin".into(),
                device: device_name,
                device_id,
                version: env!("CARGO_PKG_VERSION").into(),
            },
        })
    }
}

#[uniffi::export]
impl AndroidBridge {
    /// Creates the bridge. On Android this wires the Keystore-backed
    /// credential store (`store.rs`): Kotlin must have called
    /// `NdkContext.initOnce(applicationContext)` first — without it the
    /// store degrades to a loudly-failing placeholder (coded errors + error
    /// logs), never a silent no-op. Host tests inject a store via
    /// `with_store` instead.
    ///
    /// `device_name`/`device_id` identify this install to the server (sent
    /// with every request in the MediaBrowser authorization header); the
    /// Android slice passes the device model and a stored per-install UUID.
    #[uniffi::constructor]
    fn new(device_name: String, device_id: String) -> Arc<Self> {
        Self::with_store(platform_credential_store(), device_name, device_id)
    }

    /// Probes a server address and returns the mirrored server info plus the
    /// opaque handle of the bridge-owned client sign-in continues with.
    ///
    /// The address may omit the scheme (HTTPS is tried first, then plain HTTP
    /// — core `server_probe::candidates`). Probe progress (ServerStarting) is
    /// traced, not yet exported — the subscriber surface is a later slice.
    pub async fn probe_server(&self, request_id: u64, address: String) -> Result<ServerInfo, BridgeError> {
        let Registration { cancel_rx, generation } = self.requests.register(request_id)?;
        let client_info = self.client_info.clone();
        let state = Arc::clone(&self.state);
        let (result_tx, mut result_rx) = mpsc::channel(1);
        let work = async move {
            let (client, server) = server_probe::probe(server_probe::candidates(&address), client_info, |progress| {
                tracing::debug!(?progress, "server probe progress");
            })
            .await
            .map_err(BridgeError::from)?;
            let mut state = state.lock().unwrap();
            let handle = state.alloc_handle();
            let server_info = ServerInfo {
                request_id,
                client_handle: handle,
                server_id: server.id.clone().unwrap_or_default(),
                server_name: server.server_name.clone(),
                // The probe validated the version is present and supported.
                version: server.version.clone().unwrap_or_default(),
                url: client.base_url().to_string(),
            };
            state.clients.insert(handle, ProbedServer { client, info: server });
            Ok(server_info)
        };
        runtime::spawn(run_request(
            work,
            cancel_rx,
            result_tx,
            Arc::clone(&self.requests),
            request_id,
            generation,
        ));
        recv_result(&mut result_rx).await
    }

    /// Authenticates on a probed client and installs the session as current.
    ///
    /// The password is used only for the request and never appears in errors,
    /// logs or DTOs. On success the token is stored bridge-side in the
    /// platform credential store under the session's account key (best-effort:
    /// a degraded store does not fail the sign-in, mirroring the legacy
    /// `raw_store` semantics; the hybrid Keystore + plaintext fallback is the
    /// Android slice).
    ///
    /// A newer sign-in/restore supersedes this one IN THE BRIDGE (see the
    /// module doc): this request then completes with the coded "superseded"
    /// error and never commits.
    pub async fn sign_in_with_password(
        &self,
        request_id: u64,
        client_handle: u64,
        username: String,
        password: String,
    ) -> Result<SessionInfo, BridgeError> {
        // Validate BEFORE registering, so a doomed request never supersedes a
        // viable one (spike lesson).
        let probed = {
            let state = self.state.lock().unwrap();
            state
                .clients
                .get(&client_handle)
                .map(|probed| (probed.client.clone(), probed.info.clone()))
        };
        let Some((client, server)) = probed else {
            return Err(BridgeError::coded("unknown_client", "bridge-error-unknown-client")
                .with_arg("client_handle", &client_handle.to_string()));
        };
        let Registration { cancel_rx, generation } = self.requests.register(request_id)?;
        let owner = SlotOwner { request_id, generation };
        // Claim the one logical session slot IN THE BRIDGE, superseding any
        // older in-flight sign-in/restore. Claim first, then cancel: the
        // cancellation must never open a window where the old owner can
        // commit after the new claim (core `RequestSlot` contract).
        if let Some(previous) = self.slot.claim(owner) {
            self.requests
                .cancel_if_current(previous.request_id, previous.generation, CancelReason::Superseded);
        }
        let state = Arc::clone(&self.state);
        let slot = Arc::clone(&self.slot);
        let credentials = Arc::clone(&self.credentials);
        let (result_tx, mut result_rx) = mpsc::channel(1);
        let work = async move {
            let session = match session::sign_in_with_password(client, username, password, server).await {
                Ok(session) => session,
                Err(error) => {
                    slot.release_if_current(owner);
                    return Err(BridgeError::from(error));
                }
            };
            // The DTO fields are cloned out before the session moves into the
            // bridge-owned map; the handle is filled in after the commit.
            let mut info = session_info(request_id, 0, &session);
            let credential = session.token_credential();
            // The fenced mutation: install the session and make it current,
            // atomically with the ownership check (core
            // `RequestSlot::commit_if_current`) — one lock hold, no
            // check-then-mutate window.
            let committed = slot.commit_if_current(owner, || {
                let mut state = state.lock().unwrap();
                let handle = state.alloc_handle();
                state.sessions.insert(handle, session);
                state.current = Some(handle);
                handle
            });
            let handle = match committed {
                Ok(handle) => handle,
                Err(error) => {
                    slot.release_if_current(owner);
                    return Err(BridgeError::from(error));
                }
            };
            slot.release_if_current(owner);
            info.session_handle = handle;
            // Best-effort token store AFTER the fenced commit: a superseded
            // request never stores.
            if let Some((account, token)) = credential
                && let Err(error) = credentials.store(&account, &token)
            {
                tracing::warn!(
                    %error,
                    "sign-in succeeded but the token store failed; restore will not find the token"
                );
            }
            Ok(info)
        };
        runtime::spawn(run_request(
            work,
            cancel_rx,
            result_tx,
            Arc::clone(&self.requests),
            request_id,
            generation,
        ));
        recv_result(&mut result_rx).await
    }

    /// Restores a saved account's session and classifies the outcome.
    ///
    /// The token is loaded bridge-side from the platform credential store —
    /// it never crosses the FFI. The store load is blocking (core's
    /// `CredentialStore` trait is blocking by design) and runs on the calling
    /// thread BEFORE the request registers: a token-less restore makes no
    /// request and never supersedes a viable in-flight sign-in. Shells should
    /// call this from an IO dispatcher.
    ///
    /// Token policy stays with the shell: an [`RestoreOutcome::Expired`]
    /// result means the shell must remove the token (a `forget_account`
    /// export is a later slice); the bridge does not delete it here.
    pub async fn restore_session(&self, request_id: u64, account: SavedAccount) -> Result<RestoreResult, BridgeError> {
        let account_key = config::account_key(&account.server_id, &account.user_id);
        let Some(token) = self.credentials.load(&account_key) else {
            return Ok(RestoreResult {
                request_id,
                outcome: RestoreOutcome::MissingToken,
            });
        };
        let Registration { cancel_rx, generation } = self.requests.register(request_id)?;
        let owner = SlotOwner { request_id, generation };
        if let Some(previous) = self.slot.claim(owner) {
            self.requests
                .cancel_if_current(previous.request_id, previous.generation, CancelReason::Superseded);
        }
        let state = Arc::clone(&self.state);
        let slot = Arc::clone(&self.slot);
        let client_info = self.client_info.clone();
        let (result_tx, mut result_rx) = mpsc::channel(1);
        let work = async move {
            let client = match Client::new(&account.url, client_info) {
                Ok(client) => client.with_token(token),
                Err(error) => {
                    slot.release_if_current(owner);
                    return Ok(RestoreResult {
                        request_id,
                        outcome: RestoreOutcome::Failed {
                            error: CodedFailure::from(CoreError::from_jellyfin(&error)),
                        },
                    });
                }
            };
            match session::restore_session(client).await {
                Ok(session) => {
                    let mut info = session_info(request_id, 0, &session);
                    let committed = slot.commit_if_current(owner, || {
                        let mut state = state.lock().unwrap();
                        let handle = state.alloc_handle();
                        state.sessions.insert(handle, session);
                        state.current = Some(handle);
                        handle
                    });
                    let handle = match committed {
                        Ok(handle) => handle,
                        Err(error) => {
                            slot.release_if_current(owner);
                            return Err(BridgeError::from(error));
                        }
                    };
                    slot.release_if_current(owner);
                    info.session_handle = handle;
                    Ok(RestoreResult {
                        request_id,
                        outcome: RestoreOutcome::Restored { session: info },
                    })
                }
                Err(error) => {
                    slot.release_if_current(owner);
                    let outcome = match session::classify_restore_failure(Some(&error)) {
                        // Unreachable in practice: a token was loaded above.
                        RestoreFailure::MissingToken => RestoreOutcome::MissingToken,
                        RestoreFailure::Expired(error) => RestoreOutcome::Expired {
                            error: CodedFailure::from(error),
                        },
                        RestoreFailure::Unreachable(error) => RestoreOutcome::Unreachable {
                            error: CodedFailure::from(error),
                        },
                        RestoreFailure::Failed(error) => RestoreOutcome::Failed {
                            error: CodedFailure::from(error),
                        },
                    };
                    Ok(RestoreResult { request_id, outcome })
                }
            }
        };
        runtime::spawn(run_request(
            work,
            cancel_rx,
            result_tx,
            Arc::clone(&self.requests),
            request_id,
            generation,
        ));
        recv_result(&mut result_rx).await
    }

    /// Cancels one in-flight request by its caller-issued ID. Returns false
    /// when no such request is in flight. The cancelled request completes
    /// with the coded "cancelled" error rather than hanging.
    ///
    /// Kotlin coroutine cancellation does NOT cancel Rust work (UniFFI drops
    /// the export future; the work stops only via the listener-gone backstop)
    /// — every async call must pair with this in the shell's cleanup path.
    pub fn cancel_request(&self, request_id: u64) -> bool {
        self.requests.cancel(request_id)
    }

    /// Starts the engine for a signed-in session. `None` for a handle that isn't one.
    pub fn open_session(&self, session_handle: u64, listener: Arc<dyn SessionListener>) -> Option<Arc<LiveSession>> {
        let session = {
            let state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            state.sessions.get(&session_handle)?.clone()
        };
        // It's the account to come back to.
        session::persist_account(&session);
        Some(LiveSession::open(session, listener))
    }
}

/// Runs one request's work on the bridge runtime with three ways out:
/// - the work finishes → its result is sent,
/// - `cancel_request` (or bridge-side supersession) fired → the coded error
///   is sent,
/// - the shell's listener went away (its coroutine was cancelled and UniFFI
///   dropped the export future, dropping this channel's receiver) → the work
///   stops and NOTHING is sent.
///
/// Registry completion happens HERE, exactly once, on every exit path — not in
/// the export future: UniFFI drops that future when the Kotlin coroutine is
/// cancelled, and a dropped future cannot run cleanup. The generation tag
/// makes completion safe against ID reuse: it can only remove THIS request's
/// entry, never a newer request's entry that reused the same ID.
async fn run_request<T: Send + 'static>(
    work: impl std::future::Future<Output = Result<T, BridgeError>> + Send + 'static,
    cancel_rx: oneshot::Receiver<CancelReason>,
    result_tx: mpsc::Sender<Result<T, BridgeError>>,
    requests: Arc<RequestRegistry>,
    request_id: u64,
    generation: u64,
) {
    // Drop-safe backstop: even if the work panics and unwinds through the
    // select, the entry is forgotten. Idempotent with the explicit call below.
    let _guard = CompletionGuard {
        requests: Arc::clone(&requests),
        request_id,
        generation,
    };

    let listener_gone = result_tx.clone();
    let outcome = tokio::select! {
        result = work => Some(result),
        res = cancel_rx => Some(Err(match res {
            Ok(reason) => reason.into_error(),
            Err(_) => BridgeError::cancelled(),
        })),
        _ = listener_gone.closed() => None,
    };

    // Forget the entry BEFORE delivering, so a reused ID can register as soon
    // as the result is on its way and a late `cancel_request` returns false.
    // (Idempotent: `cancel_request` may already have removed the entry.)
    requests.complete(request_id, generation);

    if let Some(result) = outcome {
        let _ = result_tx.send(result).await;
    }
}

/// Forgets the registry entry when `run_request` exits by any path, including
/// a panic unwinding through it. Generation-checked, so it can never remove a
/// newer request's entry that reused the ID.
struct CompletionGuard {
    requests: Arc<RequestRegistry>,
    request_id: u64,
    generation: u64,
}

impl Drop for CompletionGuard {
    fn drop(&mut self) {
        self.requests.complete(self.request_id, self.generation);
    }
}

/// Awaits the request's result. Registry completion is deliberately NOT done
/// here: this future lives inside the export future, which UniFFI drops when
/// the Kotlin coroutine is cancelled — `run_request` owns exactly-once
/// completion instead (see above).
async fn recv_result<T>(result_rx: &mut mpsc::Receiver<Result<T, BridgeError>>) -> Result<T, BridgeError> {
    result_rx
        .recv()
        .await
        .unwrap_or_else(|| Err(BridgeError::coded("dropped", "bridge-error-dropped")))
}

#[cfg(test)]
impl AndroidBridge {
    /// Test probe: how many requests are registered right now.
    fn in_flight_requests(&self) -> usize {
        self.requests.in_flight_len()
    }

    /// Test probe: the handle of the current session, if any — the committed
    /// mutation the stale-mutation regression asserts on.
    fn current_session_handle(&self) -> Option<u64> {
        self.state.lock().unwrap().current
    }

    /// Test probe: how many sessions were actually installed (i.e. how many
    /// commit mutations ran).
    fn committed_session_count(&self) -> usize {
        self.state.lock().unwrap().sessions.len()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;
    use std::time::{Duration, Instant};

    use wiremock::matchers::{body_partial_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::dto::RestoreOutcome;

    const PUBLIC_INFO: &str = include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json");
    const AUTHENTICATE: &str = include_str!("../../jellyfin/tests/fixtures/12.2/authenticate.json");
    const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";
    const USER_ID: &str = "404bcc4911024851afa0bb88dc53cdf8";
    const ACCOUNT_KEY: &str = "a93d3c61bce64f4d8e8456ddf14de713/404bcc4911024851afa0bb88dc53cdf8";
    const FIXTURE_TOKEN: &str = "00000000000000000000000000000000";

    /// An in-memory `CredentialStore` fake — the host stand-in for the
    /// Android Keystore store (a later slice).
    #[derive(Default)]
    pub(crate) struct FakeStore {
        tokens: StdMutex<HashMap<String, String>>,
    }

    impl FakeStore {
        fn seed(&self, account: &str, token: &str) {
            self.tokens.lock().unwrap().insert(account.into(), token.into());
        }

        fn stored(&self, account: &str) -> Option<String> {
            self.tokens.lock().unwrap().get(account).cloned()
        }
    }

    impl CredentialStore for FakeStore {
        fn load(&self, account: &str) -> Option<String> {
            self.tokens.lock().unwrap().get(account).cloned()
        }

        fn store(&self, account: &str, token: &str) -> Result<(), CoreError> {
            self.tokens.lock().unwrap().insert(account.into(), token.into());
            Ok(())
        }

        fn delete(&self, account: &str) {
            self.tokens.lock().unwrap().remove(account);
        }
    }

    fn bridge(store: Arc<FakeStore>) -> Arc<AndroidBridge> {
        AndroidBridge::with_store(store, "test-device".into(), "test-device-id".into())
    }

    fn coded_code(err: &BridgeError) -> &str {
        match err {
            BridgeError::Coded { code, .. } => code,
        }
    }

    fn coded_message_id(err: &BridgeError) -> &str {
        match err {
            BridgeError::Coded { message_id, .. } => message_id,
        }
    }

    fn saved_account(url: &str) -> SavedAccount {
        SavedAccount {
            url: url.into(),
            server_id: SERVER_ID.into(),
            user_id: USER_ID.into(),
            username: "dev".into(),
            server_name: Some("tabbyfin dev".into()),
        }
    }

    async fn mount_public_info(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .mount(server)
            .await;
    }

    /// Mounts the auth endpoint answering 200 with the fixture, optionally
    /// delayed, optionally only for one username.
    async fn mount_auth(server: &MockServer, delay: Duration, username: Option<&str>) {
        let mut mock = Mock::given(method("POST")).and(path("/Users/AuthenticateByName"));
        if let Some(username) = username {
            mock = mock.and(body_partial_json(serde_json::json!({"Username": username})));
        }
        mock.respond_with(
            ResponseTemplate::new(200)
                .set_body_string(AUTHENTICATE)
                .set_delay(delay),
        )
        .mount(server)
        .await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn probe_returns_the_mirrored_server_info_and_the_request_shape() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .expect(1)
            .mount(&server)
            .await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let info = bridge.probe_server(1, server.uri()).await.expect("the probe connects");

        assert_eq!(info.request_id, 1);
        assert!(info.client_handle > 0, "the client handle is opaque but allocated");
        assert_eq!(info.server_id, SERVER_ID);
        assert_eq!(info.server_name.as_deref(), Some("tabbyfin dev"));
        assert_eq!(info.version, "12.2.0");
        // The normalized base URL keeps the trailing slash.
        assert_eq!(info.url, format!("{}/", server.uri()));

        let requests = server.received_requests().await.expect("the request was recorded");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        let authorization = requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the client identity header");
        assert!(
            authorization.contains(r#"MediaBrowser Client="Tabbyfin""#),
            "{authorization}"
        );
        assert!(authorization.contains(r#"Device="test-device""#), "{authorization}");
        assert!(
            authorization.contains(r#"DeviceId="test-device-id""#),
            "{authorization}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn probe_failures_are_coded() {
        let bridge = bridge(Arc::new(FakeStore::default()));

        // A closed local port refuses both candidates (https, then http).
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local address");
        let address = listener.local_addr().expect("the local address").to_string();
        drop(listener);
        let err = bridge
            .probe_server(2, address)
            .await
            .expect_err("the port refuses the connection");
        assert_eq!(coded_code(&err), "connect");
        assert_eq!(coded_message_id(&err), "shell-error-connect");
        // Nothing is in flight any more: a late cancel cannot hit anything.
        assert!(!bridge.cancel_request(2));

        // A server that answers 404 is not Jellyfin.
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        let err = bridge
            .probe_server(3, server.uri())
            .await
            .expect_err("a 404 is not Jellyfin");
        assert_eq!(coded_code(&err), "not-jellyfin");
        assert_eq!(coded_message_id(&err), "login-not-jellyfin");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wrong_password_is_a_coded_error_without_secret_leakage() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(401).set_body_string("unauthorized secret"))
            .expect(1)
            .mount(&server)
            .await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let err = bridge
            .sign_in_with_password(2, probed.client_handle, "dev".into(), "wrong-password".into())
            .await
            .expect_err("the server rejects the password");
        match &err {
            BridgeError::Coded { code, message_id, args } => {
                assert_eq!(code, "wrong-credentials");
                assert_eq!(message_id, "login-wrong-credentials");
                assert!(args.is_empty(), "wrong-credentials carries no args: {args:?}");
            }
        }
        let debug = format!("{err:?}");
        assert!(!debug.contains("wrong-password"), "the password leaked: {debug}");
        assert!(
            !debug.contains("unauthorized secret"),
            "the response body leaked: {debug}"
        );

        // The auth request carried the credentials in its JSON body.
        let requests = server.received_requests().await.expect("the requests were recorded");
        let auth = requests
            .iter()
            .find(|request| request.url.path() == "/Users/AuthenticateByName")
            .expect("the auth request");
        let body: serde_json::Value = serde_json::from_slice(&auth.body).expect("the body is JSON");
        assert_eq!(body["Username"], "dev");
        assert_eq!(body["Pw"], "wrong-password");

        // A server failure keeps its args intact and still leaks nothing.
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        Mock::given(method("POST"))
            .and(path("/Users/AuthenticateByName"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;
        let probed = bridge.probe_server(3, server.uri()).await.expect("the probe connects");
        let err = bridge
            .sign_in_with_password(4, probed.client_handle, "dev".into(), "correct-password".into())
            .await
            .expect_err("the server failure is returned");
        match &err {
            BridgeError::Coded { code, message_id, args } => {
                assert_eq!(code, "status");
                assert_eq!(message_id, "shell-error-status");
                assert_eq!(args.get("status").map(String::as_str), Some("500"));
            }
        }
        let debug = format!("{err:?}");
        assert!(!debug.contains("correct-password"), "the password leaked: {debug}");
        assert!(
            !debug.contains("secret response body"),
            "the response body leaked: {debug}"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn successful_sign_in_returns_the_mirrored_session_dto() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        mount_auth(&server, Duration::ZERO, None).await;

        let store = Arc::new(FakeStore::default());
        let bridge = bridge(Arc::clone(&store));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let session = bridge
            .sign_in_with_password(2, probed.client_handle, "dev".into(), "dev".into())
            .await
            .expect("the fixture authenticates the user");

        assert_eq!(session.request_id, 2);
        assert!(session.session_handle > 0);
        assert_ne!(session.session_handle, probed.client_handle);
        assert_eq!(session.user_id, USER_ID);
        assert_eq!(session.username, "dev");
        assert_eq!(session.server_id, SERVER_ID);
        assert_eq!(session.server_name.as_deref(), Some("tabbyfin dev"));
        assert_eq!(session.account_key, ACCOUNT_KEY);
        assert_eq!(session.url, format!("{}/", server.uri()));

        // No token in the DTO; the token reached the store under the account key.
        let debug = format!("{session:?}");
        assert!(
            !debug.contains(FIXTURE_TOKEN),
            "the access token leaked into the DTO: {debug}"
        );
        assert_eq!(store.stored(ACCOUNT_KEY).as_deref(), Some(FIXTURE_TOKEN));

        // The committed mutation is observable: the session is current.
        assert_eq!(bridge.current_session_handle(), Some(session.session_handle));
        assert_eq!(bridge.committed_session_count(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restore_classifies_a_restored_session() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        let auth: serde_json::Value = serde_json::from_str(AUTHENTICATE).expect("the fixture is JSON");
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(200).set_body_json(auth["User"].clone()))
            .expect(1)
            .mount(&server)
            .await;

        let store = Arc::new(FakeStore::default());
        store.seed(ACCOUNT_KEY, "saved-token");
        let bridge = bridge(store);
        let result = bridge
            .restore_session(1, saved_account(&server.uri()))
            .await
            .expect("the restore runs");
        assert_eq!(result.request_id, 1);
        match &result.outcome {
            RestoreOutcome::Restored { session } => {
                assert_eq!(session.request_id, 1);
                assert_eq!(session.user_id, USER_ID);
                assert_eq!(session.username, "dev");
                assert_eq!(session.server_id, SERVER_ID);
                assert_eq!(session.account_key, ACCOUNT_KEY);
                assert_eq!(bridge.current_session_handle(), Some(session.session_handle));
            }
            other => panic!("expected Restored, got {other:?}"),
        }

        // Both restore requests carried the saved token.
        let requests = server.received_requests().await.expect("the requests were recorded");
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/System/Info/Public");
        assert_eq!(requests[1].url.path(), "/Users/Me");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("the saved token authenticates the request");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restore_classifies_an_expired_token() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        Mock::given(method("GET"))
            .and(path("/Users/Me"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;

        let store = Arc::new(FakeStore::default());
        store.seed(ACCOUNT_KEY, "expired-token");
        let bridge = bridge(store);
        let result = bridge
            .restore_session(1, saved_account(&server.uri()))
            .await
            .expect("the restore runs");
        match &result.outcome {
            RestoreOutcome::Expired { error } => {
                assert_eq!(error.code, "unauthorized");
                assert_eq!(error.message_id, "shell-error-expired");
            }
            other => panic!("expected Expired, got {other:?}"),
        }
        // Nothing was committed; token removal stays with the shell.
        assert_eq!(bridge.current_session_handle(), None);
        assert_eq!(bridge.committed_session_count(), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restore_classifies_an_unreachable_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local address");
        let url = format!("http://{}", listener.local_addr().expect("the local address"));
        drop(listener);

        let store = Arc::new(FakeStore::default());
        store.seed(ACCOUNT_KEY, "saved-token");
        let bridge = bridge(store);
        let result = bridge
            .restore_session(1, saved_account(&url))
            .await
            .expect("the restore runs");
        match &result.outcome {
            RestoreOutcome::Unreachable { error } => {
                assert_eq!(error.code, "connect");
                assert_eq!(error.message_id, "shell-error-connect");
            }
            other => panic!("expected Unreachable, got {other:?}"),
        }
        assert_eq!(bridge.current_session_handle(), None);
        assert_eq!(bridge.committed_session_count(), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restore_without_a_stored_token_makes_no_request() {
        let server = MockServer::start().await;
        let bridge = bridge(Arc::new(FakeStore::default()));
        let result = bridge
            .restore_session(1, saved_account(&server.uri()))
            .await
            .expect("the restore runs");
        assert!(matches!(result.outcome, RestoreOutcome::MissingToken));
        assert_eq!(
            server.received_requests().await.expect("requests are recorded").len(),
            0,
            "no request is made without a token"
        );
        // Nothing was registered: a late cancel cannot hit anything.
        assert!(!bridge.cancel_request(1));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restore_classifies_other_failures_with_args_intact() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(500).set_body_string("secret response body"))
            .expect(1)
            .mount(&server)
            .await;

        let store = Arc::new(FakeStore::default());
        store.seed(ACCOUNT_KEY, "saved-token");
        let bridge = bridge(store);
        let result = bridge
            .restore_session(1, saved_account(&server.uri()))
            .await
            .expect("the restore runs");
        match &result.outcome {
            RestoreOutcome::Failed { error } => {
                assert_eq!(error.code, "status");
                assert_eq!(error.message_id, "shell-error-status");
                assert_eq!(error.args.get("status").map(String::as_str), Some("500"));
            }
            other => panic!("expected Failed, got {other:?}"),
        }
        let debug = format!("{:?}", result.outcome);
        assert!(
            !debug.contains("secret response body"),
            "the response body leaked: {debug}"
        );
        assert!(!debug.contains("saved-token"), "the token leaked: {debug}");
        assert_eq!(bridge.current_session_handle(), None);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancelling_an_in_flight_sign_in_delivers_the_coded_cancelled_error() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        mount_auth(&server, Duration::from_secs(10), None).await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let pending = {
            let bridge = Arc::clone(&bridge);
            let handle = probed.client_handle;
            tokio::spawn(async move {
                bridge
                    .sign_in_with_password(9, handle, "dev".into(), "dev".into())
                    .await
            })
        };
        // Give the request time to register and claim the slot.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(bridge.in_flight_requests(), 1);

        assert!(bridge.cancel_request(9));
        let err = pending.await.unwrap().unwrap_err();
        assert_eq!(coded_code(&err), "cancelled");
        assert_eq!(coded_message_id(&err), "bridge-error-cancelled");
        // Nothing is in flight any more, and nothing was committed.
        assert!(!bridge.cancel_request(9));
        assert_eq!(bridge.current_session_handle(), None);
        assert_eq!(bridge.committed_session_count(), 0);
    }

    /// The deterministic regression for the spike's emulator-found
    /// stale-mutation bug, reproducing the original request-3/request-4
    /// ordering: the NEW request is accepted first, and the OLD request (10 s
    /// latency — it would finish much later) tries to complete afterwards.
    /// Bridge-side supersession must reject the old request cleanly and the
    /// stale mutation must NEVER run.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_late_sign_in_cannot_commit_over_a_newer_request() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        // The old request's auth hangs for 10 s; the new request's answers at once.
        mount_auth(&server, Duration::from_secs(10), Some("slow")).await;
        mount_auth(&server, Duration::ZERO, Some("fast")).await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let handle = probed.client_handle;

        // Old request (the original request 3): claims the slot, then hangs.
        let old = {
            let bridge = Arc::clone(&bridge);
            tokio::spawn(async move {
                bridge
                    .sign_in_with_password(3, handle, "slow".into(), "dev".into())
                    .await
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(bridge.in_flight_requests(), 1);

        // New request (the original request 4): claiming the slot supersedes
        // the old request IN THE BRIDGE — no shell cancel needed.
        let new = {
            let bridge = Arc::clone(&bridge);
            tokio::spawn(async move {
                bridge
                    .sign_in_with_password(4, handle, "fast".into(), "dev".into())
                    .await
            })
        };

        // The new request is accepted first.
        let started = new.await.unwrap().expect("the new sign-in succeeds");

        // The old request is rejected cleanly and PROMPTLY (superseded at
        // claim time — not after its 10 s latency would have elapsed).
        let old_err = tokio::time::timeout(Duration::from_secs(2), old)
            .await
            .expect("the superseded request must be rejected promptly, not after its latency")
            .unwrap()
            .unwrap_err();
        assert_eq!(coded_code(&old_err), "superseded");
        assert_eq!(coded_message_id(&old_err), "shell-error-superseded");

        // The stale mutation NEVER ran — probed at the mutation itself, not
        // just at the returned response: exactly one session was installed,
        // the new one, and it is current.
        assert_eq!(bridge.committed_session_count(), 1);
        assert_eq!(bridge.current_session_handle(), Some(started.session_handle));

        // Generation-safe request-ID reuse is preserved: the stale ID
        // registers again cleanly and becomes the latest session.
        let again = bridge
            .sign_in_with_password(3, handle, "fast".into(), "dev".into())
            .await
            .expect("the reused id signs in");
        assert_eq!(bridge.committed_session_count(), 2);
        assert_eq!(bridge.current_session_handle(), Some(again.session_handle));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_newer_sign_in_overwrites_a_committed_session() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        mount_auth(&server, Duration::ZERO, None).await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let handle = probed.client_handle;

        let first = bridge
            .sign_in_with_password(2, handle, "dev".into(), "dev".into())
            .await
            .expect("the first sign-in succeeds");
        assert_eq!(bridge.current_session_handle(), Some(first.session_handle));

        // The first request committed and released the slot, so the second
        // claims it fresh — no supersession, both succeed.
        let second = bridge
            .sign_in_with_password(3, handle, "dev".into(), "dev".into())
            .await
            .expect("the second sign-in succeeds");
        assert_ne!(first.session_handle, second.session_handle);
        assert_eq!(bridge.committed_session_count(), 2);
        assert_eq!(bridge.current_session_handle(), Some(second.session_handle));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dropping_the_export_future_frees_the_request_id_via_listener_gone() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        mount_auth(&server, Duration::from_secs(10), None).await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let handle = probed.client_handle;

        // A 10 s auth delay keeps the work pending, so within this test the
        // ONLY way run_request's select can resolve is listener-gone (no
        // cancel is sent, the work cannot finish): the assertions are
        // deterministic, not timing races.
        let export = {
            let bridge = Arc::clone(&bridge);
            tokio::spawn(async move {
                bridge
                    .sign_in_with_password(77, handle, "dev".into(), "dev".into())
                    .await
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(bridge.in_flight_requests(), 1);

        // Simulate UniFFI dropping the export future after Kotlin coroutine
        // cancellation: aborting the task drops the future — and with it
        // recv_result and the mpsc receiver — mid-request.
        export.abort();
        let _ = export.await; // JoinError (cancelled); the future is dropped now.

        // run_request notices the listener is gone and must complete the
        // registry entry ITSELF: recv_result was dropped with the export
        // future and cannot. Wait for the reap (generous timeout; the work
        // cannot finish for 10 s, so entry-gone here can only come from the
        // listener-gone branch resolving the select, which also drops the
        // work future — that is the "work stops" proof).
        let deadline = Instant::now() + Duration::from_secs(2);
        while bridge.in_flight_requests() != 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            bridge.in_flight_requests(),
            0,
            "listener-gone did not complete the registry entry"
        );

        // The registry entry is gone: a late cancel_request returns false, not
        // a spurious true.
        assert!(!bridge.cancel_request(77));
        // No session was committed: the work was dropped with the select
        // before its 10 s latency elapsed.
        assert_eq!(bridge.committed_session_count(), 0);
        assert_eq!(bridge.current_session_handle(), None);

        // The reused ID is NOT fenced by a stale entry — it registers and
        // completes normally.
        let probed = bridge
            .probe_server(77, server.uri())
            .await
            .expect("the reused id probes");
        assert_eq!(probed.request_id, 77);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_duplicate_in_flight_request_id_is_rejected() {
        let server = MockServer::start().await;
        mount_public_info(&server).await;
        mount_auth(&server, Duration::from_secs(10), Some("slow")).await;
        mount_auth(&server, Duration::ZERO, Some("fast")).await;

        let bridge = bridge(Arc::new(FakeStore::default()));
        let probed = bridge.probe_server(1, server.uri()).await.expect("the probe connects");
        let handle = probed.client_handle;

        let first = {
            let bridge = Arc::clone(&bridge);
            tokio::spawn(async move {
                bridge
                    .sign_in_with_password(7, handle, "slow".into(), "dev".into())
                    .await
            })
        };
        // Give the first request time to register.
        tokio::time::sleep(Duration::from_millis(50)).await;

        // The duplicate is rejected BEFORE claiming the slot: the first
        // request keeps its ownership.
        let err = bridge
            .sign_in_with_password(7, handle, "fast".into(), "dev".into())
            .await
            .unwrap_err();
        assert_eq!(coded_code(&err), "duplicate_request_id");
        assert_eq!(bridge.in_flight_requests(), 1);

        // Cleanup: cancel the first request so the test does not linger.
        assert!(bridge.cancel_request(7));
        let err = first.await.unwrap().unwrap_err();
        assert_eq!(coded_code(&err), "cancelled");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_unknown_client_handle_is_a_coded_error() {
        let bridge = bridge(Arc::new(FakeStore::default()));
        let err = bridge
            .sign_in_with_password(1, 999, "dev".into(), "dev".into())
            .await
            .unwrap_err();
        assert_eq!(coded_code(&err), "unknown_client");
        // Rejected before registering: nothing in flight, no slot claimed.
        assert_eq!(bridge.in_flight_requests(), 0);
        assert!(!bridge.cancel_request(1));
        assert_eq!(bridge.committed_session_count(), 0);
    }
}
