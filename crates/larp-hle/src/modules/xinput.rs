//! Standard host XInput forwarding (`xinput1_4`, `xinput1_3`, `xinput9_1_0`).
//!
//! New titles and GameInput both see the host's Xbox-compatible pads. The
//! module forwards to the host's own XInput DLL so Windows' standard XInput
//! driver mapping applies without changing the reference title's GameInput
//! path.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{HleExport, HleModule};

const ERROR_DEVICE_NOT_CONNECTED: u32 = 1167;
const XINPUT_DLLS: &[&str] = &[
    "xinput1_4.dll",
    "xinput1_3.dll",
    "xinput1_2.dll",
    "xinput9_1_0.dll",
];
const XINPUT_1X_DLLS: &[&str] = &["xinput1_4.dll", "xinput1_3.dll", "xinput1_2.dll"];
const XINPUT_9_DLLS: &[&str] = &["xinput9_1_0.dll"];

fn resolve(name: &str) -> Option<usize> {
    XINPUT_DLLS
        .iter()
        .find_map(|dll| crate::host::function(dll, name))
}

fn warn_missing(name: &'static str) {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if !WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            symbol = name,
            "xinput: host XInput DLL unavailable; returning disconnected"
        );
    }
}

fn forward_state(name: &'static str, user_index: u32, out: *mut c_void) -> u32 {
    let Some(address) = resolve(name) else {
        warn_missing(name);
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    // SAFETY: host XInput export uses the documented `(DWORD, pointer)`
    // calling convention; `out` is supplied by the title.
    let call: unsafe extern "system" fn(u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(address) };
    // SAFETY: forwarded title call.
    unsafe { call(user_index, out) }
}

fn forward_capabilities(
    name: &'static str,
    user_index: u32,
    flags: u32,
    out: *mut c_void,
) -> u32 {
    let Some(address) = resolve(name) else {
        warn_missing(name);
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    // SAFETY: host export uses the documented `(DWORD, DWORD, pointer)` ABI.
    let call: unsafe extern "system" fn(u32, u32, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(address) };
    // SAFETY: forwarded title call.
    unsafe { call(user_index, flags, out) }
}

pub extern "system" fn XInputGetState(user_index: u32, state: *mut c_void) -> u32 {
    forward_state("XInputGetState", user_index, state)
}

pub extern "system" fn XInputSetState(user_index: u32, vibration: *mut c_void) -> u32 {
    forward_state("XInputSetState", user_index, vibration)
}

pub extern "system" fn XInputGetCapabilities(
    user_index: u32,
    flags: u32,
    capabilities: *mut c_void,
) -> u32 {
    forward_capabilities("XInputGetCapabilities", user_index, flags, capabilities)
}

pub extern "system" fn XInputGetBatteryInformation(
    user_index: u32,
    device_type: u32,
    battery: *mut c_void,
) -> u32 {
    forward_capabilities("XInputGetBatteryInformation", user_index, device_type, battery)
}

pub extern "system" fn XInputGetKeystroke(
    user_index: u32,
    reserved: u32,
    keystroke: *mut c_void,
) -> u32 {
    forward_capabilities("XInputGetKeystroke", user_index, reserved, keystroke)
}

pub extern "system" fn XInputEnable(enable: i32) {
    if let Some(address) = resolve("XInputEnable") {
        // SAFETY: host export takes one BOOL.
        let call: unsafe extern "system" fn(i32) = unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call.
        unsafe { call(enable) };
    }
}

/// Undocumented `XInputGetStateEx` (ordinal 100) export: same state layout
/// with the guide-button bit. Forwards to the host when it exists.
pub extern "system" fn XInputGetStateEx(user_index: u32, state: *mut c_void) -> u32 {
    for dll in ["xinput1_4.dll", "xinput1_3.dll"] {
        if let Some(address) = crate::host::function_ordinal(dll, 100) {
            // SAFETY: host export has the documented `(DWORD, pointer)` ABI.
            let call: unsafe extern "system" fn(u32, *mut c_void) -> u32 =
                unsafe { std::mem::transmute(address) };
            // SAFETY: forwarded title call.
            return unsafe { call(user_index, state) };
        }
    }
    warn_missing("XInputGetStateEx");
    ERROR_DEVICE_NOT_CONNECTED
}

pub extern "system" fn XInputGetDSoundAudioDeviceGuids(
    user_index: u32,
    render_guid: *mut c_void,
    capture_guid: *mut c_void,
) -> u32 {
    let Some(address) = resolve("XInputGetDSoundAudioDeviceGuids") else {
        warn_missing("XInputGetDSoundAudioDeviceGuids");
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    // SAFETY: host export uses the documented three-argument ABI.
    let call: unsafe extern "system" fn(u32, *mut c_void, *mut c_void) -> u32 =
        unsafe { std::mem::transmute(address) };
    // SAFETY: forwarded title call.
    unsafe { call(user_index, render_guid, capture_guid) }
}

pub extern "system" fn XInputGetAudioDeviceIds(
    user_index: u32,
    render_id: *mut u16,
    render_count: *mut u32,
    capture_id: *mut u16,
    capture_count: *mut u32,
) -> u32 {
    let Some(address) = resolve("XInputGetAudioDeviceIds") else {
        warn_missing("XInputGetAudioDeviceIds");
        return ERROR_DEVICE_NOT_CONNECTED;
    };
    // SAFETY: host export uses the documented five-argument ABI.
    let call: unsafe extern "system" fn(
        u32,
        *mut u16,
        *mut u32,
        *mut u16,
        *mut u32,
    ) -> u32 = unsafe { std::mem::transmute(address) };
    // SAFETY: forwarded title call.
    unsafe { call(user_index, render_id, render_count, capture_id, capture_count) }
}

fn named_exports() -> Vec<HleExport> {
    vec![
        crate::hle_export!(XInputGetState),
        crate::hle_export!(XInputSetState),
        crate::hle_export!(XInputGetCapabilities),
        crate::hle_export!(XInputGetBatteryInformation),
        crate::hle_export!(XInputGetKeystroke),
        crate::hle_export!(XInputEnable),
        crate::hle_export!(XInputGetStateEx),
        crate::hle_export!(XInputGetAudioDeviceIds),
        crate::hle_export!(XInputGetDSoundAudioDeviceGuids),
    ]
}

pub(crate) fn module() -> HleModule {
    let mut exports = named_exports();
    // Export ordinals in xinput1_3/xinput1_4 (xinput1_4 adds #10 audio IDs).
    exports.extend([
        HleExport {
            name: "#2",
            address: XInputGetState as *const () as usize,
        },
        HleExport {
            name: "#3",
            address: XInputSetState as *const () as usize,
        },
        HleExport {
            name: "#4",
            address: XInputGetCapabilities as *const () as usize,
        },
        HleExport {
            name: "#5",
            address: XInputEnable as *const () as usize,
        },
        HleExport {
            name: "#6",
            address: XInputGetDSoundAudioDeviceGuids as *const () as usize,
        },
        HleExport {
            name: "#7",
            address: XInputGetBatteryInformation as *const () as usize,
        },
        HleExport {
            name: "#8",
            address: XInputGetKeystroke as *const () as usize,
        },
        HleExport {
            name: "#10",
            address: XInputGetAudioDeviceIds as *const () as usize,
        },
        HleExport {
            name: "#100",
            address: XInputGetStateEx as *const () as usize,
        },
    ]);
    HleModule {
        name: "xinput",
        dlls: XINPUT_1X_DLLS,
        exports,
    }
}

/// Older xinput9_1_0 has a different export ordinal layout.
pub(crate) fn module9() -> HleModule {
    let mut exports = vec![
        crate::hle_export!(XInputGetState),
        crate::hle_export!(XInputSetState),
        crate::hle_export!(XInputGetCapabilities),
        crate::hle_export!(XInputGetDSoundAudioDeviceGuids),
    ];
    exports.extend([
        HleExport {
            name: "#2",
            address: XInputGetCapabilities as *const () as usize,
        },
        HleExport {
            name: "#3",
            address: XInputGetDSoundAudioDeviceGuids as *const () as usize,
        },
        HleExport {
            name: "#4",
            address: XInputGetState as *const () as usize,
        },
        HleExport {
            name: "#5",
            address: XInputSetState as *const () as usize,
        },
    ]);
    HleModule {
        name: "xinput9",
        dlls: XINPUT_9_DLLS,
        exports,
    }
}
