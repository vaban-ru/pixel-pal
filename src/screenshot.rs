//! Pure-Rust Lightshot-style screenshot backend:
//! GDI virtual screen capture, PNG encoding, Windows clipboard (CF_DIB + PNG),
//! Save dialog, and Win32 RegisterHotKey global shortcuts.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    GetObjectW, ReleaseDC, SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
    DIB_RGB_COLORS, HGDIOBJ, SRCCOPY,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetSystemMetrics, PostMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::win_monitor::MonitorRect;

pub const REMINDER: i32 = 1003;
pub const FINDER: i32 = 1004;
pub const HOTKEY_ID_REGION: i32 = 1001;
pub const HOTKEY_ID_FULL: i32 = 1002;

static LAST_SAVE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static LAST_NATIVE_SHOT_HOTKEY_MS: AtomicU64 = AtomicU64::new(0);
static LAST_CLAIMED_PRTSC_SEQ: AtomicU32 = AtomicU32::new(0);

/// Records the tick timestamp when our own native `WM_HOTKEY` screenshot shortcut fired,
/// so the UIPI kernel `PrtSc` clipboard detector ignores any clipboard activity within 450 ms.
pub fn note_native_screenshot_hotkey() {
    LAST_NATIVE_SHOT_HOTKEY_MS.store(unsafe { GetTickCount64() }, Ordering::Relaxed);
}

/// Pure signature matcher for Windows `win32kfull!xxxSnapWindow` full-virtual-screen dumps
/// (occurs when `PrtSc` is pressed while an elevated/UIPI window such as Task Manager has focus).
pub fn is_kernel_prtsc_clipboard_signature(
    owner_is_null: bool,
    formats: &[u32],
    bmp_w: i32,
    bmp_h: i32,
    virt_w: i32,
    virt_h: i32,
) -> bool {
    if !owner_is_null || formats.is_empty() || virt_w <= 0 || virt_h <= 0 {
        return false;
    }
    // Kernel xxxSnapWindow always puts CF_BITMAP (2) first and exposes ONLY GDI bitmap/DIB formats
    // (CF_BITMAP=2, CF_DIB=8, CF_PALETTE=9, CF_DIBV5=17) with zero app/PNG/text formats.
    if formats[0] != 2 {
        return false;
    }
    if !formats.iter().all(|&f| matches!(f, 2 | 8 | 9 | 17)) {
        return false;
    }
    bmp_w == virt_w && bmp_h == virt_h
}

