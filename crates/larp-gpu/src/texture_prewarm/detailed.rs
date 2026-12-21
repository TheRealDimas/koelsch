//! Offline detailed-texture prewarm: scan archive-backed texture blocks,
//! decode console BCPack/Zlib payloads, write GPU-ready cache blocks and a
//! compact binary manifest index (`detailed-textures-manifest.bin`).
//!
//! The offline pass has no VRAM limit. Every successfully decoded block stays
//! on disk. `texture_prewarm::startup_preload` chooses the subset that fits
//! the live combined Core + Detailed VRAM guardrail at game startup.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use larp_formats::bcpack;

/// Binary manifest file name under `<cache>/textures/`.
pub const DETAILED_MANIFEST_FILE: &str = "detailed-textures-manifest.bin";
/// Packed cache-block payloads referenced by manifest offsets.
pub const DETAILED_CACHE_FILE: &str = "detailed-textures-cache.bin";
/// Optional JSON source list for offline archive descriptors.
pub const DETAILED_SOURCE_FILE: &str = "detailed-textures-source-v1.json";
/// Request catalog written by the DirectStorage cache in `<cache>/dstorage/`.
pub const REQUEST_CATALOG_FILE: &str = "requests-v1.tsv";

const DSTORAGE_MAGIC: &[u8; 16] = b"larp dstorage\0\0\0";
const DSTORAGE_HEADER: u64 = 48;
const DSTORAGE_KEY: usize = 48;
const DSTORAGE_RECORD: usize = 72;
const DSTORAGE_DATA_HEAD: usize = 4 + 4 + DSTORAGE_KEY;

pub const MANIFEST_VERSION: u32 = 1;
pub const MANIFEST_MAGIC: &[u8; 8] = b"KDTXMAN1";
const MANIFEST_HEADER: usize = 128;
const ENTRY_SIZE: usize = 80;
/// Refuse absurd decoded blocks during an archive scan.
const MAX_BLOCK_BYTES: u32 = 256 << 20;

const ZLIB_FLAG: u64 = 1;
const BCPACK_MASK: u64 = 0xf << 1;

/// The five detailed texture categories shown by the launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextureCategory {
    #[serde(alias = "roads", alias = "sidewalks", alias = "foliage", alias = "sky")]
    RoadsWorld,
    #[serde(alias = "traffic-vehicles", alias = "vehicle", alias = "traffic")]
    Vehicles,
    #[serde(alias = "npcs", alias = "characters", alias = "peds")]
    NpcsCharacters,
    #[serde(alias = "interiors", alias = "buildings", alias = "shared-city-materials")]
    InteriorsBuildings,
    #[serde(alias = "water")]
    WaterFx,
}

impl TextureCategory {
    pub const ALL: [TextureCategory; 5] = [
        Self::RoadsWorld,
        Self::Vehicles,
        Self::NpcsCharacters,
        Self::InteriorsBuildings,
        Self::WaterFx,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::RoadsWorld => "roads-world",
            Self::Vehicles => "vehicles",
            Self::NpcsCharacters => "npcs-characters",
            Self::InteriorsBuildings => "interiors-buildings",
            Self::WaterFx => "water-fx",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let key = key.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|category| category.key() == key)
    }

    pub fn index(self) -> usize {
        match self {
            Self::RoadsWorld => 0,
            Self::Vehicles => 1,
            Self::NpcsCharacters => 2,
            Self::InteriorsBuildings => 3,
            Self::WaterFx => 4,
        }
    }

    /// Share of the combined VRAM pool in basis points (sum is 10,000).
    pub fn share_bps(self) -> u64 {
        match self {
            Self::RoadsWorld => 2200,
            Self::Vehicles => 1400,
            Self::NpcsCharacters => 2600,
            Self::InteriorsBuildings => 2300,
            Self::WaterFx => 1500,
        }
    }
}

/// Where a detailed texture is placed at game startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResidencyPriority {
    /// Highest-priority detailed textures: NPCs, water, shared interiors and
    /// building detail maps. Selected into the combined VRAM pool first.
    Vram,
    /// Secondary interior/district detail textures. Staged into the pinned
    /// System RAM cache when free RAM is at least 6 GiB on 12 GB and 12 GB+
    /// tiers (up to 3.5 GiB pinned).
    RamStage,
}

impl ResidencyPriority {
    pub fn code(self) -> u8 {
        match self {
            Self::Vram => 0,
            Self::RamStage => 1,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Vram),
            1 => Some(Self::RamStage),
            _ => None,
        }
    }
}

/// GPU-ready cache block format stored in `detailed-textures-cache.bin`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CacheCodec {
    /// Direct BC7 blocks decoded from console BCPack BC7 chunks.
    Bc7,
    /// Existing GDeflate payload passed through without another decode.
    #[serde(alias = "gdeflate", alias = "g-deflate")]
    GDeflate,
    /// Existing NTC latent payload passed through without another decode.
    Ntc,
    /// Native GPU block data (BCn or raw console layout) ready for upload.
    Native,
}

impl CacheCodec {
    pub fn code(self) -> u8 {
        match self {
            Self::Bc7 => 0,
            Self::GDeflate => 1,
            Self::Ntc => 2,
            Self::Native => 3,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Bc7),
            1 => Some(Self::GDeflate),
            2 => Some(Self::Ntc),
            3 => Some(Self::Native),
            _ => None,
        }
    }
}

/// One texture block in the binary manifest. Offsets point into
/// [`DETAILED_CACHE_FILE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DetailedManifestEntry {
    pub cache_offset: u64,
    pub cache_len: u32,
    pub decoded_len: u32,
    pub source_offset: u64,
    pub source_size: u32,
    pub crc32: u32,
    pub content_path: u32,
    pub content_index: u32,
    pub first: u32,
    pub source_hash: [u8; 24],
    pub codec: CacheCodec,
    pub category: TextureCategory,
    pub priority: ResidencyPriority,
    pub bc: u8,
    /// Shared interior material or building detail map.
    pub shared_interior: bool,
}

impl DetailedManifestEntry {
    fn encode(&self, out: &mut [u8; ENTRY_SIZE]) {
        out.fill(0);
        out[0..8].copy_from_slice(&self.cache_offset.to_le_bytes());
        out[8..12].copy_from_slice(&self.cache_len.to_le_bytes());
        out[12..16].copy_from_slice(&self.decoded_len.to_le_bytes());
        out[16..24].copy_from_slice(&self.source_offset.to_le_bytes());
        out[24..28].copy_from_slice(&self.source_size.to_le_bytes());
        out[28..32].copy_from_slice(&self.crc32.to_le_bytes());
        out[32..36].copy_from_slice(&self.content_path.to_le_bytes());
        out[36..40].copy_from_slice(&self.content_index.to_le_bytes());
        out[40..44].copy_from_slice(&self.first.to_le_bytes());
        out[44..68].copy_from_slice(&self.source_hash);
        out[68] = self.codec.code();
        out[69] = self.category.index() as u8;
        out[70] = self.priority.code();
        out[71] = self.bc;
        out[72] = u8::from(self.shared_interior);
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != ENTRY_SIZE {
            return None;
        }
        let word = |at: usize| -> Option<u32> {
            let raw: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
            Some(u32::from_le_bytes(raw))
        };
        let long = |at: usize| -> Option<u64> {
            let raw: [u8; 8] = bytes.get(at..at + 8)?.try_into().ok()?;
            Some(u64::from_le_bytes(raw))
        };
        let source_hash = bytes.get(44..68)?.try_into().ok()?;
        let category = *TextureCategory::ALL.get(usize::from(bytes[69]))?;
        Some(Self {
            cache_offset: long(0)?,
            cache_len: word(8)?,
            decoded_len: word(12)?,
            source_offset: long(16)?,
            source_size: word(24)?,
            crc32: word(28)?,
            content_path: word(32)?,
            content_index: word(36)?,
            first: word(40)?,
            source_hash,
            codec: CacheCodec::from_code(bytes[68])?,
            category,
            priority: ResidencyPriority::from_code(bytes[70])?,
            bc: bytes[71],
            shared_interior: bytes[72] & 1 != 0,
        })
    }
}

