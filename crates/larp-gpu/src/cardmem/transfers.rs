//! Diagnostics: the hottest virtual address ranges copied up and copied
//! back per frame, with a streaming/mixed classification.
//!
//! Opt-in with `LARP_LOG_TRANSFERS=1`; on by default in diagnostics builds.
//! Ranges are title virtual addresses and lengths, as `(start, len)`. A
//! range is `streaming` when this line saw copy-up bytes but no copy-back
//! bytes and no CPU read of the range; any copy-back or overlapping CPU read
//! makes it `mixed`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::nvidia::env_value;

#[cfg(feature = "diagnostics")]
const DEFAULT_ON: bool = true;
#[cfg(not(feature = "diagnostics"))]
const DEFAULT_ON: bool = false;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_value("LARP_LOG_TRANSFERS", false).unwrap_or(DEFAULT_ON))
}

/// Which transfer path moved the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Buffer object written in place in mapped card memory.
    ObjectDirect,
    /// Buffer object copied up through the queued upload staging buffer.
    ObjectQueued,
    /// Taken buffer copied up through the owner's upload piece.
    TakenUpload,
    /// Readback object copied up from title memory.
    ReadbackUpload,
    /// Title buffer copy refreshed from title memory.
    TitleBuffer,
    /// Loose-window copy in PC memory refreshed from title memory.
    WindowPc,
    /// Loose-window copy in mapped card memory refreshed from title memory.
    WindowMapped,
    /// Carded copy's staging side brought up to date before a card upload.
    CardStaging,
    /// Copy-back merge stored changed bytes into title memory.
    TitleBack,
    /// Card-to-host fetch of shader-written bytes from a card copy.
    CardFetch,
    /// Fed heap copy refreshed by the host feed path.
    FedHeap,
}

impl Origin {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::ObjectDirect => "object-direct",
            Self::ObjectQueued => "object-queued",
            Self::TakenUpload => "taken-upload",
            Self::ReadbackUpload => "readback-upload",
            Self::TitleBuffer => "title-buffer",
            Self::WindowPc => "window-pc",
            Self::WindowMapped => "window-mapped",
            Self::CardStaging => "card-staging",
            Self::TitleBack => "title-back",
            Self::CardFetch => "card-fetch",
            Self::FedHeap => "fed-heap",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    Back,
}

#[derive(Clone, Copy, Debug, Default)]
struct Stat {
    up: u64,
    up_n: u64,
    back: u64,
    back_n: u64,
    origin: Option<Origin>,
}

static RANGES: Mutex<Option<HashMap<(usize, usize), Stat>>> = Mutex::new(None);
static READS: Mutex<Option<HashMap<(usize, usize), u64>>> = Mutex::new(None);

/// A contiguous copy-up transfer of `len` bytes at title address `start`.
pub(crate) fn up(start: usize, len: usize, origin: Origin) {
    if len == 0 || !enabled() {
        return;
    }
    let mut guard = RANGES.lock().unwrap_or_else(|e| e.into_inner());
    let stat = guard
        .get_or_insert_with(HashMap::new)
        .entry((start, len))
        .or_default();
    stat.up = stat.up.saturating_add(len as u64);
    stat.up_n = stat.up_n.saturating_add(1);
    stat.origin = Some(origin);
}

/// A copy-back merge stored `moved` bytes inside the range `start`, `len`.
pub(crate) fn back(start: usize, len: usize, moved: u64, origin: Origin) {
    if len == 0 || moved == 0 || !enabled() {
        return;
    }
    let mut guard = RANGES.lock().unwrap_or_else(|e| e.into_inner());
    let stat = guard
        .get_or_insert_with(HashMap::new)
        .entry((start, len))
        .or_default();
    stat.back = stat.back.saturating_add(moved);
    stat.back_n = stat.back_n.saturating_add(1);
    if stat.origin.is_none() {
        stat.origin = Some(origin);
    }
}

/// The CPU read `len` bytes of the mapped copy at title address `start`.
pub(crate) fn cpu_read(start: usize, len: usize) {
    if len == 0 || !enabled() {
        return;
    }
    let mut guard = READS.lock().unwrap_or_else(|e| e.into_inner());
    let reads = guard.get_or_insert_with(HashMap::new);
    let entry = reads.entry((start, len)).or_default();
    *entry = entry.saturating_add(len as u64);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    start: usize,
    len: usize,
    bytes: u64,
    count: u64,
    other: u64,
    class: &'static str,
    origin: &'static str,
}

fn overlaps(a: (usize, usize), b: (usize, usize)) -> bool {
    let a_end = a.0.saturating_add(a.1);
    let b_end = b.0.saturating_add(b.1);
    a.0 < b_end && b.0 < a_end
}

fn classify(
    key: (usize, usize),
    stat: &Stat,
    back_ranges: &[(usize, usize)],
    reads: &HashMap<(usize, usize), u64>,
) -> &'static str {
    let read = reads.keys().any(|&range| overlaps(key, range));
    let back = stat.back > 0 || back_ranges.iter().any(|&range| overlaps(key, range));
    if back || read {
        "mixed"
    } else {
        "streaming"
    }
}

