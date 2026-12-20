use super::*;
use config::GAME_EXE;
#[cfg(windows)]
use config::Paths;
use serde_json::{Value, json, to_value};
use std::{env, process::Command};

// Another test can fork while fs::copy still has the fixture open for writing.
// On Linux ETXTBSY lasts only until that unrelated child reaches exec. Retry
// just the failed spawn, never a test that actually started.
pub(crate) fn start_fixture<T>(mut start: impl FnMut() -> std::io::Result<T>) -> T {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match start() {
            Err(error) if cfg!(target_os = "linux")
                && error.kind() == std::io::ErrorKind::ExecutableFileBusy
                && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return result.unwrap(),
        }
    }
}

// Config discovery reads current_exe, cwd and environment. Run just this test
// beside fixture files so parallel tests never see a modified environment.
pub(crate) fn isolated(setup: impl FnOnce(&mut Command, &Path), check: impl FnOnce(&Path)) {
    const FIXTURE: &str = "VODKA_LAUNCHER_CONTRACT_FIXTURE";
    if let Some(root) = env::var_os(FIXTURE) {
        let root = PathBuf::from(root);
        assert_eq!(
            env::current_exe().unwrap(),
            root.join("install/launcher.exe")
        );
        check(&root);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir(root.join("install")).unwrap();
    fs::create_dir(root.join("work")).unwrap();
    let exe = root.join("install/launcher.exe");
    fs::copy(env::current_exe().unwrap(), &exe).unwrap();
    let mut child = Command::new(exe);
    child.current_dir(root.join("work")).env(FIXTURE, root);
    for (key, _) in env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("LARP_") || name.starts_with("KOELSCH_") {
            child.env_remove(key);
        }
    }
    setup(&mut child, root);
    child.args(["--exact", std::thread::current().name().unwrap()]);
    let output = start_fixture(|| child.output());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[cfg(windows)]
fn empty_config_has_the_windows_wire_defaults() {
    let defaults: serde_json::Value = serde_json::from_str(
        r#"{
        "activeProfile": "Default", "profiles": {},
        "language": "auto",
        "rememberWindowState": true,
        "theme": {"preset": "ember", "colors": {}},
        "library": [],
        "prewarmLevel": "complete", "prewarmAuto": false, "prewarmMode": "quiet",
        "handheldChosen": false, "cpuDefaultsApplied": false,
        "paths": {
            "gameDir": "", "larpExe": "", "dataDir": "", "cacheDir": "",
            "bindings": "", "shaderReplace": "", "modsDir": ""
        },
        "launch": {
            "console": "series-s", "resolution": "default", "skipIntro": true,
            "streamBudget": null, "cardBudget": null, "keptMipsMb": null,
            "ultimateEdition": false, "viceCityPack": false,
            "dlssPreset": "default", "dlssInt8": "off", "rt": "hardware", "mipBias": null,
            "subrenderWorkers": 0, "lazyPipelines": false, "prepareMode": "full",
            "perfOverlay": false, "hidePipelineBanner": false, "autoMinimize": true,
            "gameLanguage": "auto", "ultrawide": false, "disableNativeMods": false,
            "allowTearing": true, "vsync": false, "asyncCompute": true,
            "weatherFix": false, "rainFix": false, "gpuCrashDiagnostics": false,
            "dsInput": "auto", "dsTriggers": true, "dsTriggerStrength": "strong",
            "dsLightbar": "dynamic", "dsHaptics": true, "dstorageCacheGb": null,
            "useMfgUnlocker": true, "mfgUnlocker": "",
            "nvidiaNtc": false, "nvidiaRtxIo": false,
            "nvidiaRebarHeapTuning": false,
            "nvidiaWorkGraphs": false, "nvidiaMegaGeometry": false,
            "nvidiaOmmDmm": false, "nvidiaSer": false,
            "nvidiaDirectQueuePso": false, "nvidiaDrsAutoTuning": false,
            "nvidiaFastClearDepthBounds": false, "nvidiaAsyncPriority": false,
            "nvidiaVirtualMemoryAliasing": false, "nvidiaVrsTier2": false,
            "nvidiaAftermathDiagnostics": false,
            "nvidiaDeepDvc": false, "nvidiaDeepDvcIntensity": 50,
            "amdFsrFrameGen": false, "amdAntiLag2": false,
            "amdRayDenoiserVrs": false, "amdAgsWave64": false,
            "amdAgsDepthBoundsSam": false, "amdRgdCrashDiagnostics": false,
            "intelXessAiUpscaling": false, "intelXessMultiFrameGeneration": false,
            "intelXeLowLatency": false, "intelIgclRebarOptimization": false,
            "intelXeWaveSimdScheduling": false, "intelVrsTier2ExecuteIndirect": false,
            "intelDstorageXeDecompression": false,
            "amdX3dPinning": false, "amdZenAvx512": false,
            "intelHybridIsolation": false, "cpuBoostTimerLock": true,
            "handheldMode": false, "handheldProfile": "balanced"
        }
    }"#,
    )
    .unwrap();
    assert_eq!(to_value(Config::default()).unwrap(), defaults);
    assert_eq!(
        to_value(serde_json::from_str::<Config>("{}").unwrap()).unwrap(),
        defaults
    );
}

