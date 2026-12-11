use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE};
use windows::Win32::Media::Audio::{
    eAll, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Input::{GetRawInputDeviceList, RAWINPUTDEVICELIST};

use crate::storage::AppSettings;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

static SELF_CLIP_SEQ: AtomicU32 = AtomicU32::new(0);

/// Lets other modules mark a clipboard write as ours so the clipboard helper ignores it.
pub fn mark_self_clipboard_change(seq: u32) {
    SELF_CLIP_SEQ.store(seq, Ordering::Relaxed);
}

/// Copy UTF-8 text to the Windows clipboard reliably without triggering our own clipboard watcher.
pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))?;
        let res = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| format!("EmptyClipboard failed: {e}"))?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)
                .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
            let ptr = GlobalLock(hmem) as *mut u16;
            if ptr.is_null() {
                let _ = GlobalFree(hmem);
                return Err("GlobalLock returned null".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            if SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_err() {
                let _ = GlobalFree(hmem);
                return Err("SetClipboardData failed".to_string());
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        if res.is_ok() {
            SELF_CLIP_SEQ.store(GetClipboardSequenceNumber(), Ordering::Relaxed);
        }
        res
    }
}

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
    pub kind: String,
    pub raw: String,
    pub display: String,
    pub hex_color: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHistoryPayload {
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemEventPayload {
    pub kind: String,
    pub detail: String,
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

enum ClipboardSnapshot {
    Text { text: String, total_chars: usize, word_count: usize },
    Image { width: u32, height: u32 },
}

fn read_clipboard_snapshot() -> Option<ClipboardSnapshot> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| -> Option<ClipboardSnapshot> {
            // 1. Text content (prefer text when present)
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
                if let Ok(handle) = GetClipboardData(CF_UNICODETEXT) {
                    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
                    let byte_size = GlobalSize(hmem);
                    let ptr = GlobalLock(hmem) as *const u16;
                    if !ptr.is_null() {
                        let max_units = (byte_size / 2).min(32_768);
                        let mut sample = Vec::with_capacity(max_units.min(4096));
                        let mut total_chars = 0usize;
                        let mut word_count = 0usize;
                        let mut in_word = false;
                        for i in 0..max_units {
                            let ch = *ptr.add(i);
                            if ch == 0 {
                                break;
                            }
                            total_chars += 1;
                            if sample.len() < 4096 {
                                sample.push(ch);
                            }
                            let is_ws = ch == 0x20 || ch == 0x09 || ch == 0x0A || ch == 0x0D;
                            if is_ws {
                                in_word = false;
                            } else if !in_word {
                                in_word = true;
                                word_count += 1;
                            }
                        }
                        let _ = GlobalUnlock(hmem);
                        if total_chars > 0 {
                            let text = String::from_utf16_lossy(&sample).trim().to_string();
                            if !text.is_empty() {
                                return Some(ClipboardSnapshot::Text {
                                    text,
                                    total_chars,
                                    word_count,
                                });
                            }
                        }
                    }
                }
            }

            // 2. Screenshot / Bitmap image in clipboard (read only 40-byte BITMAPINFOHEADER)
            if IsClipboardFormatAvailable(CF_DIB).is_ok() {
                if let Ok(handle) = GetClipboardData(CF_DIB) {
                    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
                    if GlobalSize(hmem) >= 40 {
                        let ptr = GlobalLock(hmem) as *const u8;
                        if !ptr.is_null() {
                            let bi_size = u32::from_le_bytes(std::ptr::read_unaligned(ptr as *const [u8; 4]));
                            let bi_width = i32::from_le_bytes(std::ptr::read_unaligned(ptr.add(4) as *const [u8; 4]));
                            let bi_height = i32::from_le_bytes(std::ptr::read_unaligned(ptr.add(8) as *const [u8; 4]));
                            let _ = GlobalUnlock(hmem);
                            let w = bi_width.unsigned_abs();
                            let h = bi_height.unsigned_abs();
                            if bi_size >= 40 && w >= 16 && h >= 16 && w <= 20_000 && h <= 20_000 {
                                return Some(ClipboardSnapshot::Image { width: w, height: h });
                            }
                        }
                    }
                }
            }

            None
        })();
        let _ = CloseClipboard();
        result
    }
}

