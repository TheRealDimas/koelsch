//! Additive multi-title support: a title registry, per-title DLC and override
//! packs, per-title mod folders, and a compatibility report.
//!
//! The primary title keeps its legacy layout and launch environment. Every
//! new title lives below `<data>/titles/<TitleId>/` and is isolated from the
//! primary title's saves, mods, DLC, and overrides.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::config::{Config, GAME_EXE};

pub(crate) const PRIMARY_TITLE: &str = "7952987A";
pub(crate) const PRIMARY_NAME: &str = "Grand Theft Auto VI";
pub(crate) const TITLE_ID_ENV: &str = "KOELSCH_TITLE_ID";
pub(crate) const TITLE_MODS_ENV: &str = "KOELSCH_TITLE_MODS_DIR";
pub(crate) const VFS_DIRS_ENV: &str = "KOELSCH_VFS_DIRS";
pub(crate) const ENV_KEYS: [&str; 3] = [TITLE_ID_ENV, TITLE_MODS_ENV, VFS_DIRS_ENV];

/// Remediation suffix for disabled override packs. Folders stay untouched
/// except for this suffix rename.
const DISABLED_SUFFIX: &str = ".disabled";

/// Normalizes an eight-digit hexadecimal title ID to upper case.
pub(crate) fn normalize_id(input: &str) -> Option<String> {
    let text = input.trim();
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let id = u32::from_str_radix(text, 16).ok()?;
    (id != 0).then(|| format!("{id:08X}"))
}

pub(crate) fn registry_path(data_dir: &Path) -> PathBuf {
    data_dir.join("titles").join("registry.json")
}

/// Root for the title's saves and runtime storage. The primary title keeps
/// the historical `<data>/7952987A` folder.
pub(crate) fn title_root(data_dir: &Path, id: &str) -> PathBuf {
    if id == PRIMARY_TITLE {
        data_dir.join(PRIMARY_TITLE)
    } else {
        extension_root(data_dir, id)
    }
}

/// Root for additive per-title metadata (mods, overrides, DLC).
pub(crate) fn extension_root(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("titles").join(id)
}

pub(crate) fn saves_dir(data_dir: &Path, id: &str) -> PathBuf {
    title_root(data_dir, id).join("saves")
}

pub(crate) fn mods_dir(data_dir: &Path, id: &str) -> PathBuf {
    extension_root(data_dir, id).join("mods")
}

pub(crate) fn overrides_dir(data_dir: &Path, id: &str) -> PathBuf {
    extension_root(data_dir, id).join("overrides")
}

pub(crate) fn dlc_dir(data_dir: &Path, id: &str) -> PathBuf {
    extension_root(data_dir, id).join("dlc")
}

fn base_data_dir(data_dir: &Path) -> Result<PathBuf> {
    ensure!(
        !data_dir.as_os_str().is_empty(),
        "Choose the data directory in Settings → Folders first."
    );
    let dir = crate::config::writable_dir(data_dir)?;
    Ok(dir)
}

#[cfg(windows)]
fn is_reparse_point(attributes: u32) -> bool {
    attributes & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT, including junctions
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        is_reparse_point(meta.file_attributes())
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !linked(&meta))
}

fn plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && !linked(&meta))
}

fn safe_pack_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name == name.trim()
        && name != "."
        && name != ".."
        && !name.ends_with(DISABLED_SUFFIX)
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && !name.ends_with(['.', ' '])
}

fn safe_executable(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name.chars().any(char::is_control)
        && name.to_ascii_lowercase().ends_with(".exe")
}

