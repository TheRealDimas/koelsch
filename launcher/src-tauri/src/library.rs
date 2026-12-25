//! Multi-title game library for KOELSCH.
//!
//! The library keeps an unlimited list of game folders, optional roots that
//! are scanned for more games, the active copy, and per-copy prewarm state.
//! Every folder is detected from its package manifest and executable, so the
//! launcher is not tied to one game file name or one TitleId.

use std::{
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use quick_xml::{Reader, events::Event};
use serde::{Deserialize, Serialize};

use crate::config::{Config, GAME_EXE, Paths};

const MANIFEST_LIMIT: u64 = 512 * 1024;
const TITLE_LIMIT: usize = 80;
const PRIMARY_TITLE_ID: &str = "7952987A";
const ACTIVE_TITLE_MARKER: &str = "active-title";
/// Folder levels below a library root that are searched for game folders.
const MAX_SCAN_DEPTH: usize = 3;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GameCopy {
    /// Game folder selected by the player.
    pub path: PathBuf,
    /// Display name, from the manifest or the folder name.
    pub title: String,
    /// Eight-digit TitleId from `MicrosoftGame.Config`, when present.
    pub title_id: String,
    /// Detected game executable inside `path`.
    pub executable: PathBuf,
    /// Unix time added to the library.
    pub added: u64,
    /// Unix time of the last Play.
    pub last_played: u64,
    /// True when the folder and its executable currently exist.
    pub ready: bool,
    /// Prewarm state: `never`, `needed`, `partial` or `ready`.
    pub prewarm_state: String,
    /// Prewarm level used by the last run: `essential` or `complete`.
    pub prewarm_level: String,
    /// Shader containers reported prepared by the last run.
    pub prewarm_prepared: u64,
    /// Total shader containers reported by the last run.
    pub prewarm_total: u64,
    /// Unix time of the last prewarm run.
    pub prewarm_at: u64,
}

impl Default for GameCopy {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            title: String::new(),
            title_id: String::new(),
            executable: PathBuf::new(),
            added: 0,
            last_played: 0,
            ready: false,
            prewarm_state: "never".into(),
            prewarm_level: String::new(),
            prewarm_prepared: 0,
            prewarm_total: 0,
            prewarm_at: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Manifest {
    title_id: Option<String>,
    display_name: Option<String>,
    executables: Vec<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or(0)
}

fn path_key(path: &Path) -> String {
    let mut key = path
        .to_string_lossy()
        .replace('/', std::path::MAIN_SEPARATOR_STR);
    while key.len() > 3 && key.ends_with(std::path::MAIN_SEPARATOR) {
        key.pop();
    }
    #[cfg(windows)]
    key.make_ascii_lowercase();
    key
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

#[cfg(windows)]
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

#[cfg(not(windows))]
fn strip_verbatim(path: PathBuf) -> PathBuf {
    path
}

fn clean_title(value: &str) -> Option<String> {
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim();
    if text.is_empty() || text.to_ascii_lowercase().starts_with("ms-resource:") {
        return None;
    }
    Some(text.chars().take(TITLE_LIMIT).collect())
}

fn clean_id(value: &str) -> Option<String> {
    let text = value.trim();
    if text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) && text != "00000000" {
        Some(text.to_ascii_uppercase())
    } else {
        None
    }
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn push_executable(list: &mut Vec<String>, raw: &str) {
    let raw = raw.trim().trim_matches('"');
    if raw.is_empty() || raw.to_ascii_lowercase().starts_with("ms-resource:") {
        return;
    }
    let normalized = raw
        .replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    if !list
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&normalized))
    {
        list.push(normalized);
    }
}

fn apply_attribute(info: &mut Manifest, name: &str, key: &str, value: &str) {
    match (name, key) {
        ("identity", "titleid" | "title_id" | "title-id") => {
            if info.title_id.is_none() {
                info.title_id = clean_id(value);
            }
        }
        ("defaultdisplayname", "value" | "name") => {
            if info.display_name.is_none() {
                info.display_name = clean_title(value);
            }
        }
        ("executable" | "executablepath", "name" | "path" | "value" | "executable") => {
            push_executable(&mut info.executables, value);
        }
        (_, "executable" | "executablepath" | "executable_path") => {
            push_executable(&mut info.executables, value);
        }
        _ => {}
    }
}

fn manifest(folder: &Path) -> Manifest {
    let mut info = Manifest::default();
    let Some(path) = crate::package::find_title_manifest(folder) else {
        return info;
    };
    let Ok(file) = File::open(&path) else {
        return info;
    };
    let mut reader = Reader::from_reader(BufReader::new(file.take(MANIFEST_LIMIT)));
    let mut buffer = Vec::new();
    let mut capture: Option<String> = None;
    let mut text = String::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) => {
                let name = tag.name().as_ref().to_ascii_lowercase();
                for attr in tag.attributes().flatten() {
                    let key = attr.key.as_ref().to_ascii_lowercase();
                    let value = decode_entities(attr.value.as_ref());
                    apply_attribute(&mut info, &name, &key, &value);
                }
                if matches!(
                    name.as_str(),
                    "titleid"
                        | "title_id"
                        | "title-id"
                        | "defaultdisplayname"
                        | "executable"
                        | "executablepath"
                ) {
                    capture = Some(name);
                    text.clear();
                }
            }
            Ok(Event::Empty(tag)) => {
                let name = tag.name().as_ref().to_ascii_lowercase();
                for attr in tag.attributes().flatten() {
                    let key = attr.key.as_ref().to_ascii_lowercase();
                    let value = decode_entities(attr.value.as_ref());
                    apply_attribute(&mut info, &name, &key, &value);
                }
            }
            Ok(Event::Text(event)) if capture.is_some() => {
                text.push_str(&decode_entities(event.as_ref()));
            }
            Ok(Event::CData(event)) if capture.is_some() => {
                text.push_str(&decode_entities(event.as_ref()));
            }
            Ok(Event::End(tag)) if capture.is_some() => {
                let name = tag.name().as_ref().to_ascii_lowercase();
                if capture.as_deref() == Some(name.as_str()) {
                    match name.as_str() {
                        "titleid" | "title_id" | "title-id" if info.title_id.is_none() => {
                            info.title_id = clean_id(&text);
                        }
                        "defaultdisplayname" if info.display_name.is_none() => {
                            info.display_name = clean_title(&text);
                        }
                        "executable" => push_executable(&mut info.executables, &text),
                        _ => {}
                    }
                    capture = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
    info
}

fn is_launcher_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("koelsch")
        || lower.starts_with("launcher")
        || lower.starts_with("larp")
        || lower.starts_with("vodka")
        || lower.starts_with("unins")
}

fn detect_executable(folder: &Path, info: &Manifest) -> Option<PathBuf> {
    for name in &info.executables {
        let relative = folder.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
        if relative.is_file() {
            return Some(strip_verbatim(relative));
        }
        if let Some(file) = Path::new(name).file_name() {
            let direct = folder.join(file);
            if direct.is_file() {
                return Some(strip_verbatim(direct));
            }
        }
    }
    let reference = folder.join(GAME_EXE);
    if reference.is_file() {
        return Some(strip_verbatim(reference));
    }
    // A package manifest without a usable ExecutableList entry may still hold
    // one non-launcher game executable. Without a manifest, only the reference
    // executable marks a game folder: arbitrary tools and installers must not
    // become library entries and hide the real game folders below a root.
    if info.title_id.is_none() && info.executables.is_empty() {
        return None;
    }
    let mut candidates: Vec<PathBuf> = fs::read_dir(folder)
        .ok()?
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
                    .is_some_and(|name| !is_launcher_name(name))
        })
        .collect();
    candidates.sort_by_key(|path| path.to_string_lossy().to_ascii_lowercase());
    candidates.into_iter().next().map(strip_verbatim)
}

