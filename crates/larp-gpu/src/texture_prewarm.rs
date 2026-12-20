//! Unified Shader, Pipeline & Detailed Texture Prewarm guardrails.
//!
//! Stage 3 is a two-tier pipeline:
//! 1. Offline SSD pass (`detailed::prewarm_detailed`): scan archive-backed
//!    texture block descriptors, pre-decode console BCPack/Zlib blocks into
//!    GPU-ready cache blocks, and record every block offset in the binary
//!    `detailed-textures-manifest.bin`. This pass has no VRAM limit, so 100%
//!    of the discovered detailed texture blocks are prepared on disk.
//! 2. Startup selection pass (`startup_preload`): query the live DXGI local
//!    budget and free physical RAM, choose the VRAM tier (8 GB, 12 GB or
//!    12 GB+), and size the combined Core + Detailed pool from that tier:
//!    - 8 GB tier (DXGI budget <= 9 GB): 38% cap, 64 KiB tile-rounded
//!      mip-tail cost estimates, Mip 0/1 first for roads, signs, vehicles and
//!      NPCs, distant prop textures capped at Mip 1.
//!    - 12 GB tier (9.1-13 GB budget): 52% cap, pinned System RAM staging from
//!      6 GiB free RAM up to 3.5 GiB.
//!    - 12 GB+ tier (> 13 GB budget): 62% cap, Mip 0 locked for selected
//!      city districts, interiors, water and NPCs, LRU eviction paused until
//!      VRAM utilization passes 90%.
//!    The launcher's Auto-Optimizer can still select an explicit percentage
//!    through `LARP_PREWARM_VRAM_PERCENT` (30%-62%).

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub mod detailed;
pub use detailed::{
    CacheCodec, CategoryProgress, DetailedBuildSummary, DetailedManifest, DetailedManifestEntry,
    DetailedProgress, ResidencyPriority, TextureCategory as Category,
};

/// DXGI budget boundary between the 8 GB and 12 GB tiers (inclusive).
pub const COMPACT_VRAM_MAX_BUDGET: u64 = 9 << 30;
/// DXGI budget boundary between the 12 GB and 12 GB+ tiers (inclusive).
pub const STANDARD_VRAM_MAX_BUDGET: u64 = 13 << 30;
/// Combined pool shares for the three VRAM tiers.
pub const VRAM_PERCENT_COMPACT: u64 = 38;
pub const VRAM_PERCENT_STANDARD: u64 = 52;
pub const VRAM_PERCENT_ENTHUSIAST: u64 = 62;
/// Legacy target share retained for callers that still name it.
pub const CORE_VRAM_PERCENT: u64 = 42;
/// Minimum and maximum allowed combined VRAM shares.
pub const VRAM_PERCENT_MIN: u64 = 30;
pub const VRAM_PERCENT_MAX: u64 = 62;
/// Enthusiast tier pauses LRU eviction until VRAM use passes this percent.
pub const ENTHUSIAST_LRU_THRESHOLD_PERCENT: u32 = 90;
fn configured_vram_percent(tier: VramTier) -> u64 {
    std::env::var("LARP_PREWARM_VRAM_PERCENT")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map(|percent| percent.clamp(VRAM_PERCENT_MIN, VRAM_PERCENT_MAX))
        .unwrap_or_else(|| tier.vram_percent())
}

fn configured_ram_min_free() -> u64 {
    match std::env::var("LARP_PREWARM_RAM_STAGING").as_deref() {
        Ok("0") => u64::MAX,
        _ => RAM_CACHE_MIN_FREE,
    }
}

/// Free physical RAM threshold for the pinned RAM staging cache (6 GiB).
pub const RAM_CACHE_MIN_FREE: u64 = 6 << 30;

/// Upper bound for the pinned RAM staging cache (3.5 GiB).
pub const RAM_CACHE_MAX: u64 = 3584 << 20;

/// Tile granularity used to round mip-tail VRAM cost estimates.
pub const TILED_MIP_TAIL_TILE_BYTES: u64 = 64 << 10;
/// Per-texture placement alignment accounted for when mip tails are not tile-rounded.
pub const TEXTURE_PLACEMENT_ALIGNMENT_BYTES: u64 = 4 << 20;

/// VRAM tier selected from the live DXGI budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VramTier {
    /// 8 GB cards: DXGI budget at or below 9 GB.
    Compact8Gb,
    /// 12 GB cards (for example RTX 4070): budget above 9 GB through 13 GB.
    Standard12Gb,
    /// 16-32 GB+ cards: budget above 13 GB.
    Enthusiast,
}

impl VramTier {
    /// Classifies one DXGI budget (bytes).
    pub fn for_budget(budget: u64) -> Self {
        if budget <= COMPACT_VRAM_MAX_BUDGET {
            Self::Compact8Gb
        } else if budget <= STANDARD_VRAM_MAX_BUDGET {
            Self::Standard12Gb
        } else {
            Self::Enthusiast
        }
    }

    /// Combined Core + Detailed pool share for this tier, in percent.
    pub fn vram_percent(self) -> u64 {
        match self {
            Self::Compact8Gb => VRAM_PERCENT_COMPACT,
            Self::Standard12Gb => VRAM_PERCENT_STANDARD,
            Self::Enthusiast => VRAM_PERCENT_ENTHUSIAST,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Compact8Gb => "compact-8gb",
            Self::Standard12Gb => "standard-12gb",
            Self::Enthusiast => "enthusiast",
        }
    }

    /// 64 KiB tile-rounded mip-tail cost estimates (8 GB tier).
    pub fn tiled_mip_tail_packing(self) -> bool {
        self == Self::Compact8Gb
    }

    /// Pinned System RAM staging is enabled from 6 GiB free RAM upward on the
    /// 12 GB and 12 GB+ tiers. The 8 GB tier stays VRAM-only.
    pub fn ram_staging_allowed(self) -> bool {
        self != Self::Compact8Gb
    }

    /// Lock Mip 0 of city districts, interiors, water and NPCs (12 GB+ tier).
    pub fn lock_mip0(self) -> bool {
        self == Self::Enthusiast
    }

    /// LRU eviction threshold in percent; zero keeps the default 88% target.
    pub fn lru_eviction_threshold_percent(self) -> u32 {
        if self == Self::Enthusiast {
            ENTHUSIAST_LRU_THRESHOLD_PERCENT
        } else {
            0
        }
    }
}

/// Rounds one sub-resource mip tail up to a whole 64 KiB D3D12 tile.
pub fn packed_mip_tail_bytes(bytes: u64) -> u64 {
    let bytes = bytes.max(1);
    let tiles = bytes.div_ceil(TILED_MIP_TAIL_TILE_BYTES);
    tiles.saturating_mul(TILED_MIP_TAIL_TILE_BYTES)
}

/// Per-texture cost with the 4 MiB placement alignment used for unpacked comparison.
pub fn unpacked_placement_bytes(bytes: u64) -> u64 {
    let bytes = bytes.max(1);
    let slots = bytes.div_ceil(TEXTURE_PLACEMENT_ALIGNMENT_BYTES);
    slots.saturating_mul(TEXTURE_PLACEMENT_ALIGNMENT_BYTES)
}

