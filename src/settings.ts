import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  renderSkinToCanvas,
  SKIN_PROMPT,
  validateSkinJson,
  type BodyFrameHint,
  type IdleSceneKind,
} from "./skinEngine";
import { loadAllSkins } from "./skins";
import { getStrings } from "./i18n";
import { ACHIEVEMENTS, DEFAULT_ACHIEVEMENTS } from "./achievements";
import {
  hasAnyEnabledMetric,
  normalizeSysMonitorMetrics,
  renderSysMonitorRows,
} from "./sysMonitorHud";
import type {
  AccessoryId,
  AchievementsData,
  AppLanguage,
  AppSettings,
  CompanionMood,
  SkinJson,
  SkinRecord,
  SysMetricsPayload,
  SysMonitorMetrics,
} from "./types";

let settings: AppSettings;
let skins: SkinRecord[] = [];
let achievements: AchievementsData = structuredClone(DEFAULT_ACHIEVEMENTS);
let draftSkin: SkinJson | null = null;
let previewMood: CompanionMood = "neutral";
let activeTab = "skins";
let lastMonitorMetrics: SysMetricsPayload | null = null;
let availableDrives: string[] = ["C:"];

const toastEl = document.getElementById("toast") as HTMLDivElement;
let toastTimer: number | null = null;

function showToast(msg: string) {
  toastEl.textContent = msg;
  toastEl.classList.remove("hidden");
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => toastEl.classList.add("hidden"), 2500);
}

function getLang(): AppLanguage {
  return settings?.language === "en" ? "en" : "ru";
}

function t() {
  return getStrings(getLang());
}

function updateThemeLabel() {
  if (!themeLabelEl) return;
  const s = t();
  themeLabelEl.textContent =
    themeMode === "light" ? s.themeLight : themeMode === "dark" ? s.themeDark : s.themeSystem;
}

function applyUiLanguage() {
  const s = t() as Record<string, unknown>;
  document.documentElement.lang = getLang();
  document.title = `Pixel Pal — ${String(s.brandSub)}`;
  document.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    const key = el.dataset.i18n;
    if (key && typeof s[key] === "string") {
      el.textContent = s[key] as string;
    }
  });
  document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("[data-i18n-placeholder]").forEach((el) => {
    const key = el.dataset.i18nPlaceholder;
    if (key && typeof s[key] === "string") {
      el.placeholder = s[key] as string;
    }
  });
  updateThemeLabel();
  if (updateStatusEl && !pendingUpdateUrl && appVersion) {
    updateStatusEl.textContent = `${String(s.updatesVersionLabel)}: v${appVersion}`;
  }
}

// Theme switcher (matches Vaban VPN Panel: system -> dark -> light)
type ThemeMode = "system" | "dark" | "light";
const THEME_KEY = "dc-theme-mode";
const btnThemeToggle = document.getElementById("btn-theme-toggle") as HTMLButtonElement | null;
const btnLangToggle = document.getElementById("btn-lang-toggle") as HTMLButtonElement | null;
const themeLabelEl = document.getElementById("theme-label") as HTMLSpanElement | null;

function applyTheme(mode: ThemeMode) {
  const root = document.documentElement;
  if (mode === "system") {
    root.removeAttribute("data-theme");
  } else {
    root.setAttribute("data-theme", mode);
  }
  localStorage.setItem(THEME_KEY, mode);
  updateThemeLabel();
}

let themeMode: ThemeMode = (localStorage.getItem(THEME_KEY) as ThemeMode) || "system";
if (themeMode !== "system" && themeMode !== "dark" && themeMode !== "light") {
  themeMode = "system";
}
applyTheme(themeMode);

btnThemeToggle?.addEventListener("click", () => {
  themeMode = themeMode === "system" ? "dark" : themeMode === "dark" ? "light" : "system";
  applyTheme(themeMode);
});

btnLangToggle?.addEventListener("click", () => {
  const nextLang: AppLanguage = getLang() === "ru" ? "en" : "ru";
  void commitSettings({ language: nextLang });
});

// Tabs
function syncMonitorPreviewState() {
  void invoke("set_sys_monitor_preview", { active: activeTab === "monitor" }).catch(() => {});
}

let previewTimerId: number | null = null;
let previewRafId: number | null = null;

function stopPreviewLoop() {
  if (previewTimerId !== null) {
    window.clearTimeout(previewTimerId);
    previewTimerId = null;
  }
  if (previewRafId !== null) {
    cancelAnimationFrame(previewRafId);
    previewRafId = null;
  }
}

function syncPreviewLoop() {
  if (activeTab === "skins" && !document.hidden) {
    if (previewTimerId === null && previewRafId === null) {
      previewRafId = requestAnimationFrame(animatePreview);
    }
  } else {
    stopPreviewLoop();
  }
}

document.addEventListener("visibilitychange", () => {
  syncPreviewLoop();
});

function switchToTab(tabId: string) {
  const btn = document.querySelector<HTMLButtonElement>(`.nav-item[data-tab="${tabId}"]`);
  const target = document.getElementById(`tab-${tabId}`);
  if (!btn || !target) return;
  activeTab = tabId;
  document.querySelectorAll(".nav-item").forEach((b) => b.classList.remove("active"));
  document.querySelectorAll(".tab-panel").forEach((p) => p.classList.remove("active"));
  btn.classList.add("active");
  target.classList.add("active");
  syncMonitorPreviewState();
  syncPreviewLoop();
  if (tabId === "skins") {
    renderSkinGrid();
  } else if (tabId === "achievements") {
    renderAchievementsGrid();
  } else if (tabId === "monitor") {
    renderMonitorPreview();
  }
}

