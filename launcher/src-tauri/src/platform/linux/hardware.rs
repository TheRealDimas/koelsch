//! Read-only fallback for native Linux. List every DRM card because its index
//! cannot tell us which one Wine selected. Kernel versions are not Mesa versions.
use crate::hardware::Hardware;
use std::{fs, path::Path};

fn read_trim(path: &Path) -> Option<String> {
    let value = fs::read_to_string(path).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn read_number<T: std::str::FromStr>(path: &Path) -> Option<T> {
    read_trim(path)?.parse().ok()
}

/// Battery, AC, thermal and memory facts from sysfs/procfs. Kept rooted so tests
/// can supply a temporary tree.
fn apply_handheld_facts(hardware: &mut Hardware, root: &Path) {
    if let Some(kb) = fs::read_to_string(root.join("proc/meminfo"))
        .ok()
        .and_then(|text| {
            let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
            line.split_whitespace().nth(1)?.parse::<usize>().ok()
        })
    {
        hardware.memory_bytes = Some(kb.saturating_mul(1024));
    }
    let power = root.join("sys/class/power_supply");
    let mut battery_seen = false;
    let mut battery_watts = None;
    if let Ok(entries) = fs::read_dir(&power) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let dir = entry.path();
            if name.starts_with("BAT") {
                if let Some(capacity) = read_number::<u8>(&dir.join("capacity")) {
                    hardware.battery_percent = Some(capacity.min(100));
                    battery_seen = true;
                }
                if let Some(status) = read_trim(&dir.join("status")) {
                    hardware.battery_charging = Some(status.eq_ignore_ascii_case("charging"));
                    battery_seen = true;
                }
                if let Some(uw) = read_number::<i64>(&dir.join("power_now")) {
                    battery_watts = Some(uw as f32 / 1_000_000.0);
                }
                if read_trim(&dir.join("power_supply_type")).as_deref() == Some("Battery") {
                    battery_seen = true;
                }
            } else if name.starts_with("AC") || name.starts_with("ADP") {
                if let Some(online) = read_number::<u8>(&dir.join("online")) {
                    hardware.power_plugged = Some(online != 0);
                }
            }
        }
    }
    if let Ok(entries) = fs::read_dir(root.join("sys/class/hwmon")) {
        let mut preferred_temps = Vec::new();
        let mut fallback_temps = Vec::new();
        let mut preferred_watts = None;
        let mut fallback_watts = None;
        for entry in entries.flatten() {
            let name = read_trim(&entry.path().join("name")).unwrap_or_default().to_ascii_lowercase();
            let apu_sensor = matches!(
                name.as_str(),
                "k10temp" | "zenpower" | "coretemp" | "cpu_thermal" | "soc_thermal" | "amdgpu"
            );
            for index in 1..=8 {
                if let Some(milli) = read_number::<i64>(&entry.path().join(format!("temp{index}_input"))) {
                    let celsius = milli as f32 / 1000.0;
                    if apu_sensor {
                        preferred_temps.push(celsius);
                    } else {
                        fallback_temps.push(celsius);
                    }
                }
            }
            if let Some(uw) = read_number::<i64>(&entry.path().join("power1_average")) {
                let watts = Some(uw as f32 / 1_000_000.0);
                if apu_sensor {
                    preferred_watts = preferred_watts.or(watts);
                } else {
                    fallback_watts = fallback_watts.or(watts);
                }
            }
        }
        let temperatures = if preferred_temps.is_empty() { fallback_temps } else { preferred_temps };
        if let Some(max) = temperatures.into_iter().reduce(f32::max) {
            hardware.thermal_c = Some(max);
        }
        hardware.apu_watts = preferred_watts.or(fallback_watts);
    }
    if hardware.apu_watts.is_none() && hardware.power_plugged != Some(true) {
        hardware.apu_watts = battery_watts;
    }
    let dmi = root.join("sys/class/dmi/id");
    let product = ["product_name", "product_version", "board_name", "sys_vendor"]
        .iter()
        .filter_map(|file| read_trim(&dmi.join(file)))
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(name) = crate::hardware::identify_handheld(&product, hardware.gpu.as_deref(), battery_seen) {
        hardware.handheld = true;
        hardware.handheld_name = Some(name);
    }
}