/// Detects and claims a UIPI-bypassed kernel `VK_SNAPSHOT` full-desktop clipboard dump
/// (without ever calling `GetClipboardData(CF_DIB / CF_DIBV5)` so zero 16+ MB DIB synthesis
/// happens in `user32.dll`), empties the unwanted un-cropped dump, and returns `Some(full)`.
pub fn try_claim_kernel_prtsc_clipboard(
    screenshot_hotkey: &str,
    screenshot_full_hotkey: &str,
) -> Option<bool> {
    let reg_parsed = parse_hotkey(screenshot_hotkey);
    let full_parsed = parse_hotkey(screenshot_full_hotkey);

    let is_bare_prtsc = |p: Option<(HOT_KEY_MODIFIERS, u32)>| {
        matches!(p, Some((m, VK_SNAPSHOT_CODE)) if m == MOD_NOREPEAT)
    };
    let is_ctrl_prtsc = |p: Option<(HOT_KEY_MODIFIERS, u32)>| {
        matches!(p, Some((m, VK_SNAPSHOT_CODE)) if m == (MOD_NOREPEAT | MOD_CONTROL))
    };
    let is_alt_prtsc = |p: Option<(HOT_KEY_MODIFIERS, u32)>| {
        matches!(p, Some((m, VK_SNAPSHOT_CODE)) if m.contains(MOD_ALT))
    };

    let reg_bare = is_bare_prtsc(reg_parsed);
    let reg_ctrl = is_ctrl_prtsc(reg_parsed);
    let full_bare = is_bare_prtsc(full_parsed);
    let full_ctrl = is_ctrl_prtsc(full_parsed);
    if !reg_bare && !reg_ctrl && !full_bare && !full_ctrl {
        return None;
    }

    if crate::screenshot_ui::is_open() {
        return None;
    }

    let now_ms = unsafe { GetTickCount64() };
    let last_native = LAST_NATIVE_SHOT_HOTKEY_MS.load(Ordering::Relaxed);
    if last_native != 0 && now_ms.saturating_sub(last_native) < 450 {
        return None;
    }

    // Preserve native Alt+PrtSc active-window capture unless user explicitly bound Alt+PrtSc.
    let alt_down = (unsafe { GetAsyncKeyState(0x12) } as u16 & 0x8000) != 0;
    if alt_down && !is_alt_prtsc(reg_parsed) && !is_alt_prtsc(full_parsed) {
        return None;
    }

    let ctrl_down = (unsafe { GetAsyncKeyState(0x11) } as u16 & 0x8000) != 0;
    let target_full = if ctrl_down && full_ctrl {
        true
    } else if (ctrl_down && reg_ctrl) || reg_bare {
        false
    } else if full_bare {
        true
    } else {
        return None;
    };

    let seq = unsafe { GetClipboardSequenceNumber() };
    if seq == 0
        || crate::watcher::is_self_clipboard_seq(seq)
        || LAST_CLAIMED_PRTSC_SEQ.load(Ordering::Relaxed) == seq
    {
        return None;
    }

    let owner_is_null = match unsafe { GetClipboardOwner() } {
        Ok(h) => h.is_invalid(),
        Err(_) => true,
    };
    if !owner_is_null {
        return None;
    }

    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let mut formats = Vec::with_capacity(8);
        let mut fmt = EnumClipboardFormats(0);
        while fmt != 0 && formats.len() < 16 {
            formats.push(fmt);
            fmt = EnumClipboardFormats(fmt);
        }
        // Only inspect CF_BITMAP (2) via GetObjectW — NEVER call GetClipboardData(CF_DIB / CF_DIBV5)!
        let mut matched = false;
        if formats.first() == Some(&2) && formats.iter().all(|&f| matches!(f, 2 | 8 | 9 | 17)) {
            if let Ok(handle) = GetClipboardData(2) {
                let mut bm = BITMAP::default();
                let got = GetObjectW(
                    HGDIOBJ(handle.0),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some((&mut bm as *mut BITMAP).cast()),
                );
                if got > 0 {
                    let virt_w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
                    let virt_h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
                    matched = is_kernel_prtsc_clipboard_signature(
                        owner_is_null,
                        &formats,
                        bm.bmWidth,
                        bm.bmHeight,
                        virt_w,
                        virt_h,
                    );
                }
            }
        }

        if !matched {
            let _ = CloseClipboard();
            return None;
        }

        // Atomically claim `seq` so WM_CLIPBOARDUPDATE and watcher never double-trigger.
        if LAST_CLAIMED_PRTSC_SEQ.swap(seq, Ordering::SeqCst) == seq {
            let _ = CloseClipboard();
            return None;
        }

        crate::watcher::mark_self_clipboard_change(seq);
        let _ = EmptyClipboard();
        crate::watcher::mark_self_clipboard_change(GetClipboardSequenceNumber());
        let _ = CloseClipboard();
        crate::watcher::mark_self_clipboard_change(GetClipboardSequenceNumber());
    }

    Some(target_full)
}

