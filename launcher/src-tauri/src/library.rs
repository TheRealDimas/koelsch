//! A small local library of game copies.
//!
//! The library stores the folders a player added, lets them keep several
//! copies of the title (for example a clean copy and a modded copy), and
//! remembers the console profile and last launch for each copy. It keeps an
//! unlimited list, a stable path identity, migration from the old single-folder
//! setting, optional library roots scanned for valid game folders, and a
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
use sha2::{Digest, Sha256};

use crate::config::{Config, GAME_EXE};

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
    /// Auto-detected executable relative to the game folder.
    pub executable: PathBuf,
    /// Title ID declared by `MicrosoftGame.Config`, when available.
    pub title_id: String,
    /// True when the folder and its executable are available.
    pub ready: bool,
    /// Library root that discovered this copy, empty for manually added folders.
    pub scan_root: PathBuf,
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
            executable: PathBuf::new(),
            title_id: String::new(),
            ready: false,
            scan_root: PathBuf::new(),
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
    /// MIME type of the best vertical cover image, when present.
    pub cover: Option<String>,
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

/// Read the manifest's visual metadata. In addition to `ShellVisuals`, collect
/// `Poster`/`BoxArt` metadata attributes or tags wherever they appear so custom
/// box-art tags work even without a `ShellVisuals` element.
fn manifest_visuals(folder: &Path) -> Option<(PathBuf, Vec<(String, String)>)> {
    let path = manifest_path(folder)?;
    let file = File::open(&path).ok()?;
    let mut reader = Reader::from_reader(BufReader::new(file.take(MANIFEST_LIMIT)));
    let mut buffer = Vec::new();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut shell_visuals = false;
    let mut text_tag: Option<String> = None;
    let mut tag_text = String::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) | Ok(Event::Empty(tag)) => {
                let tag_name = tag.name().as_ref().to_ascii_lowercase();
                let is_visual = tag_name == "shellvisuals";
                if is_visual {
                    shell_visuals = true;
                }
                for attr in tag.attributes().flatten() {
                    let key = attr.key.as_ref().to_owned();
                    let lower = key.to_ascii_lowercase();
                    let art_attr = matches!(
                        lower.as_str(),
                        "poster" | "boxart" | "coverart" | "posterimage" | "boxartimage"
                    );
                    if (is_visual || art_attr)
                        && !attrs.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(&key))
                    {
                        let value = decode_entities(attr.value.as_ref());
                        attrs.push((key, value));
                    }
                }
                if !is_visual && matches!(tag_name.as_str(), "poster" | "boxart" | "coverart") {
                    text_tag = Some(tag_name);
                    tag_text.clear();
                }
            }
            Ok(Event::Text(event)) if text_tag.is_some() => {
                tag_text.push_str(&decode_entities(event.as_ref()));
            }
            Ok(Event::CData(event)) if text_tag.is_some() => {
                tag_text.push_str(event.as_ref());
            }
            Ok(Event::End(tag)) if text_tag.is_some() => {
                let tag_name = tag.name().as_ref().to_ascii_lowercase();
                if text_tag.as_deref() == Some(tag_name.as_str()) {
                    let value = tag_text.trim().to_owned();
                    if !value.is_empty() {
                        let key = match tag_name.as_str() {
                            "poster" => "Poster",
                            "boxart" => "BoxArt",
                            _ => "CoverArt",
                        };
                        if !attrs.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(key)) {
                            attrs.push((key.to_owned(), value));
                        }
                    }
                    text_tag = None;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
    (shell_visuals || !attrs.is_empty()).then_some((path, attrs))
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
        "cover" => &[
            "Poster",
            "BoxArt",
            "PosterImage",
            "BoxArtImage",
            "CoverArt",
        ],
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

/// Roots searched for shelf cover artwork: the game folder, its `Content`
/// subfolder, and the manifest folder (usually `Content`).
fn art_roots(folder: &Path, manifest: Option<&(PathBuf, Vec<(String, String)>)>) -> Vec<PathBuf> {
    let mut roots = vec![folder.to_path_buf(), folder.join("Content")];
    if folder
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("Content"))
        && let Some(parent) = folder.parent()
    {
        roots.push(parent.to_path_buf());
    }
    if let Some((manifest, _)) = manifest
        && let Some(parent) = manifest.parent()
        && !roots.iter().any(|root| same_path(root, parent))
    {
        roots.push(parent.to_path_buf());
    }
    roots
}

/// Custom cover files in the game folder, with `name.scale-N` and
/// `name.targetsize-N` variants resolved by `resolve_asset`. Candidate names
/// are checked before roots so `Content/cover.png` beats a root `boxart.png`.
fn cover_file_path(roots: &[PathBuf]) -> Option<PathBuf> {
    const BASES: &[&[&str]] = &[&["cover", "Cover"], &["boxart", "BoxArt"]];
    for bases in BASES {
        for extension in ART_EXTENSIONS {
            for base in *bases {
                let name = format!("{base}.{extension}");
                for root in roots {
                    if let Some(path) = resolve_asset(root, &name)
                        && image_mime(&path).is_some()
                    {
                        return Some(path);
                    }
                }
            }
        }
    }
    None
}