/// Offline manifest listing 100% of decoded blocks without a VRAM cap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailedManifest {
    pub version: u32,
    pub created_unix: u64,
    pub cache_bytes: u64,
    pub processed_blocks: u32,
    pub failed_blocks: u32,
    pub source_archives: u32,
    pub entries: Vec<DetailedManifestEntry>,
}

impl DetailedManifest {
    pub fn category_entries(&self) -> [u32; 5] {
        let mut counts = [0u32; 5];
        for entry in &self.entries {
            counts[entry.category.index()] = counts[entry.category.index()].saturating_add(1);
        }
        counts
    }

    pub fn category_bytes(&self) -> [u64; 5] {
        let mut bytes = [0u64; 5];
        for entry in &self.entries {
            let slot = &mut bytes[entry.category.index()];
            *slot = slot.saturating_add(u64::from(entry.cache_len));
        }
        bytes
    }

    pub fn cache_path(cache_dir: &Path) -> PathBuf {
        cache_dir.join("textures").join(DETAILED_CACHE_FILE)
    }

    pub fn manifest_path(cache_dir: &Path) -> PathBuf {
        cache_dir.join("textures").join(DETAILED_MANIFEST_FILE)
    }

    pub fn source_path(cache_dir: &Path) -> PathBuf {
        cache_dir.join("textures").join(DETAILED_SOURCE_FILE)
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Writes the binary manifest and validates every offset against the cache
/// file length.
pub fn write_manifest(cache_dir: &Path, manifest: &DetailedManifest) -> Result<()> {
    write_manifest_summary(
        cache_dir,
        manifest,
        manifest.category_entries(),
        manifest.category_bytes(),
        None,
    )
}

fn write_manifest_summary(
    cache_dir: &Path,
    manifest: &DetailedManifest,
    categories: [u32; 5],
    category_bytes: [u64; 5],
    backing_len: Option<u64>,
) -> Result<()> {
    let path = DetailedManifest::manifest_path(cache_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let cache_len = backing_len.unwrap_or_else(|| {
        std::fs::metadata(DetailedManifest::cache_path(cache_dir))
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    });
    for entry in &manifest.entries {
        let end = entry
            .cache_offset
            .checked_add(u64::from(entry.cache_len))
            .context("cache offset overflow")?;
        if end > cache_len {
            anyhow::bail!(
                "manifest entry at {}..{} is past the {} byte cache",
                entry.cache_offset,
                end,
                cache_len
            );
        }
    }
    let count = u32::try_from(manifest.entries.len()).context("too many detailed textures")?;
    let mut header = [0u8; MANIFEST_HEADER];
    header[0..8].copy_from_slice(MANIFEST_MAGIC);
    header[8..12].copy_from_slice(&MANIFEST_VERSION.to_le_bytes());
    header[12..16].copy_from_slice(&count.to_le_bytes());
    header[16..20].copy_from_slice(&(ENTRY_SIZE as u32).to_le_bytes());
    header[24..32].copy_from_slice(&manifest.created_unix.to_le_bytes());
    header[32..40].copy_from_slice(&manifest.cache_bytes.to_le_bytes());
    header[40..44].copy_from_slice(&manifest.processed_blocks.to_le_bytes());
    header[44..48].copy_from_slice(&manifest.failed_blocks.to_le_bytes());
    header[48..52].copy_from_slice(&manifest.source_archives.to_le_bytes());
    for (index, count) in categories.into_iter().enumerate() {
        header[56 + index * 4..60 + index * 4].copy_from_slice(&count.to_le_bytes());
    }
    for (index, bytes) in category_bytes.into_iter().enumerate() {
        header[80 + index * 8..88 + index * 8].copy_from_slice(&bytes.to_le_bytes());
    }
    let mut bytes = Vec::with_capacity(MANIFEST_HEADER + manifest.entries.len() * ENTRY_SIZE);
    bytes.extend_from_slice(&header);
    for entry in &manifest.entries {
        let mut encoded = [0u8; ENTRY_SIZE];
        entry.encode(&mut encoded);
        bytes.extend_from_slice(&encoded);
    }
    let temporary = path.with_extension("bin.tmp");
    std::fs::write(&temporary, &bytes)
        .with_context(|| format!("writing {}", temporary.display()))?;
    if path.exists() {
        std::fs::remove_file(&path).with_context(|| format!("replacing {}", path.display()))?;
    }
    std::fs::rename(&temporary, &path)
        .with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// Reads and validates `detailed-textures-manifest.bin`.
pub fn load_manifest(cache_dir: &Path) -> Result<Option<DetailedManifest>> {
    let path = DetailedManifest::manifest_path(cache_dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    if bytes.len() < MANIFEST_HEADER {
        anyhow::bail!("{} is shorter than its manifest header", path.display());
    }
    if &bytes[0..8] != MANIFEST_MAGIC {
        anyhow::bail!("{} has an unknown manifest magic", path.display());
    }
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
    let long = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or_default());
    let version = word(8);
    if version != MANIFEST_VERSION {
        anyhow::bail!("{} has unsupported version {version}", path.display());
    }
    if word(16) as usize != ENTRY_SIZE {
        anyhow::bail!("{} has unsupported entry size", path.display());
    }
    let count = word(12) as usize;
    let expected = count
        .checked_mul(ENTRY_SIZE)
        .and_then(|size| size.checked_add(MANIFEST_HEADER))
        .context("manifest entry count overflow")?;
    if bytes.len() < expected {
        anyhow::bail!(
            "{} has {count} entries but is only {} bytes",
            path.display(),
            bytes.len()
        );
    }
    let mut entries = Vec::with_capacity(count);
    for chunk in bytes[MANIFEST_HEADER..expected].chunks_exact(ENTRY_SIZE) {
        let entry = DetailedManifestEntry::decode(chunk)
            .with_context(|| format!("invalid entry in {}", path.display()))?;
        entries.push(entry);
    }
    Ok(Some(DetailedManifest {
        version,
        created_unix: long(24),
        cache_bytes: long(32),
        processed_blocks: word(40),
        failed_blocks: word(44),
        source_archives: word(48),
        entries,
    }))
}

/// One archive texture block descriptor from JSON source or runtime catalog.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DetailedSourceEntry {
    pub archive: String,
    pub name: String,
    pub offset: u64,
    pub source_size: u32,
    pub intermediate_size: u32,
    pub destination_size: u32,
    /// DirectStorage option bits: bit 0 = ZLIB, bits 1..4 = BCPack format.
    pub options: u64,
    /// Optional explicit BCPack format (1..7), overriding the option bits.
    pub bc: Option<u8>,
    pub category: Option<TextureCategory>,
    pub priority: Option<ResidencyPriority>,
    pub content_path: u32,
    pub content_index: u32,
    pub first: u32,
    pub codec: Option<CacheCodec>,
}

impl DetailedSourceEntry {
    pub fn bc(&self) -> u8 {
        self.bc.unwrap_or(((self.options & BCPACK_MASK) >> 1) as u8)
    }

    pub fn zlib(&self) -> bool {
        self.options & ZLIB_FLAG != 0
    }
}

/// Live category progress emitted while Stage 3 processes archive blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryProgress {
    pub category: TextureCategory,
    pub processed: u32,
    pub total: u32,
    pub cache_bytes: u64,
    pub failed: u32,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailedProgress {
    pub processed: u32,
    pub total: u32,
    pub cache_bytes: u64,
    pub failed: u32,
    pub finished: bool,
    pub categories: [CategoryProgress; 5],
}

impl DetailedProgress {
    fn empty(totals: [u32; 5]) -> Self {
        Self {
            processed: 0,
            total: totals.iter().sum(),
            cache_bytes: 0,
            failed: 0,
            finished: false,
            categories: std::array::from_fn(|index| CategoryProgress {
                category: TextureCategory::ALL[index],
                processed: 0,
                total: totals[index],
                cache_bytes: 0,
                failed: 0,
                ready: false,
            }),
        }
    }

    fn finish(&mut self) {
        self.finished = true;
        for category in &mut self.categories {
            category.ready = category.total > 0
                && category.failed == 0
                && category.processed == category.total;
        }
    }
}

pub struct DetailedBuildSummary {
    pub manifest: DetailedManifest,
    pub processed: u32,
    pub failed: u32,
    pub cache_bytes: u64,
    pub categories: [u32; 5],
    pub category_bytes: [u64; 5],
}

/// Valid decoded records already stored by the runtime DirectStorage cache.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CachedTextureSummary {
    pub entries: u64,
    pub decoded_bytes: u64,
    pub categories: [u32; 5],
    pub category_bytes: [u64; 5],
}

struct ExistingDstorage {
    summary: CachedTextureSummary,
    entries: Vec<DetailedManifestEntry>,
    archives: u32,
}

fn dstorage_manifest_entry(
    key: &[u8; DSTORAGE_KEY],
    record: &[u8; DSTORAGE_RECORD],
    archive: &str,
    category: TextureCategory,
    priority: ResidencyPriority,
    shared_interior: bool,
    payload_offset: u64,
    len: u32,
    archives: &mut HashSet<String>,
) -> Option<DetailedManifestEntry> {
    let word = |at: usize| {
        Some(u32::from_le_bytes(
            key.get(at..at + 4)?.try_into().ok()?,
        ))
    };
    let long = |at: usize| {
        Some(u64::from_le_bytes(
            key.get(at..at + 8)?.try_into().ok()?,
        ))
    };
    // DirectStorage's 48-byte key holds the original archive offset and the
    // decoding request words. Recover those fields so fallback manifest rows
    // point at the decoded block and carry its real checksum.
    let source_offset = long(24)?;
    let source_size = word(32)?;
    let intermediate_size = word(36)?;
    let destination_size = word(40)?;
    let options = u64::from(word(44)?);
    let bc = ((options & BCPACK_MASK) >> 1) as u8;
    let codec = if bc == 7 {
        CacheCodec::Bc7
    } else {
        CacheCodec::Native
    };
    let source = DetailedSourceEntry {
        archive: archive.to_owned(),
        offset: source_offset,
        source_size,
        intermediate_size,
        destination_size,
        options,
        ..Default::default()
    };
    let crc32 = u32::from_le_bytes(
        record
            .get(DSTORAGE_KEY + 16..DSTORAGE_KEY + 20)?
            .try_into()
            .ok()?,
    );
    archives.insert(archive.to_ascii_lowercase());
    Some(DetailedManifestEntry {
        cache_offset: payload_offset,
        cache_len: len,
        decoded_len: len,
        source_offset,
        source_size,
        crc32,
        content_path: 0,
        content_index: 0,
        first: 0,
        source_hash: source_hash(archive, &source),
        codec,
        category,
        priority,
        bc,
        shared_interior,
    })
}

fn scan_dstorage(cache_dir: &Path) -> ExistingDstorage {
    let mut out = ExistingDstorage {
        summary: CachedTextureSummary::default(),
        entries: Vec::new(),
        archives: 0,
    };
    let dstorage = cache_dir.join("dstorage");
    let Ok(mut index) = File::open(dstorage.join("index.bin")) else {
        return out;
    };
    let Ok(mut data) = File::open(dstorage.join("data.bin")) else {
        return out;
    };
    let data_len = data.metadata().map_or(0, |metadata| metadata.len());
    let mut header = [0u8; DSTORAGE_HEADER as usize];
    if index.read_exact(&mut header).is_err() || &header[..DSTORAGE_MAGIC.len()] != DSTORAGE_MAGIC {
        return out;
    }
    let mut seen = HashSet::new();
    let mut archives = HashSet::new();
    let mut record = [0u8; DSTORAGE_RECORD];
    while index.read_exact(&mut record).is_ok() {
        let word = |off: usize| u32::from_le_bytes(record[off..off + 4].try_into().unwrap_or_default());
        let own = word(DSTORAGE_RECORD - 4);
        if zlib_rs::crc32::crc32(0, &record[..DSTORAGE_RECORD - 4]) != own {
            continue;
        }
        let key: [u8; DSTORAGE_KEY] = record[..DSTORAGE_KEY].try_into().unwrap_or([0u8; DSTORAGE_KEY]);
        if !seen.insert(key) {
            continue;
        }
        let offset = u64::from_le_bytes(record[DSTORAGE_KEY..DSTORAGE_KEY + 8].try_into().unwrap_or_default());
        let path_len = word(DSTORAGE_KEY + 8) as usize;
        let len = word(DSTORAGE_KEY + 12);
        let Some(record_len) = (DSTORAGE_DATA_HEAD as u64)
            .checked_add(path_len as u64)
            .and_then(|value| value.checked_add(u64::from(len)))
        else {
            seen.remove(&key);
            continue;
        };
        if offset < DSTORAGE_HEADER || offset.saturating_add(record_len) > data_len {
            seen.remove(&key);
            continue;
        }
        let mut head = [0u8; DSTORAGE_DATA_HEAD];
        if data.seek(SeekFrom::Start(offset)).is_err() || data.read_exact(&mut head).is_err() {
            seen.remove(&key);
            continue;
        }
        if &head[..4] != b"LDSR"
            || u32::from_le_bytes(head[4..8].try_into().unwrap_or_default()) as usize != path_len
            || head[8..DSTORAGE_DATA_HEAD] != key
        {
            seen.remove(&key);
            continue;
        }
        let mut path = vec![0u8; path_len];
        if data.read_exact(&mut path).is_err() {
            seen.remove(&key);
            continue;
        }
        let archive = String::from_utf8_lossy(&path);
        let (category, priority, shared_interior) = classify(&archive, None, None);
        let Some(payload_offset) = offset
            .checked_add(DSTORAGE_DATA_HEAD as u64)
            .and_then(|value| value.checked_add(path_len as u64))
        else {
            seen.remove(&key);
            continue;
        };
        let Some(entry) = dstorage_manifest_entry(
            &key,
            &record,
            &archive,
            category,
            priority,
            shared_interior,
            payload_offset,
            len,
            &mut archives,
        ) else {
            seen.remove(&key);
            continue;
        };
        let slot = entry.category.index();
        out.summary.entries = out.summary.entries.saturating_add(1);
        out.summary.decoded_bytes = out
            .summary
            .decoded_bytes
            .saturating_add(u64::from(entry.cache_len));
        out.summary.categories[slot] = out.summary.categories[slot].saturating_add(1);
        out.summary.category_bytes[slot] = out
            .summary
            .category_bytes[slot]
            .saturating_add(u64::from(entry.cache_len));
        out.entries.push(entry);
    }
    out.archives = u32::try_from(archives.len()).unwrap_or(u32::MAX);
    out
}

/// Reads `<cache>/dstorage/index.bin` and counts its valid, unique records,
/// classifying each archive path into the five detailed texture categories.
pub fn existing_dstorage_summary(cache_dir: &Path) -> CachedTextureSummary {
    scan_dstorage(cache_dir).summary
}

fn tokens(name: &str) -> Vec<String> {
    name.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn has_any(tokens: &[String], needles: &[&str]) -> bool {
    tokens.iter().any(|token| {
        needles.iter().any(|needle| {
            token == needle
                || token.strip_suffix('s') == Some(*needle)
                || (needle.len() >= 5 && token.contains(needle))
        })
    })
}

/// Classifies an asset by its request name/path keywords. Explicit metadata
/// from the source list always wins.
pub fn classify(
    name: &str,
    explicit: Option<TextureCategory>,
    explicit_priority: Option<ResidencyPriority>,
) -> (TextureCategory, ResidencyPriority, bool) {
    let lower = name.to_ascii_lowercase();
    let parts = tokens(&lower);
    let category = explicit.unwrap_or_else(|| {
        if has_any(
            &parts,
            &[
                "npc", "peds", "ped", "pedestrian", "character", "char", "face", "head", "hair", "cloth",
                "outfit", "skin", "actor", "crowd", "wardrobe", "male", "female",
            ],
        ) {
            TextureCategory::NpcsCharacters
        } else if has_any(
            &parts,
            &[
                "water", "ocean", "river", "sea", "wave", "caustic", "foam",
                "reflection", "reflect", "wet", "fx", "vfx", "particle", "smoke", "fire",
            ],
        ) {
            TextureCategory::WaterFx
        } else if has_any(
            &parts,
            &[
                "vehicle", "veh", "car", "truck", "van", "bike", "motor", "wheel",
                "traffic", "license",
            ],
        ) {
            TextureCategory::Vehicles
        } else if has_any(
            &parts,
            &[
                "interior", "building", "decal", "trim", "facade", "wall", "floor",
                "ceiling", "door", "window", "room", "shop", "apartment", "district",
                "prop", "detail", "roughness", "normal", "ornament", "molding",
                "brick", "concrete", "tile", "interiors",
            ],
        ) {
            TextureCategory::InteriorsBuildings
        } else {
            TextureCategory::RoadsWorld
        }
    });
    let shared_interior = category == TextureCategory::InteriorsBuildings
        && has_any(
            &parts,
            &[
                "shared", "building", "detail", "decal", "trim", "normal",
                "roughness", "facade", "molding", "brick", "concrete",
            ],
        );
    let priority = explicit_priority.unwrap_or_else(|| {
        if category == TextureCategory::InteriorsBuildings && !shared_interior {
            ResidencyPriority::RamStage
        } else {
            ResidencyPriority::Vram
        }
    });
    (category, priority, shared_interior)
}

/// Parses the tab-separated request catalog written by the DirectStorage cache.
pub fn parse_request_catalog(bytes: &[u8]) -> Vec<DetailedSourceEntry> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 9 {
            continue;
        }
        let number = |index: usize| fields[index].trim().parse::<u64>().ok();
        let Some(offset) = number(4) else { continue };
        let Some(source_size) = number(5).and_then(|v| u32::try_from(v).ok()) else { continue };
        let Some(intermediate_size) = number(6).and_then(|v| u32::try_from(v).ok()) else { continue };
        let Some(destination_size) = number(7).and_then(|v| u32::try_from(v).ok()) else { continue };
        let options = fields[8]
            .trim()
            .trim_start_matches("0x")
            .parse::<u64>()
            .ok();
        let Some(options) = options else { continue };
        out.push(DetailedSourceEntry {
            archive: fields[0].to_owned(),
            name: fields[1].to_owned(),
            offset,
            source_size,
            intermediate_size,
            destination_size,
            options,
            ..Default::default()
        });
    }
    out
}

fn inflate_zlib(source: &[u8], destination_size: usize) -> Result<Vec<u8>> {
    if destination_size > MAX_BLOCK_BYTES as usize {
        anyhow::bail!("zlib destination is too large: {destination_size}");
    }
    let mut state = zlib_rs::Inflate::new(true, 15);
    let mut out = vec![0u8; destination_size];
    let mut scratch = [0u8; 1];
    let dest = if destination_size == 0 { &mut scratch[..] } else { &mut out[..] };
    let dest_len = dest.len();
    let (mut in_pos, mut out_pos) = (0usize, 0usize);
    loop {
        match state.decompress(
            &source[in_pos..],
            &mut dest[out_pos.min(dest_len)..],
            zlib_rs::InflateFlush::NoFlush,
        ) {
            Ok(zlib_rs::Status::StreamEnd) => break,
            Ok(zlib_rs::Status::Ok) => {
                let next_in = state.total_in() as usize;
                let next_out = state.total_out() as usize;
                if next_in == in_pos && next_out == out_pos {
                    anyhow::bail!("zlib stream made no progress");
                }
                in_pos = next_in;
                out_pos = next_out;
                if out_pos == destination_size {
                    // Check that the stream actually ends here.
                    let mut extra = [0u8; 1];
                    match state.decompress(
                        &source[in_pos..],
                        &mut extra,
                        zlib_rs::InflateFlush::NoFlush,
                    ) {
                        Ok(zlib_rs::Status::StreamEnd) => break,
                        Ok(_) => anyhow::bail!("zlib output exceeds destination"),
                        Err(error) => anyhow::bail!("zlib decode failed: {error:?}"),
                    }
                }
            }
            Ok(other) => anyhow::bail!("zlib decode returned {other:?}"),
            Err(error) => anyhow::bail!("zlib decode failed: {error:?}"),
        }
    }
    out.truncate(state.total_out() as usize);
    Ok(out)
}

fn decode_source_block(entry: &DetailedSourceEntry, source: &[u8]) -> Result<(Vec<u8>, CacheCodec)> {
    let destination = entry.destination_size as usize;
    if destination > MAX_BLOCK_BYTES as usize {
        anyhow::bail!("destination block is too large: {destination}");
    }
    let bc = entry.bc();
    // GDeflate and NTC are pass-through formats only: the repository has no
    // encoder for either. Accept them only as raw declared payloads.
    if let Some(codec @ (CacheCodec::GDeflate | CacheCodec::Ntc)) = entry.codec {
        if entry.zlib() || bc != 0 {
            anyhow::bail!("{} pass-through requires a raw source block", match codec {
                CacheCodec::GDeflate => "GDeflate",
                CacheCodec::Ntc => "NTC",
                _ => "",
            });
        }
        if codec == CacheCodec::Ntc && !entry.name.to_ascii_lowercase().contains("ntc") {
            anyhow::bail!("NTC pass-through requires an NTC asset name");
        }
        if source.len() > destination && destination != 0 {
            anyhow::bail!("pass-through block is larger than its destination");
        }
        return Ok((source.to_vec(), codec));
    }
    let mut decoded = if bc != 0 {
        let mut destination_bytes = vec![0u8; destination];
        let tables = bcpack::Tables::builtin().context("loading built-in BCPack tables")?;
        if entry.zlib() {
            let intermediate = if entry.intermediate_size == 0 {
                source.len()
            } else {
                entry.intermediate_size as usize
            };
            let packed = inflate_zlib(source, intermediate)?;
            bcpack::decode(bc, &packed[..], &mut destination_bytes, &tables)
                .context("BCPack decode")?;
        } else {
            bcpack::decode(bc, source, &mut destination_bytes, &tables)
                .context("BCPack decode")?;
        }
        destination_bytes
    } else if entry.zlib() {
        inflate_zlib(source, destination)?
    } else {
        if source.len() > destination {
            anyhow::bail!("plain block is larger than its destination");
        }
        let mut bytes = vec![0u8; destination];
        bytes[..source.len()].copy_from_slice(source);
        bytes
    };
    let codec = match entry.codec {
        Some(CacheCodec::Bc7) => CacheCodec::Bc7,
        Some(CacheCodec::Native) | None if bc == 7 => CacheCodec::Bc7,
        Some(CacheCodec::Native) | None => CacheCodec::Native,
        Some(CacheCodec::GDeflate | CacheCodec::Ntc) => unreachable!("handled above"),
    };
    if entry.destination_size == 0 {
        decoded.clear();
    }
    Ok((decoded, codec))
}

/// Relative archive path after stripping a verbatim prefix, a virtual drive
/// letter (`g:\.\data\...`), and `.` components. Parent components that would
/// escape the game root are rejected.
fn virtual_archive_tail(archive: &str) -> Option<PathBuf> {
    let text = archive.trim().trim_matches('"').replace('\\', "/");
    if text.is_empty() {
        return None;
    }
    let text = text.strip_prefix("//?/").unwrap_or(&text);
    let bytes = text.as_bytes();
    let tail = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        &text[2..]
    } else {
        text
    };
    let mut parts = Vec::new();
    for part in tail.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part if part.contains([':', '\0']) => return None,
            part => parts.push(part),
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut path = PathBuf::new();
    for part in parts {
        path.push(part);
    }
    Some(path)
}

