use serde::Serialize;
use std::collections::{HashMap, HashSet};
#[cfg(windows)]
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::core::{w, PCWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
#[cfg(windows)]
use windows::Win32::Media::Audio::{
    eAll, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ,
    REG_SZ,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
#[cfg(windows)]
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
#[cfg(windows)]
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
#[cfg(windows)]
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
#[cfg(windows)]
use windows::Win32::UI::Input::{GetRawInputDeviceList, RAWINPUTDEVICELIST};

use crate::events::{AppEvent, EventBus};
use crate::storage::AppSettings;

#[cfg(windows)]
const CF_BITMAP: u32 = 2;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;
const MAX_CLIP_UTF16_UNITS: usize = 65_536;
const MAX_CLIP_PNG_BYTES: usize = 24 * 1024 * 1024;

static SELF_CLIP_SEQS: [AtomicU32; 4] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static SELF_CLIP_IDX: AtomicUsize = AtomicUsize::new(0);

/// Lets other modules mark a clipboard write as ours so the clipboard helper ignores it.
/// Tracks the last 4 sequence numbers because `EmptyClipboard()` + `SetClipboardData()` can
/// advance `GetClipboardSequenceNumber()` multiple times in one logical write.
pub fn mark_self_clipboard_change(seq: u32) {
    if seq == 0 {
        return;
    }
    if SELF_CLIP_SEQS.iter().any(|s| s.load(Ordering::Relaxed) == seq) {
        return;
    }
    let slot = SELF_CLIP_IDX.fetch_add(1, Ordering::Relaxed) % SELF_CLIP_SEQS.len();
    SELF_CLIP_SEQS[slot].store(seq, Ordering::Relaxed);
}

/// Returns `true` if `seq` matches any recently marked self-originated clipboard update.
pub fn is_self_clipboard_seq(seq: u32) -> bool {
    seq != 0 && SELF_CLIP_SEQS.iter().any(|s| s.load(Ordering::Relaxed) == seq)
}

/// Marks the current OS clipboard sequence number as written by Pixel Pal itself.
pub fn mark_current_clipboard_as_self() {
    mark_self_clipboard_change(unsafe { GetClipboardSequenceNumber() });
}

/// Copy UTF-8 text to the Windows clipboard reliably without triggering our own clipboard watcher.
#[cfg(windows)]
pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !opened {
            return Err("OpenClipboard failed: clipboard busy".to_string());
        }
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
        // Record our sequence number BEFORE releasing the clipboard lock so the watcher
        // thread cannot observe the new sequence number ahead of SELF_CLIP_SEQS.
        if res.is_ok() {
            mark_self_clipboard_change(GetClipboardSequenceNumber());
        }
        let _ = CloseClipboard();
        if res.is_ok() {
            mark_self_clipboard_change(GetClipboardSequenceNumber());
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

#[derive(Clone, Debug)]
pub enum ClipboardHistoryPayload {
    Text(String),
    Image {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
    EncodedImage(crate::clip_spool::EncodedClipImage),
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

#[cfg_attr(not(windows), allow(dead_code))]
fn expand_env_vars_with<F>(raw: &str, lookup: F) -> String
where
    F: Fn(&str) -> Option<String>,
{
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            if var.is_empty() {
                // Keep literal '%' and advance by 1 so `%%VAR%` still expands `%VAR%`.
                out.push('%');
                rest = after;
            } else if let Some(val) = lookup(var) {
                out.push_str(&val);
                rest = &after[end + 1..];
            } else {
                // Unknown `%FOO%`: do NOT consume the second '%' so `%FOO%BAR%` can expand `%BAR%`.
                out.push('%');
                out.push_str(var);
                rest = &after[end..];
            }
        } else {
            out.push('%');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
}

#[cfg_attr(not(windows), allow(dead_code))]
fn expand_env_vars(raw: &str) -> String {
    expand_env_vars_with(raw, |k| std::env::var(k).ok())
}

#[cfg(windows)]
fn downloads_dir_from_registry() -> Option<PathBuf> {
    let subkey: Vec<u16> =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders\0"
            .encode_utf16()
            .collect();
    let value_name: Vec<u16> = "{374DE290-123F-4565-9164-39C4925E467B}\0"
        .encode_utf16()
        .collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut reg_type = windows::Win32::System::Registry::REG_VALUE_TYPE(0);
        let mut bytes_len: u32 = 0;
        let query_sz = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut bytes_len),
        );
        let result = if query_sz.is_ok()
            && (2..=8192).contains(&bytes_len)
            && bytes_len.is_multiple_of(2)
            && (reg_type == REG_SZ || reg_type == REG_EXPAND_SZ)
        {
            let mut buf = vec![0u16; (bytes_len as usize) / 2];
            let mut reg_type2 = windows::Win32::System::Registry::REG_VALUE_TYPE(0);
            let mut read_len = bytes_len;
            if RegQueryValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                None,
                Some(&mut reg_type2),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut read_len),
            )
            .is_ok()
                && (2..=8192).contains(&read_len)
                && read_len.is_multiple_of(2)
                && (reg_type2 == REG_SZ || reg_type2 == REG_EXPAND_SZ)
            {
                let valid_units = ((read_len as usize) / 2).min(buf.len());
                let slice = &buf[..valid_units];
                let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                let raw = String::from_utf16_lossy(&slice[..len]);
                let trimmed = raw.trim();
                let expanded = if reg_type2 == REG_EXPAND_SZ {
                    expand_env_vars(trimmed)
                } else {
                    trimmed.to_string()
                };
                let p = PathBuf::from(expanded);
                if p.is_dir() {
                    Some(p)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        result
    }
}

fn downloads_dir() -> Option<PathBuf> {
    // Check Registry User Shell Folders and %USERPROFILE%\Downloads FIRST so startup
    // never loads windows.storage.dll (~8.8 MB) via SHGetKnownFolderPath.
    #[cfg(windows)]
    if let Some(p) = downloads_dir_from_registry() {
        return Some(p);
    }
    if let Ok(profile) = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let p = PathBuf::from(profile).join("Downloads");
        if p.is_dir() {
            return Some(p);
        }
    }
    #[cfg(windows)]
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
            let s = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const _));
            if let Some(path_str) = s {
                let p = PathBuf::from(path_str);
                if p.is_dir() {
                    return Some(p);
                }
            }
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
        let is_macos_bundle = cfg!(target_os = "macos")
            && path.extension().is_some_and(|e| e == "download");
        if !path.is_file() && !is_macos_bundle {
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

#[cfg(windows)]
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
    Text {
        text: String,
        total_chars: usize,
        word_count: usize,
    },
    Image {
        width: u32,
        height: u32,
        bgra: Option<Vec<u8>>,
    },
    EncodedImage(crate::clip_spool::EncodedClipImage),
}

fn extract_masked_channel(word: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max_val = mask >> shift;
    if max_val == 0 {
        return 0;
    }
    let raw = (word & mask) >> shift;
    if max_val == 255 {
        raw as u8
    } else {
        ((raw as u64 * 255 + (max_val as u64) / 2) / (max_val as u64)).min(255) as u8
    }
}

/// Safely parses a Windows `CF_DIB` or `CF_DIBV5` byte buffer into top-down 32-bit BGRA pixels.
/// Handles 32-bit (`BI_RGB` & `BI_BITFIELDS`, 40-byte / V4 108-byte / V5 124-byte headers),
/// 24-bit (`BI_RGB` with 4-byte row padding), bottom-up & top-down orientation, and opaque
/// zero-alpha fixup. Never reads outside `dib`.
pub fn parse_dib_to_bgra(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if dib.len() < 40 {
        return None;
    }
    let bi_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if bi_size < 40 || bi_size > dib.len() {
        return None;
    }
    let bi_width = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let bi_height = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    if bi_width <= 0 || bi_height == 0 {
        return None;
    }
    let w = bi_width as u32;
    let h = bi_height.unsigned_abs();
    let top_down = bi_height < 0;
    if !(16..=8192).contains(&w) || !(16..=8192).contains(&h) {
        return None;
    }
    let total_pixels = (w as u64).checked_mul(h as u64)?;
    if total_pixels > 36_000_000 {
        return None;
    }

    let bi_bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let bi_compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let bi_clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;
    let palette_bytes = bi_clr_used.checked_mul(4)?;

    let wi = w as usize;
    let hi = h as usize;
    let dst_stride = wi.checked_mul(4)?;
    let out_len = dst_stride.checked_mul(hi)?;

    match bi_bit_count {
        32 => {
            if bi_compression != 0 && bi_compression != 3 {
                return None;
            }
            let (pixel_offset, r_mask, g_mask, b_mask, a_mask, has_alpha_mask) =
                if bi_compression == 3 {
                    // BI_BITFIELDS: for 40-byte BITMAPINFOHEADER, 3 DWORD masks follow header.
                    // For V2/V3/V4/V5 headers (biSize >= 52), masks live inside the header at 40..56.
                    if dib.len() < 52 {
                        return None;
                    }
                    let rm = u32::from_le_bytes(dib[40..44].try_into().ok()?);
                    let gm = u32::from_le_bytes(dib[44..48].try_into().ok()?);
                    let bm = u32::from_le_bytes(dib[48..52].try_into().ok()?);
                    let (off, am) = if bi_size == 40 {
                        (52usize.checked_add(palette_bytes)?, 0u32)
                    } else {
                        let am = if bi_size >= 56 && dib.len() >= 56 {
                            u32::from_le_bytes(dib[52..56].try_into().ok()?)
                        } else {
                            0
                        };
                        (bi_size.checked_add(palette_bytes)?, am)
                    };
                    (off, rm, gm, bm, am, am != 0)
                } else {
                    (
                        bi_size.checked_add(palette_bytes)?,
                        0x00FF_0000,
                        0x0000_FF00,
                        0x0000_00FF,
                        0xFF00_0000,
                        true,
                    )
                };

            let src_end = pixel_offset.checked_add(out_len)?;
            if src_end > dib.len() {
                return None;
            }
            let pixels = &dib[pixel_offset..src_end];
            let mut bgra = vec![0u8; out_len];

            let standard_bgra =
                r_mask == 0x00FF_0000 && g_mask == 0x0000_FF00 && b_mask == 0x0000_00FF
                    && (!has_alpha_mask || a_mask == 0xFF00_0000);

            let mut any_nonzero_alpha = false;
            for y in 0..hi {
                let dst_y = if top_down { y } else { hi - 1 - y };
                let src_row = &pixels[y * dst_stride..(y + 1) * dst_stride];
                let dst_row = &mut bgra[dst_y * dst_stride..(dst_y + 1) * dst_stride];
                if standard_bgra {
                    dst_row.copy_from_slice(src_row);
                    if !has_alpha_mask {
                        for px in dst_row.as_chunks_mut::<4>().0 {
                            px[3] = 255;
                        }
                        any_nonzero_alpha = true;
                    } else if !any_nonzero_alpha {
                        any_nonzero_alpha = dst_row.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
                    }
                } else {
                    for (spx, dpx) in src_row.as_chunks::<4>().0.iter().zip(dst_row.as_chunks_mut::<4>().0) {
                        let word = u32::from_le_bytes([spx[0], spx[1], spx[2], spx[3]]);
                        dpx[0] = extract_masked_channel(word, b_mask);
                        dpx[1] = extract_masked_channel(word, g_mask);
                        dpx[2] = extract_masked_channel(word, r_mask);
                        let a = if has_alpha_mask {
                            extract_masked_channel(word, a_mask)
                        } else {
                            255
                        };
                        dpx[3] = a;
                        if a != 0 {
                            any_nonzero_alpha = true;
                        }
                    }
                }
            }
            if !any_nonzero_alpha {
                for px in bgra.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            }
            Some((w, h, bgra))
        }
        24 => {
            if bi_compression != 0 {
                return None;
            }
            let pixel_offset = bi_size.checked_add(palette_bytes)?;
            let src_stride = wi.checked_mul(3)?.checked_add(3)? & !3;
            let src_len = src_stride.checked_mul(hi)?;
            let src_end = pixel_offset.checked_add(src_len)?;
            if src_end > dib.len() {
                return None;
            }
            let pixels = &dib[pixel_offset..src_end];
            let mut bgra = vec![0u8; out_len];
            for y in 0..hi {
                let dst_y = if top_down { y } else { hi - 1 - y };
                let src_row = &pixels[y * src_stride..y * src_stride + wi * 3];
                let dst_row = &mut bgra[dst_y * dst_stride..(dst_y + 1) * dst_stride];
                for (spx, dpx) in src_row.as_chunks::<3>().0.iter().zip(dst_row.as_chunks_mut::<4>().0) {
                    dpx[0] = spx[0];
                    dpx[1] = spx[1];
                    dpx[2] = spx[2];
                    dpx[3] = 255;
                }
            }
            Some((w, h, bgra))
        }
        _ => None,
    }
}

#[cfg(windows)]
fn read_dib_format_from_clipboard(format: u32) -> Option<ClipboardSnapshot> {
    unsafe {
        if IsClipboardFormatAvailable(format).is_err() {
            return None;
        }
        let handle = GetClipboardData(format).ok()?;
        let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
        let byte_size = GlobalSize(hmem);
        if byte_size < 40 {
            return None;
        }
        let ptr = GlobalLock(hmem) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr, byte_size);
        let parsed = parse_dib_to_bgra(slice);
        let fallback_dims = if parsed.is_none() {
            let bi_size = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
            let bi_width = i32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]]);
            let bi_height = i32::from_le_bytes([slice[8], slice[9], slice[10], slice[11]]);
            let w = bi_width.unsigned_abs();
            let h = bi_height.unsigned_abs();
            if bi_size >= 40 && w >= 16 && h >= 16 && w <= 20_000 && h <= 20_000 {
                Some((w, h))
            } else {
                None
            }
        } else {
            None
        };
        let _ = GlobalUnlock(hmem);

        if let Some((width, height, bgra)) = parsed {
            Some(ClipboardSnapshot::Image {
                width,
                height,
                bgra: Some(bgra),
            })
        } else {
            fallback_dims.map(|(width, height)| ClipboardSnapshot::Image {
                width,
                height,
                bgra: None,
            })
        }
    }
}

