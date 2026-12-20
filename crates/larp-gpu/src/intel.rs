//! Intel Arc runtime hooks.
//!
//! `is_intel_arc_gpu()` and `has_igcl()` are the two gates all Intel-specific
//! runtime behaviour uses. NVIDIA and AMD paths stay untouched: every switch
//! here is false for a non-Arc adapter or when IGCL is unavailable.
//!
//! - `ControlLib.dll` (IGCL) is loaded dynamically with `LoadLibraryW` and
//!   `GetProcAddress`, so the runtime starts on PCs without an Intel driver.
//! - The adapter's exact architecture (Alchemist / Battlemage), IGCL driver
//!   version and Resizable BAR state are queried per adapter (LUID bound,
//!   with the PCI device id as fallback).
//! - D3D12 Options6 (VRS Tier 2) and Options21 (ExecuteIndirect tier) are
//!   probed on the selected device.
//! - The PSO cache identity includes architecture, device id and both DXGI
//!   and IGCL driver versions, so Intel cached pipelines never collide with
//!   NVIDIA, AMD or another Arc device or driver.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};

use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_FEATURE_DATA_D3D12_OPTIONS6, D3D12_FEATURE_DATA_D3D12_OPTIONS21,
    D3D12_FEATURE_D3D12_OPTIONS6, D3D12_FEATURE_D3D12_OPTIONS21,
    D3D12_VARIABLE_SHADING_RATE_TIER_2, ID3D12Device,
};
use windows::core::{w, PCSTR};

/// Exact Intel Arc architecture. `Unknown` is an Arc adapter whose ID or
/// name is not in the known Alchemist/Battlemage lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntelArch {
    Unknown = 0,
    Alchemist = 1,
    Battlemage = 2,
}

impl IntelArch {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Alchemist,
            2 => Self::Battlemage,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Arc",
            Self::Alchemist => "Arc Alchemist",
            Self::Battlemage => "Arc Battlemage",
        }
    }
}

const BATTLEMAGE_DEVICES: &[u32] = &[
    0xE202, 0xE209, 0xE20B, 0xE20C, 0xE20D, 0xE210, 0xE211, 0xE212, 0xE216,
    0xE220, 0xE221, 0xE222, 0xE223,
];

fn name_arch(name: &str) -> Option<IntelArch> {
    let lower = name.trim_end_matches('\0').to_ascii_lowercase();
    if lower.contains("battlemage") {
        return Some(IntelArch::Battlemage);
    }
    if lower.contains("alchemist") {
        return Some(IntelArch::Alchemist);
    }
    for token in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        let bytes = token.as_bytes();
        if bytes.len() >= 2 && bytes[1..].iter().all(u8::is_ascii_digit) {
            if bytes[0] == b'b' {
                return Some(IntelArch::Battlemage);
            }
            if bytes[0] == b'a' {
                return Some(IntelArch::Alchemist);
            }
        }
    }
    None
}

fn looks_like_arc(device_id: u32, name: &str) -> bool {
    let lower = name.trim_end_matches('\0').to_ascii_lowercase();
    let by_id = (0x5690..=0x56C2).contains(&device_id)
        || BATTLEMAGE_DEVICES.contains(&device_id);
    by_id
        || lower.contains("battlemage")
        || lower.contains("alchemist")
        || (lower.contains("intel") && lower.contains("arc"))
        || lower.contains("arc b")
        || lower.contains("arc a")
        || lower.contains("arc pro")
}

/// `None` for a non-Arc adapter (including Intel integrated graphics);
/// `Some(Unknown)` for a generic Arc adapter without a known model.
pub(crate) fn classify(device_id: u32, name: &str) -> Option<IntelArch> {
    if !looks_like_arc(device_id, name) {
        return None;
    }
    if (0x5690..=0x56C2).contains(&device_id) {
        return Some(IntelArch::Alchemist);
    }
    if BATTLEMAGE_DEVICES.contains(&device_id) {
        return Some(IntelArch::Battlemage);
    }
    Some(name_arch(name).unwrap_or(IntelArch::Unknown))
}

