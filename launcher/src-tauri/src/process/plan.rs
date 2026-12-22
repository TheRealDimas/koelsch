use super::*;

// Older runtimes accept these Full and Fast spellings too. Balanced needs
// a newer runtime and must never silently run a different preparation mode.
pub(super) fn prepare_args(mode: &str) -> &'static [&'static str] {
    match mode {
        "fast" => &[],
        "balanced" => &["--prepare-mode", "balanced"],
        _ => &["--pipelines"],
    }
}

pub(super) fn handheld_worker_cap(profile: &str) -> usize {
    match profile {
        "battery-saver" => 2,
        "plugged-in" => 4,
        _ => 3,
    }
}

fn prewarm_base(mode: &str, logical: usize) -> Option<usize> {
    match mode {
        "gentle" => Some((logical / 4).max(1).min(24)),
        "quiet" => Some((logical.saturating_mul(3) / 8).max(1).min(24)),
        _ => None,
    }
}

fn prewarm_jobs(mode: &str, config: &Config) -> Option<usize> {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let base = prewarm_base(mode, logical);
    if config.launch.handheld_mode {
        let cap = handheld_worker_cap(&config.launch.handheld_profile);
        return Some(base.map_or(cap, |jobs| jobs.min(cap)));
    }
    base
}

pub(super) fn append_action_args(
    child: &mut Command,
    config: &Config,
    kind: Kind,
    translate: bool,
) {
    match kind {
        Kind::Play => {} // Already built by prepare_command.
        Kind::Shaders => {
            crate::platform::prepare(child, config, translate);
            #[cfg(windows)]
            if config.prewarm_active && !translate {
                // Unified engine: essential = compute/cull/used, complete =
                // all shaders + 100,000+ manifest PSOs, complete-core = also
                // the Core World Texture Prewarm Manifest.
                let level = match config.prewarm_level.as_str() {
                    "essential" | "complete" | "complete-core" => {
                        config.prewarm_level.as_str()
                    }
                    _ if config.launch.prepare_mode == "balanced" => "essential",
                    _ => "complete",
                };
                child.args(["--level", level]);
                if let Some(jobs) = prewarm_jobs(&config.prewarm_mode, config) {
                    child.args(["--jobs", &jobs.to_string()]);
                }
                return;
            }
            child.args(prepare_args(&config.launch.prepare_mode));
            if config.prewarm_active
                && let Some(jobs) = prewarm_jobs(&config.prewarm_mode, config)
            {
                child.args(["--jobs", &jobs.to_string()]);
            }
        }
        Kind::Profile => {
            child.arg("nvprofile");
            if config.launch.nvidia_drs_auto_tuning {
                child.arg("--drs-auto-tune");
            }
        }
    }
}

pub(super) fn unsupported_preparation(lower: &str) -> bool {
    (lower.contains("--prepare-mode") && lower.contains("unexpected argument"))
        || (lower.contains("prepare-shaders")
            && (lower.contains("unrecognized subcommand")
                || lower.contains("unknown command")
                || lower.contains("unexpected argument")
                || lower.contains("unknown subcommand")))
}

// A portable config may have been created on an RTX machine. Only
// change this launch, preserving the saved choices for that PC.
pub(super) fn configure_for_vendor(
    config: &mut Config,
    kind: Kind,
    vendor_id: Option<u32>,
) -> Result<bool> {
    let nvidia = vendor_id == Some(0x10de);
    ensure!(
        kind != Kind::Profile || nvidia,
        "NVIDIA profile requires an NVIDIA GPU."
    );
    if !nvidia {
        config.launch.use_mfg_unlocker = false;
        config.launch.dlss_int8 = "off".into();
        config.launch.dlss_preset = DEFAULT.into();
        config.launch.clear_nvidia();
    }
    if vendor_id != Some(0x1002) {
        config.launch.clear_amd();
    }
    if vendor_id != Some(0x8086) {
        config.launch.clear_intel();
    }
    Ok(nvidia)
}

pub(super) fn planned(
    ctx: &LaunchContext,
    config: &Config,
    root: &Path,
    kind: Kind,
    translate: bool,
) -> Result<Command> {
    planned_with_writes(ctx, config, root, kind, translate, true)
}

fn planned_with_writes(
    ctx: &LaunchContext,
    config: &Config,
    root: &Path,
    kind: Kind,
    translate: bool,
    write: bool,
) -> Result<Command> {
    let warp = ctx.warp();
    let create = |write| -> Result<Command> {
        let mut child = build(ctx, config, root, kind, warp.as_deref(), write)?;
        append_action_args(&mut child, config, kind, translate);
        Ok(child)
    };
    if crate::platform::WRAPPED {
        let dry = create(false)?;
        ctx.preflight(&dry, false)?;
        if kind == Kind::Shaders {
            return Ok(dry);
        }
    }
    create(write)
}

