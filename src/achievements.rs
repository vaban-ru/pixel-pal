//! Multi-tier achievement branches, 12 secret achievements, 5-slot equipment wardrobe,
//! daily anti-farm limits, legacy v2.3.x / v2.4.0 migration, and friendship ranks.

use chrono::NaiveDate;

use crate::daily_stats::DailyStatsData;
use crate::storage::{AchievementStats, AchievementsData, DailyAchTracker};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;
pub const MAX_RANK_POINTS: u32 = 201;

// Daily anti-farm caps (limit achievement counters only; pet reacts normally)
pub const DAILY_LIMIT_VIBE_SEC: u64 = 8 * 3600;
pub const DAILY_LIMIT_MUSIC_SEC: u64 = 8 * 3600;
pub const DAILY_LIMIT_NIGHT_SEC: u64 = 3600;
pub const DAILY_LIMIT_BREAKS: u64 = 8;
pub const DAILY_LIMIT_CLEAN: u64 = 10;
pub const DAILY_LIMIT_WATCHES: u64 = 50;
pub const DAILY_LIMIT_THROWS: u64 = 30;
pub const DAILY_LIMIT_SCREENSHOTS: u64 = 20;
pub const DAY_TOGETHER_MIN_ACTIVE_SEC: u64 = 10 * 60;
pub const TYPIST_MIN_KEYS: u32 = 60;
pub const ZEN_DAY_ACTIVE_SEC: u64 = 2 * 3600;
pub const MULTI_ARMED_SEC: u64 = 10 * 60;
pub const WELCOME_BACK_DAYS: i64 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EquipSlot {
    Head,
    Eyes,
    Hand,
    Back,
    Aura,
}

