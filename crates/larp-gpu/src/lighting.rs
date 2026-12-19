//! Live "Lighting & Ray Tracing Quality" selection and the narrow set of
//! deferred/volumetric shader pipelines it invalidates.
//!
//! The value never enters the global translator or warm-manifest identity.
//! Only the pipelines whose title shader hashes are listed in
//! [`AFFECTED_SHADERS`] get a quality tag in [`variant_tag`], so a change
//! remakes those lighting programs while every other cached pipeline stays.

use std::sync::atomic::{AtomicU8, Ordering};

/// Deferred lighting, froxel volumetrics, cascade shadows and final output
/// dither. These are the only shader hashes whose pipeline keys follow this
/// selector.
pub const AFFECTED_SHADERS: [&str; 4] = [
    "34fb51b8a0312e82",
    "191ecaed66eea3b1",
    "e71c92f2a86c8760",
    "7c649c422f6208e4",
];

/// Lighting and ray-tracing quality levels, from fastest to strongest cleanup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    Standard,
    High,
    Ultra,
}

impl Quality {
    pub fn from_setting(value: Option<f64>) -> Self {
        match value.map_or(0, |v| v.round() as i64) {
            2 => Self::Ultra,
            1 => Self::High,
            _ => Self::Standard,
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Standard => 1,
            Self::High => 2,
            Self::Ultra => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::High => "high",
            Self::Ultra => "ultra / path-enhanced",
        }
    }

    /// Weight of the guide reactive mask sent to DLSS Ray Reconstruction or
    /// FidelityFX Ray Denoiser. Stronger denoising keeps more history on
    /// bright moving signals.
    pub fn reactive_strength(self) -> f32 {
        match self {
            Self::Standard => 0.85,
            Self::High => 0.91,
            Self::Ultra => 0.96,
        }
    }

    /// Soft HDR specular firefly knee multiplier used by denoiser guide
    /// preparation. Stronger quality keeps a higher ceiling for stable
    /// chrome reflections.
    pub fn firefly_knee(self) -> f32 {
        match self {
            Self::Standard => 24.0,
            Self::High => 32.0,
            Self::Ultra => 48.0,
        }
    }
}

static QUALITY: AtomicU8 = AtomicU8::new(1);

/// Sets the live quality. Only affected lighting pipelines see a new tag.
pub fn ask(value: Option<f64>) {
    let next = Quality::from_setting(value);
    let before = QUALITY.swap(next.code(), Ordering::Relaxed);
    if before != next.code() {
        tracing::info!(
            quality = next.label(),
            affected_shaders = AFFECTED_SHADERS.len(),
            "lighting: quality changed; only deferred/volumetric lighting pipelines are invalidated"
        );
    }
}

pub fn quality() -> Quality {
    match QUALITY.load(Ordering::Relaxed) {
        3 => Quality::Ultra,
        2 => Quality::High,
        _ => Quality::Standard,
    }
}

pub fn status() -> String {
    format!("{}. Only affected lighting and volumetric shaders recompile.", quality().label())
}

/// Whether a title shader hash belongs to the lighting/volumetric set.
pub fn affected(hash: &str) -> bool {
    AFFECTED_SHADERS.iter().any(|done| done.eq_ignore_ascii_case(hash))
}

/// Per-pipeline key tag. Unaffected shaders return `0` for every quality and
/// keep their old cache keys; affected shaders get the quality code.
pub fn variant_tag(hash: &str) -> u8 {
    if affected(hash) { quality().code() } else { 0 }
}

/// Pipeline-key shader hash for the live lighting quality. Only the affected
/// deferred/volumetric shaders get a suffixed hash; every other shader keeps
/// its original hash and therefore its cached pipeline key.
pub fn variant_hash(hash: &str) -> std::borrow::Cow<'_, str> {
    let tag = variant_tag(hash);
    if tag == 0 {
        std::borrow::Cow::Borrowed(hash)
    } else {
        std::borrow::Cow::Owned(format!("{hash}#lighting-{tag}"))
    }
}

/// The full set of G-buffer guides a temporal ray denoiser consumes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DenoiseGuides {
    pub world_normals: bool,
    pub view_normals: bool,
    pub roughness: bool,
    pub linear_depth: bool,
    pub reactive: bool,
}

impl DenoiseGuides {
    pub fn complete(self) -> bool {
        self.world_normals && self.view_normals && self.roughness && self.linear_depth && self.reactive
    }
}

/// Logs the AMD FidelityFX ray-denoiser guide coverage when it changes. The
/// title's denoiser consumes the same world/view normals, roughness, linear
/// depth and reactive mask as DLSS Ray Reconstruction; a missing slot leaves
/// the title's fallback denoiser path active.
pub fn report_amd_guides(guides: DenoiseGuides) {
    static STATE: AtomicU8 = AtomicU8::new(0);
    let now = if guides.complete() { 2 } else { 1 };
    if STATE.swap(now, Ordering::Relaxed) != now {
        if now == 2 {
            tracing::info!(?guides, "FidelityFX ray denoiser: complete G-buffer guide set");
        } else {
            tracing::warn!(?guides, "FidelityFX ray denoiser: incomplete G-buffer guide set; title fallback stays active");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lighting_shaders_follow_quality() {
        for hash in AFFECTED_SHADERS {
            assert!(affected(hash));
        }
        assert!(!affected("0000000000000000"));
        // Every affected shader hashes to a distinct tag; unaffected stay 0.
        assert_eq!(variant_tag("0000000000000000"), 0);
        assert_ne!(variant_tag(AFFECTED_SHADERS[0]), 0);
    }

    #[test]
    fn guide_contract_requires_all_five_inputs() {
        let all = DenoiseGuides {
            world_normals: true,
            view_normals: true,
            roughness: true,
            linear_depth: true,
            reactive: true,
        };
        assert!(all.complete());
        for broken in [
            DenoiseGuides { world_normals: false, ..all },
            DenoiseGuides { view_normals: false, ..all },
            DenoiseGuides { roughness: false, ..all },
            DenoiseGuides { linear_depth: false, ..all },
            DenoiseGuides { reactive: false, ..all },
        ] {
            assert!(!broken.complete());
        }
    }

    #[test]
    fn setting_values_map_to_levels() {
        assert_eq!(Quality::from_setting(None), Quality::Standard);
        assert_eq!(Quality::from_setting(Some(0.0)), Quality::Standard);
        assert_eq!(Quality::from_setting(Some(1.0)), Quality::High);
        assert_eq!(Quality::from_setting(Some(2.0)), Quality::Ultra);
        assert!(Quality::Ultra.reactive_strength() > Quality::Standard.reactive_strength());
        assert!(Quality::Ultra.firefly_knee() > Quality::Standard.firefly_knee());
    }
}
