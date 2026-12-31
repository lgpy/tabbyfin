//! Headless server-address and sign-in probe harness.
//!
//! This is not a production sign-in screen or network controller. Enter/C/E/F inject fixture
//! responses into the shared pure policies; P starts the real core probe, including its requests
//! and startup-retry sleep, on the existing core runtime. Rune's setup waker and poll hook deliver
//! progress and the final result. Credential storage, localization, navigation, and production text
//! editing stay with the shell. Enter/C/E/F/P are fixture inputs, not proposed production bindings.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use jellyfin::models::PublicSystemInfo;
use jellyfin::{Client, ClientInfo, Error};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, Waker, col, text};
use tabbyfin_core::CoreError;
use tabbyfin_core::runtime::Task;
use tabbyfin_core::server_probe::{self, ProbeErrorAction, ProbeProgress};

/// Shell-owned inputs around the shared server-probe policies.
#[derive(Default)]
pub struct State {
    pub input: String,
    pub server: Option<PublicSystemInfo>,
    /// One fixture error: the outer None means no input; the inner None is no recorded error.
    pub error: Option<Option<Error>>,
    pub elapsed: Duration,
    wake: Option<Waker>,
    task: Option<Task<Result<(Client, PublicSystemInfo), CoreError>>>,
    client: Option<Client>,
    generation: u64,
    progress: Arc<Mutex<Vec<(u64, ProbeProgress)>>>,
    urls: Vec<String>,
    action: Option<String>,
    action_history: Vec<String>,
}

impl State {
    /// Projects core's URL candidates without parsing or requesting them.
    fn candidate_urls(&mut self) {
        self.urls = server_probe::candidates(&self.input);
        self.action = None;
    }

    /// Projects version validation without connecting to the server.
    fn version(&mut self) {
        let server = self.server.take().expect("the fixture supplies one server response");
        self.action = Some(match server_probe::probe_version(&server) {
            Ok(version) => format!("supported-{version}"),
            Err(error) => format!("failed-{}", error.code),
        });
    }

    /// Projects one request-error action without sleeping or trying another URL.
    fn error_action(&mut self) {
        let error = self.error.take().expect("the fixture supplies one request error");
        let error = error.as_ref().expect("an error action needs a request error");
        self.action = Some(match server_probe::probe_error_action(error, self.elapsed) {
            ProbeErrorAction::RetryStarting => "retry-starting".to_owned(),
            ProbeErrorAction::RefuseCertificate(error) => format!("certificate-{}", error.code),
            ProbeErrorAction::NextCandidate => "next-candidate".to_owned(),
        });
    }

    /// Projects the final failure without rendering it in a shell locale.
    fn final_failure(&mut self) {
        let error = self.error.take().expect("the fixture supplies one final error");
        self.action = Some(format!("failed-{}", server_probe::probe_failure(error.as_ref()).code));
    }

    /// Starts the real shared probe with candidates derived from the shell's address input.
    fn start_probe(&mut self) {
        self.task = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.client = None;
        self.server = None;
        self.action = Some("probing".to_owned());
        self.urls = server_probe::candidates(&self.input);
        let candidates = self.urls.clone();
        let progress = Arc::clone(&self.progress);
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        let reported = wake.clone();
        self.task = Some(Task::spawn(move || wake(), async move {
            server_probe::probe(
                candidates,
                ClientInfo {
                    client: "Tabbyfin".into(),
                    device: "test".into(),
                    device_id: "rune-probe-test".into(),
                    version: env!("CARGO_PKG_VERSION").into(),
                },
                move |event| {
                    progress
                        .lock()
                        .expect("the progress log is not poisoned")
                        .push((generation, event));
                    reported();
                },
            )
            .await
        }));
    }
}

fn setup(state: &mut State, wake: Waker) {
    state.wake = Some(wake);
}

/// Delivers progress and the final core probe result through Rune's ordinary poll hook.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let events = {
        let mut progress = state.progress.lock().expect("the progress log is not poisoned");
        std::mem::take(&mut *progress)
    };
    let current_generation = state.generation;
    let mut changed = false;
    for (generation, event) in events {
        if generation != current_generation {
            continue;
        }
        let action = format!("progress-{event:?}");
        state.action = Some(action.clone());
        state.action_history.push(action);
        changed = true;
    }
    if let Some(result) = state.task.as_mut().and_then(Task::poll) {
        state.task = None;
        let action = match result {
            Ok((client, server)) => {
                state.client = Some(client);
                state.server = Some(server);
                "connected".to_owned()
            }
            Err(error) => format!("failed-{}", error.code),
        };
        state.action = Some(action.clone());
        state.action_history.push(action);
        changed = true;
    }
    changed
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    for (index, url) in state.urls.iter().enumerate() {
        page = page.child(text(url.as_str()).key(format!("candidate-{index}-{url}")));
    }
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    if let (Some(client), Some(server)) = (&state.client, &state.server) {
        let url = client.base_url().to_string();
        let server_id = server.id.clone().unwrap_or_default();
        page = page
            .child(text(url.as_str()).key(format!("url-{url}")))
            .child(text(server_id.as_str()).key(format!("server-{server_id}")));
    }
    page
}