include!("capture.rs");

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
        if mem_dc.is_invalid() {
            ReleaseDC(HWND::default(), screen_dc);
            return Err("CreateCompatibleDC failed".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                biHeight: -vh, // top-down 32-bit BGRA
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(mem_dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).map_err(
            |e| {
                let _ = DeleteDC(mem_dc);
                ReleaseDC(HWND::default(), screen_dc);
                format!("CreateDIBSection failed: {e}")
            },
        )?;
        if bits.is_null() {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);
            return Err("CreateDIBSection returned null bits".into());
        }

        let old = SelectObject(mem_dc, bitmap);
        let blt = BitBlt(mem_dc, 0, 0, vw, vh, screen_dc, vx, vy, SRCCOPY | CAPTUREBLT);
        let _ = GdiFlush();

        let pixel_bytes = (vw as usize) * (vh as usize) * 4;
        let bgra = if blt.is_ok() {
            let dib_slice = std::slice::from_raw_parts_mut(bits as *mut u8, pixel_bytes);
            // GDI BitBlt leaves alpha channel at 0 on some surfaces; force opaque 255 in-place.
            for px in dib_slice.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            dib_slice.to_vec()
        } else {
            Vec::new()
        };

        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);

        if blt.is_err() {
            return Err("screen capture failed".into());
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

/// Places a BGRA image (and its PNG encoding) on the Windows clipboard as CF_DIB + "PNG".
pub fn copy_bgra_to_clipboard(
    bgra: &[u8],
    w: u32,
    h: u32,
    owner: Option<HWND>,
) -> Result<(), String> {
    let png_bytes = encode_bgra_to_png(bgra, w, h)?;

    let res = unsafe {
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
            // Write BITMAPINFOHEADER + bottom-up flipped rows straight into GlobalAlloc memory
            // (eliminates a duplicate 16.6–33 MB Rust Vec<u8> DIB staging copy).
            put_clipboard_dib(bgra, w, h)?;
            let png_format = RegisterClipboardFormatW(w!("PNG"));
            if png_format != 0 {
                let _ = put_clipboard_bytes(png_format, &png_bytes);
            }
            Ok(())
        })();
        if res.is_ok() {
            crate::watcher::mark_self_clipboard_change(GetClipboardSequenceNumber());
        }
        let _ = CloseClipboard();
        if res.is_ok() {
            crate::watcher::mark_self_clipboard_change(GetClipboardSequenceNumber());
        }
        res
    };
    drop(png_bytes);
    crate::win_monitor::trim_process_memory();
    res
}