window.addEventListener("focus", () => {
  if (activeTab === "monitor") {
    syncMonitorPreviewState();
  }
});

document.querySelectorAll<HTMLButtonElement>(".nav-item").forEach((btn) => {
  btn.addEventListener("click", () => {
    if (btn.dataset.tab) {
      switchToTab(btn.dataset.tab);
    }
  });
});

// Controls
const sidebarDnd = document.getElementById("sidebar-dnd") as HTMLInputElement;
const skinGrid = document.getElementById("skin-grid") as HTMLDivElement;
const btnCopyPrompt = document.getElementById("btn-copy-prompt") as HTMLButtonElement;
const skinFileInput = document.getElementById("skin-file-input") as HTMLInputElement;
const skinJsonInput = document.getElementById("skin-json-input") as HTMLTextAreaElement;
const skinValidationEl = document.getElementById("skin-validation") as HTMLDivElement;
const previewCanvas = document.getElementById("preview-canvas") as HTMLCanvasElement;
const previewCtx = previewCanvas.getContext("2d")!;
const btnSaveSkin = document.getElementById("btn-save-skin") as HTMLButtonElement;

const breakInterval = document.getElementById("break-interval") as HTMLInputElement;
const breakIntervalVal = document.getElementById("break-interval-val") as HTMLSpanElement;
const idleReset = document.getElementById("idle-reset") as HTMLInputElement;
const idleResetVal = document.getElementById("idle-reset-val") as HTMLSpanElement;
const escalateAfter = document.getElementById("escalate-after") as HTMLInputElement;
const escalateAfterVal = document.getElementById("escalate-after-val") as HTMLSpanElement;
const soundEnabled = document.getElementById("sound-enabled") as HTMLInputElement;

const notifEnabled = document.getElementById("notif-enabled") as HTMLInputElement;
const replaceToasts = document.getElementById("replace-toasts") as HTMLInputElement;
const autoCheckUpdates = document.getElementById("auto-check-updates") as HTMLInputElement;
const notifDuration = document.getElementById("notif-duration") as HTMLInputElement;
const notifDurationVal = document.getElementById("notif-duration-val") as HTMLSpanElement;
const notifGroup = document.getElementById("notif-group") as HTMLInputElement;
const notifGroupVal = document.getElementById("notif-group-val") as HTMLSpanElement;
const ignoredApps = document.getElementById("ignored-apps") as HTMLInputElement;

const scaleRange = document.getElementById("scale-range") as HTMLInputElement;
const scaleVal = document.getElementById("scale-val") as HTMLSpanElement;
const bubbleFontRange = document.getElementById("bubble-font-range") as HTMLInputElement;
const bubbleFontVal = document.getElementById("bubble-font-val") as HTMLSpanElement;
const opacityRange = document.getElementById("opacity-range") as HTMLInputElement;
const opacityVal = document.getElementById("opacity-val") as HTMLSpanElement;
const followCursor = document.getElementById("follow-cursor") as HTMLInputElement;
const dockTaskbar = document.getElementById("dock-taskbar") as HTMLInputElement;
const hideFullscreen = document.getElementById("hide-fullscreen") as HTMLInputElement;
const autostart = document.getElementById("autostart") as HTMLInputElement;

const miniPlayerEnabled = document.getElementById("mini-player-enabled") as HTMLInputElement;
const audioReactive = document.getElementById("audio-reactive") as HTMLInputElement;
const dropToTrash = document.getElementById("drop-to-trash") as HTMLInputElement;
const watcherEnabled = document.getElementById("watcher-enabled") as HTMLInputElement;
const clipboardHelper = document.getElementById("clipboard-helper") as HTMLInputElement;
const dailySummaryEnabled = document.getElementById("daily-summary-enabled") as HTMLInputElement;
const dailySummaryTime = document.getElementById("daily-summary-time") as HTMLInputElement;
const achievementsGrid = document.getElementById("achievements-grid") as HTMLDivElement;
const btnUnequipAcc = document.getElementById("btn-unequip-acc") as HTMLButtonElement;

// PC Monitor controls
const sysMonitorEnabledEl = document.getElementById("sys-monitor-enabled") as HTMLInputElement;
const sysMonitorIntervalEl = document.getElementById("sys-monitor-interval") as HTMLInputElement;
const sysMonitorIntervalValEl = document.getElementById("sys-monitor-interval-val") as HTMLSpanElement;
const sysMonitorDiskEl = document.getElementById("sys-monitor-disk") as HTMLSelectElement;
const monitorPreviewHudEl = document.getElementById("monitor-preview-hud") as HTMLDivElement;
const smCheckboxes: Record<keyof SysMonitorMetrics, HTMLInputElement> = {
  cpu: document.getElementById("sm-cpu") as HTMLInputElement,
  ram: document.getElementById("sm-ram") as HTMLInputElement,
  gpu: document.getElementById("sm-gpu") as HTMLInputElement,
  vram: document.getElementById("sm-vram") as HTMLInputElement,
  diskIo: document.getElementById("sm-disk-io") as HTMLInputElement,
  diskSpace: document.getElementById("sm-disk-space") as HTMLInputElement,
  net: document.getElementById("sm-net") as HTMLInputElement,
  battery: document.getElementById("sm-battery") as HTMLInputElement,
  uptime: document.getElementById("sm-uptime") as HTMLInputElement,
};

function renderDriveOptions() {
  if (!sysMonitorDiskEl) return;
  const current = settings?.sysMonitorDisk || availableDrives[0] || "C:";
  const list = availableDrives.includes(current) ? availableDrives : [current, ...availableDrives];
  sysMonitorDiskEl.innerHTML = "";
  for (const drive of list) {
    const opt = document.createElement("option");
    opt.value = drive;
    opt.textContent = drive;
    sysMonitorDiskEl.appendChild(opt);
  }
  sysMonitorDiskEl.value = current;
}

