//! GPU video output on Linux: mpv renders through OpenGL (libmpv's only GPU render API) into
//! linear Vulkan images exported as dmabufs (`VK_EXT_external_memory_dma_buf`), imported back
//! into GL as EGLImages (`EGL_EXT_image_dma_buf_import`) for mpv to draw into. The app's wgpu
//! (Vulkan) device imports the same dmabuf in Rune's NativeSurface and copies it once, on its
//! own device, the first time it draws the frame, so frames never pass through the CPU.
//!
//! Memory can only be shared within one GPU, so everything here is on the app's: the
//! exporting Vulkan device is the one at the app's render node ([`VideoImport::Dmabuf`], from
//! Rune's `import_target`), and the OpenGL context is made on the EGL device whose GL reports
//! that device's UUID. Rune does not expose its wgpu adapter or the adapter's UUID, so the
//! negotiation carries the render node instead, and this exporter resolves it twice: to a
//! Vulkan device by `VK_EXT_physical_device_drm` (whose UUID it then uses for the OpenGL
//! matching above), never by parsing EGL device strings, which name the primary node.
//! See `docs/in-app-video.md` (phase 3) and `examples/vk_interop_probe.rs`.
//!
//! Format and layout are fixed by Rune's importer: `DRM_FORMAT_ARGB8888` (memory bytes
//! B, G, R, A per pixel) with modifier `DRM_FORMAT_MOD_LINEAR` (0), in a
//! `VK_FORMAT_B8G8R8A8_UNORM` image created with a modifier list holding only that modifier,
//! so the driver has no other choice; the chosen modifier is still read back
//! (`vkGetImageDrmFormatModifierPropertiesEXT`) and anything else fails setup, for the
//! software fallback. The row pitch comes from `vkGetImageSubresourceLayout` and travels in
//! each frame as the dmabuf stride.
//!
//! Sync: like the opaque-fd path this replaces, there are no fences. `render` finishes GL
//! (`glFinish`) before a frame is published, so the UI (and Rune's copy, which brackets its
//! read with its own acquire/release barriers) never reads a frame GL is still writing; the
//! dmabuf's implicit sync covers the cross-device hand-off. Reuse is still governed by the
//! ring of three in `opengl.rs`: a slot is written again only two frames after it was sent,
//! by which time Rune has long finished its copy (its `on_read` callback is how the app
//! would hear otherwise; today it only logs). The dmabuf fd is duplicated per frame, so a
//! frame keeps its memory alive in the UI even after the ring has moved on.
//!
//! [`VideoImport::Dmabuf`]: super::VideoImport::Dmabuf

use std::ffi::{CStr, c_char, c_void};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ash::{khr, vk};
use khronos_egl as egl;

use super::Core;
use super::opengl::{
    Backend, GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER, GL_FRAMEBUFFER_COMPLETE, GL_RENDERER, GL_TEXTURE_2D, GetProcAddress,
    cast, failed,
};
use super::video::SharedFrame;
use crate::{Error, Result};

const GL_DEVICE_UUID_EXT: u32 = 0x9597;
const EGL_PLATFORM_DEVICE_EXT: u32 = 0x313F;

// EGL_EXT_image_dma_buf_import (+ _modifiers), not in khronos-egl's constants.
const EGL_LINUX_DMA_BUF_EXT: egl::Enum = 0x3270;
const EGL_LINUX_DRM_FOURCC_EXT: egl::Attrib = 0x3271;
const EGL_DMA_BUF_PLANE0_FD_EXT: egl::Attrib = 0x3272;
const EGL_DMA_BUF_PLANE0_OFFSET_EXT: egl::Attrib = 0x3273;
const EGL_DMA_BUF_PLANE0_PITCH_EXT: egl::Attrib = 0x3274;
const EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT: egl::Attrib = 0x3443;
const EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT: egl::Attrib = 0x3444;

