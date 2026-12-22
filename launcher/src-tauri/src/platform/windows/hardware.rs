use crate::hardware::{
    AdditionalAdapter, Hardware, apply_tier, architecture,
};
#[cfg(test)]
#[path = "../linux/hardware.rs"]
mod linux_tests;

use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Adapter {
    pub(super) luid: windows::Win32::Foundation::LUID,
    pub gpu: String,
    pub vendor: u32,
    pub device_id: u32,
    pub vram: usize,
    pub umd: Option<u64>,
    pub probe: AdapterProbe,
}

#[derive(Clone, Default)]
pub(super) struct AdapterProbe {
    pub integrated: Option<bool>,
    pub ray_tracing_tier: Option<u32>,
    pub enhanced_barriers: Option<bool>,
    pub cpu_visible_vidmem: Option<u64>,
    pub nv_generation: Option<String>,
    pub nv_arch: Option<String>,
    pub nv_shader_cores: Option<u32>,
    pub nv_rebar: Option<bool>,
    pub ags_generation: Option<String>,
    pub ags_shader_cores: Option<u32>,
    pub ags_rt_cores: Option<u32>,
    pub ags_driver: Option<String>,
    pub intel_rebar: Option<bool>,
}

// Keep setup, launch and diagnostics in the same DXGI preference order.
fn query_adapters() -> Vec<Adapter> {
    use windows::{
        Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory6,
        },
        core::Interface,
    };

    // SAFETY: DXGI owns the adapter handles and fills the descriptor and UMD version.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return Vec::new();
        };
        let preferred = factory.cast::<IDXGIFactory6>().ok();
        let mut seen = Vec::new();
        for index in 0.. {
            let device = match &preferred {
                Some(f) => f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                    index,
                    DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                ),
                None => factory.EnumAdapters1(index),
            };
            let Ok(device) = device else { break };
            let Ok(desc) = device.GetDesc1() else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                || (desc.DedicatedVideoMemory == 0
                    && !matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086))
            {
                continue;
            }
            let gpu = String::from_utf16_lossy(&desc.Description)
                .trim_end_matches('\0')
                .to_owned();
            // Never borrow another card's version when this query fails.
            let umd = device
                .CheckInterfaceSupport(&IDXGIDevice::IID)
                .ok()
                .filter(|v| *v > 0)
                .map(|v| v as u64);
            let mut probe = probe_d3d12(&device, desc.VendorId, desc.DeviceId);
            if desc.VendorId == 0x10de {
                let nv = nvapi_info(desc.DeviceId);
                probe.nv_generation = nv.generation;
                probe.nv_arch = nv.arch;
                probe.nv_shader_cores = nv.shader_cores;
            } else if desc.VendorId == 0x1002 {
                let ags = ags_info(desc.DeviceId);
                probe.ags_generation = ags.generation;
                probe.ags_shader_cores = ags.shader_cores;
                probe.ags_rt_cores = ags.rt_cores;
                probe.ags_driver = ags.driver;
            } else if desc.VendorId == 0x8086
                && crate::hardware::is_intel_arc(Some(desc.DeviceId), &gpu)
            {
                probe.intel_rebar = igcl_rebar_status(desc.DeviceId, desc.AdapterLuid);
            }
            seen.push(Adapter {
                luid: desc.AdapterLuid,
                gpu,
                vendor: desc.VendorId,
                device_id: desc.DeviceId,
                vram: desc.DedicatedVideoMemory,
                umd,
                probe,
            });
        }
        // Older DXGI exposes display order only. Match the runtime fallback,
        // which prefers the adapter with the most dedicated memory there.
        if preferred.is_none() {
            seen.sort_by_key(|card| std::cmp::Reverse(card.vram));
        }
        seen
    }
}

/// Probing each adapter with D3D12, NVAPI, AGS and IGCL is the slowest part of
/// hardware detection. Cache the result briefly so startup, setup checks and
/// Play do not probe every adapter again, while a driver install or GPU
/// hot-plug becomes visible without a restart. Leave an empty result uncached
/// so a transient failure can be retried.
pub(super) fn adapter_key(card: &Adapter) -> String {
    format!(
        "{:04x}:{:04x}:{}",
        card.vendor,
        card.device_id,
        card.gpu.trim_end_matches('\0')
    )
}

/// Automatic selection puts a discrete GPU before an integrated or unknown one
/// while keeping DXGI order within each class. A valid explicit selection goes first.
fn order_adapters(mut adapters: Vec<Adapter>, preferred: Option<&str>) -> Vec<Adapter> {
    if let Some(preferred) = preferred {
        if let Some(index) = adapters.iter().position(|card| adapter_key(card) == preferred) {
            let selected = adapters.remove(index);
            adapters.insert(0, selected);
            return adapters;
        }
    }
    adapters.sort_by_key(|card| match card.probe.integrated {
        Some(false) => 0u8,
        None => 1,
        Some(true) => 2,
    });
    adapters
}

pub(super) fn adapters_for(preferred: Option<&str>) -> Vec<Adapter> {
    order_adapters(adapters(), preferred)
}

pub(super) fn adapters() -> Vec<Adapter> {
    const TTL: Duration = Duration::from_secs(30);
    static CACHE: Mutex<Option<(Instant, Vec<Adapter>)>> = Mutex::new(None);
    if let Some((at, cached)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && at.elapsed() < TTL
    {
        return cached.clone();
    }
    let fresh = query_adapters();
    if fresh.is_empty() {
        return fresh;
    }
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), fresh.clone()));
    fresh
}

