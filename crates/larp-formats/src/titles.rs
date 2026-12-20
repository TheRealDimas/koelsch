//! Title identity helpers shared by the runtime and launcher-side paths.
//!
//! The primary title keeps its historical `<data>/<TitleId>/...` layout and
//! its cache root. Every other title is isolated below
//! `<data>/titles/<TitleId>/<ExecutableHash>/...` and
//! `<cache>/titles/<TitleId>/<ExecutableHash>/...` so shaders, pipelines,
//! texture manifests, graphics profiles, settings and saves cannot collide.
//!
//! This module also parses `MicrosoftGame.Config` metadata (TitleId,
//! StoreId and executable list), classifies a title's PE import table and
//! implements the small runtime profile selector used to keep the reference
//! title on its specialized path while new titles use the general profile.

use std::path::{Path, PathBuf};

/// Retail title ID for the primary title (`7952987A`).
pub const PRIMARY_TITLE_ID: u32 = 0x7952_987A;

/// Environment variable that points at the per-title native mods folder.
pub const TITLE_MODS_ENV: &str = "KOELSCH_TITLE_MODS_DIR";
/// Environment variable with a `;` separated list of read-only VFS override
/// roots, in priority order.
pub const VFS_DIRS_ENV: &str = "KOELSCH_VFS_DIRS";
/// Environment variable with the active title ID, when one is selected.
pub const TITLE_ID_ENV: &str = "KOELSCH_TITLE_ID";
/// Comma-separated enabled add-on package/store IDs (absent: every discovered
/// add-on is enabled; empty: none are enabled).
pub const DLC_IDS_ENV: &str = "KOELSCH_DLC_IDS";
/// `;` separated extra user DLC/Add-On folders to scan.
pub const DLC_DIRS_ENV: &str = "KOELSCH_DLC_DIRS";
/// Per-title VISE plugins/scripts/cache folder.
pub const TITLE_VISE_ENV: &str = "KOELSCH_TITLE_VISE_DIR";
/// Per-title shader replacement folder (`shaders/replace/<TitleId>/`).
pub const TITLE_SHADERS_ENV: &str = "KOELSCH_TITLE_SHADERS_DIR";

/// Formats a title ID as eight upper-case hex digits.
pub fn format_id(id: u32) -> String {
    format!("{id:08X}")
}

/// Parses an eight-digit hexadecimal title ID. Zero is rejected because the
/// runtime uses it for a missing manifest.
pub fn parse_id(input: &str) -> Option<u32> {
    let text = input.trim();
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let id = u32::from_str_radix(text, 16).ok()?;
    (id != 0).then_some(id)
}

/// Normalizes an eight-digit hexadecimal title ID to upper case.
pub fn normalize_id(input: &str) -> Option<String> {
    parse_id(input).map(format_id)
}

/// Root folder for title-owned data.
///
/// The primary title and ID 0 use the historical `<data>/<TitleId>` path.
/// Other titles used `<data>/titles/<TitleId>` before executable-hash
/// scoping; that layout is migrated into [`TitleScope::data_root`].
pub fn title_root(data_dir: &Path, id: u32) -> PathBuf {
    let name = format_id(id);
    if id == PRIMARY_TITLE_ID || id == 0 {
        data_dir.join(name)
    } else {
        data_dir.join("titles").join(name)
    }
}

/// Storage directory mounted into the title's save API.
pub fn storage_dir(data_dir: &Path, id: u32) -> PathBuf {
    title_root(data_dir, id).join("storage")
}

/// Temporary directory mounted as `T:`.
pub fn temp_dir(data_dir: &Path, id: u32) -> PathBuf {
    title_root(data_dir, id).join("temp")
}

/// Relative storage path below the data root, for `Config::data_subdir`.
pub fn storage_subdir(id: u32) -> String {
    let root = if id == PRIMARY_TITLE_ID || id == 0 {
        format_id(id)
    } else {
        format!("titles/{}", format_id(id))
    };
    format!("{root}/storage")
}

/// Relative temporary path below the data root, for `Config::data_subdir`.
pub fn temp_subdir(id: u32) -> String {
    let root = if id == PRIMARY_TITLE_ID || id == 0 {
        format_id(id)
    } else {
        format!("titles/{}", format_id(id))
    };
    format!("{root}/temp")
}

/// Shared extension root for DLC metadata, overrides, and per-title mods.
/// The primary title keeps its own root below `titles/` too, leaving legacy
/// folders untouched.
pub fn extension_root(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("titles").join(id)
}

/// The runtime path selected for a title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeProfile {
    /// The reference title: all existing specialized hooks and input
    /// mappings stay active exactly as before.
    Reference,
    /// Any other title: clean general Xbox Series profile with graceful
    /// fallbacks for GDK, WinRT and input/audio APIs.
    General,
}

impl Default for RuntimeProfile {
    fn default() -> Self {
        // Before a title is set (for example in isolated unit tests) keep
        // the historical reference-compatible behavior.
        Self::Reference
    }
}

impl RuntimeProfile {
    pub fn for_title_id(id: u32) -> Self {
        if id == PRIMARY_TITLE_ID {
            Self::Reference
        } else {
            Self::General
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::General => "general",
        }
    }

    pub fn is_reference(self) -> bool {
        self == Self::Reference
    }
}

impl std::fmt::Display for RuntimeProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Isolated cache/data root for one (TitleId, executable SHA-256) pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleScope {
    pub title_id: u32,
    pub executable_hash: String,
    pub profile: RuntimeProfile,
}

impl TitleScope {
    /// Builds a scope with a normalized lower-case SHA-256 executable hash.
    pub fn new(title_id: u32, executable_hash: impl AsRef<str>, profile: RuntimeProfile) -> Self {
        Self {
            title_id,
            executable_hash: normalize_executable_hash(executable_hash.as_ref()),
            profile,
        }
    }

    /// Reference or general is chosen from the TitleId alone.
    pub fn for_title_and_hash(title_id: u32, executable_hash: impl AsRef<str>) -> Self {
        Self::new(
            title_id,
            executable_hash,
            RuntimeProfile::for_title_id(title_id),
        )
    }

    /// Reference profile when either the TitleId is the reference title or
    /// the executable matches a known reference build (already detected by
    /// the caller). A known build must never lose its specialized path just
    /// because its manifest is missing.
    pub fn for_detected(
        title_id: u32,
        executable_hash: impl AsRef<str>,
        reference_executable: bool,
    ) -> Self {
        let profile = if reference_executable {
            RuntimeProfile::Reference
        } else {
            RuntimeProfile::for_title_id(title_id)
        };
        Self::new(title_id, executable_hash, profile)
    }