/// The shared image layout; the app's importer (`widgets/video.rs`) must match it: memory
/// bytes B, G, R, A per pixel, i.e. DRM_FORMAT_ARGB8888 checked by Rune's importer.
const FORMAT: vk::Format = vk::Format::B8G8R8A8_UNORM;
const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");
/// `DRM_FORMAT_MOD_LINEAR`, the only modifier Rune imports.
const MODIFIER_LINEAR: u64 = 0;
const HANDLE_TYPE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;

/// Ids for shared images, unique across players in this process.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

type Egl = egl::DynamicInstance<egl::EGL1_4>;

/// `eglCreateImageKHR` (or core `eglCreateImage`): EGLImage from a dmabuf. The attribute
/// list is `EGLAttrib`s (`usize` here), terminated by `EGL_NONE`.
type EglCreateImage =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut c_void, *const egl::Attrib) -> *mut c_void;
type EglDestroyImage = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;

struct EglImageFns {
    create: EglCreateImage,
    destroy: EglDestroyImage,
}

#[allow(non_snake_case)]
struct Gl {
    glGetString: unsafe extern "C" fn(u32) -> *const u8,
    glGetUnsignedBytei_vEXT: unsafe extern "C" fn(u32, u32, *mut u8),
    glGenTextures: unsafe extern "C" fn(i32, *mut u32),
    glDeleteTextures: unsafe extern "C" fn(i32, *const u32),
    glBindTexture: unsafe extern "C" fn(u32, u32),
    glEGLImageTargetTexture2DOES: unsafe extern "C" fn(u32, *mut c_void),
    glGenFramebuffers: unsafe extern "C" fn(i32, *mut u32),
    glDeleteFramebuffers: unsafe extern "C" fn(i32, *const u32),
    glBindFramebuffer: unsafe extern "C" fn(u32, u32),
    glFramebufferTexture2D: unsafe extern "C" fn(u32, u32, u32, u32, i32),
    glCheckFramebufferStatus: unsafe extern "C" fn(u32) -> u32,
    glFinish: unsafe extern "C" fn(),
}

/// libmpv's GL loader callback; `ctx` is the renderer's `Egl`, alive while the mpv context exists.
unsafe extern "C" fn get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: `ctx` points to the renderer's `Egl`, alive while the mpv context exists.
    let egl = unsafe { &*(ctx as *const Egl) };
    let Ok(name) = unsafe { CStr::from_ptr(name) }.to_str() else {
        return ptr::null_mut();
    };
    egl.get_proc_address(name).map_or(ptr::null_mut(), |f| f as *mut c_void)
}

/// One shared image: a Vulkan dmabuf exported to the UI (`fd`) and imported into GL.
pub(crate) struct Slot {
    id: u64,
    image: vk::Image,
    memory: vk::DeviceMemory,
    stride: u32,
    modifier: u64,
    /// For the UI, which imports a duplicate. Shared with the frames that use this image, so it
    /// stays open (and the memory with it) until the last of them is gone, even after the ring
    /// moved on.
    fd: Arc<OwnedFd>,
    egl_image: *mut c_void,
    gl_texture: u32,
    fbo: u32,
}

/// The exporting Vulkan device. It only allocates memory; GL renders and the UI samples.
struct Exporter {
    _entry: ash::Entry,
    instance: ash::Instance,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    fd_loader: khr::external_memory_fd::Device,
    drm_loader: ash::ext::image_drm_format_modifier::Device,
    /// `VkPhysicalDeviceIDProperties::deviceUUID` of `physical`: how the OpenGL side finds
    /// the same GPU.
    device_uuid: [u8; 16],
}

/// The render minor in a render node path (`/dev/dri/renderD128` -> 128), as Rune formats it
/// from `VK_EXT_physical_device_drm`.
fn render_minor(render_node: &str) -> Result<i64> {
    let minor = render_node
        .strip_prefix("/dev/dri/renderD")
        .ok_or_else(|| failed(format!("{render_node} is not a DRI render node")))?;
    minor
        .parse::<i64>()
        .map_err(|_| failed(format!("{render_node} is not a DRI render node")))
}

