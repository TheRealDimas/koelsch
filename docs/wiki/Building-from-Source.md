# Building from Source

This page covers building, checking and packaging KOELSCH from a source checkout. These steps need no game files.

## Requirements

- Rust via rustup. The checkout pins its toolchain in `rust-toolchain.toml`.
- Visual Studio Build Tools with the C++ x64 workload and the Windows SDK.
- An x64 DirectX Shader Compiler. Set `DXC` to select a specific compiler.
- Node.js 24 and pnpm 11 for the launcher.
- Microsoft Edge WebView2 for the launcher.
- The NSIS installer needs no extra tool: the Tauri CLI downloads NSIS on Windows when needed.

Keep Cargo build outputs separate for each checkout. Sharing a target directory between checkouts can reuse stale binaries. The Cargo registry cache can be shared. Replacement shaders compile with up to four DXC workers; use `cargo build -j 1` to compile them serially.

## Run checks

From the repository root in PowerShell:

```powershell
.\scripts\check.ps1                   # Runtime and launcher
.\scripts\check.ps1 -Scope Runtime    # Runtime only
.\scripts\check.ps1 -Scope Launcher   # Launcher only
.\scripts\tests\build-release.ps1     # Temporary packaging fixtures
```

- **Runtime scope:** runs library tests for the runtime crates, the `larp` CLI tests and runtime integration tests.
- **Launcher scope:** installs locked pnpm dependencies, runs frontend tests, builds the web UI and runs the Tauri tests.
- **Full scope:** runs both.

Additional focused checks:

| Change | Check |
| --- | --- |
| One runtime area | `cargo test --locked -p larp-gpu --lib <filter>` (confirm the filter runs tests) |
| Agent workflows and offline checks | `node --test scripts/tests/pr-*.test.mjs evals/*.test.mjs` with Node 24 |
| Regression lookup | `node scripts/regressions.mjs <changed files>` |

See [docs/development/testing.md](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/testing.md) for the full verification guide and [docs/development/hardware-checks.md](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/hardware-checks.md) for ignored device and benchmark tests.

## Build a release package

Run the release script from a clean checkout in PowerShell:

```powershell
.\scripts\build-release.ps1
```

The script:

- builds `koelsch.exe` with opt-level 3, fat LTO, one codegen unit, `-C target-cpu=x86-64-v3` and the mimalloc global allocator;
- writes external `.pdb` symbols to `dist\symbols`;
- bundles `koelsch.exe` with `koelsch-launcher.exe` and the replacement shaders;
- builds `KOELSCH-Setup.exe` with the Tauri NSIS bundler through pnpm;
- writes the portable folder, ZIP, setup and checksums under `dist\`.

Options:

| Option | Effect |
| --- | --- |
| `-SkipInstaller` | Build a portable package only and remove any previous installer from `dist\` |
| `-TargetDir <dir>` | Use a dedicated Cargo output directory |
| `-SkipBuild` | Repackage an existing compatible release build. Both executables must carry a build ID from the current commit |
| `-AllowDirty` | Package a checkout with uncommitted changes (local test builds only) |
| `-WithLinux` | Also package `koelsch-linux-x86_64.tar.gz` using Python 3.10+ |
| `-LinuxLauncher <file>` | Path to the native x86-64 Tauri launcher from a trusted Linux build of the same commit |
| `-LinuxLauncherSha256 <digest>` | SHA-256 supplied by that Linux build |
| `-BuildId <id>` | Shared `<commit12>-<yyyyMMddHHmmss>` identity |

The script refuses a checkout with uncommitted changes and versions that disagree between the launcher manifests and `CHANGELOG.md`. It checks that both executables carry the fresh build ID, so a stale executable from another target folder cannot be packaged.

Extract the resulting ZIP outside the checkout and follow [Installation](Installation).

## Running a local build

- Keep `shader-replace` beside `koelsch.exe` when moving a build. If you use a custom Cargo target directory, build with that directory selected to stage matching shaders. You can also point `LARP_SHADER_REPLACE` to an existing compiled shader folder.
- The release script's build ID is embedded as `VODKA-BUILD-ID:<id>;` in both executables for verification.
- Acceptance tests and packaging fixtures write only temporary files.

## Building on Linux

Linux has two build paths, described in [Linux (Experimental)](Linux):

- `bash linux/build.sh` cross-compiles the Windows CLI with cargo-xwin, LLVM and the Linux DXC.
- `bash linux/build-native.sh` builds the native Linux Tauri launcher on x86-64 Ubuntu 22.04 with Node 24 and pnpm 11.21.0.

The Windows release script packs the Linux archive when `-WithLinux` and the trusted Linux launcher digest are supplied.

## Development guides

- [Where a KOELSCH change belongs](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/architecture.md)
- [Verification](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/testing.md)
- [Measuring a performance change](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/performance.md)
- [Shader preparation and cache reuse](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/shader-cache.md)
- [Visual regression checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/visual-regression.md)
- [Offline GPU replay](https://github.com/TheRealDimas/koelsch/blob/main/docs/gpu-replay.md)
- [Offline descriptor table replay](https://github.com/TheRealDimas/koelsch/blob/main/docs/cpu-replay.md)
- [Frame Warp experiments](https://github.com/TheRealDimas/koelsch/blob/main/docs/frame-warp.md)
- [How we use agents](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/agents.md)
