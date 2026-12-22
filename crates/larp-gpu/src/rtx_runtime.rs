//! Dynamic bindings for the optional NVIDIA RTX runtime DLLs.
//!
//! KOELSCH does not link, bundle or redistribute NVIDIA's binaries. Each
//! runtime is loaded on demand with `LoadLibraryW` and its exports are
//! resolved with `GetProcAddress`. When a library is absent, the loader
//! returns `None` and the fallback structures below stay inert, so the core
//! builds and runs without any NVIDIA SDK installed.
//!
//! - NTC: `nvngx_ntc.dll`, `rtx_ntc.dll` or `libntc.dll` (RTXNTC SDK).
//! - RTX IO: `nvngx_rtxio.dll` when a driver provides it, else Microsoft
//!   DirectStorage's `dstorage.dll` / `dstoragecore.dll`.
//! - Aftermath: `GFSDK_Aftermath_Lib.x64.dll` is bound in `crate::aftermath`
//!   and loaded only when `LARP_AFTERMATH` asks for crash dumps.
//! - NVAPI and D3D12 Ultimate: `nvapi64.dll` comes from the NVIDIA driver
//!   (`crate::reflex::interface`); `D3D12Core.dll` comes from the Agility SDK
//!   package beside the executable.

use std::ffi::{CStr, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

/// True after DirectStorage / RTX IO accepted its configuration with GPU
/// decompression enabled. The compressor/read scheduler uses this to pick
/// the GPU path or the high-priority CPU worker fallback.
static GPU_DECOMPRESSION: AtomicBool = AtomicBool::new(false);
/// True after the RTX NTC runtime loaded successfully.
static NTC_READY: AtomicBool = AtomicBool::new(false);

/// Whether hardware GPU decompression (DirectStorage / RTX IO) is active.
pub fn gpu_decompression_active() -> bool {
    GPU_DECOMPRESSION.load(Ordering::Relaxed)
}

/// Whether the RTX Neural Texture Compression runtime is loaded.
pub fn ntc_active() -> bool {
    NTC_READY.load(Ordering::Relaxed)
}

/// Which hardware decompressor the streaming scheduler should favor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardwareDecompression {
    /// RTX Neural Texture Compression (latent BC texture payloads).
    Ntc,
    /// DirectStorage / NVIDIA RTX IO GDeflate GPU decompression.
    DirectStorage,
    /// No hardware decompressor: use high-priority CPU worker threads.
    CpuFallback,
}

