//! The single KOELSCH_HOME directory root: portable installs keep their
//! folders beside the launcher, every other install keeps them together
//! under `%LOCALAPPDATA%\KOELSCH`. Legacy VODKA folders are copied here
//! once and are never written to again.

use std::{
    collections::HashSet,
    env, fs,
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use serde::Serialize;

use crate::config::Config;

pub(crate) const HOME_ENV: &str = "KOELSCH_HOME";
pub(crate) const CACHE_ENV: &str = "KOELSCH_CACHE_DIR";
pub(crate) const DATA_ENV: &str = "KOELSCH_DATA_DIR";
pub(crate) const RUNTIMES_ENV: &str = "KOELSCH_RUNTIMES_DIR";

fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub(crate) fn default_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        return env_path("LOCALAPPDATA").map(|dir| dir.join("KOELSCH"));
    }
    #[cfg(target_os = "linux")]
    {
        let env = crate::platform::Environment::capture();
        return env
            .xdg("XDG_DATA_HOME", ".local/share")
            .ok()
            .map(|dir| dir.join("koelsch"));
    }
    #[allow(unreachable_code)]
    None
}

/// Resolve the canonical KOELSCH_HOME root for this launch.
pub(crate) fn resolve_root(launcher_exe: &Path, fallback: impl FnOnce() -> Result<PathBuf>) -> Result<PathBuf> {
    if let Some(root) = env_path(HOME_ENV) {
        return Ok(root);
    }
    if let Some(dir) = launcher_exe.parent()
        && crate::portable_directory(dir)
    {
        return Ok(dir.to_owned());
    }
    if let Some(root) = default_root() {
        return Ok(root);
    }
    fallback()
}

/// Root that owns `config` for an already-loaded settings object.
pub(crate) fn root_from_config(config: &Config) -> PathBuf {
    if let Some(root) = env_path(HOME_ENV) {
        return root;
    }
    let cache = &config.paths.cache_dir;
    let data = &config.paths.data_dir;
    if let (Some(cache_parent), Some(data_parent)) = (cache.parent(), data.parent())
        && cache_parent == data_parent
        && cache.file_name().is_some_and(|n| n.eq_ignore_ascii_case("cache"))
        && data.file_name().is_some_and(|n| n.eq_ignore_ascii_case("data"))
    {
        return cache_parent.to_owned();
    }
    // A custom cache or data path must not move KOELSCH_HOME. Prefer a
    // conventional data/cache parent, then the install folder above
    // runtimes/koelsch.exe or bin/koelsch.exe.
    if data.file_name().is_some_and(|n| n.eq_ignore_ascii_case("data"))
        && let Some(parent) = data.parent()
    {
        return parent.to_owned();
    }
    if cache.file_name().is_some_and(|n| n.eq_ignore_ascii_case("cache"))
        && let Some(parent) = cache.parent()
    {
        return parent.to_owned();
    }
    let exe_dir = config.paths.larp_exe.parent();
    if let Some(dir) = exe_dir {
        if dir
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("runtimes") || n.eq_ignore_ascii_case("bin"))
            && let Some(parent) = dir.parent()
        {
            return parent.to_owned();
        }
        return dir.to_owned();
    }
    cache.parent().or_else(|| data.parent()).unwrap_or(Path::new("")).to_owned()
}

pub(crate) fn runtimes_dir(root: &Path) -> PathBuf {
    env_path(RUNTIMES_ENV)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| root.join("runtimes"))
}

pub(crate) fn is_portable(root: &Path) -> bool {
    if default_root().is_some_and(|default| default == root) {
        return false;
    }
    root.join("portable.txt").is_file()
        || root.join("koelsch-portable.txt").is_file()
        || root.join("vodka-portable.txt").is_file()
        || root.join("launcher-config.json").is_file()
        || root.join("data").is_dir()
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCounts {
    pub dxil: u64,
    pub bin: u64,
    pub dstorage_entries: u64,
    pub dstorage_bytes: u64,
    pub pso_blobs: u64,
    pub shader_replace_dxil: u64,
    pub cache_dxil: u64,
    pub cache_files: u64,
    pub shader_replace_files: u64,
    pub runtime_files: u64,
    pub mod_files: u64,
    pub total_files: u64,
    pub cache_bytes: u64,
    pub translated_shaders: u64,
    pub pipeline_records: u64,
    pub core_textures: u64,
    pub detailed_textures: u64,
    pub complete_textures: u64,
    pub texture_categories: [u64; 5],
    pub texture_cache_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeTree {
    pub root: PathBuf,
    pub portable: bool,
    pub cache: PathBuf,
    pub shaders: PathBuf,
    pub textures: PathBuf,
    pub pipelines: PathBuf,
    pub data: PathBuf,
    pub saves: PathBuf,
    pub runtimes: PathBuf,
    pub shader_replace: PathBuf,
    pub mods: PathBuf,
    pub crashes: PathBuf,
    pub benchmarks: PathBuf,
    pub counts: ScanCounts,
}

fn is_component(path: &Path, name: &str) -> bool {
    path.components().any(|part| {
        part.as_os_str()
            .to_str()
            .is_some_and(|value| value.eq_ignore_ascii_case(name))
    })
}

fn extension_is(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(ext))
}

/// Recursively visits every file below `dir`. Directory links are followed
/// once by canonical path, so a junction into a legacy cache is counted
/// without looping.
pub(crate) fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    fn visit(dir: &Path, depth: usize, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
        if depth > 48 {
            return;
        }
        let key = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
        if !seen.insert(key) {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                visit(&path, depth + 1, seen, out);
            } else if meta.is_file() {
                out.push(path);
            }
        }
    }
    let mut seen = HashSet::new();
    visit(dir, 0, &mut seen, out);
}

