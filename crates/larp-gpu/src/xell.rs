//! Intel Xe Low Latency (XeLL) standalone pacer.
//!
//! `LARP_XELL` integration inside XeSS frame generation lives in
//! [`crate::xefg`], whose proxy swap chain owns XeLL. This module drives
//! Intel's `libxell.dll` directly for runs that do not use XeSS frame
//! generation, so the launcher's XeLL switch has an effect on its own:
//!
//! - creates a D3D12 XeLL context beside the host device and enables its
//!   low-latency sleep mode when the Intel Arc XeLL switch is on;
//! - feeds the frame's simulation, render-submit and present markers from
//!   the title's tick hooks and the host's present path;
//! - sleeps once per frame before the simulation starts, as Intel's XeLL
//!   guide asks (with a fallback at presentation for loading screens that do
//!   not run an in-game simulation tick).
//!
//! The library is loaded on demand from `LARP_XESS_PATH` (beside the XeSS
//! runtimes), `xess\` beside the executable, or the executable's folder. A
//! missing library leaves plain presentation untouched and warns once.

use std::ffi::{CStr, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::Interface;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
};

type Handle = *mut c_void;

const LIBRARY: &str = "libxell.dll";
const SUCCESS: i32 = 0;
const XELL_SIMULATION_START: u32 = 0;
const XELL_SIMULATION_END: u32 = 1;
const XELL_RENDERSUBMIT_START: u32 = 2;
const XELL_RENDERSUBMIT_END: u32 = 3;
const XELL_PRESENT_START: u32 = 4;
const XELL_PRESENT_END: u32 = 5;

/// `xell_sleep_params_t`: `minimumIntervalUs`, then bit 0 `bLowLatencyMode`
/// and bit 1 `bLowLatencyBoost` in the same 32-bit word.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SleepParams {
    minimum_interval_us: u32,
    bits: u32,
}

/// `xell_version_t` from `xell.h`.
#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    reserved: u16,
}

#[derive(Clone, Copy)]
struct Api {
    create: unsafe extern "C" fn(*mut c_void, *mut Handle) -> i32,
    destroy: unsafe extern "C" fn(Handle) -> i32,
    set_sleep_mode: unsafe extern "C" fn(Handle, *const SleepParams) -> i32,
    sleep: unsafe extern "C" fn(Handle, u32) -> i32,
    marker: unsafe extern "C" fn(Handle, u32, u32) -> i32,
    get_version: Option<unsafe extern "C" fn(*mut Version) -> i32>,
}

struct Context {
    api: Api,
    handle: Handle,
    state: State,
}

// SAFETY: the handle belongs to this process and every call is serialized by
// the context mutex.
unsafe impl Send for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: a live context created by `xellD3D12CreateContext`.
        unsafe { (self.api.destroy)(self.handle) };
    }
}

/// The frame markers already sent for the current frame id. Pure so the
/// order and once-per-frame rules are testable without Intel's library.
#[derive(Default)]
struct State {
    id: u32,
    slept: Option<u32>,
    sim_started: Option<u32>,
    sim_ended: Option<u32>,
    render_started: Option<u32>,
    render_ended: Option<u32>,
    present_started: Option<u32>,
    presenting: bool,
}

impl State {
    fn claim_sleep(&mut self) -> bool {
        self.slept.replace(self.id) != Some(self.id)
    }

    /// The current frame needs simulation-start work: returns whether XeLL
    /// should sleep first and whether the marker still has to be sent.
    fn begin_simulation(&mut self) -> (bool, bool) {
        let sleep = self.claim_sleep();
        let marker = self.sim_started != Some(self.id);
        if marker {
            self.sim_started = Some(self.id);
        }
        (sleep, marker)
    }

    fn end_simulation(&mut self) -> bool {
        if self.sim_ended == Some(self.id) {
            false
        } else {
            self.sim_ended = Some(self.id);
            true
        }
    }