#[inline]
fn fnv1a_step(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Streams a `"PNG"` clipboard payload row-by-row (1-row buffer <= 32 KB) to extract
/// dimensions, incremental FNV-1a hash, and compact premultiplied BGRA thumbnail without
/// ever allocating a full-frame BGRA buffer.
pub(crate) fn encode_png_bytes_streaming(
    mut png_bytes: Vec<u8>,
) -> Option<crate::clip_spool::EncodedClipImage> {
    if png_bytes.len() < 40 || png_bytes.len() > MAX_CLIP_PNG_BYTES {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    let w = info.width;
    let h = info.height;
    let interlaced = info.interlaced;
    let (color_type, _) = reader.output_color_type();
    if !(16..=8192).contains(&w) || !(16..=8192).contains(&h) {
        return None;
    }
    if (w as u64).checked_mul(h as u64)? > 36_000_000 {
        return None;
    }
    let bpp: usize = match color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        _ => return None,
    };

    let mut thumb = crate::clip_spool::StreamingThumbBuilder::new(w, h);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    hash = fnv1a_step(hash, &w.to_le_bytes());
    hash = fnv1a_step(hash, &h.to_le_bytes());
    let row_hash_step = (h / 64).max(1);
    if interlaced {
        const MAX_INTERLACED_BUF_BYTES: usize = 64 * 1024 * 1024;
        let row_bytes = (w as usize).checked_mul(bpp)?;
        let expected_bytes = row_bytes.checked_mul(h as usize)?;
        let buf_len = reader.output_buffer_size();
        if buf_len == 0
            || buf_len > MAX_INTERLACED_BUF_BYTES
            || expected_bytes > MAX_INTERLACED_BUF_BYTES
            || buf_len < expected_bytes
        {
            return None;
        }
        let mut frame_buf = vec![0u8; buf_len];
        let out_info = reader.next_frame(&mut frame_buf).ok()?;
        let frame_bytes = &frame_buf[..out_info.buffer_size()];
        if frame_bytes.len() < expected_bytes {
            return None;
        }
        for y in 0..h {
            let start = (y as usize) * row_bytes;
            let row_slice = &frame_bytes[start..start + row_bytes];
            thumb.push_row_png(y, row_slice, color_type);
            if y.is_multiple_of(row_hash_step) || y + 1 == h {
                hash = fnv1a_step(hash, row_slice);
            }
        }
    } else {
        let mut y = 0u32;
        while let Some(row) = reader.next_row().ok()? {
            if y >= h {
                break;
            }
            let data = row.data();
            thumb.push_row_png(y, data, color_type);
            if y.is_multiple_of(row_hash_step) || y + 1 == h {
                hash = fnv1a_step(hash, data);
            }
            y += 1;
        }
        if y != h {
            return None;
        }
    }

    let (thumb_pbgra, thumb_w, thumb_h) = thumb.finish();
    png_bytes.shrink_to_fit();
    Some(crate::clip_spool::EncodedClipImage {
        width: w,
        height: h,
        hash,
        png_bytes,
        thumb_pbgra,
        thumb_w,
        thumb_h,
    })
}

#[cfg(windows)]
struct BoundedVecWriter<'a> {
    buf: &'a mut Vec<u8>,
    max_bytes: usize,
}

#[cfg(windows)]
impl Write for BoundedVecWriter<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.buf.len().saturating_add(data.len()) > self.max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "encoded PNG exceeded maximum clipboard size",
            ));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Streams a native Win32 `CF_BITMAP` (`HBITMAP`) in 64-row `GetDIBits` chunks directly into
