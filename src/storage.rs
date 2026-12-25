use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

fn default_language() -> String {
    "ru".to_string()
}

fn default_motion_level() -> u8 { 2 }

fn default_volume() -> u32 {
    100
}
fn default_true() -> bool {
    true
}

// macOS prompts for system audio / accessibility access. Wait for explicit opt-in.
fn default_privileged_monitor() -> bool {
    cfg!(windows)
}

fn default_bubble_font_size() -> u32 {
    13
}

fn default_reminder_key() -> String {
    "Alt+Shift+R".into()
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
    if cfg!(target_os = "macos") { "/".into() } else { "C:".into() }
}

pub fn normalize_drive_letter(input: &str) -> Option<String> {
    let trimmed = input.trim();
    #[cfg(target_os = "macos")]
    if trimmed == "/" || trimmed.strip_prefix("/Volumes/").is_some_and(|s| !s.is_empty() && !s.contains('/') && s != ".." && s != ".") {
        return Some(trimmed.to_owned());
    }
    let first = trimmed.chars().next()?;
    if first.is_ascii_alphabetic() {
        Some(format!("{}:", first.to_ascii_uppercase()))
    } else {
        None
    }
}

fn default_theme() -> String {
    "system".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

impl SysMonitorMetrics {
    pub fn any_enabled(&self) -> bool {
        self.cpu
            || self.ram
            || self.gpu
            || self.vram
            || self.disk_io
            || self.disk_space
            || self.net
            || self.battery
            || self.uptime
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub memory: crate::memory::Options,
    #[serde(default)]
    pub finder: crate::cursor_finder::Options,
    #[serde(default = "default_reminder_key")]
    pub reminder_hotkey: String,
    #[serde(default)]
    pub clip_slots: crate::clip_slots::Keys,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub replace_windows_toasts: bool,
    #[serde(default)]
    pub custom_notification_sound: String,
    #[serde(default)]
    pub mute_system_notification_sound: bool,
    #[serde(default)]
    pub disable_system_prtsc: bool,
    #[serde(default)]
    pub ios_pwa_enabled: bool,
    #[serde(default)]
    pub smoke_timer_enabled: bool,
    #[serde(default = "default_true")]
    pub smoke_prompt_answered: bool,
    #[serde(default = "default_smoke_daily_limit")]
    pub smoke_daily_limit: u32,
    #[serde(default = "default_smoke_wake_hour")]
    pub smoke_wake_hour: u8,
    #[serde(default = "default_smoke_sleep_hour")]
    pub smoke_sleep_hour: u8,
    #[serde(default = "default_bubble_font_size")]
    pub bubble_font_size: u32,
    #[serde(default)]
    pub hub_width: Option<u32>,
    #[serde(default)]
    pub hub_height: Option<u32>,
    #[serde(default)]
    pub settings_win_x: Option<i32>,
    #[serde(default)]
    pub settings_win_y: Option<i32>,
    #[serde(default)]
    pub settings_win_w: Option<u32>,
    #[serde(default)]
    pub settings_win_h: Option<u32>,
    #[serde(default)]
    pub settings_win_maximized: bool,
    #[serde(default = "default_skin_id")]
    pub active_skin_id: String,
    #[serde(default = "default_one")]
    pub scale: f64,
    #[serde(default = "default_one")]
    pub opacity: f64,
    #[serde(default = "default_radial_hover_delay_ms")]
    pub radial_hover_delay_ms: u32,
    #[serde(default = "default_true")]
    pub follow_cursor: bool,
    #[serde(default = "default_motion_level")]
    pub motion_level: u8,
    #[serde(default = "default_true")]
    pub motion_auto: bool,
    #[serde(default = "default_true", alias = "motionCursor")]
    pub motion_petting: bool,
    #[serde(default = "default_true")]
    pub hide_in_fullscreen: bool,
    #[serde(default)]
    pub dock_to_taskbar: bool,
    #[serde(default)]
    pub dnd: bool,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_break_interval")]
    pub break_interval_min: u32,
    #[serde(default = "default_idle_reset")]
    pub idle_reset_min: u32,
    #[serde(default = "default_away_grace")]
    pub away_grace_sec: u32,
    #[serde(default = "default_min_break")]
    pub min_break_min: u32,
    #[serde(default = "default_escalate_after")]
    pub escalate_after_min: u32,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_volume")]
    pub impact_volume: u32,
    #[serde(default = "default_volume")]
    pub notification_volume: u32,
    #[serde(default = "default_volume")]
    pub click_volume: u32,
    #[serde(default = "default_privileged_monitor")]
    pub notifications_enabled: bool,
    #[serde(default = "default_notif_dur")]
    pub notification_duration_sec: u32,
    #[serde(default = "default_notif_group")]
    pub notification_group_sec: u32,
    #[serde(default)]
    pub ignored_apps: Vec<String>,
    #[serde(default)]
    pub pos_x: Option<i32>,
    #[serde(default)]
    pub pos_y: Option<i32>,
    #[serde(default = "default_true")]
    pub mini_player_enabled: bool,
    #[serde(default = "default_privileged_monitor")]
    pub audio_reactive: bool,
    #[serde(default = "default_true")]
    pub drop_to_trash: bool,
    #[serde(default = "default_true")]
    pub file_actions: bool,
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
    #[serde(default = "default_true")]
    pub hide_on_screenshot: bool,
    #[serde(default)]
    pub sys_monitor_enabled: bool,
    #[serde(default = "default_sys_monitor_interval")]
    pub sys_monitor_interval_sec: u32,
    #[serde(default = "default_sys_monitor_disk")]
    pub sys_monitor_disk: String,
    #[serde(default)]
    pub sys_monitor_disks: Vec<String>,
    #[serde(default)]
    pub sys_monitor_metrics: SysMonitorMetrics,
    #[serde(default = "default_true")]
    pub remote_display_enabled: bool,
    #[serde(default = "default_remote_display_mode")]
    pub remote_display_mode: String,
    #[serde(default = "default_remote_display_sound")]
    pub remote_display_sound: String,
    #[serde(default = "default_remote_display_port")]
    pub remote_display_port: u16,
    #[serde(default)]
    pub remote_display_token: String,
}

fn default_skin_id() -> String {
    "clawd".to_string()
}
fn default_one() -> f64 {
    1.0
}
fn default_radial_hover_delay_ms() -> u32 {
    250
}
fn default_break_interval() -> u32 {
    45
}
fn default_idle_reset() -> u32 {
    4
}
fn default_away_grace() -> u32 {
    15
}
fn default_min_break() -> u32 {
    2
}
fn default_escalate_after() -> u32 {
    5
}
fn default_notif_dur() -> u32 {
    5
}
fn default_notif_group() -> u32 {
    4
}
fn default_remote_display_mode() -> String {
    "auto".to_string()
}
fn default_remote_display_sound() -> String {
    "pc".to_string()
}
fn default_remote_display_port() -> u16 {
    47831
}
fn default_smoke_daily_limit() -> u32 {
    10
}
fn default_smoke_wake_hour() -> u8 {
    9
}
fn default_smoke_sleep_hour() -> u8 {
    23
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: default_language(),
            theme: default_theme(),
            auto_check_updates: true,
            replace_windows_toasts: false,
            custom_notification_sound: String::new(),
            mute_system_notification_sound: false,
            disable_system_prtsc: false,
            ios_pwa_enabled: false,
            smoke_timer_enabled: false,
            smoke_prompt_answered: true,
            smoke_daily_limit: default_smoke_daily_limit(),
            smoke_wake_hour: default_smoke_wake_hour(),
            smoke_sleep_hour: default_smoke_sleep_hour(),
            bubble_font_size: default_bubble_font_size(),
            hub_width: None,
            hub_height: None,
            settings_win_x: None,
            settings_win_y: None,
            settings_win_w: None,
            settings_win_h: None,
            settings_win_maximized: false,
            active_skin_id: default_skin_id(),
            scale: 1.0,
            opacity: 1.0,
            radial_hover_delay_ms: default_radial_hover_delay_ms(),
            follow_cursor: true,
            motion_level: default_motion_level(),
            motion_auto: true,
            motion_petting: true,
            hide_in_fullscreen: true,
            dock_to_taskbar: false,
            dnd: false,
            autostart: false,
            break_interval_min: 45,
            idle_reset_min: 4,
            away_grace_sec: 15,
            min_break_min: 2,
            escalate_after_min: 5,
            sound_enabled: true,
            impact_volume: default_volume(),
            notification_volume: default_volume(),
            click_volume: default_volume(),
            notifications_enabled: default_privileged_monitor(),
            notification_duration_sec: 5,
            notification_group_sec: 4,
            ignored_apps: vec![],
            pos_x: None,
            pos_y: None,
            mini_player_enabled: true,
            audio_reactive: default_privileged_monitor(),
            drop_to_trash: true,
            file_actions: true,
            watcher_enabled: true,
            clipboard_helper: true,
            daily_summary_enabled: true,
            daily_summary_time: default_daily_summary_time(),
            memory: Default::default(),
            finder: Default::default(),
            reminder_hotkey: default_reminder_key(),
            clip_slots: Default::default(),
            screenshot_hotkey: default_screenshot_hotkey(),
            screenshot_full_hotkey: default_screenshot_full_hotkey(),
            hide_on_screenshot: true,
            sys_monitor_enabled: false,
            sys_monitor_interval_sec: default_sys_monitor_interval(),
            sys_monitor_disk: default_sys_monitor_disk(),
            sys_monitor_disks: vec![default_sys_monitor_disk()],
            sys_monitor_metrics: SysMonitorMetrics::default(),
            remote_display_enabled: true,
            remote_display_mode: default_remote_display_mode(),
            remote_display_sound: default_remote_display_sound(),
            remote_display_port: default_remote_display_port(),
            remote_display_token: String::new(),
        }
    }
}

