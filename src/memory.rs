//! Personal observations. Never serialize ActivityPayload, titles or raw input.
use crate::{
    activity::ActivityPayload,
    i18n::{self, tr, Lang},
    storage,
};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::BTreeMap};
type Map<T> = BTreeMap<String, T>;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub consent: Option<bool>,
    pub apps: bool,
    pub music: bool,
    pub routine: bool,
    pub frequency: u8,
    pub excluded: String,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            consent: None,
            apps: true,
            music: true,
            routine: true,
            frequency: 1,
            excluded: String::new(),
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Day {
    start: Option<u32>,
    end: u32,
    work: u32,
    breaks: u32,
    session: u32,
    cpm: u32,
    apps: Map<u32>,
    tracks: Map<u32>,
    artists: Map<u32>,
    activities: Map<u32>,
    hours: Map<u32>,
    transitions: Map<u32>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    since: Option<NaiveDate>,
    seconds: u64,
    last: i64,
    days: BTreeMap<NaiveDate, Day>,
    milestones: Map<NaiveDate>,
    cutoffs: Map<NaiveDate>,
    said: Map<i64>,
    last_line: i64,
    count: u8,
    line_day: Option<NaiveDate>,
    #[serde(skip)]
    live: Live,
}
#[derive(Default)]
struct Live {
    song: String,
    position: i64,
    played: u32,
    app: String,
    session: u32,
    dirty: bool,
    saved: i64,
    pending: Option<(u8, usize, String, i64)>,
    next_check: i64,
    activity: String,
    run: u32,
    previous: String,
}
thread_local! {pub static STORE:RefCell<Memory>=RefCell::new(if cfg!(test){Memory::default()}else{storage::read_local("memory.json")});}
pub struct Fact {
    pub key: String,
    pub label: String,
    pub why: String,
    kind: usize,
    value: String,
}
fn weekend(d: NaiveDate) -> bool {
    d.weekday().number_from_monday() > 5
}
fn clock(t: u32) -> String {
    format!("{:02}:{:02}", t / 60 % 24, t % 60)
}
fn median(mut a: Vec<u32>) -> Option<u32> {
    a.sort_unstable();
    let n = a.len();
    (n >= 3).then(|| (a[n / 2] + a[(n - 1) / 2]) / 2)
}

fn is_noise_app(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    let stem = low.trim_end_matches(".exe");
    stem.is_empty()
        || stem == "pixel-pal"
        || stem == "pixel_pal"
        || stem == "pixel pal"
        || stem.starts_with("pixel_pal-")
        || matches!(
            stem,
            "shellexperiencehost"
                | "searchhost"
                | "applicationframehost"
                | "pickerhost"
                | "shellhost"
                | "startmenuexperiencehost"
                | "lockapp"
                | "textinputhost"
                | "screenclippinghost"
                | "dwm"
                | "csrss"
                | "notificationcenter"
                | "usernotificationcenter"
                | "controlcenter"
                | "dock"
                | "loginwindow"
                | "spotlight"
                | "universalcontrol"
                | "windowmanager"
        )
}

fn is_video_filename(title: &str) -> bool {
    let low = title.trim().to_ascii_lowercase();
    [".mp4", ".mkv", ".avi", ".mov", ".webm", ".wmv", ".flv"]
        .iter()
        .any(|ext| low.ends_with(ext))
}

