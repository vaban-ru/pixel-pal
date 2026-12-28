//! Pure-Rust lazy-created Settings Control Panel window using Win32 + egui 0.34 + egui_software_backend.
//! Matches the exact Telegram Day / Night (Vaban VPN Panel) design system from v1.8.2:
//! flat 16px cards, pill sidebar navigation with vector icons, animated Telegram pill switches,
//! capsule buttons, dark Windows 11 titlebar, and zero RAM retained when closed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use std::time::Duration;
use std::time::Instant;

use egui::{
    Align, Color32, ColorImage, Context, CornerRadius, Event, FontData, FontDefinitions, FontFamily,
    Key, Layout, Margin, Modifiers, PointerButton, Pos2, RawInput, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2, Visuals,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
#[cfg(windows)]
use windows::core::w;
#[cfg(windows)]
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, SetDIBitsToDevice, UpdateWindow, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT,
};
#[cfg(windows)]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(windows)]
use windows::Win32::UI::HiDpi::GetDpiForWindow;
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU, VK_SHIFT,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowPlacement, IsIconic,
    KillTimer, LoadCursorW, LoadIconW, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, CS_DBLCLKS, CW_USEDEFAULT, HTCLIENT, IDC_ARROW, IDC_HAND, IDC_IBEAM,
    SWP_NOMOVE, SWP_NOZORDER, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, WINDOWPLACEMENT, WM_CHAR,
    WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
    WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use crate::achievements::{self, EquipSlot, BRANCHES, SECRETS};
use crate::daily_stats::{
    avg_cpm, format_day_label, format_duration, DailyStatsData, DailyStatsStore,
};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::remote_display::RemoteServerHandle;
use crate::skin_engine::{render_skin, CompiledSkin, CompanionMood, EquippedSlots, PixelStage, RenderState};
use crate::skins::{load_all_skins, validate_skin_json, SkinRecord, SKIN_PROMPT};
use crate::storage::{self, AchievementsData, AppSettings};
use crate::sys_monitor::{self, SysMetricsPayload};
use crate::sys_monitor_fmt::{build_hud_rows, LevelClass};
use crate::updater::{self, UpdateInfo};

#[cfg(windows)]
const FILE_CLASS: windows::core::PCWSTR = w!("PixelPalFileMenu");
#[cfg(windows)]
const QUICK_CLASS: windows::core::PCWSTR = w!("PixelPalQuickReminder");
#[cfg(windows)]
const SETTINGS_CLASS: windows::core::PCWSTR = w!("PixelPalNativeSettings");
const SETTINGS_TIMER_ID: usize = 42;
const WM_MOUSELEAVE: u32 = 0x02A3;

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
    danger_hover: Color32,
    danger_soft: Color32,
    danger_soft_hover: Color32,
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
                danger_hover: Color32::from_rgb(0xf4, 0x7c, 0x82),
                danger_soft: Color32::from_rgb(0x3a, 0x1f, 0x26),
                danger_soft_hover: Color32::from_rgb(0x4e, 0x28, 0x32),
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
                danger_hover: Color32::from_rgb(0xd3, 0x2f, 0x2f),
                danger_soft: Color32::from_rgb(0xfd, 0xec, 0xec),
                danger_soft_hover: Color32::from_rgb(0xfa, 0xd7, 0xd7),
            }
        }
    }
}

#[derive(Clone, Copy, Hash, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Studio,
    Smart,
    Finder,
    General,
    Memory,
    Reminders,
    Quick,
    Skins,
    Breaks,
    Notifications,
    Screenshots,
    System,
    Monitor,
    Remote,
    Stats,
    Achievements,
    Wardrobe,
    Updates,
}

impl SettingsTab {
    pub fn from_name(s: &str) -> Self {
        match s {
            "studio" => Self::Studio,
            "smart" => Self::Smart,
            "finder" => Self::Finder,
            "general" => Self::General,
            "memory" => Self::Memory,
            "reminders" => Self::Reminders,
            "quick" => Self::Quick,
            "breaks" => Self::Breaks,
            "notifications" => Self::Notifications,
            "screenshots" => Self::Screenshots,
            "system" => Self::System,
            "monitor" => Self::Monitor,
            "remote" => Self::Remote,
            "stats" => Self::Stats,
            "achievements" => Self::Achievements,
            "wardrobe" => Self::Wardrobe,
            "updates" => Self::Updates,
            _ => Self::Skins,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordingHotkey {
    Slot(i32),
    Finder,
    Reminder,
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
    Smart,
    Finder,
    General,
    Memory,
    Reminders,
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

impl RecordingHotkey {
    fn id(self) -> i32 {
        use crate::screenshot::*;
        match self {
            Self::Slot(id) => id,
            Self::Region => HOTKEY_ID_REGION,
            Self::Full => HOTKEY_ID_FULL,
            Self::Finder => FINDER,
            Self::Reminder => REMINDER,
            Self::None => unreachable!(),
        }
    }
}

pub fn capture_registered_shortcut(id: i32) -> bool {
    SETTINGS_WIN.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(win) = guard.as_mut() else { return false };
        let target = win.recording_hotkey;
        if target == RecordingHotkey::None {
            return false;
        }
        if id == target.id() {
            win.set_recording_hotkey(RecordingHotkey::None);
        } else {
            win.set_toast(i18n::tr(
                win.lang(),
                "Сочетание уже используется в Pixel Pal",
                "Already used by Pixel Pal",
            ));
        }
        true
    })
}

enum PendingFileDialog {
    ImportSkin,
    ExportSkinJson {
        name: String,
        id: String,
        raw: String,
    },
    PickNotificationSound,
}

mod personal;
mod popup;
mod navigation;
use crate::i18n::settings::Key as K;
mod period;
struct SettingsWindow {
    popup: popup::Panel,
    search: navigation::Search,
    personal: personal::Panel,
    #[cfg(windows)]
    hwnd: HWND,
    #[cfg(target_os = "macos")]
    hwnd: i32,
    bus: EventBus,
    shared_settings: Arc<Mutex<AppSettings>>,
    preview_flag: Arc<AtomicBool>,
    force_metrics_flag: Arc<AtomicBool>,
    remote: RemoteServerHandle,
    qr_cache: Option<(String, TextureHandle)>,
    remote_qr_ios: bool,

    ctx: Context,
    sw: EguiSoftwareRender,
    fb: Vec<[u8; 4]>,
    width: usize,
    height: usize,
    dpi_scale: f32,
    last_dark_titlebar: Option<bool>,
    last_visuals_dark: Option<bool>,
    #[cfg(windows)]
    last_present_at: Instant,
    start_time: Instant,
    pending_events: Vec<Event>,
    pending_dialog: Option<PendingFileDialog>,
    cursor_pos: Pos2,
    cursor_icon: egui::CursorIcon,
    tracking_mouse_leave: bool,

    // UI state
    tab: SettingsTab,
    settings: AppSettings,
    last_synced_scale: f64,
    achievements: AchievementsData,
    period: period::Filter,
    daily_stats: DailyStatsData,
    skins: Vec<SkinRecord>,
    skins_loaded: bool,
    skin_thumbs: HashMap<String, TextureHandle>,
    acc_thumbs: HashMap<String, TextureHandle>,
    expanded_branch: Option<&'static str>,
    wardrobe_compiled: Option<(String, CompiledSkin)>,
    wardrobe_tex: Option<TextureHandle>,
    wardrobe_stage: PixelStage,
    studio_json: String,
    studio_skin_name: String,
    studio_name_edited: bool,
    studio_mood: CompanionMood,
    studio_event: usize,
    studio_variant: usize,
    studio_since: f32,
    studio_gesture: bool,
    studio_compiled: Option<CompiledSkin>,
    studio_tex: Option<TextureHandle>,
    studio_stage: PixelStage,
    studio_errors: Vec<String>,
    studio_warnings: Vec<String>,
    delete_confirm_skin: Option<(String, String)>,
    ignored_apps_text: String,
    local_drives: Vec<String>,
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
    static FILE_WIN: RefCell<Option<Box<SettingsWindow>>> = const { RefCell::new(None) };
    static QUICK_WIN: RefCell<Option<Box<SettingsWindow>>> = const { RefCell::new(None) };
    static SETTINGS_WIN: RefCell<Option<Box<SettingsWindow>>> = const { RefCell::new(None) };
    static SETTINGS_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

pub fn popup_open() -> bool {
    [&FILE_WIN, &QUICK_WIN].iter().any(|slot| {
        slot.with(|cell| cell.try_borrow().map_or(true, |g| g.is_some()))
    })
}

pub fn push_sys_metrics(m: &SysMetricsPayload) {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.last_metrics = Some(m.clone());
                if win.tab == SettingsTab::Monitor {
                    win.dirty = true;
                    #[cfg(windows)]
                    unsafe {
                        let _ = InvalidateRect(win.hwnd, None, false);
                    }
                }
            }
        }
    });
}

pub fn notify_remote_changed() {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.dirty = true;
                #[cfg(windows)]
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

pub fn push_achievements(data: &AchievementsData) {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.achievements = data.clone();
                win.dirty = true;
                #[cfg(windows)]
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

pub fn invitation_shown() {
    SETTINGS_WIN.with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.settings.memory.consent.get_or_insert(false);
                win.dirty = true;
            }
        }
    });
}

pub fn push_dnd(dnd: bool) {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                if win.settings.dnd != dnd {
                    win.settings.dnd = dnd;
                    win.dirty = true;
                    #[cfg(windows)]
                    unsafe {
                        let _ = InvalidateRect(win.hwnd, None, false);
                    }
                }
            }
        }
    });
}

pub fn push_smoke_settings(
    enabled: bool,
    answered: bool,
    daily_limit: u32,
    wake_hour: u8,
    sleep_hour: u8,
) {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                win.settings.smoke_timer_enabled = enabled;
                win.settings.smoke_prompt_answered = answered;
                win.settings.smoke_daily_limit = daily_limit;
                win.settings.smoke_wake_hour = wake_hour;
                win.settings.smoke_sleep_hour = sleep_hour;
                win.dirty = true;
                #[cfg(windows)]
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
                    #[cfg(windows)]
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
                #[cfg(windows)]
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

/// Syncs open windows after the pet switched skins itself; otherwise their next
/// settings save would bring the old skin back.
pub fn set_active_skin(id: &str) {
    for slot in [&SETTINGS_WIN, &QUICK_WIN, &FILE_WIN] {
        slot.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(win) = guard.as_mut() {
                    win.settings.active_skin_id = id.to_string();
                    if win.tab == SettingsTab::Studio {
                        win.studio_compiled =
                            Some(CompiledSkin::compile(crate::skins::load_single_skin(id)));
                    } else {
                        win.studio_compiled = None;
                    }
                    win.wardrobe_compiled = None;
                    win.acc_thumbs.clear();
                }
            }
        });
    }
    reload_skins();
}

pub fn reload_skins() {
    SETTINGS_WIN.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(win) = guard.as_mut() {
                if win.skins_loaded {
                    win.skins = load_all_skins();
                }
                win.skin_thumbs.clear();
                win.wardrobe_compiled = None;
                win.dirty = true;
                #[cfg(windows)]
                unsafe {
                    let _ = InvalidateRect(win.hwnd, None, false);
                }
            }
        }
    });
}

#[cfg(windows)]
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
    pet: (i32, i32, i32),
    initial_tab: Option<&str>,
    files: Option<crate::file_actions::DropMenu>,
) {
    let tab = initial_tab.map(SettingsTab::from_name);
    let quick = tab == Some(SettingsTab::Quick);
    let is_files = files.is_some();
    let slot = if is_files { &FILE_WIN } else if quick { &QUICK_WIN } else { &SETTINGS_WIN };
    #[cfg(windows)]
    if is_files {
        let old = FILE_WIN.with_borrow(|w| w.as_ref().map(|w| w.hwnd));
        if let Some(hwnd) = old {
            unsafe { let _ = DestroyWindow(hwnd); }
        }
    }
    #[cfg(windows)]
    let existing = slot.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|w| w.hwnd)));
    #[cfg(windows)]
    if let Some(hwnd) = existing {
        slot.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(win) = guard.as_mut() {
                    if let Some(t) = tab {
                        win.navigate(t, None);
                        win.personal.focus = true;
                        win.sync_preview_flag();
                    }
                    win.settings = shared_settings.lock().unwrap().clone();
                    win.settings.disable_system_prtsc = crate::win_monitor::is_system_prtsc_disabled();
                    win.last_synced_scale = win.settings.scale;
                    win.ignored_apps_text = win.settings.ignored_apps.join(", ");
                    win.daily_stats = DailyStatsStore::load().data;
                    win.dirty = true;
                }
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

    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut settings = shared_settings.lock().unwrap().clone();
    #[cfg(windows)]
    {
        settings.disable_system_prtsc = crate::win_monitor::is_system_prtsc_disabled();
    }
    let start_tab = tab.unwrap_or(SettingsTab::Skins);

    #[cfg(windows)]
    let (hwnd, w, h, dpi_scale, popup, saved_max) = unsafe {
        let Ok(hmod) = GetModuleHandleW(None) else {
            return;
        };
        let hinst: HINSTANCE = hmod.into();

        SETTINGS_CLASS_REG.with(|reg| {
            if !*reg.borrow() {
                let hicon = LoadIconW(
                    hinst,
                    windows::core::PCWSTR(std::ptr::without_provenance::<u16>(1)),
                )
                .unwrap_or_default();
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
                let quick_class = WNDCLASSW {
                    lpfnWndProc: Some(quick_wnd_proc),
                    lpszClassName: QUICK_CLASS,
                    ..wc
                };
                let _ = RegisterClassW(&quick_class);
                let file_class = WNDCLASSW {
                    lpfnWndProc: Some(file_wnd_proc),
                    lpszClassName: FILE_CLASS,
                    ..wc
                };
                let _ = RegisterClassW(&file_class);
                *reg.borrow_mut() = true;
            }
        });

        let title = if is_files { w!("Pixel Pal") } else if quick {
            if settings.language == "en" {
                w!("Pixel Pal — Reminder")
            } else {
                w!("Pixel Pal — Напоминание")
            }
        } else if settings.language == "en" {
            w!("Pixel Pal — Settings")
        } else {
            w!("Pixel Pal — Настройки")
        };

        use windows::Win32::UI::WindowsAndMessaging as wm;
        let Ok(hwnd) = CreateWindowExW(
            if quick {
                wm::WS_EX_TOOLWINDOW | wm::WS_EX_TOPMOST
            } else {
                wm::WINDOW_EX_STYLE(0)
            },
            if is_files { FILE_CLASS } else if quick { QUICK_CLASS } else { SETTINGS_CLASS },
            title,
            if quick {
                wm::WS_POPUP
            } else {
                WS_OVERLAPPEDWINDOW
            },
            if quick { pet.0 } else { CW_USEDEFAULT },
            if quick { pet.1 } else { CW_USEDEFAULT },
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
        let saved_max = start_tab != SettingsTab::Quick && settings.settings_win_maximized;
        let def_w = (940.0 * dpi_scale).round() as i32;
        let def_h = (680.0 * dpi_scale).round() as i32;
        let init_w = settings
            .settings_win_w
            .filter(|&w| (480..=7680).contains(&w))
            .map(|w| w as i32)
            .unwrap_or(def_w);
        let init_h = settings
            .settings_win_h
            .filter(|&h| (360..=4320).contains(&h))
            .map(|h| h as i32)
            .unwrap_or(def_h);
        let mut popup = popup::Panel::new(files);
        if quick {
            popup.place(hwnd, pet, dpi_scale);
        } else if let (Some(sx), Some(sy)) = (settings.settings_win_x, settings.settings_win_y) {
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

        (hwnd,w,h,dpi_scale,popup,saved_max)
    };
    #[cfg(target_os = "macos")]
    let (hwnd,w,h,dpi_scale,popup) = {
        let id = if is_files { 2 } else if quick { 1 } else { 0 };
        let mut popup = popup::Panel::new(files);
        let (x,y,w,h) = if quick {
            popup.layout(pet, crate::win_monitor::area(pet.0,pet.1).work,1.)
        } else {
            (0,0,settings.settings_win_w.unwrap_or(1000).clamp(680,7680) as i32,settings.settings_win_h.unwrap_or(740).clamp(480,4320) as i32)
        };
        unsafe { pal_panel_open(id,x,y,w,h,settings.is_en()); }
        if !is_files && slot.with_borrow_mut(|slot| {
            if let Some(win) = slot {
                if let Some(t)=tab { win.navigate(t,None); win.sync_preview_flag(); }
                win.settings = shared_settings.lock().unwrap().clone();
                win.last_synced_scale = win.settings.scale;
                win.ignored_apps_text = win.settings.ignored_apps.join(", ");
                win.daily_stats = DailyStatsStore::load().data;
                win.personal.focus=true;
                win.dirty=true;
                return true;
            }
            false
        }) { return; }
        (id,w as usize,h as usize,1.,popup)
    };
    {
        let ctx = Context::default();
        install_fonts(&ctx, quick || is_files);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(false)
            .with_allow_raster_opt(true)
            .with_convert_tris_to_rects(true);

        let load_skins_now = !quick
            && !is_files
            && matches!(
                start_tab,
                SettingsTab::Skins | SettingsTab::Studio | SettingsTab::Wardrobe
            );
        let skins = if load_skins_now {
            load_all_skins()
        } else {
            Vec::new()
        };
        let studio_compiled = if start_tab == SettingsTab::Studio {
            Some(CompiledSkin::compile(crate::skins::load_single_skin(
                &settings.active_skin_id,
            )))
        } else {
            None
        };

        let ignored_apps_text = settings.ignored_apps.join(", ");
        let remote_qr_ios = settings.ios_pwa_enabled && !settings.remote_display_enabled;
        let last_synced_scale = settings.scale;
        let mut win = Box::new(SettingsWindow {
            popup,
            search: navigation::Search::new(),
            personal: Default::default(),
            hwnd,
            bus,
            shared_settings,
            preview_flag,
            force_metrics_flag,
            remote,
            qr_cache: None,
            remote_qr_ios,
            ctx,
            sw,
            fb: vec![[39, 30, 21, 255]; w * h],
            width: w,
            height: h,
            dpi_scale,
            last_dark_titlebar: None,
            last_visuals_dark: None,
            #[cfg(windows)]
            last_present_at: Instant::now() - Duration::from_secs(1),
            start_time: Instant::now(),
            pending_events: Vec::new(),
            pending_dialog: None,
            cursor_pos: Pos2::ZERO,
            cursor_icon: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            tab: start_tab,
            settings,
            last_synced_scale,
            achievements,
            period: Default::default(),
            daily_stats: if quick {
                Default::default()
            } else {
                DailyStatsStore::load().data
            },
            skins,
            skins_loaded: load_skins_now,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            expanded_branch: None,
            wardrobe_compiled: None,
            wardrobe_tex: None,
            wardrobe_stage: PixelStage::new(),
            studio_json: String::new(),
            studio_skin_name: String::new(),
            studio_name_edited: false,
            studio_mood: CompanionMood::Neutral,
            studio_event: 0,
            studio_variant: 0,
            studio_since: 0.,
            studio_gesture: false,
            studio_compiled,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: Vec::new(),
            delete_confirm_skin: None,
            ignored_apps_text,
            local_drives: if quick {
                vec![]
            } else {
                sys_monitor::list_local_drives()
            },
            last_metrics,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus {
                checking: false,
                installing: false,
                info: updater::cached_release_info(),
                error: None,
            })),
            toast: None,
            dirty: true,
        });
        win.personal.focus = true;
        win.sync_preview_flag();
        win.render_frame();
        #[cfg(target_os = "macos")]
        {
            // The first timer tick uploads the framebuffer to the new AppKit layer.
            win.dirty = true;
        }

        slot.with(|c| {
            *c.borrow_mut() = Some(win);
        });

        #[cfg(windows)]
        unsafe {
        let _ = SetTimer(hwnd, SETTINGS_TIMER_ID, 55, None);
        let _ = ShowWindow(hwnd, if saved_max { SW_SHOWMAXIMIZED } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn read_first_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

fn install_fonts(ctx: &Context, minimal_popup: bool) {
    let mut fonts = FontDefinitions::empty();
    let mono_paths: &[&str] = if cfg!(windows) {
        &[r"C:\Windows\Fonts\consola.ttf"]
    } else {
        &[
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
        ]
    };
    let ui_paths: &[&str] = if cfg!(windows) {
        &[r"C:\Windows\Fonts\segoeui.ttf"]
    } else {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
    };

    if minimal_popup {
        let has_mono = if let Some(bytes) = read_first_font(mono_paths) {
            fonts
                .font_data
                .insert("consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("consola".to_owned());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("consola".to_owned());
            true
        } else {
            false
        };
        if !has_mono {
            if let Some(bytes) = read_first_font(ui_paths) {
                fonts
                    .font_data
                    .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .push("segoeui".to_owned());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .push("segoeui".to_owned());
            }
        }
        let hub_fams = fonts
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(FontFamily::Name("hub".into()), hub_fams);
    } else {
        if let Some(bytes) = read_first_font(ui_paths) {
            fonts
                .font_data
                .insert("segoeui".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("segoeui".to_owned());
        }
        if let Some(bytes) = read_first_font(mono_paths) {
            fonts
                .font_data
                .insert("consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "consola".to_owned());
            if !fonts.font_data.contains_key("segoeui") {
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .insert(0, "consola".to_owned());
            }
        }
        let families = fonts
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(FontFamily::Name("hub".into()), families);
    }

    if fonts.font_data.is_empty() {
        ctx.set_fonts(FontDefinitions::default());
    } else {
        ctx.set_fonts(fonts);
    }
}

// ============================================================================
// Crisp Vector Icons (matching settings.html Lucide/Telegram SVG icons)
// ============================================================================
fn draw_nav_icon(p: &egui::Painter, rect: Rect, icon: NavIcon, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.5_f32, color);
    match icon {
        NavIcon::Memory => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(11.,13.)), 2., s, StrokeKind::Inside);
            p.line_segment([c+Vec2::new(-2.,-6.), c+Vec2::new(-2.,6.)],s);
        }
        NavIcon::Reminders => {
            p.rect_stroke(Rect::from_center_size(c,Vec2::new(13.,12.)),2.,s,StrokeKind::Inside);
            p.line_segment([c+Vec2::new(-6.,-2.),c+Vec2::new(6.,-2.)],s);
            for x in [-3.,3.] {
                p.line_segment([c+Vec2::new(x,-7.),c+Vec2::new(x,-4.)],s);
            }
            p.circle_filled(c+Vec2::new(-2.,2.),1.3,color);
        }
        NavIcon::Smart => {
            for (dx,dy) in [(0.,6.),(5.,-4.),(-5.,-4.)] {
                let end = c+Vec2::new(dx,dy);
                p.line_segment([c,end],s);
                p.circle_filled(end,2.,color);
            }
        }
        NavIcon::Finder => {
            p.circle_stroke(c,5.,s);
            p.circle_filled(c,1.5,color);
            for d in [Vec2::X,Vec2::Y,-Vec2::X,-Vec2::Y] {
                p.line_segment([c+d*4.,c+d*7.],s);
            }
        }
        NavIcon::General => {
            for (y,x) in [(-4.,-2.),(3.,3.)] {
                p.line_segment([c+Vec2::new(-6.,y),c+Vec2::new(6.,y)],s);
                p.circle_filled(c+Vec2::new(x,y),2.5,color);
            }
        }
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
            p.line_segment([Pos2::new(c.x - 5.0, base), Pos2::new(c.x - 5.0, c.y + 0.5)], Stroke::new(2.0_f32, color));
            p.line_segment([Pos2::new(c.x, base), Pos2::new(c.x, c.y - 5.2)], Stroke::new(2.0_f32, color));
            p.line_segment([Pos2::new(c.x + 5.0, base), Pos2::new(c.x + 5.0, c.y - 2.0)], Stroke::new(2.0_f32, color));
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
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let how_on = ui.ctx().animate_bool_responsive(resp.id, *on);
    let p = ui.painter();

    let track_bg = if *on {
        if resp.hovered() {
            pal.primary_hover
        } else {
            pal.accent
        }
    } else if resp.hovered() {
        pal.field_bg
    } else {
        pal.surface_sunken
    };
    let track_border = if *on {
        track_bg
    } else if resp.hovered() {
        pal.ink_muted
    } else {
        pal.border_control
    };
    p.rect_filled(rect, CornerRadius::same(12), track_bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.5_f32, track_border),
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
        ui.add_space(10.0);
    }
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        let text_w = (ui.available_width() - 54.0).max(120.0);
        ui.allocate_ui_with_layout(
            Vec2::new(text_w, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.add(egui::Label::new(RichText::new(title).size(14.0).color(pal.ink)).wrap());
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
        BtnKind::Danger => (pal.danger, pal.danger_hover, Color32::WHITE),
        BtnKind::DangerSoft => (pal.danger_soft, pal.danger_soft_hover, pal.danger),
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(13.5),
        fg,
    );
    let desired = Vec2::new((galley.size().x + 32.0).max(88.0), 34.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(desired, sense);
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let fill = if !enabled {
        bg.gamma_multiply(0.45)
    } else if resp.is_pointer_button_down_on() {
        bg.gamma_multiply(0.92)
    } else if resp.hovered() {
        bg_hover
    } else {
        bg
    };
    let text_col = if enabled { fg } else { fg.gamma_multiply(0.55) };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(17), fill);
    if enabled && kind == BtnKind::DangerSoft && resp.hovered() {
        p.rect_stroke(
            rect,
            CornerRadius::same(17),
            Stroke::new(1.0_f32, pal.danger.gamma_multiply(0.35)),
            StrokeKind::Inside,
        );
    }
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.5),
        text_col,
    );
    resp
}

/// Custom Telegram/Vaban single-line text input (36px height, 10px radius, 12px horizontal padding,
/// mathematically centered text & placeholder, instant hover + accent focus ring).
fn tg_text_input(
    ui: &mut egui::Ui,
    pal: Palette,
    id_salt: &str,
    text: &mut String,
    width: f32,
    hint: &str,
    font_id: egui::FontId,
    h_align: Align,
    char_limit: Option<usize>,
    invalid: bool,
) -> egui::Response {
    let id = ui.make_persistent_id(id_salt);
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui
        .ctx()
        .read_response(id)
        .map(|r| r.rect)
        .zip(ui.ctx().pointer_hover_pos())
        .map(|(r, p)| r.contains(p))
        .unwrap_or(false);

    let bg = if focused {
        pal.surface_sunken
    } else if hovered {
        pal.field_bg_hover
    } else {
        pal.field_bg
    };
    let stroke = if invalid {
        Stroke::new(1.5_f32, pal.danger)
    } else if focused {
        Stroke::new(1.5_f32, pal.accent)
    } else if hovered {
        Stroke::new(1.0_f32, pal.border_control.gamma_multiply(0.6))
    } else {
        Stroke::new(1.0_f32, pal.border)
    };

    let row_h = ui.fonts_mut(|f| f.row_height(&font_id));
    let is_mono = font_id.family == FontFamily::Monospace;
    let pad_y = (((36.0 - row_h) * 0.5).round() as i8).clamp(6, 12);
    let inner_margin = if is_mono {
        Margin {
            left: 12,
            right: 12,
            top: pad_y.saturating_add(1),
            bottom: pad_y.saturating_sub(1),
        }
    } else {
        Margin::symmetric(12, pad_y)
    };
    let frame = egui::Frame::NONE
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(inner_margin);

    let mut te = egui::TextEdit::singleline(text)
        .id(id)
        .frame(frame)
        .desired_width(width.max(48.0))
        .font(font_id)
        .horizontal_align(h_align)
        .vertical_align(Align::Center);
    if !hint.is_empty() {
        te = te.hint_text(hint);
    }
    if let Some(limit) = char_limit {
        te = te.char_limit(limit);
    }
    ui.add(te)
}

/// Custom Telegram/Vaban scrollable multiline text input (10px radius, generous 12x10 inner padding,
/// fixed viewport height with vertical scroll, click-anywhere-to-focus, hover + focus ring).
fn tg_multiline_input(
    ui: &mut egui::Ui,
    pal: Palette,
    id_salt: &str,
    text: &mut String,
    width: f32,
    height: f32,
    hint: &str,
    font_id: egui::FontId,
) -> egui::Response {
    let te_id = ui.make_persistent_id(id_salt);
    let box_id = te_id.with("box");
    let focused = ui.memory(|m| m.has_focus(te_id));
    let hovered = ui
        .ctx()
        .data(|d| d.get_temp::<Rect>(box_id))
        .zip(ui.ctx().pointer_hover_pos())
        .map(|(r, p)| r.contains(p))
        .unwrap_or(false);

    let bg = if focused {
        pal.surface_sunken
    } else if hovered {
        pal.field_bg_hover
    } else {
        pal.field_bg
    };
    let stroke = if focused {
        Stroke::new(1.5_f32, pal.accent)
    } else if hovered {
        Stroke::new(1.0_f32, pal.border_control.gamma_multiply(0.6))
    } else {
        Stroke::new(1.0_f32, pal.border)
    };

    let pad_l: i8 = 12;
    let pad_r: i8 = 8;
    let pad_v: i8 = 10;
    let inner_w = (width - (pad_l as f32 + pad_r as f32)).max(120.0);
    let inner_h = (height - (pad_v as f32 * 2.0)).max(80.0);

    let frame_resp = egui::Frame::NONE
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin {
            left: pad_l,
            right: pad_r,
            top: pad_v,
            bottom: pad_v,
        })
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_min_height(inner_h);
            egui::ScrollArea::vertical()
                .id_salt(te_id.with("scroll"))
                .max_height(inner_h)
                .min_scrolled_height(inner_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let row_h = ui.fonts_mut(|f| f.row_height(&font_id)).max(12.0);
                    let rows = ((inner_h / row_h).floor() as usize).max(4);
                    let mut te = egui::TextEdit::multiline(text)
                        .id(te_id)
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .desired_rows(rows)
                        .font(font_id);
                    if !hint.is_empty() {
                        te = te.hint_text(hint);
                    }
                    ui.add(te)
                })
                .inner
        });

    let outer_rect = frame_resp.response.rect;
    ui.ctx().data_mut(|d| d.insert_temp(box_id, outer_rect));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    if ui.input(|i| i.pointer.primary_clicked()) {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            if outer_rect.contains(pos) && !frame_resp.inner.has_focus() {
                ui.memory_mut(|m| m.request_focus(te_id));
            }
        }
    }
    frame_resp.inner
}