/// a fast RGB/RGBA PNG byte vector + streaming area-box thumbnail.
/// Never calls `GetClipboardData(CF_DIBV5 / CF_DIB)` (preventing `user32!ConvertMemHandle`
/// from pinning a 16–33 MB synthesized DIB in process memory) and never allocates a full-frame `Vec<u8>`.
#[cfg(windows)]
pub fn encode_hbitmap_streaming(hbmp: HBITMAP) -> Option<crate::clip_spool::EncodedClipImage> {
    struct OwnedDc(HDC);
    impl Drop for OwnedDc {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
    }

    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        )
    };
    if got <= 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }
    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    if !(16..=8192).contains(&w) || !(16..=8192).contains(&h) {
        return None;
    }
    if (w as u64).checked_mul(h as u64)? > 36_000_000 {
        return None;
    }

    let mem_dc = OwnedDc(unsafe { CreateCompatibleDC(None) });
    if mem_dc.0.is_invalid() {
        return None;
    }

    let wi = w as usize;
    let row_stride = wi.checked_mul(4)?;
    let fetch_band = |y_top: u32, cur_h: u32, dst: &mut [u8]| -> bool {
        // Positive biHeight => bottom-up scanlines: top-down band [y_top .. y_top + cur_h)
        // maps to bottom-up scanline index `start_scan = h - (y_top + cur_h)`.
        let start_scan = h - (y_top + cur_h);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: h as i32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = unsafe {
            GetDIBits(
                mem_dc.0,
                hbmp,
                start_scan,
                cur_h,
                Some(dst.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        lines == cur_h as i32
    };

    let chunk_rows = 64u32.min(h);
    let mut chunk_buf = vec![0u8; (chunk_rows as usize).checked_mul(row_stride)?];
    if !fetch_band(0, chunk_rows, &mut chunk_buf) {
        return None;
    }

    // GDI BitBlt screenshots leave alpha == 0 everywhere, while opaque 32-bpp DIBs have alpha == 255.
    // Preserve RGBA when a 32-bpp HBITMAP has partial alpha (0 < a < 255) or mixed transparent/opaque pixels.
    let mut preserve_alpha = false;
    if bm.bmBitsPixel == 32 {
        let mut any_zero = false;
        let mut any_nonzero = false;
        let mut any_partial = false;
        let mut inspect_bgra = |slice: &[u8]| -> bool {
            for px in slice.as_chunks::<4>().0 {
                let a = px[3];
                if a == 0 {
                    any_zero = true;
                } else {
                    any_nonzero = true;
                    if a < 255 {
                        any_partial = true;
                    }
                }
                if any_partial || (any_zero && any_nonzero) {
                    return true;
                }
            }
            false
        };
        preserve_alpha = inspect_bgra(&chunk_buf);
        if !preserve_alpha && h > chunk_rows {
            let mut probe_row = vec![0u8; row_stride];
            for probe_y in [h / 2, h - 1] {
                if probe_y >= chunk_rows && fetch_band(probe_y, 1, &mut probe_row)
                    && inspect_bgra(&probe_row) {
                        preserve_alpha = true;
                        break;
                    }
            }
        }
    }

    let mut row_buf = vec![0u8; wi.checked_mul(if preserve_alpha { 4 } else { 3 })?];
    let mut png_bytes = Vec::new();
    let mut thumb = crate::clip_spool::StreamingThumbBuilder::new(w, h);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    hash = fnv1a_step(hash, &w.to_le_bytes());
    hash = fnv1a_step(hash, &h.to_le_bytes());
    let row_hash_step = (h / 64).max(1);

    {
        let bounded = BoundedVecWriter {
            buf: &mut png_bytes,
            max_bytes: MAX_CLIP_PNG_BYTES,
        };
        let mut enc = png::Encoder::new(bounded, w, h);
        enc.set_color(if preserve_alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().ok()?;
        let mut stream = writer.stream_writer_with_size(32 * 1024).ok()?;

        let mut y_top = 0u32;
        while y_top < h {
            let cur_h = 64u32.min(h - y_top);
            if y_top > 0 && !fetch_band(y_top, cur_h, &mut chunk_buf) {
                return None;
            }
            // Reverse rows within the bottom-up chunk to emit exact top-down scanlines.
            for r in (0..cur_h as usize).rev() {
                let y = y_top + (cur_h - 1 - r as u32);
                let src_row = &chunk_buf[r * row_stride..(r + 1) * row_stride];
                if preserve_alpha {
                    for (spx, dpx) in src_row.as_chunks::<4>().0.iter().zip(row_buf.as_chunks_mut::<4>().0) {
                        dpx[0] = spx[2];
                        dpx[1] = spx[1];
                        dpx[2] = spx[0];
                        dpx[3] = spx[3];
                    }
                } else {
                    for (spx, dpx) in src_row.as_chunks::<4>().0.iter().zip(row_buf.as_chunks_mut::<3>().0) {
                        dpx[0] = spx[2];
                        dpx[1] = spx[1];
                        dpx[2] = spx[0];
                    }
                }
                stream.write_all(&row_buf).ok()?;
                thumb.push_row_bgra(y, src_row, !preserve_alpha);
                if y.is_multiple_of(row_hash_step) || y + 1 == h {
                    hash = fnv1a_step(hash, &row_buf);
                }
            }
            y_top += cur_h;
        }
        stream.finish().ok()?;
    }

    drop(chunk_buf);
    drop(row_buf);
    drop(mem_dc);
    if png_bytes.is_empty() || png_bytes.len() > MAX_CLIP_PNG_BYTES {
        return None;
    }
    let (thumb_pbgra, thumb_w, thumb_h) = thumb.finish();
    png_bytes.shrink_to_fit();
    Some(crate::clip_spool::EncodedClipImage {
        width: w,
        height: h,
        hash,
        png_bytes,
        thumb_pbgra,
        thumb_w,
        thumb_h,
    })
}

#[cfg(windows)]
fn read_clipboard_snapshot(expected_seq: u32) -> Option<ClipboardSnapshot> {
    let mut deferred_png_bytes: Option<Vec<u8>> = None;
    let snap = unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| -> Option<ClipboardSnapshot> {
            // 1. Text content (prefer text when present; read up to 64K UTF-16 code units = 128 KB)
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
                if let Ok(handle) = GetClipboardData(CF_UNICODETEXT) {
                    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
                    let byte_size = GlobalSize(hmem);
                    let ptr = GlobalLock(hmem) as *const u16;
                    if !ptr.is_null() {
                        let max_units = (byte_size / 2).min(MAX_CLIP_UTF16_UNITS);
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
                            sample.push(ch);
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
                            let text = String::from_utf16_lossy(&sample);
                            if !text.trim().is_empty() {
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

            // 2. Priority 1: Registered "PNG" format — copy compact PNG bytes and stream-decode
            //    outside the clipboard lock (ZERO CF_DIBV5 synthesis, ZERO full-frame Vec<u8>!).
            let png_fmt = RegisterClipboardFormatW(w!("PNG"));
            if png_fmt != 0 && IsClipboardFormatAvailable(png_fmt).is_ok() {
                if let Ok(handle) = GetClipboardData(png_fmt) {
                    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
                    let byte_size = GlobalSize(hmem);
                    if (40..=MAX_CLIP_PNG_BYTES).contains(&byte_size) {
                        let ptr = GlobalLock(hmem) as *const u8;
                        if !ptr.is_null() {
                            let slice = std::slice::from_raw_parts(ptr, byte_size);
                            deferred_png_bytes = Some(slice.to_vec());
                            let _ = GlobalUnlock(hmem);
                            return None;
                        }
                    }
                }
            }

            // 3. Priority 2: Native CF_BITMAP (2) streamed via 64-row GetDIBits chunks directly into PNG!
            //    Avoids user32!ConvertMemHandle synthesizing & pinning a 16–33 MB CF_DIBV5 HGLOBAL!
            if IsClipboardFormatAvailable(CF_BITMAP).is_ok() {
                if let Ok(handle) = GetClipboardData(CF_BITMAP) {
                    if let Some(encoded) = encode_hbitmap_streaming(HBITMAP(handle.0)) {
                        return Some(ClipboardSnapshot::EncodedImage(encoded));
                    }
                }
            }

            // 4. Priority 3: Fallback CF_DIB / CF_DIBV5 only if neither PNG nor CF_BITMAP worked.
            if let Some(img) = read_dib_format_from_clipboard(CF_DIB) {
                return Some(img);
            }
            if let Some(img) = read_dib_format_from_clipboard(CF_DIBV5) {
                return Some(img);
            }

            None
        })();
        let _ = CloseClipboard();
        result
    };

    if snap.is_some() {
        return snap;
    }
    if let Some(png_bytes) = deferred_png_bytes {
        if let Some(encoded) = encode_png_bytes_streaming(png_bytes) {
            return Some(ClipboardSnapshot::EncodedImage(encoded));
        }
        // Malformed "PNG" format: fall back once to CF_BITMAP / CF_DIB only if clipboard
        // contents have not changed since `expected_seq`.
        unsafe {
            if OpenClipboard(None).is_ok() {
                let fallback = if GetClipboardSequenceNumber() == expected_seq {
                    if IsClipboardFormatAvailable(CF_BITMAP).is_ok() {
                        GetClipboardData(CF_BITMAP)
                            .ok()
                            .and_then(|h| encode_hbitmap_streaming(HBITMAP(h.0)))
                            .map(ClipboardSnapshot::EncodedImage)
                    } else {
                        None
                    }
                    .or_else(|| read_dib_format_from_clipboard(CF_DIB))
                    .or_else(|| read_dib_format_from_clipboard(CF_DIBV5))
                } else {
                    None
                };
                let _ = CloseClipboard();
                return fallback;
            }
        }
    }
    None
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

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SecretKind {
    PrivateKey,
    ApiKey,
    Jwt,
}

fn is_base64url_segment(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'='))
}

fn is_raw_jwt_token(tok: &str) -> bool {
    let mut parts = tok.split('.');
    let (Some(seg1), Some(seg2), Some(seg3), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    seg1.starts_with("eyJ")
        && seg2.starts_with("eyJ")
        && seg1.len() >= 10
        && seg2.len() >= 10
        && seg3.len() >= 10
        && is_base64url_segment(seg1)
        && is_base64url_segment(seg2)
        && is_base64url_segment(seg3)
}

fn is_secret_token_charset(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_api_key_token(tok: &str) -> bool {
    let tok = tok.trim_end_matches('.');
    if tok.len() < 16 {
        return false;
    }

    // AWS Access Key IDs: AKIA / ASIA + 16 uppercase ASCII letters / digits = 20 chars
    if (tok.starts_with("AKIA") || tok.starts_with("ASIA"))
        && tok.len() == 20
        && tok
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return true;
    }

    // Google API key & OAuth access token
    if tok.starts_with("AIza") && tok.len() >= 35 && is_secret_token_charset(tok) {
        return true;
    }
    if tok.starts_with("ya29.")
        && tok.len() >= 24
        && tok
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return true;
    }

    // SendGrid: SG.<part1>.<part2>, len >= 40 containing a second '.'
    if tok.starts_with("SG.")
        && tok.len() >= 40
        && tok[3..].contains('.')
        && tok
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return true;
    }

    // HuggingFace: hf_ (>= 27 total chars, alphanumeric suffix)
    if let Some(rest) = tok.strip_prefix("hf_") {
        if tok.len() >= 27 && rest.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return true;
        }
    }

    // npm: npm_ (>= 30 total chars, alphanumeric suffix)
    if let Some(rest) = tok.strip_prefix("npm_") {
        if tok.len() >= 30 && rest.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return true;
        }
    }

    // PyPI: pypi- (>= 36 chars)
    if tok.starts_with("pypi-") && tok.len() >= 36 && is_secret_token_charset(tok) {
        return true;
    }

    // OpenAI / Anthropic / GitHub prefixes
    let prefixed_20 = [
        "sk-ant-",
        "sk-proj-",
        "sk-svcacct-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
    ];
    if tok.len() >= 20
        && is_secret_token_charset(tok)
        && prefixed_20.iter().any(|p| tok.starts_with(p))
    {
        return true;
    }

    // Stripe / Slack / GitLab prefixes
    let prefixed_16 = [
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "rk_test_",
        "sk-live-",
        "sk-test-",
        "xoxb-",
        "xoxp-",
        "xoxe-",
        "xoxr-",
        "xapp-",
        "glpat-",
    ];
    if tok.len() >= 16
        && is_secret_token_charset(tok)
        && prefixed_16.iter().any(|p| tok.starts_with(p))
    {
        return true;
    }

    // Generic sk- key (>= 32 chars [A-Za-z0-9_-])
    if tok.starts_with("sk-") && tok.len() >= 32 && is_secret_token_charset(tok) {
        return true;
    }

    false
}

