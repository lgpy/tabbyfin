//! A loopback proxy that authenticates the player's stream requests.
//!
//! The player fetches a stream URL itself, so it needs the server's `Authorization` header —
//! but a header set on the player rides along on *every* request it makes, and a server's HLS
//! playlist or a redirect can point it at another host, which would then receive the token.
//! Instead the player gets a loopback URL ([`StreamProxy::wrap`]) and this proxy adds the
//! header for the server's origin only, refusing anything else. The token never leaves the
//! app's process, and never appears in a URL the player could log.

use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use reqwest::{StatusCode, header};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use url::{Position, Url};

use crate::{Client, Error, Result};

/// The most a request head may take; a player's is a few hundred bytes.
const MAX_HEAD: usize = 16 * 1024;
/// How long a connection may take to send its request head.
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);

/// A loopback HTTP proxy that adds the server's `Authorization` header to the requests it
/// forwards, and refuses everything that isn't a plain GET or HEAD for the server's own
/// origin. One per playback session; dropping it stops the proxy and its connections.
pub struct StreamProxy {
    /// `http://127.0.0.1:{port}/`, what wrapped URLs are rewritten onto.
    loopback: Url,
    /// The server's base URL: the origin wrapped URLs must match, and the prefix forwarded
    /// requests are rebuilt against.
    base: Url,
    task: JoinHandle<()>,
}

/// The URL-authentication owner held for one playback session. Dropping the loopback variant
/// drops its `StreamProxy`, stopping the accept loop and its connections.
pub enum PlaybackProxy {
    /// Downloaded media needs no authentication and keeps its original URLs.
    Direct,
    /// Network media shares one loopback proxy across main and subtitle URLs.
    Loopback(StreamProxy),
}

impl PlaybackProxy {
    /// Applies this session's URL policy. Foreign origins stay unchanged even with a loopback
    /// owner, so a playlist or redirect cannot receive the server's token.
    pub fn wrap(&self, url: &Url) -> Url {
        match self {
            Self::Direct => url.clone(),
            Self::Loopback(proxy) => proxy.wrap(url),
        }
    }
}

/// What each accepted connection needs, cloned into its task.
#[derive(Clone)]
struct Forward {
    client: Client,
    base: Url,
    /// No overall timeout (a stream runs as long as the media) and no redirect following: a
    /// redirect is passed through to the player, which follows it without the token.
    http: reqwest::Client,
}

impl StreamProxy {
    /// `url` rewritten onto the proxy when it belongs to the server, unchanged otherwise (a
    /// downloaded file's `file://` URL, say). Path and query are carried over verbatim, so a
    /// playlist's relative segment addresses keep resolving against it.
    pub fn wrap(&self, url: &Url) -> Url {
        if url.origin() != self.base.origin() {
            return url.clone();
        }
        let mut wrapped = String::from(&self.loopback[..Position::BeforePath]);
        wrapped.push_str(url.path());
        if let Some(query) = url.query() {
            wrapped.push('?');
            wrapped.push_str(query);
        }
        Url::parse(&wrapped).expect("a same-origin URL rewrites onto the loopback prefix")
    }
}

impl Drop for StreamProxy {
    fn drop(&mut self) {
        // Aborting the accept loop drops its JoinSet, which aborts the connection tasks.
        self.task.abort();
    }
}

impl Client {
    /// Starts a loopback proxy that authenticates this client's stream requests. Bind
    /// `proxy.wrap(url)` into the player instead of `url` itself.
    pub async fn stream_proxy(&self) -> Result<StreamProxy> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|err| Error::Proxy(err.to_string()))?;
        let port = listener
            .local_addr()
            .map_err(|err| Error::Proxy(err.to_string()))?
            .port();
        let http = reqwest::Client::builder()
            .user_agent(format!("{}/{}", self.info().client, self.info().version))
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| Error::Proxy(err.to_string()))?;
        let forward = Forward {
            client: self.clone(),
            base: self.base_url().clone(),
            http,
        };
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok((socket, _)) => {
                            connections.spawn(serve(socket, forward.clone()));
                        }
                        Err(err) => {
                            tracing::warn!("the stream proxy stopped accepting: {err}");
                            break;
                        }
                    },
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        Ok(StreamProxy {
            loopback: Url::parse(&format!("http://127.0.0.1:{port}/")).expect("a loopback URL"),
            base: self.base_url().clone(),
            task,
        })
    }
}

