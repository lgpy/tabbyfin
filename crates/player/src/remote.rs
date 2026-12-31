//! The app's side of the player host process (see [`crate::host`]).
//!
//! [`RemotePlayer::spawn`] starts this executable again with `--player-host` and talks to it
//! over its stdin and stdout. If the host dies (an mpv or GPU driver crash), its events end
//! with an [`EndReason::Error`] and [`PlayerEvent::Exited`], like a failed stream, and the app
//! keeps running.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader, BufWriter};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot, watch};

use crate::host::HOST_ARG;
#[cfg(any(windows, target_os = "linux"))]
use crate::libmpv::SharedFrame;
use crate::libmpv::{Frame, VideoFrame, VideoImport, VideoOutput};
use crate::wire::{self, Message, Request};
use crate::{EndReason, Error, PlayerEvent, REQUEST_TIMEOUT, Result, START_TIMEOUT};

/// A lock that recovers from a poisoned mutex: what they guard is replaced whole (or closed for
/// good), never edited into an inconsistent half-state, so recovering the guard beats panicking
/// on every later call.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Environment variable naming the host's end of the fd socket (Linux).
#[cfg(target_os = "linux")]
pub(crate) const FD_ENV: &str = "TABBYFIN_PLAYER_FD";

/// Requests waiting for the host's answer, by id. Closed once the host's output has ended: nothing
/// answers after that, so a request made then must fail at once. Checking and adding happen under
/// the same lock as closing, so none slips in between.
struct Waiting<T> {
    closed: bool,
    replies: HashMap<u64, oneshot::Sender<T>>,
}

impl<T> Default for Waiting<T> {
    fn default() -> Self {
        Self {
            closed: false,
            replies: HashMap::new(),
        }
    }
}

impl<T> Waiting<T> {
    /// Waits for the answer to `id`; `false` (and nothing waits) if the host is gone.
    fn add(&mut self, id: u64, reply: oneshot::Sender<T>) -> bool {
        if self.closed {
            return false;
        }
        self.replies.insert(id, reply);
        true
    }

    fn take(&mut self, id: u64) -> Option<oneshot::Sender<T>> {
        self.replies.remove(&id)
    }

    /// The host is gone: returns everything that waited, and refuses what comes after.
    fn close(&mut self) -> Vec<oneshot::Sender<T>> {
        self.closed = true;
        self.replies.drain().map(|(_, reply)| reply).collect()
    }
}

type Pending = Arc<Mutex<Waiting<Result<Option<String>>>>>;
type PendingProperties = Arc<Mutex<Waiting<Vec<Option<String>>>>>;

pub struct RemotePlayer {
    requests: mpsc::UnboundedSender<Request>,
    next_id: AtomicU64,
    pending: Pending,
    properties: PendingProperties,
    /// Killed on timeout and when dropped, in case closing its stdin didn't end it. `None` once
    /// a timeout has killed it (a background task then reaps it).
    child: Mutex<Option<Child>>,
}

impl RemotePlayer {
    /// Starts the host and tells it what the UI can draw (`import`), which picks its video
    /// output.
    pub async fn spawn(import: VideoImport) -> Result<(Self, mpsc::UnboundedReceiver<PlayerEvent>, VideoOutput)> {
        let exe = std::env::current_exe().map_err(Error::Spawn)?;
        let mut command = Command::new(exe);
        command
            .arg(HOST_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(target_os = "linux")]
        let fd_socket = FdSocket::new(&mut command).map_err(Error::Spawn)?;
        let mut child = command.spawn().map_err(Error::Spawn)?;
        #[cfg(target_os = "linux")]
        let fds = fd_socket.listen();

        let mut stdin = BufWriter::new(child.stdin.take().ok_or(Error::Closed)?);
        let mut stdout = BufReader::new(child.stdout.take().ok_or(Error::Closed)?);
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(forward_log(stderr));
        }

        if let Err(err) = handshake(&mut stdin, &mut stdout, import, START_TIMEOUT).await {
            // A host that couldn't answer in time may be stuck; don't leave it behind.
            let _ = child.start_kill();
            return Err(err);
        }

        let (requests, requests_rx) = mpsc::unbounded_channel();
        tokio::spawn(write_requests(stdin, requests_rx));

        let (events_tx, events) = mpsc::unbounded_channel();
        let (frames_tx, frames) = watch::channel(None);
        let pending: Pending = Default::default();
        let properties: PendingProperties = Default::default();
        tokio::spawn(read_messages(
            stdout,
            events_tx,
            frames_tx,
            (pending.clone(), properties.clone()),
            #[cfg(target_os = "linux")]
            fds,
        ));