#[test]
fn amd_toggles_round_trip_through_config() {
    let mut config = Config::default();
    config.launch.amd_fsr_frame_gen = true;
    config.launch.amd_antilag2 = true;
    config.launch.amd_ray_denoiser_vrs = true;
    config.launch.amd_ags_wave64 = true;
    config.launch.amd_ags_depth_bounds_sam = true;
    config.launch.amd_rgd_crash_diagnostics = true;
    let saved = to_value(&config).unwrap();
    for key in [
        "amdFsrFrameGen",
        "amdAntiLag2",
        "amdRayDenoiserVrs",
        "amdAgsWave64",
        "amdAgsDepthBoundsSam",
        "amdRgdCrashDiagnostics",
    ] {
        assert_eq!(saved["launch"][key], true, "{key}");
    }
    let loaded: Config = serde_json::from_value(saved).unwrap();
    assert_eq!(loaded, config);
}

#[test]
fn intel_toggles_round_trip_through_config() {
    let mut config = Config::default();
    config.launch.intel_xess_ai_upscaling = true;
    config.launch.intel_xess_multi_frame_generation = true;
    config.launch.intel_xe_low_latency = true;
    config.launch.intel_igcl_rebar_optimization = true;
    config.launch.intel_xe_wave_simd_scheduling = true;
    config.launch.intel_vrs_tier2_execute_indirect = true;
    config.launch.intel_dstorage_xe_decompression = true;
    let saved = to_value(&config).unwrap();
    for key in [
        "intelXessAiUpscaling", "intelXessMultiFrameGeneration", "intelXeLowLatency",
        "intelIgclRebarOptimization", "intelXeWaveSimdScheduling",
        "intelVrsTier2ExecuteIndirect", "intelDstorageXeDecompression",
    ] {
        assert_eq!(saved["launch"][key], true, "{key}");
    }
    let loaded: Config = serde_json::from_value(saved).unwrap();
    assert_eq!(loaded, config);
    let mut cleared = config.clone();
    cleared.launch.clear_intel();
    assert!(!cleared.launch.intel_xess_ai_upscaling);
    assert!(!cleared.launch.intel_dstorage_xe_decompression);
}