    /// Cache root containing shaders, pipeline blobs and warm manifests,
    /// texture caches, DirectStorage requests, prepared images and any
    /// graphics/vendor profile data kept by the cache.
    pub fn cache_root(&self, base_cache: &Path) -> PathBuf {
        match self.profile {
            RuntimeProfile::Reference => base_cache.to_owned(),
            RuntimeProfile::General => base_cache
                .join("titles")
                .join(format_id(self.title_id))
                .join(&self.executable_hash),
        }
    }

    /// Persistent data root containing storage, saves, settings and profile
    /// files. The reference title keeps `<data>/<TitleId>` exactly.
    pub fn data_root(&self, base_data: &Path) -> PathBuf {
        match self.profile {
            RuntimeProfile::Reference => base_data.join(format_id(self.title_id)),
            RuntimeProfile::General => base_data
                .join("titles")
                .join(format_id(self.title_id))
                .join(&self.executable_hash),
        }
    }

    /// Legacy per-title root used before executable-hash scoping. Only
    /// non-reference, non-zero titles had this layout.
    pub fn legacy_data_root(&self, base_data: &Path) -> Option<PathBuf> {
        match self.profile {
            RuntimeProfile::Reference => None,
            RuntimeProfile::General if self.title_id == 0 => None,
            RuntimeProfile::General => Some(base_data.join("titles").join(format_id(self.title_id))),
        }
    }

    /// Graphics/vendor profile folder inside the isolated data root.
    pub fn profile_dir(&self, base_data: &Path) -> PathBuf {
        self.data_root(base_data).join("profiles")
    }

    /// Moves existing per-title data (`storage`, `saves`, `temp`,
    /// `settings.ini`, crash/session files and profiles) from the old
    /// `<data>/titles/<TitleId>` folder into this hash-scoped root.
    ///
    /// Existing destinations are never overwritten. Extension folders
    /// (`mods`, `overrides`, `dlc`) and `registry.json` stay where they are.
    pub fn migrate_legacy_data(&self, base_data: &Path) -> std::io::Result<Vec<PathBuf>> {
        let Some(legacy) = self.legacy_data_root(base_data) else {
            return Ok(Vec::new());
        };
        let destination = self.data_root(base_data);
        if legacy == destination || !legacy.is_dir() {
            return Ok(Vec::new());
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
        if let Ok(entries) = std::fs::read_dir(&legacy) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("saves-backup-") && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let mut moved = Vec::new();
        for name in names {
            let source = legacy.join(&name);
            if !source.exists() {
                continue;
            }
            let target = destination.join(&name);
            if target.exists() {
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            match std::fs::rename(&source, &target) {
                Ok(()) => moved.push(target),
                Err(_) => {
                    if move_copy(&source, &target).is_ok() {
                        let _ = remove_entry(&source);
                        moved.push(target);
                    }
                }
            }
        }
        Ok(moved)
    }
}

fn move_copy(source: &Path, target: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(source)?;
    if meta.is_dir() {
        std::fs::create_dir_all(target)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            move_copy(&entry.path(), &target.join(entry.file_name()))?;
        }
    } else {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(source, target)?;
    }
    Ok(())
}

fn remove_entry(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

fn normalize_executable_hash(input: &str) -> String {
    let text = input.trim();
    if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        text.to_ascii_lowercase()
    } else if text.is_empty() {
        "0".repeat(64)
    } else {
        // Keep a stable, path-safe token even if a caller passes an
        // already-hashed identifier with a prefix.
        sha256_hex(text.as_bytes())
    }
}

/// True when `folder` has a `MicrosoftGame.Config` / `MicrosoftGame.config`
/// at its root or in its `Content` folder. Case variants are checked.
pub fn manifest_path(folder: &Path) -> Option<PathBuf> {
    let candidates = [
        folder.join("MicrosoftGame.Config"),
        folder.join("MicrosoftGame.config"),
        folder.join("Content").join("MicrosoftGame.Config"),
        folder.join("Content").join("MicrosoftGame.config"),
    ];
    candidates.into_iter().find(|candidate| candidate.is_file())
}

/// Finds the manifest associated with an executable. Checks beside the
/// executable (including its `Content` subfolder), then walks up a few
/// folders for package layouts such as `<package>/Binaries/Win64/Game.exe`.
/// A deeper manifest is accepted only when it names this executable (or
/// resolves to it); the immediate parent keeps the historical fallback.
pub fn manifest_near_executable(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    if let Some(found) = manifest_path(dir) {
        return Some(found);
    }
    let exe_file = exe.file_name();
    let mut ancestor = dir.parent();
    let mut depth = 1usize;
    while let Some(folder) = ancestor {
        if depth > 6 {
            break;
        }
        if let Some(found) = manifest_path(folder) {
            let manifest = std::fs::read_to_string(&found)
                .ok()
                .map(|text| GameManifest::parse(&text));
            if let Some(manifest) = &manifest {
                let names_exe = exe_file.is_some_and(|name| {
                    manifest.executables.iter().any(|entry| {
                        Path::new(entry)
                            .file_name()
                            .is_some_and(|file| file.eq_ignore_ascii_case(name))
                    })
                });
                let resolves_to_exe = manifest
                    .resolve_executable(folder, &found)
                    .is_some_and(|resolved| resolved == exe);
                if names_exe || resolves_to_exe || depth == 1 {
                    return Some(found);
                }
            } else if depth == 1 {
                return Some(found);
            }
        }
        ancestor = folder.parent();
        depth += 1;
    }
    None
}

/// Normalizes a StoreId / AllowedProduct / RelatedProduct identifier to upper
/// case. Product IDs are short alphanumeric tokens (`-` and `_` allowed for
/// loose/user-supplied packages).
pub fn normalize_product_id(raw: &str) -> Option<String> {
    let text = raw.trim().trim_matches('"').trim();
    if text.is_empty()
        || text.len() > 64
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return None;
    }
    Some(text.to_ascii_uppercase())
}

