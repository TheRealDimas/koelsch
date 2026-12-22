# Installation

This page covers requirements, Windows installation, portable use, first-start setup and optional runtimes. For Linux, see [Linux (Experimental)](Linux).

## Requirements

| Item | Requirement |
| --- | --- |
| Operating system | Windows 10 or Windows 11 x64 |
| CPU | x86-64-v3 with AVX2 |
| GPU (minimum) | NVIDIA RTX or AMD Radeon RX 6000+ (RDNA 2+) with 8 GB or more VRAM |
| Graphics features | Direct3D 12 with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3, 32-lane waves. Hardware ray tracing needs DXR. |
| Runtime files | Microsoft Direct3D 12 Agility SDK 1.620.2 beside the executable (installed by the launcher or `scripts/get-runtimes.ps1`) |
| Launcher | Microsoft Edge WebView2 Runtime. The `koelsch.exe` command line works without it. |
| Game files | Your own legally obtained copy of an Xbox Series title |

Notes:

- NVIDIA RTX is the tested configuration. AMD Radeon support is experimental: even high-end cards may crash, show missing textures or fail to start. Start with FSR and frame generation off.
- Selected Radeon RX 7000 cards enable the car glass shader by default. RX 6000, RX 9000 and unrecognized Radeon devices skip it because some drivers hang or crash during compilation. Set `LARP_AMD_GLASS_PREPASS=0` before starting the launcher to disable the shader on other Radeon cards.
- GPUs without mesh shaders may show missing objects.
- The Series X preset and hardware ray tracing can behave differently on other GPUs and drivers.

## Windows installer

Download `KOELSCH-Setup.exe` and `SHA256SUMS.txt` from the same release.

- `KOELSCH-Setup.exe` is an NSIS installer. It installs per user into `%LOCALAPPDATA%\KOELSCH` and needs no administrator rights.
- It creates a Start Menu shortcut, offers a Desktop shortcut, and adds Apps & Features metadata and an uninstaller. User runtimes and extra files stay in place on upgrade and uninstall.
- Setup adds the launcher to the taskbar on fresh installs and upgrades where Windows allows installer pinning. Windows 11 24H2 and later block automatic taskbar pinning; use **Pin to taskbar** on the Start Menu shortcut if it is not already pinned.
- If an older Windows Installer version is installed, the interactive Setup detects it and asks to uninstall it before installing the NSIS version. Silent installs do not remove older versions, so uninstall them first.
- **Uninstall:** remove KOELSCH from Windows Settings > Apps (Apps & Features). Uninstall removes only installed files and empty folders. User runtimes, mods, extra files, saves and settings under `%LOCALAPPDATA%\KOELSCH` stay in place.

Verify the hash before running the installer:

```powershell
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.exe
```

## Portable ZIP

1. Download `koelsch-win64.zip` and `SHA256SUMS.txt` from the same release.
2. Compare the listed hash with the file:

```powershell
Get-FileHash -Algorithm SHA256 .\koelsch-win64.zip
```

3. Extract the ZIP to a writable folder outside your game directory.
4. Keep `koelsch-launcher.exe` beside `koelsch.exe`. If you move or copy a build, keep the `shader-replace` folder beside `koelsch.exe` too.

The ZIP contains `koelsch.exe`, `koelsch-launcher.exe`, the replacement shaders and license files. It contains no original game files, saves, caches or proprietary SDK binaries.

## Upgrade from an older version or VODKA

- A launcher from before the KOELSCH rename (`vodka-launcher.exe`) cannot auto-update to this release, because its updater accepts only the old archive names. Download the new ZIP or installer and install it over the old folder manually.
- Keep `launcher-config.json`. The new launcher keeps your saved settings and moves old `vodka.exe` paths to `koelsch.exe` beside it.
- Your existing game folder becomes the first entry in the new game-copy library.
- Old VODKA and `app.skuza.vodka` data folders migrate automatically on first start.
- To upgrade from an older Windows Installer release, run `KOELSCH-Setup.exe` interactively and follow the uninstall prompt if Setup detects the old installation. For a silent install, uninstall the older version first.
- Later updates can be installed from the launcher. Installing an update backs up saves first.
- Keep the shader cache when updating. Future updates can reuse unchanged translations when your GPU profile and settings match.