fn probe_d3d12(
    adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1,
    vendor: u32,
    device_id: u32,
) -> AdapterProbe {
    use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_12_0, D3D_FEATURE_LEVEL_11_0};
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_FEATURE_ARCHITECTURE1, D3D12_FEATURE_DATA_ARCHITECTURE1,
        D3D12_FEATURE_DATA_D3D12_OPTIONS12, D3D12_FEATURE_DATA_D3D12_OPTIONS5,
        D3D12_FEATURE_D3D12_OPTIONS12, D3D12_FEATURE_D3D12_OPTIONS5, D3D12CreateDevice,
        ID3D12Device,
    };
    let mut probe = AdapterProbe::default();
    // SAFETY: D3D12 writes a valid device pointer on success. Feature queries use
    // sized, initialized structures matching the requested feature id.
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        if D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_0, &mut device).is_err() {
            device = None;
            if D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, &mut device).is_err() {
                device = None;
            }
        }
        let nv = device
            .as_ref()
            .and_then(|dev| nvapi_graphics_probe(dev, vendor, device_id))
            .unwrap_or_default();
        probe.cpu_visible_vidmem = nv.cpu_visible_vidmem;
        probe.nv_rebar = nv.rebar;
        let Some(dev) = device.as_ref() else {
            return probe;
        };
        let mut arch = D3D12_FEATURE_DATA_ARCHITECTURE1::default();
        if dev
            .CheckFeatureSupport(
                D3D12_FEATURE_ARCHITECTURE1,
                (&raw mut arch).cast(),
                std::mem::size_of::<D3D12_FEATURE_DATA_ARCHITECTURE1>() as u32,
            )
            .is_ok()
        {
            probe.integrated = Some(arch.UMA.as_bool());
        }
        let mut options5 = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
        if dev
            .CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS5,
                &mut options5 as *mut _ as *mut c_void,
                std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>() as u32,
            )
            .is_ok()
        {
            probe.ray_tracing_tier = Some(options5.RaytracingTier.0 as u32);
        }
        let mut options12 = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        if dev
            .CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS12,
                &mut options12 as *mut _ as *mut c_void,
                std::mem::size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>() as u32,
            )
            .is_ok()
        {
            probe.enhanced_barriers = Some(options12.EnhancedBarriersSupported.as_bool());
        }
    }
    probe
}

#[derive(Default)]
struct NvGraphicsProbe {
    cpu_visible_vidmem: Option<u64>,
    rebar: Option<bool>,
}

fn nvapi_graphics_probe(
    device: &windows::Win32::Graphics::Direct3D12::ID3D12Device,
    vendor: u32,
    _device_id: u32,
) -> Option<NvGraphicsProbe> {
    if vendor != 0x10de {
        return None;
    }
    unsafe {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, Interface, w};
        let module = LoadLibraryW(w!("nvapi64.dll")).ok()?;
        let query_proc = GetProcAddress(module, PCSTR(b"nvapi_QueryInterface\0".as_ptr()))?;
        let query_interface: unsafe extern "system" fn(u32) -> *mut c_void =
            std::mem::transmute(query_proc);
        let init_ptr = query_interface(0x0150_e828);
        if init_ptr.is_null() {
            return None;
        }
        let init: unsafe extern "system" fn() -> i32 = std::mem::transmute(init_ptr);
        if init() != 0 {
            return None;
        }
        let qcv_ptr = query_interface(0x2632_2bc3);
        if qcv_ptr.is_null() {
            return None;
        }
        let query_cpu_visible: unsafe extern "system" fn(*mut c_void, *mut u64, *mut u64) -> i32 =
            std::mem::transmute(qcv_ptr);
        let mut total = 0u64;
        let mut free = 0u64;
        let status = query_cpu_visible(Interface::as_raw(device) as *mut c_void, &mut total, &mut free);
        if status != 0 {
            return None;
        }
        // A default BAR window is 256 MiB. A larger CPU-visible window means
        // Resizable BAR is enabled for this GPU.
        Some(NvGraphicsProbe {
            cpu_visible_vidmem: Some(total),
            rebar: Some(total > 320 * 1024 * 1024),
        })
    }
}

#[derive(Default)]
struct NvInfo {
    generation: Option<String>,
    arch: Option<String>,
    shader_cores: Option<u32>,
}

fn generation_arch(generation: Option<&str>) -> Option<&'static str> {
    match generation? {
        "Blackwell" => Some("blackwell"),
        "Ada Lovelace" => Some("ada"),
        "Ampere" => Some("ampere"),
        "Turing" => Some("turing"),
        "RDNA 4" => Some("rdna4"),
        "RDNA 3" => Some("rdna3"),
        "RDNA 2" => Some("rdna2"),
        _ => None,
    }
}

#[repr(C)]
struct NvArchInfo {
    version: u32,
    architecture: u32,
    implementation: u32,
    revision: u32,
}

