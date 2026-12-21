//! KOELSCH-Setup.exe bootstrapper. Embeds the release MSI, extracts it to a
//! temporary file, runs msiexec on it, and removes the temporary file.
#![windows_subsystem = "windows"]

use std::env;
use std::fs;
use std::process::{Command, exit};

const MSI: &[u8] = include_bytes!(env!("KOELSCH_SETUP_MSI"));

fn main() {
    let path = env::temp_dir().join(format!("KOELSCH-Setup-{}.msi", std::process::id()));
    if fs::write(&path, MSI).is_err() {
        exit(2);
    }
    let status = Command::new("msiexec.exe")
        .arg("/i")
        .arg(&path)
        .status();
    let _ = fs::remove_file(&path);
    exit(match status {
        Ok(status) => status.code().unwrap_or(1),
        Err(_) => 2,
    });
}