/// One connection: one request, one response, then close.
async fn serve(mut socket: TcpStream, forward: Forward) {
    if let Err(err) = respond(&mut socket, &forward).await {
        tracing::debug!("stream proxy connection ended: {err}");
    }
}

async fn respond(socket: &mut TcpStream, forward: &Forward) -> io::Result<()> {
    let Some(head) = read_head(socket).await? else {
        return Ok(());
    };
    let Some(request) = Request::parse(&head) else {
        return write_simple(socket, StatusCode::BAD_REQUEST).await;
    };
    if request.method != "GET" && request.method != "HEAD" {
        return write_simple(socket, StatusCode::METHOD_NOT_ALLOWED).await;
    }
    // Origin-form only (`/path?query`). An absolute URL or `//host/path` is refused rather
    // than resolved, so a request can never name another host.
    if !request.target.starts_with('/') || request.target.starts_with("//") {
        return write_simple(socket, StatusCode::FORBIDDEN).await;
    }
    let prefix = &forward.base[..Position::BeforePath];
    let Ok(url) = Url::parse(&format!("{prefix}{}", request.target)) else {
        return write_simple(socket, StatusCode::BAD_REQUEST).await;
    };
    if url.origin() != forward.base.origin() {
        return write_simple(socket, StatusCode::FORBIDDEN).await;
    }
    let method = if request.method == "HEAD" {
        reqwest::Method::HEAD
    } else {
        reqwest::Method::GET
    };
    let mut outgoing = forward
        .http
        .request(method, url)
        .header(header::AUTHORIZATION, forward.client.authorization_header());
    for name in ["range", "if-range", "if-none-match", "if-modified-since"] {
        if let Some((_, value)) = request.headers.iter().find(|(seen, _)| seen == name) {
            outgoing = outgoing.header(name, value);
        }
    }
    let mut response = match outgoing.send().await {
        Ok(response) => response,
        Err(err) => {
            tracing::debug!("the stream proxy couldn't reach the server: {err}");
            return write_simple(socket, StatusCode::BAD_GATEWAY).await;
        }
    };
    // The status and the headers a player acts on, nothing else; the body follows raw, and
    // `Connection: close` delimits it when the server gave no length.
    let status = response.status();
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or("")
    );
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::ETAG,
        header::LAST_MODIFIED,
        header::CACHE_CONTROL,
        header::LOCATION,
    ] {
        if let Some(value) = response.headers().get(&name).and_then(|value| value.to_str().ok()) {
            head.push_str(name.as_str());
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
    }
    head.push_str("Connection: close\r\n\r\n");
    socket.write_all(head.as_bytes()).await?;
    if request.method == "HEAD" {
        return Ok(());
    }
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => socket.write_all(&chunk).await?,
            Ok(None) => return Ok(()),
            // The status line is already out, so a broken body just truncates: the close
            // tells the player the stream ended early.
            Err(err) => {
                tracing::debug!("the server's stream broke mid-body: {err}");
                return Ok(());
            }
        }
    }
}

