//! AMD Radeon Anti-Lag 2 (`LARP_AMD_ANTILAG2=1`; off by default).
//!
//! The AMD driver (`amdxc64.dll`) exposes `AmdExtD3DCreateInterface`. With
//! `IAmdExtAntiLagApi` it accepts one `APIData_v1` per frame just before the
//! title reads input; the driver then paces the frame queue. The title has no
//! SDK calls, so the layer calls `Update` at the start of the in-game tick on
//! the update thread, the same place Reflex sleeps (`crate::reflex`).
//!
//! Off, the tick costs one atomic load and nothing is loaded. On, the first
//! tick asks the driver for its interface; a missing DLL, a non-AMD driver or
//! a refused interface is logged once and leaves the normal tick untouched.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once, OnceLock, PoisonError};

use windows::core::{GUID, HRESULT, Interface};
use windows::Win32::Graphics::Direct3D12::ID3D12Device;

/// `IAmdExtAntiLagApi` (`44085fbe-e839-40c5-bf38-0ebc5ab4d0a6`).
const IID_ANTI_LAG: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// SDK `APIData_v1`: 32 bytes.
#[repr(C)]
struct ApiDataV1 {
    size: u32,
    version: u32,
    /// [`MODE_ON`] or [`MODE_OFF`].
    mode: u32,
    control: *const u8,
    control_len: u32,
    max_fps: u32,
}
const _: () = {
    assert!(std::mem::size_of::<ApiDataV1>() == 32);
    assert!(std::mem::offset_of!(ApiDataV1, size) == 0);
    assert!(std::mem::offset_of!(ApiDataV1, version) == 4);
    assert!(std::mem::offset_of!(ApiDataV1, mode) == 8);
    assert!(std::mem::offset_of!(ApiDataV1, control) == 16);
    assert!(std::mem::offset_of!(ApiDataV1, control_len) == 24);
    assert!(std::mem::offset_of!(ApiDataV1, max_fps) == 28);
};

/// The SDK's modes (`ffx_antilag2_dx12.h`: 0 quiet, 1 on, 2 off).
const MODE_ON: u32 = 1;
const MODE_OFF: u32 = 2;

impl ApiDataV1 {
    fn mode(mode: u32) -> ApiDataV1 {
        ApiDataV1 {
            size: 32,
            version: 1,
            mode,
            control: std::ptr::null(),
            control_len: 0,
            max_fps: 0,
        }
    }
}

/// `IUnknown` + `Update`.
#[repr(C)]
struct Vtbl {
    _query: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    update: unsafe extern "system" fn(this: *mut c_void, data: *mut c_void) -> HRESULT,
}

struct Api(*mut c_void);
// SAFETY: the driver interface is invoked serially under `GIVING`.
unsafe impl Send for Api {}
// SAFETY: every call is made under `GIVING`.
unsafe impl Sync for Api {}

impl Api {
    fn update(&self, mode: u32) -> HRESULT {
        let mut data = ApiDataV1::mode(mode);
        // SAFETY: live interface returned by AmdExtD3DCreateInterface; its
        // first word is the vtable; `data` lives through the call.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, (&raw mut data).cast())
        }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: `Api` owns the reference returned by the factory.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).release)(self.0);
        }
    }
}

/// The mode last given to the driver ([`MODE_ON`] or [`MODE_OFF`]),
/// [`NONE`] before the first tick that could give one.
static GIVEN: AtomicU32 = AtomicU32::new(NONE);
const NONE: u32 = u32::MAX;
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Serializes the driver's calls (the SDK's are not to overlap).
static GIVING: Mutex<()> = Mutex::new(());
/// The driver interface, made on the first successful lookup. Looked for
/// only while the launcher's switch is on; a failed lookup is retried after
/// a short interval so a transient startup failure can recover.
static API: OnceLock<Api> = OnceLock::new();
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);
static TICKS: AtomicU64 = AtomicU64::new(0);
static NEXT_TRY: AtomicU64 = AtomicU64::new(0);
const RETRY_TICKS: u64 = 300;

/// Whether the launcher switch asks for Anti-Lag 2 at this tick. The pure
/// rule is also used by tests.
pub fn should_run(enabled: bool) -> bool {
    enabled
}

fn wanted() -> bool {
    should_run(crate::amd::antilag2_enabled())
}