fn is_reference_exe(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(GAME_EXE))
}

fn title_id_for(info: &Manifest, executable: &Path) -> String {
    info.title_id.clone().unwrap_or_else(|| {
        if is_reference_exe(executable) {
            PRIMARY_TITLE_ID.to_owned()
        } else {
            String::new()
        }
    })
}

fn fallback_title(info: &Manifest, folder: &Path) -> String {
    info.display_name
        .clone()
        .or_else(|| {
            folder
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "Game".into())
}

pub(crate) fn try_detect(path: &Path) -> Option<GameCopy> {
    let folder = fs::canonicalize(path).ok()?;
    if !folder.is_dir() {
        return None;
    }
    let folder = strip_verbatim(folder);
    let info = manifest(&folder);
    let executable = detect_executable(&folder, &info)?;
    let title_id = title_id_for(&info, &executable);
    let title = fallback_title(&info, &folder);
    Some(GameCopy {
        path: folder,
        title,
        title_id,
        executable,
        added: now(),
        ready: true,
        ..GameCopy::default()
    })
}

/// True when `folder` holds a game executable recognized by the library.
pub(crate) fn has_game(folder: &Path) -> bool {
    let info = manifest(folder);
    detect_executable(folder, &info).is_some()
}

/// The executable for a game folder, or the reference name as a fallback so
/// callers can report a specific missing file.
pub(crate) fn game_executable(game_dir: &Path) -> PathBuf {
    let info = manifest(game_dir);
    detect_executable(game_dir, &info).unwrap_or_else(|| game_dir.join(GAME_EXE))
}

/// Finds the active library entry that matches the configured game folder.
pub(crate) fn active_copy(config: &Config) -> Option<&GameCopy> {
    config
        .library
        .iter()
        .find(|copy| same_path(&copy.path, &config.paths.game_dir))
}

fn refresh_copy(copy: &mut GameCopy) {
    let folder = copy.path.clone();
    let info = manifest(&folder);
    let detected = detect_executable(&folder, &info);
    copy.ready = detected.is_some();
    if let Some(executable) = detected {
        copy.executable = executable;
        copy.title_id = title_id_for(&info, &copy.executable);
        if copy.title.trim().is_empty() {
            copy.title = fallback_title(&info, &folder);
        }
    }
    if copy.ready && copy.prewarm_state.is_empty() {
        copy.prewarm_state = "never".into();
    }
}

fn active_title_id(config: &Config) -> Option<String> {
    if let Some(copy) = active_copy(config) {
        let id = copy.title_id.trim();
        if id.len() == 8 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Some(id.to_ascii_uppercase());
        }
        let info = manifest(&config.paths.game_dir);
        if let Some(id) = info.title_id {
            return Some(id);
        }
        // A ready copy without a TitleId still gets its own settings folder so
        // it never shares the reference title's settings, saves or crash data.
        if copy.ready {
            return Some("00000000".to_owned());
        }
    }
    if config.paths.game_dir.as_os_str().is_empty() || !has_game(&config.paths.game_dir) {
        return None;
    }
    let info = manifest(&config.paths.game_dir);
    if let Some(id) = info.title_id {
        return Some(id);
    }
    if is_reference_exe(&game_executable(&config.paths.game_dir)) {
        Some(PRIMARY_TITLE_ID.to_owned())
    } else {
        Some("00000000".to_owned())
    }
}

