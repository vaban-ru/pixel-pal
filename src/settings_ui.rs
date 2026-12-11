//! Pure-Rust lazy-created Settings Control Panel window using Win32 + egui 0.34 + egui_software_backend.
//! Matches the exact Telegram Day / Night (Vaban VPN Panel) design system from v1.8.2:
//! flat 16px cards, pill sidebar navigation with vector icons, animated Telegram pill switches,
//! capsule buttons, dark Windows 11 titlebar, and zero RAM retained when closed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{
    Align, Color32, ColorImage, Context, CornerRadius, Event, FontData, FontDefinitions, FontFamily,
    Key, Layout, Margin, Modifiers, PointerButton, Pos2, RawInput, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2, Visuals,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowPlacement, IsIconic,
    KillTimer, LoadCursorW, LoadIconW, RegisterClassW, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, CS_DBLCLKS, CW_USEDEFAULT, IDC_ARROW, SWP_NOMOVE, SWP_NOZORDER,
    SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, WINDOWPLACEMENT, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE, WM_SYSCHAR,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use crate::achievements::ACHIEVEMENTS;
use crate::daily_stats::{
    avg_cpm, format_day_label, format_duration, DailyStatsData, DailyStatsStore,
};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::remote_display::RemoteServerHandle;
use crate::skin_engine::{render_skin, CompiledSkin, CompanionMood, PixelStage, RenderState};
use crate::skins::{load_all_skins, validate_skin_json, SkinRecord, SKIN_PROMPT};
use crate::storage::{self, AchievementsData, AppSettings};
use crate::sys_monitor::{self, SysMetricsPayload};
use crate::sys_monitor_fmt::{build_hud_rows, LevelClass};
use crate::updater::{self, UpdateInfo};

const SETTINGS_CLASS: windows::core::PCWSTR = w!("PixelPalNativeSettings");
const SETTINGS_TIMER_ID: usize = 42;

#[derive(Clone, Copy)]
struct Palette {
    dark: bool,
    bg: Color32,
    surface: Color32,
    surface_sunken: Color32,
    surface_hover: Color32,
    border: Color32,
    border_control: Color32,
    ink: Color32,
    ink_secondary: Color32,
    ink_muted: Color32,
    primary: Color32,
    primary_hover: Color32,
    accent: Color32,
    accent_soft: Color32,
    field_bg: Color32,
    field_bg_hover: Color32,
    success: Color32,
    success_soft: Color32,
    danger: Color32,
    danger_soft: Color32,
}

impl Palette {
    fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                bg: Color32::from_rgb(0x15, 0x1e, 0x27),
                surface: Color32::from_rgb(0x1d, 0x27, 0x33),
                surface_sunken: Color32::from_rgb(0x18, 0x21, 0x2b),
                surface_hover: Color32::from_rgb(0x23, 0x2e, 0x3c),
                border: Color32::from_rgb(0x28, 0x34, 0x42),
                border_control: Color32::from_rgb(0x5d, 0x6c, 0x7b),
                ink: Color32::from_rgb(0xf5, 0xf6, 0xf7),
                ink_secondary: Color32::from_rgb(0xaa, 0xb6, 0xc2),
                ink_muted: Color32::from_rgb(0x85, 0x93, 0xa1),
                primary: Color32::from_rgb(0x50, 0xa8, 0xeb),
                primary_hover: Color32::from_rgb(0x64, 0xb5, 0xef),
                accent: Color32::from_rgb(0x50, 0xa8, 0xeb),
                accent_soft: Color32::from_rgb(0x1f, 0x3a, 0x52),
                field_bg: Color32::from_rgb(0x2b, 0x36, 0x43),
                field_bg_hover: Color32::from_rgb(0x33, 0x40, 0x4f),
                success: Color32::from_rgb(0x5f, 0xc9, 0x7c),
                success_soft: Color32::from_rgb(0x18, 0x31, 0x26),
                danger: Color32::from_rgb(0xee, 0x68, 0x6f),
                danger_soft: Color32::from_rgb(0x3a, 0x1f, 0x26),
            }
        } else {
            Self {
                dark: false,
                bg: Color32::from_rgb(0xf0, 0xf2, 0xf5),
                surface: Color32::from_rgb(0xff, 0xff, 0xff),
                surface_sunken: Color32::from_rgb(0xf4, 0xf4, 0xf5),
                surface_hover: Color32::from_rgb(0xf2, 0xf3, 0xf5),
                border: Color32::from_rgb(0xe7, 0xe8, 0xec),
                border_control: Color32::from_rgb(0xa2, 0xac, 0xb4),
                ink: Color32::from_rgb(0x00, 0x00, 0x00),
                ink_secondary: Color32::from_rgb(0x5e, 0x62, 0x66),
                ink_muted: Color32::from_rgb(0x70, 0x75, 0x79),
                primary: Color32::from_rgb(0x33, 0x90, 0xec),
                primary_hover: Color32::from_rgb(0x2a, 0x82, 0xd9),
                accent: Color32::from_rgb(0x33, 0x90, 0xec),
                accent_soft: Color32::from_rgb(0xe8, 0xf2, 0xfd),
                field_bg: Color32::from_rgb(0xec, 0xed, 0xef),
                field_bg_hover: Color32::from_rgb(0xe2, 0xe4, 0xe8),
                success: Color32::from_rgb(0x1f, 0x8a, 0x3c),
                success_soft: Color32::from_rgb(0xe6, 0xf5, 0xea),
                danger: Color32::from_rgb(0xe5, 0x39, 0x35),
                danger_soft: Color32::from_rgb(0xfd, 0xec, 0xec),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Skins,
    Breaks,
    Notifications,
    Screenshots,
    System,
    Monitor,
    Remote,
    Stats,
    Achievements,
    Updates,
}

impl SettingsTab {
    pub fn from_name(s: &str) -> Self {
        match s {
            "breaks" => Self::Breaks,
            "notifications" => Self::Notifications,
            "screenshots" => Self::Screenshots,
            "system" => Self::System,
            "monitor" => Self::Monitor,
            "remote" => Self::Remote,
            "stats" => Self::Stats,
            "achievements" => Self::Achievements,
            "updates" => Self::Updates,
            _ => Self::Skins,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordingHotkey {
    None,
    Region,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Secondary,
    Danger,
    DangerSoft,
}

#[derive(Clone, Copy)]
enum NavIcon {
    Skins,
    Breaks,
    Notifications,
    Screenshots,
    System,
    Monitor,
    Remote,
    Stats,
    Achievements,
    Updates,
    Theme,
    Lang,
}

struct SettingsWindow {
    hwnd: HWND,
    bus: EventBus,
    shared_settings: Arc<Mutex<AppSettings>>,
    preview_flag: Arc<AtomicBool>,
    force_metrics_flag: Arc<AtomicBool>,
    remote: RemoteServerHandle,
    qr_cache: Option<(String, TextureHandle)>,

    ctx: Context,
    sw: EguiSoftwareRender,
    fb: Vec<[u8; 4]>,
    width: usize,
    height: usize,
    dpi_scale: f32,
    last_dark_titlebar: Option<bool>,
    start_time: Instant,
    pending_events: Vec<Event>,
    cursor_pos: Pos2,

    // UI state
    tab: SettingsTab,
    settings: AppSettings,
    achievements: AchievementsData,
    daily_stats: DailyStatsData,
    skins: Vec<SkinRecord>,
    skin_thumbs: HashMap<String, TextureHandle>,
    acc_thumbs: HashMap<String, TextureHandle>,
    studio_json: String,
    studio_mood: CompanionMood,
    studio_compiled: Option<CompiledSkin>,
    studio_tex: Option<TextureHandle>,
    studio_stage: PixelStage,
    studio_errors: Vec<String>,
    studio_warnings: Vec<String>,
    delete_confirm_skin: Option<(String, String)>,
    ignored_apps_text: String,
    local_drives: Vec<String>,
    disk_select_open: bool,
    last_metrics: Option<SysMetricsPayload>,
    recording_hotkey: RecordingHotkey,
    update_status: Arc<Mutex<UpdateUiStatus>>,
    toast: Option<(String, Instant)>,
    dirty: bool,
}

#[derive(Clone, Default)]
struct UpdateUiStatus {
    checking: bool,
    installing: bool,
    info: Option<UpdateInfo>,
    error: Option<String>,
}

thread_local! {
    static SETTINGS_WIN: RefCell<Option<Box<SettingsWindow>>> = const { RefCell::new(None) };
    static SETTINGS_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

pub fn push_sys_metrics(m: &SysMetricsPayload) {
    SETTINGS_WIN.with(|c| {
        if let Some(win) = c.borrow_mut().as_mut() {
            win.last_metrics = Some(m.clone());
            if win.tab == SettingsTab::Monitor {
                win.dirty = true;
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

pub fn notify_remote_changed() {
    SETTINGS_WIN.with(|c| {
        if let Some(win) = c.borrow_mut().as_mut() {
            win.dirty = true;
            unsafe {
                let _ = InvalidateRect(win.hwnd, None, false);
            }
        }
    });
}

pub fn push_achievements(data: &AchievementsData) {
    SETTINGS_WIN.with(|c| {
        if let Some(win) = c.borrow_mut().as_mut() {
            win.achievements = data.clone();
            win.dirty = true;
            unsafe {
                let _ = InvalidateRect(win.hwnd, None, false);
            }
        }
    });
}

pub fn push_dnd(dnd: bool) {
    SETTINGS_WIN.with(|c| {
        if let Some(win) = c.borrow_mut().as_mut() {
            if win.settings.dnd != dnd {
                win.settings.dnd = dnd;
                win.dirty = true;
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

pub fn push_quick_toggles(sys_monitor_enabled: bool, dock_to_taskbar: bool) {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                if win.settings.sys_monitor_enabled != sys_monitor_enabled
                    || win.settings.dock_to_taskbar != dock_to_taskbar
                {
                    win.settings.sys_monitor_enabled = sys_monitor_enabled;
                    win.settings.dock_to_taskbar = dock_to_taskbar;
                    win.dirty = true;
                    unsafe {
                        let _ = InvalidateRect(win.hwnd, None, false);
                    }
                }
            }
        }
    });
}

pub fn push_toast(msg: String) {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.set_toast(msg);
                win.dirty = true;
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

pub fn reload_skins() {
    SETTINGS_WIN.with(|c| {
        if let Some(win) = c.borrow_mut().as_mut() {
            win.skins = load_all_skins();
            win.skin_thumbs.clear();
            win.dirty = true;
            unsafe {
                let _ = InvalidateRect(win.hwnd, None, false);
            }
        }
    });
}

fn apply_dwm_dark_titlebar(hwnd: HWND, dark: bool) {
    let val: BOOL = if dark { BOOL(1) } else { BOOL(0) };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

pub fn open_or_focus(
    bus: EventBus,
    shared_settings: Arc<Mutex<AppSettings>>,
    preview_flag: Arc<AtomicBool>,
    force_metrics_flag: Arc<AtomicBool>,
    remote: RemoteServerHandle,
    achievements: AchievementsData,
    last_metrics: Option<SysMetricsPayload>,
    initial_tab: Option<&str>,
) {
    let tab = initial_tab.map(SettingsTab::from_name);
    let existing = SETTINGS_WIN.with(|c| c.borrow().as_ref().map(|w| w.hwnd));
    if let Some(hwnd) = existing {
        SETTINGS_WIN.with(|c| {
            if let Some(win) = c.borrow_mut().as_mut() {
                if let Some(t) = tab {
                    win.tab = t;
                    win.sync_preview_flag();
                }
                win.settings = shared_settings.lock().unwrap().clone();
                win.ignored_apps_text = win.settings.ignored_apps.join(", ");
                win.daily_stats = DailyStatsStore::load().data;
                win.dirty = true;
            }
        });
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
        }
        return;
    }

    let settings = shared_settings.lock().unwrap().clone();
    let start_tab = tab.unwrap_or(SettingsTab::Skins);

    unsafe {
        let Ok(hmod) = GetModuleHandleW(None) else {
            return;
        };
        let hinst: HINSTANCE = hmod.into();

        SETTINGS_CLASS_REG.with(|reg| {
            if !*reg.borrow() {
                let hicon =
                    LoadIconW(hinst, windows::core::PCWSTR(1 as *const u16)).unwrap_or_default();
                let wc = WNDCLASSW {
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(settings_wnd_proc),
                    hInstance: hinst,
                    hIcon: hicon,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: SETTINGS_CLASS,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let title = if settings.language == "en" {
            w!("Pixel Pal — Settings")
        } else {
            w!("Pixel Pal — Настройки")
        };

        let Ok(hwnd) = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
            SETTINGS_CLASS,
            title,
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1160,
            840,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };

        let dpi = GetDpiForWindow(hwnd);
        let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        // Restore saved window geometry & maximized state (clamped to visible work area)
        let saved_max = settings.settings_win_maximized;
        let def_w = (940.0 * dpi_scale).round() as i32;
        let def_h = (680.0 * dpi_scale).round() as i32;
        let init_w = settings
            .settings_win_w
            .filter(|&w| w >= 480 && w <= 7680)
            .map(|w| w as i32)
            .unwrap_or(def_w);
        let init_h = settings
            .settings_win_h
            .filter(|&h| h >= 360 && h <= 4320)
            .map(|h| h as i32)
            .unwrap_or(def_h);
        if let (Some(sx), Some(sy)) = (settings.settings_win_x, settings.settings_win_y) {
            let wa = crate::win_monitor::get_monitor_work_area_for_point(sx + init_w / 2, sy + 40);
            let max_x = (wa.work.x + wa.work.w - 160).max(wa.work.x);
            let max_y = (wa.work.y + wa.work.h - 100).max(wa.work.y);
            let cx = sx.clamp(wa.work.x - init_w + 160, max_x);
            let cy = sy.clamp(wa.work.y, max_y);
            let _ = SetWindowPos(hwnd, HWND::default(), cx, cy, init_w, init_h, SWP_NOZORDER);
        } else {
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                init_w,
                init_h,
                SWP_NOMOVE | SWP_NOZORDER,
            );
        }

        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let w = (rc.right - rc.left).max(1) as usize;
        let h = (rc.bottom - rc.top).max(1) as usize;

        let ctx = Context::default();
        install_windows_fonts(&ctx);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(true)
            .with_allow_raster_opt(true);

        let skins = load_all_skins();
        let active_skin = skins
            .iter()
            .find(|s| s.id == settings.active_skin_id)
            .or_else(|| skins.first())
            .cloned();
        let studio_compiled = active_skin
            .as_ref()
            .map(|r| CompiledSkin::compile(r.skin.clone()));

        let ignored_apps_text = settings.ignored_apps.join(", ");
        let mut win = Box::new(SettingsWindow {
            hwnd,
            bus,
            shared_settings,
            preview_flag,
            force_metrics_flag,
            remote,
            qr_cache: None,
            ctx,
            sw,
            fb: vec![[39, 30, 21, 255]; w * h],
            width: w,
            height: h,
            dpi_scale,
            last_dark_titlebar: None,
            start_time: Instant::now(),
            pending_events: Vec::new(),
            cursor_pos: Pos2::ZERO,
            tab: start_tab,
            settings,
            achievements,
            daily_stats: DailyStatsStore::load().data,
            skins,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            studio_json: String::new(),
            studio_mood: CompanionMood::Neutral,
            studio_compiled,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: Vec::new(),
            delete_confirm_skin: None,
            ignored_apps_text,
            local_drives: sys_monitor::list_local_drives(),
            disk_select_open: false,
            last_metrics,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus::default())),
            toast: None,
            dirty: true,
        });
        win.sync_preview_flag();
        win.render_frame();

        SETTINGS_WIN.with(|c| {
            *c.borrow_mut() = Some(win);
        });

        let _ = SetTimer(hwnd, SETTINGS_TIMER_ID, 55, None);
        let _ = ShowWindow(hwnd, if saved_max { SW_SHOWMAXIMIZED } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn install_windows_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoeui".to_owned());
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
        fonts
            .font_data
            .insert("seguisym".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("seguisym".to_owned());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("seguisym".to_owned());
    }
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consola".to_owned());
    }
    ctx.set_fonts(fonts);
}

// ============================================================================
// Crisp Vector Icons (matching settings.html Lucide/Telegram SVG icons)
// ============================================================================
fn draw_nav_icon(p: &egui::Painter, rect: Rect, icon: NavIcon, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.5, color);
    match icon {
        NavIcon::Skins => {
            // Smile / face icon
            p.circle_stroke(c, 6.5, s);
            p.circle_filled(Pos2::new(c.x - 2.3, c.y - 1.5), 1.1, color);
            p.circle_filled(Pos2::new(c.x + 2.3, c.y - 1.5), 1.1, color);
            p.line_segment([Pos2::new(c.x - 2.6, c.y + 2.0), Pos2::new(c.x, c.y + 3.2)], s);
            p.line_segment([Pos2::new(c.x, c.y + 3.2), Pos2::new(c.x + 2.6, c.y + 2.0)], s);
        }
        NavIcon::Breaks => {
            // Clock
            p.circle_stroke(c, 6.5, s);
            p.line_segment([c, Pos2::new(c.x, c.y - 3.6)], s);
            p.line_segment([c, Pos2::new(c.x + 2.8, c.y + 1.4)], s);
        }
        NavIcon::Notifications => {
            // Bell
            p.rect_stroke(
                Rect::from_center_size(Pos2::new(c.x, c.y - 0.8), Vec2::new(9.5, 9.0)),
                CornerRadius { nw: 5, ne: 5, sw: 1, se: 1 },
                s,
                StrokeKind::Inside,
            );
            p.line_segment([Pos2::new(c.x - 6.0, c.y + 3.8), Pos2::new(c.x + 6.0, c.y + 3.8)], s);
            p.line_segment([Pos2::new(c.x - 1.6, c.y + 6.0), Pos2::new(c.x + 1.6, c.y + 6.0)], s);
        }
        NavIcon::Screenshots => {
            // Crop / viewfinder frame
            let r = Rect::from_center_size(c, Vec2::new(12.5, 10.0));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            p.circle_stroke(c, 2.3, s);
        }
        NavIcon::System => {
            // Monitor
            let r = Rect::from_center_size(Pos2::new(c.x, c.y - 1.4), Vec2::new(13.0, 9.0));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            p.line_segment([Pos2::new(c.x, c.y + 3.1), Pos2::new(c.x, c.y + 6.0)], s);
            p.line_segment([Pos2::new(c.x - 3.5, c.y + 6.0), Pos2::new(c.x + 3.5, c.y + 6.0)], s);
        }
        NavIcon::Monitor => {
            // Activity heartbeat wave
            let pts = [
                Pos2::new(c.x - 6.5, c.y),
                Pos2::new(c.x - 3.5, c.y),
                Pos2::new(c.x - 1.5, c.y - 5.2),
                Pos2::new(c.x + 1.5, c.y + 5.2),
                Pos2::new(c.x + 3.5, c.y),
                Pos2::new(c.x + 6.5, c.y),
            ];
            p.add(Shape::line(pts.to_vec(), s));
        }
        NavIcon::Remote => {
            // Smartphone / external screen icon
            let r = Rect::from_center_size(c, Vec2::new(9.2, 13.6));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Middle);
            p.circle_filled(Pos2::new(c.x, r.bottom() - 2.3), 1.0, color);
        }
        NavIcon::Stats => {
            // 3-bar chart icon
            let base = c.y + 5.8;
            p.line_segment([Pos2::new(c.x - 5.0, base), Pos2::new(c.x - 5.0, c.y + 0.5)], Stroke::new(2.0, color));
            p.line_segment([Pos2::new(c.x, base), Pos2::new(c.x, c.y - 5.2)], Stroke::new(2.0, color));
            p.line_segment([Pos2::new(c.x + 5.0, base), Pos2::new(c.x + 5.0, c.y - 2.0)], Stroke::new(2.0, color));
        }
        NavIcon::Achievements => {
            // Medal / star
            p.circle_stroke(Pos2::new(c.x, c.y - 1.6), 4.6, s);
            p.line_segment([Pos2::new(c.x - 2.4, c.y + 2.4), Pos2::new(c.x - 3.6, c.y + 6.5)], s);
            p.line_segment([Pos2::new(c.x + 2.4, c.y + 2.4), Pos2::new(c.x + 3.6, c.y + 6.5)], s);
        }
        NavIcon::Updates => {
            // Download arrow + tray
            p.line_segment([Pos2::new(c.x, c.y - 6.0), Pos2::new(c.x, c.y + 2.2)], s);
            p.line_segment([Pos2::new(c.x - 3.0, c.y - 0.6), Pos2::new(c.x, c.y + 2.5)], s);
            p.line_segment([Pos2::new(c.x + 3.0, c.y - 0.6), Pos2::new(c.x, c.y + 2.5)], s);
            p.line_segment([Pos2::new(c.x - 5.5, c.y + 5.5), Pos2::new(c.x + 5.5, c.y + 5.5)], s);
        }
        NavIcon::Theme => {
            // Half-moon / sun ring
            p.circle_stroke(c, 5.5, s);
            p.circle_filled(Pos2::new(c.x + 1.6, c.y), 2.4, color);
        }
        NavIcon::Lang => {
            // Globe
            p.circle_stroke(c, 6.0, s);
            p.line_segment([Pos2::new(c.x - 6.0, c.y), Pos2::new(c.x + 6.0, c.y)], s);
            p.line_segment([Pos2::new(c.x, c.y - 6.0), Pos2::new(c.x, c.y + 6.0)], s);
        }
    }
}

// ============================================================================
// Exact Telegram / Vaban VPN Custom Widgets
// ============================================================================
fn tg_switch(ui: &mut egui::Ui, pal: Palette, on: &mut bool) -> bool {
    let desired = Vec2::new(40.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
    let p = ui.painter();

    let track_bg = if *on { pal.accent } else { pal.surface_sunken };
    let track_border = if *on {
        pal.accent
    } else if resp.hovered() {
        pal.ink_muted
    } else {
        pal.border_control
    };
    p.rect_filled(rect, CornerRadius::same(12), track_bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.5, track_border),
        StrokeKind::Inside,
    );

    let radius = 6.5 + 2.5 * how_on;
    let cx = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), how_on);
    let knob_col = if *on { Color32::WHITE } else { pal.ink_secondary };
    p.circle_filled(Pos2::new(cx, rect.center().y), radius, knob_col);

    resp.changed()
}

fn tg_switch_row(
    ui: &mut egui::Ui,
    pal: Palette,
    title: &str,
    desc: &str,
    on: &mut bool,
    top_border: bool,
) -> bool {
    if top_border {
        let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(sep_rect, 0.0, pal.border);
    }
    let mut changed = false;
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - 54.0).max(120.0);
        ui.allocate_ui_with_layout(
            Vec2::new(text_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.label(RichText::new(title).size(14.0).color(pal.ink));
                if !desc.is_empty() {
                    ui.add_space(1.0);
                    ui.add(
                        egui::Label::new(RichText::new(desc).size(12.0).color(pal.ink_muted))
                            .wrap(),
                    );
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if tg_switch(ui, pal, on) {
                changed = true;
            }
        });
    });
    ui.add_space(10.0);
    changed
}

fn tg_capsule_btn(
    ui: &mut egui::Ui,
    pal: Palette,
    label: &str,
    kind: BtnKind,
    enabled: bool,
) -> egui::Response {
    let (bg, bg_hover, fg) = match kind {
        BtnKind::Primary => (pal.primary, pal.primary_hover, Color32::WHITE),
        BtnKind::Secondary => (pal.field_bg, pal.field_bg_hover, pal.ink),
        BtnKind::Danger => (pal.danger, pal.danger, Color32::WHITE),
        BtnKind::DangerSoft => (pal.danger_soft, pal.danger_soft, pal.danger),
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(13.5),
        fg,
    );
    let desired = Vec2::new((galley.size().x + 32.0).max(88.0), 34.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    let fill = if !enabled {
        bg.gamma_multiply(0.45)
    } else if resp.hovered() {
        bg_hover
    } else {
        bg
    };
    let text_col = if enabled { fg } else { fg.gamma_multiply(0.55) };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(17), fill);
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.5),
        text_col,
    );
    resp
}

/// Crisp custom Telegram/Chrome-style range slider (perfectly circular thumb + aligned 4px track).
fn tg_slider_f64(
    ui: &mut egui::Ui,
    pal: Palette,
    width: f32,
    val: &mut f64,
    min: f64,
    max: f64,
    step: f64,
) -> bool {
    let thumb_r: f32 = 7.5;
    let desired = Vec2::new(width.max(60.0), 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let track_l = rect.left() + thumb_r + 1.0;
    let track_r = (rect.right() - thumb_r - 1.0).max(track_l + 1.0);
    let track_w = track_r - track_l;

    let mut changed = false;
    if (resp.clicked() || resp.dragged()) && max > min {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_l) / track_w).clamp(0.0, 1.0) as f64;
            let raw = min + t * (max - min);
            let snapped = if step > 0.0 {
                let n = ((raw - min) / step).round();
                (min + n * step).clamp(min, max)
            } else {
                raw.clamp(min, max)
            };
            // Avoid float drift like 0.30000000000000004
            let clean = (snapped * 10000.0).round() / 10000.0;
            if (clean - *val).abs() > 1e-6 {
                *val = clean;
                changed = true;
                resp.mark_changed();
            }
        }
    }

    let frac = if max > min {
        ((*val - min) / (max - min)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let cy = rect.center().y;
    let thumb_x = track_l + frac * track_w;
    let track_h = 4.0;
    let track_rect = Rect::from_min_max(
        Pos2::new(track_l, cy - track_h * 0.5),
        Pos2::new(track_r, cy + track_h * 0.5),
    );
    let active_rect = Rect::from_min_max(
        Pos2::new(track_l, cy - track_h * 0.5),
        Pos2::new(thumb_x.max(track_l), cy + track_h * 0.5),
    );
    let track_bg = if pal.dark {
        Color32::from_rgb(0x2d, 0x3a, 0x49)
    } else {
        Color32::from_rgb(0xd4, 0xd8, 0xde)
    };

    let p = ui.painter();
    p.rect_filled(track_rect, CornerRadius::same(2), track_bg);
    if active_rect.width() > 0.5 {
        p.rect_filled(active_rect, CornerRadius::same(2), pal.accent);
    }

    let hot = resp.hovered() || resp.dragged();
    let cur_r = if resp.dragged() {
        8.5
    } else if resp.hovered() {
        8.0
    } else {
        thumb_r
    };
    if hot {
        p.circle_filled(
            Pos2::new(thumb_x, cy),
            cur_r + 4.0,
            pal.accent.gamma_multiply(0.22),
        );
    }
    let thumb_col = if hot { pal.primary_hover } else { pal.accent };
    p.circle_filled(Pos2::new(thumb_x, cy), cur_r, thumb_col);
    p.circle_stroke(
        Pos2::new(thumb_x, cy),
        cur_r,
        Stroke::new(
            1.0,
            if pal.dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 55)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 190)
            },
        ),
    );

    changed
}

/// Custom Telegram/Vaban `.base-input.base-select` dropdown (36px height, 10px radius, crisp vector chevron).
fn tg_select(
    ui: &mut egui::Ui,
    pal: Palette,
    id: &str,
    width: f32,
    selected: &mut String,
    options: &[String],
    open: &mut bool,
) -> bool {
    let mut changed = false;
    let desired = Vec2::new(width.max(96.0), 36.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    if resp.clicked() {
        *open = !*open;
    }

    let bg = if *open {
        pal.surface_sunken
    } else if resp.hovered() {
        pal.field_bg_hover
    } else {
        pal.field_bg
    };
    let border_col = if *open {
        pal.accent
    } else if resp.hovered() {
        pal.border_control.gamma_multiply(0.55)
    } else {
        Color32::TRANSPARENT
    };

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), bg);
    if border_col != Color32::TRANSPARENT {
        p.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, border_col),
            StrokeKind::Inside,
        );
    }

    // Selected text (left padding 12px)
    p.text(
        Pos2::new(rect.left() + 12.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        selected.as_str(),
        egui::FontId::proportional(13.5),
        pal.ink,
    );

    // Crisp vector chevron (flips upward when open)
    let cx = rect.right() - 16.0;
    let cy = rect.center().y;
    let chev = Stroke::new(1.5, if *open { pal.accent } else { pal.ink_secondary });
    if *open {
        p.line_segment([Pos2::new(cx - 4.0, cy + 2.0), Pos2::new(cx, cy - 2.0)], chev);
        p.line_segment([Pos2::new(cx, cy - 2.0), Pos2::new(cx + 4.0, cy + 2.0)], chev);
    } else {
        p.line_segment([Pos2::new(cx - 4.0, cy - 2.0), Pos2::new(cx, cy + 2.0)], chev);
        p.line_segment([Pos2::new(cx, cy + 2.0), Pos2::new(cx + 4.0, cy - 2.0)], chev);
    }

    // Floating dropdown menu anchored right below button (auto-flips upward if near bottom of window)
    if *open {
        let est_h = (options.len().max(1) as f32) * 32.0 + 10.0;
        let win_bottom = ui.ctx().content_rect().bottom();
        let popup_pos = if rect.bottom() + 4.0 + est_h > win_bottom - 8.0 && rect.top() - 4.0 - est_h >= 8.0 {
            Pos2::new(rect.left(), rect.top() - est_h - 4.0)
        } else {
            Pos2::new(rect.left(), rect.bottom() + 4.0)
        };
        let area_resp = egui::Area::new(egui::Id::new(id))
            .order(egui::Order::Foreground)
            .fixed_pos(popup_pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(4))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 16,
                        spread: 0,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, if pal.dark { 110 } else { 36 }),
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(width - 8.0);
                        ui.set_max_width(width - 8.0);
                        for opt in options {
                            let is_sel = opt == selected;
                            let (item_r, mut item_resp) =
                                ui.allocate_exact_size(Vec2::new(width - 8.0, 32.0), Sense::click());
                            item_resp = item_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let item_bg = if is_sel {
                                pal.accent_soft
                            } else if item_resp.hovered() {
                                pal.surface_hover
                            } else {
                                Color32::TRANSPARENT
                            };
                            let ip = ui.painter();
                            if item_bg != Color32::TRANSPARENT {
                                ip.rect_filled(item_r, CornerRadius::same(7), item_bg);
                            }
                            ip.text(
                                Pos2::new(item_r.left() + 10.0, item_r.center().y),
                                egui::Align2::LEFT_CENTER,
                                opt.as_str(),
                                egui::FontId::proportional(13.5),
                                if is_sel { pal.accent } else { pal.ink },
                            );
                            if is_sel {
                                // Crisp vector checkmark
                                let kx = item_r.right() - 14.0;
                                let ky = item_r.center().y;
                                let ks = Stroke::new(1.6, pal.accent);
                                ip.line_segment([Pos2::new(kx - 4.0, ky), Pos2::new(kx - 1.0, ky + 3.0)], ks);
                                ip.line_segment([Pos2::new(kx - 1.0, ky + 3.0), Pos2::new(kx + 4.5, ky - 3.0)], ks);
                            }
                            if item_resp.clicked() {
                                if !is_sel {
                                    *selected = opt.clone();
                                    changed = true;
                                }
                                *open = false;
                            }
                        }
                    });
            });

        // Close dropdown when clicking outside button & popup or pressing Escape
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let clicked_outside = ui.input(|i| i.pointer.any_pressed())
            && !resp.hovered()
            && !area_resp.response.rect.contains(
                ui.input(|i| i.pointer.interact_pos().unwrap_or(Pos2::new(-9999.0, -9999.0))),
            );
        if esc || clicked_outside {
            *open = false;
        }
    }

    changed
}

