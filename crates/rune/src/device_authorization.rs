//! Headless device-authorization harness.
//!
//! This is not a production device dialog or controller. D starts the shared core
//! `authorize_device` future with shell-supplied address, token, and typed code. Rune's setup
//! waker and poll hook deliver the final Done/Off/Failed result through real elements. Credential
//! storage, localization, navigation, and production text editing stay with the shell. D is a
//! fixture input, not a proposed production binding.

use jellyfin::{Client, ClientInfo};
use rune::{AppSpec, Cx, El, Key, KeyEvent, Tx, Waker, col, text};
use tabbyfin_core::quick_connect::{self, QuickConnectAuthorization};
use tabbyfin_core::runtime::Task;

/// Shell-owned input and the running shared device-authorization task.
#[derive(Default)]
pub struct State {
    pub url: String,
    pub token: Option<String>,
    pub typed: String,
    wake: Option<Waker>,
    task: Option<(u64, Task<QuickConnectAuthorization>)>,
    generation: u64,
    result: Option<QuickConnectAuthorization>,
    action: Option<String>,
    action_history: Vec<String>,
}

impl State {
    /// Starts the shared flow, rejecting empty input before constructing a client or task.
    fn start_authorization(&mut self) -> bool {
        if self.typed.trim().is_empty() {
            return false;
        }
        self.task = None;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.result = None;
        self.action = Some("authorizing".to_owned());
        self.action_history.push("authorizing".to_owned());
        let client = Client::new(
            &self.url,
            ClientInfo {
                client: "Tabbyfin".into(),
                device: "test".into(),
                device_id: "rune-device-authorization-test".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
        )
        .expect("the fixture URL parses");
        let client = match &self.token {
            Some(token) => client.with_token(token.clone()),
            None => client,
        };
        let typed = self.typed.clone();
        let wake = self.wake.clone().expect("Rune setup supplies a waker");
        self.task = Some((
            generation,
            Task::spawn(move || wake(), async move {
                quick_connect::authorize_device(client, typed).await
            }),
        ));
        true
    }
}

fn setup(state: &mut State, wake: Waker) {
    state.wake = Some(wake);
}

/// Delivers one current task result through Rune's ordinary poll hook.
fn poll(state: &mut State, _: f64, _: &mut Tx) -> bool {
    let current_generation = state.generation;
    let result = match state.task.as_mut() {
        Some((generation, task)) if *generation == current_generation => task.poll(),
        _ => None,
    };
    let Some(result) = result else {
        return false;
    };
    // Check ownership again immediately before committing the result to shell state.
    if !state
        .task
        .as_ref()
        .is_some_and(|(generation, _)| *generation == current_generation)
    {
        return false;
    }
    state.task = None;
    let action = match &result {
        QuickConnectAuthorization::Done => "authorized".to_owned(),
        QuickConnectAuthorization::Off => "off".to_owned(),
        QuickConnectAuthorization::Failed(error) => format!("failed-{}", error.code),
    };
    state.result = Some(result);
    state.action = Some(action.clone());
    state.action_history.push(action);
    true
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut page = col();
    if let Some(action) = &state.action {
        page = page.child(text(action.as_str()).key(format!("action-{action}")));
    }
    page
}

/// D is only the fixture's input mapping around the shared device-authorization flow.
fn on_key(state: &mut State, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Text(text) if text == "d" => state.start_authorization(),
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
            "Tabbyfin Rune device authorization harness",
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

    use rune::{Env, Mods};
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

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

    fn configure(rt: &mut rune::Runtime<State>, url: String, token: &str, typed: &str) {
        rt.update(|state, _| {
            state.url = url;
            state.token = Some(token.to_owned());
            state.typed = typed.to_owned();
        });
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.step_headless(1.0 / 60.0);
        rt.step_headless(0.0);
    }

    fn keys(rt: &rune::Runtime<State>, prefix: &str) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting)
            .filter_map(|element| element.key)
            .filter(|key| key.starts_with(prefix))
            .collect()
    }

    fn actions(rt: &rune::Runtime<State>) -> Vec<String> {
        keys(rt, "action-")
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

    async fn mount_authorize(server: &MockServer, code: &str, response: ResponseTemplate) {
        Mock::given(method("POST"))
            .and(path("/QuickConnect/Authorize"))
            .and(query_param("code", code))
            .respond_with(response)
            .expect(1)
            .mount(server)
            .await;
    }

    async fn mount_enabled(server: &MockServer, enabled: bool) {
        Mock::given(method("GET"))
            .and(path("/QuickConnect/Enabled"))
            .respond_with(ResponseTemplate::new(200).set_body_json(enabled))
            .expect(1)
            .mount(server)
            .await;
    }

    async fn request_paths(server: &MockServer) -> Vec<String> {
        let requests = server.received_requests().await.expect("requests are recorded");
        requests.iter().map(|request| request.url.path().to_owned()).collect()
    }

    #[tokio::test]
    async fn d_runs_shared_authorization_and_projects_done_without_secrets() {
        let server = MockServer::start().await;
        mount_authorize(&server, "123456", ResponseTemplate::new(204)).await;
        let (mut rt, wakes) = async_runtime();
        configure(&mut rt, server.uri(), "saved-token", " 123 456\t");

        press(&mut rt, Key::Text("d".to_owned()));
        step_until(&mut rt, |rt| actions(rt).iter().any(|key| key == "action-authorized"));

        assert_eq!(actions(&rt), ["action-authorized"]);
        assert!(matches!(&rt.state.result, Some(QuickConnectAuthorization::Done)));
        assert!(wakes.load(Ordering::SeqCst) > 0, "the core task wakes Rune");
        let requests = server.received_requests().await.expect("requests are recorded");
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url.query(), Some("code=123456"));
        assert!(requests[0].body.is_empty());
        let authorization = requests[0]
            .headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .expect("the shell token authenticates the request");
        assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        assert!(
            !keys(&rt, "")
                .iter()
                .any(|key| key.contains("saved-token") || key.contains("123 456")),
            "the token and raw typed input stay out of the elements"
        );
        server.verify().await;
    }

    #[tokio::test]
    async fn d_projects_off_after_the_real_401_enabled_sequence() {
        let server = MockServer::start().await;
        mount_authorize(
            &server,
            "123456",
            ResponseTemplate::new(401).set_body_string("secret response body"),
        )
        .await;
        mount_enabled(&server, false).await;
        let (mut rt, _) = async_runtime();
        configure(&mut rt, server.uri(), "saved-token", "123456");

        press(&mut rt, Key::Text("d".to_owned()));
        step_until(&mut rt, |rt| actions(rt).iter().any(|key| key == "action-off"));

        assert_eq!(actions(&rt), ["action-off"]);
        assert!(matches!(&rt.state.result, Some(QuickConnectAuthorization::Off)));
        assert_eq!(
            request_paths(&server).await,
            ["/QuickConnect/Authorize", "/QuickConnect/Enabled"]
        );
        let requests = server.received_requests().await.expect("requests are recorded");
        for request in &requests {
            let authorization = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .expect("both requests use the shell session");
            assert!(authorization.contains(r#"Token="saved-token""#), "{authorization}");
        }
        assert!(!keys(&rt, "").iter().any(|key| key.contains("secret response body")));
        server.verify().await;
    }

    #[tokio::test]
    async fn d_replacing_authorization_keeps_the_newest_result() {
        let first = MockServer::start().await;
        mount_authorize(
            &first,
            "111111",
            ResponseTemplate::new(204).set_delay(Duration::from_millis(500)),
        )
        .await;
        let second = MockServer::start().await;
        mount_authorize(&second, "222222", ResponseTemplate::new(404)).await;
        let (mut rt, _) = async_runtime();
        configure(&mut rt, first.uri(), "saved-token", "111111");
        press(&mut rt, Key::Text("d".to_owned()));

        let started = Instant::now();
        while first
            .received_requests()
            .await
            .expect("request recording is enabled")
            .is_empty()
        {
            assert!(started.elapsed() < Duration::from_secs(5), "the first request starts");
            std::thread::sleep(Duration::from_millis(5));
        }
        configure(&mut rt, second.uri(), "saved-token", "222222");
        press(&mut rt, Key::Text("d".to_owned()));
        step_until(&mut rt, |rt| {
            actions(rt).iter().any(|key| key == "action-failed-not-found")
        });

        std::thread::sleep(Duration::from_millis(600));
        for _ in 0..5 {
            rt.step_headless(0.01);
        }
        assert_eq!(actions(&rt), ["action-failed-not-found"]);
        assert!(matches!(
            &rt.state.result,
            Some(QuickConnectAuthorization::Failed(error)) if error.code == "not-found"
        ));
        assert!(
            !rt.state.action_history.iter().any(|action| action == "authorized"),
            "the replaced request cannot commit its late success: {:?}",
            rt.state.action_history
        );
        first.verify().await;
        second.verify().await;
    }

    #[test]
    fn d_empty_code_does_not_start_a_task() {
        let mut rt = runtime();
        configure(&mut rt, "http://127.0.0.1:1".to_owned(), "saved-token", " \t");

        press(&mut rt, Key::Text("d".to_owned()));

        assert!(rt.state.task.is_none());
        assert!(actions(&rt).is_empty());
        assert!(rt.state.action_history.is_empty());
    }
}