unsafe fn put_clipboard_dib(bgra: &[u8], w: u32, h: u32) -> Result<(), String> {
    let wi = w as usize;
    let hi = h as usize;
    let row_bytes = wi.checked_mul(4).ok_or("DIB row overflow")?;
    let img_bytes = row_bytes.checked_mul(hi).ok_or("DIB size overflow")?;
    if bgra.len() < img_bytes {
        return Err("BGRA buffer smaller than dimensions".into());
    }
    let header_len = std::mem::size_of::<BITMAPINFOHEADER>();
    let total_bytes = header_len + img_bytes;
    let header = BITMAPINFOHEADER {
        biSize: header_len as u32,
        biWidth: w as i32,
        biHeight: h as i32, // bottom-up DIB for maximum compatibility
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: img_bytes as u32,
        ..Default::default()
    };

    let hmem =
        GlobalAlloc(GMEM_MOVEABLE, total_bytes).map_err(|e| format!("GlobalAlloc failed: {e}"))?;
    let ptr = GlobalLock(hmem) as *mut u8;
    if ptr.is_null() {
        let _ = GlobalFree(hmem);
        return Err("GlobalLock returned null".into());
    }
    std::ptr::copy_nonoverlapping(
        &header as *const BITMAPINFOHEADER as *const u8,
        ptr,
        header_len,
    );
    for y in 0..hi {
        let src = bgra.as_ptr().add(y * row_bytes);
        let dst = ptr.add(header_len + (hi - 1 - y) * row_bytes);
        std::ptr::copy_nonoverlapping(src, dst, row_bytes);
    }
    let _ = GlobalUnlock(hmem);
    if SetClipboardData(CF_DIB.0 as u32, HANDLE(hmem.0)).is_err() {
        let _ = GlobalFree(hmem);
        return Err("SetClipboardData failed".into());
    }
    Ok(())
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

/// Shows a native Windows Save dialog for pre-encoded PNG bytes. Returns saved path or None if cancelled.
pub fn save_png_dialog(png_bytes: &[u8]) -> Result<Option<String>, String> {
    let name = timestamp_filename();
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

/// Shows a native Windows Save dialog for the BGRA screenshot. Returns saved path or None if cancelled.
pub fn save_bgra_dialog(bgra: &[u8], w: u32, h: u32) -> Result<Option<String>, String> {
    let png_bytes = encode_bgra_to_png(bgra, w, h)?;
    save_png_dialog(&png_bytes)
}

include!("hotkeys.rs");

const VK_SNAPSHOT_CODE: u32 = 0x2C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PrtScLlBinding {
    id: i32,
    mods: u32,
    hwnd: isize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PrtScLlAction {
    PassThrough,
    Swallow,
    FireAndSwallow(PrtScLlBinding),
}

#[derive(Clone, Copy, Default)]
struct PrtScLlState {
    down_at: Option<Instant>,
    passthrough_down: Option<Instant>,
}

impl PrtScLlState {
    fn handle_event(
        &mut self,
        is_down: bool,
        is_up: bool,
        matched: Option<PrtScLlBinding>,
        now: Instant,
    ) -> PrtScLlAction {
        if is_down {
            let Some(binding) = matched else {
                self.down_at = None;
                self.passthrough_down = Some(now);
                return PrtScLlAction::PassThrough;
            };
            self.passthrough_down = None;
            let already = self
                .down_at
                .is_some_and(|t| now.duration_since(t) < PRTSC_DOWN_TTL);
            self.down_at = Some(now);
            if already {
                return PrtScLlAction::Swallow;
            }
            return PrtScLlAction::FireAndSwallow(binding);
        }

        if is_up {
            if self
                .passthrough_down
                .take()
                .is_some_and(|t| now.duration_since(t) < PRTSC_DOWN_TTL)
            {
                self.down_at = None;
                return PrtScLlAction::PassThrough;
            }
            let saw_down = self
                .down_at
                .take()
                .is_some_and(|t| now.duration_since(t) < PRTSC_DOWN_TTL);
            if saw_down {
                return PrtScLlAction::Swallow;
            }
            if let Some(binding) = matched {
                return PrtScLlAction::FireAndSwallow(binding);
            }
            return PrtScLlAction::PassThrough;
        }

        PrtScLlAction::PassThrough
    }
}

thread_local! {
    static PRTSC_LL_BINDINGS: std::cell::RefCell<Vec<PrtScLlBinding>> = const { std::cell::RefCell::new(Vec::new()) };
    static PRTSC_LL_HOOK: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static PRTSC_DOWN_AT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    static PRTSC_PASSTHROUGH_DOWN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

// Generous expiry only for genuinely lost KEYUP events across Win+L / UAC transitions.
const PRTSC_DOWN_TTL: Duration = Duration::from_secs(15);

fn is_prtsc_ll_fallback(id: i32) -> bool {
    PRTSC_LL_BINDINGS.with(|v| v.borrow().iter().any(|b| b.id == id))
}

/// Returns `true` when the lightweight `VK_SNAPSHOT`-only `WH_KEYBOARD_LL` fallback hook is installed.
pub fn is_prtsc_ll_active() -> bool {
    PRTSC_LL_HOOK.with(|h| h.get() != 0)
}

/// Uninstalls the `VK_SNAPSHOT` fallback hook if active (safe to call on shutdown).
pub fn unregister_prtsc_ll_hook() {
    PRTSC_LL_BINDINGS.with(|v| v.borrow_mut().clear());
    let _ = sync_prtsc_ll_hook();
}

fn current_ll_mods() -> u32 {
    let mut m = 0u32;
    unsafe {
        if (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0 {
            m |= MOD_CONTROL.0;
        }
        if (GetAsyncKeyState(0x12) as u16 & 0x8000) != 0 {
            m |= MOD_ALT.0;
        }
        if (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0 {
            m |= MOD_SHIFT.0;
        }
        if (GetAsyncKeyState(0x5B) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(0x5C) as u16 & 0x8000) != 0
        {
            m |= MOD_WIN.0;
        }
    }
    m
}

unsafe extern "system" fn prtsc_ll_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code < 0 || lparam.0 == 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    // Strict VK_SNAPSHOT-only filter: never inspect or delay any other key!
    if kb.vkCode != VK_SNAPSHOT_CODE {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let msg = wparam.0 as u32;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP || (kb.flags.0 & 0x80) != 0;
    let is_down = !is_up && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN);

    let cur_mods = current_ll_mods();
    let matched = PRTSC_LL_BINDINGS.with(|v| {
        v.borrow()
            .iter()
            .copied()
            .find(|b| b.mods == cur_mods)
    });

    let action = PRTSC_DOWN_AT.with(|down_at| {
        PRTSC_PASSTHROUGH_DOWN.with(|passthrough_down| {
            let mut state = PrtScLlState {
                down_at: down_at.get(),
                passthrough_down: passthrough_down.get(),
            };
            let action = state.handle_event(is_down, is_up, matched, Instant::now());
            down_at.set(state.down_at);
            passthrough_down.set(state.passthrough_down);
            action
        })
    });

    match action {
        PrtScLlAction::PassThrough => CallNextHookEx(None, code, wparam, lparam),
        PrtScLlAction::Swallow => LRESULT(1),
        PrtScLlAction::FireAndSwallow(binding) => {
            let hk_lparam =
                LPARAM((((VK_SNAPSHOT_CODE as usize) << 16) | (binding.mods as usize)) as isize);
            let _ = PostMessageW(
                HWND(binding.hwnd as _),
                WM_HOTKEY,
                WPARAM(binding.id as usize),
                hk_lparam,
            );
            LRESULT(1)
        }
    }
}

fn sync_prtsc_ll_hook() -> bool {
    let want_hook = PRTSC_LL_BINDINGS.with(|v| !v.borrow().is_empty());
    let cur = PRTSC_LL_HOOK.with(|h| h.get());
    if want_hook && cur == 0 {
        match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(prtsc_ll_hook_proc), None, 0) } {
            Ok(hhook) if !hhook.0.is_null() => {
                PRTSC_LL_HOOK.with(|h| h.set(hhook.0 as isize));
                true
            }
            _ => false,
        }
    } else if !want_hook && cur != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(cur as _));
        }
        PRTSC_LL_HOOK.with(|h| h.set(0));
        PRTSC_DOWN_AT.with(|c| c.set(None));
        PRTSC_PASSTHROUGH_DOWN.with(|c| c.set(None));
        true
    } else {
        true
    }
}