fn is_template_placeholder(val: &str) -> bool {
    let v = val.trim();
    v.is_empty()
        || v.starts_with('$')
        || v.starts_with("${")
        || (v.starts_with('<') && v.ends_with('>'))
        || (v.starts_with('%') && v.ends_with('%') && v.len() >= 3)
        || (v.starts_with("{{") && v.ends_with("}}"))
}

fn is_placeholder_value(val: &str) -> bool {
    let v = val.trim();
    if v.len() < 6 || is_template_placeholder(v) {
        return true;
    }
    let low = v.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "null"
            | "none"
            | "true"
            | "false"
            | "undefined"
            | "changeme"
            | "change_me"
            | "change-me"
            | "example"
            | "placeholder"
            | "replace_me"
            | "replace-me"
            | "your_key"
            | "your-key"
            | "your_api_key"
            | "your-api-key"
            | "your_secret"
            | "your-secret"
            | "your_token"
            | "your-token"
            | "your_password"
            | "your-password"
    ) {
        return true;
    }
    let first = low.as_bytes()[0];
    low.bytes().all(|b| b == first)
}

fn has_credential_url(s: &str) -> bool {
    const SCHEMES: &[&str] = &[
        "http://",
        "https://",
        "postgres://",
        "postgresql://",
        "mysql://",
        "mongodb://",
        "mongodb+srv://",
        "redis://",
        "rediss://",
        "amqp://",
        "amqps://",
        "ftp://",
        "sftp://",
    ];
    let low = s.to_ascii_lowercase();
    for scheme in SCHEMES {
        let mut search_from = 0usize;
        while let Some(rel) = low[search_from..].find(scheme) {
            let start = search_from + rel + scheme.len();
            let rest = &s[start..];
            let auth_end = rest
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            '/' | '?' | '#' | '"' | '\'' | '`' | ')' | ']' | '}' | '>' | ',' | ';'
                        )
                })
                .unwrap_or(rest.len());
            let authority = &rest[..auth_end];
            if let Some(at_pos) = authority.rfind('@') {
                let userinfo = &authority[..at_pos];
                let host = &authority[at_pos + 1..];
                if !host.is_empty() {
                    if let Some((_user, pass)) = userinfo.split_once(':') {
                        let pass_trimmed = pass.trim();
                        if !pass_trimmed.is_empty() && !is_template_placeholder(pass_trimmed) {
                            return true;
                        }
                    }
                }
            }
            search_from = start;
        }
    }
    false
}

fn is_sensitive_key_name(raw_key: &str) -> bool {
    let key = raw_key
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .trim();
    if key.is_empty() || key.len() > 64 {
        return false;
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    let compact: String = key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    const SENSITIVE_SUFFIXES: &[&str] = &[
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "SECRETKEY",
        "SECRETACCESSKEY",
        "CLIENTSECRET",
        "APIKEY",
        "APITOKEN",
        "ACCESSTOKEN",
        "AUTHTOKEN",
        "REFRESHTOKEN",
        "BOTTOKEN",
        "SESSIONTOKEN",
        "GITHUBTOKEN",
        "BEARERTOKEN",
        "PRIVATEKEY",
        "SIGNINGKEY",
        "ENCRYPTIONKEY",
        "DATABASEURL",
    ];
    SENSITIVE_SUFFIXES
        .iter()
        .any(|suffix| compact == *suffix || compact.ends_with(suffix))
}

fn is_sensitive_assignment_line(line: &str) -> bool {
    let mut s = line.trim();
    if s.is_empty() || s.starts_with('#') || s.starts_with("//") {
        return false;
    }
    if s.get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("export "))
    {
        s = s[7..].trim_start();
    } else if s
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("set "))
    {
        s = s[4..].trim_start();
    }

    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' && (q == b'"' || q == b'\'') && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }

        if matches!(b, b'"' | b'`')
            || (b == b'\'' && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()))
        {
            in_quote = Some(b);
            i += 1;
            continue;
        }

        let is_sep = b == b'='
            || (b == b':' && !bytes[i + 1..].starts_with(b"//"));
        if !is_sep {
            i += 1;
            continue;
        }

        // Extract LHS key immediately preceding `i` (quoted or bare identifier).
        let mut lhs_end = i;
        while lhs_end > 0 && bytes[lhs_end - 1].is_ascii_whitespace() {
            lhs_end -= 1;
        }
        let lhs = if lhs_end > 0 && matches!(bytes[lhs_end - 1], b'"' | b'\'' | b'`') {
            let q = bytes[lhs_end - 1];
            let mut k = lhs_end - 1;
            while k > 0 {
                k -= 1;
                if bytes[k] == q && (k == 0 || bytes[k - 1] != b'\\') {
                    break;
                }
            }
            if bytes[k] == q && k < lhs_end - 1 {
                &s[k + 1..lhs_end - 1]
            } else {
                ""
            }
        } else {
            let mut lhs_start = lhs_end;
            while lhs_start > 0 {
                let pb = bytes[lhs_start - 1];
                if pb.is_ascii_whitespace()
                    || matches!(
                        pb,
                        b',' | b';' | b'{' | b'}' | b'[' | b']' | b'(' | b')' | b'=' | b':'
                    )
                {
                    break;
                }
                lhs_start -= 1;
            }
            &s[lhs_start..lhs_end]
        };

        // Extract RHS value immediately following `i`, keeping quoted values intact across commas.
        let mut val_start = i + 1;
        while val_start < bytes.len() && bytes[val_start].is_ascii_whitespace() {
            val_start += 1;
        }
        let (val, next_i) = if val_start < bytes.len()
            && matches!(bytes[val_start], b'"' | b'\'' | b'`')
        {
            let q = bytes[val_start];
            let mut j = val_start + 1;
            while j < bytes.len() {
                if bytes[j] == b'\\' && (q == b'"' || q == b'\'') && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == q {
                    break;
                }
                j += 1;
            }
            let slice = &s[val_start + 1..j];
            let advance = if j < bytes.len() && bytes[j] == q {
                j + 1
            } else {
                j
            };
            (slice.trim(), advance)
        } else {
            let mut j = val_start;
            while j < bytes.len() {
                let vb = bytes[j];
                if vb.is_ascii_whitespace()
                    || matches!(vb, b',' | b';' | b'}' | b']' | b')' | b'#')
                {
                    break;
                }
                j += 1;
            }
            (s[val_start..j].trim(), j)
        };

        let lhs_sensitive = is_sensitive_key_name(lhs);
        if lhs_sensitive
            && !val.is_empty()
            && !matches!(val, "{" | "[")
            && !is_placeholder_value(val)
        {
            return true;
        }

        i = if lhs_sensitive {
            next_i.max(i + 1)
        } else {
            i + 1
        };
    }

    false
}

