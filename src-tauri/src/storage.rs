use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

fn default_language() -> String {
    "ru".to_string()
}

fn default_true() -> bool {
    true
}

fn default_bubble_font_size() -> u32 {
    13
}

fn default_daily_summary_time() -> String {
    "18:00".to_string()
}

fn default_screenshot_hotkey() -> String {
    "Alt+Shift+KeyS".to_string()
}

fn default_screenshot_full_hotkey() -> String {
    "Alt+Shift+KeyF".to_string()
}

fn default_sys_monitor_interval() -> u32 {
    2
}

fn default_sys_monitor_disk() -> String {
    "C:".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SysMonitorMetrics {
    #[serde(default = "default_true")]
    pub cpu: bool,
    #[serde(default = "default_true")]
    pub ram: bool,
    #[serde(default = "default_true")]
    pub gpu: bool,
    #[serde(default)]
    pub vram: bool,
    #[serde(default)]
    pub disk_io: bool,
    #[serde(default)]
    pub disk_space: bool,
    #[serde(default = "default_true")]
    pub net: bool,
    #[serde(default)]
    pub battery: bool,
    #[serde(default)]
    pub uptime: bool,
}

impl Default for SysMonitorMetrics {
    fn default() -> Self {
        Self {
            cpu: true,
            ram: true,
            gpu: true,
            vram: false,
            disk_io: false,
            disk_space: false,
            net: true,
            battery: false,
            uptime: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub replace_windows_toasts: bool,
    #[serde(default = "default_bubble_font_size")]
    pub bubble_font_size: u32,
    #[serde(default)]
    pub hub_width: Option<u32>,
    #[serde(default)]
    pub hub_height: Option<u32>,
    pub active_skin_id: String,
    pub scale: f64,
    pub opacity: f64,
    pub follow_cursor: bool,
    pub hide_in_fullscreen: bool,
    #[serde(default)]
    pub dock_to_taskbar: bool,
    pub dnd: bool,
    pub autostart: bool,
    pub break_interval_min: u32,
    pub idle_reset_min: u32,
    pub escalate_after_min: u32,
    pub sound_enabled: bool,
    pub notifications_enabled: bool,
    pub notification_duration_sec: u32,
    pub notification_group_sec: u32,
    pub ignored_apps: Vec<String>,
    pub pos_x: Option<i32>,
    pub pos_y: Option<i32>,
    #[serde(default = "default_true")]
    pub mini_player_enabled: bool,
    #[serde(default = "default_true")]
    pub audio_reactive: bool,
    #[serde(default = "default_true")]
    pub drop_to_trash: bool,
    #[serde(default = "default_true")]
    pub watcher_enabled: bool,
    #[serde(default = "default_true")]
    pub clipboard_helper: bool,
    #[serde(default = "default_true")]
    pub daily_summary_enabled: bool,
    #[serde(default = "default_daily_summary_time")]
    pub daily_summary_time: String,
    #[serde(default = "default_screenshot_hotkey")]
    pub screenshot_hotkey: String,
    #[serde(default = "default_screenshot_full_hotkey")]
    pub screenshot_full_hotkey: String,
    #[serde(default)]
    pub sys_monitor_enabled: bool,
    #[serde(default = "default_sys_monitor_interval")]
    pub sys_monitor_interval_sec: u32,
    #[serde(default = "default_sys_monitor_disk")]
    pub sys_monitor_disk: String,
    #[serde(default)]
    pub sys_monitor_metrics: SysMonitorMetrics,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: default_language(),
            auto_check_updates: true,
            replace_windows_toasts: false,
            bubble_font_size: default_bubble_font_size(),
            hub_width: None,
            hub_height: None,
            active_skin_id: "clawd".to_string(),
            scale: 1.0,
            opacity: 1.0,
            follow_cursor: true,
            hide_in_fullscreen: true,
            dock_to_taskbar: false,
            dnd: false,
            autostart: false,
            break_interval_min: 45,
            idle_reset_min: 4,
            escalate_after_min: 5,
            sound_enabled: true,
            notifications_enabled: true,
            notification_duration_sec: 5,
            notification_group_sec: 4,
            ignored_apps: vec![],
            pos_x: None,
            pos_y: None,
            mini_player_enabled: true,
            audio_reactive: true,
            drop_to_trash: true,
            watcher_enabled: true,
            clipboard_helper: true,
            daily_summary_enabled: true,
            daily_summary_time: default_daily_summary_time(),
            screenshot_hotkey: default_screenshot_hotkey(),
            screenshot_full_hotkey: default_screenshot_full_hotkey(),
            sys_monitor_enabled: false,
            sys_monitor_interval_sec: default_sys_monitor_interval(),
            sys_monitor_disk: default_sys_monitor_disk(),
            sys_monitor_metrics: SysMonitorMetrics::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomSkinEntry {
    pub id: String,
    pub raw_json: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementStats {
    #[serde(default)]
    pub night_work_sec: u64,
    #[serde(default)]
    pub music_sec: u64,
    #[serde(default)]
    pub clean_count: u64,
    #[serde(default)]
    pub vibe_sec: u64,
    #[serde(default)]
    pub breaks_taken: u64,
    #[serde(default)]
    pub total_active_sec: u64,
    #[serde(default)]
    pub drops_eaten: u64,
    #[serde(default)]
    pub watches_completed: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AchievementsData {
    #[serde(default)]
    pub stats: AchievementStats,
    #[serde(default)]
    pub unlocked: Vec<String>,
    #[serde(default)]
    pub equipped_accessory: Option<String>,
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app_data_dir: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn skins_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = data_dir(app)?.join("skins");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn load_settings(app: &AppHandle) -> AppSettings {
    let Ok(dir) = data_dir(app) else {
        return AppSettings::default();
    };
    let path = dir.join("settings.json");
    let mut settings = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
        .unwrap_or_default();
    if settings.active_skin_id == "pixel-cat" {
        settings.active_skin_id = "clawd".to_string();
    }
    settings.autostart = crate::win_monitor::get_autostart();
    settings
}

pub fn save_settings(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    let dir = data_dir(app)?;
    let path = dir.join("settings.json");
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    let _ = crate::win_monitor::set_autostart(settings.autostart);
    let _ = crate::win_monitor::set_windows_toasts_suppressed(settings.replace_windows_toasts);
    Ok(())
}

fn sanitize_id(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn list_custom_skins(app: &AppHandle) -> Result<Vec<CustomSkinEntry>, String> {
    let dir = skins_dir(app)?;
    let mut out = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(raw_json) = fs::read_to_string(&path) {
                let id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("custom")
                    .to_string();
                out.push(CustomSkinEntry { id, raw_json });
            }
        }
    }
    Ok(out)
}

pub fn save_custom_skin(app: &AppHandle, id: &str, raw_json: &str) -> Result<String, String> {
    let safe_id = sanitize_id(id);
    if safe_id.is_empty() {
        return Err("Пустой ID скина".to_string());
    }
    let dir = skins_dir(app)?;
    let path = dir.join(format!("{safe_id}.json"));
    fs::write(path, raw_json).map_err(|e| e.to_string())?;
    Ok(safe_id)
}

pub fn delete_custom_skin(app: &AppHandle, id: &str) -> Result<(), String> {
    let safe_id = sanitize_id(id);
    let dir = skins_dir(app)?;
    let path = dir.join(format!("{safe_id}.json"));
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn load_achievements(app: &AppHandle) -> AchievementsData {
    let Ok(dir) = data_dir(app) else {
        return AchievementsData::default();
    };
    let path = dir.join("achievements.json");
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<AchievementsData>(&s).ok())
        .unwrap_or_default()
}

pub fn save_achievements(app: &AppHandle, data: &AchievementsData) -> Result<(), String> {
    let dir = data_dir(app)?;
    let path = dir.join("achievements.json");
    let json = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())?;
    Ok(())
}

/// Daily work/rest/typing stats are owned by the frontend; we just persist the JSON blob.
pub fn load_daily_stats(app: &AppHandle) -> serde_json::Value {
    let Ok(dir) = data_dir(app) else {
        return serde_json::Value::Null;
    };
    fs::read_to_string(dir.join("daily_stats.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .unwrap_or(serde_json::Value::Null)
}

pub fn save_daily_stats(app: &AppHandle, data: &serde_json::Value) -> Result<(), String> {
    let dir = data_dir(app)?;
    let json = serde_json::to_string(data).map_err(|e| e.to_string())?;
    fs::write(dir.join("daily_stats.json"), json).map_err(|e| e.to_string())?;
    Ok(())
}
