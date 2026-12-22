use super::*;
use crate::tests_contract::isolated;
use serde_json::{json, to_value};
use std::collections::BTreeMap;

fn fixture(root: &Path) -> Config {
    let game = root.join("game $ 雪");
    fs::create_dir_all(&game).unwrap();
    fs::create_dir_all(root.join("shader-replace")).unwrap();
    fs::write(game.join(GAME_EXE), "").unwrap();
    fs::write(root.join("koelsch.exe"), "").unwrap();
    Config {
        paths: config::Paths {
            larp_exe: root.join("koelsch.exe"),
            game_dir: game,
            cache_dir: root.join("warm cache"),
            data_dir: root.join("profile"),
            ..Default::default()
        },
        ..Default::default()
    }
}

// Expand only the expected paths. Keep the actual argv and env byte-for-byte,
// including Windows separators, spaces and the spelling of the supplied root.
fn expand(root: &Path, value: &str) -> String {
    if value == "@/" {
        return root.to_string_lossy().into_owned();
    }
    match value.strip_prefix("@/") {
        Some(path) => root
            .join(path.replace('/', std::path::MAIN_SEPARATOR_STR))
            .into_os_string()
            .into_string()
            .unwrap(),
        None => value.to_owned(),
    }
}

type Env = BTreeMap<&'static str, &'static str>;

fn basic() -> Env {
    Env::from([
        ("LARP_LOG", "info"),
        ("NO_COLOR", "1"),
        ("KOELSCH_HOME", "@/"),
        ("KOELSCH_CACHE_DIR", "@/warm cache"),
        ("KOELSCH_DATA_DIR", "@/profile"),
        ("LARP_CACHE_DIR", "@/warm cache"),
        ("LARP_DATA_DIR", "@/profile"),
        ("LARP_GAME_DIR", "@/game $ 雪"),
        ("LARP_SHADER_REPLACE", "@/shader-replace"),
    ])
}

fn shared() -> Env {
    let mut env = basic();
    env.extend([
        ("LARP_DLSS_PATH", "@/dlss"),
        ("LARP_FSR_PATH", "@/fsr"),
        ("LARP_MODS_DIR", "@/mods"),
        ("LARP_RT", "hardware"),
        ("LARP_ULTRAWIDE", "0"),
        ("LARP_XESS_PATH", "@/xess"),
    ]);
    env
}

fn play() -> Env {
    let mut env = shared();
    env.extend([
        ("LARP_DS_TRIGGER_STRENGTH", "strong"),
        ("LARP_LAZY_PIPELINES", "0"),
        ("LARP_MNK_BINDINGS", "@/game $ 雪/bindings.ini"),
        ("LARP_OVERLAY_THEME", "ember"),
        ("LARP_PERF_OVERLAY", "0"),
    ]);
    env
}

fn assert_command(child: &Command, root: &Path, args: &[&str], env: Env) {
    assert_eq!(child.get_program(), root.join("koelsch.exe").as_os_str());
    assert_eq!(child.get_current_dir(), Some(root));
    assert_eq!(
        child
            .get_args()
            .map(|v| v.to_str().unwrap())
            .collect::<Vec<_>>(),
        args.iter().map(|s| expand(root, s)).collect::<Vec<_>>()
    );
    let actual: BTreeMap<_, _> = child
        .get_envs()
        .filter_map(|(key, value)| {
            Some((key.to_str().unwrap(), value?.to_str().unwrap().to_owned()))
        })
        .collect();
    let expected = env
        .into_iter()
        .map(|(key, value)| (key, expand(root, value)))
        .collect();
    assert_eq!(actual, expected, "{args:?}");
}

fn action(config: &Config, root: &Path, kind: Kind, translate: bool) -> Command {
    config.validate().unwrap();
    let mut child = prepare_command_for_adapter(config, root, kind, None).unwrap();
    append_action_args(&mut child, config, kind, translate);
    child
}

#[test]
fn selected_gpu_is_exported_for_play_and_shader_preparation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    config.preferred_gpu = Some("10de:2786:NVIDIA GeForce RTX 4070".into());
    for kind in [Kind::Play, Kind::Shaders] {
        let child = action(&config, root, kind, false);
        let value = child
            .get_envs()
            .find(|(key, _)| key.eq_ignore_ascii_case("LARP_GPU_ID"))
            .and_then(|(_, value)| value.map(|value| value.to_str().unwrap().to_owned()));
        assert_eq!(value.as_deref(), Some("10de:2786:NVIDIA GeForce RTX 4070"));
    }
    config.preferred_gpu = None;
    let child = action(&config, root, Kind::Play, false);
    assert!(
        child
            .get_envs()
            .all(|(key, _)| !key.eq_ignore_ascii_case("LARP_GPU_ID"))
    );
}

