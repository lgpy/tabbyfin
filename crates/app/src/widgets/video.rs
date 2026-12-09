//! The video: the player's frames, drawn letterboxed in the area the widget is given.
//!
//! The widget owns a Rune NativeSurface: on Windows the player's shared D3D11 textures are
//! pushed into it by name and copied once inside Rune on first draw (the producer renders
//! BGRA8, the format Rune imports); on Linux the player's linear ARGB8888 dmabufs are pushed
//! as-is and likewise copied once inside Rune on first draw; software frames (the fallback
//! everywhere, and still the only path on macOS until its producer gains IOSurface export)
//! go through a Pixels buffer. On Android the player draws into its own surface under the
//! window and this widget only places it.
//!
//! import() is what the app tells the player it can draw when it starts it, so the player
//! only sets up a video output whose frames this widget can show.

use std::time::Duration;

use rune::{Cx, El, SurfaceFit, el};
use tokio::sync::watch;

use crate::app::State;
use crate::task::{Task, Wake, wake_after};
use crate::theme::over_video;
use player::libmpv::{Frame, SharedFrame, VideoImport, VideoOutput};

/// How soon after a new frame arrives the UI draws it.
const REPAINT_AFTER: Duration = Duration::from_millis(1);
/// Shared frames in a row that couldn't be pushed in before the import counts as failed and
/// the session falls back to software frames (see Video::import_failed).
const MAX_FAILED: u32 = 10;

/// The video of one playback session. Make a new one for a new session's VideoOutput.
pub struct Video {
    output: VideoOutput,
    frames: watch::Receiver<Option<Frame>>,
    /// Where shared (GPU) frames go.
    surface: rune::NativeSurface,
    /// Where software frames go.
    pixels: rune::Pixels,
    /// Which of the two the latest frame used.
    mode: Mode,
    /// Monotonic frame ids for the surface's latest-wins slot.
    frame_seq: u64,
    /// Shared pushes that failed in a row.
    failed: u32,
    /// Whether a shared import failed for good: the session has to be played again with
    /// software frames (Services::fall_back_to_pixels).
    import_failed: bool,
    /// Ticks wakes to the UI as frames arrive. Dropping the widget stops it.
    _wake: Task<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    None,
    Pixels,
    Shared,
}

impl Video {
    pub fn new(wake: &Wake, output: VideoOutput) -> Self {
        let surface = rune::NativeSurface::new();
        surface.set_waker(wake.clone());
        // Frames come at the video's rate, from tokio; each asks for one UI frame shortly
        // after, so nothing repaints while paused (mpv renders nothing new then).
        let mut changes = output.frames();
        let frame_wake = wake.clone();
        let wake_task = Task::spawn(wake, async move {
            while changes.changed().await.is_ok() {
                wake_after(&frame_wake, REPAINT_AFTER);
            }
        });
        Self {
            frames: output.frames(),
            output,
            surface,
            pixels: rune::Pixels::new(),
            mode: Mode::None,
            frame_seq: 0,
            failed: 0,
            import_failed: false,
            _wake: wake_task,
        }
    }

    /// Whether a frame has arrived to draw.
    pub fn has_frame(&self) -> bool {
        self.mode != Mode::None || self.output.draws_itself()
    }

    /// Whether the player draws the video into a surface of its own, under the window: the
    /// page then paints nothing opaque over the video's rectangle.
    pub fn draws_itself(&self) -> bool {
        self.output.draws_itself()
    }

    /// How the picture reaches the window, from the kind of frame that last arrived.
    pub fn output_path(&self) -> Option<crate::info::OutputPath> {
        use crate::info::OutputPath;
        if self.output.draws_itself() {
            return Some(OutputPath::Surface);
        }
        match self.mode {
            Mode::Pixels => Some(OutputPath::Software),
            Mode::Shared => Some(OutputPath::Gpu),
            Mode::None => None,
        }
    }

    /// Whether a GPU frame failed to import, so nothing new will show: the session has to be
    /// played again with software frames (Services::fall_back_to_pixels).
    pub fn import_failed(&self) -> bool {
        self.import_failed
    }

    /// Ingests the latest frame, if a new one arrived. Returns whether anything changed.
    pub fn poll(&mut self) -> bool {
        if !self.frames.has_changed().unwrap_or(false) {
            return false;
        }
        let frame = self.frames.borrow_and_update().clone();
        match frame {
            Some(Frame::Pixels(frame)) => {
                self.mode = Mode::Pixels;
                self.pixels.set(frame.width, frame.height, frame.pixels.clone());
                true
            }
            Some(Frame::Shared(frame)) => self.show_shared(&frame),
            None => false,
        }
    }

