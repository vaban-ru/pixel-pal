mod activity;
mod audio_beat;
mod notifications;
mod screenshot;
mod storage;
mod sys_monitor;
mod updater;
mod watcher;
mod win_monitor;

use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use storage::{AchievementsData, AppSettings, CustomSkinEntry};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, DragDropEvent, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    SHFILEOPSTRUCTW,
};

/// Clickable overlay rectangles (bubble / hub / mini player) in window-relative
/// coordinates [left, top, right, bottom], each 0..1. Reported by the frontend.
static OVERLAY_RECTS: Mutex<Vec<[f64; 4]>> = Mutex::new(Vec::new());
static SETTINGS_OPENING: AtomicBool = AtomicBool::new(false);

struct AppState {
    settings: Arc<Mutex<AppSettings>>,
    settings_loaded: Arc<AtomicBool>,
    bubble_visible: Arc<AtomicBool>,
    is_dragging: Arc<AtomicBool>,
    sys_monitor_preview: Arc<AtomicBool>,
    sys_monitor_force: Arc<AtomicBool>,
    tray_sys_monitor: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
    pending_settings_tab: Mutex<Option<String>>,
}

fn ensure_settings_loaded(
    app: &AppHandle,
    settings: &Arc<Mutex<AppSettings>>,
    settings_loaded: &Arc<AtomicBool>,
) -> AppSettings {
    let mut guard = settings.lock().unwrap();
    if !settings_loaded.load(Ordering::Acquire) {
        *guard = storage::load_settings(app);
        settings_loaded.store(true, Ordering::Release);
    }
    guard.clone()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CursorPayload {
    x: i32,
    y: i32,
    win_x: i32,
    win_y: i32,
    win_w: u32,
    win_h: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IdlePayload {
    idle_ms: u64,
    fullscreen: bool,
}

const BASE_WIN_W: f64 = 480.0;
const BASE_WIN_H: f64 = 460.0;

fn apply_main_window_scale(app: &AppHandle, scale: f64) {
    let clamped = scale.clamp(0.5, 2.5);
    if let Some(win) = app.get_webview_window("main") {
        let w = (BASE_WIN_W * clamped).round();
        let h = (BASE_WIN_H * clamped).round();
        let _ = win.set_size(LogicalSize::new(w, h));
    }
}

fn show_settings_window(app: &AppHandle, tab: Option<&str>) {
    let clean_tab = tab
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string);

    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        if let Some(tab_id) = clean_tab {
            let _ = app.emit_to("settings", "settings-switch-tab", tab_id);
        }
        return;
    }

    if let Ok(mut pending) = app.state::<AppState>().pending_settings_tab.lock() {
        *pending = clean_tab;
    }

    if SETTINGS_OPENING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    // On Windows WebView2, calling WebviewWindowBuilder::build() synchronously inside a command
    // or tray callback deadlocks initialization and leaves a blank white window.
    // Always spawn a background thread to create the window.
    let app_handle = app.clone();
    std::thread::spawn(move || {
        if let Some(win) = app_handle.get_webview_window("settings") {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
            SETTINGS_OPENING.store(false, Ordering::Release);
            return;
        }

        let builder = WebviewWindowBuilder::new(
            &app_handle,
            "settings",
            WebviewUrl::App("settings.html".into()),
        )
        .title("Pixel Pal — Настройки")
        .inner_size(860.0, 640.0)
        .min_inner_size(720.0, 520.0)
        .resizable(true)
        .decorations(true)
        .transparent(false)
        .always_on_top(false)
        .center()
        .visible(true);

        if let Ok(win) = builder.build() {
            let preview_flag = app_handle.state::<AppState>().sys_monitor_preview.clone();
            win.on_window_event(move |event| {
                if matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed) {
                    preview_flag.store(false, Ordering::Relaxed);
                }
            });
            let _ = win.set_focus();
        }
        SETTINGS_OPENING.store(false, Ordering::Release);
    });
}