        let set_target = {
            let requests = requests.clone();
            let last = Mutex::new((0, 0));
            Arc::new(move |width, height| {
                let mut last = lock(&last);
                if *last != (width, height) {
                    *last = (width, height);
                    let _ = requests.send(Request::SetTarget { width, height });
                }
            })
        };
        let video = VideoOutput::remote(frames, set_target);
        let player = Self {
            requests,
            next_id: AtomicU64::new(1),
            pending,
            properties,
            child: Mutex::new(Some(child)),
        };
        Ok((player, events, video))
    }

    pub async fn command(&self, args: Vec<Value>) -> Result<()> {
        self.call(|id| Request::Command { id, args }).await.map(|_| ())
    }

    pub async fn set_property(&self, name: &str, value: Value) -> Result<()> {
        let name = name.to_owned();
        self.call(|id| Request::SetProperty { id, name, value })
            .await
            .map(|_| ())
    }

    /// mpv properties as text, in the order asked; `None` for one mpv has no value for, and for
    /// all of them if the host is gone or doesn't answer in time.
    pub async fn properties(&self, names: &[&str]) -> Vec<Option<String>> {
        self.properties_with_timeout(names, REQUEST_TIMEOUT).await
    }

    async fn properties_with_timeout(&self, names: &[&str], timeout: Duration) -> Vec<Option<String>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply_tx, reply) = oneshot::channel();
        if !lock(&self.properties).add(id, reply_tx) {
            return vec![None; names.len()];
        }
        let names_owned = names.iter().map(|name| (*name).to_owned()).collect();
        let request = Request::GetProperties { id, names: names_owned };
        if self.requests.send(request).is_err() {
            lock(&self.properties).take(id);
            return vec![None; names.len()];
        }
        match tokio::time::timeout(timeout, reply).await {
            Ok(Ok(values)) => values,
            Ok(Err(_)) => vec![None; names.len()],
            Err(_) => {
                lock(&self.properties).take(id);
                tracing::warn!("the player process didn't answer within {timeout:?}; stopping it");
                self.kill_host();
                vec![None; names.len()]
            }
        }
    }

    pub async fn get_property(&self, name: &str) -> Result<String> {
        let name = name.to_owned();
        let reply = self.call(|id| Request::GetProperty { id, name }).await?;
        reply.ok_or_else(|| Error::Host("the player process sent no value".into()))
    }

    async fn call(&self, request: impl FnOnce(u64) -> Request) -> Result<Option<String>> {
        self.call_with_timeout(request, REQUEST_TIMEOUT).await
    }

    async fn call_with_timeout(
        &self,
        request: impl FnOnce(u64) -> Request,
        timeout: Duration,
    ) -> Result<Option<String>> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply_tx, reply) = oneshot::channel();
        if !lock(&self.pending).add(id, reply_tx) {
            return Err(Error::Closed);
        }
        if self.requests.send(request(id)).is_err() {
            lock(&self.pending).take(id);
            return Err(Error::Closed);
        }
        match tokio::time::timeout(timeout, reply).await {
            Ok(reply) => reply.map_err(|_| Error::Closed)?,
            Err(_) => {
                lock(&self.pending).take(id);
                tracing::warn!("the player process didn't answer within {timeout:?}; stopping it");
                self.kill_host();
                Err(Error::Timeout(format!(
                    "the player process didn't answer within {timeout:?}"
                )))
            }
        }
    }

    /// Treats the host as wedged: releases everything waiting on it at once (so callers don't
    /// wait for the pipes to close) and kills it. Dropping it would do the same on drain, but
    /// callers are often still holding the player when a request times out.
    fn kill_host(&self) {
        let waiting = lock(&self.pending).close();
        for reply in waiting {
            let _ = reply.send(Err(Error::Closed));
        }
        // Dropping the senders answers property queries with nothing.
        drop(lock(&self.properties).close());
        let child = lock(&self.child).take();
        if let Some(mut child) = child {
            let _ = child.start_kill();
            // Reap it off the caller's path.
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
        }
    }
}

