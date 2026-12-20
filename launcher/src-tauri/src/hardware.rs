use serde::{Deserialize, Serialize};

pub(crate) use crate::platform::detect;
pub(crate) use crate::platform::detect_with_paths;
pub(crate) use detect as for_diagnostics;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AdditionalAdapter {
    pub gpu: String,
    pub vram_bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<String>,
    pub arch: String,
    pub vendor_id: Option<u32>,
    pub vram_bytes: Option<usize>,
    pub logical_cores: usize,
    pub os: String,
    pub driver: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) additional_adapters: Vec<AdditionalAdapter>,
    /// True when the system looks like a Windows/Linux handheld or a battery-powered APU.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub handheld: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handheld_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_percent: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_charging: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_plugged: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_c: Option<f32>,
    /// Best-effort APU package power in watts when the OS exposes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apu_watts: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_memory_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_cores: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raytracing_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enhanced_barriers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebar_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sam_active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nvapi_generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ags_generation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shader_cores: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rt_cores: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_drive_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_drive_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vram_safe_limit_bytes: Option<usize>,
    /// CPU facts for the dedicated AMD Ryzen / Intel Core optimizations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_zen: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_x3d: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_dual_ccd: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_avx512: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_avx2: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_vnni: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_hybrid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_thread_director: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_p_cores: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_e_cores: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_p_mask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_e_mask: Option<String>,
}

/// Applies CPUID facts to the hardware report. Windows adds P/E topology masks
/// from `GetLogicalProcessorInformationEx` afterwards.
pub(crate) fn apply_cpu_facts(hardware: &mut Hardware) {
    let cpu = crate::cpu::cpu_info();
    if cpu.vendor == "other" && cpu.brand.is_empty() {
        return;
    }
    hardware.cpu_vendor = Some(cpu.vendor.to_owned());
    if !cpu.brand.is_empty() {
        hardware.cpu_model = Some(cpu.brand.clone());
    }
    hardware.cpu_zen = cpu.zen;
    hardware.cpu_x3d = Some(cpu.x3d);
    hardware.cpu_avx512 = Some(cpu.avx512);
    hardware.cpu_avx2 = Some(cpu.avx2);
    hardware.cpu_vnni = Some(cpu.vnni);
    hardware.cpu_hybrid = Some(cpu.hybrid);
    hardware.cpu_thread_director = Some(cpu.thread_director);
}

/// Bottleneck-aware tier classification shared by the Windows and Linux probes.
/// The safe VRAM limit protects fast 4-8 GB cards from high-end texture budgets.
pub(crate) fn classify(
    vram_bytes: Option<usize>,
    physical_cores: usize,
    memory_bytes: Option<usize>,
    handheld: bool,
    drive_type: Option<&str>,
) -> (&'static str, String, Option<usize>) {
    const GIB: usize = 1 << 30;
    let safe_cap = vram_bytes.filter(|v| *v > 0 && *v <= 8_590_000_000).map(|v| v / 4 * 3);
    let low = |reason: &str, cap: Option<usize>| ("low", reason.to_string(), cap);
    if handheld {
        return low("Handheld or battery-powered APU", safe_cap);
    }
    if let Some(cap) = safe_cap {
        return low("8 GB VRAM bottleneck: safe memory limit applied", Some(cap));
    }
    if physical_cores < 6 {
        return low("CPU has fewer than 6 physical cores", None);
    }
    if memory_bytes.is_some_and(|ram| ram < 14 * GIB) {
        return low("System RAM is below 16 GB", None);
    }
    let hdd = drive_type.is_some_and(|d| d == "hdd");
    if vram_bytes.is_some_and(|v| v >= 15_500_000_000)
        && physical_cores >= 8
        && memory_bytes.is_some_and(|ram| ram >= 30 * GIB)
        && !hdd
    {
        return (
            "high",
            "16 GB+ VRAM, 8+ physical cores, 32 GB+ RAM and solid-state storage".into(),
            None,
        );
    }
    ("mid", "Balanced GPU, CPU and memory profile".into(), None)
}

pub(crate) fn apply_tier(hardware: &mut Hardware) {
    let (tier, reason, safe_limit) = classify_hardware(hardware);
    hardware.tier = Some(tier.to_string());
    hardware.tier_reason = Some(reason);
    hardware.vram_safe_limit_bytes = safe_limit;
}

const INTEL_ARC_BATTLEMAGE: &[u32] = &[
    0xE202, 0xE209, 0xE20B, 0xE20C, 0xE20D, 0xE210, 0xE211, 0xE212, 0xE216, 0xE220, 0xE221,
    0xE222, 0xE223,
];