pub struct LearningStatus {
    pub collected_line: String,
    pub pending_hints: Vec<String>,
}
pub fn active_date(t: DateTime<Local>) -> NaiveDate {
    t.date_naive() - Duration::days((t.hour() < 4) as i64)
}
fn category(k: &str, l: Lang) -> &str {
    match k {
        "coding" | "vibecoding" => tr(l, "программирование", "coding"),
        "gaming" => tr(l, "игры", "games"),
        "watching" => tr(l, "видео", "video"),
        "music" => tr(l, "музыка", "music"),
        "reading" => tr(l, "чтение", "reading"),
        "chatting" => tr(l, "общение", "chat"),
        "typing" => tr(l, "набор текста", "typing"),
        "breaks" => tr(l, "перерывы", "breaks"),
        _ => k,
    }
}
impl Memory {
    pub fn save(&mut self) {
        if self.live.dirty && (cfg!(test) || storage::write_local("memory.json", self).is_ok()) {
            self.live.dirty = false;
            self.live.saved = Local::now().timestamp()
        }
    }
    pub fn clear(&mut self) {
        *self = Default::default();
        self.live.dirty = true;
        self.save()
    }
    pub fn forget(&mut self, key: &str) {
        let today = active_date(Local::now());
        for day in self.days.values_mut() {
            if let Some(app) = key.strip_prefix("app:") {
                day.apps.remove(app);
            }
            if let Some(song) = key.strip_prefix("track:") {
                day.tracks.remove(song);
            }
            if let Some(artist) = key.strip_prefix("artist:") {
                day.artists.remove(artist);
            }
        }
        if let Some(event) = key.strip_prefix("event:") {
            self.milestones.remove(event);
        } else if !key.starts_with("app:") && !key.starts_with("track:") && !key.starts_with("artist:") {
            self.cutoffs.insert(key.into(), today);
        }
        self.live.pending = None;
        self.live.dirty = true;
        self.save()
    }
    fn valid(&self, k: &str, d: NaiveDate) -> bool {
        self.cutoffs.get(k).is_none_or(|c| d > *c)
    }
    fn offer(&mut self, priority: u8, kind: usize, v: String, now: i64) {
        if self
            .live
            .pending
            .as_ref()
            .is_none_or(|p| p.0 < priority || p.3 < now)
        {
            self.live.pending = Some((priority, kind, v, now + 90))
        }
    }
    fn milestone(&mut self, key: String, d: NaiveDate, kind: usize, v: u64, now: i64) {
        self.milestones.insert(key, d);
        self.offer(5, kind, v.to_string(), now);
    }
    pub fn observe(&mut self, o: &Options, a: &ActivityPayload, active: bool, t: DateTime<Local>) {
        if o.consent != Some(true) {
            if self.live.dirty {
                self.save()
            }
            if !self.live.dirty {
                self.live = Live::default()
            }
            return;
        }
        let now = t.timestamp();
        let date = active_date(t);
        if self.since.is_none() {
            self.live.dirty = true
        }
        let since = *self.since.get_or_insert(date);
        let minute = (t.hour() + 20) % 24 * 60 + 240 + t.minute();
        let excluded = o.excluded.split(',').any(|s| {
            !s.trim().is_empty()
                && s.trim()
                    .trim_end_matches(".exe")
                    .eq_ignore_ascii_case(&a.app_name)
        });
        let fresh = self.last == 0
            || DateTime::from_timestamp(self.last, 0)
                .is_none_or(|t| active_date(t.with_timezone(&Local)) != date);
        if active {
            if self.last > 0 && now - self.last >= 72 * 3600 {
                self.offer(4, 2, ((now - self.last) / 86400).to_string(), now)
            }
            if fresh {
                let age = (date - since).num_days();
                if [7, 30, 50, 100, 180, 365].contains(&age)
                    || (age > 365 && date.month() == since.month() && date.day() == since.day())
                {
                    self.milestone(format!("days:{age}"), date, 0, age as u64, now)
                }
            }
            if o.routine && self.days.get(&date).is_none_or(|d| d.start.is_none()) {
                let k = if weekend(date) { "start1" } else { "start0" };
                if let Some(m) = median(
                    self.days
                        .range(date - Duration::days(90)..date)
                        .filter(|(d, _)| weekend(**d) == weekend(date) && self.valid(k, **d))
                        .filter_map(|(_, day)| day.start)
                        .collect(),
                ) {
                    if minute.abs_diff(m) >= 90 {
                        self.offer(3, if minute < m { 3 } else { 4 }, clock(m), now)
                    }
                }
            }
            if now - self.last > 60 || fresh {
                self.live.session = 0;
                self.live.previous.clear();
                self.live.activity.clear()
            }
            self.last = now;
            self.seconds += 1;
            if self.seconds.is_multiple_of(3600) {
                let h = self.seconds / 3600;
                if [100, 250, 500].contains(&h) || h.is_multiple_of(1000) {
                    self.milestone(format!("hours:{h}"), date, 1, h, now)
                }
            }
            if o.apps
                && !excluded
                && !a.app_name.is_empty()
                && !is_noise_app(&a.app_name)
                && (a.app_name != self.live.app || fresh)
            {
                let mut past = self
                    .days
                    .iter()
                    .rev()
                    .filter(|(_, day)| day.apps.contains_key(&a.app_name));
                if let Some((&last, _)) = past.next() {
                    if (date - last).num_days() >= 14
                        && past
                            .take_while(|(d, _)| (last - **d).num_days() < 30)
                            .take(4)
                            .count()
                            == 4
                    {
                        self.offer(3, 5, a.app_name.clone(), now)
                    }
                }
                self.live.app = a.app_name.clone();
            }
            let day = self.days.entry(date).or_default();
            if o.apps && !excluded && !a.app_name.is_empty() && !is_noise_app(&a.app_name) {
                *day.apps.entry(a.app_name.clone()).or_default() += 1;
            }
            if o.routine {
                day.start.get_or_insert(minute);
                day.end = minute;
                day.work += 1;
                self.live.session += 1;
                day.session = day.session.max(self.live.session);
                let k = match a.activity.as_str() {
                    "vibecoding" => "coding",
                    s => s,
                };
                if !excluded && !matches!(k, "idle" | "cleaning") && (k != "music" || a.media_playing) {
                    *day.activities.entry(k.into()).or_default() += 1;
                    *day.hours.entry(format!("{k}:{}", t.hour())).or_default() += 1;
                    if self.live.activity != k {
                        self.live.run = 0;
                        self.live.activity = k.into()
                    }
                    self.live.run += 1;
                    if self.live.run == 60 && self.live.previous != k {
                        if !self.live.previous.is_empty() {
                            *day.transitions
                                .entry(format!("{}/{}", self.live.previous, k))
                                .or_default() += 1
                        }
                        self.live.previous = k.into();
                    }
                }
            }
            self.live.dirty = true;
        } else {
            self.live.session = 0;
            self.live.previous.clear();
            self.live.activity.clear()
        }
        let media_excluded = o.excluded.split(',').filter(|s| !s.trim().is_empty()).any(|s| {
            a.media_source
                .to_lowercase()
                .contains(s.trim().to_lowercase().trim_end_matches(".exe"))
        });
        if o.music
            && !excluded
            && !media_excluded
            && a.media_playing
            && a.is_music
            && !a.is_watching
            && !a.media_title.trim().is_empty()
            && !is_video_filename(&a.media_title)
        {
            let song = if a.media_artist.is_empty() {
                a.media_title.clone()
            } else {
                format!("{} — {}", a.media_artist, a.media_title)
            };
            if song != self.live.song || (self.live.position >= 25 && a.media_position < 5) {
                self.live.song = song.clone();
                self.live.played = 0
            }
            self.live.position = a.media_position;
            self.live.played += 1;
            if self.live.played == 30 {
                let day = self.days.entry(date).or_default();
                if !a.media_artist.is_empty() {
                    *day.artists.entry(a.media_artist.clone()).or_default() += 1;
                }
                let count = day.tracks.entry(song.clone()).or_default();
                *count += 1;
                if *count == 3 {
                    self.offer(3, 6, song, now)
                }
                self.live.dirty = true;
            }
        } else if !o.music || !a.has_media_session || media_excluded {
            self.live.song.clear();
            self.live.played = 0
        }
        #[cfg(not(test))]
        if now - self.live.saved >= 60 {
            self.save()
        }
    }
    pub fn record(&mut self, o: &Options, cpm: Option<u32>) {
        if o.consent == Some(true) && o.routine {
            let d = active_date(Local::now());
            let day = self.days.entry(d).or_default();
            if let Some(c) = cpm {
                day.cpm = day.cpm.max(c)
            } else {
                day.breaks += 1
            }
            self.live.dirty = true;
        }
    }
    pub fn summary(&self, l: Lang) -> String {
        self.since
            .map(|s| {
                format!(
                    "{} {}   ·   {} {}   ·   {} {}",
                    tr(l, "Вместе с", "Since"),
                    s,
                    (active_date(Local::now()) - s).num_days().max(0),
                    tr(l, "дн.", "days"),
                    self.seconds / 3600,
                    tr(l, "ч", "h")
                )
            })
            .unwrap_or_default()
    }
    pub fn facts(&self, o: &Options, l: Lang, date: NaiveDate) -> Vec<Fact> {
        let mut out = vec![];
        let mut push = |key: String, label: String, why: String, kind: usize, value: String| {
            out.push(Fact {
                key,
                label,
                why,
                kind,
                value,
            })
        };
        let recent = || self.days.range(date - Duration::days(29)..=date);
        for (prefix, name, kind, enabled) in [
            ("app", tr(l, "Любимая программа", "Favorite app"), 7, o.apps),
            ("track", tr(l, "Любимый трек", "Favorite song"), 8, o.music),
            ("artist", tr(l, "Исполнитель", "Artist"), 9, o.music),
        ] {
            if !enabled {
                continue;
            }
            let mut grouped: Map<(u32, u32)> = Map::new();
            for (_, day) in recent() {
                for (key, n) in match prefix {
                    "app" => &day.apps,
                    "track" => &day.tracks,
                    _ => &day.artists,
                } {
                    let pair = grouped.entry(key.clone()).or_default();
                    pair.0 += *n;
                    pair.1 += 1;
                }
            }
            let mut rows: Vec<_> = grouped.into_iter().collect();
            rows.sort_by_key(|r| std::cmp::Reverse(r.1 .0));
            let mut shown = 0usize;
            for (v, (n, days)) in rows {
                if shown >= 8 {
                    break;
                }
                let why = if prefix == "app" {
                    if is_noise_app(&v)
                        || (n < 3600 && (days < 2 || n < 1800))
                        || o.excluded
                            .split(',')
                            .any(|s| s.trim().trim_end_matches(".exe").eq_ignore_ascii_case(&v))
                    {
                        continue;
                    }
                    format!(
                        "{:.1} {} · {days} {}",
                        n as f32 / 3600.,
                        tr(l, "ч", "h"),
                        tr(l, "дн. за 30 дней", "days in 30")
                    )
                } else {
                    if n < 3 {
                        continue;
                    }
                    format!("{n} {}", tr(l, "прослушиваний за 30 дней", "plays in 30 days"))
                };
                shown += 1;
                push(format!("{prefix}:{v}"), format!("{name} · {v}"), why, kind, v)
            }
        }
        if o.routine {
            let mut starts = [None, None];
            for w in [false, true] {
                let which = if w {
                    tr(l, "Выходные", "Weekends")
                } else {
                    tr(l, "Будни", "Weekdays")
                };
                for (base, txt, kind) in [
                    ("start", tr(l, "начало", "start"), 10),
                    ("end", tr(l, "конец", "finish"), 11),
                ] {
                    let key = format!("{base}{}", w as u8);
                    let values: Vec<_> = self
                        .days
                        .range(date - Duration::days(90)..date)
                        .filter(|(d, _)| weekend(**d) == w && self.valid(&key, **d))
                        .filter_map(|(_, day)| day.start.map(|s| if base == "start" { s } else { day.end }))
                        .collect();
                    let n = values.len();
                    if let Some(m) = median(values) {
                        if base == "start" {
                            starts[w as usize] = Some(m)
                        }
                        let v = format!("{which} · {txt} {}", clock(m));
                        push(
                            key,
                            v.clone(),
                            format!(
                                "{} {n} {}",
                                tr(l, "Медиана за", "Median of"),
                                tr(l, "дн.", "days")
                            ),
                            kind,
                            v,
                        )
                    }
                }
                let comparable: Vec<_> = self
                    .days
                    .range(date - Duration::days(90)..date)
                    .rev()
                    .filter(|(d, day)| weekend(**d) == w && day.start.is_some())
                    .take(6)
                    .collect();
                let comp_len = comparable.len();
                if comp_len >= 4 {
                    let mut counts: Map<usize> = Map::new();
                    for (d, day) in comparable {
                        for (k, n) in day.hours.iter().chain(day.transitions.iter()) {
                            let key = format!("habit{}:{k}", w as u8);
                            if (*n >= 60 || k.contains('/')) && self.valid(&key, *d) {
                                *counts.entry(k.clone()).or_default() += 1
                            }
                        }
                    }
                    for (k, n) in counts {
                        if n * 3 < comp_len * 2 {
                            continue;
                        }
                        let (kind, v) = if let Some((a, b)) = k.split_once('/') {
                            (12, format!("{which} · {} → {}", category(a, l), category(b, l)))
                        } else if let Some((a, h)) = k.split_once(':') {
                            (13, format!("{which} · {h}:00 · {}", category(a, l)))
                        } else {
                            continue;
                        };
                        push(
                            format!("habit{}:{k}", w as u8),
                            v.clone(),
                            format!(
                                "{n} {} {comp_len} {}",
                                tr(l, "из", "of"),
                                tr(l, "дней", "days")
                            ),
                            kind,
                            v,
                        )
                    }
                }
            }
            if let [Some(a), Some(b)] = starts {
                if b >= a + 60 && self.valid("later", date - Duration::days(90)) {
                    let v = tr(l, "По выходным начинаем позже", "We start later on weekends").to_owned();
                    push(
                        "later".into(),
                        v.clone(),
                        format!("{} → {}", clock(a), clock(b)),
                        10,
                        v,
                    )
                }
            }
            let monday = date - Duration::days(date.weekday().num_days_from_monday() as i64);
            for k in [
                "coding", "gaming", "music", "watching", "reading", "chatting", "breaks",
            ] {
                let key = format!("trend:{k}");
                if self.since.is_none_or(|s| s > monday - Duration::days(14))
                    || !self.valid(&key, monday - Duration::days(14))
                {
                    continue;
                }
                let mut sums = [0u32; 2];
                for (d, day) in self.days.range(monday - Duration::days(14)..monday) {
                    let age = (monday - *d).num_days();
                    if (1..=14).contains(&age) {
                        sums[((age - 1) / 7) as usize] += if k == "breaks" {
                            day.breaks
                        } else {
                            *day.activities.get(k).unwrap_or(&0)
                        }
                    }
                }
                let [new, old] = sums;
                if old == 0 || new.abs_diff(old) * 10 <= old * 3 {
                    continue;
                }
                let v = format!(
                    "{} {:+.0}%",
                    category(k, l),
                    100. * (new as f64 / old as f64 - 1.)
                );
                push(
                    key,
                    v.clone(),
                    format!(
                        "{} · {old} → {new} {}",
                        tr(l, "Две полные недели", "Two full weeks"),
                        if k == "breaks" {
                            ""
                        } else {
                            tr(l, "сек.", "sec")
                        }
                    ),
                    14,
                    v,
                )
            }
            for (k, label, kind) in [
                ("work", tr(l, "Самый активный день", "Most active day"), 15),
                ("session", tr(l, "Длиннейшая сессия", "Longest session"), 16),
                ("cpm", tr(l, "Рекорд печати", "Typing record"), 17),
            ] {
                if let Some((n, d)) = self
                    .days
                    .iter()
                    .filter(|(d, _)| self.valid(k, **d))
                    .map(|(d, day)| {
                        (
                            match k {
                                "work" => day.work,
                                "session" => day.session,
                                _ => day.cpm,
                            },
                            d,
                        )
                    })
                    .max()
                {
                    if n >= if k == "cpm" { 1 } else { 60 } {
                        let v = if k == "cpm" {
                            format!("{n} {}", tr(l, "зн/мин", "CPM"))
                        } else {
                            format!("{} {}", n / 60, tr(l, "мин", "min"))
                        };
                        push(k.into(), format!("{label} · {v}"), d.to_string(), kind, v)
                    }
                }
            }
            let nights = recent()
                .filter(|(d, day)| self.valid("night", **d) && day.end >= 1440)
                .count();
            if nights >= 3 {
                push(
                    "night".into(),
                    tr(l, "Часто за ПК после полуночи", "Often active after midnight").into(),
                    format!("{nights} / 30"),
                    18,
                    nights.to_string(),
                )
            }
            let mut peak = [0u32; 24];
            for (d, day) in recent() {
                if !self.valid("peak", *d) {
                    continue;
                }
                for (k, n) in &day.hours {
                    if let Some((a, h)) = k.split_once(':') {
                        if matches!(a, "coding" | "typing") {
                            if let Ok(i @ 0..=23) = h.parse::<usize>() {
                                peak[i] += n
                            }
                        }
                    }
                }
            }
            if let Some((h, n)) = peak.iter().enumerate().max_by_key(|p| p.1) {
                if *n >= 1800 {
                    let v = format!("{h}:00");
                    push(
                        "peak".into(),
                        format!("{} · {v}", tr(l, "Пик работы", "Peak work hour")),
                        format!("{} {}", n / 60, tr(l, "мин за 30 дней", "min in 30 days")),
                        19,
                        v,
                    )
                }
            }
        }
        for (k, d) in &self.milestones {
            if let Some((unit, n)) = k.split_once(':') {
                push(
                    format!("event:{k}"),
                    format!(
                        "{n} {}",
                        if unit == "days" {
                            tr(l, "дней вместе", "days together")
                        } else {
                            tr(l, "часов вместе", "hours together")
                        }
                    ),
                    d.to_string(),
                    100,
                    String::new(),
                )
            }
        }
        out.sort_by_key(|f| match f.key.split(':').next() {
            Some("app") => 1,
            Some("track" | "artist") => 2,
            Some("work" | "session" | "cpm") => 3,
            Some("event") => 4,
            _ => 0,
        });
        out
    }
    pub fn status(&self, o: &Options, l: Lang, date: NaiveDate, facts: &[Fact]) -> LearningStatus {
        let mut apps = std::collections::BTreeSet::new();
        let mut tracks = std::collections::BTreeSet::new();
        for (_, day) in self.days.range(date - Duration::days(29)..=date) {
            for app in day.apps.keys() {
                if !is_noise_app(app) {
                    apps.insert(app.as_str());
                }
            }
            for trk in day.tracks.keys() {
                tracks.insert(trk.as_str());
            }
        }
        let h = self.seconds / 3600;
        let m = (self.seconds % 3600) / 60;
        let time_str = if h > 0 {
            format!("{h} {} {m} {}", tr(l, "ч", "h"), tr(l, "мин", "min"))
        } else {
            format!("{m} {}", tr(l, "мин", "min"))
        };
        let collected_line = if self.days.is_empty() && self.seconds == 0 {
            if o.consent == Some(true) {
                tr(
                    l,
                    "Сбор включён — данные начнут копиться, пока ты работаешь за ПК.",
                    "Collection is on — observations will accumulate as you use your PC.",
                )
                .to_string()
            } else {
                tr(
                    l,
                    "Сбор выключен — включи «Запоминать привычки» выше, чтобы помощник запоминал твои ритмы.",
                    "Collection is off — enable \"Learn my habits\" above to start observing.",
                )
                .to_string()
            }
        } else {
            let state = if o.consent == Some(true) {
                tr(l, "Сбор идёт", "Observing")
            } else {
                tr(l, "На паузе", "Paused")
            };
            format!(
                "{state} · {} {} · {time_str} · {} {} · {} {}",
                self.days.len(),
                tr(l, "дн.", "days"),
                apps.len(),
                tr(l, "прил.", "apps"),
                tracks.len(),
                tr(l, "трек.", "tracks"),
            )
        };

        let mut pending_hints = Vec::new();
        if o.consent == Some(true) {
            let has_prefix = |p: &str| facts.iter().any(|f| f.key.starts_with(p));
            if o.apps && !has_prefix("app:") {
                pending_hints.push(
                    tr(
                        l,
                        "приложения (от 30 мин за 2 дн. или 1 ч)",
                        "apps (30 min over 2 days or 1 h)",
                    )
                    .to_string(),
                );
            }
            if o.routine {
                let past_weekdays = self
                    .days
                    .range(date - Duration::days(90)..date)
                    .filter(|(d, day)| !weekend(**d) && day.start.is_some())
                    .count();
                if past_weekdays < 3 {
                    pending_hints.push(format!(
                        "{} ({past_weekdays}/3 {})",
                        tr(l, "распорядок", "routine"),
                        tr(l, "прошлых будн.", "past weekdays")
                    ));
                } else if past_weekdays < 4 {
                    pending_hints.push(format!(
                        "{} ({past_weekdays}/4 {})",
                        tr(l, "привычки", "habits"),
                        tr(l, "прошлых будн.", "past weekdays")
                    ));
                }
            }
            if o.music && !has_prefix("track:") && !has_prefix("artist:") {
                pending_hints.push(
                    tr(
                        l,
                        "музыка (от 3 прослушиваний одного трека/артиста)",
                        "music (3+ plays of a track/artist)",
                    )
                    .to_string(),
                );
            }
            if self.milestones.is_empty() {
                let age = self
                    .since
                    .map(|s| (date - s).num_days().max(0))
                    .unwrap_or(0);
                if age < 7 {
                    pending_hints.push(format!(
                        "{} ({age}/7 {})",
                        tr(l, "памятные даты", "milestones"),
                        tr(l, "дн.", "days")
                    ));
                }
            }
        }
        LearningStatus {
            collected_line,
            pending_hints,
        }
    }
    pub fn line(
        &mut self,
        o: &Options,
        l: Lang,
        quiet: bool,
        mood: usize,
        now: DateTime<Local>,
    ) -> Option<String> {
        let ts = now.timestamp();
        let date = active_date(now);
        if quiet || o.consent != Some(true) || o.frequency == 0 {
            self.live.pending = None;
            return None;
        }
        let (max, delay) = match o.frequency {
            1 => (1, 14400),
            2 => (2, 7200),
            _ => (3, 5400),
        };
        if self.line_day != Some(date) {
            self.line_day = Some(date);
            self.count = 0
        }
        if self.count >= max || ts - self.last_line < delay {
            return None;
        }
        if self.live.pending.is_none() && ts < self.live.next_check {
            return None;
        }
        self.live.next_check = ts + 1080;
        self.said.retain(|_, t| ts - *t < 14 * 86400);
        let mut candidates = vec![];
        if let Some((_, kind, v, end)) = self.live.pending.take() {
            if ts <= end {
                candidates.push((kind, v))
            }
        }
        if candidates.is_empty() {
            let mut facts = self.facts(o, l, date);
            facts.retain(|f| f.kind < 20 && (!(15..=16).contains(&f.kind) || self.days.len() >= 2));
            if facts.is_empty() {
                return None;
            }
            let n = facts.len();
            facts.rotate_left((ts as usize / 17) % n);
            candidates.extend(facts.into_iter().map(|f| (f.kind, f.value)));
        }
        for (kind, v) in candidates {
            for i in 0..5 {
                let idx = kind * 5 + (mood + i) % 5;
                let key = idx.to_string();
                if self.said.contains_key(&key) {
                    continue;
                }
                self.said.insert(key, ts);
                self.last_line = ts;
                self.count += 1;
                self.live.dirty = true;
                let (ru, en) = i18n::PERSONAL[idx];
                return Some(tr(l, ru, en).replace("{}", &v));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    fn enabled() -> Options {
        Options {
            consent: Some(true),
            frequency: 3,
            ..Default::default()
        }
    }
    #[test]
    fn learn_and_forget() {
        let mut m = Memory::default();
        let mut o = enabled();
        let start = Local.with_ymd_and_hms(2026, 1, 1, 10, 30, 0).unwrap();
        let a = ActivityPayload {
            activity: "coding".into(),
            app_name: "Editor".into(),
            window_title: "PRIVATE".into(),
            ..Default::default()
        };
        m.observe(&Options::default(), &a, true, start);
        assert!(m.since.is_none());
        for i in 0..96 {
            let t = start + Duration::days(i);
            m.observe(&o, &a, true, t);
            let day = m.days.get_mut(&active_date(t)).unwrap();
            day.apps.insert("Editor".into(), 2200);
            day.hours.insert("coding:10".into(), 2200);
            day.end = 1450;
        }
        let mut m: Memory = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!(m.days.len(), 96);
        assert_eq!(m.days[&active_date(start)].apps["Editor"], 2200);
        let today = active_date(start + Duration::days(95));
        let keys = |m: &Memory| {
            m.facts(&enabled(), Lang::Ru, today)
                .into_iter()
                .map(|f| f.key)
                .collect::<Vec<_>>()
        };
        for key in [
            "start0",
            "start1",
            "app:Editor",
            "habit0:coding:10",
            "night",
            "event:days:30",
        ] {
            assert!(keys(&m).contains(&key.into()), "{key}")
        }
        assert!(!serde_json::to_string(&m).unwrap().contains("PRIVATE"));
        assert_eq!(
            active_date(start - Duration::hours(8)),
            start.date_naive() - Duration::days(1)
        );
        m.forget("app:Editor");
        assert!(!keys(&m).contains(&"app:Editor".into()));
        o.excluded = "Editor.exe".into();
        m.observe(&o, &a, true, start + Duration::days(96));
        assert!(m.days.values().all(|d| d.apps.is_empty()));
        let total = m.seconds;
        o.consent = Some(false);
        m.observe(&o, &a, true, start);
        assert_eq!(m.seconds, total);
        m.clear();
        assert!(m.days.is_empty() && m.since.is_none());
    }
    #[test]
    fn media_and_cooldown() {
        let mut m = Memory::default();
        let o = enabled();
        let t = Local::now();
        let mut a = ActivityPayload {
            is_music: true,
            media_title: "Track".into(),
            media_artist: "Artist".into(),
            has_media_session: true,
            media_playing: true,
            ..Default::default()
        };
        for _ in 0..5 {
            for i in 0..30 {
                a.media_position = i;
                m.observe(&o, &a, true, t)
            }
            a.media_playing = false;
            m.observe(&o, &a, true, t);
            a.media_playing = true;
            for _ in 0..30 {
                m.observe(&o, &a, true, t)
            }
        }
        assert_eq!(m.days[&active_date(t)].tracks["Artist — Track"], 5);
        let line = m.line(&o, Lang::Ru, false, 0, t).unwrap();
        assert!(line.contains("Track"));
        assert!(m
            .line(&o, Lang::Ru, false, 0, t + Duration::minutes(89))
            .is_none());
        m.offer(5, 6, "Artist — Track".into(), t.timestamp() + 5400);
        assert_ne!(
            line,
            m.line(&o, Lang::Ru, false, 0, t + Duration::minutes(90)).unwrap()
        );
        assert!(m.line(&o, Lang::Ru, true, 0, t + Duration::hours(5)).is_none());
    }

    #[test]
    fn early_facts_noise_filtering_and_status() {
        let mut m = Memory::default();
        let o = enabled();
        let d1 = Local.with_ymd_and_hms(2026, 12, 13, 10, 0, 0).unwrap();
        let d2 = d1 + Duration::days(1);
        let d3 = d1 + Duration::days(2);

        // Noise app & video file should be ignored
        let noise = ActivityPayload {
            activity: "coding".into(),
            app_name: "pixel-pal".into(),
            is_music: true,
            has_media_session: true,
            media_playing: true,
            media_title: "clip.mp4".into(),
            ..Default::default()
        };
        for _ in 0..35 {
            m.observe(&o, &noise, true, d1);
        }
        assert!(m.days[&active_date(d1)].apps.is_empty());
        assert!(m.days[&active_date(d1)].tracks.is_empty());

        // Real app across 2 days with 35 min total should surface in facts
        let real = ActivityPayload {
            activity: "coding".into(),
            app_name: "chrome".into(),
            ..Default::default()
        };
        m.observe(&o, &real, true, d1);
        m.observe(&o, &real, true, d2);
        m.days.get_mut(&active_date(d1)).unwrap().apps.insert("chrome".into(), 1200);
        m.days.get_mut(&active_date(d2)).unwrap().apps.insert("chrome".into(), 1200);
        m.days.get_mut(&active_date(d2)).unwrap().apps.insert("ShellExperienceHost".into(), 9999);

        let facts = m.facts(&o, Lang::Ru, active_date(d3));
        assert!(facts.iter().any(|f| f.key == "app:chrome"));
        assert!(!facts.iter().any(|f| f.key == "app:ShellExperienceHost"));

        let st = m.status(&o, Lang::Ru, active_date(d3), &facts);
        assert!(st.collected_line.contains("Сбор идёт"));
        assert!(!st.pending_hints.is_empty());
    }
}