fn make_clip(
    kind: &str,
    raw: &str,
    display: String,
    hex_color: Option<String>,
    detail: Option<String>,
) -> ClipboardReactionPayload {
    ClipboardReactionPayload {
        kind: kind.to_string(),
        raw: raw.chars().take(64).collect(),
        display,
        hex_color,
        detail,
    }
}

fn parse_color(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() > 48 {
        return None;
    }
    // #RGB, #RRGGBB, #RRGGBBAA
    if let Some(rest) = trimmed.strip_prefix('#') {
        if matches!(rest.len(), 3 | 6 | 8) && rest.chars().all(|c| c.is_ascii_hexdigit()) {
            let (r, g, b, full_hex) = if rest.len() == 3 {
                let bytes: Vec<u8> = rest
                    .chars()
                    .map(|c| {
                        let d = c.to_digit(16).unwrap_or(0) as u8;
                        d * 17
                    })
                    .collect();
                (
                    bytes[0],
                    bytes[1],
                    bytes[2],
                    format!("#{:02X}{:02X}{:02X}", bytes[0], bytes[1], bytes[2]),
                )
            } else {
                let r = u8::from_str_radix(&rest[0..2], 16).ok()?;
                let g = u8::from_str_radix(&rest[2..4], 16).ok()?;
                let b = u8::from_str_radix(&rest[4..6], 16).ok()?;
                (r, g, b, format!("#{}", rest[0..6].to_uppercase()))
            };
            let label = format!("{full_hex} • rgb({r}, {g}, {b})");
            return Some(make_clip("color", trimmed, label, Some(full_hex), None));
        }
    }

    let low = trimmed.to_lowercase();
    // rgb(r, g, b) or rgba(r, g, b, a)
    if (low.starts_with("rgb(") || low.starts_with("rgba(")) && low.ends_with(')') {
        let inner = &low[low.find('(')? + 1..low.len() - 1];
        let parts: Vec<&str> = inner
            .split([',', '/', ' '])
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() == 3 || parts.len() == 4 {
            let r: u8 = parts[0].parse().ok()?;
            let g: u8 = parts[1].parse().ok()?;
            let b: u8 = parts[2].parse().ok()?;
            let hex = format!("#{:02X}{:02X}{:02X}", r, g, b);
            let label = format!("{hex} • rgb({r}, {g}, {b})");
            return Some(make_clip("color", trimmed, label, Some(hex), None));
        }
    }

    // hsl(h, s%, l%) or hsla(...)
    if (low.starts_with("hsl(") || low.starts_with("hsla(")) && low.ends_with(')') {
        let inner = &low[low.find('(')? + 1..low.len() - 1];
        let parts: Vec<&str> = inner
            .split([',', '/', ' '])
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() == 3 || parts.len() == 4 {
            let h: f64 = parts[0].trim_end_matches("deg").parse().ok()?;
            let s: f64 = parts[1].trim_end_matches('%').parse().ok()?;
            let l: f64 = parts[2].trim_end_matches('%').parse().ok()?;
            if (0.0..=360.0).contains(&h) && (0.0..=100.0).contains(&s) && (0.0..=100.0).contains(&l) {
                let s = s / 100.0;
                let l = l / 100.0;
                let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
                let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
                let m = l - c / 2.0;
                let (r1, g1, b1) = match (h as i32) % 360 {
                    0..=59 => (c, x, 0.0),
                    60..=119 => (x, c, 0.0),
                    120..=179 => (0.0, c, x),
                    180..=239 => (0.0, x, c),
                    240..=299 => (x, 0.0, c),
                    _ => (c, 0.0, x),
                };
                let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
                let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
                let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
                let hex = format!("#{:02X}{:02X}{:02X}", r, g, b);
                let label = format!("{hex} • rgb({r}, {g}, {b})");
                return Some(make_clip("color", trimmed, label, Some(hex), None));
            }
        }
    }

    None
}

