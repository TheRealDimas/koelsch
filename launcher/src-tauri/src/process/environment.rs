use super::*;

pub(super) const RAW_MOUSE_THREAD: &str = "LARP_MOUSE_RAW_THREAD";

// A manual uninstall can leave the backup and INI beside the restored
// loader. Only read contents when the two nonempty files are the same size.
pub(super) fn different_loaders(game_dir: &Path) -> std::io::Result<bool> {
    let original = game_dir.join("amd_fidelityfx_loader_xbox_original.dll");
    let active = game_dir.join("amd_fidelityfx_loader_xbox.dll");
    let (a, b) = (original.metadata()?, active.metadata()?);
    if !a.is_file() || !b.is_file() || a.len() == 0 || b.len() == 0 {
        return Ok(false);
    }
    if a.len() != b.len() {
        return Ok(true);
    }
    let (mut original, mut active) = (File::open(original)?, File::open(active)?);
    let (mut left, mut right) = ([0; 8192], [0; 8192]);
    let mut remaining = a.len();
    while remaining > 0 {
        let n = remaining.min(left.len() as u64) as usize;
        original.read_exact(&mut left[..n])?;
        active.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(true);
        }
        remaining -= n as u64;
    }
    Ok(false)
}

/// TrueKeys needs WM_INPUT on the game window (#250). Its INI can survive an
/// uninstall, and the original loader may have been renamed before the replacement
/// was installed. Require all three files before changing the Play child.
pub(super) fn apply_truekeys_compat(
    child: &mut Command,
    kind: Kind,
    game_dir: &Path,
    user_value: Option<&std::ffi::OsStr>,
) -> bool {
    if kind != Kind::Play || user_value.is_some() || game_dir.as_os_str().is_empty() {
        return false;
    }
    if !game_dir.join("truekeys.ini").is_file() || !different_loaders(game_dir).unwrap_or(false) {
        return false;
    }
    child.env(RAW_MOUSE_THREAD, "0");
    true
}

pub(super) fn overlay_theme_env(theme: &config::Theme) -> String {
    let mut parts = Vec::with_capacity(1 + theme.colors.len());
    parts.push(theme.preset.clone());
    for (key, value) in &theme.colors {
        parts.push(format!("{key}={value}"));
    }
    parts.join(";")
}

/// The `LARP_*` variables `prepare_command` sets (or leaves unset on purpose) from the
/// launcher's settings. The settings page's own launch keys (`SETTINGS` entries with an `env`,
/// such as `LARP_RESOLUTION`) are managed too, through [`is_managed_larp_env`].
#[cfg(windows)]
pub(super) const MANAGED_LARP_ENV_KEYS: &[&str] = &[
    "LARP_LOG",
    "LARP_GAME_DIR",
    "LARP_CACHE_DIR",
    "LARP_SHADER_REPLACE",
    "LARP_DATA_DIR",
    "LARP_DLSS_PATH",
    "LARP_FSR_PATH",
    "LARP_AMD_FIDELITYFX_PATH",
    "LARP_AMD_ANTILAG2_PATH",
    "LARP_AMD_AGS_PATH",
    "LARP_AMD_FSR_FG",
    "LARP_AMD_ANTILAG2",
    "LARP_AMD_RAY_DENOISER_VRS",
    "LARP_AMD_AGS_WAVE64",
    "LARP_AMD_AGS_DEPTH_BOUNDS_SAM",
    "LARP_AMD_RGD_DIAGNOSTICS",
    "LARP_INTEL_XESS",
    "LARP_INTEL_XESS_MFG",
    "LARP_INTEL_XELL",
    "LARP_INTEL_IGCL_REBAR",
    "LARP_INTEL_WAVE_SIMD",
    "LARP_INTEL_VRS_TIER2",
    "LARP_INTEL_DSTORAGE_XE",
    "LARP_AMD_X3D_PINNING",
    "LARP_AMD_AVX512",
    "LARP_INTEL_HYBRID_ISOLATION",
    "LARP_CPU_BOOST_TIMER_LOCK",
    "LARP_XESS_PATH",
    "LARP_STREAMLINE_DIR",
    "LARP_MNK_BINDINGS",
    "LARP_OVERLAY_THEME",
    "LARP_XESS_FG",
    "LARP_MFG_UNLOCKER",
    "LARP_DLSS_PRESET",
    "LARP_DLSS_INT8",
    "LARP_DLSS_INT8_DIR",
    "LARP_OWNED",
    "LARP_RT",
    "LARP_SUBRENDER_WORKERS",
    "LARP_LAZY_PIPELINES",
    "LARP_PERF_OVERLAY",
    "LARP_HIDE_PIPELINE_BANNER",
    "LARP_GAME_LANGUAGE",
    "LARP_ULTRAWIDE",
    "LARP_MODS_DIR",
    "LARP_NO_TEARING",
    "LARP_VSYNC",
    "LARP_ASYNC_COMPUTE",
    "LARP_ASYNC_PRIORITY",
    "LARP_NTC",
    "LARP_RTX_IO",
    "LARP_WORK_GRAPHS",
    "LARP_MEGA_GEOMETRY",
    "LARP_OMM_DMM",
    "LARP_SER",
    "LARP_DIRECT_QUEUE_PSO",
    "LARP_DRS_AUTO_TUNING",
    "LARP_FAST_CLEAR_DEPTH_BOUNDS",
    "LARP_VRS_TIER2",
    "LARP_DEEPDVC",
    "LARP_DEEPDVC_INTENSITY",
    "LARP_WEATHER_FIX",
    "LARP_RAIN_FIX",
    "LARP_DS_TRIGGERS",
    "LARP_DS_HAPTICS",
    "LARP_DS_TRIGGER_STRENGTH",
    "LARP_DS_LIGHTBAR",
    "LARP_MIP_BIAS",
    "LARP_KEPT_MIPS_MB",
    "LARP_DSTORAGE_CACHE_GB",
    "LARP_HANDHELD",
    "LARP_HANDHELD_PROFILE",
    "LARP_PREWARM_VRAM_PERCENT",
    "LARP_PREWARM_RAM_STAGING",
];