fn nvapi_info(device_id: u32) -> NvInfo {
    unsafe {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, w};
        let Ok(module) = LoadLibraryW(w!("nvapi64.dll")) else {
            return NvInfo::default();
        };
        let Some(query_proc) = GetProcAddress(module, PCSTR(b"nvapi_QueryInterface\0".as_ptr())) else {
            return NvInfo::default();
        };
        let query_interface: unsafe extern "system" fn(u32) -> *mut c_void =
            std::mem::transmute(query_proc);
        let init_ptr = query_interface(0x0150_e828);
        if init_ptr.is_null() {
            return NvInfo::default();
        }
        let init: unsafe extern "system" fn() -> i32 = std::mem::transmute(init_ptr);
        if init() != 0 {
            return NvInfo::default();
        }
        let enum_ptr = query_interface(0xe5ac_921f);
        let pci_ptr = query_interface(0x2ddf_b66e);
        if enum_ptr.is_null() || pci_ptr.is_null() {
            return NvInfo::default();
        }
        let enum_gpus: unsafe extern "system" fn(*mut *mut c_void, *mut u32) -> i32 =
            std::mem::transmute(enum_ptr);
        let get_pci: unsafe extern "system" fn(*mut c_void, *mut u32, *mut u32, *mut u32, *mut u32) -> i32 =
            std::mem::transmute(pci_ptr);
        let mut handles = [std::ptr::null_mut::<c_void>(); 64];
        let mut count = 0u32;
        if enum_gpus(handles.as_mut_ptr(), &mut count) != 0 || count == 0 {
            return NvInfo::default();
        }
        let handle = (0..(count as usize).min(handles.len()))
            .map(|index| handles[index])
            .find(|handle| {
                let mut dev = 0u32;
                let mut sub = 0u32;
                let mut sub_vendor = 0u32;
                let mut rev = 0u32;
                get_pci(*handle, &mut dev, &mut sub, &mut sub_vendor, &mut rev) == 0
                    && dev == device_id
            })
            .unwrap_or(handles[0]);
        let mut info = NvInfo::default();
        let arch_ptr = query_interface(0xd826_5d24);
        if arch_ptr.is_null() {
            return info;
        }
        let get_arch: unsafe extern "system" fn(*mut c_void, *mut NvArchInfo) -> i32 =
            std::mem::transmute(arch_ptr);
        let mut arch = NvArchInfo {
            version: 0x0002_0010,
            architecture: 0,
            implementation: 0,
            revision: 0,
        };
        if get_arch(handle, &mut arch) != 0 {
            arch.version = 0x0001_0010;
            if get_arch(handle, &mut arch) != 0 {
                arch.architecture = 0;
            }
        }
        let arch_id = arch.architecture;
        let (name, family): (Option<&str>, Option<&str>) = if arch_id >= 0x1b0 {
            (Some("Blackwell"), Some("blackwell"))
        } else if arch_id >= 0x190 {
            (Some("Ada Lovelace"), Some("ada"))
        } else if arch_id >= 0x170 {
            (Some("Ampere"), Some("ampere"))
        } else if arch_id >= 0x160 {
            (Some("Turing"), Some("turing"))
        } else {
            (None, None)
        };
        info.arch = family.map(str::to_owned);
        info.generation = name.map(str::to_owned);
        let sm_ptr = query_interface(0x0be1_7923);
        if !sm_ptr.is_null() {
            let get_sm: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
                std::mem::transmute(sm_ptr);
            let mut sm = 0u32;
            if get_sm(handle, &mut sm) == 0 && sm > 0 {
                info.shader_cores = Some(sm);
            }
        }
        info
    }
}

#[derive(Default)]
struct AgsInfo {
    generation: Option<String>,
    shader_cores: Option<u32>,
    rt_cores: Option<u32>,
    driver: Option<String>,
}

#[repr(C)]
struct AgsGpuInfo {
    driver_version: *const std::ffi::c_char,
    radeon_software_version: *const std::ffi::c_char,
    num_devices: i32,
    devices: *const AgsDeviceInfo,
}

#[repr(C)]
struct AgsDeviceInfo {
    adapter_string: *const std::ffi::c_char,
    asic_family: i32,
    flags: u32,
    vendor_id: i32,
    device_id: i32,
    revision_id: i32,
    num_cus: i32,
    num_wgps: i32,
}