fn detect_secret(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
        return Some(make_clip("secret", "", "private_key".to_string(), None, None));
    }
    if trimmed.contains('\n') || trimmed.contains(' ') {
        return None;
    }
    let prefixes = [
        "sk-ant-",
        "sk-proj-",
        "sk-live-",
        "sk-test-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "AKIA",
        "AIza",
        "xoxb-",
        "xoxp-",
        "glpat-",
    ];
    if trimmed.len() >= 20 && prefixes.iter().any(|p| trimmed.starts_with(p)) {
        return Some(make_clip("secret", "", "api_key".to_string(), None, None));
    }
    if trimmed.starts_with("sk-") && trimmed.len() >= 32 {
        return Some(make_clip("secret", "", "api_key".to_string(), None, None));
    }
    None
}

fn decode_base64_bytes(input: &str, url_safe: bool) -> Option<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b == b'=' {
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' if !url_safe => 62,
            b'/' if !url_safe => 63,
            b'-' if url_safe => 62,
            b'_' if url_safe => 63,
            _ => return None,
        };
        vals.push(v);
    }
    if vals.len() < 2 {
        return None;
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    let mut i = 0;
    while i + 1 < vals.len() {
        let a = vals[i];
        let b = vals[i + 1];
        out.push((a << 2) | (b >> 4));
        if i + 2 < vals.len() {
            let c = vals[i + 2];
            out.push((b << 4) | (c >> 2));
            if i + 3 < vals.len() {
                let d = vals[i + 3];
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    Some(out)
}

fn parse_jwt(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if !trimmed.starts_with("eyJ") || trimmed.contains(' ') || trimmed.contains('\n') {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 3 || parts[1].len() < 8 {
        return None;
    }
    let payload_bytes = decode_base64_bytes(parts[1], true)?;
    let payload_str = std::str::from_utf8(&payload_bytes).ok()?;
    let val: serde_json::Value = serde_json::from_str(payload_str).ok()?;
    let obj = val.as_object()?;
    let exp = obj.get("exp").and_then(|v| v.as_i64());
    let detail = exp.map(|e| e.to_string());
    let display = if let Some(exp_sec) = exp {
        format!("exp:{exp_sec}")
    } else {
        format!("claims:{}", obj.len())
    };
    Some(make_clip("jwt", "", display, None, detail))
}

fn parse_uuid(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() != 36 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-' {
        return None;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if matches!(idx, 8 | 13 | 18 | 23) {
            continue;
        }
        if !b.is_ascii_hexdigit() {
            return None;
        }
    }
    let ver = (bytes[14] as char).to_ascii_lowercase();
    let detail = if ver == '7' {
        // UUIDv7 embeds 48-bit Unix ms timestamp in the first 12 hex digits
        let hex12: String = trimmed[0..8].to_string() + &trimmed[9..13];
        u64::from_str_radix(&hex12, 16)
            .ok()
            .map(|ms| (ms / 1000).to_string())
    } else {
        None
    };
    Some(make_clip("uuid", trimmed, format!("v{ver}"), None, detail))
}

fn parse_ip(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() < 7 || trimmed.len() > 24 || trimmed.contains(' ') {
        return None;
    }
    let (ip_part, suffix) = if let Some((a, b)) = trimmed.split_once('/') {
        (a, Some(("/", b)))
    } else if let Some((a, b)) = trimmed.split_once(':') {
        (a, Some((":", b)))
    } else {
        (trimmed, None)
    };
    let octets: Vec<u8> = ip_part
        .split('.')
        .map(|p| {
            if p.is_empty() || (p.len() > 1 && p.starts_with('0')) {
                return Err(());
            }
            p.parse::<u8>().map_err(|_| ())
        })
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if octets.len() != 4 {
        return None;
    }
    let scope = if octets[0] == 127 {
        "loopback"
    } else if octets[0] == 10
        || (octets[0] == 192 && octets[1] == 168)
        || (octets[0] == 172 && (16..=31).contains(&octets[1]))
    {
        "lan"
    } else {
        "public"
    };
    let detail = match suffix {
        Some(("/", cidr_str)) => {
            let prefix: u32 = cidr_str.parse().ok()?;
            if prefix > 32 {
                return None;
            }
            let hosts: u64 = if prefix >= 31 {
                1u64 << (32 - prefix)
            } else {
                (1u64 << (32 - prefix)) - 2
            };
            Some(format!("cidr:{prefix}:{hosts}"))
        }
        Some((":", port_str)) => {
            let port: u16 = port_str.parse().ok()?;
            Some(format!("port:{port}"))
        }
        _ => None,
    };
    Some(make_clip("ip", trimmed, scope.to_string(), None, detail))
}

fn parse_cron(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() < 9 || trimmed.len() > 48 || trimmed.contains('\n') {
        return None;
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() != 5 {
        return None;
    }
    let valid_field = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'*' | b'/' | b'-' | b','))
    };
    if !parts.iter().all(|p| valid_field(p)) {
        return None;
    }
    // Must contain at least one '*' so plain numbers don't match
    if !parts.iter().any(|p| p.contains('*')) {
        return None;
    }
    Some(make_clip("cron", trimmed, trimmed.to_string(), None, None))
}

// Safe recursive-descent arithmetic evaluator (+ - * / ^ parentheses)
struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    op_count: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                break;
            }
            let op = self.bytes[self.pos];
            if op == b'+' || op == b'-' {
                self.pos += 1;
                self.op_count += 1;
                let right = self.parse_term()?;
                left = if op == b'+' { left + right } else { left - right };
            } else {
                break;
            }
        }
        Some(left)
    }
    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_power()?;
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                break;
            }
            let op = self.bytes[self.pos];
            if op == b'*' || op == b'/' {
                self.pos += 1;
                self.op_count += 1;
                let right = self.parse_power()?;
                if op == b'/' {
                    if right.abs() < 1e-12 {
                        return None;
                    }
                    left /= right;
                } else {
                    left *= right;
                }
            } else {
                break;
            }
        }
        Some(left)
    }
    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_unary()?;
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'^' {
            self.pos += 1;
            self.op_count += 1;
            let exp = self.parse_power()?;
            if exp.abs() > 100.0 {
                return None;
            }
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }
    fn parse_unary(&mut self) -> Option<f64> {
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
            return Some(-self.parse_unary()?);
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'+' {
            self.pos += 1;
            return self.parse_unary();
        }
        self.parse_primary()
    }
    fn parse_primary(&mut self) -> Option<f64> {
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'(' {
            self.pos += 1;
            let val = self.parse_expr()?;
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos] == b')' {
                self.pos += 1;
                return Some(val);
            }
            return None;
        }
        let start = self.pos;
        let mut dots = 0;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && dots == 0 {
                dots += 1;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        s.parse::<f64>().ok()
    }
}

