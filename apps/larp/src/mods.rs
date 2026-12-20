//! Native mods: every `.dll` and `.asi` in the `mods` folder beside
//! `koelsch.exe` (and in `LARP_MODS_DIR`, when set) is loaded before the title
//! starts. Ported from LarpCity's `apps/larp/src/mods.rs` (the `mods\`
//! loader; its MFG Unlocker, `winmm.dll` and host-name parts are not part of
//! this port). `LARP_NO_MODS=1` turns it off.
//!
//! `LARP_ULTRAWIDE=1` (the launcher's Ultrawide toggle) starts the built-in
//! VI-Ultrawide by outcome (github.com/outcome/VI-Ultrawide, crate
//! `larp-ultrawide`), its options in `ultrawide\uw-options.ini`. Choosing 3440x1440
//! or a 16:10 preset through `LARP_RESOLUTION` starts only the resolution,
//! aspect and UI patches at the requested size.
//!
//! The `.asi` files beside a plugin host ([`ASI_HOSTS`], ViceHook) are left
//! to that host, which loads them itself once it has loaded; if it fails to
//! load, they are loaded here as without it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Plugin hosts that load the `.asi` files beside them themselves.
const ASI_HOSTS: &[&str] = &["vicehook.dll"];

/// What happened to one mod file in [`load_folders`].
#[derive(Debug, PartialEq, Eq)]
enum ModEvent {
    /// Loaded.
    Loaded(PathBuf),
    /// `LoadLibraryW` failed with this Windows error.
    Failed(PathBuf, u32),
    /// An `.asi` beside a plugin host that loaded: the host loads it. Loaded
    /// here as well, it would run twice, or fail with error 126 when it sorts
    /// before the host DLL it imports.
    LeftToHost { asi: PathBuf, host: PathBuf },
}