/// Resident VRAM cost for one texture under `tier`.
pub fn resident_bytes(bytes: u64, tier: VramTier) -> u64 {
    if tier.tiled_mip_tail_packing() {
        packed_mip_tail_bytes(bytes)
    } else {
        bytes
    }
}

/// Legacy JSON Core Texture Manifest format version.
pub const MANIFEST_VERSION: u32 = 1;
/// File name of the legacy Core World Texture Prewarm Manifest.
pub const MANIFEST_FILE: &str = "core-textures-v1.json";
/// Optional legacy source list.
pub const SOURCE_FILE: &str = "core-textures-source-v1.json";

/// One legacy core texture entry. `content_path` and `content_index` match
/// the mip store's content name (`larp-gpu` `mips::Content`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreTextureEntry {
    pub content_path: u32,
    pub content_index: u32,
    #[serde(default)]
    pub first: u32,
    pub category: Category,
    pub bytes: u64,
}

/// Memory figures used to size the combined Core + Detailed pool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemorySample {
    /// Live DXGI local budget for this process, in bytes.
    pub vram_budget: u64,
    /// Live DXGI local current usage, in bytes.
    pub vram_used: u64,
    /// Adapter dedicated memory, used when DXGI reports no budget.
    pub dedicated_vram: u64,
    /// Free physical system RAM, in bytes.
    pub free_ram: u64,
}

impl MemorySample {
    /// Bytes the process can still allocate on the card.
    pub fn available_vram(self) -> u64 {
        if self.vram_budget > 0 {
            self.vram_budget.saturating_sub(self.vram_used)
        } else {
            self.dedicated_vram
        }
    }

    /// DXGI budget used to choose the VRAM tier.
    pub fn dxgi_budget(self) -> u64 {
        if self.vram_budget > 0 {
            self.vram_budget
        } else {
            self.dedicated_vram
        }
    }
}

/// Category cap inside the legacy manifest and the runtime pool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPlan {
    pub category: Category,
    pub share_percent: u32,
    pub cap_bytes: u64,
    pub entries: u32,
}

/// Guardrail result for one live memory sample.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorePoolPlan {
    pub available_vram: u64,
    /// Live-VRAM cap for the chosen tier (38%, 52% or 62%).
    pub vram_cap_bytes: u64,
    /// Bytes left for gameplay streaming after the pool cap.
    pub vram_headroom_bytes: u64,
    pub combined_vram_percent: u32,
    pub free_ram: u64,
    /// VRAM tier chosen from the DXGI budget.
    pub tier: VramTier,
    /// 64 KiB tile-rounded mip-tail cost estimates (8 GB tier).
    pub tiled_mip_tail_packing: bool,
    pub mip_tail_tile_bytes: u64,
    /// Lock Mip 0 of city districts, interiors, water and NPCs (12 GB+ tier).
    pub lock_mip0: bool,
    /// Disable LRU eviction until VRAM utilization passes this percent.
    pub lru_eviction_threshold_percent: u32,
    /// True when free physical RAM is at least the staging threshold (6 GiB).
    pub ram_cache: bool,
    pub ram_cache_bytes: u64,
    /// Per-category caps, in [`Category::ALL`] order.
    pub category_caps: [u64; 5],
}

/// Sizes the combined Core + Detailed Texture Pool from one live memory sample.
///
/// Returns `None` when VRAM cannot be measured. Free RAM is optional: a
/// missing value simply disables the RAM staging cache.
pub fn plan(sample: MemorySample) -> Option<CorePoolPlan> {
    let available = sample.available_vram();
    if available == 0 {
        return None;
    }
    let tier = VramTier::for_budget(sample.dxgi_budget());
    let percent = configured_vram_percent(tier);
    let cap = available.saturating_mul(percent) / 100;
    if cap == 0 {
        return None;
    }
    debug_assert!(cap <= available * VRAM_PERCENT_MAX / 100);
    let ram_cache = tier.ram_staging_allowed() && sample.free_ram >= configured_ram_min_free();
    let ram_cache_bytes = if ram_cache {
        cap.min(sample.free_ram / 4).min(RAM_CACHE_MAX)
    } else {
        0
    };
    let mut category_caps = [0u64; 5];
    let mut used = 0u64;
    for (index, category) in Category::ALL.iter().enumerate() {
        let value = if index + 1 == Category::ALL.len() {
            cap.saturating_sub(used)
        } else {
            cap.saturating_mul(category.share_bps()) / 10_000
        };
        category_caps[index] = value;
        used = used.saturating_add(value).min(cap);
    }
    Some(CorePoolPlan {
        available_vram: available,
        vram_cap_bytes: cap,
        vram_headroom_bytes: available.saturating_sub(cap),
        combined_vram_percent: percent as u32,
        free_ram: sample.free_ram,
        tier,
        tiled_mip_tail_packing: tier.tiled_mip_tail_packing(),
        mip_tail_tile_bytes: if tier.tiled_mip_tail_packing() {
            TILED_MIP_TAIL_TILE_BYTES
        } else {
            0
        },
        lock_mip0: tier.lock_mip0(),
        lru_eviction_threshold_percent: tier.lru_eviction_threshold_percent(),
        ram_cache,
        ram_cache_bytes,
        category_caps,
    })
}

/// Queries the live DXGI local budget/usage and free system RAM.
///
/// After the gameplay device exists this uses that device's live DXGI
/// adapter budget; during offline preparation it uses the offline host.
pub fn query_memory() -> Option<MemorySample> {
    let live = crate::host::live_vram();
    let dedicated = crate::host::offline_adapter_vram();
    let free_ram = crate::host::available_physical_ram().unwrap_or(0);
    let (vram_budget, vram_used) = live.unwrap_or((0, 0));
    if vram_budget == 0 && dedicated == 0 {
        return None;
    }
    Some(MemorySample { vram_budget, vram_used, dedicated_vram: dedicated, free_ram })
}

/// Legacy JSON Core World Texture Prewarm Manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreTextureManifest {
    pub version: u32,
    pub mode: String,
    pub created_unix: u64,
    pub vram_budget_bytes: u64,
    pub vram_used_bytes: u64,
    pub vram_available_bytes: u64,
    pub vram_cap_bytes: u64,
    pub free_ram_bytes: u64,
    pub ram_cache: bool,
    pub ram_cache_bytes: u64,
    pub categories: Vec<CategoryPlan>,
    pub entries: Vec<CoreTextureEntry>,
    pub total_bytes: u64,
}

/// Builds a legacy manifest from a memory sample and optional core entries.
pub fn manifest_for(
    sample: MemorySample,
    entries: &[CoreTextureEntry],
    created_unix: u64,
) -> Option<CoreTextureManifest> {
    let plan = plan(sample)?;
    let mut totals = [0u64; 5];
    let mut counts = [0u32; 5];
    let mut selected = Vec::new();
    for entry in entries {
        let index = Category::ALL.iter().position(|c| *c == entry.category)?;
        let cap = plan.category_caps[index];
        if entry.bytes > cap.saturating_sub(totals[index]) {
            continue;
        }
        totals[index] = totals[index].saturating_add(entry.bytes);
        counts[index] += 1;
        selected.push(*entry);
    }
    let total_bytes = totals.iter().sum::<u64>();
    if total_bytes > plan.vram_cap_bytes {
        return None;
    }
    let categories = Category::ALL
        .iter()
        .enumerate()
        .map(|(index, category)| CategoryPlan {
            category: *category,
            share_percent: (category.share_bps() / 100) as u32,
            cap_bytes: plan.category_caps[index],
            entries: counts[index],
        })
        .collect();
    Some(CoreTextureManifest {
        version: MANIFEST_VERSION,
        mode: "complete-core".into(),
        created_unix,
        vram_budget_bytes: sample.vram_budget,
        vram_used_bytes: sample.vram_used,
        vram_available_bytes: plan.available_vram,
        vram_cap_bytes: plan.vram_cap_bytes,
        free_ram_bytes: sample.free_ram,
        ram_cache: plan.ram_cache,
        ram_cache_bytes: plan.ram_cache_bytes,
        categories,
        entries: selected,
        total_bytes,
    })
}