static IS_ARC: AtomicBool = AtomicBool::new(false);
static HAS_IGCL: AtomicBool = AtomicBool::new(false);
static ARCH: AtomicU8 = AtomicU8::new(IntelArch::Unknown as u8);
/// 0 unknown, 1 reported off, 2 reported on.
static REBAR: AtomicU8 = AtomicU8::new(0);
static VRS_TIER2: AtomicBool = AtomicBool::new(false);
/// 0 unsupported or unprobed, 1 ExecuteIndirect 1.0, 2 enhanced (>= 1.1).
static EXECUTE_INDIRECT_TIER: AtomicU8 = AtomicU8::new(0);
static IGCL_DRIVER: AtomicU64 = AtomicU64::new(0);

/// `g_isIntelArcGpu`: the selected adapter is an Intel Arc GPU.
pub fn is_intel_arc_gpu() -> bool {
    IS_ARC.load(Acquire)
}

/// `g_hasIgcl`: Intel's ControlLib IGCL interface loaded and initialized.
pub fn has_igcl() -> bool {
    HAS_IGCL.load(Acquire)
}

pub fn architecture() -> IntelArch {
    IntelArch::from_u8(ARCH.load(Acquire))
}

pub fn igcl_driver_version() -> Option<u64> {
    match IGCL_DRIVER.load(Acquire) {
        0 => None,
        v => Some(v),
    }
}

pub fn rebar_active() -> Option<bool> {
    match REBAR.load(Acquire) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Whether the overlay and PC Setup should warn about Resizable BAR.
pub fn rebar_warning() -> bool {
    is_intel_arc_gpu() && rebar_active() == Some(false)
}

pub(crate) fn switch_on(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value.trim();
        !value.is_empty()
            && !matches!(
                value.to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
    })
}

pub(crate) fn env_on(name: &str) -> bool {
    let value = std::env::var_os(name);
    let value = value.as_deref().map(|v| v.to_string_lossy());
    switch_on(value.as_deref())
}

/// Xe wave/SIMD scheduling requires an Arc adapter and an enabled switch.
/// Shared by the vendor policy (before `prepare_host`) and [`xe_wave_scheduling`].
pub(crate) fn wave_scheduling_enabled(intel_arc: bool, value: Option<&str>) -> bool {
    intel_arc && switch_on(value)
}

pub fn xess_upscaling_requested() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_XESS")
}

pub fn xess_mfg_requested() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_XESS_MFG")
}

pub fn xell_requested() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_XELL")
}

/// XeLL latency reduction follows the Intel Xe Low Latency switch. The
/// launcher sets `LARP_INTEL_XELL=1` when the toggle is on.
pub fn xell_latency_reduction() -> bool {
    xell_requested()
}

pub fn xe_wave_scheduling() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_WAVE_SIMD")
}

pub fn igcl_rebar_requested() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_IGCL_REBAR")
}

/// VRS Tier 2 is requested by the launcher switch and supported by the device.
pub fn vrs_tier2_enabled() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_VRS_TIER2") && VRS_TIER2.load(Acquire)
}

/// Hardware `ExecuteIndirect` dispatch is available on this Arc device.
pub fn hardware_execute_indirect() -> bool {
    is_intel_arc_gpu() && EXECUTE_INDIRECT_TIER.load(Acquire) >= 1
}

/// Intel's launcher switch asks for DirectStorage Xe GPU decompression.
pub fn dstorage_xe_requested() -> bool {
    is_intel_arc_gpu() && env_on("LARP_INTEL_DSTORAGE_XE")
}

/// IGCL ReBAR heap tuning: only when the switch is on, IGCL is loaded and
/// the card reports Resizable BAR active.
pub fn rebar_heap_tuning() -> bool {
    rebar_heap_tuning_for(igcl_rebar_requested(), has_igcl(), rebar_active())
}