fn create(device: &ID3D12Device) -> Result<Api, String> {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    type Create = unsafe extern "system" fn(
        outer: *mut c_void,
        riid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT;
    // SAFETY: queries the already-loaded AMD D3D12 user-mode driver DLL.
    let module = unsafe { GetModuleHandleA(s!("amdxc64.dll")) }
        .map_err(|_| "amdxc64.dll not loaded".to_owned())?;
    // SAFETY: resolves the documented AMD extension factory export.
    let proc = unsafe { GetProcAddress(module, s!("AmdExtD3DCreateInterface")) }
        .ok_or_else(|| "driver does not export AmdExtD3DCreateInterface".to_owned())?;
    // SAFETY: matches the AMD Anti-Lag 2 SDK factory signature.
    let create_fn: Create = unsafe { std::mem::transmute(proc) };
    let mut out = std::ptr::null_mut();
    // SAFETY: host D3D12 device as outer IUnknown; `out` is stack storage.
    let hr = unsafe { create_fn(device.as_raw(), &IID_ANTI_LAG, &mut out) };
    if hr.is_err() || out.is_null() {
        return Err(format!("driver returned no IAmdExtAntiLagApi ({hr:?})"));
    }
    Ok(Api(out))
}

fn retry_due(tick: u64, next_try: u64) -> bool {
    tick >= next_try
}

fn api() -> Option<&'static Api> {
    if let Some(api) = API.get() {
        return Some(api);
    }
    let tick = TICKS.fetch_add(1, Relaxed);
    if !retry_due(tick, NEXT_TRY.load(Relaxed)) {
        return None;
    }
    let made = match crate::host::host() {
        Some(host) => create(&host.device),
        None => Err("no host device".to_owned()),
    };
    match made {
        Ok(api) => {
            UNAVAILABLE.store(false, Relaxed);
            let _ = API.set(api);
            if API.get().is_some() {
                static SAID: Once = Once::new();
                SAID.call_once(|| tracing::info!("AMD Anti-Lag 2: driver interface ready"));
            }
            API.get()
        }
        Err(why) => {
            NEXT_TRY.store(tick.saturating_add(RETRY_TICKS), Relaxed);
            UNAVAILABLE.store(true, Relaxed);
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                tracing::info!(%why, "AMD Anti-Lag 2 requested but unavailable; will retry")
            });
            None
        }
    }
}

/// One game tick's start, on the title's update thread, before the tick
/// reads input. With the launcher switch on, the driver's `Update` runs
/// every tick; turning the switch off (or never setting it) costs one atomic
/// load and at most one driver call to disable the mode.
pub fn tick_start() {
    let wanted = wanted();
    if !wanted && GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    let mode = if wanted { MODE_ON } else { MODE_OFF };
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    if !wanted && GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    let Some(api) = api() else {
        if !wanted {
            GIVEN.store(mode, Relaxed);
        }
        return;
    };
    UNAVAILABLE.store(false, Relaxed);
    let hr = api.update(mode);
    if hr.is_err() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(?hr, wanted, "AMD Anti-Lag 2: the driver refused a tick's update (said once)");
        });
        return;
    }
    let was = GIVEN.swap(mode, Relaxed);
    let active = wanted && ACTIVE.swap(true, Relaxed) == false;
    if active {
        tracing::info!("AMD Anti-Lag 2 on");
    } else if !wanted && was == MODE_ON {
        ACTIVE.store(false, Relaxed);
        tracing::info!("AMD Anti-Lag 2 off");
    }
}

/// Short status for logs and tests.
pub fn status() -> &'static str {
    if !wanted() {
        "off"
    } else if ACTIVE.load(Relaxed) {
        "on"
    } else if API.get().is_none() && UNAVAILABLE.load(Relaxed) {
        "unavailable"
    } else {
        "armed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antilag2_switch_layout_and_retry_schedule() {
        assert!(!should_run(false));
        assert!(should_run(true));
        assert_eq!(size_of::<ApiDataV1>(), 32);
        assert_eq!(ApiDataV1::mode(MODE_ON).mode, MODE_ON);
        assert_eq!(ApiDataV1::mode(MODE_OFF).mode, MODE_OFF);
        assert!(!retry_due(0, RETRY_TICKS));
        assert!(!retry_due(RETRY_TICKS - 1, RETRY_TICKS));
        assert!(retry_due(RETRY_TICKS, RETRY_TICKS));
    }
}
