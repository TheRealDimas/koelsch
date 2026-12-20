//! General-profile D3D12 and Agility SDK entry points.
//!
//! Only consulted while the running title's profile is General. Engines
//! built for PC D3D12/Agility (Unreal Engine 5, Frostbite, Unity, custom)
//! import `d3d12.dll`/`D3D12Core.dll` and use the standard
//! `D3D12CreateDevice` calling convention instead of `D3D12XboxCreateDevice`.
//! Every entry routes to the same emulated console device, enhanced barrier
//! translation, tile/ESRAM aliasing, ExecuteIndirect, async compute queues
//! and dynamic descriptor indexing used by the reference title.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use larp_gpu::device;
use larp_gpu::object::{HRESULT, Iid, Object};

use crate::{HleExport, HleModule};

const S_OK: HRESULT = 0;
const E_NOTIMPL: HRESULT = 0x8000_4001_u32 as i32;
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
/// What Windows D3D12 returns when the optional debug layer is not installed.
const SDK_COMPONENT_MISSING: HRESULT = 0x887A_002D_u32 as i32;

fn warn_once(symbol: &'static str, detail: &'static str) {
    static WARNED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut warned = WARNED.lock().unwrap_or_else(|e| e.into_inner());
    if !warned.contains(&symbol) {
        warned.push(symbol);
        tracing::warn!(symbol, "{detail}");
    }
}

fn clear_out(out: *mut *mut c_void) {
    if !out.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { out.write(std::ptr::null_mut()) };
    }
}

extern "system" fn create_device(
    adapter: *const c_void,
    minimum_feature_level: u32,
    iid: *const Iid,
    out: *mut *const Object,
) -> HRESULT {
    super::d3d12x::prepare_gpu();
    device::create_standard(adapter, minimum_feature_level, iid, out)
}

extern "system" fn xbox_create_device(
    adapter: *const c_void,
    parameters: *const u32,
    iid: *const Iid,
    out: *mut *const Object,
) -> HRESULT {
    super::d3d12x::prepare_gpu();
    device::create(adapter, parameters, iid, out)
}

extern "system" fn get_debug_interface(iid: *const Iid, out: *mut *mut c_void) -> HRESULT {
    if iid.is_null() {
        return E_INVALIDARG;
    }
    clear_out(out);
    warn_once(
        "D3D12GetDebugInterface",
        "general D3D12: debug layer is unavailable; returning SDK_COMPONENT_MISSING",
    );
    SDK_COMPONENT_MISSING
}

extern "system" fn get_interface(
    _class_id: *const Iid,
    iid: *const Iid,
    out: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() {
        return E_INVALIDARG;
    }
    clear_out(out);
    warn_once(
        "D3D12GetInterface",
        "general D3D12/Agility: D3D12GetInterface object unavailable; returning E_NOINTERFACE",
    );
    E_NOINTERFACE
}

extern "system" fn enable_experimental_features(
    count: u32,
    _feature_ids: *const Iid,
    _configurations: *const c_void,
    _configuration_sizes: *mut u32,
) -> HRESULT {
    if count == 0 {
        return S_OK;
    }
    warn_once(
        "D3D12EnableExperimentalFeatures",
        "general D3D12: experimental features not enabled; returning E_NOTIMPL",
    );
    E_NOTIMPL
}

extern "system" fn core_create_layered_device(
    _unknown: *const c_void,
    _size: u32,
    _iid: *const Iid,
    out: *mut *mut c_void,
) -> HRESULT {
    clear_out(out);
    E_NOTIMPL
}

extern "system" fn core_get_layered_device_size(_desc: *const c_void) -> usize {
    0
}

extern "system" fn core_register_layers() -> HRESULT {
    S_OK
}

fn build_module() -> HleModule {
    HleModule {
        name: "d3d12_general",
        dlls: &[
            "d3d12.dll",
            "d3d12core.dll",
            "d3d12_xs.dll",
            "d3d12sdklayers.dll",
        ],
        exports: vec![
            HleExport {
                name: "D3D12CreateDevice",
                address: create_device as *const () as usize,
            },
            HleExport {
                name: "D3D12XboxCreateDevice",
                address: xbox_create_device as *const () as usize,
            },
            HleExport {
                name: "D3D12ConfigureVirtualMemoryX",
                address: device::configure_virtual_memory as *const () as usize,
            },
            HleExport {
                name: "D3D12SerializeRootSignature",
                address: larp_gpu::root::serialize as *const () as usize,
            },
            HleExport {
                name: "D3D12SerializeVersionedRootSignature",
                address: larp_gpu::root::serialize_versioned as *const () as usize,
            },
            HleExport {
                name: "D3D12CreateRootSignatureDeserializer",
                address: larp_gpu::root::create_deserializer as *const () as usize,
            },
            HleExport {
                name: "D3D12GetDebugInterface",
                address: get_debug_interface as *const () as usize,
            },
            HleExport {
                name: "D3D12GetInterface",
                address: get_interface as *const () as usize,
            },
            HleExport {
                name: "D3D12EnableExperimentalFeatures",
                address: enable_experimental_features as *const () as usize,
            },
            HleExport {
                name: "D3D12CoreCreateLayeredDevice",
                address: core_create_layered_device as *const () as usize,
            },
            HleExport {
                name: "D3D12CoreGetLayeredDeviceSize",
                address: core_get_layered_device_size as *const () as usize,
            },
            HleExport {
                name: "D3D12CoreRegisterLayers",
                address: core_register_layers as *const () as usize,
            },
            // A data import: the title reads the id at this address.
            HleExport {
                name: "IID_ID3D12Device",
                address: (&raw const device::IID) as usize,
            },
        ],
    }
}

fn module() -> &'static HleModule {
    static MODULE: OnceLock<HleModule> = OnceLock::new();
    MODULE.get_or_init(build_module)
}

/// Looks up a general-profile D3D12/Agility export without registering it in
/// the global registry, so reference titles cannot resolve through it.
pub(crate) fn lookup(dll: &str, symbol: &str) -> Option<usize> {
    let module = module();
    if !module.serves(dll) {
        return None;
    }
    module
        .exports
        .iter()
        .find(|export| export.name == symbol)
        .map(|export| export.address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn general_d3d12_and_agility_exports_are_not_in_the_reference_registry() {
        for (dll, symbol) in [
            ("d3d12.dll", "D3D12CreateDevice"),
            ("d3d12.dll", "D3D12SerializeRootSignature"),
            ("D3D12Core.dll", "D3D12GetInterface"),
            ("D3D12Core.dll", "D3D12CoreCreateLayeredDevice"),
            ("d3d12_xs.dll", "D3D12CreateDevice"),
        ] {
            assert!(lookup(dll, symbol).is_some(), "general lookup missed {dll}!{symbol}");
            assert!(
                crate::registry::lookup(dll, symbol).is_none(),
                "reference registry must not expose general-only {dll}!{symbol}"
            );
        }
        assert!(lookup("d3d12_xs.dll", "D3D12XboxCreateDevice").is_some());
        assert!(crate::registry::lookup("d3d12_xs.dll", "D3D12XboxCreateDevice").is_some());
        assert!(lookup("dxgi.dll", "D3D12CreateDevice").is_none());
    }
}
