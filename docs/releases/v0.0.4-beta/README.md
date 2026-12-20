# KOELSCH v0.0.4-beta

KOELSCH v0.0.4-beta adds the hardware-aware Auto-Optimizer, an Intel Arc settings tab with Arc runtime hooks, and CPU and memory optimizations for the runtime and launcher.

## Highlights

- **Auto-Optimizer:** Low-End, Mid-End and High-End plans plus Auto detection on the Play and System pages. Plans set vendor-aware upscaling, frame generation, textures, memory and quality options, with Undo and custom profile support.
- **Intel Arc support:** a new **Intel Arc** settings tab, Arc hardware detection, IGCL and Resizable BAR checks, and an optional IGCL and D3D12 Extensions runtime.
- **CPU and memory optimizations:** faster release builds, CPU topology detection and pinning, Windows power and scheduling changes, cache residency and AVX-512 audio paths.
- **PC Setup:** a one-click Windows Defender folder exclusion helper for the KOELSCH install, cache and game folders.
- **CPU-aware defaults:** the launcher detects AMD Zen, 3D V-Cache, AVX-512 and Intel hybrid CPUs, then enables the matching CPU optimizations on first run.

## Auto-Optimizer

The **Auto-Optimize & Profiles** card appears on the Play and System pages. It reads your detected hardware and offers **Low-End**, **Mid-End** and **High-End** plans, with an Auto recommendation based on VRAM, physical cores, system RAM, game-drive type, GPU vendor and, on Intel Arc, the card model and Resizable BAR state.

Choose a tier and select **Apply Optimal Settings**. **Undo** restores the values from before the plan.

- **Low-End:** Series S look with vendor upscaling and 2x frame generation, vendor memory aliasing, Balanced texture streaming, a 35% VRAM prewarm cap and RAM texture staging off. On Intel Arc: XeSS upscaling, 2x frame generation, XeLL, IGCL Resizable BAR tuning and the same prewarm cap and staging defaults.
- **Mid-End:** Series X look with the Balanced preset, Quality upscaling, NVIDIA Reflex or AMD Anti-Lag 2, SER or AGS Wave64, RTX IO or DirectStorage, Fast / SSD texture streaming and a 40% VRAM prewarm cap. On Intel Arc: XeSS upscaling, XeSS Multi-Frame Generation, XeLL, IGCL Resizable BAR optimization, Fast / SSD texture streaming and a 40% VRAM prewarm cap.
- **High-End:** PS5 Pro detail with Ray Reconstruction or the FidelityFX Ray Denoiser, RTX Mega Geometry, OMM/DMM and Work Graphs, High lighting, Ultra texture streaming and RAM texture staging when more than 16 GB is free. On Intel Arc: XeSS upscaling, 4x Multi-Frame Generation, XeLL, IGCL Resizable BAR heap tuning, hardware VRS Tier 2, DirectStorage Xe decompression, High lighting, Ultra texture streaming and RAM staging when more than 16 GB is free.

The card also shows a hardware readout and a safety meter, and lets you set the prewarm VRAM cap (30%, 35%, 40%, 45% or Auto) and RAM texture staging (Auto, On or Off). On Intel Arc with Resizable BAR off, it shows a warning.

Edit any managed setting to turn the applied plan into **Custom**. Custom values are saved and are not overwritten on restart. The card can save, rename, duplicate, import and export custom profiles.

## Intel Arc support

The new **Intel Arc** settings tab has seven switches:

- **Intel XeSS AI Upscaling (XMX)** - uses Arc XMX matrix cores to reconstruct sharp high-resolution frames from lower internal resolutions.
- **Intel XeSS Multi-Frame Generation (2×–4×)** - generates up to 3 extra frames per rendered frame on Arc GPUs.
- **Intel Xe Low Latency (XeLL)** - synchronizes CPU input polling with GPU rendering to cut controller and mouse lag.
- **IGCL Driver & ReBAR Heap Optimization** - maps unified console memory straight into Arc VRAM through Resizable BAR and warns if ReBAR is off.
- **Xe-Core Wave & SIMD Shader Scheduling** - tunes translated Xbox shaders for Intel Xe SIMD lanes to prevent register spills and stutters.
- **Arc Hardware VRS Tier 2 & ExecuteIndirect** - uses hardware variable-rate shading and GPU indirect draw dispatch to raise FPS in dense scenes.
- **DirectStorage GPU Decompression (Xe Compute)** - decompresses game assets on Arc compute units to reduce texture pop-in during fast driving.

For Intel Arc systems, the launcher opens the **Intel Arc** tab first until you choose another tab.

