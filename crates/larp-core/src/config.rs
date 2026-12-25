//! Where the user's files live: KOELSCH first, then legacy VODKA variables,
//! else the default under the KOELSCH home folder.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::policy::ensure_outside_repo;

#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The user's dump of the title (`KOELSCH_GAME_DIR`, else `LARP_GAME_DIR`).
    pub game_dir: Option<PathBuf>,
    /// Root for all derived data (`KOELSCH_CACHE_DIR`, else `LARP_CACHE_DIR`).
    /// Always outside the repository.
    pub cache_dir: PathBuf,
    /// What titles write and must keep (`KOELSCH_DATA_DIR`, else
    /// `LARP_DATA_DIR`). Never inside the cache, which may be deleted at any
    /// time.
    pub data_dir: PathBuf,
}

impl Config {
    /// Loads configuration from the environment.
    pub fn load() -> Result<Self> {
        let cache_dir = env_path(&["KOELSCH_CACHE_DIR", "LARP_CACHE_DIR"])
            .map_or_else(|| default_dir("cache"), Ok)?;
        let data_dir = env_path(&["KOELSCH_DATA_DIR", "LARP_DATA_DIR"])
            .map_or_else(|| default_dir("data"), Ok)?;
        Ok(Config {
            game_dir: env_path(&["KOELSCH_GAME_DIR", "LARP_GAME_DIR"]),
            cache_dir,
            data_dir,
        })
    }

    /// Returns `<cache>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn cache_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.cache_dir, sub)
    }

    /// Returns `<data>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn data_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.data_dir, sub)
    }
}

fn env_path(keys: &[&str]) -> Option<PathBuf> {
    env_path_from(keys, |key| std::env::var_os(key))
}

