#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![allow(dead_code, clippy::too_many_arguments)]
#![cfg_attr(test, allow(clippy::field_reassign_with_default))]

mod accessory_sprites;
mod achievements;
mod activity;
mod activity_sprites;
#[cfg_attr(target_os = "macos", path = "macos/audio_beat.rs")]
mod audio_beat;
mod companion;
mod clip_slots;
mod clip_spool;
mod motion;
mod parachute;
mod cursor_finder;
#[cfg_attr(target_os = "macos", path = "macos/d2d.rs")]
mod d2d;
mod daily_stats;
mod desktop_runtime;
mod events;
mod file_actions;
mod i18n;
mod memory;
#[cfg_attr(target_os = "macos", path = "macos/notifications.rs")]
mod notifications;
mod pointer;
mod radial_menu;
mod reminders;
mod remote_display;
#[cfg_attr(target_os = "macos", path = "macos/screenshot.rs")]
mod screenshot;
mod screenshot_ui;
mod settings_ui;
mod skin_engine;
mod skins;
mod smoke_timer;
mod sound;
mod storage;
#[cfg_attr(target_os = "macos", path = "macos/sys_monitor.rs")]
mod sys_monitor;
mod sys_monitor_fmt;
mod sys_volume;
mod updater;
mod viral_cards;
mod watcher;
#[cfg_attr(target_os = "macos", path = "macos/win_monitor.rs")]
mod win_monitor;

fn format_panic_report(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    };
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "<unknown>".to_string());
    let thread = std::thread::current()
        .name()
        .unwrap_or("<unnamed>")
        .to_string();
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let bt = std::backtrace::Backtrace::force_capture();
    format!(
        "=== Pixel Pal v{} ({}/{}) crash at {} ===\nthread: {}\nlocation: {}\nmessage: {}\nbacktrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        ts,
        thread,
        location,
        payload,
        bt,
    )
}

fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        win_monitor::emergency_restore_all_windows_overrides();
        if let Ok(dir) = storage::data_dir() {
            let path = dir.join("crash.log");
            let truncate = std::fs::metadata(&path)
                .map(|m| m.len() > 256 * 1024)
                .unwrap_or(false);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(!truncate)
                .truncate(truncate)
                .open(&path)
            {
                use std::io::Write;
                let report = format_panic_report(info);
                let _ = f.write_all(report.as_bytes());
                let _ = f.flush();
            }
        }
        prev(info);
    }));
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
fn main() {
    install_panic_hook();
    macos::run();
}

#[cfg(windows)]
fn main() {
    install_panic_hook();
    desktop::run();
}

#[cfg(windows)]
mod desktop {
use super::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::core::{implement, w};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, POINTL, WPARAM,
};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
};

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *const std::ffi::c_void,
        b_initial_owner: i32,
        lp_name: *const u16,
    ) -> HANDLE;
}
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_CONTROL, VK_ESCAPE,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, LoadCursorW, LoadIconW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetCursor,
    SetForegroundWindow, SetTimer, ShowWindow, TrackPopupMenu, TranslateMessage, CS_DBLCLKS, HICON,
    IDC_ARROW, IDC_HAND, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, MF_CHECKED,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SW_HIDE, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, WM_APP, WM_CANCELMODE, WM_CAPTURECHANGED, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL,
    WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use companion::{compute_main_window_size, CompanionState, HitAction, HubResizeDir};
use d2d::{D2dContext, LayeredSurface};
use events::{AppEvent, EventBus, WM_APP_EVENT, WM_APP_TRAY};
use radial_menu::RadialMenuState;
use remote_display::{RemoteCommand, RemoteServerHandle};

const MAIN_CLASS: windows::core::PCWSTR = w!("PixelPalNativeMain");
const HUD_CLASS: windows::core::PCWSTR = w!("PixelPalNativeHud");
const RADIAL_CLASS: windows::core::PCWSTR = w!("PixelPalNativeRadial");
const ANIM_TIMER_ID: usize = 1;
const WM_APP_RADIAL_VSYNC: u32 = WM_APP + 3;
static RADIAL_FRAME_QUEUED: AtomicBool = AtomicBool::new(false);

/// Zero-overhead on-demand DWM VSync pacer for the radial hover menu.
/// Blocks on a `Condvar` (0% CPU, 0 wakeups) whenever the radial menu is idle,
/// and wakes on hardware DWM VBlank (`DwmFlush`, e.g. exact 240 Hz / 4.167 ms) while animating.
struct RadialVsyncPacer {
    state: Arc<(Mutex<(bool, bool)>, Condvar)>, // (active, stop)
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    active_cached: bool,
    started: bool,
}

impl RadialVsyncPacer {
    fn new() -> Self {
        RADIAL_FRAME_QUEUED.store(false, Ordering::Release);
        Self {
            state: Arc::new((Mutex::new((false, false)), Condvar::new())),
            worker: Mutex::new(None),
            active_cached: false,
            started: false,
        }
    }

    fn is_active(&self) -> bool {
        self.active_cached
    }

    fn set_active(&mut self, main_hwnd: HWND, active: bool) {
        if active && !self.started {
            let state = self.state.clone();
            let hwnd_raw = main_hwnd.0 as isize;
            if let Ok(handle) = std::thread::Builder::new()
                .name("radial-vsync".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    use windows::Win32::Graphics::Dwm::DwmFlush;
                    let (lock, cvar) = &*state;
                    loop {
                        {
                            let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                            while !g.0 && !g.1 {
                                g = cvar.wait(g).unwrap_or_else(|e| e.into_inner());
                            }
                            if g.1 {
                                break;
                            }
                        }
                        if unsafe { DwmFlush().is_err() } {
                            std::thread::sleep(Duration::from_millis(4));
                        }
                        let still_active = {
                            let g = lock.lock().unwrap_or_else(|e| e.into_inner());
                            g.0 && !g.1
                        };
                        if still_active && !RADIAL_FRAME_QUEUED.swap(true, Ordering::AcqRel) {
                            let posted = unsafe {
                                PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_RADIAL_VSYNC,
                                    WPARAM(0),
                                    LPARAM(0),
                                )
                            };
                            if posted.is_err() {
                                RADIAL_FRAME_QUEUED.store(false, Ordering::Release);
                            }
                        }
                    }
                })
            {
                *self.worker.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                self.started = true;
            }
        }
        if self.active_cached != active {
            self.active_cached = active;
            let (lock, cvar) = &*self.state;
            let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
            g.0 = active;
            if active {
                cvar.notify_one();
            }
        }
    }

    fn stop(&mut self) {
        self.active_cached = false;
        let (lock, cvar) = &*self.state;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.0 = false;
        g.1 = true;
        cvar.notify_one();
    }
}

impl Drop for RadialVsyncPacer {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }
    }
}

struct OleGuard;

impl Drop for OleGuard {
    fn drop(&mut self) {
        sys_volume::clear_cache();
        unsafe {
            OleUninitialize();
        }
    }
}

struct OsOverridesGuard;

impl Drop for OsOverridesGuard {
    fn drop(&mut self) {
        let _ = win_monitor::set_windows_toasts_suppressed(false);
        win_monitor::set_windows_notification_sounds_suppressed(false);
    }
}

/// Cleans up Win32 windows, OLE drag-drop, and clipboard listener registrations if startup
/// exits early before entering the main message loop (must be declared after `_ole_guard`
/// so `RevokeDragDrop` and `DestroyWindow` run before `OleUninitialize`).
struct StartupHwndGuard {
    main_hwnd: Option<HWND>,
    hud_hwnd: Option<HWND>,
    radial_hwnd: Option<HWND>,
    drag_drop_registered: bool,
    clipboard_listener: bool,
    armed: bool,
}