fn rank(
    ranges: &HashMap<(usize, usize), Stat>,
    reads: &HashMap<(usize, usize), u64>,
    direction: Direction,
) -> Vec<Row> {
    let back_ranges: Vec<(usize, usize)> = ranges
        .iter()
        .filter(|(_, stat)| stat.back > 0)
        .map(|(&key, _)| key)
        .collect();
    let mut rows: Vec<Row> = ranges
        .iter()
        .filter_map(|(&(start, len), stat)| {
            let (bytes, count, other) = match direction {
                Direction::Up => (stat.up, stat.up_n, stat.back),
                Direction::Back => (stat.back, stat.back_n, stat.up),
            };
            if bytes == 0 {
                return None;
            }
            Some(Row {
                start,
                len,
                bytes,
                count,
                other,
                class: classify((start, len), stat, &back_ranges, reads),
                origin: stat.origin.map(Origin::word).unwrap_or("unknown"),
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| b.count.cmp(&a.count))
            .then_with(|| a.start.cmp(&b.start))
    });
    rows.truncate(10);
    rows
}

/// Logs and resets the top 10 copy-up and copy-back ranges of the frame line.
pub(crate) fn line(frames: f64) {
    if !enabled() {
        return;
    }
    let ranges = RANGES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_default();
    let reads = READS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_default();
    if ranges.is_empty() {
        return;
    }
    let frames = if frames > 0.0 { frames } else { 1.0 };
    let mib = (1 << 20) as f64;
    for direction in [Direction::Up, Direction::Back] {
        let rows = rank(&ranges, &reads, direction);
        if rows.is_empty() {
            continue;
        }
        let (tag, title) = match direction {
            Direction::Up => ("copy-up", "title -> host/card copy"),
            Direction::Back => ("copy-back", "copy -> title"),
        };
        tracing::debug!(frame = frames, "transfer profile: top {} {} ranges per frame ({title})", rows.len(), tag);
        for (i, row) in rows.iter().enumerate() {
            tracing::debug!(
                "  {tag} #{} {:#x}+{:#x}: {:.2} MiB/frame, {:.1} transfers/frame, other direction {:.2} MiB/frame, class {}, origin {}",
                i + 1,
                row.start,
                row.len,
                row.bytes as f64 / mib / frames,
                row.count as f64 / frames,
                row.other as f64 / mib / frames,
                row.class,
                row.origin,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(ranges: &mut HashMap<(usize, usize), Stat>, start: usize, len: usize, up: u64, back: u64, origin: Origin) {
        let stat = ranges.entry((start, len)).or_default();
        stat.up = up;
        stat.back = back;
        stat.up_n = u64::from(up != 0);
        stat.back_n = u64::from(back != 0);
        stat.origin = Some(origin);
    }

    #[test]
    fn top_ten_copy_up_ranges_are_ranked_by_bytes() {
        let mut ranges = HashMap::new();
        for i in 1..=12 {
            put(&mut ranges, i * 0x1000, 0x1000, i as u64 * 0x1000, 0, Origin::TitleBuffer);
        }
        let rows = rank(&ranges, &HashMap::new(), Direction::Up);
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0].start, 12 * 0x1000);
        assert_eq!(rows[9].start, 3 * 0x1000);
        assert!(rows.iter().all(|row| row.class == "streaming"));
    }

    #[test]
    fn copy_back_or_overlapping_cpu_read_makes_a_range_mixed() {
        let mut ranges = HashMap::new();
        put(&mut ranges, 0x1000, 0x1000, 0x1000, 0, Origin::TitleBuffer);
        put(&mut ranges, 0x4000, 0x1000, 0x2000, 0, Origin::TitleBuffer);
        put(&mut ranges, 0x8000, 0x1000, 0, 0x1000, Origin::TitleBack);
        let reads = HashMap::from([((0x1800, 0x100), 0x100)]);
        let rows = rank(&ranges, &reads, Direction::Up);
        let class = |start| rows.iter().find(|row| row.start == start).map(|row| row.class);
        assert_eq!(class(0x1000), Some("mixed"));
        assert_eq!(class(0x4000), Some("streaming"));
        assert_eq!(class(0x8000), None, "a copy-back-only range is not a copy-up row");
        let back = rank(&ranges, &reads, Direction::Back);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].start, 0x8000);
        assert_eq!(back[0].class, "mixed");
    }

    #[test]
    fn narrower_overlapping_copy_back_makes_a_copy_up_range_mixed() {
        let mut ranges = HashMap::new();
        put(&mut ranges, 0x1000, 0x1000, 0x1000, 0, Origin::TitleBuffer);
        put(&mut ranges, 0x1800, 0x100, 0, 0x100, Origin::TitleBack);
        let rows = rank(&ranges, &HashMap::new(), Direction::Up);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].start, 0x1000);
        assert_eq!(rows[0].class, "mixed");
    }

    #[test]
    fn disjoint_reads_do_not_mix_a_streaming_range() {
        let mut ranges = HashMap::new();
        put(&mut ranges, 0x1000, 0x1000, 0x1000, 0, Origin::WindowPc);
        let reads = HashMap::from([((0x2000, 0x1000), 0x1000)]);
        let rows = rank(&ranges, &reads, Direction::Up);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].class, "streaming");
        assert_eq!(rows[0].origin, "window-pc");
    }

    #[test]
    fn copy_back_rows_rank_by_stored_bytes_and_keep_range_length() {
        let mut ranges = HashMap::new();
        put(&mut ranges, 0x2000, 0x4000, 0, 0x800, Origin::TitleBack);
        put(&mut ranges, 0x1000, 0x1000, 0, 0x1000, Origin::TitleBack);
        let rows = rank(&ranges, &HashMap::new(), Direction::Back);
        assert_eq!(rows[0].start, 0x1000);
        assert_eq!(rows[1].len, 0x4000);
        assert_eq!(rows[1].bytes, 0x800);
        assert!(rows.iter().all(|row| row.class == "mixed"));
    }
}
