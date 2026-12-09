# In-app video: how mpv's picture gets into the window

**Goal:** play video inside the Tabbyfin window, with the app's own controls on top. There's no separate mpv window and no fallback to one. Without libmpv, playback shows an install hint instead.

**Decision:** **GPU texture sharing.** mpv renders on the GPU and the app hands its frames to Rune's `NativeSurface` (Windows, Linux), which imports them into Rune's wgpu device — so Rune draws them without a CPU copy (it copies each once, inside Rune, on first draw). That keeps mpv's full quality (`gpu-next`) and 4K; HDR is tone-mapped to SDR, since frames are 8-bit RGBA. Software frames are the fallback everywhere.

- **Platforms:** Windows and Linux have GPU paths; each one's section below says how it works.
- **macOS:** software frames for now. There's no Mac to test with, and no IOSurface producer yet (future work in the player crate); Rune's `NativeSurface` is the import it would feed.
- **Android:** the player draws into its own surface under the app's window (sibling-surface composition); the video widget only places that surface, and the window stays transparent over it (`widgets/video.rs`).

## Pipeline

```
player::libmpv  (the player host process, or in-process with TABBYFIN_PLAYER=embedded)
  render thread: mpv draws through OpenGL into one of 3 shared textures (the ring)
      │ "frame N ready" → the app's frame receiver
      ▼
platform interop (GL → native texture sharing)
  Windows: ANGLE (d3d11va, zero-copy) or WGL + WGL_NV_DX_interop2 → D3D11 texture
  Linux:   EGL + GL_EXT_memory_object_fd → Vulkan image (exported opaque fd)
  macOS:   (software frames)
      │
      ▼
crates/app/src/widgets/video.rs
  push each frame into Rune's NativeSurface (named shared textures on Windows,
  dmabufs on Linux) and draw it letterboxed; software frames via Rune Pixels
```

Files: `crates/player/src/libmpv/{video,opengl,angle,wgl,egl,d3d11}.rs`, `crates/player/src/{host,remote,wire}.rs`, `crates/app/src/widgets/video.rs` (the Rune NativeSurface/Pixels widget and `import()`), `crates/app/src/app.rs` and `playback.rs` (the import is set per sign-in), `views/player.rs` (a failed import falls back). Rune owns the wgpu device now; there is no wgpu setup in `lib.rs`.

## Constraints

- **libmpv's render API only offers `opengl` and `sw`.** There's no Vulkan, D3D or Metal render API (checked in mpv v0.41.0 `render.h`). So mpv always draws through OpenGL, and every platform needs OpenGL-to-native-API texture sharing.
- **The textures must be made on the same GPU** whose device the window draws with: opaque Vulkan fds only import on the device that made them, and D3D12 only opens textures made on its own adapter. Hence the handshake below, which tells the player which GPU to put everything on.
- **Rune's `NativeSurface` does the import.** On Windows the widget pushes the player's named BGRA8 D3D11 shared textures by name; on Linux it pushes the player's linear ARGB8888 dmabufs as-is. Rune copies each once, inside Rune, on first draw. The app no longer wraps wgpu-hal textures or registers them itself.

## The handshake: what the app can draw

The app tells the player, before libmpv starts, which frames it can show. **`player::libmpv::VideoImport`** (`crates/player/src/libmpv/video.rs`) is the answer:

| `VideoImport` | Meaning |
|---|---|
| `Pixels` | Software frames only (`VideoFrame`: RGBA, opaque alpha, tightly packed). The default. |
| `Dmabuf { render_node }` | Linux: linear ARGB8888 dmabufs (exported fds), pushed into Rune's `NativeSurface` by the player-side exporter on this render node. |
| `D3d11Textures { adapter_luid }` | Windows: D3D11 textures shared through named NT handles (BGRA8), pushed by name into Rune's `NativeSurface`; the producer renders on this adapter. |

**The app side** (`crates/app/src/widgets/video.rs`):

