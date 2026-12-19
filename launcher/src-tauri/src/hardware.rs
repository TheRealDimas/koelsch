use serde::{Deserialize, Serialize};

pub(crate) use crate::platform::detect;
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
