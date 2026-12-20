# KOELSCH v0.0.3-beta

KOELSCH v0.0.3-beta adds the detailed texture prewarm pipeline for the supported Xbox Series title and fixes beta rollback. It builds on v0.0.2-beta and keeps existing shader and pipeline caches.

## Highlights

- **Complete + Core Textures prewarm (Zero Pop-In):** a new prewarm level adds the two-tier detailed texture pipeline to the Complete shader and pipeline set.
- **Live Stage 3 progress:** the Prewarm card shows per-category progress for Roads & World, Vehicles, NPCs & Characters, Interiors & Buildings and Water & FX.
- **Cache maintenance:** **Clear / Rebuild Texture & Shader Cache** in the System page removes generated caches, clears prewarm results and starts a fresh prewarm.
- **Beta rollback:** the rollback list now shows published beta releases such as `v0.0.1-beta` and `v0.0.2-beta`.
- **Standalone core download:** `koelsch.exe` is now part of the release files and `SHA256SUMS.txt`.

## Detailed texture prewarm

### Prewarm levels

- **Essential** prepares compute, cull and previously used graphics shaders and pipelines.
- **Complete** prepares all shaders and all 100,000+ dynamic PSOs from the recorded pipeline manifest.
- **Complete + Core Textures (Zero Pop-In)** adds the two-tier detailed texture pipeline for NPCs and characters, building interiors, water normals, caustics, foam and reflections, fine building and prop details, roads, vehicles and foliage.

The Prewarm card shows three phases with exact counters, rate, an ETA and a green **Ready** badge on completion: `Stage 1/3: Shaders`, `Stage 2/3: Pipelines (100k+)` and `Stage 3/3: Detailed Textures`. Stage 3 lists live rows for **Roads & World**, **Vehicles**, **NPCs & Characters**, **Interiors & Buildings** and **Water & FX**, each with its processed count, disk cache size and a green `● Ready` badge when that category is complete. Auxiliary containers are skipped cleanly and are not counted as failures. Finished shaders, pipelines and manifests stay in the cache, so a later run resumes where it stopped.

Choose **Gentle**, **Quiet** or **Fast** to set the worker limit. Results are saved per copy, and **Prewarm automatically** queues copies that need work when the launcher starts.

Complete and Complete + Core Textures need a pipeline manifest recorded by one Play session. In the launcher they fall back to Essential when no manifest exists yet.

On the command line, use `koelsch warm --level essential`, `--level complete` or `--level complete-core` (`complete+core` and `zero-pop-in` are aliases; `--known` remains an alias for Essential).

### How the detailed texture pipeline works

The **offline SSD pass** reads the DirectStorage request catalog (`cache/dstorage/requests-v1.tsv`, written while the game runs) and optional descriptors in `cache/textures/detailed-textures-source-v1.json`. It pre-decodes console BCPack and Zlib blocks into GPU-ready BC7 or native block cache entries in `cache/textures/detailed-textures-cache.bin` and writes `cache/textures/detailed-textures-manifest.bin` with each block's offset, checksum, codec, category and residency priority. GDeflate and NTC payloads declared in the source descriptors pass through unchanged; KOELSCH contains no GDeflate or NTC encoder. The offline pass has no VRAM limit and processes all found blocks. Corrupt or unsupported blocks are counted as failures.

The **startup residency pass** queries the live DXGI local budget and caps combined Core + Detailed prewarmed VRAM at 42% of available VRAM, inside the 40%–45% guardrail (about 3.4 GB on an 8 GB card, 5–7 GB on 12–16 GB cards and 10 GB on 24 GB+ cards). The rest stays free for gameplay streaming. Highest-priority textures (NPCs, water, shared interior materials and building detail maps) are selected first within per-category caps and verified from the disk cache by offset, length and CRC. Legacy entries from `cache/textures/core-textures-v1.json` count against the same cap. Secondary interior and district detail blocks are staged in system RAM only when free physical RAM is above 12 GiB, capped at the VRAM pool, a quarter of free RAM and 4 GiB. On Windows their pages are locked with `VirtualLock` when the working-set quota allows.

### Clear or rebuild

**System → Cache → Clear / Rebuild Texture & Shader Cache** removes the generated `shaders`, `pipelines`, `textures`, `dstorage` and `images` cache folders, recreates them empty, clears prewarm results for every library copy and starts a fresh prewarm. Because the pipeline manifest is removed with the cache, the first rebuild falls back to Essential until a Play session records a new pipeline manifest. Unrelated files in the cache folder are kept.

## Launcher fixes and changes

- **Beta rollback:** **Other versions** now includes published beta tags such as `v0.0.1-beta` and `v0.0.2-beta`. Beta tags are accepted for update checks, rollback selection and launcher and runtime pair verification.
- **Downloads:** the standalone `koelsch.exe` is included in the release files and in `SHA256SUMS.txt`.

## Runtime and shaders

- Updated the volumetric froxel light-march and related shader replacements.
- Updated lighting tuning, texture streaming controls and pipeline cache handling.

## Cache impact

Cache formats stay compatible. Affected lighting and changed replacement shader pipelines rebuild once. The detailed texture cache is new and optional.

## Downloads

- `KOELSCH-Setup.exe` - per-user Windows installer.
- `koelsch-win64.zip` - portable Windows package.
- `koelsch.exe` - standalone KOELSCH core runtime.
- `SHA256SUMS.txt` - SHA-256 hashes for the release files.

Compare the hashes in `SHA256SUMS.txt` with the downloaded files before use, for example with `Get-FileHash -Algorithm SHA256`. Extract the portable package to a writable folder outside your game folder.

## Requirements

- Windows 10 or 11 x64 with an x86-64-v3 CPU (AVX2).
- A Direct3D 12 GPU with enhanced barriers, Shader Model 6.6, Resource Binding Tier 3 and 32-lane waves, plus 8 GB or more VRAM. Hardware ray tracing needs DXR.
- NVIDIA RTX is the tested configuration. AMD Radeon RX 6000+ (RDNA 2+) and Linux support are experimental. On Radeon, start with FSR and frame generation off.
- Install the Direct3D 12 runtime (Agility SDK 1.620.2) from **System → Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.

## Notes

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of the supported Xbox Series title. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under GPL-3.0; see `LICENSE`.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.2-beta...v0.0.3-beta