fn env_path_from(keys: &[&str], var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    keys.iter()
        .find_map(|key| var(key).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
}

fn subdir(root: &Path, sub: &str) -> Result<PathBuf> {
    let dir = root.join(sub);
    ensure_outside_repo(&dir)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// `<name>` beside the running executable when that folder already exists
/// (a portable install keeps `data` and `cache` there), else
/// `<KOELSCH_HOME>/<name>` (or `<LARP_HOME>/<name>`), else `%LOCALAPPDATA%/KOELSCH/<name>` (elsewhere
/// the XDG or home cache).
fn default_dir(name: &str) -> Result<PathBuf> {
    let exe = std::env::current_exe().ok();
    if let Some(dir) = exe
        .as_deref()
        .and_then(Path::parent)
        .and_then(|dir| portable_dir(dir, name))
    {
        return Ok(dir);
    }
    default_dir_from(name, |key| std::env::var_os(key))
}

fn default_dir_from(name: &str, var: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
    // An empty base would put user data in the current working directory.
    let var = |key| var(key).filter(|value| !value.is_empty());
    if let Some(home) = var("KOELSCH_HOME").or_else(|| var("LARP_HOME")) {
        return Ok(PathBuf::from(home).join(name));
    }
    let base = var("LOCALAPPDATA")
        .or_else(|| var("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
        .context("cannot determine a user directory; set KOELSCH_DATA_DIR and KOELSCH_CACHE_DIR")?;
    Ok(base.join("KOELSCH").join(name))
}

/// `<dir>/<name>` when it is an existing folder outside the source tree.
/// A build run from the repository never picks up a folder inside it.
fn portable_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let candidate = dir.join(name);
    (candidate.is_dir() && ensure_outside_repo(&candidate).is_ok()).then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::Scratch;

    fn dir(vars: &[(&str, &str)]) -> Option<PathBuf> {
        let var = |k: &str| {
            vars.iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| OsString::from(v))
        };
        default_dir_from("cache", var).ok()
    }

    #[test]
    fn the_default_directory_is_the_first_base_that_is_set() {
        let all = [
            ("HOME", "/home/u"),
            ("XDG_CACHE_HOME", "/xdg"),
            ("LOCALAPPDATA", "/local"),
            ("KOELSCH_HOME", "/koelsch"),
        ];
        assert_eq!(
            dir(&all).unwrap(),
            Path::new("/koelsch").join("cache")
        );
        assert_eq!(
            dir(&all[..3]).unwrap(),
            Path::new("/local").join("KOELSCH").join("cache")
        );
        assert_eq!(
            dir(&all[..2]).unwrap(),
            Path::new("/xdg").join("KOELSCH").join("cache")
        );
        assert_eq!(
            dir(&all[..1]).unwrap(),
            Path::new("/home/u").join(".local").join("share").join("KOELSCH").join("cache")
        );
        assert_eq!(
            dir(&[("LARP_HOME", "/legacy")]).unwrap(),
            Path::new("/legacy").join("cache")
        );
        assert_eq!(
            dir(&[("KOELSCH_HOME", "/new"), ("LARP_HOME", "/legacy")]).unwrap(),
            Path::new("/new").join("cache")
        );
        assert_eq!(dir(&[]), None);
    }

    #[test]
    fn an_empty_base_is_read_as_unset() {
        // An empty value would otherwise make the directory relative to
        // wherever the program was started.
        assert_eq!(
            dir(&[
                ("KOELSCH_HOME", ""),
                ("LOCALAPPDATA", ""),
                ("XDG_CACHE_HOME", ""),
                ("HOME", "/home/u")
            ])
            .unwrap(),
            Path::new("/home/u")
                .join(".local")
                .join("share")
                .join("KOELSCH")
                .join("cache")
        );
        assert_eq!(dir(&[("XDG_CACHE_HOME", "")]), None);
        assert_eq!(dir(&[("HOME", "")]), None);
    }

    #[test]
    fn koelsch_variables_take_precedence_over_legacy_larp_variables() {
        let vars = [
            ("KOELSCH_CACHE_DIR", "/new/cache"),
            ("LARP_CACHE_DIR", "/old/cache"),
            ("KOELSCH_DATA_DIR", "/new/data"),
            ("LARP_DATA_DIR", "/old/data"),
            ("KOELSCH_GAME_DIR", "/new/game"),
            ("LARP_GAME_DIR", "/old/game"),
        ];
        let get = |key: &str| {
            vars.iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| OsString::from(value))
        };
        assert_eq!(
            env_path_from(&["KOELSCH_CACHE_DIR", "LARP_CACHE_DIR"], get),
            Some(PathBuf::from("/new/cache"))
        );
        assert_eq!(
            env_path_from(&["KOELSCH_DATA_DIR", "LARP_DATA_DIR"], get),
            Some(PathBuf::from("/new/data"))
        );
        assert_eq!(
            env_path_from(&["KOELSCH_GAME_DIR", "LARP_GAME_DIR"], get),
            Some(PathBuf::from("/new/game"))
        );
        let legacy = |key: &str| {
            if key.starts_with("LARP_") {
                get(key)
            } else {
                None
            }
        };
        assert_eq!(
            env_path_from(&["KOELSCH_CACHE_DIR", "LARP_CACHE_DIR"], legacy),
            Some(PathBuf::from("/old/cache"))
        );
    }

    #[test]
    fn portable_dir_uses_an_existing_folder_beside_the_executable() {
        let install = Scratch::new("existing");
        std::fs::create_dir(install.0.join("data")).unwrap();

        assert_eq!(
            portable_dir(&install.0, "data"),
            Some(install.0.join("data"))
        );
        assert_eq!(
            portable_dir(&install.0, "cache"),
            None,
            "a missing folder falls back to the default"
        );
    }

    #[test]
    fn portable_dir_ignores_a_file_with_the_folder_name() {
        let install = Scratch::new("file");
        std::fs::write(install.0.join("cache"), b"").unwrap();

        assert_eq!(portable_dir(&install.0, "cache"), None);
    }

    #[test]
    fn portable_dir_never_picks_a_folder_inside_the_source_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        // `crates` always exists in the workspace; it stands in for a `data`
        // folder next to a binary built into the checkout.
        assert_eq!(portable_dir(&root, "crates"), None);
    }
}
