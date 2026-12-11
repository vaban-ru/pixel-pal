//! Lightshot-style screenshots: capture the whole virtual screen with GDI, show it frozen in
//! the full-screen "shot" window where the user selects and annotates a region, then copy the
//! PNG the frontend renders to the clipboard or save it to a file.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::http::{Response, StatusCode};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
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
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

pub const SHOT_WINDOW: &str = "shot";
/// Custom protocol the shot window loads the frozen capture from (`http://pxshot.localhost/...`).
pub const SHOT_PROTOCOL: &str = "pxshot";

struct Capture {
    bmp: Vec<u8>,
}

static CURRENT: Mutex<Option<Capture>> = Mutex::new(None);
static PENDING_START: Mutex<Option<ShotStartPayload>> = Mutex::new(None);
static BUSY: Mutex<bool> = Mutex::new(false);
static LAST_SAVE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static HOTKEY_REGION: Mutex<Option<u32>> = Mutex::new(None);
static HOTKEY_FULL: Mutex<Option<u32>> = Mutex::new(None);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShotRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShotStartPayload {
    pub mode: String,
    pub width: i32,
    pub height: i32,
    /// Monitors in image pixel coordinates.
    pub monitors: Vec<ShotRect>,
    pub cursor_x: i32,
    pub cursor_y: i32,
    /// Changes every capture so the webview never shows a cached image.
    pub nonce: u64,
}

/// Grabs the whole virtual screen (all monitors) as a top-down 32-bit BMP file in memory.
fn capture_virtual_screen() -> Result<(i32, i32, i32, i32, Vec<u8>), String> {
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
        let header_len = 14 + std::mem::size_of::<BITMAPINFOHEADER>();
        let mut bmp = vec![0u8; header_len + pixel_bytes];

        SelectObject(mem_dc, old);
        let lines = GetDIBits(
            mem_dc,
            bitmap,
            0,
            vh as u32,
            Some(bmp[header_len..].as_mut_ptr() as *mut _),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);

        if blt.is_err() || lines == 0 {
            return Err("screen capture failed".into());
        }

        // BMP file header + the same top-down info header GetDIBits used.
        let file_len = bmp.len() as u32;
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[2..6].copy_from_slice(&file_len.to_le_bytes());
        bmp[10..14].copy_from_slice(&(header_len as u32).to_le_bytes());
        let hdr = &info.bmiHeader;
        let ih = &mut bmp[14..header_len];
        ih[0..4].copy_from_slice(&hdr.biSize.to_le_bytes());
        ih[4..8].copy_from_slice(&vw.to_le_bytes());
        ih[8..12].copy_from_slice(&(-vh).to_le_bytes());
        ih[12..14].copy_from_slice(&1u16.to_le_bytes());
        ih[14..16].copy_from_slice(&32u16.to_le_bytes());
        // compression (BI_RGB = 0) and the rest stay zero

        Ok((vx, vy, vw, vh, bmp))
    }
}

/// Serves the current capture to the shot window.
pub fn handle_protocol() -> Response<Vec<u8>> {
    let guard = CURRENT.lock().unwrap();
    match guard.as_ref() {
        Some(cap) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", "image/bmp")
            .header("Cache-Control", "no-store")
            .header("Access-Control-Allow-Origin", "*")
            .body(cap.bmp.clone())
            .unwrap(),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap(),
    }
}

/// Releases Rust's raw BMP copy as soon as the frontend has decoded it into the canvas.
pub fn clear_capture() {
    *CURRENT.lock().unwrap() = None;
}

/// Returns the pending shot payload when the lazily-created shot window finishes booting.
pub fn take_pending_start() -> Option<ShotStartPayload> {
    PENDING_START.lock().unwrap().take()
}

/// Takes a screenshot and opens the selection overlay. `mode` is "region" or "full".
pub fn start(app: &AppHandle, mode: &str) {
    {
        let mut busy = BUSY.lock().unwrap();
        if *busy {
            return;
        }
        *busy = true;
    }
    let app = app.clone();
    let mode = mode.to_string();
    std::thread::spawn(move || {
        if let Err(e) = start_inner(&app, &mode) {
            eprintln!("screenshot failed: {e}");
            *BUSY.lock().unwrap() = false;
        }
    });
}

fn start_inner(app: &AppHandle, mode: &str) -> Result<(), String> {
    // Keep the companion out of the picture.
    let main = app.get_webview_window("main");
    let main_was_visible = main
        .as_ref()
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if main_was_visible {
        if let Some(w) = &main {
            let _ = w.hide();
        }
        std::thread::sleep(Duration::from_millis(140));
    }

    let captured = capture_virtual_screen();

    if main_was_visible {
        if let Some(w) = &main {
            let _ = w.show();
            let _ = app.emit_to("main", "main-visibility", true);
        }
    }
    let (vx, vy, vw, vh, bmp) = captured?;
    *CURRENT.lock().unwrap() = Some(Capture { bmp });

    let monitors = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| ShotRect {
            x: m.position().x - vx,
            y: m.position().y - vy,
            w: m.size().width as i32,
            h: m.size().height as i32,
        })
        .collect::<Vec<_>>();

    let mut cursor = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cursor);
    }

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let payload = ShotStartPayload {
        mode: mode.to_string(),
        width: vw,
        height: vh,
        monitors,
        cursor_x: cursor.x - vx,
        cursor_y: cursor.y - vy,
        nonce,
    };

    if let Some(shot) = app.get_webview_window(SHOT_WINDOW) {
        let _ = shot.set_position(PhysicalPosition::new(vx, vy));
        let _ = shot.set_size(PhysicalSize::new(vw as u32, vh as u32));
        let _ = shot.emit_to(SHOT_WINDOW, "shot-start", &payload);
    } else {
        *PENDING_START.lock().unwrap() = Some(payload);
        let shot = WebviewWindowBuilder::new(
            app,
            SHOT_WINDOW,
            WebviewUrl::App("screenshot.html".into()),
        )
        .title("Pixel Pal Screenshot")
        .resizable(false)
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .visible(false)
        .focused(false)
        .build()
        .map_err(|e| format!("failed to build shot window: {e}"))?;

        let _ = shot.set_position(PhysicalPosition::new(vx, vy));
        let _ = shot.set_size(PhysicalSize::new(vw as u32, vh as u32));
        shot.on_window_event(|event| {
            if matches!(event, WindowEvent::Destroyed) {
                *CURRENT.lock().unwrap() = None;
                *PENDING_START.lock().unwrap() = None;
                *BUSY.lock().unwrap() = false;
            }
        });
    }
    // The frontend shows and focuses the window once the image is drawn.
    Ok(())
}

