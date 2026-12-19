//! `koelsch warm` / `koelsch warm --known`: dynamic manifest-driven shader and
//! pipeline prewarm with cooperative pause / resume / cancel.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;

use super::control::WarmControl;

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
pub(crate) fn warm_threads(jobs: Option<usize>, logical: usize) -> usize {
    let reserve = if logical <= 4 { 1 } else { 2 };
    let mut ceiling = logical.saturating_sub(reserve).clamp(1, 24);
    if std::env::var_os("LARP_HANDHELD").is_some() {
        let profile = std::env::var("LARP_HANDHELD_PROFILE").ok();
        if let Some(cap) = handheld_cap(profile.as_deref()) {
            ceiling = ceiling.min(cap);
        }
    }
    jobs.map_or(ceiling, |n| n.clamp(1, ceiling))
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

pub fn warm(
    paths: Vec<PathBuf>,
    known: bool,
    jobs: Option<usize>,
    control: Option<PathBuf>,
) -> Result<()> {
    let cfg = larp_core::Config::load()?;
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = warm_threads(jobs, logical);
    let control_path = control_path(control)?;
    if let Some(parent) = control_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&control_path, b"run\n");
    let control = Arc::new(WarmControl::new(control_path));

    if known {
        println!("mode         quick (known shaders)");
        println!("workers      {threads} (of {logical} logical processors)");
        let result = super::prepare::warm_known(paths, Some(threads), Arc::clone(&control));
        if control.cancelled() {
            println!("WARM_STATE cancelled");
            return Ok(());
        }
        return result;
    }

    let cache_dir = cfg.cache_subdir("shaders")?;
    let settings = super::prepare::settings_path(&cfg, &paths);
    larp_hle::settings::prepare_screen_effects(&settings);
    larp_hle::modules::d3d12x::use_shader_cache(cache_dir.clone());
    larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    // Select the same hardware host/device limits and translation settings as
    // Play before the warm manifest identity and pipeline blobs are computed.
    let _host = larp_gpu::shader_cache::pipeline_host().map_err(anyhow::Error::msg)?;
    let total = larp_gpu::pipeline::warm::manifest_pipeline_total();
    if total == 0 {
        anyhow::bail!(
            "No pipeline manifest found in {}. Run the game once to record its pipeline manifest, or use `warm --known`.",
            cache_dir.with_file_name("pipelines").display()
        );
    }

    println!("cache_dir    {}", cache_dir.display());
    println!("mode         full (active pipeline manifest: {} pipelines)", total);
    println!("workers      {threads} (of {logical} logical processors)");
    println!("WARM_READY   {total}");
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let start = Instant::now();
    let last_print = Mutex::new(Instant::now() - Duration::from_secs(1));
    let verbose = std::env::var_os("KOELSCH_WARM_VERBOSE").is_some();
    let progress_control = Arc::clone(&control);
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
        let _ = std::io::Write::flush(&mut std::io::stdout());
    };
    let checkpoint_control = Arc::clone(&progress_control);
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
    if outcome.cancelled || control.cancelled() {
        println!("WARM_STATE cancelled");
    } else {
        println!("WARM_STATE finished");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_workers_leave_one_or_two_threads_free() {
        assert_eq!(warm_threads(None, 4), 3);
        assert_eq!(warm_threads(None, 8), 6);
        assert_eq!(warm_threads(None, 32), 24);
        assert_eq!(warm_threads(Some(64), 32), 24);
        assert_eq!(warm_threads(Some(1), 2), 1);
        assert_eq!(warm_threads(Some(0), 16), 1);
    }
}
