//! Hyprcut fork: VA-API pictures handed to the Program Monitor's Vulkan device, with no readback.
//!
//! On a laptop GPU the readback is the bottleneck: an Intel UHD 620 laptop decodes 8 s of 4K
//! Main 10 HEVC in 1.2 s with the pictures left on the GPU and in 11.5 s with them copied to main
//! memory. Here a decoded surface is exported as DMABUF ([`Display::export_surface`]), each plane
//! is imported as a Vulkan image (`VK_EXT_external_memory_dma_buf` plus
//! `VK_EXT_image_drm_format_modifier`, the driver's own tiling), copied on the GPU into textures
//! the compositor owns, and the import let go. The surface goes back to the decoder at once, so
//! its small pool never runs dry while the frame cache holds pictures.
//!
//! The device has to be opened with those extensions ([`open_device`]) and be the GPU the VA
//! display decodes on ([`install`] compares the DRM render nodes). Anything else, or any error on
//! the way, leaves the decoder reading pictures back as before; the first error turns this path
//! off for the rest of the run and says so in the log.
//!
//! FFI module (docs/adr/0001-platform-ffi.md): every `unsafe` block has a `// SAFETY:` comment.

use std::os::fd::{AsRawFd, IntoRawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

use ash::{ext, khr, vk};
use filmcraft_frame::{Nv12Surface, PixelData, VideoFrame};
use wgpu::hal::api::Vulkan;

use super::ffi::VASurfaceID;
use super::va::{Display, SurfaceDmabuf};
use crate::biplanar::{Biplanar, Geometry, to_frame};

type Result<T> = std::result::Result<T, String>;

/// The device extensions the import needs on top of what wgpu enables.
const EXTENSIONS: [&std::ffi::CStr; 3] = [khr::external_memory_fd::NAME, ext::external_memory_dma_buf::NAME, ext::image_drm_format_modifier::NAME];

/// DRM fourccs of the single-plane layers VA-API exports (`VA_EXPORT_SURFACE_SEPARATE_LAYERS`).
const DRM_R8: u32 = u32::from_le_bytes(*b"R8  ");
const DRM_GR88: u32 = u32::from_le_bytes(*b"GR88");
const DRM_R16: u32 = u32::from_le_bytes(*b"R16 ");
const DRM_GR1616: u32 = u32::from_le_bytes(*b"GR32");

/// The off switch: `HYPRCUT_VAAPI_GPU=0` keeps reading pictures back.
fn switched_off() -> bool {
    std::env::var_os("HYPRCUT_VAAPI_GPU").is_some_and(|v| v == "0")
}

fn message(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// Whether `adapter` is a Vulkan GPU with every extension the import needs, and which optional
/// ones it has (`VK_EXT_queue_family_foreign`, `VK_EXT_physical_device_drm`).
fn advertised(adapter: &wgpu::Adapter) -> Option<Vec<&'static std::ffi::CStr>> {
    // SAFETY: the HAL guard keeps the adapter alive; this only lists its device extensions.
    unsafe {
        let hal = adapter.as_hal::<Vulkan>()?;
        let vk = hal.shared_instance().raw_instance();
        let list = vk.enumerate_device_extension_properties(hal.raw_physical_device()).ok()?;
        let has = |name: &std::ffi::CStr| list.iter().any(|e| e.extension_name_as_c_str().ok() == Some(name));
        if !EXTENSIONS.iter().all(|n| has(n)) {
            return None;
        }
        let mut names = EXTENSIONS.to_vec();
        names.extend([ext::queue_family_foreign::NAME, ext::physical_device_drm::NAME].into_iter().filter(|n| has(n)));
        Some(names)
    }
}

/// Open the window's device on `adapter` with the DMABUF import extensions added, or `None` when
/// the adapter is not Vulkan, lacks them, or the pictures are not meant to stay on the GPU.
pub fn open_device(adapter: &wgpu::Adapter, desc: &wgpu::DeviceDescriptor<'_>) -> Result<Option<(wgpu::Device, wgpu::Queue)>> {
    if switched_off() || !super::va::can_export_surface() {
        return Ok(None);
    }
    let Some(extra) = advertised(adapter) else { return Ok(None) };
    // SAFETY: as in `nvdec::vulkan::open_device`: only advertised extensions are added, and wgpu's
    // requested features, limits, queues and its own extensions stay as they are.
    unsafe {
        let Some(hal) = adapter.as_hal::<Vulkan>() else { return Ok(None) };
        let open = hal
            .open_with_callback(
                desc.required_features,
                &desc.required_limits,
                &desc.memory_hints,
                Some(Box::new(move |args| {
                    for name in &extra {
                        if !args.extensions.contains(name) {
                            args.extensions.push(name);
                        }
                    }
                })),
            )
            .map_err(message)?;
        drop(hal);
        let (device, queue) = adapter.create_device_from_hal::<Vulkan>(open, desc).map_err(message)?;
        Ok(Some((device, queue)))
    }
}

/// The DRM render node (major, minor) of the device's GPU, when the driver tells
/// (`VK_EXT_physical_device_drm`).
fn render_node(hal: &wgpu::hal::vulkan::Device) -> Option<(u32, u32)> {
    if !hal.enabled_device_extensions().contains(&ext::physical_device_drm::NAME) {
        return None;
    }
    let vk = hal.shared_instance().raw_instance();
    let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
    // SAFETY: this only fills the given structures for the live device's physical adapter.
    unsafe { vk.get_physical_device_properties2(hal.raw_physical_device(), &mut vk::PhysicalDeviceProperties2::default().push_next(&mut drm)) };
    (drm.has_render == vk::TRUE).then_some((drm.render_major as u32, drm.render_minor as u32))
}

struct Bridge {
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Whether 10-bit planes (`R16Unorm`, `Rg16Unorm`) can be made on the device
    deep: bool,
    /// The queue family VA-API's pictures are acquired from
    foreign: u32,
    enabled: Arc<AtomicBool>,
    /// The first picture imported (logged once)
    told: AtomicBool,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

/// Keep VA-API pictures on `device` from now on, when it was opened by [`open_device`] and is the
/// GPU the VA display decodes on. The flag turns resident pictures on in the monitor (`None`: the
/// decoder keeps reading pictures back). Says in the log which path is in use.
pub fn install(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Arc<AtomicBool>> {
    let why_not = (|| {
        if switched_off() {
            return Err("switched off (HYPRCUT_VAAPI_GPU=0)".to_string());
        }
        let vendor = super::va::probe().as_ref().map_err(|e| format!("no VA-API driver ({e})"))?;
        // SAFETY: this only reads the enabled extensions and properties of the live device.
        let hal = unsafe { device.as_hal::<Vulkan>() }.ok_or("the window's device is not Vulkan")?;
        if !EXTENSIONS.iter().all(|n| hal.enabled_device_extensions().contains(n)) {
            return Err("the window's Vulkan device was opened without the DMABUF import extensions".into());
        }
        // SAFETY: as above, for the queue.
        if unsafe { queue.as_hal::<Vulkan>() }.is_none_or(|q| q.raw_device().handle() != hal.raw_device().handle()) {
            return Err("the queue is not the device's own".into());
        }
        let ours = render_node(&hal);
        let theirs = super::va::shared_render_node();
        match (ours, theirs) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => return Err(format!("VA-API decodes on render node {b:?}, the window draws on {a:?}")),
            // without the DRM properties the GPU cannot be told apart: only one Intel or AMD GPU
            // in the machine is safe to assume
            _ => return Err("the window's GPU does not report its DRM render node".into()),
        }
        let foreign =
            if hal.enabled_device_extensions().contains(&ext::queue_family_foreign::NAME) { vk::QUEUE_FAMILY_FOREIGN_EXT } else { vk::QUEUE_FAMILY_EXTERNAL };
        let deep = device.features().contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM);
        Ok((vendor.clone(), deep, foreign))
    })();
    match why_not {
        Ok((vendor, deep, foreign)) => {
            let bridge = BRIDGE.get_or_init(|| Bridge {
                device: device.clone(),
                queue: queue.clone(),
                deep,
                foreign,
                enabled: Arc::new(AtomicBool::new(true)),
                told: AtomicBool::new(false),
            });
            if bridge.device != *device {
                return None;
            }
            log::info!("VA-API pictures stay on the GPU ({vendor}; DMABUF into Vulkan{})", if deep { ", 8 and 10-bit" } else { ", 8-bit only" });
            Some(bridge.enabled.clone())
        }
        Err(why) => {
            log::info!("VA-API pictures are read back to memory: {why}");
            None
        }
    }
}

/// The picture in `surface` as textures on the monitor's device, or `None` to read it back
/// instead (no device installed, the path switched off, a layout it does not take, or an error,
/// which turns it off for good).
pub(crate) fn receive(display: &Display, surface: VASurfaceID, geometry: &Geometry) -> Option<VideoFrame> {
    let bridge = BRIDGE.get()?;
    let (x, y, width, height) = geometry.crop;
    if !bridge.enabled.load(Ordering::Relaxed)
        || !matches!(geometry.bits, 8 | 10)
        || (geometry.bits == 10 && !bridge.deep)
        || !x.is_multiple_of(2)
        || !y.is_multiple_of(2)
        || !width.is_multiple_of(2)
        || !height.is_multiple_of(2)
        || width.max(height) > bridge.device.limits().max_texture_dimension_2d
    {
        return None;
    }
    match bridge.copy(display, surface, geometry) {
        Ok(surface) => {
            if !bridge.told.swap(true, Ordering::Relaxed) {
                log::info!("VA-API: first {width}x{height} {}-bit picture imported on the GPU", geometry.bits);
            }
            Some(VideoFrame {
                width,
                height,
                data: PixelData::Nv12(Arc::new(surface)),
                color: geometry.color,
                par: geometry.par,
                pts: filmcraft_time::Tick::ZERO,
            })
        }
        Err(err) => {
            if bridge.enabled.swap(false, Ordering::Relaxed) {
                log::warn!("VA-API GPU pictures turned off, reading them back from now on: {err}");
                #[cfg(test)]
                eprintln!("VA-API GPU pictures turned off: {err}");
            }
            None
        }
    }
}

/// Wait until the work submitted to `queue` so far is done, without blocking the window.
///
/// `device.poll(Wait)` holds wgpu's device-wide snatch lock (read) for the whole fence wait; a
/// texture let go meanwhile asks for it to write, and every later reader, the window's own submit
/// among them, queues behind that writer. With a decode worker waiting at every picture the
/// window painted at 15 fps on a UHD 620 laptop. So: a completion callback, and short polls that take
/// the lock only for a moment.
fn settle(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<()> {
    let (send, done) = mpsc::channel();
    queue.on_submitted_work_done(move || {
        let _ = send.send(());
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        device.poll(wgpu::PollType::Poll).map_err(message)?;
        match done.recv_timeout(std::time::Duration::from_micros(250)) {
            Ok(()) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) if std::time::Instant::now() < deadline => {}
            Err(_) => return Err("the GPU did not finish the picture copy within 3 s".into()),
        }
    }
}

/// One plane of an exported surface imported as a Vulkan image, owned until wgpu lets it go.
struct Imported {
    device: ash::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
}

impl Drop for Imported {
    fn drop(&mut self) {
        // SAFETY: the image and its memory were made on this device, are destroyed once, and wgpu
        // calls this only after the last submission that used the image completed (or the import
        // failed before any).
        unsafe {
            self.device.destroy_image(self.image, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

/// The wgpu formats of an exported surface's two layers, and its bits per sample.
fn layer_formats(dmabuf: &SurfaceDmabuf) -> Result<([(wgpu::TextureFormat, vk::Format); 2], u32)> {
    let [luma, chroma] = dmabuf.planes.as_slice() else {
        return Err(format!("the exported surface has {} planes, not 2", dmabuf.planes.len()));
    };
    match (luma.format, chroma.format) {
        (DRM_R8, DRM_GR88) => Ok(([(wgpu::TextureFormat::R8Unorm, vk::Format::R8_UNORM), (wgpu::TextureFormat::Rg8Unorm, vk::Format::R8G8_UNORM)], 8)),
        (DRM_R16, DRM_GR1616) => Ok(([(wgpu::TextureFormat::R16Unorm, vk::Format::R16_UNORM), (wgpu::TextureFormat::Rg16Unorm, vk::Format::R16G16_UNORM)], 10)),
        (a, b) => Err(format!("exported layers {a:#010x} / {b:#010x} are not NV12 or P010")),
    }
}

impl Bridge {
    fn copy(&self, display: &Display, surface: VASurfaceID, geometry: &Geometry) -> Result<Resident> {
        let dmabuf = display.export_surface(surface)?;
        let (formats, bits) = layer_formats(&dmabuf)?;
        if bits != geometry.bits {
            return Err(format!("a {}-bit stream exported {bits}-bit planes", geometry.bits));
        }
        let (x, y, width, height) = geometry.crop;
        if x + width > dmabuf.width || y + height > dmabuf.height {
            return Err(format!("crop {:?} outside the {}x{} surface", geometry.crop, dmabuf.width, dmabuf.height));
        }
        let sizes = [(dmabuf.width, dmabuf.height), (dmabuf.width.div_ceil(2), dmabuf.height.div_ceil(2))];
        let mut sources = Vec::with_capacity(2);
        for (i, plane) in dmabuf.planes.iter().enumerate() {
            sources.push(self.import(&dmabuf, plane, sizes[i], formats[i])?);
        }
        let plane = |w, h, format| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("VA-API plane"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let luma = plane(width, height, formats[0].0);
        let chroma = plane(width / 2, height / 2, formats[1].0);
        let acquire = self.ownership(&sources, true)?;
        let release = self.ownership(&sources, false)?;
        let mut commands = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("VA-API picture") });
        for ((src, _), (dst, origin)) in sources.iter().zip([(&luma, (x, y)), (&chroma, (x / 2, y / 2))]) {
            commands.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: src,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: origin.0, y: origin.1, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                dst.as_image_copy(),
                dst.size(),
            );
        }
        self.queue.submit([acquire, commands.finish(), release]);
        settle(&self.device, &self.queue)?;
        // the imports are let go here (wgpu destroys them once their submission is done, which it
        // is): the decoder may write the surface again
        drop(sources);
        let textures = filmcraft_gpu::Nv12Textures {
            device: self.device.clone(),
            y: luma.create_view(&Default::default()),
            uv: chroma.create_view(&Default::default()),
            bits,
        };
        Ok(Resident { textures, y: luma, uv: chroma, queue: self.queue.clone(), geometry: *geometry, cpu: OnceLock::new() })
    }

    /// Import one plane of `dmabuf` as a Vulkan image in the driver's tiling, wrapped as a wgpu
    /// texture (copy source, already in `TRANSFER_SRC_OPTIMAL` once the acquire barrier ran).
    fn import(
        &self,
        dmabuf: &SurfaceDmabuf,
        plane: &super::va::DmabufPlane,
        (width, height): (u32, u32),
        (format, vk_format): (wgpu::TextureFormat, vk::Format),
    ) -> Result<(wgpu::Texture, vk::Image)> {
        let object = dmabuf.objects.get(plane.object).ok_or("plane in a missing object")?;
        // Vulkan takes the descriptor it imports: hand it a copy, the export keeps its own
        let fd = object.fd.try_clone().map_err(message)?;
        // SAFETY: the HAL guard supplies the live device. Every object made here is destroyed by
        // `Imported` (or by the error path below) exactly once; the descriptor is passed to Vulkan
        // only on a successful import and closed by `fd` otherwise.
        unsafe {
            let hal = self.device.as_hal::<Vulkan>().ok_or("the monitor's device is not Vulkan")?;
            let vk = hal.shared_instance().raw_instance();
            let raw = hal.raw_device().clone();
            let layout =
                [vk::SubresourceLayout { offset: u64::from(plane.offset), size: 0, row_pitch: u64::from(plane.pitch), array_pitch: 0, depth_pitch: 0 }];
            let mut modifier = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default().drm_format_modifier(object.modifier).plane_layouts(&layout);
            let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(vk_format)
                .extent(vk::Extent3D { width, height, depth: 1 })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
                .usage(vk::ImageUsageFlags::TRANSFER_SRC)
                .sharing_mode(vk::SharingMode::EXCLUSIVE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .push_next(&mut external)
                .push_next(&mut modifier);
            let image = raw.create_image(&info, None).map_err(|e| format!("vkCreateImage ({vk_format:?}, modifier {:#x}): {e}", object.modifier))?;
            let fail = |e: String| {
                raw.destroy_image(image, None);
                e
            };
            let mut dedicated_req = vk::MemoryDedicatedRequirements::default();
            let mut req = vk::MemoryRequirements2::default().push_next(&mut dedicated_req);
            raw.get_image_memory_requirements2(&vk::ImageMemoryRequirementsInfo2::default().image(image), &mut req);
            let req = req.memory_requirements;
            let mut fd_props = vk::MemoryFdPropertiesKHR::default();
            khr::external_memory_fd::Device::new(vk, &raw)
                .get_memory_fd_properties(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT, fd.as_raw_fd(), &mut fd_props)
                .map_err(|e| fail(format!("vkGetMemoryFdPropertiesKHR: {e}")))?;
            let bits = req.memory_type_bits & fd_props.memory_type_bits;
            if bits == 0 {
                return Err(fail("no memory type takes the imported picture".into()));
            }
            let mut import = vk::ImportMemoryFdInfoKHR::default().handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT).fd(fd.as_raw_fd());
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let alloc = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(bits.trailing_zeros())
                .push_next(&mut import)
                .push_next(&mut dedicated);
            let memory = raw.allocate_memory(&alloc, None).map_err(|e| fail(format!("vkAllocateMemory (DMABUF import): {e}")))?;
            // the import succeeded: Vulkan owns the descriptor now
            let _ = fd.into_raw_fd();
            let owned = Imported { device: raw.clone(), image, memory };
            raw.bind_image_memory(image, memory, 0).map_err(|e| format!("vkBindImageMemory: {e}"))?;
            let desc = wgpu::hal::TextureDescriptor {
                label: Some("VA-API surface plane"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUses::COPY_SRC,
                memory_flags: wgpu::hal::MemoryFlags::empty(),
                view_formats: Vec::new(),
            };
            let texture = hal.texture_from_raw(image, &desc, Some(Box::new(move || drop(owned))), wgpu::hal::vulkan::TextureMemory::External);
            drop(hal);
            let texture = self.device.create_texture_from_hal::<Vulkan>(
                texture,
                &wgpu::TextureDescriptor {
                    label: Some("VA-API surface plane"),
                    size: desc.size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                },
                wgpu::TextureUses::COPY_SRC,
            );
            Ok((texture, image))
        }
    }

    /// The queue family transfer of the imported planes: from VA-API to this queue in
    /// `TRANSFER_SRC_OPTIMAL` (`acquire`), and back after the copy.
    fn ownership(&self, sources: &[(wgpu::Texture, vk::Image)], acquire: bool) -> Result<wgpu::CommandBuffer> {
        // SAFETY: the HAL guard supplies the live device; only its queue family is read.
        let family = unsafe { self.device.as_hal::<Vulkan>() }.ok_or("the monitor's device is not Vulkan")?.queue_family_index();
        let range =
            vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 };
        let barriers: Vec<_> = sources
            .iter()
            .map(|(_, image)| {
                let b = vk::ImageMemoryBarrier::default().image(*image).subresource_range(range);
                if acquire {
                    // the decoder's layout is GENERAL (the DMABUF convention); the contents are kept
                    b.old_layout(vk::ImageLayout::GENERAL)
                        .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                        .src_queue_family_index(self.foreign)
                        .dst_queue_family_index(family)
                        .src_access_mask(vk::AccessFlags::empty())
                        .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                } else {
                    b.old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                        .new_layout(vk::ImageLayout::GENERAL)
                        .src_queue_family_index(family)
                        .dst_queue_family_index(self.foreign)
                        .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                        .dst_access_mask(vk::AccessFlags::empty())
                }
            })
            .collect();
        let (src_stage, dst_stage) = if acquire {
            (vk::PipelineStageFlags::TOP_OF_PIPE, vk::PipelineStageFlags::TRANSFER)
        } else {
            (vk::PipelineStageFlags::TRANSFER, vk::PipelineStageFlags::BOTTOM_OF_PIPE)
        };
        let mut commands = self.device.create_command_encoder(&Default::default());
        // SAFETY: a raw barrier on images that the copy in the same submission keeps alive (wgpu
        // retains the textures that wrap them until the submission completes).
        unsafe {
            commands.as_hal_mut::<Vulkan, _, _>(|encoder| {
                let encoder = encoder.ok_or("VA-API command encoder is not Vulkan")?;
                let hal = self.device.as_hal::<Vulkan>().ok_or("the monitor's device is not Vulkan")?;
                hal.raw_device().cmd_pipeline_barrier(encoder.raw_handle(), src_stage, dst_stage, vk::DependencyFlags::empty(), &[], &[], &barriers);
                Ok::<_, String>(())
            })?;
        }
        Ok(commands.finish())
    }
}

/// A VA-API picture copied into the monitor's textures.
#[derive(Debug)]
struct Resident {
    textures: filmcraft_gpu::Nv12Textures,
    y: wgpu::Texture,
    uv: wgpu::Texture,
    queue: wgpu::Queue,
    geometry: Geometry,
    cpu: OnceLock<Result<VideoFrame>>,
}

impl Nv12Surface for Resident {
    fn textures(&self) -> &dyn std::any::Any {
        &self.textures
    }

    fn bits(&self) -> u32 {
        self.geometry.bits
    }

    fn download(&self) -> Result<[Arc<Vec<u8>>; 3]> {
        match self.cpu_frame_once()?.data {
            PixelData::Yuv8 { planes, .. } => Ok(planes),
            _ => Err("a 10-bit picture has no 8-bit planes (read it at its own depth)".into()),
        }
    }

    fn cpu_frame(&self, like: &VideoFrame) -> Result<VideoFrame> {
        Ok(VideoFrame { data: self.cpu_frame_once()?.data, ..like.clone() })
    }
}

impl Resident {
    fn cpu_frame_once(&self) -> Result<VideoFrame> {
        self.cpu.get_or_init(|| self.readback()).clone()
    }

    /// The planes copied back to memory (CPU consumers: effects and colour the GPU does not run).
    fn readback(&self) -> Result<VideoFrame> {
        let device = &self.textures.device;
        let bytes = if self.geometry.bits > 8 { 2 } else { 1 };
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let pitch = (self.y.width() * bytes).div_ceil(alignment) * alignment;
        let luma = u64::from(pitch) * u64::from(self.y.height());
        let size = luma + u64::from(pitch) * u64::from(self.uv.height());
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("VA-API CPU picture"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut commands = device.create_command_encoder(&Default::default());
        for (plane, offset) in [(&self.y, 0), (&self.uv, luma)] {
            commands.copy_texture_to_buffer(
                plane.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging,
                    layout: wgpu::TexelCopyBufferLayout { offset, bytes_per_row: Some(pitch), rows_per_image: None },
                },
                plane.size(),
            );
        }
        self.queue.submit([commands.finish()]);
        let slice = staging.slice(..);
        let (send, receive) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = send.send(result);
        });
        settle(device, &self.queue)?;
        receive.recv().map_err(message)?.map_err(message)?;
        let data = slice.get_mapped_range().map_err(message)?;
        let (luma, chroma) = data.split_at(luma as usize);
        // the textures hold the picture already cut to the crop
        let geometry = Geometry { crop: (0, 0, self.y.width(), self.y.height()), ..self.geometry };
        to_frame(&Biplanar { luma, chroma, stride: pitch as usize, chroma_stride: pitch as usize, rows: self.y.height() as usize }, &geometry)
    }
}
