# Launcher Guide

`koelsch-launcher.exe` is the Tauri desktop launcher. Keep it beside `koelsch.exe`. It opens on **Play** and has six pages: **Play**, **Settings**, **Saves**, **Mods**, **System** and **Logs**.

If the launcher reports a missing Microsoft Edge WebView2 Runtime, install or repair the Evergreen Runtime and reopen the launcher. The `koelsch.exe` command line works without WebView2.

## Play page

The Play page is the main dashboard. It contains:

- **First-run setup checklist:** choose the game folder (or executable on Linux), which the launcher can auto-detect; the KOELSCH core; optional save import from detected installs; optional shader preparation; Linux runner setup; optional PC recommendations. Optional steps can be skipped or reviewed later. Play unlocks as soon as the required paths are valid.
- **Game copies library:** add, select, sort (Recent or Name), rename and remove unlimited game folders and library roots. Each copy remembers its folder, library console profile (Series S or Series X) and last-played time. The green translucent Xbox Series disc case shelf reads box art from `MicrosoftGame.Config` and falls back to a translucent disc-hub card. There is no fixed executable-name lock, and removing a copy only forgets it in the launcher.
- **Console profiles and presets:** **Series S**, **Series X**, **PS5 Pro** and **Handheld**, plus graphics presets **Max FPS**, **Performance**, **Balanced** and **Quality**. Changing a profile applies its full settings set; **Undo** restores the previous values. See [Graphics and Performance](Graphics-and-Performance).
- **Handheld Optimization Mode:** scales the launcher for 7–8 inch high-DPI screens, enables controller navigation and applies a low-power game preset. It shows a live pill with battery %, charging state, APU watts, temperature and unified VRAM use, and detects handheld hardware automatically. Profiles: **Balanced** (1280×800, 5 GiB card budget, 45 FPS cap), **Battery Saver** (1280×720, 4 GiB, 40 FPS cap) and **Plugged-In Performance** (1664×936, 6 GiB, 60 FPS cap). Turning the mode off restores the desktop-safe baseline.
- **Auto-Optimizer:** scores detected hardware and offers **Low-End**, **Mid-End**, **High-End**, **Custom** and automatic plans. Editing any managed setting switches the badge to **Custom** and keeps your edits across restarts. A tier can be saved as a named profile. See [Graphics and Performance](Graphics-and-Performance).
- **Prewarm card:** prepares shaders, pipelines and optional detailed textures for one copy or every copy in the library: **Essential**, **Complete** or **Complete + Core Textures**, with **Gentle**, **Quiet** or **Fast** worker limits. **Prewarm automatically** queues copies that need work when the launcher starts. See [Graphics and Performance](Graphics-and-Performance).
- **VRAM fit:** checks detected VRAM against the selected profile, warns when PS5 Pro needs more memory, and shows the expected render size beside each upscaler mode.

### Game copies library details

- Select **Add copy** to add a folder that contains a title copy.
- Select a card to make it the active copy. The active card has a gold spine and an **Active** badge. **Play** and shader preparation use that copy.
- Sort the shelf by **Recent** or **Name**. Rename a copy with the pencil button or remove it with the trash button.
- Removing a copy only forgets it in the launcher. Game files, saves, shaders and caches stay on disk.
- If you remove the active copy, KOELSCH selects the most recently played remaining copy whose folder is still available, or asks for a game folder again.
- KOELSCH reads the title name from `MicrosoftGame.Config` and falls back to the folder name. It reads artwork metadata from `SplashScreenImage`, `Square480x480Logo` or `Square150x150Logo`, `StoreLogo` or `Square44x44Logo`, and `BackgroundColor`. Image variants use the highest `name.scale-N.ext` or `name.targetsize-N.ext` file when the exact name is absent.
- The library is stored in `launcher-config.json`. Game copies cannot be switched while the game or shader preparation is running, and **Last played** updates after a successful start.

## Settings page

Settings has 13 tabs and a search box plus a changed-only filter. Any section can be reset to defaults.

| Tab | Main controls |
| --- | --- |
| **Display** | Resolution presets (16:9, 16:10, 3440×1440), Borderless or Windowed mode, VSync, Allow Tearing, frame-rate cap, gamma, HDR10, performance overlay options, shader-progress visibility, ultrawide |
| **Upscaling & Frame Gen** | Upscaler (DLSS, FSR, XeSS, game TAAU), mode, sharpening, frame generation, latency reduction, quick setup buttons |
| **NVIDIA RTX** | RTX feature switches, One-Click Master Optimization Switch, DLSS 5 Neural Rendering controls |
| **AMD Radeon** | FidelityFX, Anti-Lag 2 and RDNA feature switches, master switch |
| **Intel Arc** | XeSS, XeLL, IGCL and Xe-Core switches, master switch |
| **Quality & World** | Texture detail, draw distance scale, crowd and traffic density |
| **Effects & Camera** | Motion blur, depth of field, vignette options, screen edges, heat haze, first-person FOV |
| **Mouse & Keyboard** | Keyboard bindings, bindings file, sprint mode, prompt style, vehicle camera, stick response |
| **Controller** | Controller layout, PlayStation input mode, adaptive triggers, light bar, USB haptics |
| **Game & Launcher** | Game language, skip intro movies, minimize launcher while playing, weather and rain fixes, launcher language, theme, palette, UI scale, window state, version row with **Other versions** dialog |
| **Folders** | Game copies manager, data-root directory tree, game, data and cache paths, save import, NVIDIA driver shader profile |
| **Advanced** | Async compute queue, rendering threads, texture mip bias, stream budget, video memory limit, texture cache, DirectStorage cache cap, render scale, temporal anti-aliasing, sync interval, motion blur limits, custom MFG-Unlocker DLL, shader replacement folder, pack ownership toggles, GPU crash details, lazy pipelines, CPU tuning |
| **Experimental** | Untested engine settings grouped by area; these may cause rendering errors on PC |