fn resolve_archive(archive: &str, game_paths: &[PathBuf]) -> Option<PathBuf> {
    let raw = PathBuf::from(archive);
    if raw.is_file() {
        return Some(raw);
    }
    let tail = virtual_archive_tail(archive);
    for root in game_paths {
        let base = if root.is_file() {
            match root.parent() {
                Some(parent) => parent,
                None => continue,
            }
        } else {
            root.as_path()
        };
        if base.join(&raw).is_file() {
            return Some(base.join(&raw));
        }
        if let Some(tail) = &tail {
            let candidate = base.join(tail);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn read_block(file: &mut File, offset: u64, size: u32) -> Result<Vec<u8>> {
    let size = size as usize;
    if size > MAX_BLOCK_BYTES as usize {
        anyhow::bail!("source block is too large: {size}");
    }
    file.seek(SeekFrom::Start(offset))
        .with_context(|| format!("seeking to block offset {offset}"))?;
    let mut bytes = vec![0u8; size];
    file.read_exact(&mut bytes)
        .with_context(|| format!("reading {size} bytes at offset {offset}"))?;
    Ok(bytes)
}

fn source_hash(archive: &str, entry: &DetailedSourceEntry) -> [u8; 24] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(archive.to_ascii_lowercase().as_bytes());
    hasher.update(&entry.offset.to_le_bytes());
    hasher.update(&entry.source_size.to_le_bytes());
    hasher.update(&entry.intermediate_size.to_le_bytes());
    hasher.update(&entry.destination_size.to_le_bytes());
    hasher.update(&entry.options.to_le_bytes());
    hasher.update(&[entry.bc()]);
    let hash = hasher.finalize();
    hash.as_bytes()[..24].try_into().expect("24 bytes")
}

fn load_json_sources(cache_dir: &Path, game_paths: &[PathBuf]) -> Result<Vec<DetailedSourceEntry>> {
    let mut paths = vec![DetailedManifest::source_path(cache_dir)];
    for root in game_paths {
        let candidate = if root.is_file() {
            root.parent().map(|parent| parent.join(DETAILED_SOURCE_FILE))
        } else {
            Some(root.join(DETAILED_SOURCE_FILE))
        };
        if let Some(candidate) = candidate {
            paths.push(candidate);
        }
    }
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        let parsed: Vec<DetailedSourceEntry> = serde_json::from_slice(&bytes)
            .with_context(|| format!("parsing {}", path.display()))?;
        entries.extend(parsed);
    }
    Ok(entries)
}

fn load_catalog(cache_dir: &Path) -> Vec<DetailedSourceEntry> {
    let path = cache_dir.join("dstorage").join(REQUEST_CATALOG_FILE);
    match std::fs::read(path) {
        Ok(bytes) => parse_request_catalog(&bytes),
        Err(_) => Vec::new(),
    }
}

/// Decodes every archive-backed texture block into the on-disk cache and
/// writes `detailed-textures-manifest.bin`. No VRAM limit is applied here.
pub fn prewarm_detailed(
    cache_dir: &Path,
    game_paths: &[PathBuf],
    mut progress: impl FnMut(&DetailedProgress),
) -> Result<DetailedBuildSummary> {
    let mut sources = load_json_sources(cache_dir, game_paths)?;
    sources.extend(load_catalog(cache_dir));

    let mut seen = HashSet::new();
    let mut descriptors = Vec::new();
    for entry in sources {
        let Some(archive) = resolve_archive(&entry.archive, game_paths) else {
            continue;
        };
        let key = (
            archive.to_string_lossy().to_ascii_lowercase(),
            entry.offset,
            entry.source_size,
            entry.intermediate_size,
            entry.destination_size,
            entry.options,
            entry.bc(),
        );
        if seen.insert(key) {
            descriptors.push((archive, entry));
        }
    }

    if descriptors.is_empty() {
        let existing = scan_dstorage(cache_dir);
        if existing.summary.entries > 0 {
            let processed = u32::try_from(existing.summary.entries).unwrap_or(u32::MAX);
            let mut progress_state = DetailedProgress::empty(existing.summary.categories);
            progress_state.processed = processed;
            progress_state.cache_bytes = existing.summary.decoded_bytes;
            for (index, category) in progress_state.categories.iter_mut().enumerate() {
                category.processed = existing.summary.categories[index];
                category.cache_bytes = existing.summary.category_bytes[index];
            }
            progress_state.finish();
            progress(&progress_state);
            let textures = cache_dir.join("textures");
            std::fs::create_dir_all(&textures)
                .with_context(|| format!("creating {}", textures.display()))?;
            // The decoded blocks already live in dstorage/data.bin. Share that
            // file as the detailed cache so manifest offsets resolve without
            // copying gigabytes of textures.
            let data_path = cache_dir.join("dstorage").join("data.bin");
            let backing_len = std::fs::metadata(&data_path).map(|m| m.len()).ok();
            let cache_path = DetailedManifest::cache_path(cache_dir);
            if cache_path.is_file() {
                let _ = std::fs::remove_file(&cache_path);
            }
            let _ = std::fs::hard_link(&data_path, &cache_path);
            let manifest = DetailedManifest {
                version: MANIFEST_VERSION,
                created_unix: now_unix(),
                cache_bytes: existing.summary.decoded_bytes,
                processed_blocks: processed,
                failed_blocks: 0,
                source_archives: existing.archives,
                entries: existing.entries,
            };
            write_manifest_summary(
                cache_dir,
                &manifest,
                existing.summary.categories,
                existing.summary.category_bytes,
                backing_len,
            )?;
            return Ok(DetailedBuildSummary {
                manifest,
                processed,
                failed: 0,
                cache_bytes: existing.summary.decoded_bytes,
                categories: existing.summary.categories,
                category_bytes: existing.summary.category_bytes,
            });
        }
    }

    let mut totals = [0u32; 5];
    for (_, entry) in &descriptors {
        let (category, _, _) = classify(
            if entry.name.is_empty() { &entry.archive } else { &entry.name },
            entry.category,
            entry.priority,
        );
        totals[category.index()] = totals[category.index()].saturating_add(1);
    }
    let mut progress_state = DetailedProgress::empty(totals);
    progress(&progress_state);

    let textures = cache_dir.join("textures");
    std::fs::create_dir_all(&textures)
        .with_context(|| format!("creating {}", textures.display()))?;
    let cache_path = DetailedManifest::cache_path(cache_dir);
    let temporary_cache = cache_path.with_extension("bin.tmp");
    let cache_file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporary_cache)
        .with_context(|| format!("creating {}", temporary_cache.display()))?;
    let mut cache_writer = BufWriter::new(cache_file);

    let mut entries = Vec::with_capacity(descriptors.len());
    let mut cache_offset = 0u64;
    let mut cache_bytes = 0u64;
    let mut processed = 0u32;
    let mut failed = 0u32;
    let mut active_archive: Option<(PathBuf, File)> = None;
    let mut archive_count = 0u32;
    let mut archives_seen = HashSet::new();

    for (archive, source) in descriptors {
        let (category, priority, shared_interior) = classify(
            if source.name.is_empty() { &source.archive } else { &source.name },
            source.category,
            source.priority,
        );
        let category_index = category.index();
        progress_state.categories[category_index].processed += 1;
        processed += 1;
        let result = (|| -> Result<(Vec<u8>, CacheCodec)> {
            let file = if active_archive.as_ref().is_some_and(|(path, _)| path == &archive) {
                &mut active_archive.as_mut().expect("checked above").1
            } else {
                let opened = File::open(&archive)
                    .with_context(|| format!("opening {}", archive.display()))?;
                active_archive = Some((archive.clone(), opened));
                &mut active_archive.as_mut().expect("just assigned").1
            };
            if archives_seen.insert(archive.clone()) {
                archive_count += 1;
            }
            let raw = read_block(file, source.offset, source.source_size)?;
            decode_source_block(&source, &raw)
        })();
        match result {
            Ok((payload, codec)) => {
                let len = payload.len() as u32;
                cache_writer
                    .write_all(&payload)
                    .with_context(|| format!("writing {}", temporary_cache.display()))?;
                let crc = zlib_rs::crc32::crc32(0, &payload);
                entries.push(DetailedManifestEntry {
                    cache_offset,
                    cache_len: len,
                    decoded_len: source.destination_size,
                    source_offset: source.offset,
                    source_size: source.source_size,
                    crc32: crc,
                    content_path: source.content_path,
                    content_index: source.content_index,
                    first: source.first,
                    source_hash: source_hash(&source.archive, &source),
                    codec,
                    category,
                    priority,
                    bc: source.bc(),
                    shared_interior,
                });
                cache_offset = cache_offset.saturating_add(u64::from(len));
                cache_bytes = cache_bytes.saturating_add(u64::from(len));
                progress_state.categories[category_index].cache_bytes = progress_state
                    .categories[category_index]
                    .cache_bytes
                    .saturating_add(u64::from(len));
            }
            Err(error) => {
                failed += 1;
                progress_state.categories[category_index].failed += 1;
                tracing::warn!(
                    archive = %archive.display(),
                    offset = source.offset,
                    name = %source.name,
                    %error,
                    "texture prewarm: skipping unreadable block"
                );
            }
        }
        progress_state.processed = processed;
        progress_state.cache_bytes = cache_bytes;
        progress_state.failed = failed;
        let category_progress = &mut progress_state.categories[category_index];
        category_progress.ready = category_progress.failed == 0
            && category_progress.processed == category_progress.total;
        progress(&progress_state);
    }

    cache_writer.flush().context("flushing detailed texture cache")?;
    drop(cache_writer);
    if cache_path.exists() {
        std::fs::remove_file(&cache_path)
            .with_context(|| format!("replacing {}", cache_path.display()))?;
    }
    std::fs::rename(&temporary_cache, &cache_path)
        .with_context(|| format!("moving {} into place", temporary_cache.display()))?;

    let manifest = DetailedManifest {
        version: MANIFEST_VERSION,
        created_unix: now_unix(),
        cache_bytes,
        processed_blocks: processed,
        failed_blocks: failed,
        source_archives: archive_count,
        entries,
    };
    write_manifest(cache_dir, &manifest)?;
    progress_state.cache_bytes = cache_bytes;
    progress_state.processed = processed;
    progress_state.failed = failed;
    progress_state.finish();
    progress(&progress_state);
    let categories = manifest.category_entries();
    let category_bytes = manifest.category_bytes();
    Ok(DetailedBuildSummary {
        manifest,
        processed,
        failed,
        cache_bytes,
        categories,
        category_bytes,
    })
}