/// Tells the host what the UI can draw and waits for `Started`, all within `timeout`.
async fn handshake(
    stdin: &mut (impl AsyncWrite + Unpin),
    stdout: &mut (impl AsyncRead + Unpin),
    import: VideoImport,
    timeout: Duration,
) -> Result<()> {
    let start = async {
        wire::write(stdin, &Request::Start { import }, &[])
            .await
            .map_err(|err| Error::Host(format!("the player process didn't start: {err}")))?;
        match wire::read::<_, Message>(stdout).await {
            Ok(Some((Message::Started(Ok(())), _))) => Ok(()),
            Ok(Some((Message::Started(Err(err)), _))) => Err(err.into()),
            Ok(other) => Err(Error::Host(format!("unexpected first message: {other:?}"))),
            Err(err) => Err(Error::Host(format!("the player process didn't start: {err}"))),
        }
    };
    match tokio::time::timeout(timeout, start).await {
        Ok(result) => result,
        Err(_) => Err(Error::Timeout(format!(
            "the player process didn't start within {timeout:?}"
        ))),
    }
}

async fn write_requests(mut stdin: BufWriter<ChildStdin>, mut requests: mpsc::UnboundedReceiver<Request>) {
    while let Some(request) = requests.recv().await {
        if wire::write(&mut stdin, &request, &[]).await.is_err() {
            break;
        }
    }
    // Dropping stdin tells the host to stop.
}

async fn read_messages(
    mut stdout: BufReader<tokio::process::ChildStdout>,
    events: mpsc::UnboundedSender<PlayerEvent>,
    frames: watch::Sender<Option<Frame>>,
    (pending, properties): (Pending, PendingProperties),
    #[cfg(target_os = "linux")] fds: Arc<FdTable>,
) {
    let mut exited = false;
    loop {
        let (message, payload) = match wire::read::<_, Message>(&mut stdout).await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(err) => {
                tracing::warn!("player process: {err}");
                break;
            }
        };
        match message {
            Message::Event(event) => {
                exited |= event == PlayerEvent::Exited;
                let _ = events.send(event);
            }
            Message::Reply { id, result } => {
                if let Some(reply) = lock(&pending).take(id) {
                    let _ = reply.send(result.map_err(Error::from));
                }
            }
            Message::Properties { id, values } => {
                if let Some(reply) = lock(&properties).take(id) {
                    let _ = reply.send(values);
                }
            }
            Message::Pixels { width, height } => {
                let frame = VideoFrame {
                    width,
                    height,
                    pixels: payload,
                };
                frames.send_replace(Some(Frame::Pixels(Arc::new(frame))));
            }
            #[cfg(windows)]
            Message::SharedHandle {
                id,
                name,
                width,
                height,
            } => {
                let frame = SharedFrame {
                    id,
                    name: name.into(),
                    width,
                    height,
                    // The host's to keep (`host.rs`); the app opens the texture by its name.
                    _handle: None,
                };
                frames.send_replace(Some(Frame::Shared(frame)));
            }
            #[cfg(target_os = "linux")]
            Message::SharedFd {
                id,
                allocation_size,
                width,
                height,
            } => match fds.get(id).await {
                Some(fd) => {
                    let frame = SharedFrame {
                        id,
                        fd,
                        allocation_size,
                        width,
                        height,
                    };
                    frames.send_replace(Some(Frame::Shared(frame)));
                }
                None => tracing::warn!(id, "player process: a frame's memory never arrived"),
            },
            Message::Started(_) => {}
            #[allow(unreachable_patterns)]
            other => tracing::warn!("player process: unexpected message {other:?}"),
        }
    }
    // The host is gone. If mpv hadn't finished, it crashed: end like a failed stream.
    if !exited {
        tracing::error!("{}", crate::HOST_CRASHED);
        let reason = EndReason::Error(crate::HOST_CRASHED.into());
        let _ = events.send(PlayerEvent::EndFile(reason));
        let _ = events.send(PlayerEvent::Exited);
    }
    let waiting = lock(&pending).close();
    for reply in waiting {
        let _ = reply.send(Err(Error::Closed));
    }
    // Dropping the senders answers the property queries with nothing.
    drop(lock(&properties).close());
}

/// Logs what the host writes to stderr (its own log, already formatted) under `player`.
async fn forward_log(stderr: tokio::process::ChildStderr) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        // `LEVEL target: message`, as the host's logger writes it.
        let line = line.trim();
        let (level, rest) = line.split_once(' ').unwrap_or(("", line));
        let rest = rest.trim_start();
        match level {
            "ERROR" => tracing::error!(target: "player", "{rest}"),
            "WARN" => tracing::warn!(target: "player", "{rest}"),
            "DEBUG" | "TRACE" => tracing::debug!(target: "player", "{rest}"),
            "INFO" => tracing::info!(target: "player", "{rest}"),
            _ => tracing::info!(target: "player", "{line}"),
        }
    }
}

