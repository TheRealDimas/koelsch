//! Check the runtime's CPU baseline before executing it, including System's
//! automatic profile query. Custom builds may target a different baseline.
use std::io::{self, Read};
use std::path::Path;

const V3_MARKER: &[u8] = b"VODKA-CPU:x86-64-v3;";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct CpuInfo {
    pub vendor: &'static str,
    pub brand: String,
    pub zen: Option<u8>,
    pub x3d: bool,
    pub avx2: bool,
    pub avx512: bool,
    pub vnni: bool,
    pub hybrid: bool,
    pub thread_director: bool,
}

#[cfg(target_arch = "x86_64")]
fn detect_cpu() -> CpuInfo {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    // SAFETY: CPUID is available on every x86-64 processor.
    let leaf0 = __cpuid(0);
    let mut vendor_bytes = [0u8; 12];
    vendor_bytes[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
    vendor_bytes[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
    vendor_bytes[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());
    let vendor_string = String::from_utf8_lossy(&vendor_bytes);
    let vendor = match vendor_string.as_ref() {
        "AuthenticAMD" => "amd",
        "GenuineIntel" => "intel",
        _ => "other",
    };
    // SAFETY: leaf 1 exists on every x86-64 processor.
    let leaf1 = __cpuid(1);
    let base_family = (leaf1.eax >> 8) & 0xf;
    let ext_family = (leaf1.eax >> 20) & 0xff;
    let family = if base_family == 0xf { base_family + ext_family } else { base_family };
    // SAFETY: extended brand leaves are checked against the maximum leaf.
    let ext = __cpuid(0x8000_0000);
    let mut brand_bytes = [0u8; 48];
    if ext.eax >= 0x8000_0004 {
        for (i, leaf) in (0x8000_0002u32..=0x8000_0004).enumerate() {
            // SAFETY: the leaf is in the extended range.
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
    let leaf7 = if leaf0.eax >= 7 {
        // SAFETY: leaf 7 is present.
        __cpuid_count(7, 0)
    } else {
        // SAFETY: CPUID is always safe to execute.
        __cpuid(1)
    };
    let leaf7_1 = if leaf0.eax >= 7 {
        // SAFETY: leaf 7 subleaf 1 returns zeros when unsupported.
        __cpuid_count(7, 1)
    } else {
        // SAFETY: CPUID is always safe to execute.
        __cpuid(1)
    };
    let osxsave = leaf1.ecx & (1 << 27) != 0;
    let avx2 = leaf7.ebx & (1 << 5) != 0 && std::is_x86_feature_detected!("avx2");
    let avx512 = osxsave
        && leaf7.ebx & (1 << 16) != 0
        && std::is_x86_feature_detected!("avx512f")
        && std::is_x86_feature_detected!("avx512bw")
        && std::is_x86_feature_detected!("avx512vl");
    let vnni = avx512 && leaf7.ecx & (1 << 11) != 0
        || leaf7_1.eax & (1 << 4) != 0 && std::is_x86_feature_detected!("avxvnni");
    let hybrid = leaf7.edx & (1 << 15) != 0;
    let hfi = leaf0.eax >= 6 && __cpuid(6).eax & (1 << 19) != 0;
    let upper_brand = brand.to_ascii_uppercase();
    let ryzen = vendor == "amd" && (upper_brand.contains("RYZEN") || family >= 0x17);
    let zen = if vendor == "amd" {
        if family >= 0x1a {
            Some(5)
        } else if family == 0x19 {
            Some(if avx512 { 4 } else { 3 })
        } else if family == 0x17 {
            Some(2)
        } else {
            None
        }
    } else {
        None
    };
    let x3d = ryzen && upper_brand.contains("X3D");
    CpuInfo {
        vendor,
        brand,
        zen,
        x3d,
        avx2,
        avx512,
        vnni,
        hybrid,
        thread_director: vendor == "intel" && hybrid && hfi,
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn detect_cpu() -> CpuInfo {
    CpuInfo::default()
}

pub(crate) fn cpu_info() -> &'static CpuInfo {
    static INFO: std::sync::OnceLock<CpuInfo> = std::sync::OnceLock::new();
    INFO.get_or_init(detect_cpu)
}

#[cfg(target_arch = "x86_64")]
fn unavailable() -> Vec<&'static str> {
    // Matches rustc --print cfg -C target-cpu=x86-64-v3 over the x64 baseline.
    // Rust checks usable AVX state, including operating system support.
    macro_rules! detect {
        ($($feature:tt),+) => {
            [$(($feature, std::is_x86_feature_detected!($feature))),+]
        };
    }
    detect!(
        "avx2",
        "avx",
        "bmi1",
        "bmi2",
        "f16c",
        "fma",
        "lzcnt",
        "movbe",
        "xsave",
        "sse3",
        "ssse3",
        "sse4.1",
        "sse4.2",
        "popcnt",
        "cmpxchg16b"
    )
    .into_iter()
    .filter_map(|(name, present)| (!present).then_some(name))
    .collect()
}

#[cfg(not(target_arch = "x86_64"))]
fn unavailable() -> Vec<&'static str> {
    // A translated Windows x64 process may expose different capabilities.
    Vec::new()
}

fn marked_v3(mut reader: impl Read) -> io::Result<bool> {
    // Keep the tail of every read so even a split marker can be recognized.
    let mut buf = vec![0; 64 * 1024];
    let mut carry = 0;
    loop {
        let n = reader.read(&mut buf[carry..])?;
        if n == 0 {
            return Ok(false);
        }
        let end = carry + n;
        if buf[..end]
            .windows(V3_MARKER.len())
            .any(|bytes| bytes == V3_MARKER)
        {
            return Ok(true);
        }
        carry = end.min(V3_MARKER.len() - 1);
        buf.copy_within(end - carry..end, 0);
    }
}

fn check(missing: &[&str], inspect: impl FnOnce() -> io::Result<bool>) -> Option<String> {
    // Skip disk access on supported CPUs. A missing or unreadable executable
    // should surface the existing path error, never a speculated CPU failure.
    if missing.is_empty() || !inspect().unwrap_or(false) {
        return None;
    }
    Some(format!(
        "This build needs an x86-64-v3 CPU. Unavailable features: {}.",
        missing.join(", ").to_ascii_uppercase()
    ))
}

pub fn incompatibility(exe: &Path) -> Option<String> {
    check(&unavailable(), || marked_v3(std::fs::File::open(exe)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_cpu_only_blocks_identified_v3_runners() {
        assert_eq!(
            check(&["avx2", "bmi1"], || marked_v3(V3_MARKER)).as_deref(),
            Some("This build needs an x86-64-v3 CPU. Unavailable features: AVX2, BMI1.")
        );
        assert!(check(&["bmi2"], || marked_v3(&b"VODKA-CPU:x86-64-v2;"[..])).is_none());
        assert!(check(&["avx2"], || Err(io::ErrorKind::PermissionDenied.into())).is_none());
        assert!(check(&[], || panic!("checked a supported CPU")).is_none());
    }

    #[test]
    fn recognizes_markers_crossing_a_read_boundary() {
        let mut bytes = vec![0; 64 * 1024 - 4];
        bytes.extend_from_slice(V3_MARKER);
        assert!(marked_v3(bytes.as_slice()).unwrap());
        bytes.pop();
        assert!(!marked_v3(bytes.as_slice()).unwrap());
    }
}