fn remove_prtsc_ll_binding(id: i32) -> bool {
    let removed = PRTSC_LL_BINDINGS.with(|v| {
        let mut list = v.borrow_mut();
        let before = list.len();
        list.retain(|b| b.id != id);
        list.len() != before
    });
    if removed {
        let _ = sync_prtsc_ll_hook();
    }
    removed
}

pub fn bind_shortcut(hwnd: HWND, id: i32, combo: &str) -> bool {
    BINDINGS.with_borrow_mut(|keys| {
        let old = keys.get(&id).cloned();
        let old_was_ll = is_prtsc_ll_fallback(id);
        if combo.is_empty() {
            if old.is_some() {
                if old_was_ll {
                    remove_prtsc_ll_binding(id);
                } else if unsafe { UnregisterHotKey(hwnd, id) }.is_err() {
                    return false;
                }
                keys.remove(&id);
            }
            return true;
        }
        let Some((mods, vk)) = parse_hotkey(combo) else {
            return false;
        };
        if old.as_deref().and_then(parse_hotkey) == Some((mods, vk)) {
            // If currently on LL fallback, try upgrading to native RegisterHotKey (and unhook if free).
            if old_was_ll && unsafe { RegisterHotKey(hwnd, id, mods, vk) }.is_ok() {
                remove_prtsc_ll_binding(id);
            }
            return true;
        }
        if keys
            .iter()
            .any(|(&other_id, key)| other_id != id && parse_hotkey(key) == Some((mods, vk)))
        {
            return false;
        }
        // Reserve the candidate first. Never drop a working binding on conflict.
        let probe = 1099;
        let native_ok = unsafe {
            if RegisterHotKey(hwnd, probe, mods, vk).is_ok() {
                let _ = UnregisterHotKey(hwnd, probe);
                true
            } else {
                false
            }
        };

        if native_ok {
            unsafe {
                if old.is_some() {
                    if old_was_ll {
                        remove_prtsc_ll_binding(id);
                    } else if UnregisterHotKey(hwnd, id).is_err() {
                        return false;
                    }
                }
                if RegisterHotKey(hwnd, id, mods, vk).is_err() {
                    if let Some((m, k)) = old.as_deref().and_then(parse_hotkey) {
                        if old_was_ll && k == VK_SNAPSHOT_CODE {
                            PRTSC_LL_BINDINGS.with(|v| {
                                let mut list = v.borrow_mut();
                                list.retain(|b| b.id != id);
                                list.push(PrtScLlBinding {
                                    id,
                                    mods: (m & !MOD_NOREPEAT).0,
                                    hwnd: hwnd.0 as isize,
                                });
                            });
                            if !sync_prtsc_ll_hook() {
                                remove_prtsc_ll_binding(id);
                                keys.remove(&id);
                            }
                        } else if RegisterHotKey(hwnd, id, m, k).is_err() {
                            keys.remove(&id);
                        }
                    }
                    return false;
                }
            }
            keys.insert(id, combo.to_owned());
            return true;
        }

        // Fallback ONLY for VK_SNAPSHOT (PrintScreen) when Windows 11 explorer.exe holds it
        // after toggling PrintScreenKeyForSnippingEnabled=0 without reboot.
        if vk == VK_SNAPSHOT_CODE {
            let mod_mask = (mods & !MOD_NOREPEAT).0;
            if old.is_some() && !old_was_ll && unsafe { UnregisterHotKey(hwnd, id) }.is_err() {
                return false;
            }
            // When replacing an existing LL binding with another VK_SNAPSHOT LL binding,
            // mutate PRTSC_LL_BINDINGS in place before sync_prtsc_ll_hook() to avoid unhook/re-hook churn.
            PRTSC_LL_BINDINGS.with(|v| {
                let mut list = v.borrow_mut();
                list.retain(|b| b.id != id);
                list.push(PrtScLlBinding {
                    id,
                    mods: mod_mask,
                    hwnd: hwnd.0 as isize,
                });
            });
            if sync_prtsc_ll_hook() {
                keys.insert(id, combo.to_owned());
                return true;
            }
            remove_prtsc_ll_binding(id);
            if let Some((m, k)) = old.as_deref().and_then(parse_hotkey) {
                if old_was_ll && k == VK_SNAPSHOT_CODE {
                    PRTSC_LL_BINDINGS.with(|v| {
                        let mut list = v.borrow_mut();
                        list.retain(|b| b.id != id);
                        list.push(PrtScLlBinding {
                            id,
                            mods: (m & !MOD_NOREPEAT).0,
                            hwnd: hwnd.0 as isize,
                        });
                    });
                    if !sync_prtsc_ll_hook() {
                        remove_prtsc_ll_binding(id);
                        keys.remove(&id);
                    }
                } else {
                    unsafe {
                        if RegisterHotKey(hwnd, id, m, k).is_err() {
                            keys.remove(&id);
                        }
                    }
                }
            }
        }
        false
    })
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

    #[test]
    fn kernel_prtsc_clipboard_signature_matches_only_bare_virtual_screen_bitmap() {
        // Exact xxxSnapWindow signature: NULL owner, CF_BITMAP first, only GDI bitmap/DIB formats, virtual screen dims
        assert!(is_kernel_prtsc_clipboard_signature(
            true,
            &[2, 8, 17],
            3840,
            1081,
            3840,
            1081
        ));
        assert!(is_kernel_prtsc_clipboard_signature(
            true,
            &[2, 8, 9, 17],
            1920,
            1080,
            1920,
            1080
        ));

        // Non-null owner (normal app copy) -> must NOT match
        assert!(!is_kernel_prtsc_clipboard_signature(
            false,
            &[2, 8, 17],
            3840,
            1081,
            3840,
            1081
        ));
        // Extra "PNG" (49300) or CF_UNICODETEXT (13) format -> must NOT match
        assert!(!is_kernel_prtsc_clipboard_signature(
            true,
            &[2, 8, 17, 49300],
            3840,
            1081,
            3840,
            1081
        ));
        assert!(!is_kernel_prtsc_clipboard_signature(
            true,
            &[2, 13],
            3840,
            1081,
            3840,
            1081
        ));
        // First format != 2 (CF_BITMAP) -> must NOT match
        assert!(!is_kernel_prtsc_clipboard_signature(
            true,
            &[8, 2, 17],
            3840,
            1081,
            3840,
            1081
        ));
        // Window-sized Alt+PrtSc -> must NOT match
        assert!(!is_kernel_prtsc_clipboard_signature(
            true,
            &[2, 8, 17],
            900,
            700,
            3840,
            1081
        ));
    }
}