/// Parsed `MicrosoftGame.Config` fields used by title routing and storage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameManifest {
    pub title_id: Option<u32>,
    pub store_id: String,
    /// Executables named by `<ExecutableList>` / `<Executable>` entries.
    pub executables: Vec<String>,
    /// Optional `DefaultDisplayName` from `ShellVisuals`.
    pub display_name: Option<String>,
    /// `PersistentLocalStorage/SizeMB` when present.
    pub storage_mb: Option<u64>,
    /// `<AllowedProducts><AllowedProduct>ID</AllowedProduct></AllowedProducts>`.
    /// On a DLC manifest these name the base title(s) the add-on belongs to;
    /// on a game manifest the same entries also identify add-ons to discover.
    pub allowed_products: Vec<String>,
    /// `<RelatedProducts><RelatedProduct>ID</RelatedProduct></RelatedProducts>`.
    pub related_products: Vec<String>,
    /// True when the manifest carries DLC-package markers such as
    /// `<TargetDeviceFamilyForDLC>` or a non-empty `<AllowedProducts>` list.
    pub dlc_package: bool,
}

impl GameManifest {
    pub fn parse(text: &str) -> Self {
        let elements = parse_xml_elements(text);
        let local = |name: &str| -> Option<&str> {
            elements
                .iter()
                .find(|element| element.local_name.eq_ignore_ascii_case(name))
                .map(|element| element.text.trim())
                .filter(|text| !text.is_empty())
        };
        let path_text = |suffix: &str| -> Option<&str> {
            elements
                .iter()
                .find(|element| element.path.ends_with(suffix) && !element.text.trim().is_empty())
                .map(|element| element.text.trim())
        };
        let parse_title_id = |raw: &str| -> Option<u32> {
            let text = raw.trim().trim_matches('"');
            let text = text
                .strip_prefix("0x")
                .or_else(|| text.strip_prefix("0X"))
                .unwrap_or(text);
            if text.is_empty() || text.len() > 8 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(text, 16).ok().filter(|id| *id != 0)
        };
        let attr_value = |names: &[&str]| -> Option<&str> {
            elements.iter().find_map(|element| {
                element.attrs.iter().find_map(|(key, value)| {
                    let key = key.rsplit(':').next().unwrap_or(key);
                    let matches = names
                        .iter()
                        .any(|name| key.eq_ignore_ascii_case(name));
                    (matches && !value.trim().is_empty()).then_some(value.trim())
                })
            })
        };
        let title_id = path_text("game/titleid")
            .or_else(|| local("titleid").or_else(|| local("title_id")))
            .or_else(|| attr_value(&["titleid", "title_id", "title-id"]))
            .and_then(parse_title_id);
        let store_id = path_text("game/storeid")
            .or_else(|| local("storeid").or_else(|| local("store_id")))
            .or_else(|| attr_value(&["storeid", "store_id", "store-id"]))
            .unwrap_or_default()
            .to_owned();
        let storage_mb = path_text("persistentlocalstorage/sizemb")
            .or_else(|| local("sizemb"))
            .and_then(|value| value.parse::<u64>().ok());
        let mut allowed_products: Vec<String> = Vec::new();
        let mut related_products: Vec<String> = Vec::new();
        let push_product = |list: &mut Vec<String>, raw: &str| {
            for token in raw.split(|ch: char| ch == ',' || ch == ';' || ch.is_whitespace()) {
                if let Some(id) = normalize_product_id(token)
                    && !list.iter().any(|existing| existing.eq_ignore_ascii_case(&id))
                {
                    list.push(id);
                }
            }
        };
        for element in &elements {
            let local_name = element.local_name.to_ascii_lowercase();
            let target = match local_name.as_str() {
                "allowedproduct" | "allowedproducts" => Some(&mut allowed_products),
                "relatedproduct" | "relatedproducts" => Some(&mut related_products),
                _ => None,
            };
            let Some(target) = target else {
                continue;
            };
            push_product(target, &element.text);
            for (key, value) in &element.attrs {
                let key = key.rsplit(':').next().unwrap_or(key).to_ascii_lowercase();
                if matches!(key.as_str(), "id" | "storeid" | "store_id" | "value") {
                    push_product(target, value);
                }
            }
        }
        let dlc_package = elements.iter().any(|element| {
            element
                .local_name
                .eq_ignore_ascii_case("targetdevicefamilyfordlc")
        }) || !allowed_products.is_empty();
        let mut executables = Vec::new();
        for element in &elements {
            let mut push = |raw: &str| {
                let value = raw.trim().trim_matches('"').trim();
                if !value.is_empty()
                    && value.len() <= 260
                    && !executables
                        .iter()
                        .any(|existing: &String| existing.eq_ignore_ascii_case(value))
                {
                    executables.push(value.to_owned());
                }
            };
            if element.local_name.eq_ignore_ascii_case("executable") {
                push(&element.text);
                for (key, value) in &element.attrs {
                    let key = key.rsplit(':').next().unwrap_or(key);
                    if key.eq_ignore_ascii_case("name")
                        || key.eq_ignore_ascii_case("executable")
                        || key.eq_ignore_ascii_case("path")
                    {
                        push(value);
                    }
                }
            }
            for (key, value) in &element.attrs {
                let key = key.rsplit(':').next().unwrap_or(key);
                if key.eq_ignore_ascii_case("executable")
                    || key.eq_ignore_ascii_case("executablepath")
                    || key.eq_ignore_ascii_case("executable_path")
                {
                    push(value);
                }
            }
        }
        let display_name = elements
            .iter()
            .find(|element| element.local_name.eq_ignore_ascii_case("shellvisuals"))
            .and_then(|element| {
                element.attrs.iter().find_map(|(key, value)| {
                    let key = key.rsplit(':').next().unwrap_or(key);
                    key.eq_ignore_ascii_case("defaultdisplayname")
                        .then(|| value.trim().to_owned())
                })
            })
            .or_else(|| {
                elements
                    .iter()
                    .find(|element| {
                        element
                            .local_name
                            .eq_ignore_ascii_case("defaultdisplayname")
                            && !element.text.trim().is_empty()
                    })
                    .map(|element| element.text.trim().to_owned())
            })
            .filter(|name| !name.is_empty());
        Self {
            title_id,
            store_id,
            executables,
            display_name,
            storage_mb,
            allowed_products,
            related_products,
            dlc_package,
        }
    }

    /// Every product StoreId this manifest relates to (its own store id and
    /// its AllowedProducts / RelatedProducts entries), upper-cased and unique.
    pub fn related_store_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for raw in std::iter::once(self.store_id.as_str())
            .chain(self.allowed_products.iter().map(String::as_str))
            .chain(self.related_products.iter().map(String::as_str))
        {
            if let Some(id) = normalize_product_id(raw)
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        ids
    }

    pub fn from_path(path: &Path) -> std::io::Result<Self> {
        Ok(Self::parse(&std::fs::read_to_string(path)?))
    }