function renderMonitorPreview() {
  if (!monitorPreviewHudEl || !settings) return;
  const metrics = normalizeSysMonitorMetrics(settings.sysMonitorMetrics);
  const s = t();
  if (!hasAnyEnabledMetric(metrics)) {
    monitorPreviewHudEl.innerHTML = `<div class="sm-empty">${s.monitorPreviewEmpty}</div>`;
    return;
  }
  renderSysMonitorRows(monitorPreviewHudEl, lastMonitorMetrics, metrics, getLang(), {
    showBatteryHintWhenAbsent: true,
    noBatteryLabel: s.smNoBattery,
  });
}

async function commitSettings(patch: Partial<AppSettings>) {
  settings = { ...settings, ...patch };
  syncFormFromSettings();
  try {
    settings = await invoke<AppSettings>("update_settings", { newSettings: settings });
    syncFormFromSettings();
  } catch (err) {
    showToast(`${t().toastSaveError}: ${String(err)}`);
  }
}

function syncFormFromSettings() {
  applyUiLanguage();
  const s = t();
  sidebarDnd.checked = settings.dnd;

  breakInterval.value = String(settings.breakIntervalMin);
  breakIntervalVal.textContent = `${settings.breakIntervalMin} ${s.unitMin}`;
  idleReset.value = String(settings.idleResetMin);
  idleResetVal.textContent = `${settings.idleResetMin} ${s.unitMin}`;
  escalateAfter.value = String(settings.escalateAfterMin);
  escalateAfterVal.textContent = `${settings.escalateAfterMin} ${s.unitMin}`;
  soundEnabled.checked = settings.soundEnabled;

  notifEnabled.checked = settings.notificationsEnabled;
  replaceToasts.checked = Boolean(settings.replaceWindowsToasts);
  autoCheckUpdates.checked = settings.autoCheckUpdates !== false;
  notifDuration.value = String(settings.notificationDurationSec);
  notifDurationVal.textContent = `${settings.notificationDurationSec} ${s.unitSec}`;
  notifGroup.value = String(settings.notificationGroupSec);
  notifGroupVal.textContent = `${settings.notificationGroupSec} ${s.unitSec}`;
  ignoredApps.value = settings.ignoredApps.join(", ");

  scaleRange.value = String(settings.scale);
  scaleVal.textContent = `${Math.round(settings.scale * 100)}%`;
  const bf = settings.bubbleFontSize || 13;
  bubbleFontRange.value = String(bf);
  bubbleFontVal.textContent = `${bf} px`;
  opacityRange.value = String(settings.opacity);
  opacityVal.textContent = `${Math.round(settings.opacity * 100)}%`;
  followCursor.checked = settings.followCursor;
  dockTaskbar.checked = Boolean(settings.dockToTaskbar);
  hideFullscreen.checked = settings.hideInFullscreen;
  autostart.checked = settings.autostart;

  miniPlayerEnabled.checked = settings.miniPlayerEnabled !== false;
  audioReactive.checked = settings.audioReactive !== false;
  dropToTrash.checked = settings.dropToTrash !== false;
  watcherEnabled.checked = settings.watcherEnabled !== false;
  clipboardHelper.checked = settings.clipboardHelper !== false;
  dailySummaryEnabled.checked = settings.dailySummaryEnabled !== false;
  dailySummaryTime.value = settings.dailySummaryTime || "18:00";
  dailySummaryTime.disabled = !dailySummaryEnabled.checked;

  const sm = normalizeSysMonitorMetrics(settings.sysMonitorMetrics);
  sysMonitorEnabledEl.checked = Boolean(settings.sysMonitorEnabled);
  const smInterval = Math.max(1, Math.min(5, settings.sysMonitorIntervalSec || 2));
  sysMonitorIntervalEl.value = String(smInterval);
  sysMonitorIntervalValEl.textContent = `${smInterval} ${s.unitSec}`;
  (Object.keys(smCheckboxes) as Array<keyof SysMonitorMetrics>).forEach((key) => {
    smCheckboxes[key].checked = sm[key];
  });
  renderDriveOptions();
  sysMonitorDiskEl.disabled = !sm.diskSpace;
  renderMonitorPreview();

  syncHotkeyButtons();

  if (activeTab === "skins") {
    renderSkinGrid();
  } else if (activeTab === "achievements") {
    renderAchievementsGrid();
  }
}

