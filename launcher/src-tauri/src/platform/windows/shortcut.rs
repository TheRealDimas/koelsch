use std::{
    ffi::OsString,
    fs::File,
    io::Read,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};

use crate::{quick_play::ARG, shortcut::Entry};
#[cfg(test)]
use ::windows::Win32::System::Com::STGM_READ;
use ::windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ,
            FILE_SHARE_READ, FileDispositionInfo, SetFileInformationByHandle,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, IPersistStream,
        },
        UI::{
            Shell::{
                IShellLinkDataList, IShellLinkW, SHCreateMemStream, SLDF_RUNAS_USER, ShellLink,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, Interface},
};
use anyhow::{Context, Result, ensure};

pub(crate) const NAME: &str = "KOELSCH.lnk";
pub(crate) const ALTERNATE: Option<&str> = Some("KOELSCH (quick play).lnk");
/// Desktop files written by VODKA releases before the rename.
pub(crate) const LEGACY: &[&str] = &["VODKA.lnk", "VODKA (quick play).lnk"];
const LEGACY_LAUNCHER: &str = "VODKA.lnk";
const PLAY: &str = "Play KOELSCH";
const LEGACY_PLAY: &str = "Play VODKA";

fn with_link<T>(action: impl FnOnce(&IShellLinkW, &IPersistFile) -> Result<T>) -> Result<T> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: every successful CoInitializeEx, including S_FALSE, needs a matching call.
            unsafe { CoUninitialize() }
        }
    }
    // SAFETY: all interfaces stay on this thread and drop before the apartment.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
    let file = link.cast()?;
    action(&link, &file)
}

fn string(buf: &[u16]) -> OsString {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..len])
}

pub(crate) fn inspect(path: &Path, exe: &Path) -> Result<Option<Entry>> {
    inspect_file(&File::open(path)?, exe)
}

fn inspect_file(file: &File, exe: &Path) -> Result<Option<Entry>> {
    inspect_link(file, exe, PLAY, false)
}

/// Inspects a shortcut written by a VODKA release (old names, old
/// description). Only standard links made by the launcher qualify.
pub(crate) fn inspect_legacy(path: &Path, exe: &Path) -> Result<Option<Entry>> {
    inspect_legacy_file(&File::open(path)?, exe)
}

fn inspect_legacy_file(file: &File, exe: &Path) -> Result<Option<Entry>> {
    inspect_link(file, exe, LEGACY_PLAY, true)
}

fn inspect_link(file: &File, exe: &Path, play: &str, legacy: bool) -> Result<Option<Entry>> {
    // Parse the exact handle we will mark for deletion. Never reopen the
    // desktop name through COM, and bound reads of unrelated desktop files.
    const LIMIT: u64 = 1024 * 1024;
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    if data.is_empty() || data.len() as u64 > LIMIT {
        return Ok(None);
    }
    with_link(|link, _| {
        let mut target = [0; 32768];
        let mut args = [0; 256];
        let mut description = [0; 256];
        // SAFETY: the buffers live through each call. Do not resolve or execute the target.
        unsafe {
            let stream = SHCreateMemStream(Some(&data)).context("Reading the desktop shortcut")?;
            if link.cast::<IPersistStream>()?.Load(&stream).is_err() {
                return Ok(None);
            }
            link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
            link.GetArguments(&mut args)?;
            link.GetDescription(&mut description)?;
        }
        if Path::new(&string(&target)) != exe {
            return Ok(None);
        }
        let args = string(&args);
        let description = string(&description);
        let mut folder = [0; 32768];
        let mut icon = [0; 32768];
        let mut index = -1;
        // SAFETY: read only the loaded link, with live output buffers.
        let standard = unsafe {
            link.GetWorkingDirectory(&mut folder)?;
            link.GetIconLocation(&mut icon, &mut index)?;
            let flags = link.cast::<IShellLinkDataList>()?.GetFlags()?;
            Path::new(&string(&icon)) == exe
                && index == 0
                && Some(Path::new(&string(&folder))) == exe.parent()
                && link.GetHotkey()? == 0
                && link.GetShowCmd()? == SW_SHOWNORMAL
                && flags & SLDF_RUNAS_USER.0 as u32 == 0
        };
        if args.is_empty() {
            // Keep the installer's launcher link untouched; a legacy launcher
            // is adopted only when every property is the standard one.
            return Ok((!legacy || standard).then_some(Entry::Launcher));
        }
        if args == ARG && description == play && standard {
            Ok(Some(Entry::QuickPlay))
        } else {
            Ok(None)
        }
    })
}

