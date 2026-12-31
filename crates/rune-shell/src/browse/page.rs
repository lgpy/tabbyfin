//! What a page is to the [`super::Browser`] that stacks it.

use std::any::Any;

use jellyfin::models::CollectionType;
use jellyfin::{Client, Error, ImageRequest};
use rune::{El, KeyEvent, Tx, Waker};
use tabbyfin_core::CoreError;
use tabbyfin_core::browse::Section;
use tabbyfin_core::runtime::Task;
use tabbyfin_engine::services::Services;
use tabbyfin_engine::session::describe_core_error;

use crate::scene::Scene;
use crate::screens::State;
use crate::theme::Look;
use crate::ui::Layers;

/// A page's data: on its way, here, or failed with why.
#[derive(Debug, Default)]
pub enum Load<T> {
    #[default]
    Loading,
    Loaded(T),
    Failed(CoreError),
}

/// What a page's requests share.
#[derive(Clone)]
pub struct Requests {
    pub client: Client,
    pub wake: Waker,
}

impl Requests {
    /// Runs `work` on core's runtime, waking the app when it's done. Dropping the task cancels it.
    pub fn spawn<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static) -> Task<T> {
        let wake = self.wake.clone();
        Task::spawn(move || wake(), work)
    }
}

/// What a page or a dialog has to hand while it takes what finished.
pub struct Work<'a> {
    pub requests: &'a Requests,
    pub services: &'a mut Services,
    pub clock: f64,
    pub tx: &'a mut Tx,
    /// A menu, a panel or a dialog is open.
    pub menu_open: bool,
    /// The floating layers, while a key handler can open or close a menu or panel.
    pub layers: Option<&'a mut Layers>,
    pub(super) pending_close: bool,
    pub(super) expired: &'a mut Option<Error>,
}

impl Work<'_> {
    /// Closes the open menu or panel, either now or when this poll's work is handed back.
    pub fn close_popup(&mut self) {
        if let Some(layers) = &mut self.layers {
            layers.close_popup();
        } else {
            self.pending_close = true;
        }
    }

    /// A request's failure, for the page to show. One that says the session is over also ends it.
    pub fn failed(&mut self, error: Error) -> CoreError {
        let shown = CoreError::from_jellyfin(&error);
        if matches!(error, Error::Unauthorized) {
            *self.expired = Some(error);
        }
        shown
    }
}

/// How much of the window a page takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// Scrolled as one, under the floating bar.
    Scrolling,
    /// Under the bar, scrolling its own parts.
    Fixed,
    /// The whole window, with no bar: the player.
    Bare,
}

/// A page on the stack. Its handlers find it again with [`State::page_mut`].
pub trait Page: Any {
    fn view(&self, state: &State, scene: Scene) -> El;

    /// Takes what finished loading, whether or not the page is the open one. Returns whether
    /// anything it shows changed.
    fn poll(&mut self, work: &mut Work) -> bool;

    /// Moves on what moves by itself, while the page is the open one.
    fn tick(&mut self, _work: &mut Work) -> bool {
        false
    }

    /// Whether something it asked for is still on its way.
    fn loading(&self) -> bool;

    /// Asks again for everything, after a failure.
    fn reload(&mut self, requests: &Requests);

    /// The server's data changed (something was watched, marked or added): asks again, keeping
    /// what's shown until the answer is here.
    fn refresh(&mut self, _requests: &Requests) {}

    /// The cursor's sections, top to bottom.
    fn sections(&self) -> Vec<Section> {
        Vec::new()
    }

    /// The bar's tab this page is under, as [`super::bar`] names it.
    fn tab(&self) -> Option<&str> {
        None
    }

    /// What's in the library this page is about: its tab is open while no page under it has one.
    fn library(&self) -> Option<CollectionType> {
        None
    }

    /// The poster the page takes its colours from, once it's known.
    fn poster(&self) -> Option<ImageRequest> {
        None
    }

    /// Keys of the page's own, before the cursor's.
    fn on_key(&mut self, _event: &KeyEvent, _work: &mut Work) -> bool {
        false
    }

    fn frame(&self) -> Frame {
        Frame::Scrolling
    }

    /// Something on the page can be made whole again by leaving it: unsaved text, say.
    fn on_leave(&mut self, _services: &mut Services) {}

    /// Controls that float over the page without scrolling with it, drawn after the page and
    /// before the bar; the library's jump bar.
    fn overlay(&self, _state: &State, _scene: Scene) -> Vec<El> {
        Vec::new()
    }
}

/// A failed page's words and Retry.
pub fn failure(look: Look, height: f32, error: &CoreError) -> El {
    rune::el().w_full().h(height).child(crate::ui::error(
        look,
        "page-error",
        describe_core_error(error),
        |state: &mut State, _: &mut Tx| state.retry_page(),
    ))
}
