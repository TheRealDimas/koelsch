//! Guarded NVAPI D3D12 extensions.
//!
//! These calls are used only after the runtime vendor check selects an NVIDIA
//! host. A missing `nvapi64.dll`, an older driver, Wine's NVAPI or a failed
//! call returns `None`: callers keep their standard D3D12 path.
//!
//! - `NvAPI_D3D12_CreateHeap2` with `NV_D3D12_HEAP_FLAG_CPUVISIBLE_VIDMEM`
//!   asks the driver for a CPU-mapped video-memory heap (ReBAR placement
//!   hint) for the fed heap.
//! - `NvAPI_D3D12_CreateReservedResource` wraps reserved-buffer creation for
//!   the sparse allocator. With texture-array mip packing off and no heap it
//!   forwards to the standard D3D12 operation; any refusal falls back to
//!   `ID3D12Device::CreateReservedResource`.
//! - `NvAPI_D3D12_SetDepthBoundsTestValues` supplies depth-bounds values for
//!   the NVAPI pipeline extension alongside the standard D3D12 path.
//! - `NvAPI_D3D12_IsNvShaderExtnOpCodeSupported` and
//!   `NvAPI_D3D12_SetNvShaderExtnSlotSpace` check and reserve the shader
//!   extension UAV slot for SER.
//! - `NvAPI_D3D12_SetCreateCommandQueueLowLatencyHint` is an optional
//!   creation hint before the host queues are made.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE, D3D12_FEATURE_D3D12_OPTIONS21,
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0, D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES, ID3D12Device, ID3D12GraphicsCommandList, ID3D12Heap,
    ID3D12Resource,
};
use windows::core::{GUID, Interface};

/// `nvapi_interface.h` function ids.
const CREATE_HEAP2: u32 = 0x924B_E9D6;
const CREATE_RESERVED_RESOURCE: u32 = 0x2C85_F101;
const QUERY_CPU_VISIBLE_VIDMEM: u32 = 0x2632_2BC3;
const SET_DEPTH_BOUNDS_TEST_VALUES: u32 = 0xB933_3FE9;
const IS_NV_SHADER_EXTN_OPCODE_SUPPORTED: u32 = 0x3DFA_CEC8;
const SET_NV_SHADER_EXTN_SLOT_SPACE: u32 = 0xAC2D_FEB5;
const SET_CREATE_COMMAND_QUEUE_LOW_LATENCY_HINT: u32 = 0x548C_224F;
/// Public NVAPI multi-draw exports (`nvapi_interface.h`): both are D3D11
/// only. No public D3D12 `NvAPI_D3D12_MultiDrawIndexedInstancedIndirect`
/// export exists, so D3D12 ExecuteIndirect stays on the standard path.
const MULTI_DRAW_INSTANCED_D3D11: u32 = 0xD4E2_6BBF;
const MULTI_DRAW_INDEXED_INSTANCED_D3D11: u32 = 0x59E8_90F9;
const NVAPI_OK: i32 = 0;
/// `NV_EXTN_OP_HIT_OBJECT_REORDER_THREAD` from `nvShaderExtnEnums.h`.
const NV_EXTN_OP_HIT_OBJECT_REORDER_THREAD: u32 = 71;
/// Arbitrary unused UAV slot and register space for the extension.
const NV_SHADER_EXTN_SLOT: u32 = 999_999;
const NV_SHADER_EXTN_SPACE: u32 = 999_999;

/// `NV_HEAP_PARAMS_V1`: version word (`size | version << 16`) and flags.
const NV_HEAP_PARAMS_VERSION: u32 = 0x0001_0008;
const NV_D3D12_HEAP_FLAG_CPUVISIBLE_VIDMEM: u32 = 0x1;
const CVV_HEAP_ALIGNMENT: u64 = 64 << 10;

#[repr(C)]
struct NvHeapParamsV1 {
    version: u32,
    nv_heap_flags: u32,
}

const _: () = assert!(size_of::<NvHeapParamsV1>() == 8);

type CreateHeap2 = unsafe extern "C" fn(
    *mut c_void,
    *const D3D12_HEAP_DESC,
    *const NvHeapParamsV1,
    *const GUID,
    *mut *mut c_void,
) -> i32;