/// Enter/C/E/F/P are only fixture input mappings around the shared probe policies.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Enter => {
            state.version();
            true
        }
        Key::Text(text) if text == "c" => {
            state.candidate_urls();
            true
        }
        Key::Text(text) if text == "e" => {
            state.error_action();
            true
        }
        Key::Text(text) if text == "f" => {
            state.final_failure();
            true
        }
        Key::Text(text) if text == "p" => {
            state.start_probe();
            true
        }
        _ => false,
    }
}

/// The Rune app specification used by the headless integration tests.
pub fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(
            "Tabbyfin Rune server probe harness",
            (320.0, 240.0),
            State::default,
            view,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use jellyfin::Error;
    use jellyfin::models::PublicSystemInfo;
    use rune::{Env, Mods};
    use tabbyfin_core::server_probe::STARTUP_WAIT;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    const PUBLIC_INFO: &str = include_str!("../../jellyfin/tests/fixtures/12.2/public_info.json");
    const SERVER_ID: &str = "a93d3c61bce64f4d8e8456ddf14de713";

    fn info(version: Option<&str>) -> PublicSystemInfo {
        PublicSystemInfo {
            id: None,
            server_name: None,
            version: version.map(str::to_owned),
            product_name: None,
            local_address: None,
            startup_wizard_completed: Some(true),
        }
    }

    fn runtime() -> rune::Runtime<State> {
        let mut rt = spec()
            .with_state(State::default())
            .headless_runtime((320.0, 240.0), Env::new(true, 1.0));
        rt.step_headless(0.0);
        rt
    }

    fn async_runtime() -> (rune::Runtime<State>, Arc<AtomicUsize>) {
        let mut rt = runtime();
        assert!(rt.state.wake.is_some(), "Rune setup supplies the task waker");
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&wakes);
        let waker: Waker = Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        rt.state.wake = Some(waker.clone());
        rt.set_live_waker(waker);
        (rt, wakes)
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn candidates(rt: &mut rune::Runtime<State>, input: &str) {
        rt.update(|state, _| state.input = input.to_owned());
        press(rt, Key::Text("c".to_owned()));
    }

    fn version(rt: &mut rune::Runtime<State>, server: PublicSystemInfo) {
        rt.update(|state, _| state.server = Some(server));
        press(rt, Key::Enter);
    }

    fn error_action(rt: &mut rune::Runtime<State>, error: Error, elapsed: Duration) {
        rt.update(|state, _| {
            state.error = Some(Some(error));
            state.elapsed = elapsed;
        });
        press(rt, Key::Text("e".to_owned()));
    }

    fn final_failure(rt: &mut rune::Runtime<State>, error: Option<Error>) {
        rt.update(|state, _| state.error = Some(error));
        press(rt, Key::Text("f".to_owned()));
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    fn configure(rt: &mut rune::Runtime<State>, input: String) {
        rt.update(|state, _| state.input = input);
    }

    fn step_until(rt: &mut rune::Runtime<State>, done: impl Fn(&rune::Runtime<State>) -> bool) {
        let started = Instant::now();
        loop {
            rt.step_headless(0.01);
            if done(rt) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "timed out with elements {:?}",
                keys(rt, "")
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn candidate_input_projects_https_then_http_fallback() {
        let mut rt = runtime();
        candidates(&mut rt, "jellyfin.example.com");
        assert_eq!(
            keys(&rt, "candidate-"),
            [
                "candidate-0-https://jellyfin.example.com",
                "candidate-1-http://jellyfin.example.com",
            ]
        );
        candidates(&mut rt, "http://192.168.1.10:8096");
        assert_eq!(keys(&rt, "candidate-"), ["candidate-0-http://192.168.1.10:8096"]);
    }

    #[test]
    fn version_input_projects_supported_missing_and_unsupported_servers() {
        let mut rt = runtime();
        version(&mut rt, info(Some("12.2.0")));
        assert_eq!(keys(&rt, "action-"), ["action-supported-12.2.0"]);
        version(&mut rt, info(None));
        assert_eq!(keys(&rt, "action-"), ["action-failed-missing-version"]);
        version(&mut rt, info(Some("10.10.7")));
        assert_eq!(keys(&rt, "action-"), ["action-failed-unsupported-version"]);
    }

    #[test]
    fn error_inputs_project_the_deadline_and_final_failures() {
        let mut rt = runtime();
        error_action(&mut rt, Error::ServerStarting, STARTUP_WAIT - Duration::from_millis(1));
        assert_eq!(keys(&rt, "action-"), ["action-retry-starting"]);
        error_action(&mut rt, Error::ServerStarting, STARTUP_WAIT);
        assert_eq!(keys(&rt, "action-"), ["action-next-candidate"]);
        final_failure(&mut rt, None);
        assert_eq!(keys(&rt, "action-"), ["action-failed-unreachable"]);
        final_failure(&mut rt, Some(Error::NotFound));
        assert_eq!(keys(&rt, "action-"), ["action-failed-not-jellyfin"]);
    }

    #[tokio::test]
    async fn p_reports_startup_progress_then_projects_the_connection() {
        let server = MockServer::start().await;
        let requests = Arc::new(AtomicUsize::new(0));
        let responses = Arc::clone(&requests);
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(move |_: &wiremock::Request| {
                if responses.fetch_add(1, Ordering::SeqCst) == 0 {
                    ResponseTemplate::new(200).set_body_json(serde_json::json!({}))
                } else {
                    ResponseTemplate::new(200).set_body_string(PUBLIC_INFO)
                }
            })
            .expect(2)
            .mount(&server)
            .await;
        let (mut rt, wakes) = async_runtime();
        configure(&mut rt, server.uri());

        press(&mut rt, Key::Text("p".to_owned()));
        step_until(&mut rt, |rt| {
            keys(rt, "action-")
                .iter()
                .any(|key| key == "action-progress-ServerStarting")
        });
        assert!(rt.state.client.is_none(), "progress arrives before the connection");
        assert!(wakes.load(Ordering::SeqCst) > 0, "startup progress wakes Rune");

        step_until(&mut rt, |rt| {
            keys(rt, "action-").iter().any(|key| key == "action-connected")
        });
        let expected_url = format!("{}/", server.uri());
        assert_eq!(keys(&rt, "action-"), ["action-connected"]);
        assert_eq!(keys(&rt, "url-"), [format!("url-{expected_url}")]);
        assert_eq!(keys(&rt, "server-"), [format!("server-{SERVER_ID}")]);
        assert_eq!(
            rt.state.client.as_ref().map(|client| client.base_url().as_str()),
            Some(expected_url.as_str())
        );
        assert_eq!(
            rt.state.server.as_ref().and_then(|server| server.id.as_deref()),
            Some(SERVER_ID)
        );
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        server.verify().await;
    }

    #[tokio::test]
    async fn p_discards_queued_progress_from_a_replaced_probe() {
        let first = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({}))
                    .set_delay(Duration::from_millis(100)),
            )
            .expect(1)
            .mount(&first)
            .await;
        let second = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(200).set_body_string(PUBLIC_INFO))
            .expect(1)
            .mount(&second)
            .await;
        let (mut rt, _) = async_runtime();
        configure(&mut rt, first.uri());

        // Start the first task without a frame: its progress must be queued, not polled yet.
        rt.update(|state, _| state.start_probe());
        let started = Instant::now();
        while rt
            .state
            .progress
            .lock()
            .expect("the progress log is not poisoned")
            .is_empty()
        {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the first probe reports progress"
            );
            std::thread::sleep(Duration::from_millis(5));
        }

        configure(&mut rt, second.uri());
        rt.update(|state, _| state.start_probe());
        step_until(&mut rt, |rt| {
            keys(rt, "action-").iter().any(|key| key == "action-connected")
        });

        let expected_url = format!("{}/", second.uri());
        assert_eq!(
            rt.state.client.as_ref().map(|client| client.base_url().as_str()),
            Some(expected_url.as_str())
        );
        assert!(rt.state.action_history.iter().any(|action| action == "connected"));
        assert!(
            !rt.state
                .action_history
                .iter()
                .any(|action| action.starts_with("progress-")),
            "a replaced probe's queued progress is not committed: {:?}",
            rt.state.action_history
        );
        first.verify().await;
        second.verify().await;
    }

    #[tokio::test]
    async fn p_projects_structured_failure_without_a_connection() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/System/Info/Public"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        let (mut rt, wakes) = async_runtime();
        configure(&mut rt, server.uri());

        press(&mut rt, Key::Text("p".to_owned()));
        step_until(&mut rt, |rt| {
            keys(rt, "action-")
                .iter()
                .any(|key| key == "action-failed-not-jellyfin")
        });

        assert_eq!(keys(&rt, "action-"), ["action-failed-not-jellyfin"]);
        assert!(rt.state.client.is_none());
        assert!(rt.state.server.is_none());
        assert!(keys(&rt, "url-").is_empty());
        assert!(keys(&rt, "server-").is_empty());
        assert!(!keys(&rt, "action-").iter().any(|key| key.contains("progress")));
        assert!(wakes.load(Ordering::SeqCst) > 0, "the failed task wakes Rune");
        assert_eq!(
            server
                .received_requests()
                .await
                .expect("the request was recorded")
                .len(),
            1
        );
        server.verify().await;
    }
}
