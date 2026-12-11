use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::storage;

pub const ACTIVE_IDLE_LIMIT_SEC: u64 = 60;
const REST_IDLE_CAP_SEC: u64 = 3 * 60 * 60;
const HISTORY_DAYS: usize = 30;
const TOP_TYPING: usize = 5;
const SAVE_EVERY_TICKS: u32 = 60;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DayStats {
    pub date: String,
    pub work_sec: u64,
    pub rest_sec: u64,
    pub breaks: u32,
    pub typing_sessions: u32,
    pub typing_keys: u64,
    pub typing_ms: u64,
    pub best_cpm: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TypingRecord {
    pub cpm: u32,
    pub keys: u32,
    pub duration_ms: u64,
    pub at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DailyStatsData {
    pub today: DayStats,
    pub history: Vec<DayStats>,
    pub top_typing: Vec<TypingRecord>,
    pub summary_shown_date: Option<String>,
}

impl Default for DailyStatsData {
    fn default() -> Self {
        Self {
            today: empty_day(local_date_key()),
            history: Vec::new(),
            top_typing: Vec::new(),
            summary_shown_date: None,
        }
    }
}

pub fn local_date_key() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

pub fn local_hour_min() -> (u16, u16) {
    let t = unsafe { GetLocalTime() };
    (t.wHour, t.wMinute)
}

fn empty_day(date: String) -> DayStats {
    DayStats {
        date,
        ..Default::default()
    }
}

pub struct DailyStatsStore {
    pub data: DailyStatsData,
    dirty: bool,
    ticks_since_save: u32,
}

impl DailyStatsStore {
    pub fn load() -> Self {
        let mut data: DailyStatsData = storage::load_daily_stats_raw()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if data.today.date.is_empty() {
            data.today = empty_day(local_date_key());
        }
        data.history.truncate(HISTORY_DAYS);
        data.top_typing.retain(|r| r.cpm > 0);
        data.top_typing.truncate(TOP_TYPING);

        let mut store = Self {
            data,
            dirty: false,
            ticks_since_save: 0,
        };
        store.roll_day_if_needed();
        store
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.ticks_since_save = 0;
        if let Ok(raw) = serde_json::to_string_pretty(&self.data) {
            if storage::save_daily_stats_raw(&raw).is_err() {
                self.dirty = true;
            }
        }
    }

    pub fn roll_day_if_needed(&mut self) {
        let key = local_date_key();
        if self.data.today.date == key {
            return;
        }
        let t = &self.data.today;
        if t.work_sec > 0 || t.rest_sec > 0 || t.typing_sessions > 0 {
            self.data.history.insert(0, self.data.today.clone());
            self.data.history.truncate(HISTORY_DAYS);
        }
        self.data.today = empty_day(key);
        self.dirty = true;
    }

    pub fn record_tick(&mut self, idle_sec: u64) {
        self.roll_day_if_needed();
        if idle_sec < ACTIVE_IDLE_LIMIT_SEC {
            self.data.today.work_sec += 1;
        } else if idle_sec < REST_IDLE_CAP_SEC {
            self.data.today.rest_sec += 1;
        }
        self.dirty = true;
        self.ticks_since_save += 1;
        if self.ticks_since_save >= SAVE_EVERY_TICKS {
            self.save();
        }
    }

    pub fn record_break(&mut self) {
        self.roll_day_if_needed();
        self.data.today.breaks += 1;
        self.dirty = true;
        self.save();
    }

    pub fn record_typing_session(&mut self, keys: u32, duration_ms: u64) -> (u32, bool) {
        self.roll_day_if_needed();
        let cpm = cpm_of(keys as u64, duration_ms);
        if cpm == 0 || cpm > 1500 {
            return (cpm, false);
        }
        let prev_best = self.data.top_typing.first().map(|r| r.cpm).unwrap_or(0);
        self.data.today.typing_sessions += 1;
        self.data.today.typing_keys += keys as u64;
        self.data.today.typing_ms += duration_ms;
        self.data.today.best_cpm = self.data.today.best_cpm.max(cpm);
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.data.top_typing.push(TypingRecord {
            cpm,
            keys,
            duration_ms,
            at,
        });
        self.data.top_typing.sort_by(|a, b| b.cpm.cmp(&a.cpm));
        self.data.top_typing.truncate(TOP_TYPING);
        self.dirty = true;
        self.save();
        (cpm, prev_best > 0 && cpm > prev_best)
    }

    pub fn is_summary_due(&mut self, enabled: bool, time_str: &str) -> bool {
        if !enabled {
            return false;
        }
        self.roll_day_if_needed();
        if self.data.summary_shown_date.as_deref() == Some(self.data.today.date.as_str()) {
            return false;
        }
        if self.data.today.work_sec < 5 * 60 {
            return false;
        }
        let parts: Vec<&str> = time_str.trim().split(':').collect();
        if parts.len() != 2 {
            return false;
        }
        let (Ok(th), Ok(tm)) = (parts[0].parse::<u16>(), parts[1].parse::<u16>()) else {
            return false;
        };
        let (nh, nm) = local_hour_min();
        (nh as u32) * 60 + (nm as u32) >= (th as u32) * 60 + (tm as u32)
    }

    pub fn mark_summary_shown(&mut self) {
        self.data.summary_shown_date = Some(self.data.today.date.clone());
        self.dirty = true;
        self.save();
    }
}

pub fn cpm_of(keys: u64, duration_ms: u64) -> u32 {
    if duration_ms == 0 {
        return 0;
    }
    ((keys as f64) / ((duration_ms as f64) / 60_000.0)).round() as u32
}

pub fn avg_cpm(day: &DayStats) -> u32 {
    cpm_of(day.typing_keys, day.typing_ms)
}

pub fn format_duration(sec: u64, lang: &str) -> String {
    let total_min = sec / 60;
    let h = total_min / 60;
    let m = total_min % 60;
    if lang == "en" {
        if h > 0 {
            format!("{h}h {m}m")
        } else {
            format!("{m}m")
        }
    } else if h > 0 {
        format!("{h} ч {m} мин")
    } else {
        format!("{m} мин")
    }
}
