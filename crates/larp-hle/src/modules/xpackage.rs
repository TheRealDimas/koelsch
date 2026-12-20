//! XPackage: the title's own installation plus dynamically discovered
//! content / add-on packages supplied by the user. The title's package is the
//! folder of its executable (`G:` to the title); add-on packages are mounted
//! from their content folders through the documented XPackage APIs.
#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![allow(non_snake_case)]

use std::collections::{HashMap, HashSet};
use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use super::xasync::{self, AsyncBlock};
use super::xgameruntime::{
    Guid, HRESULT, Interface, Methods, Object, S_OK, add_ref, missing, put, put_string, text, token,
};
use crate::runtime;

pub const PROVIDER: Guid = Guid::new(
    0xaf40_6016,
    0xe850,
    0x4aa8,
    [0xa8, 0x8d, 0x2f, 0x3d, 0xcb, 0x9d, 0xac, 0x7e],
);

/// As the title (2026) asks for it. Its slots take the arguments the public
/// API lists in the same order.
pub const IID_2026: Guid = Guid::new(
    0x0b9d_556e,
    0xab70,
    0x43f4,
    [0xba, 0xa0, 0x99, 0x99, 0xac, 0x4c, 0xb0, 0x40],
);
/// Base interface (`IXPackageImpl`).
pub const IID_BASE: Guid = Guid::new(
    0x3720_de07,
    0xe8e4,
    0x44a3,
    [0xad, 0x32, 0xb3, 0x59, 0xe8, 0xad, 0xbe, 0x55],
);
/// Second revision: adds enumerate/register/mount-with-UI at 0x118..0x130.
pub const IID_V2: Guid = Guid::new(
    0xf92d_8712,
    0x2b27,
    0x4d8a,
    [0xbf, 0x01, 0x11, 0xa6, 0xf8, 0xe3, 0xeb, 0x42],
);
/// Third revision: adds another enumerate/register pair at 0x138..0x140.
pub const IID_V3: Guid = Guid::new(
    0xe2a4_734b,
    0x2f4a,
    0x456d,
    [0xaa, 0x8f, 0xd0, 0x65, 0xe0, 0x4f, 0xb2, 0x09],
);

pub static OBJECT: Object = Object::new("package", &VTABLE);
pub const INTERFACES: &[Interface] = &[
    (PROVIDER, IID_2026, &OBJECT),
    (PROVIDER, IID_BASE, &OBJECT),
    (PROVIDER, IID_V2, &OBJECT),
    (PROVIDER, IID_V3, &OBJECT),
];

/// The documented "could not resolve an identifier for the package".
pub const NO_PACKAGE: HRESULT = 0x8924_5208_u32 as i32;
const E_INVALIDARG: HRESULT = xasync::E_INVALIDARG;

/// Our installation's identifier: the title id in hex (titles keep it in 33
/// bytes and hand it back to us).
pub fn identifier() -> String {
    format!("{:08X}", runtime::title().id)
}

/// One discovered content / add-on package supplied by the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonPackage {
    pub package_identifier: String,
    pub store_id: String,
    pub name: String,
    pub content_dir: PathBuf,
    pub title_id: Option<u32>,
    pub allowed_products: Vec<String>,
    pub related_products: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct OwnPackage {
    pub identifier: String,
    pub store_id: String,
    pub content_dir: PathBuf,
}

#[derive(Debug)]
struct RegistryState {
    own: OwnPackage,
    addons: Vec<AddonPackage>,
    /// `None`: every discovered package is enabled. `Some(ids)`: only these
    /// package / store identifiers are enabled.
    enabled: Option<HashSet<String>>,
    monitors: HashMap<usize, u64>,
    mounts: HashMap<usize, PathBuf>,
    next_monitor: u64,
    next_mount: u64,
    installed_registrations: HashMap<u64, (usize, usize)>,
}

impl RegistryState {
    fn default_state() -> Self {
        RegistryState {
            own: OwnPackage {
                identifier: identifier(),
                store_id: runtime::title().store_id,
                content_dir: default_own_dir(),
            },
            addons: Vec::new(),
            enabled: None,
            monitors: HashMap::new(),
            mounts: HashMap::new(),
            next_monitor: 0x1000,
            next_mount: 0x2000,
            installed_registrations: HashMap::new(),
        }
    }
}

fn default_own_dir() -> PathBuf {
    runtime::main_image()
        .and_then(runtime::image_path)
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

fn registry() -> &'static Mutex<RegistryState> {
    static REGISTRY: OnceLock<Mutex<RegistryState>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(RegistryState::default_state()))
}

