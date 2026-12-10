import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { currentMonitor, getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import {
  renderSkinToCanvas,
  validateSkinJson,
  type BodyFrameHint,
  type IdleSceneKind,
} from "./skinEngine";
import { loadAllSkins, BUILTIN_SKINS } from "./skins";
import { playBreakChime, playNotificationPop, playPetChirp } from "./sound";
import { getStrings } from "./i18n";
import { DEFAULT_ACHIEVEMENTS, evaluateAchievements } from "./achievements";
import type {
  AchievementsData,
  ActivityState,
  AppSettings,
  AudioBeatPayload,
  ClipboardReactionPayload,
  CompanionMood,
  SkinJson,
  SkinRecord,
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
};

let allSkins: SkinRecord[] = [...BUILTIN_SKINS];
let activeSkin: SkinJson = BUILTIN_SKINS[0].skin;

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
  appName: "",
  windowTitle: "",
  mediaTitle: "",
  mediaArtist: "",
  mediaPlaying: false,
  hasMediaSession: false,
};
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
  if (!opts.direct && bubbleKind !== "none") return false;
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

// Rapid poke streak
let recentPokeTimes: number[] = [];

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
let bubbleKind: "none" | "notification" | "break" | "chat" | "update" | "drop_skin" | "drop_trash" =
  "none";
let pendingUpdateDownloadUrl: string | null = null;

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
  btnBreakDone.textContent = s.btnBreakDone;
  btnBreakSnooze.textContent = s.btnBreakSnooze;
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