    #[cfg(windows)]
    fn show_shared(&mut self, frame: &SharedFrame) -> bool {
        if self.import_failed {
            return false;
        }
        self.frame_seq = self.frame_seq.wrapping_add(1);
        let texture = rune::native_surface::windows::SharedTexture::named(
            frame.name.to_string(),
            frame.width,
            frame.height,
        );
        match self.surface.push_shared(texture, self.frame_seq) {
            Ok(()) => {
                self.mode = Mode::Shared;
                self.failed = 0;
                true
            }
            Err(err) => {
                self.failed += 1;
                if self.failed >= MAX_FAILED {
                    self.import_failed = true;
                    tracing::warn!("video import failed, falling back to pixels: {err}");
                }
                false
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn show_shared(&mut self, frame: &SharedFrame) -> bool {
        if self.import_failed {
            return false;
        }
        self.frame_seq = self.frame_seq.wrapping_add(1);
        // Rune takes ownership of its own dup of the frame's dmabuf fd (the frame keeps the
        // buffer alive until Rune has copied it, and on_read hears when that is done).
        let dmabuf = (|| -> Result<rune::native_surface::linux::Dmabuf, String> {
            use rune::native_surface::linux::{DRM_FORMAT_ARGB8888, Dmabuf, DmabufBuffer, DmabufPlane};
            let fd = frame.fd.try_clone().map_err(|err| format!("dup dmabuf fd: {err}"))?;
            let plane = DmabufPlane {
                fd,
                offset: 0,
                stride: frame.stride,
                modifier: frame.modifier,
            };
            let buffer = DmabufBuffer::new(plane, [frame.width, frame.height], DRM_FORMAT_ARGB8888)?;
            Ok(Dmabuf::new(std::sync::Arc::new(buffer)).on_read(|read| {
                if let Err(err) = read {
                    tracing::warn!("video dmabuf was not read by the GPU: {err}");
                }
            }))
        })();
        let pushed = dmabuf.and_then(|frame| self.surface.push_dmabuf(frame, self.frame_seq));
        match pushed {
            Ok(()) => {
                self.mode = Mode::Shared;
                self.failed = 0;
                true
            }
            Err(err) => {
                self.failed += 1;
                if self.failed >= MAX_FAILED {
                    self.import_failed = true;
                    tracing::warn!("video import failed, falling back to pixels: {err}");
                }
                false
            }
        }
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn show_shared(&mut self, _frame: &SharedFrame) -> bool {
        // No shared path is promised here yet (the macOS IOSurface producer is future work
        // in the player crate).
        if !self.import_failed {
            self.import_failed = true;
            tracing::warn!("unexpected shared frame; falling back to pixels");
        }
        false
    }

    /// Draws the latest frame letterboxed (contain) in `rect` ([x, y, width, height] in
    /// window points), on black. The player renders frames at this size in device pixels
    /// (never larger than the video), so they're drawn one to one unless the video is
    /// smaller. On Android the player's own surface is placed under the rect instead.
    pub fn view(&self, _s: &State, cx: &mut Cx<State>, rect: [f32; 4]) -> El {
        let [x, y, w, h] = rect;
        let scale = cx.env().scale;
        if self.output.draws_itself() {
            // The player's surface goes under this rectangle, and the window stays clear
            // over it (the app's window is transparent there, as the shell arranges).
            let place = [
                (x * scale).round() as i32,
                (y * scale).round() as i32,
                (w * scale).round() as i32,
                (h * scale).round() as i32,
            ];
            // place() is idempotent and cheap when unchanged on the Android side; the
            // widget's view takes &self, so placement happens in poll_from_view below via
            // the caller — kept simple: place from here (the Android sink dedups itself).
            self.output.place(place[0], place[1], place[2], place[3]);
            return el()
                .key("video-surface")
                .size(w, h)
                .fill(rune::Color::TRANSPARENT);
        }
        self.output
            .set_target_size(((w * scale).round() as u32).max(2), ((h * scale).round() as u32).max(2));
        let picture = match self.mode {
            Mode::Shared => el()
                .key("video-shared")
                .size(w, h)
                .native_surface(&self.surface, SurfaceFit::Fit),
            Mode::Pixels => el()
                .key("video-pixels")
                .size(w, h)
                .pixels_fit(&self.pixels, SurfaceFit::Fit),
            Mode::None => el().key("video-empty").size(w, h),
        };
        el()
            .key("video")
            .size(w, h)
            .fill(over_video::BACKDROP)
            .child(picture)
    }
}

/// What the player should send for this window: D3D11 textures on Windows (the adapter Rune
/// picked, unless it is a CPU adapter), linear dmabufs on Linux (the render node of the GPU
/// Rune draws windows on, once it has made a window), and pixels elsewhere for now (macOS's
/// IOSurface producer is future work in the player crate, and the software path covers it
/// meanwhile). The player still decides whether its GPU path is worth it: it renders pixels
/// where its OpenGL is a software rasterizer (llvmpipe), unless `TABBYFIN_VIDEO=gpu`, and
/// likewise where dmabuf export or import is unavailable.
pub fn import() -> VideoImport {
    let import = import_inner();
    tracing::info!(?import, "video: what the player is asked for");
    import
}

#[cfg(windows)]
fn import_inner() -> VideoImport {
    rune::native_surface::windows::adapter_luid().map_or(VideoImport::Pixels, |(high, low)| {
        VideoImport::D3d11Textures {
            adapter_luid: player::libmpv::Luid { low, high },
        }
    })
}

#[cfg(target_os = "linux")]
fn import_inner() -> VideoImport {
    rune::native_surface::linux::import_target()
        .and_then(|target| target.render_node)
        .map_or(VideoImport::Pixels, |render_node| VideoImport::Dmabuf { render_node })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn import_inner() -> VideoImport {
    VideoImport::Pixels
}