fn ags_info(device_id: u32) -> AgsInfo {
    unsafe {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, w};
        let Ok(module) = LoadLibraryW(w!("amd_ags_x64.dll")) else {
            return AgsInfo::default();
        };
        let Some(version_proc) = GetProcAddress(module, PCSTR(b"agsGetVersionNumber\0".as_ptr())) else {
            return AgsInfo::default();
        };
        let init_proc = GetProcAddress(module, PCSTR(b"agsInitialize\0".as_ptr()));
        let Some(init_proc) = init_proc else { return AgsInfo::default() };
        let get_version: unsafe extern "system" fn() -> i32 = std::mem::transmute(version_proc);
        let init: unsafe extern "system" fn(i32, *const c_void, *mut *mut c_void, *mut AgsGpuInfo) -> i32 =
            std::mem::transmute(init_proc);
        let version = get_version();
        let mut context: *mut c_void = std::ptr::null_mut();
        let mut info = AgsGpuInfo {
            driver_version: std::ptr::null(),
            radeon_software_version: std::ptr::null(),
            num_devices: 0,
            devices: std::ptr::null(),
        };
        if init(version, std::ptr::null(), &mut context, &mut info) != 0
            || info.num_devices <= 0
            || info.devices.is_null()
        {
            return AgsInfo::default();
        }
        let device = &*info.devices;
        let mut result = AgsInfo::default();
        if device.vendor_id == 0x1002
            && (device.device_id == device_id as i32 || device_id == 0)
        {
            result.generation = match device.asic_family {
                10 => Some("RDNA 4".into()),
                9 => Some("RDNA 3".into()),
                8 => Some("RDNA 2".into()),
                7 => Some("RDNA".into()),
                _ => None,
            };
            if device.num_cus > 0 {
                result.shader_cores = Some((device.num_cus as u32).saturating_mul(64));
                result.rt_cores = Some(device.num_cus as u32);
            }
            if !info.radeon_software_version.is_null() {
                let text = std::ffi::CStr::from_ptr(info.radeon_software_version)
                    .to_string_lossy()
                    .trim()
                    .to_owned();
                if !text.is_empty() {
                    result.driver = Some(text);
                }
            }
        }
        let deinit = GetProcAddress(module, PCSTR(b"agsDeInitialize\0".as_ptr()));
        if let Some(deinit) = deinit {
            let deinit: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(deinit);
            if !context.is_null() {
                deinit(context);
            }
        }
        result
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CtlApplicationId {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct CtlInitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported_version: u32,
    application_uid: CtlApplicationId,
}

#[repr(C)]
struct CtlFirmwareVersion {
    major_version: u64,
    minor_version: u64,
    build_number: u64,
}

#[repr(C)]
struct CtlDeviceAdapterProperties {
    size: u32,
    version: u8,
    p_device_id: *mut c_void,
    device_id_size: u32,
    device_type: u32,
    supported_subfunction_flags: u32,
    driver_version: u64,
    firmware_version: CtlFirmwareVersion,
    pci_vendor_id: u32,
    pci_device_id: u32,
    rev_id: u32,
    num_eus_per_sub_slice: u32,
    num_sub_slices_per_slice: u32,
    num_slices: u32,
    name: [u8; 100],
    graphics_adapter_properties: u32,
    frequency: u32,
    pci_subsys_id: u16,
    pci_subsys_vendor_id: u16,
    adapter_bdf: [u8; 3],
    num_xe_cores: u32,
    reserved: [u8; 108],
}

#[repr(C)]
struct CtlPciAddress {
    size: u32,
    version: u8,
    domain: u32,
    bus: u32,
    device: u32,
    function: u32,
}

#[repr(C)]
struct CtlPciSpeed {
    size: u32,
    version: u8,
    generation: i32,
    width: i32,
    max_bandwidth: i64,
}

#[repr(C)]
struct CtlPciProperties {
    size: u32,
    version: u8,
    address: CtlPciAddress,
    max_speed: CtlPciSpeed,
    resizable_bar_supported: u8,
    resizable_bar_enabled: u8,
}

// IGCL ships ControlLib.dll with the Intel graphics driver. Load it dynamically
// so the launcher still starts without an Intel driver and reads the exact
// per-adapter Resizable BAR state instead of guessing from the registry.
fn igcl_rebar_status(device_id: u32, luid: windows::Win32::Foundation::LUID) -> Option<bool> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    unsafe {
        let module = LoadLibraryW(w!("ControlLib.dll")).ok()?;
        let proc = |name: &[u8]| GetProcAddress(module, PCSTR(name.as_ptr()));
        let init_proc = proc(b"ctlInit\0")?;
        let enum_proc = proc(b"ctlEnumerateDevices\0")?;
        let props_proc = proc(b"ctlGetDeviceProperties\0")?;
        let pci_proc = proc(b"ctlPciGetProperties\0")?;
        let init: unsafe extern "system" fn(*mut CtlInitArgs, *mut *mut c_void) -> i32 =
            std::mem::transmute(init_proc);
        let enumerate: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(enum_proc);
        let get_props: unsafe extern "system" fn(*mut c_void, *mut CtlDeviceAdapterProperties) -> i32 =
            std::mem::transmute(props_proc);
        let get_pci: unsafe extern "system" fn(*mut c_void, *mut CtlPciProperties) -> i32 =
            std::mem::transmute(pci_proc);
        let mut args = CtlInitArgs {
            size: std::mem::size_of::<CtlInitArgs>() as u32,
            version: 0,
            app_version: (1 << 16) | 1,
            flags: 0,
            supported_version: 0,
            application_uid: CtlApplicationId { data1: 0, data2: 0, data3: 0, data4: [0; 8] },
        };
        let mut api: *mut c_void = std::ptr::null_mut();
        if init(&mut args, &mut api) != 0 || api.is_null() {
            return None;
        }
        let close = proc(b"ctlClose\0").map(|p| {
            let f: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(p);
            f
        });
        let mut count = 0u32;
        let mut result = None;
        if enumerate(api, &mut count, std::ptr::null_mut()) == 0 && count > 0 && count <= 64 {
            let mut devices = vec![std::ptr::null_mut::<c_void>(); count as usize];
            if enumerate(api, &mut count, devices.as_mut_ptr()) == 0 {
                'probe: for bind_luid in [true, false] {
                    for &device in devices.iter().take(count as usize) {
                        let mut props: CtlDeviceAdapterProperties = std::mem::zeroed();
                        props.size = std::mem::size_of::<CtlDeviceAdapterProperties>() as u32;
                        props.version = 2;
                        if bind_luid {
                            props.p_device_id = &luid as *const _ as *mut c_void;
                            props.device_id_size =
                                std::mem::size_of::<windows::Win32::Foundation::LUID>() as u32;
                        }
                        if get_props(device, &mut props) != 0
                            || props.pci_vendor_id != 0x8086
                            || (device_id != 0 && props.pci_device_id != device_id)
                        {
                            continue;
                        }
                        let mut pci: CtlPciProperties = std::mem::zeroed();
                        pci.size = std::mem::size_of::<CtlPciProperties>() as u32;
                        pci.version = 0;
                        if get_pci(device, &mut pci) == 0 {
                            result = Some(pci.resizable_bar_enabled != 0);
                            break 'probe;
                        }
                    }
                }
            }
        }
        if let Some(close) = close {
            close(api);
        }
        result
    }
}

