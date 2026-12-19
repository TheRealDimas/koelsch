use crate::hardware::{AdditionalAdapter, Hardware, architecture};
#[cfg(test)]
#[path = "../linux/hardware.rs"]
mod linux_tests;

pub(super) struct Adapter {
    pub(super) luid: windows::Win32::Foundation::LUID,
    pub gpu: String,
    pub vendor: u32,
    pub vram: usize,
    pub umd: Option<u64>,
}

// Keep setup, launch and diagnostics in the same DXGI preference order.
pub(super) fn adapters() -> Vec<Adapter> {
    use windows::{
        Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
            IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory6,
        },
        core::Interface,
    };

    // SAFETY: DXGI owns the adapter handles and fills the descriptor and UMD version.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return Vec::new();
        };
        let preferred = factory.cast::<IDXGIFactory6>().ok();
        (0..)
            .map_while(|index| {
                match &preferred {
                    Some(f) => f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                        index,
                        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                    ),
                    None => factory.EnumAdapters1(index),
                }
                .ok()
            })
            .filter_map(|device| {
                let desc = device.GetDesc1().ok()?;
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                    || (desc.DedicatedVideoMemory == 0
                        && !matches!(desc.VendorId, 0x10de | 0x1002 | 0x8086))
                {
                    return None;
                }
                // Never borrow another card's version when this query fails.
                let umd = device
                    .CheckInterfaceSupport(&IDXGIDevice::IID)
                    .ok()
                    .filter(|v| *v > 0)
                    .map(|v| v as u64);
                Some(Adapter {
                    luid: desc.AdapterLuid,
                    gpu: String::from_utf16_lossy(&desc.Description)
                        .trim_end_matches('\0')
                        .to_owned(),
                    vendor: desc.VendorId,
                    vram: desc.DedicatedVideoMemory,
                    umd,
                })
            })
            .collect()
    }
}

pub fn detect() -> Hardware {
    use windows::{
        Wdk::System::SystemServices::RtlGetVersion,
        Win32::System::SystemInformation::OSVERSIONINFOW,
    };
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: ntdll fills the sized version structure.
    let os = if unsafe { RtlGetVersion(&mut version) }.is_ok() {
        let name = if version.dwBuildNumber >= 22000 {
            "Windows 11"
        } else {
            "Windows"
        };
        format!(
            "{name} · {}.{}.{}",
            version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
        )
    } else {
        "Windows".into()
    };
    let mut hardware = describe(adapters(), os);
    apply_handheld_facts(&mut hardware);
    hardware
}

fn bios_string(name: windows::core::PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key = windows::core::w!(r"HARDWARE\DESCRIPTION\System\BIOS");
    let mut size = 0u32;
    // SAFETY: key and name are NUL-terminated and the first call only sizes the value.
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, None, Some(&mut size))
    };
    status.ok().ok()?;
    let mut data = vec![0u16; (size as usize).div_ceil(2) + 1];
    size = u32::try_from(std::mem::size_of_val(data.as_slice())).ok()?;
    // SAFETY: size is the writable byte capacity of the UTF-16 buffer.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    data.truncate(size as usize / 2);
    Some(String::from_utf16_lossy(&data).trim_end_matches('\0').trim().to_owned())
}

