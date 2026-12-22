#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bindings;
mod budget;
mod config;
mod home;
mod cpu;
mod diagnostics;
mod first_run;
mod hardware;
mod instance;
mod library;
mod mods;
mod pcsetup;
mod platform;
mod process;
mod profiles;
mod quick_play;
mod runtimes;
mod save_import;
mod settings;
mod shortcut;
mod titles;
mod updater;
mod window_state;

#[cfg(test)]
mod tests_contract;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use anyhow::{Context, Result, ensure};
use config::{Config, LaunchOptions, validate_path};
use serde::Serialize;
use settings::Values;
use tauri::{AppHandle, Manager, State, WindowEvent, async_runtime};

#[derive(Clone)]
struct Launcher {
    base: PathBuf,
    operations: Arc<Mutex<()>>,
    pc_checks: Arc<Mutex<()>>,
    settings_io: Arc<Mutex<bool>>,
    session: Arc<Mutex<quick_play::Session>>,
    runner: process::Runner,
}

impl Launcher {
    fn new(base: PathBuf) -> Self {
        Self {
            base,
            operations: Arc::default(),
            pc_checks: Arc::default(),
            settings_io: Arc::default(),
            session: Arc::default(),
            runner: process::Runner::default(),
        }
    }
}

type Reply<T> = std::result::Result<T, String>;

fn reply<T>(result: Result<T>) -> Reply<T> {
    result.map_err(|error| format!("{error:#}"))
}

/// Auto CPU defaults for this machine. They form the Default profile baseline
/// for the machine-local CPU toggles, so first-run defaults never fork it.
fn pc_default_launch() -> LaunchOptions {
    let cpu = cpu::cpu_info();
    let mut launch = LaunchOptions::default();
    launch.amd_x3d_pinning = cpu.vendor == "amd" && cpu.zen.unwrap_or(0) >= 3;
    launch.amd_zen_avx512 = cpu.vendor == "amd" && cpu.avx512;
    launch.intel_hybrid_isolation = cpu.vendor == "intel" && cpu.hybrid;
    launch
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    platform: platform::Capabilities,
    first_run: bool,
    app_version: String,
    system_language: Option<String>,
    config: Config,
    config_path: PathBuf,
    default_launch: LaunchOptions,
    single_key_actions: &'static [&'static str],
    definitions: Vec<settings::Definition>,
    notice: Option<String>,
    startup_status: Option<serde_json::Value>,
    cache_counts: home::ScanCounts,
}

#[tauri::command]
async fn bootstrap(state: State<'_, Launcher>) -> Reply<Bootstrap> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || load_bootstrap(&state))
        .await
        .map_err(|error| error.to_string())?
}

fn load_bootstrap(state: &Launcher) -> Reply<Bootstrap> {
    load_when_available(state, || {})
}

fn load_when_available(state: &Launcher, waiting: impl FnOnce()) -> Reply<Bootstrap> {
    // A reload during an update must not persist migrations. If the update
    // fails, resume bootstrap after rollback instead of leaving an unwired UI.
    let _settings = match settings_write(&state.settings_io) {
        Ok(guard) => guard,
        Err(_) => {
            waiting();
            let _operation = state.operations.lock().unwrap();
            settings_write(&state.settings_io)?
        }
    };
    let config_path = state.base.join("launcher-config.json");
    let first_run = first_run::no_config(&config_path);
    let (config, notice) = match Config::load(&state.base) {
        Ok(config) => (config, None),
        Err(error) => (Config::initial(&state.base), Some(format!("{error:#}"))),
    };
    let cache_counts = home::cache_counts(&config.paths.cache_dir);
    Ok(Bootstrap {
        platform: platform::capabilities(&state.base, &config),
        first_run: first_run && notice.is_none(),
        app_version: updater::CURRENT_VERSION.to_owned(),
        system_language: config::system_language(),
        config,
        config_path,
        default_launch: pc_default_launch(),
        single_key_actions: bindings::SINGLE_KEY_ACTIONS,
        definitions: settings::definitions(),
        notice,
        startup_status: state.session.lock().unwrap().take_status(),
        cache_counts,
    })
}

