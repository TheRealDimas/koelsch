# KOELSCH v0.0.7-beta

KOELSCH v0.0.7-beta fixes launcher cover art, Windows Defender exclusion checks for standard users and the Compatibility Report layout. It also adds an expanded view for the Logs page.

## Highlights

- **Library cover art:** box art fills the full sleeve card and keeps its colors without an added drop shadow.
- **Windows Defender check:** remember exclusions verified by the elevated fix when Windows hides the list from standard users.
- **Logs page:** expand the log console to full page height and hide the Compatibility Report with one button.
- **Compatibility Report:** long reports scroll inside their card and header buttons stay readable on narrow windows.

## Library cover art

Case sleeve artwork on the Play library shelf now uses `object-fit: cover` and has no extra drop shadow. Artwork fills the full card area without gaps.

## Windows Defender folder exclusions

Windows hides the Defender exclusion list from standard users and can return `N/A: Must be an administrator to view exclusions` instead of paths. The check now treats that response as a hidden list, not an unknown error.

- The elevated **Add Windows Defender Folder Exclusion** fix reads the saved list after it adds the paths. It fails if Windows did not keep every exclusion.
- When the elevated fix succeeds, the launcher saves the verified paths in `.defender-exclusions.json` under the KOELSCH home root.
- The check reads this record only while Windows hides the list. A new folder that is not in the record still shows a warning.
- Third-party antivirus tools that do not expose Defender preferences still show the information state.

## Logs page

The Logs page footer has an **Expand logs** button. It hides the Compatibility Report and gives the log console the full page height. The button changes to **Collapse logs** to restore the report. The expanded state stays active when you switch tabs, auto-scroll still follows new lines, and manual scroll position is kept. The button labels are translated in all 13 launcher languages.

## Compatibility Report

The Compatibility Report is a scroll container, so long report content scrolls inside its card. The section header and its **Refresh** and **Copy report** buttons wrap cleanly on narrow windows. The report card is also reachable with the keyboard.

## Cache impact

None. Existing shader, pipeline, texture and DirectStorage caches stay compatible. No preparation or shader rebuild is needed.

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
