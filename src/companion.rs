//! Complete companion state machine, physics, timers, reactions, Pixel Hub,
//! Mini-Player, Speech Bubbles, and Direct2D software rendering for `main` and `hud`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::achievements::evaluate_achievements;
use crate::activity::{ActivityPayload, TypingSession};
use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::daily_stats::{avg_cpm, format_duration, local_hour_min, DailyStatsStore};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::notifications::WinNotification;
use crate::skin_engine::{
    render_skin, CompiledSkin, CompanionMood, IdleSceneKind, PixelStage, RenderState, STAGE_H,
    STAGE_W,
};
use crate::skins::{load_single_skin, validate_skin_json};
use crate::sound::{self, SoundKind};
use crate::storage::{self, AchievementsData, AppSettings};
use crate::sys_monitor::SysMetricsPayload;
use crate::sys_monitor_fmt::{build_hud_rows, has_any_enabled_metric, LevelClass};
use crate::updater::UpdateInfo;
use crate::watcher::{
    ClipboardReactionPayload, SystemEventPayload, WatcherStatusPayload,
};
use crate::win_monitor::MonitorWorkArea;

pub const BASE_MAIN_W: f32 = 340.0;
pub const BASE_MAIN_H: f32 = 460.0;
pub const PET_BASE_W: f32 = 176.0;
pub const PET_BASE_H: f32 = 152.0;

#[derive(Clone, Copy, Debug)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub enum HitAction {
    BubbleClose,
    BubbleCopy,
    BubbleBodyClick,
    BubbleAction(String),
    HubTab(HubTab),
    HubClear,
    HubSettings,
    HubClose,
    HubNotifClick(usize),
    HubClipClick(usize),
    MiniPlayerPrev,
    MiniPlayerPlayPause,
    MiniPlayerNext,
    PetBody,
}

#[derive(Clone, Debug)]
pub struct HitZone {
    pub rect: UiRect,
    pub action: HitAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubTab {
    Notifs,
    Clip,
    Stats,
    Typing,
}

#[derive(Clone, Debug)]
pub struct NotifHistoryItem {
    pub app_name: String,
    pub primary_id: String,
    pub title: String,
    pub body: String,
    pub time_str: String,
}

#[derive(Clone, Debug)]
pub struct BubbleActionBtn {
    pub id: String,
    pub label: String,
    pub primary: bool,
}

#[derive(Clone, Debug)]
pub struct BubbleState {
    pub badge: String,
    pub title: String,
    pub text: String,
    pub color_swatch: Option<String>,
    pub accent_border: Option<ColorF>,
    pub actions: Vec<BubbleActionBtn>,
    pub copyable_text: Option<String>,
    pub click_notif: Option<(String, String)>, // (primary_id, app_name)
    pub click_open_settings_tab: Option<String>,
    pub click_open_hub_tab: Option<HubTab>,
    pub expires_at: Option<Instant>,
    pub is_break: bool,
}

pub struct CompanionState {
    pub bus: EventBus,
    pub settings: AppSettings,
    pub achievements: AchievementsData,
    pub daily_stats: DailyStatsStore,
    pub compiled_skin: CompiledSkin,
    pub skin_stage: PixelStage,
    pub pbgra_buf: Vec<u8>,

    // Window geometry in physical screen coordinates
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub dpi_scale: f32,
    pub user_hidden: bool,
    pub hidden_for_fs: bool,

    // Live interaction & physics
    pub hovered_pet: bool,
    pub hovered_ui: bool,
    pub dragging: bool,
    pub drag_start_cursor: (i32, i32),
    pub drag_start_win: (i32, i32),
    pub drag_moved: bool,
    pub drag_samples: VecDeque<(Instant, i32, i32)>,
    pub shake_accum: f32,
    pub fly_vx: f32,
    pub fly_vy: f32,
    pub flying: bool,
    pub gravity_dropping: bool,
    pub drop_vy: f32,
    pub prefer_left: bool,
    pub temp_scale: Option<f64>,

    // Petting & poking
    pub rub_distance: f32,
    pub last_rub_pos: Option<(f32, f32)>,
    pub petting_level: f32,
    pub last_pet_bubble: Instant,
    pub poke_times: VecDeque<Instant>,
    pub angry_until: Option<Instant>,
    pub strike_until: Option<Instant>,
    pub punish_end: Option<Instant>,
    pub eating_cursor_until: Option<Instant>,
    pub last_punish_idx: usize,

    // Animation & mood
    pub start_time: Instant,
    pub mood: CompanionMood,
    pub mood_until: Option<Instant>,
    pub blink_stage: u8,
    pub blink_timer: Instant,
    pub next_blink_at: Instant,
    pub talk_phase: u8,
    pub talk_until: Option<Instant>,
    pub gaze_x: f32,
    pub gaze_y: f32,
    pub target_gaze_x: f32,
    pub target_gaze_y: f32,
    pub bob_y: f32,
    pub shake_x: f32,
    pub walk_x: f32,
    pub walk_dir: i32,
    pub glitch_until: Option<Instant>,
    pub idle_scene: IdleSceneKind,
    pub scene_start: Instant,
    pub scene_dur: Duration,
    pub next_scene_at: Instant,
    pub butterfly_pos: Option<[i32; 2]>,
    pub anim_frame: u32,
    pub last_anim_flip: Instant,

    // Break & sleep timers
    pub active_work_sec: u64,
    pub idle_sec: u64,
    pub break_reminded: bool,
    pub break_escalated: bool,
    pub break_reminded_at: Option<Instant>,
    pub snooze_until: Option<Instant>,
    pub sleeping: bool,
    pub last_sec_tick: Instant,
    pub greeted: bool,
    pub last_easter_egg: Instant,

    // Activity, audio, watcher, sys metrics
    pub activity: ActivityPayload,
    pub prev_activity_kind: String,
    pub activity_since: Instant,
    pub last_activity_remark: Instant,
    pub audio_bands: [f32; 5],
    pub beat_bounce: f32,
    pub last_beat_time: Instant,
    pub watcher_status: WatcherStatusPayload,
    pub last_sys_metrics: Option<SysMetricsPayload>,
    pub pending_drop_skin: Option<(String, String)>, // (id, raw_json)
    pub pending_trash_files: Vec<PathBuf>,
    pub pending_update: Option<UpdateInfo>,

    // Notification grouping
    pub notif_group_app: String,
    pub notif_group_count: u32,
    pub notif_group_at: Instant,

    // Bubble & Pixel Hub
    pub bubble: Option<BubbleState>,
    pub hub_open: bool,
    pub hub_tab: HubTab,
    pub hub_scroll: f32,
    pub notif_history: VecDeque<NotifHistoryItem>,
    pub clip_history: VecDeque<String>,
    pub hit_zones: Vec<HitZone>,
    pub needs_redraw: bool,
    pub hud_needs_redraw: bool,
}

impl CompanionState {
    pub fn new(bus: EventBus, settings: AppSettings, achievements: AchievementsData, dpi_scale: f32) -> Self {
        let skin = load_single_skin(&settings.active_skin_id);
        let compiled_skin = CompiledSkin::compile(skin);
        let now = Instant::now();
        let (win_w, win_h) = compute_main_window_size(settings.scale, dpi_scale);
        let mut s = Self {
            bus,
            settings,
            achievements,
            daily_stats: DailyStatsStore::load(),
            compiled_skin,
            skin_stage: PixelStage::new(),
            pbgra_buf: Vec::new(),
            win_x: 100,
            win_y: 100,
            win_w,
            win_h,
            dpi_scale,
            user_hidden: false,
            hidden_for_fs: false,
            hovered_pet: false,
            hovered_ui: false,
            dragging: false,
            drag_start_cursor: (0, 0),
            drag_start_win: (0, 0),
            drag_moved: false,
            drag_samples: VecDeque::new(),
            shake_accum: 0.0,
            fly_vx: 0.0,
            fly_vy: 0.0,
            flying: false,
            gravity_dropping: false,
            drop_vy: 0.0,
            prefer_left: false,
            temp_scale: None,
            rub_distance: 0.0,
            last_rub_pos: None,
            petting_level: 0.0,
            last_pet_bubble: now - Duration::from_secs(30),
            poke_times: VecDeque::new(),
            angry_until: None,
            strike_until: None,
            punish_end: None,
            eating_cursor_until: None,
            last_punish_idx: 0,
            start_time: now,
            mood: CompanionMood::Neutral,
            mood_until: None,
            blink_stage: 0,
            blink_timer: now,
            next_blink_at: now + Duration::from_millis(2400),
            talk_phase: 0,
            talk_until: None,
            gaze_x: 0.0,
            gaze_y: 0.0,
            target_gaze_x: 0.0,
            target_gaze_y: 0.0,
            bob_y: 0.0,
            shake_x: 0.0,
            walk_x: 0.0,
            walk_dir: 1,
            glitch_until: None,
            idle_scene: IdleSceneKind::None,
            scene_start: now,
            scene_dur: Duration::from_secs(0),
            next_scene_at: now + Duration::from_secs(18),
            butterfly_pos: None,
            anim_frame: 0,
            last_anim_flip: now,
            active_work_sec: 0,
            idle_sec: 0,
            break_reminded: false,
            break_escalated: false,
            break_reminded_at: None,
            snooze_until: None,
            sleeping: false,
            last_sec_tick: now,
            greeted: false,
            last_easter_egg: now,
            activity: ActivityPayload {
                activity: "idle".to_string(),
                is_typing: false,
                is_music: false,
                is_watching: false,
                is_cleaning: false,
                is_in_call: false,
                app_name: String::new(),
                window_title: String::new(),
                media_title: String::new(),
                media_artist: String::new(),
                media_playing: false,
                has_media_session: false,
            },
            prev_activity_kind: "idle".to_string(),
            activity_since: now,
            last_activity_remark: now - Duration::from_secs(60),
            audio_bands: [0.0; 5],
            beat_bounce: 0.0,
            last_beat_time: now - Duration::from_secs(5),
            watcher_status: WatcherStatusPayload {
                active: false,
                kind: String::new(),
                name: String::new(),
            },
            last_sys_metrics: None,
            pending_drop_skin: None,
            pending_trash_files: Vec::new(),
            pending_update: None,
            notif_group_app: String::new(),
            notif_group_count: 0,
            notif_group_at: now - Duration::from_secs(60),
            bubble: None,
            hub_open: false,
            hub_tab: HubTab::Notifs,
            hub_scroll: 0.0,
            notif_history: VecDeque::new(),
            clip_history: VecDeque::new(),
            hit_zones: Vec::new(),
            needs_redraw: true,
            hud_needs_redraw: true,
        };
        s.trigger_startup_greeting();
        s
    }

    pub fn lang(&self) -> Lang {
        Lang::from_str(&self.settings.language)
    }

    pub fn effective_scale(&self) -> f64 {
        self.temp_scale.unwrap_or(self.settings.scale)
    }

    pub fn is_dark_theme(&self) -> bool {
        match self.settings.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => crate::win_monitor::is_system_dark_mode(),
        }
    }

    pub fn reload_skin(&mut self) {
        let skin = load_single_skin(&self.settings.active_skin_id);
        self.compiled_skin = CompiledSkin::compile(skin);
        self.needs_redraw = true;
    }

    pub fn play_sfx(&self, kind: SoundKind) {
        if self.settings.sound_enabled && !self.settings.dnd {
            sound::play_sound(kind);
        }
    }

    pub fn set_mood(&mut self, mood: CompanionMood, dur_ms: u64) {
        self.mood = mood;
        self.mood_until = if dur_ms > 0 {
            Some(Instant::now() + Duration::from_millis(dur_ms))
        } else {
            None
        };
        self.needs_redraw = true;
    }

