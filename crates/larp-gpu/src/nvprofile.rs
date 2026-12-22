//! The NVIDIA driver's shader heap setting for this program, written by
//! the program itself.
//!
//! NVIDIA's Windows driver keeps settings per application in profiles (its
//! driver settings database, by the program's file name) and applies a
//! process's profile to it. Setting [`SETTING`] is not in NVAPI's header:
//! its value is the size in bytes of the driver's heap for shaders, and with
//! the driver's default the title under the layer is reported to crash on
//! that driver. Until now each user set it by hand with NVIDIA Profile
//! Inspector (a profile, the setting, the program added to it). Those steps
//! are made here through NVAPI's driver settings calls, before the host
//! device is made:
//!
//! - The profile is the one the driver has for this program's path
//!   (`NvAPI_DRS_FindApplicationByName`): one a user made by hand is kept
//!   and used. With none, the program's file name is put into a profile of
//!   our own ([`PROFILE`]), made if it is not there, so a renamed program
//!   gets its own entry in the same profile.
//! - The heap is made no smaller than [`NEEDED`] (1024 MiB); a larger size
//!   already in the profile (for example 2048 MiB, `0x8000_0000`) is kept.
//!   The database is saved only when the profile or the value changed:
//!   every start after the first reads and writes nothing more.
//! - The change is the user's driver configuration: it stays when the
//!   program is gone, and is undone by deleting the profile (Profile
//!   Inspector, or the driver's own settings program).
//!
//! - Writing the database needs administrator rights: NVAPI refuses
//!   `NvAPI_DRS_SetSetting` to a user without them with
//!   `NVAPI_INVALID_USER_PRIVILEGE` (-137, `nvapi_lite_common.h`), and the
//!   game is not started as administrator. So the steps are also the
//!   command `larp nvprofile` ([`command`]), whose exit code says whether
//!   it needs those rights; the Windows package's `configure.cmd` runs it
//!   as the user and, where it says so, again as administrator (one prompt
//!   of Windows'), before the game is ever started. At each start the game
//!   takes the same steps ([`apply`]): with the setting there they read and
//!   write nothing.
//!
//! Not known: whether a write takes effect in the process that made it
//! (the driver may have read the profile already), so the line of a write
//! says that the next start has it for certain. Nothing is done under Wine,
//! whose driver has no such database, nor where the driver is not NVIDIA's.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

/// NVAPI's driver settings functions, by their numbers for
/// `nvapi_QueryInterface` (`nvapi_interface.h`).
const CREATE_SESSION: u32 = 0x0694_D52E;
const DESTROY_SESSION: u32 = 0xDAD9_CFF8;
const LOAD_SETTINGS: u32 = 0x375D_BD6B;
const SAVE_SETTINGS: u32 = 0xFCBC_7E14;
const CREATE_PROFILE: u32 = 0xCC17_6068;
const FIND_PROFILE_BY_NAME: u32 = 0x7E4A_9A0B;
const CREATE_APPLICATION: u32 = 0x4347_A9DE;
const FIND_APPLICATION_BY_NAME: u32 = 0xEEE5_66B2;
const SET_SETTING: u32 = 0x577D_D202;
const GET_SETTING: u32 = 0x73BF_8338;

/// The setting, and the size in bytes of the driver's shader heap that the
/// layer needs (1024 MiB). The value is a size, not flags: 2048 MiB is
/// `0x8000_0000`, so setting 1024 MiB as a bit would ask for 3 GiB.
const SETTING: u32 = 0x001A_BC0F;
const NEEDED: u32 = 0x4000_0000;

/// Standard NVIDIA Shader Cache Size DRS setting used when [`SETTING`] is not
/// exposed by the installed driver (621.47 answers `NVAPI_SETTING_NOT_FOUND`
/// / -160). The official header also names the setting `0x00AC8497`
/// ([`CACHE_SIZE`]), tried next if this id is unknown too.
const PS_SHADERDISKCACHE_MAX_SIZE: u32 = 0x0026_3603;

/// DRS settings written when `LARP_DRS_AUTO_TUNING=1`: an unlimited shader
/// cache and Low Latency Mode "On" (one pre-rendered frame, ULL enabled off).
const CACHE_SIZE: u32 = 0x00AC_8497;
const UNLIMITED: u32 = 0xFFFF_FFFF;
const PRERENDER_LIMIT: u32 = 0x007B_A09E;
const ULL_MODE: u32 = 0x0005_F543;
const ULL_ENABLE: u32 = 0x1083_5000;
const TUNING: [(u32, u32); 4] = [
    (CACHE_SIZE, UNLIMITED),
    (PRERENDER_LIMIT, 1),
    (ULL_MODE, 1),
    (ULL_ENABLE, 0),
];

/// The profile a program with none is put into.
const PROFILE: &str = "larp";

/// `NvAPI_Status` values with a meaning here.
const SETTING_NOT_FOUND: i32 = -160;
const PROFILE_NOT_FOUND: i32 = -163;
const EXECUTABLE_NOT_FOUND: i32 = -166;
const INVALID_USER_PRIVILEGE: i32 = -137;