function renderAchievementsGrid() {
  if (!achievementsGrid) return;
  const lang = getLang();
  const s = t();
  const activeSkinObj =
    skins.find((sk) => sk.id === settings?.activeSkinId)?.skin ?? skins[0]?.skin;

  achievementsGrid.innerHTML = "";
  for (const def of ACHIEVEMENTS) {
    const unlocked = achievements.unlocked.includes(def.id);
    const equipped = achievements.equippedAccessory === def.accessory;
    const cur = def.getCurrent(achievements.stats);
    const pct = Math.min(100, Math.round((cur / def.target) * 100));

    const card = document.createElement("div");
    card.className = `ach-card${unlocked ? " unlocked" : ""}${equipped ? " equipped" : ""}`;

    const top = document.createElement("div");
    top.className = "ach-top";

    const c = document.createElement("canvas");
    c.className = "ach-preview";
    c.width = 124;
    c.height = 116;
    if (activeSkinObj) {
      const cctx = c.getContext("2d")!;
      renderSkinToCanvas(
        cctx,
        activeSkinObj,
        {
          mood: unlocked ? "happy" : "neutral",
          blinking: false,
          talkPhase: 0,
          gazeX: 0,
          gazeY: 0,
          bobY: 0,
          shakeX: 0,
          equippedAccessory: def.accessory,
        },
        c.width,
        c.height
      );
    }

    const info = document.createElement("div");
    info.className = "ach-info";
    info.innerHTML = `
      <div class="ach-title"><span>${def.icon}</span><span>${def.title[lang]}</span></div>
      <div class="ach-acc">${def.accessoryName[lang]}</div>
    `;

    top.appendChild(c);
    top.appendChild(info);

    const desc = document.createElement("div");
    desc.className = "ach-desc";
    desc.textContent = def.desc[lang];

    const prog = document.createElement("div");
    prog.className = "ach-progress";
    prog.innerHTML = `
      <div class="ach-progress-row">
        <span>${def.formatProgress(cur, def.target, lang)}</span>
        <span>${pct}%</span>
      </div>
      <div class="ach-bar"><div class="ach-fill" style="width:${pct}%"></div></div>
    `;

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `base-button ${
      equipped ? "base-button--primary" : "base-button--secondary"
    } full`;
    btn.disabled = !unlocked;
    btn.textContent = !unlocked ? s.accLocked : equipped ? s.accEquipped : s.accEquip;
    btn.addEventListener("click", async () => {
      if (!unlocked) return;
      const nextAcc: AccessoryId | null = equipped ? null : def.accessory;
      try {
        achievements = await invoke<AchievementsData>("equip_accessory", {
          accessoryId: nextAcc,
        });
        renderAchievementsGrid();
        showToast(
          nextAcc ? s.toastAccessoryEquipped(def.accessoryName[lang]) : s.toastAccessoryRemoved
        );
      } catch (err) {
        showToast(`${s.toastSaveError}: ${String(err)}`);
      }
    });

    card.appendChild(top);
    card.appendChild(desc);
    card.appendChild(prog);
    card.appendChild(btn);
    achievementsGrid.appendChild(card);
  }
}

function renderSkinGrid() {
  skinGrid.innerHTML = "";
  for (const rec of skins) {
    const card = document.createElement("div");
    card.className = `skin-card ${rec.id === settings.activeSkinId ? "active" : ""}`;
    card.dataset.skinId = rec.id;

    const c = document.createElement("canvas");
    c.width = 160;
    c.height = 148;
    const cctx = c.getContext("2d")!;
    renderSkinToCanvas(
      cctx,
      rec.skin,
      {
        mood: "neutral",
        blinking: false,
        talkPhase: 0,
        gazeX: 0,
        gazeY: 0,
        bobY: 0,
        shakeX: 0,
      },
      c.width,
      c.height
    );

    const nameEl = document.createElement("div");
    nameEl.className = "skin-card-name";
    nameEl.textContent = rec.name;

    const tagEl = document.createElement("div");
    tagEl.className = "skin-card-meta";
    tagEl.textContent = rec.builtin ? t().skinMetaBuiltin : t().skinMetaCustom;

    card.appendChild(c);
    card.appendChild(nameEl);
    card.appendChild(tagEl);

    const actionsEl = document.createElement("div");
    actionsEl.className = "skin-card-actions";

    // Export / Share JSON button (works for both built-in and custom skins)
    const exportBtn = document.createElement("button");
    exportBtn.className = "skin-card-export";
    exportBtn.type = "button";
    exportBtn.title = t().skinExportTitle;
    exportBtn.innerHTML = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/></svg>`;
    exportBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      exportSkinAsJson(rec);
    });
    actionsEl.appendChild(exportBtn);

    if (!rec.builtin) {
      const delBtn = document.createElement("button");
      delBtn.className = "skin-card-del";
      delBtn.type = "button";
      delBtn.title = t().skinDeleteTitle;
      delBtn.innerHTML = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>`;
      delBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        openDeleteModal(rec);
      });
      actionsEl.appendChild(delBtn);
    }

    card.appendChild(actionsEl);

    card.addEventListener("click", () => {
      void commitSettings({ activeSkinId: rec.id });
    });

    skinGrid.appendChild(card);
  }
}

async function exportSkinAsJson(rec: SkinRecord) {
  const json = JSON.stringify(rec.skin, null, 2);
  try {
    const savedPath = await invoke<string | null>("export_skin_to_file", {
      defaultName: `${rec.id}.json`,
      rawJson: json,
    });
    if (savedPath) {
      showToast(t().toastSkinExported(rec.name));
    }
  } catch (err) {
    showToast(`${t().toastSaveError}: ${String(err)}`);
  }
}

// Delete skin confirmation modal
const deleteModalEl = document.getElementById("delete-modal") as HTMLDivElement | null;
const deleteModalDescEl = document.getElementById("delete-modal-desc") as HTMLParagraphElement | null;
const btnModalCancel = document.getElementById("btn-modal-cancel") as HTMLButtonElement | null;
const btnModalConfirm = document.getElementById("btn-modal-confirm") as HTMLButtonElement | null;
let pendingDeleteSkin: SkinRecord | null = null;

function openDeleteModal(rec: SkinRecord) {
  pendingDeleteSkin = rec;
  if (deleteModalDescEl) deleteModalDescEl.textContent = t().deleteModalDesc(rec.name);
  deleteModalEl?.classList.remove("hidden");
}

function closeDeleteModal() {
  pendingDeleteSkin = null;
  deleteModalEl?.classList.add("hidden");
}