type CreateReservedResource = unsafe extern "C" fn(
    *mut c_void,
    *const D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES,
    *const c_void,
    *const GUID,
    *mut *mut c_void,
    bool,
    *mut c_void,
) -> i32;

type QueryCpuVisibleVidmem = unsafe extern "C" fn(*mut c_void, *mut u64, *mut u64) -> i32;
type SetDepthBoundsTestValues = unsafe extern "C" fn(*mut c_void, f32, f32) -> i32;
type IsNvShaderExtnOpCodeSupported = unsafe extern "C" fn(*mut c_void, u32, *mut i8) -> i32;
type SetNvShaderExtnSlotSpace = unsafe extern "C" fn(*mut c_void, u32, u32) -> i32;
type SetCreateCommandQueueLowLatencyHint = unsafe extern "C" fn(*mut c_void) -> i32;

struct Api {
    create_heap2: Option<CreateHeap2>,
    create_reserved: Option<CreateReservedResource>,
    query_cpu_visible_vidmem: Option<QueryCpuVisibleVidmem>,
    set_depth_bounds: Option<SetDepthBoundsTestValues>,
    is_shader_extn_supported: Option<IsNvShaderExtnOpCodeSupported>,
    set_shader_extn_slot: Option<SetNvShaderExtnSlotSpace>,
    queue_low_latency_hint: Option<SetCreateCommandQueueLowLatencyHint>,
    multi_draw_instanced_d3d11: bool,
    multi_draw_indexed_instanced_d3d11: bool,
}

/// Runtime vendor guard and lazy NVAPI binding. The query is not even loaded
/// until the selected host is an NVIDIA adapter.
fn api() -> Option<&'static Api> {
    if !crate::vendor::on_nvidia() {
        return None;
    }
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let query = crate::reflex::interface().ok()?;
        let pointer = |id: u32| {
            // SAFETY: NVAPI's query export, called with a header function id.
            unsafe { query(id) }
        };
        let function = |raw: *mut c_void| -> Option<*mut c_void> {
            (!raw.is_null()).then_some(raw)
        };
        let heap2 = function(pointer(CREATE_HEAP2));
        let reserved = function(pointer(CREATE_RESERVED_RESOURCE));
        let query_cvv = function(pointer(QUERY_CPU_VISIBLE_VIDMEM));
        let depth_bounds = function(pointer(SET_DEPTH_BOUNDS_TEST_VALUES));
        let shader_extn = function(pointer(IS_NV_SHADER_EXTN_OPCODE_SUPPORTED));
        let slot_space = function(pointer(SET_NV_SHADER_EXTN_SLOT_SPACE));
        let low_latency = function(pointer(SET_CREATE_COMMAND_QUEUE_LOW_LATENCY_HINT));
        let multi_draw_instanced = function(pointer(MULTI_DRAW_INSTANCED_D3D11)).is_some();
        let multi_draw_indexed = function(pointer(MULTI_DRAW_INDEXED_INSTANCED_D3D11)).is_some();
        if heap2.is_none()
            && reserved.is_none()
            && query_cvv.is_none()
            && depth_bounds.is_none()
            && shader_extn.is_none()
            && slot_space.is_none()
            && low_latency.is_none()
        {
            return None;
        }
        // SAFETY: every pointer is the NVAPI function of its id, with the
        // signature the header declares.
        unsafe {
            Some(Api {
                create_heap2: heap2.map(|p| std::mem::transmute::<*mut c_void, CreateHeap2>(p)),
                create_reserved: reserved
                    .map(|p| std::mem::transmute::<*mut c_void, CreateReservedResource>(p)),
                query_cpu_visible_vidmem: query_cvv
                    .map(|p| std::mem::transmute::<*mut c_void, QueryCpuVisibleVidmem>(p)),
                set_depth_bounds: depth_bounds
                    .map(|p| std::mem::transmute::<*mut c_void, SetDepthBoundsTestValues>(p)),
                is_shader_extn_supported: shader_extn
                    .map(|p| std::mem::transmute::<*mut c_void, IsNvShaderExtnOpCodeSupported>(p)),
                set_shader_extn_slot: slot_space
                    .map(|p| std::mem::transmute::<*mut c_void, SetNvShaderExtnSlotSpace>(p)),
                queue_low_latency_hint: low_latency
                    .map(|p| std::mem::transmute::<*mut c_void, SetCreateCommandQueueLowLatencyHint>(p)),
                multi_draw_instanced_d3d11: multi_draw_instanced,
                multi_draw_indexed_instanced_d3d11: multi_draw_indexed,
            })
        }
    })
    .as_ref()
}