fn is_plausible_bearer_token(tok: &str) -> bool {
    if tok.len() < 16 || is_placeholder_value(tok) {
        return false;
    }
    if !tok.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=' | b'~')
    }) {
        return false;
    }
    let has_non_alpha = tok
        .bytes()
        .any(|b| b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'='));
    let has_mixed_case = tok.bytes().any(|b| b.is_ascii_uppercase())
        && tok.bytes().any(|b| b.is_ascii_lowercase());
    has_non_alpha || has_mixed_case
}

fn scan_auth_header_line(line: &str) -> Option<SecretKind> {
    let low = line.to_ascii_lowercase();
    let bytes = low.as_bytes();
    let mut found_jwt = false;

    // 1. Scan ALL occurrences of `Authorization` headers (plain or JSON-quoted `"Authorization": "Bearer ..."`).
    let mut search_from = 0usize;
    while let Some(rel) = low[search_from..].find("authorization") {
        let pos = search_from + rel;
        let end = pos + "authorization".len();
        search_from = end;

        let boundary_before = pos == 0
            || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
        if !boundary_before {
            continue;
        }

        let mut j = end;
        if j < bytes.len() && matches!(bytes[j], b'"' | b'\'' | b'`') {
            j += 1;
        }
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b':' {
            continue;
        }
        j += 1;
        while j < bytes.len()
            && (bytes[j].is_ascii_whitespace() || matches!(bytes[j], b'"' | b'\'' | b'`'))
        {
            j += 1;
        }

        let rest_low = &low[j..];
        let token_start = if rest_low.starts_with("bearer ") {
            "bearer ".len()
        } else if rest_low.starts_with("basic ") {
            "basic ".len()
        } else if rest_low.starts_with("token ") {
            "token ".len()
        } else if rest_low.starts_with("apikey ") {
            "apikey ".len()
        } else if rest_low.starts_with("api-key ") {
            "api-key ".len()
        } else {
            continue;
        };
        let tok_part = line[j + token_start..].trim_start();
        let tok_end = tok_part
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';' | ')' | '}' | ']')
            })
            .unwrap_or(tok_part.len());
        let tok = &tok_part[..tok_end];
        if tok.len() < 12 || is_placeholder_value(tok) {
            continue;
        }
        if is_raw_jwt_token(tok) {
            found_jwt = true;
        } else {
            return Some(SecretKind::ApiKey);
        }
    }

    // 2. Scan ALL standalone `Bearer <token>` occurrences anywhere on the line.
    let mut bearer_from = 0usize;
    while let Some(rel) = low[bearer_from..].find("bearer ") {
        let pos = bearer_from + rel;
        let after_scheme = pos + "bearer ".len();
        bearer_from = after_scheme;

        let boundary_before = pos == 0
            || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
        if !boundary_before {
            continue;
        }
        let tok_part = line[after_scheme..].trim_start();
        let tok_end = tok_part
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';' | ')' | '}' | ']')
            })
            .unwrap_or(tok_part.len());
        let tok = &tok_part[..tok_end];
        if is_raw_jwt_token(tok) {
            found_jwt = true;
        } else if is_plausible_bearer_token(tok) {
            return Some(SecretKind::ApiKey);
        }
    }

    // 3. Scan API-key / auth-token HTTP headers (plain, curl-quoted, or JSON-quoted).
    const KEY_HEADERS: &[&str] = &["x-api-key", "x-auth-token", "api-key"];
    for hdr in KEY_HEADERS {
        let mut hdr_from = 0usize;
        while let Some(rel) = low[hdr_from..].find(hdr) {
            let pos = hdr_from + rel;
            let end = pos + hdr.len();
            hdr_from = end;

            let boundary_before = pos == 0
                || !(bytes[pos - 1].is_ascii_alphanumeric()
                    || matches!(bytes[pos - 1], b'_' | b'-'));
            if !boundary_before {
                continue;
            }

            let mut j = end;
            if j < bytes.len() && matches!(bytes[j], b'"' | b'\'' | b'`') {
                j += 1;
            }
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() || bytes[j] != b':' {
                continue;
            }
            j += 1;
            while j < bytes.len()
                && (bytes[j].is_ascii_whitespace() || matches!(bytes[j], b'"' | b'\'' | b'`'))
            {
                j += 1;
            }

            let tok_part = &line[j..];
            let tok_end = tok_part
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(c, '"' | '\'' | '`' | ',' | ';' | ')' | '}' | ']')
                })
                .unwrap_or(tok_part.len());
            let tok = &tok_part[..tok_end];
            if tok.len() < 8 || is_placeholder_value(tok) {
                continue;
            }
            if is_raw_jwt_token(tok) {
                found_jwt = true;
            } else {
                return Some(SecretKind::ApiKey);
            }
        }
    }

    if found_jwt {
        Some(SecretKind::Jwt)
    } else {
        None
    }
}

fn scan_secret(text: &str) -> Option<SecretKind> {
    if (text.contains("-----BEGIN ") && text.contains("PRIVATE KEY-----"))
        || text.contains("-----BEGIN PGP PRIVATE KEY BLOCK-----")
        || text.contains("-----END PGP PRIVATE KEY BLOCK-----")
    {
        return Some(SecretKind::PrivateKey);
    }

    let mut found_jwt = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if has_credential_url(trimmed) {
            return Some(SecretKind::ApiKey);
        }

        for word in trimmed.split_whitespace() {
            for tok in word.split(|c: char| {
                matches!(
                    c,
                    '=' | ':' | ',' | ';' | '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}'
                        | '<' | '>' | '&' | '?'
                )
            }) {
                if tok.len() < 16 {
                    continue;
                }
                if is_api_key_token(tok) {
                    return Some(SecretKind::ApiKey);
                }
                if is_raw_jwt_token(tok.trim_end_matches('.')) {
                    found_jwt = true;
                }
            }
        }

        if let Some(kind) = scan_auth_header_line(trimmed) {
            match kind {
                SecretKind::Jwt => found_jwt = true,
                other => return Some(other),
            }
        }

        if is_sensitive_assignment_line(trimmed) {
            return Some(SecretKind::ApiKey);
        }
    }

    if found_jwt {
        Some(SecretKind::Jwt)
    } else {
        None
    }
}

/// Returns `true` if `text` contains any private key, API key/token, credential URL,
/// sensitive `.env`/config secret assignment, or raw JWT token.
pub fn contains_secret(text: &str) -> bool {
    scan_secret(text).is_some()
}

/// Returns `true` if `text` must never be stored in clipboard history (RAM or disk spool).
/// Blocks all secrets and raw JWT tokens.
pub fn should_exclude_from_clipboard_history(text: &str) -> bool {
    contains_secret(text) || parse_jwt(text.trim()).is_some()
}

