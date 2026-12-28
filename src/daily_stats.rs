use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use chrono::{Datelike, Timelike};

use crate::storage;

pub const ACTIVE_IDLE_LIMIT_SEC: u64 = 60;
const REST_IDLE_CAP_SEC: u64 = 60 * 60;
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
    let t = chrono::Local::now();
    format!("{:04}-{:02}-{:02}", t.year(), t.month(), t.day())
}

pub fn local_hour_min() -> (u16, u16) {
    let t = chrono::Local::now();
    (t.hour() as u16, t.minute() as u16)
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
        Self::from_data(storage::load_daily_stats_raw()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    fn from_data(mut data: DailyStatsData) -> Self {
        if data.today.date.is_empty() {
            data.today = empty_day(local_date_key());
        }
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
        }
        self.data.today = empty_day(key);
        self.dirty = true;
    }

    pub fn record_tick(&mut self, idle_sec: u64, explicit_away: bool) {
        self.roll_day_if_needed();
        let changed = if idle_sec < ACTIVE_IDLE_LIMIT_SEC {
            self.data.today.work_sec += 1;
            true
        } else if idle_sec < REST_IDLE_CAP_SEC && (self.data.today.work_sec > 0 || explicit_away) {
            self.data.today.rest_sec += 1;
            true
        } else {
            false
        };
        if changed {
            self.dirty = true;
            self.ticks_since_save += 1;
            if self.ticks_since_save >= SAVE_EVERY_TICKS {
                self.save();
            }
        }
    }

    pub fn record_break(&mut self) {
        self.roll_day_if_needed();
        self.data.today.breaks += 1;
        self.dirty = true;
        self.save();
    }

    pub fn record_typing_session(&mut self, keys: u32, duration_ms: u64) -> Option<(u32, bool)> {
        self.roll_day_if_needed();
        // N presses span N - 1 intervals from the first press to the last.
        let cpm = cpm_of(keys.saturating_sub(1) as u64, duration_ms);
        if cpm == 0 || cpm > 1500 {
            return None;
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
        self.data.top_typing.sort_by_key(|a| std::cmp::Reverse(a.cpm));
        self.data.top_typing.truncate(TOP_TYPING);
        self.dirty = true;
        self.save();
        Some((cpm, prev_best > 0 && cpm > prev_best))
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
    cpm_of(day.typing_keys.saturating_sub(day.typing_sessions as u64), day.typing_ms)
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

/// Formats "YYYY-MM-DD" into short locale weekday + day + short month (matching JS toLocaleDateString).
pub fn format_day_label(date_key: &str, lang: &str) -> String {
    let parts: Vec<u32> = date_key.split('-').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 3 {
        return date_key.to_string();
    }
    let (y, m, d) = (parts[0] as i64, parts[1] as i64, parts[2] as i64);
    // Sakamoto's algorithm: 0=Sun..6=Sat
    let t = [0i64, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let dow = (yy + yy / 4 - yy / 100 + yy / 400 + t[(m.clamp(1, 12) - 1) as usize] + d).rem_euclid(7) as usize;
    let mi = (m.clamp(1, 12) - 1) as usize;
    if lang == "en" {
        const WDS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MOS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{}, {} {}", WDS[dow], MOS[mi], d)
    } else {
        const WDS: [&str; 7] = ["вс", "пн", "вт", "ср", "чт", "пт", "сб"];
        const MOS: [&str; 12] = ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."];
        format!("{}, {} {}", WDS[dow], d, MOS[mi])
    }
}

/// Formats Unix epoch milliseconds into local short date + HH:MM (matching JS toLocaleString).
pub fn format_epoch_ms_short(epoch_ms: u64, lang: &str) -> String {
    if let Some(st) = i64::try_from(epoch_ms).ok().and_then(chrono::DateTime::from_timestamp_millis) {
        let st = st.with_timezone(&chrono::Local);
        let mi = (st.month().clamp(1, 12) - 1) as usize;
        if lang == "en" {
            const MOS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            return format!("{} {}, {:02}:{:02}", MOS[mi], st.day(), st.hour(), st.minute());
        } else {
            const MOS: [&str; 12] = ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."];
            return format!("{} {}, {:02}:{:02}", st.day(), MOS[mi], st.hour(), st.minute());
        }
    }
    "—".to_string()
}

#[test]
fn past_days_survive_rollover_and_reload() {
    let mut store = DailyStatsStore::from_data(Default::default());
    let today = chrono::Local::now().date_naive();
    for ago in (1..=800).rev() {
        store.data.today = empty_day((today - chrono::Duration::days(ago)).to_string());
        store.data.today.work_sec = 120;
        store.roll_day_if_needed();
    }
    let raw = serde_json::to_string(&store.data).unwrap();
    let reloaded = DailyStatsStore::from_data(serde_json::from_str(&raw).unwrap());
    assert_eq!(reloaded.data.history.len(), 800);
    assert_eq!(reloaded.data.history[799].date, (today - chrono::Duration::days(800)).to_string());
    assert_eq!(reloaded.data.history.iter().map(|d| d.work_sec).sum::<u64>(), 96000);
}

#[test]
fn typing_average_uses_intervals_and_invalid_records_are_rejected() {
    let day = DayStats {
        typing_keys: 102,
        typing_sessions: 2,
        typing_ms: 20_000,
        ..Default::default()
    };
    assert_eq!(avg_cpm(&day), 300);
    let mut store = DailyStatsStore::from_data(DailyStatsData::default());
    assert_eq!(store.record_typing_session(300, 10_000), None);
    assert_eq!(store.data.today.typing_sessions, 0);
    assert!(store.data.top_typing.is_empty());
}

#[test]
fn rest_skips_pre_work_idle_and_respects_one_hour_cap() {
    let mut store = DailyStatsStore::from_data(DailyStatsData::default());

    // Overnight / pre-work idle must not accumulate rest before any work today.
    store.record_tick(ACTIVE_IDLE_LIMIT_SEC, false);
    store.record_tick(600, false);
    assert_eq!(store.data.today.work_sec, 0);
    assert_eq!(store.data.today.rest_sec, 0);

    // Explicit manual away break counts rest even before work.
    store.record_tick(ACTIVE_IDLE_LIMIT_SEC, true);
    assert_eq!(store.data.today.rest_sec, 1);

    // After working, idle within 1h cap counts as rest; beyond 1h stops.
    store.record_tick(0, false);
    assert_eq!(store.data.today.work_sec, 1);
    store.record_tick(ACTIVE_IDLE_LIMIT_SEC, false);
    store.record_tick(REST_IDLE_CAP_SEC - 1, false);
    assert_eq!(store.data.today.rest_sec, 3);
    store.record_tick(REST_IDLE_CAP_SEC, false);
    store.record_tick(REST_IDLE_CAP_SEC + 600, false);
    assert_eq!(store.data.today.rest_sec, 3);
}
