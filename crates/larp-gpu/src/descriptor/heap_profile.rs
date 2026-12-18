//! Always-on cumulative profile of the host descriptor heaps (view and
//! sampler heaps) and their slot and dynamic-allocator locks.
//!
//! Counter changes go to thread-local cells first and join the process totals
//! every 256 events, or when the thread ends. Lock waits and holds use two
//! processor tick reads around the lock; a `try_lock` succeeds without
//! blocking and only a failed try takes the blocking path. No policy changes:
//! the report shows where time and rebuilds go before the heap layout changes.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::Instant;

use crate::renderopt::{Made, MadeSlot};

/// Heap sides and the dynamic-slot allocator lock id.
pub(crate) const VIEW: usize = 0;
pub(crate) const SAMPLER: usize = 1;
const SIDES: usize = 2;
/// Lock id for the dynamic slot allocator (`HostHeap::next`).
pub(crate) const DYNAMIC: usize = 2;

/// Per-side make counters.
pub(crate) const CALLS: usize = 0;
pub(crate) const FAST_PATHS: usize = 1;
pub(crate) const REBUILDS: usize = 2;
pub(crate) const REMAKE_CALLS: usize = 3;
pub(crate) const REMAKE_REBUILDS: usize = 4;
pub(crate) const DEFERRED: usize = 5;
pub(crate) const FAILED_UPLOADS: usize = 6;
pub(crate) const CLEARED: usize = 7;
pub(crate) const HELD: usize = 8;
pub(crate) const UNCHANGED: usize = 9;
const FIELDS: usize = 10;

const LOCK_ACQUISITIONS: usize = 0;
const LOCK_CONTENDED: usize = 1;
const LOCK_WAIT_TICKS: usize = 2;
const LOCK_HOLD_TICKS: usize = 3;
const LOCK_FIELDS: usize = 4;
const LOCKS: usize = 3;

const N: usize = SIDES * FIELDS + LOCKS * LOCK_FIELDS;

const fn side_slot(side: usize, field: usize) -> usize {
    side * FIELDS + field
}

const fn lock_slot(lock: usize, field: usize) -> usize {
    SIDES * FIELDS + lock * LOCK_FIELDS + field
}

static TOTALS: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static BASE: OnceLock<(Instant, u64)> = OnceLock::new();
const FLUSH_EVERY: u32 = 256;

thread_local! {
    static LOCAL: Local = const {
        Local {
            cells: [const { Cell::new(0) }; N],
            events: Cell::new(0),
        }
    };
}

struct Local {
    cells: [Cell<u64>; N],
    events: Cell<u32>,
}

impl Drop for Local {
    fn drop(&mut self) {
        flush_local(self);
    }
}

/// The processor's tick count.
#[inline]
fn ticks() -> u64 {
    // SAFETY: reads the time stamp counter.
    #[allow(unused_unsafe)]
    unsafe {
        core::arch::x86_64::_rdtsc()
    }
}

fn flush_local(local: &Local) {
    BASE.get_or_init(|| (Instant::now(), ticks()));
    for (cell, total) in local.cells.iter().zip(TOTALS.iter()) {
        let n = cell.replace(0);
        if n != 0 {
            total.fetch_add(n, Relaxed);
        }
    }
    local.events.set(0);
}

#[inline]
fn add_slot(local: &Local, slot: usize, n: u64) {
    let cell = &local.cells[slot];
    cell.set(cell.get() + n);
}

#[inline]
fn bump_events(local: &Local) {
    let events = local.events.get() + 1;
    if events >= FLUSH_EVERY {
        flush_local(local);
    } else {
        local.events.set(events);
    }
}

/// Counts one make event for `side` and `field`.
#[inline]
pub(crate) fn count(side: usize, field: usize) {
    debug_assert!(side < SIDES && field < FIELDS);
    LOCAL.with(|local| {
        add_slot(local, side_slot(side, field), 1);
        bump_events(local);
    });
}

fn record_lock(lock: usize, contended: bool, wait_ticks: u64, hold_ticks: u64) {
    debug_assert!(lock < LOCKS);
    LOCAL.with(|local| {
        add_slot(local, lock_slot(lock, LOCK_ACQUISITIONS), 1);
        if contended {
            add_slot(local, lock_slot(lock, LOCK_CONTENDED), 1);
            add_slot(local, lock_slot(lock, LOCK_WAIT_TICKS), wait_ticks);
        }
        add_slot(local, lock_slot(lock, LOCK_HOLD_TICKS), hold_ticks);
        bump_events(local);
    });
}