async function updateOverlayPlacement() {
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

    // Shift bubble & mini-player horizontally inside the 360px transparent window so they NEVER clip off screen edges!
    const winW = size.width;
    const bubblePhysW = winW * 0.62;
    const marginPhys = Math.round(10 * dpr);
    const maxShiftPhys = Math.max(0, (winW - bubblePhysW) / 2 - Math.round(6 * dpr));
    const centeredLeft = pos.x + (winW - bubblePhysW) / 2;
    const centeredRight = centeredLeft + bubblePhysW;

    let shiftPhys = 0;
    if (centeredRight > monRight - marginPhys) {
      shiftPhys = monRight - marginPhys - centeredRight;
    } else if (centeredLeft < monLeft + marginPhys) {
      shiftPhys = monLeft + marginPhys - centeredLeft;
    }
    shiftPhys = Math.max(-maxShiftPhys, Math.min(maxShiftPhys, shiftPhys));
    const shiftCss = Math.round(shiftPhys / dpr);

    bubbleEl.style.setProperty("--bubble-shift-x", `${shiftCss}px`);
    bubbleEl.style.setProperty("--tail-shift-x", `${shiftCss}px`);
    miniPlayerEl.style.setProperty("--bubble-shift-x", `${shiftCss}px`);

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

function syncOverlayHitbox() {
  const hasOverlay = bubbleKind !== "none" || miniPlayerVisible;
  void invoke("set_bubble_visible", { visible: hasOverlay }).catch(() => {});
}

function updateMiniPlayer() {
  const isAsleep = sleeping || settings.dnd;
  const shouldShow =
    stageHovered &&
    settings.miniPlayerEnabled &&
    activityState.hasMediaSession &&
    !isAsleep &&
    bubbleKind === "none";

  if (shouldShow) {
    const label = [activityState.mediaArtist, activityState.mediaTitle]
      .filter(Boolean)
      .join(" — ");
    mpTrackEl.textContent = label || "Media";
    mpToggleBtn.textContent = activityState.mediaPlaying ? "⏸" : "▶";
    miniPlayerEl.classList.remove("hidden");
    void updateOverlayPlacement();
  } else {
    miniPlayerEl.classList.add("hidden");
  }

  if (shouldShow !== miniPlayerVisible) {
    miniPlayerVisible = shouldShow;
    syncOverlayHitbox();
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
        kind: "chat",
        badge: s.achievementBadge,
        text: s.achievementUnlocked(first.title[lang], first.accessoryName[lang]),
        autoHideMs: 5200,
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
  kind: "notification" | "break" | "chat" | "update" | "drop_skin" | "drop_trash";
  badge?: string;
  text: string;
  swatchColor?: string;
  actions?: boolean;
  primaryLabel?: string;
  secondaryLabel?: string;
  escalated?: boolean;
  autoHideMs?: number;
}) {
  if (bubbleHideTimer !== null) {
    window.clearTimeout(bubbleHideTimer);
    bubbleHideTimer = null;
  }
  bubbleKind = opts.kind;
  updateMiniPlayer();
  syncOverlayHitbox();
  bubbleEl.classList.remove("hidden", "escalated");
  void updateOverlayPlacement();
  if (opts.escalated) {
    bubbleEl.classList.add("escalated");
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
  if (opts.actions) {
    const s = t();
    btnBreakDone.textContent = opts.primaryLabel ?? s.btnBreakDone;
    btnBreakSnooze.textContent = opts.secondaryLabel ?? s.btnBreakSnooze;
    bubbleActionsEl.classList.remove("hidden");
  } else {
    bubbleActionsEl.classList.add("hidden");
  }

  talkUntil = performance.now() + 1400;

  if (opts.autoHideMs && opts.autoHideMs > 0) {
    bubbleHideTimer = window.setTimeout(() => {
      hideBubble();
    }, opts.autoHideMs);
  }
}

function hideBubble() {
  if (bubbleHideTimer !== null) {
    window.clearTimeout(bubbleHideTimer);
    bubbleHideTimer = null;
  }
  if (bubbleKind === "drop_skin") {
    previewDroppedSkin = null;
  }
  if (bubbleKind === "drop_trash") {
    pendingTrashPaths = null;
  }
  bubbleKind = "none";
  bubbleSwatchEl.classList.add("hidden");
  bubbleEl.classList.add("hidden");
  bubbleEl.classList.remove("escalated");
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
      text: pickPhrase("return", s.returnPhrases),
      autoHideMs: 3400,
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

  showBubble({
    kind: "notification",
    badge,
    text: bodyText || t().notifFallback,
    autoHideMs: Math.max(2, settings.notificationDurationSec) * 1000,
  });
}

function applySettings(next: AppSettings) {
  const prevDnd = settings.dnd;
  settings = { ...next, language: next.language === "en" ? "en" : "ru" };
  applyCompanionLanguage();
  stageEl.style.opacity = String(Math.max(0.25, Math.min(1, settings.opacity)));
  const fontSize = Math.max(10, Math.min(22, settings.bubbleFontSize || 13));
  bubbleEl.style.setProperty("--bubble-font-size", `${fontSize}px`);
  void updateOverlayPlacement();
  const found = allSkins.find((s) => s.id === settings.activeSkinId);
  activeSkin = found ? found.skin : allSkins[0].skin;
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
}

async function refreshSkins() {
  allSkins = await loadAllSkins();
  const found = allSkins.find((s) => s.id === settings.activeSkinId);
  activeSkin = found ? found.skin : allSkins[0].skin;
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
function animate(now: number) {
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
  let bobY = Math.round(Math.sin(timeSec * (isAsleep ? 1.8 : 2.6)) * (isAsleep ? 1 : 2)) + Math.round(hopY);
  let shakeX = 0;

  if (dragStarted) {
    bobY = -3;
  } else if (mood === "dizzy" && moodRevertAt > now) {
    // Crisp gentle whole-pixel dizzy sway (no rubbery stretch!)
    shakeX = Math.round(Math.sin(timeSec * 5.2) * 2);
    bobY = Math.round(Math.cos(timeSec * 4.2) * 1) + Math.round(hopY);
  } else if (now < shakeUntil) {
    shakeX = Math.round(Math.sin(now / 38) * 3);
  } else if (breakPhase === "escalated") {
    bobY = -Math.round(Math.abs(Math.sin(timeSec * 6)) * 6) + Math.round(hopY);
    shakeX = Math.round(Math.sin(timeSec * 32) * 2);
  } else if (!isAsleep && effectiveCleaning) {
    shakeX = Math.round(Math.sin(timeSec * 6) * 3);
    bobY = -Math.round(Math.abs(Math.sin(timeSec * 6)) * 2) + Math.round(hopY);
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
    bobY = -Math.round(Math.abs(Math.sin(timeSec * 14)) * 2) + Math.round(hopY);
  } else if (strollDir !== 0) {
    // Crisp walking trot step
    bobY = -(Math.floor(now / 140) % 2) * 2 + Math.round(hopY);
  }

  // Strictly non-overlapping effective mood priority
  // Eyes stay OPEN during watching, music, gaming, reading, chatting (never watch movies with closed eyes!)
  let effectiveMood: CompanionMood;
  if (breakPhase !== "working" || moodRevertAt > 0) {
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
  } else if (hopY < -3 || dragStarted) {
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
  if (sceneGazeOverride) {
    renderGazeX = sceneGazeOverride[0];
    renderGazeY = sceneGazeOverride[1];
  } else if (!isAsleep && activityState.activity === "reading" && !settings.followCursor) {
    renderGazeX = Math.sin(now / 900) * 0.7;
    renderGazeY = 0.4;
  } else if (effectiveMood === "thinking") {
    renderGazeX = 0.65;
    renderGazeY = -0.55;
  }

  renderSkinToCanvas(
    ctx,
    previewDroppedSkin ? previewDroppedSkin.skin : activeSkin,
    {
      mood: effectiveMood,
      blinking: blinkStage === 2,
      blinkStage,
      talkPhase,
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
      preferSide: preferPropSide,
      activity: isAsleep ? "idle" : effectiveCleaning ? "cleaning" : activityState.activity,
      isTyping: !isAsleep && activityState.isTyping,
      isMusic: !isAsleep && activityState.isMusic,
      isWatching: !isAsleep && activityState.isWatching,
      isCleaning: !isAsleep && effectiveCleaning,
      isWatchingTask: !isAsleep && settings.watcherEnabled && watcherStatus.active,
      animFrame,
      audioBands: settings.audioReactive && !isAsleep ? audioBands : undefined,
      equippedAccessory: achievements.equippedAccessory,
    },
    canvas.width,
    canvas.height
  );

  requestAnimationFrame(animate);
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

petWrap.addEventListener("mousedown", async (e) => {
  if (e.button !== 0) return;
  if ((e.target as HTMLElement).closest("button")) return;
  pointerDown = true;
  dragStarted = false;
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
    void updateOverlayPlacement();
    void invoke("save_window_position", { x: lastTargetX, y: lastTargetY }).catch(() => {});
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
  if (pointerDown) {
    // Crisp sarcastic / grumpy poke reaction with spam escalation
    const now = performance.now();
    idleScene = "none";
    recentPokeTimes.push(now);
    recentPokeTimes = recentPokeTimes.filter((ts) => now - ts <= 6500);
    const isSpamPoke = recentPokeTimes.length >= 3;
    const pokeMood = isSpamPoke ? "angry" : POKE_MOODS[Math.floor(Math.random() * POKE_MOODS.length)];
    setTemporaryMood(pokeMood, isSpamPoke ? 3200 : 2400);
    shakeUntil = now + (isSpamPoke ? 520 : 340);
    triggerBlinkNow(now);
    const [sym, col] = POKE_PARTICLES[Math.floor(Math.random() * POKE_PARTICLES.length)];
    spawnParticle(sym, col);
    if (settings.soundEnabled && !settings.dnd) {
      playPetChirp();
    }
    if (breakPhase === "working") {
      const s = t();
      const phrase = isSpamPoke
        ? pickPhrase("pokeSpam", s.pokeSpamPhrases)
        : pickPhrase("poke", s.pokePhrases);
      showBubble({ kind: "chat", text: phrase, autoHideMs: 3000 });
    }
  }
  pointerDown = false;
  dragStarted = false;
});

// Right-click opens settings
petWrap.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  void invoke("open_settings");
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

bubbleCloseEl.addEventListener("click", () => hideBubble());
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
  // Start rendering immediately with the default built-in skin
  requestAnimationFrame(animate);

  try {
    allSkins = await loadAllSkins();
    const initial = await invoke<AppSettings>("get_settings");
    applySettings(initial);
    void updateOverlayPlacement();
    const loadedAch = await invoke<AchievementsData>("get_achievements");
    achievements = {
      stats: { ...DEFAULT_ACHIEVEMENTS.stats, ...loadedAch.stats },
      unlocked: loadedAch.unlocked ?? [],
      equippedAccessory: loadedAch.equippedAccessory ?? null,
    };
  } catch (err) {
    console.error("Failed to load initial settings/skins:", err);
  }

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
    const centerY = winY + winH * 0.74;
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

    // Sleep mode after 90 seconds of inactivity
    const nowSleeping = idleSec >= 90;
    if (nowSleeping !== sleeping) {
      sleeping = nowSleeping;
      if (sleeping && breakPhase === "working") {
        mood = "sleepy";
      } else if (!sleeping && breakPhase === "working") {
        mood = "neutral";
      }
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

  // Smart Clipboard reactions (#HEX color & Unix timestamp)
  await listen<ClipboardReactionPayload>("clipboard-reaction", (event) => {
    if (!settings.clipboardHelper || settings.dnd || breakPhase !== "working") return;
    const { kind, display, hexColor } = event.payload;
    const s = t();
    if (kind === "color" && hexColor) {
      setTemporaryMood("wink", 2200);
      spawnParticle("🎨", hexColor);
      showBubble({
        kind: "chat",
        badge: s.clipColorBadge,
        text: hexColor,
        swatchColor: hexColor,
        autoHideMs: 3800,
      });
    } else if (kind === "timestamp") {
      const sec = Number(display);
      if (Number.isFinite(sec)) {
        const dt = new Date(sec * 1000);
        const formatted = new Intl.DateTimeFormat(
          settings.language === "en" ? "en-US" : "ru-RU",
          { dateStyle: "medium", timeStyle: "medium" }
        ).format(dt);
        setTemporaryMood("thinking", 2200);
        showBubble({
          kind: "chat",
          badge: s.clipTimestampBadge,
          text: formatted,
          autoHideMs: 4400,
        });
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
  });

  await listen<WinNotification>("win-notification", (event) => {
    handleWindowsNotification(event.payload);
  });

  await listen<AppSettings>("settings-updated", (event) => {
    applySettings(event.payload);
  });

  await listen("skins-updated", async () => {
    await refreshSkins();
  });

  await listen<boolean>("test-break", (event) => {
    triggerBreakReminder(Boolean(event.payload));
  });

  await listen("break-reset", () => {
    resetBreakTimer(false);
    showBubble({ kind: "chat", text: t().timerResetBubble, autoHideMs: 2200 });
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
