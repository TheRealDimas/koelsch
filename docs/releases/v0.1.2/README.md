# KOELSCH v0.1.2

KOELSCH v0.1.2 replaces the Windows Installer package with one NSIS setup program built through pnpm and the Tauri CLI. The runtime and launcher keep the v0.1.1 feature set and cache compatibility.

## Highlights

- **Single NSIS setup:** `KOELSCH-Setup.exe` is now the only Windows installer. The separate MSI package and bootstrapper are gone.
- **Upgrade from an older install:** In the interactive installer, Setup detects an older Windows Installer version and offers to uninstall it before installing the NSIS version. It installs per user into `%LOCALAPPDATA%\KOELSCH`. Silent installs do not remove older versions, so uninstall them first.
- **Taskbar shortcut:** Setup tries to add the installed Start Menu shortcut to the Windows taskbar on Windows 10 and early Windows 11 builds that allow installer pinning. Windows 11 24H2 and later block automatic taskbar pinning; use **Pin to taskbar** on the Start Menu shortcut if it is not already pinned.
- **Launcher taskbar visibility:** The launcher window is explicitly shown in the taskbar and can be pinned or switched normally.
- **Existing data stays in place:** Setup removes old launcher files and Start Menu folders from earlier installs and leaves user runtimes, mods, saves and settings in place.
- **Version 0.1.2 everywhere:** Manifests, lockfiles, CLI version strings and overlay badges report 0.1.2.

## Install and verify

Download these files from the v0.1.2 release:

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

## Upgrade from v0.1.1 or older

Run `KOELSCH-Setup.exe` interactively and follow the uninstall prompt if it detects an older Windows Installer installation. For a silent install, uninstall the older version first. The launcher update menu (**Check for updates**) also finds the new release. Existing settings, saves, mods, runtimes, shader replacements and extra files stay in place. Installing an update backs up saves first.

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

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.1.1...v0.1.2
