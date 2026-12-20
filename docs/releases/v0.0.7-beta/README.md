# KOELSCH v0.0.7-beta

KOELSCH v0.0.7-beta is a launcher update. It fixes cover art sizing in the library, improves the Windows Defender exclusion check for standard user accounts, makes the Compatibility Report scroll inside its card, and adds an **Expand logs** view to the Logs page.

## Highlights

- **Library cover art:** case sleeve artwork fills the full card with no gaps and no added drop shadow.
- **Windows Defender check:** standard users no longer get an unknown check state. The launcher remembers exclusions verified by the elevated fix and warns again when a folder is not covered.
- **Logs page:** **Expand logs** hides the Compatibility Report and gives the console the full page height. **Collapse logs** restores the split view.
- **Compatibility Report:** long reports scroll inside their card, and the header and buttons wrap cleanly on narrow windows.
- **No shader rebuild:** existing caches stay compatible.

## Upgrade from v0.0.6-beta

Install v0.0.7-beta over your existing folder, or extract the portable package over it. Existing settings, saves and caches stay in place. This release has no runtime behavior changes.

If you use a standard Windows account and already added Defender exclusions before this release, the PC check can show the Defender warning once. Choose **Add Windows Defender Folder Exclusion** once. The elevated fix verifies the paths and saves the record for later checks.

## Library cover art

Case sleeve artwork on the Play library shelf now uses `object-fit: cover` and has no extra drop shadow. Artwork fills the full card area without gaps.

## Windows Defender folder exclusions

Windows hides the Defender exclusion list from standard users and can return `N/A: Must be an administrator to view exclusions` instead of paths. The check now treats that response as a hidden list, not an unknown error.

- When Windows exposes the exclusion list, the check compares the live paths with the Koelsch install, cache and game folders.
- When Windows hides the list, the check reads `.defender-exclusions.json` from the KOELSCH home root.
- The elevated **Add Windows Defender Folder Exclusion** fix adds the paths, then reads the saved list with `Get-MpPreference`. It fails if Windows did not keep every exclusion.
- When the elevated fix succeeds, the launcher saves the verified paths in `.defender-exclusions.json`. It writes this file only after the fix succeeds.
- The check warns when a Koelsch folder is not covered by the saved list, such as after you change the cache or game folder.
- Third-party antivirus tools that do not expose Defender preferences still show the information state.

## Logs page

The Logs page footer has an **Expand logs** button next to **Copy** and **Clear**. It hides the Compatibility Report and gives the log console the full page height. The button then changes to **Collapse logs** to restore the report.

- The expanded state stays active when you switch tabs. It resets at the next launcher start.
- Auto-scroll still follows new log lines in the expanded view.
- Manual scroll position is kept when you expand or collapse the console.
- The button labels are translated in all supported launcher languages.

## Compatibility Report

The Compatibility Report is a scroll container, so long report content scrolls inside its card. The section header and its **Refresh** and **Copy report** buttons wrap cleanly on narrow windows. The report card is also reachable with the keyboard and shows a focus outline.

## Cache impact and runtime

None. Existing shader, pipeline, texture and DirectStorage caches stay compatible. No preparation or shader rebuild is needed. This release contains no runtime behavior changes.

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
- Install the Direct3D 12 runtime (Agility SDK 1.620.2) from **System -> Runtimes** or with `scripts/get-runtimes.ps1`; the `D3D12` component is on by default.

## Notes

This repository and its release packages contain no game files, game code, game assets, saves, caches or proprietary SDK binaries. Supply your own copy of the supported Xbox Series title. KOELSCH is an independent community project and is not affiliated with or endorsed by Microsoft or any game developer or publisher. The project is licensed under GPL-3.0; see `LICENSE`.

See `README.md` in the repository for setup and usage, and `CHANGELOG.md` for the full change history.

**Full changelog:** https://github.com/TheRealDimas/koelsch/compare/v0.0.6-beta...v0.0.7-beta
