# KOELSCH v0.1.0

KOELSCH v0.1.0 is the first stable release of the general-purpose Xbox Series S / X compatibility layer for Windows x64. It is not a single-game port: it is engineered to run as many user-supplied Xbox Series titles as possible while keeping all existing title-specific fixes.

## Highlights

- **Stable version everywhere:** manifests, CLI version strings, overlay badges and workflow examples report 0.1.0 without a beta suffix. LICENSE is GNU GPL v3.0.
- **Stage 1 shader prewarm:** Console shader containers are unwrapped and translated through the live runtime RDNA2-to-DXIL path before magic validation. Wrapped stripped console shaders translate cleanly, auxiliary containers are skipped and valid runs finish with failed=0.
- **Stage 2 pipeline cache:** NVAPI direct queue setup keeps cached pipeline blobs active. `NvAPI_DRS_SetSetting` status -160 falls back to the standard shader cache DRS setting IDs. The pipeline blob writer queue scales with physical RAM (512 MiB on 8 GB, 768 MiB on 12 GB, 1024 MiB on 16 GB, 2048 MiB on 32 GB+) and waits up to 100 ms under backpressure so compiled pipelines are not dropped.
- **Stage 3 detailed textures:** Virtual Xbox archive paths map under the configured game roots, escapes are rejected, and `detailed-textures-manifest.bin` records valid non-zero entry and core counts with offsets, CRCs, hashes and archive references. The Play page reads the manifest for its texture counter.
- **Texture loading engine:** The 8 GB tier uses a 38% VRAM cap, 64 KiB tile-rounded mip-tail estimates and Mip 0/1 priority. The 12 GB tier uses a 52% cap and up to 3.5 GiB pinned System RAM staging from 6 GiB free RAM. The 12 GB+ tier unlocks a 62% cap, locks Mip 0 across districts, interiors, water and NPCs, and pauses LRU eviction until 90% VRAM use.
- **DirectStorage and uploads:** Queue capacity rises to 2048 requests, multi-subresource uploads coalesce into one copy batch, copy fences are double-buffered and forward motion promotes mip requests sooner with straight-to-Mip-0 promotion at high speed.
- **Tri-vendor optimizations:** NVIDIA RTX, AMD Radeon and Intel Arc features load through dynamic LoadLibrary and GetProcAddress bindings. Each vendor tab has a One-Click Master Optimization Switch that enables verified features, skips missing optional runtimes with a link to System -> Runtimes and supports atomic Undo. Intel Arc includes XeSS 3, XeSS Multi-Frame Generation, XeLL, IGCL ReBAR guard, Xe-Core wave and SIMD scheduling, VRS Tier 2 with ExecuteIndirect, DirectStorage Xe decompression and hardware DRED diagnostics.
- **CPU scheduling:** AMD Ryzen X3D CCD0 pinning, Zen 4/5 AVX-512 fast paths, Intel Hybrid P-Core render pinning with E-Core shader and streaming isolation, and the CPU boost and low-latency timer lock work from live toggles and CPUID detection.
- **Auto-Optimizer:** Low-End, Mid-End, High-End, Auto and Custom plans use DXGI VRAM, DedicatedVideoMemory, physical cores, RAM, storage type, ReBAR or SAM state, handheld detection and vendor guards. Plans leave prewarm VRAM cap and RAM staging on Auto, show a VRAM safety meter and support one-step Undo.
- **Library and multi-title support:** The green translucent Xbox Series disc case shelf uses manifest box art with a translucent disc-hub fallback. Unlimited game folders and library roots work without a fixed executable-name lock. Titles are isolated by TitleId for saves, mods, DLC, overrides and virtual filesystem, with PS5 Pro and Handheld Optimization Mode presets.
- **Unified data root:** `KOELSCH_HOME` is the single data root, with `koelsch-portable.txt` support and automatic migration from legacy VODKA and `app.skuza.vodka` folders.
- **Built-in benchmark:** Runtime frame-time logs work with `LARP_LOG_FILE` and `scripts/benchmark_report.py` for repeatable percentile, CPU, GPU, copy and VRAM reports.
- **Installers:** `KOELSCH-Setup.exe` is a small bootstrapper that extracts the embedded WiX MSI and runs `msiexec`. `KOELSCH-Setup.msi` remains the per-user Windows installer. `SHA256SUMS.txt` lists both installers plus the portable ZIP and `koelsch.exe`.

## Downloads

- `KOELSCH-Setup.exe` - recommended Windows installer bootstrapper.
- `KOELSCH-Setup.msi` - direct per-user Windows Installer package.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for the release files.

Compare the hashes in `SHA256SUMS.txt` with the downloaded files before use, for example with `Get-FileHash -Algorithm SHA256`. Extract the portable package to a writable folder outside your game folder.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2, FMA and BMI2).
- A Direct3D 12 GPU with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 and 32-lane waves, plus 8 GB or more VRAM. Hardware ray tracing needs DXR.
- NVIDIA RTX is the tested configuration. AMD Radeon RX 6000+ (RDNA 2+) and Linux support are experimental. On Radeon, start with FSR and frame generation off.
- Install the Direct3D 12 runtime (Agility SDK 1.620.2) from **System -> Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.

## Clean-room notice

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of your Xbox Series titles. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under GPL-3.0; see `LICENSE`.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.8-beta...v0.1.0
