import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { currentMonitor, getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import {
  getBubbleBottomPercent,
  getSkinFootCanvasY,
  renderSkinToCanvas,
  validateSkinJson,
  type BodyFrameHint,
  type IdleSceneKind,
} from "./skinEngine";
import { loadSkinById } from "./skins";
import { playBreakChime, playNotificationPop, playPetChirp } from "./sound";
import { getStrings } from "./i18n";
import { DEFAULT_ACHIEVEMENTS, evaluateAchievements } from "./achievements";
import {
  avgCpm,
  formatDuration,
  getDailyStats,
  isSummaryDue,
  loadDailyStats,
  markSummaryShown,
  recordBreak,
  recordTick,
  recordTypingSession,
} from "./dailyStats";
import {
  DEFAULT_SYS_MONITOR_METRICS,
  hasAnyEnabledMetric,
  normalizeSysMonitorMetrics,
  renderSysMonitorRows,
} from "./sysMonitorHud";
import type {
  AchievementsData,
  ActivityState,
  AppSettings,
  AudioBeatPayload,
  ClipboardHistoryPayload,
  ClipboardReactionPayload,
  CompanionMood,
  SkinJson,
  SysMetricsPayload,
  SystemEventPayload,
  WatcherDonePayload,
  WatcherStatusPayload,
  WinNotification,
} from "./types";

const canvas = document.getElementById("pet-canvas") as HTMLCanvasElement;
const ctx = canvas.getContext("2d")!;
const stageEl = document.getElementById("stage") as HTMLDivElement;
const petWrap = document.getElementById("pet-wrap") as HTMLDivElement;
const particlesEl = document.getElementById("particles") as HTMLDivElement;

const bubbleEl = document.getElementById("bubble") as HTMLDivElement;
const bubbleHeaderEl = document.getElementById("bubble-header") as HTMLDivElement;
const bubbleBadgeEl = document.getElementById("bubble-badge") as HTMLSpanElement;
const bubbleCopyEl = document.getElementById("bubble-copy") as HTMLButtonElement;
const bubbleCloseEl = document.getElementById("bubble-close") as HTMLButtonElement;
const bubbleSwatchEl = document.getElementById("bubble-swatch") as HTMLSpanElement;
const bubbleTextEl = document.getElementById("bubble-text") as HTMLDivElement;
const bubbleActionsEl = document.getElementById("bubble-actions") as HTMLDivElement;
const btnBreakDone = document.getElementById("btn-break-done") as HTMLButtonElement;
const btnBreakSnooze = document.getElementById("btn-break-snooze") as HTMLButtonElement;

const miniPlayerEl = document.getElementById("mini-player") as HTMLDivElement;
const mpTrackEl = document.getElementById("mp-track") as HTMLDivElement;
const mpPrevBtn = document.getElementById("mp-prev") as HTMLButtonElement;
const mpToggleBtn = document.getElementById("mp-toggle") as HTMLButtonElement;
const mpNextBtn = document.getElementById("mp-next") as HTMLButtonElement;
const sysMonitorEl = document.getElementById("sys-monitor") as HTMLDivElement;

const pixelHubEl = document.getElementById("pixel-hub") as HTMLDivElement;
const hubTabNotifsEl = document.getElementById("hub-tab-notifs") as HTMLButtonElement;
const hubTabClipEl = document.getElementById("hub-tab-clip") as HTMLButtonElement;
const hubTabStatsEl = document.getElementById("hub-tab-stats") as HTMLButtonElement;
const hubTabTypingEl = document.getElementById("hub-tab-typing") as HTMLButtonElement;
const hubSettingsEl = document.getElementById("hub-settings") as HTMLButtonElement;
const hubCloseEl = document.getElementById("hub-close") as HTMLButtonElement;
const hubListEl = document.getElementById("hub-list") as HTMLDivElement;
const hubClearEl = document.getElementById("hub-clear") as HTMLButtonElement;

let settings: AppSettings = {
  language: "ru",
  autoCheckUpdates: true,
  replaceWindowsToasts: false,
  bubbleFontSize: 13,
  activeSkinId: "clawd",
  scale: 1.0,
  opacity: 1.0,
  followCursor: true,
  hideInFullscreen: true,
  dockToTaskbar: false,
  dnd: false,
  autostart: false,
  breakIntervalMin: 45,
  idleResetMin: 4,
  escalateAfterMin: 5,
  soundEnabled: true,
  notificationsEnabled: true,
  notificationDurationSec: 5,
  notificationGroupSec: 4,
  ignoredApps: [],
  posX: null,
  posY: null,
  miniPlayerEnabled: true,
  audioReactive: true,
  dropToTrash: true,
  watcherEnabled: true,
  clipboardHelper: true,
  dailySummaryEnabled: true,
  dailySummaryTime: "18:00",
  screenshotHotkey: "Alt+Shift+KeyS",
  screenshotFullHotkey: "Alt+Shift+KeyF",
  sysMonitorEnabled: false,
  sysMonitorIntervalSec: 2,
  sysMonitorDisk: "C:",
  sysMonitorMetrics: { ...DEFAULT_SYS_MONITOR_METRICS },
};

let activeSkin: SkinJson | null = null;
let loadedSkinId = "";
let skinLoadSeq = 0;
let mainWindowVisible = true;
let animTimerId: number | null = null;
let animRafId: number | null = null;

// Animation & behavioral state (strictly crisp pixel-art: ZERO stretch/skew/rotate!)
let targetGazeX = 0;
let targetGazeY = 0;
let currentGazeX = 0;
let currentGazeY = 0;
let prevTargetGazeX = 0;

// 3-stage natural blink state machine (open -> half -> shut -> half -> open)
let blinkStage: 0 | 1 | 2 = 0;
let blinkStartedAt = 0;
let nextBlinkAt = performance.now() + 2600;
const BLINK_HALF_IN_MS = 38;
const BLINK_SHUT_MS = 95;
const BLINK_HALF_OUT_MS = 45;
const BLINK_TOTAL_MS = BLINK_HALF_IN_MS + BLINK_SHUT_MS + BLINK_HALF_OUT_MS;

function triggerBlinkNow(now: number) {
  if (blinkStage === 0) {
    blinkStartedAt = now;
    blinkStage = 1;
  }
}

let lastFrameAt = performance.now();

// Crisp gravity-based pixel hop (pure whole-pixel vertical arc, NO rubbery stretch!)
let hopY = 0; // <= 0 in virtual pixels
let hopVel = 0;
let hopQueuedCount = 0;

function triggerHop(power = 115, extraHops = 0) {
  hopVel = -power;
  hopQueuedCount = Math.max(hopQueuedCount, extraHops);
}

// Smooth horizontal stroll position (virtual pixels, snapped on render)
let currentWalkX = 0;
let blushSmooth = 0;

let mood: CompanionMood = "neutral";
let moodRevertAt = 0;

// Crisp pixel-art Idle Mini-Scenes (mutually exclusive — never overlap with other moods/activities!)
let idleScene: IdleSceneKind = "none";
let idleSceneStartedAt = 0;
let idleSceneDuration = 0;
let idleSceneMidFired = false;
let nextIdleSceneAt = performance.now() + 4500;
let lastIdleScene: IdleSceneKind = "none";

let talkUntil = 0;
let jumpUntil = 0;
let shakeUntil = 0;
let prevJumpUntil = 0;

// Live Windows user activity state
let activityState: ActivityState = {
  activity: "idle",
  isTyping: false,
  isMusic: false,
  isWatching: false,
  isCleaning: false,
  isInCall: false,
  appName: "",
  windowTitle: "",
  mediaTitle: "",
  mediaArtist: "",
  mediaPlaying: false,
  hasMediaSession: false,
};
let wasInCall = false;
let callStartedAt = 0;
let lastMusicNoteAt = 0;
let lastDustAt = 0;
let lastVibeSparkAt = 0;

// Smart phrase picker & action-chain / combo detector state
const lastPhraseIdxMap = new Map<string, number>();
const reactionCooldownMap = new Map<string, number>();
let lastSpontaneousSayAt = 0;

function pickPhrase(key: string, list: readonly string[]): string {
  if (list.length === 0) return "";
  if (list.length === 1) return list[0];
  const prev = lastPhraseIdxMap.get(key) ?? -1;
  let idx = Math.floor(Math.random() * list.length);
  if (idx === prev) idx = (idx + 1) % list.length;
  lastPhraseIdxMap.set(key, idx);
  return list[idx];
}

function sayReaction(opts: {
  key: string;
  text: string;
  badge?: string;
  cooldownMs?: number;
  autoHideMs?: number;
  direct?: boolean; // direct user interaction bypasses global spontaneous cooldown
  mood?: CompanionMood;
  moodMs?: number;
}): boolean {
  if (settings.dnd || sleeping || breakPhase !== "working") return false;
  if (!opts.direct && (bubbleKind !== "none" || hubVisible || activityState.isInCall)) return false;
  const now = performance.now();
  const catCd = opts.cooldownMs ?? 120_000;
  const prevCat = reactionCooldownMap.get(opts.key) ?? 0;
  if (now - prevCat < catCd) return false;
  if (!opts.direct && now - lastSpontaneousSayAt < 26_000) return false;

  reactionCooldownMap.set(opts.key, now);
  if (!opts.direct) lastSpontaneousSayAt = now;
  if (opts.mood) {
    setTemporaryMood(opts.mood, opts.moodMs ?? 2400);
  }
  showBubble({
    kind: "chat",
    badge: opts.badge,
    text: opts.text,
    autoHideMs: opts.autoHideMs ?? 3600,
  });
  return true;
}

// Activity-chain tracking variables
let lastCodingAt = 0;
let codingStreakSec = 0;
let lastFunAt = 0;
let funStreakSec = 0;
let lastNotifAt = 0;
let typingStreakSec = 0;
let currentActStreakSec = 0;
let trackedStreakAct = "idle";
let lastTrackedMediaTitle = "";
const recentAppSwitches: number[] = [];
let lastTrackedAppName = "";

// Rapid poke streak & 6 easter-egg punishments
let recentPokeTimes: number[] = [];
let eatingCursorUntil = 0;
let runawayUntil = 0;
let bsodUntil = 0;
let strikeUntil = 0;
type PunishmentKind = "eat_cursor" | "runaway" | "tiny" | "bsod" | "strike" | "meltdown";
let lastPunishmentKind: PunishmentKind | null = null;

// Right-click Pixel Hub state (Notifications + Clipboard History)
interface NotifHistoryItem {
  appName: string;
  primaryId: string;
  text: string;
  timeStr: string;
}
interface ClipHistoryItem {
  text: string;
  timeStr: string;
}
let hubVisible = false;
type HubTab = "notifs" | "clip" | "stats" | "typing";
let hubTab: HubTab = "notifs";
/** Hub tab to open when the current chat bubble is clicked. */
let chatBubbleHubTab: HubTab | null = null;
const notifHistory: NotifHistoryItem[] = [];
const clipHistory: ClipHistoryItem[] = [];

function formatNowHHMM(): string {
  const d = new Date();
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

// Drag shake-to-dizzy detector
let dragLastShakeX = 0;
let dragLastShakeY = 0;
let dragLastDirX = 0;
let dragLastDirY = 0;
let dragShakeHits: number[] = [];
let dragDizzyTriggered = false;

// Real-time WASAPI audio beat state
let audioBands: number[] = [0, 0, 0, 0, 0];
let audioLevel = 0;
let audioBass = 0;
let beatImpulse = 0;
let lastAudioAt = 0;
let lastSpikeAt = 0;

// Hover mini-player state
let stageHovered = false;
let miniPlayerVisible = false;
let hoverLeaveTimer: number | null = null;

// System monitor HUD state
let lastSysMetrics: SysMetricsPayload | null = null;

// Drop Zone state
let dropCleanUntil = 0;
let previewDroppedSkin: { skin: SkinJson; rawJson: string } | null = null;
let pendingTrashPaths: string[] | null = null;

// Download & heavy process watcher state
let watcherStatus: WatcherStatusPayload = { active: false, kind: "", name: "" };

// Achievements & unlockable accessories state
let achievements: AchievementsData = structuredClone(DEFAULT_ACHIEVEMENTS);
let statsDirtySec = 0;

// Break timer state
let activeWorkSec = 0;
let breakPhase: "working" | "reminding" | "escalated" = "working";
let reminderStartedAt = 0;
let wasAwayForBreak = false;
let sleeping = false;

// Bubble state
let bubbleHideTimer: number | null = null;
let bubbleAutoHideMs = 0;
let bubbleHovered = false;
let currentBubbleCopyText = "";
let bubbleCopyResetTimer: number | null = null;
let bubbleDownX = 0;
let bubbleDownY = 0;
let bubbleKind:
  | "none"
  | "notification"
  | "achievement"
  | "break"
  | "chat"
  | "update"
  | "drop_skin"
  | "drop_trash" = "none";
let pendingUpdateDownloadUrl: string | null = null;
let activeNotifTarget: { primaryId: string; appName: string } | null = null;

const BUBBLE_ICON_COPY =
  '<svg viewBox="0 0 10 10" shape-rendering="crispEdges" aria-hidden="true"><rect x="3" y="1" width="6" height="1" fill="currentColor"/><rect x="3" y="1" width="1" height="2" fill="currentColor"/><rect x="8" y="1" width="1" height="6" fill="currentColor"/><rect x="7" y="6" width="2" height="1" fill="currentColor"/><rect x="1" y="3" width="6" height="1" fill="currentColor"/><rect x="1" y="3" width="1" height="6" fill="currentColor"/><rect x="6" y="3" width="1" height="6" fill="currentColor"/><rect x="1" y="8" width="6" height="1" fill="currentColor"/></svg>';
const BUBBLE_ICON_CHECK =
  '<svg viewBox="0 0 10 10" shape-rendering="crispEdges" aria-hidden="true"><rect x="1" y="5" width="2" height="2" fill="currentColor"/><rect x="3" y="7" width="2" height="2" fill="currentColor"/><rect x="5" y="5" width="2" height="2" fill="currentColor"/><rect x="7" y="3" width="2" height="2" fill="currentColor"/><rect x="8" y="2" width="1" height="2" fill="currentColor"/></svg>';

// Notification anti-spam grouping
interface NotifGroup {
  appName: string;
  count: number;
  lastText: string;
  timestamp: number;
}
let lastNotifGroup: NotifGroup | null = null;

const POKE_MOODS: CompanionMood[] = ["angry", "suspicious", "bored", "smug", "angry"];
const POKE_PARTICLES: Array<[string, string]> = [
  ["💢", "#f87171"],
  ["!", "#fb923c"],
  ["...", "#94a3b8"],
  ["⚡", "#facc15"],
];

function t() {
  return getStrings(settings.language);
}

function applyCompanionLanguage() {
  const s = t();
  document.documentElement.lang = settings.language === "en" ? "en" : "ru";
  bubbleCloseEl.title = s.closeTooltip;
  bubbleCopyEl.title = s.copyTooltip;
  hubSettingsEl.textContent = s.hubSettingsLabel;
  hubSettingsEl.title = s.hubSettingsTooltip;
  hubCloseEl.title = s.closeTooltip;
  hubClearEl.textContent = s.hubClear;
  btnBreakDone.textContent = s.btnBreakDone;
  btnBreakSnooze.textContent = s.btnBreakSnooze;
  if (hubVisible) renderHubList();
  updateSysMonitorPanel();
}

const IDLE_SCENE_POOL: Array<{ kind: IdleSceneKind; durationMs: number }> = [
  { kind: "coffee_break", durationMs: 6400 },
  { kind: "butterfly_chase", durationMs: 6800 },
  { kind: "juggling", durationMs: 6400 },
  { kind: "stroll", durationMs: 5600 },
  { kind: "wave_hello", durationMs: 4600 },
  { kind: "reading_chill", durationMs: 6400 },
  { kind: "gaming_handheld", durationMs: 6200 },
  { kind: "nap_pillow", durationMs: 6600 },
];

function spawnParticle(symbol: string, color: string) {
  const el = document.createElement("span");
  el.className = "particle";
  el.textContent = symbol;
  el.style.color = color;
  el.style.left = `${30 + Math.random() * 40}%`;
  el.style.top = `${18 + Math.random() * 22}%`;
  particlesEl.appendChild(el);
  setTimeout(() => el.remove(), 1350);
}

let preferPropSide: "left" | "right" | undefined = undefined;

function syncBubbleVerticalAnchor() {
  const skinForLayout = previewDroppedSkin ? previewDroppedSkin.skin : activeSkin;
  if (!skinForLayout) return;
  const wearingPhones =
    !sleeping &&
    !settings.dnd &&
    (activityState.isMusic ||
      activityState.activity === "music" ||
      activityState.activity === "gaming");
  const bottomPct = getBubbleBottomPercent(
    skinForLayout,
    achievements.equippedAccessory,
    wearingPhones
  );
  bubbleEl.style.setProperty("--bubble-bottom", `${bottomPct}%`);
  miniPlayerEl.style.setProperty("--bubble-bottom", `${bottomPct}%`);
  pixelHubEl.style.setProperty("--bubble-bottom", `${bottomPct}%`);
  sysMonitorEl.style.setProperty("--bubble-bottom", `${bottomPct}%`);
}

async function updateOverlayPlacement() {
  syncBubbleVerticalAnchor();
  try {
    const win = getCurrentWindow();
    const [pos, size, mon] = await Promise.all([
      win.outerPosition(),
      win.outerSize(),
      currentMonitor(),
    ]);
    const dpr = window.devicePixelRatio || 1;
    const monLeft = mon ? mon.position.x : 0;
    const monTop = mon ? mon.position.y : 0;
    const monRight = mon ? mon.position.x + mon.size.width : window.screen.availWidth * dpr;

    // Flip bubble below pet only when top of window goes off top edge of monitor
    const isNearTop = pos.y < monTop - Math.round(12 * dpr);
    bubbleEl.classList.toggle("below", isNearTop);
    miniPlayerEl.classList.toggle("below", isNearTop);
    pixelHubEl.classList.toggle("below", isNearTop);
    sysMonitorEl.classList.toggle("below", isNearTop);

    // Shift bubble, mini-player & resizable Pixel Hub horizontally so they NEVER clip off screen edges!
    const winW = size.width;
    const computeShiftPx = (boxPhysW: number) => {
      const marginPhys = Math.round(10 * dpr);
      const maxShiftPhys = Math.max(0, (winW - boxPhysW) / 2 - Math.round(6 * dpr));
      const centeredLeft = pos.x + (winW - boxPhysW) / 2;
      const centeredRight = centeredLeft + boxPhysW;
      let shiftPhys = 0;
      if (centeredRight > monRight - marginPhys) {
        shiftPhys = monRight - marginPhys - centeredRight;
      } else if (centeredLeft < monLeft + marginPhys) {
        shiftPhys = monLeft + marginPhys - centeredLeft;
      }
      shiftPhys = Math.max(-maxShiftPhys, Math.min(maxShiftPhys, shiftPhys));
      return Math.round(shiftPhys / dpr);
    };

    const visibleLeftPhys = Math.max(pos.x + Math.round(6 * dpr), monLeft + Math.round(10 * dpr));
    const visibleRightPhys = Math.min(pos.x + winW - Math.round(6 * dpr), monRight - Math.round(10 * dpr));
    const maxVisibleHubCssW = Math.max(210, Math.floor((visibleRightPhys - visibleLeftPhys) / dpr));
    lastMaxVisibleHubCssW = maxVisibleHubCssW;
    pixelHubEl.style.maxWidth = `${maxVisibleHubCssW}px`;

    const shiftCss = computeShiftPx(winW * 0.48);
    const monWPhys = Math.max(winW * 0.48, (sysMonitorEl.offsetWidth || 196) * dpr);
    const monShiftCss = computeShiftPx(monWPhys);
    const rawHubCssW =
      settings.hubWidth ||
      pixelHubEl.offsetWidth ||
      Math.round(260 * Math.min(1.45, Math.max(0.85, settings.scale)));
    const clampedHubCssW = Math.min(rawHubCssW, maxVisibleHubCssW);
    const hubShiftCss = computeShiftPx(clampedHubCssW * dpr);

    bubbleEl.style.setProperty("--bubble-shift-x", `${shiftCss}px`);
    bubbleEl.style.setProperty("--tail-shift-x", `${shiftCss}px`);
    miniPlayerEl.style.setProperty("--bubble-shift-x", `${shiftCss}px`);
    miniPlayerEl.style.setProperty("--tail-shift-x", `${shiftCss}px`);
    sysMonitorEl.style.setProperty("--bubble-shift-x", `${monShiftCss}px`);
    sysMonitorEl.style.setProperty("--tail-shift-x", `${monShiftCss}px`);
    pixelHubEl.style.setProperty("--hub-shift-x", `${hubShiftCss}px`);
    pixelHubEl.style.setProperty("--hub-tail-shift-x", `${hubShiftCss}px`);

    // Flip side props inward when companion sits near left or right edge of monitor
    const petCenterX = pos.x + winW / 2;
    const edgeZone = Math.round(115 * dpr);
    if (monRight - petCenterX < edgeZone) {
      preferPropSide = "left";
    } else if (petCenterX - monLeft < edgeZone) {
      preferPropSide = "right";
    } else {
      preferPropSide = undefined;
    }
  } catch {
    // ignore
  }
}

let lastOverlayHitboxKey = "";

/** Reports the real boxes of the bubble / hub / mini player so only they catch clicks. */
function syncOverlayHitbox() {
  const hasOverlay = bubbleKind !== "none" || miniPlayerVisible || hubVisible;
  const rects: [number, number, number, number][] = [];
  if (hasOverlay) {
    const w = Math.max(1, window.innerWidth);
    const h = Math.max(1, window.innerHeight);
    const pad = 6;
    for (const el of [bubbleEl, pixelHubEl, miniPlayerEl]) {
      if (el.classList.contains("hidden")) continue;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) continue;
      rects.push([
        Math.max(0, (r.left - pad) / w),
        Math.max(0, (r.top - pad) / h),
        Math.min(1, (r.right + pad) / w),
        Math.min(1, (r.bottom + pad) / h),
      ]);
    }
  }
  const key = `${hasOverlay}|${rects.map((r) => r.map((v) => v.toFixed(3)).join(",")).join(";")}`;
  if (key === lastOverlayHitboxKey) return;
  lastOverlayHitboxKey = key;
  void invoke("set_bubble_visible", { visible: hasOverlay, rects }).catch(() => {});
}

// Bubbles move and resize (text, placement, hub resizing), so keep the hitbox fresh.
window.setInterval(syncOverlayHitbox, 200);

function appendStatRow(parent: HTMLElement, label: string, value: string) {
  const row = document.createElement("div");
  row.className = "hub-stat-row";
  const l = document.createElement("span");
  l.textContent = label;
  const v = document.createElement("b");
  v.textContent = value;
  row.append(l, v);
  parent.appendChild(row);
}

function appendStatSection(title: string) {
  const el = document.createElement("div");
  el.className = "hub-stat-section";
  el.textContent = title;
  hubListEl.appendChild(el);
}

function makeStatCard(): HTMLDivElement {
  const card = document.createElement("div");
  card.className = "hub-item hub-item--static";
  const body = document.createElement("div");
  body.className = "hub-item-body";
  card.appendChild(body);
  hubListEl.appendChild(card);
  return body;
}

function dayLabel(dateKey: string): string {
  const [y, m, d] = dateKey.split("-").map(Number);
  const date = new Date(y, (m || 1) - 1, d || 1);
  return date.toLocaleDateString(settings.language === "en" ? "en-US" : "ru-RU", {
    weekday: "short",
    day: "numeric",
    month: "short",
  });
}

function renderStatsTab() {
  const s = t();
  const lang = settings.language === "en" ? "en" : "ru";
  const data = getDailyStats();
  const today = data.today;

  appendStatSection(s.statsToday);
  const body = makeStatCard();
  appendStatRow(body, s.statsWork, formatDuration(today.workSec, lang));
  appendStatRow(body, s.statsRest, formatDuration(today.restSec, lang));
  appendStatRow(body, s.statsBreaks, String(today.breaks));
  const total = today.workSec + today.restSec;
  if (total > 0) {
    const bar = document.createElement("div");
    bar.className = "hub-stat-bar";
    const w = document.createElement("span");
    w.style.width = `${(today.workSec / total) * 100}%`;
    const r = document.createElement("span");
    r.style.width = `${(today.restSec / total) * 100}%`;
    bar.append(w, r);
    body.appendChild(bar);
  }

  appendStatSection(s.statsLastDays);
  if (data.history.length === 0) {
    const empty = document.createElement("div");
    empty.className = "hub-empty";
    empty.textContent = s.statsNoHistory;
    hubListEl.appendChild(empty);
  } else {
    for (const day of data.history.slice(0, 7)) {
      const b = makeStatCard();
      appendStatRow(
        b,
        dayLabel(day.date),
        `${formatDuration(day.workSec, lang)} / ${formatDuration(day.restSec, lang)}`
      );
    }
  }

  const hint = document.createElement("div");
  hint.className = "hub-empty";
  hint.textContent = s.statsHint;
  hubListEl.appendChild(hint);
}

function renderTypingTab() {
  const s = t();
  const data = getDailyStats();
  const today = data.today;
  const unit = s.typingUnit;

  if (data.topTyping.length === 0 && today.typingSessions === 0) {
    const empty = document.createElement("div");
    empty.className = "hub-empty";
    empty.textContent = s.typingEmpty;
    hubListEl.appendChild(empty);
    return;
  }

  appendStatSection(s.typingToday);
  const body = makeStatCard();
  appendStatRow(body, s.typingAvg, today.typingSessions > 0 ? `${avgCpm(today)} ${unit}` : "—");
  appendStatRow(body, s.typingBest, today.bestCpm > 0 ? `${today.bestCpm} ${unit}` : "—");
  appendStatRow(body, s.typingSessions, String(today.typingSessions));

  if (data.topTyping.length > 0) {
    appendStatSection(s.typingRecords);
    const locale = settings.language === "en" ? "en-US" : "ru-RU";
    data.topTyping.forEach((rec, idx) => {
      const b = makeStatCard();
      const when = new Date(rec.at).toLocaleString(locale, {
        day: "numeric",
        month: "short",
        hour: "2-digit",
        minute: "2-digit",
      });
      appendStatRow(b, `${idx === 0 ? "🏆" : `${idx + 1}.`} ${when}`, `${rec.cpm} ${unit}`);
    });
  }
}

function renderHubList() {
  const s = t();
  hubTabNotifsEl.textContent =
    notifHistory.length > 0 ? `${s.hubTabNotifs} (${notifHistory.length})` : s.hubTabNotifs;
  hubTabClipEl.textContent =
    clipHistory.length > 0 ? `${s.hubTabClip} (${clipHistory.length})` : s.hubTabClip;
  hubTabNotifsEl.classList.toggle("active", hubTab === "notifs");
  hubTabClipEl.classList.toggle("active", hubTab === "clip");
  hubTabStatsEl.textContent = s.hubTabStats;
  hubTabTypingEl.textContent = s.hubTabTyping;
  hubTabStatsEl.classList.toggle("active", hubTab === "stats");
  hubTabTypingEl.classList.toggle("active", hubTab === "typing");
  hubListEl.innerHTML = "";

  if (hubTab === "stats" || hubTab === "typing") {
    hubClearEl.classList.add("hidden");
    if (hubTab === "stats") renderStatsTab();
    else renderTypingTab();
    return;
  }

  if (hubTab === "notifs") {
    hubClearEl.classList.toggle("hidden", notifHistory.length === 0);
    if (notifHistory.length === 0) {
      const empty = document.createElement("div");
      empty.className = "hub-empty";
      empty.textContent = s.hubNotifsEmpty;
      hubListEl.appendChild(empty);
      return;
    }
    for (const item of notifHistory) {
      const row = document.createElement("div");
      row.className = "hub-item";
      row.title = s.notifClickHint;

      const body = document.createElement("div");
      body.className = "hub-item-body";

      const meta = document.createElement("div");
      meta.className = "hub-item-meta";
      const appSpan = document.createElement("span");
      appSpan.textContent = item.appName;
      const timeSpan = document.createElement("span");
      timeSpan.className = "hub-item-time";
      timeSpan.textContent = item.timeStr;
      meta.append(appSpan, timeSpan);

      const textEl = document.createElement("div");
      textEl.className = "hub-item-text";
      textEl.textContent = item.text;

      body.append(meta, textEl);

      const copyBtn = document.createElement("button");
      copyBtn.className = "hub-item-copy";
      copyBtn.type = "button";
      copyBtn.title = s.copyTooltip;
      copyBtn.innerHTML = BUBBLE_ICON_COPY;
      copyBtn.addEventListener("click", async (ev) => {
        ev.stopPropagation();
        try {
          await invoke("copy_to_clipboard", { text: item.text });
        } catch {
          void navigator.clipboard.writeText(item.text).catch(() => {});
        }
        copyBtn.classList.add("copied");
        copyBtn.innerHTML = BUBBLE_ICON_CHECK;
        window.setTimeout(() => {
          copyBtn.classList.remove("copied");
          copyBtn.innerHTML = BUBBLE_ICON_COPY;
        }, 1000);
      });

      row.addEventListener("click", () => {
        closeHub();
        void invoke("activate_notification_app", {
          primaryId: item.primaryId,
          appName: item.appName,
        }).catch(() => {});
      });

      row.append(body, copyBtn);
      hubListEl.appendChild(row);
    }
  } else {
    hubClearEl.classList.toggle("hidden", clipHistory.length === 0);
    if (clipHistory.length === 0) {
      const empty = document.createElement("div");
      empty.className = "hub-empty";
      empty.textContent = s.hubClipEmpty;
      hubListEl.appendChild(empty);
      return;
    }
    for (const item of clipHistory) {
      const row = document.createElement("div");
      row.className = "hub-item";
      row.title = s.copyTooltip;

      const body = document.createElement("div");
      body.className = "hub-item-body";

      const meta = document.createElement("div");
      meta.className = "hub-item-meta";
      const label = document.createElement("span");
      label.textContent = s.hubTabClip;
      const timeSpan = document.createElement("span");
      timeSpan.className = "hub-item-time";
      timeSpan.textContent = item.timeStr;
      meta.append(label, timeSpan);

      const textEl = document.createElement("div");
      textEl.className = "hub-item-text";
      textEl.textContent = item.text;

      body.append(meta, textEl);
      row.appendChild(body);

      row.addEventListener("click", async () => {
        try {
          await invoke("copy_to_clipboard", { text: item.text });
        } catch {
          void navigator.clipboard.writeText(item.text).catch(() => {});
        }
        row.classList.add("copied");
        window.setTimeout(() => {
          row.classList.remove("copied");
          closeHub();
        }, 420);
      });

      hubListEl.appendChild(row);
    }
  }
}

function openHub(tab?: HubTab) {
  if (tab) hubTab = tab;
  if (bubbleKind !== "none" && bubbleKind !== "break") {
    hideBubble();
  }
  hubVisible = true;
  renderHubList();
  pixelHubEl.classList.remove("hidden");
  updateMiniPlayer();
  syncOverlayHitbox();
  void updateOverlayPlacement();
}

function closeHub() {
  if (!hubVisible) return;
  hubVisible = false;
  pixelHubEl.classList.add("hidden");
  updateMiniPlayer();
  syncOverlayHitbox();
}

const MP_ICON_PAUSE =
  '<svg viewBox="0 0 12 12" shape-rendering="crispEdges" aria-hidden="true"><rect x="2" y="2" width="3" height="8" fill="currentColor"/><rect x="7" y="2" width="3" height="8" fill="currentColor"/></svg>';
const MP_ICON_PLAY =
  '<svg viewBox="0 0 12 12" shape-rendering="crispEdges" aria-hidden="true"><rect x="3" y="2" width="2" height="8" fill="currentColor"/><rect x="5" y="3" width="2" height="6" fill="currentColor"/><rect x="7" y="4" width="2" height="4" fill="currentColor"/><rect x="9" y="5" width="1" height="2" fill="currentColor"/></svg>';
let lastMpPlayingIcon: boolean | null = null;

function updateMiniPlayer() {
  const isAsleep = sleeping || settings.dnd;
  const shouldShow =
    stageHovered &&
    settings.miniPlayerEnabled &&
    activityState.hasMediaSession &&
    !isAsleep &&
    !hubVisible &&
    bubbleKind === "none";

  if (shouldShow) {
    const label = [activityState.mediaArtist, activityState.mediaTitle]
      .filter(Boolean)
      .join(" — ");
    mpTrackEl.textContent = label || "Media";
    if (lastMpPlayingIcon !== activityState.mediaPlaying) {
      lastMpPlayingIcon = activityState.mediaPlaying;
      mpToggleBtn.innerHTML = activityState.mediaPlaying ? MP_ICON_PAUSE : MP_ICON_PLAY;
    }
    miniPlayerEl.classList.remove("hidden");
    void updateOverlayPlacement();
  } else {
    miniPlayerEl.classList.add("hidden");
  }

  if (shouldShow !== miniPlayerVisible) {
    miniPlayerVisible = shouldShow;
    syncOverlayHitbox();
  }
  updateSysMonitorPanel();
}

function updateSysMonitorPanel() {
  const metrics = normalizeSysMonitorMetrics(settings.sysMonitorMetrics);
  const shouldShow =
    Boolean(settings.sysMonitorEnabled) &&
    !sleeping &&
    !hubVisible &&
    !miniPlayerVisible &&
    bubbleKind === "none" &&
    hasAnyEnabledMetric(metrics);

  if (!shouldShow) {
    sysMonitorEl.classList.add("hidden");
    return;
  }

  const lang = settings.language === "en" ? "en" : "ru";
  const rows = renderSysMonitorRows(sysMonitorEl, lastSysMetrics, metrics, lang);
  if (rows === 0) {
    sysMonitorEl.classList.add("hidden");
    return;
  }
  const wasHidden = sysMonitorEl.classList.contains("hidden");
  sysMonitorEl.classList.remove("hidden");
  if (wasHidden) {
    void updateOverlayPlacement();
  }
}

function checkAndSaveAchievements(forceSave = false) {
  const newly = evaluateAchievements(achievements);
  if (newly.length > 0) {
    const first = newly[0];
    const s = t();
    const lang = settings.language === "en" ? "en" : "ru";
    if (settings.soundEnabled && !settings.dnd) {
      playBreakChime(false);
    }
    setTemporaryMood("excited", 3800);
    jumpUntil = performance.now() + 900;
    spawnParticle("🏆", "#fbbf24");
    spawnParticle("✨", "#38bdf8");
    if (breakPhase === "working" && !settings.dnd) {
      showBubble({
        kind: "achievement",
        badge: s.achievementBadge,
        text: s.achievementUnlocked(first.title[lang], first.accessoryName[lang]),
        clickable: true,
        clickTooltip: s.achievementClickHint,
        autoHideMs: 6500,
      });
    }
    statsDirtySec = 0;
    void invoke("save_achievements", { data: achievements }).catch(() => {});
    return;
  }
  if (forceSave) {
    statsDirtySec = 0;
    void invoke("save_achievements", { data: achievements }).catch(() => {});
  }
}

function showBubble(opts: {
  kind:
    | "notification"
    | "achievement"
    | "break"
    | "chat"
    | "update"
    | "drop_skin"
    | "drop_trash";
  badge?: string;
  text: string;
  swatchColor?: string;
  actions?: boolean;
  primaryLabel?: string;
  secondaryLabel?: string;
  escalated?: boolean;
  bsod?: boolean;
  clickable?: boolean;
  clickTooltip?: string;
  autoHideMs?: number;
}) {
  chatBubbleHubTab = null;
  if (hubVisible) {
    closeHub();
  }
  if (bubbleHideTimer !== null) {
    window.clearTimeout(bubbleHideTimer);
    bubbleHideTimer = null;
  }
  bubbleKind = opts.kind;
  updateMiniPlayer();
  syncOverlayHitbox();
  bubbleEl.classList.remove("hidden", "escalated", "clickable", "achievement", "bsod");
  void updateOverlayPlacement();
  if (opts.escalated) {
    bubbleEl.classList.add("escalated");
  }
  if (opts.kind === "achievement") {
    bubbleEl.classList.add("achievement");
  }
  if (opts.bsod) {
    bubbleEl.classList.add("bsod");
  }
  if (opts.clickable) {
    bubbleEl.classList.add("clickable");
    bubbleEl.title = opts.clickTooltip ?? "";
  } else {
    bubbleEl.title = "";
  }
  if (opts.badge) {
    bubbleHeaderEl.classList.remove("hidden");
    bubbleBadgeEl.textContent = opts.badge;
  } else {
    bubbleHeaderEl.classList.add("hidden");
  }
  if (opts.swatchColor) {
    bubbleSwatchEl.style.background = opts.swatchColor;
    bubbleSwatchEl.classList.remove("hidden");
  } else {
    bubbleSwatchEl.classList.add("hidden");
  }
  bubbleTextEl.textContent = opts.text;
  currentBubbleCopyText = opts.text;
  bubbleAutoHideMs = opts.autoHideMs && opts.autoHideMs > 0 ? opts.autoHideMs : 0;
  if (bubbleCopyResetTimer !== null) {
    window.clearTimeout(bubbleCopyResetTimer);
    bubbleCopyResetTimer = null;
  }
  bubbleCopyEl.classList.remove("copied");
  bubbleCopyEl.innerHTML = BUBBLE_ICON_COPY;
  bubbleCopyEl.title = t().copyTooltip;

  if (opts.actions) {
    const s = t();
    btnBreakDone.textContent = opts.primaryLabel ?? s.btnBreakDone;
    btnBreakSnooze.textContent = opts.secondaryLabel ?? s.btnBreakSnooze;
    bubbleActionsEl.classList.remove("hidden");
  } else {
    bubbleActionsEl.classList.add("hidden");
  }

  talkUntil = performance.now() + 1400;

  if (bubbleAutoHideMs > 0 && !bubbleHovered) {
    bubbleHideTimer = window.setTimeout(() => {
      hideBubble();
    }, bubbleAutoHideMs);
  }
}

function hideBubble() {
  if (bubbleHideTimer !== null) {
    window.clearTimeout(bubbleHideTimer);
    bubbleHideTimer = null;
  }
  bubbleAutoHideMs = 0;
  currentBubbleCopyText = "";
  window.getSelection()?.removeAllRanges();
  if (bubbleKind === "drop_skin") {
    previewDroppedSkin = null;
  }
  if (bubbleKind === "drop_trash") {
    pendingTrashPaths = null;
  }
  activeNotifTarget = null;
  bubbleKind = "none";
  bubbleSwatchEl.classList.add("hidden");
  bubbleEl.classList.add("hidden");
  bubbleEl.classList.remove("escalated", "clickable", "achievement", "bsod");
  bubbleEl.title = "";
  updateMiniPlayer();
  syncOverlayHitbox();
}

function setTemporaryMood(nextMood: CompanionMood, durationMs: number) {
  mood = nextMood;
  moodRevertAt = durationMs > 0 ? performance.now() + durationMs : 0;
}

function triggerBreakReminder(escalated: boolean) {
  breakPhase = escalated ? "escalated" : "reminding";
  if (!escalated) {
    reminderStartedAt = Date.now();
  }
  jumpUntil = performance.now() + (escalated ? 2500 : 1200);
  setTemporaryMood(escalated ? "angry" : "surprised", 0);

  if (settings.soundEnabled && !settings.dnd) {
    playBreakChime(escalated);
  }

  const s = t();
  const softText = (() => {
    const fnList = s.breakSoftPhrases;
    const prev = lastPhraseIdxMap.get("breakSoft") ?? -1;
    let idx = Math.floor(Math.random() * fnList.length);
    if (idx === prev) idx = (idx + 1) % fnList.length;
    lastPhraseIdxMap.set("breakSoft", idx);
    return fnList[idx](settings.breakIntervalMin);
  })();
  showBubble({
    kind: "break",
    badge: escalated ? s.breakBadgeEscalated : s.breakBadgeSoft,
    text: escalated
      ? pickPhrase("breakEscalated", s.breakEscalatedPhrases)
      : softText,
    actions: true,
    escalated,
  });
}

function resetBreakTimer(withPraise = false) {
  const wasReminding = breakPhase !== "working";
  activeWorkSec = 0;
  breakPhase = "working";
  reminderStartedAt = 0;
  wasAwayForBreak = false;
  if (bubbleKind === "break") {
    hideBubble();
  }
  if (withPraise) {
    recordBreak();
    if (wasReminding) {
      achievements.stats.breaksTaken += 1;
      checkAndSaveAchievements(true);
    }
    const s = t();
    setTemporaryMood("smug", 3200);
    jumpUntil = performance.now() + 600;
    showBubble({
      kind: "chat",
      badge: s.returnBadge,
      text: `${pickPhrase("return", s.returnPhrases)} ${s.nextBreakIn(settings.breakIntervalMin)}`,
      autoHideMs: 4200,
    });
  } else {
    mood = "neutral";
    moodRevertAt = 0;
  }
}

function snoozeBreak() {
  breakPhase = "working";
  // Set elapsed work time so reminder fires again in 10 minutes
  const targetSec = settings.breakIntervalMin * 60;
  activeWorkSec = Math.max(0, targetSec - 10 * 60);
  hideBubble();
  setTemporaryMood("neutral", 0);
  showBubble({
    kind: "chat",
    text: pickPhrase("snooze", t().snoozePhrases),
    autoHideMs: 2400,
  });
}

function handleWindowsNotification(notif: WinNotification) {
  if (!settings.notificationsEnabled || settings.dnd) return;

  const appLower = notif.app_name.toLowerCase();
  if (
    settings.ignoredApps.some(
      (ignored) => ignored.trim() !== "" && appLower.includes(ignored.trim().toLowerCase())
    )
  ) {
    return;
  }

  const now = Date.now();
  const groupWindowMs = Math.max(1, settings.notificationGroupSec) * 1000;
  const bodyText = [notif.title, notif.body].filter(Boolean).join(": ");

  // Save into local in-memory Notifications History (for Right-Click Pixel Hub)
  notifHistory.unshift({
    appName: notif.app_name,
    primaryId: notif.primary_id ?? "",
    text: bodyText || t().notifFallback,
    timeStr: formatNowHHMM(),
  });
  if (notifHistory.length > 10) {
    notifHistory.length = 10;
  }
  if (hubVisible && hubTab === "notifs") {
    renderHubList();
  }

  if (
    lastNotifGroup &&
    lastNotifGroup.appName === notif.app_name &&
    now - lastNotifGroup.timestamp <= groupWindowMs
  ) {
    lastNotifGroup.count += 1;
    lastNotifGroup.lastText = bodyText;
    lastNotifGroup.timestamp = now;
  } else {
    lastNotifGroup = {
      appName: notif.app_name,
      count: 1,
      lastText: bodyText,
      timestamp: now,
    };
  }

  // Do not overwrite an active escalated break reminder
  if (breakPhase === "escalated") return;

  const badge =
    lastNotifGroup.count > 1
      ? `${notif.app_name} • +${lastNotifGroup.count}`
      : notif.app_name;

  if (settings.soundEnabled && lastNotifGroup.count === 1) {
    playNotificationPop();
  }

  jumpUntil = performance.now() + 550;
  lastNotifAt = performance.now();
  setTemporaryMood("surprised", 2400);
  spawnParticle("!", "#38bdf8");

  activeNotifTarget = {
    primaryId: notif.primary_id ?? "",
    appName: notif.app_name,
  };

  showBubble({
    kind: "notification",
    badge,
    text: bodyText || t().notifFallback,
    clickable: true,
    clickTooltip: t().notifClickHint,
    autoHideMs: Math.max(2, settings.notificationDurationSec) * 1000,
  });
}

let fallAnimToken = 0;
let isFlyingPhysics = false;
let flyVelNorm: [number, number] | null = null;
let flyImpactUntil = 0;

async function computeDockedGeometry() {
  try {
    const win = getCurrentWindow();
    const [pos, size, mon] = await Promise.all([
      win.outerPosition(),
      win.outerSize(),
      currentMonitor(),
    ]);
    if (!mon) return null;
    syncCanvasSize();
    const dpr = mon.scaleFactor || window.devicePixelRatio || 1;
    const skinForLayout = previewDroppedSkin ? previewDroppedSkin.skin : activeSkin;
    if (!skinForLayout) return null;
    const rect = petWrap.getBoundingClientRect();
    const footCanvasY = getSkinFootCanvasY(skinForLayout, canvas.width, canvas.height);
    const footWinCssY = rect.top + (footCanvasY / Math.max(1, canvas.height)) * rect.height;
    const footOffsetPhysY = Math.round(footWinCssY * dpr);
    const taskbarTopY = mon.workArea.position.y + mon.workArea.size.height;
    const dockedWinY = taskbarTopY - footOffsetPhysY;
    const minX = mon.workArea.position.x - Math.round(size.width * 0.33);
    const maxX = mon.workArea.position.x + mon.workArea.size.width - Math.round(size.width * 0.67);
    const minY = mon.workArea.position.y - Math.round(size.height * 0.64);
    return { win, pos, size, mon, dpr, dockedWinY, minX, maxX, minY };
  } catch {
    return null;
  }
}

async function snapToTaskbarIfDocked(
  animated = false,
  savePos = true,
  initVx = 0,
  initVy = 0
) {
  const token = ++fallAnimToken;
  isFlyingPhysics = false;
  flyVelNorm = null;
  if (!settings.dockToTaskbar) return;
  const geo = await computeDockedGeometry();
  if (!geo || token !== fallAnimToken || dragStarted) return;

  const startX = Math.max(geo.minX, Math.min(geo.maxX, geo.pos.x));
  const dropDist = geo.dockedWinY - geo.pos.y;
  const initSpeed = Math.hypot(initVx, initVy);
  const needsPhysics = animated && (dropDist > 10 || initSpeed > 120 * geo.dpr);

  if (needsPhysics) {
    let curX = startX;
    let curY = Math.min(geo.dockedWinY, geo.pos.y);
    let vx = Math.max(-3200 * geo.dpr, Math.min(3200 * geo.dpr, initVx));
    let vy = Math.max(-2800 * geo.dpr, Math.min(2800 * geo.dpr, initVy));
    let lastTs = performance.now();
    let bouncedCount = 0;
    const gravity = 3800 * geo.dpr;
    const maxVy = 3400 * geo.dpr;
    isFlyingPhysics = true;
    flyVelNorm = [
      Math.max(-1, Math.min(1, vx / (1100 * geo.dpr))),
      Math.max(-1, Math.min(1, vy / (1100 * geo.dpr))),
    ];

    const stepPhysics = (ts: number) => {
      if (token !== fallAnimToken || dragStarted || !settings.dockToTaskbar) {
        isFlyingPhysics = false;
        flyVelNorm = null;
        return;
      }
      const dt = Math.min(0.04, Math.max(0.004, (ts - lastTs) / 1000));
      lastTs = ts;

      vy = Math.min(maxVy, vy + gravity * dt);
      curX += vx * dt;
      curY += vy * dt;

      // Left / right monitor wall bounce
      if (curX < geo.minX) {
        curX = geo.minX;
        if (Math.abs(vx) > 220 * geo.dpr) {
          vx = Math.abs(vx) * 0.72;
          bouncedCount++;
          shakeUntil = ts + 180;
          flyImpactUntil = ts + 260;
          spawnParticle("💥", "#fbbf24");
          if (settings.soundEnabled && !settings.dnd && bouncedCount <= 3) playPetChirp();
        } else {
          vx = 0;
        }
      } else if (curX > geo.maxX) {
        curX = geo.maxX;
        if (Math.abs(vx) > 220 * geo.dpr) {
          vx = -Math.abs(vx) * 0.72;
          bouncedCount++;
          shakeUntil = ts + 180;
          flyImpactUntil = ts + 260;
          spawnParticle("💥", "#fbbf24");
          if (settings.soundEnabled && !settings.dnd && bouncedCount <= 3) playPetChirp();
        } else {
          vx = 0;
        }
      }

      // Top ceiling bounce
      if (curY < geo.minY) {
        curY = geo.minY;
        if (vy < -180 * geo.dpr) {
          vy = Math.abs(vy) * 0.62;
          bouncedCount++;
          shakeUntil = ts + 160;
          flyImpactUntil = ts + 240;
          spawnParticle("✦", "#7dd3fc");
        } else {
          vy = 0;
        }
      }

      // Taskbar floor bounce + slide friction
      let onFloor = false;
      if (curY >= geo.dockedWinY) {
        curY = geo.dockedWinY;
        onFloor = true;
        if (Math.abs(vy) > 240 * geo.dpr) {
          vy = -Math.abs(vy) * 0.56;
          vx *= 0.82;
          bouncedCount++;
          shakeUntil = ts + 150;
          flyImpactUntil = ts + 220;
          spawnParticle("✦", "#38bdf8");
          if (settings.soundEnabled && !settings.dnd && bouncedCount === 1 && initSpeed > 500 * geo.dpr) {
            playPetChirp();
          }
        } else {
          vy = 0;
          vx *= Math.pow(0.04, dt);
        }
      }

      flyVelNorm = [
        Math.max(-1, Math.min(1, vx / (1100 * geo.dpr))),
        Math.max(-1, Math.min(1, vy / (1100 * geo.dpr))),
      ];

      const finalX = Math.round(curX);
      const finalY = Math.round(curY);

      if (onFloor && vy === 0 && Math.abs(vx) < 28 * geo.dpr) {
        isFlyingPhysics = false;
        flyVelNorm = null;
        void geo.win
          .setPosition(new PhysicalPosition(finalX, geo.dockedWinY))
          .then(() => {
            void updateOverlayPlacement();
            if (savePos) {
              void invoke("save_window_position", { x: finalX, y: geo.dockedWinY }).catch(() => {});
            }
          })
          .catch(() => {});
        if (initSpeed > 780 * geo.dpr && !dragDizzyTriggered) {
          const s = t();
          sayReaction({
            key: "throw_bounce",
            badge: s.throwBadge,
            text: pickPhrase("throwBounce", s.throwPhrases),
            cooldownMs: 12_000,
            autoHideMs: 3200,
            direct: true,
            mood: "excited",
            moodMs: 1800,
          });
        }
        return;
      }

      void geo.win.setPosition(new PhysicalPosition(finalX, finalY)).catch(() => {});
      requestAnimationFrame(stepPhysics);
    };

    requestAnimationFrame(stepPhysics);
  } else {
    try {
      await geo.win.setPosition(new PhysicalPosition(startX, geo.dockedWinY));
      void updateOverlayPlacement();
      if (savePos) {
        void invoke("save_window_position", { x: startX, y: geo.dockedWinY }).catch(() => {});
      }
    } catch {
      // ignore
    }
  }
}

function applySettings(next: AppSettings) {
  const prevDnd = settings.dnd;
  const prevDock = settings.dockToTaskbar;
  const prevScale = settings.scale;
  const prevSkin = settings.activeSkinId;
  settings = { ...next, language: next.language === "en" ? "en" : "ru" };
  applyCompanionLanguage();
  stageEl.style.opacity = String(Math.max(0.25, Math.min(1, settings.opacity)));
  const fontSize = Math.max(10, Math.min(22, settings.bubbleFontSize || 13));
  document.documentElement.style.setProperty("--bubble-font-size", `${fontSize}px`);
  const defaultHubW = Math.round(260 * Math.min(1.45, Math.max(0.85, settings.scale)));
  const defaultHubH = Math.round(215 * Math.min(1.45, Math.max(0.85, settings.scale)));
  pixelHubEl.style.setProperty("--hub-w", `${settings.hubWidth ?? defaultHubW}px`);
  pixelHubEl.style.setProperty("--hub-h", `${settings.hubHeight ?? defaultHubH}px`);
  void updateOverlayPlacement();
  if (!activeSkin || settings.activeSkinId !== loadedSkinId) {
    void refreshSkins();
  }
  if (
    settings.dockToTaskbar &&
    (!prevDock || settings.scale !== prevScale || settings.activeSkinId !== prevSkin)
  ) {
    const animateDrop = !prevDock;
    window.setTimeout(() => {
      void snapToTaskbarIfDocked(animateDrop);
    }, 90);
  }
  if (!settings.followCursor || settings.dnd) {
    targetGazeX = 0;
    targetGazeY = 0;
  }
  if (settings.dnd && !prevDnd) {
    hideBubble();
    if (breakPhase === "working") {
      mood = "sleepy";
      moodRevertAt = 0;
    }
  } else if (!settings.dnd && prevDnd && !sleeping && breakPhase === "working") {
    mood = "neutral";
  }
  if (!settings.sysMonitorEnabled) {
    lastSysMetrics = null;
  }
  updateSysMonitorPanel();
}

async function refreshSkins() {
  const seq = ++skinLoadSeq;
  const targetId = settings.activeSkinId || "clawd";
  const nextSkin = await loadSkinById(targetId);
  if (seq !== skinLoadSeq) return;
  activeSkin = nextSkin;
  loadedSkinId = targetId;
  syncBubbleVerticalAnchor();
  if (settings.dockToTaskbar) {
    window.setTimeout(() => void snapToTaskbarIfDocked(false), 60);
  }
}

// Resize canvas cleanly to match DPR
function syncCanvasSize() {
  const rect = petWrap.getBoundingClientRect();
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(120, Math.floor(rect.width * dpr));
  const h = Math.max(100, Math.floor(rect.height * dpr));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
}

// Animation loop (strictly crisp pixel-art, non-overlapping state machine!)
function scheduleNextFrame(delayMs: number) {
  if (!mainWindowVisible || document.hidden) return;
  if (animTimerId !== null || animRafId !== null) return;
  if (delayMs <= 18) {
    animRafId = requestAnimationFrame(animate);
  } else {
    animTimerId = window.setTimeout(() => {
      animTimerId = null;
      if (!mainWindowVisible || document.hidden) return;
      animRafId = requestAnimationFrame(animate);
    }, delayMs);
  }
}

function resumeAnimation() {
  if (!mainWindowVisible || document.hidden) return;
  if (animTimerId !== null) {
    window.clearTimeout(animTimerId);
    animTimerId = null;
  }
  if (animRafId === null) {
    lastFrameAt = performance.now();
    animRafId = requestAnimationFrame(animate);
  }
}

function pauseAnimation() {
  if (animTimerId !== null) {
    window.clearTimeout(animTimerId);
    animTimerId = null;
  }
  if (animRafId !== null) {
    cancelAnimationFrame(animRafId);
    animRafId = null;
  }
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) pauseAnimation();
  else resumeAnimation();
});

