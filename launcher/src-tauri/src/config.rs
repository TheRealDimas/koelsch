use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::settings::{self, DEFAULT, SETTINGS};

pub const GAME_EXE: &str = "game_scarlett_master.exe";
pub const CORE_EXE: &str = "koelsch.exe";
pub const LEGACY_CORE_EXE: &str = "vodka.exe";
pub const LAUNCHER_EXE: &str = "koelsch-launcher.exe";
pub const LEGACY_LAUNCHER_EXE: &str = "vodka-launcher.exe";
pub const THEME_TOKENS: &[&str] = &[
    "bg",
    "bg-elevated",
    "surface",
    "surface-hover",
    "border",
    "border-strong",
    "fg",
    "fg-muted",
    "fg-subtle",
    "accent",
    "accent-fg",
    "ok",
    "warn",
    "danger",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Paths {
    #[serde(alias = "game_folder", alias = "gameFolder")]
    pub game_dir: PathBuf,
    pub larp_exe: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub bindings: PathBuf,
    pub shader_replace: PathBuf,
    /// Extra mods folder (`LARP_MODS_DIR`), searched before `mods` beside koelsch.exe.
    pub mods_dir: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayStationInput {
    #[default]
    Auto,
    Native,
    Sdl,
}

// Read the old checkbox only when the new selection is absent. A serde
// alias would reject configs containing both keys as a duplicate field.
mod ds_input {
    use super::PlayStationInput;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PlayStationInput, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct SavedInput {
            ds_input: Option<PlayStationInput>,
            #[serde(default)]
            ds_prefer_native: bool,
        }
        let saved = SavedInput::deserialize(deserializer)?;
        Ok(saved.ds_input.unwrap_or(if saved.ds_prefer_native {
            PlayStationInput::Native
        } else {
            PlayStationInput::Auto
        }))
    }

    pub fn serialize<S: Serializer>(mode: &PlayStationInput, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([("dsInput", mode)])
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LaunchOptions {
    pub console: String,
    pub resolution: String,
    pub skip_intro: bool,
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    pub kept_mips_mb: Option<u64>,
    pub ultimate_edition: bool,
    pub vice_city_pack: bool,
    pub dlss_preset: String,
    pub dlss_int8: String,
    pub rt: String,
    pub mip_bias: Option<f32>,
    /// Zero lets the runtime choose based on the available CPU threads.
    pub subrender_workers: u8,
    pub lazy_pipelines: bool,
    pub prepare_mode: String,
    pub perf_overlay: bool,
    pub hide_pipeline_banner: bool,
    pub auto_minimize: bool,
    pub game_language: String,
    pub ultrawide: bool,
    pub disable_native_mods: bool,
    pub allow_tearing: bool,
    pub vsync: bool,
    pub async_compute: bool,
    pub weather_fix: bool,
    /// Restore missing rainfall during free roam.
    pub rain_fix: bool,
    pub gpu_crash_diagnostics: bool,
    #[serde(flatten, with = "ds_input")]
    pub ds_input: PlayStationInput,
    pub ds_triggers: bool,
    pub ds_trigger_strength: String,
    pub ds_lightbar: String,
    pub ds_haptics: bool,
    pub dstorage_cache_gb: Option<u64>,
    pub use_mfg_unlocker: bool,
    pub mfg_unlocker: PathBuf,
    pub nvidia_ntc: bool,
    pub nvidia_rtx_io: bool,
    pub nvidia_rebar_heap_tuning: bool,
    pub nvidia_work_graphs: bool,
    pub nvidia_mega_geometry: bool,
    pub nvidia_omm_dmm: bool,
    pub nvidia_ser: bool,
    pub nvidia_direct_queue_pso: bool,
    pub nvidia_drs_auto_tuning: bool,
    pub nvidia_fast_clear_depth_bounds: bool,
    pub nvidia_async_priority: bool,
    pub nvidia_virtual_memory_aliasing: bool,
    pub nvidia_vrs_tier2: bool,
    pub nvidia_aftermath_diagnostics: bool,
    /// NVIDIA DeepDVC (Dynamic Vibrance & Contrast) through Streamline/NGX.
    #[serde(default)]
    pub nvidia_deep_dvc: bool,
    /// DeepDVC intensity percent (0..100, default 50).
    #[serde(default = "default_deepdvc_intensity")]
    pub nvidia_deep_dvc_intensity: u8,
    pub amd_fsr_frame_gen: bool,
    #[serde(rename = "amdAntiLag2")]
    pub amd_antilag2: bool,
    pub amd_ray_denoiser_vrs: bool,
    pub amd_ags_wave64: bool,
    pub amd_ags_depth_bounds_sam: bool,
    pub amd_rgd_crash_diagnostics: bool,
    pub intel_xess_ai_upscaling: bool,
    pub intel_xess_multi_frame_generation: bool,
    pub intel_xe_low_latency: bool,
    pub intel_igcl_rebar_optimization: bool,
    pub intel_xe_wave_simd_scheduling: bool,
    pub intel_vrs_tier2_execute_indirect: bool,
    pub intel_dstorage_xe_decompression: bool,
    /// Dedicated AMD Ryzen X3D / CCD affinity pinning in the runtime.
    pub amd_x3d_pinning: bool,
    /// AMD Zen 4/5 runtime-dispatched AVX-512 fast paths.
    pub amd_zen_avx512: bool,
    /// Intel hybrid P-core / E-core isolation in the runtime.
    pub intel_hybrid_isolation: bool,
    /// Windows core-parking boost hint and 1 ms timer lock during gameplay.
    pub cpu_boost_timer_lock: bool,
    /// Handheld Optimization Mode master switch; also tunes the launch environment.
    #[serde(default)]
    pub handheld_mode: bool,
    /// Sub-profile: `balanced`, `battery-saver` or `plugged-in`.
    #[serde(default = "default_handheld_profile")]
    pub handheld_profile: String,
}

fn default_handheld_profile() -> String {
    "balanced".into()
}

fn default_deepdvc_intensity() -> u8 {
    50
}

impl LaunchOptions {
    /// Clears every NVIDIA RTX switch for one non-NVIDIA launch.
    pub(crate) fn clear_nvidia(&mut self) {
        self.nvidia_ntc = false;
        self.nvidia_rtx_io = false;
        self.nvidia_rebar_heap_tuning = false;
        self.nvidia_work_graphs = false;
        self.nvidia_mega_geometry = false;
        self.nvidia_omm_dmm = false;
        self.nvidia_ser = false;
        self.nvidia_direct_queue_pso = false;
        self.nvidia_drs_auto_tuning = false;
        self.nvidia_fast_clear_depth_bounds = false;
        self.nvidia_async_priority = false;
        self.nvidia_virtual_memory_aliasing = false;
        self.nvidia_vrs_tier2 = false;
        self.nvidia_aftermath_diagnostics = false;
        self.nvidia_deep_dvc = false;
        self.nvidia_deep_dvc_intensity = default_deepdvc_intensity();
    }

    /// Clears every AMD Radeon switch for one non-AMD launch.
    pub(crate) fn clear_amd(&mut self) {
        self.amd_fsr_frame_gen = false;
        self.amd_antilag2 = false;
        self.amd_ray_denoiser_vrs = false;
        self.amd_ags_wave64 = false;
        self.amd_ags_depth_bounds_sam = false;
        self.amd_rgd_crash_diagnostics = false;
    }

    /// Clears every Intel Arc switch for one non-Intel launch.
    pub(crate) fn clear_intel(&mut self) {
        self.intel_xess_ai_upscaling = false;
        self.intel_xess_multi_frame_generation = false;
        self.intel_xe_low_latency = false;
        self.intel_igcl_rebar_optimization = false;
        self.intel_xe_wave_simd_scheduling = false;
        self.intel_vrs_tier2_execute_indirect = false;
        self.intel_dstorage_xe_decompression = false;
    }

    /// Strips machine- and user-local fields (DLL path, DLC entitlements,
    /// language, mod/debug/window preferences) so shared profiles carry only
    /// portable graphics and input tuning.
    pub(crate) fn portable(&self) -> Self {
        let defaults = Self::default();
        Self {
            mfg_unlocker: defaults.mfg_unlocker,
            ultimate_edition: defaults.ultimate_edition,
            vice_city_pack: defaults.vice_city_pack,
            game_language: defaults.game_language,
            disable_native_mods: defaults.disable_native_mods,
            auto_minimize: defaults.auto_minimize,
            gpu_crash_diagnostics: defaults.gpu_crash_diagnostics,
            // CPU topology/SIMD toggles are machine-local hardware policy.
            amd_x3d_pinning: defaults.amd_x3d_pinning,
            amd_zen_avx512: defaults.amd_zen_avx512,
            intel_hybrid_isolation: defaults.intel_hybrid_isolation,
            cpu_boost_timer_lock: defaults.cpu_boost_timer_lock,
            ..self.clone()
        }
    }

    /// Re-applies this machine's local and DLC fields onto a selected or
    /// imported profile so switching/deleting never drops entitlements or
    /// overwrites local paths.
    pub(crate) fn with_local_from(&self, local: &Self) -> Self {
        Self {
            mfg_unlocker: local.mfg_unlocker.clone(),
            ultimate_edition: local.ultimate_edition,
            vice_city_pack: local.vice_city_pack,
            game_language: local.game_language.clone(),
            disable_native_mods: local.disable_native_mods,
            auto_minimize: local.auto_minimize,
            gpu_crash_diagnostics: local.gpu_crash_diagnostics,
            amd_x3d_pinning: local.amd_x3d_pinning,
            amd_zen_avx512: local.amd_zen_avx512,
            intel_hybrid_isolation: local.intel_hybrid_isolation,
            cpu_boost_timer_lock: local.cpu_boost_timer_lock,
            ..self.clone()
        }
    }
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            console: "series-s".into(),
            resolution: DEFAULT.into(),
            skip_intro: true,
            stream_budget: None,
            card_budget: None,
            kept_mips_mb: None,
            ultimate_edition: false,
            vice_city_pack: false,
            dlss_preset: DEFAULT.into(),
            dlss_int8: "off".into(),
            rt: "hardware".into(),
            mip_bias: None,
            subrender_workers: 0,
            lazy_pipelines: false,
            prepare_mode: "full".into(),
            perf_overlay: false,
            hide_pipeline_banner: false,
            auto_minimize: true,
            game_language: "auto".into(),
            ultrawide: false,
            disable_native_mods: false,
            allow_tearing: true,
            vsync: false,
            async_compute: true,
            weather_fix: false,
            rain_fix: false,
            gpu_crash_diagnostics: false,
            ds_input: PlayStationInput::Auto,
            ds_triggers: true,
            ds_trigger_strength: "strong".into(),
            ds_lightbar: "dynamic".into(),
            ds_haptics: true,
            dstorage_cache_gb: None,
            use_mfg_unlocker: true,
            mfg_unlocker: PathBuf::new(),
            nvidia_ntc: false,
            nvidia_rtx_io: false,
            nvidia_rebar_heap_tuning: false,
            nvidia_work_graphs: false,
            nvidia_mega_geometry: false,
            nvidia_omm_dmm: false,
            nvidia_ser: false,
            nvidia_direct_queue_pso: false,
            nvidia_drs_auto_tuning: false,
            nvidia_fast_clear_depth_bounds: false,
            nvidia_async_priority: false,
            nvidia_virtual_memory_aliasing: false,
            nvidia_vrs_tier2: false,
            nvidia_aftermath_diagnostics: false,
            nvidia_deep_dvc: false,
            nvidia_deep_dvc_intensity: default_deepdvc_intensity(),
            amd_fsr_frame_gen: false,
            amd_antilag2: false,
            amd_ray_denoiser_vrs: false,
            amd_ags_wave64: false,
            amd_ags_depth_bounds_sam: false,
            amd_rgd_crash_diagnostics: false,
            intel_xess_ai_upscaling: false,
            intel_xess_multi_frame_generation: false,
            intel_xe_low_latency: false,
            intel_igcl_rebar_optimization: false,
            intel_xe_wave_simd_scheduling: false,
            intel_vrs_tier2_execute_indirect: false,
            intel_dstorage_xe_decompression: false,
            amd_x3d_pinning: false,
            amd_zen_avx512: false,
            intel_hybrid_isolation: false,
            cpu_boost_timer_lock: true,
            handheld_mode: false,
            handheld_profile: "balanced".into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Theme {
    pub preset: String,
    pub colors: settings::Values,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: "ember".into(),
            colors: Default::default(),
        }
    }
}

pub(crate) use crate::platform::system_language;
fn default_language() -> String {
    "auto".into()
}

pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "auto", "ar", "en", "zh-CN", "zh-TW", "es", "pt-BR", "fr", "de", "ru", "it", "pl", "tr", "ja", "ko",
];

pub const SUPPORTED_GAME_LANGUAGES: &[&str] = &[
    "auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU",
    "pl-PL", "ko-KR", "zh-CN", "zh-TW",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OptimizerState {
    /// `low`, `mid`, `high`, `custom`, or empty when the optimizer was not used.
    pub mode: String,
    /// Tier the active settings came from: `low`, `mid`, `high`, or empty.
    pub base_tier: String,
    pub custom_name: Option<String>,
}

impl OptimizerState {
    pub fn is_empty(&self) -> bool {
        self.mode.is_empty()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct SettingsProfile {
    pub launch: LaunchOptions,
    pub settings: settings::Values,
    #[serde(skip_serializing_if = "OptimizerState::is_empty")]
    pub optimizer: OptimizerState,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Config {
    #[cfg(target_os = "linux")]
    pub(crate) linux: crate::platform::Options,
    pub paths: Paths,
    pub launch: LaunchOptions,
    // The active profile lives in launch + settings.ini. Only inactive copies go in profiles.
    #[serde(rename = "activeProfile", alias = "active_profile")]
    pub active_profile: String,
    pub profiles: BTreeMap<String, SettingsProfile>,
    #[serde(skip_serializing_if = "OptimizerState::is_empty")]
    pub optimizer: OptimizerState,
    pub theme: Theme,
    #[serde(default = "default_language")]
    pub language: String,
    /// Selected graphics adapter key (`vendor:device:description`). Absent means automatic.
    #[serde(rename = "preferredGpu", default, skip_serializing_if = "Option::is_none")]
    pub preferred_gpu: Option<String>,
    #[serde(rename = "rememberWindowState")]
    pub remember_window_state: bool,
    /// Optional parent folders scanned for valid Xbox Series game folders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library_roots: Vec<PathBuf>,
    /// Local library of game copies; `paths.game_dir` points at the active one.
    pub library: Vec<crate::library::GameCopy>,
    /// Prewarm level: `essential` (compute, cull and used pipelines),
    /// `complete` (all shaders and 100k+ pipelines) or `complete-core`
    /// (complete plus the guarded Core World Texture Manifest).
    #[serde(rename = "prewarmLevel")]
    pub prewarm_level: String,
    /// Prewarm copies automatically when the launcher starts.
    #[serde(rename = "prewarmAuto")]
    pub prewarm_auto: bool,
    /// Prewarm worker intensity: `gentle`, `quiet` or `fast`.
    #[serde(rename = "prewarmMode")]
    pub prewarm_mode: String,
    /// Set only for a prewarm run so its worker cap does not change manual preparation.
    #[serde(skip)]
    pub prewarm_active: bool,
    /// Set after the first hardware check so an automatically enabled Handheld Mode
    /// is never re-enabled after the user turns it off.
    #[serde(rename = "handheldChosen")]
    pub handheld_chosen: bool,
    /// Set after the first hardware check applies CPU optimization defaults, so
    /// later launches send explicit user choices and never re-apply defaults.
    #[serde(rename = "cpuDefaultsApplied")]
    pub cpu_defaults_applied: bool,
    /// Legacy top-level `game_folder` entry, migrated into the library on load.
    #[serde(default, rename = "game_folder", alias = "gameFolder", skip_serializing)]
    pub(crate) legacy_game_folder: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "linux")]
            linux: Default::default(),
            paths: Paths::default(),
            launch: LaunchOptions::default(),
            active_profile: "Default".into(),
            profiles: BTreeMap::new(),
            optimizer: OptimizerState::default(),
            theme: Theme::default(),
            language: default_language(),
            preferred_gpu: None,
            remember_window_state: true,
            library_roots: Vec::new(),
            library: Vec::new(),
            prewarm_level: "complete".into(),
            prewarm_auto: false,
            prewarm_mode: "quiet".into(),
            prewarm_active: false,
            handheld_chosen: false,
            cpu_defaults_applied: false,
            legacy_game_folder: None,
        }
    }
}

impl Config {
    pub fn initial(base: &Path) -> Self {
        let mut config = crate::platform::initial(base);
        config.migrate_profiles();
        config.sync_library();
        config
    }

    /// Keep the game-copy library in step with `paths.game_dir` and the
    /// active console profile. Returns true when the library changed.
    pub(crate) fn sync_library(&mut self) -> bool {
        crate::library::sync(self)
    }

    pub(crate) fn migrate_profiles(&mut self) -> bool {
        if self.active_profile != "Default" {
            return false;
        }
        // Do not rewrite an untouched legacy config just to add profile metadata.
        let data = &self.paths.data_dir;
        let customized = self.launch.portable() != LaunchOptions::default()
            || (!data.as_os_str().is_empty()
                && settings::load(data).map_or(true, |values| !values.is_empty()));
        if customized {
            self.active_profile = (1..)
                .map(|index| format!("Profile {index}"))
                .find(|name| !self.profiles.keys().any(|key| key.eq_ignore_ascii_case(name)))
                .expect("a free profile name");
        }
        customized
    }

    /// Read saved settings without migrating anything. Updates use this while they
    /// own settings, and window restoration uses it before bootstrap takes the lock.
    pub fn read_saved(base: &Path) -> Result<Option<Self>> {
        let path = base.join("launcher-config.json");
        match fs::read(&path) {
            Ok(bytes) => {
                // serde_json rejects a UTF-8 byte order mark, which Windows editors add.
                let json = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
                serde_json::from_slice(json)
                    .map(Some)
                    .with_context(|| format!("Reading {}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("Opening {}", path.display())),
        }
    }

    pub fn load(base: &Path) -> Result<Self> {
        match Self::read_saved(base)? {
            Some(mut config) => {
                #[cfg(target_os = "linux")]
                crate::platform::Environment::capture().populate(&mut config)?;
                let beside = env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(Path::to_owned));
                let mut dirty = crate::platform::migrate_core(&mut config.paths, beside.as_deref());
                dirty |= crate::home::redirect_legacy_paths(base, &mut config.paths);
                let workers = config.launch.subrender_workers;
                if workers != 0 && !(5..=8).contains(&workers) {
                    config.launch.subrender_workers = workers.clamp(5, 8);
                    dirty = true;
                }
                if config.launch.rt != "hardware" {
                    config.launch.rt = "hardware".into();
                    dirty = true;
                }
                if !SUPPORTED_LANGUAGES.contains(&config.language.as_str()) {
                    config.language = default_language();
                    dirty = true;
                }
                if !SUPPORTED_GAME_LANGUAGES.contains(&config.launch.game_language.as_str()) {
                    config.launch.game_language = "auto".into();
                    dirty = true;
                }
                if !matches!(
                    config.prewarm_level.as_str(),
                    "essential" | "complete" | "complete-core"
                ) {
                    config.prewarm_level = "complete".into();
                    dirty = true;
                }
                if !matches!(config.prewarm_mode.as_str(), "gentle" | "quiet" | "fast") {
                    config.prewarm_mode = "quiet".into();
                    dirty = true;
                }
                if config.paths.game_dir.as_os_str().is_empty() {
                    if let Some(folder) = config.legacy_game_folder.take()
                        && !folder.as_os_str().is_empty()
                    {
                        config.paths.game_dir = folder;
                        dirty = true;
                    }
                } else {
                    config.legacy_game_folder = None;
                }
                let library_changed = config.sync_library();
                let roots_changed = crate::library::scan_roots(&mut config);
                if config.migrate_profiles() || library_changed || roots_changed || dirty {
                    let _ = config.save(base);
                }
                Ok(config)
            }
            None => {
                crate::platform::ready(base)?;
                Ok(Self::initial(base))
            },
        }
    }

    /// Checks every stored non-empty path before the frontend can save it.
    pub fn validate_paths(&self) -> Result<()> {
        let paths = &self.paths;
        for (key, path) in [
            ("gameDir", &paths.game_dir),
            ("larpExe", &paths.larp_exe),
            ("dataDir", &paths.data_dir),
            ("cacheDir", &paths.cache_dir),
            ("bindings", &paths.bindings),
            ("modsDir", &paths.mods_dir),
            ("shaderReplace", &paths.shader_replace),
        ] {
            if !path.as_os_str().is_empty() {
                validate_path(key, path)?;
            }
        }
        if self.launch.use_mfg_unlocker && !self.launch.mfg_unlocker.as_os_str().is_empty() {
            validate_path("mfgUnlocker", &self.launch.mfg_unlocker)?;
        }
        Ok(())
    }

    pub fn save(&self, base: &Path) -> Result<()> {
        self.validate()?;
        let mut normalized = self.clone();
        crate::home::redirect_legacy_paths(base, &mut normalized.paths);
        normalized.sync_library();
        normalized.validate()?;
        #[cfg(target_os = "linux")]
        let saved = &crate::platform::for_storage(&normalized);
        #[cfg(windows)]
        let saved = &normalized;
        let mut bytes = serde_json::to_vec_pretty(saved)?;
        bytes.push(b'\n');
        settings::atomic_write(&base.join("launcher-config.json"), &bytes)
    }

    pub fn validate(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        self.linux.overrides()?;
        for root in &self.library_roots {
            ensure!(!root.as_os_str().is_empty(), "A library root has no folder");
        }
        for copy in &self.library {
            ensure!(!copy.path.as_os_str().is_empty(), "A game copy has no folder");
            ensure!(
                matches!(copy.console.as_str(), "series-x" | "series-s"),
                "Choose a console for every game copy"
            );
            ensure!(
                copy.title.chars().count() <= crate::library::TITLE_LIMIT,
                "A copy name is too long"
            );
        }
        let options = &self.launch;
        ensure!(
            matches!(options.console.as_str(), "series-x" | "series-s"),
            "Choose a console"
        );
        ensure!(
            options.resolution == DEFAULT
                || SETTINGS.iter().any(|def| {
                    def.key == "resolution"
                        && def
                            .choices
                            .iter()
                            .any(|choice| choice.text == options.resolution)
                }),
            "Choose a supported resolution"
        );
        ensure!(
            matches!(
                options.dlss_preset.as_str(),
                "default" | "M" | "L" | "K" | "J" | "E" | "D" | "C" | "B" | "A"
            ),
            "Choose a supported DLSS preset"
        );
        ensure!(
            matches!(
                options.dlss_int8.as_str(),
                "off"
                    | "auto-precision"
                    | "auto-performance"
                    | "m-int8"
                    | "m-perf"
                    | "l-int8"
                    | "l-perf"
            ),
            "Choose a supported DLSS INT8 mode"
        );
        ensure!(
            matches!(options.rt.as_str(), "hardware" | "off"),
            "Choose a ray tracing mode"
        );
        ensure!(
            SUPPORTED_LANGUAGES.contains(&self.language.as_str()),
            "Choose a supported launcher language"
        );
        if let Some(gpu) = self
            .preferred_gpu
            .as_deref()
            .map(str::trim)
            .filter(|gpu| !gpu.is_empty())
        {
            ensure!(
                gpu.len() <= 512 && !gpu.chars().any(char::is_control),
                "Choose a supported graphics adapter"
            );
        }
        ensure!(
            SUPPORTED_GAME_LANGUAGES.contains(&options.game_language.as_str()),
            "Choose a supported game language"
        );
        ensure!(
            options.mip_bias.is_none_or(f32::is_finite),
            "Mip bias must be a finite number"
        );
        ensure!(
            matches!(options.prepare_mode.as_str(), "full" | "balanced" | "fast"),
            "Choose a supported shader preparation mode"
        );
        ensure!(
            matches!(
                self.prewarm_level.as_str(),
                "essential" | "complete" | "complete-core"
            ),
            "Choose a supported prewarm level"
        );
        ensure!(
            matches!(self.prewarm_mode.as_str(), "gentle" | "quiet" | "fast"),
            "Choose a supported prewarm mode"
        );
        ensure!(
            matches!(options.subrender_workers, 0 | 5..=8),
            "Choose Auto to match your CPU or select 5 to 8 rendering threads."
        );
        ensure!(
            matches!(
                options.handheld_profile.as_str(),
                "balanced" | "battery-saver" | "plugged-in"
            ),
            "Choose a supported handheld profile"
        );
        for (label, value) in [
            ("Stream budget", options.stream_budget),
            ("Card budget", options.card_budget),
        ] {
            ensure!(
                value.is_none_or(|amount| (1..=(u64::MAX >> 20)).contains(&amount)),
                "{label} must be a positive number of MB"
            );
        }
        ensure!(
            options
                .dstorage_cache_gb
                .is_none_or(|amount| amount <= (u64::MAX >> 30)),
            "DirectStorage cache cap is too large"
        );
        let optimizer = &self.optimizer;
        ensure!(
            matches!(optimizer.mode.as_str(), "" | "low" | "mid" | "high" | "custom"),
            "Choose a supported optimizer mode"
        );
        ensure!(
            matches!(optimizer.base_tier.as_str(), "" | "low" | "mid" | "high"),
            "Choose a supported optimizer base tier"
        );
        ensure!(
            optimizer
                .custom_name
                .as_ref()
                .is_none_or(|name| name.chars().count() <= 40 && !name.contains(char::is_control)),
            "Use a profile name of 1 to 40 characters."
        );
        ensure!(
            matches!(
                self.theme.preset.as_str(),
                "ember" | "obsidian" | "paper" | "zinc" | "chalk"
            ),
            "Unknown theme"
        );
        for (key, value) in &self.theme.colors {
            let digits = value.strip_prefix('#').unwrap_or("");
            ensure!(
                THEME_TOKENS.contains(&key.as_str())
                    && digits.len() == 6
                    && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
                "Invalid theme color {key}"
            );
        }
        Ok(())
    }
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "Choose an absolute path");
    // Keep the user-facing Windows path syntax for arguments and environment variables.
    Ok(path.to_owned())
}

fn is_in_source_tree(path: &Path) -> bool {
    // Test fixtures can live under the checkout when TMP is on the build drive.
    // Still check markers inside each fixture, including the path picker contract.
    #[cfg(test)]
    let temp = env::temp_dir().canonicalize().ok();
    let mut ancestors = path.ancestors();
    #[cfg(test)]
    let mut ancestors = ancestors.by_ref().take_while(|dir| Some(*dir) != temp.as_deref());
    ancestors.any(|dir| dir.join(".larp-root").is_file())
}

pub fn writable_dir(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    let parent = path
        .ancestors()
        .find(|dir| dir.exists())
        .context("This drive does not exist")?;
    let resolved = parent.canonicalize()?;
    ensure!(resolved.is_dir(), "{} is a file", parent.display());
    ensure!(
        !is_in_source_tree(&resolved),
        "Choose a folder outside the LARP source tree"
    );
    Ok(path)
}

pub fn data_dir(path: &Path) -> Result<PathBuf> {
    ensure!(
        !path.as_os_str().is_empty(),
        "Choose the data directory in Settings → Folders first."
    );
    let dir = writable_dir(path)?;
    writable_dir(&dir.join("7952987A"))?;
    Ok(dir)
}

/// A custom runner may have any name, including in the title directory.
/// Check both the saved name and the file it points at before launching (#1456).
pub fn validate_runner_target(path: &Path) -> Result<()> {
    let resolved = path.canonicalize().ok();
    check_runner_names(path, resolved.as_deref())
}

fn check_runner_names(path: &Path, resolved: Option<&Path>) -> Result<()> {
    const LAUNCHER: &str =
        "That is the launcher itself. Check the KOELSCH core in Settings → Folders.";
    for candidate in std::iter::once(path).chain(resolved) {
        if let Some(name) = candidate.file_name() {
            ensure!(
                !name.eq_ignore_ascii_case(GAME_EXE),
                "Check the KOELSCH core in Settings → Folders."
            );
            ensure!(
                !name.eq_ignore_ascii_case(LAUNCHER_EXE)
                    && !name.eq_ignore_ascii_case(LEGACY_LAUNCHER_EXE)
                    && !name.eq_ignore_ascii_case("larp-launcher.exe"),
                LAUNCHER
            );
        }
    }
    if let Some(given) = resolved
        && let Ok(current) = env::current_exe().and_then(|p| p.canonicalize())
    {
        ensure!(given != current, LAUNCHER);
    }
    Ok(())
}

pub fn validate_path(key: &str, path: &Path) -> Result<()> {
    match key {
        "gameDir" => {
            let dir = absolute(path)?;
            crate::library::detect_game_folder(&dir)?;
        }
        "larpExe" => {
            ensure!(
                absolute(path)?.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
                "Check the KOELSCH core in Settings → Folders."
            );
            validate_runner_target(path)?;
        }
        "dataDir" => {
            data_dir(path)?;
        }
        "cacheDir" => {
            writable_dir(path)?;
        }
        "modsDir" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a mods folder"
            );
        }
        "shaderReplace" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a shader replacement folder"
            );
        }
        "bindings" | "mfgUnlocker" => {
            let ext = if key == "bindings" { "ini" } else { "dll" };
            ensure!(
                path.as_os_str().is_empty()
                    || (absolute(path)?.is_file()
                        && path
                            .extension()
                            .is_some_and(|given| given.eq_ignore_ascii_case(ext))),
                "Select an existing .{ext} file"
            );
        }
        _ => anyhow::bail!("Unknown path field"),
    }
    Ok(())
}