#[test]
fn nvidia_toggles_round_trip_through_config() {
    let mut config = Config::default();
    config.launch.nvidia_ntc = true;
    config.launch.nvidia_rtx_io = true;
    config.launch.nvidia_rebar_heap_tuning = true;
    config.launch.nvidia_work_graphs = true;
    config.launch.nvidia_mega_geometry = true;
    config.launch.nvidia_omm_dmm = true;
    config.launch.nvidia_ser = true;
    config.launch.nvidia_direct_queue_pso = true;
    config.launch.nvidia_drs_auto_tuning = true;
    config.launch.nvidia_fast_clear_depth_bounds = true;
    config.launch.nvidia_async_priority = true;
    config.launch.nvidia_virtual_memory_aliasing = true;
    config.launch.nvidia_vrs_tier2 = true;
    config.launch.nvidia_aftermath_diagnostics = true;
    config.launch.nvidia_deep_dvc = true;
    config.launch.nvidia_deep_dvc_intensity = 80;
    let saved = to_value(&config).unwrap();
    for key in [
        "nvidiaNtc",
        "nvidiaRtxIo",
        "nvidiaRebarHeapTuning",
        "nvidiaWorkGraphs",
        "nvidiaMegaGeometry",
        "nvidiaOmmDmm",
        "nvidiaSer",
        "nvidiaDirectQueuePso",
        "nvidiaDrsAutoTuning",
        "nvidiaFastClearDepthBounds",
        "nvidiaAsyncPriority",
        "nvidiaVirtualMemoryAliasing",
        "nvidiaVrsTier2",
        "nvidiaAftermathDiagnostics",
        "nvidiaDeepDvc",
    ] {
        assert_eq!(saved["launch"][key], true, "{key}");
    }
    assert_eq!(saved["launch"]["nvidiaDeepDvcIntensity"], 80);
    let loaded: Config = serde_json::from_value(saved).unwrap();
    assert_eq!(loaded, config);
}

