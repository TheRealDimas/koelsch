//! Adapted from @marquezinii's #1296. Publish only a multiplier, in quarters
//! of the title's per-frame allowance. The streaming thread applies it to
//! the eligibility check. Neither thread needs an address in the image.
//!
//! The same module watches the title's camera on the frame origin: high
//! speed and sudden cuts raise the streaming request allowance, a cutscene
//! keeps it raised for its first ten frames, and a stopped camera marks a
//! low-velocity moment for background cleanup.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::dlssfg::Camera;

const NATIVE: u32 = 4;
/// Streaming boost during a cutscene (4x).
const CUTSCENE_QUARTERS: u32 = 16;
/// First frames of a cutscene whose non-critical mip uploads do not wait.
const CUTSCENE_FRAMES: u32 = 10;
/// Consecutive stopped frames before a low-velocity cleanup moment.
const LOW_VELOCITY_FRAMES: u32 = 45;
/// Free VRAM needed before adaptive limits or the motion boost act.
const VRAM_HEADROOM_MIN: u64 = 1536 << 20;

// Zero until the eligibility detour has actually been placed.
// This one number is the entire message. It publishes no other memory.
static QUARTERS: AtomicU32 = AtomicU32::new(0);
static MOTION_QUARTERS: AtomicU32 = AtomicU32::new(NATIVE);
static CUTSCENE: AtomicBool = AtomicBool::new(false);
static LOW_VELOCITY: AtomicBool = AtomicBool::new(false);

static CAMERA_SOURCE: OnceLock<fn() -> Option<Camera>> = OnceLock::new();

/// Latest camera motion sample for the streaming threads: speed (f32 bits),
/// forward direction (f32 bits per axis) and field of view (f32 bits).
static SPEED_BITS: AtomicU32 = AtomicU32::new(0);
static FORWARD_BITS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static VELOCITY_BITS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static FOV_BITS: AtomicU32 = AtomicU32::new(0);

fn f32_bits(v: f32) -> u32 {
    v.to_bits()
}

fn bits_f32(v: u32) -> f32 {
    f32::from_bits(v)
}

fn publish_motion(speed: f64, forward: [f64; 3], velocity: [f64; 3], fov: f64) {
    if !(speed.is_finite() && speed >= 0.0 && fov.is_finite()
        && velocity.iter().all(|v| v.is_finite()))
    {
        SPEED_BITS.store(0.0f32.to_bits(), Relaxed);
        for axis in &VELOCITY_BITS {
            axis.store(0.0f32.to_bits(), Relaxed);
        }
        return;
    }
    SPEED_BITS.store(f32_bits(speed as f32), Relaxed);
    for i in 0..3 {
        FORWARD_BITS[i].store(f32_bits(forward[i] as f32), Relaxed);
        VELOCITY_BITS[i].store(f32_bits(velocity[i] as f32), Relaxed);
    }
    FOV_BITS.store(f32_bits(fov as f32), Relaxed);
}

fn forget_motion() {
    SPEED_BITS.store(0.0f32.to_bits(), Relaxed);
    for axis in &VELOCITY_BITS {
        axis.store(0.0f32.to_bits(), Relaxed);
    }
}

/// Camera speed in metres per second from the last frame step.
pub fn camera_speed() -> f32 {
    bits_f32(SPEED_BITS.load(Relaxed))
}

/// Unit camera forward vector from the last frame step, if known.
pub fn camera_forward() -> Option<[f32; 3]> {
    let f = [bits_f32(FORWARD_BITS[0].load(Relaxed)), bits_f32(FORWARD_BITS[1].load(Relaxed)), bits_f32(FORWARD_BITS[2].load(Relaxed))];
    let n = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
    (n > 1e-4 && n.is_finite()).then(|| [f[0] / n, f[1] / n, f[2] / n])
}