fn parse_math(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() < 3 || trimmed.len() > 64 || trimmed.contains('\n') {
        return None;
    }
    // Exclude dates like 2026-12-10 or phone numbers like 8-999-123-45-67 (two or more '-' without spaces)
    let dash_count = trimmed.bytes().filter(|&b| b == b'-').count();
    let has_other_op = trimmed
        .bytes()
        .any(|b| matches!(b, b'+' | b'*' | b'/' | b'^'));
    if dash_count >= 2 && !has_other_op && !trimmed.contains(' ') {
        return None;
    }
    let normalized = trimmed.replace('×', "*").replace('÷', "/").replace('=', "");
    let norm = normalized.trim();
    if !norm.bytes().all(|b| {
        b.is_ascii_digit()
            || b.is_ascii_whitespace()
            || matches!(b, b'+' | b'-' | b'*' | b'/' | b'^' | b'(' | b')' | b'.')
    }) {
        return None;
    }
    let mut parser = MathParser {
        bytes: norm.as_bytes(),
        pos: 0,
        op_count: 0,
    };
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() || parser.op_count == 0 || !val.is_finite() {
        return None;
    }
    let formatted = if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{:.4}", val);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    Some(make_clip("math", norm, formatted, None, Some(norm.to_string())))
}

fn detect_shell_danger(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() > 300 {
        return None;
    }
    let low = trimmed.to_lowercase();
    let kind = if low.contains("rm -rf /")
        || low.contains("rm -rf *")
        || low.contains("rm -fr /")
        || low.contains("remove-item") && low.contains("-recurse") && low.contains("-force")
        || low.contains("format c:")
    {
        "rm_rf"
    } else if low.contains("drop table") || low.contains("drop database") || low.contains("truncate table") {
        "drop_db"
    } else if low.contains("git push") && (low.contains("--force") || low.contains(" -f")) {
        "git_force"
    } else if low.contains("git reset --hard") {
        "git_reset"
    } else {
        return None;
    };
    Some(make_clip("shell_danger", "", kind.to_string(), None, None))
}