/// Installs the package registry for this run. `enabled` is `None` when every
/// discovered add-on is available, or `Some(ids)` when the launcher filtered
/// the list (matching package, store or folder IDs, case-insensitively).
pub fn configure(
    own: OwnPackage,
    addons: Vec<AddonPackage>,
    enabled: Option<Vec<String>>,
) {
    let enabled = enabled.map(|ids| {
        ids.into_iter()
            .map(|id| id.trim().to_ascii_uppercase())
            .filter(|id| !id.is_empty())
            .collect()
    });
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    let monitors = std::mem::take(&mut state.monitors);
    let mounts = std::mem::take(&mut state.mounts);
    let installed_registrations = std::mem::take(&mut state.installed_registrations);
    let next_monitor = state.next_monitor;
    let next_mount = state.next_mount;
    *state = RegistryState {
        own,
        addons,
        enabled,
        monitors,
        mounts,
        next_monitor,
        next_mount,
        installed_registrations,
    };
}

fn package_enabled(state: &RegistryState, addon: &AddonPackage) -> bool {
    match &state.enabled {
        None => true,
        Some(ids) => {
            let matches = |id: &str| {
                !id.trim().is_empty() && ids.contains(&id.trim().to_ascii_uppercase())
            };
            matches(&addon.package_identifier)
                || matches(&addon.store_id)
                || addon
                    .content_dir
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(matches)
        }
    }
}

fn enabled_addons(state: &RegistryState) -> Vec<AddonPackage> {
    state
        .addons
        .iter()
        .filter(|addon| package_enabled(state, addon))
        .cloned()
        .collect()
}

fn same_id(a: &str, b: &str) -> bool {
    !a.is_empty() && a.trim().eq_ignore_ascii_case(b.trim())
}

fn addon_matches(addon: &AddonPackage, id: &str) -> bool {
    same_id(&addon.package_identifier, id)
        || same_id(&addon.store_id, id)
        || addon
            .content_dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| same_id(name, id))
}

/// Finds an enabled add-on package by package, store or folder identifier.
pub fn find_addon(id: &str) -> Option<AddonPackage> {
    let state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state
        .addons
        .iter()
        .filter(|addon| package_enabled(&state, addon))
        .find(|addon| addon_matches(addon, id))
        .cloned()
}

/// True when `id` names our own package or an enabled add-on.
pub fn is_known_package(id: &str) -> bool {
    same_id(id, &identifier()) || find_addon(id).is_some()
}

/// The package identifier for a store product id (our own title or an enabled
/// add-on). Used by XStore package/licence APIs.
pub fn package_identifier_for_store(store_id: &str) -> Option<String> {
    let state = registry().lock().unwrap_or_else(|e| e.into_inner());
    if !state.own.store_id.is_empty() && same_id(&state.own.store_id, store_id) {
        return Some(state.own.identifier.clone());
    }
    state
        .addons
        .iter()
        .filter(|addon| package_enabled(&state, addon))
        .find(|addon| {
            same_id(&addon.store_id, store_id) || same_id(&addon.package_identifier, store_id)
        })
        .map(|addon| addon.package_identifier.clone())
}

/// Store id of a package identifier (own package or enabled add-on).
pub fn store_id_for_package(package: &str) -> Option<String> {
    let state = registry().lock().unwrap_or_else(|e| e.into_inner());
    if same_id(package, &state.own.identifier) || same_id(package, &identifier()) {
        return Some(state.own.store_id.clone());
    }
    state
        .addons
        .iter()
        .filter(|addon| package_enabled(&state, addon))
        .find(|addon| addon_matches(addon, package))
        .map(|addon| addon.store_id.clone())
}

/// True when `store_id` is an auto-discovered enabled add-on and the launcher
/// did not supply an explicit `LARP_OWNED` list. This lets user-supplied DLC
/// work outside the launcher without bypassing explicit ownership toggles.
pub fn auto_owned_store_id(store_id: &str) -> bool {
    if std::env::var_os("LARP_OWNED").is_some() {
        return false;
    }
    package_identifier_for_store(store_id).is_some()
}

fn dir_size(dir: &Path) -> u64 {
    fn size(dir: &Path, depth: usize) -> u64 {
        if depth > 16 {
            return 0;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return 0;
        };
        entries
            .flatten()
            .map(|entry| match entry.file_type() {
                Ok(kind) if kind.is_symlink() => 0,
                Ok(kind) if kind.is_dir() => size(&entry.path(), depth + 1),
                Ok(_) => entry.metadata().map_or(0, |meta| meta.len()),
                Err(_) => 0,
            })
            .sum()
    }
    size(dir, 0)
}

/// Bytes in our own package folder, counted once.
fn package_bytes() -> u64 {
    static BYTES: OnceLock<u64> = OnceLock::new();
    *BYTES.get_or_init(|| {
        let state = registry().lock().unwrap_or_else(|e| e.into_inner());
        let dir = if state.own.content_dir.as_os_str().is_empty() {
            runtime::main_image()
                .and_then(runtime::image_path)
                .and_then(|exe| exe.parent().map(Path::to_path_buf))
                .unwrap_or_default()
        } else {
            state.own.content_dir.clone()
        };
        dir_size(&dir)
    })
}