/// Camera velocity vector in metres per second from the last frame step.
pub fn camera_velocity() -> [f32; 3] {
    [
        bits_f32(VELOCITY_BITS[0].load(Relaxed)),
        bits_f32(VELOCITY_BITS[1].load(Relaxed)),
        bits_f32(VELOCITY_BITS[2].load(Relaxed)),
    ]
}

/// Vertical/field of view in degrees from the last frame step (90 default).
pub fn camera_fov() -> f32 {
    let fov = bits_f32(FOV_BITS.load(Relaxed));
    if fov.is_finite() && fov > 1.0 { fov } else { 90.0 }
}

/// Discrete camera speed class (0 still, 1 walking, 2 driving, 3 fast).
pub fn speed_tier() -> u32 {
    let speed = camera_speed();
    if speed >= 25.0 {
        3
    } else if speed >= 8.0 {
        2
    } else if speed >= 3.0 {
        1
    } else {
        0
    }
}

/// True when the card has more than 1.5 GB free VRAM above the DXGI budget
/// and is not under memory pressure. Multi-mip jump promotion uses this.
pub fn headroom_ok() -> bool {
    scaling_allowed()
}

/// Streaming band after multi-mip jump promotion (2-3 levels when free VRAM
/// headroom is above 1.5 GB).
pub fn promoted_band(base: u32) -> u32 {
    crate::texture_stream::promote_band(base, headroom_ok(), crate::texture_stream::mode(), speed_tier())
}

/// Forward-frustum mip request priority multiplier from camera motion.
pub fn forward_priority() -> f32 {
    let forward = camera_forward().unwrap_or([0.0, 0.0, 1.0]);
    crate::texture_stream::forward_priority(forward, camera_velocity(), camera_fov())
}

/// Velocity/FOV prefetch multiplier applied to streaming distance thresholds,
/// scaled by forward-frustum priority so road, sign and facade tiles ahead of
/// a fast vehicle promote earlier.
pub fn prefetch_lead() -> f32 {
    let base = crate::texture_stream::prefetch_lead(
        camera_speed(),
        camera_fov(),
        crate::texture_stream::mode(),
    );
    base * forward_priority().min(1.5)
}

/// Called once, before the title starts.
pub fn enable() {
    QUARTERS.store(NATIVE, Relaxed);
}

/// Sets what reads the title's camera on the thread of the frame origin.
pub fn set_camera_source(source: fn() -> Option<Camera>) {
    let _ = CAMERA_SOURCE.set(source);
}

pub(super) struct Sample {
    at: Instant,
    target: Duration,
    slow: bool,
}

fn under_pressure() -> bool {
    pressure(crate::cardmem::pressure_level(), crate::heaps::low_ram())
}

fn pressure(vram_level: u32, low_ram: bool) -> bool {
    vram_level > 0 || low_ram
}

fn free_vram() -> Option<u64> {
    crate::cardmem::figures()
        .filter(|f| f.budget != 0)
        .map(|f| f.budget.saturating_sub(f.used))
        .or_else(|| {
            crate::host::host()
                .and_then(|h| h.video_memory())
                .filter(|m| m[0] != 0)
                .map(|m| m[0].saturating_sub(m[1]))
        })
}

fn vram_headroom_ok(free: Option<u64>) -> bool {
    free.is_some_and(|free| free > VRAM_HEADROOM_MIN)
}

/// Adaptive scaling and velocity boosts act only above 1.5 GB free VRAM and
/// without card or heap pressure.
fn scaling_allowed() -> bool {
    vram_headroom_ok(free_vram()) && !under_pressure()
}

/// True during the first ten frames after a camera cut.
pub fn in_cutscene() -> bool {
    CUTSCENE.load(Relaxed)
}

/// True after a sustained stopped camera (pause, map, or menus in the world).
pub fn low_velocity() -> bool {
    LOW_VELOCITY.load(Relaxed)
}