fn detect_error_trace(trimmed: &str) -> Option<ClipboardReactionPayload> {
    let patterns = [
        "typeerror:",
        "referenceerror:",
        "syntaxerror:",
        "rangeerror:",
        "nullpointerexception",
        "traceback (most recent call last)",
        "panicked at",
        "error[e0",
        "econnrefused",
        "enoent:",
        "err_connection_refused",
        "segmentation fault",
        "unhandledpromiserejection",
        "fatal error:",
    ];
    let low = trimmed.to_lowercase();
    for pat in patterns {
        if low.contains(pat) {
            return Some(make_clip("error", "", pat.to_string(), None, None));
        }
    }
    None
}

fn parse_url(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.contains(' ') || trimmed.contains('\n') || trimmed.len() > 600 {
        return None;
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let host_port = rest.split('/').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("").to_lowercase();
    let path = rest.split_once('/').map(|(_, p)| p).unwrap_or("");
    let low = trimmed.to_lowercase();

    if host == "localhost" || host == "127.0.0.1" {
        let port = host_port.split(':').nth(1).unwrap_or("80");
        return Some(make_clip("url", trimmed, "localhost".to_string(), None, Some(port.to_string())));
    }
    if host == "github.com" || host == "www.github.com" {
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let repo = if segs.len() >= 2 {
            format!("{}/{}", segs[0], segs[1].split('?').next().unwrap_or(segs[1]))
        } else {
            "github.com".to_string()
        };
        return Some(make_clip("url", trimmed, "github".to_string(), None, Some(repo)));
    }
    if host.ends_with("youtube.com") || host == "youtu.be" {
        return Some(make_clip("url", trimmed, "youtube".to_string(), None, None));
    }
    if host.ends_with("stackoverflow.com") {
        return Some(make_clip("url", trimmed, "stackoverflow".to_string(), None, None));
    }
    if host.ends_with("figma.com") {
        return Some(make_clip("url", trimmed, "figma".to_string(), None, None));
    }
    if low.contains("utm_source=") || low.contains("utm_medium=") || low.contains("fbclid=") {
        return Some(make_clip("url", trimmed, "utm".to_string(), None, Some(host)));
    }
    None
}

fn parse_json_snippet(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() < 6 || trimmed.len() > 4096 {
        return None;
    }
    let starts_obj = trimmed.starts_with('{') && trimmed.ends_with('}');
    let starts_arr = trimmed.starts_with('[') && trimmed.ends_with(']');
    if !starts_obj && !starts_arr {
        return None;
    }
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(serde_json::Value::Object(map)) => Some(make_clip(
            "json",
            "",
            "object".to_string(),
            None,
            Some(map.len().to_string()),
        )),
        Ok(serde_json::Value::Array(arr)) => Some(make_clip(
            "json",
            "",
            "array".to_string(),
            None,
            Some(arr.len().to_string()),
        )),
        Err(_) if trimmed.contains("\":") => {
            Some(make_clip("json", "", "invalid".to_string(), None, None))
        }
        _ => None,
    }
}