fn mount_dir(id: &str) -> Option<PathBuf> {
    if same_id(id, &identifier()) {
        let state = registry().lock().unwrap_or_else(|e| e.into_inner());
        if !state.own.content_dir.as_os_str().is_empty() {
            return Some(state.own.content_dir.clone());
        }
        return runtime::main_image()
            .and_then(runtime::image_path)
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
    }
    find_addon(id).map(|addon| addon.content_dir)
}

fn package_kind(id: &str) -> Option<u32> {
    if same_id(id, &identifier()) {
        Some(0)
    } else if find_addon(id).is_some() {
        Some(1)
    } else {
        None
    }
}

fn package_details_bytes(id: &str) -> Option<u64> {
    if same_id(id, &identifier()) {
        Some(package_bytes())
    } else {
        find_addon(id).map(|addon| dir_size(&addon.content_dir))
    }
}

/// A fixed monitor handle handed out by async chunk installs (the title's own
/// package). It is recognised by [`progress_bytes`].
static INSTALL: u8 = 0;
fn own_monitor() -> *const c_void {
    (&raw const INSTALL).cast()
}

fn new_monitor(bytes: u64) -> *const c_void {
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    let id = state.next_monitor as usize;
    state.next_monitor = state.next_monitor.wrapping_add(1).max(0x1000);
    state.monitors.insert(id, bytes);
    id as *const c_void
}

fn progress_bytes(monitor: *const c_void) -> Option<u64> {
    if monitor == own_monitor() {
        return Some(package_bytes());
    }
    let state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state.monitors.get(&(monitor as usize)).copied()
}

fn close_monitor_handle(monitor: *const c_void) {
    if monitor == own_monitor() || monitor.is_null() {
        return;
    }
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state.monitors.remove(&(monitor as usize));
}

fn new_mount(id: &str) -> Option<*const c_void> {
    let dir = mount_dir(id)?;
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    let handle = state.next_mount as usize;
    state.next_mount = state.next_mount.wrapping_add(1).max(0x2000);
    state.mounts.insert(handle, dir);
    Some(handle as *const c_void)
}

fn mount_path_for(mount: *const c_void) -> Option<PathBuf> {
    if mount.is_null() {
        return None;
    }
    let state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state.mounts.get(&(mount as usize)).cloned()
}

fn close_mount_handle(mount: *const c_void) {
    if mount.is_null() {
        return;
    }
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state.mounts.remove(&(mount as usize));
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub total_bytes: u64,
    pub installed_bytes: u64,
    pub launch_bytes: u64,
    pub launchable: bool,
    pub completed: bool,
}

fn write_progress(monitor: *const c_void, out: *mut Progress) {
    if out.is_null() {
        return;
    }
    let progress = progress_bytes(monitor);
    let bytes = progress.unwrap_or(0);
    let ready = progress.is_some();
    let value = Progress {
        total_bytes: bytes,
        installed_bytes: bytes,
        launch_bytes: bytes,
        launchable: ready,
        completed: ready,
    };
    // SAFETY: checked non-null; the title passes room for a Progress.
    unsafe { out.write(value) };
}

/// XPackageDetails as documented. All string pointers are valid for the
/// duration of the enumeration callback only.
#[repr(C)]
pub struct PackageDetails {
    pub package_identifier: *const c_char,
    pub version: [u16; 4],
    pub kind: u32,
    pub display_name: *const c_char,
    pub description: *const c_char,
    pub publisher: *const c_char,
    pub store_id: *const c_char,
    pub installing: bool,
    pub index: u32,
    pub count: u32,
    pub age_restricted: bool,
    pub title_id: *const c_char,
}

type EnumerationCallback = extern "system" fn(*mut c_void, *const PackageDetails) -> bool;

fn cstring(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_default()
}

fn enumerate_packages_inner(
    kind: u32,
    context: *mut c_void,
    callback: *const c_void,
) -> HRESULT {
    if callback.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; the title passes an enumeration callback with
    // this documented signature.
    let callback: EnumerationCallback = unsafe { std::mem::transmute(callback) };
    let own = runtime::title();
    let own_id = identifier();
    // Snapshot under the lock and release it before invoking the title's
    // callback: the callback may call XPackageMount or another registry API.
    let (own_state, addons) = {
        let state = registry().lock().unwrap_or_else(|e| e.into_inner());
        (state.own.clone(), enabled_addons(&state))
    };
    let _ = &own_state;
    let total: u32 = match kind {
        0 => 1,
        1 => addons.len() as u32,
        _ => 0,
    };
    let mut index = 0u32;
    if kind == 0 {
        let package = cstring(&own_id);
        let title = cstring(&own_id);
        let store = cstring(if own.store_id.is_empty() {
            "000000000000"
        } else {
            &own.store_id
        });
        let name = cstring(if own.executable.is_empty() {
            "Game"
        } else {
            own.executable.trim_end_matches(".exe")
        });
        let empty = cstring("");
        let details = PackageDetails {
            package_identifier: package.as_ptr(),
            version: [1, 0, 0, 0],
            kind: 0,
            display_name: name.as_ptr(),
            description: empty.as_ptr(),
            publisher: empty.as_ptr(),
            store_id: store.as_ptr(),
            installing: false,
            index: 0,
            count: total,
            age_restricted: false,
            title_id: title.as_ptr(),
        };
        let _ = callback(context, &details);
    } else if kind == 1 {
        for addon in &addons {
            let package = cstring(&addon.package_identifier);
            let store = cstring(&addon.store_id);
            let name = cstring(&addon.name);
            let empty = cstring("");
            let title = cstring(
                &addon
                    .title_id
                    .map(|id| format!("{id:08X}"))
                    .unwrap_or_default(),
            );
            let details = PackageDetails {
                package_identifier: package.as_ptr(),
                version: [1, 0, 0, 0],
                kind: 1,
                display_name: name.as_ptr(),
                description: empty.as_ptr(),
                publisher: empty.as_ptr(),
                store_id: store.as_ptr(),
                installing: false,
                index,
                count: total,
                age_restricted: false,
                title_id: title.as_ptr(),
            };
            index += 1;
            if !callback(context, &details) {
                break;
            }
        }
    }
    tracing::debug!(
        kind,
        packages = total,
        "packages: enumerated installed packages"
    );
    S_OK
}

