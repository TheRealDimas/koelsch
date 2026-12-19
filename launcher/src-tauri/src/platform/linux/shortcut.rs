use crate::quick_play::ARG;
use anyhow::{Context, Result, ensure};
use std::path::Path;

#[cfg(target_os = "linux")]
use {
    crate::shortcut::Entry,
    std::{fs, os::unix::fs::PermissionsExt},
};

#[cfg(target_os = "linux")]
pub(crate) const NAME: &str = "KOELSCH.desktop";
#[cfg(target_os = "linux")]
pub(crate) const ALTERNATE: Option<&str> = None;
#[cfg(target_os = "linux")]
pub(crate) const LEGACY: &[&str] = &["VODKA.desktop"];

fn desktop_entry(exe: &Path) -> Result<String> {
    desktop_entry_named(exe, "KOELSCH", "KOELSCH")
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn legacy_desktop_entry(exe: &Path) -> Result<String> {
    desktop_entry_named(exe, "VODKA", "VODKA")
}

fn desktop_entry_named(exe: &Path, name: &str, key: &str) -> Result<String> {
    let target = exe.to_str().context("The launcher path must be UTF-8.")?;
    // GLib probes the executable before expanding even an escaped %% field.
    ensure!(
        !target.contains('%'),
        "Desktop shortcuts cannot use a launcher path containing %. Move the launcher to a folder without %."
    );
    ensure!(
        !target.contains(['=', '\n', '\r', '\t']),
        "The launcher path contains characters unsupported by desktop shortcuts."
    );
    let dir = exe
        .parent()
        .and_then(Path::to_str)
        .context("Could not locate the launcher folder.")?;
    // Exec has two escape layers (desktop string, then argument quoting).
    // The desktop never needs a shell.
    let mut quoted = String::new();
    for ch in target.chars() {
        match ch {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                quoted.push_str(r"\\");
                quoted.push(ch);
            }
            _ => quoted.push(ch),
        }
    }
    let dir = dir.replace('\\', r"\\").replace(' ', r"\s");
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\" {ARG}\nPath={dir}\nTerminal=false\nX-{key}-QuickPlay=true\n"
    ))
}

#[cfg(target_os = "linux")]
pub(crate) fn inspect(path: &Path, exe: &Path) -> Result<Option<Entry>> {
    let expected = desktop_entry(exe)?;
    Ok((fs::metadata(path)?.len() == expected.len() as u64
        && fs::read(path)? == expected.as_bytes())
    .then_some(Entry::QuickPlay))
}

#[cfg(target_os = "linux")]
pub(crate) fn inspect_legacy(path: &Path, exe: &Path) -> Result<Option<Entry>> {
    let expected = legacy_desktop_entry(exe)?;
    Ok((fs::metadata(path)?.len() == expected.len() as u64
        && fs::read(path)? == expected.as_bytes())
    .then_some(Entry::QuickPlay))
}

#[cfg(target_os = "linux")]
pub(crate) fn adopt_legacy_launcher(_: &Path, _: &Path) -> Result<bool> {
    Ok(false)
}