fn parse_base64(trimmed: &str) -> Option<ClipboardReactionPayload> {
    if trimmed.len() < 12 || trimmed.len() > 240 || trimmed.len() % 4 != 0 {
        return None;
    }
    if trimmed.contains(' ') || trimmed.contains('\n') {
        return None;
    }
    let has_b64_signal = trimmed.ends_with('=')
        || trimmed.contains('+')
        || trimmed.contains('/')
        || (trimmed.bytes().any(|b| b.is_ascii_uppercase())
            && trimmed.bytes().any(|b| b.is_ascii_lowercase())
            && trimmed.bytes().any(|b| b.is_ascii_digit()));
    if !has_b64_signal {
        return None;
    }
    let bytes = decode_base64_bytes(trimmed, false)?;
    if bytes.len() < 4 {
        return None;
    }
    let decoded = std::str::from_utf8(&bytes).ok()?.trim();
    if decoded.len() < 4 || decoded == trimmed {
        return None;
    }
    let printable = decoded
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .count();
    if printable * 100 / decoded.chars().count().max(1) < 95 {
        return None;
    }
    let preview: String = decoded.replace(['\r', '\n'], " ").chars().take(64).collect();
    Some(make_clip("base64", "", preview, None, None))
}

fn parse_clipboard_reaction(snapshot: ClipboardSnapshot) -> Option<ClipboardReactionPayload> {
    match snapshot {
        ClipboardSnapshot::Image { width, height } => Some(make_clip(
            "image",
            "",
            format!("{width} × {height} px"),
            None,
            None,
        )),
        ClipboardSnapshot::Text {
            text,
            total_chars,
            word_count,
        } => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return None;
            }

            // 1. Secrets / private keys FIRST — never display or leak them!
            if let Some(r) = detect_secret(trimmed) {
                return Some(r);
            }

            // 2. Colors (#HEX, rgb(), rgba(), hsl())
            if let Some(r) = parse_color(trimmed) {
                return Some(r);
            }

            // 3. Unix timestamp (10 or 13 digits, 2000..2100)
            if (trimmed.len() == 10 || trimmed.len() == 13)
                && trimmed.chars().all(|c| c.is_ascii_digit())
            {
                if let Ok(val) = trimmed.parse::<i64>() {
                    let secs = if trimmed.len() == 13 { val / 1000 } else { val };
                    if (946_684_800..=4_102_444_800).contains(&secs) {
                        return Some(make_clip("timestamp", trimmed, secs.to_string(), None, None));
                    }
                }
            }

            // 4. JWT token (decodes expiry only, never shows raw token)
            if let Some(r) = parse_jwt(trimmed) {
                return Some(r);
            }

            // 5. Dangerous shell / SQL commands
            if let Some(r) = detect_shell_danger(trimmed) {
                return Some(r);
            }

            // 6. Errors & stack traces
            if let Some(r) = detect_error_trace(trimmed) {
                return Some(r);
            }

            // 7. UUID / GUID (including UUIDv7 timestamp)
            if let Some(r) = parse_uuid(trimmed) {
                return Some(r);
            }

            // 8. IPv4 / CIDR / IP:port
            if let Some(r) = parse_ip(trimmed) {
                return Some(r);
            }

            // 9. Cron schedule (5-field)
            if let Some(r) = parse_cron(trimmed) {
                return Some(r);
            }

            // 10. Quick math expression
            if let Some(r) = parse_math(trimmed) {
                return Some(r);
            }

            // 11. Notable URLs (GitHub, YouTube, StackOverflow, Localhost, Figma, UTM links)
            if let Some(r) = parse_url(trimmed) {
                return Some(r);
            }

            // 12. JSON snippet (validates + counts keys/items or flags syntax error)
            if let Some(r) = parse_json_snippet(trimmed) {
                return Some(r);
            }

            // 13. Base64 decoded preview
            if let Some(r) = parse_base64(trimmed) {
                return Some(r);
            }

            // 14. Lorem ipsum
            if trimmed.to_lowercase().contains("lorem ipsum") {
                return Some(make_clip("lorem", "", "lorem".to_string(), None, None));
            }

            // 15. Large text wall counter (>= 1200 chars)
            if total_chars >= 1200 {
                return Some(make_clip(
                    "long_text",
                    "",
                    total_chars.to_string(),
                    None,
                    Some(word_count.to_string()),
                ));
            }

            None
        }
    }
}