    /// Reads the manifest if `folder` (or its `Content` folder) has one.
    pub fn load(folder: &Path) -> Option<(PathBuf, Self)> {
        let path = manifest_path(folder)?;
        let manifest = Self::from_path(&path).ok()?;
        Some((path, manifest))
    }

    pub fn title_id_or_zero(&self) -> u32 {
        self.title_id.unwrap_or(0)
    }

    pub fn storage_bytes(&self) -> u64 {
        self.storage_mb.unwrap_or(0).saturating_mul(1 << 20)
    }

    /// Resolves the first executable named by the manifest that exists on
    /// disk. Paths are relative to the manifest folder, the game folder, or
    /// its `Content` subfolder; absolute paths and `..` are rejected.
    pub fn resolve_executable(&self, folder: &Path, manifest: &Path) -> Option<PathBuf> {
        let manifest_dir = manifest.parent().unwrap_or(folder);
        let bases = [
            manifest_dir.to_path_buf(),
            folder.to_path_buf(),
            folder.join("Content"),
        ];
        for candidate in &self.executables {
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
                for base in &bases {
                    let mut path = base.clone();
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
}

/// One add-on / DLC package discovered beside a game copy or in a user DLC
/// folder. `id` doubles as the store ID (when the manifest provides one) and
/// as the XPackage package identifier returned to the title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonPackage {
    pub id: String,
    pub store_id: String,
    pub name: String,
    pub content_dir: PathBuf,
    pub package_identifier: String,
    pub manifest_path: Option<PathBuf>,
    pub title_id: Option<u32>,
    pub allowed_products: Vec<String>,
    pub related_products: Vec<String>,
    pub has_manifest: bool,
}

fn plain_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
}

fn plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && !meta.file_type().is_symlink())
}

fn dlc_folder_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "dlc" | "dlcs" | "addon" | "addons" | "add-on" | "add-ons" | "downloadablecontent"
            | "downloadable-content" | "expansions" | "expansion" | "episodes" | "packs"
            | "packages" | "bonus" | "bonuscontent"
    )
}

fn skipped_folder_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        ".git" | "node_modules" | "$recycle.bin" | "system volume information"
            | "shader-replace" | "shaders" | "cache" | "saved" | "logs" | "runtimes"
    )
}

fn canonical_or_owned(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A deterministic, path-safe package ID for a content folder without a
/// StoreId in its manifest or name.
fn fallback_package_id(dir: &Path) -> String {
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
    let digest = sha256_hex(dir.to_string_lossy().as_bytes());
    format!("ADDON-{}", &digest[..12].to_ascii_uppercase())
}

fn dir_contains_files(dir: &Path, depth: usize) -> bool {
    if depth > 3 {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if plain_file(&path) {
            return true;
        }
        if depth < 3 && plain_dir(&path) && dir_contains_files(&path, depth + 1) {
            return true;
        }
    }
    false
}

fn collect_manifest_dirs(
    dir: &Path,
    depth: usize,
    budget: &mut usize,
    out: &mut Vec<(PathBuf, bool)>,
) {
    if depth > 3 || *budget == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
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
        if skipped_folder_name(name) {
            continue;
        }
        *budget -= 1;
        if manifest_path(&child).is_some() {
            out.push((child, false));
            continue;
        }
        if dlc_folder_name(name) {
            if let Ok(sub_entries) = std::fs::read_dir(&child) {
                let mut subs: Vec<PathBuf> = sub_entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| plain_dir(path))
                    .collect();
                subs.sort();
                for sub in subs {
                    if *budget == 0 {
                        break;
                    }
                    *budget -= 1;
                    if manifest_path(&sub).is_some() || dir_contains_files(&sub, 0) {
                        out.push((sub, true));
                    }
                }
            }
            continue;
        }
        collect_manifest_dirs(&child, depth + 1, budget, out);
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
    base_manifest: Option<&GameManifest>,
    base_manifest_path: Option<&Path>,
    explicit: bool,
    base_related: &[String],
) -> Option<AddonPackage> {
    let dir = canonical_or_owned(dir);
    let game = canonical_or_owned(game_dir);
    if dir == game || !plain_dir(&dir) {
        return None;
    }
    let manifest_file = manifest_path(&dir);
    if let (Some(found), Some(base_path)) = (manifest_file.as_deref(), base_manifest_path) {
        if canonical_or_owned(found) == canonical_or_owned(base_path) {
            return None;
        }
    }
    let manifest = manifest_file
        .as_deref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| GameManifest::parse(&text));
    if let Some(manifest) = &manifest {
        let store = normalize_product_id(&manifest.store_id);
        let base_store = base_manifest.and_then(|base| normalize_product_id(&base.store_id));
        if store.is_some() && store == base_store {
            return None;
        }
        let base_allowed = base_manifest
            .map(|base| base.allowed_products.clone())
            .unwrap_or_default();
        let allowed_match = store.as_ref().is_some_and(|store| {
            base_allowed.iter().any(|id| id.eq_ignore_ascii_case(store))
                || base_related.iter().any(|id| id.eq_ignore_ascii_case(store))
        }) || base_store.as_ref().is_some_and(|base| {
            manifest
                .allowed_products
                .iter()
                .chain(manifest.related_products.iter())
                .any(|id| id.eq_ignore_ascii_case(base))
        });
        if !explicit && !allowed_match && !manifest.dlc_package {
            return None;
        }
        if base_manifest.is_some() && !explicit && !allowed_match && !manifest.dlc_package {
            return None;
        }
        let id = store.unwrap_or_else(|| fallback_package_id(&dir));
        let name = manifest
            .display_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                dir.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&id)
                    .to_owned()
            });
        return Some(AddonPackage {
            id: id.clone(),
            store_id: id.clone(),
            name,
            content_dir: dir,
            package_identifier: id,
            title_id: manifest.title_id,
            allowed_products: manifest.allowed_products.clone(),
            related_products: manifest.related_products.clone(),
            manifest_path: manifest_file,
            has_manifest: true,
        });
    }
    if !explicit {
        return None;
    }
    let raw_name = package_folder_name(&dir);
    let id = normalize_product_id(&raw_name).unwrap_or_else(|| fallback_package_id(&dir));
    Some(AddonPackage {
        id: id.clone(),
        store_id: id.clone(),
        name: raw_name.to_owned(),
        content_dir: dir,
        package_identifier: id,
        manifest_path: None,
        title_id: None,
        allowed_products: Vec::new(),
        related_products: Vec::new(),
        has_manifest: false,
    })
}

