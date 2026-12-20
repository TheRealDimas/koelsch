use crate::config::{Config, GAME_EXE, Paths};
use std::{
    env,
    path::{Path, PathBuf},
};
/// Use the Windows display language, which may differ from the regional format.
pub fn system_language() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut name = [0u16; 85];
        // SAFETY: the default sort ID is zero. The binding supplies the buffer length.
        let n =
            unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut name), 0) };
        if n > 1 {
            return String::from_utf16(&name[..n as usize - 1]).ok();
        }
    }
    None
}

pub fn initial(base: &Path) -> Config {
    let from_env = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let cwd = env::current_dir().ok();
    let launcher = env::current_exe().ok();
    let beside = launcher.as_deref().and_then(Path::parent);
    let portable_beside = beside.filter(|dir| crate::portable_directory(dir));
    let root = from_env(crate::home::HOME_ENV)
        .or_else(|| portable_beside.map(Path::to_owned))
        .unwrap_or_else(|| base.to_owned());
    let game_dir = from_env("LARP_GAME_DIR")
        .or_else(|| {
            [cwd.as_deref(), beside, beside.and_then(Path::parent)]
                .into_iter()
                .flatten()
                .find(|dir| {
                    dir.join(GAME_EXE).is_file()
                        || dir.join("MicrosoftGame.Config").is_file()
                        || dir.join("Content").join("MicrosoftGame.Config").is_file()
                })
                .map(Path::to_owned)
        })
        .unwrap_or_default();
    let larp_exe = [beside, Some(root.as_path()), cwd.as_deref(), Some(game_dir.as_path())]
        .into_iter()
        .flatten()
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| {
            [
                dir.join("koelsch.exe"),
                dir.join("bin").join("koelsch.exe"),
                dir.join("runtimes").join("koelsch.exe"),
                dir.join("vodka.exe"),
                dir.join("bin").join("vodka.exe"),
                dir.join("larp.exe"),
                dir.join("bin").join("larp.exe"),
            ]
        })
        .find(|file| file.is_file())
        .unwrap_or_default();
    let bindings = from_env("LARP_MNK_BINDINGS").unwrap_or_else(|| {
        let file = game_dir.join("bindings.ini");
        if file.is_absolute() && file.is_file() {
            file
        } else {
            PathBuf::new()
        }
    });
    // Every persistent folder belongs to KOELSCH_HOME. User overrides are
    // explicit environment variables or saved choices, never a stray folder
    // beside the game.
    let data_dir = from_env(crate::home::DATA_ENV)
        .or_else(|| from_env("LARP_DATA_DIR"))
        .unwrap_or_else(|| root.join("data"));
    let cache_dir = from_env(crate::home::CACHE_ENV)
        .or_else(|| from_env("LARP_CACHE_DIR"))
        .unwrap_or_else(|| root.join("cache"));
    Config {
        paths: Paths {
            game_dir,
            larp_exe,
            data_dir,
            bindings,
            cache_dir,
            shader_replace: from_env("LARP_SHADER_REPLACE").unwrap_or_default(),
            mods_dir: PathBuf::new(),
        },
        ..Config::default()
    }
}

/// `<dir>/<name>` when `dir` is absolute and already holds that folder:
/// the `data` and `cache` folders of a packaged or portable install.
pub(crate) fn existing_subdir(dir: &Path, name: &str) -> Option<PathBuf> {
    let sub = dir.join(name);
    (sub.is_absolute() && sub.is_dir()).then_some(sub)
}

pub(crate) fn save_candidates() -> Vec<(PathBuf, String)> {
    use std::fs;
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push((local.join("KOELSCH").join("data"), "KOELSCH".into()));
        candidates.push((local.join("VODKA").join("data"), "Previous VODKA install".into()));
        if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
            candidates.push((roaming.join("app.skuza.vodka").join("data"), "Previous VODKA install (Roaming)".into()));
        }
        candidates.push((local.join("larp").join("data"), "LarpCity (AppData)".into()));
        for entry in fs::read_dir(&local).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !(name.contains("larp") || name.contains("americas") || name.contains("gta")) {
                continue;
            }
            for sub in fs::read_dir(entry.path()).into_iter().flatten().flatten() {
                candidates.push((
                    sub.path().join("data"),
                    entry.file_name().to_string_lossy().into_owned(),
                ));
                for deeper in fs::read_dir(sub.path()).into_iter().flatten().flatten() {
                    candidates.push((
                        deeper.path().join("data"),
                        entry.file_name().to_string_lossy().into_owned(),
                    ));
                }
            }
        }
    }
    candidates
}

pub(crate) fn base_dir(
    launcher: &Path,
    fallback: impl FnOnce() -> anyhow::Result<PathBuf>,
) -> anyhow::Result<PathBuf> {
    let fallback_dir = fallback().ok();
    let root = crate::home::resolve_root(launcher, || {
        fallback_dir
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Cannot determine KOELSCH_HOME"))
    })?;
    let legacy = crate::home::legacy_config_dirs(fallback_dir.as_deref());
    crate::home::adopt_legacy_config(&root, &legacy);
    Ok(root)
}

/// Keep settings from the previous Tauri identifier directory. Copy the old
/// file into the new directory when possible; the legacy directory is never
/// returned as the active base, so KOELSCH never writes to it again.
pub(crate) fn prefer_legacy_config(default: PathBuf, legacy: &Path) -> PathBuf {
    let name = "launcher-config.json";
    let old = legacy.join(name);
    if !default.join(name).is_file()
        && old.is_file()
        && std::fs::create_dir_all(&default).is_ok()
    {
        let _ = std::fs::copy(&old, default.join(name));
    }
    default
}

pub(crate) fn shader_dir(root: &Path) -> Option<PathBuf> {
    let source_shaders = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
    let mut candidates = vec![root.join("shader-replace")];
    if let Some(parent) = root.parent() {
        candidates.push(parent.join("shader-replace"));
    }
    if let Some(home) = std::env::var_os(crate::home::HOME_ENV).filter(|v| !v.is_empty()) {
        candidates.insert(0, PathBuf::from(home).join("shader-replace"));
    }
    candidates.push(source_shaders);
    candidates.into_iter().find(|p| p.is_dir())
}

pub(crate) use crate::config::validate_path as check_path;

pub(crate) use crate::config::migrate_core_exe as migrate_core;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moves_legacy_identifier_settings_to_the_new_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let old = root.join("app.skuza.vodka");
        let new = root.join("app.koelsch.launcher");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("launcher-config.json"), b"old").unwrap();
        assert_eq!(prefer_legacy_config(new.clone(), &old), new);
        assert_eq!(std::fs::read(new.join("launcher-config.json")).unwrap(), b"old");
        std::fs::write(new.join("launcher-config.json"), b"new").unwrap();
        assert_eq!(prefer_legacy_config(new.clone(), &old), new);
        assert_eq!(std::fs::read(new.join("launcher-config.json")).unwrap(), b"new");
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let fresh = root.join("fresh");
        assert_eq!(prefer_legacy_config(fresh.clone(), &empty), fresh);
        assert!(!fresh.exists());
    }
}