impl EquipSlot {
    pub const ALL: [EquipSlot; 5] = [
        EquipSlot::Head,
        EquipSlot::Eyes,
        EquipSlot::Hand,
        EquipSlot::Back,
        EquipSlot::Aura,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Eyes => "eyes",
            Self::Hand => "hand",
            Self::Back => "back",
            Self::Aura => "aura",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "head" => Some(Self::Head),
            "eyes" => Some(Self::Eyes),
            "hand" => Some(Self::Hand),
            "back" => Some(Self::Back),
            "aura" => Some(Self::Aura),
            _ => None,
        }
    }

    pub const fn label(self, lang: &str) -> &'static str {
        let en = matches!(lang.as_bytes(), [b'e', b'n']);
        match (self, en) {
            (Self::Head, false) => "Голова",
            (Self::Head, true) => "Head",
            (Self::Eyes, false) => "Глаза",
            (Self::Eyes, true) => "Eyes",
            (Self::Hand, false) => "Рука",
            (Self::Hand, true) => "Hand",
            (Self::Back, false) => "Спина",
            (Self::Back, true) => "Back",
            (Self::Aura, false) => "Аура",
            (Self::Aura, true) => "Aura",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Tier {
    Bronze = 1,
    Silver = 2,
    Gold = 3,
    Platinum = 4,
    Legend = 5,
}

impl Tier {
    pub const fn level(self) -> u8 {
        self as u8
    }

    pub const fn from_level(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Bronze),
            2 => Some(Self::Silver),
            3 => Some(Self::Gold),
            4 => Some(Self::Platinum),
            5 => Some(Self::Legend),
            _ => None,
        }
    }

    pub const fn points(self) -> u32 {
        match self {
            Self::Bronze => 1,
            Self::Silver => 2,
            Self::Gold => 3,
            Self::Platinum => 5,
            Self::Legend => 8,
        }
    }

    pub const fn label(self, lang: &str) -> &'static str {
        let en = matches!(lang.as_bytes(), [b'e', b'n']);
        match (self, en) {
            (Self::Bronze, false) => "Бронза",
            (Self::Bronze, true) => "Bronze",
            (Self::Silver, false) => "Серебро",
            (Self::Silver, true) => "Silver",
            (Self::Gold, false) => "Золото",
            (Self::Gold, true) => "Gold",
            (Self::Platinum, false) => "Платина",
            (Self::Platinum, true) => "Platinum",
            (Self::Legend, false) => "Легенда",
            (Self::Legend, true) => "Legend",
        }
    }

    pub const fn color_rgb(self) -> [u8; 3] {
        match self {
            Self::Bronze => [0xcd, 0x7f, 0x32],
            Self::Silver => [0x94, 0xa3, 0xb8],
            Self::Gold => [0xfb, 0xbf, 0x24],
            Self::Platinum => [0x38, 0xbd, 0xf8],
            Self::Legend => [0xc0, 0x84, 0xfc],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricUnit {
    Seconds,
    Days,
    Count,
    Cpm,
}

#[derive(Clone, Copy, Debug)]
pub struct ItemDef {
    pub id: &'static str,
    pub slot: EquipSlot,
    /// Sprite key in `DEFAULT_ACTIVITY_SPRITES`, or `None` for procedural eyes/auras.
    pub sprite_key: Option<&'static str>,
    pub name_ru: &'static str,
    pub name_en: &'static str,
}

impl ItemDef {
    pub fn name(&self, lang: &str) -> &'static str {
        if lang == "en" {
            self.name_en
        } else {
            self.name_ru
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BranchTierDef {
    pub tier: Tier,
    pub target: u64,
    pub unit: MetricUnit,
    pub reward: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct BranchDef {
    pub id: &'static str,
    pub title_ru: &'static str,
    pub title_en: &'static str,
    pub desc_ru: &'static str,
    pub desc_en: &'static str,
    pub tiers: &'static [BranchTierDef],
}

impl BranchDef {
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

    pub fn max_level(&self) -> u8 {
        self.tiers.len() as u8
    }

    pub fn metric_for_tier(&self, stats: &AchievementStats, tier: Tier) -> u64 {
        match self.id {
            "veteran" => {
                if tier == Tier::Bronze {
                    stats.total_active_sec
                } else {
                    stats.days_together
                }
            }
            "vibecoder" => stats.vibe_sec,
            "zen_breaks" => stats.breaks_taken,
            "tidy_master" => stats.clean_count + stats.drops_eaten,
            "meloman" => stats.music_sec,
            "overseer" => stats.watches_completed,
            "typist" => stats.best_cpm as u64,
            "astronaut" => stats.throws,
            "reporter" => stats.screenshots,
            "night_owl" => stats.night_work_sec,
            _ => 0,
        }
    }

    pub fn next_tier(&self, current_level: u8) -> Option<&'static BranchTierDef> {
        self.tiers.get(current_level as usize)
    }

    pub fn format_value(val: u64, unit: MetricUnit, lang: &str) -> String {
        let en = lang == "en";
        match unit {
            MetricUnit::Seconds => {
                let mins = val / 60;
                if mins >= 60 {
                    let h = mins / 60;
                    let m = mins % 60;
                    if m == 0 {
                        if en { format!("{h}h") } else { format!("{h} ч") }
                    } else if en {
                        format!("{h}h {m}m")
                    } else {
                        format!("{h} ч {m} мин")
                    }
                } else if en {
                    format!("{mins}m")
                } else {
                    format!("{mins} мин")
                }
            }
            MetricUnit::Days => {
                if en {
                    if val == 1 { "1 day".into() } else { format!("{val} days") }
                } else {
                    format!("{val} дн.")
                }
            }
            MetricUnit::Cpm => {
                if en {
                    format!("{val} CPM")
                } else {
                    format!("{val} зн/мин")
                }
            }
            MetricUnit::Count => val.to_string(),
        }
    }

    pub fn format_progress(&self, stats: &AchievementStats, current_level: u8, lang: &str) -> String {
        if let Some(next) = self.next_tier(current_level) {
            let cur = self.metric_for_tier(stats, next.tier).min(next.target);
            format!(
                "{} / {}",
                Self::format_value(cur, next.unit, lang),
                Self::format_value(next.target, next.unit, lang)
            )
        } else if let Some(last) = self.tiers.last() {
            let cur = self.metric_for_tier(stats, last.tier);
            Self::format_value(cur, last.unit, lang)
        } else {
            String::new()
        }
    }

    pub fn format_remaining(&self, stats: &AchievementStats, current_level: u8, lang: &str) -> Option<String> {
        let next = self.next_tier(current_level)?;
        let cur = self.metric_for_tier(stats, next.tier);
        let rem = next.target.saturating_sub(cur);
        if rem == 0 {
            return None;
        }
        let val = match next.unit {
            MetricUnit::Seconds => {
                // Round up to at least 1 minute if seconds remain
                let rounded = rem.div_ceil(60) * 60;
                Self::format_value(rounded, MetricUnit::Seconds, lang)
            }
            _ => Self::format_value(rem, next.unit, lang),
        };
        if lang == "en" {
            Some(format!("{val} left"))
        } else {
            Some(format!("Осталось {val}"))
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SecretDef {
    pub id: &'static str,
    pub title_ru: &'static str,
    pub title_en: &'static str,
    pub hint_ru: &'static str,
    pub hint_en: &'static str,
    pub desc_ru: &'static str,
    pub desc_en: &'static str,
    pub reward: &'static str,
}

impl SecretDef {
    pub fn title(&self, lang: &str) -> &'static str {
        if lang == "en" { self.title_en } else { self.title_ru }
    }
    pub fn hint(&self, lang: &str) -> &'static str {
        if lang == "en" { self.hint_en } else { self.hint_ru }
    }
    pub fn desc(&self, lang: &str) -> &'static str {
        if lang == "en" { self.desc_en } else { self.desc_ru }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FriendshipRank {
    None,
    Acquaintance,
    Buddy,
    Friend,
    BestFriend,
    Legend,
}

impl FriendshipRank {
    pub const fn min_points(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Acquaintance => 1,
            Self::Buddy => 10,
            Self::Friend => 35,
            Self::BestFriend => 80,
            Self::Legend => 140,
        }
    }

    pub const fn from_points(pts: u32) -> Self {
        if pts >= 140 {
            Self::Legend
        } else if pts >= 80 {
            Self::BestFriend
        } else if pts >= 35 {
            Self::Friend
        } else if pts >= 10 {
            Self::Buddy
        } else if pts >= 1 {
            Self::Acquaintance
        } else {
            Self::None
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::None => Some(Self::Acquaintance),
            Self::Acquaintance => Some(Self::Buddy),
            Self::Buddy => Some(Self::Friend),
            Self::Friend => Some(Self::BestFriend),
            Self::BestFriend => Some(Self::Legend),
            Self::Legend => None,
        }
    }

    pub const fn title(self, lang: &str) -> &'static str {
        let en = matches!(lang.as_bytes(), [b'e', b'n']);
        match (self, en) {
            (Self::None, false) => "Новичок",
            (Self::None, true) => "Newcomer",
            (Self::Acquaintance, false) => "Знакомый",
            (Self::Acquaintance, true) => "Acquaintance",
            (Self::Buddy, false) => "Приятель",
            (Self::Buddy, true) => "Buddy",
            (Self::Friend, false) => "Друг",
            (Self::Friend, true) => "Friend",
            (Self::BestFriend, false) => "Лучший друг",
            (Self::BestFriend, true) => "Best Friend",
            (Self::Legend, false) => "Легенда",
            (Self::Legend, true) => "Legend",
        }
    }

    pub const fn unlocks_desc(self, lang: &str) -> &'static str {
        let en = matches!(lang.as_bytes(), [b'e', b'n']);
        match (self, en) {
            (Self::None, false) => "Первая награда откроет приветствие при запуске",
            (Self::None, true) => "First reward unlocks startup greeting",
            (Self::Acquaintance, false) => "Приветствие при запуске и взмах лапой",
            (Self::Acquaintance, true) => "Startup greeting and wave hello",
            (Self::Buddy, false) => "Новые фразы и танец под музыку",
            (Self::Buddy, true) => "New phrases and music dance",
            (Self::Friend, false) => "Сценки: рыбалка, рисование и самолётик",
            (Self::Friend, true) => "Idle scenes: fishing, drawing, paper plane",
            (Self::BestFriend, false) => "Трюки по клику: сальто, исчезновение, жонглирование",
            (Self::BestFriend, true) => "Click tricks: backflip, vanish, cursor juggling",
            (Self::Legend, false) => "Праздничная сценка и золотое имя в Хабе",
            (Self::Legend, true) => "Holiday/anniversary scene and gold name in Hub",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnlockNotice {
    BranchLevel {
        branch_id: &'static str,
        tier: Tier,
        item_id: &'static str,
    },
    Secret {
        secret_id: &'static str,
        item_id: &'static str,
    },
}

impl UnlockNotice {
    pub fn item_id(&self) -> &'static str {
        match self {
            Self::BranchLevel { item_id, .. } | Self::Secret { item_id, .. } => item_id,
        }
    }

    pub fn format_title(&self, lang: &str) -> String {
        match self {
            Self::BranchLevel { branch_id, tier, .. } => {
                let b = branch_by_id(branch_id).map(|b| b.title(lang)).unwrap_or(branch_id);
                format!("{b} ({})", tier.label(lang))
            }
            Self::Secret { secret_id, .. } => {
                secret_by_id(secret_id).map(|s| s.title(lang)).unwrap_or(secret_id).to_string()
            }
        }
    }
}

// ============================================================================
// Master Item Catalog (60 items: 48 branch + 12 secret)
// ============================================================================
pub const ITEMS: &[ItemDef] = &[
    // --- HEAD (13: 9 branch + 4 secret) ---
    ItemDef { id: "top_hat", slot: EquipSlot::Head, sprite_key: Some("accTopHat"), name_ru: "Цилиндр", name_en: "Top Hat" },
    ItemDef { id: "halo", slot: EquipSlot::Head, sprite_key: Some("accHalo"), name_ru: "Нимб", name_en: "Pixel Halo" },
    ItemDef { id: "crown", slot: EquipSlot::Head, sprite_key: Some("accCrown"), name_ru: "Золотая корона", name_en: "Gold Crown" },
    ItemDef { id: "gold_headphones", slot: EquipSlot::Head, sprite_key: Some("accGoldHeadphones"), name_ru: "Золотые наушники", name_en: "Gold Headphones" },
    ItemDef { id: "hard_hat", slot: EquipSlot::Head, sprite_key: Some("accHardHat"), name_ru: "Каска", name_en: "Hard Hat" },
    ItemDef { id: "headband", slot: EquipSlot::Head, sprite_key: Some("accHeadband"), name_ru: "Повязка", name_en: "Headband" },
    ItemDef { id: "flight_helmet", slot: EquipSlot::Head, sprite_key: Some("accFlightHelmet"), name_ru: "Лётный шлем", name_en: "Flight Helmet" },
    ItemDef { id: "beret", slot: EquipSlot::Head, sprite_key: Some("accBeret"), name_ru: "Берет", name_en: "Beret" },
    ItemDef { id: "night_cap", slot: EquipSlot::Head, sprite_key: Some("accNightCap"), name_ru: "Ночной колпак", name_en: "Night Cap" },
    ItemDef { id: "bucket", slot: EquipSlot::Head, sprite_key: Some("accBucket"), name_ru: "Ведро", name_en: "Bucket" },
    ItemDef { id: "bandage", slot: EquipSlot::Head, sprite_key: Some("accBandage"), name_ru: "Бинт", name_en: "Head Bandage" },
    ItemDef { id: "tangerine", slot: EquipSlot::Head, sprite_key: Some("accTangerine"), name_ru: "Мандарин", name_en: "Tangerine" },
    ItemDef { id: "party_hat", slot: EquipSlot::Head, sprite_key: Some("accPartyHat"), name_ru: "Праздничный колпак", name_en: "Party Hat" },

    // --- EYES (6: 5 branch + 1 secret) ---
    ItemDef { id: "deal_glasses", slot: EquipSlot::Eyes, sprite_key: None, name_ru: "Очки «Deal With It»", name_en: "Deal With It Shades" },
    ItemDef { id: "neon_visor", slot: EquipSlot::Eyes, sprite_key: None, name_ru: "Неоновый визор", name_en: "Neon Visor" },
    ItemDef { id: "eyepatch", slot: EquipSlot::Eyes, sprite_key: None, name_ru: "Повязка на глаз", name_en: "Eyepatch" },
    ItemDef { id: "monocle", slot: EquipSlot::Eyes, sprite_key: None, name_ru: "Монокль", name_en: "Monocle" },
    ItemDef { id: "star_glasses", slot: EquipSlot::Eyes, sprite_key: None, name_ru: "Звёздные очки", name_en: "Star Shades" },
    ItemDef { id: "aviator_goggles", slot: EquipSlot::Eyes, sprite_key: None, name_ru: "Очки пилота", name_en: "Aviator Goggles" },

    // --- HAND (20: 15 branch + 5 secret) ---
    ItemDef { id: "cane", slot: EquipSlot::Hand, sprite_key: Some("accCane"), name_ru: "Трость", name_en: "Cane" },
    ItemDef { id: "energy_can", slot: EquipSlot::Hand, sprite_key: Some("accEnergyCan"), name_ru: "Банка энергетика", name_en: "Energy Can" },
    ItemDef { id: "prayer_beads", slot: EquipSlot::Hand, sprite_key: Some("accPrayerBeads"), name_ru: "Чётки", name_en: "Prayer Beads" },
    ItemDef { id: "tea_cup", slot: EquipSlot::Hand, sprite_key: Some("accTeaCup"), name_ru: "Чашка чая", name_en: "Cup of Tea" },
    ItemDef { id: "feather_duster", slot: EquipSlot::Hand, sprite_key: Some("accFeatherDuster"), name_ru: "Метёлка из перьев", name_en: "Feather Duster" },
    ItemDef { id: "golden_broom", slot: EquipSlot::Hand, sprite_key: Some("accGoldenBroom"), name_ru: "Золотая метла", name_en: "Golden Broom" },
    ItemDef { id: "vinyl", slot: EquipSlot::Hand, sprite_key: Some("accVinyl"), name_ru: "Винил", name_en: "Vinyl Record" },
    ItemDef { id: "whistle", slot: EquipSlot::Hand, sprite_key: Some("accWhistle"), name_ru: "Свисток", name_en: "Whistle" },
    ItemDef { id: "clipboard_tablet", slot: EquipSlot::Hand, sprite_key: Some("accClipboardTablet"), name_ru: "Планшет", name_en: "Clipboard" },
    ItemDef { id: "walkie_talkie", slot: EquipSlot::Hand, sprite_key: Some("accWalkieTalkie"), name_ru: "Рация", name_en: "Walkie-Talkie" },
    ItemDef { id: "hand_gripper", slot: EquipSlot::Hand, sprite_key: Some("accHandGripper"), name_ru: "Эспандер", name_en: "Hand Gripper" },
    ItemDef { id: "gold_key_necklace", slot: EquipSlot::Hand, sprite_key: Some("accGoldKeyNecklace"), name_ru: "Золотая клавиша", name_en: "Golden Keycap" },
    ItemDef { id: "camera", slot: EquipSlot::Hand, sprite_key: Some("accCamera"), name_ru: "Фотоаппарат", name_en: "Camera" },
    ItemDef { id: "press_badge", slot: EquipSlot::Hand, sprite_key: Some("accPressBadge"), name_ru: "Бейдж прессы", name_en: "Press Badge" },
    ItemDef { id: "flashlight", slot: EquipSlot::Hand, sprite_key: Some("accFlashlight"), name_ru: "Фонарик", name_en: "Flashlight" },
    ItemDef { id: "bsod_sign", slot: EquipSlot::Hand, sprite_key: Some("accBsodSign"), name_ru: "Табличка «:(»", name_en: "\":(\" Sign" },
    ItemDef { id: "lifebuoy", slot: EquipSlot::Hand, sprite_key: Some("accLifebuoy"), name_ru: "Спасательный круг", name_en: "Lifebuoy" },
    ItemDef { id: "flower", slot: EquipSlot::Hand, sprite_key: Some("accFlower"), name_ru: "Цветок", name_en: "Flower" },
    ItemDef { id: "tape_measure", slot: EquipSlot::Hand, sprite_key: Some("accTapeMeasure"), name_ru: "Портняжный сантиметр", name_en: "Measuring Tape" },
    ItemDef { id: "suitcase", slot: EquipSlot::Hand, sprite_key: Some("accSuitcase"), name_ru: "Чемодан", name_en: "Suitcase" },

    // --- BACK (10: 9 branch + 1 secret) ---
    ItemDef { id: "cape", slot: EquipSlot::Back, sprite_key: Some("accCape"), name_ru: "Плащ", name_en: "Cape" },
    ItemDef { id: "shoulder_drone", slot: EquipSlot::Back, sprite_key: Some("accShoulderDrone"), name_ru: "Дрон над плечом", name_en: "Shoulder Drone" },
    ItemDef { id: "lotus", slot: EquipSlot::Back, sprite_key: Some("accLotus"), name_ru: "Лотос", name_en: "Lotus" },
    ItemDef { id: "royal_mantle", slot: EquipSlot::Back, sprite_key: Some("accRoyalMantle"), name_ru: "Мантия", name_en: "Royal Mantle" },
    ItemDef { id: "speakers", slot: EquipSlot::Back, sprite_key: Some("accSpeakers"), name_ru: "Колонки", name_en: "Speakers" },
    ItemDef { id: "turbine", slot: EquipSlot::Back, sprite_key: Some("accTurbine"), name_ru: "Турбина", name_en: "Turbine" },
    ItemDef { id: "parachute", slot: EquipSlot::Back, sprite_key: Some("accParachute"), name_ru: "Парашют", name_en: "Parachute" },
    ItemDef { id: "jetpack", slot: EquipSlot::Back, sprite_key: Some("accJetpack"), name_ru: "Ракетный ранец", name_en: "Jetpack" },
    ItemDef { id: "tripod", slot: EquipSlot::Back, sprite_key: Some("accTripod"), name_ru: "Штатив", name_en: "Tripod" },
    ItemDef { id: "extra_paws", slot: EquipSlot::Back, sprite_key: Some("accExtraPaws"), name_ru: "Вторая пара лап", name_en: "Extra Paws" },

    // --- AURA (11: 10 branch + 1 secret) ---
    ItemDef { id: "aura_gold_outline", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Золотой контур", name_en: "Golden Outline" },
    ItemDef { id: "aura_code_rain", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Дождь из кода", name_en: "Code Rain" },
    ItemDef { id: "aura_levitate", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Парение", name_en: "Levitation" },
    ItemDef { id: "aura_sparkle", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Блеск", name_en: "Sparkle" },
    ItemDef { id: "aura_notes", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Ноты", name_en: "Music Notes" },
    ItemDef { id: "aura_gears", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Шестерёнки", name_en: "Gears" },
    ItemDef { id: "aura_fire", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Огонь", name_en: "Flame" },
    ItemDef { id: "aura_star_trail", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Звёздный шлейф", name_en: "Star Trail" },
    ItemDef { id: "aura_camera_flash", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Вспышки камер", name_en: "Camera Flashes" },
    ItemDef { id: "aura_moon", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Луна", name_en: "Moon" },
    ItemDef { id: "aura_garland", slot: EquipSlot::Aura, sprite_key: None, name_ru: "Гирлянда", name_en: "Festive Garland" },
];

// ============================================================================
// 10 Branches (48 tiers total)
// ============================================================================
pub const BRANCHES: &[BranchDef] = &[
    BranchDef {
        id: "veteran",
        title_ru: "Старожил",
        title_en: "Old Friend",
        desc_ru: "Бронза за 2 часа активности, дальше — дни вместе (от 10 мин в день)",
        desc_en: "Bronze for 2h active time, then days together (10+ min/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 2 * 3600, unit: MetricUnit::Seconds, reward: "top_hat" },
            BranchTierDef { tier: Tier::Silver, target: 7, unit: MetricUnit::Days, reward: "monocle" },
            BranchTierDef { tier: Tier::Gold, target: 30, unit: MetricUnit::Days, reward: "cane" },
            BranchTierDef { tier: Tier::Platinum, target: 100, unit: MetricUnit::Days, reward: "cape" },
            BranchTierDef { tier: Tier::Legend, target: 365, unit: MetricUnit::Days, reward: "aura_gold_outline" },
        ],
    },
    BranchDef {
        id: "vibecoder",
        title_ru: "Вайбкодер",
        title_en: "Vibecoder",
        desc_ru: "Время в ИИ-редакторе или агенте (до 8 ч/день)",
        desc_en: "Time in an AI editor or coding agent (up to 8h/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 20 * 60, unit: MetricUnit::Seconds, reward: "deal_glasses" },
            BranchTierDef { tier: Tier::Silver, target: 5 * 3600, unit: MetricUnit::Seconds, reward: "neon_visor" },
            BranchTierDef { tier: Tier::Gold, target: 25 * 3600, unit: MetricUnit::Seconds, reward: "energy_can" },
            BranchTierDef { tier: Tier::Platinum, target: 100 * 3600, unit: MetricUnit::Seconds, reward: "shoulder_drone" },
            BranchTierDef { tier: Tier::Legend, target: 300 * 3600, unit: MetricUnit::Seconds, reward: "aura_code_rain" },
        ],
    },
    BranchDef {
        id: "zen_breaks",
        title_ru: "Стальные нервы",
        title_en: "Healthy Habit",
        desc_ru: "Завершённые перерывы по напоминанию (до 8 в день)",
        desc_en: "Completed breaks on reminder (up to 8/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 3, unit: MetricUnit::Count, reward: "halo" },
            BranchTierDef { tier: Tier::Silver, target: 25, unit: MetricUnit::Count, reward: "prayer_beads" },
            BranchTierDef { tier: Tier::Gold, target: 100, unit: MetricUnit::Count, reward: "tea_cup" },
            BranchTierDef { tier: Tier::Platinum, target: 300, unit: MetricUnit::Count, reward: "lotus" },
            BranchTierDef { tier: Tier::Legend, target: 1000, unit: MetricUnit::Count, reward: "aura_levitate" },
        ],
    },
    BranchDef {
        id: "tidy_master",
        title_ru: "Чистюля",
        title_en: "Clean Freak",
        desc_ru: "Очистки корзины и съеденные файлы (до 10 в день)",
        desc_en: "Recycle Bin cleanups and files fed to pet (up to 10/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 5, unit: MetricUnit::Count, reward: "crown" },
            BranchTierDef { tier: Tier::Silver, target: 25, unit: MetricUnit::Count, reward: "feather_duster" },
            BranchTierDef { tier: Tier::Gold, target: 100, unit: MetricUnit::Count, reward: "golden_broom" },
            BranchTierDef { tier: Tier::Platinum, target: 300, unit: MetricUnit::Count, reward: "royal_mantle" },
            BranchTierDef { tier: Tier::Legend, target: 1000, unit: MetricUnit::Count, reward: "aura_sparkle" },
        ],
    },
    BranchDef {
        id: "meloman",
        title_ru: "Меломан",
        title_en: "Audiophile",
        desc_ru: "Время с музыкой вместе с питомцем (до 8 ч/день)",
        desc_en: "Time listening to music together (up to 8h/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 30 * 60, unit: MetricUnit::Seconds, reward: "gold_headphones" },
            BranchTierDef { tier: Tier::Silver, target: 10 * 3600, unit: MetricUnit::Seconds, reward: "star_glasses" },
            BranchTierDef { tier: Tier::Gold, target: 50 * 3600, unit: MetricUnit::Seconds, reward: "vinyl" },
            BranchTierDef { tier: Tier::Platinum, target: 200 * 3600, unit: MetricUnit::Seconds, reward: "speakers" },
            BranchTierDef { tier: Tier::Legend, target: 500 * 3600, unit: MetricUnit::Seconds, reward: "aura_notes" },
        ],
    },
    BranchDef {
        id: "overseer",
        title_ru: "Надсмотрщик",
        title_en: "Taskmaster",
        desc_ru: "Завершённые фоновые задачи и загрузки (до 50 в день)",
        desc_en: "Completed background tasks and downloads (up to 50/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 5, unit: MetricUnit::Count, reward: "hard_hat" },
            BranchTierDef { tier: Tier::Silver, target: 50, unit: MetricUnit::Count, reward: "whistle" },
            BranchTierDef { tier: Tier::Gold, target: 250, unit: MetricUnit::Count, reward: "clipboard_tablet" },
            BranchTierDef { tier: Tier::Platinum, target: 1000, unit: MetricUnit::Count, reward: "walkie_talkie" },
            BranchTierDef { tier: Tier::Legend, target: 5000, unit: MetricUnit::Count, reward: "aura_gears" },
        ],
    },
    BranchDef {
        id: "typist",
        title_ru: "Пулемётчик",
        title_en: "Speed Typist",
        desc_ru: "Лучший результат печати (сессия от 60 нажатий)",
        desc_en: "Best typing speed record (session of 60+ keystrokes)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 200, unit: MetricUnit::Cpm, reward: "headband" },
            BranchTierDef { tier: Tier::Silver, target: 350, unit: MetricUnit::Cpm, reward: "hand_gripper" },
            BranchTierDef { tier: Tier::Gold, target: 500, unit: MetricUnit::Cpm, reward: "gold_key_necklace" },
            BranchTierDef { tier: Tier::Platinum, target: 600, unit: MetricUnit::Cpm, reward: "turbine" },
            BranchTierDef { tier: Tier::Legend, target: 700, unit: MetricUnit::Cpm, reward: "aura_fire" },
        ],
    },
    BranchDef {
        id: "astronaut",
        title_ru: "Космонавт",
        title_en: "Astronaut",
        desc_ru: "Броски питомца по экрану (до 30 в день)",
        desc_en: "Throws across the screen (up to 30/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 10, unit: MetricUnit::Count, reward: "flight_helmet" },
            BranchTierDef { tier: Tier::Silver, target: 100, unit: MetricUnit::Count, reward: "aviator_goggles" },
            BranchTierDef { tier: Tier::Gold, target: 500, unit: MetricUnit::Count, reward: "parachute" },
            BranchTierDef { tier: Tier::Platinum, target: 2000, unit: MetricUnit::Count, reward: "jetpack" },
            BranchTierDef { tier: Tier::Legend, target: 5000, unit: MetricUnit::Count, reward: "aura_star_trail" },
        ],
    },
    BranchDef {
        id: "reporter",
        title_ru: "Репортёр",
        title_en: "Reporter",
        desc_ru: "Сделанные скриншоты (до 20 в день)",
        desc_en: "Screenshots taken (up to 20/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 5, unit: MetricUnit::Count, reward: "beret" },
            BranchTierDef { tier: Tier::Silver, target: 50, unit: MetricUnit::Count, reward: "camera" },
            BranchTierDef { tier: Tier::Gold, target: 200, unit: MetricUnit::Count, reward: "press_badge" },
            BranchTierDef { tier: Tier::Platinum, target: 500, unit: MetricUnit::Count, reward: "tripod" },
            BranchTierDef { tier: Tier::Legend, target: 1000, unit: MetricUnit::Count, reward: "aura_camera_flash" },
        ],
    },
    BranchDef {
        id: "night_owl",
        title_ru: "Ночная сова",
        title_en: "Night Owl",
        desc_ru: "Активное время с 00:00 до 05:00 (до 1 ч/день)",
        desc_en: "Active time from 00:00 to 05:00 (up to 1h/day)",
        tiers: &[
            BranchTierDef { tier: Tier::Bronze, target: 10 * 60, unit: MetricUnit::Seconds, reward: "night_cap" },
            BranchTierDef { tier: Tier::Silver, target: 3600, unit: MetricUnit::Seconds, reward: "flashlight" },
            BranchTierDef { tier: Tier::Gold, target: 3 * 3600, unit: MetricUnit::Seconds, reward: "aura_moon" },
        ],
    },
];

// ============================================================================
// 12 Secret Achievements
// ============================================================================
pub const SECRETS: &[SecretDef] = &[
    SecretDef {
        id: "asked_for_it",
        title_ru: "Сам напросился",
        title_en: "Asked For It",
        hint_ru: "Не дразни голодного",
        hint_en: "Don't tease a hungry pal",
        desc_ru: "Питомец съел курсор",
        desc_en: "The pet ate your cursor",
        reward: "eyepatch",
    },
    SecretDef {
        id: "blue_screen",
        title_ru: "Синий экран",
        title_en: "Blue Screen",
        hint_ru: "У терпения есть код ошибки",
        hint_en: "Patience has a stop code",
        desc_ru: "Получить наказание BSOD",
        desc_en: "Trigger the BSOD punishment",
        reward: "bsod_sign",
    },
    SecretDef {
        id: "seasick",
        title_ru: "Морская болезнь",
        title_en: "Seasick",
        hint_ru: "Его укачивает",
        hint_en: "Gets motion sickness",
        desc_ru: "Затрясти питомца до головокружения",
        desc_en: "Shake the pet until it gets dizzy",
        reward: "lifebuoy",
    },
    SecretDef {
        id: "jack_of_all_trades",
        title_ru: "Мастер на все руки",
        title_en: "Seen It All",
        hint_ru: "Ты правда хочешь всё попробовать?",
        hint_en: "Do you really want to try them all?",
        desc_ru: "Увидеть все шесть наказаний",
        desc_en: "Witness all six punishments",
        reward: "bucket",
    },
    SecretDef {
        id: "ricochet",
        title_ru: "Рикошет",
        title_en: "Ricochet",
        hint_ru: "Считай до пяти",
        hint_en: "Count to five",
        desc_ru: "Пять отскоков за один бросок",
        desc_en: "Five bounces in a single throw",
        reward: "bandage",
    },
    SecretDef {
        id: "word_of_honor",
        title_ru: "Честное слово",
        title_en: "Word of Honor",
        hint_ru: "Сказал, значит, встал",
        hint_en: "A promise is a promise",
        desc_ru: "10 перерывов подряд без «+10 мин»",
        desc_en: "10 breaks in a row without snoozing",
        reward: "flower",
    },
    SecretDef {
        id: "zen_day",
        title_ru: "Дзен",
        title_en: "Pure Zen",
        hint_ru: "Просто не трогай",
        hint_en: "Just don't poke",
        desc_ru: "День от 2 часов активности без единого тычка",
        desc_en: "2+ hours active in a day without a single poke",
        reward: "tangerine",
    },
    SecretDef {
        id: "couturier",
        title_ru: "Кутюрье",
        title_en: "Couturier",
        hint_ru: "Сшей сам",
        hint_en: "Tailor it yourself",
        desc_ru: "Надеть свой скин",
        desc_en: "Equip a custom skin",
        reward: "tape_measure",
    },
    SecretDef {
        id: "multi_armed",
        title_ru: "Многорукий",
        title_en: "Multitasker",
        hint_ru: "Всё и сразу",
        hint_en: "Everything all at once",
        desc_ru: "Музыка, ИИ и фоновая задача одновременно 10 минут",
        desc_en: "Music, AI and background watcher simultaneously for 10 min",
        reward: "extra_paws",
    },
    SecretDef {
        id: "christmas_tree",
        title_ru: "Ёлка",
        title_en: "Dressed to the Nines",
        hint_ru: "Надень всё",
        hint_en: "Wear everything",
        desc_ru: "Занять все пять слотов экипировки",
        desc_en: "Fill all five equipment slots at once",
        reward: "aura_garland",
    },
    SecretDef {
        id: "welcome_back",
        title_ru: "С возвращением",
        title_en: "Welcome Back",
        hint_ru: "Иногда полезно уехать",
        hint_en: "Sometimes it's good to get away",
        desc_ru: "Вернуться после 7 дней отсутствия",
        desc_en: "Return after 7+ days away",
        reward: "suitcase",
    },
    SecretDef {
        id: "happy_new_year",
        title_ru: "С Новым годом",
        title_en: "Happy New Year",
        hint_ru: "Раз в году",
        hint_en: "Once a year",
        desc_ru: "Быть за компьютером 1 января",
        desc_en: "Be at the PC on January 1st",
        reward: "party_hat",
    },
];

pub const LEGACY_BRANCH_IDS: &[&str] = &[
    "night_owl",
    "tidy_master",
    "meloman",
    "vibecoder",
    "zen_breaks",
    "veteran",
];

pub const LEGACY_ACCESSORY_IDS: &[&str] = &[
    "crown",
    "night_cap",
    "halo",
    "top_hat",
    "gold_headphones",
    "deal_glasses",
];

// ============================================================================
// Lookups & Queries
// ============================================================================

pub fn item_by_id(id: &str) -> Option<&'static ItemDef> {
    ITEMS.iter().find(|it| it.id == id)
}

pub fn branch_by_id(id: &str) -> Option<&'static BranchDef> {
    BRANCHES.iter().find(|b| b.id == id)
}

pub fn secret_by_id(id: &str) -> Option<&'static SecretDef> {
    SECRETS.iter().find(|s| s.id == id)
}

pub fn branch_level(data: &AchievementsData, branch_id: &str) -> u8 {
    data.levels.get(branch_id).copied().unwrap_or(0)
}

pub fn has_secret(data: &AchievementsData, secret_id: &str) -> bool {
    data.secrets.iter().any(|s| s == secret_id)
}

pub fn equipped_in(data: &AchievementsData, slot: EquipSlot) -> Option<&str> {
    data.equipped
        .get(slot.key())
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

pub fn is_item_unlocked(data: &AchievementsData, item_id: &str) -> bool {
    for b in BRANCHES {
        let lvl = branch_level(data, b.id);
        for t in b.tiers {
            if t.reward == item_id {
                return lvl >= t.tier.level();
            }
        }
    }
    for s in SECRETS {
        if s.reward == item_id {
            return has_secret(data, s.id);
        }
    }
    false
}

pub fn unlocked_items_for_slot(data: &AchievementsData, slot: EquipSlot) -> Vec<&'static ItemDef> {
    ITEMS
        .iter()
        .filter(|it| it.slot == slot && is_item_unlocked(data, it.id))
        .collect()
}

pub fn total_points(data: &AchievementsData) -> u32 {
    let mut pts = 0u32;
    for b in BRANCHES {
        let lvl = branch_level(data, b.id);
        for t in b.tiers {
            if lvl >= t.tier.level() {
                pts += t.tier.points();
            }
        }
    }
    for s in SECRETS {
        if has_secret(data, s.id) {
            pts += 2;
        }
    }
    pts
}

pub fn friendship_rank(data: &AchievementsData) -> FriendshipRank {
    FriendshipRank::from_points(total_points(data))
}

pub fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

pub fn is_anniversary_today(data: &AchievementsData, today_date: &str) -> bool {
    let Some(first) = data.stats.first_date.as_deref().and_then(parse_date) else {
        return false;
    };
    let Some(today) = parse_date(today_date) else {
        return false;
    };
    use chrono::Datelike;
    today.year() > first.year() && today.month() == first.month() && today.day() == first.day()
}

pub fn is_holiday_today(today_date: &str) -> bool {
    let Some(d) = parse_date(today_date) else {
        return false;
    };
    use chrono::Datelike;
    matches!((d.month(), d.day()), (1, 1) | (12, 31))
}

/// Computes the real astronomical lunar phase in `[0.0, 1.0)` locally without any network call:
/// `0.0` = new moon, `0.25` = first quarter, `0.5` = full moon, `0.75` = last quarter.
pub fn moon_phase_for_unix_sec(unix_sec: i64) -> f32 {
    // Known new moon epoch: 2000-01-06 18:14:00 UTC = 947182440
    const REF_NEW_MOON: f64 = 947_182_440.0;
    const SYNODIC_MONTH_SEC: f64 = 29.530_588_67 * 86_400.0;
    let cycles = (unix_sec as f64 - REF_NEW_MOON) / SYNODIC_MONTH_SEC;
    cycles.rem_euclid(1.0) as f32
}

pub fn current_moon_phase() -> f32 {
    moon_phase_for_unix_sec(chrono::Utc::now().timestamp())
}

// ============================================================================
// Evaluation, Legacy Sync & Migration
// ============================================================================

pub fn sync_legacy_fields(data: &mut AchievementsData) {
    for &bid in LEGACY_BRANCH_IDS {
        if branch_level(data, bid) >= 1 && !data.unlocked.iter().any(|u| u == bid) {
            data.unlocked.push(bid.to_string());
        }
    }
    let head = equipped_in(data, EquipSlot::Head);
    let eyes = equipped_in(data, EquipSlot::Eyes);
    let legacy_eq = head
        .filter(|id| LEGACY_ACCESSORY_IDS.contains(id))
        .or_else(|| eyes.filter(|id| LEGACY_ACCESSORY_IDS.contains(id)))
        .map(str::to_string);
    data.equipped_accessory = legacy_eq;
}

fn unlock_secret(data: &mut AchievementsData, secret_id: &'static str, out: &mut Vec<UnlockNotice>) {
    if has_secret(data, secret_id) {
        return;
    }
    if let Some(def) = secret_by_id(secret_id) {
        data.secrets.push(secret_id.to_string());
        out.push(UnlockNotice::Secret {
            secret_id: def.id,
            item_id: def.reward,
        });
    }
}

pub fn evaluate_achievements(data: &mut AchievementsData) -> Vec<UnlockNotice> {
    let mut newly = Vec::new();
    for b in BRANCHES {
        let cur_lvl = branch_level(data, b.id);
        let mut best_lvl = cur_lvl;
        for t in b.tiers {
            if t.tier.level() <= best_lvl {
                continue;
            }
            if b.metric_for_tier(&data.stats, t.tier) >= t.target {
                best_lvl = t.tier.level();
                newly.push(UnlockNotice::BranchLevel {
                    branch_id: b.id,
                    tier: t.tier,
                    item_id: t.reward,
                });
            }
        }
        if best_lvl > cur_lvl {
            data.levels.insert(b.id.to_string(), best_lvl);
        }
    }

    // State-based secret checks
    if data.stats.breaks_in_row >= 10 {
        unlock_secret(data, "word_of_honor", &mut newly);
    }
    if data.stats.punishments_seen.len() >= 6 {
        unlock_secret(data, "jack_of_all_trades", &mut newly);
    }
    if data.stats.multi_task_sec >= MULTI_ARMED_SEC {
        unlock_secret(data, "multi_armed", &mut newly);
    }
    if data.today.active_sec >= ZEN_DAY_ACTIVE_SEC && data.today.pokes == 0 {
        unlock_secret(data, "zen_day", &mut newly);
    }
    if EquipSlot::ALL.iter().all(|&s| equipped_in(data, s).is_some()) {
        unlock_secret(data, "christmas_tree", &mut newly);
    }

    sync_legacy_fields(data);
    newly
}

fn sanitize_equipped(data: &mut AchievementsData) {
    if let Some(neck_id) = data.equipped.remove("neck") {
        let mapped = match neck_id.as_str() {
            "bow_tie" => "monocle",
            "gold_chain" => "star_glasses",
            "aviator_scarf" => "aviator_goggles",
            other => other,
        };
        if let Some(item) = item_by_id(mapped) {
            if is_item_unlocked(data, item.id) {
                data.equipped
                    .entry(item.slot.key().to_string())
                    .or_insert_with(|| item.id.to_string());
            }
        }
    }
    data.equipped.retain(|slot_key, item_id| {
        EquipSlot::from_key(slot_key)
            .and_then(|slot| item_by_id(item_id).map(|it| it.slot == slot))
            .unwrap_or(false)
    });
}

pub fn migrate_if_needed(
    data: &mut AchievementsData,
    daily_stats: &DailyStatsData,
    today_date: &str,
) -> Vec<UnlockNotice> {
    if data.schema_version >= CURRENT_SCHEMA_VERSION {
        // Still ensure today date is initialized and stale v2.4.0 neck slots are migrated
        if data.today.date.is_empty() {
            data.today.date = today_date.to_string();
        }
        sanitize_equipped(data);
        sync_legacy_fields(data);
        return Vec::new();
    }

    // 1. Every id from legacy `unlocked` gets at least Bronze (level 1)
    for id in &data.unlocked {
        if branch_by_id(id).is_some() {
            let e = data.levels.entry(id.clone()).or_insert(0);
            if *e < 1 {
                *e = 1;
            }
        }
    }

    // 2. Move legacy `equipped_accessory` into its slot
    if data.equipped.is_empty() {
        if let Some(ref acc) = data.equipped_accessory {
            if let Some(item) = item_by_id(acc) {
                data.equipped.insert(item.slot.key().to_string(), item.id.to_string());
            }
        }
    }

    // 3. Old counters stay intact; daily limits apply only to new activity.
    // 4. Seed days_together from daily_stats history, best_cpm from 60+ keystroke records.
    let history_days = daily_stats.history.len() as u64;
    let today_credited = daily_stats.today.date == today_date
        && daily_stats.today.work_sec >= DAY_TOGETHER_MIN_ACTIVE_SEC;
    let seeded_days = history_days + u64::from(today_credited);
    if seeded_days > data.stats.days_together {
        data.stats.days_together = seeded_days;
    }

    let best_cpm = daily_stats
        .top_typing
        .iter()
        .filter(|r| r.keys >= TYPIST_MIN_KEYS && r.cpm <= 1500)
        .map(|r| r.cpm)
        .max()
        .unwrap_or(0);
    if best_cpm > data.stats.best_cpm {
        data.stats.best_cpm = best_cpm;
    }

    if data.stats.first_date.is_none() {
        let earliest = daily_stats
            .history
            .iter()
            .filter_map(|d| parse_date(&d.date).map(|nd| (nd, d.date.as_str())))
            .min_by_key(|(nd, _)| *nd)
            .map(|(_, s)| s.to_string())
            .unwrap_or_else(|| today_date.to_string());
        data.stats.first_date = Some(earliest);
    }

    if data.stats.last_active_date.is_none() {
        let latest = daily_stats
            .history
            .iter()
            .filter_map(|d| parse_date(&d.date).map(|nd| (nd, d.date.as_str())))
            .max_by_key(|(nd, _)| *nd)
            .map(|(_, s)| s.to_string())
            .unwrap_or_else(|| today_date.to_string());
        data.stats.last_active_date = Some(latest);
    }

    data.today = DailyAchTracker {
        date: today_date.to_string(),
        active_sec: if daily_stats.today.date == today_date {
            daily_stats.today.work_sec
        } else {
            0
        },
        day_credited: today_credited,
        ..Default::default()
    };

    data.schema_version = CURRENT_SCHEMA_VERSION;
    evaluate_achievements(data)
}

// ============================================================================
// Event Recording Helpers (with Daily Limits & Secrets)
// ============================================================================

pub fn roll_day(data: &mut AchievementsData, date_key: &str) -> Vec<UnlockNotice> {
    let mut newly = Vec::new();
    if data.stats.first_date.is_none() {
        data.stats.first_date = Some(date_key.to_string());
    }
    if data.today.date != date_key {
        if let (Some(prev), Some(curr)) = (
            data.stats.last_active_date.as_deref().and_then(parse_date),
            parse_date(date_key),
        ) {
            if (curr - prev).num_days() >= WELCOME_BACK_DAYS {
                unlock_secret(data, "welcome_back", &mut newly);
            }
        }
        data.today = DailyAchTracker {
            date: date_key.to_string(),
            ..Default::default()
        };
    }
    newly
}

pub fn record_active_second(
    data: &mut AchievementsData,
    date_key: &str,
    hour: u16,
    is_music: bool,
    is_vibe: bool,
    is_watching_task: bool,
) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    data.stats.last_active_date = Some(date_key.to_string());
    data.stats.total_active_sec += 1;
    data.today.active_sec += 1;

    if !data.today.day_credited && data.today.active_sec >= DAY_TOGETHER_MIN_ACTIVE_SEC {
        data.today.day_credited = true;
        data.stats.days_together += 1;
    }

    if hour < 5 && data.today.night_work_sec < DAILY_LIMIT_NIGHT_SEC {
        data.today.night_work_sec += 1;
        data.stats.night_work_sec += 1;
    }
    if is_music && data.today.music_sec < DAILY_LIMIT_MUSIC_SEC {
        data.today.music_sec += 1;
        data.stats.music_sec += 1;
    }
    if is_vibe && data.today.vibe_sec < DAILY_LIMIT_VIBE_SEC {
        data.today.vibe_sec += 1;
        data.stats.vibe_sec += 1;
    }
    if is_music && is_vibe && is_watching_task {
        data.stats.multi_task_sec += 1;
    }

    if date_key.ends_with("-01-01") {
        unlock_secret(data, "happy_new_year", &mut newly);
    }

    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_break_taken(data: &mut AchievementsData, date_key: &str) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    data.stats.breaks_in_row = data.stats.breaks_in_row.saturating_add(1);
    if data.today.breaks_taken < DAILY_LIMIT_BREAKS {
        data.today.breaks_taken += 1;
        data.stats.breaks_taken += 1;
    }
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_break_snoozed(data: &mut AchievementsData) {
    data.stats.breaks_in_row = 0;
}

pub fn record_clean(data: &mut AchievementsData, date_key: &str, count: u64) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    let room = DAILY_LIMIT_CLEAN.saturating_sub(data.today.clean_count);
    let add = count.min(room);
    data.today.clean_count += add;
    data.stats.clean_count += add;
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_drops_eaten(data: &mut AchievementsData, date_key: &str, count: u64) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    let room = DAILY_LIMIT_CLEAN.saturating_sub(data.today.clean_count);
    let add = count.min(room);
    data.today.clean_count += add;
    data.stats.drops_eaten += add;
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_watch_completed(data: &mut AchievementsData, date_key: &str) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    if data.today.watches_completed < DAILY_LIMIT_WATCHES {
        data.today.watches_completed += 1;
        data.stats.watches_completed += 1;
    }
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_throw(data: &mut AchievementsData, date_key: &str) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    if data.today.throws < DAILY_LIMIT_THROWS {
        data.today.throws += 1;
        data.stats.throws += 1;
    }
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_throw_bounces(data: &mut AchievementsData, bounces: u32) -> Vec<UnlockNotice> {
    let mut newly = Vec::new();
    if bounces >= 5 {
        unlock_secret(data, "ricochet", &mut newly);
        sync_legacy_fields(data);
    }
    newly
}

pub fn record_screenshot(data: &mut AchievementsData, date_key: &str) -> Vec<UnlockNotice> {
    let mut newly = roll_day(data, date_key);
    if data.today.screenshots < DAILY_LIMIT_SCREENSHOTS {
        data.today.screenshots += 1;
        data.stats.screenshots += 1;
    }
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_typing(data: &mut AchievementsData, keys: u32, cpm: u32) -> Vec<UnlockNotice> {
    if keys >= TYPIST_MIN_KEYS && cpm <= 1500 && cpm > data.stats.best_cpm {
        data.stats.best_cpm = cpm;
        return evaluate_achievements(data);
    }
    Vec::new()
}

pub fn record_poke(data: &mut AchievementsData, date_key: &str) -> Vec<UnlockNotice> {
    let newly = roll_day(data, date_key);
    data.today.pokes = data.today.pokes.saturating_add(1);
    newly
}

pub fn record_punishment(data: &mut AchievementsData, punish_id: &str) -> Vec<UnlockNotice> {
    let mut newly = Vec::new();
    if !data.stats.punishments_seen.iter().any(|p| p == punish_id) {
        data.stats.punishments_seen.push(punish_id.to_string());
    }
    if punish_id == "eat_cursor" {
        unlock_secret(data, "asked_for_it", &mut newly);
    }
    if punish_id == "bsod" {
        unlock_secret(data, "blue_screen", &mut newly);
    }
    newly.extend(evaluate_achievements(data));
    newly
}

pub fn record_dizzy(data: &mut AchievementsData) -> Vec<UnlockNotice> {
    let mut newly = Vec::new();
    unlock_secret(data, "seasick", &mut newly);
    sync_legacy_fields(data);
    newly
}

pub fn record_custom_skin_equipped(data: &mut AchievementsData) -> Vec<UnlockNotice> {
    let mut newly = Vec::new();
    unlock_secret(data, "couturier", &mut newly);
    sync_legacy_fields(data);
    newly
}

pub fn equip_item(data: &mut AchievementsData, item_id: &str) -> Vec<UnlockNotice> {
    let Some(item) = item_by_id(item_id) else {
        return Vec::new();
    };
    if !is_item_unlocked(data, item_id) {
        return Vec::new();
    }
    data.equipped.insert(item.slot.key().to_string(), item.id.to_string());
    evaluate_achievements(data)
}

pub fn unequip_slot(data: &mut AchievementsData, slot: EquipSlot) {
    data.equipped.remove(slot.key());
    sync_legacy_fields(data);
}

pub fn unequip_all(data: &mut AchievementsData) {
    data.equipped.clear();
    sync_legacy_fields(data);
}

pub fn randomize_outfit(data: &mut AchievementsData, mut seed: u64) -> Vec<UnlockNotice> {
    for &slot in &EquipSlot::ALL {
        let items = unlocked_items_for_slot(data, slot);
        if items.is_empty() {
            data.equipped.remove(slot.key());
        } else {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let idx = (seed as usize) % items.len();
            data.equipped.insert(slot.key().to_string(), items[idx].id.to_string());
        }
    }
    evaluate_achievements(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daily_stats::{DayStats, TypingRecord};
    use std::collections::HashSet;

    #[test]
    fn catalog_counts_and_max_points_match_plan() {
        assert_eq!(BRANCHES.len(), 10);
        let tier_count: usize = BRANCHES.iter().map(|b| b.tiers.len()).sum();
        assert_eq!(tier_count, 48);
        assert_eq!(SECRETS.len(), 12);
        assert_eq!(ITEMS.len(), 60);

        // Unique IDs across items, branches, secrets
        let item_ids: HashSet<&str> = ITEMS.iter().map(|i| i.id).collect();
        assert_eq!(item_ids.len(), 60);

        // Every branch tier reward and secret reward exists in ITEMS and is unique
        let mut reward_ids = HashSet::new();
        for b in BRANCHES {
            for t in b.tiers {
                assert!(item_by_id(t.reward).is_some(), "missing item {}", t.reward);
                assert!(reward_ids.insert(t.reward), "duplicate reward {}", t.reward);
            }
        }
        for s in SECRETS {
            assert!(item_by_id(s.reward).is_some(), "missing secret item {}", s.reward);
            assert!(reward_ids.insert(s.reward), "duplicate secret reward {}", s.reward);
        }
        assert_eq!(reward_ids.len(), 60);

        // Slot distribution across 5 anatomical slots
        let count_slot = |slot: EquipSlot| ITEMS.iter().filter(|i| i.slot == slot).count();
        assert_eq!(count_slot(EquipSlot::Head), 13);
        assert_eq!(count_slot(EquipSlot::Eyes), 6);
        assert_eq!(count_slot(EquipSlot::Hand), 20);
        assert_eq!(count_slot(EquipSlot::Back), 10);
        assert_eq!(count_slot(EquipSlot::Aura), 11);

        // Max points = 201
        let mut max_data = AchievementsData::default();
        for b in BRANCHES {
            max_data.levels.insert(b.id.to_string(), b.max_level());
        }
        for s in SECRETS {
            max_data.secrets.push(s.id.to_string());
        }
        assert_eq!(total_points(&max_data), MAX_RANK_POINTS);
        assert_eq!(friendship_rank(&max_data), FriendshipRank::Legend);

        // Plan check: Gold in all branches = 60, + all secrets = 84 (Best Friend)
        let mut gold_data = AchievementsData::default();
        for b in BRANCHES {
            gold_data.levels.insert(b.id.to_string(), 3);
        }
        assert_eq!(total_points(&gold_data), 60);
        for s in SECRETS {
            gold_data.secrets.push(s.id.to_string());
        }
        assert_eq!(total_points(&gold_data), 84);
        assert_eq!(friendship_rank(&gold_data), FriendshipRank::BestFriend);

        // Plan check: Platinum in all branches + secrets = 129 (< 140 Legend)
        let mut plat_data = AchievementsData::default();
        for b in BRANCHES {
            plat_data.levels.insert(b.id.to_string(), b.max_level().min(4));
        }
        for s in SECRETS {
            plat_data.secrets.push(s.id.to_string());
        }
        assert_eq!(total_points(&plat_data), 129);
        assert_eq!(friendship_rank(&plat_data), FriendshipRank::BestFriend);
    }

    #[test]
    fn every_branch_threshold_unlocks_at_exact_boundary() {
        for b in BRANCHES {
            for t in b.tiers {
                let mut d = AchievementsData::default();
                d.schema_version = CURRENT_SCHEMA_VERSION;
                let set_metric = |stats: &mut AchievementStats, val: u64| match b.id {
                    "veteran" if t.tier == Tier::Bronze => stats.total_active_sec = val,
                    "veteran" => {
                        stats.total_active_sec = 2 * 3600;
                        stats.days_together = val;
                    }
                    "vibecoder" => stats.vibe_sec = val,
                    "zen_breaks" => stats.breaks_taken = val,
                    "tidy_master" => stats.clean_count = val,
                    "meloman" => stats.music_sec = val,
                    "overseer" => stats.watches_completed = val,
                    "typist" => stats.best_cpm = val as u32,
                    "astronaut" => stats.throws = val,
                    "reporter" => stats.screenshots = val,
                    "night_owl" => stats.night_work_sec = val,
                    _ => unreachable!(),
                };

                set_metric(&mut d.stats, t.target - 1);
                evaluate_achievements(&mut d);
                assert!(
                    branch_level(&d, b.id) < t.tier.level(),
                    "{} {:?} unlocked early at {}",
                    b.id,
                    t.tier,
                    t.target - 1
                );

                set_metric(&mut d.stats, t.target);
                let notices = evaluate_achievements(&mut d);
                assert_eq!(
                    branch_level(&d, b.id),
                    t.tier.level(),
                    "{} {:?} did not unlock at {}",
                    b.id,
                    t.tier,
                    t.target
                );
                assert!(notices.iter().any(|n| n.item_id() == t.reward));
                assert!(is_item_unlocked(&d, t.reward));

                // Level never decreases even if counter drops
                set_metric(&mut d.stats, 0);
                evaluate_achievements(&mut d);
                assert_eq!(branch_level(&d, b.id), t.tier.level());
            }
        }
    }

    #[test]
    fn daily_limits_cap_counters_and_reset_on_new_day() {
        let mut d = AchievementsData::default();
        d.schema_version = CURRENT_SCHEMA_VERSION;

        // Night: 1h/day, Music & Vibe: 8h/day, Days together: 1 after 10m
        for _ in 0..(9 * 3600) {
            record_active_second(&mut d, "2026-05-01", 2, true, true, false);
        }
        assert_eq!(d.stats.night_work_sec, DAILY_LIMIT_NIGHT_SEC);
        assert_eq!(d.stats.music_sec, DAILY_LIMIT_MUSIC_SEC);
        assert_eq!(d.stats.vibe_sec, DAILY_LIMIT_VIBE_SEC);
        assert_eq!(d.stats.days_together, 1);

        // Breaks: 8/day
        for _ in 0..12 {
            record_break_taken(&mut d, "2026-05-01");
        }
        assert_eq!(d.stats.breaks_taken, DAILY_LIMIT_BREAKS);

        // Clean + drops share 10/day
        record_clean(&mut d, "2026-05-01", 6);
        record_drops_eaten(&mut d, "2026-05-01", 10);
        assert_eq!(d.stats.clean_count + d.stats.drops_eaten, DAILY_LIMIT_CLEAN);

        // Watches: 50/day
        for _ in 0..60 {
            record_watch_completed(&mut d, "2026-05-01");
        }
        assert_eq!(d.stats.watches_completed, DAILY_LIMIT_WATCHES);

        // Throws: 30/day
        for _ in 0..40 {
            record_throw(&mut d, "2026-05-01");
        }
        assert_eq!(d.stats.throws, DAILY_LIMIT_THROWS);

        // Screenshots: 20/day
        for _ in 0..25 {
            record_screenshot(&mut d, "2026-05-01");
        }
        assert_eq!(d.stats.screenshots, DAILY_LIMIT_SCREENSHOTS);

        // Rollover to next day resets limits
        record_break_taken(&mut d, "2026-05-02");
        assert_eq!(d.stats.breaks_taken, DAILY_LIMIT_BREAKS + 1);
        record_throw(&mut d, "2026-05-02");
        assert_eq!(d.stats.throws, DAILY_LIMIT_THROWS + 1);
        record_screenshot(&mut d, "2026-05-02");
        assert_eq!(d.stats.screenshots, DAILY_LIMIT_SCREENSHOTS + 1);
        for _ in 0..DAY_TOGETHER_MIN_ACTIVE_SEC {
            record_active_second(&mut d, "2026-05-02", 14, false, false, false);
        }
        assert_eq!(d.stats.days_together, 2);
    }

    #[test]
    fn typist_requires_at_least_60_keys() {
        let mut d = AchievementsData::default();
        d.schema_version = CURRENT_SCHEMA_VERSION;
        record_typing(&mut d, 59, 650);
        assert_eq!(d.stats.best_cpm, 0);
        assert_eq!(branch_level(&d, "typist"), 0);

        record_typing(&mut d, 60, 510);
        assert_eq!(d.stats.best_cpm, 510);
        assert_eq!(branch_level(&d, "typist"), Tier::Gold.level());
    }

    #[test]
    fn all_12_secrets_trigger_correctly() {
        let mut d = AchievementsData::default();
        d.schema_version = CURRENT_SCHEMA_VERSION;

        // 1. asked_for_it, 2. blue_screen, 4. jack_of_all_trades
        record_punishment(&mut d, "eat_cursor");
        assert!(has_secret(&d, "asked_for_it"));
        record_punishment(&mut d, "bsod");
        assert!(has_secret(&d, "blue_screen"));
        for p in ["runaway", "tiny", "strike", "meltdown"] {
            record_punishment(&mut d, p);
        }
        assert!(has_secret(&d, "jack_of_all_trades"));

        // 3. seasick
        record_dizzy(&mut d);
        assert!(has_secret(&d, "seasick"));

        // 5. ricochet
        record_throw_bounces(&mut d, 4);
        assert!(!has_secret(&d, "ricochet"));
        record_throw_bounces(&mut d, 5);
        assert!(has_secret(&d, "ricochet"));

        // 6. word_of_honor (snooze resets streak)
        for _ in 0..9 {
            record_break_taken(&mut d, "2026-06-01");
        }
        record_break_snoozed(&mut d);
        assert_eq!(d.stats.breaks_in_row, 0);
        for _ in 0..10 {
            record_break_taken(&mut d, "2026-06-02");
        }
        assert!(has_secret(&d, "word_of_honor"));

        // 7. zen_day (poke invalidates today, clean day unlocks)
        record_poke(&mut d, "2026-06-03");
        for _ in 0..ZEN_DAY_ACTIVE_SEC {
            record_active_second(&mut d, "2026-06-03", 12, false, false, false);
        }
        assert!(!has_secret(&d, "zen_day"));
        for _ in 0..ZEN_DAY_ACTIVE_SEC {
            record_active_second(&mut d, "2026-06-04", 12, false, false, false);
        }
        assert!(has_secret(&d, "zen_day"));

        // 8. couturier
        record_custom_skin_equipped(&mut d);
        assert!(has_secret(&d, "couturier"));

        // 9. multi_armed
        for _ in 0..MULTI_ARMED_SEC {
            record_active_second(&mut d, "2026-06-05", 14, true, true, true);
        }
        assert!(has_secret(&d, "multi_armed"));

        // 11. welcome_back (7 days later)
        roll_day(&mut d, "2026-06-12");
        assert!(has_secret(&d, "welcome_back"));

        // 12. happy_new_year
        record_active_second(&mut d, "2027-01-01", 10, false, false, false);
        assert!(has_secret(&d, "happy_new_year"));

        // 10. christmas_tree (equip all 5 slots — unlock night_owl gold for aura_moon)
        d.stats.vibe_sec = 20 * 60;
        d.stats.night_work_sec = 3 * 3600;
        evaluate_achievements(&mut d);
        equip_item(&mut d, "bucket");
        equip_item(&mut d, "eyepatch");
        equip_item(&mut d, "lifebuoy");
        equip_item(&mut d, "extra_paws");
        assert!(!has_secret(&d, "christmas_tree"));
        equip_item(&mut d, "aura_moon");
        assert!(has_secret(&d, "christmas_tree"));

        assert_eq!(d.secrets.len(), 12);
    }

    #[test]
    fn migrates_v240_neck_slot_into_five_slots() {
        let mut d = AchievementsData::default();
        d.schema_version = CURRENT_SCHEMA_VERSION;
        d.levels.insert("veteran".into(), 2); // monocle (was bow_tie)
        d.secrets.push("seasick".into()); // lifebuoy
        d.equipped.insert("neck".into(), "bow_tie".into());
        migrate_if_needed(&mut d, &DailyStatsData::default(), "2026-12-14");
        assert!(!d.equipped.contains_key("neck"));
        assert_eq!(equipped_in(&d, EquipSlot::Eyes), Some("monocle"));

        // If neck had lifebuoy and hand is empty -> moves lifebuoy to hand
        d.equipped.clear();
        d.equipped.insert("neck".into(), "lifebuoy".into());
        migrate_if_needed(&mut d, &DailyStatsData::default(), "2026-12-14");
        assert!(!d.equipped.contains_key("neck"));
        assert_eq!(equipped_in(&d, EquipSlot::Hand), Some("lifebuoy"));

        // If hand is already occupied -> keeps hand item, drops neck cleanly
        d.secrets.push("blue_screen".into());
        d.equipped.insert("hand".into(), "bsod_sign".into());
        d.equipped.insert("neck".into(), "lifebuoy".into());
        migrate_if_needed(&mut d, &DailyStatsData::default(), "2026-12-14");
        assert!(!d.equipped.contains_key("neck"));
        assert_eq!(equipped_in(&d, EquipSlot::Hand), Some("bsod_sign"));
    }

    #[test]
    fn migrates_v23_file_and_matches_plan_real_example() {
        // Real data example from the plan:
        // 15h active, 4h AI, 15 breaks, 7 cleans, 114 watches, 474 CPM ->
        // 4 bronzes + 2 silvers = 10 pts -> rank "Приятель" (Buddy)
        let old_json = r#"{
            "stats": {
                "nightWorkSec": 120,
                "musicSec": 300,
                "cleanCount": 4,
                "vibeSec": 14400,
                "breaksTaken": 15,
                "totalActiveSec": 54000,
                "dropsEaten": 3,
                "watchesCompleted": 114
            },
            "unlocked": ["veteran", "vibecoder", "zen_breaks", "tidy_master"],
            "equippedAccessory": "crown"
        }"#;
        let mut data: AchievementsData = serde_json::from_str(old_json).unwrap();
        let daily = DailyStatsData {
            today: DayStats { date: "2026-05-05".into(), work_sec: 1200, ..Default::default() },
            history: vec![
                DayStats { date: "2026-05-04".into(), work_sec: 3600, ..Default::default() },
                DayStats { date: "2026-05-03".into(), work_sec: 3600, ..Default::default() },
                DayStats { date: "2026-05-02".into(), work_sec: 3600, ..Default::default() },
            ],
            top_typing: vec![
                TypingRecord { cpm: 620, keys: 25, duration_ms: 2400, at: 1 }, // ignored (<60 keys)
                TypingRecord { cpm: 474, keys: 120, duration_ms: 15190, at: 2 },
            ],
            summary_shown_date: None,
        };

        let newly = migrate_if_needed(&mut data, &daily, "2026-05-05");
        assert_eq!(data.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(data.stats.days_together, 4); // 3 history + today (>=10m)
        assert_eq!(data.stats.best_cpm, 474);
        assert_eq!(data.stats.first_date.as_deref(), Some("2026-05-02"));

        assert_eq!(branch_level(&data, "veteran"), 1);
        assert_eq!(branch_level(&data, "vibecoder"), 1);
        assert_eq!(branch_level(&data, "zen_breaks"), 1);
        assert_eq!(branch_level(&data, "tidy_master"), 1);
        assert_eq!(branch_level(&data, "overseer"), 2);
        assert_eq!(branch_level(&data, "typist"), 2);
        assert_eq!(total_points(&data), 10);
        assert_eq!(friendship_rank(&data), FriendshipRank::Buddy);

        // Equipped accessory moved to Head slot AND legacy field synced
        assert_eq!(equipped_in(&data, EquipSlot::Head), Some("crown"));
        assert_eq!(data.equipped_accessory.as_deref(), Some("crown"));
        assert!(data.unlocked.contains(&"veteran".to_string()));

        // Newly earned tiers from migration (overseer 1&2, typist 1&2)
        assert_eq!(newly.len(), 4);

        // Re-running migration is a no-op
        let second = migrate_if_needed(&mut data, &daily, "2026-05-05");
        assert!(second.is_empty());
    }

    #[test]
    fn local_moon_phase_matches_known_astronomical_epochs() {
        // Known New Moon: 2000-01-06 18:14 UTC
        let nm = moon_phase_for_unix_sec(947_182_440);
        assert!(!(0.01..=0.99).contains(&nm), "expected new moon ~0.0, got {nm}");
        // Half synodic month later (~14.765 days) -> Full Moon ~0.5
        let fm = moon_phase_for_unix_sec(947_182_440 + (14.765 * 86400.0) as i64);
        assert!((fm - 0.5).abs() < 0.02, "expected full moon ~0.5, got {fm}");
    }
}
