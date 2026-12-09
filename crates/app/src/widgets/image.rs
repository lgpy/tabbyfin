//! A server image filling its space, from the image cache: cover fit (cropped to the space,
//! never stretched), rounded corners, and its blurhash underneath while it loads.
//!
//! The caller owns the space (a card sizes its own element) and the request, so the widget
//! only draws. Every request carries the size it's drawn at (ImageRequest::fill_width in
//! ImageCache::get's key), which keeps the download small and the cache entry's own; a
//! full-width banner asks a fixed width instead (banner), so resizing doesn't fetch it again.
//!
//! Asking every frame is what keeps a queued image near the front of the cache's queue, so
//! call this for whatever is on screen even when nothing is loaded yet. The fade-in over the
//! blurhash the egui version had is not carried over yet.

use rune::{Color, El, SurfaceFit, el};

use crate::app::State;
use jellyfin::ImageRequest;
use jellyfin::models::BaseItemDto;

/// The cards' rounded corners.
pub const RADIUS: f32 = 12.;

/// A black wash of `alpha` over a `width` by `height` rounded rect: the dim under the pointer.
#[allow(dead_code)]
pub fn dim(width: f32, height: f32, radius: f32, alpha: f32) -> El {
    el().key("dim").size(width, height).radius(radius).fill(Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: alpha,
    })
}

/// Draws `request` filling `width` by `height`: cover-cropped, with `radius` rounded corners
/// (0 for square), over its blurhash while it loads. `blurhash_from` is the item whose
/// blurhash stands in for the image (a chapter's or a person's own image has none).
pub fn show(
    request: Option<&ImageRequest>,
    blurhash_from: Option<&BaseItemDto>,
    width: f32,
    height: f32,
    radius: f32,
    s: &State,
    cx: &rune::Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let fetched = request.map(|r| r.clone().fill_width((width * 2.).ceil() as u32));
    let shown = fetched.as_ref().and_then(|req| {
        let mut cache = s.services().images.borrow_mut();
        cache.get(req).or_else(|| {
            req.tag.as_deref().and_then(|tag| {
                blurhash_from
                    .and_then(|item| item.blur_hash(req.image_type, tag))
                    .and_then(|hash| cache.placeholder(hash))
            })
        })
    });
    framed(width, height, radius, tokens.inset_hover, shown)
}

/// show for an item's own picture in a list: its blurhash placeholder alone, without fetching
/// the image, while spoiler protection hides it (spoilers).
pub fn show_item(
    request: Option<&ImageRequest>,
    item: &BaseItemDto,
    width: f32,
    height: f32,
    radius: f32,
    s: &State,
    cx: &rune::Cx<State>,
) -> El {
    if !s.services().hides_spoiler(item) {
        return show(request, Some(item), width, height, radius, s, cx);
    }
    let tokens = s.tokens(cx);
    let preview = request.and_then(|req| {
        let tag = req.tag.as_deref()?;
        let hash = item.blur_hash(req.image_type, tag)?;
        s.services().images.borrow_mut().placeholder(hash)
    });
    framed(width, height, radius, tokens.inset_hover, preview)
}

/// A banner filling `width` by `height`, asking the server for a fixed `server_width` rather
/// than twice the drawn width: a banner that fills the window would otherwise be fetched (and
/// kept in the cache) again at every window size. Square corners. (The egui version anchored
/// the crop near the top; cover-fit centres it here.)
pub fn banner(
    request: Option<&ImageRequest>,
    blurhash_from: Option<&BaseItemDto>,
    server_width: u32,
    width: f32,
    height: f32,
    s: &State,
    cx: &rune::Cx<State>,
) -> El {
    let tokens = s.tokens(cx);
    let fetched = request.map(|r| r.clone().fill_width(server_width));
    let shown = fetched.as_ref().and_then(|req| {
        let mut cache = s.services().images.borrow_mut();
        cache.get(req).or_else(|| {
            req.tag.as_deref().and_then(|tag| {
                blurhash_from
                    .and_then(|item| item.blur_hash(req.image_type, tag))
                    .and_then(|hash| cache.placeholder(hash))
            })
        })
    });
    framed(width, height, 0., tokens.inset_hover, shown)
}

fn framed(width: f32, height: f32, radius: f32, under: Color, shown: Option<rune::Image>) -> El {
    let mut frame = el()
        .key("image")
        .size(width, height)
        .radius(radius)
        .clip_rounded(radius)
        .fill(under);
    if let Some(image) = &shown {
        frame = frame.child(
            el().key("image-pic")
                .size(width, height)
                .pixels_fit(image.pixels(), SurfaceFit::Fill),
        );
    }
    frame
}