function animate(now: number) {
  animRafId = null;
  if (!mainWindowVisible || document.hidden) return;
  syncCanvasSize();

  const dt = Math.min(0.05, Math.max(0.001, (now - lastFrameAt) / 1000));
  lastFrameAt = now;
  const timeSec = now / 1000;

  // Convert legacy jumpUntil impulses into crisp gravity hops
  if (jumpUntil > prevJumpUntil && jumpUntil > now) {
    const dur = jumpUntil - now;
    triggerHop(dur > 750 ? 125 : 102, dur > 750 ? 1 : 0);
  }
  prevJumpUntil = jumpUntil;

  // Smooth gaze interpolation (frame-rate independent)
  const gazeLerp = 1 - Math.exp(-10 * dt);
  currentGazeX += (targetGazeX - currentGazeX) * gazeLerp;
  currentGazeY += (targetGazeY - currentGazeY) * gazeLerp;

  const isAsleep = sleeping || settings.dnd;
  const effectiveCleaning = activityState.isCleaning || now < dropCleanUntil;
  const isMusicActive = activityState.isMusic || activityState.activity === "music";
  const hasLiveActivity =
    effectiveCleaning ||
    activityState.isTyping ||
    isMusicActive ||
    activityState.isWatching ||
    activityState.activity !== "idle" ||
    (settings.watcherEnabled && watcherStatus.active);

  // 3-stage natural blinking (open -> half -> shut -> half -> open)
  if (!isAsleep && breakPhase !== "escalated") {
    if (blinkStartedAt > 0) {
      const elapsed = now - blinkStartedAt;
      if (elapsed < BLINK_HALF_IN_MS) {
        blinkStage = 1;
      } else if (elapsed < BLINK_HALF_IN_MS + BLINK_SHUT_MS) {
        blinkStage = 2;
      } else if (elapsed < BLINK_TOTAL_MS) {
        blinkStage = 1;
      } else {
        blinkStage = 0;
        blinkStartedAt = 0;
        const doubleBlink = Math.random() < 0.2;
        nextBlinkAt = now + (doubleBlink ? 210 : 2500 + Math.random() * 3800);
      }
    } else if (now >= nextBlinkAt) {
      blinkStartedAt = now;
      blinkStage = 1;
    }
  } else {
    blinkStage = 0;
    blinkStartedAt = 0;
  }

  // Revert temporary mood cleanly
  if (moodRevertAt > 0 && now >= moodRevertAt && breakPhase === "working") {
    mood = isAsleep ? "sleepy" : "neutral";
    moodRevertAt = 0;
  }

  // Strictly non-overlapping Idle Mini-Scenes: run ONLY when truly idle (never clash with live activities or breaks!)
  const canRunIdleScene =
    !isAsleep &&
    breakPhase === "working" &&
    moodRevertAt === 0 &&
    !dragStarted &&
    !hasLiveActivity;

  if (canRunIdleScene) {
    if (idleScene !== "none" && now >= idleSceneStartedAt + idleSceneDuration) {
      idleScene = "none";
      idleSceneMidFired = false;
      nextIdleSceneAt = now + 6500 + Math.random() * 6500;
    } else if (idleScene === "none" && now >= nextIdleSceneAt) {
      const candidates = IDLE_SCENE_POOL.filter((s) => s.kind !== lastIdleScene);
      const pick = candidates[Math.floor(Math.random() * candidates.length)];
      idleScene = pick.kind;
      lastIdleScene = pick.kind;
      idleSceneStartedAt = now;
      idleSceneDuration = pick.durationMs;
      idleSceneMidFired = false;
      // Occasional witty remark (~30% chance, respecting global anti-spam cooldown)
      if (Math.random() < 0.32) {
        const s = t();
        const sceneLines: Partial<Record<IdleSceneKind, readonly string[]>> = {
          coffee_break: s.sceneCoffee,
          butterfly_chase: s.sceneButterfly,
          juggling: s.sceneJuggling,
          wave_hello: s.sceneWave,
          nap_pillow: s.sceneNap,
        };
        const pool = sceneLines[pick.kind];
        if (pool) {
          sayReaction({
            key: `scene_${pick.kind}`,
            text: pickPhrase(`scene_${pick.kind}`, pool),
            cooldownMs: 180_000,
            autoHideMs: 2800,
          });
        }
      }
    }
  } else if (idleScene !== "none") {
    idleScene = "none";
    idleSceneMidFired = false;
  }

  // Ambient DOM particles ONLY for states that don't already draw identical canvas VFX
  if (
    !isAsleep &&
    isMusicActive &&
    now - lastMusicNoteAt > 1900
  ) {
    lastMusicNoteAt = now;
    spawnParticle(Math.random() < 0.5 ? "♪" : "♫", "#7dd3fc");
  }
  if (!isAsleep && activityState.isCleaning && now - lastDustAt > 1000) {
    lastDustAt = now;
    spawnParticle(Math.random() < 0.5 ? "✨" : "💨", "#fbbf24");
  }
  if (!isAsleep && activityState.activity === "vibecoding" && now - lastVibeSparkAt > 2600) {
    lastVibeSparkAt = now;
    spawnParticle(Math.random() < 0.5 ? "✨" : "⚡", "#c084fc");
  }

  // Talking animation
  const talkPhase = now < talkUntil ? (Math.floor(now / 120) % 2) + 1 : 0;

  // Decay real-time audio beat impulse & bands when silent
  const audioDecay = Math.exp(-9 * dt);
  beatImpulse *= audioDecay;
  if (now - lastAudioAt > 450) {
    audioLevel *= audioDecay;
    audioBass *= audioDecay;
    for (let i = 0; i < 5; i++) audioBands[i] *= audioDecay;
  }

  // Step crisp pixel gravity hop
  if (hopY < 0 || hopVel < 0) {
    hopVel += 520 * dt;
    hopY += hopVel * dt;
    if (hopY >= 0) {
      hopY = 0;
      hopVel = 0;
      if (hopQueuedCount > 0) {
        hopQueuedCount -= 1;
        hopVel = -92;
      }
    }
  }

  // Determine 2-frame prop animation speed based on current activity
  let animPeriodMs = 450;
  if (effectiveCleaning) animPeriodMs = 190;
  else if (activityState.isTyping) animPeriodMs = 110;
  else if (activityState.activity === "gaming") animPeriodMs = 160;
  else if (activityState.activity === "watching") animPeriodMs = 420;
  else if (activityState.activity === "chatting") animPeriodMs = 320;
  else if (activityState.activity === "reading") animPeriodMs = 900;
  else if (watcherStatus.active) animPeriodMs = 520;
  const animFrame = Math.floor(now / animPeriodMs) % 2;

  // Evaluate active Idle Mini-Scene (pure whole-pixel movement + expressive storyline!)
  const sceneP =
    idleScene !== "none"
      ? Math.max(0, Math.min(1, (now - idleSceneStartedAt) / idleSceneDuration))
      : 0;

  let sceneMood: CompanionMood | null = null;
  let sceneGazeOverride: [number, number] | null = null;
  let targetWalkX = 0;
  let strollDir: -1 | 0 | 1 = 0;
  let butterflyPos: [number, number] | null = null;
  let sceneBodyFrame: BodyFrameHint | null = null;
  let sceneBlush = 0;

  if (idleScene !== "none") {
    switch (idleScene) {
      case "coffee_break": {
        if (sceneP < 0.25) {
          sceneMood = "neutral";
          sceneGazeOverride = [-0.65, 0.35];
          sceneBodyFrame = "base";
        } else if (sceneP < 0.72) {
          sceneMood = "happy";
          sceneBlush = 0.55;
          sceneBodyFrame = Math.floor(now / 420) % 2 === 0 ? "base" : "idle2";
        } else {
          sceneMood = "happy";
          sceneBlush = 0.35;
          sceneBodyFrame = "happy";
          if (!idleSceneMidFired) {
            idleSceneMidFired = true;
            triggerHop(75, 0);
          }
        }
        break;
      }
      case "butterfly_chase": {
        // Butterfly glides smoothly across upper stage (180x158)
        const bx = Math.round(24 + 132 * sceneP + Math.sin(sceneP * Math.PI * 3) * 14);
        const by = Math.round(24 + Math.sin(sceneP * Math.PI * 2.5) * 14);
        butterflyPos = [bx, by];
        // Pet tracks butterfly with eyes & walks slightly underneath it!
        targetWalkX = Math.max(-16, Math.min(16, Math.round((bx - 90) * 0.25)));
        const gx = Math.max(-1, Math.min(1, (bx - (90 + currentWalkX)) / 48));
        const gy = Math.max(-1, Math.min(1, (by - 78) / 48));
        sceneGazeOverride = [gx, gy];
        if (sceneP > 0.45 && sceneP < 0.62) {
          // Keep eyes WIDE OPEN with pupils locked on the butterfly while jumping!
          sceneMood = "surprised";
          sceneBodyFrame = "bounce";
          if (!idleSceneMidFired) {
            idleSceneMidFired = true;
            triggerHop(115, 0);
          }
        } else if (sceneP >= 0.84) {
          sceneMood = "happy";
          sceneBodyFrame = "happy";
        } else {
          sceneMood = "surprised";
          sceneBodyFrame = Math.floor(now / 300) % 2 === 0 ? "base" : "idle2";
        }
        break;
      }
      case "juggling": {
        // Keep eyes OPEN & focused while balls are in the air!
        sceneMood = "focus";
        sceneGazeOverride = [Math.sin(timeSec * 4.8) * 0.65, -0.75];
        sceneBodyFrame = Math.floor(now / 260) % 2 === 0 ? "base" : "idle2";
        break;
      }
      case "stroll": {
        // Walk left -> pause & look -> walk right -> tiny hop -> walk back to center
        if (sceneP < 0.24) {
          const u = sceneP / 0.24;
          targetWalkX = -18 * u;
          strollDir = -1;
          sceneGazeOverride = [-0.8, 0.1];
          sceneBodyFrame = Math.floor(now / 180) % 2 === 0 ? "base" : "idle2";
        } else if (sceneP < 0.36) {
          targetWalkX = -18;
          sceneMood = "thinking";
          sceneGazeOverride = [-0.6, -0.4];
        } else if (sceneP < 0.7) {
          const u = (sceneP - 0.36) / 0.34;
          targetWalkX = -18 + 36 * u;
          strollDir = 1;
          sceneGazeOverride = [0.8, 0.1];
          sceneBodyFrame = Math.floor(now / 180) % 2 === 0 ? "base" : "idle2";
        } else if (sceneP < 0.8) {
          targetWalkX = 18;
          sceneMood = "happy";
          sceneBodyFrame = "happy";
          if (!idleSceneMidFired) {
            idleSceneMidFired = true;
            triggerHop(88, 0);
          }
        } else {
          const u = (sceneP - 0.8) / 0.2;
          targetWalkX = 18 * (1 - u);
          strollDir = -1;
          sceneGazeOverride = [-0.5, 0.1];
          sceneBodyFrame = Math.floor(now / 180) % 2 === 0 ? "base" : "idle2";
        }
        break;
      }
      case "wave_hello": {
        sceneMood = sceneP > 0.55 && sceneP < 0.8 ? "wink" : "happy";
        sceneBlush = 0.5;
        sceneBodyFrame = Math.floor(now / 320) % 2 === 0 ? "happy" : "base";
        if (!idleSceneMidFired && sceneP > 0.18) {
          idleSceneMidFired = true;
          triggerHop(78, 0);
        }
        break;
      }
      case "reading_chill": {
        sceneMood = sceneP > 0.58 && sceneP < 0.72 ? "surprised" : "neutral";
        const lineSweep = ((timeSec * 0.9) % 1) * 1.3 - 0.65;
        sceneGazeOverride = [lineSweep, 0.55];
        sceneBodyFrame = "base";
        break;
      }
      case "gaming_handheld": {
        if (sceneP < 0.8) {
          sceneMood = "focus";
          sceneGazeOverride = [Math.sin(timeSec * 3.5) * 0.25, 0.6];
          sceneBodyFrame = Math.floor(now / 200) % 2 === 0 ? "base" : "idle2";
        } else {
          sceneMood = "excited";
          sceneBodyFrame = "happy";
          if (!idleSceneMidFired) {
            idleSceneMidFired = true;
            triggerHop(98, 1);
          }
        }
        break;
      }
      case "nap_pillow": {
        if (sceneP < 0.82) {
          sceneMood = "sleepy";
          sceneBodyFrame = "sleep";
        } else {
          sceneMood = "yawn";
          sceneBodyFrame = "base";
        }
        break;
      }
    }
  }

  // Smoothly return walkX to targetWalkX
  currentWalkX += (targetWalkX - currentWalkX) * (1 - Math.exp(-8 * dt));

  // Strictly whole-pixel vertical bob & horizontal shake (NO stretch, NO rotate, NO skew!)
  // When standing on the taskbar, keep feet firmly planted instead of floating up and down!
  const idleFloat = settings.dockToTaskbar
    ? 0
    : Math.round(Math.sin(timeSec * (isAsleep ? 1.8 : 2.6)) * (isAsleep ? 1 : 2));
  let bobY = idleFloat + Math.round(hopY);
  let shakeX = 0;

  if (dragStarted) {
    bobY = -3;
  } else if (mood === "dizzy" && moodRevertAt > now) {
    // Crisp gentle whole-pixel dizzy sway (no rubbery stretch!)
    shakeX = Math.round(Math.sin(timeSec * 5.2) * 2);
    bobY = (settings.dockToTaskbar ? 0 : Math.round(Math.cos(timeSec * 4.2) * 1)) + Math.round(hopY);
  } else if (now < shakeUntil) {
    shakeX = Math.round(Math.sin(now / 38) * 3);
  } else if (breakPhase === "escalated") {
    bobY = -Math.round(Math.abs(Math.sin(timeSec * 6)) * 6) + Math.round(hopY);
    shakeX = Math.round(Math.sin(timeSec * 32) * 2);
  } else if (!isAsleep && effectiveCleaning) {
    shakeX = Math.round(Math.sin(timeSec * 6) * 3);
    bobY = (settings.dockToTaskbar ? 0 : -Math.round(Math.abs(Math.sin(timeSec * 6)) * 2)) + Math.round(hopY);
  } else if (
    !isAsleep &&
    settings.audioReactive &&
    (audioLevel > 0.025 || beatImpulse > 0.05) &&
    (isMusicActive || beatImpulse > 0.08)
  ) {
    const energy = Math.min(1, beatImpulse * 0.95 + audioBass * 0.6 + audioLevel * 0.35);
    bobY = -Math.round(energy * 6) + Math.round(hopY);
    shakeX = Math.round(Math.sin(timeSec * 3.2) * 2);
  } else if (!isAsleep && isMusicActive) {
    bobY = -Math.round(Math.max(0, Math.sin(timeSec * 5.2)) * 4) + Math.round(hopY);
    shakeX = Math.round(Math.sin(timeSec * 2.6) * 2);
  } else if (!isAsleep && activityState.isTyping) {
    bobY = (settings.dockToTaskbar ? 0 : -Math.round(Math.abs(Math.sin(timeSec * 14)) * 2)) + Math.round(hopY);
  } else if (strollDir !== 0) {
    // Crisp walking trot step
    bobY = -(Math.floor(now / 140) % 2) * 2 + Math.round(hopY);
  }

  // Strictly non-overlapping effective mood priority
  // Eyes stay OPEN during watching, music, gaming, reading, chatting (never watch movies with closed eyes!)
  const isEatingCursor = now < eatingCursorUntil;
  const isBsod = now < bsodUntil;
  const isOnStrike = now < strikeUntil;

  let effectiveMood: CompanionMood;
  if (isBsod) {
    effectiveMood = "glitch";
  } else if (isFlyingPhysics) {
    effectiveMood = now < flyImpactUntil ? "dizzy" : "surprised";
  } else if (isEatingCursor) {
    effectiveMood = "smug";
  } else if (isOnStrike) {
    effectiveMood = "bored";
  } else if (breakPhase !== "working" || moodRevertAt > 0) {
    effectiveMood = mood;
  } else if (isAsleep) {
    effectiveMood = "sleepy";
  } else if (effectiveCleaning) {
    effectiveMood = "focus";
  } else if (activityState.activity === "gaming") {
    effectiveMood = "neutral";
  } else if (activityState.activity === "vibecoding") {
    effectiveMood = "smug";
  } else if (activityState.activity === "coding") {
    effectiveMood = "focus";
  } else if (activityState.activity === "watching") {
    effectiveMood = "neutral";
  } else if (isMusicActive) {
    effectiveMood = "neutral";
  } else if (sceneMood !== null) {
    effectiveMood = sceneMood;
  } else {
    effectiveMood = "neutral";
  }

  // Blush only when heart or scene explicitly requests blush
  const targetBlush = effectiveMood === "heart" ? 0.85 : sceneBlush;
  blushSmooth += (targetBlush - blushSmooth) * (1 - Math.exp(-8 * dt));

  // Dynamic pupil dilation (S / M / L)
  let pupilSize: "S" | "M" | "L" = "M";
  if (
    effectiveMood === "surprised" ||
    effectiveMood === "angry" ||
    effectiveMood === "glitch" ||
    effectiveMood === "suspicious" ||
    now < shakeUntil
  ) {
    pupilSize = "S";
  } else if (
    effectiveMood === "happy" ||
    effectiveMood === "heart" ||
    effectiveMood === "excited" ||
    effectiveMood === "wink" ||
    activityState.activity === "watching" ||
    activityState.activity === "gaming" ||
    isMusicActive ||
    idleScene === "butterfly_chase"
  ) {
    pupilSize = "L";
  }

  // Clean multi-frame body animation selection
  let bodyFrame: BodyFrameHint = "base";
  if (isAsleep || effectiveMood === "sleepy") {
    bodyFrame = "sleep";
  } else if (effectiveMood === "angry" || breakPhase === "escalated") {
    bodyFrame = Math.floor(now / 220) % 2 === 0 ? "angry" : "bounce";
  } else if (hopY < -3 || dragStarted || isFlyingPhysics) {
    bodyFrame = "bounce";
  } else if (sceneBodyFrame !== null) {
    bodyFrame = sceneBodyFrame;
  } else if (effectiveMood === "heart") {
    bodyFrame = Math.floor(now / 420) % 2 === 0 ? "happy" : "idle2";
  } else if (isMusicActive) {
    bodyFrame = Math.floor(now / 320) % 2 === 0 ? "happy" : "bounce";
  } else {
    const rate = effectiveCleaning || activityState.isTyping ? 220 : 680;
    bodyFrame = Math.floor(now / rate) % 2 === 0 ? "base" : "idle2";
  }

  // Gaze override
  let renderGazeX = currentGazeX;
  let renderGazeY = currentGazeY;
  if (isFlyingPhysics && flyVelNorm) {
    renderGazeX = flyVelNorm[0];
    renderGazeY = flyVelNorm[1];
  } else if (isOnStrike) {
    renderGazeX = -0.95;
    renderGazeY = 0.25;
  } else if (sceneGazeOverride) {
    renderGazeX = sceneGazeOverride[0];
    renderGazeY = sceneGazeOverride[1];
  } else if (!isAsleep && activityState.activity === "reading" && !settings.followCursor) {
    renderGazeX = Math.sin(now / 900) * 0.7;
    renderGazeY = 0.4;
  } else if (effectiveMood === "thinking") {
    renderGazeX = 0.65;
    renderGazeY = -0.55;
  }

  const effectiveTalkPhase = isEatingCursor ? (Math.floor(now / 115) % 2) + 1 : talkPhase;
  const effectiveBlinkStage: 0 | 1 | 2 = isBsod ? 2 : blinkStage;

  const skinToRender = previewDroppedSkin ? previewDroppedSkin.skin : activeSkin;
  if (skinToRender) {
    renderSkinToCanvas(
      ctx,
      skinToRender,
      {
        mood: effectiveMood,
        blinking: effectiveBlinkStage === 2,
        blinkStage: effectiveBlinkStage,
        talkPhase: effectiveTalkPhase,
        gazeX: renderGazeX,
        gazeY: renderGazeY,
        bobY,
        shakeX,
        walkX: Math.round(currentWalkX),
        pupilSize,
        bodyFrame,
        idleScene,
        sceneProgress: sceneP,
        butterflyPos,
        strollDir,
        blushAlpha: blushSmooth,
        glitchIntensity: effectiveMood === "glitch" ? 0.85 : 0,
        pettingLevel: 0,
        vfxTime: timeSec,
        showShadow: !dragStarted,
        showPillow: isAsleep,
        dockedFloor: settings.dockToTaskbar,
        preferSide: preferPropSide,
        activity: isAsleep ? "idle" : effectiveCleaning ? "cleaning" : activityState.activity,
        isTyping: !isAsleep && activityState.isTyping,
        isMusic: !isAsleep && activityState.isMusic,
        isWatching: !isAsleep && activityState.isWatching,
        isCleaning: !isAsleep && effectiveCleaning,
        isInCall: !isAsleep && activityState.isInCall,
        eatingCursor: isEatingCursor,
        flyVel: isFlyingPhysics ? flyVelNorm : null,
        isWatchingTask: !isAsleep && settings.watcherEnabled && watcherStatus.active,
        animFrame,
        audioBands: settings.audioReactive && !isAsleep ? audioBands : undefined,
        equippedAccessory: achievements.equippedAccessory,
      },
      canvas.width,
      canvas.height
    );
  }

  // Adaptive pixel-art FPS cap: ~30 FPS during motion/music, ~24 FPS active, ~6 FPS sleeping/DND
  const fastMotion =
    dragStarted ||
    isFlyingPhysics ||
    hopY < 0 ||
    hopVel < 0 ||
    now < shakeUntil ||
    (settings.audioReactive && !isAsleep && audioLevel > 0.025);
  const frameDelayMs = isAsleep && !fastMotion ? 160 : fastMotion ? 32 : 42;
  scheduleNextFrame(frameDelayMs);
}