fn cover_art_path(
    folder: &Path,
    manifest: Option<&(PathBuf, Vec<(String, String)>)>,
) -> Option<PathBuf> {
    let roots = art_roots(folder, manifest);
    if let Some(path) = cover_file_path(&roots) {
        return Some(path);
    }
    let attrs = manifest?.1.as_slice();
    // Poster / BoxArt metadata tags, then Square480x480Logo, then SplashScreenImage.
    for kind in ["cover", "square", "wide"] {
        for relative in art_candidates(attrs, kind) {
            for root in &roots {
                if let Some(path) = resolve_asset(root, relative)
                    && image_mime(&path).is_some()
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn art_path(folder: &Path, kind: &str) -> Option<PathBuf> {
    let manifest = manifest_visuals(folder);
    if kind == "cover" {
        return cover_art_path(folder, manifest.as_ref());
    }
    let (manifest, attrs) = manifest?;
    let root = manifest.parent()?;
    first_art_path(root, &attrs, kind)
}

/// Read the artwork metadata for a game copy. The frontend loads the bytes
/// with `art_image` so large splash images never pass through JSON.
pub(crate) fn art(folder: &Path) -> LibraryArt {
    let mut art = LibraryArt::default();
    let manifest = manifest_visuals(folder);
    let attrs = manifest.as_ref().map(|(_, attrs)| attrs.as_slice()).unwrap_or(&[]);
    if let Some(color) = visual_attr(attrs, "BackgroundColor") {
        let color = color.trim();
        if color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            art.backdrop = Some(color.to_ascii_uppercase());
        }
    }
    if let Some(path) = cover_art_path(folder, manifest.as_ref())
        && let Some(mime) = image_mime(&path)
    {
        art.cover = Some(mime.to_owned());
    }
    if let Some((manifest, attrs)) = manifest.as_ref()
        && let Some(root) = manifest.parent()
    {
        for (kind, slot) in [
            ("wide", &mut art.wide),
            ("square", &mut art.square),
            ("store", &mut art.store),
        ] {
            if let Some(path) = first_art_path(root, attrs, kind)
                && let Some(mime) = image_mime(&path)
            {
                *slot = Some(mime.to_owned());
            }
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

/// Validate that `path` belongs to a library copy or the active game folder.
pub(crate) fn open_target(config: &Config, path: &Path) -> Result<PathBuf> {
    ensure!(!path.as_os_str().is_empty(), "Choose a game copy folder.");
    let known = same_path(&config.paths.game_dir, path)
        || config.library.iter().any(|copy| same_path(&copy.path, path));
    ensure!(known, "This folder is not a game copy in your library.");
    ensure!(path.is_dir(), "This game folder is no longer available.");
    Ok(path.to_path_buf())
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


/// A valid Xbox Series game folder and its detected executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedGame {
    pub folder: PathBuf,
    pub executable: PathBuf,
    pub relative_executable: PathBuf,
    pub title: String,
    pub title_id: String,
    pub store_id: String,
}

fn is_launcher_exe(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "koelsch.exe"
        || lower.starts_with("koelsch-")
        || lower == "vodka.exe"
        || lower == "vodka-launcher.exe"
        || lower == "larp.exe"
        || lower == "larp-launcher.exe"
}

fn clean_title_id(value: &str) -> Option<String> {
    let text = value.trim().trim_matches('"');
    if text.is_empty()
        || text.len() > 64
        || text.to_ascii_lowercase().starts_with("ms-resource:")
        || text.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some(text.to_owned())
}

#[derive(Default, Clone)]
struct ManifestInfo {
    title_id: Option<String>,
    store_id: Option<String>,
    executables: Vec<String>,
    display_name: Option<String>,
    allowed_products: Vec<String>,
    related_products: Vec<String>,
    is_dlc: bool,
}

fn normalize_product(raw: &str) -> Option<String> {
    let id = raw.trim().trim_matches('"').trim().to_ascii_uppercase();
    (1..=64).contains(&id.len())
        .then_some(id)
        .filter(|id| {
            id.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

fn push_product(list: &mut Vec<String>, raw: &str) {
    for token in raw.split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace()) {
        if let Some(id) = normalize_product(token)
            && !list.iter().any(|existing| existing.eq_ignore_ascii_case(&id))
        {
            list.push(id);
        }
    }
}

fn push_executable(executables: &mut Vec<String>, value: &str) {
    let value = value.trim().trim_matches('"').trim();
    if !value.is_empty()
        && value.len() <= 260
        && !executables
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(value))
    {
        executables.push(value.to_owned());
    }
}

fn manifest_tag(
    info: &mut ManifestInfo,
    tag: &quick_xml::events::BytesStart,
    empty: bool,
    capture: &mut Option<String>,
    text: &mut String,
) {
    let tag_name = tag.name().as_ref().to_ascii_lowercase();
    if tag_name == "targetdevicefamilyfordlc" {
        info.is_dlc = true;
    }
    for attr in tag.attributes().flatten() {
        let key = attr.key.as_ref().to_ascii_lowercase();
        let local_key = key.rsplit(':').next().unwrap_or(key.as_str());
        let value = decode_entities(attr.value.as_ref());
        if matches!(local_key, "titleid" | "title_id" | "title-id") {
            if info.title_id.is_none() {
                info.title_id = clean_title_id(&value);
            }
        } else if matches!(local_key, "storeid" | "store_id" | "store-id") {
            if info.store_id.is_none() {
                info.store_id = clean_title_id(&value);
            }
        } else if matches!(tag_name.as_str(), "allowedproduct" | "allowedproducts")
            && matches!(local_key, "id" | "storeid" | "store_id" | "value" | "allowedproduct")
        {
            push_product(&mut info.allowed_products, &value);
        } else if matches!(tag_name.as_str(), "relatedproduct" | "relatedproducts")
            && matches!(local_key, "id" | "storeid" | "store_id" | "value" | "relatedproduct")
        {
            push_product(&mut info.related_products, &value);
        } else if local_key == "executable"
            || local_key == "executablepath"
            || local_key == "executable_path"
            || (local_key == "name" && tag_name == "executable")
            || (local_key == "path" && tag_name == "executable")
        {
            push_executable(&mut info.executables, &value);
        } else if local_key == "defaultdisplayname" && info.display_name.is_none() {
            info.display_name = clean_title(&value);
        }
    }
    if !empty
        && matches!(
            tag_name.as_str(),
            "titleid" | "title_id" | "title-id"
                | "storeid" | "store_id" | "store-id"
                | "executable"
                | "defaultdisplayname"
                | "allowedproduct" | "allowedproducts"
                | "relatedproduct" | "relatedproducts"
        )
    {
        *capture = Some(tag_name);
        text.clear();
    }
}

/// Read the game TitleId, StoreId and named executables from
/// `MicrosoftGame.Config`.
fn manifest_info(folder: &Path) -> ManifestInfo {
    let mut info = ManifestInfo::default();
    let Some(path) = manifest_path(folder) else {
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
            Ok(Event::Start(tag)) => manifest_tag(&mut info, &tag, false, &mut capture, &mut text),
            Ok(Event::Empty(tag)) => manifest_tag(&mut info, &tag, true, &mut capture, &mut text),
            Ok(Event::Text(event)) if capture.is_some() => {
                text.push_str(&decode_entities(event.as_ref()));
            }
            Ok(Event::CData(event)) if capture.is_some() => {
                text.push_str(&decode_entities(event.as_ref()));
            }
            Ok(Event::End(tag)) if capture.is_some() => {
                let tag_name = tag.name().as_ref().to_ascii_lowercase();
                if capture.as_deref() == Some(tag_name.as_str()) {
                    if matches!(tag_name.as_str(), "titleid" | "title_id" | "title-id") {
                        if info.title_id.is_none() {
                            info.title_id = clean_title_id(&text);
                        }
                    } else if matches!(tag_name.as_str(), "storeid" | "store_id" | "store-id") {
                        if info.store_id.is_none() {
                            info.store_id = clean_title_id(&text);
                        }
                    } else if tag_name == "executable" {
                        push_executable(&mut info.executables, &text);
                    } else if tag_name == "defaultdisplayname" {
                        if info.display_name.is_none() {
                            info.display_name = clean_title(&text);
                        }
                    } else if matches!(tag_name.as_str(), "allowedproduct" | "allowedproducts") {
                        push_product(&mut info.allowed_products, &text);
                    } else if matches!(tag_name.as_str(), "relatedproduct" | "relatedproducts") {
                        push_product(&mut info.related_products, &text);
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

/// Manifest TitleId for the launcher's launch-environment and scope paths.
pub(crate) fn manifest_title_id(folder: &Path) -> Option<String> {
    manifest_info(folder).title_id
}

/// One add-on discovered by the launcher's per-title scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DetectedAddon {
    pub id: String,
    pub name: String,
    pub content_dir: PathBuf,
    pub manifest_path: Option<PathBuf>,
    pub title_id: Option<String>,
    pub has_manifest: bool,
}

fn plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
}

fn plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
}

fn dlc_folder_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "dlc" | "dlcs" | "addon" | "addons" | "add-on" | "add-ons"
            | "downloadablecontent" | "downloadable-content" | "expansions"
            | "expansion" | "episodes" | "packs" | "packages" | "bonus" | "bonuscontent"
    )
}

fn skipped_addon_folder(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        ".git" | "node_modules" | "$recycle.bin" | "system volume information"
            | "shader-replace" | "shaders" | "cache" | "saved" | "logs" | "runtimes"
    )
}

fn dir_has_files(dir: &Path, depth: usize) -> bool {
    if depth > 2 {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if plain_file(&path) {
            return true;
        }
        if depth < 2 && plain_dir(&path) && dir_has_files(&path, depth + 1) {
            return true;
        }
    }
    false
}

fn fallback_addon_id(dir: &Path) -> String {
    let raw = dir.file_name().and_then(|name| name.to_str()).unwrap_or("addon");
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch.to_ascii_uppercase()
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('-').to_string();
    if !cleaned.is_empty() && cleaned.len() <= 64 {
        return cleaned;
    }
    let digest = Sha256::digest(dir.to_string_lossy().as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("ADDON-{}", &hex[..12].to_ascii_uppercase())
}

fn collect_manifest_dirs(dir: &Path, depth: usize, budget: &mut usize, out: &mut Vec<(PathBuf, bool)>) {
    if depth > 2 || *budget == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        if *budget == 0 {
            break;
        }
        if !plain_dir(&child) {
            continue;
        }
        let name = child.file_name().and_then(|name| name.to_str()).unwrap_or("");
        if skipped_addon_folder(name) {
            continue;
        }
        *budget -= 1;
        if manifest_path(&child).is_some() {
            out.push((child, false));
        } else if dlc_folder_name(name) {
            let mut subs: Vec<PathBuf> = fs::read_dir(&child)
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|path| plain_dir(path))
                        .collect()
                })
                .unwrap_or_default();
            subs.sort();
            for sub in subs {
                if *budget == 0 {
                    break;
                }
                *budget -= 1;
                if manifest_path(&sub).is_some() || dir_has_files(&sub, 0) {
                    out.push((sub, true));
                }
            }
        } else {
            collect_manifest_dirs(&child, depth + 1, budget, out);
        }
    }
}

fn package_folder_name(dir: &Path) -> String {
    let name = dir.file_name().and_then(|name| name.to_str()).unwrap_or("");
    if name.eq_ignore_ascii_case("content") {
        if let Some(parent) = dir.parent().and_then(|parent| parent.file_name()).and_then(|name| name.to_str()) {
            return parent.to_owned();
        }
    }
    if name.is_empty() { "Add-On".to_owned() } else { name.to_owned() }
}

fn addon_from_dir(
    dir: &Path,
    game_dir: &Path,
    base: &ManifestInfo,
    base_manifest: Option<&Path>,
    explicit: bool,
    base_related: &[String],
) -> Option<DetectedAddon> {
    let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let game = fs::canonicalize(game_dir).unwrap_or_else(|_| game_dir.to_path_buf());
    if dir == game || !plain_dir(&dir) {
        return None;
    }
    let manifest_file = manifest_path(&dir);
    if let (Some(found), Some(base_path)) = (manifest_file.as_deref(), base_manifest) {
        if same_path(found, base_path) {
            return None;
        }
    }
    let info = manifest_info(&dir);
    if manifest_file.is_some() {
        let store = info.store_id.as_deref().and_then(normalize_product);
        let base_store = base.store_id.as_deref().and_then(normalize_product);
        if store.is_some() && store == base_store {
            return None;
        }
        let related = store.as_ref().is_some_and(|store| {
            base_related.iter().any(|id| id.eq_ignore_ascii_case(store))
        }) || base_store.as_ref().is_some_and(|store| {
            info.allowed_products
                .iter()
                .chain(info.related_products.iter())
                .chain(base_related.iter())
                .any(|id| id.eq_ignore_ascii_case(store))
        });
        if !explicit && !related && !info.is_dlc {
            return None;
        }
        let id = store.unwrap_or_else(|| fallback_addon_id(&dir));
        let name = info
            .display_name
            .clone()
            .or_else(|| {
                dir.file_name()
                    .and_then(|name| name.to_str())
                    .and_then(clean_title)
            })
            .unwrap_or_else(|| id.clone());
        return Some(DetectedAddon {
            id: id.clone(),
            name,
            content_dir: dir,
            manifest_path: manifest_file,
            title_id: info.title_id,
            has_manifest: true,
        });
    }
    if !explicit {
        return None;
    }
    let raw_name = package_folder_name(&dir);
    let id = normalize_product(&raw_name).unwrap_or_else(|| fallback_addon_id(&dir));
    Some(DetectedAddon {
        id,
        name: raw_name.to_owned(),
        content_dir: dir,
        manifest_path: None,
        title_id: None,
        has_manifest: false,
    })
}

/// Bounded scan of a game copy's DLC/content subfolders, manifests listing
/// AllowedProducts / RelatedProducts, and optional user DLC folders.
pub(crate) fn discover_addons(game_dir: &Path, extra_roots: &[PathBuf]) -> Vec<DetectedAddon> {
    let base = manifest_info(game_dir);
    let base_manifest = manifest_path(game_dir);
    let mut base_related: Vec<String> = base
        .store_id
        .iter()
        .chain(base.allowed_products.iter())
        .chain(base.related_products.iter())
        .filter_map(|id| normalize_product(id))
        .collect();
    base_related.sort();
    base_related.dedup();
    let mut candidates: Vec<(PathBuf, bool)> = Vec::new();
    let mut budget = 384usize;
    if plain_dir(game_dir) {
        let mut children: Vec<PathBuf> = fs::read_dir(game_dir)
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default();
        children.sort();
        for child in children {
            if !plain_dir(&child) {
                continue;
            }
            let name = child.file_name().and_then(|name| name.to_str()).unwrap_or("");
            if skipped_addon_folder(name) {
                continue;
            }
            if dlc_folder_name(name) {
                if manifest_path(&child).is_some() {
                    candidates.push((child.clone(), true));
                }
                let mut subs: Vec<PathBuf> = fs::read_dir(&child)
                    .map(|entries| {
                        entries
                            .flatten()
                            .map(|entry| entry.path())
                            .filter(|path| plain_dir(path))
                            .collect()
                    })
                    .unwrap_or_default();
                subs.sort();
                for sub in subs {
                    budget = budget.saturating_sub(1);
                    if budget == 0 {
                        break;
                    }
                    if manifest_path(&sub).is_some() {
                        candidates.push((sub, true));
                    } else if dir_has_files(&sub, 0) {
                        candidates.push((sub.clone(), true));
                        collect_manifest_dirs(&sub, 1, &mut budget, &mut candidates);
                    } else {
                        collect_manifest_dirs(&sub, 1, &mut budget, &mut candidates);
                    }
                }
                continue;
            }
            let store_like = normalize_product(name).is_some_and(|id| {
                name.len() >= 8
                    && (base_related.iter().any(|related| related.eq_ignore_ascii_case(&id))
                        || name.bytes().all(|byte| byte.is_ascii_alphanumeric()))
            });
            if manifest_path(&child).is_some() {
                candidates.push((child.clone(), store_like));
                if !store_like {
                    collect_manifest_dirs(&child, 1, &mut budget, &mut candidates);
                }
            } else if store_like && dir_has_files(&child, 0) {
                candidates.push((child, true));
            } else {
                collect_manifest_dirs(&child, 1, &mut budget, &mut candidates);
            }
        }
    }
    for root in extra_roots {
        if !plain_dir(root) {
            continue;
        }
        let root = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
        if manifest_path(&root).is_some() {
            candidates.push((root, true));
            continue;
        }
        let mut has_direct_file = false;
        let mut children: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if plain_file(&path) {
                    has_direct_file = true;
                } else if plain_dir(&path) {
                    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
                    if !skipped_addon_folder(name) {
                        children.push(path);
                    }
                }
            }
        }
        children.sort();
        if has_direct_file {
            candidates.push((root.clone(), true));
        }
        if children.len() == 1
            && children[0]
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("content"))
            && (manifest_path(&children[0]).is_some() || dir_has_files(&children[0], 0))
        {
            candidates.push((root.clone(), true));
            continue;
        }
        for child in children {
            budget = budget.saturating_sub(1);
            if budget == 0 {
                break;
            }
            if manifest_path(&child).is_some() {
                candidates.push((child, true));
            } else if dir_has_files(&child, 0) {
                candidates.push((child.clone(), true));
                collect_manifest_dirs(&child, 1, &mut budget, &mut candidates);
            } else {
                collect_manifest_dirs(&child, 1, &mut budget, &mut candidates);
            }
        }
    }
    candidates.sort();
    let mut addons: Vec<DetectedAddon> = Vec::new();
    for (dir, explicit) in candidates {
        let Some(addon) = addon_from_dir(
            &dir,
            game_dir,
            &base,
            base_manifest.as_deref(),
            explicit,
            &base_related,
        ) else {
            continue;
        };
        if let Some(existing) = addons
            .iter()
            .position(|existing| existing.id.eq_ignore_ascii_case(&addon.id))
        {
            if addon.has_manifest && !addons[existing].has_manifest {
                addons[existing] = addon;
            }
            continue;
        }
        addons.push(addon);
    }
    addons.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    addons
}

