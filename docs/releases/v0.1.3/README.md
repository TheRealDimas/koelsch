# KOELSCH v0.1.3

KOELSCH v0.1.3 is a maintenance release for shader discovery on large game folders. It keeps the v0.1.2 runtime and launcher feature set and cache compatibility.

## Highlights

- **Full shader discovery on large game folders:** Shader preparation now skips texture dictionaries and oversized non-shader archives. It probes oversized archives for shader markers before skipping them, so shader data near the start is still found. Shader-named archives scan first at any size.
- **Faster preparation start:** Prewarm no longer reads hundreds of gigabytes of world, audio and texture data before it reports shader progress. The full shader count appears early in scanning.
- **Version 0.1.3 everywhere:** Manifests, lockfiles, CLI version strings and overlay badges report 0.1.3.

## Install and verify

Download these files from the v0.1.3 release:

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

## Upgrade from v0.1.2 or older

Run `KOELSCH-Setup.exe` and follow the uninstall prompt if Setup detects an older Windows Installer installation. For a silent install, uninstall the older version first. The launcher update menu (**Check for updates**) also finds the new release. Existing settings, saves, mods, runtimes, shader replacements and extra files stay in place. Installing an update backs up saves first.

No cache format or translator key changes are required. Existing shader, pipeline, texture and DirectStorage cache entries stay compatible, and a later preparation or prewarm run can reuse them.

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

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.1.2...v0.1.3
