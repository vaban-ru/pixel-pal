use crate::storage::{AchievementStats, AchievementsData};

#[derive(Clone, Copy)]
pub struct AchievementDef {
    pub id: &'static str,
    pub accessory: &'static str,
    pub icon: &'static str,
    pub target: u64,
    pub is_time_sec: bool,
    pub title_ru: &'static str,
    pub title_en: &'static str,
    pub desc_ru: &'static str,
    pub desc_en: &'static str,
    pub accessory_name_ru: &'static str,
    pub accessory_name_en: &'static str,
}

impl AchievementDef {
    pub fn current(&self, stats: &AchievementStats) -> u64 {
        match self.id {
            "night_owl" => stats.night_work_sec,
            "tidy_master" => stats.clean_count + stats.drops_eaten,
            "meloman" => stats.music_sec,
            "vibecoder" => stats.vibe_sec,
            "zen_breaks" => stats.breaks_taken,
            "veteran" => stats.total_active_sec,
            _ => 0,
        }
    }

    pub fn title(&self, lang: &str) -> &'static str {
        if lang == "en" {
            self.title_en
        } else {
            self.title_ru
        }
    }

    pub fn desc(&self, lang: &str) -> &'static str {
        if lang == "en" {
            self.desc_en
        } else {
            self.desc_ru
        }
    }

    pub fn accessory_name(&self, lang: &str) -> &'static str {
        if lang == "en" {
            self.accessory_name_en
        } else {
            self.accessory_name_ru
        }
    }

    pub fn format_progress(&self, stats: &AchievementStats, lang: &str) -> String {
        let cur = self.current(stats).min(self.target);
        if self.is_time_sec {
            let m = cur / 60;
            let tm = self.target / 60;
            if lang == "en" {
                format!("{m} / {tm} min")
            } else {
                format!("{m} / {tm} мин")
            }
        } else {
            format!("{cur} / {}", self.target)
        }
    }
}

pub const ACHIEVEMENTS: &[AchievementDef] = &[
    AchievementDef {
        id: "night_owl",
        accessory: "night_cap",
        icon: "🌙",
        target: 10 * 60,
        is_time_sec: true,
        title_ru: "Ночная сова",
        title_en: "Night Owl",
        desc_ru: "Провести 10 минут за ПК ночью (с 00:00 до 05:00)",
        desc_en: "Stay active at the PC for 10 min after midnight (00:00–05:00)",
        accessory_name_ru: "Ночной колпак",
        accessory_name_en: "Night Cap",
    },
    AchievementDef {
        id: "tidy_master",
        accessory: "crown",
        icon: "👑",
        target: 5,
        is_time_sec: false,
        title_ru: "Чистюля",
        title_en: "Clean Freak",
        desc_ru: "Удалить файлы в корзину или «скормить» их помощнику 5 раз",
        desc_en: "Clean Recycle Bin or feed files to Pixel Pal 5 times",
        accessory_name_ru: "Золотая корона",
        accessory_name_en: "Gold Crown",
    },
    AchievementDef {
        id: "meloman",
        accessory: "gold_headphones",
        icon: "🎧",
        target: 30 * 60,
        is_time_sec: true,
        title_ru: "Меломан",
        title_en: "Audiophile",
        desc_ru: "Послушать музыку вместе с помощником 30 минут",
        desc_en: "Listen to music together for 30 minutes",
        accessory_name_ru: "Золотые наушники",
        accessory_name_en: "Gold Headphones",
    },
    AchievementDef {
        id: "vibecoder",
        accessory: "deal_glasses",
        icon: "🕶️",
        target: 20 * 60,
        is_time_sec: true,
        title_ru: "Вайбкодер",
        title_en: "Vibecoder",
        desc_ru: "Провайбкодить 20 минут в AI-редакторе или агенте",
        desc_en: "Spend 20 minutes vibecoding in an AI editor or agent",
        accessory_name_ru: "Очки «Deal With It»",
        accessory_name_en: "Deal With It Shades",
    },
    AchievementDef {
        id: "zen_breaks",
        accessory: "halo",
        icon: "😇",
        target: 3,
        is_time_sec: false,
        title_ru: "Стальные нервы",
        title_en: "Healthy Habit",
        desc_ru: "Сделать 3 перерыва по напоминанию помощника",
        desc_en: "Take 3 breaks when reminded by Pixel Pal",
        accessory_name_ru: "Пиксельный нимб",
        accessory_name_en: "Pixel Halo",
    },
    AchievementDef {
        id: "veteran",
        accessory: "top_hat",
        icon: "🎩",
        target: 120 * 60,
        is_time_sec: true,
        title_ru: "Старожил",
        title_en: "Old Friend",
        desc_ru: "Провести 2 часа за ПК вместе с Pixel Pal",
        desc_en: "Spend 2 active hours together with Pixel Pal",
        accessory_name_ru: "Цилиндр",
        accessory_name_en: "Top Hat",
    },
];

pub fn evaluate_achievements(data: &mut AchievementsData) -> Vec<&'static AchievementDef> {
    let mut newly_unlocked = Vec::new();
    for def in ACHIEVEMENTS {
        if data.unlocked.iter().any(|u| u == def.id) {
            continue;
        }
        if def.current(&data.stats) >= def.target {
            data.unlocked.push(def.id.to_string());
            newly_unlocked.push(def);
        }
    }
    newly_unlocked
}