pub fn decompression_priority() -> HardwareDecompression {
    if ntc_active() {
        HardwareDecompression::Ntc
    } else if gpu_decompression_active() {
        HardwareDecompression::DirectStorage
    } else {
        HardwareDecompression::CpuFallback
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn load_module(names: &[&'static str], env_dir: Option<&str>) -> Option<(usize, &'static str)> {
    let mut candidates: Vec<(String, &'static str)> = Vec::new();
    if let Some(dir) = env_dir
        .and_then(|key| std::env::var_os(key))
        .filter(|value| !value.is_empty())
    {
        let dir = PathBuf::from(dir);
        for &name in names {
            candidates.push((dir.join(name).to_string_lossy().into_owned(), name));
        }
    }
    for &name in names {
        candidates.push((name.to_owned(), name));
    }
    for (path, name) in candidates {
        let path = wide(&path);
        // SAFETY: a null-terminated path. The module stays loaded for the
        // lifetime of the process, as the function pointers below require.
        let module = unsafe { LoadLibraryW(path.as_ptr()) };
        if !module.is_null() {
            return Some((module as usize, name));
        }
    }
    None
}

#[cfg(not(windows))]
fn load_module(_: &[&'static str], _: Option<&str>) -> Option<(usize, &'static str)> {
    None
}

#[cfg(windows)]
unsafe fn export<T: Copy>(module: usize, name: &CStr) -> Option<T> {
    // SAFETY: a loaded module and a terminated export name.
    let proc = unsafe { GetProcAddress(module as _, name.as_ptr().cast()) }?;
    // SAFETY: every caller asks for the signature the DLL exports.
    Some(unsafe { std::mem::transmute_copy(&proc) })
}

#[cfg(not(windows))]
unsafe fn export<T: Copy>(_: usize, _: &CStr) -> Option<T> {
    None
}

fn c_string(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: the DLL returns a terminated string valid for the process.
    unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
}

/// `ntc::VersionInfo` from the RTXNTC SDK header.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NtcVersionInfo {
    pub major: i32,
    pub minor: i32,
    pub point: i32,
    pub branch: *const c_char,
    pub commit_hash: *const c_char,
}

impl Default for NtcVersionInfo {
    fn default() -> Self {
        Self {
            major: 0,
            minor: 0,
            point: 0,
            branch: std::ptr::null(),
            commit_hash: std::ptr::null(),
        }
    }
}

/// `ntc::LatentShape` from the RTXNTC SDK header.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NtcLatentShape {
    pub grid_size_scale: i32,
    pub num_features: i32,
}

impl Default for NtcLatentShape {
    fn default() -> Self {
        // SDK defaults: gridSizeScale = 4, numFeatures = NTC_MLP_FEATURES (16).
        Self {
            grid_size_scale: 4,
            num_features: 16,
        }
    }
}

/// `ntc::TextureSetDesc` from the RTXNTC SDK header.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NtcTextureSetDesc {
    pub width: i32,
    pub height: i32,
    pub channels: i32,
    pub mips: i32,
}

impl Default for NtcTextureSetDesc {
    fn default() -> Self {
        // SDK default: mips = 1.
        Self {
            width: 0,
            height: 0,
            channels: 0,
            mips: 1,
        }
    }
}

/// Fallback layout for `ntc::ContextParameters` from the RTXNTC SDK header.
/// `CreateContext` takes this structure by reference, so the pointer passed
/// through the dynamic binding must match the SDK layout exactly.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NtcContextParameters {
    pub interface_version: u32,
    pub allocator: *mut c_void,
    pub cuda_device: i32,
    pub graphics_api: i32,
    pub d3d12_device: *mut c_void,
    pub vk_instance: *mut c_void,
    pub vk_physical_device: *mut c_void,
    pub vk_device: *mut c_void,
    pub enable_cooperative_vector: bool,
}

impl Default for NtcContextParameters {
    fn default() -> Self {
        Self {
            interface_version: 0x25_12_15_00,
            allocator: std::ptr::null_mut(),
            cuda_device: 0,
            graphics_api: 0,
            d3d12_device: std::ptr::null_mut(),
            vk_instance: std::ptr::null_mut(),
            vk_physical_device: std::ptr::null_mut(),
            vk_device: std::ptr::null_mut(),
            enable_cooperative_vector: true,
        }
    }
}

/// Resolved exports of the RTXNTC runtime.
#[derive(Clone, Copy)]
pub struct NtcApi {
    pub library: &'static str,
    pub get_interface_version: unsafe extern "C" fn() -> u32,
    pub get_library_version: unsafe extern "C" fn() -> NtcVersionInfo,
    pub create_context: unsafe extern "C" fn(*mut *mut c_void, *const NtcContextParameters) -> i32,
    pub destroy_context: unsafe extern "C" fn(*mut c_void),
    pub get_last_error_message: unsafe extern "C" fn() -> *const c_char,
    pub status_to_string: unsafe extern "C" fn(i32) -> *const c_char,
    pub estimate_compressed_texture_set_size:
        unsafe extern "C" fn(*const NtcTextureSetDesc, *const NtcLatentShape, *mut usize) -> i32,
    pub get_known_latent_shape_count: unsafe extern "C" fn() -> i32,
    pub enumerate_known_latent_shapes:
        unsafe extern "C" fn(i32, *mut f32, *mut NtcLatentShape) -> i32,
    pub pick_latent_shape: unsafe extern "C" fn(f32, *mut f32, *mut NtcLatentShape) -> i32,
    pub get_latent_shape_bits_per_pixel: unsafe extern "C" fn(*const NtcLatentShape) -> f32,
    pub get_gdeflate_header_size: unsafe extern "C" fn(usize) -> usize,
}

impl NtcApi {
    pub fn version_text(&self) -> String {
        // SAFETY: the export returns a plain value with static strings.
        let version = unsafe { (self.get_library_version)() };
        let branch = c_string(version.branch);
        let commit = c_string(version.commit_hash);
        let mut text = format!("{}.{}.{}", version.major, version.minor, version.point);
        if !branch.is_empty() {
            text.push_str(&format!(" ({branch}"));
            if !commit.is_empty() {
                text.push_str(&format!(", {commit}"));
            }
            text.push(')');
        }
        text
    }
}

pub mod ntc {
    use super::*;

    pub const DLL_NAMES: &[&'static str] = &["nvngx_ntc.dll", "rtx_ntc.dll", "libntc.dll"];

    /// Loads the first available NTC runtime with all required C exports.
    /// A candidate that loads but lacks an export is skipped in favor of the
    /// next alias, so a partial driver DLL cannot block the installed SDK.
    pub fn load() -> Option<NtcApi> {
        static LOADED: OnceLock<Option<NtcApi>> = OnceLock::new();
        *LOADED.get_or_init(load_uncached)
    }

    fn load_uncached() -> Option<NtcApi> {
        for &name in DLL_NAMES {
            let Some((module, library)) = load_module(&[name], Some("LARP_NTC_PATH")) else {
                continue;
            };
            // SAFETY: the exports have the signatures declared in ntc.h.
            let api = unsafe {
                (|| {
                    Some(NtcApi {
                        library,
                        get_interface_version: export(module, c"GetInterfaceVersion")?,
                        get_library_version: export(module, c"GetLibraryVersion")?,
                        create_context: export(module, c"CreateContext")?,
                        destroy_context: export(module, c"DestroyContext")?,
                        get_last_error_message: export(module, c"GetLastErrorMessage")?,
                        status_to_string: export(module, c"StatusToString")?,
                        estimate_compressed_texture_set_size: export(
                            module,
                            c"EstimateCompressedTextureSetSize",
                        )?,
                        get_known_latent_shape_count: export(
                            module,
                            c"GetKnownLatentShapeCount",
                        )?,
                        enumerate_known_latent_shapes: export(
                            module,
                            c"EnumerateKnownLatentShapes",
                        )?,
                        pick_latent_shape: export(module, c"PickLatentShape")?,
                        get_latent_shape_bits_per_pixel: export(
                            module,
                            c"GetLatentShapeBitsPerPixel",
                        )?,
                        get_gdeflate_header_size: export(module, c"GetGDeflateHeaderSize")?,
                    })
                })()
            };
            if api.is_some() {
                return api;
            }
        }
        None
    }

    /// Hook called from texture upload and SRV creation when
    /// `nvidia_ntc` or `LARP_NTC` is on. Loads the NTC runtime once and
    /// records that no compressed payload reaches those paths; always
    /// returns false so the standard texture and view stay in use.
    pub fn hook(site: &'static str) -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        let on = *ON.get_or_init(|| {
            crate::nvidia::env_or_active("LARP_NTC", false, crate::nvidia::Switch::Ntc)
        });
        if !on {
            return false;
        }
        static LOADED: OnceLock<bool> = OnceLock::new();
        let loaded = *LOADED.get_or_init(|| match load() {
            Some(api) => {
                // SAFETY: the export returns a plain integer.
                let interface = unsafe { (api.get_interface_version)() };
                tracing::info!(
                    library = api.library,
                    interface = format_args!("{interface:#x}"),
                    version = %api.version_text(),
                    "RTX NTC: runtime ready for texture upload / SRV hook"
                );
                true
            }
            None => {
                tracing::debug!(
                    candidates = DLL_NAMES.join(", "),
                    "RTX NTC: runtime not found; standard texture path stays in use"
                );
                false
            }
        });
        static SAID: OnceLock<()> = OnceLock::new();
        if SAID.set(()).is_ok() {
            tracing::debug!(
                site,
                loaded,
                "RTX NTC: texture upload / SRV hook; title textures are not NTC-compressed, standard resources stay in use"
            );
        }
        false
    }
}