/// Destroys the screenshot overlay window and drops the capture to reclaim all WebView2 RAM.
pub fn finish(app: &AppHandle) {
    *CURRENT.lock().unwrap() = None;
    *PENDING_START.lock().unwrap() = None;
    if let Some(w) = app.get_webview_window(SHOT_WINDOW) {
        let _ = w.hide();
        // Keep BUSY=true until destroy() completes so rapid re-triggers never race the old window.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            let _ = w.destroy();
            *BUSY.lock().unwrap() = false;
        });
    } else {
        *BUSY.lock().unwrap() = false;
    }
}

/// Places a PNG on the clipboard as both CF_DIB (for most apps) and "PNG" (keeps quality).
pub fn copy_png_to_clipboard(png_bytes: &[u8], owner: Option<HWND>) -> Result<(), String> {
    let decoder = png::Decoder::new(png_bytes);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (frame.width as usize, frame.height as usize);
    let channels = match frame.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return Err("unsupported PNG color type".into()),
    };
    if frame.bit_depth != png::BitDepth::Eight {
        return Err("unsupported PNG bit depth".into());
    }

    // Bottom-up 32-bit BGRA DIB.
    let header_len = std::mem::size_of::<BITMAPINFOHEADER>();
    let mut dib = vec![0u8; header_len + w * h * 4];
    let header = BITMAPINFOHEADER {
        biSize: header_len as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: (w * h * 4) as u32,
        ..Default::default()
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            &header as *const BITMAPINFOHEADER as *const u8,
            dib.as_mut_ptr(),
            header_len,
        );
    }
    let src_stride = frame.line_size;
    for y in 0..h {
        let src_row = &buf[y * src_stride..y * src_stride + w * channels];
        let dst_start = header_len + (h - 1 - y) * w * 4;
        let dst_row = &mut dib[dst_start..dst_start + w * 4];
        for x in 0..w {
            let s = &src_row[x * channels..x * channels + channels];
            let d = &mut dst_row[x * 4..x * 4 + 4];
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = if channels == 4 { s[3] } else { 255 };
        }
    }

    unsafe {
        // Another app may hold the clipboard for a moment: retry briefly.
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
                let _ = put_clipboard_bytes(png_format, png_bytes);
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
    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| format!("GlobalAlloc failed: {e}"))?;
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

/// Shows a Save dialog for the PNG. Returns the saved path, or None when cancelled.
pub fn save_png_dialog(png_bytes: &[u8]) -> Result<Option<String>, String> {
    let name = format!(
        "Screenshot_{}.png",
        chrono_like_timestamp()
    );
    let Some(path) = rfd::FileDialog::new()
        .set_directory(default_save_dir())
        .set_file_name(&name)
        .add_filter("PNG", &["png"])
        .save_file()
    else {
        return Ok(None);
    };
    std::fs::write(&path, png_bytes).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        *LAST_SAVE_DIR.lock().unwrap() = Some(parent.to_path_buf());
    }
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Local time as YYYY-MM-DD_HH-MM-SS without pulling in a date crate.
fn chrono_like_timestamp() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// Handler for the global-shortcut plugin.
pub fn on_shortcut(app: &AppHandle, shortcut: &Shortcut, state: ShortcutState) {
    if state != ShortcutState::Pressed {
        return;
    }
    let id = shortcut.id();
    if *HOTKEY_REGION.lock().unwrap() == Some(id) {
        start(app, "region");
    } else if *HOTKEY_FULL.lock().unwrap() == Some(id) {
        start(app, "full");
    }
}

/// (Re)registers the screenshot hotkeys. Empty strings disable a hotkey.
pub fn apply_hotkeys(app: &AppHandle, region: &str, full: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    *HOTKEY_REGION.lock().unwrap() = None;
    *HOTKEY_FULL.lock().unwrap() = None;

    let mut errors = Vec::new();
    for (combo, slot) in [(region, &HOTKEY_REGION), (full, &HOTKEY_FULL)] {
        let combo = combo.trim();
        if combo.is_empty() {
            continue;
        }
        match combo.parse::<Shortcut>() {
            Ok(sc) => match gs.register(sc) {
                Ok(()) => *slot.lock().unwrap() = Some(sc.id()),
                Err(e) => errors.push(format!("{combo}: {e}")),
            },
            Err(e) => errors.push(format!("{combo}: {e}")),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
