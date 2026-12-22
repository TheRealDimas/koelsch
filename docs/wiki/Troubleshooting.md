# Troubleshooting

Start with the launcher's own checks, then look at the logs. This page lists common problems and the fixes documented in the repository.

## First checks

1. **Update to the latest release.** Check the bottom of the launcher sidebar for the version or build ID. The sidebar update menu has **Check for updates** and **Other versions**; the same previous-versions dialog opens from the version row in **Settings -> Game & Launcher**.
2. **Open System -> PC recommendations** (PC Setup). It checks pagefile, NVIDIA shader cache profile, GPU selection on dual-GPU systems, hardware-accelerated GPU scheduling, driver version, game files, controller remappers, overlays, RAM, disk space and VRAM-based settings. **Apply all recommended** fixes them together where possible. Some fixes need administrator approval and a restart.
3. **Open System -> Runtimes.** Entries show **Verified**, **Not installed** or **Needs repair** with a missing-DLL note. Use **Install** or **Repair**, or **Import file…** for offline files.
4. **Open Logs.** The Logs page diagnoses common failures (out of VRAM, pagefile exhaustion, GPU crashes or resets, missing runtime files) and offers targeted fixes.

## Common problems

### The launcher does not open

The launcher needs Microsoft Edge WebView2. If it reports a missing WebView2 Runtime, install or repair the Evergreen Runtime and reopen the launcher. The `koelsch.exe` command line works without WebView2.

### The game does not start

- Confirm the game folder is correct and contains the title copy. The launcher can auto-detect the folder.
- Check that the required runtimes are installed under **System -> Runtimes**.
- Check the **Logs** page or the runtime log for the first error.
- On dual-GPU PCs, check which GPU runs `koelsch.exe` under **System -> PC recommendations**.
- If the launcher reports a missing DLL, install or repair the matching runtime. Optional NVIDIA RTX runtimes (NTC, RTX IO, Nsight Aftermath, NVAPI, D3D12 Ultimate extensions) and optional upscaling or frame generation runtimes are loaded dynamically and are only required for their features.

### Black screen, crash or GPU reset

- Use **System -> PC recommendations** (PC Setup) to check pagefile size, RAM, disk space and VRAM settings.
- Enable **Settings -> Advanced -> GPU crash details** before the next launch to collect GPU crash details (hardware DRED where supported). Turn it off afterwards; it adds diagnostic overhead. Command-line users can set `LARP_D3D12_DRED=hw`.
- For NVIDIA, install Nsight Aftermath from **System -> Runtimes** and turn on **Aftermath Diagnostics** in the F10 NVIDIA RTX tab (or set `LARP_AFTERMATH` to a dump folder before launch) to save `.nv-gpudmp` dumps. AMD Radeon can use Radeon GPU Detective (RGD) markers from the AMD runtime package.
- The Auto-Optimizer chooses a lower tier for 8 GB cards without applying a VRAM cap. Texture prewarm uses the available VRAM with no percentage cap or System RAM staging. Lower texture detail, draw distance or crowd/traffic density if VRAM is full.
- Lower the selected profile or preset, or choose **Undo** to return to the previous settings.

### The picture starts dim with HDR

