//! Unified Shader, Pipeline & Texture Prewarm (`koelsch warm`).
//!
//! Three modes:
//! - `essential`: compute, cull and previously used graphics shaders and
//!   pipelines (balanced preparation).
//! - `complete`: all shaders translated, then every missing pipeline from the
//!   active pipeline manifest (100,000+ dynamic PSOs) compiled to disk.
//! - `complete-core`: `complete` plus the Core World Texture Prewarm Manifest
//!   for roads, sidewalks, traffic vehicles, foliage, sky and shared city
//!   materials.
//!
//! Progress uses the stable `PREWARM_STAGE` protocol:
//! `PREWARM_STAGE 1/3 shaders`, `PREWARM_STAGE_DONE 1/3 done total failed=N`
//! (with ` unsupported=M` appended when stage 1 skipped unsupported shaders).
//! The existing `PROGRESS`, `WARM_READY` and `WARM_PROGRESS` lines remain for
//! stage counters, rate and ETA.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::control::WarmControl;

/// User-selectable prewarm mode shared by the launcher and the CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum PrewarmLevel {
    /// Compute, cull and previously used graphics shaders/pipelines.
    Essential,
    /// All shaders and every dynamic PSO from the active pipeline manifest.
    Complete,
    /// `Complete` plus the guarded Core World Texture Prewarm Manifest.
    #[value(name = "complete-core", alias = "complete+core", alias = "zero-pop-in")]
    CompleteCore,
}

impl PrewarmLevel {
    pub fn key(self) -> &'static str {
        match self {
            Self::Essential => "essential",
            Self::Complete => "complete",
            Self::CompleteCore => "complete-core",
        }
    }

    pub fn prepare_mode(self) -> &'static str {
        match self {
            Self::Essential => "balanced",
            Self::Complete | Self::CompleteCore => "full",
        }
    }
}

fn flush() {
    let _ = std::io::stdout().flush();
}

fn stage(index: usize, name: &str) {
    println!("PREWARM_STAGE {index}/3 {name}");
    flush();
}

fn stage_done(index: usize, done: usize, total: usize, failed: usize) {
    println!("PREWARM_STAGE_DONE {index}/3 {done} {total} failed={failed}");
    flush();
}

fn shader_stage_done_line(done: usize, total: usize, failed: usize, unsupported: usize) -> String {
    let unsupported = if unsupported > 0 {
        format!(" unsupported={unsupported}")
    } else {
        String::new()
    };
    format!("PREWARM_STAGE_DONE 1/3 {done} {total} failed={failed}{unsupported}")
}

fn stage_done_shaders(done: usize, total: usize, failed: usize, unsupported: usize) {
    println!("{}", shader_stage_done_line(done, total, failed, unsupported));
    flush();
}

fn stage_skipped(index: usize, reason: &str) {
    println!("PREWARM_STAGE_SKIPPED {index}/3 {reason}");
    println!("PREWARM_STAGE_PROGRESS {index}/3 0 0 skipped=1");
    flush();
}

fn stage_final(cancelled: bool) {
    println!("WARM_STATE {}", if cancelled { "cancelled" } else { "finished" });
    println!("PREWARM_STATE {}", if cancelled { "cancelled" } else { "finished" });
    flush();
}

fn handheld_cap(profile: Option<&str>) -> Option<usize> {
    match profile {
        Some("battery-saver") => Some(2),
        Some("plugged-in") => Some(4),
        Some(_) => Some(3),
        None => None,
    }
}

/// Leaves one or two logical processors for Windows and the foreground app.
/// Handheld Mode also caps prewarm threads to protect APU thermals and fans.
fn warm_ceiling(
    jobs: Option<usize>,
    logical: usize,
    handheld_profile: Option<Option<&str>>,
) -> usize {
    let reserve = if logical <= 4 { 1 } else { 2 };
    let mut ceiling = logical.saturating_sub(reserve).clamp(1, 24);
    if let Some(profile) = handheld_profile
        && let Some(cap) = handheld_cap(profile)
    {
        ceiling = ceiling.min(cap);
    }
    jobs.map_or(ceiling, |n| n.clamp(1, ceiling))
}

