//! A small local library of game copies.
//!
//! The library stores the folders a player added, lets them keep several
//! copies of the title (for example a clean copy and a modded copy), and
//! remembers the console profile and last launch for each copy. It is adapted
//! from the library ideas in Kelvaroq (GPL-3.0-or-later): a bounded list, a
//! stable path identity, migration from the old single-folder setting, and a
//! "recent" copy used when the active one is removed. The implementation is
//! written for KOELSCH's JSON configuration.

use std::{
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use quick_xml::{Reader, events::Event};
use serde::{Deserialize, Serialize};

use crate::config::{Config, GAME_EXE};

pub(crate) const LIMIT: usize = 200;
pub(crate) const TITLE_LIMIT: usize = 80;
const MANIFEST_LIMIT: u64 = 512 * 1024;
const ART_LIMIT: u64 = 24 * 1024 * 1024;
const ART_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp"];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GameCopy {
    pub path: PathBuf,
    pub title: String,
    pub console: String,
    pub added: u64,
    pub last_played: u64,
    /// Custom executable on Linux when it is not `<folder>/<GAME_EXE>`.
    pub game_file: PathBuf,
    /// Prewarm state: `never`, `needed`, `partial` or `ready`.
    pub shaders: String,
    /// Pipelines validated by the last prewarm run.
    pub pipelines: u64,
    /// Shader containers prepared by the last prewarm run.
    pub prepared: u64,
    /// Unix time of the last completed prewarm run.
    pub prepared_at: u64,
    /// Preparation mode used by the last prewarm run.
    pub prepare_mode: String,
    /// Complete + Core Textures manifest was built by the last run.
    pub core_textures: bool,
}

impl Default for GameCopy {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            title: String::new(),
            console: String::new(),
            added: 0,
            last_played: 0,
            game_file: PathBuf::new(),
            shaders: "never".into(),
            pipelines: 0,
            prepared: 0,
            prepared_at: 0,
            prepare_mode: String::new(),
            core_textures: false,
        }
    }
}

impl GameCopy {
    fn new(path: PathBuf, title: String, console: String, game_file: PathBuf, now: u64) -> Self {
        Self {
            path,
            title,
            console,
            added: now,
            last_played: 0,
            game_file,
            ..Self::default()
        }
    }
}

/// Artwork named by the game's `MicrosoftGame.Config` metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryArt {
    /// MIME type of the wide splash image, when present.
    pub wide: Option<String>,
    /// MIME type of the square logo, when present.
    pub square: Option<String>,
    /// MIME type of the store logo, when present.
    pub store: Option<String>,
    /// `#RRGGBB` background colour from the manifest.
    pub backdrop: Option<String>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or(0)
}

