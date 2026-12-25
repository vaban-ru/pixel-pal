//! Wall-clock smoke-break quota & pacing timer persisted atomically to `smoke_timer.json`.
//! Uses `chrono::Local` Unix timestamps so schedules survive restarts, sleep, and hibernation,
//! with a 04:00 local logical day rollover (matching `memory.rs`).

use chrono::{DateTime, Duration, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::storage;

const STORE_FILE: &str = "smoke_timer.json";
const MAX_HISTORY_DAYS: usize = 30;
const MIN_INTERVAL_SEC: i64 = 15 * 60;
const MAX_INTERVAL_SEC: i64 = 6 * 3600;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SmokeTimerData {
    pub day: String,
    pub smoked_today: u32,
    pub skipped_today: u32,
    pub total_skipped: u64,
    pub total_smoked: u64,
    pub next_due_ts: Option<i64>,
    pub last_smoked_ts: Option<i64>,
    /// Bounded to last 30 logical days: `YYYY-MM-DD -> (smoked, skipped)`.
    pub history: BTreeMap<String, (u32, u32)>,
}

/// Read-only snapshot exposed for Settings UI and Viral Wrapped cards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SmokeSnapshot {
    pub day: String,
    pub smoked_today: u32,
    pub skipped_today: u32,
    pub total_skipped: u64,
    pub total_smoked: u64,
    pub next_due_ts: Option<i64>,
    pub last_smoked_ts: Option<i64>,
    pub history: BTreeMap<String, (u32, u32)>,
}

impl From<&SmokeTimerData> for SmokeSnapshot {
    fn from(d: &SmokeTimerData) -> Self {
        Self {
            day: d.day.clone(),
            smoked_today: d.smoked_today,
            skipped_today: d.skipped_today,
            total_skipped: d.total_skipped,
            total_smoked: d.total_smoked,
            next_due_ts: d.next_due_ts,
            last_smoked_ts: d.last_smoked_ts,
            history: d.history.clone(),
        }
    }
}

static SHARED_SNAPSHOT: Mutex<Option<SmokeSnapshot>> = Mutex::new(None);

fn publish_snapshot(data: &SmokeTimerData) {
    if let Ok(mut guard) = SHARED_SNAPSHOT.lock() {
        *guard = Some(SmokeSnapshot::from(data));
    }
}