/// Brings `<data>/active-title` in line with the active copy so settings.ini
/// is read and written under the selected TitleId. The reference title keeps
/// the historical 7952987A folder.
pub(crate) fn sync_active_title_marker(config: &Config) {
    let data_dir = &config.paths.data_dir;
    if data_dir.as_os_str().is_empty() {
        return;
    }
    let marker = data_dir.join(ACTIVE_TITLE_MARKER);
    match active_title_id(config) {
        Some(id) if id != PRIMARY_TITLE_ID => {
            if fs::create_dir_all(data_dir).is_ok() {
                let _ = fs::write(marker, format!("{id}\n"));
            }
        }
        _ => {
            let _ = fs::remove_file(marker);
        }
    }
}

/// TitleId used by launcher settings for this data directory.
pub(crate) fn settings_title_id(data_dir: &Path) -> String {
    fs::read_to_string(data_dir.join(ACTIVE_TITLE_MARKER))
        .ok()
        .map(|text| text.trim().to_ascii_uppercase())
        .filter(|text| text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .unwrap_or_else(|| PRIMARY_TITLE_ID.to_owned())
}

fn select_copy(config: &mut Config, path: &Path) -> Result<()> {
    let copy = config
        .library
        .iter_mut()
        .find(|copy| same_path(&copy.path, path))
        .context("That folder is not in the library")?;
    refresh_copy(copy);
    ensure!(
        copy.ready,
        "The game executable was not found in that folder"
    );
    config.paths.game_dir = copy.path.clone();
    let bindings = copy.path.join("bindings.ini");
    config.paths.bindings = if bindings.is_file() {
        bindings
    } else {
        PathBuf::new()
    };
    sync_active_title_marker(config);
    Ok(())
}

/// Adds a folder, or refreshes it when it is already in the library, and makes
/// it the active game.
pub(crate) fn add(config: &mut Config, path: &Path) -> Result<()> {
    let mut detected = try_detect(path).with_context(|| {
        format!(
            "Select a game folder with a supported executable ({})",
            path.display()
        )
    })?;
    if let Some(existing) = config
        .library
        .iter_mut()
        .find(|copy| same_path(&copy.path, &detected.path))
    {
        let keep = existing.clone();
        detected.added = keep.added;
        detected.last_played = keep.last_played;
        detected.title = if keep.title.trim().is_empty() {
            detected.title
        } else {
            keep.title
        };
        detected.prewarm_state = keep.prewarm_state;
        detected.prewarm_level = keep.prewarm_level;
        detected.prewarm_prepared = keep.prewarm_prepared;
        detected.prewarm_total = keep.prewarm_total;
        detected.prewarm_at = keep.prewarm_at;
        *existing = detected.clone();
    } else {
        config.library.push(detected.clone());
    }
    select_copy(config, &detected.path)
}

pub(crate) fn remove(config: &mut Config, path: &Path) -> Result<()> {
    let before = config.library.len();
    config.library.retain(|copy| !same_path(&copy.path, path));
    if config.library.len() == before {
        anyhow::bail!("That folder is not in the library");
    }
    if same_path(&config.paths.game_dir, path) {
        let next = config
            .library
            .iter()
            .filter(|copy| copy.ready)
            .max_by_key(|copy| copy.last_played)
            .or_else(|| config.library.iter().find(|copy| copy.ready))
            .cloned();
        if let Some(copy) = next {
            select_copy(config, &copy.path)?;
        } else {
            config.paths.game_dir.clear();
            config.paths.bindings.clear();
            sync_active_title_marker(config);
        }
    }
    Ok(())
}

pub(crate) fn rename(config: &mut Config, path: &Path, title: &str) -> Result<()> {
    let text = clean_title(title).context("Enter a game name")?;
    let copy = config
        .library
        .iter_mut()
        .find(|copy| same_path(&copy.path, path))
        .context("That folder is not in the library")?;
    copy.title = text;
    Ok(())
}

pub(crate) fn select(config: &mut Config, path: &Path) -> Result<()> {
    select_copy(config, path)
}

pub(crate) fn refresh(config: &mut Config) -> bool {
    let mut changed = false;
    for copy in &mut config.library {
        let before = copy.clone();
        refresh_copy(copy);
        changed |= *copy != before;
    }
    changed
}

pub(crate) fn add_root(config: &mut Config, path: &Path) -> Result<()> {
    let root = fs::canonicalize(path).with_context(|| format!("Open {}", path.display()))?;
    let root = strip_verbatim(root);
    ensure!(root.is_dir(), "Select a library folder");
    if !config
        .library_roots
        .iter()
        .any(|existing| same_path(existing, &root))
    {
        config.library_roots.push(root);
    }
    Ok(())
}

pub(crate) fn remove_root(config: &mut Config, path: &Path) -> Result<()> {
    let before = config.library_roots.len();
    config.library_roots.retain(|root| !same_path(root, path));
    ensure!(
        config.library_roots.len() != before,
        "That library folder is not in the list"
    );
    Ok(())
}

fn scan_dir(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    if try_detect(dir).is_some() {
        found.push(dir.to_path_buf());
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        if child.is_dir() {
            let name = child
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "$recycle.bin"
                    | "system volume information"
                    | "node_modules"
                    | "cache"
                    | "data"
                    | "logs"
                    | "shader-replace"
            ) {
                continue;
            }
            scan_dir(&child, depth + 1, found);
        }
    }
}

