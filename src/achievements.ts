import type { AccessoryId, AchievementsData, AchievementStats, AppLanguage } from "./types";

export interface AchievementDef {
  id: string;
  accessory: AccessoryId;
  icon: string;
  target: number;
  getCurrent: (stats: AchievementStats) => number;
  formatProgress: (cur: number, target: number, lang: AppLanguage) => string;
  title: Record<AppLanguage, string>;
  desc: Record<AppLanguage, string>;
  accessoryName: Record<AppLanguage, string>;
}

export const DEFAULT_ACHIEVEMENTS: AchievementsData = {
  stats: {
    nightWorkSec: 0,
    musicSec: 0,
    cleanCount: 0,
    vibeSec: 0,
    breaksTaken: 0,
    totalActiveSec: 0,
    dropsEaten: 0,
    watchesCompleted: 0,
  },
  unlocked: [],
  equippedAccessory: null,
};

function fmtMin(sec: number, targetSec: number, lang: AppLanguage): string {
  const m = Math.min(Math.floor(sec / 60), Math.floor(targetSec / 60));
  const tm = Math.floor(targetSec / 60);
  return lang === "en" ? `${m} / ${tm} min` : `${m} / ${tm} мин`;
}

function fmtCount(cur: number, target: number): string {
  return `${Math.min(cur, target)} / ${target}`;
}

export const ACHIEVEMENTS: AchievementDef[] = [
  {
    id: "night_owl",
    accessory: "night_cap",
    icon: "🌙",
    target: 10 * 60, // 10 minutes after midnight (00:00–05:00)
    getCurrent: (s) => s.nightWorkSec,
    formatProgress: fmtMin,
    title: { ru: "Ночная сова", en: "Night Owl" },
    desc: {
      ru: "Провести 10 минут за ПК ночью (с 00:00 до 05:00)",
      en: "Stay active at the PC for 10 min after midnight (00:00–05:00)",
    },
    accessoryName: { ru: "Ночной колпак", en: "Night Cap" },
  },
  {
    id: "tidy_master",
    accessory: "crown",
    icon: "👑",
    target: 5,
    getCurrent: (s) => s.cleanCount + s.dropsEaten,
    formatProgress: (c, t) => fmtCount(c, t),
    title: { ru: "Чистюля", en: "Clean Freak" },
    desc: {
      ru: "Удалить файлы в корзину или «скормить» их помощнику 5 раз",
      en: "Clean Recycle Bin or feed files to Pixel Pal 5 times",
    },
    accessoryName: { ru: "Золотая корона", en: "Gold Crown" },
  },
  {
    id: "meloman",
    accessory: "gold_headphones",
    icon: "🎧",
    target: 30 * 60, // 30 minutes of music
    getCurrent: (s) => s.musicSec,
    formatProgress: fmtMin,
    title: { ru: "Меломан", en: "Audiophile" },
    desc: {
      ru: "Послушать музыку вместе с помощником 30 минут",
      en: "Listen to music together for 30 minutes",
    },
    accessoryName: { ru: "Золотые наушники", en: "Gold Headphones" },
  },
  {
    id: "vibecoder",
    accessory: "deal_glasses",
    icon: "🕶️",
    target: 20 * 60, // 20 minutes vibecoding
    getCurrent: (s) => s.vibeSec,
    formatProgress: fmtMin,
    title: { ru: "Вайбкодер", en: "Vibecoder" },
    desc: {
      ru: "Провайбкодить 20 минут в AI-редакторе или агенте",
      en: "Spend 20 minutes vibecoding in an AI editor or agent",
    },
    accessoryName: { ru: "Очки «Deal With It»", en: "Deal With It Shades" },
  },
  {
    id: "zen_breaks",
    accessory: "halo",
    icon: "😇",
    target: 3,
    getCurrent: (s) => s.breaksTaken,
    formatProgress: (c, t) => fmtCount(c, t),
    title: { ru: "Стальные нервы", en: "Healthy Habit" },
    desc: {
      ru: "Сделать 3 перерыва по напоминанию помощника",
      en: "Take 3 breaks when reminded by Pixel Pal",
    },
    accessoryName: { ru: "Пиксельный нимб", en: "Pixel Halo" },
  },
  {
    id: "veteran",
    accessory: "top_hat",
    icon: "🎩",
    target: 120 * 60, // 2 hours total active time
    getCurrent: (s) => s.totalActiveSec,
    formatProgress: fmtMin,
    title: { ru: "Старожил", en: "Old Friend" },
    desc: {
      ru: "Провести 2 часа за ПК вместе с Pixel Pal",
      en: "Spend 2 active hours together with Pixel Pal",
    },
    accessoryName: { ru: "Цилиндр", en: "Top Hat" },
  },
];

export function evaluateAchievements(data: AchievementsData): AchievementDef[] {
  const newlyUnlocked: AchievementDef[] = [];
  for (const def of ACHIEVEMENTS) {
    if (data.unlocked.includes(def.id)) continue;
    if (def.getCurrent(data.stats) >= def.target) {
      data.unlocked.push(def.id);
      newlyUnlocked.push(def);
    }
  }
  return newlyUnlocked;
}