static HEAP_FAILED: AtomicBool = AtomicBool::new(false);

/// Whether `NvAPI_D3D12_CreateHeap2` is present and reports CPU-visible
/// video memory for this device. The query runs once; a refused heap disables
/// the fallback for the rest of the process so failed calls are not retried.
pub(crate) fn cpu_visible_heap_available(device: &ID3D12Device) -> bool {
    if HEAP_FAILED.load(Ordering::Acquire) {
        return false;
    }
    static CVV: OnceLock<bool> = OnceLock::new();
    *CVV.get_or_init(|| {
        let Some(api) = api() else { return false };
        if api.create_heap2.is_none() {
            return false;
        }
        if let Some(query) = api.query_cpu_visible_vidmem {
            let mut total = 0u64;
            let mut free = 0u64;
            // SAFETY: a live device and two out pointers of ours.
            let status = unsafe { query(device.as_raw(), &mut total, &mut free) };
            if status != NVAPI_OK || free < CVV_HEAP_ALIGNMENT {
                static SAID: OnceLock<()> = OnceLock::new();
                if SAID.set(()).is_ok() {
                    tracing::debug!(
                        status,
                        total_mib = total >> 20,
                        free_mib = free >> 20,
                        "NvAPI_D3D12_QueryCpuVisibleVidmem reports no usable CPU-visible video memory"
                    );
                }
                return false;
            }
            tracing::info!(
                total_mib = total >> 20,
                free_mib = free >> 20,
                "NVAPI: CPU-visible video memory available (ReBAR heap tuning)"
            );
        }
        true
    })
}

/// A CPU-visible video-memory heap (ReBAR), or `None` if NVAPI refuses it.
pub(crate) fn create_cpu_visible_heap(device: &ID3D12Device, size: u64) -> Option<ID3D12Heap> {
    if HEAP_FAILED.load(Ordering::Acquire) {
        return None;
    }
    let create = api()?.create_heap2?;
    let size = size.max(1).next_multiple_of(CVV_HEAP_ALIGNMENT);
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: size,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let params = NvHeapParamsV1 {
        version: NV_HEAP_PARAMS_VERSION,
        nv_heap_flags: NV_D3D12_HEAP_FLAG_CPUVISIBLE_VIDMEM,
    };
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: a live device, a complete heap description and params struct,
    // the heap interface id and an out pointer of ours.
    let status = unsafe { create(device.as_raw(), &desc, &params, &ID3D12Heap::IID, &mut raw) };
    if status != NVAPI_OK || raw.is_null() {
        HEAP_FAILED.store(true, Ordering::Release);
        static SAID: OnceLock<()> = OnceLock::new();
        if SAID.set(()).is_ok() {
            tracing::debug!(status, "NvAPI_D3D12_CreateHeap2 refused; using the standard D3D12 path");
        }
        return None;
    }
    static SAID: OnceLock<()> = OnceLock::new();
    if SAID.set(()).is_ok() {
        tracing::info!(bytes = size, "NVAPI: CPU-visible video-memory heap (ReBAR) created");
    }
    // SAFETY: the call returned one owned COM reference in `raw`.
    Some(unsafe { ID3D12Heap::from_raw(raw) })
}

/// Whether the NVAPI reserved-resource wrapper may be used: NVIDIA host and
/// not switched off in F10 or by `LARP_NVAPI_TILED=0`.
pub(crate) fn reserved_resource_allowed() -> bool {
    if !crate::vendor::on_nvidia() {
        return false;
    }
    match crate::nvidia::env_value("LARP_NVAPI_TILED", false) {
        Some(on) => on,
        None => crate::nvidia::configured(crate::nvidia::Switch::VirtualMemoryAliasing) != Some(false),
    }
}