// Custom smooth mouse drag + shake-to-dizzy detection!
let pointerDown = false;
let downScreenX = 0;
let downScreenY = 0;
let startWinX = 0;
let startWinY = 0;
let dragStarted = false;
let dragMovePending = false;
let lastTargetX = 0;
let lastTargetY = 0;
let dragVelocitySamples: Array<{ x: number; y: number; t: number }> = [];

petWrap.addEventListener("mousedown", async (e) => {
  if (e.button !== 0) return;
  if ((e.target as HTMLElement).closest("button")) return;
  fallAnimToken++;
  isFlyingPhysics = false;
  flyVelNorm = null;
  pointerDown = true;
  dragStarted = false;
  dragVelocitySamples = [{ x: e.screenX, y: e.screenY, t: performance.now() }];
  downScreenX = e.screenX;
  downScreenY = e.screenY;
  dragLastShakeX = e.screenX;
  dragLastShakeY = e.screenY;
  dragLastDirX = 0;
  dragLastDirY = 0;
  dragShakeHits = [];
  dragDizzyTriggered = false;
  try {
    const pos = await getCurrentWindow().outerPosition();
    startWinX = pos.x;
    startWinY = pos.y;
    lastTargetX = pos.x;
    lastTargetY = pos.y;
  } catch {
    // ignore
  }
});