/// Horizontal row with fixed minimum height so leading labels stay vertically centered
/// with taller trailing controls (34px buttons, 36px inputs, 24px switches).
fn tg_centered_row(ui: &mut egui::Ui, min_h: f32, body: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(w, min_h),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(min_h);
            body(ui);
        },
    );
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
            1.0_f32,
            if pal.dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 55)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 190)
            },
        ),
    );

    changed
}

/// Compact pill toggle chip with crisp vector checkmark for multi-select options (e.g. drives).
fn tg_toggle_chip(
    ui: &mut egui::Ui,
    pal: Palette,
    label: &str,
    selected: bool,
) -> egui::Response {
    let fg = if selected { Color32::WHITE } else { pal.ink };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(13.5),
        fg,
    );
    let check_w = if selected { 16.0 } else { 0.0 };
    let desired = Vec2::new((galley.size().x + check_w + 26.0).max(60.0), 32.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let (bg, bg_hover) = if selected {
        (pal.primary, pal.primary_hover)
    } else {
        (pal.field_bg, pal.field_bg_hover)
    };
    let fill = if resp.is_pointer_button_down_on() {
        bg.gamma_multiply(0.92)
    } else if resp.hovered() {
        bg_hover
    } else {
        bg
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(16), fill);
    if !selected {
        p.rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, pal.border),
            StrokeKind::Inside,
        );
    }
    let content_w = check_w + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    let cy = rect.center().y;
    if selected {
        let ks = Stroke::new(1.8_f32, Color32::WHITE);
        let kx = start_x + 5.0;
        p.line_segment([Pos2::new(kx - 4.0, cy), Pos2::new(kx - 1.0, cy + 3.0)], ks);
        p.line_segment([Pos2::new(kx - 1.0, cy + 3.0), Pos2::new(kx + 4.5, cy - 3.5)], ks);
    }
    p.text(
        Pos2::new(start_x + check_w, cy),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.5),
        fg,
    );
    resp
}

