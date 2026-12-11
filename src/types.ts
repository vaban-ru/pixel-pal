export type AppLanguage = "ru" | "en";

export interface AppSettings {
  language: AppLanguage;
  autoCheckUpdates: boolean;
  replaceWindowsToasts: boolean;
  bubbleFontSize: number;
  hubWidth?: number | null;
  hubHeight?: number | null;
  activeSkinId: string;
  scale: number;
  opacity: number;
  followCursor: boolean;
  hideInFullscreen: boolean;
  dockToTaskbar: boolean;
  dnd: boolean;
  autostart: boolean;
  breakIntervalMin: number;
  idleResetMin: number;
  escalateAfterMin: number;
  soundEnabled: boolean;
  notificationsEnabled: boolean;
  notificationDurationSec: number;
  notificationGroupSec: number;
  ignoredApps: string[];
  posX: number | null;
  posY: number | null;
  miniPlayerEnabled: boolean;
  audioReactive: boolean;
  dropToTrash: boolean;
  watcherEnabled: boolean;
  clipboardHelper: boolean;
  dailySummaryEnabled: boolean;
  dailySummaryTime: string;
  screenshotHotkey: string;
  screenshotFullHotkey: string;
  sysMonitorEnabled: boolean;
  sysMonitorIntervalSec: number;
  sysMonitorDisk: string;
  sysMonitorMetrics: SysMonitorMetrics;
}

export interface SysMonitorMetrics {
  cpu: boolean;
  ram: boolean;
  gpu: boolean;
  vram: boolean;
  diskIo: boolean;
  diskSpace: boolean;
  net: boolean;
  battery: boolean;
  uptime: boolean;
}

export interface SysMetricsPayload {
  cpuPct: number;
  ramPct: number;
  ramUsedGb: number;
  ramTotalGb: number;
  gpuPct: number | null;
  vramPct: number | null;
  vramUsedGb: number | null;
  vramTotalGb: number | null;
  diskReadMbs: number;
  diskWriteMbs: number;
  diskLetter: string;
  diskUsedPct: number | null;
  diskFreeGb: number | null;
  diskTotalGb: number | null;
  netDownKbs: number;
  netUpKbs: number;
  batteryPct: number | null;
  batteryCharging: boolean;
  uptimeSec: number;
}

export interface WinNotification {
  id: number;
  app_name: string;
  primary_id?: string;
  title: string;
  body: string;
}

export interface CustomSkinEntry {
  id: string;
  raw_json: string;
}

export interface SpriteDef {
  keys?: Record<string, string>;
  anchor?: [number, number];
  frames?: Record<string, string[]>;
  mirror?: string;
}

export interface EyeFrameSpec {
  pupil: "auto" | null;
  box?: [number, number, number, number];
  shift?: [number, number];
}

export interface SkinJson {
  format?: string;
  id: string;
  name: string;
  author?: string;
  accent?: string;
  colors: Record<string, string>;
  sprites: Record<string, SpriteDef>;
  eyes?: {
    label?: string;
    blurb?: string;
    sprites?: {
      eyeL?: string;
      eyeR?: string;
      pupilL?: string;
      pupilR?: string;
      frontL?: string;
      frontR?: string;
    };
    shift?: [number, number];
    converge?: number;
    pupils?: string[];
    pupilDefault?: string;
    frames?: Record<string, EyeFrameSpec>;
  };
  mouth?: string;
  faceBase?: string;
  headphones?: string;
  accessory?: string;
  layout?: {
    eyeOffset?: [number, number];
    mouthOffset?: [number, number];
  };
}

export type ActivityKind =
  | "idle"
  | "typing"
  | "music"
  | "cleaning"
  | "watching"
  | "coding"
  | "vibecoding"
  | "gaming"
  | "chatting"
  | "reading";

export interface ActivityState {
  activity: ActivityKind;
  isTyping: boolean;
  isMusic: boolean;
  isWatching: boolean;
  isCleaning: boolean;
  isInCall: boolean;
  appName: string;
  windowTitle: string;
  mediaTitle: string;
  mediaArtist: string;
  mediaPlaying: boolean;
  hasMediaSession: boolean;
}

export interface AudioBeatPayload {
  level: number;
  bass: number;
  beat: boolean;
  spike: boolean;
  bands: [number, number, number, number, number];
}

export interface WatcherStatusPayload {
  active: boolean;
  kind: "download" | "process" | "";
  name: string;
}

export interface WatcherDonePayload {
  kind: "download" | "process";
  name: string;
}

export type ClipboardReactionKind =
  | "color"
  | "timestamp"
  | "secret"
  | "jwt"
  | "shell_danger"
  | "error"
  | "uuid"
  | "ip"
  | "cron"
  | "math"
  | "url"
  | "json"
  | "base64"
  | "lorem"
  | "long_text"
  | "image";

export interface ClipboardReactionPayload {
  kind: ClipboardReactionKind;
  raw: string;
  display: string;
  hexColor: string | null;
  detail: string | null;
}

export interface ClipboardHistoryPayload {
  text: string;
}

export interface SystemEventPayload {
  kind:
    | "battery_plugged"
    | "battery_unplugged"
    | "battery_low"
    | "battery_full"
    | "usb_drive_in"
    | "usb_drive_out"
    | "audio_device_in"
    | "audio_device_out"
    | "device_connected"
    | "device_disconnected";
  detail: string;
}

export type AccessoryId =
  | "night_cap"
  | "crown"
  | "gold_headphones"
  | "deal_glasses"
  | "halo"
  | "top_hat";

export interface AchievementStats {
  nightWorkSec: number;
  musicSec: number;
  cleanCount: number;
  vibeSec: number;
  breaksTaken: number;
  totalActiveSec: number;
  dropsEaten: number;
  watchesCompleted: number;
}

export interface AchievementsData {
  stats: AchievementStats;
  unlocked: string[];
  equippedAccessory: AccessoryId | null;
}

export type CompanionMood =
  | "neutral"
  | "happy"
  | "excited"
  | "surprised"
  | "angry"
  | "sleepy"
  | "talking"
  | "heart"
  | "sad"
  | "bored"
  | "thinking"
  | "focus"
  | "suspicious"
  | "smug"
  | "glitch"
  | "dizzy"
  | "wink"
  | "yawn";

export interface SkinRecord {
  id: string;
  name: string;
  author?: string;
  builtin: boolean;
  skin: SkinJson;
}

export interface ValidationResult {
  valid: boolean;
  errors: string[];
  warnings: string[];
  skin?: SkinJson;
}
