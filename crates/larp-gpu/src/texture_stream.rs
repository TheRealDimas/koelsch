//! Texture streaming speed, mip jump promotion, upload ring sizing and
//! camera-aware prefetch policy.
//!
//! The setting chooses how much VRAM and bandwidth the layer spends on
//! streamed textures. All three modes keep the same 88% high-watermark cache
//! policy; faster modes promote more mip levels at once, widen the
//! velocity-based prefetch lead, and favor zero-copy ReBAR/SAM uploads when
//! the device supports them.

use std::sync::atomic::{AtomicU8, Ordering};

/// Free VRAM needed before multi-mip jump promotion and prefetch boosts act.
pub const PROMOTION_HEADROOM: u64 = 1536 << 20;

/// User-selectable texture streaming speed (`texture_streaming_speed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    /// Conservative VRAM use; still promotes two mip levels when VRAM allows.
    Balanced = 0,
    /// Aggressive promotion and prefetch for NVMe/SSD systems.
    Fast = 1,
    /// Maximum promotion/prefetch plus zero-copy GPU upload heaps.
    Ultra = 2,
}

impl Mode {
    pub fn from_value(value: f64) -> Self {
        match value.round() as i64 {
            2 => Self::Ultra,
            1 => Self::Fast,
            _ => Self::Balanced,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "0" | "balanced" | "default" => Some(Self::Balanced),
            "1" | "fast" | "fast / ssd" | "fast/ssd" => Some(Self::Fast),
            "2" | "ultra" | "ultra / nvme + rebar" | "ultra/nvme + rebar" => Some(Self::Ultra),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Balanced => "balanced",
            Self::Fast => "fast / ssd",
            Self::Ultra => "ultra / nvme + rebar",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Fast => "Fast / SSD",
            Self::Ultra => "Ultra / NVMe + ReBAR",
        }
    }

    /// Mip levels promoted in one batch when free VRAM is above 1.5 GB.
    pub fn jump_levels(self) -> u32 {
        match self {
            Self::Balanced => 2,
            Self::Fast | Self::Ultra => 3,
        }
    }

    /// Extra prefetch reach as a fraction of the title's distance thresholds.
    pub fn prefetch_gain(self) -> f32 {
        match self {
            Self::Balanced => 0.20,
            Self::Fast => 0.35,
            Self::Ultra => 0.50,
        }
    }

    /// Whether device-local write-combined upload heaps are preferred.
    pub fn zero_copy(self) -> bool {
        matches!(self, Self::Fast | Self::Ultra)
    }
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Balanced as u8);

pub fn mode() -> Mode {
    match MODE.load(Ordering::Relaxed) {
        2 => Mode::Ultra,
        1 => Mode::Fast,
        _ => Mode::Balanced,
    }
}

/// Applies the streaming speed setting (`None`: Balanced).
pub fn ask(value: Option<f64>) {
    let next = value.map(Mode::from_value).unwrap_or(Mode::Balanced);
    let previous = MODE.swap(next as u8, Ordering::Relaxed);
    if previous != next as u8 {
        tracing::info!(mode = next.text(), "texture streaming: speed set");
    }
}

pub fn set(next: Mode) {
    ask(Some(next as u8 as f64));
}

/// Menu status line for the setting.
pub fn status() -> String {
    let m = mode();
            let backend = match crate::rtx_runtime::decompression_priority() {
        crate::rtx_runtime::HardwareDecompression::Ntc => "NTC",
        crate::rtx_runtime::HardwareDecompression::DirectStorage => "DirectStorage",
        crate::rtx_runtime::HardwareDecompression::CpuFallback => "CPU workers",
    };
    format!(
        "{} active: {} mip jump, {:.0}% prefetch lead, {} upload ring, {} decompression{}.",
        m.label(),
        m.jump_levels(),
        m.prefetch_gain() * 100.0,
        ring_for(crate::host::adapter_vram()).total >> 20,
        backend,
        if m.zero_copy() {
            " with zero-copy GPU upload heaps when supported"
        } else {
            ""
        }
    )
}