/// Fallback layout for DirectStorage's `DSTORAGE_CONFIGURATION` (28 bytes).
/// Zero-initializing every field selects the SDK defaults. This matches the
/// `dstorage.h` layout used by `DStorageSetConfiguration`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DStorageConfiguration {
    pub num_submit_threads: u32,
    pub num_built_in_cpu_decompression_threads: i32,
    pub force_mapping_layer: i32,
    pub disable_bypass_io: i32,
    pub disable_telemetry: i32,
    pub disable_gpu_decompression_metacommand: i32,
    pub disable_gpu_decompression: i32,
}

pub type DStorageGetFactory =
    unsafe extern "system" fn(*const [u8; 16], *mut *mut c_void) -> i32;
pub type DStorageSetConfiguration =
    unsafe extern "system" fn(*const DStorageConfiguration) -> i32;
pub type DStorageCreateCompressionCodec =
    unsafe extern "system" fn(u32, u32, *const [u8; 16], *mut *mut c_void) -> i32;

/// Resolved exports of the DirectStorage / RTX IO runtime.
#[derive(Clone, Copy)]
pub struct DStorageApi {
    pub library: &'static str,
    pub get_factory: Option<DStorageGetFactory>,
    pub set_configuration: Option<DStorageSetConfiguration>,
    pub create_compression_codec: Option<DStorageCreateCompressionCodec>,
}