#[tauri::command]
fn get_settings(app: AppHandle, state: State<'_, AppState>) -> AppSettings {
    ensure_settings_loaded(&app, &state.settings, &state.settings_loaded)
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    new_settings: AppSettings,
) -> Result<AppSettings, String> {
    let mut updated = new_settings;
    updated.scale = updated.scale.clamp(0.5, 2.5);
    updated.opacity = updated.opacity.clamp(0.25, 1.0);
    updated.break_interval_min = updated.break_interval_min.clamp(1, 240);
    updated.idle_reset_min = updated.idle_reset_min.clamp(1, 30);
    updated.escalate_after_min = updated.escalate_after_min.clamp(1, 60);
    updated.bubble_font_size = updated.bubble_font_size.clamp(10, 22);
    updated.hub_width = updated.hub_width.map(|w| w.clamp(200, 680));
    updated.hub_height = updated.hub_height.map(|h| h.clamp(120, 480));
    updated.sys_monitor_interval_sec = updated.sys_monitor_interval_sec.clamp(1, 5);

    storage::save_settings(&app, &updated)?;
    let prev_mon_enabled = {
        let mut guard = state.settings.lock().unwrap();
        let prev = guard.sys_monitor_enabled;
        *guard = updated.clone();
        prev
    };
    if updated.sys_monitor_enabled && !prev_mon_enabled {
        state.sys_monitor_force.store(true, Ordering::Relaxed);
    }
    if let Ok(tray_item) = state.tray_sys_monitor.lock() {
        if let Some(item) = tray_item.as_ref() {
            let _ = item.set_checked(updated.sys_monitor_enabled);
        }
    }
    apply_main_window_scale(&app, updated.scale);
    let _ = app.emit("settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn save_window_position(
    app: AppHandle,
    state: State<'_, AppState>,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let updated = {
        let mut guard = state.settings.lock().unwrap();
        guard.pos_x = Some(x);
        guard.pos_y = Some(y);
        guard.clone()
    };
    storage::save_settings(&app, &updated)?;
    Ok(())
}

#[tauri::command]
fn reset_window_position(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.center();
        if let Ok(pos) = win.outer_position() {
            let updated = {
                let mut guard = state.settings.lock().unwrap();
                guard.pos_x = Some(pos.x);
                guard.pos_y = Some(pos.y);
                guard.clone()
            };
            storage::save_settings(&app, &updated)?;
        }
        let _ = app.emit("position-reset", ());
    }
    Ok(())
}

#[tauri::command]
async fn open_settings(app: AppHandle, tab: Option<String>) {
    show_settings_window(&app, tab.as_deref());
}

#[tauri::command]
fn take_pending_settings_tab(state: State<'_, AppState>) -> Option<String> {
    state
        .pending_settings_tab
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

#[tauri::command]
fn activate_notification_app(primary_id: String, app_name: String) -> Result<bool, String> {
    win_monitor::activate_notification_app(&primary_id, &app_name)
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    watcher::set_clipboard_text(&text)
}

#[tauri::command]
fn eat_cursor(mouth_x: i32, mouth_y: i32, spit_dx: i32, duration_ms: u64) {
    win_monitor::eat_cursor(mouth_x, mouth_y, spit_dx, duration_ms);
}

#[tauri::command]
fn set_temp_scale(app: AppHandle, scale: f64) {
    apply_main_window_scale(&app, scale);
}

#[tauri::command]
fn list_custom_skins(app: AppHandle) -> Result<Vec<CustomSkinEntry>, String> {
    storage::list_custom_skins(&app)
}

#[tauri::command]
fn save_custom_skin(app: AppHandle, id: String, raw_json: String) -> Result<String, String> {
    let saved_id = storage::save_custom_skin(&app, &id, &raw_json)?;
    let _ = app.emit("skins-updated", &saved_id);
    Ok(saved_id)
}

#[tauri::command]
fn delete_custom_skin(app: AppHandle, id: String) -> Result<(), String> {
    storage::delete_custom_skin(&app, &id)?;
    let _ = app.emit("skins-updated", &id);
    Ok(())
}

#[tauri::command]
fn export_skin_to_file(default_name: String, raw_json: String) -> Result<Option<String>, String> {
    let file_name = if default_name.ends_with(".json") {
        default_name
    } else {
        format!("{default_name}.json")
    };
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(&file_name)
        .add_filter("Pixel Pal Skin (JSON)", &["json"])
        .save_file()
    else {
        return Ok(None);
    };
    std::fs::write(&path, raw_json).map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().to_string()))
}

#[tauri::command]
fn trigger_test_break(app: AppHandle, escalated: bool) {
    let _ = app.emit("test-break", escalated);
}