fn console_value(value: &str) -> &'static str {
    if value == "series-x" {
        "series-x"
    } else {
        "series-s"
    }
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
    let title: String = text.chars().take(TITLE_LIMIT).collect();
    (!title.is_empty()).then_some(title)
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn manifest_path(folder: &Path) -> Option<PathBuf> {
    [
        folder.join("MicrosoftGame.Config"),
        folder.join("Content").join("MicrosoftGame.Config"),
        folder.join("MicrosoftGame.config"),
        folder.join("Content").join("MicrosoftGame.config"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

fn manifest_visuals(folder: &Path) -> Option<(PathBuf, Vec<(String, String)>)> {
    let path = manifest_path(folder)?;
    let file = File::open(&path).ok()?;
    let mut reader = Reader::from_reader(BufReader::new(file.take(MANIFEST_LIMIT)));
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) | Ok(Event::Empty(tag))
                if tag.name().as_ref() == "ShellVisuals" =>
            {
                let attrs = tag
                    .attributes()
                    .flatten()
                    .map(|attr| {
                        (
                            attr.key.as_ref().to_owned(),
                            decode_entities(attr.value.as_ref()),
                        )
                    })
                    .collect();
                return Some((path, attrs));
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
    None
}

fn visual_attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn manifest_title(folder: &Path) -> Option<String> {
    let (_, attrs) = manifest_visuals(folder)?;
    visual_attr(&attrs, "DefaultDisplayName").and_then(clean_title)
}

fn asset_parts(relative: &str) -> Option<Vec<&str>> {
    let relative = relative.trim();
    if relative.is_empty()
        || relative.len() > 260
        || relative.contains(':')
        || relative.starts_with('/')
        || relative.starts_with('\\')
    {
        return None;
    }
    let parts: Vec<&str> = relative
        .split(['/', '\\'])
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    if parts.is_empty() || parts.iter().any(|part| *part == ".." || part.contains('\0')) {
        return None;
    }
    let extension = Path::new(parts.last()?)
        .extension()
        .and_then(|ext| ext.to_str())?
        .to_ascii_lowercase();
    ART_EXTENSIONS.contains(&extension.as_str()).then_some(parts)
}

fn qualifier(suffix: &str) -> Option<u32> {
    let lower = suffix.to_ascii_lowercase();
    let rest = lower.strip_prefix('.').unwrap_or(&lower);
    let rest = rest
        .strip_prefix("scale-")
        .or_else(|| rest.strip_prefix("targetsize-"))?;
    if rest.is_empty() || rest.len() > 4 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

/// Resolve a manifest asset path. When the exact file is absent, use the
/// highest `name.scale-N.ext` or `name.targetsize-N.ext` variant, as the
/// Kelvaroq launcher does for Xbox package metadata.
fn resolve_asset(root: &Path, relative: &str) -> Option<PathBuf> {
    let parts = asset_parts(relative)?;
    let mut full = root.to_path_buf();
    for part in &parts {
        full.push(part);
    }
    if full.is_file() {
        return Some(full);
    }
    let dir = full.parent()?;
    let stem = full.file_stem()?.to_str()?;
    let ext = full.extension()?.to_str()?;
    let prefix = format!("{stem}.");
    let suffix = format!(".{ext}");
    let mut best: Option<(u32, PathBuf)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.len() <= prefix.len() + suffix.len() {
            continue;
        }
        let Some(start) = name.get(..prefix.len()) else { continue };
        let Some(end) = name.get(name.len() - suffix.len()..) else { continue };
        if !start.eq_ignore_ascii_case(&prefix) || !end.eq_ignore_ascii_case(&suffix) {
            continue;
        }
        let Some(middle) = name.get(prefix.len()..name.len() - suffix.len()) else { continue };
        if let Some(score) = qualifier(middle)
            && score > 0
            && best.as_ref().is_none_or(|(top, _)| score > *top)
        {
            best = Some((score, entry.path()));
        }
    }
    best.map(|(_, path)| path)
}

fn image_mime(path: &Path) -> Option<&'static str> {
    let info = fs::metadata(path).ok()?;
    if !info.is_file() || info.len() < 4 || info.len() > ART_LIMIT {
        return None;
    }
    let mut head = [0u8; 26];
    let read = File::open(path).ok()?.read(&mut head).ok()?;
    let head = &head[..read];
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        if head.len() < 24 || &head[12..16] != b"IHDR" {
            return None;
        }
        let width = u32::from_be_bytes(head[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(head[20..24].try_into().ok()?);
        if !(8..=16384).contains(&width) || !(8..=16384).contains(&height) {
            return None;
        }
        return Some("image/png");
    }
    if head.len() >= 4 && head.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if head.len() >= 14 && head.starts_with(b"BM") {
        return Some("image/bmp");
    }
    None
}

/// Logo keys in preference order. Each candidate is resolved on its own so a
/// missing or unreadable primary logo still falls back to the smaller one.
fn art_candidates<'a>(attrs: &'a [(String, String)], kind: &str) -> Vec<&'a str> {
    let keys: &[&str] = match kind {
        "wide" => &["SplashScreenImage"],
        "square" => &["Square480x480Logo", "Square150x150Logo"],
        "store" => &["StoreLogo", "Square44x44Logo"],
        _ => &[],
    };
    keys.iter()
        .filter_map(|key| visual_attr(attrs, key))
        .collect()
}

fn first_art_path(root: &Path, attrs: &[(String, String)], kind: &str) -> Option<PathBuf> {
    art_candidates(attrs, kind)
        .into_iter()
        .filter_map(|relative| resolve_asset(root, relative))
        .find(|path| image_mime(path).is_some())
}

fn art_path(folder: &Path, kind: &str) -> Option<PathBuf> {
    let (manifest, attrs) = manifest_visuals(folder)?;
    let root = manifest.parent()?;
    first_art_path(root, &attrs, kind)
}

/// Read the artwork metadata for a game copy. The frontend loads the bytes
/// with `art_image` so large splash images never pass through JSON.
pub(crate) fn art(folder: &Path) -> LibraryArt {
    let mut art = LibraryArt::default();
    let Some((manifest, attrs)) = manifest_visuals(folder) else {
        return art;
    };
    if let Some(color) = visual_attr(&attrs, "BackgroundColor") {
        let color = color.trim();
        if color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            art.backdrop = Some(color.to_ascii_uppercase());
        }
    }
    let Some(root) = manifest.parent() else {
        return art;
    };
    for (kind, slot) in [
        ("wide", &mut art.wide),
        ("square", &mut art.square),
        ("store", &mut art.store),
    ] {
        if let Some(path) = first_art_path(root, &attrs, kind)
            && let Some(mime) = image_mime(&path)
        {
            *slot = Some(mime.to_owned());
        }
    }
    art
}