fn normalize_store_id(input: &str) -> Option<String> {
    let id = input.trim().to_ascii_uppercase();
    (1..=64).contains(&id.len())
        .then_some(id)
        .filter(|id| {
            id.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Registry {
    pub titles: Vec<TitleRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct TitleRecord {
    pub id: String,
    pub name: String,
    pub executable: String,
    pub game_dir: PathBuf,
    pub dlc: Vec<DlcEntry>,
}

impl Default for TitleRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            executable: GAME_EXE.to_owned(),
            game_dir: PathBuf::new(),
            dlc: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct DlcEntry {
    pub id: String,
    pub name: String,
    pub content_dir: PathBuf,
    pub enabled: bool,
}

impl Default for DlcEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            content_dir: PathBuf::new(),
            enabled: true,
        }
    }
}

fn primary_record() -> TitleRecord {
    TitleRecord {
        id: PRIMARY_TITLE.to_owned(),
        name: PRIMARY_NAME.to_owned(),
        executable: GAME_EXE.to_owned(),
        game_dir: PathBuf::new(),
        dlc: Vec::new(),
    }
}

impl Registry {
    fn ensure_primary(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let mut titles = Vec::with_capacity(self.titles.len() + 1);
        let mut primary: Option<TitleRecord> = None;
        for mut title in self.titles.drain(..) {
            let Some(id) = normalize_id(&title.id) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            title.id = id.clone();
            let mut dlc_seen = std::collections::HashSet::new();
            title.dlc.retain_mut(|dlc| {
                let Some(store_id) = normalize_store_id(&dlc.id) else {
                    return false;
                };
                dlc.id = store_id.clone();
                dlc.name = dlc.name.trim().to_owned();
                dlc_seen.insert(store_id)
            });
            if id == PRIMARY_TITLE {
                // Primary identity stays built in; stored DLC entries remain.
                title.name = PRIMARY_NAME.to_owned();
                title.executable = GAME_EXE.to_owned();
                title.game_dir = PathBuf::new();
                primary = Some(title);
            } else {
                title.name = title.name.trim().to_owned();
                title.executable = title.executable.trim().to_owned();
                if title.name.is_empty() {
                    title.name = id.clone();
                }
                if !safe_executable(&title.executable) {
                    title.executable = GAME_EXE.to_owned();
                }
                titles.push(title);
            }
        }
        titles.insert(0, primary.unwrap_or_else(primary_record));
        self.titles = titles;
    }

    fn find(&self, id: &str) -> Option<&TitleRecord> {
        self.titles.iter().find(|title| title.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut TitleRecord> {
        self.titles.iter_mut().find(|title| title.id == id)
    }
}

pub(crate) fn load(data_dir: &Path) -> Result<Registry> {
    let path = registry_path(data_dir);
    let mut registry = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Registry>(&bytes)
            .with_context(|| format!("Reading title registry {}", path.display()))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Registry::default(),
        Err(error) => {
            return Err(error).with_context(|| format!("Reading title registry {}", path.display()));
        }
    };
    registry.ensure_primary();
    Ok(registry)
}

pub(crate) fn save(data_dir: &Path, registry: &mut Registry) -> Result<()> {
    registry.ensure_primary();
    let path = registry_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("Creating {}", parent.display()))?;
    }
    let mut bytes = serde_json::to_vec_pretty(registry)?;
    bytes.push(b'\n');
    crate::settings::atomic_write(&path, &bytes)
}

fn require_known(registry: &Registry, title_id: &str) -> Result<String> {
    let id = normalize_id(title_id).context("Title ID must be eight hexadecimal characters.")?;
    ensure!(
        registry.find(&id).is_some(),
        "Register title {id} before adding DLC or overrides."
    );
    Ok(id)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TitleCatalog {
    pub registry_path: PathBuf,
    pub titles: Vec<TitleInfo>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TitleInfo {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub executable: String,
    pub game_dir: PathBuf,
    pub game_exists: bool,
    pub save_dir: PathBuf,
    pub save_slots: usize,
    pub save_newest: u64,
    pub mods_dir: PathBuf,
    pub mods_count: usize,
    pub overrides_dir: PathBuf,
    pub overrides: Vec<OverridePackInfo>,
    pub enabled_overrides: usize,
    pub dlc_dir: PathBuf,
    pub dlc: Vec<DlcInfo>,
    pub enabled_dlc: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DlcInfo {
    pub id: String,
    pub name: String,
    pub content_dir: PathBuf,
    pub enabled: bool,
    pub exists: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OverridePackInfo {
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub files: usize,
}

fn count_files(dir: &Path) -> usize {
    let mut count = 0;
    let mut pending = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = pending.pop() {
        if depth > 8 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if linked(&meta) {
                continue;
            }
            if meta.is_dir() {
                pending.push((path, depth + 1));
            } else if meta.is_file() {
                count += 1;
            }
        }
    }
    count
}

pub(crate) fn override_packs(data_dir: &Path, id: &str) -> Vec<OverridePackInfo> {
    let dir = overrides_dir(data_dir, id);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut packs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() || linked(&meta) {
            continue;
        }
        let Some(raw) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let (name, enabled) = if raw.len() > DISABLED_SUFFIX.len()
            && raw[raw.len() - DISABLED_SUFFIX.len()..].eq_ignore_ascii_case(DISABLED_SUFFIX)
        {
            (&raw[..raw.len() - DISABLED_SUFFIX.len()], false)
        } else {
            (raw.as_str(), true)
        };
        if !safe_pack_name(name) {
            continue;
        }
        packs.push(OverridePackInfo {
            name: name.to_owned(),
            path,
            enabled,
            files: count_files(&dir.join(&raw)),
        });
    }
    packs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()).then_with(|| a.name.cmp(&b.name)));
    packs
}