Change an HDR picture value in F10 and change it back. The game gets a one-frame black level adjustment shortly after the world appears. Set `LARP_HDR_REFRESH=0` to disable this startup workaround for troubleshooting. See [HDR](Graphics-and-Performance#hdr) for the HDR controls.

### PlayStation controller does not respond or responds slowly

- With multiple controllers connected, Auto checks for duplicate input from remapping software, which can delay PlayStation buttons and triggers by about 16 ms.
- If a PlayStation controller does not respond, install **SDL3** under **Runtimes**, choose **SDL** under **Settings -> Controller -> PlayStation input**, and restart the game.
- Switching input modes keeps your saved trigger and vibration preferences.

### The mouse pointer stays visible while using a controller

Set `LARP_HIDE_PAD_CURSOR=1`.

### AMD Radeon problems

AMD Radeon support is experimental. Even high-end cards may crash, show missing textures or fail to start. Start with FSR and frame generation off.

Selected Radeon RX 7000 cards enable the car glass shader by default. RX 6000, RX 9000 and unrecognized Radeon devices skip it because some drivers hang or crash during compilation. Car windows may appear dark or flicker when it is skipped. Set `LARP_AMD_GLASS_PREPASS=0` before starting the launcher to disable the shader on other Radeon cards.

### Slow startup or stutter on the first visit to a scene

- Run shader preparation or prewarm before play: **Play -> Prewarm** (Essential, Complete or Complete + Core Textures).
- Leave **Lazy Pipeline Compilation** off for the smoothest first visits. It loads faster but compiles more on first use.
- Keep the shader and pipeline cache when updating. **System -> Cache -> Clear / Rebuild Texture & Shader Cache** keeps rebuild inputs so the next prewarm can reuse saved pipelines and texture inputs.
- Check the F9 overlay `Limiter:` line and Perf Alerts (full video memory, low RAM/pagefile, shared GPU memory, large pipeline backlog).

### Long frames and hitches

- Set `LARP_HITCH_MS=100` to log frames of 100 ms or longer, or `0` to disable these reports.
- Search the log for `hitch: frame interval` and `DLSS frame generation: paused`. See the hitch counters (`copies_ms`, `copies_mb`, `copyback_ms`, `copyback_mb`) and compare several reports from the same view before attributing a cause.
- See [Configuration and Environment](Configuration-and-Environment) for `LARP_HOST_RAM_FLOOR_MB`, `LARP_THIN_PRIORITY`, `LARP_BG_ECORES`, `LARP_IN_WORLD_PIPELINE_WORKERS`, `LARP_KEEP_GRAPHICS_PIPELINES`, `LARP_RR_PREWARM_SR` and `LARP_DLSS_KEEP_SR`.
- Use the built-in benchmark report for repeatable numbers. See [Graphics and Performance](Graphics-and-Performance#built-in-benchmark).

### Feature callouts and missing optional runtimes

When a selected feature needs a missing runtime (XeSS, Neural Rendering, Frame Warp, Ray Reconstruction, DLSS INT8), the launcher shows an **Install** button. The one-click vendor master switch also skips missing optional DLLs and links to **System -> Runtimes**. On the wrong GPU, the master switch stays disabled and shows a hint.

### Frame Warp status messages

F10 and the expanded F9 panel report why Frame Warp is or is not running:

| F9 status | Meaning |
| --- | --- |
| `Reflex 2` with input age and GPU time | Warping |
| `Reflex 2 ready` | Armed; the camera is still |
| `calibrating mouse` | Mouse input is in use and its scale is not yet known |
| `no latewarp DLL` | `nvngx_latewarp.dll` was not found |
| `NGX failed` | NGX or feature 15 failed; this stays for the session. See the log |
| `FG unsupported` | FSR or XeSS frame generation is running |
| `off with FG (env)` | DLSS-G is running and `LARP_FRAME_WARP_WITH_FG=0` |
| `field refused` | Streamline refused the distortion field; the warp pauses under DLSS-G until a resize |
| `off: stretched` | The picture is stretched to the window, which bypasses the warp |

### Linux problems

See the troubleshooting section in [Linux (Experimental)](Linux). Common causes are missing GTK 3 or WebKitGTK 4.1, a missing verified shader compiler, missing Wine GPU libraries (`d3d12.dll`, `d3d12core.dll`, `dxgi.dll`), or a runner that does not expose Shader Model 6.6 and enhanced barriers.

## Reporting a bug

Open an issue with the **Bug or crash** template. Include logs and specs from the same run, and check for updates before reporting.

The template asks for:

- KOELSCH version or build ID (bottom of the launcher sidebar).
- Graphics card and VRAM, GPU driver version, CPU and RAM, operating system and version.
- Console profile, resolution, upscaler and frame generation settings.
- What happened, what you expected, the exact error message, and steps to reproduce.
- Logs: `launcher.log` from **Logs -> Open Logs Folder**; for crashes, attach `7952987A/crashes.log` from your data folder. On Linux, use **Log -> Save log** or append `> koelsch.log 2>&1` to `linux/run.sh`. Include your distribution, Wine or Proton version and vkd3d-proton version.
- Whether you are on the latest version and, on Windows, whether you reviewed **System -> PC recommendations** (PC Setup).

Before posting:

- Remove personal paths and identifying data from logs and screenshots.
- Never upload saves, proprietary game content, caches or unredacted dumps.

Feature requests use the **Feature request** template and can link an existing build, mod or related pull request.

## Known limitations

- **AMD Radeon:** experimental. Tested coverage is NVIDIA RTX and AMD RX 6000+ with 8 GB or more VRAM.
- **Linux:** experimental. Compatibility depends on GPU, driver, Proton or Wine and vkd3d-proton.
- **8 GB cards:** extra pipelines and large prewarm pools can exhaust VRAM. The runtime uses VRAM tiers and pressure limits, but lower settings may still be needed.
- **Hardware ray tracing:** needs a DXR-capable GPU and driver.
- **DLSS 5 Neural Rendering:** experimental, needs native Windows, an active upscaler and a current NVIDIA driver; RTX 50 requires a signed model, and the openNR fallback on RTX 20/30/40 needs driver 610.88 or newer.
- **Reflex 2 Frame Warp with DLSS Frame Generation:** experimental.
- **GPUs without mesh shaders:** may show missing objects.

## Next steps

- [Configuration and Environment](Configuration-and-Environment)
- [Graphics and Performance](Graphics-and-Performance)
- [Linux (Experimental)](Linux)