/// The fd socket: a socket pair whose host end the child inherits (`TABBYFIN_PLAYER_FD`).
/// The host sends each GPU image's memory fd over it once (SCM_RIGHTS), tagged with its id.
#[cfg(target_os = "linux")]
struct FdSocket {
    ours: std::os::fd::OwnedFd,
    theirs: std::os::fd::OwnedFd,
}

#[cfg(target_os = "linux")]
impl FdSocket {
    fn new(command: &mut Command) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;

        use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

        let (ours, theirs) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None)?;
        // The child's end must survive exec.
        rustix::io::fcntl_setfd(&theirs, rustix::io::FdFlags::empty())?;
        command.env(FD_ENV, theirs.as_raw_fd().to_string());
        Ok(Self { ours, theirs })
    }

    /// After the child started: closes our copy of its end and receives fds on a thread.
    fn listen(self) -> Arc<FdTable> {
        drop(self.theirs);
        let table = Arc::new(FdTable::default());
        let receiver = table.clone();
        let socket = self.ours;
        let _ = std::thread::Builder::new()
            .name("player-fds".into())
            .spawn(move || receiver.receive(socket));
        table
    }
}

/// Fds received from the host, by image id. The newest few are kept for frames still to come;
/// each frame holds its own reference, so the UI can import (duplicate) the fd of any frame it
/// has, however many images came since.
#[cfg(target_os = "linux")]
#[derive(Default)]
struct FdTable {
    fds: Mutex<Vec<(u64, Arc<std::os::fd::OwnedFd>)>>,
    arrived: tokio::sync::Notify,
}

#[cfg(target_os = "linux")]
impl FdTable {
    /// Images kept: the render thread's ring of three, plus ones from recent resizes.
    const KEEP: usize = 8;

