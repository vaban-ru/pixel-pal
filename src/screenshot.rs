//! Pure-Rust Lightshot-style screenshot backend:
//! GDI virtual screen capture, PNG encoding, Windows clipboard (CF_DIB + PNG),
//! Save dialog, and Win32 RegisterHotKey global shortcuts.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    SRCCOPY,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

use crate::win_monitor::MonitorRect;

pub const HOTKEY_ID_REGION: i32 = 1001;
pub const HOTKEY_ID_FULL: i32 = 1002;

static LAST_SAVE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(Clone)]
pub struct ScreenCapture {
    pub vx: i32,
    pub vy: i32,
    pub width: i32,
    pub height: i32,
    /// Top-down 32-bit BGRA pixels (alpha set to 255).
    pub bgra: Vec<u8>,
    /// Monitor rectangles in capture-local pixel coordinates.
    pub monitors: Vec<MonitorRect>,
    pub cursor_x: i32,
    pub cursor_y: i32,
}

/// Captures the whole virtual screen (all monitors) as a top-down 32-bit BGRA buffer.
pub fn capture_virtual_screen() -> Result<ScreenCapture, String> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw <= 0 || vh <= 0 {
            return Err("virtual screen has no size".into());
        }

        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return Err("GetDC failed".into());
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bitmap = CreateCompatibleBitmap(screen_dc, vw, vh);
        let old = SelectObject(mem_dc, bitmap);
        let blt = BitBlt(mem_dc, 0, 0, vw, vh, screen_dc, vx, vy, SRCCOPY | CAPTUREBLT);

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                biHeight: -vh, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let pixel_bytes = (vw as usize) * (vh as usize) * 4;
        let mut bgra = vec![0u8; pixel_bytes];

        SelectObject(mem_dc, old);
        let lines = GetDIBits(
            mem_dc,
            bitmap,
            0,
            vh as u32,
            Some(bgra.as_mut_ptr() as *mut _),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);

        if blt.is_err() || lines == 0 {
            return Err("screen capture failed".into());
        }

        // GDI BitBlt leaves alpha channel at 0 on some surfaces; force opaque 255.
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }

        let monitors = crate::win_monitor::enumerate_monitors()
            .into_iter()
            .map(|m| MonitorRect {
                x: m.x - vx,
                y: m.y - vy,
                w: m.w,
                h: m.h,
            })
            .collect();

        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);

        Ok(ScreenCapture {
            vx,
            vy,
            width: vw,
            height: vh,
            bgra,
            monitors,
            cursor_x: cursor.x - vx,
            cursor_y: cursor.y - vy,
        })
    }
}