/// Custom Telegram/Vaban `.base-input.base-select` dropdown (36px height, 10px radius, crisp vector chevron).
#[allow(dead_code)]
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
    let w = width.max(96.0);
    let desired = Vec2::new(w, 36.0);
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
    let border_stroke = if *open {
        Stroke::new(1.5_f32, pal.accent)
    } else if resp.hovered() {
        Stroke::new(1.0_f32, pal.border_control.gamma_multiply(0.6))
    } else {
        Stroke::new(1.0_f32, pal.border)
    };

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), bg);
    p.rect_stroke(
        rect,
        CornerRadius::same(10),
        border_stroke,
        StrokeKind::Inside,
    );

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
    let chev = Stroke::new(1.5_f32, if *open { pal.accent } else { pal.ink_secondary });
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
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(4))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 16,
                        spread: 0,
                        color: Color32::from_rgba_unmultiplied(0, 0, 0, if pal.dark { 110 } else { 36 }),
                    })
                    .show(ui, |ui| {
                        ui.set_min_width(w - 8.0);
                        ui.set_max_width(w - 8.0);
                        for opt in options {
                            let is_sel = opt == selected;
                            let (item_r, mut item_resp) =
                                ui.allocate_exact_size(Vec2::new(w - 8.0, 32.0), Sense::click());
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
                                let ks = Stroke::new(1.6_f32, pal.accent);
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
        let label_w = ui.painter().layout_no_wrap(display.clone(), egui::FontId::proportional(13.), pal.accent).size().x;
        let slider_w = (ui.available_width() - (label_w + 20.).max(74.)).max(100.);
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
                    // Use previous header height or 22px min so title centers vertically against 34px header buttons
                    let hdr_id = ui.make_persistent_id(("tg_card_hdr", title));
                    let prev_h = ui.ctx().data(|d| d.get_temp::<f32>(hdr_id)).unwrap_or(22.0);
                    ui.set_min_height(prev_h);
                    ui.label(RichText::new(title).size(15.0).strong().color(pal.accent));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        header_actions(ui);
                    });
                    let actual_h = ui.min_rect().height().max(22.0);
                    ui.ctx().data_mut(|d| d.insert_temp(hdr_id, actual_h));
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
        if self.tab == SettingsTab::Quick {
            return;
        }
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
        self.recording_hotkey = next;
        self.dirty = true;
    }

    fn assign_shortcut(&mut self, target: RecordingHotkey, combo: String) -> bool {
        let lang = self.lang();
        let id = target.id();
        if !crate::screenshot::bind_shortcut(self.bus.main_hwnd(), id, &combo) {
            self.set_toast(i18n::tr(
                lang,
                "Сочетание занято. Выбери другое или нажми Esc.",
                "Shortcut unavailable. Try another or press Esc.",
            ));
            return false;
        }
        let mut next = self.settings.clone();
        let field = match target {
            RecordingHotkey::Slot(id) => next.clip_slots.get_mut(id),
            RecordingHotkey::Finder => &mut next.finder.hotkey,
            RecordingHotkey::Reminder => &mut next.reminder_hotkey,
            RecordingHotkey::Region => &mut next.screenshot_hotkey,
            RecordingHotkey::Full => &mut next.screenshot_full_hotkey,
            RecordingHotkey::None => unreachable!(),
        };
        let old = std::mem::replace(field, combo.clone());
        if storage::save_settings_file(&next).is_err() {
            crate::screenshot::bind_shortcut(self.bus.main_hwnd(), id, &old);
            self.set_toast(i18n::tr(
                lang,
                "Не удалось сохранить настройки",
                "Could not save settings",
            ));
            return false;
        }
        self.settings = next;
        *self.shared_settings.lock().unwrap() = self.settings.clone();
        self.bus.send(AppEvent::SettingsUpdated(self.settings.clone()));
        self.set_recording_hotkey(RecordingHotkey::None);
        if combo.is_empty() {
            self.set_toast(i18n::tr(lang, "Горячая клавиша отключена", "Hotkey disabled"));
        } else {
            self.set_toast(format!(
                "{} {}",
                i18n::tr(lang, "Сохранено", "Saved"),
                format_hotkey_display(&combo)
            ));
        }
        true
    }

    fn sync_live_desktop_fields(&mut self, force_scale: bool) {
        if let Ok(live) = self.shared_settings.lock() {
            self.settings.pos_x = live.pos_x;
            self.settings.pos_y = live.pos_y;
            self.settings.hub_width = live.hub_width;
            self.settings.hub_height = live.hub_height;
            if live.smoke_prompt_answered {
                self.settings.smoke_prompt_answered = true;
            }
            if force_scale || (self.settings.scale - self.last_synced_scale).abs() < 1e-6 {
                self.settings.scale = live.scale;
            }
        }
        self.last_synced_scale = self.settings.scale;
    }

    fn commit_settings(&mut self) {
        self.sync_live_desktop_fields(false);
        self.settings.clamp_fields();

        let _ = storage::save_settings(&self.settings);
        {
            let mut g = self.shared_settings.lock().unwrap();
            *g = self.settings.clone();
        }
        self.last_synced_scale = self.settings.scale;
        self.bus
            .send(AppEvent::SettingsUpdated(self.settings.clone()));
        #[cfg(target_os = "macos")]
        if !cfg!(test) {
            let dark = self.tab == SettingsTab::Quick || self.is_dark();
            unsafe { pal_panel_style(self.hwnd, dark, self.settings.is_en()) }
        }
    }

    fn ensure_skin_thumb(&mut self, rec: &SkinRecord) -> TextureHandle {
        if let Some(h) = self.skin_thumbs.get(&rec.id) {
            return h.clone();
        }
        let skin = crate::skins::parse_skin_for_preview(
            rec.raw_json.as_ref(),
            (!rec.builtin).then_some(rec.id.as_str()),
        )
        .map(Arc::new)
        .unwrap_or_else(|| crate::skins::load_single_skin(&rec.id));
        let compiled = CompiledSkin::compile(skin);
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

    fn ensure_skins_loaded(&mut self) {
        if self.skins_loaded {
            return;
        }
        self.skins = load_all_skins();
        self.skins_loaded = true;
    }

    fn ensure_studio_compiled(&mut self) {
        if self.studio_compiled.is_some() {
            return;
        }
        if !self.studio_json.trim().is_empty() {
            let res = validate_skin_json(&self.studio_json);
            if let Some(skin) = res.skin {
                self.studio_compiled = Some(CompiledSkin::compile(Arc::new(skin)));
                return;
            }
        }
        let skin = crate::skins::load_single_skin(&self.settings.active_skin_id);
        self.studio_compiled = Some(CompiledSkin::compile(skin));
    }

    fn ensure_wardrobe_compiled(&mut self) {
        let active_id = self.settings.active_skin_id.clone();
        let needs_recompile = self
            .wardrobe_compiled
            .as_ref()
            .map(|(id, _)| id != &active_id)
            .unwrap_or(true);
        if needs_recompile {
            let skin = self
                .skins
                .iter()
                .find(|s| s.id == active_id)
                .or_else(|| self.skins.first())
                .and_then(|r| {
                    crate::skins::parse_skin_for_preview(
                        r.raw_json.as_ref(),
                        (!r.builtin).then_some(r.id.as_str()),
                    )
                    .map(Arc::new)
                })
                .unwrap_or_else(|| crate::skins::load_single_skin(&active_id));
            self.wardrobe_compiled = Some((active_id, CompiledSkin::compile(skin)));
        }
    }

    fn ensure_acc_thumb(&mut self, acc_id: &str, unlocked: bool) -> TextureHandle {
        let key = format!("{}_{}_{}", self.settings.active_skin_id, acc_id, unlocked);
        if let Some(h) = self.acc_thumbs.get(&key) {
            return h.clone();
        }
        self.ensure_wardrobe_compiled();
        let mut stage = PixelStage::new();
        let st = RenderState {
            equipped: EquippedSlots::single_item(acc_id),
            mood: CompanionMood::Happy,
            ..Default::default()
        };
        if let Some((_, ref compiled)) = self.wardrobe_compiled {
            render_skin(&mut stage, compiled, &st);
        }
        let mut rgba = stage.to_rgba_scaled(62, 56);
        if !unlocked {
            // Subtle grayscale + dimmed alpha matching `.ach-card:not(.unlocked) .ach-preview`
            for px in rgba.as_chunks_mut::<4>().0 {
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
        let mut st = RenderState {
            mood: self.studio_mood,
            vfx_time: t,
            ..Default::default()
        };

        // 3-stage natural blink cycle (~3.4s period, matching settings.ts)
        let blink_mod = now_ms % 3400;
        st.blink_stage = if self.studio_mood == CompanionMood::Sleepy {
            0
        } else if blink_mod < 55 || (155..210).contains(&blink_mod) {
            1
        } else if (55..155).contains(&blink_mod) {
            2
        } else {
            0
        };

        let mut gx = (t * 1.15).sin() * 0.7;
        let mut gy = (t * 0.85).cos() * 0.35;
        let mut bob_y = ((t * if self.studio_mood == CompanionMood::Sleepy { 1.8 } else { 2.8 }).sin() * 2.0).round();
        let mut shake_x = 0.0f32;
        let mut body_frame: &'static str = if (now_ms / 520).is_multiple_of(2) { "base" } else { "idle2" };
        let mut pupil_size: &'static str = "M";
        let mut blush_alpha = 0.0f32;
        let mut idle_scene = crate::skin_engine::IdleSceneKind::None;
        let mut butterfly_pos: Option<[i32; 2]> = None;

        match self.studio_mood {
            CompanionMood::Happy => {
                bob_y = -((t * 4.8).sin().abs() * 3.0).round();
                body_frame = if (now_ms / 340).is_multiple_of(2) { "happy" } else { "base" };
                pupil_size = "L";
                blush_alpha = 0.45;
                idle_scene = crate::skin_engine::IdleSceneKind::WaveHello;
            }
            CompanionMood::Excited => {
                bob_y = -((t * 6.0).sin().abs() * 5.0).round();
                body_frame = if (now_ms / 260).is_multiple_of(2) { "bounce" } else { "happy" };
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
                body_frame = if (now_ms / 320).is_multiple_of(2) { "base" } else { "idle2" };
            }
            CompanionMood::Angry => {
                shake_x = ((t * 32.0).sin() * 2.0).round();
                bob_y = -((t * 5.5).sin().abs() * 3.0).round();
                body_frame = if (now_ms / 200).is_multiple_of(2) { "angry" } else { "bounce" };
                pupil_size = "S";
            }
            CompanionMood::Sleepy => {
                bob_y = ((t * 1.8).sin() * 1.0).round();
                body_frame = "sleep";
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

        let elapsed = t - self.studio_since;
        if elapsed >= 3. { self.studio_gesture = false; }
        let event = if self.studio_gesture { "gesture" } else { crate::motion::EVENTS[self.studio_event].0 };
        let cue = crate::motion::Cue {
            event, age: elapsed % 3., variant: self.studio_variant.wrapping_add((elapsed / 3.) as usize),
            beat: (t * 6.).sin().max(0.), gain: crate::motion::LEVELS[self.settings.motion_level.min(3) as usize].0,
            ..Default::default()
        };
        crate::motion::preview(&mut st, comp, cue);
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

    fn update_wardrobe_preview(&mut self) {
        self.ensure_wardrobe_compiled();
        let Some((_, ref comp)) = self.wardrobe_compiled else {
            return;
        };
        let t = self.start_time.elapsed().as_secs_f32();
        let now_ms = (t * 1000.0) as u64;
        let equipped = EquippedSlots::from_map(&self.achievements.equipped);
        let aura_is = |id: &str| equipped.aura.as_deref() == Some(id);
        let mut st = RenderState {
            mood: CompanionMood::Happy,
            vfx_time: t,
            bob_y: ((t * 2.6).sin() * 2.0).round(),
            is_anniversary: achievements::is_anniversary_today(
                &self.achievements,
                &crate::daily_stats::local_date_key(),
            ),
            typing_intensity: if aura_is("aura_fire") { 0.8 } else { 0.0 },
            audio_bands: if aura_is("aura_notes") {
                [0.25, 0.55, 0.4, 0.6, 0.3]
            } else {
                [0.0; 5]
            },
            is_watching_task: false,
            moon_phase: achievements::current_moon_phase(),
            activity: "idle".to_string(),
            equipped,
            ..Default::default()
        };
        let blink_mod = now_ms % 3600;
        st.blink_stage = if (3380..3435).contains(&blink_mod) || (3505..3560).contains(&blink_mod) {
            1
        } else if (3435..3505).contains(&blink_mod) {
            2
        } else {
            0
        };
        render_skin(&mut self.wardrobe_stage, comp, &st);
        let rgba = self.wardrobe_stage.to_rgba_scaled(210, 184);
        let img = ColorImage::from_rgba_unmultiplied([210, 184], &rgba);
        self.wardrobe_tex = Some(self.ctx.load_texture(
            "wardrobe_preview",
            img,
            TextureOptions::NEAREST,
        ));
    }

    fn needs_timer_frame(&mut self) -> bool {
        let update_busy = self
            .update_status
            .lock()
            .map(|g| g.checking || g.installing)
            .unwrap_or(false);
        self.search.expire()
            || update_busy
            || matches!(self.tab, SettingsTab::Studio | SettingsTab::Wardrobe)
            || (matches!(self.tab, SettingsTab::Reminders | SettingsTab::Quick | SettingsTab::Memory)
                && self.personal.refresh())
            || self.dirty
            || self.toast.is_some()
    }

    fn render_frame(&mut self) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        if matches!(
            self.tab,
            SettingsTab::Skins | SettingsTab::Studio | SettingsTab::Wardrobe
        ) {
            self.ensure_skins_loaded();
        }
        if self.tab == SettingsTab::Studio {
            self.ensure_studio_compiled();
            self.update_studio_preview();
        } else {
            if self.studio_compiled.is_some() {
                self.studio_compiled = None;
            }
            if self.tab == SettingsTab::Wardrobe {
                self.update_wardrobe_preview();
            }
        }

        let dark = self.tab == SettingsTab::Quick || self.is_dark();
        if self.last_dark_titlebar != Some(dark) {
            #[cfg(windows)]
            apply_dwm_dark_titlebar(self.hwnd, dark);
            #[cfg(target_os = "macos")]
            if !cfg!(test) {
                unsafe { pal_panel_style(self.hwnd, dark, self.settings.is_en()) }
            }
            self.last_dark_titlebar = Some(dark);
        }
        let pal = Palette::for_mode(dark);

        if self.last_visuals_dark != Some(dark) {
            let mut vis = if dark { Visuals::dark() } else { Visuals::light() };
            vis.panel_fill = pal.bg;
            vis.window_fill = pal.surface;
            vis.extreme_bg_color = pal.field_bg;
            vis.override_text_color = Some(pal.ink);
            vis.weak_text_color = Some(pal.ink_muted);
            vis.selection.bg_fill = pal.accent;
            vis.selection.stroke = Stroke::new(1.0_f32, pal.accent);
            vis.widgets.noninteractive.bg_fill = pal.surface;
            vis.widgets.noninteractive.bg_stroke = Stroke::NONE;
            vis.widgets.inactive.bg_fill = pal.field_bg;
            vis.widgets.inactive.bg_stroke = Stroke::NONE;
            vis.widgets.inactive.corner_radius = CornerRadius::same(10);
            vis.widgets.hovered.bg_fill = pal.field_bg_hover;
            vis.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent);
            vis.widgets.hovered.corner_radius = CornerRadius::same(10);
            vis.widgets.active.bg_fill = pal.accent;
            vis.widgets.active.bg_stroke = Stroke::NONE;
            vis.widgets.active.corner_radius = CornerRadius::same(10);
            vis.slider_trailing_fill = true;
            self.ctx.set_visuals(vis);
            self.last_visuals_dark = Some(dark);
        }

        let logical_w = self.width as f32 / self.dpi_scale;
        let logical_h = self.height as f32 / self.dpi_scale;

        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(logical_w, logical_h))),
            max_texture_side: Some(1024),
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

        self.cursor_icon = out.platform_output.cursor_icon;
        for cmd in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = cmd {
                let _ = crate::watcher::set_clipboard_text(text);
            }
        }

        let bg = [pal.bg.b(), pal.bg.g(), pal.bg.r(), 255];
        self.fb.fill(bg);
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut buf_ref = BufferMutRef::new(&mut self.fb, self.width, self.height);
        self.sw
            .render(&mut buf_ref, &primitives, &out.textures_delta, out.pixels_per_point);
        self.dirty = std::mem::take(&mut self.search.repaint);
        #[cfg(windows)]
        {
            self.last_present_at = Instant::now();
        }
    }

    fn build_ui(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.lang();
        if self.tab == SettingsTab::Quick {
            self.draw_popup(ui, lang);
            return;
        }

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
                        self.navigation(ui, pal, lang);
                    });

                // Keep Do Not Disturb accessible while scrolling.
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin {
                            left: 12,
                            right: 12,
                            top: 10,
                            bottom: 14,
                        })
                        .show(ui, |ui| {
                            // Bottom item (bottom_up layout): optional Quit button on macOS + DND compact switch row
                            #[cfg(target_os = "macos")]
                            {
                                if tg_capsule_btn(
                                    ui,
                                    pal,
                                    i18n::tr(lang, "Выйти из Pixel Pal", "Quit Pixel Pal"),
                                    BtnKind::Secondary,
                                    true,
                                )
                                .clicked()
                                {
                                    self.bus.send(AppEvent::Quit);
                                }
                                ui.add_space(8.0);
                            }
                            let mut dnd = self.settings.dnd;
                            ui.horizontal(|ui| {
                                ui.set_min_height(24.0);
                                ui.add_space(10.0);
                                self.search.anchor(ui, K::Dnd);
                                ui.label(
                                    RichText::new(K::Dnd.text(lang))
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
                let mut content = egui::ScrollArea::vertical()
                    .id_salt(self.tab)
                    .animated(false)
                    .auto_shrink([false, false]);
                if std::mem::take(&mut self.search.reset_scroll) {
                    content = content.vertical_scroll_offset(0.);
                }
                content.show(ui, |ui| {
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
                                SettingsTab::Skins
                                | SettingsTab::Studio
                                | SettingsTab::Achievements
                                | SettingsTab::Wardrobe => self.ui_skins_tab(ui, pal, lang),
                                SettingsTab::General => self.ui_general_tab(ui, pal, lang),
                                SettingsTab::Smart => self.ui_smart_tab(ui, pal, lang),
                                SettingsTab::Finder => {
                                    tg_page_header(ui, pal, K::Finder.text(lang), K::FinderDesc.text(lang));
                                    if self.personal_finder(ui, pal, lang) {
                                        self.commit_settings();
                                    }
                                }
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
                                SettingsTab::Memory => self.personal_memory(ui, pal, lang),
                                SettingsTab::Quick | SettingsTab::Reminders => {
                                    self.personal_reminders(ui, pal, lang)
                                }
                                SettingsTab::Stats => self.ui_stats_tab(ui, pal, lang),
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
                            Stroke::new(1.0_f32, pal.border),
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
    // Skins, accessories and creation studio
    // ========================================================================
    fn ui_skins_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            K::Skins.text(lang),
            K::SkinDesc.text(lang),
        );
        ui.horizontal_wrapped(|ui| {
            for (tab, key) in [
                (SettingsTab::Skins, K::Gallery),
                (SettingsTab::Achievements, K::Accessories),
                (SettingsTab::Wardrobe, K::Wardrobe),
                (SettingsTab::Studio, K::Create),
            ] {
                if personal::chip(ui, pal, key.text(lang), self.tab == tab).clicked() {
                    self.navigate(tab, None);
                }
            }
            if self.tab == SettingsTab::Skins {
                let import_lbl = i18n::tr(lang, "Импорт JSON", "Import JSON");
                if ui.available_width() >= 190.0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tg_capsule_btn(ui, pal, import_lbl, BtnKind::Secondary, true).clicked() {
                            self.pending_dialog = Some(PendingFileDialog::ImportSkin);
                        }
                    });
                } else if tg_capsule_btn(ui, pal, import_lbl, BtnKind::Secondary, true).clicked() {
                    self.pending_dialog = Some(PendingFileDialog::ImportSkin);
                }
            }
        });
        ui.add_space(14.);
        match self.tab {
            SettingsTab::Achievements => return self.ui_achievements_tab(ui, pal, lang),
            SettingsTab::Wardrobe => {
                self.ensure_skins_loaded();
                return self.ui_wardrobe_tab(ui, pal, lang);
            }
            SettingsTab::Studio => {
                self.ensure_skins_loaded();
                return self.ui_studio_tab(ui, pal, lang);
            }
            _ => {
                self.ensure_skins_loaded();
            }
        }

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
                                self.skins_loaded = true;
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
                    let (rect, mut resp) =
                        ui.allocate_exact_size(Vec2::new(card_w, 174.0), Sense::click());

                    if ui.is_rect_visible(rect) {
                        let tex = self.ensure_skin_thumb(rec);
                        let active = self.settings.active_skin_id == rec.id;

                        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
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
                                Stroke::new(2.0_f32, pal.accent),
                                StrokeKind::Inside,
                            );
                        }

                        // Sprite thumbnail centered
                        let img_rect = Rect::from_center_size(
                            Pos2::new(rect.center().x, rect.top() + 66.0),
                            Vec2::new(114.0_f32.min(rect.width() - 12.0), 100.0),
                        );
                        p.image(
                            tex.id(),
                            img_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );

                        // Name + Meta (truncated to fit cleanly inside card + hard clip guard)
                        let name_font = egui::FontId::proportional(14.0);
                        let (display_name, name_truncated) = truncate_text_to_width(
                            p,
                            &rec.name,
                            name_font.clone(),
                            (rect.width() - 18.0).max(40.0),
                        );
                        if over_exp {
                            resp = resp.on_hover_text(i18n::tr(lang, "Выгрузить .json", "Export .json"));
                        } else if over_del {
                            resp = resp.on_hover_text(i18n::tr(lang, "Удалить скин", "Delete skin"));
                        } else if name_truncated {
                            resp = resp.on_hover_text(&rec.name);
                        }

                        let card_p = ui.painter().with_clip_rect(rect.shrink2(Vec2::new(6.0, 2.0)));
                        card_p.text(
                            Pos2::new(rect.center().x, rect.bottom() - 36.0),
                            egui::Align2::CENTER_CENTER,
                            &display_name,
                            name_font,
                            pal.ink,
                        );
                        let meta = if rec.builtin {
                            i18n::tr(lang, "Встроенный", "Built-in")
                        } else {
                            i18n::tr(lang, "Пользовательский", "Custom")
                        };
                        card_p.text(
                            Pos2::new(rect.center().x, rect.bottom() - 17.0),
                            egui::Align2::CENTER_CENTER,
                            meta,
                            egui::FontId::proportional(11.5),
                            pal.ink_muted,
                        );

                        // Circular Export JSON button (vector download arrow + tray)
                        let c = exp_r.center();
                        p.circle_filled(
                            c,
                            13.0,
                            if over_exp { pal.accent } else { pal.field_bg },
                        );
                        if !over_exp {
                            p.circle_stroke(c, 12.5, Stroke::new(1.0_f32, pal.border));
                        }
                        let exp_fg = if over_exp { Color32::WHITE } else { pal.ink_secondary };
                        let exp_st = Stroke::new(1.5_f32, exp_fg);
                        p.line_segment([Pos2::new(c.x, c.y - 4.5), Pos2::new(c.x, c.y + 1.8)], exp_st);
                        p.line_segment([Pos2::new(c.x - 3.0, c.y - 1.0), Pos2::new(c.x, c.y + 2.0)], exp_st);
                        p.line_segment([Pos2::new(c.x + 3.0, c.y - 1.0), Pos2::new(c.x, c.y + 2.0)], exp_st);
                        p.line_segment([Pos2::new(c.x - 4.2, c.y + 4.4), Pos2::new(c.x + 4.2, c.y + 4.4)], exp_st);

                        // Circular Delete button (custom skins only, symmetric vector ×)
                        if !rec.builtin {
                            let c = del_r.center();
                            p.circle_filled(
                                c,
                                13.0,
                                if over_del { pal.danger } else { pal.danger_soft },
                            );
                            if !over_del {
                                p.circle_stroke(c, 12.5, Stroke::new(1.0_f32, pal.border));
                            }
                            let del_fg = if over_del { Color32::WHITE } else { pal.danger };
                            let del_st = Stroke::new(1.5_f32, del_fg);
                            p.line_segment(
                                [Pos2::new(c.x - 3.5, c.y - 3.5), Pos2::new(c.x + 3.5, c.y + 3.5)],
                                del_st,
                            );
                            p.line_segment(
                                [Pos2::new(c.x + 3.5, c.y - 3.5), Pos2::new(c.x - 3.5, c.y + 3.5)],
                                del_st,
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
                    }

                    if (idx + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });

        if let Some(rec) = clicked_skin {
            self.settings.active_skin_id = rec.id.clone();
            self.studio_compiled = None;
            self.wardrobe_compiled = None;
            self.acc_thumbs.clear();
            self.commit_settings();
        }
        if let Some(rec) = export_skin {
            self.pending_dialog = Some(PendingFileDialog::ExportSkinJson {
                name: rec.name,
                id: rec.id,
                raw: rec.raw_json.into_owned(),
            });
        }
        if let Some(d) = ask_delete {
            self.delete_confirm_skin = Some(d);
        }

    }

    fn ui_studio_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        // Studio Card (wrapped action row at top of card body, editable name, 2-col JSON + preview)
        let mut do_copy_prompt = false;
        let mut do_load_file = false;
        let mut do_save_skin = false;
        let mut json_changed = false;
        let mut name_changed = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Создать или загрузить скин", "Create or Import Skin"),
            i18n::tr(
                lang,
                "Скопируй промпт → отправь в нейросеть с описанием → вставь JSON ниже или загрузи .json файл.",
                "Copy the prompt → send it to an AI with your description → paste JSON below or load a .json file.",
            ),
            |_| {},
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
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
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Загрузить JSON", "Load JSON"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        do_load_file = true;
                    }
                });
                ui.add_space(12.0);

                // Editable single-line Skin Name input synced with JSON
                let name_label = i18n::tr(lang, "Название скина", "Skin name");
                let name_w = (ui.available_width() - 140.0).max(160.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    ui.label(
                        RichText::new(name_label)
                            .size(13.0)
                            .color(pal.ink_secondary),
                    );
                    let name_resp = tg_text_input(
                        ui,
                        pal,
                        "tg_studio_skin_name",
                        &mut self.studio_skin_name,
                        name_w,
                        i18n::tr(lang, "Например: Кот-пиксель", "e.g. Pixel Cat"),
                        egui::FontId::proportional(13.0),
                        Align::LEFT,
                        Some(48),
                        false,
                    );
                    if name_resp.changed() {
                        name_changed = true;
                        self.studio_name_edited = !self.studio_skin_name.trim().is_empty();
                    }
                });
                ui.add_space(10.0);

                let total_w = ui.available_width();
                let preview_w = 224.0;
                let gap = 16.0;
                let editor_w = (total_w - preview_w - gap).max(200.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // Left: JSON editor + validation (exact .studio-editor)
                    ui.allocate_ui_with_layout(
                        Vec2::new(editor_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.set_width(editor_w);
                            let resp = tg_multiline_input(
                                ui,
                                pal,
                                "tg_studio_json",
                                &mut self.studio_json,
                                editor_w,
                                298.0,
                                i18n::tr(
                                    lang,
                                    "Вставь сюда JSON скина (поддерживаются companion-skin/1 и chip-skin/1)...",
                                    "Paste skin JSON here (supports companion-skin/1 and chip-skin/1)...",
                                ),
                                egui::FontId::monospace(12.5),
                            );
                            if resp.changed() {
                                json_changed = true;
                            }

                            if !self.studio_warnings.is_empty() {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(i18n::tr(
                                        lang,
                                        "Предупреждения скина",
                                        "Skin warnings",
                                    ))
                                    .size(12.0)
                                    .color(pal.ink_secondary),
                                );
                                egui::ScrollArea::vertical().max_height(72.0).show(ui, |ui| {
                                    for w in &self.studio_warnings {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(w).size(12.0).color(pal.ink_muted),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                            }
                            if !self.studio_errors.is_empty() {
                                ui.add_space(8.0);
                                egui::Frame::NONE
                                    .fill(pal.danger_soft)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_width((editor_w - 24.0).max(120.0));
                                        for e in self.studio_errors.iter().take(4) {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("• {e}"))
                                                        .color(pal.danger)
                                                        .size(12.0),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                            } else if !self.studio_json.trim().is_empty() {
                                ui.add_space(8.0);
                                egui::Frame::NONE
                                    .fill(pal.success_soft)
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_width((editor_w - 24.0).max(120.0));
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let (chk_r, _) = ui.allocate_exact_size(
                                                Vec2::new(12.0, 12.0),
                                                Sense::hover(),
                                            );
                                            let c = chk_r.center();
                                            let st = Stroke::new(1.8_f32, pal.success);
                                            ui.painter().line_segment(
                                                [Pos2::new(c.x - 4.0, c.y + 0.2), Pos2::new(c.x - 1.2, c.y + 3.0)],
                                                st,
                                            );
                                            ui.painter().line_segment(
                                                [Pos2::new(c.x - 1.2, c.y + 3.0), Pos2::new(c.x + 4.2, c.y - 2.8)],
                                                st,
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(i18n::tr(
                                                        lang,
                                                        "Скин валиден и готов к сохранению.",
                                                        "Skin JSON is valid and ready to save.",
                                                    ))
                                                    .color(pal.success)
                                                    .size(12.0),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    });
                            }
                        },
                    );

                    ui.add_space(gap);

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
                                        let resp = resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(tip);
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
                                                Stroke::new(1.5_f32, pal.accent),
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

                                let list = crate::motion::EVENTS;
                                let title = |i: usize| i18n::tr(lang, list[i].1, list[i].2);
                                ui.spacing_mut().interact_size.y = 31.;
                                ui.spacing_mut().button_padding = Vec2::new(12., 6.);
                                let visuals = ui.visuals_mut();
                                visuals.override_text_color = Some(pal.ink);
                                visuals.widgets.inactive.weak_bg_fill = pal.field_bg;
                                visuals.widgets.hovered.weak_bg_fill = pal.field_bg_hover;
                                visuals.widgets.active.weak_bg_fill = pal.accent_soft;
                                visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
                                visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
                                egui::ComboBox::from_id_salt("motion_context")
                                    .width(inner_w)
                                    .selected_text(if self.studio_gesture {
                                        i18n::tr(lang, "Жест питомца", "Pet gesture")
                                    } else { title(self.studio_event) })
                                    .show_ui(ui, |ui| {
                                        for i in 0..list.len() {
                                            if ui.selectable_value(&mut self.studio_event, i, title(i)).clicked() {
                                                self.studio_since = self.start_time.elapsed().as_secs_f32();
                                                self.studio_gesture = false;
                                            }
                                        }
                                    });
                                ui.add_space(6.);
                                if ui.add_sized([inner_w, 31.], egui::Button::new(
                                    RichText::new(i18n::tr(lang, "Случайный жест", "Random gesture")).color(pal.accent)
                                ).fill(pal.accent_soft).corner_radius(10.)).clicked() {
                                    self.studio_variant = i18n::rand_u64() as usize;
                                    self.studio_gesture = true;
                                    self.studio_since = self.start_time.elapsed().as_secs_f32();
                                }
                                ui.add_space(8.);
                                // Full-width Save & Apply button inside .studio-preview (matching settings.html!)
                                let can_save = !self.studio_json.trim().is_empty()
                                    && self.studio_errors.is_empty();
                                let (btn_r, mut btn_resp) = ui.allocate_exact_size(
                                    Vec2::new(inner_w, 34.0),
                                    if can_save { Sense::click() } else { Sense::hover() },
                                );
                                if can_save {
                                    btn_resp = btn_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                }
                                let fill = if !can_save {
                                    pal.primary.gamma_multiply(0.45)
                                } else if btn_resp.is_pointer_button_down_on() {
                                    pal.primary.gamma_multiply(0.92)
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

        if do_copy_prompt
            && crate::watcher::set_clipboard_text(&SKIN_PROMPT).is_ok() {
                self.set_toast(i18n::tr(
                    lang,
                    "Промпт скопирован в буфер обмена",
                    "Prompt copied to clipboard",
                ));
            }
        if do_load_file {
            self.pending_dialog = Some(PendingFileDialog::ImportSkin);
        }
        if name_changed {
            self.apply_studio_skin_name_to_json();
        }
        if json_changed {
            self.on_studio_json_changed();
        }
        if do_save_skin {
            if self.studio_name_edited && !self.studio_skin_name.trim().is_empty() {
                self.apply_studio_skin_name_to_json();
            }
            let res = validate_skin_json(&self.studio_json);
            if res.valid {
                if let Some(skin) = res.skin {
                    if let Ok(saved_id) = storage::save_custom_skin(&skin.id, &res.cleaned_json) {
                        self.settings.active_skin_id = saved_id;
                        self.skins = load_all_skins();
                        self.skins_loaded = true;
                        self.skin_thumbs.clear();
                        self.studio_json.clear();
                        self.studio_skin_name.clear();
                        self.studio_name_edited = false;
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

    fn strip_markdown_json_fence(raw: &str) -> &str {
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            if let Some(first_nl) = trimmed.find('\n') {
                let after_open = &trimmed[first_nl + 1..];
                if let Some(close_idx) = after_open.rfind("```") {
                    return after_open[..close_idx].trim();
                }
            }
        }
        trimmed
    }

    fn on_studio_json_changed(&mut self) {
        self.studio_name_edited = false;
        if self.studio_json.trim().is_empty() {
            self.studio_skin_name.clear();
            self.revalidate_studio();
        } else {
            self.revalidate_studio();
            self.sync_studio_name_from_json();
        }
    }

    fn sync_studio_name_from_json(&mut self) {
        let cleaned = Self::strip_markdown_json_fence(&self.studio_json);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(cleaned) {
            if let Some(name) = val.get("name").and_then(|v| v.as_str()) {
                self.studio_skin_name = name.to_string();
                return;
            }
        }
        if cleaned.is_empty() {
            self.studio_skin_name.clear();
        }
    }

    fn apply_studio_skin_name_to_json(&mut self) {
        let trimmed = self.studio_skin_name.trim().to_string();
        let cleaned = Self::strip_markdown_json_fence(&self.studio_json);
        if cleaned.is_empty() || trimmed.is_empty() {
            return;
        }
        if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(cleaned) {
            if let Some(obj) = val.as_object_mut() {
                obj.insert(
                    "name".to_string(),
                    serde_json::Value::String(trimmed.clone()),
                );
                let has_valid_id = obj
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if !has_valid_id {
                    obj.insert(
                        "id".to_string(),
                        serde_json::Value::String(Self::slugify_skin_id(&trimmed)),
                    );
                }
                if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                    self.studio_json = pretty;
                }
            }
        }
        self.revalidate_studio();
    }

    fn slugify_skin_id(name: &str) -> String {
        let mut slug = String::new();
        let mut prev_dash = false;
        for ch in name.chars() {
            if ch.is_ascii_alphanumeric() {
                slug.push(ch.to_ascii_lowercase());
                prev_dash = false;
            } else if matches!(ch, ' ' | '-' | '_' | '.') && !slug.is_empty() && !prev_dash {
                slug.push('-');
                prev_dash = true;
            }
            if slug.len() >= 32 {
                break;
            }
        }
        let slug = slug.trim_matches('-');
        if !slug.is_empty() && !crate::skins::is_builtin_skin(slug) {
            return slug.to_string();
        }
        let mut h: u32 = 0x811c_9dc5;
        for &b in name.as_bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x0100_0193);
        }
        if !slug.is_empty() {
            format!("{slug}-{:04x}", h & 0xffff)
        } else {
            format!("custom-skin-{:04x}", h & 0xffff)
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
                self.search.anchor(ui, K::Interval);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Напоминать встать через (минут)", "Remind to take a break after (minutes)"),
                    &mut self.settings.break_interval_min,
                    5..=180,
                    unit_min,
                );
                let unit_sec = i18n::tr(lang, "сек", "s");
                self.search.anchor(ui, K::Idle);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Считать, что я отошёл, при простое (минут)", "Consider me away after idle (minutes)"),
                    &mut self.settings.idle_reset_min,
                    1..=30,
                    unit_min,
                );
                self.search.anchor(ui, K::Delay);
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
                self.search.anchor(ui, K::Rest);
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
                self.search.anchor(ui, K::Escalate);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Переходить в настойчивый режим при игноре (минут)", "Escalate if ignored for (minutes)"),
                    &mut self.settings.escalate_after_min,
                    1..=30,
                    unit_min,
                );
            },
        );

        self.search.anchor(ui, K::Test);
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
            self.set_toast(i18n::tr(lang, "Перерыв переключён", "Break toggled"));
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

        // Smoke Timer Card
        let mut smoke_changed = false;
        let mut do_smoke_off_sched = false;
        let mut do_smoke_prompt = false;
        self.search.anchor(ui, K::SmokeTimer);
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Таймер перекуров (Smoke Timer)", "Smoke Timer"),
            i18n::tr(
                lang,
                "Равномерно распределяет дневной лимит по активным часам дня. Можно отказаться от перекура и копить сэкономленные.",
                "Evenly paces your daily quota across waking hours. Skip breaks when offered to build your saved streak.",
            ),
            |_| {},
            |ui| {
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Разрешения на перекур от персонажа", "Companion-paced smoke approvals"),
                    i18n::tr(
                        lang,
                        "Персонаж подскажет, когда можно выйти на перекур, а в остальное время напомнит подождать",
                        "Companion notifies you when a smoke break is due and paces the rest of the day",
                    ),
                    &mut self.settings.smoke_timer_enabled,
                    false,
                ) {
                    if self.settings.smoke_timer_enabled {
                        self.settings.smoke_prompt_answered = true;
                    }
                    changed = true;
                    smoke_changed = true;
                }

                // Daily limit stepper + quick chips
                tg_centered_row(ui, 36.0, |ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Лимит сигарет в день", "Daily smoke limit"))
                            .size(13.5)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if personal::chip(ui, pal, "+", false).clicked()
                            && self.settings.smoke_daily_limit < 60
                        {
                            self.settings.smoke_daily_limit += 1;
                            changed = true;
                            smoke_changed = true;
                        }
                        ui.label(
                            RichText::new(self.settings.smoke_daily_limit.to_string())
                                .size(15.0)
                                .strong()
                                .color(pal.accent),
                        );
                        if personal::chip(ui, pal, "−", false).clicked()
                            && self.settings.smoke_daily_limit > 1
                        {
                            self.settings.smoke_daily_limit -= 1;
                            changed = true;
                            smoke_changed = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    for preset in [5u32, 10, 15, 20] {
                        let lbl = preset.to_string();
                        if personal::chip(ui, pal, &lbl, self.settings.smoke_daily_limit == preset)
                            .clicked()
                            && self.settings.smoke_daily_limit != preset
                        {
                            self.settings.smoke_daily_limit = preset;
                            changed = true;
                            smoke_changed = true;
                        }
                    }
                });
                ui.add_space(12.0);

                // Active waking hours row
                tg_centered_row(ui, 36.0, |ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Активные часы дня", "Active waking hours"))
                            .size(13.5)
                            .color(pal.ink),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if personal::chip(ui, pal, "+", false).clicked() {
                            self.settings.smoke_sleep_hour =
                                (self.settings.smoke_sleep_hour + 1) % 24;
                            changed = true;
                            smoke_changed = true;
                        }
                        ui.label(
                            RichText::new(format!("{:02}:00", self.settings.smoke_sleep_hour))
                                .size(13.5)
                                .monospace()
                                .strong()
                                .color(pal.accent),
                        );
                        if personal::chip(ui, pal, "−", false).clicked() {
                            self.settings.smoke_sleep_hour =
                                (self.settings.smoke_sleep_hour + 23) % 24;
                            changed = true;
                            smoke_changed = true;
                        }
                        ui.label(RichText::new("—").size(13.5).color(pal.ink_muted));
                        if personal::chip(ui, pal, "+", false).clicked() {
                            self.settings.smoke_wake_hour =
                                (self.settings.smoke_wake_hour + 1) % 24;
                            changed = true;
                            smoke_changed = true;
                        }
                        ui.label(
                            RichText::new(format!("{:02}:00", self.settings.smoke_wake_hour))
                                .size(13.5)
                                .monospace()
                                .strong()
                                .color(pal.accent),
                        );
                        if personal::chip(ui, pal, "−", false).clicked() {
                            self.settings.smoke_wake_hour =
                                (self.settings.smoke_wake_hour + 23) % 24;
                            changed = true;
                            smoke_changed = true;
                        }
                    });
                });
                ui.add_space(12.0);

                // Live status summary box
                let snap = crate::smoke_timer::current_smoke_snapshot();
                let limit = self.settings.smoke_daily_limit.clamp(1, 60);
                let interval_min = crate::smoke_timer::equal_interval_sec(
                    limit,
                    self.settings.smoke_wake_hour,
                    self.settings.smoke_sleep_hour,
                ) / 60;
                let interval_lbl = {
                    let h = interval_min / 60;
                    let m = interval_min % 60;
                    match lang {
                        Lang::Ru => {
                            if h > 0 && m > 0 {
                                format!("Равный интервал: {h} ч {m} мин")
                            } else if h > 0 {
                                format!("Равный интервал: {h} ч")
                            } else {
                                format!("Равный интервал: {m} мин")
                            }
                        }
                        Lang::En => {
                            if h > 0 && m > 0 {
                                format!("Equal interval: {h}h {m}m")
                            } else if h > 0 {
                                format!("Equal interval: {h}h")
                            } else {
                                format!("Equal interval: {m}m")
                            }
                        }
                    }
                };
                let next_lbl = if !self.settings.smoke_timer_enabled {
                    i18n::tr(lang, "Выключен", "Disabled").to_string()
                } else if snap.smoked_today >= limit {
                    i18n::tr(lang, "Лимит исчерпан до утра", "Daily limit reached until morning")
                        .to_string()
                } else if let Some(ts) = snap.next_due_ts {
                    if ts <= chrono::Local::now().timestamp() {
                        i18n::tr(lang, "Доступно сейчас", "Available now").to_string()
                    } else {
                        crate::smoke_timer::format_time_hhmm(ts)
                    }
                } else {
                    i18n::tr(lang, "Доступно сейчас", "Available now").to_string()
                };

                egui::Frame::NONE
                    .fill(pal.surface_sunken)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 2.0).max(160.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(i18n::tr(lang, "Сегодня:", "Today:"))
                                    .size(12.5)
                                    .color(pal.ink_muted),
                            );
                            ui.label(
                                RichText::new(format!("{} / {limit}", snap.smoked_today))
                                    .size(13.0)
                                    .strong()
                                    .color(if snap.smoked_today >= limit {
                                        pal.danger
                                    } else {
                                        pal.ink
                                    }),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(&next_lbl)
                                        .size(12.5)
                                        .strong()
                                        .color(if self.settings.smoke_timer_enabled {
                                            pal.accent
                                        } else {
                                            pal.ink_muted
                                        }),
                                );
                                ui.label(
                                    RichText::new(i18n::tr(lang, "Следующий:", "Next allowed:"))
                                        .size(12.5)
                                        .color(pal.ink_muted),
                                );
                            });
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&interval_lbl)
                                .size(12.5)
                                .color(pal.ink_secondary),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(match lang {
                                Lang::Ru => format!(
                                    "Пропущено / сэкономлено: {} (всего: {})",
                                    snap.skipped_today, snap.total_skipped
                                ),
                                Lang::En => format!(
                                    "Skipped / saved: {} (total: {})",
                                    snap.skipped_today, snap.total_skipped
                                ),
                            })
                            .size(12.5)
                            .color(pal.success),
                        );
                    });

                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Покурил вне графика", "Smoked off-schedule"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        do_smoke_off_sched = true;
                    }
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Опрос от персонажа", "Character question"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        do_smoke_prompt = true;
                    }
                });
            },
        );

        if changed {
            self.commit_settings();
        }
        if smoke_changed {
            self.bus.send(AppEvent::SmokeStateChanged);
        }
        if do_smoke_off_sched {
            self.bus.send(AppEvent::SmokeLogOffSchedule);
            self.set_toast(i18n::tr(
                lang,
                "Перекур вне графика записан",
                "Off-schedule smoke logged",
            ));
        }
        if do_smoke_prompt {
            self.bus.send(AppEvent::SmokePromptTrigger);
            self.set_toast(i18n::tr(
                lang,
                "Персонаж сейчас спросит про перекуры",
                "Character will ask about smoking",
            ));
        }
    }

    // ========================================================================
    // TAB 3: Notifications
    // ========================================================================
    fn ui_notifications_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            if cfg!(target_os = "macos") { i18n::mac_text(lang,"notifications") } else { i18n::tr(lang, "Уведомления Windows", "Windows Notifications") },
            i18n::tr(
                lang,
                "Компаньон отслеживает системные уведомления (Telegram, почта, браузер, система) и кратко показывает их в облачке.",
                "Pixel Pal watches system notifications (Telegram, mail, browser, OS) and previews them in a speech bubble.",
            ),
        );

        let unit_sec = i18n::tr(lang, "сек", "sec");
        let mut changed = false;
        #[cfg(windows)]
        let mut toast_supp_changed = false;
        #[cfg(windows)]
        let mut notif_sound_supp_changed = false;
        let mut send_test = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Обработка уведомлений", "Notification Handling"),
            "",
            |_| {},
            |ui| {
                self.search.anchor(ui, K::Notify);
                if tg_switch_row(
                    ui,
                    pal,
                    if cfg!(target_os = "macos") { i18n::mac_text(lang,"react") } else { i18n::tr(lang, "Реагировать на уведомления Windows", "React to Windows notifications") },
                    if cfg!(windows) { i18n::tr(lang, "Эмоция + облачко с названием приложения и текстом", "Show an expression and bubble with app name and message") } else { i18n::mac_text(lang,"banners") },
                    &mut self.settings.notifications_enabled,
                    false,
                ) {
                    changed = true;
                    #[cfg(windows)]
                    {
                        notif_sound_supp_changed = true;
                    }
                }
                #[cfg(target_os = "macos")]
                if self.settings.notifications_enabled && tg_capsule_btn(ui,pal,i18n::mac_text(lang,"access"),BtnKind::Secondary,true).clicked() {
                    let _ = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").spawn();
                }
                #[cfg(windows)]
                self.search.anchor(ui, K::Banner);
                #[cfg(windows)]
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
                #[cfg(windows)]
                self.search.anchor(ui, K::MuteSysNotif);
                #[cfg(windows)]
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Выключать звук системных уведомлений", "Mute system notification sounds"),
                    i18n::tr(
                        lang,
                        "Автоматически отключает стандартные звуки уведомлений Windows, пока включены уведомления в Pixel Pal",
                        "Automatically silences Windows notification chimes while Pixel Pal notifications are enabled",
                    ),
                    &mut self.settings.mute_system_notification_sound,
                    true,
                ) {
                    changed = true;
                    notif_sound_supp_changed = true;
                }

                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(12.0);

                // Custom Notification Sound row
                self.search.anchor(ui, K::CustomSound);
                let custom_trimmed = self.settings.custom_notification_sound.trim();
                let current_sound_name = if custom_trimmed.is_empty() {
                    i18n::tr(lang, "Встроенный 8-бит синтезатор", "Built-in 8-bit synth").to_string()
                } else {
                    std::path::Path::new(custom_trimmed)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(custom_trimmed)
                        .to_string()
                };
                ui.label(
                    RichText::new(i18n::tr(lang, "Свой звук уведомлений", "Custom notification sound"))
                        .size(14.0)
                        .color(pal.ink),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(current_sound_name)
                        .size(12.5)
                        .color(if custom_trimmed.is_empty() { pal.ink_muted } else { pal.accent }),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Выбрать файл…", "Choose file…"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        self.pending_dialog = Some(PendingFileDialog::PickNotificationSound);
                    }
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Прослушать", "Preview"),
                        BtnKind::Secondary,
                        true,
                    )
                    .clicked()
                    {
                        crate::sound::play_notification_sound(
                            self.settings.notification_volume.max(35) as u8,
                            &self.settings.custom_notification_sound,
                        );
                    }
                    if !self.settings.custom_notification_sound.trim().is_empty()
                        && tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Сбросить", "Reset"),
                            BtnKind::DangerSoft,
                            true,
                        )
                        .clicked()
                    {
                        self.settings.custom_notification_sound.clear();
                        changed = true;
                        self.set_toast(i18n::tr(
                            lang,
                            "Восстановлен встроенный 8-бит звук",
                            "Restored built-in 8-bit synth",
                        ));
                    }
                });
                ui.add_space(12.0);

                let (sep_r2, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r2, 0.0, pal.border);
                ui.add_space(12.0);

                self.search.anchor(ui, K::Bubble);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Сколько секунд показывать облачко", "Bubble display duration (seconds)"),
                    &mut self.settings.notification_duration_sec,
                    2..=20,
                    unit_sec,
                );
                self.search.anchor(ui, K::Grouping);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Окно анти-спам группировки (секунд)", "Anti-spam grouping window (seconds)"),
                    &mut self.settings.notification_group_sec,
                    1..=15,
                    unit_sec,
                );
                self.search.anchor(ui, K::Font);
                changed |= tg_slider_row_u32(
                    ui,
                    pal,
                    i18n::tr(lang, "Размер шрифта в облачке", "Bubble font size"),
                    &mut self.settings.bubble_font_size,
                    10..=22,
                    "px",
                );

                self.search.anchor(ui, K::Ignore);
                ui.label(
                    RichText::new(i18n::tr(
                        lang,
                        "Игнорируемые приложения (через запятую)",
                        "Ignored apps (comma-separated)",
                    ))
                    .size(13.5)
                    .color(pal.ink_secondary),
                );
                ui.add_space(6.0);
                if tg_text_input(
                    ui,
                    pal,
                    "tg_ignored_apps",
                    &mut self.ignored_apps_text,
                    ui.available_width(),
                    i18n::tr(
                        lang,
                        "Например: Discord, Steam, Outlook",
                        "e.g. Discord, Steam, Outlook",
                    ),
                    egui::FontId::proportional(13.5),
                    Align::LEFT,
                    None,
                    false,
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
        #[cfg(windows)]
        if toast_supp_changed {
            let _ = crate::win_monitor::set_windows_toasts_suppressed(
                self.settings.replace_windows_toasts,
            );
        }
        #[cfg(windows)]
        if notif_sound_supp_changed {
            crate::win_monitor::set_windows_notification_sounds_suppressed(
                self.settings.notifications_enabled && self.settings.mute_system_notification_sound,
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
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(
                        lang,
                        "Скрывать помощника при скриншоте",
                        "Hide companion on screenshot",
                    ),
                    i18n::tr(
                        lang,
                        "Временно прячет персонажа перед захватом экрана (выключите, чтобы он попадал в кадр)",
                        "Temporarily hides the character before screen capture (turn off to include it in shots)",
                    ),
                    &mut self.settings.hide_on_screenshot,
                    false,
                ) {
                    self.commit_settings();
                }
                let (sep_r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(10.0);

                #[cfg(windows)]
                {
                    self.search.anchor(ui, K::PrtSc);
                    if tg_switch_row(
                        ui,
                        pal,
                        i18n::tr(lang, "Отключить системный перехват PrtSc", "Disable system PrtSc capture"),
                        i18n::tr(
                            lang,
                            "Отключает срабатывание системных Ножниц Windows в реестре и выставляет PrtSc / Ctrl + PrtSc",
                            "Disables Windows Snipping Tool on Print Screen in Registry and sets PrtSc / Ctrl + PrtSc",
                        ),
                        &mut self.settings.disable_system_prtsc,
                        false,
                    ) {
                        if self.settings.disable_system_prtsc {
                            match crate::win_monitor::set_system_prtsc_disabled(true) {
                                Ok(()) => {
                                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                                        MOD_CONTROL, MOD_NOREPEAT,
                                    };
                                    let main_hwnd = self.bus.main_hwnd();
                                    let prtsc_region = Some((MOD_NOREPEAT, 0x2C));
                                    let prtsc_full = Some((MOD_NOREPEAT | MOD_CONTROL, 0x2C));
                                    // Unbind swapped/conflicting old slots first so they cannot block each other.
                                    if crate::screenshot::parse_hotkey(&self.settings.screenshot_hotkey)
                                        == prtsc_full
                                        && crate::screenshot::bind_shortcut(
                                            main_hwnd,
                                            crate::screenshot::HOTKEY_ID_REGION,
                                            "",
                                        )
                                    {
                                        self.settings.screenshot_hotkey.clear();
                                    }
                                    if crate::screenshot::parse_hotkey(
                                        &self.settings.screenshot_full_hotkey,
                                    ) == prtsc_region
                                        && crate::screenshot::bind_shortcut(
                                            main_hwnd,
                                            crate::screenshot::HOTKEY_ID_FULL,
                                            "",
                                        )
                                    {
                                        self.settings.screenshot_full_hotkey.clear();
                                    }
                                    let mut region_ok = false;
                                    let mut full_ok = false;
                                    // Windows 11 explorer.exe releases VK_SNAPSHOT asynchronously (~30-250ms)
                                    // after WM_SETTINGCHANGE("Keyboard"); micro-retry up to 250ms to claim
                                    // native kernel RegisterHotKey immediately instead of leaving WH_KEYBOARD_LL active.
                                    for attempt in 0..10 {
                                        if !region_ok || crate::screenshot::is_prtsc_ll_active() {
                                            region_ok = crate::screenshot::bind_shortcut(
                                                main_hwnd,
                                                crate::screenshot::HOTKEY_ID_REGION,
                                                "PrintScreen",
                                            );
                                        }
                                        if !full_ok || crate::screenshot::is_prtsc_ll_active() {
                                            full_ok = crate::screenshot::bind_shortcut(
                                                main_hwnd,
                                                crate::screenshot::HOTKEY_ID_FULL,
                                                "Ctrl+PrintScreen",
                                            );
                                        }
                                        if region_ok
                                            && full_ok
                                            && !crate::screenshot::is_prtsc_ll_active()
                                        {
                                            break;
                                        }
                                        if attempt < 9 {
                                            std::thread::sleep(Duration::from_millis(25));
                                        }
                                    }
                                    if region_ok {
                                        self.settings.screenshot_hotkey = "PrintScreen".to_string();
                                    }
                                    if full_ok {
                                        self.settings.screenshot_full_hotkey =
                                            "Ctrl+PrintScreen".to_string();
                                    }
                                    self.commit_settings();
                                    self.set_toast(match (region_ok, full_ok) {
                                        (true, true) => i18n::tr(
                                            lang,
                                            "Системный PrtSc отключён: назначены PrtSc и Ctrl + PrtSc",
                                            "System PrtSc disabled: bound PrtSc and Ctrl + PrtSc",
                                        ),
                                        (true, false) => i18n::tr(
                                            lang,
                                            "Системный PrtSc отключён: назначен PrtSc, но Ctrl + PrtSc занят",
                                            "System PrtSc disabled: bound PrtSc, but Ctrl + PrtSc is unavailable",
                                        ),
                                        (false, true) => i18n::tr(
                                            lang,
                                            "Системный PrtSc отключён: назначен Ctrl + PrtSc, но PrtSc занят",
                                            "System PrtSc disabled: bound Ctrl + PrtSc, but PrtSc is unavailable",
                                        ),
                                        (false, false) => i18n::tr(
                                            lang,
                                            "Системный PrtSc отключён, но не удалось назначить PrtSc и Ctrl + PrtSc",
                                            "System PrtSc disabled, but failed to bind PrtSc and Ctrl + PrtSc",
                                        ),
                                    });
                                }
                                Err(err) => {
                                    self.settings.disable_system_prtsc =
                                        crate::win_monitor::is_system_prtsc_disabled();
                                    self.set_toast(match lang {
                                        Lang::Ru => format!("Не удалось изменить реестр: {err}"),
                                        Lang::En => format!("Failed to update Registry: {err}"),
                                    });
                                }
                            }
                        } else {
                            match crate::win_monitor::set_system_prtsc_disabled(false) {
                                Ok(()) => {
                                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                                        MOD_CONTROL, MOD_NOREPEAT,
                                    };
                                    let main_hwnd = self.bus.main_hwnd();
                                    let mut region_reset_default = false;
                                    let mut region_unbound = false;
                                    let mut full_unbound = false;
                                    let mut unbind_failed = false;
                                    if crate::screenshot::parse_hotkey(&self.settings.screenshot_hotkey)
                                        == Some((MOD_NOREPEAT, 0x2C))
                                    {
                                        if crate::screenshot::bind_shortcut(
                                            main_hwnd,
                                            crate::screenshot::HOTKEY_ID_REGION,
                                            "Alt+Shift+S",
                                        ) {
                                            self.settings.screenshot_hotkey = "Alt+Shift+S".to_string();
                                            region_reset_default = true;
                                        } else if crate::screenshot::bind_shortcut(
                                            main_hwnd,
                                            crate::screenshot::HOTKEY_ID_REGION,
                                            "",
                                        ) {
                                            self.settings.screenshot_hotkey.clear();
                                            region_unbound = true;
                                        } else {
                                            unbind_failed = true;
                                        }
                                    }
                                    if matches!(
                                        crate::screenshot::parse_hotkey(
                                            &self.settings.screenshot_full_hotkey,
                                        ),
                                        Some((m, 0x2C))
                                            if m == (MOD_NOREPEAT | MOD_CONTROL)
                                                || m == MOD_NOREPEAT
                                    ) {
                                        if crate::screenshot::bind_shortcut(
                                            main_hwnd,
                                            crate::screenshot::HOTKEY_ID_FULL,
                                            "",
                                        ) {
                                            self.settings.screenshot_full_hotkey.clear();
                                            full_unbound = true;
                                        } else {
                                            unbind_failed = true;
                                        }
                                    }
                                    self.commit_settings();
                                    self.set_toast(if unbind_failed {
                                        i18n::tr(
                                            lang,
                                            "Системный PrtSc восстановлен, но не удалось освободить хоткей скриншота",
                                            "System PrtSc restored, but failed to release screenshot hotkey",
                                        )
                                    } else if region_unbound {
                                        i18n::tr(
                                            lang,
                                            "Системный PrtSc восстановлен; PrtSc отвязан (Alt + Shift + S занят)",
                                            "System PrtSc restored; PrintScreen unbound (Alt + Shift + S is unavailable)",
                                        )
                                    } else if region_reset_default {
                                        i18n::tr(
                                            lang,
                                            "Системный PrtSc восстановлен; хоткей области сброшен на Alt + Shift + S",
                                            "System PrtSc restored; area hotkey reset to Alt + Shift + S",
                                        )
                                    } else if full_unbound {
                                        i18n::tr(
                                            lang,
                                            "Системный PrtSc восстановлен; Ctrl + PrtSc отвязан",
                                            "System PrtSc restored; Ctrl + PrtSc unbound",
                                        )
                                    } else {
                                        i18n::tr(
                                            lang,
                                            "Системное срабатывание PrtSc восстановлено",
                                            "System PrtSc behavior restored",
                                        )
                                    });
                                }
                                Err(err) => {
                                    self.settings.disable_system_prtsc =
                                        crate::win_monitor::is_system_prtsc_disabled();
                                    self.set_toast(match lang {
                                        Lang::Ru => format!("Не удалось изменить реестр: {err}"),
                                        Lang::En => format!("Failed to update Registry: {err}"),
                                    });
                                }
                            }
                        }
                    }
                    let (sep_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(sep_r, 0.0, pal.border);
                    ui.add_space(10.0);
                }

                let region_busy = !self.settings.screenshot_hotkey.is_empty()
                    && !crate::screenshot::registered(crate::screenshot::HOTKEY_ID_REGION);
                let full_busy = !self.settings.screenshot_full_hotkey.is_empty()
                    && !crate::screenshot::registered(crate::screenshot::HOTKEY_ID_FULL);
                // Region hotkey
                self.search.anchor(ui, K::Region);
                tg_centered_row(ui, 34.0, |ui| {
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
                            self.assign_shortcut(RecordingHotkey::Region,String::new());
                        }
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
                            if is_rec {
                                BtnKind::Primary
                            } else if region_busy {
                                BtnKind::DangerSoft
                            } else {
                                BtnKind::Secondary
                            },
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
                self.search.anchor(ui, K::Full);
                tg_centered_row(ui, 34.0, |ui| {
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
                            self.assign_shortcut(RecordingHotkey::Full,String::new());
                        }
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
                            if is_rec {
                                BtnKind::Primary
                            } else if full_busy {
                                BtnKind::DangerSoft
                            } else {
                                BtnKind::Secondary
                            },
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
                if region_busy || full_busy {
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::tr(
                                lang,
                                "Красное сочетание занято системой или другой программой. Pixel Pal подключит его, когда оно освободится.",
                                "The red shortcut is in use by the system or another app. Pixel Pal will enable it once it is free.",
                            ))
                            .size(12.0)
                            .color(pal.danger),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                }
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
                ui.add_space(10.0);
                let (sep_r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(10.0);

                let btn_label = if cfg!(target_os = "macos") { i18n::mac_text(lang,"keyboard") } else { i18n::tr(lang, "Настройки Windows →", "Windows Settings →") };
                let btn_galley = ui.painter().layout_no_wrap(
                    btn_label.to_string(),
                    egui::FontId::proportional(13.5),
                    pal.ink,
                );
                let btn_w = (btn_galley.size().x + 32.0).max(88.0);
                let text_w = (ui.available_width() - btn_w - 14.0).max(160.0);

                tg_centered_row(ui, 34.0, |ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(text_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_width(text_w);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(if cfg!(target_os = "macos") { i18n::mac_text(lang,"keys") } else { i18n::tr(
                                        lang,
                                        "Чтобы назначить PrtSc, выключи перехват этой клавиши в параметрах клавиатуры Windows.",
                                        "To bind PrintScreen, disable the PrintScreen capture shortcut in Windows Keyboard settings.",
                                    ) })
                                    .size(12.0)
                                    .color(pal.ink_muted),
                                )
                                .wrap(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if tg_capsule_btn(ui, pal, btn_label, BtnKind::Secondary, true).clicked() {
                            let _ = crate::win_monitor::open_windows_keyboard_settings();
                        }
                    });
                });
            },
        );

        self.search.anchor(ui, K::Editor);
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
    }

    // ========================================================================
    // General and appearance
    // ========================================================================
    fn ui_general_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(ui, pal, K::General.text(lang), K::GeneralDesc.text(lang));
        let mut changed = false;
        let mut autostart_changed = false;
        tg_card(ui, pal, K::StartupAudio.text(lang), "", |_| {}, |ui| {
            self.search.anchor(ui, K::Startup);
            if tg_switch_row(
                ui,
                pal,
                if cfg!(target_os = "macos") { i18n::mac_text(lang,"login") } else { i18n::tr(lang, "Запускать вместе с Windows", "Start with Windows") },
                i18n::tr(
                    lang,
                    "Добавляет Pixel Pal в автозагрузку текущего пользователя",
                    "Adds Pixel Pal to current user startup",
                ),
                &mut self.settings.autostart,
                false,
            ) {
                changed = true;
                autostart_changed = true;
            }
            self.search.anchor(ui, K::Sound);
            changed |= tg_switch_row(
                ui,
                pal,
                i18n::tr(lang, "Звуковые сигналы", "Sound effects"),
                i18n::tr(
                    lang,
                    "Установите 0 %, чтобы отключить отдельный тип звука",
                    "Set a volume to 0% to mute that type of sound",
                ),
                &mut self.settings.sound_enabled,
                true,
            );
            if self.settings.sound_enabled {
                for (label, volume) in [
                    (i18n::tr(lang, "Удары и отскоки", "Impacts and bounces"),
                        &mut self.settings.impact_volume),
                    (i18n::tr(lang, "Уведомления и напоминания", "Notifications and reminders"),
                        &mut self.settings.notification_volume),
                    (i18n::tr(lang, "Клики", "Clicks"), &mut self.settings.click_volume),
                ] {
                    changed |= tg_slider_row_u32(ui, pal, label, volume, 0..=100, "%");
                }
            }
        });
        if autostart_changed {
            let _ = crate::win_monitor::set_autostart(self.settings.autostart);
        }
        if changed {
            self.commit_settings();
        }
        tg_card(ui, pal, K::Interface.text(lang), "", |_| {}, |ui| {
            self.search.anchor(ui, K::Theme);
            let theme_lbl = match self.settings.theme.as_str() {
                "dark" => i18n::tr(lang, "Тема: тёмная", "Theme: Dark"),
                "light" => i18n::tr(lang, "Тема: светлая", "Theme: Light"),
                _ => i18n::tr(lang, "Тема: как в системе", "Theme: System"),
            };
            if interface_button(ui, pal, NavIcon::Theme, theme_lbl) {
                self.settings.theme = match self.settings.theme.as_str() {
                    "system" => "dark".to_string(),
                    "dark" => "light".to_string(),
                    _ => "system".to_string(),
                };
                self.commit_settings();
            }
            ui.add_space(4.0);

            self.search.anchor(ui, K::Language);
            let lang_lbl = i18n::tr(lang, "Язык: Русский", "Language: English");
            if interface_button(ui, pal, NavIcon::Lang, lang_lbl) {
                self.settings.language = if self.settings.language == "en" {
                    "ru".to_string()
                } else {
                    "en".to_string()
                };
                self.commit_settings();
            }
        });
    }

    fn ui_system_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(
            ui,
            pal,
            K::System.text(lang),
            i18n::tr(
                lang,
                "Компаньона можно перетаскивать мышкой в любое место и менять размер через Ctrl + колесо мыши.",
                "Drag Pixel Pal anywhere on screen and resize smoothly with Ctrl + Mouse Wheel.",
            ),
        );

        let mut changed = false;
        let mut reset_pos = false;

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Отображение и поведение", "Appearance & Behavior"),
            "",
            |_| {},
            |ui| {
                let scale_pct = format!("{}%", (self.settings.scale * 100.0).round() as i32);
                self.search.anchor(ui, K::Size);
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
                self.search.anchor(ui, K::Opacity);
                changed |= tg_slider_row_f64(
                    ui,
                    pal,
                    i18n::tr(lang, "Непрозрачность", "Opacity"),
                    &mut self.settings.opacity,
                    0.25..=1.0,
                    0.05,
                    op_pct,
                );
                let delay_lbl = if self.settings.radial_hover_delay_ms == 0 {
                    i18n::tr(lang, "Сразу", "Instant").to_string()
                } else if lang == Lang::En {
                    format!("{} ms", self.settings.radial_hover_delay_ms)
                } else {
                    format!("{} мс", self.settings.radial_hover_delay_ms)
                };
                self.search.anchor(ui, K::HoverDelay);
                let mut delay_f = self.settings.radial_hover_delay_ms as f64;
                if tg_slider_row_f64(
                    ui,
                    pal,
                    i18n::tr(lang, "Задержка всплывающего меню", "Hover menu delay"),
                    &mut delay_f,
                    0.0..=1500.0,
                    50.0,
                    delay_lbl,
                ) {
                    self.settings.radial_hover_delay_ms = (delay_f.round() as u32).min(1500);
                    changed = true;
                }

                self.search.anchor(ui, K::Eyes);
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
                self.search.anchor(ui, K::Motion);
                let mut level = self.settings.motion_level.min(3) as f64;
                let label = [
                    i18n::tr(lang, "Спокойный", "Calm"),
                    i18n::tr(lang, "Естественный", "Natural"),
                    i18n::tr(lang, "Живой", "Lively"),
                    i18n::tr(lang, "Гиперактивный", "Hyperactive"),
                ][level as usize];
                if tg_slider_row_f64(ui, pal, i18n::tr(lang, "Активность питомца", "Pet activity"),
                    &mut level, 0.0..=3.0, 1.0, label.to_owned()) {
                    self.settings.motion_level = level.round() as u8;
                    changed = true;
                }
                changed |= tg_switch_row(ui, pal,
                    i18n::tr(lang, "Снижать активность во время работы", "Reduce activity while working"),
                    i18n::tr(lang, "Более спокойные движения при работе, звонках и видео", "Gentler motion during work, calls and videos"),
                    &mut self.settings.motion_auto, true);
                changed |= tg_switch_row(ui, pal,
                    i18n::tr(lang, "Реагировать на поглаживание", "React to petting"),
                    i18n::tr(lang, "Проведи курсором по питомцу туда и обратно", "Move the pointer back and forth over your pet"),
                    &mut self.settings.motion_petting, true);
                self.search.anchor(ui, K::Dock);
                changed |= tg_switch_row(
                    ui,
                    pal,
                    if cfg!(target_os = "macos") { i18n::mac_text(lang,"dock") } else { i18n::tr(lang, "Стоять на панели задач", "Stand on the Taskbar") },
                    if cfg!(target_os = "macos") { i18n::mac_text(lang,"dock_hint") } else { i18n::tr(
                        lang,
                        "Питомец стоит прямо на нижней панели (если поднять и отпустить — падает обратно)",
                        "Keeps the companion perched on the Windows taskbar (lift and drop to watch it fall back down)",
                    ) },
                    &mut self.settings.dock_to_taskbar,
                    true,
                );
                self.search.anchor(ui, K::Hide);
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

                self.search.anchor(ui, K::Center);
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
                let gap = 18.0;
                let left_w = (total_w - prev_w - gap).max(200.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // Left column: main toggle + refresh interval
                    ui.allocate_ui_with_layout(
                        Vec2::new(left_w, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.set_width(left_w);
                            self.search.anchor(ui, K::Hud);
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
                            self.search.anchor(ui, K::Refresh);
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

                    ui.add_space(gap);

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
                                    Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)),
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
                                    Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)),
                                );
                                p.line_segment(
                                    [Pos2::new(cx, by + 6.0), Pos2::new(cx + 6.0, by)],
                                    Stroke::new(2.0_f32, Color32::from_rgb(56, 189, 248)),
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
                // Exact 2-column metric grid matching .monitor-metrics-grid in settings.css (flush, zero overflow)
                let col_gap = 16.0;
                let col_w = ((ui.available_width() - col_gap) * 0.5).max(160.0);
                let mut m = self.settings.sys_monitor_metrics.clone();
                let mut row_pair = |ui: &mut egui::Ui,
                                    a: (&str, &str, &mut bool),
                                    b: Option<(&str, &str, &mut bool)>,
                                    sep: bool| {
                    if sep {
                        let (sr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                        ui.painter().rect_filled(sr, 0.0, pal.border);
                        ui.add_space(10.0);
                    }
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.allocate_ui_with_layout(Vec2::new(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.set_width(col_w);
                            changed |= tg_switch_row(ui, pal, a.0, a.1, a.2, false);
                        });
                        ui.add_space(col_gap);
                        if let Some(b) = b {
                            ui.allocate_ui_with_layout(Vec2::new(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.set_width(col_w);
                                changed |= tg_switch_row(ui, pal, b.0, b.1, b.2, false);
                            });
                        }
                    });
                };

                self.search.anchor(ui, K::Cpu);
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
                self.search.anchor(ui, K::Gpu);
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
                self.search.anchor(ui, K::Disk);
                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Диск (чтение / запись)", "Disk I/O (Read / Write)"),
                        i18n::tr(lang, "Текущая скорость чтения и записи дисков (МБ/с)", "Current disk read and write throughput (MB/s)"),
                        &mut m.disk_io,
                    ),
                    Some((
                        i18n::tr(lang, "Место на диске", "Disk Space"),
                        i18n::tr(lang, "Занятость и свободное место выбранных дисков", "Usage percentage and free space on selected drives"),
                        &mut m.disk_space,
                    )),
                    true,
                );
                self.search.anchor(ui, K::Battery);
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
                self.search.anchor(ui, K::Uptime);
                row_pair(
                    ui,
                    (
                        i18n::tr(lang, "Время работы (Uptime)", "System Uptime"),
                        if cfg!(target_os = "macos") { i18n::mac_text(lang,"uptime") } else { i18n::tr(lang, "Сколько прошло с запуска Windows", "Time elapsed since Windows booted") },
                        &mut m.uptime,
                    ),
                    None,
                    true,
                );
                self.settings.sys_monitor_metrics = m;

                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep_r, 0.0, pal.border);
                ui.add_space(12.0);
                self.search.anchor(ui, K::Drive);
                ui.label(
                    RichText::new(i18n::tr(
                        lang,
                        "Диски для проверки свободного места",
                        "Drives for disk space",
                    ))
                    .size(13.5)
                    .color(pal.ink),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(i18n::tr(
                        lang,
                        "Можно выбрать один или несколько дисков — для каждого появится своя строка в мониторе",
                        "Select one or more drives — each gets its own row in the monitor",
                    ))
                    .size(12.0)
                    .color(pal.ink_muted),
                );
                ui.add_space(8.0);

                let mut selected_disks = self.settings.effective_sys_monitor_disks();
                let mut available_drives = self.local_drives.clone();
                for d in &selected_disks {
                    if !available_drives.contains(d) {
                        available_drives.push(d.clone());
                    }
                }
                if available_drives.is_empty() {
                    available_drives.push("C:".to_string());
                }

                let mut disks_changed = false;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    for drive in &available_drives {
                        let is_sel = selected_disks.contains(drive);
                        if tg_toggle_chip(ui, pal, drive, is_sel).clicked() {
                            if is_sel {
                                if selected_disks.len() > 1 {
                                    selected_disks.retain(|d| d != drive);
                                    disks_changed = true;
                                }
                            } else {
                                selected_disks.push(drive.clone());
                                disks_changed = true;
                            }
                        }
                    }
                    if available_drives.len() > 1 && selected_disks.len() < available_drives.len()
                        && tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Выбрать все", "Select all"),
                            BtnKind::Secondary,
                            true,
                        )
                        .clicked()
                        {
                            selected_disks = available_drives.clone();
                            disks_changed = true;
                        }
                });
                if disks_changed {
                    let ordered: Vec<String> = available_drives
                        .iter()
                        .filter(|d| selected_disks.contains(*d))
                        .cloned()
                        .collect();
                    let next_disks = if ordered.is_empty() {
                        selected_disks
                    } else {
                        ordered
                    };
                    self.settings.sys_monitor_disk = next_disks[0].clone();
                    self.settings.sys_monitor_disks = next_disks;
                    changed = true;
                }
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
        let history = &self.daily_stats.history;
        let lang_code = lang.as_str();

        // Card 1: Today
        let mut do_share_daily_card = false;
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Сегодня", "Today"),
            &format_day_label(&today.date, lang_code),
            |ui| {
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Поделиться карточкой дня (PNG)", "Share Daily Card (PNG)"),
                    BtnKind::Primary,
                    true,
                )
                .clicked()
                {
                    do_share_daily_card = true;
                }
            },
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
                    ui.spacing_mut().item_spacing.x = 0.0;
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
                                ui.spacing_mut().item_spacing.x = 8.0;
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
                    let r_px = (bar_rect.width() - w_px).max(0.0);
                    let has_w = w_px > 0.5;
                    let has_r = r_px > 0.5;
                    if has_w {
                        p.rect_filled(
                            Rect::from_min_size(bar_rect.min, Vec2::new(w_px, bar_rect.height())),
                            CornerRadius {
                                nw: 4,
                                sw: 4,
                                ne: if has_r { 0 } else { 4 },
                                se: if has_r { 0 } else { 4 },
                            },
                            pal.accent,
                        );
                    }
                    if has_r {
                        p.rect_filled(
                            Rect::from_min_size(
                                Pos2::new(bar_rect.left() + w_px, bar_rect.top()),
                                Vec2::new(r_px, bar_rect.height()),
                            ),
                            CornerRadius {
                                nw: if has_w { 0 } else { 4 },
                                sw: if has_w { 0 } else { 4 },
                                ne: 4,
                                se: 4,
                            },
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

        let mut changed = false;
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Сводка дня", "Daily summary"),
            "",
            |_| {},
            |ui| {
                self.search.anchor(ui, K::Summary);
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
                self.search.anchor(ui, K::SummaryTime);
                let time_trimmed = self.settings.daily_summary_time.trim();
                let time_invalid = !time_trimmed.is_empty() && !is_valid_hhmm(time_trimmed);
                tg_centered_row(ui, 36.0, |ui| {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Время сводки (ЧЧ:ММ)", "Summary time (HH:MM)"))
                            .size(13.5)
                            .color(pal.ink_secondary),
                    );
                    ui.add_space(6.0);
                    if tg_text_input(
                        ui,
                        pal,
                        "tg_daily_summary_time",
                        &mut self.settings.daily_summary_time,
                        88.0,
                        "18:00",
                        egui::FontId::monospace(14.0),
                        Align::Center,
                        Some(5),
                        time_invalid,
                    )
                    .changed()
                    {
                        changed = true;
                    }
                });
            },
        );

        self.search.anchor(ui, K::History);
        tg_card(
            ui, pal, i18n::tr(lang, "История активности", "Activity history"), "",
            |_| {},
            |ui| {
                let Some((from,until)) = self.period.show(ui,pal,lang,chrono::Local::now().date_naive()) else {return};
                let history: Vec<_> = std::iter::once(&today)
                    .filter(|d| d.work_sec + d.rest_sec > 0 || d.breaks > 0)
                    .chain(history.iter())
                    .filter(|d| d.date >= from && d.date <= until)
                    .collect();
                ui.add_space(8.);
                ui.label(RichText::new(match lang {
                    Lang::Ru => format!("Активных дней за период: {}", history.len()),
                    Lang::En => format!("Active days in range: {}", history.len()),
                }).color(pal.ink_secondary));
                let all_work: u64 = history.iter().map(|d| d.work_sec).sum::<u64>();
                let all_rest: u64 = history.iter().map(|d| d.rest_sec).sum::<u64>();
                let all_breaks: u32 = history.iter().map(|d| d.breaks).sum::<u32>();
                ui.horizontal_wrapped(|ui| {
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
                ui.add_space(10.);
                if history.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(i18n::tr(
                                lang,
                                "За этот период нет активности.",
                                "No activity in this range.",
                            ))
                            .size(13.0)
                            .color(pal.ink_muted),
                        )
                        .wrap(),
                    );
                } else {
                    let id = ui.make_persistent_id("stats_last_range");
                    let range = (from,until);
                    let reset_scroll = ui.data_mut(|data| {
                        let last = data.get_temp::<(String,String)>(id);
                        let changed = last.as_ref() != Some(&range);
                        if changed { data.insert_temp(id,range); }
                        changed
                    });
                    let mut area = egui::ScrollArea::vertical().id_salt("activity_history");
                    if reset_scroll {area = area.vertical_scroll_offset(0.);}
                    area
                        .max_height(380.0)
                        .auto_shrink([false, true])
                        .show_rows(ui, 58., history.len(), |ui, rows| {
                            for idx in rows {
                                let day = &history[idx];
                                ui.allocate_ui_with_layout(
                                    Vec2::new((ui.available_width() - 12.).max(60.), 58.),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.set_min_height(58.);
                                        if idx > 0 {
                                            ui.add_space(2.0);
                                            let (sr, _) = ui.allocate_exact_size(
                                                Vec2::new(ui.available_width(), 1.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(sr, 0.0, pal.border);
                                            ui.add_space(4.0);
                                        }

                                        let mut lbl = format_day_label(&day.date, lang_code);
                                        if day.date.get(..4) != today.date.get(..4) {
                                            if let Some(year) = day.date.get(..4) {
                                                lbl.push(' ');
                                                lbl.push_str(year);
                                            }
                                        }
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
                                                    ui.label(
                                                        RichText::new("·").size(12.5).color(pal.ink_muted),
                                                    );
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
                                            let r_px = (br.width() - w_px).max(0.0);
                                            let has_w = w_px > 0.5;
                                            let has_r = r_px > 0.5;
                                            if has_w {
                                                p.rect_filled(
                                                    Rect::from_min_size(br.min, Vec2::new(w_px, br.height())),
                                                    CornerRadius {
                                                        nw: 2,
                                                        sw: 2,
                                                        ne: if has_r { 0 } else { 2 },
                                                        se: if has_r { 0 } else { 2 },
                                                    },
                                                    pal.accent,
                                                );
                                            }
                                            if has_r {
                                                p.rect_filled(
                                                    Rect::from_min_size(
                                                        Pos2::new(br.left() + w_px, br.top()),
                                                        Vec2::new(r_px, br.height()),
                                                    ),
                                                    CornerRadius {
                                                        nw: if has_w { 0 } else { 2 },
                                                        sw: if has_w { 0 } else { 2 },
                                                        ne: 2,
                                                        se: 2,
                                                    },
                                                    pal.success,
                                                );
                                            }
                                        }
                                    },
                                );
                            }
                        });
                }
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(i18n::tr(
                            lang,
                            "Работа: активность за последнюю минуту. Отдых: простой после начала работы (до 1 ч за раз). Перерыв засчитывается после 5+ мин работы и отхода на время сброса (или через кнопку «Перерыв»).",
                            "Work: input within the last minute. Rest: idle time after starting work (capped at 1h per stretch). A break counts after 5+ min of work and stepping away past the idle threshold (or via the \"Break\" button).",
                        ))
                        .size(12.0)
                        .color(pal.ink_muted),
                    )
                    .wrap(),
                );
            },
        );

        if do_share_daily_card {
            self.bus.send(AppEvent::CopyDailyCard);
            self.set_toast(i18n::tr(
                lang,
                "Карточка дня скопирована в буфер обмена!",
                "Daily card copied to clipboard!",
            ));
        }
        if changed { self.commit_settings(); }
    }

    fn commit_achievements(&mut self) {
        achievements::sync_legacy_fields(&mut self.achievements);
        let _ = storage::save_achievements(&self.achievements);
        self.bus
            .send(AppEvent::AchievementsUpdated(self.achievements.clone()));
        self.dirty = true;
    }

    // ========================================================================
    // Achievements (rank header, 10 expandable branches, 12 secret cards)
    // ========================================================================
    fn ui_achievements_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        let mut equip_item_id: Option<String> = None;
        let mut unequip_slot_act: Option<EquipSlot> = None;
        let mut open_wardrobe = false;
        let mut enable_dock = false;

        let pts = achievements::total_points(&self.achievements);
        let rank = achievements::friendship_rank(&self.achievements);
        let next_rank = rank.next();

        // --- 1. Friendship Rank Banner ---
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Ранг дружбы", "Friendship Rank"),
            "",
            |ui| {
                if tg_capsule_btn(
                    ui,
                    pal,
                    i18n::tr(lang, "Гардероб →", "Wardrobe →"),
                    BtnKind::Secondary,
                    true,
                )
                .clicked()
                {
                    open_wardrobe = true;
                }
            },
            |ui| {
                let rank_col = match rank {
                    achievements::FriendshipRank::Legend => Color32::from_rgb(251, 191, 36),
                    achievements::FriendshipRank::BestFriend => Color32::from_rgb(192, 132, 252),
                    achievements::FriendshipRank::Friend => pal.primary,
                    achievements::FriendshipRank::Buddy => pal.success,
                    _ => pal.ink,
                };
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(rank.title(lang.as_str()))
                            .size(18.0)
                            .strong()
                            .color(rank_col),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let pts_txt = if lang == Lang::En {
                            format!("{pts} / {} pts", achievements::MAX_RANK_POINTS)
                        } else {
                            format!("{pts} / {} очк.", achievements::MAX_RANK_POINTS)
                        };
                        ui.label(RichText::new(pts_txt).size(13.0).strong().color(pal.ink_secondary));
                    });
                });
                ui.add_space(6.0);

                let (frac, next_line) = if let Some(nr) = next_rank {
                    let cur_floor = rank.min_points();
                    let span = (nr.min_points() - cur_floor).max(1) as f32;
                    let f = ((pts.saturating_sub(cur_floor)) as f32 / span).clamp(0.0, 1.0);
                    let rem = nr.min_points().saturating_sub(pts);
                    let lbl = match lang {
                        Lang::Ru => format!(
                            "До ранга «{}» ещё {rem} очк. — откроет: {}",
                            nr.title("ru"),
                            nr.unlocks_desc("ru")
                        ),
                        Lang::En => format!(
                            "{rem} pts to \"{}\" — unlocks: {}",
                            nr.title("en"),
                            nr.unlocks_desc("en")
                        ),
                    };
                    (f, lbl)
                } else {
                    (
                        1.0,
                        match lang {
                            Lang::Ru => format!("Максимальный ранг! Открыто: {}", rank.unlocks_desc("ru")),
                            Lang::En => format!("Max rank reached! Unlocked: {}", rank.unlocks_desc("en")),
                        },
                    )
                };

                let (bar_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
                ui.painter().rect_filled(
                    bar_r,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(148, 163, 184, 56),
                );
                if frac > 0.0 {
                    let fill_r = Rect::from_min_size(bar_r.min, Vec2::new((bar_r.width() * frac).max(8.0), 8.0));
                    ui.painter().rect_filled(
                        fill_r,
                        CornerRadius::same(4),
                        if next_rank.is_none() { Color32::from_rgb(251, 191, 36) } else { pal.primary },
                    );
                }
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(RichText::new(next_line).size(12.0).color(pal.ink_secondary)).wrap(),
                );
                if rank != achievements::FriendshipRank::None && next_rank.is_some() {
                    ui.add_space(2.0);
                    let unlocked_now = match lang {
                        Lang::Ru => format!("Уже открыто: {}", rank.unlocks_desc("ru")),
                        Lang::En => format!("Unlocked: {}", rank.unlocks_desc("en")),
                    };
                    ui.add(
                        egui::Label::new(RichText::new(unlocked_now).size(11.5).color(pal.ink_muted)).wrap(),
                    );
                }
            },
        );
        ui.add_space(12.0);

        // --- 2. 10 Achievement Branches ---
        let unlocked_tiers: u32 = BRANCHES
            .iter()
            .map(|b| achievements::branch_level(&self.achievements, b.id) as u32)
            .sum();
        let branches_sub = if lang == Lang::En {
            format!("{unlocked_tiers} / 48 tiers — click a card to expand all levels")
        } else {
            format!("{unlocked_tiers} / 48 уровней — нажми на карточку, чтобы раскрыть все ступени")
        };

        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Ветки достижений", "Achievement Branches"),
            &branches_sub,
            |_| {},
            |ui| {
                let gap = 12.0;
                let card_w = ((ui.available_width() - gap) * 0.5).max(180.0);
                let inner_w = (card_w - 24.0).max(120.0);
                let title_w = (inner_w - 62.0 - 10.0).max(80.0);

                for (row_idx, pair) in BRANCHES.chunks(2).enumerate() {
                    if row_idx > 0 {
                        ui.add_space(gap);
                    }
                    let mut toggle_expand: Option<&'static str> = None;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (col_idx, def) in pair.iter().enumerate() {
                            if col_idx > 0 {
                                ui.add_space(gap);
                            }
                            let lvl = achievements::branch_level(&self.achievements, def.id);
                            let maxed = lvl >= def.max_level();
                            let next_tier = def.next_tier(lvl);
                            let preview_tier = next_tier.unwrap_or_else(|| def.tiers.last().unwrap());
                            let preview_item = achievements::item_by_id(preview_tier.reward);
                            let is_expanded = self.expanded_branch == Some(def.id);

                            let border = if is_expanded {
                                Stroke::new(1.5_f32, pal.primary)
                            } else if lvl > 0 {
                                Stroke::new(1.5_f32, pal.primary.gamma_multiply(0.45))
                            } else {
                                Stroke::new(1.5_f32, pal.border)
                            };

                            let frame_resp = egui::Frame::NONE
                                .fill(if is_expanded { pal.accent_soft } else { pal.field_bg })
                                .stroke(border)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.set_width(inner_w);
                                    ui.set_min_height(132.0);
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            let (pr, _) = ui.allocate_exact_size(Vec2::new(62.0, 56.0), Sense::hover());
                                            if ui.is_rect_visible(pr) {
                                                let tex = self.ensure_acc_thumb(preview_tier.reward, maxed);
                                                ui.painter().rect_filled(
                                                    pr,
                                                    CornerRadius::same(10),
                                                    Color32::from_rgba_unmultiplied(15, 23, 42, 145),
                                                );
                                                ui.painter().image(
                                                    tex.id(),
                                                    pr,
                                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                    Color32::WHITE,
                                                );
                                            }
                                            ui.add_space(2.0);
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(title_w, 56.0),
                                                Layout::top_down(Align::LEFT),
                                                |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(def.title(lang.as_str()))
                                                                .size(13.5)
                                                                .strong()
                                                                .color(pal.ink),
                                                        );
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            let tier_txt = achievements::Tier::from_level(lvl)
                                                                .map(|t| t.label(lang.as_str()))
                                                                .unwrap_or("—");
                                                            let tier_col = achievements::Tier::from_level(lvl)
                                                                .map(|t| {
                                                                    let [r, g, b] = t.color_rgb();
                                                                    Color32::from_rgb(r, g, b)
                                                                })
                                                                .unwrap_or(pal.ink_muted);
                                                            ui.label(RichText::new(tier_txt).size(11.0).strong().color(tier_col));
                                                        });
                                                    });
                                                    let prize_name = preview_item
                                                        .map(|i| i.name(lang.as_str()))
                                                        .unwrap_or(preview_tier.reward);
                                                    let prize_lbl = if maxed {
                                                        format!("• {prize_name}")
                                                    } else if lang == Lang::En {
                                                        format!("Next: {prize_name}")
                                                    } else {
                                                        format!("Приз: {prize_name}")
                                                    };
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(prize_lbl).size(11.5).color(pal.primary),
                                                        )
                                                        .wrap(),
                                                    );
                                                },
                                            );
                                        });
                                        ui.add_space(8.0);

                                        // 5-segment (or 3-segment for Night Owl) progress bar
                                        let segs = def.tiers.len();
                                        let seg_gap = 4.0;
                                        let seg_w = ((inner_w - seg_gap * (segs.saturating_sub(1) as f32)) / segs as f32).max(12.0);
                                        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(inner_w, 7.0), Sense::hover());
                                        if ui.is_rect_visible(bar_rect) {
                                            for (si, td) in def.tiers.iter().enumerate() {
                                                let sx = bar_rect.min.x + si as f32 * (seg_w + seg_gap);
                                                let sr = Rect::from_min_size(Pos2::new(sx, bar_rect.min.y), Vec2::new(seg_w, 7.0));
                                                ui.painter().rect_filled(
                                                    sr,
                                                    CornerRadius::same(3),
                                                    Color32::from_rgba_unmultiplied(148, 163, 184, 52),
                                                );
                                                let [r, g, b] = td.tier.color_rgb();
                                                let col = Color32::from_rgb(r, g, b);
                                                if lvl >= td.tier.level() {
                                                    ui.painter().rect_filled(sr, CornerRadius::same(3), col);
                                                } else if lvl + 1 == td.tier.level() {
                                                    let cur = def.metric_for_tier(&self.achievements.stats, td.tier);
                                                    let f = (cur as f32 / td.target.max(1) as f32).clamp(0.0, 1.0);
                                                    if f > 0.01 {
                                                        let fr = Rect::from_min_size(sr.min, Vec2::new((sr.width() * f).max(4.0), 7.0));
                                                        ui.painter().rect_filled(fr, CornerRadius::same(3), col.gamma_multiply(0.85));
                                                    }
                                                }
                                            }
                                        }
                                        ui.add_space(6.0);

                                        // Progress & remaining row
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(def.format_progress(&self.achievements.stats, lvl, lang.as_str()))
                                                    .size(11.5)
                                                    .color(pal.ink_secondary),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if let Some(rem_txt) = def.format_remaining(&self.achievements.stats, lvl, lang.as_str()) {
                                                    ui.label(
                                                        RichText::new(rem_txt)
                                                            .size(11.0)
                                                            .color(pal.ink_muted),
                                                    );
                                                } else {
                                                    let (chk_r, _) = ui.allocate_exact_size(
                                                        Vec2::new(10.0, 10.0),
                                                        Sense::hover(),
                                                    );
                                                    let c = chk_r.center();
                                                    let st = Stroke::new(1.6_f32, pal.success);
                                                    ui.painter().line_segment(
                                                        [Pos2::new(c.x - 3.2, c.y + 0.2), Pos2::new(c.x - 1.0, c.y + 2.5)],
                                                        st,
                                                    );
                                                    ui.painter().line_segment(
                                                        [Pos2::new(c.x - 1.0, c.y + 2.5), Pos2::new(c.x + 3.4, c.y - 2.3)],
                                                        st,
                                                    );
                                                    ui.label(
                                                        RichText::new(i18n::tr(lang, "Максимум", "Maxed"))
                                                            .size(11.0)
                                                            .color(pal.success),
                                                    );
                                                }
                                            });
                                        });

                                        // Astronaut hint when taskbar dock is disabled
                                        if def.id == "astronaut" && !self.settings.dock_to_taskbar {
                                            ui.add_space(4.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new(i18n::tr(
                                                        lang,
                                                        "Полёт работает с прилипанием к панели задач.",
                                                        "Throws require taskbar docking.",
                                                    ))
                                                    .size(11.0)
                                                    .color(Color32::from_rgb(251, 191, 36)),
                                                );
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(i18n::tr(lang, "Включить", "Enable"))
                                                                .size(11.0)
                                                                .color(pal.primary),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    enable_dock = true;
                                                }
                                            });
                                        }
                                    });
                                });
                            let click = ui
                                .interact(
                                    frame_resp.response.rect,
                                    ui.id().with(("branch_card", def.id)),
                                    Sense::click(),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if click.clicked() && !enable_dock {
                                toggle_expand = Some(def.id);
                            }
                        }
                    });

                    if let Some(tid) = toggle_expand {
                        self.expanded_branch = if self.expanded_branch == Some(tid) { None } else { Some(tid) };
                    }

                    // Expanded tier breakdown right below the row
                    if let Some(exp_def) = pair.iter().find(|b| Some(b.id) == self.expanded_branch) {
                        ui.add_space(8.0);
                        let lvl = achievements::branch_level(&self.achievements, exp_def.id);
                        egui::Frame::NONE
                            .fill(pal.surface_sunken)
                            .stroke(Stroke::new(1.0_f32, pal.primary.gamma_multiply(0.5)))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(exp_def.title(lang.as_str()))
                                            .size(13.5)
                                            .strong()
                                            .color(pal.ink),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("— {}", exp_def.desc(lang.as_str())))
                                                .size(12.0)
                                                .color(pal.ink_secondary),
                                        )
                                        .wrap(),
                                    );
                                });
                                ui.add_space(8.0);
                                let tier_row_avail = ui.available_width();
                                let tier_item_max_w = (tier_row_avail - 76.0 - 92.0 - 110.0).max(84.0);
                                for td in exp_def.tiers {
                                    let done = lvl >= td.tier.level();
                                    let item = achievements::item_by_id(td.reward);
                                    let equipped = item
                                        .map(|it| achievements::equipped_in(&self.achievements, it.slot) == Some(it.id))
                                        .unwrap_or(false);
                                    let [r, g, b] = td.tier.color_rgb();
                                    let tcol = Color32::from_rgb(r, g, b);
                                    ui.horizontal(|ui| {
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(76.0, 22.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(td.tier.label(lang.as_str()))
                                                        .size(12.0)
                                                        .strong()
                                                        .color(if done { tcol } else { pal.ink_muted }),
                                                );
                                            },
                                        );
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(92.0, 22.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(achievements::BranchDef::format_value(
                                                        td.target,
                                                        td.unit,
                                                        lang.as_str(),
                                                    ))
                                                    .size(12.0)
                                                    .color(pal.ink_secondary),
                                                );
                                            },
                                        );
                                        let slot_lbl = item.map(|i| i.slot.label(lang.as_str())).unwrap_or("");
                                        let name_lbl = item.map(|i| i.name(lang.as_str())).unwrap_or(td.reward);
                                        let full_lbl = format!("{name_lbl} ({slot_lbl})");
                                        let (disp_lbl, trunc) = truncate_text_to_width(
                                            ui.painter(),
                                            &full_lbl,
                                            egui::FontId::proportional(12.0),
                                            tier_item_max_w,
                                        );
                                        let lbl_resp = ui.label(
                                            RichText::new(disp_lbl)
                                                .size(12.0)
                                                .color(if done { pal.ink } else { pal.ink_muted }),
                                        );
                                        if trunc {
                                            lbl_resp.on_hover_text(&full_lbl);
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if done {
                                                if let Some(it) = item {
                                                    let btn_lbl = if equipped {
                                                        i18n::tr(lang, "Снять", "Unequip")
                                                    } else {
                                                        i18n::tr(lang, "Надеть", "Equip")
                                                    };
                                                    if tg_capsule_btn(
                                                        ui,
                                                        pal,
                                                        btn_lbl,
                                                        if equipped { BtnKind::Secondary } else { BtnKind::Primary },
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        if equipped {
                                                            unequip_slot_act = Some(it.slot);
                                                        } else {
                                                            equip_item_id = Some(it.id.to_string());
                                                        }
                                                    }
                                                }
                                            } else {
                                                let pts_lbl = if lang == Lang::En {
                                                    format!("+{} pts", td.tier.points())
                                                } else {
                                                    format!("+{} очк.", td.tier.points())
                                                };
                                                ui.label(RichText::new(pts_lbl).size(11.0).color(pal.ink_muted));
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                            });
                    }
                }
            },
        );
        ui.add_space(12.0);

        // --- 3. 12 Secret Achievements ---
        let unlocked_secrets = SECRETS
            .iter()
            .filter(|s| achievements::has_secret(&self.achievements, s.id))
            .count();
        let sec_sub = format!("{unlocked_secrets} / {}", SECRETS.len());
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Секретные достижения", "Secret Achievements"),
            &sec_sub,
            |_| {},
            |ui| {
                let gap = 10.0;
                let card_w = ((ui.available_width() - gap) * 0.5).max(180.0);
                let inner_w = (card_w - 20.0).max(120.0);
                let text_w = (inner_w - 52.0 - 10.0).max(80.0);

                for (r_idx, pair) in SECRETS.chunks(2).enumerate() {
                    if r_idx > 0 {
                        ui.add_space(gap);
                    }
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (c_idx, sec) in pair.iter().enumerate() {
                            if c_idx > 0 {
                                ui.add_space(gap);
                            }
                            let unlocked = achievements::has_secret(&self.achievements, sec.id);
                            let item = achievements::item_by_id(sec.reward);
                            let equipped = item
                                .map(|it| achievements::equipped_in(&self.achievements, it.slot) == Some(it.id))
                                .unwrap_or(false);

                            egui::Frame::NONE
                                .fill(if equipped { pal.accent_soft } else { pal.field_bg })
                                .stroke(Stroke::new(
                                    1.2_f32,
                                    if equipped {
                                        pal.primary
                                    } else if unlocked {
                                        pal.primary.gamma_multiply(0.45)
                                    } else {
                                        pal.border
                                    },
                                ))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(inner_w);
                                    ui.set_min_height(72.0);
                                    ui.horizontal(|ui| {
                                        let (pr, _) = ui.allocate_exact_size(Vec2::new(52.0, 48.0), Sense::hover());
                                        if ui.is_rect_visible(pr) {
                                            ui.painter().rect_filled(
                                                pr,
                                                CornerRadius::same(10),
                                                Color32::from_rgba_unmultiplied(15, 23, 42, 150),
                                            );
                                            if unlocked {
                                                let tex = self.ensure_acc_thumb(sec.reward, true);
                                                ui.painter().image(
                                                    tex.id(),
                                                    pr,
                                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                    Color32::WHITE,
                                                );
                                            } else {
                                                ui.painter().text(
                                                    pr.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "???",
                                                    egui::FontId::proportional(14.0),
                                                    pal.ink_muted,
                                                );
                                            }
                                        }
                                        ui.add_space(4.0);
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(text_w, 64.0),
                                            Layout::top_down(Align::LEFT),
                                            |ui| {
                                                if unlocked {
                                                    ui.label(
                                                        RichText::new(sec.title(lang.as_str()))
                                                            .size(13.0)
                                                            .strong()
                                                            .color(pal.ink),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(sec.desc(lang.as_str()))
                                                                .size(11.0)
                                                                .color(pal.ink_secondary),
                                                        )
                                                        .wrap(),
                                                    );
                                                    if let Some(it) = item {
                                                        ui.add_space(2.0);
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new(it.name(lang.as_str()))
                                                                    .size(11.0)
                                                                    .color(pal.primary),
                                                            );
                                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                let lbl = if equipped {
                                                                    i18n::tr(lang, "Снять", "Remove")
                                                                } else {
                                                                    i18n::tr(lang, "Надеть", "Equip")
                                                                };
                                                                if ui
                                                                    .add(
                                                                        egui::Button::new(
                                                                            RichText::new(lbl)
                                                                                .size(11.0)
                                                                                .color(if equipped { pal.ink_secondary } else { pal.primary }),
                                                                        )
                                                                        .frame(false),
                                                                    )
                                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                                    .clicked()
                                                                {
                                                                    if equipped {
                                                                        unequip_slot_act = Some(it.slot);
                                                                    } else {
                                                                        equip_item_id = Some(it.id.to_string());
                                                                    }
                                                                }
                                                            });
                                                        });
                                                    }
                                                } else {
                                                    ui.label(
                                                        RichText::new("???")
                                                            .size(13.0)
                                                            .strong()
                                                            .color(pal.ink_muted),
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!("«{}»", sec.hint(lang.as_str())))
                                                                .size(11.5)
                                                                .italics()
                                                                .color(pal.ink_secondary),
                                                        )
                                                        .wrap(),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                    });
                }
            },
        );

        if enable_dock {
            self.settings.dock_to_taskbar = true;
            self.commit_settings();
        }
        if let Some(slot) = unequip_slot_act {
            achievements::unequip_slot(&mut self.achievements, slot);
            self.commit_achievements();
        }
        if let Some(id) = equip_item_id {
            let _ = achievements::equip_item(&mut self.achievements, &id);
            self.commit_achievements();
        }
        if open_wardrobe {
            self.navigate(SettingsTab::Wardrobe, None);
        }
    }

    // ========================================================================
    // Wardrobe (live pet preview on left + 6 equipment slots on right)
    // ========================================================================
    fn ui_wardrobe_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        let mut do_unequip_all = false;
        let mut do_random = false;
        let mut equip_action: Option<(EquipSlot, Option<String>)> = None;

        let any_equipped = !self.achievements.equipped.is_empty();
        let total_unlocked = achievements::ITEMS
            .iter()
            .filter(|it| achievements::is_item_unlocked(&self.achievements, it.id))
            .count();
        let sub = if lang == Lang::En {
            format!("Unlocked {total_unlocked} / {} items", achievements::ITEMS.len())
        } else {
            format!("Открыто вещей: {total_unlocked} / {}", achievements::ITEMS.len())
        };

        tg_card(
            ui,
            pal,
            K::Wardrobe.text(lang),
            &sub,
            |ui| {
                ui.horizontal(|ui| {
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Случайный образ", "Random outfit"),
                        BtnKind::Secondary,
                        total_unlocked > 0,
                    )
                    .clicked()
                    {
                        do_random = true;
                    }
                    ui.add_space(6.0);
                    if tg_capsule_btn(
                        ui,
                        pal,
                        i18n::tr(lang, "Снять всё", "Unequip all"),
                        BtnKind::Secondary,
                        any_equipped,
                    )
                    .clicked()
                    {
                        do_unequip_all = true;
                    }
                });
            },
            |ui| {
                let total_w = ui.available_width();
                let left_w = 226.0_f32.min(total_w * 0.36);
                let right_w = (total_w - left_w - 16.0).max(200.0);

                ui.horizontal_top(|ui| {
                    // Left column: live pet preview + active slot summary
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        let (pr, _) = ui.allocate_exact_size(Vec2::new(left_w, 196.0), Sense::hover());
                        if ui.is_rect_visible(pr) {
                            ui.painter().rect_filled(
                                pr,
                                CornerRadius::same(14),
                                Color32::from_rgba_unmultiplied(15, 23, 42, 180),
                            );
                            ui.painter().rect_stroke(
                                pr,
                                CornerRadius::same(14),
                                Stroke::new(1.0_f32, pal.border),
                                StrokeKind::Inside,
                            );
                            if let Some(ref tex) = self.wardrobe_tex {
                                let img_r = Rect::from_center_size(pr.center(), Vec2::new(210.0_f32.min(left_w - 8.0), 184.0));
                                ui.painter().image(
                                    tex.id(),
                                    img_r,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                        }
                        ui.add_space(10.0);
                        egui::Frame::NONE
                            .fill(pal.field_bg)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(left_w - 20.0);
                                let slot_font = egui::FontId::proportional(11.5);
                                for &slot in &EquipSlot::ALL {
                                    let eq_name = achievements::equipped_in(&self.achievements, slot)
                                        .and_then(achievements::item_by_id)
                                        .map(|i| i.name(lang.as_str()));
                                    let prefix = format!("{}:", slot.label(lang.as_str()));
                                    let prefix_w = ui
                                        .painter()
                                        .layout_no_wrap(prefix.clone(), slot_font.clone(), pal.ink_muted)
                                        .size()
                                        .x;
                                    let max_val_w = (left_w - 20.0 - prefix_w - 10.0).max(40.0);
                                    let raw_val = eq_name.unwrap_or_else(|| i18n::tr(lang, "Пусто", "Empty"));
                                    let (disp_val, trunc) = truncate_text_to_width(
                                        ui.painter(),
                                        raw_val,
                                        slot_font.clone(),
                                        max_val_w,
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(prefix)
                                                .size(11.5)
                                                .color(pal.ink_muted),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let resp = ui.label(
                                                RichText::new(disp_val)
                                                    .size(11.5)
                                                    .color(if eq_name.is_some() { pal.ink } else { pal.ink_muted }),
                                            );
                                            if trunc {
                                                resp.on_hover_text(raw_val);
                                            }
                                        });
                                    });
                                }
                            });
                    });

                    ui.add_space(16.0);

                    // Right column: 6 slots with "Empty" + all unlocked items
                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        for (s_idx, &slot) in EquipSlot::ALL.iter().enumerate() {
                            if s_idx > 0 {
                                ui.add_space(10.0);
                            }
                            let current = achievements::equipped_in(&self.achievements, slot).map(str::to_string);
                            let unlocked = achievements::unlocked_items_for_slot(&self.achievements, slot);

                            egui::Frame::NONE
                                .fill(pal.field_bg)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width((right_w - 20.0).max(160.0));
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(slot.label(lang.as_str()))
                                                .size(13.0)
                                                .strong()
                                                .color(pal.ink),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let cnt_lbl = if unlocked.is_empty() {
                                                i18n::tr(lang, "Пока закрыто", "None unlocked").to_string()
                                            } else {
                                                format!("{}", unlocked.len())
                                            };
                                            ui.label(RichText::new(cnt_lbl).size(11.5).color(pal.ink_muted));
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                        let is_empty = current.is_none();
                                        if personal::chip(
                                            ui,
                                            pal,
                                            i18n::tr(lang, "Пусто", "Empty"),
                                            is_empty,
                                        )
                                        .clicked()
                                            && !is_empty
                                        {
                                            equip_action = Some((slot, None));
                                        }
                                        for it in unlocked {
                                            let active = current.as_deref() == Some(it.id);
                                            if personal::chip(ui, pal, it.name(lang.as_str()), active).clicked() {
                                                equip_action = Some((
                                                    slot,
                                                    if active { None } else { Some(it.id.to_string()) },
                                                ));
                                            }
                                        }
                                    });
                                });
                        }
                    });
                });
            },
        );

        if do_unequip_all {
            achievements::unequip_all(&mut self.achievements);
            self.commit_achievements();
        } else if do_random {
            let seed = i18n::rand_u64();
            let _ = achievements::randomize_outfit(&mut self.achievements, seed);
            self.commit_achievements();
        } else if let Some((slot, next_id)) = equip_action {
            match next_id {
                Some(id) => {
                    let _ = achievements::equip_item(&mut self.achievements, &id);
                }
                None => achievements::unequip_slot(&mut self.achievements, slot),
            }
            self.commit_achievements();
        }
    }

    fn slot_shortcut(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang, id: i32) {
        let target = RecordingHotkey::Slot(id);
        let recording = self.recording_hotkey == target;
        let key = self.settings.clip_slots.get(id);
        let assigned = !key.is_empty();
        let busy = assigned && !crate::screenshot::registered(id);
        let label = if recording {
            i18n::tr(lang, "Нажми клавиши…", "Press keys…").to_owned()
        } else if assigned {
            format_hotkey_display(key)
        } else {
            i18n::tr(lang, "Назначить", "Assign").to_owned()
        };
        let kind = if recording { BtnKind::Primary } else if busy { BtnKind::DangerSoft } else { BtnKind::Secondary };
        ui.horizontal(|ui| {
            let button = tg_capsule_btn(ui, pal, &label, kind, true);
            if button.clicked() {
                self.set_recording_hotkey(if recording { RecordingHotkey::None } else { target });
            }
            if busy {
                button.on_hover_text(i18n::tr(lang, "Сочетание занято", "Shortcut unavailable"));
            }
            if assigned && ui.add(egui::Button::new(RichText::new("×").color(pal.ink_secondary).size(18.)).frame(false))
                .on_hover_text(i18n::tr(lang, "Убрать сочетание", "Clear shortcut")).clicked() {
                self.assign_shortcut(target, String::new());
            }
        });
    }

    fn ui_slot_shortcuts(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        use crate::clip_slots::{MENU, STORE, COPY, COUNT};
        self.search.anchor(ui, K::Slots);
        tg_card(ui, pal, K::Slots.text(lang),
            i18n::tr(lang,
                "Запиши текст из буфера в слот. Скопируй его обратно и вставь как обычно. Слоты очищаются при выходе из Pixel Pal.",
                "Save clipboard text in a slot. Copy it back and paste as usual. Slots clear when Pixel Pal quits."),
            |_| {}, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(i18n::tr(lang, "Меню у курсора", "Menu at cursor")).color(pal.ink));
                    self.slot_shortcut(ui, pal, lang, MENU);
                });
                ui.add_space(8.);
                ui.label(RichText::new(i18n::tr(lang,
                    "Esc отменяет назначение, Backspace убирает сочетание. Занятые сочетания выделены красным.",
                    "Esc cancels recording. Backspace removes a shortcut. Unavailable shortcuts appear in red."))
                    .size(12.5).color(pal.ink_secondary));
                ui.add_space(12.);
                let store = i18n::tr(lang, "Записать в слот", "Save to slot");
                let copy = i18n::tr(lang, "Скопировать из слота", "Copy from slot");
                let slot = i18n::tr(lang, "Слот", "Slot");
                if ui.available_width() >= 560. {
                    egui::Grid::new("slot_keys").num_columns(3).spacing([18., 7.]).show(ui, |ui| {
                        for heading in [slot, store, copy] {
                            ui.label(RichText::new(heading).strong().color(pal.ink_secondary));
                        }
                        ui.end_row();
                        for i in 0..COUNT as i32 {
                            ui.label(RichText::new((i+1).to_string()).strong().color(pal.accent));
                            for id in [STORE+i,COPY+i] {
                                ui.allocate_ui_with_layout(Vec2::new(226.,34.), Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.set_min_width(226.);
                                        self.slot_shortcut(ui, pal, lang, id);
                                    });
                            }
                            ui.end_row();
                        }
                    });
                } else {
                    for i in 0..COUNT as i32 {
                        ui.label(RichText::new(format!("{slot} {}", i+1)).strong().color(pal.accent));
                        for (title,id) in [(store,STORE+i),(copy,COPY+i)] {
                            ui.label(RichText::new(title).color(pal.ink_secondary));
                            self.slot_shortcut(ui,pal,lang,id);
                        }
                        ui.add_space(8.);
                    }
                }
            });
    }

    fn ui_smart_tab(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        tg_page_header(ui, pal, K::Smart.text(lang), K::SmartDesc.text(lang));
        let mut changed = false;
        tg_card(
            ui,
            pal,
            K::Reactions.text(lang),
            "",
            |_| {},
            |ui| {
                self.search.anchor(ui, K::Player);
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Мини-плеер при наведении", "Hover Mini-Player"),
                    i18n::tr(lang, "Показывает название трека и кнопки управления при наведении на помощника", "Shows track title and playback controls when hovering over the companion"),
                    &mut self.settings.mini_player_enabled, false,
                );
                self.search.anchor(ui, K::Beat);
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Реакция на реальный бит музыки", "Real-Time Audio Beat & Equalizer"),
                    if cfg!(windows) { i18n::tr(lang, "Помощник прыгает в такт системному звуку и рисует пиксельный эквалайзер", "Bounces to real system audio bass and draws a 5-bar pixel equalizer") } else { i18n::mac_text(lang,"audio") },
                    &mut self.settings.audio_reactive, true,
                );
                self.search.anchor(ui, K::Files);
                changed |= tg_switch_row(
                    ui, pal, K::Files.text(lang), i18n::files::hint(lang),
                    &mut self.settings.file_actions, true,
                );
                self.search.anchor(ui, K::Trash);
                changed |= tg_switch_row(
                    ui, pal,
                    if cfg!(target_os = "macos") {
                        i18n::tr(lang, "Корзина по перетаскиванию (Drop Zone)", "Drop Zone (Trash & Skins)")
                    } else {
                        i18n::tr(lang, "Корзина по перетаскиванию (Drop Zone)", "Drop Zone (Recycle Bin & Skins)")
                    },
                    i18n::files::trash_hint(lang),
                    &mut self.settings.drop_to_trash, true,
                );
                self.search.anchor(ui, K::Watcher);
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Караульный загрузок и процессов", "Download & Process Watcher"),
                    i18n::tr(lang, "Уведомляет об окончании долгих загрузок и тихо следит за тяжёлыми процессами (бинокль)", "Notifies when long browser downloads finish and quietly watches heavy processes"),
                    &mut self.settings.watcher_enabled, true,
                );
                self.search.anchor(ui, K::Clipboard);
                changed |= tg_switch_row(
                    ui, pal,
                    i18n::tr(lang, "Умные реакции на буфер обмена", "Smart Clipboard Reactions"),
                    i18n::tr(lang, "Цвета (HEX/RGB/HSL), Unix-даты, калькулятор, JSON, JWT, Base64, Cron, IP/CIDR, UUID, ошибки и др.", "Colors, Unix dates, math calculator, JSON, JWT, Base64, Cron, IP/CIDR, UUID, errors & more"),
                    &mut self.settings.clipboard_helper, true,
                );
            },
        );
        ui.add_space(16.);
        self.ui_slot_shortcuts(ui, pal, lang);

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

                self.search.anchor(ui, K::AutoCheck);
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
                        if info.has_update
                            && info.download_url.is_some() {
                                let release = info.clone();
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
                                        if let Err(e) = updater::install_release(&bus, &release) {
                                            let mut g = st_arc.lock().unwrap();
                                            g.installing = false;
                                            g.error = Some(e);
                                        } else if cfg!(target_os = "macos") {
                                            st_arc.lock().unwrap().installing = false;
                                        }
                                    });
                                }
                            }
                    }
                });

                if let Some(ref err) = status.error {
                    ui.add_space(10.0);
                    ui.add(egui::Label::new(RichText::new(err).color(pal.danger)).wrap());
                } else if let Some(ref info) = status.info {
                    ui.add_space(10.0);
                    if info.has_update {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{}: {}",
                                    i18n::tr(lang, "Доступна новая версия", "New version available"),
                                    info.title
                                ))
                                .color(pal.accent)
                                .strong(),
                            )
                            .wrap(),
                        );
                    } else {
                        ui.add(
                            egui::Label::new(
                                RichText::new(i18n::tr(
                                    lang,
                                    "Установлена последняя версия",
                                    "You are on the latest version",
                                ))
                                .color(pal.success),
                            )
                            .wrap(),
                        );
                    }
                }
            },
        );

        if let Some(ref info) = status.info {
            let notes = info.notes.trim();
            if !notes.is_empty() {
                ui.add_space(12.0);
                let header = if info.title.is_empty() {
                    format!("v{}", info.latest_version)
                } else {
                    info.title.clone()
                };
                tg_card(
                    ui,
                    pal,
                    &header,
                    i18n::tr(lang, "Описание релиза с GitHub", "GitHub Release Notes"),
                    |_| {},
                    |ui| {
                        render_release_notes_markdown(ui, pal, notes);
                    },
                );
            }
        }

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
            i18n::tr(lang, "Внешний экран (Android / iOS)", "External Display (Android / iOS)"),
            i18n::tr(
                lang,
                "Выведите помощника на Android-телефон, iPhone или iPad по локальной сети Wi-Fi.",
                "Show your companion on an Android phone, iPhone, or iPad over local Wi-Fi.",
            ),
        );

        let mut changed = false;
        let st = self.remote.status();
        let any_enabled = self.settings.remote_display_enabled || self.settings.ios_pwa_enabled;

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
                } else if any_enabled && st.running {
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
                    ui.set_min_height(18.0);
                    // Header actions live in a right-to-left layout, so put label first and dot second -> "● Выключено"
                    ui.label(RichText::new(lbl).size(12.5).color(dot_col).strong());
                    let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, dot_col);
                });
            },
            |ui| {
                self.search.anchor(ui, K::Pair);
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Включить сервер внешнего экрана", "Enable external display server"),
                    i18n::tr(
                        lang,
                        "Открыть локальный WebSocket и автообнаружение в домашней Wi-Fi сети",
                        "Expose local WebSocket & LAN auto-discovery on your home Wi-Fi",
                    ),
                    &mut self.settings.remote_display_enabled,
                    false,
                ) {
                    self.remote.set_enabled(self.settings.remote_display_enabled);
                    if self.settings.remote_display_enabled && !self.settings.ios_pwa_enabled {
                        self.remote_qr_ios = false;
                    }
                    changed = true;
                }

                self.search.anchor(ui, K::IosPwa);
                if tg_switch_row(
                    ui,
                    pal,
                    i18n::tr(lang, "Веб-сервер PWA для iOS (Safari)", "iOS PWA Web Server (Safari)"),
                    i18n::tr(
                        lang,
                        "Локальный сервер внешнего экрана со StandBy-режимом и синхронизацией по QR-коду",
                        "Local external screen server with StandBy mode and QR-code LAN sync",
                    ),
                    &mut self.settings.ios_pwa_enabled,
                    true,
                ) {
                    self.remote.set_ios_pwa_enabled(self.settings.ios_pwa_enabled);
                    if self.settings.ios_pwa_enabled {
                        self.remote_qr_ios = true;
                    }
                    changed = true;
                }

                if let Some(ref err) = st.last_error {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{}: {}",
                                i18n::tr(lang, "Ошибка запуска сервера", "Server error"),
                                err
                            ))
                            .size(12.5)
                            .color(pal.danger),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                }

                if self.settings.remote_display_enabled || self.settings.ios_pwa_enabled {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if personal::chip(ui, pal, "Android App", !self.remote_qr_ios).clicked() {
                            self.remote_qr_ios = false;
                        }
                        if personal::chip(ui, pal, "iOS PWA (Safari)", self.remote_qr_ios).clicked() {
                            self.remote_qr_ios = true;
                        }
                    });
                    ui.add_space(10.0);

                    if self.remote_qr_ios {
                        if !self.settings.ios_pwa_enabled {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(i18n::tr(
                                        lang,
                                        "Включите веб-сервер PWA, чтобы открыть помощника в Safari на iPhone или iPad.",
                                        "Enable the iOS PWA Web Server to open your companion in Safari on iPhone or iPad.",
                                    ))
                                    .size(13.0)
                                    .color(pal.ink_secondary),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            if tg_capsule_btn(
                                ui,
                                pal,
                                i18n::tr(lang, "Включить веб-сервер iOS PWA", "Enable iOS PWA server"),
                                BtnKind::Primary,
                                true,
                            )
                            .clicked()
                            {
                                self.settings.ios_pwa_enabled = true;
                                self.remote.set_ios_pwa_enabled(true);
                                changed = true;
                            }
                        } else {
                            let ios_qr_url = self.remote.ios_pwa_qr_url();
                            let avail_w = ui.available_width();
                            let qr_box_w = 176.0;
                            let gap = 18.0;
                            let right_w = (avail_w - qr_box_w - gap).max(180.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                if let Some(ref url) = ios_qr_url {
                                    if let Some(tex) = self.ensure_qr_texture(url) {
                                        egui::Frame::NONE
                                            .fill(Color32::WHITE)
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(Margin::same(6))
                                            .show(ui, |ui| {
                                                ui.image((tex.id(), Vec2::new(164.0, 164.0)));
                                            });
                                    }
                                }
                                ui.add_space(gap);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(right_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        ui.set_width(right_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(i18n::tr(
                                                    lang,
                                                    "1. Подключите iPhone/iPad к этой же Wi-Fi сети и наведите Камеру на QR-код.\n2. В Safari нажмите Поделиться → На экран «Домой».\n3. Поверните горизонтально для режима StandBy!",
                                                    "1. Connect iPhone/iPad to the same Wi-Fi and point the Camera at the QR code.\n2. In Safari tap Share → Add to Home Screen.\n3. Rotate horizontally for StandBy mode!",
                                                ))
                                                .size(12.5)
                                                .color(pal.ink_secondary),
                                            )
                                            .wrap(),
                                        );
                                        ui.add_space(10.0);

                                        let spaced_pin = if st.pin.len() == 6 {
                                            format!("{} {}", &st.pin[..3], &st.pin[3..])
                                        } else {
                                            st.pin.clone()
                                        };
                                        egui::Frame::NONE
                                            .fill(pal.surface_sunken)
                                            .stroke(Stroke::new(1.0_f32, pal.border))
                                            .corner_radius(CornerRadius::same(10))
                                            .inner_margin(Margin::symmetric(14, 8))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.set_min_height(24.0);
                                                    ui.label(
                                                        RichText::new(i18n::tr(lang, "Код привязки:", "Pairing PIN:"))
                                                            .size(13.0)
                                                            .color(pal.ink_muted),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.label(
                                                        RichText::new(spaced_pin)
                                                            .size(19.0)
                                                            .strong()
                                                            .monospace()
                                                            .color(pal.accent),
                                                    );
                                                });
                                            });

                                        if let Some(ref url) = ios_qr_url {
                                            let base_url = url.split('?').next().unwrap_or(url);
                                            ui.add_space(8.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(base_url)
                                                        .size(12.5)
                                                        .monospace()
                                                        .color(pal.ink_muted),
                                                )
                                                .wrap(),
                                            );
                                        }

                                        ui.add_space(10.0);
                                        ui.horizontal_wrapped(|ui| {
                                            if let Some(ref url) = ios_qr_url {
                                                if tg_capsule_btn(
                                                    ui,
                                                    pal,
                                                    i18n::tr(lang, "Скопировать ссылку", "Copy link"),
                                                    BtnKind::Primary,
                                                    true,
                                                )
                                                .clicked()
                                                    && crate::watcher::set_clipboard_text(url).is_ok() {
                                                        self.set_toast(i18n::tr(
                                                            lang,
                                                            "Ссылка для iOS скопирована",
                                                            "iOS link copied",
                                                        ));
                                                    }
                                            }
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
                                    },
                                );
                            });
                        }
                    } else if !self.settings.remote_display_enabled {
                        ui.add(
                            egui::Label::new(
                                RichText::new(i18n::tr(
                                    lang,
                                    "Включите сервер внешнего экрана для подключения Android-приложения и автообнаружения.",
                                    "Enable the external display server for the Android app and LAN auto-discovery.",
                                ))
                                .size(13.0)
                                .color(pal.ink_secondary),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                        if tg_capsule_btn(
                            ui,
                            pal,
                            i18n::tr(lang, "Включить сервер Android", "Enable Android server"),
                            BtnKind::Primary,
                            true,
                        )
                        .clicked()
                        {
                            self.settings.remote_display_enabled = true;
                            self.remote.set_enabled(true);
                            changed = true;
                        }
                    } else {
                        let avail_w = ui.available_width();
                        let qr_box_w = 176.0;
                        let gap = 18.0;
                        let right_w = (avail_w - qr_box_w - gap).max(180.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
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
                            ui.add_space(gap);
                            // Right: PIN, IP, instructions, buttons
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, 0.0),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.set_width(right_w);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(i18n::tr(
                                                lang,
                                                "Отсканируйте QR в приложении Pixel Pal на Android или выберите этот ПК из списка в сети и введите код:",
                                                "Scan the QR code in Pixel Pal on Android, or pick this PC from LAN discovery and enter the code:",
                                            ))
                                            .size(13.0)
                                            .color(pal.ink_secondary),
                                        )
                                        .wrap(),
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
                                        .stroke(Stroke::new(1.0_f32, pal.border))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(14, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.set_min_height(24.0);
                                                ui.label(
                                                    RichText::new(i18n::tr(lang, "Код привязки:", "Pairing PIN:"))
                                                        .size(13.0)
                                                        .color(pal.ink_muted),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(spaced_pin)
                                                        .size(19.0)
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
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "{}: {}",
                                                i18n::tr(lang, "Адрес в сети", "LAN address"),
                                                addr_list
                                            ))
                                            .size(12.5)
                                            .monospace()
                                            .color(pal.ink_muted),
                                        )
                                        .wrap(),
                                    );

                                    ui.add_space(12.0);
                                    ui.horizontal_wrapped(|ui| {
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
                                },
                            );
                        });
                    }
                }
            },
        );

        // Card 2: Display Mode & Sound Routing
        tg_card(
            ui,
            pal,
            i18n::tr(lang, "Режим отображения и звук", "Display Mode & Audio"),
            "",
            |_| {},
            |ui| {
                self.search.anchor(ui, K::Mode);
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
                self.search.anchor(ui, K::Audio);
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
        crate::activity::shortcut_input();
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
                self.set_toast(i18n::tr(lang, "Выбери другую клавишу", "Choose another key"));
                return true;
            };
            let mods = current_modifiers();
            #[cfg(target_os = "macos")]
            let win_key = mods.mac_cmd;
            #[cfg(windows)]
            let win_key = unsafe { GetKeyState(0x5B) < 0 || GetKeyState(0x5C) < 0 };
            let has_mod = mods.ctrl || mods.alt || mods.shift || win_key;
            let standalone_ok = matches!(vk, 0x2C | 0x13 | 0x91 | 0x2D | 0x70..=0x87);
            if !has_mod && !standalone_ok {
                self.set_toast(if cfg!(target_os = "macos") {
                    i18n::tr(
                        lang,
                        "Добавь Cmd, Ctrl, Option или Shift (либо нажми F1–F12)",
                        "Hold Cmd, Ctrl, Option, or Shift (or press F1–F12)",
                    )
                } else {
                    i18n::tr(
                        lang,
                        "Добавь Ctrl, Alt или Shift (либо нажми F1–F12 / PrtSc)",
                        "Hold Ctrl, Alt, or Shift (or press F1–F12 / PrtSc)",
                    )
                });
                return true;
            }
            let mut parts: Vec<String> = Vec::new();
            if win_key {
                parts.push(if cfg!(windows) { "Win" } else { "Cmd" }.into());
            }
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
        self.assign_shortcut(target, combo);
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
            p.line_segment([Pos2::new(c.x - 3.2, c.y + 3.0), Pos2::new(c.x + 3.2, c.y + 3.0)], Stroke::new(1.5_f32, ink));
        }
        CompanionMood::Happy => {
            p.circle_filled(Pos2::new(c.x - 3.0, c.y - 2.0), 1.3, ink);
            p.circle_filled(Pos2::new(c.x + 3.0, c.y - 2.0), 1.3, ink);
            p.circle_filled(Pos2::new(c.x - 5.2, c.y + 0.5), 1.6, Color32::from_rgba_unmultiplied(244, 114, 182, 160));
            p.circle_filled(Pos2::new(c.x + 5.2, c.y + 0.5), 1.6, Color32::from_rgba_unmultiplied(244, 114, 182, 160));
            p.line_segment([Pos2::new(c.x - 3.5, c.y + 1.8), Pos2::new(c.x, c.y + 3.8)], Stroke::new(1.5_f32, ink));
            p.line_segment([Pos2::new(c.x, c.y + 3.8), Pos2::new(c.x + 3.5, c.y + 1.8)], Stroke::new(1.5_f32, ink));
        }
        CompanionMood::Excited => {
            // Star eyes
            let star = Color32::from_rgb(234, 88, 12);
            for dx in [-3.2f32, 3.2] {
                let ec = Pos2::new(c.x + dx, c.y - 2.0);
                p.line_segment([Pos2::new(ec.x - 2.2, ec.y), Pos2::new(ec.x + 2.2, ec.y)], Stroke::new(1.4_f32, star));
                p.line_segment([Pos2::new(ec.x, ec.y - 2.2), Pos2::new(ec.x, ec.y + 2.2)], Stroke::new(1.4_f32, star));
            }
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x, c.y + 3.2), Vec2::new(6.4, 3.4)), CornerRadius::same(2), ink);
        }
        CompanionMood::Surprised => {
            p.circle_filled(Pos2::new(c.x - 3.0, c.y - 2.2), 1.4, ink);
            p.circle_filled(Pos2::new(c.x + 3.0, c.y - 2.2), 1.4, ink);
            p.circle_filled(Pos2::new(c.x, c.y + 3.0), 2.3, ink);
        }
        CompanionMood::Angry => {
            p.line_segment([Pos2::new(c.x - 4.6, c.y - 4.0), Pos2::new(c.x - 1.2, c.y - 2.4)], Stroke::new(1.4_f32, ink));
            p.line_segment([Pos2::new(c.x + 4.6, c.y - 4.0), Pos2::new(c.x + 1.2, c.y - 2.4)], Stroke::new(1.4_f32, ink));
            p.circle_filled(Pos2::new(c.x - 2.8, c.y - 1.2), 1.2, ink);
            p.circle_filled(Pos2::new(c.x + 2.8, c.y - 1.2), 1.2, ink);
            p.line_segment([Pos2::new(c.x - 3.2, c.y + 3.5), Pos2::new(c.x, c.y + 2.0)], Stroke::new(1.5_f32, ink));
            p.line_segment([Pos2::new(c.x, c.y + 2.0), Pos2::new(c.x + 3.2, c.y + 3.5)], Stroke::new(1.5_f32, ink));
        }
        CompanionMood::Sleepy => {
            p.line_segment([Pos2::new(c.x - 4.5, c.y - 1.0), Pos2::new(c.x - 1.3, c.y - 1.0)], Stroke::new(1.4_f32, ink));
            p.line_segment([Pos2::new(c.x + 1.3, c.y - 1.0), Pos2::new(c.x + 4.5, c.y - 1.0)], Stroke::new(1.4_f32, ink));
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

fn interface_button(ui: &mut egui::Ui, pal: Palette, icon: NavIcon, label: &str) -> bool {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(212.0, 32.0), Sense::click());
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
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

#[cfg(windows)]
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
        0x46 => Some(Key::F),
        0x58 => Some(Key::X),
        0x59 => Some(Key::Y),
        0x5A => Some(Key::Z),
        _ => None,
    }
}

