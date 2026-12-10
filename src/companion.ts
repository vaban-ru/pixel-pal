import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import { renderSkinToCanvas, validateSkinJson } from "./skinEngine";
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

// Animation & behavioral state
let targetGazeX = 0;
let targetGazeY = 0;
let currentGazeX = 0;
let currentGazeY = 0;

let blinking = false;
let nextBlinkAt = performance.now() + 2600;
let blinkEndsAt = 0;

let mood: CompanionMood = "neutral";
let moodRevertAt = 0;
let idleMood: CompanionMood = "neutral";
let nextIdleMoodAt = performance.now() + 6500;
let idleMoodEndsAt = 0;
let talkUntil = 0;
let jumpUntil = 0;
let shakeUntil = 0;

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
let lastVibeCommentAt = 0;
let lastPokeIdx = -1;

// Real-time WASAPI audio beat state
let audioBands: number[] = [0, 0, 0, 0, 0];
let audioLevel = 0;
let audioBass = 0;
let beatImpulse = 0;
let smoothStretch = 0;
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
let lastZzzAt = 0;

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

const IDLE_EMOTION_POOL: Array<{
  mood: CompanionMood;
  particle?: [string, string];
  hop?: boolean;
}> = [
  { mood: "happy" },
  { mood: "excited", particle: ["★", "#fbbf24"], hop: true },
  { mood: "wink", particle: ["✨", "#7dd3fc"] },
  { mood: "smug" },
  { mood: "thinking", particle: ["...", "#94a3b8"] },
  { mood: "bored" },
  { mood: "sad" },
  { mood: "suspicious", particle: ["?", "#facc15"] },
  { mood: "surprised", particle: ["!", "#38bdf8"] },
  { mood: "glitch", particle: ["⚡", "#a78bfa"] },
  { mood: "dizzy", particle: ["~", "#38bdf8"] },
  { mood: "yawn" },
  { mood: "focus" },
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
    void getCurrentWindow()
      .outerPosition()
      .then((pos) => {
        miniPlayerEl.classList.toggle("below", pos.y < -20);
      })
      .catch(() => {});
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
  void getCurrentWindow()
    .outerPosition()
    .then((pos) => {
      bubbleEl.classList.toggle("below", pos.y < -20);
    })
    .catch(() => {});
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
  showBubble({
    kind: "break",
    badge: escalated ? s.breakBadgeEscalated : s.breakBadgeSoft,
    text: escalated ? s.breakTextEscalated : s.breakTextSoft(settings.breakIntervalMin),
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
      text: s.returnText,
      autoHideMs: 3200,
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
    text: t().snoozeText,
    autoHideMs: 2200,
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

// Animation loop
function animate(now: number) {
  syncCanvasSize();

  // Smooth gaze interpolation
  currentGazeX += (targetGazeX - currentGazeX) * 0.16;
  currentGazeY += (targetGazeY - currentGazeY) * 0.16;

  const isAsleep = sleeping || settings.dnd;

  // Natural blinking
  if (!isAsleep && breakPhase !== "escalated") {
    if (!blinking && now >= nextBlinkAt) {
      blinking = true;
      blinkEndsAt = now + 130;
    } else if (blinking && now >= blinkEndsAt) {
      blinking = false;
      const doubleBlink = Math.random() < 0.2;
      nextBlinkAt = now + (doubleBlink ? 220 : 2400 + Math.random() * 3800);
    }
  } else {
    blinking = false;
  }

  // Revert temporary mood
  if (moodRevertAt > 0 && now >= moodRevertAt && breakPhase === "working") {
    mood = isAsleep ? "sleepy" : "neutral";
    moodRevertAt = 0;
  }

  // Random idle emotions while hanging out
  if (!isAsleep && breakPhase === "working" && moodRevertAt === 0) {
    if (idleMood !== "neutral" && now >= idleMoodEndsAt) {
      idleMood = "neutral";
      nextIdleMoodAt = now + 6500 + Math.random() * 8500;
    } else if (idleMood === "neutral" && now >= nextIdleMoodAt) {
      const candidates = IDLE_EMOTION_POOL.filter((e) => e.mood !== idleMood);
      const pick = candidates[Math.floor(Math.random() * candidates.length)];
      idleMood = pick.mood;
      idleMoodEndsAt = now + 3400 + Math.random() * 3400;
      if (pick.particle) {
        spawnParticle(pick.particle[0], pick.particle[1]);
      }
      if (pick.hop) {
        jumpUntil = now + 420;
      }
    }
  } else {
    idleMood = "neutral";
  }

  // Sleeping Zzz particles (idle sleep or Do Not Disturb)
  if (isAsleep && now - lastZzzAt > 1900) {
    lastZzzAt = now;
    spawnParticle("Z", "#94a3b8");
  }

  // Music notes while listening to music
  if (
    !isAsleep &&
    (activityState.isMusic || activityState.activity === "music") &&
    now - lastMusicNoteAt > 1800
  ) {
    lastMusicNoteAt = now;
    const note = Math.random() < 0.5 ? "♪" : "♫";
    spawnParticle(note, "#7dd3fc");
  }

  // Dust / sparkles while cleaning up after recycle bin delete
  if (!isAsleep && activityState.isCleaning && now - lastDustAt > 950) {
    lastDustAt = now;
    spawnParticle(Math.random() < 0.5 ? "✨" : "💨", "#fbbf24");
  }

  // Chill neon sparkles while vibecoding in an AI harness
  if (!isAsleep && activityState.activity === "vibecoding" && now - lastVibeSparkAt > 2600) {
    lastVibeSparkAt = now;
    const sym = Math.random() < 0.5 ? "✨" : "⚡";
    spawnParticle(sym, "#c084fc");
  }

  // Talking animation
  const talkPhase = now < talkUntil ? (Math.floor(now / 120) % 2) + 1 : 0;

  // Decay real-time audio beat impulse & bands when silent
  beatImpulse *= 0.85;
  if (now - lastAudioAt > 450) {
    audioLevel *= 0.85;
    audioBass *= 0.85;
    for (let i = 0; i < 5; i++) audioBands[i] *= 0.82;
  }

  const effectiveCleaning = activityState.isCleaning || now < dropCleanUntil;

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

  // Breathing / jumping / shaking / real-time audio beat groove & squash-and-stretch
  let bobY = Math.sin(now / (isAsleep ? 1100 : 700)) * (isAsleep ? 1.5 : 2.2);
  let shakeX = 0;
  let targetStretch = 0;

  const isMusicActive = activityState.isMusic || activityState.activity === "music";

  if (now < jumpUntil) {
    bobY -= Math.abs(Math.sin(now / 110)) * 12;
    targetStretch = 0.14;
  } else if (now < shakeUntil) {
    shakeX = Math.sin(now / 42) * 3.0;
  } else if (breakPhase === "escalated") {
    bobY -= Math.abs(Math.sin(now / 180)) * 6;
    shakeX = Math.sin(now / 55) * 2.2;
  } else if (!isAsleep && effectiveCleaning) {
    shakeX = Math.sin(now / 160) * 3.2;
    bobY = Math.sin(now / 260) * 2.4;
  } else if (
    !isAsleep &&
    settings.audioReactive &&
    (audioLevel > 0.025 || beatImpulse > 0.05) &&
    (isMusicActive || beatImpulse > 0.08)
  ) {
    // Stretch vertically on bass/beat, squash slightly in between beats!
    const energy = Math.min(1, beatImpulse * 0.95 + audioBass * 0.6 + audioLevel * 0.35);
    bobY = -energy * 5.5;
    shakeX = Math.sin(now / 360) * (1.2 + audioLevel * 1.6);
    targetStretch = energy * 0.24 - 0.05;
  } else if (!isAsleep && isMusicActive) {
    // Fallback rhythmic squash-and-stretch even when audio loopback is silent/muted
    const wave = Math.sin(now / 190);
    bobY = -Math.max(0, wave) * 4.5;
    shakeX = Math.sin(now / 380) * 1.8;
    targetStretch = wave * 0.13;
  } else if (!isAsleep && activityState.activity === "vibecoding") {
    bobY = Math.sin(now / 380) * 3.0;
    shakeX = Math.sin(now / 760) * 1.1;
  } else if (!isAsleep && activityState.isTyping) {
    bobY = Math.sin(now / 140) * 1.4;
  } else if (idleMood === "glitch") {
    shakeX = Math.sin(now / 35) * 2.0;
  }

  // Smooth springy interpolation for squash & stretch (volume-preserving: Y up -> X slightly narrower)
  smoothStretch += (targetStretch - smoothStretch) * 0.34;
  const stretchY = 1 + smoothStretch;
  const stretchX = 1 - smoothStretch * 0.45;

  // Pick effective mood: break/temp mood > sleep/DND > activity default > random idle mood
  let effectiveMood: CompanionMood;
  if (breakPhase !== "working" || moodRevertAt > 0) {
    effectiveMood = mood;
  } else if (isAsleep) {
    effectiveMood = "sleepy";
  } else if (activityState.isCleaning) {
    effectiveMood = "focus";
  } else if (idleMood !== "neutral") {
    effectiveMood = idleMood;
  } else if (activityState.activity === "gaming") {
    effectiveMood = "excited";
  } else if (activityState.activity === "vibecoding") {
    effectiveMood = "smug";
  } else if (activityState.activity === "coding") {
    effectiveMood = "focus";
  } else if (activityState.activity === "watching") {
    effectiveMood = "happy";
  } else if (activityState.isMusic || activityState.activity === "music") {
    effectiveMood = "happy";
  } else {
    effectiveMood = mood;
  }

  // Subtle gaze override for reading or thinking when cursor isn't driving
  let renderGazeX = currentGazeX;
  let renderGazeY = currentGazeY;
  if (!isAsleep && activityState.activity === "reading" && !settings.followCursor) {
    renderGazeX = Math.sin(now / 900) * 0.7;
    renderGazeY = 0.4;
  } else if (effectiveMood === "thinking") {
    renderGazeX = 0.6;
    renderGazeY = -0.6;
  }

  renderSkinToCanvas(
    ctx,
    previewDroppedSkin ? previewDroppedSkin.skin : activeSkin,
    {
      mood: effectiveMood,
      blinking,
      talkPhase,
      gazeX: renderGazeX,
      gazeY: renderGazeY,
      bobY,
      shakeX,
      stretchX,
      stretchY,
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

// Custom smooth mouse drag (allows dragging all the way to y < 0 top edge without OS clamping!)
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
    dragStarted = false;
    pointerDown = false;
    void invoke("set_dragging", { dragging: false }).catch(() => {});
    bubbleEl.classList.toggle("below", lastTargetY < -20);
    void invoke("save_window_position", { x: lastTargetX, y: lastTargetY }).catch(() => {});
    return;
  }
  if (pointerDown) {
    // Sarcastic / grumpy poke reaction
    const pokeMood = POKE_MOODS[Math.floor(Math.random() * POKE_MOODS.length)];
    setTemporaryMood(pokeMood, 2400);
    shakeUntil = performance.now() + 380;
    const [sym, col] = POKE_PARTICLES[Math.floor(Math.random() * POKE_PARTICLES.length)];
    spawnParticle(sym, col);
    if (settings.soundEnabled && !settings.dnd) {
      playPetChirp();
    }
    if (breakPhase === "working") {
      const phrases = t().pokePhrases;
      let idx = Math.floor(Math.random() * phrases.length);
      if (idx === lastPokeIdx) idx = (idx + 1) % phrases.length;
      lastPokeIdx = idx;
      showBubble({ kind: "chat", text: phrases[idx], autoHideMs: 2800 });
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
    const centerY = winY + winH * 0.62;
    const dx = x - centerX;
    const dy = y - centerY;
    const normDist = 360;
    targetGazeX = Math.max(-1, Math.min(1, dx / normDist));
    targetGazeY = Math.max(-1, Math.min(1, dy / normDist));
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

    // Count active time at PC & accumulate achievement stats
    if (idleSec < 60) {
      activeWorkSec += 1;
      achievements.stats.totalActiveSec += 1;
      const hr = new Date().getHours();
      if (hr >= 0 && hr < 5) {
        achievements.stats.nightWorkSec += 1;
      }
      if (activityState.isMusic || activityState.activity === "music") {
        achievements.stats.musicSec += 1;
      }
      if (activityState.activity === "vibecoding") {
        achievements.stats.vibeSec += 1;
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
    activityState = event.payload;
    updateMiniPlayer();
    const s = t();
    if (activityState.isCleaning && !prevCleaning) {
      achievements.stats.cleanCount += 1;
      checkAndSaveAchievements(true);
    }
    if (activityState.isCleaning && !prevCleaning && breakPhase === "working" && !settings.dnd) {
      const phrase = s.cleaningPhrases[Math.floor(Math.random() * s.cleaningPhrases.length)];
      showBubble({ kind: "chat", badge: s.cleaningBadge, text: phrase, autoHideMs: 3200 });
    } else if (
      activityState.activity === "vibecoding" &&
      prevAct !== "vibecoding" &&
      breakPhase === "working" &&
      !settings.dnd &&
      performance.now() - lastVibeCommentAt > 90000
    ) {
      lastVibeCommentAt = performance.now();
      const phrase = s.vibecodingPhrases[Math.floor(Math.random() * s.vibecodingPhrases.length)];
      showBubble({ kind: "chat", badge: s.vibecodingBadge, text: phrase, autoHideMs: 3400 });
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

  // Silent auto-update check 7s after startup, then every 6 hours
  window.setTimeout(() => void runAutoUpdateCheck(), 7000);
  window.setInterval(() => void runAutoUpdateCheck(), 6 * 60 * 60 * 1000);
}

void init();