/// `NvAPI_UnicodeString`.
type Text = [u16; 2048];

/// `NVDRS_PROFILE_V1`.
#[repr(C)]
struct Profile {
    version: u32,
    name: Text,
    gpu_support: u32,
    is_predefined: u32,
    applications: u32,
    settings: u32,
}

/// `NVDRS_APPLICATION_V1`.
#[repr(C)]
struct Application {
    version: u32,
    is_predefined: u32,
    name: Text,
    friendly_name: Text,
    launcher: Text,
}

/// A value of `NVDRS_SETTING_V1`: a union whose largest member is the
/// binary one (a length and 4096 bytes), packed to 4; a DWORD is its first
/// four bytes.
#[repr(C)]
struct Value {
    dword: u32,
    rest: [u8; 4096],
}

/// `NVDRS_SETTING_V1` (packed to 4, which these fields are without it).
#[repr(C)]
struct Setting {
    version: u32,
    name: Text,
    id: u32,
    /// `NVDRS_SETTING_TYPE`: 0 is a DWORD.
    kind: u32,
    location: u32,
    is_current_predefined: u32,
    is_predefined_valid: u32,
    predefined: Value,
    current: Value,
}

const _: () = assert!(
    size_of::<Profile>() == 4116 && size_of::<Application>() == 12296 && size_of::<Setting>() == 12320
);

type Handle = *mut c_void;

/// The functions, each with its signature from NVAPI's header.
struct Api {
    create_session: unsafe extern "C" fn(*mut Handle) -> i32,
    destroy_session: unsafe extern "C" fn(Handle) -> i32,
    load_settings: unsafe extern "C" fn(Handle) -> i32,
    save_settings: unsafe extern "C" fn(Handle) -> i32,
    create_profile: unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32,
    find_profile_by_name: unsafe extern "C" fn(Handle, *mut u16, *mut Handle) -> i32,
    create_application: unsafe extern "C" fn(Handle, Handle, *mut Application) -> i32,
    find_application_by_name: unsafe extern "C" fn(Handle, *mut u16, *mut Handle, *mut Application) -> i32,
    set_setting: unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32,
    get_setting: unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32,
}

/// A session of the settings database, ended when dropped.
struct Session<'a> {
    api: &'a Api,
    handle: Handle,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: the session this made.
        unsafe { (self.api.destroy_session)(self.handle) };
    }
}

/// One DRS auto-tuning setting that was unset or held another value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuned {
    pub id: u32,
    pub before: Option<u32>,
    pub now: u32,
}

/// The fallback used when the driver does not expose the shader heap setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// The standard Shader Cache Size DRS setting was used instead.
    ShaderCacheSize { id: u32, before: Option<u32>, now: u32 },
    /// Neither DRS setting was exposed; the user-mode shader cache was cleaned.
    UserCache { path: String, removed: u64 },
}

/// What [`write`] found or did.
pub struct Done {
    /// The program was in no profile and was put into [`PROFILE`].
    pub added: bool,
    /// The shader heap setting's value in the profile before, and now.
    pub before: u32,
    pub now: u32,
    /// Auto-tuning settings written with this call.
    pub tuned: Vec<Tuned>,
    /// Set when [`SETTING`] was unavailable and a fallback was applied.
    pub fallback: Option<Fallback>,
}

/// Why [`write`] did not finish: the step, and NVAPI's status where a call
/// refused (0 otherwise).
#[derive(Debug)]
struct Refused {
    why: String,
    status: i32,
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self { why, status: 0 }
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

/// `text` as NVAPI takes a string; `None` if it does not fit.
fn text(text: &str) -> Option<Box<Text>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out: Box<Text> = Box::new([0; 2048]);
    // One unit at least stays the terminator.
    out.get_mut(..units.len()).filter(|_| units.len() < 2048)?.copy_from_slice(&units);
    Some(out)
}

/// A structure of NVAPI's, zeroed.
fn zeroed<T>() -> Box<T> {
    // SAFETY: called for the structures above, plain integers throughout.
    Box::new(unsafe { std::mem::zeroed() })
}