fn tg_slider_row_u32(
    ui: &mut egui::Ui,
    pal: Palette,
    label: &str,
    val: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    unit: &str,
) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).size(13.5).color(pal.ink_secondary));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let slider_w = (ui.available_width() - 74.0).max(120.0);
        let mut fval = *val as f64;
        if tg_slider_f64(ui, pal, slider_w, &mut fval, *range.start() as f64, *range.end() as f64, 1.0) {
            let next = (fval.round() as u32).clamp(*range.start(), *range.end());
            if next != *val {
                *val = next;
                changed = true;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{val} {unit}"))
                    .size(13.0)
                    .strong()
                    .color(pal.accent),
            );
        });
    });
    ui.add_space(12.0);
    changed
}

fn tg_slider_row_f64(
    ui: &mut egui::Ui,
    pal: Palette,
    label: &str,
    val: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    display: String,
) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).size(13.5).color(pal.ink_secondary));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let slider_w = (ui.available_width() - 74.0).max(120.0);
        changed |= tg_slider_f64(ui, pal, slider_w, val, *range.start(), *range.end(), step);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(display)
                    .size(13.0)
                    .strong()
                    .color(pal.accent),
            );
        });
    });
    ui.add_space(12.0);
    changed
}

fn tg_card(
    ui: &mut egui::Ui,
    pal: Palette,
    title: &str,
    subtitle: &str,
    header_actions: impl FnOnce(&mut egui::Ui),
    body: impl FnOnce(&mut egui::Ui),
) {
    let outer_w = ui.available_width();
    egui::Frame::NONE
        .fill(pal.surface)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin {
            left: 20,
            right: 20,
            top: 16,
            bottom: 18,
        })
        .show(ui, |ui| {
            ui.set_width((outer_w - 40.0).max(200.0));
            if !title.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(15.0).strong().color(pal.accent));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        header_actions(ui);
                    });
                });
                if !subtitle.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(subtitle).size(12.5).color(pal.ink_muted),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(12.0);
            }
            body(ui);
        });
    ui.add_space(16.0);
}

fn tg_page_header(ui: &mut egui::Ui, pal: Palette, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(22.0).strong().color(pal.ink));
    if !subtitle.is_empty() {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(subtitle).size(13.5).color(pal.ink_muted)).wrap());
    }
    ui.add_space(18.0);
}

impl SettingsWindow {
    fn lang(&self) -> Lang {
        Lang::from_str(&self.settings.language)
    }