/// Pure ReBAR gate shared by heap feeding and buffer object direct writes.
pub(crate) fn rebar_heap_tuning_for(requested: bool, has_igcl: bool, rebar: Option<bool>) -> bool {
    requested && has_igcl && rebar == Some(true)
}

/// PSO cache identity for an Intel Arc device and driver. Pure so its
/// collision behaviour is testable without hardware.
pub(crate) fn pso_identity(
    arch: IntelArch,
    device_id: u32,
    dxgi_driver: Option<u64>,
    igcl_driver: Option<u64>,
) -> String {
    format!(
        "intel-{}|{:04x}|dxgi-{:016x}|igcl-{:016x}",
        match arch {
            IntelArch::Unknown => "arc",
            IntelArch::Alchemist => "alchemist",
            IntelArch::Battlemage => "battlemage",
        },
        device_id,
        dxgi_driver.unwrap_or(0),
        igcl_driver.unwrap_or(0),
    )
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

struct IgclProbe {
    rebar: Option<bool>,
    driver_version: Option<u64>,
    adapter_name: Option<String>,
}

fn adapter_name(bytes: &[u8; 100]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

/// Loads `ControlLib.dll` dynamically. `None` when the library or its exports
/// are absent, or `ctlInit` fails. `Some` means IGCL initialized successfully
/// (`has_igcl()` becomes true); its fields are `None` if no matching device.
fn probe_igcl(device_id: u32, luid: LUID) -> Option<IgclProbe> {
    // SAFETY: every call below uses the documented IGCL C ABI and the exact
    // struct layouts asserted in the tests.
    unsafe {
        let module = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("ControlLib.dll")).ok()?;
        let proc = |name: &[u8]| {
            windows::Win32::System::LibraryLoader::GetProcAddress(module, PCSTR(name.as_ptr()))
        };
        let init_proc = proc(b"ctlInit\0")?;
        let enum_proc = proc(b"ctlEnumerateDevices\0")?;
        let props_proc = proc(b"ctlGetDeviceProperties\0")?;
        let pci_proc = proc(b"ctlPciGetProperties\0")?;
        let init: unsafe extern "system" fn(*mut CtlInitArgs, *mut *mut c_void) -> i32 =
            std::mem::transmute(init_proc);
        let enumerate: unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(enum_proc);
        let get_props: unsafe extern "system" fn(
            *mut c_void,
            *mut CtlDeviceAdapterProperties,
        ) -> i32 = std::mem::transmute(props_proc);
        let get_pci: unsafe extern "system" fn(*mut c_void, *mut CtlPciProperties) -> i32 =
            std::mem::transmute(pci_proc);
        let mut args = CtlInitArgs {
            size: std::mem::size_of::<CtlInitArgs>() as u32,
            version: 0,
            app_version: (1 << 16) | 1,
            flags: 0,
            supported_version: 0,
            application_uid: CtlApplicationId {
                data1: 0,
                data2: 0,
                data3: 0,
                data4: [0; 8],
            },
        };
        let mut api: *mut c_void = std::ptr::null_mut();
        if init(&mut args, &mut api) != 0 || api.is_null() {
            return None;
        }
        let close = proc(b"ctlClose\0").map(|p| {
            let f: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(p);
            f
        });
        let mut probe = IgclProbe {
            rebar: None,
            driver_version: None,
            adapter_name: None,
        };
        let mut count = 0u32;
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
                            props.device_id_size = std::mem::size_of::<LUID>() as u32;
                        }
                        if get_props(device, &mut props) != 0
                            || props.pci_vendor_id != crate::vendor::VENDOR_INTEL
                            || (device_id != 0 && props.pci_device_id != device_id)
                        {
                            continue;
                        }
                        probe.driver_version = (props.driver_version != 0).then_some(props.driver_version);
                        let name = adapter_name(&props.name);
                        probe.adapter_name = (!name.is_empty()).then_some(name);
                        let mut pci: CtlPciProperties = std::mem::zeroed();
                        pci.size = std::mem::size_of::<CtlPciProperties>() as u32;
                        pci.version = 0;
                        if get_pci(device, &mut pci) == 0 {
                            probe.rebar = Some(pci.resizable_bar_enabled != 0);
                            break 'probe;
                        }
                    }
                }
            }
        }
        if let Some(close) = close {
            close(api);
        }
        Some(probe)
    }
}