/// The request head, up to the blank line. `None` when the connection closed, took too long
/// or sent too much: those are dropped without an answer.
async fn read_head(socket: &mut TcpStream) -> io::Result<Option<Vec<u8>>> {
    let read = async {
        let mut head = Vec::new();
        let mut buf = [0u8; 2048];
        loop {
            let read = socket.read(&mut buf).await?;
            if read == 0 {
                return Ok(None);
            }
            head.extend_from_slice(&buf[..read]);
            if head.len() > MAX_HEAD {
                return Ok(None);
            }
            if let Some(end) = head.windows(4).position(|window| window == b"\r\n\r\n") {
                head.truncate(end);
                return Ok(Some(head));
            }
        }
    };
    match tokio::time::timeout(HEAD_TIMEOUT, read).await {
        Ok(result) => result,
        Err(_) => Ok(None),
    }
}

struct Request {
    method: String,
    target: String,
    /// Header names lowercased, values trimmed.
    headers: Vec<(String, String)>,
}

impl Request {
    fn parse(head: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(head).ok()?;
        let mut lines = text.split("\r\n");
        let mut parts = lines.next()?.split(' ');
        let method = parts.next()?;
        let target = parts.next()?;
        let version = parts.next()?;
        if !version.starts_with("HTTP/1.") || parts.next().is_some() {
            return None;
        }
        let headers = lines
            .filter_map(|line| {
                let (name, value) = line.split_once(':')?;
                Some((name.trim().to_ascii_lowercase(), value.trim().to_owned()))
            })
            .collect();
        Some(Self {
            method: method.to_owned(),
            target: target.to_owned(),
            headers,
        })
    }
}