    fn is_dark(&self) -> bool {
        match self.settings.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => crate::win_monitor::is_system_dark_mode(),
        }
    }

    fn sync_preview_flag(&self) {
        let want = self.tab == SettingsTab::Monitor;
        self.preview_flag.store(want, Ordering::Relaxed);
        if want {
            self.force_metrics_flag.store(true, Ordering::Relaxed);
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + std::time::Duration::from_secs(3)));
    }

    fn set_recording_hotkey(&mut self, next: RecordingHotkey) {
        let was_rec = self.recording_hotkey != RecordingHotkey::None;
        let now_rec = next != RecordingHotkey::None;
        self.recording_hotkey = next;
        if was_rec != now_rec {
            self.bus.send(AppEvent::SetHotkeyRecording(now_rec));
        }
    }

    fn commit_settings(&mut self) {
        self.settings.scale = self.settings.scale.clamp(0.5, 2.5);
        self.settings.opacity = self.settings.opacity.clamp(0.25, 1.0);
        self.settings.break_interval_min = self.settings.break_interval_min.clamp(1, 240);
        self.settings.idle_reset_min = self.settings.idle_reset_min.clamp(1, 30);
        self.settings.away_grace_sec = self.settings.away_grace_sec.clamp(0, 60);
        self.settings.min_break_min = self.settings.min_break_min.clamp(1, 15);
        self.settings.escalate_after_min = self.settings.escalate_after_min.clamp(1, 60);
        self.settings.bubble_font_size = self.settings.bubble_font_size.clamp(10, 22);
        self.settings.sys_monitor_interval_sec = self.settings.sys_monitor_interval_sec.clamp(1, 5);

        let _ = storage::save_settings(&self.settings);
        {
            let mut g = self.shared_settings.lock().unwrap();
            *g = self.settings.clone();
        }
        self.bus
            .send(AppEvent::SettingsUpdated(self.settings.clone()));
    }

    fn ensure_skin_thumb(&mut self, rec: &SkinRecord) -> TextureHandle {
        if let Some(h) = self.skin_thumbs.get(&rec.id) {
            return h.clone();
        }
        let compiled = CompiledSkin::compile(rec.skin.clone());
        let mut stage = PixelStage::new();
        let st = RenderState::default();
        render_skin(&mut stage, &compiled, &st);
        let rgba = stage.to_rgba_scaled(114, 100);
        let img = ColorImage::from_rgba_unmultiplied([114, 100], &rgba);
        let tex = self
            .ctx
            .load_texture(format!("skin_{}", rec.id), img, TextureOptions::NEAREST);
        self.skin_thumbs.insert(rec.id.clone(), tex.clone());
        tex
    }

    fn ensure_acc_thumb(&mut self, acc_id: &str, unlocked: bool) -> TextureHandle {
        let key = format!("{}_{}_{}", self.settings.active_skin_id, acc_id, unlocked);
        if let Some(h) = self.acc_thumbs.get(&key) {
            return h.clone();
        }
        let skin = self
            .skins
            .iter()
            .find(|s| s.id == self.settings.active_skin_id)
            .or_else(|| self.skins.first())
            .map(|r| r.skin.clone())
            .unwrap_or_else(|| crate::skins::load_single_skin("clawd"));
        let compiled = CompiledSkin::compile(skin);
        let mut stage = PixelStage::new();
        let mut st = RenderState::default();
        st.equipped_accessory = Some(acc_id.to_string());
        st.mood = CompanionMood::Happy;
        render_skin(&mut stage, &compiled, &st);
        let mut rgba = stage.to_rgba_scaled(62, 56);
        if !unlocked {
            // Subtle grayscale + dimmed alpha matching `.ach-card:not(.unlocked) .ach-preview`
            for px in rgba.chunks_exact_mut(4) {
                let lum = ((px[0] as u32 * 77 + px[1] as u32 * 150 + px[2] as u32 * 29) >> 8) as u8;
                px[0] = ((px[0] as u16 + lum as u16 * 3) / 4) as u8;
                px[1] = ((px[1] as u16 + lum as u16 * 3) / 4) as u8;
                px[2] = ((px[2] as u16 + lum as u16 * 3) / 4) as u8;
                px[3] = ((px[3] as u32 * 150) / 255) as u8;
            }
        }
        let img = ColorImage::from_rgba_unmultiplied([62, 56], &rgba);
        let tex = self
            .ctx
            .load_texture(format!("acc_{key}"), img, TextureOptions::NEAREST);
        self.acc_thumbs.insert(key, tex.clone());
        tex
    }

    fn update_studio_preview(&mut self) {
        let Some(ref comp) = self.studio_compiled else {
            return;
        };
        let t = self.start_time.elapsed().as_secs_f32();
        let now_ms = (t * 1000.0) as u64;
        let mut st = RenderState::default();
        st.mood = self.studio_mood;
        st.vfx_time = t;

        // 3-stage natural blink cycle (~3.4s period, matching settings.ts)
        let blink_mod = now_ms % 3400;
        st.blink_stage = if self.studio_mood == CompanionMood::Sleepy {
            0
        } else if blink_mod < 55 || (blink_mod >= 155 && blink_mod < 210) {
            1
        } else if blink_mod >= 55 && blink_mod < 155 {
            2
        } else {
            0
        };

        let mut gx = (t * 1.15).sin() * 0.7;
        let mut gy = (t * 0.85).cos() * 0.35;
        let mut bob_y = ((t * if self.studio_mood == CompanionMood::Sleepy { 1.8 } else { 2.8 }).sin() * 2.0).round();
        let mut shake_x = 0.0f32;
        let mut body_frame: &'static str = if (now_ms / 520) % 2 == 0 { "base" } else { "idle2" };
        let mut pupil_size: &'static str = "M";
        let mut blush_alpha = 0.0f32;
        let mut idle_scene = crate::skin_engine::IdleSceneKind::None;
        let mut butterfly_pos: Option<[i32; 2]> = None;
        let mut show_pillow = false;

        match self.studio_mood {
            CompanionMood::Happy => {
                bob_y = -((t * 4.8).sin().abs() * 3.0).round();
                body_frame = if (now_ms / 340) % 2 == 0 { "happy" } else { "base" };
                pupil_size = "L";
                blush_alpha = 0.45;
                idle_scene = crate::skin_engine::IdleSceneKind::WaveHello;
            }
            CompanionMood::Excited => {
                bob_y = -((t * 6.0).sin().abs() * 5.0).round();
                body_frame = if (now_ms / 260) % 2 == 0 { "bounce" } else { "happy" };
                pupil_size = "L";
                idle_scene = crate::skin_engine::IdleSceneKind::Juggling;
                gx = (t * 4.5).sin() * 0.65;
                gy = -0.7;
            }
            CompanionMood::Surprised => {
                pupil_size = "L";
                idle_scene = crate::skin_engine::IdleSceneKind::ButterflyChase;
                let sp = (t * 0.18).fract();
                let bx = (28.0 + 124.0 * sp + (sp * std::f32::consts::PI * 3.0).sin() * 12.0).round() as i32;
                let by = (24.0 + (sp * std::f32::consts::PI * 2.5).sin() * 12.0).round() as i32;
                butterfly_pos = Some([bx, by]);
                gx = ((bx - 90) as f32 / 48.0).clamp(-1.0, 1.0);
                gy = ((by - 78) as f32 / 48.0).clamp(-1.0, 1.0);
                body_frame = if (now_ms / 320) % 2 == 0 { "base" } else { "idle2" };
            }
            CompanionMood::Angry => {
                shake_x = ((t * 32.0).sin() * 2.0).round();
                bob_y = -((t * 5.5).sin().abs() * 3.0).round();
                body_frame = if (now_ms / 200) % 2 == 0 { "angry" } else { "bounce" };
                pupil_size = "S";
            }
            CompanionMood::Sleepy => {
                bob_y = ((t * 1.8).sin() * 1.0).round();
                body_frame = "sleep";
                show_pillow = true;
            }
            _ => {}
        }

        st.gaze_x = gx;
        st.gaze_y = gy;
        st.bob_y = bob_y;
        st.shake_x = shake_x;
        st.body_frame = body_frame;
        st.pupil_size = pupil_size;
        st.blush_alpha = blush_alpha;
        st.idle_scene = idle_scene;
        st.scene_progress = (t * 0.2).fract();
        st.butterfly_pos = butterfly_pos;
        st.show_pillow = show_pillow;

        render_skin(&mut self.studio_stage, comp, &st);
        let rgba = self.studio_stage.to_rgba_scaled(200, 184);
        let img = ColorImage::from_rgba_unmultiplied([200, 184], &rgba);
        // NOTE: egui_software_backend hashes only TextureId (not pixel content) for cached primitives,
        // so mutating an existing handle via `.set()` leaves the cached quad stale!
        // Replacing the TextureHandle allocates a fresh TextureId and drops/frees the previous one on the same frame.
        self.studio_tex = Some(self.ctx.load_texture(
            "studio_preview",
            img,
            TextureOptions::NEAREST,
        ));
    }

    fn render_frame(&mut self) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        if self.tab == SettingsTab::Skins {
            self.update_studio_preview();
        }

        let dark = self.is_dark();
        if self.last_dark_titlebar != Some(dark) {
            apply_dwm_dark_titlebar(self.hwnd, dark);
            self.last_dark_titlebar = Some(dark);
        }
        let pal = Palette::for_mode(dark);

        let mut vis = if dark { Visuals::dark() } else { Visuals::light() };
        vis.panel_fill = pal.bg;
        vis.window_fill = pal.surface;
        vis.extreme_bg_color = pal.field_bg;
        vis.override_text_color = Some(pal.ink);
        vis.selection.bg_fill = pal.accent;
        vis.selection.stroke = Stroke::new(1.0, pal.accent);
        vis.widgets.noninteractive.bg_fill = pal.surface;
        vis.widgets.noninteractive.bg_stroke = Stroke::NONE;
        vis.widgets.inactive.bg_fill = pal.field_bg;
        vis.widgets.inactive.bg_stroke = Stroke::NONE;
        vis.widgets.inactive.corner_radius = CornerRadius::same(10);
        vis.widgets.hovered.bg_fill = pal.field_bg_hover;
        vis.widgets.hovered.bg_stroke = Stroke::new(1.0, pal.accent);
        vis.widgets.hovered.corner_radius = CornerRadius::same(10);
        vis.widgets.active.bg_fill = pal.accent;
        vis.widgets.active.bg_stroke = Stroke::NONE;
        vis.widgets.active.corner_radius = CornerRadius::same(10);
        vis.slider_trailing_fill = true;
        self.ctx.set_visuals(vis);

        let logical_w = self.width as f32 / self.dpi_scale;
        let logical_h = self.height as f32 / self.dpi_scale;

        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(logical_w, logical_h))),
            time: Some(self.start_time.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.pending_events),
            modifiers: current_modifiers(),
            ..Default::default()
        };
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.dpi_scale);

        let ctx = self.ctx.clone();
        let out = ctx.run_ui(raw, |ui| {
            self.build_ui(ui, pal);
        });

        let bg = [pal.bg.b(), pal.bg.g(), pal.bg.r(), 255];
        self.fb.fill(bg);
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut buf_ref = BufferMutRef::new(&mut self.fb, self.width, self.height);
        self.sw
            .render(&mut buf_ref, &primitives, &out.textures_delta, out.pixels_per_point);
        self.dirty = false;
    }

    fn build_ui(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.lang();

        // ====================================================================
        // AppSidebar (236px, --surface, flat, pill nav items with vector icons)
        // ====================================================================
        egui::Panel::left("tg_sidebar")
            .resizable(false)
            .exact_size(236.0)
            .frame(egui::Frame::NONE.fill(pal.surface))
            .show_inside(ui, |ui| {
                // Brand header (64px)
                egui::Frame::NONE
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        top: 14,
                        bottom: 12,
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // 32x32 accent-soft rounded brand logo
                            let (logo_rect, _) =
                                ui.allocate_exact_size(Vec2::new(32.0, 32.0), Sense::hover());
                            let lp = ui.painter();
                            lp.rect_filled(logo_rect, CornerRadius::same(8), pal.accent_soft);
                            // Mini crisp pixel companion glyph
                            let c = logo_rect.center();
                            lp.rect_filled(
                                Rect::from_center_size(c, Vec2::new(14.0, 11.0)),
                                CornerRadius::same(2),
                                pal.accent,
                            );
                            lp.rect_filled(
                                Rect::from_center_size(Pos2::new(c.x - 3.0, c.y - 1.0), Vec2::new(2.5, 3.0)),
                                0.0,
                                pal.surface,
                            );
                            lp.rect_filled(
                                Rect::from_center_size(Pos2::new(c.x + 3.0, c.y - 1.0), Vec2::new(2.5, 3.0)),
                                0.0,
                                pal.surface,
                            );
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Pixel Pal").size(15.0).strong().color(pal.ink));
                                ui.label(
                                    RichText::new(i18n::tr(lang, "Панель управления", "Control Panel"))
                                        .size(12.0)
                                        .color(pal.ink_muted),
                                );
                            });
                        });
                    });

                // Navigation pills
                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(12, 4))
                    .show(ui, |ui| {
                        let nav_items = [
                            (SettingsTab::Skins, NavIcon::Skins, i18n::tr(lang, "Скины и промпт", "Skins & Prompt")),
                            (SettingsTab::Breaks, NavIcon::Breaks, i18n::tr(lang, "Перерывы", "Break Reminders")),
                            (SettingsTab::Notifications, NavIcon::Notifications, i18n::tr(lang, "Уведомления", "Notifications")),
                            (SettingsTab::Screenshots, NavIcon::Screenshots, i18n::tr(lang, "Скриншоты", "Screenshots")),
                            (SettingsTab::System, NavIcon::System, i18n::tr(lang, "Экран и система", "Display & System")),
                            (SettingsTab::Monitor, NavIcon::Monitor, i18n::tr(lang, "Мониторинг ПК", "PC Monitor")),
                            (SettingsTab::Remote, NavIcon::Remote, i18n::tr(lang, "Внешний экран", "External Display")),
                            (SettingsTab::Stats, NavIcon::Stats, i18n::tr(lang, "Статистика", "Statistics")),
                            (SettingsTab::Achievements, NavIcon::Achievements, i18n::tr(lang, "Ачивки и фишки", "Achievements & Extras")),
                            (SettingsTab::Updates, NavIcon::Updates, i18n::tr(lang, "Обновления", "Updates")),
                        ];
                        for (t, icon, lbl) in nav_items {
                            let active = self.tab == t;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(212.0, 36.0), Sense::click());
                            let fill = if active {
                                pal.accent_soft
                            } else if resp.hovered() {
                                pal.field_bg
                            } else {
                                Color32::TRANSPARENT
                            };
                            let fg = if active {
                                pal.accent
                            } else if resp.hovered() {
                                pal.ink
                            } else {
                                pal.ink_secondary
                            };
                            let p = ui.painter();
                            if fill != Color32::TRANSPARENT {
                                p.rect_filled(rect, CornerRadius::same(18), fill);
                            }
                            let icon_rect = Rect::from_center_size(
                                Pos2::new(rect.left() + 21.0, rect.center().y),
                                Vec2::new(16.0, 16.0),
                            );
                            draw_nav_icon(p, icon_rect, icon, fg);
                            p.text(
                                Pos2::new(rect.left() + 39.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                lbl,
                                egui::FontId::proportional(14.0),
                                fg,
                            );
                            if resp.clicked() {
                                self.tab = t;
                                self.set_recording_hotkey(RecordingHotkey::None);
                                if t == SettingsTab::Stats {
                                    self.daily_stats = DailyStatsStore::load().data;
                                }
                                self.sync_preview_flag();
                            }
                            ui.add_space(2.0);
                        }
                    });

                // Sidebar footer (border-top 1px, top-to-bottom: Language -> Theme -> DND, matching settings.html 1-to-1)
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 12,
                            right: 12,
                            top: 10,
                            bottom: 14,
                        })
                        .show(ui, |ui| {
                            // Bottom item: DND compact switch row
                            let mut dnd = self.settings.dnd;
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(i18n::tr(lang, "Не беспокоить", "Do Not Disturb"))
                                        .size(13.0)
                                        .color(pal.ink_secondary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_space(6.0);
                                    if tg_switch(ui, pal, &mut dnd) {
                                        self.settings.dnd = dnd;
                                        self.commit_settings();
                                    }
                                });
                            });
                            ui.add_space(6.0);

                            // Middle item: Theme row
                            let theme_lbl = match self.settings.theme.as_str() {
                                "dark" => i18n::tr(lang, "Тема: тёмная", "Theme: Dark"),
                                "light" => i18n::tr(lang, "Тема: светлая", "Theme: Light"),
                                _ => i18n::tr(lang, "Тема: как в системе", "Theme: System"),
                            };
                            if sidebar_footer_btn(ui, pal, NavIcon::Theme, theme_lbl) {
                                self.settings.theme = match self.settings.theme.as_str() {
                                    "system" => "dark".to_string(),
                                    "dark" => "light".to_string(),
                                    _ => "system".to_string(),
                                };
                                self.commit_settings();
                            }
                            ui.add_space(4.0);

                            // Top item: Language row
                            let lang_lbl = i18n::tr(lang, "Язык: Русский", "Language: English");
                            if sidebar_footer_btn(ui, pal, NavIcon::Lang, lang_lbl) {
                                self.settings.language = if self.settings.language == "en" {
                                    "ru".to_string()
                                } else {
                                    "en".to_string()
                                };
                                self.commit_settings();
                            }
                            ui.add_space(10.0);

                            let (sep_r, _) =
                                ui.allocate_exact_size(Vec2::new(212.0, 1.0), Sense::hover());
                            ui.painter().rect_filled(sep_r, 0.0, pal.border);
                        });
                });
            });

        // ====================================================================
        // Content Area (--bg, generous padding 24px 28px)
        // ====================================================================
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(pal.bg))
            .show_inside(ui, |ui| {
                let avail_w = ui.available_width();
                let content_w = (avail_w - 64.0).clamp(320.0, 760.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::NONE
                            .inner_margin(Margin {
                                left: 26,
                                right: 26,
                                top: 22,
                                bottom: 32,
                            })
                            .show(ui, |ui| {
                                ui.set_width(content_w);
                                ui.set_max_width(content_w);
                                match self.tab {
                                    SettingsTab::Skins => self.ui_skins_tab(ui, pal, lang),
                                    SettingsTab::Breaks => self.ui_breaks_tab(ui, pal, lang),
                                    SettingsTab::Notifications => {
                                        self.ui_notifications_tab(ui, pal, lang)
                                    }
                                    SettingsTab::Screenshots => {
                                        self.ui_screenshots_tab(ui, pal, lang)
                                    }
                                    SettingsTab::System => self.ui_system_tab(ui, pal, lang),
                                    SettingsTab::Monitor => self.ui_monitor_tab(ui, pal, lang),
                                    SettingsTab::Remote => self.ui_remote_tab(ui, pal, lang),
                                    SettingsTab::Stats => self.ui_stats_tab(ui, pal, lang),
                                    SettingsTab::Achievements => {
                                        self.ui_achievements_tab(ui, pal, lang)
                                    }
                                    SettingsTab::Updates => self.ui_updates_tab(ui, pal, lang),
                                }
                            });
                    });

                // Floating pill toast bottom-right (matching .toast)
                if let Some((ref msg, exp)) = self.toast {
                    if Instant::now() < exp {
                        let screen = ui.max_rect();
                        let galley = ui.painter().layout_no_wrap(
                            msg.clone(),
                            egui::FontId::proportional(13.0),
                            pal.ink,
                        );
                        let tw = galley.size().x + 32.0;
                        let th = 36.0;
                        let r = Rect::from_min_size(
                            Pos2::new(screen.right() - tw - 24.0, screen.bottom() - th - 20.0),
                            Vec2::new(tw, th),
                        );
                        let p = ui.painter();
                        p.rect_filled(r, CornerRadius::same(18), pal.surface);
                        p.rect_stroke(
                            r,
                            CornerRadius::same(18),
                            Stroke::new(1.0, pal.border),
                            StrokeKind::Inside,
                        );
                        p.text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            msg,
                            egui::FontId::proportional(13.0),
                            pal.ink,
                        );
                    } else {
                        self.toast = None;
                    }
                }
            });
    }

    // ========================================================================
    // TAB 1: Skins & Prompt
    // ========================================================================
    fn ui_skins_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Скины", "Skins"),
            i18n::tr(
                lang,
                "Выбери персонажа или создай нового через любую нейросеть по готовому промпту.",
                "Pick a character or generate a brand-new one with any AI using the built-in prompt.",
            ),
        );

        // Delete confirmation card if open
        if let Some((del_id, del_name)) = self.delete_confirm_skin.clone() {
            tg_card(
                ui,
                pal,
                i18n::tr(lang, "Удалить скин?", "Delete skin?"),
                "",
                |_| {},
                |ui| {
                    ui.label(
                        RichText::new(match lang {
                            Lang::Ru => format!(
                                "Скин «{del_name}» будет удалён без возможности восстановления."
                            ),
                            Lang::En => format!("Skin \"{del_name}\" will be permanently deleted."),
                        })
                        .color(pal.ink_secondary),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Удалить", "Delete"),
                            BtnKind::Danger,
                            true,
                        )
                        .clicked()
                        {
                            if storage::delete_custom_skin(&del_id).is_ok() {
                                if self.settings.active_skin_id == del_id {
                                    self.settings.active_skin_id = "clawd".to_string();
                                    self.commit_settings();
                                }
                                self.skins = load_all_skins();
                                self.skin_thumbs.clear();
                                self.bus.send(AppEvent::SkinsUpdated);
                                self.set_toast(i18n::tr(lang, "Скин удалён", "Skin deleted"));
                            }
                            self.delete_confirm_skin = None;
                        }
                        if tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Отмена", "Cancel"),
                            BtnKind::Secondary,
                            true,
                        )
                        .clicked()
                        {
                            self.delete_confirm_skin = None;
                        }
                    });
                },
            );
        }

        // 4-column flat skin cards (click whole card to activate; circular export/del buttons top-right)
        let skins_clone = self.skins.clone();
        let mut clicked_skin: Option<SkinRecord> = None;
        let mut export_skin: Option<SkinRecord> = None;
        let mut ask_delete: Option<(String, String)> = None;

        let avail_w = ui.available_width();
        let cols = ((avail_w + 12.0) / 162.0).floor().clamp(2.0, 4.0) as usize;
        let card_w = ((avail_w - 12.0 * (cols as f32 - 1.0)) / cols as f32).max(120.0);

        egui::Grid::new("tg_skins_grid")
            .num_columns(cols)
            .spacing([12.0, 12.0])
            .show(ui, |ui| {
                for (idx, rec) in skins_clone.iter().enumerate() {
                    let tex = self.ensure_skin_thumb(rec);
                    let active = self.settings.active_skin_id == rec.id;

                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(card_w, 174.0), Sense::click());
                    let hovered = resp.hovered();

                    // Top-right circular action buttons hit rects
                    let exp_r = Rect::from_min_size(
                        Pos2::new(rect.right() - 34.0, rect.top() + 8.0),
                        Vec2::new(26.0, 26.0),
                    );
                    let del_r = Rect::from_min_size(
                        Pos2::new(rect.right() - 64.0, rect.top() + 8.0),
                        Vec2::new(26.0, 26.0),
                    );
                    let ptr_pos = ui.ctx().pointer_hover_pos();
                    let over_exp = ptr_pos.map(|p| exp_r.contains(p)).unwrap_or(false);
                    let over_del = !rec.builtin && ptr_pos.map(|p| del_r.contains(p)).unwrap_or(false);

                    let bg = if active {
                        pal.accent_soft
                    } else if hovered {
                        pal.surface_hover
                    } else {
                        pal.surface
                    };
                    let p = ui.painter();
                    p.rect_filled(rect, CornerRadius::same(16), bg);
                    if active {
                        p.rect_stroke(
                            rect,
                            CornerRadius::same(16),
                            Stroke::new(2.0, pal.accent),
                            StrokeKind::Inside,
                        );
                    }

                    // Sprite thumbnail centered
                    let img_rect = Rect::from_center_size(
                        Pos2::new(rect.center().x, rect.top() + 66.0),
                        Vec2::new(114.0, 100.0),
                    );
                    p.image(
                        tex.id(),
                        img_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );

                    // Name + Meta
                    p.text(
                        Pos2::new(rect.center().x, rect.bottom() - 36.0),
                        egui::Align2::CENTER_CENTER,
                        &rec.name,
                        egui::FontId::proportional(14.0),
                        pal.ink,
                    );
                    let meta = if rec.builtin {
                        i18n::tr(lang, "Встроенный", "Built-in")
                    } else {
                        i18n::tr(lang, "Пользовательский", "Custom")
                    };
                    p.text(
                        Pos2::new(rect.center().x, rect.bottom() - 17.0),
                        egui::Align2::CENTER_CENTER,
                        meta,
                        egui::FontId::proportional(11.5),
                        pal.ink_muted,
                    );

                    // Circular Export button
                    p.circle_filled(
                        exp_r.center(),
                        13.0,
                        if over_exp { pal.accent } else { pal.field_bg },
                    );
                    p.text(
                        exp_r.center(),
                        egui::Align2::CENTER_CENTER,
                        "↓",
                        egui::FontId::proportional(13.0),
                        if over_exp { Color32::WHITE } else { pal.ink_secondary },
                    );

                    // Circular Delete button (custom skins only)
                    if !rec.builtin {
                        p.circle_filled(
                            del_r.center(),
                            13.0,
                            if over_del { pal.danger } else { pal.danger_soft },
                        );
                        p.text(
                            del_r.center(),
                            egui::Align2::CENTER_CENTER,
                            "×",
                            egui::FontId::proportional(14.0),
                            if over_del { Color32::WHITE } else { pal.danger },
                        );
                    }

                    if resp.clicked() {
                        if over_exp {
                            export_skin = Some(rec.clone());
                        } else if over_del {
                            ask_delete = Some((rec.id.clone(), rec.name.clone()));
                        } else {
                            clicked_skin = Some(rec.clone());
                        }
                    }

                    if (idx + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });

        if let Some(rec) = clicked_skin {
            self.settings.active_skin_id = rec.id.clone();
            self.studio_compiled = Some(CompiledSkin::compile(rec.skin));
            self.acc_thumbs.clear();
            self.commit_settings();
        }
        if let Some(rec) = export_skin {
            let fname = format!("{}.json", rec.id);
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(&fname)
                .add_filter("Pixel Pal Skin (JSON)", &["json"])
                .save_file()
            {
                if std::fs::write(&path, &rec.raw_json).is_ok() {
                    self.set_toast(match lang {
                        Lang::Ru => format!("Скин «{}» выгружен в .json", rec.name),
                        Lang::En => format!("Exported «{}» as .json", rec.name),
                    });
                }
            }
        }
        if let Some(d) = ask_delete {
            self.delete_confirm_skin = Some(d);
        }

        ui.add_space(16.0);

        // Studio Card (buttons in header right, 2-col body: JSON left, sunken preview right)
        let mut do_copy_prompt = false;
        let mut do_load_file = false;
        let mut do_save_skin = false;
        let mut json_changed = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Создать или загрузить скин", "Create or Import Skin"),
            i18n::tr(
                lang,
                "Скопируй промпт → отправь в нейросеть с описанием → вставь JSON ниже.",
                "Copy the prompt → send it to an AI with your description → paste the JSON below.",
            ),
            |ui| {
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Загрузить .json", "Load .json"),
                    BtnKind::Secondary,
                    true,
                )
                .clicked()
                {
                    do_load_file = true;
                }
                ui.add_space(4.0);
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Скопировать промпт", "Copy Prompt"),
                    BtnKind::Primary,
                    true,
                )
                .clicked()
                {
                    do_copy_prompt = true;
                }
            },
            |ui| {
                let total_w = ui.available_width();
                let preview_w = 224.0;
                let editor_w = (total_w - preview_w - 16.0).max(200.0);

                ui.horizontal_top(|ui| {
                    // Left: JSON editor + validation (exact .studio-editor)
                    ui.allocate_ui_with_layout(
                        Vec2::new(editor_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            let resp = ui.add(
                                egui::TextEdit::multiline(&mut self.studio_json)
                                    .desired_rows(13)
                                    .desired_width(editor_w)
                                    .font(egui::TextStyle::Monospace)
                                    .hint_text(i18n::tr(
                                        lang,
                                        "Вставь сюда JSON скина (поддерживаются companion-skin/1 и chip-skin/1)...",
                                        "Paste skin JSON here (supports companion-skin/1 and chip-skin/1)...",
                                    )),
                            );
                            if resp.changed() {
                                json_changed = true;
                            }
                            ui.add_space(8.0);

                            if !self.studio_errors.is_empty() {
                                egui::Frame::NONE
                                    .fill(pal.danger_soft)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        for e in self.studio_errors.iter().take(4) {
                                            ui.label(
                                                RichText::new(format!("• {e}"))
                                                    .color(pal.danger)
                                                    .size(12.0),
                                            );
                                        }
                                    });
                            } else if !self.studio_json.trim().is_empty() {
                                egui::Frame::NONE
                                    .fill(pal.success_soft)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.label(
                                            RichText::new(i18n::tr(
                                                lang,
                                                "✓ Скин валиден и готов к сохранению.",
                                                "✓ Skin JSON is valid and ready to save.",
                                            ))
                                            .color(pal.success)
                                            .size(12.0),
                                        );
                                    });
                            }
                        },
                    );

                    ui.add_space(16.0);

                    // Right: Sunken Preview Box 1-to-1 with .studio-preview (200x184 canvas + 6 circular 30x30 mood buttons + full-width Save button)
                    egui::Frame::NONE
                        .fill(pal.surface_sunken)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            let inner_w = preview_w - 24.0;
                            ui.set_width(inner_w);
                            ui.vertical(|ui| {
                                // 200x184 preview canvas matching #preview-canvas
                                let (canvas_r, _) = ui.allocate_exact_size(
                                    Vec2::new(inner_w, 184.0),
                                    Sense::hover(),
                                );
                                let cp = ui.painter();
                                cp.rect_filled(canvas_r, CornerRadius::same(10), pal.bg);
                                if let Some(ref tex) = self.studio_tex {
                                    cp.image(
                                        tex.id(),
                                        canvas_r,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                }

                                ui.add_space(10.0);

                                // Exact 6 circular 30x30 mood buttons in 1 row (gap: 4px, matching .preview-moods)
                                let moods = [
                                    (CompanionMood::Neutral, "Neutral"),
                                    (CompanionMood::Happy, "Happy"),
                                    (CompanionMood::Excited, "Excited"),
                                    (CompanionMood::Surprised, "Surprised"),
                                    (CompanionMood::Angry, "Angry"),
                                    (CompanionMood::Sleepy, "Sleepy"),
                                ];
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for &(m, tip) in &moods {
                                        let sel = self.studio_mood == m;
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(30.0, 30.0),
                                            Sense::click(),
                                        );
                                        let resp = resp.on_hover_text(tip);
                                        let p = ui.painter();
                                        let bg = if sel {
                                            pal.accent_soft
                                        } else if resp.hovered() {
                                            pal.field_bg_hover
                                        } else {
                                            pal.field_bg
                                        };
                                        p.circle_filled(r.center(), 15.0, bg);
                                        if sel {
                                            p.circle_stroke(
                                                r.center(),
                                                14.25,
                                                Stroke::new(1.5, pal.accent),
                                            );
                                        }
                                        draw_mood_emoji(p, r.center(), m);
                                        if resp.clicked() {
                                            self.studio_mood = m;
                                            self.dirty = true;
                                        }
                                    }
                                });

                                ui.add_space(10.0);

                                // Full-width Save & Apply button inside .studio-preview (matching settings.html!)
                                let can_save = !self.studio_json.trim().is_empty()
                                    && self.studio_errors.is_empty();
                                let (btn_r, btn_resp) = ui.allocate_exact_size(
                                    Vec2::new(inner_w, 34.0),
                                    if can_save { Sense::click() } else { Sense::hover() },
                                );
                                let fill = if !can_save {
                                    pal.primary.gamma_multiply(0.45)
                                } else if btn_resp.hovered() {
                                    pal.primary_hover
                                } else {
                                    pal.primary
                                };
                                let fg = if can_save {
                                    Color32::WHITE
                                } else {
                                    Color32::WHITE.gamma_multiply(0.55)
                                };
                                let bp = ui.painter();
                                bp.rect_filled(btn_r, CornerRadius::same(17), fill);
                                bp.text(
                                    btn_r.center(),
                                    egui::Align2::CENTER_CENTER,
                                    i18n::tr(lang, "Сохранить и применить", "Save & Apply"),
                                    egui::FontId::proportional(13.5),
                                    fg,
                                );
                                if can_save && btn_resp.clicked() {
                                    do_save_skin = true;
                                }
                            });
                        });
                });
            },
        );

        if do_copy_prompt {
            if crate::watcher::set_clipboard_text(SKIN_PROMPT).is_ok() {
                self.set_toast(i18n::tr(
                    lang,
                    "Промпт скопирован в буфер обмена",
                    "Prompt copied to clipboard",
                ));
            }
        }
        if do_load_file {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .pick_file()
            {
                if let Ok(txt) = std::fs::read_to_string(path) {
                    self.studio_json = txt;
                    self.revalidate_studio();
                }
            }
        }
        if json_changed {
            self.revalidate_studio();
        }
        if do_save_skin {
            let res = validate_skin_json(&self.studio_json);
            if res.valid {
                if let Some(skin) = res.skin {
                    if let Ok(saved_id) = storage::save_custom_skin(&skin.id, &res.cleaned_json) {
                        self.settings.active_skin_id = saved_id;
                        self.skins = load_all_skins();
                        self.skin_thumbs.clear();
                        self.studio_json.clear();
                        self.commit_settings();
                        self.bus.send(AppEvent::SkinsUpdated);
                        self.set_toast(i18n::tr(
                            lang,
                            "Скин сохранён и применён",
                            "Skin saved and applied",
                        ));
                    }
                }
            }
        }
    }

    fn revalidate_studio(&mut self) {
        if self.studio_json.trim().is_empty() {
            self.studio_errors.clear();
            self.studio_warnings.clear();
            return;
        }
        let res = validate_skin_json(&self.studio_json);
        self.studio_errors = res.errors;
        self.studio_warnings = res.warnings;
        if let Some(skin) = res.skin {
            self.studio_compiled = Some(CompiledSkin::compile(Arc::new(skin)));
        }
    }

    // ========================================================================
    // TAB 2: Breaks
    // ========================================================================
    fn ui_breaks_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Напоминания о перерывах", "Break Reminders"),
            i18n::tr(
                lang,
                "Таймер учитывает реальную активность за ПК. Если ты отошёл от клавиатуры и мыши, он сбросится сам.",
                "Tracks real active PC time. Stepping away from keyboard and mouse automatically resets the timer.",
            ),
        );

        let unit_min = i18n::tr(lang, "мин", "min");
        let mut changed = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Параметры таймера", "Timer Settings"),
            "",
            |_| {},
            |ui| {
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Напоминать встать через (минут)", "Remind to take a break after (minutes)"),
                    &mut self.settings.break_interval_min,
                    5..=180,
                    unit_min,
                );
                let unit_sec = i18n::tr(lang, "сек", "s");
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Считать, что я отошёл, при простое (минут)", "Consider me away after idle (minutes)"),
                    &mut self.settings.idle_reset_min,
                    1..=30,
                    unit_min,
                );
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(
                        lang,
                        "Задержка перед отсчётом «Перерыв» (секунд)",
                        "Delay before \"Break\" timer starts (seconds)",
                    ),
                    &mut self.settings.away_grace_sec,
                    0..=60,
                    unit_sec,
                );
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(
                        lang,
                        "Мин. время отдыха для «Перерыв» (минут)",
                        "Min. rest duration for \"Break\" (minutes)",
                    ),
                    &mut self.settings.min_break_min,
                    1..=15,
                    unit_min,
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::tr(
                            lang,
                            "После нажатия «Перерыв» (в радиальном меню, напоминании или трее) через заданную задержку начинается отсчёт бездействия. Вернёшься раньше минимума — помощник поворчит и не сбросит таймер.",
                            "After clicking \"Break\" (in the radial menu, reminder, or tray), idle tracking starts after the delay. Returning early makes Pal grumble without resetting the work timer.",
                        ))
                        .size(12.0)
                        .color(pal.ink_muted),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Переходить в настойчивый режим при игноре (минут)", "Escalate if ignored for (minutes)"),
                    &mut self.settings.escalate_after_min,
                    1..=30,
                    unit_min,
                );
                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Звуковые сигналы", "Sound effects"),
                    i18n::tr(
                        lang,
                        "Сигнал при напоминании, уведомлениях и клике",
                        "Play a subtle sound for reminders, notifications, and clicks",
                    ),
                    &mut self.settings.sound_enabled,
                    true,
                );
            },
        );

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Сводка дня", "Daily summary"),
            "",
            |_| {},
            |ui| {
                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Показывать сводку дня", "Show daily summary"),
                    i18n::tr(
                        lang,
                        "Pal расскажет, сколько ты сегодня работал и отдыхал.",
                        "Pal tells you how much you worked and rested today.",
                    ),
                    &mut self.settings.daily_summary_enabled,
                    false,
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Время сводки (ЧЧ:ММ)", "Summary time (HH:MM)"))
                            .size(13.5)
                            .color(pal.ink_secondary),
                    );
                    ui.add_space(10.0);
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.settings.daily_summary_time)
                                .desired_width(82.0)
                                .font(egui::TextStyle::Monospace),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
            },
        );

        let mut test_soft = false;
        let mut test_esc = false;
        let mut do_reset = false;
        let mut do_away = false;
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Проверка", "Test"),
            "",
            |_| {},
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Перерыв", "Break"),
                        BtnKind::Primary,
                        true,
                    )
                    .clicked()
                    {
                        do_away = true;
                    }
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Мягкое напоминание", "Soft reminder"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        test_soft = true;
                    }
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Настойчивый режим", "Escalated mode"),
                        BtnKind::DangerSoft,
                        true,
                    )
                    .clicked()
                    {
                        test_esc = true;
                    }
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Сбросить таймер", "Reset timer"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        do_reset = true;
                    }
                });
            },
        );

        if do_away {
            self.bus.send(AppEvent::ToggleAwayBreak);
            let grace = self.settings.away_grace_sec;
            self.set_toast(match lang {
                Lang::Ru => format!("Перерыв запущен — отсчёт начнётся через {grace} сек"),
                Lang::En => format!("Break started — idle tracking begins in {grace}s"),
            });
        }

        if test_soft {
            self.bus.send(AppEvent::TriggerTestBreak { escalated: false });
        }
        if test_esc {
            self.bus.send(AppEvent::TriggerTestBreak { escalated: true });
        }
        if do_reset {
            self.bus.send(AppEvent::ResetBreakTimer);
            self.set_toast(i18n::tr(lang, "Таймер перерыва перезапущен", "Break timer restarted"));
        }
        if changed {
            self.commit_settings();
        }
    }

    // ========================================================================
    // TAB 3: Notifications
    // ========================================================================
    fn ui_notifications_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Уведомления Windows", "Windows Notifications"),
            i18n::tr(
                lang,
                "Компаньон отслеживает системные уведомления (Telegram, почта, браузер, система) и кратко показывает их в облачке.",
                "Pixel Pal watches system notifications (Telegram, mail, browser, OS) and previews them in a speech bubble.",
            ),
        );

        let unit_sec = i18n::tr(lang, "сек", "sec");
        let mut changed = false;
        let mut toast_supp_changed = false;
        let mut send_test = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Обработка уведомлений", "Notification Handling"),
            "",
            |_| {},
            |ui| {
                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Реагировать на уведомления Windows", "React to Windows notifications"),
                    i18n::tr(lang, "Эмоция + облачко с названием приложения и текстом", "Show an expression and bubble with app name and message"),
                    &mut self.settings.notifications_enabled,
                    false,
                );
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Заменять всплывающие баннеры Windows", "Replace native Windows toast popups"),
                    i18n::tr(
                        lang,
                        "Скрывает стандартные тосты Windows, чтобы уведомления показывал только Pixel Pal (восстанавливаются при выходе)",
                        "Hides Windows popup banners so only Pixel Pal displays them (restored automatically on exit)",
                    ),
                    &mut self.settings.replace_windows_toasts,
                    true,
                ) {
                    changed = true;
                    toast_supp_changed = true;
                }

                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(12.0);

                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Сколько секунд показывать облачко", "Bubble display duration (seconds)"),
                    &mut self.settings.notification_duration_sec,
                    2..=20,
                    unit_sec,
                );
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Окно анти-спам группировки (секунд)", "Anti-spam grouping window (seconds)"),
                    &mut self.settings.notification_group_sec,
                    1..=15,
                    unit_sec,
                );
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Размер шрифта в облачке", "Bubble font size"),
                    &mut self.settings.bubble_font_size,
                    10..=22,
                    "px",
                );

                ui.label(
                    RichText::new(i18n::tr(
                        lang,
                        "Игнорируемые приложения (через запятую)",
                        "Ignored apps (comma-separated)",
                    ))
                    .size(13.5)
                    .color(pal.ink_secondary),
                );
                ui.add_space(4.0);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.ignored_apps_text)
                            .desired_width(ui.available_width())
                            .hint_text(i18n::tr(
                                lang,
                                "Например: Discord, Steam, Outlook",
                                "e.g. Discord, Steam, Outlook",
                            )),
                    )
                    .changed()
                {
                    self.settings.ignored_apps = self
                        .ignored_apps_text
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    changed = true;
                }
                ui.add_space(14.0);
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Проверить уведомление", "Test notification"),
                    BtnKind::Secondary,
                    true,
                )
                .clicked()
                {
                    send_test = true;
                }
            },
        );

        if send_test {
            self.bus.send(AppEvent::TriggerTestNotification);
        }
        if toast_supp_changed {
            let _ = crate::win_monitor::set_windows_toasts_suppressed(
                self.settings.replace_windows_toasts,
            );
        }
        if changed {
            self.commit_settings();
        }
    }

    // ========================================================================
    // TAB 4: Screenshots
    // ========================================================================
    fn ui_screenshots_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Скриншоты", "Screenshots"),
            i18n::tr(
                lang,
                "Выдели область, порисуй поверх и скопируй или сохрани. Щелчок без выделения берёт весь монитор.",
                "Select an area, draw on top, then copy or save. A click without dragging takes the whole monitor.",
            ),
        );

        let mut take_now = false;
        let mut changed = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Горячие клавиши", "Hotkeys"),
            "",
            |ui| {
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Сделать скриншот", "Take screenshot"),
                    BtnKind::Primary,
                    true,
                )
                .clicked()
                {
                    take_now = true;
                }
            },
            |ui| {
                // Region hotkey
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Скриншот области", "Area screenshot"))
                            .size(14.0)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Отключить", "Disable"),
                            BtnKind::Secondary,
                            !self.settings.screenshot_hotkey.is_empty(),
                        )
                        .clicked()
                        {
                            self.settings.screenshot_hotkey.clear();
                            self.set_recording_hotkey(RecordingHotkey::None);
                            changed = true;
                        }
                        ui.add_space(6.0);
                        let is_rec = self.recording_hotkey == RecordingHotkey::Region;
                        let lbl = if is_rec {
                            i18n::tr(lang, "Нажми сочетание…", "Press a combination…").to_string()
                        } else if self.settings.screenshot_hotkey.is_empty() {
                            i18n::tr(lang, "Не задано", "Not set").to_string()
                        } else {
                            format_hotkey_display(&self.settings.screenshot_hotkey)
                        };
                        if tg_capsule_btn(
                            ui,
                            pal,
                            &lbl,
                            if is_rec { BtnKind::Primary } else { BtnKind::Secondary },
                            true,
                        )
                        .clicked()
                        {
                            self.set_recording_hotkey(if is_rec {
                                RecordingHotkey::None
                            } else {
                                RecordingHotkey::Region
                            });
                        }
                    });
                });

                ui.add_space(10.0);
                let (sep_r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(10.0);

                // Fullscreen hotkey
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Скриншот всего экрана", "Full screen screenshot"))
                            .size(14.0)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Отключить", "Disable"),
                            BtnKind::Secondary,
                            !self.settings.screenshot_full_hotkey.is_empty(),
                        )
                        .clicked()
                        {
                            self.settings.screenshot_full_hotkey.clear();
                            self.set_recording_hotkey(RecordingHotkey::None);
                            changed = true;
                        }
                        ui.add_space(6.0);
                        let is_rec = self.recording_hotkey == RecordingHotkey::Full;
                        let lbl = if is_rec {
                            i18n::tr(lang, "Нажми сочетание…", "Press a combination…").to_string()
                        } else if self.settings.screenshot_full_hotkey.is_empty() {
                            i18n::tr(lang, "Не задано", "Not set").to_string()
                        } else {
                            format_hotkey_display(&self.settings.screenshot_full_hotkey)
                        };
                        if tg_capsule_btn(
                            ui,
                            pal,
                            &lbl,
                            if is_rec { BtnKind::Primary } else { BtnKind::Secondary },
                            true,
                        )
                        .clicked()
                        {
                            self.set_recording_hotkey(if is_rec {
                                RecordingHotkey::None
                            } else {
                                RecordingHotkey::Full
                            });
                        }
                    });
                });

                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::tr(
                            lang,
                            "Нажми на кнопку и затем нужное сочетание. Esc отменяет запись, Backspace отключает клавишу.",
                            "Click the button, then press the combination. Esc cancels, Backspace disables the hotkey.",
                        ))
                        .size(12.0)
                        .color(pal.ink_muted),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::tr(
                            lang,
                            "Чтобы назначить PrtSc, выключи его в Windows (Параметры → Специальные возможности → Клавиатура).",
                            "To bind PrintScreen, disable it in Windows (Settings → Accessibility → Keyboard).",
                        ))
                        .size(12.0)
                        .color(pal.ink_muted),
                    )
                    .wrap(),
                );
            },
        );

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Клавиши в редакторе", "Editor keys"),
            "",
            |_| {},
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::tr(
                            lang,
                            "B кисть · L линия · A стрелка · F рамка · R заливка · P пиксели · T текст · Shift ровняет линии и рамки · Ctrl+Z отменить · Ctrl+C или Enter копировать · Ctrl+S сохранить · Esc выйти",
                            "B brush · L line · A arrow · F frame · R fill · P pixelate · T text · Shift snaps lines and frames · Ctrl+Z undo · Ctrl+C or Enter copy · Ctrl+S save · Esc exit",
                        ))
                        .size(13.0)
                        .color(pal.ink_secondary),
                    )
                    .wrap(),
                );
            },
        );

        if take_now {
            self.bus.send(AppEvent::TakeScreenshot { full: false });
        }
        if changed {
            self.commit_settings();
        }
    }

    // ========================================================================
    // TAB 5: Display & System
    // ========================================================================
    fn ui_system_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Экран и система", "Display & System"),
            i18n::tr(
                lang,
                "Компаньона можно перетаскивать мышкой в любое место и менять размер через Ctrl + колесо мыши.",
                "Drag Pixel Pal anywhere on screen and resize smoothly with Ctrl + Mouse Wheel.",
            ),
        );

        let mut changed = false;
        let mut autostart_changed = false;
        let mut reset_pos = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Отображение и поведение", "Appearance & Behavior"),
            "",
            |_| {},
            |ui| {
                let scale_pct = format!("{}%", (self.settings.scale * 100.0).round() as i32);
                changed |= tg_slider_row_f64(
                    ui,
                    pal,
                    i18n::tr(lang, "Размер компаньона", "Companion size"),
                    &mut self.settings.scale,
                    0.5..=2.5,
                    0.05,
                    scale_pct,
                );
                let op_pct = format!("{}%", (self.settings.opacity * 100.0).round() as i32);
                changed |= tg_slider_row_f64(
                    ui,
                    pal,
                    i18n::tr(lang, "Непрозрачность", "Opacity"),
                    &mut self.settings.opacity,
                    0.25..=1.0,
                    0.05,
                    op_pct,
                );

                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Следить зрачками за курсором", "Track cursor with eyes"),
                    i18n::tr(
                        lang,
                        "Глаза плавно поворачиваются в сторону мыши по всему экрану",
                        "Pupils smoothly follow your mouse pointer across the screen",
                    ),
                    &mut self.settings.follow_cursor,
                    true,
                );
                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Стоять на панели задач", "Stand on the Taskbar"),
                    i18n::tr(
                        lang,
                        "Питомец стоит прямо на нижней панели (если поднять и отпустить — падает обратно)",
                        "Keeps the companion perched on the Windows taskbar (lift and drop to watch it fall back down)",
                    ),
                    &mut self.settings.dock_to_taskbar,
                    true,
                );
                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Автоскрытие в полноэкранных играх и видео", "Auto-hide in fullscreen games & videos"),
                    i18n::tr(
                        lang,
                        "Прячется, пока открыто полноэкранное приложение",
                        "Hides automatically while a fullscreen app is active",
                    ),
                    &mut self.settings.hide_in_fullscreen,
                    true,
                );
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Запускать вместе с Windows", "Start with Windows"),
                    i18n::tr(
                        lang,
                        "Добавляет Pixel Pal в автозагрузку текущего пользователя",
                        "Adds Pixel Pal to current user startup",
                    ),
                    &mut self.settings.autostart,
                    true,
                ) {
                    changed = true;
                    autostart_changed = true;
                }

                ui.add_space(6.0);
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Вернуть в центр экрана", "Reset to screen center"),
                    BtnKind::Secondary,
                    true,
                )
                .clicked()
                {
                    reset_pos = true;
                }
            },
        );

        if reset_pos {
            self.bus.send(AppEvent::ResetWindowPosition);
            self.set_toast(i18n::tr(
                lang,
                "Компаньон возвращён в центр экрана",
                "Companion moved to screen center",
            ));
        }
        if autostart_changed {
            let _ = crate::win_monitor::set_autostart(self.settings.autostart);
        }
        if changed {
            self.commit_settings();
        }
    }

    // ========================================================================
    // TAB 6: PC Monitor (2-col top with live pixel HUD + 9 switch_rows)
    // ========================================================================
    fn ui_monitor_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Мониторинг ПК", "PC Monitor"),
            i18n::tr(
                lang,
                "Компактная пиксельная панелька над головой помощника с живыми показателями системы. Прозрачна для кликов и временно скрывается под облачками.",
                "A compact pixel-art HUD above your companion with live system telemetry. Click-through and automatically hides behind bubbles.",
            ),
        );

        let unit_sec = i18n::tr(lang, "сек", "sec");
        let mut changed = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Основные параметры", "General"),
            "",
            |_| {},
            |ui| {
                let total_w = ui.available_width();
                let prev_w = 248.0;
                let left_w = (total_w - prev_w - 18.0).max(200.0);

                ui.horizontal_top(|ui| {
                    // Left column: main toggle + refresh interval
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            changed |= tg_switch_row(
                                ui,
                                pal,
                                i18n::tr(lang, "Показывать панельку над головой", "Show HUD panel above companion"),
                                i18n::tr(
                                    lang,
                                    "Отображает выбранные показатели системы над помощником (скрывается во сне и под облачками)",
                                    "Displays selected system metrics above the companion (hides while sleeping or behind bubbles)",
                                ),
                                &mut self.settings.sys_monitor_enabled,
                                false,
                            );
                            let (sep_r, _) = ui.allocate_exact_size(Vec2::new(left_w, 1.0), Sense::hover());
                            ui.painter().rect_filled(sep_r, 0.0, pal.border);
                            ui.add_space(12.0);
                            changed |= tg_slider_row_u32(
                                ui,
                                pal,
                                i18n::tr(lang, "Интервал обновления (секунд)", "Refresh interval (seconds)"),
                                &mut self.settings.sys_monitor_interval_sec,
                                1..=5,
                                unit_sec,
                            );
                        },
                    );

                    ui.add_space(18.0);

                    // Right column: Live Pixel HUD preview matching .monitor-preview-box + .monitor-preview-hud
                    egui::Frame::NONE
                        .fill(pal.surface_sunken)
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin {
                            left: 14,
                            right: 14,
                            top: 12,
                            bottom: 18,
                        })
                        .show(ui, |ui| {
                            ui.set_width(prev_w - 28.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(
                                        i18n::tr(lang, "ЖИВОЙ ПРЕДПРОСМОТР", "LIVE PREVIEW"),
                                    )
                                    .size(11.0)
                                    .strong()
                                    .color(pal.ink_muted),
                                );
                                ui.add_space(8.0);

                                let rows = build_hud_rows(
                                    self.last_metrics.as_ref(),
                                    &self.settings.sys_monitor_metrics,
                                    lang,
                                    true,
                                );
                                let hud_w = 216.0;
                                let row_h = 16.0;
                                let hud_h = 14.0 + (rows.len().max(1) as f32) * row_h;
                                let (hud_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(hud_w, hud_h + 6.0),
                                    Sense::hover(),
                                );
                                let card_r = Rect::from_min_size(hud_rect.min, Vec2::new(hud_w, hud_h));
                                let p = ui.painter();
                                // 4px shadow + 2px #070b13 outline + #101624 fill + 2px #38bdf8 border
                                p.rect_filled(
                                    card_r.translate(Vec2::new(4.0, 4.0)),
                                    0.0,
                                    Color32::from_rgba_unmultiplied(0, 0, 0, 120),
                                );
                                p.rect_filled(
                                    card_r.expand(2.0),
                                    0.0,
                                    Color32::from_rgb(7, 11, 19),
                                );
                                p.rect_filled(card_r, 0.0, Color32::from_rgb(16, 22, 36));
                                p.rect_stroke(
                                    card_r,
                                    0.0,
                                    Stroke::new(2.0, Color32::from_rgb(56, 189, 248)),
                                    StrokeKind::Inside,
                                );
                                // Crisp 45° diamond pixel tail matching .monitor-preview-hud::after
                                let cx = card_r.center().x;
                                let by = card_r.bottom();
                                let tail_pts = vec![
                                    Pos2::new(cx - 7.0, by - 1.0),
                                    Pos2::new(cx + 7.0, by - 1.0),
                                    Pos2::new(cx, by + 6.0),
                                ];
                                p.add(egui::Shape::convex_polygon(
                                    tail_pts,
                                    Color32::from_rgb(16, 22, 36),
                                    Stroke::NONE,
                                ));
                                p.line_segment(
                                    [Pos2::new(cx - 6.0, by), Pos2::new(cx, by + 6.0)],
                                    Stroke::new(2.0, Color32::from_rgb(56, 189, 248)),
                                );
                                p.line_segment(
                                    [Pos2::new(cx, by + 6.0), Pos2::new(cx + 6.0, by)],
                                    Stroke::new(2.0, Color32::from_rgb(56, 189, 248)),
                                );

                                if rows.is_empty() {
                                    p.text(
                                        card_r.center(),
                                        egui::Align2::CENTER_CENTER,
                                        i18n::tr(lang, "Сбор данных...", "Reading sensors..."),
                                        egui::FontId::monospace(11.0),
                                        Color32::from_rgb(148, 163, 184),
                                    );
                                } else {
                                    for (i, row) in rows.iter().enumerate() {
                                        let ry = card_r.top() + 7.0 + (i as f32) * row_h + row_h * 0.5;
                                        p.text(
                                            Pos2::new(card_r.left() + 9.0, ry),
                                            egui::Align2::LEFT_CENTER,
                                            &row.label,
                                            egui::FontId::monospace(11.0),
                                            Color32::from_rgb(125, 211, 252),
                                        );
                                        let (seg_col, val_col) = match row.level {
                                            LevelClass::Crit => (
                                                Color32::from_rgb(248, 113, 113),
                                                Color32::from_rgb(254, 202, 202),
                                            ),
                                            LevelClass::Warn => (
                                                Color32::from_rgb(251, 191, 36),
                                                Color32::from_rgb(253, 230, 138),
                                            ),
                                            LevelClass::Good => (
                                                Color32::from_rgb(74, 222, 128),
                                                Color32::from_rgb(187, 247, 208),
                                            ),
                                            LevelClass::Ok => (
                                                Color32::from_rgb(56, 189, 248),
                                                Color32::from_rgb(226, 232, 240),
                                            ),
                                        };
                                        if row.is_bar {
                                            let filled = row
                                                .pct
                                                .map(|v| ((v.clamp(0.0, 100.0) / 100.0) * 8.0).round() as usize)
                                                .unwrap_or(0);
                                            for s in 0..8 {
                                                let sr = Rect::from_min_size(
                                                    Pos2::new(card_r.left() + 44.0 + (s as f32) * 8.5, ry - 3.5),
                                                    Vec2::new(6.5, 7.0),
                                                );
                                                p.rect_filled(
                                                    sr,
                                                    0.0,
                                                    if s < filled {
                                                        seg_col
                                                    } else {
                                                        Color32::from_rgb(30, 41, 59)
                                                    },
                                                );
                                            }
                                        }
                                        p.text(
                                            Pos2::new(card_r.right() - 9.0, ry),
                                            egui::Align2::RIGHT_CENTER,
                                            &row.value,
                                            egui::FontId::monospace(11.0),
                                            val_col,
                                        );
                                    }
                                }
                            });
                        });
                });
            },
        );

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Отображаемые показатели", "Visible metrics"),
            "",
            |_| {},
            |ui| {
                // Exact 2-column metric grid matching .monitor-metrics-grid in settings.css (flush, no grid extra gap)
                let col_w = ((ui.available_width() - 16.0) * 0.5).max(160.0);
                let mut m = self.settings.sys_monitor_metrics.clone();
                let mut row_pair = |ui: &mut egui::Ui,
                                    a: (&str, &str, &mut bool),
                                    b: Option<(&str, &str, &mut bool)>,
                                    sep: bool| {
                    if sep {
                        let (sr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                        ui.painter().rect_filled(sr, 0.0, pal.border);
                        ui.add_space(4.0);
                    }
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                            ui.set_width(col_w);
                            changed |= tg_switch_row(ui, pal, a.0, a.1, a.2, false);
                        });
                        ui.add_space(16.0);
                        if let Some(b) = b {
                            ui.allocate_ui_with_layout(Vec2::new(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                                ui.set_width(col_w);
                                changed |= tg_switch_row(ui, pal, b.0, b.1, b.2, false);
                            });
                        }
                    });
                };

                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Процессор (CPU)", "Processor (CPU)"),
                        i18n::tr(lang, "Общая загрузка процессора в процентах", "Total CPU utilization percentage"),
                        &mut m.cpu,
                    ),
                    Some((
                        i18n::tr(lang, "Память (RAM)", "Memory (RAM)"),
                        i18n::tr(lang, "Занято / всего ГБ и процент загрузки", "Used / total GB and load percentage"),
                        &mut m.ram,
                    )),
                    false,
                );
                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Видеокарта (GPU)", "Graphics (GPU)"),
                        i18n::tr(lang, "Загрузка графического процессора (NVIDIA / AMD / Intel)", "GPU engine load (NVIDIA / AMD / Intel)"),
                        &mut m.gpu,
                    ),
                    Some((
                        i18n::tr(lang, "Видеопамять (VRAM)", "Video Memory (VRAM)"),
                        i18n::tr(lang, "Занятая выделенная видеопамять из доступной", "Dedicated video memory used out of total"),
                        &mut m.vram,
                    )),
                    true,
                );
                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Диск (чтение / запись)", "Disk I/O (Read / Write)"),
                        i18n::tr(lang, "Текущая скорость чтения и записи дисков (МБ/с)", "Current disk read and write throughput (MB/s)"),
                        &mut m.disk_io,
                    ),
                    Some((
                        i18n::tr(lang, "Место на диске", "Disk Space"),
                        i18n::tr(lang, "Занятость и свободное место выбранного диска", "Usage percentage and free space on selected drive"),
                        &mut m.disk_space,
                    )),
                    true,
                );
                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Сеть (↓ / ↑)", "Network (↓ / ↑)"),
                        i18n::tr(lang, "Текущая скорость входящего и исходящего трафика", "Current download and upload speed"),
                        &mut m.net,
                    ),
                    Some((
                        i18n::tr(lang, "Батарея", "Battery"),
                        i18n::tr(lang, "Уровень заряда и питание (автоскрытие на ПК без АКБ)", "Charge level & AC status (auto-hidden on desktops)"),
                        &mut m.battery,
                    )),
                    true,
                );
                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Время работы (Uptime)", "System Uptime"),
                        i18n::tr(lang, "Сколько прошло с запуска Windows", "Time elapsed since Windows booted"),
                        &mut m.uptime,
                    ),
                    None,
                    true,
                );
                self.settings.sys_monitor_metrics = m;

                ui.add_space(6.0);
                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(12.0);
                ui.label(
                    RichText::new(i18n::tr(lang, "Диск для проверки свободного места", "Drive for disk space"))
                        .size(13.5)
                        .color(pal.ink_secondary),
                );
                ui.add_space(6.0);
                changed |= tg_select(
                    ui,
                    pal,
                    "tg_disk_select_popup",
                    160.0,
                    &mut self.settings.sys_monitor_disk,
                    &self.local_drives,
                    &mut self.disk_select_open,
                );
            },
        );

        if changed {
            self.commit_settings();
            self.force_metrics_flag.store(true, Ordering::Relaxed);
        }
    }

    // ========================================================================
    // TAB 6b: Statistics (Today + Past Days History + All-Time Summary)
    // ========================================================================
    fn ui_stats_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Статистика", "Statistics"),
            i18n::tr(
                lang,
                "Баланс работы и отдыха, история активности за прошлые дни и сводка по времени за ПК.",
                "Work and rest balance, past-day activity history, and overall PC time summary.",
            ),
        );

        let today = self.daily_stats.today.clone();
        let history = self.daily_stats.history.clone();
        let lang_code = lang.as_str();

        // Card 1: Today
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Сегодня", "Today"),
            &format_day_label(&today.date, lang_code),
            |_| {},
            |ui| {
                let avail_w = ui.available_width();
                let gap = 12.0;
                let tile_w = ((avail_w - gap * 2.0) / 3.0).max(90.0);

                let tiles = [
                    (
                        i18n::tr(lang, "Работа", "Work"),
                        format_duration(today.work_sec, lang_code),
                        pal.accent,
                    ),
                    (
                        i18n::tr(lang, "Отдых", "Rest"),
                        format_duration(today.rest_sec, lang_code),
                        pal.success,
                    ),
                    (
                        i18n::tr(lang, "Перерывов", "Breaks"),
                        today.breaks.to_string(),
                        pal.ink,
                    ),
                ];

                ui.horizontal(|ui| {
                    for (i, (label, value, val_col)) in tiles.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(gap);
                        }
                        egui::Frame::NONE
                            .fill(pal.surface_sunken)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin {
                                left: 14,
                                right: 14,
                                top: 12,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.set_width((tile_w - 28.0).max(60.0));
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(*label).size(12.0).color(pal.ink_muted));
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(value).size(19.0).strong().color(*val_col));
                                });
                            });
                    }
                });

                let total_today = today.work_sec + today.rest_sec;
                if total_today > 0 {
                    ui.add_space(14.0);
                    let work_frac = today.work_sec as f32 / total_today as f32;
                    let work_pct = (work_frac * 100.0).round() as u32;
                    let rest_pct = 100u32.saturating_sub(work_pct);
                    let bar_w = ui.available_width();
                    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 8.0), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(bar_rect, CornerRadius::same(4), pal.surface_sunken);
                    let w_px = (bar_rect.width() * work_frac).round();
                    if w_px > 0.5 {
                        p.rect_filled(
                            Rect::from_min_size(bar_rect.min, Vec2::new(w_px, bar_rect.height())),
                            CornerRadius::same(4),
                            pal.accent,
                        );
                    }
                    let r_px = (bar_rect.width() - w_px).max(0.0);
                    if r_px > 0.5 {
                        p.rect_filled(
                            Rect::from_min_size(
                                Pos2::new(bar_rect.left() + w_px, bar_rect.top()),
                                Vec2::new(r_px, bar_rect.height()),
                            ),
                            CornerRadius::same(4),
                            pal.success,
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(match lang {
                                Lang::Ru => format!("Работа {work_pct}%"),
                                Lang::En => format!("Work {work_pct}%"),
                            })
                            .size(12.0)
                            .color(pal.accent),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(match lang {
                                    Lang::Ru => format!("Отдых {rest_pct}%"),
                                    Lang::En => format!("Rest {rest_pct}%"),
                                })
                                .size(12.0)
                                .color(pal.success),
                            );
                        });
                    });
                }

                if today.typing_sessions > 0 {
                    ui.add_space(10.0);
                    let unit = i18n::tr(lang, "зн/мин", "CPM");
                    let typing_line = match lang {
                        Lang::Ru => format!(
                            "Печать сегодня: средняя {} {unit} · рекорд {} {unit} · сессий: {}",
                            avg_cpm(&today),
                            today.best_cpm,
                            today.typing_sessions
                        ),
                        Lang::En => format!(
                            "Typing today: avg {} {unit} · best {} {unit} · sessions: {}",
                            avg_cpm(&today),
                            today.best_cpm,
                            today.typing_sessions
                        ),
                    };
                    ui.label(RichText::new(typing_line).size(12.5).color(pal.ink_secondary));
                }
            },
        );

        // Card 2: Past Days History
        let days_badge = if history.is_empty() {
            String::new()
        } else {
            match lang {
                Lang::Ru => format!("{} дн.", history.len()),
                Lang::En => format!("{} d", history.len()),
            }
        };
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Прошлые дни", "Past Days"),
            i18n::tr(
                lang,
                "Сохраняются последние 30 активных дней.",
                "Up to 30 recent active days are stored.",
            ),
            |ui| {
                if !days_badge.is_empty() {
                    ui.label(RichText::new(&days_badge).size(12.5).strong().color(pal.ink_muted));
                }
            },
            |ui| {
                if history.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::tr(
                                lang,
                                "Истории за прошлые дни пока нет — первый завершённый день появится здесь завтра.",
                                "No past-day history yet — your first completed day will appear here tomorrow.",
                            ))
                            .size(13.0)
                            .color(pal.ink_muted),
                        )
                        .wrap(),
                    );
                } else {
                    for (idx, day) in history.iter().enumerate() {
                        if idx > 0 {
                            ui.add_space(8.0);
                            let (sr, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 1.0),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(sr, 0.0, pal.border);
                            ui.add_space(8.0);
                        }

                        let lbl = format_day_label(&day.date, lang_code);
                        let work_s = format_duration(day.work_sec, lang_code);
                        let rest_s = format_duration(day.rest_sec, lang_code);

                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&lbl).size(13.5).strong().color(pal.ink));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if day.breaks > 0 {
                                    ui.label(
                                        RichText::new(match lang {
                                            Lang::Ru => format!("перерывов: {}", day.breaks),
                                            Lang::En => format!("breaks: {}", day.breaks),
                                        })
                                        .size(12.5)
                                        .color(pal.ink_muted),
                                    );
                                    ui.label(RichText::new("·").size(12.5).color(pal.ink_muted));
                                }
                                ui.label(
                                    RichText::new(match lang {
                                        Lang::Ru => format!("отдых {rest_s}"),
                                        Lang::En => format!("rest {rest_s}"),
                                    })
                                    .size(12.5)
                                    .color(pal.success),
                                );
                                ui.label(RichText::new("·").size(12.5).color(pal.ink_muted));
                                ui.label(
                                    RichText::new(match lang {
                                        Lang::Ru => format!("работа {work_s}"),
                                        Lang::En => format!("work {work_s}"),
                                    })
                                    .size(12.5)
                                    .strong()
                                    .color(pal.accent),
                                );
                            });
                        });

                        let tot = day.work_sec + day.rest_sec;
                        if tot > 0 {
                            ui.add_space(5.0);
                            let frac = day.work_sec as f32 / tot as f32;
                            let bw = ui.available_width();
                            let (br, _) =
                                ui.allocate_exact_size(Vec2::new(bw, 5.0), Sense::hover());
                            let p = ui.painter();
                            p.rect_filled(br, CornerRadius::same(2), pal.surface_sunken);
                            let w_px = (br.width() * frac).round();
                            if w_px > 0.5 {
                                p.rect_filled(
                                    Rect::from_min_size(br.min, Vec2::new(w_px, br.height())),
                                    CornerRadius::same(2),
                                    pal.accent,
                                );
                            }
                            let r_px = (br.width() - w_px).max(0.0);
                            if r_px > 0.5 {
                                p.rect_filled(
                                    Rect::from_min_size(
                                        Pos2::new(br.left() + w_px, br.top()),
                                        Vec2::new(r_px, br.height()),
                                    ),
                                    CornerRadius::same(2),
                                    pal.success,
                                );
                            }
                        }
                    }
                }
            },
        );

        // Card 3: All-time summary + methodology hint
        let all_work: u64 = today.work_sec + history.iter().map(|d| d.work_sec).sum::<u64>();
        let all_rest: u64 = today.rest_sec + history.iter().map(|d| d.rest_sec).sum::<u64>();
        let all_breaks: u32 = today.breaks + history.iter().map(|d| d.breaks).sum::<u32>();
        let total_days = history.len() + usize::from(today.work_sec + today.rest_sec > 0);

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Всего за учтённые дни", "All Recorded Days"),
            "",
            |ui| {
                if total_days > 0 {
                    ui.label(
                        RichText::new(match lang {
                            Lang::Ru => format!("Дней: {total_days}"),
                            Lang::En => format!("Days: {total_days}"),
                        })
                        .size(12.5)
                        .color(pal.ink_muted),
                    );
                }
            },
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(match lang {
                            Lang::Ru => format!("Работа: {}", format_duration(all_work, lang_code)),
                            Lang::En => format!("Work: {}", format_duration(all_work, lang_code)),
                        })
                        .size(13.5)
                        .strong()
                        .color(pal.accent),
                    );
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new(match lang {
                            Lang::Ru => format!("Отдых: {}", format_duration(all_rest, lang_code)),
                            Lang::En => format!("Rest: {}", format_duration(all_rest, lang_code)),
                        })
                        .size(13.5)
                        .strong()
                        .color(pal.success),
                    );
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new(match lang {
                            Lang::Ru => format!("Перерывов: {all_breaks}"),
                            Lang::En => format!("Breaks: {all_breaks}"),
                        })
                        .size(13.5)
                        .color(pal.ink_secondary),
                    );
                });
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::tr(
                            lang,
                            "Работа: ты за ПК (была активность за последнюю минуту). Отдых: простой при включённом ПК.",
                            "Work: you are at the PC (input within the last minute). Rest: idle time while the PC is on.",
                        ))
                        .size(12.0)
                        .color(pal.ink_muted),
                    )
                    .wrap(),
                );
            },
        );
    }

    // ========================================================================
    // TAB 7: Achievements & Smart Features
    // ========================================================================
    fn ui_achievements_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Ачивки и аксессуары", "Achievements & Accessories"),
            i18n::tr(
                lang,
                "Открывай пиксельные аксессуары за привычки за ПК и надевай их поверх любого скина.",
                "Unlock pixel-art accessories through your daily PC habits and wear them on top of any skin.",
            ),
        );

        let mut equip_action: Option<Option<String>> = None;
        let card_w = ((ui.available_width() - 40.0 - 12.0) * 0.5).max(180.0);

        let has_equipped = self.achievements.equipped_accessory.is_some();
        let mut unequip_all = false;
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Ачивки и аксессуары", "Achievements & Accessories"),
            "",
            |ui| {
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Без аксессуара", "No accessory"),
                    BtnKind::Secondary,
                    has_equipped,
                )
                .clicked()
                {
                    unequip_all = true;
                }
            },
            |ui| {
                egui::Grid::new("tg_ach_grid")
                    .num_columns(2)
                    .spacing([12.0, 12.0])
                    .show(ui, |ui| {
                        for (idx, def) in ACHIEVEMENTS.iter().enumerate() {
                            let unlocked = self.achievements.unlocked.iter().any(|u| u == def.id);
                            let equipped =
                                self.achievements.equipped_accessory.as_deref() == Some(def.accessory);
                            let tex = self.ensure_acc_thumb(def.accessory, unlocked);
                            let cur = def.current(&self.achievements.stats).min(def.target);
                            let frac = (cur as f32 / def.target.max(1) as f32).clamp(0.0, 1.0);

                            let fill = if equipped {
                                pal.accent_soft
                            } else {
                                pal.field_bg
                            };
                            let border = if equipped {
                                Stroke::new(1.5, pal.primary)
                            } else if unlocked {
                                Stroke::new(1.5, pal.primary.gamma_multiply(0.45))
                            } else {
                                Stroke::NONE
                            };

                            egui::Frame::NONE
                                .fill(fill)
                                .stroke(border)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_width(card_w - 24.0);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            // Rounded dark preview box
                                            let (pr, _) = ui.allocate_exact_size(
                                                Vec2::new(62.0, 56.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                pr,
                                                CornerRadius::same(10),
                                                Color32::from_rgba_unmultiplied(15, 23, 42, 130),
                                            );
                                            ui.painter().image(
                                                tex.id(),
                                                pr,
                                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                Color32::WHITE,
                                            );
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(def.title(lang.as_str()))
                                                        .size(13.5)
                                                        .strong()
                                                        .color(pal.ink),
                                                );
                                                ui.label(
                                                    RichText::new(def.accessory_name(lang.as_str()))
                                                        .size(12.0)
                                                        .color(pal.primary),
                                                );
                                            });
                                        });
                                        ui.add_space(6.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(def.desc(lang.as_str()))
                                                    .size(12.0)
                                                    .color(pal.ink_secondary),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(8.0);

                                        // Progress text + pill bar
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(def.format_progress(
                                                    &self.achievements.stats,
                                                    lang.as_str(),
                                                ))
                                                .size(11.5)
                                                .color(pal.ink_secondary),
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(if unlocked {
                                                            if equipped {
                                                                i18n::tr(lang, "Надето", "Equipped")
                                                            } else {
                                                                "✓"
                                                            }
                                                        } else {
                                                            i18n::tr(lang, "Закрыто", "Locked")
                                                        })
                                                        .size(11.5)
                                                        .color(if unlocked {
                                                            pal.success
                                                        } else {
                                                            pal.ink_muted
                                                        }),
                                                    );
                                                },
                                            );
                                        });
                                        let (bar_r, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 6.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            bar_r,
                                            CornerRadius::same(3),
                                            Color32::from_rgba_unmultiplied(148, 163, 184, 56),
                                        );
                                        if frac > 0.0 {
                                            let fill_r = Rect::from_min_size(
                                                bar_r.min,
                                                Vec2::new((bar_r.width() * frac).max(6.0), 6.0),
                                            );
                                            ui.painter().rect_filled(
                                                fill_r,
                                                CornerRadius::same(3),
                                                if unlocked {
                                                    Color32::from_rgb(74, 222, 128)
                                                } else {
                                                    pal.primary
                                                },
                                            );
                                        }

                                        ui.add_space(8.0);
                                        if unlocked {
                                            let lbl = if equipped {
                                                i18n::tr(lang, "Снять аксессуар", "Remove accessory")
                                            } else {
                                                i18n::tr(lang, "Надеть", "Equip")
                                            };
                                            if tg_capsule_btn(
                                                ui,
                                                pal,
                                                lbl,
                                                if equipped {
                                                    BtnKind::Secondary
                                                } else {
                                                    BtnKind::Primary
                                                },
                                                true,
                                            )
                                            .clicked()
                                            {
                                                equip_action = Some(if equipped {
                                                    None
                                                } else {
                                                    Some(def.accessory.to_string())
                                                });
                                            }
                                        }
                                    });
                                });

                            if (idx + 1) % 2 == 0 {
                                ui.end_row();
                            }
                        }
                    });
            },
        );

        if unequip_all {
            equip_action = Some(None);
        }
        if let Some(next_acc) = equip_action {
            self.achievements.equipped_accessory = next_acc;
            let _ = storage::save_achievements(&self.achievements);
            self.bus
                .send(AppEvent::AchievementsUpdated(self.achievements.clone()));
        }

        let mut changed = false;
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Умные фишки", "Smart Features"),
            "",
            |_| {},
            |ui| {
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Мини-плеер при наведении", "Hover Mini-Player"),
                    i18n::tr(lang, "Показывает название трека и кнопки управления при наведении на помощника", "Shows track title and playback controls when hovering over the companion"),
                    &mut self.settings.mini_player_enabled, false,
                );
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Реакция на реальный бит музыки", "Real-Time Audio Beat & Equalizer"),
                    i18n::tr(lang, "Помощник прыгает в такт системному звуку и рисует пиксельный эквалайзер", "Bounces to real system audio bass and draws a 5-bar pixel equalizer"),
                    &mut self.settings.audio_reactive, true,
                );
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Корзина по перетаскиванию (Drop Zone)", "Drop Zone (Recycle Bin & Skins)"),
                    i18n::tr(lang, "Перетащи файл на помощника, чтобы отправить его в Корзину (а .json — примерить скин)", "Drop any file onto the companion to send it to Recycle Bin (or drop a .json skin)"),
                    &mut self.settings.drop_to_trash, true,
                );
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Караульный загрузок и процессов", "Download & Process Watcher"),
                    i18n::tr(lang, "Следит за долгими загрузками и тяжёлыми процессами (FFmpeg, Blender, Cargo и др.)", "Watches long browser downloads and heavy processes (FFmpeg, Blender, Cargo, etc.)"),
                    &mut self.settings.watcher_enabled, true,
                );
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Умные реакции на буфер обмена", "Smart Clipboard Reactions"),
                    i18n::tr(lang, "Цвета (HEX/RGB/HSL), Unix-даты, калькулятор, JSON, JWT, Base64, Cron, IP/CIDR, UUID, ошибки и др.", "Colors, Unix dates, math calculator, JSON, JWT, Base64, Cron, IP/CIDR, UUID, errors & more"),
                    &mut self.settings.clipboard_helper, true,
                );
            },
        );

        if changed {
            self.commit_settings();
        }
    }

    // ========================================================================
    // TAB 8: Updates
    // ========================================================================
    fn ui_updates_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Обновления", "Updates"),
            i18n::tr(
                lang,
                "Проверка новых версий Pixel Pal на GitHub и автоматическое обновление в один клик.",
                "Check GitHub Releases for new versions of Pixel Pal and update in one click.",
            ),
        );

        let mut changed = false;
        let status = self.update_status.lock().unwrap().clone();

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Обновления", "Updates"),
            "",
            |_| {},
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Текущая версия", "Current version"))
                            .size(14.0)
                            .color(pal.ink_secondary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("v{} (Native Rust)", env!("CARGO_PKG_VERSION")))
                                .size(14.0)
                                .strong()
                                .color(pal.accent),
                        );
                    });
                });
                ui.add_space(10.0);

                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Автопроверка обновлений при запуске", "Auto-check for updates on startup"),
                    i18n::tr(lang, "Автоматически проверять новые релизы на GitHub", "Automatically check GitHub Releases for new versions"),
                    &mut self.settings.auto_check_updates,
                    true,
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    let check_lbl = if status.checking {
                        i18n::tr(lang, "Проверяю...", "Checking...")
                    } else {
                        i18n::tr(lang, "Проверить обновления", "Check for updates")
                    };
                    if tg_capsule_btn(
                        ui,
                        pal,
                        check_lbl,
                        BtnKind::Primary,
                        !status.checking && !status.installing,
                    )
                    .clicked()
                    {
                        let st_arc = self.update_status.clone();
                        {
                            let mut g = st_arc.lock().unwrap();
                            g.checking = true;
                            g.error = None;
                        }
                        std::thread::spawn(move || {
                            let res = updater::check_for_updates();
                            let mut g = st_arc.lock().unwrap();
                            g.checking = false;
                            match res {
                                Ok(info) => g.info = Some(info),
                                Err(e) => g.error = Some(e),
                            }
                        });
                    }

                    if let Some(ref info) = status.info {
                        if info.has_update {
                            if let Some(ref url) = info.download_url {
                                let url_c = url.clone();
                                let inst_lbl = if status.installing {
                                    i18n::tr(lang, "Скачиваю обновление...", "Downloading update...")
                                } else {
                                    i18n::tr(lang, "Скачать и установить", "Download & Install")
                                };
                                if tg_capsule_btn(
                                    ui,
                                    pal,
                                    inst_lbl,
                                    BtnKind::Primary,
                                    !status.installing,
                                )
                                .clicked()
                                {
                                    let bus = self.bus.clone();
                                    let st_arc = self.update_status.clone();
                                    st_arc.lock().unwrap().installing = true;
                                    std::thread::spawn(move || {
                                        if let Err(e) = updater::install_update(&bus, url_c) {
                                            let mut g = st_arc.lock().unwrap();
                                            g.installing = false;
                                            g.error = Some(e);
                                        }
                                    });
                                }
                            }
                        }
                    }
                });

                ui.add_space(10.0);
                if let Some(ref err) = status.error {
                    ui.label(RichText::new(err).color(pal.danger));
                } else if let Some(ref info) = status.info {
                    if info.has_update {
                        ui.label(
                            RichText::new(format!(
                                "{} v{}",
                                i18n::tr(lang, "Доступна новая версия", "New version available"),
                                info.latest_version
                            ))
                            .color(pal.accent)
                            .strong(),
                        );
                    } else {
                        ui.label(
                            RichText::new(i18n::tr(
                                lang,
                                "Установлена последняя версия",
                                "You are on the latest version",
                            ))
                            .color(pal.success),
                        );
                    }
                }
            },
        );

        if changed {
            self.commit_settings();
        }
    }

    // ========================================================================
    // TAB: External Display (Android)
    // ========================================================================
    fn ensure_qr_texture(&mut self, uri: &str) -> Option<TextureHandle> {
        if let Some((ref cached_uri, ref tex)) = self.qr_cache {
            if cached_uri == uri {
                return Some(tex.clone());
            }
        }
        let code = qrcode::QrCode::new(uri.as_bytes()).ok()?;
        let modules = code.width();
        let quiet = 4usize;
        let scale = 6usize;
        let img_dim = (modules + quiet * 2) * scale;
        let mut pixels = vec![Color32::WHITE; img_dim * img_dim];
        for y in 0..modules {
            for x in 0..modules {
                if code[(x, y)] == qrcode::Color::Dark {
                    let px0 = (x + quiet) * scale;
                    let py0 = (y + quiet) * scale;
                    for dy in 0..scale {
                        for dx in 0..scale {
                            pixels[(py0 + dy) * img_dim + (px0 + dx)] = Color32::from_rgb(16, 20, 28);
                        }
                    }
                }
            }
        }
        let color_img = ColorImage {
            size: [img_dim, img_dim],
            source_size: Vec2::new(img_dim as f32, img_dim as f32),
            pixels,
        };
        let tex = self
            .ctx
            .load_texture("remote_qr", color_img, TextureOptions::NEAREST);
        self.qr_cache = Some((uri.to_string(), tex.clone()));
        Some(tex)
    }

    fn ui_remote_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            i18n::tr(lang, "Внешний экран (Android)", "External Display (Android)"),
            i18n::tr(
                lang,
                "Выведите помощника на старый Android-телефон или планшет по локальной сети Wi-Fi.",
                "Show your companion on an old Android phone or tablet over local Wi-Fi.",
            ),
        );

        let mut changed = false;
        let st = self.remote.status();

        // Card 1: Connection & Pairing
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Подключение по Wi-Fi", "Wi-Fi Connection"),
            "",
            |ui| {
                let (dot_col, lbl) = if let Some(ref dev) = st.connected_device {
                    (
                        pal.success,
                        format!(
                            "{}: {}",
                            i18n::tr(lang, "Подключено", "Connected"),
                            dev
                        ),
                    )
                } else if st.enabled && st.running {
                    (
                        pal.accent,
                        i18n::tr(lang, "Ожидание устройства", "Waiting for device").to_string(),
                    )
                } else {
                    (
                        pal.ink_muted,
                        i18n::tr(lang, "Выключено", "Disabled").to_string(),
                    )
                };
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, dot_col);
                    ui.label(RichText::new(lbl).size(12.5).color(dot_col).strong());
                });
            },
            |ui| {
                changed |= tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Включить сервер внешнего экрана", "Enable external display server"),
                    i18n::tr(
                        lang,
                        "Открыть локальный WebSocket и автообнаружение в домашней Wi-Fi сети",
                        "Expose local WebSocket & LAN auto-discovery on your home Wi-Fi",
                    ),
                    &mut self.settings.remote_display_enabled,
                    true,
                );

                if let Some(ref err) = st.last_error {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            i18n::tr(lang, "Ошибка запуска сервера", "Server error"),
                            err
                        ))
                        .size(12.5)
                        .color(pal.danger),
                    );
                    ui.add_space(6.0);
                }

                if self.settings.remote_display_enabled {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        // Left: QR code
                        if let Some(tex) = self.ensure_qr_texture(&st.qr_uri) {
                            egui::Frame::NONE
                                .fill(Color32::WHITE)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(6))
                                .show(ui, |ui| {
                                    ui.image((tex.id(), Vec2::new(164.0, 164.0)));
                                });
                        }
                        ui.add_space(18.0);
                        // Right: PIN, IP, instructions, buttons
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(i18n::tr(
                                    lang,
                                    "Отсканируйте QR в приложении Pixel Pal на Android или выберите этот ПК из списка в сети и введите код:",
                                    "Scan the QR code in Pixel Pal on Android, or pick this PC from LAN discovery and enter the code:",
                                ))
                                .size(13.0)
                                .color(pal.ink_secondary),
                            );
                            ui.add_space(10.0);

                            // Big 6-digit PIN badge
                            let spaced_pin = if st.pin.len() == 6 {
                                format!("{} {}", &st.pin[..3], &st.pin[3..])
                            } else {
                                st.pin.clone()
                            };
                            egui::Frame::NONE
                                .fill(pal.surface_sunken)
                                .stroke(Stroke::new(1.0, pal.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(14, 8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(i18n::tr(lang, "Код привязки:", "Pairing PIN:"))
                                                .size(12.5)
                                                .color(pal.ink_muted),
                                        );
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(spaced_pin)
                                                .size(20.0)
                                                .strong()
                                                .monospace()
                                                .color(pal.accent),
                                        );
                                    });
                                });

                            ui.add_space(8.0);
                            let addr_list = st
                                .local_ips
                                .iter()
                                .take(2)
                                .map(|ip| format!("{ip}:{}", st.port))
                                .collect::<Vec<_>>()
                                .join("  ·  ");
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    i18n::tr(lang, "Адрес в сети", "LAN address"),
                                    addr_list
                                ))
                                .size(12.5)
                                .monospace()
                                .color(pal.ink_muted),
                            );

                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if tg_capsule_btn(
                                    ui,
                                    pal,
                                    i18n::tr(lang, "Обновить код", "New PIN"),
                                    BtnKind::Secondary,
                                    true,
                                )
                                .clicked()
                                {
                                    self.remote.regenerate_pin();
                                    self.qr_cache = None;
                                    self.set_toast(i18n::tr(
                                        lang,
                                        "Код привязки обновлён",
                                        "Pairing PIN updated",
                                    ));
                                }
                                ui.add_space(6.0);
                                if tg_capsule_btn(
                                    ui,
                                    pal,
                                    i18n::tr(lang, "Отвязать устройство", "Unpair device"),
                                    BtnKind::DangerSoft,
                                    true,
                                )
                                .clicked()
                                {
                                    let (new_tok, _new_pin) = self.remote.unpair_and_reset();
                                    self.settings.remote_display_token = new_tok;
                                    self.qr_cache = None;
                                    changed = true;
                                    self.set_toast(i18n::tr(
                                        lang,
                                        "Устройство отвязано",
                                        "Device unpaired",
                                    ));
                                }
                            });
                        });
                    });
                }
            },
        );

        ui.add_space(14.0);

        // Card 2: Display Mode & Sound Routing
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Режим отображения и звук", "Display Mode & Audio"),
            "",
            |_| {},
            |ui| {
                ui.label(
                    RichText::new(i18n::tr(lang, "Где показывать помощника", "Where to show the companion"))
                        .size(13.5)
                        .strong()
                        .color(pal.ink),
                );
                ui.add_space(6.0);
                let modes = [
                    (
                        "auto",
                        i18n::tr(lang, "Авто (скрыть на ПК при подключении)", "Auto (hide on PC when connected)"),
                    ),
                    (
                        "phone_only",
                        i18n::tr(lang, "Всегда скрывать на ПК", "Always hide on PC"),
                    ),
                    (
                        "both",
                        i18n::tr(lang, "Оба экрана", "Both screens"),
                    ),
                ];
                ui.horizontal_wrapped(|ui| {
                    for (id, label) in modes {
                        let sel = self.settings.remote_display_mode == id;
                        if tg_capsule_btn(
                            ui,
                            pal,
                            label,
                            if sel { BtnKind::Primary } else { BtnKind::Secondary },
                            true,
                        )
                        .clicked()
                            && !sel
                        {
                            self.settings.remote_display_mode = id.to_string();
                            changed = true;
                        }
                    }
                });

                ui.add_space(14.0);
                ui.label(
                    RichText::new(i18n::tr(lang, "Где проигрывать звуки при подключении", "Audio output when connected"))
                        .size(13.5)
                        .strong()
                        .color(pal.ink),
                );
                ui.add_space(6.0);
                let sounds = [
                    ("pc", i18n::tr(lang, "На ПК", "On PC")),
                    ("phone", i18n::tr(lang, "На телефоне", "On Phone")),
                    ("both", i18n::tr(lang, "На обоих", "Both")),
                ];
                ui.horizontal_wrapped(|ui| {
                    for (id, label) in sounds {
                        let sel = self.settings.remote_display_sound == id;
                        if tg_capsule_btn(
                            ui,
                            pal,
                            label,
                            if sel { BtnKind::Primary } else { BtnKind::Secondary },
                            true,
                        )
                        .clicked()
                            && !sel
                        {
                            self.settings.remote_display_sound = id.to_string();
                            changed = true;
                        }
                    }
                });
            },
        );

        if changed {
            self.commit_settings();
        }
    }

    fn handle_hotkey_record(&mut self, vk: u32) -> bool {
        if self.recording_hotkey == RecordingHotkey::None {
            return false;
        }
        // Ignore pure modifier keys while user holds them down
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
            return true;
        }
        // Escape cancels recording and restores active hotkeys
        if vk == 0x1B {
            self.set_recording_hotkey(RecordingHotkey::None);
            return true;
        }
        let target = self.recording_hotkey;
        let lang = self.lang();
        let combo = if vk == 0x08 {
            String::new()
        } else {
            let Some(name) = vk_to_hotkey_name(vk) else {
                return true;
            };
            let mods = current_modifiers();
            let has_mod = mods.ctrl || mods.alt || mods.shift;
            let standalone_ok = matches!(vk, 0x2C | 0x13 | 0x91 | 0x2D | 0x70..=0x87);
            if !has_mod && !standalone_ok {
                self.set_toast(i18n::tr(
                    lang,
                    "Добавь Ctrl, Alt или Shift (либо нажми F1–F12 / PrtSc)",
                    "Hold Ctrl, Alt, or Shift (or press F1–F12 / PrtSc)",
                ));
                return true;
            }
            let mut parts: Vec<String> = Vec::new();
            if mods.ctrl {
                parts.push("Ctrl".into());
            }
            if mods.alt {
                parts.push("Alt".into());
            }
            if mods.shift {
                parts.push("Shift".into());
            }
            parts.push(name);
            parts.join("+")
        };
        self.recording_hotkey = RecordingHotkey::None;
        match target {
            RecordingHotkey::Region => self.settings.screenshot_hotkey = combo.clone(),
            RecordingHotkey::Full => self.settings.screenshot_full_hotkey = combo.clone(),
            RecordingHotkey::None => {}
        }
        self.commit_settings();
        if combo.is_empty() {
            self.set_toast(i18n::tr(lang, "Горячая клавиша отключена", "Hotkey disabled"));
        } else {
            self.set_toast(match lang {
                Lang::Ru => format!("Горячая клавиша: {}", format_hotkey_display(&combo)),
                Lang::En => format!("Hotkey saved: {}", format_hotkey_display(&combo)),
            });
        }
        true
    }
}