fn register_installed_inner(
    queue: *const c_void,
    context: *mut c_void,
    callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    if out.is_null() || callback.is_null() {
        return E_INVALIDARG;
    }
    let token = token();
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state
        .installed_registrations
        .insert(token, (callback as usize, context as usize));
    tracing::debug!(?queue, "packages: registered package-installed callback");
    put(out, token)
}

fn unregister_installed_inner(token: u64, _wait: bool) -> bool {
    if token == 0 {
        return false;
    }
    let mut state = registry().lock().unwrap_or_else(|e| e.into_inner());
    state.installed_registrations.remove(&token).is_some()
}

type This = *const Object;

extern "system" fn current_identifier(_: This, size: usize, buffer: *mut u8) -> HRESULT {
    put_string(&identifier(), size, buffer, std::ptr::null_mut())
}

extern "system" fn is_packaged(_: This) -> bool {
    true
}

extern "system" fn create_monitor(
    _: This,
    id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
    _interval_ms: u32,
    _queue: *const c_void,
    out: *mut *const c_void,
) -> HRESULT {
    let Some(id) = text(id) else {
        return NO_PACKAGE;
    };
    let Some(bytes) = package_details_bytes(&id) else {
        return NO_PACKAGE;
    };
    let handle = new_monitor(bytes);
    put(out, handle)
}

extern "system" fn close_monitor(_: This, monitor: *const c_void) {
    close_monitor_handle(monitor);
}

extern "system" fn progress(_: This, monitor: *const c_void, out: *mut Progress) {
    write_progress(monitor, out);
}

/// Installed packages never change while the title runs, so a monitor update
/// reports no change.
extern "system" fn update_monitor(_: This, _monitor: *const c_void) -> bool {
    false
}

extern "system" fn register_progress(
    _: This,
    _monitor: *const c_void,
    _context: *mut c_void,
    _callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    put(out, token())
}

extern "system" fn unregister_progress(_: This, _token: u64, _wait: bool) -> bool {
    true
}

extern "system" fn find_availability(
    _: This,
    id: *const c_char,
    _selector_count: u32,
    _selectors: *const c_void,
    out: *mut u32,
) -> HRESULT {
    let Some(id) = text(id) else {
        return NO_PACKAGE;
    };
    if !is_known_package(&id) {
        return NO_PACKAGE;
    }
    put(out, 0)
}

extern "system" fn change_order(
    _: This,
    id: *const c_char,
    _count: u32,
    _selectors: *const c_void,
) -> HRESULT {
    if text(id).is_some_and(|id| is_known_package(&id)) {
        S_OK
    } else {
        NO_PACKAGE
    }
}

extern "system" fn install_chunks(
    _: This,
    id: *const c_char,
    _count: u32,
    _selectors: *const c_void,
) -> HRESULT {
    if text(id).is_some_and(|id| is_known_package(&id)) {
        S_OK
    } else {
        NO_PACKAGE
    }
}

extern "system" fn install_chunks_async(
    _: This,
    id: *const c_char,
    _count: u32,
    _selectors: *const c_void,
    _interval_ms: u32,
    _suppress_confirmation: bool,
    block: *mut AsyncBlock,
) -> HRESULT {
    let result = match text(id) {
        Some(id) if is_known_package(&id) => Ok(xasync::bytes(own_monitor())),
        _ => Err(NO_PACKAGE),
    };
    xasync::finished_with(block, (&raw const INSTALL).cast(), result)
}

extern "system" fn install_chunks_result(
    _: This,
    block: *mut AsyncBlock,
    out: *mut *const c_void,
) -> HRESULT {
    xasync::result(block, (&raw const INSTALL).cast(), out)
}