/// Moves a standard legacy launcher link to the KOELSCH name, keeping its
/// bytes and shell metadata. Leaves any customized or unrelated link alone.
pub(crate) fn adopt_legacy_launcher(desktop: &Path, exe: &Path) -> Result<bool> {
    let old = desktop.join(LEGACY_LAUNCHER);
    let new = desktop.join(NAME);
    let metadata = match std::fs::symlink_metadata(&old) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error).context("Checking the old desktop shortcut"),
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Ok(false);
    }
    match std::fs::symlink_metadata(&new) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("Checking the desktop shortcut"),
    }
    if inspect_legacy(&old, exe)? != Some(Entry::Launcher) {
        return Ok(false);
    }
    std::fs::rename(&old, &new).context("Migrating the desktop shortcut")?;
    Ok(true)
}

pub(crate) fn remove(
    path: &Path,
    exe: &Path,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
) -> Result<()> {
    remove_link(path, exe, original, before_delete, false)
}

pub(crate) fn remove_legacy(
    path: &Path,
    exe: &Path,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
) -> Result<()> {
    remove_link(path, exe, original, before_delete, true)
}

fn remove_link(
    path: &Path,
    exe: &Path,
    original: &same_file::Handle,
    before_delete: impl FnOnce(),
    legacy: bool,
) -> Result<()> {
    // Pin the actual entry against writes and renames. A replacement never
    // needs moving back, even when it has read-only attributes or hard links.
    let file = File::options()
        .access_mode((DELETE | FILE_GENERIC_READ).0)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .context("Opening the desktop shortcut for removal")?;
    let pinned = same_file::Handle::from_file(file)?;
    let entry = if legacy {
        inspect_legacy_file(pinned.as_file(), exe)?
    } else {
        inspect_file(pinned.as_file(), exe)?
    };
    ensure!(
        &pinned == original && pinned.as_file().metadata()?.is_file() && entry == Some(Entry::QuickPlay),
        "The desktop shortcut changed. The file was kept."
    );
    before_delete();
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the handle and disposition remain valid through this call.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(pinned.as_file().as_raw_handle()),
            FileDispositionInfo,
            std::ptr::from_ref(&disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    }
    .context("Removing the desktop shortcut")
}

pub(crate) fn write(path: &Path, exe: &Path, entry: Entry) -> Result<()> {
    write_with(path, exe, entry, PLAY)
}

#[cfg(test)]
pub(crate) fn write_legacy(path: &Path, exe: &Path, entry: Entry) -> Result<()> {
    write_with(path, exe, entry, LEGACY_PLAY)
}

fn write_with(path: &Path, exe: &Path, entry: Entry, play: &str) -> Result<()> {
    let dir = HSTRING::from(exe.parent().unwrap());
    let target = HSTRING::from(exe);
    with_link(|link, file| {
        // SAFETY: all inputs are owned, NUL-terminated UTF-16 strings.
        unsafe {
            link.SetPath(&target)?;
            link.SetWorkingDirectory(&dir)?;
            link.SetIconLocation(&target, 0)?;
            if entry != Entry::Launcher {
                link.SetArguments(&HSTRING::from(ARG))?;
                link.SetDescription(&HSTRING::from(play.to_owned()))?;
            }
            file.Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    })
}

#[cfg(test)]
pub(crate) fn customize(path: &Path) -> Result<()> {
    with_link(|link, file| {
        // SAFETY: only the test fixture is loaded and saved.
        unsafe {
            file.Load(&HSTRING::from(path), STGM_READ)?;
            link.SetHotkey(0x0241)?;
            link.SetWorkingDirectory(&HSTRING::from(path.parent().unwrap()))?;
            link.SetIconLocation(&HSTRING::from(path), 2)?;
            let data = link.cast::<IShellLinkDataList>()?;
            data.SetFlags(data.GetFlags()? | SLDF_RUNAS_USER.0 as u32)?;
            file.Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    })
}

#[test]
fn shell_link_has_the_launcher_icon_and_working_directory() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("koelsch-launcher.exe");
    std::fs::write(&exe, b"fixture").unwrap();
    let path = dir.path().join(NAME);
    write(&path, &exe, Entry::QuickPlay).unwrap();
    with_link(|link, file| {
        let mut folder = [0; 1024];
        let mut icon = [0; 1024];
        let mut index = -1;
        // SAFETY: the output buffers and index remain valid for each call.
        unsafe {
            file.Load(&HSTRING::from(path.as_path()), STGM_READ)?;
            link.GetWorkingDirectory(&mut folder)?;
            link.GetIconLocation(&mut icon, &mut index)?;
        }
        assert_eq!(Path::new(&string(&folder)), dir.path());
        assert_eq!(Path::new(&string(&icon)), exe);
        assert_eq!(index, 0);
        Ok(())
    })
    .unwrap();
}