impl AppSettings {
    pub fn clamp_fields(&mut self) {
        self.impact_volume = self.impact_volume.min(100);
        self.notification_volume = self.notification_volume.min(100);
        self.click_volume = self.click_volume.min(100);
        self.scale = self.scale.clamp(0.5, 2.5);
        self.opacity = self.opacity.clamp(0.25, 1.0);
        self.radial_hover_delay_ms = self.radial_hover_delay_ms.min(1500);
        self.break_interval_min = self.break_interval_min.clamp(1, 240);
        self.idle_reset_min = self.idle_reset_min.clamp(1, 30);
        self.away_grace_sec = self.away_grace_sec.clamp(5, 300);
        self.min_break_min = self.min_break_min.clamp(1, 30);
        self.escalate_after_min = self.escalate_after_min.clamp(1, 60);
        self.notification_duration_sec = self.notification_duration_sec.clamp(2, 30);
        self.notification_group_sec = self.notification_group_sec.clamp(1, 30);
        self.motion_level = self.motion_level.min(3);
        self.finder.seconds = self.finder.seconds.clamp(0.6, 4.0);
        self.finder.sensitivity = self.finder.sensitivity.min(2);
        self.smoke_daily_limit = self.smoke_daily_limit.clamp(1, 60);
        self.smoke_wake_hour = self.smoke_wake_hour.min(23);
        self.smoke_sleep_hour = self.smoke_sleep_hour.min(23);
        self.bubble_font_size = self.bubble_font_size.clamp(10, 22);
        self.hub_width = self.hub_width.map(|w| w.clamp(200, 680));
        self.hub_height = self.hub_height.map(|h| h.clamp(120, 480));
        self.sys_monitor_interval_sec = self.sys_monitor_interval_sec.clamp(1, 5);
        let disks = self.effective_sys_monitor_disks();
        self.sys_monitor_disk = disks[0].clone();
        self.sys_monitor_disks = disks;
        if self.language != "en" {
            self.language = "ru".to_string();
        }
    }

