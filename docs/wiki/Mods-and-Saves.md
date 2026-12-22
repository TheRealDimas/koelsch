# Mods and Saves

This page covers native mods, VISE, save backups, restore and import, and multi-title data isolation.

## Mods

Open **Mods** in the launcher and select **Open folder**. Copy trusted `.dll` or `.asi` files directly into the `mods` folder beside `koelsch.exe`. Return to the launcher to refresh the list.

> Mods can access your files and run code on your PC. Use only mods you trust.

- Close the game before switching mods on or off. The next launch uses the enabled files.
- Check **Logs** for load errors.
- An optional extra folder is searched first. Duplicate names can be skipped. An ASI host manages nearby ASI files.
- Search order: `LARP_MODS_DIR` when set, then the `mods` folder beside the executable, then the optional per-title folder (`KOELSCH_TITLE_MODS_DIR`). Duplicate paths are skipped, so default mods win a name collision.
- `LARP_NO_MODS=1` disables native mods.
- Native loading is based on LarpCity.

### Native mods and VISE

**Native mods** and **VISE** are separate. Disabling native mods leaves VISE active.

- If VISE is installed, manage its loader, plugins and scripts in its own section on the Mods page.
- Luau scripts need `vise-luau.asi`.
- The launcher leaves conflicting files alone.

## Saves

The **Saves** page shows current saves and the newest save time. It lets you:

- open the save folder and make a manual backup;
- browse backups with slot counts and restore one;
- detect saves from other installs, or pick any folder;
- preview and import saves.

### Automatic backup behavior

- KOELSCH automatically backs up saves before a restore, an import or an update.
- It keeps the ten newest managed backups plus every backup less than 24 hours old. The count can therefore exceed ten.
- Importing merges story slots and keeps other story slots already present.
- Restore replaces the entire save tree. The launcher rolls back a failed restore and identifies any retained copy if rollback also fails.
- Import and restore stage and validate the replacement before swapping it in. Each rename is atomic. A power loss between renames can leave the active save path absent; in that case, open **Saves** and restore the latest intact backup before playing.

### Save tree and backups

For the active title the save tree is `<data>/7952987A/saves`. The launcher leaves the adjacent storage, settings and shader cache alone. Changing the data folder changes which backups the launcher shows.

- A new backup lives in `<data>/7952987A/saves-backup-v1-<Unix nanoseconds>/`.
- Its `saves/` folder contains the entire previous tree.
- Its `backup.json` records the directory ID, reason and number of readable story slots.
- Older `saves-backup-<Unix nanoseconds>/` folders contain the tree directly. The launcher can restore both layouts.
- Cleanup skips older-format backups and directories with missing or invalid records. Browsing the list never triggers cleanup.

See the launcher [save backup notes](https://github.com/TheRealDimas/koelsch/blob/main/launcher/src-tauri/SAVES.md) for the storage format.

### PC Setup save import

The **PC recommendations** section on the System page (PC Setup) can import LarpCity saves after backing up KOELSCH's saves.

## Multi-title isolation

Saves, mods, DLC, override packs and the virtual filesystem are scoped by TitleId. Extra titles and DLC stay separate from each other and from the active title.

- Library roots and game folders are unlimited. Every title keeps its own TitleId-scoped saves, mods, DLC, overrides and virtual filesystem.
- At launch, the primary title's enabled DLC store IDs are added to `LARP_OWNED`, and its enabled content folders join the read-only `G:` override layer.
- Per-title mods use the per-title mods folder (`KOELSCH_TITLE_MODS_DIR`). Non-primary titles only load their own per-title folder.
- Named profiles keep local paths and DLC choices. Exported profile JSON leaves out machine-specific paths.

## Backup advice

- Keep backups of saves outside the installation folder before changing builds, runners or settings.
- Never upload saves, game files, caches or unredacted dumps in bug reports.
- For a failed restore, check the error text for the retained copy path before retrying.

## Next steps

- [Launcher Guide](Launcher-Guide)
- [Configuration and Environment](Configuration-and-Environment)
- [Troubleshooting](Troubleshooting)
