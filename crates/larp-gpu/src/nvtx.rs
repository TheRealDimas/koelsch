//! NVIDIA NVTX range markers, loaded at runtime from `nvToolsExt64_1.dll`.
//!
//! NVTX is optional: when the DLL is not installed (or `LARP_NVTX=0`), every
//! marker is a cheap no-op and the layer never links against a proprietary
//! NVTX binary. The dynamic entry points used here are the stable NVTX v2
//! exports `nvtxRangePushA` and `nvtxRangePop`; Nsight Systems shows them as
//! nested CPU ranges even when the host application was not built with NVTX3
//! headers.

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

type Push = unsafe extern "system" fn(*const c_char) -> i32;
type Pop = unsafe extern "system" fn() -> i32;

struct Api {
    push: Push,
    pop: Pop,
}

// SAFETY: the function pointers refer to a library kept loaded for the process.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| match std::env::var("LARP_NVTX").ok().as_deref().map(str::trim) {
        Some(v) if matches!(v.to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no") => false,
        _ => true,
    })
}

fn api() -> Option<&'static Api> {
    if !enabled() {
        return None;
    }
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let name: Vec<u16> = "nvToolsExt64_1.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: a terminated DLL name in the system search path.
        let module = unsafe { LoadLibraryW(name.as_ptr()) };
        if module.is_null() {
            return None;
        }
        let export = |name: &CStr| -> Option<*mut c_void> {
            // SAFETY: a loaded module and a terminated export name.
            unsafe { GetProcAddress(module, name.as_ptr().cast()) }.map(|f| f as *mut c_void)
        };
        // SAFETY: both exports have the NVTX C signatures below.
        let push = export(c"nvtxRangePushA").map(|p| unsafe { std::mem::transmute::<*mut c_void, Push>(p) })?;
        let pop = export(c"nvtxRangePop").map(|p| unsafe { std::mem::transmute::<*mut c_void, Pop>(p) })?;
        Some(Api { push, pop })
    })
    .as_ref()
}

/// Whether NVTX markers can reach a profiler (the DLL is present and enabled).
/// Intended for diagnostics only; marker calls are already cheap no-ops.
pub fn available() -> bool {
    api().is_some()
}

/// An open NVTX range; dropping it pops the matching marker.
pub struct Range {
    open: bool,
}

impl Drop for Range {
    fn drop(&mut self) {
        if self.open
            && let Some(api) = api()
        {
            // SAFETY: the range was opened on this thread by `range` and NVTX
            // keeps a per-thread stack of ranges.
            unsafe { (api.pop)() };
        }
    }
}

/// Pushes an NVTX range (`name` must be a static NUL-terminated string).
/// Returns a guard that pops it when dropped; no-op when NVTX is absent.
#[inline]
pub fn range(name: &'static CStr) -> Range {
    let Some(api) = api() else {
        return Range { open: false };
    };
    // SAFETY: `name` is a static NUL-terminated string for this call.
    unsafe { (api.push)(name.as_ptr()) };
    Range { open: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_safe_without_nvtx() {
        {
            let _outer = range(c"koelsch test outer");
            let _inner = range(c"koelsch test inner");
        }
        // Dropping a range twice is impossible; nested ranges stay balanced.
        let guard = range(c"koelsch test single");
        drop(guard);
    }
}