fn is_valid_hhmm(s: &str) -> bool {
    let mut parts = s.split(':');
    let (Some(h), Some(m), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return false;
    }
    matches!(
        (h.parse::<u8>(), m.parse::<u8>()),
        (Ok(hh), Ok(mm)) if hh <= 23 && mm <= 59
    )
}

pub(crate) fn format_hotkey_display(raw: &str) -> String {
    raw.split('+')
        .map(|part| {
            let p = part.trim();
            if p.eq_ignore_ascii_case("Control") || p.eq_ignore_ascii_case("CommandOrControl") {
                "Ctrl"
            } else if cfg!(target_os = "macos") && p.eq_ignore_ascii_case("Alt") {
                "Option"
            } else if cfg!(target_os = "macos") && p.eq_ignore_ascii_case("Win") {
                "Cmd"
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

fn run_pending_file_dialog(
    slot: &'static std::thread::LocalKey<RefCell<Option<Box<SettingsWindow>>>>,
) -> bool {
    let task = slot.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        let win = guard.as_mut()?;
        let dlg = win.pending_dialog.take()?;
        Some((dlg, win.lang(), win.settings.notification_volume))
    });
    let Some((dlg, lang, notif_vol)) = task else {
        return false;
    };

    match dlg {
        PendingFileDialog::ImportSkin => {
            let picked = rfd::FileDialog::new()
                .add_filter("Pixel Pal Skin (JSON)", &["json"])
                .pick_file();
            let Some(path) = picked else {
                return false;
            };
            let meta_ok = std::fs::metadata(&path)
                .map(|m| m.is_file() && m.len() <= 32 * 1024 * 1024);
            match meta_ok {
                Ok(false) => {
                    slot.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(win) = guard.as_mut() {
                                win.set_toast(i18n::tr(
                                    lang,
                                    "Файл слишком большой (макс. 32 МБ)",
                                    "File is too large (max 32 MB)",
                                ));
                                win.dirty = true;
                                #[cfg(windows)]
                                unsafe {
                                    let _ = InvalidateRect(win.hwnd, None, false);
                                }
                            }
                        }
                    });
                    return true;
                }
                Err(_) => {
                    slot.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(win) = guard.as_mut() {
                                win.set_toast(i18n::tr(
                                    lang,
                                    "Не удалось прочитать файл",
                                    "Failed to read file",
                                ));
                                win.dirty = true;
                                #[cfg(windows)]
                                unsafe {
                                    let _ = InvalidateRect(win.hwnd, None, false);
                                }
                            }
                        }
                    });
                    return true;
                }
                Ok(true) => {}
            }
            let Ok(bytes) = std::fs::read(&path) else {
                slot.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(win) = guard.as_mut() {
                            win.set_toast(i18n::tr(
                                lang,
                                "Не удалось прочитать файл",
                                "Failed to read file",
                            ));
                            win.dirty = true;
                            #[cfg(windows)]
                            unsafe {
                                let _ = InvalidateRect(win.hwnd, None, false);
                            }
                        }
                    }
                });
                return true;
            };

            let imported = String::from_utf8(bytes).map_err(|_| {
                i18n::tr(
                    lang,
                    "Файл скина не является валидным UTF-8 JSON",
                    "Skin file is not valid UTF-8 JSON",
                )
                .to_string()
            });

            slot.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        match imported {
                            Ok(txt) => {
                                win.studio_json = txt;
                                win.studio_name_edited = false;
                                win.revalidate_studio();
                                win.sync_studio_name_from_json();
                                if win.tab != SettingsTab::Studio {
                                    win.navigate(SettingsTab::Studio, None);
                                }
                            }
                            Err(msg) => {
                                win.set_toast(msg);
                            }
                        }
                        win.dirty = true;
                        #[cfg(windows)]
                        unsafe {
                            let _ = InvalidateRect(win.hwnd, None, false);
                        }
                    }
                }
            });
            true
        }
        PendingFileDialog::ExportSkinJson { name, id, raw } => {
            let fname = format!("{id}.json");
            let Some(path) = rfd::FileDialog::new()
                .set_file_name(&fname)
                .add_filter("Pixel Pal Skin (JSON)", &["json"])
                .save_file()
            else {
                return false;
            };
            let write_res = std::fs::write(&path, &raw);
            slot.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        match write_res {
                            Ok(()) => {
                                win.set_toast(
                                    i18n::tr(
                                        lang,
                                        "Скин «{name}» выгружен в .json",
                                        "Exported «{name}» as .json",
                                    )
                                    .replace("{name}", &name),
                                );
                            }
                            Err(err) => {
                                win.set_toast(
                                    i18n::tr(
                                        lang,
                                        "Не удалось сохранить скин: {err}",
                                        "Failed to export skin: {err}",
                                    )
                                    .replace("{err}", &err.to_string()),
                                );
                            }
                        }
                        win.dirty = true;
                        #[cfg(windows)]
                        unsafe {
                            let _ = InvalidateRect(win.hwnd, None, false);
                        }
                    }
                }
            });
            true
        }
        PendingFileDialog::PickNotificationSound => {
            #[cfg(target_os = "macos")]
            let (filter_label, filter_exts): (&str, &[&str]) = (
                "Audio (WAV / MP3 / M4A / FLAC)",
                &["wav", "mp3", "m4a", "flac", "aiff", "caf"],
            );
            #[cfg(not(target_os = "macos"))]
            let (filter_label, filter_exts): (&str, &[&str]) = (
                "Audio (WAV / MP3 / M4A / FLAC / WMA)",
                &["wav", "mp3", "m4a", "flac", "wma", "aiff", "caf"],
            );
            let picked = rfd::FileDialog::new()
                .add_filter(filter_label, filter_exts)
                .pick_file();
            let Some(path) = picked else {
                return false;
            };
            let path_str = path.to_string_lossy().to_string();
            let res = crate::sound::validate_or_preview_custom_sound(
                &path_str,
                notif_vol.clamp(40, 100) as u8,
            );
            slot.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        match res {
                            Ok(()) => {
                                win.settings.custom_notification_sound = path_str;
                                win.commit_settings();
                                win.set_toast(i18n::tr(
                                    lang,
                                    "Свой звук уведомлений выбран",
                                    "Custom notification sound selected",
                                ));
                            }
                            Err(_) => {
                                win.set_toast(i18n::tr(
                                    lang,
                                    "Не удалось прочитать аудиофайл",
                                    "Could not read audio file",
                                ));
                            }
                        }
                        win.dirty = true;
                        #[cfg(windows)]
                        unsafe {
                            let _ = InvalidateRect(win.hwnd, None, false);
                        }
                    }
                }
            });
            true
        }
    }
}

