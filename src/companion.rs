//! Complete companion state machine, physics, timers, reactions, Pixel Hub,
//! Mini-Player, Speech Bubbles, and Direct2D software rendering for `main` and `hud`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::achievements::evaluate_achievements;
use crate::activity::{ActivityPayload, TypingSession};
use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::daily_stats::{
    avg_cpm, format_duration, format_epoch_ms_short, local_hour_min,
    DailyStatsStore,
};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::notifications::WinNotification;
use crate::remote_display::RemoteServerHandle;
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

pub const BASE_MAIN_W: f32 = 480.0;
pub const BASE_MAIN_H: f32 = 460.0;
pub const PET_BASE_W: f32 = 176.0;
pub const PET_BASE_H: f32 = 152.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubResizeDir {
    N,
    W,
    E,
    NW,
    NE,
    SW,
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitAction {
    BubbleArea(usize),
    BubbleClose(usize),
    BubbleCopy(usize),
    BubbleBodyClick(usize),
    BubbleAction(usize, String),
    HubArea,
    HubTab(HubTab),
    HubClear,
    HubSettings,
    HubClose,
    HubNotifClick(usize),
    HubNotifCopy(usize),
    HubClipClick(usize),
    HubResize(HubResizeDir),
    MiniPlayerArea,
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
pub struct ClipHistoryItem {
    pub text: String,
    pub time_str: String,
}

#[derive(Clone, Debug)]
pub struct BubbleActionBtn {
    pub id: String,
    pub label: String,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BubbleStyle {
    Normal,
    Escalated,
    Achievement,
    Bsod,
}

#[derive(Clone, Debug)]
pub struct FloatingParticle {
    pub sym: String,
    pub color: ColorF,
    pub x_offset: f32, // -0.35..0.35 of pet width
    pub born: Instant,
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

impl BubbleState {
    pub fn is_away_countdown(&self) -> bool {
        self.actions.iter().any(|a| a.id == "away_cancel")
    }

    pub fn style(&self) -> BubbleStyle {
        if self.badge.contains("BSOD") {
            BubbleStyle::Bsod
        } else if self.click_open_settings_tab.as_deref() == Some("achievements") {
            BubbleStyle::Achievement
        } else if let Some(b) = self.accent_border {
            if b.r > 0.85 && b.g < 0.5 && b.b < 0.5 {
                BubbleStyle::Escalated
            } else {
                BubbleStyle::Normal
            }
        } else {
            BubbleStyle::Normal
        }
    }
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
    pub remote_hidden: bool,
    pub remote_handle: Option<RemoteServerHandle>,

    // Live interaction & physics
    pub hovered_pet: bool,
    pub hovered_ui: bool,
    pub hovered_radial: bool,
    pub radial_suppressed: bool,
    pub hover_leave_at: Option<Instant>,
    pub bubble_hovered: bool,
    pub bubbles_paused_rem: Vec<(usize, Duration)>,
    pub cursor_local: Option<(f32, f32)>,
    pub last_wa: MonitorWorkArea,
    pub dragging: bool,
    pub drag_start_cursor: (i32, i32),
    pub drag_start_win: (i32, i32),
    pub drag_moved: bool,
    pub drag_samples: VecDeque<(Instant, i32, i32)>,
    pub shake_accum: f32,
    pub drag_dizzy_triggered: bool,
    pub last_drag_remark: Instant,
    pub fly_x: f32,
    pub fly_y: f32,
    pub fly_vx: f32,
    pub fly_vy: f32,
    pub fly_init_speed: f32,
    pub fly_bounces: u32,
    pub fly_impact_until: Option<Instant>,
    pub flying: bool,
    pub gravity_dropping: bool,
    pub drop_vy: f32,
    pub prefer_left: bool,
    pub temp_scale: Option<f64>,

    // Poking & punishments (no hover-petting, matching v1.8.2)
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
    pub shake_until: Option<Instant>,
    pub hop_y: f32,
    pub hop_vel: f32,
    pub hop_queued: u8,
    pub walk_x: f32,
    pub walk_dir: i32,
    pub glitch_until: Option<Instant>,
    pub idle_scene: IdleSceneKind,
    pub last_idle_scene: IdleSceneKind,
    pub scene_start: Instant,
    pub scene_dur: Duration,
    pub scene_mid_fired: bool,
    pub next_scene_at: Instant,
    pub butterfly_pos: Option<[i32; 2]>,
    pub scene_mood: Option<CompanionMood>,
    pub scene_gaze: Option<(f32, f32)>,
    pub scene_blush: f32,
    pub scene_body_frame: Option<&'static str>,
    pub anim_frame: u32,
    pub last_anim_flip: Instant,
    pub particles: Vec<FloatingParticle>,
    pub last_music_particle: Instant,
    pub last_clean_particle: Instant,
    pub last_vibe_particle: Instant,
    pub last_tick_at: Instant,

    // Break & sleep timers
    pub active_work_sec: u64,
    pub idle_sec: u64,
    pub prev_idle_sec: u64,
    pub break_reminded: bool,
    pub break_escalated: bool,
    pub break_reminded_at: Option<Instant>,
    pub snooze_until: Option<Instant>,
    pub away_started_at: Option<Instant>,
    pub last_short_break_grumble: Instant,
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
    pub file_drag_over: bool,
    pub drop_glow: f32,

    // Notification grouping
    pub notif_group_app: String,
    pub notif_group_count: u32,
    pub notif_group_at: Instant,

    // Stacked Bubbles & Pixel Hub
    pub bubbles: Vec<BubbleState>,
    pub copied_bubble: Option<(usize, Instant)>,
    pub hub_open: bool,
    pub hub_tab: HubTab,
    pub hub_scroll: f32,
    pub hub_max_scroll: f32,
    pub hub_rect: Option<UiRect>,
    pub hub_resizing: Option<HubResizeDir>,
    pub hub_resize_start_cursor: (i32, i32),
    pub hub_resize_start_size: (u32, u32),
    pub copied_notif: Option<(usize, Instant)>,
    pub copied_clip: Option<(usize, Instant)>,
    pub notif_history: VecDeque<NotifHistoryItem>,
    pub clip_history: VecDeque<ClipHistoryItem>,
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
        let init_mood = if settings.dnd {
            CompanionMood::Sleepy
        } else {
            CompanionMood::Neutral
        };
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
            remote_hidden: false,
            remote_handle: None,
            hovered_pet: false,
            hovered_ui: false,
            hovered_radial: false,
            radial_suppressed: false,
            hover_leave_at: None,
            bubble_hovered: false,
            bubbles_paused_rem: Vec::new(),
            cursor_local: None,
            last_wa: MonitorWorkArea::default(),
            dragging: false,
            drag_start_cursor: (0, 0),
            drag_start_win: (0, 0),
            drag_moved: false,
            drag_samples: VecDeque::new(),
            shake_accum: 0.0,
            drag_dizzy_triggered: false,
            last_drag_remark: now - Duration::from_secs(60),
            fly_x: 0.0,
            fly_y: 0.0,
            fly_vx: 0.0,
            fly_vy: 0.0,
            fly_init_speed: 0.0,
            fly_bounces: 0,
            fly_impact_until: None,
            flying: false,
            gravity_dropping: false,
            drop_vy: 0.0,
            prefer_left: false,
            temp_scale: None,
            poke_times: VecDeque::new(),
            angry_until: None,
            strike_until: None,
            punish_end: None,
            eating_cursor_until: None,
            last_punish_idx: 0,
            start_time: now,
            mood: init_mood,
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
            shake_until: None,
            hop_y: 0.0,
            hop_vel: 0.0,
            hop_queued: 0,
            walk_x: 0.0,
            walk_dir: 0,
            glitch_until: None,
            idle_scene: IdleSceneKind::None,
            last_idle_scene: IdleSceneKind::None,
            scene_start: now,
            scene_dur: Duration::from_secs(0),
            scene_mid_fired: false,
            next_scene_at: now + Duration::from_secs(12),
            butterfly_pos: None,
            scene_mood: None,
            scene_gaze: None,
            scene_blush: 0.0,
            scene_body_frame: None,
            anim_frame: 0,
            last_anim_flip: now,
            particles: Vec::new(),
            last_music_particle: now,
            last_clean_particle: now,
            last_vibe_particle: now,
            last_tick_at: now,
            active_work_sec: 0,
            idle_sec: 0,
            prev_idle_sec: 0,
            break_reminded: false,
            break_escalated: false,
            break_reminded_at: None,
            snooze_until: None,
            away_started_at: None,
            last_short_break_grumble: now - Duration::from_secs(120),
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
            file_drag_over: false,
            drop_glow: 0.0,
            notif_group_app: String::new(),
            notif_group_count: 0,
            notif_group_at: now - Duration::from_secs(60),
            bubbles: Vec::new(),
            copied_bubble: None,
            hub_open: false,
            hub_tab: HubTab::Notifs,
            hub_scroll: 0.0,
            hub_max_scroll: 0.0,
            hub_rect: None,
            hub_resizing: None,
            hub_resize_start_cursor: (0, 0),
            hub_resize_start_size: (270, 220),
            copied_notif: None,
            copied_clip: None,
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

    pub fn is_desktop_hidden(&self) -> bool {
        self.user_hidden || self.hidden_for_fs || self.remote_hidden
    }

    pub fn reload_skin(&mut self) {
        let skin = load_single_skin(&self.settings.active_skin_id);
        let skin_name = skin.name.clone();
        self.compiled_skin = CompiledSkin::compile(skin);
        if let Some(ref rh) = self.remote_handle {
            rh.set_skin_name(skin_name);
        }
        self.needs_redraw = true;
    }

    pub fn play_sfx(&self, kind: SoundKind) {
        if !self.settings.sound_enabled || self.settings.dnd {
            return;
        }
        let connected = self
            .remote_handle
            .as_ref()
            .map(|r| r.is_connected())
            .unwrap_or(false);
        if connected {
            match self.settings.remote_display_sound.as_str() {
                "phone" => {
                    if let Some(ref rh) = self.remote_handle {
                        rh.push_sound(kind);
                    }
                    return;
                }
                "both" => {
                    sound::play_sound(kind);
                    if let Some(ref rh) = self.remote_handle {
                        rh.push_sound(kind);
                    }
                    return;
                }
                _ => {
                    sound::play_sound(kind);
                    return;
                }
            }
        }
        sound::play_sound(kind);
    }

    pub fn spawn_particle(&mut self, sym: &str, color: ColorF) {
        if self.particles.len() >= 12 {
            self.particles.remove(0);
        }
        let jitter = ((i18n::rand_u64() % 100) as f32 / 100.0 - 0.5) * 0.65;
        self.particles.push(FloatingParticle {
            sym: sym.to_string(),
            color,
            x_offset: jitter,
            born: Instant::now(),
        });
        self.needs_redraw = true;
    }

    pub fn trigger_hop(&mut self, vel: f32, queued: u8) {
        self.hop_vel = -vel.abs();
        self.hop_queued = queued;
        self.needs_redraw = true;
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

    pub fn has_bubbles(&self) -> bool {
        !self.bubbles.is_empty()
    }

    pub fn has_visible_bubbles(&self) -> bool {
        if self.is_radial_active() {
            self.bubbles.iter().any(|b| b.is_break)
        } else {
            !self.bubbles.is_empty()
        }
    }

    /// True when the hover semi-radial quick-action menu should be open around the pet.
    pub fn is_radial_active(&self) -> bool {
        (self.hovered_pet || self.hovered_radial)
            && !self.radial_suppressed
            && !self.dragging
            && !self.flying
            && !self.hub_open
    }

    /// Returns `(cx, cy, left, top, right, bottom)` of the pet's opaque body in physical screen coordinates.
    pub fn pet_screen_bounds(&self) -> (i32, i32, i32, i32, i32, i32) {
        let sc = self.effective_scale() as f32 * self.dpi_scale;
        let pet_w = (PET_BASE_W * sc).round();
        let pet_h = (PET_BASE_H * sc).round();
        let px_scale = (pet_w / STAGE_W as f32).min(pet_h / STAGE_H as f32).max(1.0);
        let draw_w = (STAGE_W as f32 * px_scale).round();
        let draw_h = (STAGE_H as f32 * px_scale).round();
        let pet_x = ((self.win_w as f32 - draw_w) * 0.5).round();
        let pet_y = (self.win_h as f32 - pet_h + (pet_h - draw_h) * 0.5).round();
        let head_top_v = self.compiled_skin.head_top_virtual_y(
            self.achievements.equipped_accessory.as_deref(),
            self.activity.is_music,
        ) as f32;
        let foot_v = self.compiled_skin.foot_floor_virtual_y() as f32;
        let l = self.win_x
            + (pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_left as f32) * px_scale).round() as i32;
        let r = self.win_x
            + (pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_right as f32) * px_scale).round() as i32;
        let t = self.win_y + (pet_y + head_top_v * px_scale).round() as i32;
        let b = self.win_y + (pet_y + foot_v * px_scale).round() as i32;
        ((l + r) / 2, (t + b) / 2, l, t, r, b)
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

        // Replace existing break bubble rather than stacking two break reminders
        if bubble.is_break {
            if let Some(pos) = self.bubbles.iter().position(|b| b.is_break) {
                self.bubbles[pos] = bubble;
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
                return;
            }
        }

        // Update existing grouped Windows notification from the same app in place
        if let Some((_, ref app)) = bubble.click_notif {
            if let Some(pos) = self.bubbles.iter().position(|b| {
                b.click_notif
                    .as_ref()
                    .map(|(_, a)| a.eq_ignore_ascii_case(app))
                    .unwrap_or(false)
            }) {
                self.bubbles[pos] = bubble;
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
                return;
            }
        }

        // Newest bubble enters at bottom (index 0, with tail), pushing existing bubbles upward!
        self.bubbles.insert(0, bubble);
        if self.bubbles.len() > 4 {
            self.bubbles.truncate(4);
        }
        self.copied_bubble = None;
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    pub fn clear_bubble(&mut self) {
        self.bubbles.clear();
        self.copied_bubble = None;
        self.bubbles_paused_rem.clear();
        self.pending_trash_files.clear();
        if let Some((_id, _)) = self.pending_drop_skin.take() {
            self.reload_skin();
        }
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    pub fn clear_bubble_at(&mut self, idx: usize) {
        if idx < self.bubbles.len() {
            let removed = self.bubbles.remove(idx);
            if removed.actions.iter().any(|a| a.id == "drop_trash_confirm") {
                self.pending_trash_files.clear();
            }
            if removed.actions.iter().any(|a| a.id == "drop_skin_save") {
                if let Some((_id, _)) = self.pending_drop_skin.take() {
                    self.reload_skin();
                }
            }
            self.copied_bubble = None;
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }
    }

    pub fn is_mini_player_visible(&self) -> bool {
        !self.hub_open
            && !self.has_visible_bubbles()
            && (self.hovered_pet || self.hovered_ui || self.hovered_radial)
            && self.settings.mini_player_enabled
            && self.activity.has_media_session
            && !self.sleeping
            && !self.settings.dnd
            && !self.dragging
    }

    pub fn should_show_hud(&self) -> bool {
        self.settings.sys_monitor_enabled
            && !self.user_hidden
            && !self.hidden_for_fs
            && !self.remote_hidden
            && !self.sleeping
            && !self.has_visible_bubbles()
            && !self.hub_open
            && !self.is_mini_player_visible()
            && !self.is_radial_active()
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

    pub fn apply_dnd_transition(&mut self, prev_dnd: bool) {
        if self.settings.dnd && !prev_dnd {
            self.clear_bubble();
            self.idle_scene = IdleSceneKind::None;
            self.target_gaze_x = 0.0;
            self.target_gaze_y = 0.0;
            self.gaze_x = 0.0;
            self.gaze_y = 0.0;
            self.blink_stage = 0;
            if !self.break_reminded {
                self.mood = CompanionMood::Sleepy;
                self.mood_until = None;
            }
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        } else if !self.settings.dnd && prev_dnd {
            if !self.sleeping && !self.break_reminded {
                self.mood = CompanionMood::Neutral;
                self.mood_until = None;
            }
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }
    }

    pub fn set_file_drag_over(&mut self, over: bool) {
        if self.file_drag_over != over {
            self.file_drag_over = over;
            self.needs_redraw = true;
        }
        if over && !self.break_reminded {
            self.set_mood(CompanionMood::Excited, 1200);
        }
    }

    /// Launches exact v1.8.2 2D throw-bounce / gravity physics when docked to taskbar.
    /// `init_vx` and `init_vy` are in physical pixels per second.
    pub fn launch_throw_or_drop(&mut self, wa: MonitorWorkArea, init_vx: f32, init_vy: f32) {
        if !self.settings.dock_to_taskbar {
            self.flying = false;
            self.gravity_dropping = false;
            return;
        }
        let d = self.dpi_scale.max(1.0);
        let min_x = wa.work.x - (self.win_w * 33 / 100);
        let max_x = (wa.work.x + wa.work.w - (self.win_w * 67 / 100)).max(min_x);
        let docked_y = self.taskbar_dock_y(wa);
        let drop_dist = docked_y - self.win_y;
        let init_speed = init_vx.hypot(init_vy);

        if drop_dist > 10 || init_speed > 120.0 * d {
            self.fly_x = self.win_x.clamp(min_x, max_x) as f32;
            self.fly_y = self.win_y.min(docked_y) as f32;
            self.fly_vx = init_vx.clamp(-3200.0 * d, 3200.0 * d);
            self.fly_vy = init_vy.clamp(-2800.0 * d, 2800.0 * d);
            self.fly_init_speed = init_speed;
            self.fly_bounces = 0;
            self.fly_impact_until = None;
            self.flying = true;
            self.gravity_dropping = false;
            self.needs_redraw = true;

            if init_speed > 650.0 * d && !self.settings.dnd {
                let lang = self.lang();
                self.set_mood(CompanionMood::Surprised, 2200);
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Полёт!", "Wheee!").to_string(),
                    title: String::new(),
                    text: i18n::pick_lang(lang, i18n::THROW_RU, i18n::THROW_EN).to_string(),
                    color_swatch: None,
                    accent_border: None,
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(Instant::now() + Duration::from_secs(3)),
                    is_break: false,
                });
            }
        } else {
            self.flying = false;
            self.gravity_dropping = false;
            self.win_x = self.win_x.clamp(min_x, max_x);
            self.snap_to_taskbar(wa);
            self.save_position();
        }
    }

    pub fn handle_event(&mut self, ev: AppEvent, wa: MonitorWorkArea) {
        let now = Instant::now();
        let lang = self.lang();
        match ev {
            AppEvent::SettingsUpdated(new_s) => {
                let prev_dnd = self.settings.dnd;
                let skin_changed = new_s.active_skin_id != self.settings.active_skin_id;
                let scale_changed = (new_s.scale - self.settings.scale).abs() > 0.001;
                let dock_turned_on = new_s.dock_to_taskbar && !self.settings.dock_to_taskbar;
                self.settings = new_s;
                if skin_changed {
                    self.reload_skin();
                }
                if scale_changed {
                    let old_w = self.win_w;
                    let old_h = self.win_h;
                    let (nw, nh) = compute_main_window_size(self.effective_scale(), self.dpi_scale);
                    self.win_x += (old_w - nw) / 2;
                    self.win_y += old_h - nh;
                    self.win_w = nw;
                    self.win_h = nh;
                    let min_x = wa.work.x - (nw * 33 / 100);
                    let max_x = wa.work.x + wa.work.w - (nw * 67 / 100);
                    let min_y = wa.work.y - (nh * 64 / 100);
                    let max_y = wa.monitor.y + wa.monitor.h - nh + 16;
                    self.win_x = self.win_x.clamp(min_x, max_x.max(min_x));
                    self.win_y = self.win_y.clamp(min_y, max_y.max(min_y));
                }
                if dock_turned_on {
                    self.launch_throw_or_drop(wa, 0.0, 0.0);
                } else if self.settings.dock_to_taskbar && (scale_changed || skin_changed) {
                    self.snap_to_taskbar(wa);
                }
                self.apply_dnd_transition(prev_dnd);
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
                if ab.spike && !self.settings.dnd && self.bubbles.is_empty() {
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
                let text = ch.text.trim().to_string();
                if !text.is_empty() {
                    if let Some(pos) = self.clip_history.iter().position(|c| c.text == text) {
                        self.clip_history.remove(pos);
                    }
                    let (hh, mm) = local_hour_min();
                    self.clip_history.push_front(ClipHistoryItem {
                        text,
                        time_str: format!("{hh:02}:{mm:02}"),
                    });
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
                self.away_started_at = None;
                self.bubbles.retain(|b| !b.is_break && !b.is_away_countdown());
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
            AppEvent::ToggleAwayBreak => {
                self.toggle_away_break();
            }
            AppEvent::SetHotkeyRecording(_) => {}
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
            AppEvent::OpenSettings(_)
            | AppEvent::TakeScreenshot { .. }
            | AppEvent::RemoteCommand(_)
            | AppEvent::Quit => {}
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

        if !kind_changed || self.settings.dnd || self.sleeping || !self.bubbles.is_empty() || act.is_in_call {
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
        if is_record && !self.settings.dnd && self.bubbles.is_empty() {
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
                    label: i18n::tr(lang, "Перерыв", "Break").to_string(),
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
            self.set_mood(CompanionMood::Excited, 3800);
            self.trigger_hop(125.0, 1);
            self.spawn_particle("🏆", ColorF::rgb(251, 191, 36));
            self.spawn_particle("✨", ColorF::rgb(56, 189, 248));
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
        self.last_wa = wa;

        // 0. Hover leave grace timer (allows moving seamlessly between pet and radial buttons)
        if let Some(leave_at) = self.hover_leave_at {
            if now >= leave_at {
                self.hover_leave_at = None;
                if !self.hovered_radial {
                    self.hovered_pet = false;
                    self.hovered_ui = false;
                    self.needs_redraw = true;
                    self.hud_needs_redraw = true;
                }
            }
        }

        // 0b. Copy-feedback timers (bubble copy check, hub notif copy check, hub clip green flash -> close)
        if let Some((_, until)) = self.copied_bubble {
            if now >= until {
                self.copied_bubble = None;
                self.needs_redraw = true;
            }
        }
        if let Some((_, until)) = self.copied_notif {
            if now >= until {
                self.copied_notif = None;
                self.needs_redraw = true;
            }
        }
        if let Some((_, until)) = self.copied_clip {
            if now >= until {
                self.copied_clip = None;
                self.hub_open = false;
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
            }
        }

        // 1. Check stacked bubble expirations (paused while hovered over bubble OR while hidden behind radial hover menu)
        if !self.bubble_hovered && !self.is_radial_active() && !self.bubbles.is_empty() {
            let before = self.bubbles.len();
            self.bubbles.retain(|b| b.expires_at.map(|exp| now < exp).unwrap_or(true));
            if self.bubbles.len() != before {
                self.copied_bubble = None;
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
            }
        }

        // 2. Check temporary mood / glitch / punish expirations
        if let Some(until) = self.mood_until {
            if now >= until {
                self.mood_until = None;
                self.mood = if self.sleeping || self.settings.dnd {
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
        if self.settings.follow_cursor && !self.sleeping && !self.settings.dnd {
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
        if !self.sleeping && !self.settings.dnd {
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

        // 7. Audio beat bounce decay
        if self.beat_bounce > 0.05 {
            self.beat_bounce *= 0.78;
            self.needs_redraw = true;
        } else {
            self.beat_bounce = 0.0;
        }

        // 8. Gravity hop, whole-pixel bobbing, shake, particles & all 8 idle mini-scenes (1-to-1 with companion.ts)
        let dt = now.duration_since(self.last_tick_at).as_secs_f32().clamp(0.004, 0.05);
        self.last_tick_at = now;
        let t = now.duration_since(self.start_time).as_secs_f32();
        let now_ms = now.duration_since(self.start_time).as_millis() as u64;
        let is_asleep = self.sleeping || self.settings.dnd;

        // Smooth 0.14s file drop-target glow transition (exact CSS `transition: transform 0.14s ease, filter 0.14s ease`)
        let target_glow = if self.file_drag_over { 1.0f32 } else { 0.0f32 };
        if (self.drop_glow - target_glow).abs() > 0.001 {
            let step = dt / 0.14;
            if self.drop_glow < target_glow {
                self.drop_glow = (self.drop_glow + step).min(1.0);
            } else {
                self.drop_glow = (self.drop_glow - step).max(0.0);
            }
            self.needs_redraw = true;
        }

        // Prune expired floating particles (1.3s lifetime)
        if !self.particles.is_empty() {
            self.particles.retain(|p| now.duration_since(p.born).as_secs_f32() < 1.3);
            self.needs_redraw = true;
        }
        // Ambient particles for music, cleaning, vibecoding (exact companion.ts intervals)
        if !is_asleep {
            let is_music = self.activity.is_music || self.activity.activity == "music";
            if is_music && now.duration_since(self.last_music_particle) >= Duration::from_millis(1900) {
                self.last_music_particle = now;
                let sym = if i18n::rand_u64() % 2 == 0 { "♪" } else { "♫" };
                self.spawn_particle(sym, ColorF::rgb(125, 211, 252));
            }
            if self.activity.is_cleaning && now.duration_since(self.last_clean_particle) >= Duration::from_millis(1000) {
                self.last_clean_particle = now;
                let sym = if i18n::rand_u64() % 2 == 0 { "✨" } else { "💨" };
                self.spawn_particle(sym, ColorF::rgb(251, 191, 36));
            }
            if self.activity.activity == "vibecoding" && now.duration_since(self.last_vibe_particle) >= Duration::from_millis(2600) {
                self.last_vibe_particle = now;
                let sym = if i18n::rand_u64() % 2 == 0 { "✨" } else { "⚡" };
                self.spawn_particle(sym, ColorF::rgb(192, 132, 252));
            }
        }

        // Step crisp gravity hop (pure whole-pixel arc, matching companion.ts)
        if self.hop_y < 0.0 || self.hop_vel < 0.0 {
            self.hop_vel += 520.0 * dt;
            self.hop_y += self.hop_vel * dt;
            if self.hop_y >= 0.0 {
                self.hop_y = 0.0;
                self.hop_vel = 0.0;
                if self.hop_queued > 0 {
                    self.hop_queued -= 1;
                    self.hop_vel = -92.0;
                }
            }
            self.needs_redraw = true;
        }

        // All 8 non-overlapping Idle Mini-Scenes matching companion.ts 1-to-1
        let has_live_act = self.activity.is_cleaning
            || self.activity.is_typing
            || self.activity.is_music
            || self.activity.activity == "music"
            || self.activity.is_watching
            || self.activity.activity != "idle"
            || (self.settings.watcher_enabled && self.watcher_status.active);
        let can_run_scene = !is_asleep
            && !self.break_reminded
            && self.mood_until.is_none()
            && !self.dragging
            && !self.flying
            && !has_live_act;

        self.scene_mood = None;
        self.scene_gaze = None;
        self.scene_blush = 0.0;
        self.scene_body_frame = None;
        self.butterfly_pos = None;
        let mut target_walk_x = 0.0f32;
        self.walk_dir = 0;

        if can_run_scene {
            if self.idle_scene != IdleSceneKind::None && now.duration_since(self.scene_start) >= self.scene_dur {
                self.idle_scene = IdleSceneKind::None;
                self.scene_mid_fired = false;
                self.next_scene_at = now + Duration::from_millis(6500 + (i18n::rand_u64() % 6500));
                self.needs_redraw = true;
            } else if self.idle_scene == IdleSceneKind::None && now >= self.next_scene_at {
                const POOL: &[(IdleSceneKind, u64)] = &[
                    (IdleSceneKind::CoffeeBreak, 6400),
                    (IdleSceneKind::ButterflyChase, 6800),
                    (IdleSceneKind::Juggling, 5800),
                    (IdleSceneKind::Stroll, 5600),
                    (IdleSceneKind::WaveHello, 4600),
                    (IdleSceneKind::ReadingChill, 6200),
                    (IdleSceneKind::GamingHandheld, 6000),
                    (IdleSceneKind::NapPillow, 7200),
                ];
                let mut idx = (i18n::rand_u64() as usize) % POOL.len();
                if POOL[idx].0 == self.last_idle_scene {
                    idx = (idx + 1) % POOL.len();
                }
                self.idle_scene = POOL[idx].0;
                self.last_idle_scene = self.idle_scene;
                self.scene_start = now;
                self.scene_dur = Duration::from_millis(POOL[idx].1);
                self.scene_mid_fired = false;
                self.needs_redraw = true;
            }

            if self.idle_scene != IdleSceneKind::None {
                let p = (now.duration_since(self.scene_start).as_secs_f32()
                    / self.scene_dur.as_secs_f32().max(0.1))
                .clamp(0.0, 1.0);
                match self.idle_scene {
                    IdleSceneKind::CoffeeBreak => {
                        if p < 0.25 {
                            self.scene_mood = Some(CompanionMood::Neutral);
                            self.scene_gaze = Some((-0.65, 0.35));
                            self.scene_body_frame = Some("base");
                        } else if p < 0.72 {
                            self.scene_mood = Some(CompanionMood::Happy);
                            self.scene_blush = 0.55;
                            self.scene_body_frame = Some(if (now_ms / 420) % 2 == 0 { "base" } else { "idle2" });
                        } else {
                            self.scene_mood = Some(CompanionMood::Happy);
                            self.scene_blush = 0.35;
                            self.scene_body_frame = Some("happy");
                            if !self.scene_mid_fired {
                                self.scene_mid_fired = true;
                                self.trigger_hop(75.0, 0);
                            }
                        }
                    }
                    IdleSceneKind::ButterflyChase => {
                        let bx = (24.0 + 132.0 * p + (p * std::f32::consts::PI * 3.0).sin() * 14.0).round() as i32;
                        let by = (24.0 + (p * std::f32::consts::PI * 2.5).sin() * 14.0).round() as i32;
                        self.butterfly_pos = Some([bx, by]);
                        target_walk_x = ((bx - 90) as f32 * 0.25).round().clamp(-16.0, 16.0);
                        let gx = ((bx as f32 - (90.0 + self.walk_x)) / 48.0).clamp(-1.0, 1.0);
                        let gy = ((by as f32 - 78.0) / 48.0).clamp(-1.0, 1.0);
                        self.scene_gaze = Some((gx, gy));
                        if p > 0.45 && p < 0.62 {
                            self.scene_mood = Some(CompanionMood::Surprised);
                            self.scene_body_frame = Some("bounce");
                            if !self.scene_mid_fired {
                                self.scene_mid_fired = true;
                                self.trigger_hop(115.0, 0);
                            }
                        } else if p >= 0.84 {
                            self.scene_mood = Some(CompanionMood::Happy);
                            self.scene_body_frame = Some("happy");
                        } else {
                            self.scene_mood = Some(CompanionMood::Surprised);
                            self.scene_body_frame = Some(if (now_ms / 300) % 2 == 0 { "base" } else { "idle2" });
                        }
                    }
                    IdleSceneKind::Juggling => {
                        self.scene_mood = Some(CompanionMood::Focus);
                        self.scene_gaze = Some(((t * 4.8).sin() * 0.65, -0.75));
                        self.scene_body_frame = Some(if (now_ms / 260) % 2 == 0 { "base" } else { "idle2" });
                    }
                    IdleSceneKind::Stroll => {
                        if p < 0.24 {
                            target_walk_x = -18.0 * (p / 0.24);
                            self.walk_dir = -1;
                            self.scene_gaze = Some((-0.8, 0.1));
                            self.scene_body_frame = Some(if (now_ms / 180) % 2 == 0 { "base" } else { "idle2" });
                        } else if p < 0.36 {
                            target_walk_x = -18.0;
                            self.scene_mood = Some(CompanionMood::Thinking);
                            self.scene_gaze = Some((-0.6, -0.4));
                        } else if p < 0.70 {
                            target_walk_x = -18.0 + 36.0 * ((p - 0.36) / 0.34);
                            self.walk_dir = 1;
                            self.scene_gaze = Some((0.8, 0.1));
                            self.scene_body_frame = Some(if (now_ms / 180) % 2 == 0 { "base" } else { "idle2" });
                        } else if p < 0.80 {
                            target_walk_x = 18.0;
                            self.scene_mood = Some(CompanionMood::Happy);
                            self.scene_body_frame = Some("happy");
                            if !self.scene_mid_fired {
                                self.scene_mid_fired = true;
                                self.trigger_hop(88.0, 0);
                            }
                        } else {
                            target_walk_x = 18.0 * (1.0 - (p - 0.80) / 0.20);
                            self.walk_dir = -1;
                            self.scene_gaze = Some((-0.5, 0.1));
                            self.scene_body_frame = Some(if (now_ms / 180) % 2 == 0 { "base" } else { "idle2" });
                        }
                    }
                    IdleSceneKind::WaveHello => {
                        self.scene_mood = Some(if p > 0.55 && p < 0.80 { CompanionMood::Wink } else { CompanionMood::Happy });
                        self.scene_blush = 0.5;
                        self.scene_body_frame = Some(if (now_ms / 320) % 2 == 0 { "happy" } else { "base" });
                        if !self.scene_mid_fired && p > 0.18 {
                            self.scene_mid_fired = true;
                            self.trigger_hop(78.0, 0);
                        }
                    }
                    IdleSceneKind::ReadingChill => {
                        self.scene_mood = Some(if p > 0.58 && p < 0.72 { CompanionMood::Surprised } else { CompanionMood::Neutral });
                        let sweep = ((t * 0.9).fract()) * 1.3 - 0.65;
                        self.scene_gaze = Some((sweep, 0.55));
                        self.scene_body_frame = Some("base");
                    }
                    IdleSceneKind::GamingHandheld => {
                        if p < 0.80 {
                            self.scene_mood = Some(CompanionMood::Focus);
                            self.scene_gaze = Some(((t * 3.5).sin() * 0.25, 0.6));
                            self.scene_body_frame = Some(if (now_ms / 200) % 2 == 0 { "base" } else { "idle2" });
                        } else {
                            self.scene_mood = Some(CompanionMood::Excited);
                            self.scene_body_frame = Some("happy");
                            if !self.scene_mid_fired {
                                self.scene_mid_fired = true;
                                self.trigger_hop(98.0, 1);
                            }
                        }
                    }
                    IdleSceneKind::NapPillow => {
                        if p < 0.82 {
                            self.scene_mood = Some(CompanionMood::Sleepy);
                            self.scene_body_frame = Some("sleep");
                        } else {
                            self.scene_mood = Some(CompanionMood::Yawn);
                            self.scene_body_frame = Some("base");
                        }
                    }
                    IdleSceneKind::None => {}
                }
                self.needs_redraw = true;
            }
        } else if self.idle_scene != IdleSceneKind::None {
            self.idle_scene = IdleSceneKind::None;
            self.scene_mid_fired = false;
            self.needs_redraw = true;
        }

        self.walk_x += (target_walk_x - self.walk_x) * (1.0 - (-8.0 * dt).exp());

        // Whole-pixel bob & shake (feet firmly planted on taskbar when dock_to_taskbar == true!)
        let idle_float = if self.settings.dock_to_taskbar {
            0.0
        } else {
            ((t * if is_asleep { 1.8 } else { 2.6 }).sin() * if is_asleep { 1.0 } else { 2.0 }).round()
        };
        let mut new_bob = idle_float + self.hop_y.round();
        let mut new_shake = 0.0f32;
        let shaking_now = self.shake_until.map(|u| now < u).unwrap_or(false);

        if self.dragging {
            new_bob = -3.0;
        } else if self.mood == CompanionMood::Dizzy && self.mood_until.is_some() {
            new_shake = ((t * 5.2).sin() * 2.0).round();
            new_bob = (if self.settings.dock_to_taskbar { 0.0 } else { (t * 4.2).cos().round() }) + self.hop_y.round();
        } else if shaking_now {
            new_shake = ((now_ms as f32 / 38.0).sin() * 3.0).round();
        } else if self.break_escalated {
            new_bob = -((t * 6.0).sin().abs() * 6.0).round() + self.hop_y.round();
            new_shake = ((t * 32.0).sin() * 2.0).round();
        } else if !is_asleep && self.activity.is_cleaning {
            new_shake = ((t * 6.0).sin() * 3.0).round();
            new_bob = (if self.settings.dock_to_taskbar { 0.0 } else { -((t * 6.0).sin().abs() * 2.0).round() }) + self.hop_y.round();
        } else if !is_asleep && self.beat_bounce > 0.2 {
            new_bob = -self.beat_bounce.round() + self.hop_y.round();
            new_shake = ((t * 3.2).sin() * 2.0).round();
        } else if !is_asleep && (self.activity.is_music || self.activity.activity == "music") {
            new_bob = -((t * 5.2).sin().max(0.0) * 4.0).round() + self.hop_y.round();
            new_shake = ((t * 2.6).sin() * 2.0).round();
        } else if !is_asleep && self.activity.is_typing {
            new_bob = (if self.settings.dock_to_taskbar { 0.0 } else { -((t * 14.0).sin().abs() * 2.0).round() }) + self.hop_y.round();
        } else if self.walk_dir != 0 {
            new_bob = -(((now_ms / 140) % 2) as f32 * 2.0) + self.hop_y.round();
        }

        if (new_bob - self.bob_y).abs() > 0.1 || (new_shake - self.shake_x).abs() > 0.1 {
            self.bob_y = new_bob;
            self.shake_x = new_shake;
            self.needs_redraw = true;
        }

        // 9. Exact v1.8.2 dt-based 2D throw-bounce physics & gravity docking (smooth float coords + impact VFX)
        if self.flying {
            if !self.settings.dock_to_taskbar {
                self.flying = false;
                self.fly_vx = 0.0;
                self.fly_vy = 0.0;
                self.fly_impact_until = None;
            } else {
                let d = self.dpi_scale.max(1.0);
                let phys_dt = dt.clamp(0.004, 0.04);
                let min_x = (wa.work.x - (self.win_w * 33 / 100)) as f32;
                let max_x = (wa.work.x + wa.work.w - (self.win_w * 67 / 100)).max(wa.work.x - (self.win_w * 33 / 100)) as f32;
                let min_y = (wa.work.y - (self.win_h * 64 / 100)) as f32;
                let floor_y = self.taskbar_dock_y(wa) as f32;

                let gravity = 3800.0 * d;
                let max_vy = 3400.0 * d;
                self.fly_vy = (self.fly_vy + gravity * phys_dt).min(max_vy);
                self.fly_vx *= 0.88_f32.powf(phys_dt);
                self.fly_x += self.fly_vx * phys_dt;
                self.fly_y += self.fly_vy * phys_dt;

                // Left / right monitor wall bounce
                if self.fly_x < min_x {
                    self.fly_x = min_x;
                    if self.fly_vx.abs() > 220.0 * d {
                        self.fly_vx = self.fly_vx.abs() * 0.72;
                        self.fly_bounces += 1;
                        self.shake_until = Some(now + Duration::from_millis(180));
                        self.fly_impact_until = Some(now + Duration::from_millis(260));
                        self.spawn_particle("💥", ColorF::rgb(251, 191, 36));
                        if self.fly_bounces <= 3 {
                            self.play_sfx(SoundKind::Click);
                        }
                    } else {
                        self.fly_vx = 0.0;
                    }
                } else if self.fly_x > max_x {
                    self.fly_x = max_x;
                    if self.fly_vx.abs() > 220.0 * d {
                        self.fly_vx = -self.fly_vx.abs() * 0.72;
                        self.fly_bounces += 1;
                        self.shake_until = Some(now + Duration::from_millis(180));
                        self.fly_impact_until = Some(now + Duration::from_millis(260));
                        self.spawn_particle("💥", ColorF::rgb(251, 191, 36));
                        if self.fly_bounces <= 3 {
                            self.play_sfx(SoundKind::Click);
                        }
                    } else {
                        self.fly_vx = 0.0;
                    }
                }

                // Top ceiling bounce
                if self.fly_y < min_y {
                    self.fly_y = min_y;
                    if self.fly_vy < -180.0 * d {
                        self.fly_vy = self.fly_vy.abs() * 0.62;
                        self.fly_bounces += 1;
                        self.shake_until = Some(now + Duration::from_millis(160));
                        self.fly_impact_until = Some(now + Duration::from_millis(240));
                        self.spawn_particle("✦", ColorF::rgb(125, 211, 252));
                    } else {
                        self.fly_vy = 0.0;
                    }
                }

                // Taskbar floor bounce + slide friction
                let mut on_floor = false;
                if self.fly_y >= floor_y {
                    self.fly_y = floor_y;
                    on_floor = true;
                    if self.fly_vy.abs() > 240.0 * d {
                        self.fly_vy = -self.fly_vy.abs() * 0.56;
                        self.fly_vx *= 0.82;
                        self.fly_bounces += 1;
                        self.shake_until = Some(now + Duration::from_millis(150));
                        self.fly_impact_until = Some(now + Duration::from_millis(220));
                        self.spawn_particle("✦", ColorF::rgb(56, 189, 248));
                        if self.fly_bounces == 1
                            && self.fly_init_speed > 500.0 * d
                        {
                            self.play_sfx(SoundKind::Click);
                        }
                    } else {
                        self.fly_vy = 0.0;
                        self.fly_vx *= 0.04_f32.powf(phys_dt);
                    }
                }

                self.win_x = self.fly_x.round() as i32;
                self.win_y = self.fly_y.round() as i32;

                if on_floor && self.fly_vy.abs() < 1.0 && self.fly_vx.abs() < 18.0 * d {
                    self.flying = false;
                    self.fly_vx = 0.0;
                    self.fly_vy = 0.0;
                    self.fly_impact_until = None;
                    self.win_y = floor_y.round() as i32;
                    self.save_position();
                }
                pos_changed = true;
                self.needs_redraw = true;
            }
        } else if self.gravity_dropping && self.settings.dock_to_taskbar {
            self.gravity_dropping = false;
            self.launch_throw_or_drop(wa, 0.0, 0.0);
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

    /// Starts the manual "I'm away" break timer: waits `away_grace_sec` (N) seconds
    /// with a live countdown bubble above the pet so the user can wrap up clicks,
    /// then counts idle time until the next input and validates against `min_break_min` (K).
    pub fn start_away_break(&mut self) {
        let now = Instant::now();
        let lang = self.lang();
        let grace = self.settings.away_grace_sec;
        self.hub_open = false;
        self.bubbles.retain(|b| !b.is_break && !b.is_away_countdown());
        self.away_started_at = Some(now);
        self.last_sec_tick = now;
        self.set_mood(CompanionMood::Happy, 2500);
        self.play_sfx(SoundKind::Click);
        if grace > 0 {
            let mm = grace / 60;
            let ss = grace % 60;
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Перерыв", "Break").to_string(),
                title: format!("{mm:02}:{ss:02}"),
                text: i18n::format_away_countdown(grace as u64, lang),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(251, 191, 36)),
                actions: vec![BubbleActionBtn {
                    id: "away_cancel".to_string(),
                    label: i18n::tr(lang, "Отмена", "Cancel").to_string(),
                    primary: false,
                }],
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: None,
                is_break: false,
            });
        } else {
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Перерыв", "Break").to_string(),
                title: String::new(),
                text: i18n::format_away_start(0, lang),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(74, 222, 128)),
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
        self.hud_needs_redraw = true;
    }

    /// Toggles the manual "I'm away" break tracker from the radial menu / tray / settings.
    pub fn toggle_away_break(&mut self) {
        let now = Instant::now();
        let lang = self.lang();
        if self.away_started_at.take().is_some() {
            self.hub_open = false;
            self.bubbles.retain(|b| !b.is_away_countdown());
            if self.break_reminded && !self.settings.dnd {
                let esc = self.break_escalated;
                self.show_break_bubble(esc);
            }
            self.set_mood(CompanionMood::Neutral, 1500);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Перерыв", "Break").to_string(),
                title: String::new(),
                text: i18n::tr(
                    lang,
                    "Режим перерыва отменён — продолжаем считать работу.",
                    "Away break cancelled — resuming work timer.",
                )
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
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        } else {
            self.start_away_break();
        }
    }

    fn on_one_second_tick(&mut self, idle_ms: u64) {
        let grace_sec = self.settings.away_grace_sec as u64;
        let now = Instant::now();
        let idle_sec = idle_ms / 1000;
        self.idle_sec = idle_sec;

        let in_away_post_grace = self
            .away_started_at
            .map(|st| now.duration_since(st).as_secs() >= grace_sec)
            .unwrap_or(false);
        let stats_idle = if in_away_post_grace {
            idle_sec.max(crate::daily_stats::ACTIVE_IDLE_LIMIT_SEC)
        } else {
            idle_sec
        };
        self.daily_stats.record_tick(stats_idle);

        // Sleep after 90s idle (or 25s idle while explicitly away on break)
        let sleep_threshold = if self.away_started_at.is_some() { 25 } else { 90 };
        let should_sleep = idle_sec >= sleep_threshold && !self.dragging && !self.flying;
        if should_sleep != self.sleeping {
            self.sleeping = should_sleep;
            if self.sleeping {
                self.mood = CompanionMood::Sleepy;
                self.mood_until = None;
            } else if self.mood == CompanionMood::Sleepy && !self.settings.dnd {
                self.mood = CompanionMood::Neutral;
            }
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }

        // Achievement stats accumulation (active PC use)
        if idle_sec < 60 && self.away_started_at.is_none() {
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
        let idle_reset_sec = (self.settings.idle_reset_min.max(1) as u64) * 60;
        let min_break_sec = (self.settings.min_break_min.max(1) as u64) * 60;
        let break_interval_sec = (self.settings.break_interval_min.max(1) as u64) * 60;
        let escalate_sec = (self.settings.escalate_after_min.max(1) as u64) * 60;

        if let Some(away_start) = self.away_started_at {
            let elapsed = now.duration_since(away_start).as_secs();
            if elapsed < grace_sec {
                // Live per-second countdown bubble while user finishes up before stepping away
                let rem = grace_sec - elapsed;
                let lang = self.lang();
                let mm = rem / 60;
                let ss = rem % 60;
                if let Some(b) = self.bubbles.iter_mut().find(|b| b.is_away_countdown()) {
                    b.title = format!("{mm:02}:{ss:02}");
                    b.text = i18n::format_away_countdown(rem, lang);
                    self.needs_redraw = true;
                }
            } else {
                // Grace countdown finished -> remove countdown bubble and track real idle rest
                let before_len = self.bubbles.len();
                self.bubbles.retain(|b| !b.is_away_countdown());
                if self.bubbles.len() != before_len {
                    self.needs_redraw = true;
                    self.hud_needs_redraw = true;
                }
            }
            // After N seconds grace period, idle break timer starts; check for first PC interaction
            if elapsed >= grace_sec && idle_ms < 1500 {
                let away_idle_sec = elapsed.saturating_sub(grace_sec);
                self.away_started_at = None;
                let lang = self.lang();
                if away_idle_sec >= min_break_sec {
                    self.active_work_sec = 0;
                    self.break_reminded = false;
                    self.break_escalated = false;
                    self.break_reminded_at = None;
                    self.snooze_until = None;
                    self.bubbles.retain(|b| !b.is_break);
                    self.daily_stats.record_break();
                    self.achievements.stats.breaks_taken += 1;
                    self.check_achievements();
                    if !self.settings.dnd {
                        self.set_mood(CompanionMood::Happy, 4000);
                        self.play_sfx(SoundKind::Click);
                        self.show_bubble(BubbleState {
                            badge: i18n::tr(lang, "О, вернулся", "Welcome back").to_string(),
                            title: String::new(),
                            text: i18n::format_away_done(away_idle_sec, lang),
                            color_swatch: None,
                            accent_border: Some(ColorF::rgb(74, 222, 128)),
                            actions: Vec::new(),
                            copyable_text: None,
                            click_notif: None,
                            click_open_settings_tab: None,
                            click_open_hub_tab: None,
                            expires_at: Some(now + Duration::from_secs(6)),
                            is_break: false,
                        });
                    }
                } else {
                    // Returned before K minutes -> grumble & do NOT reset global work timer!
                    let was_reminded = self.break_reminded;
                    let was_escalated = self.break_escalated;
                    if was_reminded && !self.settings.dnd {
                        self.show_break_bubble(was_escalated);
                    }
                    if !self.settings.dnd {
                        self.set_mood(CompanionMood::Angry, 4000);
                        self.shake_until = Some(now + Duration::from_millis(260));
                        self.play_sfx(SoundKind::BreakSoft);
                        self.show_bubble(BubbleState {
                            badge: i18n::tr(lang, "Маловато!", "Too short!").to_string(),
                            title: String::new(),
                            text: i18n::format_away_short(
                                away_idle_sec,
                                self.settings.min_break_min.max(1),
                                lang,
                            ),
                            color_swatch: None,
                            accent_border: Some(ColorF::rgb(248, 113, 113)),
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
            }
        } else if idle_sec >= idle_reset_sec {
            let was_reminded = self.break_reminded;
            self.active_work_sec = 0;
            self.break_reminded = false;
            self.break_escalated = false;
            self.break_reminded_at = None;
            self.snooze_until = None;
            self.bubbles.retain(|b| !b.is_break);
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
        } else {
            // Grumble if user stepped away briefly during an active break reminder, but returned before idle_reset_min
            if self.break_reminded
                && idle_sec < 2
                && self.prev_idle_sec >= 20
                && self.prev_idle_sec < idle_reset_sec
                && !self.settings.dnd
                && now.duration_since(self.last_short_break_grumble) >= Duration::from_secs(90)
            {
                self.last_short_break_grumble = now;
                let lang = self.lang();
                self.set_mood(CompanionMood::Angry, 3500);
                self.shake_until = Some(now + Duration::from_millis(220));
                self.show_bubble(BubbleState {
                    badge: i18n::tr(lang, "Не засчитано!", "Not enough!").to_string(),
                    title: String::new(),
                    text: i18n::format_idle_short_grumble(
                        self.prev_idle_sec,
                        self.settings.idle_reset_min.max(1),
                        lang,
                    ),
                    color_swatch: None,
                    accent_border: Some(ColorF::rgb(251, 191, 36)),
                    actions: Vec::new(),
                    copyable_text: None,
                    click_notif: None,
                    click_open_settings_tab: None,
                    click_open_hub_tab: None,
                    expires_at: Some(now + Duration::from_secs(5)),
                    is_break: false,
                });
            }

            if idle_sec < 60 && !self.settings.dnd {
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
        }
        self.prev_idle_sec = idle_sec;

        // Daily summary check
        if !self.settings.dnd
            && self.bubbles.is_empty()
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
            && self.bubbles.is_empty()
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

    /// Handles left-click poke on the pet body (when not dragged), matching v1.8.2 companion.ts.
    pub fn on_pet_poke(&mut self, wa: MonitorWorkArea) {
        let now = Instant::now();
        if self.strike_until.map(|u| now < u).unwrap_or(false)
            || self.eating_cursor_until.map(|u| now < u).unwrap_or(false)
            || self.glitch_until.map(|u| now < u).unwrap_or(false)
        {
            return;
        }
        let lang = self.lang();
        self.idle_scene = IdleSceneKind::None;
        self.play_sfx(SoundKind::Click);
        self.poke_times.push_back(now);
        while let Some(&front) = self.poke_times.front() {
            if now.duration_since(front) > Duration::from_secs(8) {
                self.poke_times.pop_front();
            } else {
                break;
            }
        }
        let streak = self.poke_times.len();

        if streak >= 8 && !self.break_reminded {
            self.poke_times.clear();
            self.trigger_punishment(wa);
            return;
        }
        let is_warning = streak >= 5;
        let is_spam = streak >= 3;
        let mood = if is_spam {
            CompanionMood::Angry
        } else {
            let moods = [
                CompanionMood::Angry,
                CompanionMood::Suspicious,
                CompanionMood::Bored,
                CompanionMood::Smug,
                CompanionMood::Angry,
            ];
            moods[(i18n::rand_u64() as usize) % moods.len()]
        };
        self.set_mood(mood, if is_spam { 3200 } else { 2400 });
        self.shake_until = Some(now + Duration::from_millis(if is_warning { 620 } else if is_spam { 520 } else { 340 }));
        let poke_parts = [
            ("💢", ColorF::rgb(248, 113, 113)),
            ("!", ColorF::rgb(251, 146, 60)),
            ("...", ColorF::rgb(148, 163, 184)),
            ("✦", ColorF::rgb(56, 189, 248)),
        ];
        let (psym, pcol) = poke_parts[(i18n::rand_u64() as usize) % poke_parts.len()];
        self.spawn_particle(psym, pcol);
        if !self.break_reminded {
            let text = if is_warning {
                i18n::pick_lang(lang, i18n::POKE_WARN_RU, i18n::POKE_WARN_EN)
            } else if is_spam {
                i18n::pick_lang(lang, i18n::POKE_SPAM_RU, i18n::POKE_SPAM_EN)
            } else {
                i18n::pick_lang(lang, i18n::POKE_RU, i18n::POKE_EN)
            };
            self.show_bubble(BubbleState {
                badge: String::new(),
                title: String::new(),
                text: text.to_string(),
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
                self.bubbles.insert(0, BubbleState {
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
                if self.bubbles.len() > 4 {
                    self.bubbles.truncate(4);
                }
                self.hud_needs_redraw = true;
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

    pub fn set_bubble_hovered(&mut self, hovered: bool) {
        if self.bubble_hovered == hovered {
            return;
        }
        self.bubble_hovered = hovered;
        let now = Instant::now();
        if hovered {
            self.bubbles_paused_rem.clear();
            for (idx, b) in self.bubbles.iter_mut().enumerate() {
                if let Some(exp) = b.expires_at.take() {
                    self.bubbles_paused_rem
                        .push((idx, exp.saturating_duration_since(now)));
                }
            }
        } else {
            let paused = std::mem::take(&mut self.bubbles_paused_rem);
            for (idx, rem) in paused {
                if let Some(b) = self.bubbles.get_mut(idx) {
                    let resume = rem.min(Duration::from_millis(2200)).max(Duration::from_millis(400));
                    b.expires_at = Some(now + resume);
                }
            }
        }
    }

    pub fn handle_hit_action(&mut self, action: HitAction) {
        let now = Instant::now();
        let lang = self.lang();
        match action {
            HitAction::BubbleArea(_) | HitAction::HubArea | HitAction::MiniPlayerArea | HitAction::HubResize(_) => {}
            HitAction::BubbleClose(idx) => self.clear_bubble_at(idx),
            HitAction::BubbleCopy(idx) => {
                if let Some(b) = self.bubbles.get(idx) {
                    if let Some(ref txt) = b.copyable_text {
                        let _ = crate::watcher::set_clipboard_text(txt);
                        self.copied_bubble = Some((idx, now + Duration::from_millis(1200)));
                        self.needs_redraw = true;
                    }
                }
            }
            HitAction::BubbleBodyClick(idx) => {
                if let Some(b) = self.bubbles.get(idx).cloned() {
                    if let Some((pid, app)) = b.click_notif {
                        let _ = crate::win_monitor::activate_notification_app(&pid, &app);
                        self.clear_bubble_at(idx);
                    } else if let Some(tab) = b.click_open_settings_tab {
                        self.bus.send(AppEvent::OpenSettings(Some(tab)));
                        self.clear_bubble_at(idx);
                    } else if let Some(htab) = b.click_open_hub_tab {
                        self.clear_bubble_at(idx);
                        self.hub_tab = htab;
                        self.hub_open = true;
                        self.hub_scroll = 0.0;
                        self.hud_needs_redraw = true;
                    }
                }
            }
            HitAction::BubbleAction(b_idx, id) => match id.as_str() {
                "break_done" => {
                    // Clicking "Я ушёл" on the break reminder starts the N-second grace countdown
                    // and then verifies real idle rest >= K minutes (grumbles if returned too early!).
                    self.clear_bubble_at(b_idx);
                    self.start_away_break();
                }
                "away_cancel" => {
                    self.toggle_away_break();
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
                    self.hud_needs_redraw = true;
                }
            }
            HitAction::HubNotifCopy(idx) => {
                if let Some(item) = self.notif_history.get(idx) {
                    let text = if item.title.is_empty() {
                        item.body.clone()
                    } else if item.body.is_empty() {
                        item.title.clone()
                    } else {
                        format!("{}: {}", item.title, item.body)
                    };
                    let _ = crate::watcher::set_clipboard_text(&text);
                    self.copied_notif = Some((idx, now + Duration::from_millis(1000)));
                    self.needs_redraw = true;
                }
            }
            HitAction::HubClipClick(idx) => {
                if let Some(item) = self.clip_history.get(idx) {
                    let _ = crate::watcher::set_clipboard_text(&item.text);
                    self.copied_clip = Some((idx, now + Duration::from_millis(420)));
                    self.needs_redraw = true;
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

    /// Renders only the 180x158 pixel-art stage into `self.skin_stage` (fast CPU blitting,
    /// no Direct2D/HWND needed). Returns `true` if the pet is currently in a sleep/DND state.
    pub fn render_skin_stage(&mut self) -> bool {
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

        let is_asleep = self.sleeping || self.settings.dnd;
        let eff_mood = if self.flying {
            if self.fly_impact_until.map(|u| now < u).unwrap_or(false) {
                CompanionMood::Dizzy
            } else {
                CompanionMood::Surprised
            }
        } else if self.file_drag_over {
            CompanionMood::Excited
        } else if self.break_reminded {
            self.mood
        } else if is_asleep && self.mood_until.is_none() {
            CompanionMood::Sleepy
        } else if self.mood_until.is_some() {
            self.mood
        } else if let Some(sm) = self.scene_mood {
            sm
        } else {
            self.mood
        };
        let (eff_gx, eff_gy) = if is_asleep && !self.file_drag_over {
            (0.0, 0.0)
        } else if let Some((sgx, sgy)) = self.scene_gaze {
            (sgx, sgy)
        } else {
            (self.gaze_x, self.gaze_y)
        };
        let eff_body_frame = if (is_asleep && !self.file_drag_over) || eff_mood == CompanionMood::Sleepy {
            "sleep"
        } else if eff_mood == CompanionMood::Angry || self.break_escalated {
            if ((vfx_time * 4.5) as i32) % 2 == 0 { "angry" } else { "bounce" }
        } else if let Some(sbf) = self.scene_body_frame {
            sbf
        } else if eff_mood == CompanionMood::Happy || eff_mood == CompanionMood::Excited {
            "happy"
        } else if ((vfx_time * 1.9) as i32) % 2 == 0 {
            "base"
        } else {
            "idle2"
        };

        let render_state = RenderState {
            mood: eff_mood,
            blink_stage: if is_asleep && !self.file_drag_over { 0 } else { self.blink_stage },
            talk_phase: self.talk_phase,
            gaze_x: eff_gx,
            gaze_y: eff_gy,
            bob_y: self.bob_y,
            shake_x: self.shake_x,
            walk_x: self.walk_x.round(),
            pupil_size: if eff_mood == CompanionMood::Surprised || eff_mood == CompanionMood::Excited || eff_mood == CompanionMood::Happy {
                "L"
            } else if eff_mood == CompanionMood::Focus || eff_mood == CompanionMood::Suspicious || eff_mood == CompanionMood::Angry {
                "S"
            } else {
                "M"
            },
            body_frame: eff_body_frame,
            idle_scene: if is_asleep { IdleSceneKind::None } else { self.idle_scene },
            scene_progress: scene_p,
            butterfly_pos: self.butterfly_pos,
            stroll_dir: self.walk_dir,
            blush_alpha: if eff_mood == CompanionMood::Heart { 0.85 } else { self.scene_blush },
            glitch_intensity: glitch,
            petting_level: 0.0,
            vfx_time,
            show_shadow: !self.dragging,
            show_pillow: is_asleep || self.idle_scene == IdleSceneKind::NapPillow,
            docked_floor: self.settings.dock_to_taskbar && !self.dragging && !self.flying && !self.gravity_dropping,
            prefer_left: self.prefer_left,
            activity: if is_asleep { "idle".to_string() } else { self.activity.activity.clone() },
            is_typing: !is_asleep && self.activity.is_typing,
            is_music: !is_asleep && self.activity.is_music,
            is_watching: !is_asleep && self.activity.is_watching,
            is_cleaning: !is_asleep && self.activity.is_cleaning,
            is_in_call: !is_asleep && self.activity.is_in_call,
            eating_cursor: self.eating_cursor_until.map(|u| now < u).unwrap_or(false),
            fly_vel: if self.flying {
                let norm_s = 1100.0 * self.dpi_scale.max(1.0);
                Some([(self.fly_vx / norm_s).clamp(-1.0, 1.0), (self.fly_vy / norm_s).clamp(-1.0, 1.0)])
            } else {
                None
            },
            is_watching_task: !is_asleep && self.watcher_status.active,
            anim_frame: self.anim_frame,
            show_headphones: !is_asleep && (self.activity.is_music || self.activity.activity == "music" || self.activity.activity == "gaming"),
            audio_bands: if is_asleep { [0.0; 5] } else { self.audio_bands },
            equipped_accessory: self.achievements.equipped_accessory.clone(),
        };

        render_skin(&mut self.skin_stage, &self.compiled_skin, &render_state);
        is_asleep
    }

    pub fn trigger_remote_shake(&mut self) {
        let now = Instant::now();
        let lang = self.lang();
        self.shake_until = Some(now + Duration::from_millis(650));
        self.set_mood(CompanionMood::Dizzy, 4000);
        self.play_sfx(SoundKind::Click);
        self.spawn_particle("💫", ColorF::rgb(250, 204, 21));
        self.show_bubble(BubbleState {
            badge: i18n::tr(lang, "Укачало!", "So Dizzy!").to_string(),
            title: String::new(),
            text: i18n::pick_lang(lang, i18n::DIZZY_RU, i18n::DIZZY_EN).to_string(),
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

    pub fn build_remote_state_json(&self) -> String {
        let now = Instant::now();
        let lang = self.lang();
        let is_asleep = self.sleeping || self.settings.dnd;
        let skin_accent = self
            .compiled_skin
            .skin
            .accent
            .clone()
            .unwrap_or_else(|| "#50a8eb".to_string());

        let bubbles: Vec<serde_json::Value> = self
            .bubbles
            .iter()
            .enumerate()
            .map(|(idx, b)| {
                let style = match b.style() {
                    BubbleStyle::Normal => "normal",
                    BubbleStyle::Escalated => "escalated",
                    BubbleStyle::Achievement => "achievement",
                    BubbleStyle::Bsod => "bsod",
                };
                let accent_hex = b.accent_border.map(|c| {
                    format!(
                        "#{:02x}{:02x}{:02x}",
                        (c.r * 255.0).round() as u8,
                        (c.g * 255.0).round() as u8,
                        (c.b * 255.0).round() as u8
                    )
                });
                let actions: Vec<serde_json::Value> = b
                    .actions
                    .iter()
                    .map(|a| {
                        serde_json::json!({
                            "id": a.id,
                            "label": a.label,
                            "primary": a.primary,
                        })
                    })
                    .collect();
                let copied = self
                    .copied_bubble
                    .map(|(ci, until)| ci == idx && now < until)
                    .unwrap_or(false);
                let clickable = b.click_notif.is_some()
                    || b.click_open_settings_tab.is_some()
                    || b.click_open_hub_tab.is_some();
                serde_json::json!({
                    "index": idx,
                    "badge": b.badge,
                    "title": b.title,
                    "text": b.text,
                    "style": style,
                    "colorSwatch": b.color_swatch,
                    "accentBorder": accent_hex,
                    "actions": actions,
                    "copyableText": b.copyable_text,
                    "clickable": clickable,
                    "isBreak": b.is_break,
                    "copied": copied,
                })
            })
            .collect();

        let hud_rows: Vec<serde_json::Value> = if self.settings.sys_monitor_enabled
            && has_any_enabled_metric(&self.settings.sys_monitor_metrics)
        {
            build_hud_rows(
                self.last_sys_metrics.as_ref(),
                &self.settings.sys_monitor_metrics,
                lang,
                false,
            )
            .into_iter()
            .map(|r| {
                let lvl = match r.level {
                    LevelClass::Ok => "ok",
                    LevelClass::Warn => "warn",
                    LevelClass::Crit => "crit",
                    LevelClass::Good => "good",
                };
                serde_json::json!({
                    "label": r.label,
                    "pct": r.pct,
                    "value": r.value,
                    "level": lvl,
                    "isBar": r.is_bar,
                })
            })
            .collect()
        } else {
            Vec::new()
        };

        let particles: Vec<serde_json::Value> = self
            .particles
            .iter()
            .map(|p| {
                let age_ms = now.duration_since(p.born).as_millis() as u64;
                let color_hex = format!(
                    "#{:02x}{:02x}{:02x}",
                    (p.color.r * 255.0).round() as u8,
                    (p.color.g * 255.0).round() as u8,
                    (p.color.b * 255.0).round() as u8
                );
                serde_json::json!({
                    "sym": p.sym,
                    "color": color_hex,
                    "xOffset": (p.x_offset * 100.0).round() / 100.0,
                    "ageMs": (age_ms / 40) * 40,
                })
            })
            .collect();

        let bands: [u8; 5] = [
            (self.audio_bands[0].clamp(0.0, 1.0) * 100.0).round() as u8,
            (self.audio_bands[1].clamp(0.0, 1.0) * 100.0).round() as u8,
            (self.audio_bands[2].clamp(0.0, 1.0) * 100.0).round() as u8,
            (self.audio_bands[3].clamp(0.0, 1.0) * 100.0).round() as u8,
            (self.audio_bands[4].clamp(0.0, 1.0) * 100.0).round() as u8,
        ];

        serde_json::json!({
            "type": "state",
            "lang": self.settings.language,
            "pcDarkTheme": self.is_dark_theme(),
            "skinId": self.settings.active_skin_id,
            "skinName": self.compiled_skin.skin.name,
            "skinAccent": skin_accent,
            "sleeping": is_asleep,
            "dnd": self.settings.dnd,
            "awayActive": self.away_started_at.is_some(),
            "soundMode": self.settings.remote_display_sound,
            "miniPlayerEnabled": self.settings.mini_player_enabled,
            "sysMonitorEnabled": self.settings.sys_monitor_enabled,
            "activity": {
                "kind": self.activity.activity,
                "appName": self.activity.app_name,
                "isTyping": self.activity.is_typing,
                "isMusic": self.activity.is_music,
                "isWatching": self.activity.is_watching,
                "isInCall": self.activity.is_in_call,
                "hasMediaSession": self.activity.has_media_session,
                "mediaPlaying": self.activity.media_playing,
                "mediaTitle": self.activity.media_title,
                "mediaArtist": self.activity.media_artist,
            },
            "audioBands": bands,
            "bubbles": bubbles,
            "hudRows": hud_rows,
            "particles": particles,
            "notifCount": self.notif_history.len(),
            "clipCount": self.clip_history.len(),
        })
        .to_string()
    }

    pub fn build_remote_skin_sync_json(&self) -> String {
        serde_json::json!({
            "type": "skin_sync",
            "skinId": self.settings.active_skin_id,
            "skinName": self.compiled_skin.skin.name,
            "equippedAccessory": self.achievements.equipped_accessory,
            "skinJson": &*self.compiled_skin.skin,
        })
        .to_string()
    }

    pub fn build_remote_hub_json(&self) -> String {
        let now = Instant::now();
        let lang_str = self.settings.language.as_str();

        let notifs: Vec<serde_json::Value> = self
            .notif_history
            .iter()
            .enumerate()
            .map(|(idx, n)| {
                let copied = self
                    .copied_notif
                    .map(|(ci, u)| ci == idx && now < u)
                    .unwrap_or(false);
                serde_json::json!({
                    "index": idx,
                    "appName": n.app_name,
                    "title": n.title,
                    "body": n.body,
                    "timeStr": n.time_str,
                    "copied": copied,
                })
            })
            .collect();

        let clips: Vec<serde_json::Value> = self
            .clip_history
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                let copied = self
                    .copied_clip
                    .map(|(ci, u)| ci == idx && now < u)
                    .unwrap_or(false);
                serde_json::json!({
                    "index": idx,
                    "text": c.text,
                    "timeStr": c.time_str,
                    "copied": copied,
                })
            })
            .collect();

        let today = &self.daily_stats.data.today;
        let history: Vec<serde_json::Value> = self
            .daily_stats
            .data
            .history
            .iter()
            .take(7)
            .map(|d| {
                serde_json::json!({
                    "date": crate::daily_stats::format_day_label(&d.date, lang_str),
                    "workSec": d.work_sec,
                    "workText": format_duration(d.work_sec, lang_str),
                    "restSec": d.rest_sec,
                    "restText": format_duration(d.rest_sec, lang_str),
                    "breaks": d.breaks,
                })
            })
            .collect();

        let top_typing: Vec<serde_json::Value> = self
            .daily_stats
            .data
            .top_typing
            .iter()
            .map(|r| {
                serde_json::json!({
                    "cpm": r.cpm,
                    "keys": r.keys,
                    "durationSec": (r.duration_ms + 500) / 1000,
                    "timeStr": format_epoch_ms_short(r.at, lang_str),
                })
            })
            .collect();

        serde_json::json!({
            "type": "hub",
            "notifs": notifs,
            "clips": clips,
            "stats": {
                "workSec": today.work_sec,
                "workText": format_duration(today.work_sec, lang_str),
                "restSec": today.rest_sec,
                "restText": format_duration(today.rest_sec, lang_str),
                "breaks": today.breaks,
                "activeWorkMin": self.active_work_sec / 60,
                "breakIntervalMin": self.settings.break_interval_min,
                "history": history,
            },
            "typing": {
                "todayAvgCpm": avg_cpm(today),
                "todayBestCpm": today.best_cpm,
                "todaySessions": today.typing_sessions,
                "top": top_typing,
            },
        })
        .to_string()
    }

    /// Renders the complete `main` companion window (pet + bubble OR Pixel Hub + mini-player)
    /// into `surf` and populates `self.hit_zones`.
    pub fn render_main(&mut self, ctx: &D2dContext, surf: &mut LayeredSurface) {
        self.hit_zones.clear();
        let sc = self.effective_scale() as f32 * self.dpi_scale;
        let w = surf.width as f32;
        let h = surf.height as f32;
        let now = Instant::now();
        let is_asleep = self.render_skin_stage();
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
            !is_asleep && (self.activity.is_music || self.activity.activity == "music" || self.activity.activity == "gaming"),
        ) as f32;
        let head_top_px = (pet_y + head_top_v * px_scale).round();

        surf.begin_draw();

        // 1. Draw pet sprite (+ exact v1.8.2 `.pet-wrap.drop-target` cyan Gaussian glow & scale(1.05) on file hover!)
        if self.drop_glow > 0.001 {
            let gt = self.drop_glow * self.drop_glow * (3.0 - 2.0 * self.drop_glow);
            let scale_mul = 1.0 + 0.05 * gt;
            let eff_w = draw_w * scale_mul;
            let eff_h = draw_h * scale_mul;
            let eff_x = pet_x - (eff_w - draw_w) * 0.5;
            let eff_y = pet_y - (eff_h - draw_h) * 0.5;

            let (gw, gh, pad, glow_buf) = build_drop_target_glow(&self.pbgra_buf, STAGE_W, STAGE_H, gt);
            let pad_px = (pad * 2) as f32 * (eff_w / STAGE_W as f32);
            surf.draw_pbgra_linear(
                gw as u32,
                gh as u32,
                &glow_buf,
                eff_x - pad_px,
                eff_y - pad_px,
                eff_w + pad_px * 2.0,
                eff_h + pad_px * 2.0,
                1.0,
            );
            surf.draw_pbgra_nearest(
                STAGE_W as u32,
                STAGE_H as u32,
                &self.pbgra_buf,
                eff_x,
                eff_y,
                eff_w,
                eff_h,
                1.0,
            );
        } else {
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
        }

        // 1b. Draw floating particles above pet (exact .particle @keyframes floatUp 1.3s from companion.css!)
        if !self.particles.is_empty() {
            let d = self.dpi_scale;
            if let Ok(pfmt) = ctx.make_text_format("Segoe UI", 14.0 * d, true, false, TextAlign::Center, true, false) {
                for pt in &self.particles {
                    let p = (now.duration_since(pt.born).as_secs_f32() / 1.3).clamp(0.0, 1.0);
                    let alpha = if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 };
                    let rise = (6.0 - 40.0 * p) * d;
                    let px = w * 0.5 + pt.x_offset * draw_w - 16.0 * d;
                    let py = head_top_px + rise - 12.0 * d;
                    let sh_col = ColorF { r: 0.0, g: 0.0, b: 0.0, a: alpha * 0.55 };
                    let fg_col = ColorF { a: pt.color.a * alpha, ..pt.color };
                    surf.draw_text(&pt.sym, &pfmt, px, py + 2.0 * d, 32.0 * d, 24.0 * d, sh_col);
                    surf.draw_text(&pt.sym, &pfmt, px, py, 32.0 * d, 24.0 * d, fg_col);
                }
            }
        }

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
        let card_shadow = ColorF::rgba(0, 0, 0, 158);
        let text_primary = ColorF::rgb(241, 245, 249);
        let text_muted = ColorF::rgb(148, 163, 184);
        let accent = ColorF::rgb(125, 211, 252);

        self.hub_rect = None;

        // 2. Draw either Pixel Hub OR Stacked Speech Bubbles OR Hover Mini-Player above head
        if self.hub_open {
            self.draw_pixel_hub(
                ctx,
                surf,
                w,
                head_top_px,
                card_bg,
                card_border,
                card_shadow,
                text_primary,
                text_muted,
                accent,
            );
        } else {
            let radial_active = self.is_radial_active();
            let visible_bubbles: Vec<(usize, BubbleState)> = self
                .bubbles
                .iter()
                .enumerate()
                .filter(|(_, b)| !radial_active || b.is_break)
                .map(|(i, b)| (i, b.clone()))
                .collect();

            if !visible_bubbles.is_empty() {
                let d = self.dpi_scale;
                let stack_gap = (8.0 * d).round();
                let mut cur_anchor_bottom = head_top_px;
                for (vis_pos, (orig_idx, b)) in visible_bubbles.iter().enumerate() {
                    let show_tail = vis_pos == 0;
                    if let Some(card_top_y) = self.draw_speech_bubble(
                        ctx,
                        surf,
                        *orig_idx,
                        b,
                        w,
                        cur_anchor_bottom,
                        show_tail,
                        card_bg,
                        b.accent_border.unwrap_or(card_border),
                        text_primary,
                        text_muted,
                        accent,
                    ) {
                        cur_anchor_bottom = card_top_y - stack_gap;
                        if cur_anchor_bottom <= self.overlay_min_y() + 44.0 * d {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            } else if self.is_mini_player_visible() {
                // Hover Mini-Player stays visible even when hovering pet (permanent media control!)
                self.draw_mini_player(
                    ctx,
                    surf,
                    w,
                    head_top_px,
                    card_bg,
                    card_border,
                    card_shadow,
                    text_primary,
                );
            }
        }

        self.needs_redraw = false;
    }

    fn is_hovered(&self, r: UiRect) -> bool {
        self.cursor_local.map(|(cx, cy)| r.contains(cx, cy)).unwrap_or(false)
    }

    /// Minimum window-local Y for overlays so cards NEVER clip above the top edge of the monitor.
    fn overlay_min_y(&self) -> f32 {
        let d = self.dpi_scale;
        let mon_top = self.last_wa.work.y as f32;
        (mon_top - self.win_y as f32 + 8.0 * d).max(6.0 * d)
    }

    /// Computes horizontal shift & visible width limit so overlays NEVER clip off screen edges
    /// (exact match to companion.ts `updateOverlayPlacement`).
    fn overlay_x_and_max_w(&self, win_w: f32, box_w: f32) -> (f32, f32) {
        let d = self.dpi_scale;
        let margin = (10.0 * d).round();
        let pad_win = (8.0 * d).round();
        let mon_left = self.last_wa.work.x as f32;
        let mon_right = if self.last_wa.work.w > 0 {
            (self.last_wa.work.x + self.last_wa.work.w) as f32
        } else {
            self.win_x as f32 + win_w
        };
        let visible_left = (self.win_x as f32 + pad_win).max(mon_left + margin);
        let visible_right = (self.win_x as f32 + win_w - pad_win).min(mon_right - margin);
        let max_vis_w = (visible_right - visible_left).max(180.0 * d);

        let w = box_w.min(win_w - pad_win * 2.0);
        let centered_x = (win_w - w) * 0.5;
        let screen_left = self.win_x as f32 + centered_x;
        let screen_right = screen_left + w;
        let mut shift = 0.0f32;
        if screen_right > mon_right - margin {
            shift = (mon_right - margin) - screen_right;
        } else if screen_left < mon_left + margin {
            shift = (mon_left + margin) - screen_left;
        }
        let max_shift = ((win_w - w) * 0.5 - pad_win).max(0.0);
        shift = shift.clamp(-max_shift, max_shift);
        ((centered_x + shift).round(), max_vis_w)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_speech_bubble(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        bubble_idx: usize,
        b: &BubbleState,
        win_w: f32,
        anchor_bottom_px: f32,
        show_tail: bool,
        bg: ColorF,
        border: ColorF,
        text_primary: ColorF,
        text_muted: ColorF,
        accent: ColorF,
    ) -> Option<f32> {
        let d = self.dpi_scale;
        let base_fs = (self.settings.bubble_font_size.clamp(10, 22) as f32) * d;
        let font_sz = base_fs * 0.94;
        let badge_sz = base_fs * 0.82;
        let btn_fs = base_fs * 0.88;
        let pad_x = (11.0 * d).round();
        let pad_t = (9.0 * d).round();
        let pad_b = (10.0 * d).round();
        let b2 = (2.0 * d).round();
        let card_w = (win_w * 0.48).clamp(190.0 * d, win_w - 16.0 * d).round();
        let inner_w = card_w - pad_x * 2.0;

        let Ok(fmt_badge) = ctx.make_text_format("Consolas", badge_sz, true, false, TextAlign::Left, true, false) else {
            return None;
        };
        let Ok(fmt_title) = ctx.make_text_format("Consolas", font_sz, true, false, TextAlign::Left, false, true) else {
            return None;
        };
        let Ok(fmt_body) = ctx.make_text_format("Consolas", font_sz, false, true, TextAlign::Left, false, true) else {
            return None;
        };
        let Ok(fmt_btn) = ctx.make_text_format("Consolas", btn_fs, true, false, TextAlign::Center, true, false) else {
            return None;
        };

        let has_header = !b.badge.is_empty();
        let btn_sz = (base_fs * 1.35).max(22.0 * d).round();
        let header_h = if has_header { btn_sz.max(22.0 * d) } else { 0.0 };
        let header_gap = if has_header { (6.0 * d).round() } else { 0.0 };
        let title_h = if b.title.is_empty() {
            0.0
        } else {
            ctx.measure_text(&b.title, &fmt_title, inner_w, 56.0 * d).1 + 4.0 * d
        };
        let swatch_w = if b.color_swatch.is_some() { (31.0 * d).round() } else { 0.0 };
        let line_h_est = font_sz * 1.32;
        let max_body_h = (line_h_est * 4.2).max(48.0 * d);
        let body_h = ctx
            .measure_text(&b.text, &fmt_body, (inner_w - swatch_w).max(60.0), max_body_h)
            .1
            .min(max_body_h)
            .max(line_h_est);
        let actions_h = if b.actions.is_empty() {
            0.0
        } else {
            (9.0 * d + btn_fs * 1.1 + 18.0 * d).round()
        };

        let min_y = self.overlay_min_y();
        let bottom_gap = if show_tail { 6.0 * d } else { 0.0 };
        let avail_h = anchor_bottom_px - bottom_gap - min_y;
        let natural_h = (pad_t + header_h + header_gap + title_h + body_h + actions_h + pad_b).round();
        if !show_tail && avail_h < natural_h.min(64.0 * d) {
            return None;
        }
        let card_h = natural_h.min(avail_h.max(52.0 * d)).round();
        let (card_x, _) = self.overlay_x_and_max_w(win_w, card_w);
        let card_y = (anchor_bottom_px - bottom_gap - card_h).max(min_y).round();
        let card_rect = UiRect {
            x: card_x,
            y: card_y,
            w: card_w,
            h: card_h,
        };

        let clickable = b.click_notif.is_some()
            || b.click_open_settings_tab.is_some()
            || b.click_open_hub_tab.is_some();
        let card_hovered = clickable && self.is_hovered(card_rect);
        let bstyle = b.style();
        let no_shadow = ColorF::rgba(0, 0, 0, 0);
        let (eff_bg, eff_border, badge_fg, badge_bg, badge_bdr) = match bstyle {
            BubbleStyle::Bsod => (
                ColorF::rgb(12, 61, 153),
                ColorF::rgb(147, 197, 253),
                ColorF::rgb(255, 255, 255),
                ColorF::rgb(29, 78, 216),
                ColorF::rgb(147, 197, 253),
            ),
            BubbleStyle::Escalated => (
                bg,
                ColorF::rgb(248, 113, 113),
                ColorF::rgb(252, 165, 165),
                ColorF::rgb(44, 20, 28),
                ColorF::rgba(248, 113, 113, 153),
            ),
            BubbleStyle::Achievement => (
                if card_hovered { ColorF::rgb(29, 26, 16) } else { bg },
                if card_hovered { ColorF::rgb(253, 224, 71) } else { ColorF::rgb(251, 191, 36) },
                ColorF::rgb(253, 230, 138),
                ColorF::rgb(43, 33, 14),
                ColorF::rgba(251, 191, 36, 166),
            ),
            BubbleStyle::Normal => (
                if card_hovered { ColorF::rgb(21, 30, 48) } else { bg },
                if card_hovered { ColorF::rgb(125, 211, 252) } else { border },
                accent,
                ColorF::rgb(23, 37, 61),
                ColorF::rgba(56, 189, 248, 115),
            ),
        };

        surf.draw_pixel_card(
            card_x,
            card_y,
            card_w,
            card_h,
            eff_bg,
            eff_border,
            no_shadow,
            if show_tail { Some(win_w * 0.5) } else { None },
            false,
            d,
        );

        // Register base BubbleArea first so buttons pushed later take priority
        self.hit_zones.push(HitZone {
            rect: card_rect,
            action: if clickable {
                HitAction::BubbleBodyClick(bubble_idx)
            } else {
                HitAction::BubbleArea(bubble_idx)
            },
        });

        let mut cy = card_y + pad_t;
        if has_header {
            let badge_max_w = (inner_w - btn_sz * 2.0 - 14.0 * d).max(40.0 * d);
            let badge_tw = ctx.measure_text(&b.badge, &fmt_badge, badge_max_w, header_h).0;
            let badge_w = (badge_tw + 14.0 * d).clamp(36.0 * d, badge_max_w).round();
            let badge_h = (badge_sz + 8.0 * d).min(header_h).round();
            let badge_y = cy + ((header_h - badge_h) * 0.5).floor();
            surf.fill_rect(card_x + pad_x, badge_y, badge_w, badge_h, badge_bg);
            surf.stroke_rect(card_x + pad_x, badge_y, badge_w, badge_h, b2, badge_bdr);
            surf.draw_text(
                &b.badge,
                &fmt_badge,
                card_x + pad_x + 7.0 * d,
                badge_y,
                (badge_w - 12.0 * d).max(8.0),
                badge_h,
                badge_fg,
            );

            let close_rect = UiRect {
                x: (card_x + card_w - pad_x - btn_sz).round(),
                y: cy,
                w: btn_sz,
                h: btn_sz,
            };
            let close_hov = self.is_hovered(close_rect);
            let icon_px = (10.0 * d).round();
            surf.fill_rect(
                close_rect.x,
                close_rect.y,
                close_rect.w,
                close_rect.h,
                if close_hov { ColorF::rgb(40, 54, 78) } else { ColorF::rgb(30, 41, 59) },
            );
            surf.fill_rect(
                close_rect.x + b2,
                close_rect.y + close_rect.h - b2 * 2.0,
                close_rect.w - b2 * 2.0,
                b2,
                ColorF::rgba(0, 0, 0, 102),
            );
            surf.stroke_rect(
                close_rect.x,
                close_rect.y,
                close_rect.w,
                close_rect.h,
                b2,
                if close_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(51, 65, 85) },
            );
            surf.draw_pixel_close_icon(
                close_rect.x,
                close_rect.y,
                close_rect.w,
                close_rect.h,
                icon_px,
                if close_hov { ColorF::rgb(255, 255, 255) } else { text_muted },
            );
            self.hit_zones.push(HitZone {
                rect: close_rect,
                action: HitAction::BubbleClose(bubble_idx),
            });

            if b.copyable_text.is_some() {
                let copy_rect = UiRect {
                    x: (close_rect.x - btn_sz - 5.0 * d).round(),
                    y: close_rect.y,
                    w: btn_sz,
                    h: btn_sz,
                };
                let copied = self
                    .copied_bubble
                    .map(|(ci, u)| ci == bubble_idx && Instant::now() < u)
                    .unwrap_or(false);
                let copy_hov = self.is_hovered(copy_rect);
                let cbg = if copied {
                    ColorF::rgb(20, 83, 45)
                } else if copy_hov {
                    ColorF::rgb(40, 54, 78)
                } else {
                    ColorF::rgb(30, 41, 59)
                };
                let cbdr = if copied {
                    ColorF::rgb(74, 222, 128)
                } else if copy_hov {
                    ColorF::rgb(125, 211, 252)
                } else {
                    ColorF::rgb(51, 65, 85)
                };
                let cfg = if copied {
                    ColorF::rgb(134, 239, 172)
                } else if copy_hov {
                    ColorF::rgb(255, 255, 255)
                } else {
                    text_muted
                };
                surf.fill_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, cbg);
                surf.fill_rect(
                    copy_rect.x + b2,
                    copy_rect.y + copy_rect.h - b2 * 2.0,
                    copy_rect.w - b2 * 2.0,
                    b2,
                    ColorF::rgba(0, 0, 0, 102),
                );
                surf.stroke_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, b2, cbdr);
                if copied {
                    surf.draw_pixel_check_icon(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, icon_px, cfg);
                } else {
                    surf.draw_pixel_copy_icon(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, icon_px, cfg);
                }
                self.hit_zones.push(HitZone {
                    rect: copy_rect,
                    action: HitAction::BubbleCopy(bubble_idx),
                });
            }

            cy += header_h + header_gap;
        }

        if !b.title.is_empty() {
            surf.draw_text(&b.title, &fmt_title, card_x + pad_x, cy, inner_w, title_h, text_primary);
            cy += title_h;
        }

        if let Some(ref hex) = b.color_swatch {
            if let Some(sw) = ColorF::from_hex(hex) {
                let sw_sz = (22.0 * d).round();
                surf.fill_rect(card_x + pad_x - b2, cy - b2, sw_sz + b2 * 2.0, sw_sz + b2 * 2.0, ColorF::rgb(7, 11, 19));
                surf.fill_rect(card_x + pad_x, cy, sw_sz, sw_sz, sw);
                surf.stroke_rect(card_x + pad_x, cy, sw_sz, sw_sz, b2, ColorF::rgb(241, 245, 249));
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
        cy += body_h + (9.0 * d).round();

        // Action buttons row (.btn-primary #38bdf8 / .btn-ghost #1e293b)
        if !b.actions.is_empty() {
            let gap = (7.0 * d).round();
            let total_avail = (inner_w - gap * ((b.actions.len().saturating_sub(1)) as f32)).max(40.0);
            let bh = (btn_fs * 1.1 + 14.0 * d).round();
            let nat_ws: Vec<f32> = b
                .actions
                .iter()
                .map(|act| ctx.measure_text(&act.label, &fmt_btn, inner_w, bh).0 + 14.0 * d)
                .collect();
            let nat_sum: f32 = nat_ws.iter().sum::<f32>().max(1.0);
            let mut bx = card_x + pad_x;
            for (i, act) in b.actions.iter().enumerate() {
                let bw = if b.actions.len() == 1 {
                    total_avail
                } else {
                    (total_avail * (nat_ws[i] / nat_sum)).floor().max(48.0 * d)
                };
                let r = UiRect { x: bx, y: cy, w: bw, h: bh };
                let hov = self.is_hovered(r);
                if act.primary {
                    surf.fill_rect(
                        bx,
                        cy,
                        bw,
                        bh,
                        if hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(56, 189, 248) },
                    );
                    surf.fill_rect(bx + b2, cy + bh - b2 * 2.0, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgb(2, 132, 199));
                    surf.fill_rect(bx + b2, cy + b2, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgba(255, 255, 255, 90));
                    surf.stroke_rect(
                        bx,
                        cy,
                        bw,
                        bh,
                        b2,
                        if hov { ColorF::rgb(224, 242, 254) } else { ColorF::rgb(186, 230, 253) },
                    );
                    surf.draw_text(&act.label, &fmt_btn, bx, cy, bw, bh, ColorF::rgb(7, 16, 31));
                } else {
                    surf.fill_rect(
                        bx,
                        cy,
                        bw,
                        bh,
                        if hov { ColorF::rgb(40, 54, 78) } else { ColorF::rgb(30, 41, 59) },
                    );
                    surf.fill_rect(bx + b2, cy + bh - b2 * 2.0, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgba(0, 0, 0, 115));
                    surf.fill_rect(bx + b2, cy + b2, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgba(255, 255, 255, 20));
                    surf.stroke_rect(
                        bx,
                        cy,
                        bw,
                        bh,
                        b2,
                        if hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(51, 65, 85) },
                    );
                    surf.draw_text(&act.label, &fmt_btn, bx, cy, bw, bh, text_primary);
                }
                self.hit_zones.push(HitZone {
                    rect: r,
                    action: HitAction::BubbleAction(bubble_idx, act.id.clone()),
                });
                bx += bw + gap;
            }
        }
        Some(card_y)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_hub(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        win_w: f32,
        head_top_px: f32,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
        text_muted: ColorF,
        accent: ColorF,
    ) {
        let d = self.dpi_scale;
        let lang = self.lang();
        let now = Instant::now();
        let b2 = (2.0 * d).round();
        let b1 = (1.0 * d).round();
        let base_fs = (self.settings.bubble_font_size.clamp(10, 22) as f32) * d;

        // Exact companion.ts default & saved Hub sizing
        let scale_clamped = self.effective_scale().clamp(0.85, 1.45) as f32;
        let default_w_css = (260.0 * scale_clamped).round();
        let default_h_css = (215.0 * scale_clamped).round();
        let desired_w = (self.settings.hub_width.map(|v| v as f32).unwrap_or(default_w_css)) * d;
        let desired_h = (self.settings.hub_height.map(|v| v as f32).unwrap_or(default_h_css)) * d;

        let min_y = self.overlay_min_y();
        let (_, max_vis_w) = self.overlay_x_and_max_w(win_w, desired_w);
        let max_w = (win_w * 0.96).min(max_vis_w).max(180.0 * d);
        let avail_h = (head_top_px - min_y - 6.0 * d).max(130.0 * d);
        let max_h = (head_top_px - 14.0 * d).min(avail_h).max(130.0 * d);
        let card_w = desired_w.clamp(180.0 * d, max_w).round();
        let card_h = desired_h.clamp(130.0 * d, max_h).round();
        let (card_x, _) = self.overlay_x_and_max_w(win_w, card_w);
        let card_y = (head_top_px - card_h - 6.0 * d).max(min_y).round();

        let card_rect = UiRect {
            x: card_x,
            y: card_y,
            w: card_w,
            h: card_h,
        };
        self.hub_rect = Some(card_rect);

        let card_border = if self.hub_resizing.is_some() {
            ColorF::rgb(125, 211, 252)
        } else {
            border
        };

        surf.draw_pixel_card(
            card_x,
            card_y,
            card_w,
            card_h,
            bg,
            card_border,
            shadow,
            Some(win_w * 0.5),
            false,
            d,
        );

        // Base HubArea zone so clicking empty padding inside Hub never drags the pet
        self.hit_zones.push(HitZone {
            rect: card_rect,
            action: HitAction::HubArea,
        });

        let pad_x = (8.0 * d).round();
        let pad_y = (7.0 * d).round();
        let gap = (6.0 * d).round();
        let inner_x = card_x + pad_x;
        let inner_w = (card_w - pad_x * 2.0).max(120.0);

        // Typography matching companion.css 1-to-1 (Consolas with exact calc(--bubble-font-size * factor))
        let fs_tab = base_fs * 0.88;
        let fs_meta = base_fs * 0.82;
        let fs_text = base_fs * 0.94;
        let fs_empty = base_fs * 0.92;
        let fs_footer = base_fs * 0.84;
        let fs_sec = base_fs * 0.80;
        let fs_stat = base_fs * 0.88;

        let Ok(fmt_tab) = ctx.make_text_format("Consolas", fs_tab, true, false, TextAlign::Center, true, false) else { return; };
        let Ok(fmt_meta_l) = ctx.make_text_format("Consolas", fs_meta, true, false, TextAlign::Left, true, false) else { return; };
        let Ok(fmt_meta_r) = ctx.make_text_format("Consolas", fs_meta, false, true, TextAlign::Right, true, false) else { return; };
        let Ok(fmt_text) = ctx.make_text_format("Consolas", fs_text, false, false, TextAlign::Left, false, true) else { return; };
        let Ok(fmt_empty) = ctx.make_text_format("Consolas", fs_empty, false, false, TextAlign::Center, false, true) else { return; };
        let Ok(fmt_footer) = ctx.make_text_format("Consolas", fs_footer, true, false, TextAlign::Center, true, false) else { return; };
        let Ok(fmt_sec) = ctx.make_text_format("Consolas", fs_sec, true, false, TextAlign::Left, true, false) else { return; };
        let Ok(fmt_stat_l) = ctx.make_text_format("Consolas", fs_stat, false, false, TextAlign::Left, true, false) else { return; };
        let Ok(fmt_stat_r) = ctx.make_text_format("Consolas", fs_stat, true, false, TextAlign::Right, true, false) else { return; };

        // --- 1. Header: flex-wrap tabs + square pixel × button ---
        let notifs_lbl = if self.notif_history.is_empty() {
            i18n::tr(lang, "Уведы", "Alerts").to_string()
        } else {
            format!("{} ({})", i18n::tr(lang, "Уведы", "Alerts"), self.notif_history.len())
        };
        let clip_lbl = if self.clip_history.is_empty() {
            i18n::tr(lang, "Буфер", "Clipboard").to_string()
        } else {
            format!("{} ({})", i18n::tr(lang, "Буфер", "Clipboard"), self.clip_history.len())
        };
        let stats_lbl = i18n::tr(lang, "Статистика", "Stats").to_string();
        let typing_lbl = i18n::tr(lang, "Печать", "Typing").to_string();

        let tab_specs = [
            (HubTab::Notifs, notifs_lbl),
            (HubTab::Clip, clip_lbl),
            (HubTab::Stats, stats_lbl),
            (HubTab::Typing, typing_lbl),
        ];

        let close_sz = (base_fs * 1.35).max(22.0 * d).round();
        let tabs_area_w = (inner_w - close_sz - gap).max(80.0);
        let tab_gap = (4.0 * d).round();
        let tab_pad_x = (6.0 * d).round();
        let tab_h = (fs_tab * 1.2 + 8.0 * d + b2 * 2.0).max(close_sz).round();

        // Measure natural width of each tab and flex-wrap into rows (exact CSS flex: 1 1 auto; flex-wrap: wrap)
        let nat_ws: Vec<f32> = tab_specs
            .iter()
            .map(|(_, lbl)| (ctx.measure_text(lbl, &fmt_tab, tabs_area_w, tab_h).0 + tab_pad_x * 2.0 + b2 * 2.0).ceil())
            .collect();

        let mut tab_rows: Vec<Vec<usize>> = Vec::new();
        let mut cur_row: Vec<usize> = Vec::new();
        let mut cur_w = 0.0f32;
        for (i, &nw) in nat_ws.iter().enumerate() {
            let add_w = if cur_row.is_empty() { nw } else { tab_gap + nw };
            if !cur_row.is_empty() && cur_w + add_w > tabs_area_w + 1.0 {
                tab_rows.push(cur_row);
                cur_row = vec![i];
                cur_w = nw;
            } else {
                cur_row.push(i);
                cur_w += add_w;
            }
        }
        if !cur_row.is_empty() {
            tab_rows.push(cur_row);
        }

        let header_y = card_y + pad_y;
        let tabs_total_h = (tab_rows.len() as f32) * tab_h + ((tab_rows.len().saturating_sub(1)) as f32) * tab_gap;
        let header_h = tabs_total_h.max(close_sz);

        for (r_idx, row_indices) in tab_rows.iter().enumerate() {
            let ry = header_y + (r_idx as f32) * (tab_h + tab_gap);
            let sum_nat: f32 = row_indices.iter().map(|&i| nat_ws[i]).sum();
            let total_gaps = tab_gap * (row_indices.len().saturating_sub(1) as f32);
            let avail = (tabs_area_w - total_gaps).max(40.0);
            let extra_each = if avail > sum_nat {
                (avail - sum_nat) / (row_indices.len() as f32)
            } else {
                0.0
            };
            let shrink_scale = if sum_nat > avail && sum_nat > 0.0 {
                avail / sum_nat
            } else {
                1.0
            };
            let mut tx = inner_x;
            for (pos, &i) in row_indices.iter().enumerate() {
                let is_last = pos + 1 == row_indices.len();
                let tw = if is_last {
                    (inner_x + tabs_area_w - tx).max(24.0)
                } else {
                    ((nat_ws[i] * shrink_scale) + extra_each).round()
                };
                let (tab, ref lbl) = tab_specs[i];
                let rect = UiRect { x: tx, y: ry, w: tw, h: tab_h };
                let active = self.hub_tab == tab;
                let hov = self.is_hovered(rect);
                if active {
                    surf.fill_rect(tx, ry, tw, tab_h, ColorF::rgb(56, 189, 248));
                    surf.fill_rect(tx + b2, ry + tab_h - b2 * 2.0, (tw - b2 * 2.0).max(0.0), b2, ColorF::rgb(2, 132, 199));
                    surf.stroke_rect(tx, ry, tw, tab_h, b2, ColorF::rgb(186, 230, 253));
                    surf.draw_text(lbl, &fmt_tab, tx + b2, ry, (tw - b2 * 2.0).max(4.0), tab_h, ColorF::rgb(7, 16, 31));
                } else {
                    surf.fill_rect(tx, ry, tw, tab_h, ColorF::rgb(26, 36, 56));
                    surf.fill_rect(tx + b2, ry + tab_h - b2 * 2.0, (tw - b2 * 2.0).max(0.0), b2, ColorF::rgba(0, 0, 0, 90));
                    surf.stroke_rect(
                        tx,
                        ry,
                        tw,
                        tab_h,
                        b2,
                        if hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(51, 65, 85) },
                    );
                    surf.draw_text(
                        lbl,
                        &fmt_tab,
                        tx + b2,
                        ry,
                        (tw - b2 * 2.0).max(4.0),
                        tab_h,
                        if hov { text_primary } else { text_muted },
                    );
                }
                self.hit_zones.push(HitZone {
                    rect,
                    action: HitAction::HubTab(tab),
                });
                tx += tw + tab_gap;
            }
        }

        // Close button (vertically centered in .hub-header, exact .bubble-icon-btn)
        let close_rect = UiRect {
            x: (inner_x + inner_w - close_sz).round(),
            y: (header_y + (header_h - close_sz) * 0.5).round(),
            w: close_sz,
            h: close_sz,
        };
        let close_hov = self.is_hovered(close_rect);
        surf.fill_rect(
            close_rect.x,
            close_rect.y,
            close_rect.w,
            close_rect.h,
            if close_hov { ColorF::rgb(40, 54, 78) } else { ColorF::rgb(30, 41, 59) },
        );
        surf.fill_rect(
            close_rect.x + b2,
            close_rect.y + close_rect.h - b2 * 2.0,
            close_rect.w - b2 * 2.0,
            b2,
            ColorF::rgba(0, 0, 0, 102),
        );
        surf.stroke_rect(
            close_rect.x,
            close_rect.y,
            close_rect.w,
            close_rect.h,
            b2,
            if close_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(51, 65, 85) },
        );
        surf.draw_pixel_close_icon(
            close_rect.x,
            close_rect.y,
            close_rect.w,
            close_rect.h,
            (10.0 * d).round(),
            if close_hov { ColorF::rgb(255, 255, 255) } else { text_muted },
        );
        self.hit_zones.push(HitZone {
            rect: close_rect,
            action: HitAction::HubClose,
        });

        // --- 2. Footer geometry (.hub-footer: border-top 2px #1e293b, padding-top 2px) ---
        let footer_btn_h = (fs_footer * 1.25 + 8.0 * d + b2 * 2.0).max(24.0 * d).round();
        let footer_top_pad = (4.0 * d).round();
        let footer_total_h = b2 + footer_top_pad + footer_btn_h;
        let footer_line_y = (card_y + card_h - pad_y - footer_total_h).round();
        let footer_btn_y = footer_line_y + b2 + footer_top_pad;

        surf.fill_rect(inner_x, footer_line_y, inner_w, b2, ColorF::rgb(30, 41, 59));

        let show_clear = match self.hub_tab {
            HubTab::Notifs => !self.notif_history.is_empty(),
            HubTab::Clip => !self.clip_history.is_empty(),
            _ => false,
        };
        let clr_lbl = i18n::tr(lang, "Очистить", "Clear");
        let clr_w = if show_clear {
            (ctx.measure_text(clr_lbl, &fmt_footer, inner_w * 0.45, footer_btn_h).0 + 18.0 * d + b2 * 2.0).ceil()
        } else {
            0.0
        };
        let set_w = if show_clear {
            (inner_w - clr_w - gap).max(60.0)
        } else {
            inner_w
        };

        let set_rect = UiRect {
            x: inner_x,
            y: footer_btn_y,
            w: set_w,
            h: footer_btn_h,
        };
        let set_hov = self.is_hovered(set_rect);
        surf.fill_rect(
            set_rect.x,
            set_rect.y,
            set_rect.w,
            set_rect.h,
            if set_hov { ColorF::rgb(40, 54, 78) } else { ColorF::rgb(30, 41, 59) },
        );
        surf.fill_rect(
            set_rect.x + b2,
            set_rect.y + set_rect.h - b2 * 2.0,
            (set_rect.w - b2 * 2.0).max(0.0),
            b2,
            ColorF::rgba(0, 0, 0, 90),
        );
        surf.stroke_rect(
            set_rect.x,
            set_rect.y,
            set_rect.w,
            set_rect.h,
            b2,
            if set_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(51, 65, 85) },
        );
        surf.draw_text(
            i18n::tr(lang, "Настройки", "Settings"),
            &fmt_footer,
            set_rect.x,
            set_rect.y,
            set_rect.w,
            set_rect.h,
            if set_hov { ColorF::rgb(255, 255, 255) } else { ColorF::rgb(226, 232, 240) },
        );
        self.hit_zones.push(HitZone {
            rect: set_rect,
            action: HitAction::HubSettings,
        });

        if show_clear {
            let clr_rect = UiRect {
                x: (inner_x + set_w + gap).round(),
                y: footer_btn_y,
                w: clr_w,
                h: footer_btn_h,
            };
            let clr_hov = self.is_hovered(clr_rect);
            surf.fill_rect(clr_rect.x, clr_rect.y, clr_rect.w, clr_rect.h, ColorF::rgb(30, 41, 59));
            surf.fill_rect(
                clr_rect.x + b2,
                clr_rect.y + clr_rect.h - b2 * 2.0,
                (clr_rect.w - b2 * 2.0).max(0.0),
                b2,
                ColorF::rgba(0, 0, 0, 90),
            );
            surf.stroke_rect(
                clr_rect.x,
                clr_rect.y,
                clr_rect.w,
                clr_rect.h,
                b2,
                if clr_hov { ColorF::rgb(248, 113, 113) } else { ColorF::rgb(51, 65, 85) },
            );
            surf.draw_text(
                clr_lbl,
                &fmt_footer,
                clr_rect.x,
                clr_rect.y,
                clr_rect.w,
                clr_rect.h,
                if clr_hov { ColorF::rgb(252, 165, 165) } else { text_muted },
            );
            self.hit_zones.push(HitZone {
                rect: clr_rect,
                action: HitAction::HubClear,
            });
        }

        // --- 3. Clipped Scrollable List Area (.hub-list) ---
        let list_y = (header_y + header_h + gap).round();
        let list_h = (footer_line_y - gap - list_y).max(24.0).round();
        let sb_w = (6.0 * d).round();
        let sb_gap = (2.0 * d).round();
        let item_gap = (5.0 * d).round();
        let item_pad_x = (7.0 * d).round();
        let item_pad_y = (5.0 * d).round();
        let item_bg = ColorF::rgb(23, 33, 54);       // #172136
        let item_bdr = ColorF::rgb(38, 53, 80);      // #263550
        let item_bg_hov = ColorF::rgb(29, 42, 68);   // #1d2a44
        let item_bdr_hov = ColorF::rgb(56, 189, 248); // #38bdf8

        let meta_h = (fs_meta * 1.25).ceil();
        let two_line_max = (fs_text * 1.28 * 2.15).ceil();
        let copy_sz = (base_fs * 1.25).max(20.0 * d).round();
        let stat_row_h = (fs_stat * 1.32).ceil();
        let sec_h = (fs_sec * 1.3 + 4.0 * d).ceil();

        // Pre-measure total content height for accurate scrollbar + scroll clamp
        let list_w_full = inner_w;
        let measure_list_w = inner_w - sb_w - sb_gap;
        let total_content_h = match self.hub_tab {
            HubTab::Notifs => {
                if self.notif_history.is_empty() {
                    0.0
                } else {
                    let body_w = (measure_list_w - item_pad_x * 2.0 - copy_sz - 6.0 * d - b2 * 2.0).max(40.0);
                    let mut h = 0.0f32;
                    for (i, item) in self.notif_history.iter().enumerate() {
                        let line = notif_combined_text(item);
                        let th = ctx.measure_text(&line, &fmt_text, body_w, two_line_max).1.min(two_line_max).max(fs_text * 1.2);
                        let ch = (item_pad_y * 2.0 + meta_h + 2.0 * d + th + b2 * 2.0).ceil();
                        h += ch + if i > 0 { item_gap } else { 0.0 };
                    }
                    h
                }
            }
            HubTab::Clip => {
                if self.clip_history.is_empty() {
                    0.0
                } else {
                    let body_w = (measure_list_w - item_pad_x * 2.0 - b2 * 2.0).max(40.0);
                    let mut h = 0.0f32;
                    for (i, item) in self.clip_history.iter().enumerate() {
                        let th = ctx.measure_text(&item.text, &fmt_text, body_w, two_line_max).1.min(two_line_max).max(fs_text * 1.2);
                        let ch = (item_pad_y * 2.0 + meta_h + 2.0 * d + th + b2 * 2.0).ceil();
                        h += ch + if i > 0 { item_gap } else { 0.0 };
                    }
                    h
                }
            }
            HubTab::Stats => {
                let today = &self.daily_stats.data.today;
                let has_bar = today.work_sec + today.rest_sec > 0;
                let today_card_h = item_pad_y * 2.0 + stat_row_h * 3.0 + 4.0 * d + if has_bar { 9.0 * d } else { 0.0 } + b2 * 2.0;
                sec_h + item_gap + today_card_h
            }
            HubTab::Typing => {
                let today = &self.daily_stats.data.today;
                if self.daily_stats.data.top_typing.is_empty() && today.typing_sessions == 0 {
                    0.0
                } else {
                    let today_card_h = item_pad_y * 2.0 + stat_row_h * 3.0 + 4.0 * d + b2 * 2.0;
                    let rec_count = self.daily_stats.data.top_typing.len().min(5);
                    let rec_h = if rec_count == 0 {
                        0.0
                    } else {
                        let row_card_h = item_pad_y * 2.0 + stat_row_h + b2 * 2.0;
                        item_gap + sec_h + item_gap + (rec_count as f32) * row_card_h + ((rec_count.saturating_sub(1)) as f32) * item_gap
                    };
                    sec_h + item_gap + today_card_h + rec_h
                }
            }
        };

        let needs_sb = total_content_h > list_h + 1.0;
        self.hub_max_scroll = (total_content_h - list_h).max(0.0);
        self.hub_scroll = self.hub_scroll.clamp(0.0, self.hub_max_scroll);
        let item_w = if needs_sb {
            (list_w_full - sb_w - sb_gap).max(60.0)
        } else {
            list_w_full
        };

        // Push Direct2D clip rect for exact CSS overflow-y: auto clipping!
        surf.push_clip(inner_x, list_y, item_w, list_h);
        let mut cy = list_y - self.hub_scroll;
        let list_bottom = list_y + list_h;

        match self.hub_tab {
            HubTab::Notifs => {
                if self.notif_history.is_empty() {
                    surf.draw_text(
                        i18n::tr(
                            lang,
                            "Пока тихо — перехваченных уведомлений ещё не было.",
                            "All quiet — no intercepted notifications yet.",
                        ),
                        &fmt_empty,
                        inner_x + 6.0 * d,
                        list_y + 12.0 * d,
                        (item_w - 12.0 * d).max(40.0),
                        (list_h - 12.0 * d).max(20.0),
                        text_muted,
                    );
                } else {
                    let body_w = (item_w - item_pad_x * 2.0 - copy_sz - 6.0 * d - b2 * 2.0).max(40.0);
                    let time_w = (ctx.measure_text("00:00", &fmt_meta_r, 80.0 * d, meta_h).0 + 4.0 * d).ceil();
                    for idx in 0..self.notif_history.len() {
                        let item = &self.notif_history[idx];
                        let line = notif_combined_text(item);
                        let th = ctx.measure_text(&line, &fmt_text, body_w, two_line_max).1.min(two_line_max).max(fs_text * 1.2);
                        let ch = (item_pad_y * 2.0 + meta_h + 2.0 * d + th + b2 * 2.0).ceil();

                        if cy + ch >= list_y && cy <= list_bottom {
                            let row_rect = UiRect { x: inner_x, y: cy, w: item_w, h: ch };
                            let vis_top = row_rect.y.max(list_y);
                            let vis_bot = (row_rect.y + row_rect.h).min(list_bottom);
                            let vis_row_rect = UiRect {
                                x: row_rect.x,
                                y: vis_top,
                                w: row_rect.w,
                                h: (vis_bot - vis_top).max(0.0),
                            };
                            let copy_rect = UiRect {
                                x: (inner_x + item_w - b2 - item_pad_x - copy_sz).round(),
                                y: (cy + b2 + item_pad_y).round(),
                                w: copy_sz,
                                h: copy_sz,
                            };
                            let copy_hov = self.is_hovered(copy_rect) && copy_rect.y + copy_rect.h > list_y && copy_rect.y < list_bottom;
                            let row_hov = self.is_hovered(vis_row_rect) && !copy_hov;

                            surf.fill_rect(
                                inner_x,
                                cy,
                                item_w,
                                ch,
                                if row_hov { item_bg_hov } else { item_bg },
                            );
                            surf.stroke_rect(
                                inner_x,
                                cy,
                                item_w,
                                ch,
                                b2,
                                if row_hov { item_bdr_hov } else { item_bdr },
                            );

                            let bx = inner_x + b2 + item_pad_x;
                            let by = cy + b2 + item_pad_y;
                            surf.draw_text(
                                &item.app_name,
                                &fmt_meta_l,
                                bx,
                                by,
                                (body_w - time_w - 6.0 * d).max(24.0),
                                meta_h,
                                accent,
                            );
                            surf.draw_text(
                                &item.time_str,
                                &fmt_meta_r,
                                bx + body_w - time_w,
                                by,
                                time_w,
                                meta_h,
                                ColorF::rgb(100, 116, 139), // #64748b
                            );
                            surf.draw_text(
                                &line,
                                &fmt_text,
                                bx,
                                by + meta_h + 2.0 * d,
                                body_w,
                                th + 2.0,
                                ColorF::rgb(226, 232, 240), // #e2e8f0
                            );

                            // Right-side square pixel copy button (.hub-item-copy)
                            let is_copied = self
                                .copied_notif
                                .map(|(ci, until)| ci == idx && now < until)
                                .unwrap_or(false);
                            let cbg = if is_copied {
                                ColorF::rgb(20, 83, 45)
                            } else {
                                ColorF::rgb(30, 41, 59)
                            };
                            let cbdr = if is_copied {
                                ColorF::rgb(74, 222, 128)
                            } else if copy_hov {
                                ColorF::rgb(125, 211, 252)
                            } else {
                                ColorF::rgb(51, 65, 85)
                            };
                            let cfg = if is_copied {
                                ColorF::rgb(134, 239, 172)
                            } else if copy_hov {
                                ColorF::rgb(255, 255, 255)
                            } else {
                                text_muted
                            };
                            surf.fill_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, cbg);
                            surf.stroke_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, b2, cbdr);
                            let icon_px = (9.0 * d).round();
                            if is_copied {
                                surf.draw_pixel_check_icon(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, icon_px, cfg);
                            } else {
                                surf.draw_pixel_copy_icon(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, icon_px, cfg);
                            }

                            if vis_row_rect.h > 1.0 {
                                self.hit_zones.push(HitZone {
                                    rect: vis_row_rect,
                                    action: HitAction::HubNotifClick(idx),
                                });
                            }
                            let c_top = copy_rect.y.max(list_y);
                            let c_bot = (copy_rect.y + copy_rect.h).min(list_bottom);
                            if c_bot > c_top + 1.0 {
                                self.hit_zones.push(HitZone {
                                    rect: UiRect { x: copy_rect.x, y: c_top, w: copy_rect.w, h: c_bot - c_top },
                                    action: HitAction::HubNotifCopy(idx),
                                });
                            }
                        }
                        cy += ch + item_gap;
                    }
                }
            }
            HubTab::Clip => {
                if self.clip_history.is_empty() {
                    surf.draw_text(
                        i18n::tr(
                            lang,
                            "История буфера пуста — скопируй что-нибудь!",
                            "Clipboard history is empty — copy something!",
                        ),
                        &fmt_empty,
                        inner_x + 6.0 * d,
                        list_y + 12.0 * d,
                        (item_w - 12.0 * d).max(40.0),
                        (list_h - 12.0 * d).max(20.0),
                        text_muted,
                    );
                } else {
                    let body_w = (item_w - item_pad_x * 2.0 - b2 * 2.0).max(40.0);
                    let time_w = (ctx.measure_text("00:00", &fmt_meta_r, 80.0 * d, meta_h).0 + 4.0 * d).ceil();
                    let clip_label = i18n::tr(lang, "Буфер", "Clipboard");
                    for idx in 0..self.clip_history.len() {
                        let item = &self.clip_history[idx];
                        let th = ctx.measure_text(&item.text, &fmt_text, body_w, two_line_max).1.min(two_line_max).max(fs_text * 1.2);
                        let ch = (item_pad_y * 2.0 + meta_h + 2.0 * d + th + b2 * 2.0).ceil();

                        if cy + ch >= list_y && cy <= list_bottom {
                            let vis_top = cy.max(list_y);
                            let vis_bot = (cy + ch).min(list_bottom);
                            let vis_rect = UiRect {
                                x: inner_x,
                                y: vis_top,
                                w: item_w,
                                h: (vis_bot - vis_top).max(0.0),
                            };
                            let is_copied = self
                                .copied_clip
                                .map(|(ci, until)| ci == idx && now < until)
                                .unwrap_or(false);
                            let hov = self.is_hovered(vis_rect);

                            let rbg = if is_copied {
                                ColorF::rgb(19, 53, 38) // #133526
                            } else if hov {
                                item_bg_hov
                            } else {
                                item_bg
                            };
                            let rbdr = if is_copied {
                                ColorF::rgb(74, 222, 128) // #4ade80
                            } else if hov {
                                item_bdr_hov
                            } else {
                                item_bdr
                            };
                            surf.fill_rect(inner_x, cy, item_w, ch, rbg);
                            surf.stroke_rect(inner_x, cy, item_w, ch, b2, rbdr);

                            let bx = inner_x + b2 + item_pad_x;
                            let by = cy + b2 + item_pad_y;
                            surf.draw_text(
                                clip_label,
                                &fmt_meta_l,
                                bx,
                                by,
                                (body_w - time_w - 6.0 * d).max(24.0),
                                meta_h,
                                accent,
                            );
                            surf.draw_text(
                                &item.time_str,
                                &fmt_meta_r,
                                bx + body_w - time_w,
                                by,
                                time_w,
                                meta_h,
                                ColorF::rgb(100, 116, 139),
                            );
                            surf.draw_text(
                                &item.text,
                                &fmt_text,
                                bx,
                                by + meta_h + 2.0 * d,
                                body_w,
                                th + 2.0,
                                ColorF::rgb(226, 232, 240),
                            );
                            if vis_rect.h > 1.0 {
                                self.hit_zones.push(HitZone {
                                    rect: vis_rect,
                                    action: HitAction::HubClipClick(idx),
                                });
                            }
                        }
                        cy += ch + item_gap;
                    }
                }
            }
            HubTab::Stats => {
                let today = self.daily_stats.data.today.clone();
                let body_w = (item_w - item_pad_x * 2.0 - b2 * 2.0).max(40.0);

                // Section: СЕГОДНЯ / TODAY
                surf.draw_text(
                    i18n::tr(lang, "СЕГОДНЯ", "TODAY"),
                    &fmt_sec,
                    inner_x + 2.0 * d,
                    cy + 2.0 * d,
                    item_w,
                    sec_h,
                    accent,
                );
                cy += sec_h + item_gap;

                // Today static card
                let total_sec = today.work_sec + today.rest_sec;
                let has_bar = total_sec > 0;
                let today_card_h = (item_pad_y * 2.0 + stat_row_h * 3.0 + 4.0 * d + if has_bar { 9.0 * d } else { 0.0 } + b2 * 2.0).ceil();
                surf.fill_rect(inner_x, cy, item_w, today_card_h, item_bg);
                surf.stroke_rect(inner_x, cy, item_w, today_card_h, b2, item_bdr);

                let bx = inner_x + b2 + item_pad_x;
                let mut ry = cy + b2 + item_pad_y;
                let rows_today = [
                    (i18n::tr(lang, "Работа", "Work"), format_duration(today.work_sec, lang.as_str())),
                    (i18n::tr(lang, "Отдых", "Rest"), format_duration(today.rest_sec, lang.as_str())),
                    (i18n::tr(lang, "Перерывов", "Breaks"), today.breaks.to_string()),
                ];
                for (lbl, val) in rows_today {
                    surf.draw_text(lbl, &fmt_stat_l, bx, ry, body_w * 0.55, stat_row_h, ColorF::rgb(203, 213, 225));
                    surf.draw_text(&val, &fmt_stat_r, bx + body_w * 0.45, ry, body_w * 0.55, stat_row_h, text_primary);
                    ry += stat_row_h + 2.0 * d;
                }
                if has_bar {
                    let bar_y = ry + 1.0 * d;
                    let bar_h = (6.0 * d).round();
                    surf.fill_rect(bx, bar_y, body_w, bar_h, ColorF::rgb(15, 23, 42));
                    let inner_bw = (body_w - b1 * 2.0).max(0.0);
                    let work_w = (inner_bw * (today.work_sec as f32 / total_sec as f32)).round();
                    let rest_w = (inner_bw - work_w).max(0.0);
                    surf.fill_rect(bx + b1, bar_y + b1, work_w, (bar_h - b1 * 2.0).max(1.0), ColorF::rgb(56, 189, 248));
                    surf.fill_rect(bx + b1 + work_w, bar_y + b1, rest_w, (bar_h - b1 * 2.0).max(1.0), ColorF::rgb(74, 222, 128));
                    surf.stroke_rect(bx, bar_y, body_w, bar_h, b1, item_bdr);
                }
            }
            HubTab::Typing => {
                let today = self.daily_stats.data.today.clone();
                let top = self.daily_stats.data.top_typing.clone();
                let unit = i18n::tr(lang, "зн/мин", "CPM");
                let body_w = (item_w - item_pad_x * 2.0 - b2 * 2.0).max(40.0);

                if top.is_empty() && today.typing_sessions == 0 {
                    surf.draw_text(
                        i18n::tr(
                            lang,
                            "Пока нет замеров: печатай без пауз дольше 10 секунд.",
                            "No measurements yet: type without pauses for over 10 seconds.",
                        ),
                        &fmt_empty,
                        inner_x + 6.0 * d,
                        list_y + 12.0 * d,
                        (item_w - 12.0 * d).max(40.0),
                        (list_h - 12.0 * d).max(20.0),
                        text_muted,
                    );
                } else {
                    // Section: СЕГОДНЯ / TODAY
                    surf.draw_text(
                        i18n::tr(lang, "СЕГОДНЯ", "TODAY"),
                        &fmt_sec,
                        inner_x + 2.0 * d,
                        cy + 2.0 * d,
                        item_w,
                        sec_h,
                        accent,
                    );
                    cy += sec_h + item_gap;

                    let today_card_h = (item_pad_y * 2.0 + stat_row_h * 3.0 + 4.0 * d + b2 * 2.0).ceil();
                    surf.fill_rect(inner_x, cy, item_w, today_card_h, item_bg);
                    surf.stroke_rect(inner_x, cy, item_w, today_card_h, b2, item_bdr);

                    let bx = inner_x + b2 + item_pad_x;
                    let mut ry = cy + b2 + item_pad_y;
                    let avg_str = if today.typing_sessions > 0 {
                        format!("{} {unit}", avg_cpm(&today))
                    } else {
                        "—".to_string()
                    };
                    let best_str = if today.best_cpm > 0 {
                        format!("{} {unit}", today.best_cpm)
                    } else {
                        "—".to_string()
                    };
                    let rows_today = [
                        (i18n::tr(lang, "Средняя скорость", "Average speed"), avg_str),
                        (i18n::tr(lang, "Лучшая сессия", "Best session"), best_str),
                        (i18n::tr(lang, "Сессий печати", "Typing sessions"), today.typing_sessions.to_string()),
                    ];
                    for (lbl, val) in rows_today {
                        surf.draw_text(lbl, &fmt_stat_l, bx, ry, body_w * 0.62, stat_row_h, ColorF::rgb(203, 213, 225));
                        surf.draw_text(&val, &fmt_stat_r, bx + body_w * 0.52, ry, body_w * 0.48, stat_row_h, text_primary);
                        ry += stat_row_h + 2.0 * d;
                    }
                    cy += today_card_h + item_gap;

                    if !top.is_empty() {
                        surf.draw_text(
                            i18n::tr(lang, "РЕКОРДЫ", "RECORDS"),
                            &fmt_sec,
                            inner_x + 2.0 * d,
                            cy + 2.0 * d,
                            item_w,
                            sec_h,
                            accent,
                        );
                        cy += sec_h + item_gap;

                        let row_card_h = (item_pad_y * 2.0 + stat_row_h + b2 * 2.0).ceil();
                        for (idx, rec) in top.iter().take(5).enumerate() {
                            surf.fill_rect(inner_x, cy, item_w, row_card_h, item_bg);
                            surf.stroke_rect(inner_x, cy, item_w, row_card_h, b2, item_bdr);
                            let when = format_epoch_ms_short(rec.at, lang.as_str());
                            let prefix = if idx == 0 {
                                "🏆".to_string()
                            } else {
                                format!("{}.", idx + 1)
                            };
                            let lbl = format!("{prefix} {when}");
                            let val = format!("{} {unit}", rec.cpm);
                            let ry = cy + b2 + item_pad_y;
                            surf.draw_text(&lbl, &fmt_stat_l, bx, ry, body_w * 0.65, stat_row_h, ColorF::rgb(203, 213, 225));
                            surf.draw_text(&val, &fmt_stat_r, bx + body_w * 0.55, ry, body_w * 0.45, stat_row_h, text_primary);
                            cy += row_card_h + item_gap;
                        }
                    }
                }
            }
        }
        surf.pop_clip();

        // Crisp 6px pixel scrollbar (exact .hub-list::-webkit-scrollbar)
        if needs_sb {
            let sb_x = inner_x + inner_w - sb_w;
            surf.fill_rect(sb_x, list_y, sb_w, list_h, ColorF::rgb(11, 17, 32)); // #0b1120
            let thumb_h = ((list_h / total_content_h) * list_h).clamp(18.0 * d, list_h);
            let frac = if self.hub_max_scroll > 0.0 {
                self.hub_scroll / self.hub_max_scroll
            } else {
                0.0
            };
            let thumb_y = list_y + frac * (list_h - thumb_h);
            surf.fill_rect(sb_x, thumb_y.round(), sb_w, thumb_h.round(), ColorF::rgb(51, 65, 85)); // #334155
        }

        // --- 4. Bottom-left pixel L-grip (.hub-resize--sw::after) & all 6 resize handles ---
        let sw_rect = UiRect {
            x: card_x - 5.0 * d,
            y: card_y + card_h - 11.0 * d,
            w: 16.0 * d,
            h: 16.0 * d,
        };
        let sw_hov = self.is_hovered(sw_rect) || self.hub_resizing == Some(HubResizeDir::SW);
        let grip_col = if sw_hov {
            ColorF::rgb(255, 255, 255)
        } else {
            ColorF::rgba(125, 211, 252, 199) // #7dd3fc @ 0.78
        };
        let grip_sz = (7.0 * d).round();
        let gx = (card_x + 3.0 * d).round();
        let gy = (card_y + card_h - 3.0 * d - grip_sz).round();
        surf.fill_rect(gx, gy, b2, grip_sz, grip_col);
        surf.fill_rect(gx, gy + grip_sz - b2, grip_sz, b2, grip_col);

        // Push 6 resize edge/corner zones (topmost priority for edge dragging)
        let edge_t = 9.0 * d;
        let corner = 14.0 * d;
        self.hit_zones.push(HitZone {
            rect: UiRect { x: card_x + 10.0 * d, y: card_y - 5.0 * d, w: (card_w - 20.0 * d).max(10.0), h: edge_t },
            action: HitAction::HubResize(HubResizeDir::N),
        });
        self.hit_zones.push(HitZone {
            rect: UiRect { x: card_x - 5.0 * d, y: card_y + 10.0 * d, w: edge_t, h: (card_h - 20.0 * d).max(10.0) },
            action: HitAction::HubResize(HubResizeDir::W),
        });
        self.hit_zones.push(HitZone {
            rect: UiRect { x: card_x + card_w - 4.0 * d, y: card_y + 10.0 * d, w: edge_t, h: (card_h - 20.0 * d).max(10.0) },
            action: HitAction::HubResize(HubResizeDir::E),
        });
        self.hit_zones.push(HitZone {
            rect: UiRect { x: card_x - 5.0 * d, y: card_y - 5.0 * d, w: corner, h: corner },
            action: HitAction::HubResize(HubResizeDir::NW),
        });
        self.hit_zones.push(HitZone {
            rect: UiRect { x: card_x + card_w - 9.0 * d, y: card_y - 5.0 * d, w: corner, h: corner },
            action: HitAction::HubResize(HubResizeDir::NE),
        });
        self.hit_zones.push(HitZone {
            rect: sw_rect,
            action: HitAction::HubResize(HubResizeDir::SW),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_mini_player(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        win_w: f32,
        head_top_px: f32,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
    ) {
        let d = self.dpi_scale;
        let b2 = (2.0 * d).round();
        let base_fs = (self.settings.bubble_font_size.clamp(10, 22) as f32) * d;
        let mp_w = (win_w * 0.48).clamp(190.0 * d, win_w - 16.0 * d).round();
        let mp_h = (66.0 * d).round();
        let (mp_x, _) = self.overlay_x_and_max_w(win_w, mp_w);
        let min_y = self.overlay_min_y();
        let mp_y = (head_top_px - mp_h - 6.0 * d).max(min_y).round();

        surf.draw_pixel_card(mp_x, mp_y, mp_w, mp_h, bg, border, shadow, Some(win_w * 0.5), false, d);

        self.hit_zones.push(HitZone {
            rect: UiRect { x: mp_x, y: mp_y, w: mp_w, h: mp_h },
            action: HitAction::MiniPlayerArea,
        });

        let Ok(fmt_title) = ctx.make_text_format("Consolas", (base_fs * 0.88).clamp(10.0 * d, 14.0 * d), true, false, TextAlign::Left, true, false) else {
            return;
        };

        let title = if self.activity.media_artist.is_empty() {
            self.activity.media_title.clone()
        } else {
            format!("{} — {}", self.activity.media_artist, self.activity.media_title)
        };
        let title = if title.is_empty() { "Media".to_string() } else { title };
        surf.draw_pixel_note_icon(mp_x + 11.0 * d, mp_y + 10.0 * d, (11.0 * d).round(), ColorF::rgb(56, 189, 248));
        surf.draw_text(
            &title,
            &fmt_title,
            mp_x + 26.0 * d,
            mp_y + 8.0 * d,
            (mp_w - 37.0 * d).max(40.0),
            16.0 * d,
            text_primary,
        );

        let by = mp_y + 30.0 * d;
        let bh = (26.0 * d).round();
        let gap = (6.0 * d).round();
        let inner = mp_w - 22.0 * d;
        let side_w = ((inner - gap * 2.0) / 3.35).floor();
        let main_w = (inner - gap * 2.0) - side_w * 2.0;
        let play_kind = if self.activity.media_playing { "pause" } else { "play" };
        let specs = [
            (mp_x + 11.0 * d, side_w, "prev", false, HitAction::MiniPlayerPrev),
            (mp_x + 11.0 * d + side_w + gap, main_w, play_kind, true, HitAction::MiniPlayerPlayPause),
            (mp_x + 11.0 * d + side_w + main_w + gap * 2.0, side_w, "next", false, HitAction::MiniPlayerNext),
        ];
        for (bx, bw, kind, is_main, act) in specs {
            let r = UiRect { x: bx, y: by, w: bw, h: bh };
            let hov = self.is_hovered(r);
            if is_main {
                surf.fill_rect(
                    bx,
                    by,
                    bw,
                    bh,
                    if hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(56, 189, 248) },
                );
                surf.fill_rect(bx + b2, by + bh - b2 * 2.0, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgb(2, 132, 199));
                surf.fill_rect(bx + b2, by + b2, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgba(255, 255, 255, 90));
                surf.stroke_rect(
                    bx,
                    by,
                    bw,
                    bh,
                    b2,
                    if hov { ColorF::rgb(224, 242, 254) } else { ColorF::rgb(186, 230, 253) },
                );
                surf.draw_pixel_media_icon(kind, bx, by, bw, bh, (12.0 * d).round(), ColorF::rgb(7, 16, 31));
            } else {
                surf.fill_rect(
                    bx,
                    by,
                    bw,
                    bh,
                    if hov { ColorF::rgb(40, 54, 78) } else { ColorF::rgb(30, 41, 59) },
                );
                surf.fill_rect(bx + b2, by + bh - b2 * 2.0, (bw - b2 * 2.0).max(0.0), b2, ColorF::rgba(0, 0, 0, 115));
                surf.stroke_rect(
                    bx,
                    by,
                    bw,
                    bh,
                    b2,
                    if hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(51, 65, 85) },
                );
                surf.draw_pixel_media_icon(kind, bx, by, bw, bh, (12.0 * d).round(), text_primary);
            }
            self.hit_zones.push(HitZone { rect: r, action: act });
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

        let sm_fs = ((self.settings.bubble_font_size as f32) * 0.84).clamp(10.0, 13.5) * d;
        let pad_x = (9.0 * d).round();
        let pad_y = (7.0 * d).round();
        let row_gap = (4.0 * d).round();
        let row_h = (sm_fs * 1.22).max(14.0 * d).round();
        let win_w_est = BASE_MAIN_W * self.effective_scale() as f32 * d;
        let card_w = (win_w_est * 0.48).clamp(196.0 * d, 270.0 * d).round();
        let content_rows = rows.len().max(1);
        let card_h = (pad_y * 2.0
            + (content_rows as f32) * row_h
            + ((content_rows.saturating_sub(1)) as f32) * row_gap)
            .round();
        let margin = (10.0 * d).round();
        let total_w = (card_w + margin * 2.0) as i32;
        let total_h = (card_h + margin * 2.0) as i32;

        surf.resize_if_needed(ctx, total_w, total_h)?;
        surf.begin_draw();

        // Exact companion.css .sys-monitor palette (#101624 bg, #38bdf8 border, #7dd3fc labels)
        let bg = ColorF::rgb(16, 22, 36);
        let border = ColorF::rgb(56, 189, 248);
        let shadow = ColorF::rgba(0, 0, 0, 148);
        let lbl_col = ColorF::rgb(125, 211, 252);
        let seg_off = ColorF::rgb(30, 41, 59);

        let cx = margin;
        let cy = margin;
        surf.draw_pixel_card(cx, cy, card_w, card_h, bg, border, shadow, Some(total_w as f32 * 0.5), below_pet, d);

        let fmt_lbl = ctx.make_text_format("Consolas", sm_fs, true, false, TextAlign::Left, true, false)?;
        let fmt_val = ctx.make_text_format("Consolas", sm_fs, true, false, TextAlign::Right, true, false)?;

        if rows.is_empty() {
            let loading = i18n::tr(lang, "Сбор данных...", "Reading sensors...");
            surf.draw_text(loading, &fmt_lbl, cx + pad_x, cy + pad_y, card_w - pad_x * 2.0, row_h, lbl_col);
        } else {
            let lbl_w = (30.0 * d).round();
            let gap = (6.0 * d).round();
            let val_min_w = (58.0 * d).round();
            let bar_x = cx + pad_x + lbl_w + gap;
            let bar_avail = (card_w - pad_x * 2.0 - lbl_w - gap * 2.0 - val_min_w).max(48.0 * d);
            let seg_gap = (2.0 * d).round();
            let seg_w = ((bar_avail - 7.0 * seg_gap) / 8.0).floor().max(4.0);
            let seg_h = (7.0 * d).round();
            let bar_total_w = 8.0 * seg_w + 7.0 * seg_gap;
            let val_x_bar = bar_x + bar_total_w + gap;
            let val_w_bar = (cx + card_w - pad_x - val_x_bar).max(val_min_w);

            for (i, row) in rows.iter().enumerate() {
                let ry = cy + pad_y + (i as f32) * (row_h + row_gap);
                let (seg_on, val_col) = match row.level {
                    LevelClass::Crit => (ColorF::rgb(248, 113, 113), ColorF::rgb(254, 202, 202)),
                    LevelClass::Warn => (ColorF::rgb(251, 191, 36), ColorF::rgb(253, 230, 138)),
                    LevelClass::Good => (ColorF::rgb(74, 222, 128), ColorF::rgb(187, 247, 208)),
                    LevelClass::Ok => (ColorF::rgb(56, 189, 248), ColorF::rgb(226, 232, 240)),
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
                        if s < filled {
                            surf.fill_rect(sx, sy, seg_w, seg_h, seg_on);
                            surf.fill_rect(sx, sy, seg_w, (1.0 * d).round(), ColorF::rgba(255, 255, 255, 90));
                        } else {
                            surf.fill_rect(sx, sy, seg_w, seg_h, seg_off);
                            surf.fill_rect(sx, sy + seg_h - (1.0 * d).round(), seg_w, (1.0 * d).round(), ColorF::rgba(0, 0, 0, 115));
                        }
                    }
                    surf.draw_text(&row.value, &fmt_val, val_x_bar, ry, val_w_bar, row_h, val_col);
                } else {
                    let vx = cx + pad_x + lbl_w + gap;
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

fn notif_combined_text(item: &NotifHistoryItem) -> String {
    if item.title.is_empty() {
        item.body.clone()
    } else if item.body.is_empty() {
        item.title.clone()
    } else {
        format!("{}: {}", item.title, item.body)
    }
}

/// Builds a smooth half-resolution Gaussian-blurred cyan glow halo matching CSS
/// `filter: drop-shadow(0 0 12px rgba(56, 189, 248, 0.85))` in <0.1 ms.
fn build_drop_target_glow(pbgra: &[u8], src_w: usize, src_h: usize, intensity: f32) -> (usize, usize, usize, Vec<u8>) {
    const PAD: usize = 10;
    const RAD: usize = 9;
    let hw = src_w / 2;
    let hh = src_h / 2;
    let gw = hw + PAD * 2;
    let gh = hh + PAD * 2;

    let mut a0 = vec![0.0f32; gw * gh];
    for y in 0..hh {
        let sy0 = y * 2;
        let sy1 = (sy0 + 1).min(src_h - 1);
        for x in 0..hw {
            let sx0 = x * 2;
            let sx1 = (sx0 + 1).min(src_w - 1);
            let s = pbgra[(sy0 * src_w + sx0) * 4 + 3] as f32
                + pbgra[(sy0 * src_w + sx1) * 4 + 3] as f32
                + pbgra[(sy1 * src_w + sx0) * 4 + 3] as f32
                + pbgra[(sy1 * src_w + sx1) * 4 + 3] as f32;
            a0[(y + PAD) * gw + (x + PAD)] = s * (1.0 / (4.0 * 255.0));
        }
    }

    // 1D Gaussian kernel (sigma = 3.0 on half-res == 6.0 CSS px == CSS 12px drop-shadow blur)
    let sigma = 3.0f32;
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    let mut kern = [0.0f32; RAD * 2 + 1];
    let mut ksum = 0.0f32;
    for i in 0..kern.len() {
        let d = i as f32 - RAD as f32;
        let w = (-d * d * inv2s2).exp();
        kern[i] = w;
        ksum += w;
    }
    for w in &mut kern {
        *w /= ksum;
    }

    // Horizontal blur
    let mut a1 = vec![0.0f32; gw * gh];
    for y in 0..gh {
        let row = y * gw;
        for x in 0..gw {
            let mut acc = 0.0f32;
            for k in 0..kern.len() {
                let xx = x as isize + k as isize - RAD as isize;
                if xx >= 0 && (xx as usize) < gw {
                    acc += a0[row + xx as usize] * kern[k];
                }
            }
            a1[row + x] = acc;
        }
    }

    // Vertical blur + tint to premultiplied PBGRA32 (#38bdf8 = rgb(56, 189, 248))
    let mut out = vec![0u8; gw * gh * 4];
    let gain = 0.92 * intensity.clamp(0.0, 1.0);
    for y in 0..gh {
        for x in 0..gw {
            let mut acc = 0.0f32;
            for k in 0..kern.len() {
                let yy = y as isize + k as isize - RAD as isize;
                if yy >= 0 && (yy as usize) < gh {
                    acc += a1[yy as usize * gw + x] * kern[k];
                }
            }
            let a = (acc * gain).clamp(0.0, 1.0);
            let off = (y * gw + x) * 4;
            out[off] = (248.0 * a).round() as u8;     // B
            out[off + 1] = (189.0 * a).round() as u8; // G
            out[off + 2] = (56.0 * a).round() as u8;  // R
            out[off + 3] = (255.0 * a).round() as u8; // A
        }
    }

    (gw, gh, PAD, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win_monitor::MonitorRect;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn verifies_drop_glow_dnd_sleep_and_overlay_screen_clamping() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let d2d = D2dContext::new().expect("D2dContext::new");
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.scale = 1.3;
        settings.hub_width = Some(523);
        settings.hub_height = Some(394);
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.25);
        comp.last_wa = MonitorWorkArea {
            monitor: MonitorRect { x: 0, y: 0, w: 2560, h: 1440 },
            work: MonitorRect { x: 0, y: 0, w: 2560, h: 1380 },
        };

        // 1. Top + Right edge clamping: pet dragged near top-right corner
        comp.win_x = 2023;
        comp.win_y = -220;
        comp.hub_open = true;
        let mut surf = LayeredSurface::new(&d2d, comp.win_w, comp.win_h).expect("LayeredSurface");
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        let hr = comp.hub_rect.expect("hub_rect must be set");
        let screen_top = comp.win_y as f32 + hr.y;
        let screen_right = comp.win_x as f32 + hr.x + hr.w;
        assert!(screen_top >= 0.0, "Hub clipped off top of monitor: screen_top={screen_top}");
        assert!(screen_right <= 2560.0, "Hub clipped off right of monitor: screen_right={screen_right}");

        // 2. DND immediately puts companion to sleep
        comp.hub_open = false;
        let prev = comp.settings.dnd;
        comp.settings.dnd = true;
        comp.apply_dnd_transition(prev);
        assert_eq!(comp.mood, CompanionMood::Sleepy);
        assert!(comp.bubbles.is_empty());

        // 3. File drag-over glow builds non-empty cyan halo around sprite
        comp.set_file_drag_over(true);
        comp.drop_glow = 1.0;
        assert_eq!(comp.mood, CompanionMood::Excited);
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        let (_, _, _, glow) = build_drop_target_glow(&comp.pbgra_buf, STAGE_W, STAGE_H, 1.0);
        let cyan_pixels = glow
            .chunks_exact(4)
            .filter(|px| px[3] > 20 && px[0] > px[2]) // B > R => cyan tint
            .count();
        assert!(cyan_pixels > 200, "Expected visible cyan drop-target glow, got {cyan_pixels} px");

        // 4. HUD hides whenever bubble, hub, mini-player, or radial hover menu is visible
        comp.set_file_drag_over(false);
        comp.settings.dnd = false;
        comp.settings.sys_monitor_enabled = true;
        comp.settings.sys_monitor_metrics.cpu = true;
        comp.sleeping = false;
        comp.hub_open = false;
        comp.bubbles.clear();
        assert!(comp.should_show_hud(), "HUD must show when idle");
        comp.hovered_pet = true;
        comp.activity.has_media_session = true;
        assert!(!comp.should_show_hud(), "HUD must hide behind hover mini-player/radial");
        comp.hovered_pet = false;
        assert!(comp.should_show_hud());

        // 5. Smooth 2D throw-bounce physics reaches wall bounds & settles cleanly on taskbar
        comp.settings.dock_to_taskbar = true;
        let wa = comp.last_wa;
        comp.win_x = 1000;
        comp.win_y = 300;
        comp.launch_throw_or_drop(wa, 2400.0, -1400.0);
        assert!(comp.flying, "Throw must start flying physics");
        for _ in 0..400 {
            comp.last_tick_at = Instant::now() - Duration::from_millis(16);
            comp.tick(wa, (500, 500), 0);
            if !comp.flying {
                break;
            }
        }
        assert!(!comp.flying, "Throw physics must settle cleanly on taskbar");
        assert!(comp.fly_bounces >= 1, "Hard throw must bounce off wall/floor");
        assert_eq!(comp.win_y, comp.taskbar_dock_y(wa), "Must settle cleanly at taskbar dock Y");

        // 6. Stacked bubbles: multiple bubbles stack upward (tail ONLY on bottom-most, NO shadow)
        comp.bubbles.clear();
        comp.hovered_pet = false;
        comp.hovered_radial = false;
        comp.activity.has_media_session = false;
        comp.win_x = 1000;
        comp.win_y = 600;
        let now = Instant::now();
        comp.show_bubble(BubbleState {
            badge: "Telegram".to_string(),
            title: "Владимир".to_string(),
            text: "Го проверять новые фичи!".to_string(),
            color_swatch: None,
            accent_border: None,
            actions: Vec::new(),
            copyable_text: Some("Го проверять новые фичи!".to_string()),
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(10)),
            is_break: false,
        });
        comp.show_bubble(BubbleState {
            badge: "Хватит сидеть!".to_string(),
            title: String::new(),
            text: "Пора встать и размяться!".to_string(),
            color_swatch: None,
            accent_border: Some(ColorF::rgb(248, 113, 113)),
            actions: vec![
                BubbleActionBtn { id: "break_done".to_string(), label: "Уже отдохнул".to_string(), primary: true },
                BubbleActionBtn { id: "break_snooze".to_string(), label: "+10 мин".to_string(), primary: false },
            ],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: None,
            is_break: true,
        });
        assert_eq!(comp.bubbles.len(), 2, "Two bubbles must stack");
        comp.render_main(&d2d, &mut surf);
        let area0 = comp.hit_zones.iter().find(|z| z.action == HitAction::BubbleArea(0)).expect("bubble 0 hit").rect;
        let area1 = comp.hit_zones.iter().find(|z| z.action == HitAction::BubbleArea(1)).expect("bubble 1 hit").rect;
        assert!(area1.y + area1.h < area0.y, "Upper stacked bubble must sit cleanly above bottom bubble");

        // Dump stacked bubbles PNG for visual inspection
        let dump_dir = std::path::PathBuf::from(r"C:\Users\vaban\.gemini\antigravity\brain\4bc87f9f-7cfb-4891-8584-7ced612955b8\scratch");
        let _ = std::fs::create_dir_all(&dump_dir);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_stacked_bubbles.png"), &surf);

        // 7. Hovering pet activates radial menu, hides transient bubbles, keeps permanent break bubble!
        comp.hovered_pet = true;
        assert!(comp.is_radial_active(), "Hovering pet must activate radial menu");
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        assert!(comp.hit_zones.iter().any(|z| z.action == HitAction::BubbleArea(0)), "Permanent break bubble stays visible");
        assert!(!comp.hit_zones.iter().any(|z| z.action == HitAction::BubbleArea(1)), "Transient bubble hides behind hover radial");

        // 8. Radial 4-side adaptive placement (Top / Bottom / Left / Right)
        use crate::radial_menu::{RadialAction, RadialMenuState, RadialSide};
        let side_top = RadialMenuState::pick_side((1280, 1250, 1210, 1180, 1350, 1320), wa, 1.25, false);
        assert_eq!(side_top, RadialSide::Top, "Taskbar middle pet -> Top");
        let side_top_occ = RadialMenuState::pick_side((1280, 1250, 1210, 1180, 1350, 1320), wa, 1.25, true);
        assert!(matches!(side_top_occ, RadialSide::Left | RadialSide::Right), "Taskbar pet with top occupied -> Left/Right");
        let side_bottom = RadialMenuState::pick_side((1280, 70, 1210, 10, 1350, 130), wa, 1.25, false);
        assert_eq!(side_bottom, RadialSide::Bottom, "Top-edge pet -> Bottom");
        let side_left = RadialMenuState::pick_side((2510, 700, 2450, 630, 2560, 770), wa, 1.25, false);
        assert_eq!(side_left, RadialSide::Left, "Right-edge pet -> Left");
        let side_right = RadialMenuState::pick_side((50, 700, 0, 630, 110, 770), wa, 1.25, false);
        assert_eq!(side_right, RadialSide::Right, "Left-edge pet -> Right");

        // Render pet + 4-button radial menu at full open progress with hovered tooltip & dump composite PNG
        comp.bubbles.clear();
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        let mut rad = RadialMenuState::default();
        rad.progress = 1.0;
        rad.hovered_action = Some(RadialAction::AwayBreak);
        let mut rad_surf = LayeredSurface::new(&d2d, 260, 260).expect("rad_surf");
        let bounds = comp.pet_screen_bounds();
        rad.render(&d2d, &mut rad_surf, bounds, wa, 1.25, Lang::Ru, true, true, false, false).expect("radial render");
        assert_eq!(rad.hits.len(), 4, "Radial menu must have 4 clickable buttons");
        let _ = rad_surf.end_draw_to_dib();
        save_composite_radial_png(
            &dump_dir.join("verify_radial_top.png"),
            &surf,
            comp.win_x,
            comp.win_y,
            &rad_surf,
            rad.win_x,
            rad.win_y,
        );

        // 9. Manual "Я ушёл" break timer with configurable N-sec grace + K-min minimum + grumbling
        comp.settings.idle_reset_min = 5;
        comp.settings.away_grace_sec = 20;
        comp.settings.min_break_min = 2;
        comp.settings.dnd = false;
        comp.active_work_sec = 1800;
        comp.bubbles.clear();
        comp.toggle_away_break();
        assert!(comp.away_started_at.is_some(), "Away mode must be active");

        // 9a. Input during the N-second (20s) grace window does NOT interrupt break & updates live countdown!
        assert!(comp.bubbles.iter().any(|b| b.is_away_countdown() && b.title == "00:20"));
        comp.hovered_pet = false;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_away_countdown.png"), &surf);
        comp.away_started_at = Some(Instant::now() - Duration::from_secs(15));
        comp.on_one_second_tick(100);
        assert!(comp.away_started_at.is_some(), "Input inside N-sec grace must not end away break");
        assert!(comp.bubbles.iter().any(|b| b.is_away_countdown() && b.title == "00:05"), "Live countdown must tick down to 00:05");
        assert_eq!(comp.active_work_sec, 1800, "Work timer stays paused during away break");

        // 9a2. Once N-sec finishes while user is idle, countdown bubble auto-clears and idle timer runs
        comp.away_started_at = Some(Instant::now() - Duration::from_secs(21));
        comp.on_one_second_tick(5000);
        assert!(comp.away_started_at.is_some(), "Idle after grace keeps away break running");
        assert!(!comp.bubbles.iter().any(|b| b.is_away_countdown()), "Countdown bubble clears once N-sec expires");

        // 9b. Returning after 20s grace + 45s idle (< 2 min minimum) -> grumble, work timer NOT reset!
        comp.away_started_at = Some(Instant::now() - Duration::from_secs(20 + 45));
        comp.on_one_second_tick(200);
        assert!(comp.away_started_at.is_none(), "Input after grace must end away break");
        assert_eq!(comp.active_work_sec, 1800, "Too-short break must NOT reset work timer");
        assert_eq!(comp.mood, CompanionMood::Angry, "Pal must grumble on too-short break");

        // 9c. Clicking "Я ушёл" (break_done) on break reminder starts N-sec grace, grumbles if < K min, keeps reminder!
        comp.show_break_bubble(false);
        assert!(comp.break_reminded);
        comp.handle_hit_action(HitAction::BubbleAction(0, "break_done".to_string()));
        assert!(comp.away_started_at.is_some(), "break_done must start away grace countdown");
        assert_eq!(comp.active_work_sec, 1800, "break_done must NOT immediately reset timer");
        comp.away_started_at = Some(Instant::now() - Duration::from_secs(20 + 30));
        comp.on_one_second_tick(100);
        assert_eq!(comp.active_work_sec, 1800, "Returned too early from reminder -> timer stays");
        assert!(comp.break_reminded, "Reminder stays active after too-short return");
        assert_eq!(comp.mood, CompanionMood::Angry);

        // 9d. Stepping away for 20s grace + 130s idle (>= 2 min K, even though < 5 min auto-idle!) -> resets timer & counts break!
        let breaks_before = comp.daily_stats.data.today.breaks;
        comp.toggle_away_break();
        comp.away_started_at = Some(Instant::now() - Duration::from_secs(20 + 130));
        comp.on_one_second_tick(200);
        assert!(comp.away_started_at.is_none());
        assert_eq!(comp.active_work_sec, 0, "Valid away break (>= K min) must reset work timer");
        assert!(!comp.break_reminded, "Valid break clears reminder");
        assert_eq!(comp.daily_stats.data.today.breaks, breaks_before + 1);
        assert_eq!(comp.mood, CompanionMood::Happy);

        // 9d. Auto-idle grumble: during active break reminder, stepping away 45s (< 5 min) and returning makes Pal grumble
        comp.break_reminded = true;
        comp.prev_idle_sec = 45;
        comp.last_short_break_grumble = Instant::now() - Duration::from_secs(120);
        comp.on_one_second_tick(100);
        assert_eq!(comp.mood, CompanionMood::Angry, "Short idle return during reminder must grumble");
    }

    fn write_rgba_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
        if let Ok(file) = std::fs::File::create(path) {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            if let Ok(mut writer) = enc.write_header() {
                let _ = writer.write_image_data(rgba);
            }
        }
    }

    fn save_pbgra_png(path: &std::path::Path, surf: &LayeredSurface) {
        let w = surf.width as u32;
        let h = surf.height as u32;
        let pbgra = surf.copy_bgra_bytes();
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for i in 0..(w * h) as usize {
            let b = pbgra[i * 4] as f32;
            let g = pbgra[i * 4 + 1] as f32;
            let r = pbgra[i * 4 + 2] as f32;
            let a = pbgra[i * 4 + 3] as f32 / 255.0;
            let inv = 1.0 - a;
            rgba[i * 4] = (r + 22.0 * inv).clamp(0.0, 255.0) as u8;
            rgba[i * 4 + 1] = (g + 27.0 * inv).clamp(0.0, 255.0) as u8;
            rgba[i * 4 + 2] = (b + 38.0 * inv).clamp(0.0, 255.0) as u8;
            rgba[i * 4 + 3] = 255;
        }
        write_rgba_png(path, w, h, &rgba);
    }

    fn save_composite_radial_png(
        path: &std::path::Path,
        main_surf: &LayeredSurface,
        mx: i32,
        my: i32,
        rad_surf: &LayeredSurface,
        rx: i32,
        ry: i32,
    ) {
        let w = rad_surf.width as i32;
        let h = rad_surf.height as i32;
        let mp = main_surf.copy_bgra_bytes();
        let rp = rad_surf.copy_bgra_bytes();
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let mut r = 22.0f32;
                let mut g = 27.0f32;
                let mut b = 38.0f32;
                // Underlay main pet window
                let sx = rx + x - mx;
                let sy = ry + y - my;
                if sx >= 0 && sx < main_surf.width && sy >= 0 && sy < main_surf.height {
                    let mi = ((sy * main_surf.width + sx) * 4) as usize;
                    let ma = mp[mi + 3] as f32 / 255.0;
                    r = mp[mi + 2] as f32 + r * (1.0 - ma);
                    g = mp[mi + 1] as f32 + g * (1.0 - ma);
                    b = mp[mi] as f32 + b * (1.0 - ma);
                }
                // Overlay radial buttons
                let ri = ((y * w + x) * 4) as usize;
                let ra = rp[ri + 3] as f32 / 255.0;
                r = rp[ri + 2] as f32 + r * (1.0 - ra);
                g = rp[ri + 1] as f32 + g * (1.0 - ra);
                b = rp[ri] as f32 + b * (1.0 - ra);
                let oi = ((y * w + x) * 4) as usize;
                rgba[oi] = r.clamp(0.0, 255.0) as u8;
                rgba[oi + 1] = g.clamp(0.0, 255.0) as u8;
                rgba[oi + 2] = b.clamp(0.0, 255.0) as u8;
                rgba[oi + 3] = 255;
            }
        }
        write_rgba_png(path, w as u32, h as u32, &rgba);
    }
}