/// Read one artwork image from a game copy's manifest metadata.
pub(crate) fn art_image(folder: &Path, kind: &str) -> Result<(Vec<u8>, &'static str)> {
    let path = art_path(folder, kind).context("This copy has no artwork for that image.")?;
    let mime = image_mime(&path).context("The artwork file is not a supported image.")?;
    let bytes = fs::read(&path).with_context(|| format!("Reading {}", path.display()))?;
    Ok((bytes, mime))
}

fn folder_name(folder: &Path) -> Option<String> {
    let mut dir = folder;
    if dir.file_name().and_then(|name| name.to_str()) == Some("Content")
        && let Some(parent) = dir.parent()
    {
        dir = parent;
    }
    let name = dir.file_name()?.to_string_lossy().replace('_', " ");
    clean_title(&name)
}

pub(crate) fn default_title(folder: &Path) -> String {
    manifest_title(folder)
        .or_else(|| folder_name(folder))
        .unwrap_or_else(|| "Game".into())
}

fn game_file_for(path: &Path, config: &Config) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        let file = &config.linux.game_file;
        if file.as_os_str().is_empty() || same_path(file, &path.join(GAME_EXE)) {
            PathBuf::new()
        } else {
            file.clone()
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, config);
        PathBuf::new()
    }
}

/// Drop broken or duplicate entries and repair names and console choices.
fn sanitize(config: &mut Config) -> bool {
    let mut changed = false;
    let mut seen: Vec<String> = Vec::new();
    let mut clean = Vec::new();
    for mut copy in std::mem::take(&mut config.library) {
        if copy.path.as_os_str().is_empty() {
            changed = true;
            continue;
        }
        let key = path_key(&copy.path);
        if seen.contains(&key) {
            changed = true;
            continue;
        }
        seen.push(key);
        let title = clean_title(&copy.title).unwrap_or_else(|| default_title(&copy.path));
        if title != copy.title {
            copy.title = title;
            changed = true;
        }
        let console = console_value(&copy.console);
        if copy.console != console {
            copy.console = console.into();
            changed = true;
        }
        if !copy.game_file.as_os_str().is_empty() && same_path(&copy.game_file, &copy.path.join(GAME_EXE)) {
            copy.game_file.clear();
            changed = true;
        }
        if !matches!(copy.shaders.as_str(), "never" | "needed" | "partial" | "ready") {
            copy.shaders = "never".into();
            changed = true;
        }
        if !matches!(copy.prepare_mode.as_str(), "" | "full" | "balanced" | "fast") {
            copy.prepare_mode.clear();
            copy.core_textures = false;
            changed = true;
        } else if copy.prepare_mode != "full" && copy.core_textures {
            copy.core_textures = false;
            changed = true;
        }
        clean.push(copy);
    }
    config.library = clean;
    changed
}

/// Keep the library in step with the active `paths.gameDir` setting. A
/// pre-library configuration has no entries, so its game folder becomes the
/// first copy. Returns true when the library changed.
pub(crate) fn sync(config: &mut Config) -> bool {
    let mut changed = sanitize(config);
    let game = config.paths.game_dir.clone();
    if game.as_os_str().is_empty() {
        return changed;
    }
    let console = console_value(&config.launch.console).to_owned();
    let game_file = game_file_for(&game, config);
    if let Some(entry) = config.library.iter_mut().find(|copy| same_path(&copy.path, &game)) {
        if entry.console != console {
            entry.console = console;
            changed = true;
        }
        if entry.game_file != game_file {
            entry.game_file = game_file;
            changed = true;
        }
    } else if config.library.len() < LIMIT {
        config.library.push(GameCopy::new(
            game.clone(),
            default_title(&game),
            console,
            game_file,
            now(),
        ));
        changed = true;
    }
    changed
}