#[tauri::command]
fn trigger_test_notification(app: AppHandle) {
    let sample = notifications::WinNotification {
        id: 0,
        app_name: "Telegram".to_string(),
        primary_id: "Telegram.TelegramDesktop".to_string(),
        title: "Алексей".to_string(),
        body: "Привет! Пойдём пить кофе через 5 минут?".to_string(),
    };
    let _ = app.emit("win-notification", &sample);
}

#[tauri::command]
fn reset_break_timer(app: AppHandle) {
    let _ = app.emit("break-reset", ());
}

#[tauri::command]
fn set_bubble_visible(state: State<'_, AppState>, visible: bool, rects: Option<Vec<[f64; 4]>>) {
    if let Ok(mut guard) = OVERLAY_RECTS.lock() {
        *guard = rects.unwrap_or_default();
    }
    state.bubble_visible.store(visible, Ordering::Relaxed);
}

#[tauri::command]
fn set_dragging(state: State<'_, AppState>, dragging: bool) {
    state.is_dragging.store(dragging, Ordering::Relaxed);
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SkinDroppedPayload {
    file_name: String,
    raw_json: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FilesDropPendingPayload {
    paths: Vec<String>,
    count: usize,
    first_name: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FilesTrashedPayload {
    count: usize,
    first_name: String,
}

fn move_files_to_recycle_bin(paths: &[PathBuf]) -> Result<usize, String> {
    if paths.is_empty() {
        return Ok(0);
    }
    let mut wide_list: Vec<u16> = Vec::new();
    let mut count = 0usize;
    for p in paths {
        if !p.exists() {
            continue;
        }
        use std::os::windows::ffi::OsStrExt;
        wide_list.extend(p.as_os_str().encode_wide());
        wide_list.push(0);
        count += 1;
    }
    if count == 0 {
        return Ok(0);
    }
    // Double null terminator required by SHFileOperationW
    wide_list.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: windows::Win32::Foundation::HWND(std::ptr::null_mut()),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide_list.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        fAnyOperationsAborted: false.into(),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let res = unsafe { SHFileOperationW(&mut op) };
    if res != 0 {
        return Err(format!("SHFileOperationW failed with code {res}"));
    }
    Ok(count)
}

#[tauri::command]
fn confirm_trash_files(paths: Vec<String>) -> Result<FilesTrashedPayload, String> {
    let pb: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let first_name = pb
        .first()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let count = move_files_to_recycle_bin(&pb)?;
    Ok(FilesTrashedPayload { count, first_name })
}

#[tauri::command]
fn media_control(action: String) -> Result<(), String> {
    activity::control_media(&action)
}

#[tauri::command]
fn take_screenshot(app: AppHandle, mode: String) {
    screenshot::start(&app, if mode == "full" { "full" } else { "region" });
}

#[tauri::command]
fn shot_get_start() -> Option<screenshot::ShotStartPayload> {
    screenshot::take_pending_start()
}

#[tauri::command]
fn shot_ready(app: AppHandle) {
    screenshot::clear_capture();
    if let Some(w) = app.get_webview_window(screenshot::SHOT_WINDOW) {
        let _ = w.show();
        let _ = w.set_always_on_top(true);
        let _ = w.set_focus();
    }
}

#[tauri::command]
fn shot_close(app: AppHandle) {
    screenshot::finish(&app);
}

fn raw_png(request: &tauri::ipc::Request<'_>) -> Result<Vec<u8>, String> {
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        _ => Err("expected raw PNG bytes".to_string()),
    }
}

#[tauri::command]
fn shot_copy(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let png = raw_png(&request)?;
    // Use the long-lived "main" window as clipboard owner since "shot" is destroyed immediately after.
    let owner = app
        .get_webview_window("main")
        .and_then(|w| w.hwnd().ok())
        .map(|h| windows::Win32::Foundation::HWND(h.0 as _));
    screenshot::copy_png_to_clipboard(&png, owner)?;
    screenshot::finish(&app);
    let _ = app.emit_to("main", "screenshot-done", "copied");
    Ok(())
}

#[tauri::command]
fn shot_save(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Option<String>, String> {
    let png = raw_png(&request)?;
    let shot = app.get_webview_window(screenshot::SHOT_WINDOW);
    if let Some(w) = &shot {
        let _ = w.hide();
    }
    match screenshot::save_png_dialog(&png) {
        Ok(Some(path)) => {
            screenshot::finish(&app);
            let _ = app.emit_to("main", "screenshot-done", "saved");
            Ok(Some(path))
        }
        other => {
            // Cancelled or failed: bring the editor back so nothing is lost.
            if let Some(w) = &shot {
                let _ = w.show();
                let _ = w.set_focus();
            }
            other
        }
    }
}

#[tauri::command]
fn apply_screenshot_hotkeys(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let (region, full) = {
        let s = state.settings.lock().unwrap();
        (s.screenshot_hotkey.clone(), s.screenshot_full_hotkey.clone())
    };
    screenshot::apply_hotkeys(&app, &region, &full)
}

#[tauri::command]
fn get_daily_stats(app: AppHandle) -> serde_json::Value {
    storage::load_daily_stats(&app)
}

#[tauri::command]
fn save_daily_stats(app: AppHandle, data: serde_json::Value) -> Result<(), String> {
    storage::save_daily_stats(&app, &data)
}

#[tauri::command]
fn get_achievements(app: AppHandle) -> AchievementsData {
    storage::load_achievements(&app)
}

#[tauri::command]
fn save_achievements(app: AppHandle, data: AchievementsData) -> Result<AchievementsData, String> {
    storage::save_achievements(&app, &data)?;
    let _ = app.emit("achievements-updated", &data);
    Ok(data)
}

#[tauri::command]
fn equip_accessory(
    app: AppHandle,
    accessory_id: Option<String>,
) -> Result<AchievementsData, String> {
    let mut data = storage::load_achievements(&app);
    data.equipped_accessory = accessory_id;
    storage::save_achievements(&app, &data)?;
    let _ = app.emit("achievements-updated", &data);
    Ok(data)
}

#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
fn check_for_updates() -> Result<updater::UpdateInfo, String> {
    updater::check_for_updates()
}

#[tauri::command]
fn install_update(app: AppHandle, download_url: String) -> Result<(), String> {
    updater::install_update(app, download_url)
}

#[tauri::command]
fn list_local_drives() -> Vec<String> {
    sys_monitor::list_local_drives()
}

#[tauri::command]
fn set_sys_monitor_preview(state: State<'_, AppState>, active: bool) {
    state.sys_monitor_preview.store(active, Ordering::Relaxed);
    if active {
        state.sys_monitor_force.store(true, Ordering::Relaxed);
    }
}

fn spawn_system_monitor(
    app: AppHandle,
    settings: Arc<Mutex<AppSettings>>,
    user_hidden: Arc<AtomicBool>,
    bubble_visible: Arc<AtomicBool>,
    is_dragging: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut last_cursor = (i32::MIN, i32::MIN);
        let mut tick_count: u32 = 0;
        let mut hidden_for_fs = false;
        let mut ignoring_cursor = false;
        let mut tracker = activity::ActivityTracker::new();
        let mut last_activity: Option<activity::ActivityPayload> = None;

        loop {
            std::thread::sleep(Duration::from_millis(50));
            tick_count = tick_count.wrapping_add(1);
            tracker.poll_keyboard();
            if let Some(session) = tracker.take_typing_session() {
                let _ = app.emit("typing-session", &session);
            }

            let (follow_cursor, hide_in_fs, dock_to_taskbar) = {
                let s = settings.lock().unwrap();
                (s.follow_cursor, s.hide_in_fullscreen, s.dock_to_taskbar)
            };

            let (cx, cy) = win_monitor::get_cursor_pos();

            // Tight pixel-accurate hit-testing: pass clicks through transparent empty areas
            if !user_hidden.load(Ordering::Relaxed) && !hidden_for_fs {
                if let Some(win) = app.get_webview_window("main") {
                    if let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) {
                        let dragging = is_dragging.load(Ordering::Relaxed);
                        let has_bubble = bubble_visible.load(Ordering::Relaxed);
                        let rel_x = (cx - pos.x) as f64 / (size.width.max(1) as f64);
                        let rel_y = (cy - pos.y) as f64 / (size.height.max(1) as f64);

                        // When docked on the taskbar, ALWAYS keep the taskbar area strictly click-through!
                        let over_taskbar = if dock_to_taskbar && !dragging {
                            win.current_monitor()
                                .ok()
                                .flatten()
                                .map(|m| {
                                    let wa = m.work_area();
                                    cy >= wa.position.y + wa.size.height as i32
                                })
                                .unwrap_or(false)
                        } else {
                            false
                        };

                        // Tight hitbox strictly around the centered character body (bottom 33%, center 34% width)
                        let in_pet =
                            (0.33..=0.67).contains(&rel_x) && (0.66..=0.98).contains(&rel_y);
                        // Bubble / Pixel Hub / mini player: only their actual on-screen boxes
                        let in_bubble = has_bubble
                            && OVERLAY_RECTS
                                .lock()
                                .map(|rects| {
                                    rects.iter().any(|r| {
                                        rel_x >= r[0] && rel_y >= r[1] && rel_x <= r[2] && rel_y <= r[3]
                                    })
                                })
                                .unwrap_or(false);

                        let should_ignore = over_taskbar || !(dragging || in_pet || in_bubble);
                        if should_ignore != ignoring_cursor {
                            ignoring_cursor = should_ignore;
                            let _ = win.set_ignore_cursor_events(should_ignore);
                        }

                        if follow_cursor && (cx, cy) != last_cursor {
                            last_cursor = (cx, cy);
                            let _ = app.emit(
                                "cursor-moved",
                                CursorPayload {
                                    x: cx,
                                    y: cy,
                                    win_x: pos.x,
                                    win_y: pos.y,
                                    win_w: size.width,
                                    win_h: size.height,
                                },
                            );
                        }
                    }
                }
            }

            // Every ~250ms: user activity detection (typing, music, video, recycle bin, coding, etc.)
            if tick_count % 5 == 0 {
                let current = tracker.sample();
                if last_activity.as_ref() != Some(&current) {
                    last_activity = Some(current.clone());
                    let _ = app.emit("activity-changed", &current);
                }
            }

            // Every ~1 second: idle time & fullscreen check
            if tick_count % 20 == 0 {
                let idle_ms = win_monitor::get_idle_ms();
                let fullscreen = win_monitor::is_fullscreen_app_active();

                if hide_in_fs && !user_hidden.load(Ordering::Relaxed) {
                    if fullscreen && !hidden_for_fs {
                        hidden_for_fs = true;
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.hide();
                            let _ = app.emit_to("main", "main-visibility", false);
                        }
                    } else if !fullscreen && hidden_for_fs {
                        hidden_for_fs = false;
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = app.emit_to("main", "main-visibility", true);
                        }
                    }
                } else if !hide_in_fs && hidden_for_fs {
                    hidden_for_fs = false;
                    if !user_hidden.load(Ordering::Relaxed) {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = app.emit_to("main", "main-visibility", true);
                        }
                    }
                }

                let _ = app.emit(
                    "idle-tick",
                    IdlePayload {
                        idle_ms,
                        fullscreen,
                    },
                );
            }
        }
    });
}