/// Band after multi-mip jump promotion. `headroom` is true when the DXGI
/// budget has more than 1.5 GB free and memory pressure is clear.
///
/// Stationary cameras keep the title's distance-derived band exactly, so far
/// scenery is not loaded at full resolution. While moving, the streamer jumps
/// 2-3 mip levels toward the high-resolution target in one job (one level at
/// walking speed); the title still caps the result by the texture's levels.
pub fn promote_band(base: u32, headroom: bool, m: Mode, speed_tier: u32) -> u32 {
    let base = base.min(3);
    if !headroom || speed_tier == 0 {
        return base;
    }
    // High-speed driving promotes straight to Mip 0 (band 3) so road
    // asphalt, traffic signs and building facades are crisp before they
    // reach the close-range thresholds.
    if speed_tier >= 3 {
        return 3;
    }
    let jump = if speed_tier == 1 {
        1
    } else {
        m.jump_levels().min(3)
    };
    let promoted = (base + jump).min(3);
    if speed_tier >= 2 && m.zero_copy() { 3 } else { promoted }
}

/// Distance threshold multiplier from camera speed and field of view.
/// Values above 1.0 push the band thresholds farther out (prefetch).
pub fn prefetch_lead(speed_mps: f32, fov_degrees: f32, m: Mode) -> f32 {
    if !speed_mps.is_finite() || speed_mps <= 1.0 {
        return 1.0;
    }
    let speed = ((speed_mps - 1.0) / 30.0).clamp(0.0, 1.0);
    let fov = (fov_degrees / 90.0).clamp(0.5, 1.5);
    1.0 + speed * fov * m.prefetch_gain()
}