/// `IDStorageFactory` from `dstorage.h`, in GUID little-endian byte order.
const IID_IDSTORAGE_FACTORY: [u8; 16] = [
    0x0c, 0xea, 0x24, 0x69, 0xcd, 0xc3, 0x26, 0x48, 0xb1, 0x0a, 0xf6, 0x4f, 0x4e, 0xd9, 0x27, 0xc1,
];

/// The runtime counts as ready only after its configuration is accepted and
/// its factory can be created; otherwise the CPU worker fallback stays in use.
fn dstorage_configuration_ready(configured: Option<i32>, factory_ok: bool) -> bool {
    configured == Some(0) && factory_ok
}

/// Calls `DStorageGetFactory` and releases the factory at once: the probe
/// only proves the runtime can serve a queue. Returns whether a non-null
/// factory with a working `Release` came back.
fn dstorage_factory_probe(api: &DStorageApi) -> bool {
    let Some(get_factory) = api.get_factory else {
        return false;
    };
    let mut factory: *mut c_void = std::ptr::null_mut();
    // SAFETY: the IID and out pointer follow dstorage.h.
    let code = unsafe { get_factory(&IID_IDSTORAGE_FACTORY, &mut factory) };
    if code != 0 || factory.is_null() {
        tracing::debug!(code, "RTX runtime: DStorageGetFactory failed");
        return false;
    }
    // SAFETY: a COM interface pointer starts with its vtable pointer and
    // `Release` is slot 2 on every IUnknown-derived DirectStorage interface.
    unsafe {
        let vtable = *(factory.cast::<*const *const c_void>());
        let release: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*vtable.add(2));
        release(factory);
    }
    true
}

pub mod dstorage {
    use super::*;