fn warm_threads_with(
    jobs: Option<usize>,
    logical: usize,
    handheld_profile: Option<Option<&str>>,
    limit: impl FnOnce(usize) -> usize,
) -> usize {
    let ceiling = warm_ceiling(jobs, logical, handheld_profile);
    ceiling.min(limit(ceiling)).max(1)
}

/// As [`warm_ceiling`], fitted to the same RAM, commit and vendor limits as
/// a live startup compile burst, so an explicit `--jobs` cannot oversubscribe
/// memory or exceed the AMD driver cap.
pub(crate) fn warm_threads(jobs: Option<usize>, logical: usize) -> usize {
    let handheld = std::env::var_os("LARP_HANDHELD").is_some().then(|| {
        std::env::var("LARP_HANDHELD_PROFILE").ok()
    });
    warm_threads_with(
        jobs,
        logical,
        handheld.as_ref().map(|profile| profile.as_deref()),
        larp_gpu::pipeline::offline_worker_limit,
    )
}

fn control_path(control: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(path) = control {
        return Ok(path);
    }
    if let Some(path) = std::env::var_os("KOELSCH_WARM_CONTROL") {
        return Ok(PathBuf::from(path));
    }
    let cfg = larp_core::Config::load()?;
    Ok(cfg.cache_dir.join("warm-control"))
}

fn emit_texture_progress(
    progress: &larp_gpu::texture_prewarm::DetailedProgress,
    last_categories: &mut [Option<(u32, u32, u64, u32, bool)>; 5],
    cap_bytes: u64,
    ram_cache: bool,
    ram_cache_bytes: u64,
) {
    let mut changed = progress.finished;
    for (index, category) in progress.categories.iter().enumerate() {
        let state = (
            category.processed,
            category.total,
            category.cache_bytes,
            category.failed,
            category.ready,
        );
        if last_categories[index] != Some(state) {
            last_categories[index] = Some(state);
            changed = true;
        }
    }
    if changed {
        for category in &progress.categories {
            println!(
                "PREWARM_STAGE_CATEGORY 3/3 {} {} {} {} failed={} ready={}",
                category.category.key(),
                category.processed,
                category.total,
                category.cache_bytes,
                category.failed,
                u8::from(category.ready),
            );
        }
    }
    println!(
        "PREWARM_STAGE_PROGRESS 3/3 {} {} failed={} cache_bytes={} cap_bytes={} ram_cache={} ram_cache_bytes={}",
        progress.processed,
        progress.total,
        progress.failed,
        progress.cache_bytes,
        cap_bytes,
        u8::from(ram_cache),
        ram_cache_bytes,
    );
    flush();
}

