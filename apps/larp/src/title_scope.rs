//! Shared title detection and executable-hash scoping for the runtime,
//! prewarm and translation commands.

use std::path::{Path, PathBuf};

use anyhow::Result;
use larp_core::Config;
use larp_formats::titles::{
    self, GameManifest, RuntimeProfile, TitleScope,
};

const REFERENCE_GAME_EXE: &str = "game_scarlett_master.exe";

#[derive(Clone, Debug)]
pub struct ResolvedTitle {
    pub manifest: GameManifest,
    pub manifest_text: String,
    pub manifest_path: Option<PathBuf>,
    pub executable_hash: String,
    pub title_id: u32,
    pub scope: TitleScope,
}

impl ResolvedTitle {
    /// Applies the scoped cache/data roots to `cfg` after migrating any
    /// legacy per-title data into the new hash-scoped folder.
    pub fn apply_to_config(&self, cfg: &mut Config) -> Result<()> {
        let base_cache = cfg.cache_dir.clone();
        let base_data = cfg.data_dir.clone();
        let moved = self.scope.migrate_legacy_data(&base_data)?;
        if !moved.is_empty() {
            println!(
                "title data     moved {} legacy item(s) into {}",
                moved.len(),
                self.scope.data_root(&base_data).display()
            );
        }
        cfg.cache_dir = self.scope.cache_root(&base_cache);
        cfg.data_dir = self.scope.data_root(&base_data);
        Ok(())
    }
}

fn selected_id_from_env() -> Option<u32> {
    std::env::var(titles::TITLE_ID_ENV)
        .ok()
        .and_then(|value| titles::parse_id(&value))
}

fn hash_pair(exe: &Path, bytes: Option<&[u8]>, known_blake3: Option<&str>) -> (String, Option<String>) {
    let sha256 = match bytes {
        Some(bytes) => titles::sha256_hex(bytes),
        None => titles::sha256_file(exe).unwrap_or_else(|_| "0".repeat(64)),
    };
    let blake3 = match known_blake3 {
        Some(hash) => Some(hash.to_owned()),
        None => match bytes {
            Some(bytes) => Some(blake3::hash(bytes).to_hex().to_string()),
            None => std::fs::read(exe)
                .ok()
                .map(|data| blake3::hash(&data).to_hex().to_string()),
        },
    };
    (sha256, blake3)
}

fn make_resolved(
    exe: Option<PathBuf>,
    manifest_path: Option<PathBuf>,
    manifest_text: String,
    executable_hash: String,
    known_blake3: Option<&str>,
    bytes: Option<&[u8]>,
) -> ResolvedTitle {
    let manifest = GameManifest::parse(&manifest_text);
    let reference_executable = match known_blake3 {
        Some(hash) => larp_game::identify(hash).is_some(),
        None => exe
            .as_deref()
            .and_then(|path| hash_pair(path, bytes, None).1)
            .is_some_and(|hash| larp_game::identify(&hash).is_some()),
    };
    let title_id = match manifest.title_id {
        Some(id) => id,
        // Keep the historical reference layout (id 0) when its manifest is
        // missing, even if the launcher selected the reference TitleId.
        None if reference_executable => 0,
        None => selected_id_from_env().unwrap_or(0),
    };
    let scope = TitleScope::for_detected(title_id, &executable_hash, reference_executable);
    ResolvedTitle {
        manifest,
        manifest_text,
        manifest_path,
        executable_hash: scope.executable_hash.clone(),
        title_id,
        scope,
    }
}

/// Resolves the scope for an executable that is about to run.
/// `original` and `known_blake3` avoid re-reading the executable in `run.rs`.
pub fn resolve_for_executable(
    exe: &Path,
    original: Option<&[u8]>,
    known_blake3: Option<&str>,
) -> ResolvedTitle {
    let manifest_path = titles::manifest_near_executable(exe);
    let manifest_text = manifest_path
        .as_deref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let (sha256, blake3_hash) = hash_pair(exe, original, known_blake3);
    make_resolved(
        Some(exe.to_path_buf()),
        manifest_path,
        manifest_text,
        sha256,
        blake3_hash.as_deref(),
        original,
    )
}

fn find_manifest_for_dir(dir: &Path) -> Option<PathBuf> {
    if let Some(found) = titles::manifest_path(dir) {
        return Some(found);
    }
    let parent = dir.parent()?;
    if dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("Content"))
    {
        return titles::manifest_path(parent);
    }
    None
}

fn fallback_executable(dir: &Path) -> Option<PathBuf> {
    let reference = dir.join(REFERENCE_GAME_EXE);
    if reference.is_file() {
        return Some(reference);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        let lower = name.to_ascii_lowercase();
                        !lower.starts_with("koelsch")
                            && !lower.starts_with("larp")
                            && !lower.starts_with("vodka")
                    })
        })
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

/// Resolves the scope for shader preparation / prewarm. Never creates the
/// data or cache directory. Matches `run.rs` for any game folder that has
/// `MicrosoftGame.Config` and an executable.
pub fn resolve_for_paths(cfg: &Config, paths: &[PathBuf]) -> ResolvedTitle {
    let dir: Option<PathBuf> = match paths {
        [path] if path.is_dir() => Some(path.clone()),
        [path] if path.is_file() => path.parent().map(Path::to_path_buf),
        _ => cfg.game_dir.clone(),
    };
    let explicit_exe: Option<PathBuf> = match paths {
        [path] if path.is_file() => path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            .then(|| path.clone()),
        _ => None,
    };
    let mut manifest_path = dir.as_deref().and_then(find_manifest_for_dir);
    let mut manifest_text = manifest_path
        .as_deref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let mut manifest = GameManifest::parse(&manifest_text);
    let executable = explicit_exe
        .or_else(|| {
            let folder = dir.as_deref()?;
            if let Some(manifest_path) = manifest_path.as_deref() {
                if let Some(exe) = manifest.resolve_executable(folder, manifest_path) {
                    return Some(exe);
                }
            }
            fallback_executable(folder)
        });
    // Match `run.rs`: an executable below a package root (for example
    // `<package>/Binaries/Win64/Game.exe`) resolves the ancestor manifest.
    if let Some(exe) = executable.as_deref()
        && let Some(found) = titles::manifest_near_executable(exe)
        && manifest_path.as_deref() != Some(found.as_path())
    {
        manifest_path = Some(found);
        manifest_text = manifest_path
            .as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        manifest = GameManifest::parse(&manifest_text);
    }
    // A folder with neither manifest nor executable is the historical
    // standalone scan (for example `settings_path(&cfg, &[])`): keep the
    // legacy ID-0 path instead of inventing a general-profile hash scope.
    if manifest.title_id.is_none()
        && manifest_path.is_none()
        && executable.is_none()
        && selected_id_from_env().is_none()
    {
        let scope = TitleScope::new(0, "0".repeat(64), RuntimeProfile::Reference);
        return ResolvedTitle {
            manifest,
            manifest_text,
            manifest_path,
            executable_hash: scope.executable_hash.clone(),
            title_id: 0,
            scope,
        };
    }
    let (sha256, blake3_hash) = match executable.as_deref() {
        Some(exe) => {
            let bytes = std::fs::read(exe).ok();
            hash_pair(exe, bytes.as_deref(), None)
        }
        None => ("0".repeat(64), None),
    };
    make_resolved(
        executable,
        manifest_path,
        manifest_text,
        sha256,
        blake3_hash.as_deref(),
        None,
    )
}