#[test]
fn cpu_policy_env_is_explicit_after_hardware_defaults_apply() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    assert_command(&action(&config, root, Kind::Play, false), root, &play_args(), play());
    config.cpu_defaults_applied = true;
    config.launch.amd_x3d_pinning = true;
    config.launch.amd_zen_avx512 = false;
    config.launch.intel_hybrid_isolation = false;
    config.launch.cpu_boost_timer_lock = false;
    let mut expected = play();
    expected.extend([
        ("LARP_AMD_X3D_PINNING", "1"),
        ("LARP_AMD_AVX512", "0"),
        ("LARP_INTEL_HYBRID_ISOLATION", "0"),
        ("LARP_CPU_BOOST_TIMER_LOCK", "0"),
    ]);
    assert_command(&action(&config, root, Kind::Play, false), root, &play_args(), expected.clone());
    config.launch.amd_x3d_pinning = false;
    expected.insert("LARP_AMD_X3D_PINNING", "0");
    assert_command(&action(&config, root, Kind::Play, false), root, &play_args(), expected);
}

fn play_args() -> [&'static str; 7] {
    ["run", "@/game $ 雪/game_scarlett_master.exe", "--execute", "--console", "series-s", "--", "-skipToIIS"]
}

#[test]
fn default_play_command() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let config = fixture(root);
    assert_eq!(runtime_dir(&config.paths.larp_exe).unwrap(), root);
    let child = action(&config, root, Kind::Play, false);
    assert_command(
        &child,
        root,
        &[
            "run",
            "@/game $ 雪/game_scarlett_master.exe",
            "--execute",
            "--console",
            "series-s",
            "--",
            "-skipToIIS",
        ],
        play(),
    );
    assert!(config.paths.game_dir.join("bindings.ini").is_file());
    assert!(config.paths.cache_dir.join("shaders").is_dir());
}

#[test]
fn configured_play_and_balanced_have_distinct_environment_contracts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    config.launch = config::LaunchOptions {
        console: "series-x".into(),
        resolution: "2560x1440".into(),
        skip_intro: false,
        stream_budget: Some(3072),
        card_budget: Some(6144),
        kept_mips_mb: Some(512),
        ultimate_edition: true,
        vice_city_pack: true,
        dlss_preset: "K".into(),
        dlss_int8: "m-int8".into(),
        mip_bias: Some(-0.5),
        subrender_workers: 5,
        lazy_pipelines: true,
        prepare_mode: "balanced".into(),
        perf_overlay: true,
        hide_pipeline_banner: true,
        game_language: "pt-BR".into(),
        ultrawide: true,
        disable_native_mods: true,
        allow_tearing: false,
        vsync: true,
        async_compute: false,
        weather_fix: true,
        rain_fix: true,
        gpu_crash_diagnostics: true,
        ds_input: PlayStationInput::Sdl,
        ds_triggers: false,
        ds_trigger_strength: "weak".into(),
        ds_lightbar: "amber".into(),
        ds_haptics: false,
        dstorage_cache_gb: Some(0),
        ..Default::default()
    };
    config
        .theme
        .colors
        .insert("accent".into(), "#abcdef".into());
    config.paths.bindings = root.join("custom.ini");
    fs::write(&config.paths.bindings, "").unwrap();
    for (dir, marker) in [
        ("dlss", "nvngx_dlss.dll"),
        ("fsr", "amd_fidelityfx_loader_dx12.dll"),
        ("xess", "libxess_fg.dll"),
        ("dlss-int8", "dlssg_sm86.dll"),
        ("streamline", "sl.interposer.dll"),
        ("mfg", "MFGUnlocker.dll"),
    ] {
        let folder = config.paths.game_dir.join("bin").join(dir);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(marker), "").unwrap();
    }
    // Beside the runner wins over the same marker under game/bin.
    fs::create_dir(root.join("dlss")).unwrap();
    fs::write(root.join("dlss/nvngx_dlss.dll"), "").unwrap();

    let mut expected = shared();
    expected.remove("LARP_MODS_DIR");
    expected.extend([
        ("LARP_D3D12_DRED", "1"),
        ("LARP_DLSS_INT8", "m-int8"),
        ("LARP_DLSS_INT8_DIR", "@/game $ 雪/bin/dlss-int8"),
        ("LARP_DS_SDL", "1"),
        ("LARP_DUALSENSE", "auto"),
        ("LARP_FSR_PATH", "@/game $ 雪/bin/fsr"),
        ("LARP_MFG_UNLOCKER", "@/game $ 雪/bin/mfg/MFGUnlocker.dll"),
        ("LARP_MIP_BIAS", "-0.5"),
        ("LARP_NO_MODS", "1"),
        ("LARP_RESOLUTION", "2560x1440"),
        ("LARP_STREAMLINE_DIR", "@/game $ 雪/bin/streamline"),
        ("LARP_ULTRAWIDE", "1"),
        ("LARP_XESS_PATH", "@/game $ 雪/bin/xess"),
    ]);
    assert_command(
        &action(&config, root, Kind::Shaders, false),
        root,
        &[
            "prepare-shaders",
            "@/game $ 雪",
            "--prepare-mode",
            "balanced",
        ],
        expected.clone(),
    );
    assert!(!root.join(MFG_UI_INI).exists());

    expected.extend([
        ("LARP_ASYNC_COMPUTE", "0"),
        ("LARP_DLSS_PRESET", "K"),
        ("LARP_DSTORAGE_CACHE_GB", "0"),
        ("LARP_DS_HAPTICS", "0"),
        ("LARP_DS_LIGHTBAR", "amber"),
        ("LARP_DS_TRIGGERS", "0"),
        ("LARP_DS_TRIGGER_STRENGTH", "weak"),
        ("LARP_GAME_LANGUAGE", "pt-BR"),
        ("LARP_HIDE_PIPELINE_BANNER", "1"),
        ("LARP_KEPT_MIPS_MB", "512"),
        ("LARP_LAZY_PIPELINES", "1"),
        ("LARP_MNK_BINDINGS", "@/custom.ini"),
        ("LARP_NO_TEARING", "1"),
        ("LARP_OVERLAY_THEME", "ember;accent=#abcdef"),
        ("LARP_OWNED", "9PN4LLBR8RCH,9PLVSSH8849X"),
        ("LARP_PERF_OVERLAY", "1"),
        ("LARP_RAIN_FIX", "1"),
        ("LARP_SUBRENDER_WORKERS", "5"),
        ("LARP_VSYNC", "1"),
        ("LARP_WEATHER_FIX", "1"),
    ]);
    assert_command(
        &action(&config, root, Kind::Play, false),
        root,
        &[
            "run",
            "@/game $ 雪/game_scarlett_master.exe",
            "--execute",
            "--console",
            "series-x",
            "--stream-budget",
            "3072",
            "--card-budget",
            "6144",
            "--",
        ],
        expected,
    );
    assert!(root.join(MFG_UI_INI).is_file());
}

