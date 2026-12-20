# KOELSCH v0.0.6-beta

KOELSCH v0.0.6-beta adds a single KOELSCH_HOME folder layout with a directory tree, cache-aware prewarm status and progress on the Logs page, runtime performance work, and launcher input fixes.

## Highlights

- **KOELSCH_HOME layout:** one root for config, cache, data, runtimes, mods, shader replacements and saves, with portable support and one-time legacy folder adoption.
- **Active Directory Tree:** path and cache counts in Settings -> Folders, with **Rescan All** and folder open buttons.
- **Cache readiness and prewarm progress:** persisted cache counts mark prepared copies as Ready, and the Logs page shows the prewarm progress panel with stages, counters, rate, ETA and pause/cancel controls.
- **Library and form fixes:** the **Add copy** tile stays visible, native mods scan recursively, and Add title/DLC inputs keep values and focus during refreshes.
- **Runtime performance:** frame pacing clock rebase, hot-path reuse and copy work, RT prebuild memoization, pipeline and texture cache reuse, and lighter DirectStorage scheduling.
- **NVIDIA fallback:** use the standard Shader Cache Size driver setting when the shader heap setting is not exposed, and clean DXCache once only when no DRS shader cache setting exists.

## KOELSCH_HOME layout

All persistent launcher folders now live under one root:

- A portable install keeps its folders beside the launcher when a portable marker or existing launcher data is present.
- Other Windows installs use `%LOCALAPPDATA%\KOELSCH`.
- Linux uses the XDG data folder `koelsch`.
- Legacy VODKA and launcher folders are copied into the new root once and are never written to again. Existing saves are kept.

Environment overrides:

| Variable | Use |
| --- | --- |
| `KOELSCH_HOME` | Base root for all folders below |
| `KOELSCH_CACHE_DIR` | Shader, pipeline, texture and DirectStorage cache |
| `KOELSCH_DATA_DIR` | Saves, title data, mods and launcher data |
| `KOELSCH_RUNTIMES_DIR` | Runtime package folder |

Runtime packages live under `<home>/runtimes`. The launcher also finds runtimes that contain nested package folders.

## Directory tree

Settings -> Folders shows the **KOELSCH_HOME Active Directory Tree**. It lists the active root and cache and data paths, with rows for Shaders, Textures / DirectStorage, Runtimes, Shader Replace, Mods and Saves. Counts cover translated shaders and pipeline records, Complete Textures (core and detailed), DirectStorage entries and decoded bytes, runtime files, shader replacement files and mod files. The Saves row shows the folder path; migration keeps user saves.

Use **Rescan All** to rebuild the counts and folder index. Folder buttons open the matching folder.

## Cache readiness and prewarm progress

- The launcher reads persisted shader, pipeline and texture counts at startup. A prepared copy shows **Ready** when the cache counts cover the selected prewarm level. Complete + Core Textures needs both core and detailed texture manifests; plain DirectStorage entries alone do not mark it Ready.
- Texture prewarm progress includes core texture counts.
- The **Logs** page shows the shader preparation progress panel with stage progress, counters, rate, ETA, and **Pause**, **Resume** and **Cancel** buttons.
- Clearing the console hides old progress until new log lines arrive.

## Library, Mods and title forms

- The **Add copy** tile stays on the library shelf even when copies already exist.
- Native mod scanning searches nested subfolders and keeps VISE `.disabled` handling.
- Add title and DLC forms keep typed values, focus and cursor position when the title list refreshes.
- Mods and title sections update in place. DLC fields clear only after a successful save.
- The optional executable field uses `Executable (optional)` instead of an example executable name.

## Runtime changes

### KOELSCH_HOME paths and mods

- Default cache and data paths follow `KOELSCH_HOME`, `KOELSCH_CACHE_DIR` and `KOELSCH_DATA_DIR`.
- The launcher passes `KOELSCH_HOME`, `KOELSCH_CACHE_DIR` and `KOELSCH_DATA_DIR` to the runtime.
- Native mods load from `<home>/mods` and nested mod folders.
- Shader replacement lookup searches nested folders and the `KOELSCH_HOME` shader replacement folder.
- Linux helper scripts and their tests use the shared root.

### Frame pacing

Origin, vblank and flip clocks track their own phase, so a missed blocking wait does not shift another clock. `LARP_FLIP_REBASE` is on by default and returns immediately after a late frame, with the next tick a full interval away. Short catch-up frames stay behind `LARP_FRAME_CATCH_UP=1`. Cutscene interval changes are accepted inside the live cap window.

### GPU and submission hot paths

- AVX2 safe-copy tails and `LARP_SAFECOPY_SSE2_CUTOFF`.
- Reused boxed host and draw states, plus a bounded pristine back-list pool.
- Send-prep prefix read skips and reused plan scratch.
- Detile scratch arena selection by best fit.
- CPU mip0 readback and detile work with bitmask completion checks.
- RT prebuild memoization with `LARP_RT_PREBUILD_MEMO`.
- Simpler indirect table packing and persisted tablefill overlap tables.
- Streamline Reflex marker optimization with `LARP_SL_REFLEX_MARKERS_OPT`.

### Pipelines and texture caches

- Cached PSO blobs are used before direct queue PSO attempts.
- Pipeline preparation waits up to five seconds for writer room.
- Existing core texture manifest entries stay when the source catalog is absent.
- The detailed texture summary counts existing DirectStorage decoded records.

### DirectStorage

Worker lanes wake only when a batch adds a read or a read is waiting. Verified decoded inflate cache bytes are shared with the disk writer only after the destination copy succeeds. The store reservation lifecycle is tighter during shutdown.

### NVIDIA driver profile

When the driver does not expose the shader heap DRS setting, the profile falls back to the standard Shader Cache Size setting. Auto-tune settings the driver does not expose are ignored. If neither DRS shader cache setting is available, the user DXCache is cleaned once.

## Linux

The Linux launcher and helper scripts share the KOELSCH_HOME layout. Tests cover the shared root, path overrides and nested runtime folders.

## Cache impact

Existing shader, pipeline, DirectStorage and texture caches stay compatible. No full shader rebuild is required. On NVIDIA drivers that expose neither DRS shader cache setting, the launcher can clean `%LOCALAPPDATA%\NVIDIA\DXCache` once; new driver shader cache entries build on demand.

## Downloads

- `KOELSCH-Setup.exe` - per-user Windows installer.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for the release files.

Compare the hashes in `SHA256SUMS.txt` with the downloaded files before use, for example with `Get-FileHash -Algorithm SHA256`. Extract the portable package to a writable folder outside your game folder.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2, FMA and BMI2).
- A Direct3D 12 GPU with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 and 32-lane waves, plus 8 GB or more VRAM. Hardware ray tracing needs DXR.
- NVIDIA RTX is the tested configuration. AMD Radeon RX 6000+ (RDNA 2+) and Linux support are experimental. On Radeon, start with FSR and frame generation off.
- Install the Direct3D 12 runtime (Agility SDK 1.620.2) from **System -> Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.

## Notes

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of the supported Xbox Series title. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under GPL-3.0; see `LICENSE`.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.5-beta...v0.0.6-beta
