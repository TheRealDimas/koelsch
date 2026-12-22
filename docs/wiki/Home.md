# KOELSCH Wiki

**KOELSCH is a general-purpose Xbox Series S / X compatibility layer for Windows x64, not a single-game port.** It runs Xbox Series titles from copies you supply and is independent of any game developer, publisher or platform holder.

KOELSCH is a standalone fork of [VODKA](https://github.com/skuza-oss/vodka) built on the `larp` runtime. On top of the VODKA runtime it adds console and handheld profiles, graphics presets, upscaling and frame generation controls, NVIDIA RTX, AMD Radeon and Intel Arc tuning, AMD Ryzen and Intel Core CPU scheduling, an Auto-Optimizer, a built-in frame-time benchmark, native keyboard and mouse support, HDR and camera controls, a multi-title library, photo-mode export, mods, save management and a Kölsch-themed launcher.

## How KOELSCH works

- **Graphics and shader translation (D3D12X to PC D3D12):** translates Xbox Series Direct3D 12 extensions, RDNA2 shader bytecode, enhanced barriers and unified-memory allocations into standard Windows D3D12 and DXIL pipelines.
- **Multi-vendor hardware acceleration:** runtime hooks and driver-level tuning for NVIDIA RTX, AMD Radeon and Intel Arc GPUs, plus Ryzen and Intel Core hybrid CPU scheduling and Handheld Optimization Mode.
- **Prewarming and diagnostics:** dynamic shader, 100,000+ pipeline state object (PSO) and detailed texture prewarm engine, a hardware-aware Auto-Optimizer, and frame-time benchmarking.

## Requirements at a glance

- Windows 10 or 11 x64 and an x86-64-v3 CPU with AVX2.
- NVIDIA RTX or AMD Radeon RX 6000+ (RDNA 2+) GPU with 8 GB or more VRAM. NVIDIA RTX is the tested configuration. AMD Radeon support is experimental.
- Direct3D 12 with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 and 32-lane waves. Hardware ray tracing needs DXR.
- Your own legally obtained copy of a supported Xbox Series title.

See [Installation](Installation) for the full checklist and download steps.

## Wiki pages

### Using KOELSCH

| Page | What it covers |
| --- | --- |
| [Installation](Installation) | Requirements, Windows installer and portable ZIP, first start, runtimes, upgrade notes |
| [Launcher Guide](Launcher-Guide) | Play, Settings, Saves, Mods, System and Logs pages, profiles, library, updates |
| [Graphics and Performance](Graphics-and-Performance) | Profiles, upscaling, frame generation, vendor tabs, Auto-Optimizer, benchmark, shader preparation and prewarm |
| [Controls and Camera](Controls-and-Camera) | Keyboard and mouse, controllers, hotkeys, F10 editor, camera, post-processing, photo mode |
| [Mods and Saves](Mods-and-Saves) | Native mods, VISE, save backups, restore and import, multi-title isolation |
| [Configuration and Environment](Configuration-and-Environment) | Data and cache paths, portable mode, settings, environment variables |
| [Command Line](Command-Line) | `koelsch.exe` subcommands, runtime downloader and helper scripts |
| [Linux (Experimental)](Linux) | Proton, Wine, vkd3d-proton setup, paths and builds |
| [Troubleshooting](Troubleshooting) | Common failures, diagnostics, logs and how to report a bug |

### Development

| Page | What it covers |
| --- | --- |
| [Building from Source](Building-from-Source) | Toolchain, checks, release packaging |
| [Architecture](Architecture) | Repository layout, crates, runtime flow, where a change belongs |
| [Contributing](Contributing) | Reports, pull requests, verification, AI disclosure |

## Project and support

- Source code and releases: [TheRealDimas/koelsch](https://github.com/TheRealDimas/koelsch)
- Bugs and feature requests: [KOELSCH issues](https://github.com/TheRealDimas/koelsch/issues)
- Upstream project: [VODKA](https://github.com/skuza-oss/vodka)
- Full feature list and credits: [README](https://github.com/TheRealDimas/koelsch/blob/main/README.md)
- Development guides: [docs/development](https://github.com/TheRealDimas/koelsch/tree/main/docs/development)

## Legal and clean-room notice

- KOELSCH contains no game files, executables, assets, decryption keys, saves or proprietary vendor SDK binaries.
- Users must supply their own legally obtained copies of Xbox Series titles.
- KOELSCH is an independent community project and is not affiliated with, endorsed by, or connected to Microsoft or any game developer or publisher.
- KOELSCH is licensed under the GNU General Public License v3.0 (GPL-3.0).