#[test]
fn prepare_and_legacy_translate_argv_and_environment() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    for (mode, translate, args, env) in [
        (
            "full",
            false,
            &["prepare-shaders", "@/game $ 雪", "--pipelines"][..],
            basic(),
        ),
        ("fast", false, &["prepare-shaders", "@/game $ 雪"], basic()),
        (
            "balanced",
            false,
            &[
                "prepare-shaders",
                "@/game $ 雪",
                "--prepare-mode",
                "balanced",
            ],
            shared(),
        ),
        (
            "full",
            true,
            &["translate", "@/game $ 雪", "--pipelines"],
            basic(),
        ),
        ("fast", true, &["translate", "@/game $ 雪"], basic()),
    ] {
        config.launch.prepare_mode = mode.into();
        assert_command(
            &action(&config, root, Kind::Shaders, translate),
            root,
            args,
            env,
        );
    }
    config.launch.prepare_mode = "balanced".into();
    let mut warp =
        prepare_command_for_adapter(&config, root, Kind::Shaders, Some("1".as_ref())).unwrap();
    append_action_args(&mut warp, &config, Kind::Shaders, false);
    assert_command(
        &warp,
        root,
        &[
            "prepare-shaders",
            "@/game $ 雪",
            "--prepare-mode",
            "balanced",
        ],
        basic(),
    );
    assert!(!config.paths.data_dir.exists());
    assert!(!config.paths.game_dir.join("bindings.ini").exists());
    assert!(config.paths.cache_dir.join("shaders").is_dir());
}

#[test]
fn preparation_can_omit_a_relative_profile_but_play_requires_absolute_data() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    config.paths.data_dir = "relative".into();
    assert!(prepare_command(&config, root, Kind::Play).is_err());
    for mode in ["fast", "full", "balanced"] {
        config.launch.prepare_mode = mode.into();
        let child = action(&config, root, Kind::Shaders, false);
        assert!(
            !child
                .get_envs()
                .any(|(key, value)| key == "LARP_DATA_DIR" && value.is_some())
        );
    }
    config.paths.data_dir = root.join("profile");
    config.paths.cache_dir = "relative".into();
    for kind in [Kind::Play, Kind::Shaders] {
        assert!(prepare_command(&config, root, kind).is_err());
    }
}

