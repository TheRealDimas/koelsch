# KOELSCH v0.0.5-beta

KOELSCH v0.0.5-beta adds a redesigned game library shelf, library root scanning, optional multi-title support with isolated saves, mods, DLC and read-only override packs, and more Intel Arc runtime wiring.

## Highlights

- **Library shelf redesign:** cover art cards with metadata, sorting and direct folder actions on the Play page.
- **Library roots:** scan parent folders for valid Xbox packages and loose game folders, with duplicate and missing-folder checks.
- **Optional multi-title support:** add title profiles with isolated saves, mods, DLC, override packs, storage and temp folders. The primary title keeps its existing paths.
- **Per-title tools:** title-scoped save import, backup, restore and folder actions, title-aware mod folders and override pack toggles.
- **Compatibility Report:** per-title checks on the Logs page for isolation, game files, runtime, saves, mods, DLC and overrides.
- **Read-only VFS overrides** and per-title data paths in the runtime.
- **Intel Arc runtime wiring:** XeSS fallback selection, XeLL low-latency pacing, IGCL ReBAR buffer-object writes, Xe wave and SIMD scheduling, and DirectStorage Xe runtime validation.

## Library shelf

The **Game copies** shelf on the Play page now uses cover art cards. Each card shows cover art, the title, the copy's shader status (Shaders ready, Partial, Needed or Not prewarmed), the last played time and an **Active** badge. Sort the shelf by **Recent** or **Name**. Use **Add Game** to add a game folder and **Scan Folder…** to add a library root. Each card has buttons to prewarm, rename, open its folder or remove it. Removing a copy only forgets it in the launcher; game files, saves, shaders and caches stay on disk.

Cover art priority:

1. Custom `cover.*` files, then `boxart.*` files, in the game folder, its `Content` subfolder or the manifest folder.
2. Manifest `Poster`, `BoxArt` or `CoverArt` metadata.
3. Manifest square logos, then `SplashScreenImage`.

`name.scale-N` and `name.targetsize-N` variants are resolved, and files under `Content` are checked along with the game folder. `BackgroundColor` from the manifest is used as the card backdrop.

## Library roots

Use **Add Library Root** in Settings → Folders or **Scan Folder…** on the Play shelf to add a parent folder such as a games drive. **Rescan** searches the roots again.

- Root scans find valid Xbox packages and loose game folders.
- Each entry records the detected manifest executable and title ID.
- Duplicates and missing folders are detected and reported.
- Removing a root removes the titles that it discovered from the library and keeps manual library entries. Game files, saves and caches stay on disk.

## Multi-title support

Multi-title support is optional and additive. The primary title (`7952987A`) is built in and keeps its existing save folder, mod paths, DLC toggles and launch layout. Its saves, storage and temp folders stay under `<data>/7952987A/`, and its extension folders (`mods`, `dlc`, `overrides`) live under `<data>/titles/7952987A/`.

Add another title profile with its eight-character hexadecimal TitleId from its `MicrosoftGame.Config`, a name, its game folder and an optional executable file name (the primary title's executable is used when the field is empty). Other titles get isolated folders under `<data>/titles/<TitleId>/`:

- `saves` - story saves for the title.
- `mods` - optional per-title native `.dll` and `.asi` files.
- `dlc` - title DLC entries.
- `overrides` - read-only override packs.
- `storage` - save-API storage for the title.
- `temp` - temporary files for the title.

The default data folder is `%LOCALAPPDATA%\larp\data` on Windows. The title registry is stored in `<data>/titles/registry.json`.

In v0.0.5, the launch environment applies the primary title's per-title mods folder, enabled DLC entries and enabled override packs. Other title profiles keep their own folders, DLC entries, override packs and Compatibility Report checks in the registry.

Title cards appear at the bottom of the **Mods** page under **Titles, DLC & Overrides**. Each card shows the game folder and executable status, save folder and story slot count, per-title mod count, DLC enabled count and override pack enabled count. Folder buttons open the saves, mods, overrides and DLC folders. Folder choices reject unsafe paths.

### Per-title mods

Each title profile has its own `mods` folder. At launch, trusted native `.dll` or `.asi` files in the primary title's `<data>/titles/7952987A/mods` folder load after the existing extra and default mod folders, so current mods load from their exact paths first. Existing native mods, extra mod folders and VISE stay unchanged for the primary title.

### Per-title DLC

Add a DLC entry with its Store ID (for example `9PN4LLBR8RCH`), a name and an optional content folder. Use **On** / **Off** to toggle an entry and **Remove** to delete it. Missing content folders show a notice.

At launch, the primary title's enabled DLC store IDs are added to `LARP_OWNED`, and its enabled content folders join the read-only `G:` override layer. The primary title's existing DLC options stay in place.

### Override layer

Create one folder per pack in a title's `overrides` folder. Each pack shows its file count and an **On** / **Off** button. Turning a pack off adds a `.disabled` suffix to the folder name; the files inside stay untouched.

At launch, enabled override packs for the primary title are passed to the runtime through `KOELSCH_VFS_DIRS` and searched before the game folder for matching `G:` files. Override packs are read-only: writes, deletes, renames and attribute changes still reach the original game files or the title data folder.

### Per-title saves

When more than one title profile exists, the **Saves** page shows a title selector. The page then shows, backs up, restores, imports and opens saves in the selected title's own saves folder. The primary title keeps its existing save folder and slot layout. Update backups also include other registered titles.

## Folder detection

The launcher accepts `MicrosoftGame.Config` at the game folder root or under `Content`. Folder choices also accept loose game executables.

## Compatibility Report

The **Logs** page shows a **Compatibility Report** for all registered titles. Each title card has checks for title isolation, game files, runtime, saves, mods, DLC and the override layer, with an overall status. Use **Refresh** to update the report and **Copy report** to copy its text.

## Runtime changes

### Read-only VFS override layer

The virtual `G:` drive checks read-only override folders first for matching files; earlier roots win. Only regular files inside an override folder are used, and links are never followed out of a pack. Writes, deletes, renames and attribute changes skip overrides and reach the original game files or the title data folder.

At launch, enabled override folders reach the runtime through `KOELSCH_VFS_DIRS`.

### Per-title data paths and mods

- Other titles use `<data>/titles/<TitleId>/storage` for save-API storage and `<data>/titles/<TitleId>/temp` for the virtual `T:` drive. The primary title keeps its existing layout.
- If the selected title ID does not match the game package, the runtime logs a notice and uses the package title ID.
- Mod search order is `LARP_MODS_DIR` when set, then the `mods` folder beside the executable, then the optional per-title folder (`KOELSCH_TITLE_MODS_DIR`). Duplicate paths are skipped, so default mods win a name collision.

### Intel Arc runtime wiring

- XeSS fallback selection.
- A standalone XeLL low-latency pacer.
- IGCL ReBAR buffer-object writes.
- Xe wave and SIMD scheduling.
- DirectStorage Xe runtime validation.

## Cache impact

Existing caches stay compatible. Changed Xe wave-size hints may rebuild affected compute shaders once.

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

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.4-beta...v0.0.5-beta
