use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use tauri::AppHandle;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RELEASES_LATEST_API: &str = "https://api.github.com/repos/vaban-ru/pixel-pal/releases/latest";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub download_url: Option<String>,
    pub release_url: String,
    pub notes: String,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

fn parse_semver(v: &str) -> (u32, u32, u32) {
    let clean = v.trim().trim_start_matches('v').trim_start_matches('V');
    let mut parts = clean.split('.').map(|p| {
        p.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn check_for_updates() -> Result<UpdateInfo, String> {
    let output = Command::new("curl.exe")
        .args([
            "-sSL",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: pixel-pal-updater",
            RELEASES_LATEST_API,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run curl: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("GitHub API request failed: {stderr}"));
    }

    let release: GhRelease = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;

    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let latest_version = release.tag_name.trim_start_matches('v').to_string();
    let has_update = parse_semver(&latest_version) > parse_semver(&current_version);

    let download_url = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case("pixel-pal.exe"))
        .map(|a| a.browser_download_url);

    Ok(UpdateInfo {
        current_version,
        latest_version,
        has_update,
        download_url,
        release_url: release.html_url,
        notes: release.body,
    })
}

pub fn install_update(app: AppHandle, download_url: String) -> Result<(), String> {
    if !download_url.starts_with("https://github.com/vaban-ru/pixel-pal/releases/download/") {
        return Err("Untrusted download URL".to_string());
    }

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot determine executable directory".to_string())?;

    let staged_exe: PathBuf = parent_dir.join("pixel-pal.exe.new");
    let staged_str = staged_exe.to_string_lossy().to_string();

    let status = Command::new("curl.exe")
        .args([
            "-sSL",
            "--fail",
            "--max-time",
            "120",
            "-o",
            &staged_str,
            &download_url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Download failed: {e}"))?;

    if !status.success() {
        let _ = fs::remove_file(&staged_exe);
        return Err("Failed to download new release binary".to_string());
    }

    // Verify downloaded binary is a valid PE executable (> 1 MB and starts with "MZ")
    let meta = fs::metadata(&staged_exe).map_err(|e| e.to_string())?;
    if meta.len() < 1_000_000 {
        let _ = fs::remove_file(&staged_exe);
        return Err("Downloaded file is too small or corrupted".to_string());
    }
    let header = fs::read(&staged_exe).map_err(|e| e.to_string())?;
    if header.len() < 2 || header[0] != b'M' || header[1] != b'Z' {
        let _ = fs::remove_file(&staged_exe);
        return Err("Downloaded file is not a valid Windows executable".to_string());
    }

    // Write a tiny self-deleting batch script to replace the running exe and relaunch
    let script_path = std::env::temp_dir().join("pixel-pal-self-update.cmd");
    let exe_str = current_exe.to_string_lossy();
    let script = format!(
        "@echo off\r\n\
         setlocal\r\n\
         for /L %%i in (1,1,20) do (\r\n\
           move /Y \"{staged_str}\" \"{exe_str}\" >nul 2>&1\r\n\
           if not errorlevel 1 goto launched\r\n\
           ping -n 2 127.0.0.1 >nul\r\n\
         )\r\n\
         :launched\r\n\
         start \"\" \"{exe_str}\"\r\n\
         del \"%~f0\" >nul 2>&1\r\n"
    );
    fs::write(&script_path, script).map_err(|e| e.to_string())?;

    Command::new("cmd.exe")
        .args(["/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to launch updater script: {e}"))?;

    // Exit current instance so the helper script can swap the binary and relaunch
    app.exit(0);
    Ok(())
}