/// A `LARP_*` variable (its name in upper case) the launcher owns: cleared before each launch
/// so a value from an earlier run or the launcher's own environment cannot leak into this one.
/// Any other `LARP_*` variable is a user's diagnostic or tuning override and passes through.
#[cfg(windows)]
pub(crate) fn is_managed_larp_env(upper_name: &str) -> bool {
    MANAGED_LARP_ENV_KEYS.contains(&upper_name)
        || SETTINGS
            .iter()
            .filter(|def| !def.f10_only())
            .filter_map(|def| def.env)
            .any(|key| key.eq_ignore_ascii_case(upper_name))
}

pub(super) const NATIVE_MODS_OVERRIDE: &str = "LARP_NO_MODS";

#[cfg(all(windows, test))]
pub(super) fn prepare_command(config: &Config, root: &Path, kind: Kind) -> Result<Command> {
    prepare_command_for_adapter(config, root, kind, std::env::var_os("LARP_WARP").as_deref())
}
#[cfg(all(windows, test))]
pub(super) fn prepare_command_for_adapter(
    config: &Config,
    root: &Path,
    kind: Kind,
    warp: Option<&std::ffi::OsStr>,
) -> Result<Command> {
    build(&LaunchContext, config, root, kind, warp, true)
}

#[cfg(target_os = "linux")]
pub(crate) fn dry_check(mut config: Config) -> Result<String> {
    config.validate()?;
    let ctx = LaunchContext::new(&mut config, Kind::Play)?;
    configure_for_vendor(&mut config, Kind::Play, crate::hardware::detect().vendor_id)?;
    let root = config.paths.larp_exe.parent().unwrap();
    let child = build(
        &ctx,
        &config,
        root,
        Kind::Play,
        ctx.inherited("LARP_WARP"),
        false,
    )?;
    ctx.preflight(&child, true)
}