fn resolve_copy(raw: &Path) -> Result<(PathBuf, PathBuf)> {
    ensure!(!raw.as_os_str().is_empty(), "Choose the game folder.");
    let (folder, file) = crate::first_run::resolve_game_path(raw.to_owned()).map_err(anyhow::Error::msg)?;
    let folder = fs::canonicalize(&folder)
        .map(strip_verbatim)
        .unwrap_or(folder);
    let file = fs::canonicalize(&file).map(strip_verbatim).unwrap_or(file);
    Ok((folder, file))
}

fn stored_game_file(folder: &Path, file: &Path) -> PathBuf {
    if same_path(file, &folder.join(GAME_EXE)) {
        PathBuf::new()
    } else {
        file.to_owned()
    }
}

fn activate_path(config: &mut Config, path: &Path, file: &Path, console: Option<&str>) {
    config.paths.game_dir = path.to_owned();
    if let Some(console) = console {
        config.launch.console = console_value(console).to_owned();
    }
    #[cfg(target_os = "linux")]
    {
        config.linux.game_file = stored_game_file(path, file);
        config.linux.automatic.remove("gameDir");
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = file;
    }
}

/// Add a folder as a copy and make it active. If the folder is already in the
/// library, select that copy and return `false`.
pub(crate) fn add(config: &mut Config, raw: &Path) -> Result<bool> {
    let (folder, file) = resolve_copy(raw)?;
    if let Some(index) = config.library.iter().position(|copy| same_path(&copy.path, &folder)) {
        let console = config.library[index].console.clone();
        config.library[index].path = folder.clone();
        config.library[index].game_file = stored_game_file(&folder, &file);
        activate_path(config, &folder, &file, Some(&console));
        return Ok(false);
    }
    if config.library.len() >= LIMIT {
        bail!("The library is full. Remove a copy first.");
    }
    let console = console_value(&config.launch.console).to_owned();
    let entry = GameCopy::new(
        folder.clone(),
        default_title(&folder),
        console,
        stored_game_file(&folder, &file),
        now(),
    );
    config.library.push(entry);
    activate_path(config, &folder, &file, None);
    Ok(true)
}

/// Select a copy that is already in the library.
pub(crate) fn select(config: &mut Config, raw: &Path) -> Result<()> {
    let Some(index) = config.library.iter().position(|copy| same_path(&copy.path, raw)) else {
        bail!("That copy is not in the library.");
    };
    let (folder, file) = resolve_copy(&config.library[index].path).with_context(|| {
        "This game folder is no longer available. Check the drive or remove the copy."
    })?;
    let console = config.library[index].console.clone();
    config.library[index].path = folder.clone();
    config.library[index].game_file = stored_game_file(&folder, &file);
    activate_path(config, &folder, &file, Some(&console));
    Ok(())
}

pub(crate) fn rename(config: &mut Config, raw: &Path, title: &str) -> Result<()> {
    let title = clean_title(title).context("Enter a name for this copy.")?;
    let Some(entry) = config.library.iter_mut().find(|copy| same_path(&copy.path, raw)) else {
        bail!("That copy is not in the library.");
    };
    entry.title = title;
    Ok(())
}

/// Remove a copy from the library. Game files, saves and caches stay on disk.
/// If the active copy was removed, select the most recently played remaining
/// copy whose folder is still usable, or clear the game folder when none is.
pub(crate) fn remove(config: &mut Config, raw: &Path) -> Result<()> {
    let Some(index) = config.library.iter().position(|copy| same_path(&copy.path, raw)) else {
        bail!("That copy is not in the library.");
    };
    let was_active = same_path(&config.paths.game_dir, &config.library[index].path);
    config.library.remove(index);
    if !was_active {
        return Ok(());
    }
    let next = config
        .library
        .iter()
        .enumerate()
        .filter(|(_, copy)| resolve_copy(&copy.path).is_ok())
        .max_by_key(|(_, copy)| (copy.last_played, copy.added))
        .map(|(index, _)| index);
    if let Some(index) = next {
        let (folder, file) = resolve_copy(&config.library[index].path)?;
        let console = config.library[index].console.clone();
        config.library[index].path = folder.clone();
        config.library[index].game_file = stored_game_file(&folder, &file);
        activate_path(config, &folder, &file, Some(&console));
    } else {
        config.paths.game_dir.clear();
        #[cfg(target_os = "linux")]
        {
            config.linux.game_file.clear();
            config.linux.automatic.remove("gameDir");
        }
    }
    Ok(())
}