    pub const DLL_NAMES: &[&'static str] = &["nvngx_rtxio.dll", "dstorage.dll", "dstoragecore.dll"];

    /// Loads the first runtime that exports a DirectStorage entry point.
    pub fn load() -> Option<DStorageApi> {
        load_from(DLL_NAMES)
    }

    /// Intel Arc path: Microsoft DirectStorage first (GPU compute
    /// decompression through the Xe compute engine), never NVIDIA RTX IO.
    pub fn load_xe() -> Option<DStorageApi> {
        load_from(&["dstorage.dll", "dstoragecore.dll"])
    }

    fn load_from(names: &[&'static str]) -> Option<DStorageApi> {
        for &name in names {
            let Some((module, library)) = load_module(&[name], Some("LARP_RTXIO_PATH")) else {
                continue;
            };
            // SAFETY: the exports have the signatures declared in dstorage.h.
            let get_factory: Option<DStorageGetFactory> = unsafe {
                export(module, c"DStorageGetFactory")
                    .or_else(|| export(module, c"DStorageGetFactoryCore"))
            };
            let set_configuration: Option<DStorageSetConfiguration> = unsafe {
                export(module, c"DStorageSetConfiguration")
                    .or_else(|| export(module, c"DStorageSetConfigurationCore"))
            };
            let create_compression_codec: Option<DStorageCreateCompressionCodec> = unsafe {
                export(module, c"DStorageCreateCompressionCodec")
                    .or_else(|| export(module, c"DStorageCreateCompressionCodecCore"))
            };
            if get_factory.is_some()
                || set_configuration.is_some()
                || create_compression_codec.is_some()
            {
                return Some(DStorageApi {
                    library,
                    get_factory,
                    set_configuration,
                    create_compression_codec,
                });
            }
        }
        None
    }
}

/// NVAPI's single export: it takes a function number and returns a pointer.
pub type NvQuery = unsafe extern "C" fn(u32) -> *mut c_void;

/// Fallback feature flags for the D3D12 Ultimate runtime extensions. A
/// device query can fill these when the host supports the feature; the
/// default is all false so a missing runtime never claims support.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3D12UltimateCaps {
    pub work_graphs: bool,
    pub ser: bool,
    pub mega_geometry: bool,
    pub omm_dmm: bool,
    pub vrs: bool,
}

/// Availability of the NVAPI driver library and the Agility D3D12Core runtime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3D12Ultimate {
    pub nvapi: bool,
    pub d3d12core: bool,
    pub ready: bool,
    pub caps: D3D12UltimateCaps,
}

/// Returns NVAPI's query function when `nvapi64.dll` is present and
/// initialised. The library is loaded by `crate::reflex::interface`.
pub fn nvapi_query() -> Option<NvQuery> {
    crate::reflex::interface()
        .ok()
        // SAFETY: both function pointer types have the same C signature.
        .map(|query| unsafe { std::mem::transmute::<crate::reflex::Query, NvQuery>(query) })
}

#[cfg(windows)]
fn module_loaded(name: &str) -> bool {
    let name = wide(name);
    // SAFETY: a terminated module name; a null handle means not loaded.
    !unsafe { GetModuleHandleW(name.as_ptr()) }.is_null()
}

#[cfg(not(windows))]
fn module_loaded(_: &str) -> bool {
    false
}

fn d3d12core_available() -> bool {
    if module_loaded("D3D12Core.dll") {
        return true;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && (dir.join("D3D12").join("D3D12Core.dll").is_file()
            || dir.join("D3D12Core.dll").is_file())
    {
        return true;
    }
    Path::new("D3D12").join("D3D12Core.dll").is_file()
        || Path::new("D3D12Core.dll").is_file()
}

/// Checks the two files the NVAPI / D3D12 Ultimate entry verifies: the
/// driver's `nvapi64.dll` and Agility's `D3D12Core.dll`.
pub fn probe_d3d12_ultimate() -> D3D12Ultimate {
    let nvapi = nvapi_query().is_some();
    let d3d12core = d3d12core_available();
    D3D12Ultimate {
        nvapi,
        d3d12core,
        ready: nvapi && d3d12core,
        caps: D3D12UltimateCaps::default(),
    }
}

/// Whether the Aftermath library is present beside the executable or in
/// `LARP_AFTERMATH_PATH`. Loading and enabling stay in `crate::aftermath`.
pub fn aftermath_library_present() -> bool {
    let name = "GFSDK_Aftermath_Lib.x64.dll";
    let folder = std::env::var_os("LARP_AFTERMATH_PATH")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned));
    folder
        .into_iter()
        .chain(beside)
        .any(|dir| dir.join(name).is_file())
        || Path::new(name).is_file()
}

