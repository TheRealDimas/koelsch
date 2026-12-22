//! Prototype mixed-window tile mapper for the large loose-window pool.
//!
//! `LARP_MIXED_TILES=1` (opt-in, default off). The prototype owns one pool:
//! full 4 MiB loose windows (`Pool::Copies`). Each window starts in PC
//! memory and records 64 KiB tiles: copy-up refreshes (`up`), GPU reads,
//! shader writes and CPU reads of mapped copies. A window with no CPU read
//! or shader write and at least `PROMOTE_TILES` recently used, refreshed
//! tiles is replaced at a submission safe point by one mapped GPU_UPLOAD
//! window. A CPU read of that mapped copy marks the tiles mixed; at the next
//! submission safe point the window falls back to PC memory and stays in fallback.
//!
//! D3D12 buffer views need one contiguous resource, so the tile state guides
//! whole-window promotion and fallback rather than separate tile resources.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub(crate) const TILE: u64 = 64 << 10;
/// The single large, high-churn allocation pool: full loose windows.
pub(crate) const POOL_LEAST: u64 = 4 << 20;
const HOT_FRAMES: u64 = 120;
const PROMOTE_TILES: usize = 8;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::nvidia::env_value("LARP_MIXED_TILES", false).unwrap_or(false))
}

pub(crate) fn pool_selected(len: u64) -> bool {
    len >= POOL_LEAST && len.is_multiple_of(TILE)
}

pub(crate) fn selected(start: u64, len: u64) -> bool {
    enabled() && start.is_multiple_of(TILE) && pool_selected(len)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tile {
    up: u32,
    last_up: u64,
    last_use: u64,
    cpu_read: bool,
    gpu_write: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    tiles: Vec<Tile>,
    mapped: bool,
    fallback: bool,
    promotions: u64,
    fallbacks: u64,
}

fn tile_range(count: usize, offset: u64, len: u64) -> Option<(usize, usize)> {
    let total = count as u64 * TILE;
    let end = offset.checked_add(len)?;
    if offset >= total || len == 0 || end <= offset {
        return None;
    }
    let first = (offset / TILE) as usize;
    let last = ((end.min(total) - 1) / TILE) as usize;
    Some((first, last + 1))
}

pub(crate) struct Window {
    inner: Mutex<State>,
}

impl Window {
    pub(crate) fn new(len: u64) -> Self {
        let tiles = len.div_ceil(TILE) as usize;
        Self {
            inner: Mutex::new(State {
                tiles: vec![Tile::default(); tiles],
                mapped: false,
                fallback: false,
                promotions: 0,
                fallbacks: 0,
            }),
        }
    }

    fn each(&self, offset: u64, len: u64, mut change: impl FnMut(&mut Tile)) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((first, last)) = tile_range(state.tiles.len(), offset, len) {
            for tile in &mut state.tiles[first..last] {
                change(tile);
            }
        }
    }

    /// Title bytes `[offset, offset + len)` were copied into the window.
    pub(crate) fn copy_up(&self, offset: u64, len: u64, frame: u64) {
        self.each(offset, len, |tile| {
            tile.up = tile.up.saturating_add(1);
            tile.last_up = frame;
            tile.last_use = frame;
        });
    }

    /// A GPU read of `[offset, offset + len)` was declared.
    pub(crate) fn gpu_read(&self, offset: u64, len: u64, frame: u64) {
        self.each(offset, len, |tile| tile.last_use = frame);
    }

    /// The CPU read `[offset, offset + len)` of this window's copy.
    pub(crate) fn cpu_read(&self, offset: u64, len: u64, frame: u64) {
        self.each(offset, len, |tile| {
            tile.cpu_read = true;
            tile.last_use = frame;
        });
    }

    /// Shaders may write `[offset, offset + len)`.
    pub(crate) fn gpu_write(&self, offset: u64, len: u64, frame: u64) {
        self.each(offset, len, |tile| {
            tile.gpu_write = true;
            tile.last_use = frame;
        });
    }

    pub(crate) fn should_promote(&self, frame: u64) -> bool {
        let state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.mapped || state.fallback {
            return false;
        }
        if state.tiles.iter().any(|tile| tile.cpu_read || tile.gpu_write) {
            return false;
        }
        let hot = state
            .tiles
            .iter()
            .filter(|tile| {
                tile.up > 0
                    && frame.saturating_sub(tile.last_up) <= HOT_FRAMES
                    && frame.saturating_sub(tile.last_use) <= HOT_FRAMES
            })
            .count();
        hot >= PROMOTE_TILES
    }

    /// CPU reads of a mapped window require the fallback to PC memory.
    pub(crate) fn wants_fallback(&self) -> bool {
        let state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.mapped && !state.fallback && state.tiles.iter().any(|tile| tile.cpu_read)
    }

    pub(crate) fn promoted_state(&self) -> Window {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner()).clone();
        state.mapped = true;
        state.fallback = false;
        state.promotions = state.promotions.saturating_add(1);
        Window {
            inner: Mutex::new(state),
        }
    }

    pub(crate) fn fallback_state(&self) -> Window {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner()).clone();
        state.mapped = false;
        state.fallback = true;
        state.fallbacks = state.fallbacks.saturating_add(1);
        Window {
            inner: Mutex::new(state),
        }
    }
}