/// Move a saved legacy core path (`larp.exe` or `vodka.exe`) to its sibling
/// `koelsch.exe` when that file exists. Shared by Windows and Linux startup.
pub fn migrate_legacy_core(paths: &mut Paths) -> bool {
    let saved = paths.larp_exe.file_name().and_then(|n| n.to_str());
    let is_larp = saved.is_some_and(|n| n.eq_ignore_ascii_case("larp.exe"));
    let is_legacy = is_larp
        || saved.is_some_and(|n| n.eq_ignore_ascii_case(LEGACY_CORE_EXE));
    if is_legacy
        && let Some(parent) = paths.larp_exe.parent()
    {
        let core = parent.join(CORE_EXE);
        if core.is_file() {
            paths.larp_exe = core;
            return true;
        }
        if is_larp {
            let legacy = parent.join(LEGACY_CORE_EXE);
            if legacy.is_file() {
                paths.larp_exe = legacy;
                return true;
            }
        }
    }
    false
}

#[cfg(any(windows,test))]
pub fn migrate_core_exe(paths: &mut Paths, beside: Option<&Path>) -> bool {
    let migrated = migrate_legacy_core(paths);
    let legacy = paths
        .larp_exe
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.eq_ignore_ascii_case(LEGACY_CORE_EXE) || name.eq_ignore_ascii_case("larp.exe")
        });
    let missing = paths.larp_exe.as_os_str().is_empty() || !paths.larp_exe.is_file();
    // An old launcher configuration can point at a detached legacy core (for
    // example %LOCALAPPDATA%\VODKA\vodka.exe) that lacks newer subcommands.
    // Prefer the koelsch.exe shipped beside this launcher when one exists.
    if (legacy || missing)
        && let Some(dir) = beside
    {
        let core = dir.join(CORE_EXE);
        if core.is_file() {
            paths.larp_exe = core;
            return true;
        }
        if missing {
            let fallback = dir.join(LEGACY_CORE_EXE);
            if fallback.is_file() {
                paths.larp_exe = fallback;
                return true;
            }
        }
    }
    migrated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_check_uses_both_selected_and_resolved_names() {
        let alias = Path::new("custom-runner.exe");
        let game = Path::new(GAME_EXE);
        let launcher = Path::new("VODKA-Launcher.exe");
        assert!(check_runner_names(alias, Some(game)).is_err());
        assert!(check_runner_names(game, Some(alias)).is_err());
        assert!(check_runner_names(alias, Some(launcher)).is_err());
        assert!(check_runner_names(launcher, None).is_err());
        assert!(check_runner_names(alias, Some(Path::new(CORE_EXE))).is_ok());
    }

    #[test]
    fn playstation_input_migrates_the_checkbox_and_round_trips_one_choice() {
        use PlayStationInput::{Auto, Native, Sdl};
        for (json, expected) in [
            (r#"{}"#, Auto),
            (r#"{"launch":{}}"#, Auto),
            (r#"{"launch":{"dsPreferNative":false}}"#, Auto),
            (r#"{"launch":{"dsPreferNative":true}}"#, Native),
            (r#"{"launch":{"dsPreferNative":true,"dsInput":"sdl"}}"#, Sdl),
            (r#"{"launch":{"dsInput":"auto","dsPreferNative":true}}"#, Auto),
        ] {
            let config: Config = serde_json::from_str(json).unwrap();
            assert_eq!(config.launch.ds_input, expected);
        }
        let mut config = Config::default();
        config.launch.ds_triggers = false;
        config.launch.ds_haptics = false;
        config.launch.ds_trigger_strength = "weak".into();
        config.launch.ds_lightbar = "amber".into();
        for (mode, value) in [(Native, "native"), (Sdl, "sdl"), (Auto, "auto")] {
            config.launch.ds_input = mode;
            config.validate().unwrap();
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["launch"]["dsInput"], value);
            assert!(saved["launch"].get("dsPreferNative").is_none());
            assert_eq!(serde_json::from_value::<Config>(saved).unwrap(), config);
        }
    }

    #[test]
    fn old_configs_keep_full_preparation_and_modes_round_trip() {
        let mut config: Config = serde_json::from_str(r#"{"launch": {"lazyPipelines": true}}"#).unwrap();
        assert_eq!(config.launch.prepare_mode, "full");
        for mode in ["fast", "balanced", "full"] {
            config.launch.prepare_mode = mode.into();
            config.validate().unwrap();
            let saved = serde_json::to_value(&config).unwrap();
            assert_eq!(saved["launch"]["prepareMode"], mode);
            let restored = serde_json::from_value::<Config>(saved).unwrap();
            assert_eq!(restored.launch.prepare_mode, mode);
            assert!(restored.launch.lazy_pipelines);
        }
        config.launch.prepare_mode = "unsupported".into();
        assert!(config.validate().is_err());
    }

    #[test]
    fn seeds_default_for_new_users_and_preserves_legacy_settings_in_profile_one() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::load(dir.path()).unwrap().active_profile, "Default");
        let data = dir.path().join("data");
        let path = settings::path(&data);
        settings::atomic_write(&path, b"[picture]\nupscaler = dlss\n").unwrap();
        let legacy = serde_json::json!({ "paths": { "dataDir": data }, "launch": { "vsync": true } });
        fs::write(dir.path().join("launcher-config.json"), legacy.to_string()).unwrap();

        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.active_profile, "Profile 1");
        assert!(loaded.launch.vsync);
        assert!(!loaded.profiles.contains_key("Default"));
        assert_eq!(settings::load(&data).unwrap()["upscaler"], "dlss");
        assert_eq!(Config::load(dir.path()).unwrap(), loaded);
    }

    #[test]
    fn migrates_launch_or_ini_customizations_independently_and_skips_local_paths() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        let file = base.join("launcher-config.json");
        let data = base.join("data");
        for (launch, ini, expected) in [
            (serde_json::json!({"mfgUnlocker":"local.dll"}), "", "Default"),
            (serde_json::json!({"mipBias":-0.5}), "", "Profile 1"),
            (serde_json::json!({}), "frame_warp = on\n", "Profile 1"),
        ] {
            settings::atomic_write(&settings::path(&data), ini.as_bytes()).unwrap();
            fs::write(&file, serde_json::json!({"paths":{"dataDir":data},"launch":launch}).to_string()).unwrap();
            let loaded = Config::load(base).unwrap();
            assert_eq!(loaded.active_profile, expected);
            assert_eq!(Config::load(base).unwrap(), loaded);
        }
    }

    #[test]
    fn dlss_int8_defaults_to_off_and_validates_modes() {
        let mut config: Config =
            serde_json::from_str(r#"{"launch": {"dlssPreset": "K"}}"#).unwrap();
        assert_eq!(config.launch.dlss_int8, "off");
        for mode in [
            "off",
            "auto-precision",
            "auto-performance",
            "m-int8",
            "m-perf",
            "l-int8",
            "l-perf",
        ] {
            config.launch.dlss_int8 = mode.into();
            config.validate().unwrap();
        }
        config.launch.dlss_int8 = "unsupported".into();
        assert_eq!(
            config.validate().unwrap_err().to_string(),
            "Choose a supported DLSS INT8 mode"
        );
    }

    #[test]
    fn launcher_language_follows_windows_unless_explicitly_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-config.json");
        for (json, expected) in [
            ("{}", "auto"),
            (r#"{"language":"en"}"#, "en"),
            (r#"{"language":"ar"}"#, "ar"),
            (r#"{"language":"ja"}"#, "ja"),
            (r#"{"language":"unknown"}"#, "auto"),
        ] {
            fs::write(&path, json).unwrap();
            let config = Config::load(dir.path()).unwrap();
            assert_eq!(config.language, expected);
            assert_eq!(config.launch.game_language, "auto");
            config.validate().unwrap();
        }
    }

    #[test]
    fn loads_a_config_saved_with_a_utf8_bom() {
        // Windows PowerShell and older Notepad write UTF-8 with a byte order mark.
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            "\u{feff}{\"language\":\"de\",\"launch\":{\"console\":\"series-x\"}}",
        )
        .unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.language, "de");
        assert_eq!(loaded.launch.console, "series-x");
    }

    #[test]
    fn migrates_legacy_rt_off_to_hardware() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            r#"{"launch": {"rt": "off"}}"#,
        )
        .unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.launch.rt, "hardware");
    }

    #[test]
    fn migrates_legacy_larp_and_vodka_exe_to_koelsch_exe() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("larp.exe");
        let vodka = dir.path().join("vodka.exe");
        let koelsch = dir.path().join(CORE_EXE);
        fs::write(&legacy, b"old").unwrap();
        fs::write(&vodka, b"new").unwrap();
        let mut paths = Paths {
            larp_exe: vodka.clone(),
            ..Paths::default()
        };
        assert!(!migrate_core_exe(&mut paths, None));
        fs::write(&koelsch, b"newest").unwrap();
        assert!(migrate_core_exe(&mut paths, None));
        assert_eq!(paths.larp_exe, koelsch);
        paths.larp_exe = legacy;
        assert!(migrate_core_exe(&mut paths, None));
        assert_eq!(paths.larp_exe, dir.path().join(CORE_EXE));
    }

    #[test]
    fn migrates_detached_legacy_core_to_bundled_koelsch() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let old = root.join("VODKA");
        let install = root.join("KOELSCH");
        fs::create_dir(&old).unwrap();
        fs::create_dir(&install).unwrap();
        fs::write(old.join("vodka.exe"), b"old").unwrap();
        fs::write(install.join(CORE_EXE), b"new").unwrap();
        for name in ["vodka.exe", "larp.exe"] {
            let mut paths = Paths {
                larp_exe: old.join(name),
                ..Paths::default()
            };
            assert!(migrate_core_exe(&mut paths, Some(&install)));
            assert_eq!(paths.larp_exe, install.join(CORE_EXE));
        }
    }

    #[test]
    fn config_round_trips_paths_launch_and_palette() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::initial(dir.path());
        config.active_profile = "Profile 1".into();
        config.launch.resolution = "2560x1440".into();
        config.launch.card_budget = Some(6144);
        config.theme.preset = "paper".into();
        config
            .theme
            .colors
            .insert("accent".into(), "#333333".into());
        config.save(dir.path()).unwrap();
        assert_eq!(Config::load(dir.path()).unwrap(), config);
        config
            .theme
            .colors
            .insert("accent".into(), "#xyzxyz".into());
        assert!(config.save(dir.path()).is_err());
        assert_eq!(
            Config::load(dir.path()).unwrap().theme.colors["accent"],
            "#333333"
        );
    }

    #[cfg(windows)]
    #[test]
    fn existing_subdir_finds_portable_folders_only_when_present() {
        let install = tempfile::tempdir().unwrap();
        fs::create_dir(install.path().join("cache")).unwrap();
        fs::write(install.path().join("data"), b"").unwrap();

        assert_eq!(
            crate::platform::existing_subdir(install.path(), "cache"),
            Some(install.path().join("cache"))
        );
        assert_eq!(
            crate::platform::existing_subdir(install.path(), "data"),
            None,
            "a file is not a folder"
        );
        assert_eq!(crate::platform::existing_subdir(install.path(), "missing"), None);
        assert_eq!(
            crate::platform::existing_subdir(Path::new(""), "src"),
            None,
            "an unset directory never resolves against the working directory"
        );
    }
}
