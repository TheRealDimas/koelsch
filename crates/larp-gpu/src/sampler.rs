//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            // Tequila 94e3ef8: leave LARP_MIP_BIAS to the shared host policy.
            MipLODBias: self.bias,
            // World and road samplers use clean 16x anisotropic filtering;
            // comparison and reduction samplers keep their own modes.
            MaxAnisotropy: if aniso && reduction == 0 {
                16
            } else if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// `LARP_SECONDARY_MIP_BIAS`: include the console's secondary sampler LOD bias
/// (word 12) when building host samplers. Defaults on; `0` / `off` disables it
/// for matched visual comparisons.
fn secondary_bias_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf_flags::env_bool(&ON, "LARP_SECONDARY_MIP_BIAS", "secondary sampler mip bias")
}

/// What becomes of the bias the title sets for its upscaler: the second LOD
/// bias word of its samplers (word 12), chosen with `texture_sharpness` or
/// `LARP_SECONDARY_MIP_BIAS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum UpscalerBias {
    /// Word 12 as the title gives it.
    Sharp = 0,
    /// One level softer and never above 0, which is `log2(render / output)`.
    Soft = 1,
    /// Word 12 ignored.
    Off = 2,
}

const DEFAULT_UPSCALER_BIAS: UpscalerBias = UpscalerBias::Sharp;
const ASKED_UNSET: u8 = u8::MAX;
static ASKED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(ASKED_UNSET);

/// Chooses how much of the title's upscaler bias its textures get: 0 all of
/// it, 1 one level less, 2 none.
pub fn ask_texture_sharpness(mode: u32) {
    ASKED.store(UpscalerBias::from_number(mode) as u8, std::sync::atomic::Ordering::Relaxed);
}

/// The number [`ask_texture_sharpness`] takes for a word of
/// `LARP_SECONDARY_MIP_BIAS`. `None`: it names no mode.
pub fn parse_texture_sharpness(word: &str) -> Option<u32> {
    UpscalerBias::parse(word).map(|mode| mode as u32)
}

impl UpscalerBias {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sharp" | "1" | "on" | "true" | "yes" => Some(Self::Sharp),
            "soft" => Some(Self::Soft),
            "off" | "0" | "false" | "no" => Some(Self::Off),
            _ => None,
        }
    }

    fn from_number(mode: u32) -> Self {
        match mode {
            0 => Self::Sharp,
            1 => Self::Soft,
            2 => Self::Off,
            _ => DEFAULT_UPSCALER_BIAS,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Sharp => "sharp",
            Self::Soft => "soft",
            Self::Off => "off",
        }
    }

    /// What this mode makes of word 12, within the console field's signed 1.4
    /// range. Only a negative value is the upscaler's.
    fn of(self, secondary: f32) -> f32 {
        let given = if secondary.is_finite() { secondary } else { 0.0 };
        let taken = match self {
            Self::Off => return 0.0,
            Self::Soft if given < 0.0 => (given + 1.0).min(0.0),
            Self::Sharp | Self::Soft => given,
        };
        taken.clamp(-2.0, 31.0 / 16.0)
    }
}

/// The mode for this run, logged once, when the first sampler is made.
fn upscaler_bias() -> UpscalerBias {
    static MODE: std::sync::OnceLock<UpscalerBias> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let asked = ASKED.load(std::sync::atomic::Ordering::Relaxed);
        let mode = if asked == ASKED_UNSET {
            if secondary_bias_enabled() { DEFAULT_UPSCALER_BIAS } else { UpscalerBias::Off }
        } else {
            UpscalerBias::from_number(asked.into())
        };
        tracing::info!(mode = mode.name(), "sampler: the title's upscaler LOD bias (texture_sharpness, LARP_SECONDARY_MIP_BIAS)");
        mode
    })
}

/// Whether the title's `manual_mip_bias` was other than 0 at the start.
static MANUAL_BIAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Says what the title's `manual_mip_bias` is at the start of the run (`None`:
/// its default, 0).
pub fn ask_manual_mip_bias(bias: Option<f64>) {
    MANUAL_BIAS.store(bias.is_some_and(|b| b != 0.0), std::sync::atomic::Ordering::Relaxed);
}

/// Whether the title's material samplers carry its upscaler bias whole: Sharp,
/// with no level bias of the player's own (`manual_mip_bias`, `LARP_MIP_BIAS`).
/// A bundled replacement that takes that bias back for some of its reads is
/// right only then (`crate::shader_replace`).
pub fn upscaler_bias_is_whole() -> bool {
    whole(upscaler_bias(), MANUAL_BIAS.load(std::sync::atomic::Ordering::Relaxed), crate::mip_bias::by_hand())
}