/// Scans every configured library root for game folders and adds new ones.
/// The first game is made active when the library has no active copy.
pub(crate) fn scan_roots(config: &mut Config) -> Result<usize> {
    let roots = config.library_roots.clone();
    let mut found = Vec::new();
    for root in roots {
        scan_dir(&root, 0, &mut found);
    }
    found.sort();
    found.dedup();
    let mut added = 0;
    for folder in found {
        if config
            .library
            .iter()
            .any(|copy| same_path(&copy.path, &folder))
        {
            continue;
        }
        if let Some(copy) = try_detect(&folder) {
            config.library.push(copy);
            added += 1;
        }
    }
    if config.paths.game_dir.as_os_str().is_empty()
        && let Some(copy) = config.library.iter().find(|copy| copy.ready).cloned()
    {
        select_copy(config, &copy.path)?;
    }
    Ok(added)
}

/// Migrates a pre-library single game folder into the library on startup.
pub(crate) fn migrate_legacy(config: &mut Config) -> bool {
    if !config.library.is_empty() || config.paths.game_dir.as_os_str().is_empty() {
        return false;
    }
    let Some(detected) = try_detect(&config.paths.game_dir) else {
        return false;
    };
    config.library.push(detected);
    true
}

/// Stores the result of a finished prewarm run for one copy.
pub(crate) fn record_prewarm(
    config: &mut Config,
    path: &Path,
    level: &str,
    prepared: u64,
    total: u64,
    outcome: &str,
) -> Result<()> {
    let copy = config
        .library
        .iter_mut()
        .find(|copy| same_path(&copy.path, path))
        .context("That folder is not in the library")?;
    copy.prewarm_level = if level == "complete" {
        "complete"
    } else {
        "essential"
    }
    .into();
    copy.prewarm_prepared = prepared;
    copy.prewarm_total = total;
    copy.prewarm_at = now();
    copy.prewarm_state = match outcome {
        "completed" if total == 0 || prepared >= total => "ready",
        "completed" => "partial",
        "cancelled" if prepared > 0 => "partial",
        "failed" if prepared > 0 => "partial",
        "cancelled" | "failed" => "needed",
        _ => "partial",
    }
    .into();
    Ok(())
}

