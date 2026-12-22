# KOELSCH v0.0.8-beta

KOELSCH v0.0.8-beta is a beta release of KOELSCH, an independent general-purpose Xbox Series S / X compatibility layer for Windows x64. KOELSCH is a standalone fork of [VODKA](https://github.com/skuza-oss/vodka) built on the `larp` runtime. It runs a title from a copy you supply and is not a port of any single title.

This release adds a per-user Windows MSI installer, VRAM-tiered texture prewarm, one-click vendor optimization switches, NVIDIA DeepDVC, shader scan progress and support for console shader containers with stripped bitcode. It also includes launcher, runtime and cache fixes.

## Highlights

- **MSI installer:** `KOELSCH-Setup.msi` replaces `KOELSCH-Setup.exe`. It installs per user into `%LOCALAPPDATA%\KOELSCH` with no administrator rights, keeps a custom NSIS install folder, removes old NSIS files and metadata, and preserves user files and runtimes.
- **VRAM-tiered texture prewarm:** The runtime picks an 8 GB, 12 GB or 12 GB+ texture pool from the live DXGI budget, with tier-specific VRAM caps, RAM staging, Mip 0 locking, LRU eviction and forward-streaming priority.
- **One-click vendor switches:** New master cards on the NVIDIA RTX, AMD Radeon and Intel Arc tabs enable every supported feature with a verified runtime, show missing runtimes, and support one-step Undo.
- **NVIDIA DeepDVC:** Add a DeepDVC Clarity & Vibrance toggle and a 0 to 100% intensity slider.
- **Shader scan progress:** File scanning now shows counts and a progress stage before shader translation.
- **Stripped console shaders:** The runtime and `shader-info` command now handle containers whose LLVM bitcode is stripped or absent, including wrapped console shaders with native XDAT programs.
- **Cache refresh:** The translator source changed, so the CPU shader cache refreshes once. Existing texture, DirectStorage and pipeline cache formats stay compatible.

## Install and verify

Download these files from the v0.0.8-beta release:

- `KOELSCH-Setup.msi` - per-user Windows installer (recommended).
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for the installer, portable package and core runtime.

Compare each file with `SHA256SUMS.txt` before use, for example:

```powershell
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.msi
```

Extract the portable ZIP to a writable folder outside your game folder. `KOELSCH-Setup.exe` is not built or published for this release.

## First start

1. Keep `koelsch-launcher.exe` beside `koelsch.exe`.
2. Start the launcher on **Play**, choose your game folder, and install the recommended files under **System -> Runtimes**. Use **Repair** for files that fail verification.
3. Use the **Play** page for quick graphics settings and profiles. Remap keys in **Settings -> Mouse & Keyboard**. Changes save automatically.
4. If the launcher reports a missing Microsoft Edge WebView2 Runtime, install or repair the Evergreen Runtime and reopen the launcher. The `koelsch.exe` command line works without WebView2.

To keep launcher settings beside the executable, create an empty file named `koelsch-portable.txt` next to `koelsch-launcher.exe` before first launch. An old `vodka-portable.txt` marker also works. Existing saves and settings stay where they are.

## Upgrade from v0.0.7-beta

Run `KOELSCH-Setup.msi` to install over an existing NSIS or MSI install. The installer reads `Software\KOELSCH\InstallDir` under `HKCU`, so it keeps your current folder, including a custom NSIS folder. It removes the old `vodka-launcher.exe`, `Uninstall.exe`, `Uninstall KOELSCH.lnk` and the old NSIS uninstall entry. Your runtimes, saves, settings, mods, shader replacements and extra files stay in place.

For a portable package, extract `koelsch-win64.zip` over your existing portable folder. Keep user runtimes and extra files when you update.

The first launch or shader preparation re-translates shaders once because the translator source hash changed. This is a one-time cache refresh. No full texture or DirectStorage cache rebuild is needed.

To try the new VRAM tiers, run **Clear / Rebuild Texture & Shader Cache** if you want a clean rebuild, or simply start the game and let **Complete** or **Complete + Core** prewarm select the new tier. The cache clear keeps the manifests needed to replay pipelines and detailed textures.

## Windows MSI installer

The Windows installer is now an MSI built with WiX Toolset 5.

- It installs for the current user into `%LOCALAPPDATA%\KOELSCH` without administrator rights or a UAC prompt.
- It adds Desktop and Start Menu shortcuts, the app icon, HKCU Apps & Features metadata, an uninstall entry, and ARP flags that hide repair and modify actions for the per-user install.
- It keeps an existing install folder from `HKCU\Software\KOELSCH\InstallDir`, including a folder chosen in an earlier NSIS install.
- It removes legacy NSIS files and the old NSIS uninstall registry key during install.
- It preserves user runtimes, saves, mods, shader replacements and other extra files. Uninstall removes only files and empty folders that the MSI installed.
- `KOELSCH-Setup.exe` is no longer built or published.

## VRAM-tiered texture prewarm

The startup texture selection now chooses one of three tiers from the live DXGI local budget. `LARP_PREWARM_VRAM_PERCENT` can still set an explicit combined VRAM share from 30 to 62.

| Tier | DXGI budget | Combined VRAM cap | Main behavior |
| --- | --- | --- | --- |
| 8 GB | Up to 9 GB | 38% | 64 KiB tile-rounded mip-tail cost estimates, Mip 0/1 priority for NPCs, vehicles, roads and signs, Mip 1 cap for distant props |
| 12 GB | Above 9 GB through 13 GB | 52% | Pinned System RAM staging from 6 GiB free RAM, up to 3.5 GiB |
| 12 GB+ | Above 13 GB | 62% | Mip 0 locked for selected city, interior, water and NPC textures; LRU eviction pauses until VRAM use passes 90% |

- Detailed texture startup skips missing or truncated blocks and orders entries by tier. It prioritizes NPCs, water and shared interior materials.
- When no explicit core texture list exists, the core tier is derived from the detailed manifest. Entries are counted once, not twice.
- Forward camera motion raises mip-request priority. High-speed driving promotes mip requests straight to Mip 0, so road asphalt, traffic signs and building facades become sharp sooner.
- The Auto-Optimizer Low-End, Mid-End, High-End and Auto plans leave the VRAM percentage and RAM staging on Auto. The runtime chooses the tier from live hardware values instead of receiving old fixed 35% or 40% values.

## Launcher

### One-click vendor switches

Each vendor tab now starts with a master card.

- **NVIDIA RTX:** enables every supported RTX performance, memory and latency toggle for the detected NVIDIA GPU.
- **AMD Radeon:** enables supported FidelityFX, Anti-Lag 2 and RDNA hardware toggles.
- **Intel Arc:** enables supported XeSS, Xe Low Latency and Xe-Core toggles.

The switch turns on only features that match your GPU and have a verified optional runtime. The card shows how many features are enabled, lists missing runtime categories, and links to **System -> Runtimes**. On another vendor's GPU, the card shows a hint and the switch stays disabled. Turning the switch off clears every vendor toggle for that tab. **Undo** restores all vendor toggles in one step, and the setting cards have translations in all supported launcher languages.

### NVIDIA DeepDVC

The NVIDIA RTX tab has two new controls:

- **NVIDIA DeepDVC Clarity & Vibrance:** enables Streamline DeepDVC on the final composed back buffer.
- **DeepDVC Intensity:** a slider from 0 to 100% with a default of 50%.

The launcher sends the setting to the runtime as `LARP_DEEPDVC=1` and `LARP_DEEPDVC_INTENSITY`. DeepDVC stays off when the optional Streamline DeepDVC plugin is not installed or the GPU does not support it. HDR10 output is not changed because DeepDVC works on SDR pictures. Both controls and their descriptions are translated in all supported launcher languages.

### Shader scan progress

Shader preparation now reports file scanning before translation.

- Scan output includes total file count, unique shader count and processed count.
- The Logs progress panel, Play prepare drawer and footer show **Scanned** and `{0} / {1} files scanned` while scanning.
- Scanning fills the first 20% of the shader preparation progress bar. Translation continues on the remaining 80%.
- Existing scan lines without a total file count stay indeterminate until translation progress starts.

### Settings and layout

- **Slider controls:** Settings rows can now use slider controls with a live value readout and filled track.
- **Auto zoom:** Automatic zoom is 5% larger than the previous exact fit. Maximized windows use a 95% factor instead of 90%, and the maximum automatic scale is 1.6 instead of 1.5. Manual zoom also uses the 95% maximized factor.
- **Logs layout:** The Logs page scrolls as a whole when the progress panel, console and Compatibility Report do not fit together. The Compatibility Report keeps a minimum height of 180px, and the console surface and footer no longer paint over it.
- **Cache counts and clear:** Cache counts read large pipeline and manifest files in a stream and stop safely at a torn tail. Cache clear refreshes the counts in the launcher and keeps `created-pipelines.bin`, `warm-manifest-v2-*.bin`, `core-textures-source-v1.json`, `detailed-textures-source-v1.json` and `requests-v1.tsv` for the next rebuild. Other generated cache data is removed.

## Runtime and shaders

### DirectStorage and uploads

- Small DirectStorage queue requests are raised to 2048 entries. A title request above that value is kept as requested.
- Texture uploads record all mips of one texture on one command list in a single copy batch.
- Copy queue fences are double-buffered. The direct queue waits on the newest copy signal while the copy queue advances.

### Pipeline blobs and memory

Queued pipeline blobs are capped at 256 MiB and at one eighth of available commit headroom, with a 16 MiB floor. Offline preparation workers wait up to 100 ms for room, the same as live workers. This keeps a large prewarm rebuild from exhausting memory when many pipeline blobs are queued.

### Stripped console shaders

- The DXIL parser now separates fixed header validation from LLVM bitcode validation.
- Console containers with stripped or absent LLVM bitcode are classified by their native stages instead of being rejected as malformed.
- Wrapped stripped console shaders go through the same native RDNA2 translation path as Play.
- `koelsch.exe shader-info` reports containers without LLVM bitcode; use `--verbose` for per-container XDAT and xbop details.
- The translator source hash changed, so existing CPU shader translations refresh once. Pipeline and texture cache formats are unchanged.

### RT memory, DeepDVC and profiling

- **RTXMU-style BLAS packing (NVIDIA):** Small prebuilt acceleration structures share 64 MiB slabs aligned to 256 bytes. Structures larger than 32 MiB get their own slab. Post-build compaction processes at least 96 structures per pass. Set `LARP_RTXMU=0` to disable.
- **DeepDVC:** The final SDR back buffer is evaluated through Streamline when `LARP_DEEPDVC=1` and the optional plugin is available. HDR10 frames skip DeepDVC.
- **Work Graphs logs:** Batched acceleration-structure build and ExecuteIndirect hook activity is counted while the Work Graphs and NVAPI Multi-Draw switch is on. Public NVAPI multi-draw is D3D11 only, so D3D12 ExecuteIndirect stays on the standard call.
- **NVTX markers:** Optional NVTX ranges mark frame submission, shader translation, copy transfers and DirectStorage texture uploads. They load from `nvToolsExt64_1.dll` when present and are no-ops otherwise. Set `LARP_NVTX=0` to disable.

## Other features in v0.0.8-beta

KOELSCH covers the full path from setup to play. These features are also included in this release:

- **Game profiles and presets:** Series S, Series X, PS5 Pro and Handheld console profiles; Max FPS, Performance, Balanced and Quality graphics presets; Handheld Optimization Mode with Balanced, Battery Saver and Plugged-In Performance presets; VRAM fit guidance and Undo.
- **Upscaling, frame generation and latency:** DLSS, FSR, XeSS 3 and TAAU; Native/DLAA through Ultra Performance modes; RCAS/CAS sharpening; Ray Reconstruction, DLSS model presets, INT8 Acceleration and experimental DLSS 5 Neural Rendering; DLSS Frame Generation 2x to 4x with the built-in Universal MFG-Unlocker 1.7.3, FSR frame generation and XeSS frame generation; NVIDIA Reflex, experimental Reflex 2 Frame Warp and AMD Anti-Lag 2.
- **Vendor tuning:** NVIDIA RTX, AMD Radeon (experimental) and Intel Arc tabs with vendor features, optional runtimes and one-click master switches. NVIDIA DeepDVC is new in this release.
- **Display, HDR, world and camera:** resolution presets, borderless or windowed mode, VSync, tearing, frame-rate caps, gamma, HDR10 sliders, the F9 performance overlay and performance alerts, quality and world tuning, effects and camera options, built-in VI-Ultrawide, photo-mode PNG export and experimental weather and rain fixes.
- **Controls and controllers:** native PC keyboard and mouse, partial trigger pressure, aircraft controls, prompt styles, rebinding and the live F10 editor, PlayStation input modes, DualSense adaptive triggers, light bar and haptics, stick response curves and live hotkeys.
- **Launcher, library, saves and mods:** Play, Settings, Saves, Mods, System and Logs pages; game-copy library with manifest artwork; named profiles; Saves backups, restore and import; native `.dll` and `.asi` mods plus VISE loader, plugins and Luau scripts; PC Setup checks; runtime manager; logs and crash help; previous versions and updates; portable mode; quick-play shortcut; shared installation locks; launcher languages; experimental Linux launcher.
- **Preparation and diagnostics:** shader preparation in Full, Balanced and Fast modes; Essential, Complete and Complete + Core Textures prewarm; lazy pipelines and cache reuse; crash diagnostics; runtime stability fixes; command-line tools.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2, FMA and BMI2).
- **Minimum GPU** is **NVIDIA RTX** or **AMD Radeon RX 6000+ (RDNA 2+)**, with **8 GB or more of VRAM** on either family. NVIDIA RTX is the tested configuration. GPUs without mesh shaders may show missing objects.
- A Direct3D 12 GPU and driver with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 for direct descriptor indexing, and support for 32-lane waves. Hardware ray tracing requires DXR.
- Microsoft Direct3D 12 Agility SDK 1.620.2 beside the executable on Windows. Install it from **System -> Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.
- AMD Radeon support is experimental. Even high-end GPUs may crash, show missing textures or fail to start. Start with FSR and frame generation off.
- Selected Radeon RX 7000 cards enable the car glass shader by default. RX 6000, RX 9000 and unrecognized Radeon devices skip it because some drivers hang or crash during compilation. Car windows may appear dark or flicker when it is skipped. Set `LARP_AMD_GLASS_PREPASS=0` before starting the launcher to disable the shader on other Radeon cards.
- Linux support is experimental; see the Linux guide in the source tree.

## Notes

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of the supported Xbox Series title. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under GPL-3.0; see `LICENSE`. Third-party notices ship in `licenses/`, and the repository credits list upstream authors.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

## Support and changelog

- Bugs and feature requests: [KOELSCH on GitHub](https://github.com/TheRealDimas/koelsch/issues)
- Releases: [TheRealDimas/koelsch releases](https://github.com/TheRealDimas/koelsch/releases)
- Source code: [TheRealDimas/koelsch](https://github.com/TheRealDimas/koelsch)
- Upstream project: [VODKA on GitHub](https://github.com/skuza-oss/vodka)

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.7-beta...v0.0.8-beta