/// Nothing to download: every installed package is complete on disk.
extern "system" fn estimate_download(
    _: This,
    id: *const c_char,
    _count: u32,
    _selectors: *const c_void,
    bytes: *mut u64,
    confirm: *mut bool,
) -> HRESULT {
    if !text(id).is_some_and(|id| is_known_package(&id)) {
        return NO_PACKAGE;
    }
    if !confirm.is_null() {
        // SAFETY: checked non-null.
        unsafe { confirm.write(false) };
    }
    put(bytes, 0)
}

// shortcut: accepted but nothing is removed (the package folder is the
// user's), so the chunks stay ready.
extern "system" fn uninstall_chunks(
    _: This,
    id: *const c_char,
    _count: u32,
    _selectors: *const c_void,
) -> HRESULT {
    if text(id).is_some_and(|id| is_known_package(&id)) {
        S_OK
    } else {
        NO_PACKAGE
    }
}

extern "system" fn mount_path(
    _: This,
    mount: *const c_void,
    size: usize,
    buffer: *mut u8,
) -> HRESULT {
    let Some(path) = mount_path_for(mount) else {
        return E_INVALIDARG;
    };
    let path = path.to_string_lossy();
    put_string(&path, size, buffer, std::ptr::null_mut())
}

extern "system" fn mount_path_size(_: This, mount: *const c_void, out: *mut usize) -> HRESULT {
    let Some(path) = mount_path_for(mount) else {
        return E_INVALIDARG;
    };
    let len = path.to_string_lossy().len() + 1;
    put(out, len)
}

extern "system" fn close_mount(_: This, mount: *const c_void) {
    close_mount_handle(mount);
}

extern "system" fn mount_package(
    _: This,
    id: *const c_char,
    out: *mut *const c_void,
) -> HRESULT {
    let Some(id) = text(id) else {
        return NO_PACKAGE;
    };
    let Some(handle) = new_mount(&id) else {
        tracing::debug!(%id, "package mount: not installed or disabled");
        return NO_PACKAGE;
    };
    tracing::debug!(%id, "package mounted");
    put(out, handle)
}

/// Only other packages are uninstalled this way; user content stays on disk.
extern "system" fn uninstall_package(_: This, id: *const c_char) -> bool {
    tracing::debug!(
        id = text(id).unwrap_or_default(),
        "package uninstall: refused"
    );
    false
}

static MOUNT_UI: u8 = 0;
fn mount_ui_token() -> *const c_void {
    (&raw const MOUNT_UI).cast()
}

extern "system" fn mount_async(_: This, id: *const c_char, block: *mut AsyncBlock) -> HRESULT {
    let result = match text(id) {
        Some(id) => match new_mount(&id) {
            Some(handle) => {
                tracing::debug!(%id, "package mount with UI: mounted");
                Ok(xasync::bytes(handle))
            }
            None => {
                tracing::debug!(%id, "package mount with UI: not installed or disabled");
                Err(NO_PACKAGE)
            }
        },
        None => Err(NO_PACKAGE),
    };
    xasync::finished_with(block, mount_ui_token(), result)
}

extern "system" fn mount_result(
    _: This,
    block: *mut AsyncBlock,
    out: *mut *const c_void,
) -> HRESULT {
    xasync::result(block, mount_ui_token(), out)
}

/// Lists installed packages of `kind`: 0 our game, 1 enabled add-ons.
extern "system" fn enumerate(
    _: This,
    kind: u32,
    _scope: u32,
    context: *mut c_void,
    callback: *const c_void,
) -> HRESULT {
    enumerate_packages_inner(kind, context, callback)
}

extern "system" fn register_package_installed(
    _: This,
    queue: *const c_void,
    context: *mut c_void,
    callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    register_installed_inner(queue, context, callback, out)
}

extern "system" fn unregister_package_installed(
    _: This,
    token: u64,
    wait: bool,
) -> bool {
    unregister_installed_inner(token, wait)
}

extern "system" fn engine_uninstall_package(_: This, _id: *const c_char) -> bool {
    false
}

extern "system" fn enumerate_features(
    _: This,
    _id: *const c_char,
    _context: *mut c_void,
    _callback: *const c_void,
) -> HRESULT {
    S_OK
}

/// `XPackageGetUserLocale(size_t localeSize, char* locale)`: returns the
/// overridden game locale (`LARP_GAME_LANGUAGE`) or the host Windows user locale.
extern "system" fn user_locale(_: This, size: usize, out: *mut c_char) -> HRESULT {
    put_string(
        &locale(),
        size,
        out.cast::<u8>(),
        std::ptr::null_mut(),
    )
}

fn locale() -> String {
    if let Some(override_locale) = super::kernel::game_language_override() {
        override_locale.to_owned()
    } else {
        let mut buf = [0u16; 85];
        let len = super::kernel::GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32);
        if len > 1 {
            String::from_utf16_lossy(&buf[..(len as usize - 1)])
        } else {
            "en-US".to_owned()
        }
    }
}