pub(crate) fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_files(dir, &mut out);
    out
}

const DSTORAGE_MAGIC: &[u8; 16] = b"larp dstorage\0\0\0";
const DSTORAGE_RECORD: usize = 72;
const DSTORAGE_KEY: usize = 48;
const DSTORAGE_DATA_HEAD: usize = 4 + 4 + DSTORAGE_KEY;

fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            let mut crc = i as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
            }
            *slot = crc;
        }
        table
    });
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc = table[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

#[cfg(test)]
#[test]
fn crc32_matches_known_vector() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}

fn ascii_hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn shader_entry_name(name: &str, stem_len: usize) -> bool {
    ascii_hex(name, stem_len)
        || name
            .strip_suffix(".dxil")
            .is_some_and(|stem| ascii_hex(stem, stem_len))
}

fn shader_cache_entries(dir: &Path) -> u64 {
    let Ok(shards) = fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0u64;
    for shard in shards.flatten() {
        let name = shard.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(kind) = shard.file_type() else { continue };
        if !kind.is_dir() {
            if kind.is_file() && shader_entry_name(name, 64) {
                count = count.saturating_add(1);
            }
            continue;
        }
        if !ascii_hex(name, 2) {
            continue;
        }
        let Ok(files) = fs::read_dir(shard.path()) else {
            continue;
        };
        for file in files.flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str() else { continue };
            if shader_entry_name(name, 62) && file.file_type().is_ok_and(|kind| kind.is_file()) {
                count = count.saturating_add(1);
            }
        }
    }
    count
}

fn skip_exact(reader: &mut impl Read, mut len: u64) -> bool {
    let mut buf = [0u8; 8192];
    while len > 0 {
        let take = len.min(buf.len() as u64) as usize;
        if reader.read_exact(&mut buf[..take]).is_err() {
            return false;
        }
        len -= take as u64;
    }
    true
}

/// Validates one length-prefixed created record without holding its body in
/// memory, so a large creation log cannot stall startup or exhaust the heap.
fn valid_created_record(reader: &mut impl Read, size: u64) -> bool {
    if size == 0 {
        return false;
    }
    let mut first = [0u8; 1];
    if reader.read_exact(&mut first).is_err() {
        return false;
    }
    let shader_count = usize::from(first[0]);
    let shader_bytes = (shader_count as u64).saturating_mul(9);
    if 1 + shader_bytes + 1 > size {
        return false;
    }
    let mut header = [0u8; 9];
    for _ in 0..shader_count {
        if reader.read_exact(&mut header).is_err() || header[0] > 7 {
            return false;
        }
    }
    let mut state = [0u8; 1];
    if reader.read_exact(&mut state).is_err() {
        return false;
    }
    let mut consumed = 1 + shader_bytes + 1;
    if state[0] == 0 {
        return skip_exact(reader, size - consumed);
    }
    while consumed < size {
        if size - consumed < 8 {
            return false;
        }
        let mut head = [0u8; 8];
        if reader.read_exact(&mut head).is_err() {
            return false;
        }
        consumed += 8;
        let len = u64::from(u32::from_le_bytes(head[4..8].try_into().unwrap_or_default()));
        if len > size - consumed {
            return false;
        }
        if !skip_exact(reader, len) {
            return false;
        }
        consumed += len;
    }
    true
}

fn warm_manifest_entries(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut best = 0u64;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with("warm-manifest-v2-") || !name.ends_with(".bin") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        if len < 72 || (len - 72) % 32 != 0 {
            continue;
        }
        let Ok(mut file) = fs::File::open(entry.path()) else { continue };
        let mut magic = [0u8; 8];
        if file.read_exact(&mut magic).is_ok() && &magic == b"VICMAN02" {
            best = best.max((len - 72) / 32);
        }
    }
    best
}

fn created_pipeline_records(path: &Path) -> u64 {
    let Ok(file) = fs::File::open(path) else {
        return 0;
    };
    let Ok(meta) = file.metadata() else {
        return 0;
    };
    let len = meta.len();
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut magic = [0u8; 8];
    if reader.read_exact(&mut magic).is_err() || &magic != b"VICPSOS1" {
        return 0;
    }
    let mut at = 8u64;
    let mut count = 0u64;
    let mut header = [0u8; 4];
    while at + 4 <= len {
        if reader.read_exact(&mut header).is_err() {
            break;
        }
        at += 4;
        let size = u64::from(u32::from_le_bytes(header));
        if size > len - at {
            break;
        }
        if !valid_created_record(&mut reader, size) {
            break;
        }
        at += size;
        count = count.saturating_add(1);
    }
    count
}

fn pipeline_records(cache: &Path) -> u64 {
    let pipelines = cache.join("pipelines");
    let count = created_pipeline_records(&pipelines.join("created-pipelines.bin"));
    if count > 0 { count } else { warm_manifest_entries(&pipelines) }
}

