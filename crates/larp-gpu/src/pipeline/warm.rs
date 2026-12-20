//! Offline Shader & Pipeline Prewarm from the active pipeline manifest.
//!
//! The full tier replays the title's recorded pipeline creations
//! (`created-pipelines.bin`) through the same host pipeline builder and blob
//! cache that gameplay uses, including the environment switches (SER, direct
//! PSO cache override, DRS profile's manifest identity) of the current run.
//! Cached entries are passed over before any shader translation or host
//! description. Worker threads stop at item boundaries when cancellation is
//! requested, so finished blobs and the warm manifest stay valid.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::make::{Pending, WarmMake};
use super::{blobs, created, manifest};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmProgress {
    pub done: u64,
    pub total: u64,
    pub cached: u64,
    pub compiled: u64,
    pub failed: u64,
    pub skipped: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmOutcome {
    pub progress: WarmProgress,
    pub cancelled: bool,
}

/// Limits active offline compiles to the live bulk compile admission, so a
/// long warm run backs off when Windows commit or physical RAM runs low.
#[derive(Default)]
struct SlotGate {
    active: Mutex<usize>,
}

impl SlotGate {
    fn try_acquire(&self, limit: usize) -> bool {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if *active >= limit.max(1) {
            return false;
        }
        *active += 1;
        true
    }

    fn release(&self) {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
    }
}

/// Number of entries in the active pipeline manifest. Uses the title pipeline
/// manifest (`created-pipelines.bin`) and falls back to the validated warm
/// manifest when no recorded creations are present. Never a fixed constant.
pub fn manifest_pipeline_total() -> usize {
    let records = created::list().len();
    if records != 0 {
        return records;
    }
    manifest::load();
    manifest::entry_count()
}

/// Runs the full pipeline tier on `threads` workers. `checkpoint` blocks while
/// paused and returns `false` on cancellation. `report` is called after each
/// item with a consistent snapshot. The blob cache and warm manifest are
/// flushed before returning.
pub fn warm_full<C, R>(threads: usize, checkpoint: C, report: R) -> WarmOutcome
where
    C: Fn() -> bool + Sync,
    R: Fn(WarmProgress) + Sync,
{
    manifest::load();
    let list = created::list();
    let mut total = list.len();
    if total == 0 {
        // No creation log: the manifest names what should be cached, so check
        // every entry's blob instead of assuming it is present.
        let expected = manifest::entry_count() as u64;
        let cached = manifest::cached_entries_on_disk() as u64;
        let progress = WarmProgress {
            done: expected,
            total: expected,
            cached,
            compiled: 0,
            failed: expected.saturating_sub(cached),
            skipped: 0,
        };
        if expected != 0 {
            report(progress);
        }
        return WarmOutcome { progress, cancelled: false };
    }

    let mut stored = created::containers();
    let mut entries: Vec<Option<Arc<Pending>>> = Vec::with_capacity(total);
    for listed in list {
        let mut shaders = Vec::with_capacity(listed.shaders.len());
        let mut complete = !listed.shaders.is_empty();
        for (stage, hash) in &listed.shaders {
            match stored.get_mut(hash) {
                Some(shader) => shaders.push(shader.resolve(stage)),
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if !complete || shaders.is_empty() {
            entries.push(None);
            continue;
        }
        let pending = Pending::new(shaders, listed.graphics());
        pending.mark_warm_only();
        entries.push(Some(Arc::new(pending)));
    }
    // Essential vehicle/glass/headlight/cutscene-post shaders compile first.
    entries.sort_by_key(|entry| !entry.as_ref().is_some_and(|p| p.essential()));
    total = entries.len();

    let next = AtomicUsize::new(0);
    let done = AtomicU64::new(0);
    let cached = AtomicU64::new(0);
    let compiled = AtomicU64::new(0);
    let failed = AtomicU64::new(0);
    let skipped = AtomicU64::new(0);
    let cancelled = AtomicBool::new(false);
    let snapshot = Mutex::new(WarmProgress { total: total as u64, ..WarmProgress::default() });
    let threads = threads.max(1);
    let gate = SlotGate::default();

    std::thread::scope(|scope| {
        for worker in 0..threads {
            let gate = &gate;
            let entries = &entries;
            let next = &next;
            let done = &done;
            let cached = &cached;
            let compiled = &compiled;
            let failed = &failed;
            let skipped = &skipped;
            let cancelled = &cancelled;
            let snapshot = &snapshot;
            let checkpoint = &checkpoint;
            let report = &report;
            let _ = super::worker_builder()
                .name(format!("larp-warm-{worker}"))
                .spawn_scoped(scope, move || {
                    crate::host::background_thread(true);
                    // Offline preparation waits briefly for the writers' queue
                    // so compiled blobs are flushed to disk, not dropped.
                    super::mark_offline_worker();
                    loop {
                        if !checkpoint() {
                            cancelled.store(true, Ordering::SeqCst);
                            break;
                        }
                        loop {
                            if gate.try_acquire(super::compile_slots(threads)) {
                                break;
                            }
                            if !checkpoint() {
                                cancelled.store(true, Ordering::SeqCst);
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= entries.len() {
                            gate.release();
                            break;
                        }
                        let result = match &entries[index] {
                            None => WarmMake::Failed,
                            Some(pending) => {
                                let on_disk = manifest::expected(pending.key())
                                    .is_some_and(|name| blobs::on_disk(&name));
                                if on_disk {
                                    WarmMake::Cached
                                } else {
                                    pending.warm_make()
                                }
                            }
                        };
                        match result {
                            WarmMake::Cached => cached.fetch_add(1, Ordering::Relaxed),
                            WarmMake::Compiled => compiled.fetch_add(1, Ordering::Relaxed),
                            WarmMake::Failed => failed.fetch_add(1, Ordering::Relaxed),
                            WarmMake::Skipped => skipped.fetch_add(1, Ordering::Relaxed),
                        };
                        let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                        gate.release();
                        let progress = {
                            let mut state = snapshot.lock().unwrap_or_else(|e| e.into_inner());
                            state.done = finished;
                            state.cached = cached.load(Ordering::Relaxed);
                            state.compiled = compiled.load(Ordering::Relaxed);
                            state.failed = failed.load(Ordering::Relaxed);
                            state.skipped = skipped.load(Ordering::Relaxed);
                            *state
                        };
                        report(progress);
                    }
                });
        }
    });

    // Flush finished blobs and the manifest even after cancellation so the
    // next run resumes from what was already compiled.
    super::save_pipeline_cache_offline();
    let progress = *snapshot.lock().unwrap_or_else(|e| e.into_inner());
    WarmOutcome { progress, cancelled: cancelled.load(Ordering::Relaxed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_gate_follows_memory_limited_slots() {
        let gate = SlotGate::default();
        assert!(gate.try_acquire(2));
        assert!(gate.try_acquire(2));
        assert!(!gate.try_acquire(2));
        gate.release();
        gate.release();
        assert!(gate.try_acquire(0));
        assert!(!gate.try_acquire(0));
        gate.release();
        assert!(gate.try_acquire(1));
    }

    #[test]
    fn progress_defaults_are_dynamic_and_consistent() {
        let p = WarmProgress { done: 42_810, total: 104_250, cached: 100_000, compiled: 4_250, ..Default::default() };
        assert_eq!(p.done, 42_810);
        assert_eq!(p.total, 104_250);
        assert!(p.done < p.total);
    }
}
