//! Hyprcut fork: open the window's Vulkan device so VA-API pictures can stay on the GPU
//! (`filmcraft_platform::vaapi::hyprcut_dmabuf`). On an Intel or AMD laptop the readback of every
//! decoded 4K picture costs more than the decode itself; with this the picture is copied on the GPU
//! and drawn from there. Off with `HYPRCUT_SKIN=off` (stock), `HYPRCUT_VAAPI_GPU=0` or
//! `FILMCRAFT_CPU_COMPOSITE`; the NVDEC path (`FILMCRAFT_NVDEC_VULKAN=1`) goes first.

use eframe::egui_wgpu::{WgpuSetup, wgpu};

/// PCI vendors with VA-API drivers worth sharing a device with: Intel and AMD.
const VENDORS: [u32; 2] = [0x8086, 0x1002];

/// Ask for the import extensions on the adapter eframe would pick, when it is an Intel or AMD
/// Vulkan GPU; otherwise leave the setup alone.
pub fn enable(options: &mut eframe::NativeOptions) {
    if !filmcraft_ui_egui::hyprcut::enabled() || std::env::var_os("FILMCRAFT_CPU_COMPOSITE").is_some() {
        return;
    }
    let setup = &options.wgpu_options.wgpu_setup;
    // an existing device (the NVDEC path) stays
    let WgpuSetup::CreateNew(create) = setup else { return };
    if !create.instance_descriptor.backends.contains(wgpu::Backends::VULKAN) {
        return;
    }
    let instance = pollster::block_on(setup.new_instance());
    let adapter = match &create.native_adapter_selector {
        Some(select) => select(&pollster::block_on(instance.enumerate_adapters(create.instance_descriptor.backends)), None).ok(),
        None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: create.power_preference,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .ok(),
    };
    let Some(adapter) = adapter else { return };
    let info = adapter.get_info();
    if info.backend != wgpu::Backend::Vulkan || !VENDORS.contains(&info.vendor) {
        return;
    }
    let desc = (create.device_descriptor)(&adapter);
    match filmcraft_platform::vaapi::hyprcut_dmabuf::open_device(&adapter, &desc) {
        Ok(Some((device, queue))) => {
            options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }.into();
        }
        Ok(None) => {}
        Err(err) => log::warn!("VA-API Vulkan device unavailable, using the normal one: {err}"),
    }
}

/// Turn on resident pictures for VA-API on the window's device (see `hyprcut_dmabuf::install`).
pub fn install(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
    if !filmcraft_ui_egui::hyprcut::enabled() || std::env::var_os("FILMCRAFT_CPU_COMPOSITE").is_some() {
        return None;
    }
    filmcraft_platform::vaapi::hyprcut_dmabuf::install(device, queue)
}