window.addEventListener("mousemove", (e) => {
  if (!pointerDown) return;
  const dx = e.screenX - downScreenX;
  const dy = e.screenY - downScreenY;
  if (!dragStarted) {
    if (Math.hypot(dx, dy) <= 4) return;
    dragStarted = true;
    void invoke("set_dragging", { dragging: true }).catch(() => {});
  }

  // Detect vigorous shaking while dragging -> makes companion dizzy!
  const now = performance.now();
  dragVelocitySamples.push({ x: e.screenX, y: e.screenY, t: now });
  while (dragVelocitySamples.length > 2 && now - dragVelocitySamples[0].t > 95) {
    dragVelocitySamples.shift();
  }
  const sdx = e.screenX - dragLastShakeX;
  const sdy = e.screenY - dragLastShakeY;
  let reversed = false;
  if (Math.abs(sdx) >= 22) {
    const dirX = Math.sign(sdx);
    if (dragLastDirX !== 0 && dirX !== dragLastDirX) {
      reversed = true;
    }
    dragLastDirX = dirX;
    dragLastShakeX = e.screenX;
  }
  if (Math.abs(sdy) >= 22) {
    const dirY = Math.sign(sdy);
    if (dragLastDirY !== 0 && dirY !== dragLastDirY) {
      reversed = true;
    }
    dragLastDirY = dirY;
    dragLastShakeY = e.screenY;
  }
  if (reversed) {
    dragShakeHits.push(now);
    dragShakeHits = dragShakeHits.filter((ts) => now - ts <= 1400);
    if (dragShakeHits.length >= 4 && !dragDizzyTriggered) {
      dragDizzyTriggered = true;
      idleScene = "none";
      setTemporaryMood("dizzy", 5400);
      if (settings.soundEnabled && !settings.dnd) {
        playPetChirp();
      }
      const s = t();
      sayReaction({
        key: "drag_dizzy",
        badge: s.dizzyBadge,
        text: pickPhrase("dizzy", s.dizzyPhrases),
        cooldownMs: 3000,
        autoHideMs: 4200,
        direct: true,
      });
    }
  }

  const dpr = window.devicePixelRatio || 1;
  lastTargetX = Math.round(startWinX + dx * dpr);
  lastTargetY = Math.round(startWinY + dy * dpr);
  if (!dragMovePending) {
    dragMovePending = true;
    requestAnimationFrame(() => {
      dragMovePending = false;
      if (!dragStarted) return;
      void getCurrentWindow()
        .setPosition(new PhysicalPosition(lastTargetX, lastTargetY))
        .catch(() => {});
    });
  }
});