## First start

1. Start `koelsch-launcher.exe`. It opens on the **Play** page.
2. Follow the first-run checklist to select your game folder (or executable on Linux). The launcher can auto-detect the folder.
3. Open **System -> Runtimes** and install the recommended files. Use **Repair** for files that fail verification.
4. Use the **Play** page for quick graphics settings and profiles. Remap keys in **Settings -> Mouse & Keyboard**. Changes save automatically.
5. Select **Play**.

If the launcher reports a missing Microsoft Edge WebView2 Runtime, install or repair the Evergreen Runtime and reopen the launcher.

To watch the opening videos, turn off **Settings -> Game & Launcher -> Skip Intro Movies** before starting the game.

## Data locations

KOELSCH uses one unified data root, `KOELSCH_HOME`.

| Path | Default on Windows |
| --- | --- |
| Data root | `%LOCALAPPDATA%\KOELSCH` |
| Data and saves | `%LOCALAPPDATA%\KOELSCH\data` |
| Cache | `%LOCALAPPDATA%\KOELSCH\cache` |
| Runtimes | `%LOCALAPPDATA%\KOELSCH\runtimes` |
| Launcher config | `%LOCALAPPDATA%\KOELSCH\launcher-config.json` |
| Launcher logs | `%LOCALAPPDATA%\KOELSCH\logs\` |

- Run `koelsch.exe config` to see the active paths and check them.
- If a `data` or `cache` folder exists beside `koelsch.exe` (portable installation), that folder is used instead.
- To keep all launcher settings beside the executable, create an empty file named `koelsch-portable.txt` next to `koelsch-launcher.exe` before first launch. An old `vodka-portable.txt` marker still works.
- Set `KOELSCH_HOME` to choose another root. `KOELSCH_DATA_DIR`, `KOELSCH_CACHE_DIR` and `KOELSCH_RUNTIMES_DIR` override individual folders.

See [Configuration and Environment](Configuration-and-Environment) for the full path rules and Linux defaults.

## Optional runtimes

The launcher downloads and verifies optional runtimes under **System -> Runtimes**. Each entry shows **Verified**, **Not installed** or **Needs repair**, a **Missing: <dll>** note when a file is absent, an **Install** button, **Import file…** for offline installs and **Open folder**. Downloads use pinned SHA-256 hashes and save upstream license files beside the installed files.

The core has no static imports of these DLLs. Missing runtimes leave fallback structures inert and do not stop the game from starting.

- **Standard runtimes:** Direct3D 12 Agility SDK, DLSS, FidelityFX, Streamline, MFG-Unlocker, XeSS, SDL3.
- **NVIDIA RTX optional runtimes:** Neural Texture Compression (NTC), RTX IO (DirectStorage), Nsight Aftermath, NVAPI and D3D12 Ultimate extensions, DLSS Ray Reconstruction, Reflex 2 Frame Warp (`nvngx_latewarp.dll`), DLSS INT8, DLSS 5 Neural Rendering models.
- **AMD Radeon optional runtimes:** FidelityFX 2.4.0 package, FidelityFX SDK runtime (FSR 3.1/4, frame generation, denoiser and Brixelizer), Anti-Lag 2 SDK, AGS with RGD.
- **Intel Arc optional runtimes:** Intel XeSS 3 SDK (`libxess.dll`, `libxess_fg.dll`, `libxell.dll`) and Intel Graphics Control Library (IGCL) with Agility D3D12 extensions.

Runtime downloads never redistribute vendor driver files such as `nvapi64.dll` or Intel `ControlLib.dll`; the launcher verifies them in `System32` instead.

## Command-line alternative

To download runtimes and run without the launcher:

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

Replace `game.exe` with the executable in your game folder. See [Command Line](Command-Line) for all subcommands.

## Next steps

- [Launcher Guide](Launcher-Guide)
- [Graphics and Performance](Graphics-and-Performance)
- [Troubleshooting](Troubleshooting)