#[test]
fn vendor_toggles_console_profiles_and_ps5_pro_detail_persist_on_disk() {
    let model_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/vram-model.json");
    let model_before = fs::read(&model_path).unwrap();
    let root = tempfile::tempdir().unwrap();
    let base = root.path();
    let mut config = Config::default();
    config.launch.amd_fsr_frame_gen = true;
    config.launch.amd_antilag2 = true;
    config.launch.amd_ray_denoiser_vrs = true;
    config.launch.amd_ags_wave64 = true;
    config.launch.amd_ags_depth_bounds_sam = true;
    config.launch.amd_rgd_crash_diagnostics = true;
    config.launch.nvidia_ntc = true;
    config.launch.nvidia_rtx_io = true;
    config.launch.nvidia_rebar_heap_tuning = true;
    config.launch.nvidia_work_graphs = true;
    config.launch.nvidia_mega_geometry = true;
    config.launch.nvidia_omm_dmm = true;
    config.launch.nvidia_ser = true;
    config.launch.nvidia_direct_queue_pso = true;
    config.launch.nvidia_drs_auto_tuning = true;
    config.launch.nvidia_fast_clear_depth_bounds = true;
    config.launch.nvidia_async_priority = true;
    config.launch.nvidia_virtual_memory_aliasing = true;
    config.launch.nvidia_vrs_tier2 = true;
    config.launch.nvidia_aftermath_diagnostics = true;
    config.launch.nvidia_deep_dvc = true;
    config.launch.nvidia_deep_dvc_intensity = 65;
    config.launch.console = "series-x".into();
    config.save(base).unwrap();
    let reloaded = Config::load(base).unwrap();
    assert_eq!(reloaded.launch, config.launch);
    assert_eq!(reloaded.paths, config.paths);
    assert_eq!(reloaded.library, config.library);
    let json: Value = serde_json::from_str(&fs::read_to_string(base.join("launcher-config.json")).unwrap()).unwrap();
    assert_eq!(json["launch"]["console"], "series-x");
    assert_eq!(json["launch"]["nvidiaRtxIo"], true);
    assert_eq!(json["launch"]["amdRgdCrashDiagnostics"], true);

    config.launch.console = "series-s".into();
    config.save(base).unwrap();
    assert_eq!(Config::load(base).unwrap().launch.console, "series-s");

    // PS5 Pro uses the Series X config slot plus proDetail overrides saved in settings.ini.
    config.launch.console = "series-x".into();
    config.save(base).unwrap();
    let data = base.join("data");
    let changes: settings::Values = [
        ("bvh_quality", "ultra"),
        ("rt_directional_shadows", "low"),
        ("tree_tessellation_enabled", "off"),
        ("vehicle_max_texture_quality", "ultra"),
        ("ray_reconstruction", "on"),
        ("reflex", "boost"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    let saved_ini = settings::save(&data, &changes).unwrap();
    let reloaded_ini = settings::load(&data).unwrap();
    assert_eq!(reloaded_ini, saved_ini);
    for (key, value) in changes {
        assert_eq!(reloaded_ini.get(&key).map(String::as_str), Some(value.as_str()), "{key}");
    }
    // Saving defaults again keeps the custom profile untouched and never writes vram-model.json.
    assert_eq!(settings::save(&data, &settings::Values::new()).unwrap(), saved_ini);
    assert_eq!(fs::read(&model_path).unwrap(), model_before, "vram-model.json changed");
    assert!(!base.join("vram-model.json").exists());
}

#[cfg(windows)]
#[test]
fn initial_paths_distinguish_working_directory_portable_and_base() {
    isolated(
        |_, _| {},
        |root| {
            let base = root.join("app config");
            let install = root.join("install");
            let game = root.join("work");
            let initial = || Config::load(&base).unwrap().paths;
            assert_eq!(
                initial(),
                Paths {
                    data_dir: base.join("data"),
                    cache_dir: base.join("cache"),
                    ..Paths::default()
                }
            );

            fs::write(install.join("vodka-portable.txt"), "").unwrap();
            assert!(portable_directory(&install));
            assert!(!use_legacy_directory(&install, false));
            fs::create_dir(install.join("cache")).unwrap();
            fs::create_dir(install.join("data")).unwrap();
            fs::write(install.join("koelsch.exe"), "").unwrap();
            fs::write(install.join(GAME_EXE), "").unwrap();
            assert_eq!(initial().game_dir, install);
            assert_eq!(initial().data_dir, install.join("data"));

            fs::write(game.join(GAME_EXE), "").unwrap();
            fs::write(game.join("bindings.ini"), "").unwrap();
            fs::write(game.join("koelsch.exe"), "").unwrap();
            fs::create_dir(game.join("data")).unwrap();
            fs::create_dir(game.join("cache")).unwrap();
            assert_eq!(
                initial(),
                Paths {
                    game_dir: game.clone(),
                    larp_exe: install.join("koelsch.exe"),
                    bindings: game.join("bindings.ini"),
                    data_dir: install.join("data"),
                    cache_dir: install.join("cache"),
                    ..Paths::default()
                }
            );
            assert!(!base.exists());
        },
    );
}

#[cfg(windows)]
#[test]
fn initial_environment_beats_discovery_but_saved_paths_win_on_reload() {
    isolated(
        |child, root| {
            for (key, dir) in [
                ("LARP_GAME_DIR", "game"),
                ("LARP_DATA_DIR", "profile"),
                ("LARP_CACHE_DIR", "warm cache"),
                ("LARP_MNK_BINDINGS", "keys.ini"),
                ("LARP_SHADER_REPLACE", "pack"),
            ] {
                child.env(key, root.join(dir));
            }
        },
        |root| {
            let base = root.join("install");
            fs::create_dir_all(root.join("game/bin")).unwrap();
            fs::write(root.join("game/bin/larp.exe"), "").unwrap();
            fs::write(root.join("work").join(GAME_EXE), "").unwrap();
            fs::create_dir(base.join("cache")).unwrap();
            fs::create_dir(root.join("game/data")).unwrap();
            let mut config = Config::load(&base).unwrap();
            assert_eq!(
                config.paths,
                Paths {
                    game_dir: root.join("game"),
                    larp_exe: root.join("game/bin/larp.exe"),
                    data_dir: root.join("profile"),
                    cache_dir: root.join("warm cache"),
                    bindings: root.join("keys.ini"),
                    shader_replace: root.join("pack"),
                    ..Paths::default()
                }
            );
            config.paths.data_dir = root.join("saved");
            config.paths.cache_dir = root.join("saved cache");
            config.save(&base).unwrap();
            assert!(portable_directory(&base));
            assert!(use_legacy_directory(&base, false));
            assert_eq!(Config::load(&base).unwrap(), config);
        },
    );
}

#[test]
#[cfg(windows)]
fn migration_prefers_koelsch_and_keeps_legacy_sibling_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("launcher-config.json");
    let old = root.join("old");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("vodka.exe"), "").unwrap();
    fs::write(root.join("vodka.exe"), "").unwrap();
    let mut paths = Paths {
        larp_exe: old.join("LARP.EXE"),
        ..Paths::default()
    };
    assert!(config::migrate_core_exe(&mut paths, Some(root)));
    assert_eq!(paths.larp_exe, old.join("vodka.exe"));
    assert!(!config::migrate_core_exe(&mut paths, Some(root)));
    paths.larp_exe = old.join("missing.exe");
    assert!(config::migrate_core_exe(&mut paths, Some(root)));
    assert_eq!(paths.larp_exe, root.join("vodka.exe"));
    fs::write(root.join("koelsch.exe"), "").unwrap();
    paths.larp_exe = old.join("missing.exe");
    assert!(config::migrate_core_exe(&mut paths, Some(root)));
    assert_eq!(paths.larp_exe, root.join("koelsch.exe"));
    paths.larp_exe = root.join("vodka.exe");
    assert!(config::migrate_core_exe(&mut paths, Some(root)));
    assert_eq!(paths.larp_exe, root.join("koelsch.exe"));
    paths.larp_exe = old.join("vodka.exe");
    assert!(config::migrate_core_exe(&mut paths, Some(root)));
    assert_eq!(paths.larp_exe, root.join("koelsch.exe"));
    paths.larp_exe = old.join("larp.exe");
    assert!(config::migrate_core_exe(&mut paths, Some(root)));
    assert_eq!(paths.larp_exe, root.join("koelsch.exe"));

    for (workers, clamped) in [(0, 0), (1, 5), (5, 5), (6, 6), (7, 7), (8, 8), (99, 8)] {
        fs::write(
            &file,
            json!({
                "language": "unsupported", "paths": {"larpExe": old.join("larp.exe")},
                "launch": {"subrenderWorkers": workers, "rt": "off", "gameLanguage": "unknown",
                           "dsPreferNative": true, "console": "series-x"}
            })
            .to_string(),
        )
        .unwrap();
        let loaded = Config::load(root).unwrap();
        assert_eq!(loaded.paths.larp_exe, old.join("vodka.exe"));
        assert_eq!(loaded.language, "auto");
        assert_eq!(loaded.launch.game_language, "auto");
        assert_eq!(loaded.launch.rt, "hardware");
        assert_eq!(loaded.launch.console, "series-x");
        assert_eq!(loaded.launch.ds_input, config::PlayStationInput::Native);
        assert_eq!(loaded.launch.subrender_workers, clamped);
        loaded.validate().unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved, to_value(loaded).unwrap());
    }
}