fn apply_handheld_facts(hardware: &mut Hardware) {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: GetSystemPowerStatus fills the plain structure.
    let power = unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut status).ok().map(|()| status)
    };
    if let Some(status) = power {
        if status.BatteryLifePercent != u8::MAX {
            hardware.battery_percent = Some(status.BatteryLifePercent.min(100));
        }
        if status.ACLineStatus != 255 {
            hardware.power_plugged = Some(status.ACLineStatus == 1);
        }
        const NO_BATTERY: u8 = 128;
        if status.BatteryFlag != NO_BATTERY && status.BatteryFlag != 255 {
            hardware.battery_charging = Some(status.BatteryFlag & 8 != 0);
        }
    }
    // SAFETY: GlobalMemoryStatusEx fills the sized memory structure.
    unsafe {
        let mut memory = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut memory).is_ok() {
            hardware.memory_bytes = Some(memory.ullTotalPhys as usize);
        }
    }
    let product = [
        bios_string(windows::core::w!("SystemProductName")),
        bios_string(windows::core::w!("BoardProduct")),
        bios_string(windows::core::w!("SystemManufacturer")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let battery = hardware.battery_percent.is_some()
        || hardware.battery_charging.is_some();
    let gpu_names = hardware
        .gpu
        .iter()
        .chain(hardware.additional_adapters.iter().map(|adapter| &adapter.gpu))
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(name) =
        crate::hardware::identify_handheld(&product, Some(&gpu_names), battery)
    {
        hardware.handheld = true;
        hardware.handheld_name = Some(name);
    }
}

fn describe(adapters: Vec<Adapter>, os: String) -> Hardware {
    let mut cards = adapters.into_iter();
    let primary = cards.next();
    let (driver, driver_version) = primary.as_ref().map(driver_versions).unwrap_or_default();
    let additional_adapters = cards
        .map(|card| AdditionalAdapter {
            driver_version: driver_versions(&card).1,
            gpu: card.gpu,
            vram_bytes: card.vram,
        })
        .collect();
    Hardware {
        driver,
        driver_version,
        additional_adapters,
        arch: architecture(primary.as_ref().map(|card| card.gpu.as_str())),
        vendor_id: primary.as_ref().map(|card| card.vendor),
        vram_bytes: primary.as_ref().map(|card| card.vram),
        gpu: primary.map(|card| card.gpu),
        logical_cores: std::thread::available_parallelism().map_or(1, usize::from),
        os,
        ..Default::default()
    }
}

// Preserve the legacy driver label alongside the full version for triage.
fn driver_versions(card: &Adapter) -> (Option<String>, Option<String>) {
    let Some(version) = card.umd.filter(|v| *v != 0) else {
        return (None, None);
    };
    let [a, b, c, d] = [48, 32, 16, 0].map(|shift| (version >> shift) & 0xffffu64);
    let raw = format!("{a}.{b}.{c}.{d}");
    if card.vendor == 0x10de
        && let Some((major, minor)) = super::checks::nvidia_version(version)
    {
        let label = format!("{major}.{minor:02}");
        return (Some(label.clone()), Some(format!("{raw} (NVIDIA {label})")));
    }
    (Some(format!("UMD {raw}")), Some(raw))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(vendor: u32, umd: Option<u64>) -> Adapter {
        Adapter {
            luid: Default::default(),
            gpu: format!("GPU {vendor:x}"),
            vendor,
            vram: 8 << 30,
            umd,
        }
    }

    #[test]
    fn nvidia_keeps_the_umd_and_pads_the_release_number() {
        for (c, d, expected) in [
            (15, 7242, "572.42"),
            (15, 7205, "572.05"),
            (16, 7, "600.07"),
            (16, 0, "600.00"),
        ] {
            let umd = (32u64 << 48) | (c << 16) | d;
            let (label, full) = driver_versions(&card(0x10de, Some(umd)));
            assert_eq!(label.as_deref(), Some(expected));
            assert_eq!(full.unwrap(), format!("32.0.{c}.{d} (NVIDIA {expected})"));
        }
    }

    #[test]
    fn other_vendors_and_nonstandard_nvidia_versions_keep_only_the_raw_version() {
        for (vendor, c, d) in [
            (0x1002, 21001, 9024),
            (0x8086, 101, 6559),
            (0xffff, 15, 7242),
            (0x10de, 15, 10000),
            (0x10de, 0, 42),
            (0x10de, 10, 0),
        ] {
            let umd = (32u64 << 48) | (1 << 32) | (c << 16) | d;
            let (label, full) = driver_versions(&card(vendor, Some(umd)));
            assert_eq!(full.unwrap(), format!("32.1.{c}.{d}"));
            assert_eq!(label.unwrap(), format!("UMD 32.1.{c}.{d}"));
        }
    }

    #[test]
    fn unavailable_versions_stay_with_their_own_adapter() {
        let hw = describe(
            vec![
                card(0x1002, None),
                card(0x10de, Some((32u64 << 48) | (15 << 16) | 7242)),
                card(0x8086, Some(0)),
            ],
            "Windows".into(),
        );
        assert_eq!(hw.vendor_id, Some(0x1002));
        assert_eq!(hw.gpu.as_deref(), Some("GPU 1002"));
        assert!(hw.driver.is_none() && hw.driver_version.is_none());
        assert_eq!(hw.additional_adapters.len(), 2);
        assert_eq!(hw.additional_adapters[0].gpu, "GPU 10de");
        assert_eq!(
            hw.additional_adapters[0].driver_version.as_deref(),
            Some("32.0.15.7242 (NVIDIA 572.42)")
        );
        assert!(hw.additional_adapters[1].driver_version.is_none());
        let empty = describe(vec![], "Windows".into());
        assert!(empty.gpu.is_none() && empty.driver_version.is_none());
    }
}