#[tauri::command]
async fn hardware_info(config: Option<Config>) -> Reply<hardware::Hardware> {
    async_runtime::spawn_blocking(move || match config {
        Some(config) => hardware::for_config(&config),
        None => hardware::detect(),
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn check_path(key: String, path: PathBuf) -> Reply<()> {
    reply(platform::check_path(&key, &path))
}

// The mutex serializes saves. A transition to frozen waits for the last
// writer, then releases the mutex so a late IPC cannot block the UI thread
// (including CloseRequested) during a download.
fn settings_write(io: &Mutex<bool>) -> Reply<MutexGuard<'_, bool>> {
    let frozen = io.lock().unwrap();
    if *frozen {
        return Err("An update is in progress".into());
    }
    Ok(frozen)
}

// Adapted from pLexiiCoGrapher's skuza-oss/vodka#1394. Always take operations
// first. While it is held, no update can freeze the launcher, so operations
// that don't touch settings can release the second guard immediately.
fn begin_operation<'a>(
    state: &'a Launcher,
    busy: &str,
) -> Reply<(MutexGuard<'a, ()>, MutexGuard<'a, bool>)> {
    let operation = state.operations.try_lock().map_err(|_| busy.to_owned())?;
    let settings = settings_write(&state.settings_io)?;
    Ok((operation, settings))
}

fn freeze_for_update<T>(state: &Launcher, update: impl FnOnce() -> Result<T>) -> Result<T> {
    let (_operation, mut frozen) =
        begin_operation(state, "Another installation or update is already in progress")
            .map_err(anyhow::Error::msg)?;
    ensure!(!state.runner.busy(), "Stop KOELSCH before installing an update");
    // A PC probe may be waiting on the NVIDIA driver. Never freeze editing
    // behind it. New probes must pass the settings gate after taking this lock.
    let checks = state.pc_checks.try_lock()
        .map_err(|_| anyhow::anyhow!("Checking your PC…"))?;
    *frozen = true;
    drop(checks);
    drop(frozen);
    let result = update();
    // On success the replacement process owns settings from now on.
    if result.is_err() {
        *state.settings_io.lock().unwrap() = false;
    }
    result
}

#[test]
fn updater_rejects_a_busy_pc_probe_without_freezing_settings() {
    let state = Launcher::new(PathBuf::new());
    guarded_pc_checks(&state, || {
        let update = freeze_for_update(&state, || -> Result<()> { panic!("overlapped probe") });
        assert_eq!(update.unwrap_err().to_string(), "Checking your PC…");
        assert!(settings_write(&state.settings_io).is_ok());
    }).unwrap();
    freeze_for_update(&state, || Ok(())).unwrap();
}

#[test]
fn updater_webview_reload_can_bootstrap_after_a_failed_install() {
    let temp = tempfile::tempdir().unwrap();
    let state = Launcher::new(temp.path().to_owned());
    let replacement = state.clone();
    let mut reloaded = None;
    let failure = freeze_for_update(&state, || -> Result<()> {
        let (notify, pending) = std::sync::mpsc::channel();
        reloaded = Some(std::thread::spawn(move || {
            load_when_available(&replacement, || notify.send(()).unwrap())
        }));
        pending.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        anyhow::bail!("failed to restart")
    });
    assert_eq!(failure.unwrap_err().to_string(), "failed to restart");
    let boot = reloaded.unwrap().join().unwrap().unwrap();
    assert_eq!(boot.config_path, state.base.join("launcher-config.json"));
}

#[test]
fn updater_drains_saves_rejects_late_writes_and_reopens_only_on_failure() {
    let state = Launcher::new(PathBuf::new());
    let writer = settings_write(&state.settings_io).unwrap();
    std::thread::scope(|scope| {
        let child = scope.spawn(|| {
            freeze_for_update(&state, || -> Result<()> {
                assert!(state.operations.try_lock().is_err());
                assert!(*state.settings_io.try_lock().unwrap());
                assert!(settings_write(&state.settings_io).is_err());
                anyhow::bail!("simulated update failure")
            })
        });
        assert!(!child.is_finished());
        drop(writer);
        assert_eq!(
            child.join().unwrap().unwrap_err().to_string(),
            "simulated update failure"
        );
    });
    assert!(settings_write(&state.settings_io).is_ok());
    assert!(change_mod(&state, || Ok(())).is_ok());
    guarded_pc_checks(&state, || {
        assert!(state.operations.try_lock().is_ok());
        assert!(state.settings_io.try_lock().is_ok());
    })
    .unwrap();
    freeze_for_update(&state, || Ok(())).unwrap();
    assert!(settings_write(&state.settings_io).is_err());
}

#[test]
fn updater_success_rejects_late_operations_and_cannot_be_thawed_by_a_retry() {
    let temp = tempfile::tempdir().unwrap();
    let state = Launcher::new(temp.path().to_owned());
    let path = state.base.join("launcher-config.json");
    let original = br#"{"language":"obsolete"}"#;
    fs::write(&path, original).unwrap();

    freeze_for_update(&state, || Ok(())).unwrap();
    let frozen = "An update is in progress";
    let retry = freeze_for_update(&state, || -> Result<()> { panic!("ran a second update") });
    assert_eq!(retry.unwrap_err().to_string(), frozen);
    assert_eq!(load_bootstrap(&state).err().as_deref(), Some(frozen));
    assert_eq!(fs::read(path).unwrap().as_slice(), original);
    let change = change_mod(&state, || -> Result<()> { panic!("changed mods") });
    assert_eq!(change.unwrap_err(), frozen);
    assert_eq!(guarded_pc_checks(&state, || ()).unwrap_err(), frozen);
    let install = runtime_operation(&state, &state.base.join("koelsch.exe"), |_| panic!("installed"));
    assert_eq!(install.err().unwrap().to_string(), frozen);
    assert!(*state.settings_io.try_lock().unwrap());
    assert!(state.operations.try_lock().is_ok());
}

#[test]
fn updater_runtime_install_keeps_operations_exclusive_and_settings_available() {
    let temp = tempfile::tempdir().unwrap();
    let state = Launcher::new(temp.path().to_owned());
    let exe = state.base.join("koelsch.exe");
    fs::write(&exe, b"fixture").unwrap();
    runtime_operation(&state, &exe, |_| {
        assert!(!*state.settings_io.try_lock().unwrap());
        assert!(state.operations.try_lock().is_err());
        let update = freeze_for_update(&state, || -> Result<()> { panic!("overlapped install") });
        assert_eq!(
            update.unwrap_err().to_string(),
            "Another installation or update is already in progress"
        );
        Ok(())
    })
    .unwrap();
    freeze_for_update(&state, || Ok(())).unwrap();
}

#[tauri::command]
fn save_config(
    state: State<'_, Launcher>,
    memory: State<'_, window_state::Memory>,
    mut config: Config,
) -> Reply<Config> {
    let _lock = settings_write(&state.settings_io)?;
    config.sync_library();
    reply(
        platform::ready(&state.base)
            .and_then(|_| config.validate_paths())
            .and_then(|_| config.save(&state.base)),
    )?;
    memory.set_enabled(config.remember_window_state);
    Ok(config)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryAdded {
    config: Config,
    added: bool,
}

// Library edits save immediately and are serialized with Play, updates and
// installs. Game files are never touched: removing a copy only forgets it.
fn library_change(
    state: &Launcher,
    mut config: Config,
    change: impl FnOnce(&mut Config) -> Result<()>,
) -> Reply<Config> {
    let (_operation, _settings) = begin_operation(state, "Another launcher operation is in progress")?;
    if state.runner.busy() {
        return Err("Stop the game before changing game copies.".into());
    }
    reply(platform::ready(&state.base))?;
    reply(change(&mut config))?;
    config.sync_library();
    reply(config.save(&state.base))?;
    Ok(config)
}

#[tauri::command]
fn library_add(state: State<'_, Launcher>, config: Config, path: PathBuf) -> Reply<LibraryAdded> {
    let mut added = false;
    let config = library_change(&state, config, |config| {
        added = library::add(config, &path)?;
        Ok(())
    })?;
    Ok(LibraryAdded { config, added })
}

#[tauri::command]
fn library_select(state: State<'_, Launcher>, config: Config, path: PathBuf) -> Reply<Config> {
    library_change(&state, config, |config| library::select(config, &path))
}

#[tauri::command]
fn library_rename(state: State<'_, Launcher>, config: Config, path: PathBuf, title: String) -> Reply<Config> {
    library_change(&state, config, |config| library::rename(config, &path, &title))
}

#[tauri::command]
fn library_remove(state: State<'_, Launcher>, config: Config, path: PathBuf) -> Reply<Config> {
    library_change(&state, config, |config| library::remove(config, &path))
}

#[tauri::command]
fn library_add_root(
    state: State<'_, Launcher>,
    config: Config,
    path: PathBuf,
) -> Reply<LibraryAdded> {
    let mut added = false;
    let config = library_change(&state, config, |config| {
        added = library::add_root(config, &path)?;
        Ok(())
    })?;
    Ok(LibraryAdded { config, added })
}

#[tauri::command]
fn library_remove_root(
    state: State<'_, Launcher>,
    config: Config,
    path: PathBuf,
) -> Reply<Config> {
    library_change(&state, config, |config| library::remove_root(config, &path))
}

#[tauri::command]
fn library_scan_roots(state: State<'_, Launcher>, config: Config) -> Reply<Config> {
    library_change(&state, config, |config| {
        library::scan_roots(config);
        Ok(())
    })
}

#[tauri::command]
fn library_art(path: PathBuf) -> Reply<library::LibraryArt> {
    Ok(library::art(&path))
}

#[tauri::command]
fn library_art_image(path: PathBuf, kind: String) -> Reply<tauri::ipc::Response> {
    let (bytes, _) = reply(library::art_image(&path, &kind))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
fn open_library_folder(config: Config, path: PathBuf) -> Reply<()> {
    reply((|| {
        let folder = library::open_target(&config, &path)?;
        open_directory(&folder)
    })())
}

/// True when the cache has a pipeline manifest that Full prewarm can replay.
fn pipeline_manifest_available(cache_dir: &Path) -> bool {
    let dir = cache_dir.join("pipelines");
    let created = dir.join("created-pipelines.bin");
    if fs::metadata(&created).is_ok_and(|meta| meta.is_file() && meta.len() > 8) {
        return true;
    }
    fs::read_dir(&dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("warm-manifest-v2-")
                && name.ends_with(".bin")
                && entry.metadata().is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        })
    })
}