fn category_index(name: &str) -> usize {
    let lower = name.to_ascii_lowercase();
    let parts: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    let has = |needles: &[&str]| {
        parts.iter().any(|token| {
            needles.iter().any(|needle| {
                token == needle
                    || token.strip_suffix('s') == Some(*needle)
                    || (needle.len() >= 5 && token.contains(needle))
            })
        })
    };
    if has(&[
        "npc", "peds", "ped", "pedestrian", "character", "char", "face", "head", "hair", "cloth",
        "outfit", "skin", "actor", "crowd", "wardrobe", "male", "female",
    ]) {
        2
    } else if has(&[
        "water", "ocean", "river", "sea", "wave", "caustic", "foam", "reflection", "reflect", "wet",
        "fx", "vfx", "particle", "smoke", "fire",
    ]) {
        4
    } else if has(&[
        "vehicle", "veh", "car", "truck", "van", "bike", "motor", "wheel", "traffic", "license",
    ]) {
        1
    } else if has(&[
        "interior", "building", "decal", "trim", "facade", "wall", "floor", "ceiling", "door", "window",
        "room", "shop", "apartment", "district", "prop", "detail", "roughness", "normal", "ornament",
        "molding", "brick", "concrete", "tile", "interiors",
    ]) {
        3
    } else {
        0
    }
}

fn category_key_index(key: &str) -> usize {
    match key {
        "roads-world" | "roads" | "sidewalks" | "foliage" | "sky" => 0,
        "vehicles" | "traffic-vehicles" | "vehicle" | "traffic" => 1,
        "npcs-characters" | "npcs" | "characters" | "peds" => 2,
        "interiors-buildings" | "interiors" | "buildings" | "shared-city-materials" => 3,
        "water-fx" | "water" => 4,
        _ => category_index(key),
    }
}

/// Valid unique decoded records in `cache/dstorage`. Reads only index files and
/// their data-file sizes: it never seeks through the multi-gigabyte data files,
/// so startup stays fast. Plain-zlib segment pairs (`zlib-*.idx` / `.dat`)
/// count beside the base pair.
fn dstorage_counts(cache: &Path) -> (u64, u64) {
    let dstorage = cache.join("dstorage");
    let mut pairs = vec![(dstorage.join("index.bin"), dstorage.join("data.bin"))];
    if let Ok(dir) = fs::read_dir(&dstorage) {
        for entry in dir.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(stem) = name.strip_suffix(".idx")
                && stem.starts_with("zlib-")
            {
                pairs.push((
                    dstorage.join(format!("{stem}.idx")),
                    dstorage.join(format!("{stem}.dat")),
                ));
            }
        }
    }
    let mut seen = HashSet::<[u8; DSTORAGE_KEY]>::new();
    let mut entries = 0u64;
    let mut decoded_bytes = 0u64;
    for (index_path, data_path) in pairs {
        let Ok(index) = fs::read(index_path) else {
            continue;
        };
        if index.len() < 48 || &index[..16] != DSTORAGE_MAGIC {
            continue;
        }
        let data_len = fs::metadata(data_path)
            .ok()
            .map(|metadata| metadata.len());
        for record in index[48..].chunks_exact(DSTORAGE_RECORD) {
            let word = |at: usize| u32::from_le_bytes(record[at..at + 4].try_into().unwrap_or_default());
            let own = word(DSTORAGE_RECORD - 4);
            if crc32(&record[..DSTORAGE_RECORD - 4]) != own {
                continue;
            }
            let key: [u8; DSTORAGE_KEY] = record[..DSTORAGE_KEY].try_into().unwrap_or([0u8; DSTORAGE_KEY]);
            let offset = u64::from_le_bytes(record[DSTORAGE_KEY..DSTORAGE_KEY + 8].try_into().unwrap_or_default());
            let path_len = word(DSTORAGE_KEY + 8) as u64;
            let len = word(DSTORAGE_KEY + 12);
            if let Some(data_len) = data_len {
                let record_len = (DSTORAGE_DATA_HEAD as u64)
                    .saturating_add(path_len)
                    .saturating_add(u64::from(len));
                if offset < 48 || offset.saturating_add(record_len) > data_len {
                    continue;
                }
            }
            if !seen.insert(key) {
                continue;
            }
            entries = entries.saturating_add(1);
            decoded_bytes = decoded_bytes.saturating_add(u64::from(len));
        }
    }
    (entries, decoded_bytes)
}

fn core_texture_counts(cache: &Path) -> (u64, u64, [u64; 5]) {
    let empty = (0, 0, [0u64; 5]);
    let Ok(bytes) = fs::read(cache.join("textures/core-textures-v1.json")) else {
        return empty;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return empty;
    };
    let mut categories = [0u64; 5];
    let mut entries = 0u64;
    let mut bytes_total = 0u64;
    if let Some(list) = value.get("entries").and_then(|value| value.as_array()) {
        entries = list.len() as u64;
        for entry in list {
            bytes_total = bytes_total.saturating_add(entry.get("bytes").and_then(|value| value.as_u64()).unwrap_or(0));
            let key = entry.get("category").and_then(|value| value.as_str()).unwrap_or("");
            let slot = category_key_index(key);
            categories[slot] = categories[slot].saturating_add(1);
        }
    }
    if entries == 0
        && let Some(list) = value.get("categories").and_then(|value| value.as_array())
    {
        for category in list {
            let key = category.get("category").and_then(|value| value.as_str()).unwrap_or("");
            let slot = category_key_index(key);
            let count = category.get("entries").and_then(|value| value.as_u64()).unwrap_or(0);
            categories[slot] = categories[slot].saturating_add(count);
        }
        entries = categories.iter().sum();
    }
    if bytes_total == 0 {
        bytes_total = value.get("totalBytes").and_then(|value| value.as_u64()).unwrap_or(0);
    }
    (entries, bytes_total, categories)
}