/// Windows processor topology from `GetLogicalProcessorInformationEx`.
#[derive(Default)]
#[derive(Clone)]
struct ProcessorTopology {
    physical: Option<usize>,
    p_cores: Option<usize>,
    e_cores: Option<usize>,
    p_mask: Option<String>,
    e_mask: Option<String>,
    hybrid: Option<bool>,
    dual_ccd: Option<bool>,
    l3_sizes_differ: bool,
    x3d_cache_layout: bool,
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn logical_processor_entries(relation: windows::Win32::System::SystemInformation::LOGICAL_PROCESSOR_RELATIONSHIP) -> Option<Vec<Vec<u8>>> {
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
    };
    let mut length = 0u32;
    // SAFETY: the first call only asks for the required buffer size.
    unsafe {
        let _ = GetLogicalProcessorInformationEx(relation, None, &mut length);
    }
    if length < 8 {
        return None;
    }
    let mut buffer = vec![0u8; length as usize];
    // SAFETY: the buffer has the size requested and the API fills it.
    unsafe {
        if GetLogicalProcessorInformationEx(
            relation,
            Some(buffer.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
            &mut length,
        )
        .is_err()
        {
            return None;
        }
    }
    let mut entries = Vec::new();
    let mut offset = 0usize;
    let end = (length as usize).min(buffer.len());
    while offset + 8 <= end {
        let size = read_u32(&buffer, offset + 4)? as usize;
        if size < 8 || offset + size > end {
            break;
        }
        entries.push(buffer[offset..offset + size].to_vec());
        offset += size;
    }
    (!entries.is_empty()).then_some(entries)
}

fn query_processor_topology() -> ProcessorTopology {
    use windows::Win32::System::SystemInformation::{RelationCache, RelationProcessorCore};
    let mut topology = ProcessorTopology::default();

    // RelationProcessorCore: relationship and size, flags, efficiency class
    // at byte 9, group count at 30, group mask at 32 and group number at 40.
    if let Some(entries) = logical_processor_entries(RelationProcessorCore) {
        let mut cores: Vec<(u8, u64, u16)> = Vec::new();
        for entry in &entries {
            if entry.len() < 48 {
                continue;
            }
            let (group_count, group) = (read_u16(entry, 30), read_u16(entry, 40));
            if group_count != Some(1) {
                continue;
            }
            let Some(group) = group else { continue };
            let mask = if group == 0 { read_u64(entry, 32).unwrap_or(0) } else { 0 };
            cores.push((entry[9], mask, group));
        }
        if !cores.is_empty() {
            topology.physical = Some(cores.len());
            let fastest = cores.iter().map(|core| core.0).max();
            if let Some(fastest) = fastest {
                let single_group = cores.iter().all(|core| core.2 == 0);
                let p_mask = cores
                    .iter()
                    .filter(|core| core.0 == fastest)
                    .fold(0u64, |all, core| all | core.1);
                let e_mask = cores
                    .iter()
                    .filter(|core| core.0 != fastest)
                    .fold(0u64, |all, core| all | core.1);
                let p_cores = cores.iter().filter(|core| core.0 == fastest).count();
                let e_cores = cores.len() - p_cores;
                topology.p_cores = Some(p_cores);
                topology.e_cores = Some(e_cores);
                if single_group {
                    topology.p_mask = (p_mask != 0).then(|| format!("0x{p_mask:x}"));
                    topology.e_mask = (e_mask != 0).then(|| format!("0x{e_mask:x}"));
                }
                topology.hybrid = Some(e_cores > 0);
            }
        }
    }

    // RelationCache: level at 8, size at 12, group mask at 40, group at 48.
    if let Some(entries) = logical_processor_entries(RelationCache) {
        let mut domains: Vec<(u32, u64)> = Vec::new();
        for entry in &entries {
            if entry.len() < 56 || entry[8] != 3 || read_u16(entry, 48) != Some(0) {
                continue;
            }
            let (Some(size), Some(mask)) = (read_u32(entry, 12), read_u64(entry, 40)) else {
                continue;
            };
            if !domains.iter().any(|(_, known)| *known == mask) {
                domains.push((size, mask));
            }
        }
        if domains.len() > 1 {
            topology.dual_ccd = Some(true);
            let min = domains.iter().map(|(size, _)| *size).min().unwrap_or(0);
            let max = domains.iter().map(|(size, _)| *size).max().unwrap_or(0);
            topology.l3_sizes_differ = min != max;
            topology.x3d_cache_layout = topology.l3_sizes_differ && domains.len() >= 2;
        } else if !domains.is_empty() {
            topology.dual_ccd = Some(false);
        }
    }
    topology
}

fn processor_topology() -> ProcessorTopology {
    static CACHE: OnceLock<ProcessorTopology> = OnceLock::new();
    CACHE.get_or_init(query_processor_topology).clone()
}

fn volume_device_path(path: &Path) -> Option<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{GetVolumeNameForVolumeMountPointW, GetVolumePathNameW};
    use windows::core::PCWSTR;
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let path_wide: Vec<u16> = resolved.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut root = vec![0u16; 1024];
    unsafe {
        GetVolumePathNameW(PCWSTR(path_wide.as_ptr()), &mut root).ok()?;
    }
    let mut volume = vec![0u16; 1024];
    unsafe {
        GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut volume).ok()?;
    }
    let mut end = volume.iter().position(|&ch| ch == 0)?;
    if end > 0 && volume[end - 1] == b'\\' as u16 {
        end -= 1;
    }
    volume.truncate(end);
    volume.push(0);
    Some(volume)
}

