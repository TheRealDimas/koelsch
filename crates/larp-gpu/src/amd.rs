//! Shared AMD Radeon launcher switches and guarded runtime probes.
//!
//! The launcher forwards the six AMD Radeon toggles as `LARP_AMD_*`
//! environment variables and points `LARP_AMD_AGS_PATH` or
//! `LARP_AMD_ANTILAG2_PATH` at the optional runtime folder. Koelsch never
//! links AMD binaries: [`ags`] loads `amd_ags_x64.dll` with `LoadLibraryW`,
//! resolves `agsGetVersionNumber` with `GetProcAddress` and calls it only
//! when that export exists. A missing DLL or export leaves the normal
//! rendering path intact. FidelityFX is loaded separately by
//! [`crate::ffx`] when FSR is used; Anti-Lag 2 talks to the already-loaded
//! driver in [`crate::antilag`].

use std::path::PathBuf;
use std::sync::OnceLock;

/// FidelityFX runtime DLLs accepted by the FidelityFX loader, in preference order.
pub const FIDELITYFX_DLLS: &[&str] = &[
    "amd_fidelityfx_dx12.dll",
    "ffx_fsr3_x64.dll",
    "amd_fidelityfx_loader_dx12.dll",
];

/// Environment switches set by the launcher for the six AMD Radeon settings.
pub const FEATURE_ENV_VARS: [(&str, &str); 6] = [
    ("LARP_AMD_FSR_FG", "AMD FSR Upscaling & Frame Generation"),
    ("LARP_AMD_ANTILAG2", "AMD Anti-Lag 2"),
    ("LARP_AMD_RAY_DENOISER_VRS", "AMD FidelityFX VRS Tier 2"),
    ("LARP_AMD_AGS_WAVE64", "AGS Native RDNA Wave64 Pass-Through"),
    ("LARP_AMD_AGS_DEPTH_BOUNDS_SAM", "AGS Depth Bounds & Smart Access Memory (SAM)"),
    ("LARP_AMD_RGD_DIAGNOSTICS", "Radeon GPU Detective (RGD) Crash Diagnostics"),
];

/// Parse a launcher boolean environment switch.
pub fn parse_switch(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Whether a launcher AMD switch is active for this run.
pub fn env_enabled(name: &str) -> bool {
    std::env::var(name).ok().and_then(|value| parse_switch(&value)).unwrap_or(false)
}

/// Whether the AMD FSR upscaling/frame generation switch is active.
pub fn fsr_frame_generation_enabled() -> bool {
    env_enabled(FEATURE_ENV_VARS[0].0)
}

/// Whether the AMD Anti-Lag 2 switch is active.
pub fn antilag2_enabled() -> bool {
    env_enabled(FEATURE_ENV_VARS[1].0)
}

/// Whether the FidelityFX VRS switch is active.
pub fn ray_denoiser_vrs_enabled() -> bool {
    env_enabled(FEATURE_ENV_VARS[2].0)
}

/// Whether the AGS RDNA Wave64 switch is active.
pub fn ags_wave64_enabled() -> bool {
    env_enabled(FEATURE_ENV_VARS[3].0)
}

/// Whether the AGS depth bounds/SAM switch is active.
pub fn ags_depth_bounds_sam_enabled() -> bool {
    env_enabled(FEATURE_ENV_VARS[4].0)
}

/// Whether the Radeon GPU Detective diagnostics switch is active.
pub fn rgd_crash_diagnostics_enabled() -> bool {
    env_enabled(FEATURE_ENV_VARS[5].0)
}

/// The loaded AGS runtime: its path and the version number it reports.
#[derive(Clone, Debug)]
pub struct AgsRuntime {
    pub module: PathBuf,
    pub version: Option<i32>,
}

static AGS: OnceLock<Result<AgsRuntime, String>> = OnceLock::new();

/// Load AMD GPU Services once and read its version. Missing files or
/// exports are returned as an error and never panic.
pub fn ags() -> Result<&'static AgsRuntime, String> {
    AGS.get_or_init(load_ags).as_ref().map_err(|error| error.clone())
}

/// Logs the active AMD Radeon switches once and probes only the optional
/// runtimes the active switches use. Called during host creation on AMD
/// adapters, after the device exists and before the host is published; it
/// must stay free of `crate::host::host()` calls. Every load is guarded:
/// missing DLLs or exports leave normal rendering intact.
pub fn prepare_host(
    device: &windows::Win32::Graphics::Direct3D12::ID3D12Device,
    wave: Option<u32>,
) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let active: Vec<&str> = FEATURE_ENV_VARS
            .iter()
            .filter(|(var, _)| env_enabled(var))
            .map(|(_, label)| *label)
            .collect();
        if active.is_empty() {
            return;
        }
        let ags_probe = (ags_wave64_enabled()
            || ags_depth_bounds_sam_enabled()
            || rgd_crash_diagnostics_enabled())
            .then(ags);
        let ags_status = ags_probe.as_ref().map(|probe| match probe {
            Ok(runtime) => format!(
                "loaded from {} (version {})",
                runtime.module.display(),
                runtime.version.map_or_else(|| "unknown".into(), |v| v.to_string())
            ),
            Err(error) => format!("unavailable: {error}"),
        });
        let ags_version = ags_probe.as_ref().and_then(|probe| probe.as_ref().ok()).and_then(|r| r.version);
        let depth_bounds = ags_depth_bounds_sam_enabled().then(|| {
            let mut options = windows::Win32::Graphics::Direct3D12::D3D12_FEATURE_DATA_D3D12_OPTIONS2::default();
            // SAFETY: writes `options` of the given size.
            let ok = unsafe {
                device
                    .CheckFeatureSupport(
                        windows::Win32::Graphics::Direct3D12::D3D12_FEATURE_D3D12_OPTIONS2,
                        (&raw mut options).cast(),
                        size_of_val(&options) as u32,
                    )
                    .is_ok()
            };
            ok && options.DepthBoundsTestSupported.as_bool()
        });
        tracing::info!(
            features = %active.join(", "),
            ags = ags_status.as_deref().unwrap_or("not requested"),
            ags_version = ags_version.unwrap_or_default(),
            native_wave64 = ags_wave64_enabled() && wave.is_some_and(|lanes| lanes >= 64),
            depth_bounds = depth_bounds.unwrap_or(false),
            rgd_markers = rgd_crash_diagnostics_enabled(),
            sam_mapped_heap = ags_depth_bounds_sam_enabled(),
            "AMD Radeon runtime switches"
        );
    });
}