Hardware detection reports Arc Alchemist and Battlemage cards, the IGCL driver version and the Resizable Bar state. The runtime loads Intel's `ControlLib.dll` dynamically, so it still starts on PCs without an Intel driver. The Arc PSO cache identity includes the Arc architecture, device ID, DXGI driver version and IGCL driver version, so Intel pipeline caches do not collide with NVIDIA, AMD or other Arc devices and drivers. An F11 alert warns when Arc Resizable BAR is off.

System → Runtimes includes these Intel Arc packages, each checked with SHA-256:

- **Intel XeSS 3 SDK (AI Upscaling, Multi-Frame Gen & XeLL)** installs `libxess.dll`, `libxess_fg.dll` and `libxell.dll`.
- **Intel Graphics Control Library (IGCL) & D3D12 Extensions** verifies the Intel driver's `ControlLib.dll` in `System32` and installs Agility `D3D12/D3D12Core.dll`. It does not copy or redistribute Intel driver files.

`scripts/get-runtimes.ps1` accepts `IGCL` in `-Components` for the IGCL and D3D12 package.

## CPU and memory optimizations

- **Release builds:** the runtime and launcher use x86-64-v3 with AVX2, FMA and BMI2, plus fat LTO, one codegen unit, `opt-level = 3`, `panic = "abort"` and stripped binaries. External `.pdb` files stay in `dist/symbols` for crash diagnostics and are not in the release ZIP. mimalloc remains the global Rust allocator.
- **CPU detection and pinning:** detect AMD Zen generations, 3D V-Cache, AVX-512/VNNI and Intel hybrid P/E-core CPUs. Keep title, audio and D3D12 submission threads on high-frequency P-cores or the 3D V-Cache CCD. Move background texture, shader preparation and cache-writer threads to secondary or E-cores.
- **Windows power and scheduling:** disable EcoQoS throttling and request the 1 ms timer while in-game, then restore the previous OS settings on exit. MMCSS `Games` and `Pro Audio` priorities apply automatically while the CPU boost and timer lock is enabled, and environment overrides are kept.
- **Lower per-frame overhead:** Present and barrier bracketing use inline `SmallVec` storage instead of per-call heap vectors. Constant-buffer scratch chunks stay 64 KiB aligned.
- **Cache residency:** with at least 16 GiB RAM installed and 8 GiB free, keep up to 256 MiB of shader and pipeline cache files mapped, touched and locked in the working set. This is best effort and capped at 128 MiB per file.
- **Audio:** AVX-512 DSP and XMA paths with scalar fallback, CPU-aware audio and background thread placement, and automatic thread power-throttling opt-outs.
- **Overlay:** F9 and F10 refresh live limiter data while the overlay is open, and explicit F10 queue-priority choices override the launcher default.

## Launcher changes

- **CPU settings:** Settings → Advanced adds toggles for **AMD Ryzen X3D / CCD Core Pinning**, **AMD Zen 4/5 AVX-512 Acceleration**, **Intel Hybrid P-Core / E-Core Isolation** and **CPU Boost & Low-Latency Timer Lock**. After the first hardware check, KOELSCH enables the matching CPU defaults automatically: X3D pinning on AMD Zen 3 and newer, AVX-512 on AMD CPUs that support it, hybrid isolation on Intel hybrid CPUs, and the boost and timer lock.
- **PC Setup:** a new Windows Defender folder exclusion check and **Add Windows Defender Folder Exclusion** fix for the KOELSCH install, cache and game folders. The fix asks for administrator approval once (UAC).
- **System and diagnostics:** the System page and diagnostics show the GPU architecture, video memory, driver, CPU thread count and OS. The Auto-Optimizer card adds a hardware summary with the detected tier, physical cores, RAM, drive types, Resizable BAR or Smart Access Memory state and DirectX Raytracing tier.
- **Runtimes:** Intel Arc runtimes install from System → Runtimes with SHA-256 verification.

## Cache impact

Existing shader and pipeline cache formats stay compatible. Changed translation outputs and the selected CPU/GPU feature set may rebuild affected pipelines once.

## Downloads

- `KOELSCH-Setup.exe` - per-user Windows installer.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for the release files.

Compare the hashes in `SHA256SUMS.txt` with the downloaded files before use, for example with `Get-FileHash -Algorithm SHA256`. Extract the portable package to a writable folder outside your game folder.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2, FMA and BMI2).
- A Direct3D 12 GPU with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 and 32-lane waves, plus 8 GB or more VRAM. Hardware ray tracing needs DXR.
- NVIDIA RTX is the tested configuration. AMD Radeon RX 6000+ (RDNA 2+) and Linux support are experimental. On Radeon, start with FSR and frame generation off.
- Install the Direct3D 12 runtime (Agility SDK 1.620.2) from **System → Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.

## Notes

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of the supported Xbox Series title. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under GPL-3.0; see `LICENSE`.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.3-beta...v0.0.4-beta