/// The functions; `Err` where NVAPI or its driver is not there.
fn load() -> Result<Api, String> {
    let query = crate::reflex::interface()?;
    let find = |id: u32, name: &str| {
        // SAFETY: NVAPI's one export, which takes a function's number and
        // returns the function or null.
        let f = unsafe { query(id) };
        if f.is_null() { Err(format!("NVAPI has no {name}")) } else { Ok(f) }
    };
    // SAFETY: each is NVAPI's function of that number, with its signature
    // from NVAPI's header.
    let api = unsafe {
        Api {
            create_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Handle) -> i32>(find(
                CREATE_SESSION,
                "NvAPI_DRS_CreateSession",
            )?),
            destroy_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle) -> i32>(find(
                DESTROY_SESSION,
                "NvAPI_DRS_DestroySession",
            )?),
            load_settings: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle) -> i32>(find(
                LOAD_SETTINGS,
                "NvAPI_DRS_LoadSettings",
            )?),
            save_settings: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle) -> i32>(find(
                SAVE_SETTINGS,
                "NvAPI_DRS_SaveSettings",
            )?),
            create_profile: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32,
            >(find(CREATE_PROFILE, "NvAPI_DRS_CreateProfile")?),
            find_profile_by_name: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, *mut u16, *mut Handle) -> i32,
            >(find(FIND_PROFILE_BY_NAME, "NvAPI_DRS_FindProfileByName")?),
            create_application: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, Handle, *mut Application) -> i32,
            >(find(CREATE_APPLICATION, "NvAPI_DRS_CreateApplication")?),
            find_application_by_name: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, *mut u16, *mut Handle, *mut Application) -> i32,
            >(find(FIND_APPLICATION_BY_NAME, "NvAPI_DRS_FindApplicationByName")?),
            set_setting: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32>(
                find(SET_SETTING, "NvAPI_DRS_SetSetting")?,
            ),
            get_setting: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32,
            >(find(GET_SETTING, "NvAPI_DRS_GetSetting")?),
        }
    };
    Ok(api)
}

/// `Ok` for status 0, else the call and its status.
fn ok(status: i32, call: &str) -> Result<(), Refused> {
    if status == 0 { Ok(()) } else { Err(Refused { why: format!("{call}: status {status}"), status }) }
}

fn auto_tune_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value.trim();
        value == "1"
            || value.eq_ignore_ascii_case("on")
            || value.eq_ignore_ascii_case("true")
            || value.eq_ignore_ascii_case("yes")
    })
}

fn auto_tune_from_env() -> bool {
    auto_tune_enabled(std::env::var("LARP_DRS_AUTO_TUNING").ok().as_deref())
}

/// The F10/file choice wins; else the environment's setting when recognized.
/// Only called for an NVIDIA adapter (before the host device is made).
fn auto_tune_requested() -> bool {
    crate::nvidia::choice(
        crate::nvidia::configured(crate::nvidia::Switch::DrsAutoTuning),
        crate::nvidia::env_value("LARP_DRS_AUTO_TUNING", false),
    )
    .unwrap_or(false)
}

fn get_dword(api: &Api, session: &Session<'_>, profile: Handle, id: u32) -> Result<Option<u32>, Refused> {
    let mut setting = zeroed::<Setting>();
    setting.version = crate::reflex::version::<Setting>();
    // SAFETY: the session, the profile and an out structure.
    let status = unsafe { (api.get_setting)(session.handle, profile, id, &mut *setting) };
    match status {
        0 if setting.kind == 0 => Ok(Some(setting.current.dword)),
        0 => Err(format!("the setting is of type {}, not a DWORD", setting.kind).into()),
        SETTING_NOT_FOUND => Ok(None),
        _ => Err(Refused { why: format!("NvAPI_DRS_GetSetting: status {status}"), status }),
    }
}

fn set_dword(api: &Api, session: &Session<'_>, profile: Handle, id: u32, value: u32) -> Result<(), Refused> {
    let mut setting = zeroed::<Setting>();
    setting.version = crate::reflex::version::<Setting>();
    setting.id = id;
    setting.current.dword = value;
    // SAFETY: the session, the profile and the setting.
    ok(unsafe { (api.set_setting)(session.handle, profile, &mut *setting) }, "NvAPI_DRS_SetSetting")
}

/// The shader heap for a profile whose setting is `before`: at least
/// [`NEEDED`], keeping a larger size the profile already has.
fn raised_heap(before: u32) -> u32 {
    before.max(NEEDED)
}

/// Gives the setting of this program's profile (the module's comment) a
/// heap of at least [`NEEDED`], through `api`; with `auto_tune` also writes
/// [`TUNING`].
fn write(api: &Api, auto_tune: bool) -> Result<Done, Refused> {
    let cache = user_cache_dir();
    write_with(api, auto_tune, cache.as_deref())
}