#[cfg(windows)]
pub(super) fn playtest_command(mut config: Config, kind: Kind, vendor: u32) -> Result<Command> {
    // Match Config::load's Windows launch migrations without saving the preview.
    // Validation below rejects unsupported languages instead of guessing a fallback.
    let exe = std::env::current_exe()?;
    crate::platform::migrate_core(&mut config.paths, exe.parent());
    let workers = &mut config.launch.subrender_workers;
    if *workers != 0 {
        *workers = (*workers).clamp(5, 8);
    }
    config.launch.rt = "hardware".into();
    config.validate()?;
    if kind == Kind::Shaders {
        config.launch.prepare_mode = "full".into();
    }
    let ctx = LaunchContext::new(&mut config, kind)?;
    let root = runtime_dir(&config.paths.larp_exe)?;
    configure_for_vendor(&mut config, kind, Some(vendor))?;
    planned_with_writes(&ctx, &config, &root, kind, false, false)
}

// Read the saved configuration without settings writes or UI startup.
// Command::get_envs includes explicit removals and never enumerates inherited values.
#[cfg(windows)]
pub(crate) fn export_playtest_plan() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    ensure!(args.len() == 1, "Expected a launcher settings directory");
    let config = Config::read_saved(Path::new(&args[0]))?.context("No saved settings")?;
    let hardware = crate::hardware::for_config(&config);
    let vendor = hardware.vendor_id.context("Unknown graphics adapter")?;
    ensure!(matches!(vendor, 0x10de | 0x1002 | 0x8086), "Unsupported vendor");
    let command = |kind| -> Result<_> {
        let cmd = playtest_command(config.clone(), kind, vendor)?;
        let utf8 = |s: &std::ffi::OsStr| s.to_str().map(str::to_owned).context("Non-UTF8 plan");
        let mut env = std::collections::BTreeMap::new();
        for (key, value) in cmd.get_envs() {
            env.insert(utf8(key)?, value.map(utf8).transpose()?);
        }
        Ok(serde_json::json!({
            "program": utf8(cmd.get_program())?,
            "cwd": cmd.get_current_dir().context("No working directory")?,
            "args": cmd.get_args().map(utf8).collect::<Result<Vec<_>>>()?,
            "env": env
        }))
    };
    let plan = serde_json::json!({
        "adapter": hardware.gpu.context("Missing adapter name")?,
        "prepare": command(Kind::Shaders)?,
        "localWarm": command(Kind::Play)?
    });
        serde_json::to_writer(std::io::stdout().lock(), &plan)?;
    Ok(())
}

#[cfg(test)]
mod handheld_tests {
    use super::*;

    #[test]
    fn handheld_profiles_cap_prewarm_and_pipeline_workers() {
        assert_eq!(handheld_worker_cap("battery-saver"), 2);
        assert_eq!(handheld_worker_cap("balanced"), 3);
        assert_eq!(handheld_worker_cap("plugged-in"), 4);
        for (profile, cap) in [("battery-saver", 2), ("balanced", 3), ("plugged-in", 4)] {
            let mut config = Config::default();
            config.launch.handheld_mode = true;
            config.launch.handheld_profile = profile.into();
            for mode in ["gentle", "quiet"] {
                let jobs = prewarm_jobs(mode, &config).unwrap();
                assert!(jobs >= 1 && jobs <= cap, "{profile} {mode}: {jobs}");
            }
            assert_eq!(prewarm_jobs("fast", &config), Some(cap), "{profile} fast");
        }
        assert_eq!(prewarm_jobs("fast", &Config::default()), None);
    }

    #[test]
    fn desktop_prewarm_modes_are_ordered_below_fast() {
        for logical in [6, 8, 12, 16, 32] {
            let gentle = prewarm_base("gentle", logical).unwrap();
            let quiet = prewarm_base("quiet", logical).unwrap();
            assert!(gentle < quiet, "{logical}: {gentle} < {quiet}");
            // Fast leaves no --jobs override, so its core ceiling is
            // `logical - 2` (clamped to 24); keep Quiet below that.
            assert!(quiet < logical - 2, "{logical}: {quiet} < {}", logical - 2);
        }
        assert_eq!(prewarm_base("fast", 16), None);
        assert_eq!(prewarm_base("gentle", 16), Some(4));
        assert_eq!(prewarm_base("quiet", 16), Some(6));
    }
}