- `import()` (`widgets/video.rs`) asks Rune what this window can import: on Windows `rune::native_surface::windows::adapter_luid()` (a CPU adapter gives `Pixels`); on Linux `rune::native_surface::linux::import_target()`'s render node; `Pixels` otherwise, which includes macOS for now. It is logged as `video: what the player is asked for`.
- `State` sets it on the session's `PlaybackManager` at sign-in (`set_video_import`), and each session passes it to `Player::spawn(import)` (`crates/app/src/playback.rs`).
- Rune creates the wgpu device (DX12 on Windows, Vulkan on Linux with GL fallback, Metal on macOS); the app no longer sets wgpu up in `lib.rs`. On the GL fallback and on macOS, `import()` asks for pixels.

**The player side:**

- **Host process:** the import is the first wire message, `Request::Start { import }` (`crates/player/src/remote.rs`, read by `host.rs`), sent before the app waits for `Message::Started`; the host starts libmpv only after reading it, so it can pick the video output with the import. Being a typed, versioned message, it needs no extra `--player-host` argument.
- **Embedded** (`TABBYFIN_PLAYER=embedded`): `Player::spawn_embedded(import)` gets it directly.
- **`render_thread`** (`crates/player/src/libmpv/video.rs`) tries only the GPU paths matching the import, in order, and falls back to the software renderer: for `D3d11Textures`, ANGLE (`angle.rs`) and then WGL (`wgl.rs`); for `Dmabuf`, the EGL/Vulkan dmabuf exporter (`egl.rs`); nothing for `Pixels`, or for an import from the other OS. A GPU path that fails to set up is logged and software rendering takes over, so the player never produces frames the app can't show. `TABBYFIN_VIDEO=software` forces software; `=gpu` forces the GPU path even on a software rasterizer.
- `hwdec=auto-safe` on the GPU paths, so frames can stay on the GPU where mpv has an interop (d3d11va with ANGLE, nvdec anywhere); `auto-copy-safe` on software. The log says which decoder each file got.

**Fallback when an import still fails** (a driver quirk, another GPU): the widget's `import_failed()` turns true (`crates/app/src/widgets/video.rs`), and the player page calls `Services::fall_back_to_pixels` (`crates/app/src/views/player.rs` → `playback.rs`), which sets the import to `Pixels` and restarts the session at its position. The sign-in keeps to pixels from then on, so it can't loop.

## Linux GPU frames