#[test]
#[cfg(windows)]
fn only_an_unsupported_failed_preparation_can_fall_back_and_never_balanced() {
    use std::os::windows::process::ExitStatusExt;

    let runner = Runner::default();
    let decide = |kind, mode, code, line| {
        let report = RunReport {
            exit: ExitStatus::from_raw(code),
            pid: 0,
            started: 0,
            unknown_prepare: unsupported_preparation(line),
            compatibility_mode: false,
            diagnostics: Diagnostics::default(),
        };
        runner.should_translate(kind, &report, mode)
    };
    let unknown = "error: unrecognized subcommand 'prepare-shaders'";
    for mode in ["fast", "full"] {
        assert!(decide(Kind::Shaders, mode, 1, unknown).unwrap());
    }
    for kind in [Kind::Play, Kind::Profile] {
        assert!(!decide(kind, "full", 1, unknown).unwrap());
    }
    assert!(!decide(Kind::Shaders, "full", 0, unknown).unwrap());
    assert!(!decide(Kind::Shaders, "full", 1, "cannot open cache").unwrap());
    let unsupported = "error: unexpected argument '--prepare-mode'";
    assert_eq!(
        decide(Kind::Shaders, "balanced", 1, unsupported)
            .unwrap_err()
            .to_string(),
        "Balanced requires a newer KOELSCH core. Update or choose Fast or Full."
    );
    runner.active.lock().unwrap().cancelled = true;
    for mode in ["fast", "full", "balanced"] {
        assert!(!decide(Kind::Shaders, mode, 1, unknown).unwrap());
    }
}

#[test]
fn launch_and_setup_resolve_the_same_shader_pack() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    let check = |cfg: &Config, expected: &Path| {
        assert_eq!(
            crate::pcsetup::resolve_shader_replace_dir(cfg, root).as_deref(),
            Some(expected)
        );
        for kind in [Kind::Play, Kind::Shaders] {
            let cmd = action(cfg, root, kind, false);
            let pack = cmd
                .get_envs()
                .find(|(key, _)| *key == "LARP_SHADER_REPLACE")
                .unwrap()
                .1;
            assert_eq!(pack, Some(expected.as_os_str()));
        }
    };
    let bundled = root.join("shader-replace");
    check(&config, &bundled);
    config.paths.shader_replace = root.join("custom");
    assert!(crate::pcsetup::resolve_shader_replace_dir(&config, root).is_none());
    for kind in [Kind::Play, Kind::Shaders] {
        assert!(prepare_command(&config, root, kind).is_err());
    }
    fs::create_dir(&config.paths.shader_replace).unwrap();
    check(&config, &config.paths.shader_replace);
    config.paths.shader_replace.clear();
    fs::remove_dir(bundled).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
    check(&config, &source);
}

#[test]
fn explicit_profile_and_play_probe_have_different_guards_and_environments() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    config.launch.dlss_preset = "K".into();
    config.launch.dlss_int8 = "m-int8".into();
    for vendor in [None, Some(0x1002), Some(0x8086)] {
        assert!(configure_for_vendor(&mut config.clone(), Kind::Profile, vendor).is_err());
        for kind in [Kind::Play, Kind::Shaders] {
            let mut effective = config.clone();
            assert!(!configure_for_vendor(&mut effective, kind, vendor).unwrap());
            assert!(!effective.launch.use_mfg_unlocker);
            assert_eq!(effective.launch.dlss_preset, "default");
            assert_eq!(effective.launch.dlss_int8, "off");
        }
    }
    for kind in [Kind::Play, Kind::Shaders, Kind::Profile] {
        let mut effective = config.clone();
        assert!(configure_for_vendor(&mut effective, kind, Some(0x10de)).unwrap());
        assert_eq!(effective, config);
    }
    config.paths.game_dir.clear();
    assert_command(
        &action(&config, root, Kind::Profile, false),
        root,
        &["nvprofile"],
        Env::from([("LARP_LOG", "info"), ("NO_COLOR", "1")]),
    );
    assert!(!config.paths.cache_dir.exists());
    let exe = &config.paths.larp_exe;
    for name in [None, Some("GeForce RTX"), Some("AMD Radeon")] {
        assert!(nvprofile_probe(name, exe, root).is_none());
    }
    let probe = nvprofile_probe(Some("nViDiA GeForce"), exe, root).unwrap();
    assert_command(&probe, root, &["nvprofile"], Env::new());
    assert_eq!(probe.get_envs().count(), 0);
    assert!(nvprofile_probe(Some("NVIDIA"), &root.join("missing.exe"), root).is_none());
}

