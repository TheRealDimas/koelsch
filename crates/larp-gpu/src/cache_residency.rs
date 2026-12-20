//! Keeps critical shader and pipeline cache files in the process working set.
//!
//! Called once at startup after the caches are populated and before the title
//! runs. With plenty of physical RAM (`>= 16 GiB` total and `>= 8 GiB` free),
//! a bounded set of cache files is mapped read-only, touched for residency,
//! and locked best-effort with `VirtualLock`. The process minimum working set
//! is then raised with `QUOTA_LIMITS_HARDWS_MIN_ENABLE` so Windows does not
//! trim those active pages mid-drive. Every step is best-effort: startup never
//! fails because of it.

use std::path::{Path, PathBuf};

pub(crate) const MIN_TOTAL_RAM: u64 = 16 << 30;
pub(crate) const MIN_AVAIL_RAM: u64 = 8 << 30;
pub(crate) const TOTAL_BUDGET_BYTES: u64 = 256 << 20;
pub(crate) const MAX_FILE_BYTES: u64 = 128 << 20;
pub(crate) const MAX_FILES: usize = 32768;
const MAX_DEPTH: usize = 8;

pub(crate) fn ram_allows_residency(total: Option<u64>, available: Option<u64>) -> bool {
    matches!((total, available), (Some(t), Some(a)) if t >= MIN_TOTAL_RAM && a >= MIN_AVAIL_RAM)
}

fn extension_allowed(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "json" | "bin" | "dxil" | "cache" | "pso" | "idx" | "dat" | "inv" | "blob" | "manifest"
    )
}

pub(crate) fn eligible_cache_file(path: &Path, len: u64) -> bool {
    if len == 0 || len > MAX_FILE_BYTES {
        return false;
    }
    if extension_allowed(path) {
        return true;
    }
    // Pipeline blobs and shader cache entries are named by a hash with no
    // extension, for example `pipelines/blobs/ab/<30 hex>` and
    // `shaders/ab/<62 hex>`.
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    path.extension().is_none()
        && name.len() >= 8
        && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn priority(path: &Path) -> u8 {
    let text = path.to_string_lossy().to_ascii_lowercase();
    if text.contains("pipelines") {
        0
    } else if text.contains("shaders") {
        1
    } else if text.contains("manifest") {
        2
    } else {
        3
    }
}

pub(crate) fn select_files(
    mut candidates: Vec<(PathBuf, u64)>,
    budget: u64,
) -> Vec<(PathBuf, u64)> {
    candidates.retain(|(path, len)| eligible_cache_file(path, *len));
    candidates.sort_by(|a, b| priority(&a.0).cmp(&priority(&b.0)).then_with(|| a.0.cmp(&b.0)));
    let mut selected = Vec::new();
    let mut used = 0u64;
    for (path, len) in candidates {
        if selected.len() >= MAX_FILES {
            break;
        }
        if used.saturating_add(len) > budget {
            continue;
        }
        used += len;
        selected.push((path, len));
    }
    selected
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, u64)>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&path, depth + 1, out);
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
        {
            let len = meta.len();
            if eligible_cache_file(&path, len) {
                out.push((path, len));
            }
        }
    }
}

fn collect_candidates(cache_dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut candidates = Vec::new();
    walk(cache_dir, 0, &mut candidates);
    candidates
}

#[derive(Default)]
struct WarmSummary {
    files: usize,
    bytes: u64,
    locked_bytes: u64,
}

#[cfg(windows)]
struct ResidentView {
    base: *mut core::ffi::c_void,
    len: usize,
    locked: bool,
}

#[cfg(windows)]
unsafe impl Send for ResidentView {}

#[cfg(windows)]
impl Drop for ResidentView {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Memory::{
            MEMORY_MAPPED_VIEW_ADDRESS, UnmapViewOfFile, VirtualUnlock,
        };
        if self.locked {
            // SAFETY: this is the live view locked in `map_and_lock`.
            unsafe { VirtualUnlock(self.base, self.len) };
        }
        // SAFETY: this view came from MapViewOfFile and is unmapped once.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.base });
        }
    }
}

#[cfg(windows)]
static RESIDENT: std::sync::OnceLock<std::sync::Mutex<Vec<ResidentView>>> =
    std::sync::OnceLock::new();