fn whole(mode: UpscalerBias, manual: bool, offset: bool) -> bool {
    mode == UpscalerBias::Sharp && !manual && !offset
}

/// Secondary bias is signed 1.4. Combine the title fields before the
/// shared host policy runs, preserving a lone primary (including -0).
fn level_bias(primary: f32, secondary: f32, mode: UpscalerBias) -> f32 {
    let primary = if primary.is_finite() { primary } else { 0.0 };
    let secondary = mode.of(secondary);
    let sum = if secondary == 0.0 { primary } else { primary + secondary };
    sum.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: level_bias(f(11), f(12), upscaler_bias()),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combine_bias_words_before_host_policy() {
        let mut words = [0; 27];
        for (primary, secondary, expected) in [
            (0.0f32, -1.5f32, -1.5f32),
            (-0.25, -2.0, -2.25),
            (-0.0, -0.0, -0.0),
            (1.0, 31.0 / 16.0, 2.9375),
            (1.0, 3.0, 2.9375),
            (f32::NAN, -4.0, -2.0),
            (0.5, f32::INFINITY, 0.5),
            (f32::NEG_INFINITY, f32::NAN, 0.0),
            (15.0, 1.0, D3D12_MIP_LOD_BIAS_MAX),
            (-15.0, -2.0, D3D12_MIP_LOD_BIAS_MIN),
            (f32::MAX, 0.0, D3D12_MIP_LOD_BIAS_MAX),
        ] {
            words[11] = primary.to_bits();
            words[12] = secondary.to_bits();
            assert_eq!(console(&words).MipLODBias.to_bits(), expected.to_bits());
        }
    }

    #[test]
    fn disabled_secondary_bias_ignores_word_12_and_preserves_primary() {
        assert_eq!(level_bias(0.0, -1.5, UpscalerBias::Off).to_bits(), 0.0f32.to_bits());
        assert_eq!(level_bias(-0.0, -1.5, UpscalerBias::Off).to_bits(), (-0.0f32).to_bits());
        assert_eq!(level_bias(-0.25, -2.0, UpscalerBias::Off).to_bits(), (-0.25f32).to_bits());
        assert_eq!(level_bias(f32::NAN, -2.0, UpscalerBias::Off).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn upscaler_bias_is_whole_only_in_sharp_without_a_bias_by_hand() {
        for mode in [UpscalerBias::Sharp, UpscalerBias::Soft, UpscalerBias::Off] {
            for (manual, offset) in [(false, false), (true, false), (false, true), (true, true)] {
                assert_eq!(whole(mode, manual, offset), mode == UpscalerBias::Sharp && !manual && !offset);
            }
        }
    }

    #[test]
    fn soft_takes_one_level_from_a_negative_secondary_bias_only() {
        assert_eq!(UpscalerBias::Soft.of(-1.5), -0.5);
        assert_eq!(UpscalerBias::Soft.of(0.5), 0.5);
        assert_eq!(UpscalerBias::Sharp.of(-2.585), -2.0);
        assert_eq!(UpscalerBias::Off.of(-1.5), 0.0);
    }

    #[test]
    fn anisotropic_world_samplers_use_sixteen_taps() {
        let mut words = [0; 27];
        words[1] = 3;
        words[2] = 3;
        words[3] = 2;
        words[10] = 16.0f32.to_bits();
        words[13] = 4;
        assert_eq!(console(&words).Filter.0 & 0xFF, 0x55);
        assert_eq!(console(&words).MaxAnisotropy, 16);
        // Comparison samplers keep their own anisotropy.
        words[16] = 2;
        assert_eq!(console(&words).MaxAnisotropy, 4);
        // Reduction filters keep theirs too.
        words[16] = 0;
        words[5] = 1;
        assert_eq!(console(&words).MaxAnisotropy, 4);
    }

    #[test]
    fn console_passes_title_bias_to_the_shared_policy_unchanged() {
        let mut words = [0; 27];
        words[10] = 8.0f32.to_bits();
        for filters in [[1, 1, 2], [3, 3, 2], [0, 0, 1], [1, 1, 0]] {
            words[1..=3].copy_from_slice(&filters);
            for bias in [-1.5f32, -0.0, 0.5] {
                words[11] = bias.to_bits();
                assert_eq!(console(&words).MipLODBias.to_bits(), words[11]);
            }
        }
    }
}