fn write_with(api: &Api, auto_tune: bool, user_cache: Option<&Path>) -> Result<Done, Refused> {
    let path = std::env::current_exe().map_err(|e| format!("the program's path: {e}"))?;
    let file = path.file_name().and_then(|n| n.to_str()).ok_or("the program's file name is not text")?;
    let mut full = path.to_str().and_then(text).ok_or("the program's path does not fit an NVAPI string")?;
    let name = text(file).ok_or("the program's file name does not fit an NVAPI string")?;

    let mut handle: Handle = std::ptr::null_mut();
    // SAFETY: an out pointer for the session's handle.
    ok(unsafe { (api.create_session)(&mut handle) }, "NvAPI_DRS_CreateSession")?;
    let session = Session { api, handle };
    // SAFETY: the session.
    ok(unsafe { (api.load_settings)(session.handle) }, "NvAPI_DRS_LoadSettings")?;

    // The profile the driver has for this program, else ours with the
    // program put into it.
    let mut profile: Handle = std::ptr::null_mut();
    let mut application = zeroed::<Application>();
    application.version = crate::reflex::version::<Application>();
    // SAFETY: the session, a terminated string of NVAPI's length, and out
    // pointers for the profile and the application's record.
    let found =
        unsafe { (api.find_application_by_name)(session.handle, full.as_mut_ptr(), &mut profile, &mut *application) };
    let added = found == EXECUTABLE_NOT_FOUND;
    if added {
        let mut ours = text(PROFILE).expect("a short name");
        // SAFETY: the session, a terminated string and an out pointer.
        let status = unsafe { (api.find_profile_by_name)(session.handle, ours.as_mut_ptr(), &mut profile) };
        if status == PROFILE_NOT_FOUND {
            let mut made = zeroed::<Profile>();
            made.version = crate::reflex::version::<Profile>();
            made.name = *ours;
            // SAFETY: the session, the profile's description and an out pointer.
            ok(unsafe { (api.create_profile)(session.handle, &mut *made, &mut profile) }, "NvAPI_DRS_CreateProfile")?;
        } else {
            ok(status, "NvAPI_DRS_FindProfileByName")?;
        }
        let mut application = zeroed::<Application>();
        application.version = crate::reflex::version::<Application>();
        application.name = *name;
        // SAFETY: the session, the profile and the application's record.
        ok(
            unsafe { (api.create_application)(session.handle, profile, &mut *application) },
            "NvAPI_DRS_CreateApplication",
        )?;
    } else {
        ok(found, "NvAPI_DRS_FindApplicationByName")?;
    }

    let mut changed = added;
    let (before, now, fallback) = match apply_shader_heap(api, &session, profile)? {
        Some((before, now)) => {
            changed |= now != before;
            (before, now, None)
        }
        None => match apply_fallback(api, &session, profile, user_cache)? {
            AppliedFallback::CacheSize { id, before, now } => {
                changed |= before != Some(now);
                (before.unwrap_or(0), now, Some(Fallback::ShaderCacheSize { id, before, now }))
            }
            AppliedFallback::UserCache { path, removed } => {
                (0, 0, Some(Fallback::UserCache { path, removed }))
            }
        },
    };
    let mut tuned = Vec::new();
    if auto_tune {
        for &(id, value) in &TUNING {
            let before = get_dword(api, &session, profile, id)?;
            if before == Some(value) {
                continue;
            }
            match set_dword(api, &session, profile, id, value) {
                Ok(()) => {
                    tuned.push(Tuned { id, before, now: value });
                    changed = true;
                }
                Err(e) if e.status == SETTING_NOT_FOUND => {
                    tracing::debug!(
                        setting = format_args!("{id:#010x}"),
                        "NVIDIA driver profile: a DRS auto-tuning setting is not exposed by this driver"
                    );
                }
                Err(e) => return Err(e),
            }
        }
    }
    if changed {
        // SAFETY: the session.
        ok(unsafe { (api.save_settings)(session.handle) }, "NvAPI_DRS_SaveSettings")?;
    }
    Ok(Done { added, before, now, tuned, fallback })
}

/// Applies [`SETTING`], or `None` when the installed driver does not expose
/// it (`NVAPI_SETTING_NOT_FOUND` from GetSetting or SetSetting).
fn apply_shader_heap(
    api: &Api,
    session: &Session<'_>,
    profile: Handle,
) -> Result<Option<(u32, u32)>, Refused> {
    match get_dword(api, session, profile, SETTING)? {
        Some(before) => {
            let now = raised_heap(before);
            if now == before {
                return Ok(Some((before, now)));
            }
            match set_dword(api, session, profile, SETTING, now) {
                Ok(()) => Ok(Some((before, now))),
                Err(e) if e.status == SETTING_NOT_FOUND => Ok(None),
                Err(e) => Err(e),
            }
        }
        None => match set_dword(api, session, profile, SETTING, NEEDED) {
            Ok(()) => Ok(Some((0, NEEDED))),
            Err(e) if e.status == SETTING_NOT_FOUND => Ok(None),
            Err(e) => Err(e),
        },
    }
}

enum AppliedFallback {
    CacheSize { id: u32, before: Option<u32>, now: u32 },
    UserCache { path: String, removed: u64 },
}

