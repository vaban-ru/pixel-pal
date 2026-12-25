use serde::Deserialize;
#[cfg(windows)]
use std::fs;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
use std::path::PathBuf;
use std::process::Command;
use std::sync::{LazyLock, Mutex};

use crate::events::EventBus;
#[cfg(windows)]
use crate::events::AppEvent;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RELEASES_LATEST_API: &str = "https://api.github.com/repos/vaban-ru/pixel-pal/releases/latest";

static LAST_RELEASE_INFO: LazyLock<Mutex<Option<UpdateInfo>>> = LazyLock::new(|| Mutex::new(None));

pub fn cached_release_info() -> Option<UpdateInfo> {
    LAST_RELEASE_INFO.lock().ok().and_then(|g| g.clone())
}

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub title: String,
    pub has_update: bool,
    pub download_url: Option<String>,
    #[cfg(target_os = "macos")]
    pub digest: Option<String>,
    pub release_url: String,
    pub notes: String,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[cfg(target_os = "macos")]
    digest: Option<String>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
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
    let mut curl = Command::new(if cfg!(windows) { "curl.exe" } else { "/usr/bin/curl" });
    #[cfg(windows)]
    curl.creation_flags(CREATE_NO_WINDOW);
    let output = curl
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
    let title = if release.name.trim().is_empty() {
        format!("Pixel Pal v{latest_version}")
    } else {
        release.name.trim().to_string()
    };
    let has_update = parse_semver(&latest_version) > parse_semver(&current_version);

    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(if cfg!(windows) { "pixel-pal.exe" } else { "Pixel-Pal.dmg" }));
    #[cfg(target_os = "macos")]
    let digest = asset.as_ref().and_then(|a| a.digest.clone());
    let download_url = asset.map(|a| a.browser_download_url);

    let info = UpdateInfo {
        current_version,
        latest_version,
        title,
        has_update,
        download_url,
        #[cfg(target_os = "macos")]
        digest,
        release_url: release.html_url,
        notes: release.body,
    };
    if let Ok(mut g) = LAST_RELEASE_INFO.lock() {
        *g = Some(info.clone());
    }
    Ok(info)
}

#[cfg(windows)]
fn escape_cmd_percent(path: &str) -> String {
    path.replace('%', "%%")
}

#[cfg(windows)]
fn build_self_update_script(staged: &str, target: &str) -> String {
    let staged_esc = escape_cmd_percent(staged);
    let target_esc = escape_cmd_percent(target);
    format!(
        "@echo off\r\n\
         @chcp 65001 >nul\r\n\
         setlocal DisableDelayedExpansion\r\n\
         set \"DONE=\"\r\n\
         for /L %%I in (1,1,20) do (\r\n\
           if not defined DONE (\r\n\
             move /Y \"{staged_esc}\" \"{target_esc}\" >nul 2>&1 && (set \"DONE=1\") || ping -n 2 127.0.0.1 >nul\r\n\
           )\r\n\
         )\r\n\
         if defined DONE (start \"\" \"{target_esc}\" & (del \"%~f0\" >nul 2>&1 & exit /b 0)) else (del \"{staged_esc}\" >nul 2>&1 & (del \"%~f0\" >nul 2>&1 & exit /b 1))\r\n"
    )
}

#[cfg(windows)]
fn build_cmd_exec_raw_arg(script_path: &str) -> String {
    format!("/D /S /C \"\"{script_path}\"\"")
}

#[cfg(windows)]
pub fn install_update(bus: &EventBus, download_url: String) -> Result<(), String> {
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

    let meta = fs::metadata(&staged_exe).map_err(|e| e.to_string())?;
    if meta.len() < 1_000_000 {
        let _ = fs::remove_file(&staged_exe);
        return Err("Downloaded file is too small or corrupted".to_string());
    }
    let mut mz = [0u8; 2];
    {
        use std::io::Read;
        let mut f = fs::File::open(&staged_exe).map_err(|e| e.to_string())?;
        if f.read_exact(&mut mz).is_err() || mz != *b"MZ" {
            let _ = fs::remove_file(&staged_exe);
            return Err("Downloaded file is not a valid Windows executable".to_string());
        }
    }

    let script_path = std::env::temp_dir().join("pixel-pal-self-update.cmd");
    let exe_str = current_exe.to_string_lossy();
    let script = build_self_update_script(&staged_str, &exe_str);
    fs::write(&script_path, script).map_err(|e| e.to_string())?;

    Command::new("cmd.exe")
        .raw_arg(build_cmd_exec_raw_arg(&script_path.to_string_lossy()))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed to launch updater script: {e}"))?;

    bus.send(AppEvent::Quit);
    Ok(())
}

#[cfg(target_os = "macos")]
#[path = "macos/update.rs"]
mod mac;

pub fn install_release(bus: &EventBus, info: &UpdateInfo) -> Result<(), String> {
    let url = info.download_url.as_ref().ok_or("Missing release asset")?;
    #[cfg(windows)]
    { install_update(bus, url.clone()) }
    #[cfg(target_os = "macos")]
    { mac::install(bus, info, url) }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn self_update_script_escapes_percent_disables_delayed_expansion_and_quotes_cmd() {
        let staged = r"C:\Users\100%Pro! & (Test)\AppData\Local\Pixel Pal\pixel-pal.exe.new";
        let target = r"C:\Users\100%Pro! & (Test)\AppData\Local\Pixel Pal\pixel-pal.exe";
        let script = build_self_update_script(staged, target);

        assert!(
            script.contains("setlocal DisableDelayedExpansion\r\n"),
            "script must explicitly disable delayed expansion for paths containing '!'"
        );
        assert!(
            script.contains(
                r"C:\Users\100%%Pro! & (Test)\AppData\Local\Pixel Pal\pixel-pal.exe.new"
            ),
            "staged path must escape % as %%"
        );
        assert!(
            script.contains(
                r"C:\Users\100%%Pro! & (Test)\AppData\Local\Pixel Pal\pixel-pal.exe"
            ),
            "target path must escape % as %%"
        );
        assert!(
            !script.to_ascii_lowercase().contains("goto"),
            "script must not use goto after chcp 65001"
        );
        assert!(
            !script.lines().any(|l| l.trim_start().starts_with(':')),
            "script must not contain batch labels"
        );
        let last_line = script.lines().rfind(|l| !l.trim().is_empty()).unwrap();
        assert!(last_line.contains(r#"del "%~f0" >nul 2>&1 & exit /b 0"#));
        assert!(last_line.contains(r#"del "%~f0" >nul 2>&1 & exit /b 1"#));

        let script_path = r"C:\Users\A & B (Test)\AppData\Local\Temp\pixel-pal-self-update.cmd";
        assert_eq!(
            build_cmd_exec_raw_arg(script_path),
            format!("/D /S /C \"\"{script_path}\"\"")
        );
    }
}
