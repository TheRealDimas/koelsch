# KOELSCH v0.1.1

KOELSCH v0.1.1 is a maintenance release for shader preparation and prewarm completion. It keeps the v0.1.0 runtime and launcher feature set and makes preparation finish when usable cache output exists, even if some items fail.

## Highlights

- **Preparation finishes with warnings:** Malformed shaders, failed pipeline checks and failed texture blocks no longer leave the launcher at **Shader preparation incomplete** when usable cache output remains. The summary and Logs show the failed count. The runtime falls back to its normal compile path for skipped items.
- **Missing summaries fall back:** If the final summary line is missing from a completed prewarm run, the launcher and native backend rebuild the summary from the completed stage lines. Complete modes take validated pipeline counts from the warm pipeline summary; Essential takes its validated Stage 2 count. Failed or skipped items are not counted as validated.
- **Readiness safeguards:** Preparation stays incomplete when most shaders failed, when no pipelines validate, when texture prewarm has no usable textures, when the summary is invalid or when preparation is cancelled. Essential, Complete and Complete + Core modes require at least one validated pipeline.
- **Unsupported skips are separate:** Unsupported shader refusals from the translator are reported as skipped instead of failed. Stage 1 summaries and stage lines include the separate count.
- **Large archive scanning:** Shader discovery no longer applies the 2 GiB per-file limit to scanned container files. Large files are scanned in blocks without loading the whole file into memory. Logs show the file count and unique shader count while scanning.
- **Version 0.1.1 everywhere:** Manifests, lockfiles, CLI version strings and overlay badges report 0.1.1.
- **Cache compatibility:** Shader, pipeline, texture and DirectStorage cache formats stay compatible with v0.1.0. No translator key changed and no cache rebuild is required.

## Install and verify

Download these files from the v0.1.1 release:

- `KOELSCH-Setup.exe` - recommended Windows installer bootstrapper.
- `KOELSCH-Setup.msi` - direct per-user Windows Installer package.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for both installers, the portable package and the core runtime.

Compare each file with `SHA256SUMS.txt` before use, for example:

```powershell
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.exe
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.msi
```

For a portable installation, extract `koelsch-win64.zip` to a writable folder outside your game folder.

## Upgrade from v0.1.0

Install v0.1.1 with `KOELSCH-Setup.exe`, `KOELSCH-Setup.msi`, or by extracting `koelsch-win64.zip` over your portable folder. The launcher update menu (**Check for updates**) also finds the new release. Existing settings, saves, mods, runtimes, shader replacements and extra files stay in place. Installing an update backs up saves first.

No cache format or translator key changes are required. Existing shader, pipeline, texture and DirectStorage cache entries stay compatible, and a later preparation or prewarm run can reuse them.

## Shader preparation and prewarm

### Completion policy

- Item-level failures are warnings when usable output exists. Failed counts stay visible in the summary, Play preparation and Logs.
- Essential-mode pipeline failures stay separate from shader failures, so failed pipeline checks do not make usable shaders look failed.
- Readiness still fails when no shaders are usable, when most shaders failed, when no pipelines validate, when Complete + Core texture prewarm has no usable textures, when the summary is malformed or when preparation is cancelled.
- Cache write errors and cancelled runs still stop completion.
- A missing final summary after `PREWARM_STATE finished` is rebuilt from the completed stage lines. Complete modes take validated pipeline counts from the warm pipeline summary; Essential takes its validated Stage 2 count. Failed or skipped pipelines are never counted as validated.

### Stage protocol

- `PREWARM_STAGE_DONE 1/3` can include `unsupported=N` to separate unsupported shader skips from failures.
- `PREWARM_MODE` is parsed by the native backend so Essential, Complete and Complete + Core runs use consistent readiness checks.
- Essential Stage 2 reports its validated pipeline count. Pipeline check failures from stderr stay separate from Stage 1 shader failures.
- `PREWARM_STAGE_DONE` and `PREWARM_STATE` lines are recognised on both standard and combined process output streams.

### Scan and progress

- Shader discovery scans container files larger than 2 GiB in blocks. One-shot tools that load a whole file still keep their own size limit.
- Scan progress reports `{0} / {1} files scanned` and shows the unique shader count in Logs.
- Stage failures appear in the Logs **Failed** counter without changing the finished title when the run succeeds with usable output.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2, FMA and BMI2).
- **Minimum GPU** is **NVIDIA RTX** or **AMD Radeon RX 6000+ (RDNA 2+)**, with **8 GB or more of VRAM** on either family. NVIDIA RTX is the tested configuration.
- A Direct3D 12 GPU and driver with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 for direct descriptor indexing, and support for 32-lane waves. Hardware ray tracing requires DXR.
- Microsoft Direct3D 12 Agility SDK 1.620.2 beside the executable on Windows. Install it from **System -> Runtimes** or with `scripts/get-runtimes.ps1`.
- AMD Radeon support and Linux support are experimental. On Radeon, start with FSR and frame generation off.

## Clean-room notice and license

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of your Xbox Series titles. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under **GNU GPL v3.0**; see `LICENSE`.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

## Support and changelog

- Bugs and feature requests: [KOELSCH on GitHub](https://github.com/TheRealDimas/koelsch/issues)
- Releases: [TheRealDimas/koelsch releases](https://github.com/TheRealDimas/koelsch/releases)
- Source code: [TheRealDimas/koelsch](https://github.com/TheRealDimas/koelsch)
- Upstream project: [VODKA on GitHub](https://github.com/skuza-oss/vodka)

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.1.0...v0.1.1