fn storage_type(path: &Path) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        BusTypeAta, BusTypeNvme, BusTypeSata, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
        STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
        StorageDeviceSeekPenaltyProperty,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::PCWSTR;
    let volume = volume_device_path(path)?;
    unsafe {
        let handle = CreateFileW(
            PCWSTR(volume.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        let query = |property: windows::Win32::System::Ioctl::STORAGE_PROPERTY_ID,
                     out: &mut [u8]|
         -> bool {
            let input = STORAGE_PROPERTY_QUERY {
                PropertyId: property,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut returned = 0u32;
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&input as *const _ as *const c_void),
                std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(out.as_mut_ptr() as *mut c_void),
                out.len() as u32,
                Some(&mut returned),
                None,
            )
            .is_ok()
        };
        let mut descriptor = vec![0u8; 1024];
        let bus = if query(StorageDeviceProperty, &mut descriptor) {
            let desc = &*(descriptor.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
            Some(desc.BusType)
        } else {
            None
        };
        let mut seek_buffer = vec![0u8; std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>().max(16)];
        let seek = if query(StorageDeviceSeekPenaltyProperty, &mut seek_buffer) {
            let desc = &*(seek_buffer.as_ptr() as *const DEVICE_SEEK_PENALTY_DESCRIPTOR);
            Some(desc.IncursSeekPenalty)
        } else {
            None
        };
        let _ = CloseHandle(handle);
        match bus {
            Some(kind) if kind == BusTypeNvme => Some("nvme-ssd".into()),
            Some(kind) if kind == BusTypeSata || kind == BusTypeAta => {
                if seek == Some(true) { Some("hdd".into()) } else { Some("sata-ssd".into()) }
            }
            Some(_) => match seek {
                Some(true) => Some("hdd".into()),
                Some(false) => Some("ssd".into()),
                None => None,
            },
            None => None,
        }
    }
}

pub fn detect() -> Hardware {
    detect_with_selection(None, None, None)
}

pub fn detect_with_selection(
    game: Option<&Path>,
    cache: Option<&Path>,
    preferred_gpu: Option<&str>,
) -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::System::SystemInformation::OSVERSIONINFOW,
    };
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: ntdll fills the sized version structure.
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    let system_root = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let fallback = Path::new(&system_root);
    let game = game.filter(|p| !p.as_os_str().is_empty()).unwrap_or(fallback);
    let cache = cache.filter(|p| !p.as_os_str().is_empty()).unwrap_or(game);
    let mut hardware = describe(adapters_for(preferred_gpu), os);
    let topology = processor_topology();
    hardware.physical_cores = topology.physical;
    crate::hardware::apply_cpu_facts(&mut hardware);
    if hardware.cpu_vendor.as_deref() == Some("amd") {
        hardware.cpu_dual_ccd = topology.dual_ccd;
        if topology.x3d_cache_layout {
            hardware.cpu_x3d = Some(true);
        }
    }
    if let Some(hybrid) = topology.hybrid {
        hardware.cpu_hybrid = Some(hybrid);
        if hardware.cpu_vendor.as_deref() == Some("intel") && !hybrid {
            hardware.cpu_thread_director = Some(false);
        }
    }
    if hardware.cpu_vendor.as_deref() == Some("intel") {
        hardware.cpu_p_cores = topology.p_cores;
        hardware.cpu_e_cores = topology.e_cores;
        hardware.cpu_p_mask = topology.p_mask;
        hardware.cpu_e_mask = topology.e_mask;
    }
    hardware.game_drive_type = storage_type(game);
    hardware.cache_drive_type = storage_type(cache);
    apply_handheld_facts(&mut hardware);
    apply_tier(&mut hardware);
    hardware
}

fn registry_string(key: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let mut size = 0u32;
    // SAFETY: key and name are NUL-terminated and the first call only sizes the value.
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, None, Some(&mut size))
    };
    status.ok().ok()?;
    let mut data = vec![0u16; (size as usize).div_ceil(2) + 1];
    size = u32::try_from(std::mem::size_of_val(data.as_slice())).ok()?;
    // SAFETY: size is the writable byte capacity of the UTF-16 buffer.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    data.truncate(size as usize / 2);
    Some(String::from_utf16_lossy(&data).trim_end_matches('\0').trim().to_owned())
}

fn registry_dword(key: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: key and name are NUL-terminated and value has room for one DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.ok().ok().map(|()| value)
}

fn bios_string(name: windows::core::PCWSTR) -> Option<String> {
    registry_string(
        windows::core::w!(r"HARDWARE\DESCRIPTION\System\BIOS"),
        name,
    )
}

// AMD AGS does not expose SAM status. Read the driver's Resizable BAR switch
// for the matching PCI device; absent values stay unknown instead of guessed.
fn sam_registry_status(device_id: u32) -> Option<bool> {
    use windows::core::w;
    let needle = format!("ven_1002&dev_{device_id:04x}");
    for index in 0..32 {
        let subkey = format!(
            r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{index:04}"
        );
        let wide: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
        let key = windows::core::PCWSTR(wide.as_ptr());
        let Some(matching) = registry_string(key, w!("MatchingDeviceId")) else {
            continue;
        };
        if !matching.to_ascii_lowercase().contains(&needle) {
            continue;
        }
        for name in [
            w!("EnableResizableBar"),
            w!("EnableResizableBAR"),
            w!("KMD_EnableResizableBar"),
        ] {
            if let Some(value) = registry_dword(key, name) {
                return Some(value != 0);
            }
        }
    }
    None
}