#[cfg(target_os = "macos")]
include!("macos/settings_ui.rs");

#[cfg(windows)]
fn loword_i16(l: isize) -> f32 {
    ((l as u16) as i16) as f32
}

#[cfg(windows)]
fn hiword_i16(l: isize) -> f32 {
    (((l >> 16) as u16) as i16) as f32
}

#[cfg(windows)]
unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    panel_proc(&SETTINGS_WIN, hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn file_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS || msg == WM_RBUTTONUP {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        return LRESULT(0);
    }
    panel_proc(&FILE_WIN, hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn quick_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    panel_proc(&QUICK_WIN, hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
unsafe fn panel_proc(
    slot: &'static std::thread::LocalKey<RefCell<Option<Box<SettingsWindow>>>>,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        windows::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS => {
            slot.with(|cell| {
                if let Ok(mut guard)=cell.try_borrow_mut(){
                    if let Some(win)=guard.as_mut(){
                        win.set_recording_hotkey(RecordingHotkey::None);
                    }
                }
            });
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => {
            let nw = (lparam.0 & 0xFFFF) as usize;
            let nh = ((lparam.0 >> 16) & 0xFFFF) as usize;
            slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        if nw > 0 && nh > 0 {
                            win.width = nw;
                            win.height = nh;
                            let needed = nw * nh;
                            win.fb.resize(needed, [39, 30, 21, 255]);
                            if win.fb.capacity() > needed.saturating_mul(2) {
                                win.fb.shrink_to_fit();
                            }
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
                slot.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(win) = guard.as_mut() {
                            if win.needs_timer_frame() {
                                win.dirty = true;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let icon = slot.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|w| w.cursor_icon))
                        .unwrap_or(egui::CursorIcon::Default)
                });
                let res_id = match icon {
                    egui::CursorIcon::PointingHand => IDC_HAND,
                    egui::CursorIcon::Text => IDC_IBEAM,
                    _ => IDC_ARROW,
                };
                if let Ok(hcur) = LoadCursorW(None, res_id) {
                    SetCursor(hcur);
                }
                return LRESULT(1);
            }
        }
        WM_MOUSEMOVE => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            let dragging = (wparam.0 & 0x0001) != 0;
            let flush = slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        if !win.tracking_mouse_leave {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            if TrackMouseEvent(&mut tme).is_ok() {
                                win.tracking_mouse_leave = true;
                            }
                        }
                        let pos = Pos2::new(px / win.dpi_scale, py / win.dpi_scale);
                        win.cursor_pos = pos;
                        if let Some(Event::PointerMoved(prev)) = win.pending_events.last_mut() {
                            *prev = pos;
                        } else {
                            win.pending_events.push(Event::PointerMoved(pos));
                        }
                        win.dirty = true;
                        let _ = InvalidateRect(hwnd, None, false);
                        return dragging && win.last_present_at.elapsed() >= Duration::from_millis(8);
                    }
                }
                false
            });
            if flush {
                let _ = UpdateWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        win.tracking_mouse_leave = false;
                        win.pending_events.push(Event::PointerGone);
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
            slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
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
                }
            });
            run_pending_file_dialog(slot);
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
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
                }
            });
            run_pending_file_dialog(slot);
            return LRESULT(0);
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP => {
            let pressed = msg == WM_RBUTTONDOWN;
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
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
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16 as f32 / 120.0;
            let flush = slot.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        let mods = current_modifiers();
                        let dy = delta * 3.0;
                        let coalesced = matches!(
                            win.pending_events.last_mut(),
                            Some(Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Line,
                                modifiers,
                                ..
                            }) if *modifiers == mods
                        );
                        if coalesced {
                            if let Some(Event::MouseWheel { delta: prev, .. }) =
                                win.pending_events.last_mut()
                            {
                                prev.y += dy;
                            }
                        } else {
                            win.pending_events.push(Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Line,
                                delta: Vec2::new(0.0, dy),
                                modifiers: mods,
                                phase: egui::TouchPhase::Move,
                            });
                        }
                        win.dirty = true;
                        let _ = InvalidateRect(hwnd, None, false);
                        return win.last_present_at.elapsed() >= Duration::from_millis(8);
                    }
                }
                false
            });
            if flush {
                let _ = UpdateWindow(hwnd);
            }
            return LRESULT(0);
        }
        WM_CHAR => {
            let ch = wparam.0 as u32;
            if ch >= 32 && ch != 127 {
                if let Some(c) = char::from_u32(ch) {
                    slot.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(win) = guard.as_mut() {
                                if win.recording_hotkey == RecordingHotkey::None {
                                    win.pending_events.push(Event::Text(c.to_string()));
                                    win.dirty = true;
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            }
                        }
                    });
                }
            }
            return LRESULT(0);
        }
        WM_SYSCHAR => {
            // Suppress Windows menu-beep when recording Alt+key hotkeys
            let suppress = slot.with(|cell| {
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
            slot.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.as_mut() {
                        if win.recording_hotkey != RecordingHotkey::None {
                            // Windows delivers PrintScreen (0x2C) only on KEYUP, and Alt+key / F10 via WM_SYSKEYDOWN!
                            let trigger_record = pressed || vk == 0x2C;
                            if trigger_record && win.handle_hotkey_record(vk) {
                                win.dirty = true;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            handled = true;
                            return;
                        }
                        // Never interfere with VK_SNAPSHOT when not recording a hotkey
                        if is_sys || vk == 0x2C {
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
            if handled || (!is_sys && vk != 0x2C) {
                return LRESULT(0);
            }
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            slot.with(|cell| {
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
                        win.last_present_at = Instant::now();
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            if run_pending_file_dialog(slot) {
                let _ = InvalidateRect(hwnd, None, false);
            }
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
                slot.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(win) = guard.as_mut() {
                            if win.tab == SettingsTab::Quick {
                                return;
                            }
                            win.sync_live_desktop_fields(true);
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
            slot.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(win) = guard.take() {
                        if win.tab != SettingsTab::Quick {
                            win.preview_flag.store(false, Ordering::Relaxed);
                        }
                    }
                }
            });
            crate::win_monitor::trim_process_memory();
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(windows)]
pub(crate) fn read_clipboard_text_simple() -> Option<String> {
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

fn truncate_text_to_width(
    p: &egui::Painter,
    text: &str,
    font: egui::FontId,
    max_w: f32,
) -> (String, bool) {
    let max_w = max_w.max(16.0);
    if p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x
        <= max_w
    {
        return (text.to_string(), false);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate = format!("{}…", chars[..mid].iter().collect::<String>());
        if p.layout_no_wrap(candidate, font.clone(), Color32::WHITE)
            .size()
            .x
            <= max_w
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let prefix: String = chars[..lo].iter().collect();
    (format!("{}…", prefix.trim_end()), true)
}

fn markdown_inline_job(text: &str, pal: Palette, size: f32, default_color: Color32) -> egui::text::LayoutJob {
    use egui::{FontId, TextFormat};
    let mut job = egui::text::LayoutJob::default();
    let normal_fmt = TextFormat {
        font_id: FontId::proportional(size),
        color: default_color,
        ..Default::default()
    };
    let bold_fmt = TextFormat {
        font_id: FontId::proportional(size),
        color: pal.ink,
        ..Default::default()
    };
    let code_fmt = TextFormat {
        font_id: FontId::monospace((size - 0.5).max(10.5)),
        color: pal.accent,
        background: pal.field_bg,
        ..Default::default()
    };
    let link_fmt = TextFormat {
        font_id: FontId::proportional(size),
        color: pal.primary,
        underline: Stroke::new(1.0_f32, pal.primary),
        ..Default::default()
    };

    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let flush_plain = |job: &mut egui::text::LayoutJob, s: &str| {
        if !s.is_empty() {
            job.append(s, 0.0, normal_fmt.clone());
        }
    };

    while i < bytes.len() {
        // Bold: **text**
        if bytes[i..].starts_with(b"**") {
            if let Some(rel_end) = text[i + 2..].find("**") {
                flush_plain(&mut job, &text[plain_start..i]);
                let inner = &text[i + 2..i + 2 + rel_end];
                if !inner.is_empty() {
                    job.append(inner, 0.0, bold_fmt.clone());
                }
                i = i + 2 + rel_end + 2;
                plain_start = i;
                continue;
            }
        }
        // Inline code: `code`
        if bytes[i] == b'`' {
            if let Some(rel_end) = text[i + 1..].find('`') {
                flush_plain(&mut job, &text[plain_start..i]);
                let inner = &text[i + 1..i + 1 + rel_end];
                if !inner.is_empty() {
                    job.append(&format!(" {inner} "), 0.0, code_fmt.clone());
                }
                i = i + 1 + rel_end + 1;
                plain_start = i;
                continue;
            }
        }
        // Markdown link: [label](url)
        if bytes[i] == b'[' {
            if let Some(mid) = text[i + 1..].find("](") {
                let after_mid = i + 1 + mid + 2;
                if let Some(end) = text[after_mid..].find(')') {
                    flush_plain(&mut job, &text[plain_start..i]);
                    let label = &text[i + 1..i + 1 + mid];
                    if !label.is_empty() {
                        job.append(label, 0.0, link_fmt.clone());
                    }
                    i = after_mid + end + 1;
                    plain_start = i;
                    continue;
                }
            }
        }
        // Advance one UTF-8 char
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        i += ch_len;
    }
    flush_plain(&mut job, &text[plain_start..]);
    job
}

fn render_release_notes_markdown(ui: &mut egui::Ui, pal: Palette, notes: &str) {
    let mut prev_blank = true;
    for raw_line in notes.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                ui.add_space(6.0);
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        // Horizontal rule
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            ui.add_space(6.0);
            let (sep_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep_r, 0.0, pal.border);
            ui.add_space(6.0);
            continue;
        }

        // Headings (# / ## / ###)
        if let Some(h) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("## "))
            .or_else(|| trimmed.strip_prefix("# "))
        {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(h.trim())
                        .size(14.0)
                        .strong()
                        .color(pal.ink),
                )
                .wrap(),
            );
            ui.add_space(3.0);
            continue;
        }

        // Blockquote (> ...)
        if let Some(q) = trimmed.strip_prefix("> ") {
            let job = markdown_inline_job(q.trim(), pal, 12.0, pal.ink_muted);
            egui::Frame::NONE
                .fill(pal.surface_sunken)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width((ui.available_width() - 4.0).max(120.0));
                    ui.add(egui::Label::new(job).wrap());
                });
            ui.add_space(4.0);
            continue;
        }

        // Bullet list (- ... / * ...)
        if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let job = markdown_inline_job(item.trim(), pal, 12.5, pal.ink_secondary);
            ui.horizontal_top(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("•").size(12.5).color(pal.accent));
                ui.add(egui::Label::new(job).wrap());
            });
            ui.add_space(3.0);
            continue;
        }

        // Regular paragraph line
        let job = markdown_inline_job(trimmed, pal, 12.5, pal.ink_secondary);
        ui.add(egui::Label::new(job).wrap());
        ui.add_space(2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_daily_summary_hhmm_format() {
        assert!(is_valid_hhmm("00:00"));
        assert!(is_valid_hhmm("9:05"));
        assert!(is_valid_hhmm("18:00"));
        assert!(is_valid_hhmm("23:59"));
        assert!(!is_valid_hhmm("24:00"));
        assert!(!is_valid_hhmm("18:60"));
        assert!(!is_valid_hhmm("18:5"));
        assert!(!is_valid_hhmm("1800"));
        assert!(!is_valid_hhmm("ab:cd"));
        assert!(!is_valid_hhmm(""));
    }

    #[test]
    fn renders_all_settings_tabs_cleanly() {
        let out_dir = std::env::var("PIXEL_PAL_UI_AUDIT_DIR").ok();
        let w = 1040usize;
        let h = 1120usize;
        let ctx = Context::default();
        install_fonts(&ctx, false);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(false)
            .with_allow_raster_opt(true)
            .with_convert_tris_to_rects(true);

        let mut settings = AppSettings::default();
        settings.theme = "dark".to_string();
        settings.language = "ru".to_string();
        settings.remote_display_enabled = true;
        settings.ios_pwa_enabled = true;
        settings.daily_summary_enabled = true;
        settings.daily_summary_time = "18:00".to_string();

        let (bus, _rx) = EventBus::new();
        let remote = RemoteServerHandle::start(
            bus.clone(),
            false,
            47831,
            "audit_token_123456".to_string(),
            "Clawd".to_string(),
        );
        let skins = load_all_skins();
        let studio_compiled: Option<CompiledSkin> = None;
        let mut achievements = AchievementsData::default();
        if let Some(first) = BRANCHES.first() {
            achievements.levels.insert(first.id.to_string(), 1);
            achievements::equip_item(&mut achievements, first.tiers[0].reward);
        }
        if let Some(second) = BRANCHES.get(1) {
            achievements.levels.insert(second.id.to_string(), 1);
        }

        let last_synced_scale = settings.scale;
        let mut win = SettingsWindow {
            popup: Default::default(),
            search: navigation::Search::new(),
            personal: Default::default(),
            #[cfg(windows)]
            hwnd: HWND::default(),
            #[cfg(target_os = "macos")]
            hwnd: 0,
            bus,
            shared_settings: Arc::new(Mutex::new(settings.clone())),
            preview_flag: Arc::new(AtomicBool::new(false)),
            force_metrics_flag: Arc::new(AtomicBool::new(false)),
            remote,
            qr_cache: None,
            remote_qr_ios: false,
            ctx,
            sw,
            fb: vec![[39, 30, 21, 255]; w * h],
            width: w,
            height: h,
            dpi_scale: 1.0,
            last_dark_titlebar: Some(true),
            last_visuals_dark: None,
            #[cfg(windows)]
            last_present_at: Instant::now(),
            start_time: Instant::now(),
            pending_events: Vec::new(),
            pending_dialog: None,
            cursor_pos: Pos2::ZERO,
            cursor_icon: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            tab: SettingsTab::Skins,
            settings,
            last_synced_scale,
            achievements,
            period: Default::default(),
            daily_stats: DailyStatsData::default(),
            skins,
            skins_loaded: true,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            expanded_branch: None,
            wardrobe_compiled: None,
            wardrobe_tex: None,
            wardrobe_stage: PixelStage::new(),
            studio_json: String::new(),
            studio_skin_name: String::new(),
            studio_name_edited: false,
            studio_mood: CompanionMood::Neutral,
            studio_event: 0,
            studio_variant: 0,
            studio_since: 0.,
            studio_gesture: false,
            studio_compiled,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: Vec::new(),
            delete_confirm_skin: None,
            ignored_apps_text: String::new(),
            local_drives: vec!["C:".to_string(), "D:".to_string()],
            last_metrics: None,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus {
                checking: false,
                installing: false,
                info: Some(UpdateInfo {
                    current_version: env!("CARGO_PKG_VERSION").to_string(),
                    latest_version: "2.4.0".to_string(),
                    title: "Pixel Pal v2.4.0 — Смауг".to_string(),
                    has_update: true,
                    download_url: Some("https://github.com/vaban-ru/pixel-pal/releases/download/v2.4.0/pixel-pal.exe".to_string()),
                    #[cfg(target_os = "macos")]
                    digest: None,
                    release_url: "https://github.com/vaban-ru/pixel-pal/releases/tag/v2.4.0".to_string(),
                    notes: "## Что нового\n\n- **Многоуровневые ачивки** — 10 веток (48 уровней) и 12 секретных достижений.\n- **Гардероб на 5 слотов** — вещи надеваются вместе и работают с любым скином (`attach`).\n- **11 реактивных аур** — реагируют на музыку, печать, ИИ, уборку и показывают реальную фазу луны.\n\n> Подсказка: задержка меню при наведении настраивается в разделе «Внешний вид и поведение».\n\n---\n[Privacy policy](https://github.com/vaban-ru/pixel-pal/blob/main/PRIVACY.md)".to_string(),
                }),
                error: None,
            })),
            toast: None,
            dirty: true,
        };

        let tabs = [
            ("01_skins", SettingsTab::Skins),
            ("studio", SettingsTab::Studio),
            ("smart", SettingsTab::Smart),
            ("general", SettingsTab::General),
            ("cursor", SettingsTab::Finder),
            ("02_breaks", SettingsTab::Breaks),
            ("03_notifications", SettingsTab::Notifications),
            ("04_screenshots", SettingsTab::Screenshots),
            ("05_system", SettingsTab::System),
            ("06_monitor", SettingsTab::Monitor),
            ("07_remote", SettingsTab::Remote),
            ("memory", SettingsTab::Memory),
            ("reminders", SettingsTab::Reminders),
            ("quick", SettingsTab::Quick),
            ("08_stats", SettingsTab::Stats),
            ("09_achievements", SettingsTab::Achievements),
            ("09b_wardrobe", SettingsTab::Wardrobe),
            ("10_updates", SettingsTab::Updates),
        ];

        for (name, tab) in tabs {
            win.tab = tab;
            // Two frames so layout caches & hover/min-height settle
            win.render_frame();
            win.render_frame();
            assert!(win.fb.iter().any(|px| px != &win.fb[0]), "blank tab: {name}");
            if let Some(ref dir) = out_dir {
                let _ = std::fs::create_dir_all(dir);
                let path = std::path::Path::new(dir).join(format!("{name}.png"));
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in &win.fb {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
                let file = std::fs::File::create(&path).unwrap();
                let mut enc = png::Encoder::new(file, w as u32, h as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(&rgba).unwrap();
            }
        }

        if let Some(ref dir) = out_dir {
            let save_png = |win: &SettingsWindow, fname: &str| {
                let (w, h) = (win.width, win.height);
                let path = std::path::Path::new(dir).join(fname);
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in &win.fb {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                }
                let file = std::fs::File::create(&path).unwrap();
                let mut enc = png::Encoder::new(file, w as u32, h as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(&rgba).unwrap();
            };

            for scale in [1.0_f32, 1.25, 1.5, 2.0] {
                win.dpi_scale = scale;
                for (name, paths, height) in [
                    ("drop", vec!["Вечер на берегу.png".into()], 283.),
                    ("batch", vec!["1.png".into(), "2.jpg".into()], 283.),
                    ("other", vec!["Пример.txt".into()], 145.),
                    ("reminder", vec![], 243.),
                ] {
                    win.tab = SettingsTab::Quick;
                    win.popup = popup::Panel::new((!paths.is_empty()).then_some(crate::file_actions::DropMenu {
                        paths, bus: win.bus.clone(), lang: Lang::Ru, trash: true,
                    }));
                    win.width = (358. * scale).round() as usize;
                    win.height = (height * scale).round() as usize;
                    win.fb.resize(win.width * win.height, [0; 4]);
                    win.render_frame();
                    win.render_frame();
                    let suffix = if scale == 1. { String::new() } else { format!("_{}", (scale * 100.) as u32) };
                    save_png(&win, &format!("{name}{suffix}.png"));
                }
            }
            win.dpi_scale = 1.;
            win.popup = Default::default();
            win.width = 920;
            win.height = 600;
            win.fb.resize(win.width * win.height, [0; 4]);
            win.settings.language = "en".into();
            win.navigate(SettingsTab::General, None);
            win.render_frame();
            win.pending_events.push(Event::Key {
                key: Key::F, physical_key: Some(Key::F), pressed: true, repeat: false,
                modifiers: Modifiers::CTRL,
            });
            win.render_frame();
            win.pending_events.push(Event::Text("шрифт".into()));
            win.render_frame();
            assert_eq!(win.search.query, "шрифт");
            win.render_frame();
            save_png(&win, "search_en.png");
            win.pending_events.push(Event::Key {
                key: Key::Enter, physical_key: Some(Key::Enter), pressed: true, repeat: false,
                modifiers: Modifiers::NONE,
            });
            win.render_frame();
            win.render_frame();
            assert_eq!(win.tab, SettingsTab::Notifications);
            assert!(win.search.query.is_empty());
            win.render_frame();
            save_png(&win, "result_en.png");
            win.settings.language = "ru".into();
            win.settings.theme = "light".into();
            win.search.query = "очень длинная строка поиска по настройкам".into();
            win.render_frame();
            win.render_frame();
            save_png(&win, "search_long.png");
            let pos = Pos2::new(206., 91.);
            for pressed in [true, false] {
                win.pending_events.push(Event::PointerMoved(pos));
                win.pending_events.push(Event::PointerButton {
                    pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
                });
                win.render_frame();
            }
            assert!(win.search.query.is_empty());
            win.render_frame();
            save_png(&win, "search_clear.png");
            win.width = w;
            win.height = h;
            win.fb.resize(w * h, [0; 4]);
            win.settings.theme = "dark".into();
            win.navigate(SettingsTab::Breaks, None);
            win.pending_events.push(Event::PointerMoved(Pos2::new(625.0, 882.0)));
            win.render_frame();
            win.render_frame();
            save_png(&win, "11_breaks_hover_dark.png");

            win.settings.theme = "light".to_string();
            win.last_dark_titlebar = Some(false);
            win.pending_events.push(Event::PointerMoved(Pos2::new(625.0, 882.0)));
            win.render_frame();
            win.render_frame();
            save_png(&win, "12_breaks_hover_light.png");

            // Verify focused "Игнорируемые приложения" input (Dark)
            win.settings.theme = "dark".to_string();
            win.last_dark_titlebar = Some(true);
            win.tab = SettingsTab::Notifications;
            win.ignored_apps_text = "Discord, Steam".to_string();
            win.pending_events.push(Event::PointerMoved(Pos2::new(400.0, 560.0)));
            win.pending_events.push(Event::PointerButton {
                pos: Pos2::new(400.0, 560.0),
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            });
            win.render_frame();
            win.pending_events.push(Event::PointerButton {
                pos: Pos2::new(400.0, 560.0),
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            win.render_frame();
            win.render_frame();
            save_png(&win, "13_notifications_focus.png");
            crate::reminders::QUEUE.with_borrow_mut(|q| {
                q.put(
                    None,
                    "Забрать заказ".into(),
                    chrono::Local::now().timestamp() - 900,
                    0,
                );
                q.put(None, "Встреча".into(), chrono::Local::now().timestamp() + 3600, 0);
            });
            for theme in ["light", "dark"] {
                win.settings.theme = theme.to_string();
                for (name, tab, w, h) in [
                    ("memory", SettingsTab::Memory, 920, 650),
                    ("reminders", SettingsTab::Reminders, 920, 940),
                    ("finder", SettingsTab::Finder, 920, 1380),
                    ("recording", SettingsTab::Reminders, 900, 760),
                    ("history", SettingsTab::Stats, 940, 940),
                    ("quick", SettingsTab::Quick, 358, 243),
                ] {
                    win.navigate(tab, None);
                    if name=="history" {
                        win.period.period = period::Period::All;
                        win.daily_stats.history=(1..=800).map(|ago|crate::daily_stats::DayStats{
                            date:(chrono::Local::now().date_naive()-chrono::Duration::days(ago)).to_string(),
                            work_sec:13220, rest_sec:3820,breaks:2,..Default::default()
                        }).collect();
                    }
                    win.width = w;
                    win.height = h;
                    win.fb.resize(w * h, [0; 4]);
                    win.personal = Default::default();
                    win.personal.focus = tab == SettingsTab::Quick;
                    win.recording_hotkey = if name=="recording"{RecordingHotkey::Reminder}else{RecordingHotkey::None};
                    win.render_frame();
                    if tab == SettingsTab::Quick {
                        win.pending_events
                            .push(Event::Text("Через 20 минут выключить духовку".into()));
                    }
                    win.render_frame();
                    win.render_frame();
                    save_png(&win, &format!("{name}_{theme}.png"));
                    if name=="reminders" || name=="history" {
                        let pos=if name=="history"{win.period.custom_button}else{Pos2::new(460.,244.)};
                        for pressed in [true,false]{
                            win.pending_events.push(Event::PointerMoved(pos));
                            win.pending_events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Modifiers::NONE});
                            win.render_frame();
                        }
                        win.render_frame();
                        save_png(&win,&format!("clicked_{name}_{theme}.png"));
                        if name=="reminders" {
                            assert!(win.recording_hotkey==RecordingHotkey::Reminder);
                            if cfg!(windows) && theme=="dark" {
                                assert!(win.handle_hotkey_record(0x87));
                                assert!(win.recording_hotkey==RecordingHotkey::None);
                                let saved = storage::load_settings().reminder_hotkey;
                                assert!(saved.ends_with("F24"));
                                assert!(crate::screenshot::bind_shortcut(win.bus.main_hwnd(),crate::screenshot::REMINDER,""));
                            }else{
                                assert!(win.handle_hotkey_record(0x1b));
                            }
                        }else{
                            assert!(win.period.period==period::Period::Custom);
                            win.period.period=period::Period::All;
                            win.render_frame();
                        }
                    }
                    if name=="history" {
                        win.pending_events.push(Event::PointerMoved(Pos2::new(420.,730.)));
                        win.pending_events.push(Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: Vec2::new(0.,-60000.),
                            modifiers: Modifiers::NONE,
                            phase:egui::TouchPhase::Move,
                        });
                        for _ in 0..5 {win.render_frame();}
                        save_png(&win,&format!("scrolled_{theme}.png"));
                    }
                }
            }
        }
    }

    #[test]
    fn missed_reminder_delay_chip_strips_old_datetime_prefix() {
        let now = chrono::Local::now();
        let mut p = personal::Panel::default();
        p.input = "01.01.2020 12:30 Позвонить врачу".to_string();
        p.set_delay(15, now);
        assert_eq!(p.input, "Позвонить врачу");
        assert_eq!(p.selected_delay, Some(15));
        assert!(p.preset.is_some_and(|ts| ts >= now.timestamp() + 14 * 60));
    }

    #[test]
    fn settings_ram_fixes_live_field_sync_and_ios_pwa_tab_render() {
        let ctx = Context::default();
        install_fonts(&ctx, true);
        let ctx_full = Context::default();
        install_fonts(&ctx_full, false);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(false)
            .with_allow_raster_opt(true)
            .with_convert_tris_to_rects(true);

        let mut settings = AppSettings::default();
        settings.scale = 1.0;
        settings.remote_display_enabled = false;
        settings.ios_pwa_enabled = true;
        let shared = Arc::new(Mutex::new(settings.clone()));
        let (bus, _rx) = EventBus::new();
        let remote = RemoteServerHandle::start(
            bus.clone(),
            false,
            47831,
            "test_tok".to_string(),
            "Clawd".to_string(),
        );
        remote.set_ios_pwa_enabled(true);
        let skins = load_all_skins();

        let mut win = SettingsWindow {
            popup: Default::default(),
            search: navigation::Search::new(),
            personal: Default::default(),
            #[cfg(windows)]
            hwnd: HWND::default(),
            #[cfg(target_os = "macos")]
            hwnd: 0,
            bus,
            shared_settings: shared.clone(),
            preview_flag: Arc::new(AtomicBool::new(false)),
            force_metrics_flag: Arc::new(AtomicBool::new(false)),
            remote,
            qr_cache: None,
            remote_qr_ios: true,
            ctx: ctx_full,
            sw,
            fb: vec![[0; 4]; 960 * 760],
            width: 960,
            height: 760,
            dpi_scale: 1.0,
            last_dark_titlebar: Some(true),
            last_visuals_dark: None,
            #[cfg(windows)]
            last_present_at: Instant::now(),
            start_time: Instant::now(),
            pending_events: Vec::new(),
            pending_dialog: None,
            cursor_pos: Pos2::ZERO,
            cursor_icon: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            tab: SettingsTab::Skins,
            settings,
            last_synced_scale: 1.0,
            achievements: AchievementsData::default(),
            period: Default::default(),
            daily_stats: DailyStatsData::default(),
            skins,
            skins_loaded: true,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            expanded_branch: None,
            wardrobe_compiled: None,
            wardrobe_tex: None,
            wardrobe_stage: PixelStage::new(),
            studio_json: String::new(),
            studio_skin_name: String::new(),
            studio_name_edited: false,
            studio_mood: CompanionMood::Neutral,
            studio_event: 0,
            studio_variant: 0,
            studio_since: 0.0,
            studio_gesture: false,
            studio_compiled: None,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: Vec::new(),
            delete_confirm_skin: None,
            ignored_apps_text: String::new(),
            local_drives: vec!["C:".to_string()],
            last_metrics: None,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus::default())),
            toast: None,
            dirty: false,
        };

        // 1. Static Skins tab does not burn timer frames; Studio & Wardrobe do.
        assert!(!win.needs_timer_frame());
        win.tab = SettingsTab::Studio;
        assert!(win.needs_timer_frame());
        win.tab = SettingsTab::Wardrobe;
        assert!(win.needs_timer_frame());
        win.tab = SettingsTab::Skins;

        // 2. Wardrobe accessory thumbnails compile skin once and reuse wardrobe_compiled.
        assert!(win.wardrobe_compiled.is_none());
        let _ = win.ensure_acc_thumb("crown", true);
        assert!(win.wardrobe_compiled.is_some());
        let ptr_before = win.wardrobe_compiled.as_ref().unwrap().1.skin.id.as_ptr();
        let _ = win.ensure_acc_thumb("wizard_hat", false);
        assert_eq!(win.wardrobe_compiled.as_ref().unwrap().1.skin.id.as_ptr(), ptr_before);

        // 3. Live desktop-mutated fields are preserved on commit and WM_CLOSE.
        {
            let mut live = shared.lock().unwrap();
            live.pos_x = Some(444);
            live.pos_y = Some(555);
            live.scale = 1.35;
            live.hub_width = Some(380);
            live.hub_height = Some(290);
            live.smoke_prompt_answered = true;
        }
        win.sync_live_desktop_fields(false);
        assert_eq!(win.settings.pos_x, Some(444));
        assert_eq!(win.settings.pos_y, Some(555));
        assert!((win.settings.scale - 1.35).abs() < 1e-6);
        assert_eq!(win.settings.hub_width, Some(380));
        assert_eq!(win.settings.hub_height, Some(290));
        assert!(win.settings.smoke_prompt_answered);

        // User drags slider in Settings to 1.6 -> commit preserves slider change!
        win.settings.scale = 1.6;
        win.sync_live_desktop_fields(false);
        assert!((win.settings.scale - 1.6).abs() < 1e-6);

        // On WM_CLOSE (force_scale = true), live desktop scale wins.
        shared.lock().unwrap().scale = 1.2;
        win.sync_live_desktop_fields(true);
        assert!((win.settings.scale - 1.2).abs() < 1e-6);

        // 4. Remote tab renders iOS PWA QR mode cleanly even when Android server is off.
        win.tab = SettingsTab::Remote;
        win.remote_qr_ios = true;
        win.render_frame();
        win.render_frame();
        assert!(win.fb.iter().any(|px| px != &win.fb[0]));
        assert!(win.qr_cache.as_ref().is_some_and(|(u, _)| u.starts_with("http://")));
    }

    #[test]
    fn studio_and_wardrobe_survive_150_frames_and_tab_switches_without_blank_ui() {
        let w = 840usize;
        let h = 620usize;
        let ctx = Context::default();
        install_fonts(&ctx, false);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(false)
            .with_allow_raster_opt(true)
            .with_convert_tris_to_rects(true);

        let mut settings = AppSettings::default();
        settings.theme = "dark".to_string();
        settings.language = "en".to_string();
        let (bus, _rx) = EventBus::new();
        let remote = RemoteServerHandle::start(
            bus.clone(),
            false,
            0,
            "test_tok".to_string(),
            "Clawd".to_string(),
        );
        let skins = load_all_skins();
        let studio_compiled: Option<CompiledSkin> = None;

        let mut win = SettingsWindow {
            popup: Default::default(),
            search: navigation::Search::new(),
            personal: Default::default(),
            #[cfg(windows)]
            hwnd: HWND::default(),
            #[cfg(target_os = "macos")]
            hwnd: 0,
            bus,
            shared_settings: Arc::new(Mutex::new(settings.clone())),
            preview_flag: Arc::new(AtomicBool::new(false)),
            force_metrics_flag: Arc::new(AtomicBool::new(false)),
            remote,
            qr_cache: None,
            remote_qr_ios: false,
            ctx,
            sw,
            fb: vec![[0; 4]; w * h],
            width: w,
            height: h,
            dpi_scale: 1.0,
            last_dark_titlebar: Some(true),
            last_visuals_dark: None,
            #[cfg(windows)]
            last_present_at: Instant::now(),
            start_time: Instant::now(),
            pending_events: Vec::new(),
            pending_dialog: None,
            cursor_pos: Pos2::ZERO,
            cursor_icon: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            tab: SettingsTab::Studio,
            settings,
            last_synced_scale: 1.0,
            achievements: AchievementsData::default(),
            period: Default::default(),
            daily_stats: DailyStatsData::default(),
            skins,
            skins_loaded: true,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            expanded_branch: None,
            wardrobe_compiled: None,
            wardrobe_tex: None,
            wardrobe_stage: PixelStage::new(),
            studio_json: String::new(),
            studio_skin_name: String::new(),
            studio_name_edited: false,
            studio_mood: CompanionMood::Neutral,
            studio_event: 0,
            studio_variant: 0,
            studio_since: 0.0,
            studio_gesture: false,
            studio_compiled,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: Vec::new(),
            delete_confirm_skin: None,
            ignored_apps_text: String::new(),
            local_drives: vec!["C:".to_string()],
            last_metrics: None,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus::default())),
            toast: None,
            dirty: false,
        };

        let pal = Palette::for_mode(true);
        let bg_px = [pal.bg.b(), pal.bg.g(), pal.bg.r(), 255];
        let surf_px = [pal.surface.b(), pal.surface.g(), pal.surface.r(), 255];

        // Count text/icon pixels in the sidebar (x: 16..220, y: 80..520) and right-pane header
        // (x: 260..800, y: 16..120), both strictly outside the Studio/Wardrobe preview boxes.
        let count_ui_pixels = |win: &SettingsWindow| -> (usize, usize) {
            let mut sidebar_non_surf = 0usize;
            for y in 80..520 {
                let row = y * win.width;
                for x in 16..220 {
                    let px = win.fb[row + x];
                    if px != surf_px && px != bg_px {
                        sidebar_non_surf += 1;
                    }
                }
            }
            let mut header_non_bg = 0usize;
            for y in 16..120 {
                let row = y * win.width;
                for x in 260..800 {
                    let px = win.fb[row + x];
                    if px != bg_px {
                        header_non_bg += 1;
                    }
                }
            }
            (sidebar_non_surf, header_non_bg)
        };

        // 155 consecutive frames on Studio (previously went blank after frame 120!)
        for _ in 0..155 {
            win.render_frame();
        }
        let (sb_studio, hdr_studio) = count_ui_pixels(&win);
        assert!(
            sb_studio > 500,
            "Sidebar text/widgets must remain rendered after 155 Studio frames (got {sb_studio} px)"
        );
        assert!(
            hdr_studio > 500,
            "Studio header/tabs outside preview rect must remain rendered after 155 frames (got {hdr_studio} px)"
        );

        // Switch to Wardrobe and render 155 more consecutive frames
        win.navigate(SettingsTab::Wardrobe, None);
        for _ in 0..155 {
            win.render_frame();
        }
        let (sb_wardrobe, hdr_wardrobe) = count_ui_pixels(&win);
        assert!(
            sb_wardrobe > 500,
            "Sidebar text/widgets must remain rendered after 155 Wardrobe frames (got {sb_wardrobe} px)"
        );
        assert!(
            hdr_wardrobe > 500,
            "Wardrobe header/tabs outside preview rect must remain rendered after 155 frames (got {hdr_wardrobe} px)"
        );

        // Switch to Skins and General tabs and confirm text/UI still renders cleanly
        for tab in [SettingsTab::Skins, SettingsTab::General] {
            win.navigate(tab, None);
            win.render_frame();
            win.render_frame();
            let (sb, hdr) = count_ui_pixels(&win);
            assert!(
                sb > 500 && hdr > 500,
                "Tab {tab:?} must render text/UI cleanly after Studio/Wardrobe (sb={sb}, hdr={hdr})"
            );
        }
    }

    #[test]
    fn screenshots_tab_renders_hide_on_screenshot_states_and_search() {
        let w = 960usize;
        let h = 680usize;
        let ctx = Context::default();
        install_fonts(&ctx, false);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(false)
            .with_allow_raster_opt(true)
            .with_convert_tris_to_rects(true);

        let settings = AppSettings::default();
        assert!(settings.hide_on_screenshot);

        let (bus, _rx) = EventBus::new();
        let remote = RemoteServerHandle::start(bus.clone(), false, 0, String::new(), "Test".into());
        let last_synced_scale = settings.scale;
        let mut win = SettingsWindow {
            popup: Default::default(),
            search: navigation::Search::new(),
            personal: Default::default(),
            #[cfg(windows)]
            hwnd: HWND::default(),
            #[cfg(target_os = "macos")]
            hwnd: 0,
            bus,
            shared_settings: Arc::new(Mutex::new(settings.clone())),
            preview_flag: Arc::new(AtomicBool::new(false)),
            force_metrics_flag: Arc::new(AtomicBool::new(false)),
            remote,
            qr_cache: None,
            remote_qr_ios: false,
            ctx,
            sw,
            fb: vec![[39, 30, 21, 255]; w * h],
            width: w,
            height: h,
            dpi_scale: 1.0,
            last_dark_titlebar: Some(true),
            last_visuals_dark: None,
            #[cfg(windows)]
            last_present_at: Instant::now(),
            start_time: Instant::now(),
            pending_events: Vec::new(),
            pending_dialog: None,
            cursor_pos: Pos2::ZERO,
            cursor_icon: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            tab: SettingsTab::Screenshots,
            settings,
            last_synced_scale,
            achievements: AchievementsData::default(),
            period: Default::default(),
            daily_stats: DailyStatsData::default(),
            skins: Vec::new(),
            skins_loaded: false,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            expanded_branch: None,
            wardrobe_compiled: None,
            wardrobe_tex: None,
            wardrobe_stage: PixelStage::new(),
            studio_json: String::new(),
            studio_skin_name: String::new(),
            studio_name_edited: false,
            studio_mood: CompanionMood::Neutral,
            studio_event: 0,
            studio_variant: 0,
            studio_since: 0.,
            studio_gesture: false,
            studio_compiled: None,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: Vec::new(),
            delete_confirm_skin: None,
            ignored_apps_text: String::new(),
            local_drives: vec!["C:".to_string()],
            last_metrics: None,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus::default())),
            toast: None,
            dirty: true,
        };

        // Render with hide_on_screenshot = true and false in both RU and EN
        for hide in [true, false] {
            for lang in ["ru", "en"] {
                win.settings.hide_on_screenshot = hide;
                win.settings.language = lang.to_string();
                win.render_frame();
                win.render_frame();
                assert!(
                    win.fb.iter().any(|px| px != &win.fb[0]),
                    "blank Screenshots tab for hide={hide}, lang={lang}"
                );
            }
        }

        // Verify i18n search terms for Screenshots cover RU & EN hide-companion queries
        let terms = K::Screenshots.terms().to_lowercase();
        for kw in ["скрывать", "помощника", "hide"] {
            assert!(
                terms.contains(kw),
                "K::Screenshots search terms missing '{kw}': {terms}"
            );
        }

        // Verify lazy skin loading: rendering Screenshots/Remote keeps skins unloaded,
        // switching to Skins/Studio/Wardrobe loads them automatically on demand.
        assert!(!win.skins_loaded, "Screenshots tab must not eagerly load all skins");
        assert!(win.skins.is_empty());
        win.tab = SettingsTab::Remote;
        win.render_frame();
        assert!(!win.skins_loaded, "Remote tab must not eagerly load all skins");
        assert!(win.skins.is_empty());
        win.tab = SettingsTab::Skins;
        win.render_frame();
        assert!(win.skins_loaded, "Entering Skins tab must lazily load skins");
        assert!(!win.skins.is_empty());
    }

    #[test]
    fn skins_long_cyrillic_name_studio_name_edit_and_narrow_layouts_render_cleanly() {
        let ctx = Context::default();
        install_fonts(&ctx, false);
        let sw = EguiSoftwareRender::new(ColorFieldOrder::Bgra)
            .with_caching(false)
            .with_allow_raster_opt(true)
            .with_convert_tris_to_rects(true);

        let mut settings = AppSettings::default();
        settings.theme = "dark".to_string();
        settings.language = "ru".to_string();
        settings.smoke_timer_enabled = false;
        let (bus, _rx) = EventBus::new();
        let remote = RemoteServerHandle::start(bus.clone(), false, 0, String::new(), "Test".into());

        let mut skins = load_all_skins();
        // Inject a custom skin with a 50+ char Cyrillic name (reproducing ChatGPT screenshot overflow)
        let mut long_rec = skins[0].clone();
        long_rec.id = "custom-long-chatgpt-test".to_string();
        long_rec.name = "Изображение ChatGPT 24 Дек. 2026 Г., 22-45-01 Огромное".to_string();
        long_rec.builtin = false;
        skins.insert(0, long_rec);

        let mut achievements = AchievementsData::default();
        if let Some(first) = BRANCHES.first() {
            achievements.levels.insert(first.id.to_string(), 3);
            achievements::equip_item(&mut achievements, first.tiers[0].reward);
        }

        let sample_json = include_str!("../skins/clawd.json").to_string();
        let studio_compiled: Option<CompiledSkin> = None;
        let mut win = SettingsWindow {
            popup: Default::default(),
            search: navigation::Search::new(),
            personal: Default::default(),
            #[cfg(windows)]
            hwnd: HWND::default(),
            #[cfg(target_os = "macos")]
            hwnd: 0,
            bus,
            shared_settings: Arc::new(Mutex::new(settings.clone())),
            preview_flag: Arc::new(AtomicBool::new(false)),
            force_metrics_flag: Arc::new(AtomicBool::new(false)),
            remote,
            qr_cache: None,
            remote_qr_ios: false,
            ctx,
            sw,
            fb: vec![[0; 4]; 680 * 720],
            width: 680,
            height: 720,
            dpi_scale: 1.0,
            last_dark_titlebar: Some(true),
            last_visuals_dark: None,
            #[cfg(windows)]
            last_present_at: Instant::now(),
            start_time: Instant::now(),
            pending_events: Vec::new(),
            pending_dialog: None,
            cursor_pos: Pos2::ZERO,
            cursor_icon: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            tab: SettingsTab::Skins,
            settings,
            last_synced_scale: 1.0,
            achievements,
            period: Default::default(),
            daily_stats: DailyStatsData::default(),
            skins,
            skins_loaded: true,
            skin_thumbs: HashMap::new(),
            acc_thumbs: HashMap::new(),
            expanded_branch: BRANCHES.first().map(|b| b.id),
            wardrobe_compiled: None,
            wardrobe_tex: None,
            wardrobe_stage: PixelStage::new(),
            studio_json: sample_json,
            studio_skin_name: String::new(),
            studio_name_edited: false,
            studio_mood: CompanionMood::Neutral,
            studio_event: 0,
            studio_variant: 0,
            studio_since: 0.0,
            studio_gesture: false,
            studio_compiled,
            studio_tex: None,
            studio_stage: PixelStage::new(),
            studio_errors: Vec::new(),
            studio_warnings: vec![
                "Очень длинное предупреждение валидации скина, которое должно аккуратно переноситься".to_string(),
            ],
            delete_confirm_skin: None,
            ignored_apps_text: String::new(),
            local_drives: vec!["C:".to_string()],
            last_metrics: None,
            recording_hotkey: RecordingHotkey::None,
            update_status: Arc::new(Mutex::new(UpdateUiStatus::default())),
            toast: None,
            dirty: true,
        };

        // 1. Starts with studio_compiled = None; editing studio_skin_name updates JSON & compiles preview.
        assert!(win.studio_compiled.is_none());
        win.sync_studio_name_from_json();
        assert!(!win.studio_skin_name.is_empty());
        win.studio_skin_name = "Кибер Кот".to_string();
        win.apply_studio_skin_name_to_json();
        let parsed: serde_json::Value = serde_json::from_str(&win.studio_json).unwrap();
        assert_eq!(parsed.get("name").and_then(|v| v.as_str()), Some("Кибер Кот"));

        // 1b. Markdown-fenced ```json syncs studio_skin_name, and editing JSON does NOT overwrite or reformat the buffer.
        let compact_fenced = format!(
            "```json\n{}\n```",
            include_str!("../skins/clawd.json").trim()
        );
        win.studio_name_edited = true;
        win.studio_skin_name = "Edited Before Paste".to_string();
        win.studio_json = compact_fenced.clone();
        win.on_studio_json_changed();
        assert!(
            !win.studio_name_edited,
            "editing JSON must reset studio_name_edited"
        );
        assert_eq!(
            win.studio_json, compact_fenced,
            "editing JSON must never reformat or overwrite the user's buffer"
        );
        assert_eq!(
            win.studio_skin_name, "Clawd",
            "fenced ```json must still populate studio_skin_name"
        );
        // Editing the name field on fenced JSON still strips fences and updates the name.
        win.studio_skin_name = "Fenced Cat".to_string();
        win.apply_studio_skin_name_to_json();
        let reparsed: serde_json::Value = serde_json::from_str(&win.studio_json).unwrap();
        assert_eq!(
            reparsed.get("name").and_then(|v| v.as_str()),
            Some("Fenced Cat")
        );

        // 2. Render Skins, Studio, Wardrobe, Achievements (expanded), and Breaks (disabled & enabled Smoke Timer)
        // at both narrow 680px and default 940px widths; also verify studio_compiled is lazy & dropped off Studio tab.
        for (w, h) in [(680usize, 720usize), (940usize, 740usize)] {
            win.width = w;
            win.height = h;
            win.fb.resize(w * h, [0; 4]);
            for tab in [
                SettingsTab::Skins,
                SettingsTab::Studio,
                SettingsTab::Wardrobe,
                SettingsTab::Achievements,
                SettingsTab::Breaks,
            ] {
                win.tab = tab;
                win.render_frame();
                win.render_frame();
                if tab == SettingsTab::Studio {
                    assert!(win.studio_compiled.is_some(), "Studio tab must lazily compile preview");
                } else {
                    assert!(
                        win.studio_compiled.is_none(),
                        "Non-Studio tab {tab:?} must drop studio_compiled to save RAM"
                    );
                }
                assert!(
                    win.fb.iter().any(|px| px != &win.fb[0]),
                    "Tab {tab:?} rendered blank at {w}x{h}"
                );
            }
            win.settings.smoke_timer_enabled = true;
            win.tab = SettingsTab::Breaks;
            win.render_frame();
            win.settings.smoke_timer_enabled = false;
        }
    }
}