/// Matches the runtime's `g_isIntelArcGpu` classifier: exact Alchemist and
/// Battlemage PCI device ids, or an Arc model name. Intel UHD/Iris integrated
/// graphics are not Intel Arc.
pub(crate) fn is_intel_arc(device_id: Option<u32>, name: &str) -> bool {
    let id = device_id.unwrap_or(0);
    let lower = name.trim_end_matches('\0').to_ascii_lowercase();
    let by_id = (0x5690..=0x56C2).contains(&id) || INTEL_ARC_BATTLEMAGE.contains(&id);
    by_id
        || lower.contains("battlemage")
        || lower.contains("alchemist")
        || (lower.contains("intel") && lower.contains("arc"))
        || lower.contains("arc b")
        || lower.contains("arc a")
        || lower.contains("arc pro")
}

/// Intel Arc models are classified by exact VRAM size, named tier class and
/// Resizable BAR state instead of the generic 8 GB rule.
pub(crate) fn classify_hardware(hardware: &Hardware) -> (&'static str, String, Option<usize>) {
    let cores = hardware
        .physical_cores
        .unwrap_or(hardware.logical_cores.max(1));
    let name = hardware.gpu.as_deref().unwrap_or("");
    let intel = if hardware.vendor_id == Some(0x8086) {
        is_intel_arc(hardware.device_id, name) || (hardware.device_id.is_none() && hardware.arch == "arc")
    } else {
        hardware.vendor_id.is_none()
            && (hardware.arch == "arc"
                || is_intel_arc(hardware.device_id, name))
    };
    if !intel {
        return classify(
            hardware.vram_bytes,
            cores,
            hardware.memory_bytes,
            hardware.handheld,
            hardware.game_drive_type.as_deref(),
        );
    }
    classify_intel_arc(
        hardware.gpu.as_deref(),
        hardware.vram_bytes,
        cores,
        hardware.memory_bytes,
        hardware.handheld,
        hardware.game_drive_type.as_deref(),
        hardware.rebar_active,
    )
}

fn classify_intel_arc(
    gpu: Option<&str>,
    vram_bytes: Option<usize>,
    physical_cores: usize,
    memory_bytes: Option<usize>,
    handheld: bool,
    drive_type: Option<&str>,
    rebar: Option<bool>,
) -> (&'static str, String, Option<usize>) {
    const GIB: usize = 1 << 30;
    let safe_cap = vram_bytes.filter(|v| *v > 0 && *v <= 8_590_000_000).map(|v| v / 4 * 3);
    let low = |reason: &str, cap: Option<usize>| ("low", reason.to_string(), cap);
    if handheld {
        return low("Handheld or battery-powered APU", safe_cap);
    }
    if physical_cores < 6 {
        return low("CPU has fewer than 6 physical cores", safe_cap);
    }
    if memory_bytes.is_some_and(|ram| ram < 14 * GIB) {
        return low("System RAM is below 16 GB", safe_cap);
    }
    let name = gpu.unwrap_or_default().to_ascii_lowercase();
    let named_low = ["a310", "a380", "a580"].iter().any(|model| name.contains(model));
    let named_mid = ["a750", "a770", "b570", "b580", "a570m", "a730m", "a770m"]
        .iter()
        .any(|model| name.contains(model));
    let vram = vram_bytes.unwrap_or(0);
    if named_low || (name.contains("arc") && vram > 0 && vram < 10_000_000_000 && !named_mid) {
        return low("Intel Arc entry-level GPU: safe memory limit applied", safe_cap);
    }
    if named_mid {
        return (
            "mid",
            "Intel Arc Mid-End GPU: balanced XeSS, XeLL and Resizable BAR profile".into(),
            safe_cap,
        );
    }
    if vram >= 15_500_000_000 {
        if rebar == Some(false) {
            return (
                "mid",
                "Intel Arc Resizable BAR is off: using Mid-End profile".into(),
                None,
            );
        }
        let hdd = drive_type.is_some_and(|d| d == "hdd");
        if physical_cores >= 8
            && memory_bytes.is_some_and(|ram| ram >= 30 * GIB)
            && !hdd
        {
            return (
                "high",
                "Intel Arc 16 GB+ VRAM with Resizable BAR, 8+ physical cores, 32 GB+ RAM and solid-state storage".into(),
                None,
            );
        }
        return (
            "mid",
            "Intel Arc enthusiast GPU limited by CPU, RAM or storage".into(),
            None,
        );
    }
    if vram >= 10_000_000_000 {
        return (
            "mid",
            "Intel Arc GPU with 10 GB+ VRAM: balanced profile".into(),
            safe_cap,
        );
    }
    low("Intel Arc GPU with less than 10 GB VRAM: safe memory limit applied", safe_cap)
}

