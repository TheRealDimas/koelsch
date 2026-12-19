//! Only explicit UI commands can change the fixed desktop entry. The shortcut
//! targets this launcher, so moving settings or changing them needs no rewrite.
use std::{fs, path::Path};
#[cfg(test)]
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use tauri::{AppHandle, Manager, async_runtime};

use crate::{Launcher, Reply, begin_operation, platform::shortcut as platform, reply};
pub(crate) use crate::platform::instance::launcher_path;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Created,
    Updated,
    Removed,
    Absent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entry {
    // Only the Windows installer provides an existing launcher shortcut.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    Launcher,
    QuickPlay,
}

#[tauri::command]
pub async fn create_desktop_shortcut(app: AppHandle) -> Reply<Outcome> {
    change(app, false).await
}

#[tauri::command]
pub async fn remove_desktop_shortcut(app: AppHandle) -> Reply<Outcome> {
    change(app, true).await
}

async fn change(app: AppHandle, remove: bool) -> Reply<Outcome> {
    async_runtime::spawn_blocking(move || {
        let state = app.state::<Launcher>();
        let (_operation, settings) =
            begin_operation(&state, "Another launcher operation is in progress")?;
        drop(settings);
        let desktop = reply(
            app.path()
                .desktop_dir()
                .context("Could not locate the desktop folder"),
        )?;
        let exe = reply(launcher_path(&app).context("Could not locate the launcher"))?;
        reply(edit(&desktop, &exe, remove))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn edit(desktop: &Path, exe: &Path, remove: bool) -> Result<Outcome> {
    ensure!(desktop.is_dir(), "The desktop folder does not exist.");
    ensure!(
        exe.is_absolute() && exe.is_file(),
        "Could not locate the launcher."
    );
    if !remove {
        platform::adopt_legacy_launcher(desktop, exe)?;
    }
    let primary = desktop.join(platform::NAME);
    // Never rebuild an existing launcher link. Even a stock looking .lnk can
    // contain user metadata that IShellLink cannot reproduce.
    let mut path = primary;
    let mut existing = inspect(&path, exe)?;
    if let Some(second) = platform::ALTERNATE
        && (matches!(existing, Some((Entry::Launcher, _)))
            || (existing.is_none() && fs::symlink_metadata(desktop.join(second)).is_ok()))
    {
        path = desktop.join(second);
        existing = inspect(&path, exe)?;
    }
    let outcome = match existing {
        Some((Entry::Launcher, _)) => {
            anyhow::bail!("The desktop shortcut is customized. Rename it first.")
        }
        Some((Entry::QuickPlay, original)) if remove => remove_checked(&path, exe, original, || {}),
        // The target, arguments and properties already match. No replacement
        // is necessary and a concurrent desktop change cannot be overwritten.
        Some((Entry::QuickPlay, _)) => Ok(Outcome::Updated),
        None if remove => Ok(Outcome::Absent),
        None => {
            let temp = tempfile::Builder::new()
                .suffix(platform::NAME)
                .tempfile_in(desktop)
                .context("Creating a temporary desktop shortcut")?
                .into_temp_path();
            platform::write(&temp, exe, Entry::QuickPlay)
                .context("Writing the desktop shortcut")?;
            temp.persist_noclobber(&path)
                .context("Saving the desktop shortcut")?;
            Ok(Outcome::Created)
        }
    }?;
    if remove || outcome != Outcome::Absent {
        let removed_legacy = remove_legacy_shortcuts(desktop, exe)?;
        if remove && outcome == Outcome::Absent && removed_legacy {
            return Ok(Outcome::Removed);
        }
    }
    Ok(outcome)
}

/// Removes old quick-play links only when they still describe this launcher
/// with the exact old standard content. Customized or unrelated files stay.
fn remove_legacy_shortcuts(desktop: &Path, exe: &Path) -> Result<bool> {
    let mut removed = false;
    for name in platform::LEGACY {
        if *name == platform::NAME || platform::ALTERNATE == Some(*name) {
            continue;
        }
        let path = desktop.join(name);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).context("Checking the old desktop shortcut"),
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let original = match same_file::Handle::from_path(&path) {
            Ok(original) => original,
            Err(_) => continue,
        };
        match platform::inspect_legacy(&path, exe) {
            Ok(Some(Entry::QuickPlay)) => {}
            _ => continue,
        }
        platform::remove_legacy(&path, exe, &original, || {})?;
        removed = true;
    }
    Ok(removed)
}

fn inspect(path: &Path, exe: &Path) -> Result<Option<(Entry, same_file::Handle)>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("Checking the desktop shortcut"),
        Ok(meta) => {
            if meta.is_file() {
                let original = same_file::Handle::from_path(path)?;
                if let Some(entry) = platform::inspect(path, exe)? {
                    return Ok(Some((entry, original)));
                }
            }
            anyhow::bail!(
                "Another file or a customized shortcut already exists at {}. Rename it first.",
                path.display()
            )
        }
    }
}