impl StartupHwndGuard {
    fn new() -> Self {
        Self {
            main_hwnd: None,
            hud_hwnd: None,
            radial_hwnd: None,
            drag_drop_registered: false,
            clipboard_listener: false,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StartupHwndGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        unsafe {
            if let Some(hwnd) = self.main_hwnd {
                if self.drag_drop_registered {
                    let _ = RevokeDragDrop(hwnd);
                }
                if self.clipboard_listener {
                    let _ = RemoveClipboardFormatListener(hwnd);
                }
            }
            if let Some(hwnd) = self.radial_hwnd {
                let _ = DestroyWindow(hwnd);
            }
            if let Some(hwnd) = self.hud_hwnd {
                let _ = DestroyWindow(hwnd);
            }
            if let Some(hwnd) = self.main_hwnd {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

const TRAY_REMINDER: u32 = 1012;
const TRAY_CMD_SHOW: u32 = 1001;
const TRAY_CMD_SETTINGS: u32 = 1002;
const TRAY_CMD_SYS_MONITOR: u32 = 1003;
const TRAY_CMD_DND: u32 = 1004;
const TRAY_CMD_SCREENSHOT: u32 = 1005;
const TRAY_CMD_TEST_BREAK: u32 = 1006;
const TRAY_CMD_RESET_TIMER: u32 = 1007;
const TRAY_CMD_RESET_POS: u32 = 1008;
const TRAY_CMD_QUIT: u32 = 1009;
const TRAY_CMD_AWAY_BREAK: u32 = 1010;
const TRAY_CMD_REMOTE_DISPLAY: u32 = 1011;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn wait_for_updated_from_pid() {
    if let Some(pid) = std::env::args()
        .find_map(|s| s.strip_prefix("--updated-from=")?.parse::<u32>().ok())
        .filter(|&p| p > 0)
    {
        unsafe {
            if let Ok(proc_h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(proc_h, 5_000);
                let _ = CloseHandle(proc_h);
            }
        }
    }
}

struct DeferredOpenPanel {
    bus: EventBus,
    shared_settings: Arc<Mutex<storage::AppSettings>>,
    sys_preview_flag: Arc<AtomicBool>,
    sys_force_flag: Arc<AtomicBool>,
    remote: RemoteServerHandle,
    achievements: storage::AchievementsData,
    last_sys_metrics: Option<sys_monitor::SysMetricsPayload>,
    pet_bounds: (i32, i32, i32),
    tab: Option<String>,
    files: Option<file_actions::DropMenu>,
}

struct DeferredScreenshot {
    main_hwnd: HWND,
    hud_hwnd: HWND,
    bus: EventBus,
    lang: i18n::Lang,
    was_visible: bool,
    was_hud_visible: bool,
    full: bool,
    hide_companion: bool,
    had_radial: bool,
}

#[derive(Default)]
struct DeferredActions {
    open_panels: Vec<DeferredOpenPanel>,
    screenshot: Option<DeferredScreenshot>,
    release_capture: bool,
    destroy_main_hwnd: Option<HWND>,
}

impl DeferredActions {
    fn merge(&mut self, other: DeferredActions) {
        self.open_panels.extend(other.open_panels);
        if other.screenshot.is_some() {
            self.screenshot = other.screenshot;
        }
        self.release_capture |= other.release_capture;
        if other.destroy_main_hwnd.is_some() {
            self.destroy_main_hwnd = other.destroy_main_hwnd;
        }
    }
}

fn run_deferred_actions(actions: DeferredActions) {
    if actions.release_capture {
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    if let Some(hwnd) = actions.destroy_main_hwnd {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    for p in actions.open_panels {
        settings_ui::open_or_focus(
            p.bus,
            p.shared_settings,
            p.sys_preview_flag,
            p.sys_force_flag,
            p.remote,
            p.achievements,
            p.last_sys_metrics,
            p.pet_bounds,
            p.tab.as_deref(),
            p.files,
        );
    }
    if let Some(ds) = actions.screenshot {
        let cap = if ds.hide_companion {
            unsafe {
                if ds.was_visible {
                    let _ = ShowWindow(ds.main_hwnd, SW_HIDE);
                }
                if ds.was_hud_visible {
                    let _ = ShowWindow(ds.hud_hwnd, SW_HIDE);
                }
            }
            if ds.was_visible || ds.was_hud_visible {
                std::thread::sleep(Duration::from_millis(80));
            }
            let cap = screenshot::capture_virtual_screen();
            unsafe {
                if ds.was_visible {
                    let _ = ShowWindow(ds.main_hwnd, SW_SHOWNOACTIVATE);
                }
            }
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if ds.was_hud_visible && app.companion.should_show_hud() {
                            unsafe {
                                let _ = ShowWindow(app.hud_hwnd, SW_SHOWNOACTIVATE);
                            }
                            app.hud_visible = true;
                        } else if ds.was_hud_visible {
                            app.hud_visible = false;
                            if app.should_drop_hud_surf() {
                                app.hud_surf = None;
                            }
                        }
                    }
                }
            });
            cap
        } else {
            if ds.had_radial {
                std::thread::sleep(Duration::from_millis(30));
            }
            screenshot::capture_virtual_screen()
        };
        if let Ok(capture) = cap {
            let _ = screenshot_ui::open_editor(ds.main_hwnd, ds.bus, ds.lang, capture, ds.full);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct RadialLayoutKey {
    bounds: (i32, i32, i32, i32, i32, i32),
    dpi_bits: u32,
    lang: i18n::Lang,
    sys_monitor: bool,
    dock_to_taskbar: bool,
    away: bool,
    top_occupied: bool,
    bottom_occupied: bool,
    overlay_bottom_y: Option<i32>,
}

struct AppRuntime {
    finder: cursor_finder::Finder,
    main_hwnd: HWND,
    hud_hwnd: HWND,
    radial_hwnd: HWND,
    tray_icon: HICON,
    d2d: D2dContext,
    main_surf: LayeredSurface,
    hud_surf: Option<LayeredSurface>,
    radial_surf: Option<LayeredSurface>,
    hud_visible: bool,
    hud_below: bool,
    radial_visible: bool,
    radial_mouse_tracked: bool,
    radial: RadialMenuState,
    radial_layout_key: Option<RadialLayoutKey>,
    radial_last_step: Instant,
    radial_vsync: RadialVsyncPacer,
    companion: CompanionState,
    rx: mpsc::Receiver<AppEvent>,
    shared_settings: Arc<Mutex<storage::AppSettings>>,
    sys_preview_flag: Arc<AtomicBool>,
    sys_force_flag: Arc<AtomicBool>,
    remote: RemoteServerHandle,
    last_remote_hub_push: Instant,
    last_remote_hub_hash: u64,
    remote_state_pushed: bool,
    last_fs_check: Instant,
    last_prtsc_retry: Instant,
    last_d2d_used_at: Option<Instant>,
    started_at: Instant,
    startup_trimmed: bool,
    mouse_tracked: bool,
    last_hovered_action: Option<HitAction>,
    timer_ms: u32,
}

thread_local! {
    static APP: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
}

fn hdrop_formatetc() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn data_object_has_files(obj: &IDataObject) -> bool {
    unsafe { obj.QueryGetData(&hdrop_formatetc()).is_ok() }
}

fn extract_dropped_paths(obj: &IDataObject) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let Ok(mut stg) = (unsafe { obj.GetData(&hdrop_formatetc()) }) else {
        return paths;
    };
    unsafe {
        let hglobal = stg.u.hGlobal;
        if !hglobal.is_invalid() {
            let hdrop = HDROP(hglobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if got > 0 {
                        paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..got as usize])));
                    }
                }
            }
        }
        ReleaseStgMedium(&mut stg);
    }
    paths
}

#[implement(IDropTarget)]
struct CompanionDropTarget {
    hwnd: HWND,
    has_files: Cell<bool>,
}

use std::cell::Cell;

impl IDropTarget_Impl for CompanionDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let ok = pdataobj.map(data_object_has_files).unwrap_or(false);
        self.has_files.set(ok);
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        if ok {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.companion.set_file_drag_over(true);
                        app.adjust_timer_rate();
                        app.present_main();
                    }
                }
            });
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let ok = self.has_files.get();
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        if ok {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if !app.companion.file_drag_over {
                            app.companion.set_file_drag_over(true);
                            app.adjust_timer_rate();
                            app.present_main();
                        }
                    }
                }
            });
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.has_files.set(false);
        APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.companion.set_file_drag_over(false);
                    app.adjust_timer_rate();
                    app.present_main();
                }
            }
        });
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.has_files.set(false);
        let paths = pdataobj.map(extract_dropped_paths).unwrap_or_default();
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
            }
        }
        APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    app.companion.set_file_drag_over(false);
                    app.adjust_timer_rate();
                    if !paths.is_empty() {
                        app.companion.bus.send(AppEvent::FilesDropped(paths));
                    }
                    app.present_main();
                    app.update_hud();
                }
            }
        });
        Ok(())
    }
}

pub(super) fn run() {
    wait_for_updated_from_pid();
    let _single_instance = unsafe {
        let h = CreateMutexW(
            std::ptr::null(),
            0,
            w!("Local\\PixelPalDesktopSingleInstance").as_ptr(),
        );
        if h.is_invalid() || GetLastError() == ERROR_ALREADY_EXISTS {
            if !h.is_invalid() {
                let _ = CloseHandle(h);
            }
            return;
        }
        SingleInstanceGuard(h)
    };

    let _ole_guard = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let ole_ok = OleInitialize(None).is_ok();
        ole_ok.then_some(OleGuard)
    };

    let mut settings = storage::load_settings();
    settings.autostart = win_monitor::get_autostart();
    if settings.disable_system_prtsc {
        let _ = win_monitor::set_system_prtsc_disabled(true);
    } else {
        settings.disable_system_prtsc = win_monitor::is_system_prtsc_disabled();
    }
    if settings.remote_display_token.trim().is_empty() {
        settings.remote_display_token = remote_display::generate_token();
        let _ = storage::save_settings(&settings);
    }
    if std::env::args().any(|a| a == "--show-hud") {
        settings.sys_monitor_enabled = true;
    }
    let achievements = storage::load_achievements();

    let (bus, rx) = EventBus::new();
    let shared_settings = Arc::new(Mutex::new(settings.clone()));
    let sys_preview_flag = Arc::new(AtomicBool::new(false));
    let sys_force_flag = Arc::new(AtomicBool::new(false));

    unsafe {
        let Ok(hmod) = GetModuleHandleW(None) else {
            return;
        };
        let hinst: HINSTANCE = hmod.into();

        let hicon = LoadIconW(hinst, windows::core::PCWSTR(std::ptr::without_provenance::<u16>(1))).unwrap_or_default();
        let wc_main = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst,
            hIcon: hicon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: MAIN_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_main);

        let wc_hud = WNDCLASSW {
            lpfnWndProc: Some(hud_wnd_proc),
            hInstance: hinst,
            lpszClassName: HUD_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_hud);

        let wc_radial = WNDCLASSW {
            lpfnWndProc: Some(radial_wnd_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: RADIAL_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc_radial);

        let mut startup_guard = StartupHwndGuard::new();

        let Ok(main_hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            MAIN_CLASS,
            w!("Pixel Pal"),
            WS_POPUP,
            100,
            100,
            480,
            460,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        startup_guard.main_hwnd = Some(main_hwnd);

        // Owned click-through layered HUD window
        let Ok(hud_hwnd) = CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            HUD_CLASS,
            w!("Pixel Pal HUD"),
            WS_POPUP,
            0,
            0,
            220,
            120,
            main_hwnd,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        startup_guard.hud_hwnd = Some(hud_hwnd);

        // Owned interactive layered semi-radial hover menu (alpha == 0 pixels are click-through!)
        let Ok(radial_hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            RADIAL_CLASS,
            w!("Pixel Pal Radial"),
            WS_POPUP,
            0,
            0,
            260,
            260,
            main_hwnd,
            None,
            hinst,
            None,
        ) else {
            return;
        };
        startup_guard.radial_hwnd = Some(radial_hwnd);

        let drop_target: IDropTarget = CompanionDropTarget {
            hwnd: main_hwnd,
            has_files: Cell::new(false),
        }
        .into();
        if RegisterDragDrop(main_hwnd, &drop_target).is_ok() {
            startup_guard.drag_drop_registered = true;
        } else {
            DragAcceptFiles(main_hwnd, true);
        }
        if AddClipboardFormatListener(main_hwnd).is_ok() {
            startup_guard.clipboard_listener = true;
        }
        bus.bind_hwnd(main_hwnd);

        let dpi = GetDpiForWindow(main_hwnd);
        let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };

        let Ok(d2d) = D2dContext::new() else {
            return;
        };
        let mut companion = CompanionState::new(bus.clone(), settings.clone(), achievements, dpi_scale);
        let remote = RemoteServerHandle::start(
            bus.clone(),
            settings.remote_display_enabled,
            settings.remote_display_port,
            settings.remote_display_token.clone(),
            companion.compiled_skin.skin.name.clone(),
        );
        remote.set_ios_pwa_enabled(settings.ios_pwa_enabled);
        companion.remote_handle = Some(remote.clone());
        companion.remote_hidden = settings.remote_display_mode == "phone_only";

        // Initial position (clamped to current monitor work area so pet & overlays never start off-screen)
        let wa = win_monitor::get_monitor_work_area_for_hwnd(main_hwnd);
        companion.last_wa = wa;
        if let (Some(px), Some(py)) = (settings.pos_x, settings.pos_y) {
            let (min_x, max_x, min_y, max_y) = companion.drag_bounds(wa);
            companion.win_x = px.clamp(min_x, max_x);
            companion.win_y = py.clamp(min_y, max_y);
        } else {
            companion.win_x = wa.work.x + wa.work.w - companion.win_w - 28;
            companion.win_y = wa.work.y + wa.work.h - companion.win_h - 10;
        }
        if settings.dock_to_taskbar {
            companion.snap_to_taskbar(wa);
        }
        if let Some(tab) = desktop_runtime::parse_cli_hub_arg() {
            companion.bubbles.clear();
            companion.hub_open = true;
            companion.hub_tab = tab;
        }

        let Ok(main_surf) = LayeredSurface::new(&d2d, companion.win_w, companion.win_h) else {
            return;
        };

        // Apply OS notification/sound overrides only AFTER all windows & render surfaces succeed,
        // armed BEFORE modifying OS state so even a panic between the two calls restores both.
        let _os_overrides = OsOverridesGuard;
        let _ = win_monitor::set_windows_toasts_suppressed(settings.replace_windows_toasts);
        win_monitor::set_windows_notification_sounds_suppressed(
            settings.notifications_enabled && settings.mute_system_notification_sound,
        );

        TASKBAR_CREATED_MSG.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );

        // Register global hotkeys & system tray icon
        if screenshot::register_startup(main_hwnd, &mut settings) {
            companion.settings.reminder_hotkey = settings.reminder_hotkey.clone();
            *shared_settings.lock().unwrap_or_else(|e| e.into_inner()) = settings.clone();
            let _ = storage::save_settings_file(&settings);
            if !settings.dnd {
                let text = i18n::tr(
                    companion.lang(),
                    "Alt + Shift + R занято. Напоминания открываются по",
                    "Alt + Shift + R is busy. Open reminders with",
                );
                companion.show_bubble(companion::BubbleState::personal(
                    format!("{text} {}", settings.reminder_hotkey.replace('+', " + "))));
            }
        }
        add_tray_icon(main_hwnd, hicon);

        let now_init = Instant::now();
        let mut runtime = AppRuntime {
            finder: Default::default(),
            main_hwnd,
            hud_hwnd,
            radial_hwnd,
            tray_icon: hicon,
            d2d,
            main_surf,
            hud_surf: None,
            radial_surf: None,
            hud_visible: false,
            hud_below: false,
            radial_visible: false,
            radial_mouse_tracked: false,
            radial: RadialMenuState::default(),
            radial_layout_key: None,
            radial_last_step: now_init,
            radial_vsync: RadialVsyncPacer::new(),
            companion,
            rx,
            shared_settings: shared_settings.clone(),
            sys_preview_flag: sys_preview_flag.clone(),
            sys_force_flag: sys_force_flag.clone(),
            remote: remote.clone(),
            last_remote_hub_push: now_init - Duration::from_secs(10),
            last_remote_hub_hash: 0,
            remote_state_pushed: false,
            last_fs_check: now_init - Duration::from_secs(2),
            last_prtsc_retry: now_init - Duration::from_secs(1),
            last_d2d_used_at: None,
            started_at: now_init,
            startup_trimmed: false,
            mouse_tracked: false,
            last_hovered_action: None,
            timer_ms: 40,
        };
        runtime.present_main();
        runtime.update_hud();
        let init_visible = !runtime.companion.is_desktop_hidden();

        APP.with(|cell| {
            *cell.borrow_mut() = Some(runtime);
        });

        if init_visible {
            let _ = ShowWindow(main_hwnd, SW_SHOWNOACTIVATE);
        }
        let _ = SetTimer(main_hwnd, ANIM_TIMER_ID, 40, None);

        // Spawn lightweight background monitors
        desktop_runtime::spawn_activity_monitor(bus.clone());
        audio_beat::spawn_audio_beat_monitor(bus.clone(), shared_settings.clone());
        notifications::spawn_notification_watcher(bus.clone(), shared_settings.clone());
        watcher::spawn_watcher(bus.clone(), shared_settings.clone());
        sys_monitor::spawn_sys_metrics_monitor(
            bus.clone(),
            shared_settings.clone(),
            sys_preview_flag.clone(),
            sys_force_flag.clone(),
        );

        if settings.auto_check_updates {
            let ubus = bus.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(6));
                if let Ok(info) = updater::check_for_updates() {
                    if info.has_update {
                        ubus.send(AppEvent::UpdateAvailable(info));
                    }
                }
            });
        }

        desktop_runtime::dispatch_cli(&bus);
        startup_guard.disarm();

        // Main Win32 message loop
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Clean shutdown (OsOverridesGuard & OleGuard drop automatically in reverse order)
        let _ = RevokeDragDrop(main_hwnd);
        let _ = RemoveClipboardFormatListener(main_hwnd);
        remove_tray_icon(main_hwnd);
        screenshot::unregister_prtsc_ll_hook();
        APP.with(|cell| {
            if let Some(mut app) = cell.borrow_mut().take() {
                app.companion.daily_stats.save();
                memory::STORE.with_borrow_mut(|m| m.save());
                let _ = storage::save_achievements(&app.companion.achievements);
            }
        });
    }
}