fn detect_secret(trimmed: &str) -> Option<ClipboardReactionPayload> {
    match scan_secret(trimmed)? {
        SecretKind::PrivateKey => {
            Some(make_clip("secret", "", "private_key".to_string(), None, None))
        }
        SecretKind::ApiKey => Some(make_clip("secret", "", "api_key".to_string(), None, None)),
        SecretKind::Jwt => {
            // Let standalone JWTs fall through to `parse_jwt` for a safe non-leaking expiry reaction;
            // embedded JWTs (e.g. `Authorization: Bearer eyJ...` or multi-line blocks) trigger "secret".
            if parse_jwt(trimmed).is_some() {
                None
            } else {
                Some(make_clip("secret", "", "jwt".to_string(), None, None))
            }
        }
    }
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
    if trimmed.len() < 12 || trimmed.len() > 240 || !trimmed.len().is_multiple_of(4) {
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
        ClipboardSnapshot::Image { width, height, .. } => Some(make_clip(
            "image",
            "",
            format!("{width} × {height} px"),
            None,
            None,
        )),
        ClipboardSnapshot::EncodedImage(img) => Some(make_clip(
            "image",
            "",
            format!("{} × {} px", img.width, img.height),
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

#[cfg(windows)]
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

#[cfg(windows)]
fn query_hid_device_count() -> u32 {
    let mut count = 0u32;
    let sz = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    unsafe {
        let _ = GetRawInputDeviceList(None, &mut count, sz);
    }
    count
}

#[cfg(windows)]
type AudioEnumState = Option<IMMDeviceEnumerator>;
#[cfg(target_os = "macos")]
type AudioEnumState = ();

#[cfg(windows)]
fn query_audio_endpoint_count(enumerator: &mut AudioEnumState) -> Option<u32> {
    unsafe {
        if enumerator.is_none() {
            *enumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
        }
        let en = enumerator.as_ref()?;
        match en.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE) {
            Ok(collection) => collection.GetCount().ok(),
            Err(_) => {
                *enumerator = None;
                None
            }
        }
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

pub fn spawn_watcher(bus: EventBus, settings: Arc<Mutex<AppSettings>>) {
    let _ = std::thread::Builder::new()
        .name("watcher".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
        #[cfg(windows)]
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
        let mut audio_enum: AudioEnumState = Default::default();
        let mut last_audio_count = query_audio_endpoint_count(&mut audio_enum);
        let mut last_device_event_at = Instant::now()
            .checked_sub(Duration::from_secs(10))
            .unwrap_or_else(Instant::now);
        let mut tick: u32 = 0;

        loop {
            std::thread::sleep(Duration::from_millis(500));
            tick = tick.wrapping_add(1);

            let (watcher_enabled, clipboard_enabled, dnd, hk_reg, hk_full) = {
                let s = settings.lock().unwrap();
                (
                    s.watcher_enabled,
                    s.clipboard_helper,
                    s.dnd,
                    s.screenshot_hotkey.clone(),
                    s.screenshot_full_hotkey.clone(),
                )
            };
            #[cfg(not(windows))]
            let _ = (&hk_reg, &hk_full);

            // 1. Clipboard history + optional micro-reactions (O(1) sequence check every 500ms)
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq != last_clip_seq {
                last_clip_seq = seq;
                if is_self_clipboard_seq(seq) {
                    // Ignore our own Copy button writes and claimed kernel PrtSc clears
                } else {
                    #[cfg(windows)]
                    if let Some(full) =
                        crate::screenshot::try_claim_kernel_prtsc_clipboard(&hk_reg, &hk_full)
                    {
                        last_clip_seq = unsafe { GetClipboardSequenceNumber() };
                        bus.send(AppEvent::TakeScreenshot { full });
                        continue;
                    }
                    if let Some(mut snap) = read_clipboard_snapshot(seq) {
                        let reaction_snap = match &mut snap {
                            ClipboardSnapshot::Text { ref text, .. } => {
                                let trimmed = text.trim();
                                if !trimmed.is_empty()
                                    && !should_exclude_from_clipboard_history(text)
                                {
                                    bus.send(AppEvent::ClipboardHistoryAdd(
                                        ClipboardHistoryPayload::Text(text.clone()),
                                    ));
                                }
                                Some(snap)
                            }
                            ClipboardSnapshot::Image {
                                width,
                                height,
                                ref mut bgra,
                            } => {
                                if let Some(pixels) = bgra.take() {
                                    bus.send(AppEvent::ClipboardHistoryAdd(
                                        ClipboardHistoryPayload::Image {
                                            width: *width,
                                            height: *height,
                                            bgra: pixels,
                                        },
                                    ));
                                }
                                Some(snap)
                            }
                            ClipboardSnapshot::EncodedImage(_) => {
                                let ClipboardSnapshot::EncodedImage(img) = snap else {
                                    unreachable!()
                                };
                                let (w, h) = (img.width, img.height);
                                bus.send(AppEvent::ClipboardHistoryAdd(
                                    ClipboardHistoryPayload::EncodedImage(img),
                                ));
                                Some(ClipboardSnapshot::Image {
                                    width: w,
                                    height: h,
                                    bgra: None,
                                })
                            }
                        };
                        if clipboard_enabled && !dnd {
                            if let Some(rs) = reaction_snap {
                                if let Some(reaction) = parse_clipboard_reaction(rs) {
                                    bus.send(AppEvent::ClipboardReaction(reaction));
                                }
                            }
                        }
                    }
                }
            }

            // 2. Downloads, heavy processes, battery & USB devices check every ~2.5s
            if !tick.is_multiple_of(5) {
                continue;
            }

            // Battery & USB/device reactions (lightweight, always-on unless DND)
            if let Some(ev) = battery_mon.poll() {
                if !dnd {
                    bus.send(AppEvent::SystemEvent(ev));
                }
            }

            let cur_drives = query_removable_drives();
            let cur_hid = query_hid_device_count();
            let cur_audio = query_audio_endpoint_count(&mut audio_enum);
            let now_dev = Instant::now();
            let mut dev_ev: Option<SystemEventPayload> = None;

            if let Some(added_drive) = cur_drives.difference(&last_drives).next() {
                dev_ev = Some(SystemEventPayload {
                    kind: "usb_drive_in".to_string(),
                    detail: format!("{added_drive}:"),
                });
            } else if let Some(removed_drive) = last_drives.difference(&cur_drives).next() {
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
                    bus.send(AppEvent::SystemEvent(ev));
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
                    bus.send(AppEvent::WatcherStatus(last_status.clone()));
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
                        bus.send(AppEvent::WatcherDone(WatcherDonePayload {
                            kind: "download".to_string(),
                            name: clean,
                        }));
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
                    bus.send(AppEvent::WatcherDone(WatcherDonePayload {
                        kind: "process".to_string(),
                        name,
                    }));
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
                bus.send(AppEvent::WatcherStatus(last_status.clone()));
            }
        }
    });
}

#[cfg(target_os = "macos")]
include!("macos/watcher.rs");

#[cfg(test)]
mod dib_tests {
    use super::*;

    fn build_header(bi_size: u32, w: i32, h: i32, bpp: u16, comp: u32) -> Vec<u8> {
        let mut buf = vec![0u8; bi_size as usize];
        buf[0..4].copy_from_slice(&bi_size.to_le_bytes());
        buf[4..8].copy_from_slice(&w.to_le_bytes());
        buf[8..12].copy_from_slice(&h.to_le_bytes());
        buf[12..14].copy_from_slice(&1u16.to_le_bytes());
        buf[14..16].copy_from_slice(&bpp.to_le_bytes());
        buf[16..20].copy_from_slice(&comp.to_le_bytes());
        buf
    }

    #[test]
    fn parse_dib_32bit_bottom_up_and_opaque_zero_alpha_fixup() {
        let w = 16u32;
        let h = 16u32;
        let mut dib = build_header(40, w as i32, h as i32, 32, 0); // BI_RGB bottom-up
        // Bottom row (y_dib = 0 -> dst y = 15): blue=10, green=20, red=30, alpha=0
        // Top row (y_dib = 15 -> dst y = 0): blue=200, green=100, red=50, alpha=0
        for dib_y in 0..h {
            for x in 0..w {
                if dib_y == 0 {
                    dib.extend_from_slice(&[10, 20, 30, 0]);
                } else if dib_y == h - 1 {
                    dib.extend_from_slice(&[200, 100, 50, 0]);
                } else {
                    dib.extend_from_slice(&[x as u8, dib_y as u8, 42, 0]);
                }
            }
        }
        let (pw, ph, bgra) = parse_dib_to_bgra(&dib).expect("must parse 32-bit bottom-up DIB");
        assert_eq!((pw, ph), (w, h));
        // Top row in output (dst y = 0) came from dib_y = 15, alpha fixed to 255
        assert_eq!(&bgra[0..4], &[200, 100, 50, 255]);
        // Bottom row in output (dst y = 15) came from dib_y = 0, alpha fixed to 255
        let bot_off = ((h - 1) * w * 4) as usize;
        assert_eq!(&bgra[bot_off..bot_off + 4], &[10, 20, 30, 255]);
    }

    #[test]
    fn parse_dib_32bit_bitfields_v1_and_v5() {
        let w = 16u32;
        let h = 16u32;
        // 1) 40-byte BITMAPINFOHEADER + BI_BITFIELDS (12 bytes of RGB masks after header, RGBA order)
        let mut dib = build_header(40, w as i32, -(h as i32), 32, 3); // top-down
        dib.extend_from_slice(&0x0000_00FFu32.to_le_bytes()); // R in byte 0
        dib.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // G in byte 1
        dib.extend_from_slice(&0x00FF_0000u32.to_le_bytes()); // B in byte 2
        for _ in 0..(w * h) {
            dib.extend_from_slice(&[11, 22, 33, 0]); // R=11, G=22, B=33
        }
        let (pw, ph, bgra) = parse_dib_to_bgra(&dib).expect("must parse V1 BI_BITFIELDS");
        assert_eq!((pw, ph), (w, h));
        assert_eq!(&bgra[0..4], &[33, 22, 11, 255]); // BGRA!

        // 2) 124-byte BITMAPV5HEADER + BI_BITFIELDS (masks embedded inside header at 40..56)
        let mut dib5 = build_header(124, w as i32, -(h as i32), 32, 3);
        dib5[40..44].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
        dib5[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
        dib5[48..52].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
        dib5[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
        for _ in 0..(w * h) {
            dib5.extend_from_slice(&[9, 8, 7, 128]);
        }
        let (pw5, ph5, bgra5) = parse_dib_to_bgra(&dib5).expect("must parse V5 BI_BITFIELDS");
        assert_eq!((pw5, ph5), (w, h));
        assert_eq!(&bgra5[0..4], &[9, 8, 7, 128]); // preserves real non-zero alpha!
    }

    #[test]
    fn parse_dib_24bit_bottom_up_with_dword_row_padding() {
        // Width 17 -> 17*3 = 51 bytes -> padded to 52 bytes per row!
        let w = 17u32;
        let h = 16u32;
        let stride = ((w as usize) * 3 + 3) & !3;
        assert_eq!(stride, 52);
        let mut dib = build_header(40, w as i32, h as i32, 24, 0);
        for dib_y in 0..h {
            for x in 0..w {
                dib.extend_from_slice(&[
                    (x as u8).wrapping_add(1),
                    (dib_y as u8).wrapping_add(2),
                    99,
                ]);
            }
            dib.push(0xAA); // 1 padding byte
        }
        let (pw, ph, bgra) = parse_dib_to_bgra(&dib).expect("must parse 24-bit padded DIB");
        assert_eq!((pw, ph), (w, h));
        // Top-left (dst y=0, x=0) came from dib_y=15, x=0
        assert_eq!(&bgra[0..4], &[1, 17, 99, 255]);
        // Bottom-right (dst y=15, x=16) came from dib_y=0, x=16
        let off = (((h - 1) * w + (w - 1)) * 4) as usize;
        assert_eq!(&bgra[off..off + 4], &[17, 2, 99, 255]);
    }

    #[test]
    fn parse_dib_rejects_truncated_buffer() {
        let mut dib = build_header(40, 64, 64, 32, 0);
        dib.extend_from_slice(&[0u8; 100]); // far too short
        assert!(parse_dib_to_bgra(&dib).is_none());
    }

    #[test]
    fn self_clipboard_seq_ring_tracks_multiple_consecutive_updates() {
        let base = 777_100u32;
        assert!(!is_self_clipboard_seq(base));
        assert!(!is_self_clipboard_seq(base + 1));
        mark_self_clipboard_change(base);
        mark_self_clipboard_change(base + 1);
        assert!(is_self_clipboard_seq(base));
        assert!(is_self_clipboard_seq(base + 1));
        assert!(!is_self_clipboard_seq(0));
    }

    #[cfg(windows)]
    #[test]
    fn encode_hbitmap_streaming_preserves_corners_across_chunks_without_full_frame_vec() {
        use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject};

        let w = 160i32;
        let h = 150i32; // > 2 chunks of 64 rows (64 + 64 + 22)
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB section to populate known corners cleanly
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
            .expect("CreateDIBSection");
        assert!(!bits.is_null());

        // Populate 4 quadrants:
        // top-left = Red (BGRA 0,0,255,255), top-right = Green (0,255,0,255),
        // bottom-left = Blue (255,0,0,255), bottom-right = Yellow (0,255,255,255)
        let slice = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize) };
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                let px = match (y < h / 2, x < w / 2) {
                    (true, true) => [0u8, 0, 255, 255],     // Red
                    (true, false) => [0u8, 255, 0, 255],    // Green
                    (false, true) => [255u8, 0, 0, 255],    // Blue
                    (false, false) => [0u8, 255, 255, 255], // Yellow
                };
                slice[off..off + 4].copy_from_slice(&px);
            }
        }

        let encoded = encode_hbitmap_streaming(hbmp).expect("encode_hbitmap_streaming");
        unsafe {
            let _ = DeleteObject(hbmp);
        }

        assert_eq!((encoded.width, encoded.height), (w as u32, h as u32));
        assert!(encoded.thumb_w > 0 && encoded.thumb_h > 0);
        assert!(!encoded.thumb_pbgra.is_empty());

        // Check thumbnail top-left (Red) and bottom-right (Yellow)
        let tw = encoded.thumb_w as usize;
        let th = encoded.thumb_h as usize;
        assert_eq!(&encoded.thumb_pbgra[0..4], &[0, 0, 255, 255], "thumb TL must be Red");
        let t_br = ((th - 1) * tw + (tw - 1)) * 4;
        assert_eq!(&encoded.thumb_pbgra[t_br..t_br + 4], &[0, 255, 255, 255], "thumb BR must be Yellow");

        // Push into ClipSpool and decode back to BGRA
        let mut spool = crate::clip_spool::ClipSpool::new_for_tests();
        assert!(spool.push_encoded_image(encoded, "12:00".to_string()));
        let (bgra, dw, dh) = spool.get_image_bgra(0).expect("get_image_bgra");
        assert_eq!((dw, dh), (w as u32, h as u32));

        let px_at = |x: usize, y: usize| -> [u8; 4] {
            let off = (y * (w as usize) + x) * 4;
            [bgra[off], bgra[off + 1], bgra[off + 2], bgra[off + 3]]
        };
        assert_eq!(px_at(0, 0), [0, 0, 255, 255], "TL must be Red");
        assert_eq!(px_at(w as usize - 1, 0), [0, 255, 0, 255], "TR must be Green");
        assert_eq!(px_at(0, h as usize - 1), [255, 0, 0, 255], "BL must be Blue");
        assert_eq!(px_at(w as usize - 1, h as usize - 1), [0, 255, 255, 255], "BR must be Yellow");
    }

    #[test]
    fn encode_png_bytes_streaming_expands_indexed_palette_png() {
        let w = 24u32;
        let h = 20u32;
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, w, h);
            enc.set_color(png::ColorType::Indexed);
            enc.set_depth(png::BitDepth::Eight);
            // Palette entry 0 = Red (255, 0, 0), entry 1 = Green (0, 255, 0)
            enc.set_palette(vec![255, 0, 0, 0, 255, 0]);
            let mut writer = enc.write_header().expect("write_header");
            let mut indices = vec![0u8; (w * h) as usize];
            for y in (h / 2)..h {
                for x in 0..w {
                    indices[(y * w + x) as usize] = 1;
                }
            }
            writer.write_image_data(&indices).expect("write_image_data");
        }

        let encoded = encode_png_bytes_streaming(png_bytes).expect("must accept Indexed PNG");
        assert_eq!((encoded.width, encoded.height), (w, h));
        assert!(encoded.thumb_w > 0 && encoded.thumb_h > 0);
        // Top-left thumbnail pixel should be Red (BGRA 0, 0, 255, 255)
        assert_eq!(&encoded.thumb_pbgra[0..4], &[0, 0, 255, 255]);
        // Bottom-right thumbnail pixel should be Green (BGRA 0, 255, 0, 255)
        let br = ((encoded.thumb_h as usize - 1) * encoded.thumb_w as usize + (encoded.thumb_w as usize - 1)) * 4;
        assert_eq!(&encoded.thumb_pbgra[br..br + 4], &[0, 255, 0, 255]);
    }

    #[test]
    fn encode_png_bytes_streaming_decodes_adam7_interlaced_png() {
        use flate2::write::ZlibEncoder;
        use flate2::Compression;
        use std::io::Write as _;

        let w = 16u32;
        let h = 16u32;
        // Build a valid Adam7-interlaced 16x16 RGBA PNG: top half Red, bottom half Blue.
        let passes: [(u32, u32, u32, u32); 7] = [
            (0, 8, 0, 8),
            (4, 8, 0, 8),
            (0, 4, 4, 8),
            (2, 4, 0, 4),
            (0, 2, 2, 4),
            (1, 2, 0, 2),
            (0, 1, 1, 2),
        ];
        let mut raw_idat = Vec::new();
        for (x0, dx, y0, dy) in passes {
            let mut y = y0;
            while y < h {
                raw_idat.push(0u8); // filter type None
                let mut x = x0;
                while x < w {
                    if y < h / 2 {
                        raw_idat.extend_from_slice(&[255, 0, 0, 255]); // Red RGBA
                    } else {
                        raw_idat.extend_from_slice(&[0, 0, 255, 255]); // Blue RGBA
                    }
                    x += dx;
                }
                y += dy;
            }
        }
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
        zlib.write_all(&raw_idat).unwrap();
        let compressed = zlib.finish().unwrap();

        let crc32 = |data: &[u8]| -> u32 {
            let mut crc: u32 = 0xFFFF_FFFF;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    if (crc & 1) != 0 {
                        crc = (crc >> 1) ^ 0xEDB8_8320;
                    } else {
                        crc >>= 1;
                    }
                }
            }
            crc ^ 0xFFFF_FFFF
        };
        let push_chunk = |out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]| {
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            let mut body = Vec::with_capacity(4 + payload.len());
            body.extend_from_slice(tag);
            body.extend_from_slice(payload);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc32(&body).to_be_bytes());
        };

        let mut png_bytes = Vec::new();
        png_bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 1]); // 8-bit RGBA, interlace=Adam7 (1)
        push_chunk(&mut png_bytes, b"IHDR", &ihdr);
        push_chunk(&mut png_bytes, b"IDAT", &compressed);
        push_chunk(&mut png_bytes, b"IEND", &[]);

        let encoded = encode_png_bytes_streaming(png_bytes)
            .expect("must decode Adam7 interlaced PNG cleanly");
        assert_eq!((encoded.width, encoded.height), (w, h));
        assert!(encoded.thumb_w > 0 && encoded.thumb_h > 0);
        // Top-left thumbnail pixel must be Red (BGRA 0, 0, 255, 255)
        assert_eq!(&encoded.thumb_pbgra[0..4], &[0, 0, 255, 255]);
        // Bottom-right thumbnail pixel must be Blue (BGRA 255, 0, 0, 255)
        let br = ((encoded.thumb_h as usize - 1) * encoded.thumb_w as usize
            + (encoded.thumb_w as usize - 1))
            * 4;
        assert_eq!(&encoded.thumb_pbgra[br..br + 4], &[255, 0, 0, 255]);
    }

    #[cfg(windows)]
    #[test]
    fn encode_hbitmap_streaming_preserves_32bpp_translucent_alpha() {
        use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject};

        let w = 32i32;
        let h = 32i32;
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
            .expect("CreateDIBSection");
        let slice = unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize) };
        for (i, px) in slice.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            // Mix transparent (a=0) and translucent (a=128) pixels
            let a = if i % 2 == 0 { 0u8 } else { 128u8 };
            px.copy_from_slice(&[40, 80, 120, a]);
        }

        let encoded = encode_hbitmap_streaming(hbmp).expect("encode translucent HBITMAP");
        unsafe {
            let _ = DeleteObject(hbmp);
        }

        let mut spool = crate::clip_spool::ClipSpool::new_for_tests();
        assert!(spool.push_encoded_image(encoded, "12:00".to_string()));
        let (bgra, dw, dh) = spool.get_image_bgra(0).expect("decode translucent PNG");
        assert_eq!((dw, dh), (w as u32, h as u32));
        assert_eq!(&bgra[0..4], &[40, 80, 120, 0]);
        assert_eq!(&bgra[4..8], &[40, 80, 120, 128]);
    }

    #[test]
    fn expand_env_vars_does_not_consume_second_percent_on_unknown_var() {
        let lookup = |name: &str| match name {
            "KNOWN" => Some("C:\\Users\\Alice".to_string()),
            "USERPROFILE" => Some("C:\\Users\\Bob".to_string()),
            _ => None,
        };
        assert_eq!(
            expand_env_vars_with("%UNKNOWN%KNOWN%\\Downloads", lookup),
            "%UNKNOWNC:\\Users\\Alice\\Downloads"
        );
        assert_eq!(
            expand_env_vars_with("%UNKNOWN_XYZ%%USERPROFILE%\\Downloads", lookup),
            "%UNKNOWN_XYZ%C:\\Users\\Bob\\Downloads"
        );
        assert_eq!(
            expand_env_vars_with("%UNKNOWN%\\Downloads", lookup),
            "%UNKNOWN%\\Downloads"
        );
        assert_eq!(
            expand_env_vars_with("literal 100% path", lookup),
            "literal 100% path"
        );
    }

    #[test]
    fn secret_filter_detects_env_headers_urls_tokens_pgp_and_jwts() {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwiZXhwIjoxOTAwMDAwMDAwfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";
        let must_block = [
            "APP_ENV=prod\nPORT=8080\nDB_PASSWORD=super_secret_pw",
            "export CLIENT_SECRET=\"prod_client_secret_99\"",
            "{\"apiKey\": \"my_super_secret_key_123\"}",
            "Bearer sk_live_51Hxyz1234567890abcdef",
            "curl -H \"Authorization: Bearer sk_live_51Hxyz1234567890abcdef\" https://api.stripe.com/v1/charges",
            "curl -H \"Authorization: Bearer opaque_secret_token_987654\" https://api.example.com",
            "ASIAIOSFODNN7EXAMPLE",
            "AKIAIOSFODNN7EXAMPLE",
            "hf_abcdefghijklmnopqrstuvwxyz12345678",
            "npm_1234567890abcdefghijklmnopqrstuvwxyz",
            "SG.1234567890abcdefghij.1234567890abcdefghijklmno",
            "ya29.a0AfH6SMBx1234567890abcdefghij",
            "pypi-AgEIcHlwaS5vcmcCJDEyMzQ1Njc4LTkwYWItY2RlZi0xMjM0",
            "-----END PGP PRIVATE KEY BLOCK-----",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA",
            "postgres://admin:s3cr3t@db:5432/app",
            "redis://:my_redis_pw@127.0.0.1:6379/0",
            jwt,
        ];
        for sample in must_block {
            assert!(
                contains_secret(sample),
                "contains_secret must detect: {sample}"
            );
            assert!(
                should_exclude_from_clipboard_history(sample),
                "should_exclude_from_clipboard_history must exclude: {sample}"
            );
        }

        // Standalone JWT still produces the safe non-leaking "jwt" micro-reaction
        let reaction = parse_clipboard_reaction(ClipboardSnapshot::Text {
            text: jwt.to_string(),
            total_chars: jwt.len(),
            word_count: 1,
        })
        .expect("standalone JWT should produce safe jwt reaction");
        assert_eq!(reaction.kind, "jwt");
        assert!(reaction.raw.is_empty());
        assert_eq!(reaction.display, "exp:1900000000");

        // Embedded JWT in curl header triggers "secret" reaction
        let embedded_jwt = format!("curl -H \"Authorization: Bearer {jwt}\" https://api.example.com");
        let embedded_reaction = parse_clipboard_reaction(ClipboardSnapshot::Text {
            text: embedded_jwt.clone(),
            total_chars: embedded_jwt.len(),
            word_count: 4,
        })
        .expect("embedded JWT must trigger secret reaction");
        assert_eq!(embedded_reaction.kind, "secret");
        assert_eq!(embedded_reaction.display, "jwt");

        // Safe text & placeholders must NOT be flagged (including Cyrillic UTF-8 text)
        let safe_samples = [
            "Hello, world!",
            "Привет, мир! Это обычный текст.",
            "https://github.com/vaban-ru/pixel-pal",
            "https://user@example.com/no-password",
            "DB_PASSWORD=changeme",
            "API_KEY=example",
            "SECRET=\"\"",
            "AUTH_TOKEN=false",
            "MAX_PASSWORD_LENGTH=128",
            "{\"name\": \"pixel-pal\", \"version\": \"2.1.2\"}",
        ];
        for safe in safe_samples {
            assert!(
                !contains_secret(safe),
                "contains_secret must NOT flag safe text: {safe}"
            );
            assert!(
                !should_exclude_from_clipboard_history(safe),
                "should_exclude_from_clipboard_history must NOT exclude safe text: {safe}"
            );
        }
    }

    #[test]
    fn secret_filter_detects_json_auth_standalone_bearer_and_multi_pair_lines() {
        let must_block = [
            r#""Authorization": "Bearer sk-1234567890abcdef12345678""#,
            r#"{"headers":{"X-Test":"1","Authorization":"Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlMTIzNDU2"}}"#,
            "Bearer ya29.a0AfH6SMB_example_oauth_token_123456",
            "Bearer super_secret_token_value_123456",
            r#"{"user":"alice","note":"hello, world","api_key":"secret_val,with,commas_12345"}"#,
            "ENV=prod OPENAI_API_KEY=sk-proj-1234567890abcdefghij",
            r#"ENV=prod DB_PASSWORD="my,complex,password_99""#,
        ];
        for sample in must_block {
            assert!(
                contains_secret(sample),
                "contains_secret must detect: {sample}"
            );
            assert!(
                should_exclude_from_clipboard_history(sample),
                "should_exclude_from_clipboard_history must exclude: {sample}"
            );
        }

        // Non-secret prose mentioning "Bearer" must NOT false-positive
        let safe = [
            "Bearer of bad news",
            "Bearer token placeholder",
            r#"{"user":"alice","note":"hello, world","api_key":"changeme"}"#,
        ];
        for sample in safe {
            assert!(
                !contains_secret(sample),
                "contains_secret must NOT flag safe text: {sample}"
            );
        }
    }

    #[test]
    fn secret_filter_closes_contraction_header_and_suffix_bypasses() {
        let must_block = [
            r#"curl -H "X-API-Key: my_secret_12345" https://api.example.com"#,
            r#"curl -H 'X-Auth-Token: tok_secret_987654' https://api.example.com"#,
            r#"curl -H "API-Key: prod_api_key_987654" https://api.example.com"#,
            r#"curl -H "Authorization: ApiKey my_apikey_secret_12345" https://api.example.com"#,
            "Here's the config: DB_PASSWORD=super_secret_pw",
            "It's ready: API_TOKEN=prod_api_token_987654",
            "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "BOT_TOKEN=123456:ABC-DEF1234ghIkl-zyx57W2v1u123ew11",
            "GITHUB_TOKEN=custom_github_token_987654321",
            "SESSION_TOKEN=sess_secret_987654321",
            "BEARER_TOKEN=bearer_secret_987654321",
            "SIGNING_KEY=hmac_signing_key_987654",
            "ENCRYPTION_KEY=aes_encryption_key_987654",
        ];
        for sample in must_block {
            assert!(
                contains_secret(sample),
                "contains_secret must detect: {sample}"
            );
            assert!(
                should_exclude_from_clipboard_history(sample),
                "should_exclude_from_clipboard_history must exclude: {sample}"
            );
        }

        let safe = [
            r#"curl -H "X-API-Key: changeme" https://api.example.com"#,
            r#"curl -H 'X-Auth-Token: <token>' https://api.example.com"#,
            "Here's the config: DB_PASSWORD=changeme",
            "Here's a normal sentence without secrets",
        ];
        for sample in safe {
            assert!(
                !contains_secret(sample),
                "contains_secret must NOT flag safe text: {sample}"
            );
        }
    }
}