window.addEventListener("mouseup", () => {
  if (dragStarted) {
    const movedDist = Math.hypot(lastTargetX - startWinX, lastTargetY - startWinY);
    dragStarted = false;
    pointerDown = false;
    void invoke("set_dragging", { dragging: false }).catch(() => {});
    if (settings.dockToTaskbar) {
      // Compute throw velocity from recent cursor samples for 2D bounce physics!
      let vx = 0;
      let vy = 0;
      const nowUp = performance.now();
      const dpr = window.devicePixelRatio || 1;
      if (dragVelocitySamples.length >= 2) {
        const last = dragVelocitySamples[dragVelocitySamples.length - 1];
        const first = dragVelocitySamples[0];
        const dtSec = (last.t - first.t) / 1000;
        if (nowUp - last.t <= 80 && dtSec >= 0.008) {
          vx = ((last.x - first.x) / dtSec) * dpr;
          vy = ((last.y - first.y) / dtSec) * dpr;
        }
      }
      dragVelocitySamples = [];
      void snapToTaskbarIfDocked(true, true, vx, vy);
    } else {
      dragVelocitySamples = [];
      void updateOverlayPlacement();
      void invoke("save_window_position", { x: lastTargetX, y: lastTargetY }).catch(() => {});
    }
    // If dragged far across the screen without getting dizzy, occasionally comment on relocating!
    if (!dragDizzyTriggered && movedDist > 180) {
      const s = t();
      sayReaction({
        key: "drag_move",
        badge: s.dragBadge,
        text: pickPhrase("drag", s.dragPhrases),
        cooldownMs: 45_000,
        autoHideMs: 3000,
        direct: true,
        mood: "surprised",
        moodMs: 1400,
      });
    }
    return;
  }
async function leapAwayAcrossMonitor() {
  try {
    const win = getCurrentWindow();
    const [pos, size, mon] = await Promise.all([
      win.outerPosition(),
      win.outerSize(),
      currentMonitor(),
    ]);
    const dpr = window.devicePixelRatio || 1;
    const monLeft = mon ? mon.position.x : 0;
    const monTop = mon ? mon.position.y : 0;
    const monW = mon ? mon.size.width : window.screen.availWidth * dpr;
    const monH = mon ? mon.size.height : window.screen.availHeight * dpr;
    const minX = monLeft + Math.round(16 * dpr);
    const maxX = Math.max(minX, monLeft + monW - size.width - Math.round(16 * dpr));
    const minY = monTop + Math.round(16 * dpr);
    const maxY = Math.max(minY, monTop + monH - size.height - Math.round(52 * dpr));

    // Jump toward the opposite side horizontally with a playful vertical hop (stays on taskbar when docked!)
    const midX = monLeft + monW / 2;
    const dirX = pos.x + size.width / 2 > midX ? -1 : 1;
    const jumpX = Math.round((240 + Math.random() * 200) * dpr) * dirX;
    const jumpY = Math.round((Math.random() - 0.5) * 220 * dpr);
    const nextX = Math.max(minX, Math.min(maxX, pos.x + jumpX));
    let nextY = Math.max(minY, Math.min(maxY, pos.y + jumpY));
    if (settings.dockToTaskbar) {
      const geo = await computeDockedGeometry();
      if (geo) nextY = geo.dockedWinY;
    }
    await win.setPosition(new PhysicalPosition(nextX, nextY));
    void updateOverlayPlacement();
  } catch {
    // ignore
  }
}

async function triggerPokePunishment() {
  const s = t();
  const now = performance.now();
  recentPokeTimes = [];
  const pool: PunishmentKind[] = ["eat_cursor", "runaway", "tiny", "bsod", "strike", "meltdown"];
  const choices = pool.filter((k) => k !== lastPunishmentKind);
  const pick = choices[Math.floor(Math.random() * choices.length)];
  lastPunishmentKind = pick;

  if (settings.soundEnabled && !settings.dnd) {
    playBreakChime(true);
  }

  switch (pick) {
    case "eat_cursor": {
      eatingCursorUntil = now + 3500;
      jumpUntil = now + 450;
      spawnParticle("😈", "#fbbf24");
      showBubble({
        kind: "chat",
        badge: s.punishBadge,
        text: s.punishEatStart,
        autoHideMs: 3600,
      });
      try {
        const win = getCurrentWindow();
        const [pos, size, mon] = await Promise.all([
          win.outerPosition(),
          win.outerSize(),
          currentMonitor(),
        ]);
        const dpr = window.devicePixelRatio || 1;
        const mouthX = Math.round(pos.x + size.width * 0.5);
        const mouthY = Math.round(pos.y + size.height * 0.86);
        const monCenter = mon ? mon.position.x + mon.size.width / 2 : mouthX;
        const spitDx = mouthX > monCenter ? -Math.round(160 * dpr) : Math.round(160 * dpr);
        void invoke("eat_cursor", { mouthX, mouthY, spitDx, durationMs: 3500 }).catch(() => {});
      } catch {
        // ignore
      }
      window.setTimeout(() => {
        if (breakPhase === "working" && !settings.dnd) {
          setTemporaryMood("smug", 2400);
          showBubble({
            kind: "chat",
            badge: s.punishBadge,
            text: s.punishEatSpit,
            autoHideMs: 3600,
          });
        }
      }, 3650);
      break;
    }
    case "runaway": {
      runawayUntil = now + 6500;
      setTemporaryMood("angry", 6500);
      jumpUntil = now + 600;
      spawnParticle("💨", "#38bdf8");
      await leapAwayAcrossMonitor();
      showBubble({
        kind: "chat",
        badge: s.punishBadge,
        text: s.punishRunaway,
        autoHideMs: 4200,
      });
      break;
    }
    case "tiny": {
      const savedScale = settings.scale;
      const tinyScale = Math.max(0.55, Math.min(0.68, savedScale * 0.52));
      setTemporaryMood("smug", 6200);
      spawnParticle("🔬", "#38bdf8");
      void invoke("set_temp_scale", { scale: tinyScale }).catch(() => {});
      if (settings.dockToTaskbar) {
        window.setTimeout(() => void snapToTaskbarIfDocked(false, false), 90);
      }
      showBubble({
        kind: "chat",
        badge: s.punishBadge,
        text: s.punishTiny,
        autoHideMs: 5600,
      });
      window.setTimeout(() => {
        void invoke("set_temp_scale", { scale: settings.scale }).catch(() => {});
        if (settings.dockToTaskbar) {
          window.setTimeout(() => void snapToTaskbarIfDocked(false, false), 90);
        } else {
          void updateOverlayPlacement();
        }
        if (breakPhase === "working" && !settings.dnd) {
          showBubble({
            kind: "chat",
            badge: s.punishBadge,
            text: s.punishTinyBack,
            autoHideMs: 3200,
          });
        }
      }, 6000);
      break;
    }
    case "bsod": {
      bsodUntil = now + 5600;
      shakeUntil = now + 600;
      spawnParticle("💀", "#93c5fd");
      showBubble({
        kind: "chat",
        badge: s.punishBsodBadge,
        text: s.punishBsod,
        bsod: true,
        autoHideMs: 5500,
      });
      window.setTimeout(() => {
        if (breakPhase === "working" && !settings.dnd) {
          setTemporaryMood("suspicious", 2400);
          showBubble({
            kind: "chat",
            badge: s.punishBadge,
            text: s.punishBsodReboot,
            autoHideMs: 3400,
          });
        }
      }, 5750);
      break;
    }
    case "strike": {
      strikeUntil = now + 10000;
      spawnParticle("🪧", "#fbbf24");
      showBubble({
        kind: "chat",
        badge: s.punishBadge,
        text: s.punishStrike,
        autoHideMs: 5000,
      });
      window.setTimeout(() => {
        if (breakPhase === "working" && !settings.dnd) {
          setTemporaryMood("smug", 2200);
          showBubble({
            kind: "chat",
            badge: s.punishBadge,
            text: s.punishStrikeEnd,
            autoHideMs: 3200,
          });
        }
      }, 10100);
      break;
    }
    case "meltdown": {
      setTemporaryMood("glitch", 4200);
      shakeUntil = now + 4000;
      jumpUntil = now + 900;
      for (const [sym, col] of [
        ["💢", "#ef4444"],
        ["⚡", "#facc15"],
        ["🔥", "#fb923c"],
        ["💥", "#f87171"],
      ]) {
        spawnParticle(sym, col);
      }
      showBubble({
        kind: "chat",
        badge: s.punishBadge,
        text: s.punishMeltdown,
        escalated: true,
        autoHideMs: 4400,
      });
      break;
    }
  }
}

  if (pointerDown) {
    const now = performance.now();
    // Ignore pokes while sleeping/dead in BSOD, on strike, or chomping cursor
    if (now < bsodUntil || now < strikeUntil || now < eatingCursorUntil) {
      pointerDown = false;
      dragStarted = false;
      return;
    }
    // If currently in Runaway mode, leap away again!
    if (now < runawayUntil) {
      pointerDown = false;
      dragStarted = false;
      spawnParticle("💨", "#38bdf8");
      void leapAwayAcrossMonitor();
      return;
    }

    idleScene = "none";
    recentPokeTimes.push(now);
    recentPokeTimes = recentPokeTimes.filter((ts) => now - ts <= 8000);
    const clickCount = recentPokeTimes.length;

    // 8+ rapid clicks within 8s -> trigger rare Easter-Egg Punishment!
    if (clickCount >= 8 && breakPhase === "working") {
      pointerDown = false;
      dragStarted = false;
      void triggerPokePunishment();
      return;
    }

    const isWarning = clickCount >= 5;
    const isSpamPoke = clickCount >= 3;
    const pokeMood = isSpamPoke ? "angry" : POKE_MOODS[Math.floor(Math.random() * POKE_MOODS.length)];
    setTemporaryMood(pokeMood, isSpamPoke ? 3200 : 2400);
    shakeUntil = now + (isWarning ? 620 : isSpamPoke ? 520 : 340);
    triggerBlinkNow(now);
    const [sym, col] = POKE_PARTICLES[Math.floor(Math.random() * POKE_PARTICLES.length)];
    spawnParticle(sym, col);
    if (settings.soundEnabled && !settings.dnd) {
      playPetChirp();
    }
    if (breakPhase === "working") {
      const s = t();
      const phrase = isWarning
        ? pickPhrase("pokeWarning", s.pokeWarningPhrases)
        : isSpamPoke
          ? pickPhrase("pokeSpam", s.pokeSpamPhrases)
          : pickPhrase("poke", s.pokePhrases);
      showBubble({ kind: "chat", text: phrase, autoHideMs: 3000 });
    }
  }
  pointerDown = false;
  dragStarted = false;
});

// Right-click opens compact Pixel Hub (Notifications + Clipboard History + Settings button)
petWrap.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  if (hubVisible) {
    closeHub();
  } else {
    openHub();
  }
});

hubTabNotifsEl.addEventListener("click", () => {
  hubTab = "notifs";
  renderHubList();
});