#[test]
fn intel_switches_change_play_env_and_clear_on_other_vendors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    let launch = &mut config.launch;
    launch.intel_xess_ai_upscaling = true;
    launch.intel_xess_multi_frame_generation = true;
    launch.intel_xe_low_latency = true;
    launch.intel_igcl_rebar_optimization = true;
    launch.intel_xe_wave_simd_scheduling = true;
    launch.intel_vrs_tier2_execute_indirect = true;
    launch.intel_dstorage_xe_decompression = true;
    let mut intel = config.clone();
    assert!(!configure_for_vendor(&mut intel, Kind::Play, Some(0x8086)).unwrap());
    let mut expected = play();
    expected.extend([
        ("LARP_INTEL_XESS", "1"),
        ("LARP_INTEL_XESS_MFG", "1"),
        ("LARP_INTEL_XELL", "1"),
        ("LARP_INTEL_IGCL_REBAR", "1"),
        ("LARP_INTEL_WAVE_SIMD", "1"),
        ("LARP_INTEL_VRS_TIER2", "1"),
        ("LARP_INTEL_DSTORAGE_XE", "1"),
    ]);
    assert_command(
        &action(&intel, root, Kind::Play, false),
        root,
        &["run", "@/game $ 雪/game_scarlett_master.exe", "--execute", "--console", "series-s", "--", "-skipToIIS"],
        expected,
    );
    let mut other = config.clone();
    configure_for_vendor(&mut other, Kind::Play, Some(0x10de)).unwrap();
    assert!(!other.launch.intel_xess_ai_upscaling);
    assert!(!other.launch.intel_xess_multi_frame_generation);
    assert!(!other.launch.intel_xe_low_latency);
    assert!(!other.launch.intel_igcl_rebar_optimization);
    assert!(!other.launch.intel_xe_wave_simd_scheduling);
    assert!(!other.launch.intel_vrs_tier2_execute_indirect);
    assert!(!other.launch.intel_dstorage_xe_decompression);
    assert!(config.launch.intel_xess_ai_upscaling, "the saved profile is not changed");
}