static VTABLE: Methods<42> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    current_identifier as *const (),          // 0x18
    is_packaged as *const (),                 // 0x20
    create_monitor as *const (),              // 0x28
    close_monitor as *const (),               // 0x30
    progress as *const (),                    // 0x38
    update_monitor as *const (),              // 0x40 update a monitor
    register_progress as *const (),           // 0x48
    unregister_progress as *const (),         // 0x50 unregister it
    user_locale as *const (),                 // 0x58 user locale
    find_availability as *const (),           // 0x60
    missing::<13> as *const (),               // 0x68 enumerate chunk availability
    change_order as *const (),                // 0x70
    install_chunks as *const (),              // 0x78 install chunks
    install_chunks_async as *const (),        // 0x80
    install_chunks_result as *const (),       // 0x88
    estimate_download as *const (),           // 0x90
    uninstall_chunks as *const (),            // 0x98
    enumerate as *const (),                   // 0xa0 enumerate (older)
    register_package_installed as *const (),  // 0xa8 register (older)
    unregister_package_installed as *const (), // 0xb0
    mount_package as *const (),               // 0xb8 mount (deprecated)
    mount_path_size as *const (),             // 0xc0 mount path size
    mount_path as *const (),                  // 0xc8 mount path
    close_mount as *const (),                 // 0xd0 close mount
    missing::<27> as *const (),               // 0xd8
    enumerate as *const (),                   // 0xe0 enumerate packages (older)
    register_package_installed as *const (),  // 0xe8
    missing::<30> as *const (),               // 0xf0 write stats
    missing::<31> as *const (),               // 0xf8
    engine_uninstall_package as *const (),    // 0x100 uninstall UWP
    enumerate_features as *const (),          // 0x108 enumerate features
    uninstall_package as *const (),           // 0x110 uninstall package
    enumerate as *const (),                   // 0x118 enumerate (v2)
    register_package_installed as *const (),  // 0x120 register (v2)
    mount_async as *const (),                 // 0x128 mount with UI async
    mount_result as *const (),                // 0x130 mount with UI result
    enumerate as *const (),                   // 0x138 enumerate (v3)
    register_package_installed as *const (),  // 0x140 register (v3)
    missing::<41> as *const (),               // 0x148 package kind (v4)
]);

// -- Flat exports (xgameruntime.dll) --------------------------------------

pub extern "system" fn XPackageEnumeratePackages(
    kind: u32,
    _scope: u32,
    context: *mut c_void,
    callback: *const c_void,
) -> HRESULT {
    enumerate_packages_inner(kind, context, callback)
}

pub extern "system" fn XPackageRegisterPackageInstalled(
    queue: *const c_void,
    context: *mut c_void,
    callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    register_installed_inner(queue, context, callback, out)
}

pub extern "system" fn XPackageUnregisterPackageInstalled(token: u64, wait: bool) -> bool {
    unregister_installed_inner(token, wait)
}

pub extern "system" fn XPackageMount(id: *const c_char, out: *mut *const c_void) -> HRESULT {
    let Some(id) = text(id) else {
        return NO_PACKAGE;
    };
    let Some(handle) = new_mount(&id) else {
        tracing::debug!(%id, "XPackageMount: not installed or disabled");
        return NO_PACKAGE;
    };
    tracing::debug!(%id, "XPackageMount: mounted");
    put(out, handle)
}

pub extern "system" fn XPackageMountWithUiAsync(
    id: *const c_char,
    block: *mut AsyncBlock,
) -> HRESULT {
    mount_async(std::ptr::null(), id, block)
}

pub extern "system" fn XPackageMountWithUiResult(
    block: *mut AsyncBlock,
    out: *mut *const c_void,
) -> HRESULT {
    mount_result(std::ptr::null(), block, out)
}

pub extern "system" fn XPackageGetMountPathSize(
    mount: *const c_void,
    out: *mut usize,
) -> HRESULT {
    mount_path_size(std::ptr::null(), mount, out)
}

pub extern "system" fn XPackageGetMountPath(
    mount: *const c_void,
    size: usize,
    buffer: *mut u8,
) -> HRESULT {
    mount_path(std::ptr::null(), mount, size, buffer)
}

pub extern "system" fn XPackageCloseMountHandle(mount: *const c_void) {
    close_mount_handle(mount);
}

pub extern "system" fn XPackageCreateInstallationMonitor(
    id: *const c_char,
    selector_count: u32,
    selectors: *const c_void,
    interval_ms: u32,
    queue: *const c_void,
    out: *mut *const c_void,
) -> HRESULT {
    create_monitor(
        std::ptr::null(),
        id,
        selector_count,
        selectors,
        interval_ms,
        queue,
        out,
    )
}

pub extern "system" fn XPackageCloseInstallationMonitorHandle(monitor: *const c_void) {
    close_monitor_handle(monitor);
}

pub extern "system" fn XPackageGetInstallationProgress(
    monitor: *const c_void,
    out: *mut Progress,
) {
    write_progress(monitor, out);
}

pub extern "system" fn XPackageUpdateInstallationMonitor(monitor: *const c_void) -> bool {
    update_monitor(std::ptr::null(), monitor)
}