hubTabStatsEl.addEventListener("click", () => {
  hubTab = "stats";
  renderHubList();
});
hubTabTypingEl.addEventListener("click", () => {
  hubTab = "typing";
  renderHubList();
});
hubTabClipEl.addEventListener("click", () => {
  hubTab = "clip";
  renderHubList();
});

hubSettingsEl.addEventListener("click", () => {
  closeHub();
  void invoke("open_settings").catch(() => {});
});

hubCloseEl.addEventListener("click", () => closeHub());

hubClearEl.addEventListener("click", () => {
  if (hubTab === "notifs") {
    notifHistory.length = 0;
  } else {
    clipHistory.length = 0;
  }
  renderHubList();
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && hubVisible) {
    closeHub();
  }
});

// Resizable Right-Click Pixel Hub (edges & corners, remembered in settings.json!)
let lastMaxVisibleHubCssW = 460;
let hubResizingDir: string | null = null;
let hubResizeStartX = 0;
let hubResizeStartY = 0;
let hubResizeStartW = 0;
let hubResizeStartH = 0;
let hubResizeCurW = 0;
let hubResizeCurH = 0;

pixelHubEl.querySelectorAll<HTMLElement>(".hub-resize").forEach((handle) => {
  handle.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    hubResizingDir = handle.dataset.resize ?? "sw";
    hubResizeStartX = e.screenX;
    hubResizeStartY = e.screenY;
    hubResizeStartW = pixelHubEl.offsetWidth;
    hubResizeStartH = pixelHubEl.offsetHeight;
    hubResizeCurW = hubResizeStartW;
    hubResizeCurH = hubResizeStartH;
    pixelHubEl.classList.add("resizing");
    void invoke("set_dragging", { dragging: true }).catch(() => {});
  });
});

window.addEventListener("mousemove", (e) => {
  if (!hubResizingDir) return;
  const dx = e.screenX - hubResizeStartX;
  const dy = e.screenY - hubResizeStartY;
  const maxW = Math.max(210, Math.min(Math.floor(window.innerWidth * 0.96), lastMaxVisibleHubCssW));
  const maxH = Math.max(150, Math.floor(window.innerHeight * 0.66));

  let nextW = hubResizeStartW;
  let nextH = hubResizeStartH;

  if (hubResizingDir.includes("w")) {
    nextW = hubResizeStartW - dx;
  } else if (hubResizingDir.includes("e")) {
    nextW = hubResizeStartW + dx;
  }

  if (hubResizingDir.includes("n")) {
    nextH = hubResizeStartH - dy;
  } else if (hubResizingDir.includes("s")) {
    nextH = hubResizeStartH + dy;
  }

  hubResizeCurW = Math.round(Math.max(210, Math.min(maxW, nextW)));
  hubResizeCurH = Math.round(Math.max(130, Math.min(maxH, nextH)));
  pixelHubEl.style.setProperty("--hub-w", `${hubResizeCurW}px`);
  pixelHubEl.style.setProperty("--hub-h", `${hubResizeCurH}px`);
  void updateOverlayPlacement();
});

window.addEventListener("mouseup", () => {
  if (!hubResizingDir) return;
  hubResizingDir = null;
  pixelHubEl.classList.remove("resizing");
  void invoke("set_dragging", { dragging: false }).catch(() => {});
  void updateOverlayPlacement();
  const next = {
    ...settings,
    hubWidth: hubResizeCurW,
    hubHeight: hubResizeCurH,
  };
  settings = next;
  void invoke("update_settings", { newSettings: next }).catch(() => {});
});

// Ctrl + Wheel resizes companion
window.addEventListener(
  "wheel",
  (e) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    const delta = e.deltaY < 0 ? 0.1 : -0.1;
    const nextScale = Math.round(Math.max(0.5, Math.min(2.5, settings.scale + delta)) * 10) / 10;
    if (nextScale !== settings.scale) {
      const next = { ...settings, scale: nextScale };
      settings = next;
      void invoke("update_settings", { newSettings: next });
    }
  },
  { passive: false }
);

bubbleCopyEl.addEventListener("click", async (e) => {
  e.stopPropagation();
  const selText = window.getSelection()?.toString().trim() ?? "";
  const toCopy = selText || currentBubbleCopyText || bubbleTextEl.textContent || "";
  if (!toCopy) return;
  try {
    await invoke("copy_to_clipboard", { text: toCopy });
  } catch {
    try {
      await navigator.clipboard.writeText(toCopy);
    } catch {
      return;
    }
  }
  bubbleCopyEl.classList.add("copied");
  bubbleCopyEl.innerHTML = BUBBLE_ICON_CHECK;
  bubbleCopyEl.title = t().copiedTooltip;
  if (bubbleCopyResetTimer !== null) {
    window.clearTimeout(bubbleCopyResetTimer);
  }
  bubbleCopyResetTimer = window.setTimeout(() => {
    bubbleCopyResetTimer = null;
    bubbleCopyEl.classList.remove("copied");
    bubbleCopyEl.innerHTML = BUBBLE_ICON_COPY;
    bubbleCopyEl.title = t().copyTooltip;
  }, 1200);
});

bubbleCloseEl.addEventListener("click", (e) => {
  e.stopPropagation();
  hideBubble();
});

bubbleEl.addEventListener("mouseenter", () => {
  bubbleHovered = true;
  if (bubbleHideTimer !== null) {
    window.clearTimeout(bubbleHideTimer);
    bubbleHideTimer = null;
  }
});

bubbleEl.addEventListener("mouseleave", () => {
  bubbleHovered = false;
  if (bubbleKind !== "none" && bubbleAutoHideMs > 0 && bubbleHideTimer === null) {
    const resumeMs = Math.min(bubbleAutoHideMs, 2200);
    bubbleHideTimer = window.setTimeout(() => {
      hideBubble();
    }, resumeMs);
  }
});

bubbleEl.addEventListener("mousedown", (e) => {
  bubbleDownX = e.clientX;
  bubbleDownY = e.clientY;
});

bubbleEl.addEventListener("click", (e) => {
  const target = e.target as HTMLElement | null;
  if (target?.closest("button")) return;

  // Do not switch apps or close bubble when user is dragging/selecting text to copy
  const moved = Math.hypot(e.clientX - bubbleDownX, e.clientY - bubbleDownY);
  const selected = window.getSelection()?.toString().trim() ?? "";
  if (moved >= 4 || selected.length > 0) return;

  if (bubbleKind === "notification" && activeNotifTarget) {
    const { primaryId, appName } = activeNotifTarget;
    hideBubble();
    void invoke("activate_notification_app", { primaryId, appName }).catch(() => {});
  } else if (bubbleKind === "achievement") {
    hideBubble();
    void invoke("open_settings", { tab: "achievements" }).catch(() => {});
  } else if (bubbleKind === "chat" && chatBubbleHubTab) {
    const tab = chatBubbleHubTab;
    hideBubble();
    openHub(tab);
  }
});
btnBreakDone.addEventListener("click", async () => {
  if (bubbleKind === "update" && pendingUpdateDownloadUrl) {
    const url = pendingUpdateDownloadUrl;
    pendingUpdateDownloadUrl = null;
    btnBreakDone.textContent = t().btnInstallingUpdate;
    void invoke("install_update", { downloadUrl: url }).catch(() => hideBubble());
    return;
  }
  if (bubbleKind === "drop_skin" && previewDroppedSkin) {
    const { skin, rawJson } = previewDroppedSkin;
    previewDroppedSkin = null;
    try {
      const savedId = await invoke<string>("save_custom_skin", { id: skin.id, rawJson });
      const next = { ...settings, activeSkinId: savedId };
      await invoke("update_settings", { newSettings: next });
      await refreshSkins();
      setTemporaryMood("happy", 2400);
      spawnParticle("✨", "#4ade80");
    } catch {
      // ignore
    }
    hideBubble();
    return;
  }
  if (bubbleKind === "drop_trash" && pendingTrashPaths) {
    const pathsToTrash = pendingTrashPaths;
    pendingTrashPaths = null;
    hideBubble();
    try {
      const res = await invoke<{ count: number; firstName: string }>("confirm_trash_files", {
        paths: pathsToTrash,
      });
      if (res.count > 0) {
        dropCleanUntil = performance.now() + 4500;
        achievements.stats.dropsEaten += 1;
        checkAndSaveAchievements(true);
        setTemporaryMood("happy", 2600);
        jumpUntil = performance.now() + 480;
        spawnParticle("😋", "#fbbf24");
        spawnParticle("✨", "#4ade80");
        if (settings.soundEnabled && !settings.dnd) {
          playPetChirp();
        }
        if (breakPhase === "working" && !settings.dnd) {
          const s = t();
          showBubble({
            kind: "chat",
            badge: s.dropTrashBadge,
            text: res.count === 1 ? s.dropTrashOne(res.firstName) : s.dropTrashMany(res.count),
            autoHideMs: 3600,
          });
        }
      }
    } catch {
      // ignore
    }
    return;
  }
  resetBreakTimer(true);
});
btnBreakSnooze.addEventListener("click", () => {
  if (bubbleKind === "update" || bubbleKind === "drop_skin" || bubbleKind === "drop_trash") {
    hideBubble();
    return;
  }
  snoozeBreak();
});

// Mini-player hover & controls
stageEl.addEventListener("mouseenter", () => {
  if (hoverLeaveTimer !== null) {
    window.clearTimeout(hoverLeaveTimer);
    hoverLeaveTimer = null;
  }
  stageHovered = true;
  updateMiniPlayer();
});

stageEl.addEventListener("mouseleave", () => {
  hoverLeaveTimer = window.setTimeout(() => {
    stageHovered = false;
    updateMiniPlayer();
  }, 180);
});

mpPrevBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  void invoke("media_control", { action: "prev" }).catch(() => {});
});
mpToggleBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  void invoke("media_control", { action: "toggle" }).catch(() => {});
});
mpNextBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  void invoke("media_control", { action: "next" }).catch(() => {});
});

async function runAutoUpdateCheck() {
  if (!settings.autoCheckUpdates || settings.dnd || breakPhase !== "working") return;
  try {
    const info = await invoke<{
      currentVersion: string;
      latestVersion: string;
      hasUpdate: boolean;
      downloadUrl: string | null;
    }>("check_for_updates");
    if (info.hasUpdate && info.downloadUrl) {
      pendingUpdateDownloadUrl = info.downloadUrl;
      const s = t();
      setTemporaryMood("excited", 3000);
      jumpUntil = performance.now() + 550;
      spawnParticle("★", "#50a8eb");
      showBubble({
        kind: "update",
        badge: s.updateBubbleBadge,
        text: s.updateAvailable(info.latestVersion),
        actions: true,
        primaryLabel: s.btnUpdateNow,
        secondaryLabel: s.btnUpdateLater,
      });
    }
  } catch {
    // Silent fail for background auto-update checks
  }
}