#[test]
fn retry_binds_shortcut_once_other_owner_releases_it() {
    let hwnd = HWND::default();
    let (combo, mods, vk) = (13..=23)
        .map(|k| format!("Ctrl+Alt+F{k}"))
        .find_map(|combo| {
            let (mods, vk) = parse_hotkey(&combo)?;
            unsafe { RegisterHotKey(hwnd, 1100, mods, vk) }.ok()?;
            Some((combo, mods, vk))
        })
        .unwrap();
    let mut s = crate::storage::AppSettings::default();
    s.screenshot_hotkey = combo;
    s.screenshot_full_hotkey.clear();
    s.finder.hotkey.clear();
    s.reminder_hotkey.clear();
    for id in crate::clip_slots::MENU..=crate::clip_slots::LAST {
        s.clip_slots.get_mut(id).clear();
    }
    register_startup(hwnd, &mut s);
    assert!(!registered(HOTKEY_ID_REGION));
    unsafe { UnregisterHotKey(hwnd, 1100) }.unwrap();
    retry_missing(hwnd, &s);
    assert!(registered(HOTKEY_ID_REGION));
    assert!(unsafe { RegisterHotKey(hwnd, 1100, mods, vk) }.is_err());
    assert!(bind_shortcut(hwnd, HOTKEY_ID_REGION, ""));
}

