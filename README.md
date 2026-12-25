# KOELSCH

KOELSCH is a standalone Windows x64 launcher and runtime for the title. It is a clean rebuild on **VODKA v0.9.1** that keeps the performance work of that release and restores the KOELSCH ideas: a library for as many games and copies as you need, shader prewarm before play, and the full PC setup toolset.

**This repository and its release packages contain no original game files, game code, game assets, saves, caches, or proprietary SDK binaries.** Supply your own copy of the title. The project is independent of the game's developer and publisher.

## Main features

- **Game library.** Add as many game folders as you need, including several copies of the same title. The launcher reads `MicrosoftGame.Config` to find the TitleId, display name and executable. It also detects folders with the reference executable and no manifest.
- **Copy management.** Switch the active copy, rename it, remove it, refresh detection, open its folder, or add library roots and scan them for more games. Removing a copy never deletes its files.
- **Multi-game data layout.** The reference title keeps the historical base data and cache folders. Every other TitleId gets its own cache at `<cache>/titles/<TitleId>` and its own data at `<data>/<TitleId>`, so shader caches and settings do not collide between games.
- **Prewarm.** Choose **Essential** (balanced translation and warm pipelines) or **Complete** (full pipeline warming), choose worker intensity (**Auto**, **Gentle**, **Quiet** or **Fast**), prewarm one copy or queue the whole library, cancel a run, and see stored per-copy state. Turn on **Pre-warm automatically before Play** to prepare the active copy when it is not ready.
- **Launcher.** Play, Library, Settings, Saves, Mods, System and Logs tabs. The launcher includes the VODKA graphics presets, runtime management, PC recommendations, save import, mod support, benchmark, ultrawide and controller options.
- **Self-update.** The updater reads releases from `undrrtd-dev/koelsch` and uses the `koelsch-win64.zip` asset.

## Requirements

- Windows 10 or 11 x64, an x86-64-v3 CPU with AVX2, and 8 GB or more of RAM.
- A Direct3D 12 GPU and driver with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 and 32-lane waves. Hardware ray tracing needs DXR.
- Microsoft Direct3D 12 Agility SDK 1.620.2 beside the executable. The launcher can install DLSS, FidelityFX, Streamline, SDL3 and other optional runtimes under **System → Runtimes**.
- Linux support from the upstream source is experimental. On Windows, use the launcher or the command line.

## Quick start

For a per-user installation, download `KOELSCH-Setup.exe` and `SHA256SUMS.txt` from the same release. Verify the hash with `Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.exe` before running it.

For a portable installation, download `koelsch-win64.zip` and `SHA256SUMS.txt`. Verify the ZIP hash, then extract it to a writable folder outside your game folder. Keep `shader-replace` beside `koelsch.exe` when you move a build.

To keep launcher settings beside the executable, create an empty file named `koelsch-portable.txt` next to `koelsch-launcher.exe`. The launcher also accepts the older `vodka-portable.txt` name.

## Use the library

1. Open the **Library** tab.
2. Select **Add game folder** and choose a folder that holds a game copy. Repeat for as many games or copies as you need. Use **Add library folder** and **Scan folders** to find several copies under a parent folder.
3. Select **Use** on a copy to make it active. **Rename** changes only the library label. **Remove** removes only the library entry.
4. Choose **Prewarm level** and **Worker intensity**, then select **Prewarm** on a copy or **Prewarm all** to process the ready copies in sequence. **Cancel** stops the current run.

The **Pre-warm automatically before Play** setting runs prewarm first when the active copy is not ready. After a successful run, Play starts the title.

## Prewarm from the command line

The runtime translates shaders without starting the game:

```powershell
.\koelsch.exe warm 'F:\Games\My Game Copy' --console series-s --level essential
.\koelsch.exe warm 'F:\Games\My Game Copy' --console series-x --level complete --jobs 8
```

`warm` has the alias `prewarm`. `--level essential` selects the balanced mode and `--level complete` selects the full mode. `--jobs` limits worker threads. The older command is still available:

```powershell
.\koelsch.exe prepare-shaders 'F:\Games\My Game Copy' --prepare-mode full --console series-x
```

Shader preparation modes are **Fast** (translate only), **Balanced** (compute and previously drawn pipelines) and **Full** (every translated shader). In the launcher, the same modes are under **Settings → Advanced → Shader preparation**.

## Data folders

By default KOELSCH stores data in `%LOCALAPPDATA%\KOELSCH\data` and cache files in `%LOCALAPPDATA%\KOELSCH\cache`. Set `KOELSCH_HOME` to move both folders under one base directory. `KOELSCH_DATA_DIR` and `KOELSCH_CACHE_DIR` set them separately. The older `LARP_*` names still work as fallbacks.

The reference title uses `<data>` and `<cache>` directly. Other titles use `<data>\<TitleId>` and `<cache>\titles\<TitleId>`. The launcher writes `<data>\active-title` to select the settings file for the active non-reference title.

## Build from source

Install Rust with rustup, Visual Studio Build Tools with the C++ x64 workload, the Windows SDK, Node.js 24, pnpm 11 and WebView2. Install NSIS for the Windows installer. This checkout selects its Rust toolchain in `rust-toolchain.toml`.

```powershell
.\scripts\check.ps1
.\scripts\build-release.ps1
```

For a local build with uncommitted files, pass `-AllowDirty`. The release script builds `koelsch.exe` and `koelsch-launcher.exe`, stages the replacement shaders, and writes the portable folder, ZIP, installer and checksums under `dist\`.

## Credits and license

KOELSCH is licensed under **GPL-3.0-or-later**. Third-party source keeps its upstream notices. Publish each binary release with equivalent access to the complete corresponding source for that exact build, at no additional charge. See [LICENSE](LICENSE).

KOELSCH is rebuilt on **VODKA v0.9.1** by skuza and contributors. The runtime and launcher contain work from VIctory, XCL, larp-more-better, LarpCeption, Frontier, VI-Ultrawide, MFG-Unlocker, VIrage and many other projects and contributors listed in the source history and file headers. Their licenses and notices remain in place.
