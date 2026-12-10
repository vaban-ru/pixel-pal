use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

use crate::storage::AppSettings;

const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WatcherStatusPayload {
    pub active: bool,
    pub kind: String, // "download" | "process" | ""
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherDonePayload {
    pub kind: String, // "download" | "process"
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardReactionPayload {
    pub kind: String, // "color" | "timestamp"
    pub raw: String,
    pub display: String,
    pub hex_color: Option<String>,
}

const PARTIAL_DOWNLOAD_EXTS: &[&str] = &["crdownload", "part", "opdownload", "download"];

const WATCHED_PROCESSES: &[(&str, &str)] = &[
    ("ffmpeg.exe", "FFmpeg"),
    ("blender.exe", "Blender"),
    ("cargo.exe", "Cargo"),
    ("handbrakecli.exe", "HandBrake"),
    ("handbrake.exe", "HandBrake"),
    ("7z.exe", "7-Zip"),
    ("7zg.exe", "7-Zip"),
    ("winrar.exe", "WinRAR"),
    ("adobe premiere pro.exe", "Premiere Pro"),
    ("afterfx.exe", "After Effects"),
    ("resolve.exe", "DaVinci Resolve"),
];

fn downloads_dir() -> Option<PathBuf> {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile).join("Downloads");
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

fn scan_partial_downloads(dir: &PathBuf) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if PARTIAL_DOWNLOAD_EXTS
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
        {
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            let clean_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&file_name)
                .to_string();
            found.insert(file_name, clean_name);
        }
    }
    found
}

fn scan_watched_processes() -> HashSet<String> {
    let mut running = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return running;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                for &(target, label) in WATCHED_PROCESSES {
                    if exe == target {
                        running.insert(label.to_string());
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    running
}

fn read_short_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            // Read at most 64 UTF-16 code units so we never touch large clipboard blobs
            let mut buf = Vec::with_capacity(64);
            for i in 0..64 {
                let ch = *ptr.add(i);
                if ch == 0 {
                    break;
                }
                buf.push(ch);
            }
            let _ = GlobalUnlock(hmem);
            if buf.len() >= 64 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf).trim().to_string())
        })();
        let _ = CloseClipboard();
        result
    }
}

fn parse_clipboard_reaction(text: &str) -> Option<ClipboardReactionPayload> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }

    // 1. HEX color: #RGB or #RRGGBB
    if let Some(rest) = trimmed.strip_prefix('#') {
        if (rest.len() == 3 || rest.len() == 6) && rest.chars().all(|c| c.is_ascii_hexdigit()) {
            let full_hex = if rest.len() == 3 {
                let mut s = String::from("#");
                for ch in rest.chars() {
                    s.push(ch);
                    s.push(ch);
                }
                s.to_uppercase()
            } else {
                format!("#{}", rest.to_uppercase())
            };
            return Some(ClipboardReactionPayload {
                kind: "color".to_string(),
                raw: trimmed.to_string(),
                display: full_hex.clone(),
                hex_color: Some(full_hex),
            });
        }
    }

    // 2. Unix timestamp: 10 digits (seconds) or 13 digits (milliseconds) between year 2000 and 2100
    if (trimmed.len() == 10 || trimmed.len() == 13) && trimmed.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(val) = trimmed.parse::<i64>() {
            let secs = if trimmed.len() == 13 { val / 1000 } else { val };
            // 2000-01-01 .. 2100-01-01
            if (946_684_800..=4_102_444_800).contains(&secs) {
                return Some(ClipboardReactionPayload {
                    kind: "timestamp".to_string(),
                    raw: trimmed.to_string(),
                    display: secs.to_string(),
                    hex_color: None,
                });
            }
        }
    }

    None
}