fn describe(hardware: &mut Hardware, root: &Path, nvidia: &str) -> usize {
    if let Ok(os) = fs::read_to_string(root.join("etc/os-release"))
        && let Some(name) = os
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
    {
        hardware.os = name.trim_matches('"').to_owned();
    }
    let Ok(entries) = fs::read_dir(root.join("sys/class/drm")) else {
        return 0;
    };
    let mut cards = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name
            .strip_prefix("card")
            .is_some_and(|s| s.parse::<u32>().is_ok())
        {
            continue;
        }
        let device = entry.path().join("device");
        let Ok(info) = fs::read_to_string(device.join("uevent")) else {
            continue;
        };
        let field = |key: &str| info.lines().find_map(|line| line.strip_prefix(key));
        let Some(pci) = field("PCI_ID=") else {
            continue;
        };
        let Some((vendor, id)) = pci.split_once(':') else {
            continue;
        };
        if ![vendor, id]
            .iter()
            .all(|v| v.len() == 4 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        let driver = field("DRIVER=").unwrap_or("unknown");
        let version = fs::read_to_string(device.join("driver/module/version")).unwrap_or_default();
        let slot = field("PCI_SLOT_NAME=").unwrap_or_default();
        let gpu = nvidia.lines().find_map(|line| {
            let mut fields = line.split(',').map(str::trim);
            let address = fields.next()?;
            if vendor != "10DE"
                || slot.is_empty()
                || !address
                    .trim_start_matches('0')
                    .eq_ignore_ascii_case(slot.trim_start_matches('0'))
            {
                return None;
            }
            Some((
                fields.next()?,
                fields
                    .next()?
                    .parse::<usize>()
                    .ok()?
                    .checked_mul(1024 * 1024)?,
            ))
        });
        let vram = gpu
            .map(|(_, v)| v)
            .or_else(|| {
                fs::read_to_string(device.join("mem_info_vram_total"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()
            })
            .filter(|v| *v > 0);
        let label = gpu.map_or_else(
            || format!("{name} PCI {pci}"),
            |(label, _)| format!("{name} {label}"),
        );
        cards.push((
            label,
            format!("{name} kernel {driver} {}", version.trim())
                .trim_end()
                .to_owned(),
            u32::from_str_radix(vendor, 16).ok(),
            vram,
        ));
    }
    let count = cards.len();
    if let [(name, _, vendor, vram)] = cards.as_slice() {
        hardware.arch = crate::hardware::architecture(Some(name));
        hardware.vendor_id = *vendor;
        hardware.vram_bytes = *vram;
    }
    if !cards.is_empty() {
        cards.sort();
        let (gpus, drivers): (Vec<_>, Vec<_>) =
            cards.into_iter().map(|(g, d, _, _)| (g, d)).unzip();
        hardware.gpu = Some(gpus.join(", "));
        hardware.driver = Some(drivers.join(", "));
    }
    count
}

#[test]
fn linux_facts_skip_connectors_and_exclude_unrelated_device_fields() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut hw = Hardware {
        arch: "unknown".into(),
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: 4,
        os: "linux".into(),
        driver: None,
        driver_version: None,
        additional_adapters: vec![],
        ..Default::default()
    };
    describe(&mut hw, root, "");
    assert!(hw.gpu.is_none());
    fs::create_dir(root.join("etc")).unwrap();
    fs::write(root.join("etc/os-release"), "PRETTY_NAME=\"Test Linux\"\n").unwrap();
    for name in ["card0", "card1", "card0-HDMI-A-1"] {
        let device = root.join("sys/class/drm").join(name).join("device");
        fs::create_dir_all(device.join("driver/module")).unwrap();
        fs::write(
            device.join("uevent"),
            "DRIVER=test\nPCI_ID=1002:1234\nSERIAL=private\n",
        )
        .unwrap();
        fs::write(device.join("driver/module/version"), "1.2.3\n").unwrap();
    }
    describe(&mut hw, root, "");
    assert_eq!(hw.os, "Test Linux");
    assert_eq!(hw.gpu.unwrap(), "card0 PCI 1002:1234, card1 PCI 1002:1234");
    assert_eq!(
        hw.driver.unwrap(),
        "card0 kernel test 1.2.3, card1 kernel test 1.2.3"
    );
}

#[test]
fn handheld_facts_read_battery_thermal_memory_and_dmi() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("proc")).unwrap();
    fs::write(root.join("proc/meminfo"), "MemTotal:       16777216 kB\nMemFree: 1 kB\n").unwrap();
    let bat = root.join("sys/class/power_supply/BAT0");
    fs::create_dir_all(&bat).unwrap();
    fs::write(bat.join("capacity"), "73\n").unwrap();
    fs::write(bat.join("status"), "Discharging\n").unwrap();
    fs::write(bat.join("power_now"), "12500000\n").unwrap();
    let ac = root.join("sys/class/power_supply/AC0");
    fs::create_dir_all(&ac).unwrap();
    fs::write(ac.join("online"), "0\n").unwrap();
    let hwmon = root.join("sys/class/hwmon/hwmon0");
    fs::create_dir_all(&hwmon).unwrap();
    fs::write(hwmon.join("name"), "k10temp\n").unwrap();
    fs::write(hwmon.join("temp1_input"), "52000\n").unwrap();
    fs::write(hwmon.join("power1_average"), "14000000\n").unwrap();
    let dmi = root.join("sys/class/dmi/id");
    fs::create_dir_all(&dmi).unwrap();
    fs::write(dmi.join("product_name"), "ROG Ally RC71L\n").unwrap();
    let mut hw = Hardware { gpu: Some("AMD Radeon 780M".into()), ..Default::default() };
    apply_handheld_facts(&mut hw, root);
    assert_eq!(hw.memory_bytes, Some(16 << 30));
    assert_eq!(hw.battery_percent, Some(73));
    assert_eq!(hw.battery_charging, Some(false));
    assert_eq!(hw.power_plugged, Some(false));
    assert_eq!(hw.thermal_c, Some(52.0));
    assert!(hw.apu_watts.is_some_and(|w| (w - 14.0).abs() < 0.01));
    assert!(hw.handheld);
    assert_eq!(hw.handheld_name.as_deref(), Some("ROG Ally"));
}

