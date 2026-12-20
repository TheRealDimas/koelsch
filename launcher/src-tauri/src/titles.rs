//! Additive multi-title support: a title registry, per-title DLC and override
//! packs, per-title mod folders, and a compatibility report.
//!
//! The primary title keeps its legacy layout and launch environment. Every
//! new title lives below `<data>/titles/<TitleId>/` and is isolated from the
//! primary title's saves, mods, DLC, and overrides.

use std::{
    collections::{BTreeMap, BTreeSet},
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
pub(crate) const DLC_IDS_ENV: &str = "KOELSCH_DLC_IDS";
pub(crate) const DLC_DIRS_ENV: &str = "KOELSCH_DLC_DIRS";
pub(crate) const TITLE_VISE_ENV: &str = "KOELSCH_TITLE_VISE_DIR";
pub(crate) const TITLE_SHADERS_ENV: &str = "KOELSCH_TITLE_SHADERS_DIR";
pub(crate) const ENV_KEYS: [&str; 7] = [
    TITLE_ID_ENV,
    TITLE_MODS_ENV,
    VFS_DIRS_ENV,
    DLC_IDS_ENV,
    DLC_DIRS_ENV,
    TITLE_VISE_ENV,
    TITLE_SHADERS_ENV,
];
/// Reference title packs that keep their historical launch-flag toggles.
pub(crate) const PRIMARY_ULTIMATE_ID: &str = "9PN4LLBR8RCH";
pub(crate) const PRIMARY_VICE_ID: &str = "9PLVSSH8849X";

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

fn executable_path(game_dir: &Path, executable: &str) -> PathBuf {
    let exe = Path::new(executable.trim());
    if exe.is_absolute() {
        exe.to_path_buf()
    } else {
        game_dir.join(exe)
    }
}

/// Moves old per-title runtime data into the executable-hash scoped root
/// without touching extension folders (`mods`, `overrides`, `dlc`).
fn migrate_legacy_into(legacy: &Path, scoped: &Path) {
    if legacy == scoped || !legacy.is_dir() {
        return;
    }
    let mut names: Vec<String> = [
        "storage",
        "temp",
        "saves",
        "settings.ini",
        "crashes.log",
        "nr-session.lock",
        "profiles",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    if let Ok(entries) = fs::read_dir(legacy) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("saves-backup-") && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    for name in names {
        let source = legacy.join(&name);
        let target = scoped.join(&name);
        if !source.exists() || target.exists() {
            continue;
        }
        if fs::create_dir_all(scoped).is_ok() {
            let _ = fs::rename(&source, &target);
        }
    }
}

/// Isolated title data root for TitleId + executable SHA-256. The primary
/// title keeps `<data>/7952987A`; a custom title without a readable
/// executable falls back to its legacy `<data>/titles/<TitleId>` folder.
pub(crate) fn scoped_title_root(
    data_dir: &Path,
    id: &str,
    game_dir: &Path,
    executable: &str,
) -> PathBuf {
    // Runtime always prefers the package manifest's TitleId, so keep the
    // launcher's save/cache scope aligned even if the registry entry differs.
    let manifest_id = crate::library::manifest_title_id(game_dir)
        .and_then(|value| normalize_id(&value));
    let id = manifest_id.as_deref().unwrap_or(id);
    if id == PRIMARY_TITLE {
        return data_dir.join(PRIMARY_TITLE);
    }
    let legacy = extension_root(data_dir, id);
    let exe = executable_path(game_dir, executable);
    match crate::library::executable_hash(&exe) {
        Some(hash) => {
            let scoped = legacy.join(hash);
            migrate_legacy_into(&legacy, &scoped);
            scoped
        }
        None => legacy,
    }
}

/// Scoped root for a registered custom title without creating anything if
/// no executable is readable.
pub(crate) fn scoped_save_root(data_dir: &Path, id: &str) -> PathBuf {
    let legacy = extension_root(data_dir, id);
    let record = load(data_dir).ok().and_then(|r| r.find(id).cloned());
    match record {
        Some(record) => scoped_title_root(data_dir, id, &record.game_dir, &record.executable),
        None => legacy,
    }
}

/// Scoped root for a registered custom title, used by save commands that
/// only receive the data folder and TitleId.
pub(crate) fn save_title_root(data_dir: &Path, id: &str) -> Result<PathBuf> {
    let scoped = scoped_save_root(data_dir, id);
    crate::config::writable_dir(&scoped)
        .with_context(|| format!("Checking title data folder {}", scoped.display()))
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

/// Canonical direct override root requested by modders:
/// `<data>/mods/<TitleId>/override/` (with `override.disabled` when off).
pub(crate) fn direct_override_dir(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("mods").join(id)
}

pub(crate) fn direct_override_root(data_dir: &Path, id: &str) -> PathBuf {
    direct_override_dir(data_dir, id).join("override")
}

pub(crate) fn vise_dir(data_dir: &Path, id: &str) -> PathBuf {
    extension_root(data_dir, id).join("vise")
}

/// Per-title shader replacements: `<data>/shaders/replace/<TitleId>/`.
pub(crate) fn shaders_dir(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("shaders").join("replace").join(id)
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
    /// Override pack load order (first entry wins). Empty keeps alphabetical.
    pub override_order: Vec<String>,
}

impl Default for TitleRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            executable: GAME_EXE.to_owned(),
            game_dir: PathBuf::new(),
            dlc: Vec::new(),
            override_order: Vec::new(),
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
        override_order: Vec::new(),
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
            let mut order_seen = std::collections::HashSet::new();
            title.override_order = title
                .override_order
                .drain(..)
                .map(|name| name.trim().to_owned())
                .filter(|name| {
                    safe_pack_name(name) && order_seen.insert(name.to_ascii_lowercase())
                })
                .collect();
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

fn library_title_record(config: &Config, id: &str) -> Option<TitleRecord> {
    let copy = config.library.iter().find(|copy| {
        normalize_id(&copy.title_id).as_deref() == Some(id) && !copy.path.as_os_str().is_empty()
    })?;
    let executable = copy
        .executable
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| safe_executable(name))
        .unwrap_or(GAME_EXE);
    let name = copy.title.trim();
    Some(TitleRecord {
        id: id.to_owned(),
        name: if name.is_empty() {
            id.to_owned()
        } else {
            name.to_owned()
        },
        executable: executable.to_owned(),
        game_dir: copy.path.clone(),
        dlc: Vec::new(),
        override_order: Vec::new(),
    })
}

fn require_known(config: &Config, registry: &mut Registry, title_id: &str) -> Result<String> {
    let id = normalize_id(title_id).context("Title ID must be eight hexadecimal characters.")?;
    if registry.find(&id).is_none() {
        if let Some(record) = library_title_record(config, &id) {
            registry.titles.push(record);
            registry.ensure_primary();
        }
    }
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
    pub vise_dir: PathBuf,
    pub shaders_dir: PathBuf,
    pub direct_override_dir: PathBuf,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DlcInfo {
    pub id: String,
    pub name: String,
    pub content_dir: PathBuf,
    pub enabled: bool,
    pub exists: bool,
    pub detected: bool,
    pub persisted: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OverridePackInfo {
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
    pub files: usize,
    /// True for the canonical direct `mods/<TitleId>/override/` root.
    pub direct: bool,
    pub conflict_count: usize,
    pub conflicts: Vec<String>,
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

fn relative_files(dir: &Path) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    let mut pending = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = pending.pop() {
        if depth > 8 || files.len() >= 4000 {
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
            } else if meta.is_file()
                && let Ok(relative) = path.strip_prefix(dir)
            {
                let key = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join("/");
                if !key.is_empty() {
                    files.insert(key);
                }
            }
        }
    }
    files
}

fn override_order(data_dir: &Path, id: &str) -> Vec<String> {
    load(data_dir)
        .ok()
        .and_then(|registry| registry.find(id).map(|title| title.override_order.clone()))
        .unwrap_or_default()
}

pub(crate) fn override_packs(data_dir: &Path, id: &str) -> Vec<OverridePackInfo> {
    let mut packs = Vec::new();
    let dir = overrides_dir(data_dir, id);
    if let Ok(entries) = fs::read_dir(&dir) {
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
            let files = count_files(&path);
            packs.push(OverridePackInfo {
                name: name.to_owned(),
                path,
                enabled,
                files,
                direct: false,
                conflict_count: 0,
                conflicts: Vec::new(),
            });
        }
    }
    // Canonical direct root `<data>/mods/<TitleId>/override/` (or `.disabled`).
    let direct_parent = direct_override_dir(data_dir, id);
    let mut direct: Option<(PathBuf, bool)> = None;
    for (suffix, enabled) in [("", true), (DISABLED_SUFFIX, false)] {
        let candidate = direct_parent.join(format!("override{suffix}"));
        if let Ok(meta) = fs::symlink_metadata(&candidate)
            && meta.is_dir()
            && !linked(&meta)
            && (direct.is_none() || enabled)
        {
            direct = Some((candidate, enabled));
        }
    }
    if let Some((path, enabled)) = direct {
        let mut name = "override".to_owned();
        while packs
            .iter()
            .any(|pack| pack.name.eq_ignore_ascii_case(&name))
        {
            name.push_str(" (mods)");
        }
        let files = count_files(&path);
        packs.push(OverridePackInfo {
            name,
            path,
            enabled,
            files,
            direct: true,
            conflict_count: 0,
            conflicts: Vec::new(),
        });
    }
    let order = override_order(data_dir, id);
    let position = |name: &str| {
        order
            .iter()
            .position(|ordered| ordered.eq_ignore_ascii_case(name))
            .unwrap_or(usize::MAX)
    };
    packs.sort_by(|a, b| {
        position(&a.name)
            .cmp(&position(&b.name))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    // Conflict detection: relative files present in more than one enabled pack.
    let mut owners: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, pack) in packs.iter().enumerate() {
        if !pack.enabled {
            continue;
        }
        for file in relative_files(&pack.path) {
            owners.entry(file).or_default().push(index);
        }
    }
    let conflicts: Vec<Vec<String>> = packs
        .iter()
        .enumerate()
        .map(|(index, _)| {
            owners
                .iter()
                .filter(|(_, list)| list.len() > 1 && list.contains(&index))
                .map(|(file, _)| file.clone())
                .collect()
        })
        .collect();
    for (index, pack) in packs.iter_mut().enumerate() {
        pack.conflict_count = conflicts[index].len();
        pack.conflicts = conflicts[index].iter().take(12).cloned().collect();
    }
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

#[derive(Clone, Debug)]
struct EffectiveDlc {
    id: String,
    name: String,
    content_dir: PathBuf,
    enabled: bool,
    detected: bool,
    persisted: bool,
}

fn discovery_roots(data_dir: &Path, id: &str, record: &TitleRecord) -> Vec<PathBuf> {
    let mut roots = vec![dlc_dir(data_dir, id)];
    if id == PRIMARY_TITLE {
        roots.push(title_root(data_dir, PRIMARY_TITLE).join("dlc"));
    }
    for dlc in &record.dlc {
        if !dlc.content_dir.as_os_str().is_empty() && plain_dir(&dlc.content_dir) {
            roots.push(dlc.content_dir.clone());
        }
    }
    let mut unique = Vec::new();
    for root in roots {
        if !unique.contains(&root) {
            unique.push(root);
        }
    }
    unique
}

fn discovered_for(
    data_dir: &Path,
    id: &str,
    record: &TitleRecord,
    game_dir: &Path,
) -> Vec<crate::library::DetectedAddon> {
    if game_dir.as_os_str().is_empty() || !plain_dir(game_dir) {
        return Vec::new();
    }
    crate::library::discover_addons(game_dir, &discovery_roots(data_dir, id, record))
}

fn primary_flag_for(id: &str, flags: Option<(bool, bool)>) -> Option<bool> {
    let (ultimate, vice) = flags?;
    if id.eq_ignore_ascii_case(PRIMARY_ULTIMATE_ID) {
        Some(ultimate)
    } else if id.eq_ignore_ascii_case(PRIMARY_VICE_ID) {
        Some(vice)
    } else {
        None
    }
}

fn effective_dlc(
    record: &TitleRecord,
    discovered: &[crate::library::DetectedAddon],
    primary_flags: Option<(bool, bool)>,
) -> Vec<EffectiveDlc> {
    let mut list: Vec<EffectiveDlc> = record
        .dlc
        .iter()
        .map(|dlc| EffectiveDlc {
            id: dlc.id.clone(),
            name: dlc.name.clone(),
            content_dir: dlc.content_dir.clone(),
            enabled: dlc.enabled,
            detected: discovered
                .iter()
                .any(|addon| addon.id.eq_ignore_ascii_case(&dlc.id)),
            persisted: true,
        })
        .collect();
    for addon in discovered {
        if list
            .iter()
            .any(|existing| existing.id.eq_ignore_ascii_case(&addon.id))
        {
            continue;
        }
        let enabled = primary_flag_for(&addon.id, primary_flags).unwrap_or(true);
        list.push(EffectiveDlc {
            id: addon.id.clone(),
            name: addon.name.clone(),
            content_dir: addon.content_dir.clone(),
            enabled,
            detected: true,
            persisted: false,
        });
    }
    list
}

pub(crate) fn catalog(config: &Config) -> Result<TitleCatalog> {
    let empty = config.paths.data_dir.as_os_str().is_empty();
    let data = if empty {
        config.paths.data_dir.clone()
    } else {
        base_data_dir(&config.paths.data_dir)?
    };
    let mut registry = if empty {
        Registry::default()
    } else {
        load(&data)?
    };
    registry.ensure_primary();
    // Library copies discovered from a MicrosoftGame.Config TitleId get an
    // automatic catalog entry and DLC controls even before manual registration.
    for copy in &config.library {
        let Some(id) = normalize_id(&copy.title_id) else {
            continue;
        };
        if id != PRIMARY_TITLE && registry.find(&id).is_none() {
            if let Some(record) = library_title_record(config, &id) {
                registry.titles.push(record);
            }
        }
    }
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
                scoped_title_root(&data, &record.id, &game_dir, &record.executable).join("saves")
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
            let discovered = if empty {
                Vec::new()
            } else {
                discovered_for(&data, &record.id, record, &game_dir)
            };
            let flags = primary.then_some((
                config.launch.ultimate_edition,
                config.launch.vice_city_pack,
            ));
            let dlc: Vec<DlcInfo> = effective_dlc(record, &discovered, flags)
                .into_iter()
                .map(|dlc| DlcInfo {
                    exists: !dlc.content_dir.as_os_str().is_empty()
                        && plain_dir(&dlc.content_dir),
                    id: dlc.id,
                    name: dlc.name,
                    content_dir: dlc.content_dir,
                    enabled: dlc.enabled,
                    detected: dlc.detected,
                    persisted: dlc.persisted,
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
                vise_dir: if empty {
                    PathBuf::new()
                } else {
                    vise_dir(&data, &record.id)
                },
                shaders_dir: if empty {
                    PathBuf::new()
                } else {
                    shaders_dir(&data, &record.id)
                },
                direct_override_dir: if empty {
                    PathBuf::new()
                } else {
                    direct_override_root(&data, &record.id)
                },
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
            override_order: Vec::new(),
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
    let title_id = require_known(config, &mut registry, title_id)?;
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
    let title_id = require_known(config, &mut registry, title_id)?;
    let store_id = normalize_store_id(id).context("Invalid DLC store ID.")?;
    let existing = registry.find(&title_id).context("Title record disappeared.")?.clone();
    if !existing.dlc.iter().any(|dlc| dlc.id == store_id) {
        let game_dir = if title_id == PRIMARY_TITLE {
            config.paths.game_dir.clone()
        } else {
            existing.game_dir.clone()
        };
        let detected = discovered_for(&data, &title_id, &existing, &game_dir)
            .into_iter()
            .find(|addon| addon.id == store_id)
            .with_context(|| format!("DLC {store_id} is not registered or detected for title {title_id}."))?;
        if let Some(record) = registry.find_mut(&title_id) {
            record.dlc.push(DlcEntry {
                id: detected.id,
                name: detected.name,
                content_dir: detected.content_dir,
                enabled,
            });
        }
        save(&data, &mut registry)?;
        return catalog(config);
    }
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
    let title_id = require_known(config, &mut registry, title_id)?;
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
    let mut registry = load(&data)?;
    let title_id = require_known(config, &mut registry, title_id)?;
    ensure!(safe_pack_name(name), "Invalid override pack name.");
    let existing = override_packs(&data, &title_id)
        .into_iter()
        .find(|pack| pack.name.eq_ignore_ascii_case(name))
        .with_context(|| format!("Override pack {name} was not found."))?;
    if existing.enabled != enabled {
        let next = if existing.direct {
            direct_override_dir(&data, &title_id).join(format!(
                "override{}",
                if enabled { "" } else { DISABLED_SUFFIX }
            ))
        } else {
            let root = overrides_dir(&data, &title_id);
            fs::create_dir_all(&root).with_context(|| format!("Creating {}", root.display()))?;
            root.join(if enabled {
                existing.name.clone()
            } else {
                format!("{}{DISABLED_SUFFIX}", existing.name)
            })
        };
        ensure!(
            fs::symlink_metadata(&next).is_err(),
            "Cannot toggle {}: the destination already exists.",
            existing.name
        );
        fs::rename(&existing.path, &next)
            .with_context(|| format!("Renaming {}", existing.path.display()))?;
    }
    save(&data, &mut registry)?;
    catalog(config)
}

/// Reorders an override pack up or down in the title's load order. Earlier
/// enabled packs win when the same relative file exists in several packs.
pub(crate) fn move_override_pack(
    config: &Config,
    title_id: &str,
    name: &str,
    up: bool,
) -> Result<TitleCatalog> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let mut registry = load(&data)?;
    let title_id = require_known(config, &mut registry, title_id)?;
    ensure!(safe_pack_name(name), "Invalid override pack name.");
    let packs = override_packs(&data, &title_id);
    let index = packs
        .iter()
        .position(|pack| pack.name.eq_ignore_ascii_case(name))
        .with_context(|| format!("Override pack {name} was not found."))?;
    if packs.len() > 1 {
        let target = if up {
            index.checked_sub(1)
        } else {
            (index + 1 < packs.len()).then_some(index + 1)
        };
        if let Some(target) = target {
            let mut order: Vec<String> = packs.iter().map(|pack| pack.name.clone()).collect();
            order.swap(index, target);
            if let Some(record) = registry.find_mut(&title_id) {
                record.override_order = order;
            }
            save(&data, &mut registry)?;
        }
    }
    catalog(config)
}

pub(crate) fn ensure_title_folder(config: &Config, title_id: &str, kind: &str) -> Result<PathBuf> {
    let data = base_data_dir(&config.paths.data_dir)?;
    let mut registry = load(&data)?;
    let title_id = require_known(config, &mut registry, title_id)?;
    let record = registry.find(&title_id).cloned();
    save(&data, &mut registry)?;
    let save_root = scoped_title_root(
        &data,
        &title_id,
        &record.as_ref().map(|r| r.game_dir.clone()).unwrap_or_default(),
        &record.as_ref().map(|r| r.executable.clone()).unwrap_or_default(),
    );
    let (path, check_parent) = match kind {
        "saves" => (save_root.clone().join("saves"), save_root.clone()),
        "mods" => (mods_dir(&data, &title_id), extension_root(&data, &title_id)),
        "overrides" => (overrides_dir(&data, &title_id), extension_root(&data, &title_id)),
        "dlc" => (dlc_dir(&data, &title_id), extension_root(&data, &title_id)),
        "vise" => (vise_dir(&data, &title_id), extension_root(&data, &title_id)),
        "shaders" => (shaders_dir(&data, &title_id), data.join("shaders/replace")),
        "direct-overrides" => (
            direct_override_root(&data, &title_id),
            direct_override_dir(&data, &title_id),
        ),
        _ => bail!("Unknown title folder."),
    };
    if let Ok(meta) = fs::symlink_metadata(&check_parent) {
        ensure!(meta.is_dir() && !linked(&meta), "Linked title folders cannot be managed: {}", check_parent.display());
    }
    fs::create_dir_all(&path).with_context(|| format!("Creating {}", path.display()))?;
    ensure!(plain_dir(&path), "Linked title folders cannot be managed: {}", path.display());
    if kind == "vise" {
        for sub in ["plugins", "scripts"] {
            let sub_dir = path.join(sub);
            fs::create_dir_all(&sub_dir)
                .with_context(|| format!("Creating {}", sub_dir.display()))?;
            ensure!(
                plain_dir(&sub_dir),
                "Linked title folders cannot be managed: {}",
                sub_dir.display()
            );
        }
        let ini = path.join("vise.ini");
        if fs::symlink_metadata(&ini).is_err() {
            let _ = fs::write(
                &ini,
                "plugins_dir = plugins\nscripts_dir = scripts\nenable_luau_watch = true\n",
            );
        }
    }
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
    /// Explicitly disabled DLC entries; for the primary title these override
    /// the historical launch flags when ownership is assembled.
    pub disabled_dlc_ids: Vec<String>,
    /// Extra folders scanned by the runtime's add-on discovery.
    pub dlc_dirs: Vec<PathBuf>,
    pub vise_dir: Option<PathBuf>,
    pub shaders_dir: Option<PathBuf>,
}

fn valid_dlc_id(id: &str) -> bool {
    normalize_store_id(id).is_some()
}

/// Active title id for the current game copy (manifest, library selection, or
/// the reference executable name).
pub(crate) fn active_title_id_for(
    game_dir: &Path,
    executable: &Path,
    selected_title_id: Option<&str>,
) -> Option<String> {
    crate::library::manifest_title_id(game_dir)
        .and_then(|value| normalize_id(&value))
        .or_else(|| selected_title_id.and_then(normalize_id))
        .or_else(|| {
            let exe = crate::library::active_executable_from(game_dir, executable);
            exe.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(GAME_EXE))
                .then(|| PRIMARY_TITLE.to_owned())
        })
}

fn unique_paths(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut unique = Vec::with_capacity(dirs.len());
    for dir in dirs {
        if !unique.contains(&dir) {
            unique.push(dir);
        }
    }
    unique
}

/// Per-title shader folder for a custom title, when the user created it.
/// The primary title keeps its existing resolution untouched.
pub(crate) fn custom_shaders_dir(
    data_dir: &Path,
    game_dir: &Path,
    executable: &Path,
    selected_title_id: Option<&str>,
) -> Option<PathBuf> {
    if data_dir.as_os_str().is_empty() {
        return None;
    }
    let title_id = active_title_id_for(game_dir, executable, selected_title_id)?;
    if title_id == PRIMARY_TITLE {
        return None;
    }
    let dir = shaders_dir(data_dir, &title_id);
    plain_dir(&dir).then_some(dir)
}

/// Launch additions for the active game. The primary title keeps the exact
/// historical `launch_env` result; a custom title gets its own TitleId,
/// DLC ownership, override packs and mods folder.
pub(crate) fn launch_env_for_game(
    data_dir: &Path,
    game_dir: &Path,
    executable: &Path,
    selected_title_id: Option<&str>,
    mods_enabled: bool,
) -> TitleLaunchEnv {
    launch_env_for_game_with_flags(
        data_dir,
        game_dir,
        executable,
        selected_title_id,
        mods_enabled,
        None,
    )
}

pub(crate) fn launch_env_for_game_with_flags(
    data_dir: &Path,
    game_dir: &Path,
    executable: &Path,
    selected_title_id: Option<&str>,
    mods_enabled: bool,
    primary_flags: Option<(bool, bool)>,
) -> TitleLaunchEnv {
    if data_dir.as_os_str().is_empty() {
        return TitleLaunchEnv::default();
    }
    let Some(title_id) = active_title_id_for(game_dir, executable, selected_title_id) else {
        return TitleLaunchEnv::default();
    };
    if title_id == PRIMARY_TITLE {
        return launch_env_primary(data_dir, Some(game_dir), mods_enabled, primary_flags);
    }
    let mut dlc_ids = Vec::new();
    let mut disabled_dlc_ids = Vec::new();
    let mut vfs_dirs = Vec::new();
    // Works for every game copy, including library copies that have not been
    // manually registered: they still discover and enable add-ons.
    let registry = load(data_dir).unwrap_or_default();
    let record = registry.find(&title_id).cloned().unwrap_or_else(|| {
        let executable = executable
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| safe_executable(name))
            .unwrap_or(GAME_EXE);
        TitleRecord {
            id: title_id.clone(),
            name: title_id.clone(),
            executable: executable.to_owned(),
            game_dir: game_dir.to_path_buf(),
            dlc: Vec::new(),
            override_order: Vec::new(),
        }
    });
    let dlc_dirs: Vec<PathBuf> = discovery_roots(data_dir, &title_id, &record)
        .into_iter()
        .filter(|dir| plain_dir(dir))
        .collect();
    let discovered = discovered_for(data_dir, &title_id, &record, game_dir);
    for dlc in effective_dlc(&record, &discovered, primary_flags) {
        if !valid_dlc_id(&dlc.id) {
            continue;
        }
        if dlc.enabled {
            if !dlc_ids.contains(&dlc.id) {
                dlc_ids.push(dlc.id.clone());
            }
            if dlc.persisted
                && !dlc.content_dir.as_os_str().is_empty()
                && plain_dir(&dlc.content_dir)
            {
                vfs_dirs.push(dlc.content_dir.clone());
            }
        } else {
            disabled_dlc_ids.push(dlc.id.clone());
        }
    }
    for pack in override_packs(data_dir, &title_id) {
        if pack.enabled && plain_dir(&pack.path) {
            vfs_dirs.push(pack.path);
        }
    }
    let mods = mods_dir(data_dir, &title_id);
    let title_mods = (mods_enabled && plain_dir(&mods)).then_some(mods);
    let title_vise = vise_dir(data_dir, &title_id);
    let title_shaders = shaders_dir(data_dir, &title_id);
    TitleLaunchEnv {
        title_id: Some(title_id),
        dlc_ids,
        mods_dir: title_mods,
        vfs_dirs: unique_paths(vfs_dirs),
        disabled_dlc_ids,
        dlc_dirs,
        vise_dir: plain_dir(&title_vise).then_some(title_vise),
        shaders_dir: plain_dir(&title_shaders).then_some(title_shaders),
    }
}

fn launch_env_primary(
    data_dir: &Path,
    game_dir: Option<&Path>,
    mods_enabled: bool,
    primary_flags: Option<(bool, bool)>,
) -> TitleLaunchEnv {
    if data_dir.as_os_str().is_empty() {
        return TitleLaunchEnv::default();
    }
    let has_registry = registry_path(data_dir).is_file();
    let has_extension = plain_dir(&extension_root(data_dir, PRIMARY_TITLE));
    let mut registry = load(data_dir).unwrap_or_default();
    registry.ensure_primary();
    let Some(primary) = registry.find(PRIMARY_TITLE).cloned() else {
        return TitleLaunchEnv::default();
    };
    let discovered = game_dir
        .map(|game_dir| {
            if game_dir.as_os_str().is_empty() {
                Vec::new()
            } else {
                discovered_for(data_dir, PRIMARY_TITLE, &primary, game_dir)
            }
        })
        .unwrap_or_default();
    // Keep the historical empty launch environment when no title settings and
    // no detected add-ons exist; otherwise detected primary DLCs honor the two
    // historical launch flags even without a registry file.
    if !has_registry && !has_extension && discovered.is_empty() {
        return TitleLaunchEnv::default();
    }
    let mut dlc_ids = Vec::new();
    let mut disabled_dlc_ids = Vec::new();
    let mut vfs_dirs = Vec::new();
    let mut dlc_dirs: Vec<PathBuf> = discovery_roots(data_dir, PRIMARY_TITLE, &primary)
        .into_iter()
        .filter(|dir| plain_dir(dir))
        .collect();
    for dlc in effective_dlc(&primary, &discovered, primary_flags) {
        if !valid_dlc_id(&dlc.id) {
            continue;
        }
        if dlc.enabled {
            if !dlc_ids.contains(&dlc.id) {
                dlc_ids.push(dlc.id.clone());
            }
            if dlc.persisted
                && !dlc.content_dir.as_os_str().is_empty()
                && plain_dir(&dlc.content_dir)
            {
                vfs_dirs.push(dlc.content_dir.clone());
            }
        } else {
            disabled_dlc_ids.push(dlc.id.clone());
        }
    }
    for pack in override_packs(data_dir, PRIMARY_TITLE) {
        if pack.enabled && plain_dir(&pack.path) {
            vfs_dirs.push(pack.path);
        }
    }
    let title_mods = extension_root(data_dir, PRIMARY_TITLE).join("mods");
    let mods = (mods_enabled && plain_dir(&title_mods)).then_some(title_mods);
    dlc_dirs = unique_paths(dlc_dirs);
    TitleLaunchEnv {
        title_id: Some(PRIMARY_TITLE.to_owned()),
        dlc_ids,
        mods_dir: mods,
        vfs_dirs: unique_paths(vfs_dirs),
        disabled_dlc_ids,
        dlc_dirs,
        // The primary title keeps its global VISE and shader replacement
        // folders; only custom titles use per-title folders.
        vise_dir: None,
        shaders_dir: None,
    }
}

pub(crate) fn launch_env(data_dir: &Path, mods_enabled: bool) -> TitleLaunchEnv {
    launch_env_primary(data_dir, None, mods_enabled, None)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompatibilityReport {
    pub generated: u64,
    pub titles: Vec<TitleCompatibility>,
    /// Badge for each `Config::library` entry, in the same order. Using the
    /// order keeps personal folder paths out of the report payload while
    /// giving every game card a status (including copies without a TitleId).
    pub library_badges: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TitleCompatibility {
    pub id: String,
    pub name: String,
    pub primary: bool,
    /// Launcher game-card compatibility badge: Verified, Playable, In-Game,
    /// Boots or Untested.
    pub badge: String,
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

/// Findings extracted from this session's logs by the automated "missing
/// stub / crash analyzer". Every stored string is already scrubbed of
/// personal folder paths by [`crate::diagnostics::redact::Redactor`].
#[derive(Default)]
struct LogFindings {
    missing_imports: BTreeSet<String>,
    unsupported_opcodes: BTreeSet<String>,
    d3d12_validation: BTreeSet<String>,
    fatal: bool,
}

impl LogFindings {
    fn has_any(&self) -> bool {
        !self.missing_imports.is_empty()
            || !self.unsupported_opcodes.is_empty()
            || !self.d3d12_validation.is_empty()
    }

    fn has_error(&self) -> bool {
        self.fatal || !self.missing_imports.is_empty()
    }
}

fn missing_import_from_line(text: &str) -> Option<&str> {
    for marker in ["larp: unimplemented import ", "unimplemented import ", "missing "] {
        let Some((_, rest)) = text.split_once(marker) else {
            continue;
        };
        let token = rest.split_whitespace().next().unwrap_or("");
        let token = token.trim_end_matches(|c: char| !c.is_ascii_graphic());
        if token.len() <= 240
            && token.contains('!')
            && !token.starts_with('!')
            && !token.ends_with('!')
            && token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Some(token);
        }
    }
    None
}

fn unsupported_opcode_from_line(text: &str) -> Option<String> {
    if let Some((_, rest)) = text.split_once("GFX10 code at ") {
        if let Some((offset, tail)) = rest.split_once(": ") {
            if let Some((what, _)) = tail.split_once(" is not supported") {
                return Some(format!("{} at {}", what.trim(), offset.trim()));
            }
        }
    }
    if let Some((_, rest)) = text.split_once("opcode=") {
        let token = rest
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | ')' | '"' | ']'))
            .next()
            .unwrap_or("")
            .trim_matches(',');
        if !token.is_empty() && token.len() <= 160 {
            return Some(token.to_owned());
        }
    }
    if let Some((_, rest)) = text.split_once("unsupported: ") {
        let what = rest.split(['\t', '\r', '\n']).next().unwrap_or(rest).trim();
        let what = what.split("  (").next().unwrap_or(what).trim();
        if !what.is_empty() && what.len() <= 160 {
            return Some(what.to_owned());
        }
    }
    if text.contains("without a vertex, pixel, compute or mesh program")
        || text.contains("unsupported geometry/amplification stage")
    {
        return Some("geometry/amplification stage".to_owned());
    }
    None
}

fn analyze_session_logs(lines: &[String], scrub: &crate::diagnostics::redact::Redactor) -> LogFindings {
    let mut findings = LogFindings::default();
    for raw in lines {
        let line = scrub.line(raw);
        if let Some(import) = missing_import_from_line(&line) {
            findings.missing_imports.insert(import.to_owned());
        }
        if let Some(opcode) = unsupported_opcode_from_line(&line) {
            findings.unsupported_opcodes.insert(opcode);
        }
        let lower = line.to_ascii_lowercase();
        let validation = lower.contains("d3d12_message_id")
            || lower.contains("d3d12 error")
            || lower.contains("d3d12 warning")
            || lower.contains("d3d12 validation")
            || lower.contains("dxgi_error_device_removed")
            || lower.contains("device_removed")
            || (lower.contains("device removed") && lower.contains("d3d12"))
            || lower.contains("larp: host gpu failure");
        if validation {
            let fatal = lower.contains("d3d12 error")
                || lower.contains("device_removed")
                || lower.contains("dxgi_error_device_removed")
                || (lower.contains("device removed") && lower.contains("d3d12"))
                || lower.contains("larp: host gpu failure")
                || (lower.contains("error") && lower.contains("d3d12"));
            findings.fatal |= fatal;
            let mut entry = line.trim().to_owned();
            if entry.len() > 240 {
                entry.truncate(entry.floor_char_boundary(240));
                entry.push_str("…");
            }
            if !entry.is_empty() {
                findings.d3d12_validation.insert(entry);
            }
        }
    }
    findings
}

fn summarize_findings(label: &str, items: &BTreeSet<String>, empty: &str) -> String {
    if items.is_empty() {
        return empty.to_owned();
    }
    let shown: Vec<&str> = items.iter().take(12).map(String::as_str).collect();
    let mut detail = format!("{} {}: {}", items.len(), label, shown.join(", "));
    if items.len() > shown.len() {
        detail.push_str(&format!(" (+{} more)", items.len() - shown.len()));
    }
    detail
}

fn analyzer_checks(findings: &LogFindings) -> Vec<CompatCheck> {
    vec![
        check(
            "imports",
            "Missing GDK / Win32 imports",
            if findings.missing_imports.is_empty() { "ok" } else { "warn" },
            summarize_findings(
                "missing import(s)",
                &findings.missing_imports,
                "No missing GDK or Win32 imports found in the current session logs.",
            ),
        ),
        check(
            "shader_opcodes",
            "Unsupported shader opcodes",
            if findings.unsupported_opcodes.is_empty() { "ok" } else { "warn" },
            summarize_findings(
                "unsupported shader opcode(s)",
                &findings.unsupported_opcodes,
                "No unsupported shader opcodes found in the current session logs.",
            ),
        ),
        check(
            "d3d12_validation",
            "D3D12 validation errors",
            if findings.d3d12_validation.is_empty() {
                "ok"
            } else if findings.fatal {
                "error"
            } else {
                "warn"
            },
            summarize_findings(
                "D3D12 validation message(s)",
                &findings.d3d12_validation,
                "No D3D12 validation errors found in the current session logs.",
            ),
        ),
    ]
}

fn is_primary_copy(config: &Config, copy: &crate::library::GameCopy) -> bool {
    copy.title_id.eq_ignore_ascii_case(PRIMARY_TITLE)
        || Path::new(&copy.executable)
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(GAME_EXE))
        || (!config.paths.game_dir.as_os_str().is_empty()
            && copy.title_id.is_empty()
            && crate::library::same_path(&copy.path, &config.paths.game_dir)
            && copy.executable.as_os_str().is_empty())
}

fn library_copy_badge(
    config: &Config,
    copy: &crate::library::GameCopy,
    findings: &LogFindings,
    session_tested: bool,
) -> String {
    if is_primary_copy(config, copy) {
        return "Verified".to_owned();
    }
    let launched = copy.last_played > 0;
    let active = crate::library::same_path(&copy.path, &config.paths.game_dir);
    let tested = launched || (active && session_tested);
    let badge = if findings.has_error() && tested {
        "Boots"
    } else if tested {
        if findings.has_any() { "In-Game" } else { "Playable" }
    } else if copy.shaders == "ready" {
        "Playable"
    } else {
        "Untested"
    };
    badge.to_owned()
}

fn compatibility_badge(
    config: &Config,
    title: &TitleInfo,
    findings: &LogFindings,
    session_tested: bool,
) -> String {
    if title.primary {
        return "Verified".to_owned();
    }
    let copy = config.library.iter().find(|copy| {
        (!copy.title_id.is_empty() && copy.title_id.eq_ignore_ascii_case(&title.id))
            || (!title.game_dir.as_os_str().is_empty()
                && crate::library::same_path(&copy.path, &title.game_dir))
    });
    if let Some(copy) = copy {
        if is_primary_copy(config, copy) {
            return "Verified".to_owned();
        }
        return library_copy_badge(config, copy, findings, session_tested);
    }
    let active = !title.game_dir.as_os_str().is_empty()
        && crate::library::same_path(&title.game_dir, &config.paths.game_dir);
    let tested = active && session_tested;
    if findings.has_error() && tested {
        "Boots".to_owned()
    } else if tested && findings.has_any() {
        "In-Game".to_owned()
    } else {
        "Untested".to_owned()
    }
}

#[cfg(test)]
pub(crate) fn compatibility_report(config: &Config) -> Result<CompatibilityReport> {
    compatibility_report_with_logs(config, Path::new(""), &[])
}

pub(crate) fn compatibility_report_with_logs(
    config: &Config,
    base: &Path,
    logs: &[String],
) -> Result<CompatibilityReport> {
    let catalog = catalog(config)?;
    let scrub = crate::diagnostics::redact::Redactor::new(&config.paths, base);
    let findings = analyze_session_logs(logs, &scrub);
    let session_tested = !logs.is_empty();
    let has_custom_titles = catalog.titles.iter().any(|title| !title.primary);
    let data = config.paths.data_dir.clone();
    let generated = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    let library_badges: Vec<String> = config
        .library
        .iter()
        .map(|copy| library_copy_badge(config, copy, &findings, session_tested))
        .collect();
    let mut titles = Vec::with_capacity(catalog.titles.len());
    for title in &catalog.titles {
        let mut checks = Vec::new();
        let badge = compatibility_badge(config, title, &findings, session_tested);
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

        // Session log findings belong to newly tested titles. When custom
        // titles exist, the reference title's report card stays unchanged.
        if !title.primary || !has_custom_titles {
            checks.extend(analyzer_checks(&findings));
        }
        // Strip personal folder paths from every check, including the
        // existing layout, game, runtime, saves, mods and override details.
        for item in &mut checks {
            item.detail = scrub.line(&item.detail);
        }
        let status = overall_status(&checks);
        titles.push(TitleCompatibility {
            id: title.id.clone(),
            name: title.name.clone(),
            primary: title.primary,
            badge,
            status,
            checks,
        });
    }
    Ok(CompatibilityReport { generated, titles, library_badges })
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
    fn custom_save_and_backup_folders_are_scoped_by_executable_hash() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let game = cfg.paths.game_dir.clone();
        fs::write(game.join("Game.exe"), b"custom-exe").unwrap();
        let data = cfg.paths.data_dir.clone();
        let legacy = extension_root(&data, "1234ABCD");
        fs::create_dir_all(legacy.join("saves")).unwrap();
        fs::write(legacy.join("saves/slot.bin"), b"save").unwrap();
        fs::create_dir_all(legacy.join("saves-backup-v1-123")).unwrap();
        fs::write(legacy.join("saves-backup-v1-123/backup.json"), b"{}").unwrap();
        fs::create_dir_all(legacy.join("mods")).unwrap();
        fs::write(legacy.join("mods/keep.dll"), b"mod").unwrap();
        upsert_title(&cfg, "1234ABCD", "Custom", Some("Game.exe"), Some(&game)).unwrap();
        let hash = crate::library::executable_hash(&game.join("Game.exe")).unwrap();
        let scoped = legacy.join(&hash);
        let catalog = catalog(&cfg).unwrap();
        let custom = catalog.titles.iter().find(|t| t.id == "1234ABCD").unwrap();
        assert_eq!(custom.save_dir, scoped.join("saves"));
        assert_eq!(fs::read(scoped.join("saves/slot.bin")).unwrap(), b"save");
        assert!(scoped.join("saves-backup-v1-123/backup.json").is_file());
        assert!(legacy.join("mods/keep.dll").is_file());
        // The primary title keeps its historical save path.
        assert_eq!(saves_dir(&data, PRIMARY_TITLE), data.join("7952987A/saves"));
    }

    #[test]
    fn custom_launch_environment_is_scoped_to_the_active_title() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let game = temp.path().join("custom-game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("Game.exe"), b"custom-exe").unwrap();
        fs::write(
            game.join("MicrosoftGame.Config"),
            r#"<Game><TitleId>1234ABCD</TitleId><ExecutableList><Executable Name="Game.exe" /></ExecutableList></Game>"#,
        )
        .unwrap();
        upsert_title(&cfg, "1234ABCD", "Custom", Some("Game.exe"), Some(&game)).unwrap();
        let data = &cfg.paths.data_dir;
        let pack = overrides_dir(data, "1234ABCD").join("pack");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("asset.bin"), b"x").unwrap();
        let mods = mods_dir(data, "1234ABCD");
        fs::create_dir_all(&mods).unwrap();
        let env = launch_env_for_game(data, &game, &game.join("Game.exe"), None, true);
        assert_eq!(env.title_id.as_deref(), Some("1234ABCD"));
        assert_eq!(env.mods_dir, Some(mods));
        assert_eq!(env.vfs_dirs, vec![pack]);
        // The primary title's environment path is unchanged.
        let primary = launch_env(data, true);
        assert_eq!(primary.title_id.as_deref(), Some(PRIMARY_TITLE));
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
    fn detected_addons_direct_override_and_load_order_work() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let data = &cfg.paths.data_dir;
        let game = &cfg.paths.game_dir;
        fs::write(
            game.join("MicrosoftGame.Config"),
            r#"<Game><TitleId>7952987A</TitleId><StoreId>9BASE0000001</StoreId><AllowedProducts><AllowedProduct>9SEASON00001</AllowedProduct></AllowedProducts></Game>"#,
        )
        .unwrap();
        let season = game.join("DLC/SeasonPass");
        fs::create_dir_all(&season).unwrap();
        fs::write(
            season.join("MicrosoftGame.Config"),
            r#"<Game><StoreId>9SEASON00001</StoreId><DefaultDisplayName>Season Pass</DefaultDisplayName><TargetDeviceFamilyForDLC/></Game>"#,
        )
        .unwrap();
        fs::write(season.join("content.bin"), b"dlc").unwrap();
        let catalog = catalog(&cfg).unwrap();
        let detected = catalog.titles[0]
            .dlc
            .iter()
            .find(|dlc| dlc.id == "9SEASON00001")
            .expect("detected DLC listed");
        assert!(detected.detected && !detected.persisted && detected.enabled);
        assert_eq!(detected.name, "Season Pass");

        // Toggling a detected add-on persists the override and filters launch.
        let disabled = set_dlc_enabled(&cfg, PRIMARY_TITLE, "9SEASON00001", false).unwrap();
        let entry = disabled.titles[0]
            .dlc
            .iter()
            .find(|dlc| dlc.id == "9SEASON00001")
            .unwrap();
        assert!(!entry.enabled && entry.persisted);
        fs::create_dir_all(dlc_dir(data, PRIMARY_TITLE)).unwrap();
        let env = launch_env_for_game_with_flags(
            data,
            game,
            &game.join(GAME_EXE),
            None,
            true,
            Some((true, true)),
        );
        assert!(!env.dlc_ids.iter().any(|id| id == "9SEASON00001"));
        assert!(env.dlc_dirs.iter().any(|dir| dir == &dlc_dir(data, PRIMARY_TITLE)));

        // Override packs: legacy packs + canonical direct root, load order and conflicts.
        let pack_a = overrides_dir(data, PRIMARY_TITLE).join("alpha");
        let pack_b = overrides_dir(data, PRIMARY_TITLE).join("beta");
        for pack in [&pack_a, &pack_b] {
            fs::create_dir_all(pack.join("textures")).unwrap();
            fs::write(pack.join("textures/shared.dds"), b"x").unwrap();
        }
        let direct = direct_override_root(data, PRIMARY_TITLE);
        fs::create_dir_all(direct.join("textures")).unwrap();
        fs::write(direct.join("textures/shared.dds"), b"y").unwrap();
        let packs = override_packs(data, PRIMARY_TITLE);
        let names: Vec<&str> = packs.iter().map(|pack| pack.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "beta", "override"]);
        let direct_pack = packs.iter().find(|pack| pack.direct).unwrap();
        assert_eq!(direct_pack.conflict_count, 1);
        assert_eq!(direct_pack.conflicts, vec!["textures/shared.dds"]);

        let moved = move_override_pack(&cfg, PRIMARY_TITLE, "override", true).unwrap();
        let order: Vec<&str> = moved.titles[0]
            .overrides
            .iter()
            .map(|pack| pack.name.as_str())
            .collect();
        assert_eq!(order, vec!["alpha", "override", "beta"]);
        let env = launch_env_for_game_with_flags(
            data,
            game,
            &game.join(GAME_EXE),
            None,
            true,
            Some((true, true)),
        );
        let vfs_packs: Vec<PathBuf> = env
            .vfs_dirs
            .iter()
            .filter(|dir| dir.starts_with(overrides_dir(data, PRIMARY_TITLE)) || **dir == direct)
            .cloned()
            .collect();
        assert_eq!(vfs_packs, vec![pack_a.clone(), direct.clone(), pack_b.clone()]);

        set_override_enabled(&cfg, PRIMARY_TITLE, "override", false).unwrap();
        assert!(direct.parent().unwrap().join("override.disabled").is_dir());
        assert!(!direct.exists());
        set_override_enabled(&cfg, PRIMARY_TITLE, "override", true).unwrap();
        assert!(direct.is_dir());
    }

    #[test]
    fn unregistered_library_copy_and_legacy_primary_detect_dlc() {
        let temp = tempfile::tempdir().unwrap();
        let mut cfg = config(temp.path());
        let other = temp.path().join("other-game");
        fs::create_dir_all(other.join("DLC/Addon")).unwrap();
        fs::write(
            other.join("MicrosoftGame.Config"),
            r#"<Game><TitleId>12345678</TitleId><StoreId>9BASE000002</StoreId><AllowedProducts><AllowedProduct>9FREEDLC01</AllowedProduct></AllowedProducts></Game>"#,
        )
        .unwrap();
        fs::write(other.join("game.exe"), b"exe").unwrap();
        fs::write(
            other.join("DLC/Addon/MicrosoftGame.Config"),
            r#"<Game><StoreId>9FREEDLC01</StoreId><DefaultDisplayName>Free Add-on</DefaultDisplayName></Game>"#,
        )
        .unwrap();
        fs::write(other.join("DLC/Addon/content.bin"), b"dlc").unwrap();
        cfg.library.push(crate::library::GameCopy {
            path: other.clone(),
            title: "Other Game".into(),
            console: "series-x".into(),
            executable: PathBuf::from("game.exe"),
            title_id: "12345678".into(),
            ..Default::default()
        });
        let catalog = catalog(&cfg).unwrap();
        let entry = catalog
            .titles
            .iter()
            .find(|title| title.id == "12345678")
            .expect("library copy listed without manual registration");
        assert!(entry.dlc.iter().any(|dlc| dlc.id == "9FREEDLC01" && dlc.enabled));
        let env = launch_env_for_game_with_flags(
            &cfg.paths.data_dir,
            &other,
            &other.join("game.exe"),
            Some("12345678"),
            true,
            None,
        );
        assert!(env.dlc_ids.iter().any(|id| id == "9FREEDLC01"));

        // Legacy primary install with no registry/extension folder still
        // detects DLCs and respects the historical launch flags.
        let data = temp.path().join("legacy-data");
        let game = temp.path().join("primary-game");
        fs::create_dir_all(game.join("DLC/Pack")).unwrap();
        fs::write(
            game.join("MicrosoftGame.Config"),
            r#"<Game><TitleId>7952987A</TitleId><StoreId>9BASE000003</StoreId><AllowedProducts><AllowedProduct>9PN4LLBR8RCH</AllowedProduct></AllowedProducts></Game>"#,
        )
        .unwrap();
        fs::write(
            game.join("DLC/Pack/MicrosoftGame.Config"),
            r#"<Game><StoreId>9PN4LLBR8RCH</StoreId><DefaultDisplayName>Vice City Pack</DefaultDisplayName></Game>"#,
        )
        .unwrap();
        fs::write(game.join("DLC/Pack/content.bin"), b"dlc").unwrap();
        let off = launch_env_primary(&data, Some(&game), true, Some((false, false)));
        assert_eq!(off.title_id.as_deref(), Some(PRIMARY_TITLE));
        assert!(!off.dlc_ids.iter().any(|id| id == "9PN4LLBR8RCH"));
        assert!(off.disabled_dlc_ids.iter().any(|id| id == "9PN4LLBR8RCH"));
        let on = launch_env_primary(&data, Some(&game), true, Some((true, true)));
        assert!(on.dlc_ids.iter().any(|id| id == "9PN4LLBR8RCH"));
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
        assert_eq!(primary.badge, "Verified");
        assert_eq!(primary.status, "ok");
        assert!(primary.checks.iter().any(|check| check.id == "dlc" && check.detail.contains("9PN4LLBR8RCH")));
        let custom = &report.titles[1];
        assert!(!custom.primary);
        assert_eq!(custom.badge, "Untested");
        assert_eq!(custom.status, "warn");
        assert!(custom.checks.iter().any(|check| check.id == "dlc" && check.status == "warn"));
        assert!(custom.checks.iter().any(|check| check.id == "layout" && check.detail.contains("1234ABCD")));
    }

    #[test]
    fn compatibility_report_analyzes_logs_and_strips_personal_paths() {
        let temp = tempfile::tempdir().unwrap();
        let mut cfg = config(temp.path());
        upsert_title(&cfg, "1234ABCD", "Second Game", Some("game.exe"), Some(&cfg.paths.game_dir)).unwrap();
        cfg.library.push(crate::library::GameCopy {
            path: cfg.paths.game_dir.clone(),
            title: "Second Game".into(),
            console: "series-x".into(),
            title_id: "1234ABCD".into(),
            executable: PathBuf::from("game.exe"),
            last_played: 10,
            shaders: "ready".into(),
            ..Default::default()
        });
        cfg.library.push(crate::library::GameCopy {
            path: temp.path().join("reference-copy"),
            title: "Reference copy".into(),
            console: "series-x".into(),
            executable: PathBuf::from(GAME_EXE),
            ..Default::default()
        });
        let logs = vec![
            "Game: missing      xgameruntime.dll!XGameRuntimeInitialize".to_owned(),
            "Game: larp: unimplemented import d3d12.dll!D3D12GetInterface called".to_owned(),
            "Shaders: WARN larp_gpu::pipeline: shader: unsupported opcode; shader skipped (general profile) opcode=v_round_f64 error=\"GFX10 code at 0x1a4: v_round_f64 is not supported\"".to_owned(),
            "Game: D3D12 ERROR: ID3D12Device::CreateCommittedResource failed at C:\\Users\\PrivateUser\\Secret Game\\file.cpp".to_owned(),
        ];
        let report = compatibility_report_with_logs(&cfg, Path::new(""), &logs).unwrap();
        let primary = &report.titles[0];
        assert_eq!(primary.badge, "Verified");
        assert_eq!(primary.status, "ok");
        let custom = &report.titles[1];
        assert_eq!(custom.badge, "Boots");
        assert_eq!(report.library_badges, ["Boots", "Verified"]);
        let imports = custom.checks.iter().find(|check| check.id == "imports").unwrap();
        assert_eq!(imports.status, "warn");
        assert!(imports.detail.contains("xgameruntime.dll!XGameRuntimeInitialize"));
        assert!(imports.detail.contains("d3d12.dll!D3D12GetInterface"));
        let opcodes = custom.checks.iter().find(|check| check.id == "shader_opcodes").unwrap();
        assert_eq!(opcodes.status, "warn");
        assert!(opcodes.detail.contains("v_round_f64"));
        let validation = custom.checks.iter().find(|check| check.id == "d3d12_validation").unwrap();
        assert_eq!(validation.status, "error");
        assert!(validation.detail.contains("CreateCommittedResource"));
        assert!(!validation.detail.contains("PrivateUser"));
        assert!(!validation.detail.contains("Secret Game"));
    }

    #[test]
    fn compatibility_report_scrubs_paths_from_every_check_detail() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = config(temp.path());
        let report = compatibility_report_with_logs(&cfg, temp.path(), &[]).unwrap();
        let json = serde_json::to_string(&report).unwrap();
        let marker = temp.path().file_name().unwrap().to_string_lossy().into_owned();
        assert!(!json.contains(&marker), "personal folder path leaked: {json}");
        assert!(
            report.titles[0]
                .checks
                .iter()
                .all(|check| !check.detail.contains(&marker)),
            "check details must not include the launcher folder path"
        );
        assert!(
            report.titles[0]
                .checks
                .iter()
                .any(|check| check.id == "layout" && check.detail.contains("<DATA>")),
            "layout detail should use redacted data-folder token"
        );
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