/// Save the result of a prewarm run for one copy.
pub(crate) fn record_prewarm(
    config: &mut Config,
    raw: &Path,
    shaders: &str,
    pipelines: u64,
    prepared: u64,
    prepare_mode: &str,
    core_textures: bool,
) -> Result<()> {
    ensure!(
        matches!(shaders, "never" | "needed" | "partial" | "ready"),
        "Unknown prewarm state."
    );
    ensure!(
        matches!(prepare_mode, "full" | "balanced" | "fast"),
        "Unknown prewarm mode."
    );
    let Some(entry) = config.library.iter_mut().find(|copy| same_path(&copy.path, raw)) else {
        bail!("That copy is not in the library.");
    };
    entry.shaders = shaders.into();
    entry.pipelines = pipelines;
    entry.prepared = prepared;
    entry.prepare_mode = prepare_mode.into();
    entry.core_textures = core_textures && prepare_mode == "full";
    entry.prepared_at = now();
    Ok(())
}

/// Mark the active copy as played now. Called after the game starts.
pub(crate) fn touch_played(config: &mut Config, path: &Path) {
    let time = now();
    if let Some(entry) = config.library.iter_mut().find(|copy| same_path(&copy.path, path)) {
        entry.last_played = time;
    } else {
        sync(config);
        if let Some(entry) = config.library.iter_mut().find(|copy| same_path(&copy.path, path)) {
            entry.last_played = time;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn game(root: &Path, name: &str, manifest: Option<&str>) -> PathBuf {
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        if let Some(manifest) = manifest {
            fs::write(folder.join("MicrosoftGame.Config"), manifest).unwrap();
        }
        fs::canonicalize(&folder).map(strip_verbatim).unwrap()
    }

    #[test]
    fn manifest_titles_are_read_and_sanitised() {
        let root = tempfile::tempdir().unwrap();
        let folder = game(
            root.path(),
            "folder_name",
            Some(r#"<Game><ShellVisuals DefaultDisplayName="  Sample   Title &amp; Beta  " /></Game>"#),
        );
        assert_eq!(default_title(&folder), "Sample Title & Beta");
        let plain = game(root.path(), "my_copy", None);
        assert_eq!(default_title(&plain), "my copy");
        let content = game(root.path(), "GameRoot", None);
        let fallback = content.join("Content");
        fs::create_dir_all(&fallback).unwrap();
        assert_eq!(default_title(&fallback), "GameRoot");
    }

    #[test]
    fn legacy_game_folder_becomes_the_first_copy() {
        let root = tempfile::tempdir().unwrap();
        let folder = game(root.path(), "One", None);
        let mut config = Config::default();
        config.paths.game_dir = folder.clone();
        config.launch.console = "series-x".into();
        assert!(sync(&mut config));
        assert_eq!(config.library.len(), 1);
        assert_eq!(config.library[0].path, folder);
        assert_eq!(config.library[0].title, "One");
        assert_eq!(config.library[0].console, "series-x");
        // A second sync is a no-op.
        assert!(!sync(&mut config));
        // Later console changes belong to the active copy.
        config.launch.console = "series-s".into();
        assert!(sync(&mut config));
        assert_eq!(config.library[0].console, "series-s");
    }

    #[test]
    fn add_select_rename_and_remove_keep_one_active_copy() {
        let root = tempfile::tempdir().unwrap();
        let one = game(root.path(), "One", None);
        let two = game(root.path(), "Two", None);
        let mut config = Config::default();
        config.launch.console = "series-x".into();

        assert!(add(&mut config, &one).unwrap());
        assert!(add(&mut config, &two).unwrap());
        assert_eq!(config.library.len(), 2);
        assert_eq!(config.paths.game_dir, two);
        assert!(config.library.iter().any(|copy| copy.title == "Two"));

        // Adding the same folder again selects it instead of duplicating it.
        assert!(!add(&mut config, &one).unwrap());
        assert_eq!(config.library.len(), 2);
        assert_eq!(config.paths.game_dir, one);

        config.launch.console = "series-s".into();
        sync(&mut config);
        select(&mut config, &two).unwrap();
        assert_eq!(config.paths.game_dir, two);
        assert_eq!(config.launch.console, "series-x");

        rename(&mut config, &two, "  Modded copy  ").unwrap();
        assert_eq!(config.library.iter().find(|c| c.path == two).unwrap().title, "Modded copy");
        assert!(rename(&mut config, &two, "   ").is_err());

        // Remove the inactive copy: active selection stays.
        remove(&mut config, &one).unwrap();
        assert_eq!(config.library.len(), 1);
        assert_eq!(config.paths.game_dir, two);

        // Remove the last copy: the folder is cleared and files stay.
        remove(&mut config, &two).unwrap();
        assert!(config.library.is_empty());
        assert!(config.paths.game_dir.as_os_str().is_empty());
        assert!(two.join(GAME_EXE).is_file());
    }

    #[test]
    fn removing_the_active_copy_selects_the_most_recently_played_one() {
        let root = tempfile::tempdir().unwrap();
        let one = game(root.path(), "One", None);
        let two = game(root.path(), "Two", None);
        let mut config = Config::default();
        add(&mut config, &one).unwrap();
        add(&mut config, &two).unwrap();
        config.library.iter_mut().find(|c| c.path == one).unwrap().last_played = 50;
        config.library.iter_mut().find(|c| c.path == two).unwrap().last_played = 20;
        remove(&mut config, &two).unwrap();
        assert_eq!(config.paths.game_dir, one);
    }

    #[test]
    fn removing_the_active_copy_skips_a_missing_fallback() {
        let root = tempfile::tempdir().unwrap();
        let one = game(root.path(), "One", None);
        let two = game(root.path(), "Two", None);
        let three = game(root.path(), "Three", None);
        let mut config = Config::default();
        add(&mut config, &one).unwrap();
        add(&mut config, &two).unwrap();
        add(&mut config, &three).unwrap();
        config.library.iter_mut().find(|c| c.path == one).unwrap().last_played = 100;
        config.library.iter_mut().find(|c| c.path == two).unwrap().last_played = 20;
        config.library.iter_mut().find(|c| c.path == three).unwrap().last_played = 10;
        fs::remove_dir_all(&one).unwrap();
        remove(&mut config, &three).unwrap();
        assert_eq!(config.paths.game_dir, two);
        assert_eq!(config.launch.console, "series-s");
        // With no usable copy left, the game folder is cleared.
        fs::remove_dir_all(&two).unwrap();
        remove(&mut config, &two).unwrap();
        assert!(config.paths.game_dir.as_os_str().is_empty());
    }

    #[test]
    fn broken_entries_are_dropped_and_duplicates_merge() {
        let root = tempfile::tempdir().unwrap();
        let one = game(root.path(), "One", None);
        let mut config = Config::default();
        config.library = vec![
            GameCopy { path: one.clone(), title: String::new(), console: "bad".into(), ..Default::default() },
            GameCopy { path: one.clone(), title: "Duplicate".into(), ..Default::default() },
            GameCopy { title: "No folder".into(), ..Default::default() },
        ];
        assert!(sync(&mut config));
        assert_eq!(config.library.len(), 1);
        assert_eq!(config.library[0].title, "One");
        assert_eq!(config.library[0].console, "series-s");
    }

    #[test]
    fn selecting_a_missing_folder_explains_the_problem() {
        let root = tempfile::tempdir().unwrap();
        let folder = game(root.path(), "One", None);
        let mut config = Config::default();
        add(&mut config, &folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let error = format!("{:#}", select(&mut config, &folder).unwrap_err());
        assert!(error.contains("no longer available"));
    }

    #[test]
    fn manifest_art_reads_images_and_scale_variants() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("ArtGame");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        // Minimal PNG header with a valid 64x64 IHDR size.
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&[0, 0, 0, 13]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        fs::write(folder.join("splash.png"), &png).unwrap();
        fs::write(folder.join("square.scale-200.png"), &png).unwrap();
        fs::write(folder.join("square.scale-100.png"), &png).unwrap();
        fs::write(folder.join("store.jpg"), [0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0]).unwrap();
        fs::write(
            folder.join("MicrosoftGame.Config"),
            r##"<Game><ShellVisuals DefaultDisplayName="Art Game" SplashScreenImage="splash.png" Square480x480Logo="square.png" StoreLogo="store.jpg" BackgroundColor="#1a2b3c" /></Game>"##,
        )
        .unwrap();
        let art = art(&folder);
        assert_eq!(art.wide.as_deref(), Some("image/png"));
        assert_eq!(art.square.as_deref(), Some("image/png"));
        assert_eq!(art.store.as_deref(), Some("image/jpeg"));
        assert_eq!(art.backdrop.as_deref(), Some("#1A2B3C"));
        let (bytes, mime) = art_image(&folder, "wide").unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, png);
        // The highest scale variant wins.
        let square = art_path(&folder, "square").unwrap();
        assert_eq!(square.file_name().unwrap(), "square.scale-200.png");
        assert!(art_image(&folder, "other").is_err());
    }

    #[test]
    fn manifest_art_falls_back_on_missing_or_bad_primary_logo() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Fallback");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&[0, 0, 0, 13]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        fs::write(folder.join("small.png"), &png).unwrap();
        // A bare PNG signature has no IHDR and must be rejected.
        fs::write(folder.join("bad.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(
            folder.join("MicrosoftGame.Config"),
            r#"<Game><ShellVisuals Square480x480Logo="missing.png" Square150x150Logo="small.png" StoreLogo="bad.png" Square44x44Logo="small.png" /></Game>"#,
        )
        .unwrap();
        assert!(image_mime(&folder.join("bad.png")).is_none());
        let art = art(&folder);
        assert_eq!(art.square.as_deref(), Some("image/png"));
        assert_eq!(art.store.as_deref(), Some("image/png"));
        assert_eq!(art_path(&folder, "square").unwrap().file_name().unwrap(), "small.png");
        assert_eq!(art_path(&folder, "store").unwrap().file_name().unwrap(), "small.png");
    }

    #[test]
    fn manifest_art_rejects_unsafe_paths_and_bad_images() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("BadArt");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        fs::write(folder.join("not-image.png"), b"not a png").unwrap();
        fs::write(
            folder.join("MicrosoftGame.Config"),
            r#"<Game><ShellVisuals SplashScreenImage="../outside.png" Square480x480Logo="not-image.png" StoreLogo="C:\\secret.png" /></Game>"#,
        )
        .unwrap();
        let art = art(&folder);
        assert!(art.wide.is_none() && art.square.is_none() && art.store.is_none());
        assert!(art_image(&folder, "wide").is_err());
        assert!(asset_parts("../outside.png").is_none());
        assert!(asset_parts("C:\\secret.png").is_none());
        assert!(asset_parts("folder/../x.png").is_none());
        assert!(asset_parts("x.txt").is_none());
    }

    #[test]
    fn prewarm_results_are_saved_and_sanitised() {
        let root = tempfile::tempdir().unwrap();
        let folder = game(root.path(), "One", None);
        let mut config = Config::default();
        add(&mut config, &folder).unwrap();
        record_prewarm(&mut config, &folder, "ready", 1200, 80, "full", true).unwrap();
        let entry = &config.library[0];
        assert_eq!(entry.shaders, "ready");
        assert_eq!(entry.pipelines, 1200);
        assert_eq!(entry.prepared, 80);
        assert_eq!(entry.prepare_mode, "full");
        assert!(entry.core_textures);
        assert!(entry.prepared_at > 0);
        assert!(record_prewarm(&mut config, &folder, "bad", 0, 0, "full", false).is_err());
        assert!(record_prewarm(&mut config, &folder, "ready", 0, 0, "bad", false).is_err());
        record_prewarm(&mut config, &folder, "ready", 10, 5, "balanced", true).unwrap();
        assert!(!config.library[0].core_textures);
        config.library[0].shaders = "broken".into();
        config.library[0].prepare_mode = "broken".into();
        config.library[0].core_textures = true;
        assert!(sync(&mut config));
        assert_eq!(config.library[0].shaders, "never");
        assert_eq!(config.library[0].prepare_mode, "");
        assert!(!config.library[0].core_textures);
    }

    #[test]
    fn touch_played_updates_only_the_active_copy() {
        let root = tempfile::tempdir().unwrap();
        let one = game(root.path(), "One", None);
        let two = game(root.path(), "Two", None);
        let mut config = Config::default();
        add(&mut config, &one).unwrap();
        add(&mut config, &two).unwrap();
        config.library.iter_mut().find(|c| c.path == one).unwrap().last_played = 10;
        touch_played(&mut config, &two);
        assert!(config.library.iter().find(|c| c.path == two).unwrap().last_played > 0);
        assert_eq!(config.library.iter().find(|c| c.path == one).unwrap().last_played, 10);
    }
}