/// Prewarm one library copy without changing the active copy. The runner
/// emits the usual shader preparation progress and result events. Returns the
/// preparation mode that actually ran (balanced when Full falls back to Quick).
#[tauri::command]
fn prewarm_start(
    app: AppHandle,
    state: State<'_, Launcher>,
    config: Config,
    path: PathBuf,
    changes: Values,
) -> Reply<String> {
    guarded_start_with(&state, Some(config), |mut config| {
        let Some(copy) = config
            .library
            .iter()
            .find(|copy| library::same_path(&copy.path, &path))
            .cloned()
        else {
            return Err("That copy is not in the library.".into());
        };
        config.paths.game_dir = copy.path.clone();
        config.launch.console = copy.console.clone();
        #[cfg(target_os = "linux")]
        {
            config.linux.game_file = copy.game_file.clone();
        }
        let requested = match config.prewarm_level.as_str() {
            "essential" => "essential",
            "complete-core" => "complete-core",
            _ => "complete",
        };
        // Complete and Complete + Core Textures replay Play's pipeline manifest
        // for this TitleId + executable hash. On a fresh scoped cache there is
        // no manifest yet, so run Essential instead of failing before work.
        let scoped_cache = library::scoped_cache_dir_for_config(&config);
        let actual = if requested != "essential"
            && !pipeline_manifest_available(&scoped_cache)
        {
            "essential"
        } else {
            requested
        };
        config.prewarm_level = actual.into();
        config.launch.prepare_mode = if actual == "essential" { "balanced" } else { "full" }.into();
        config.prewarm_active = true;
        let _ = std::fs::create_dir_all(&config.paths.cache_dir);
        let _ = std::fs::write(config.paths.cache_dir.join("warm-control"), b"run\n");
        reply(state.runner.start(
            app,
            &state.base,
            config,
            process::Kind::Shaders,
            changes,
        ))?;
        Ok(actual.into())
    })
}

/// Cooperatively pause, resume or cancel the active warm run. Pause and
/// resume keep finished shader and PSO cache entries; cancel stops the worker
/// pool at the next item boundary and keeps finished blobs.
#[tauri::command]
fn prewarm_control(config: Config, action: String) -> Reply<()> {
    let action = match action.as_str() {
        "pause" => "pause",
        "resume" => "resume",
        "cancel" => "cancel",
        _ => return Err("Unknown prewarm action".into()),
    };
    std::fs::create_dir_all(&config.paths.cache_dir).map_err(|e| e.to_string())?;
    std::fs::write(config.paths.cache_dir.join("warm-control"), format!("{action}\n"))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Save the result of a prewarm run. This does not take the runner lock: the
/// frontend records the result as the final process event arrives.
#[tauri::command]
fn library_prewarm_record(
    state: State<'_, Launcher>,
    mut config: Config,
    path: PathBuf,
    shaders: String,
    pipelines: u64,
    prepared: u64,
    prepare_mode: String,
    core_textures: bool,
) -> Reply<Config> {
    let _lock = settings_write(&state.settings_io)?;
    reply(platform::ready(&state.base))?;
    reply(library::record_prewarm(
        &mut config,
        &path,
        &shaders,
        pipelines,
        prepared,
        &prepare_mode,
        core_textures,
    ))?;
    config.sync_library();
    reply(config.save(&state.base))?;
    Ok(config)
}

#[tauri::command]
fn edit_profile(
    state: State<'_, Launcher>,
    config: Config,
    action: profiles::Action,
) -> Reply<(Config, Values)> {
    let (_operation, _settings) = begin_operation(&state, "profile-busy")?;
    if state.runner.busy() {
        return Err("profile-busy".into());
    }
    reply(platform::ready(&state.base))?;
    profiles::edit(&state.base, config, action).map_err(|error| error.to_string())
}

#[tauri::command]
fn export_profile(state: State<'_, Launcher>, config: Config, path: PathBuf) -> Reply<()> {
    let _settings = settings_write(&state.settings_io)?;
    reply(profiles::export(config, &path))
}

#[tauri::command]
fn load_settings(state: State<'_, Launcher>, data_dir: PathBuf) -> Reply<Values> {
    let _lock = state.settings_io.lock().unwrap();
    reply(config::data_dir(&data_dir).and_then(|dir| settings::load(&dir)))
}

#[tauri::command]
fn load_vram_observed(data_dir: PathBuf) -> Option<settings::VramObserved> {
    if !data_dir.is_absolute() { return None; }
    settings::load_vram_observed(&data_dir)
}

#[tauri::command]
fn save_settings(state: State<'_, Launcher>, data_dir: PathBuf, changes: Values) -> Reply<Values> {
    let _lock = settings_write(&state.settings_io)?;
    reply(config::data_dir(&data_dir).and_then(|dir| settings::save(&dir, &changes)))
}

#[tauri::command]
fn load_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    data_dir: PathBuf,
) -> Reply<bindings::BindingsPayload> {
    let _lock = state.settings_io.lock().unwrap();
    let target = bindings::resolve_path(&bindings_path, &game_dir, &data_dir, &state.base);
    reply(bindings::load(&target))
}