#[test]
fn unknown_json_survives_a_clean_read_but_is_dropped_on_rewrite() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("launcher-config.json");
    let exe = root.join("custom.exe");
    fs::write(&exe, "").unwrap();
    let mut input = json!({
        "future": {"value": 1}, "launch": {"future": 2},
        "paths": {"larpExe": exe, "future": 3}, "theme": {"future": 4}
    });
    let original = input.to_string();
    fs::write(&file, &original).unwrap();
    let config = Config::load(root).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    // Both ordinary saves and migrations rewrite only fields known to Config.
    config.save(root).unwrap();
    let saved = fs::read(&file).unwrap();
    let json: Value = serde_json::from_slice(&saved).unwrap();
    for object in [&json, &json["launch"], &json["paths"], &json["theme"]] {
        assert!(object.get("future").is_none());
    }
    input["launch"]["rt"] = json!("off");
    fs::write(&file, input.to_string()).unwrap();
    assert_eq!(Config::load(root).unwrap(), config);
    assert_eq!(fs::read(&file).unwrap(), saved);
}

#[test]
fn malformed_json_bootstraps_with_a_notice_without_rewriting_the_file() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("launcher-config.json");
    fs::write(&file, "{").unwrap();
    let bootstrap = load_bootstrap(&Launcher::new(temp.path().to_owned())).unwrap();
    assert_eq!(bootstrap.config_path, file);
    assert!(bootstrap.notice.unwrap().contains("launcher-config.json"));
    assert_eq!(fs::read(&file).unwrap(), b"{");
}