fn mods_count(data_dir: &Path, id: &str) -> usize {
    let dir = mods_dir(data_dir, id);
    let Ok(entries) = fs::read_dir(&dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            plain_file(&path)
                && path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("dll") || ext.eq_ignore_ascii_case("asi")
                })
        })
        .count()
}

pub(crate) fn catalog(config: &Config) -> Result<TitleCatalog> {
    let empty = config.paths.data_dir.as_os_str().is_empty();
    let data = if empty {
        config.paths.data_dir.clone()
    } else {
        base_data_dir(&config.paths.data_dir)?
    };
    let registry = if empty {
        let mut registry = Registry::default();
        registry.ensure_primary();
        registry
    } else {
        load(&data)?
    };
    let titles = registry
        .titles
        .iter()
        .map(|record| {
            let primary = record.id == PRIMARY_TITLE;
            let game_dir = if primary {
                config.paths.game_dir.clone()
            } else {
                record.game_dir.clone()
            };
            let save_dir = if empty {
                PathBuf::new()
            } else {
                saves_dir(&data, &record.id)
            };
            let (save_slots, save_newest) = if !empty && plain_dir(&save_dir) {
                crate::save_import::story_slots(&save_dir)
            } else {
                (0, 0)
            };
            let overrides = if empty {
                Vec::new()
            } else {
                override_packs(&data, &record.id)
            };
            let dlc: Vec<DlcInfo> = record
                .dlc
                .iter()
                .map(|dlc| DlcInfo {
                    id: dlc.id.clone(),
                    name: dlc.name.clone(),
                    content_dir: dlc.content_dir.clone(),
                    enabled: dlc.enabled,
                    exists: dlc.enabled
                        && !dlc.content_dir.as_os_str().is_empty()
                        && plain_dir(&dlc.content_dir),
                })
                .collect();
            TitleInfo {
                id: record.id.clone(),
                name: record.name.clone(),
                primary,
                executable: record.executable.clone(),
                game_exists: !game_dir.as_os_str().is_empty()
                    && game_dir.join(&record.executable).is_file(),
                game_dir,
                save_dir,
                save_slots,
                save_newest,
                mods_dir: if empty {
                    PathBuf::new()
                } else {
                    mods_dir(&data, &record.id)
                },
                mods_count: if empty {
                    0
                } else {
                    mods_count(&data, &record.id)
                },
                overrides_dir: if empty {
                    PathBuf::new()
                } else {
                    overrides_dir(&data, &record.id)
                },
                enabled_overrides: overrides.iter().filter(|pack| pack.enabled).count(),
                overrides,
                dlc_dir: if empty {
                    PathBuf::new()
                } else {
                    dlc_dir(&data, &record.id)
                },
                enabled_dlc: dlc.iter().filter(|dlc| dlc.enabled).count(),
                dlc,
            }
        })
        .collect();
    Ok(TitleCatalog {
        registry_path: if empty {
            PathBuf::new()
        } else {
            registry_path(&data)
        },
        titles,
    })
}

pub(crate) fn upsert_title(
    config: &Config,
    id: &str,
    name: &str,
    executable: Option<&str>,
    game_dir: Option<&Path>,
) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let id = normalize_id(id).context("Title ID must be eight hexadecimal characters.")?;
    ensure!(id != PRIMARY_TITLE, "The primary title is built in and cannot be replaced.");
    let name = name.trim();
    ensure!((1..=80).contains(&name.chars().count()), "Enter a title name (1–80 characters).");
    let executable = executable.map(str::trim).filter(|value| !value.is_empty()).unwrap_or(GAME_EXE);
    ensure!(safe_executable(executable), "Enter a plain executable file name that ends in .exe.");
    let game_dir = game_dir
        .filter(|path| !path.as_os_str().is_empty())
        .context("Choose the game folder for this title.")?;
    let game_dir = crate::config::absolute(game_dir).context("Choose an absolute game folder.")?;
    ensure!(game_dir.is_dir(), "The selected game folder does not exist.");
    let mut registry = load(&data)?;
    if let Some(record) = registry.find_mut(&id) {
        record.name = name.to_owned();
        record.executable = executable.to_owned();
        record.game_dir = game_dir;
    } else {
        registry.titles.push(TitleRecord {
            id,
            name: name.to_owned(),
            executable: executable.to_owned(),
            game_dir,
            dlc: Vec::new(),
        });
    }
    save(&data, &mut registry)?;
    catalog(config)
}

