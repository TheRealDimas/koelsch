//! Title identity helpers shared by the runtime.
//!
//! The primary title keeps its historical `<data>/<TitleId>/...` layout. All
//! other titles live below `<data>/titles/<TitleId>/...` so cleanup, backups,
//! mods, DLC, and overrides cannot collide across titles.

use std::path::{Path, PathBuf};

/// Retail title ID for the primary title (`7952987A`).
pub const PRIMARY_TITLE_ID: u32 = 0x7952_987A;

/// Environment variable that points at the per-title native mods folder.
pub const TITLE_MODS_ENV: &str = "KOELSCH_TITLE_MODS_DIR";
/// Environment variable with a `;` separated list of read-only VFS override
/// roots, in priority order.
pub const VFS_DIRS_ENV: &str = "KOELSCH_VFS_DIRS";
/// Environment variable with the active title ID, when one is selected.
pub const TITLE_ID_ENV: &str = "KOELSCH_TITLE_ID";

/// Formats a title ID as eight upper-case hex digits.
pub fn format_id(id: u32) -> String {
    format!("{id:08X}")
}

/// Parses an eight-digit hexadecimal title ID. Zero is rejected because the
/// runtime uses it for a missing manifest.
pub fn parse_id(input: &str) -> Option<u32> {
    let text = input.trim();
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let id = u32::from_str_radix(text, 16).ok()?;
    (id != 0).then_some(id)
}

/// Normalizes an eight-digit hexadecimal title ID to upper case.
pub fn normalize_id(input: &str) -> Option<String> {
    parse_id(input).map(format_id)
}

/// Root folder for title-owned data.
///
/// The primary title and ID 0 use the historical `<data>/<TitleId>` path.
/// Other titles use `<data>/titles/<TitleId>`.
pub fn title_root(data_dir: &Path, id: u32) -> PathBuf {
    let name = format_id(id);
    if id == PRIMARY_TITLE_ID || id == 0 {
        data_dir.join(name)
    } else {
        data_dir.join("titles").join(name)
    }
}

/// Storage directory mounted into the title's save API.
pub fn storage_dir(data_dir: &Path, id: u32) -> PathBuf {
    title_root(data_dir, id).join("storage")
}

/// Temporary directory mounted as `T:`.
pub fn temp_dir(data_dir: &Path, id: u32) -> PathBuf {
    title_root(data_dir, id).join("temp")
}

/// Relative storage path below the data root, for `Config::data_subdir`.
pub fn storage_subdir(id: u32) -> String {
    let root = if id == PRIMARY_TITLE_ID || id == 0 {
        format_id(id)
    } else {
        format!("titles/{}", format_id(id))
    };
    format!("{root}/storage")
}

/// Relative temporary path below the data root, for `Config::data_subdir`.
pub fn temp_subdir(id: u32) -> String {
    let root = if id == PRIMARY_TITLE_ID || id == 0 {
        format_id(id)
    } else {
        format!("titles/{}", format_id(id))
    };
    format!("{root}/temp")
}

/// Shared extension root for DLC metadata, overrides, and per-title mods.
/// The primary title keeps its own root below `titles/` too, leaving legacy
/// folders untouched.
pub fn extension_root(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("titles").join(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_and_zero_keep_the_legacy_layout() {
        let data = Path::new("data");
        assert_eq!(title_root(data, PRIMARY_TITLE_ID), data.join("7952987A"));
        assert_eq!(title_root(data, 0), data.join("00000000"));
                assert_eq!(storage_dir(data, PRIMARY_TITLE_ID), data.join("7952987A/storage"));
        assert_eq!(temp_dir(data, PRIMARY_TITLE_ID), data.join("7952987A/temp"));
        assert_eq!(storage_subdir(PRIMARY_TITLE_ID), "7952987A/storage");
        assert_eq!(temp_subdir(PRIMARY_TITLE_ID), "7952987A/temp");
    }

    #[test]
    fn other_titles_use_the_titles_subdirectory() {
        let data = Path::new("data");
        assert_eq!(title_root(data, 0x1234_ABCD), data.join("titles/1234ABCD"));
        assert_eq!(
            storage_dir(data, 0x1234_ABCD),
            data.join("titles/1234ABCD/storage")
        );
        assert_eq!(extension_root(data, "1234ABCD"), data.join("titles/1234ABCD"));
        assert_eq!(storage_subdir(0x1234_ABCD), "titles/1234ABCD/storage");
        assert_eq!(temp_subdir(0x1234_ABCD), "titles/1234ABCD/temp");
    }

    #[test]
    fn ids_are_eight_hex_digits_and_nonzero() {
        assert_eq!(normalize_id("7952987a").as_deref(), Some("7952987A"));
        assert_eq!(parse_id(" 00000001 "), Some(1));
        assert_eq!(normalize_id("00000000"), None);
        assert_eq!(normalize_id("7952987"), None);
        assert_eq!(normalize_id("7952987Z"), None);
        assert_eq!(parse_id(""), None);
    }
}