/// A plain-text refusal, for the requests the proxy won't forward.
async fn write_simple(socket: &mut TcpStream, status: StatusCode) -> io::Result<()> {
    let body = format!("{}\n", status.canonical_reason().unwrap_or("refused"));
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or(""),
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClientInfo;
    use wiremock::matchers::{header as header_matcher, method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn client(server: &MockServer) -> Client {
        let info = ClientInfo {
            client: "tabbyfin-tests".into(),
            device: "tests".into(),
            device_id: "test-device".into(),
            version: "0.1.0".into(),
        };
        Client::new(&server.uri(), info)
            .expect("mock server URL")
            .with_token("tok")
    }

    /// The path and query of a URL, as a player asks for them on the wire.
    fn origin_form(url: &Url) -> String {
        match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_owned(),
        }
    }

    /// One raw request to the proxy; the whole answer, which ends when the proxy closes.
    async fn exchange(proxy: &StreamProxy, request: &str) -> Vec<u8> {
        let port = proxy.loopback.port().expect("the loopback port");
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .expect("connect to the proxy");
        socket.write_all(request.as_bytes()).await.expect("write the request");
        let mut response = Vec::new();
        socket.read_to_end(&mut response).await.expect("read the answer");
        response
    }

    async fn get(proxy: &StreamProxy, url: &Url, extra_head: &str) -> Vec<u8> {
        exchange(
            proxy,
            &format!(
                "GET {} HTTP/1.1\r\nHost: localhost\r\n{extra_head}\r\n",
                origin_form(url)
            ),
        )
        .await
    }

    fn status(response: &[u8]) -> u16 {
        std::str::from_utf8(response)
            .ok()
            .and_then(|text| text.lines().next())
            .and_then(|line| line.split(' ').nth(1))
            .and_then(|code| code.parse().ok())
            .expect("a status line")
    }

    fn body(response: &[u8]) -> &str {
        std::str::from_utf8(response)
            .ok()
            .and_then(|text| text.split_once("\r\n\r\n"))
            .map(|(_, body)| body)
            .expect("a body")
    }

    #[tokio::test]
    async fn wrap_rewrites_only_the_servers_own_urls() {
        let server = MockServer::start().await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let port = proxy.loopback.port().expect("the loopback port");

        let own = Url::parse(&format!(
            "{}/videos/x/master.m3u8?static=true&MediaSourceId=abc",
            server.uri()
        ))
        .expect("a URL");
        let wrapped = proxy.wrap(&own);
        assert_eq!(wrapped.host_str(), Some("127.0.0.1"));
        assert_eq!(wrapped.port(), Some(port));
        assert_eq!(wrapped.path(), "/videos/x/master.m3u8");
        assert_eq!(wrapped.query(), Some("static=true&MediaSourceId=abc"));

        for other in [
            "https://evil.example/x?a=b".to_owned(),
            // The server's host on another port is another origin.
            "http://127.0.0.1:1/x".to_owned(),
            "file:///home/user/movie.mkv".to_owned(),
        ] {
            let url = Url::parse(&other).expect("a URL");
            assert_eq!(proxy.wrap(&url), url, "{other} stays as it is");
        }
    }

    #[tokio::test]
    async fn playback_proxy_shares_one_owner_across_main_and_subtitle_urls() {
        let server = MockServer::start().await;
        let client = client(&server).await;
        let proxy = PlaybackProxy::Loopback(client.stream_proxy().await.expect("a loopback proxy"));
        let main = Url::parse(&format!("{}/Videos/movie/stream?static=true", server.uri())).expect("main URL");
        let initial =
            Url::parse(&format!("{}/Videos/movie/subtitles/1/stream", server.uri())).expect("initial subtitle");
        let added = Url::parse(&format!("{}/Videos/movie/subtitles/2/stream", server.uri())).expect("added subtitle");

        let wrapped_main = proxy.wrap(&main);
        assert_eq!(wrapped_main.host_str(), Some("127.0.0.1"));
        assert_eq!(wrapped_main.path(), main.path());
        assert_eq!(wrapped_main.query(), main.query());
        for url in [&main, &initial, &added] {
            let wrapped = proxy.wrap(url);
            assert_eq!(wrapped.host_str(), Some("127.0.0.1"), "{url}");
            assert_eq!(wrapped.port(), wrapped_main.port(), "one owner for {url}");
            assert_eq!(wrapped.path(), url.path());
            assert_eq!(wrapped.query(), url.query());
        }

        let foreign = Url::parse("https://example.com/subtitle.srt").expect("foreign URL");
        assert_eq!(proxy.wrap(&foreign), foreign);
        let direct = PlaybackProxy::Direct;
        for url in [
            Url::parse("file:///media/movie.mkv").expect("downloaded movie"),
            Url::parse("file:///media/subtitle.srt").expect("downloaded subtitle"),
            main,
        ] {
            assert_eq!(direct.wrap(&url), url, "direct playback keeps {url}");
        }
    }

    #[tokio::test]
    async fn dropping_playback_proxy_stops_its_loopback_listener() {
        let server = MockServer::start().await;
        let client = client(&server).await;
        let proxy = PlaybackProxy::Loopback(client.stream_proxy().await.expect("a loopback proxy"));
        let (port, task) = match &proxy {
            PlaybackProxy::Loopback(proxy) => (
                proxy.loopback.port().expect("the loopback port"),
                proxy.task.abort_handle(),
            ),
            PlaybackProxy::Direct => unreachable!("the test owns a loopback proxy"),
        };
        drop(proxy);

        tokio::time::timeout(Duration::from_secs(2), async {
            while !task.is_finished() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("dropping the owner stops the accept task");
        assert!(
            TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.is_err(),
            "the listener is gone after its accept task stops"
        );
    }

    /// The request carries this client's `Authorization` header. A custom matcher because
    /// wiremock's `header` splits values on commas, which a MediaBrowser header is full of.
    struct Authorized(Client);

    impl wiremock::Match for Authorized {
        fn matches(&self, request: &wiremock::Request) -> bool {
            request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value == self.0.authorization_header())
        }
    }

    #[tokio::test]
    async fn get_is_forwarded_with_the_authorization_header() {
        let server = MockServer::start().await;
        let client = client(&server).await;
        Mock::given(method("GET"))
            .and(path("/videos/x/stream"))
            .and(query_param("static", "true"))
            .and(Authorized(client.clone()))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(b"hello".to_vec())
                    .insert_header("content-type", "video/mp4"),
            )
            .expect(1)
            .mount(&server)
            .await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let url = proxy.wrap(&Url::parse(&format!("{}/videos/x/stream?static=true", server.uri())).expect("a URL"));
        let response = get(&proxy, &url, "").await;
        assert_eq!(status(&response), 200);
        let text = std::str::from_utf8(&response).expect("a text answer");
        assert!(text.contains("content-type: video/mp4"), "the type is relayed: {text}");
        assert_eq!(body(&response), "hello");
    }

    #[tokio::test]
    async fn range_is_forwarded_and_the_partial_answer_relays_its_headers() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/videos/x/stream"))
            .and(header_matcher("range", "bytes=5-9"))
            .respond_with(
                ResponseTemplate::new(206)
                    .set_body_string("56789")
                    .insert_header("content-range", "bytes 5-9/100"),
            )
            .expect(1)
            .mount(&server)
            .await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let url = proxy.wrap(&Url::parse(&format!("{}/videos/x/stream", server.uri())).expect("a URL"));
        let response = get(&proxy, &url, "Range: bytes=5-9\r\n").await;
        assert_eq!(status(&response), 206);
        let text = std::str::from_utf8(&response).expect("a text answer");
        assert!(
            text.contains("content-range: bytes 5-9/100"),
            "the range answer keeps its headers: {text}"
        );
        assert_eq!(body(&response), "56789");
    }

    #[tokio::test]
    async fn targets_that_name_another_host_are_refused() {
        let server = MockServer::start().await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        // Absolute-form, as a client configured to use an HTTP proxy would send.
        let response = exchange(&proxy, "GET http://evil.example/x HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert_eq!(status(&response), 403);
        // A network-path reference, which a lenient resolver would read as another host.
        let response = exchange(&proxy, "GET //evil.example/x HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert_eq!(status(&response), 403);
    }

    #[tokio::test]
    async fn methods_other_than_get_and_head_are_refused() {
        let server = MockServer::start().await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let response = exchange(
            &proxy,
            "POST /videos/x/stream HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert_eq!(status(&response), 405);
    }

    #[tokio::test]
    async fn the_servers_error_status_is_forwarded() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/missing"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let url = proxy.wrap(&Url::parse(&format!("{}/missing", server.uri())).expect("a URL"));
        let response = get(&proxy, &url, "").await;
        assert_eq!(status(&response), 404);
    }

    #[tokio::test]
    async fn a_redirect_is_passed_through_rather_than_followed() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/old"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "http://evil.example/x"))
            .expect(1)
            .mount(&server)
            .await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let url = proxy.wrap(&Url::parse(&format!("{}/old", server.uri())).expect("a URL"));
        let response = get(&proxy, &url, "").await;
        // Following it here would have carried the token to the named host; the player
        // follows it instead, without one.
        assert_eq!(status(&response), 302);
        let text = std::str::from_utf8(&response).expect("a text answer");
        assert!(text.contains("location: http://evil.example/x"), "{text}");
    }

    #[tokio::test]
    async fn head_answers_without_a_body() {
        let server = MockServer::start().await;
        Mock::given(method("HEAD"))
            .and(path("/videos/x/stream"))
            .respond_with(ResponseTemplate::new(200).set_body_string("hello"))
            .expect(1)
            .mount(&server)
            .await;
        let client = client(&server).await;
        let proxy = client.stream_proxy().await.expect("a proxy");
        let url = proxy.wrap(&Url::parse(&format!("{}/videos/x/stream", server.uri())).expect("a URL"));
        let response = exchange(
            &proxy,
            &format!("HEAD {} HTTP/1.1\r\nHost: localhost\r\n\r\n", origin_form(&url)),
        )
        .await;
        assert_eq!(status(&response), 200);
        assert_eq!(body(&response), "");
    }
}