pub extern "system" fn XPackageRegisterInstallationProgressChanged(
    monitor: *const c_void,
    context: *mut c_void,
    callback: *const c_void,
    out: *mut u64,
) -> HRESULT {
    register_progress(std::ptr::null(), monitor, context, callback, out)
}

pub extern "system" fn XPackageUnregisterInstallationProgressChanged(
    token: u64,
    wait: bool,
) -> bool {
    unregister_progress(std::ptr::null(), token, wait)
}

pub extern "system" fn XPackageGetCurrentProcessPackageIdentifier(
    size: usize,
    buffer: *mut u8,
) -> HRESULT {
    current_identifier(std::ptr::null(), size, buffer)
}

pub extern "system" fn XPackageIsPackagedProcess() -> bool {
    true
}

pub extern "system" fn XPackageGetUserLocale(size: usize, locale: *mut c_char) -> HRESULT {
    user_locale(std::ptr::null(), size, locale)
}

pub extern "system" fn XPackageFindChunkAvailability(
    id: *const c_char,
    selector_count: u32,
    selectors: *const c_void,
    out: *mut u32,
) -> HRESULT {
    find_availability(std::ptr::null(), id, selector_count, selectors, out)
}

pub extern "system" fn XPackageChangeChunkInstallOrder(
    id: *const c_char,
    count: u32,
    selectors: *const c_void,
) -> HRESULT {
    change_order(std::ptr::null(), id, count, selectors)
}

pub extern "system" fn XPackageInstallChunks(
    id: *const c_char,
    count: u32,
    selectors: *const c_void,
) -> HRESULT {
    install_chunks(std::ptr::null(), id, count, selectors)
}

pub extern "system" fn XPackageInstallChunksAsync(
    id: *const c_char,
    count: u32,
    selectors: *const c_void,
    interval_ms: u32,
    suppress_confirmation: bool,
    block: *mut AsyncBlock,
) -> HRESULT {
    install_chunks_async(
        std::ptr::null(),
        id,
        count,
        selectors,
        interval_ms,
        suppress_confirmation,
        block,
    )
}

pub extern "system" fn XPackageInstallChunksResult(
    block: *mut AsyncBlock,
    out: *mut *const c_void,
) -> HRESULT {
    install_chunks_result(std::ptr::null(), block, out)
}

pub extern "system" fn XPackageEstimateDownloadSize(
    id: *const c_char,
    count: u32,
    selectors: *const c_void,
    bytes: *mut u64,
    confirm: *mut bool,
) -> HRESULT {
    estimate_download(std::ptr::null(), id, count, selectors, bytes, confirm)
}

pub extern "system" fn XPackageUninstallChunks(
    id: *const c_char,
    count: u32,
    selectors: *const c_void,
) -> HRESULT {
    uninstall_chunks(std::ptr::null(), id, count, selectors)
}

pub extern "system" fn XPackageUninstallPackage(id: *const c_char) -> bool {
    uninstall_package(std::ptr::null(), id)
}

pub extern "system" fn XPackageGetPackageKind(id: *const c_char, out: *mut u32) -> HRESULT {
    let Some(id) = text(id) else {
        return NO_PACKAGE;
    };
    let Some(kind) = package_kind(&id) else {
        return NO_PACKAGE;
    };
    put(out, kind)
}