`crates/app/src/widgets/video.rs` (dmabuf push into Rune's `NativeSurface`), `crates/player/src/libmpv/egl.rs` (renderer/exporter).

- **When:** Rune drew the window on Vulkan and `import_target()` names a render node. On wgpu's GL fallback, or where dmabuf export/import is unavailable, the app asks for pixels.
- **Same GPU:** the app sends the render node's path, and the player puts everything on that GPU (`egl.rs`): the exporter renders on the Vulkan device at that node, and mpv's OpenGL context is made on the EGL display whose `GL_DEVICE_UUID_EXT` matches it — the default display first, then each EGL device (`EGL_EXT_device_enumeration` + `EGL_EXT_platform_device`) — which covers laptops whose default GL is the other GPU. Nothing matching means software frames. The context asks for no surface type, since a device's display has no window configs.
- **Software rasterizer rule:** mpv's OpenGL on llvmpipe/softpipe still means software frames unless `TABBYFIN_VIDEO=gpu` (the app on lavapipe asks for dmabufs regardless; the player decides). Forced onto a software rasterizer, mpv's scalers are set to bilinear: mpv 0.37's defaults draw black frames on llvmpipe whenever the video is scaled.
- **Import:** `widgets/video.rs` duplicates the frame's dmabuf fd and pushes it into Rune's `NativeSurface` as a `DRM_FORMAT_ARGB8888` dmabuf (`push_dmabuf`, with an `on_read` callback logging a failed read); Rune copies it once, inside Rune, on first draw. The frame keeps the buffer alive until that read, so the fd's memory outlives the push.
- **Cache:** none in the app any more: the widget pushes each new frame into the one `NativeSurface` (latest-wins, by frame sequence number), so each of the three ring images is imported once by Rune and then only switched between. A frame of a new size means a new ring from the player; the old surface content is replaced by the next push.
- **fd lifetime:** `SharedFrame::fd` is an `Arc<OwnedFd>` shared by the frames of one image (embedded: the render thread's slot; host: the app's fd table), so the fd a frame names stays open, and its memory alive, until the UI has imported it, even after a resize replaced the ring. The fds travel over a socket pair (`SCM_RIGHTS`; the host inherits its end as `TABBYFIN_PLAYER_FD`, `crates/player/src/remote.rs`).
- **Sync:** `glFinish` after mpv draws, before the frame is published, so the UI never samples a frame GL is still writing; and the ring of three (`opengl.rs`), so mpv writes an image again only two frames after it was sent, long after the UI (which always draws the newest frame) has sampled it. No fences or semaphores yet: fences/semaphores were considered under the old wgpu-hal import (GL binary semaphores need exactly one wait per signal, while the UI skips frames); Rune's import copies on first draw instead. `glFinish` costs the render thread the GPU's time per frame, which it would wait for anyway. If real drivers show tearing or stale frames (the import has no acquire barrier from the external queue family either), that's the next step (ROADMAP 2.9).
- **Measured on WSL** (debug, 1080p H.264 in a 1280×800 window, `TABBYFIN_VIDEO=gpu`, everything on the CPU): app ~135%, host ~200%, against ~143% and ~63% for software frames. On a software rasterizer the GPU path costs more, hence the rule; on a real GPU both sides should drop to a few percent, which is still to be measured.
- **Not tested yet:** real Mesa GPUs (AMD/Intel) and NVIDIA's proprietary driver. The extensions are standard there, but driver quirks with linear tiling are possible (`docs/TESTING.md` §2).

## Windows GPU frames

`crates/app/src/widgets/video.rs` (named-texture push into Rune's `NativeSurface`), `crates/player/src/libmpv/{angle,wgl,d3d11}.rs` (renderers), `crates/player/src/wire.rs` (`SharedHandle`).

- **When:** Rune drew the window on DX12 on a hardware adapter. The app sends that adapter's LUID (`adapter_luid()`); a CPU adapter gets pixels.
- **Same GPU:** D3D12 only opens textures made on its own adapter, so the player makes its textures there (`d3d11.rs`). ANGLE gets the LUID as display attributes (`EGL_PLATFORM_ANGLE_D3D_LUID_HIGH_ANGLE` / `_LOW_ANGLE`, when ANGLE has `EGL_ANGLE_platform_angle_d3d_luid`), and the player then checks the adapter of the D3D11 device ANGLE made; another adapter is an error, so WGL is tried. The WGL path creates its D3D11 device on the DXGI adapter with that LUID (`EnumAdapterByLuid`, `D3D_DRIVER_TYPE_UNKNOWN`); its OpenGL runs wherever the driver puts it, and if that's the other GPU of a laptop the interop fails and playback uses software frames.
- **NT handles:** D3D12 can't open D3D11's legacy share handles. Each ring texture is made with `D3D11_RESOURCE_MISC_SHARED | D3D11_RESOURCE_MISC_SHARED_NTHANDLE` (no keyed mutex) and shared with `IDXGIResource1::CreateSharedHandle` under a name, `Local\tabbyfin-video-<pid>-<process start>-<id>`: unique per texture and never reused, so a name can only open the texture it was made for. The widget pushes the name into Rune's `NativeSurface` (`SharedTexture::named`), and Rune opens and copies it on first draw, so nothing has to be duplicated into the app's process and the same frames work from the host and embedded. Named handles need no `DuplicateHandle` (which would need the app's process handle in the host). The wire message is `SharedHandle { id, name, width, height }` (`crates/player/src/wire.rs`).
- **Texture lifetime:** a name opens only while some handle to the texture is open. `SharedFrame` holds the texture's NT handle (`Arc<OwnedHandle>`, shared with its ring slot), so in-process a frame keeps its texture alive until the UI has drawn it, even after a resize replaced the ring. Frames from the host arrive without it; the host keeps the handles of the last 6 frames it sent (two rings). If a name doesn't open anyway (`ImportError::Gone`), the widget keeps the last frame up and waits for the next one; 10 in a row count as a failed import. Once Rune has copied a texture, the copy is Rune's own.
- **Import:** the widget hands Rune the texture's name, its size and a frame sequence number (`push_shared`); Rune opens the named BGRA8 texture and copies it once, inside Rune, on first draw.
- **Resource state:** handled inside Rune now (it copies the texture on first draw); the app declares no wgpu texture uses for these frames.
- **Sync:** `glFinish` before the frame is published, and the ring of three. No shared fences (ROADMAP 2.9); no tearing was seen on the RX 6600.
- **Fallback:** ANGLE, then WGL, then software, as before; a failed import switches the session to software frames (the handshake's fallback above).
- **The `dxva2-egl` warning:** with ANGLE, mpv probes its `dxva2-egl` hwdec (D3D9 textures shared through EGL), can't get an EGL surface, and logs `mpv: [libmpv_render/dxva2-egl] Failed to create EGL surface` once at the start of every playback, then decodes with `d3d11va`. It's the same on every codec and version tried (H.264 1080p, HEVC 4K 10-bit), once per playback and not again after a resize; the WGL and software paths don't log it. It's mpv's own probe, not the frame path.
- **Measured** (debug builds, RX 6600, Test Movie's 4K HEVC 10-bit version at 24 fps in a 1296×759 window, rendered at 1280×720; Windows-side CPU time over 8–10 s windows, after the first seconds; a temporary counter showed the UI drawing all 24 frames a second):

  | Path | App | Player host | Together | Embedded (`TABBYFIN_PLAYER=embedded`) |
  |---|---|---|---|---|
  | ANGLE, `d3d11va` | 3–14% | 5–17% | 14–26% (mostly 14–21%) | 18–19% (15–17% with `WGPU_VALIDATION=0`) |
  | WGL, `d3d11va-copy` | 4–12% | ~23% | 27–34% | — |
  | Software (`TABBYFIN_VIDEO=software`) | 13–20% | 100–137% | — | — |

  How the CPU splits between the app and the host varies from sample to sample, more than the sum does. Release builds weren't measured.
- **Packaging:** on Windows the zip carries ANGLE (MSYS2's ucrt64 build, about 12 MB with its runtime DLLs, `packaging/angle.lock`, `packaging/fetch-angle.sh`). Delete `libEGL.dll` next to the exe to try the WGL path.

## Software frames

Every path ends here when no import can be used; it's also what macOS shows for now.

- mpv renders `rgb0`, the alpha byte is forced to 255, and the pixels go tightly packed as RGBA (`VideoFrame`), which is what a `Rgba8Unorm` texture takes as is.
- The video widget hands each frame to Rune's `Pixels` buffer (`pixels.set(width, height, rgba)`) and draws it with `pixels_fit`, letterboxed; it wakes the UI shortly after each frame arrives.
- Measured with debug builds, 1080p H.264 in a 1280×800 window (rendered at 1280×720), 25 s into playback (the first seconds also pay for mpv reading the file ahead):

  | | App | Player host | Embedded (`TABBYFIN_PLAYER=embedded`) |
  |---|---|---|---|
  | WSL (llvmpipe) | ~148% | ~65% | ~191% |
  | Windows (RX 6600, `TABBYFIN_VIDEO=software`) | ~7% | ~29% | ~45% |

  Paused: 0%, since mpv renders nothing new and nothing repaints.
- **Repaints:** a wake task watches the frame channel and asks for one UI frame 1 ms after a new frame (`wake_after`), so a paused video (mpv renders nothing new) repaints nothing.
- **Dropping the widget** drops its `NativeSurface`/`Pixels` buffers and stops the wake task at once; there is no deferred unregister any more.
- **No HDR:** frames are 8-bit RGBA, so HDR is tone-mapped to SDR by mpv (correct, but not HDR). Real HDR output needs a 10-bit/FP16 shared texture and an HDR swapchain, which the app doesn't have (ROADMAP 2.8).

## Test loop for Windows

- Build and run natively: `mise run run`, which fetches libmpv and ANGLE beside the exe first (a plain `cargo run -p tabbyfin` needs `mise run dev:assets` once). wgpu's DX12 backend compiles its shaders at runtime, so it doesn't need `fxc.exe`.
- The log goes to the terminal that started it and to a daily file (*Settings → Storage → Logs → Open folder*); `TABBYFIN_MPV_LOG=info` adds mpv's own.
- `TABBYFIN_VIDEO=software|gpu` forces either video path, and `TABBYFIN_PLAYER=embedded` keeps libmpv in the app's process.
- CI produces the MSVC release builds.