fn detailed_texture_counts(cache: &Path) -> (u64, u64, [u64; 5]) {
    let empty = (0, 0, [0u64; 5]);
    let path = cache.join("textures/detailed-textures-manifest.bin");
    let Ok(meta) = fs::metadata(&path) else {
        return empty;
    };
    let len = meta.len();
    if len < 128 {
        return empty;
    }
    let Ok(file) = fs::File::open(&path) else {
        return empty;
    };
    let mut reader = BufReader::new(file);
    let mut header = [0u8; 128];
    if reader.read_exact(&mut header).is_err() || &header[..8] != b"KDTXMAN1" {
        return empty;
    }
    let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap_or_default());
    let long = |at: usize| u64::from_le_bytes(header[at..at + 8].try_into().unwrap_or_default());
    if word(8) != 1 || word(16) != 80 {
        return empty;
    }
    let declared = u64::from(word(12));
    let processed = u64::from(word(40));
    let mut categories = [0u64; 5];
    for (index, slot) in categories.iter_mut().enumerate() {
        *slot = u64::from(word(56 + index * 4));
    }
    let header_total = categories.iter().sum::<u64>();
    let entries = if declared > 0 {
        let entries = declared.min(((len - 128) / 80) as u64);
        if entries > 0 && header_total != entries {
            categories = [0; 5];
            let mut chunk = [0u8; 80];
            for _ in 0..entries {
                if reader.read_exact(&mut chunk).is_err() {
                    break;
                }
                let slot = usize::from(chunk[69]);
                if slot < categories.len() {
                    categories[slot] = categories[slot].saturating_add(1);
                }
            }
        }
        entries
    } else if header_total > 0 {
        // Summary-only manifests record completed DirectStorage entries in
        // processed_blocks and categories without per-entry rows.
        processed.max(header_total)
    } else {
        categories = [0; 5];
        0
    };
    (entries, long(32), categories)
}

fn cache_format_counts(cache: &Path) -> ScanCounts {
    let (dstorage_entries, dstorage_bytes) = dstorage_counts(cache);
    let core = core_texture_counts(cache);
    let detailed = detailed_texture_counts(cache);
    let mut categories = if detailed.0 > 0 { detailed.2 } else { [0u64; 5] };
    for (slot, core_count) in categories.iter_mut().zip(core.2) {
        *slot = slot.saturating_add(core_count);
    }
    ScanCounts {
        translated_shaders: shader_cache_entries(&cache.join("shaders")),
        pipeline_records: pipeline_records(cache),
        dstorage_entries,
        dstorage_bytes,
        core_textures: core.0,
        detailed_textures: detailed.0,
        complete_textures: detailed.0.saturating_add(core.0),
        texture_categories: categories,
        texture_cache_bytes: detailed.1.saturating_add(core.1),
        ..ScanCounts::default()
    }
}

/// Lightweight persisted-cache counters for bootstrap readiness, without
/// walking PSO blobs or unrelated folders.
pub(crate) fn cache_counts(cache: &Path) -> ScanCounts {
    cache_format_counts(cache)
}

pub(crate) fn scan_counts(tree: &HomeTree) -> ScanCounts {
    let mut counts = ScanCounts::default();
    let areas = [
        ("cache", &tree.cache),
        ("shader-replace", &tree.shader_replace),
        ("runtimes", &tree.runtimes),
        ("mods", &tree.mods),
        ("data", &tree.data),
    ];
    let mut all = HashSet::new();
    for (area, dir) in areas {
        for file in files(dir) {
            if file
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("index-manifest.json"))
            {
                continue;
            }
            if !all.insert(file.clone()) {
                continue;
            }
            let size = fs::metadata(&file).map_or(0, |meta| meta.len());
            counts.total_files += 1;
            if area == "cache" {
                counts.cache_files += 1;
                counts.cache_bytes = counts.cache_bytes.saturating_add(size);
            }
            if area == "shader-replace" {
                counts.shader_replace_files += 1;
            }
            if area == "runtimes" {
                counts.runtime_files += 1;
            }
            if area == "mods" {
                counts.mod_files += 1;
            }
            if extension_is(&file, "dxil") {
                counts.dxil += 1;
                if area == "shader-replace" {
                    counts.shader_replace_dxil += 1;
                } else if area == "cache" {
                    counts.cache_dxil += 1;
                }
            }
            if extension_is(&file, "bin") {
                counts.bin += 1;
            }
            if is_component(&file, "dstorage") {
                counts.dstorage_entries += 1;
            }
            if extension_is(&file, "pso")
                || extension_is(&file, "blob")
                || (is_component(&file, "pipelines")
                    && is_component(&file, "blobs")
                    && !extension_is(&file, "json"))
            {
                counts.pso_blobs += 1;
            }
        }
    }
    let formats = cache_format_counts(&tree.cache);
    counts.translated_shaders = formats.translated_shaders;
    counts.pipeline_records = formats.pipeline_records;
    if formats.dstorage_entries > 0 {
        counts.dstorage_entries = formats.dstorage_entries;
    }
    counts.dstorage_bytes = formats.dstorage_bytes;
    counts.core_textures = formats.core_textures;
    counts.detailed_textures = formats.detailed_textures;
    counts.complete_textures = formats.complete_textures;
    counts.texture_categories = formats.texture_categories;
    counts.texture_cache_bytes = formats.texture_cache_bytes;
    counts
}