pub(super) fn build(
    ctx: &LaunchContext,
    config: &Config,
    root: &Path,
    kind: Kind,
    warp: Option<&std::ffi::OsStr>,
    write: bool,
) -> Result<Command> {
    let paths = &config.paths;
    config::validate_runner_target(&paths.larp_exe)?;
    if let Some(reason) = crate::cpu::incompatibility(&paths.larp_exe) {
        anyhow::bail!(reason);
    }
    let mut child = ctx.child(config, root, kind);
    child
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    child.env("LARP_LOG", "info").env("NO_COLOR", "1");
    if kind == Kind::Profile {
        return Ok(child);
    }

    #[cfg(windows)]
    config::validate_path("gameDir", &paths.game_dir)?;
    config::validate_path("cacheDir", &paths.cache_dir)?;
    config::validate_path("shaderReplace", &paths.shader_replace)?;

    // Both run and prepare-shaders open this subdirectory. A valid cache
    // root can still contain a file or an inaccessible folder named shaders.
    let shaders = config::writable_dir(&paths.cache_dir.join("shaders"))?;
    if write {
        fs::create_dir_all(&shaders).with_context(|| {
            format!("Creating the shader cache directory: {}", shaders.display())
        })?;
    }
    let koelsch_home = crate::home::root_from_config(config);
    child
        .env("LARP_GAME_DIR", &paths.game_dir)
        .env("LARP_CACHE_DIR", &paths.cache_dir)
        .env(crate::home::HOME_ENV, &koelsch_home)
        .env(crate::home::CACHE_ENV, &paths.cache_dir)
        .env(crate::home::DATA_ENV, &paths.data_dir);
    // Custom titles use their own `shaders/replace/<TitleId>/` folder when it
    // exists, otherwise the bundled shader replacements; the primary title
    // keeps its historical shader replacement path.
    let per_title_shaders = if matches!(kind, Kind::Play | Kind::Shaders) {
        let active_exe = crate::library::active_executable(config);
        let selected_title = config
            .library
            .iter()
            .find(|copy| crate::library::same_path(&copy.path, &paths.game_dir))
            .map(|copy| copy.title_id.clone())
            .filter(|id| !id.is_empty());
        crate::titles::custom_shaders_dir(
            &paths.data_dir,
            &paths.game_dir,
            &active_exe,
            selected_title.as_deref(),
        )
    } else {
        None
    };
    let shader_replace = per_title_shaders.or_else(|| crate::pcsetup::resolve_shader_replace_dir(config, root));
    let Some(dir) = shader_replace else {
        #[cfg(target_os = "linux")]
        anyhow::bail!(
            "Missing shader-replace folder. Extract the complete Linux archive or fix Shader Replacements in Settings."
        );
        #[cfg(windows)]
        anyhow::bail!(
            "Missing 'shader-replace' folder next to koelsch.exe ({}). Extract the full koelsch-win64.zip archive (including the shader-replace folder) into one folder, not just the .exe files.",
            root.join("shader-replace").display()
        );
    };
    child.env("LARP_SHADER_REPLACE", dir);
    let launch = &config.launch;
    // Before the first successful hardware check, leave the CPU switches
    // unset so the runtime auto-detects the CPU. After defaults are applied,
    // send the explicit user choice for Play and prepare-shaders.
    if config.cpu_defaults_applied {
        child
            .env("LARP_AMD_X3D_PINNING", if launch.amd_x3d_pinning { "1" } else { "0" })
            .env("LARP_AMD_AVX512", if launch.amd_zen_avx512 { "1" } else { "0" })
            .env("LARP_INTEL_HYBRID_ISOLATION", if launch.intel_hybrid_isolation { "1" } else { "0" })
            .env("LARP_CPU_BOOST_TIMER_LOCK", if launch.cpu_boost_timer_lock { "1" } else { "0" });
    }
    // Pipeline compilation switches must match Play so warm manifests and PSO
    // blob identities name the same pipelines. Set them before the Shaders
    // early returns below.
    if launch.nvidia_ser {
        child.env("LARP_SER", "1");
    }
    if launch.nvidia_ntc {
        child.env("LARP_NTC", "1");
    }
    if launch.nvidia_rtx_io {
        child.env("LARP_RTX_IO", "1");
    }
    if launch.nvidia_work_graphs {
        child.env("LARP_WORK_GRAPHS", "1");
    }
    if launch.nvidia_mega_geometry {
        child.env("LARP_MEGA_GEOMETRY", "1");
    }
    if launch.nvidia_omm_dmm {
        child.env("LARP_OMM_DMM", "1");
    }
    if launch.nvidia_fast_clear_depth_bounds {
        child.env("LARP_FAST_CLEAR_DEPTH_BOUNDS", "1");
    }
    if launch.nvidia_vrs_tier2 {
        child.env("LARP_VRS_TIER2", "1");
    }
    if launch.nvidia_direct_queue_pso {
        child.env("LARP_DIRECT_QUEUE_PSO", "1");
    }
    if launch.nvidia_drs_auto_tuning {
        child.env("LARP_DRS_AUTO_TUNING", "1");
    }
    if launch.amd_fsr_frame_gen {
        child.env("LARP_AMD_FSR_FG", "1");
    }
    if launch.amd_antilag2 {
        child.env("LARP_AMD_ANTILAG2", "1");
    }
    if launch.amd_ray_denoiser_vrs {
        child.env("LARP_AMD_RAY_DENOISER_VRS", "1");
    }
    if launch.amd_ags_wave64 {
        child.env("LARP_AMD_AGS_WAVE64", "1");
    }
    if launch.amd_ags_depth_bounds_sam {
        child.env("LARP_AMD_AGS_DEPTH_BOUNDS_SAM", "1");
    }
    if launch.amd_rgd_crash_diagnostics {
        child.env("LARP_AMD_RGD_DIAGNOSTICS", "1");
    }
    if launch.intel_xess_ai_upscaling {
        child.env("LARP_INTEL_XESS", "1");
    }
    if launch.intel_xess_multi_frame_generation {
        child.env("LARP_INTEL_XESS_MFG", "1");
    }
    if launch.intel_xe_low_latency {
        child.env("LARP_INTEL_XELL", "1");
    }
    if launch.intel_igcl_rebar_optimization {
        child.env("LARP_INTEL_IGCL_REBAR", "1");
    }
    if launch.intel_xe_wave_simd_scheduling {
        child.env("LARP_INTEL_WAVE_SIMD", "1");
    }
    if launch.intel_vrs_tier2_execute_indirect {
        child.env("LARP_INTEL_VRS_TIER2", "1");
    }
    if launch.intel_dstorage_xe_decompression {
        child.env("LARP_INTEL_DSTORAGE_XE", "1");
    }
    if let Some(percent) = config.optimizer.prewarm_vram_percent {
        child.env("LARP_PREWARM_VRAM_PERCENT", percent.to_string());
    }
    if let Some(staging) = config.optimizer.ram_texture_staging {
        child.env("LARP_PREWARM_RAM_STAGING", if staging { "1" } else { "0" });
    }
    if launch.handheld_mode {
        // Handheld profiles cap pipeline and prewarm workers so APU thermals and
        // fan noise stay in check; the runtime also reads these for pacing.
        child
            .env("LARP_HANDHELD", "1")
            .env("LARP_HANDHELD_PROFILE", &launch.handheld_profile)
            .env(
                "LARP_PIPELINE_WORKERS",
                handheld_worker_cap(&launch.handheld_profile).to_string(),
            );
    }
    if launch.amd_fsr_frame_gen || launch.amd_ray_denoiser_vrs {
        let fidelityfx_dir = resolve_runtime_dir(
            root,
            &paths.game_dir,
            "amd-fidelityfx",
            "amd_fidelityfx_dx12.dll",
        )
        .or_else(|| {
            resolve_runtime_dir(
                root,
                &paths.game_dir,
                "amd-fidelityfx",
                "ffx_fsr3_x64.dll",
            )
        })
        .unwrap_or_else(|| root.join("amd-fidelityfx"));
        child.env(
            "LARP_AMD_FIDELITYFX_PATH",
            ctx.inherited("LARP_AMD_FIDELITYFX_PATH")
                .unwrap_or(fidelityfx_dir.as_os_str()),
        );
    }
    if launch.amd_antilag2 || launch.amd_ags_wave64 || launch.amd_ags_depth_bounds_sam || launch.amd_rgd_crash_diagnostics {
        let antilag_dir = resolve_runtime_dir(
            root,
            &paths.game_dir,
            "amd-antilag2",
            "ffx_antilag2_x64.dll",
        )
        .or_else(|| resolve_runtime_dir(root, &paths.game_dir, "amd-antilag2", "amd_ags_x64.dll"))
        .unwrap_or_else(|| root.join("amd-antilag2"));
        let ags_dir = resolve_runtime_dir(root, &paths.game_dir, "amd-ags-rgd", "amd_ags_x64.dll")
            .or_else(|| resolve_runtime_dir(root, &paths.game_dir, "amd-antilag2", "amd_ags_x64.dll"))
            .unwrap_or_else(|| root.join("amd-ags-rgd"));
        child
            .env(
                "LARP_AMD_ANTILAG2_PATH",
                ctx.inherited("LARP_AMD_ANTILAG2_PATH")
                    .unwrap_or(antilag_dir.as_os_str()),
            )
            .env(
                "LARP_AMD_AGS_PATH",
                ctx.inherited("LARP_AMD_AGS_PATH")
                    .unwrap_or(ags_dir.as_os_str()),
            );
    }
    if config.prewarm_active {
        child.env("KOELSCH_WARM_CONTROL", paths.cache_dir.join("warm-control"));
    } else {
        child.env_remove("KOELSCH_WARM_CONTROL");
    }
    if kind == Kind::Shaders {
        // Match the screen effects selected during play without requiring a writable profile.
        if paths.data_dir.is_absolute() {
            child.env("LARP_DATA_DIR", &paths.data_dir);
        }
        child.env(crate::home::DATA_ENV, &paths.data_dir);
        // shader_cache::pipeline_host bypasses the offline hardware host for WARP.
        // Keep software validation independent of gameplay's plugin settings.
        if (!crate::platform::WRAPPED && launch.prepare_mode != "balanced")
            || warp.is_some_and(|v| v == "1")
        {
            return Ok(child);
        }
    } else {
        // A moved game folder can leave a stale, automatically saved path (#311).
        // Only a missing file should fall back. Keep reporting invalid or inaccessible paths.
        let saved_bindings = !paths.bindings.as_os_str().is_empty()
            && paths
                .bindings
                .try_exists()
                .context("Checking the key bindings file (Settings -> Keybinds)")?;
        if saved_bindings {
            config::validate_path("bindings", &paths.bindings)
                .context("Key bindings file (Settings -> Keybinds)")?;
        }
        let data = config::data_dir(&paths.data_dir)?;
        child.env("LARP_DATA_DIR", data);
        let bindings_file = if saved_bindings {
            Some(paths.bindings.clone())
        } else if ctx.inherited("LARP_MNK_BINDINGS").is_some() {
            None
        } else if !write {
            Some(crate::bindings::resolve_path(
                Path::new(""),
                &paths.game_dir,
                &paths.data_dir,
                root,
            ))
        } else {
            // A stale saved path falls back just like an unset one (#311).
            crate::bindings::write_resolved(
                Path::new(""),
                &paths.game_dir,
                &paths.data_dir,
                root,
                None,
                |file| {
                    if !file.is_file()
                        && let Err(err) = crate::bindings::create_defaults(file)
                    {
                        // A simultaneous editor save may have created it first.
                        if !file.is_file() {
                            return Err(err);
                        }
                    }
                    Ok(file.to_owned())
                },
            )
            .ok()
        };
        if let Some(bindings) = bindings_file {
            child.env("LARP_MNK_BINDINGS", bindings);
        }
        child.env("LARP_OVERLAY_THEME", overlay_theme_env(&config.theme));
    }

    // Balanced looks up Play's warm manifest before checking previously drawn shaders.
    // It hashes these environment values, including explicit defaults like LARP_RT.
    // The offline host skips presentation plugins and the title's mod loader.
    let dlss_dir = resolve_runtime_dir(root, &paths.game_dir, "dlss", "nvngx_dlss.dll")
        .unwrap_or_else(|| root.join("dlss"));
    let fsr_dir = resolve_runtime_dir(
        root,
        &paths.game_dir,
        "fsr",
        "amd_fidelityfx_loader_dx12.dll",
    )
    .or_else(|| {
        resolve_runtime_dir(
            root,
            &paths.game_dir,
            "amd-fidelityfx",
            "amd_fidelityfx_dx12.dll",
        )
    })
    .or_else(|| {
        resolve_runtime_dir(
            root,
            &paths.game_dir,
            "amd-fidelityfx",
            "ffx_fsr3_x64.dll",
        )
    })
    .unwrap_or_else(|| root.join("fsr"));
    let xess_dir = resolve_runtime_dir(root, &paths.game_dir, "xess", "libxess.dll")
        .or_else(|| resolve_runtime_dir(root, &paths.game_dir, "xess", "libxess_fg.dll"))
        .unwrap_or_else(|| root.join("xess"));
    let streamline_dir =
        resolve_runtime_dir(root, &paths.game_dir, "streamline", "sl.interposer.dll");
    child
        .env(
            "LARP_DLSS_PATH",
            ctx.inherited("LARP_DLSS_PATH")
                .unwrap_or(dlss_dir.as_os_str()),
        )
        .env(
            "LARP_FSR_PATH",
            ctx.inherited("LARP_FSR_PATH")
                .unwrap_or(fsr_dir.as_os_str()),
        )
        .env(
            "LARP_XESS_PATH",
            ctx.inherited("LARP_XESS_PATH")
                .unwrap_or(xess_dir.as_os_str()),
        );
    if let Some(ref dir) = streamline_dir {
        child.env(
            "LARP_STREAMLINE_DIR",
            ctx.inherited("LARP_STREAMLINE_DIR")
                .unwrap_or(dir.as_os_str()),
        );
    }
    let saved_settings = if paths.data_dir.is_absolute() {
        settings::load(&paths.data_dir).unwrap_or_default()
    } else {
        Values::new()
    };
    let xess_fg_mult = if saved_settings.get("frame_generator").map(String::as_str) == Some("xess")
    {
        match ctx
            .inherited("LARP_FRAME_GENERATION")
            .and_then(|s| s.to_str())
            .or_else(|| saved_settings.get("frame_generation").map(String::as_str))
        {
            Some("2x") => Some("2"),
            Some("3x") => Some("3"),
            Some("4x") => Some("4"),
            _ => None,
        }
    } else {
        None
    };
    if let Some(mult) = xess_fg_mult {
        if kind == Kind::Play {
            child.env("LARP_XESS_FG", mult);
        }
    } else {
        match resolve_mfg_unlocker(root, &paths.game_dir, launch, streamline_dir.is_some()) {
            Ok(Some(mfg)) => {
                child.env("LARP_MFG_UNLOCKER", mfg);
                if write && kind == Kind::Play {
                    mark_mfg_menu_seen(root);
                }
            }
            // A stale optional DLL path must not block offline preparation.
            Err(error) if kind == Kind::Play => return Err(error),
            _ => {}
        }
    }
    if launch.resolution != DEFAULT {
        let resolution = SETTINGS.iter().find(|def| def.key == "resolution").unwrap();
        child.env(resolution.env.unwrap(), &launch.resolution);
    }
    if launch.dlss_int8 != "off" {
        let dir = resolve_runtime_dir(root, &paths.game_dir, "dlss-int8", "dlssg_sm86.dll")
            .unwrap_or_else(|| root.join("dlss-int8"));
        child
            .env("LARP_DLSS_INT8", &launch.dlss_int8)
            .env("LARP_DLSS_INT8_DIR", dir);
    }
    child
        .env("LARP_RT", "hardware")
        .env("LARP_ULTRAWIDE", if launch.ultrawide { "1" } else { "0" });
    // Optional mods never block shader preparation or Play. A missing
    // custom folder is reported in Mods and can be cleared there.
    if kind == Kind::Play || !crate::platform::WRAPPED {
        if launch.disable_native_mods {
            child.env(NATIVE_MODS_OVERRIDE, "1");
        } else if let Ok(Some(dir)) = crate::mods::extra_dir(config) {
            child.env("LARP_MODS_DIR", dir);
        } else {
            child.env("LARP_MODS_DIR", koelsch_home.join("mods"));
        }
    }
    if let Some(bias) = launch.mip_bias {
        child.env("LARP_MIP_BIAS", bias.to_string());
    }
    // GPU crash diagnostics: the engine's device-removed data (DRED) switch,
    // set only when on. Not managed: a `LARP_D3D12_DRED` a user set by hand
    // is a diagnostic override and still reaches the game with this off.
    if launch.gpu_crash_diagnostics {
        child.env("LARP_D3D12_DRED", "1");
    }
    // Auto inherits both overrides, including a disabled HID reader. Native
    // wins over SDL in the runtime, so reset that preference when requesting
    // SDL. Auto mode still allows HID fallback if SDL cannot open the pad.
    // `LARP_SDL` (`0` keeps SDL3.dll unloaded, for triage of a pad crash) is
    // set by hand and never set or cleared here, as with `LARP_SDL_PATH`:
    // managing it would clear it before every launch.
    match launch.ds_input {
        PlayStationInput::Auto => {}
        PlayStationInput::Native => {
            child
                .env("LARP_DUALSENSE", "native")
                .env("LARP_DS_SDL", "0");
        }
        PlayStationInput::Sdl => {
            child.env("LARP_DUALSENSE", "auto").env("LARP_DS_SDL", "1");
        }
    }
    if !crate::platform::WRAPPED && kind == Kind::Shaders {
        return Ok(child);
    }

    if launch.dlss_preset != DEFAULT {
        child.env("LARP_DLSS_PRESET", &launch.dlss_preset);
    }
    let title_env = if kind == Kind::Play {
        let active_exe = crate::library::active_executable(config);
        let selected_title = config
            .library
            .iter()
            .find(|copy| crate::library::same_path(&copy.path, &paths.game_dir))
            .map(|copy| copy.title_id.clone())
            .filter(|id| !id.is_empty());
        crate::titles::launch_env_for_game_with_flags(
            &paths.data_dir,
            &paths.game_dir,
            &active_exe,
            selected_title.as_deref(),
            !launch.disable_native_mods,
            Some((launch.ultimate_edition, launch.vice_city_pack)),
        )
    } else {
        crate::titles::TitleLaunchEnv::default()
    };
    // Clear stale additive title variables only when inherited, so the
    // historical launch environment keeps no extra entries.
    for key in crate::titles::ENV_KEYS {
        if std::env::var_os(key).is_some() {
            child.env_remove(key);
        }
    }
    if let Some(id) = &title_env.title_id {
        child.env(crate::titles::TITLE_ID_ENV, id);
    }
    if let Some(dir) = &title_env.mods_dir {
        child.env(crate::titles::TITLE_MODS_ENV, dir);
    }
    if !title_env.vfs_dirs.is_empty() {
        let joined = std::env::join_paths(&title_env.vfs_dirs)
            .unwrap_or_else(|_| std::ffi::OsString::new());
        if !joined.is_empty() {
            child.env(crate::titles::VFS_DIRS_ENV, joined);
        }
    }
    if !title_env.dlc_dirs.is_empty() {
        let joined = std::env::join_paths(&title_env.dlc_dirs)
            .unwrap_or_else(|_| std::ffi::OsString::new());
        if !joined.is_empty() {
            child.env(crate::titles::DLC_DIRS_ENV, joined);
        }
    }
    if let Some(dir) = &title_env.vise_dir {
        child.env(crate::titles::TITLE_VISE_ENV, dir);
    }
    if let Some(dir) = &title_env.shaders_dir {
        child.env(crate::titles::TITLE_SHADERS_ENV, dir);
    }
    let primary_title = title_env
        .title_id
        .as_deref()
        .is_none_or(|id| id == crate::titles::PRIMARY_TITLE);
    let mut owned = if primary_title {
        [
            (launch.ultimate_edition, crate::titles::PRIMARY_ULTIMATE_ID),
            (launch.vice_city_pack, crate::titles::PRIMARY_VICE_ID),
        ]
        .into_iter()
        .filter_map(|(owned, id)| owned.then_some(id))
        .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    for id in &title_env.dlc_ids {
        if !owned.contains(&id.as_str()) {
            owned.push(id.as_str());
        }
    }
    if primary_title {
        let disabled = &title_env.disabled_dlc_ids;
        owned.retain(|id| !disabled.iter().any(|off| off.eq_ignore_ascii_case(id)));
    }
    if !owned.is_empty() {
        child.env("LARP_OWNED", owned.join(","));
    }
    // XPackage add-on filter: only for titles with additive title settings
    // (keeps the historical missing-registry launch environment unchanged).
    if title_env.title_id.is_some() {
        child.env(crate::titles::DLC_IDS_ENV, owned.join(","));
    }

    if launch.subrender_workers == 0 {
        child.env_remove("LARP_SUBRENDER_WORKERS");
    } else {
        child.env("LARP_SUBRENDER_WORKERS", launch.subrender_workers.to_string());
    }
    child
        .env(
            "LARP_LAZY_PIPELINES",
            if launch.lazy_pipelines { "1" } else { "0" },
        )
        .env(
            "LARP_PERF_OVERLAY",
            if launch.perf_overlay { "1" } else { "0" },
        );
    if launch.hide_pipeline_banner {
        child.env("LARP_HIDE_PIPELINE_BANNER", "1");
    }
    if !launch.game_language.is_empty() && launch.game_language != "auto" {
        child.env("LARP_GAME_LANGUAGE", &launch.game_language);
    }
    if !launch.allow_tearing {
        child.env("LARP_NO_TEARING", "1");
    }
    if launch.vsync {
        child.env("LARP_VSYNC", "1");
    }
    if !launch.async_compute {
        child.env("LARP_ASYNC_COMPUTE", "0");
    }
    if launch.weather_fix {
        child.env("LARP_WEATHER_FIX", "1");
    }
    if kind == Kind::Play && launch.rain_fix {
        child.env("LARP_RAIN_FIX", "1");
    } else {
        child.env_remove("LARP_RAIN_FIX");
    }
    // DualSense: left unset when on, so they turn on only while a PlayStation
    // pad is connected (`1` would force the PS5 rumble curve on Xbox pads too).
    if !launch.ds_triggers {
        child.env("LARP_DS_TRIGGERS", "0");
    }
    if !launch.ds_haptics {
        child.env("LARP_DS_HAPTICS", "0");
    }
    if matches!(
        launch.ds_trigger_strength.as_str(),
        "strong" | "medium" | "weak" | "off"
    ) {
        child.env("LARP_DS_TRIGGER_STRENGTH", &launch.ds_trigger_strength);
    }
    if launch.ds_lightbar != "dynamic" && !launch.ds_lightbar.is_empty() {
        child.env("LARP_DS_LIGHTBAR", &launch.ds_lightbar);
    }
    if let Some(mb) = launch.kept_mips_mb {
        child.env("LARP_KEPT_MIPS_MB", mb.to_string());
    }
    if let Some(cap) = launch.dstorage_cache_gb {
        child.env("LARP_DSTORAGE_CACHE_GB", cap.to_string());
    }

    if kind == Kind::Shaders {
        return Ok(child);
    }
    // NVIDIA RTX launch switches with core consumers. Only Play uses the
    // device queues, heaps and crash dumps; non-NVIDIA launches clear them
    // first. NTC and RTX IO load their optional runtimes in the guarded probe,
    // while title assets stay on the standard texture and CPU asset paths.
    if launch.nvidia_rebar_heap_tuning {
        child.env("LARP_HEAP_DIRECT", "1").env("LARP_OBJECT_DIRECT", "1");
    }
    if launch.nvidia_async_priority {
        child.env("LARP_ASYNC_PRIORITY", "1");
    }
    if launch.nvidia_virtual_memory_aliasing {
        child.env("LARP_ALIAS_SHARE", "1").env("LARP_ALIAS_TILED", "1");
    }
    if launch.nvidia_aftermath_diagnostics {
        child.env("LARP_AFTERMATH", root.join("crashes"));
    }
    if launch.nvidia_deep_dvc {
        let intensity = f32::from(launch.nvidia_deep_dvc_intensity.min(100)) / 100.0;
        child
            .env("LARP_DEEPDVC", "1")
            .env("LARP_DEEPDVC_INTENSITY", format!("{intensity:.2}"));
    }
    ctx.play(&mut child, config);
    child.args(["--console", &launch.console]);
    for (flag, value) in [
        ("--stream-budget", launch.stream_budget),
        ("--card-budget", launch.card_budget),
    ] {
        if let Some(value) = value {
            child.arg(flag).arg(value.to_string());
        }
    }
    child.arg("--");
    if launch.skip_intro {
        child.arg("-skipToIIS");
    }
    Ok(child)
}

#[cfg(all(windows, test))]
mod sdl_switch_tests {
    use super::*;

    /// `LARP_SDL=0` rules SDL out of a pad crash from the user's own
    /// environment: no input mode sets or removes it, and the launcher does
    /// not clear it as one of its own.
    #[test]
    fn larp_sdl_triage_switch_passes_through_every_input_mode() {
        const KEY: &str = "LARP_SDL";
        assert!(!is_managed_larp_env(KEY), "{KEY} must reach the game when set by hand");
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("launcher");
        let game = temp.path().join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: root.join("koelsch.exe"),
                data_dir: temp.path().join("data"),
                cache_dir: temp.path().join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };
        for mode in [PlayStationInput::Auto, PlayStationInput::Native, PlayStationInput::Sdl] {
            config.launch.ds_input = mode;
            for kind in [Kind::Play, Kind::Shaders] {
                let child = prepare_command(&config, &root, kind).unwrap();
                assert!(
                    !child.get_envs().any(|(key, _)| key.eq_ignore_ascii_case(KEY)),
                    "{KEY} named by the launch in {mode:?} for {kind:?}"
                );
            }
        }
    }
}