/// Fallback when the driver no longer exposes the shader heap setting: raise
/// the standard NVIDIA Shader Cache Size setting, or clean the user-mode
/// shader cache when neither DRS setting is available.
fn apply_fallback(
    api: &Api,
    session: &Session<'_>,
    profile: Handle,
    user_cache: Option<&Path>,
) -> Result<AppliedFallback, Refused> {
    for id in [PS_SHADERDISKCACHE_MAX_SIZE, CACHE_SIZE] {
        if let Some(before) = get_dword(api, session, profile, id)? {
            if before == UNLIMITED {
                return Ok(AppliedFallback::CacheSize { id, before: Some(before), now: UNLIMITED });
            }
            match set_dword(api, session, profile, id, UNLIMITED) {
                Ok(()) => return Ok(AppliedFallback::CacheSize { id, before: Some(before), now: UNLIMITED }),
                Err(e) if e.status == SETTING_NOT_FOUND => continue,
                Err(e) => return Err(e),
            }
        }
        match set_dword(api, session, profile, id, UNLIMITED) {
            Ok(()) => return Ok(AppliedFallback::CacheSize { id, before: None, now: UNLIMITED }),
            Err(e) if e.status == SETTING_NOT_FOUND => continue,
            Err(e) => return Err(e),
        }
    }
    let (path, removed) = match user_cache {
        Some(dir) => (dir.display().to_string(), clean_user_cache_dir(dir)),
        None => (String::new(), 0),
    };
    Ok(AppliedFallback::UserCache { path, removed })
}

fn user_cache_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|dir| dir.join("NVIDIA").join("DXCache"))
}

/// Removes the files in the user-mode NVIDIA DX shader cache folder once per
/// cache folder (a marker beside it records the cleanup), so later launches
/// keep newly prewarmed shader cache entries. Missing or unreadable folders
/// are left alone.
fn clean_user_cache_dir(dir: &Path) -> u64 {
    let marker = dir.with_file_name(format!(
        "{}.koelsch-cleaned",
        dir.file_name().and_then(|name| name.to_str()).unwrap_or("DXCache")
    ));
    if marker.exists() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if !kind.is_file() {
            continue;
        }
        if std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    if let Some(parent) = marker.parent() {
        let _ = std::fs::create_dir_all(parent);
        let _ = std::fs::write(&marker, b"koelsch nvprofile cleaned this user shader cache\n");
    }
    removed
}

/// What [`ensure`] found or did.
pub enum Outcome {
    /// No NVAPI driver settings here (Wine, another card's driver): why.
    NotHere(String),
    /// The heap was at least [`NEEDED`] in the profile already: the setting's value.
    Set(u32),
    /// The heap was written or the program was added to its profile.
    Written(Done),
    /// A step failed: why, and whether it was refused for want of
    /// administrator rights.
    Refused { why: String, needs_administrator: bool },
}

/// Gives this program's profile a shader heap of at least [`NEEDED`] (the
/// module's comment), saying what was found or done. `LARP_DRS_AUTO_TUNING=1`
/// also writes [`TUNING`].
pub fn ensure() -> Outcome {
    ensure_with(auto_tune_requested())
}

fn ensure_with(auto_tune: bool) -> Outcome {
    // GPU unit tests can create a real host. Keep the test executable out
    // of the driver's settings database (hodenbaer #1496, 15fe5a33).
    if cfg!(test) {
        return Outcome::NotHere("driver profile changes disabled in GPU tests".to_owned());
    }
    if crate::host::on_wine() {
        return Outcome::NotHere("under Wine, whose driver has no settings database".to_owned());
    }
    let api = match load() {
        Ok(api) => api,
        Err(why) => return Outcome::NotHere(why),
    };
    match write(&api, auto_tune) {
        Ok(done) if done.fallback.is_none() && !done.added && done.before == done.now && done.tuned.is_empty() => {
            Outcome::Set(done.now)
        }
        Ok(done) => Outcome::Written(done),
        Err(Refused { why, status }) => Outcome::Refused { why, needs_administrator: status == INVALID_USER_PRIVILEGE },
    }
}

#[test]
fn shader_heap_is_a_size_and_a_larger_heap_is_kept() {
    assert_eq!(raised_heap(0), NEEDED);
    assert_eq!(raised_heap(0x1000_0000), NEEDED);
    assert_eq!(raised_heap(0x2000_0000), NEEDED);
    assert_eq!(raised_heap(NEEDED), NEEDED);
    assert_eq!(raised_heap(0x8000_0000), 0x8000_0000);
    assert_eq!(raised_heap(0xC000_0000), 0xC000_0000);
}

#[test]
fn auto_tuning_uses_unlimited_cache_and_low_latency_on() {
    assert_eq!(
        TUNING,
        [
            (0x00AC_8497, u32::MAX),
            (0x007B_A09E, 1),
            (0x0005_F543, 1),
            (0x1083_5000, 0),
        ]
    );
    for on in ["1", " on ", "TRUE", "yes"] {
        assert!(auto_tune_enabled(Some(on)), "{on}");
    }
    for off in [None, Some(""), Some("0"), Some("off"), Some("false"), Some("no")] {
        assert!(!auto_tune_enabled(off), "{off:?}");
    }
}

#[test]
fn gpu_tests_leave_the_driver_profile_alone() {
    assert!(matches!(ensure(), Outcome::NotHere(why) if why == "driver profile changes disabled in GPU tests"));
}