btnModalCancel?.addEventListener("click", () => closeDeleteModal());
deleteModalEl?.addEventListener("click", (e) => {
  if (e.target === deleteModalEl) closeDeleteModal();
});
btnModalConfirm?.addEventListener("click", async () => {
  const rec = pendingDeleteSkin;
  closeDeleteModal();
  if (!rec) return;
  await invoke("delete_custom_skin", { id: rec.id });
  if (settings.activeSkinId === rec.id) {
    await commitSettings({ activeSkinId: skins[0].id });
  }
  skins = await loadAllSkins();
  renderSkinGrid();
  showToast(t().toastSkinDeleted);
});

// Skin Studio live validation & preview
function evaluateDraftJson() {
  const raw = skinJsonInput.value.trim();
  if (!raw) {
    draftSkin = null;
    btnSaveSkin.disabled = true;
    skinValidationEl.className = "validation-box hidden";
    previewCtx.clearRect(0, 0, previewCanvas.width, previewCanvas.height);
    return;
  }

  const res = validateSkinJson(raw);
  if (res.valid && res.skin) {
    draftSkin = res.skin;
    btnSaveSkin.disabled = false;
    skinValidationEl.className = "validation-box ok";
    skinValidationEl.textContent = `✓ ${res.skin.name}: ${t().validationOk}`;
  } else {
    draftSkin = null;
    btnSaveSkin.disabled = true;
    skinValidationEl.className = "validation-box err";
    skinValidationEl.innerHTML = res.errors.map((e) => `• ${e}`).join("<br>");
  }
}

function computePreviewBlinkStage(now: number): 0 | 1 | 2 {
  const cycle = now % 3400;
  if (cycle < 40) return 1;
  if (cycle < 130) return 2;
  if (cycle < 175) return 1;
  return 0;
}

function animatePreview(now: number) {
  previewRafId = null;
  if (activeTab !== "skins" || document.hidden) return;
  const timeSec = now / 1000;
  const blinkStage = computePreviewBlinkStage(now);

  const skinToShow = draftSkin ?? skins.find((s) => s.id === settings?.activeSkinId)?.skin;
  if (skinToShow) {
    let gx = Math.sin(timeSec * 1.15) * 0.7;
    let gy = Math.cos(timeSec * 0.85) * 0.35;
    let bobY = Math.round(Math.sin(timeSec * (previewMood === "sleepy" ? 1.8 : 2.8)) * 2);
    let shakeX = 0;
    let bodyFrame: BodyFrameHint = Math.floor(now / 520) % 2 === 0 ? "base" : "idle2";
    let pupilSize: "S" | "M" | "L" = "M";
    let blushAlpha = 0;
    let glitchIntensity = 0;
    let idleScene: IdleSceneKind = "none";
    let butterflyPos: [number, number] | null = null;
    let showPillow = false;

    if (previewMood === "happy") {
      bobY = -Math.round(Math.abs(Math.sin(timeSec * 4.8)) * 3);
      bodyFrame = Math.floor(now / 340) % 2 === 0 ? "happy" : "base";
      pupilSize = "L";
      blushAlpha = 0.45;
      idleScene = "wave_hello";
    } else if (previewMood === "heart") {
      bobY = -Math.round(Math.abs(Math.sin(timeSec * 4.2)) * 2);
      bodyFrame = Math.floor(now / 380) % 2 === 0 ? "happy" : "idle2";
      pupilSize = "L";
      blushAlpha = 0.85;
    } else if (previewMood === "excited") {
      bobY = -Math.round(Math.abs(Math.sin(timeSec * 6.0)) * 5);
      bodyFrame = Math.floor(now / 260) % 2 === 0 ? "bounce" : "happy";
      pupilSize = "L";
      idleScene = "juggling";
      gx = Math.sin(timeSec * 4.5) * 0.65;
      gy = -0.7;
    } else if (previewMood === "angry") {
      shakeX = Math.round(Math.sin(timeSec * 32) * 2);
      bobY = -Math.round(Math.abs(Math.sin(timeSec * 5.5)) * 3);
      bodyFrame = Math.floor(now / 200) % 2 === 0 ? "angry" : "bounce";
      pupilSize = "S";
    } else if (previewMood === "sleepy") {
      bobY = Math.round(Math.sin(timeSec * 1.8) * 1);
      bodyFrame = "sleep";
      showPillow = true;
    } else if (previewMood === "surprised") {
      pupilSize = "L";
      idleScene = "butterfly_chase";
      const sp = (timeSec * 0.18) % 1;
      const bx = Math.round(28 + 124 * sp + Math.sin(sp * Math.PI * 3) * 12);
      const by = Math.round(24 + Math.sin(sp * Math.PI * 2.5) * 12);
      butterflyPos = [bx, by];
      gx = Math.max(-1, Math.min(1, (bx - 90) / 48));
      gy = Math.max(-1, Math.min(1, (by - 78) / 48));
      bodyFrame = Math.floor(now / 320) % 2 === 0 ? "base" : "idle2";
    } else if (previewMood === "glitch") {
      glitchIntensity = 0.85;
      shakeX = Math.round((Math.random() - 0.5) * 4);
      pupilSize = "S";
    } else if (previewMood === "dizzy") {
      shakeX = Math.round(Math.sin(timeSec * 4.5) * 2);
    }

    renderSkinToCanvas(
      previewCtx,
      skinToShow,
      {
        mood: previewMood,
        blinking: previewMood !== "sleepy" && blinkStage === 2,
        blinkStage: previewMood === "sleepy" ? 0 : blinkStage,
        talkPhase: 0,
        gazeX: gx,
        gazeY: gy,
        bobY,
        shakeX,
        pupilSize,
        bodyFrame,
        idleScene,
        sceneProgress: (timeSec * 0.2) % 1,
        butterflyPos,
        showPillow,
        blushAlpha,
        glitchIntensity,
        vfxTime: timeSec,
      },
      previewCanvas.width,
      previewCanvas.height
    );
  }
  if (activeTab === "skins" && !document.hidden) {
    previewTimerId = window.setTimeout(() => {
      previewTimerId = null;
      if (activeTab === "skins" && !document.hidden) {
        previewRafId = requestAnimationFrame(animatePreview);
      }
    }, 42);
  }
}