#[test]
fn path_picker_contract_validates_type_extension_and_writable_ancestors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for name in [
        GAME_EXE,
        "custom.EXE",
        "larp-launcher.exe",
        "koelsch-launcher.exe",
        "vodka-launcher.exe",
        "file.INI",
        "file.DLL",
    ] {
        fs::write(root.join(name), "").unwrap();
    }
    for (key, optional, valid, invalid) in [
        ("gameDir", false, root.to_owned(), root.join("missing")),
        (
            "larpExe",
            false,
            root.join("custom.EXE"),
            root.join(GAME_EXE),
        ),
        (
            "cacheDir",
            false,
            root.join("new/cache"),
            root.join("file.INI"),
        ),
        (
            "dataDir",
            false,
            root.join("new/data"),
            root.join("file.DLL/child"),
        ),
        (
            "bindings",
            true,
            root.join("file.INI"),
            root.join("file.DLL"),
        ),
        (
            "mfgUnlocker",
            true,
            root.join("file.DLL"),
            root.join("file.INI"),
        ),
        ("modsDir", true, root.to_owned(), root.join("missing")),
        (
            "shaderReplace",
            true,
            root.to_owned(),
            root.join("file.INI"),
        ),
    ] {
        assert_eq!(
            check_path(key.into(), PathBuf::new()).is_ok(),
            optional,
            "{key}"
        );
        assert!(check_path(key.into(), "relative".into()).is_err(), "{key}");
        // Linux can only use the runtime verified beside this launcher.
        #[cfg(target_os = "linux")]
        if key == "larpExe" {
            assert!(check_path(key.into(), valid).is_err());
            assert!(check_path(key.into(), invalid).is_err());
            continue;
        }
        assert!(check_path(key.into(), valid).is_ok(), "{key}");
        assert!(check_path(key.into(), invalid).is_err(), "{key}");
    }
    for name in [
        "larp-launcher.exe",
        "koelsch-launcher.exe",
        "vodka-launcher.exe",
        "file.INI",
        "missing.exe",
    ] {
        assert!(validate_path("larpExe", &root.join(name)).is_err());
    }
    assert!(validate_path("unknown", root).is_err());
    assert!(!root.join("new").exists());
    fs::write(root.join("7952987A"), "").unwrap();
    assert!(validate_path("dataDir", root).is_err());
    fs::write(root.join(".larp-root"), "").unwrap();
    for key in ["cacheDir", "dataDir"] {
        assert!(validate_path(key, &root.join("new")).is_err());
    }
}

#[test]
fn saved_config_paths_are_validated() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let mut config = Config::default();
    assert!(config.validate_paths().is_ok());
    config.paths.cache_dir = dir.join("cache");
    config.paths.data_dir = dir.join("data");
    assert!(config.validate_paths().is_ok());
    config.paths.game_dir = dir.join("missing");
    assert!(config.validate_paths().is_err());
    config.paths.game_dir = PathBuf::new();
    config.paths.bindings = dir.join("bindings.ini");
    assert!(config.validate_paths().is_err());
    fs::write(dir.join("bindings.ini"), "").unwrap();
    assert!(config.validate_paths().is_ok());
    config.paths.bindings = PathBuf::new();
    config.launch.mfg_unlocker = dir.join("missing.dll");
    config.launch.use_mfg_unlocker = false;
    assert!(config.validate_paths().is_ok());
    config.launch.use_mfg_unlocker = true;
    assert!(config.validate_paths().is_err());
    fs::write(dir.join("missing.dll"), "").unwrap();
    assert!(config.validate_paths().is_ok());
}

#[test]
fn update_progress_payload() {
    for total in [None, Some(8_000_000_000_u64)] {
        let progress = updater::UpdateProgress {
            stage: "download".into(),
            message: "Downloading".into(),
            bytes: 5_000_000_000,
            total,
        };
        assert_eq!(
            to_value(progress).unwrap(),
            json!({
                "stage": "download", "message": "Downloading", "bytes": 5_000_000_000_u64, "total": total
            })
        );
    }
}