fn query_removable_drives() -> HashSet<char> {
    let mut drives = HashSet::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if (mask & (1 << i)) != 0 {
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
            let dtype = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
            // 2 == DRIVE_REMOVABLE (USB flash / SD card)
            if dtype == 2 {
                drives.insert(letter);
            }
        }
    }
    drives
}

fn query_hid_device_count() -> u32 {
    let mut count = 0u32;
    let sz = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    unsafe {
        let _ = GetRawInputDeviceList(None, &mut count, sz);
    }
    count
}

fn query_audio_endpoint_count() -> Option<u32> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let collection = enumerator
            .EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)
            .ok()?;
        collection.GetCount().ok()
    }
}

struct BatteryMonitor {
    has_battery: bool,
    last_ac: Option<u8>,
    low_notified: bool,
    was_below_95: bool,
    full_notified: bool,
}

impl BatteryMonitor {
    fn new() -> Self {
        let mut st = SYSTEM_POWER_STATUS::default();
        let ok = unsafe { GetSystemPowerStatus(&mut st).is_ok() };
        let has_battery = ok && st.BatteryFlag != 128 && st.BatteryFlag != 255;
        let pct = st.BatteryLifePercent;
        Self {
            has_battery,
            last_ac: if has_battery { Some(st.ACLineStatus) } else { None },
            low_notified: has_battery && pct <= 15 && st.ACLineStatus == 0,
            was_below_95: has_battery && pct <= 95,
            full_notified: has_battery && pct >= 99,
        }
    }

    fn poll(&mut self) -> Option<SystemEventPayload> {
        if !self.has_battery {
            return None;
        }
        let mut st = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut st).is_err() } {
            return None;
        }
        if st.BatteryFlag == 128 || st.BatteryFlag == 255 {
            return None;
        }
        let ac = st.ACLineStatus;
        let pct = st.BatteryLifePercent.min(100);

        if pct <= 95 {
            self.was_below_95 = true;
            self.full_notified = false;
        }
        if pct > 20 || ac == 1 {
            self.low_notified = false;
        }

        if let Some(prev_ac) = self.last_ac {
            if prev_ac == 0 && ac == 1 {
                self.last_ac = Some(ac);
                return Some(SystemEventPayload {
                    kind: "battery_plugged".to_string(),
                    detail: pct.to_string(),
                });
            }
            if prev_ac == 1 && ac == 0 {
                self.last_ac = Some(ac);
                return Some(SystemEventPayload {
                    kind: "battery_unplugged".to_string(),
                    detail: pct.to_string(),
                });
            }
        }
        self.last_ac = Some(ac);

        if ac == 0 && pct <= 15 && !self.low_notified {
            self.low_notified = true;
            return Some(SystemEventPayload {
                kind: "battery_low".to_string(),
                detail: pct.to_string(),
            });
        }
        if ac == 1 && pct >= 99 && self.was_below_95 && !self.full_notified {
            self.full_notified = true;
            return Some(SystemEventPayload {
                kind: "battery_full".to_string(),
                detail: "100".to_string(),
            });
        }
        None
    }
}

