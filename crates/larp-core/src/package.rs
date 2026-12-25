//! Package manifest lookup shared by the runtime and the native launcher.
//!
//! This module uses only `std` so the launcher can include it by path.

use std::fs;
use std::path::{Path, PathBuf};

/// Finds `MicrosoftGame.config` (or the .txt fallback) in `dir` or its
/// `Content` subfolder. Names are matched without case so case-sensitive
/// filesystems find packaged manifests too. A config wins over a .txt file.
pub fn find_title_manifest(dir: &Path) -> Option<PathBuf> {
    const CONFIG: &str = "MicrosoftGame.config";
    const TEXT: &str = "MicrosoftGame.Config.txt";
    // Packaged titles keep the manifest in Content/; loose copies keep it
    // beside the executable. The root folder takes precedence.
    let bases = [dir.to_path_buf(), dir.join("Content")];
    let mut fallback = None;
    for base in &bases {
        let primary = base.join(CONFIG);
        if primary.is_file() {
            return Some(primary);
        }
        // A mixed-case config must also win over an exact .txt match.
        if let Ok(entries) = fs::read_dir(base) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                if name.eq_ignore_ascii_case(CONFIG) {
                    return Some(path);
                }
                if fallback.is_none() && name.eq_ignore_ascii_case(TEXT) {
                    fallback = Some(path);
                }
            }
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_case_insensitive_names_in_content() {
        let tmp = tempfile::tempdir().unwrap();
        let content = tmp.path().join("Content");
        fs::create_dir(&content).unwrap();
        fs::write(content.join("microsoftgame.CONFIG"), "<Game/>").unwrap();
        let found = find_title_manifest(tmp.path()).unwrap();
        assert_eq!(found.parent(), Some(content.as_path()));
        assert!(
            found
                .file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("MicrosoftGame.config")
        );
    }

    #[test]
    fn content_config_wins_over_a_root_text_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let content = tmp.path().join("Content");
        fs::create_dir(&content).unwrap();
        fs::write(tmp.path().join("MicrosoftGame.Config.txt"), "<Game/>").unwrap();
        fs::write(content.join("MicrosoftGame.Config"), "<Game/>").unwrap();
        let found = find_title_manifest(tmp.path()).unwrap();
        assert_eq!(found.parent(), Some(content.as_path()));
        assert!(
            found
                .file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("MicrosoftGame.Config")
        );
    }

    #[test]
    fn ignores_a_folder_with_the_manifest_name() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("MicrosoftGame.config")).unwrap();
        assert_eq!(find_title_manifest(tmp.path()), None);
    }
}