fn safe_relative_parts(relative: &str) -> Option<Vec<&str>> {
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
    Some(parts)
}

fn resolve_manifest_executable(
    folder: &Path,
    manifest: &Path,
    candidates: &[String],
) -> Option<PathBuf> {
    let bases = [manifest.parent().unwrap_or(folder), folder];
    for candidate in candidates {
        let trimmed = candidate.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut names = vec![trimmed.to_owned()];
        if Path::new(trimmed).extension().is_none() {
            names.push(format!("{trimmed}.exe"));
        }
        for name in names {
            let Some(parts) = safe_relative_parts(&name) else {
                continue;
            };
            for base in bases {
                let mut path = base.to_path_buf();
                for part in &parts {
                    path.push(part);
                }
                if path.is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn collect_exes(dir: &Path, depth: usize, budget: &mut usize, out: &mut Vec<PathBuf>) {
    if *budget == 0 || depth > 3 || out.len() >= 200 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<_> = entries.flatten().collect();
    children.sort_by_key(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase());
    for entry in children {
        if *budget == 0 || out.len() >= 200 {
            break;
        }
        *budget -= 1;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_file() {
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                && !is_launcher_exe(&name)
            {
                out.push(path);
            }
        } else if kind.is_dir() && depth < 3 {
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                ".git" | "node_modules" | "$recycle.bin" | "system volume information"
            ) {
                continue;
            }
            collect_exes(&entry.path(), depth + 1, budget, out);
        }
    }
}

fn exe_priority(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower == GAME_EXE {
        0
    } else if [
        "crash", "report", "setup", "unins", "redist", "install", "vcredist", "dxsetup",
        "easyanticheat", "anticheat", "updater", "launcher",
    ]
    .iter()
    .any(|part| lower.contains(part))
    {
        3
    } else if lower.contains("game") || lower.contains("shipping") || lower.contains("client") {
        1
    } else {
        2
    }
}

fn fallback_title_id(relative: &Path) -> String {
    relative
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(GAME_EXE))
        .then(|| "7952987A".to_owned())
        .unwrap_or_default()
}

fn relative_executable(folder: &Path, file: &Path) -> PathBuf {
    file.strip_prefix(folder)
        .map(Path::to_owned)
        .unwrap_or_else(|_| PathBuf::from(file.file_name().unwrap_or_default()))
}

fn detected_title_id(folder: &Path, relative: &Path) -> String {
    manifest_info(folder)
        .title_id
        .unwrap_or_else(|| fallback_title_id(relative))
}

fn find_executable(folder: &Path) -> Option<(PathBuf, String)> {
    let manifest_info = manifest_info(folder);
    let manifest_title_id = manifest_info.title_id.clone();
    let manifest_exes = manifest_info.executables;
    if let Some(manifest) = manifest_path(folder)
        && let Some(exe) = resolve_manifest_executable(folder, &manifest, &manifest_exes)
    {
        let relative = relative_executable(folder, &exe);
        let title_id =
            manifest_title_id.unwrap_or_else(|| fallback_title_id(&relative));
        return Some((exe, title_id));
    }
    let mut exes = Vec::new();
    let mut budget = 5000;
    collect_exes(folder, 0, &mut budget, &mut exes);
    exes.sort_by_key(|path| {
        let relative = path.strip_prefix(folder).unwrap_or(path);
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        (
            exe_priority(&name),
            relative.components().count(),
            relative.to_string_lossy().to_ascii_lowercase(),
        )
    });
    let exe = exes.into_iter().next()?;
    let relative = relative_executable(folder, &exe);
    let title_id = manifest_title_id.unwrap_or_else(|| fallback_title_id(&relative));
    Some((exe, title_id))
}

/// Validate a game folder and detect its executable and title metadata.
pub(crate) fn detect_game_folder(folder: &Path) -> Result<DetectedGame> {
    ensure!(!folder.as_os_str().is_empty(), "Choose the game folder.");
    let folder = fs::canonicalize(folder)
        .map(strip_verbatim)
        .unwrap_or_else(|_| folder.to_owned());
    ensure!(
        folder.is_dir(),
        "Choose a folder with an Xbox Series game (MicrosoftGame.Config or an .exe)."
    );
    let Some((exe, title_id)) = find_executable(&folder) else {
        bail!("Choose a folder with an Xbox Series game (MicrosoftGame.Config or an .exe).");
    };
    let executable = fs::canonicalize(&exe).map(strip_verbatim).unwrap_or(exe);
    let relative_executable = relative_executable(&folder, &executable);
    let store_id = manifest_info(&folder).store_id.unwrap_or_default();
    Ok(DetectedGame {
        title: default_title(&folder),
        folder,
        executable,
        relative_executable,
        title_id,
        store_id,
    })
}

/// Lower-case SHA-256 of an executable, matching the runtime's title-scope
/// identity. `None` when the file is missing or unreadable.
pub(crate) fn executable_hash(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Some(out)
}

/// Isolated cache root for a TitleId + executable SHA-256 pair. The primary
/// title keeps the historical base cache root.
pub(crate) fn scoped_cache_dir(base_cache: &Path, title_id: &str, executable: &Path) -> PathBuf {
    let id = crate::titles::normalize_id(title_id).unwrap_or_else(|| "00000000".to_owned());
    if id == crate::titles::PRIMARY_TITLE {
        return base_cache.to_owned();
    }
    let hash = executable_hash(executable).unwrap_or_else(|| "0".repeat(64));
    base_cache.join("titles").join(id).join(hash)
}

/// Resolves the active executable for `game_dir`; used by launch-env
/// selection before a Config is rewritten.
pub(crate) fn active_executable_from(game_dir: &Path, preferred: &Path) -> PathBuf {
    if !preferred.as_os_str().is_empty() {
        let candidate = if preferred.is_absolute() {
            preferred.to_path_buf()
        } else {
            game_dir.join(preferred)
        };
        if candidate.is_file() {
            return candidate;
        }
    }
    detect_game_folder(game_dir)
        .map(|detected| detected.executable)
        .unwrap_or_else(|_| game_dir.join(GAME_EXE))
}

/// Cache root for the currently active library copy.
pub(crate) fn scoped_cache_dir_for_config(config: &Config) -> PathBuf {
    let executable = active_executable(config);
    let title_id = manifest_title_id(&config.paths.game_dir).or_else(|| {
        config
            .library
            .iter()
            .find(|copy| same_path(&copy.path, &config.paths.game_dir))
            .map(|copy| copy.title_id.clone())
            .filter(|id| !id.is_empty())
    });
    scoped_cache_dir(
        &config.paths.cache_dir,
        title_id.as_deref().unwrap_or(""),
        &executable,
    )
}

/// The executable to launch for the active copy.
pub(crate) fn active_executable(config: &Config) -> PathBuf {
    let folder = &config.paths.game_dir;
    if folder.as_os_str().is_empty() {
        return PathBuf::new();
    }
    if let Some(copy) = config
        .library
        .iter()
        .find(|copy| same_path(&copy.path, folder))
        && !copy.executable.as_os_str().is_empty()
    {
        let candidate = if copy.executable.is_absolute() {
            copy.executable.clone()
        } else {
            folder.join(&copy.executable)
        };
        if candidate.is_file() {
            return candidate;
        }
    }
    if let Ok(detected) = detect_game_folder(folder) {
        return detected.executable;
    }
    #[cfg(target_os = "linux")]
    if !config.linux.game_file.as_os_str().is_empty() {
        return config.linux.game_file.clone();
    }
    folder.join(GAME_EXE)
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
        let stored_exe_exists = !copy.executable.as_os_str().is_empty()
            && if copy.executable.is_absolute() {
                copy.executable.is_file()
            } else {
                copy.path.join(&copy.executable).is_file()
            };
        if stored_exe_exists {
            if !copy.ready {
                copy.ready = true;
                changed = true;
            }
        } else if let Ok(detected) = detect_game_folder(&copy.path) {
            if copy.executable != detected.relative_executable {
                copy.executable = detected.relative_executable;
                changed = true;
            }
            if copy.title_id != detected.title_id {
                copy.title_id = detected.title_id;
                changed = true;
            }
            if !copy.ready {
                copy.ready = true;
                changed = true;
            }
        } else if copy.ready {
            copy.ready = false;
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
    } else {
        let mut entry = GameCopy::new(
            game.clone(),
            default_title(&game),
            console,
            game_file,
            now(),
        );
        if let Ok(detected) = detect_game_folder(&game) {
            entry.executable = detected.relative_executable;
            entry.title_id = detected.title_id;
            entry.ready = true;
        }
        config.library.push(entry);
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

fn activate_index(config: &mut Config, index: usize) -> Result<()> {
    let raw = config.library[index].path.clone();
    let (folder, file) = resolve_copy(&raw).with_context(|| {
        "This game folder is no longer available. Check the drive or remove the copy."
    })?;
    let relative = relative_executable(&folder, &file);
    let title_id = detected_title_id(&folder, &relative);
    let console = config.library[index].console.clone();
    let entry = &mut config.library[index];
    entry.path = folder.clone();
    entry.game_file = stored_game_file(&folder, &file);
    entry.executable = relative;
    entry.title_id = title_id;
    entry.ready = true;
    activate_path(config, &folder, &file, Some(&console));
    Ok(())
}

/// Add a folder as a copy and make it active. If the folder is already in the
/// library, select that copy and return `false`.
pub(crate) fn add(config: &mut Config, raw: &Path) -> Result<bool> {
    let (folder, file) = resolve_copy(raw)?;
    if let Some(index) = config.library.iter().position(|copy| same_path(&copy.path, &folder)) {
        config.library[index].path = folder;
        activate_index(config, index)?;
        return Ok(false);
    }
    let relative = relative_executable(&folder, &file);
    let title_id = detected_title_id(&folder, &relative);
    let console = console_value(&config.launch.console).to_owned();
    let mut entry = GameCopy::new(
        folder.clone(),
        default_title(&folder),
        console,
        stored_game_file(&folder, &file),
        now(),
    );
    entry.executable = relative;
    entry.title_id = title_id;
    entry.ready = true;
    config.library.push(entry);
    activate_path(config, &folder, &file, None);
    Ok(true)
}

/// Select a copy that is already in the library.
pub(crate) fn select(config: &mut Config, raw: &Path) -> Result<()> {
    let Some(index) = config.library.iter().position(|copy| same_path(&copy.path, raw)) else {
        bail!("That copy is not in the library.");
    };
    activate_index(config, index)
}

pub(crate) fn rename(config: &mut Config, raw: &Path, title: &str) -> Result<()> {
    let title = clean_title(title).context("Enter a name for this copy.")?;
    let Some(entry) = config.library.iter_mut().find(|copy| same_path(&copy.path, raw)) else {
        bail!("That copy is not in the library.");
    };
    entry.title = title;
    Ok(())
}

fn select_fallback(config: &mut Config) -> Result<()> {
    let next = config
        .library
        .iter()
        .enumerate()
        .filter(|(_, copy)| resolve_copy(&copy.path).is_ok())
        .max_by_key(|(_, copy)| (copy.last_played, copy.added))
        .map(|(index, _)| index);
    if let Some(index) = next {
        activate_index(config, index)?;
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
    select_fallback(config)
}

fn direct_exe_in(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry
                    .path()
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                && !is_launcher_exe(&entry.file_name().to_string_lossy())
        })
    })
}

fn has_game_candidate(dir: &Path) -> bool {
    manifest_path(dir).is_some()
        || direct_exe_in(dir)
        || direct_exe_in(&dir.join("Content"))
}

const SCAN_DEPTH: usize = 8;
const SCAN_DIR_LIMIT: usize = 10000;

fn path_is_inside_root(root: &Path, folder: &Path) -> bool {
    let root_key = path_key(root);
    let folder_key = path_key(folder);
    if folder_key.len() <= root_key.len() || !folder_key.starts_with(&root_key) {
        return false;
    }
    if root_key.ends_with(std::path::MAIN_SEPARATOR) {
        return true;
    }
    folder_key.as_bytes().get(root_key.len()) == Some(&(std::path::MAIN_SEPARATOR as u8))
}

fn skip_scan_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('.')
        || matches!(
            lower.as_str(),
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "$recycle.bin"
                | "system volume information"
                | "node_modules"
                | "target"
        )
}