/// Whether `physical` can make a linear (single-plane, modifier 0) `FORMAT` image GL can
/// render into and Rune can import. Asked before the device exists, so setup fails (and the
/// player falls back to software pixels) rather than a slot failing mid-playback.
fn linear_modifier_supported(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<()> {
    // SAFETY: plain queries on a live physical device; the lists are sized by a first call.
    unsafe {
        let query = |modifiers: &mut [vk::DrmFormatModifierPropertiesEXT]| {
            let mut info =
                vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default().drm_format_modifier(MODIFIER_LINEAR);
            let mut list = vk::DrmFormatModifierPropertiesListEXT::default().drm_format_modifier_properties(modifiers);
            // The info struct is an input-only member of the chain; ash's typed `push_next`
            // does not accept it, so chain it by hand at the head.
            let mut props = vk::FormatProperties2::default().push_next(&mut list);
            info.p_next = props.p_next;
            props.p_next = &mut info as *mut _ as *mut c_void;
            instance.get_physical_device_format_properties2(physical, FORMAT, &mut props);
            list.drm_format_modifier_count as usize
        };
        let mut none: [vk::DrmFormatModifierPropertiesEXT; 0] = [];
        let count = query(&mut none);
        let mut modifiers: Vec<_> = (0..count)
            .map(|_| vk::DrmFormatModifierPropertiesEXT::default())
            .collect();
        query(&mut modifiers);
        let needed = vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE;
        let linear = modifiers.iter().find(|m| {
            m.drm_format_modifier == MODIFIER_LINEAR
                && m.drm_format_modifier_plane_count == 1
                && m.drm_format_modifier_tiling_features.contains(needed)
        });
        match linear {
            Some(_) => Ok(()),
            None => Err(failed("this GPU has no linear ARGB8888 dmabuf layout")),
        }
    }
}

impl Exporter {
    /// Picks the Vulkan device at `render_node` (the app's GPU), checks it can export linear
    /// dmabufs, and makes a device that can.
    fn new(render_node: &str) -> Result<Self> {
        let render_minor = render_minor(render_node)?;
        // SAFETY: plain Vulkan setup; objects are destroyed in `Drop`.
        unsafe {
            let entry = ash::Entry::load().map_err(failed)?;
            let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
            let instance = entry
                .create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None)
                .map_err(failed)?;
            let fail_instance = |err: Error| {
                instance.destroy_instance(None);
                err
            };
            let physical_devices = match instance.enumerate_physical_devices() {
                Ok(devices) => devices,
                Err(err) => return Err(fail_instance(failed(err))),
            };
            let mut found = None;
            for device in physical_devices {
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
                let mut props = vk::PhysicalDeviceProperties2::default()
                    .push_next(&mut id)
                    .push_next(&mut drm);
                instance.get_physical_device_properties2(device, &mut props);
                if drm.has_render == vk::TRUE && drm.render_minor == render_minor {
                    found = Some((device, id.device_uuid));
                    break;
                }
            }
            let Some((physical, device_uuid)) = found else {
                return Err(fail_instance(failed(format!("no Vulkan device at {render_node}"))));
            };
            let extension_names = [
                khr::external_memory_fd::NAME,
                ash::ext::external_memory_dma_buf::NAME,
                ash::ext::image_drm_format_modifier::NAME,
            ];
            let supported = match instance.enumerate_device_extension_properties(physical) {
                Ok(supported) => supported,
                Err(err) => return Err(fail_instance(failed(err))),
            };
            if let Some(missing) = extension_names
                .iter()
                .find(|name| !supported.iter().any(|e| e.extension_name_as_c_str() == Ok(**name)))
            {
                return Err(fail_instance(failed(format!(
                    "the Vulkan device at {render_node} lacks {}",
                    missing.to_string_lossy()
                ))));
            }
            if let Err(err) = linear_modifier_supported(&instance, physical) {
                return Err(fail_instance(err));
            }
            let queue_family = instance
                .get_physical_device_queue_family_properties(physical)
                .iter()
                .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                .unwrap_or(0) as u32;
            let priorities = [1.0];
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family)
                .queue_priorities(&priorities)];
            let extensions = [
                khr::external_memory_fd::NAME.as_ptr(),
                ash::ext::external_memory_dma_buf::NAME.as_ptr(),
                ash::ext::image_drm_format_modifier::NAME.as_ptr(),
            ];
            let device = match instance.create_device(
                physical,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions),
                None,
            ) {
                Ok(device) => device,
                Err(err) => return Err(fail_instance(failed(err))),
            };
            let fd_loader = khr::external_memory_fd::Device::new(&instance, &device);
            let drm_loader = ash::ext::image_drm_format_modifier::Device::new(&instance, &device);
            Ok(Self {
                _entry: entry,
                instance,
                physical,
                device,
                fd_loader,
                drm_loader,
                device_uuid,
            })
        }
    }

    /// An image with exportable dedicated memory, and its row pitch in bytes. The image is
    /// created with a DRM modifier list holding only `MODIFIER_LINEAR`, so the driver must
    /// lay it out linearly; the chosen modifier and the pitch are read back and checked
    /// against what Rune's importer accepts.
    fn allocate(&self, width: u32, height: u32) -> Result<(vk::Image, vk::DeviceMemory, u32)> {
        // SAFETY: valid device; objects are freed by `free` (or here on failure).
        unsafe {
            let modifiers = [MODIFIER_LINEAR];
            let mut modifier_list =
                vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&modifiers);
            let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(HANDLE_TYPE);
            let info = vk::ImageCreateInfo::default()
                .push_next(&mut external)
                .push_next(&mut modifier_list)
                .image_type(vk::ImageType::TYPE_2D)
                .format(FORMAT)
                .extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .usage(
                    vk::ImageUsageFlags::SAMPLED
                        | vk::ImageUsageFlags::COLOR_ATTACHMENT
                        | vk::ImageUsageFlags::TRANSFER_SRC,
                )
                .initial_layout(vk::ImageLayout::PREINITIALIZED);
            let image = self.device.create_image(&info, None).map_err(failed)?;
            let fail_image = |err: Error| {
                self.device.destroy_image(image, None);
                err
            };
            let mut chosen = vk::ImageDrmFormatModifierPropertiesEXT::default();
            if let Err(err) = self
                .drm_loader
                .get_image_drm_format_modifier_properties(image, &mut chosen)
            {
                return Err(fail_image(failed(err)));
            }
            if chosen.drm_format_modifier != MODIFIER_LINEAR {
                return Err(fail_image(failed(format!(
                    "the driver chose dmabuf modifier {:#x}, not linear",
                    chosen.drm_format_modifier
                ))));
            }
            let layout = self.device.get_image_subresource_layout(
                image,
                vk::ImageSubresource {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    array_layer: 0,
                },
            );
            let requirements = self.device.get_image_memory_requirements(image);
            let stride = match u32::try_from(layout.row_pitch) {
                Ok(stride) if layout.offset == 0 && stride >= width.saturating_mul(4) => stride,
                _ => {
                    return Err(fail_image(failed(format!(
                        "dmabuf rows of {} bytes cannot hold {width} pixels at offset {}",
                        layout.row_pitch, layout.offset
                    ))));
                }
            };
            if u64::from(stride) * u64::from(height) > requirements.size {
                return Err(fail_image(failed("the dmabuf is smaller than its rows")));
            }
            let properties = self.instance.get_physical_device_memory_properties(self.physical);
            let candidates =
                (0..properties.memory_type_count).filter(|i| requirements.memory_type_bits & (1 << i) != 0);
            let memory_type = candidates
                .clone()
                .find(|i| {
                    properties.memory_types[*i as usize]
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .or_else(|| candidates.clone().next());
            let Some(memory_type) = memory_type else {
                return Err(fail_image(failed("no memory type for the shared image")));
            };
            let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(HANDLE_TYPE);
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let allocate = vk::MemoryAllocateInfo::default()
                .push_next(&mut export)
                .push_next(&mut dedicated)
                .allocation_size(requirements.size)
                .memory_type_index(memory_type);
            let memory = match self.device.allocate_memory(&allocate, None) {
                Ok(memory) => memory,
                Err(err) => return Err(fail_image(failed(err))),
            };
            if let Err(err) = self.device.bind_image_memory(image, memory, 0) {
                self.free(image, memory);
                return Err(failed(err));
            }
            Ok((image, memory, stride))
        }
    }

    /// A new dmabuf fd for `memory`, owned by the caller.
    fn export(&self, memory: vk::DeviceMemory) -> Result<OwnedFd> {
        let info = vk::MemoryGetFdInfoKHR::default()
            .memory(memory)
            .handle_type(HANDLE_TYPE);
        // SAFETY: valid exportable memory; the fd is new and owned by us.
        let fd = unsafe { self.fd_loader.get_memory_fd(&info) }.map_err(failed)?;
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    fn free(&self, image: vk::Image, memory: vk::DeviceMemory) {
        // SAFETY: objects created by this device and no longer used by it.
        unsafe {
            self.device.destroy_image(image, None);
            self.device.free_memory(memory, None);
        }
    }
}

impl Drop for Exporter {
    fn drop(&mut self) {
        // SAFETY: all images and memory were freed first.
        unsafe {
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

pub(crate) struct EglVulkan {
    /// Boxed so its address is stable for libmpv's `get_proc_address` context.
    egl: Box<Egl>,
    display: egl::Display,
    context: egl::Context,
    gl: Gl,
    egl_image: EglImageFns,
    /// The display advertises the dmabuf modifier attributes, so they are passed (as 0).
    dmabuf_modifiers: bool,
    exporter: Exporter,
}

impl EglVulkan {
    /// Sets up EGL/OpenGL and the exporting Vulkan device on the calling (render) thread, both
    /// on the GPU at `render_node` (the app's).
    pub fn new(core: &Core, render_node: &str) -> Result<Self> {
        let egl = Box::new(unsafe { Egl::load_required() }.map_err(failed)?);
        let exporter = Exporter::new(render_node)?;
        let opened = open_on_device(&egl, exporter.device_uuid)?;
        if !super::video::hardware_renderer(&opened.renderer) {
            let renderer = &opened.renderer;
            opened.close(&egl);
            return Err(failed(format!("{renderer} is a software OpenGL renderer")));
        }
        super::video::adapt_to_renderer(core, &opened.renderer);
        let Opened {
            display,
            context,
            gl,
            egl_image,
            dmabuf_modifiers,
            ..
        } = opened;
        Ok(Self {
            egl,
            display,
            context,
            gl,
            egl_image,
            dmabuf_modifiers,
            exporter,
        })
    }
}

/// An OpenGL context, current on this thread, with what's needed to import dmabufs into GL.
struct Opened {
    display: egl::Display,
    context: egl::Context,
    gl: Gl,
    egl_image: EglImageFns,
    dmabuf_modifiers: bool,
    renderer: String,
    /// `GL_DEVICE_UUID_EXT`: the GPU it runs on, as Vulkan names it.
    uuid: [u8; 16],
}

impl Opened {
    fn close(&self, egl: &Egl) {
        let _ = egl.make_current(self.display, None, None, None);
        let _ = egl.destroy_context(self.display, self.context);
    }
}

/// An OpenGL context on the GPU with `device_uuid`. The default display first, which is that GPU
/// unless there are several (a laptop's integrated and discrete GPUs, where the window may be on
/// either); then each EGL device (`EGL_EXT_device_enumeration`, `EGL_EXT_platform_device`).
fn open_on_device(egl: &Egl, device_uuid: [u8; 16]) -> Result<Opened> {
    // SAFETY: the default display needs no native display.
    let default = unsafe { egl.get_display(egl::DEFAULT_DISPLAY) };
    let mut tried = Vec::new();
    for display in default.into_iter().map(Ok).chain(device_displays(egl)) {
        let opened = match display.and_then(|display| open(egl, display)) {
            Ok(opened) => opened,
            Err(err) => {
                tracing::debug!("no OpenGL on an EGL display: {err}");
                continue;
            }
        };
        if opened.uuid == device_uuid {
            tracing::info!(renderer = %opened.renderer, "OpenGL context for mpv");
            return Ok(opened);
        }
        tried.push(opened.renderer.clone());
        opened.close(egl);
    }
    Err(failed(format!(
        "no OpenGL on the app's GPU (OpenGL found: {})",
        if tried.is_empty() {
            "none".into()
        } else {
            tried.join(", ")
        }
    )))
}

/// A display for each EGL device, made as they're needed, where EGL can list them.
fn device_displays(egl: &Egl) -> impl Iterator<Item = Result<egl::Display>> + '_ {
    type QueryDevices = unsafe extern "C" fn(i32, *mut *mut c_void, *mut i32) -> u32;
    type GetPlatformDisplay = unsafe extern "C" fn(u32, *mut c_void, *const i32) -> *mut c_void;

    let client = egl
        .query_string(None, egl::EXTENSIONS)
        .map(|extensions| extensions.to_string_lossy().into_owned())
        .unwrap_or_default();
    let has = |name: &str| client.split_ascii_whitespace().any(|e| e == name);
    let supported = (has("EGL_EXT_device_enumeration") || has("EGL_EXT_device_base")) && has("EGL_EXT_platform_device");
    let functions = supported
        .then(|| {
            let query: QueryDevices = unsafe { cast(egl.get_proc_address("eglQueryDevicesEXT")?) };
            let display: GetPlatformDisplay = unsafe { cast(egl.get_proc_address("eglGetPlatformDisplayEXT")?) };
            Some((query, display))
        })
        .flatten();
    let devices = functions.map_or_else(Vec::new, |(query, _)| {
        let mut count = 0;
        // SAFETY: first the count, then up to that many handles into a buffer that long.
        unsafe {
            if query(0, ptr::null_mut(), &mut count) == 0 || count <= 0 {
                return Vec::new();
            }
            let mut devices = vec![ptr::null_mut(); count as usize];
            if query(count, devices.as_mut_ptr(), &mut count) == 0 {
                return Vec::new();
            }
            devices.truncate(count.max(0) as usize);
            devices
        }
    });
    devices.into_iter().map(move |device| {
        let (_, get_display) = functions.expect("devices are only listed with the functions");
        let attributes = [egl::NONE];
        // SAFETY: a device EGL just listed, and an empty attribute list.
        let display = unsafe { get_display(EGL_PLATFORM_DEVICE_EXT, device, attributes.as_ptr()) };
        if display.is_null() {
            return Err(failed("no EGL display for a device"));
        }
        // SAFETY: a display EGL just returned.
        Ok(unsafe { egl::Display::from_ptr(display) })
    })
}

/// An OpenGL context on `display`, made current, if it can import a dmabuf as a texture.
fn open(egl: &Egl, display: egl::Display) -> Result<Opened> {
    // SAFETY: EGL/GL setup on this thread; every object is checked and cleaned up.
    unsafe {
        egl.initialize(display).map_err(failed)?;
        egl.bind_api(egl::OPENGL_API).map_err(failed)?;
        // No surface: mpv draws into our framebuffers only. (Without this EGL wants window
        // surfaces, which a device's display doesn't have.)
        let attributes = [egl::RENDERABLE_TYPE, egl::OPENGL_BIT, egl::SURFACE_TYPE, 0, egl::NONE];
        let config = egl
            .choose_first_config(display, &attributes)
            .map_err(failed)?
            .ok_or_else(|| failed("no EGL config"))?;
        let context = egl
            .create_context(display, config, None, &[egl::NONE])
            .map_err(failed)?;
        let fail = |err: Error| {
            let _ = egl.make_current(display, None, None, None);
            let _ = egl.destroy_context(display, context);
            err
        };
        if let Err(err) = egl.make_current(display, None, None, Some(context)) {
            return Err(fail(failed(err)));
        }

        macro_rules! gl {
            ($($name:ident),*) => {
                Gl { $($name: match egl.get_proc_address(stringify!($name)) {
                    Some(f) => cast(f),
                    None => return Err(fail(failed(concat!(stringify!($name), " missing")))),
                },)* }
            };
        }
        let gl = gl!(
            glGetString,
            glGetUnsignedBytei_vEXT,
            glGenTextures,
            glDeleteTextures,
            glBindTexture,
            glEGLImageTargetTexture2DOES,
            glGenFramebuffers,
            glDeleteFramebuffers,
            glBindFramebuffer,
            glFramebufferTexture2D,
            glCheckFramebufferStatus,
            glFinish
        );
        let renderer = CStr::from_ptr((gl.glGetString)(GL_RENDERER) as *const c_char)
            .to_string_lossy()
            .into_owned();
        let extensions = egl
            .query_string(Some(display), egl::EXTENSIONS)
            .map(|extensions| extensions.to_string_lossy().into_owned())
            .unwrap_or_default();
        let has = |name: &str| extensions.split_ascii_whitespace().any(|e| e == name);
        if !has("EGL_EXT_image_dma_buf_import") {
            return Err(fail(failed(format!(
                "{renderer}: EGL_EXT_image_dma_buf_import isn't supported"
            ))));
        }
        let dmabuf_modifiers = has("EGL_EXT_image_dma_buf_import_modifiers");
        let create = egl
            .get_proc_address("eglCreateImageKHR")
            .or_else(|| egl.get_proc_address("eglCreateImage"));
        let destroy = egl
            .get_proc_address("eglDestroyImageKHR")
            .or_else(|| egl.get_proc_address("eglDestroyImage"));
        let egl_image = match (create, destroy) {
            (Some(create), Some(destroy)) => EglImageFns {
                create: cast(create),
                destroy: cast(destroy),
            },
            _ => return Err(fail(failed("eglCreateImageKHR missing"))),
        };
        let mut uuid = [0u8; 16];
        (gl.glGetUnsignedBytei_vEXT)(GL_DEVICE_UUID_EXT, 0, uuid.as_mut_ptr());
        Ok(Opened {
            display,
            context,
            gl,
            egl_image,
            dmabuf_modifiers,
            renderer,
            uuid,
        })
    }
}

impl Backend for EglVulkan {
    type Slot = Slot;

    fn proc_address(&self) -> (GetProcAddress, *mut c_void) {
        (get_proc_address, &*self.egl as *const Egl as *mut c_void)
    }

    fn render(
        &self,
        slot: &Slot,
        (width, height): (u32, u32),
        draw: impl FnOnce(u32) -> Result<()>,
    ) -> Result<SharedFrame> {
        let drawn = draw(slot.fbo);
        // Make sure the frame is complete before the UI's device reads it: the UI only hears of
        // it after this, and has no other way to wait for GL.
        // SAFETY: on the thread owning the context.
        unsafe { (self.gl.glFinish)() };
        drawn?;
        Ok(SharedFrame {
            id: slot.id,
            fd: slot.fd.clone(),
            stride: slot.stride,
            modifier: slot.modifier,
            width,
            height,
        })
    }

    fn create_slot(&self, width: u32, height: u32) -> Result<Slot> {
        let (image, memory, stride) = self.exporter.allocate(width, height)?;
        let exported = (|| Ok::<_, Error>((self.exporter.export(memory)?, self.exporter.export(memory)?)))();
        let (ui_fd, gl_fd) = match exported {
            Ok(fds) => fds,
            Err(err) => {
                self.exporter.free(image, memory);
                return Err(err);
            }
        };
        // EGL_EXT_image_dma_buf_import: EGL takes a reference to the dmabuf and the
        // application keeps (and closes) its fd, on success and failure alike; `gl_fd` is
        // that fd, dropped right after the call.
        let mut attribs: Vec<egl::Attrib> = vec![
            egl::WIDTH as egl::Attrib,
            width as egl::Attrib,
            egl::HEIGHT as egl::Attrib,
            height as egl::Attrib,
            EGL_LINUX_DRM_FOURCC_EXT,
            DRM_FORMAT_ARGB8888 as egl::Attrib,
            EGL_DMA_BUF_PLANE0_FD_EXT,
            gl_fd.as_raw_fd() as egl::Attrib,
            EGL_DMA_BUF_PLANE0_OFFSET_EXT,
            0,
            EGL_DMA_BUF_PLANE0_PITCH_EXT,
            stride as egl::Attrib,
        ];
        if self.dmabuf_modifiers {
            attribs.push(EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT);
            attribs.push((MODIFIER_LINEAR as u32) as egl::Attrib);
            attribs.push(EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT);
            attribs.push((MODIFIER_LINEAR >> 32) as egl::Attrib);
        }
        attribs.push(egl::ATTRIB_NONE);
        // SAFETY: the context is current on this thread, `attribs` outlives the call, and the
        // dmabuf is `width` x `height` ARGB8888 with this pitch and modifier (checked in
        // `allocate`, and the memory behind it stays alive in `ui_fd` and the Vulkan image).
        let egl_image = unsafe {
            (self.egl_image.create)(
                self.display.as_ptr(),
                self.context.as_ptr(),
                EGL_LINUX_DMA_BUF_EXT,
                ptr::null_mut(),
                attribs.as_ptr(),
            )
        };
        drop(gl_fd);
        if egl_image.is_null() {
            self.exporter.free(image, memory);
            return Err(failed(format!(
                "eglCreateImage from a dmabuf failed: {:?}",
                self.egl.get_error()
            )));
        }
        let gl = &self.gl;
        // SAFETY: GL calls with the context current; the texture takes the EGLImage as its
        // storage (its 2D target is replaced by the image).
        unsafe {
            let mut gl_texture = 0;
            (gl.glGenTextures)(1, &mut gl_texture);
            (gl.glBindTexture)(GL_TEXTURE_2D, gl_texture);
            (gl.glEGLImageTargetTexture2DOES)(GL_TEXTURE_2D, egl_image);
            (gl.glBindTexture)(GL_TEXTURE_2D, 0);
            let mut fbo = 0;
            (gl.glGenFramebuffers)(1, &mut fbo);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, fbo);
            (gl.glFramebufferTexture2D)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, gl_texture, 0);
            let status = (gl.glCheckFramebufferStatus)(GL_FRAMEBUFFER);
            (gl.glBindFramebuffer)(GL_FRAMEBUFFER, 0);
            let slot = Slot {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                image,
                memory,
                stride,
                modifier: MODIFIER_LINEAR,
                fd: Arc::new(ui_fd),
                egl_image,
                gl_texture,
                fbo,
            };
            if status != GL_FRAMEBUFFER_COMPLETE {
                self.release_slot(slot);
                return Err(failed(format!("framebuffer incomplete: {status:#x}")));
            }
            Ok(slot)
        }
    }

    fn release_slot(&self, slot: Slot) {
        let gl = &self.gl;
        // SAFETY: objects created by this renderer, with the context current. The UI holds its
        // own import of the memory (and frames still hold the fd), so freeing ours doesn't pull
        // it out from under a frame. The texture is deleted before its EGLImage, which it
        // references.
        unsafe {
            (gl.glDeleteFramebuffers)(1, &slot.fbo);
            (gl.glDeleteTextures)(1, &slot.gl_texture);
            if !slot.egl_image.is_null() {
                (self.egl_image.destroy)(self.display.as_ptr(), slot.egl_image);
            }
        }
        self.exporter.free(slot.image, slot.memory);
        drop(slot.fd);
    }
}

impl Drop for EglVulkan {
    fn drop(&mut self) {
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}