#[test]
fn shortcut_conflicts_preserve_other_actions_and_allow_rebinding() {
    // Thread-owned keys in this test never touch an installed instance.
    let hwnd = HWND::default();
    let mut keys = (13..=23).map(|k| format!("Ctrl+Alt+Shift+F{k}"));
    let first = keys.find(|k| bind_shortcut(hwnd, REMINDER, k)).unwrap();
    let other = keys.find(|k| bind_shortcut(hwnd, FINDER, k)).unwrap();
    assert!(!bind_shortcut(hwnd, REMINDER, &other));
    assert!(registered(REMINDER));
    let (mods, vk) = parse_hotkey(&first).unwrap();
    assert!(unsafe { RegisterHotKey(hwnd, 1100, mods, vk) }.is_err());
    let replacement = keys.find(|k| bind_shortcut(hwnd, REMINDER, k)).unwrap();
    assert!(unsafe { RegisterHotKey(hwnd, 1100, mods, vk) }.is_ok());
    assert!(!bind_shortcut(hwnd, REMINDER, &first));
    assert_eq!(BINDINGS.with_borrow(|keys| keys[&REMINDER].clone()), replacement);
    unsafe {
        UnregisterHotKey(hwnd, 1100).unwrap();
    }
    assert!(bind_shortcut(hwnd, REMINDER, ""));
    assert!(bind_shortcut(hwnd, FINDER, ""));
}