#[tauri::command]
fn save_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    data_dir: PathBuf,
    expected: bindings::Source,
    bindings: bindings::Bindings,
) -> Reply<bindings::BindingsPayload> {
    let _lock = settings_write(&state.settings_io)?;
    reply(bindings::write_resolved(
        &bindings_path, &game_dir, &data_dir, &state.base, Some(&expected),
        |path| bindings::edit(path, &expected, Some(bindings.clone())),
    ))
}

#[tauri::command]
fn reset_bindings(
    state: State<'_, Launcher>,
    bindings_path: PathBuf,
    game_dir: PathBuf,
    data_dir: PathBuf,
    expected: bindings::Source,
) -> Reply<bindings::BindingsPayload> {
    let _lock = settings_write(&state.settings_io)?;
    reply(bindings::write_resolved(
        &bindings_path, &game_dir, &data_dir, &state.base, Some(&expected),
        |path| bindings::edit(path, &expected, None),
    ))
}

#[tauri::command]
async fn start_process(
    app: AppHandle,
    state: State<'_, Launcher>,
    config: Config,
    kind: process::Kind,
    changes: Values,
) -> Reply<Option<Config>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || launch_process(app, &state, Some(config), kind, changes))
        .await.map_err(|e| e.to_string())?
}

fn launch_process(
    app: AppHandle,
    state: &Launcher,
    config: Option<Config>,
    kind: process::Kind,
    changes: Values,
) -> Reply<Option<Config>> {
    let mut updated = None;
    guarded_start(state, config, |config| {
        let game_dir = config.paths.game_dir.clone();
        reply(state.runner.start(app, &state.base, config, kind, changes))?;
        // Record the launch in the library after the process has started and
        // return the saved copy so the launcher does not overwrite it later.
        if kind == process::Kind::Play
            && let Ok(mut saved) = Config::load(&state.base)
        {
            library::touch_played(&mut saved, &game_dir);
            saved.sync_library();
            if saved.save(&state.base).is_ok() {
                updated = Some(saved);
            }
        }
        Ok(())
    })?;
    Ok(updated)
}

fn guarded_start(
    state: &Launcher,
    config: Option<Config>,
    start: impl FnOnce(Config) -> Reply<()>,
) -> Reply<()> {
    guarded_start_with(state, config, start)
}

fn guarded_start_with<T>(
    state: &Launcher,
    config: Option<Config>,
    start: impl FnOnce(Config) -> Reply<T>,
) -> Reply<T> {
    let (_operation, _settings) =
        begin_operation(state, "Another installation or update is already in progress")?;
    if state.runner.busy() {
        return Err("An operation is already running".into());
    }
    // Only the owner may load (and potentially migrate) saved settings. Hold
    // the same guards for that read and the entire Play preflight.
    let config = match config {
        Some(config) => config,
        None => reply(Config::load(&state.base))?,
    };
    start(config)
}

#[tauri::command]
fn stop_process(state: State<'_, Launcher>) -> Reply<()> {
    reply(state.runner.stop())
}

#[tauri::command]
async fn runtime_status(
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        let root = platform::validate_runtime(&larp_exe)
            .ok()
            .map(|_| home::runtimes_dir(&state.base));
        runtimes::list(root.as_deref())
    })
    .await
    .map_err(|error| error.to_string())
}

fn runtime_operation(
    state: &Launcher,
    exe: &Path,
    action: impl FnOnce(&Path) -> Result<()>,
) -> Result<Vec<runtimes::Status>> {
    let (_operation, settings) = begin_operation(state, "An installation is already in progress")
        .map_err(anyhow::Error::msg)?;
    drop(settings);
    ensure!(
        !state.runner.busy(),
        "Stop the current LARP operation before installing runtimes"
    );
    platform::validate_runtime(exe)?;
    let root = home::runtimes_dir(&state.base);
    fs::create_dir_all(&root)?;
    let _installation = instance::lock_install(&root)?;
    action(&root)?;
    Ok(runtimes::list(Some(&root)))
}