#[test]
fn nvidia_switches_change_play_env_and_clear_on_other_vendors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    let launch = &mut config.launch;
    launch.nvidia_ntc = true;
    launch.nvidia_rtx_io = true;
    launch.nvidia_rebar_heap_tuning = true;
    launch.nvidia_work_graphs = true;
    launch.nvidia_mega_geometry = true;
    launch.nvidia_omm_dmm = true;
    launch.nvidia_ser = true;
    launch.nvidia_direct_queue_pso = true;
    launch.nvidia_drs_auto_tuning = true;
    launch.nvidia_fast_clear_depth_bounds = true;
    launch.nvidia_async_priority = true;
    launch.nvidia_virtual_memory_aliasing = true;
    launch.nvidia_vrs_tier2 = true;
    launch.nvidia_aftermath_diagnostics = true;
    launch.nvidia_deep_dvc = true;
    launch.nvidia_deep_dvc_intensity = 70;
    let play_args = [
        "run",
        "@/game $ 雪/game_scarlett_master.exe",
        "--execute",
        "--console",
        "series-s",
        "--",
        "-skipToIIS",
    ];

    let mut nvidia = config.clone();
    assert!(configure_for_vendor(&mut nvidia, Kind::Play, Some(0x10de)).unwrap());
    let mut expected = play();
    expected.extend([
        ("LARP_NTC", "1"),
        ("LARP_RTX_IO", "1"),
        ("LARP_WORK_GRAPHS", "1"),
        ("LARP_MEGA_GEOMETRY", "1"),
        ("LARP_OMM_DMM", "1"),
        ("LARP_FAST_CLEAR_DEPTH_BOUNDS", "1"),
        ("LARP_VRS_TIER2", "1"),
        ("LARP_HEAP_DIRECT", "1"),
        ("LARP_OBJECT_DIRECT", "1"),
        ("LARP_DRS_AUTO_TUNING", "1"),
        ("LARP_DIRECT_QUEUE_PSO", "1"),
        ("LARP_SER", "1"),
        ("LARP_ASYNC_PRIORITY", "1"),
        ("LARP_ALIAS_SHARE", "1"),
        ("LARP_ALIAS_TILED", "1"),
        ("LARP_AFTERMATH", "@/crashes"),
        ("LARP_DEEPDVC", "1"),
        ("LARP_DEEPDVC_INTENSITY", "0.70"),
    ]);
    assert_command(&action(&nvidia, root, Kind::Play, false), root, &play_args, expected);
    let mut shader_env = basic();
    shader_env.extend([
        ("LARP_NTC", "1"),
        ("LARP_RTX_IO", "1"),
        ("LARP_WORK_GRAPHS", "1"),
        ("LARP_MEGA_GEOMETRY", "1"),
        ("LARP_OMM_DMM", "1"),
        ("LARP_FAST_CLEAR_DEPTH_BOUNDS", "1"),
        ("LARP_VRS_TIER2", "1"),
        ("LARP_DIRECT_QUEUE_PSO", "1"),
        ("LARP_DRS_AUTO_TUNING", "1"),
        ("LARP_SER", "1"),
    ]);
    assert_command(
        &action(&nvidia, root, Kind::Shaders, false),
        root,
        &["prepare-shaders", "@/game $ 雪", "--pipelines"],
        shader_env,
    );

    let mut amd = config.clone();
    assert!(!configure_for_vendor(&mut amd, Kind::Play, Some(0x1002)).unwrap());
    for (name, value) in [
        ("nvidia_ntc", amd.launch.nvidia_ntc),
        ("nvidia_rtx_io", amd.launch.nvidia_rtx_io),
        ("nvidia_rebar_heap_tuning", amd.launch.nvidia_rebar_heap_tuning),
        ("nvidia_work_graphs", amd.launch.nvidia_work_graphs),
        ("nvidia_mega_geometry", amd.launch.nvidia_mega_geometry),
        ("nvidia_omm_dmm", amd.launch.nvidia_omm_dmm),
        ("nvidia_ser", amd.launch.nvidia_ser),
        ("nvidia_direct_queue_pso", amd.launch.nvidia_direct_queue_pso),
        ("nvidia_drs_auto_tuning", amd.launch.nvidia_drs_auto_tuning),
        ("nvidia_fast_clear_depth_bounds", amd.launch.nvidia_fast_clear_depth_bounds),
        ("nvidia_async_priority", amd.launch.nvidia_async_priority),
        ("nvidia_virtual_memory_aliasing", amd.launch.nvidia_virtual_memory_aliasing),
        ("nvidia_vrs_tier2", amd.launch.nvidia_vrs_tier2),
        ("nvidia_aftermath_diagnostics", amd.launch.nvidia_aftermath_diagnostics),
        ("nvidia_deep_dvc", amd.launch.nvidia_deep_dvc),
    ] {
        assert!(!value, "{name} must be cleared for a non-NVIDIA launch");
    }
    assert_eq!(amd.launch.nvidia_deep_dvc_intensity, 50);
    assert_command(&action(&amd, root, Kind::Play, false), root, &play_args, play());
    assert!(config.launch.nvidia_ntc, "the saved profile is not changed");

    let mut amd_vendor = config.clone();
    amd_vendor.launch.amd_fsr_frame_gen = true;
    amd_vendor.launch.amd_antilag2 = true;
    amd_vendor.launch.amd_ray_denoiser_vrs = true;
    amd_vendor.launch.amd_ags_wave64 = true;
    amd_vendor.launch.amd_ags_depth_bounds_sam = true;
    amd_vendor.launch.amd_rgd_crash_diagnostics = true;
    assert!(!configure_for_vendor(&mut amd_vendor, Kind::Play, Some(0x1002)).unwrap());
    let mut expected = play();
    expected.extend([
        ("LARP_AMD_FSR_FG", "1"),
        ("LARP_AMD_ANTILAG2", "1"),
        ("LARP_AMD_RAY_DENOISER_VRS", "1"),
        ("LARP_AMD_AGS_WAVE64", "1"),
        ("LARP_AMD_AGS_DEPTH_BOUNDS_SAM", "1"),
        ("LARP_AMD_RGD_DIAGNOSTICS", "1"),
        ("LARP_AMD_FIDELITYFX_PATH", "@/amd-fidelityfx"),
        ("LARP_AMD_ANTILAG2_PATH", "@/amd-antilag2"),
        ("LARP_AMD_AGS_PATH", "@/amd-ags-rgd"),
    ]);
    assert_command(&action(&amd_vendor, root, Kind::Play, false), root, &play_args, expected);
    let mut non_amd = amd_vendor.clone();
    configure_for_vendor(&mut non_amd, Kind::Play, Some(0x10de)).unwrap();
    for (name, value) in [
        ("amd_fsr_frame_gen", non_amd.launch.amd_fsr_frame_gen),
        ("amd_antilag2", non_amd.launch.amd_antilag2),
        ("amd_ray_denoiser_vrs", non_amd.launch.amd_ray_denoiser_vrs),
        ("amd_ags_wave64", non_amd.launch.amd_ags_wave64),
        ("amd_ags_depth_bounds_sam", non_amd.launch.amd_ags_depth_bounds_sam),
        ("amd_rgd_crash_diagnostics", non_amd.launch.amd_rgd_crash_diagnostics),
    ] {
        assert!(!value, "{name} must be cleared for a non-AMD launch");
    }

    let mut profile = fixture(root);
    profile.launch.nvidia_drs_auto_tuning = true;
    profile.paths.game_dir.clear();
    assert_command(
        &action(&profile, root, Kind::Profile, false),
        root,
        &["nvprofile", "--drs-auto-tune"],
        Env::from([("LARP_LOG", "info"), ("NO_COLOR", "1")]),
    );
    let probe = nvprofile_probe_with(Some("NVIDIA"), &profile.paths.larp_exe, root, true).unwrap();
    assert_command(&probe, root, &["nvprofile", "--drs-auto-tune"], Env::new());
}