fn draw_mood_emoji(p: &egui::Painter, c: Pos2, mood: CompanionMood) {
    let face_col = match mood {
        CompanionMood::Angry => Color32::from_rgb(248, 113, 113),
        _ => Color32::from_rgb(250, 204, 21),
    };
    let ink = Color32::from_rgb(30, 24, 16);
    p.circle_filled(c, 8.5, face_col);

    match mood {
        CompanionMood::Neutral => {
            p.circle_filled(Pos2::new(c.x - 3.0, c.y - 1.8), 1.3, ink);
            p.circle_filled(Pos2::new(c.x + 3.0, c.y - 1.8), 1.3, ink);
            p.line_segment([Pos2::new(c.x - 3.2, c.y + 3.0), Pos2::new(c.x + 3.2, c.y + 3.0)], Stroke::new(1.5, ink));
        }
        CompanionMood::Happy => {
            p.circle_filled(Pos2::new(c.x - 3.0, c.y - 2.0), 1.3, ink);
            p.circle_filled(Pos2::new(c.x + 3.0, c.y - 2.0), 1.3, ink);
            p.circle_filled(Pos2::new(c.x - 5.2, c.y + 0.5), 1.6, Color32::from_rgba_unmultiplied(244, 114, 182, 160));
            p.circle_filled(Pos2::new(c.x + 5.2, c.y + 0.5), 1.6, Color32::from_rgba_unmultiplied(244, 114, 182, 160));
            p.line_segment([Pos2::new(c.x - 3.5, c.y + 1.8), Pos2::new(c.x, c.y + 3.8)], Stroke::new(1.5, ink));
            p.line_segment([Pos2::new(c.x, c.y + 3.8), Pos2::new(c.x + 3.5, c.y + 1.8)], Stroke::new(1.5, ink));
        }
        CompanionMood::Excited => {
            // Star eyes
            let star = Color32::from_rgb(234, 88, 12);
            for dx in [-3.2f32, 3.2] {
                let ec = Pos2::new(c.x + dx, c.y - 2.0);
                p.line_segment([Pos2::new(ec.x - 2.2, ec.y), Pos2::new(ec.x + 2.2, ec.y)], Stroke::new(1.4, star));
                p.line_segment([Pos2::new(ec.x, ec.y - 2.2), Pos2::new(ec.x, ec.y + 2.2)], Stroke::new(1.4, star));
            }
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x, c.y + 3.2), Vec2::new(6.4, 3.4)), CornerRadius::same(2), ink);
        }
        CompanionMood::Surprised => {
            p.circle_filled(Pos2::new(c.x - 3.0, c.y - 2.2), 1.4, ink);
            p.circle_filled(Pos2::new(c.x + 3.0, c.y - 2.2), 1.4, ink);
            p.circle_filled(Pos2::new(c.x, c.y + 3.0), 2.3, ink);
        }
        CompanionMood::Angry => {
            p.line_segment([Pos2::new(c.x - 4.6, c.y - 4.0), Pos2::new(c.x - 1.2, c.y - 2.4)], Stroke::new(1.4, ink));
            p.line_segment([Pos2::new(c.x + 4.6, c.y - 4.0), Pos2::new(c.x + 1.2, c.y - 2.4)], Stroke::new(1.4, ink));
            p.circle_filled(Pos2::new(c.x - 2.8, c.y - 1.2), 1.2, ink);
            p.circle_filled(Pos2::new(c.x + 2.8, c.y - 1.2), 1.2, ink);
            p.line_segment([Pos2::new(c.x - 3.2, c.y + 3.5), Pos2::new(c.x, c.y + 2.0)], Stroke::new(1.5, ink));
            p.line_segment([Pos2::new(c.x, c.y + 2.0), Pos2::new(c.x + 3.2, c.y + 3.5)], Stroke::new(1.5, ink));
        }
        CompanionMood::Sleepy => {
            p.line_segment([Pos2::new(c.x - 4.5, c.y - 1.0), Pos2::new(c.x - 1.3, c.y - 1.0)], Stroke::new(1.4, ink));
            p.line_segment([Pos2::new(c.x + 1.3, c.y - 1.0), Pos2::new(c.x + 4.5, c.y - 1.0)], Stroke::new(1.4, ink));
            p.circle_filled(Pos2::new(c.x, c.y + 2.8), 1.6, ink);
            p.text(
                Pos2::new(c.x + 6.5, c.y - 6.0),
                egui::Align2::CENTER_CENTER,
                "z",
                egui::FontId::proportional(8.5),
                Color32::from_rgb(96, 165, 250),
            );
        }
        _ => {}
    }
}

