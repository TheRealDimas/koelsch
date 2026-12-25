//! Title identity for multi-title library support.
//!
//! The reference title keeps the historical VODKA cache and data layout.
//! Every other title gets its own cache root below `<cache>/titles/<TitleId>`
//! and its own data folder below `<data>/<TitleId>`, so shaders, pipelines,
//! settings and saves cannot collide between different games.

use std::path::{Path, PathBuf};

use crate::Config;
use crate::package::find_title_manifest;

/// Retail TitleId of the reference title.
pub const PRIMARY_TITLE_ID: u32 = 0x7952_987A;
/// Environment variable with the active TitleId when no manifest is present.
pub const TITLE_ID_ENV: &str = "KOELSCH_TITLE_ID";
/// Environment variable that selects the cache root directly.
pub const CACHE_DIR_ENV: &str = "KOELSCH_CACHE_DIR";

/// Names read from a package manifest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManifestInfo {
    pub title_id: Option<u32>,
    pub display_name: Option<String>,
    pub executables: Vec<String>,
}

impl ManifestInfo {
    pub fn title_id_string(&self) -> Option<String> {
        self.title_id.map(format_id)
    }
}

pub fn format_id(id: u32) -> String {
    format!("{id:08X}")
}

/// Parses eight hexadecimal digits. Zero is rejected because it is reserved
/// for a missing manifest.
pub fn parse_id(text: &str) -> Option<u32> {
    let text = text.trim();
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let id = u32::from_str_radix(text, 16).ok()?;
    (id != 0).then_some(id)
}

/// Finds the folder whose manifest describes the title. The chosen game folder
/// is checked first, with its `Content` subfolder. Packaged titles can keep the
/// executable in a nested folder, so an executable below the manifest folder
/// also traces up to two parent folders.
pub fn manifest_root(dir: &Path, exe: Option<&Path>) -> Option<PathBuf> {
    if find_title_manifest(dir).is_some() {
        return Some(dir.to_path_buf());
    }
    let mut current = exe?.parent()?;
    for _ in 0..3 {
        if find_title_manifest(current).is_some() {
            return Some(current.to_path_buf());
        }
        current = current.parent()?;
    }
    None
}

/// Reads title metadata from the package manifest near `dir`.
pub fn manifest_info(dir: &Path) -> ManifestInfo {
    let Some(path) = find_title_manifest(dir) else {
        return ManifestInfo::default();
    };
    let text = std::fs::read_to_string(path).unwrap_or_default();
    parse_manifest(&text)
}

/// Parses the manifest fields KOELSCH needs without depending on a full XML
/// stack. Tags and attributes are matched case-insensitively.
pub fn parse_manifest(text: &str) -> ManifestInfo {
    let mut info = ManifestInfo::default();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let trimmed = tag.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('/')
            || trimmed.starts_with('!')
            || trimmed.starts_with('?')
        {
            continue;
        }
        let self_closing = trimmed.ends_with('/');
        let body = trimmed.trim_end_matches('/').trim();
        let mut parts = body.splitn(2, char::is_whitespace);
        let name = parts.next().unwrap_or("").to_ascii_lowercase();
        let local = name.rsplit(':').next().unwrap_or("").to_string();
        let attrs = parts.next().unwrap_or("");
        let child = !self_closing
            && matches!(
                local.as_str(),
                "titleid"
                    | "title_id"
                    | "title-id"
                    | "defaultdisplayname"
                    | "executable"
                    | "executablepath"
            );
        let value = if self_closing {
            String::new()
        } else if child {
            let stop = rest.find('<').unwrap_or(rest.len());
            let value = decode_entities(rest[..stop].trim());
            rest = &rest[stop..];
            // Skip the matching closing tag.
            if rest.starts_with("</")
                && let Some(close) = rest.find('>')
            {
                rest = &rest[close + 1..];
            }
            value
        } else {
            String::new()
        };
        match local.as_str() {
            "titleid" | "title_id" | "title-id" => {
                if info.title_id.is_none() {
                    let raw = if value.is_empty() { attr(attrs, &["value"]) } else { value };
                    info.title_id = parse_id(&raw);
                }
            }
            "defaultdisplayname" => {
                let raw = if value.is_empty() { attr(attrs, &["value", "name"]) } else { value };
                let text: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                if info.display_name.is_none()
                    && !text.is_empty()
                    && !text.to_ascii_lowercase().starts_with("ms-resource:")
                {
                    info.display_name = Some(text.chars().take(80).collect());
                }
            }
            "executable" | "executablepath" | "executable_path" => {
                let raw = if value.is_empty() {
                    attr(attrs, &["path", "value", "name"])
                } else {
                    value
                };
                push_executable(&mut info.executables, &raw);
            }
            "identity" => {
                if info.title_id.is_none() {
                    let raw = attr(attrs, &["titleid", "title_id", "title-id"]);
                    info.title_id = parse_id(&raw);
                }
            }
            _ => {
                let raw = attr(attrs, &["executable", "executablepath"]);
                if !raw.is_empty() {
                    push_executable(&mut info.executables, &raw);
                }
            }
        }
    }
    info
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
    if !list.iter().any(|existing| existing.eq_ignore_ascii_case(&normalized)) {
        list.push(normalized);
    }
}