#[tauri::command]
async fn install_runtimes(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: Option<String>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            platform::validate_runtime(&larp_exe)?;
            runtimes::install(&app, root, id.as_deref())
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_runtime(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    id: String,
    files: Vec<PathBuf>,
) -> Reply<Vec<runtimes::Status>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(runtime_operation(&state, &larp_exe, |root| {
            platform::validate_runtime(&larp_exe)?;
            runtimes::import(&app, root, &id, &files)
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn check_update() -> Reply<updater::UpdateInfo> {
    platform::authorize_update()?;
    async_runtime::spawn_blocking(|| reply(updater::check()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn previous_releases() -> Reply<Vec<updater::UpdateInfo>> {
    platform::authorize_update()?;
    async_runtime::spawn_blocking(|| reply(updater::previous_releases()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn install_update(
    app: AppHandle,
    state: State<'_, Launcher>,
    larp_exe: PathBuf,
    version: Option<String>,
) -> Reply<updater::UpdateInfo> {
    platform::authorize_update()?;
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        reply(freeze_for_update(&state, || {
            updater::install_and_restart(&app, &state.base, &larp_exe, version.as_deref())
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Community links the launcher may open. Only these fixed URLs are accepted.
const COMMUNITY_LINKS: &[(&str, &str)] = &[
    ("sdk-license", "https://learn.microsoft.com/legal/windows-sdk/license"),
    ("releases", "https://github.com/TheRealDimas/koelsch/releases"),
    ("report-issue", diagnostics::ISSUE_URL),
    ("larpcity-releases", "https://github.com/larpcity/larp/releases"),
    ("nvidia-driver", "https://www.nvidia.com/en-us/geforce/drivers/"),
];

/// The runtime folder under KOELSCH_HOME (its DLSS/FSR/D3D12 packages and
/// the MFG ini).
fn runtime_root(state: &Launcher, _config: &Config) -> PathBuf {
    home::runtimes_dir(&state.base)
}

fn home_tree_for(state: &Launcher, config: &Config) -> home::HomeTree {
    let runtime = home::runtimes_dir(&state.base);
    home::tree_from(config, &state.base, &runtime)
}

#[tauri::command]
async fn cache_counts(config: Config) -> Reply<home::ScanCounts> {
    async_runtime::spawn_blocking(move || Ok(home::cache_counts(&config.paths.cache_dir)))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn home_tree(state: State<'_, Launcher>, config: Config) -> Reply<home::HomeTree> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || Ok(home_tree_for(&state, &config)))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn rescan_home(state: State<'_, Launcher>, config: Config) -> Reply<home::HomeTree> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        // rescan() refreshes the counts while it indexes, so start from paths
        // instead of scanning the whole tree twice.
        let mut tree = home::tree_paths(&config, &state.base, &home::runtimes_dir(&state.base));
        reply(home::rescan(&mut tree))?;
        Ok(tree)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn open_home_folder(
    state: State<'_, Launcher>,
    config: Config,
    folder: String,
) -> Reply<()> {
    reply((|| {
        let tree = home::tree_paths(&config, &state.base, &home::runtimes_dir(&state.base));
        let path = match folder.as_str() {
            "root" => tree.root,
            "cache" => tree.cache,
            "shaders" => tree.shaders,
            "textures" => tree.textures,
            "pipelines" => tree.pipelines,
            "data" => tree.data,
            "saves" => tree.saves,
            "runtimes" => tree.runtimes,
            "shaderReplace" | "shader-replace" => tree.shader_replace,
            "mods" => tree.mods,
            "crashes" => tree.crashes,
            "benchmarks" => tree.benchmarks,
            _ => anyhow::bail!("Unknown KOELSCH folder"),
        };
        fs::create_dir_all(&path)?;
        open_directory(&path)
    })())
}

// The NVIDIA check runs the nvprofile command, which can save driver settings.
// This automatic startup task must not reserve Play's operation lock.
fn guarded_pc_checks<T>(state: &Launcher, check: impl FnOnce() -> T) -> Reply<T> {
    let _checks = state.pc_checks.lock().unwrap();
    drop(settings_write(&state.settings_io)?);
    Ok(check())
}

#[tauri::command]
async fn pc_checks(state: State<'_, Launcher>, config: Config, console: String, texture: String) -> Reply<Vec<pcsetup::Check>> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        guarded_pc_checks(&state, || {
            let root = runtime_root(&state, &config);
            pcsetup::run_checks(&config, &root, &state.base, &console, &texture)
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn pc_fix(state: State<'_, Launcher>, config: Config, id: String) -> Reply<String> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || {
        let (_operation, settings) =
            begin_operation(&state, "Another launcher operation is in progress")?;
        drop(settings);
        let root = runtime_root(&state, &config);
        reply(pcsetup::apply(&id, &config, &root, &state.base))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn find_saves(
    data_dir: PathBuf,
    extra: Option<PathBuf>,
    title_id: Option<String>,
) -> Vec<pcsetup::SaveSource> {
    pcsetup::find_saves_for_title(&data_dir, extra.as_deref(), title_id.as_deref())
}

#[tauri::command]
fn title_catalog(config: Config) -> Reply<titles::TitleCatalog> {
    reply(titles::catalog(&config))
}

#[tauri::command]
fn register_title(
    state: State<'_, Launcher>,
    config: Config,
    id: String,
    name: String,
    executable: Option<String>,
    game_dir: Option<PathBuf>,
) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::upsert_title(
        &config,
        &id,
        &name,
        executable.as_deref(),
        game_dir.as_deref(),
    ))
}

#[tauri::command]
fn remove_title(state: State<'_, Launcher>, config: Config, id: String) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::remove_title(&config, &id))
}

#[tauri::command]
fn save_title_dlc(
    state: State<'_, Launcher>,
    config: Config,
    title_id: String,
    id: String,
    name: String,
    content_dir: Option<PathBuf>,
    enabled: Option<bool>,
) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::upsert_dlc(
        &config,
        &title_id,
        &id,
        &name,
        content_dir.as_deref(),
        enabled,
    ))
}

#[tauri::command]
fn toggle_title_dlc(
    state: State<'_, Launcher>,
    config: Config,
    title_id: String,
    id: String,
    enabled: bool,
) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::set_dlc_enabled(&config, &title_id, &id, enabled))
}

#[tauri::command]
fn remove_title_dlc(
    state: State<'_, Launcher>,
    config: Config,
    title_id: String,
    id: String,
) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::remove_dlc(&config, &title_id, &id))
}

#[tauri::command]
fn toggle_override_pack(
    state: State<'_, Launcher>,
    config: Config,
    title_id: String,
    name: String,
    enabled: bool,
) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::set_override_enabled(&config, &title_id, &name, enabled))
}

#[tauri::command]
fn move_override_pack(
    state: State<'_, Launcher>,
    config: Config,
    title_id: String,
    name: String,
    up: bool,
) -> Reply<titles::TitleCatalog> {
    let _lock = settings_write(&state.settings_io)?;
    reply(titles::move_override_pack(&config, &title_id, &name, up))
}

#[tauri::command]
fn open_title_folder(
    state: State<'_, Launcher>,
    config: Config,
    title_id: String,
    kind: String,
) -> Reply<()> {
    let dir = {
        let _settings = settings_write(&state.settings_io)?;
        reply(titles::ensure_title_folder(&config, &title_id, &kind))?
    };
    reply(open_directory(&dir))
}

#[tauri::command]
fn compatibility_report(state: State<'_, Launcher>, config: Config) -> Reply<titles::CompatibilityReport> {
    let logs = state.runner.history.lock().unwrap().snapshot();
    reply(titles::compatibility_report_with_logs(&config, &state.base, &logs))
}

#[tauri::command]
fn open_link(name: String) -> Reply<()> {
    reply((|| {
        let url = COMMUNITY_LINKS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, url)| *url)
            .context("Unknown link")?;
        platform::open(url.as_ref())
    })())
}

#[tauri::command]
fn list_mods(config: Config) -> mods::ModList {
    mods::list(&config)
}

// Serialize changes with Play, shader preparation, save imports and updates.
fn change_mod<T>(state: &Launcher, change: impl FnOnce() -> Result<T>) -> Reply<T> {
    let (_operation, _settings) =
        begin_operation(state, "Another launcher operation is in progress")?;
    if state.runner.busy() {
        return Err("Stop the current operation before changing mods.".into());
    }
    reply(change())
}

#[tauri::command]
fn check_mods_dir(config: Config, path: PathBuf) -> Reply<PathBuf> {
    reply(mods::validate_extra_dir(&config, &path))
}

#[tauri::command]
fn toggle_mod(state: State<'_, Launcher>, config: Config, path: PathBuf, enabled: bool) -> Reply<PathBuf> {
    change_mod(&state, || mods::set_enabled(&config, &path, enabled))
}

#[tauri::command]
fn toggle_vise(state: State<'_, Launcher>, config: Config, enabled: bool) -> Reply<()> {
    change_mod(&state, || mods::set_vise_enabled(&config, enabled))
}

#[tauri::command]
fn toggle_vise_item(state: State<'_, Launcher>, config: Config, kind: String, name: String, enabled: bool) -> Reply<()> {
    change_mod(&state, || mods::set_vise_item_enabled(&config, &kind, &name, enabled))
}

#[tauri::command]
fn open_mods_folder(state: State<'_, Launcher>, config: Config, kind: String) -> Reply<()> {
    let dir = {
        let _settings = settings_write(&state.settings_io)?;
        reply(mods::open_target(&config, &kind))? // May create the folder.
    };
    reply(open_directory(&dir))
}

fn open_directory(path: &Path) -> Result<()> {
    platform::open(path.as_os_str())
}

#[tauri::command]
fn open_logs(state: State<'_, Launcher>) -> Reply<()> {
    let logs = state.base.join("logs");
    if !logs.is_dir() {
        let _settings = settings_write(&state.settings_io)?;
        reply(fs::create_dir_all(&logs).context("Creating the logs folder"))?;
    }
    reply(open_directory(&logs))
}

#[tauri::command]
fn open_cache(path: PathBuf) -> Reply<()> {
    reply((|| {
        validate_path("cacheDir", &path)?;
        ensure!(path.is_dir(), "The cache folder does not exist yet. Prepare shaders first.");
        open_directory(&path)
    })())
}

const CLEARED_CACHE_DIRS: [&str; 5] = ["textures", "dstorage", "shaders", "pipelines", "images"];

/// Rebuild inputs kept across a cache clear so the follow-up Complete or
/// Complete + Core prewarm can replay pipelines and detailed textures.
fn keeps_for_rebuild(dir_name: &str, file_name: &str) -> bool {
    match dir_name {
        "pipelines" => {
            file_name == "created-pipelines.bin"
                || (file_name.starts_with("warm-manifest-v2-") && file_name.ends_with(".bin"))
        }
        "textures" => matches!(
            file_name,
            "core-textures-source-v1.json" | "detailed-textures-source-v1.json"
        ),
        "dstorage" => file_name == "requests-v1.tsv",
        _ => false,
    }
}

fn clear_dir_preserving(dir: &Path, dir_name: &str) -> Result<()> {
    let entries = fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("reading {}", dir.display()))?;
        let name = entry.file_name();
        if name.to_str().is_some_and(|name| keeps_for_rebuild(dir_name, name)) {
            continue;
        }
        let target = entry.path();
        let meta = fs::symlink_metadata(&target)
            .with_context(|| format!("inspecting {}", target.display()))?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(&target).with_context(|| format!("clearing {}", target.display()))?;
        } else {
            fs::remove_file(&target).with_context(|| format!("clearing {}", target.display()))?;
        }
    }
    Ok(())
}

/// Removes only the generated prewarm cache files and recreates the folders
/// empty so the next prewarm rebuilds shaders, pipelines and detailed textures
/// for the current driver and game version. Rebuild manifests and source
/// catalogs, plus other files in the cache folder, are preserved.
fn clear_cache_at(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))?;
    for name in CLEARED_CACHE_DIRS {
        let dir = path.join(name);
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
                if matches!(name, "pipelines" | "textures" | "dstorage") {
                    clear_dir_preserving(&dir, name)?;
                } else {
                    fs::remove_dir_all(&dir)
                        .with_context(|| format!("clearing {}", dir.display()))?;
                }
            }
            Ok(_) => {
                fs::remove_file(&dir).with_context(|| format!("clearing {}", dir.display()))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("inspecting {}", dir.display())),
        }
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    Ok(())
}