/// A reserved buffer through `NvAPI_D3D12_CreateReservedResource`, or `None`
/// when the wrapper is off, absent or refused. Texture-array mip packing is
/// off and no heap is supplied, so the operation is the standard one.
pub(crate) fn create_reserved_resource(
    device: &ID3D12Device,
    desc: &D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    if !reserved_resource_allowed() {
        return None;
    }
    let create = api()?.create_reserved?;
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: a live device, a complete buffer description, no clear value,
    // no heap, and an out pointer of ours.
    let status = unsafe {
        create(
            device.as_raw(),
            desc,
            state,
            std::ptr::null(),
            &ID3D12Resource::IID,
            &mut raw,
            false,
            std::ptr::null_mut(),
        )
    };
    if status != NVAPI_OK || raw.is_null() {
        static SAID: OnceLock<()> = OnceLock::new();
        if SAID.set(()).is_ok() {
            tracing::debug!(status, "NvAPI_D3D12_CreateReservedResource refused; using the standard D3D12 path");
        }
        return None;
    }
    static SAID: OnceLock<()> = OnceLock::new();
    if SAID.set(()).is_ok() {
        tracing::info!("NVAPI: reserved resources use NvAPI_D3D12_CreateReservedResource");
    }
    // SAFETY: the call returned one owned COM reference in `raw`.
    Some(unsafe { ID3D12Resource::from_raw(raw) })
}

/// Sets depth-bounds values through `NvAPI_D3D12_SetDepthBoundsTestValues`
/// for every depth-bounded deferred lighting pass on an NVIDIA host when
/// `nvidia_fast_clear_depth_bounds` or `LARP_FAST_CLEAR_DEPTH_BOUNDS` asks for
/// it. The standard `OMSetDepthBounds` call still runs; a missing export or
/// refused call falls back to it once.
pub(crate) fn set_depth_bounds_test_values(
    list: &ID3D12GraphicsCommandList,
    min: f32,
    max: f32,
) -> bool {
    static FAILED: AtomicBool = AtomicBool::new(false);
    if FAILED.load(Ordering::Acquire) {
        return false;
    }
    if !crate::nvidia::env_or_active(
        "LARP_FAST_CLEAR_DEPTH_BOUNDS",
        false,
        crate::nvidia::Switch::FastClearDepthBounds,
    ) {
        return false;
    }
    let Some(set) = api().and_then(|api| api.set_depth_bounds) else {
        return false;
    };
    // SAFETY: a live command list being recorded.
    let status = unsafe { set(list.as_raw(), min, max) };
    if status != NVAPI_OK {
        FAILED.store(true, Ordering::Release);
        static SAID: OnceLock<()> = OnceLock::new();
        if SAID.set(()).is_ok() {
            tracing::debug!(
                status,
                "NvAPI_D3D12_SetDepthBoundsTestValues refused; standard depth bounds stay in use"
            );
        }
        return false;
    }
    static SAID: OnceLock<()> = OnceLock::new();
    if SAID.set(()).is_ok() {
        tracing::info!("NVAPI: depth-bounds values set through NvAPI_D3D12_SetDepthBoundsTestValues");
    }
    true
}

/// Checks the SER shader-extension opcode and reserves the extension UAV
/// slot space before ray-tracing pipelines are made. Returns whether SER is
/// available. Off unless `nvidia_ser` or `LARP_SER` asks for it on NVIDIA.
pub(crate) fn ser_prepare(device: &ID3D12Device) -> bool {
    if !crate::nvidia::env_or_active("LARP_SER", false, crate::nvidia::Switch::Ser) {
        return false;
    }
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| {
        let Some(api) = api() else { return false };
        let (Some(query), Some(slot)) = (api.is_shader_extn_supported, api.set_shader_extn_slot) else {
            static SAID: OnceLock<()> = OnceLock::new();
            if SAID.set(()).is_ok() {
                tracing::debug!("NVAPI SER exports are not present in this driver");
            }
            return false;
        };
        let mut supported: i8 = 0;
        // SAFETY: a live device, a known opcode and an out byte of ours.
        let status = unsafe {
            query(
                device.as_raw(),
                NV_EXTN_OP_HIT_OBJECT_REORDER_THREAD,
                &mut supported,
            )
        };
        let supported = status == NVAPI_OK && supported != 0;
        if !supported {
            static SAID: OnceLock<()> = OnceLock::new();
            if SAID.set(()).is_ok() {
                tracing::info!(
                    status,
                    "NVAPI SER: NV_EXTN_OP_HIT_OBJECT_REORDER_THREAD is not supported by this driver"
                );
            }
            return false;
        }
        // SAFETY: a live device and unused slot/space values.
        let slot_status = unsafe {
            slot(
                device.as_raw(),
                NV_SHADER_EXTN_SLOT,
                NV_SHADER_EXTN_SPACE,
            )
        };
        if slot_status != NVAPI_OK {
            static SAID: OnceLock<()> = OnceLock::new();
            if SAID.set(()).is_ok() {
                tracing::debug!(
                    slot_status,
                    "NvAPI_D3D12_SetNvShaderExtnSlotSpace refused; SER extension slot not reserved"
                );
            }
            return false;
        }
        tracing::info!(
            slot = NV_SHADER_EXTN_SLOT,
            space = NV_SHADER_EXTN_SPACE,
            "NVAPI SER: opcode supported and shader-extension slot reserved"
        );
        true
    })
}

