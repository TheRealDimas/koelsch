# KOELSCH v0.1.4

KOELSCH v0.1.4 adds adaptive frame pacing, a mapped placement switch in F10 and the launcher, a graphics adapter picker and DirectStorage cache segments. It also removes the texture prewarm VRAM percentage cap and System RAM staging. It keeps the rest of the v0.1.3 feature set and cache compatibility.

## Highlights

- **Adaptive frame pacing:** The blocking flip learns spare frame time and holds frames only after the median gap exceeds the title interval. It pauses during generated frames and does not count its hold as a native cap wait for Reflex. The Frame rate setting adds **120** and **Unlimited**.
- **Mapped placement switch:** **Mapped placement** in F10 and the launcher's **Quality & World** section controls whether hot read-only buffer copies move into CPU-mapped VRAM. It applies at the next start. `LARP_PLACE_MOVE` sets the default, and an explicit F10 or file choice overrides it.
- **NVIDIA RTX switches:** An explicit F10 or `settings.ini` choice now overrides the matching `LARP_*` variable, while the variable sets the default. **Aftermath diagnostics** can be enabled from F10 or the launcher.
- **Graphics adapter picker:** System lists the available adapters when more than one exists. The selected adapter is passed to the runtime as `LARP_GPU_ID` for Play and shader preparation, and Automatic selection prefers a discrete GPU.
- **Texture prewarm without percentage caps:** Detailed textures are selected up to the available VRAM within per-category shares. The 8 GB priority rules, 12 GB+ Mip 0 locks and LRU pause remain. The Auto-Optimizer no longer applies a VRAM cap.
- **DirectStorage cache segments:** Plain-zlib results can use numbered segment pairs with LRU rotation and a cache-volume headroom guard. The existing BCPack cache stays compatible.
- **Faster launcher tasks:** Hardware probes are cached for 30 seconds, PC Setup reads registry values through the Windows API, folder actions skip full scans, and stopping a running game asks the title to close before a forced stop.
- **Version 0.1.4 everywhere:** Manifests, lockfiles, CLI version strings and overlay badges report 0.1.4.

## Install and verify

Download these files from the v0.1.4 release:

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

## Upgrade from v0.1.3 or older

Run `KOELSCH-Setup.exe` and follow the uninstall prompt if Setup detects an older Windows Installer installation. For a silent install, uninstall the older version first. The launcher update menu (**Check for updates**) also finds the new release. Existing settings, saves, mods, runtimes, shader replacements and extra files stay in place. Installing an update backs up saves first.

No shader translator or pipeline key changes are required. Existing shader, pipeline, texture and BCPack DirectStorage cache entries stay compatible, and a later preparation or prewarm run can reuse them. Plain-zlib DirectStorage segments are optional new files beside the base cache.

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

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.1.3...v0.1.4
