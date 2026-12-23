# KOELSCH

**KOELSCH is a general-purpose Xbox Series S / X compatibility layer for Windows x64, not a single-game port.** It is engineered to support as many user-supplied Xbox Series titles as possible. It runs each title from a copy you supply and is independent of any game developer, publisher or platform holder.

KOELSCH is a standalone Windows x64 fork of [VODKA](https://github.com/skuza-oss/vodka) by **skuza**, built on `larp`, an Xbox Series compatibility layer. On top of the VODKA runtime, KOELSCH adds console and handheld profiles, graphics presets, upscaling and frame generation controls, NVIDIA RTX, AMD Radeon and Intel Arc tuning, AMD Ryzen and Intel Core CPU scheduling, a hardware-accurate Auto-Optimizer, a built-in frame-time benchmark, native PC keyboard/mouse and controller support, HDR and camera controls, a multi-title library with green Xbox Series disc cases, photo-mode export, mods, save management and a handcrafted dark-slate and warm-gold Kölsch-themed launcher.

KOELSCH is an independent, open-source project licensed under the GNU General Public License v3.0 (GPL-3.0). It is not designed, restricted or intended for a single video game. The `larp` runtime continues to widen system-call, audio, storage and shader translation so more Xbox Series titles can run from user-supplied files.

## How KOELSCH Works

Rather than modifying or redistributing game code, KOELSCH operates as a clean-room translation and runtime environment, comparable in concept to Wine or Proton. It translates Xbox Series system calls and graphics workloads onto standard PC hardware in real time:
• Graphics & Shader Translation (D3D12X → PC D3D12): Translates Xbox Series Direct3D 12 extensions, RDNA2 shader bytecode, enhanced barriers, and unified-memory allocations into standard Windows D3D12 and DXIL pipelines.
• Multi-Vendor Hardware Acceleration: Provides unified runtime hooks and driver-level tuning across NVIDIA RTX, AMD Radeon, and Intel Arc GPUs, alongside AMD Ryzen and Intel Core hybrid CPU scheduling and Handheld Optimization Mode.
• General-Purpose Prewarming & Diagnostics: Includes a dynamic shader, 100,000+ pipeline state object (PSO), and core/detailed texture prewarm engine, a hardware-accurate auto-optimizer, and built-in frame-time benchmarking designed to scale across different engines and titles.

## Current Status & Multi-Title Roadmap

• Stable release: v0.1.5 shows completed setup fixes in green on success and in red on failure, keeps the passed checks list open so the result stays visible, gives Windows child processes a fallback `ALLUSERSPROFILE` folder so the NVIDIA shader cache profile check matches elevated fixes, and labels shader scanning in the Prepare drawer with **Shaders found** and a file scan fraction. It keeps the rest of the v0.1.4 feature set and caches compatible.
• Expanding Library Support: Engineering continues to generalize larp system-call stubs, audio and storage handlers, and shader translation passes so KOELSCH can boot and run as many user-supplied Xbox Series titles as possible out of the box.
• Multi-title isolation: Library roots and game folders are unlimited, and every title keeps its own TitleId-scoped saves, mods, DLC, overrides and virtual filesystem.

## Legal & Clean-Room Notice

• No Game Files Included: This repository, its commit history, and its release packages contain zero copyrighted game files, executables, assets, decryption keys, saves, or proprietary vendor SDK binaries.
• User-Supplied Software Only: Users must supply their own legally obtained copies of Xbox Series titles. KOELSCH is an independent community project and is not affiliated with, endorsed by, or connected to Microsoft or any game developer or publisher.

## Features

KOELSCH covers the full path from setup to play: system checks, runtime downloads, a game-copy library, graphics and vendor tuning, input, mods, saves, diagnostics and rollback.

### Game profiles, presets and handheld

- **Console profiles** - **Series S** saves VRAM, **Series X** adds detail, **PS5 Pro** maxes visuals with curated high/ultra world, lighting, ray-tracing and texture overrides (needs 12 GB or more VRAM and adds about 1 GB of VRAM use), and **Handheld** uses tight shared-memory budgets. Changing a profile applies its full settings set, and **Undo** restores the previous values.
- **Handheld Optimization Mode** - scales the launcher for 7–8 inch high-DPI screens, enables controller navigation and applies a low-power game preset. It shows a live pill with battery %, charging state, APU watts, temperature and unified VRAM use, and detects handheld hardware automatically. Three profiles are available: **Balanced** (1280×800, 5 GiB card budget, 45 FPS cap), **Battery Saver** (1280×720, 4 GiB, 40 FPS cap) and **Plugged-In Performance** (1664×936, 6 GiB, 60 FPS cap). Each selects the matching vendor upscaler, VRS and latency features, plus a draw distance and crowd/traffic density suited to its power profile. Turning the mode off restores the desktop-safe baseline.
- **Graphics presets** - **Max FPS**, **Performance**, **Balanced** and **Quality** set upscaler mode, upscaling and 2× frame generation (DLSS with the MFG unlocker preloaded on RTX, FSR otherwise), texture detail, draw distance and crowd/traffic density in one click. A custom mix shows as your own preset. Every preset supports **Undo**.
- **Upscaling quick setup** - **Apply RTX preset** or **Apply FSR 2× Setup** in **Settings → Upscaling & Frame Gen**, with launch overrides skipped when your configuration pins those values.
- **VRAM fit** - the launcher checks detected VRAM against the selected profile, warns when PS5 Pro needs more memory, and shows the expected render size beside each upscaler mode.

### Upscaling, frame generation and latency

- **Upscalers** - NVIDIA **DLSS** (Streamline 2.14.16), AMD **FSR** (FidelityFX 2.4.0 and the FidelityFX SDK runtime with FSR 3.1/4), Intel **XeSS 3.0.2**, and the game's own **TAAU**. Modes: Native/DLAA, Ultra Quality, Quality, Balanced, Performance and Ultra Performance. Auto picks Quality on Series S and Performance on Series X. DLAA on Series S is experimental up to 2560×1440. Scaled render sizes round to 16-pixel tiles, and the launcher shows the expected input resolution.
- **Sharpening** - adjustable strength from Off to 1.0; AMD RCAS (anti-ringing, denoise) or CAS (contrast-adaptive) under DLSS, FSR's own RCAS under FSR.
- **DLSS extras** - **Ray Reconstruction** denoises ray-traced reflections and shadows (optional runtime); **DLSS model presets** include Default (K) and M, L, K, J, E, D, C, B and A; **DLSS INT8 Acceleration** speeds up DLSS on RTX 20/30 (optional runtime); and experimental **DLSS 5 Neural Rendering** runs at internal resolution before upscaling with 100%, 75%, 50% or 25% model resolution. It uses a signed NVIDIA model on RTX 50/Blackwell and a SHA-256-verified openNR fallback on RTX 20/30/40 with driver 610.88 or newer.
- **Frame generation** - **DLSS Frame Generation** at 2×, 3× or 4× works natively on RTX 40/50 and on RTX 20/30/40 through the built-in **Universal MFG-Unlocker 1.7.3** (a custom DLL can be selected). **FSR frame generation** runs at 2× on any supported card. **XeSS frame generation** runs at 2× on NVIDIA/AMD and up to 4× on Intel Arc with the XeSS frame-generation libraries. Upscaler and frame generator can be mixed, such as DLSS upscaling with XeSS frame generation.
- **Latency reduction** - **NVIDIA Reflex** (Off, On, Boost), experimental **Reflex 2 Frame Warp** with optional runtime and a 1.0°–4.0° reach control, and **AMD Anti-Lag 2** on Radeon.
- **Runtime callouts** - when a selected feature needs a missing runtime (XeSS, Neural Rendering, Frame Warp, Ray Reconstruction, DLSS INT8), the launcher shows an Install button for it.

### NVIDIA RTX

The **NVIDIA RTX** settings tab exposes independent switches for supported RTX cards and a **One-Click Master Optimization Switch** that enables every supported RTX feature with a verified runtime, skips missing optional DLLs with a link to **System → Runtimes**, and supports atomic **Undo**.

The same switches are in the in-game **F10** menu under **NVIDIA RTX** and save to `settings.ini`. An explicit F10 choice overrides the launcher's switch on later starts; leave a switch at default to follow the launcher again.

- **RTX Neural Texture Compression (NTC)** - AI texture compression to cut VRAM use and reduce pop-in (optional runtime).
- **NVIDIA RTX IO** - GPU asset decompression through DirectStorage/GDeflate to reduce traversal stutters (optional runtime).
- **ReBAR Heap Tuning** - maps unified memory directly into dedicated VRAM through Resizable BAR.
- **GPU Work Graphs & NVAPI Multi-Draw Indirect** - lets the GPU schedule draw calls itself instead of using software indirect guards (requires NVAPI and D3D12 Ultimate extensions).
- **RTX Mega Geometry** - updates complex ray-tracing meshes incrementally instead of rebuilding them every frame.
- **Opacity Micromaps (OMM) & Displaced Micro-Meshes (DMM)** - speeds up ray-traced foliage, fences and fine geometry.
- **Shader Execution Reordering (SER)** - groups divergent ray-tracing and shader threads for steadier frame times.
- **NVAPI Direct Queue & PSO Cache Overrides** - padded copy/direct transfers and driver shader-cache overrides to reduce stutters.
- **NVAPI Driver Settings (DRS) Auto-Tuning** - sets shader cache and low-latency driver profiles on launch.
- **NVAPI Fast-Clear & Depth Bounds Extensions** - skips shading outside light volumes for faster night and neon scenes.
- **NVAPI Async Compute & Copy Queue Priority** - keeps background compute from stalling presentation or causing cloth flicker.
- **NVAPI Virtual Memory & Tiled Resource Aliasing** - shares VRAM pages across textures and buffers to reduce crashes on 8 GB cards.
- **NVAPI Variable Rate Shading (VRS) Tier 2** - lowers shading detail in motion blur and at screen edges to raise FPS.
- **Nsight Aftermath Crash Diagnostics** - saves lightweight `.nv-gpudmp` crash dumps on GPU hangs to locate faulty shaders (optional runtime).
- **DLSS 5 Neural Rendering** and its resolution control are also on this tab.

Optional NVIDIA runtimes install from **System → Runtimes**: NTC, RTX IO, Nsight Aftermath, NVAPI and D3D12 Ultimate extensions, DLSS, Ray Reconstruction, Reflex 2 Frame Warp, DLSS 5 Neural Rendering models, DLSS INT8 and Streamline. Each download is SHA-256 verified and its upstream license is saved beside it.

### AMD Radeon

The **AMD Radeon** settings tab exposes these switches for RDNA 2+ cards (AMD support is experimental; start with FSR and frame generation off) and a **One-Click Master Optimization Switch** that enables verified FidelityFX, Anti-Lag 2 and RDNA features, skips missing optional DLLs with a link to **System → Runtimes**, and supports atomic **Undo**:

- **AMD FSR Upscaling & Frame Generation** - FidelityFX temporal/ML upscaling and generated frames.
- **AMD Anti-Lag 2** - synchronizes CPU simulation with GPU frame pacing to reduce mouse and controller latency, especially with frame generation.
- **AMD FidelityFX VRS Tier 2** - Tier 2 variable-rate shading on supported Radeon cards.
- **AGS Native RDNA Wave64 Pass-Through** - verifies the AGS runtime and native 64-lane wave support.
- **AGS Depth Bounds & Smart Access Memory (SAM)** - skips out-of-bounds light pixels and maps unified memory directly into Radeon VRAM.
- **Radeon GPU Detective (RGD) Crash Diagnostics** - captures RDNA execution markers and hardware DRED details on GPU hangs to locate faulty shaders.

Optional AMD runtimes are the FidelityFX 2.4.0 package, FidelityFX SDK runtime (FSR 3.1/4, frame generation, denoiser and Brixelizer), Anti-Lag 2 SDK, and AGS with RGD.

### Intel Arc

The **Intel Arc** settings tab exposes dynamic XeSS, XeLL, IGCL and Xe-Core switches plus a **One-Click Master Optimization Switch** that enables every supported Arc feature with a verified runtime, skips missing optional DLLs with a clear link to **System → Runtimes**, and supports atomic **Undo**:

- **Intel XeSS AI Upscaling (XMX)** - uses Arc XMX matrix cores to reconstruct sharp high-resolution frames from a lower internal resolution.
- **Intel XeSS Multi-Frame Generation (2×–4×)** - generates up to three extra frames per rendered frame on Arc GPUs through `libxess_fg.dll`.
- **Intel Xe Low Latency (XeLL)** - synchronizes CPU input polling with GPU rendering through `libxell.dll` to cut mouse and controller lag.
- **IGCL Driver & ReBAR Heap Optimization** - maps unified console memory into Arc VRAM through Resizable BAR, checks `ControlLib.dll` through IGCL and warns when ReBAR is off.
- **Xe-Core Wave & SIMD Shader Scheduling** - tunes translated Xbox shaders for Intel Xe SIMD lanes to prevent register spills and stutters.
- **Arc Hardware VRS Tier 2 & ExecuteIndirect** - uses hardware variable-rate shading and GPU indirect draw dispatch to raise FPS in dense scenes.
- **DirectStorage GPU Decompression (Xe Compute)** - decompresses game assets on Arc compute units to reduce fast-driving texture pop-in.
- **Hardware DRED diagnostics** - GPU crash details capture hardware breadcrumbs on supported Arc devices alongside the shared Direct3D 12 DRED path.

Optional Intel Arc runtimes install from **System → Runtimes**: Intel XeSS 3 SDK (AI Upscaling, Multi-Frame Gen & XeLL with `libxess.dll`, `libxess_fg.dll` and `libxell.dll`), and Intel Graphics Control Library (IGCL) & D3D12 Extensions, which verifies the Intel driver's `ControlLib.dll` in `System32` and installs Agility `D3D12/D3D12Core.dll`. Each download is SHA-256 verified and does not redistribute Intel driver files.

### Auto-Optimizer

The **Auto-Optimizer** on the Play page scores the detected hardware and offers **Low-End**, **Mid-End**, **High-End**, **Custom** and automatic plans:

- Hardware scoring reads DXGI VRAM budget, exact DedicatedVideoMemory, physical CPU cores, system RAM, game-drive type, Resizable BAR or Smart Access Memory state, handheld detection, Intel Arc model class and the Arc ReBAR guard. It chooses a lower tier for 8 GB cards and entry-level Intel Arc cards, or when the CPU, RAM or storage cannot feed the GPU.
- Each tier sets vendor-matched upscaling and frame generation (DLSS on RTX, FSR on Radeon, XeSS on Arc, 2× frame generation), console look, world detail, streaming speed, latency features and vendor toggles. Low-End targets Series S detail with Balanced streaming, Mid-End targets Series X detail with stronger vendor features, and High-End targets PS5 Pro detail with Ultra streaming when an NVMe drive and ReBAR or SAM are present.
- Texture prewarm uses the available DXGI VRAM at startup with no percentage cap and no System RAM staging. The Auto-Optimizer does not apply a video memory limit.
- Editing any managed setting switches the badge to **Custom**, records the base tier, keeps all edits and never overwrites them on restart. A tier can be saved as a named profile. **Undo** restores the previous settings and vendor toggles in one step.

### CPU tuning (AMD Ryzen and Intel Core)

The **Advanced** tab exposes CPU topology and SIMD controls that the Auto-Optimizer also sets from CPUID:

- **AMD Ryzen X3D / CCD Core Pinning** (`LARP_AMD_X3D_PINNING`) - keeps render and game threads on the 3D V-Cache CCD (CCD0) and isolates background workers on Ryzen X3D processors.
- **AMD Zen 4/5 AVX-512 Acceleration** (`LARP_AMD_AVX512`) - enables 512-bit vector fast paths on Zen 4 and Zen 5 CPUs when the operating system reports AVX-512 state support.
- **Intel Hybrid P-Core / E-Core Isolation** (`LARP_INTEL_HYBRID_ISOLATION`) - pins rendering and input to P-cores and moves shader compilation and streaming to E-cores on hybrid Intel Core processors, using Thread Director and Hardware Feedback Interface facts when present.
- **CPU Boost & Low-Latency Timer Lock** (`LARP_CPU_BOOST_TIMER_LOCK`) - prevents Windows core parking and enforces a 1 ms system timer while the game runs.

### Built-in benchmark

The runtime includes repeatable frame-time logging for every run. Set `LARP_LOG_FILE` to an absolute path outside the repository to write the full log, including frame interval windows (`times between presents over ...`), periodic frame lines with CPU preparing, GPU, copy-back and draw counts, the card memory summary and world-entry capture lines. `scripts/benchmark_report.py` turns one or more logs into a report:

```powershell
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log"
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log" --json --output "$env:TEMP\report.json"
```

The report totals frame intervals and reports median, 95th and 99th percentile and longest intervals, CPU and GPU frame costs, draw counts, world-entry time (explicit capture or the 500-draw frame proxy) and VRAM peak, low, last, median, budget, headroom and pressure totals. Use capture off for scored runs and follow the matched A/B method in [docs/development/performance.md](docs/development/performance.md).

### Display, HDR, world and camera

- **Display** - resolution presets (16:9, 16:10 and 3440×1440), Borderless or Windowed mode with `Alt+Enter` toggle, VSync, Allow Tearing, frame-rate cap (Auto, 20, 30, 40, 45, 60 or 120 FPS, or Unlimited), gamma, HDR10, performance overlay options and shader-progress visibility.
- **HDR10** - peak brightness, black level, overall brightness and HUD/menu/overlay brightness sliders, editable live in **F10 → HDR & FX**; see [HDR](#hdr).
- **Performance overlay, advisor and alerts** - `F9` shows FPS, frame time, video memory use, actual render and output sizes, and a live `Limiter:` readout (FPS cap, GPU, CPU, video/system/shared memory pressure or shader compilation wait). The panel scales from 75% to 200%. Perf Alerts can be Auto, Always or Off; alerts warn about full video memory, low RAM/pagefile or shared GPU memory, and a large pipeline backlog. `F11` dismisses alerts or hides the Always bar. Set the F9 panel position, F10 menu size (75% to 115%) and overlay opacity (40% to 100%) in **F10**, or with `LARP_PANEL_POSITION`, `LARP_MENU_SCALE` and `LARP_OVERLAY_OPACITY`.
- **Quality & World** - texture detail (Full, −1 Level or −2 Levels), mapped placement (on or off, applies at the next start), draw distance scale, and crowd and traffic density from 0% to 150%.
- **Effects & Camera** - motion blur, depth of field, vignette, aim/speed vignette, dark screen edges, heat haze, first-person view (`F7`) and first-person FOV from 70° to 120°; see [Post-Processing & Screen Effects](#post-processing--screen-effects) and [First-person camera](#first-person-camera). Motion blur limit and scale are under Advanced tuning.
- **Ultrawide and any resolution** - built-in VI-Ultrawide layouts for 21:9, 32:9 and other aspect ratios, with HUD, menus and loading art fitted; see [Ultrawide](#ultrawide-built-in-vi-ultrawide).
- **Photo mode export** - saves full-size PNG captures (HDR10 converted to SDR) to the `screenshots` folder in the active data directory.
- **Weather and rain fixes** - experimental Dynamic Weather Fix and Rain Fix for missing free-roam rain on supported builds; missions and cutscenes keep their own weather.

### Controls and controllers

- **Native keyboard and mouse** - 1:1 raw mouse aiming, context-aware on-foot/driving/boat/aircraft controls, native actions (`H` headlights, `G` quick throw/detonate, `X` swap shoulder, `Ctrl` dive, `RMB` drive-by aim, scroll-wheel weapon switching, 0 ms minigame right-stick detection), partial trigger pressure (`U`/`O` with `7`/`8`/`9`/`0` and `Alt`), aircraft throttle/pitch/yaw/gear controls, and PC key-cap, Xbox or PlayStation prompts.
- **Rebinding and live F10 editor** - remap keyboard bindings and options in the launcher, supply a custom `bindings.ini`, or edit live in the in-game **F10** menu (Picture, HDR & FX, NVIDIA RTX, Untested and Controls pages, keyboard or gamepad driven).
- **Movement and camera options** - Sprint Mode (Tap A, Hold A, Click LS, Hold LS), Automatic controller layout, prompt style (Auto, PC Keys, Xbox, PlayStation), and vehicle camera auto-center (`F8` cycles Auto 1.5 s / Off / Stock).
- **PlayStation / DualSense** - PlayStation input mode Auto, Native or SDL; adaptive triggers with Strong/Medium/Weak/Off strength; light bar (Dynamic, Off, Blue, Red, Amber, Magenta, White); USB haptics; and vibration strength in the game's controller settings.
- **Stick response** - separate left and right stick sensitivity and Linear/Quadratic response curves, applied live.
- **Live hotkeys** - `F5` force on-foot toggle, `F6` cursor lock/unlock, `F7` first-person view, `F8` vehicle camera auto-center, `[` / `]` aim sensitivity, `F9` performance overlay, `F10` settings and live Controls, `F11` hide perf alerts, `Alt+Enter` borderless/windowed toggle.

### Launcher, library, mods and saves

- **Launcher pages** - **Play**, **Settings**, **Saves**, **Mods**, **System** and **Logs**. Settings has 13 tabs: Display, Upscaling & Frame Gen, NVIDIA RTX, AMD Radeon, Intel Arc, Quality & World, Effects & Camera, Mouse & Keyboard, Controller, Game & Launcher, Folders, Advanced and Experimental. Search and changed-only filters help find settings; any section can be reset to defaults.
- **First-run setup** - a guided checklist on Play walks through the game folder (or executable on Linux), which it can auto-detect, the KOELSCH core, optional save import from detected installs, optional shader preparation, Linux runner setup and optional PC recommendations. Optional steps can be skipped or reviewed later, and Play unlocks as soon as the required paths are valid.
- **Game copies library** - add, select, sort (Recent or Name), rename and remove unlimited game folders and library roots; each copy remembers its folder, library console profile (Series S or Series X) and last-played time. The green translucent Xbox Series disc case shelf reads box art from `MicrosoftGame.Config` with molded header, spine and hinge details and a translucent disc-hub fallback. There is no fixed executable-name lock, and removing a copy only forgets it.
- **Multi-title isolation** - saves, mods, DLC, override packs and the virtual filesystem are scoped by TitleId, so extra titles and DLC stay separate from each other and from the active title.
- **Named profiles** - switch profiles on the Play page or manage them in **Settings**: create, rename, delete, import and export shareable JSON profiles; `Default` is always available. Profiles keep local paths and DLC choices, while exported JSON leaves out machine-specific paths.
- **Saves page** - shows current saves and newest save time, lets you open the folder, make a manual backup, browse backups with slot counts and restore one, detect saves from other installs (or pick any folder), and preview/import saves. KOELSCH automatically backs up saves before a restore, import or KOELSCH update, keeps the ten newest managed backups plus every backup less than 24 hours old, and rolls back a failed restore. Importing merges story slots and keeps other story slots already present.
- **Mods and VISE** - enable or disable native `.dll`/`.asi` mods, search an optional extra folder, skip duplicate names, and see load errors in Logs. VISE has its own loader, plugins and scripts section; Luau scripts need `vise-luau.asi`.
- **PC Setup** - checks pagefile, NVIDIA shader cache profile, GPU selection on dual-GPU systems, hardware-accelerated GPU scheduling, driver version, game files, controller remappers, overlays, RAM, disk space and VRAM-based settings. **Apply all recommended** fixes them together where possible (some need administrator approval and a restart), and the same page can import LarpCity saves after backing up KOELSCH's saves.
- **Runtimes** - recommended and optional packages with **Verified**, **Not installed** or **Needs repair** status, missing-DLL notes, **Install**, **Repair**, **Import file…** for offline installs, **Open folder**, **Verify all runtimes** and runtime-folder path copy. Downloads use pinned SHA-256 hashes and save licenses.
- **Logs and crash help** - live process output, line filter, copy, clear, jump to latest, copy diagnostics and open logs folder. The launcher also diagnoses common failures (out of VRAM, pagefile exhaustion, GPU crashes/resets, missing runtime files) and offers targeted fixes or settings tips.
- **Previous versions and updates** - roll back the launcher and runtime together to eligible stable releases from v0.0.1 onward; game files and caches stay in place. **Check updates** returns to the latest release, and installing an update backs up saves first. If the release API is unavailable or rate-limited, the launcher reads the public release feed instead.
- **Data root, portable mode and offline use** - `KOELSCH_HOME` is the single unified data root. Create `koelsch-portable.txt` beside `koelsch-launcher.exe` to keep settings there, and old VODKA and `app.skuza.vodka` folders migrate automatically on first start. Runtime files can be imported from local files without downloading.
- **Quick-play shortcut** - **Create shortcut** adds a desktop shortcut that starts the game directly with your saved settings through `--play`, without opening the launcher (Windows `KOELSCH.lnk` or Linux `KOELSCH.desktop`). It uses the same preflight and runner as Play, and handles startup failures with the same recovery actions.
- **Shared installations** - persistent lock files protect an installation while Play, shader preparation, runtime install or update operations use its files, so a second launcher or user waits instead of modifying the same folder.
- **Game and launcher options** - game language, skip intro movies, minimize launcher while playing, dynamic weather and rain fixes, launcher language, theme and palette, UI scale, and remembering window size and maximized state.
- **Languages** - 14 launcher languages: English, Arabic, Simplified and Traditional Chinese, Spanish, Brazilian Portuguese, French, German, Russian, Italian, Polish, Turkish, Japanese and Korean. The launcher follows the system display language by default.
- **Experimental Linux launcher** - the same Tauri launcher on Linux with GTK 3 and WebKitGTK 4.1, using Proton via umu or an initialized Wine prefix. It supports importing earlier Linux settings, Proton/Wine runner paths and prefixes, setup checks, verified Microsoft shader compiler installation, and quick-play `.desktop` shortcuts; see the [Linux guide](linux/README.md).

### Advanced tuning, preparation and diagnostics

- **Advanced settings** - async compute queue, rendering threads (Auto or 5–8), texture mip bias, stream budget, video memory limit, texture cache, DirectStorage cache cap, the title's render scale, temporal anti-aliasing, sync interval, motion blur limit and scale, custom MFG-Unlocker DLL, bundled/custom shader replacements folder, and the two optional pack ownership toggles.
- **Shader preparation** - Full, Balanced and Fast modes in the launcher and CLI; see [Shader preparation](#shader-preparation).
- **Prewarm** - prepare shaders, 100k+ pipelines and optional detailed textures (NPCs, interiors, water, buildings, roads, vehicles, foliage) in Essential, Complete or Complete + Core Textures modes with Gentle, Quiet or Fast worker limits for one copy or the whole library, start automatically at launcher startup, resume from cache, and cancel the queue; see [Prewarm](#prewarm).
- **Lazy pipelines and cache reuse** - load faster with Lazy Pipeline Compilation, or keep warm pipeline lists and previously used pipelines across launches for the smoothest first visits; see [Diagnosing long frames](#diagnosing-long-frames).
- **Crash diagnostics** - GPU crash details (hardware DRED where supported), Nsight Aftermath `.nv-gpudmp` dumps, Radeon GPU Detective markers, long-frame hitch logging (`LARP_HITCH_MS`, copy/copyback counters), and tunable scheduling, memory and pipeline options.
- **Runtime stability and fixes** - bundled hand-written shader replacements, shader-cache fallback and write checks, audio crackle fixes, memory/VRAM leak and streaming hitch fixes, upload deduplication, indirect-record validation, save recovery and Direct3D 12 enhanced-barrier/Agility support.
- **Command line** - `koelsch.exe run`, `koelsch.exe config`, `koelsch.exe prepare-shaders` and `scripts/get-runtimes.ps1` for scripted setups, runtime downloads and launches.

**This repository and its release ZIP contain no original game files, game code, game assets, saves, caches, or proprietary SDK binaries.** Supply your own copies of your Xbox Series titles. The project is independent of any game developer, publisher or platform holder. The layer uses replacement HLSL written by hand or adapted from the layer's own shader translation output. See `shaders/replace/README.md` in the source tree.

## Community & support

- Bugs and feature requests: [KOELSCH on GitHub](https://github.com/TheRealDimas/koelsch/issues)
- Upstream project: [VODKA on GitHub](https://github.com/skuza-oss/vodka)
- Source code and releases: [TheRealDimas/koelsch](https://github.com/TheRealDimas/koelsch)

## Requirements

- **Minimum GPU** is **NVIDIA RTX** or **AMD Radeon RX 6000+ (RDNA 2+)**, with **8 GB or more of VRAM** on either family. NVIDIA RTX is the tested configuration. GPUs without mesh shaders may show missing objects.
- ⚠️ AMD Radeon support is experimental (RDNA 2 or newer). Even high-end GPUs may crash, show missing textures or fail to start. Start with FSR and frame generation off.
- Selected Radeon RX 7000 cards enable the car glass shader by default. RX 6000, RX 9000 and unrecognized Radeon devices skip it because some drivers hang or crash during compilation. Car windows may appear dark or flicker when it is skipped. Set `LARP_AMD_GLASS_PREPASS=0` before starting the launcher to disable the shader on other Radeon cards.
- Windows 10 or 11 x64 and an x86-64-v3 CPU with AVX2. For experimental Linux support, see the [Linux guide](linux/README.md).
- A Direct3D 12 GPU and driver with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 for direct descriptor indexing, and support for 32-lane waves. Hardware ray tracing requires DXR. Other GPUs, drivers and the Series X preset may behave differently. [Direct3D 12 descriptor indexing requirements](https://microsoft.github.io/DirectX-Specs/d3d/HLSL_SM_6_6_DynamicResources.html#device-capability).
- On Windows, Microsoft Direct3D 12 Agility SDK 1.620.2 beside the executable. The launcher and downloader also offer DLSS, FidelityFX, Streamline, SDL3 and the optional NVIDIA RTX runtimes (NTC, RTX IO, Nsight Aftermath, NVAPI and D3D12 Ultimate extensions).

## Quick start

For a per-user Windows installation, download `KOELSCH-Setup.exe` and `SHA256SUMS.txt` from the same release. `KOELSCH-Setup.exe` is an NSIS installer. It installs into `%LOCALAPPDATA%\KOELSCH`, needs no administrator rights, creates a Start Menu shortcut, offers a Desktop shortcut, and adds Apps & Features metadata and an uninstaller. If an older Windows Installer version is installed, run Setup interactively and follow the uninstall prompt; silent installs do not remove the older version. Setup also adds the launcher to the taskbar on Windows versions that allow installer pinning. Windows 11 24H2 and later block automatic taskbar pinning; use **Pin to taskbar** on the Start Menu shortcut if needed. Compare the installer hash using `Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.exe` before running it.

For a portable installation, download `koelsch-win64.zip` and `SHA256SUMS.txt` from the same release. Compare the listed hash with the output of `Get-FileHash -Algorithm SHA256 .\koelsch-win64.zip`, then extract the ZIP to a writable folder outside your game directory.

A launcher from before the KOELSCH rename (`vodka-launcher.exe`) cannot auto-update to this release, because its updater accepts only the old archive names. Download and install the new ZIP or installer manually over the old folder. Keep `launcher-config.json`: the new launcher keeps your saved settings and moves old `vodka.exe` paths to `koelsch.exe` beside it. Start `koelsch-launcher.exe` after the manual update. Your existing game folder becomes the first entry in the new game-copy library.

To keep launcher settings beside the executable, create an empty file named `koelsch-portable.txt` next to `koelsch-launcher.exe` before first launch. An old `vodka-portable.txt` marker still works. Existing saves and settings stay where they are.

New installations follow the system display language. Choose **Settings → Game & Launcher → Launcher Language** to switch languages or return to **Follow system language**. This setting only changes the launcher. The game has its own text and subtitle setting.

### GUI launcher

Keep `koelsch-launcher.exe` beside `koelsch.exe`. Start on **Play**, choose your game folder and install the recommended files under **System → Runtimes**. Use **Repair** for files that fail verification. Use the **Play** page for quick graphics settings and profiles, and remap keys in **Settings → Mouse & Keyboard**. Changes save automatically. If the launcher reports a missing Microsoft Edge WebView2 Runtime, install or repair the Evergreen Runtime and reopen the launcher. The `koelsch.exe` command line works without WebView2.

### Optional NVIDIA RTX runtimes

The **Optional** section of **System → Runtimes** uses the same row, verification, download and import pipeline as the other runtime entries. Each entry shows **Verified**, **Not installed** or **Needs repair**, an amber `Missing: <dll>` note, a **↓ Install** button and a `⋯` menu for **Import file…** and **Open folder**.

- **NVIDIA RTX Neural Texture Compression (NTC)** installs the official RTXNTC 0.10.1 Beta runtime as `rtx_ntc.dll` (from the SDK's `libntc.dll`) and checks its SHA-256. The core loads `nvngx_ntc.dll`, `rtx_ntc.dll` or `libntc.dll` dynamically.
- **NVIDIA RTX IO (GPU Decompression / GDeflate)** installs Microsoft DirectStorage 1.4.0 `dstorage.dll` and `dstoragecore.dll`. The core also checks for a driver-provided `nvngx_rtxio.dll` first. `nvngx_rtxio.dll` is not a public redistributable and is not bundled.
- **NVIDIA Nsight Aftermath SDK** installs `GFSDK_Aftermath_Lib.x64.dll`. Turn on **Aftermath Diagnostics** in the F10 NVIDIA RTX tab or the launcher to enable crash dumps; dumps go to `crashes` beside the program. Set `LARP_AFTERMATH` to a dump folder before launch to enable them with that folder when the setting is at default. The core loads the library dynamically only when the switch is on.
- **NVAPI & D3D12 Ultimate Runtime Extensions** verifies the NVIDIA driver's `nvapi64.dll` in `System32` and installs Agility `D3D12/D3D12Core.dll`. It does not copy or redistribute `nvapi64.dll`. The core loads NVAPI dynamically and checks for Agility `D3D12/D3D12Core.dll` beside the executable; D3D12 Ultimate capability flags stay off until a device query fills them.

The core has no static imports of these DLLs. Missing runtimes leave the fallback structures inert and do not stop the game from starting.

To watch the opening videos, turn off **Settings → Game & Launcher → Skip Intro Movies** before starting the game.

**Go back to an older version** in **Settings → Game & Launcher → Previous versions**. Select an eligible stable release from v0.0.1 onward, then confirm **Install and restart**. This changes the KOELSCH launcher and runtime together. Game files and caches stay in place, and installing an update backs up saves first. Older launchers may ignore newer settings, so keep a copy of custom settings and shaders. Use **Check updates** to return to the latest release.

### Game copies library

The **Play** page shows a **Game copies** shelf when KOELSCH knows at least one game folder. Select **Add copy** to add another folder that contains a title copy. Each entry remembers its own folder, console profile (Series S or Series X) and last-played time.

Select a card to make it the active copy. The active card has a gold spine and an **Active** badge; **Play** and shader preparation use that copy from then on. Sort the shelf by **Recent** or **Name**, rename a copy with the pencil button, or remove it with the trash button. Removing a copy only forgets it in the launcher: game files, saves, shaders and caches stay on disk. If you remove the active copy, KOELSCH selects the most recently played remaining copy whose folder is still available, or asks for a game folder again when no usable copy remains.

KOELSCH reads the game title from `MicrosoftGame.Config` when it can and falls back to the folder name. It also reads the manifest's artwork metadata: `SplashScreenImage` for the wide card image, `Square480x480Logo` or `Square150x150Logo` for the square image, `StoreLogo` or `Square44x44Logo` for the small logo, and `BackgroundColor` for the card backdrop. When the exact file is absent, the highest `name.scale-N.ext` or `name.targetsize-N.ext` variant is used. If the primary square or store logo is missing or unreadable, the smaller fallback logo is tried. Images stay local to the game folder and are shown on the copy cards and prewarm rows. The library is stored in `launcher-config.json`. Game copies cannot be switched while the game or shader preparation is running, and **Last played** updates after a successful start.

### First-person camera

First-person FOV requires a supported game executable. Open **Settings → Effects & Camera → First-person FOV** or use **F10 → HDR & FX** in the game. Select **Default** to keep the original camera, or choose 70° to 120°. The number is the base horizontal angle on a 16:9 screen. Zoom and camera effects can change the visible angle. **F7** switches camera mode on supported builds.

### HDR

Turn on HDR in Windows, enable **HDR10** in **Settings → Display**, then restart the game. Adjust the four sliders there or use **F10 → HDR & FX** for live changes. **Default** keeps the game's own picture settings. Other values override the game's HDR menu each time it applies settings.

- **HDR peak brightness** (`hdr_peak_brightness`) sets the brightest highlights. Match your display's peak brightness. Choose 400 to 2000 nits in steps of 100, or 2500, 3000 or 4000. The game defaults to 1000.
- **HDR black level** (`hdr_black_level`) controls shadow depth. Lower values give deeper blacks.
- **HDR brightness** (`hdr_brightness`) controls overall brightness within the peak limit. Both brightness and black level range from 0 to 100 in steps of 5 and default to 50.
- **HDR HUD brightness** (`hdr_paper_white`) sets the brightness of the HUD, menus and overlays. Choose 80, 100, 120, 150 (default), 180, 203, 250, 300, 400 or 500 nits. Direct `koelsch.exe` launches also accept `LARP_HDR_PAPER_WHITE` from 80 to 500. The launcher clears this variable, so use the slider when launching from there.

If the picture starts dim, change an HDR picture value in F10 and change it back. The game normally gets a one-frame black level adjustment shortly after the world appears to refresh its HDR settings. Set `LARP_HDR_REFRESH=0` to disable this startup workaround for troubleshooting.

### Linux launcher

Windows and Linux use the same Tauri launcher. On Linux, install GTK 3 and WebKitGTK 4.1, extract `koelsch-linux-x86_64.tar.gz` on a Linux filesystem and run `./koelsch-launcher` inside the extracted `koelsch` directory. In **System**, choose Proton with umu or an initialized Wine prefix for the Windows runtime, then select **Check setup**. Linux support is experimental. See the [Linux guide](linux/README.md) for dependencies, manual updates and command-line helpers.

### Command line

Open PowerShell in the extracted folder. This example downloads the Direct3D runtime, DLSS, Streamline, MFG-Unlocker (for RTX 20/30/40 DLSS Frame Generation), FidelityFX, and SDL3. Use `-Components D3D12` for the Direct3D runtime alone. Add `NTC`, `RTXIO`, `AFTERMATH` or `NVAPI` for the optional NVIDIA RTX runtimes. The downloader verifies pinned SHA-256 digests and saves upstream license terms beside them.

```powershell
.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,MFG,FSR,SDL3
$env:LARP_DLSS_PATH = Join-Path $PWD.Path 'dlss'
$env:LARP_STREAMLINE_DIR = Join-Path $PWD.Path 'streamline'
$env:LARP_MFG_UNLOCKER = Join-Path $PWD.Path 'mfg\MFGUnlocker.dll'
$env:LARP_FSR_PATH = Join-Path $PWD.Path 'fsr'
$env:LARP_RESOLUTION = '1920x1080'
$env:LARP_FRAME_RATE = '60'
.\koelsch.exe run 'F:\Games\Xbox Series Title\game.exe' --execute --console series-s
```

Replace `game.exe` in the example with the executable in your game folder.

Run `.\koelsch.exe config` to see the active data and cache paths. On Windows they default to `%LOCALAPPDATA%\KOELSCH\data` and `%LOCALAPPDATA%\KOELSCH\cache` under the single `KOELSCH_HOME` root. If a `data` or `cache` folder already exists beside `koelsch.exe`, as in a portable installation, that folder is used instead, and the launcher picks it up on first run too. Set `KOELSCH_HOME` to choose another root, or `LARP_DATA_DIR` and `LARP_CACHE_DIR` to override individual folders.

### DLSS 5 Neural Rendering

Neural Rendering is experimental and off by default. It requires native Windows, an active upscaler and a current NVIDIA driver. Use **Get Runtimes** to install the model. GeForce RTX 50 and recognized RTX PRO Blackwell workstation and laptop GPUs require a signed NVIDIA model and confirmation from NGX. GeForce RTX 20/30/40 and recognized RTX A-series and RTX Ada workstation and laptop GPUs prefer the signed model and can use the SHA-256-verified openNR fallback with driver 610.88 or newer. A model number alone, such as RTX 5000, does not identify the architecture.

### Native DLSS Frame Generation on RTX 20/30/40/50 (Built-in MFG-Unlocker)

On NVIDIA RTX GPUs (including RTX 20/30/40 series), the launcher integrates [Universal MFG-Unlocker v1.7.3](https://github.com/dashdogy/MFG-Unlocker) directly alongside NVIDIA Streamline so you get **native DLSS Frame Generation (2×–4×) + NVIDIA Reflex** with much higher visual quality than FSR Frame Generation:

```ini
upscaler = dlss
upscaler_mode = quality
frame_generator = dlss
frame_generation = 2x
reflex = on
```

Game Default (TAAU) uses the game’s own upscaler. At 1920×1080 it renders at 1280×720. Existing `upscaler = off` settings keep this behavior.

`upscaler_mode` takes `native` (DLAA with DLSS), `ultra quality`, `quality`, `balanced`, `performance` or `ultra performance`.

For Series S DLAA, select an output resolution up to 2560×1440, then choose DLSS and Native / DLAA. Auto works if it selects DLSS. Native mode is experimental on Series S and falls back to Quality if the memory checks fail.

With DLSS, FSR or XeSS, Auto selects Quality on Series S and Performance on Series X. Scaled render sizes round to whole 16-pixel tiles to keep reflection buffers aligned: at 1920×1080, Quality renders at 1280×720 and Performance renders at 960×544 on either profile (1920×1088 for Series X Performance at 3840×2160). DLAA uses the exact output resolution. The launcher shows the expected input size beside each mode. Press F9 to see the game’s actual render and output sizes. The separate DLSS model preset changes how DLSS processes the image.

Choose **Performance overlay size** in **Settings → Display** or **F10 → HDR & FX** to resize the F9 panel from 75% to 200%. The panel shrinks to fit smaller windows. The default is 100%. An explicit `LARP_PANEL_SCALE` value such as `125%` overrides the saved size.

**XeSS frame generation** - Install **Intel XeSS** under **Runtimes**, set **Frame generation** to **2x**, then select **XeSS** as the **Frame generator** on NVIDIA or AMD. Restart the game. You can keep DLSS as your upscaler. This selects Intel’s swap chain and skips MFG Unlocker. It does not load a separate XeSS engine from an external SM86 pack.

FSR is also available for both upscaler and frame generator (`frame_generator = fsr`, `frame_generation = 2x`).

### PC Setup

The launcher's **PC Setup** page checks the usual causes of crashes and low frame rates: pagefile, NVIDIA shader cache profile, which GPU runs `koelsch.exe` on PCs with two GPUs, hardware-accelerated GPU scheduling, driver version, game files, controller remappers, overlays, RAM and disk space, plus settings for your card's VRAM. **Apply all recommended** fixes them in one go (pagefile and GPU scheduling ask for administrator approval and a restart). Coming from LarpCity? The same page finds your LarpCity saves and imports them, backing up KOELSCH's own saves first.

### Mods

Open **Mods** in the launcher and select **Open folder**. Copy trusted `.dll` or `.asi` files directly into the `mods` folder beside `koelsch.exe`. Return to the launcher to refresh the list. Mods can access your files and run code on your PC.

Close the game before switching mods on or off. The next launch uses the enabled files. Check **Console** for load errors. The optional extra folder is searched first. Duplicate names can be skipped, and an ASI host manages nearby ASI files.

**Native mods** and **VISE** are separate. Disabling native mods leaves VISE active. If VISE is installed, manage its loader, plugins and scripts in its own section. Luau scripts need `vise-luau.asi`. The launcher leaves conflicting files alone.

For command-line use, `LARP_MODS_DIR` adds a search folder and `LARP_NO_MODS=1` disables native mods. Native loading is based on LarpCity.

### Ultrawide (built-in VI-Ultrawide)

Turn on **Ultrawide** in **Settings → Display** (or set `LARP_ULTRAWIDE=1`) to play at your monitor's own resolution: 21:9, 32:9 or any other shape, with the HUD and menus laid out for it and the loading art fitted. It is [VI-Ultrawide](https://github.com/outcome/VI-Ultrawide) by **outcome**, built into `koelsch.exe` (no `dxgi.dll` needed). Its options (a fixed `res_x`/`res_y` instead of the monitor's, `fov_scale`, `hud_scale`, `disable_upscaling`, ...) are in `ultrawide\uw-options.ini` beside `koelsch.exe`, created on the first start with it on. Off by default; 16:9 players need nothing.

**Ultrawide and 16:10 monitors** - Choose **3440×1440** or a 16:10 size under **Resolution**, or set `LARP_RESOLUTION` to a preset such as `3440x1440`. These presets use VI-Ultrawide’s resolution, aspect ratio and UI fixes automatically, even with the Ultrawide toggle off. They ignore `uw-options.ini`. To return to a standard mode, turn off Ultrawide and choose Default or a 16:9 resolution.

### Native PC Keyboard & Mouse Controls

KOELSCH ships with native 1:1 raw mouse aiming, context-aware per-seat driving/boat/aircraft controls, native game actions (`H` headlights, `G` quick throw/detonate, `X` swap camera shoulder, `Ctrl` underwater dive, `RMB` drive-by aim without braking, scroll-wheel weapon switching, 0 ms minigame right-stick detection), PC keyboard key-cap / PlayStation button prompts, and a live in-game **`F10 → Controls`** editor (ported from `CNF-Mouse-Keyboard`, `Night6767/NativeKeyboardandMouse`, `Darner`, and `larpcity/larp`, GPL-3.0-or-later).

With multiple controllers connected, Auto checks for duplicate input from remapping software. This can delay PlayStation buttons and triggers by about 16 ms. Two simultaneous button presses on different controllers can look like a duplicate. If a PlayStation controller does not respond, install **SDL3** under **Runtimes** and choose **SDL** under **Settings → Controller → PlayStation input**. Restart the game. **Native** gives the controller priority and pauses other controllers while it reports input. **Auto** respects your existing environment overrides. Switching input modes keeps your saved trigger and vibration preferences. If the mouse pointer stays visible while you use a controller, try setting `LARP_HIDE_PAD_CURSOR=1`.

Keep your current controller scheme. With the default keyboard bindings, use **Shift** to run, **Space** to jump or use the handbrake, **Ctrl** to crouch or lean, **N** for the horn, and **Enter** to confirm menus. For automatic repeated taps, assign **Shift** to **Auto-Sprint Key** and choose **Tap A** under **Sprint Mode**. To mute controller feedback, set **Vibration & Haptics Strength** to **0** in the game's controller settings.

**Partial trigger pressure** - For a minigame that needs a steady trigger, hold **U** for LT or **O** for RT. Each starts at 50%. For a single-trigger prompt, a vehicle interaction, or a minigame that doesn't detect these keys, hold **Alt** as well (the default **RightStickMouse** modifier).

| Hold | Decrease | Increase |
| --- | --- | --- |
| **U** for LT | **7** | **8** |
| **O** for RT | **9** | **0** |

Use the top row of number keys. Release the number to keep that pressure, then release **U** or **O** to let go of the trigger. You can hold both triggers at different levels. For example, to steady engine RPM, hold **Alt + O**, tap **9** or **0** until the gauge is in range, then keep holding **Alt + O**. Existing key assignments take priority. In detected two-trigger minigames, the mouse buttons also raise pressure gradually while held and lower it on release.

**Aircraft** - With keyboard driving enabled, pilots use **W/S** for throttle, **Shift/Ctrl** for pitch, **Q/E** for yaw and **G** for landing gear. Throttle follows the forward and back bindings. Choose two non-conflicting pitch keys under **Vehicles & Aircraft** to keep those keys on throttle. If either direction has no usable key, forward and back control pitch instead.

- **Live hotkeys:** `F5` Force On-Foot toggle · `F6` cursor lock/unlock · `F7` First-Person View · `F8` cycle vehicle camera auto-center (`auto` 1.5 s / `off` / `on`) · `[` / `]` live AimSensitivity · `F9` performance HUD · `F10` settings & live Controls · `Alt+Enter` borderless fullscreen toggle.

### Photo mode export

Use the game's capture action in photo mode to save a full-size SDR PNG. The file is in the `screenshots` folder under KOELSCH's active data directory. Run `koelsch.exe config` to see the directory, or set `LARP_DATA_DIR` to choose it. HDR10 captures are converted to SDR for the PNG.

### Post-Processing & Screen Effects

In **Settings → Effects & Camera** (also in `settings.ini` and the in-game `F10` menu), you can toggle:

- **Motion Blur** (`motion_blur`) - camera and object motion blur.
- **Depth of Field** (`depth_of_field` / `LARP_DEPTH_OF_FIELD=0`) - *experimental*; disables depth-of-field blur so everything stays in focus.
- **Vignette** (`vignette` / `LARP_VIGNETTE=0`) - *experimental*; disables final-pass corner darkening (re-translates only the ~13 composite shaders on next launch).
- **Aim & Speed Vignette** (`aim_vignette` / `LARP_AIM_VIGNETTE=0`) - *experimental*; disables the extra dark vignette and exposure shift while aiming or driving fast.
- **Dark Screen Edges** (`dark_edges` / `LARP_DARK_EDGES=0`) - *experimental, partial*; disables the dark top/bottom/side screen gradients in both the composite and local-exposure grid.
- **Heat Haze** (`heat_haze` / `LARP_HEAT_HAZE=0`) - *experimental*; takes the built-in zero-heat-haze skip path in `PS_EarlyComposite_HeatHaze_*` and `CS_*ApplyDiffusionInScattering_HeatHaze`, removing heat shimmer distortion while keeping sky and atmospheric scattering intact.

The five shader/hook toggles (Depth of Field, Vignette, Aim & Speed Vignette, Dark Screen Edges and Heat Haze) default to **On** (leaving the title's look and full shader cache untouched until toggled off).

## Shader preparation

Choose **Settings → Advanced → Shader preparation**, or prepare shaders before launching from the command line (also integrated into the GUI launcher):

```powershell
.\koelsch.exe prepare-shaders 'F:\Games\Xbox Series Title' --pipelines
```

**Full** is the launcher default. **Balanced** prepares compute shaders and graphics shaders used in previous draws. **Fast** translates shaders without preparing pipelines. On the command line, use `--prepare-mode full`, `--prepare-mode balanced` or `--prepare-mode fast`. The CLI defaults to Fast. The existing `--pipelines` flag selects Full and cannot be combined with `--prepare-mode`.

### Prewarm

The **Prewarm** card on the Play page prepares shaders, pipelines and optional detailed textures for every copy in the library before play. Choose **Essential** (compute, cull and previously used graphics shaders and pipelines), **Complete** (all shaders and all 100,000+ dynamic PSOs from the recorded pipeline manifest) or **Complete + Core Textures** (Zero Pop-In: Complete plus the two-tier detailed texture pipeline for NPCs and characters, building interiors, water normals/caustics/foam/reflections, fine building and prop details, roads, vehicles and foliage). Choose **Gentle**, **Quiet** or **Fast** to set the worker limit for prewarm runs. The card shows three phases with exact counters, rate, ETA and a green **Ready** badge on completion: `Stage 1/3: Shaders`, `Stage 2/3: Pipelines (100k+)` and `Stage 3/3: Detailed Textures`. Stage 3 sets out live category rows for **Roads & World**, **Vehicles**, **NPCs & Characters**, **Interiors & Buildings** and **Water & FX**, each with its processed count, disk cache size and a green `● Ready` badge when that category is complete. Auxiliary containers are skipped cleanly and are not reported as failures. Finished shaders, pipelines and manifests stay in the cache, so a later run resumes where it stopped.

On the command line use `koelsch warm --level essential`, `--level complete` or `--level complete-core` (`complete+core` and `zero-pop-in` are aliases); `--known` remains an alias for Essential. Complete and Complete + Core Textures need a pipeline manifest recorded by one Play session and fall back to Essential in the launcher when no manifest exists yet.

Stage 3 is a two-tier detailed texture pipeline. The **offline SSD pass** scans archive texture blocks listed in the DirectStorage request catalog (`cache/dstorage/requests-v1.tsv`, written while the game runs) and optional descriptors in `cache/textures/detailed-textures-source-v1.json`. It pre-decodes console BCPack and Zlib blocks into GPU-ready BC7 or native block cache entries in `cache/textures/detailed-textures-cache.bin` and records every block offset, checksum, codec, category and residency priority in the binary index `cache/textures/detailed-textures-manifest.bin`. Existing GDeflate and NTC payloads declared in the source descriptors are passed through unchanged; KOELSCH does not contain a GDeflate or NTC encoder. The offline pass has no VRAM limit, so all found detailed texture blocks are processed on disk; corrupt or unsupported blocks are counted as failures.

The **startup residency pass** queries the live DXGI local budget before loading textures, then selects a tier from the budget: the 8 GB tier (up to 9 GB budget) uses 64 KiB tile-rounded mip-tail cost estimates, prioritizes Mip 0/1 for NPCs, vehicles, roads and signs, and caps distant props at Mip 1; the 12 GB tier (above 9 GB through 13 GB) uses standard placement; the 12 GB+ tier (above 13 GB) locks Mip 0 for selected city, interior, water and NPC textures and pauses LRU eviction until VRAM use passes 90%. All detailed texture rows (NPCs, water, interiors, buildings, roads, vehicles) are VRAM candidates and are selected up to the available VRAM without a percentage cap; per-category shares divide that available VRAM. Highest-priority detailed textures (NPCs, water, shared interior materials and building detail maps) are selected first; legacy entries from `cache/textures/core-textures-v1.json` count against the same category shares, and entries from the detailed manifest are counted once rather than twice. No System RAM staging buffer is used. Startup selection does not read every cached block: it checks cache-file offset and length bounds, skips missing, truncated or oversized blocks, and registers the selected names in the mip store so the game's normal mip upload path keeps them resident when requested.

**System → Cache → Clear / Rebuild Texture & Shader Cache** clears the generated `shaders`, `pipelines`, `textures`, `dstorage` and `images` cache folders and recreates them, clears local prewarm results for every library copy and starts a fresh prewarm of those copies. Rebuild inputs are kept: `created-pipelines.bin`, `warm-manifest-v2-*.bin`, `core-textures-source-v1.json`, `detailed-textures-source-v1.json` and `requests-v1.tsv`, so the next Complete or Complete + Core prewarm can replay saved pipelines and detailed texture inputs without a new Play session. Other files at the cache root are kept.

Turn on **Prewarm automatically** to queue copies that need work when the launcher starts. Prewarm results are saved per copy in `launcher-config.json` with the preparation mode and core-texture flag, so changing levels marks incomplete copies as needing the remaining work. Prewarm uses the unified warm pipeline and does not change the active copy.

## Diagnosing long frames

For a repeatable GPU crash, enable **Settings → Advanced → GPU crash details** before launching again. This adds diagnostic overhead. Turn it off after collecting the log. Command-line users can set `LARP_D3D12_DRED=hw` for hardware breadcrumbs on supported devices.

Keep the shader cache when updating. Upgrading from v0.7.6 to v0.0.1 requires one shader rebuild. Future updates can reuse unchanged translations when your GPU profile and settings match the verified shader table. The first launch can take longer while KOELSCH refreshes the pipeline manifest. It loads previously used pipelines and shadow casters while there is enough free RAM and Windows commit space.

The log reports frame intervals of 65 ms or more after startup. Search for `hitch: frame interval` and `DLSS frame generation: paused`. Times are in milliseconds. The preparation, wait and presentation counters can overlap, so adding them can overstate the delay.

Each hitch report shows the time and volume of data copied from the game's memory during preparation (`copies_ms`, `copies_mb`). `copyback_ms` measures time spent comparing and copying results back, and `copyback_mb` counts the data that changed. Both pairs measure activity between consecutive presents. Worker activity can cross frame boundaries, so compare several reports from the same view before attributing a slowdown to copying or streaming.

Optional environment variables for troubleshooting are listed below. Restart the game after changing one.

| Variable | Effect |
| --- | --- |
| `LARP_HITCH_MS=100` | Log frames of 100 ms or longer. Set to `0` to disable these reports. |
| `LARP_HOST_RAM_FLOOR_MB=768` | Skip new optional GPU copies when free system memory drops below 768 MiB. Off by default. Host copies may take more memory and run slower. |
| `LARP_THIN_PRIORITY=normal` | Restore the previous translator thread priority and Windows power policy. |
| `LARP_THIN_PRIORITY=normal-unthrottled` | Keep translator threads at normal priority while requesting the same Windows power policy as the default demand mode. Use this to test priority inheritance separately from power throttling. |
| `LARP_BG_ECORES=0` | Disable background efficiency-core placement on hybrid CPUs. |
| `LARP_ADAPTIVE_MIP_LIMITS=1` | Experimental. Allow up to four times as many texture requests per frame after two slow frames. Keeps the game's page budget and returns to normal under RAM or VRAM pressure. Off by default. |
| `LARP_IN_WORLD_PIPELINE_WORKERS=2` | Limit pipeline workers after startup to two, capped by the startup worker count. |
| `LARP_LAZY_PIPELINES=1` | Skip replay of the full pipeline list. Compute, bake, cull and previously used graphics pipelines still load at startup. Leave Lazy Pipeline Compilation off for the smoothest first visit to a scene. |
| `LARP_PIPELINE_BANNER=startup` | Show compilation progress only during startup. The launcher's hide option still takes precedence. |
| `LARP_KEEP_GRAPHICS_PIPELINES=base` | Keep extra base pipelines in RAM. `all` adds quad variants. Both can increase startup time and memory use. Extra retention stops below 4 GiB of physical or commit headroom. Leave unset for selective preloading. |
| `LARP_RR_PREWARM_SR=0` | Skip early creation of the fallback upscaler on high-memory GPUs. |
| `LARP_DLSS_KEEP_SR=1` | Keep Super Resolution resident alongside Ray Reconstruction on all GPUs. By default, GPUs under 10 GiB DXGI budget (or with under 1 GiB headroom) release idle Super Resolution after 3 s of clean Ray Reconstruction to avoid duplicate VRAM use, with a 15 s backoff if the game alternates rapidly. Set `=0` to always release on any GPU. |

Scheduling, pipeline retention and long-frame diagnostics incorporate work from [recompdev/Tequila v0.1.0](https://github.com/recompdev/tequila/tree/b1bafc74a939a183e36f98b175cb277c15a50b1f) under the GNU GPL.

## Build from source

Install Rust via rustup, Visual Studio Build Tools with the C++ x64 workload and Windows SDK, and an x64 DirectX Shader Compiler. This checkout specifies its Rust toolchain in `rust-toolchain.toml`. Set `DXC` to select a specific compiler. The launcher also needs Node.js 24, pnpm 11 and WebView2. The NSIS installer needs no extra tool: the Tauri CLI downloads NSIS on Windows when needed.

Run checks from the repository root in PowerShell. The launcher check installs the locked dependencies and builds the web UI before compiling the Tauri tests. These checks do not require game files.

```powershell
.\scripts\check.ps1                   # Runtime and launcher
.\scripts\check.ps1 -Scope Runtime    # Runtime only
.\scripts\check.ps1 -Scope Launcher   # Launcher only
.\scripts\tests\build-release.ps1     # Temporary packaging fixtures
```

Keep `shader-replace` beside `koelsch.exe` when moving a build. If you use a custom Cargo target directory, build with that directory selected to stage the matching shaders. You can also point `LARP_SHADER_REPLACE` to an existing compiled shader folder.

Keep Cargo build outputs separate for each checkout. Sharing a target directory between checkouts can reuse stale binaries. Cargo's registry cache can still be shared. Replacement shaders compile with up to four DXC workers. Use `cargo build -j 1` to compile them serially.

To package a clean checkout, run the release script. For a local test build with uncommitted changes, pass `-AllowDirty`.

```powershell
.\scripts\build-release.ps1
```

The script builds `koelsch.exe` with opt-level 3, fat LTO, one codegen unit and `-C target-cpu=x86-64-v3`, uses the mimalloc global allocator and writes external `.pdb` symbols to `dist\symbols`. It bundles `koelsch.exe` with `koelsch-launcher.exe` and the replacement shaders, builds `KOELSCH-Setup.exe` with the Tauri NSIS bundler through pnpm, and writes the portable folder, ZIP, setup and checksums under `dist\`. Use `-SkipInstaller` for a portable build. This also removes any previous installer from `dist\`. Use `-TargetDir` for a dedicated Cargo output directory or `-SkipBuild` to repackage an existing compatible release build. Extract the resulting ZIP outside the checkout and follow the quick start.

## License and credits

KOELSCH is licensed under the **GNU General Public License v3.0 (GPL-3.0)**, matching **VODKA**, **Kelvaroq** and **LarpCity**. Third-party source retains its upstream notices. Publish each binary release alongside equivalent access to the complete corresponding source for that exact build at no additional charge, including its build scripts, shader sources, and launcher sources when applicable. See LICENSE and [GPLv3 section 6](https://www.gnu.org/licenses/gpl-3.0.html#section6).

- **VODKA**, by **skuza** and contributors (GPL-3.0-or-later), is the upstream project KOELSCH is forked from. Its runtime, launcher design and documentation were the base for this build. [VODKA](https://github.com/skuza-oss/vodka).
- **NVIDIA RTXNTC SDK**, **NVIDIA Nsight Aftermath SDK**, **NVIDIA NVAPI** and **Microsoft DirectStorage / Direct3D 12 Agility SDK** provide the optional runtime files. KOELSCH downloads them on demand with pinned SHA-256 checks and ships no NVIDIA binaries. Their upstream licenses are saved beside the installed files.
- **UnifrakturCook**, by j. 'mach' wust and Peter Wiegel, provides the gothic wordmark font under the SIL Open Font License 1.1; the license ships as `licenses/unifrakturcook-OFL.txt` in release packages.
- **Archivo**, by the Archivo Project Authors (Omnibus-Type), provides the launcher and overlay typeface under the SIL Open Font License 1.1; the license ships as `licenses/Archivo-OFL.txt` in release packages.
- **VIctory**, by Marvisak and contributors, provides the original Xbox Series compatibility layer. [VIctory](https://github.com/Marvisak/VIctory).
- **XCL**, by ivall and contributors, served as a reference for title behavior. The resulting fixes were written in VIctory's code. [XCL](https://github.com/ivall/xcl).
- **[@frizzynero](https://github.com/nerofrizzy)** (GitHub nerofrizzy) contributed the ideas and implementation behind the shader cache write fallback and opt-in sun-shadow tile packing adapted from [Whiskey v0.1.1](https://github.com/nerofrizzy/Whiskey/releases/tag/v0.1.1).
- **[oVolkra](https://github.com/skuza-oss/vodka/pull/991)** corrected the layout of 3D texture mip levels across depth blocks in VODKA and [LarpCity](https://github.com/larpcity/larp/pull/4123).
- **[wh0am-i](https://github.com/skuza-oss/vodka/pull/1314)** contributed the design for retaining warm pipeline lists across configurations.
- **[borxR](https://github.com/skuza-oss/vodka/pull/1324)** contributed save read size checks.
- **[YCX81](https://github.com/skuza-oss/vodka/pull/1327)** contributed launcher diagnostics for fatal missing imports.
- **[CreativeNa](https://github.com/skuza-oss/vodka/issues/1323)** reported a compiler compatibility problem in two replacement shaders.
- **[VGLALALA](https://github.com/VGLALALA/vodka-rdna/pull/63)** identified five pixel shaders for the optional Radeon discard workaround.
- **[geektechniquestudios](https://github.com/larpcity/larp/pull/2998)** developed the fog tile bounds fix, ported to VODKA by **[rinsrevenge](https://github.com/skuza-oss/vodka/pull/404)**.
- **Darner**, by TrustNo1 and contributors, provided mouse and keyboard bindings, 1:1 mouse look, map and menu hooks, and post-processing shader/hook strips (`depth_of_field`, `vignette`, `aim_vignette`, `dark_edges`, originally by way of VIda and ZiZc3's patch) ported from `v2026.12.04.01`.
- **larp (CNF build)** and its contributors provided the direct source base for this fork.
- **Community Enhanced larp** (`gamingwithhomie/larp`) and its contributors provided several ported correctness, stability, performance, and screen-effect toggles (save recovery, indirect-record validation, BC7 dictionary decoding, GPU buffer sync/readback, `Wait32BitValueX` mask, Chapter 1 hang fix, upload deduplication, VRAM/RT/query optimizations, and PR #591 screen-effect wiring). [gamingwithhomie/larp](https://github.com/gamingwithhomie/larp).
- **VI-Ultrawide**, by outcome, provides ultrawide and any-resolution support with a scaled HUD (v0.1.9, built in as `crates/larp-ultrawide`). [outcome/VI-Ultrawide](https://github.com/outcome/VI-Ultrawide).
- **Universal MFG-Unlocker** (`dashdogy/MFG-Unlocker`), downloaded on demand with pinned SHA-256 verification by the launcher and `scripts/get-runtimes.ps1`, unlocks native Streamline DLSS Frame Generation on RTX 20/30/40 GPUs. [dashdogy/MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker).
- **OceanDrive**, by SpaYco and contributors (GPL-3.0), provided async depth-tested geometry / depth-only / shadow / quad-mask PSO compilation, slow PSO stall diagnostics, Series S native TAAU upscaler fallback, and automatic NVIDIA shader-heap profile setup. [OceanDrive](https://oceanport.site/SpaYco/OceanDrive).
- **Upstream `larpcity/larp`** contributors (GPL-3.0-or-later) provided dozens of ported CPU/GPU/DXR/shader/correctness improvements integrated across `v0.3.0`–`v0.4.0` (including `#930`, `#1017`, `#1092`, `#1127`, `#1140`, `#1400`, `#1403`, `#1418`, `#1432`, `#1436`, `#1437`, `#1444`, `#1447`, `#1459`, `#1465`, `#1477`, `#1526`, `#1549`, `#1585`, `#1640`, `#1679`, `#1684`, `#1700`, `#1712`, `#1713`, `#1716`, `#1717`, `#1719`, `#1735`, `#1755`, `#1769`, `#1774`, `#1818`, `#1820`, `#1837`, `#1860`, `#1864`, `#1874`, `#1965`, `#2458`, `#3096`, `#3121`, `#3145`, `#3251`, `#3531`). [larpcity/larp](https://github.com/larpcity/larp).
- **GIMZZY** (`GimzzyLarpSrcV3.0.0`, GPL-3.0-or-later) provided the audio crackling fix suite (MMCSS `"Pro Audio"` + `THREAD_PRIORITY_TIME_CRITICAL`, x86_64 MXCSR FTZ+DAZ denormal flushing, 60 ms XMA decoded-ahead lead buffer, pooled XMA/Opus buffers, non-blocking refill, 50 ms dry-hold), RAM/VRAM leak & settle-hitch cures (`drivercache` NVIDIA DXCache working-set trimmer, `sweepfree`, `cardwait`, placed-view shape ring & descriptor normalization), GPU overlap/RT improvements (`sendprep`, `placeline`, `cullfirst`, `LARP_RT_FAST_TRACE`), and `larp-shader` passes (`meshexact`, `interphigh`, `f16native`).
- **DropItLikeItsHot** (`RicerBoy/DropItLikeItsHot`, GPL-3.0-or-later), **MiniXS** (`Androtim/MiniXS`, GPL-3.0-or-later), and **Boxon** (`CaullenOmdahl/Boxon`, GPL-3.0-or-later) provided `LARP_FILLED_LEVELS` (`#764`), the `descriptor::remake` / `with_host_or_pending` fixes (`#469`/`#471`), 64-way address-striped `watch.rs` + 4 KiB dirty tracking + 2 MiB `cold_skip` + hybrid `frame.rs` spin-sleep + dynamic MMCSS `"Games"` worker boost (`MiniXS #482`).
- **Kelvaroq** contributors (GPL-3.0-or-later) provided the overlay text-fitting approach: a span is cut to its column with an ellipsis instead of running into the column to its right (`fitting` in Kelvaroq's `overlay/panel/ui.rs`), used by the F10 menu's column fitting and the overlay renderer's span clipping. Its launcher also inspired KOELSCH's game-copy library: multiple installed copies, active-copy selection, per-copy console profile, recent-copy fallback, single-folder migration, title from the game manifest, and library sorting. The manifest artwork lookup (`SplashScreenImage`, square and store logos, background colour and scale/targetsize variants) and the prewarm feature (Essential, Complete and Complete + Core Textures levels, Gentle/Quiet/Fast modes, per-copy state, queue, automatic preparation and resume) follow Kelvaroq's launcher design.