fn clear_cache_dirs(path: &Path) -> Result<()> {
    clear_cache_at(path)?;
    // Isolated per-title caches live under `<cache>/titles/<TitleId>/<Hash>`.
    if let Ok(titles) = fs::read_dir(path.join("titles")) {
        for title in titles.flatten() {
            let Ok(kind) = title.file_type() else { continue };
            if !kind.is_dir() {
                continue;
            }
            if let Ok(scopes) = fs::read_dir(title.path()) {
                for scope in scopes.flatten() {
                    let Ok(kind) = scope.file_type() else { continue };
                    if kind.is_dir() {
                        clear_cache_at(&scope.path())?;
                    }
                }
            }
        }
    }
    let control = path.join("warm-control");
    if control.is_file() {
        let _ = fs::remove_file(&control);
    }
    Ok(())
}

#[tauri::command]
fn clear_prewarm_cache(state: State<'_, Launcher>, path: PathBuf) -> Reply<()> {
    reply((|| {
        validate_path("cacheDir", &path)?;
        ensure!(
            path.file_name().is_some() && path.parent().is_some(),
            "Choose a dedicated cache folder"
        );
        ensure!(
            !state.runner.busy(),
            "Stop the current operation before clearing the prewarm cache."
        );
        let _operation = state
            .operations
            .try_lock()
            .map_err(|_| anyhow::anyhow!("Another launcher operation is in progress"))?;
        clear_cache_dirs(&path)
    })())
}