/// Scans `game_dir` content/DLC subfolders, manifests with RelatedProducts /
/// AllowedProducts entries, and optional user-configured DLC roots for
/// installed add-on packages. The scan is bounded and never follows links.
pub fn discover_addons(
    game_dir: &Path,
    base_manifest: Option<&GameManifest>,
    base_manifest_path: Option<&Path>,
    extra_roots: &[PathBuf],
) -> Vec<AddonPackage> {
    let base_manifest_path = base_manifest_path
        .map(canonical_or_owned)
        .or_else(|| manifest_path(game_dir).map(|path| canonical_or_owned(&path)));
    let base_related = base_manifest
        .map(GameManifest::related_store_ids)
        .unwrap_or_default();
    let mut candidates: Vec<(PathBuf, bool)> = Vec::new();
    let mut budget = 512usize;

    if plain_dir(game_dir) {
        let Ok(entries) = std::fs::read_dir(game_dir) else {
            return Vec::new();
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        children.sort();
        for child in children {
            if !plain_dir(&child) {
                continue;
            }
            let name = child.file_name().and_then(|name| name.to_str()).unwrap_or("");
            if skipped_folder_name(name) {
                continue;
            }
            if dlc_folder_name(name) {
                if manifest_path(&child).is_some() {
                    candidates.push((child.clone(), true));
                }
                if let Ok(sub_entries) = std::fs::read_dir(&child) {
                    let mut sub_dirs: Vec<PathBuf> = sub_entries
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|path| plain_dir(path))
                        .collect();
                    sub_dirs.sort();
                    for sub in sub_dirs {
                        budget = budget.saturating_sub(1);
                        if budget == 0 {
                            break;
                        }
                        if manifest_path(&sub).is_some() {
                            candidates.push((sub.clone(), true));
                        } else {
                            collect_manifest_dirs(&sub, 0, &mut budget, &mut candidates);
                            let had_manifest = candidates.iter().any(|(path, _)| path == &sub);
                            if !had_manifest && dir_contains_files(&sub, 0) {
                                candidates.push((sub, true));
                            }
                        }
                    }
                }
                continue;
            }
            let store_like = normalize_product_id(name).is_some_and(|id| {
                name.len() >= 8
                    && (base_related.iter().any(|related| related.eq_ignore_ascii_case(&id))
                        || name.bytes().all(|byte| byte.is_ascii_alphanumeric()))
            });
            if manifest_path(&child).is_some() {
                if store_like {
                    candidates.push((child.clone(), true));
                } else {
                    candidates.push((child.clone(), false));
                    collect_manifest_dirs(&child, 1, &mut budget, &mut candidates);
                }
            } else if store_like && dir_contains_files(&child, 0) {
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
        let root = canonical_or_owned(root);
        if manifest_path(&root).is_some() {
            candidates.push((root.clone(), true));
            continue;
        }
        let mut has_direct_file = false;
        let mut child_dirs: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if plain_file(&path) {
                    has_direct_file = true;
                } else if plain_dir(&path) {
                    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
                    if !skipped_folder_name(name) {
                        child_dirs.push(path);
                    }
                }
            }
        }
        child_dirs.sort();
        if has_direct_file {
            candidates.push((root.clone(), true));
        }
        // A package folder such as `<MyDlc>/Content/...` has no direct files;
        // name the package after the configured folder, not `Content`.
        if child_dirs.len() == 1
            && child_dirs[0]
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("content"))
            && (manifest_path(&child_dirs[0]).is_some() || dir_contains_files(&child_dirs[0], 0))
        {
            candidates.push((root.clone(), true));
            continue;
        }
        for child in child_dirs {
            budget = budget.saturating_sub(1);
            if budget == 0 {
                break;
            }
            if manifest_path(&child).is_some() {
                candidates.push((child.clone(), true));
            } else if dir_contains_files(&child, 0) {
                collect_manifest_dirs(&child, 1, &mut budget, &mut candidates);
                let had_manifest = candidates.iter().any(|(path, _)| path == &child);
                if !had_manifest {
                    candidates.push((child, true));
                }
            }
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut addons: Vec<AddonPackage> = Vec::new();
    for (dir, explicit) in candidates {
        let Some(addon) = addon_from_dir(
            &dir,
            game_dir,
            base_manifest,
            base_manifest_path.as_deref(),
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

/// A parsed XML element with its case-folded local path, attributes and
/// direct text. Interior processing instructions, comments and declarations
/// are ignored.
struct XmlElement {
    path: String,
    local_name: String,
    attrs: Vec<(String, String)>,
    text: String,
}

fn decode_xml_entities(value: &str) -> String {
    if !value.contains('&') {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(semi) = after.find(';') else {
            out.push_str(after);
            return out;
        };
        let entity = &after[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            text if text.starts_with("#x") || text.starts_with("#X") => {
                u32::from_str_radix(&text[2..], 16).ok().and_then(char::from_u32)
            }
            text if text.starts_with('#') => {
                text[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

fn find_tag_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut quote = None;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'\'' || b == b'"' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_xml_elements(text: &str) -> Vec<XmlElement> {
    let mut out: Vec<XmlElement> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let before = &rest[..open];
        if !before.is_empty()
            && let Some(&idx) = stack.last()
        {
            out[idx].text.push_str(&decode_xml_entities(before));
        }
        rest = &rest[open..];
        if rest.starts_with("<!--") {
            if let Some(end) = rest.find("-->") {
                rest = &rest[end + 3..];
            } else {
                break;
            }
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            if let Some(end) = rest.find("]]>") {
                if let Some(&idx) = stack.last() {
                    out[idx].text.push_str(&rest[9..end]);
                }
                rest = &rest[end + 3..];
            } else {
                break;
            }
            continue;
        }
        if rest.starts_with("<?") {
            if let Some(end) = rest.find("?>") {
                rest = &rest[end + 2..];
            } else {
                break;
            }
            continue;
        }
        if rest.starts_with("<!") {
            if let Some(end) = rest.find('>') {
                rest = &rest[end + 1..];
            } else {
                break;
            }
            continue;
        }
        let Some(end) = find_tag_end(rest, 1) else {
            break;
        };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let trimmed = tag.trim();
        if let Some(name) = trimmed.strip_prefix('/') {
            let _ = name;
            stack.pop();
            continue;
        }
        let self_closing = trimmed.ends_with('/');
        let body = trimmed.strip_suffix('/').unwrap_or(trimmed).trim();
        if body.is_empty() {
            continue;
        }
        let name_end = body
            .find(|ch: char| ch.is_whitespace())
            .unwrap_or(body.len());
        let tag_name = &body[..name_end];
        let attrs_text = &body[name_end..];
        let local_name = tag_name.rsplit(':').next().unwrap_or(tag_name);
        let parent_path = stack
            .last()
            .map(|&idx| out[idx].path.clone())
            .unwrap_or_default();
        let local_path = local_name.to_ascii_lowercase();
        let path = if parent_path.is_empty() {
            local_path.clone()
        } else {
            format!("{parent_path}/{local_path}")
        };
        let attrs = parse_attrs(attrs_text);
        let idx = out.len();
        out.push(XmlElement {
            path,
            local_name: local_name.to_owned(),
            attrs,
            text: String::new(),
        });
        if !self_closing {
            stack.push(idx);
        }
    }
    if let Some(&idx) = stack.last() {
        // Any trailing text after the final tag is attached by the loop's
        // before-text path; this is only a defensive no-op.
        let _ = &mut out[idx];
    }
    out
}

fn parse_attrs(text: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = &text[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if key.is_empty() {
            i += 1;
            continue;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            attrs.push((key.to_owned(), String::new()));
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            attrs.push((key.to_owned(), String::new()));
            break;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let value = decode_xml_entities(&text[val_start..i]);
            i = (i + 1).min(bytes.len());
            attrs.push((key.to_owned(), value));
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            attrs.push((key.to_owned(), decode_xml_entities(&text[val_start..i])));
        }
    }
    attrs
}

/// Added on top of the existing per-DLL import info: a summary of the
/// console APIs a title's PE import table asks for. The runtime logs this
/// for every user-supplied game, and the general profile uses it to select
/// graceful GDK/WinRT/input/audio fallbacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportProfile {
    pub modules: Vec<String>,
    pub xgameruntime: bool,
    pub xcurl: bool,
    pub xuser: bool,
    pub xstore: bool,
    pub xgamesave: bool,
    pub xpackage: bool,
    pub winrt_gaming: bool,
    pub winrt_system: bool,
    pub winrt_foundation: bool,
    pub winrt_core: bool,
    pub gameinput: bool,
    pub xinput: bool,
    pub audio_xma: bool,
    pub audio_opus: bool,
    pub audio_dsp: bool,
    pub audio_xaudio2: bool,
    pub audio_pcm: bool,
    pub d3d12: bool,
}

impl ImportProfile {
    /// Classifies the modules (DLL name plus imported symbol names) parsed
    /// from the PE import and delay-import tables.
    pub fn classify(modules: &[(String, Vec<String>)]) -> Self {
        let mut profile = Self::default();
        for (dll, symbols) in modules {
            let lower = dll.to_ascii_lowercase();
            if !profile.modules.iter().any(|existing| existing == &lower) {
                profile.modules.push(lower.clone());
            }
            let is = |prefix: &str| lower == prefix || lower.starts_with(prefix);
            if lower == "xgameruntime.dll" || lower == "xgameruntime" {
                profile.xgameruntime = true;
            }
            if lower == "xcurl.dll" || lower == "xcurl" || is("xcurl") {
                profile.xcurl = true;
            }
            if lower == "xuser.dll" {
                profile.xuser = true;
            }
            if lower == "xstore.dll" {
                profile.xstore = true;
            }
            if lower == "xgamesave.dll" {
                profile.xgamesave = true;
            }
            if lower == "xpackage.dll" {
                profile.xpackage = true;
            }
            if lower.starts_with("windows.gaming.") {
                profile.winrt_gaming = true;
            }
            if lower.starts_with("windows.system.") {
                profile.winrt_system = true;
            }
            if lower.starts_with("windows.foundation.") {
                profile.winrt_foundation = true;
            }
            if lower.starts_with("api-ms-win-core-winrt-")
                || lower == "combase.dll"
                || lower == "windows.globalization.dll"
            {
                profile.winrt_core = true;
            }
            if lower.starts_with("gameinput") {
                profile.gameinput = true;
            }
            if lower.starts_with("xinput") {
                profile.xinput = true;
            }
            if lower == "acphal.dll" {
                profile.audio_xma = true;
            }
            if lower == "xapu.dll" {
                profile.audio_opus = true;
            }
            if lower == "chad.dll" {
                profile.audio_dsp = true;
            }
            if lower.starts_with("xaudio2") {
                profile.audio_xaudio2 = true;
                profile.audio_pcm = true;
            }
            if lower == "mfplat.dll" || lower == "mfreadwrite.dll" {
                profile.audio_pcm = true;
            }
            if lower.starts_with("d3d12") || lower == "dxgi.dll" {
                profile.d3d12 = true;
            }
            // Some manifests/titles name console audio symbols indirectly;
            // keep symbols available for future classification without
            // changing the boolean summary.
            let _ = symbols;
        }
        profile
    }

    pub fn summary(&self) -> String {
        let yes = |v: bool| if v { "yes" } else { "no" };
        let mut winrt = Vec::new();
        if self.winrt_gaming {
            winrt.push("gaming");
        }
        if self.winrt_system {
            winrt.push("system");
        }
        if self.winrt_foundation {
            winrt.push("foundation");
        }
        if self.winrt_core {
            winrt.push("core");
        }
        let winrt = if winrt.is_empty() {
            "no".to_owned()
        } else {
            winrt.join(",")
        };
        let mut input = Vec::new();
        if self.gameinput {
            input.push("gameinput");
        }
        if self.xinput {
            input.push("xinput");
        }
        let input = if input.is_empty() {
            "no".to_owned()
        } else {
            input.join(",")
        };
        let mut audio = Vec::new();
        if self.audio_xma {
            audio.push("xma2");
        }
        if self.audio_opus {
            audio.push("opus");
        }
        if self.audio_dsp {
            audio.push("dsp");
        }
        if self.audio_xaudio2 {
            audio.push("xaudio2");
        }
        if self.audio_pcm {
            audio.push("pcm");
        }
        let audio = if audio.is_empty() {
            "no".to_owned()
        } else {
            audio.join(",")
        };
        format!(
            "xgameruntime={} xcurl={} xuser={} xstore={} xgamesave={} xpackage={} winrt={} input={} audio={} d3d12={}",
            yes(self.xgameruntime),
            yes(self.xcurl),
            yes(self.xuser),
            yes(self.xstore),
            yes(self.xgamesave),
            yes(self.xpackage),
            winrt,
            input,
            audio,
            yes(self.d3d12),
        )
    }
}

/// A compact SHA-256 implementation so title scoping needs no extra crate.
/// Output is lower-case hexadecimal, matching launcher `sha2` hashes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = sha256_bytes(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    Ok(sha256_hex(&std::fs::read(path)?))
}

pub fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((bytes.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(bytes);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).take(16).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_and_zero_keep_the_legacy_layout() {
        let data = Path::new("data");
        assert_eq!(title_root(data, PRIMARY_TITLE_ID), data.join("7952987A"));
        assert_eq!(title_root(data, 0), data.join("00000000"));
        assert_eq!(storage_dir(data, PRIMARY_TITLE_ID), data.join("7952987A/storage"));
        assert_eq!(temp_dir(data, PRIMARY_TITLE_ID), data.join("7952987A/temp"));
        assert_eq!(storage_subdir(PRIMARY_TITLE_ID), "7952987A/storage");
        assert_eq!(temp_subdir(PRIMARY_TITLE_ID), "7952987A/temp");
    }

    #[test]
    fn other_titles_use_the_titles_subdirectory() {
        let data = Path::new("data");
        assert_eq!(title_root(data, 0x1234_ABCD), data.join("titles/1234ABCD"));
        assert_eq!(
            storage_dir(data, 0x1234_ABCD),
            data.join("titles/1234ABCD/storage")
        );
        assert_eq!(extension_root(data, "1234ABCD"), data.join("titles/1234ABCD"));
        assert_eq!(storage_subdir(0x1234_ABCD), "titles/1234ABCD/storage");
        assert_eq!(temp_subdir(0x1234_ABCD), "titles/1234ABCD/temp");
    }

    #[test]
    fn ids_are_eight_hex_digits_and_nonzero() {
        assert_eq!(normalize_id("7952987a").as_deref(), Some("7952987A"));
        assert_eq!(parse_id(" 00000001 "), Some(1));
        assert_eq!(normalize_id("00000000"), None);
        assert_eq!(normalize_id("7952987"), None);
        assert_eq!(normalize_id("7952987Z"), None);
        assert_eq!(parse_id(""), None);
    }

    #[test]
    fn manifest_parses_title_store_and_executables_in_both_spellings() {
        let manifest = GameManifest::parse(
            r#"<?xml version="1.0"?>
            <Game TitleId="1A2B3C4D">
              <StoreId>9ABCDEF01234</StoreId>
              <PersistentLocalStorage><SizeMB>512</SizeMB></PersistentLocalStorage>
              <ShellVisuals DefaultDisplayName="Custom &amp; Game" />
              <ExecutableList>
                <Executable Name="Game.exe" Id="Game" />
                <Executable>Content/Another.exe</Executable>
              </ExecutableList>
            </Game>"#,
        );
        assert_eq!(manifest.title_id, Some(0x1A2B_3C4D));
        assert_eq!(manifest.store_id, "9ABCDEF01234");
        assert_eq!(manifest.storage_mb, Some(512));
        assert_eq!(manifest.storage_bytes(), 512 << 20);
        assert_eq!(manifest.executables, vec!["Game.exe", "Content/Another.exe"]);
        assert_eq!(manifest.display_name.as_deref(), Some("Custom & Game"));

        let text_form = GameManifest::parse(
            "<Game><TitleId> 00ab4321 </TitleId><ExecutableList><Executable Name=\"run.exe\"/></ExecutableList></Game>",
        );
        assert_eq!(text_form.title_id, Some(0x00AB_4321));
        assert_eq!(text_form.executables, vec!["run.exe"]);
    }

    #[test]
    fn manifest_resolves_executables_and_rejects_escapes() {
        let dir = std::env::temp_dir().join(format!(
            "larp-manifest-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(dir.join("Content")).unwrap();
        let manifest_file = dir.join("MicrosoftGame.Config");
        std::fs::write(&manifest_file, "<Game/>").unwrap();
        std::fs::write(dir.join("Content/Game.exe"), b"exe").unwrap();
        let manifest = GameManifest {
            title_id: Some(0x1234_5678),
            store_id: "STORE".into(),
            executables: vec!["../escape.exe".into(), "Game".into()],
            ..Default::default()
        };
        assert_eq!(
            manifest.resolve_executable(&dir, &manifest_file),
            Some(dir.join("Content/Game.exe"))
        );
        assert_eq!(manifest_path(&dir), Some(manifest_file));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn manifest_near_executable_finds_package_manifests_above_binaries() {
        let dir = std::env::temp_dir().join(format!(
            "larp-nested-manifest-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let package = dir.join("Package");
        let binaries = package.join("Binaries/Win64");
        std::fs::create_dir_all(&binaries).unwrap();
        let manifest_file = package.join("MicrosoftGame.Config");
        std::fs::write(
            &manifest_file,
            "<Game><TitleId>1A2B3C4D</TitleId><ExecutableList><Executable Name=\"Game.exe\"/></ExecutableList></Game>",
        )
        .unwrap();
        let exe = binaries.join("Game.exe");
        std::fs::write(&exe, b"exe").unwrap();
        assert_eq!(manifest_near_executable(&exe), Some(manifest_file));

        // A deeper manifest that names a different executable is skipped.
        let other = binaries.join("Other.exe");
        std::fs::write(&other, b"other").unwrap();
        assert_eq!(manifest_near_executable(&other), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn scopes_keep_reference_legacy_and_isolate_general_by_title_and_hash() {
        let cache = Path::new("cache");
        let data = Path::new("data");
        let hash_a = "a".repeat(64);
        let hash_b = "b".repeat(64);
        let reference = TitleScope::for_title_and_hash(PRIMARY_TITLE_ID, &hash_a);
        assert_eq!(reference.profile, RuntimeProfile::Reference);
        assert_eq!(reference.cache_root(cache), cache);
        assert_eq!(reference.data_root(data), data.join("7952987A"));
        let known_without_manifest = TitleScope::for_detected(0, &hash_a, true);
        assert_eq!(known_without_manifest.profile, RuntimeProfile::Reference);
        assert_eq!(known_without_manifest.cache_root(cache), cache);
        assert_eq!(known_without_manifest.data_root(data), data.join("00000000"));

        let general = TitleScope::for_title_and_hash(0x1A2B_3C4D, &hash_a);
        assert_eq!(general.profile, RuntimeProfile::General);
        assert_eq!(
            general.cache_root(cache),
            cache.join("titles/1A2B3C4D").join(&hash_a)
        );
        assert_eq!(
            general.data_root(data),
            data.join("titles/1A2B3C4D").join(&hash_a)
        );
        let other_hash = TitleScope::for_title_and_hash(0x1A2B_3C4D, &hash_b);
        assert_ne!(general.cache_root(cache), other_hash.cache_root(cache));
        assert_ne!(general.data_root(data), other_hash.data_root(data));
    }

    #[test]
    fn legacy_custom_data_is_migrated_without_touching_extensions() {
        let dir = std::env::temp_dir().join(format!(
            "larp-scope-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let base = dir.join("data");
        let legacy = base.join("titles/1A2B3C4D");
        std::fs::create_dir_all(legacy.join("saves")).unwrap();
        std::fs::create_dir_all(legacy.join("mods")).unwrap();
        std::fs::write(legacy.join("saves/slot.bin"), b"save").unwrap();
        std::fs::write(legacy.join("settings.ini"), b"ini").unwrap();
        std::fs::write(legacy.join("mods/mod.dll"), b"mod").unwrap();
        let scope = TitleScope::for_title_and_hash(0x1A2B_3C4D, "c".repeat(64));
        let moved = scope.migrate_legacy_data(&base).unwrap();
        assert!(moved.len() >= 2);
        let scoped = scope.data_root(&base);
        assert_eq!(std::fs::read(scoped.join("saves/slot.bin")).unwrap(), b"save");
        assert_eq!(std::fs::read(scoped.join("settings.ini")).unwrap(), b"ini");
        assert!(legacy.join("mods/mod.dll").is_file());
        // A second run leaves existing scoped data untouched.
        std::fs::write(legacy.join("settings.ini"), b"old-again").unwrap();
        scope.migrate_legacy_data(&base).unwrap();
        assert_eq!(std::fs::read(scoped.join("settings.ini")).unwrap(), b"ini");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sha256_matches_standard_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"The quick brown fox jumps over the lazy dog"),
            "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
        );
    }

    #[test]
    fn import_profile_classifies_gdk_winrt_input_and_audio_modules() {
        let modules = vec![
            ("xgameruntime.dll".to_string(), Vec::new()),
            ("XCurl.dll".to_string(), Vec::new()),
            ("xuser.dll".to_string(), Vec::new()),
            ("xstore.dll".to_string(), Vec::new()),
            ("xgamesave.dll".to_string(), Vec::new()),
            ("xpackage.dll".to_string(), Vec::new()),
            ("Windows.Gaming.Input.dll".to_string(), Vec::new()),
            ("Windows.System.dll".to_string(), Vec::new()),
            ("api-ms-win-core-winrt-l1-1-0.dll".to_string(), Vec::new()),
            ("GameInput.dll".to_string(), Vec::new()),
            ("XInput1_4.dll".to_string(), Vec::new()),
            ("acphal.dll".to_string(), Vec::new()),
            ("xapu.dll".to_string(), Vec::new()),
            ("chad.dll".to_string(), Vec::new()),
            ("XAudio2_8.dll".to_string(), Vec::new()),
            ("d3d12_xs.dll".to_string(), Vec::new()),
        ];
        let profile = ImportProfile::classify(&modules);
        assert!(profile.xgameruntime && profile.xcurl);
        assert!(profile.xuser && profile.xstore && profile.xgamesave && profile.xpackage);
        assert!(profile.winrt_gaming && profile.winrt_system && profile.winrt_core);
        assert!(profile.gameinput && profile.xinput);
        assert!(profile.audio_xma && profile.audio_opus && profile.audio_dsp);
        assert!(profile.audio_xaudio2 && profile.audio_pcm);
        assert!(profile.d3d12);
        let summary = profile.summary();
        assert!(summary.contains("xgameruntime=yes") && summary.contains("xma2,opus"));
    }

    #[test]
    fn manifest_parses_allowed_and_related_products() {
        let manifest = GameManifest::parse(
            r#"<Game><TitleId>1A2B3C4D</TitleId><StoreId>9ABC123DEF45</StoreId>
                <AllowedProducts><AllowedProduct>9BASE0000001</AllowedProduct></AllowedProducts>
                <RelatedProducts><RelatedProduct Id="9REL00000002"/><RelatedProduct>9rel00000003</RelatedProduct></RelatedProducts>
            </Game>"#,
        );
        assert_eq!(manifest.store_id, "9ABC123DEF45");
        assert_eq!(manifest.allowed_products, vec!["9BASE0000001"]);
        assert_eq!(manifest.related_products, vec!["9REL00000002", "9REL00000003"]);
        assert!(manifest.dlc_package);
        assert_eq!(
            manifest.related_store_ids(),
            vec!["9ABC123DEF45", "9BASE0000001", "9REL00000002", "9REL00000003"]
        );
    }

    #[test]
    fn discovers_addons_from_dlc_folders_manifests_and_extra_roots() {
        let dir = std::env::temp_dir().join(format!(
            "larp-addon-scan-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("DLC/SharkPack/Content")).unwrap();
        std::fs::create_dir_all(game.join("Content/Addons/NightRun/Data")).unwrap();
        std::fs::create_dir_all(dir.join("extra/UserPack/Content")).unwrap();
        std::fs::write(game.join("Content/Addons/NightRun/Data/level.bin"), b"data").unwrap();
        std::fs::write(dir.join("extra/UserPack/Content/map.bin"), b"map").unwrap();
        std::fs::write(
            game.join("DLC/SharkPack/MicrosoftGame.Config"),
            r#"<Game><StoreId>9DLC00000001</StoreId><DefaultDisplayName>Shark Pack</DefaultDisplayName><TargetDeviceFamilyForDLC/></Game>"#,
        )
        .unwrap();
        let mut base = GameManifest::parse(
            r#"<Game><TitleId>1A2B3C4D</TitleId><StoreId>9BASE0000001</StoreId><AllowedProducts><AllowedProduct>9DLC00000001</AllowedProduct></AllowedProducts></Game>"#,
        );
        base.title_id = Some(0x1A2B_3C4D);
        let addons = discover_addons(
            &game,
            Some(&base),
            None,
            &[dir.join("extra"), dir.join("missing")],
        );
        let ids: Vec<&str> = addons.iter().map(|addon| addon.id.as_str()).collect();
        assert!(ids.contains(&"9DLC00000001"));
        assert!(ids.iter().any(|id| id.eq_ignore_ascii_case("NIGHTRUN")));
        assert!(ids.iter().any(|id| id.eq_ignore_ascii_case("USERPACK")));
        let shark = addons.iter().find(|addon| addon.id == "9DLC00000001").unwrap();
        assert_eq!(shark.name, "Shark Pack");
        assert!(shark.content_dir.ends_with("SharkPack"));
        assert!(shark.has_manifest);
        let _ = std::fs::remove_dir_all(dir);
    }
}