#[cfg(windows)]
mod platform {
    use super::AgsRuntime;
    use std::path::PathBuf;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    const AGS_DLLS: &[&str] = &["amd_ags_x64.dll", "ffx_antilag2_x64.dll"];

    pub(super) fn load_ags() -> Result<AgsRuntime, String> {
        let mut folders = Vec::new();
        for var in ["LARP_AMD_AGS_PATH", "LARP_AMD_ANTILAG2_PATH"] {
            if let Ok(value) = std::env::var(var) {
                let path = PathBuf::from(value.trim());
                if !value.trim().is_empty() && !folders.contains(&path) {
                    folders.push(path);
                }
            }
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(parent) = exe.parent()
        {
            let path = parent.to_path_buf();
            if !folders.contains(&path) {
                folders.push(path);
            }
        }
        load_ags_from(&folders)
    }

    pub(super) fn load_ags_from(folders: &[PathBuf]) -> Result<AgsRuntime, String> {
        let mut failures = Vec::new();
        for folder in folders {
            for dll in AGS_DLLS {
                let path = folder.join(dll);
                if !path.is_file() {
                    continue;
                }
                let wide: Vec<u16> = path
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                // SAFETY: `wide` is a terminated UTF-16 path. The module stays
                // loaded for the process lifetime.
                let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
                if handle.is_null() {
                    failures.push(format!("could not load {}", path.display()));
                    continue;
                }
                let version_symbol = {
                    let name = c"agsGetVersionNumber";
                    // SAFETY: loaded module and a terminated export name.
                    unsafe { GetProcAddress(handle, name.as_ptr().cast()) }
                };
                let init_symbol = {
                    let name = c"agsInitialize";
                    // SAFETY: loaded module and a terminated export name.
                    unsafe { GetProcAddress(handle, name.as_ptr().cast()) }
                };
                if version_symbol.is_none() && init_symbol.is_none() {
                    failures.push(format!(
                        "{} has no AGS exports",
                        path.display()
                    ));
                    continue;
                }
                let version = version_symbol.map(|symbol| {
                    // SAFETY: AGS export `int agsGetVersionNumber(void)`.
                    let version: unsafe extern "system" fn() -> i32 =
                        unsafe { std::mem::transmute(symbol) };
                    unsafe { version() }
                });
                return Ok(AgsRuntime { module: path, version });
            }
        }
        if failures.is_empty() {
            Err(format!("no AMD runtime found ({})", AGS_DLLS.join(" / ")))
        } else {
            Err(failures.join("; "))
        }
    }
}

#[cfg(windows)]
use platform::load_ags;

#[cfg(not(windows))]
fn load_ags() -> Result<AgsRuntime, String> {
    Err("AMD dynamic bindings are only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_parse_launcher_booleans() {
        for on in ["1", "on", "true", "YES", " true "] {
            assert_eq!(parse_switch(on), Some(true), "{on}");
        }
        for off in ["0", "off", "false", "NO"] {
            assert_eq!(parse_switch(off), Some(false), "{off}");
        }
        assert_eq!(parse_switch("maybe"), None);
    }

    #[test]
    fn feature_env_names_match_the_launcher_contract() {
        assert_eq!(FEATURE_ENV_VARS[0].0, "LARP_AMD_FSR_FG");
        assert_eq!(FEATURE_ENV_VARS[1].0, "LARP_AMD_ANTILAG2");
        assert_eq!(FEATURE_ENV_VARS[2].0, "LARP_AMD_RAY_DENOISER_VRS");
        assert_eq!(FEATURE_ENV_VARS[3].0, "LARP_AMD_AGS_WAVE64");
        assert_eq!(FEATURE_ENV_VARS[4].0, "LARP_AMD_AGS_DEPTH_BOUNDS_SAM");
        assert_eq!(FEATURE_ENV_VARS[5].0, "LARP_AMD_RGD_DIAGNOSTICS");
    }

    #[cfg(windows)]
    #[test]
    fn missing_ags_runtime_is_a_guarded_error() {
        let missing = std::env::temp_dir().join(format!(
            "koelsch-missing-ags-runtime-{}",
            std::process::id()
        ));
        let error = platform::load_ags_from(std::slice::from_ref(&missing)).unwrap_err();
        assert!(error.contains("no AMD runtime found"), "{error}");
    }
}