// Independent snapshot, including launch settings supplied by the shared title schema.
const MANAGED: &str = "
    LOG GPU_ID GAME_DIR CACHE_DIR SHADER_REPLACE DATA_DIR DLSS_PATH FSR_PATH AMD_FIDELITYFX_PATH AMD_ANTILAG2_PATH AMD_AGS_PATH
    AMD_FSR_FG AMD_ANTILAG2 AMD_RAY_DENOISER_VRS AMD_AGS_WAVE64 AMD_AGS_DEPTH_BOUNDS_SAM AMD_RGD_DIAGNOSTICS
    INTEL_XESS INTEL_XESS_MFG INTEL_XELL INTEL_IGCL_REBAR INTEL_WAVE_SIMD INTEL_VRS_TIER2 INTEL_DSTORAGE_XE
    AMD_X3D_PINNING AMD_AVX512 INTEL_HYBRID_ISOLATION CPU_BOOST_TIMER_LOCK
    XESS_PATH STREAMLINE_DIR MNK_BINDINGS OVERLAY_THEME XESS_FG MFG_UNLOCKER DLSS_PRESET
    DLSS_INT8 DLSS_INT8_DIR OWNED RT SUBRENDER_WORKERS LAZY_PIPELINES PERF_OVERLAY
    HIDE_PIPELINE_BANNER GAME_LANGUAGE ULTRAWIDE MODS_DIR NO_TEARING VSYNC ASYNC_COMPUTE
    ASYNC_PRIORITY DRS_AUTO_TUNING DIRECT_QUEUE_PSO SER
    NTC RTX_IO WORK_GRAPHS MEGA_GEOMETRY OMM_DMM FAST_CLEAR_DEPTH_BOUNDS VRS_TIER2
    DEEPDVC DEEPDVC_INTENSITY
    WEATHER_FIX RAIN_FIX DS_TRIGGERS DS_HAPTICS DS_TRIGGER_STRENGTH DS_LIGHTBAR MIP_BIAS
    KEPT_MIPS_MB DSTORAGE_CACHE_GB RESOLUTION DISPLAY_MODE HDR HDR_PAPER_WHITE FRAME_RATE UPSCALER
    UPSCALER_SCALE SHARPENING SHARPENER RR FRAME_GENERATION FRAME_GENERATOR REFLEX
    HANDHELD HANDHELD_PROFILE
    FRAME_WARP_MAX_DEG TEXTURE_DETAIL DEPTH_OF_FIELD FIRST_PERSON VIGNETTE AIM_VIGNETTE DARK_EDGES
    HEAT_HAZE DRAW_SCALE CROWD_DENSITY TRAFFIC_DENSITY PANEL_SCALE";

#[test]
fn every_action_removes_stale_managed_values_and_inherits_user_overrides() {
    isolated(
        |child, _| {
            // Seed the actual declarations so additions also differ from the golden map.
            for key in MANAGED_LARP_ENV_KEYS
                .iter()
                .copied()
                .chain(SETTINGS.iter().filter(|def| !def.f10_only()).filter_map(|def| def.env))
            {
                child.env(key, "stale");
            }
            child.env("larp_hdr", "mixed case");
            for key in [
                "PIPELINE_WORKERS",
                "RT_FAST_TRACE",
                "NO_MODS",
                "WARP",
                "D3D12_DRED",
                "DUALSENSE",
                "DS_SDL",
                "MOUSE_RAW_THREAD",
                "FUTURE_OVERRIDE",
            ] {
                child.env(format!("LARP_{key}"), "override");
            }
        },
        |root| {
            let mut config = fixture(root);
            for (kind, mode, translate, set) in [
                (Kind::Play, "full", false, play()),
                (Kind::Shaders, "full", false, basic()),
                (Kind::Shaders, "fast", false, basic()),
                (Kind::Shaders, "balanced", false, shared()),
                (Kind::Shaders, "full", true, basic()),
                (Kind::Shaders, "fast", true, basic()),
                (
                    Kind::Profile,
                    "full",
                    false,
                    Env::from([("LARP_LOG", "info"), ("NO_COLOR", "1")]),
                ),
            ] {
                config.launch.prepare_mode = mode.into();
                let mut expected: BTreeMap<_, _> = MANAGED
                    .split_whitespace()
                    .map(|key| (format!("LARP_{key}"), None))
                    .collect();
                if kind != Kind::Profile {
                    expected.insert("KOELSCH_WARM_CONTROL".into(), None);
                }
                expected.extend(
                    set.into_iter()
                        .map(|(key, value)| (key.to_owned(), Some(expand(root, value)))),
                );
                let mut child = prepare_command(&config, root, kind).unwrap();
                append_action_args(&mut child, &config, kind, translate);
                // Missing entries inherit, explicit None removes. Comparing both
                // catches accidental clearing of diagnostics even on Profile.
                let actual: BTreeMap<_, _> = child
                    .get_envs()
                    .map(|(key, value)| {
                        (
                            key.to_str().unwrap().to_ascii_uppercase(),
                            value.map(|v| v.to_str().unwrap().to_owned()),
                        )
                    })
                    .collect();
                assert_eq!(actual, expected, "{kind:?} {mode} translate={translate}");
            }
        },
    );
}