    /// Returns `(sleep, simulation_start, simulation_end, render_start)`:
    /// the render-submit phase opens once per frame id.
    fn begin_render(&mut self) -> (bool, bool, bool, bool) {
        let (sleep, sim_start) = self.begin_simulation();
        let sim_end = self.end_simulation();
        let render_start = self.render_started != Some(self.id);
        if render_start {
            self.render_started = Some(self.id);
        }
        (sleep, sim_start, sim_end, render_start)
    }

    /// Returns `(sleep, simulation_start, simulation_end, render_start,
    /// render_end, present_start)`. Render markers and present-start are
    /// tracked separately so a present attempt that falls through to the
    /// host's direct present does not repeat render-start or render-end and
    /// still sends `PRESENT_START` immediately before the actual present.
    fn begin_present(&mut self) -> (bool, bool, bool, bool, bool, bool) {
        let (sleep, sim_start, sim_end, render_start) = self.begin_render();
        let render_end = self.render_ended != Some(self.id);
        if render_end {
            self.render_ended = Some(self.id);
        }
        let present = self.present_started != Some(self.id);
        if present {
            self.present_started = Some(self.id);
        }
        self.presenting = true;
        (sleep, sim_start, sim_end, render_start, render_end, present)
    }

    fn end_present(&mut self) {
        if self.presenting {
            self.presenting = false;
            self.id = self.id.wrapping_add(1);
            self.slept = None;
            self.sim_started = None;
            self.sim_ended = None;
            self.render_started = None;
            self.render_ended = None;
            self.present_started = None;
        }
    }

    fn cancel_present(&mut self) {
        self.presenting = false;
        // No present happened: the next attempt must send PRESENT_START at
        // the real present. The render markers stay sent once for this id.
        self.present_started = None;
    }
}

static API: std::sync::OnceLock<Result<Api, String>> = std::sync::OnceLock::new();
static CONTEXT: Mutex<Option<Context>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static WARNED: AtomicBool = AtomicBool::new(false);

fn resolve_dir() -> Result<std::path::PathBuf, String> {
    if let Ok(path) = std::env::var("LARP_XESS_PATH") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Ok(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        for candidate in [parent.join("xess"), parent.to_path_buf()] {
            if candidate.join(LIBRARY).is_file() {
                return Ok(candidate);
            }
        }
    }
    Err("LARP_XESS_PATH unset and libxell.dll not found beside the executable or in xess\\".to_owned())
}

fn load() -> Result<Api, String> {
    let dir = resolve_dir()?;
    let path = format!(
        "{}\\{}",
        dir.to_string_lossy().trim_end_matches(['\\', '/']),
        LIBRARY
    );
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: a terminated path; the module stays loaded for the lifetime of
    // the process because the API pointers below are called later.
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
    if module.is_null() {
        return Err(format!("{LIBRARY} at {path} did not load"));
    }
    let find = |name: &CStr| -> Result<usize, String> {
        // SAFETY: a loaded module and a terminated export name.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as usize)
            .ok_or_else(|| format!("no {} in {LIBRARY}", name.to_string_lossy()))
    };
    macro_rules! f {
        ($name:expr) => {
            // SAFETY: the export has the C signature documented in xell.h.
            unsafe { std::mem::transmute::<usize, _>(find($name)?) }
        };
    }
    let get_version = find(c"xellGetVersion")
        .ok()
        // SAFETY: the export has the signature documented in xell.h.
        .map(|f| unsafe { std::mem::transmute::<usize, _>(f) });
    Ok(Api {
        create: f!(c"xellD3D12CreateContext"),
        destroy: f!(c"xellDestroyContext"),
        set_sleep_mode: f!(c"xellSetSleepMode"),
        sleep: f!(c"xellSleep"),
        marker: f!(c"xellAddMarkerData"),
        get_version,
    })
}

fn api() -> Option<&'static Api> {
    match API.get_or_init(load) {
        Ok(api) => Some(api),
        Err(why) => {
            if !WARNED.swap(true, Relaxed) {
                tracing::warn!(why, "Intel XeLL: not loaded; presents keep their normal pacing");
            }
            None
        }
    }
}