pub fn spawn_watcher(app: AppHandle, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let dl_dir = downloads_dir();
        let mut tracked_downloads: HashMap<String, (String, Instant)> = HashMap::new();
        let mut tracked_procs: HashMap<String, Instant> = HashMap::new();
        let mut last_status = WatcherStatusPayload {
            active: false,
            kind: String::new(),
            name: String::new(),
        };
        let mut last_clip_seq = unsafe { GetClipboardSequenceNumber() };
        let mut battery_mon = BatteryMonitor::new();
        let mut last_drives = query_removable_drives();
        let mut last_hid_count = query_hid_device_count();
        let mut last_audio_count = query_audio_endpoint_count();
        let mut last_device_event_at = Instant::now() - Duration::from_secs(10);
        let mut tick: u32 = 0;

        loop {
            std::thread::sleep(Duration::from_millis(500));
            tick = tick.wrapping_add(1);

            let (watcher_enabled, clipboard_enabled, dnd) = {
                let s = settings.lock().unwrap();
                (s.watcher_enabled, s.clipboard_helper, s.dnd)
            };

            // 1. Clipboard history + optional micro-reactions (O(1) sequence check every 500ms)
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq != last_clip_seq {
                last_clip_seq = seq;
                if seq == SELF_CLIP_SEQ.load(Ordering::Relaxed) {
                    // Ignore our own Copy button writes
                } else if let Some(snap) = read_clipboard_snapshot() {
                    if let ClipboardSnapshot::Text { ref text, .. } = snap {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() && detect_secret(trimmed).is_none() {
                            let entry: String = trimmed.chars().take(400).collect();
                            let _ = app.emit(
                                "clipboard-history-add",
                                &ClipboardHistoryPayload { text: entry },
                            );
                        }
                    }
                    if clipboard_enabled && !dnd {
                        if let Some(reaction) = parse_clipboard_reaction(snap) {
                            let _ = app.emit("clipboard-reaction", &reaction);
                        }
                    }
                }
            }

            // 2. Downloads, heavy processes, battery & USB devices check every ~2.5s
            if tick % 5 != 0 {
                continue;
            }

            // Battery & USB/device reactions (lightweight, always-on unless DND)
            if let Some(ev) = battery_mon.poll() {
                if !dnd {
                    let _ = app.emit("system-event", &ev);
                }
            }

            let cur_drives = query_removable_drives();
            let cur_hid = query_hid_device_count();
            let cur_audio = query_audio_endpoint_count();
            let now_dev = Instant::now();
            let mut dev_ev: Option<SystemEventPayload> = None;

            if let Some(&added_drive) = cur_drives.difference(&last_drives).next() {
                dev_ev = Some(SystemEventPayload {
                    kind: "usb_drive_in".to_string(),
                    detail: format!("{added_drive}:"),
                });
            } else if let Some(&removed_drive) = last_drives.difference(&cur_drives).next() {
                dev_ev = Some(SystemEventPayload {
                    kind: "usb_drive_out".to_string(),
                    detail: format!("{removed_drive}:"),
                });
            } else if let (Some(prev_a), Some(cur_a)) = (last_audio_count, cur_audio) {
                if cur_a > prev_a {
                    dev_ev = Some(SystemEventPayload {
                        kind: "audio_device_in".to_string(),
                        detail: String::new(),
                    });
                } else if cur_a < prev_a {
                    dev_ev = Some(SystemEventPayload {
                        kind: "audio_device_out".to_string(),
                        detail: String::new(),
                    });
                }
            } else if cur_hid > last_hid_count {
                dev_ev = Some(SystemEventPayload {
                    kind: "device_connected".to_string(),
                    detail: String::new(),
                });
            } else if cur_hid < last_hid_count {
                dev_ev = Some(SystemEventPayload {
                    kind: "device_disconnected".to_string(),
                    detail: String::new(),
                });
            }

            last_drives = cur_drives;
            last_hid_count = cur_hid;
            if cur_audio.is_some() {
                last_audio_count = cur_audio;
            }

            if let Some(ev) = dev_ev {
                if !dnd && now_dev.duration_since(last_device_event_at) >= Duration::from_secs(4) {
                    last_device_event_at = now_dev;
                    let _ = app.emit("system-event", &ev);
                }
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