pub(super) fn frame() {
    let now = Instant::now();
    let activity = {
        let mut motion = MOTION.lock().unwrap_or_else(|e| e.into_inner());
        motion.step(CAMERA_SOURCE.get().and_then(|source| source()), now)
    };
    MOTION_QUARTERS.store(activity.quarters, Relaxed);
    CUTSCENE.store(activity.cutscene, Relaxed);
    LOW_VELOCITY.store(activity.low_velocity, Relaxed);
    if QUARTERS.load(Relaxed) == 0 {
        return;
    }
    // Serialize origin samples and live cap changes with the pacing clock.
    let mut clock = super::clock();
    let target = clock.timer.as_ref().map_or(Duration::ZERO, |c| c.interval);
    let quarters = sample(
        &mut clock.mip_sample,
        now,
        target,
        under_pressure(),
    );
    QUARTERS.store(quarters, Relaxed);
}

fn sample(previous: &mut Option<Sample>, at: Instant, target: Duration, pressure: bool) -> u32 {
    let old = previous.take();
    let current = previous.insert(Sample {
        at,
        target,
        slow: false,
    });
    let Some(old) = old else { return NATIVE };
    let elapsed = at.saturating_duration_since(old.at);
    if pressure || target.is_zero() || target != old.target || elapsed >= Duration::from_millis(250)
    {
        return NATIVE;
    }
    // Nearest quarter absorbs pacing jitter and rounded periods (e.g.
    // 50,000 us at 16,667 us per frame is three frames).
    let period = target.as_nanos();
    let quarters = ((elapsed.as_nanos() * 4 + period / 2) / period).min(16) as u32;
    if quarters <= NATIVE {
        return NATIVE;
    }
    current.slow = true;
    if old.slow { quarters } else { NATIVE }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Step {
    cut: bool,
    boost: u32,
    stopped: bool,
    speed: f64,
    forward: [f64; 3],
    velocity: [f64; 3],
    fov: f64,
}

fn axis(camera: &Camera, row: usize) -> [f64; 3] {
    [camera.matrix[row][0] as f64, camera.matrix[row][1] as f64, camera.matrix[row][2] as f64]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Classifies one camera step (the matrix rows hold right, up, back, and
/// position, as the title's viewport record does).
fn classify(previous: &Camera, current: &Camera, seconds: f64) -> Step {
    if !(seconds.is_finite() && seconds > 0.0) {
        return Step { cut: false, boost: NATIVE, stopped: false, speed: 0.0, forward: [0.0; 3], velocity: [0.0; 3], fov: 90.0 };
    }
    let (right0, up0, back0, at0) = (axis(previous, 0), axis(previous, 1), axis(previous, 2), axis(previous, 3));
    let (right1, up1, back1, at1) = (axis(current, 0), axis(current, 1), axis(current, 2), axis(current, 3));
    if !([right0, up0, back0, at0, right1, up1, back1, at1].into_iter().flatten().all(f64::is_finite)) {
        return Step { cut: false, boost: NATIVE, stopped: false, speed: 0.0, forward: [0.0; 3], velocity: [0.0; 3], fov: 90.0 };
    }
    let moved = [at1[0] - at0[0], at1[1] - at0[1], at1[2] - at0[2]];
    let jump = norm(moved);
    let cos_turn = dot(back0, back1).min(dot(right0, right1)).min(dot(up0, up1));
    let turn = cos_turn.clamp(-1.0, 1.0).acos();
    let fov_change = (f64::from(current.fov_degrees) - f64::from(previous.fov_degrees)).abs();
    let speed = jump / seconds;
    let angular = turn / seconds;
    // A sudden teleport, near-frame rotation, or field-of-view snap is a cut.
    // Require a high speed too so a slow frame at driving speed is not a cut.
    let cut = (jump > 8.0 && speed > 40.0) || cos_turn < 0.75 || fov_change > 10.0;
    let boost = if cut {
        CUTSCENE_QUARTERS
    } else if speed >= 30.0 || angular >= 2.0 {
        16
    } else if speed >= 12.0 || angular >= 1.0 {
        12
    } else if speed >= 3.0 || angular >= 0.3 {
        8
    } else {
        NATIVE
    };
    let stopped = !cut && speed < 0.35 && angular < 0.05;
    let forward = [-back1[0], -back1[1], -back1[2]];
    let forward_len = norm(forward);
    let forward = if forward_len > 1e-9 { [forward[0] / forward_len, forward[1] / forward_len, forward[2] / forward_len] } else { [0.0; 3] };
    let velocity = [moved[0] / seconds, moved[1] / seconds, moved[2] / seconds];
    Step { cut, boost, stopped, speed, forward, velocity, fov: f64::from(current.fov_degrees) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Activity {
    quarters: u32,
    cutscene: bool,
    low_velocity: bool,
}

#[derive(Default)]
struct Tracker {
    last: Option<Camera>,
    at: Option<Instant>,
    cut: u32,
    stopped: u32,
}

impl Tracker {
    const fn new() -> Self {
        Self { last: None, at: None, cut: 0, stopped: 0 }
    }

    fn step(&mut self, camera: Option<Camera>, now: Instant) -> Activity {
        let Some(camera) = camera else {
            self.last = None;
            self.at = None;
            self.cut = 0;
            self.stopped = 0;
            forget_motion();
            return Activity { quarters: NATIVE, cutscene: false, low_velocity: false };
        };
        let previous = self.last.replace(camera).zip(self.at.replace(now));
        let Some((previous, at)) = previous else {
            self.cut = 0;
            self.stopped = 0;
            forget_motion();
            return Activity { quarters: NATIVE, cutscene: false, low_velocity: false };
        };
        let seconds = now.saturating_duration_since(at).as_secs_f64();
        if seconds <= 0.0 || seconds > 0.25 {
            self.cut = 0;
            self.stopped = 0;
            forget_motion();
            return Activity { quarters: NATIVE, cutscene: false, low_velocity: false };
        }
        let step = classify(&previous, &camera, seconds);
        publish_motion(step.speed, step.forward, step.velocity, step.fov);
        if step.cut {
            self.cut = CUTSCENE_FRAMES;
        } else if self.cut > 0 {
            self.cut -= 1;
        }
        if step.stopped {
            self.stopped = (self.stopped + 1).min(LOW_VELOCITY_FRAMES);
        } else {
            self.stopped = 0;
        }
        let cutscene = self.cut > 0;
        Activity {
            quarters: if cutscene { CUTSCENE_QUARTERS } else { step.boost },
            cutscene,
            low_velocity: !cutscene && self.stopped >= LOW_VELOCITY_FRAMES,
        }
    }
}

static MOTION: Mutex<Tracker> = Mutex::new(Tracker::new());

/// A single eligibility decision uses the same scale for both counts.
#[derive(Clone, Copy)]
pub struct Scale(u32);

pub fn scale() -> Option<Scale> {
    if !scaling_allowed() {
        return None;
    }
    let quarters = QUARTERS.load(Relaxed).max(MOTION_QUARTERS.load(Relaxed));
    (quarters > NATIVE).then_some(Scale(quarters))
}

impl Scale {
    /// For the title's unsigned comparison, count >= floor(limit * q / 4)
    /// iff floor((4 * count + 3) / q) >= limit. Thus even an identical
    /// rewrite is observed by the title's own load. Keep the range starting
    /// at 2^16 native so every unbounded limit (loading uses 2^20) compares
    /// exactly as before, even at or above the sentinel.
    pub fn count(self, count: u32) -> u32 {
        if count >= 1 << 16 {
            count
        } else {
            (4 * count + 3) / self.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(target_us: u64, intervals_us: &[u64]) -> Vec<u32> {
        let target = Duration::from_micros(target_us);
        let mut at = Instant::now();
        let mut previous = None;
        assert_eq!(sample(&mut previous, at, target, false), NATIVE);
        intervals_us
            .iter()
            .map(|&us| {
                at += Duration::from_micros(us);
                sample(&mut previous, at, target, false)
            })
            .collect()
    }

    #[test]
    fn steady_caps_and_small_jitter_stay_native() {
        for us in [33_333, 25_000, 16_667] {
            assert_eq!(series(us, &[us, us, us + 500, us + 500, us - 500]), [4; 5]);
        }
        assert_eq!(series(0, &[50_000; 3]), [4; 3]);
    }

    #[test]
    fn two_slow_frames_then_track_the_rate_until_recovery_or_pause() {
        assert_eq!(
            series(
                16_667,
                &[50_000, 16_667, 50_000, 50_000, 62_500, 100_000, 16_667]
            ),
            [4, 4, 4, 12, 15, 16, 4]
        );
        assert_eq!(
            series(
                16_667,
                &[249_999, 249_999, 250_000, 50_000, 500_000, 50_000, 50_000]
            ),
            [4, 16, 4, 4, 4, 4, 12]
        );
        assert_eq!(series(25_000, &[50_000; 2]), [4, 8]);
        assert_eq!(series(33_333, &[50_000; 2]), [4, 6]);
    }

    #[test]
    fn either_memory_pressure_disables_scaling() {
        assert!(!pressure(0, false));
        assert!(pressure(0, true));
        assert!(pressure(1, false));
        assert!(pressure(2, true));
    }

    #[test]
    fn headroom_needs_more_than_one_and_a_half_gigabytes() {
        assert!(!vram_headroom_ok(None));
        assert!(!vram_headroom_ok(Some(0)));
        assert!(!vram_headroom_ok(Some(1536 << 20)));
        assert!(vram_headroom_ok(Some((1536 << 20) + 1)));
        assert!(vram_headroom_ok(Some(4 << 30)));
    }

    fn camera(at: [f32; 3], back: [f32; 3]) -> Camera {
        let back = {
            let len = (back[0] * back[0] + back[1] * back[1] + back[2] * back[2]).sqrt();
            [back[0] / len, back[1] / len, back[2] / len]
        };
        let right = [-back[1], back[0], 0.0];
        let len = (right[0] * right[0] + right[1] * right[1]).sqrt();
        let right = if len < 1e-6 { [1.0, 0.0, 0.0] } else { [right[0] / len, right[1] / len, 0.0] };
        let up = [
            back[1] * right[2] - back[2] * right[1],
            back[2] * right[0] - back[0] * right[2],
            back[0] * right[1] - back[1] * right[0],
        ];
        Camera {
            matrix: [
                [right[0], right[1], right[2], 0.0],
                [up[0], up[1], up[2], 0.0],
                [back[0], back[1], back[2], 0.0],
                [at[0], at[1], at[2], 1.0],
            ],
            near: 0.1,
            far: 1000.0,
            fov_degrees: 60.0,
            aspect: 16.0 / 9.0,
        }
    }

    #[test]
    fn motion_classifies_fast_driving_cuts_and_stillness() {
        let c = camera([0.0; 3], [0.0, 0.0, 1.0]);
        let drive = classify(&c, &camera([0.5, 0.0, 0.0], [0.0, 0.0, 1.0]), 1.0 / 60.0);
        assert_eq!(drive.boost, 16);
        assert!(!drive.cut && !drive.stopped);
        let cruise = classify(&c, &camera([0.25, 0.0, 0.0], [0.0, 0.0, 1.0]), 1.0 / 60.0);
        assert_eq!(cruise.boost, 12);
        let far = camera([50.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert!(classify(&c, &far, 1.0 / 60.0).cut);
        let turned = camera([0.0; 3], [1.0, 0.0, 0.0]);
        assert!(classify(&c, &turned, 1.0 / 60.0).cut);
        let (same_boost, stopped) = (classify(&c, &c, 1.0 / 60.0).boost, classify(&c, &c, 1.0 / 60.0).stopped);
        assert_eq!(same_boost, NATIVE);
        assert!(stopped);
    }

    #[test]
    fn cutscene_boost_lasts_ten_frames_then_clears() {
        let mut tracker = Tracker::default();
        let mut now = Instant::now();
        let start = camera([0.0; 3], [0.0, 0.0, 1.0]);
        assert_eq!(tracker.step(Some(start), now).quarters, NATIVE);
        now += Duration::from_millis(16);
        let cut = camera([40.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let first = tracker.step(Some(cut), now);
        assert!(first.cutscene);
        assert_eq!(first.quarters, CUTSCENE_QUARTERS);
        for frame in 1..CUTSCENE_FRAMES {
            now += Duration::from_millis(16);
            let active = tracker.step(Some(cut), now);
            assert!(active.cutscene, "frame {frame} must stay in the cutscene window");
            assert_eq!(active.quarters, CUTSCENE_QUARTERS);
        }
        now += Duration::from_millis(16);
        let after = tracker.step(Some(cut), now);
        assert!(!after.cutscene);
        assert_eq!(after.quarters, NATIVE);
    }

    #[test]
    fn sustained_stillness_marks_low_velocity_once() {
        let mut tracker = Tracker::default();
        let mut now = Instant::now();
        let c = camera([0.0; 3], [0.0, 0.0, 1.0]);
        assert!(!tracker.step(Some(c), now).low_velocity);
        for _ in 1..LOW_VELOCITY_FRAMES {
            now += Duration::from_millis(16);
            assert!(!tracker.step(Some(c), now).low_velocity);
        }
        now += Duration::from_millis(16);
        assert!(tracker.step(Some(c), now).low_velocity);
        now += Duration::from_millis(16);
        let moving = tracker.step(Some(camera([1.0, 0.0, 0.0], [0.0, 0.0, 1.0])), now);
        assert!(!moving.low_velocity);
    }

    #[test]
    fn title_rewrite_equal_to_the_previous_effective_limit_is_a_new_base() {
        let scale = Scale(12);
        let admitted = |count, native| scale.count(count) < native;
        assert!(!admitted(384, 128));
        assert!(admitted(384, 384));
        assert!(admitted(1151, 384));
        assert!(!admitted(1152, 384));
        assert!(!admitted(384, 128));
    }

    #[test]
    fn pressure_and_cap_changes_break_the_slow_streak() {
        let mut previous = None;
        let mut at = Instant::now();
        let mut step = |target_ms, pressure| {
            at += Duration::from_millis(50);
            sample(
                &mut previous,
                at,
                Duration::from_millis(target_ms),
                pressure,
            )
        };
        assert_eq!(step(25, false), 4);
        assert_eq!(step(25, false), 4);
        assert_eq!(step(25, false), 8);
        assert_eq!(step(25, true), 4);
        assert_eq!(step(25, false), 4);
        assert_eq!(step(25, false), 8);
        assert_eq!(step(20, false), 4);
        assert_eq!(step(20, false), 4);
        assert_eq!(step(20, false), 10);
    }

    #[test]
    fn transformed_counts_match_scaled_limits_at_each_boundary() {
        for q in 4..=16 {
            for limit in [
                0u32,
                1,
                3,
                127,
                128,
                512,
                1536,
                16383,
                1 << 16,
                1 << 20,
                u32::MAX,
            ] {
                let expected = if limit >= 1 << 16 {
                    limit
                } else {
                    limit * q / 4
                };
                for n in [
                    0,
                    expected.saturating_sub(1),
                    expected,
                    expected.saturating_add(1),
                    u32::MAX,
                ] {
                    assert_eq!(Scale(q).count(n) >= limit, n >= expected, "{q} {limit} {n}");
                }
            }
        }
    }
}