/// Logs which optional RTX runtimes are available. Called once before the
/// first NVIDIA host device is made, and on Intel Arc after the host device
/// and IGCL probe are ready. Missing libraries are normal and never stop the
/// game from starting. No NVIDIA runtime is loaded on a non-NVIDIA adapter.
fn should_probe(nvidia: bool, handheld: bool, intel_dstorage: bool) -> bool {
    nvidia || handheld || intel_dstorage
}

fn probe_nvidia_runtime() {
    if !crate::nvidia::env_or_active("LARP_NTC", false, crate::nvidia::Switch::Ntc) {
        tracing::debug!("RTX runtime: NTC runtime disabled by setting");
    } else if let Some(api) = ntc::load() {
        // SAFETY: the export returns a plain integer.
        let interface = unsafe { (api.get_interface_version)() };
        NTC_READY.store(true, Ordering::Relaxed);
        tracing::info!(
            library = api.library,
            interface = format_args!("{interface:#x}"),
            version = %api.version_text(),
            "RTX runtime: NTC runtime loaded; compressed texture payloads get priority"
        );
    } else {
        tracing::debug!(
            candidates = ntc::DLL_NAMES.join(", "),
            "RTX runtime: NTC runtime not found"
        );
    }
    let ultimate = probe_d3d12_ultimate();
    if ultimate.ready {
        tracing::info!(
            nvapi = ultimate.nvapi,
            d3d12core = ultimate.d3d12core,
            "RTX runtime: NVAPI and Agility D3D12Core available"
        );
    } else {
        tracing::debug!(
            nvapi = ultimate.nvapi,
            d3d12core = ultimate.d3d12core,
            "RTX runtime: NVAPI / D3D12Core not both available"
        );
    }
    if aftermath_library_present() {
        tracing::debug!("RTX runtime: Aftermath library present; loaded only when LARP_AFTERMATH is set");
    }
}

fn probe_dstorage(intel_dstorage: bool, handheld: bool) {
    let api = match if intel_dstorage {
        dstorage::load_xe()
    } else {
        dstorage::load()
    } {
        Some(api) => api,
        None => {
            let candidates = if intel_dstorage {
                "dstorage.dll, dstoragecore.dll".to_owned()
            } else {
                dstorage::DLL_NAMES.join(", ")
            };
            tracing::debug!(
                candidates = candidates.as_str(),
                "RTX runtime: RTX IO / DirectStorage not found"
            );
            return;
        }
    };
    // Zero-initialized configuration selects the SDK defaults and leaves the
    // GPU decompression path enabled.
    let configuration = DStorageConfiguration::default();
    // SAFETY: the structure matches dstorage.h and is valid for this call,
    // which DirectStorage requires before the factory.
    let configured = api.set_configuration.map(|set| unsafe { set(&configuration) });
    let factory_ok = if configured == Some(0) {
        dstorage_factory_probe(&api)
    } else {
        false
    };
    if dstorage_configuration_ready(configured, factory_ok) {
        GPU_DECOMPRESSION.store(true, Ordering::Relaxed);
        tracing::info!(
            library = api.library,
            factory = factory_ok,
            create_codec = api.create_compression_codec.is_some(),
            handheld,
            intel_xe = intel_dstorage,
            "RTX runtime: RTX IO / DirectStorage configured with GPU decompression enabled; compressed texture chunks use priority scheduling with CPU worker fallback"
        );
        if intel_dstorage {
            tracing::info!(
                library = api.library,
                "DirectStorage Xe: GPU compute decompression enabled on Intel Arc"
            );
        }
    } else {
        tracing::warn!(
            library = api.library,
            status = configured,
            factory = factory_ok,
            "RTX runtime: DirectStorage runtime did not become ready; CPU worker fallback stays active"
        );
    }
}