async function init() {
  try {
    const initial = await invoke<AppSettings>("get_settings");
    activeSkin = await loadSkinById(initial.activeSkinId || "clawd");
    loadedSkinId = initial.activeSkinId || "clawd";
    applySettings(initial);
    resumeAnimation();
    void updateOverlayPlacement();
    if (settings.dockToTaskbar) {
      window.setTimeout(() => void snapToTaskbarIfDocked(false, false), 140);
    }
    const loadedAch = await invoke<AchievementsData>("get_achievements");
    achievements = {
      stats: { ...DEFAULT_ACHIEVEMENTS.stats, ...loadedAch.stats },
      unlocked: loadedAch.unlocked ?? [],
      equippedAccessory: loadedAch.equippedAccessory ?? null,
    };
  } catch (err) {
    console.error("Failed to load initial settings/skins:", err);
    activeSkin = await loadSkinById("clawd").catch(() => null);
    resumeAnimation();
  }
  await loadDailyStats();

  await listen<string>("screenshot-done", (event) => {
    if (settings.dnd || breakPhase !== "working") return;
    const s = t();
    setTemporaryMood("happy", 2000);
    spawnParticle("📸", "#38bdf8");
    showBubble({
      kind: "chat",
      text: event.payload === "saved" ? s.shotSavedBubble : s.shotCopiedBubble,
      autoHideMs: 2600,
    });
  });

  await listen<{ keys: number; durationMs: number }>("typing-session", (event) => {
    const { cpm, isRecord } = recordTypingSession(event.payload.keys, event.payload.durationMs);
    if (hubVisible && hubTab === "typing") renderHubList();
    if (isRecord && !settings.dnd && breakPhase === "working" && bubbleKind === "none") {
      const s = t();
      setTemporaryMood("happy", 2600);
      spawnParticle("⚡", "#fbbf24");
      showBubble({
        kind: "chat",
        badge: s.typingRecordBadge,
        text: s.typingRecordText(cpm),
        clickable: true,
        autoHideMs: 5000,
      });
      chatBubbleHubTab = "typing";
    }
  });

  // Global cursor gaze tracking
  await listen<{
    x: number;
    y: number;
    winX: number;
    winY: number;
    winW: number;
    winH: number;
  }>("cursor-moved", (event) => {
    if (!settings.followCursor || sleeping || settings.dnd) return;
    const { x, y, winX, winY, winW, winH } = event.payload;
    const centerX = winX + winW / 2;
    const centerY = winY + winH * 0.82;
    const dx = x - centerX;
    const dy = y - centerY;
    const normDist = 360;
    const nextGazeX = Math.max(-1, Math.min(1, dx / normDist));
    const nextGazeY = Math.max(-1, Math.min(1, dy / normDist));
    // Trigger natural blink occasionally when gaze darts sharply across sides
    if (Math.abs(nextGazeX - prevTargetGazeX) > 0.95 && Math.random() < 0.35) {
      triggerBlinkNow(performance.now());
    }
    prevTargetGazeX = nextGazeX;
    targetGazeX = nextGazeX;
    targetGazeY = nextGazeY;
  });

  // 1-second idle & break timer tick
  await listen<{ idleMs: number; fullscreen: boolean }>("idle-tick", (event) => {
    const idleSec = event.payload.idleMs / 1000;
    const idleResetSec = settings.idleResetMin * 60;

    recordTick(idleSec);
    if (hubVisible && hubTab === "stats" && Math.floor(performance.now() / 1000) % 30 === 0) {
      renderHubList();
    }
    if (
      bubbleKind === "none" &&
      !hubVisible &&
      !settings.dnd &&
      breakPhase === "working" &&
      idleSec < 30 &&
      isSummaryDue(settings.dailySummaryEnabled !== false, settings.dailySummaryTime || "18:00")
    ) {
      const s = t();
      const lang = settings.language === "en" ? "en" : "ru";
      const today = getDailyStats().today;
      markSummaryShown();
      showBubble({
        kind: "chat",
        badge: s.summaryBadge,
        text: s.summaryText(
          formatDuration(today.workSec, lang),
          formatDuration(today.restSec, lang),
          today.breaks,
          avgCpm(today)
        ),
        clickable: true,
        autoHideMs: 15000,
      });
      chatBubbleHubTab = "stats";
    }

    // Sleep mode after 90 seconds of inactivity
    if (mainWindowVisible && !document.hidden && animTimerId === null && animRafId === null) {
      resumeAnimation();
    }
    const nowSleeping = idleSec >= 90;
    if (nowSleeping !== sleeping) {
      sleeping = nowSleeping;
      if (sleeping && breakPhase === "working") {
        mood = "sleepy";
      } else if (!sleeping && breakPhase === "working") {
        mood = "neutral";
      }
      updateSysMonitorPanel();
    }

    if (idleSec >= idleResetSec) {
      // User actually stepped away!
      if (activeWorkSec >= 60 || breakPhase !== "working") {
        wasAwayForBreak = true;
      }
      activeWorkSec = 0;
      if (breakPhase !== "working") {
        breakPhase = "working";
        hideBubble();
      }
      return;
    }

    // User just returned after stepping away
    if (wasAwayForBreak && idleSec < 5) {
      resetBreakTimer(true);
      return;
    }

    if (settings.dnd) return;

    // Count active time at PC, accumulate achievement stats, and check duration-based action chains
    if (idleSec < 60) {
      activeWorkSec += 1;
      achievements.stats.totalActiveSec += 1;
      const nowMs = performance.now();
      const s = t();
      const hr = new Date().getHours();
      if (hr >= 0 && hr < 5) {
        achievements.stats.nightWorkSec += 1;
        if (activeWorkSec > 180) {
          sayReaction({
            key: "night_owl",
            badge: s.nightBadge,
            text: pickPhrase("nightOwl", s.nightOwlPhrases),
            cooldownMs: 25 * 60_000,
            autoHideMs: 4200,
          });
        }
      }
      if (activityState.isMusic || activityState.activity === "music") {
        achievements.stats.musicSec += 1;
      }
      if (activityState.activity === "vibecoding") {
        achievements.stats.vibeSec += 1;
      }

      // Track coding / fun streaks for cross-activity transition combos
      const curAct = activityState.activity;
      if (curAct === "coding" || curAct === "vibecoding") {
        lastCodingAt = nowMs;
        codingStreakSec += 1;
      } else if (nowMs - lastCodingAt > 120_000) {
        codingStreakSec = 0;
      }
      if (curAct === "watching" || curAct === "gaming") {
        lastFunAt = nowMs;
        funStreakSec += 1;
      } else if (nowMs - lastFunAt > 120_000) {
        funStreakSec = 0;
      }

      // Sustained typing burst reaction (16+ seconds of continuous typing)
      if (activityState.isTyping) {
        typingStreakSec += 1;
        if (typingStreakSec >= 16) {
          typingStreakSec = 0;
          sayReaction({
            key: "typing_burst",
            badge: s.typingBadge,
            text: pickPhrase("typingBurst", s.typingBurstPhrases),
            cooldownMs: 5 * 60_000,
            autoHideMs: 3600,
          });
        }
      } else {
        typingStreakSec = 0;
      }

      // Long single-activity marathon combos
      const normalizedAct = curAct === "vibecoding" ? "coding" : curAct;
      if (normalizedAct === trackedStreakAct) {
        currentActStreakSec += 1;
        if (normalizedAct === "watching" && currentActStreakSec >= 18 * 60) {
          currentActStreakSec = 0;
          sayReaction({
            key: "long_watch",
            badge: s.watchingBadge,
            text: pickPhrase("longWatch", s.comboLongWatch),
            cooldownMs: 20 * 60_000,
            autoHideMs: 4200,
          });
        } else if (normalizedAct === "coding" && currentActStreakSec >= 30 * 60) {
          currentActStreakSec = 0;
          sayReaction({
            key: "long_code",
            badge: s.codingBadge,
            text: pickPhrase("longCode", s.comboLongCode),
            cooldownMs: 25 * 60_000,
            autoHideMs: 4200,
          });
        } else if (normalizedAct === "gaming" && currentActStreakSec >= 20 * 60) {
          currentActStreakSec = 0;
          sayReaction({
            key: "long_game",
            badge: s.gamingBadge,
            text: pickPhrase("longGame", s.comboLongGame),
            cooldownMs: 20 * 60_000,
            autoHideMs: 4200,
          });
        }
      } else {
        trackedStreakAct = normalizedAct;
        currentActStreakSec = 0;
      }

      // Rare spontaneous shower-thought / easter egg (subtle, 25 min cooldown, never during calls)
      if (activeWorkSec > 0 && activeWorkSec % 60 === 0 && Math.random() < 0.08) {
        sayReaction({
          key: "easter_egg_thought",
          badge: s.thoughtBadge,
          text: pickPhrase("easterEgg", s.easterEggPhrases),
          cooldownMs: 25 * 60_000,
          autoHideMs: 4600,
          mood: "wink",
          moodMs: 2200,
        });
      }

      statsDirtySec += 1;
      checkAndSaveAchievements(statsDirtySec >= 30);
    }

    const limitSec = settings.breakIntervalMin * 60;
    if (breakPhase === "working" && activeWorkSec >= limitSec) {
      triggerBreakReminder(false);
    } else if (breakPhase === "reminding" && reminderStartedAt > 0) {
      const elapsedSinceRem = (Date.now() - reminderStartedAt) / 1000;
      if (elapsedSinceRem >= settings.escalateAfterMin * 60) {
        triggerBreakReminder(true);
      }
    }
  });

  await listen<ActivityState>("activity-changed", (event) => {
    const prevCleaning = activityState.isCleaning;
    const prevAct = activityState.activity;
    const prevMusic = activityState.isMusic;
    const prevApp = activityState.appName;
    activityState = event.payload;
    updateMiniPlayer();
    const s = t();
    const now = performance.now();

    if (activityState.isCleaning && !prevCleaning) {
      achievements.stats.cleanCount += 1;
      checkAndSaveAchievements(true);
    }

    // Active Call join / end reactions (headset mic prop + stays polite during calls!)
    if (activityState.isInCall && !wasInCall) {
      wasInCall = true;
      callStartedAt = now;
      sayReaction({
        key: "call_join",
        badge: s.callBadge,
        text: pickPhrase("callJoin", s.callJoinPhrases),
        cooldownMs: 3 * 60_000,
        autoHideMs: 4200,
        direct: true,
        mood: "wink",
        moodMs: 2200,
      });
    } else if (!activityState.isInCall && wasInCall) {
      wasInCall = false;
      const callDur = now - callStartedAt;
      if (callDur >= 30_000) {
        sayReaction({
          key: "call_end",
          badge: s.callBadge,
          text: pickPhrase("callEnd", s.callEndPhrases),
          cooldownMs: 3 * 60_000,
          autoHideMs: 4200,
          direct: true,
          mood: "happy",
          moodMs: 2400,
        });
      }
    }

    const appLower = activityState.appName.toLowerCase();
    const titleLower = activityState.windowTitle.toLowerCase();
    const act = activityState.activity;

    // Track rapid Alt-Tab / app switching bursts
    if (activityState.appName && activityState.appName !== prevApp && activityState.appName !== lastTrackedAppName) {
      lastTrackedAppName = activityState.appName;
      recentAppSwitches.push(now);
      while (recentAppSwitches.length > 0 && now - recentAppSwitches[0] > 25_000) {
        recentAppSwitches.shift();
      }
      if (recentAppSwitches.length >= 6) {
        recentAppSwitches.length = 0;
        if (
          sayReaction({
            key: "combo_window_spam",
            badge: s.comboBadge,
            text: pickPhrase("comboWindowSpam", s.comboWindowSpam),
            cooldownMs: 4 * 60_000,
            autoHideMs: 3800,
            mood: "dizzy",
            moodMs: 2200,
          })
        ) {
          return;
        }
      }
    }

    if (breakPhase !== "working" || settings.dnd || sleeping) return;

    const recentlyCoded = lastCodingAt > 0 && now - lastCodingAt <= 95_000;
    const recentlyCodedLong = recentlyCoded && codingStreakSec >= 30;
    const recentlyHadFun = lastFunAt > 0 && now - lastFunAt <= 95_000 && funStreakSec >= 40;

    // 1. Cleaning / Recycle Bin (special combo if user just deleted files right after coding!)
    if (activityState.isCleaning && !prevCleaning) {
      if (recentlyCoded) {
        sayReaction({
          key: "combo_code_trash",
          badge: s.cleaningBadge,
          text: pickPhrase("comboCodeToTrash", s.comboCodeToTrash),
          cooldownMs: 90_000,
          autoHideMs: 3600,
          direct: true,
        });
      } else {
        sayReaction({
          key: "cleaning",
          badge: s.cleaningBadge,
          text: pickPhrase("cleaning", s.cleaningPhrases),
          cooldownMs: 30_000,
          autoHideMs: 3400,
          direct: true,
        });
      }
      return;
    }

    // 2. Notification -> immediately jumped to chat!
    if (act === "chatting" && prevAct !== "chatting" && lastNotifAt > 0 && now - lastNotifAt <= 14_000) {
      lastNotifAt = 0;
      if (
        sayReaction({
          key: "combo_notif_chat",
          badge: s.comboBadge,
          text: pickPhrase("comboNotifToChat", s.comboNotifToChat),
          cooldownMs: 3 * 60_000,
          autoHideMs: 3600,
          mood: "smug",
          moodMs: 2200,
        })
      ) {
        return;
      }
    }

    // 3. Coding -> Docs / GitHub / StackOverflow lookup combo
    const isDocsTitle =
      titleLower.includes("stackoverflow") ||
      titleLower.includes("stack overflow") ||
      titleLower.includes("github") ||
      titleLower.includes("mdn ") ||
      titleLower.includes("docs.") ||
      titleLower.includes("crates.io") ||
      titleLower.includes("npmjs");
    if (recentlyCoded && isDocsTitle && act !== "coding" && act !== "vibecoding") {
      if (
        sayReaction({
          key: "combo_code_docs",
          badge: s.comboBadge,
          text: pickPhrase("comboCodeToDocs", s.comboCodeToDocs),
          cooldownMs: 5 * 60_000,
          autoHideMs: 3800,
          mood: "thinking",
          moodMs: 2400,
        })
      ) {
        return;
      }
    }

    // 4. Cross-activity transition combos (Code <-> Watch / Game / Chat)
    if (act === "watching" && prevAct !== "watching") {
      if (recentlyCodedLong) {
        codingStreakSec = 0;
        sayReaction({
          key: "combo_code_watch",
          badge: s.comboBadge,
          text: pickPhrase("comboCodeToWatch", s.comboCodeToWatch),
          cooldownMs: 4 * 60_000,
          autoHideMs: 3800,
          mood: "smug",
          moodMs: 2400,
        });
      } else {
        sayReaction({
          key: "enter_watching",
          badge: s.watchingBadge,
          text: pickPhrase("watching", s.watchingPhrases),
          cooldownMs: 6 * 60_000,
          autoHideMs: 3400,
        });
      }
      return;
    }

    if (act === "gaming" && prevAct !== "gaming") {
      if (recentlyCodedLong) {
        codingStreakSec = 0;
        sayReaction({
          key: "combo_code_game",
          badge: s.comboBadge,
          text: pickPhrase("comboCodeToGame", s.comboCodeToGame),
          cooldownMs: 4 * 60_000,
          autoHideMs: 3800,
          mood: "excited",
          moodMs: 2400,
        });
      } else {
        sayReaction({
          key: "enter_gaming",
          badge: s.gamingBadge,
          text: pickPhrase("gaming", s.gamingPhrases),
          cooldownMs: 6 * 60_000,
          autoHideMs: 3400,
        });
      }
      return;
    }

    if ((act === "coding" || act === "vibecoding") && prevAct !== "coding" && prevAct !== "vibecoding") {
      if (recentlyHadFun) {
        funStreakSec = 0;
        sayReaction({
          key: "combo_fun_code",
          badge: s.comboBadge,
          text: pickPhrase("comboFunToCode", s.comboFunToCode),
          cooldownMs: 4 * 60_000,
          autoHideMs: 3800,
          mood: "happy",
          moodMs: 2400,
        });
      } else if (act === "vibecoding") {
        sayReaction({
          key: "enter_vibe",
          badge: s.vibecodingBadge,
          text: pickPhrase("vibecoding", s.vibecodingPhrases),
          cooldownMs: 3 * 60_000,
          autoHideMs: 3600,
        });
      } else {
        sayReaction({
          key: "enter_coding",
          badge: s.codingBadge,
          text: pickPhrase("coding", s.codingPhrases),
          cooldownMs: 6 * 60_000,
          autoHideMs: 3400,
        });
      }
      return;
    }

    if (act === "chatting" && prevAct !== "chatting") {
      if (recentlyCodedLong) {
        sayReaction({
          key: "combo_code_chat",
          badge: s.comboBadge,
          text: pickPhrase("comboCodeToChat", s.comboCodeToChat),
          cooldownMs: 5 * 60_000,
          autoHideMs: 3600,
        });
      } else {
        sayReaction({
          key: "enter_chatting",
          badge: s.chattingBadge,
          text: pickPhrase("chatting", s.chattingPhrases),
          cooldownMs: 7 * 60_000,
          autoHideMs: 3200,
        });
      }
      return;
    }

    // 5. Music started / track changed combos (Code + Music, Game + Music, or fresh track!)
    const trackTitle = activityState.mediaTitle.trim();
    const musicJustStarted = activityState.isMusic && !prevMusic;
    const trackChanged =
      activityState.isMusic &&
      trackTitle.length >= 2 &&
      trackTitle !== lastTrackedMediaTitle;
    if (trackTitle) lastTrackedMediaTitle = trackTitle;

    if (musicJustStarted || trackChanged) {
      if (act === "coding" || act === "vibecoding") {
        sayReaction({
          key: "combo_code_music",
          badge: s.musicBadge,
          text: pickPhrase("comboCodeWithMusic", s.comboCodeWithMusic),
          cooldownMs: 6 * 60_000,
          autoHideMs: 3600,
        });
      } else if (act === "gaming") {
        sayReaction({
          key: "combo_game_music",
          badge: s.musicBadge,
          text: pickPhrase("comboGameWithMusic", s.comboGameWithMusic),
          cooldownMs: 6 * 60_000,
          autoHideMs: 3400,
        });
      } else {
        const text =
          trackTitle.length >= 2 && trackTitle.length <= 36 && Math.random() < 0.55
            ? s.musicTrackPhrase(trackTitle)
            : pickPhrase("music", s.musicPhrases);
        sayReaction({
          key: "enter_music",
          badge: s.musicBadge,
          text,
          cooldownMs: 5 * 60_000,
          autoHideMs: 3400,
        });
      }
      return;
    }

    // 6. Creative apps (Figma, Photoshop, Blender, Premiere, Aseprite, etc.)
    const isCreative =
      appLower.includes("figma") ||
      appLower.includes("photoshop") ||
      appLower.includes("blender") ||
      appLower.includes("premiere") ||
      appLower.includes("afterfx") ||
      appLower.includes("illustrator") ||
      appLower.includes("aseprite") ||
      appLower.includes("krita") ||
      appLower.includes("resolve") ||
      titleLower.includes("figma");
    if (isCreative && activityState.appName !== prevApp) {
      sayReaction({
        key: "creative_app",
        badge: s.creativeBadge,
        text: pickPhrase("creative", s.creativePhrases),
        cooldownMs: 7 * 60_000,
        autoHideMs: 3400,
      });
      return;
    }

    // 7. App-specific witty remarks (AI chats, GitHub, Terminal, Spreadsheets/Docs)
    const isAiChat =
      titleLower.includes("chatgpt") ||
      titleLower.includes("perplexity") ||
      titleLower.includes("deepseek") ||
      titleLower.includes("gemini");
    if (isAiChat && activityState.appName !== prevApp) {
      sayReaction({
        key: "ai_chat_app",
        badge: s.aiChatBadge,
        text: pickPhrase("aiChat", s.aiChatPhrases),
        cooldownMs: 8 * 60_000,
        autoHideMs: 3800,
        mood: "smug",
        moodMs: 2200,
      });
      return;
    }

    if (titleLower.includes("github") && activityState.appName !== prevApp) {
      sayReaction({
        key: "github_app",
        badge: s.githubBadge,
        text: pickPhrase("githubPr", s.githubPrPhrases),
        cooldownMs: 9 * 60_000,
        autoHideMs: 3600,
        mood: "thinking",
        moodMs: 2200,
      });
      return;
    }

    const isTerminal =
      appLower.includes("windowsterminal") ||
      appLower.includes("powershell") ||
      appLower.includes("pwsh") ||
      appLower === "cmd" ||
      appLower.includes("alacritty") ||
      appLower.includes("wezterm");
    if (isTerminal && activityState.appName !== prevApp) {
      sayReaction({
        key: "terminal_app",
        badge: s.terminalBadge,
        text: pickPhrase("terminal", s.terminalPhrases),
        cooldownMs: 9 * 60_000,
        autoHideMs: 3600,
        mood: "smug",
        moodMs: 2200,
      });
      return;
    }

    const isSpreadsheets =
      appLower.includes("excel") ||
      appLower.includes("winword") ||
      appLower.includes("notion") ||
      titleLower.includes("google sheets") ||
      titleLower.includes("google таблицы");
    if (isSpreadsheets && activityState.appName !== prevApp) {
      sayReaction({
        key: "spreadsheets_app",
        badge: s.docsBadge,
        text: pickPhrase("spreadsheets", s.spreadsheetsPhrases),
        cooldownMs: 9 * 60_000,
        autoHideMs: 3600,
        mood: "thinking",
        moodMs: 2200,
      });
    }
  });

  // Local in-memory Clipboard History for Right-Click Pixel Hub (secrets excluded in Rust!)
  await listen<ClipboardHistoryPayload>("clipboard-history-add", (event) => {
    const text = event.payload.text?.trim();
    if (!text) return;
    const existingIdx = clipHistory.findIndex((c) => c.text === text);
    if (existingIdx !== -1) {
      clipHistory.splice(existingIdx, 1);
    }
    clipHistory.unshift({ text, timeStr: formatNowHHMM() });
    if (clipHistory.length > 8) {
      clipHistory.length = 8;
    }
    if (hubVisible && hubTab === "clip") {
      renderHubList();
    }
  });

  // Laptop battery & USB / audio / HID device reactions
  await listen<SystemEventPayload>("system-event", (event) => {
    if (settings.dnd || breakPhase === "escalated") return;
    if (bubbleKind !== "none" && bubbleKind !== "chat") return;
    const { kind, detail } = event.payload;
    const s = t();

    const pickFn = (key: string, list: ReadonlyArray<(arg: string) => string>, arg: string) => {
      const prev = lastPhraseIdxMap.get(key) ?? -1;
      let idx = Math.floor(Math.random() * list.length);
      if (list.length > 1 && idx === prev) idx = (idx + 1) % list.length;
      lastPhraseIdxMap.set(key, idx);
      return list[idx](arg);
    };

    switch (kind) {
      case "battery_plugged":
        setTemporaryMood("happy", 2600);
        jumpUntil = performance.now() + 420;
        spawnParticle("⚡", "#facc15");
        showBubble({
          kind: "chat",
          badge: s.batteryBadge,
          text: pickPhrase("batPlug", s.batteryPluggedPhrases),
          autoHideMs: 3800,
        });
        break;
      case "battery_unplugged":
        setTemporaryMood("thinking", 2200);
        spawnParticle("🔋", "#38bdf8");
        showBubble({
          kind: "chat",
          badge: s.batteryBadge,
          text: pickPhrase("batUnplug", s.batteryUnpluggedPhrases),
          autoHideMs: 3600,
        });
        break;
      case "battery_low":
        setTemporaryMood("sad", 3400);
        spawnParticle("🪫", "#f87171");
        showBubble({
          kind: "chat",
          badge: s.batteryBadge,
          text: pickFn("batLow", s.batteryLowPhrases, detail || "15"),
          escalated: true,
          autoHideMs: 5500,
        });
        break;
      case "battery_full":
        setTemporaryMood("excited", 2600);
        jumpUntil = performance.now() + 500;
        spawnParticle("⚡", "#4ade80");
        showBubble({
          kind: "chat",
          badge: s.batteryBadge,
          text: pickPhrase("batFull", s.batteryFullPhrases),
          autoHideMs: 4000,
        });
        break;
      case "usb_drive_in":
        setTemporaryMood("excited", 2400);
        spawnParticle("💾", "#38bdf8");
        showBubble({
          kind: "chat",
          badge: s.usbBadge,
          text: pickFn("usbIn", s.usbDriveInPhrases, detail || "USB"),
          autoHideMs: 4000,
        });
        break;
      case "usb_drive_out":
        setTemporaryMood("wink", 2200);
        spawnParticle("💾", "#94a3b8");
        showBubble({
          kind: "chat",
          badge: s.usbBadge,
          text: pickFn("usbOut", s.usbDriveOutPhrases, detail || "USB"),
          autoHideMs: 3600,
        });
        break;
      case "audio_device_in":
        setTemporaryMood("happy", 2400);
        spawnParticle("🎧", "#38bdf8");
        showBubble({
          kind: "chat",
          badge: s.usbBadge,
          text: pickPhrase("audIn", s.audioDeviceInPhrases),
          autoHideMs: 3800,
        });
        break;
      case "audio_device_out":
        setTemporaryMood("surprised", 2400);
        spawnParticle("🔇", "#fb923c");
        showBubble({
          kind: "chat",
          badge: s.usbBadge,
          text: pickPhrase("audOut", s.audioDeviceOutPhrases),
          autoHideMs: 3800,
        });
        break;
      case "device_connected":
        setTemporaryMood("surprised", 2200);
        spawnParticle("🔌", "#38bdf8");
        showBubble({
          kind: "chat",
          badge: s.usbBadge,
          text: pickPhrase("devIn", s.deviceInPhrases),
          autoHideMs: 3600,
        });
        break;
      case "device_disconnected":
        setTemporaryMood("thinking", 2200);
        spawnParticle("🔌", "#94a3b8");
        showBubble({
          kind: "chat",
          badge: s.usbBadge,
          text: pickPhrase("devOut", s.deviceOutPhrases),
          autoHideMs: 3400,
        });
        break;
    }
  });

  // Real-time WASAPI audio beat & equalizer
  await listen<AudioBeatPayload>("audio-beat", (event) => {
    if (!settings.audioReactive || settings.dnd) return;
    const { level, bass, beat, spike, bands } = event.payload;
    audioLevel = level;
    audioBass = bass;
    audioBands = bands;
    lastAudioAt = performance.now();
    if (beat) {
      beatImpulse = Math.min(1.0, 0.72 + bass * 0.55);
    }
    if (
      spike &&
      !sleeping &&
      breakPhase === "working" &&
      performance.now() - lastSpikeAt > 8000
    ) {
      lastSpikeAt = performance.now();
      setTemporaryMood("surprised", 1700);
      jumpUntil = performance.now() + 360;
      spawnParticle("!", "#facc15");
      const s = t();
      sayReaction({
        key: "audio_spike",
        text: pickPhrase("audioSpike", s.audioSpikePhrases),
        cooldownMs: 90_000,
        autoHideMs: 2400,
      });
    }
  });

  // Drop Zone: hover highlight, skin try-on, and Recycle Bin feeding
  await listen<boolean>("file-drag-over", (event) => {
    const over = Boolean(event.payload);
    petWrap.classList.toggle("drop-target", over);
    if (over && breakPhase === "working") {
      setTemporaryMood("excited", 1200);
    }
  });

  await listen<{ fileName: string; rawJson: string }>("skin-file-dropped", (event) => {
    const { rawJson } = event.payload;
    const res = validateSkinJson(rawJson);
    const s = t();
    if (res.valid && res.skin) {
      previewDroppedSkin = { skin: res.skin, rawJson };
      setTemporaryMood("excited", 3200);
      jumpUntil = performance.now() + 650;
      spawnParticle("✨", "#38bdf8");
      if (settings.soundEnabled && !settings.dnd) {
        playNotificationPop();
      }
      showBubble({
        kind: "drop_skin",
        badge: s.dropSkinBadge,
        text: s.dropSkinText(res.skin.name),
        actions: true,
        primaryLabel: s.btnDropSave,
        secondaryLabel: s.btnDropCancel,
      });
    } else {
      setTemporaryMood("suspicious", 2400);
      showBubble({ kind: "chat", text: s.dropSkinInvalid, autoHideMs: 3200 });
    }
  });

  await listen<{ paths: string[]; count: number; firstName: string }>(
    "files-drop-pending",
    (event) => {
      const { paths, count, firstName } = event.payload;
      if (!paths || paths.length === 0) return;
      pendingTrashPaths = paths;
      setTemporaryMood("surprised", 3000);
      jumpUntil = performance.now() + 360;
      if (settings.soundEnabled && !settings.dnd) {
        playNotificationPop();
      }
      const s = t();
      showBubble({
        kind: "drop_trash",
        badge: s.dropTrashConfirmBadge,
        text: count === 1 ? s.dropTrashConfirmOne(firstName) : s.dropTrashConfirmMany(count),
        actions: true,
        primaryLabel: s.btnDropTrashConfirm,
        secondaryLabel: s.btnDropCancel,
      });
    }
  );

  // Downloads & heavy processes watcher
  await listen<WatcherStatusPayload>("watcher-status", (event) => {
    watcherStatus = event.payload;
  });

  await listen<WatcherDonePayload>("watcher-done", (event) => {
    if (!settings.watcherEnabled || settings.dnd) return;
    achievements.stats.watchesCompleted += 1;
    checkAndSaveAchievements(true);
    setTemporaryMood("excited", 3200);
    jumpUntil = performance.now() + 850;
    spawnParticle("🎉", "#fbbf24");
    spawnParticle("✨", "#38bdf8");
    if (settings.soundEnabled) {
      playNotificationPop();
    }
    if (breakPhase === "working") {
      const s = t();
      const text =
        event.payload.kind === "download"
          ? s.watcherDownloadDone(event.payload.name)
          : s.watcherProcessDone(event.payload.name);
      showBubble({
        kind: "chat",
        badge: s.watcherBadge,
        text,
        autoHideMs: 4800,
      });
    }
  });

  // Smart Clipboard reactions (colors, dates, math, JSON, JWT, Base64, Cron, IP, UUID, secrets, errors, screenshots...)
  const formatRelDuration = (diffSec: number, isEn: boolean): string => {
    const abs = Math.max(1, Math.abs(Math.round(diffSec)));
    const days = Math.floor(abs / 86400);
    const hrs = Math.floor((abs % 86400) / 3600);
    const mins = Math.floor((abs % 3600) / 60);
    if (days >= 1) return isEn ? `${days}d ${hrs}h` : `${days} д. ${hrs} ч.`;
    if (hrs >= 1) return isEn ? `${hrs}h ${mins}m` : `${hrs} ч. ${mins} мин.`;
    if (mins >= 1) return isEn ? `${mins}m` : `${mins} мин.`;
    return isEn ? `${abs}s` : `${abs} сек.`;
  };

  const describeCron = (expr: string, isEn: boolean): string => {
    const [m, h, dom, mon, dow] = expr.trim().split(/\s+/);
    const pad2 = (n: string) => n.padStart(2, "0");
    if (m === "*" && h === "*" && dom === "*" && mon === "*" && dow === "*") {
      return isEn ? "Runs every minute" : "Каждую минуту";
    }
    if (m.startsWith("*/") && h === "*" && dom === "*" && mon === "*" && dow === "*") {
      const step = m.slice(2);
      return isEn ? `Every ${step} minutes` : `Каждые ${step} мин.`;
    }
    if (m === "0" && h.startsWith("*/") && dom === "*" && mon === "*" && dow === "*") {
      const step = h.slice(2);
      return isEn ? `Every ${step} hours` : `Каждые ${step} ч.`;
    }
    if (/^\d+$/.test(m) && /^\d+$/.test(h) && dom === "*" && mon === "*") {
      const time = `${pad2(h)}:${pad2(m)}`;
      if (dow === "*") return isEn ? `Every day at ${time}` : `Каждый день в ${time}`;
      if (dow === "1-5") return isEn ? `Weekdays at ${time}` : `По будням в ${time}`;
      if (dow === "0,6" || dow === "6,0") return isEn ? `Weekends at ${time}` : `По выходным в ${time}`;
      return isEn ? `At ${time} (day of week: ${dow})` : `В ${time} (день недели: ${dow})`;
    }
    if (/^\d+$/.test(m) && h === "*" && dom === "*" && mon === "*" && dow === "*") {
      return isEn ? `Every hour at :${pad2(m)}` : `Каждый час в :${pad2(m)}`;
    }
    return isEn ? `Schedule: ${expr}` : `Расписание: ${expr}`;
  };

  await listen<ClipboardReactionPayload>("clipboard-reaction", (event) => {
    if (!settings.clipboardHelper || settings.dnd || breakPhase !== "working") return;
    // Never overwrite important active bubbles (notifications, achievements, breaks, updates, drops)
    if (bubbleKind !== "none" && bubbleKind !== "chat") return;

    const { kind, raw, display, hexColor, detail } = event.payload;
    const s = t();
    const isEn = settings.language === "en";
    const locale = isEn ? "en-US" : "ru-RU";

    switch (kind) {
      case "color": {
        if (!hexColor) return;
        setTemporaryMood("wink", 2400);
        spawnParticle("🎨", hexColor);
        showBubble({
          kind: "chat",
          badge: s.clipColorBadge,
          text: display || hexColor,
          swatchColor: hexColor,
          autoHideMs: 4200,
        });
        break;
      }
      case "timestamp": {
        const sec = Number(display);
        if (!Number.isFinite(sec)) return;
        const formatted = new Intl.DateTimeFormat(locale, {
          dateStyle: "medium",
          timeStyle: "medium",
        }).format(new Date(sec * 1000));
        setTemporaryMood("thinking", 2200);
        showBubble({
          kind: "chat",
          badge: s.clipTimestampBadge,
          text: formatted,
          autoHideMs: 4600,
        });
        break;
      }
      case "secret": {
        setTemporaryMood("suspicious", 2800);
        spawnParticle("🔒", "#fbbf24");
        showBubble({
          kind: "chat",
          badge: s.clipSecretBadge,
          text:
            display === "private_key"
              ? s.clipSecretPrivateKey
              : pickPhrase("clipSecret", s.clipSecretKey),
          autoHideMs: 4400,
        });
        break;
      }
      case "jwt": {
        if (detail) {
          const expSec = Number(detail);
          const diff = expSec - Math.floor(Date.now() / 1000);
          const expired = diff <= 0;
          setTemporaryMood(expired ? "suspicious" : "thinking", 2600);
          spawnParticle(expired ? "⌛" : "🔑", expired ? "#f87171" : "#38bdf8");
          showBubble({
            kind: "chat",
            badge: s.clipJwtBadge,
            text: expired
              ? s.clipJwtExpired(formatRelDuration(diff, isEn))
              : s.clipJwtValid(formatRelDuration(diff, isEn)),
            autoHideMs: 4600,
          });
        } else {
          const count = display.replace("claims:", "");
          setTemporaryMood("thinking", 2200);
          showBubble({
            kind: "chat",
            badge: s.clipJwtBadge,
            text: s.clipJwtClaims(count),
            autoHideMs: 3800,
          });
        }
        break;
      }
      case "shell_danger": {
        setTemporaryMood("surprised", 3000);
        jumpUntil = performance.now() + 420;
        spawnParticle("⚠️", "#f87171");
        const msg =
          display === "rm_rf"
            ? s.clipDangerRm
            : display === "drop_db"
              ? s.clipDangerDrop
              : display === "git_force"
                ? s.clipDangerForce
                : s.clipDangerReset;
        showBubble({
          kind: "chat",
          badge: s.clipDangerBadge,
          text: msg,
          autoHideMs: 4800,
        });
        break;
      }
      case "error": {
        setTemporaryMood("sad", 2600);
        spawnParticle("🐞", "#f87171");
        showBubble({
          kind: "chat",
          badge: s.clipErrorBadge,
          text: pickPhrase("clipError", s.clipErrorPhrases),
          autoHideMs: 4200,
        });
        break;
      }
      case "uuid": {
        setTemporaryMood("wink", 2200);
        let text = s.clipUuidText(display);
        if (detail) {
          const sec = Number(detail);
          if (Number.isFinite(sec)) {
            const dt = new Intl.DateTimeFormat(locale, {
              dateStyle: "short",
              timeStyle: "medium",
            }).format(new Date(sec * 1000));
            text = s.clipUuidV7(dt);
          }
        }
        showBubble({
          kind: "chat",
          badge: s.clipUuidBadge,
          text,
          autoHideMs: 4200,
        });
        break;
      }
      case "ip": {
        setTemporaryMood("thinking", 2200);
        const base =
          display === "loopback"
            ? s.clipIpLoopback
            : display === "lan"
              ? s.clipIpLan
              : s.clipIpPublic;
        let extra = "";
        if (detail?.startsWith("cidr:")) {
          const [, prefix, hosts] = detail.split(":");
          const hostsFmt = Number(hosts).toLocaleString(locale);
          extra = ` • ${s.clipIpCidr(prefix, hostsFmt)}`;
        } else if (detail?.startsWith("port:")) {
          extra = ` • ${s.clipIpPort(detail.slice(5))}`;
        }
        showBubble({
          kind: "chat",
          badge: s.clipIpBadge,
          text: `${raw} — ${base}${extra}`,
          autoHideMs: 4400,
        });
        break;
      }
      case "cron": {
        setTemporaryMood("thinking", 2400);
        spawnParticle("⏱️", "#38bdf8");
        showBubble({
          kind: "chat",
          badge: s.clipCronBadge,
          text: describeCron(display, isEn),
          autoHideMs: 4600,
        });
        break;
      }
      case "math": {
        setTemporaryMood("smug", 2400);
        spawnParticle("✨", "#fbbf24");
        const num = Number(display);
        const niceNum = Number.isFinite(num)
          ? num.toLocaleString(locale, { maximumFractionDigits: 4 })
          : display;
        const exprPreview = detail && detail.length <= 28 ? `${detail} = ` : "= ";
        showBubble({
          kind: "chat",
          badge: s.clipMathBadge,
          text: `${exprPreview}${niceNum}`,
          autoHideMs: 4600,
        });
        break;
      }
      case "url": {
        let badge = "URL";
        let text = "";
        let nextMood: CompanionMood = "wink";
        if (display === "github") {
          badge = "GitHub";
          text = s.clipUrlGithub(detail ?? "GitHub");
          spawnParticle("⭐", "#fbbf24");
        } else if (display === "youtube") {
          badge = "YouTube";
          text = s.clipUrlYoutube;
          nextMood = "happy";
        } else if (display === "stackoverflow") {
          badge = "StackOverflow";
          text = s.clipUrlStackOverflow;
          nextMood = "smug";
        } else if (display === "localhost") {
          badge = "Localhost";
          text = s.clipUrlLocalhost(detail ?? "80");
          nextMood = "happy";
        } else if (display === "figma") {
          badge = "Figma";
          text = s.clipUrlFigma;
          spawnParticle("🎨", "#a855f7");
        } else if (display === "utm") {
          badge = "UTM";
          text = s.clipUrlUtm(detail ?? "site");
          nextMood = "suspicious";
        }
        if (text) {
          setTemporaryMood(nextMood, 2400);
          showBubble({
            kind: "chat",
            badge,
            text,
            autoHideMs: 4000,
          });
        }
        break;
      }
      case "json": {
        const invalid = display === "invalid";
        setTemporaryMood(invalid ? "suspicious" : "happy", 2400);
        spawnParticle(invalid ? "✗" : "✓", invalid ? "#f87171" : "#4ade80");
        const text =
          display === "object"
            ? s.clipJsonObj(detail ?? "0")
            : display === "array"
              ? s.clipJsonArr(detail ?? "0")
              : s.clipJsonInvalid;
        showBubble({
          kind: "chat",
          badge: s.clipJsonBadge,
          text,
          autoHideMs: 4200,
        });
        break;
      }
      case "base64": {
        setTemporaryMood("wink", 2400);
        showBubble({
          kind: "chat",
          badge: s.clipBase64Badge,
          text: `→ ${display}`,
          autoHideMs: 4600,
        });
        break;
      }
      case "lorem": {
        setTemporaryMood("smug", 2200);
        showBubble({
          kind: "chat",
          badge: s.clipLoremBadge,
          text: pickPhrase("clipLorem", s.clipLoremPhrases),
          autoHideMs: 3800,
        });
        break;
      }
      case "long_text": {
        const charsNum = Number(display);
        const wordsNum = Number(detail ?? "0");
        const charsFmt = Number.isFinite(charsNum) ? charsNum.toLocaleString(locale) : display;
        const wordsFmt = Number.isFinite(wordsNum) ? wordsNum.toLocaleString(locale) : detail ?? "0";
        setTemporaryMood("surprised", 2200);
        showBubble({
          kind: "chat",
          badge: s.clipLongTextBadge,
          text: s.clipLongText(charsFmt, wordsFmt),
          autoHideMs: 4000,
        });
        break;
      }
      case "image": {
        setTemporaryMood("wink", 2200);
        spawnParticle("📸", "#38bdf8");
        showBubble({
          kind: "chat",
          badge: s.clipImageBadge,
          text: s.clipImageText(display),
          autoHideMs: 3600,
        });
        break;
      }
    }
  });

  // Live achievements / accessory sync from Settings window
  await listen<AchievementsData>("achievements-updated", (event) => {
    achievements = {
      stats: { ...DEFAULT_ACHIEVEMENTS.stats, ...event.payload.stats },
      unlocked: event.payload.unlocked ?? [],
      equippedAccessory: event.payload.equippedAccessory ?? null,
    };
    syncBubbleVerticalAnchor();
  });

  await listen<WinNotification>("win-notification", (event) => {
    handleWindowsNotification(event.payload);
  });

  await listen<AppSettings>("settings-updated", (event) => {
    applySettings(event.payload);
  });

  await listen<SysMetricsPayload>("sys-metrics", (event) => {
    lastSysMetrics = event.payload;
    updateSysMonitorPanel();
  });

  await listen<boolean>("main-visibility", (event) => {
    mainWindowVisible = Boolean(event.payload);
    if (mainWindowVisible) resumeAnimation();
    else pauseAnimation();
  });

  await listen("skins-updated", async () => {
    await refreshSkins();
  });

  await listen("position-reset", () => {
    if (settings.dockToTaskbar) {
      void snapToTaskbarIfDocked(true);
    } else {
      void updateOverlayPlacement();
    }
  });

  await listen<boolean>("test-break", (event) => {
    triggerBreakReminder(Boolean(event.payload));
  });

  await listen("break-reset", () => {
    resetBreakTimer(false);
    const s = t();
    showBubble({
      kind: "chat",
      text: `${s.timerResetBubble} ${s.nextBreakIn(settings.breakIntervalMin)}`,
      autoHideMs: 3000,
    });
  });

  // Friendly time-of-day greeting 2.4s after startup
  window.setTimeout(() => {
    if (settings.dnd || sleeping || breakPhase !== "working" || bubbleKind !== "none") return;
    const s = t();
    const hr = new Date().getHours();
    const pool =
      hr >= 5 && hr < 12
        ? s.greetingMorning
        : hr >= 12 && hr < 18
          ? s.greetingDay
          : hr >= 18 && hr < 23
            ? s.greetingEvening
            : s.greetingNight;
    sayReaction({
      key: "startup_greeting",
      badge: s.helloBadge,
      text: pickPhrase("greeting", pool),
      cooldownMs: 3600_000,
      autoHideMs: 3600,
      direct: true,
      mood: "happy",
      moodMs: 2200,
    });
  }, 2400);

  // Silent auto-update check 7s after startup, then every 6 hours
  window.setTimeout(() => void runAutoUpdateCheck(), 7000);
  window.setInterval(() => void runAutoUpdateCheck(), 6 * 60 * 60 * 1000);
}

void init();