pub(crate) fn remove_title(config: &Config, id: &str) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let id = normalize_id(id).context("Invalid title ID.")?;
    ensure!(id != PRIMARY_TITLE, "The primary title is built in and cannot be removed.");
    let mut registry = load(&data)?;
    let before = registry.titles.len();
    registry.titles.retain(|title| title.id != id);
    ensure!(registry.titles.len() != before, "Title {id} is not registered.");
    save(&data, &mut registry)?;
    catalog(config)
}

pub(crate) fn upsert_dlc(
    config: &Config,
    title_id: &str,
    id: &str,
    name: &str,
    content_dir: Option<&Path>,
    enabled: Option<bool>,
) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let mut registry = load(&data)?;
    let title_id = require_known(&registry, title_id)?;
    let store_id = normalize_store_id(id)
        .context("DLC store ID can contain letters, numbers, '-' and '_' (up to 64 characters).")?;
    let name = name.trim();
    ensure!((1..=100).contains(&name.chars().count()), "Enter a DLC name (1–100 characters).");
    let content_dir = match content_dir.filter(|path| !path.as_os_str().is_empty()) {
        Some(path) => {
            let path = crate::config::absolute(path).context("Choose an absolute DLC folder.")?;
            ensure!(plain_dir(&path), "Choose an existing DLC content folder without links.");
            path
        }
        None => PathBuf::new(),
    };
    let record = registry.find_mut(&title_id).context("Title record disappeared.")?;
    if let Some(dlc) = record.dlc.iter_mut().find(|dlc| dlc.id == store_id) {
        dlc.name = name.to_owned();
        dlc.content_dir = content_dir;
        if let Some(enabled) = enabled {
            dlc.enabled = enabled;
        }
    } else {
        record.dlc.push(DlcEntry {
            id: store_id,
            name: name.to_owned(),
            content_dir,
            enabled: enabled.unwrap_or(true),
        });
    }
    save(&data, &mut registry)?;
    catalog(config)
}

pub(crate) fn set_dlc_enabled(
    config: &Config,
    title_id: &str,
    id: &str,
    enabled: bool,
) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let mut registry = load(&data)?;
    let title_id = require_known(&registry, title_id)?;
    let store_id = normalize_store_id(id).context("Invalid DLC store ID.")?;
    let record = registry.find_mut(&title_id).context("Title record disappeared.")?;
    let dlc = record
        .dlc
        .iter_mut()
        .find(|dlc| dlc.id == store_id)
        .with_context(|| format!("DLC {store_id} is not registered for title {title_id}."))?;
    dlc.enabled = enabled;
    save(&data, &mut registry)?;
    catalog(config)
}

pub(crate) fn remove_dlc(config: &Config, title_id: &str, id: &str) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let mut registry = load(&data)?;
    let title_id = require_known(&registry, title_id)?;
    let store_id = normalize_store_id(id).context("Invalid DLC store ID.")?;
    let record = registry.find_mut(&title_id).context("Title record disappeared.")?;
    let before = record.dlc.len();
    record.dlc.retain(|dlc| dlc.id != store_id);
    ensure!(record.dlc.len() != before, "DLC {store_id} is not registered for title {title_id}.");
    save(&data, &mut registry)?;
    catalog(config)
}

/// Renames an override pack folder to `<name>.disabled` (or back). The files
/// inside the pack are not edited, and the original game files are never
/// touched.
pub(crate) fn set_override_enabled(
    config: &Config,
    title_id: &str,
    name: &str,
    enabled: bool,
) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let registry = load(&data)?;
    let title_id = require_known(&registry, title_id)?;
    ensure!(safe_pack_name(name), "Invalid override pack name.");
    let root = overrides_dir(&data, &title_id);
    fs::create_dir_all(&root).with_context(|| format!("Creating {}", root.display()))?;
    let existing = override_packs(&data, &title_id)
        .into_iter()
        .find(|pack| pack.name.eq_ignore_ascii_case(name))
        .with_context(|| format!("Override pack {name} was not found."))?;
    if existing.enabled != enabled {
        let next = root.join(if enabled { existing.name.clone() } else { format!("{}{DISABLED_SUFFIX}", existing.name) });
        ensure!(
            fs::symlink_metadata(&next).is_err(),
            "Cannot toggle {}: the destination already exists.",
            existing.name
        );
        fs::rename(&existing.path, &next)
            .with_context(|| format!("Renaming {}", existing.path.display()))?;
    }
    catalog(config)
}