/// Identify a handheld from SMBIOS product names first, then from the
/// battery + integrated APU topology used by unnamed white-label devices.
pub(crate) fn identify_handheld(
    product: &str,
    gpu: Option<&str>,
    battery: bool,
) -> Option<String> {
    let text = product.to_ascii_lowercase().replace(['_', '-'], " ");
    let compact: String = text.split_whitespace().collect();
    for (tokens, name) in [
        (&["steamdeck", "jupiter", "galileo", "1jup"][..], "Steam Deck"),
        (&["rogally", "rogxboxally", "xboxally", "rc71l", "rc72l", "rc73l", "rc71"][..], "ROG Ally"),
        (&["legiongo", "83e1", "83l3", "83n6", "8apu1"][..], "Legion Go"),
        (&["msiclaw", "claw", "a1m", "a2vm"][..], "MSI Claw"),
        (&["ayaneo", "ayaspace"][..], "AyaNeo"),
        (&["gpd", "win4", "winmini", "winmax"][..], "GPD"),
    ] {
        if tokens.iter().any(|token| compact.contains(token)) {
            return Some(name.into());
        }
    }
    let gpu = gpu.unwrap_or_default().to_ascii_lowercase();
    let discrete = [
        "nvidia", "geforce", " rtx ", " rtx", "gtx", "radeon rx", "radeon pro", " rx ",
        "arc a", "arc b", "arc pro",
    ]
    .iter()
    .any(|token| format!(" {gpu} ").contains(token));
    let apu = [
        "z1 extreme", "z1", "radeon 890m", "radeon 880m", "radeon 780m", "radeon 760m",
        "radeon 740m", "radeon 680m", "radeon 660m", "radeon graphics", "radeon(tm) graphics",
        "arc graphics", "arc(tm) graphics", "iris xe",
    ]
    .iter()
    .any(|token| gpu.contains(token));
    (battery && apu && !discrete).then(|| "Handheld APU".into())
}

pub(crate) fn architecture(name: Option<&str>) -> String {
    adapter_family(name.unwrap_or_default()).into()
}