/// Home folders and paths without walking their files. Callers that only open
/// a folder use this instead of paying for a full recursive scan.
pub(crate) fn tree_paths(config: &Config, root: &Path, runtime_root: &Path) -> HomeTree {
    let cache = if config.paths.cache_dir.as_os_str().is_empty() {
        root.join("cache")
    } else {
        config.paths.cache_dir.clone()
    };
    let data = if config.paths.data_dir.as_os_str().is_empty() {
        root.join("data")
    } else {
        config.paths.data_dir.clone()
    };
    let _ = runtime_root;
    let shader_replace = if !config.paths.shader_replace.as_os_str().is_empty() {
        config.paths.shader_replace.clone()
    } else {
        root.join("shader-replace")
    };
    let mods = if config.paths.mods_dir.as_os_str().is_empty() {
        root.join("mods")
    } else {
        config.paths.mods_dir.clone()
    };
    HomeTree {
        root: root.to_owned(),
        portable: is_portable(root),
        shaders: cache.join("shaders"),
        textures: cache.join("dstorage"),
        pipelines: cache.join("pipelines"),
        cache,
        saves: data.join("saves"),
        data,
        runtimes: runtimes_dir(root),
        shader_replace,
        mods,
        crashes: root.join("crashes"),
        benchmarks: root.join("benchmarks"),
        counts: ScanCounts::default(),
    }
}

pub(crate) fn tree_from(config: &Config, root: &Path, runtime_root: &Path) -> HomeTree {
    let mut tree = tree_paths(config, root, runtime_root);
    tree.counts = scan_counts(&tree);
    tree
}

/// One indexed file for the manifest written by Rescan All.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexedFile {
    pub area: &'static str,
    pub path: PathBuf,
    pub relative: String,
    pub kind: &'static str,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HomeIndex {
    root: PathBuf,
    generated_unix: u64,
    counts: ScanCounts,
    files: Vec<IndexedFile>,
}

fn file_kind(path: &Path) -> &'static str {
    if extension_is(path, "dxil") {
        "dxil"
    } else if extension_is(path, "bin") {
        "bin"
    } else if extension_is(path, "pso") || extension_is(path, "blob") {
        "pso"
    } else if is_component(path, "dstorage") {
        "dstorage"
    } else if extension_is(path, "dll") || extension_is(path, "asi") {
        "mod"
    } else {
        "other"
    }
}

/// Recursively index KOELSCH's own folders and write the manifest under the
/// cache root. Returns the refreshed tree with new counters.
pub(crate) fn rescan(tree: &mut HomeTree) -> Result<PathBuf> {
    tree.counts = scan_counts(tree);
    let areas = [
        ("cache", tree.cache.clone()),
        ("shader-replace", tree.shader_replace.clone()),
        ("runtimes", tree.runtimes.clone()),
        ("mods", tree.mods.clone()),
        ("data", tree.data.clone()),
    ];
    let mut indexed = Vec::new();
    let mut seen = HashSet::new();
    for (area, dir) in areas {
        for path in files(&dir) {
            if path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("index-manifest.json"))
            {
                continue;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let size = fs::metadata(&path).map_or(0, |meta| meta.len());
            let relative = path
                .strip_prefix(&dir)
                .or_else(|_| path.strip_prefix(&tree.root))
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            indexed.push(IndexedFile {
                area,
                relative,
                kind: file_kind(&path),
                size,
                path,
            });
        }
    }
    let manifest_path = tree.cache.join("index-manifest.json");
    if let Some(parent) = manifest_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let generated_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let index = HomeIndex {
        root: tree.root.clone(),
        generated_unix,
        counts: tree.counts.clone(),
        files: indexed,
    };
    let bytes = serde_json::to_vec_pretty(&index)?;
    crate::settings::atomic_write(&manifest_path, &bytes)?;
    Ok(manifest_path)
}

fn copy_missing(source: &Path, dest: &Path) -> io::Result<()> {
    if source.is_file() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if dest.exists() {
            return Ok(());
        }
        // Copy through a temporary name so an interrupted migration never
        // leaves a truncated file that later runs treat as complete.
        let Some(name) = dest.file_name() else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "destination has no file name"));
        };
        let mut temp_name = name.to_os_string();
        temp_name.push(format!(".{}.legacy-part", std::process::id()));
        let temporary = dest.with_file_name(temp_name);
        fs::copy(source, &temporary)?;
        if dest.exists() {
            let _ = fs::remove_file(&temporary);
            return Ok(());
        }
        match fs::rename(&temporary, dest) {
            Ok(()) => Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                if dest.exists() { Ok(()) } else { Err(error) }
            }
        }
    } else {
        fs::create_dir_all(dest)?;
        let mut entries: Vec<_> = fs::read_dir(source)?.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            copy_missing(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    }
}

/// Copy one legacy folder into KOELSCH_HOME without changing or
/// deleting the legacy folder. Existing destination files are never replaced.
fn copy_legacy_dir(source: &Path, dest: &Path) -> io::Result<bool> {
    if !source.is_dir() || source == dest {
        return Ok(false);
    }
    if let Ok(canonical_source) = fs::canonicalize(source)
        && let Ok(canonical_dest) = fs::canonicalize(dest)
        && canonical_source == canonical_dest
    {
        return Ok(false);
    }
    // Copy instead of linking so new runtime writes stay in KOELSCH_HOME and
    // never follow a link back into the old VODKA directories.
    copy_missing(source, dest)?;
    Ok(true)
}