pub fn spawn_watcher(app: AppHandle, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || {
        let dl_dir = downloads_dir();
        let mut tracked_downloads: HashMap<String, (String, Instant)> = HashMap::new();
        let mut tracked_procs: HashMap<String, Instant> = HashMap::new();
        let mut last_status = WatcherStatusPayload {
            active: false,
            kind: String::new(),
            name: String::new(),
        };
        let mut last_clip_seq = unsafe { GetClipboardSequenceNumber() };
        let mut tick: u32 = 0;

        loop {
            std::thread::sleep(Duration::from_millis(500));
            tick = tick.wrapping_add(1);

            let (watcher_enabled, clipboard_enabled, dnd) = {
                let s = settings.lock().unwrap();
                (s.watcher_enabled, s.clipboard_helper, s.dnd)
            };

            // 1. Optional clipboard micro-reactions (O(1) sequence check every 500ms)
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq != last_clip_seq {
                last_clip_seq = seq;
                if clipboard_enabled && !dnd {
                    if let Some(text) = read_short_clipboard_text() {
                        if let Some(reaction) = parse_clipboard_reaction(&text) {
                            let _ = app.emit("clipboard-reaction", &reaction);
                        }
                    }
                }
            }

            // 2. Downloads & heavy processes check every ~2.5s
            if tick % 5 != 0 {
                continue;
            }

            if !watcher_enabled {
                tracked_downloads.clear();
                tracked_procs.clear();
                if last_status.active {
                    last_status = WatcherStatusPayload {
                        active: false,
                        kind: String::new(),
                        name: String::new(),
                    };
                    let _ = app.emit("watcher-status", &last_status);
                }
                continue;
            }

            let now = Instant::now();

            // Check partial downloads
            if let Some(ref dir) = dl_dir {
                let current_dl = scan_partial_downloads(dir);
                let finished_dl: Vec<(String, String, Instant)> = tracked_downloads
                    .iter()
                    .filter(|(k, _)| !current_dl.contains_key(*k))
                    .map(|(k, (clean, started))| (k.clone(), clean.clone(), *started))
                    .collect();

                for (key, clean, started) in finished_dl {
                    tracked_downloads.remove(&key);
                    if now.duration_since(started) >= Duration::from_secs(3) && !dnd {
                        let _ = app.emit(
                            "watcher-done",
                            WatcherDonePayload {
                                kind: "download".to_string(),
                                name: clean,
                            },
                        );
                    }
                }

                for (key, clean) in current_dl {
                    tracked_downloads.entry(key).or_insert((clean, now));
                }
            }

            // Check heavy processes
            let current_procs = scan_watched_processes();
            let finished_procs: Vec<(String, Instant)> = tracked_procs
                .iter()
                .filter(|(name, _)| !current_procs.contains(*name))
                .map(|(name, started)| (name.clone(), *started))
                .collect();

            for (name, started) in finished_procs {
                tracked_procs.remove(&name);
                if now.duration_since(started) >= Duration::from_secs(6) && !dnd {
                    let _ = app.emit(
                        "watcher-done",
                        WatcherDonePayload {
                            kind: "process".to_string(),
                            name,
                        },
                    );
                }
            }

            for name in current_procs {
                tracked_procs.entry(name).or_insert(now);
            }

            // Compute active watcher status (show binoculars after 3s of activity)
            let next_status = if let Some((_, (clean, _))) = tracked_downloads
                .iter()
                .find(|(_, (_, started))| now.duration_since(*started) >= Duration::from_secs(3))
            {
                WatcherStatusPayload {
                    active: true,
                    kind: "download".to_string(),
                    name: clean.clone(),
                }
            } else if let Some((proc_name, _)) = tracked_procs
                .iter()
                .find(|(_, started)| now.duration_since(**started) >= Duration::from_secs(4))
            {
                WatcherStatusPayload {
                    active: true,
                    kind: "process".to_string(),
                    name: proc_name.clone(),
                }
            } else {
                WatcherStatusPayload {
                    active: false,
                    kind: String::new(),
                    name: String::new(),
                }
            };

            if next_status != last_status {
                last_status = next_status.clone();
                let _ = app.emit("watcher-status", &last_status);
            }
        }
    });
}