#[cfg(windows)]
fn map_and_lock(files: &[(PathBuf, u64)]) -> WarmSummary {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, VirtualLock,
    };

    let mut summary = WarmSummary::default();
    let views = RESIDENT.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut views = views.lock().unwrap_or_else(|e| e.into_inner());
    for (path, len) in files {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        let Ok(len) = usize::try_from(*len) else {
            continue;
        };
        // SAFETY: the file handle is live for the call; the mapping keeps the
        // file alive after its handle is closed.
        let handle =
            unsafe { CreateFileMappingW(file.as_raw_handle(), std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null()) };
        if handle.is_null() {
            continue;
        }
        // SAFETY: a valid mapping handle and length no larger than the file.
        let mapped = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, len) };
        // SAFETY: the mapping handle is closed once and no longer needed.
        unsafe { CloseHandle(handle) };
        if mapped.Value.is_null() {
            continue;
        }
        // Touch one byte per page to fault the cache pages into the working set
        // before locking them; avoids locking pages that were never resident.
        let mut offset = 0usize;
        while offset < len {
            // SAFETY: `offset` is within the mapped read-only view.
            unsafe { std::ptr::read_volatile(mapped.Value.cast::<u8>().add(offset)) };
            offset += 4096;
        }
        // SAFETY: the view is live and page-aligned for its full length.
        let locked = unsafe { VirtualLock(mapped.Value, len) } != 0;
        if locked {
            summary.locked_bytes = summary.locked_bytes.saturating_add(len as u64);
        }
        summary.files += 1;
        summary.bytes = summary.bytes.saturating_add(len as u64);
        views.push(ResidentView {
            base: mapped.Value,
            len,
            locked,
        });
    }
    summary
}

#[cfg(not(windows))]
fn map_and_lock(_files: &[(PathBuf, u64)]) -> WarmSummary {
    WarmSummary::default()
}

#[cfg(windows)]
fn tune_working_set(cache_bytes: u64) {
    use windows_sys::Win32::System::Memory::{
        QUOTA_LIMITS_HARDWS_MIN_ENABLE, SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: the current process and a sized counters structure.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) } == 0 {
        return;
    }
    let current = counters.WorkingSetSize as u64;
    let minimum = current.max(cache_bytes.saturating_add(256 << 20));
    let maximum = minimum.saturating_add(1 << 30);
    let (Ok(minimum), Ok(maximum)) = (usize::try_from(minimum), usize::try_from(maximum)) else {
        return;
    };
    // SAFETY: both sizes are page-rounded by the system, and the caller has
    // checked that plenty of physical RAM is available.
    let ok = unsafe {
        SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            minimum,
            maximum,
            QUOTA_LIMITS_HARDWS_MIN_ENABLE,
        )
    };
    if ok == 0 {
        let error = std::io::Error::last_os_error();
        tracing::debug!(%error, "cache residency: could not raise the minimum working set");
    } else {
        tracing::info!(
            minimum_mb = minimum >> 20,
            maximum_mb = maximum >> 20,
            "cache residency: minimum working set raised for active shader caches"
        );
    }
}

#[cfg(not(windows))]
fn tune_working_set(_cache_bytes: u64) {}

fn warm_cache_once(cache_dir: &Path) {
    if cache_dir.as_os_str().is_empty() {
        return;
    }
    let total = crate::host::total_physical_ram();
    let available = crate::host::available_physical_ram();
    if !ram_allows_residency(total, available) {
        tracing::info!(
            total_mb = total.unwrap_or(0) >> 20,
            available_mb = available.unwrap_or(0) >> 20,
            "cache residency: skipped (needs 16 GiB RAM and 8 GiB free)"
        );
        return;
    }
    let candidates = collect_candidates(cache_dir);
    let selected = select_files(candidates, TOTAL_BUDGET_BYTES);
    if selected.is_empty() {
        tracing::info!("cache residency: no shader or pipeline cache files to lock");
        return;
    }
    // Raise the working-set minimum before locking so VirtualLock has quota
    // for the selected cache pages.
    let selected_bytes = selected.iter().map(|(_, len)| *len).sum::<u64>();
    tune_working_set(selected_bytes);
    let summary = map_and_lock(&selected);
    if summary.files == 0 {
        tracing::warn!("cache residency: cache files could not be mapped");
        return;
    }
    tracing::info!(
        files = summary.files,
        bytes_mb = summary.bytes >> 20,
        locked_mb = summary.locked_bytes >> 20,
        "cache residency: critical shader and pipeline cache pages kept in RAM"
    );
}