// Event listeners
btnCopyPrompt.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(SKIN_PROMPT);
    showToast(t().toastPromptCopied);
  } catch {
    const ta = document.createElement("textarea");
    ta.value = SKIN_PROMPT;
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    ta.remove();
    showToast(t().toastPromptCopied);
  }
});

skinJsonInput.addEventListener("input", () => evaluateDraftJson());

skinFileInput.addEventListener("change", async () => {
  const file = skinFileInput.files?.[0];
  if (!file) return;
  const text = await file.text();
  skinJsonInput.value = text;
  evaluateDraftJson();
  skinFileInput.value = "";
});

document.querySelectorAll<HTMLButtonElement>(".mood-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".mood-btn").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    previewMood = btn.dataset.mood as CompanionMood;
  });
});

btnSaveSkin.addEventListener("click", async () => {
  if (!draftSkin) return;
  try {
    const savedId = await invoke<string>("save_custom_skin", {
      id: draftSkin.id,
      rawJson: JSON.stringify(draftSkin),
    });
    skins = await loadAllSkins();
    await commitSettings({ activeSkinId: savedId });
    renderSkinGrid();
    skinJsonInput.value = "";
    evaluateDraftJson();
    showToast(t().toastSkinSaved);
  } catch (err) {
    showToast(`${t().toastSaveError}: ${String(err)}`);
  }
});

sidebarDnd.addEventListener("change", () => void commitSettings({ dnd: sidebarDnd.checked }));
breakInterval.addEventListener("input", () => {
  breakIntervalVal.textContent = `${breakInterval.value} ${t().unitMin}`;
});
breakInterval.addEventListener("change", () =>
  void commitSettings({ breakIntervalMin: Number(breakInterval.value) })
);

idleReset.addEventListener("input", () => {
  idleResetVal.textContent = `${idleReset.value} ${t().unitMin}`;
});
idleReset.addEventListener("change", () =>
  void commitSettings({ idleResetMin: Number(idleReset.value) })
);

escalateAfter.addEventListener("input", () => {
  escalateAfterVal.textContent = `${escalateAfter.value} ${t().unitMin}`;
});
escalateAfter.addEventListener("change", () =>
  void commitSettings({ escalateAfterMin: Number(escalateAfter.value) })
);

soundEnabled.addEventListener("change", () =>
  void commitSettings({ soundEnabled: soundEnabled.checked })
);

notifEnabled.addEventListener("change", () =>
  void commitSettings({ notificationsEnabled: notifEnabled.checked })
);
replaceToasts.addEventListener("change", () =>
  void commitSettings({ replaceWindowsToasts: replaceToasts.checked })
);
autoCheckUpdates.addEventListener("change", () =>
  void commitSettings({ autoCheckUpdates: autoCheckUpdates.checked })
);
notifDuration.addEventListener("input", () => {
  notifDurationVal.textContent = `${notifDuration.value} ${t().unitSec}`;
});
notifDuration.addEventListener("change", () =>
  void commitSettings({ notificationDurationSec: Number(notifDuration.value) })
);
notifGroup.addEventListener("input", () => {
  notifGroupVal.textContent = `${notifGroup.value} ${t().unitSec}`;
});
notifGroup.addEventListener("change", () =>
  void commitSettings({ notificationGroupSec: Number(notifGroup.value) })
);
ignoredApps.addEventListener("change", () => {
  const list = ignoredApps.value
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  void commitSettings({ ignoredApps: list });
});

scaleRange.addEventListener("input", () => {
  scaleVal.textContent = `${Math.round(Number(scaleRange.value) * 100)}%`;
});
scaleRange.addEventListener("change", () =>
  void commitSettings({ scale: Number(scaleRange.value) })
);

bubbleFontRange.addEventListener("input", () => {
  bubbleFontVal.textContent = `${bubbleFontRange.value} px`;
});
bubbleFontRange.addEventListener("change", async () => {
  await commitSettings({ bubbleFontSize: Number(bubbleFontRange.value) });
  void invoke("trigger_test_notification");
});

opacityRange.addEventListener("input", () => {
  opacityVal.textContent = `${Math.round(Number(opacityRange.value) * 100)}%`;
});
opacityRange.addEventListener("change", () =>
  void commitSettings({ opacity: Number(opacityRange.value) })
);

followCursor.addEventListener("change", () =>
  void commitSettings({ followCursor: followCursor.checked })
);
dockTaskbar.addEventListener("change", () =>
  void commitSettings({ dockToTaskbar: dockTaskbar.checked })
);
hideFullscreen.addEventListener("change", () =>
  void commitSettings({ hideInFullscreen: hideFullscreen.checked })
);
autostart.addEventListener("change", () =>
  void commitSettings({ autostart: autostart.checked })
);