fn sidebar_footer_btn(ui: &mut egui::Ui, pal: Palette, icon: NavIcon, label: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(212.0, 32.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), pal.surface_hover);
    }
    let fg = if resp.hovered() { pal.ink } else { pal.ink_secondary };
    let ir = Rect::from_center_size(Pos2::new(rect.left() + 18.0, rect.center().y), Vec2::new(15.0, 15.0));
    draw_nav_icon(p, ir, icon, fg);
    p.text(
        Pos2::new(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        fg,
    );
    resp.clicked()
}

fn current_modifiers() -> Modifiers {
    unsafe {
        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: false,
            command: ctrl,
        }
    }
}

fn vk_to_egui_key(vk: u32) -> Option<Key> {
    match vk {
        0x08 => Some(Key::Backspace),
        0x09 => Some(Key::Tab),
        0x0D => Some(Key::Enter),
        0x1B => Some(Key::Escape),
        0x20 => Some(Key::Space),
        0x21 => Some(Key::PageUp),
        0x22 => Some(Key::PageDown),
        0x23 => Some(Key::End),
        0x24 => Some(Key::Home),
        0x25 => Some(Key::ArrowLeft),
        0x26 => Some(Key::ArrowUp),
        0x27 => Some(Key::ArrowRight),
        0x28 => Some(Key::ArrowDown),
        0x2E => Some(Key::Delete),
        0x41 => Some(Key::A),
        0x43 => Some(Key::C),
        0x56 => Some(Key::V),
        0x58 => Some(Key::X),
        0x5A => Some(Key::Z),
        _ => None,
    }
}