fn attr(attrs: &str, names: &[&str]) -> String {
    for key in names {
        let lower = attrs.to_ascii_lowercase();
        let needle = format!("{key}=");
        let mut from = 0;
        while let Some(pos) = lower[from..].find(&needle) {
            let index = from + pos;
            let boundary = index == 0
                || attrs[..index]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace);
            from = index + needle.len();
            if !boundary {
                continue;
            }
            let tail = attrs[from..].trim_start();
            if let Some(quote) = tail.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let tail = &tail[quote.len_utf8()..];
                if let Some(end) = tail.find(quote) {
                    return decode_entities(&tail[..end]);
                }
            } else {
                let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
                return decode_entities(&tail[..end]);
            }
        }
    }
    String::new()
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn is_launcher_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("koelsch")
        || lower.starts_with("larp")
        || lower.starts_with("vodka")
        || lower.starts_with("unins")
}

/// Finds the game executable for a folder: the manifest's executable first,
/// then the reference executable, then any other .exe that is not a launcher
/// or runtime binary.
pub fn find_executable(dir: &Path) -> Option<PathBuf> {
    let info = manifest_info(dir);
    for name in &info.executables {
        let path = dir.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
        if path.is_file() {
            return Some(path);
        }
        if let Some(file) = Path::new(name).file_name() {
            let direct = dir.join(file);
            if direct.is_file() {
                return Some(direct);
            }
        }
    }
    let reference = dir.join("game_scarlett_master.exe");
    if reference.is_file() {
        return Some(reference);
    }
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(dir)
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
    candidates.sort();
    candidates.into_iter().next()
}

/// Which storage profile a title uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeProfile {
    /// The reference title keeps the specialized path and VODKA layout.
    Reference,
    /// Any other title uses isolated library cache folders.
    General,
}

impl RuntimeProfile {
    pub fn for_title_id(id: u32) -> Self {
        if id == PRIMARY_TITLE_ID {
            Self::Reference
        } else {
            Self::General
        }
    }
}