/// A held slot lock of a host heap (`HostHeap::made`), timed from the
/// successful lock to the drop. Counts one acquisition for `side`.
pub(crate) struct TimedMade<'a> {
    slot: MadeSlot<'a>,
    side: usize,
    acquired: u64,
    contended: bool,
    waited: u64,
}

impl<'a> TimedMade<'a> {
    /// Tries the lock first; only a failed try waits on the blocking lock.
    pub(crate) fn lock(made: &'a Made, side: usize, index: u32) -> Self {
        let started = ticks();
        match made.try_lock(index) {
            Some(slot) => {
                let acquired = ticks();
                Self {
                    slot,
                    side,
                    acquired,
                    contended: false,
                    waited: 0,
                }
            }
            None => {
                let slot = made.lock(index);
                let acquired = ticks();
                Self {
                    slot,
                    side,
                    acquired,
                    contended: true,
                    waited: acquired.wrapping_sub(started),
                }
            }
        }
    }

    /// Whether another holder made this acquisition wait.
    #[allow(dead_code)]
    pub(crate) fn contended(&self) -> bool {
        self.contended
    }

    /// Ticks waited before this acquisition.
    #[allow(dead_code)]
    pub(crate) fn waited_ticks(&self) -> u64 {
        self.waited
    }
}

impl<'a> std::ops::Deref for TimedMade<'a> {
    type Target = MadeSlot<'a>;

    fn deref(&self) -> &Self::Target {
        &self.slot
    }
}

impl<'a> std::ops::DerefMut for TimedMade<'a> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slot
    }
}

impl Drop for TimedMade<'_> {
    fn drop(&mut self) {
        let hold = ticks().wrapping_sub(self.acquired);
        record_lock(self.side, self.contended, self.waited, hold);
    }
}

/// A held dynamic-slot allocator lock (`HostHeap::next`), timed the same way.
pub(crate) struct TimedNext<'a, T> {
    guard: MutexGuard<'a, T>,
    acquired: u64,
    contended: bool,
    waited: u64,
}

impl<'a, T> TimedNext<'a, T> {
    pub(crate) fn lock(mutex: &'a Mutex<T>) -> Self {
        let started = ticks();
        match mutex.try_lock() {
            Ok(guard) => {
                let acquired = ticks();
                Self {
                    guard,
                    acquired,
                    contended: false,
                    waited: 0,
                }
            }
            Err(TryLockError::Poisoned(error)) => {
                let guard = error.into_inner();
                let acquired = ticks();
                Self {
                    guard,
                    acquired,
                    contended: false,
                    waited: 0,
                }
            }
            Err(TryLockError::WouldBlock) => {
                let guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
                let acquired = ticks();
                Self {
                    guard,
                    acquired,
                    contended: true,
                    waited: acquired.wrapping_sub(started),
                }
            }
        }
    }
}

impl<T> std::ops::Deref for TimedNext<'_, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl<T> std::ops::DerefMut for TimedNext<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

impl<T> Drop for TimedNext<'_, T> {
    fn drop(&mut self) {
        let hold = ticks().wrapping_sub(self.acquired);
        record_lock(DYNAMIC, self.contended, self.waited, hold);
    }
}