#[cfg(target_os = "linux")]
fn probe() -> (Hardware, usize) {
    let mut hardware = Hardware {
        arch: "unknown".into(),
        driver: None,
        driver_version: None,
        additional_adapters: vec![],
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os: std::env::consts::OS.to_owned(),
        ..Default::default()
    };
    let root = Path::new("/");
    let mut count = describe(&mut hardware, root, "");
    if hardware.vendor_id == Some(0x10de) {
        let mut cmd = std::process::Command::new("/usr/bin/nvidia-smi");
        cmd.args([
            "--query-gpu=pci.bus_id,name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
            while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
            }
            if let Ok(out) = child.wait_with_output()
                && out.status.success()
            {
                count = describe(&mut hardware, root, &String::from_utf8_lossy(&out.stdout));
            }
        }
    }
    if let Ok(kernel) = fs::read_to_string("/proc/sys/kernel/osrelease") {
        hardware
            .os
            .push_str(&format!(" (kernel {})", kernel.trim()));
    }
    crate::hardware::apply_cpu_facts(&mut hardware);
    apply_handheld_facts(&mut hardware, root);
    (hardware, count)
}

#[cfg(target_os = "linux")]
pub(super) fn cached() -> &'static (Hardware, usize) {
    static CACHE: std::sync::OnceLock<(Hardware, usize)> = std::sync::OnceLock::new();
    CACHE.get_or_init(probe)
}
#[cfg(target_os = "linux")]
pub fn detect() -> Hardware {
    cached().0.clone()
}

#[test]
fn vram_is_correlated_by_pci_address() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("sys/class/drm/card1/device");
    fs::create_dir_all(&d).unwrap();
    fs::write(
        d.join("uevent"),
        "PCI_ID=10DE:1234\nPCI_SLOT_NAME=0000:04:00.0\n",
    )
    .unwrap();
    let mut h = Hardware {
        arch: "unknown".into(),
        gpu: None,
        vendor_id: None,
        vram_bytes: None,
        logical_cores: 1,
        os: String::new(),
        driver: None,
        driver_version: None,
        additional_adapters: vec![],
        ..Default::default()
    };
    assert_eq!(
        describe(
            &mut h,
            t.path(),
            "00000000:01:00.0, Other, 1024\n00000000:04:00.0, Card, 4096"
        ),
        1
    );
    assert_eq!(h.vram_bytes, Some(4096 * 1024 * 1024));
    assert!(h.gpu.unwrap().contains("Card"));
}