/// Detected title identity and its scoped cache root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleScope {
    pub title_id: u32,
    pub profile: RuntimeProfile,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl TitleScope {
    pub fn for_config(cfg: &Config, exe: Option<&Path>, dir: Option<&Path>) -> Self {
        Self::for_config_known(cfg, exe, dir, None)
    }

    /// Like [`Self::for_config`], with a TitleId identified from the executable
    /// image when no manifest supplies one.
    pub fn for_config_known(
        cfg: &Config,
        exe: Option<&Path>,
        dir: Option<&Path>,
        known_title_id: Option<u32>,
    ) -> Self {
        let folder = dir.or_else(|| exe.and_then(Path::parent));
        let root = folder.and_then(|folder| manifest_root(folder, exe));
        let info = root.as_deref().map(manifest_info).unwrap_or_default();
        let explicit = std::env::var(TITLE_ID_ENV)
            .ok()
            .and_then(|value| parse_id(&value));
        // The given executable is the title's own file. Only a folder lookup
        // has to discover which file inside it is the game.
        let executable = exe
            .map(Path::to_path_buf)
            .or_else(|| folder.and_then(find_executable));
        let reference_name = executable
            .as_deref()
            .and_then(Path::file_name)
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("game_scarlett_master.exe"));
        let title_id = info
            .title_id
            .or_else(|| known_title_id.filter(|id| *id != 0))
            .or_else(|| reference_name.then_some(PRIMARY_TITLE_ID))
            .or(explicit)
            .unwrap_or(0);
        let profile = RuntimeProfile::for_title_id(title_id);
        let cache_dir = match profile {
            RuntimeProfile::Reference => cfg.cache_dir.clone(),
            RuntimeProfile::General => cfg
                .cache_dir
                .join("titles")
                .join(format_id(title_id)),
        };
        // The runtime already writes below `<data>/<TitleId>`.
        let data_dir = cfg.data_dir.clone();
        Self {
            title_id,
            profile,
            cache_dir,
            data_dir,
        }
    }

    /// Applies the scoped roots to the runtime configuration. The data root
    /// stays shared because the runtime already writes below `<data>/<TitleId>`.
    pub fn apply(&self, cfg: &mut Config) {
        cfg.cache_dir = self.cache_dir.clone();
        cfg.data_dir = self.data_dir.clone();
    }
}

/// Resolves the game executable and folder from preparation paths.
/// A file path supplies both, a folder supplies its detected executable and
/// itself, and multiple or missing paths use `game_dir`.
pub fn game_paths(
    paths: &[PathBuf],
    game_dir: Option<&Path>,
) -> (Option<PathBuf>, Option<PathBuf>) {
    let (preferred, dir) = match paths {
        [path] if path.is_file() => (Some(path.clone()), path.parent().map(Path::to_path_buf)),
        [path] if path.is_dir() => (None, Some(path.clone())),
        _ => (None, game_dir.map(Path::to_path_buf)),
    };
    let dir = dir.or_else(|| {
        preferred
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    });
    let exe = preferred.or_else(|| dir.as_deref().and_then(find_executable));
    (exe, dir)
}

