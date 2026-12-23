//! The signed-in session as this app draws it: the engine's services (`tabbyfin_engine`), and
//! what only egui needs beside them, its textures and the pages loading ahead of a click.
//!
//! The app owns one `Services` while signed in and lends it to the shell and its pages each
//! frame (`PageCx::services`). It reads as the engine's services; code that borrows the images
//! and one of the engine's parts at once names `services.engine`.

use std::ops::{Deref, DerefMut};

use tabbyfin_engine::services::Services as Engine;
use tabbyfin_engine::wake::Wake;

pub use tabbyfin_engine::services::AppEvent;

use crate::images::ImageCache;
use crate::session::Session;
use crate::views::item::prefetch::Prefetch;

pub struct Services {
    pub engine: Engine,
    /// Server images as egui textures (`images.rs`), with their queue and memory budget.
    pub images: ImageCache,
    /// Item pages loading ahead of a click, for the card under the pointer.
    pub prefetch: Prefetch,
}

impl Deref for Services {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.engine
    }
}

impl DerefMut for Services {
    fn deref_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }
}

/// The engine's wake as an egui repaint.
pub fn wake(ctx: &egui::Context) -> Wake {
    let (now, after) = (ctx.clone(), ctx.clone());
    Wake::new(
        move || now.request_repaint(),
        move |delay| after.request_repaint_after(delay),
    )
}

impl Services {
    /// The services of a session the server answered for ([`Engine::new`]).
    pub fn new(session: Session, ctx: &egui::Context) -> Self {
        Self::around(Engine::new(session, &wake(ctx)), ctx)
    }

    /// The services of a session signed in without the server ([`Engine::offline`]).
    pub fn offline(session: Session, ctx: &egui::Context) -> Self {
        Self::around(Engine::offline(session, &wake(ctx)), ctx)
    }

    fn around(engine: Engine, ctx: &egui::Context) -> Self {
        crate::spoilers::set(ctx, crate::config::Config::load().hide_spoilers.unwrap_or(false));
        Self {
            images: ImageCache::new(engine.session.client.clone(), ctx),
            prefetch: Prefetch::default(),
            engine,
        }
    }

    /// Work that has to go on whatever is on screen: the engine's, and uploading the images that
    /// finished loading. Runs from `App::logic` before each frame, and also while the window is
    /// hidden.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.images.tick();
        self.prefetch
            .tick(ctx, &self.engine.session.client, self.engine.user_data);
        crate::widgets::menu::set_queueing(ctx, self.engine.queueing());
        self.engine.tick();
    }

    /// The app is quitting ([`Engine::shut_down`]).
    pub fn shut_down<'a>(all: impl IntoIterator<Item = &'a mut Services>) {
        Engine::shut_down(all.into_iter().map(|services| &mut services.engine));
    }
}