/// Priority weight for a texture in direction `relative_dir` from the camera.
/// Textures ahead of a moving vehicle inside the field of view are boosted;
/// textures behind the camera are demoted. `forward`, `velocity` and
/// `relative_dir` need not be normalized.
pub fn priority_weight(
    relative_dir: [f32; 3],
    forward: [f32; 3],
    velocity: [f32; 3],
    fov_degrees: f32,
) -> f32 {
    let limit = |v: [f32; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (n > 1e-6).then(|| [v[0] / n, v[1] / n, v[2] / n])
    };
    let (Some(dir), Some(up), Some(vel)) = (limit(relative_dir), limit(forward), limit(velocity)) else {
        return 1.0;
    };
    let speed = (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    if !speed.is_finite() || speed < 1.0 {
        return 1.0;
    }
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let facing = dot(dir, up);
    let ahead = dot(dir, vel);
    let half_fov = ((fov_degrees.clamp(30.0, 170.0) * 0.5).to_radians()).cos();
    if facing < -0.15 {
        return 0.25;
    }
    if ahead > 0.25 && facing >= half_fov {
        1.0 + 2.0 * ahead * ((speed - 1.0) / 30.0).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Forward-frustum mip request priority multiplier. Scales with vehicle or
/// camera speed along the forward axis and never drops below 1.0.
pub fn forward_priority(forward: [f32; 3], velocity: [f32; 3], fov_degrees: f32) -> f32 {
    priority_weight(forward, forward, velocity, fov_degrees).clamp(1.0, 3.0)
}

/// Persistent upload ring sizing for dedicated texture uploads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ring {
    /// Bytes in each arena.
    pub arena_bytes: u64,
    /// Maximum arenas kept (current plus spares).
    pub arenas: u32,
    /// Total ring bytes.
    pub total: u64,
}

/// Upload ring scaled to dedicated VRAM: 256 MiB below 10 GiB, 384 MiB from
/// 10 GiB, and 512 MiB from 16 GiB. Four arenas make up the ring.
pub fn ring_for(vram: u64) -> Ring {
    let total = if vram >= 16 << 30 {
        512 << 20
    } else if vram >= 10 << 30 {
        384 << 20
    } else {
        256 << 20
    };
    Ring { arena_bytes: total / 4, arenas: 4, total }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_parse_and_map_values() {
        assert_eq!(Mode::parse("balanced"), Some(Mode::Balanced));
        assert_eq!(Mode::parse("FAST / SSD"), Some(Mode::Fast));
        assert_eq!(Mode::parse("Ultra / NVMe + ReBAR"), Some(Mode::Ultra));
        assert_eq!(Mode::parse("2"), Some(Mode::Ultra));
        assert_eq!(Mode::parse("unknown"), None);
        assert_eq!(Mode::from_value(0.0), Mode::Balanced);
        assert_eq!(Mode::from_value(1.0), Mode::Fast);
        assert_eq!(Mode::from_value(2.0), Mode::Ultra);
        assert_eq!(Mode::Fast.text(), "fast / ssd");
    }

    #[test]
    fn multi_mip_jump_needs_headroom_and_motion_and_keeps_distance_bands_at_rest() {
        // Stationary cameras keep the title's distance LOD.
        for m in [Mode::Balanced, Mode::Fast, Mode::Ultra] {
            for base in 0..=3 {
                assert_eq!(promote_band(base, true, m, 0), base);
            }
            assert_eq!(promote_band(0, false, m, 3), 0);
        }
        // Driving or faster jumps 2-3 levels, walking one.
        assert_eq!(promote_band(0, true, Mode::Balanced, 1), 1);
        assert_eq!(promote_band(0, true, Mode::Balanced, 2), 2);
        assert_eq!(promote_band(0, true, Mode::Fast, 2), 3);
        assert_eq!(promote_band(0, true, Mode::Fast, 3), 3);
        assert_eq!(promote_band(0, true, Mode::Balanced, 3), 3);
        assert_eq!(promote_band(0, true, Mode::Ultra, 3), 3);
        assert_eq!(promote_band(2, true, Mode::Ultra, 3), 3);
        assert_eq!(promote_band(3, true, Mode::Fast, 3), 3);
        // Forward motion scales mip request priority with speed.
        let still = forward_priority([0.0, 0.0, 1.0], [0.0; 3], 90.0);
        let driving = forward_priority([0.0, 0.0, 1.0], [0.0, 0.0, 20.0], 90.0);
        let reverse = forward_priority([0.0, 0.0, 1.0], [0.0, 0.0, -20.0], 90.0);
        assert_eq!(still, 1.0);
        assert!(driving > 2.0, "{driving}");
        assert_eq!(reverse, 1.0);
    }

    #[test]
    fn prefetch_lead_scales_with_speed_fov_and_mode() {
        assert_eq!(prefetch_lead(0.0, 90.0, Mode::Ultra), 1.0);
        assert_eq!(prefetch_lead(0.5, 90.0, Mode::Fast), 1.0);
        let slow = prefetch_lead(10.0, 90.0, Mode::Balanced);
        let fast = prefetch_lead(30.0, 90.0, Mode::Fast);
        let ultra = prefetch_lead(30.0, 90.0, Mode::Ultra);
        assert!(slow > 1.0 && fast > slow && ultra > fast);
    }

    #[test]
    fn ahead_inside_fov_is_boosted_and_behind_is_demoted() {
        let forward = [0.0, 0.0, 1.0];
        let velocity = [0.0, 0.0, 20.0];
        let ahead = priority_weight([0.0, 0.0, 1.0], forward, velocity, 90.0);
        let behind = priority_weight([0.0, 0.0, -1.0], forward, velocity, 90.0);
        let side = priority_weight([1.0, 0.0, 0.0], forward, velocity, 90.0);
        assert!(ahead > 1.5, "{ahead}");
        assert_eq!(behind, 0.25);
        assert_eq!(side, 1.0);
        assert_eq!(priority_weight([0.0, 0.0, 1.0], forward, [0.0; 3], 90.0), 1.0);
    }

    #[test]
    fn upload_ring_scales_between_256_and_512_mib() {
        for (vram, total) in [(0, 256 << 20), (8 << 30, 256 << 20), (10 << 30, 384 << 20), (16 << 30, 512 << 20)] {
            let ring = ring_for(vram);
            assert_eq!(ring.total, total);
            assert_eq!(ring.arena_bytes * u64::from(ring.arenas), total);
            assert_eq!(ring.arenas, 4);
        }
    }
}