miniPlayerEnabled.addEventListener("change", () =>
  void commitSettings({ miniPlayerEnabled: miniPlayerEnabled.checked })
);
audioReactive.addEventListener("change", () =>
  void commitSettings({ audioReactive: audioReactive.checked })
);
dropToTrash.addEventListener("change", () =>
  void commitSettings({ dropToTrash: dropToTrash.checked })
);
watcherEnabled.addEventListener("change", () =>
  void commitSettings({ watcherEnabled: watcherEnabled.checked })
);
clipboardHelper.addEventListener("change", () =>
  void commitSettings({ clipboardHelper: clipboardHelper.checked })
);
dailySummaryEnabled.addEventListener("change", () => {
  dailySummaryTime.disabled = !dailySummaryEnabled.checked;
  void commitSettings({ dailySummaryEnabled: dailySummaryEnabled.checked });
});
dailySummaryTime.addEventListener("change", () => {
  if (/^\d{2}:\d{2}$/.test(dailySummaryTime.value)) {
    void commitSettings({ dailySummaryTime: dailySummaryTime.value });
  }
});

sysMonitorEnabledEl.addEventListener("change", () =>
  void commitSettings({ sysMonitorEnabled: sysMonitorEnabledEl.checked })
);
sysMonitorIntervalEl.addEventListener("input", () => {
  sysMonitorIntervalValEl.textContent = `${sysMonitorIntervalEl.value} ${t().unitSec}`;
});
sysMonitorIntervalEl.addEventListener("change", () =>
  void commitSettings({ sysMonitorIntervalSec: Number(sysMonitorIntervalEl.value) })
);
sysMonitorDiskEl.addEventListener("change", () =>
  void commitSettings({ sysMonitorDisk: sysMonitorDiskEl.value })
);
(Object.keys(smCheckboxes) as Array<keyof SysMonitorMetrics>).forEach((key) => {
  smCheckboxes[key].addEventListener("change", () => {
    const nextMetrics: SysMonitorMetrics = {
      ...normalizeSysMonitorMetrics(settings.sysMonitorMetrics),
      [key]: smCheckboxes[key].checked,
    };
    void commitSettings({ sysMonitorMetrics: nextMetrics });
  });
});

btnUnequipAcc?.addEventListener("click", async () => {
  try {
    achievements = await invoke<AchievementsData>("equip_accessory", { accessoryId: null });
    renderAchievementsGrid();
    showToast(t().toastAccessoryRemoved);
  } catch (err) {
    showToast(`${t().toastSaveError}: ${String(err)}`);
  }
});

document.getElementById("btn-test-break")?.addEventListener("click", () => {
  void invoke("trigger_test_break", { escalated: false });
});
document.getElementById("btn-test-escalate")?.addEventListener("click", () => {
  void invoke("trigger_test_break", { escalated: true });
});
document.getElementById("btn-reset-timer")?.addEventListener("click", () => {
  void invoke("reset_break_timer");
  showToast(t().toastTimerReset);
});
document.getElementById("btn-test-notif")?.addEventListener("click", () => {
  void invoke("trigger_test_notification");
});
document.getElementById("btn-reset-pos")?.addEventListener("click", () => {
  void invoke("reset_window_position");
  showToast(t().toastPosReset);
});

// One-click GitHub Releases self-updater
interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  downloadUrl: string | null;
  releaseUrl: string;
  notes: string;
}

const updateStatusEl = document.getElementById("update-status") as HTMLParagraphElement | null;
const btnCheckUpdates = document.getElementById("btn-check-updates") as HTMLButtonElement | null;
const btnInstallUpdate = document.getElementById("btn-install-update") as HTMLButtonElement | null;
let pendingUpdateUrl: string | null = null;
let appVersion = "1.1.0";

void invoke<string>("get_app_version")
  .then((v) => {
    appVersion = v;
    if (updateStatusEl) updateStatusEl.textContent = `${t().updatesVersionLabel}: v${appVersion}`;
  })
  .catch(() => {});

btnCheckUpdates?.addEventListener("click", async () => {
  if (!btnCheckUpdates) return;
  btnCheckUpdates.disabled = true;
  btnCheckUpdates.textContent = t().btnCheckingUpdates;
  try {
    const info = await invoke<UpdateInfo>("check_for_updates");
    appVersion = info.currentVersion;
    if (info.hasUpdate && info.downloadUrl) {
      pendingUpdateUrl = info.downloadUrl;
      if (updateStatusEl) {
        updateStatusEl.textContent = `${t().updateAvailable(info.latestVersion)} (v${info.currentVersion} → v${info.latestVersion})`;
      }
      if (btnInstallUpdate) btnInstallUpdate.style.display = "";
      showToast(t().updateAvailable(info.latestVersion));
    } else {
      pendingUpdateUrl = null;
      if (btnInstallUpdate) btnInstallUpdate.style.display = "none";
      if (updateStatusEl) {
        updateStatusEl.textContent = `${t().updateUpToDate} (v${info.currentVersion})`;
      }
      showToast(t().updateUpToDate);
    }
  } catch (err) {
    if (updateStatusEl) updateStatusEl.textContent = `${t().updateError}: ${String(err)}`;
    showToast(t().updateError);
  } finally {
    btnCheckUpdates.disabled = false;
    btnCheckUpdates.textContent = t().btnCheckUpdates;
  }
});

btnInstallUpdate?.addEventListener("click", async () => {
  if (!pendingUpdateUrl || !btnInstallUpdate) return;
  btnInstallUpdate.disabled = true;
  btnInstallUpdate.textContent = t().btnInstallingUpdate;
  try {
    await invoke("install_update", { downloadUrl: pendingUpdateUrl });
  } catch (err) {
    showToast(`${t().updateError}: ${String(err)}`);
    btnInstallUpdate.disabled = false;
    btnInstallUpdate.textContent = t().btnInstallUpdate;
  }
});