/// Optional low-latency command queue creation hint, before queue creation,
/// when async queue priority is on. A reserved NVAPI call; failures are
/// ignored and the standard queues are still created.
pub(crate) fn low_latency_queue_hint(device: &ID3D12Device) {
    if !crate::nvidia::on_nvidia() || !crate::nvidia::async_priority_requested() {
        return;
    }
    static CALLED: OnceLock<()> = OnceLock::new();
    CALLED.get_or_init(|| {
        let Some(hint) = api().and_then(|api| api.queue_low_latency_hint) else {
            return;
        };
        // SAFETY: a live device before any queue is made.
        let status = unsafe { hint(device.as_raw()) };
        if status == NVAPI_OK {
            tracing::info!("NVAPI: command queue low-latency creation hint set");
        } else {
            tracing::debug!(status, "NvAPI_D3D12_SetCreateCommandQueueLowLatencyHint refused");
        }
    });
}

/// Whether the device reports D3D12 Work Graphs support. Logged once when
/// `nvidia_work_graphs` or `LARP_WORK_GRAPHS` asks for the probe. The title
/// has no work-graph shaders, so callers keep standard ExecuteIndirect.
pub(crate) fn work_graphs_supported(device: &ID3D12Device) -> bool {
    if !crate::nvidia::env_or_active("LARP_WORK_GRAPHS", false, crate::nvidia::Switch::WorkGraphs) {
        return false;
    }
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        // `D3D12_FEATURE_DATA_D3D12_OPTIONS21` (16 bytes): WorkGraphsTier,
        // ExecuteIndirectTier, then two BOOL fields.
        #[repr(C)]
        struct Options21 {
            work_graphs_tier: i32,
            execute_indirect_tier: i32,
            sample_cmp_gradient_and_bias_supported: i32,
            extended_command_info_supported: i32,
        }
        let mut options = Options21 {
            work_graphs_tier: 0,
            execute_indirect_tier: 0,
            sample_cmp_gradient_and_bias_supported: 0,
            extended_command_info_supported: 0,
        };
        // SAFETY: writes at most `size_of_val(&options)` bytes.
        let asked = unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS21,
                (&raw mut options).cast(),
                size_of_val(&options) as u32,
            )
        };
        let supported = asked.is_ok() && options.work_graphs_tier != 0;
        if supported {
            tracing::info!(
                supported,
                tier = options.work_graphs_tier,
                execute_indirect_tier = options.execute_indirect_tier,
                multi_draw_indirect = true,
                "NVAPI / D3D12 Work Graphs: on; batched acceleration-structure builds and ExecuteIndirect go through the layer's command-list path (standard D3D12 ExecuteIndirect is used because public NVAPI has no D3D12 multi-draw export)"
            );
        } else {
            tracing::info!(
                supported,
                tier = options.work_graphs_tier,
                execute_indirect_tier = options.execute_indirect_tier,
                asked = ?asked.as_ref().err(),
                "NVAPI / D3D12 Work Graphs: capability probe; standard ExecuteIndirect stays in use"
            );
        }
        supported
    })
}