/// Called once when the selected host device is made. Reads the adapter's
/// Arc architecture, initializes IGCL, checks Resizable BAR, probes VRS
/// Tier 2 and ExecuteIndirect tier, and logs the ReBAR warning when needed.
pub(crate) fn prepare_host(
    device: &ID3D12Device,
    device_id: u32,
    name: &str,
    _dxgi_driver: Option<u64>,
    luid: LUID,
) {
    let Some(arch) = classify(device_id, name) else {
        IS_ARC.store(false, Release);
        ARCH.store(IntelArch::Unknown as u8, Release);
        return;
    };
    IS_ARC.store(true, Release);
    ARCH.store(arch as u8, Release);

    let igcl = probe_igcl(device_id, luid);
    if igcl.is_some() {
        HAS_IGCL.store(true, Release);
    }
    let igcl_driver = igcl.as_ref().and_then(|p| p.driver_version);
    if let Some(driver) = igcl_driver {
        IGCL_DRIVER.store(driver, Release);
    }
    let rebar = igcl.as_ref().and_then(|p| p.rebar);
    REBAR.store(
        match rebar {
            Some(false) => 1,
            Some(true) => 2,
            None => 0,
        },
        Release,
    );

    let mut options6 = D3D12_FEATURE_DATA_D3D12_OPTIONS6::default();
    // SAFETY: writes the Options6 buffer of the size given.
    let options6_ok = unsafe {
        device
            .CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS6,
                (&raw mut options6).cast(),
                std::mem::size_of_val(&options6) as u32,
            )
            .is_ok()
    };
    let vrs_tier2 = options6_ok
        && options6.VariableShadingRateTier.0 >= D3D12_VARIABLE_SHADING_RATE_TIER_2.0;
    VRS_TIER2.store(vrs_tier2, Release);

    let mut options21 = D3D12_FEATURE_DATA_D3D12_OPTIONS21::default();
    // SAFETY: writes the Options21 buffer of the size given.
    let execute_indirect_tier = unsafe {
        device
            .CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS21,
                (&raw mut options21).cast(),
                std::mem::size_of_val(&options21) as u32,
            )
            .ok()
            .map(|_| options21.ExecuteIndirectTier.0)
    };
    EXECUTE_INDIRECT_TIER.store(
        match execute_indirect_tier {
            Some(tier) if tier >= 2 => 2,
            Some(tier) if tier >= 1 => 1,
            _ => 0,
        },
        Release,
    );

    tracing::info!(
        architecture = arch.label(),
        device = format_args!("{device_id:#06x}"),
        igcl = igcl.is_some(),
        igcl_driver = igcl_driver.map(|v| format!("{v:#018x}")).as_deref(),
        rebar = ?rebar,
        vrs_tier2,
        execute_indirect_tier = ?execute_indirect_tier,
        igcl_adapter = igcl.as_ref().and_then(|p| p.adapter_name.as_deref()),
        "Intel Arc: runtime hooks ready"
    );
    if rebar == Some(false) {
        tracing::warn!(
            architecture = arch.label(),
            "Intel Arc: Resizable BAR is disabled; enable Resizable BAR in BIOS or Intel Graphics Software for full Arc performance"
        );
    }
}