#[cfg(windows)]
fn load_library(path: &Path) -> Result<(), u32> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
        fn GetLastError() -> u32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: a NUL-terminated UTF-16 path; the module stays loaded for the process.
    let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
    if handle.is_null() {
        // SAFETY: plain query of this thread's last error.
        Err(unsafe { GetLastError() })
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn load_library(_path: &Path) -> Result<(), u32> {
    Err(0)
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Collect `.dll` and `.asi` files from every subfolder, not only the top
/// level. Symlinked directories are followed once by canonical path.
fn collect_mods(dir: &Path) -> Vec<PathBuf> {
    fn visit(dir: &Path, depth: usize, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
        if depth > 32 {
            return;
        }
        let key = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
        if !seen.insert(key) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                visit(&path, depth + 1, seen, out);
            } else if meta.is_file() && (has_ext(&path, "dll") || has_ext(&path, "asi")) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    visit(dir, 0, &mut seen, &mut out);
    out
}

fn file_stem(path: &Path) -> String {
    path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Loads the mods of `folders` (each one's `.dll` and `.asi` files, the
/// folders in search order) with `load`, by file name within a folder, a file
/// name already seen in an earlier folder skipped, and tells `event` what
/// happened to each. In a folder with a plugin host, the `.asi` files wait
/// for the host's result: left to the host once it has loaded, else loaded
/// after it, as without a host.
fn load_folders(folders: Vec<Vec<PathBuf>>, mut load: impl FnMut(&Path) -> Result<(), u32>, mut event: impl FnMut(ModEvent)) {
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase());
    let mut seen: HashSet<String> = HashSet::new();
    let mut load_one = |path: PathBuf, event: &mut dyn FnMut(ModEvent)| -> bool {
        match load(&path) {
            Ok(()) => {
                event(ModEvent::Loaded(path));
                true
            }
            Err(code) => {
                event(ModEvent::Failed(path, code));
                false
            }
        }
    };
    for mut files in folders {
        files.sort();
        let host = files
            .iter()
            .find(|p| lower(p).is_some_and(|n| ASI_HOSTS.contains(&n.as_str()) && !seen.contains(&n)))
            .cloned();
        let mut waiting: Vec<PathBuf> = Vec::new();
        let mut host_loaded = false;
        for path in files {
            let Some(name) = lower(&path) else { continue };
            if !seen.insert(name) {
                continue;
            }
            if host.is_some() && has_ext(&path, "asi") {
                waiting.push(path);
            } else if host.as_ref() == Some(&path) {
                host_loaded = load_one(path, &mut event);
            } else {
                load_one(path, &mut event);
            }
        }
        for asi in waiting {
            match &host {
                Some(host) if host_loaded => event(ModEvent::LeftToHost { asi, host: host.clone() }),
                _ => {
                    load_one(asi, &mut event);
                }
            }
        }
    }
}

/// Builds the mod search order. Existing sources keep their priority:
/// `LARP_MODS_DIR`, then `mods` beside the executable, then a per-title folder
/// when configured. Duplicate paths are skipped, so existing default mods
/// always win a name collision with a title mod.
fn mod_dirs_for(extra: Option<std::ffi::OsString>, title: Option<std::ffi::OsString>, exe: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let home = std::env::var_os("KOELSCH_HOME")
        .filter(|value| !value.is_empty())
        .map(|root| PathBuf::from(root).join("mods"));
    for dir in [extra, home.map(Into::into), exe.map(|exe| exe.join("mods")).map(Into::into), title] {
        if let Some(dir) = dir.filter(|v| !v.is_empty()) {
            let dir = PathBuf::from(dir);
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// Pending resolution patches. The title can still report a listed size
/// when the mod renders to a different output and UI target.
#[derive(Clone, Copy)]
pub struct UltrawideTarget {
    pub output: (u32, u32),
    pub ui: (u32, u32),
    pub hosted: bool,
}

static ULTRAWIDE_TARGET: std::sync::OnceLock<UltrawideTarget> = std::sync::OnceLock::new();

pub fn ultrawide_target() -> Option<UltrawideTarget> {
    ULTRAWIDE_TARGET.get().copied()
}

/// Starts the built-in VI-Ultrawide ([`larp_ultrawide`]) when
/// `LARP_ULTRAWIDE=1`, its options in `ultrawide\uw-options.ini` beside the
/// executable; or, for a Resolution the title does not list
/// ([`unlisted_resolution`], 3440x1440 or 16:10), only its resolution, aspect and UI
/// patches at that size, whatever the toggle says: the ini is not used
/// then, and the back-buffer block, heaps and page pool stay this layer's
/// (`hooks` capacities and `backbuffer_budget`, sized from that output).
/// `game_dir` is the title's folder (its version check).
pub fn start_ultrawide(game_dir: Option<&Path>) {
    let toggled = std::env::var("LARP_ULTRAWIDE").is_ok_and(|v| v.trim() == "1");
    let custom = unlisted_resolution();
    if !toggled && custom.is_none() {
        return;
    }
    let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("ultrawide"))) else {
        return;
    };
    let started = larp_ultrawide::start_at(dir, game_dir.map(Path::to_path_buf), custom);
    if started.patching
        && let Some(output) = started.res
    {
        let _ = ULTRAWIDE_TARGET.set(UltrawideTarget {
            output,
            ui: started.ui.unwrap_or(output),
            hosted: started.hosted,
        });
        larp_hle::settings::any_size_patches(larp_ultrawide::settle);
    }
    let res = started.res.map_or("the title's own".to_string(), |(w, h)| format!("{w}x{h}"));
    tracing::info!(res = %res, patching = started.patching, toggled, hosted = started.hosted, "ultrawide on");
    match custom {
        Some(_) => eprintln!(
            "Resolution {res} requests the built-in VI-Ultrawide patches by outcome. This preset ignores uw-options.ini."
        ),
        None => eprintln!(
            "Ultrawide on (VI-Ultrawide by outcome): {res} resolution; options in {}.",
            started.ini.display()
        ),
    }
}

/// The Resolution option's size (`LARP_RESOLUTION`) when the title's own
/// mode list lacks it (3440x1440 or a 16:10 preset). These sizes need
/// [`larp_ultrawide`]'s any-resolution patches, which this then starts
/// with that size whatever the Ultrawide toggle says.
fn unlisted_resolution() -> Option<(u32, u32)> {
    let text = std::env::var("LARP_RESOLUTION").ok()?;
    let (w, h) = larp_game::settings::output_choice(&text)?;
    (!larp_game::settings::title_lists(w, h)).then_some((w, h))
}

/// Non-primary titles load native mods and VISE plugins only from their own
/// per-title folder (`KOELSCH_TITLE_MODS_DIR`, else
/// `<data>/titles/<TitleId>/mods`), so a mod for one game never injects into
/// another. The primary title keeps every historical folder in place.
fn scoped_mod_dirs(
    primary: bool,
    title_id: u32,
    extra: Option<std::ffi::OsString>,
    title: Option<std::ffi::OsString>,
    exe: Option<&Path>,
    base_data: &Path,
    vise: Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    if primary {
        return mod_dirs_for(extra, title, exe);
    }
    let mut dirs = Vec::new();
    let fallback_vise = base_data
        .join("titles")
        .join(format!("{title_id:08X}"))
        .join("vise");
    if let Some(vise) = vise
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| fallback_vise.is_dir().then_some(fallback_vise))
    {
        dirs.push(vise);
    }
    let fallback = base_data
        .join("titles")
        .join(format!("{title_id:08X}"))
        .join("mods");
    let dir = title
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or(fallback);
    if !dirs.contains(&dir) {
        dirs.push(dir);
    }
    dirs
}

/// Loads the `.dll` and `.asi` mods ([`mod_dirs`], [`load_folders`]), unless
/// `LARP_NO_MODS=1`.
pub fn load_mods(exe: &Path, resolved: &crate::title_scope::ResolvedTitle, base_data: &Path) {
    let primary = resolved.scope.profile
        == larp_formats::titles::RuntimeProfile::Reference
        || resolved.title_id == larp_formats::titles::PRIMARY_TITLE_ID;
    let title_mods = std::env::var_os("KOELSCH_TITLE_MODS_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            base_data
                .join("titles")
                .join(format!("{:08X}", resolved.title_id))
                .join("mods")
        });
    let mut dirs = scoped_mod_dirs(
        primary,
        resolved.title_id,
        std::env::var_os("LARP_MODS_DIR"),
        std::env::var_os("KOELSCH_TITLE_MODS_DIR"),
        exe.parent(),
        base_data,
        std::env::var_os(larp_formats::titles::TITLE_VISE_ENV),
    );
    let no_mods = std::env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1");
    if no_mods {
        if primary {
            tracing::info!("mods: off (LARP_NO_MODS=1)");
            return;
        }
        // Native mods are off, but a custom title's per-title VISE folder
        // stays active (as VISE is independent of native mods on primary).
        dirs.retain(|dir| dir != &title_mods);
        if dirs.is_empty() {
            tracing::info!("mods: off (LARP_NO_MODS=1); no per-title VISE folder");
            return;
        }
    }
    tracing::info!(
        primary,
        title_id = format_args!("{:08X}", resolved.title_id),
        folders = ?dirs,
        "mods: search folders"
    );
    let folders: Vec<Vec<PathBuf>> = dirs
        .iter()
        .map(|dir| collect_mods(dir))
        .filter(|files| !files.is_empty())
        .collect();
    load_folders(folders, load_library, |event| match event {
        ModEvent::Loaded(dll) => {
            let name = file_stem(&dll);
            tracing::info!(mod_name = %name, path = %dll.display(), "mod loaded");
            eprintln!("Mod {name} loaded ({}).", dll.display());
        }
        ModEvent::Failed(dll, code) => {
            let name = file_stem(&dll);
            tracing::warn!(mod_name = %name, path = %dll.display(), error = code, "mod failed to load");
            eprintln!("Mod {name} did not load (Windows error {code}): running without it.");
        }
        ModEvent::LeftToHost { asi, host } => {
            let name = file_stem(&asi);
            let host_file = host.file_name().unwrap_or_default().to_string_lossy();
            tracing::info!(mod_name = %name, path = %asi.display(), host = %host.display(), "mod left to its plugin host");
            eprintln!("Mod {name}: left to {host_file}, which loads the .asi files beside it.");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{ModEvent, load_folders, mod_dirs_for};
    use std::path::{Path, PathBuf};

    #[test]
    fn non_primary_mods_are_isolated_to_the_title_folder() {
        use super::scoped_mod_dirs;
        let base = Path::new("C:/data");
        let dirs = scoped_mod_dirs(
            false,
            0x1A2B_3C4D,
            Some("C:/global-mods".into()),
            None,
            Some(Path::new("C:/game")),
            base,
            None,
        );
        assert_eq!(dirs, vec![base.join("titles/1A2B3C4D/mods")]);
        let dirs = scoped_mod_dirs(
            false,
            0x1A2B_3C4D,
            Some("C:/global-mods".into()),
            Some("C:/data/titles/1A2B3C4D/custom-mods".into()),
            Some(Path::new("C:/game")),
            base,
            None,
        );
        assert_eq!(dirs, vec![PathBuf::from("C:/data/titles/1A2B3C4D/custom-mods")]);
        let primary = scoped_mod_dirs(
            true,
            0x7952_987A,
            Some("C:/global-mods".into()),
            None,
            Some(Path::new("C:/game")),
            base,
            None,
        );
        assert_eq!(primary, mod_dirs_for(Some("C:/global-mods".into()), None, Some(Path::new("C:/game"))));
    }

    #[test]
    fn custom_title_keeps_only_its_own_vise_and_mod_folder() {
        use super::scoped_mod_dirs;
        let base = Path::new("C:/data");
        let vise = base.join("titles/1A2B3C4D/vise");
        let dirs = scoped_mod_dirs(
            false,
            0x1A2B_3C4D,
            Some("C:/global-mods".into()),
            None,
            Some(Path::new("C:/game")),
            base,
            Some(vise.clone().into_os_string()),
        );
        assert_eq!(
            dirs,
            vec![vise, base.join("titles/1A2B3C4D/mods")]
        );
    }

    #[test]
    fn mod_folders_keep_existing_order_and_add_the_title_folder() {
        let exe = Path::new("C:/game");
        assert_eq!(
            mod_dirs_for(None, None, Some(exe)),
            vec![PathBuf::from("C:/game/mods")]
        );
        assert_eq!(
            mod_dirs_for(Some("C:/extra".into()), Some("C:/data/titles/12345678/mods".into()), Some(exe)),
            vec![
                PathBuf::from("C:/extra"),
                PathBuf::from("C:/game/mods"),
                PathBuf::from("C:/data/titles/12345678/mods"),
            ]
        );
        // A title folder that matches an existing source is not searched twice.
        assert_eq!(
            mod_dirs_for(Some("C:/extra".into()), Some("C:/extra".into()), Some(exe)),
            vec![PathBuf::from("C:/extra"), PathBuf::from("C:/game/mods")]
        );
    }

    fn run(folders: Vec<Vec<&str>>, fail: &[&str]) -> Vec<ModEvent> {
        let folders = folders.into_iter().map(|f| f.into_iter().map(PathBuf::from).collect()).collect();
        let mut events = Vec::new();
        load_folders(
            folders,
            |p| if fail.iter().any(|f| p.ends_with(f)) { Err(126) } else { Ok(()) },
            |e| events.push(e),
        );
        events
    }

    #[test]
    fn loads_dlls_and_asis_and_skips_duplicate_names() {
        let events = run(vec![vec!["a/menu.dll", "a/trainer.asi"], vec!["b/MENU.dll", "b/other.dll"]], &[]);
        assert_eq!(
            events,
            vec![
                ModEvent::Loaded("a/menu.dll".into()),
                ModEvent::Loaded("a/trainer.asi".into()),
                ModEvent::Loaded("b/other.dll".into()),
            ]
        );
    }

    #[test]
    fn asis_beside_vicehook_are_left_to_it_unless_it_fails() {
        let events = run(vec![vec!["m/x.asi", "m/ViceHook.dll"]], &[]);
        assert_eq!(
            events,
            vec![
                ModEvent::Loaded("m/ViceHook.dll".into()),
                ModEvent::LeftToHost { asi: "m/x.asi".into(), host: "m/ViceHook.dll".into() },
            ]
        );
        let events = run(vec![vec!["m/x.asi", "m/ViceHook.dll"]], &["ViceHook.dll"]);
        assert_eq!(
            events,
            vec![ModEvent::Failed("m/ViceHook.dll".into(), 126), ModEvent::Loaded("m/x.asi".into())]
        );
    }
}