/// Best-effort startup hook; runs at most once per process.
pub fn warm_cache(cache_dir: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| warm_cache_once(cache_dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ram_gate_requires_16_gib_total_and_8_gib_available() {
        assert!(ram_allows_residency(Some(16 << 30), Some(8 << 30)));
        assert!(ram_allows_residency(Some(64 << 30), Some(32 << 30)));
        assert!(!ram_allows_residency(Some(15 << 30), Some(32 << 30)));
        assert!(!ram_allows_residency(Some(64 << 30), Some(7 << 30)));
        assert!(!ram_allows_residency(None, Some(32 << 30)));
        assert!(!ram_allows_residency(Some(64 << 30), None));
    }

    #[test]
    fn cache_file_filter_accepts_real_layout_and_rejects_logs_and_huge_files() {
        assert!(eligible_cache_file(
            Path::new("cache/pipelines/blobs/a1/b2c3d4e5f60718293a4b5c6d7e8f90"),
            4096
        ));
        assert!(eligible_cache_file(
            Path::new("cache/shaders/ab/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcd"),
            4096
        ));
        assert!(eligible_cache_file(Path::new("cache/pipelines/created-shaders.bin"), 90 << 20));
        assert!(eligible_cache_file(Path::new("cache/pipelines/a.pso"), 4096));
        assert!(eligible_cache_file(Path::new("cache/shaders/a.DXIL"), 4096));
        assert!(eligible_cache_file(Path::new("cache/manifest.json"), 4096));
        assert!(!eligible_cache_file(Path::new("cache/prep.log"), 4096));
        assert!(!eligible_cache_file(Path::new("cache/pipelines/readme"), 4096));
        assert!(!eligible_cache_file(Path::new("cache/shaders/empty.bin"), 0));
        assert!(!eligible_cache_file(Path::new("cache/shaders/huge.bin"), MAX_FILE_BYTES + 1));
    }

    #[test]
    fn file_selection_prioritizes_pipelines_and_stays_within_budget() {
        let files = vec![
            (PathBuf::from("cache/other/misc.bin"), 100),
            (PathBuf::from("cache/shaders/a.dxil"), 100),
            (PathBuf::from("cache/pipelines/a.pso"), 100),
            (PathBuf::from("cache/pipelines/b.pso"), 100),
            (PathBuf::from("cache/notes.log"), 100),
        ];
        let selected = select_files(files, 200);
        assert_eq!(
            selected.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>(),
            vec![
                PathBuf::from("cache/pipelines/a.pso"),
                PathBuf::from("cache/pipelines/b.pso"),
            ]
        );
        assert_eq!(selected.iter().map(|(_, len)| *len).sum::<u64>(), 200);
    }

    #[test]
    fn file_selection_skips_files_that_do_not_fit_the_remaining_budget() {
        let files = vec![
            (PathBuf::from("cache/pipelines/a.pso"), 80),
            (PathBuf::from("cache/pipelines/b.pso"), 60),
            (PathBuf::from("cache/shaders/c.dxil"), 30),
        ];
        let selected = select_files(files, 110);
        let names: Vec<_> = selected.iter().map(|(path, _)| path.clone()).collect();
        assert_eq!(
            names,
            vec![PathBuf::from("cache/pipelines/a.pso"), PathBuf::from("cache/shaders/c.dxil")]
        );
    }

    #[cfg(windows)]
    #[test]
    fn maps_real_cache_files_and_keeps_their_views_alive() {
        let dir = std::env::temp_dir().join(format!("larp-cache-residency-{}", std::process::id()));
        let blobs = dir.join("pipelines/blobs/a1");
        let shaders = dir.join("shaders/ab");
        std::fs::create_dir_all(&blobs).unwrap();
        std::fs::create_dir_all(&shaders).unwrap();
        let blob = blobs.join("b2c3d4e5f60718293a4b5c6d7e8f90");
        let shader = shaders.join("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcd");
        std::fs::write(&blob, vec![7u8; 8192]).unwrap();
        std::fs::write(&shader, vec![9u8; 12288]).unwrap();
        let candidates = collect_candidates(&dir);
        let selected = select_files(candidates, 1 << 20);
        assert_eq!(selected.len(), 2);
        let summary = map_and_lock(&selected);
        assert_eq!(summary.files, 2);
        assert_eq!(summary.bytes, 8192 + 12288);
        // Release the static views before removing the mapped files.
        RESIDENT.get().unwrap().lock().unwrap().clear();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
