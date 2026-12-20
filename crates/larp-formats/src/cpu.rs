//! CPU architecture detection (CPUID) and runtime CPU optimization policy.
//!
//! The same CPUID detection is used by the runtime's thread placement, the
//! launcher's hardware readout and the AVX-512 dispatch decisions. Windows
//! topology (CCD/cache masks and P-core/E-core classes) is read by the
//! caller with `GetLogicalProcessorInformationEx` and combined with this
//! information.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CpuVendor {
    Amd,
    Intel,
    #[default]
    Other,
}

impl CpuVendor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Amd => "amd",
            Self::Intel => "intel",
            Self::Other => "other",
        }
    }
}

/// Processor facts from CPUID. AVX2/AVX-512 bits require operating-system
/// support as well (XGETBV through `is_x86_feature_detected!`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuInfo {
    pub vendor: CpuVendor,
    pub brand: String,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    /// AMD Ryzen (Zen-family) processor.
    pub ryzen: bool,
    /// AMD Zen generation: 2, 3, 4 or 5 (0 when unknown/older).
    pub zen: u8,
    /// AMD Ryzen with 3D V-Cache (brand name carries `X3D`).
    pub x3d: bool,
    pub avx2: bool,
    pub fma: bool,
    pub avx512f: bool,
    pub avx512dq: bool,
    pub avx512bw: bool,
    pub avx512vl: bool,
    pub avx512_vnni: bool,
    /// Intel AVX-VNNI (256-bit, e.g. Alder Lake and newer).
    pub avx_vnni: bool,
    /// CPUID hybrid flag (Intel P-core/E-core parts).
    pub hybrid: bool,
    /// Intel Thread Director is available on hybrid Intel Core processors.
    pub thread_director: bool,
}