    /// Returns normalized, deduplicated list of drives selected for disk-space monitoring.
    /// Falls back to legacy `sys_monitor_disk` when `sys_monitor_disks` is empty.
    pub fn effective_sys_monitor_disks(&self) -> Vec<String> {
        let mut out = Vec::new();
        for raw in &self.sys_monitor_disks {
            if let Some(d) = normalize_drive_letter(raw) {
                if !out.contains(&d) {
                    out.push(d);
                }
            }
        }
        if out.is_empty() {
            out.push(
                normalize_drive_letter(&self.sys_monitor_disk)
                    .unwrap_or_else(default_sys_monitor_disk),
            );
        }
        out
    }

    pub fn is_en(&self) -> bool {
        self.language == "en"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomSkinEntry {
    pub id: String,
    pub raw_json: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementStats {
    pub night_work_sec: u64,
    pub music_sec: u64,
    pub clean_count: u64,
    pub vibe_sec: u64,
    pub breaks_taken: u64,
    pub total_active_sec: u64,
    pub drops_eaten: u64,
    pub watches_completed: u64,
    pub days_together: u64,
    pub throws: u64,
    pub screenshots: u64,
    pub best_cpm: u32,
    pub breaks_in_row: u32,
    pub punishments_seen: Vec<String>,
    pub last_active_date: Option<String>,
    pub first_date: Option<String>,
    pub multi_task_sec: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyAchTracker {
    pub date: String,
    pub active_sec: u64,
    pub day_credited: bool,
    pub pokes: u32,
    pub vibe_sec: u64,
    pub music_sec: u64,
    pub night_work_sec: u64,
    pub breaks_taken: u64,
    pub clean_count: u64,
    pub watches_completed: u64,
    pub throws: u64,
    pub screenshots: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AchievementsData {
    pub schema_version: u32,
    pub stats: AchievementStats,
    pub levels: BTreeMap<String, u8>,
    pub secrets: Vec<String>,
    pub equipped: BTreeMap<String, String>,
    pub today: DailyAchTracker,
    pub unlocked: Vec<String>,
    pub equipped_accessory: Option<String>,
}

/// Exact same folder as v1.x (`%APPDATA%\com.vaban.pixel-pal`) so user settings,
/// custom skins, achievements, and daily stats migrate seamlessly.
/// Under `#[cfg(test)]`, always isolate into a per-run temp folder so unit tests never
/// overwrite the developer's real settings, stats, achievements, or registry keys.
pub fn data_dir() -> Result<PathBuf, String> {
    #[cfg(test)]
    let dir = std::env::temp_dir().join(format!("pixel-pal-unit-tests-{}", std::process::id()));

    #[cfg(all(target_os = "macos", not(test)))]
    let dir = PathBuf::from(std::env::var_os("HOME").ok_or("HOME unavailable")?)
        .join("Library/Application Support/com.vaban.pixel-pal");
    #[cfg(all(windows, not(test)))]
    let dir = {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("com.vaban.pixel-pal")
    };

    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn skins_dir() -> Result<PathBuf, String> {
    let dir = data_dir()?.join("skins");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn load_settings() -> AppSettings {
    let Ok(dir) = data_dir() else {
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
    settings.clamp_fields();
    settings.autostart = crate::win_monitor::get_autostart();
    settings
}

#[cfg(windows)]
fn replace_file_atomic(tmp: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }
    let src_w: Vec<u16> = tmp
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    for attempt in 0..3 {
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    Err(format!(
        "MoveFileExW failed: {}",
        std::io::Error::last_os_error()
    ))
}

#[cfg(not(windows))]
fn replace_file_atomic(tmp: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    fs::rename(tmp, dst).map_err(|e| e.to_string())
}

/// Atomically writes `bytes` to `path` via a unique sibling temp file, `sync_all`, and
/// atomic replacement (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`
/// on Windows, `fs::rename` on Unix). Never falls back to non-atomic direct `fs::write`.
pub(crate) fn write_bytes_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{file_name}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> Result<(), String> {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    if let Err(e) = replace_file_atomic(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn save_settings_file(settings: &AppSettings) -> Result<(), String> {
    let dir = data_dir()?;
    let path = dir.join("settings.json");
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    write_bytes_atomic(&path, json.as_bytes())
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    save_settings_file(settings)?;
    #[cfg(not(test))]
    {
        let _ = crate::win_monitor::set_autostart(settings.autostart);
        #[cfg(windows)]
        let _ = crate::win_monitor::set_windows_toasts_suppressed(settings.replace_windows_toasts);
    }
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

pub fn list_custom_skins() -> Result<Vec<CustomSkinEntry>, String> {
    let dir = skins_dir()?;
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

pub fn custom_skin_id(id: &str) -> String {
    let safe_id = sanitize_id(id);
    if crate::skins::is_builtin_skin(&safe_id) {
        format!("{safe_id}-custom")
    } else {
        safe_id
    }
}

pub fn save_custom_skin(id: &str, raw_json: &str) -> Result<String, String> {
    let safe_id = custom_skin_id(id);
    if safe_id.is_empty() {
        return Err("Пустой ID скина".to_string());
    }
    let dir = skins_dir()?;
    let path = dir.join(format!("{safe_id}.json"));
    fs::write(path, raw_json).map_err(|e| e.to_string())?;
    Ok(safe_id)
}

pub fn read_custom_skin(id: &str) -> Option<String> {
    fs::read_to_string(skins_dir().ok()?.join(format!("{}.json", sanitize_id(id)))).ok()
}

pub fn delete_custom_skin(id: &str) -> Result<(), String> {
    let safe_id = sanitize_id(id);
    let dir = skins_dir()?;
    let path = dir.join(format!("{safe_id}.json"));
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn load_achievements() -> AchievementsData {
    let Ok(dir) = data_dir() else {
        return AchievementsData::default();
    };
    let path = dir.join("achievements.json");
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<AchievementsData>(&s).ok())
        .unwrap_or_default()
}

pub fn save_achievements(data: &AchievementsData) -> Result<(), String> {
    let dir = data_dir()?;
    let path = dir.join("achievements.json");
    let json = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    write_bytes_atomic(&path, json.as_bytes())
}

pub fn load_daily_stats_raw() -> Option<String> {
    let dir = data_dir().ok()?;
    fs::read_to_string(dir.join("daily_stats.json")).ok()
}

pub fn save_daily_stats_raw(json: &str) -> Result<(), String> {
    let dir = data_dir()?;
    let path = dir.join("daily_stats.json");
    write_bytes_atomic(&path, json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_data_dir_is_isolated_from_real_appdata() {
        let dir = data_dir().expect("test data_dir");
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let real_dir = PathBuf::from(appdata).join("com.vaban.pixel-pal");
            assert_ne!(
                dir, real_dir,
                "unit tests must never write to real %APPDATA%\\com.vaban.pixel-pal"
            );
        }
    }
}

pub fn read_local<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    data_dir()
        .ok()
        .and_then(|d| fs::read(d.join(name)).ok())
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}
pub fn write_local<T: Serialize>(name: &str, value: &T) -> Result<(), String> {
    let file = data_dir()?.join(name);
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    write_bytes_atomic(&file, &bytes)
}

#[test]
fn old_settings_keep_preferences_and_memory_opt_in() {
    let mut existing = serde_json::to_value(AppSettings::default()).unwrap();
    let map = existing.as_object_mut().unwrap();
    for field in [
        "memory", "finder", "reminderHotkey", "sysMonitorDisks",
        "impactVolume", "notificationVolume", "clickVolume",
    ] {
        map.remove(field);
    }
    map.insert("activeSkinId".into(), "friendly-ghost".into());
    map.insert("sysMonitorDisk".into(), "d:".into());
    let mut settings: AppSettings = serde_json::from_value(existing).unwrap();
    settings.clamp_fields();
    assert_eq!(settings.active_skin_id, "friendly-ghost");
    assert_eq!(settings.impact_volume, 100);
    assert_eq!(settings.notification_volume, 100);
    assert_eq!(settings.click_volume, 100);
    assert_eq!(settings.memory.consent, None);
    assert!(settings.finder.enabled);
    assert!(crate::screenshot::parse_hotkey(&settings.reminder_hotkey).is_some());
    assert_eq!(settings.sys_monitor_disk, "D:");
    assert_eq!(settings.sys_monitor_disks, vec!["D:".to_string()]);
}

#[test]
fn multi_disk_settings_deduplicate_and_sync_primary() {
    let mut s = AppSettings::default();
    s.sys_monitor_disks = vec!["d:".into(), "C:\\".into(), "D:".into(), "k".into()];
    s.clamp_fields();
    assert_eq!(s.sys_monitor_disks, vec!["D:", "C:", "K:"]);
    assert_eq!(s.sys_monitor_disk, "D:");
}

#[test]
fn new_r1_settings_defaults_and_clamping() {
    let old_json = r#"{"activeSkinId":"clawd","language":"en"}"#;
    let mut s: AppSettings = serde_json::from_str(old_json).unwrap();
    assert!(!s.ios_pwa_enabled);
    assert_eq!(s.custom_notification_sound, "");
    assert!(!s.mute_system_notification_sound);
    assert!(!s.disable_system_prtsc);
    assert!(!s.smoke_timer_enabled);
    assert!(s.smoke_prompt_answered);
    assert_eq!(s.smoke_daily_limit, 10);
    assert_eq!(s.smoke_wake_hour, 9);
    assert_eq!(s.smoke_sleep_hour, 23);

    let fresh = AppSettings::default();
    assert!(!fresh.mute_system_notification_sound);
    assert!(fresh.smoke_prompt_answered);

    s.smoke_daily_limit = 999;
    s.smoke_wake_hour = 99;
    s.smoke_sleep_hour = 42;
    s.away_grace_sec = 0;
    s.min_break_min = 100;
    s.notification_duration_sec = 1;
    s.notification_group_sec = 99;
    s.motion_level = 9;
    s.finder.seconds = 99.0;
    s.finder.sensitivity = 9;
    s.clamp_fields();

    assert_eq!(s.smoke_daily_limit, 60);
    assert_eq!(s.smoke_wake_hour, 23);
    assert_eq!(s.smoke_sleep_hour, 23);
    assert_eq!(s.away_grace_sec, 5);
    assert_eq!(s.min_break_min, 30);
    assert_eq!(s.notification_duration_sec, 2);
    assert_eq!(s.notification_group_sec, 30);
    assert_eq!(s.motion_level, 3);
    assert!((s.finder.seconds - 4.0).abs() < 1e-6);
    assert_eq!(s.finder.sensitivity, 2);

    save_daily_stats_raw(r#"{"ok":true}"#).unwrap();
    assert_eq!(load_daily_stats_raw().as_deref(), Some(r#"{"ok":true}"#));
}

#[test]
fn hide_on_screenshot_defaults_true_and_roundtrips_false() {
    let default_settings = AppSettings::default();
    assert!(default_settings.hide_on_screenshot);

    let from_empty: AppSettings = serde_json::from_str("{}").unwrap();
    assert!(
        from_empty.hide_on_screenshot,
        "empty JSON must default hide_on_screenshot to true"
    );

    let mut disabled = AppSettings::default();
    disabled.hide_on_screenshot = false;
    let json = serde_json::to_string(&disabled).unwrap();
    assert!(json.contains("\"hideOnScreenshot\":false"));
    let roundtripped: AppSettings = serde_json::from_str(&json).unwrap();
    assert!(!roundtripped.hide_on_screenshot);
}

#[test]
fn atomic_save_replaces_existing_file_without_leaving_temp() {
    // Test atomic replacement in an isolated subdirectory so parallel unit tests writing
    // `settings.json` / `smoke_timer.json` in the shared test `data_dir()` cannot race.
    let dir = data_dir().unwrap().join("atomic_save_test");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let settings_path = dir.join("settings.json");
    let mut s = AppSettings::default();
    s.active_skin_id = "clawd".to_string();
    write_bytes_atomic(&settings_path, serde_json::to_string_pretty(&s).unwrap().as_bytes()).unwrap();
    s.active_skin_id = "friendly-ghost".to_string();
    write_bytes_atomic(&settings_path, serde_json::to_string_pretty(&s).unwrap().as_bytes()).unwrap();
    let raw = fs::read_to_string(&settings_path).unwrap();
    let loaded: AppSettings = serde_json::from_str(&raw).unwrap();
    assert_eq!(loaded.active_skin_id, "friendly-ghost");

    let stats_path = dir.join("daily_stats.json");
    write_bytes_atomic(&stats_path, br#"{"v":1}"#).unwrap();
    write_bytes_atomic(&stats_path, br#"{"v":2}"#).unwrap();
    assert_eq!(fs::read_to_string(&stats_path).unwrap(), r#"{"v":2}"#);

    let leftover_tmps: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("tmp"))
        .collect();
    assert!(leftover_tmps.is_empty(), "atomic save must not leave .tmp files");
    let _ = fs::remove_dir_all(&dir);
}
