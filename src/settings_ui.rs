//! Pure-Rust lazy-created Settings Control Panel window using Win32 + egui 0.34 + egui_software_backend.
//! Completely destroyed on close so 0 bytes of UI/texture RAM remain in idle.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::{
    Color32, ColorImage, Context, Event, FontData, FontDefinitions, FontFamily, Key, Modifiers,
    PointerButton, Pos2, RawInput, Rect, RichText, Stroke, TextureHandle, TextureOptions, Vec2,
    Visuals,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, KillTimer, LoadCursorW,
    LoadIconW, RegisterClassW, SetForegroundWindow, SetTimer, ShowWindow, CS_DBLCLKS,
    CW_USEDEFAULT, IDC_ARROW, SW_RESTORE, SW_SHOW, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_OVERLAPPEDWINDOW,
};

use crate::achievements::ACHIEVEMENTS;
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::skin_engine::{render_skin, CompiledSkin, CompanionMood, PixelStage, RenderState};
use crate::skins::{load_all_skins, validate_skin_json, SkinRecord, SKIN_PROMPT};
use crate::storage::{self, AchievementsData, AppSettings};
use crate::sys_monitor::{self, SysMetricsPayload};
use crate::sys_monitor_fmt::{build_hud_rows, LevelClass};
use crate::updater::{self, UpdateInfo};

const SETTINGS_CLASS: windows::core::PCWSTR = w!("PixelPalNativeSettings");
const SETTINGS_TIMER_ID: usize = 42;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Skins,
    Breaks,
    Notifications,
    Screenshots,
    System,
    Monitor,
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

struct SettingsWindow {
    hwnd: HWND,
    bus: EventBus,
    shared_settings: Arc<Mutex<AppSettings>>,
    preview_flag: Arc<AtomicBool>,
    force_metrics_flag: Arc<AtomicBool>,

    ctx: Context,
    sw: EguiSoftwareRender,
    fb: Vec<[u8; 4]>,
    width: usize,
    height: usize,
    dpi_scale: f32,
    start_time: Instant,
    pending_events: Vec<Event>,
    cursor_pos: Pos2,

