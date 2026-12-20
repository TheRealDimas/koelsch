//! General-profile safe fallbacks for WinRT and XCurl.
//!
//! These exports are only consulted while the running title's profile is
//! [`RuntimeProfile::General`]. The reference title never reaches this
//! table, so its existing GDK/WinRT behavior is unchanged. Calls warn once
//! and return a safe failure/default instead of trapping.

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use crate::HleModule;

const S_OK: i32 = 0;
const E_NOTIMPL: i32 = 0x8000_4001_u32 as i32;
const E_POINTER: i32 = 0x8000_4003_u32 as i32;
const REGDB_E_CLASSNOTREG: i32 = 0x8004_0154_u32 as i32;
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

/// Host combase exports let general titles use real host WinRT classes such
/// as `Windows.Gaming.Input.Gamepad` when Windows provides them.
fn host_combase(name: &str) -> Option<usize> {
    crate::host::function("combase.dll", name)
}

fn warn_once(symbol: &'static str, detail: &'static str) {
    static WARNED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut warned = WARNED.lock().unwrap_or_else(|e| e.into_inner());
    if !warned.contains(&symbol) {
        warned.push(symbol);
        tracing::warn!(symbol, "{detail}");
    }
}

fn put_null<T>(out: *mut *mut T) {
    if !out.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { out.write(std::ptr::null_mut()) };
    }
}

// ---- WinRT activation and HSTRING basics -------------------------------

pub extern "system" fn RoInitialize(init_type: i32) -> i32 {
    if let Some(address) = host_combase("RoInitialize") {
        // SAFETY: host combase export has the documented `(RO_INIT_TYPE)` ABI.
        let call: unsafe extern "system" fn(i32) -> i32 = unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call.
        let result = unsafe { call(init_type) };
        if result >= 0 {
            return result;
        }
        // A different apartment model already on this thread is harmless for
        // the WinRT activation calls that follow; treat it as initialized.
        if result == RPC_E_CHANGED_MODE {
            return S_OK;
        }
        warn_once("RoInitialize", "general: host RoInitialize failed; continuing");
        return S_OK;
    }
    warn_once("RoInitialize", "general: WinRT RoInitialize accepted");
    S_OK
}

pub extern "system" fn RoUninitialize() {
    if let Some(address) = host_combase("RoUninitialize") {
        // SAFETY: host combase export takes no arguments.
        let call: unsafe extern "system" fn() = unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call.
        unsafe { call() };
    }
}