/// Before the host device is made: the setting is in this program's driver
/// profile from here on (the module's comment). What was found or done is
/// said in one line; a failure leaves the steps to the user.
pub(crate) fn apply() {
    let setting = format_args!("{SETTING:#010x}");
    match ensure() {
        Outcome::NotHere(why) => tracing::debug!(why, "NVIDIA driver profile: nothing set, no NVAPI driver settings here"),
        Outcome::Set(now) => {
            tracing::info!(%setting, value = format_args!("{now:#010x}"), "NVIDIA driver profile: the shader heap setting is set");
        }
        Outcome::Written(Done { added, before, now, tuned, fallback }) => {
            match fallback {
                Some(Fallback::ShaderCacheSize { id, before: cache_before, now: cache_now }) => tracing::warn!(
                    %setting,
                    cache_setting = format_args!("{id:#010x}"),
                    cache_before = cache_before.map(|value| format!("{value:#010x}")),
                    cache_now = format_args!("{cache_now:#010x}"),
                    program_added_to_profile = added.then_some(PROFILE),
                    "NVIDIA driver profile: the shader heap setting is not exposed by this driver; the standard \
                     shader cache size setting was written for this program instead"
                ),
                Some(Fallback::UserCache { path, removed }) => tracing::warn!(
                    %setting,
                    %path,
                    removed,
                    program_added_to_profile = added.then_some(PROFILE),
                    "NVIDIA driver profile: the shader heap and standard shader cache DRS settings are not exposed \
                     by this driver; cleaned the user-mode shader cache as a fallback"
                ),
                None => tracing::info!(
                    %setting,
                    before = format_args!("{before:#010x}"),
                    now = format_args!("{now:#010x}"),
                    program_added_to_profile = added.then_some(PROFILE),
                    "NVIDIA driver profile: the shader heap setting was written for this program; the driver may have read \
                     the profile before this, the next start has it for certain"
                ),
            }
            if !tuned.is_empty() {
                let list = tuned
                    .iter()
                    .map(|t| format!("{:#010x} -> {:#010x}", t.id, t.now))
                    .collect::<Vec<_>>()
                    .join(", ");
                tracing::info!(settings = %list, "NVIDIA driver profile: DRS auto-tuning settings written");
            }
        }
        Outcome::Refused { why, needs_administrator: true } => tracing::warn!(
            %setting,
            needed_mb = NEEDED >> 20,
            why,
            "NVIDIA driver profile: the shader heap setting is not set, and writing it needs administrator rights: \
             run `larp nvprofile` as administrator once (the package's configure.cmd does, with one prompt), or set \
             it by hand in this program's profile (NVIDIA Profile Inspector)"
        ),
        Outcome::Refused { why, needs_administrator: false } => tracing::warn!(
            %setting,
            needed_mb = NEEDED >> 20,
            why,
            "NVIDIA driver profile: the shader heap setting could not be written; set it by hand in this program's \
             profile (NVIDIA Profile Inspector)"
        ),
    }
}

/// `larp nvprofile`: [`ensure`], said in one line on standard output. The
/// exit code: 0 the setting is set (now or before), 1 a step failed, 2 the
/// write needs administrator rights, 3 nothing to do here (no NVIDIA
/// driver settings).
pub fn command() -> i32 {
    command_with(false)
}