    // UI state
    tab: SettingsTab,
    settings: AppSettings,
    achievements: AchievementsData,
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
    delete_confirm_skin: Option<(String, String)>, // (id, name)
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
    static SETTINGS_WIN: RefCell<Option<Box<SettingsWindow>>> = const { RefCell::new(None) };
    static SETTINGS_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

pub fn is_open() -> bool {
    SETTINGS_WIN.with(|c| c.borrow().is_some())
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

pub fn open_or_focus(
    bus: EventBus,
    shared_settings: Arc<Mutex<AppSettings>>,
    preview_flag: Arc<AtomicBool>,
    force_metrics_flag: Arc<AtomicBool>,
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
                win.dirty = true;
            }
        });
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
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
                let hicon = LoadIconW(hinst, windows::core::PCWSTR(1 as *const u16)).unwrap_or_default();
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
            960,
            720,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };

        let dpi = GetDpiForWindow(hwnd);
        let dpi_scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };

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
            ctx,
            sw,
            fb: vec![[20, 24, 34, 255]; w * h],
            width: w,
            height: h,
            dpi_scale,
            start_time: Instant::now(),
            pending_events: Vec::new(),
            cursor_pos: Pos2::ZERO,
            tab: start_tab,
            settings,
            achievements,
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

        let _ = SetTimer(hwnd, SETTINGS_TIMER_ID, 60, None);
        let _ = ShowWindow(hwnd, SW_SHOW);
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

    fn commit_settings(&mut self) {
        self.settings.scale = self.settings.scale.clamp(0.5, 2.5);
        self.settings.opacity = self.settings.opacity.clamp(0.25, 1.0);
        self.settings.break_interval_min = self.settings.break_interval_min.clamp(1, 240);
        self.settings.idle_reset_min = self.settings.idle_reset_min.clamp(1, 30);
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
        let rgba = stage.to_rgba_scaled(90, 79);
        let img = ColorImage::from_rgba_unmultiplied([90, 79], &rgba);
        let tex = self
            .ctx
            .load_texture(format!("skin_{}", rec.id), img, TextureOptions::NEAREST);
        self.skin_thumbs.insert(rec.id.clone(), tex.clone());
        tex
    }

    fn ensure_acc_thumb(&mut self, acc_id: &str) -> TextureHandle {
        let key = format!("{}_{}", self.settings.active_skin_id, acc_id);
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
        let rgba = stage.to_rgba_scaled(86, 76);
        let img = ColorImage::from_rgba_unmultiplied([86, 76], &rgba);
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
        let mut st = RenderState::default();
        st.mood = self.studio_mood;
        st.vfx_time = t;
        st.bob_y = (t * 2.5).sin() * 2.0;
        render_skin(&mut self.studio_stage, comp, &st);
        let rgba = self.studio_stage.to_rgba_scaled(135, 118);
        let img = ColorImage::from_rgba_unmultiplied([135, 118], &rgba);
        match self.studio_tex {
            Some(ref mut h) => h.set(img, TextureOptions::NEAREST),
            None => {
                self.studio_tex = Some(self.ctx.load_texture(
                    "studio_preview",
                    img,
                    TextureOptions::NEAREST,
                ));
            }
        }
    }

    fn render_frame(&mut self) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        if self.tab == SettingsTab::Skins {
            self.update_studio_preview();
        }

        let dark = self.is_dark();
        let mut vis = if dark { Visuals::dark() } else { Visuals::light() };
        if dark {
            vis.panel_fill = Color32::from_rgb(15, 21, 34);
            vis.window_fill = Color32::from_rgb(15, 21, 34);
            vis.extreme_bg_color = Color32::from_rgb(10, 15, 26);
            vis.override_text_color = Some(Color32::from_rgb(236, 242, 249));
            vis.widgets.noninteractive.bg_fill = Color32::from_rgb(22, 31, 48);
            vis.widgets.inactive.bg_fill = Color32::from_rgb(30, 41, 59);
            vis.widgets.hovered.bg_fill = Color32::from_rgb(43, 58, 82);
            vis.selection.bg_fill = Color32::from_rgb(14, 165, 233);
        } else {
            vis.panel_fill = Color32::from_rgb(245, 247, 251);
            vis.window_fill = Color32::from_rgb(245, 247, 251);
            vis.selection.bg_fill = Color32::from_rgb(2, 132, 199);
        }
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
            self.build_ui(ui);
        });

        let bg = if dark { [34, 21, 15, 255] } else { [251, 247, 245, 255] };
        self.fb.fill(bg);
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut buf_ref = BufferMutRef::new(&mut self.fb, self.width, self.height);
        self.sw
            .render(&mut buf_ref, &primitives, &out.textures_delta, out.pixels_per_point);
        self.dirty = false;
    }

    fn build_ui(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang();
        let dark = self.is_dark();

        // Sidebar
        egui::Panel::left("nav_panel")
            .resizable(false)
            .exact_size(196.0)
            .show_inside(ui, |ui| {
                ui.add_space(10.0);
                ui.heading(RichText::new("Pixel Pal").strong().size(18.0));
                ui.label(
                    RichText::new(i18n::tr(lang, "Панель управления", "Control Panel"))
                        .weak()
                        .size(11.5),
                );
                ui.add_space(12.0);

                let nav_items = [
                    (SettingsTab::Skins, i18n::tr(lang, "Скины и промпт", "Skins & Prompt")),
                    (SettingsTab::Breaks, i18n::tr(lang, "Перерывы", "Break Reminders")),
                    (SettingsTab::Notifications, i18n::tr(lang, "Уведомления", "Notifications")),
                    (SettingsTab::Screenshots, i18n::tr(lang, "Скриншоты", "Screenshots")),
                    (SettingsTab::System, i18n::tr(lang, "Экран и система", "Display & System")),
                    (SettingsTab::Monitor, i18n::tr(lang, "Мониторинг ПК", "PC Monitor")),
                    (SettingsTab::Achievements, i18n::tr(lang, "Ачивки и фишки", "Achievements")),
                    (SettingsTab::Updates, i18n::tr(lang, "Обновления", "Updates")),
                ];

                for (t, lbl) in nav_items {
                    let selected = self.tab == t;
                    let btn = egui::Button::new(
                        RichText::new(lbl)
                            .size(13.0)
                            .color(if selected { Color32::WHITE } else { ui.visuals().text_color() }),
                    )
                    .min_size(Vec2::new(178.0, 30.0))
                    .fill(if selected {
                        Color32::from_rgb(14, 165, 233)
                    } else {
                        Color32::TRANSPARENT
                    });
                    if ui.add(btn).clicked() {
                        self.tab = t;
                        self.recording_hotkey = RecordingHotkey::None;
                        self.sync_preview_flag();
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(8.0);
                    let mut dnd = self.settings.dnd;
                    if ui
                        .checkbox(&mut dnd, i18n::tr(lang, "Не беспокоить", "Do Not Disturb"))
                        .changed()
                    {
                        self.settings.dnd = dnd;
                        self.commit_settings();
                    }
                    ui.add_space(4.0);
                    let theme_lbl = match self.settings.theme.as_str() {
                        "dark" => i18n::tr(lang, "Тема: тёмная", "Theme: Dark"),
                        "light" => i18n::tr(lang, "Тема: светлая", "Theme: Light"),
                        _ => i18n::tr(lang, "Тема: система", "Theme: System"),
                    };
                    if ui.add(egui::Button::new(theme_lbl).min_size(Vec2::new(178.0, 26.0))).clicked() {
                        self.settings.theme = match self.settings.theme.as_str() {
                            "system" => "dark".to_string(),
                            "dark" => "light".to_string(),
                            _ => "system".to_string(),
                        };
                        self.commit_settings();
                    }
                    ui.add_space(3.0);
                    let lang_lbl = i18n::tr(lang, "Язык: Русский", "Language: English");
                    if ui.add(egui::Button::new(lang_lbl).min_size(Vec2::new(178.0, 26.0))).clicked() {
                        self.settings.language = if self.settings.language == "en" {
                            "ru".to_string()
                        } else {
                            "en".to_string()
                        };
                        self.commit_settings();
                    }
                    ui.separator();
                });
            });

        // Main content area
        egui::CentralPanel::default().show_inside(ui, |ui| {
            // Toast banner
            if let Some((ref msg, exp)) = self.toast {
                if Instant::now() < exp {
                    egui::Frame::NONE
                        .fill(Color32::from_rgb(14, 165, 233))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).color(Color32::WHITE).strong());
                        });
                    ui.add_space(6.0);
                } else {
                    self.toast = None;
                }
            }

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.add_space(6.0);
                match self.tab {
                    SettingsTab::Skins => self.ui_skins_tab(ui, lang, dark),
                    SettingsTab::Breaks => self.ui_breaks_tab(ui, lang),
                    SettingsTab::Notifications => self.ui_notifications_tab(ui, lang),
                    SettingsTab::Screenshots => self.ui_screenshots_tab(ui, lang),
                    SettingsTab::System => self.ui_system_tab(ui, lang),
                    SettingsTab::Monitor => self.ui_monitor_tab(ui, lang, dark),
                    SettingsTab::Achievements => self.ui_achievements_tab(ui, lang, dark),
                    SettingsTab::Updates => self.ui_updates_tab(ui, lang),
                }
                ui.add_space(16.0);
            });
        });
    }

    fn card<R>(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui) -> R) {
        let dark = ui.visuals().dark_mode;
        let fill = if dark {
            Color32::from_rgb(20, 29, 46)
        } else {
            Color32::WHITE
        };
        let border = if dark {
            Color32::from_rgb(44, 60, 88)
        } else {
            Color32::from_rgb(203, 213, 225)
        };
        egui::Frame::NONE
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if !title.is_empty() {
                    ui.label(RichText::new(title).strong().size(14.0));
                    ui.add_space(8.0);
                }
                add_contents(ui);
            });
        ui.add_space(10.0);
    }

    fn ui_skins_tab(&mut self, ui: &mut egui::Ui, lang: Lang, dark: bool) {
        ui.heading(i18n::tr(lang, "Скины", "Skins"));
        ui.label(RichText::new(i18n::tr(
            lang,
            "Выбери персонажа или создай нового через любую нейросеть по готовому промпту.",
            "Pick a character or generate a brand-new one with any AI using the built-in prompt.",
        )).weak());
        ui.add_space(10.0);

        // Delete confirmation bar if active
        if let Some((del_id, del_name)) = self.delete_confirm_skin.clone() {
            Self::card(ui, i18n::tr(lang, "Удалить скин?", "Delete skin?"), |ui| {
                ui.label(match lang {
                    Lang::Ru => format!("Скин «{del_name}» будет удалён без возможности восстановления."),
                    Lang::En => format!("Skin \"{del_name}\" will be permanently deleted."),
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(RichText::new(i18n::tr(lang, "Удалить", "Delete")).color(Color32::WHITE)).fill(Color32::from_rgb(220, 38, 38)))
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
                    if ui.button(i18n::tr(lang, "Отмена", "Cancel")).clicked() {
                        self.delete_confirm_skin = None;
                    }
                });
            });
        }

        // Skin gallery grid (clean 4-column layout)
        let skins_clone = self.skins.clone();
        let mut clicked_skin: Option<SkinRecord> = None;
        let mut export_skin: Option<SkinRecord> = None;
        let mut ask_delete: Option<(String, String)> = None;

        egui::Grid::new("skins_gallery_grid")
            .num_columns(4)
            .spacing([10.0, 10.0])
            .show(ui, |ui| {
                for (idx, rec) in skins_clone.iter().enumerate() {
                    let tex = self.ensure_skin_thumb(rec);
                    let active = self.settings.active_skin_id == rec.id;
                    let bg = if dark { Color32::from_rgb(20, 29, 46) } else { Color32::WHITE };
                    let border = if active {
                        Stroke::new(2.0, Color32::from_rgb(14, 165, 233))
                    } else {
                        Stroke::new(1.0, if dark { Color32::from_rgb(44, 60, 88) } else { Color32::from_rgb(203, 213, 225) })
                    };
                    egui::Frame::NONE
                        .fill(bg)
                        .stroke(border)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(114.0);
                            ui.vertical_centered(|ui| {
                                let img_btn = ui.add(
                                    egui::Image::new((tex.id(), Vec2::new(82.0, 72.0)))
                                        .sense(egui::Sense::click()),
                                );
                                ui.label(RichText::new(&rec.name).strong().size(12.0));
                                ui.label(
                                    RichText::new(if rec.builtin {
                                        i18n::tr(lang, "Встроенный", "Built-in")
                                    } else {
                                        i18n::tr(lang, "Свой", "Custom")
                                    })
                                    .weak()
                                    .size(10.5),
                                );
                                if img_btn.clicked() {
                                    clicked_skin = Some(rec.clone());
                                }
                                ui.horizontal(|ui| {
                                    if ui.small_button(if active { "✓" } else { i18n::tr(lang, "Выбрать", "Use") }).clicked() {
                                        clicked_skin = Some(rec.clone());
                                    }
                                    if ui.small_button("↓").on_hover_text(i18n::tr(lang, "Экспорт .json", "Export .json")).clicked() {
                                        export_skin = Some(rec.clone());
                                    }
                                    if !rec.builtin && ui.small_button("×").on_hover_text(i18n::tr(lang, "Удалить", "Delete")).clicked() {
                                        ask_delete = Some((rec.id.clone(), rec.name.clone()));
                                    }
                                });
                            });
                        });
                    if (idx + 1) % 4 == 0 {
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
                    self.set_toast(format!("Exported {}", rec.name));
                }
            }
        }
        if let Some(d) = ask_delete {
            self.delete_confirm_skin = Some(d);
        }

        ui.add_space(12.0);

        // Skin Studio
        Self::card(
            ui,
            i18n::tr(lang, "Создать или загрузить скин", "Create or Import Skin"),
            |ui| {
                ui.label(RichText::new(i18n::tr(
                    lang,
                    "Скопируй промпт → отправь в нейросеть → вставь JSON ниже.",
                    "Copy the prompt → send it to an AI → paste the JSON below.",
                )).weak());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(i18n::tr(lang, "Скопировать промпт", "Copy Prompt")).clicked() {
                        if crate::watcher::set_clipboard_text(SKIN_PROMPT).is_ok() {
                            self.set_toast(i18n::tr(lang, "Промпт скопирован в буфер обмена", "Prompt copied to clipboard"));
                        }
                    }
                    if ui.button(i18n::tr(lang, "Загрузить .json", "Load .json")).clicked() {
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
                });
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    // Live preview on left
                    ui.vertical(|ui| {
                        if let Some(ref tex) = self.studio_tex {
                            ui.image((tex.id(), Vec2::new(135.0, 118.0)));
                        }
                        ui.horizontal_wrapped(|ui| {
                            for (lbl, m) in [
                                (i18n::tr(lang, "Обыч", "Norm"), CompanionMood::Neutral),
                                (i18n::tr(lang, "Рад", "Joy"), CompanionMood::Happy),
                                (i18n::tr(lang, "Вау", "Wow"), CompanionMood::Excited),
                                (i18n::tr(lang, "Злой", "Mad"), CompanionMood::Angry),
                                (i18n::tr(lang, "Сон", "Zzz"), CompanionMood::Sleepy),
                                ("♥", CompanionMood::Heart),
                            ] {
                                if ui.small_button(lbl).clicked() {
                                    self.studio_mood = m;
                                }
                            }
                        });
                    });

                    // JSON text box on right
                    ui.vertical(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::multiline(&mut self.studio_json)
                                .desired_rows(7)
                                .desired_width(ui.available_width())
                                .font(egui::TextStyle::Monospace)
                                .hint_text(i18n::tr(
                                    lang,
                                    "Вставь сюда JSON скина...",
                                    "Paste skin JSON here...",
                                )),
                        );
                        if resp.changed() {
                            self.revalidate_studio();
                        }
                    });
                });

                if !self.studio_errors.is_empty() {
                    for e in self.studio_errors.iter().take(4) {
                        ui.label(RichText::new(format!("✗ {e}")).color(Color32::from_rgb(239, 68, 68)).size(12.0));
                    }
                } else if !self.studio_json.trim().is_empty() {
                    ui.label(
                        RichText::new(i18n::tr(
                            lang,
                            "✓ Скин валиден и готов к сохранению.",
                            "✓ Skin JSON is valid and ready to save.",
                        ))
                        .color(Color32::from_rgb(34, 197, 94)),
                    );
                }

                ui.add_space(6.0);
                let can_save = !self.studio_json.trim().is_empty() && self.studio_errors.is_empty();
                if ui
                    .add_enabled(
                        can_save,
                        egui::Button::new(i18n::tr(lang, "Сохранить и применить", "Save & Apply")),
                    )
                    .clicked()
                {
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
                                self.set_toast(i18n::tr(lang, "Скин сохранён и применён", "Skin saved and applied"));
                            }
                        }
                    }
                }
            },
        );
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

    fn ui_breaks_tab(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.heading(i18n::tr(lang, "Напоминания о перерывах", "Break Reminders"));
        ui.label(RichText::new(i18n::tr(
            lang,
            "Таймер учитывает реальную активность за ПК. Если ты отошёл, он сбросится сам.",
            "Tracks real active PC time. Stepping away automatically resets the timer.",
        )).weak());
        ui.add_space(10.0);

        let mut changed = false;
        Self::card(ui, i18n::tr(lang, "Параметры таймера", "Timer Settings"), |ui| {
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Напоминать встать через (мин):", "Remind after (min):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.break_interval_min, 5..=180)).changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Сброс при простое (мин):", "Away reset after idle (min):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.idle_reset_min, 1..=30)).changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Настойчивый режим через (мин):", "Escalate if ignored (min):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.escalate_after_min, 1..=30)).changed();
            });
            ui.add_space(6.0);
            changed |= ui
                .checkbox(
                    &mut self.settings.sound_enabled,
                    i18n::tr(lang, "Звуковые сигналы при напоминании и клике", "Sound effects for reminders and clicks"),
                )
                .changed();
        });

        Self::card(ui, i18n::tr(lang, "Сводка дня", "Daily Summary"), |ui| {
            changed |= ui
                .checkbox(
                    &mut self.settings.daily_summary_enabled,
                    i18n::tr(lang, "Показывать сводку дня", "Show daily summary"),
                )
                .changed();
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Время сводки (ЧЧ:ММ):", "Summary time (HH:MM):"));
                if ui.add(egui::TextEdit::singleline(&mut self.settings.daily_summary_time).desired_width(70.0)).changed() {
                    changed = true;
                }
            });
        });

        Self::card(ui, i18n::tr(lang, "Проверка", "Test"), |ui| {
            ui.horizontal(|ui| {
                if ui.button(i18n::tr(lang, "Мягкое напоминание", "Soft reminder")).clicked() {
                    self.bus.send(AppEvent::TriggerTestBreak { escalated: false });
                }
                if ui.button(i18n::tr(lang, "Настойчивый режим", "Escalated mode")).clicked() {
                    self.bus.send(AppEvent::TriggerTestBreak { escalated: true });
                }
                if ui.button(i18n::tr(lang, "Сбросить таймер", "Reset timer")).clicked() {
                    self.bus.send(AppEvent::ResetBreakTimer);
                    self.set_toast(i18n::tr(lang, "Таймер перерыва перезапущен", "Break timer restarted"));
                }
            });
        });

        if changed {
            self.commit_settings();
        }
    }

    fn ui_notifications_tab(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.heading(i18n::tr(lang, "Уведомления Windows", "Windows Notifications"));
        ui.add_space(10.0);

        let mut changed = false;
        let mut toast_suppression_changed = false;
        Self::card(ui, i18n::tr(lang, "Обработка уведомлений", "Notification Handling"), |ui| {
            changed |= ui
                .checkbox(
                    &mut self.settings.notifications_enabled,
                    i18n::tr(lang, "Реагировать на уведомления Windows", "React to Windows notifications"),
                )
                .changed();
            if ui
                .checkbox(
                    &mut self.settings.replace_windows_toasts,
                    i18n::tr(
                        lang,
                        "Заменять стандартные всплывающие баннеры Windows 11",
                        "Replace native Windows 11 toast popups",
                    ),
                )
                .changed()
            {
                changed = true;
                toast_suppression_changed = true;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Длительность облачка (сек):", "Bubble duration (sec):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.notification_duration_sec, 2..=20)).changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Окно группировки (сек):", "Anti-spam grouping (sec):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.notification_group_sec, 1..=15)).changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Размер шрифта облачка (px):", "Bubble font size (px):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.bubble_font_size, 10..=22)).changed();
            });
            ui.add_space(6.0);
            ui.label(i18n::tr(lang, "Игнорируемые приложения (через запятую):", "Ignored apps (comma-separated):"));
            if ui.add(egui::TextEdit::singleline(&mut self.ignored_apps_text).desired_width(360.0)).changed() {
                self.settings.ignored_apps = self
                    .ignored_apps_text
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                changed = true;
            }
            ui.add_space(8.0);
            if ui.button(i18n::tr(lang, "Проверить уведомление", "Test notification")).clicked() {
                self.bus.send(AppEvent::TriggerTestNotification);
            }
        });

        if toast_suppression_changed {
            let _ = crate::win_monitor::set_windows_toasts_suppressed(self.settings.replace_windows_toasts);
        }
        if changed {
            self.commit_settings();
        }
    }

    fn ui_screenshots_tab(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.heading(i18n::tr(lang, "Скриншоты", "Screenshots"));
        ui.label(RichText::new(i18n::tr(
            lang,
            "Выдели область, порисуй поверх и скопируй или сохрани. Щелчок без выделения берёт весь монитор.",
            "Select an area, draw on top, then copy or save. Click without dragging takes the whole monitor.",
        )).weak());
        ui.add_space(10.0);

        Self::card(ui, i18n::tr(lang, "Горячие клавиши", "Hotkeys"), |ui| {
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Скриншот области:", "Area screenshot:"));
                let lbl = if self.recording_hotkey == RecordingHotkey::Region {
                    i18n::tr(lang, "Нажми сочетание…", "Press a combination…").to_string()
                } else if self.settings.screenshot_hotkey.is_empty() {
                    i18n::tr(lang, "Не задано", "Not set").to_string()
                } else {
                    self.settings.screenshot_hotkey.clone()
                };
                if ui.button(lbl).clicked() {
                    self.recording_hotkey = RecordingHotkey::Region;
                }
                if ui.small_button(i18n::tr(lang, "Отключить", "Disable")).clicked() {
                    self.settings.screenshot_hotkey.clear();
                    self.recording_hotkey = RecordingHotkey::None;
                    self.commit_settings();
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Весь экран:", "Full screen:"));
                let lbl = if self.recording_hotkey == RecordingHotkey::Full {
                    i18n::tr(lang, "Нажми сочетание…", "Press a combination…").to_string()
                } else if self.settings.screenshot_full_hotkey.is_empty() {
                    i18n::tr(lang, "Не задано", "Not set").to_string()
                } else {
                    self.settings.screenshot_full_hotkey.clone()
                };
                if ui.button(lbl).clicked() {
                    self.recording_hotkey = RecordingHotkey::Full;
                }
                if ui.small_button(i18n::tr(lang, "Отключить", "Disable")).clicked() {
                    self.settings.screenshot_full_hotkey.clear();
                    self.recording_hotkey = RecordingHotkey::None;
                    self.commit_settings();
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(i18n::tr(lang, "Сделать скриншот сейчас", "Take screenshot now")).clicked() {
                    self.bus.send(AppEvent::TakeScreenshot { full: false });
                }
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(i18n::tr(
                    lang,
                    "Клавиши в редакторе: B кисть · L линия · A стрелка · F рамка · R заливка · P пиксели · T текст · Shift выравнивание · Ctrl+Z отмена · Ctrl+C / Enter копировать · Ctrl+S сохранить · Esc выход",
                    "Editor keys: B brush · L line · A arrow · F frame · R fill · P pixelate · T text · Shift snap · Ctrl+Z undo · Ctrl+C / Enter copy · Ctrl+S save · Esc exit",
                ))
                .weak()
                .size(11.5),
            );
        });
    }

    fn ui_system_tab(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.heading(i18n::tr(lang, "Экран и система", "Display & System"));
        ui.add_space(10.0);

        let mut changed = false;
        let mut autostart_changed = false;
        Self::card(ui, i18n::tr(lang, "Отображение и поведение", "Appearance & Behavior"), |ui| {
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Размер компаньона:", "Companion scale:"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.scale, 0.5..=2.5).step_by(0.05)).changed();
            });
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Непрозрачность:", "Opacity:"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.opacity, 0.25..=1.0).step_by(0.05)).changed();
            });
            ui.add_space(6.0);
            changed |= ui
                .checkbox(&mut self.settings.follow_cursor, i18n::tr(lang, "Следить зрачками за курсором", "Track cursor with eyes"))
                .changed();
            changed |= ui
                .checkbox(&mut self.settings.dock_to_taskbar, i18n::tr(lang, "Стоять на панели задач", "Stand on the Taskbar"))
                .changed();
            changed |= ui
                .checkbox(&mut self.settings.hide_in_fullscreen, i18n::tr(lang, "Автоскрытие в полноэкранных играх и видео", "Auto-hide in fullscreen apps"))
                .changed();
            if ui
                .checkbox(&mut self.settings.autostart, i18n::tr(lang, "Запускать вместе с Windows", "Start with Windows"))
                .changed()
            {
                changed = true;
                autostart_changed = true;
            }
            ui.add_space(8.0);
            if ui.button(i18n::tr(lang, "Вернуть в центр экрана", "Reset to screen center")).clicked() {
                self.bus.send(AppEvent::ResetWindowPosition);
                self.set_toast(i18n::tr(lang, "Компаньон возвращён в центр экрана", "Companion moved to screen center"));
            }
        });

        if autostart_changed {
            let _ = crate::win_monitor::set_autostart(self.settings.autostart);
        }
        if changed {
            self.commit_settings();
        }
    }

    fn ui_monitor_tab(&mut self, ui: &mut egui::Ui, lang: Lang, dark: bool) {
        ui.heading(i18n::tr(lang, "Мониторинг ПК", "PC Monitor"));
        ui.label(RichText::new(i18n::tr(
            lang,
            "Компактная пиксельная панелька над головой помощника с живыми показателями системы.",
            "A compact pixel-art HUD above your companion with live system telemetry.",
        )).weak());
        ui.add_space(10.0);

        let mut changed = false;
        Self::card(ui, i18n::tr(lang, "Основные параметры", "General"), |ui| {
            changed |= ui
                .checkbox(
                    &mut self.settings.sys_monitor_enabled,
                    i18n::tr(lang, "Показывать панельку над головой", "Show HUD panel above companion"),
                )
                .changed();
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Интервал обновления (сек):", "Refresh interval (sec):"));
                changed |= ui.add(egui::Slider::new(&mut self.settings.sys_monitor_interval_sec, 1..=5)).changed();
            });

            ui.add_space(8.0);
            ui.label(RichText::new(i18n::tr(lang, "Живой предпросмотр", "Live preview")).strong().size(12.5));
            ui.add_space(4.0);

            let rows = build_hud_rows(
                self.last_metrics.as_ref(),
                &self.settings.sys_monitor_metrics,
                lang,
                true,
            );
            let hud_bg = if dark { Color32::from_rgb(12, 18, 32) } else { Color32::from_rgb(241, 245, 249) };
            let hud_border = if dark { Color32::from_rgb(56, 76, 108) } else { Color32::from_rgb(148, 163, 184) };
            egui::Frame::NONE
                .fill(hud_bg)
                .stroke(Stroke::new(2.0, hud_border))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(230.0);
                    if rows.is_empty() {
                        ui.label(RichText::new(i18n::tr(lang, "Сбор данных...", "Reading sensors...")).monospace().weak());
                    } else {
                        for row in &rows {
                            let seg_col = match row.level {
                                LevelClass::Crit => Color32::from_rgb(239, 68, 68),
                                LevelClass::Warn => Color32::from_rgb(245, 158, 11),
                                LevelClass::Good => Color32::from_rgb(34, 197, 94),
                                LevelClass::Ok => Color32::from_rgb(56, 189, 248),
                            };
                            let off_col = if dark { Color32::from_rgb(45, 58, 78) } else { Color32::from_rgb(203, 213, 225) };
                            ui.horizontal(|ui| {
                                ui.add_sized([34.0, 14.0], egui::Label::new(RichText::new(&row.label).monospace().strong().size(11.5)));
                                if row.is_bar {
                                    let filled = row
                                        .pct
                                        .map(|p| ((p.clamp(0.0, 100.0) / 100.0) * 8.0).round() as usize)
                                        .unwrap_or(0);
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(62.0, 10.0), egui::Sense::hover());
                                    let p = ui.painter();
                                    for s in 0..8 {
                                        let r = Rect::from_min_size(
                                            Pos2::new(rect.min.x + (s as f32) * 7.5, rect.min.y + 1.0),
                                            Vec2::new(5.5, 8.0),
                                        );
                                        p.rect_filled(r, 0.0, if s < filled { seg_col } else { off_col });
                                    }
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(&row.value).monospace().size(11.5));
                                });
                            });
                        }
                    }
                });
        });

        Self::card(ui, i18n::tr(lang, "Отображаемые показатели", "Visible metrics"), |ui| {
            let m = &mut self.settings.sys_monitor_metrics;
            changed |= ui.checkbox(&mut m.cpu, i18n::tr(lang, "Процессор (CPU)", "Processor (CPU)")).changed();
            changed |= ui.checkbox(&mut m.ram, i18n::tr(lang, "Память (RAM)", "Memory (RAM)")).changed();
            changed |= ui.checkbox(&mut m.gpu, i18n::tr(lang, "Видеокарта (GPU)", "Graphics (GPU)")).changed();
            changed |= ui.checkbox(&mut m.vram, i18n::tr(lang, "Видеопамять (VRAM)", "Video Memory (VRAM)")).changed();
            changed |= ui.checkbox(&mut m.disk_io, i18n::tr(lang, "Диск (чтение / запись)", "Disk I/O (Read / Write)")).changed();
            changed |= ui.checkbox(&mut m.disk_space, i18n::tr(lang, "Место на диске", "Disk Space")).changed();
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.label(i18n::tr(lang, "Диск:", "Drive:"));
                egui::ComboBox::from_id_salt("disk_drive_combo")
                    .selected_text(&self.settings.sys_monitor_disk)
                    .show_ui(ui, |ui| {
                        for d in &self.local_drives {
                            if ui.selectable_value(&mut self.settings.sys_monitor_disk, d.clone(), d).changed() {
                                changed = true;
                            }
                        }
                    });
            });
            changed |= ui.checkbox(&mut m.net, i18n::tr(lang, "Сеть (↓ / ↑)", "Network (↓ / ↑)")).changed();
            changed |= ui.checkbox(&mut m.battery, i18n::tr(lang, "Батарея (автоскрытие без АКБ)", "Battery (auto-hidden on desktops)")).changed();
            changed |= ui.checkbox(&mut m.uptime, i18n::tr(lang, "Время работы (Uptime)", "System Uptime")).changed();
        });

        if changed {
            self.commit_settings();
            self.force_metrics_flag.store(true, Ordering::Relaxed);
        }
    }

    fn ui_achievements_tab(&mut self, ui: &mut egui::Ui, lang: Lang, dark: bool) {
        ui.heading(i18n::tr(lang, "Ачивки и фишки", "Achievements & Extras"));
        ui.add_space(10.0);

        let mut equip_action: Option<Option<String>> = None;
        Self::card(ui, i18n::tr(lang, "Достижения и аксессуары", "Achievements & Accessories"), |ui| {
            egui::Grid::new("achievements_grid")
                .num_columns(2)
                .spacing([10.0, 10.0])
                .show(ui, |ui| {
                    for (idx, def) in ACHIEVEMENTS.iter().enumerate() {
                        let unlocked = self.achievements.unlocked.iter().any(|u| u == def.id);
                        let equipped = self.achievements.equipped_accessory.as_deref() == Some(def.accessory);
                        let tex = self.ensure_acc_thumb(def.accessory);
                        let bg = if dark { Color32::from_rgb(15, 22, 36) } else { Color32::from_rgb(248, 250, 252) };
                        let border = if equipped {
                            Stroke::new(2.0, Color32::from_rgb(251, 191, 36))
                        } else {
                            Stroke::new(1.0, if dark { Color32::from_rgb(44, 60, 88) } else { Color32::from_rgb(203, 213, 225) })
                        };
                        egui::Frame::NONE
                            .fill(bg)
                            .stroke(border)
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(245.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.image((tex.id(), Vec2::new(60.0, 52.0)));
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(def.title(lang.as_str())).strong().size(12.5));
                                            ui.label(RichText::new(def.accessory_name(lang.as_str())).weak().size(11.0));
                                            ui.label(RichText::new(def.format_progress(&self.achievements.stats, lang.as_str())).size(11.0));
                                        });
                                    });
                                    ui.add_space(4.0);
                                    ui.add(egui::Label::new(RichText::new(def.desc(lang.as_str())).weak().size(10.5)).wrap());
                                    ui.add_space(6.0);
                                    if unlocked {
                                        let lbl = if equipped {
                                            i18n::tr(lang, "✓ Надето (снять)", "✓ Equipped (remove)")
                                        } else {
                                            i18n::tr(lang, "Надеть", "Equip")
                                        };
                                        if ui.small_button(lbl).clicked() {
                                            equip_action = Some(if equipped { None } else { Some(def.accessory.to_string()) });
                                        }
                                    } else {
                                        ui.label(RichText::new(i18n::tr(lang, "Закрыто", "Locked")).weak().size(11.0));
                                    }
                                });
                            });
                        if (idx + 1) % 2 == 0 {
                            ui.end_row();
                        }
                    }
                });
        });

        if let Some(next_acc) = equip_action {
            self.achievements.equipped_accessory = next_acc;
            let _ = storage::save_achievements(&self.achievements);
            self.bus.send(AppEvent::AchievementsUpdated(self.achievements.clone()));
        }

        let mut changed = false;
        Self::card(ui, i18n::tr(lang, "Умные фишки", "Smart Features"), |ui| {
            changed |= ui.checkbox(&mut self.settings.mini_player_enabled, i18n::tr(lang, "Мини-плеер при наведении (|◄ ►|| ►|)", "Hover Mini-Player (Prev / Play / Next)")).changed();
            changed |= ui.checkbox(&mut self.settings.audio_reactive, i18n::tr(lang, "Реакция на реальный бит музыки и эквалайзер", "Real-Time Audio Beat & Equalizer")).changed();
            changed |= ui.checkbox(&mut self.settings.drop_to_trash, i18n::tr(lang, "Корзина по перетаскиванию (Drop Zone)", "Drop Zone (Recycle Bin & Skins)")).changed();
            changed |= ui.checkbox(&mut self.settings.watcher_enabled, i18n::tr(lang, "Караульный загрузок и тяжёлых процессов", "Download & Process Watcher")).changed();
            changed |= ui.checkbox(&mut self.settings.clipboard_helper, i18n::tr(lang, "Умные реакции на буфер обмена", "Smart Clipboard Reactions")).changed();
        });

        if changed {
            self.commit_settings();
        }
    }

    fn ui_updates_tab(&mut self, ui: &mut egui::Ui, lang: Lang) {
        ui.heading(i18n::tr(lang, "Обновления", "Updates"));
        ui.add_space(10.0);

        let mut changed = false;
        let status = self.update_status.lock().unwrap().clone();
        Self::card(ui, i18n::tr(lang, "Версия приложения", "Application Version"), |ui| {
            ui.label(format!(
                "{}: v{} (Native Rust)",
                i18n::tr(lang, "Текущая версия", "Current version"),
                env!("CARGO_PKG_VERSION")
            ));
            ui.add_space(6.0);
            changed |= ui
                .checkbox(
                    &mut self.settings.auto_check_updates,
                    i18n::tr(lang, "Автопроверка обновлений при запуске", "Auto-check for updates on startup"),
                )
                .changed();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !status.checking && !status.installing,
                        egui::Button::new(if status.checking {
                            i18n::tr(lang, "Проверяю...", "Checking...")
                        } else {
                            i18n::tr(lang, "Проверить обновления", "Check for updates")
                        }),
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
                            if ui
                                .add_enabled(
                                    !status.installing,
                                    egui::Button::new(if status.installing {
                                        i18n::tr(lang, "Скачиваю...", "Downloading...")
                                    } else {
                                        i18n::tr(lang, "Скачать и установить", "Download & Install")
                                    }),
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

            ui.add_space(6.0);
            if let Some(ref err) = status.error {
                ui.label(RichText::new(err).color(Color32::from_rgb(239, 68, 68)));
            } else if let Some(ref info) = status.info {
                if info.has_update {
                    ui.label(
                        RichText::new(format!(
                            "{} v{}",
                            i18n::tr(lang, "Доступна новая версия", "New version available"),
                            info.latest_version
                        ))
                        .color(Color32::from_rgb(56, 189, 248))
                        .strong(),
                    );
                } else {
                    ui.label(
                        RichText::new(i18n::tr(lang, "Установлена последняя версия", "You are on the latest version"))
                            .color(Color32::from_rgb(34, 197, 94)),
                    );
                }
            }
        });

        if changed {
            self.commit_settings();
        }
    }

    fn handle_hotkey_record(&mut self, vk: u32) -> bool {
        if self.recording_hotkey == RecordingHotkey::None {
            return false;
        }
        // Ignore pure modifier keys
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
            return true;
        }
        if vk == 0x1B {
            // Esc cancels
            self.recording_hotkey = RecordingHotkey::None;
            return true;
        }
        let target = self.recording_hotkey;
        self.recording_hotkey = RecordingHotkey::None;
        let combo = if vk == 0x08 {
            String::new()
        } else {
            let mut parts: Vec<String> = Vec::new();
            let mods = current_modifiers();
            if mods.ctrl {
                parts.push("Ctrl".into());
            }
            if mods.alt {
                parts.push("Alt".into());
            }
            if mods.shift {
                parts.push("Shift".into());
            }
            if let Some(name) = vk_to_hotkey_name(vk) {
                parts.push(name);
            } else {
                return true;
            }
            parts.join("+")
        };
        match target {
            RecordingHotkey::Region => self.settings.screenshot_hotkey = combo,
            RecordingHotkey::Full => self.settings.screenshot_full_hotkey = combo,
            RecordingHotkey::None => {}
        }
        self.commit_settings();
        let lang = self.lang();
        self.set_toast(i18n::tr(lang, "Горячая клавиша сохранена", "Hotkey saved"));
        true
    }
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