#[test]
fn open_cache_rejects_missing_or_relative_paths_without_creating_them() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    assert!(open_cache(missing.clone()).is_err());
    assert!(!missing.exists());
    assert!(open_cache(PathBuf::from(".")).is_err());
}

#[test]
fn clear_cache_dirs_wipes_only_generated_prewarm_cache_and_recreates_it() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    for name in CLEARED_CACHE_DIRS {
        fs::create_dir_all(cache.join(name)).unwrap();
        fs::write(cache.join(name).join("generated.bin"), b"stale").unwrap();
    }
    fs::write(cache.join("keep.txt"), b"keep").unwrap();
    fs::write(cache.join("warm-control"), b"pause\n").unwrap();
    let scope = cache.join("titles").join("1A2B3C4D").join("a".repeat(64));
    for name in CLEARED_CACHE_DIRS {
        fs::create_dir_all(scope.join(name)).unwrap();
        fs::write(scope.join(name).join("generated.bin"), b"stale").unwrap();
    }
    fs::write(scope.join("keep.txt"), b"scoped").unwrap();
    fs::write(cache.join("titles/1A2B3C4D/keep.txt"), b"title").unwrap();
    clear_cache_dirs(&cache).unwrap();
    assert_eq!(fs::read(cache.join("keep.txt")).unwrap(), b"keep");
    assert_eq!(fs::read(scope.join("keep.txt")).unwrap(), b"scoped");
    assert_eq!(
        fs::read(cache.join("titles/1A2B3C4D/keep.txt")).unwrap(),
        b"title"
    );
    assert!(!cache.join("warm-control").exists());
    for base in [&cache, &scope] {
        for name in CLEARED_CACHE_DIRS {
            let dir = base.join(name);
            assert!(dir.is_dir(), "{name} must be recreated");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{name} must be empty");
        }
    }
    // Running again on an already empty cache is harmless.
    clear_cache_dirs(&cache).unwrap();
    assert!(cache.join("textures").is_dir());
}

#[test]
fn clear_cache_dirs_preserves_manifests_for_complete_rebuild() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    let scope = cache.join("titles").join("1A2B3C4D").join("a".repeat(64));
    for base in [&cache, &scope] {
        for name in CLEARED_CACHE_DIRS {
            fs::create_dir_all(base.join(name)).unwrap();
        }
        fs::write(base.join("pipelines/created-pipelines.bin"), b"VICPSOS1\0\0\0\0").unwrap();
        fs::write(base.join("pipelines/warm-manifest-v2-abc.bin"), b"VICMAN02").unwrap();
        fs::write(base.join("pipelines/warm-manifest-v2-abc.bin.tmp"), b"tmp").unwrap();
        fs::create_dir_all(base.join("pipelines/blobs")).unwrap();
        fs::write(base.join("pipelines/blobs/stale.bin"), b"blob").unwrap();
        fs::write(base.join("textures/core-textures-source-v1.json"), b"[]").unwrap();
        fs::write(base.join("textures/detailed-textures-source-v1.json"), b"[]").unwrap();
        fs::write(base.join("textures/detailed-textures-cache.bin"), b"cache").unwrap();
        fs::write(base.join("dstorage/requests-v1.tsv"), b"# catalog").unwrap();
        fs::write(base.join("dstorage/data.bin"), b"data").unwrap();
        fs::write(base.join("dstorage/index.bin"), b"index").unwrap();
    }
    clear_cache_dirs(&cache).unwrap();
    assert!(pipeline_manifest_available(&cache));
    assert!(pipeline_manifest_available(&scope));
    for base in [&cache, &scope] {
        assert!(base.join("pipelines/created-pipelines.bin").is_file());
        assert!(base.join("pipelines/warm-manifest-v2-abc.bin").is_file());
        assert!(!base.join("pipelines/warm-manifest-v2-abc.bin.tmp").exists());
        assert!(!base.join("pipelines/blobs").exists());
        assert!(base.join("textures/core-textures-source-v1.json").is_file());
        assert!(base.join("textures/detailed-textures-source-v1.json").is_file());
        assert!(!base.join("textures/detailed-textures-cache.bin").exists());
        assert!(base.join("dstorage/requests-v1.tsv").is_file());
        assert!(!base.join("dstorage/data.bin").exists());
        assert!(!base.join("dstorage/index.bin").exists());
    }
}

/// The build's identity (`build.rs`), kept in the executable as
/// `VODKA-BUILD-ID:<id>;` for scripts/build-release.ps1 to check.
#[used]
static BUILD_ID: &str = concat!("VODKA-BUILD-ID:", env!("VODKA_BUILD_ID"), ";");

fn startup_failure(app: &AppHandle, error: anyhow::Error) {
    let message = format!("{error:#}");
    eprintln!("{message}");
    platform::startup_error(app, message);
}