pub extern "system" fn RoGetActivationFactory(
    class_id: *mut c_void,
    iid: *const c_void,
    factory: *mut *mut c_void,
) -> i32 {
    put_null(factory);
    if factory.is_null() {
        return E_POINTER;
    }
    if let Some(address) = host_combase("RoGetActivationFactory") {
        // SAFETY: host combase export has the documented
        // `(HSTRING, REFIID, void**)` ABI.
        let call: unsafe extern "system" fn(*mut c_void, *const c_void, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; `factory` is non-null and cleared.
        let result = unsafe { call(class_id, iid, factory) };
        if result >= 0 {
            return result;
        }
        put_null(factory);
        warn_once(
            "RoGetActivationFactory",
            "general: WinRT class unavailable on host; returning its failure HRESULT",
        );
        return result;
    }
    warn_once(
        "RoGetActivationFactory",
        "general: WinRT activation factory unavailable; returning REGDB_E_CLASSNOTREG",
    );
    REGDB_E_CLASSNOTREG
}

pub extern "system" fn RoActivateInstance(
    class_id: *mut c_void,
    instance: *mut *mut c_void,
) -> i32 {
    put_null(instance);
    if instance.is_null() {
        return E_POINTER;
    }
    if let Some(address) = host_combase("RoActivateInstance") {
        // SAFETY: host combase export has the documented `(HSTRING, void**)` ABI.
        let call: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; `instance` is non-null and cleared.
        let result = unsafe { call(class_id, instance) };
        if result >= 0 {
            return result;
        }
        put_null(instance);
        warn_once(
            "RoActivateInstance",
            "general: WinRT class unavailable on host; returning its failure HRESULT",
        );
        return result;
    }
    warn_once(
        "RoActivateInstance",
        "general: WinRT activation unavailable; returning REGDB_E_CLASSNOTREG",
    );
    REGDB_E_CLASSNOTREG
}

pub extern "system" fn WindowsCreateString(
    source: *const u16,
    length: u32,
    out: *mut *mut c_void,
) -> i32 {
    put_null(out);
    if out.is_null() {
        return E_POINTER;
    }
    if let Some(address) = host_combase("WindowsCreateString") {
        // SAFETY: host combase export has the documented
        // `(PCWSTR, UINT32, HSTRING*)` ABI.
        let call: unsafe extern "system" fn(*const u16, u32, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; `out` is non-null and cleared.
        let result = unsafe { call(source, length, out) };
        if result >= 0 {
            return result;
        }
        put_null(out);
        warn_once("WindowsCreateString", "general: WinRT string creation failed; returning E_NOTIMPL");
        return E_NOTIMPL;
    }
    warn_once(
        "WindowsCreateString",
        "general: WinRT string API not implemented; returning E_NOTIMPL",
    );
    E_NOTIMPL
}

pub extern "system" fn WindowsCreateStringReference(
    source: *const u16,
    length: u32,
    header: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    put_null(out);
    if out.is_null() {
        return E_POINTER;
    }
    if let Some(address) = host_combase("WindowsCreateStringReference") {
        // SAFETY: host combase export has the documented
        // `(PCWSTR, UINT32, HSTRING_HEADER*, HSTRING*)` ABI.
        let call: unsafe extern "system" fn(
            *const u16,
            u32,
            *mut c_void,
            *mut *mut c_void,
        ) -> i32 = unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; `out` is non-null and cleared.
        let result = unsafe { call(source, length, header, out) };
        if result >= 0 {
            return result;
        }
        put_null(out);
        warn_once(
            "WindowsCreateStringReference",
            "general: WinRT string reference failed; returning E_NOTIMPL",
        );
        return E_NOTIMPL;
    }
    warn_once(
        "WindowsCreateStringReference",
        "general: WinRT string reference API not implemented; returning E_NOTIMPL",
    );
    E_NOTIMPL
}

pub extern "system" fn WindowsDeleteString(string: *mut c_void) -> i32 {
    if string.is_null() {
        return S_OK;
    }
    if let Some(address) = host_combase("WindowsDeleteString") {
        // SAFETY: host combase export takes one HSTRING.
        let call: unsafe extern "system" fn(*mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; non-null string.
        return unsafe { call(string) };
    }
    S_OK
}

pub extern "system" fn WindowsDeleteStringBuffer(buffer: *mut c_void) -> i32 {
    if buffer.is_null() {
        return S_OK;
    }
    if let Some(address) = host_combase("WindowsDeleteStringBuffer") {
        // SAFETY: host combase export takes one HSTRING_BUFFER.
        let call: unsafe extern "system" fn(*mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; non-null buffer.
        return unsafe { call(buffer) };
    }
    S_OK
}

pub extern "system" fn WindowsDuplicateString(
    string: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    put_null(out);
    if out.is_null() {
        return E_POINTER;
    }
    if string.is_null() {
        return E_NOTIMPL;
    }
    if let Some(address) = host_combase("WindowsDuplicateString") {
        // SAFETY: host combase export has the documented `(HSTRING, HSTRING*)` ABI.
        let call: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; `out` is non-null and cleared.
        let result = unsafe { call(string, out) };
        if result >= 0 {
            return result;
        }
        put_null(out);
    }
    warn_once("WindowsDuplicateString", "general: WinRT string duplication failed; returning E_NOTIMPL");
    E_NOTIMPL
}

pub extern "system" fn WindowsGetStringRawBuffer(
    string: *mut c_void,
    length: *mut u32,
) -> *const u16 {
    if !length.is_null() {
        // SAFETY: caller passed a writable length pointer.
        unsafe { length.write(0) };
    }
    if string.is_null() {
        return std::ptr::null();
    }
    if let Some(address) = host_combase("WindowsGetStringRawBuffer") {
        // SAFETY: host combase export has the documented `(HSTRING, UINT32*)` ABI.
        let call: unsafe extern "system" fn(*mut c_void, *mut u32) -> *const u16 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; length may be null or writable.
        return unsafe { call(string, length) };
    }
    std::ptr::null()
}

pub extern "system" fn WindowsCompareStringOrdinal(
    string1: *mut c_void,
    string2: *mut c_void,
    ignore_case: u8,
    result: *mut i32,
) -> i32 {
    if !result.is_null() {
        // SAFETY: caller passed a writable result pointer.
        unsafe { result.write(0) };
    }
    if string1.is_null() && string2.is_null() {
        return S_OK;
    }
    if result.is_null() {
        return E_POINTER;
    }
    if let Some(address) = host_combase("WindowsCompareStringOrdinal") {
        // SAFETY: host combase export has the documented
        // `(HSTRING, HSTRING, BOOLEAN, INT32*)` ABI.
        let call: unsafe extern "system" fn(*mut c_void, *mut c_void, u8, *mut i32) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; result is non-null.
        let hr = unsafe { call(string1, string2, ignore_case, result) };
        if hr >= 0 {
            return hr;
        }
    }
    warn_once("WindowsCompareStringOrdinal", "general: WinRT string comparison failed; returning E_NOTIMPL");
    E_NOTIMPL
}

pub extern "system" fn WindowsCompareStringHResult() -> i32 {
    E_NOTIMPL
}

pub extern "system" fn WindowsPreallocateStringBuffer(
    length: u32,
    char_buffer: *mut *mut u16,
    buffer_handle: *mut *mut c_void,
) -> i32 {
    if !char_buffer.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { char_buffer.write(std::ptr::null_mut()) };
    }
    if !buffer_handle.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { buffer_handle.write(std::ptr::null_mut()) };
    }
    if char_buffer.is_null() || buffer_handle.is_null() {
        return E_POINTER;
    }
    if let Some(address) = host_combase("WindowsPreallocateStringBuffer") {
        // SAFETY: host combase export has the documented
        // `(UINT32, WCHAR**, HSTRING_BUFFER*)` ABI.
        let call: unsafe extern "system" fn(u32, *mut *mut u16, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(address) };
        // SAFETY: forwarded title call; both out pointers are non-null.
        let result = unsafe { call(length, char_buffer, buffer_handle) };
        if result >= 0 {
            return result;
        }
    }
    warn_once("WindowsPreallocateStringBuffer", "general: WinRT string buffer failed; returning E_NOTIMPL");
    E_NOTIMPL
}

// ---- XCurl safe offline error surface ----------------------------------
//
// The GDK's xcurl.dll exports the libcurl API (`curl_easy_*`, `curl_multi_*`,
// `curl_global_*`) plus a few `xcurl_*` helpers. New titles get deterministic
// offline errors with a WARN instead of a fake success or a trap.

const CURLE_NOT_BUILT_IN: i32 = 4;
const CURLE_COULDNT_RESOLVE_HOST: i32 = 6;
const XCURL_OFFLINE: &[u8] = b"XCurl offline: networking not available\0";

fn xcurl_stub(symbol: &'static str) -> i32 {
    warn_once(symbol, "general: XCurl call not implemented; returning CURLE_NOT_BUILT_IN");
    CURLE_NOT_BUILT_IN
}

fn xcurl_null(symbol: &'static str) -> *mut c_void {
    warn_once(symbol, "general: XCurl call not implemented; returning null");
    std::ptr::null_mut()
}

pub extern "system" fn curl_global_init(_flags: i64) -> i32 {
    warn_once("curl_global_init", "general: XCurl offline stub initialized");
    S_OK
}

pub extern "system" fn curl_global_init_mem(
    _flags: i64,
    _malloc: usize,
    _free: usize,
    _realloc: usize,
    _strdup: usize,
    _calloc: usize,
) -> i32 {
    warn_once("curl_global_init_mem", "general: XCurl offline stub initialized");
    S_OK
}

pub extern "system" fn curl_global_cleanup() {}

pub extern "system" fn xcurl_global_init_mem(
    _flags: i64,
    _malloc: usize,
    _free: usize,
    _realloc: usize,
    _strdup: usize,
    _calloc: usize,
) -> i32 {
    warn_once("xcurl_global_init_mem", "general: XCurl offline stub initialized");
    S_OK
}

pub extern "system" fn xcurl_global_suspend() {}
pub extern "system" fn xcurl_global_resume() {}

pub extern "system" fn curl_easy_init() -> *mut c_void {
    xcurl_null("curl_easy_init")
}

pub extern "system" fn curl_easy_cleanup(_handle: *mut c_void) {}

pub extern "system" fn curl_easy_reset(_handle: *mut c_void) {}

// Variadic in libcurl; on the supported x64 ABI the third argument is in a
// general register, so accepting it as usize is compatible.
pub extern "system" fn curl_easy_setopt(
    _handle: *mut c_void,
    _option: u32,
    _value: usize,
) -> i32 {
    xcurl_stub("curl_easy_setopt")
}

pub extern "system" fn curl_easy_perform(_handle: *mut c_void) -> i32 {
    warn_once(
        "curl_easy_perform",
        "general: XCurl offline; returning CURLE_COULDNT_RESOLVE_HOST",
    );
    CURLE_COULDNT_RESOLVE_HOST
}

pub extern "system" fn curl_easy_getinfo(
    _handle: *mut c_void,
    _info: u32,
    _value: usize,
) -> i32 {
    xcurl_stub("curl_easy_getinfo")
}

pub extern "system" fn curl_easy_strerror(_code: i32) -> *const i8 {
    XCURL_OFFLINE.as_ptr().cast()
}

pub extern "system" fn curl_easy_duphandle(_handle: *mut c_void) -> *mut c_void {
    xcurl_null("curl_easy_duphandle")
}

pub extern "system" fn curl_easy_pause(_handle: *mut c_void, _bitmask: i32) -> i32 {
    xcurl_stub("curl_easy_pause")
}

pub extern "system" fn curl_easy_escape(
    _handle: *mut c_void,
    _string: *const i8,
    _length: i32,
) -> *mut c_void {
    xcurl_null("curl_easy_escape")
}

pub extern "system" fn curl_easy_unescape(
    _handle: *mut c_void,
    _string: *const i8,
    _length: i32,
    _out_length: *mut i32,
) -> *mut c_void {
    if !_out_length.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { _out_length.write(0) };
    }
    xcurl_null("curl_easy_unescape")
}

pub extern "system" fn curl_multi_init() -> *mut c_void {
    xcurl_null("curl_multi_init")
}

pub extern "system" fn curl_multi_cleanup(_handle: *mut c_void) {}

pub extern "system" fn curl_multi_add_handle(
    _multi: *mut c_void,
    _easy: *mut c_void,
) -> i32 {
    xcurl_stub("curl_multi_add_handle")
}

pub extern "system" fn curl_multi_remove_handle(
    _multi: *mut c_void,
    _easy: *mut c_void,
) -> i32 {
    xcurl_stub("curl_multi_remove_handle")
}

pub extern "system" fn curl_multi_perform(
    _multi: *mut c_void,
    running: *mut i32,
) -> i32 {
    if !running.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { running.write(0) };
    }
    warn_once(
        "curl_multi_perform",
        "general: XCurl offline; returning CURLE_COULDNT_RESOLVE_HOST",
    );
    CURLE_COULDNT_RESOLVE_HOST
}