#[test]
#[cfg(windows)]
fn separate_quick_window_and_enter() {
    let (bus, _rx) = EventBus::new();
    let shared = Arc::new(Mutex::new(AppSettings::default()));
    let remote = RemoteServerHandle::start(bus.clone(), false, 0, String::new(), "Test".into());
    let open = |tab| {
        open_or_focus(
            bus.clone(),
            shared.clone(),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
            remote.clone(),
            Default::default(),
            None,
            (700, 600, 740),
            Some(tab),
            None,
        )
    };
    open("memory");
    let settings = SETTINGS_WIN.with_borrow(|w| w.as_ref().unwrap().hwnd);
    open("quick");
    let quick = QUICK_WIN.with_borrow_mut(|w| {
        let win = w.as_mut().unwrap();
        win.pending_events.push(Event::Text("15м чай".into()));
        win.render_frame();
        assert_eq!(win.personal.input, "15м чай");
        win.pending_events.push(Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        win.render_frame();
        win.hwnd
    });
    let count = crate::reminders::QUEUE.with_borrow(|q| q.items.len());
    unsafe {
        let _ = DestroyWindow(quick);
    }
    SETTINGS_WIN.with_borrow(|w| {
        assert!(w
            .as_ref()
            .is_some_and(|s| s.hwnd == settings && s.tab == SettingsTab::Memory))
    });
    unsafe {
        let _ = DestroyWindow(settings);
    }
    assert_ne!(settings, quick);
    assert_eq!(count, 1);
}
