//! The picture: a playback session's frames on a Rune surface.
//!
//! The frames go from the player to the surface on core's runtime, and the surface has the window
//! drawn itself, so a frame builds no view. On Windows they're the player's own D3D11 textures,
//! shared by name with the adapter Rune draws on ([`import`]); elsewhere they're software pixels.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use player::libmpv::{Frame, SharedFrame, VideoFrame, VideoImport, VideoOutput};
use rune::native_surface::{ByteFrame, ColorInfo, Format};
use rune::{El, NativeSurface, SurfaceFit, Waker, el};
use tabbyfin_core::runtime::Task;

/// How long frames may keep failing to show before the session goes on with software frames. A
/// frame or two of an old ring, gone after a resize, is no failure.
const TROUBLE: f64 = 2.;

/// The video of one playback session.
pub struct Video {
    output: VideoOutput,
    surface: NativeSurface,
    /// Frames were shared textures, the last time one came.
    shared: Arc<AtomicBool>,
    seen: Arc<AtomicBool>,
    trouble: Option<f64>,
    _feed: Task<()>,
}

impl Video {
    /// `wake` is called for the first frame, which takes the spinner away.
    pub fn new(output: VideoOutput, wake: Waker) -> Self {
        let surface = NativeSurface::new();
        let (shared, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let mut frames = output.frames();
        let feed = {
            let (surface, shared, seen) = (surface.clone(), shared.clone(), seen.clone());
            Task::spawn(|| {}, async move {
                let mut number = 0;
                loop {
                    let frame = frames.borrow_and_update().clone();
                    if let Some(frame) = frame {
                        number += 1;
                        shared.store(matches!(frame, Frame::Shared(_)), Ordering::Relaxed);
                        match push(&surface, frame, number) {
                            Ok(()) if !seen.swap(true, Ordering::Relaxed) => wake(),
                            Ok(()) => {}
                            Err(err) => tracing::warn!("a video frame that can't be shown: {err}"),
                        }
                    }
                    if frames.changed().await.is_err() {
                        break;
                    }
                }
            })
        };
        Self {
            output,
            surface,
            shared,
            seen,
            trouble: None,
            _feed: feed,
        }
    }

    /// Whether a frame has arrived to draw.
    pub fn has_frame(&self) -> bool {
        self.seen.load(Ordering::Relaxed) || self.output.draws_itself()
    }

    /// Whether the frames are the player's GPU textures.
    pub fn on_gpu(&self) -> bool {
        self.shared.load(Ordering::Relaxed)
    }

    /// Whether GPU frames keep failing to show: the session has to be played again with software
    /// frames (`Services::fall_back_to_pixels`).
    pub fn failed(&mut self, clock: f64) -> bool {
        match self.surface.last_error() {
            Some(error) if self.on_gpu() => {
                let since = *self.trouble.get_or_insert_with(|| {
                    tracing::debug!("a GPU video frame that wasn't shown: {error}");
                    clock
                });
                clock - since > TROUBLE
            }
            _ => {
                self.trouble = None;
                false
            }
        }
    }

    /// The picture, letterboxed in whatever it's given; `size` is that in device pixels, which
    /// the player renders at.
    pub fn view(&self, size: (f32, f32)) -> El {
        self.output
            .set_target_size(size.0.round().max(1.) as u32, size.1.round().max(1.) as u32);
        el().key("video").native_surface(&self.surface, SurfaceFit::Fit)
    }
}

fn push(surface: &NativeSurface, frame: Frame, number: u64) -> Result<(), String> {
    match frame {
        Frame::Pixels(frame) => {
            let VideoFrame {
                width,
                height,
                ref pixels,
            } = *frame;
            let bytes = ByteFrame {
                width,
                height,
                format: Format::Rgbx,
                color: ColorInfo::default(),
                planes: [pixels.clone(), Vec::new()],
            };
            surface.push_bytes(bytes, number)
        }
        Frame::Shared(frame) => push_shared(surface, frame, number),
    }
}

#[cfg(windows)]
fn push_shared(surface: &NativeSurface, frame: SharedFrame, number: u64) -> Result<(), String> {
    use rune::native_surface::windows::SharedTexture;
    let texture = SharedTexture::named(frame.name.as_ref(), frame.width, frame.height)
        // The frame holds the texture's handle, which keeps its name alive until it's drawn.
        .on_release(move || drop(frame));
    surface.push_shared(texture, number)
}

/// The player only sends GPU frames where [`import`] asked for them, which is on Windows.
#[cfg(not(windows))]
fn push_shared(_: &NativeSurface, _: SharedFrame, _: u64) -> Result<(), String> {
    Err("a GPU frame, which this build doesn't draw".into())
}

/// What the player should send: textures on the adapter Rune draws with, once that's known.
/// Until then, and off Windows, it's software pixels.
pub fn import() -> Option<VideoImport> {
    #[cfg(windows)]
    {
        let (high, low) = rune::native_surface::windows::adapter_luid()?;
        Some(VideoImport::D3d11Textures {
            adapter_luid: player::libmpv::Luid { low, high },
        })
    }
    #[cfg(not(windows))]
    None
}