pub extern "system" fn curl_multi_poll(
    _multi: *mut c_void,
    _extra_fds: *mut c_void,
    _extra_nfds: u32,
    _timeout_ms: i32,
    numfds: *mut i32,
) -> i32 {
    if !numfds.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { numfds.write(0) };
    }
    xcurl_stub("curl_multi_poll")
}

pub extern "system" fn curl_multi_wait(
    _multi: *mut c_void,
    _extra_fds: *mut c_void,
    _extra_nfds: u32,
    _timeout_ms: i32,
    numfds: *mut i32,
) -> i32 {
    if !numfds.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { numfds.write(0) };
    }
    xcurl_stub("curl_multi_wait")
}

pub extern "system" fn curl_multi_wakeup(_multi: *mut c_void) -> i32 {
    xcurl_stub("curl_multi_wakeup")
}

pub extern "system" fn curl_multi_info_read(
    _multi: *mut c_void,
    queued: *mut i32,
) -> *mut c_void {
    if !queued.is_null() {
        // SAFETY: caller passed a writable out pointer.
        unsafe { queued.write(0) };
    }
    xcurl_null("curl_multi_info_read")
}

pub extern "system" fn curl_multi_strerror(_code: i32) -> *const i8 {
    XCURL_OFFLINE.as_ptr().cast()
}