fn migrate_dir(source: &Path, dest: &Path) -> bool {
    copy_legacy_dir(source, dest).unwrap_or(false)
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResult {
    pub migrated: Vec<String>,
}

fn legacy_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        if let Some(appdata) = env_path("APPDATA") {
            roots.push(appdata.join("app.skuza.vodka"));
            roots.push(appdata.join("app.koelsch.launcher"));
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            roots.push(local.join("VODKA"));
            roots.push(local.join("app.skuza.vodka"));
            roots.push(local.join("app.koelsch.launcher"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(env) = std::panic::catch_unwind(crate::platform::Environment::capture) {
            if let Ok(config) = env.xdg("XDG_CONFIG_HOME", ".config") {
                roots.push(config.join("app.skuza.vodka"));
                roots.push(config.join("app.koelsch.launcher"));
                roots.push(config.join("vodka"));
            }
            if let Ok(data) = env.xdg("XDG_DATA_HOME", ".local/share") {
                roots.push(data.join("vodka"));
                roots.push(data.join("app.skuza.vodka"));
            }
        }
    }
    roots
}

/// Safe startup migration from the old VODKA roots. Never deletes the legacy
/// copies: files are copied preserving user saves and cache data.
pub(crate) fn migrate_legacy(root: &Path) -> MigrationResult {
    let mut result = MigrationResult::default();
    let marker = root.join(".legacy-migration-v1");
    if marker.is_file() {
        return result;
    }
    let pairs = [
        ("shader-replace", "shader-replace"),
        ("cache/shaders", "cache/shaders"),
        ("cache/dstorage", "cache/dstorage"),
        ("cache/pipelines", "cache/pipelines"),
        ("cache/textures", "cache/textures"),
        ("cache/images", "cache/images"),
        ("data", "data"),
        ("data/saves", "data/saves"),
    ];
    let mut failed = false;
    for legacy in legacy_roots() {
        if legacy == root || root.starts_with(&legacy) || legacy.starts_with(root) {
            continue;
        }
        for (from, to) in pairs {
            let source = legacy.join(from);
            let dest = root.join(to);
            if !source.is_dir() {
                continue;
            }
            match copy_legacy_dir(&source, &dest) {
                Ok(true) => result.migrated.push(format!("{from} -> {}", dest.display())),
                Ok(false) => {}
                Err(_) => failed = true,
            }
        }
    }
    if !failed && fs::create_dir_all(root).is_ok() {
        let _ = fs::write(&marker, b"1\n");
    }
    result
}

fn redirect_legacy(path: &Path, root: &Path) -> Option<PathBuf> {
    for legacy in legacy_roots() {
        if let Ok(rest) = path.strip_prefix(&legacy) {
            let first = rest.components().next();
            let mut mapped = root.to_owned();
            if let Some(first) = first {
                let name = first.as_os_str().to_string_lossy();
                match name.to_ascii_lowercase().as_str() {
                    "cache" | "data" | "runtimes" | "mods" | "shader-replace" | "crashes" | "benchmarks" => {
                        mapped.push(first.as_os_str());
                    }
                    _ => return None,
                }
                mapped.push(rest.strip_prefix(first.as_os_str()).unwrap_or(Path::new("")));
            }
            return Some(mapped);
        }
    }
    None
}

/// Rewrite saved paths that pointed at a legacy VODKA or old identifier
/// directory so new writes always land in KOELSCH_HOME.
pub(crate) fn redirect_legacy_paths(root: &Path, paths: &mut crate::config::Paths) -> bool {
    let mut changed = false;
    for path in [
        &mut paths.cache_dir,
        &mut paths.data_dir,
        &mut paths.shader_replace,
        &mut paths.mods_dir,
    ] {
        if path.as_os_str().is_empty() {
            continue;
        }
        if let Some(mapped) = redirect_legacy(path, root)
            && mapped != *path
        {
            *path = mapped;
            changed = true;
        }
    }
    changed
}

/// Copy a legacy `launcher-config.json` into the new root when the new root
/// has none. The old file is left in place, and the old directory is never
/// returned as an active base again.
pub(crate) fn adopt_legacy_config(root: &Path, legacy: &[PathBuf]) {
    let target = root.join("launcher-config.json");
    if target.is_file() {
        return;
    }
    for dir in legacy {
        if dir == root {
            continue;
        }
        let old = dir.join("launcher-config.json");
        if old.is_file()
            && fs::create_dir_all(root).is_ok()
            && fs::copy(&old, &target).is_ok()
        {
            return;
        }
    }
}

/// Legacy config directories to check, plus the Tauri fallback directory.
pub(crate) fn legacy_config_dirs(fallback: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = legacy_roots();
    if let Some(fallback) = fallback {
        dirs.push(fallback.to_owned());
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_nested_dxil_bin_dstorage_and_pso_blobs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("KOELSCH");
        let mut tree = HomeTree {
            root: root.clone(),
            portable: false,
            cache: root.join("cache"),
            shaders: root.join("cache/shaders"),
            textures: root.join("cache/dstorage"),
            pipelines: root.join("cache/pipelines"),
            data: root.join("data"),
            saves: root.join("data"),
            runtimes: root.join("runtimes"),
            shader_replace: root.join("shader-replace"),
            mods: root.join("mods"),
            crashes: root.join("crashes"),
            benchmarks: root.join("benchmarks"),
            counts: ScanCounts::default(),
        };
        let files = [
            "cache/shaders/ab/one.dxil",
            "cache/dstorage/title/index.bin",
            "cache/dstorage/title/data.bin",
            "cache/pipelines/blobs/a1/blobhash",
            "cache/pipelines/blobs/a1/other.pso",
            "shader-replace/deep/two.dxil",
            "runtimes/dlss/nvngx_dlss.dll",
            "mods/nested/mod.dll",
        ];
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        let counts = scan_counts(&tree);
        assert_eq!(counts.dxil, 2);
        assert_eq!(counts.shader_replace_dxil, 1);
        assert_eq!(counts.cache_dxil, 1);
        assert_eq!(counts.bin, 2);
        assert_eq!(counts.dstorage_entries, 2);
        assert_eq!(counts.pso_blobs, 2);
        assert_eq!(counts.runtime_files, 1);
        assert_eq!(counts.mod_files, 1);
        let manifest = rescan(&mut tree).unwrap();
        assert!(manifest.is_file());
        let text = fs::read_to_string(manifest).unwrap();
        assert!(text.contains("one.dxil") && text.contains("deep/two.dxil"));
    }

    #[test]
    fn migration_copies_without_deleting_legacy_and_never_overwrites() {
        let temp = tempfile::tempdir().unwrap();
        let legacy = temp.path().join("old");
        let root = temp.path().join("KOELSCH");
        let shader = legacy.join("shader-replace/deep/one.dxil");
        fs::create_dir_all(shader.parent().unwrap()).unwrap();
        fs::write(&shader, b"legacy").unwrap();
        let saves = legacy.join("data/saves/slot/blob");
        fs::create_dir_all(saves.parent().unwrap()).unwrap();
        fs::write(&saves, b"save").unwrap();
        let shader = legacy.join("cache/shaders/ab/three.dxil");
        fs::create_dir_all(shader.parent().unwrap()).unwrap();
        fs::write(&shader, b"legacy shader").unwrap();
        let dest = root.join("cache/shaders/ab/two.dxil");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, b"new").unwrap();
        assert!(migrate_dir(&legacy.join("shader-replace"), &root.join("shader-replace")));
        assert_eq!(fs::read(root.join("shader-replace/deep/one.dxil")).unwrap(), b"legacy");
        assert!(shader.is_file());
        assert!(migrate_dir(&legacy.join("data/saves"), &root.join("data/saves")));
        assert_eq!(fs::read(root.join("data/saves/slot/blob")).unwrap(), b"save");
        assert!(migrate_dir(&legacy.join("cache/shaders"), &root.join("cache/shaders")));
        assert_eq!(fs::read(&dest).unwrap(), b"new");
        assert_eq!(fs::read(root.join("cache/shaders/ab/three.dxil")).unwrap(), b"legacy shader");
        assert!(shader.is_file());
    }

    fn write_test_dstorage(cache: &Path, entries: &[(&str, &[u8], [u8; 48])]) {
        write_test_dstorage_pair(&cache.join("dstorage"), "data.bin", "index.bin", entries);
    }

    fn write_test_dstorage_pair(
        dstorage: &Path,
        data_name: &str,
        index_name: &str,
        entries: &[(&str, &[u8], [u8; 48])],
    ) {
        fs::create_dir_all(dstorage).unwrap();
        let mut data = vec![0u8; 48];
        data[..16].copy_from_slice(DSTORAGE_MAGIC);
        let mut index = vec![0u8; 48];
        index[..16].copy_from_slice(DSTORAGE_MAGIC);
        for (path, payload, key) in entries {
            let offset = data.len() as u64;
            let path_bytes = path.as_bytes();
            data.extend_from_slice(b"LDSR");
            data.extend_from_slice(&(path_bytes.len() as u32).to_le_bytes());
            data.extend_from_slice(key);
            data.extend_from_slice(path_bytes);
            data.extend_from_slice(payload);
            let mut record = [0u8; DSTORAGE_RECORD];
            record[..DSTORAGE_KEY].copy_from_slice(key);
            record[DSTORAGE_KEY..DSTORAGE_KEY + 8].copy_from_slice(&offset.to_le_bytes());
            record[DSTORAGE_KEY + 8..DSTORAGE_KEY + 12]
                .copy_from_slice(&(path_bytes.len() as u32).to_le_bytes());
            record[DSTORAGE_KEY + 12..DSTORAGE_KEY + 16]
                .copy_from_slice(&(payload.len() as u32).to_le_bytes());
            let crc = crc32(payload);
            record[DSTORAGE_KEY + 16..DSTORAGE_KEY + 20].copy_from_slice(&crc.to_le_bytes());
            let own = crc32(&record[..DSTORAGE_RECORD - 4]);
            record[DSTORAGE_RECORD - 4..].copy_from_slice(&own.to_le_bytes());
            index.extend_from_slice(&record);
        }
        fs::write(dstorage.join(data_name), data).unwrap();
        fs::write(dstorage.join(index_name), index).unwrap();
    }

    #[test]
    fn counts_dstorage_zlib_segment_pairs_without_duplicate_keys() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("cache");
        let dstorage = cache.join("dstorage");
        write_test_dstorage(&cache, &[("base", b"one", [1; 48])]);
        write_test_dstorage_pair(
            &dstorage,
            "zlib-0000000000000001.dat",
            "zlib-0000000000000001.idx",
            &[("seg", b"three", [2; 48]), ("dup", b"dup", [1; 48])],
        );
        assert_eq!(dstorage_counts(&cache), (2, 8));
    }

    #[test]
    fn counts_persisted_shaders_pipelines_dstorage_and_texture_caches() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("cache");
        let shard = cache.join("shaders/ab");
        fs::create_dir_all(&shard).unwrap();
        fs::write(shard.join(format!("{}62", "a".repeat(60))), b"VSH5").unwrap();
        fs::write(shard.join(format!("{}62", "b".repeat(60))), b"VSH5").unwrap();
        let pipelines = cache.join("pipelines");
        fs::create_dir_all(&pipelines).unwrap();
        let body = [1u8, 0, 1, 2, 3, 4, 5, 6, 7, 8, 0];
        let mut created = b"VICPSOS1".to_vec();
        for _ in 0..2 {
            created.extend_from_slice(&(body.len() as u32).to_le_bytes());
            created.extend_from_slice(&body);
        }
        fs::write(pipelines.join("created-pipelines.bin"), created).unwrap();
        write_test_dstorage(
            &cache,
            &[
                (r"g:\.\data\ttdb\terrain\roads", b"road", [1; 48]),
                (r"g:\.\data\vfx\water", b"water", [2; 48]),
            ],
        );
        fs::create_dir_all(cache.join("textures")).unwrap();
        fs::write(
            cache.join("textures/core-textures-v1.json"),
            r#"{"entries":[{"category":"vehicles","bytes":10}],"totalBytes":10}"#,
        )
        .unwrap();
        let counts = cache_counts(&cache);
        assert_eq!(counts.translated_shaders, 2);
        assert_eq!(counts.pipeline_records, 2);
        assert_eq!(counts.dstorage_entries, 2);
        assert_eq!(counts.dstorage_bytes, 9);
        assert_eq!(counts.core_textures, 1);
        assert_eq!(counts.detailed_textures, 0);
        assert_eq!(counts.complete_textures, 1);
        assert_eq!(counts.texture_categories, [0, 1, 0, 0, 0]);
        assert_eq!(counts.texture_cache_bytes, 10);

        // A summary-only detailed manifest records completed decoded entries
        // without per-entry rows, and turns them into Complete Textures.
        let mut header = [0u8; 128];
        header[..8].copy_from_slice(b"KDTXMAN1");
        header[8..12].copy_from_slice(&1u32.to_le_bytes());
        header[16..20].copy_from_slice(&80u32.to_le_bytes());
        header[32..40].copy_from_slice(&9u64.to_le_bytes());
        header[40..44].copy_from_slice(&2u32.to_le_bytes());
        for (index, value) in [1u32, 1, 0, 0, 0].into_iter().enumerate() {
            header[56 + index * 4..60 + index * 4].copy_from_slice(&value.to_le_bytes());
        }
        fs::write(cache.join("textures/detailed-textures-manifest.bin"), header).unwrap();
        let counts = cache_counts(&cache);
        assert_eq!(counts.dstorage_entries, 2);
        assert_eq!(counts.core_textures, 1);
        assert_eq!(counts.detailed_textures, 2);
        assert_eq!(counts.complete_textures, 3);
        assert_eq!(counts.texture_categories, [1, 2, 0, 0, 0]);
        assert_eq!(counts.texture_cache_bytes, 19);

        // A full manifest with per-entry rows reports every prewarmed block,
        // and the Play page texture counter also includes the core rows.
        let mut full = vec![0u8; 128 + 2 * 80];
        full[..8].copy_from_slice(b"KDTXMAN1");
        full[8..12].copy_from_slice(&1u32.to_le_bytes());
        full[12..16].copy_from_slice(&2u32.to_le_bytes());
        full[16..20].copy_from_slice(&80u32.to_le_bytes());
        full[32..40].copy_from_slice(&19u64.to_le_bytes());
        full[40..44].copy_from_slice(&2u32.to_le_bytes());
        // Header categories match the two rows: one vehicle, one water.
        full[56 + 1 * 4..60 + 1 * 4].copy_from_slice(&1u32.to_le_bytes());
        full[56 + 4 * 4..60 + 4 * 4].copy_from_slice(&1u32.to_le_bytes());
        full[128 + 69] = 1;
        full[128 + 80 + 69] = 4;
        fs::write(cache.join("textures/detailed-textures-manifest.bin"), full).unwrap();
        let counts = cache_counts(&cache);
        assert_eq!(counts.core_textures, 1);
        assert_eq!(counts.detailed_textures, 2);
        assert_eq!(counts.complete_textures, 3);
        assert_eq!(counts.texture_categories, [0, 2, 0, 0, 1]);
        assert_eq!(counts.texture_cache_bytes, 29);
    }

    #[test]
    fn pipeline_records_stream_large_bodies_and_stop_at_a_torn_tail() {
        let temp = tempfile::tempdir().unwrap();
        let cache = temp.path().join("cache");
        let pipelines = cache.join("pipelines");
        fs::create_dir_all(&pipelines).unwrap();
        let payload = vec![7u8; 20_000];
        let mut body = vec![0u8, 1];
        body.extend_from_slice(&1u32.to_le_bytes());
        body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        body.extend_from_slice(&payload);
        let mut created = b"VICPSOS1".to_vec();
        for _ in 0..2 {
            created.extend_from_slice(&(body.len() as u32).to_le_bytes());
            created.extend_from_slice(&body);
        }
        created.extend_from_slice(&(body.len() as u32).to_le_bytes());
        created.extend_from_slice(&body[..10]);
        fs::write(pipelines.join("created-pipelines.bin"), created).unwrap();
        let counts = cache_counts(&cache);
        assert_eq!(counts.pipeline_records, 2);
    }
}