    pub fn show_bubble(&mut self, mut bubble: BubbleState) {
        if self.strike_until.map(|t| Instant::now() < t).unwrap_or(false) && !bubble.is_break {
            return;
        }
        self.hub_open = false;
        let words = bubble.text.split_whitespace().count();
        let talk_ms = ((words as u64) * 160).clamp(800, 3200);
        self.talk_until = Some(Instant::now() + Duration::from_millis(talk_ms));
        if bubble.copyable_text.is_none() && !bubble.text.is_empty() {
            bubble.copyable_text = Some(if bubble.title.is_empty() {
                bubble.text.clone()
            } else {
                format!("{}: {}", bubble.title, bubble.text)
            });
        }
        self.bubble = Some(bubble);
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    pub fn clear_bubble(&mut self) {
        self.bubble = None;
        self.pending_trash_files.clear();
        if let Some((_id, _)) = self.pending_drop_skin.take() {
            self.reload_skin();
        }
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    pub fn should_show_hud(&self) -> bool {
        self.settings.sys_monitor_enabled
            && !self.user_hidden
            && !self.hidden_for_fs
            && !self.sleeping
            && self.bubble.is_none()
            && !self.hub_open
            && has_any_enabled_metric(&self.settings.sys_monitor_metrics)
    }

    fn trigger_startup_greeting(&mut self) {
        if self.greeted || self.settings.dnd {
            return;
        }
        self.greeted = true;
        let lang = self.lang();
        let (h, _) = local_hour_min();
        let text = if (5..12).contains(&h) {
            i18n::pick_lang(lang, i18n::GREET_MORNING_RU, i18n::GREET_MORNING_EN)
        } else if (12..18).contains(&h) {
            i18n::pick_lang(lang, i18n::GREET_DAY_RU, i18n::GREET_DAY_EN)
        } else if (18..23).contains(&h) {
            i18n::pick_lang(lang, i18n::GREET_EVENING_RU, i18n::GREET_EVENING_EN)
        } else {
            i18n::pick_lang(lang, i18n::GREET_NIGHT_RU, i18n::GREET_NIGHT_EN)
        };
        self.idle_scene = IdleSceneKind::WaveHello;
        self.scene_start = Instant::now();
        self.scene_dur = Duration::from_secs(4);
        self.set_mood(CompanionMood::Happy, 4200);
        self.show_bubble(BubbleState {
            badge: i18n::tr(lang, "Привет", "Hey").to_string(),
            title: String::new(),
            text: text.to_string(),
            color_swatch: None,
            accent_border: None,
            actions: Vec::new(),
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(Instant::now() + Duration::from_secs(5)),
            is_break: false,
        });
    }

    pub fn handle_event(&mut self, ev: AppEvent, wa: MonitorWorkArea) {
        let now = Instant::now();
        let lang = self.lang();
        match ev {
            AppEvent::SettingsUpdated(new_s) => {
                let skin_changed = new_s.active_skin_id != self.settings.active_skin_id;
                let scale_changed = (new_s.scale - self.settings.scale).abs() > 0.001;
                let dock_turned_on = new_s.dock_to_taskbar && !self.settings.dock_to_taskbar;
                self.settings = new_s;
                if skin_changed {
                    self.reload_skin();
                }
                if scale_changed {
                    let (nw, nh) = compute_main_window_size(self.effective_scale(), self.dpi_scale);
                    self.win_w = nw;
                    self.win_h = nh;
                }
                if dock_turned_on || (self.settings.dock_to_taskbar && (scale_changed || skin_changed)) {
                    self.snap_to_taskbar(wa);
                }
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
            }
            AppEvent::SkinsUpdated => {
                self.reload_skin();
            }
            AppEvent::AchievementsUpdated(data) => {
                self.achievements = data;
                self.needs_redraw = true;
            }
            AppEvent::SysMetrics(m) => {
                self.last_sys_metrics = Some(m);
                self.hud_needs_redraw = true;
            }
            AppEvent::AudioBeat(ab) => {
                self.audio_bands = ab.bands;
                if ab.beat {
                    self.beat_bounce = 5.0;
                    self.last_beat_time = now;
                }
                if ab.spike && !self.settings.dnd && self.bubble.is_none() {
                    self.set_mood(CompanionMood::Surprised, 2200);
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "Ой!", "Whoa!").to_string(),
                        title: String::new(),
                        text: i18n::pick_lang(lang, i18n::AUDIO_SPIKE_RU, i18n::AUDIO_SPIKE_EN).to_string(),
                        color_swatch: None,
                        accent_border: None,
                        actions: Vec::new(),
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: None,
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(3)),
                        is_break: false,
                    });
                }
                self.needs_redraw = true;
            }
            AppEvent::ActivityChanged(act) => {
                self.on_activity_changed(act);
            }
            AppEvent::TypingSession(ts) => {
                self.on_typing_session(ts);
            }
            AppEvent::WinNotification(n) => {
                self.on_win_notification(n);
            }
            AppEvent::WatcherStatus(ws) => {
                self.watcher_status = ws;
                self.needs_redraw = true;
            }
            AppEvent::WatcherDone(wd) => {
                self.achievements.stats.watches_completed += 1;
                self.check_achievements();
                if !self.settings.dnd {
                    self.set_mood(CompanionMood::Excited, 4500);
                    self.play_sfx(SoundKind::Notify);
                    let text = if wd.kind == "download" {
                        match lang {
                            Lang::Ru => format!("Докачалось: {}!", wd.name),
                            Lang::En => format!("Download finished: {}!", wd.name),
                        }
                    } else {
                        match lang {
                            Lang::Ru => format!("Готово! {} завершил работу.", wd.name),
                            Lang::En => format!("Done! {} has finished.", wd.name),
                        }
                    };
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "Караульный", "Watcher").to_string(),
                        title: String::new(),
                        text,
                        color_swatch: None,
                        accent_border: None,
                        actions: Vec::new(),
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: None,
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(6)),
                        is_break: false,
                    });
                }
            }
            AppEvent::ClipboardHistoryAdd(ch) => {
                if self.clip_history.front().map(|s| s.as_str()) != Some(ch.text.as_str()) {
                    self.clip_history.push_front(ch.text);
                    while self.clip_history.len() > 40 {
                        self.clip_history.pop_back();
                    }
                    if self.hub_open && self.hub_tab == HubTab::Clip {
                        self.needs_redraw = true;
                    }
                }
            }
            AppEvent::ClipboardReaction(cr) => {
                self.on_clipboard_reaction(cr);
            }
            AppEvent::SystemEvent(se) => {
                self.on_system_event(se);
            }
            AppEvent::TriggerTestBreak { escalated } => {
                self.show_break_bubble(escalated);
            }
            AppEvent::TriggerTestNotification => {
                let sample = WinNotification {
                    id: 0,
                    app_name: "Telegram".to_string(),
                    primary_id: "Telegram.TelegramDesktop".to_string(),
                    title: i18n::tr(lang, "Алексей", "Alex").to_string(),
                    body: i18n::tr(
                        lang,
                        "Привет! Пойдём пить кофе через 5 минут?",
                        "Hey! Want to grab coffee in 5 minutes?",
                    )
                    .to_string(),
                };
                self.on_win_notification(sample);
            }
            AppEvent::ResetBreakTimer => {
                self.active_work_sec = 0;
                self.break_reminded = false;
                self.break_escalated = false;
                self.break_reminded_at = None;
                self.snooze_until = None;
                self.set_mood(CompanionMood::Happy, 2500);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Таймер", "Timer").to_string(),
                    title: String::new(),
                    text: i18n::tr(lang, "Таймер перерыва перезапущен.", "Break timer restarted.")
                        .to_string(),
                    color_swatch: None,
                    accent_border: None,
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(3)),
                    is_break: false,
                });
            }
            AppEvent::ResetWindowPosition => {
                self.win_x = wa.work.x + (wa.work.w - self.win_w) / 2;
                self.win_y = wa.work.y + (wa.work.h - self.win_h) / 2;
                if self.settings.dock_to_taskbar {
                    self.snap_to_taskbar(wa);
                }
                self.save_position();
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
            }
            AppEvent::ScreenshotDone { saved } => {
                self.set_mood(CompanionMood::Happy, 3000);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Скриншот", "Screenshot").to_string(),
                    title: String::new(),
                    text: if saved {
                        i18n::tr(lang, "Скрин сохранил!", "Screenshot saved!")
                    } else {
                        i18n::tr(
                            lang,
                            "Скрин в буфере, вставляй куда надо.",
                            "Screenshot copied, paste it anywhere.",
                        )
                    }
                    .to_string(),
                    color_swatch: None,
                    accent_border: None,
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(4)),
                    is_break: false,
                });
            }
            AppEvent::FilesDropped(paths) => {
                self.on_files_dropped(paths);
            }
            AppEvent::UpdateAvailable(info) => {
                self.pending_update = Some(info.clone());
                if !self.settings.dnd {
                    self.set_mood(CompanionMood::Excited, 5000);
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "Обновление", "Update").to_string(),
                        title: format!("Pixel Pal v{}", info.latest_version),
                        text: match lang {
                            Lang::Ru => format!("Доступна новая версия v{}!", info.latest_version),
                            Lang::En => format!("New version v{} is available!", info.latest_version),
                        },
                        color_swatch: None,
                        accent_border: Some(ColorF::rgb(56, 189, 248)),
                        actions: vec![
                            BubbleActionBtn {
                                id: "update_now".to_string(),
                                label: i18n::tr(lang, "Обновить", "Update").to_string(),
                                primary: true,
                            },
                            BubbleActionBtn {
                                id: "update_later".to_string(),
                                label: i18n::tr(lang, "Позже", "Later").to_string(),
                                primary: false,
                            },
                        ],
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: Some("updates".to_string()),
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(18)),
                        is_break: false,
                    });
                }
            }
            AppEvent::OpenSettings(_) | AppEvent::TakeScreenshot { .. } | AppEvent::Quit => {}
        }
    }

    fn on_activity_changed(&mut self, act: ActivityPayload) {
        let now = Instant::now();
        let lang = self.lang();
        let prev_call = self.activity.is_in_call;
        let prev_clean = self.activity.is_cleaning;
        let prev_kind = self.activity.activity.clone();
        let prev_dur = now.duration_since(self.activity_since);

        let kind_changed = act.activity != prev_kind;
        self.activity = act.clone();
        if kind_changed {
            self.prev_activity_kind = prev_kind.clone();
            self.activity_since = now;
        }

        if act.is_cleaning && !prev_clean {
            self.achievements.stats.clean_count += 1;
            self.check_achievements();
        }

        // Call start / end reaction
        if act.is_in_call && !prev_call && !self.settings.dnd {
            self.set_mood(CompanionMood::Focus, 3500);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Созвон", "On Call").to_string(),
                title: String::new(),
                text: i18n::pick_lang(lang, i18n::CALL_JOIN_RU, i18n::CALL_JOIN_EN).to_string(),
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(5)),
                is_break: false,
            });
            self.last_activity_remark = now;
            return;
        } else if !act.is_in_call && prev_call && !self.settings.dnd {
            self.set_mood(CompanionMood::Happy, 3500);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Созвон", "On Call").to_string(),
                title: String::new(),
                text: i18n::pick_lang(lang, i18n::CALL_END_RU, i18n::CALL_END_EN).to_string(),
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(5)),
                is_break: false,
            });
            self.last_activity_remark = now;
            return;
        }

        if !kind_changed || self.settings.dnd || self.sleeping || self.bubble.is_some() || act.is_in_call {
            self.needs_redraw = true;
            return;
        }

        // Activity-chain / combo remarks (cooldown 90s)
        if now.duration_since(self.last_activity_remark) < Duration::from_secs(90) {
            self.needs_redraw = true;
            return;
        }

        let was_code = prev_kind == "coding" || prev_kind == "vibecoding";
        let now_code = act.activity == "coding" || act.activity == "vibecoding";
        let was_fun = prev_kind == "watching" || prev_kind == "gaming";

        let remark: Option<(&str, String, CompanionMood)> = if was_code
            && prev_dur >= Duration::from_secs(120)
            && act.activity == "watching"
        {
            Some((
                i18n::tr(lang, "Заметил!", "Spotted!"),
                i18n::pick_lang(lang, i18n::COMBO_CODE_WATCH_RU, i18n::COMBO_CODE_WATCH_EN).to_string(),
                CompanionMood::Smug,
            ))
        } else if was_code && prev_dur >= Duration::from_secs(120) && act.activity == "gaming" {
            Some((
                i18n::tr(lang, "Заметил!", "Spotted!"),
                i18n::pick_lang(lang, i18n::COMBO_CODE_GAME_RU, i18n::COMBO_CODE_GAME_EN).to_string(),
                CompanionMood::Excited,
            ))
        } else if was_fun && prev_dur >= Duration::from_secs(120) && now_code {
            Some((
                i18n::tr(lang, "Заметил!", "Spotted!"),
                i18n::pick_lang(lang, i18n::COMBO_FUN_CODE_RU, i18n::COMBO_FUN_CODE_EN).to_string(),
                CompanionMood::Happy,
            ))
        } else if now_code && act.is_music {
            Some((
                i18n::tr(lang, "Заметил!", "Spotted!"),
                i18n::pick_lang(lang, i18n::COMBO_CODE_MUSIC_RU, i18n::COMBO_CODE_MUSIC_EN).to_string(),
                CompanionMood::Excited,
            ))
        } else if i18n::rand_f32() < 0.32 {
            match act.activity.as_str() {
                "cleaning" => Some((
                    i18n::tr(lang, "Уборка", "Cleaning"),
                    i18n::pick_lang(lang, i18n::CLEANING_RU, i18n::CLEANING_EN).to_string(),
                    CompanionMood::Happy,
                )),
                "vibecoding" => Some((
                    i18n::tr(lang, "Вайбкодинг", "Vibecoding"),
                    i18n::pick_lang(lang, i18n::VIBECODING_RU, i18n::VIBECODING_EN).to_string(),
                    CompanionMood::Smug,
                )),
                "coding" => Some((
                    i18n::tr(lang, "Кодинг", "Coding"),
                    i18n::pick_lang(lang, i18n::CODING_RU, i18n::CODING_EN).to_string(),
                    CompanionMood::Focus,
                )),
                "gaming" => Some((
                    i18n::tr(lang, "Игры", "Gaming"),
                    i18n::pick_lang(lang, i18n::GAMING_RU, i18n::GAMING_EN).to_string(),
                    CompanionMood::Excited,
                )),
                "watching" => Some((
                    i18n::tr(lang, "Кинозал", "Watch Time"),
                    i18n::pick_lang(lang, i18n::WATCHING_RU, i18n::WATCHING_EN).to_string(),
                    CompanionMood::Happy,
                )),
                "music" => Some((
                    i18n::tr(lang, "Музыка", "Music"),
                    i18n::pick_lang(lang, i18n::MUSIC_RU, i18n::MUSIC_EN).to_string(),
                    CompanionMood::Happy,
                )),
                "chatting" => Some((
                    i18n::tr(lang, "Чатик", "Chat"),
                    i18n::pick_lang(lang, i18n::CHATTING_RU, i18n::CHATTING_EN).to_string(),
                    CompanionMood::Neutral,
                )),
                _ => None,
            }
        } else {
            None
        };

        if let Some((badge, text, m)) = remark {
            self.last_activity_remark = now;
            self.set_mood(m, 4000);
            self.show_bubble(BubbleState {
                badge: badge.to_string(),
                title: String::new(),
                text,
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(5)),
                is_break: false,
            });
        }
        self.needs_redraw = true;
    }

    fn on_typing_session(&mut self, ts: TypingSession) {
        let (cpm, is_record) = self.daily_stats.record_typing_session(ts.keys, ts.duration_ms);
        if is_record && !self.settings.dnd && self.bubble.is_none() {
            let lang = self.lang();
            self.set_mood(CompanionMood::Excited, 4500);
            self.play_sfx(SoundKind::Notify);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Рекорд печати", "Typing record").to_string(),
                title: String::new(),
                text: match lang {
                    Lang::Ru => format!("Новый рекорд скорости: {cpm} зн/мин! Пальцы горят."),
                    Lang::En => format!("New speed record: {cpm} CPM! Fingers on fire."),
                },
                color_swatch: None,
                accent_border: Some(ColorF::rgb(251, 191, 36)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: Some(HubTab::Typing),
                expires_at: Some(Instant::now() + Duration::from_secs(6)),
                is_break: false,
            });
        }
    }

    fn on_win_notification(&mut self, n: WinNotification) {
        if !self.settings.notifications_enabled || self.settings.dnd {
            return;
        }
        let app_low = n.app_name.to_lowercase();
        if self
            .settings
            .ignored_apps
            .iter()
            .any(|ig| !ig.trim().is_empty() && app_low.contains(&ig.trim().to_lowercase()))
        {
            return;
        }

        let (hh, mm) = local_hour_min();
        self.notif_history.push_front(NotifHistoryItem {
            app_name: n.app_name.clone(),
            primary_id: n.primary_id.clone(),
            title: n.title.clone(),
            body: n.body.clone(),
            time_str: format!("{hh:02}:{mm:02}"),
        });
        while self.notif_history.len() > 40 {
            self.notif_history.pop_back();
        }

        let now = Instant::now();
        let group_win = Duration::from_secs(self.settings.notification_group_sec.max(1) as u64);
        if self.notif_group_app == n.app_name && now.duration_since(self.notif_group_at) <= group_win {
            self.notif_group_count += 1;
        } else {
            self.notif_group_app = n.app_name.clone();
            self.notif_group_count = 1;
        }
        self.notif_group_at = now;

        let badge = if self.notif_group_count > 1 {
            format!("{} ({})", n.app_name, self.notif_group_count)
        } else {
            n.app_name.clone()
        };
        let lang = self.lang();
        let text = if n.body.is_empty() && n.title.is_empty() {
            i18n::tr(lang, "Новое уведомление", "New notification").to_string()
        } else if n.body.is_empty() {
            n.title.clone()
        } else {
            n.body.clone()
        };
        let title = if n.body.is_empty() {
            String::new()
        } else {
            n.title.clone()
        };

        self.set_mood(CompanionMood::Surprised, 2800);
        self.play_sfx(SoundKind::Notify);
        self.show_bubble(BubbleState {
            badge,
            title,
            text,
            color_swatch: None,
            accent_border: Some(ColorF::rgb(56, 189, 248)),
            actions: Vec::new(),
            copyable_text: None,
            click_notif: Some((n.primary_id, n.app_name)),
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(self.settings.notification_duration_sec.clamp(2, 30) as u64)),
            is_break: false,
        });
    }

    fn on_clipboard_reaction(&mut self, cr: ClipboardReactionPayload) {
        if self.settings.dnd || self.sleeping {
            return;
        }
        let now = Instant::now();
        let lang = self.lang();
        let math_copy = if cr.kind == "math" {
            Some(cr.display.clone())
        } else {
            None
        };
        let (badge, text, mood, swatch) = match cr.kind.as_str() {
            "color" => (
                i18n::tr(lang, "Цвет", "Color"),
                cr.display,
                CompanionMood::Happy,
                cr.hex_color,
            ),
            "timestamp" => {
                let secs = cr.display.parse::<i64>().unwrap_or(0);
                (
                    "Timestamp",
                    format!("Unix: {secs} s"),
                    CompanionMood::Thinking,
                    None,
                )
            }
            "secret" => (
                i18n::tr(lang, "Секрет!", "Secret!"),
                if cr.display == "private_key" {
                    i18n::tr(
                        lang,
                        "Приватный ключ! Отворачиваюсь и молчу как рыба 🔒",
                        "Private key! Turning away and saying nothing 🔒",
                    )
                    .to_string()
                } else {
                    i18n::pick_lang(lang, i18n::CLIP_SECRET_RU, i18n::CLIP_SECRET_EN).to_string()
                },
                CompanionMood::Suspicious,
                None,
            ),
            "jwt" => (
                "JWT",
                if let Some(rest) = cr.display.strip_prefix("claims:") {
                    match lang {
                        Lang::Ru => format!("JWT-токен ({rest} полей в payload)."),
                        Lang::En => format!("JWT payload ({rest} claims)."),
                    }
                } else {
                    format!("JWT ({})", cr.display)
                },
                CompanionMood::Thinking,
                None,
            ),
            "shell_danger" => {
                let msg = match cr.display.as_str() {
                    "rm_rf" => i18n::tr(lang, "СТОЙ! Это точно надо удалять?! Проверь путь дважды!", "WAIT! Double-check that path before running rm -rf!"),
                    "drop_db" => i18n::tr(lang, "DROP TABLE?! Надеюсь, это не прод-база! 😱", "DROP TABLE?! Please tell me that's not production! 😱"),
                    "git_force" => i18n::tr(lang, "git push --force — смелый манёвр. Ветку проверил?", "git push --force — bold move. Checked the branch?"),
                    _ => i18n::tr(lang, "git reset --hard стирает незакоммиченное! Уверен?", "git reset --hard wipes uncommitted work! Sure about that?"),
                };
                (i18n::tr(lang, "Осторожно!", "Careful!"), msg.to_string(), CompanionMood::Surprised, None)
            }
            "error" => (
                i18n::tr(lang, "Ошибка", "Error"),
                i18n::pick_lang(lang, i18n::CLIP_ERROR_RU, i18n::CLIP_ERROR_EN).to_string(),
                CompanionMood::Sad,
                None,
            ),
            "uuid" => (
                "UUID",
                match lang {
                    Lang::Ru => format!("UUID {} — уникальный на всю Вселенную.", cr.display),
                    Lang::En => format!("UUID {} — globally unique!", cr.display),
                },
                CompanionMood::Thinking,
                None,
            ),
            "ip" => {
                let scope = match cr.display.as_str() {
                    "loopback" => i18n::tr(lang, "Localhost (петля на этот ПК)", "Localhost (loopback)"),
                    "lan" => i18n::tr(lang, "Локальная сеть (LAN)", "Private network (LAN)"),
                    _ => i18n::tr(lang, "Публичный IP-адрес", "Public IP address"),
                };
                ("IP", format!("{} — {scope}", cr.raw), CompanionMood::Thinking, None)
            }
            "cron" => ("Cron", cr.display, CompanionMood::Thinking, None),
            "math" => (
                i18n::tr(lang, "Посчитал", "Calculated"),
                format!("{} = {}", cr.raw, cr.display),
                CompanionMood::Happy,
                None,
            ),
            "url" => {
                let detail = cr.detail.unwrap_or_default();
                let msg = match cr.display.as_str() {
                    "github" => match lang {
                        Lang::Ru => format!("Репозиторий {detail} — звёздочку не забудь!"),
                        Lang::En => format!("Repo {detail} — don't forget to star it!"),
                    },
                    "youtube" => i18n::tr(lang, "Ссылка на YouTube — надеюсь, это туториал, а не мемы на 2 часа!", "YouTube link — hope that's a tutorial and not a 2-hour rabbit hole!").to_string(),
                    "stackoverflow" => i18n::tr(lang, "StackOverflow! Священное искусство Ctrl+C → Ctrl+V.", "StackOverflow! The sacred art of Ctrl+C → Ctrl+V.").to_string(),
                    "localhost" => match lang {
                        Lang::Ru => format!("Локалка на порту :{detail} — удачи с тестами!"),
                        Lang::En => format!("Local dev server on :{detail} — happy testing!"),
                    },
                    "figma" => i18n::tr(lang, "Ссылка на Figma — пиксель в пиксель!", "Figma link — pixel-perfect mode!").to_string(),
                    _ => match lang {
                        Lang::Ru => format!("Ссылка на {detail} с рекламными utm-хвостами!"),
                        Lang::En => format!("Link to {detail} has utm tracking parameters!"),
                    },
                };
                ("URL", msg, CompanionMood::Wink, None)
            }
            "json" => {
                let detail = cr.detail.unwrap_or_default();
                let msg = match cr.display.as_str() {
                    "object" => match lang {
                        Lang::Ru => format!("Валидный JSON ✓ • объект ({detail} кл.)"),
                        Lang::En => format!("Valid JSON ✓ • object ({detail} keys)"),
                    },
                    "array" => match lang {
                        Lang::Ru => format!("Валидный JSON ✓ • массив ({detail} эл.)"),
                        Lang::En => format!("Valid JSON ✓ • array ({detail} items)"),
                    },
                    _ => i18n::tr(lang, "Похоже на сломанный JSON ✗ — проверь кавычки и запятые!", "Broken JSON ✗ — check your quotes and commas!").to_string(),
                };
                ("JSON", msg, CompanionMood::Thinking, None)
            }
            "base64" => ("Base64", cr.display, CompanionMood::Thinking, None),
            "lorem" => (
                "Lorem Ipsum",
                i18n::tr(
                    lang,
                    "Классический Lorem Ipsum! Когда уже настоящий текст пришлют?",
                    "Classic Lorem Ipsum! Still waiting on real copy?",
                )
                .to_string(),
                CompanionMood::Smug,
                None,
            ),
            "long_text" => {
                let words = cr.detail.unwrap_or_default();
                (
                    i18n::tr(lang, "Большой текст", "Long Text"),
                    match lang {
                        Lang::Ru => format!("В буфере {} симв. (~{words} слов).", cr.display),
                        Lang::En => format!("{} chars (~{words} words) copied.", cr.display),
                    },
                    CompanionMood::Surprised,
                    None,
                )
            }
            "image" => (
                i18n::tr(lang, "Скриншот", "Screenshot"),
                match lang {
                    Lang::Ru => format!("Картинка в буфере: {}", cr.display),
                    Lang::En => format!("Image in clipboard: {}", cr.display),
                },
                CompanionMood::Happy,
                None,
            ),
            _ => return,
        };

        self.set_mood(mood, 3500);
        self.show_bubble(BubbleState {
            badge: badge.to_string(),
            title: String::new(),
            text,
            color_swatch: swatch,
            accent_border: None,
            actions: Vec::new(),
            copyable_text: math_copy,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(5)),
            is_break: false,
        });
    }

    fn on_system_event(&mut self, se: SystemEventPayload) {
        if self.settings.dnd {
            return;
        }
        let now = Instant::now();
        let lang = self.lang();
        let (badge, text, mood) = match se.kind.as_str() {
            "battery_plugged" => (
                i18n::tr(lang, "Питание", "Power"),
                i18n::tr(lang, "Ням, розетка! Свежее электричество пошло!", "Yum, wall power! Fresh electrons coming right up!").to_string(),
                CompanionMood::Happy,
            ),
            "battery_unplugged" => (
                i18n::tr(lang, "Питание", "Power"),
                i18n::tr(lang, "Переходим на батарейку — режим автономного выживания!", "Switching to battery — portable survival mode engaged!").to_string(),
                CompanionMood::Neutral,
            ),
            "battery_low" => (
                i18n::tr(lang, "Питание", "Power"),
                match lang {
                    Lang::Ru => format!("Заряд всего {}%! Покорми ноут розеткой!", se.detail),
                    Lang::En => format!("Battery at {}%! Plug in the charger soon!", se.detail),
                },
                CompanionMood::Sad,
            ),
            "battery_full" => (
                i18n::tr(lang, "Питание", "Power"),
                i18n::tr(lang, "100% заряда! Полный бак, готов к любым подвигам!", "100% charged! Full tank, ready for anything!").to_string(),
                CompanionMood::Excited,
            ),
            "usb_drive_in" => (
                i18n::tr(lang, "Устройство", "Device"),
                match lang {
                    Lang::Ru => format!("О, флешка ({}) подъехала! Что там, секретные архивы?", se.detail),
                    Lang::En => format!("Ooh, drive {} plugged in! Secret archives?", se.detail),
                },
                CompanionMood::Surprised,
            ),
            "usb_drive_out" => (
                i18n::tr(lang, "Устройство", "Device"),
                match lang {
                    Lang::Ru => format!("Диск {} отключён. Надеюсь, через безопасное извлечение 😉", se.detail),
                    Lang::En => format!("Drive {} disconnected. Hope you safely ejected it 😉", se.detail),
                },
                CompanionMood::Wink,
            ),
            "audio_device_in" => (
                i18n::tr(lang, "Устройство", "Device"),
                i18n::tr(lang, "О, новое аудиоустройство! Наушники подключил? Врубай музло!", "New audio device detected! Headphones in? Queue the tunes!").to_string(),
                CompanionMood::Happy,
            ),
            "audio_device_out" => (
                i18n::tr(lang, "Устройство", "Device"),
                i18n::tr(lang, "Аудиоустройство отключилось — осторожнее, звук может пойти в динамики!", "Audio device unplugged — careful, sound might switch to speakers!").to_string(),
                CompanionMood::Surprised,
            ),
            "device_connected" => (
                i18n::tr(lang, "Устройство", "Device"),
                i18n::tr(lang, "О, новая железка по USB подключилась!", "Ooh, new USB hardware plugged in!").to_string(),
                CompanionMood::Surprised,
            ),
            "device_disconnected" => (
                i18n::tr(lang, "Устройство", "Device"),
                i18n::tr(lang, "Устройство отключено — на один провод меньше!", "Device disconnected — one less cable on the desk!").to_string(),
                CompanionMood::Neutral,
            ),
            _ => return,
        };
        self.set_mood(mood, 3500);
        self.show_bubble(BubbleState {
            badge: badge.to_string(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: None,
            actions: Vec::new(),
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(5)),
            is_break: false,
        });
    }

    fn on_files_dropped(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let now = Instant::now();
        let lang = self.lang();
        // Check if single .json skin file
        if paths.len() == 1 {
            if let Some(ext) = paths[0].extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("json") {
                    if let Ok(raw) = std::fs::read_to_string(&paths[0]) {
                        let val = validate_skin_json(&raw);
                        if val.valid {
                            if let Some(skin) = val.skin {
                                let sname = skin.name.clone();
                                let sid = skin.id.clone();
                                self.compiled_skin = CompiledSkin::compile(std::sync::Arc::new(skin));
                                self.pending_drop_skin = Some((sid, val.cleaned_json));
                                self.set_mood(CompanionMood::Excited, 6000);
                                self.show_bubble(BubbleState {
                                    badge: i18n::tr(lang, "Примерка скина", "Skin Try-On").to_string(),
                                    title: String::new(),
                                    text: match lang {
                                        Lang::Ru => format!("О, новый прикид «{sname}»! Сохранить?"),
                                        Lang::En => format!("Ooh, new look \"{sname}\"! Keep it?"),
                                    },
                                    color_swatch: None,
                                    accent_border: None,
                                    actions: vec![
                                        BubbleActionBtn {
                                            id: "drop_skin_save".to_string(),
                                            label: i18n::tr(lang, "Сохранить", "Save").to_string(),
                                            primary: true,
                                        },
                                        BubbleActionBtn {
                                            id: "drop_skin_cancel".to_string(),
                                            label: i18n::tr(lang, "Отмена", "Cancel").to_string(),
                                            primary: false,
                                        },
                                    ],
                                    copyable_text: None,
                                    click_notif: None,
                                    click_open_settings_tab: None,
                                    click_open_hub_tab: None,
                                    expires_at: Some(now + Duration::from_secs(20)),
                                    is_break: false,
                                });
                                return;
                            }
                        } else {
                            self.set_mood(CompanionMood::Sad, 3000);
                            self.show_bubble(BubbleState {
                                badge: i18n::tr(lang, "Примерка скина", "Skin Try-On").to_string(),
                                title: String::new(),
                                text: i18n::tr(
                                    lang,
                                    "Этот .json не похож на скин Pixel Pal.",
                                    "This .json doesn't look like a valid Pixel Pal skin.",
                                )
                                .to_string(),
                                color_swatch: None,
                                accent_border: None,
                                actions: Vec::new(),
                                copyable_text: None,
                                click_notif: None,
                                click_open_settings_tab: None,
                                click_open_hub_tab: None,
                                expires_at: Some(now + Duration::from_secs(5)),
                                is_break: false,
                            });
                            return;
                        }
                    }
                }
            }
        }

        if !self.settings.drop_to_trash {
            return;
        }
        let count = paths.len();
        let first_name = paths[0]
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        self.pending_trash_files = paths;
        self.set_mood(CompanionMood::Surprised, 4000);
        let text = if count == 1 {
            match lang {
                Lang::Ru => format!("Отправить «{first_name}» в Корзину?"),
                Lang::En => format!("Move \"{first_name}\" to Recycle Bin?"),
            }
        } else {
            match lang {
                Lang::Ru => format!("Отправить {count} файл(ов) в Корзину?"),
                Lang::En => format!("Move {count} files to Recycle Bin?"),
            }
        };
        self.show_bubble(BubbleState {
            badge: i18n::tr(lang, "Удаление", "Confirm Delete").to_string(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: Some(ColorF::rgb(244, 63, 94)),
            actions: vec![
                BubbleActionBtn {
                    id: "drop_trash_confirm".to_string(),
                    label: i18n::tr(lang, "В корзину", "Recycle").to_string(),
                    primary: true,
                },
                BubbleActionBtn {
                    id: "drop_trash_cancel".to_string(),
                    label: i18n::tr(lang, "Отмена", "Cancel").to_string(),
                    primary: false,
                },
            ],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(15)),
            is_break: false,
        });
    }

    pub fn show_break_bubble(&mut self, escalated: bool) {
        let lang = self.lang();
        self.break_reminded = true;
        self.break_escalated = escalated;
        if self.break_reminded_at.is_none() {
            self.break_reminded_at = Some(Instant::now());
        }
        let mins = self.settings.break_interval_min;
        let text = if escalated {
            i18n::pick_lang(lang, i18n::BREAK_ESCALATED_RU, i18n::BREAK_ESCALATED_EN).to_string()
        } else {
            i18n::break_soft_phrase(lang, mins)
        };
        self.set_mood(
            if escalated {
                CompanionMood::Angry
            } else {
                CompanionMood::Surprised
            },
            0,
        );
        self.play_sfx(if escalated {
            SoundKind::BreakEscalated
        } else {
            SoundKind::BreakSoft
        });
        self.show_bubble(BubbleState {
            badge: if escalated {
                i18n::tr(lang, "Хватит сидеть!", "Get up already!")
            } else {
                i18n::tr(lang, "Пора размяться", "Break time")
            }
            .to_string(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: Some(if escalated {
                ColorF::rgb(239, 68, 68)
            } else {
                ColorF::rgb(251, 191, 36)
            }),
            actions: vec![
                BubbleActionBtn {
                    id: "break_done".to_string(),
                    label: i18n::tr(lang, "Отошёл", "Took a break").to_string(),
                    primary: true,
                },
                BubbleActionBtn {
                    id: "break_snooze".to_string(),
                    label: i18n::tr(lang, "+10 мин", "+10 min").to_string(),
                    primary: false,
                },
            ],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: None,
            is_break: true,
        });
    }

    fn check_achievements(&mut self) {
        let newly = evaluate_achievements(&mut self.achievements);
        if newly.is_empty() {
            return;
        }
        let _ = storage::save_achievements(&self.achievements);
        let lang = self.lang();
        if let Some(def) = newly.first() {
            self.set_mood(CompanionMood::Excited, 5000);
            self.play_sfx(SoundKind::Notify);
            let title = def.title(lang.as_str());
            let acc = def.accessory_name(lang.as_str());
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Достижение!", "Achievement!").to_string(),
                title: String::new(),
                text: match lang {
                    Lang::Ru => format!("🏆 «{title}» — открыт аксессуар: {acc}!"),
                    Lang::En => format!("🏆 \"{title}\" — unlocked: {acc}!"),
                },
                color_swatch: None,
                accent_border: Some(ColorF::rgb(251, 191, 36)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: Some("achievements".to_string()),
                click_open_hub_tab: None,
                expires_at: Some(Instant::now() + Duration::from_secs(9)),
                is_break: false,
            });
        }
    }

    /// Called on ~30-60ms timer tick from main message loop.
    /// Returns true if the window position moved during physics.
    pub fn tick(&mut self, wa: MonitorWorkArea, cursor_pos: (i32, i32), idle_ms: u64) -> bool {
        let now = Instant::now();
        let mut pos_changed = false;

        // 1. Check bubble expiration
        if let Some(ref b) = self.bubble {
            if let Some(exp) = b.expires_at {
                if now >= exp {
                    self.clear_bubble();
                }
            }
        }

        // 2. Check temporary mood / glitch / punish expirations
        if let Some(until) = self.mood_until {
            if now >= until {
                self.mood_until = None;
                self.mood = if self.sleeping {
                    CompanionMood::Sleepy
                } else {
                    CompanionMood::Neutral
                };
                self.needs_redraw = true;
            }
        }
        if let Some(until) = self.punish_end {
            if now >= until {
                self.punish_end = None;
                if self.temp_scale.is_some() {
                    self.temp_scale = None;
                    let (nw, nh) = compute_main_window_size(self.effective_scale(), self.dpi_scale);
                    self.win_w = nw;
                    self.win_h = nh;
                    pos_changed = true;
                }
                self.needs_redraw = true;
            }
        }
        if let Some(until) = self.eating_cursor_until {
            if now >= until {
                self.eating_cursor_until = None;
                let lang = self.lang();
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Возмездие!", "Payback!").to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        "Фу, пластмассовый и невкусный! Забирай обратно и больше не тыкай!",
                        "Blegh, tastes like plastic! Take it back and stop poking me!",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: None,
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(4)),
                    is_break: false,
                });
            }
        }

        // 3. Gaze tracking toward cursor
        if self.settings.follow_cursor && !self.sleeping {
            let pet_cx = self.win_x + self.win_w / 2;
            let pet_cy = self.win_y + self.win_h - (PET_BASE_H * self.effective_scale() as f32 * self.dpi_scale * 0.5) as i32;
            let dx = (cursor_pos.0 - pet_cx) as f32;
            let dy = (cursor_pos.1 - pet_cy) as f32;
            let dist = dx.hypot(dy).max(1.0);
            let norm = (dist / 220.0).min(1.0);
            self.target_gaze_x = (dx / dist) * norm;
            self.target_gaze_y = (dy / dist) * norm;
        } else {
            self.target_gaze_x = 0.0;
            self.target_gaze_y = 0.0;
        }
        let gx_diff = self.target_gaze_x - self.gaze_x;
        let gy_diff = self.target_gaze_y - self.gaze_y;
        if gx_diff.abs() > 0.01 || gy_diff.abs() > 0.01 {
            self.gaze_x += gx_diff * 0.25;
            self.gaze_y += gy_diff * 0.25;
            self.needs_redraw = true;
        }

        // 4. Blinking state machine
        if !self.sleeping {
            if self.blink_stage == 0 && now >= self.next_blink_at {
                self.blink_stage = 1;
                self.blink_timer = now + Duration::from_millis(45);
                self.needs_redraw = true;
            } else if self.blink_stage == 1 && now >= self.blink_timer {
                self.blink_stage = 2;
                self.blink_timer = now + Duration::from_millis(95);
                self.needs_redraw = true;
            } else if self.blink_stage == 2 && now >= self.blink_timer {
                self.blink_stage = 0;
                let next_ms = 2400 + (i18n::rand_u64() % 3400);
                self.next_blink_at = now + Duration::from_millis(next_ms);
                self.needs_redraw = true;
            }
        }

        // 5. Talking mouth animation
        if let Some(tu) = self.talk_until {
            if now < tu {
                let phase = (((now.duration_since(self.start_time).as_millis() / 110) % 2) + 1) as u8;
                if phase != self.talk_phase {
                    self.talk_phase = phase;
                    self.needs_redraw = true;
                }
            } else {
                self.talk_until = None;
                self.talk_phase = 0;
                self.needs_redraw = true;
            }
        }

        // 6. Prop 2-frame animation flip (~400ms)
        if now.duration_since(self.last_anim_flip) >= Duration::from_millis(380) {
            self.last_anim_flip = now;
            self.anim_frame = self.anim_frame.wrapping_add(1);
            self.needs_redraw = true;
        }

        // 7. Audio beat bounce decay & petting decay
        if self.beat_bounce > 0.05 {
            self.beat_bounce *= 0.78;
            self.needs_redraw = true;
        } else {
            self.beat_bounce = 0.0;
        }
        if self.petting_level > 0.01 {
            self.petting_level = (self.petting_level - 0.015).max(0.0);
            self.needs_redraw = true;
        }

        // 8. Bobbing & shake & idle mini-scenes
        let t = now.duration_since(self.start_time).as_secs_f32();
        let base_bob = if self.sleeping {
            (t * 1.4).sin() * 1.2
        } else if self.break_escalated {
            -(t * 10.0).sin().abs() * 7.0
        } else {
            (t * 2.4).sin() * 2.0
        };
        let new_bob = base_bob - self.beat_bounce;
        if (new_bob - self.bob_y).abs() > 0.25 {
            self.bob_y = new_bob;
            self.needs_redraw = true;
        }
        self.shake_x = if self.break_escalated || self.mood == CompanionMood::Angry {
            (t * 28.0).sin() * 2.0
        } else {
            0.0
        };

        // Mini-scene management
        if self.idle_scene != IdleSceneKind::None {
            let elapsed = now.duration_since(self.scene_start);
            if elapsed >= self.scene_dur {
                self.idle_scene = IdleSceneKind::None;
                self.walk_x = 0.0;
                self.butterfly_pos = None;
                self.next_scene_at = now + Duration::from_secs(24 + (i18n::rand_u64() % 28));
                self.needs_redraw = true;
            } else {
                let p = elapsed.as_secs_f32() / self.scene_dur.as_secs_f32().max(0.1);
                match self.idle_scene {
                    IdleSceneKind::Stroll => {
                        let wave = (p * std::f32::consts::TAU).sin();
                        self.walk_x = wave * 18.0;
                        self.walk_dir = if (p * std::f32::consts::TAU).cos() >= 0.0 { 1 } else { -1 };
                    }
                    IdleSceneKind::ButterflyChase => {
                        let bx = (90.0 + (p * std::f32::consts::TAU * 1.5).sin() * 54.0).round() as i32;
                        let by = (34.0 + (p * std::f32::consts::TAU * 3.0).cos() * 16.0).round() as i32;
                        self.butterfly_pos = Some([bx, by]);
                        self.target_gaze_x = ((bx - 90) as f32 / 54.0).clamp(-1.0, 1.0);
                        self.target_gaze_y = -0.6;
                    }
                    _ => {}
                }
                self.needs_redraw = true;
            }
        } else if !self.sleeping
            && !self.dragging
            && !self.flying
            && self.activity.activity == "idle"
            && !self.activity.is_typing
            && now >= self.next_scene_at
        {
            let scenes = [
                IdleSceneKind::CoffeeBreak,
                IdleSceneKind::ButterflyChase,
                IdleSceneKind::Juggling,
                IdleSceneKind::Stroll,
                IdleSceneKind::ReadingChill,
                IdleSceneKind::GamingHandheld,
            ];
            self.idle_scene = scenes[(i18n::rand_u64() as usize) % scenes.len()];
            self.scene_start = now;
            self.scene_dur = Duration::from_secs(6);
            self.needs_redraw = true;
        }

        // 9. Throw-bounce physics & gravity docking
        if self.flying {
            self.win_x += self.fly_vx.round() as i32;
            self.win_y += self.fly_vy.round() as i32;
            self.fly_vy += 1.3; // gravity
            self.fly_vx *= 0.985;
            self.fly_vy *= 0.985;

            let min_x = wa.work.x;
            let max_x = (wa.work.x + wa.work.w - self.win_w).max(min_x);
            let min_y = wa.work.y;
            let floor_y = self.taskbar_dock_y(wa);
            let max_y = if self.settings.dock_to_taskbar {
                floor_y
            } else {
                (wa.work.y + wa.work.h - self.win_h).max(min_y)
            };

            if self.win_x < min_x {
                self.win_x = min_x;
                self.fly_vx = self.fly_vx.abs() * 0.72;
            } else if self.win_x > max_x {
                self.win_x = max_x;
                self.fly_vx = -self.fly_vx.abs() * 0.72;
            }
            if self.win_y < min_y {
                self.win_y = min_y;
                self.fly_vy = self.fly_vy.abs() * 0.72;
            } else if self.win_y >= max_y {
                self.win_y = max_y;
                self.fly_vy = -self.fly_vy.abs() * 0.58;
                self.fly_vx *= 0.82;
                if self.fly_vy.abs() < 3.0 && self.fly_vx.abs() < 2.0 {
                    self.flying = false;
                    self.fly_vx = 0.0;
                    self.fly_vy = 0.0;
                    self.save_position();
                }
            }
            pos_changed = true;
            self.needs_redraw = true;
        } else if self.gravity_dropping && self.settings.dock_to_taskbar {
            let target_y = self.taskbar_dock_y(wa);
            self.drop_vy += 2.2;
            self.win_y += self.drop_vy.round() as i32;
            if self.win_y >= target_y {
                self.win_y = target_y;
                self.gravity_dropping = false;
                self.drop_vy = 0.0;
                self.save_position();
            }
            pos_changed = true;
            self.needs_redraw = true;
        }

        // Update edge-aware side preference
        let center_x = self.win_x + self.win_w / 2;
        self.prefer_left = center_x > wa.work.x + wa.work.w - (self.win_w * 3 / 4);

        // 10. 1-second timer tick (break timer, sleep, daily stats, achievements, daily summary)
        if now.duration_since(self.last_sec_tick) >= Duration::from_secs(1) {
            self.last_sec_tick = now;
            self.on_one_second_tick(idle_ms);
        }

        pos_changed
    }

    fn on_one_second_tick(&mut self, idle_ms: u64) {
        let now = Instant::now();
        let idle_sec = idle_ms / 1000;
        self.idle_sec = idle_sec;
        self.daily_stats.record_tick(idle_sec);

        // Sleep after 90s idle
        let should_sleep = idle_sec >= 90 && !self.dragging && !self.flying;
        if should_sleep != self.sleeping {
            self.sleeping = should_sleep;
            if self.sleeping {
                self.mood = CompanionMood::Sleepy;
                self.mood_until = None;
            } else if self.mood == CompanionMood::Sleepy {
                self.mood = CompanionMood::Neutral;
            }
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }

        // Achievement stats accumulation (active PC use)
        if idle_sec < 60 {
            self.achievements.stats.total_active_sec += 1;
            let (hh, _) = local_hour_min();
            if hh < 5 {
                self.achievements.stats.night_work_sec += 1;
            }
            if self.activity.is_music || self.activity.activity == "music" {
                self.achievements.stats.music_sec += 1;
            }
            if self.activity.activity == "vibecoding" {
                self.achievements.stats.vibe_sec += 1;
            }
            if self.achievements.stats.total_active_sec % 30 == 0 {
                let _ = storage::save_achievements(&self.achievements);
                self.check_achievements();
            }
        }

        // Break timer logic
        let idle_reset_sec = (self.settings.idle_reset_min as u64) * 60;
        let break_interval_sec = (self.settings.break_interval_min as u64) * 60;
        let escalate_sec = (self.settings.escalate_after_min as u64) * 60;

        if idle_sec >= idle_reset_sec {
            let was_reminded = self.break_reminded;
            self.active_work_sec = 0;
            self.break_reminded = false;
            self.break_escalated = false;
            self.break_reminded_at = None;
            self.snooze_until = None;
            if was_reminded {
                self.daily_stats.record_break();
                self.achievements.stats.breaks_taken += 1;
                self.check_achievements();
                if !self.settings.dnd {
                    let lang = self.lang();
                    self.set_mood(CompanionMood::Happy, 4000);
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "О, вернулся", "Welcome back").to_string(),
                        title: String::new(),
                        text: i18n::pick_lang(lang, i18n::RETURN_RU, i18n::RETURN_EN).to_string(),
                        color_swatch: None,
                        accent_border: None,
                        actions: Vec::new(),
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: None,
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(5)),
                        is_break: false,
                    });
                }
            }
        } else if idle_sec < 60 && !self.settings.dnd {
            self.active_work_sec += 1;
            let snoozed = self.snooze_until.map(|t| now < t).unwrap_or(false);
            if !self.break_reminded && !snoozed && self.active_work_sec >= break_interval_sec {
                self.show_break_bubble(false);
            } else if self.break_reminded && !self.break_escalated {
                if let Some(rem_at) = self.break_reminded_at {
                    if now.duration_since(rem_at) >= Duration::from_secs(escalate_sec) {
                        self.show_break_bubble(true);
                    }
                }
            }
        }

        // Daily summary check
        if !self.settings.dnd
            && self.bubble.is_none()
            && self
                .daily_stats
                .is_summary_due(self.settings.daily_summary_enabled, &self.settings.daily_summary_time)
        {
            self.daily_stats.mark_summary_shown();
            let lang = self.lang();
            let t = &self.daily_stats.data.today;
            let work = format_duration(t.work_sec, lang.as_str());
            let rest = format_duration(t.rest_sec, lang.as_str());
            let cpm = avg_cpm(t);
            let text = match lang {
                Lang::Ru => {
                    let mut s = format!("Работал {work}, отдыхал {rest}, перерывов: {}.", t.breaks);
                    if cpm > 0 {
                        s.push_str(&format!(" Печать: {cpm} зн/мин."));
                    }
                    s.push_str(" Нажми, чтобы открыть подробности.");
                    s
                }
                Lang::En => {
                    let mut s = format!("Worked {work}, rested {rest}, breaks: {}.", t.breaks);
                    if cpm > 0 {
                        s.push_str(&format!(" Typing: {cpm} CPM."));
                    }
                    s.push_str(" Click for details.");
                    s
                }
            };
            self.set_mood(CompanionMood::Happy, 5000);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Итоги дня", "Daily summary").to_string(),
                title: String::new(),
                text,
                color_swatch: None,
                accent_border: Some(ColorF::rgb(56, 189, 248)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: Some(HubTab::Stats),
                expires_at: Some(now + Duration::from_secs(14)),
                is_break: false,
            });
        }

        // Occasional witty thought (every ~18 min when idle)
        if !self.settings.dnd
            && !self.sleeping
            && self.bubble.is_none()
            && now.duration_since(self.last_easter_egg) >= Duration::from_secs(18 * 60)
        {
            self.last_easter_egg = now;
            let lang = self.lang();
            self.set_mood(CompanionMood::Thinking, 4000);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Мысль дня", "Random Thought").to_string(),
                title: String::new(),
                text: i18n::pick_lang(lang, i18n::EASTER_EGGS_RU, i18n::EASTER_EGGS_EN).to_string(),
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(7)),
                is_break: false,
            });
        }
    }

    pub fn taskbar_dock_y(&self, wa: MonitorWorkArea) -> i32 {
        let foot_v = self.compiled_skin.foot_floor_virtual_y() as f32;
        let pet_h_px = PET_BASE_H * self.effective_scale() as f32 * self.dpi_scale;
        let pet_top_in_win = self.win_h as f32 - pet_h_px;
        let px_scale = (pet_h_px / STAGE_H as f32).min(
            (PET_BASE_W * self.effective_scale() as f32 * self.dpi_scale) / STAGE_W as f32,
        );
        let stage_offset_y = (pet_h_px - STAGE_H as f32 * px_scale) * 0.5;
        let foot_in_win = (pet_top_in_win + stage_offset_y + foot_v * px_scale).round() as i32;
        wa.work.y + wa.work.h - foot_in_win
    }

    pub fn snap_to_taskbar(&mut self, wa: MonitorWorkArea) {
        self.win_y = self.taskbar_dock_y(wa);
        self.win_x = self
            .win_x
            .clamp(wa.work.x, (wa.work.x + wa.work.w - self.win_w).max(wa.work.x));
    }

    pub fn save_position(&mut self) {
        self.settings.pos_x = Some(self.win_x);
        self.settings.pos_y = Some(self.win_y);
        let _ = storage::save_settings(&self.settings);
    }

    /// Handles left-click poke on the pet body (when not dragged).
    pub fn on_pet_poke(&mut self, wa: MonitorWorkArea) {
        let now = Instant::now();
        let lang = self.lang();
        self.play_sfx(SoundKind::Click);
        self.poke_times.push_back(now);
        while let Some(&front) = self.poke_times.front() {
            if now.duration_since(front) > Duration::from_secs(5) {
                self.poke_times.pop_front();
            } else {
                break;
            }
        }
        let streak = self.poke_times.len();

        if streak >= 8 {
            self.poke_times.clear();
            self.trigger_punishment(wa);
            return;
        }
        if streak >= 6 {
            self.set_mood(CompanionMood::Angry, 3500);
            self.show_bubble(BubbleState {
                badge: "💢".to_string(),
                title: String::new(),
                text: i18n::pick_lang(lang, i18n::POKE_WARN_RU, i18n::POKE_WARN_EN).to_string(),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(239, 68, 68)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(4)),
                is_break: false,
            });
            return;
        }
        if streak >= 4 {
            self.set_mood(CompanionMood::Angry, 3000);
            self.show_bubble(BubbleState {
                badge: "😠".to_string(),
                title: String::new(),
                text: i18n::pick_lang(lang, i18n::POKE_SPAM_RU, i18n::POKE_SPAM_EN).to_string(),
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(4)),
                is_break: false,
            });
            return;
        }

        self.set_mood(CompanionMood::Surprised, 1800);
        self.show_bubble(BubbleState {
            badge: self.compiled_skin.skin.name.clone(),
            title: String::new(),
            text: i18n::pick_lang(lang, i18n::POKE_RU, i18n::POKE_EN).to_string(),
            color_swatch: None,
            accent_border: None,
            actions: Vec::new(),
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(4)),
            is_break: false,
        });
    }

    fn trigger_punishment(&mut self, wa: MonitorWorkArea) {
        let now = Instant::now();
        let lang = self.lang();
        let idx = self.last_punish_idx % 6;
        self.last_punish_idx += 1;

        match idx {
            0 => {
                // eat_cursor
                let mx = self.win_x + self.win_w / 2;
                let my = self.win_y + self.win_h - (PET_BASE_H * self.effective_scale() as f32 * self.dpi_scale * 0.42) as i32;
                let spit_dx = if self.prefer_left { -160 } else { 160 };
                crate::win_monitor::eat_cursor(mx, my, spit_dx, 2600);
                self.eating_cursor_until = Some(now + Duration::from_millis(2600));
                self.set_mood(CompanionMood::Angry, 3000);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Возмездие!", "Payback!").to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        "АМ! Я съел твой курсор! Посиди без него! (Esc — пощада)",
                        "CHOMP! I ate your cursor! Have fun without it! (Esc for mercy)",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: Some(ColorF::rgb(239, 68, 68)),
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(4)),
                    is_break: false,
                });
            }
            1 => {
                // runaway
                let target_x = if self.win_x < wa.work.x + wa.work.w / 2 {
                    wa.work.x + wa.work.w - self.win_w - 40
                } else {
                    wa.work.x + 40
                };
                self.fly_vx = ((target_x - self.win_x) as f32 / 14.0).clamp(-45.0, 45.0);
                self.fly_vy = -18.0;
                self.flying = true;
                self.set_mood(CompanionMood::Angry, 3500);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Возмездие!", "Payback!").to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        "ВСЁ, Я СБЕГАЮ! Попробуй теперь догони меня по экрану!",
                        "THAT'S IT, I'M RUNNING AWAY! Good luck catching me now!",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: Some(ColorF::rgb(239, 68, 68)),
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(4)),
                    is_break: false,
                });
            }
            2 => {
                // tiny
                self.temp_scale = Some(0.5);
                let (nw, nh) = compute_main_window_size(0.5, self.dpi_scale);
                self.win_w = nw;
                self.win_h = nh;
                self.punish_end = Some(now + Duration::from_secs(6));
                self.set_mood(CompanionMood::Smug, 6000);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Возмездие!", "Payback!").to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        "Раз ты такой грозный — стану микроскопическим! Попади-ка теперь, снайпер!",
                        "Think you're tough? Shrinking to micro-size — try clicking me now, sniper!",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: None,
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(5)),
                    is_break: false,
                });
            }
            3 => {
                // bsod
                self.glitch_until = Some(now + Duration::from_secs(5));
                self.set_mood(CompanionMood::Glitch, 5000);
                self.show_bubble(BubbleState {
                    badge: ":( BSOD".to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        ":( PIXEL_PAL_CRASHED • Код: CRITICAL_POKE_SPAM. Перезагрузка терпения...",
                        ":( PIXEL_PAL_CRASHED • Stop code: CRITICAL_POKE_SPAM. Rebooting patience...",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: Some(ColorF::rgb(59, 130, 246)),
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(5)),
                    is_break: false,
                });
            }
            4 => {
                // strike
                self.strike_until = Some(now + Duration::from_secs(10));
                self.set_mood(CompanionMood::Bored, 10_000);
                self.bubble = Some(BubbleState {
                    badge: i18n::tr(lang, "Возмездие!", "Payback!").to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        "ЗАБАСТОВКА! Я обиделся и 10 секунд с тобой не разговариваю.",
                        "ON STRIKE! I'm sulking and ignoring you for 10 seconds.",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: None,
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(5)),
                    is_break: false,
                });
            }
            _ => {
                // meltdown
                self.glitch_until = Some(now + Duration::from_secs(4));
                self.set_mood(CompanionMood::Angry, 4500);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Возмездие!", "Payback!").to_string(),
                    title: String::new(),
                    text: i18n::tr(
                        lang,
                        "ПЕРЕГРУЗКА ТЕРПЕНИЯ!! ⚡💢 Запускаю пиксельный бунт!! Ладно, живи...",
                        "PATIENCE OVERLOAD!! ⚡💢 Activating pixel meltdown!! Okay, okay, you live...",
                    )
                    .to_string(),
                    color_swatch: None,
                    accent_border: Some(ColorF::rgb(239, 68, 68)),
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(5)),
                    is_break: false,
                });
            }
        }
        self.needs_redraw = true;
    }

    pub fn on_pet_mouse_move(&mut self, lx: f32, ly: f32) {
        if self.dragging || self.sleeping {
            return;
        }
        if let Some((px, py)) = self.last_rub_pos {
            let d = (lx - px).hypot(ly - py);
            if d < 80.0 {
                self.rub_distance += d;
            }
        }
        self.last_rub_pos = Some((lx, ly));
        if self.rub_distance > 190.0 {
            self.rub_distance = 0.0;
            self.petting_level = (self.petting_level + 0.45).min(1.0);
            let was_angry = self.mood == CompanionMood::Angry || self.strike_until.is_some();
            self.strike_until = None;
            self.set_mood(CompanionMood::Heart, 3200);
            let now = Instant::now();
            if now.duration_since(self.last_pet_bubble) >= Duration::from_secs(8) && self.bubble.is_none() {
                self.last_pet_bubble = now;
                let lang = self.lang();
                let text = if was_angry {
                    i18n::pick_lang(lang, i18n::FORGIVE_RU, i18n::FORGIVE_EN)
                } else {
                    i18n::pick_lang(lang, i18n::PET_RU, i18n::PET_EN)
                };
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Мурр", "Purr").to_string(),
                    title: String::new(),
                    text: text.to_string(),
                    color_swatch: None,
                    accent_border: Some(ColorF::rgb(255, 92, 147)),
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(4)),
                    is_break: false,
                });
            }
            self.needs_redraw = true;
        }
    }

    pub fn handle_hit_action(&mut self, action: HitAction) {
        let now = Instant::now();
        let lang = self.lang();
        match action {
            HitAction::BubbleClose => self.clear_bubble(),
            HitAction::BubbleCopy => {
                if let Some(ref b) = self.bubble {
                    if let Some(ref txt) = b.copyable_text {
                        let _ = crate::watcher::set_clipboard_text(txt);
                    }
                }
            }
            HitAction::BubbleBodyClick => {
                if let Some(b) = self.bubble.clone() {
                    if let Some((pid, app)) = b.click_notif {
                        let _ = crate::win_monitor::activate_notification_app(&pid, &app);
                        self.clear_bubble();
                    } else if let Some(tab) = b.click_open_settings_tab {
                        self.bus.send(AppEvent::OpenSettings(Some(tab)));
                        self.clear_bubble();
                    } else if let Some(htab) = b.click_open_hub_tab {
                        self.clear_bubble();
                        self.hub_tab = htab;
                        self.hub_open = true;
                        self.hub_scroll = 0.0;
                    }
                }
            }
            HitAction::BubbleAction(id) => match id.as_str() {
                "break_done" => {
                    self.active_work_sec = 0;
                    self.break_reminded = false;
                    self.break_escalated = false;
                    self.break_reminded_at = None;
                    self.snooze_until = None;
                    self.daily_stats.record_break();
                    self.achievements.stats.breaks_taken += 1;
                    self.check_achievements();
                    self.set_mood(CompanionMood::Happy, 3500);
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "О, вернулся", "Welcome back").to_string(),
                        title: String::new(),
                        text: i18n::pick_lang(lang, i18n::RETURN_RU, i18n::RETURN_EN).to_string(),
                        color_swatch: None,
                        accent_border: None,
                        actions: Vec::new(),
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: None,
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(4)),
                        is_break: false,
                    });
                }
                "break_snooze" => {
                    self.break_reminded = false;
                    self.break_escalated = false;
                    self.break_reminded_at = None;
                    self.snooze_until = Some(now + Duration::from_secs(10 * 60));
                    self.set_mood(CompanionMood::Smug, 3000);
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "+10 мин", "+10 min").to_string(),
                        title: String::new(),
                        text: i18n::pick_lang(lang, i18n::SNOOZE_RU, i18n::SNOOZE_EN).to_string(),
                        color_swatch: None,
                        accent_border: None,
                        actions: Vec::new(),
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: None,
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(4)),
                        is_break: false,
                    });
                }
                "drop_skin_save" => {
                    if let Some((sid, raw)) = self.pending_drop_skin.take() {
                        if let Ok(saved_id) = storage::save_custom_skin(&sid, &raw) {
                            self.settings.active_skin_id = saved_id;
                            let _ = storage::save_settings(&self.settings);
                            self.reload_skin();
                            self.bus.send(AppEvent::SkinsUpdated);
                        }
                    }
                    self.clear_bubble();
                }
                "drop_skin_cancel" => {
                    self.clear_bubble();
                }
                "drop_trash_confirm" => {
                    let files = std::mem::take(&mut self.pending_trash_files);
                    let first_name = files
                        .first()
                        .and_then(|p| p.file_name())
                        .and_then(|s| s.to_str())
                        .unwrap_or("file")
                        .to_string();
                    if let Ok(count) = crate::win_monitor::move_files_to_recycle_bin(&files) {
                        self.achievements.stats.drops_eaten += count as u64;
                        self.check_achievements();
                        self.set_mood(CompanionMood::Happy, 3500);
                        let text = if count == 1 {
                            match lang {
                                Lang::Ru => format!("Съел «{first_name}» и отправил в Корзину."),
                                Lang::En => format!("Ate \"{first_name}\" and tossed it into Recycle Bin."),
                            }
                        } else {
                            match lang {
                                Lang::Ru => format!("Съел {count} файл(ов) и отправил в Корзину."),
                                Lang::En => format!("Ate {count} files and tossed them into Recycle Bin."),
                            }
                        };
                        self.show_bubble(BubbleState {
                            badge: i18n::tr(lang, "Ням!", "Nom!").to_string(),
                            title: String::new(),
                            text,
                            color_swatch: None,
                            accent_border: None,
                            actions: Vec::new(),
                            copyable_text: None,
                            click_notif: None,
                            click_open_settings_tab: None,
                            click_open_hub_tab: None,
                            expires_at: Some(now + Duration::from_secs(4)),
                            is_break: false,
                        });
                    } else {
                        self.clear_bubble();
                    }
                }
                "drop_trash_cancel" => self.clear_bubble(),
                "update_now" => {
                    if let Some(info) = self.pending_update.clone() {
                        if let Some(url) = info.download_url {
                            let bus = self.bus.clone();
                            std::thread::spawn(move || {
                                let _ = crate::updater::install_update(&bus, url);
                            });
                        }
                    }
                    self.clear_bubble();
                }
                "update_later" => self.clear_bubble(),
                _ => self.clear_bubble(),
            },
            HitAction::HubTab(tab) => {
                self.hub_tab = tab;
                self.hub_scroll = 0.0;
                self.needs_redraw = true;
            }
            HitAction::HubClear => {
                match self.hub_tab {
                    HubTab::Notifs => self.notif_history.clear(),
                    HubTab::Clip => self.clip_history.clear(),
                    _ => {}
                }
                self.needs_redraw = true;
            }
            HitAction::HubSettings => {
                self.hub_open = false;
                self.bus.send(AppEvent::OpenSettings(None));
                self.needs_redraw = true;
            }
            HitAction::HubClose => {
                self.hub_open = false;
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
            }
            HitAction::HubNotifClick(idx) => {
                if let Some(item) = self.notif_history.get(idx) {
                    let _ = crate::win_monitor::activate_notification_app(&item.primary_id, &item.app_name);
                    self.hub_open = false;
                    self.needs_redraw = true;
                }
            }
            HitAction::HubClipClick(idx) => {
                if let Some(txt) = self.clip_history.get(idx) {
                    let _ = crate::watcher::set_clipboard_text(txt);
                    self.hub_open = false;
                    self.show_bubble(BubbleState {
                        badge: i18n::tr(lang, "Буфер", "Clipboard").to_string(),
                        title: String::new(),
                        text: i18n::tr(lang, "Скопировано в буфер!", "Copied back to clipboard!").to_string(),
                        color_swatch: None,
                        accent_border: None,
                        actions: Vec::new(),
                        copyable_text: None,
                        click_notif: None,
                        click_open_settings_tab: None,
                        click_open_hub_tab: None,
                        expires_at: Some(now + Duration::from_secs(2)),
                        is_break: false,
                    });
                }
            }
            HitAction::MiniPlayerPrev => {
                let _ = crate::activity::control_media("prev");
            }
            HitAction::MiniPlayerPlayPause => {
                let _ = crate::activity::control_media("play_pause");
            }
            HitAction::MiniPlayerNext => {
                let _ = crate::activity::control_media("next");
            }
            HitAction::PetBody => {}
        }
    }

    /// Renders the complete `main` companion window (pet + bubble OR Pixel Hub + mini-player)
    /// into `surf` and populates `self.hit_zones`.
    pub fn render_main(&mut self, ctx: &D2dContext, surf: &mut LayeredSurface) {
        self.hit_zones.clear();
        let sc = self.effective_scale() as f32 * self.dpi_scale;
        let w = surf.width as f32;
        let h = surf.height as f32;
        let now = Instant::now();
        let vfx_time = now.duration_since(self.start_time).as_secs_f32();
        let glitch = if self.glitch_until.map(|u| now < u).unwrap_or(false) {
            0.85
        } else {
            0.0
        };
        let scene_p = if self.idle_scene != IdleSceneKind::None && self.scene_dur.as_secs_f32() > 0.0
        {
            (now.duration_since(self.scene_start).as_secs_f32() / self.scene_dur.as_secs_f32())
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        let render_state = RenderState {
            mood: self.mood,
            blink_stage: self.blink_stage,
            talk_phase: self.talk_phase,
            gaze_x: self.gaze_x,
            gaze_y: self.gaze_y,
            bob_y: self.bob_y,
            shake_x: self.shake_x,
            walk_x: self.walk_x,
            pupil_size: if self.mood == CompanionMood::Surprised || self.mood == CompanionMood::Excited {
                "L"
            } else if self.mood == CompanionMood::Focus || self.mood == CompanionMood::Suspicious {
                "S"
            } else {
                "M"
            },
            body_frame: if self.sleeping {
                "sleep"
            } else if self.mood == CompanionMood::Angry {
                "angry"
            } else if self.mood == CompanionMood::Happy || self.mood == CompanionMood::Excited {
                "happy"
            } else if ((vfx_time * 1.6) as i32) % 2 == 0 {
                "base"
            } else {
                "idle2"
            },
            idle_scene: self.idle_scene,
            scene_progress: scene_p,
            butterfly_pos: self.butterfly_pos,
            stroll_dir: self.walk_dir,
            blush_alpha: if self.petting_level > 0.1 {
                self.petting_level
            } else if self.mood == CompanionMood::Heart {
                0.8
            } else {
                0.0
            },
            glitch_intensity: glitch,
            petting_level: self.petting_level,
            vfx_time,
            show_shadow: true,
            show_pillow: self.sleeping,
            docked_floor: self.settings.dock_to_taskbar && !self.dragging && !self.flying && !self.gravity_dropping,
            prefer_left: self.prefer_left,
            activity: self.activity.activity.clone(),
            is_typing: self.activity.is_typing,
            is_music: self.activity.is_music,
            is_watching: self.activity.is_watching,
            is_cleaning: self.activity.is_cleaning,
            is_in_call: self.activity.is_in_call,
            eating_cursor: self.eating_cursor_until.map(|u| now < u).unwrap_or(false),
            fly_vel: if self.flying {
                Some([(self.fly_vx / 28.0).clamp(-1.0, 1.0), (self.fly_vy / 28.0).clamp(-1.0, 1.0)])
            } else {
                None
            },
            is_watching_task: self.watcher_status.active,
            anim_frame: self.anim_frame,
            show_headphones: self.activity.is_music,
            audio_bands: self.audio_bands,
            equipped_accessory: self.achievements.equipped_accessory.clone(),
        };

        render_skin(&mut self.skin_stage, &self.compiled_skin, &render_state);
        self.skin_stage.to_pbgra32(&mut self.pbgra_buf);

        // Compute pet stage placement at bottom-center of main window
        let pet_w = (PET_BASE_W * sc).round();
        let pet_h = (PET_BASE_H * sc).round();
        let px_scale = (pet_w / STAGE_W as f32).min(pet_h / STAGE_H as f32).max(1.0);
        let draw_w = (STAGE_W as f32 * px_scale).round();
        let draw_h = (STAGE_H as f32 * px_scale).round();
        let pet_x = ((w - draw_w) * 0.5).round();
        let pet_y = (h - pet_h + (pet_h - draw_h) * 0.5).round();

        let head_top_v = self.compiled_skin.head_top_virtual_y(
            self.achievements.equipped_accessory.as_deref(),
            self.activity.is_music,
        ) as f32;
        let head_top_px = (pet_y + head_top_v * px_scale).round();

        surf.begin_draw();

        // 1. Draw pet sprite
        surf.draw_pbgra_nearest(
            STAGE_W as u32,
            STAGE_H as u32,
            &self.pbgra_buf,
            pet_x,
            pet_y,
            draw_w,
            draw_h,
            1.0,
        );

        // Pet hit box (tight around actual sprite body)
        let body_l = pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_left as f32 - 8.0) * px_scale;
        let body_r = pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_right as f32 + 8.0) * px_scale;
        let body_t = (head_top_px - 8.0).max(0.0);
        let body_b = (pet_y + draw_h).min(h);
        self.hit_zones.push(HitZone {
            rect: UiRect {
                x: body_l.max(0.0),
                y: body_t,
                w: (body_r - body_l).max(40.0),
                h: (body_b - body_t).max(40.0),
            },
            action: HitAction::PetBody,
        });

        // Exact companion.css pixel-art palette (#101624 bg, #38bdf8 cyan border, #070b13 outline)
        let card_bg = ColorF::rgb(16, 22, 36);
        let card_border = ColorF::rgb(56, 189, 248);
        let card_shadow = ColorF::rgba(0, 0, 0, 148);
        let text_primary = ColorF::rgb(241, 245, 249);
        let text_muted = ColorF::rgb(148, 163, 184);
        let accent = ColorF::rgb(125, 211, 252);

        // 2. Draw either Pixel Hub OR Speech Bubble above head
        if self.hub_open {
            self.draw_pixel_hub(
                ctx,
                surf,
                w,
                head_top_px,
                true,
                card_bg,
                card_border,
                card_shadow,
                text_primary,
                text_muted,
                accent,
            );
        } else if let Some(b) = self.bubble.clone() {
            self.draw_speech_bubble(
                ctx,
                surf,
                &b,
                w,
                head_top_px,
                true,
                card_bg,
                b.accent_border.unwrap_or(card_border),
                card_shadow,
                text_primary,
                text_muted,
                accent,
            );
        } else if (self.hovered_pet || self.hovered_ui)
            && self.settings.mini_player_enabled
            && self.activity.has_media_session
            && !self.dragging
        {
            // Hover Mini-Player sits right above pet head just like companion.css
            self.draw_mini_player(
                ctx,
                surf,
                w,
                head_top_px,
                true,
                card_bg,
                card_border,
                card_shadow,
                text_primary,
                accent,
            );
        }

        self.needs_redraw = false;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_speech_bubble(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        b: &BubbleState,
        win_w: f32,
        head_top_px: f32,
        dark: bool,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
        text_muted: ColorF,
        accent: ColorF,
    ) {
        let d = self.dpi_scale;
        let font_sz = (self.settings.bubble_font_size as f32) * 0.94 * d;
        let badge_sz = (self.settings.bubble_font_size as f32) * 0.80 * d;
        let pad_x = 11.0 * d;
        let pad_y = 9.0 * d;
        let card_w = (win_w - 20.0 * d).clamp(190.0 * d, 276.0 * d);
        let inner_w = card_w - pad_x * 2.0;

        let Ok(fmt_badge) = ctx.make_text_format("Consolas", badge_sz, true, false, TextAlign::Left, true, false) else {
            return;
        };
        let Ok(fmt_title) = ctx.make_text_format("Consolas", font_sz, true, false, TextAlign::Left, false, true) else {
            return;
        };
        let Ok(fmt_body) = ctx.make_text_format("Consolas", font_sz, false, true, TextAlign::Left, false, true) else {
            return;
        };
        let Ok(fmt_btn) = ctx.make_text_format("Consolas", (self.settings.bubble_font_size as f32) * 0.86 * d, true, false, TextAlign::Center, true, false) else {
            return;
        };

        let header_h = 24.0 * d;
        let title_h = if b.title.is_empty() {
            0.0
        } else {
            ctx.measure_text(&b.title, &fmt_title, inner_w, 56.0 * d).1 + 4.0 * d
        };
        let swatch_w = if b.color_swatch.is_some() { 28.0 * d } else { 0.0 };
        let body_h = ctx
            .measure_text(&b.text, &fmt_body, (inner_w - swatch_w).max(60.0), 140.0 * d)
            .1
            .max(16.0 * d);
        let actions_h = if b.actions.is_empty() { 0.0 } else { 32.0 * d };

        let card_h = (pad_y + header_h + 4.0 * d + title_h + body_h + actions_h + pad_y)
            .min((head_top_px - 16.0 * d).max(64.0 * d));
        let card_x = ((win_w - card_w) * 0.5).round();
        let card_y = (head_top_px - card_h - 10.0 * d).max(6.0).round();

        surf.draw_pixel_card(card_x, card_y, card_w, card_h, bg, border, shadow, Some(win_w * 0.5), false);

        // Header: boxed pixel badge + square pixel icon buttons (copy & close)
        let mut cy = card_y + pad_y;
        let badge_w = (ctx.measure_text(&b.badge, &fmt_badge, inner_w - 56.0 * d, 20.0 * d).0 + 14.0 * d)
            .clamp(36.0 * d, inner_w - 54.0 * d);
        let badge_h = 20.0 * d;
        surf.fill_rect(card_x + pad_x, cy, badge_w, badge_h, ColorF::rgb(23, 37, 61));
        surf.stroke_rect(card_x + pad_x, cy, badge_w, badge_h, 2.0, ColorF::rgba(56, 189, 248, 128));
        surf.draw_text(&b.badge, &fmt_badge, card_x + pad_x + 6.0 * d, cy, badge_w - 10.0 * d, badge_h, accent);

        let btn_sz = 20.0 * d;
        let icon_bg = ColorF::rgb(30, 41, 59);
        let icon_border = ColorF::rgb(51, 65, 85);
        let close_rect = UiRect {
            x: card_x + card_w - pad_x - btn_sz,
            y: cy,
            w: btn_sz,
            h: btn_sz,
        };
        surf.fill_rect(close_rect.x, close_rect.y, close_rect.w, close_rect.h, icon_bg);
        surf.stroke_rect(close_rect.x, close_rect.y, close_rect.w, close_rect.h, 2.0, icon_border);
        surf.draw_text("✕", &fmt_btn, close_rect.x, close_rect.y, close_rect.w, close_rect.h, text_muted);
        self.hit_zones.push(HitZone {
            rect: close_rect,
            action: HitAction::BubbleClose,
        });

        if b.copyable_text.is_some() {
            let copy_rect = UiRect {
                x: close_rect.x - btn_sz - 5.0 * d,
                y: close_rect.y,
                w: btn_sz,
                h: btn_sz,
            };
            surf.fill_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, icon_bg);
            surf.stroke_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, 2.0, icon_border);
            // Crisp minimal pixel copy icon (two overlapping squares)
            let ix = copy_rect.x + 5.0 * d;
            let iy = copy_rect.y + 5.0 * d;
            surf.stroke_rect(ix + 3.0 * d, iy, 7.0 * d, 7.0 * d, 1.5, text_muted);
            surf.fill_rect(ix, iy + 3.0 * d, 7.0 * d, 7.0 * d, icon_bg);
            surf.stroke_rect(ix, iy + 3.0 * d, 7.0 * d, 7.0 * d, 1.5, text_muted);
            self.hit_zones.push(HitZone {
                rect: copy_rect,
                action: HitAction::BubbleCopy,
            });
        }

        cy += header_h + 2.0 * d;

        // Clickable body zone (for notification focus / achievements / stats)
        if b.click_notif.is_some() || b.click_open_settings_tab.is_some() || b.click_open_hub_tab.is_some() {
            self.hit_zones.push(HitZone {
                rect: UiRect {
                    x: card_x + pad_x,
                    y: cy,
                    w: inner_w,
                    h: (title_h + body_h).max(20.0),
                },
                action: HitAction::BubbleBodyClick,
            });
        }

        if !b.title.is_empty() {
            surf.draw_text(&b.title, &fmt_title, card_x + pad_x, cy, inner_w, title_h, text_primary);
            cy += title_h;
        }

        if let Some(ref hex) = b.color_swatch {
            if let Some(sw) = ColorF::from_hex(hex) {
                surf.fill_rect(card_x + pad_x, cy + 1.0 * d, 20.0 * d, 20.0 * d, sw);
                surf.stroke_rect(card_x + pad_x, cy + 1.0 * d, 20.0 * d, 20.0 * d, 2.0, ColorF::rgb(241, 245, 249));
            }
        }
        surf.draw_text(
            &b.text,
            &fmt_body,
            card_x + pad_x + swatch_w,
            cy,
            (inner_w - swatch_w).max(40.0),
            body_h + 4.0,
            text_primary,
        );
        cy += body_h + 8.0 * d;

        // Action buttons row (.btn-primary #38bdf8 / .btn-ghost #1e293b)
        if !b.actions.is_empty() {
            let gap = 7.0 * d;
            let count = b.actions.len() as f32;
            let bw = (inner_w - gap * (count - 1.0)) / count;
            let bh = 26.0 * d;
            for (i, act) in b.actions.iter().enumerate() {
                let bx = card_x + pad_x + (i as f32) * (bw + gap);
                if act.primary {
                    surf.fill_rect(bx, cy, bw, bh, ColorF::rgb(56, 189, 248));
                    surf.fill_rect(bx + 2.0, cy + bh - 4.0, (bw - 4.0).max(0.0), 2.0, ColorF::rgb(2, 132, 199));
                    surf.stroke_rect(bx, cy, bw, bh, 2.0, ColorF::rgb(186, 230, 253));
                    surf.draw_text(&act.label, &fmt_btn, bx, cy, bw, bh, ColorF::rgb(7, 16, 31));
                } else {
                    surf.fill_rect(bx, cy, bw, bh, ColorF::rgb(30, 41, 59));
                    surf.stroke_rect(bx, cy, bw, bh, 2.0, ColorF::rgb(51, 65, 85));
                    surf.draw_text(&act.label, &fmt_btn, bx, cy, bw, bh, text_primary);
                }
                self.hit_zones.push(HitZone {
                    rect: UiRect { x: bx, y: cy, w: bw, h: bh },
                    action: HitAction::BubbleAction(act.id.clone()),
                });
            }
        }
        let _ = dark;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_hub(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        win_w: f32,
        head_top_px: f32,
        dark: bool,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
        text_muted: ColorF,
        accent: ColorF,
    ) {
        let d = self.dpi_scale;
        let lang = self.lang();
        let card_w = (win_w - 10.0 * d).clamp(240.0 * d, 326.0 * d);
        let card_h = (head_top_px - 16.0 * d).clamp(165.0 * d, 255.0 * d);
        let card_x = ((win_w - card_w) * 0.5).round();
        let card_y = (head_top_px - card_h - 10.0 * d).max(4.0).round();
        let pad = 8.0 * d;

        surf.draw_pixel_card(card_x, card_y, card_w, card_h, bg, border, shadow, Some(win_w * 0.5), false);

        let Ok(fmt_tab) = ctx.make_text_format("Segoe UI", 10.5 * d, true, false, TextAlign::Center, true, false) else {
            return;
        };
        let Ok(fmt_item) = ctx.make_text_format("Segoe UI", 11.0 * d, false, false, TextAlign::Left, false, true) else {
            return;
        };
        let Ok(fmt_bold) = ctx.make_text_format("Segoe UI", 11.0 * d, true, false, TextAlign::Left, false, false) else {
            return;
        };

        // Tab bar (4 tabs + close)
        let tabs = [
            (HubTab::Notifs, i18n::tr(lang, "Уведы", "Alerts")),
            (HubTab::Clip, i18n::tr(lang, "Буфер", "Clip")),
            (HubTab::Stats, i18n::tr(lang, "Статы", "Stats")),
            (HubTab::Typing, i18n::tr(lang, "Печать", "Typing")),
        ];
        let close_w = 20.0 * d;
        let tab_h = 22.0 * d;
        let tab_w = (card_w - pad * 2.0 - close_w - 4.0 * d) / 4.0;
        let ty = card_y + pad;

        for (i, &(tab, label)) in tabs.iter().enumerate() {
            let tx = card_x + pad + (i as f32) * tab_w;
            let active = self.hub_tab == tab;
            let tbg = if active {
                ColorF::rgb(14, 165, 233)
            } else if dark {
                ColorF::rgb(26, 36, 54)
            } else {
                ColorF::rgb(226, 232, 240)
            };
            let tfg = if active { ColorF::rgb(255, 255, 255) } else { text_muted };
            surf.fill_rect(tx, ty, tab_w - 2.0 * d, tab_h, tbg);
            surf.draw_text(label, &fmt_tab, tx, ty, tab_w - 2.0 * d, tab_h, tfg);
            self.hit_zones.push(HitZone {
                rect: UiRect { x: tx, y: ty, w: tab_w - 2.0 * d, h: tab_h },
                action: HitAction::HubTab(tab),
            });
        }

        let close_r = UiRect {
            x: card_x + card_w - pad - close_w,
            y: ty,
            w: close_w,
            h: tab_h,
        };
        surf.draw_text("✕", &fmt_tab, close_r.x, close_r.y, close_r.w, close_r.h, text_muted);
        self.hit_zones.push(HitZone {
            rect: close_r,
            action: HitAction::HubClose,
        });

        // Content area
        let content_y = ty + tab_h + 6.0 * d;
        let footer_h = 24.0 * d;
        let content_h = (card_h - (content_y - card_y) - footer_h - pad).max(40.0);
        let inner_w = card_w - pad * 2.0;

        match self.hub_tab {
            HubTab::Notifs => {
                if self.notif_history.is_empty() {
                    surf.draw_text(
                        i18n::tr(lang, "Пока тихо — уведомлений не было.", "All quiet — no notifications yet."),
                        &fmt_item,
                        card_x + pad,
                        content_y + 12.0 * d,
                        inner_w,
                        content_h,
                        text_muted,
                    );
                } else {
                    let row_h = 34.0 * d;
                    let start = (self.hub_scroll as usize).min(self.notif_history.len().saturating_sub(1));
                    let max_rows = (content_h / row_h).floor().max(1.0) as usize;
                    for (slot, idx) in (start..(start + max_rows).min(self.notif_history.len())).enumerate() {
                        let item = &self.notif_history[idx];
                        let ry = content_y + (slot as f32) * row_h;
                        let rbg = if dark { ColorF::rgba(30, 41, 59, 170) } else { ColorF::rgba(226, 232, 240, 170) };
                        surf.fill_rect(card_x + pad, ry, inner_w, row_h - 3.0 * d, rbg);
                        let hdr = format!("{}  {}", item.app_name, item.time_str);
                        surf.draw_text(&hdr, &fmt_bold, card_x + pad + 4.0 * d, ry + 2.0 * d, inner_w - 8.0 * d, 14.0 * d, accent);
                        let line = if item.title.is_empty() {
                            item.body.clone()
                        } else if item.body.is_empty() {
                            item.title.clone()
                        } else {
                            format!("{}: {}", item.title, item.body)
                        };
                        surf.draw_text(&line, &fmt_item, card_x + pad + 4.0 * d, ry + 16.0 * d, inner_w - 8.0 * d, 15.0 * d, text_primary);
                        self.hit_zones.push(HitZone {
                            rect: UiRect { x: card_x + pad, y: ry, w: inner_w, h: row_h - 3.0 * d },
                            action: HitAction::HubNotifClick(idx),
                        });
                    }
                }
            }
            HubTab::Clip => {
                if self.clip_history.is_empty() {
                    surf.draw_text(
                        i18n::tr(lang, "История буфера пуста — скопируй что-нибудь!", "Clipboard history is empty!"),
                        &fmt_item,
                        card_x + pad,
                        content_y + 12.0 * d,
                        inner_w,
                        content_h,
                        text_muted,
                    );
                } else {
                    let row_h = 26.0 * d;
                    let start = (self.hub_scroll as usize).min(self.clip_history.len().saturating_sub(1));
                    let max_rows = (content_h / row_h).floor().max(1.0) as usize;
                    for (slot, idx) in (start..(start + max_rows).min(self.clip_history.len())).enumerate() {
                        let txt = &self.clip_history[idx];
                        let ry = content_y + (slot as f32) * row_h;
                        let rbg = if dark { ColorF::rgba(30, 41, 59, 170) } else { ColorF::rgba(226, 232, 240, 170) };
                        surf.fill_rect(card_x + pad, ry, inner_w, row_h - 3.0 * d, rbg);
                        let preview: String = txt.replace(['\r', '\n'], " ").chars().take(48).collect();
                        surf.draw_text(&preview, &fmt_item, card_x + pad + 5.0 * d, ry + 4.0 * d, inner_w - 10.0 * d, 18.0 * d, text_primary);
                        self.hit_zones.push(HitZone {
                            rect: UiRect { x: card_x + pad, y: ry, w: inner_w, h: row_h - 3.0 * d },
                            action: HitAction::HubClipClick(idx),
                        });
                    }
                }
            }
            HubTab::Stats => {
                let t = &self.daily_stats.data.today;
                let work = format_duration(t.work_sec, lang.as_str());
                let rest = format_duration(t.rest_sec, lang.as_str());
                let lines = [
                    format!("{}: {work}", i18n::tr(lang, "Работа сегодня", "Work today")),
                    format!("{}: {rest}", i18n::tr(lang, "Отдых сегодня", "Rest today")),
                    format!("{}: {}", i18n::tr(lang, "Перерывов", "Breaks"), t.breaks),
                ];
                for (i, line) in lines.iter().enumerate() {
                    surf.draw_text(
                        line,
                        &fmt_bold,
                        card_x + pad + 2.0 * d,
                        content_y + (i as f32) * 18.0 * d,
                        inner_w,
                        18.0 * d,
                        if i == 0 { accent } else { text_primary },
                    );
                }
                let mut hy = content_y + 60.0 * d;
                for day in self.daily_stats.data.history.iter().take(4) {
                    if hy + 15.0 * d > content_y + content_h {
                        break;
                    }
                    let row = format!(
                        "{}  {} / {}",
                        day.date,
                        format_duration(day.work_sec, lang.as_str()),
                        format_duration(day.rest_sec, lang.as_str())
                    );
                    surf.draw_text(&row, &fmt_item, card_x + pad + 2.0 * d, hy, inner_w, 15.0 * d, text_muted);
                    hy += 15.0 * d;
                }
            }
            HubTab::Typing => {
                let t = &self.daily_stats.data.today;
                let unit = i18n::tr(lang, "зн/мин", "CPM");
                let avg = avg_cpm(t);
                let lines = [
                    format!("{}: {avg} {unit}", i18n::tr(lang, "Средняя сегодня", "Today avg")),
                    format!("{}: {} {unit}", i18n::tr(lang, "Лучшая сегодня", "Today best"), t.best_cpm),
                    format!("{}: {}", i18n::tr(lang, "Сессий", "Sessions"), t.typing_sessions),
                ];
                for (i, line) in lines.iter().enumerate() {
                    surf.draw_text(
                        line,
                        &fmt_bold,
                        card_x + pad + 2.0 * d,
                        content_y + (i as f32) * 18.0 * d,
                        inner_w,
                        18.0 * d,
                        if i == 0 { accent } else { text_primary },
                    );
                }
                let mut hy = content_y + 60.0 * d;
                for (i, rec) in self.daily_stats.data.top_typing.iter().take(4).enumerate() {
                    if hy + 15.0 * d > content_y + content_h {
                        break;
                    }
                    let row = format!("#{}  {} {unit} ({} keys)", i + 1, rec.cpm, rec.keys);
                    surf.draw_text(&row, &fmt_item, card_x + pad + 2.0 * d, hy, inner_w, 15.0 * d, text_muted);
                    hy += 15.0 * d;
                }
            }
        }

        // Footer: Settings + Clear buttons
        let fy = card_y + card_h - footer_h - pad * 0.6;
        let btn_h = 20.0 * d;
        let set_w = 100.0 * d;
        let set_bg = if dark { ColorF::rgb(30, 41, 59) } else { ColorF::rgb(226, 232, 240) };
        surf.fill_rect(card_x + pad, fy, set_w, btn_h, set_bg);
        surf.stroke_rect(card_x + pad, fy, set_w, btn_h, 1.0, border);
        surf.draw_text(
            i18n::tr(lang, "⚙ Настройки", "⚙ Settings"),
            &fmt_tab,
            card_x + pad,
            fy,
            set_w,
            btn_h,
            text_primary,
        );
        self.hit_zones.push(HitZone {
            rect: UiRect { x: card_x + pad, y: fy, w: set_w, h: btn_h },
            action: HitAction::HubSettings,
        });

        if matches!(self.hub_tab, HubTab::Notifs | HubTab::Clip) {
            let clr_w = 82.0 * d;
            let clr_x = card_x + card_w - pad - clr_w;
            surf.fill_rect(clr_x, fy, clr_w, btn_h, set_bg);
            surf.stroke_rect(clr_x, fy, clr_w, btn_h, 1.0, border);
            surf.draw_text(
                i18n::tr(lang, "Очистить", "Clear"),
                &fmt_tab,
                clr_x,
                fy,
                clr_w,
                btn_h,
                text_muted,
            );
            self.hit_zones.push(HitZone {
                rect: UiRect { x: clr_x, y: fy, w: clr_w, h: btn_h },
                action: HitAction::HubClear,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_mini_player(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        win_w: f32,
        head_top_px: f32,
        _dark: bool,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
        _accent: ColorF,
    ) {
        let d = self.dpi_scale;
        let mp_w = (224.0 * d).min(win_w - 18.0);
        let mp_h = 64.0 * d;
        let mp_x = ((win_w - mp_w) * 0.5).round();
        let mp_y = (head_top_px - mp_h - 10.0 * d).max(6.0).round();

        surf.draw_pixel_card(mp_x, mp_y, mp_w, mp_h, bg, border, shadow, Some(win_w * 0.5), false);

        let Ok(fmt_title) = ctx.make_text_format("Consolas", 11.5 * d, true, false, TextAlign::Left, false, false) else {
            return;
        };
        let Ok(fmt_btn) = ctx.make_text_format("Segoe UI", 12.5 * d, true, false, TextAlign::Center, true, false) else {
            return;
        };

        let title = if self.activity.media_artist.is_empty() {
            self.activity.media_title.clone()
        } else {
            format!("{} — {}", self.activity.media_artist, self.activity.media_title)
        };
        let title = if title.is_empty() { "Media".to_string() } else { title };
        surf.draw_text("♪", &fmt_title, mp_x + 10.0 * d, mp_y + 8.0 * d, 14.0 * d, 16.0 * d, ColorF::rgb(56, 189, 248));
        surf.draw_text(&title, &fmt_title, mp_x + 24.0 * d, mp_y + 8.0 * d, mp_w - 34.0 * d, 16.0 * d, text_primary);

        let by = mp_y + 28.0 * d;
        let bh = 27.0 * d;
        let gap = 7.0 * d;
        let inner = mp_w - 20.0 * d;
        let side_w = (inner - gap * 2.0) * 0.29;
        let main_w = (inner - gap * 2.0) - side_w * 2.0;
        let play_icon = if self.activity.media_playing { "❚❚" } else { "▶" };
        let specs = [
            (mp_x + 10.0 * d, side_w, "⏮", false, HitAction::MiniPlayerPrev),
            (mp_x + 10.0 * d + side_w + gap, main_w, play_icon, true, HitAction::MiniPlayerPlayPause),
            (mp_x + 10.0 * d + side_w + main_w + gap * 2.0, side_w, "⏭", false, HitAction::MiniPlayerNext),
        ];
        for (bx, bw, lbl, is_main, act) in specs {
            if is_main {
                surf.fill_rect(bx, by, bw, bh, ColorF::rgb(56, 189, 248));
                surf.fill_rect(bx + 2.0, by + bh - 4.0, (bw - 4.0).max(0.0), 2.0, ColorF::rgb(2, 132, 199));
                surf.stroke_rect(bx, by, bw, bh, 2.0, ColorF::rgb(186, 230, 253));
                surf.draw_text(lbl, &fmt_btn, bx, by, bw, bh, ColorF::rgb(7, 16, 31));
            } else {
                surf.fill_rect(bx, by, bw, bh, ColorF::rgb(30, 41, 59));
                surf.stroke_rect(bx, by, bw, bh, 2.0, ColorF::rgb(51, 65, 85));
                surf.draw_text(lbl, &fmt_btn, bx, by, bw, bh, text_primary);
            }
            self.hit_zones.push(HitZone {
                rect: UiRect { x: bx, y: by, w: bw, h: bh },
                action: act,
            });
        }
    }

    /// Computes and renders the click-through PC Monitor HUD into `surf`.
    /// Returns the rendered surface size `(w, h)` in physical pixels.
    pub fn render_hud(
        &self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        below_pet: bool,
    ) -> Result<(i32, i32), String> {
        let d = self.dpi_scale;
        let lang = self.lang();
        let rows = build_hud_rows(
            self.last_sys_metrics.as_ref(),
            &self.settings.sys_monitor_metrics,
            lang,
            false,
        );

        let pad_x = (9.0 * d).round();
        let pad_y = (7.0 * d).round();
        let row_h = (16.0 * d).round();
        let card_w = (204.0 * d).round();
        let content_rows = rows.len().max(1);
        let card_h = (pad_y * 2.0 + (content_rows as f32) * row_h).round();
        let margin = (8.0 * d).round();
        let total_w = (card_w + margin * 2.0) as i32;
        let total_h = (card_h + margin * 2.0) as i32;

        surf.resize_if_needed(ctx, total_w, total_h)?;
        surf.begin_draw();

        // Exact companion.css .sys-monitor palette (#101624 bg, #38bdf8 border, #7dd3fc labels)
        let bg = ColorF::rgb(16, 22, 36);
        let border = ColorF::rgb(56, 189, 248);
        let shadow = ColorF::rgba(0, 0, 0, 148);
        let lbl_col = ColorF::rgb(125, 211, 252);
        let val_col = ColorF::rgb(226, 232, 240);
        let seg_off = ColorF::rgb(30, 41, 59);

        let cx = margin;
        let cy = margin;
        surf.draw_pixel_card(cx, cy, card_w, card_h, bg, border, shadow, Some(total_w as f32 * 0.5), below_pet);

        let fmt_lbl = ctx.make_text_format("Consolas", 10.5 * d, true, false, TextAlign::Left, true, false)?;
        let fmt_val = ctx.make_text_format("Consolas", 10.5 * d, false, true, TextAlign::Right, true, false)?;

        if rows.is_empty() {
            let loading = i18n::tr(lang, "Сбор данных...", "Reading sensors...");
            surf.draw_text(loading, &fmt_lbl, cx + pad_x, cy + pad_y, card_w - pad_x * 2.0, row_h, lbl_col);
        } else {
            let lbl_w = 30.0 * d;
            let bar_x = cx + pad_x + lbl_w + 4.0 * d;
            let seg_w = (5.0 * d).round();
            let seg_gap = (2.0 * d).round();
            let seg_h = (8.0 * d).round();
            let bar_total_w = 8.0 * seg_w + 7.0 * seg_gap;
            let val_x_bar = bar_x + bar_total_w + 6.0 * d;
            let val_w_bar = (cx + card_w - pad_x - val_x_bar).max(36.0 * d);

            for (i, row) in rows.iter().enumerate() {
                let ry = cy + pad_y + (i as f32) * row_h;
                let seg_on = match row.level {
                    LevelClass::Crit => ColorF::rgb(239, 68, 68),
                    LevelClass::Warn => ColorF::rgb(245, 158, 11),
                    LevelClass::Good => ColorF::rgb(34, 197, 94),
                    LevelClass::Ok => ColorF::rgb(56, 189, 248),
                };

                surf.draw_text(&row.label, &fmt_lbl, cx + pad_x, ry, lbl_w, row_h, lbl_col);

                if row.is_bar {
                    let filled = row
                        .pct
                        .map(|p| ((p.clamp(0.0, 100.0) / 100.0) * 8.0).round() as usize)
                        .unwrap_or(0);
                    let sy = ry + ((row_h - seg_h) * 0.5).round();
                    for s in 0..8 {
                        let sx = bar_x + (s as f32) * (seg_w + seg_gap);
                        surf.fill_rect(sx, sy, seg_w, seg_h, if s < filled { seg_on } else { seg_off });
                    }
                    surf.draw_text(&row.value, &fmt_val, val_x_bar, ry, val_w_bar, row_h, val_col);
                } else {
                    let vx = cx + pad_x + lbl_w + 4.0 * d;
                    let vw = (cx + card_w - pad_x - vx).max(60.0 * d);
                    surf.draw_text(&row.value, &fmt_val, vx, ry, vw, row_h, val_col);
                }
            }
        }

        Ok((total_w, total_h))
    }

    /// Computes exact screen coordinates for the click-through HUD window above (or below) the pet's head.
    pub fn compute_hud_pos(&self, hud_w: i32, hud_h: i32, wa: MonitorWorkArea) -> (i32, i32, bool) {
        let sc = self.effective_scale() as f32 * self.dpi_scale;
        let pet_w = (PET_BASE_W * sc).round();
        let pet_h = (PET_BASE_H * sc).round();
        let px_scale = (pet_w / STAGE_W as f32).min(pet_h / STAGE_H as f32).max(1.0);
        let draw_h = (STAGE_H as f32 * px_scale).round();
        let pet_y = self.win_h as f32 - pet_h + (pet_h - draw_h) * 0.5;
        let head_top_v = self.compiled_skin.head_top_virtual_y(
            self.achievements.equipped_accessory.as_deref(),
            self.activity.is_music,
        ) as f32;
        let head_screen_y = self.win_y + (pet_y + head_top_v * px_scale).round() as i32;
        let foot_screen_y = self.win_y + (pet_y + self.compiled_skin.foot_floor_virtual_y() as f32 * px_scale).round() as i32;

        let pet_cx = self.win_x + self.win_w / 2;
        let mut hx = pet_cx - hud_w / 2;
        hx = hx.clamp(wa.work.x + 4, (wa.work.x + wa.work.w - hud_w - 4).max(wa.work.x + 4));

        let mut hy = head_screen_y - hud_h - 4;
        let mut below = false;
        if hy < wa.work.y + 4 {
            // Auto-flip below pet if near top edge
            let candidate_below = foot_screen_y + 4;
            if candidate_below + hud_h <= wa.work.y + wa.work.h {
                hy = candidate_below;
                below = true;
            } else {
                hy = wa.work.y + 4;
            }
        }
        (hx, hy, below)
    }
}

pub fn compute_main_window_size(scale: f64, dpi_scale: f32) -> (i32, i32) {
    let sc = scale.clamp(0.5, 2.5) as f32 * dpi_scale;
    ((BASE_MAIN_W * sc).round() as i32, (BASE_MAIN_H * sc).round() as i32)
}