fn remove_checked(
    path: &Path,
    exe: &Path,
    original: same_file::Handle,
    before_verify: impl FnOnce(),
) -> Result<Outcome> {
    before_verify();
    platform::remove(path, exe, &original, || {})?;
    Ok(Outcome::Removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let desktop = tempfile::tempdir().unwrap();
        let exe = desktop
            .path()
            .join("Portable KOELSCH 日本語")
            .join("koelsch-launcher.exe");
        fs::create_dir(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"fixture").unwrap();
        (desktop, exe)
    }

    #[test]
    fn shortcut_round_trip_is_idempotent_and_scoped_to_this_installation() {
        let (desktop, exe) = fixture();
        let dir = desktop.path();
        let path = dir.join(platform::NAME);
        assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Created);
        assert!(platform::inspect(&path, &exe).unwrap() == Some(Entry::QuickPlay));
        assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Updated);
        let other = dir.join("other.exe");
        fs::write(&other, b"other").unwrap();
        assert!(edit(dir, &other, false).is_err());
        assert!(edit(dir, &other, true).is_err());
        assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Removed);
        assert!(!path.exists());
        assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Absent);
    }

    #[cfg(windows)]
    #[test]
    fn existing_launcher_is_preserved_byte_for_byte() {
        let (desktop, exe) = fixture();
        let dir = desktop.path();
        let path = dir.join(platform::NAME);
        for custom in [false, true] {
            platform::write(&path, &exe, Entry::Launcher).unwrap();
            if custom {
                platform::customize(&path).unwrap();
            }
            let original = fs::read(&path).unwrap();
            assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Absent);
            assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Created);
            assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Updated);
            assert_eq!(fs::read(&path).unwrap(), original);
            assert!(dir.join(platform::ALTERNATE.unwrap()).is_file());
            assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Removed);
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }

    #[test]
    fn legacy_shortcuts_are_removed_only_when_they_match() {
        let (desktop, exe) = fixture();
        let dir = desktop.path();
        for name in platform::LEGACY {
            platform::write_legacy(&dir.join(name), &exe, Entry::QuickPlay).unwrap();
        }
        assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Created);
        assert!(dir.join(platform::NAME).is_file());
        for name in platform::LEGACY {
            assert!(!dir.join(name).exists(), "{name}");
        }
        assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Removed);
        assert!(!dir.join(platform::NAME).exists());
        for name in platform::LEGACY {
            platform::write_legacy(&dir.join(name), &exe, Entry::QuickPlay).unwrap();
        }
        assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Removed);
        for name in platform::LEGACY {
            assert!(!dir.join(name).exists(), "{name}");
        }
        assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Absent);

        let other = dir.join("other.exe");
        fs::write(&other, b"other").unwrap();
        let first = dir.join(platform::LEGACY[0]);
        platform::write_legacy(&first, &exe, Entry::QuickPlay).unwrap();
        #[cfg(windows)]
        platform::customize(&first).unwrap();
        #[cfg(target_os = "linux")]
        fs::write(&first, b"[Desktop Entry]\nName=Custom\n").unwrap();
        let second = dir.join(platform::LEGACY[platform::LEGACY.len() - 1]);
        if second != first {
            platform::write_legacy(&second, &other, Entry::QuickPlay).unwrap();
        }
        let first_bytes = fs::read(&first).unwrap();
        let second_bytes = fs::read(&second).unwrap();
        assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Created);
        assert_eq!(fs::read(&first).unwrap(), first_bytes);
        assert_eq!(fs::read(&second).unwrap(), second_bytes);
    }

    #[cfg(windows)]
    #[test]
    fn standard_legacy_launcher_is_adopted_under_the_new_name() {
        let (desktop, exe) = fixture();
        let dir = desktop.path();
        let old = dir.join("VODKA.lnk");
        platform::write_legacy(&old, &exe, Entry::Launcher).unwrap();
        let original = fs::read(&old).unwrap();
        assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Created);
        assert!(!old.exists());
        assert_eq!(fs::read(dir.join(platform::NAME)).unwrap(), original);
        assert_eq!(edit(dir, &exe, true).unwrap(), Outcome::Removed);
        assert_eq!(fs::read(dir.join(platform::NAME)).unwrap(), original);
        fs::remove_file(dir.join(platform::NAME)).unwrap();
        platform::write_legacy(&old, &exe, Entry::Launcher).unwrap();
        platform::customize(&old).unwrap();
        let custom = fs::read(&old).unwrap();
        assert_eq!(edit(dir, &exe, false).unwrap(), Outcome::Created);
        assert_eq!(fs::read(&old).unwrap(), custom);
        assert!(dir.join(platform::NAME).is_file());
    }

    #[test]
    fn a_replacement_during_removal_survives_even_with_identical_contents() {
        let (desktop, exe) = fixture();
        let path = desktop.path().join(platform::NAME);
        for identical in [true, false] {
            platform::write(&path, &exe, Entry::QuickPlay).unwrap();
            let replacement = desktop.path().join("incoming");
            if identical {
                fs::copy(&path, &replacement).unwrap();
            } else {
                fs::write(&replacement, b"private file").unwrap();
            }
            let expected = same_file::Handle::from_path(&replacement).unwrap();
            let (_, original) = inspect(&path, &exe).unwrap().unwrap();
            let result = remove_checked(&path, &exe, original, || {
                fs::rename(&replacement, &path).unwrap()
            });
            assert!(result.is_err());
            assert_eq!(same_file::Handle::from_path(&path).unwrap(), expected);
        }
    }

    #[test]
    fn removal_preserves_attributes_of_a_read_only_replacement_and_its_hard_link() {
        let (desktop, exe) = fixture();
        let path = desktop.path().join(platform::NAME);
        let replacement = desktop.path().join("incoming");
        let alias = desktop.path().join("alias");
        platform::write(&path, &exe, Entry::QuickPlay).unwrap();
        let (_, original) = inspect(&path, &exe).unwrap().unwrap();
        fs::write(&replacement, b"keep").unwrap();
        fs::hard_link(&replacement, &alias).unwrap();
        let initial = fs::metadata(&alias).unwrap().permissions();
        let mut read_only = initial.clone();
        read_only.set_readonly(true);
        let result = remove_checked(&path, &exe, original, || {
            fs::rename(&replacement, &path).unwrap();
            fs::set_permissions(&path, read_only).unwrap();
        });
        assert!(result.is_err());
        assert!(same_file::is_same_file(&path, &alias).unwrap());
        for file in [&path, &alias] {
            assert_eq!(fs::read(file).unwrap(), b"keep");
            assert!(fs::metadata(file).unwrap().permissions().readonly());
        }
        fs::set_permissions(alias, initial).unwrap();
    }

    #[test]
    fn replacement_at_final_delete_cannot_be_deleted() {
        let (desktop, exe) = fixture();
        let path = desktop.path().join(platform::NAME);
        let replacement = desktop.path().join("incoming");
        fs::write(&replacement, b"keep").unwrap();
        platform::write(&path, &exe, Entry::QuickPlay).unwrap();
        let (_, original) = inspect(&path, &exe).unwrap().unwrap();
        platform::remove(&path, &exe, &original, || {
            let moved = fs::rename(&replacement, &path);
            #[cfg(windows)]
            assert!(moved.is_err());
            #[cfg(target_os = "linux")]
            moved.unwrap();
        })
        .unwrap();
        drop(original);
        #[cfg(windows)]
        assert_eq!(fs::read(replacement).unwrap(), b"keep");
        #[cfg(target_os = "linux")]
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }

    #[test]
    fn refuses_unrelated_files_and_missing_desktops() {
        let (desktop, exe) = fixture();
        let dir = desktop.path();
        let path = dir.join(platform::NAME);
        fs::write(&path, b"personal").unwrap();
        for remove in [false, true] {
            assert!(edit(dir, &exe, remove).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"personal");
        }
        let missing = dir.join("missing");
        assert!(edit(&missing, &exe, false).is_err());
        assert!(!missing.exists());
    }
}
