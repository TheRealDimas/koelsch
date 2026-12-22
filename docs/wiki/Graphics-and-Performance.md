# Graphics and Performance

This page covers console profiles, presets, upscaling, frame generation, vendor features, the Auto-Optimizer, CPU tuning, display and HDR options, shader preparation, prewarm, benchmarking and long-frame diagnostics.

## Console profiles and graphics presets

- **Series S** saves VRAM. **Series X** adds detail. **PS5 Pro** maxes visuals with curated high and ultra world, lighting, ray-tracing and texture overrides; it needs 12 GB or more VRAM and adds about 1 GB of VRAM use. **Handheld** uses tight shared-memory budgets.
- Changing a profile applies its full settings set. **Undo** restores the previous values.
- **Graphics presets** set upscaler mode, upscaling and 2× frame generation (DLSS with the MFG unlocker preloaded on RTX, FSR otherwise), texture detail, draw distance and crowd/traffic density in one click: **Max FPS**, **Performance**, **Balanced** and **Quality**. A custom mix shows as your own preset. Every preset supports **Undo**.
- **Upscaling quick setup:** **Apply RTX preset** or **Apply FSR 2× Setup** in **Settings -> Upscaling & Frame Gen**. Launch overrides are skipped when your configuration pins those values.

### Handheld Optimization Mode

Handheld Optimization Mode scales the launcher for 7–8 inch high-DPI screens, enables controller navigation and applies a low-power game preset. It detects handheld hardware automatically and shows a live pill with battery %, charging state, APU watts, temperature and unified VRAM use.

| Profile | Resolution | Card budget | FPS cap |
| --- | --- | --- | --- |
| Balanced | 1280×800 | 5 GiB | 45 |
| Battery Saver | 1280×720 | 4 GiB | 40 |
| Plugged-In Performance | 1664×936 | 6 GiB | 60 |

Each profile selects the matching vendor upscaler, VRS and latency features, plus a draw distance and crowd/traffic density suited to its power profile. Turning the mode off restores the desktop-safe baseline.

## Upscaling, frame generation and latency

### Upscalers

- NVIDIA **DLSS** (Streamline 2.14.16), AMD **FSR** (FidelityFX 2.4.0 and the FidelityFX SDK runtime with FSR 3.1/4), Intel **XeSS 3.0.2**, and the game's own **TAAU**.
- Modes: Native/DLAA, Ultra Quality, Quality, Balanced, Performance and Ultra Performance.
- Auto picks Quality on Series S and Performance on Series X.
- DLAA on Series S is experimental up to 2560×1440. Native mode falls back to Quality if the memory checks fail.
- Scaled render sizes round to 16-pixel tiles to keep reflection buffers aligned. At 1920×1080, Quality renders at 1280×720 and Performance at 960×544 on either profile (1920×1088 for Series X Performance at 3840×2160). DLAA uses the exact output resolution. The launcher shows the expected input size beside each mode. Press F9 to see the actual render and output sizes.

### Sharpening

- Adjustable strength from Off to 1.0.
- AMD RCAS (anti-ringing, denoise) or CAS (contrast-adaptive) under DLSS; FSR's own RCAS under FSR.
- The separate DLSS model preset changes how DLSS processes the image.

### DLSS extras

- **Ray Reconstruction:** denoises ray-traced reflections and shadows (optional runtime).
- **DLSS model presets:** Default (K), M, L, K, J, E, D, C, B and A.
- **DLSS INT8 Acceleration:** speeds up DLSS on RTX 20/30 (optional runtime).
- **DLSS 5 Neural Rendering:** experimental, off by default. It runs at internal resolution before upscaling with 100%, 75%, 50% or 25% model resolution. It needs native Windows, an active upscaler and a current NVIDIA driver. RTX 50 and recognized RTX PRO Blackwell workstation and laptop GPUs require a signed NVIDIA model and NGX confirmation. RTX 20/30/40 and recognized RTX A-series and RTX Ada workstation and laptop GPUs prefer the signed model and can use the SHA-256-verified openNR fallback with driver 610.88 or newer.

### Frame generation