fn apply_handheld_facts(hardware: &mut Hardware) {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: GetSystemPowerStatus fills the plain structure.
    let power = unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut status).ok().map(|()| status)
    };
    if let Some(status) = power {
        if status.BatteryLifePercent != u8::MAX {
            hardware.battery_percent = Some(status.BatteryLifePercent.min(100));
        }
        if status.ACLineStatus != 255 {
            hardware.power_plugged = Some(status.ACLineStatus == 1);
        }
        const NO_BATTERY: u8 = 128;
        if status.BatteryFlag != NO_BATTERY && status.BatteryFlag != 255 {
            hardware.battery_charging = Some(status.BatteryFlag & 8 != 0);
        }
    }
    // SAFETY: GlobalMemoryStatusEx fills the sized memory structure.
    unsafe {
        let mut memory = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut memory).is_ok() {
            hardware.memory_bytes = Some(memory.ullTotalPhys as usize);
            hardware.available_memory_bytes = Some(memory.ullAvailPhys as usize);
        }
    }
    let product = [
        bios_string(windows::core::w!("SystemProductName")),
        bios_string(windows::core::w!("BoardProduct")),
        bios_string(windows::core::w!("SystemManufacturer")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let battery = hardware.battery_percent.is_some() || hardware.battery_charging.is_some();
    let gpu_names = hardware
        .gpu
        .iter()
        .chain(hardware.additional_adapters.iter().map(|adapter| &adapter.gpu))
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(name) = crate::hardware::identify_handheld(&product, Some(&gpu_names), battery) {
        hardware.handheld = true;
        hardware.handheld_name = Some(name);
    }
}

fn describe(adapters: Vec<Adapter>, os: String) -> Hardware {
    let mut cards = adapters.into_iter();
    let primary = cards.next();
    let (driver, driver_version) = primary
        .as_ref()
        .map(driver_versions)
        .unwrap_or_default();
    let additional_adapters = cards
        .map(|card| AdditionalAdapter {
            id: Some(adapter_key(&card)),
            driver_version: driver_versions(&card).1,
            gpu: card.gpu,
            vram_bytes: card.vram,
        })
        .collect();
    let probe = primary.as_ref().map(|card| card.probe.clone()).unwrap_or_default();
    let raytracing_tier = probe.ray_tracing_tier.filter(|tier| *tier > 0).map(|tier| match tier {
        10 => "1.0".to_string(),
        11 => "1.1".to_string(),
        12 => "1.2".to_string(),
        other => format!("{other}"),
    });
    let rebar_active = match primary.as_ref().map(|c| c.vendor) {
        Some(0x10de) => probe.nv_rebar,
        Some(0x8086) => probe.intel_rebar,
        _ => None,
    };
    let sam_active = if primary.as_ref().is_some_and(|c| c.vendor == 0x1002) {
        primary.as_ref().and_then(|c| sam_registry_status(c.device_id))
    } else {
        None
    };
    let nv_gen = probe.nv_generation.clone();
    let ags_gen = probe.ags_generation.clone();
    let reported_arch = generation_arch(nv_gen.as_deref().or(ags_gen.as_deref()));
    let ags_driver = probe.ags_driver.clone();
    let driver = driver.or_else(|| ags_driver.clone());
    let driver_version = driver_version.or(ags_driver);
    let hardware = Hardware {
        driver,
        driver_version,
        gpu_id: primary.as_ref().map(adapter_key),
        additional_adapters,
        arch: reported_arch
            .map(str::to_owned)
            .unwrap_or_else(|| architecture(primary.as_ref().map(|card| card.gpu.as_str()))),
        vendor_id: primary.as_ref().map(|card| card.vendor),
        vram_bytes: primary.as_ref().map(|card| card.vram),
        device_id: primary.as_ref().map(|card| card.device_id),
        gpu: primary.map(|card| card.gpu),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
        raytracing_tier,
        enhanced_barriers: probe.enhanced_barriers,
        rebar_active,
        sam_active,
        nvapi_generation: probe.nv_generation,
        ags_generation: probe.ags_generation,
        shader_cores: probe.nv_shader_cores.or(probe.ags_shader_cores),
        rt_cores: probe.ags_rt_cores,
        ..Default::default()
    };
    hardware
}

// Preserve the legacy driver label alongside the full version for triage.
fn driver_versions(card: &Adapter) -> (Option<String>, Option<String>) {
    let Some(version) = card.umd.filter(|v| *v != 0) else {
        return (None, None);
    };
    let [a, b, c, d] = [48, 32, 16, 0].map(|shift| (version >> shift) & 0xffffu64);
    let raw = format!("{a}.{b}.{c}.{d}");
    if card.vendor == 0x10de
        && let Some((major, minor)) = super::checks::nvidia_version(version)
    {
        let label = format!("{major}.{minor:02}");
        return (Some(label.clone()), Some(format!("{raw} (NVIDIA {label})")));
    }
    (Some(format!("UMD {raw}")), Some(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(vendor: u32, umd: Option<u64>) -> Adapter {
        Adapter {
            luid: Default::default(),
            gpu: format!("GPU {vendor:x}"),
            vendor,
            device_id: 0,
            vram: 8 << 30,
            umd,
            probe: AdapterProbe::default(),
        }
    }

    #[test]
    fn igcl_layouts_match_the_c_header() {
        assert_eq!(std::mem::size_of::<CtlInitArgs>(), 36);
        assert_eq!(std::mem::size_of::<CtlDeviceAdapterProperties>(), 320);
        assert_eq!(std::mem::size_of::<CtlPciAddress>(), 24);
        assert_eq!(std::mem::size_of::<CtlPciSpeed>(), 24);
        assert_eq!(std::mem::size_of::<CtlPciProperties>(), 64);
    }

    #[test]
    fn intel_rebar_is_reported_from_the_adapter_probe() {
        let mut intel = card(0x8086, None);
        intel.probe.intel_rebar = Some(true);
        let hw = describe(vec![intel], "Windows".into());
        assert_eq!(hw.rebar_active, Some(true));
        assert_eq!(hw.sam_active, None);
    }

    #[test]
    fn nvidia_keeps_the_umd_and_pads_the_release_number() {
        for (c, d, expected) in [
            (15, 7242, "572.42"),
            (15, 7205, "572.05"),
            (16, 7, "600.07"),
            (16, 0, "600.00"),
        ] {
            let umd = (32u64 << 48) | (c << 16) | d;
            let (label, full) = driver_versions(&card(0x10de, Some(umd)));
            assert_eq!(label.as_deref(), Some(expected));
            assert_eq!(full.unwrap(), format!("32.0.{c}.{d} (NVIDIA {expected})"));
        }
    }

    #[test]
    fn other_vendors_and_nonstandard_nvidia_versions_keep_only_the_raw_version() {
        for (vendor, c, d) in [
            (0x1002, 21001, 9024),
            (0x8086, 101, 6559),
            (0xffff, 15, 7242),
            (0x10de, 15, 10000),
            (0x10de, 0, 42),
            (0x10de, 10, 0),
        ] {
            let umd = (32u64 << 48) | (1 << 32) | (c << 16) | d;
            let (label, full) = driver_versions(&card(vendor, Some(umd)));
            assert_eq!(full.unwrap(), format!("32.1.{c}.{d}"));
            assert_eq!(label.unwrap(), format!("UMD 32.1.{c}.{d}"));
        }
    }

    #[test]
    fn automatic_order_prefers_discrete_and_explicit_selection_goes_first() {
        let mut igpu = card(0x1002, None);
        igpu.gpu = "AMD Radeon(TM) Graphics".into();
        igpu.probe.integrated = Some(true);
        let mut dgpu = card(0x10de, None);
        dgpu.gpu = "NVIDIA GeForce RTX 4070".into();
        dgpu.probe.integrated = Some(false);
        let automatic = order_adapters(vec![igpu.clone(), dgpu.clone()], None);
        assert_eq!(automatic[0].gpu, "NVIDIA GeForce RTX 4070");
        assert_eq!(automatic[1].gpu, "AMD Radeon(TM) Graphics");
        let key = adapter_key(&igpu);
        assert_eq!(key, "1002:0000:AMD Radeon(TM) Graphics");
        let selected = order_adapters(vec![igpu.clone(), dgpu.clone()], Some(&key));
        assert_eq!(selected[0].gpu, "AMD Radeon(TM) Graphics");
        assert_eq!(selected[1].gpu, "NVIDIA GeForce RTX 4070");
        let missing = order_adapters(vec![igpu, dgpu], Some("0000:0000:Missing GPU"));
        assert_eq!(missing[0].gpu, "NVIDIA GeForce RTX 4070");
    }

    #[test]
    fn describe_reports_stable_adapter_ids() {
        let mut igpu = card(0x1002, None);
        igpu.gpu = "AMD Radeon(TM) Graphics".into();
        igpu.probe.integrated = Some(true);
        let mut dgpu = card(0x10de, None);
        dgpu.gpu = "NVIDIA GeForce RTX 4070".into();
        dgpu.probe.integrated = Some(false);
        let hw = describe(
            order_adapters(vec![igpu, dgpu], None),
            "Windows".into(),
        );
        assert_eq!(
            hw.gpu_id.as_deref(),
            Some("10de:0000:NVIDIA GeForce RTX 4070")
        );
        assert_eq!(
            hw.additional_adapters[0].id.as_deref(),
            Some("1002:0000:AMD Radeon(TM) Graphics")
        );
    }

    #[test]
    fn unavailable_versions_stay_with_their_own_adapter() {
        let hw = describe(
            vec![
                card(0x1002, None),
                card(0x10de, Some((32u64 << 48) | (15 << 16) | 7242)),
                card(0x8086, Some(0)),
            ],
            "Windows".into(),
        );
        assert_eq!(hw.vendor_id, Some(0x1002));
        assert_eq!(hw.gpu.as_deref(), Some("GPU 1002"));
        assert!(hw.driver.is_none() && hw.driver_version.is_none());
        assert_eq!(hw.additional_adapters.len(), 2);
        assert_eq!(hw.additional_adapters[0].gpu, "GPU 10de");
        assert_eq!(
            hw.additional_adapters[0].driver_version.as_deref(),
            Some("32.0.15.7242 (NVIDIA 572.42)")
        );
        assert!(hw.additional_adapters[1].driver_version.is_none());
        let empty = describe(vec![], "Windows".into());
        assert!(empty.gpu.is_none() && empty.driver_version.is_none());
    }
}
