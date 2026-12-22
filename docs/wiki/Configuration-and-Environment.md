# Configuration and Environment

This page lists data and cache paths, portable mode, launcher settings and the documented environment variables.

## Data and cache paths

KOELSCH uses one unified data root, `KOELSCH_HOME`. The launcher passes its root to the runtime as `KOELSCH_HOME`, `KOELSCH_DATA_DIR` and `KOELSCH_CACHE_DIR`.

| Path | Windows default | Linux launcher default |
| --- | --- | --- |
| Data root | `%LOCALAPPDATA%\KOELSCH` | `$XDG_DATA_HOME/koelsch` (usually `~/.local/share/koelsch`) |
| Data and saves | `<root>\data` | `<root>/data` |
| Cache | `<root>\cache` | `<root>/cache` |
| Runtimes | `<root>\runtimes` | `<root>/runtimes` |
| Launcher config | `<root>\launcher-config.json` | `<root>/launcher-config.json` |
| Launcher logs | `<root>\logs\` | `<root>/logs/` |
| Default Proton/Wine prefix | not applicable | `<root>/proton` or `<root>/wine` |

Path rules:

- Run `koelsch.exe config` to print the active game, data and cache paths and check them.
- If `koelsch-portable.txt` or `portable.txt` exists beside the launcher, or a `data` folder exists beside `koelsch.exe`, KOELSCH uses that folder as the root and keeps data and cache beside the executable.
- Create an empty file named `koelsch-portable.txt` next to `koelsch-launcher.exe` before first launch to keep launcher settings beside the executable. An old `vodka-portable.txt` marker still works.
- Set `KOELSCH_HOME` to choose another data root.
- `KOELSCH_DATA_DIR` and `KOELSCH_CACHE_DIR` override individual folders, and `KOELSCH_RUNTIMES_DIR` overrides the launcher's runtime folder (absolute path). `LARP_DATA_DIR` and `LARP_CACHE_DIR` are runtime fallbacks used when the KOELSCH variables are unset.
- `LARP_GAME_DIR` supplies the default game folder for commands that take paths.
- A standalone `koelsch.exe` launch without `KOELSCH_HOME` uses the portable folders beside the executable when present, then `%LOCALAPPDATA%\KOELSCH` on Windows. On Linux it falls back to `$XDG_DATA_HOME/KOELSCH` (or the XDG cache or home data base when unset).
- On Linux, `LARP_LINUX_DATA` and `LARP_LINUX_CACHE` set absolute Linux directories, and `WINEPREFIX` selects the prefix. See [Linux (Experimental)](Linux).

Game files, saves, caches and logs stay outside the repository. The runtime refuses paths that would put data in the source tree.

## Settings files

- **`settings.ini`** stores in-game settings (graphics, HDR, post-processing, controls, hotkeys and more). The in-game **F10** menu writes to the same settings used by the launcher.
- **`launcher-config.json`** stores launcher settings, named profiles, the game copies library, prewarm results per copy and folder paths.
- **Named profile exports** are JSON files that leave out machine-specific paths. Import accepts only an absolute `.json` file and rejects launcher config files, folders and links.
- **`bindings.ini`** can supply custom keyboard and mouse bindings. `LARP_MNK_BINDINGS` names a bindings file (the Linux wrapper converts Linux paths).

## Environment variables

Set these before starting the launcher or `koelsch.exe` unless the launcher provides a matching control. Restart the game after changing one.

NVIDIA RTX switches are also in the in-game **F10** menu and in `settings.ini`. An explicit F10 or file choice overrides the matching `LARP_*` variable on later starts; leave it at `default` to follow the variable again. The same applies to `mapped_placement`, which is also in the launcher's **Quality & World** section.

### Paths and tools

| Variable | Effect |
| --- | --- |
| `KOELSCH_HOME` | Unified data root |
| `KOELSCH_DATA_DIR`, `KOELSCH_CACHE_DIR` | Override the data or cache folder; take precedence over the `LARP_*` variables |
| `KOELSCH_RUNTIMES_DIR` | Absolute runtime folder path for the launcher |
| `LARP_DATA_DIR`, `LARP_CACHE_DIR`, `LARP_GAME_DIR` | Runtime fallback overrides for data folder, cache folder, or default game folder |
| `LARP_DLSS_PATH` | Folder containing DLSS libraries |
| `LARP_STREAMLINE_DIR` | Folder containing Streamline libraries |
| `LARP_MFG_UNLOCKER` | Path to a custom MFG-Unlocker DLL |
| `LARP_FSR_PATH` | Folder containing FidelityFX/FSR libraries |
| `LARP_XESS_PATH` | Folder containing Intel XeSS libraries |
| `LARP_SDL_PATH` | Folder containing SDL3 libraries |
| `LARP_SHADER_REPLACE` | Folder with compiled replacement shaders (Windows path) |
| `LARP_SHADER_SAVE` | Folder where translated shaders are saved as `<hash>.<stage>.dxil` for inspection |
| `LARP_MODS_DIR` | Extra native mod search folder (searched first) |
| `LARP_NO_MODS` | Set to `1` to disable native mods |
| `LARP_MNK_BINDINGS` | Path to a custom `bindings.ini` |
| `LARP_ULTRAWIDE` | Set to `1` to enable built-in VI-Ultrawide |

### Display, overlay and HDR

| Variable | Effect |
| --- | --- |
| `LARP_RESOLUTION` | Output resolution, for example `1920x1080` or a preset such as `3440x1440` |
| `LARP_FRAME_RATE` | Frame-rate cap: `1` to `1000` FPS, `0` or `unlimited` for no cap |
| `LARP_PANEL_POSITION` | F9 performance panel position |
| `LARP_PANEL_SCALE` | Explicit F9 panel scale such as `125%`, overriding the saved size |
| `LARP_MENU_SCALE` | F10 settings menu size (75% to 115%) |
| `LARP_OVERLAY_OPACITY` | Overlay opacity (40% to 100%) |
| `LARP_HDR_PAPER_WHITE` | HDR HUD/menu/overlay brightness from 80 to 500 nits for direct launches; the launcher clears it, so use the slider there |
| `LARP_HDR_REFRESH` | Set to `0` to disable the one-frame HDR black level refresh workaround |
| `LARP_HIDE_PAD_CURSOR` | Set to `1` to hide the mouse pointer while a controller is in use |

### CPU scheduling

| Variable | Effect |
| --- | --- |
| `LARP_AMD_X3D_PINNING` | AMD Ryzen X3D CCD0 core pinning |
| `LARP_AMD_AVX512` | AMD Zen 4/5 AVX-512 fast paths |
| `LARP_INTEL_HYBRID_ISOLATION` | Intel hybrid P-core/E-core isolation |
| `LARP_CPU_BOOST_TIMER_LOCK` | Prevents Windows core parking and enforces a 1 ms system timer while the game runs |
| `LARP_BG_ECORES=0` | Disables background efficiency-core placement on hybrid CPUs |

### Frame pacing, pipelines and diagnostics

| Variable | Effect |
| --- | --- |
| `LARP_LOG` | Log level (`info` or diagnostics build debug/trace values) |
| `LARP_LOG_FILE` | Absolute path outside the repository for the full runtime log; each launch overwrites it |
| `LARP_HITCH_MS=100` | Log frames of 100 ms or longer. Set to `0` to disable these reports |
| `LARP_HOST_RAM_FLOOR_MB=768` | Skip new optional GPU copies when free system memory drops below 768 MiB. Off by default |
| `LARP_PLACE_MOVE` | Mapped placement of hot read-only buffer copies: `0` or `off` turns it off; default on. `mapped_placement` in F10 or `settings.ini` overrides it |
| `LARP_THIN_PRIORITY=normal` | Restore the previous translator thread priority and Windows power policy |
| `LARP_THIN_PRIORITY=normal-unthrottled` | Keep translator threads at normal priority while requesting the same Windows power policy as the default demand mode |
| `LARP_ADAPTIVE_MIP_LIMITS=1` | Experimental: allow up to four times as many texture requests per frame after two slow frames, returning to normal under RAM or VRAM pressure. Off by default |
| `LARP_IN_WORLD_PIPELINE_WORKERS=2` | Limit pipeline workers after startup to two, capped by the startup worker count |
| `LARP_LAZY_PIPELINES=1` | Skip replay of the full pipeline list. Compute, bake, cull and previously used graphics pipelines still load at startup |
| `LARP_PIPELINE_BANNER=startup` | Show compilation progress only during startup. The launcher's hide option still takes precedence |
| `LARP_KEEP_GRAPHICS_PIPELINES=base` | Keep extra base pipelines in RAM. `all` adds quad variants. Extra retention stops below 4 GiB of physical or commit headroom |
| `LARP_RR_PREWARM_SR=0` | Skip early creation of the fallback upscaler on high-memory GPUs |
| `LARP_DLSS_KEEP_SR=1` | Keep Super Resolution resident alongside Ray Reconstruction on all GPUs. By default GPUs under 10 GiB DXGI budget release idle Super Resolution after 3 s of clean Ray Reconstruction; set `=0` to always release |
| `LARP_D3D12_DRED=hw` | Hardware breadcrumbs on supported devices for GPU crash details |
| `LARP_AFTERMATH` | Dump folder for Nsight Aftermath `.nv-gpudmp` dumps; enables the F10 NVIDIA RTX switch with this folder when the file is at default |
| `LARP_AMD_GLASS_PREPASS=0` | Disable the car glass shader prepass on other Radeon cards |
| `LARP_DEEPDVC=1` | Enable NVIDIA DeepDVC when the Streamline plugin is present |
| `LARP_DEEPDVC_INTENSITY` | DeepDVC intensity from 0 to 100% |
| `LARP_RTXMU=0` | Disable NVIDIA RTXMU BLAS slab packing |
| `LARP_NVTX=0` | Disable optional NVTX markers |
| `LARP_VIEW_LIMIT` | Developer switch: translate as on a host whose view heap is capped at the given null slot |

### Frame Warp

`LARP_FRAME_WARP*` variables tune the experimental Reflex 2 Frame Warp feature. They do not change the title's shader cache, pipeline blobs or warm manifest. The full table is in the [Frame Warp experiments](https://github.com/TheRealDimas/koelsch/blob/main/docs/frame-warp.md) document. Common entries:

| Variable | Default | Effect |
| --- | --- | --- |
| `LARP_FRAME_WARP_ORBIT` | 0 | Scales third-person translation from 0 to 1 |
| `LARP_FRAME_WARP_WITH_FG` | 1 | Warps the frame DLSS Frame Generation generates from; `0` pauses the warp while DLSS-G runs |
| `LARP_FRAME_WARP_MAX_DEG` | 1.9 | Reach in degrees (0.5 to 15); overrides `frame_warp_reach` |
| `LARP_FRAME_WARP_TRACE` | unset | `1` logs every frame's observed, predicted and applied turn |

The Frame Warp document owns the remaining variables: `LARP_FRAME_WARP_PITCH`, `LARP_FRAME_WARP_EDGE_PAD`, `LARP_FRAME_WARP_FG_FIELD` and `LARP_FRAME_WARP_INPUT_DELAY_MS`.

### Linux-only and developer variables

| Variable | Effect |
| --- | --- |
| `VODKA_RUNNER` | Linux runner selection (`proton` by default, or `wine`) |
| `PROTONPATH` | Linux Proton installation folder |
| `WINE` | Linux Wine executable path |
| `LARP_LOOP_SHAPE=1` | Experimental Linux vkd3d-proton shader translation workaround; changes shader translation and may rebuild caches |
| `LARP_LINUX_DATA`, `LARP_LINUX_CACHE` | Linux absolute data and cache directories |
| `LARP_CAPTURE`, `LARP_CAPTURE_FULLRES`, `LARP_CAPTURE_WORLD`, `LARP_CAPTURE_WORLD_EVERY`, `LARP_CAPTURE_FRAMES`, `LARP_CAPTURE_SCENE` | Visual capture switches for the [Visual regression checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/visual-regression.md) procedure; keep them off for scored runs |
| `LARP_REPLAY_CAPTURE`, `LARP_REPLAY_AFTER`, `LARP_SHARPEN_RCAS_TILE` | Offline GPU replay capture switches; see [Offline GPU replay](https://github.com/TheRealDimas/koelsch/blob/main/docs/gpu-replay.md) |
| `LARP_TABLE_REPLAY_CAPTURE`, `LARP_TABLE_REPLAY_AFTER` | Offline descriptor table replay capture switches; see [Offline descriptor table replay](https://github.com/TheRealDimas/koelsch/blob/main/docs/cpu-replay.md) |

## Next steps

- [Command Line](Command-Line)
- [Troubleshooting](Troubleshooting)
- [Graphics and Performance](Graphics-and-Performance)