fn discover_games(
    dir: &Path,
    depth: usize,
    budget: &mut usize,
    out: &mut Vec<PathBuf>,
) {
    if *budget == 0 || depth > SCAN_DEPTH {
        return;
    }
    *budget -= 1;
    if has_game_candidate(dir) && detect_game_folder(dir).is_ok() {
        out.push(dir.to_owned());
        return;
    }
    if depth == SCAN_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<_> = entries.flatten().collect();
    children.sort_by_key(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase());
    for entry in children {
        if *budget == 0 {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() || skip_scan_dir(&entry.file_name().to_string_lossy()) {
            continue;
        }
        discover_games(&entry.path(), depth + 1, budget, out);
    }
}

fn scan_root(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut budget = SCAN_DIR_LIMIT;
    budget -= 1;
    // The chosen folder can be a single game folder, not only a parent.
    if has_game_candidate(root) && detect_game_folder(root).is_ok() {
        found.push(root.to_owned());
        return found;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return found;
    };
    let mut children: Vec<_> = entries.flatten().collect();
    children.sort_by_key(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase());
    for entry in children {
        if budget == 0 {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() || skip_scan_dir(&entry.file_name().to_string_lossy()) {
            continue;
        }
        discover_games(&entry.path(), 1, &mut budget, &mut found);
    }
    found
}

/// Add a parent folder and scan its subdirectories for valid game folders.
pub(crate) fn add_root(config: &mut Config, raw: &Path) -> Result<bool> {
    ensure!(!raw.as_os_str().is_empty(), "Choose a library root folder.");
    let root = fs::canonicalize(raw)
        .map(strip_verbatim)
        .unwrap_or_else(|_| raw.to_owned());
    ensure!(root.is_dir(), "Select an existing library root folder.");
    if config
        .library_roots
        .iter()
        .any(|existing| same_path(existing, &root))
    {
        scan_roots(config);
        return Ok(false);
    }
    config.library_roots.push(root);
    scan_roots(config);
    Ok(true)
}

/// Remove a library root and the copies it discovered. Files stay on disk.
pub(crate) fn remove_root(config: &mut Config, raw: &Path) -> Result<()> {
    let Some(index) = config
        .library_roots
        .iter()
        .position(|root| same_path(root, raw))
    else {
        bail!("That library root is not in the library.");
    };
    let root = config.library_roots.remove(index);
    let remaining_roots = config.library_roots.clone();
    let active_path = config.paths.game_dir.clone();
    config.library.retain_mut(|copy| {
        if copy.scan_root.as_os_str().is_empty() || !same_path(&copy.scan_root, &root) {
            return true;
        }
        if let Some(remaining) = remaining_roots
            .iter()
            .find(|remaining| path_is_inside_root(remaining, &copy.path))
        {
            copy.scan_root = remaining.clone();
            return true;
        }
        false
    });
    let active_removed = !active_path.as_os_str().is_empty()
        && !config
            .library
            .iter()
            .any(|copy| same_path(&copy.path, &active_path));
    if active_removed {
        select_fallback(config)?;
    }
    scan_roots(config);
    Ok(())
}

/// Scan all configured library roots and add discovered titles to the library.
pub(crate) fn scan_roots(config: &mut Config) -> bool {
    let roots = config.library_roots.clone();
    let mut changed = false;
    for root in &roots {
        if !root.is_dir() {
            continue;
        }
        for folder in scan_root(root) {
            let Ok(detected) = detect_game_folder(&folder) else {
                continue;
            };
            let existing = config
                .library
                .iter()
                .position(|copy| same_path(&copy.path, &detected.folder));
            if let Some(index) = existing {
                let entry = &mut config.library[index];
                if entry.executable != detected.relative_executable {
                    entry.executable = detected.relative_executable.clone();
                    changed = true;
                }
                if entry.title_id != detected.title_id {
                    entry.title_id = detected.title_id.clone();
                    changed = true;
                }
                if !entry.ready {
                    entry.ready = true;
                    changed = true;
                }
                if entry.title.is_empty() {
                    entry.title = detected.title.clone();
                    changed = true;
                }
            } else {
                let console = console_value(&config.launch.console).to_owned();
                let mut entry = GameCopy::new(
                    detected.folder.clone(),
                    detected.title.clone(),
                    console,
                    PathBuf::new(),
                    now(),
                );
                entry.executable = detected.relative_executable;
                entry.title_id = detected.title_id;
                entry.ready = true;
                entry.scan_root = root.clone();
                config.library.push(entry);
                changed = true;
            }
        }
    }
    if config.paths.game_dir.as_os_str().is_empty()
        && let Some(index) = config
            .library
            .iter()
            .enumerate()
            .filter(|(_, copy)| copy.ready && resolve_copy(&copy.path).is_ok())
            .max_by_key(|(_, copy)| (copy.last_played, copy.added))
            .map(|(index, _)| index)
        && activate_index(config, index).is_ok()
    {
        changed = true;
    }
    changed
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

    fn write_png(folder: &Path, name: &str) {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&[0, 0, 0, 13]);
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        fs::write(folder.join(name), png).unwrap();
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
    fn cover_art_follows_priority_and_folder_variants() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("CoverGame");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        let manifest = folder.join("MicrosoftGame.Config");
        let write_manifest = |attrs: &str| {
            fs::write(&manifest, format!("<Game><ShellVisuals {attrs} /></Game>")).unwrap();
        };
        for name in ["splash.png", "square.png", "poster.png", "box.png"] {
            write_png(&folder, name);
        }
        write_manifest(
            r#"SplashScreenImage="splash.png" Square480x480Logo="square.png" Poster="poster.png" BoxArt="box.png""#,
        );
        // Metadata fallback order: Poster, BoxArt, Square480x480Logo, SplashScreenImage.
        let info = art(&folder);
        assert_eq!(info.cover.as_deref(), Some("image/png"));
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "poster.png");
        write_manifest(r#"SplashScreenImage="splash.png" Square480x480Logo="square.png" BoxArt="box.png""#);
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "box.png");
        write_manifest(r#"SplashScreenImage="splash.png" Square480x480Logo="square.png""#);
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "square.png");
        write_manifest(r#"SplashScreenImage="splash.png" Square480x480Logo="missing.png""#);
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "splash.png");
        write_manifest(r#"SplashScreenImage="splash.png" Poster="missing.png" BoxArt="box.png""#);
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "box.png");

        // Custom cover files win over metadata tags, in order cover then boxart.
        write_png(&folder, "boxart.png");
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "boxart.png");
        fs::write(folder.join("cover.jpg"), [0xff, 0xd8, 0xff, 0xe0, 0, 0, 0, 0]).unwrap();
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "cover.jpg");
        write_png(&folder, "cover.png");
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "cover.png");
        assert_eq!(art(&folder).cover.as_deref(), Some("image/png"));

        // Without custom art or manifest metadata there is no cover; the UI
        // renders the translucent empty-case fallback.
        let empty = game(root.path(), "NoArt", None);
        let empty_art = art(&empty);
        assert!(empty_art.cover.is_none() && empty_art.wide.is_none() && empty_art.square.is_none() && empty_art.store.is_none());
        assert!(art_path(&empty, "cover").is_none());
        assert!(art_image(&empty, "cover").is_err());
    }

    #[test]
    fn cover_art_uses_scale_variants_and_metadata_tags() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("ScaledCover");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        write_png(&folder, "boxart.scale-200.png");
        write_png(&folder, "boxart.targetsize-300.png");
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "boxart.targetsize-300.png");
        write_png(&folder, "cover.scale-150.png");
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "cover.scale-150.png");
        write_png(&folder, "cover.png");
        assert_eq!(art_path(&folder, "cover").unwrap().file_name().unwrap(), "cover.png");
        assert_eq!(art_image(&folder, "cover").unwrap().1, "image/png");

        // Poster / BoxArt XML tags work without a ShellVisuals element.
        let tagged = root.path().join("TaggedCover");
        fs::create_dir_all(&tagged).unwrap();
        write_png(&tagged, "poster.png");
        write_png(&tagged, "box.png");
        fs::write(
            tagged.join("MicrosoftGame.Config"),
            r#"<Game><Poster> poster.png </Poster><BoxArt>box.png</BoxArt></Game>"#,
        )
        .unwrap();
        assert_eq!(art(&tagged).cover.as_deref(), Some("image/png"));
        assert_eq!(art_path(&tagged, "cover").unwrap().file_name().unwrap(), "poster.png");

        // A Content manifest finds custom cover art beside it, and Content/cover.png
        // beats a boxart file in the game folder root.
        let content_game = root.path().join("ContentGame");
        let content = content_game.join("Content");
        fs::create_dir_all(&content).unwrap();
        write_png(&content, "cover.png");
        write_png(&content_game, "boxart.png");
        fs::write(content.join("MicrosoftGame.Config"), "<Game><ShellVisuals /></Game>").unwrap();
        assert_eq!(art(&content_game).cover.as_deref(), Some("image/png"));
        let cover = art_path(&content_game, "cover").unwrap();
        assert_eq!(cover.file_name().unwrap(), "cover.png");
        assert!(same_path(cover.parent().unwrap(), &content));
    }

    #[test]
    fn open_target_checks_library_membership_and_existence() {
        let root = tempfile::tempdir().unwrap();
        let one = game(root.path(), "One", None);
        let outside = root.path().join("Outside");
        fs::create_dir_all(&outside).unwrap();
        let mut config = Config::default();
        add(&mut config, &one).unwrap();
        assert_eq!(open_target(&config, &one).unwrap(), one);
        assert!(open_target(&config, &outside).is_err());
        fs::remove_dir_all(&one).unwrap();
        let error = format!("{:#}", open_target(&config, &one).unwrap_err());
        assert!(error.contains("no longer available"));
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
    fn detects_manifest_executable_title_and_id() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("CustomGame");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(GAME_EXE), b"fallback").unwrap();
        fs::write(folder.join("Game.exe"), b"exe").unwrap();
        fs::write(
            folder.join("MicrosoftGame.Config"),
            r#"<Game TitleId="1A2B3C4D"><StoreId>9TESTSTORE</StoreId><ShellVisuals DefaultDisplayName="Custom Game" /><ExecutableList><Executable Name="Game.exe" /></ExecutableList></Game>"#,
        )
        .unwrap();
        let detected = detect_game_folder(&folder).unwrap();
        assert_eq!(detected.title, "Custom Game");
        assert_eq!(detected.title_id, "1A2B3C4D");
        assert_eq!(detected.store_id, "9TESTSTORE");
        assert_eq!(detected.relative_executable, PathBuf::from("Game.exe"));
        let hash = executable_hash(&folder.join("Game.exe")).unwrap();
        assert_eq!(
            scoped_cache_dir(root.path(), "1A2B3C4D", &folder.join("Game.exe")),
            root.path().join("titles/1A2B3C4D").join(hash)
        );

        let mut config = Config::default();
        assert!(add(&mut config, &folder).unwrap());
        let copy = &config.library[0];
        assert_eq!(copy.executable, PathBuf::from("Game.exe"));
        assert_eq!(copy.title_id, "1A2B3C4D");
        assert!(copy.ready);
        assert_eq!(active_executable(&config), folder.join("Game.exe"));
    }

    #[test]
    fn accepts_any_exe_folder_without_a_manifest() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Other Title");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("OtherGame.exe"), b"exe").unwrap();
        let mut config = Config::default();
        assert!(add(&mut config, &folder).unwrap());
        assert_eq!(config.library.len(), 1);
        assert_eq!(config.library[0].executable, PathBuf::from("OtherGame.exe"));
        assert!(config.library[0].ready);
        assert!(config.validate().is_ok());
        assert!(add(&mut config, &root.path().join("empty")).is_err());
    }

    #[test]
    fn library_roots_scan_and_remove_titles() {
        let root = tempfile::tempdir().unwrap();
        let parent = root.path().join("Games");
        fs::create_dir_all(&parent).unwrap();
        game(&parent, "One", None);
        let two = parent.join("Two");
        fs::create_dir_all(&two).unwrap();
        fs::write(two.join("TwoGame.exe"), b"exe").unwrap();
        fs::write(
            two.join("MicrosoftGame.Config"),
            r#"<Game TitleId="ABCD1234"><ShellVisuals DefaultDisplayName="Title Two" /></Game>"#,
        )
        .unwrap();
        fs::create_dir_all(parent.join("NotAGame")).unwrap();

        let mut config = Config::default();
        assert!(add_root(&mut config, &parent).unwrap());
        assert_eq!(config.library_roots.len(), 1);
        assert!(same_path(&config.library_roots[0], &parent));
        assert_eq!(config.library.len(), 2);
        let two_copy = config.library.iter().find(|copy| copy.title == "Title Two").unwrap();
        assert_eq!(two_copy.title_id, "ABCD1234");
        assert_eq!(two_copy.executable, PathBuf::from("TwoGame.exe"));
        assert!(two_copy.ready);
        assert!(!two_copy.scan_root.as_os_str().is_empty());
        assert!(!config.paths.game_dir.as_os_str().is_empty());
        assert!(config.validate().is_ok());

        // A second scan does not duplicate discovered folders.
        assert!(!scan_roots(&mut config));
        assert_eq!(config.library.len(), 2);

        remove_root(&mut config, &parent).unwrap();
        assert!(config.library_roots.is_empty());
        assert!(config.library.is_empty());
        assert!(config.paths.game_dir.as_os_str().is_empty());
        assert!(two.join("TwoGame.exe").is_file());
    }


    #[test]
    fn library_root_can_be_a_single_game_folder() {
        let root = tempfile::tempdir().unwrap();
        let solo = game(root.path(), "Solo", None);
        let mut config = Config::default();
        assert!(add_root(&mut config, &solo).unwrap());
        assert_eq!(config.library.len(), 1);
        assert!(same_path(&config.library[0].path, &solo));
        assert!(same_path(&config.library[0].scan_root, &solo));
        assert!(!scan_roots(&mut config));
        remove_root(&mut config, &solo).unwrap();
        assert!(config.library_roots.is_empty());
        assert!(config.library.is_empty());
    }

    #[test]
    fn removing_a_root_keeps_manual_and_shared_copies() {
        let root = tempfile::tempdir().unwrap();
        let outer = root.path().join("Outer");
        let inner = outer.join("Inner");
        let shared = inner.join("Shared");
        let manual = outer.join("Manual");
        for folder in [&shared, &manual] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join(GAME_EXE), b"exe").unwrap();
        }

        let mut config = Config::default();
        assert!(add(&mut config, &manual).unwrap());
        rename(&mut config, &manual, "My Manual").unwrap();
        assert!(add_root(&mut config, &outer).unwrap());
        assert_eq!(config.library.len(), 2);
        let manual_copy = config.library.iter().find(|copy| same_path(&copy.path, &manual)).unwrap();
        assert!(manual_copy.scan_root.as_os_str().is_empty());
        assert_eq!(manual_copy.title, "My Manual");
        let shared_path = fs::canonicalize(&shared).map(strip_verbatim).unwrap();
        let shared_copy = config.library.iter().find(|copy| same_path(&copy.path, &shared_path)).unwrap();
        assert!(same_path(&shared_copy.scan_root, &outer));

        // Adding a nested root shares the title; the existing copy keeps its state.
        assert!(add_root(&mut config, &inner).unwrap());
        assert_eq!(config.library.len(), 2);
        rename(&mut config, &shared_path, "My Shared").unwrap();
        select(&mut config, &shared_path).unwrap();

        // Removing the outer root keeps the shared copy through the inner root
        // and keeps the manually added copy.
        remove_root(&mut config, &outer).unwrap();
        assert_eq!(config.library.len(), 2);
        let shared_copy = config.library.iter().find(|copy| same_path(&copy.path, &shared_path)).unwrap();
        assert!(same_path(&shared_copy.scan_root, &inner));
        assert_eq!(shared_copy.title, "My Shared");
        assert!(same_path(&config.paths.game_dir, &shared_path));

        // Removing the last root removes the shared copy and falls back to the
        // manual copy without deleting it.
        remove_root(&mut config, &inner).unwrap();
        assert_eq!(config.library.len(), 1);
        assert!(same_path(&config.library[0].path, &manual));
        assert_eq!(config.library[0].title, "My Manual");
        assert!(same_path(&config.paths.game_dir, &manual));
    }

    #[test]
    fn legacy_top_level_and_snake_case_paths_migrate_on_load() {
        let root = tempfile::tempdir().unwrap();
        let folder = game(root.path(), "Legacy", Some(
            r#"<Game TitleId="LEGACY01"><ShellVisuals DefaultDisplayName="Legacy Game" /></Game>"#,
        ));
        let base = root.path().join("config");
        fs::create_dir_all(&base).unwrap();
        let folder_text = folder.to_string_lossy();
        let legacy = serde_json::json!({ "game_folder": folder_text.as_ref() });
        fs::write(base.join("launcher-config.json"), serde_json::to_vec(&legacy).unwrap()).unwrap();
        let loaded = Config::load(&base).unwrap();
        assert_eq!(loaded.library.len(), 1);
        assert_eq!(loaded.library[0].title, "Legacy Game");
        assert_eq!(loaded.library[0].title_id, "LEGACY01");
        assert!(loaded.library[0].ready);
        let saved = fs::read_to_string(base.join("launcher-config.json")).unwrap();
        assert!(!saved.contains("game_folder"));
        assert!(saved.contains("\"library\""));

        let base2 = root.path().join("config2");
        fs::create_dir_all(&base2).unwrap();
        let alias = serde_json::json!({ "paths": { "game_folder": folder_text.as_ref() } });
        fs::write(base2.join("launcher-config.json"), serde_json::to_vec(&alias).unwrap()).unwrap();
        let reloaded = Config::load(&base2).unwrap();
        assert_eq!(reloaded.library.len(), 1);
        assert_eq!(reloaded.library[0].path, folder);
        assert!(!reloaded.library_roots.iter().any(|_| true));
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