/// Returns the latest Smoke Timer snapshot for Settings UI or cards without hitting disk
/// once `SmokeTimer` is loaded, rolling over stale logical days in memory without writing disk.
pub fn current_smoke_snapshot() -> SmokeSnapshot {
    let today_key = active_date_key(Local::now());
    let cached = SHARED_SNAPSHOT.lock().ok().and_then(|g| g.clone());
    let mut snap = cached.unwrap_or_else(|| SmokeSnapshot::from(&SmokeTimer::load().data));
    if !snap.day.is_empty() && snap.day < today_key {
        if snap.smoked_today > 0 || snap.skipped_today > 0 {
            snap.history
                .insert(snap.day.clone(), (snap.smoked_today, snap.skipped_today));
            while snap.history.len() > MAX_HISTORY_DAYS {
                if let Some(oldest) = snap.history.keys().next().cloned() {
                    snap.history.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        snap.day = today_key;
        snap.smoked_today = 0;
        snap.skipped_today = 0;
        snap.last_smoked_ts = None;
        snap.next_due_ts = None;
    }
    snap
}

/// Logical date using 04:00 local rollover so late-night sessions do not reset quota at 00:01.
pub fn active_logical_date(now: DateTime<Local>) -> NaiveDate {
    now.date_naive() - Duration::days((now.hour() < 4) as i64)
}

pub fn active_date_key(now: DateTime<Local>) -> String {
    active_logical_date(now).format("%Y-%m-%d").to_string()
}

/// Formats a Unix timestamp as local `HH:MM`.
pub fn format_time_hhmm(ts: i64) -> String {
    if let Some(dt) = DateTime::from_timestamp(ts, 0) {
        let local = dt.with_timezone(&Local);
        return format!("{:02}:{:02}", local.hour(), local.minute());
    }
    "--:--".to_string()
}

/// Total waking span in seconds derived from `wake_hour..sleep_hour`.
/// Supports cross-midnight schedules (e.g. 16:00..06:00 = 14h); falls back to 16h when `wake == sleep`.
pub fn waking_span_sec(wake_hour: u8, sleep_hour: u8) -> i64 {
    let wh = wake_hour.min(23) as i64;
    let sh = sleep_hour.min(23) as i64;
    let hours = if wh == sh {
        16
    } else {
        (sh - wh).rem_euclid(24)
    };
    hours * 3600
}

/// Constant equal interval in seconds between smoke breaks for the configured waking span and daily limit.
pub fn equal_interval_sec(daily_limit: u32, wake_hour: u8, sleep_hour: u8) -> i64 {
    let limit = daily_limit.clamp(1, 60) as i64;
    (waking_span_sec(wake_hour, sleep_hour) / limit).clamp(MIN_INTERVAL_SEC, MAX_INTERVAL_SEC)
}

/// Computes the next allowed smoke timestamp using a constant equal interval from `now`.
/// Returns `None` once the daily quota is exhausted.
pub fn compute_next_due_ts(
    now: DateTime<Local>,
    smoked_today: u32,
    daily_limit: u32,
    wake_hour: u8,
    sleep_hour: u8,
) -> Option<i64> {
    let limit = daily_limit.clamp(1, 60);
    if smoked_today >= limit {
        return None;
    }
    Some(now.timestamp() + equal_interval_sec(limit, wake_hour, sleep_hour))
}

pub struct SmokeTimer {
    pub data: SmokeTimerData,
}

impl SmokeTimer {
    pub fn load() -> Self {
        let mut data: SmokeTimerData = if cfg!(test) {
            SmokeTimerData::default()
        } else {
            storage::read_local(STORE_FILE)
        };
        if data.day.is_empty() {
            data.day = active_date_key(Local::now());
        }
        publish_snapshot(&data);
        Self { data }
    }

    pub fn from_data(mut data: SmokeTimerData, now: DateTime<Local>) -> Self {
        if data.day.is_empty() {
            data.day = active_date_key(now);
        }
        Self { data }
    }

    pub fn save(&self) {
        publish_snapshot(&self.data);
        if !cfg!(test) {
            let _ = storage::write_local(STORE_FILE, &self.data);
        }
    }

    /// Saves unconditionally to `storage::data_dir()/smoke_timer.json` (used in persistence tests).
    pub fn save_to_disk(&self) -> Result<(), String> {
        publish_snapshot(&self.data);
        storage::write_local(STORE_FILE, &self.data)
    }

    pub fn snapshot(&self) -> SmokeSnapshot {
        SmokeSnapshot::from(&self.data)
    }

    /// Rolls the logical day at 04:00 local time, archiving yesterday into bounded 30-day history.
    pub fn roll_day_if_needed(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> bool {
        let key = active_date_key(now);
        if self.data.day >= key {
            return false;
        }
        if !self.data.day.is_empty() && (self.data.smoked_today > 0 || self.data.skipped_today > 0)
        {
            self.data
                .history
                .insert(self.data.day.clone(), (self.data.smoked_today, self.data.skipped_today));
            while self.data.history.len() > MAX_HISTORY_DAYS {
                if let Some(oldest) = self.data.history.keys().next().cloned() {
                    self.data.history.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        self.data.day = key;
        self.data.smoked_today = 0;
        self.data.skipped_today = 0;
        self.data.last_smoked_ts = None;
        self.data.next_due_ts = if enabled {
            compute_next_due_ts(now, 0, daily_limit, wake_hour, sleep_hour)
        } else {
            None
        };
        self.save();
        true
    }

    /// Ensures `next_due_ts` is scheduled when enabled and quota remains.
    pub fn ensure_scheduled(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) {
        self.roll_day_if_needed(now, enabled, daily_limit, wake_hour, sleep_hour);
        if !enabled {
            return;
        }
        let limit = daily_limit.clamp(1, 60);
        if self.data.smoked_today >= limit {
            if self.data.next_due_ts.is_some() {
                self.data.next_due_ts = None;
                self.save();
            }
            return;
        }
        let max_ahead = equal_interval_sec(limit, wake_hour, sleep_hour);
        let needs_schedule = match self.data.next_due_ts {
            None => true,
            Some(due) => due > now.timestamp().saturating_add(max_ahead),
        };
        if needs_schedule {
            self.data.next_due_ts =
                compute_next_due_ts(now, self.data.smoked_today, limit, wake_hour, sleep_hour);
            self.save();
        }
    }

    /// Recalculates `next_due_ts` after the user edits Smoke Timer settings.
    pub fn recalculate_for_settings(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) {
        self.roll_day_if_needed(now, enabled, daily_limit, wake_hour, sleep_hour);
        if !enabled {
            self.data.next_due_ts = None;
            self.save();
            return;
        }
        let limit = daily_limit.clamp(1, 60);
        if self.data.smoked_today >= limit {
            self.data.next_due_ts = None;
            self.save();
            return;
        }
        let now_ts = now.timestamp();
        let interval = equal_interval_sec(limit, wake_hour, sleep_hour);
        self.data.next_due_ts = Some(match self.data.last_smoked_ts {
            Some(last_ts)
                if last_ts <= now_ts && last_ts + interval > now_ts + MIN_INTERVAL_SEC =>
            {
                last_ts + interval
            }
            _ => now_ts + interval,
        });
        self.save();
    }

    /// Returns `true` when the timer is enabled, quota remains, and `now >= next_due_ts`.
    pub fn is_due(
        &mut self,
        now: DateTime<Local>,
        enabled: bool,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> bool {
        if !enabled {
            return false;
        }
        self.ensure_scheduled(now, enabled, daily_limit, wake_hour, sleep_hour);
        let limit = daily_limit.clamp(1, 60);
        if self.data.smoked_today >= limit {
            return false;
        }
        self.data
            .next_due_ts
            .is_some_and(|due| now.timestamp() >= due)
    }

    /// Records a smoke break (either scheduled `"smoke:done"` or off-schedule).
    /// Increments counts and stretches the remaining daily quota across remaining waking hours.
    pub fn record_smoked(
        &mut self,
        now: DateTime<Local>,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> SmokeSnapshot {
        self.roll_day_if_needed(now, true, daily_limit, wake_hour, sleep_hour);
        self.data.smoked_today = self.data.smoked_today.saturating_add(1);
        self.data.total_smoked = self.data.total_smoked.saturating_add(1);
        self.data.last_smoked_ts = Some(now.timestamp());
        self.data.next_due_ts =
            compute_next_due_ts(now, self.data.smoked_today, daily_limit, wake_hour, sleep_hour);
        self.save();
        self.snapshot()
    }

    /// Postpones the current smoke permission by `mins` minutes (`"smoke:delay:15"`).
    pub fn delay_minutes(
        &mut self,
        now: DateTime<Local>,
        mins: u32,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> SmokeSnapshot {
        self.roll_day_if_needed(now, true, daily_limit, wake_hour, sleep_hour);
        let limit = daily_limit.clamp(1, 60);
        if self.data.smoked_today >= limit {
            self.data.next_due_ts = None;
        } else {
            self.data.next_due_ts = Some(now.timestamp() + (mins.max(1) as i64) * 60);
        }
        self.save();
        self.snapshot()
    }

    /// Records a skipped smoke break (`"smoke:skip"`), celebrating willpower and pushing
    /// the next permission a full paced interval away.
    pub fn record_skipped(
        &mut self,
        now: DateTime<Local>,
        daily_limit: u32,
        wake_hour: u8,
        sleep_hour: u8,
    ) -> SmokeSnapshot {
        self.roll_day_if_needed(now, true, daily_limit, wake_hour, sleep_hour);
        self.data.skipped_today = self.data.skipped_today.saturating_add(1);
        self.data.total_skipped = self.data.total_skipped.saturating_add(1);
        self.data.next_due_ts =
            compute_next_due_ts(now, self.data.smoked_today, daily_limit, wake_hour, sleep_hour);
        self.save();
        self.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone};

    fn local_at(y: i32, m: u32, d: u32, hh: u32, mm: u32) -> DateTime<Local> {
        let naive = NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(hh, mm, 0)
            .unwrap();
        Local
            .from_local_datetime(&naive)
            .earliest()
            .or_else(|| Local.from_local_datetime(&naive).latest())
            .unwrap()
    }

    #[test]
    fn logical_day_rolls_over_at_04_00_local() {
        let late_night = local_at(2026, 5, 10, 3, 59);
        let after_roll = local_at(2026, 5, 10, 4, 0);
        assert_eq!(active_date_key(late_night), "2026-05-09");
        assert_eq!(active_date_key(after_roll), "2026-05-10");

        let mut timer = SmokeTimer::from_data(SmokeTimerData::default(), local_at(2026, 5, 9, 22, 0));
        timer.record_smoked(local_at(2026, 5, 9, 23, 0), 10, 9, 23);
        assert_eq!(timer.data.smoked_today, 1);

        // 02:30 next calendar morning is still the same logical day
        assert!(!timer.roll_day_if_needed(local_at(2026, 5, 10, 2, 30), true, 10, 9, 23));
        assert_eq!(timer.data.smoked_today, 1);

        // 04:05 rolls over, archives previous day, resets today's counters
        assert!(timer.roll_day_if_needed(local_at(2026, 5, 10, 4, 5), true, 10, 9, 23));
        assert_eq!(timer.data.day, "2026-05-10");
        assert_eq!(timer.data.smoked_today, 0);
        assert_eq!(timer.data.skipped_today, 0);
        assert_eq!(timer.data.history.get("2026-05-09"), Some(&(1, 0)));
    }

    #[test]
    fn equal_interval_calculation_and_quota_exhaustion() {
        // 09:00..23:00 = 14 hours = 50400s
        assert_eq!(waking_span_sec(9, 23), 14 * 3600);
        assert_eq!(equal_interval_sec(10, 9, 23), 84 * 60);
        assert_eq!(equal_interval_sec(15, 9, 23), 56 * 60);

        // Cross-midnight 16:00..06:00 = 14 hours = 50400s -> limit 10 = 84 min
        assert_eq!(waking_span_sec(16, 6), 14 * 3600);
        assert_eq!(equal_interval_sec(10, 16, 6), 84 * 60);

        // Degenerate wake == sleep -> 16h waking span
        assert_eq!(waking_span_sec(9, 9), 16 * 3600);
        assert_eq!(equal_interval_sec(8, 9, 9), 120 * 60);

        // Floor (15 min) and ceiling (6 hours) clamps
        assert_eq!(equal_interval_sec(60, 9, 23), MIN_INTERVAL_SEC);
        assert_eq!(equal_interval_sec(1, 9, 23), MAX_INTERVAL_SEC);

        // Constant interval regardless of time of day or remaining quota
        let t0 = local_at(2026, 5, 10, 9, 0);
        let t_late = local_at(2026, 5, 10, 23, 38);
        assert_eq!(compute_next_due_ts(t0, 0, 10, 9, 23).unwrap() - t0.timestamp(), 84 * 60);
        assert_eq!(compute_next_due_ts(t_late, 5, 10, 9, 23).unwrap() - t_late.timestamp(), 84 * 60);
        assert_eq!(compute_next_due_ts(t_late, 5, 15, 9, 23).unwrap() - t_late.timestamp(), 56 * 60);

        // Exhaust quota -> None
        assert_eq!(compute_next_due_ts(t0, 10, 10, 9, 23), None);
        assert_eq!(compute_next_due_ts(t0, 12, 10, 9, 23), None);
    }

    #[test]
    fn late_smoked_and_skipped_clicks_always_schedule_full_equal_interval() {
        let interval_15 = equal_interval_sec(15, 9, 23); // 56 min
        let interval_10 = equal_interval_sec(10, 9, 23); // 84 min

        // Bubble due at 11:00, user clicks "Покурил" 75 minutes late at 12:15
        let due_11 = local_at(2026, 5, 10, 11, 0);
        let mut timer = SmokeTimer::from_data(
            SmokeTimerData {
                day: active_date_key(due_11),
                smoked_today: 2,
                next_due_ts: Some(due_11.timestamp()),
                ..Default::default()
            },
            due_11,
        );
        let click_late = local_at(2026, 5, 10, 12, 15);
        assert!(timer.is_due(click_late, true, 15, 9, 23));
        let snap = timer.record_smoked(click_late, 15, 9, 23);
        assert_eq!(snap.smoked_today, 3);
        assert_eq!(snap.next_due_ts, Some(click_late.timestamp() + interval_15));

        // Clicking "Покурил" past sleep_hour (23:38 with sleep_hour=23) still schedules full 56m!
        let past_sleep = local_at(2026, 5, 10, 23, 38);
        let snap_past = timer.record_smoked(past_sleep, 15, 9, 23);
        assert_eq!(snap_past.next_due_ts, Some(past_sleep.timestamp() + interval_15));

        // Clicking "Пропустил!" 50 minutes late at 11:50 schedules full 84m (limit 10)
        let mut timer_skip = SmokeTimer::from_data(
            SmokeTimerData {
                day: active_date_key(due_11),
                smoked_today: 1,
                next_due_ts: Some(due_11.timestamp()),
                ..Default::default()
            },
            due_11,
        );
        let skip_late = local_at(2026, 5, 10, 11, 50);
        let snap_s1 = timer_skip.record_skipped(skip_late, 10, 9, 23);
        assert_eq!(snap_s1.skipped_today, 1);
        assert_eq!(snap_s1.next_due_ts, Some(skip_late.timestamp() + interval_10));

        // Clicking "Пропустил!" past sleep_hour at 23:38 still schedules full 84m!
        let snap_s2 = timer_skip.record_skipped(past_sleep, 10, 9, 23);
        assert_eq!(snap_s2.skipped_today, 2);
        assert_eq!(snap_s2.next_due_ts, Some(past_sleep.timestamp() + interval_10));
    }

    #[test]
    fn off_schedule_delay_and_settings_recalc_respect_equal_intervals() {
        let interval = equal_interval_sec(10, 9, 23); // 84 min
        let t0 = local_at(2026, 5, 10, 10, 0);
        let mut timer = SmokeTimer::from_data(SmokeTimerData::default(), t0);

        // Off-schedule smoke at 10:00 -> next due is 11:24
        let s1 = timer.record_smoked(t0, 10, 9, 23);
        assert_eq!(s1.next_due_ts, Some(t0.timestamp() + interval));

        // Tweaking settings 5 minutes later (10:05) to limit 15 (56m) keeps last_smoked + 56m (10:56, > 15m away)
        let t_edit = local_at(2026, 5, 10, 10, 5);
        timer.recalculate_for_settings(t_edit, true, 15, 9, 23);
        assert_eq!(
            timer.data.next_due_ts,
            Some(t0.timestamp() + equal_interval_sec(15, 9, 23))
        );

        // Tweaking settings 50 minutes later (10:50) to limit 15 (56m -> only 6m left < 15m floor):
        // schedules a full equal interval from now instead of firing in 6 minutes!
        let t_edit_late = local_at(2026, 5, 10, 10, 50);
        timer.recalculate_for_settings(t_edit_late, true, 15, 9, 23);
        assert_eq!(
            timer.data.next_due_ts,
            Some(t_edit_late.timestamp() + equal_interval_sec(15, 9, 23))
        );

        // +15m delay followed by "Покурил" restores full equal interval from click time
        let t_due = local_at(2026, 5, 10, 12, 0);
        let s_delay = timer.delay_minutes(t_due, 15, 10, 9, 23);
        assert_eq!(s_delay.next_due_ts, Some(t_due.timestamp() + 15 * 60));
        let t_after_delay = local_at(2026, 5, 10, 12, 20);
        let s_done = timer.record_smoked(t_after_delay, 10, 9, 23);
        assert_eq!(s_done.next_due_ts, Some(t_after_delay.timestamp() + interval));
    }

    #[test]
    fn done_delay_skip_off_schedule_and_persistence_round_trip() {
        let t0 = local_at(2026, 5, 10, 12, 0);
        let mut timer = SmokeTimer::from_data(SmokeTimerData::default(), t0);
        timer.ensure_scheduled(t0, true, 5, 9, 23);
        let first_due = timer.data.next_due_ts.unwrap();
        assert!(!timer.is_due(t0, true, 5, 9, 23));

        // Advance past due time
        let at_due = DateTime::from_timestamp(first_due + 1, 0)
            .unwrap()
            .with_timezone(&Local);
        assert!(timer.is_due(at_due, true, 5, 9, 23));

        // Delay +15m
        let snap_delay = timer.delay_minutes(at_due, 15, 5, 9, 23);
        assert_eq!(snap_delay.next_due_ts, Some(at_due.timestamp() + 900));
        assert!(!timer.is_due(at_due, true, 5, 9, 23));

        // Skip!
        let snap_skip = timer.record_skipped(at_due, 5, 9, 23);
        assert_eq!(snap_skip.skipped_today, 1);
        assert_eq!(snap_skip.total_skipped, 1);
        assert_eq!(snap_skip.smoked_today, 0);
        assert!(snap_skip.next_due_ts.unwrap() > at_due.timestamp());

        // Done / Smoked
        let snap_done = timer.record_smoked(at_due, 5, 9, 23);
        assert_eq!(snap_done.smoked_today, 1);
        assert_eq!(snap_done.total_smoked, 1);
        assert_eq!(snap_done.last_smoked_ts, Some(at_due.timestamp()));

        // Persistence round-trip via isolated test data_dir
        timer.save_to_disk().expect("save smoke_timer.json");
        let reloaded: SmokeTimerData = storage::read_local(STORE_FILE);
        assert_eq!(reloaded, timer.data);
    }

    #[test]
    fn history_is_bounded_to_30_days() {
        let start_date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let mut timer = SmokeTimer::from_data(
            SmokeTimerData::default(),
            local_at(2026, 1, 1, 12, 0),
        );
        for offset in 0..40 {
            let d = start_date + Duration::days(offset);
            let dt = local_at(d.year(), d.month(), d.day(), 12, 0);
            timer.record_smoked(dt, 10, 9, 23);
        }
        // Roll one more day so the 40th day is archived too
        let end = start_date + Duration::days(40);
        timer.roll_day_if_needed(local_at(end.year(), end.month(), end.day(), 12, 0), true, 10, 9, 23);
        assert_eq!(timer.data.history.len(), MAX_HISTORY_DAYS);
        assert!(!timer.data.history.contains_key("2026-01-01"));
    }

    #[test]
    fn cold_current_smoke_snapshot_does_not_deadlock() {
        {
            let mut guard = SHARED_SNAPSHOT.lock().unwrap();
            *guard = None;
        }
        let snap = current_smoke_snapshot();
        assert!(!snap.day.is_empty(), "cold snapshot must populate logical day without deadlocking");
    }

    #[test]
    fn backward_clock_jump_preserves_history_and_reschedules_far_future_due() {
        let after_roll = local_at(2026, 5, 10, 4, 30);
        let interval = equal_interval_sec(10, 9, 23); // 84 min
        let mut timer = SmokeTimer::from_data(SmokeTimerData::default(), after_roll);
        timer.record_smoked(after_roll, 10, 9, 23);
        timer.record_smoked(after_roll, 10, 9, 23);
        assert_eq!(timer.data.day, "2026-05-10");
        assert_eq!(timer.data.smoked_today, 2);
        let orig_due = timer.data.next_due_ts.unwrap();
        assert_eq!(orig_due, after_roll.timestamp() + interval);

        // Clock jumps backward across the 04:00 rollover boundary (logical day 2026-05-09).
        let jumped_back = local_at(2026, 5, 10, 2, 30);
        assert_eq!(active_date_key(jumped_back), "2026-05-09");
        assert!(
            !timer.roll_day_if_needed(jumped_back, true, 10, 9, 23),
            "backward clock jump must not roll logical day backward"
        );
        assert_eq!(timer.data.day, "2026-05-10");
        assert_eq!(timer.data.smoked_today, 2);
        assert!(timer.data.history.is_empty(), "backward jump must not archive/reset today");

        // ensure_scheduled must clamp/reschedule next_due_ts that is now > equal_interval ahead.
        timer.ensure_scheduled(jumped_back, true, 10, 9, 23);
        assert_eq!(
            timer.data.next_due_ts,
            Some(jumped_back.timestamp() + interval),
            "far-future next_due_ts after backward clock jump must be rescheduled"
        );
    }

    #[test]
    fn delay_minutes_clears_next_due_when_daily_quota_exhausted() {
        let t0 = local_at(2026, 5, 10, 12, 0);
        let mut timer = SmokeTimer::from_data(
            SmokeTimerData {
                day: active_date_key(t0),
                smoked_today: 5,
                next_due_ts: Some(t0.timestamp()),
                ..Default::default()
            },
            t0,
        );
        let snap = timer.delay_minutes(t0, 15, 5, 9, 23);
        assert_eq!(
            snap.next_due_ts, None,
            "delay_minutes must not schedule a phantom due time once daily quota is exhausted"
        );
        assert_eq!(timer.data.next_due_ts, None);
    }
}