async function init() {
  try {
    settings = await invoke<AppSettings>("get_settings");
    try {
      const drives = await invoke<string[]>("list_local_drives");
      if (drives.length > 0) availableDrives = drives;
    } catch {
      // keep fallback ["C:"]
    }
    skins = await loadAllSkins();
    const loadedAch = await invoke<AchievementsData>("get_achievements");
    achievements = {
      stats: { ...DEFAULT_ACHIEVEMENTS.stats, ...loadedAch.stats },
      unlocked: loadedAch.unlocked ?? [],
      equippedAccessory: loadedAch.equippedAccessory ?? null,
    };
    syncFormFromSettings();
    renderSkinGrid();
    renderAchievementsGrid();
  } catch (err) {
    console.error("Failed to initialize settings window:", err);
  }

  await listen<AppSettings>("settings-updated", (event) => {
    settings = event.payload;
    syncFormFromSettings();
  });

  await listen("skins-updated", async () => {
    skins = await loadAllSkins();
    renderSkinGrid();
    renderAchievementsGrid();
  });

  await listen<AchievementsData>("achievements-updated", (event) => {
    achievements = {
      stats: { ...DEFAULT_ACHIEVEMENTS.stats, ...event.payload.stats },
      unlocked: event.payload.unlocked ?? [],
      equippedAccessory: event.payload.equippedAccessory ?? null,
    };
    renderAchievementsGrid();
  });

  await listen<string>("settings-switch-tab", (event) => {
    if (typeof event.payload === "string") {
      switchToTab(event.payload);
    }
  });

  await listen<SysMetricsPayload>("sys-metrics", (event) => {
    lastMonitorMetrics = event.payload;
    if (activeTab === "monitor") {
      renderMonitorPreview();
    }
  });

  try {
    const initialTab = await invoke<string | null>("take_pending_settings_tab");
    if (initialTab) {
      switchToTab(initialTab);
    } else {
      syncPreviewLoop();
    }
  } catch {
    syncPreviewLoop();
  }
}

void init();

// ---------- Screenshot hotkeys ----------

const hotkeyRegionBtn = document.getElementById("hotkey-region") as HTMLButtonElement;
const hotkeyFullBtn = document.getElementById("hotkey-full") as HTMLButtonElement;
const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "ShiftLeft",
  "ShiftRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
]);
let recordingHotkey: "screenshotHotkey" | "screenshotFullHotkey" | null = null;

function prettyHotkey(combo: string): string {
  if (!combo) return t().shotHotkeyNone;
  return combo
    .split("+")
    .map((part) =>
      part
        .replace(/^Key/, "")
        .replace(/^Digit/, "")
        .replace(/^Control$/, "Ctrl")
        .replace(/^Super$/, "Win")
        .replace(/^PrintScreen$/, "PrtSc")
    )
    .join(" + ");
}

function syncHotkeyButtons() {
  const s = t();
  hotkeyRegionBtn.textContent =
    recordingHotkey === "screenshotHotkey" ? s.shotHotkeyPress : prettyHotkey(settings.screenshotHotkey ?? "");
  hotkeyFullBtn.textContent =
    recordingHotkey === "screenshotFullHotkey"
      ? s.shotHotkeyPress
      : prettyHotkey(settings.screenshotFullHotkey ?? "");
  hotkeyRegionBtn.classList.toggle("recording", recordingHotkey === "screenshotHotkey");
  hotkeyFullBtn.classList.toggle("recording", recordingHotkey === "screenshotFullHotkey");
}

async function saveHotkey(key: "screenshotHotkey" | "screenshotFullHotkey", combo: string) {
  recordingHotkey = null;
  await commitSettings({ [key]: combo } as Partial<AppSettings>);
  syncHotkeyButtons();
  try {
    await invoke("apply_screenshot_hotkeys");
    if (combo) showToast(t().shotHotkeySaved);
  } catch (err) {
    showToast(t().shotHotkeyError(String(err)));
  }
}

function comboFromEvent(e: KeyboardEvent): string | null {
  if (MODIFIER_CODES.has(e.code)) return null;
  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Control");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  const standalone = /^(F\d{1,2}|PrintScreen|Pause|ScrollLock|Insert)$/.test(e.code);
  if (mods.length === 0 && !standalone) return null;
  return [...mods, e.code].join("+");
}

function handleHotkeyKey(e: KeyboardEvent) {
  if (!recordingHotkey) return;
  e.preventDefault();
  e.stopPropagation();
  const key = recordingHotkey;
  if (e.type === "keydown" && e.code === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) {
    recordingHotkey = null;
    syncHotkeyButtons();
    return;
  }
  if (e.type === "keydown" && (e.code === "Backspace" || e.code === "Delete") && !e.ctrlKey && !e.altKey) {
    void saveHotkey(key, "");
    return;
  }
  // PrintScreen usually only arrives as keyup.
  if (e.type === "keyup" && e.code !== "PrintScreen") return;
  const combo = comboFromEvent(e);
  if (combo) void saveHotkey(key, combo);
}

window.addEventListener("keydown", handleHotkeyKey, true);
window.addEventListener("keyup", handleHotkeyKey, true);

hotkeyRegionBtn.addEventListener("click", () => {
  recordingHotkey = recordingHotkey === "screenshotHotkey" ? null : "screenshotHotkey";
  syncHotkeyButtons();
});
hotkeyFullBtn.addEventListener("click", () => {
  recordingHotkey = recordingHotkey === "screenshotFullHotkey" ? null : "screenshotFullHotkey";
  syncHotkeyButtons();
});
document.getElementById("hotkey-region-clear")?.addEventListener("click", () => {
  void saveHotkey("screenshotHotkey", "");
});
document.getElementById("hotkey-full-clear")?.addEventListener("click", () => {
  void saveHotkey("screenshotFullHotkey", "");
});
document.getElementById("btn-take-screenshot")?.addEventListener("click", () => {
  void invoke("take_screenshot", { mode: "region" });
});
