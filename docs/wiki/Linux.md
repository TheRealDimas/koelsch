# Linux (Experimental)

Linux support is experimental. Windows and Linux share one Tauri desktop launcher. On Linux, the native `koelsch-launcher` starts the Windows runtime with [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) and Proton, or with a configured Wine prefix. Direct3D 12 runs through [vkd3d-proton](https://github.com/HansKristian-Work/vkd3d-proton).

The full source guide is [linux/README.md](https://github.com/TheRealDimas/koelsch/blob/main/linux/README.md).

## Requirements

- An x86-64-v3 CPU with AVX2.
- A current 64-bit Vulkan driver and a supported GPU. Check `vulkaninfo --summary`. A software renderer is unsuitable.
- Your own game files.
- Desktop launcher: a graphical Linux session with GTK 3, WebKitGTK 4.1, desktop fonts and `xdg-utils`. On Ubuntu 22.04 the runtime packages include `libgtk-3-0` and `libwebkit2gtk-4.1-0`.
- Terminal launch: Bash, coreutils, grep, curl, `cabextract`, `umu-launcher` and a recent [GE-Proton](https://github.com/GloriousEggroll/proton-ge-custom) or Proton Experimental.
- The graphics driver must expose Shader Model 6.6 and enhanced barriers through vkd3d-proton. Skip the Windows Agility SDK download on Linux.

Compatibility varies by GPU, driver and Proton version. Community reports cover NVIDIA with GE-Proton and some Radeon cards on earlier builds; other combinations need testing.

## Desktop quick start

1. Install the packages listed above.
2. Download `koelsch-linux-x86_64.tar.gz` and `SHA256SUMS.txt` from the same release. Check the archive against its SHA-256 entry.
3. Extract it in a new, writable directory on a Linux filesystem, apart from your game files.
4. Keep the launcher, `koelsch.exe`, `linux/` and `shader-replace/` together.

```bash
sha256sum koelsch-linux-x86_64.tar.gz
# Compare with the published checksum before extracting.
tar -xzf koelsch-linux-x86_64.tar.gz
cd koelsch
./koelsch-launcher
```

5. If you have settings from an earlier Linux release, choose **Import settings** to bring them across, or use the defaults. The original file stays unchanged.
6. Choose the game executable, its folder, or the parent of a `game/` subdirectory.
7. Open **System** and select your **Runner**. Start with **Proton**, **Series S** and frame generation **Off**. Automatic discovery prefers the newest GE-Proton 11-16 or later, then Proton Experimental, then older GE releases. Under **Runner paths**, select the folder containing `proton` or the Wine executable and set a separate prefix per runner.
8. Select **Check setup**. If the compiler is missing, choose **Install shader compiler…**, review the Microsoft Windows SDK license and confirm the download. The launcher verifies the cabinet and DLL before installation.
9. Use **Prepare shaders** before the first session: **Full**, **Balanced** or **Fast**.
10. Choose **Play**. Close the game normally before exiting the launcher. Check **Logs** for skips or failures.

Use **Saves** to import existing saves, back up progress or restore a backup. In **Settings**, **Create shortcut** writes a quick-play `KOELSCH.desktop` entry that runs the installation with `--play`. Remove it before moving the installation and recreate it afterwards.

### Linux paths

| Item | Default |
| --- | --- |
| Root | `$XDG_DATA_HOME/koelsch` (usually `~/.local/share/koelsch`) |
| Launcher config | `<root>/launcher-config.json` |
| Launcher logs | `<root>/logs/` |
| Data and saves | `<root>/data` |
| Cache | `<root>/cache` |
| Runtimes | `<root>/runtimes` |
| Default Proton/Wine prefix | `<root>/proton` or `<root>/wine` |

- For portable settings, create `koelsch-portable.txt` beside the launcher before first use.
- **Inherit** preserves environment variables and in-game settings. Explicit graphics overrides pin the corresponding F10 settings until you switch back to **Inherit**.
- Blank paths use the defaults. An exported `WINEPREFIX` applies only to the runner selected by `VODKA_RUNNER` in the shell (Proton by default).
- Set absolute Linux paths in `KOELSCH_HOME`, `KOELSCH_DATA_DIR`, `KOELSCH_CACHE_DIR` or `WINEPREFIX` to override defaults. The shell wrapper also accepts `LARP_LINUX_DATA`, `LARP_LINUX_CACHE`, `LARP_DATA_DIR` and `LARP_CACHE_DIR` as fallbacks and converts them to Windows syntax. See [Configuration and Environment](Configuration-and-Environment) for the shared path rules.
- Updates are manual. Extract the new package into a fresh folder, keep your configuration, prefixes, saves and cache, and repeat the setup checks. If the previous installation is still present and the launcher reports a different core, choose **Use bundled core**.

## Terminal quick start with Proton

1. Use the extracted Linux package, or extract `koelsch-win64.zip` into a new writable folder on a Linux filesystem, separate from the game. Open a terminal there.
2. Install the tools and a recent GE-Proton or Proton Experimental. To pick a specific install, set `PROTONPATH` to its directory.
3. Review the Microsoft Windows SDK license for your use. To download its x64 shader compiler from Microsoft, run `bash linux/setup.sh --install-compiler`. It verifies the SHA-256 of the cabinet and DLL and places `d3dcompiler_47.dll` beside `koelsch.exe`. It leaves existing files and links alone. Skip this if the verified compiler is already in your prefix.
4. Run the checks and launch:

```bash
bash linux/setup.sh --install-compiler
bash linux/setup.sh --check
bash linux/run.sh --config
bash linux/run.sh --dry-run "/path/to/title" -- --console series-s
bash linux/run.sh --prepare full "/path/to/title"
LARP_FRAME_GENERATION=off bash linux/run.sh "/path/to/title" -- --console series-s
```

Only the last command starts gameplay. Replace `full` with `balanced` or `fast` to change preparation mode.

- `setup.sh --check` checks local files and tools.
- `run.sh --print-env "/path/to/title"` previews the command.
- `--dry-run` loads the supplied image and binds imports without passing `--execute`. Use only trusted files and mods.
- The first Proton invocation may initialize the prefix and let umu provision its Steam runtime.

## Existing Wine installation

Use a dedicated, initialized 64-bit prefix with the standard `Z:` mapping to `/`. Configure x64 vkd3d-proton (`d3d12.dll`, `d3d12core.dll`) and [DXVK](https://github.com/doitsujin/dxvk) (`dxgi.dll`) in the prefix's `drive_c/windows/system32`, or put the three trusted x64 DLLs next to `koelsch.exe`. Wine's built-in libraries alone are insufficient. Do not mix the same prefix between plain Wine and Proton.

```bash
export VODKA_RUNNER=wine
export WINEPREFIX="$HOME/.local/share/koelsch/wine"
# If needed, select an executable with export WINE=/absolute/path/to/wine
```

The wrapper requests native D3D12 and DXGI for Wine and the native shader compiler for either runner. It does not overwrite prefix DLLs.

## Graphics libraries

Neither portable archive includes optional GPU runtimes. Auto uses DLSS where available, then FSR, then the game's own upscaler.

For FSR, use a trusted matching pair of Windows x64 files named `amd_fidelityfx_loader_dx12.dll` and `amd_fidelityfx_upscaler_dx12.dll` and point to their folder before starting the wrapper:

```bash
export LARP_FSR_PATH="$HOME/.local/share/koelsch/fsr"
bash linux/run.sh --print-env "/path/to/title"
```

The preview shows the translated path. The wrapper also converts absolute Linux paths in `LARP_DLSS_PATH`, `LARP_STREAMLINE_DIR`, `LARP_XESS_PATH`, `LARP_SDL_PATH`, `LARP_MODS_DIR` and `LARP_MNK_BINDINGS`. Windows paths in these variables pass through unchanged.

For a game on removable storage, use its full path under `/run/media/` and confirm the drive is mounted before launching.

## Logs and troubleshooting

- **Window does not open:** run `./koelsch-launcher` from a terminal in your graphical session. The system loader reports missing libraries before the launcher can show a dialog. For a trusted release, `ldd ./koelsch-launcher | grep 'not found'` lists missing dependencies. Check GTK 3, WebKitGTK 4.1 and the display session. For problems opening folders, check `/usr/bin/xdg-open`.
- **Proton output:** some Proton versions lose the terminal output. Under Proton, `run.sh` prints the path to a separate KOELSCH log, normally `~/.local/share/koelsch/cache/last-run.log` (the `cache` folder under the root). Copy it before the next run, including `--config` or shader preparation. Set `LARP_LOG_FILE=` to disable it. Wine leaves file logging off by default.
- **Choose a log file:** set `LARP_LOG_FILE` to an absolute file path in an existing writable directory outside the checkout. Each launch overwrites the file. The wrapper skips Linux paths that point to symlinks or special files. If the file cannot be opened, logging continues on stderr. Review paths before sharing.
- **Missing imports:** check the complete archive and the chosen runner's x64 libraries.
- **Shader errors:** check the matching `shader-replace/` folder and the verified compiler. Use a fresh folder if an existing DLL conflicts. An SDK cabinet warning about extra bytes at the end can occur during extraction; both hashes must pass.
- **`Load4` missing on `RWByteAddressBuffer`:** check which shader compiler Wine loaded. Run `bash linux/setup.sh --check`. If the compiler is missing, run `bash linux/setup.sh --install-compiler` and launch through `linux/run.sh`. The expected x64 DLL SHA-256 is `3e56c1a0867aa04cbca948b3664fcac5d51275865cd044a45a3fd6ce636ee914`. With hardware ray tracing supported and enabled, look for `host ray tracing: on` at startup.
- **vkd3d-proton shader translation failure:** try the experimental `LARP_LOOP_SHAPE=1` on a build that includes it. This changes shader translation and may rebuild caches. Unset it to restore the default.

## Building on Linux

### Cross-compile the Windows CLI

`linux/build.sh` cross-compiles the Windows command-line executable. It needs rustup, [cargo-xwin](https://github.com/rust-cross/cargo-xwin), LLVM (`clang-cl`, `llvm-lib`, `lld-link`) and the Linux [DirectX Shader Compiler](https://github.com/microsoft/DirectXShaderCompiler/releases) on `PATH`. Set `DXC` to the compiler executable if needed. Review cargo-xwin's Microsoft license terms before building.

```bash
bash linux/build.sh --check-deps
bash linux/build.sh
```

The executable goes to `target/x86_64-pc-windows-msvc/release/koelsch.exe`. Compiled shaders go to `target/shader-replace/`. Run `bash linux/tests/launcher.sh` for offline wrapper tests.

### Build the shared launcher natively

Use a clean checkout of the release commit on x86-64 Ubuntu 22.04 with the pinned Rust toolchain, Node 24, pnpm 11.21.0 and the native dependencies listed in `.github/workflows/linux.yml`. Run:

```bash
bash linux/build-native.sh
```

The script builds the shared frontend and the native release executable, then prints the build ID, path and SHA-256.

To package an already extracted matching portable ZIP on Linux:

```bash
python3 -B linux/package.py /path/to/koelsch-win64 koelsch-linux-x86_64.tar.gz \
  --native "$LinuxLauncher" --sha256 "$LinuxLauncherSha256" \
  --commit "$(git rev-parse HEAD)" --version "$version" --build-id "$BuildId"
```

Run `python3 -B -m unittest discover -s linux/tests` for archive checks. See [Building from Source](Building-from-Source) for the Windows release script that includes the Linux archive.

## Next steps

- [Installation](Installation)
- [Troubleshooting](Troubleshooting)
- [Building from Source](Building-from-Source)