fn call_marker(api: &Api, handle: Handle, id: u32, marker: u32) {
    // SAFETY: a live XeLL context and a marker from xell.h.
    let code = unsafe { (api.marker)(handle, id, marker) };
    if code != SUCCESS {
        tracing::debug!(code, marker, "XeLL marker rejected");
    }
}

fn call_sleep(api: &Api, handle: Handle, id: u32) {
    // SAFETY: a live XeLL context and the current frame id.
    let code = unsafe { (api.sleep)(handle, id) };
    if code != SUCCESS {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!(code, id, "XeLL sleep failed");
        }
    }
}

fn with_context(f: impl FnOnce(&mut Context)) {
    if !ACTIVE.load(Relaxed) {
        return;
    }
    if let Some(context) = CONTEXT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        f(context);
    }
}

/// Creates the standalone XeLL context for `device` when the Intel Arc XeLL
/// switch is on. Does nothing when XeSS frame generation owns XeLL (callers
/// skip this path then), when the switch is off, or when the library or the
/// GPU cannot create a context.
pub(crate) fn prepare(device: &ID3D12Device) {
    if !crate::intel::xell_requested() || ACTIVE.load(Relaxed) {
        return;
    }
    let Some(api) = api() else { return };
    let mut slot = CONTEXT.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        ACTIVE.store(true, Relaxed);
        return;
    }
    let mut handle: Handle = std::ptr::null_mut();
    // SAFETY: a live D3D12 device and room for the context handle.
    let created = unsafe { (api.create)(device.as_raw(), &mut handle) };
    if created != SUCCESS || handle.is_null() {
        if !WARNED.swap(true, Relaxed) {
            tracing::warn!(code = created, "Intel XeLL: no context on this device; presents keep normal pacing");
        }
        return;
    }
    let context = Context {
        api: *api,
        handle,
        state: State::default(),
    };
    let params = SleepParams {
        minimum_interval_us: 0,
        bits: 1, // bLowLatencyMode
    };
    // SAFETY: a live context and initialized parameters.
    let mode = unsafe { (context.api.set_sleep_mode)(context.handle, &params) };
    if mode != SUCCESS {
        tracing::warn!(code = mode, "Intel XeLL: sleep mode was refused");
        // Drop destroys the context.
        return;
    }
    let version = api.get_version.map(|get| {
        let mut version = Version::default();
        // SAFETY: room for the answer.
        let code = unsafe { get(&mut version) };
        (code == SUCCESS).then(|| format!("{}.{}.{}", version.major, version.minor, version.patch))
    }).flatten();
    *slot = Some(context);
    ACTIVE.store(true, Relaxed);
    tracing::info!(
        version = version.as_deref().unwrap_or("?"),
        "Intel XeLL: low-latency pacer active"
    );
}

/// Whether a standalone XeLL context is active.
pub(crate) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// The simulation/input poll begins: sleep until the frame's slot and send
/// the simulation-start marker once per frame id.
pub fn tick_begin() {
    with_context(|context| {
        let (sleep, marker) = context.state.begin_simulation();
        if sleep {
            call_sleep(&context.api, context.handle, context.state.id);
        }
        if marker {
            call_marker(&context.api, context.handle, context.state.id, XELL_SIMULATION_START);
        }
    });
}

/// The simulation/input poll ends: simulation-end marker once per frame id.
pub fn tick_end() {
    with_context(|context| {
        if context.state.end_simulation() {
            let id = context.state.id;
            call_marker(&context.api, context.handle, id, XELL_SIMULATION_END);
        }
    });
}