pub(crate) fn ensure_title_folder(config: &Config, title_id: &str, kind: &str) -> Result<PathBuf> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let registry = load(&data)?;
    let title_id = require_known(&registry, title_id)?;
    let (path, confined) = match kind {
        "saves" => (saves_dir(&data, &title_id), false),
        "mods" => (mods_dir(&data, &title_id), true),
        "overrides" => (overrides_dir(&data, &title_id), true),
        "dlc" => (dlc_dir(&data, &title_id), true),
        _ => bail!("Unknown title folder."),
    };
    let check_parent = if confined {
        extension_root(&data, &title_id)
    } else {
        title_root(&data, &title_id)
    };
    if let Ok(meta) = fs::symlink_metadata(&check_parent) {
        ensure!(meta.is_dir() && !linked(&meta), "Linked title folders cannot be managed: {}", check_parent.display());
    }
    fs::create_dir_all(&path).with_context(|| format!("Creating {}", path.display()))?;
    ensure!(plain_dir(&path), "Linked title folders cannot be managed: {}", path.display());
    Ok(path)
}

/// The launch environment additions. Empty unless a registry or primary
/// extension folder exists, which keeps the historical primary launch
/// environment unchanged for existing installations.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct TitleLaunchEnv {
    pub title_id: Option<String>,
    pub dlc_ids: Vec<String>,
    pub mods_dir: Option<PathBuf>,
    pub vfs_dirs: Vec<PathBuf>,
}

fn valid_dlc_id(id: &str) -> bool {
    normalize_store_id(id).is_some()
}