/// Human-readable executable of the active library copy, else the standard
/// reference file inside the configured game folder.
pub(crate) fn active_executable(paths: &Paths) -> PathBuf {
    game_executable(&paths.game_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str, manifest: &str, exe: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("MicrosoftGame.Config"), manifest).unwrap();
        let exe_path = folder.join(exe);
        if let Some(parent) = exe_path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(exe_path, b"MZ").unwrap();
        dir
    }

    #[test]
    fn detects_a_content_manifest_with_other_name_case() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("custom");
        fs::create_dir_all(folder.join("Content")).unwrap();
        fs::create_dir_all(folder.join("Bin")).unwrap();
        fs::write(
            folder.join("Content/microsoftgame.CONFIG"),
            r#"<Game><Identity TitleId="00ab4321"/><ExecutableList><Executable Name="Bin\\Game.exe"/></ExecutableList></Game>"#,
        )
        .unwrap();
        fs::write(folder.join("Bin/Game.exe"), b"MZ").unwrap();
        let copy = try_detect(&folder).unwrap();
        assert_eq!(copy.title_id, "00AB4321");
        assert_eq!(copy.executable, folder.join("Bin/Game.exe"));
    }

    #[test]
    fn detects_title_id_name_and_executable_from_manifest() {
        let dir = fixture(
            "custom",
            r#"<Game><Identity TitleId="00ab4321"/><DefaultDisplayName>Custom Game</DefaultDisplayName><ExecutableList><Executable Name="Bin\Game.exe"/></ExecutableList></Game>"#,
            "Bin/Game.exe",
        );
        let copy = try_detect(&dir.path().join("custom")).unwrap();
        assert_eq!(copy.title_id, "00AB4321");
        assert_eq!(copy.title, "Custom Game");
        assert_eq!(copy.executable.file_name().unwrap(), "Game.exe");
    }

    #[test]
    fn adds_selects_and_removes_two_copies() {
        let a = fixture(
            "a",
            r#"<Game><Identity TitleId="00ab4321"/></Game>"#,
            "First.exe",
        );
        let b = fixture(
            "b",
            r#"<Game><Identity TitleId="00cd5432"/></Game>"#,
            "Second.exe",
        );
        let mut config = Config::default();
        config.paths.data_dir = a.path().join("data");
        add(&mut config, &a.path().join("a")).unwrap();
        add(&mut config, &b.path().join("b")).unwrap();
        assert_eq!(config.library.len(), 2);
        assert!(same_path(&config.paths.game_dir, &b.path().join("b")));
        assert_eq!(config.library[1].title_id, "00CD5432");
        assert_eq!(
            config.library[1].executable.file_name().unwrap(),
            "Second.exe"
        );
        select(&mut config, &a.path().join("a")).unwrap();
        assert_eq!(config.library[0].title_id, "00AB4321");
        assert!(same_path(&config.paths.game_dir, &a.path().join("a")));
        remove(&mut config, &a.path().join("a")).unwrap();
        assert_eq!(config.library.len(), 1);
        assert!(same_path(&config.paths.game_dir, &b.path().join("b")));
    }

    #[test]
    fn prewarm_record_marks_ready_or_partial() {
        let a = fixture(
            "a",
            r#"<Game><Identity TitleId="00ab4321"/></Game>"#,
            "Game.exe",
        );
        let mut config = Config::default();
        config.paths.data_dir = a.path().join("data");
        add(&mut config, &a.path().join("a")).unwrap();
        record_prewarm(
            &mut config,
            &a.path().join("a"),
            "essential",
            10,
            10,
            "completed",
        )
        .unwrap();
        assert_eq!(config.library[0].prewarm_state, "ready");
        record_prewarm(
            &mut config,
            &a.path().join("a"),
            "complete",
            4,
            10,
            "cancelled",
        )
        .unwrap();
        assert_eq!(config.library[0].prewarm_state, "partial");
        assert_eq!(config.library[0].prewarm_level, "complete");
    }

    #[test]
    fn scan_ignores_tools_and_finds_games_below_library_root() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("steam.exe"), b"MZ").unwrap();
        fs::create_dir(root.path().join("Tool")).unwrap();
        fs::write(root.path().join("Tool/helper.exe"), b"MZ").unwrap();
        let game_dir = root.path().join("Game");
        fs::create_dir_all(game_dir.join("Content")).unwrap();
        fs::write(
            game_dir.join("Content/MicrosoftGame.Config"),
            r#"<Game><Identity TitleId="00ab4321"/><ExecutableList><Executable Name="Bin/Game.exe"/></ExecutableList></Game>"#,
        )
        .unwrap();
        fs::create_dir_all(game_dir.join("Bin")).unwrap();
        fs::write(game_dir.join("Bin/Game.exe"), b"MZ").unwrap();
        assert!(try_detect(root.path()).is_none());
        let copy = try_detect(&game_dir).unwrap();
        assert_eq!(copy.title_id, "00AB4321");
        assert!(has_game(&game_dir));
    }

    #[test]
    fn active_copy_without_a_title_id_keeps_its_own_settings_folder() {
        let a = fixture(
            "a",
            r#"<Game><ExecutableList><Executable Name="Game.exe"/></ExecutableList></Game>"#,
            "Game.exe",
        );
        let mut config = Config::default();
        config.paths.data_dir = a.path().join("data");
        add(&mut config, &a.path().join("a")).unwrap();
        assert_eq!(config.library[0].title_id, "");
        assert_eq!(settings_title_id(&config.paths.data_dir), "00000000");
        assert_eq!(
            fs::read_to_string(config.paths.data_dir.join(ACTIVE_TITLE_MARKER))
                .unwrap()
                .trim(),
            "00000000"
        );
    }

    #[test]
    fn scan_finds_games_three_levels_below_a_root() {
        let root = tempfile::tempdir().unwrap();
        let game_dir = root.path().join("Level1/Level2/Game");
        fs::create_dir_all(game_dir.join("Content")).unwrap();
        fs::write(
            game_dir.join("Content/MicrosoftGame.Config"),
            r#"<Game><Identity TitleId="00ab4321"/><ExecutableList><Executable Name="Game.exe"/></ExecutableList></Game>"#,
        )
        .unwrap();
        fs::write(game_dir.join("Game.exe"), b"MZ").unwrap();
        let mut config = Config::default();
        config.paths.data_dir = root.path().join("data");
        add_root(&mut config, root.path()).unwrap();
        assert_eq!(scan_roots(&mut config).unwrap(), 1);
        assert_eq!(config.library.len(), 1);
        assert_eq!(config.library[0].title_id, "00AB4321");
    }

    #[test]
    fn settings_marker_uses_the_manifest_outside_the_library() {
        let a = fixture(
            "outside",
            r#"<Game><Identity TitleId="00ab4321"/><ExecutableList><Executable Name="Game.exe"/></ExecutableList></Game>"#,
            "Game.exe",
        );
        let mut config = Config::default();
        config.paths.data_dir = a.path().join("data");
        config.paths.game_dir = a.path().join("outside");
        assert!(active_copy(&config).is_none());
        sync_active_title_marker(&config);
        assert_eq!(settings_title_id(&config.paths.data_dir), "00AB4321");
    }

    #[test]
    fn settings_marker_separates_a_custom_folder_outside_the_library() {
        let a = fixture(
            "custom",
            r#"<Game><ExecutableList><Executable Name="Game.exe"/></ExecutableList></Game>"#,
            "Game.exe",
        );
        let mut config = Config::default();
        config.paths.data_dir = a.path().join("data");
        config.paths.game_dir = a.path().join("custom");
        sync_active_title_marker(&config);
        assert_eq!(settings_title_id(&config.paths.data_dir), "00000000");
    }

    #[test]
    fn settings_marker_follows_a_non_reference_title() {
        let a = fixture(
            "a",
            r#"<Game><Identity TitleId="00ab4321"/></Game>"#,
            "Game.exe",
        );
        let mut config = Config::default();
        config.paths.data_dir = a.path().join("data");
        add(&mut config, &a.path().join("a")).unwrap();
        assert_eq!(settings_title_id(&config.paths.data_dir), "00AB4321");
    }
}