Exact labels and available options depend on the detected hardware. See [Graphics and Performance](Graphics-and-Performance) and [Controls and Camera](Controls-and-Camera) for feature descriptions.

## Named profiles

- Switch profiles on the Play page, or create, rename, delete, import and export them in **Settings**.
- `Default` is always available.
- Profiles keep local paths and DLC choices.
- Exported JSON leaves out machine-specific paths.
- Profile import accepts only an absolute `.json` file and rejects launcher config files, folders and links.

## Saves page

The **Saves** page shows current saves and the newest save time. It can:

- open the save folder and make a manual backup;
- browse backups with slot counts and restore one;
- detect saves from other installs, or let you pick any folder;
- preview and import saves.

KOELSCH automatically backs up saves before a restore, import or update and rolls back a failed restore. See [Mods and Saves](Mods-and-Saves) for backup retention and import details.

## Mods page

Open **Mods** and select **Open folder** to add trusted `.dll` or `.asi` files directly into the `mods` folder beside `koelsch.exe`. Return to the launcher to refresh the list. Native mods and VISE have separate sections: disabling native mods leaves VISE active. See [Mods and Saves](Mods-and-Saves).

## System page

The **System** page groups installation and maintenance tools:

- **Runtimes:** recommended and optional packages with **Verified**, **Not installed** or **Needs repair** status, missing-DLL notes, **Install**, **Repair**, **Import file…**, **Open folder**, **Verify all runtimes** and runtime-folder path copy. Downloads use pinned SHA-256 hashes and save licenses.
- **Cache:** **Clear / Rebuild Texture & Shader Cache** clears and recreates the generated `shaders`, `pipelines`, `textures`, `dstorage` and `images` folders, clears local prewarm results and starts a fresh prewarm. Rebuild inputs are kept so the next Complete or Complete + Core prewarm can replay saved pipelines and texture inputs without a new Play session.
- **PC recommendations (PC Setup):** checks pagefile, NVIDIA shader cache profile, GPU selection on dual-GPU systems, hardware-accelerated GPU scheduling, driver version, game files, controller remappers, overlays, RAM, disk space and VRAM-based settings. **Apply all recommended** fixes them together where possible; some fixes need administrator approval and a restart. The page can also import LarpCity saves after backing up KOELSCH's saves.

## Updates and previous versions

The update menu in the launcher sidebar footer has **Check for updates** and **Other versions** (Previous versions). The same **Other versions** dialog opens from the version row in **Settings -> Game & Launcher**.

- **Check for updates** installs the latest release. Installing an update backs up saves first. If the release API is unavailable or rate-limited, the launcher reads the public release feed instead.
- **Other versions** rolls the launcher and runtime together back to eligible stable releases from v0.0.1 onward. Game files and caches stay in place. Use **Check for updates** to return to the latest release.

## Logs page

The **Logs** page shows live process output, a line filter, copy and clear buttons, jump-to-latest, **Copy diagnostics** and **Open Logs Folder**. The launcher also diagnoses common failures such as out-of-VRAM, pagefile exhaustion, GPU crashes or resets and missing runtime files, and offers targeted fixes or settings tips.

## Launcher options

- **Language:** 14 launcher languages - English, Arabic, Simplified and Traditional Chinese, Spanish, Brazilian Portuguese, French, German, Russian, Italian, Polish, Turkish, Japanese and Korean. The launcher follows the system display language by default. **Settings -> Game & Launcher -> Launcher Language** switches languages or returns to **Follow system language**. This setting changes only the launcher; the game has its own text and subtitle settings.
- **Appearance:** theme and palette, UI scale, remember window size and maximized state.
- **Game and launcher behavior:** skip intro movies, minimize launcher while playing, dynamic weather and rain fixes.
- **Quick-play shortcut:** **Create shortcut** adds a desktop shortcut that starts the game directly with your saved settings through `--play`, without opening the launcher (`KOELSCH.lnk` on Windows, `KOELSCH.desktop` on Linux). It uses the same preflight and runner as Play and handles startup failures the same way.
- **Shared installations:** persistent `.vodka-install.lock` files protect an installation while Play, shader preparation, runtime install or update operations use its files. A second launcher or user waits instead of modifying the same folder.
- **Portable and offline use:** `KOELSCH_HOME` is the single data root. Create `koelsch-portable.txt` beside `koelsch-launcher.exe` to keep settings there. Old VODKA and `app.skuza.vodka` folders migrate automatically on first start. Runtime files can be imported from local files without downloading.

## Linux launcher

Windows and Linux use the same Tauri launcher. On Linux it needs GTK 3 and WebKitGTK 4.1 and starts the Windows runtime through Proton (via umu) or an initialized Wine prefix. It supports importing earlier Linux settings, runner paths and prefixes, setup checks, verified Microsoft shader compiler installation and quick-play `.desktop` shortcuts. See [Linux (Experimental)](Linux).

## Next steps

- [Graphics and Performance](Graphics-and-Performance)
- [Controls and Camera](Controls-and-Camera)
- [Mods and Saves](Mods-and-Saves)
- [Troubleshooting](Troubleshooting)