pub(crate) fn module() -> crate::HleModule {
    use crate::hle_export;
    crate::HleModule {
        name: "xpackage",
        dlls: &["xgameruntime.dll", "xpackage.dll"],
        exports: vec![
            hle_export!(XPackageEnumeratePackages),
            hle_export!(XPackageRegisterPackageInstalled),
            hle_export!(XPackageUnregisterPackageInstalled),
            hle_export!(XPackageMount),
            hle_export!(XPackageMountWithUiAsync),
            hle_export!(XPackageMountWithUiResult),
            hle_export!(XPackageGetMountPathSize),
            hle_export!(XPackageGetMountPath),
            hle_export!(XPackageCloseMountHandle),
            hle_export!(XPackageCreateInstallationMonitor),
            hle_export!(XPackageCloseInstallationMonitorHandle),
            hle_export!(XPackageGetInstallationProgress),
            hle_export!(XPackageUpdateInstallationMonitor),
            hle_export!(XPackageRegisterInstallationProgressChanged),
            hle_export!(XPackageUnregisterInstallationProgressChanged),
            hle_export!(XPackageGetCurrentProcessPackageIdentifier),
            hle_export!(XPackageIsPackagedProcess),
            hle_export!(XPackageGetUserLocale),
            hle_export!(XPackageFindChunkAvailability),
            hle_export!(XPackageChangeChunkInstallOrder),
            hle_export!(XPackageInstallChunks),
            hle_export!(XPackageInstallChunksAsync),
            hle_export!(XPackageInstallChunksResult),
            hle_export!(XPackageEstimateDownloadSize),
            hle_export!(XPackageUninstallChunks),
            hle_export!(XPackageUninstallPackage),
            hle_export!(XPackageGetPackageKind),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    static TEST_LOCK: StdMutex<()> = StdMutex::new(());

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "larp-xpackage-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn enumeration_mount_progress_and_registration_cover_addons() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = temp_dir("addon");
        let own_dir = root.join("own");
        let addon_dir = root.join("season-pack");
        std::fs::create_dir_all(&own_dir).unwrap();
        std::fs::create_dir_all(&addon_dir).unwrap();
        std::fs::write(own_dir.join("game.bin"), vec![0u8; 4]).unwrap();
        std::fs::write(addon_dir.join("dlc.bin"), vec![0u8; 8]).unwrap();
        configure(
            OwnPackage {
                identifier: identifier(),
                store_id: "GAME00000001".into(),
                content_dir: own_dir.clone(),
            },
            vec![AddonPackage {
                package_identifier: "9ADDON000001".into(),
                store_id: "9ADDON000001".into(),
                name: "Season Pack".into(),
                content_dir: addon_dir.clone(),
                title_id: Some(0x1A2B_3C4D),
                allowed_products: vec!["GAME00000001".into()],
                related_products: Vec::new(),
            }],
            None,
        );
        assert!(find_addon("9ADDON000001").is_some());
        assert!(find_addon("season-pack").is_some());
        assert_eq!(
            package_identifier_for_store("9addon000001").as_deref(),
            Some("9ADDON000001")
        );
        assert_eq!(
            store_id_for_package("9ADDON000001").as_deref(),
            Some("9ADDON000001")
        );

        unsafe extern "system" fn callback(
            context: *mut c_void,
            details: *const PackageDetails,
        ) -> bool {
            let names = unsafe { &mut *(context as *mut Vec<(String, u32)>) };
            let details = unsafe { &*details };
            let id = unsafe { std::ffi::CStr::from_ptr(details.package_identifier) }
                .to_string_lossy()
                .into_owned();
            names.push((id, details.kind));
            true
        }
        let mut seen: Vec<(String, u32)> = Vec::new();
        let context = (&raw mut seen).cast();
        assert_eq!(
            enumerate_packages_inner(1, context, callback as *const c_void),
            S_OK
        );
        assert_eq!(seen, vec![("9ADDON000001".to_string(), 1)]);
        assert_eq!(
            enumerate_packages_inner(0, context, callback as *const c_void),
            S_OK
        );
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].1, 0);

        let mut mount: *const c_void = std::ptr::null();
        let id = CString::new("9ADDON000001").unwrap();
        assert_eq!(
            XPackageMount(id.as_ptr(), &mut mount),
            S_OK
        );
        assert!(!mount.is_null());
        let mut size = 0usize;
        assert_eq!(XPackageGetMountPathSize(mount, &mut size), S_OK);
        let mut buffer = vec![0u8; size];
        assert_eq!(
            XPackageGetMountPath(mount, size, buffer.as_mut_ptr()),
            S_OK
        );
        let path = unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr().cast()) }
            .to_string_lossy()
            .into_owned();
        assert_eq!(PathBuf::from(path), addon_dir);
        XPackageCloseMountHandle(mount);

        let mut monitor: *const c_void = std::ptr::null();
        assert_eq!(
            XPackageCreateInstallationMonitor(
                id.as_ptr(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                &mut monitor
            ),
            S_OK
        );
        let mut progress = Progress {
            total_bytes: 0,
            installed_bytes: 0,
            launch_bytes: 0,
            launchable: false,
            completed: false,
        };
        XPackageGetInstallationProgress(monitor, &mut progress);
        assert_eq!(progress.total_bytes, 8);
        assert!(progress.completed && progress.launchable);
        assert!(!XPackageUpdateInstallationMonitor(monitor));
        XPackageCloseInstallationMonitorHandle(monitor);

        let mut token = 0u64;
        assert_eq!(
            register_installed_inner(
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::NonNull::<c_void>::dangling().as_ptr().cast_const(),
                &mut token
            ),
            S_OK
        );
        assert!(unregister_installed_inner(token, false));
        assert!(!unregister_installed_inner(token, false));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn disabled_addons_are_not_enumerated_or_mounted() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = temp_dir("disabled");
        let addon_dir = root.join("pack");
        std::fs::create_dir_all(&addon_dir).unwrap();
        configure(
            OwnPackage {
                identifier: identifier(),
                store_id: "GAME00000001".into(),
                content_dir: root.clone(),
            },
            vec![AddonPackage {
                package_identifier: "9ADDON000002".into(),
                store_id: "9ADDON000002".into(),
                name: "Disabled".into(),
                content_dir: addon_dir,
                title_id: None,
                allowed_products: Vec::new(),
                related_products: Vec::new(),
            }],
            Some(vec!["OTHER".into()]),
        );
        assert!(find_addon("9ADDON000002").is_none());
        let id = CString::new("9ADDON000002").unwrap();
        let mut mount: *const c_void = std::ptr::null();
        assert_eq!(XPackageMount(id.as_ptr(), &mut mount), NO_PACKAGE);
        assert!(mount.is_null());
        let _ = std::fs::remove_dir_all(root);
    }
}
