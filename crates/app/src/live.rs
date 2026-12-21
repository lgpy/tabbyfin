//! The session websocket while signed in: keeps this session's capabilities reported, refreshes
//! pages when watch data changes elsewhere (another device, the web dashboard), hands SyncPlay
//! its updates and commands, and remote control its commands.
//!
//! A watch-data refresh is a bump of [`Services::user_data`], which pages watch.

use std::time::Instant;

use jellyfin::{Capabilities, Client, GeneralCommand, ServerMessage, SocketEvent};
use tabbyfin_core::live::{Refresh, RefreshDecision};

use crate::services::Services;
use crate::task::{self, Task};

/// The open session websocket. Dropping it (with the services, on sign-out) disconnects.
pub struct Live {
    ctx: egui::Context,
    client: Client,
    events: task::Receiver<SocketEvent>,
    /// The last connect's capabilities report, while it runs: a reconnect replaces it, and
    /// signing out cancels it.
    capabilities: Option<Task<jellyfin::Result<()>>>,
    /// A watch-data refresh, once its burst is due.
    refresh: Refresh,
    /// The websocket's task, `None` when there is no connection to keep (offline).
    _socket: Option<Task<()>>,
}

impl Live {
    /// Connects, and keeps reconnecting with backoff (`Client::socket`). What the server sends
    /// waits in a channel that wakes the UI, for [`Services::tick_live`].
    pub fn connect(client: Client, ctx: &egui::Context) -> Self {
        let (sender, events) = task::channel(ctx);
        let socket_client = client.clone();
        let socket = Task::spawn(ctx, async move {
            let mut socket = socket_client.socket();
            while let Some(event) = socket.recv().await {
                if sender.send(event).is_err() {
                    return;
                }
            }
        });
        Self {
            ctx: ctx.clone(),
            client,
            events,
            capabilities: None,
            refresh: Refresh::default(),
            _socket: Some(socket),
        }
    }

    /// A session signed in without the server: no websocket, so nothing arrives and nothing is
    /// pushed. [`Services::tick_live`] finds an empty stream and no capabilities to report.
    pub fn disconnected(client: Client, ctx: &egui::Context) -> Self {
        let (sender, events) = task::channel(ctx);
        // With no sender left, the stream is over: `drain` returns nothing, `recv` never waits.
        drop(sender);
        Self {
            ctx: ctx.clone(),
            client,
            events,
            capabilities: None,
            refresh: Refresh::default(),
            _socket: None,
        }
    }

    /// Tells the server what this session can do, on every connect: it decides which clients
    /// get a remote control for this one.
    fn report_capabilities(&mut self) {
        let client = self.client.clone();
        self.capabilities = Some(Task::spawn(&self.ctx, async move {
            let capabilities = Capabilities {
                supports_media_control: true,
                supported_commands: GeneralCommand::SUPPORTED.to_vec(),
            };
            client.report_capabilities(&capabilities).await
        }));
    }

    /// What the last capabilities report answered, once it's done, so a failure can be logged
    /// and an expired token can end the session.
    fn take_capabilities(&mut self) -> Option<jellyfin::Result<()>> {
        let result = self.capabilities.as_mut().and_then(Task::poll);
        if result.is_some() {
            self.capabilities = None;
        }
        result
    }

    /// A `UserDataChanged` from the server: one refresh per burst, `COALESCE` after its first
    /// message.
    fn note_user_data(&mut self) {
        self.refresh.note(Instant::now());
    }

    /// Whether the burst's refresh is due, which also ends it. The shell owns the wakeup; core
    /// owns the deadline and playback decision.
    fn refresh_due(&mut self, playing: bool) -> bool {
        match self.refresh.due(Instant::now(), playing) {
            RefreshDecision::Idle => false,
            RefreshDecision::Wait(remaining) => {
                self.ctx.request_repaint_after(remaining);
                false
            }
            RefreshDecision::Refresh => true,
        }
    }
}

impl Services {
    /// Hands what the server pushed since the last frame to whoever handles it. From
    /// [`Services::tick`], so it goes on while the window is hidden.
    pub(crate) fn tick_live(&mut self) {
        let events: Vec<SocketEvent> = self.live.events.drain().collect();
        for event in events {
            match event {
                SocketEvent::Connected => {
                    self.live.report_capabilities();
                    #[cfg(debug_assertions)]
                    self.syncplay.debug_join();
                }
                SocketEvent::Message(ServerMessage::SyncPlayGroupUpdate(update)) => self.on_syncplay_update(update),
                SocketEvent::Message(ServerMessage::SyncPlayCommand(command)) => self.on_syncplay_command(command),
                SocketEvent::Message(ServerMessage::Play(request)) => self.on_remote_play(request),
                SocketEvent::Message(ServerMessage::Playstate(request)) => self.on_remote_playstate(request),
                SocketEvent::Message(ServerMessage::GeneralCommand(command)) => self.on_remote_command(command),
                // One refresh per burst. Other messages keep flowing meanwhile (SyncPlay
                // commands often arrive right after a playback report's UserDataChanged).
                SocketEvent::Message(ServerMessage::UserDataChanged { .. }) => self.live.note_user_data(),
                // A revoked token ends the session through the same 401 path as REST calls;
                // while anything plays or casts, the app holds the expiry until it ends.
                SocketEvent::Unauthorized => {
                    let message = self.handle_error(&jellyfin::Error::Unauthorized);
                    tracing::warn!("session websocket rejected the session: {message}");
                }
                SocketEvent::Disconnected | SocketEvent::Message(_) => {}
            }
        }
        // Reporting is how other clients learn they can control this session; a failure is
        // only logged, but an expired token ends the session like any other call.
        if let Some(Err(err)) = self.live.take_capabilities() {
            let message = self.handle_error(&err);
            tracing::warn!("couldn't report session capabilities: {message}");
        }
        // Playback itself changes the resume point every few seconds; pages refresh when it
        // ends anyway (its end bumps `user_data` too).
        if self.live.refresh_due(self.playback.is_active()) {
            tracing::debug!("watch data changed elsewhere: pages refresh");
            self.user_data += 1;
        }
    }
}