#[cfg(target_os = "linux")]
pub(crate) fn write(path: &Path, exe: &Path, _: Entry) -> Result<()> {
    fs::write(path, desktop_entry(exe)?)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn write_legacy(path: &Path, exe: &Path, _: Entry) -> Result<()> {
    fs::write(path, legacy_desktop_entry(exe)?)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn remove(
    path: &Path,
    exe: &Path,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
) -> Result<()> {
    remove_expected(path, &desktop_entry(exe)?, original, before_delete)
}

#[cfg(target_os = "linux")]
pub(crate) fn remove_legacy(
    path: &Path,
    exe: &Path,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
) -> Result<()> {
    remove_expected(path, &legacy_desktop_entry(exe)?, original, before_delete)
}

#[cfg(target_os = "linux")]
fn remove_expected(
    path: &Path,
    expected: &str,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
) -> Result<()> {
    use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, openat, renameat_with, statat, unlinkat};
    use std::{fs::File, io::Read, os::unix::fs::MetadataExt};

    // Linux cannot unlink an open descriptor. Move the entry out of the
    // shared desktop namespace and operate relative to a private directory
    // handle. Neither move may clobber another writer's file.
    let parent = path.parent().context("Missing desktop folder")?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("Missing desktop shortcut name")?;
    let desktop = File::open(parent)?;
    let dir = tempfile::Builder::new()
        .prefix(".koelsch-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?;
    let private = File::open(dir.path())?;
    renameat_with(&desktop, name, &private, name, RenameFlags::NOREPLACE)
        .context("Cannot safely move the shortcut for verification. The desktop folder must support no-overwrite renames.")?;
    // No recursive cleanup after the move, even if recovery fails.
    let dir = dir.keep();
    let result = (|| -> Result<()> {
        let file = openat(
            &private,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let pinned = same_file::Handle::from_file(file.into())?;
        let meta = pinned.as_file().metadata()?;
        ensure!(
            &pinned == original && meta.is_file(),
            "The desktop shortcut changed."
        );
        let mut data = Vec::new();
        pinned
            .as_file()
            .take(expected.len() as u64 + 1)
            .read_to_end(&mut data)?;
        ensure!(data == expected.as_bytes(), "The desktop shortcut changed.");
        before_delete();
        let current = statat(&private, name, AtFlags::SYMLINK_NOFOLLOW)?;
        ensure!(
            current.st_dev == meta.dev() && current.st_ino == meta.ino(),
            "The desktop shortcut changed."
        );
        unlinkat(&private, name, AtFlags::empty())?;
        Ok(())
    })();
    if result.is_err() {
        renameat_with(&private, name, &desktop, name, RenameFlags::NOREPLACE).with_context(
            || {
                format!(
                    "The desktop changed. The displaced file was kept at {}.",
                    dir.join(name).display()
                )
            },
        )?;
    }
    let _ = fs::remove_dir(dir);
    result.context("The desktop shortcut could not be removed. The file was kept.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_collision_during_recovery_keeps_both_replacements() {
        let desktop = tempfile::tempdir().unwrap();
        let exe = desktop.path().join("launcher");
        let path = desktop.path().join(NAME);
        write(&path, &exe, Entry::QuickPlay).unwrap();
        let original = same_file::Handle::from_path(&path).unwrap();
        let mut displaced = None;
        let error = remove(&path, &exe, &original, || {
            let dir = fs::read_dir(desktop.path())
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            let moved = dir.join(NAME);
            fs::write(&path, b"desktop").unwrap();
            fs::write(dir.join("incoming"), b"displaced").unwrap();
            fs::rename(dir.join("incoming"), &moved).unwrap();
            displaced = Some(moved);
        })
        .unwrap_err();
        let displaced = displaced.unwrap();
        assert!(error.to_string().contains(displaced.to_str().unwrap()));
        assert_eq!(fs::read(displaced).unwrap(), b"displaced");
        assert_eq!(fs::read(path).unwrap(), b"desktop");
    }

    #[test]
    fn escapes_desktop_fields_without_a_shell() {
        let entry = desktop_entry(Path::new("/Games 100/$HOME/\"KOELSCH\"")).unwrap();
        assert!(entry.contains("Exec=\"/Games 100/\\\\$HOME/\\\\\"KOELSCH\\\\\"\" --play\n"));
        assert!(entry.contains("Path=/Games\\s100/$HOME\n"));
        assert!(
            desktop_entry(Path::new("/Games 100%/launcher"))
                .unwrap_err()
                .to_string()
                .contains('%')
        );
        assert!(desktop_entry(Path::new("/games/a\nExec=other")).is_err());
        assert!(desktop_entry(Path::new("/games/a=b")).is_err());
    }
}