#[test]
fn process_status_and_batched_log_payloads() {
    let mut status = Status {
        kind: Kind::Shaders,
        active: true,
        message: "Preparing".into(),
        done: Some(1),
        total: Some(4),
        failed: false,
        cancelled: false,
        startup_error: None,
        crash: None,
    };
    assert_eq!(
        to_value(&status).unwrap(),
        json!({
            "kind": "shaders", "active": true, "message": "Preparing", "done": 1, "total": 4,
            "failed": false, "cancelled": false, "startupError": null, "crash": null
        })
    );
    status.kind = Kind::Play;
    status.active = false;
    status.message = "Failed".into();
    status.done = None;
    status.total = None;
    status.failed = true;
    for (error, wire) in [
        (StartupError::Agility, json!("agility")),
        (StartupError::EnhancedBarriers, json!("enhancedBarriers")),
        (StartupError::GameBuild, json!("gameBuild")),
        (
            StartupError::D3d12(0x80004005),
            json!({"d3d12": 2147500037_u32}),
        ),
    ] {
        status.startup_error = Some(error);
        assert_eq!(
            to_value(&status).unwrap(),
            json!({
                "kind": "play", "active": false, "message": "Failed", "done": null, "total": null,
                "failed": true, "cancelled": false, "startupError": wire, "crash": null
            })
        );
    }
    assert_eq!(to_value(Kind::Profile).unwrap(), "profile");
    let lines = [
        Line {
            source: "launcher",
            text: "Starting".into(),
        },
        Line {
            source: "stdout",
            text: "1/2".into(),
        },
        Line {
            source: "stderr",
            text: "warning".into(),
        },
    ];
    assert_eq!(
        to_value(&lines[..]).unwrap(),
        json!([
            {"source": "launcher", "text": "Starting"},
            {"source": "stdout", "text": "1/2"},
            {"source": "stderr", "text": "warning"}
        ])
    );
}

#[test]
fn handheld_play_and_prewarm_cap_workers_and_export_profile() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut config = fixture(root);
    config.launch.handheld_mode = true;
    config.launch.handheld_profile = "battery-saver".into();
    let child = action(&config, root, Kind::Play, false);
    let mut env = play();
    env.extend([
        ("LARP_HANDHELD", "1"),
        ("LARP_HANDHELD_PROFILE", "battery-saver"),
        ("LARP_PIPELINE_WORKERS", "2"),
    ]);
    assert_command(
        &child,
        root,
        &[
            "run",
            "@/game $ 雪/game_scarlett_master.exe",
            "--execute",
            "--console",
            "series-s",
            "--",
            "-skipToIIS",
        ],
        env,
    );

    let mut prewarm = config.clone();
    prewarm.prewarm_active = true;
    prewarm.prewarm_mode = "fast".into();
    let shader = action(&prewarm, root, Kind::Shaders, false);
    let args: Vec<_> = shader
        .get_args()
        .filter_map(|arg| arg.to_str())
        .collect();
    let jobs = args.iter().position(|arg| *arg == "--jobs").expect("--jobs");
    assert_eq!(args[jobs + 1], "2");
    let level = args.iter().position(|arg| *arg == "--level").expect("--level");
    assert_eq!(args[level + 1], "complete");
    for expected in ["essential", "complete", "complete-core"] {
        let mut selected = prewarm.clone();
        selected.prewarm_level = expected.into();
        let args: Vec<_> = action(&selected, root, Kind::Shaders, false)
            .get_args()
            .filter_map(|arg| arg.to_str().map(str::to_owned))
            .collect();
        let level = args.iter().position(|arg| arg == "--level").expect("--level");
        assert_eq!(args[level + 1], expected);
    }
    let env: BTreeMap<_, _> = shader
        .get_envs()
        .filter_map(|(key, value)| Some((key.to_str()?, value?.to_str()?)))
        .collect();
    assert_eq!(env.get("LARP_HANDHELD"), Some(&"1"));
    assert_eq!(env.get("LARP_HANDHELD_PROFILE"), Some(&"battery-saver"));
    assert_eq!(env.get("LARP_PIPELINE_WORKERS"), Some(&"2"));
}