impl CpuInfo {
    pub fn zen_name(&self) -> Option<&'static str> {
        match self.zen {
            5 => Some("Zen 5"),
            4 => Some("Zen 4"),
            3 => Some("Zen 3"),
            2 => Some("Zen 2"),
            _ => None,
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod cpuid_impl {
    use super::{CpuInfo, CpuVendor};
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    use std::sync::OnceLock;

    fn detect_raw() -> CpuInfo {
        // SAFETY: CPUID is available on every x86-64 processor.
        let leaf0 = __cpuid(0);
        let mut vendor_bytes = [0u8; 12];
        vendor_bytes[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
        vendor_bytes[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
        vendor_bytes[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());
        let vendor_string = String::from_utf8_lossy(&vendor_bytes);
        let vendor = match vendor_string.as_ref() {
            "AuthenticAMD" => CpuVendor::Amd,
            "GenuineIntel" => CpuVendor::Intel,
            _ => CpuVendor::Other,
        };

        // SAFETY: leaf 1 always exists on x86-64.
        let leaf1 = __cpuid(1);
        let base_family = (leaf1.eax >> 8) & 0xf;
        let ext_family = (leaf1.eax >> 20) & 0xff;
        let family = if base_family == 0xf { base_family + ext_family } else { base_family };
        let base_model = (leaf1.eax >> 4) & 0xf;
        let ext_model = (leaf1.eax >> 16) & 0xf;
        let model = if base_family == 0x6 || base_family == 0xf {
            base_model | (ext_model << 4)
        } else {
            base_model
        };
        let stepping = leaf1.eax & 0xf;

        // Extended brand string (leaves 0x8000_0002..4).
        // SAFETY: only queried when the extended leaf range covers the brand.
        let ext = __cpuid(0x8000_0000);
        let mut brand_bytes = [0u8; 48];
        if ext.eax >= 0x8000_0004 {
            for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
                // SAFETY: the extended leaf is present.
                let value = __cpuid(leaf);
                let at = i * 16;
                brand_bytes[at..at + 4].copy_from_slice(&value.eax.to_le_bytes());
                brand_bytes[at + 4..at + 8].copy_from_slice(&value.ebx.to_le_bytes());
                brand_bytes[at + 8..at + 12].copy_from_slice(&value.ecx.to_le_bytes());
                brand_bytes[at + 12..at + 16].copy_from_slice(&value.edx.to_le_bytes());
            }
        }
        let brand = String::from_utf8_lossy(&brand_bytes)
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_string();

        // SAFETY: leaf 7 is available on all current x86-64 CPUs; zero means
        // no structured extended features.
        let max_basic = leaf0.eax;
        let leaf7 = if max_basic >= 7 {
            Some(__cpuid_count(7, 0))
        } else {
            None
        };
        // Hardware Feedback Interface (CPUID.06H:EAX[19]) backs Thread Director.
        let hfi = max_basic >= 6 && (__cpuid(6).eax & (1 << 19)) != 0;
        let leaf7_1 = if max_basic >= 7 {
            Some(__cpuid_count(7, 1))
        } else {
            None
        };
        let leaf7 = leaf7.unwrap_or_else(|| {
            // SAFETY: CPUID is always safe to execute.
            __cpuid(1)
        });
        let avx2 = leaf7.ebx & (1 << 5) != 0
            && std::is_x86_feature_detected!("avx2")
            && std::is_x86_feature_detected!("avx");
        let fma = leaf1.ecx & (1 << 12) != 0 && avx2 && std::is_x86_feature_detected!("fma");
        let osxsave = leaf1.ecx & (1 << 27) != 0;
        let avx512f = osxsave
            && leaf7.ebx & (1 << 16) != 0
            && std::is_x86_feature_detected!("avx512f");
        let avx512dq = avx512f
            && leaf7.ebx & (1 << 17) != 0
            && std::is_x86_feature_detected!("avx512dq");
        let avx512bw = avx512f
            && leaf7.ebx & (1 << 30) != 0
            && std::is_x86_feature_detected!("avx512bw");
        let avx512vl = avx512f
            && leaf7.ebx & (1 << 31) != 0
            && std::is_x86_feature_detected!("avx512vl");
        let avx512_vnni = avx512f
            && leaf7.ecx & (1 << 11) != 0
            && std::is_x86_feature_detected!("avx512vnni");
        let avx_vnni = leaf7_1.is_some_and(|v| v.eax & (1 << 4) != 0)
            && std::is_x86_feature_detected!("avxvnni");
        let hybrid = leaf7.edx & (1 << 15) != 0;

        let upper_brand = brand.to_ascii_uppercase();
        let ryzen = vendor == CpuVendor::Amd && (upper_brand.contains("RYZEN") || family >= 0x17);
        let zen = if vendor == CpuVendor::Amd {
            if family >= 0x1a {
                5
            } else if family == 0x19 {
                if avx512f { 4 } else { 3 }
            } else if family == 0x17 {
                2
            } else {
                0
            }
        } else {
            0
        };
        let x3d = ryzen && upper_brand.contains("X3D");
        let thread_director = vendor == CpuVendor::Intel && hybrid && hfi;
        CpuInfo {
            vendor,
            brand,
            family,
            model,
            stepping,
            ryzen,
            zen,
            x3d,
            avx2,
            fma,
            avx512f,
            avx512dq,
            avx512bw,
            avx512vl,
            avx512_vnni,
            avx_vnni,
            hybrid,
            thread_director,
        }
    }

    pub(super) fn info() -> &'static CpuInfo {
        static INFO: OnceLock<CpuInfo> = OnceLock::new();
        INFO.get_or_init(detect_raw)
    }
}

#[cfg(target_arch = "x86_64")]
use cpuid_impl::info;

#[cfg(not(target_arch = "x86_64"))]
fn info() -> &'static CpuInfo {
    static INFO: OnceLock<CpuInfo> = OnceLock::new();
    INFO.get_or_init(CpuInfo::default)
}

/// Detected processor facts (cached for the process lifetime).
pub fn cpu_info() -> &'static CpuInfo {
    info()
}

fn parse_toggle(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" | "enable" | "enabled" => Some(true),
        "0" | "off" | "false" | "no" | "disable" | "disabled" => Some(false),
        _ => None,
    }
}

fn env_toggle(name: &str) -> Option<bool> {
    std::env::var(name).ok().and_then(|value| parse_toggle(&value))
}

fn resolve(toggle: Option<bool>, auto: bool) -> bool {
    toggle.unwrap_or(auto)
}

fn amd_x3d_auto(info: &CpuInfo) -> bool {
    info.vendor == CpuVendor::Amd && info.ryzen && info.zen >= 3
}

#[cfg(target_arch = "x86_64")]
fn amd_avx512_hw(info: &CpuInfo) -> bool {
    info.vendor == CpuVendor::Amd
        && info.avx512f
        && info.avx512bw
        && info.avx512vl
        && std::is_x86_feature_detected!("avx512f")
}

#[cfg(not(target_arch = "x86_64"))]
fn amd_avx512_hw(_info: &CpuInfo) -> bool {
    false
}

fn amd_avx512_auto(info: &CpuInfo) -> bool {
    amd_avx512_hw(info) && info.zen >= 4
}

fn intel_hybrid_auto(info: &CpuInfo) -> bool {
    info.vendor == CpuVendor::Intel && info.hybrid
}

/// AMD Ryzen X3D / CCD pinning policy (`LARP_AMD_X3D_PINNING`).
/// Absent setting enables it automatically on Ryzen Zen 3 and newer.
pub fn amd_x3d_pinning_active() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        let info = cpu_info();
        resolve(env_toggle("LARP_AMD_X3D_PINNING"), amd_x3d_auto(info))
            && info.vendor == CpuVendor::Amd
    })
}