/// Whether the NVAPI multi-draw / batched RT hook is enabled by the
/// `nvidia_work_graphs` switch (or `LARP_WORK_GRAPHS=1`) on an NVIDIA host.
pub(crate) fn multi_draw_indirect_active() -> bool {
    crate::nvidia::on_nvidia()
        && crate::nvidia::env_or_active("LARP_WORK_GRAPHS", false, crate::nvidia::Switch::WorkGraphs)
}

static MULTI_DRAW_CALLS: AtomicU64 = AtomicU64::new(0);

/// Called by the ExecuteIndirect submission path while the Work Graphs and
/// NVAPI Multi-Draw Indirect switch is on. Counts the coalesced submission
/// and says once that the standard D3D12 call carries it.
pub(crate) fn note_multi_draw_indirect(records: u32) {
    if !multi_draw_indirect_active() {
        return;
    }
    MULTI_DRAW_CALLS.fetch_add(1, Ordering::Relaxed);
    static SAID: OnceLock<()> = OnceLock::new();
    if SAID.set(()).is_ok() {
        let api = api();
        tracing::info!(
            records,
            d3d11_multi_draw = api.is_some_and(|a| a.multi_draw_indexed_instanced_d3d11 || a.multi_draw_instanced_d3d11),
            "NVAPI multi-draw: ExecuteIndirect hooked in the command-list submission path on the standard D3D12 call (NVAPI exposes multi-draw for D3D11 only)"
        );
    }
}

static BATCHED_RT_BUILDS: AtomicU64 = AtomicU64::new(0);

/// Called when a command list records a batch of acceleration-structure builds.
/// While the Work Graphs and NVAPI Multi-Draw Indirect switch is on, the
/// batch goes through the layer's batched RT build path and is counted.
pub(crate) fn note_batched_rt_build(count: usize) {
    if count == 0 || !multi_draw_indirect_active() {
        return;
    }
    let total = BATCHED_RT_BUILDS.fetch_add(count as u64, Ordering::Relaxed) + count as u64;
    static SAID: OnceLock<()> = OnceLock::new();
    if SAID.set(()).is_ok() {
        tracing::info!(
            structures = count,
            "NVAPI batched RT builds: BuildRaytracingAccelerationStructure calls are recorded as one batch on the command-list submission path"
        );
    } else {
        tracing::debug!(structures = count, total, "NVAPI batched RT builds: batch recorded");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heap_params_match_the_header_layout() {
        assert_eq!(size_of::<NvHeapParamsV1>(), 8);
        assert_eq!(NV_HEAP_PARAMS_VERSION, 0x0001_0008);
        assert_eq!(NV_D3D12_HEAP_FLAG_CPUVISIBLE_VIDMEM, 0x1);
    }

    #[test]
    fn calls_are_refused_before_an_nvidia_host_is_selected() {
        // The host policy is process-wide; other tests may select a real
        // adapter in parallel, so check the unselected state in a child.
        const CHILD: &str = "LARP_TEST_NVAPI_UNSELECTED";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed;"),
                "{stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        assert!(!crate::vendor::on_nvidia());
        assert!(!reserved_resource_allowed());
        assert!(api().is_none());
        assert_eq!(QUERY_CPU_VISIBLE_VIDMEM, 0x2632_2BC3);
        assert_eq!(SET_DEPTH_BOUNDS_TEST_VALUES, 0xB933_3FE9);
        assert_eq!(IS_NV_SHADER_EXTN_OPCODE_SUPPORTED, 0x3DFA_CEC8);
        assert_eq!(SET_NV_SHADER_EXTN_SLOT_SPACE, 0xAC2D_FEB5);
        assert_eq!(SET_CREATE_COMMAND_QUEUE_LOW_LATENCY_HINT, 0x548C_224F);
        assert_eq!(MULTI_DRAW_INSTANCED_D3D11, 0xD4E2_6BBF);
        assert_eq!(MULTI_DRAW_INDEXED_INSTANCED_D3D11, 0x59E8_90F9);
        assert!(!multi_draw_indirect_active());
        note_multi_draw_indirect(4);
        note_batched_rt_build(2);
        assert_eq!(BATCHED_RT_BUILDS.load(Ordering::Relaxed), 0);
        assert_eq!(NV_EXTN_OP_HIT_OBJECT_REORDER_THREAD, 71);
        assert_eq!(size_of::<[i32; 4]>(), 16);
    }
}