/// The host starts assembling/submitting the presentable frame: note the
/// render-submit start once per frame id, filling in missing simulation
/// markers (loading screens present without an in-game tick) and sleeping
/// if the tick hooks did not run.
pub(crate) fn begin_render_submit() {
    with_context(|context| {
        let (sleep, sim_start, sim_end, render_start) = context.state.begin_render();
        let id = context.state.id;
        if sleep {
            call_sleep(&context.api, context.handle, id);
        }
        if sim_start {
            call_marker(&context.api, context.handle, id, XELL_SIMULATION_START);
        }
        if sim_end {
            call_marker(&context.api, context.handle, id, XELL_SIMULATION_END);
        }
        if render_start {
            call_marker(&context.api, context.handle, id, XELL_RENDERSUBMIT_START);
        }
    });
}

/// Right before a present: fill in any missing simulation/render markers and
/// send render-submit end and present start once per frame id.
pub(crate) fn before_present() {
    with_context(|context| {
        let (sleep, sim_start, sim_end, render_start, render_end, present) =
            context.state.begin_present();
        let id = context.state.id;
        if sleep {
            call_sleep(&context.api, context.handle, id);
        }
        if sim_start {
            call_marker(&context.api, context.handle, id, XELL_SIMULATION_START);
        }
        if sim_end {
            call_marker(&context.api, context.handle, id, XELL_SIMULATION_END);
        }
        if render_start {
            call_marker(&context.api, context.handle, id, XELL_RENDERSUBMIT_START);
        }
        if render_end {
            call_marker(&context.api, context.handle, id, XELL_RENDERSUBMIT_END);
        }
        if present {
            call_marker(&context.api, context.handle, id, XELL_PRESENT_START);
        }
    });
}

/// Right after a successful present: present-end marker and the next frame
/// id.
pub(crate) fn after_present() {
    with_context(|context| {
        if !context.state.presenting {
            return;
        }
        let id = context.state.id;
        call_marker(&context.api, context.handle, id, XELL_PRESENT_END);
        context.state.end_present();
    });
}

/// The present did not happen (for example frame generation skipped it):
/// keep the same frame id for the next attempt.
pub(crate) fn cancel_present() {
    with_context(|context| context.state.cancel_present());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_mode_layout_matches_xell_header() {
        assert_eq!(std::mem::size_of::<SleepParams>(), 8);
        assert_eq!(std::mem::size_of::<Version>(), 8);
    }

    #[test]
    fn frame_markers_and_sleep_are_once_per_frame_id() {
        let mut state = State::default();
        assert_eq!(state.begin_simulation(), (true, true));
        assert_eq!(state.begin_simulation(), (false, false));
        assert!(state.end_simulation());
        assert!(!state.end_simulation());
        assert_eq!(state.begin_present(), (false, false, false, true, true, true));
        state.end_present();
        assert_eq!(state.id, 1);
        // A new frame id sleeps and sends its markers again.
        assert_eq!(state.begin_simulation(), (true, true));
        assert!(state.end_simulation());
    }

    #[test]
    fn presenting_without_tick_markers_fills_them_in_once() {
        let mut state = State::default();
        assert_eq!(state.begin_present(), (true, true, true, true, true, true));
        state.end_present();
        assert_eq!(state.id, 1);
        assert!(state.slept.is_none() && state.sim_started.is_none() && state.sim_ended.is_none());
    }

    #[test]
    fn render_start_is_sent_once_and_present_starts_before_the_present() {
        let mut state = State::default();
        assert_eq!(state.begin_render(), (true, true, true, true));
        assert_eq!(state.begin_render(), (false, false, false, false));
        assert_eq!(state.begin_present(), (false, false, false, false, true, true));
        state.end_present();
        assert_eq!(state.id, 1);
    }

    #[test]
    fn cancelled_present_keeps_the_frame_id_and_resends_only_present_start() {
        let mut state = State::default();
        let _ = state.begin_render();
        let _ = state.begin_present();
        state.cancel_present();
        assert_eq!(state.id, 0);
        assert_eq!(state.begin_present(), (false, false, false, false, false, true));
        state.end_present();
        assert_eq!(state.id, 1);
    }
}
