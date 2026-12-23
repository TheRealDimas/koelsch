# KOELSCH v0.1.6

KOELSCH v0.1.6 removes the KOELSCH-added NVIDIA RTX options and their runtime packages, rebuilds the shader translator and replacement shader pack from VODKA v0.9.1, and keeps the rest of the v0.1.5 launcher and runtime feature set. AMD, Intel, DLSS, Ray Reconstruction, Reflex, Frame Warp and Neural Rendering support stay.

## Highlights

- **NVIDIA RTX options removed:** Removed the KOELSCH-added NVIDIA RTX switches and runtime hooks for NTC, RTX IO, ReBAR heap tuning, GPU Work Graphs, RTX Mega Geometry, OMM/DMM, SER, direct queue and PSO cache, driver settings auto-tuning, fast clear and depth bounds, async queue priority, virtual memory aliasing, VRS Tier 2, Aftermath diagnostics and DeepDVC.
- **Shader translation rebuilt:** Ported the VODKA v0.9.1 shader translator, all 25,904 per-program rules and five profiles, the rebuilt 185-file replacement shader pack with the new road pixel program and wide lighting tiles, the translation command options and manifest digests. KOELSCH shader customizations, sampler bias controls and cube-array descriptor support stay. Raw reflections stay unavailable.
- **Upstream runtime code:** Replaced the command queue and Aftermath runtime modules with the upstream VODKA v0.9.1 source and deleted the KOELSCH-only NVIDIA helper modules.
- **Launcher cleanup:** Removed the NVIDIA RTX settings tab, its F10 page, its launch options, and the NTC, RTX IO, Aftermath and NVAPI runtime packages. The NVIDIA shader cache profile check stays. Docs and scripts are updated for the removed options.
- **Version 0.1.6 everywhere:** Manifests, lockfiles, CLI version strings and overlay badges report 0.1.6.

## Install and verify

Download these files from the v0.1.6 release:

- `KOELSCH-Setup.exe` - per-user Windows NSIS installer.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for the installer, the portable package and the core runtime.

Compare each file with `SHA256SUMS.txt` before use, for example:

```powershell
Get-FileHash -Algorithm SHA256 .\KOELSCH-Setup.exe
Get-FileHash -Algorithm SHA256 .\koelsch-win64.zip
```

For a portable installation, extract `koelsch-win64.zip` to a writable folder outside your game folder.

## Upgrade from v0.1.5 or older

Run `KOELSCH-Setup.exe` and follow the uninstall prompt if Setup detects an older Windows Installer installation. For a silent install, uninstall the older version first. The launcher update menu (**Check for updates**) also finds the new release. Existing settings, saves, mods, runtimes, shader replacements and extra files stay in place. Installing an update backs up saves first.

The shader translator and replacement shader pack changed. The first start or shader preparation retranslates shaders and may rebuild affected pipelines once. Existing texture and DirectStorage caches stay compatible.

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

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.1.5...v0.1.6