/// Convenience for commands that resolve paths before loading a full config.
pub fn detect_title_for_paths(paths: &[PathBuf], game_dir: Option<&Path>) -> Option<PathBuf> {
    let (exe, dir) = game_paths(paths, game_dir);
    let scope = TitleScope::for_config(&Config::default(), exe.as_deref(), dir.as_deref());
    Some(scope.cache_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_parses_title_id_name_and_executable_attributes() {
        let info = parse_manifest(
            r#"<Game><Identity TitleId="00ab4321" /><DefaultDisplayName>My Title</DefaultDisplayName>
            <ExecutableList><Executable Name="Bin\\Game.exe" /></ExecutableList></Game>"#,
        );
        assert_eq!(info.title_id, Some(0x00AB_4321));
        assert_eq!(info.display_name.as_deref(), Some("My Title"));
        assert_eq!(info.executables, vec!["Bin/Game.exe"]);
    }

    #[test]
    fn manifest_parses_child_tags() {
        let info = parse_manifest(
            "<Game><TitleId>7952987A</TitleId><Executable>Game.exe</Executable></Game>",
        );
        assert_eq!(info.title_id, Some(PRIMARY_TITLE_ID));
        assert_eq!(info.executables, vec!["Game.exe"]);
    }

    #[test]
    fn custom_titles_receive_their_own_cache_folder() {
        let cfg = Config {
            cache_dir: PathBuf::from("/cache"),
            data_dir: PathBuf::from("/data"),
            ..Default::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("MicrosoftGame.Config"),
            "<Game><TitleId>00AB4321</TitleId></Game>",
        )
        .unwrap();
        std::fs::write(tmp.path().join("Game.exe"), b"MZ").unwrap();
        let scope = TitleScope::for_config(&cfg, Some(&tmp.path().join("Game.exe")), Some(tmp.path()));
        assert_eq!(scope.title_id, 0x00AB_4321);
        assert_eq!(scope.profile, RuntimeProfile::General);
        assert_eq!(scope.cache_dir, Path::new("/cache/titles/00AB4321"));
        assert_eq!(scope.data_dir, Path::new("/data"));
    }

    #[test]
    fn nested_executable_uses_the_package_manifest_and_cache_folder() {
        let cfg = Config {
            cache_dir: PathBuf::from("/cache"),
            data_dir: PathBuf::from("/data"),
            ..Default::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("Content")).unwrap();
        std::fs::write(
            tmp.path().join("Content/MicrosoftGame.Config"),
            r#"<Game><Identity TitleId="00AB4321"/><ExecutableList><Executable Name="Bin/Game.exe"/></ExecutableList></Game>"#,
        )
        .unwrap();
        std::fs::create_dir_all(tmp.path().join("Bin")).unwrap();
        let exe = tmp.path().join("Bin/Game.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let scope = TitleScope::for_config(&cfg, Some(&exe), exe.parent());
        assert_eq!(scope.title_id, 0x00AB_4321);
        assert_eq!(scope.profile, RuntimeProfile::General);
        assert_eq!(scope.cache_dir, Path::new("/cache/titles/00AB4321"));
        assert_eq!(
            manifest_root(tmp.path(), Some(&exe)),
            Some(tmp.path().to_path_buf())
        );
    }

    #[test]
    fn manifest_lookup_ignores_name_case_on_case_sensitive_filesystems() {
        let tmp = tempfile::tempdir().unwrap();
        let content = tmp.path().join("Content");
        std::fs::create_dir_all(&content).unwrap();
        std::fs::write(
            content.join("microsoftgame.CONFIG"),
            "<Game><Identity TitleId=\"00AB4321\"/></Game>",
        )
        .unwrap();
        assert_eq!(manifest_info(tmp.path()).title_id, Some(0x00AB_4321));
        assert_eq!(manifest_root(tmp.path(), None), Some(tmp.path().to_path_buf()));
    }

    #[test]
    fn known_reference_build_keeps_the_reference_cache_without_a_manifest() {
        let cfg = Config {
            cache_dir: PathBuf::from("/cache"),
            data_dir: PathBuf::from("/data"),
            ..Default::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("renamed.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let scope = TitleScope::for_config_known(
            &cfg,
            Some(&exe),
            Some(tmp.path()),
            Some(PRIMARY_TITLE_ID),
        );
        assert_eq!(scope.title_id, PRIMARY_TITLE_ID);
        assert_eq!(scope.profile, RuntimeProfile::Reference);
        assert_eq!(scope.cache_dir, Path::new("/cache"));
    }

    #[test]
    fn reference_title_keeps_the_original_cache() {
        let cfg = Config {
            cache_dir: PathBuf::from("/cache"),
            data_dir: PathBuf::from("/data"),
            ..Default::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("MicrosoftGame.Config"),
            "<Game><TitleId>7952987A</TitleId></Game>",
        )
        .unwrap();
        std::fs::write(tmp.path().join("game_scarlett_master.exe"), b"MZ").unwrap();
        let scope = TitleScope::for_config(&cfg, None, Some(tmp.path()));
        assert_eq!(scope.profile, RuntimeProfile::Reference);
        assert_eq!(scope.cache_dir, Path::new("/cache"));
        assert_eq!(scope.data_dir, Path::new("/data"));
    }
}