fn setup_tray(
    app: &AppHandle,
    settings: Arc<Mutex<AppSettings>>,
    user_hidden: Arc<AtomicBool>,
) -> tauri::Result<CheckMenuItem<tauri::Wry>> {
    let sys_mon_checked = settings.lock().unwrap().sys_monitor_enabled;
    let open_item = MenuItem::with_id(app, "open_settings", "Настройки...", true, None::<&str>)?;
    let shot_item = MenuItem::with_id(app, "take_screenshot", "Сделать скриншот", true, None::<&str>)?;
    let sys_mon_item = CheckMenuItem::with_id(
        app,
        "toggle_sys_monitor",
        "Мониторинг ПК",
        true,
        sys_mon_checked,
        None::<&str>,
    )?;
    let dnd_item = MenuItem::with_id(app, "toggle_dnd", "Режим «Не беспокоить»", true, None::<&str>)?;
    let reset_item =
        MenuItem::with_id(app, "reset_break", "Сбросить таймер перерыва", true, None::<&str>)?;
    let toggle_vis =
        MenuItem::with_id(app, "toggle_visible", "Показать / Скрыть", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &shot_item,
            &open_item,
            &sys_mon_item,
            &dnd_item,
            &reset_item,
            &toggle_vis,
            &sep,
            &quit_item,
        ],
    )?;

    let icon = Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    let settings_for_menu = settings.clone();
    let hidden_for_menu = user_hidden.clone();
    let sys_mon_for_menu = sys_mon_item.clone();

    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("Pixel Pal")
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open_settings" => show_settings_window(app, None),
            "take_screenshot" => screenshot::start(app, "region"),
            "toggle_sys_monitor" => {
                let updated = {
                    let mut guard = settings_for_menu.lock().unwrap();
                    guard.sys_monitor_enabled = !guard.sys_monitor_enabled;
                    guard.clone()
                };
                let _ = sys_mon_for_menu.set_checked(updated.sys_monitor_enabled);
                let _ = storage::save_settings(app, &updated);
                let _ = app.emit("settings-updated", &updated);
            }
            "toggle_dnd" => {
                let updated = {
                    let mut guard = settings_for_menu.lock().unwrap();
                    guard.dnd = !guard.dnd;
                    guard.clone()
                };
                let _ = storage::save_settings(app, &updated);
                let _ = app.emit("settings-updated", &updated);
            }
            "reset_break" => {
                let _ = app.emit("break-reset", ());
            }
            "toggle_visible" => {
                if let Some(win) = app.get_webview_window("main") {
                    let is_hidden = hidden_for_menu.load(Ordering::Relaxed);
                    if is_hidden {
                        hidden_for_menu.store(false, Ordering::Relaxed);
                        let _ = win.show();
                        let _ = app.emit_to("main", "main-visibility", true);
                    } else {
                        hidden_for_menu.store(true, Ordering::Relaxed);
                        let _ = win.hide();
                        let _ = app.emit_to("main", "main-visibility", false);
                    }
                }
            }
            "quit" => {
                if settings_for_menu.lock().unwrap().replace_windows_toasts {
                    let _ = win_monitor::set_windows_toasts_suppressed(false);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_settings_window(tray.app_handle(), None);
            }
        })
        .build(app)?;

    Ok(sys_mon_item)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Trim WebView2 / V8 memory footprint before WebView2 environment initializes.
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            concat!(
                "--js-flags=\"--max-old-space-size=48 --optimize-for-size\" ",
                "--num-raster-threads=1 ",
                "--disable-gpu-shader-disk-cache ",
                "--disable-gpu-program-cache ",
                "--disable-background-networking ",
                "--disable-component-update ",
                "--disable-sync ",
                "--disable-default-apps ",
                "--disable-extensions ",
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate,OptimizationHints,MediaRouter,AutofillServerCommunication"
            ),
        );
    }

    let settings = Arc::new(Mutex::new(AppSettings::default()));
    let settings_loaded = Arc::new(AtomicBool::new(false));
    let user_hidden = Arc::new(AtomicBool::new(false));
    let bubble_visible = Arc::new(AtomicBool::new(false));
    let is_dragging = Arc::new(AtomicBool::new(false));
    let sys_monitor_preview = Arc::new(AtomicBool::new(false));
    let sys_monitor_force = Arc::new(AtomicBool::new(false));

    let setup_settings = settings.clone();
    let setup_loaded = settings_loaded.clone();
    let setup_hidden = user_hidden.clone();
    let setup_bubble = bubble_visible.clone();
    let setup_dragging = is_dragging.clone();
    let setup_preview = sys_monitor_preview.clone();
    let setup_force = sys_monitor_force.clone();

    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    screenshot::on_shortcut(app, shortcut, event.state());
                })
                .build(),
        )
        .register_uri_scheme_protocol(screenshot::SHOT_PROTOCOL, |_ctx, _request| {
            screenshot::handle_protocol()
        })
        .manage(AppState {
            settings,
            settings_loaded,
            bubble_visible,
            is_dragging,
            sys_monitor_preview,
            sys_monitor_force,
            tray_sys_monitor: Mutex::new(None),
            pending_settings_tab: Mutex::new(None),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let loaded = ensure_settings_loaded(&handle, &setup_settings, &setup_loaded);
            let _ = win_monitor::set_windows_toasts_suppressed(loaded.replace_windows_toasts);
            if let Err(e) = screenshot::apply_hotkeys(
                &handle,
                &loaded.screenshot_hotkey,
                &loaded.screenshot_full_hotkey,
            ) {
                eprintln!("screenshot hotkeys: {e}");
            }

            // Apply saved window size & position (or place in bottom-right of primary monitor on first launch)
            apply_main_window_scale(&handle, loaded.scale);
            if let Some(win) = handle.get_webview_window("main") {
                if let (Some(x), Some(y)) = (loaded.pos_x, loaded.pos_y) {
                    let _ = win.set_position(PhysicalPosition::new(x, y));
                } else if let Ok(Some(monitor)) = win.primary_monitor() {
                    let mon_size = monitor.size();
                    let mon_pos = monitor.position();
                    let win_size = win.outer_size().unwrap_or(tauri::PhysicalSize::new(320, 340));
                    let x = mon_pos.x + mon_size.width as i32 - win_size.width as i32 - 36;
                    let y = mon_pos.y + mon_size.height as i32 - win_size.height as i32 - 72;
                    let _ = win.set_position(PhysicalPosition::new(x, y));
                } else {
                    let _ = win.center();
                }
                let _ = win.show();

                // Native Drag & Drop onto the companion window (Drop Zone)
                let drop_handle = handle.clone();
                let drop_settings = setup_settings.clone();
                win.on_window_event(move |event| {
                    if let WindowEvent::DragDrop(dd) = event {
                        match dd {
                            DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => {
                                let _ = drop_handle.emit("file-drag-over", true);
                            }
                            DragDropEvent::Leave => {
                                let _ = drop_handle.emit("file-drag-over", false);
                            }
                            DragDropEvent::Drop { paths, .. } => {
                                let _ = drop_handle.emit("file-drag-over", false);
                                if paths.is_empty() {
                                    return;
                                }
                                // If a single .json file is dropped, try loading it as a skin
                                if paths.len() == 1
                                    && paths[0]
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .map(|e| e.eq_ignore_ascii_case("json"))
                                        .unwrap_or(false)
                                {
                                    if let Ok(raw_json) = std::fs::read_to_string(&paths[0]) {
                                        let file_name = paths[0]
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("skin.json")
                                            .to_string();
                                        let _ = drop_handle.emit(
                                            "skin-file-dropped",
                                            SkinDroppedPayload {
                                                file_name,
                                                raw_json,
                                            },
                                        );
                                        return;
                                    }
                                }
                                // Otherwise ask user to confirm before moving dropped files to Recycle Bin
                                let drop_to_trash =
                                    drop_settings.lock().unwrap().drop_to_trash;
                                if drop_to_trash {
                                    let valid_paths: Vec<String> = paths
                                        .iter()
                                        .filter(|p| p.exists())
                                        .map(|p| p.to_string_lossy().to_string())
                                        .collect();
                                    if !valid_paths.is_empty() {
                                        let first_name = paths[0]
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("file")
                                            .to_string();
                                        let _ = drop_handle.emit(
                                            "files-drop-pending",
                                            FilesDropPendingPayload {
                                                count: valid_paths.len(),
                                                first_name,
                                                paths: valid_paths,
                                            },
                                        );
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }

            let tray_sys_mon = setup_tray(&handle, setup_settings.clone(), setup_hidden.clone())?;
            if let Ok(mut slot) = app.state::<AppState>().tray_sys_monitor.lock() {
                *slot = Some(tray_sys_mon);
            }
            spawn_system_monitor(
                handle.clone(),
                setup_settings.clone(),
                setup_hidden,
                setup_bubble,
                setup_dragging,
            );
            sys_monitor::spawn_sys_metrics_monitor(
                handle.clone(),
                setup_settings.clone(),
                setup_preview,
                setup_force,
            );
            audio_beat::spawn_audio_beat_monitor(handle.clone(), setup_settings.clone());
            watcher::spawn_watcher(handle.clone(), setup_settings.clone());
            notifications::spawn_notification_watcher(handle.clone(), setup_settings);
            for arg in std::env::args().skip(1) {
                if arg == "--settings" {
                    show_settings_window(&handle, None);
                    break;
                } else if let Some(tab) = arg.strip_prefix("--settings=") {
                    show_settings_window(&handle, Some(tab));
                    break;
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            save_window_position,
            reset_window_position,
            open_settings,
            take_pending_settings_tab,
            activate_notification_app,
            copy_to_clipboard,
            eat_cursor,
            set_temp_scale,
            list_custom_skins,
            save_custom_skin,
            delete_custom_skin,
            export_skin_to_file,
            trigger_test_break,
            trigger_test_notification,
            reset_break_timer,
            set_bubble_visible,
            set_dragging,
            confirm_trash_files,
            media_control,
            get_achievements,
            save_achievements,
            get_daily_stats,
            save_daily_stats,
            take_screenshot,
            shot_get_start,
            shot_ready,
            shot_close,
            shot_copy,
            shot_save,
            apply_screenshot_hotkeys,
            equip_accessory,
            get_app_version,
            check_for_updates,
            install_update,
            list_local_drives,
            set_sys_monitor_preview,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