/// Category totals from the last built or loaded manifest plus source data.
pub fn category_totals(
    cache_dir: &Path,
    game_paths: &[PathBuf],
) -> Result<[u32; 5]> {
    let mut totals = [0u32; 5];
    let mut seen = HashSet::new();
    let mut sources = load_json_sources(cache_dir, game_paths)?;
    sources.extend(load_catalog(cache_dir));
    for entry in sources {
        let Some(archive) = resolve_archive(&entry.archive, game_paths) else {
            continue;
        };
        let key = (
            archive.to_string_lossy().to_ascii_lowercase(),
            entry.offset,
            entry.source_size,
            entry.intermediate_size,
            entry.destination_size,
            entry.options,
            entry.bc(),
        );
        if !seen.insert(key) {
            continue;
        }
        let (category, _, _) = classify(
            if entry.name.is_empty() { &entry.archive } else { &entry.name },
            entry.category,
            entry.priority,
        );
        totals[category.index()] = totals[category.index()].saturating_add(1);
    }
    Ok(totals)
}

/// Reads one manifest-referenced cache block from the cache file.
pub fn read_cache_block_from(
    cache: &mut File,
    entry: &DetailedManifestEntry,
) -> Result<Vec<u8>> {
    cache
        .seek(SeekFrom::Start(entry.cache_offset))
        .with_context(|| format!("seeking to cache offset {}", entry.cache_offset))?;
    if entry.cache_len > MAX_BLOCK_BYTES {
        anyhow::bail!("cache block at {} is too large", entry.cache_offset);
    }
    let mut bytes = vec![0u8; entry.cache_len as usize];
    cache
        .read_exact(&mut bytes)
        .with_context(|| format!("reading cache block at {}", entry.cache_offset))?;
    if zlib_rs::crc32::crc32(0, &bytes) != entry.crc32 {
        anyhow::bail!("cache block at {} failed its CRC check", entry.cache_offset);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "larp-detailed-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn classification_covers_all_five_categories_and_residency_tiers() {
        let cases = [
            ("npc_ped_face_normal", TextureCategory::NpcsCharacters, ResidencyPriority::Vram),
            ("ped_clothing_diffuse", TextureCategory::NpcsCharacters, ResidencyPriority::Vram),
            ("water_ocean_caustic_foam", TextureCategory::WaterFx, ResidencyPriority::Vram),
            ("water_normals", TextureCategory::WaterFx, ResidencyPriority::Vram),
            ("building_trim_decal_roughness", TextureCategory::InteriorsBuildings, ResidencyPriority::Vram),
            ("shared_interior_material", TextureCategory::InteriorsBuildings, ResidencyPriority::Vram),
            ("apartment_room_secondary", TextureCategory::InteriorsBuildings, ResidencyPriority::RamStage),
            ("district_shop_prop", TextureCategory::InteriorsBuildings, ResidencyPriority::RamStage),
            ("vehicle_car_wheel", TextureCategory::Vehicles, ResidencyPriority::Vram),
            ("vehicle_detail_normal", TextureCategory::Vehicles, ResidencyPriority::Vram),
            ("pedestrian_face_cloth", TextureCategory::NpcsCharacters, ResidencyPriority::Vram),
            ("road_surface", TextureCategory::RoadsWorld, ResidencyPriority::Vram),
            ("season_weather", TextureCategory::RoadsWorld, ResidencyPriority::Vram),
            ("carpet_shop_floor", TextureCategory::InteriorsBuildings, ResidencyPriority::RamStage),
            ("roads_asphalt_sidewalk", TextureCategory::RoadsWorld, ResidencyPriority::Vram),
        ];
        for (name, category, priority) in cases {
            let (got, got_priority, _) = classify(name, None, None);
            assert_eq!(got, category, "{name}");
            assert_eq!(got_priority, priority, "{name}");
        }
        let (_, priority, shared) = classify(
            "shared_interior_wall_detail",
            Some(TextureCategory::InteriorsBuildings),
            None,
        );
        assert_eq!(priority, ResidencyPriority::Vram);
        assert!(shared);
        let (_, priority, _) = classify(
            "interior_detail",
            Some(TextureCategory::InteriorsBuildings),
            Some(ResidencyPriority::RamStage),
        );
        assert_eq!(priority, ResidencyPriority::RamStage);
    }

    #[test]
    fn binary_manifest_round_trips_offsets_and_categories() -> Result<()> {
        let dir = temp_dir("manifest");
        let entry = DetailedManifestEntry {
            cache_offset: 128,
            cache_len: 64,
            decoded_len: 64,
            source_offset: 4096,
            source_size: 96,
            crc32: 0x1234_5678,
            content_path: 1,
            content_index: 2,
            first: 3,
            source_hash: [7; 24],
            codec: CacheCodec::Bc7,
            category: TextureCategory::NpcsCharacters,
            priority: ResidencyPriority::Vram,
            bc: 7,
            shared_interior: false,
        };
        std::fs::create_dir_all(dir.join("textures"))?;
        std::fs::write(DetailedManifest::cache_path(&dir), vec![0u8; 256])?;
        let manifest = DetailedManifest {
            version: MANIFEST_VERSION,
            created_unix: 42,
            cache_bytes: 256,
            processed_blocks: 1,
            failed_blocks: 0,
            source_archives: 1,
            entries: vec![entry],
        };
        write_manifest(&dir, &manifest)?;
        let loaded = load_manifest(&dir)?.expect("manifest");
        assert_eq!(loaded, manifest);
        assert_eq!(loaded.category_entries()[TextureCategory::NpcsCharacters.index()], 1);
        assert_eq!(loaded.category_bytes()[TextureCategory::NpcsCharacters.index()], 64);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn offline_pass_decodes_zlib_blocks_and_reports_category_progress() -> Result<()> {
        let dir = temp_dir("offline");
        let archive = dir.join("pack.rpf");
        // Python zlib.compress(b"hello hello hello hello") with three extra bytes.
        let inflated: [u8; 19] = [
            0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68,
            0x03, 0x08, 0xb1, 0x00, 0x00, 0x00,
        ];
        let payload = b"hello hello hello hello";
        let mut archive_bytes = vec![0xa5u8; 64];
        let offset = archive_bytes.len() as u64;
        archive_bytes.extend_from_slice(&inflated);
        archive_bytes.extend_from_slice(&[0x5au8; 32]);
        std::fs::write(&archive, &archive_bytes)?;
        let source = vec![DetailedSourceEntry {
            archive: archive.to_string_lossy().to_string(),
            name: "water_ocean_caustic".into(),
            offset,
            source_size: inflated.len() as u32,
            destination_size: payload.len() as u32,
            options: 1,
            ..Default::default()
        }];
        std::fs::create_dir_all(dir.join("textures"))?;
        std::fs::write(
            DetailedManifest::source_path(&dir),
            serde_json::to_vec(&source)?,
        )?;
        let mut progress_lines = Vec::new();
        let summary = prewarm_detailed(&dir, &[], |progress| {
            progress_lines.push(progress.clone());
        })?;
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.processed, 1);
        assert_eq!(summary.cache_bytes, payload.len() as u64);
        assert_eq!(summary.manifest.entries.len(), 1);
        assert_eq!(summary.manifest.entries[0].cache_offset, 0);
        assert_eq!(summary.manifest.entries[0].cache_len, payload.len() as u32);
        assert_eq!(summary.manifest.entries[0].category, TextureCategory::WaterFx);
        assert!(progress_lines.last().unwrap().finished);
        assert!(progress_lines.last().unwrap().categories[TextureCategory::WaterFx.index()].ready);
        let mut cache = File::open(DetailedManifest::cache_path(&dir))?;
        let decoded = read_cache_block_from(&mut cache, &summary.manifest.entries[0])?;
        assert_eq!(decoded.as_slice(), payload.as_slice());
        let loaded = load_manifest(&dir)?.expect("manifest");
        assert_eq!(loaded.entries.len(), 1);
        drop(cache);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn corrupt_block_is_counted_as_failure_and_cache_stays_consistent() -> Result<()> {
        let dir = temp_dir("bad");
        let archive = dir.join("pack.rpf");
        std::fs::write(&archive, b"not zlib at all")?;
        std::fs::create_dir_all(dir.join("textures"))?;
        let source = vec![DetailedSourceEntry {
            archive: archive.to_string_lossy().to_string(),
            name: "npc_face".into(),
            offset: 0,
            source_size: 10,
            destination_size: 32,
            options: 1,
            ..Default::default()
        }];
        std::fs::write(
            DetailedManifest::source_path(&dir),
            serde_json::to_vec(&source)?,
        )?;
        let summary = prewarm_detailed(&dir, &[], |_| {})?;
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.processed, 1);
        assert!(summary.manifest.entries.is_empty());
        assert_eq!(load_manifest(&dir)?.expect("manifest").failed_blocks, 1);
        // A short delay keeps the temp directory name distinct on coarse clocks.
        std::thread::sleep(Duration::from_millis(1));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn write_dstorage(dir: &Path, entries: &[(&str, &[u8], [u8; 48])]) {
        let dstorage = dir.join("dstorage");
        std::fs::create_dir_all(&dstorage).unwrap();
        let mut data = vec![0u8; DSTORAGE_HEADER as usize];
        data[..DSTORAGE_MAGIC.len()].copy_from_slice(DSTORAGE_MAGIC);
        let mut index = vec![0u8; DSTORAGE_HEADER as usize];
        index[..DSTORAGE_MAGIC.len()].copy_from_slice(DSTORAGE_MAGIC);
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
            let crc = zlib_rs::crc32::crc32(0, payload);
            record[DSTORAGE_KEY + 16..DSTORAGE_KEY + 20].copy_from_slice(&crc.to_le_bytes());
            let own = zlib_rs::crc32::crc32(0, &record[..DSTORAGE_RECORD - 4]);
            record[DSTORAGE_RECORD - 4..].copy_from_slice(&own.to_le_bytes());
            index.extend_from_slice(&record);
        }
        std::fs::write(dstorage.join("data.bin"), data).unwrap();
        std::fs::write(dstorage.join("index.bin"), index).unwrap();
    }

    fn dstorage_key(offset: u64, size: u32, decoding: u32) -> [u8; 48] {
        let mut key = [0u8; 48];
        key[0..8].copy_from_slice(&7u64.to_le_bytes());
        key[24..32].copy_from_slice(&offset.to_le_bytes());
        key[32..36].copy_from_slice(&size.to_le_bytes());
        key[36..40].copy_from_slice(&size.to_le_bytes());
        key[40..44].copy_from_slice(&size.to_le_bytes());
        key[44..48].copy_from_slice(&decoding.to_le_bytes());
        key
    }

    #[test]
    fn existing_dstorage_entries_register_as_completed_textures() -> Result<()> {
        let dir = temp_dir("dstorage");
        write_dstorage(
            &dir,
            &[
                (r"g:\.\data\vfx\water_surface", b"water", [1; 48]),
                (r"g:\.\data\vehicles\car_body", b"vehicle-payload", [2; 48]),
            ],
        );
        let summary = existing_dstorage_summary(&dir);
        assert_eq!(summary.entries, 2);
        assert_eq!(summary.decoded_bytes, 20);
        assert_eq!(summary.categories[TextureCategory::WaterFx.index()], 1);
        assert_eq!(summary.categories[TextureCategory::Vehicles.index()], 1);
        let mut progress_lines = Vec::new();
        let built = prewarm_detailed(&dir, &[], |progress| progress_lines.push(progress.clone()))?;
        assert_eq!(built.processed, 2);
        assert_eq!(built.failed, 0);
        assert_eq!(built.manifest.entries.len(), 2);
        assert_eq!(built.manifest.source_archives, 2);
        assert_eq!(built.categories[TextureCategory::WaterFx.index()], 1);
        assert_eq!(built.categories[TextureCategory::Vehicles.index()], 1);
        let last = progress_lines.last().unwrap();
        assert!(last.finished);
        assert!(last.categories[TextureCategory::WaterFx.index()].ready);
        assert!(last.categories[TextureCategory::Vehicles.index()].ready);
        let loaded = load_manifest(&dir)?.expect("manifest");
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.source_archives, 2);
        assert_eq!(loaded.entries[0].crc32, zlib_rs::crc32::crc32(0, b"water"));
        assert_eq!(loaded.entries[1].crc32, zlib_rs::crc32::crc32(0, b"vehicle-payload"));
        let mut cache = File::open(DetailedManifest::cache_path(&dir))?;
        for entry in &loaded.entries {
            let payload = read_cache_block_from(&mut cache, entry)?;
            assert_eq!(zlib_rs::crc32::crc32(0, &payload), entry.crc32);
        }
        drop(cache);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn dstorage_fallback_manifest_serializes_entries_categories_and_archives() -> Result<()> {
        let dir = temp_dir("dstorage-manifest");
        let key_npc = dstorage_key(4096, 8, 14);
        let key_water = dstorage_key(8192, 9, 15);
        let key_vehicle = dstorage_key(12288, 11, 1);
        write_dstorage(
            &dir,
            &[
                (r"g:\.\data\peds\npc_face", b"npc-face", key_npc),
                (r"g:\.\data\vfx\water_ocean", b"water-fx!", key_water),
                (r"g:\.\data\vehicles\car_body", b"car-body!!!", key_vehicle),
            ],
        );
        let built = prewarm_detailed(&dir, &[], |_| {})?;
        assert_eq!(built.processed, 3);
        assert_eq!(built.failed, 0);
        assert_eq!(built.manifest.entries.len(), 3);
        assert_eq!(built.manifest.source_archives, 3);
        assert_eq!(built.manifest.cache_bytes, 28);
        assert_eq!(built.manifest.processed_blocks, 3);
        let npc = built
            .manifest
            .entries
            .iter()
            .find(|entry| entry.category == TextureCategory::NpcsCharacters)
            .expect("NPC entry");
        assert_eq!(npc.source_offset, 4096);
        assert_eq!(npc.source_size, 8);
        assert_eq!(npc.codec, CacheCodec::Bc7);
        assert_eq!(npc.bc, 7);
        assert_eq!(npc.crc32, zlib_rs::crc32::crc32(0, b"npc-face"));
        let water = built
            .manifest
            .entries
            .iter()
            .find(|entry| entry.category == TextureCategory::WaterFx)
            .expect("water entry");
        assert_eq!(water.bc, 7);
        assert_eq!(water.crc32, zlib_rs::crc32::crc32(0, b"water-fx!"));
        let loaded = load_manifest(&dir)?.expect("manifest");
        assert_eq!(loaded.entries, built.manifest.entries);
        assert_eq!(
            loaded.category_entries(),
            [0, 1, 1, 0, 1],
            "vehicle, NPC and water rows are in the header"
        );
        let mut cache = File::open(DetailedManifest::cache_path(&dir))?;
        for entry in &loaded.entries {
            let payload = read_cache_block_from(&mut cache, entry)?;
            assert_eq!(zlib_rs::crc32::crc32(0, &payload), entry.crc32);
        }
        drop(cache);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn request_catalog_parses_archive_name_and_decoding_options() {
        let text = b"# larp dstorage request catalog v1\n\
            F:/game/packs.rpf\tped_face_normal\t1000\t7\t4096\t512\t0\t16384\t0x2\n";
        let entries = parse_request_catalog(text);
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.archive, "F:/game/packs.rpf");
        assert_eq!(entry.name, "ped_face_normal");
        assert_eq!(entry.offset, 4096);
        assert_eq!(entry.source_size, 512);
        assert_eq!(entry.destination_size, 16384);
        assert_eq!(entry.bc(), 1);
        assert!(!entry.zlib());
    }

    #[test]
    fn virtual_archive_tails_strip_drives_and_reject_escapes() {
        assert_eq!(
            virtual_archive_tail(r"g:\.\data\roads\pack.rpf"),
            Some(PathBuf::from("data/roads/pack.rpf"))
        );
        assert_eq!(
            virtual_archive_tail(r"\\?\G:\data\vehicles\pack.rpf"),
            Some(PathBuf::from("data/vehicles/pack.rpf"))
        );
        assert_eq!(
            virtual_archive_tail(r"g:\data\roads\..\shared\pack.rpf"),
            Some(PathBuf::from("data/shared/pack.rpf"))
        );
        assert_eq!(virtual_archive_tail(r"g:\..\outside\pack.rpf"), None);
        assert_eq!(virtual_archive_tail(r"g:\data\..\..\outside.rpf"), None);
        assert_eq!(virtual_archive_tail("G:/data/stream/bad:name.rpf"), None);
    }

    #[test]
    fn virtual_catalog_archives_build_complete_detailed_and_core_manifests() -> Result<()> {
        let dir = temp_dir("virtual-catalog");
        let game = dir.join("game");
        let inflated: [u8; 19] = [
            0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68,
            0x03, 0x08, 0xb1, 0x00, 0x00, 0x00,
        ];
        let payload = b"hello hello hello hello";
        let cases = [
            ("data/roads/roads-world.rpf", r"g:\.\data\roads\roads-world.rpf", "road_asphalt"),
            ("data/vehicles/vehicles.rpf", r"\\?\G:\data\vehicles\vehicles.rpf", "vehicle_car_body"),
            ("data/npcs/characters.rpf", r"g:\.\data\npcs\characters.rpf", "npc_face_normal"),
            (
                "data/interiors/buildings.rpf",
                r"g:\.\data\interiors\buildings.rpf",
                "building_trim_detail",
            ),
            ("data/water/fx.rpf", r"g:\.\data\water\fx.rpf", "water_ocean_caustic"),
        ];
        let mut catalog = String::from("# larp dstorage request catalog v1\n");
        for (relative, virtual_path, name) in cases {
            let archive = game.join(relative);
            if let Some(parent) = archive.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut bytes = vec![0xa5u8; 64];
            bytes.extend_from_slice(&inflated);
            std::fs::write(&archive, bytes)?;
            catalog.push_str(&format!(
                "{virtual_path}\t{name}\t1000\t7\t64\t{}\t0\t{}\t1\n",
                inflated.len(),
                payload.len()
            ));
        }
        let dstorage = dir.join("dstorage");
        std::fs::create_dir_all(&dstorage)?;
        std::fs::write(dstorage.join(REQUEST_CATALOG_FILE), catalog)?;

        let summary = prewarm_detailed(&dir, &[game], |_| {})?;
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.processed, 5);
        assert_eq!(summary.manifest.entries.len(), 5);
        assert_eq!(summary.manifest.source_archives, 5);
        assert_eq!(summary.categories, [1u32; 5]);
        assert_eq!(summary.category_bytes, [payload.len() as u64; 5]);
        let expected_crc = zlib_rs::crc32::crc32(0, payload);
        let mut hashes = HashSet::new();
        for (index, entry) in summary.manifest.entries.iter().enumerate() {
            assert_eq!(entry.cache_offset, index as u64 * payload.len() as u64);
            assert_eq!(entry.cache_len, payload.len() as u32);
            assert_eq!(entry.source_offset, 64);
            assert_eq!(entry.source_size, inflated.len() as u32);
            assert_eq!(entry.crc32, expected_crc);
            assert_eq!(entry.codec, CacheCodec::Native);
            assert_eq!(entry.bc, 0);
            assert!(hashes.insert(entry.source_hash), "each source has its own archive hash");
        }
        let loaded = load_manifest(&dir)?.expect("detailed manifest");
        assert_eq!(loaded.entries, summary.manifest.entries);
        let mut cache = File::open(DetailedManifest::cache_path(&dir))?;
        for entry in &loaded.entries {
            assert_eq!(read_cache_block_from(&mut cache, entry)?.as_slice(), payload.as_slice());
        }
        drop(cache);

        let sample = super::super::MemorySample {
            vram_budget: 8 << 30,
            vram_used: 0,
            dedicated_vram: 0,
            free_ram: 16 << 30,
        };
        let core = super::super::write_manifest(&dir, sample)?;
        assert_eq!(core.entries.len(), 5, "core entries derive from all detailed rows");
        let core_loaded = super::super::load_manifest(&dir)?.expect("core manifest");
        assert_eq!(core_loaded.entries.len(), 5);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