#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SideTotals {
    pub(crate) calls: u64,
    pub(crate) fast_paths: u64,
    pub(crate) rebuilds: u64,
    pub(crate) remake_calls: u64,
    pub(crate) remake_rebuilds: u64,
    pub(crate) deferred: u64,
    pub(crate) failed_uploads: u64,
    pub(crate) cleared: u64,
    pub(crate) held: u64,
    pub(crate) unchanged: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LockTotals {
    pub(crate) acquisitions: u64,
    pub(crate) contended: u64,
    pub(crate) wait_ticks: u64,
    pub(crate) hold_ticks: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Profile {
    pub(crate) view: SideTotals,
    pub(crate) sampler: SideTotals,
    pub(crate) view_locks: LockTotals,
    pub(crate) sampler_locks: LockTotals,
    pub(crate) dynamic_locks: LockTotals,
}

fn load_side(side: usize) -> SideTotals {
    let get = |field: usize| TOTALS[side_slot(side, field)].load(Relaxed);
    SideTotals {
        calls: get(CALLS),
        fast_paths: get(FAST_PATHS),
        rebuilds: get(REBUILDS),
        remake_calls: get(REMAKE_CALLS),
        remake_rebuilds: get(REMAKE_REBUILDS),
        deferred: get(DEFERRED),
        failed_uploads: get(FAILED_UPLOADS),
        cleared: get(CLEARED),
        held: get(HELD),
        unchanged: get(UNCHANGED),
    }
}

fn load_lock(lock: usize) -> LockTotals {
    let get = |field: usize| TOTALS[lock_slot(lock, field)].load(Relaxed);
    LockTotals {
        acquisitions: get(LOCK_ACQUISITIONS),
        contended: get(LOCK_CONTENDED),
        wait_ticks: get(LOCK_WAIT_TICKS),
        hold_ticks: get(LOCK_HOLD_TICKS),
    }
}

/// The cumulative profile since the start. Flushes this thread's pending cells.
pub(crate) fn snapshot() -> Profile {
    let _ = LOCAL.try_with(|local| flush_local(local));
    Profile {
        view: load_side(VIEW),
        sampler: load_side(SAMPLER),
        view_locks: load_lock(VIEW),
        sampler_locks: load_lock(SAMPLER),
        dynamic_locks: load_lock(DYNAMIC),
    }
}

/// Milliseconds per processor tick since the start.
fn tick_ms() -> f64 {
    let (at, t) = BASE.get_or_init(|| (Instant::now(), ticks()));
    let elapsed = ticks().wrapping_sub(*t).max(1) as f64;
    at.elapsed().as_secs_f64() * 1e3 / elapsed
}

fn format_side(name: &str, side: SideTotals) -> String {
    format!(
        "{name} heaps: {} make calls, {} fast paths, {} rebuilds, {} remake calls ({} rebuilt), {} deferred, \
         {} failed uploads, {} cleared, {} held, {} unchanged",
        side.calls,
        side.fast_paths,
        side.rebuilds,
        side.remake_calls,
        side.remake_rebuilds,
        side.deferred,
        side.failed_uploads,
        side.cleared,
        side.held,
        side.unchanged
    )
}

fn format_lock(name: &str, lock: LockTotals, per_tick_ms: f64) -> String {
    format!(
        "{name}: {} acquisitions, {} contended, {:.1} ms waiting, {:.1} ms holding",
        lock.acquisitions,
        lock.contended,
        lock.wait_ticks as f64 * per_tick_ms,
        lock.hold_ticks as f64 * per_tick_ms
    )
}

/// One info report line with all cumulative counters and lock times.
pub(crate) fn format(profile: &Profile, per_tick_ms: f64) -> String {
    format!(
        "heaps: host descriptor heap profile since the start: {}; {}; locks in milliseconds: made view {}\
         ; made sampler {}; dynamic slots {}",
        format_side("view", profile.view),
        format_side("sampler", profile.sampler),
        format_lock("slots", profile.view_locks, per_tick_ms),
        format_lock("slots", profile.sampler_locks, per_tick_ms),
        format_lock("allocator", profile.dynamic_locks, per_tick_ms)
    )
}

/// Logs the cumulative heap profile as one info line.
pub(crate) fn line(profile: &Profile) {
    tracing::info!("{}", format(profile, tick_ms()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::thread;
    use std::time::Duration;

    fn delta(after: u64, before: u64) -> u64 {
        after.saturating_sub(before)
    }

    #[test]
    fn counts_are_separate_per_side_and_flush_when_a_thread_ends() {
        let before = snapshot();
        count(VIEW, CALLS);
        count(VIEW, FAST_PATHS);
        count(VIEW, REBUILDS);
        count(SAMPLER, REMAKE_CALLS);
        count(SAMPLER, DEFERRED);
        let after = snapshot();
        assert!(delta(after.view.calls, before.view.calls) >= 1);
        assert!(delta(after.view.fast_paths, before.view.fast_paths) >= 1);
        assert!(delta(after.view.rebuilds, before.view.rebuilds) >= 1);
        assert!(delta(after.sampler.remake_calls, before.sampler.remake_calls) >= 1);
        assert!(delta(after.sampler.deferred, before.sampler.deferred) >= 1);

        let before = snapshot();
        thread::spawn(|| {
            for _ in 0..300 {
                count(SAMPLER, UNCHANGED);
            }
        })
        .join()
        .unwrap();
        let after = snapshot();
        assert!(delta(after.sampler.unchanged, before.sampler.unchanged) >= 300);
    }

    #[test]
    fn remade_and_failure_counters_keep_their_own_fields() {
        let before = snapshot();
        for field in [
            REMAKE_REBUILDS,
            FAILED_UPLOADS,
            CLEARED,
            HELD,
        ] {
            count(SAMPLER, field);
        }
        let after = snapshot();
        assert!(delta(after.sampler.remake_rebuilds, before.sampler.remake_rebuilds) >= 1);
        assert!(delta(after.sampler.failed_uploads, before.sampler.failed_uploads) >= 1);
        assert!(delta(after.sampler.cleared, before.sampler.cleared) >= 1);
        assert!(delta(after.sampler.held, before.sampler.held) >= 1);
    }

    #[test]
    fn made_lock_times_the_uncontended_path_and_counts_an_acquisition() {
        let made = Made::new(4);
        let before = snapshot();
        {
            let mut guard = TimedMade::lock(&made, VIEW, 3);
            assert!(!guard.contended());
            guard.set(7);
            thread::sleep(Duration::from_millis(1));
        }
        let after = snapshot();
        assert_eq!(made.lock(3).get(), 7);
        assert!(delta(after.view_locks.acquisitions, before.view_locks.acquisitions) >= 1);
        assert!(delta(after.view_locks.hold_ticks, before.view_locks.hold_ticks) > 0);
        assert_eq!(
            delta(after.sampler_locks.acquisitions, before.sampler_locks.acquisitions),
            0,
            "a view lock must not count as a sampler lock"
        );
    }

    #[test]
    fn made_lock_counts_contention_wait_and_hold_on_its_side() {
        let made = Made::new(2);
        let barrier = Barrier::new(2);
        let before = snapshot();
        thread::scope(|scope| {
            scope.spawn(|| {
                let _held = made.lock(1);
                barrier.wait();
                thread::sleep(Duration::from_millis(30));
            });
            barrier.wait();
            let guard = TimedMade::lock(&made, SAMPLER, 1);
            assert!(guard.contended());
            assert!(guard.waited_ticks() > 0);
            thread::sleep(Duration::from_millis(1));
        });
        let after = snapshot();
        assert!(delta(after.sampler_locks.acquisitions, before.sampler_locks.acquisitions) >= 1);
        assert!(delta(after.sampler_locks.contended, before.sampler_locks.contended) >= 1);
        assert!(delta(after.sampler_locks.wait_ticks, before.sampler_locks.wait_ticks) > 0);
        assert!(delta(after.sampler_locks.hold_ticks, before.sampler_locks.hold_ticks) > 0);
        assert_eq!(
            delta(after.view_locks.contended, before.view_locks.contended),
            0,
            "a sampler lock must not count as a view lock"
        );
    }

    #[test]
    fn dynamic_lock_times_contention_and_counts_the_allocator_side() {
        let mutex = Mutex::new(5u32);
        let before = snapshot();
        {
            let mut guard = TimedNext::lock(&mutex);
            *guard += 2;
            thread::sleep(Duration::from_millis(1));
        }
        let mutex = Mutex::new(5u32);
        let barrier = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                let _held = mutex.lock().unwrap_or_else(|e| e.into_inner());
                barrier.wait();
                thread::sleep(Duration::from_millis(30));
            });
            barrier.wait();
            let mut guard = TimedNext::lock(&mutex);
            *guard += 1;
        });
        let after = snapshot();
        assert!(delta(after.dynamic_locks.acquisitions, before.dynamic_locks.acquisitions) >= 2);
        assert!(delta(after.dynamic_locks.contended, before.dynamic_locks.contended) >= 1);
        assert!(delta(after.dynamic_locks.wait_ticks, before.dynamic_locks.wait_ticks) > 0);
        assert!(delta(after.dynamic_locks.hold_ticks, before.dynamic_locks.hold_ticks) > 0);
    }

    #[test]
    fn report_line_names_every_counter_and_lock_group() {
        let profile = Profile {
            view: SideTotals {
                calls: 12,
                fast_paths: 8,
                rebuilds: 3,
                remake_calls: 2,
                remake_rebuilds: 1,
                deferred: 4,
                failed_uploads: 1,
                cleared: 2,
                held: 5,
                unchanged: 6,
            },
            sampler: SideTotals::default(),
            view_locks: LockTotals {
                acquisitions: 9,
                contended: 2,
                wait_ticks: 2000,
                hold_ticks: 4000,
            },
            sampler_locks: LockTotals::default(),
            dynamic_locks: LockTotals {
                acquisitions: 7,
                contended: 1,
                wait_ticks: 1000,
                hold_ticks: 3000,
            },
        };
        let text = format(&profile, 0.001);
        assert!(text.starts_with("heaps: host descriptor heap profile since the start: "));
        assert!(text.contains("view heaps: 12 make calls, 8 fast paths, 3 rebuilds, 2 remake calls (1 rebuilt), 4 deferred, 1 failed uploads, 2 cleared, 5 held, 6 unchanged"));
        assert!(text.contains("sampler heaps: 0 make calls"));
        assert!(text.contains("made view slots: 9 acquisitions, 2 contended, 2.0 ms waiting, 4.0 ms holding"));
        assert!(text.contains("dynamic slots allocator: 7 acquisitions, 1 contended, 1.0 ms waiting, 3.0 ms holding"));
    }
}