fn add_tray_icon(hwnd: HWND, hicon: windows::Win32::UI::WindowsAndMessaging::HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: hicon,
        ..Default::default()
    };
    let tip = "Pixel Pal";
    for (i, u) in tip.encode_utf16().enumerate().take(nid.szTip.len() - 1) {
        nid.szTip[i] = u;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl AppRuntime {
    fn should_drop_hud_surf(&self) -> bool {
        !self.companion.settings.sys_monitor_enabled
            || self.companion.settings.remote_display_mode == "phone_only"
    }

    fn remote_active(&self) -> bool {
        (self.companion.settings.remote_display_enabled || self.companion.settings.ios_pwa_enabled)
            && self.remote.is_connected()
    }

    fn sync_shared_position(&self) {
        if let Ok(mut g) = self.shared_settings.lock() {
            g.pos_x = self.companion.settings.pos_x;
            g.pos_y = self.companion.settings.pos_y;
            g.scale = self.companion.settings.scale;
            g.hub_width = self.companion.settings.hub_width;
            g.hub_height = self.companion.settings.hub_height;
        }
    }

    fn present_main(&mut self) {
        if self.companion.hub_open || settings_ui::popup_open() {
            self.companion.hovered_pet = false;
            self.companion.hover_leave_at = None;
            self.hide_radial_immediate();
        }
        if self.companion.is_desktop_hidden() {
            if self.remote_active() {
                let is_asleep = self.companion.render_skin_stage();
                self.remote.push_frame(
                    &self.companion.skin_stage.pixels,
                    skin_engine::STAGE_W as u16,
                    skin_engine::STAGE_H as u16,
                    is_asleep,
                );
                self.remote
                    .push_state_json(self.companion.build_remote_state_json(), false);
                self.remote_state_pushed = true;
            }
            self.companion.needs_redraw = false;
            return;
        }
        // Invariant: NEVER leave the owned topmost PC Monitor HUD visible on top of any bubble, Hub, or Mini-Player!
        if self.hud_visible && !self.companion.should_show_hud() {
            unsafe {
                let _ = ShowWindow(self.hud_hwnd, SW_HIDE);
            }
            self.hud_visible = false;
            if self.should_drop_hud_surf() {
                self.hud_surf = None;
            }
            self.companion.hud_needs_redraw = false;
        }
        self.companion.last_wa = self.companion.pet_work_area();
        if self
            .main_surf
            .resize_if_needed(&self.d2d, self.companion.win_w, self.companion.main_surface_height())
            .is_err()
        {
            return;
        }
        self.companion.render_main(&self.d2d, &mut self.main_surf);
        let alpha = (self.companion.settings.opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
        let _ = self.main_surf.present_layered(
            self.main_hwnd,
            self.companion.main_surface_x(),
            self.companion.win_y,
            alpha,
        );
        if self.remote_active() {
            let is_asleep = self.companion.sleeping || self.companion.settings.dnd;
            self.remote.push_frame(
                &self.companion.skin_stage.pixels,
                skin_engine::STAGE_W as u16,
                skin_engine::STAGE_H as u16,
                is_asleep,
            );
            self.remote
                .push_state_json(self.companion.build_remote_state_json(), false);
            self.remote_state_pushed = true;
        }
    }

    fn desired_remote_hidden(&self) -> bool {
        match self.companion.settings.remote_display_mode.as_str() {
            "phone_only" => true,
            "both" => false,
            _ => self.remote.is_connected(),
        }
    }

    fn sync_remote_visibility(&mut self) {
        let should_hide = self.desired_remote_hidden() && !self.companion.swipe_out_active;
        if self.companion.remote_hidden != should_hide {
            self.companion.remote_hidden = should_hide;
            self.sync_visibility();
        }
    }

    fn push_remote_snapshot(&mut self, force_state: bool, force_hub: bool) {
        if !self.remote_active() {
            self.remote_state_pushed = false;
            return;
        }
        if force_state || self.companion.is_desktop_hidden() {
            let is_asleep = self.companion.render_skin_stage();
            self.remote.push_frame(
                &self.companion.skin_stage.pixels,
                skin_engine::STAGE_W as u16,
                skin_engine::STAGE_H as u16,
                is_asleep,
            );
        }
        if force_state || !self.remote_state_pushed {
            self.remote
                .push_state_json(self.companion.build_remote_state_json(), force_state);
        }
        self.remote_state_pushed = false;
        if force_hub || self.last_remote_hub_push.elapsed() >= Duration::from_secs(2) {
            self.last_remote_hub_push = Instant::now();
            let hub_json = self.companion.build_remote_hub_json();
            let hub_hash = fnv1a_64(hub_json.as_bytes());
            if force_hub || hub_hash != self.last_remote_hub_hash {
                self.last_remote_hub_hash = hub_hash;
                self.remote.push_hub_json(hub_json);
            }
        }
    }

    fn update_hud(&mut self) {
        let show = self.companion.should_show_hud();
        if !show {
            if self.hud_visible {
                unsafe {
                    let _ = ShowWindow(self.hud_hwnd, SW_HIDE);
                }
                self.hud_visible = false;
            }
            if self.should_drop_hud_surf() {
                self.hud_surf = None;
            }
            self.companion.hud_needs_redraw = false;
            return;
        }

        if self.hud_surf.is_none() {
            match LayeredSurface::new(&self.d2d, 220, 120) {
                Ok(surf) => self.hud_surf = Some(surf),
                Err(_) => {
                    self.companion.hud_needs_redraw = false;
                    return;
                }
            }
        }
        let hud_surf = self.hud_surf.as_mut().unwrap();

        let wa = self.companion.pet_work_area();
        // First render with previous below flag to know exact dimensions
        if let Ok((hw, hh)) =
            self.companion
                .render_hud(&self.d2d, hud_surf, self.hud_below)
        {
            let (hx, hy, below) = self.companion.compute_hud_pos(hw, hh, wa);
            if below != self.hud_below {
                self.hud_below = below;
                let _ = self
                    .companion
                    .render_hud(&self.d2d, hud_surf, self.hud_below);
            }
            let alpha = (self.companion.settings.opacity.clamp(0.25, 1.0) * 255.0).round() as u8;
            let _ = hud_surf.present_layered(self.hud_hwnd, hx, hy, alpha);
            if !self.hud_visible {
                unsafe {
                    let _ = ShowWindow(self.hud_hwnd, SW_SHOWNOACTIVATE);
                }
                self.hud_visible = true;
            }
        }
        self.companion.hud_needs_redraw = false;
    }

    fn sync_radial_vsync(&mut self) {
        let active = self.companion.is_radial_active();
        let should_pace = !self.companion.is_desktop_hidden()
            && !self.companion.hub_open
            && !settings_ui::popup_open()
            && self.radial.is_animating(active);
        if should_pace && !self.radial_vsync.is_active() {
            self.radial_last_step = Instant::now();
        }
        self.radial_vsync.set_active(self.main_hwnd, should_pace);
    }

    fn current_radial_layout_key(&self) -> RadialLayoutKey {
        RadialLayoutKey {
            bounds: self.companion.pet_screen_bounds(),
            dpi_bits: self.companion.dpi_scale.to_bits(),
            lang: self.companion.lang(),
            sys_monitor: self.companion.settings.sys_monitor_enabled,
            dock_to_taskbar: self.companion.settings.dock_to_taskbar,
            away: self.companion.away_started_at.is_some(),
            top_occupied: self.companion.overlay_occupies_top(),
            bottom_occupied: self.companion.overlay_occupies_bottom(),
            overlay_bottom_y: self.companion.overlay_bottom_screen_y(),
        }
    }

    fn hide_radial_immediate(&mut self) {
        self.radial_mouse_tracked = false;
        self.companion.hovered_radial = false;
        self.companion.radial_bridge = false;
        self.radial.reset();
        self.radial_layout_key = None;
        self.radial_vsync.set_active(self.main_hwnd, false);
        if self.radial_visible {
            unsafe {
                let _ = ShowWindow(self.radial_hwnd, SW_HIDE);
            }
            self.radial_visible = false;
        }
        if self.companion.settings.remote_display_mode == "phone_only" {
            self.radial_surf = None;
        }
    }

    fn update_radial(&mut self) {
        if self.companion.hub_open || settings_ui::popup_open() {
            self.hide_radial_immediate();
            return;
        }
        let visible_now = !self.companion.is_desktop_hidden() && self.radial.progress > 0.001;
        if !visible_now {
            self.radial_layout_key = None;
            if self.radial_visible {
                unsafe {
                    let _ = ShowWindow(self.radial_hwnd, SW_HIDE);
                }
                self.radial_visible = false;
            }
            if self.companion.settings.remote_display_mode == "phone_only" {
                self.radial_surf = None;
            }
            return;
        }

        if self.radial_surf.is_none() {
            match LayeredSurface::new(&self.d2d, 220, 160) {
                Ok(surf) => self.radial_surf = Some(surf),
                Err(_) => return,
            }
        }
        let layout_key = self.current_radial_layout_key();
        let radial_surf = self.radial_surf.as_mut().unwrap();
        let bounds = layout_key.bounds;
        let wa = win_monitor::get_monitor_work_area_for_point(bounds.0, bounds.1);
        let top_occupied = layout_key.top_occupied;
        let bottom_occupied = layout_key.bottom_occupied;
        let overlay_bottom_y = layout_key.overlay_bottom_y;
        if self
            .radial
            .render(
                &self.d2d,
                radial_surf,
                bounds,
                wa,
                self.companion.dpi_scale,
                layout_key.lang,
                layout_key.sys_monitor,
                layout_key.dock_to_taskbar,
                layout_key.away,
                top_occupied,
                bottom_occupied,
                overlay_bottom_y,
            )
            .is_ok()
        {
            let _ = radial_surf.present_layered(
                self.radial_hwnd,
                self.radial.win_x,
                self.radial.win_y,
                255,
            );
            self.radial_layout_key = Some(layout_key);
            if !self.radial_visible {
                unsafe {
                    let _ = ShowWindow(self.radial_hwnd, SW_SHOWNOACTIVATE);
                }
                self.radial_visible = true;
            }
        }
    }

    fn sync_visibility(&mut self) {
        let visible = !self.companion.is_desktop_hidden();
        if !visible {
            self.companion.dragging = false;
            self.companion.drag_moved = false;
            self.companion.hub_resizing = None;
            self.companion.clear_companion_click_down();
        }
        unsafe {
            let _ = ShowWindow(
                self.main_hwnd,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
        if !visible {
            self.hide_radial_immediate();
        }
        if visible {
            self.present_main();
        }
        self.update_hud();
    }

    fn release_all_d2d_resources(&mut self) {
        self.main_surf.release_d2d_target();
        if let Some(ref s) = self.hud_surf {
            s.release_d2d_target();
        }
        if let Some(ref s) = self.radial_surf {
            s.release_d2d_target();
        }
        self.finder.release_d2d_target();
        self.d2d.release_d2d_factory();
        win_monitor::trim_process_memory();
    }

    fn maintain_d2d_memory(&mut self) {
        if screenshot_ui::is_open() {
            return;
        }
        let d2d_in_use = self.companion.has_active_d2d_overlay()
            || self.hud_visible
            || self.radial_visible
            || self.finder.is_visible();
        let has_any_d2d = self.d2d.has_live_factory()
            || self.main_surf.has_d2d_target()
            || self.hud_surf.as_ref().is_some_and(|s| s.has_d2d_target())
            || self.radial_surf.as_ref().is_some_and(|s| s.has_d2d_target())
            || self.finder.has_d2d_target();

        if !has_any_d2d {
            self.last_d2d_used_at = None;
            return;
        }

        // 1. Periodic 200-frame cap under continuous active overlay (HUD / Mini-Player / Hub)
        //    so D3D10Warp internal texture & command caches stay strictly bounded forever.
        if self.d2d.draw_count() >= 200 {
            self.release_all_d2d_resources();
            self.last_d2d_used_at = if d2d_in_use { Some(Instant::now()) } else { None };
            return;
        }

        // 2. Idle teardown: 2 seconds after all D2D overlays/HUD/radial/finder close,
        //    drop all ID2D1DCRenderTargets + ID2D1Factory so WARP's ID3D11Device frees to 0 bytes.
        if d2d_in_use {
            self.last_d2d_used_at = Some(Instant::now());
        } else {
            let idle_since = *self.last_d2d_used_at.get_or_insert_with(Instant::now);
            if idle_since.elapsed() >= Duration::from_secs(2) {
                self.release_all_d2d_resources();
                self.last_d2d_used_at = None;
            }
        }
    }

    fn adjust_timer_rate(&mut self) {
        let desired_ms = self.companion.frame_interval(self.finder.fast(), &self.radial);
        if desired_ms != self.timer_ms {
            self.timer_ms = desired_ms;
            unsafe {
                let _ = SetTimer(self.main_hwnd, ANIM_TIMER_ID, desired_ms, None);
            }
        }
        self.sync_radial_vsync();
    }

    fn prepare_screenshot(&mut self, full: bool) -> Option<DeferredScreenshot> {
        self.finder.hide();
        if screenshot_ui::is_open() {
            return None;
        }
        let had_radial = self.radial_visible;
        self.hide_radial_immediate();
        let was_visible = !self.companion.is_desktop_hidden();
        Some(DeferredScreenshot {
            main_hwnd: self.main_hwnd,
            hud_hwnd: self.hud_hwnd,
            bus: self.companion.bus.clone(),
            lang: self.companion.lang(),
            was_visible,
            was_hud_visible: self.hud_visible,
            full,
            hide_companion: self.companion.settings.hide_on_screenshot,
            had_radial,
        })
    }

    fn handle_tray_cmd(&mut self, cmd: u32) -> DeferredActions {
        let mut deferred = DeferredActions::default();
        match cmd {
            TRAY_CMD_SHOW => {
                self.companion.user_hidden = !self.companion.user_hidden;
                self.sync_visibility();
            }
            TRAY_REMINDER => {
                deferred.open_panels.push(self.prepare_open_panel(Some("quick"), None));
            }
            TRAY_CMD_SETTINGS => {
                deferred.open_panels.push(self.prepare_open_panel(None, None));
            }
            TRAY_CMD_SYS_MONITOR => {
                self.companion.settings.sys_monitor_enabled =
                    !self.companion.settings.sys_monitor_enabled;
                let _ = storage::save_settings(&self.companion.settings);
                *self.shared_settings.lock().unwrap_or_else(|e| e.into_inner()) =
                    self.companion.settings.clone();
                settings_ui::push_quick_toggles(
                    self.companion.settings.sys_monitor_enabled,
                    self.companion.settings.dock_to_taskbar,
                );
                if self.companion.settings.sys_monitor_enabled {
                    self.sys_force_flag.store(true, Ordering::Relaxed);
                }
                self.companion.hud_needs_redraw = true;
                self.update_hud();
                if self.radial_visible {
                    self.update_radial();
                }
            }
            TRAY_CMD_DND => {
                let prev_dnd = self.companion.settings.dnd;
                self.companion.settings.dnd = !prev_dnd;
                let _ = storage::save_settings(&self.companion.settings);
                *self.shared_settings.lock().unwrap_or_else(|e| e.into_inner()) =
                    self.companion.settings.clone();
                settings_ui::push_dnd(self.companion.settings.dnd);
                self.companion.apply_dnd_transition(prev_dnd);
                self.present_main();
                self.update_hud();
                self.adjust_timer_rate();
            }
            TRAY_CMD_SCREENSHOT => {
                deferred.screenshot = self.prepare_screenshot(false);
            }
            TRAY_CMD_TEST_BREAK => {
                self.companion.show_break_bubble(false);
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_RESET_TIMER => {
                let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                self.companion.handle_event(AppEvent::ResetBreakTimer, wa);
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_AWAY_BREAK => {
                self.companion.toggle_away_break();
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_RESET_POS => {
                let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                self.companion.handle_event(AppEvent::ResetWindowPosition, wa);
                self.sync_shared_position();
                self.present_main();
                self.update_hud();
            }
            TRAY_CMD_REMOTE_DISPLAY => {
                deferred.open_panels.push(self.prepare_open_panel(Some("remote"), None));
            }
            TRAY_CMD_QUIT => {
                deferred.destroy_main_hwnd = Some(self.main_hwnd);
            }
            _ => {}
        }
        deferred
    }

    fn prepare_open_panel(
        &mut self,
        tab: Option<&str>,
        files: Option<file_actions::DropMenu>,
    ) -> DeferredOpenPanel {
        let (cx, _, _, top, _, bottom) = self.companion.pet_screen_bounds();
        if tab == Some("quick") {
            self.companion.radial_suppressed = true;
            self.companion.hovered_pet = false;
            self.companion.hovered_radial = false;
            self.hide_radial_immediate();
        } else {
            self.companion.daily_stats.save();
        }
        DeferredOpenPanel {
            bus: self.companion.bus.clone(),
            shared_settings: self.shared_settings.clone(),
            sys_preview_flag: self.sys_preview_flag.clone(),
            sys_force_flag: self.sys_force_flag.clone(),
            remote: self.remote.clone(),
            achievements: self.companion.achievements.clone(),
            last_sys_metrics: self.companion.last_sys_metrics.clone(),
            pet_bounds: (cx, top, bottom),
            tab: tab.map(str::to_string),
            files,
        }
    }

    fn drain_events(&mut self) -> DeferredActions {
        let mut deferred = DeferredActions::default();
        let mut drop_menu = None;
        let mut quit = false;
        let mut open_settings_tab: Option<Option<String>> = None;
        let mut take_shot: Option<bool> = None;

        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::FilesDropped(paths)
                    if self.companion.settings.file_actions && file_actions::use_menu(&paths) =>
                {
                    drop_menu = Some(file_actions::DropMenu {
                        paths,
                        lang: self.companion.lang(),
                        trash: self.companion.settings.drop_to_trash,
                        bus: self.companion.bus.clone(),
                    });
                }
                AppEvent::Quit => {
                    quit = true;
                    break;
                }
                AppEvent::OpenSettings(tab) => {
                    open_settings_tab = Some(tab);
                }
                AppEvent::TakeScreenshot { full } => {
                    take_shot = Some(full);
                }
                AppEvent::SysMetrics(ref m) => {
                    settings_ui::push_sys_metrics(m);
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(ev, wa);
                }
                AppEvent::SettingsUpdated(ref s) => {
                    self.remote.set_enabled(s.remote_display_enabled);
                    self.remote.set_ios_pwa_enabled(s.ios_pwa_enabled);
                    win_monitor::set_windows_notification_sounds_suppressed(
                        s.notifications_enabled && s.mute_system_notification_sound,
                    );
                    let wa = self.companion.pet_work_area();
                    self.companion.handle_event(ev, wa);
                    self.sync_shared_position();
                    self.sync_remote_visibility();
                    self.push_remote_snapshot(true, true);
                }
                AppEvent::RemoteCommand(cmd) => {
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    match cmd {
                        RemoteCommand::ClientConnected { .. } => {
                            if !self.companion.is_desktop_hidden() && self.desired_remote_hidden() {
                                self.hide_radial_immediate();
                                if self.companion.dragging {
                                    self.companion.dragging = false;
                                    self.companion.drag_moved = false;
                                    self.companion.clear_companion_click_suppress();
                                    deferred.release_capture = true;
                                }
                                let pet_wa = self.companion.pet_work_area();
                                self.companion.launch_swipe_out_to_bottom(pet_wa);
                                self.update_hud();
                                self.adjust_timer_rate();
                            } else {
                                self.sync_remote_visibility();
                            }
                            self.companion.refresh_system_volume();
                            if self.companion.settings.sys_monitor_enabled {
                                self.sys_force_flag.store(true, Ordering::Relaxed);
                            }
                            self.companion.needs_redraw = true;
                            self.push_remote_snapshot(true, true);
                            settings_ui::notify_remote_changed();
                        }
                        RemoteCommand::ClientDisconnected => {
                            let was_remote_hidden = self.companion.remote_hidden;
                            let was_swiping_out = self.companion.swipe_out_active;
                            let still_phone_only =
                                self.companion.settings.remote_display_mode == "phone_only";
                            if !still_phone_only
                                && !self.companion.user_hidden
                                && !self.companion.hidden_for_fs
                                && (was_remote_hidden || was_swiping_out)
                            {
                                let pet_wa = self.companion.pet_work_area();
                                self.companion.launch_swipe_in_from_bottom(pet_wa);
                            } else if self.companion.swipe_out_active {
                                self.companion.cancel_flight();
                            }
                            self.sync_remote_visibility();
                            if !was_remote_hidden && !self.companion.is_desktop_hidden() {
                                self.present_main();
                            }
                            self.adjust_timer_rate();
                            settings_ui::notify_remote_changed();
                        }
                        RemoteCommand::StateChanged => {
                            settings_ui::notify_remote_changed();
                        }
                        RemoteCommand::PetTap => {
                            self.companion.on_pet_poke(wa);
                            self.companion.needs_redraw = true;
                        }
                        RemoteCommand::PetShake => {
                            self.companion.trigger_remote_shake();
                            self.companion.needs_redraw = true;
                        }
                        RemoteCommand::BubbleClose(idx) => {
                            if self
                                .companion
                                .bubbles
                                .get(idx)
                                .and_then(|b| b.alarm())
                                .is_none()
                            {
                                self.companion.handle_hit_action(HitAction::BubbleClose(idx));
                            }
                        }
                        RemoteCommand::BubbleCopy(idx) => {
                            self.companion.handle_hit_action(HitAction::BubbleCopy(idx));
                        }
                        RemoteCommand::BubbleBodyClick(idx) => {
                            self.companion.handle_hit_action(HitAction::BubbleBodyClick(idx));
                        }
                        RemoteCommand::BubbleAction(idx, action_id) => {
                            self.companion
                                .handle_hit_action(HitAction::BubbleAction(idx, action_id));
                        }
                        RemoteCommand::MediaControl(mcmd) => {
                            let _ = crate::activity::control_media(&mcmd);
                        }
                        RemoteCommand::HubRequest => {
                            self.push_remote_snapshot(false, true);
                        }
                        RemoteCommand::HubClear(tab) => {
                            match tab.as_str() {
                                "notifs" => self.companion.notif_history.clear(),
                                "clip" => self.companion.clip_history.clear(),
                                _ => {}
                            }
                            self.companion.needs_redraw = true;
                            self.push_remote_snapshot(true, true);
                        }
                        RemoteCommand::HubNotifClick(idx) => {
                            self.companion.handle_hit_action(HitAction::HubNotifClick(idx));
                        }
                        RemoteCommand::HubNotifCopy(idx) => {
                            self.companion.handle_hit_action(HitAction::HubNotifCopy(idx));
                            self.push_remote_snapshot(false, true);
                        }
                        RemoteCommand::HubClipCopy(idx) => {
                            self.companion.handle_hit_action(HitAction::HubClipClick(idx));
                            self.push_remote_snapshot(false, true);
                        }
                        RemoteCommand::ToggleDnd => {
                            deferred.merge(self.handle_tray_cmd(TRAY_CMD_DND));
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ToggleAway => {
                            deferred.merge(self.handle_tray_cmd(TRAY_CMD_AWAY_BREAK));
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ResetBreak => {
                            deferred.merge(self.handle_tray_cmd(TRAY_CMD_RESET_TIMER));
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ToggleSysMonitor => {
                            deferred.merge(self.handle_tray_cmd(TRAY_CMD_SYS_MONITOR));
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::SetVolume(level) => {
                            if let Ok(v) = crate::sys_volume::set_system_volume(level) {
                                self.companion.apply_volume_state(v);
                            } else {
                                self.companion.refresh_system_volume();
                            }
                            self.push_remote_snapshot(true, false);
                        }
                        RemoteCommand::ToggleMute => {
                            if let Ok(v) = crate::sys_volume::toggle_system_mute() {
                                self.companion.apply_volume_state(v);
                            } else {
                                self.companion.refresh_system_volume();
                            }
                            self.push_remote_snapshot(true, false);
                        }
                    }
                }
                AppEvent::SkinsUpdated => {
                    settings_ui::reload_skins();
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(ev, wa);
                }
                AppEvent::SkinActivated(id) => {
                    self.shared_settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .active_skin_id = id.clone();
                    settings_ui::set_active_skin(&id);
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(AppEvent::SkinActivated(id), wa);
                }
                AppEvent::AchievementsUpdated(ref data) => {
                    settings_ui::push_achievements(data);
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(ev, wa);
                }
                AppEvent::SmokeStateChanged => {
                    let mut s = self.shared_settings.lock().unwrap_or_else(|e| e.into_inner());
                    s.smoke_timer_enabled = self.companion.settings.smoke_timer_enabled;
                    s.smoke_prompt_answered = self.companion.settings.smoke_prompt_answered;
                    s.smoke_daily_limit = self.companion.settings.smoke_daily_limit;
                    s.smoke_wake_hour = self.companion.settings.smoke_wake_hour;
                    s.smoke_sleep_hour = self.companion.settings.smoke_sleep_hour;
                    drop(s);
                    settings_ui::push_smoke_settings(
                        self.companion.settings.smoke_timer_enabled,
                        self.companion.settings.smoke_prompt_answered,
                        self.companion.settings.smoke_daily_limit,
                        self.companion.settings.smoke_wake_hour,
                        self.companion.settings.smoke_sleep_hour,
                    );
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(AppEvent::SmokeStateChanged, wa);
                }
                other => {
                    let wa = win_monitor::get_monitor_work_area_for_hwnd(self.main_hwnd);
                    self.companion.handle_event(other, wa);
                    self.sync_shared_position();
                }
            }
        }

        if quit {
            deferred.destroy_main_hwnd = Some(self.main_hwnd);
            return deferred;
        }
        if let Some(tab) = open_settings_tab {
            deferred
                .open_panels
                .push(self.prepare_open_panel(tab.as_deref(), None));
        }
        if let Some(menu) = drop_menu {
            deferred
                .open_panels
                .push(self.prepare_open_panel(Some("quick"), Some(menu)));
        }
        if let Some(full) = take_shot {
            deferred.screenshot = self.prepare_screenshot(full);
        }
        self.remote_state_pushed = false;
        if self.companion.needs_redraw {
            self.present_main();
        }
        if self.companion.hud_needs_redraw {
            self.update_hud();
        }
        if self.remote_active() {
            self.push_remote_snapshot(false, false);
        }
        deferred
    }
}

fn show_tray_menu_safe(hwnd: HWND) {
    // Read menu state first and RELEASE APP RefCell borrow BEFORE TrackPopupMenu modal loop!
    let menu_state = APP.with(|cell| {
        cell.try_borrow().ok().and_then(|g| {
            g.as_ref().map(|app| {
                (
                    app.companion.lang(),
                    app.companion.settings.sys_monitor_enabled,
                    app.companion.settings.dnd,
                    app.companion.user_hidden,
                    app.companion.away_started_at.is_some(),
                    app.remote.is_connected(),
                )
            })
        })
    });
    let Some((lang, sys_mon_enabled, dnd, user_hidden, away_active, remote_connected)) = menu_state else {
        return;
    };

    let chosen_cmd = unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let add_item = |id: u32, text: &str, checked: Option<bool>| {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let mut flags = MF_STRING;
            if let Some(c) = checked {
                flags |= if c { MF_CHECKED } else { MF_UNCHECKED };
            }
            let _ = AppendMenuW(hmenu, flags, id as usize, windows::core::PCWSTR(wide.as_ptr()));
        };

        // Exact v1.8.2 tray menu order & labels (main:src-tauri/src/lib.rs)
        add_item(TRAY_REMINDER, i18n::tr(lang, "Напомнить…", "Remind me…"), None);
        add_item(TRAY_CMD_SETTINGS, i18n::tr(lang, "Настройки...", "Settings..."), None);
        add_item(
            TRAY_CMD_SCREENSHOT,
            i18n::tr(lang, "Сделать скриншот", "Take screenshot"),
            None,
        );
        add_item(
            TRAY_CMD_SYS_MONITOR,
            i18n::tr(lang, "Мониторинг ПК", "PC Monitor"),
            Some(sys_mon_enabled),
        );
        add_item(
            TRAY_CMD_DND,
            i18n::tr(lang, "Режим «Не беспокоить»", "Do Not Disturb"),
            Some(dnd),
        );
        add_item(
            TRAY_CMD_AWAY_BREAK,
            i18n::tr(lang, "Перерыв", "Break"),
            Some(away_active),
        );
        add_item(
            TRAY_CMD_RESET_TIMER,
            i18n::tr(lang, "Сбросить таймер перерыва", "Reset break timer"),
            None,
        );
        let remote_lbl = if remote_connected {
            i18n::tr(lang, "Внешний экран (подключён)", "External Display (connected)")
        } else {
            i18n::tr(lang, "Внешний экран...", "External Display...")
        };
        add_item(TRAY_CMD_REMOTE_DISPLAY, remote_lbl, Some(remote_connected));
        let show_lbl = if user_hidden {
            i18n::tr(lang, "Показать", "Show")
        } else {
            i18n::tr(lang, "Показать / Скрыть", "Show / Hide")
        };
        add_item(TRAY_CMD_SHOW, show_lbl, None);
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        add_item(TRAY_CMD_QUIT, i18n::tr(lang, "Выход", "Quit"), None);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);
        cmd.0 as u32
    };

    if chosen_cmd != 0 {
        let deferred = APP.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(app) = guard.as_mut() {
                    return app.handle_tray_cmd(chosen_cmd);
                }
            }
            DeferredActions::default()
        });
        run_deferred_actions(deferred);
    }
}

fn loword_i16(l: isize) -> f32 {
    ((l as u16) as i16) as f32
}

fn hiword_i16(l: isize) -> f32 {
    (((l >> 16) as u16) as i16) as f32
}

unsafe extern "system" fn hud_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn radial_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if !app.radial_visible || app.companion.hub_open || settings_ui::popup_open() {
                            return;
                        }
                        if !app.radial_mouse_tracked {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            app.radial_mouse_tracked = true;
                        }
                        app.companion.hover_leave_at = None;
                        app.companion.hovered_radial = true;
                        let hit = app.radial.hit_test(lx, ly);
                        if hit != app.radial.hovered_action {
                            app.radial.hovered_action = hit;
                            app.adjust_timer_rate();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let mut handled = false;
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        let cur_id = if app.radial.hovered_action.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        };
                        if let Ok(hcur) = LoadCursorW(None, cur_id) {
                            SetCursor(hcur);
                            handled = true;
                        }
                    }
                }
            });
            if handled {
                return LRESULT(1);
            }
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.radial_mouse_tracked = false;
                        app.radial.pressed_action = None;
                        app.companion.hovered_radial = false;
                        let _had_hov = app.radial.hovered_action.take().is_some();
                        if app.companion.hovered_pet || app.radial_visible {
                            app.companion.hover_leave_at =
                                Some(Instant::now() + Duration::from_millis(280));
                        }
                        app.adjust_timer_rate();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            let mut deferred = DeferredActions::default();
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let hit = app.radial.hit_test(lx, ly);
                        if !app.radial_visible || !app.companion.is_radial_active() {
                            app.radial.pressed_action = None;
                            return;
                        }
                        if msg == WM_LBUTTONDOWN {
                            app.radial.pressed_action = hit;
                            app.adjust_timer_rate();
                            return;
                        }
                        let released = app.radial.release(hit);
                        app.adjust_timer_rate();
                        let Some(action) = released else { return };
                        match action {
                            radial_menu::RadialAction::Reminder => app
                                .companion
                                .bus
                                .send(AppEvent::OpenSettings(Some("quick".into()))),
                            radial_menu::RadialAction::Screenshot => {
                                deferred.screenshot = app.prepare_screenshot(false);
                            }
                            radial_menu::RadialAction::ToggleMonitor => {
                                app.companion.settings.sys_monitor_enabled =
                                    !app.companion.settings.sys_monitor_enabled;
                                let _ = storage::save_settings(&app.companion.settings);
                                *app.shared_settings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()) =
                                    app.companion.settings.clone();
                                settings_ui::push_quick_toggles(
                                    app.companion.settings.sys_monitor_enabled,
                                    app.companion.settings.dock_to_taskbar,
                                );
                                if app.companion.settings.sys_monitor_enabled {
                                    app.sys_force_flag.store(true, Ordering::Relaxed);
                                }
                                app.companion.hud_needs_redraw = true;
                                app.update_hud();
                                app.update_radial();
                            }
                            radial_menu::RadialAction::ToggleDock => {
                                let mut settings = app.companion.settings.clone();
                                settings.dock_to_taskbar = !settings.dock_to_taskbar;
                                let wa = app.companion.pet_work_area();
                                app.companion.handle_event(AppEvent::SettingsUpdated(settings), wa);
                                if app.companion.settings.dock_to_taskbar {
                                    app.radial.side_locked = false;
                                } else {
                                    app.companion.save_position();
                                }
                                let _ = storage::save_settings(&app.companion.settings);
                                *app.shared_settings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()) =
                                    app.companion.settings.clone();
                                settings_ui::push_quick_toggles(
                                    app.companion.settings.sys_monitor_enabled,
                                    app.companion.settings.dock_to_taskbar,
                                );
                                app.present_main();
                                app.update_hud();
                                app.update_radial();
                                app.adjust_timer_rate();
                            }
                            radial_menu::RadialAction::AwayBreak => {
                                app.companion.radial_suppressed = true;
                                app.companion.hovered_pet = false;
                                app.companion.hovered_radial = false;
                                app.companion.hover_leave_at = None;
                                app.hide_radial_immediate();
                                app.companion.toggle_away_break();
                                app.present_main();
                                app.update_hud();
                            }
                        }
                    }
                }
            });
            run_deferred_actions(deferred);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        let icon = APP.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|a| a.tray_icon))
        });
        if let Some(hicon) = icon {
            add_tray_icon(hwnd, hicon);
        }
        return LRESULT(0);
    }

    match msg {
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                screenshot::unregister_prtsc_ll_hook();
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.companion.daily_stats.save();
                            memory::STORE.with_borrow_mut(|m| m.save());
                            let _ = storage::save_achievements(&app.companion.achievements);
                        }
                    }
                });
                win_monitor::emergency_restore_all_windows_overrides();
            }
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            let new_scale = (new_dpi as f32 / 96.0).max(1.0);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let old_w = app.companion.win_w;
                        let old_h = app.companion.win_h;
                        app.companion.dpi_scale = new_scale;
                        let (nw, nh) =
                            compute_main_window_size(app.companion.settings.scale, new_scale);
                        app.companion.win_x += (old_w - nw) / 2;
                        app.companion.win_y += old_h - nh;
                        app.companion.win_w = nw;
                        app.companion.win_h = nh;
                        let wa = win_monitor::get_monitor_work_area_for_hwnd(hwnd);
                        app.companion.last_wa = wa;
                        if app.companion.settings.dock_to_taskbar {
                            app.companion.snap_to_taskbar(wa);
                        } else {
                            let (min_x, max_x, min_y, max_y) = app.companion.drag_bounds(wa);
                            app.companion.win_x = app.companion.win_x.clamp(min_x, max_x);
                            app.companion.win_y = app.companion.win_y.clamp(min_y, max_y);
                        }
                        app.companion.settings.pos_x = Some(app.companion.win_x);
                        app.companion.settings.pos_y = Some(app.companion.win_y);
                        app.sync_shared_position();
                        app.present_main();
                        app.update_hud();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let cx = app.companion.win_x + app.companion.win_w / 2;
                        let cy = app.companion.win_y + app.companion.win_h / 2;
                        let wa = win_monitor::get_monitor_work_area_for_point(cx, cy);
                        app.companion.last_wa = wa;
                        if app.companion.settings.dock_to_taskbar {
                            app.companion.snap_to_taskbar(wa);
                        } else {
                            let (min_x, max_x, min_y, max_y) = app.companion.drag_bounds(wa);
                            app.companion.win_x = app.companion.win_x.clamp(min_x, max_x);
                            app.companion.win_y = app.companion.win_y.clamp(min_y, max_y);
                        }
                        app.companion.settings.pos_x = Some(app.companion.win_x);
                        app.companion.settings.pos_y = Some(app.companion.win_y);
                        app.sync_shared_position();
                        app.present_main();
                        app.update_hud();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if msg == WM_CAPTURECHANGED && lparam.0 == hwnd.0 as isize {
                return LRESULT(0);
            }
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let was_dragging = app.companion.dragging;
                        let was_resizing = app.companion.hub_resizing.take().is_some();
                        if was_dragging {
                            app.companion.dragging = false;
                            let had_moved = app.companion.drag_moved;
                            app.companion.drag_moved = false;
                            app.companion.clear_companion_click_suppress();
                            if had_moved {
                                let wa = app.companion.pet_work_area();
                                app.companion.finish_drag(wa);
                                app.sync_shared_position();
                                app.adjust_timer_rate();
                            }
                        }
                        if was_resizing {
                            app.companion.note_companion_click_up(Instant::now());
                            let _ = storage::save_settings(&app.companion.settings);
                            app.sync_shared_position();
                        }
                        if was_dragging || was_resizing {
                            app.present_main();
                            app.update_hud();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_APP_EVENT => {
            let deferred = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        return app.drain_events();
                    }
                }
                DeferredActions::default()
            });
            run_deferred_actions(deferred);
            return LRESULT(0);
        }
        WM_APP_RADIAL_VSYNC => {
            // Unconditionally clear queued flag BEFORE borrowing APP so re-entrant
            // borrow failures can never leave the pacer deadlocked with queued=true.
            RADIAL_FRAME_QUEUED.store(false, Ordering::Release);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if screenshot_ui::is_open() {
                            app.radial_vsync.set_active(app.main_hwnd, false);
                            return;
                        }
                        let cursor = win_monitor::get_cursor_pos();
                        app.companion.update_radial_bridge(&app.radial, cursor);
                        let now_step = Instant::now();
                        let dt = now_step
                            .duration_since(app.radial_last_step)
                            .as_secs_f32()
                            .clamp(0.0005, 0.05);
                        app.radial_last_step = now_step;
                        let prev_rad_prog = app.radial.progress;
                        let radial_active = app.companion.is_radial_active();
                        let radial_busy = app.radial.step(radial_active, dt);
                        let radial_just_closed =
                            prev_rad_prog > 0.001 && app.radial.progress <= 0.001;

                        if radial_busy || radial_just_closed {
                            app.update_radial();
                        }
                        if radial_just_closed {
                            app.present_main();
                            app.update_hud();
                        }
                        app.sync_radial_vsync();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_APP_TRAY => {
            let mouse_msg = (lparam.0 & 0xFFFF) as u32;
            if mouse_msg == WM_RBUTTONUP {
                show_tray_menu_safe(hwnd);
            } else if mouse_msg == WM_LBUTTONDBLCLK {
                let mut deferred = DeferredActions::default();
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            deferred.open_panels.push(app.prepare_open_panel(None, None));
                        }
                    }
                });
                run_deferred_actions(deferred);
            }
            return LRESULT(0);
        }
        WM_CLIPBOARDUPDATE => {
            let hotkeys = APP.with(|cell| {
                let guard = cell.try_borrow().ok()?;
                let app = guard.as_ref()?;
                Some((
                    app.companion.settings.screenshot_hotkey.clone(),
                    app.companion.settings.screenshot_full_hotkey.clone(),
                ))
            });
            if let Some((hk_reg, hk_full)) = hotkeys {
                if let Some(full) = screenshot::try_claim_kernel_prtsc_clipboard(&hk_reg, &hk_full) {
                    let mut deferred = DeferredActions::default();
                    APP.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(app) = guard.as_mut() {
                                deferred.screenshot = app.prepare_screenshot(full);
                            }
                        }
                    });
                    run_deferred_actions(deferred);
                }
            }
            return LRESULT(0);
        }
        WM_HOTKEY => {
            activity::shortcut_input();
            let id = wparam.0 as i32;
            if settings_ui::capture_registered_shortcut(id) {
                return LRESULT(0);
            }
            if (clip_slots::MENU..=clip_slots::LAST).contains(&id) {
                let info = APP.with(|cell| {
                    let guard = cell.try_borrow().ok()?;
                    let pet = &guard.as_ref()?.companion;
                    Some((pet.lang(), pet.settings.clip_slots.clone()))
                });
                if let Some((lang, keys)) = info {
                    if let Some(msg) = clip_slots::run(id, lang, &keys, hwnd) {
                        APP.with(|cell| {
                            if let Ok(mut guard) = cell.try_borrow_mut() {
                                if let Some(app) = guard.as_mut() { app.companion.slot_notice(msg); }
                            }
                        });
                    }
                }
                return LRESULT(0);
            }
            if id == screenshot::REMINDER || id == screenshot::FINDER {
                APP.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(app) = g.as_mut() {
                            if id == screenshot::REMINDER {
                                app.companion
                                    .bus
                                    .send(AppEvent::OpenSettings(Some("quick".into())))
                            } else {
                                app.finder.requested = true
                            }
                        }
                    }
                });
            }
            let full = id == screenshot::HOTKEY_ID_FULL;
            if id == screenshot::HOTKEY_ID_REGION || full {
                screenshot::note_native_screenshot_hotkey();
                let mut deferred = DeferredActions::default();
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            deferred.screenshot = app.prepare_screenshot(full);
                        }
                    }
                });
                run_deferred_actions(deferred);
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            if wparam.0 == ANIM_TIMER_ID {
                if screenshot_ui::is_open() {
                    return LRESULT(0);
                }
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                        if !app.startup_trimmed && app.started_at.elapsed() >= Duration::from_secs(8) {
                            app.startup_trimmed = true;
                            win_monitor::trim_process_memory();
                        }
                        // Fast 150ms native RegisterHotKey upgrade while VK_SNAPSHOT is on LL fallback
                        if screenshot::is_prtsc_ll_active()
                            && app.last_prtsc_retry.elapsed() >= Duration::from_millis(150)
                        {
                            app.last_prtsc_retry = Instant::now();
                            screenshot::retry_missing(
                                app.main_hwnd,
                                &app.shared_settings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()),
                            );
                        }
                        // Fullscreen & remote system volume check every 1.2s
                        if app.last_fs_check.elapsed() >= Duration::from_millis(1200) {
                            app.last_fs_check = Instant::now();
                            screenshot::retry_missing(
                                app.main_hwnd,
                                &app.shared_settings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner()),
                            );
                            if app.remote_active() {
                                app.companion.refresh_system_volume();
                            }
                            app.companion.fullscreen = win_monitor::is_fullscreen_app_active()
                                || win_monitor::foreground_covers_monitor();
                            let fs = app.companion.settings.hide_in_fullscreen && app.companion.fullscreen;
                            if fs != app.companion.hidden_for_fs {
                                app.companion.hidden_for_fs = fs;
                                app.sync_visibility();
                            }
                        }

                        let wa = app.companion.pet_work_area();
                        let cursor = win_monitor::get_cursor_pos();
                        let idle_ms = win_monitor::get_idle_ms();
                        let c = &mut app.companion;
                        if app.finder.tick(
                            &app.d2d,
                            &c.settings.finder,
                            c.compiled_skin.skin.accent.as_deref().unwrap_or("#50a8eb"),
                            cursor,
                            c.dragging || c.file_drag_over || c.fullscreen || c.activity.activity == "gaming",
                        ) {
                            c.found_cursor(cursor);
                        }
                        let invite_pending = c.settings.memory.consent.is_none();
                        c.update_radial_bridge(&app.radial, cursor);
                        let moved = c.tick(wa, cursor, idle_ms);
                        if invite_pending && c.settings.memory.consent == Some(false) {
                            app.shared_settings
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .memory
                                .consent = Some(false);
                            settings_ui::invitation_shown();
                            let _ = storage::save_settings(&c.settings);
                        }
                        app.sync_remote_visibility();
                        if moved && !app.companion.swipe_out_active {
                            app.sync_shared_position();
                        }

                        let now_step = Instant::now();
                        let radial_active = app.companion.is_radial_active();
                        let vsync_fresh = app.radial_vsync.is_active()
                            && now_step.duration_since(app.radial_last_step) < Duration::from_millis(12);
                        let (radial_busy, radial_just_closed) = if !vsync_fresh
                            && now_step.duration_since(app.radial_last_step) >= Duration::from_millis(2)
                        {
                            let dt = now_step
                                .duration_since(app.radial_last_step)
                                .as_secs_f32()
                                .clamp(0.001, 0.06);
                            app.radial_last_step = now_step;
                            let prev_rad_prog = app.radial.progress;
                            let busy = app.radial.step(radial_active, dt);
                            let closed =
                                prev_rad_prog > 0.001 && app.radial.progress <= 0.001;
                            (busy, closed)
                        } else {
                            (false, false)
                        };

                        app.remote_state_pushed = false;
                        if app.companion.needs_redraw || moved || radial_just_closed {
                            app.present_main();
                        }
                        if app.companion.hud_needs_redraw || moved || radial_just_closed {
                            app.update_hud();
                        }
                        let radial_layout_changed = app.radial_visible
                            && (app.companion.hub_open
                                || settings_ui::popup_open()
                                || app.companion.is_desktop_hidden()
                                || app.radial_layout_key
                                    != Some(app.current_radial_layout_key()));
                        if radial_busy || moved || radial_just_closed || radial_layout_changed {
                            app.update_radial();
                        }
                        if app.remote_active() {
                            app.push_remote_snapshot(false, false);
                        }
                        app.maintain_d2d_memory();
                        app.adjust_timer_rate();
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if app.companion.hub_open {
                                app.companion.hub_open = false;
                                app.present_main();
                                app.update_hud();
                            }
                        }
                    }
                });
                return LRESULT(0);
            }
        }
        WM_SETCURSOR => {
            let mut handled = false;
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                    let cur_id = match &app.last_hovered_action {
                        Some(HitAction::HubResize(HubResizeDir::N)) => IDC_SIZENS,
                        Some(HitAction::HubResize(HubResizeDir::W | HubResizeDir::E)) => IDC_SIZEWE,
                        Some(HitAction::HubResize(HubResizeDir::NW | HubResizeDir::SE)) => IDC_SIZENWSE,
                        Some(HitAction::HubResize(HubResizeDir::NE | HubResizeDir::SW)) => IDC_SIZENESW,
                        Some(
                            HitAction::BubbleClose(_)
                            | HitAction::BubbleCopy(_)
                            | HitAction::BubbleBodyClick(_)
                            | HitAction::BubbleAction(_, _)
                            | HitAction::HubTab(_)
                            | HitAction::HubClear
                            | HitAction::HubSettings
                            | HitAction::HubClose
                            | HitAction::HubNotifClick(_)
                            | HitAction::HubNotifCopy(_)
                            | HitAction::HubNotifDismiss(_)
                            | HitAction::HubClipClick(_)
                            | HitAction::MiniPlayerPrev
                            | HitAction::MiniPlayerPlayPause
                            | HitAction::MiniPlayerNext,
                        ) => IDC_HAND,
                        _ => IDC_ARROW,
                    };
                    if let Ok(hcur) = LoadCursorW(None, cur_id) {
                        SetCursor(hcur);
                        handled = true;
                    }
                    }
                }
            });
            if handled {
                return LRESULT(1);
            }
        }
        WM_LBUTTONDOWN => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            let mut want_capture = false;
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if app.companion.swipe_out_active {
                    return;
                }
                // Check topmost hit zone first
                let hit = app
                    .companion
                    .hit_zones
                    .iter()
                    .rev()
                    .find(|z| z.rect.contains(lx, ly))
                    .map(|z| z.action.clone());

                match hit {
                    Some(HitAction::HubResize(dir)) => {
                        app.companion.note_companion_click_down(Instant::now());
                        let cur = win_monitor::get_cursor_pos();
                        let d = app.companion.dpi_scale.max(1.0);
                        let (sw, sh) = app
                            .companion
                            .hub_rect
                            .map(|r| ((r.w / d).round() as u32, (r.h / d).round() as u32))
                            .unwrap_or((270, 220));
                        app.companion.hub_resizing = Some(dir);
                        app.companion.hub_resize_start_cursor = cur;
                        app.companion.hub_resize_start_size = (sw, sh);
                        want_capture = true;
                        app.present_main();
                    }
                    Some(HitAction::PetBody) => {
                        // Start potential drag/poke (do not reset rest timer on a stationary click)
                        app.companion.note_companion_click_down(Instant::now());
                        app.hide_radial_immediate();
                        let cur = win_monitor::get_cursor_pos();
                        app.companion.dragging = true;
                        app.companion.drag_moved = false;
                        app.companion.drag_dizzy_triggered = false;
                        app.companion.cancel_flight();
                        app.companion.gravity_dropping = false;
                        app.companion.drag_start_cursor = cur;
                        app.companion.drag_start_win = (app.companion.win_x, app.companion.win_y);
                        app.companion.drag_samples.clear();
                        app.companion.drag_samples.push_back((Instant::now(), cur.0, cur.1));
                        app.companion.shake_accum = 0.0;
                        want_capture = true;
                    }
                    Some(action) => {
                        if !matches!(action, HitAction::HubSettings | HitAction::HubNotifClick(_)) {
                            app.companion.note_companion_click_down(Instant::now());
                        }
                        app.companion.handle_hit_action(action);
                        app.present_main();
                        app.update_hud();
                    }
                    None => {}
                }
            });
            if want_capture && GetCapture() != hwnd {
                let _ = SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let lx = loword_i16(lparam.0);
            let ly = hiword_i16(lparam.0);
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if !app.mouse_tracked {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    app.mouse_tracked = true;
                }

                if app.companion.pointer_motion(win_monitor::get_cursor_pos()) {
                    app.present_main();
                    app.update_hud();
                    return;
                }

                // Pure v1.8.2 hover behavior: NO hover-petting!
                // Hover ONLY: (1) shows Mini-Player on media session, (2) pauses Bubble auto-hide, (3) highlights interactive UI controls.
                app.companion.cursor_local = Some((lx, ly));
                let top_hit = app
                    .companion
                    .hit_zones
                    .iter()
                    .rev()
                    .find(|z| z.rect.contains(lx, ly))
                    .map(|z| z.action.clone());

                // A bubble below the pet can overlap the stage's transparent foot padding.
                let over_pet = matches!(top_hit, Some(HitAction::PetBody));
                let over_mp = app
                    .companion
                    .hit_zones
                    .iter()
                    .any(|z| {
                        matches!(
                            z.action,
                            HitAction::MiniPlayerArea
                                | HitAction::MiniPlayerPrev
                                | HitAction::MiniPlayerPlayPause
                                | HitAction::MiniPlayerNext
                        ) && z.rect.contains(lx, ly)
                    });
                let over_bubble = app
                    .companion
                    .hit_zones
                    .iter()
                    .any(|z| {
                        matches!(
                            z.action,
                            HitAction::BubbleArea(_)
                                | HitAction::BubbleBodyClick(_)
                                | HitAction::BubbleClose(_)
                                | HitAction::BubbleCopy(_)
                                | HitAction::BubbleAction(_, _)
                        ) && z.rect.contains(lx, ly)
                    });

                app.companion.set_bubble_hovered(over_bubble);

                if !over_pet {
                    app.companion.radial_suppressed = false;
                }
                let prev_stage = app.companion.hovered_pet || app.companion.hovered_ui;
                let prev_radial = app.companion.is_radial_active();
                let now_stage = over_pet || over_mp;
                if now_stage {
                    app.companion.hover_leave_at = None;
                    app.companion.set_hovered_pet(over_pet);
                    app.companion.hovered_ui = over_mp;
                    if over_pet && !app.companion.is_radial_active() {
                        app.adjust_timer_rate();
                    }
                } else if prev_stage && !app.companion.hovered_radial {
                    if prev_radial || app.companion.hovered_ui {
                        if app.companion.hover_leave_at.is_none() {
                            app.companion.hover_leave_at = Some(Instant::now() + Duration::from_millis(280));
                        }
                    } else {
                        app.companion.set_hovered_pet(false);
                        app.companion.hovered_ui = false;
                        app.companion.hover_leave_at = None;
                    }
                }

                let action_changed = top_hit != app.last_hovered_action;
                app.last_hovered_action = top_hit;
                let stage_changed = (app.companion.hovered_pet || app.companion.hovered_ui) != prev_stage;
                let radial_changed = app.companion.is_radial_active() != prev_radial;

                if radial_changed {
                    app.radial_last_step = Instant::now();
                    if app.companion.is_radial_active() && app.radial.progress < 0.02 {
                        app.radial.step(true, 0.004);
                    }
                    app.present_main();
                    app.update_hud();
                    app.update_radial();
                    app.adjust_timer_rate();
                } else if (stage_changed && app.companion.activity.has_media_session && app.companion.settings.mini_player_enabled)
                    || (action_changed
                        && (app.companion.hub_open
                            || app.companion.has_visible_bubbles()
                            || (app.companion.activity.has_media_session
                                && app.companion.settings.mini_player_enabled)))
                {
                    app.present_main();
                    if stage_changed {
                        app.update_hud();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                if let Some(app) = guard.as_mut() {
                    app.mouse_tracked = false;
                    app.companion.cursor_local = None;
                    if !app.companion.dragging {
                        app.companion.clear_companion_click_down();
                    }
                    app.companion.radial_suppressed = false;
                    app.companion.set_bubble_hovered(false);
                    if (app.companion.hovered_pet || app.companion.hovered_ui)
                        && !app.companion.hovered_radial
                    {
                        if app.companion.is_radial_active() || app.companion.hovered_ui {
                            app.companion.hover_leave_at =
                                Some(Instant::now() + Duration::from_millis(280));
                        } else {
                            app.companion.set_hovered_pet(false);
                            app.companion.hovered_ui = false;
                            app.companion.hover_leave_at = None;
                        }
                    }
                    let had_action = app.last_hovered_action.take().is_some();
                    if had_action
                        && (app.companion.hub_open || app.companion.has_visible_bubbles())
                    {
                        app.present_main();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if app.companion.hub_resizing.take().is_some() {
                    app.companion.note_companion_click_up(Instant::now());
                    let _ = storage::save_settings(&app.companion.settings);
                    *app.shared_settings.lock().unwrap_or_else(|e| e.into_inner()) =
                        app.companion.settings.clone();
                    app.present_main();
                    return;
                }
                if !app.companion.dragging {
                    app.companion.note_companion_click_up(Instant::now());
                    return;
                }
                app.companion.dragging = false;
                let wa = app.companion.pet_work_area();

                if !app.companion.drag_moved {
                    app.companion.note_companion_click_up(Instant::now());
                    app.companion.radial_suppressed = true;
                    app.companion.set_hovered_pet(false);
                    app.companion.hovered_radial = false;
                    app.companion.hover_leave_at = None;
                    app.hide_radial_immediate();
                    app.companion.on_pet_poke(wa);
                    app.present_main();
                    app.update_hud();
                    return;
                }

                app.companion.clear_companion_click_suppress();
                app.companion.finish_drag(wa);
                app.sync_shared_position();
                app.adjust_timer_rate();
                app.present_main();
                app.update_hud();
            });
            // Release capture AFTER finishing drag/poke handling: Win32 synchronously dispatches
            // WM_CAPTURECHANGED before ReleaseCapture() returns.
            let _ = ReleaseCapture();
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.companion.note_companion_click_down(Instant::now());
                    }
                }
            });
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.companion.swipe_out_active {
                            return;
                        }
                        app.companion.note_companion_right_click_up(Instant::now());
                        app.companion.hub_open = !app.companion.hub_open;
                        if app.companion.hub_open {
                            app.hide_radial_immediate();
                            app.companion.dismiss_transient_bubbles_for_hub();
                            app.companion.hub_scroll = 0.0;
                        }
                        app.present_main();
                        app.update_hud();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            APP.with(|cell| {
                let Ok(mut guard) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(app) = guard.as_mut() else {
                    return;
                };
                if ctrl {
                    let step = if delta > 0 { 0.1 } else { -0.1 };
                    let next = (app.companion.settings.scale + step).clamp(0.5, 2.5);
                    if (next - app.companion.settings.scale).abs() > 0.001 {
                        let old_w = app.companion.win_w;
                        let old_h = app.companion.win_h;
                        app.companion.settings.scale = (next * 100.0).round() / 100.0;
                        let (nw, nh) =
                            compute_main_window_size(app.companion.settings.scale, app.companion.dpi_scale);
                        app.companion.win_x += (old_w - nw) / 2;
                        app.companion.win_y += old_h - nh;
                        app.companion.win_w = nw;
                        app.companion.win_h = nh;
                        let wa = win_monitor::get_monitor_work_area_for_hwnd(hwnd);
                        app.companion.last_wa = wa;
                        if app.companion.settings.dock_to_taskbar {
                            app.companion.snap_to_taskbar(wa);
                        } else {
                            let (min_x, max_x, min_y, max_y) = app.companion.drag_bounds(wa);
                            app.companion.win_x = app.companion.win_x.clamp(min_x, max_x);
                            app.companion.win_y = app.companion.win_y.clamp(min_y, max_y);
                        }
                        app.companion.settings.pos_x = Some(app.companion.win_x);
                        app.companion.settings.pos_y = Some(app.companion.win_y);
                        let _ = storage::save_settings(&app.companion.settings);
                        *app.shared_settings.lock().unwrap_or_else(|e| e.into_inner()) =
                        app.companion.settings.clone();
                        app.present_main();
                        app.update_hud();
                    }
                } else if app.companion.hub_open {
                    let step_px = 42.0 * app.companion.dpi_scale.max(1.0);
                    let dir = if delta > 0 { -step_px } else { step_px };
                    app.companion.hub_scroll =
                        (app.companion.hub_scroll + dir).clamp(0.0, app.companion.hub_max_scroll);
                    app.present_main();
                }
            });
            return LRESULT(0);
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                    if got > 0 {
                        let s = String::from_utf16_lossy(&buf[..got as usize]);
                        paths.push(PathBuf::from(s));
                    }
                }
            }
            DragFinish(hdrop);
            if !paths.is_empty() {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            app.companion.bus.send(AppEvent::FilesDropped(paths));
                            app.present_main();
                            app.update_hud();
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = RevokeDragDrop(hwnd);
            remove_tray_icon(hwnd);
            let _ = RemoveClipboardFormatListener(hwnd);
            screenshot::unregister_prtsc_ll_hook();
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.radial_vsync.stop();
                    }
                }
            });
            let _ = KillTimer(hwnd, ANIM_TIMER_ID);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod win_resource_tests {
    use super::{GetModuleHandleW, LoadIconW, HINSTANCE};

    #[test]
    fn app_icon_resource_id_is_one() {
        let res = windows::core::PCWSTR(std::ptr::without_provenance::<u16>(1));
        assert_eq!(
            res.0 as usize, 1,
            "MAKEINTRESOURCEW(1) must resolve to address 1, not align_of::<u16>()"
        );
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            let hicon = LoadIconW(hinst, res).unwrap_or_default();
            assert!(!hicon.is_invalid(), "embedded app icon resource #1 must load");
        }
    }
}

}
