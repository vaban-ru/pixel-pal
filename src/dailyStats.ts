import { invoke } from "@tauri-apps/api/core";

/** Idle longer than this is not "active work" (matches the break timer). */
export const ACTIVE_IDLE_LIMIT_SEC = 60;
/** Idle stretches longer than this (PC left on overnight) stop counting as rest. */
const REST_IDLE_CAP_SEC = 3 * 60 * 60;
const HISTORY_DAYS = 30;
const TOP_TYPING = 5;
const SAVE_EVERY_TICKS = 60;

export interface DayStats {
  date: string; // local YYYY-MM-DD
  workSec: number;
  restSec: number;
  breaks: number;
  typingSessions: number;
  typingKeys: number;
  typingMs: number;
  bestCpm: number;
}

export interface TypingRecord {
  cpm: number;
  keys: number;
  durationMs: number;
  at: number; // epoch ms
}

export interface DailyStatsData {
  today: DayStats;
  history: DayStats[]; // most recent first, excludes today
  topTyping: TypingRecord[];
  summaryShownDate: string | null;
}

export function localDateKey(d = new Date()): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${m}-${day}`;
}

function emptyDay(date: string): DayStats {
  return {
    date,
    workSec: 0,
    restSec: 0,
    breaks: 0,
    typingSessions: 0,
    typingKeys: 0,
    typingMs: 0,
    bestCpm: 0,
  };
}

let data: DailyStatsData = {
  today: emptyDay(localDateKey()),
  history: [],
  topTyping: [],
  summaryShownDate: null,
};
let dirty = false;
let ticksSinceSave = 0;

function num(v: unknown): number {
  return typeof v === "number" && Number.isFinite(v) ? v : 0;
}

function normalizeDay(raw: unknown): DayStats | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  if (typeof r.date !== "string") return null;
  return {
    date: r.date,
    workSec: num(r.workSec),
    restSec: num(r.restSec),
    breaks: num(r.breaks),
    typingSessions: num(r.typingSessions),
    typingKeys: num(r.typingKeys),
    typingMs: num(r.typingMs),
    bestCpm: num(r.bestCpm),
  };
}

export async function loadDailyStats(): Promise<void> {
  try {
    const raw = await invoke<unknown>("get_daily_stats");
    if (raw && typeof raw === "object") {
      const r = raw as Record<string, unknown>;
      const today = normalizeDay(r.today);
      const history = Array.isArray(r.history)
        ? (r.history.map(normalizeDay).filter(Boolean) as DayStats[])
        : [];
      const topTyping = Array.isArray(r.topTyping)
        ? (r.topTyping as TypingRecord[]).filter((x) => x && num(x.cpm) > 0)
        : [];
      data = {
        today: today ?? emptyDay(localDateKey()),
        history: history.slice(0, HISTORY_DAYS),
        topTyping: topTyping.slice(0, TOP_TYPING),
        summaryShownDate: typeof r.summaryShownDate === "string" ? r.summaryShownDate : null,
      };
    }
  } catch {
    // keep defaults
  }
  rollDayIfNeeded();
}

export function saveDailyStats(): void {
  if (!dirty) return;
  dirty = false;
  ticksSinceSave = 0;
  void invoke("save_daily_stats", { data }).catch(() => {
    dirty = true;
  });
}

function rollDayIfNeeded(): void {
  const key = localDateKey();
  if (data.today.date === key) return;
  if (data.today.workSec > 0 || data.today.restSec > 0 || data.today.typingSessions > 0) {
    data.history.unshift(data.today);
    data.history = data.history.slice(0, HISTORY_DAYS);
  }
  data.today = emptyDay(key);
  dirty = true;
}

/** Call once per second from the idle tick. */
export function recordTick(idleSec: number): void {
  rollDayIfNeeded();
  if (idleSec < ACTIVE_IDLE_LIMIT_SEC) {
    data.today.workSec += 1;
  } else if (idleSec < REST_IDLE_CAP_SEC) {
    data.today.restSec += 1;
  }
  dirty = true;
  ticksSinceSave += 1;
  if (ticksSinceSave >= SAVE_EVERY_TICKS) saveDailyStats();
}

export function recordBreak(): void {
  rollDayIfNeeded();
  data.today.breaks += 1;
  dirty = true;
  saveDailyStats();
}

export function cpmOf(keys: number, durationMs: number): number {
  if (durationMs <= 0) return 0;
  return Math.round(keys / (durationMs / 60000));
}

/** Records a finished >=10s typing burst. Returns its speed and whether it is an all-time record. */
export function recordTypingSession(
  keys: number,
  durationMs: number
): { cpm: number; isRecord: boolean } {
  rollDayIfNeeded();
  const cpm = cpmOf(keys, durationMs);
  // Guard against stuck keys / auto-repeat garbage.
  if (cpm <= 0 || cpm > 1500) return { cpm, isRecord: false };
  const prevBest = data.topTyping[0]?.cpm ?? 0;
  data.today.typingSessions += 1;
  data.today.typingKeys += keys;
  data.today.typingMs += durationMs;
  data.today.bestCpm = Math.max(data.today.bestCpm, cpm);
  data.topTyping.push({ cpm, keys, durationMs, at: Date.now() });
  data.topTyping.sort((a, b) => b.cpm - a.cpm);
  data.topTyping = data.topTyping.slice(0, TOP_TYPING);
  dirty = true;
  saveDailyStats();
  return { cpm, isRecord: prevBest > 0 && cpm > prevBest };
}

export function getDailyStats(): DailyStatsData {
  rollDayIfNeeded();
  return data;
}

export function avgCpm(day: DayStats): number {
  return cpmOf(day.typingKeys, day.typingMs);
}

/** True when today's summary should pop up now ("HH:MM" local, shown once per day). */
export function isSummaryDue(enabled: boolean, time: string): boolean {
  if (!enabled) return false;
  rollDayIfNeeded();
  if (data.summaryShownDate === data.today.date) return false;
  if (data.today.workSec < 5 * 60) return false;
  const m = /^(\d{1,2}):(\d{2})$/.exec(time.trim());
  if (!m) return false;
  const now = new Date();
  const nowMin = now.getHours() * 60 + now.getMinutes();
  return nowMin >= Number(m[1]) * 60 + Number(m[2]);
}

export function markSummaryShown(): void {
  data.summaryShownDate = data.today.date;
  dirty = true;
  saveDailyStats();
}

export function formatDuration(sec: number, lang: "ru" | "en"): string {
  const totalMin = Math.floor(sec / 60);
  const h = Math.floor(totalMin / 60);
  const m = totalMin % 60;
  if (lang === "en") return h > 0 ? `${h}h ${m}m` : `${m}m`;
  return h > 0 ? `${h} ч ${m} мин` : `${m} мин`;
}