/// AMD Zen 4/5 AVX-512 fast paths (`LARP_AMD_AVX512`).
/// Absent setting enables it automatically on AVX-512 capable Ryzen Zen 4/5.
pub fn amd_avx512_active() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        let info = cpu_info();
        resolve(env_toggle("LARP_AMD_AVX512"), amd_avx512_auto(info)) && amd_avx512_hw(info)
    })
}

/// Intel hybrid P-core/E-core isolation policy (`LARP_INTEL_HYBRID_ISOLATION`).
/// Absent setting enables it automatically on hybrid Intel Core processors.
pub fn intel_hybrid_isolation_active() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        let info = cpu_info();
        resolve(
            env_toggle("LARP_INTEL_HYBRID_ISOLATION"),
            intel_hybrid_auto(info),
        ) && info.vendor == CpuVendor::Intel
    })
}

/// CPU boost and low-latency 1 ms timer lock (`LARP_CPU_BOOST_TIMER_LOCK`).
/// On by default; `0`/`off` leaves timer resolution and power throttling to Windows.
pub fn boost_timer_lock_active() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| resolve(env_toggle("LARP_CPU_BOOST_TIMER_LOCK"), true))
}

/// Slow (background) fourth vertex of a rectangle: `v0 + v2 - v1` over
/// `components` little-endian `f32` values. Returns `true` when the AVX-512
/// fast path ran, `false` when the caller should use its scalar path.
pub fn rect_fourth_f32_fast(
    dst: &mut [u8],
    v0: &[u8],
    v1: &[u8],
    v2: &[u8],
    components: usize,
) -> bool {
    if !amd_avx512_active() {
        return false;
    }
    let Some(len) = components.checked_mul(4) else {
        return false;
    };
    if len == 0 || dst.len() < len || v0.len() < len || v1.len() < len || v2.len() < len {
        return false;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: all four buffers cover `len` bytes and AVX-512 support was checked.
        unsafe {
            rect_fourth_avx512(
                dst.as_mut_ptr(),
                v0.as_ptr(),
                v1.as_ptr(),
                v2.as_ptr(),
                components,
            );
        }
        true
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (dst, v0, v1, v2);
        false
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn rect_fourth_avx512(
    dst: *mut u8,
    v0: *const u8,
    v1: *const u8,
    v2: *const u8,
    components: usize,
) {
    use std::arch::x86_64::{_mm512_add_ps, _mm512_loadu_ps, _mm512_storeu_ps, _mm512_sub_ps};
    let mut i = 0usize;
    // SAFETY: caller checked every pointer covers `components * 4` bytes.
    unsafe {
        while i + 16 <= components {
            let a = _mm512_loadu_ps(v0.add(i * 4).cast::<f32>());
            let b = _mm512_loadu_ps(v1.add(i * 4).cast::<f32>());
            let c = _mm512_loadu_ps(v2.add(i * 4).cast::<f32>());
            _mm512_storeu_ps(dst.add(i * 4).cast::<f32>(), _mm512_sub_ps(_mm512_add_ps(a, c), b));
            i += 16;
        }
        while i < components {
            let read = |p: *const u8| {
                let bytes = [
                    *p.add(i * 4),
                    *p.add(i * 4 + 1),
                    *p.add(i * 4 + 2),
                    *p.add(i * 4 + 3),
                ];
                f32::from_le_bytes(bytes)
            };
            let value = read(v0) + read(v2) - read(v1);
            std::ptr::copy_nonoverlapping(value.to_le_bytes().as_ptr(), dst.add(i * 4), 4);
            i += 1;
        }
    }
}

fn mat4_mul_scalar(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            *value = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// Row-major 4x4 matrix multiply. Uses a 512-bit AVX-512 kernel when the AMD
/// Zen 4/5 acceleration policy is active; otherwise scalar arithmetic.
pub fn mat4_mul_f32(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    #[cfg(target_arch = "x86_64")]
    if amd_avx512_active() {
        let mut flat = [0.0f32; 16];
        // SAFETY: both matrices and the output are 16 contiguous floats and
        // AVX-512 support was checked by the policy.
        unsafe {
            mat4_mul_avx512(
                a.as_ptr().cast::<f32>(),
                b.as_ptr().cast::<f32>(),
                flat.as_mut_ptr(),
            );
        }
        return std::array::from_fn(|r| std::array::from_fn(|c| flat[r * 4 + c]));
    }
    mat4_mul_scalar(a, b)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f")]
unsafe fn mat4_mul_avx512(a: *const f32, b: *const f32, out: *mut f32) {
    use std::arch::x86_64::{
        _mm512_add_ps, _mm512_broadcast_f32x4, _mm512_mul_ps, _mm512_set_ps,
        _mm512_setzero_ps, _mm512_storeu_ps, _mm_loadu_ps,
    };
    // SAFETY: the caller passes 16 contiguous floats for each matrix.
    unsafe {
        let mut acc = _mm512_setzero_ps();
        for k in 0..4 {
            let b_row = _mm512_broadcast_f32x4(_mm_loadu_ps(b.add(k * 4)));
            let a0 = *a.add(k);
            let a1 = *a.add(4 + k);
            let a2 = *a.add(8 + k);
            let a3 = *a.add(12 + k);
            let av = _mm512_set_ps(
                a3, a3, a3, a3, a2, a2, a2, a2, a1, a1, a1, a1, a0, a0, a0, a0,
            );
            acc = _mm512_add_ps(acc, _mm512_mul_ps(av, b_row));
        }
        _mm512_storeu_ps(out, acc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_parsing_accepts_plain_on_off_spellings() {
        for value in ["1", "on", " TRUE ", "yes", "Enabled"] {
            assert_eq!(parse_toggle(value), Some(true), "{value}");
        }
        for value in ["0", "off", "False", " no ", "disabled"] {
            assert_eq!(parse_toggle(value), Some(false), "{value}");
        }
        for value in ["", "auto", "banana"] {
            assert_eq!(parse_toggle(value), None, "{value}");
        }
        assert!(resolve(None, true));
        assert!(!resolve(None, false));
        assert!(resolve(Some(true), false));
        assert!(!resolve(Some(false), true));
    }

    #[test]
    fn cpu_policies_follow_vendor_and_detected_features() {
        let amd = CpuInfo {
            vendor: CpuVendor::Amd,
            ryzen: true,
            zen: 4,
            avx512f: true,
            avx512bw: true,
            avx512vl: true,
            ..Default::default()
        };
        assert!(amd_x3d_auto(&amd));
        assert!(amd_avx512_hw(&amd));
        assert!(amd_avx512_auto(&amd));
        assert!(!intel_hybrid_auto(&amd));

        let zen3 = CpuInfo { zen: 3, avx512f: false, ..amd.clone() };
        assert!(amd_x3d_auto(&zen3));
        assert!(!amd_avx512_auto(&zen3));

        let intel = CpuInfo {
            vendor: CpuVendor::Intel,
            hybrid: true,
            thread_director: true,
            avx2: true,
            avx_vnni: true,
            ..Default::default()
        };
        assert!(intel_hybrid_auto(&intel));
        assert!(!amd_x3d_auto(&intel));
        assert!(!amd_avx512_auto(&intel));
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn avx512_rect_vertex_kernel_matches_scalar() {
        if !std::is_x86_feature_detected!("avx512f") {
            return;
        }
        let components = 37;
        let len = components * 4;
        let mut seed = 7u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed as f32 / u32::MAX as f32) * 4.0 - 2.0
        };
        let mut make = || {
            (0..components)
                .flat_map(|_| random().to_le_bytes())
                .collect::<Vec<u8>>()
        };
        let (v0, v1, v2) = (make(), make(), make());
        let mut got = vec![0u8; len];
        let mut want = vec![0u8; len];
        for i in 0..components {
            let at = i * 4;
            let read = |src: &[u8]| f32::from_le_bytes(src[at..at + 4].try_into().unwrap());
            let value = read(&v0) + read(&v2) - read(&v1);
            want[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        // SAFETY: buffers are valid and AVX-512 is present on this host.
        unsafe { rect_fourth_avx512(got.as_mut_ptr(), v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), components) };
        assert_eq!(got, want);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn avx512_matrix_kernel_matches_scalar() {
        if !std::is_x86_feature_detected!("avx512f") {
            return;
        }
        let mut seed = 11u32;
        let mut next = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            ((seed >> 8) as f32 / 0x00ff_ffffu32 as f32) * 2.0 - 1.0
        };
        let a: [[f32; 4]; 4] = std::array::from_fn(|_| std::array::from_fn(|_| next()));
        let b: [[f32; 4]; 4] = std::array::from_fn(|_| std::array::from_fn(|_| next()));
        let want = mat4_mul_scalar(&a, &b);
        let mut flat = [0.0f32; 16];
        // SAFETY: 16 contiguous floats per matrix and AVX-512 is present.
        unsafe {
            mat4_mul_avx512(
                a.as_ptr().cast::<f32>(),
                b.as_ptr().cast::<f32>(),
                flat.as_mut_ptr(),
            );
        }
        for r in 0..4 {
            for c in 0..4 {
                let got = flat[r * 4 + c];
                assert!((got - want[r][c]).abs() < 1e-5, "{r},{c}: {got} vs {}", want[r][c]);
            }
        }
    }
}