// Keep this classifier in sync with larp-gpu's overlay/advisor.rs.
fn adapter_family(adapter: &str) -> &'static str {
    let lower = adapter.trim_end_matches('\0').to_ascii_lowercase();
    // Workstation model numbers overlap multiple GeForce generations.
    if lower.contains("rtx") {
        for word in lower.split_ascii_whitespace() {
            match word {
                "blackwell" => return "blackwell",
                "ada" => return "ada",
                "quadro" => return "turing",
                _ => {}
            }
        }
    }
    if let Some((_, suffix)) = lower.split_once("rx") {
        let model = suffix.trim_start().as_bytes();
        if model.iter().take_while(|b| b.is_ascii_digit()).count() == 4 {
            return match model[0] {
                b'6' => "rdna2",
                b'7' => "rdna3",
                b'9' => "rdna4",
                _ => "unknown",
            };
        }
    }
    let name = lower.replace(' ', "");
    for (model, arch) in [
        ("titanrtx", "turing"),
        ("rtxa", "ampere"),
        ("rtx2050", "ampere"),
        ("rtx20", "turing"),
        ("gtx16", "turing"),
        ("rtx30", "ampere"),
        ("rtx40", "ada"),
        ("rtx50", "blackwell"),
        ("intel(r)arc", "arc"),
        ("intelarc", "arc"),
    ] {
        if name.contains(model) {
            return arch;
        }
    }
    "unknown"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_json_round_trips_with_and_without_driver_version() {
        let mut json = serde_json::json!({
            "gpu": "RTX 3070", "arch": "ampere", "vendorId": 0x10de,
            "vramBytes": 8589934592u64, "logicalCores": 8, "os": "Windows",
            "driver": "572.42",
        });
        let old: Hardware = serde_json::from_value(json.clone()).unwrap();
        assert!(old.driver_version.is_none());
        assert_eq!(serde_json::to_value(old).unwrap(), json);

        json["driverVersion"] = "32.0.15.7242 (NVIDIA 572.42)".into();
        json["additionalAdapters"] = serde_json::json!([
            {"gpu": "Intel Arc", "vramBytes": 0, "driverVersion": "32.0.101.6559"},
            {"gpu": "Other", "vramBytes": 1024},
        ]);
        let current: Hardware = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(current).unwrap(), json);
    }

    #[test]
    fn adapter_names_identify_only_known_families() {
        for (name, arch) in [
            ("GeForce RTX 2080 Ti", "turing"),
            ("card0 NVIDIA GeForce RTX 3070 Laptop GPU", "ampere"),
            ("rtx4060ti", "ada"),
            ("NVIDIA GeForce RTX 5090 D", "blackwell"),
            ("AMD Radeon RX 6700 XT", "rdna2"),
            ("Radeon RX 7900XTX", "rdna3"),
            ("RX 9070 XT", "rdna4"),
            ("Intel(R) Arc(TM) A770 Graphics", "arc"),
            ("Intel Arc B580", "arc"),
            ("Intel UHD Graphics", "unknown"),
            ("GeForce GTX 1660 SUPER", "turing"),
            ("NVIDIA TITAN RTX", "turing"),
            ("Quadro RTX 5000", "turing"),
            ("RTX 2050", "ampere"),
            ("RTX A4000", "ampere"),
            ("RTX A5000", "ampere"),
            ("RTX A6000", "ampere"),
            ("RTX 2000 Ada", "ada"),
            ("NVIDIA RTX 5000 Ada Generation", "ada"),
            (
                "NVIDIA RTX PRO 6000 Blackwell Workstation Edition",
                "blackwell",
            ),
            ("AMD Radeon RX 640", "unknown"),
            ("Radeon RX 640 4GB", "unknown"),
            ("Radeon RX 790", "unknown"),
            ("Radeon RX7900XTX", "rdna3"),
            ("AMD Radeon RX 67000", "unknown"),
            ("AMD Radeon RX 580", "unknown"),
            ("Microsoft Basic Display Adapter", "unknown"),
        ] {
            assert_eq!(architecture(Some(name)), arch, "{name}");
        }
        assert_eq!(architecture(None), "unknown");
    }

    #[test]
    fn handheld_detection_uses_smbios_names_and_battery_apu_fallback() {
        for (product, gpu, battery, expected) in [
            ("Jupiter", Some("AMD Radeon Graphics"), true, Some("Steam Deck")),
            ("ROG Ally RC71L", Some("AMD Radeon 780M"), true, Some("ROG Ally")),
            ("83E1", Some("AMD Radeon 780M"), true, Some("Legion Go")),
            ("MSI Claw A1M", Some("Intel Arc Graphics"), true, Some("MSI Claw")),
            ("AYANEO 2S", Some("AMD Radeon 780M"), true, Some("AyaNeo")),
            ("GPD WIN 4", Some("AMD Radeon 780M"), true, Some("GPD")),
            ("BAP1106", Some("AMD Radeon 780M"), true, Some("Handheld APU")),
            ("BAP1106", Some("AMD Radeon 780M"), false, None),
            ("Desktop Tower", Some("NVIDIA GeForce RTX 4070"), true, None),
            ("Laptop", Some("AMD Radeon 780M, NVIDIA GeForce RTX 4060"), true, None),
            ("Laptop", Some("Intel(R) Arc(TM) Graphics"), true, Some("Handheld APU")),
        ] {
            assert_eq!(
                identify_handheld(product, gpu, battery).as_deref(),
                expected,
                "{product}"
            );
        }
    }

    #[test]
    fn tier_classifier_uses_numeric_specs_and_protects_8gb_cards() {
        const GIB: usize = 1 << 30;
        // Fast 8 GB card: Low tier with a 75% safe VRAM limit.
        let (tier, _, cap) = classify(Some(8 * GIB), 8, Some(32 * GIB), false, Some("nvme-ssd"));
        assert_eq!(tier, "low");
        assert_eq!(cap, Some(6 * GIB));
        // Full high-end desktop.
        let (tier, _, cap) = classify(Some(16 * GIB), 8, Some(32 * GIB), false, Some("nvme-ssd"));
        assert_eq!(tier, "high");
        assert_eq!(cap, None);
        // Bottlenecks drop a fast GPU to the lower tier.
        assert_eq!(classify(Some(16 * GIB), 4, Some(64 * GIB), false, Some("nvme-ssd")).0, "low");
        assert_eq!(classify(Some(16 * GIB), 8, Some(8 * GIB), false, Some("nvme-ssd")).0, "low");
        assert_eq!(classify(Some(16 * GIB), 8, Some(32 * GIB), false, Some("hdd")).0, "mid");
        // Handheld APUs stay low even with 16 GB unified memory.
        assert_eq!(classify(Some(4 * GIB), 8, Some(16 * GIB), true, Some("nvme-ssd")).0, "low");
    }

    #[test]
    fn intel_arc_gate_excludes_integrated_graphics() {
        assert!(is_intel_arc(Some(0xE20B), "Intel(R) Arc(TM) B580 Graphics"));
        assert!(is_intel_arc(Some(0x56A0), ""));
        assert!(is_intel_arc(None, "Intel(R) Arc(TM) A770 Graphics"));
        assert!(is_intel_arc(None, "Intel Arc Pro B60"));
        assert!(!is_intel_arc(Some(0x9A49), "Intel(R) Iris(R) Xe Graphics"));
        assert!(!is_intel_arc(Some(0x4680), "Intel(R) UHD Graphics 770"));
        assert!(!is_intel_arc(Some(0x10DE), "NVIDIA GeForce RTX 5080"));
    }

    #[test]
    fn intel_arc_tiers_follow_model_vram_and_rebar() {
        const GIB: usize = 1 << 30;
        for name in ["Intel(R) Arc(TM) A380 Graphics", "Intel Arc A580"] {
            let hw = Hardware {
                gpu: Some(name.into()), vendor_id: Some(0x8086), arch: "arc".into(),
                vram_bytes: Some(6 * GIB), physical_cores: Some(8),
                memory_bytes: Some(32 * GIB), game_drive_type: Some("nvme-ssd".into()),
                rebar_active: Some(true), ..Default::default()
            };
            assert_eq!(classify_hardware(&hw).0, "low", "{name}");
        }
        for name in [
            "Intel(R) Arc(TM) A750 Graphics", "Intel(R) Arc(TM) A770 Graphics",
            "Intel(R) Arc(TM) B570 Graphics", "Intel(R) Arc(TM) B580 Graphics",
        ] {
            let hw = Hardware {
                gpu: Some(name.into()), vendor_id: Some(0x8086), arch: "arc".into(),
                vram_bytes: Some(if name.contains("B5") { 12 * GIB } else { 8 * GIB }),
                physical_cores: Some(8), memory_bytes: Some(32 * GIB),
                game_drive_type: Some("nvme-ssd".into()), rebar_active: Some(true),
                ..Default::default()
            };
            assert_eq!(classify_hardware(&hw).0, "mid", "{name}");
        }
        let enthusiast = |rebar| Hardware {
            gpu: Some("Intel(R) Arc(TM) Pro B60 Graphics".into()), vendor_id: Some(0x8086),
            arch: "arc".into(), vram_bytes: Some(16 * GIB), physical_cores: Some(8),
            memory_bytes: Some(32 * GIB), game_drive_type: Some("nvme-ssd".into()),
            rebar_active: rebar, ..Default::default()
        };
        assert_eq!(classify_hardware(&enthusiast(Some(true))).0, "high");
        assert_eq!(classify_hardware(&enthusiast(None)).0, "high");
        assert_eq!(classify_hardware(&enthusiast(Some(false))).0, "mid");
    }

    #[test]
    fn neural_rendering_receives_the_adapter_name_and_pci_vendor_even_without_a_driver_version() {
        for (name, vendor) in [
            (Some("NVIDIA GeForce RTX 2060"), Some(0x10de)),
            (Some("NVIDIA GeForce RTX 3070 Laptop GPU"), Some(0x10de)),
            (Some("NVIDIA GeForce RTX 4090 D"), Some(0x10de)),
            (Some("NVIDIA GeForce RTX 5070 Ti"), Some(0x10de)),
            (Some("NVIDIA GeForce GTX 1660"), Some(0x10de)),
            (Some("AMD Radeon RX 7900 XTX"), Some(0x1002)),
            (None, None),
        ] {
            let hardware = Hardware {
                arch: architecture(name),
                gpu: name.map(str::to_owned),
                vendor_id: vendor,
                vram_bytes: None,
                logical_cores: 8,
                os: "Windows".into(),
                driver: None,
                driver_version: None,
                additional_adapters: vec![],
                ..Default::default()
            };
            let json = serde_json::to_value(hardware).unwrap();
            assert_eq!(json["gpu"].as_str(), name);
            assert_eq!(json["arch"], architecture(name));
            assert_eq!(json["vendorId"].as_u64(), vendor.map(u64::from));
        }
    }
}
