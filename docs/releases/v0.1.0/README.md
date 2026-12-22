# KOELSCH v0.1.0

KOELSCH v0.1.0 is the first stable release of KOELSCH, an independent general-purpose Xbox Series S / X compatibility layer for Windows x64. KOELSCH is a standalone fork of [VODKA](https://github.com/skuza-oss/vodka) built on the `larp` runtime. It is not a single-game port: it is engineered to run as many user-supplied Xbox Series titles as possible while keeping all existing title-specific fixes.

## Highlights

- **Stable version everywhere:** manifests, CLI version strings, overlay badges and workflow examples report 0.1.0 without a beta suffix. `LICENSE` is GNU GPL v3.0.
- **Stage 1 shader prewarm:** Console shader containers are unwrapped and translated through the live runtime RDNA2-to-DXIL path before magic validation. Wrapped stripped console shaders translate cleanly, auxiliary containers are skipped and valid runs finish with `failed=0`.
- **Stage 2 pipeline cache:** NVAPI direct queue setup keeps cached pipeline blobs active. `NvAPI_DRS_SetSetting` status -160 falls back to the standard shader cache DRS setting IDs. The pipeline blob writer queue scales with physical RAM and waits under backpressure so compiled pipelines are not dropped.
- **Stage 3 detailed textures:** Virtual Xbox archive paths map under the configured game roots, escapes are rejected, and `detailed-textures-manifest.bin` records valid non-zero entry and core counts with offsets, CRCs, hashes and archive references. The Play page reads the manifest for its texture counter.
- **Texture loading engine:** The 8 GB, 12 GB and 12 GB+ tiers set different VRAM caps, RAM staging, Mip 0 priority and LRU behavior. DirectStorage queue capacity, upload coalescing and copy fences are improved.
- **Tri-vendor optimizations:** NVIDIA RTX, AMD Radeon and Intel Arc features load through dynamic bindings. Each vendor tab has a One-Click Master Optimization Switch with missing-runtime links and atomic Undo. Intel Arc gains XeSS 3, XeSS Multi-Frame Generation, XeLL, IGCL ReBAR guard, Xe-Core scheduling, VRS Tier 2 with ExecuteIndirect, DirectStorage Xe decompression and hardware DRED diagnostics.
- **CPU scheduling:** AMD Ryzen X3D CCD0 pinning, Zen 4/5 AVX-512 fast paths, Intel Hybrid P-Core render pinning with E-Core shader and streaming isolation, and the CPU boost and low-latency timer lock work from live toggles and CPUID detection.
- **Auto-Optimizer:** Low-End, Mid-End, High-End, Auto and Custom plans use DXGI VRAM, DedicatedVideoMemory, physical cores, RAM, storage type, ReBAR or SAM state, handheld detection and vendor guards. Plans leave prewarm VRAM cap and RAM staging on Auto, show a VRAM safety meter and support one-step Undo.
- **Library and multi-title support:** The green translucent Xbox Series disc case shelf uses manifest box art with a translucent disc-hub fallback. Unlimited game folders and library roots work without a fixed executable-name lock. Titles are isolated by TitleId for saves, mods, DLC, overrides and virtual filesystem, with PS5 Pro and Handheld Optimization Mode presets.
- **Unified data root:** `KOELSCH_HOME` is the single data root, with `koelsch-portable.txt` support and automatic migration from legacy VODKA and `app.skuza.vodka` folders.
- **Built-in benchmark:** Runtime frame-time logs work with `LARP_LOG_FILE`; `scripts/benchmark_report.py` in the source repository turns them into repeatable percentile, CPU, GPU, copy and VRAM reports.
- **Overlay and menu display controls:** F10 adds **Performance overlay position**, **Settings menu size** and **Overlay opacity**, with environment overrides for direct runs.
- **Updater release feed fallback:** When the GitHub release API returns 403, 429 or a server error, the launcher reads the public Atom feed and release page for update checks, the previous-versions list and a selected rollback tag.
- **Installers and licenses:** `KOELSCH-Setup.exe` is a small bootstrapper that extracts the embedded WiX MSI and runs `msiexec`. `KOELSCH-Setup.msi` remains the per-user Windows installer. Release packages include `licenses/Archivo-OFL.txt`.

## Install and verify

Download these files from the v0.1.0 release:

- `KOELSCH-Setup.exe` - recommended Windows installer bootstrapper.
- `KOELSCH-Setup.msi` - direct per-user Windows Installer package.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for both installers, the portable package and the core runtime.

`KOELSCH-Setup.exe` extracts its embedded WiX MSI to a temporary folder, runs `msiexec`, and removes the temporary file. Both installers install per user into `%LOCALAPPDATA%\KOELSCH` and need no administrator rights.

Compare each file with `SHA256SUMS.txt` before use, for example:

```powershell
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.exe
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.msi
```

For a portable installation, extract `koelsch-win64.zip` to a writable folder outside your game folder.

## First start

1. Keep `koelsch-launcher.exe` beside `koelsch.exe`.
2. Start the launcher on **Play**, choose your game folder, and install the recommended files under **System -> Runtimes**. Use **Repair** for files that fail verification.
3. Use the **Play** page for quick graphics settings and profiles. Remap keys in **Settings -> Mouse & Keyboard**. Changes save automatically.
4. If the launcher reports a missing Microsoft Edge WebView2 Runtime, install or repair the Evergreen Runtime and reopen the launcher. The `koelsch.exe` command line works without WebView2.

To keep launcher settings beside the executable, create an empty file named `koelsch-portable.txt` next to `koelsch-launcher.exe` before first launch. Set `KOELSCH_HOME` to choose another data root. Existing saves and settings stay in place.

A launcher from before the KOELSCH rename (`vodka-launcher.exe`) cannot auto-update to this release, because its updater accepts only the old archive names. Download and install the new ZIP or installer manually over the old folder. Keep `launcher-config.json`: the new launcher keeps your saved settings and moves old `vodka.exe` paths to `koelsch.exe` beside it.

## Upgrade from v0.0.8-beta

Install v0.1.0 with `KOELSCH-Setup.exe`, `KOELSCH-Setup.msi`, or by extracting `koelsch-win64.zip` over your portable folder. The launcher update menu (**Check for updates**) also finds the stable release. Existing settings, saves, mods, runtimes, shader replacements and extra files stay in place. Installing an update backs up saves first.

No cache format changes are required. The shader translator cache key and the shader, pipeline, texture and DirectStorage cache formats stay compatible with v0.0.8-beta, so no full cache rebuild is needed. A later shader preparation or prewarm can reuse existing cache entries.

## Stability and prewarm fixes

- **Stage 1 shader prewarm:** Console shader containers are unwrapped and translated through the same native RDNA2-to-DXIL path as Play before magic validation. Wrapped stripped console shaders translate cleanly, auxiliary containers are skipped, and valid runs finish with `failed=0`.
- **Stage 2 pipeline cache:** NVAPI direct queue and padded transfer setup keeps on-disk cached pipeline blobs active, so prewarmed pipelines load on startup. `NvAPI_DRS_SetSetting` status -160 falls back to the standard shader cache DRS setting IDs.
- **Pipeline blob queue:** The writer queue scales with physical RAM (512 MiB on 8 GB, 768 MiB on 12 GB, 1024 MiB on 16 GB, 2048 MiB on 32 GB+) and tightens with commit headroom. Writers wait up to 100 ms under backpressure so compiled pipelines are not dropped.
- **Stage 3 detailed texture manifest:** Virtual Xbox archive paths (drive-letter and verbatim forms) map under the configured game roots, path escapes are rejected, and `detailed-textures-manifest.bin` records non-zero entries and `core_entries` with valid offsets, CRCs, hashes and archive references across roads, vehicles, NPCs, interiors and water.
- **Texture counter:** The launcher Play page reads processed detailed texture entries from the manifest instead of showing zero complete textures.

## Texture loading, DirectStorage and uploads

The startup texture selection picks a tier from the live DXGI local budget. `LARP_PREWARM_VRAM_PERCENT` can still set an explicit combined VRAM share from 30 to 62.

| Tier | DXGI budget | Combined VRAM cap | Main behavior |
| --- | --- | --- | --- |
| 8 GB | Up to 9 GB | 38% | 64 KiB tile-rounded mip-tail estimates, Mip 0/1 priority for roads, signs, vehicles and NPCs |
| 12 GB | Above 9 GB through 13 GB | 52% | Up to 3.5 GiB pinned System RAM staging when free RAM is at least 6 GiB |
| 12 GB+ | Above 13 GB | 62% | Mip 0 locked for districts, interiors, water and NPCs; LRU eviction pauses until 90% VRAM use |

- **DirectStorage and uploads:** Queue capacity rises to 2048 requests, multi-subresource uploads coalesce into one copy batch, copy fences are double-buffered, and forward motion promotes mip requests sooner with straight-to-Mip-0 promotion at high speed.
- **Texture manifest reuse:** Existing manifests are reused. The new VRAM tiers can select a different resident texture set, and no full texture cache rebuild is needed. Cache clear keeps rebuild inputs so the next Complete or Complete + Core prewarm can replay pipelines and detailed textures.

## Tri-vendor tuning and CPU scheduling

- **Dynamic vendor bindings:** NVIDIA RTX, AMD Radeon and Intel Arc features load through dynamic `LoadLibrary` and `GetProcAddress` bindings. Missing optional runtimes leave fallback structures inert and do not stop the game from starting.
- **One-click master switches:** Each vendor tab has a One-Click Master Optimization Switch that enables the features that match the detected GPU and have a verified runtime, shows the enabled count and missing optional runtimes, links to **System -> Runtimes**, and supports atomic **Undo**. On the wrong GPU the card shows a hint and stays disabled.
- **Intel Arc:** XeSS 3 AI upscaling, XeSS Multi-Frame Generation (2x to 4x), Intel Xe Low Latency (XeLL), IGCL driver and ReBAR heap optimization, Xe-Core wave and SIMD shader scheduling, hardware VRS Tier 2 and ExecuteIndirect, DirectStorage Xe decompression and hardware DRED diagnostics.
- **AMD Ryzen X3D / CCD core pinning** (`LARP_AMD_X3D_PINNING`): keeps render and game threads on the 3D V-Cache CCD (CCD0) and isolates background workers on Ryzen X3D processors.
- **AMD Zen 4/5 AVX-512 acceleration** (`LARP_AMD_AVX512`): enables 512-bit vector fast paths on Zen 4 and Zen 5 CPUs when the operating system reports AVX-512 state support.
- **Intel Hybrid P-Core / E-Core isolation** (`LARP_INTEL_HYBRID_ISOLATION`): pins rendering and input to P-cores and moves shader compilation and streaming to E-cores, using Thread Director and Hardware Feedback Interface facts when present.
- **CPU boost and low-latency timer lock** (`LARP_CPU_BOOST_TIMER_LOCK`): prevents Windows core parking and enforces a 1 ms system timer while the game runs.

## Auto-Optimizer, library and data root

- **Auto-Optimizer scoring:** Reads DXGI VRAM budget, exact DedicatedVideoMemory, physical CPU cores, system RAM, game-drive type, Resizable BAR or Smart Access Memory state, handheld detection, Intel Arc model class and the Arc ReBAR guard. It applies a safe VRAM cap on 8 GB and entry-level cards and uses a lower tier when the CPU, RAM or storage cannot feed the GPU.
- **Auto-Optimizer plans:** **Low-End**, **Mid-End**, **High-End**, **Custom** and automatic plans set vendor-matched upscaling and frame generation (DLSS on RTX, FSR on Radeon, XeSS on Arc, 2x frame generation), console look, world detail, streaming speed, latency features and vendor toggles. Low-End targets Series S detail with Balanced streaming, Mid-End targets Series X detail with stronger vendor features, and High-End targets PS5 Pro detail with Ultra streaming when an NVMe drive and ReBAR or SAM are present.
- **Texture prewarm and safety:** Texture prewarm VRAM cap and RAM staging stay on Auto so the runtime selects the 38%, 52% or 62% tier from the live DXGI budget and free RAM. The safety meter shows estimated VRAM use against the safe budget and exact DedicatedVideoMemory. Editing a managed setting switches the badge to **Custom**, records the base tier, keeps all edits and never overwrites them on restart. A tier can be saved as a named profile, and **Undo** restores the previous settings and vendor toggles in one step.
- **Game copies library:** The green translucent Xbox Series disc case shelf reads box art from `MicrosoftGame.Config` with molded header, spine and hinge details and a translucent disc-hub fallback. Add, select, sort (Recent or Name), rename and remove unlimited game folders and library roots without a fixed executable-name lock. Each copy keeps its folder, library console profile (Series S or Series X) and last-played time. Removing a copy only forgets it.
- **Multi-title isolation:** Saves, mods, DLC, override packs and the virtual filesystem are scoped by TitleId, so extra titles and DLC stay separate from each other and from the active title. PS5 Pro and Handheld Optimization Mode presets are included.
- **Unified data root:** `KOELSCH_HOME` is the single unified data root. `koelsch-portable.txt` keeps settings beside the launcher, and old VODKA and `app.skuza.vodka` folders migrate automatically on first start.

## Overlay, menu display controls and updater fallback

- **F10 display controls:** F10 adds **Performance overlay position** (top-left, top-right, bottom-left or bottom-right), **Settings menu size** (75% to 115%) and **Overlay opacity** (40% to 100%). The values save to `settings.ini` and apply live. `LARP_PANEL_POSITION`, `LARP_MENU_SCALE` and `LARP_OVERLAY_OPACITY` override them for direct runs.
- **Performance overlay:** F9 shows FPS, frame time, video memory use, actual render and output sizes, and a live `Limiter:` readout. The panel scales from 75% to 200%. Perf Alerts (Auto, Always or Off) warn about full video memory, low RAM or pagefile, low shared GPU memory and a large pipeline backlog. F11 dismisses alerts or hides the Always bar.
- **Updater release feed fallback:** When the GitHub release API returns 403, 429 or a server error, the launcher reads the public Atom feed and release page for update checks, the previous-versions list and a selected rollback tag. Downloads still verify the release SHA-256 sums.

## Built-in benchmark

The runtime includes repeatable frame-time logging for every run. Set `LARP_LOG_FILE` to an absolute path outside the repository to write the full log, including frame interval windows (`times between presents over ...`), periodic frame lines with CPU preparing, GPU, copy-back and draw counts, the card memory summary and world-entry capture lines.

In a source checkout, `scripts/benchmark_report.py` turns one or more logs into a report. This script and `docs/development/performance.md` are in the source repository; the portable package includes only `scripts/get-runtimes.ps1` under `scripts/`.

```powershell
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log"
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log" --json --output "$env:TEMP\report.json"
```

The report totals frame intervals and reports median, 95th and 99th percentile and longest intervals, CPU and GPU frame costs, draw counts, world-entry time (explicit capture or the 500-draw frame proxy) and VRAM peak, low, last, median, budget, headroom and pressure totals. Use capture off for scored runs and follow the matched A/B method in `docs/development/performance.md` in the source tree.

## Feature overview

- **Launcher pages:** Play, Settings, Saves, Mods, System and Logs. Settings has 13 tabs: Display, Upscaling & Frame Gen, NVIDIA RTX, AMD Radeon, Intel Arc, Quality & World, Effects & Camera, Mouse & Keyboard, Controller, Game & Launcher, Folders, Advanced and Experimental. Search and changed-only filters help find settings, and any section can be reset to defaults.
- **First-run setup and profiles:** A guided checklist walks through the game folder (or executable on Linux), which it can auto-detect, the KOELSCH core, optional save import, optional shader preparation, Linux runner setup and optional PC recommendations. Named profiles can be created, renamed, deleted, imported and exported as shareable JSON, and `Default` is always available.
- **Game profiles and presets:** Series S, Series X, PS5 Pro and Handheld console profiles; Max FPS, Performance, Balanced and Quality graphics presets; Handheld Optimization Mode with Balanced, Battery Saver and Plugged-In Performance presets; VRAM fit guidance and Undo.
- **Upscaling, frame generation and latency:** NVIDIA DLSS (Streamline 2.14.16), AMD FSR (FidelityFX 2.4.0 and FidelityFX SDK runtime with FSR 3.1/4), Intel XeSS 3.0.2 and the title's own TAAU; Native/DLAA through Ultra Performance modes; RCAS and CAS sharpening; Ray Reconstruction, DLSS model presets, INT8 Acceleration and experimental DLSS 5 Neural Rendering; DLSS Frame Generation 2x to 4x with the built-in Universal MFG-Unlocker 1.7.3, FSR frame generation and XeSS frame generation; NVIDIA Reflex, experimental Reflex 2 Frame Warp and AMD Anti-Lag 2; install callouts for missing runtimes.
- **NVIDIA RTX, AMD Radeon and Intel Arc tabs:** Independent feature switches and master switches covering RTX NTC, RTX IO, ReBAR heap tuning, Work Graphs and NVAPI multi-draw, RTX Mega Geometry, OMM/DMM, SER, NVAPI queue and PSO cache overrides, DRS auto-tuning, fast-clear and depth bounds, async compute and copy priority, virtual memory and tiled resource aliasing, VRS Tier 2, Aftermath diagnostics, FidelityFX upscaling and frame generation, Anti-Lag 2, AGS Wave64, SAM, Radeon GPU Detective, XeSS, XeLL, IGCL and Xe-Core controls.
- **Display, HDR, world and camera:** Resolution presets (16:9, 16:10 and 3440x1440), Borderless or Windowed mode with `Alt+Enter`, VSync, Allow Tearing, frame-rate cap (Auto, 20, 30, 40, 45 or 60 FPS), gamma, HDR10 peak, black, brightness and HUD sliders, quality and world controls, effects and camera options, first-person view (`F7`) with 70 to 120 degree FOV, built-in VI-Ultrawide layouts, photo-mode SDR PNG export and experimental weather and rain fixes.
- **Controls and controllers:** Native PC keyboard and mouse with raw aiming, context-aware on-foot, driving, boat and aircraft controls, partial trigger pressure (`U`/`O` with `7`/`8`/`9`/`0` and `Alt`), prompt styles, rebinding and the live F10 editor, PlayStation input modes, DualSense adaptive triggers, light bar and haptics, stick response curves, sprint modes, vehicle camera auto-center and live hotkeys.
- **Saves, mods and VISE:** Saves page with current saves, newest save time, manual backup, backup browsing and restore, save detection and import, automatic backups before restore/import/update, retention of the ten newest managed backups plus backups less than 24 hours old, and rollback of failed restores. Mods page enables or disables native `.dll`/`.asi` mods, searches an optional extra folder, skips duplicate names, shows load errors in Logs, and manages VISE loader, plugins and scripts (Luau scripts need `vise-luau.asi`).
- **PC Setup, runtimes and updates:** PC Setup checks pagefile, NVIDIA shader cache profile, dual-GPU selection, hardware-accelerated GPU scheduling, driver version, game files, controller remappers, overlays, RAM, disk space and VRAM-based settings, with **Apply all recommended**. Runtimes show **Verified**, **Not installed** or **Needs repair** status with **Install**, **Repair**, **Import file...**, **Open folder** and **Verify all runtimes**; downloads use pinned SHA-256 hashes and save licenses. **Other versions** in **Settings -> Game & Launcher** rolls back the launcher and runtime together, and **Check for updates** in the launcher update menu installs updates after backing up saves.
- **Preparation and diagnostics:** Shader preparation in Full, Balanced and Fast modes; Essential, Complete and Complete + Core Textures prewarm with Gentle, Quiet and Fast worker modes, automatic startup, resume and cancel; lazy pipelines and cache reuse; GPU crash details with hardware DRED where supported, Nsight Aftermath `.nv-gpudmp` dumps, Radeon GPU Detective markers and long-frame hitch logging; runtime stability fixes; command-line tools (`koelsch.exe run`, `config`, `prepare-shaders`, `warm`, and `scripts/get-runtimes.ps1`).
- **Platforms and languages:** 14 launcher languages (English, Arabic, Simplified and Traditional Chinese, Spanish, Brazilian Portuguese, French, German, Russian, Italian, Polish, Turkish, Japanese and Korean) that follow the system display language by default, plus the experimental Linux launcher with GTK 3 and WebKitGTK 4.1 via Proton and umu or an initialized Wine prefix.

## Release, installers and clean-room

- **Installers:** `KOELSCH-Setup.exe` is a small bootstrapper that extracts the embedded WiX MSI to a temporary folder, runs `msiexec` and removes the temporary file. `KOELSCH-Setup.msi` is the per-user Windows installer built with WiX Toolset 5. Both install into `%LOCALAPPDATA%\KOELSCH` without administrator rights. `SHA256SUMS.txt` lists both installers, `koelsch-win64.zip` and `koelsch.exe`.
- **Release build settings:** Release builds keep `opt-level = 3`, fat LTO, one codegen unit, x86-64-v3 with AVX2, FMA and BMI2, mimalloc and external PDB symbols.
- **Clean-room wording:** Public documentation, changelog and UI strings use generic compatibility-layer terminology with no commercial title names, retail build numbers or personal paths.
- **Font license:** Release packages include `licenses/Archivo-OFL.txt` for the Archivo typeface used by the launcher and overlay. Other third-party notices, including the UnifrakturCook font license and D3D12MA and VI-Ultrawide notices, also ship in `licenses/`.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2, FMA and BMI2).
- **Minimum GPU** is **NVIDIA RTX** or **AMD Radeon RX 6000+ (RDNA 2+)**, with **8 GB or more of VRAM** on either family. NVIDIA RTX is the tested configuration. GPUs without mesh shaders may show missing objects.
- A Direct3D 12 GPU and driver with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 for direct descriptor indexing, and support for 32-lane waves. Hardware ray tracing requires DXR. Other GPUs, drivers and the Series X preset may behave differently.
- Microsoft Direct3D 12 Agility SDK 1.620.2 beside the executable on Windows. Install it from **System -> Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.
- AMD Radeon support is experimental. Even high-end GPUs may crash, show missing textures or fail to start. Start with FSR and frame generation off.
- Selected Radeon RX 7000 cards enable the car glass shader by default. RX 6000, RX 9000 and unrecognized Radeon devices skip it because some drivers hang or crash during compilation. Car windows may appear dark or flicker when it is skipped. Set `LARP_AMD_GLASS_PREPASS=0` before starting the launcher to disable the shader on other Radeon cards.
- Linux support is experimental. See `linux/README.md` in the source tree for dependencies, runner setup and command-line helpers.

## Clean-room notice and license

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of your Xbox Series titles. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under **GNU GPL v3.0**; see `LICENSE`. Release packages ship third-party notices in `licenses/`, including `licenses/Archivo-OFL.txt` and `licenses/unifrakturcook-OFL.txt`. The layer uses replacement HLSL written by hand or adapted from the layer's own shader translation output; see `shaders/replace/README.md` in the source tree.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

## Support and changelog

- Bugs and feature requests: [KOELSCH on GitHub](https://github.com/TheRealDimas/koelsch/issues)
- Releases: [TheRealDimas/koelsch releases](https://github.com/TheRealDimas/koelsch/releases)
- Source code: [TheRealDimas/koelsch](https://github.com/TheRealDimas/koelsch)
- Upstream project: [VODKA on GitHub](https://github.com/skuza-oss/vodka)

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.8-beta...v0.1.0