fn format_hotkey_display(raw: &str) -> String {
    raw.split('+')
        .map(|part| {
            let p = part.trim();
            if p.eq_ignore_ascii_case("Control") || p.eq_ignore_ascii_case("CommandOrControl") {
                "Ctrl"
            } else if p.eq_ignore_ascii_case("PrintScreen") {
                "PrtSc"
            } else if let Some(rest) = p.strip_prefix("Key") {
                rest
            } else if let Some(rest) = p.strip_prefix("Digit") {
                rest
            } else {
                p
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn vk_to_hotkey_name(vk: u32) -> Option<String> {
    match vk {
        0x2C => Some("PrintScreen".into()),
        0x2D => Some("Insert".into()),
        0x2E => Some("Delete".into()),
        0x24 => Some("Home".into()),
        0x23 => Some("End".into()),
        0x21 => Some("PageUp".into()),
        0x22 => Some("PageDown".into()),
        0x13 => Some("Pause".into()),
        0x91 => Some("ScrollLock".into()),
        0x20 => Some("Space".into()),
        0x26 => Some("Up".into()),
        0x28 => Some("Down".into()),
        0x25 => Some("Left".into()),
        0x27 => Some("Right".into()),
        0x60..=0x69 => Some(format!("Num{}", vk - 0x60)),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0x30..=0x39 => Some(((vk as u8) as char).to_string()),
        0x41..=0x5A => Some(((vk as u8) as char).to_string()),
        0xBD => Some("-".into()),
        0xBB => Some("=".into()),
        0xDB => Some("[".into()),
        0xDD => Some("]".into()),
        0xDC => Some("\\".into()),
        0xBA => Some(";".into()),
        0xDE => Some("'".into()),
        0xBC => Some(",".into()),
        0xBE => Some(".".into()),
        0xBF => Some("/".into()),
        0xC0 => Some("`".into()),
        _ => None,
    }
}

fn loword_i16(l: isize) -> f32 {
    ((l as u16) as i16) as f32
}

fn hiword_i16(l: isize) -> f32 {
    (((l >> 16) as u16) as i16) as f32
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            let nw = (lparam.0 & 0xFFFF) as usize;
            let nh = ((lparam.0 >> 16) & 0xFFFF) as usize;
            SETTINGS_WIN.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        if nw > 0 && nh > 0 {
                            win.width = nw;
                            win.height = nh;
                            win.fb.resize(nw * nh, [39, 30, 21, 255]);
                            win.dirty = true;
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_TIMER => {
            if wparam.0 == SETTINGS_TIMER_ID {
                SETTINGS_WIN.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(win) = guard.as_mut() {
                            if win.tab == SettingsTab::Skins || win.dirty || win.toast.is_some() {
                                win.dirty = true;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            SETTINGS_WIN.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        let pos = Pos2::new(px / win.dpi_scale, py / win.dpi_scale);
                        win.cursor_pos = pos;
                        win.pending_events.push(Event::PointerMoved(pos));
                        win.dirty = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            SETTINGS_WIN.with(|c| {
                if let Some(win) = c.borrow_mut().as_mut() {
                    let pos = Pos2::new(px / win.dpi_scale, py / win.dpi_scale);
                    win.cursor_pos = pos;
                    win.pending_events.push(Event::PointerMoved(pos));
                    win.pending_events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: current_modifiers(),
                    });
                    // Process press immediately in its own egui frame so fast clicks never merge down+up!
                    win.render_frame();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            SETTINGS_WIN.with(|c| {
                if let Some(win) = c.borrow_mut().as_mut() {
                    let pos = Pos2::new(px / win.dpi_scale, py / win.dpi_scale);
                    win.cursor_pos = pos;
                    win.pending_events.push(Event::PointerMoved(pos));
                    win.pending_events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: current_modifiers(),
                    });
                    // Process release + follow-up paint so newly clicked state renders immediately
                    win.render_frame();
                    win.render_frame();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            return LRESULT(0);
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP => {
            let pressed = msg == WM_RBUTTONDOWN;
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            SETTINGS_WIN.with(|c| {
                if let Some(win) = c.borrow_mut().as_mut() {
                    let pos = Pos2::new(px / win.dpi_scale, py / win.dpi_scale);
                    win.pending_events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Secondary,
                        pressed,
                        modifiers: current_modifiers(),
                    });
                    win.dirty = true;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16 as f32 / 120.0;
            SETTINGS_WIN.with(|c| {
                if let Some(win) = c.borrow_mut().as_mut() {
                    win.pending_events.push(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, delta * 3.0),
                        modifiers: current_modifiers(),
                        phase: egui::TouchPhase::Move,
                    });
                    win.dirty = true;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            return LRESULT(0);
        }
        WM_CHAR => {
            let ch = wparam.0 as u32;
            if ch >= 32 && ch != 127 {
                if let Some(c) = char::from_u32(ch) {
                    SETTINGS_WIN.with(|cell| {
                        if let Some(win) = cell.borrow_mut().as_mut() {
                            if win.recording_hotkey == RecordingHotkey::None {
                                win.pending_events.push(Event::Text(c.to_string()));
                                win.dirty = true;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    });
                }
            }
            return LRESULT(0);
        }
        WM_SYSCHAR => {
            // Suppress Windows menu-beep when recording Alt+key hotkeys
            let suppress = SETTINGS_WIN.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|w| w.recording_hotkey != RecordingHotkey::None))
                    .unwrap_or(false)
            });
            if suppress {
                return LRESULT(0);
            }
        }
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            let pressed = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_sys = msg == WM_SYSKEYDOWN || msg == WM_SYSKEYUP;
            let vk = wparam.0 as u32;
            let mut handled = false;
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        // Windows delivers PrintScreen (0x2C) only on KEYUP, and Alt+key / F10 via WM_SYSKEYDOWN!
                        let trigger_record = pressed || vk == 0x2C;
                        if trigger_record && win.handle_hotkey_record(vk) {
                            win.dirty = true;
                            let _ = InvalidateRect(hwnd, None, false);
                            handled = true;
                            return;
                        }
                        if win.recording_hotkey != RecordingHotkey::None {
                            handled = true;
                            return;
                        }
                        if is_sys {
                            return;
                        }
                        let mods = current_modifiers();
                        if pressed && mods.ctrl && vk == 0x56 {
                            if let Some(clip) = read_clipboard_text_simple() {
                                win.pending_events.push(Event::Paste(clip));
                                win.dirty = true;
                                let _ = InvalidateRect(hwnd, None, false);
                                handled = true;
                                return;
                            }
                        }
                        if let Some(key) = vk_to_egui_key(vk) {
                            win.pending_events.push(Event::Key {
                                key,
                                physical_key: Some(key),
                                pressed,
                                repeat: false,
                                modifiers: mods,
                            });
                            win.dirty = true;
                            let _ = InvalidateRect(hwnd, None, false);
                            handled = true;
                        }
                    }
                }
            });
            if handled || !is_sys {
                return LRESULT(0);
            }
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        if win.dirty || !win.pending_events.is_empty() {
                            win.render_frame();
                        }
                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: win.width as i32,
                                biHeight: -(win.height as i32),
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        let _ = SetDIBitsToDevice(
                            hdc,
                            0,
                            0,
                            win.width as u32,
                            win.height as u32,
                            0,
                            0,
                            0,
                            win.height as u32,
                            win.fb.as_ptr() as *const _,
                            &bmi,
                            DIB_RGB_COLORS,
                        );
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_CLOSE => {
            // Persist normal window rect & maximized state before destroying the HWND
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                let is_max = wp.showCmd == SW_SHOWMAXIMIZED.0 as u32;
                let nr = wp.rcNormalPosition;
                let nw = (nr.right - nr.left).max(480) as u32;
                let nh = (nr.bottom - nr.top).max(360) as u32;
                SETTINGS_WIN.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(win) = guard.as_mut() {
                            win.settings.settings_win_x = Some(nr.left);
                            win.settings.settings_win_y = Some(nr.top);
                            win.settings.settings_win_w = Some(nw);
                            win.settings.settings_win_h = Some(nh);
                            win.settings.settings_win_maximized = is_max;
                            let _ = storage::save_settings(&win.settings);
                            *win.shared_settings.lock().unwrap() = win.settings.clone();
                            win.bus.send(AppEvent::SettingsUpdated(win.settings.clone()));
                        }
                    }
                });
            }
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, SETTINGS_TIMER_ID);
            SETTINGS_WIN.with(|cell| {
                if let Some(win) = cell.borrow_mut().take() {
                    if win.recording_hotkey != RecordingHotkey::None {
                        win.bus.send(AppEvent::SetHotkeyRecording(false));
                    }
                    win.preview_flag.store(false, Ordering::Relaxed);
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn read_clipboard_text_simple() -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let res = (|| {
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
                return None;
            }
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hmem = HGLOBAL(h.0);
            let sz = GlobalSize(hmem);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let max_u16 = sz / 2;
            let mut len = 0;
            while len < max_u16 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hmem);
            Some(s)
        })();
        let _ = CloseClipboard();
        res
    }
}