/// Called under the submission lock: promote hot streaming windows and move
/// mapped windows with detected CPU reads back to PC memory.
pub(crate) fn mover() {
    if !enabled() {
        return;
    }
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let frame = crate::frame::current();
    if LAST.swap(frame, Relaxed) == frame {
        return;
    }
    let allow_promote = crate::cardmem::pressure_level() == 0;
    let candidates: Vec<_> = {
        let loose = super::LOOSE.read().unwrap_or_else(|e| e.into_inner());
        loose
            .values()
            .filter(|shadow| shadow.mixed.is_some())
            .cloned()
            .collect()
    };
    for copy in candidates {
        let Some(window) = &copy.mixed else {
            continue;
        };
        let promote = allow_promote && window.should_promote(frame);
        let fallback = !promote && window.wants_fallback();
        if !promote && !fallback {
            continue;
        }
        if copy.writes_pending() || crate::host::flights_write(copy.start as usize, (copy.start + copy.len) as usize) {
            continue;
        }
        let (start, len) = copy.span();
        let replacement = if promote {
            let state = window.promoted_state();
            super::window_mirror_with(start, len, true, Some(Box::new(state)))
        } else {
            let state = window.fallback_state();
            super::window_mirror_with(start, len, false, Some(Box::new(state)))
        };
        let Some(replacement) = replacement else {
            continue;
        };
        let replacement = std::sync::Arc::new(replacement);
        let old = {
            let mut loose = super::LOOSE.write().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = loose.get_mut(&(start, len)).filter(|shadow| std::sync::Arc::ptr_eq(shadow, &copy)) else {
                continue;
            };
            std::mem::replace(entry, replacement)
        };
        crate::descriptor::stage::changed(start, start + len);
        old.place.promoted();
        crate::host::retire(old);
        if promote {
            tracing::debug!(
                frame,
                start = format_args!("{start:#x}"),
                len,
                "mixed-window tile mapper: promoted hot streaming window to mapped GPU upload"
            );
        } else {
            tracing::debug!(
                frame,
                start = format_args!("{start:#x}"),
                len,
                "mixed-window tile mapper: CPU read found, fell back to PC window"
            );
        }
    }
}

/// Logs prototype window state on the frame line when the switch is on.
pub(crate) fn line(frames: f64) {
    if !enabled() {
        return;
    }
    let frame = crate::frame::current();
    let (mut windows, mut mapped, mut fallback, mut tiles, mut hot) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let (mut promotions, mut fallbacks) = (0u64, 0u64);
    {
        let loose = super::LOOSE.read().unwrap_or_else(|e| e.into_inner());
        for shadow in loose.values() {
            let Some(window) = &shadow.mixed else {
                continue;
            };
            let state = window.inner.lock().unwrap_or_else(|e| e.into_inner());
            windows += 1;
            tiles += state.tiles.len();
            promotions = promotions.saturating_add(state.promotions);
            fallbacks = fallbacks.saturating_add(state.fallbacks);
            if state.mapped {
                mapped += 1;
            }
            if state.fallback {
                fallback += 1;
            }
            hot += state
                .tiles
                .iter()
                .filter(|tile| {
                    tile.up > 0
                        && !tile.cpu_read
                        && !tile.gpu_write
                        && frame.saturating_sub(tile.last_use) <= HOT_FRAMES
                })
                .count();
        }
    }
    if windows != 0 {
        tracing::debug!(
            frame,
            frames,
            "mixed-window tile mapper prototype (LARP_MIXED_TILES): {windows} windows in loose window pool, {mapped} mapped, {fallback} fallen back, {promotions} promotions, {fallbacks} fallbacks, {hot}/{tiles} hot streaming tiles"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_aligned_pool_windows_are_selected() {
        assert!(pool_selected(4 << 20));
        assert!(pool_selected(8 << 20));
        assert!(!pool_selected((4 << 20) - TILE));
        assert!(!pool_selected((4 << 20) + 1));
    }

    #[test]
    fn hot_streaming_tiles_promote_after_enough_refresh() {
        let window = Window::new(4 << 20);
        for i in 0..(PROMOTE_TILES - 1) {
            window.copy_up(i as u64 * TILE, TILE, 10);
        }
        assert!(!window.should_promote(10));
        window.copy_up((PROMOTE_TILES - 1) as u64 * TILE, TILE, 10);
        assert!(window.should_promote(10));
        assert!(!window.should_promote(10 + HOT_FRAMES + 1));
    }

    #[test]
    fn gpu_write_or_cpu_read_blocks_promotion() {
        let window = Window::new(4 << 20);
        for i in 0..(PROMOTE_TILES as u64) {
            window.copy_up(i * TILE, TILE, 5);
        }
        window.gpu_write(TILE, 64, 5);
        assert!(!window.should_promote(5));

        let window = Window::new(4 << 20);
        for i in 0..(PROMOTE_TILES as u64) {
            window.copy_up(i * TILE, TILE, 5);
        }
        window.cpu_read(TILE, 64, 5);
        assert!(!window.should_promote(5));
    }

    #[test]
    fn cpu_read_on_mapped_window_falls_back_and_stays_fallback() {
        let window = Window::new(4 << 20);
        for i in 0..(PROMOTE_TILES as u64) {
            window.copy_up(i * TILE, TILE, 5);
        }
        let mapped = window.promoted_state();
        assert!(!mapped.wants_fallback());
        mapped.cpu_read(3 * TILE + 7, 1, 6);
        assert!(mapped.wants_fallback());
        assert!(!mapped.should_promote(6));
        let fallen = mapped.fallback_state();
        assert!(!fallen.should_promote(6));
        assert!(!fallen.wants_fallback());
        for i in 0..8u64 {
            fallen.copy_up(i * TILE, TILE, 7);
        }
        assert!(!fallen.should_promote(7), "fallback is sticky");
    }

    #[test]
    fn reads_outside_window_are_ignored() {
        let window = Window::new(4 << 20);
        window.cpu_read(4 << 20, 64, 1);
        window.gpu_write(u64::MAX, 64, 1);
        for i in 0..8u64 {
            window.copy_up(i * TILE, TILE, 1);
        }
        assert!(window.should_promote(1));
    }
}