pub extern "system" fn curl_slist_append(
    _list: *mut c_void,
    _string: *const i8,
) -> *mut c_void {
    xcurl_null("curl_slist_append")
}

pub extern "system" fn curl_slist_free_all(_list: *mut c_void) {}

pub extern "system" fn curl_free(_ptr: *mut c_void) {}

pub extern "system" fn curl_version() -> *const i8 {
    warn_once("curl_version", "general: XCurl offline version string");
    b"libcurl/8.x (XCurl offline)\0".as_ptr().cast()
}

pub extern "system" fn curl_version_info(_age: i32) -> *const c_void {
    xcurl_null("curl_version_info")
}

fn build_module() -> HleModule {
    HleModule {
        name: "general",
        dlls: &[
            "windows.gaming.*",
            "windows.system.*",
            "windows.foundation.*",
            "windows.globalization.*",
            "api-ms-win-core-winrt-*",
            "combase.dll",
            "xcurl.dll",
        ],
        exports: vec![
            crate::hle_export!(RoInitialize),
            crate::hle_export!(RoUninitialize),
            crate::hle_export!(RoGetActivationFactory),
            crate::hle_export!(RoActivateInstance),
            crate::hle_export!(WindowsCreateString),
            crate::hle_export!(WindowsCreateStringReference),
            crate::hle_export!(WindowsDeleteString),
            crate::hle_export!(WindowsDeleteStringBuffer),
            crate::hle_export!(WindowsDuplicateString),
            crate::hle_export!(WindowsGetStringRawBuffer),
            crate::hle_export!(WindowsCompareStringOrdinal),
            crate::hle_export!(WindowsCompareStringHResult),
            crate::hle_export!(WindowsPreallocateStringBuffer),
            crate::hle_export!(curl_global_init),
            crate::hle_export!(curl_global_init_mem),
            crate::hle_export!(curl_global_cleanup),
            crate::hle_export!(xcurl_global_init_mem),
            crate::hle_export!(xcurl_global_suspend),
            crate::hle_export!(xcurl_global_resume),
            crate::hle_export!(curl_easy_init),
            crate::hle_export!(curl_easy_cleanup),
            crate::hle_export!(curl_easy_reset),
            crate::hle_export!(curl_easy_setopt),
            crate::hle_export!(curl_easy_perform),
            crate::hle_export!(curl_easy_getinfo),
            crate::hle_export!(curl_easy_strerror),
            crate::hle_export!(curl_easy_duphandle),
            crate::hle_export!(curl_easy_pause),
            crate::hle_export!(curl_easy_escape),
            crate::hle_export!(curl_easy_unescape),
            crate::hle_export!(curl_multi_init),
            crate::hle_export!(curl_multi_cleanup),
            crate::hle_export!(curl_multi_add_handle),
            crate::hle_export!(curl_multi_remove_handle),
            crate::hle_export!(curl_multi_perform),
            crate::hle_export!(curl_multi_poll),
            crate::hle_export!(curl_multi_wait),
            crate::hle_export!(curl_multi_wakeup),
            crate::hle_export!(curl_multi_info_read),
            crate::hle_export!(curl_multi_strerror),
            crate::hle_export!(curl_slist_append),
            crate::hle_export!(curl_slist_free_all),
            crate::hle_export!(curl_free),
            crate::hle_export!(curl_version),
            crate::hle_export!(curl_version_info),
        ],
    }
}

pub(crate) fn module() -> &'static HleModule {
    static MODULE: OnceLock<HleModule> = OnceLock::new();
    MODULE.get_or_init(build_module)
}

pub fn serves(dll: &str) -> bool {
    module().serves(dll)
}

/// Looks up a general-profile fallback without registering it in the global
/// registry, so reference titles cannot resolve through it.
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
