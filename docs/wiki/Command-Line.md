# Command Line

`koelsch.exe` is the command-line runtime and front end. It works without WebView2 and shares the data root, settings and cache with the launcher.

Run `koelsch.exe --help` or `koelsch.exe <command> --help` for the exact options in your version.

## Core commands

| Command | Purpose |
| --- | --- |
| `koelsch.exe run <exe> [options]` | Prepare, map and bind a title executable; add `--execute` to start it |
| `koelsch.exe config` | Show the active game, cache and data paths and check them |
| `koelsch.exe prepare-shaders [paths]` | Translate shaders and optionally prepare host pipelines |
| `koelsch.exe warm [paths]` | Unified shader, pipeline and texture prewarm |

### Run

```powershell
.\koelsch.exe run 'F:\Games\Xbox Series Title\game.exe' --execute --console series-s
```

| Option | Effect |
| --- | --- |
| `--execute` | Actually start the title. Without it, stop after mapping and binding imports |
| `--console series-x` or `--console series-s` | Console model the title sees (device type and memory). Default is `series-x` |
| `--strict` | Disable host pass-through; every import must be implemented by KOELSCH |
| `--unimplemented trap` or `--unimplemented zero` | What unimplemented imports do when called. Default is `trap` |
| `--stream-budget <MB>` | Lower texture and geometry category budgets relative to the console streaming pool |
| `--card-budget <MB>` | Use this card memory budget instead of the system value when it is lower |
| `-- <args>` | Arguments for the title |

On Windows, mods and built-in ultrawide setup load before the title is mapped and started.

### Shader preparation

```powershell
.\koelsch.exe prepare-shaders 'F:\Games\Xbox Series Title' --pipelines
.\koelsch.exe prepare-shaders 'F:\Games\Xbox Series Title' --prepare-mode balanced
.\koelsch.exe prepare-shaders 'F:\Games\Xbox Series Title' --prepare-mode fast
```

- The CLI defaults to Fast (translation only). `--pipelines` is an alias for Full and cannot be combined with `--prepare-mode`.
- `--jobs <N>` sets worker threads. Pipeline preparation defaults to 3/4 of logical CPUs, capped at 24 (8 on AMD).
- Low memory can reduce concurrency.

### Prewarm

```powershell
.\koelsch.exe warm 'F:\Games\Xbox Series Title' --level essential
.\koelsch.exe warm 'F:\Games\Xbox Series Title' --level complete
.\koelsch.exe warm 'F:\Games\Xbox Series Title' --level complete-core
```

- Levels: `essential`, `complete`, `complete-core` (`complete+core` and `zero-pop-in` are aliases).
- `--known` is a legacy alias for `--level essential`.
- `--jobs <N>` sets worker threads while leaving 1–2 logical CPUs for Windows.
- Complete levels need a pipeline manifest recorded by one Play session.

## Inspection and translation commands

| Command | Purpose |
| --- | --- |
| `koelsch.exe inspect <file>` | Summarise one PE image: headers, sections, imports, TLS and build ID. Flags: `--imports`, `--exports` |
| `koelsch.exe census [paths]` | Aggregate imports of PE images under the paths and show which ones the runtime covers. Flags: `--strict`, `--missing`. Defaults to `LARP_GAME_DIR` |
| `koelsch.exe lib-exports <lib>` | List `dll!export` pairs an import library describes. Flag: `--list` |
| `koelsch.exe shader-info [paths]` | Find shader containers in files or directories and report their layout. Flags: `--verbose`, `--disasm`. Also reports containers without bitcode |
| `koelsch.exe translate [paths]` | Run every found shader through the translator and report outcomes. Flags: `--validate`, `--pipelines`, `--list`, `--jobs`, and paired `--digests <dir> --profile <name>` |
| `koelsch.exe shader-manifest [paths] --out <dir>` | Generate and check release translation profiles in isolated workers. Flag: `--check` |
| `koelsch.exe shader-key` | Verify the embedded translation manifest. Flags: `--diff <dir>`, `--require-equal` |
| `koelsch.exe nvprofile` | Put NVIDIA's shader heap setting into this program's driver profile. Also spelled `nv-profile`. Flag: `--drs-auto-tune` |

Exit codes for `nvprofile`: 0 set, 1 failed, 2 needs administrator rights, 3 nothing to do here.

## Replay commands (developer builds)

Build the executable with `--features replay` to enable these commands:

```powershell
cargo build --locked --release -p larp --features replay
.\koelsch.exe replay <scene.vkr> --out <dir> [--candidate <dxil>] [--blocks 24]
.\koelsch.exe replay-tables <tables.vkt> --out <dir> [--workers 1] [--iterations 12]
```

- `replay` replays one private HDR sharpening capture without starting the title.
- `replay-tables` replays a private descriptor table trace on the CPU with the title closed.

See [Offline GPU replay](https://github.com/TheRealDimas/koelsch/blob/main/docs/gpu-replay.md) and [Offline descriptor table replay](https://github.com/TheRealDimas/koelsch/blob/main/docs/cpu-replay.md).

## Runtime downloader

`scripts/get-runtimes.ps1` downloads and verifies Windows x64 runtimes from their publishers. It checks pinned SHA-256 digests and saves upstream license files beside the installed files.

```powershell
.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,MFG,FSR,SDL3
.\scripts\get-runtimes.ps1 -Destination F:\Games\MyBuild -WhatIf
```

Default components: `D3D12`, `DLSS`, `Streamline`, `MFG`, `FSR`, `XeSS`, `SDL3`.

| Component | What it installs or verifies |
| --- | --- |
| `D3D12` | Microsoft Direct3D 12 Agility SDK 1.620.2 (`D3D12Core.dll` and licenses) |
| `DLSS` | NVIDIA DLSS runtime in `dlss\` |
| `DLSSRR` | NVIDIA DLSS Ray Reconstruction (`nvngx_dlssd.dll`) |
| `DLSSLATEWARP` | NVIDIA Reflex 2 Frame Warp (`nvngx_latewarp.dll`) |
| `DLSSINT8` | DLSS INT8 accelerator files |
| `Streamline` | NVIDIA Streamline SDK |
| `MFG` | Universal MFG-Unlocker DLL for RTX 20/30/40 DLSS Frame Generation |
| `FSR` | AMD FidelityFX SDK 2.4.0 in `fsr\` (loader, upscaler and frame generation DLLs) |
| `AMDFIDELITYFX` | FidelityFX SDK runtime in `amd-fidelityfx\` (FSR 3.1/4, frame generation, denoiser and Brixelizer) |
| `AMDANTILAG2` | AMD Anti-Lag 2 SDK in `amd-antilag2\` |
| `AMDAGS` | AMD GPU Services (AGS) and Radeon GPU Detective (RGD) in `amd-ags-rgd\` |
| `XeSS` | Intel XeSS libraries |
| `SDL3` | SDL3 library |
| `NTC` | NVIDIA RTX Neural Texture Compression runtime (`rtx_ntc.dll`) |
| `RTXIO` | Microsoft DirectStorage 1.4.0 (`dstorage.dll`, `dstoragecore.dll`) |
| `AFTERMATH` | NVIDIA Nsight Aftermath (`GFSDK_Aftermath_Lib.x64.dll`) |
| `NVAPI` | Verifies the driver's `nvapi64.dll` and installs Agility `D3D12/D3D12Core.dll` |
| `IGCL` | Verifies Intel's `ControlLib.dll` in `System32` and installs Agility `D3D12/D3D12Core.dll` with its licenses |

Useful environment variables for direct runs:

```powershell
$env:LARP_DLSS_PATH = Join-Path $PWD.Path 'dlss'
$env:LARP_STREAMLINE_DIR = Join-Path $PWD.Path 'streamline'
$env:LARP_MFG_UNLOCKER = Join-Path $PWD.Path 'mfg\MFGUnlocker.dll'
$env:LARP_FSR_PATH = Join-Path $PWD.Path 'fsr'
$env:LARP_RESOLUTION = '1920x1080'
$env:LARP_FRAME_RATE = '60'
```

## Helper scripts

| Script | Purpose |
| --- | --- |
| `scripts/benchmark_report.py` | Turn one or more `LARP_LOG_FILE` logs into a frame-time, CPU/GPU, world-entry and VRAM report |
| `scripts/visual_compare.py` | Compare reference, unchanged control and candidate frames |
| `scripts/regressions.mjs` | Look up regression tests and scoped Cargo commands by changed file |
| `scripts/release-check.ps1` | Check a packaged release against private evidence |
| `scripts/stage-playtest.ps1` | Stage a package for a local playtest |
| `scripts/virage/compare-virage-runs.py` | Compare scored run directories with a bound visual review |

## Next steps

- [Configuration and Environment](Configuration-and-Environment)
- [Linux (Experimental)](Linux)
- [Troubleshooting](Troubleshooting)
