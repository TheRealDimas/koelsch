//! NVIDIA RTX switches chosen in F10 or in `settings.ini`.
//!
//! The options are read once at startup by `larp-hle::settings::load`,
//! where each supported option asks [`ask`] for the value of this run.
//! An explicit F10/file choice overrides the launcher's raw `LARP_*`
//! environment variable; the variable is the default when the setting is
//! left at default. A switch left at default is `None` and leaves the
//! adapter's normal path alone.

use std::sync::atomic::{AtomicI8, Ordering};

const UNSET: i8 = -1;
const OFF: i8 = 0;
const ON: i8 = 1;

/// A supported NVIDIA switch the layer applies to its own work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    /// `nvidia_rebar_heap_tuning`: CPU-mapped GPU upload heaps for the fed
    /// heap and buffer objects.
    RebarHeapTuning,
    /// `nvidia_drs_auto_tuning`: unlimited shader cache and low latency in
    /// the program's NVIDIA driver profile.
    DrsAutoTuning,
    /// `nvidia_async_priority`: high priority on the graphics queue.
    AsyncPriority,
    /// `nvidia_virtual_memory_aliasing`: shared alias-pool host copies and
    /// tiled alias layout.
    VirtualMemoryAliasing,
    /// `nvidia_aftermath_diagnostics`: Aftermath crash dumps in the
    /// `crashes` folder beside the program.
    AftermathDiagnostics,
    /// `nvidia_work_graphs`: probe D3D12 Work Graphs support and bypass the
    /// optional CPU indirect guard on NVIDIA hosts.
    WorkGraphs,
    /// `nvidia_ser`: NVAPI shader-extension slot and SER opcode support for
    /// ray-tracing pipeline creation.
    Ser,
    /// `nvidia_mega_geometry`: acceleration-structure update hook.
    MegaGeometry,
    /// `nvidia_omm_dmm`: opacity-micromap and displaced-micro-mesh hook.
    OmmDmm,
    /// `nvidia_ntc`: probe the NTC runtime at texture upload and SRV creation.
    Ntc,
    /// `nvidia_rtx_io`: probe DirectStorage and enable GPU decompression at
    /// startup.
    RtxIo,
    /// `nvidia_direct_queue_pso`: direct/padded queue behavior on NVIDIA
    /// cards; cached PSO blobs stay enabled so prewarmed pipelines load at
    /// once.
    DirectQueuePso,
    /// `nvidia_fast_clear_depth_bounds`: NVAPI depth-bounds values alongside
    /// D3D12 fast clears.
    FastClearDepthBounds,
    /// `nvidia_vrs_tier2`: Tier 2 shading-rate image binding.
    VrsTier2,
}

impl Switch {
    /// Every supported switch, in menu order.
    pub const ALL: [Switch; 14] = [
        Self::RebarHeapTuning,
        Self::DrsAutoTuning,
        Self::AsyncPriority,
        Self::VirtualMemoryAliasing,
        Self::AftermathDiagnostics,
        Self::WorkGraphs,
        Self::Ser,
        Self::MegaGeometry,
        Self::OmmDmm,
        Self::Ntc,
        Self::DirectQueuePso,
        Self::FastClearDepthBounds,
        Self::VrsTier2,
        Self::RtxIo,
    ];

    const fn slot(self) -> usize {
        match self {
            Self::RebarHeapTuning => 0,
            Self::DrsAutoTuning => 1,
            Self::AsyncPriority => 2,
            Self::VirtualMemoryAliasing => 3,
            Self::AftermathDiagnostics => 4,
            Self::WorkGraphs => 5,
            Self::Ser => 6,
            Self::MegaGeometry => 7,
            Self::OmmDmm => 8,
            Self::Ntc => 9,
            Self::DirectQueuePso => 10,
            Self::FastClearDepthBounds => 11,
            Self::VrsTier2 => 12,
            Self::RtxIo => 13,
        }
    }
}

static VALUES: [AtomicI8; 14] = [const { AtomicI8::new(UNSET) }; 14];