    fn receive(&self, socket: std::os::fd::OwnedFd) {
        use std::io::IoSliceMut;
        use std::mem::MaybeUninit;

        use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

        loop {
            let mut id = [0u8; 8];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut ancillary = RecvAncillaryBuffer::new(&mut space);
            let received = match recvmsg(
                &socket,
                &mut [IoSliceMut::new(&mut id)],
                &mut ancillary,
                RecvFlags::CMSG_CLOEXEC,
            ) {
                Ok(received) if received.bytes == id.len() => received,
                // Closed (the host exited) or broken.
                _ => return,
            };
            let _ = received;
            let id = u64::from_le_bytes(id);
            for message in ancillary.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = message {
                    for fd in fds {
                        let mut table = lock(&self.fds);
                        table.push((id, Arc::new(fd)));
                        if table.len() > Self::KEEP {
                            table.remove(0);
                        }
                    }
                }
            }
            self.arrived.notify_waiters();
        }
    }

    /// The fd for image `id`, waiting briefly for it (it travels on a separate socket).
    async fn get(&self, id: u64) -> Option<Arc<std::os::fd::OwnedFd>> {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let arrived = self.arrived.notified();
            if let Some((_, fd)) = lock(&self.fds).iter().find(|(i, _)| *i == id) {
                return Some(fd.clone());
            }
            if tokio::time::timeout_at(deadline, arrived).await.is_err() {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A host that does nothing and exits, so its output ends at once.
    fn exiting_host() -> Command {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit"]);
            command
        };
        #[cfg(not(windows))]
        let mut command = Command::new("true");
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true);
        command
    }

    /// A request made after the host's output has ended (the reader has already answered what was
    /// waiting) fails at once. Its write can still succeed, since the writer only learns of the
    /// dead pipe on a later write, and nothing would ever answer it: the playback info overlay
    /// asks every second from inside the session's loop, so a hang here would stall that loop.
    #[test]
    fn requests_after_the_host_is_gone_fail_instead_of_waiting() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let (done, result) = std::sync::mpsc::channel();
        // On its own thread, so that a hang fails the test instead of hanging it.
        std::thread::spawn(move || {
            let outcome = runtime.block_on(async {
                let mut child = exiting_host().spawn().expect("a child process");
                let stdout = BufReader::new(child.stdout.take().expect("its output"));
                let (events, _events_rx) = mpsc::unbounded_channel();
                let (frames, _frames_rx) = watch::channel(None);
                let (pending, properties): (Pending, PendingProperties) = Default::default();
                read_messages(
                    stdout,
                    events,
                    frames,
                    (pending.clone(), properties.clone()),
                    #[cfg(target_os = "linux")]
                    Arc::new(FdTable::default()),
                )
                .await;

                // The writer's channel is still open, as it is until a write to the pipe fails.
                let (requests, _requests_rx) = mpsc::unbounded_channel();
                let player = RemotePlayer {
                    requests,
                    next_id: AtomicU64::new(1),
                    pending,
                    properties,
                    child: Mutex::new(Some(child)),
                };
                let values = player.properties(&["a", "b"]).await;
                let set = player.set_property("pause", Value::Bool(true)).await;
                let command = player.command(vec![Value::from("stop")]).await;
                (values, set, command)
            });
            let _ = done.send(outcome);
        });
        let (values, set, command) = result
            .recv_timeout(Duration::from_secs(5))
            .expect("a request after the host's output ended never completed");
        assert_eq!(values, [None, None]);
        assert!(matches!(set, Err(Error::Closed)), "{set:?}");
        assert!(matches!(command, Err(Error::Closed)), "{command:?}");
    }

    /// A host that stays alive but never answers: it keeps running for a while, so only the
    /// timeout (not its output ending) can unblock the caller.
    fn hung_host() -> Command {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", "ping -n 30 127.0.0.1"]);
            command
        };
        #[cfg(not(windows))]
        let mut command = Command::new("sleep");
        #[cfg(not(windows))]
        command.arg("30");
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true);
        command
    }

    /// A request whose reply never comes times out, kills the wedged host, and leaves later
    /// requests failing at once like a dead host.
    #[test]
    fn an_unanswered_request_times_out_and_kills_the_host() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = runtime.block_on(async {
                let child = hung_host().spawn().expect("a child process");
                let (requests, _requests_rx) = mpsc::unbounded_channel();
                let player = RemotePlayer {
                    requests,
                    next_id: AtomicU64::new(1),
                    pending: Default::default(),
                    properties: Default::default(),
                    child: Mutex::new(Some(child)),
                };
                let started = tokio::time::Instant::now();
                let set = player
                    .call_with_timeout(|id| Request::Command { id, args: vec![] }, Duration::from_millis(100))
                    .await;
                let elapsed = started.elapsed();
                let next = player.set_property("pause", Value::Bool(true)).await;
                let values = player.properties(&["a"]).await;
                (set, elapsed, next, values)
            });
            let _ = done.send(outcome);
        });
        let (set, elapsed, next, values) = result
            .recv_timeout(Duration::from_secs(5))
            .expect("a request without a reply never completed");
        assert!(matches!(set, Err(Error::Timeout(_))), "{set:?}");
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
        assert!(matches!(next, Err(Error::Closed)), "{next:?}");
        assert_eq!(values, [None]);
    }

    /// Property queries are bounded the same way: they answer `None` and stop the host.
    #[test]
    fn unanswered_properties_time_out_and_kill_the_host() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = runtime.block_on(async {
                let child = hung_host().spawn().expect("a child process");
                let (requests, _requests_rx) = mpsc::unbounded_channel();
                let player = RemotePlayer {
                    requests,
                    next_id: AtomicU64::new(1),
                    pending: Default::default(),
                    properties: Default::default(),
                    child: Mutex::new(Some(child)),
                };
                let values = player
                    .properties_with_timeout(&["a", "b"], Duration::from_millis(100))
                    .await;
                let next = player.get_property("a").await;
                (values, next)
            });
            let _ = done.send(outcome);
        });
        let (values, next) = result
            .recv_timeout(Duration::from_secs(5))
            .expect("a property query without a reply never completed");
        assert_eq!(values, [None, None]);
        assert!(matches!(next, Err(Error::Closed)), "{next:?}");
    }

    /// Waiting for the host's `Started` answer is bounded too.
    #[test]
    fn a_host_that_never_answers_the_start_request_times_out() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let outcome = runtime.block_on(async {
                let (client, _host) = tokio::io::duplex(1 << 16);
                let (mut client_read, mut client_write) = tokio::io::split(client);
                let started = tokio::time::Instant::now();
                let outcome = handshake(
                    &mut client_write,
                    &mut client_read,
                    VideoImport::Pixels,
                    Duration::from_millis(100),
                )
                .await;
                (outcome, started.elapsed())
            });
            let _ = done.send(outcome);
        });
        let (outcome, elapsed) = result
            .recv_timeout(Duration::from_secs(5))
            .expect("waiting for the host to start never completed");
        assert!(matches!(outcome, Err(Error::Timeout(_))), "{outcome:?}");
        assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    }
}