#[test]
fn prtsc_ll_fallback_installs_and_unhooks_cleanly_when_native_is_busy() {
    let hwnd = HWND::default();
    let (mods, vk) = parse_hotkey("Ctrl+Alt+PrintScreen").unwrap();
    // Simulate explorer.exe or another app holding Ctrl+Alt+PrintScreen natively.
    let held_by_us = unsafe { RegisterHotKey(hwnd, 1101, mods, vk) }.is_ok();
    assert!(
        bind_shortcut(hwnd, HOTKEY_ID_REGION, "Ctrl+Alt+PrintScreen"),
        "PrintScreen shortcut should bind via VK_SNAPSHOT LL fallback when native is busy"
    );
    assert!(registered(HOTKEY_ID_REGION));
    if held_by_us {
        assert!(is_prtsc_ll_active(), "expected WH_KEYBOARD_LL fallback to be installed");
        // Replacing an existing LL binding with another VK_SNAPSHOT LL binding must mutate in place
        // without unhooking and re-hooking WH_KEYBOARD_LL.
        let hook_before = PRTSC_LL_HOOK.with(|h| h.get());
        let (mods2, vk2) = parse_hotkey("Ctrl+Shift+PrintScreen").unwrap();
        if unsafe { RegisterHotKey(hwnd, 1102, mods2, vk2) }.is_ok() {
            assert!(bind_shortcut(hwnd, HOTKEY_ID_REGION, "Ctrl+Shift+PrintScreen"));
            assert_eq!(
                PRTSC_LL_HOOK.with(|h| h.get()),
                hook_before,
                "replacing an LL binding with another LL binding must keep the existing hook handle"
            );
            assert!(bind_shortcut(hwnd, HOTKEY_ID_REGION, "Ctrl+Alt+PrintScreen"));
            assert_eq!(PRTSC_LL_HOOK.with(|h| h.get()), hook_before);
            unsafe {
                let _ = UnregisterHotKey(hwnd, 1102);
            }
        }
        unsafe {
            let _ = UnregisterHotKey(hwnd, 1101);
        }
        // Once released, retry_missing should upgrade to native RegisterHotKey and unhook LL!
        let mut s = crate::storage::AppSettings::default();
        s.screenshot_hotkey = "Ctrl+Alt+PrintScreen".into();
        s.screenshot_full_hotkey.clear();
        s.finder.hotkey.clear();
        s.reminder_hotkey.clear();
        for id in crate::clip_slots::MENU..=crate::clip_slots::LAST {
            s.clip_slots.get_mut(id).clear();
        }
        retry_missing(hwnd, &s);
        assert!(!is_prtsc_ll_active(), "LL hook should unhook once native RegisterHotKey succeeds");
    }
    assert!(bind_shortcut(hwnd, HOTKEY_ID_REGION, ""));
    assert!(!is_prtsc_ll_active());
}

#[test]
fn prtsc_ll_state_transitions_handle_unbound_chords_long_holds_and_keyup_only() {
    let bare = PrtScLlBinding {
        id: HOTKEY_ID_REGION,
        mods: 0,
        hwnd: 42,
    };
    let ctrl = PrtScLlBinding {
        id: HOTKEY_ID_FULL,
        mods: MOD_CONTROL.0,
        hwnd: 42,
    };
    let t0 = Instant::now();

    // 1. Unbound Alt+PrtSc down -> Alt released -> PrtSc up (now matching bare PrtSc)
    // must pass through and NEVER fire WM_HOTKEY or swallow KEYUP.
    let mut st = PrtScLlState::default();
    assert_eq!(
        st.handle_event(true, false, None, t0),
        PrtScLlAction::PassThrough
    );
    assert_eq!(
        st.handle_event(false, true, Some(bare), t0 + Duration::from_millis(200)),
        PrtScLlAction::PassThrough
    );
    // Subsequent bare PrtSc press still fires normally.
    assert_eq!(
        st.handle_event(true, false, Some(bare), t0 + Duration::from_millis(500)),
        PrtScLlAction::FireAndSwallow(bare)
    );
    assert_eq!(
        st.handle_event(false, true, Some(bare), t0 + Duration::from_millis(600)),
        PrtScLlAction::Swallow
    );

    // 2. Held PrtSc for > 1.5s (e.g. 2.5s) -> PrtSc up must NOT double-fire.
    let mut st = PrtScLlState::default();
    assert_eq!(
        st.handle_event(true, false, Some(bare), t0),
        PrtScLlAction::FireAndSwallow(bare)
    );
    assert_eq!(
        st.handle_event(false, true, Some(bare), t0 + Duration::from_millis(2500)),
        PrtScLlAction::Swallow
    );

    // 3. Bound Ctrl+PrtSc down -> Ctrl up -> PrtSc up (matching bare or None) must swallow cleanly.
    let mut st = PrtScLlState::default();
    assert_eq!(
        st.handle_event(true, false, Some(ctrl), t0),
        PrtScLlAction::FireAndSwallow(ctrl)
    );
    assert_eq!(
        st.handle_event(false, true, Some(bare), t0 + Duration::from_millis(300)),
        PrtScLlAction::Swallow
    );

    // 4. KEYUP-only PrtSc (Windows suppressed KEYDOWN) must fire once and swallow KEYUP.
    let mut st = PrtScLlState::default();
    assert_eq!(
        st.handle_event(false, true, Some(bare), t0),
        PrtScLlAction::FireAndSwallow(bare)
    );
}