/// Parses a switch value from an environment variable or `settings.ini`.
/// `auto` accepts `auto` as on. Unrecognized text is `None` (ignored).
pub fn parse(text: &str, auto: bool) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "auto" if auto => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// A recognized raw environment value for `var`, if set.
pub(crate) fn env_value(var: &str, auto: bool) -> Option<bool> {
    std::env::var(var).ok().and_then(|value| parse(&value, auto))
}

/// Gives one switch the value this run uses. `None` returns it to default.
pub fn ask(switch: Switch, on: Option<bool>) {
    let value = match on {
        None => UNSET,
        Some(false) => OFF,
        Some(true) => ON,
    };
    VALUES[switch.slot()].store(value, Ordering::Relaxed);
}

/// The switch's chosen value, or `None` when it is at default. This is the
/// F10/file choice alone; pre-init callers must already know the adapter is
/// an NVIDIA card (the post-init path uses [`active`]).
pub fn configured(switch: Switch) -> Option<bool> {
    match VALUES[switch.slot()].load(Ordering::Relaxed) {
        OFF => Some(false),
        ON => Some(true),
        _ => None,
    }
}

/// Whether the selected host adapter is an NVIDIA card. Offline and
/// pre-device calls see the unselected fallback and get `false`.
pub fn on_nvidia() -> bool {
    crate::vendor::on_nvidia()
}

/// F10/file choice, only on an NVIDIA host. `None` leaves the normal path.
pub fn active(switch: Switch) -> Option<bool> {
    configured(switch).filter(|_| on_nvidia())
}

/// The F10/file choice wins over the environment; the environment is the default.
/// `None` means neither one asks for the switch.
pub(crate) fn choice(configured: Option<bool>, env: Option<bool>) -> Option<bool> {
    configured.or(env)
}

/// F10/file choice on an NVIDIA host first, then the raw environment variable.
pub(crate) fn env_or_active(var: &str, auto: bool, switch: Switch) -> bool {
    choice(active(switch), env_value(var, auto)).unwrap_or(false)
}

/// The launcher's `LARP_ASYNC_PRIORITY` value, if set and valid.
pub fn async_priority_launcher_default() -> Option<bool> {
    env_value("LARP_ASYNC_PRIORITY", false)
}

/// Async queue priority: the F10/file choice first, else the launcher's raw
/// `LARP_ASYNC_PRIORITY`. Default lets the launcher decide; On or Off overrides it.
pub fn async_priority_requested() -> bool {
    configured(Switch::AsyncPriority)
        .or_else(async_priority_launcher_default)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_switch_choice_overrides_the_environment_default() {
        assert_eq!(choice(Some(false), Some(true)), Some(false), "an explicit Off beats the launcher");
        assert_eq!(choice(Some(true), Some(false)), Some(true), "an explicit On beats the launcher");
        assert_eq!(choice(None, Some(true)), Some(true), "the environment is the default");
        assert_eq!(choice(None, Some(false)), Some(false));
        assert_eq!(choice(None, None), None);
    }

    #[test]
    fn switch_text_parses_known_values_only() {
        for on in ["1", " on ", "TRUE", "yes"] {
            assert_eq!(parse(on, false), Some(true), "{on}");
        }
        for off in ["0", " off ", "FALSE", "no"] {
            assert_eq!(parse(off, true), Some(false), "{off}");
        }
        assert_eq!(parse("auto", false), None);
        assert_eq!(parse("auto", true), Some(true));
        for invalid in ["", " ", "banana", "2"] {
            assert_eq!(parse(invalid, true), None, "{invalid:?}");
        }
    }

    /// The switches are process-wide; a child process keeps the test apart
    /// from the vendor policy tests that read them.
    #[test]
    fn switches_round_trip_and_reset() {
        const CHILD: &str = "LARP_TEST_NVIDIA_SWITCH";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed;"),
                "{stdout}{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        for switch in Switch::ALL {
            assert_eq!(configured(switch), None, "{switch:?}");
            ask(switch, Some(true));
            assert_eq!(configured(switch), Some(true), "{switch:?}");
            ask(switch, Some(false));
            assert_eq!(configured(switch), Some(false), "{switch:?}");
            ask(switch, None);
            assert_eq!(configured(switch), None, "{switch:?}");
        }
    }
}