fn vk_to_hotkey_name(vk: u32) -> Option<String> {
    match vk {
        0x2C => Some("PrintScreen".into()),
        0x2D => Some("Insert".into()),
        0x2E => Some("Delete".into()),
        0x24 => Some("Home".into()),
        0x23 => Some("End".into()),
        0x21 => Some("PageUp".into()),
        0x22 => Some("PageDown".into()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        0x30..=0x39 => Some(((vk as u8) as char).to_string()),
        0x41..=0x5A => Some(((vk as u8) as char).to_string()),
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
                if let Some(win) = c.borrow_mut().as_mut() {
                    if nw > 0 && nh > 0 {
                        win.width = nw;
                        win.height = nh;
                        win.fb.resize(nw * nh, [20, 24, 34, 255]);
                        win.dirty = true;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_TIMER => {
            if wparam.0 == SETTINGS_TIMER_ID {
                SETTINGS_WIN.with(|c| {
                    if let Some(win) = c.borrow_mut().as_mut() {
                        if win.tab == SettingsTab::Skins || win.dirty || win.toast.is_some() {
                            win.dirty = true;
                            let _ = InvalidateRect(hwnd, None, false);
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
                if let Some(win) = c.borrow_mut().as_mut() {
                    let pos = Pos2::new(px / win.dpi_scale, py / win.dpi_scale);
                    win.cursor_pos = pos;
                    win.pending_events.push(Event::PointerMoved(pos));
                    win.dirty = true;
                    let _ = InvalidateRect(hwnd, None, false);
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
                    win.pending_events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: current_modifiers(),
                    });
                    win.dirty = true;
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
                    win.pending_events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: current_modifiers(),
                    });
                    win.dirty = true;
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
        WM_KEYDOWN | WM_KEYUP => {
            let pressed = msg == WM_KEYDOWN;
            let vk = wparam.0 as u32;
            SETTINGS_WIN.with(|cell| {
                if let Some(win) = cell.borrow_mut().as_mut() {
                    if pressed && win.handle_hotkey_record(vk) {
                        win.dirty = true;
                        let _ = InvalidateRect(hwnd, None, false);
                        return;
                    }
                    let mods = current_modifiers();
                    // Handle Ctrl+V paste natively from Windows clipboard!
                    if pressed && mods.ctrl && vk == 0x56 {
                        if let Some(clip) = read_clipboard_text_simple() {
                            win.pending_events.push(Event::Paste(clip));
                            win.dirty = true;
                            let _ = InvalidateRect(hwnd, None, false);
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
                    }
                }
            });
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_WIN.with(|cell| {
                if let Some(win) = cell.borrow_mut().as_mut() {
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
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, SETTINGS_TIMER_ID);
            SETTINGS_WIN.with(|cell| {
                if let Some(win) = cell.borrow_mut().take() {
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