/// Encodes a top-down 32-bit BGRA buffer to PNG bytes (RGBA8).
pub fn encode_bgra_to_png(bgra: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for px in bgra.chunks_exact(4) {
        rgba.push(px[2]);
        rgba.push(px[1]);
        rgba.push(px[0]);
        rgba.push(255);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Places a BGRA image (and its PNG encoding) on the Windows clipboard as CF_DIB + "PNG".
pub fn copy_bgra_to_clipboard(
    bgra: &[u8],
    w: u32,
    h: u32,
    owner: Option<HWND>,
) -> Result<(), String> {
    let png_bytes = encode_bgra_to_png(bgra, w, h)?;
    let wi = w as usize;
    let hi = h as usize;
    let header_len = std::mem::size_of::<BITMAPINFOHEADER>();
    let mut dib = vec![0u8; header_len + wi * hi * 4];
    let header = BITMAPINFOHEADER {
        biSize: header_len as u32,
        biWidth: w as i32,
        biHeight: h as i32, // bottom-up DIB for maximum compatibility
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: (wi * hi * 4) as u32,
        ..Default::default()
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            &header as *const BITMAPINFOHEADER as *const u8,
            dib.as_mut_ptr(),
            header_len,
        );
    }
    for y in 0..hi {
        let src = &bgra[y * wi * 4..(y + 1) * wi * 4];
        let dst_start = header_len + (hi - 1 - y) * wi * 4;
        dib[dst_start..dst_start + wi * 4].copy_from_slice(src);
    }

    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(owner.unwrap_or_default()).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !opened {
            return Err("clipboard is busy".into());
        }
        let res = (|| -> Result<(), String> {
            EmptyClipboard().map_err(|e| format!("EmptyClipboard failed: {e}"))?;
            put_clipboard_bytes(CF_DIB.0 as u32, &dib)?;
            let png_format = RegisterClipboardFormatW(w!("PNG"));
            if png_format != 0 {
                let _ = put_clipboard_bytes(png_format, &png_bytes);
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        if res.is_ok() {
            crate::watcher::mark_self_clipboard_change(GetClipboardSequenceNumber());
        }
        res
    }
}

unsafe fn put_clipboard_bytes(format: u32, bytes: &[u8]) -> Result<(), String> {
    let hmem =
        GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| format!("GlobalAlloc failed: {e}"))?;
    let ptr = GlobalLock(hmem) as *mut u8;
    if ptr.is_null() {
        let _ = GlobalFree(hmem);
        return Err("GlobalLock returned null".into());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    let _ = GlobalUnlock(hmem);
    if SetClipboardData(format, HANDLE(hmem.0)).is_err() {
        let _ = GlobalFree(hmem);
        return Err("SetClipboardData failed".into());
    }
    Ok(())
}

fn default_save_dir() -> PathBuf {
    if let Some(dir) = LAST_SAVE_DIR.lock().unwrap().clone() {
        return dir;
    }
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let pictures = base.join("Pictures");
    if pictures.is_dir() {
        pictures
    } else {
        base
    }
}

fn timestamp_filename() -> String {
    let t = unsafe { GetLocalTime() };
    format!(
        "Screenshot_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.png",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// Shows a native Windows Save dialog for the BGRA screenshot. Returns saved path or None if cancelled.
pub fn save_bgra_dialog(bgra: &[u8], w: u32, h: u32) -> Result<Option<String>, String> {
    let png_bytes = encode_bgra_to_png(bgra, w, h)?;
    let name = timestamp_filename();
    let Some(path) = rfd::FileDialog::new()
        .set_directory(default_save_dir())
        .set_file_name(&name)
        .add_filter("PNG", &["png"])
        .save_file()
    else {
        return Ok(None);
    };
    std::fs::write(&path, &png_bytes).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        *LAST_SAVE_DIR.lock().unwrap() = Some(parent.to_path_buf());
    }
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Parses hotkey combo string like "PrintScreen", "Ctrl+Shift+S", "Alt+PrintScreen", "F10" into Win32 (modifiers, vk).
pub fn parse_hotkey(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for raw in trimmed.split('+') {
        let tok = raw.trim().to_ascii_lowercase();
        match tok.as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => mods |= MOD_CONTROL,
            "alt" | "option" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "super" | "win" | "meta" | "cmd" => mods |= MOD_WIN,
            "printscreen" | "prtsc" | "snapshot" | "print" => vk = Some(0x2C),
            "insert" | "ins" => vk = Some(0x2D),
            "delete" | "del" => vk = Some(0x2E),
            "home" => vk = Some(0x24),
            "end" => vk = Some(0x23),
            "pageup" | "pgup" => vk = Some(0x21),
            "pagedown" | "pgdn" => vk = Some(0x22),
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            "backspace" => vk = Some(0x08),
            "pause" | "break" => vk = Some(0x13),
            "scrolllock" => vk = Some(0x91),
            "up" | "arrowup" => vk = Some(0x26),
            "down" | "arrowdown" => vk = Some(0x28),
            "left" | "arrowleft" => vk = Some(0x25),
            "right" | "arrowright" => vk = Some(0x27),
            "minus" => vk = Some(0xBD),
            "equal" => vk = Some(0xBB),
            "bracketleft" => vk = Some(0xDB),
            "bracketright" => vk = Some(0xDD),
            "backslash" => vk = Some(0xDC),
            "semicolon" => vk = Some(0xBA),
            "quote" => vk = Some(0xDE),
            "comma" => vk = Some(0xBC),
            "period" => vk = Some(0xBE),
            "slash" => vk = Some(0xBF),
            "backquote" => vk = Some(0xC0),
            s if s.starts_with("key") && s.len() == 4 => {
                let b = s.as_bytes()[3];
                if b.is_ascii_lowercase() {
                    vk = Some((b - b'a' + b'A') as u32);
                }
            }
            s if s.starts_with("digit") && s.len() == 6 => {
                let b = s.as_bytes()[5];
                if b.is_ascii_digit() {
                    vk = Some(b as u32);
                }
            }
            s if s.starts_with("numpad") && s.len() == 7 => {
                let b = s.as_bytes()[6];
                if b.is_ascii_digit() {
                    vk = Some(0x60 + (b - b'0') as u32);
                }
            }
            s if s.starts_with("num") && s.len() == 4 => {
                let b = s.as_bytes()[3];
                if b.is_ascii_digit() {
                    vk = Some(0x60 + (b - b'0') as u32);
                }
            }
            s if s.starts_with('f') && s.len() >= 2 && s.len() <= 3 => {
                if let Ok(n) = s[1..].parse::<u32>() {
                    if (1..=24).contains(&n) {
                        vk = Some(0x6F + n);
                    }
                }
            }
            s if s.len() == 1 => {
                let b = s.as_bytes()[0];
                if b.is_ascii_lowercase() {
                    vk = Some((b - b'a' + b'A') as u32);
                } else if b.is_ascii_digit() {
                    vk = Some(b as u32);
                } else {
                    match b {
                        b'-' => vk = Some(0xBD),
                        b'=' => vk = Some(0xBB),
                        b'[' => vk = Some(0xDB),
                        b']' => vk = Some(0xDD),
                        b'\\' => vk = Some(0xDC),
                        b';' => vk = Some(0xBA),
                        b'\'' => vk = Some(0xDE),
                        b',' => vk = Some(0xBC),
                        b'.' => vk = Some(0xBE),
                        b'/' => vk = Some(0xBF),
                        b'`' => vk = Some(0xC0),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    vk.map(|v| (mods, v))
}

/// Temporarily unregisters both screenshot hotkeys (e.g. while recording a new shortcut in Settings).
pub fn unregister_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID_REGION);
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID_FULL);
    }
}

/// Registers (or re-registers) both screenshot hotkeys on the main message-loop HWND.
pub fn apply_hotkeys(hwnd: HWND, region: &str, full: &str) -> Result<(), String> {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID_REGION);
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID_FULL);

        let mut errors = Vec::new();
        for (id, combo) in [(HOTKEY_ID_REGION, region), (HOTKEY_ID_FULL, full)] {
            let trimmed = combo.trim();
            if trimmed.is_empty() {
                continue;
            }
            match parse_hotkey(trimmed) {
                Some((mods, vk)) => {
                    if let Err(e) = RegisterHotKey(hwnd, id, mods, vk) {
                        errors.push(format!("{trimmed}: {e}"));
                    }
                }
                None => errors.push(format!("Invalid hotkey: {trimmed}")),
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_and_native_screenshot_hotkeys() {
        let (m1, vk1) = parse_hotkey("Alt+Shift+KeyS").expect("Alt+Shift+KeyS");
        assert_eq!(vk1, b'S' as u32);
        assert!(m1.contains(MOD_ALT) && m1.contains(MOD_SHIFT));

        let (m2, vk2) = parse_hotkey("CommandOrControl+Shift+Digit4").expect("Ctrl+Shift+4");
        assert_eq!(vk2, b'4' as u32);
        assert!(m2.contains(MOD_CONTROL) && m2.contains(MOD_SHIFT));

        let (m3, vk3) = parse_hotkey("PrintScreen").expect("PrintScreen");
        assert_eq!(vk3, 0x2C);
        assert_eq!(m3, MOD_NOREPEAT);

        let (m4, vk4) = parse_hotkey("Alt+F10").expect("Alt+F10");
        assert_eq!(vk4, 0x79);
        assert!(m4.contains(MOD_ALT));
    }
}