pub(crate) fn launch_env(data_dir: &Path, mods_enabled: bool) -> TitleLaunchEnv {
    if data_dir.as_os_str().is_empty() {
        return TitleLaunchEnv::default();
    }
    let has_registry = registry_path(data_dir).is_file();
    let has_extension = plain_dir(&extension_root(data_dir, PRIMARY_TITLE));
    if !has_registry && !has_extension {
        return TitleLaunchEnv::default();
    }
    let mut registry = load(data_dir).unwrap_or_default();
    registry.ensure_primary();
    let Some(primary) = registry.find(PRIMARY_TITLE) else {
        return TitleLaunchEnv::default();
    };
    let mut dlc_ids = Vec::new();
    let mut vfs_dirs = Vec::new();
    for dlc in &primary.dlc {
        if dlc.enabled && valid_dlc_id(&dlc.id) && !dlc_ids.contains(&dlc.id) {
            dlc_ids.push(dlc.id.clone());
            if !dlc.content_dir.as_os_str().is_empty() && plain_dir(&dlc.content_dir) {
                vfs_dirs.push(dlc.content_dir.clone());
            }
        }
    }
    for pack in override_packs(data_dir, PRIMARY_TITLE) {
        if pack.enabled && plain_dir(&pack.path) {
            vfs_dirs.push(pack.path);
        }
    }
    let mut unique = Vec::with_capacity(vfs_dirs.len());
    for dir in vfs_dirs {
        if !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    let title_mods = extension_root(data_dir, PRIMARY_TITLE).join("mods");
    let mods_dir = (mods_enabled && plain_dir(&title_mods)).then_some(title_mods);
    TitleLaunchEnv {
        title_id: Some(PRIMARY_TITLE.to_owned()),
        dlc_ids,
        mods_dir,
        vfs_dirs: unique,
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompatibilityReport {
    pub generated: u64,
    pub titles: Vec<TitleCompatibility>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TitleCompatibility {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub status: String,
    pub checks: Vec<CompatCheck>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompatCheck {
    pub id: String,
    pub label: String,
    pub status: String,
    pub detail: String,
}

fn check(id: &str, label: &str, status: &str, detail: impl Into<String>) -> CompatCheck {
    CompatCheck {
        id: id.to_owned(),
        label: label.to_owned(),
        status: status.to_owned(),
        detail: detail.into(),
    }
}

fn overall_status(checks: &[CompatCheck]) -> String {
    if checks.iter().any(|check| check.status == "error") {
        "error".to_owned()
    } else if checks.iter().any(|check| check.status == "warn") {
        "warn".to_owned()
    } else if checks.iter().all(|check| check.status == "info") {
        "info".to_owned()
    } else {
        "ok".to_owned()
    }
}

pub(crate) fn compatibility_report(config: &Config) -> Result<CompatibilityReport> {
    let catalog = catalog(config)?;
    let data = config.paths.data_dir.clone();
    let generated = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let mut titles = Vec::with_capacity(catalog.titles.len());
    for title in &catalog.titles {
        let mut checks = Vec::new();
        let isolated = if title.primary {
            format!(
                "TitleId {} is the primary title. Save folder and slot layout stay at {}.",
                title.id,
                title.save_dir.display()
            )
        } else {
            format!(
                "TitleId {} is isolated under {}; its saves, mods, DLC, and overrides do not share the primary title's folders.",
                title.id,
                title.save_dir.display()
            )
        };
        checks.push(check("layout", "Title isolation", "ok", isolated));

        let game_detail = if title.game_exists {
            format!("Executable found at {}.", title.game_dir.join(&title.executable).display())
        } else if title.game_dir.as_os_str().is_empty() {
            "No game folder selected yet.".to_owned()
        } else {
            format!(
                "Missing {} in {}.",
                title.executable,
                title.game_dir.display()
            )
        };
        checks.push(check(
            "game",
            "Game files",
            if title.game_exists { "ok" } else { "warn" },
            game_detail,
        ));

        let runtime_ok = !config.paths.larp_exe.as_os_str().is_empty() && config.paths.larp_exe.is_file();
        let runtime_detail = if runtime_ok {
            if title.primary {
                format!("Shared KOELSCH runtime: {}.", config.paths.larp_exe.display())
            } else {
                format!(
                    "Shared KOELSCH runtime: {}. Custom titles use shared HLE coverage; verify title-specific features in game.",
                    config.paths.larp_exe.display()
                )
            }
        } else {
            format!("Runtime not found at {}. Check Settings → Folders.", config.paths.larp_exe.display())
        };
        checks.push(check(
            "runtime",
            "Runtime",
            if runtime_ok && title.primary { "ok" } else if runtime_ok { "info" } else { "warn" },
            runtime_detail,
        ));

        let saves_detail = if title.save_dir.as_os_str().is_empty() {
            "Choose the data folder in Settings → Folders.".to_owned()
        } else if title.save_slots > 0 {
            format!(
                "{} story slot(s) at {}. Automatic pre-restore, pre-import, and pre-update backups are kept per title.",
                title.save_slots,
                title.save_dir.display()
            )
        } else if plain_dir(&title.save_dir) {
            format!("No story saves yet at {}.", title.save_dir.display())
        } else {
            format!("Save folder will be created at {} on first run.", title.save_dir.display())
        };
        checks.push(check(
            "saves",
            "Saves",
            if !data.as_os_str().is_empty() { "ok" } else { "info" },
            saves_detail,
        ));

        if title.primary {
            let list = crate::mods::list(config);
            let vise = list
                .vise
                .as_ref()
                .map(|vise| {
                    format!(
                        "; VISE {} ({} plugin(s), {} script(s))",
                        if vise.enabled { "enabled" } else { "disabled" },
                        vise.plugins.len(),
                        vise.scripts.len()
                    )
                })
                .unwrap_or_default();
            let detail = format!(
                "Existing native mods/VISE search paths unchanged: {} native file(s){}. Per-title extension folder has {} native file(s).",
                list.mods.len(),
                vise,
                title.mods_count
            );
            checks.push(check(
                "mods",
                "Mods",
                if list.warnings.is_empty() { "ok" } else { "warn" },
                detail,
            ));
        } else {
            checks.push(check(
                "mods",
                "Mods",
                "ok",
                format!(
                    "Per-title mods folder: {} ({} native file(s)). Existing primary mods/VISE setup is untouched.",
                    title.mods_dir.display(),
                    title.mods_count
                ),
            ));
        }

        let missing_dlc: Vec<&DlcInfo> = title
            .dlc
            .iter()
            .filter(|dlc| dlc.enabled && !dlc.exists)
            .collect();
        let dlc_ids: Vec<&str> = title
            .dlc
            .iter()
            .filter(|dlc| dlc.enabled)
            .map(|dlc| dlc.id.as_str())
            .collect();
        let dlc_status = if !missing_dlc.is_empty() {
            "warn"
        } else if title.dlc.is_empty() {
            "info"
        } else {
            "ok"
        };
        let dlc_detail = if title.dlc.is_empty() {
            "No DLC registered for this title.".to_owned()
        } else if missing_dlc.is_empty() {
            format!(
                "{}/{} DLC enabled ({}). Enabled store IDs join the launch ownership list and content folders join the override layer.",
                title.enabled_dlc,
                title.dlc.len(),
                dlc_ids.join(", ")
            )
        } else {
            format!(
                "{}/{} DLC enabled; missing content folders: {}. Fix the folder or disable the DLC.",
                title.enabled_dlc,
                title.dlc.len(),
                missing_dlc
                    .iter()
                    .map(|dlc| dlc.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        checks.push(check("dlc", "DLC", dlc_status, dlc_detail));

        let override_status = if title.enabled_overrides > 0 {
            "ok"
        } else {
            "info"
        };
        let override_files: usize = title
            .overrides
            .iter()
            .filter(|pack| pack.enabled)
            .map(|pack| pack.files)
            .sum();
        let override_detail = if title.overrides.is_empty() {
            format!(
                "No override packs in {}. Add a folder per pack to layer read-only asset overrides without changing game files.",
                title.overrides_dir.display()
            )
        } else {
            format!(
                "{}/{} override pack(s) enabled ({} file(s)) in {}. Game files stay unchanged; disable a pack to revert.",
                title.enabled_overrides,
                title.overrides.len(),
                override_files,
                title.overrides_dir.display()
            )
        };
        checks.push(check(
            "overrides",
            "Override layer",
            override_status,
            override_detail,
        ));

        let status = overall_status(&checks);
        titles.push(TitleCompatibility {
            id: title.id.clone(),
            name: title.name.clone(),
            primary: title.primary,
            status,
            checks,
        });
    }
    Ok(CompatibilityReport { generated, titles })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(root: &Path) -> Config {
        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        fs::write(root.join("koelsch.exe"), b"runtime").unwrap();
        Config {
            paths: crate::config::Paths {
                game_dir: game,
                larp_exe: root.join("koelsch.exe"),
                data_dir: root.join("data"),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn primary_paths_match_the_legacy_layout_and_new_titles_are_isolated() {
        let data = Path::new("data");
        assert_eq!(saves_dir(data, PRIMARY_TITLE), data.join("7952987A/saves"));
        assert_eq!(saves_dir(data, "1234ABCD"), data.join("titles/1234ABCD/saves"));
        assert_eq!(mods_dir(data, PRIMARY_TITLE), data.join("titles/7952987A/mods"));
        assert_eq!(overrides_dir(data, "1234ABCD"), data.join("titles/1234ABCD/overrides"));
        assert_eq!(dlc_dir(data, "1234ABCD"), data.join("titles/1234ABCD/dlc"));
        assert_eq!(registry_path(data), data.join("titles/registry.json"));
    }

    #[test]
    fn missing_registry_keeps_the_launch_environment_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        assert_eq!(launch_env(&data, true), TitleLaunchEnv::default());
        assert!(!registry_path(&data).exists(), "reading must not create the registry");
    }

    #[test]
    fn registry_roundtrip_keeps_primary_first_and_rejects_invalid_ids() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let before = catalog(&cfg).unwrap();
        assert_eq!(before.titles.len(), 1);
        assert!(before.titles[0].primary);
        assert_eq!(before.titles[0].id, PRIMARY_TITLE);

        let catalog = upsert_title(&cfg, "1234abcd", "Second Game", Some("game.exe"), Some(&cfg.paths.game_dir)).unwrap();
        assert_eq!(catalog.titles.len(), 2);
        assert_eq!(catalog.titles[1].id, "1234ABCD");
        assert_eq!(catalog.titles[1].name, "Second Game");
        assert!(catalog.titles[1].save_dir.ends_with("data/titles/1234ABCD/saves"));

        assert!(upsert_title(&cfg, PRIMARY_TITLE, "Other", None, Some(&cfg.paths.game_dir)).is_err());
        assert!(upsert_title(&cfg, "XYZ", "Bad", None, Some(&cfg.paths.game_dir)).is_err());
        let reloaded = load(&cfg.paths.data_dir).unwrap();
        assert_eq!(reloaded.titles.len(), 2);
        assert_eq!(reloaded.titles[0].id, PRIMARY_TITLE);
    }

    #[test]
    fn enabled_dlc_and_overrides_reach_the_launch_environment() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let data = &cfg.paths.data_dir;
        let content = temp.path().join("dlc-content");
        fs::create_dir_all(&content).unwrap();
        let dlc = upsert_dlc(&cfg, PRIMARY_TITLE, "9pn4llbr8rch", "Ultimate Pack", Some(&content), Some(true)).unwrap();
        assert_eq!(dlc.titles[0].enabled_dlc, 1);
        assert!(dlc.titles[0].dlc[0].exists);

        let env = launch_env(data, true);
        assert_eq!(env.title_id.as_deref(), Some(PRIMARY_TITLE));
        assert_eq!(env.dlc_ids, vec!["9PN4LLBR8RCH"]);
        assert_eq!(env.vfs_dirs, vec![content.clone()]);
        assert_eq!(env.mods_dir, None);

        let pack = overrides_dir(data, PRIMARY_TITLE).join("better-weather");
        fs::create_dir_all(pack.join("textures")).unwrap();
        fs::write(pack.join("textures/a.bin"), b"a").unwrap();
        let env = launch_env(data, true);
        assert_eq!(env.vfs_dirs, vec![content.clone(), pack.clone()]);
        let listed = set_override_enabled(&cfg, PRIMARY_TITLE, "better-weather", false).unwrap();
        assert_eq!(listed.titles[0].enabled_overrides, 0);
        assert!(pack.with_file_name("better-weather.disabled").is_dir());
        assert!(!pack.exists());
        assert_eq!(launch_env(data, true).vfs_dirs, vec![content.clone()]);
        set_override_enabled(&cfg, PRIMARY_TITLE, "better-weather", true).unwrap();
        assert!(pack.is_dir());

        let title_mods = mods_dir(data, PRIMARY_TITLE);
        fs::create_dir_all(&title_mods).unwrap();
        assert_eq!(launch_env(data, true).mods_dir, Some(title_mods.clone()));
        assert_eq!(launch_env(data, false).mods_dir, None);

        set_dlc_enabled(&cfg, PRIMARY_TITLE, "9PN4LLBR8RCH", false).unwrap();
        assert!(launch_env(data, true).dlc_ids.is_empty());
        assert_eq!(launch_env(data, true).vfs_dirs, vec![pack]);
        remove_dlc(&cfg, PRIMARY_TITLE, "9PN4LLBR8RCH").unwrap();
        assert!(catalog(&cfg).unwrap().titles[0].dlc.is_empty());
    }

    #[test]
    fn override_packs_reject_unsafe_names_and_never_follow_links() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let root = overrides_dir(&cfg.paths.data_dir, PRIMARY_TITLE);
        fs::create_dir_all(&root).unwrap();
        assert!(set_override_enabled(&cfg, PRIMARY_TITLE, "../escape", false).is_err());
        assert!(set_override_enabled(&cfg, PRIMARY_TITLE, "missing", false).is_err());
        // A file is not a pack.
        fs::write(root.join("not-a-folder"), b"x").unwrap();
        assert!(override_packs(&cfg.paths.data_dir, PRIMARY_TITLE).is_empty());
    }

    #[test]
    fn compatibility_report_covers_primary_and_custom_titles() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        fs::create_dir_all(mods_dir(&cfg.paths.data_dir, PRIMARY_TITLE)).unwrap();
        fs::write(mods_dir(&cfg.paths.data_dir, PRIMARY_TITLE).join("menu.asi"), b"x").unwrap();
        let content = temp.path().join("dlc");
        fs::create_dir_all(&content).unwrap();
        upsert_dlc(&cfg, PRIMARY_TITLE, "9PN4LLBR8RCH", "Pack", Some(&content), Some(true)).unwrap();
        upsert_title(&cfg, "1234ABCD", "Second Game", Some("game.exe"), Some(&cfg.paths.game_dir)).unwrap();
        upsert_dlc(&cfg, "1234ABCD", "9TESTDLC", "Missing Content", None, Some(true)).unwrap();
        let report = compatibility_report(&cfg).unwrap();
        assert_eq!(report.titles.len(), 2);
        let primary = &report.titles[0];
        assert!(primary.primary);
        assert_eq!(primary.status, "ok");
        assert!(primary.checks.iter().any(|check| check.id == "dlc" && check.detail.contains("9PN4LLBR8RCH")));
        let custom = &report.titles[1];
        assert!(!custom.primary);
        assert_eq!(custom.status, "warn");
        assert!(custom.checks.iter().any(|check| check.id == "dlc" && check.status == "warn"));
        assert!(custom.checks.iter().any(|check| check.id == "layout" && check.detail.contains("1234ABCD")));
    }

    #[test]
    fn removing_a_custom_title_leaves_its_files_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        upsert_title(&cfg, "1234ABCD", "Second Game", Some("game.exe"), Some(&cfg.paths.game_dir)).unwrap();
        let folder = mods_dir(&cfg.paths.data_dir, "1234ABCD");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("keep.dll"), b"x").unwrap();
        let catalog = remove_title(&cfg, "1234ABCD").unwrap();
        assert_eq!(catalog.titles.len(), 1);
        assert!(folder.join("keep.dll").is_file());
        assert!(remove_title(&cfg, PRIMARY_TITLE).is_err());
    }
}
