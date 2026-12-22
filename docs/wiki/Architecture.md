# Architecture

KOELSCH is a clean-room translation and runtime environment. It runs an Xbox Series title's x86-64 image natively in its own process, implements the console system API surface the title imports, and translates console graphics and shader workloads onto Windows Direct3D 12. The `larp` runtime is the core; the Tauri launcher is the user interface.

For the change-routing guide, see [Where a KOELSCH change belongs](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/architecture.md).

## Repository layout

| Path | Role |
| --- | --- |
| `apps/larp` | Command-line front end and runtime binary `koelsch.exe`: `run`, `config`, `prepare-shaders`, `warm`, inspection and translation commands |
| `crates/` | Runtime libraries (workspace members) |
| `launcher/` | Tauri desktop launcher: web UI in `launcher/src`, Rust backend in `launcher/src-tauri` |
| `shaders/replace` | Hand-written or translation-derived HLSL replacement shaders and interface declarations |
| `shaders/disabled` | Retired replacements that are not built or shipped |
| `linux/` | Linux scripts: setup, run, cross-build, package and tests |
| `scripts/` | Checks, release packaging, runtime downloader, benchmark and visual comparison tools, regression index, evidence helpers |
| `docs/` | Development guides, release notes, replay and frame-warp documents, and this wiki source |
| `evals/` | Offline agent workflow checks |
| `third-party/` | Bundled third-party sources with their licenses |

The workspace uses Rust 2024 edition, minimum Rust 1.88, and license `GPL-3.0-only`.

## Runtime crates

| Crate | Description |
| --- | --- |
| `larp-core` | Shared plumbing: paths, the guard that keeps game data out of the source tree, logging |
| `larp-pe` | Read-only analysis of PE32+ images and COFF import libraries |
| `larp-loader` | Runs an Xbox title's original x86-64 image natively inside the process |
| `larp-hle` | Implementation of the Xbox system API surface the title imports (high-level emulation) |
| `larp-gpu` | D3D12.X command streams and GPU memory, translated onto host D3D12: host submission, recording, descriptors, pipelines, paging, card memory, ray tracing, upscaling, frame generation |
| `larp-shader` | Xbox shader containers (DXBC/DXIL plus precompiled GFX10) to host shaders: RDNA2 translation, DXIL emit and optimization |
| `larp-formats` | Platform-level data formats: texture layouts, compressed textures (BCPack, textures), audio codecs (XMA), titles and CPU data |
| `larp-pipeline` | Offline conversion of user-supplied game data into host formats with a content-addressed cache |
| `larp-game` | Title-specific pieces: containers, build identities, settings, prompts, hooks, patches |
| `larp-overlay` | The in-game overlays' look: theme, text, drawing, panels and hit testing. No D3D12 or Windows dependency |
| `larp-ultrawide` | Built-in ultrawide and any-resolution support (VI-Ultrawide) |
| `larp-deflate` | Bundled libdeflate whole-buffer zlib decompression for storage emulation |
| `larp-opus` | Bundled reference Opus decoder for the console's audio decoder |
| `larp-tracy` | Tracy profiler instrumentation; inactive without the `tracy` feature and listens on localhost only |

## Launcher and UI

- `launcher/src` is the web front end. It is built into `launcher/dist` and embedded into the Tauri executable.
- `launcher/src-tauri/src` is the Tauri backend: process launch and environment assembly (`process.rs`), updater and history, profiles and config validation, shortcuts, saves, prewarm, platform-specific code for Windows and Linux.
- `launcher/src-tauri/SAVES.md`, `QUICK-PLAY.md` and `LINUX.md` document save recovery, quick-play and installation locks, and the Linux launcher backend.
- The in-game overlay and F10 menu use `larp-overlay` for drawing and `larp-game` settings for persistence.

## Runtime flow

1. **Launch:** the launcher (or `koelsch.exe run`) assembles child arguments and environment. On Windows, native mods and ultrawide setup load before the title is mapped. On Linux, `linux/run.sh` starts the Windows executable under Proton or Wine.
2. **Configuration:** `larp-core` loads paths from `KOELSCH_HOME`, `LARP_DATA_DIR`, `LARP_CACHE_DIR` and `LARP_GAME_DIR`, and rejects paths inside the source tree.
3. **Image loading:** `larp-pe` analyses the title executable and its imports. `larp-loader` maps the x86-64 image and binds imports to host implementations or pass-through.
4. **API emulation:** `larp-hle` implements console kernel, user, storage, networking, audio and input services, including GameInput keyboard, mouse and controller handling.
5. **Graphics translation:** the title's D3D12.X command streams enter `larp-gpu`, which records draws and dispatches, resolves descriptors and barriers, pages textures, manages card memory and submits host D3D12 work on the graphics and copy queues. Optional paths cover ray tracing, DLSS, FSR, XeSS, frame generation, Reflex, Frame Warp and vendor extensions.
6. **Shader translation:** `larp-shader` unwraps console shader containers and translates RDNA2 shaders to DXIL. Replacement shaders in `shader-replace` override specific programs when present. Translation results go into the disk shader cache.
7. **Pipelines and caches:** compiled pipeline blobs, warm manifests and detailed texture caches live under the cache directory. They are keyed by shader source, settings, replacements, adapter and driver compatibility. See [Shader preparation and cache reuse](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/shader-cache.md).
8. **Overlay and settings:** the overlay draws the F9 performance panel, F10 settings menu and on-screen prompts, and saves settings to `settings.ini`.

## Where a change belongs

| Concern | Start here | Check alongside it |
| --- | --- | --- |
| Launch and configuration | `launcher/src` and `launcher/src-tauri/src` | Child arguments and environment in `process.rs`, standalone CLI in `apps/larp/src`, persisted defaults and every translation |
| Game startup | `apps/larp/src` and `crates/larp-loader/src` | Supported image checks, patch refusal and normal teardown |
| Controls | `crates/larp-hle/src/modules/gameinput.rs` and its `mnk` module | Prompt inversion in `crates/larp-game/src/prompts.rs`, seat and layout, held input, focus changes, physical controllers |
| Settings and F10 | `crates/larp-game/src/settings.rs` | Launcher defaults, serialization, live versus restart-only changes |
| Storage and saves | `crates/larp-hle/src/modules` | Provider discovery, async completion, shutdown, launcher import and recovery |
| Rendering | `crates/larp-gpu/src/host.rs` and `crates/larp-gpu/src/draw.rs` | Queue ordering, descriptors, residency, fence completion, optional paths and device removal |
| Translation and replacements | `crates/larp-shader/src` and `shaders/replace` | Offline and live pipelines, adapter selection, wave width, manifest and packaging |

Follow a value through the caller, conversion, consumer and fallback. A setting that appears in the launcher can still be overridden by the child environment. A displayed key can differ from a routed virtual button. A warm shader translation can still require driver work.

## Development references

- [Architecture map](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/architecture.md)
- [Verification](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/testing.md)
- [Measuring a performance change](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/performance.md)
- [Shader preparation and cache reuse](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/shader-cache.md)
- [Finding regression tests by changed file](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/regressions.md)
- [Hardware and ignored runtime checks](https://github.com/TheRealDimas/koelsch/blob/main/docs/development/hardware-checks.md)
- [Engineering lessons](https://github.com/TheRealDimas/koelsch/blob/main/docs/engineering/lessons.md)
- [Replacement shaders](https://github.com/TheRealDimas/koelsch/blob/main/shaders/replace/README.md)