- **DLSS Frame Generation** at 2×, 3× or 4× works natively on RTX 40/50 and on RTX 20/30/40 through the built-in **Universal MFG-Unlocker 1.7.3** (a custom DLL can be selected under Advanced).
- **FSR frame generation** runs at 2× on any supported card.
- **XeSS frame generation** runs at 2× on NVIDIA/AMD and up to 4× on Intel Arc with the XeSS frame-generation libraries.
- Upscaler and frame generator can be mixed, such as DLSS upscaling with XeSS frame generation.

Example `settings.ini` values for DLSS upscaling and frame generation:

```ini
upscaler = dlss
upscaler_mode = quality
frame_generator = dlss
frame_generation = 2x
reflex = on
```

`upscaler_mode` takes `native` (DLAA with DLSS), `ultra quality`, `quality`, `balanced`, `performance` or `ultra performance`. Existing `upscaler = off` settings keep the game's own TAAU behavior.

### Latency reduction

- **NVIDIA Reflex** (Off, On, Boost).
- **AMD Anti-Lag 2** on Radeon.
- **Reflex 2 Frame Warp** (experimental) with optional runtime `nvngx_latewarp.dll` and a 1.0°–4.0° reach control (`frame_warp_reach`, default 1.9; values above 1.9 can smear screen edges). Frame Warp needs an NVIDIA RTX card and an active upscaler. It works alone and, experimentally, with DLSS Frame Generation. FSR and XeSS frame generation take no distortion field, so the warp pauses while either runs. See the [Frame Warp experiments](https://github.com/TheRealDimas/koelsch/blob/main/docs/frame-warp.md) document for tuning variables, prediction behavior and verification.

### Runtime callouts

When a selected feature needs a missing runtime (XeSS, Neural Rendering, Frame Warp, Ray Reconstruction, DLSS INT8), the launcher shows an **Install** button for it.

## Vendor tabs

Each vendor tab has a **One-Click Master Optimization Switch**. It enables every supported feature with a verified runtime, skips missing optional DLLs with a link to **System -> Runtimes**, and supports atomic **Undo**. On the wrong GPU it shows a hint and stays disabled.

### NVIDIA RTX

The **NVIDIA RTX** tab exposes independent switches for supported RTX cards. The same switches are in the in-game **F10** menu under **NVIDIA RTX** and save to `settings.ini`. An explicit F10 choice overrides the launcher's switch on later starts; leave a switch at default to follow the launcher again.

- **RTX Neural Texture Compression (NTC):** AI texture compression to cut VRAM use and reduce pop-in (optional runtime).
- **NVIDIA RTX IO:** GPU asset decompression through DirectStorage/GDeflate to reduce traversal stutters (optional runtime).
- **ReBAR Heap Tuning:** maps unified memory directly into dedicated VRAM through Resizable BAR.
- **GPU Work Graphs and NVAPI Multi-Draw Indirect:** lets the GPU schedule draw calls itself instead of using software indirect guards (requires NVAPI and D3D12 Ultimate extensions).
- **RTX Mega Geometry:** updates complex ray-tracing meshes incrementally instead of rebuilding them every frame.
- **Opacity Micromaps (OMM) and Displaced Micro-Meshes (DMM):** speeds up ray-traced foliage, fences and fine geometry.
- **Shader Execution Reordering (SER):** groups divergent ray-tracing and shader threads for steadier frame times.
- **NVAPI Direct Queue and PSO Cache Overrides:** padded copy/direct transfers and driver shader-cache overrides to reduce stutters.
- **NVAPI Driver Settings (DRS) Auto-Tuning:** sets shader cache and low-latency driver profiles on launch.
- **NVAPI Fast-Clear and Depth Bounds Extensions:** skips shading outside light volumes for faster night and neon scenes.
- **NVAPI Async Compute and Copy Queue Priority:** keeps background compute from stalling presentation or causing cloth flicker.
- **NVAPI Virtual Memory and Tiled Resource Aliasing:** shares VRAM pages across textures and buffers to reduce crashes on 8 GB cards.
- **NVAPI Variable Rate Shading (VRS) Tier 2:** lowers shading detail in motion blur and at screen edges to raise FPS.
- **Nsight Aftermath Crash Diagnostics:** saves lightweight `.nv-gpudmp` crash dumps on GPU hangs to locate faulty shaders (optional runtime; turn on **Aftermath Diagnostics** in F10 or set `LARP_AFTERMATH`).
- **DLSS 5 Neural Rendering** and its resolution control.
- **NVIDIA DeepDVC Clarity and Vibrance:** evaluates the final SDR back buffer through Streamline when the optional plugin is available; HDR10 output is left unchanged. Intensity ranges from 0 to 100% (default 50%).

### AMD Radeon

The **AMD Radeon** tab is for RDNA 2+ cards. AMD support is experimental; start with FSR and frame generation off.

- **AMD FSR Upscaling and Frame Generation:** FidelityFX temporal/ML upscaling and generated frames.
- **AMD Anti-Lag 2:** synchronizes CPU simulation with GPU frame pacing to reduce mouse and controller latency, especially with frame generation.
- **AMD FidelityFX VRS Tier 2:** Tier 2 variable-rate shading on supported Radeon cards.
- **AGS Native RDNA Wave64 Pass-Through:** verifies the AGS runtime and native 64-lane wave support.
- **AGS Depth Bounds and Smart Access Memory (SAM):** skips out-of-bounds light pixels and maps unified memory directly into Radeon VRAM.
- **Radeon GPU Detective (RGD) Crash Diagnostics:** captures RDNA execution markers and hardware DRED details on GPU hangs to locate faulty shaders.

### Intel Arc

The **Intel Arc** tab exposes XeSS, XeLL, IGCL and Xe-Core switches:

- **Intel XeSS AI Upscaling (XMX):** uses Arc XMX matrix cores to reconstruct sharp high-resolution frames from a lower internal resolution.
- **Intel XeSS Multi-Frame Generation (2×–4×):** generates up to three extra frames per rendered frame through `libxess_fg.dll`.
- **Intel Xe Low Latency (XeLL):** synchronizes CPU input polling with GPU rendering through `libxell.dll`.
- **IGCL Driver and ReBAR Heap Optimization:** maps unified console memory into Arc VRAM through Resizable BAR, checks `ControlLib.dll` through IGCL and warns when ReBAR is off.
- **Xe-Core Wave and SIMD Shader Scheduling:** tunes translated shaders for Intel Xe SIMD lanes to prevent register spills and stutters.
- **Arc Hardware VRS Tier 2 and ExecuteIndirect:** uses hardware variable-rate shading and GPU indirect draw dispatch to raise FPS in dense scenes.
- **DirectStorage GPU Decompression (Xe Compute):** decompresses game assets on Arc compute units to reduce fast-driving texture pop-in.
- **Hardware DRED diagnostics:** captures hardware breadcrumbs on supported Arc devices alongside the shared Direct3D 12 DRED path.

## Auto-Optimizer

The Auto-Optimizer on the Play page scores the detected hardware and offers **Low-End**, **Mid-End**, **High-End**, **Custom** and automatic plans.

- **Hardware scoring** reads DXGI VRAM budget, exact DedicatedVideoMemory, physical CPU cores, system RAM, game-drive type, Resizable BAR or Smart Access Memory state, handheld detection, Intel Arc model class and the Arc ReBAR guard. It chooses a lower tier for 8 GB cards and entry-level Intel Arc cards, or when the CPU, RAM or storage cannot feed the GPU.
- **Each tier** sets vendor-matched upscaling and frame generation (DLSS on RTX, FSR on Radeon, XeSS on Arc, 2× frame generation), console look, world detail, streaming speed, latency features and vendor toggles. Low-End targets Series S detail with Balanced streaming, Mid-End targets Series X detail with stronger vendor features, and High-End targets PS5 Pro detail with Ultra streaming when an NVMe drive and ReBAR or SAM are present.
- **Texture prewarm** uses the available DXGI VRAM at startup with no percentage cap and no System RAM staging. The Auto-Optimizer does not apply a video memory limit.
- **Custom plans** keep all edits and never overwrite them on restart. A tier can be saved as a named profile. **Undo** restores the previous settings and vendor toggles in one step.

## CPU tuning (AMD Ryzen and Intel Core)

The **Advanced** tab exposes CPU topology and SIMD controls that the Auto-Optimizer also sets from CPUID:

| Control | Environment variable | Effect |
| --- | --- | --- |
| AMD Ryzen X3D / CCD Core Pinning | `LARP_AMD_X3D_PINNING` | Keeps render and game threads on the 3D V-Cache CCD (CCD0) and isolates background workers on Ryzen X3D processors |
| AMD Zen 4/5 AVX-512 Acceleration | `LARP_AMD_AVX512` | Enables 512-bit vector fast paths on Zen 4 and Zen 5 CPUs when the OS reports AVX-512 state support |
| Intel Hybrid P-Core / E-Core Isolation | `LARP_INTEL_HYBRID_ISOLATION` | Pins rendering and input to P-cores and moves shader compilation and streaming to E-cores, using Thread Director and Hardware Feedback Interface facts when present |
| CPU Boost and Low-Latency Timer Lock | `LARP_CPU_BOOST_TIMER_LOCK` | Prevents Windows core parking and enforces a 1 ms system timer while the game runs |

## Display, HDR, overlay and ultrawide

- **Display:** resolution presets (16:9, 16:10 and 3440×1440), Borderless or Windowed mode with `Alt+Enter` toggle, VSync, Allow Tearing, frame-rate cap (Auto, 20, 30, 40, 45, 60 or 120 FPS, or Unlimited), gamma, HDR10, performance overlay options and shader-progress visibility.
- **HDR10:** peak brightness, black level, overall brightness and HUD/menu/overlay brightness sliders, editable live in **F10 -> HDR & FX**. See the HDR section below.
- **Performance overlay, advisor and alerts:** `F9` shows FPS, frame time, video memory use, actual render and output sizes, and a live `Limiter:` readout (FPS cap, GPU, CPU, video/system/shared memory pressure or shader compilation wait). The panel scales from 75% to 200%. Perf Alerts can be Auto, Always or Off; alerts warn about full video memory, low RAM/pagefile or shared GPU memory, and a large pipeline backlog. `F11` dismisses alerts or hides the Always bar. Set the F9 panel position, F10 menu size (75% to 115%) and overlay opacity (40% to 100%) in **F10**, or with `LARP_PANEL_POSITION`, `LARP_MENU_SCALE` and `LARP_OVERLAY_OPACITY`. An explicit `LARP_PANEL_SCALE` value such as `125%` overrides the saved size.
- **Quality and World:** texture detail (Full, −1 Level or −2 Levels), mapped placement (on or off, applies at the next start), draw distance scale, and crowd and traffic density from 0% to 150%.
- **Ultrawide:** turn on **Ultrawide** in **Settings -> Display** (or set `LARP_ULTRAWIDE=1`) to play at your monitor's own resolution: 21:9, 32:9 or any other shape, with the HUD and menus laid out for it and the loading art fitted. This is built-in VI-Ultrawide by outcome (no `dxgi.dll` needed). Options are in `ultrawide\uw-options.ini` beside `koelsch.exe`, created on first start with it on. Off by default; 16:9 players need nothing.
- **Ultrawide and 16:10 monitors:** choose **3440×1440** or a 16:10 size under **Resolution**, or set `LARP_RESOLUTION` to a preset such as `3440x1440`. These presets use VI-Ultrawide's resolution, aspect ratio and UI fixes automatically, even with the Ultrawide toggle off. They ignore `uw-options.ini`. To return to a standard mode, turn off Ultrawide and choose Default or a 16:9 resolution.

### HDR

1. Turn on HDR in Windows.
2. Enable **HDR10** in **Settings -> Display**.
3. Restart the game.
4. Adjust the four sliders there, or use **F10 -> HDR & FX** for live changes. **Default** keeps the game's own picture settings.

- **HDR peak brightness** (`hdr_peak_brightness`): brightest highlights. Choose 400 to 2000 nits in steps of 100, or 2500, 3000 or 4000. The game defaults to 1000.
- **HDR black level** (`hdr_black_level`): shadow depth. Lower values give deeper blacks.
- **HDR brightness** (`hdr_brightness`): overall brightness within the peak limit. Both brightness and black level range from 0 to 100 in steps of 5 and default to 50.
- **HDR HUD brightness** (`hdr_paper_white`): brightness of the HUD, menus and overlays. Choose 80, 100, 120, 150 (default), 180, 203, 250, 300, 400 or 500 nits. Direct `koelsch.exe` launches also accept `LARP_HDR_PAPER_WHITE` from 80 to 500. The launcher clears this variable, so use the slider there.

If the picture starts dim, change an HDR picture value in F10 and change it back. The game gets a one-frame black level adjustment shortly after the world appears. Set `LARP_HDR_REFRESH=0` to disable this startup workaround for troubleshooting.

## Shader preparation

Choose **Settings -> Advanced -> Shader preparation**, or prepare shaders from the command line. Preparation runs through the same native RDNA2-to-DXIL path and shader cache key as Play.

```powershell
.\koelsch.exe prepare-shaders 'F:\Games\Xbox Series Title' --pipelines
```

| Mode | What it does | Command line |
| --- | --- | --- |
| **Full** | Prepares all shaders and host pipelines | `--pipelines` or `--prepare-mode full` |
| **Balanced** | Prepares compute shaders and graphics shaders used in previous draws | `--prepare-mode balanced` |
| **Fast** | Translates shaders without preparing pipelines | `--prepare-mode fast` (also the CLI default) |

The launcher default is **Full**. The `--pipelines` flag selects Full and cannot be combined with `--prepare-mode`.

### Prewarm

The **Prewarm** card on the Play page prepares shaders, pipelines and optional detailed textures for every copy in the library before play. On the command line use `koelsch warm`.

| Level | What it prepares | CLI |
| --- | --- | --- |
| **Essential** | Compute, cull and previously used graphics shaders and pipelines | `koelsch warm --level essential` (`--known` is an alias) |
| **Complete** | All shaders and all 100,000+ dynamic PSOs from the recorded pipeline manifest | `koelsch warm --level complete` |
| **Complete + Core Textures** | Complete plus the two-tier detailed texture pipeline for NPCs and characters, building interiors, water normals/caustics/foam/reflections, fine building and prop details, roads, vehicles and foliage | `koelsch warm --level complete-core` (`complete+core` and `zero-pop-in` are aliases) |

- Choose **Gentle**, **Quiet** or **Fast** to set the worker limit.
- Complete and Complete + Core Textures need a pipeline manifest recorded by one Play session. The launcher falls back to Essential when no manifest exists yet.
- The card shows three phases with counters, rate, ETA and a green **Ready** badge: `Stage 1/3: Shaders`, `Stage 2/3: Pipelines (100k+)` and `Stage 3/3: Detailed Textures`. Stage 3 lists live category rows for **Roads & World**, **Vehicles**, **NPCs & Characters**, **Interiors & Buildings** and **Water & FX**.
- Auxiliary containers are skipped cleanly and are not reported as failures. Unsupported translator refusals are skipped separately from failed shaders and reported in the summary and stage lines. Finished shaders, pipelines and manifests stay in the cache, so a later run resumes where it stopped.
- **Completion policy:** Item-level failures such as malformed shaders, failed pipeline checks and failed detailed texture blocks are warnings when usable cache output remains, and they show in the **Failed** counter. Essential-mode pipeline failures stay separate from shader failures. Preparation stays incomplete when most shaders failed, when no pipelines validate, when Complete + Core has no usable textures, when the summary is invalid or when the run is cancelled.
- **Missing final summary:** A finished prewarm run with no final summary line rebuilds its summary from completed stage lines. Complete modes take validated pipeline counts from the warm pipeline summary; Essential takes its validated Stage 2 count. Failed or skipped pipelines are never counted as validated.
- **Scan coverage:** Large container files are scanned in blocks without the 2 GiB per-file scan limit. One-shot tools that read a whole file keep their own size limit.

#### Stage 3 detailed textures

- **Offline SSD pass:** scans archive texture blocks listed in the DirectStorage request catalog (`cache/dstorage/requests-v1.tsv`, written while the game runs) and optional descriptors in `cache/textures/detailed-textures-source-v1.json`. It pre-decodes console BCPack and Zlib blocks into GPU-ready BC7 or native block cache entries in `cache/textures/detailed-textures-cache.bin` and records offsets, checksums, codecs, categories and residency priority in `cache/textures/detailed-textures-manifest.bin`. Existing GDeflate and NTC payloads declared in source descriptors pass through unchanged. Corrupt or unsupported blocks are counted as failed items and skipped when usable cached textures remain.
- **Startup residency pass:** reads the live DXGI local budget, then selects a VRAM tier:

| Tier | DXGI budget | Selection and placement |
| --- | --- | --- |
| 8 GB | up to 9 GB | Uses 64 KiB tile-rounded mip-tail estimates, gives Mip 0/1 priority to NPCs, vehicles, roads and signs, and caps distant props at Mip 1 |
| 12 GB | above 9 GB through 13 GB | Standard placement and selection |
| 12 GB+ | above 13 GB | Locks Mip 0 for selected city, interior, water and NPC textures and pauses LRU eviction until VRAM use passes 90% |

All detailed texture rows are VRAM candidates and are selected up to the available VRAM without a percentage cap. Highest-priority detailed textures are selected first within per-category shares of the available VRAM. Legacy entries from `cache/textures/core-textures-v1.json` count against the same shares, and entries from the detailed manifest are counted once rather than twice. No System RAM staging buffer is used.

**System -> Cache -> Clear / Rebuild Texture & Shader Cache** clears the generated `shaders`, `pipelines`, `textures`, `dstorage` and `images` cache folders and recreates them, clears local prewarm results for every library copy and starts a fresh prewarm. Rebuild inputs are kept: `created-pipelines.bin`, `warm-manifest-v2-*.bin`, `core-textures-source-v1.json`, `detailed-textures-source-v1.json` and `requests-v1.tsv`. Other files at the cache root are kept.

Prewarm results are saved per copy in `launcher-config.json` with the preparation mode and core-texture flag. Changing levels marks incomplete copies as needing the remaining work. Prewarm uses the unified warm pipeline and does not change the active copy.

## Built-in benchmark

The runtime writes repeatable frame-time logs for every run. Set `LARP_LOG_FILE` to an absolute path outside the repository to write the full log, including frame interval windows (`times between presents over ...`), periodic frame lines with CPU preparing, GPU, copy-back and draw counts, the card memory summary and world-entry capture lines.

`scripts/benchmark_report.py` turns one or more logs into a report:

```powershell
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log"
python -B scripts/benchmark_report.py "$env:USERPROFILE\Desktop\run.log" --json --output "$env:TEMP\report.json"
```

The report totals frame intervals and reports median, 95th and 99th percentile and longest intervals, CPU and GPU frame costs, draw counts, world-entry time (explicit capture or the 500-draw frame proxy) and VRAM peak, low, last, median, budget, headroom and pressure totals.

- Use capture off for scored runs.
- Follow the matched A/B method in [Measuring a performance change](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/performance.md).
- Pair performance runs with the separate [Visual regression checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/visual-regression.md).

## Diagnosing long frames

For a repeatable GPU crash, enable **Settings -> Advanced -> GPU crash details** before launching again. This adds diagnostic overhead; turn it off after collecting the log. Command-line users can set `LARP_D3D12_DRED=hw` for hardware breadcrumbs on supported devices.

- The log reports frame intervals of 65 ms or more after startup. Search for `hitch: frame interval` and `DLSS frame generation: paused`. Times are in milliseconds. Preparation, wait and presentation counters can overlap, so adding them can overstate the delay.
- Each hitch report shows the time and volume of data copied from the game's memory during preparation (`copies_ms`, `copies_mb`). `copyback_ms` measures time spent comparing and copying results back, and `copyback_mb` counts the data that changed.
- Lazy Pipeline Compilation (`LARP_LAZY_PIPELINES=1`) skips replay of the full pipeline list, so loading is faster but the first visit to a scene can stall more. Leave it off for the smoothest first visits.

Troubleshooting environment variables such as `LARP_HITCH_MS`, `LARP_HOST_RAM_FLOOR_MB`, `LARP_THIN_PRIORITY`, `LARP_KEEP_GRAPHICS_PIPELINES` and `LARP_DLSS_KEEP_SR` are listed in [Configuration and Environment](Configuration-and-Environment).

## Next steps

- [Controls and Camera](Controls-and-Camera)
- [Configuration and Environment](Configuration-and-Environment)
- [Troubleshooting](Troubleshooting)