const _: () = {
    assert!(std::mem::size_of::<CtlInitArgs>() == 36);
    assert!(std::mem::size_of::<CtlDeviceAdapterProperties>() == 320);
    assert!(std::mem::size_of::<CtlPciAddress>() == 24);
    assert!(std::mem::size_of::<CtlPciSpeed>() == 24);
    assert!(std::mem::size_of::<CtlPciProperties>() == 64);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_arc_architecture_by_device_and_name() {
        for (id, name, expected) in [
            (0x5690, "Intel(R) Arc(TM) Graphics", Some(IntelArch::Alchemist)),
            (0x56B1, "", Some(IntelArch::Alchemist)),
            (0, "Intel(R) Arc(TM) A770 Graphics", Some(IntelArch::Alchemist)),
            (0, "Intel Arc A380", Some(IntelArch::Alchemist)),
            (0xE20B, "Intel(R) Arc(TM) B580 Graphics", Some(IntelArch::Battlemage)),
            (0xE20C, "", Some(IntelArch::Battlemage)),
            (0, "Intel Arc B570", Some(IntelArch::Battlemage)),
            (0, "Intel Arc Pro B60", Some(IntelArch::Battlemage)),
            (0, "Intel Arc Battlemage", Some(IntelArch::Battlemage)),
            (0x73F0, "Intel Arc", Some(IntelArch::Unknown)),
            (0x9A49, "Intel(R) Iris(R) Xe Graphics", None),
            (0x4680, "Intel(R) UHD Graphics 770", None),
            (0x10DE, "NVIDIA GeForce RTX 5080", None),
        ] {
            assert_eq!(classify(id, name), expected, "{id:#06x} {name}");
        }
    }

    #[test]
    fn pso_identity_separates_device_driver_and_architecture() {
        let base = pso_identity(IntelArch::Battlemage, 0xE20B, Some(1), Some(2));
        assert_ne!(base, pso_identity(IntelArch::Battlemage, 0xE20C, Some(1), Some(2)));
        assert_ne!(base, pso_identity(IntelArch::Battlemage, 0xE20B, Some(9), Some(2)));
        assert_ne!(base, pso_identity(IntelArch::Battlemage, 0xE20B, Some(1), Some(9)));
        assert_ne!(base, pso_identity(IntelArch::Alchemist, 0xE20B, Some(1), Some(2)));
        assert!(base.contains("battlemage") && base.contains("e20b"));
    }

    #[test]
    fn env_switch_parses_truthy_and_falsy_values() {
        let key = "LARP_INTEL_TEST_SWITCH";
        assert!(!env_on(key));
        for value in ["1", "on", "ON", "true", "auto", " yes "] {
            // SAFETY: test-only variable, read immediately below.
            unsafe { std::env::set_var(key, value) };
            assert!(env_on(key), "{value}");
        }
        for value in ["0", "off", "false", "no", " "] {
            // SAFETY: test-only variable.
            unsafe { std::env::set_var(key, value) };
            assert!(!env_on(key), "{value}");
        }
        // SAFETY: test-only variable.
        unsafe { std::env::remove_var(key) };
    }

    #[test]
    fn wave_scheduling_needs_an_arc_and_a_truthy_switch() {
        for value in [Some("1"), Some("on"), Some("true"), Some("auto")] {
            assert!(wave_scheduling_enabled(true, value), "{value:?}");
            assert!(!wave_scheduling_enabled(false, value), "{value:?}");
        }
        for value in [None, Some(""), Some("0"), Some("off"), Some("false"), Some("no")] {
            assert!(!wave_scheduling_enabled(true, value), "{value:?}");
        }
    }

    #[test]
    fn rebar_tuning_needs_the_switch_igcl_and_active_rebar() {
        assert!(rebar_heap_tuning_for(true, true, Some(true)));
        assert!(!rebar_heap_tuning_for(false, true, Some(true)));
        assert!(!rebar_heap_tuning_for(true, false, Some(true)));
        assert!(!rebar_heap_tuning_for(true, true, Some(false)));
        assert!(!rebar_heap_tuning_for(true, true, None));
    }
}
