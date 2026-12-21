//! Where the user's files live: each from its environment variable, else
//! the default.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::policy::ensure_outside_repo;

#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The user's dump of the title (`LARP_GAME_DIR`).
    pub game_dir: Option<PathBuf>,
    /// Root for all derived data (`LARP_CACHE_DIR`). Always outside the
    /// repository.
    pub cache_dir: PathBuf,
    /// What titles write and must keep, persistent local storage
    /// (`LARP_DATA_DIR`). Never inside the cache, which may be deleted at
    /// any time.
    pub data_dir: PathBuf,
}

impl Config {
    /// Loads configuration from the environment.
    pub fn load() -> Result<Self> {
        let env_path = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = env_path("KOELSCH_HOME");
        let cache_dir = env_path("KOELSCH_CACHE_DIR")
            .or_else(|| env_path("LARP_CACHE_DIR"))
            .or_else(|| home.as_ref().map(|root| root.join("cache")))
            .map_or_else(|| default_dir("cache"), Ok)?;
        let data_dir = env_path("KOELSCH_DATA_DIR")
            .or_else(|| env_path("LARP_DATA_DIR"))
            .or_else(|| home.as_ref().map(|root| root.join("data")))
            .map_or_else(|| default_dir("data"), Ok)?;
        Ok(Config { game_dir: env_path("LARP_GAME_DIR"), cache_dir, data_dir })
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

fn subdir(root: &Path, sub: &str) -> Result<PathBuf> {
    let dir = root.join(sub);
    ensure_outside_repo(&dir)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// `<name>` under KOELSCH_HOME when that variable is set, or beside the
/// running executable in portable mode (`portable.txt` or a local `data/`
/// folder), else `%LOCALAPPDATA%/KOELSCH/<name>` (elsewhere the XDG or home
/// data directory under `KOELSCH`). KOELSCH never chooses a legacy VODKA or
/// `larp` directory.
fn default_dir(name: &str) -> Result<PathBuf> {
    if let Some(home) = std::env::var_os("KOELSCH_HOME").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home).join(name));
    }
    let exe = std::env::current_exe().ok();
    if let Some(dir) = exe.as_deref().and_then(Path::parent) {
        let portable = dir.join("portable.txt").is_file()
            || dir.join("koelsch-portable.txt").is_file()
            || dir.join("data").is_dir();
        if portable && ensure_outside_repo(dir).is_ok() {
            return Ok(dir.join(name));
        }
    }
    default_dir_from(name, |key| std::env::var_os(key))
}

fn default_dir_from(name: &str, var: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
    // An empty base would put user data in the current working directory.
    let var = |key| var(key).filter(|value| !value.is_empty());
    if let Some(home) = var("KOELSCH_HOME") {
        return Ok(PathBuf::from(home).join(name));
    }
    let base = var("LOCALAPPDATA")
        .or_else(|| var("XDG_DATA_HOME"))
        .or_else(|| var("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
        .context("cannot determine a user directory; set KOELSCH_HOME, LARP_CACHE_DIR and LARP_DATA_DIR")?;
    Ok(base.join("KOELSCH").join(name))
}

/// `<dir>/<name>` when it is an existing folder outside the source tree.
/// A build run from the repository never picks up a folder inside it.
#[cfg(test)]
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
        ];
        assert_eq!(
            dir(&all).unwrap(),
            Path::new("/local").join("KOELSCH").join("cache")
        );
        assert_eq!(
            dir(&all[..2]).unwrap(),
            Path::new("/xdg").join("KOELSCH").join("cache")
        );
        assert_eq!(
            dir(&all[..1]).unwrap(),
            Path::new("/home/u")
                .join(".local")
                .join("share")
                .join("KOELSCH")
                .join("cache")
        );
        assert_eq!(dir(&[]), None);
    }

    #[test]
    fn an_empty_base_is_read_as_unset() {
        // An empty value would otherwise make the directory relative to
        // wherever the program was started.
        assert_eq!(
            dir(&[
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