/// `larp nvprofile --drs-auto-tune`: like [`command`], and also writes the
/// DRS auto-tuning settings when `drs_auto_tune` or the environment asks.
pub fn command_with(drs_auto_tune: bool) -> i32 {
    let auto_tune = drs_auto_tune || auto_tune_from_env();
    let path = std::env::current_exe().map_or_else(|_| "this program".to_owned(), |p| p.display().to_string());
    match ensure_with(auto_tune) {
        Outcome::NotHere(why) => {
            println!("NVIDIA driver profile: nothing to set here ({why})");
            3
        }
        Outcome::Set(now) => {
            if auto_tune {
                println!(
                    "NVIDIA driver profile: the shader heap and DRS auto-tuning settings are set for {path} ({SETTING:#010x} = {now:#010x})"
                );
            } else {
                println!(
                    "NVIDIA driver profile: the shader heap setting is set for {path} ({SETTING:#010x} = {now:#010x})"
                );
            }
            0
        }
        Outcome::Written(Done { added, before, now, tuned, fallback }) => {
            let profile = if added { format!(" in profile \"{PROFILE}\", the program added to it") } else { String::new() };
            match fallback {
                Some(Fallback::ShaderCacheSize { id, before: cache_before, now: cache_now }) => {
                    let cache_before = cache_before.map_or_else(|| "unset".to_owned(), |value| format!("{value:#010x}"));
                    println!(
                        "NVIDIA driver profile: shader heap setting {SETTING:#010x} is not exposed by this driver; \
                         shader cache size setting {id:#010x} set for {path}{profile} ({cache_before} -> {cache_now:#010x})"
                    );
                }
                Some(Fallback::UserCache { path: cache_path, removed }) => {
                    println!(
                        "NVIDIA driver profile: shader heap and shader cache DRS settings are not exposed by this \
                         driver; cleaned {removed} user shader cache files in {cache_path} for {path}{profile}"
                    );
                }
                None => println!(
                    "NVIDIA driver profile: the shader heap setting written for {path}{profile} ({SETTING:#010x}: \
                     {before:#010x} -> {now:#010x})"
                ),
            }
            for t in tuned {
                let before = t.before.map_or_else(|| "unset".to_owned(), |v| format!("{v:#010x}"));
                println!(
                    "NVIDIA driver profile: DRS auto-tuning {:#010x}: {before} -> {:#010x}",
                    t.id, t.now
                );
            }
            0
        }
        Outcome::Refused { why, needs_administrator } => {
            if needs_administrator {
                println!("NVIDIA driver profile: writing the shader heap setting needs administrator rights ({why})");
                2
            } else {
                println!("NVIDIA driver profile: the shader heap setting could not be written ({why})");
                1
            }
        }
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;
    use std::collections::{HashMap, HashSet};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        primary: bool,
        reject_primary_set: bool,
        supported: HashSet<u32>,
        values: HashMap<u32, u32>,
        saved: bool,
        sets: Vec<(u32, u32)>,
    }

    static STATE: Mutex<Option<Fake>> = Mutex::new(None);
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn reset(fake: Fake) {
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(fake);
    }

    fn take() -> Fake {
        STATE.lock().unwrap_or_else(|e| e.into_inner()).take().expect("fake state")
    }

    fn supported(ids: &[u32]) -> Fake {
        Fake { supported: ids.iter().copied().collect(), ..Fake::default() }
    }

    unsafe extern "C" fn fake_create_session(handle: *mut Handle) -> i32 {
        unsafe { *handle = 1 as Handle };
        0
    }
    unsafe extern "C" fn fake_destroy_session(_: Handle) -> i32 {
        0
    }
    unsafe extern "C" fn fake_load_settings(_: Handle) -> i32 {
        0
    }
    unsafe extern "C" fn fake_save_settings(_: Handle) -> i32 {
        if let Some(fake) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            fake.saved = true;
        }
        0
    }
    unsafe extern "C" fn fake_create_profile(_: Handle, _: *mut Profile, out: *mut Handle) -> i32 {
        unsafe { *out = 2 as Handle };
        0
    }
    unsafe extern "C" fn fake_find_profile_by_name(_: Handle, _: *mut u16, out: *mut Handle) -> i32 {
        unsafe { *out = 2 as Handle };
        0
    }
    unsafe extern "C" fn fake_create_application(_: Handle, _: Handle, _: *mut Application) -> i32 {
        0
    }
    unsafe extern "C" fn fake_find_application_by_name(
        _: Handle,
        _: *mut u16,
        out: *mut Handle,
        _: *mut Application,
    ) -> i32 {
        unsafe { *out = 2 as Handle };
        0
    }
    unsafe extern "C" fn fake_set_setting(_: Handle, _: Handle, setting: *mut Setting) -> i32 {
        let setting = unsafe { &*setting };
        let (id, value) = (setting.id, setting.current.dword);
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(fake) = guard.as_mut() else { return SETTING_NOT_FOUND };
        fake.sets.push((id, value));
        if id == SETTING {
            return if fake.primary && !fake.reject_primary_set { 0 } else { SETTING_NOT_FOUND };
        }
        if fake.supported.contains(&id) { 0 } else { SETTING_NOT_FOUND }
    }
    unsafe extern "C" fn fake_get_setting(_: Handle, _: Handle, id: u32, out: *mut Setting) -> i32 {
        let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(fake) = guard.as_mut() else { return SETTING_NOT_FOUND };
        let exposed = if id == SETTING { fake.primary } else { fake.supported.contains(&id) };
        if !exposed {
            return SETTING_NOT_FOUND;
        }
        let value = fake.values.get(&id).copied().unwrap_or(0);
        let out = unsafe { &mut *out };
        out.kind = 0;
        out.current.dword = value;
        0
    }

    fn api() -> Api {
        Api {
            create_session: fake_create_session,
            destroy_session: fake_destroy_session,
            load_settings: fake_load_settings,
            save_settings: fake_save_settings,
            create_profile: fake_create_profile,
            find_profile_by_name: fake_find_profile_by_name,
            create_application: fake_create_application,
            find_application_by_name: fake_find_application_by_name,
            set_setting: fake_set_setting,
            get_setting: fake_get_setting,
        }
    }

    #[test]
    fn fallback_id_is_the_standard_shader_cache_size_setting() {
        assert_eq!(PS_SHADERDISKCACHE_MAX_SIZE, 0x0026_3603);
        assert_eq!(UNLIMITED, u32::MAX);
    }

    #[test]
    fn missing_shader_heap_falls_back_to_standard_shader_cache_size() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset(supported(&[PS_SHADERDISKCACHE_MAX_SIZE]));
        let done = write_with(&api(), false, None).unwrap();
        assert_eq!(
            done.fallback,
            Some(Fallback::ShaderCacheSize {
                id: PS_SHADERDISKCACHE_MAX_SIZE,
                before: Some(0),
                now: UNLIMITED,
            })
        );
        assert_eq!((done.before, done.now), (0, UNLIMITED));
        let fake = take();
        assert!(fake.saved);
        assert!(fake.sets.contains(&(SETTING, NEEDED)), "the heap setting is tried first");
        assert!(fake.sets.contains(&(PS_SHADERDISKCACHE_MAX_SIZE, UNLIMITED)));
    }

    #[test]
    fn set_setting_not_found_after_a_visible_primary_falls_back() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset(Fake {
            primary: true,
            reject_primary_set: true,
            supported: HashSet::from([CACHE_SIZE]),
            values: HashMap::from([(SETTING, 0), (CACHE_SIZE, 0)]),
            ..Fake::default()
        });
        let done = write_with(&api(), false, None).unwrap();
        assert_eq!(
            done.fallback,
            Some(Fallback::ShaderCacheSize {
                id: CACHE_SIZE,
                before: Some(0),
                now: UNLIMITED,
            })
        );
        let fake = take();
        assert!(fake.saved);
        assert!(fake.sets.contains(&(SETTING, NEEDED)), "the primary write was attempted first");
        assert!(fake.sets.contains(&(CACHE_SIZE, UNLIMITED)));
    }

    #[test]
    fn missing_alias_falls_back_to_the_official_cache_size_id() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset(supported(&[CACHE_SIZE]));
        let done = write_with(&api(), false, None).unwrap();
        assert_eq!(
            done.fallback,
            Some(Fallback::ShaderCacheSize { id: CACHE_SIZE, before: Some(0), now: UNLIMITED })
        );
        let fake = take();
        assert!(fake.saved);
        assert!(fake.sets.contains(&(CACHE_SIZE, UNLIMITED)));
    }

    #[test]
    fn missing_drs_settings_clean_the_user_shader_cache() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset(Fake::default());
        let root = std::env::temp_dir().join(format!("larp-nvprofile-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("keep")).unwrap();
        std::fs::write(root.join("one.nvph"), b"one").unwrap();
        std::fs::write(root.join("two.bin"), b"two").unwrap();
        std::fs::write(root.join("keep").join("nested.nvph"), b"nested").unwrap();
        let done = write_with(&api(), false, Some(&root)).unwrap();
        assert_eq!(
            done.fallback,
            Some(Fallback::UserCache { path: root.display().to_string(), removed: 2 })
        );
        assert!(!root.join("one.nvph").exists());
        assert!(!root.join("two.bin").exists());
        assert!(root.join("keep").join("nested.nvph").is_file(), "subfolders are left alone");
        let fake = take();
        assert!(!fake.saved, "nothing was written to the driver profile");
        // A later launch keeps newly prewarmed entries: the cleanup is one-time.
        std::fs::write(root.join("three.nvph"), b"three").unwrap();
        let again = write_with(&api(), false, Some(&root)).unwrap();
        assert_eq!(
            again.fallback,
            Some(Fallback::UserCache { path: root.display().to_string(), removed: 0 })
        );
        assert!(root.join("three.nvph").is_file(), "the cache is not wiped on every launch");
        let marker = root.with_file_name(format!(
            "{}.koelsch-cleaned",
            root.file_name().unwrap().to_str().unwrap()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn existing_shader_heap_is_still_used_when_exposed() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset(Fake { primary: true, ..Fake::default() });
        let done = write_with(&api(), false, None).unwrap();
        assert_eq!(done.fallback, None);
        assert_eq!((done.before, done.now), (0, NEEDED));
        let fake = take();
        assert!(fake.saved);
        assert_eq!(fake.sets, [(SETTING, NEEDED)]);

        reset(Fake {
            primary: true,
            values: HashMap::from([(SETTING, 0x8000_0000)]),
            ..Fake::default()
        });
        let done = write_with(&api(), false, None).unwrap();
        assert_eq!(done.fallback, None);
        assert_eq!((done.before, done.now), (0x8000_0000, 0x8000_0000));
        let fake = take();
        assert!(!fake.saved);
        assert!(fake.sets.is_empty());
    }

    #[test]
    fn fallback_cache_size_already_unlimited_is_not_rewritten() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset(Fake {
            supported: HashSet::from([PS_SHADERDISKCACHE_MAX_SIZE]),
            values: HashMap::from([(PS_SHADERDISKCACHE_MAX_SIZE, UNLIMITED)]),
            ..Fake::default()
        });
        let done = write_with(&api(), false, None).unwrap();
        assert_eq!(
            done.fallback,
            Some(Fallback::ShaderCacheSize {
                id: PS_SHADERDISKCACHE_MAX_SIZE,
                before: Some(UNLIMITED),
                now: UNLIMITED,
            })
        );
        let fake = take();
        assert!(!fake.saved);
        assert!(!fake.sets.contains(&(PS_SHADERDISKCACHE_MAX_SIZE, UNLIMITED)));
    }
}