fn setup_launcher(app: &AppHandle) -> Result<()> {
    let base = platform::base_dir(&shortcut::launcher_path(app)?, || Ok(app.path().app_config_dir()?))?;
    app.manage(Launcher::new(base.clone()));
    instance::enter(app)?;
    // Copying a large legacy cache must not hold up launcher startup.
    let migration_root = base;
    let _ = std::thread::Builder::new()
        .name("legacy-migration".into())
        .spawn(move || {
            let _ = home::migrate_legacy(&migration_root);
        });
    if platform::UPDATES { updater::cleanup_old_launcher(); }
    let play = std::env::args_os().nth(1).is_some_and(|arg| arg == quick_play::ARG);
    quick_play::start(app, play)
}

fn main() {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some("--playtest-plan".as_ref()) {
        if let Err(error) = process::export_playtest_plan() {
            eprintln!("{error:#}");
            std::process::exit(2);
        }
        return;
    }
    #[cfg(all(target_os = "linux", not(test)))]
    if platform::lease::monitor_requested() {
        platform::lease::monitor().expect("Monitoring the runner lease");
        return;
    }
    #[cfg(all(target_os = "linux", not(test)))]
    if let Err(error) = platform::check_desktop() {
        eprintln!("{error}");
        std::process::exit(1);
    }
    // Keep the release identity in stripped ELF binaries under linker GC.
    #[cfg(target_os = "linux")]
    std::hint::black_box(concat!(
        "VODKA-SOURCE:", env!("VODKA_SOURCE_COMMIT"), ":", env!("CARGO_PKG_VERSION"), ";"
    ));
    std::hint::black_box(BUILD_ID);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            if let Err(error) = setup_launcher(app.handle()) {
                startup_failure(app.handle(), error);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && (window.state::<Launcher>().runner.busy() || !updater::begin_close())
            {
                api.prevent_close();
            }
            window_state::event(window, event);
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            platform::check_setup,
            platform::install_compiler_ipc,
            platform::import_launcher_settings,
            hardware_info,
            check_path,
            first_run::inspect_game_dir,
            save_config,
            library_add,
            library_select,
            library_rename,
            library_remove,
            library_add_root,
            library_remove_root,
            library_scan_roots,
            library_art,
            library_art_image,
            open_library_folder,
            prewarm_start,
            prewarm_control,
            library_prewarm_record,
            shortcut::create_desktop_shortcut,
            shortcut::remove_desktop_shortcut,
            edit_profile,
            export_profile,
            load_settings,
            load_vram_observed,
            save_settings,
            load_bindings,
            save_bindings,
            reset_bindings,
            start_process,
            stop_process,
            diagnostics::build_diagnostics,
            runtime_status,
            runtimes::open_runtime_folder,
            first_run::resolve_game_path,
            install_runtimes,
            import_runtime,
            check_update,
            previous_releases,
            install_update,
            open_logs,
            open_cache,
            clear_prewarm_cache,
            cache_counts,
            home_tree,
            rescan_home,
            open_home_folder,
            list_mods,
            check_mods_dir,
            toggle_mod,
            open_mods_folder,
            toggle_vise,
            toggle_vise_item,
            title_catalog,
            register_title,
            remove_title,
            save_title_dlc,
            toggle_title_dlc,
            remove_title_dlc,
            toggle_override_pack,
            move_override_pack,
            open_title_folder,
            compatibility_report,
            open_link,
            pc_checks,
            pc_fix,
            find_saves,
            save_import::commands::import_saves,
            save_import::commands::current_saves,
            save_import::commands::list_save_backups,
            save_import::commands::backup_saves,
            save_import::commands::restore_saves,
            save_import::commands::preview_save_import,
            save_import::commands::import_save_slots,
            save_import::commands::open_saves_folder,
        ])
        .run(tauri::generate_context!())
        .expect("KOELSCH launcher failed to start");
}

// Preserve existing installations without selecting a developer-specific drive
// on a new player's PC just because a folder happens to exist there.
#[cfg(any(windows, test))]
fn use_legacy_directory(dir: &Path, debug: bool) -> bool {
    dir.join("launcher-config.json").is_file() || (debug && dir.parent().is_some_and(Path::is_dir))
}

#[test]
fn release_only_reuses_an_existing_legacy_configuration() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("larp-launcher");
    assert!(use_legacy_directory(&old, true));
    assert!(!use_legacy_directory(&old, false));
    fs::create_dir(&old).unwrap();
    assert!(!use_legacy_directory(&old, false));
    fs::write(old.join("launcher-config.json"), b"{}").unwrap();
    assert!(use_legacy_directory(&old, false));
}

fn portable_directory(dir: &Path) -> bool {
    dir.join("portable.txt").is_file()
        || dir.join("data").is_dir()
        || dir.join("launcher-config.json").is_file()
        || dir.join("koelsch-portable.txt").is_file()
        || dir.join("vodka-portable.txt").is_file()
}

#[test]
fn portable_mode_accepts_a_marker_or_an_existing_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    assert!(!portable_directory(dir));
    let marker = dir.join("koelsch-portable.txt");
    fs::write(&marker, b"").unwrap();
    assert!(portable_directory(dir));
    assert!(!dir.join("launcher-config.json").exists());
    fs::remove_file(&marker).unwrap();
    fs::create_dir(&marker).unwrap();
    assert!(!portable_directory(dir));
    fs::remove_dir(&marker).unwrap();
    fs::write(dir.join("vodka-portable.txt"), b"").unwrap();
    assert!(portable_directory(dir));
    fs::remove_file(dir.join("vodka-portable.txt")).unwrap();
    fs::write(dir.join("launcher-config.json"), b"{}").unwrap();
    assert!(portable_directory(dir));
}

#[test]
fn prewarm_manifest_detection_requires_recorded_pipelines() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path();
    assert!(!pipeline_manifest_available(cache));
    let dir = cache.join("pipelines");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("created-pipelines.bin"), b"short").unwrap();
    assert!(!pipeline_manifest_available(cache));
    fs::write(dir.join("created-pipelines.bin"), b"VICPSOS1record").unwrap();
    assert!(pipeline_manifest_available(cache));
    fs::remove_file(dir.join("created-pipelines.bin")).unwrap();
    fs::write(dir.join("warm-manifest-v2-test.bin"), b"x").unwrap();
    assert!(pipeline_manifest_available(cache));
}