pub fn manifest_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("textures").join(MANIFEST_FILE)
}

pub fn source_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join("textures").join(SOURCE_FILE)
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_secs())
}

fn core_entries_from_detailed(manifest: &DetailedManifest) -> Vec<CoreTextureEntry> {
    let mut candidates: Vec<&DetailedManifestEntry> = manifest
        .entries
        .iter()
        .filter(|entry| entry.priority == ResidencyPriority::Vram && entry.cache_len > 0)
        .collect();
    // Fill the core tier with characters, water, interiors, roads and vehicles
    // first so it stays useful even on a small VRAM budget.
    candidates.sort_by_key(|entry| {
        let rank = match entry.category {
            Category::NpcsCharacters => 0,
            Category::WaterFx => 1,
            Category::InteriorsBuildings if entry.shared_interior => 2,
            Category::InteriorsBuildings => 3,
            Category::RoadsWorld => 4,
            Category::Vehicles => 5,
        };
        (rank, entry.cache_len)
    });
    candidates
        .into_iter()
        .map(|entry| CoreTextureEntry {
            content_path: entry.content_path,
            content_index: entry.content_index,
            first: entry.first,
            category: entry.category,
            bytes: u64::from(entry.cache_len),
        })
        .collect()
}

/// Builds and writes the legacy JSON manifest for `cache_dir`.
pub fn write_manifest(cache_dir: &Path, sample: MemorySample) -> Result<CoreTextureManifest> {
    let source = source_path(cache_dir);
    let mut entries: Vec<CoreTextureEntry> = match std::fs::read(&source) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("reading {}", source.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => load_manifest(cache_dir)
            .ok()
            .flatten()
            .map(|manifest| manifest.entries)
            .unwrap_or_default(),
        Err(error) => return Err(error).with_context(|| format!("reading {}", source.display())),
    };
    if entries.is_empty() {
        if let Ok(Some(detailed)) = detailed::load_manifest(cache_dir) {
            entries = core_entries_from_detailed(&detailed);
        }
    }
    let manifest = manifest_for(sample, &entries, now_unix())
        .context("no usable DXGI VRAM budget for the Core Texture Pool")?;
    let path = manifest_path(cache_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    std::fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
    Ok(manifest)
}

/// True when the legacy core source JSON or an existing core manifest already
/// lists explicit entries. Without one, Stage 3 derives the core tier from
/// the newly written detailed manifest after detailed prewarm finishes.
pub fn has_explicit_core_entries(cache_dir: &Path) -> bool {
    let source_has_entries = std::fs::read(source_path(cache_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<CoreTextureEntry>>(&bytes).ok())
        .is_some_and(|entries| !entries.is_empty());
    source_has_entries
        || load_manifest(cache_dir)
            .ok()
            .flatten()
            .is_some_and(|manifest| !manifest.entries.is_empty())
}

/// Reads the legacy JSON manifest.
pub fn load_manifest(cache_dir: &Path) -> Result<Option<CoreTextureManifest>> {
    let path = manifest_path(cache_dir);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let manifest: CoreTextureManifest = serde_json::from_slice(&bytes)
        .with_context(|| format!("parsing {}", path.display()))?;
    if manifest.version != MANIFEST_VERSION || manifest.mode != "complete-core" {
        anyhow::bail!("{} is not a Core Texture Prewarm Manifest", path.display());
    }
    Ok(Some(manifest))
}

/// Live startup status after the combined Core + Detailed preload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorePreloadStatus {
    pub vram_available_bytes: u64,
    pub vram_cap_bytes: u64,
    pub vram_headroom_bytes: u64,
    pub combined_vram_percent: u32,
    pub free_ram_bytes: u64,
    /// VRAM tier chosen for this launch.
    pub vram_tier: VramTier,
    /// True when 64 KiB tile-rounded mip-tail cost estimates are active.
    pub tiled_mip_tail_packing: bool,
    pub mip_tail_tile_bytes: u64,
    /// Total tile-rounded mip-tail bytes and the unpacked 4 MiB-aligned comparison.
    pub mip_tail_packed_bytes: u64,
    pub mip_tail_unpacked_bytes: u64,
    /// True when Mip 0 is locked for resident city/interior/water/NPC textures.
    pub mip0_locked: bool,
    pub lru_eviction_threshold_percent: u32,
    /// True when secondary detail blocks were staged in System RAM.
    pub ram_cache: bool,
    /// True when the System RAM staging pages were locked with VirtualLock.
    pub ram_cache_pinned: bool,
    /// Bytes actually loaded into the committed System RAM staging buffer.
    pub ram_cache_bytes: u64,
    /// Legacy core manifest entries plus detailed manifest entries.
    pub manifest_entries: u32,
    /// Core entries plus detailed VRAM-tier entries selected for residency.
    pub selected_entries: u32,
    /// Budgeted combined Core + Detailed VRAM bytes, never above the cap.
    pub selected_bytes: u64,
    pub core_entries: u32,
    pub core_bytes: u64,
    pub detailed_entries: u32,
    pub detailed_vram_entries: u32,
    pub detailed_vram_bytes: u64,
    pub ram_staged_entries: u32,
    pub detail_cache_bytes: u64,
}

/// Committed System RAM staging buffer. On Windows its pages are locked in
/// the working set when `VirtualLock` succeeds; otherwise the pages remain
/// committed and resident until replaced or dropped.
struct PinnedStaging {
    bytes: Vec<u8>,
    locked: bool,
}

impl PinnedStaging {
    fn new() -> Self {
        Self { bytes: Vec::new(), locked: false }
    }

    fn try_push(&mut self, payload: &[u8]) -> bool {
        if self.bytes.try_reserve(payload.len()).is_err() {
            return false;
        }
        self.bytes.extend_from_slice(payload);
        true
    }

    fn lock_pages(&mut self) {
        #[cfg(windows)]
        if !self.bytes.is_empty() {
            // SAFETY: the Vec owns this live allocation for the call duration.
            self.locked = unsafe {
                windows_sys::Win32::System::Memory::VirtualLock(
                    self.bytes.as_ptr().cast(),
                    self.bytes.len(),
                )
            } != 0;
        }
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    fn is_pinned(&self) -> bool {
        self.locked
    }
}

impl Drop for PinnedStaging {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.locked {
            // SAFETY: unlocks the same live allocation locked in `lock_pages`.
            unsafe {
                windows_sys::Win32::System::Memory::VirtualUnlock(
                    self.bytes.as_ptr().cast(),
                    self.bytes.len(),
                );
            }
        }
    }
}

struct Runtime {
    status: CorePreloadStatus,
    /// Pinned System RAM staging cache. Its bytes are copied from the disk
    /// cache blocks of secondary interior/district detail textures.
    staging: Mutex<PinnedStaging>,
}

static ACTIVE: Mutex<Option<Runtime>> = Mutex::new(None);

/// Last startup preload status, if any manifest was loaded for this run.
pub fn status() -> Option<CorePreloadStatus> {
    ACTIVE
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .map(|runtime| runtime.status.clone())
}

/// Bytes currently held in the pinned System RAM staging cache.
pub fn staged_cache_bytes() -> u64 {
    ACTIVE
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .map_or(0, |runtime| {
            runtime
                .staging
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .len() as u64
        })
}

fn texture_key(
    content_path: u32,
    content_index: u32,
    first: u32,
    category: Category,
    bytes: u64,
) -> (u32, u32, u32, Category, u64) {
    (content_path, content_index, first, category, bytes)
}

fn locks_mip0(category: Category) -> bool {
    !matches!(category, Category::Vehicles)
}

fn detail_priority_rank(entry: &DetailedManifestEntry, tier: VramTier) -> (u8, u8, u8) {
    let first = entry.first.min(1) as u8;
    if tier == VramTier::Compact8Gb {
        // 8 GB tier: Mip 0/1 of NPCs, vehicles, roads and signs come first.
        let category_rank = match entry.category {
            Category::NpcsCharacters => 0,
            Category::Vehicles => 1,
            Category::RoadsWorld => 2,
            Category::WaterFx => 3,
            Category::InteriorsBuildings => 4,
        };
        return (category_rank, first, entry.category.index() as u8);
    }
    let category_rank = match entry.category {
        Category::NpcsCharacters => 0,
        Category::WaterFx => 1,
        Category::InteriorsBuildings if entry.shared_interior || entry.priority == ResidencyPriority::Vram => 2,
        Category::RoadsWorld => 3,
        Category::Vehicles => 4,
        Category::InteriorsBuildings => 5,
    };
    (category_rank, 0, entry.category.index() as u8)
}

/// Loads the manifests at game startup, sizes the combined pool from the live
/// memory sample, pins selected core/detailed textures and stages secondary
/// interior/district detail textures in pinned RAM when free RAM allows.
pub fn startup_preload(cache_dir: &Path) -> Result<Option<CorePreloadStatus>> {
    let detailed = detailed::load_manifest(cache_dir)?;
    let core = load_manifest(cache_dir)?;
    if detailed.is_none() && core.is_none() {
        return Ok(None);
    }
    let sample = query_memory().context("querying DXGI VRAM budget and free RAM")?;
    preload_with_sample(cache_dir, sample, detailed, core)
}

fn preload_with_sample(
    cache_dir: &Path,
    sample: MemorySample,
    detailed_manifest: Option<DetailedManifest>,
    core_manifest: Option<CoreTextureManifest>,
) -> Result<Option<CorePreloadStatus>> {
    if detailed_manifest.is_none() && core_manifest.is_none() {
        return Ok(None);
    }
    let plan = plan(sample).context("combined Core + Detailed Texture Pool has no VRAM budget")?;
    // Re-check the strict guardrail. A cap outside the tier percent range is
    // refused, not silently reduced, so a device-removal risk can never be ignored.
    let min_cap = plan.available_vram * VRAM_PERCENT_MIN / 100;
    let max_cap = plan.available_vram * VRAM_PERCENT_MAX / 100;
    if plan.vram_cap_bytes < min_cap || plan.vram_cap_bytes > max_cap {
        anyhow::bail!(
            "combined VRAM cap {} is outside the {}%-{}% guardrail",
            plan.vram_cap_bytes,
            VRAM_PERCENT_MIN,
            VRAM_PERCENT_MAX
        );
    }

    let mut selected_bytes = 0u64;
    let mut selected_entries = 0u32;
    let mut per_category = [0u64; 5];
    let mut names: Vec<(u32, u32, u32)> = Vec::new();
    // 12 GB+ tier: lock Mip 0 of every manifest row in city districts
    // (roads/world), interiors, water and NPCs, not only of pooled entries.
    let mut mip0_locks: Vec<(u32, u32, u32)> = if plan.lock_mip0 {
        detailed_manifest
            .as_ref()
            .map(|detailed| {
                detailed
                    .entries
                    .iter()
                    .filter(|entry| {
                        entry.first == 0
                            && locks_mip0(entry.category)
                            && (entry.content_path != 0 || entry.content_index != 0)
                    })
                    .map(|entry| (entry.content_path, entry.content_index, entry.first))
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut selected_keys = HashSet::new();
    let detailed_vram_keys: HashSet<_> = detailed_manifest
        .as_ref()
        .map(|detailed| {
            detailed
                .entries
                .iter()
                .filter(|entry| entry.priority == ResidencyPriority::Vram)
                .map(|entry| {
                    texture_key(
                        entry.content_path,
                        entry.content_index,
                        entry.first,
                        entry.category,
                        u64::from(entry.cache_len),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let mut core_entries = 0u32;
    let mut core_bytes = 0u64;
    let mut core_manifest_entries = 0u32;
    let mut mip_tail_packed_bytes = 0u64;
    let mut mip_tail_unpacked_bytes = 0u64;

    if let Some(core) = &core_manifest {
        core_manifest_entries = core.entries.len() as u32;
        for entry in &core.entries {
            if plan.lock_mip0
                && entry.first == 0
                && locks_mip0(entry.category)
                && (entry.content_path != 0 || entry.content_index != 0)
            {
                mip0_locks.push((entry.content_path, entry.content_index, entry.first));
            }
            // 8 GB tier: distant prop textures are capped at Mip 1.
            if plan.tier == VramTier::Compact8Gb && entry.first > 1 {
                continue;
            }
            let key = texture_key(
                entry.content_path,
                entry.content_index,
                entry.first,
                entry.category,
                entry.bytes,
            );
            // The detailed manifest is the canonical row for its own entries.
            if detailed_vram_keys.contains(&key) || selected_keys.contains(&key) {
                continue;
            }
            let index = entry.category.index();
            let category_cap = plan.category_caps[index];
            let remaining = plan.vram_cap_bytes.saturating_sub(selected_bytes);
            let bytes = if plan.tiled_mip_tail_packing {
                packed_mip_tail_bytes(entry.bytes)
            } else {
                entry.bytes
            };
            if bytes > remaining
                || bytes > category_cap.saturating_sub(per_category[index])
            {
                continue;
            }
            if plan.tiled_mip_tail_packing {
                mip_tail_packed_bytes = mip_tail_packed_bytes.saturating_add(bytes);
                mip_tail_unpacked_bytes =
                    mip_tail_unpacked_bytes.saturating_add(unpacked_placement_bytes(entry.bytes));
            }
            per_category[index] += bytes;
            selected_bytes += bytes;
            selected_entries += 1;
            core_entries += 1;
            core_bytes += bytes;
            selected_keys.insert(key);
            names.push((entry.content_path, entry.content_index, entry.first));
        }
    }

    let mut detailed_entries = 0u32;
    let mut detailed_vram_entries = 0u32;
    let mut detailed_vram_bytes = 0u64;
    let mut detail_cache_bytes = 0u64;
    let mut ram_staged_entries = 0u32;
    let mut detailed_cache_len = None;

    if let Some(detailed) = &detailed_manifest {
        detailed_entries = detailed.entries.len() as u32;
        detail_cache_bytes = detailed.cache_bytes;
        if !detailed.entries.is_empty() {
            match std::fs::metadata(DetailedManifest::cache_path(cache_dir)) {
                Ok(metadata) if metadata.is_file() => detailed_cache_len = Some(metadata.len()),
                Ok(_) => {}
                Err(error) => tracing::warn!(
                    %error,
                    "texture prewarm: detailed cache file missing; skipping detailed VRAM residency"
                ),
            }
        }
        let mut vram_candidates: Vec<&DetailedManifestEntry> = detailed
            .entries
            .iter()
            .filter(|entry| entry.priority == ResidencyPriority::Vram)
            .collect();
        vram_candidates.sort_by_key(|entry| detail_priority_rank(entry, plan.tier));
        for entry in vram_candidates {
            // 8 GB tier: distant prop textures are capped at Mip 1.
            if plan.tier == VramTier::Compact8Gb && entry.first > 1 {
                continue;
            }
            let index = entry.category.index();
            let raw_bytes = u64::from(entry.cache_len);
            let key = texture_key(
                entry.content_path,
                entry.content_index,
                entry.first,
                entry.category,
                raw_bytes,
            );
            if selected_keys.contains(&key) {
                continue;
            }
            let bytes = resident_bytes(raw_bytes, plan.tier);
            let remaining = plan.vram_cap_bytes.saturating_sub(selected_bytes);
            if raw_bytes == 0
                || bytes > remaining
                || bytes > plan.category_caps[index].saturating_sub(per_category[index])
            {
                continue;
            }
            // Check the cache file bounds without reading gigabytes of blocks
            // at startup. Startup must not verify every cached block body.
            let Some(cache_len) = detailed_cache_len else {
                continue;
            };
            let Some(end) = entry.cache_offset.checked_add(raw_bytes) else {
                continue;
            };
            if raw_bytes > (256 << 20) || end > cache_len {
                continue;
            }
            if plan.tiled_mip_tail_packing {
                mip_tail_packed_bytes = mip_tail_packed_bytes.saturating_add(bytes);
                mip_tail_unpacked_bytes = mip_tail_unpacked_bytes
                    .saturating_add(unpacked_placement_bytes(raw_bytes));
            }
            per_category[index] += bytes;
            selected_bytes += bytes;
            selected_entries += 1;
            detailed_vram_entries += 1;
            detailed_vram_bytes += bytes;
            selected_keys.insert(key);
            if entry.content_path != 0 || entry.content_index != 0 {
                names.push((entry.content_path, entry.content_index, entry.first));
            }
        }
    }

    crate::mips::configure_core_pool_with_policy_and_locks(
        &names,
        &mip0_locks,
        plan.vram_cap_bytes,
        crate::mips::CorePoolPolicy {
            lock_mip0: plan.lock_mip0,
            lru_eviction_percent: plan.lru_eviction_threshold_percent,
        },
    );

    // Secondary interior/district detail textures go into locked System RAM
    // when free physical RAM is at least 6 GiB on the 12 GB and 12 GB+ tiers.
    let mut staging = PinnedStaging::new();
    if plan.ram_cache {
        if let Some(detailed) = &detailed_manifest {
            let cache_file = File::open(DetailedManifest::cache_path(cache_dir));
            if let Ok(mut cache) = cache_file {
                let budget = plan.ram_cache_bytes;
                let mut staged = 0u64;
                for entry in detailed
                    .entries
                    .iter()
                    .filter(|entry| entry.priority == ResidencyPriority::RamStage)
                {
                    let bytes = u64::from(entry.cache_len);
                    if bytes == 0 || bytes > budget.saturating_sub(staged) {
                        continue;
                    }
                    if let Ok(payload) = detailed::read_cache_block_from(&mut cache, entry) {
                        if !staging.try_push(&payload) {
                            break;
                        }
                        staged += bytes;
                        ram_staged_entries += 1;
                    }
                }
            }
        }
    }
    staging.lock_pages();
    let ram_cache_bytes = staging.len() as u64;
    let ram_cache_pinned = staging.is_pinned();

    let status = CorePreloadStatus {
        vram_available_bytes: plan.available_vram,
        vram_cap_bytes: plan.vram_cap_bytes,
        vram_headroom_bytes: plan.vram_headroom_bytes,
        combined_vram_percent: plan.combined_vram_percent,
        free_ram_bytes: plan.free_ram,
        vram_tier: plan.tier,
        tiled_mip_tail_packing: plan.tiled_mip_tail_packing,
        mip_tail_tile_bytes: plan.mip_tail_tile_bytes,
        mip_tail_packed_bytes,
        mip_tail_unpacked_bytes,
        mip0_locked: plan.lock_mip0,
        lru_eviction_threshold_percent: plan.lru_eviction_threshold_percent,
        ram_cache: ram_cache_bytes > 0,
        ram_cache_pinned,
        ram_cache_bytes,
        manifest_entries: core_manifest_entries.saturating_add(detailed_entries),
        selected_entries,
        selected_bytes,
        core_entries,
        core_bytes,
        detailed_entries,
        detailed_vram_entries,
        detailed_vram_bytes,
        ram_staged_entries,
        detail_cache_bytes,
    };
    tracing::info!(
        tier = plan.tier.key(),
        available_mb = plan.available_vram >> 20,
        cap_mb = plan.vram_cap_bytes >> 20,
        cap_percent = plan.combined_vram_percent,
        headroom_mb = plan.vram_headroom_bytes >> 20,
        free_ram_mb = plan.free_ram >> 20,
        tiled_mip_tail_packing = plan.tiled_mip_tail_packing,
        mip0_locked = plan.lock_mip0,
        lru_eviction_threshold_percent = plan.lru_eviction_threshold_percent,
        ram_cache_pinned,
        ram_staged_mb = ram_cache_bytes >> 20,
        manifest_entries = status.manifest_entries,
        selected_entries = status.selected_entries,
        selected_mb = selected_bytes >> 20,
        detailed_vram_entries = status.detailed_vram_entries,
        ram_staged_entries = status.ram_staged_entries,
        "texture prewarm: combined Core + Detailed pool configured ({} tier, {}% cap, 30%-62% guardrail)",
        plan.tier.key(),
        plan.combined_vram_percent
    );
    *ACTIVE.lock().unwrap_or_else(|error| error.into_inner()) = Some(Runtime {
        status: status.clone(),
        staging: Mutex::new(staging),
    });
    Ok(Some(status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use detailed::{
        DetailedManifestEntry, DetailedProgress, TextureCategory, DETAILED_MANIFEST_FILE,
    };
    use std::time::Duration;

    const GIB: u64 = 1 << 30;

    fn sample(vram: u64, used: u64, free_ram: u64) -> MemorySample {
        MemorySample { vram_budget: vram, vram_used: used, dedicated_vram: vram, free_ram }
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "larp-texture-prewarm-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        dir
    }

    fn detail_entry(
        offset: u64,
        len: u32,
        category: TextureCategory,
        priority: ResidencyPriority,
        content_path: u32,
    ) -> DetailedManifestEntry {
        DetailedManifestEntry {
            cache_offset: offset,
            cache_len: len,
            decoded_len: len,
            source_offset: 0,
            source_size: len,
            crc32: zlib_rs::crc32::crc32(0, &vec![0u8; len as usize]),
            content_path,
            content_index: content_path,
            first: 0,
            source_hash: [0; 24],
            codec: CacheCodec::Bc7,
            category,
            priority,
            bc: 7,
            shared_interior: category == TextureCategory::InteriorsBuildings
                && priority == ResidencyPriority::Vram,
        }
    }

    fn write_detailed(dir: &Path, mut entries: Vec<DetailedManifestEntry>, payload: &[u8]) {
        let cache_path = DetailedManifest::cache_path(dir);
        std::fs::write(&cache_path, payload).unwrap();
        for entry in &mut entries {
            let start = entry.cache_offset as usize;
            let end = start + entry.cache_len as usize;
            entry.crc32 = zlib_rs::crc32::crc32(0, &payload[start..end]);
        }
        let manifest = DetailedManifest {
            version: detailed::MANIFEST_VERSION,
            created_unix: 1,
            cache_bytes: payload.len() as u64,
            processed_blocks: entries.len() as u32,
            failed_blocks: 0,
            source_archives: 1,
            entries,
        };
        detailed::write_manifest(dir, &manifest).unwrap();
        assert!(dir.join("textures").join(DETAILED_MANIFEST_FILE).is_file());
    }

    #[test]
    fn combined_pool_cap_follows_8gb_12gb_and_enthusiast_tiers() {
        let cases: [(u64, VramTier, u64); 8] = [
            (8 * GIB, VramTier::Compact8Gb, 38),
            (9 * GIB, VramTier::Compact8Gb, 38),
            (9 * GIB + 100 * (1 << 20), VramTier::Standard12Gb, 52),
            (12 * GIB, VramTier::Standard12Gb, 52),
            (13 * GIB, VramTier::Standard12Gb, 52),
            (13 * GIB + 1, VramTier::Enthusiast, 62),
            (16 * GIB, VramTier::Enthusiast, 62),
            (24 * GIB, VramTier::Enthusiast, 62),
        ];
        for (budget, tier, percent) in cases {
            let plan = plan(sample(budget, 0, 8 * GIB)).unwrap();
            assert_eq!(plan.tier, tier, "budget {budget}");
            assert_eq!(plan.combined_vram_percent, percent as u32, "budget {budget}");
            assert_eq!(plan.vram_cap_bytes, budget * percent / 100);
            assert!(plan.vram_cap_bytes >= budget * VRAM_PERCENT_MIN / 100);
            assert!(plan.vram_cap_bytes <= budget * VRAM_PERCENT_MAX / 100);
            assert_eq!(plan.vram_headroom_bytes, budget - plan.vram_cap_bytes);
            assert_eq!(plan.category_caps.iter().sum::<u64>(), plan.vram_cap_bytes);
        }
        let compact = plan(sample(8 * GIB, 0, 0)).unwrap();
        assert!(compact.tiled_mip_tail_packing);
        assert_eq!(compact.mip_tail_tile_bytes, TILED_MIP_TAIL_TILE_BYTES);
        assert!(!compact.lock_mip0);
        assert_eq!(compact.lru_eviction_threshold_percent, 0);
        assert_eq!(compact.vram_cap_bytes, 8 * GIB * 38 / 100);

        let standard = plan(sample(12 * GIB, 0, 6 * GIB)).unwrap();
        assert!(!standard.tiled_mip_tail_packing);
        assert_eq!(standard.vram_cap_bytes, 12 * GIB * 52 / 100);
        assert!(standard.ram_cache);
        assert!(standard.ram_cache_bytes <= RAM_CACHE_MAX);

        let enthusiast = plan(sample(16 * GIB, 0, 8 * GIB)).unwrap();
        assert!(enthusiast.lock_mip0);
        assert_eq!(enthusiast.lru_eviction_threshold_percent, 90);
        assert_eq!(enthusiast.vram_cap_bytes, 16 * GIB * 62 / 100);
    }

    #[test]
    fn dedicated_vram_is_the_fallback_when_dxgi_reports_no_budget() {
        let sample = MemorySample { dedicated_vram: 10 * GIB, free_ram: 8 * GIB, ..Default::default() };
        let plan = plan(sample).unwrap();
        assert_eq!(plan.tier, VramTier::Standard12Gb);
        assert_eq!(plan.vram_cap_bytes, 10 * GIB * 52 / 100);
    }

    #[test]
    fn ram_staging_starts_at_6_gib_free_and_is_capped_at_3_5_gib() {
        for (free, allowed) in [
            (6 * GIB - 1, false),
            (6 * GIB, true),
            (8 * GIB, true),
            (16 * GIB, true),
            (32 * GIB, true),
        ] {
            let plan = plan(sample(12 * GIB, 0, free)).unwrap();
            assert_eq!(plan.ram_cache, allowed, "free RAM: {free}");
            if allowed {
                assert!(plan.ram_cache_bytes > 0);
                assert!(plan.ram_cache_bytes <= plan.vram_cap_bytes);
                assert!(plan.ram_cache_bytes <= free / 4);
                assert!(plan.ram_cache_bytes <= 3_584 << 20);
            } else {
                assert_eq!(plan.ram_cache_bytes, 0);
            }
        }
        let high = plan(sample(12 * GIB, 0, 32 * GIB)).unwrap();
        assert_eq!(high.ram_cache_bytes, RAM_CACHE_MAX);
        // The 8 GB tier stays VRAM-only even with abundant system RAM.
        let compact = plan(sample(8 * GIB, 0, 32 * GIB)).unwrap();
        assert!(!compact.ram_cache);
        assert_eq!(compact.ram_cache_bytes, 0);
    }

    #[test]
    fn compact_mip_tail_packing_uses_64_kib_tiles_not_4_mib_alignment() {
        assert_eq!(packed_mip_tail_bytes(1), 64 << 10);
        assert_eq!(packed_mip_tail_bytes(64 << 10), 64 << 10);
        assert_eq!(packed_mip_tail_bytes((64 << 10) + 1), 128 << 10);
        assert_eq!(unpacked_placement_bytes(1), 4 << 20);
        assert_eq!(unpacked_placement_bytes(4 << 20), 4 << 20);
        assert_eq!(resident_bytes(5 << 20, VramTier::Compact8Gb), 5 << 20);
        assert_eq!(resident_bytes((5 << 20) + 1, VramTier::Compact8Gb), 81 << 16);
        assert_eq!(resident_bytes((5 << 20) + 1, VramTier::Standard12Gb), (5 << 20) + 1);
    }

    #[test]
    fn missing_vram_measurement_refuses_a_pool() {
        assert!(plan(MemorySample::default()).is_none());
    }

    #[test]
    fn startup_preload_without_a_manifest_is_a_no_op() -> Result<()> {
        let dir = temp_dir("noop");
        assert!(startup_preload(&dir)?.is_none());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn legacy_manifest_covers_five_categories_and_caps_entries() {
        let entries = vec![
            CoreTextureEntry { content_path: 1, content_index: 2, first: 0, category: Category::RoadsWorld, bytes: 400 << 20 },
            CoreTextureEntry { content_path: 3, content_index: 4, first: 0, category: Category::RoadsWorld, bytes: 900 << 20 },
            CoreTextureEntry { content_path: 5, content_index: 6, first: 0, category: Category::NpcsCharacters, bytes: 200 << 20 },
            CoreTextureEntry { content_path: 7, content_index: 8, first: 0, category: Category::Vehicles, bytes: 100 << 20 },
        ];
        let manifest = manifest_for(sample(8 * GIB, 0, 16 * GIB), &entries, 42).unwrap();
        assert_eq!(manifest.categories.len(), 5);
        assert_eq!(manifest.categories.iter().map(|c| c.category).collect::<Vec<_>>(), Category::ALL.to_vec());
        assert_eq!(manifest.entries.len(), 3);
        assert_eq!(manifest.total_bytes, 700 << 20);
        assert!(manifest.total_bytes <= manifest.vram_cap_bytes);
        assert_eq!(manifest.vram_cap_bytes, 8 * GIB * 38 / 100);
        assert!(!manifest.ram_cache, "8 GB tier stays VRAM-only");
        assert_eq!(manifest.created_unix, 42);
    }

    #[test]
    fn legacy_manifest_round_trips_through_cache_dir() -> Result<()> {
        let dir = temp_dir("legacy");
        let entries = vec![CoreTextureEntry {
            content_path: 11,
            content_index: 22,
            first: 1,
            category: Category::Vehicles,
            bytes: 64 << 20,
        }];
        std::fs::write(source_path(&dir), serde_json::to_vec(&entries)?)?;
        let written = write_manifest(&dir, sample(12 * GIB, 1 * GIB, 5 * GIB))?;
        let loaded = load_manifest(&dir)?.unwrap();
        assert_eq!(written, loaded);
        assert_eq!(loaded.entries, entries);
        assert!(!loaded.ram_cache);
        assert_eq!(loaded.vram_cap_bytes, 11 * GIB * 52 / 100);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn write_manifest_without_source_preserves_existing_core_entries() -> Result<()> {
        let dir = temp_dir("preservecore");
        let entry = CoreTextureEntry {
            content_path: 11,
            content_index: 22,
            first: 1,
            category: Category::Vehicles,
            bytes: 64 << 20,
        };
        let manifest = manifest_for(sample(8 * GIB, 0, 16 * GIB), std::slice::from_ref(&entry), 42)
            .expect("manifest");
        std::fs::create_dir_all(dir.join("textures"))?;
        std::fs::write(manifest_path(&dir), serde_json::to_vec(&manifest)?)?;
        let written = write_manifest(&dir, sample(8 * GIB, 0, 16 * GIB))?;
        assert_eq!(written.entries, vec![entry]);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn write_manifest_derives_core_entries_from_detailed_manifest() -> Result<()> {
        let dir = temp_dir("derivedcore");
        let block = 16u64 << 20;
        let entries = vec![
            detail_entry(0, block as u32, TextureCategory::NpcsCharacters, ResidencyPriority::Vram, 1),
            detail_entry(block, block as u32, TextureCategory::WaterFx, ResidencyPriority::Vram, 2),
            detail_entry(block * 2, block as u32, TextureCategory::InteriorsBuildings, ResidencyPriority::RamStage, 3),
        ];
        write_detailed(&dir, entries, &vec![5u8; (block * 3) as usize]);
        assert!(!has_explicit_core_entries(&dir));
        let written = write_manifest(&dir, sample(8 * GIB, 0, 16 * GIB))?;
        assert!(!written.entries.is_empty(), "core_entries must be non-zero");
        assert_eq!(written.entries.len(), 2, "VRAM rows become the core tier");
        assert!(written.entries.iter().any(|entry| entry.category == Category::NpcsCharacters));
        assert!(written.entries.iter().any(|entry| entry.category == Category::WaterFx));
        let loaded = load_manifest(&dir)?.expect("core manifest");
        assert_eq!(loaded.entries, written.entries);
        assert_eq!(
            detailed::load_manifest(&dir)?.expect("detailed manifest").entries.len(),
            3,
            "detailed entries stay complete"
        );
        assert!(has_explicit_core_entries(&dir));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn derived_core_manifest_does_not_double_count_detailed_vram_entries() -> Result<()> {
        let dir = temp_dir("dedupe");
        let block = 4u64 << 20;
        let entries = vec![
            detail_entry(0, block as u32, TextureCategory::NpcsCharacters, ResidencyPriority::Vram, 1),
            detail_entry(block, block as u32, TextureCategory::Vehicles, ResidencyPriority::Vram, 2),
        ];
        write_detailed(&dir, entries, &vec![2u8; (block * 2) as usize]);
        let sample = sample(12 * GIB, 0, 8 * GIB);
        let core = write_manifest(&dir, sample)?;
        assert_eq!(core.entries.len(), 2);
        let status = preload_with_sample(
            &dir,
            sample,
            detailed::load_manifest(&dir)?,
            load_manifest(&dir)?,
        )?
        .expect("status");
        assert_eq!(status.manifest_entries, 4, "2 core + 2 detailed manifest rows");
        assert_eq!(status.core_entries, 0, "derived rows are selected once via detailed");
        assert_eq!(status.detailed_vram_entries, 2);
        assert_eq!(status.selected_entries, 2);
        assert_eq!(status.selected_bytes, block * 2);
        *ACTIVE.lock().unwrap() = None;
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn detailed_startup_prefers_npcs_water_shared_interiors_without_reading_blocks() -> Result<()> {
        let dir = temp_dir("startup");
        let block = 16u64 << 20;
        let entries = vec![
            detail_entry(0, block as u32, TextureCategory::InteriorsBuildings, ResidencyPriority::RamStage, 1),
            detail_entry(block, block as u32, TextureCategory::Vehicles, ResidencyPriority::Vram, 2),
            detail_entry(block * 2, block as u32, TextureCategory::NpcsCharacters, ResidencyPriority::Vram, 3),
            detail_entry(block * 3, block as u32, TextureCategory::WaterFx, ResidencyPriority::Vram, 4),
            detail_entry(block * 4, block as u32, TextureCategory::InteriorsBuildings, ResidencyPriority::Vram, 5),
        ];
        write_detailed(&dir, entries, &vec![9u8; (block * 5) as usize]);
        // 256 MB budget is the 8 GB tier: cap is 38%, so 16 MB Vehicles and
        // Water blocks exceed their category caps; NPC and shared interior fit.
        let sample = sample(256 << 20, 0, 16 * GIB);
        let status = preload_with_sample(&dir, sample, detailed::load_manifest(&dir)?, None)?
            .expect("status");
        assert_eq!(status.vram_tier, VramTier::Compact8Gb);
        assert_eq!(status.vram_cap_bytes, 256 * (1 << 20) * 38 / 100);
        assert!(status.selected_bytes <= status.vram_cap_bytes);
        assert!(status.selected_bytes <= sample.available_vram() * VRAM_PERCENT_MAX / 100);
        assert_eq!(status.detailed_entries, 5);
        assert_eq!(status.detailed_vram_entries, 2, "NPC and shared interior fit");
        assert!(status.tiled_mip_tail_packing);
        assert_eq!(status.mip_tail_tile_bytes, 64 << 10);
        assert_eq!(status.mip_tail_packed_bytes, status.detailed_vram_bytes);
        assert!(status.mip_tail_unpacked_bytes >= status.mip_tail_packed_bytes);
        assert!(!status.ram_cache, "8 GB tier stays VRAM-only");
        assert_eq!(status.ram_staged_entries, 0);
        assert_eq!(status.ram_cache_bytes, 0);
        assert_eq!(staged_cache_bytes(), 0);
        *ACTIVE.lock().unwrap() = None;
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn detailed_startup_stages_secondary_textures_from_6_gib_free_on_12gb_tier() -> Result<()> {
        let dir = temp_dir("ramstage");
        let block = 4u64 << 20;
        let entries = vec![
            detail_entry(0, block as u32, TextureCategory::InteriorsBuildings, ResidencyPriority::RamStage, 1),
            detail_entry(block, block as u32, TextureCategory::NpcsCharacters, ResidencyPriority::Vram, 2),
        ];
        write_detailed(&dir, entries, &vec![3u8; (block * 2) as usize]);
        for (free, staged) in [(6 * GIB - 1, false), (6 * GIB, true)] {
            let status = preload_with_sample(
                &dir,
                sample(12 * GIB, 0, free),
                detailed::load_manifest(&dir)?,
                None,
            )?
            .expect("status");
            assert_eq!(status.vram_tier, VramTier::Standard12Gb);
            assert_eq!(status.ram_cache, staged, "free RAM {free}");
            assert_eq!(status.ram_staged_entries, u32::from(staged));
            assert_eq!(status.ram_cache_bytes, if staged { block } else { 0 });
            assert_eq!(staged_cache_bytes(), if staged { block } else { 0 });
            assert_eq!(status.detailed_vram_entries, 1);
            if staged {
                assert!(status.ram_cache_bytes <= RAM_CACHE_MAX);
            }
            *ACTIVE.lock().unwrap() = None;
        }
        std::thread::sleep(Duration::from_millis(1));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn compact_tier_caps_distant_props_at_mip1_and_packs_tails_at_64_kib() -> Result<()> {
        let dir = temp_dir("compactpack");
        let block = 1u64 << 20;
        let mut entries = Vec::new();
        let categories = [
            TextureCategory::RoadsWorld,
            TextureCategory::Vehicles,
            TextureCategory::NpcsCharacters,
            TextureCategory::InteriorsBuildings,
            TextureCategory::WaterFx,
        ];
        for (i, category) in categories.into_iter().enumerate() {
            let mut entry = detail_entry(i as u64 * block, block as u32, category, ResidencyPriority::Vram, i as u32 + 1);
            entry.first = if category == TextureCategory::RoadsWorld { 1 } else { 0 };
            entries.push(entry);
        }
        let mut distant = detail_entry(5 * block, block as u32, TextureCategory::RoadsWorld, ResidencyPriority::Vram, 9);
        distant.first = 2;
        entries.push(distant);
        write_detailed(&dir, entries, &vec![7u8; (block * 6) as usize]);
        let status = preload_with_sample(
            &dir,
            sample(8 * GIB, 0, 32 * GIB),
            detailed::load_manifest(&dir)?,
            None,
        )?
        .expect("status");
        assert_eq!(status.vram_tier, VramTier::Compact8Gb);
        assert_eq!(status.detailed_vram_entries, 5, "first > 1 blocks are skipped");
        assert!(status.tiled_mip_tail_packing);
        assert_eq!(status.mip_tail_packed_bytes, 5 * block);
        assert_eq!(status.mip_tail_unpacked_bytes, 5 * (4 << 20));
        assert_eq!(status.selected_bytes, 5 * block);
        assert!(status.selected_bytes <= status.vram_cap_bytes);
        assert!(!status.ram_cache);
        *ACTIVE.lock().unwrap() = None;
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn enthusiast_startup_locks_mip0_and_reports_90_percent_lru_gate() -> Result<()> {
        let dir = temp_dir("enthusiast");
        let block = 4u64 << 20;
        let entries = vec![
            detail_entry(0, block as u32, TextureCategory::NpcsCharacters, ResidencyPriority::Vram, 1),
        ];
        write_detailed(&dir, entries, &vec![1u8; block as usize]);
        let status = preload_with_sample(
            &dir,
            sample(16 * GIB, 0, 8 * GIB),
            detailed::load_manifest(&dir)?,
            None,
        )?
        .expect("status");
        assert_eq!(status.vram_tier, VramTier::Enthusiast);
        assert_eq!(status.vram_cap_bytes, 16 * GIB * 62 / 100);
        assert!(status.mip0_locked);
        assert_eq!(status.lru_eviction_threshold_percent, 90);
        assert!(!status.tiled_mip_tail_packing);
        assert_eq!(status.mip_tail_packed_bytes, 0);
        assert_eq!(status.detailed_vram_entries, 1);
        *ACTIVE.lock().unwrap() = None;
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn detailed_startup_skips_vram_entries_when_cache_is_missing_or_truncated() -> Result<()> {
        let dir = temp_dir("missingcache");
        let block = 4u64 << 20;
        let entries = vec![
            detail_entry(0, block as u32, TextureCategory::NpcsCharacters, ResidencyPriority::Vram, 1),
            detail_entry(block, block as u32, TextureCategory::InteriorsBuildings, ResidencyPriority::Vram, 2),
        ];
        write_detailed(&dir, entries, &vec![5u8; (block * 2) as usize]);
        let cache_path = DetailedManifest::cache_path(&dir);
        std::fs::remove_file(&cache_path)?;
        let status = preload_with_sample(
            &dir,
            sample(256 << 20, 0, 8 * GIB),
            detailed::load_manifest(&dir)?,
            None,
        )?
        .expect("status");
        assert_eq!(status.detailed_entries, 2);
        assert_eq!(status.detailed_vram_entries, 0, "missing cache must not count as resident");
        assert_eq!(status.detailed_vram_bytes, 0);
        assert_eq!(status.selected_entries, 0);
        std::fs::write(&cache_path, [])?;
        let status = preload_with_sample(
            &dir,
            sample(256 << 20, 0, 8 * GIB),
            detailed::load_manifest(&dir)?,
            None,
        )?
        .expect("status");
        assert_eq!(status.detailed_vram_entries, 0, "out-of-bounds blocks must not count as resident");
        *ACTIVE.lock().unwrap() = None;
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn detailed_progress_carries_all_five_category_counters() {
        let progress = DetailedProgress {
            processed: 1,
            total: 2,
            cache_bytes: 64,
            failed: 0,
            finished: false,
            categories: std::array::from_fn(|index| CategoryProgress {
                category: Category::ALL[index],
                processed: if index == 2 { 1 } else { 0 },
                total: if index == 2 { 2 } else { 0 },
                cache_bytes: 0,
                failed: 0,
                ready: false,
            }),
        };
        assert_eq!(progress.categories[2].category.key(), "npcs-characters");
        assert_eq!(progress.total, 2);
        assert_eq!(progress.categories.iter().filter(|c| c.total > 0).count(), 1);
    }
}