pub fn probe() {
    let nvidia = crate::vendor::on_nvidia();
    let intel = crate::vendor::on_intel();
    let handheld = std::env::var_os("LARP_HANDHELD")
        .is_some_and(|value| value == "1");
    let intel_dstorage = crate::intel::dstorage_xe_requested();
    // DirectStorage / RTX IO is an explicit opt-in on non-NVIDIA adapters.
    // On an Intel host only the Microsoft DirectStorage Xe path may load;
    // NVIDIA RTX IO is never probed on Intel adapters.
    let rtx_io_requested = if intel {
        intel_dstorage
    } else {
        handheld
            || intel_dstorage
            || crate::nvidia::env_or_active("LARP_RTX_IO", false, crate::nvidia::Switch::RtxIo)
    };
    if !should_probe(nvidia, handheld && !intel, intel_dstorage) && !rtx_io_requested {
        return;
    }
    if nvidia {
        // NVIDIA candidates can be checked before the final adapter is chosen;
        // keep NVIDIA setup separate from the per-backend DirectStorage guards.
        static NVIDIA_ONCE: OnceLock<()> = OnceLock::new();
        NVIDIA_ONCE.get_or_init(probe_nvidia_runtime);
    }
    let rtx_io = if intel {
        intel_dstorage
    } else {
        handheld
            || intel_dstorage
            || crate::nvidia::env_or_active("LARP_RTX_IO", false, crate::nvidia::Switch::RtxIo)
    };
    if !rtx_io {
        tracing::debug!("RTX runtime: RTX IO / DirectStorage disabled by setting");
        return;
    }
    if intel_dstorage {
        static XE_ONCE: OnceLock<()> = OnceLock::new();
        XE_ONCE.get_or_init(|| probe_dstorage(true, handheld));
    } else {
        static OTHER_ONCE: OnceLock<()> = OnceLock::new();
        OTHER_ONCE.get_or_init(|| probe_dstorage(false, handheld));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_structs_are_inert() {
        let version = NtcVersionInfo::default();
        assert_eq!((version.major, version.minor, version.point), (0, 0, 0));
        assert!(version.branch.is_null() && version.commit_hash.is_null());
        let shape = NtcLatentShape::default();
        assert_eq!((shape.grid_size_scale, shape.num_features), (4, 16));
        let desc = NtcTextureSetDesc::default();
        assert_eq!((desc.width, desc.height, desc.channels, desc.mips), (0, 0, 0, 1));
        let params = NtcContextParameters::default();
        assert_eq!(params.interface_version, 0x25_12_15_00);
        assert!(params.allocator.is_null());
        assert!(params.enable_cooperative_vector);
        assert_eq!(std::mem::size_of::<NtcContextParameters>(), 64);
        let config = DStorageConfiguration::default();
        assert_eq!((config.num_submit_threads, config.num_built_in_cpu_decompression_threads), (0, 0));
        assert_eq!((config.disable_gpu_decompression, config.disable_gpu_decompression_metacommand), (0, 0));
        assert_eq!(std::mem::size_of::<DStorageConfiguration>(), 28);
        let caps = D3D12UltimateCaps::default();
        assert!(!caps.work_graphs && !caps.ser && !caps.mega_geometry && !caps.omm_dmm && !caps.vrs);
        let ultimate = D3D12Ultimate::default();
        assert!(!ultimate.ready && !ultimate.nvapi && !ultimate.d3d12core);
    }

    #[test]
    fn handheld_and_intel_probe_directstorage_without_nvidia() {
        assert!(should_probe(true, false, false));
        assert!(should_probe(false, true, false));
        assert!(should_probe(false, false, true));
        assert!(!should_probe(false, false, false));
    }

    #[test]
    fn missing_library_returns_none() {
        assert!(load_module(&["koelsch_missing_rtx_runtime_test.dll"], None).is_none());
    }

    #[test]
    fn directstorage_needs_accepted_config_and_a_working_factory() {
        assert!(dstorage_configuration_ready(Some(0), true));
        assert!(!dstorage_configuration_ready(Some(0), false));
        assert!(!dstorage_configuration_ready(Some(1), true));
        assert!(!dstorage_configuration_ready(None, true));
        let api = DStorageApi {
            library: "test",
            get_factory: None,
            set_configuration: None,
            create_compression_codec: None,
        };
        assert!(!dstorage_factory_probe(&api));
        assert_eq!(&IID_IDSTORAGE_FACTORY[..4], &[0x0c, 0xea, 0x24, 0x69]);
    }
}