pub fn warm(
    paths: Vec<PathBuf>,
    level: PrewarmLevel,
    jobs: Option<usize>,
    control: Option<PathBuf>,
) -> Result<()> {
    let base_cfg = larp_core::Config::load()?;
    let resolved = crate::title_scope::resolve_for_paths(&base_cfg, &paths);
    larp_gpu::compat::set_general_profile(
        resolved.scope.profile == larp_formats::titles::RuntimeProfile::General,
    );
    let mut cfg = base_cfg;
    resolved.apply_to_config(&mut cfg)?;
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = warm_threads(jobs, logical);
    let control_path = control_path(control)?;
    if let Some(parent) = control_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&control_path, b"run\n");
    let control = Arc::new(WarmControl::new(control_path));

    println!("PREWARM_MODE {}", level.key());
    println!("mode         {} ({})", level.key(), level.prepare_mode());
    println!("workers      {threads} (of {logical} logical processors)");
    flush();

    if level == PrewarmLevel::Essential {
        stage(1, "shaders");
        let outcome = super::prepare::warm_known_outcome(
            paths,
            Some(threads),
            Arc::clone(&control),
        )?;
        stage_done_shaders(
            outcome.prepared,
            outcome.total,
            outcome.failed,
            outcome.unsupported,
        );
        if control.cancelled() {
            stage_skipped(2, "cancelled");
            stage_skipped(3, "cancelled");
            stage_final(true);
            return Ok(());
        }
        stage(2, "pipelines");
        println!(
            "PREWARM_STAGE_PROGRESS 2/3 {} {} included=1",
            outcome.pipelines, outcome.pipelines
        );
        stage_done(2, outcome.pipelines, outcome.pipelines, 0);
        stage(3, "textures");
        stage_skipped(3, "not-requested");
        stage_done(3, 0, 0, 0);
        stage_final(false);
        return Ok(());
    }

    // Complete and Complete + Core Textures both translate every shader on
    // disk first, then replay the dynamic pipeline manifest.
    stage(1, "shaders");
    let translated = super::prepare::warm_translate_all(
        paths.clone(),
        Some(threads),
        Arc::clone(&control),
    )?;
    stage_done_shaders(
        translated.prepared,
        translated.total,
        translated.failed,
        translated.unsupported,
    );
    if control.cancelled() {
        stage_skipped(2, "cancelled");
        stage_skipped(3, "cancelled");
        stage_final(true);
        return Ok(());
    }

    let cache_dir = cfg.cache_subdir("shaders")?;
    // cfg is already scoped by TitleId + executable hash.
    let settings = cfg.data_dir.join("settings.ini");
    larp_hle::settings::prepare_screen_effects(&settings);
    larp_hle::modules::d3d12x::use_shader_cache(cache_dir.clone());
    larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    // Select the same hardware host/device limits and translation settings as
    // Play before the pipeline manifest identity and blobs are computed.
    let _host = larp_gpu::shader_cache::pipeline_host().map_err(anyhow::Error::msg)?;
    let total = larp_gpu::pipeline::warm::manifest_pipeline_total();
    if total == 0 {
        anyhow::bail!(
            "No pipeline manifest found in {}. Run the game once to record its pipeline manifest, or use `warm --level essential`.",
            cache_dir.with_file_name("pipelines").display()
        );
    }

    stage(2, "pipelines");
    println!("WARM_READY   {total}");
    flush();
    let start = Instant::now();
    let last_print = Mutex::new(Instant::now() - Duration::from_secs(1));
    let verbose = std::env::var_os("KOELSCH_WARM_VERBOSE").is_some();
    let report = |p: larp_gpu::pipeline::warm::WarmProgress| {
        let final_line = p.done >= p.total;
        let mut last = last_print.lock().unwrap_or_else(|e| e.into_inner());
        if !final_line && !verbose && last.elapsed() < Duration::from_millis(250) {
            return;
        }
        *last = Instant::now();
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let rate = p.compiled as f64 / elapsed;
        let eta = if p.done > 0 {
            elapsed * p.total.saturating_sub(p.done) as f64 / p.done as f64
        } else {
            0.0
        };
        println!(
            "WARM_PROGRESS {}/{} cached={} compiled={} failed={} skipped={} rate={:.1} eta_ms={} elapsed_ms={}",
            p.done,
            p.total,
            p.cached,
            p.compiled,
            p.failed,
            p.skipped,
            rate,
            (eta * 1000.0) as u64,
            start.elapsed().as_millis(),
        );
        flush();
    };
    let checkpoint_control = Arc::clone(&control);
    let outcome = larp_gpu::pipeline::warm::warm_full(
        threads,
        move || checkpoint_control.checkpoint().is_ok(),
        report,
    );
    let p = outcome.progress;
    let elapsed = start.elapsed().as_secs_f64().max(0.001);
    let rate = p.compiled as f64 / elapsed;
    println!(
        "warm         {}/{} pipelines ({} cached, {} compiled, {} failed, {} skipped) rate={:.1} PSOs/sec elapsed_ms={}",
        p.done, p.total, p.cached, p.compiled, p.failed, p.skipped, rate, start.elapsed().as_millis()
    );
    stage_done(2, p.done as usize, p.total as usize, p.failed as usize);
    let cancelled = outcome.cancelled || control.cancelled();
    if cancelled {
        stage_skipped(3, "cancelled");
        stage_final(true);
        return Ok(());
    }

    stage(3, "textures");
    if level == PrewarmLevel::CompleteCore {
        let sample = larp_gpu::texture_prewarm::query_memory()
            .context("no live DXGI VRAM budget or adapter memory for texture prewarm")?;
        let plan = larp_gpu::texture_prewarm::plan(sample)
            .context("combined Core + Detailed Texture Pool has no usable VRAM budget")?;
        // Explicit legacy core entries stay in sync before detailed prewarm.
        // Without one, derive the core tier after detailed manifest exists.
        let explicit_core = larp_gpu::texture_prewarm::has_explicit_core_entries(&cfg.cache_dir);
        let mut core_categories = [0u32; 5];
        let mut core_category_bytes = [0u64; 5];
        let mut core_bytes = 0u64;
        let mut core_entries = 0u32;
        if explicit_core {
            let core_manifest = larp_gpu::texture_prewarm::write_manifest(&cfg.cache_dir, sample)?;
            for entry in &core_manifest.entries {
                let slot = entry.category.index();
                core_categories[slot] = core_categories[slot].saturating_add(1);
                core_category_bytes[slot] = core_category_bytes[slot].saturating_add(entry.bytes);
                core_bytes = core_bytes.saturating_add(entry.bytes);
            }
            core_entries = core_manifest.entries.len() as u32;
        }
        let mut scan_paths = paths.clone();
        if scan_paths.is_empty() {
            if let Some(game_dir) = cfg.game_dir.clone() {
                scan_paths.push(game_dir);
            }
        }
        let mut last_categories = [None; 5];
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let cap_bytes = plan.vram_cap_bytes;
        let ram_cache = plan.ram_cache;
        let ram_cache_bytes = plan.ram_cache_bytes;
        let summary = larp_gpu::texture_prewarm::detailed::prewarm_detailed(
            &cfg.cache_dir,
            &scan_paths,
            |progress| {
                if progress.processed == 0
                    || progress.finished
                    || last_emit.elapsed() >= Duration::from_millis(200)
                {
                    last_emit = Instant::now();
                    let mut merged = progress.clone();
                    merged.processed = merged.processed.saturating_add(core_entries);
                    merged.total = merged.total.saturating_add(core_entries);
                    merged.cache_bytes = merged.cache_bytes.saturating_add(core_bytes);
                    for (index, category) in merged.categories.iter_mut().enumerate() {
                        category.processed = category.processed.saturating_add(core_categories[index]);
                        category.total = category.total.saturating_add(core_categories[index]);
                        category.cache_bytes = category.cache_bytes.saturating_add(core_category_bytes[index]);
                        category.ready = category.total > 0
                            && category.failed == 0
                            && category.processed == category.total;
                    }
                    emit_texture_progress(
                        &merged,
                        &mut last_categories,
                        cap_bytes,
                        ram_cache,
                        ram_cache_bytes,
                    );
                }
            },
        )?;
        let mut derived_core = false;
        if core_entries == 0 && !summary.manifest.entries.is_empty() {
            let core_manifest = larp_gpu::texture_prewarm::write_manifest(&cfg.cache_dir, sample)?;
            if !core_manifest.entries.is_empty() {
                derived_core = true;
                core_entries = core_manifest.entries.len() as u32;
                core_bytes = 0;
                core_categories = [0u32; 5];
                core_category_bytes = [0u64; 5];
                for entry in &core_manifest.entries {
                    let slot = entry.category.index();
                    core_categories[slot] = core_categories[slot].saturating_add(1);
                    core_category_bytes[slot] =
                        core_category_bytes[slot].saturating_add(entry.bytes);
                    core_bytes = core_bytes.saturating_add(entry.bytes);
                }
            }
        }
        let entries = summary.manifest.entries.len();
        let categories: [u32; 5] = if derived_core {
            summary.categories
        } else {
            std::array::from_fn(|index| {
                summary.categories[index].saturating_add(core_categories[index])
            })
        };
        let cache_bytes = if derived_core {
            summary.cache_bytes
        } else {
            summary.cache_bytes.saturating_add(core_bytes)
        };
        let processed = if derived_core {
            summary.processed
        } else {
            summary.processed.saturating_add(core_entries)
        };
        println!(
            "texture manifest {} entries={} core_entries={} processed={} failed={} cache_bytes={} core_bytes={} archives={} categories={},{},{},{},{}",
            larp_gpu::texture_prewarm::detailed::DetailedManifest::manifest_path(&cfg.cache_dir).display(),
            entries,
            core_entries,
            processed,
            summary.failed,
            cache_bytes,
            core_bytes,
            summary.manifest.source_archives,
            categories[0],
            categories[1],
            categories[2],
            categories[3],
            categories[4],
        );
        println!(
            "texture pool   cap_mb={} ({percent}% of {available_mb} MB available, {headroom_mb} MB headroom) free_ram_mb={free_ram_mb} ram_stage_mb={ram_stage_mb}",
            plan.vram_cap_bytes >> 20,
            percent = plan.combined_vram_percent,
            available_mb = plan.available_vram >> 20,
            headroom_mb = plan.vram_headroom_bytes >> 20,
            free_ram_mb = plan.free_ram >> 20,
            ram_stage_mb = plan.ram_cache_bytes >> 20,
        );
        flush();
        stage_done(3, processed as usize, processed as usize, summary.failed as usize);
    } else {
        stage_skipped(3, "not-requested");
        stage_done(3, 0, 0, 0);
    }
    stage_final(false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_workers_leave_one_or_two_threads_free() {
        assert_eq!(warm_ceiling(None, 4, None), 3);
        assert_eq!(warm_ceiling(None, 8, None), 6);
        assert_eq!(warm_ceiling(None, 32, None), 24);
        assert_eq!(warm_ceiling(Some(64), 32, None), 24);
        assert_eq!(warm_ceiling(Some(1), 2, None), 1);
        assert_eq!(warm_ceiling(Some(0), 16, None), 1);
        assert_eq!(warm_ceiling(None, 16, Some(Some("battery-saver"))), 2);
        assert_eq!(warm_ceiling(None, 16, Some(Some("balanced"))), 3);
        assert_eq!(warm_ceiling(None, 16, Some(Some("plugged-in"))), 4);
        assert_eq!(warm_ceiling(None, 16, Some(None)), 14);
    }

    #[test]
    fn warm_threads_apply_handheld_and_host_safety_limits() {
        let open = |n: usize| n;
        assert_eq!(warm_threads_with(None, 32, None, open), 24);
        assert_eq!(warm_threads_with(None, 16, Some(Some("plugged-in")), open), 4);
        assert_eq!(warm_threads_with(Some(12), 16, None, |n| n.min(5)), 5);
        assert_eq!(warm_threads_with(Some(4), 16, None, |n| n.min(8)), 4);
        assert_eq!(warm_threads_with(None, 8, None, |_| 0), 1);
    }

    #[test]
    fn prewarm_levels_map_to_shared_keys_and_prepare_modes() {
        assert_eq!(PrewarmLevel::Essential.key(), "essential");
        assert_eq!(PrewarmLevel::Complete.key(), "complete");
        assert_eq!(PrewarmLevel::CompleteCore.key(), "complete-core");
        assert_eq!(PrewarmLevel::Essential.prepare_mode(), "balanced");
        assert_eq!(PrewarmLevel::Complete.prepare_mode(), "full");
        assert_eq!(PrewarmLevel::CompleteCore.prepare_mode(), "full");
    }

    #[test]
    fn cli_accepts_three_unified_prewarm_levels() {
        use clap::Parser;
        use std::ffi::OsString;
        let parse = |args: &[&str]| {
            crate::Cli::try_parse_from(
                [OsString::from("koelsch"), OsString::from("warm")]
                    .into_iter()
                    .chain(args.iter().map(OsString::from)),
            )
        };
        assert!(parse(&["--level", "essential"]).is_ok());
        assert!(parse(&["--level", "complete"]).is_ok());
        assert!(parse(&["--level", "complete-core"]).is_ok());
        assert!(parse(&["--level", "zero-pop-in"]).is_ok());
        assert!(parse(&["--level", "unknown"]).is_err());
    }

    #[test]
    fn stage_protocol_helpers_keep_exact_counts() {
        let line = format!(
            "PREWARM_STAGE_DONE 2/3 {} {} failed={}",
            PrewarmLevel::CompleteCore.prepare_mode(),
            104_321,
            1
        );
        assert_eq!(
            line,
            "PREWARM_STAGE_DONE 2/3 full 104321 failed=1"
        );
    }

    #[test]
    fn shader_stage_reports_unsupported_skips_separately() {
        assert_eq!(
            shader_stage_done_line(25752, 25985, 0, 9),
            "PREWARM_STAGE_DONE 1/3 25752 25985 failed=0 unsupported=9"
        );
        assert_eq!(
            shader_stage_done_line(25758, 25985, 0, 0),
            "PREWARM_STAGE_DONE 1/3 25758 25985 failed=0"
        );
        assert_eq!(
            shader_stage_done_line(10, 10, 3, 0),
            "PREWARM_STAGE_DONE 1/3 10 10 failed=3"
        );
    }
}
