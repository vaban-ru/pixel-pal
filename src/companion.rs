//! Complete companion state machine, physics, timers, reactions, Pixel Hub,
//! Mini-Player, Speech Bubbles, and Direct2D software rendering for `main` and `hud`.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::achievements::{self, FriendshipRank, UnlockNotice};
use crate::activity::{ActivityPayload, TypingSession};
use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::daily_stats::{
    avg_cpm, format_duration, format_epoch_ms_short, local_date_key, local_hour_min,
    DailyStatsStore,
};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::notifications::WinNotification;
use crate::parachute::{Parachute, PAD_X, PAD_Y};
use crate::remote_display::RemoteServerHandle;
use crate::skin_engine::{
    render_skin, CompiledSkin, CompanionMood, EquippedSlots, IdleSceneKind, PixelStage,
    RenderState, WallStickSide, STAGE_CX, STAGE_CY, STAGE_H, STAGE_W, WALL_SLIME_MAX_STRETCH_V,
    WALL_SLIME_PAD_V,
};
use crate::skins::{is_builtin_skin, load_single_skin, validate_skin_json};
use crate::smoke_timer::SmokeTimer;
use crate::sound::{self, SoundKind};
use crate::storage::{self, AchievementsData, AppSettings};
use crate::sys_monitor::SysMetricsPayload;
use crate::sys_monitor_fmt::{build_hud_rows, has_any_enabled_metric, LevelClass};
use crate::updater::UpdateInfo;
use crate::viral_cards::{self, DailyWrappedInput};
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
    SE,
}

const IDLE_FILTER_ARM_MS: u64 = 15_000;
const IDLE_MOUSE_DIST_LOGICAL_PX: f32 = 120.0;
const IDLE_MOUSE_TRAVEL_LOGICAL_PX: f32 = 220.0;
const IDLE_BURST_RESET_MS: u64 = 1500;
const IDLE_ZERO_DELTA_WINDOW_SEC: u64 = 6;

/// Filters out accidental micro-mouse bumps (e.g. bumping the desk or optical sensor jitter)
/// and direct clicks/navigation on the companion itself so the rest / break timer only resets
/// on deliberate user interaction outside the companion:
/// - any keyboard press or extra mouse button (`explicit_seq` increments),
/// - any left/right mouse click outside the companion (`primary_mouse_seq` increments),
/// - deliberate mouse movement beyond a DPI-scaled deadzone from the resting cursor anchor, or
/// - sustained non-motion OS input (e.g. scrolling the mouse wheel outside Hub).
#[derive(Clone, Debug)]
pub struct IdleFilter {
    initialized: bool,
    last_real_activity: Instant,
    prev_tick_at: Instant,
    anchor: (i32, i32),
    prev_cursor: (i32, i32),
    prev_raw_idle_ms: u64,
    last_explicit_seq: u64,
    last_primary_mouse_seq: u64,
    burst_travel_px: f32,
    burst_last_move: Option<Instant>,
    zero_delta_count: u32,
    zero_delta_last: Option<Instant>,
    was_filtering: bool,
}

impl IdleFilter {
    pub fn new(now: Instant, explicit_seq: u64, primary_mouse_seq: u64) -> Self {
        Self {
            initialized: false,
            last_real_activity: now,
            prev_tick_at: now,
            anchor: (0, 0),
            prev_cursor: (0, 0),
            prev_raw_idle_ms: 0,
            last_explicit_seq: explicit_seq,
            last_primary_mouse_seq: primary_mouse_seq,
            burst_travel_px: 0.0,
            burst_last_move: None,
            zero_delta_count: 0,
            zero_delta_last: None,
            was_filtering: false,
        }
    }

    pub fn mark_active(
        &mut self,
        now: Instant,
        cursor: (i32, i32),
        explicit_seq: u64,
        primary_mouse_seq: u64,
    ) {
        self.initialized = true;
        self.last_real_activity = now;
        self.prev_tick_at = now;
        self.anchor = cursor;
        self.prev_cursor = cursor;
        self.prev_raw_idle_ms = 0;
        self.last_explicit_seq = explicit_seq;
        self.last_primary_mouse_seq = primary_mouse_seq;
        self.burst_travel_px = 0.0;
        self.burst_last_move = None;
        self.zero_delta_count = 0;
        self.zero_delta_last = None;
        self.was_filtering = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        now: Instant,
        raw_idle_ms: u64,
        cursor: (i32, i32),
        dpi_scale: f32,
        explicit_seq: u64,
        primary_mouse_seq: u64,
        force_filter: bool,
        ignore_companion_click: bool,
        ignore_companion_move: bool,
    ) -> u64 {
        if !self.initialized {
            self.initialized = true;
            self.prev_tick_at = now;
            self.anchor = cursor;
            self.prev_cursor = cursor;
            self.prev_raw_idle_ms = raw_idle_ms;
            self.last_explicit_seq = explicit_seq;
            self.last_primary_mouse_seq = primary_mouse_seq;
            self.last_real_activity = now
                .checked_sub(Duration::from_millis(raw_idle_ms))
                .unwrap_or(now);
            self.was_filtering = raw_idle_ms >= IDLE_FILTER_ARM_MS || force_filter;
            return raw_idle_ms;
        }

        let dt_ms = now.saturating_duration_since(self.prev_tick_at).as_millis() as u64;
        self.prev_tick_at = now;

        let tracked_before = now.duration_since(self.last_real_activity).as_millis() as u64;
        let effective_before = tracked_before.max(raw_idle_ms);
        let should_filter = self.was_filtering
            || effective_before >= IDLE_FILTER_ARM_MS
            || force_filter;

        if !should_filter {
            self.last_real_activity = now
                .checked_sub(Duration::from_millis(raw_idle_ms))
                .unwrap_or(now);
            self.anchor = cursor;
            self.prev_cursor = cursor;
            self.prev_raw_idle_ms = raw_idle_ms;
            self.last_explicit_seq = explicit_seq;
            self.last_primary_mouse_seq = primary_mouse_seq;
            self.burst_travel_px = 0.0;
            self.burst_last_move = None;
            self.zero_delta_count = 0;
            self.zero_delta_last = None;
            return raw_idle_ms;
        }

        if !self.was_filtering {
            self.was_filtering = true;
            self.anchor = self.prev_cursor;
            self.burst_travel_px = 0.0;
            self.burst_last_move = None;
            self.zero_delta_count = 0;
            self.zero_delta_last = None;
        }

        let explicit_changed = explicit_seq != self.last_explicit_seq;
        self.last_explicit_seq = explicit_seq;

        let primary_mouse_changed = primary_mouse_seq != self.last_primary_mouse_seq;
        self.last_primary_mouse_seq = primary_mouse_seq;

        let step_dist = ((cursor.0 - self.prev_cursor.0) as f32)
            .hypot((cursor.1 - self.prev_cursor.1) as f32);
        let expected_raw_idle_ms = self.prev_raw_idle_ms.saturating_add(dt_ms);
        let raw_dropped = raw_idle_ms.saturating_add(45) < expected_raw_idle_ms;
        let dpi = dpi_scale.max(1.0);

        let mut real_activity =
            explicit_changed || (primary_mouse_changed && !ignore_companion_click);

        if !real_activity && ignore_companion_move {
            // Re-anchor inside open Hub / companion UI so moving between the pet and Hub tabs
            // (or closing Hub) never trips the 120px distance threshold while resting.
            self.anchor = cursor;
            self.burst_travel_px = 0.0;
            self.burst_last_move = None;
        } else if !real_activity && step_dist > 0.0 {
            let burst_expired = self
                .burst_last_move
                .map(|t| now.duration_since(t) > Duration::from_millis(IDLE_BURST_RESET_MS))
                .unwrap_or(true);
            if burst_expired {
                self.burst_travel_px = 0.0;
            }
            self.burst_travel_px += step_dist;
            self.burst_last_move = Some(now);

            let dist_from_anchor = ((cursor.0 - self.anchor.0) as f32)
                .hypot((cursor.1 - self.anchor.1) as f32);
            if dist_from_anchor >= IDLE_MOUSE_DIST_LOGICAL_PX * dpi
                || self.burst_travel_px >= IDLE_MOUSE_TRAVEL_LOGICAL_PX * dpi
            {
                real_activity = true;
            }
        }

        if !real_activity && (ignore_companion_click || ignore_companion_move) {
            // Clicking or wheel-scrolling on the companion drops OS raw_idle_ms to 0 on both
            // press and release with 0px cursor delta; do not misclassify those as wake-ups.
            self.zero_delta_count = 0;
            self.zero_delta_last = None;
        } else if !real_activity && raw_dropped && step_dist == 0.0 {
            match self.zero_delta_last {
                Some(prev) if now.duration_since(prev) <= Duration::from_secs(IDLE_ZERO_DELTA_WINDOW_SEC) => {
                    if now.duration_since(prev) >= Duration::from_millis(80) {
                        self.zero_delta_count += 1;
                        self.zero_delta_last = Some(now);
                    }
                }
                _ => {
                    self.zero_delta_count = 1;
                    self.zero_delta_last = Some(now);
                }
            }
            if self.zero_delta_count >= 2 {
                real_activity = true;
            }
        }

        self.prev_cursor = cursor;
        self.prev_raw_idle_ms = raw_idle_ms;

        if real_activity {
            self.last_real_activity = now;
            self.anchor = cursor;
            self.burst_travel_px = 0.0;
            self.burst_last_move = None;
            self.zero_delta_count = 0;
            self.zero_delta_last = None;
            self.was_filtering = false;
            0
        } else {
            let tracked = now.duration_since(self.last_real_activity).as_millis() as u64;
            if raw_idle_ms > tracked {
                self.last_real_activity = now
                    .checked_sub(Duration::from_millis(raw_idle_ms))
                    .unwrap_or(now);
                raw_idle_ms
            } else {
                tracked
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionTimerState {
    Working(u64),
    Resting(u64),
}

const BREAK_SNOOZE_MIN: u32 = 10;
const AUTO_BREAK_MIN_WORK_SEC: u64 = 5 * 60;
const AUTO_WELCOME_LONG_REST_SEC: u64 = 5 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoReturnWelcome {
    pub counted_break: bool,
    pub rested_sec: u64,
}

#[derive(Clone, Copy)]
struct BreakSnooze {
    until: Instant,
    target_min: u32,
}

fn format_clock_hms(sec: u64) -> String {
    let h = sec / 3600;
    let m = (sec % 3600) / 60;
    let s = sec % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[derive(Clone, Copy, Debug)]
struct PetStageLayout {
    px_scale: f32,
    draw_w: f32,
    draw_h: f32,
    pet_x: f32,
    pet_y: f32,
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
    HubNotifDismiss(usize),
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
pub enum ClickTrick {
    Somersault,
    Vanish,
    CursorJuggle,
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
    pub launch_args: String,
    pub activation_type: String,
}

#[derive(Clone, Debug)]
pub struct NotifClickTarget {
    pub primary_id: String,
    pub app_name: String,
    pub launch_args: String,
    pub activation_type: String,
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

struct OverlayDibCache {
    sig: u64,
    hover_sig: u64,
    width: i32,
    height: i32,
    hit_zones: Vec<HitZone>,
    hub_rect: Option<UiRect>,
    hub_max_scroll: f32,
    overlay_below_pet: bool,
    last_top_overlay_bottom_y: Option<i32>,
    bgra: Vec<u8>,
}

struct OverlayHasher(u64);

impl OverlayHasher {
    #[inline]
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    #[inline]
    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 ^= x as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
    #[inline]
    fn u8(&mut self, v: u8) {
        self.0 ^= v as u64;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
    #[inline]
    fn bool(&mut self, v: bool) {
        self.u8(v as u8);
    }
    #[inline]
    fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
    #[inline]
    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    #[inline]
    fn finish(self) -> u64 {
        self.0
    }
}

/// Pure-CPU crisp pixel-art bitmaps for every floating particle symbol (up to 11x11).
/// Legend: `.` transparent, `#` primary particle color, `+` bright highlight, `*` warm accent.
fn particle_glyph_bitmap(sym: &str) -> &'static [&'static str] {
    match sym {
        "✦" => &[
            "....#....",
            "....#....",
            "...###...",
            "..##+##..",
            "####+####",
            "..##+##..",
            "...###...",
            "....#....",
            "....#....",
        ],
        "✨" => &[
            "...#.......",
            "...#....*..",
            "..###..*+*",
            ".##+##..*..",
            "###+###....",
            ".##+##.....",
            "..###...#..",
            "...#...#+#.",
            "...#....#..",
        ],
        "★" => &[
            "....#....",
            "....#....",
            "...###...",
            "####+####",
            ".##+++##.",
            "..#####..",
            "..##.##..",
            ".##...##.",
            ".#.....#.",
        ],
        "⚡" => &[
            ".....###.",
            "....##+..",
            "...##+...",
            "..####...",
            ".####+##.",
            "....##+..",
            "...##+...",
            "..##.....",
            ".##......",
        ],
        "♪" => &[
            "....####.",
            "....#++#.",
            "....#..#.",
            "....#....",
            "....#....",
            "..###....",
            ".##+##...",
            ".#####...",
            "..###....",
        ],
        "♫" => &[
            "...#######.",
            "...#+++++#.",
            "...#.....#.",
            "...#.....#.",
            "...#.....#.",
            ".###...###.",
            "##+##.##+##",
            "#####.#####",
            ".###...###.",
        ],
        "💧" => &[
            "....#....",
            "...###...",
            "...###...",
            "..##+##..",
            ".##+####.",
            ".##+####.",
            ".#######.",
            "..#####..",
            "...###...",
        ],
        "💨" => &[
            "....####...",
            "........##.",
            ".######..#.",
            ".......##..",
            "........... ",
            "..#####....",
            ".......##..",
            "...####....",
        ],
        "💥" => &[
            "....#....",
            ".#..#..#.",
            "..#.#.#..",
            "..##+##..",
            "##++*++##",
            "..##+##..",
            "..#.#.#..",
            ".#..#..#.",
            "....#....",
        ],
        "🏆" => &[
            ".#########.",
            "##.#####.##",
            "#..#+++#..#",
            "##.#####.##",
            "...#####...",
            "....###....",
            "....###....",
            "...#####...",
            "..#######..",
        ],
        "💫" => &[
            "....#......",
            "...#+#...*.",
            "..#####..*.",
            "...###....#",
            "....#.....#",
            ".#.......#.",
            "..##...##..",
            "....###....",
        ],
        "📋" => &[
            "...###...",
            "..#####..",
            ".##...##.",
            ".#.+++.#.",
            ".#.....#.",
            ".#.+++.#.",
            ".#.....#.",
            ".#.++..#.",
            ".#######.",
        ],
        "💢" => &[
            "..#...#..",
            "..#...#..",
            "###...###",
            ".........",
            "###...###",
            "..#...#..",
            "..#...#..",
        ],
        "!" => &[
            "...###...",
            "...#+#...",
            "...###...",
            "...###...",
            "...###...",
            "....#....",
            ".........",
            "...###...",
            "...###...",
        ],
        "..." => &[
            "...........",
            "...........",
            "...........",
            ".##..##..##",
            ".##..##..##",
            "...........",
        ],
        "♥" | "❤" => &[
            ".##...##.",
            "####.####",
            "#+#######",
            "#########",
            ".#######.",
            "..#####..",
            "...###...",
            "....#....",
        ],
        "🔥" => &[
            "....#....",
            "...###...",
            "..#####..",
            ".###*###.",
            ".##***##.",
            "###*+*###",
            ".##***##.",
            "..#####..",
            "...###...",
        ],
        "☕" => &[
            "..#..#...",
            "...#..#..",
            ".#######.",
            ".#+++++##",
            ".######.#",
            ".######.#",
            ".#######.",
            "..#####..",
            ".#######.",
        ],
        "🚬" => &[
            "........#..",
            ".......#...",
            "........#..",
            "........... ",
            ".++++++###.",
            ".++++++#*#.",
        ],
        "z" | "Z" => &[
            ".#######.",
            "......##.",
            ".....##..",
            "....##...",
            "...##....",
            "..##.....",
            ".#######.",
        ],
        _ => &[
            "....#....",
            "....#....",
            "...###...",
            "..##+##..",
            "####+####",
            "..##+##..",
            "...###...",
            "....#....",
            "....#....",
        ],
    }
}

/// Rasterizes a floating particle glyph into a stack-allocated 13x13 premultiplied BGRA32 buffer
/// with an automatic crisp 1px dark pixel outline (ZERO heap allocation, ZERO Direct2D/DWrite).
fn rasterize_particle_pbgra(sym: &str, color: ColorF) -> (u32, u32, [u8; 13 * 13 * 4]) {
    const DIM: usize = 13;
    let rows = particle_glyph_bitmap(sym);
    let gh = rows.len().min(11);
    let gw = rows.iter().map(|r| r.trim_end().len()).max().unwrap_or(1).min(11);
    let ox = (DIM - gw) / 2;
    let oy = (DIM - gh) / 2;

    let mut grid = [[0u8; DIM]; DIM];
    for (y, row) in rows.iter().take(gh).enumerate() {
        for (x, ch) in row.as_bytes().iter().take(gw).enumerate() {
            let code = match ch {
                b'#' => 1,
                b'+' => 2,
                b'*' => 3,
                _ => 0,
            };
            if code != 0 {
                grid[oy + y][ox + x] = code;
            }
        }
    }

    let pr = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let pg = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let pb = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let hr = ((pr as u16 * 45 + 255 * 55) / 100) as u8;
    let hg = ((pg as u16 * 45 + 255 * 55) / 100) as u8;
    let hb = ((pb as u16 * 45 + 255 * 55) / 100) as u8;
    // Dark outline rgba(10, 14, 23, 184) premultiplied
    const OA: u32 = 184;
    const OB: u8 = ((23 * OA + 127) / 255) as u8;
    const OG: u8 = ((14 * OA + 127) / 255) as u8;
    const OR: u8 = ((10 * OA + 127) / 255) as u8;

    let mut buf = [0u8; DIM * DIM * 4];
    for y in 0..DIM {
        for x in 0..DIM {
            let off = (y * DIM + x) * 4;
            match grid[y][x] {
                1 => {
                    buf[off] = pb;
                    buf[off + 1] = pg;
                    buf[off + 2] = pr;
                    buf[off + 3] = 255;
                }
                2 => {
                    buf[off] = hb;
                    buf[off + 1] = hg;
                    buf[off + 2] = hr;
                    buf[off + 3] = 255;
                }
                3 => {
                    // Warm golden sparkle highlight
                    buf[off] = 128;
                    buf[off + 1] = 236;
                    buf[off + 2] = 255;
                    buf[off + 3] = 255;
                }
                _ => {
                    let has_neighbor = (x > 0 && grid[y][x - 1] != 0)
                        || (x + 1 < DIM && grid[y][x + 1] != 0)
                        || (y > 0 && grid[y - 1][x] != 0)
                        || (y + 1 < DIM && grid[y + 1][x] != 0);
                    if has_neighbor {
                        buf[off] = OB;
                        buf[off + 1] = OG;
                        buf[off + 2] = OR;
                        buf[off + 3] = OA as u8;
                    }
                }
            }
        }
    }
    (DIM as u32, DIM as u32, buf)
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
    pub id: u64,
    pub badge: String,
    pub title: String,
    pub text: String,
    pub color_swatch: Option<String>,
    pub accent_border: Option<ColorF>,
    pub actions: Vec<BubbleActionBtn>,
    pub copyable_text: Option<String>,
    pub click_notif: Option<NotifClickTarget>,
    pub click_open_settings_tab: Option<String>,
    pub click_open_hub_tab: Option<HubTab>,
    pub expires_at: Option<Instant>,
    pub is_break: bool,
}

enum BubbleAnchor {
    Pet { head: f32, feet: f32 },
    Above(f32),
    Below(f32),
}

impl BubbleState {
    pub fn is_away_countdown(&self) -> bool {
        self.actions.iter().any(|a| a.id == "away_cancel")
    }

    pub fn is_smoke_prompt(&self) -> bool {
        self.actions.iter().any(|a| a.id.starts_with("smoke:"))
    }

    pub fn is_persistent_prompt(&self) -> bool {
        self.is_break
            || self.is_away_countdown()
            || self.alarm().is_some()
            || self.is_smoke_prompt()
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

/// What is needed to take back the last skin dropped on the pet.
struct DroppedSkinUndo {
    prev_id: String,
    saved_id: String,
    /// Previous contents of `saved_id`, if the drop replaced an existing skin.
    overwritten: Option<String>,
}

pub struct CompanionState {
    pub bus: EventBus,
    pub settings: AppSettings,
    pub achievements: AchievementsData,
    pub daily_stats: DailyStatsStore,
    pub fullscreen: bool,
    torch: Option<(Instant, bool)>,
    last_find: Option<Instant>,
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
    pub hover_pet_since: Option<Instant>,
    pub radial_delay_fired: bool,
    pub hovered_ui: bool,
    pub hovered_radial: bool,
    pub radial_bridge: bool,
    pub radial_suppressed: bool,
    pub hover_leave_at: Option<Instant>,
    pub pending_achievement_notices: Vec<UnlockNotice>,
    pub last_clean_flash_at: Option<Instant>,
    pub last_screenshot_flash_at: Option<Instant>,
    pub last_typing_cpm: f32,
    pub last_typing_at: Option<Instant>,
    pub bubble_hovered: bool,
    pub next_bubble_uid: u64,
    pub bubbles_paused_rem: Vec<(u64, Duration)>,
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
    pub last_bounce_sfx_at: Option<Instant>,
    pub flying: bool,
    pub punishment_flight: bool,
    pub swipe_in_floor_y: Option<f32>,
    pub swipe_in_rising: bool,
    pub last_swipe_in_at: Option<Instant>,
    pub swipe_out_active: bool,
    pub swipe_out_exit_y: f32,
    pub swipe_out_started_at: Option<Instant>,
    pub pre_swipe_out_pos: Option<(i32, i32)>,
    pub(crate) parachute: Parachute,
    pub(crate) chute_layer: Option<PixelStage>,
    pub gravity_dropping: bool,
    pub drop_vy: f32,
    pub throws_until_slime: u32,
    pub throw_can_stick: bool,
    pub stuck_wall: Option<WallStickSide>,
    pub stuck_anchor_win: (i32, i32),
    pub stuck_pull: f32,
    pub prefer_left: bool,
    pub temp_scale: Option<f64>,

    // Pokes and punishments. Gentle cursor strokes are tracked by motion::Runtime.
    pub poke_times: VecDeque<Instant>,
    pub angry_until: Option<Instant>,
    pub strike_until: Option<Instant>,
    pub punish_end: Option<Instant>,
    pub eating_cursor_until: Option<Instant>,
    pub last_punish_idx: usize,
    pub active_trick: Option<(ClickTrick, Instant, Duration)>,
    pub last_trick_idx: usize,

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
    pub motion: crate::motion::Runtime,
    pub last_tick_at: Instant,

    // Break & sleep timers
    pub active_work_sec: u64,
    pub idle_sec: u64,
    pub prev_idle_sec: u64,
    pub idle_filter: IdleFilter,
    companion_click_down_until: Option<Instant>,
    companion_click_suppress_until: Option<Instant>,
    last_hub_mouse_seq: u64,
    pub break_reminded: bool,
    pub break_escalated: bool,
    pub break_reminded_at: Option<Instant>,
    break_snooze: Option<BreakSnooze>,
    pub away_started_at: Option<Instant>,
    pub pending_auto_return_welcome: Option<AutoReturnWelcome>,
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
    pub sys_volume: Option<u8>,
    pub sys_muted: bool,
    dropped_skin_undo: Option<DroppedSkinUndo>,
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
    pub overlay_below_pet: bool,
    pub last_top_overlay_bottom_y: Option<i32>,
    pub smoke_timer: SmokeTimer,
    pub smoke_break_until: Option<Instant>,
    pub smoke_onboard_active_sec: u32,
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
    pub clip_history: crate::clip_spool::ClipSpool,
    pub hit_zones: Vec<HitZone>,
    overlay_dib_cache: Option<OverlayDibCache>,
    pub needs_redraw: bool,
    pub hud_needs_redraw: bool,
}

impl CompanionState {
    pub fn new(bus: EventBus, settings: AppSettings, mut achievements: AchievementsData, dpi_scale: f32) -> Self {
        let skin = load_single_skin(&settings.active_skin_id);
        let compiled_skin = CompiledSkin::compile(skin);
        let now = Instant::now();
        let (win_w, win_h) = compute_main_window_size(settings.scale, dpi_scale);
        let init_mood = if settings.dnd {
            CompanionMood::Sleepy
        } else {
            CompanionMood::Neutral
        };
        let daily_stats = DailyStatsStore::load();
        let today_key = local_date_key();
        let mut startup_notices = achievements::migrate_if_needed(&mut achievements, &daily_stats.data, &today_key);
        startup_notices.extend(achievements::roll_day(&mut achievements, &today_key));
        if !startup_notices.is_empty() {
            let _ = storage::save_achievements(&achievements);
        }
        let mut s = Self {
            fullscreen: false,
            torch: None,
            last_find: None,
            bus,
            settings,
            achievements,
            daily_stats,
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
            hover_pet_since: None,
            radial_delay_fired: false,
            hovered_ui: false,
            hovered_radial: false,
            radial_bridge: false,
            radial_suppressed: false,
            hover_leave_at: None,
            pending_achievement_notices: Vec::new(),
            last_clean_flash_at: None,
            last_screenshot_flash_at: None,
            last_typing_cpm: 0.0,
            last_typing_at: None,
            bubble_hovered: false,
            next_bubble_uid: 1,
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
            last_bounce_sfx_at: None,
            flying: false,
            punishment_flight: false,
            swipe_in_floor_y: None,
            swipe_in_rising: false,
            last_swipe_in_at: None,
            swipe_out_active: false,
            swipe_out_exit_y: 0.0,
            swipe_out_started_at: None,
            pre_swipe_out_pos: None,
            parachute: Parachute::Off,
            chute_layer: None,
            gravity_dropping: false,
            drop_vy: 0.0,
            throws_until_slime: 6 + (i18n::rand_u64() % 2) as u32,
            throw_can_stick: false,
            stuck_wall: None,
            stuck_anchor_win: (0, 0),
            stuck_pull: 0.0,
            prefer_left: false,
            temp_scale: None,
            poke_times: VecDeque::new(),
            angry_until: None,
            strike_until: None,
            punish_end: None,
            eating_cursor_until: None,
            last_punish_idx: 0,
            active_trick: None,
            last_trick_idx: 0,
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
            motion: crate::motion::Runtime::new(now),
            last_tick_at: now,
            active_work_sec: 0,
            idle_sec: 0,
            prev_idle_sec: 0,
            idle_filter: IdleFilter::new(
                now,
                crate::activity::explicit_input_seq(),
                crate::activity::primary_mouse_seq(),
            ),
            companion_click_down_until: None,
            companion_click_suppress_until: None,
            last_hub_mouse_seq: crate::activity::primary_mouse_seq(),
            break_reminded: false,
            break_escalated: false,
            break_reminded_at: None,
            break_snooze: None,
            away_started_at: None,
            pending_auto_return_welcome: None,
            last_short_break_grumble: now - Duration::from_secs(120),
            sleeping: false,
            last_sec_tick: now,
            greeted: false,
            last_easter_egg: now,
            activity: ActivityPayload {
                activity: "idle".to_string(),
                is_typing: false,
                typing_cpm: 0,
                is_music: false,
                is_watching: false,
                is_cleaning: false,
                is_in_call: false,
                app_name: String::new(),
                window_title: String::new(),
                media_position: 0,
                media_source: String::new(),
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
            sys_volume: None,
            sys_muted: false,
            dropped_skin_undo: None,
            pending_trash_files: Vec::new(),
            pending_update: None,
            file_drag_over: false,
            drop_glow: 0.0,
            notif_group_app: String::new(),
            notif_group_count: 0,
            notif_group_at: now - Duration::from_secs(60),
            bubbles: Vec::new(),
            copied_bubble: None,
            overlay_below_pet: false,
            last_top_overlay_bottom_y: None,
            smoke_timer: SmokeTimer::load(),
            smoke_break_until: None,
            smoke_onboard_active_sec: 0,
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
            clip_history: if cfg!(test) {
                crate::clip_spool::ClipSpool::new_for_tests()
            } else {
                crate::clip_spool::ClipSpool::new()
            },
            hit_zones: Vec::new(),
            overlay_dib_cache: None,
            needs_redraw: true,
            hud_needs_redraw: true,
        };
        if s.settings.memory.consent != Some(true) {
            s.trigger_startup_greeting();
        }
        if !startup_notices.is_empty() {
            s.handle_achievement_unlocks(startup_notices);
        }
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
        self.motion.anim = Default::default();
        self.compiled_skin = CompiledSkin::compile(skin);
        if let Some(ref rh) = self.remote_handle {
            rh.set_skin_name(skin_name);
        }
        self.needs_redraw = true;
    }

    pub fn play_sfx(&self, kind: SoundKind) {
        if self.activity.is_in_call {
            return;
        }
        let volume = kind.volume(&self.settings);
        if volume == 0 {
            return;
        }
        if let Some(remote) = self.remote_handle.as_ref().filter(|r| r.is_connected()) {
            let route = self.settings.remote_display_sound.as_str();
            if matches!(route, "phone" | "both") {
                remote.push_sound(kind, volume);
            }
            if route == "phone" {
                return;
            }
        }
        if matches!(kind, SoundKind::Notify) {
            sound::play_notification_sound(
                volume as u8,
                &self.settings.custom_notification_sound,
            );
        } else {
            sound::play_sound(kind, volume);
        }
    }

    fn play_bounce_sfx(&mut self, impact_speed: f32, now: Instant) {
        if self.fly_bounces > 6 {
            return;
        }
        if self
            .last_bounce_sfx_at
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(55))
        {
            return;
        }
        self.last_bounce_sfx_at = Some(now);
        let d = self.dpi_scale.max(1.0);
        let kind = if impact_speed >= 900.0 * d {
            SoundKind::BounceHard
        } else {
            SoundKind::BounceSoft
        };
        self.play_sfx(kind);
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
        if self.rest_timer_seconds(Instant::now()).is_some() {
            true
        } else if self.is_radial_active() {
            self.bubbles.iter().any(|b| b.is_persistent_prompt())
        } else {
            !self.bubbles.is_empty()
        }
    }

    pub fn is_effectively_asleep(&self) -> bool {
        self.sleeping || self.settings.dnd
    }

    pub fn wearing_headphones(&self) -> bool {
        !self.is_effectively_asleep()
            && (self.activity.is_music
                || self.activity.activity == "music"
                || self.activity.activity == "gaming")
    }

    pub fn head_top_virtual_y(&self) -> i32 {
        let base = self.compiled_skin.head_top_virtual_y(
            achievements::equipped_in(&self.achievements, achievements::EquipSlot::Head),
            self.wearing_headphones(),
        );
        // Use a static worst-case vertical margin for the skin's movement style instead of live
        // `motion.anim.pose.dy` so open overlays never bounce under the cursor or bust OverlayDibCache.
        let motion_lift = match self.compiled_skin.motion.style.as_str() {
            "floating" => -8,
            "rigid" => 0,
            _ => -2,
        };
        let levitate_pad = if !self.is_effectively_asleep()
            && !self.break_reminded
            && achievements::equipped_in(&self.achievements, achievements::EquipSlot::Aura)
                == Some("aura_levitate")
        {
            -7
        } else {
            0
        };
        (base + motion_lift + levitate_pad).max(4)
    }

    pub fn overlay_bottom_screen_y(&self) -> Option<i32> {
        if self.overlay_occupies_top() {
            self.last_top_overlay_bottom_y
        } else {
            None
        }
    }

    pub fn dismiss_transient_bubbles_for_hub(&mut self) {
        self.bubbles.retain(|b| b.is_persistent_prompt());
    }

    pub(crate) fn has_continuous_stage_vfx(&self, now: Instant) -> bool {
        let is_asleep = self.is_effectively_asleep();
        let has_active_aura = !is_asleep
            && achievements::equipped_in(&self.achievements, achievements::EquipSlot::Aura).is_some();
        let animated_mood = matches!(
            self.mood,
            CompanionMood::Sleepy
                | CompanionMood::Angry
                | CompanionMood::Dizzy
                | CompanionMood::Thinking
                | CompanionMood::Heart
                | CompanionMood::Excited
                | CompanionMood::Wink
                | CompanionMood::Suspicious
                | CompanionMood::Glitch
        );
        let audio_active = !is_asleep && self.audio_bands.iter().any(|&b| b > 0.03);
        let smoke_active = !is_asleep && self.smoke_break_until.is_some_and(|u| now < u);
        let cursor_eat = self.eating_cursor_until.is_some_and(|u| now < u);
        let glitch_active = self.glitch_until.is_some_and(|u| now < u);
        has_active_aura
            || animated_mood
            || audio_active
            || smoke_active
            || cursor_eat
            || glitch_active
            || (!is_asleep && self.activity.is_in_call)
            || (!is_asleep && self.idle_scene != IdleSceneKind::None)
            || self.active_trick.is_some()
            || self.stuck_wall.is_some()
            || self.flying
            || self.parachute.visible()
            || self.break_escalated
            || (!is_asleep && self.activity.is_cleaning)
            || (!is_asleep && self.activity.is_typing)
            || (!is_asleep && (self.activity.is_music || self.activity.activity == "music"))
    }

    fn free_parachute_buffers_if_inactive(&mut self) {
        if !self.parachute.visible() {
            if self.chute_layer.is_some() {
                self.chute_layer = None;
            }
            let normal_bytes = STAGE_W * STAGE_H * 4;
            if self.pbgra_buf.capacity() > normal_bytes * 2 {
                self.pbgra_buf.truncate(normal_bytes);
                self.pbgra_buf.shrink_to(normal_bytes);
            }
        }
    }

    pub fn set_hovered_pet(&mut self, over: bool) {
        if over && !self.flying && !self.gravity_dropping {
            if !self.hovered_pet {
                self.hovered_pet = true;
                self.hover_pet_since = Some(Instant::now());
                self.radial_delay_fired = false;
            }
        } else if self.hovered_pet {
            self.hovered_pet = false;
            self.hover_pet_since = None;
            self.radial_delay_fired = false;
        }
    }

    // Transparent pixels receive no mouse messages. Sample the global cursor on
    // each frame without changing the native button hover or click targets.
    pub fn update_radial_bridge(&mut self, menu: &crate::radial_menu::RadialMenuState, cursor: (i32, i32)) {
        let inside = menu.progress > 0.001
            && !self.is_desktop_hidden()
            && !self.flying
            && !self.gravity_dropping
            && menu.keeps_open(cursor, self.pet_screen_bounds(), self.dpi_scale);
        if self.radial_bridge != inside {
            self.radial_bridge = inside;
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }
    }

    /// True when the hover semi-radial quick-action menu should be open around the pet.
    pub fn is_radial_active(&self) -> bool {
        let hover_ok = if self.hovered_radial || self.radial_bridge {
            true
        } else if self.hovered_pet {
            self.settings.radial_hover_delay_ms == 0
                || self.hover_pet_since.is_none_or(|since| {
                    since.elapsed() >= Duration::from_millis(self.settings.radial_hover_delay_ms as u64)
                })
        } else {
            false
        };
        hover_ok
            && !self.radial_suppressed
            && !self.dragging
            && !self.flying
            && !self.gravity_dropping
            && !self.hub_open
            && !self.file_drag_over
            && !crate::settings_ui::popup_open()
    }

    fn pet_stage_layout(&self, surface_w: f32, surface_h: f32) -> PetStageLayout {
        let sc = self.effective_scale() as f32 * self.dpi_scale;
        let pet_w = (PET_BASE_W * sc).round();
        let pet_h = (PET_BASE_H * sc).round();
        let px_scale = (pet_w / STAGE_W as f32).min(pet_h / STAGE_H as f32).max(0.1);
        let draw_w = (STAGE_W as f32 * px_scale).round();
        let draw_h = (STAGE_H as f32 * px_scale).round();
        let pet_x = ((surface_w - draw_w) * 0.5).round();
        let pet_y = (surface_h - pet_h + (pet_h - draw_h) * 0.5).round();
        PetStageLayout {
            px_scale,
            draw_w,
            draw_h,
            pet_x,
            pet_y,
        }
    }

    /// Screen-space `(min_x, max_x, min_y, max_y)` for `(win_x, win_y)` so the pet body
    /// can reach all 4 monitor edges even when `scale < 1.0` keeps the overlay canvas at 1.0x.
    pub fn drag_bounds(&self, wa: MonitorWorkArea) -> (i32, i32, i32, i32) {
        let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
        let min_x = wa.work.x - lay.pet_x.round() as i32;
        let max_x = (wa.work.x + wa.work.w - (lay.pet_x + lay.draw_w).round() as i32).max(min_x);
        let min_y = wa.work.y - lay.pet_y.round() as i32;
        let max_y = (wa.monitor.y + wa.monitor.h - self.win_h + 16).max(min_y);
        (min_x, max_x, min_y, max_y)
    }

    /// Computes `(win_x, win_y)` so the pet's slime cushion sits flush against the target monitor edge.
    pub fn wall_stick_anchor(&self, wa: MonitorWorkArea, side: WallStickSide) -> (i32, i32) {
        let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
        let (min_x, max_x, min_y, _) = self.drag_bounds(wa);
        let floor_y = self.taskbar_dock_y(wa);
        match side {
            WallStickSide::Left => {
                let edge_in_win = lay.pet_x
                    + (STAGE_CX as f32 + self.compiled_skin.rel_left as f32 - WALL_SLIME_PAD_V)
                        * lay.px_scale;
                let x = wa.work.x - edge_in_win.round() as i32;
                let y = self.win_y.clamp(min_y, floor_y);
                (x, y)
            }
            WallStickSide::Right => {
                let edge_in_win = lay.pet_x
                    + (STAGE_CX as f32 + self.compiled_skin.rel_right as f32 + WALL_SLIME_PAD_V)
                        * lay.px_scale;
                let x = wa.work.x + wa.work.w - edge_in_win.round() as i32;
                let y = self.win_y.clamp(min_y, floor_y);
                (x, y)
            }
            WallStickSide::Top => {
                let edge_in_win = lay.pet_y
                    + (STAGE_CY as f32 + self.compiled_skin.rel_top as f32 - WALL_SLIME_PAD_V)
                        * lay.px_scale;
                let x = self.win_x.clamp(min_x, max_x);
                let y = wa.work.y - edge_in_win.round() as i32;
                (x, y)
            }
        }
    }

    pub fn wall_stick_stretch_px(&self, pull: f32) -> i32 {
        let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
        (pull.clamp(0.0, 1.0) * WALL_SLIME_MAX_STRETCH_V * lay.px_scale).round() as i32
    }

    fn stick_to_wall(&mut self, wa: MonitorWorkArea, side: WallStickSide, now: Instant) {
        self.cancel_flight();
        self.gravity_dropping = false;
        self.throw_can_stick = false;
        self.throws_until_slime = 6 + (i18n::rand_u64() % 2) as u32;
        self.stuck_wall = Some(side);
        self.stuck_pull = 0.0;
        self.idle_scene = IdleSceneKind::None;
        let anchor = self.wall_stick_anchor(wa, side);
        self.win_x = anchor.0;
        self.win_y = anchor.1;
        self.stuck_anchor_win = anchor;
        self.shake_until = Some(now + Duration::from_millis(240));
        self.set_mood(CompanionMood::Surprised, 1800);
        self.spawn_particle("💧", ColorF::rgb(74, 222, 128));
        self.spawn_particle("✦", ColorF::rgb(134, 239, 172));
        self.play_sfx(SoundKind::SlimeStick);
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    // At a monitor edge, most of the transparent canvas may be on another display.
    pub fn pet_work_area(&self) -> MonitorWorkArea {
        let (x, y, ..) = self.pet_screen_bounds();
        crate::win_monitor::get_monitor_work_area_for_point(x, y)
    }

    /// Returns `(cx, cy, left, top, right, bottom)` of the pet's opaque body in physical screen coordinates.
    pub fn pet_screen_bounds(&self) -> (i32, i32, i32, i32, i32, i32) {
        let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
        let head_top_v = self.head_top_virtual_y() as f32;
        let foot_v = self.compiled_skin.foot_floor_virtual_y() as f32;
        let l = self.win_x
            + (lay.pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_left as f32) * lay.px_scale).round() as i32;
        let r = self.win_x
            + (lay.pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_right as f32) * lay.px_scale).round() as i32;
        let t = self.win_y + (lay.pet_y + head_top_v * lay.px_scale).round() as i32;
        let b = self.win_y + (lay.pet_y + foot_v * lay.px_scale).round() as i32;
        ((l + r) / 2, (t + b) / 2, l, t, r, b)
    }

    fn alloc_bubble_id(&mut self) -> u64 {
        let id = self.next_bubble_uid.max(1);
        self.next_bubble_uid = id.wrapping_add(1).max(1);
        id
    }

    pub fn show_bubble(&mut self, mut bubble: BubbleState) {
        if self.strike_until.map(|t| Instant::now() < t).unwrap_or(false)
            && !bubble.is_persistent_prompt()
        {
            return;
        }
        if bubble.id == 0 {
            bubble.id = self.alloc_bubble_id();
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
        if let Some(ref target) = bubble.click_notif {
            if let Some(pos) = self.bubbles.iter().position(|b| {
                b.click_notif
                    .as_ref()
                    .map(|t| t.app_name.eq_ignore_ascii_case(&target.app_name))
                    .unwrap_or(false)
            }) {
                self.bubbles[pos] = bubble;
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
                return;
            }
        }

        // Newest bubble enters at bottom (index 0, with tail), pushing existing bubbles upward!
        let insert_at = usize::from(
            self.bubbles.first().is_some_and(|b| b.alarm().is_some()) && bubble.alarm().is_none(),
        );
        self.bubbles.insert(insert_at, bubble);
        if self.bubbles.len() > 4 {
            self.trim_bubbles();
        }
        self.copied_bubble = None;
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    pub fn clear_bubble(&mut self) {
        self.bubbles
            .retain(|b| !self.settings.dnd && b.is_persistent_prompt());
        self.copied_bubble = None;
        self.bubbles_paused_rem.clear();
        self.pending_trash_files.clear();
        self.dropped_skin_undo = None;
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    pub fn clear_bubble_at(&mut self, idx: usize) {
        if idx < self.bubbles.len() {
            let removed = self.bubbles.remove(idx);
            if removed.actions.iter().any(|a| a.id == "drop_trash_confirm") {
                self.pending_trash_files.clear();
            }
            if removed.actions.iter().any(|a| a.id == "drop_skin_undo") {
                self.dropped_skin_undo = None;
            }
            self.copied_bubble = None;
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }
    }

    /// True when the companion's bubble menu (Pixel Hub) or an attached quick popup is open.
    pub fn is_menu_open(&self) -> bool {
        self.hub_open || crate::settings_ui::popup_open() || crate::clip_slots::menu_open()
    }

    /// Automatic reactions share this rule. Explicit actions (e.g. file confirmations) still work.
    pub(crate) fn can_speak(&self) -> bool {
        !self.settings.dnd && !self.activity.is_in_call && !self.is_menu_open()
    }

    pub fn is_mini_player_visible(&self) -> bool {
        !self.hub_open
            && !self.has_visible_bubbles()
            && (self.hovered_pet || self.hovered_ui || self.hovered_radial || self.radial_bridge)
            && self.settings.mini_player_enabled
            && self.activity.has_media_session
            && !self.sleeping
            && !self.settings.dnd
            && !self.dragging
            && !self.flying
            && !self.gravity_dropping
    }

    pub fn overlay_occupies_top(&self) -> bool {
        (self.is_mini_player_visible() || self.has_visible_bubbles()) && !self.overlay_below_pet
    }

    pub fn overlay_occupies_bottom(&self) -> bool {
        (self.is_mini_player_visible() || self.has_visible_bubbles()) && self.overlay_below_pet
    }

    /// True when any Direct2D vector/text overlay (Pixel Hub, Rest Timer, Speech Bubbles,
    /// or Mini-Player) is currently visible on the main surface. Floating particles are
    /// pure-CPU pixel art and deliberately excluded so ambient animations execute ZERO D2D.
    pub fn has_active_d2d_overlay(&self) -> bool {
        if self.is_desktop_hidden() {
            return false;
        }
        if self.hub_open {
            return true;
        }
        let now = Instant::now();
        if self.rest_timer_seconds(now).is_some() {
            return true;
        }
        let radial_active = self.is_radial_active();
        let has_bubbles = self
            .bubbles
            .iter()
            .any(|b| !radial_active || b.is_persistent_prompt());
        has_bubbles || self.is_mini_player_visible()
    }

    pub fn should_show_hud(&self) -> bool {
        self.settings.sys_monitor_enabled
            && !self.user_hidden
            && !self.hidden_for_fs
            && !self.remote_hidden
            && !self.swipe_out_active
            && !self.sleeping
            && !self.has_visible_bubbles()
            && !self.hub_open
            && !self.is_mini_player_visible()
            && !self.is_radial_active()
            && has_any_enabled_metric(&self.settings.sys_monitor_metrics)
    }

    fn trigger_startup_greeting(&mut self) {
        if self.greeted || !self.can_speak() {
            return;
        }
        self.greeted = true;
        let rank = achievements::friendship_rank(&self.achievements);
        let lang = self.lang();
        let today = local_date_key();

        // Legend rank: anniversary or holiday celebration scene!
        if rank >= FriendshipRank::Legend
            && (achievements::is_anniversary_today(&self.achievements, &today)
                || achievements::is_holiday_today(&today))
        {
            self.idle_scene = IdleSceneKind::Celebration;
            self.scene_start = Instant::now();
            self.scene_dur = Duration::from_secs(8);
            self.set_mood(CompanionMood::Excited, 8000);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Легенда ★", "Legend ★").to_string(),
                title: String::new(),
                text: i18n::tr(lang, i18n::LEGEND_CELEBRATION_RU, i18n::LEGEND_CELEBRATION_EN).to_string(),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(251, 191, 36)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(Instant::now() + Duration::from_secs(8)),
                id: 0, is_break: false,
            });
            return;
        }

        // Acquaintance (1+ pts) unlocks startup greeting + waving paw
        if rank < FriendshipRank::Acquaintance {
            return;
        }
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
            id: 0, is_break: false,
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
            self.flush_pending_achievements();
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

    fn restore_pre_swipe_out_pos(&mut self) {
        if let Some((sx, sy)) = self.pre_swipe_out_pos.take() {
            self.win_x = sx;
            self.win_y = sy;
        }
    }

    pub(crate) fn cancel_flight(&mut self) {
        self.flying = false;
        self.punishment_flight = false;
        self.swipe_in_floor_y = None;
        self.swipe_in_rising = false;
        self.swipe_out_active = false;
        self.swipe_out_started_at = None;
        self.restore_pre_swipe_out_pos();
        self.parachute = Parachute::Off;
        self.fly_vx = 0.;
        self.fly_vy = 0.;
        self.fly_impact_until = None;
        self.free_parachute_buffers_if_inactive();
    }

    /// Launches the companion upward from below the bottom monitor edge with bounce physics
    /// so disconnecting the iOS PWA / External Display feels like swiping the pet back onto the PC screen.
    pub fn launch_swipe_in_from_bottom(&mut self, wa: MonitorWorkArea) {
        if self.swipe_out_active {
            self.cancel_flight();
        }
        let now = Instant::now();
        if self.dragging
            || self
                .last_swipe_in_at
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(1500))
        {
            return;
        }
        self.last_swipe_in_at = Some(now);
        self.last_tick_at = now;
        self.restore_pre_swipe_out_pos();

        let d = self.dpi_scale.max(1.0);
        let (b_min_x, b_max_x, b_min_y, _) = self.drag_bounds(wa);
        let taskbar_y = self.taskbar_dock_y(wa);
        let target_floor_y = if self.settings.dock_to_taskbar {
            taskbar_y
        } else {
            self.win_y.clamp(b_min_y, taskbar_y)
        } as f32;

        let target_x = self.win_x.clamp(b_min_x, b_max_x) as f32;
        let side: f32 = if (i18n::rand_u64() & 1) == 0 { 1.0 } else { -1.0 };
        let start_x = (target_x - side * 85.0 * d).clamp(b_min_x as f32, b_max_x as f32);
        let vx = ((target_x - start_x) * 1.45).clamp(-340.0 * d, 340.0 * d);

        let start_y = ((wa.monitor.y + wa.monitor.h + 12) as f32)
            .max(target_floor_y + self.win_h as f32 * 0.75);
        let desired_rise_above_floor =
            (330.0 * d).min((target_floor_y - b_min_y as f32 - 36.0 * d).max(110.0 * d));
        let apex_y = (target_floor_y - desired_rise_above_floor).max(b_min_y as f32 + 24.0 * d);
        let climb_px = (start_y - apex_y).max(160.0 * d);
        let gravity = 3800.0 * d;
        let vy = -(2.0 * gravity * climb_px).sqrt();

        self.cancel_flight();
        self.sleeping = false;
        self.stuck_wall = None;
        self.stuck_pull = 0.0;
        self.gravity_dropping = false;
        self.parachute = Parachute::Off;
        self.throw_can_stick = false;
        self.swipe_in_floor_y = Some(target_floor_y);
        self.swipe_in_rising = start_y > target_floor_y;
        self.fly_x = start_x;
        self.fly_y = start_y;
        self.win_x = start_x.round() as i32;
        self.win_y = start_y.round() as i32;
        self.fly_vx = vx;
        self.fly_vy = vy;
        self.fly_init_speed = vx.hypot(vy);
        self.fly_bounces = 0;
        self.fly_impact_until = None;
        self.flying = true;

        self.set_hovered_pet(false);
        self.hovered_ui = false;
        self.hovered_radial = false;
        self.radial_bridge = false;
        self.hover_leave_at = None;

        if !self.settings.dnd {
            self.set_mood(CompanionMood::Excited, 2600);
            self.spawn_particle("✦", ColorF::rgb(56, 189, 248));
            self.play_sfx(SoundKind::BounceSoft);
        }
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    /// Launches a calibrated ~240ms downward dive out through the bottom edge of the PC monitor
    /// when a remote display / iOS PWA connects in "auto" mode, synchronized with the PWA's
    /// 215ms delayed top-entry drop-in animation.
    pub fn launch_swipe_out_to_bottom(&mut self, wa: MonitorWorkArea) {
        if self.swipe_out_active {
            return;
        }
        if self.dragging {
            self.dragging = false;
            self.drag_moved = false;
        }

        let resting_x = self.pre_swipe_out_pos.map(|p| p.0).unwrap_or(self.win_x);
        let resting_y = self
            .pre_swipe_out_pos
            .map(|p| p.1)
            .or_else(|| self.swipe_in_floor_y.map(|y| y.round() as i32))
            .unwrap_or(self.win_y);
        let start_x = self.win_x as f32;
        let start_y = self.win_y as f32;

        // Clear pre_swipe_out_pos before cancel_flight so cancel_flight doesn't snap win_x/win_y
        // away from the pet's current visual launch position.
        self.pre_swipe_out_pos = None;
        self.cancel_flight();
        self.pre_swipe_out_pos = Some((resting_x, resting_y));

        let now = Instant::now();
        self.last_tick_at = now;
        self.last_swipe_in_at = None;
        self.swipe_out_started_at = Some(now);

        let d = self.dpi_scale.max(1.0);
        let exit_y = ((wa.monitor.y + wa.monitor.h + 24) as f32).max(start_y + 140.0 * d);
        let dist_y = (exit_y - start_y).max(120.0 * d);
        let duration_s = 0.24_f32;
        let gravity = 6800.0 * d;
        // dist_y = vy0 * T + 0.5 * g * T^2
        let vy0 = ((dist_y - 0.5 * gravity * duration_s * duration_s) / duration_s)
            .clamp(-320.0 * d, 3600.0 * d);

        self.sleeping = false;
        self.stuck_wall = None;
        self.stuck_pull = 0.0;
        self.gravity_dropping = false;
        self.parachute = Parachute::Off;
        self.throw_can_stick = false;
        self.swipe_out_active = true;
        self.swipe_out_exit_y = exit_y;
        self.fly_x = start_x;
        self.fly_y = start_y;
        self.win_x = start_x.round() as i32;
        self.win_y = start_y.round() as i32;
        self.fly_vx = 0.0;
        self.fly_vy = vy0;
        self.fly_init_speed = vy0.abs().max(900.0 * d);
        self.fly_bounces = 0;
        self.fly_impact_until = None;
        self.flying = true;

        self.set_hovered_pet(false);
        self.hovered_ui = false;
        self.hovered_radial = false;
        self.radial_bridge = false;
        self.hover_leave_at = None;
        self.hub_open = false;
        self.hit_zones.clear();

        if !self.settings.dnd {
            self.set_mood(CompanionMood::Excited, 1200);
            self.spawn_particle("✦", ColorF::rgb(56, 189, 248));
            self.play_sfx(SoundKind::BounceSoft);
        }
        self.needs_redraw = true;
        self.hud_needs_redraw = true;
    }

    /// Launch a throw or gravity drop when docked to the taskbar.
    /// `init_vx` and `init_vy` are in physical pixels per second.
    pub fn launch_throw_or_drop(&mut self, wa: MonitorWorkArea, init_vx: f32, init_vy: f32) {
        self.parachute = Parachute::Off;
        if !self.settings.dock_to_taskbar {
            self.flying = false;
            self.gravity_dropping = false;
            return;
        }
        let d = self.dpi_scale.max(1.0);
        let (min_x, max_x, _, _) = self.drag_bounds(wa);
        let docked_y = self.taskbar_dock_y(wa);
        let drop_dist = docked_y - self.win_y;
        let init_speed = init_vx.hypot(init_vy);

        if drop_dist > 0 || init_speed > 120.0 * d {
            self.fly_x = self.win_x.clamp(min_x, max_x) as f32;
            self.fly_y = self.win_y.min(docked_y) as f32;
            self.fly_vx = init_vx.clamp(-3200.0 * d, 3200.0 * d);
            self.fly_vy = init_vy.clamp(-2800.0 * d, 2800.0 * d);
            self.fly_init_speed = init_speed;
            self.fly_bounces = 0;
            self.fly_impact_until = None;
            self.flying = true;
            self.gravity_dropping = false;
            self.set_hovered_pet(false);
            self.hovered_ui = false;
            self.hovered_radial = false;
            self.radial_bridge = false;
            self.hover_leave_at = None;
            self.stuck_wall = None;
            self.stuck_pull = 0.0;
            if init_speed > 260.0 * d {
                self.throws_until_slime = self.throws_until_slime.saturating_sub(1);
                self.throw_can_stick = self.throws_until_slime == 0;
                // Preserve an imminent slime hit before the canopy could inflate.
                let projected_x = self.fly_x + self.fly_vx * 0.3;
                let wall_hit = self.throw_can_stick
                    && self.fly_vx.abs() > 220.0 * d
                    && !(min_x as f32..=max_x as f32).contains(&projected_x);
                if !wall_hit {
                    self.parachute = Parachute::launch(init_speed, d, i18n::rand_u64());
                }
            } else {
                self.throw_can_stick = false;
            }
            self.needs_redraw = true;

            if init_speed > 650.0 * d && !self.settings.dnd {
                self.set_mood(CompanionMood::Surprised, 2200);
            }
        } else {
            self.cancel_flight();
            self.gravity_dropping = false;
            self.win_x = self.win_x.clamp(min_x, max_x);
            self.win_y = docked_y;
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
                let smoke_changed = new_s.smoke_timer_enabled != self.settings.smoke_timer_enabled
                    || new_s.smoke_daily_limit != self.settings.smoke_daily_limit
                    || new_s.smoke_wake_hour != self.settings.smoke_wake_hour
                    || new_s.smoke_sleep_hour != self.settings.smoke_sleep_hour;
                self.settings = new_s;
                if smoke_changed {
                    self.smoke_timer.recalculate_for_settings(
                        chrono::Local::now(),
                        self.settings.smoke_timer_enabled,
                        self.settings.smoke_daily_limit,
                        self.settings.smoke_wake_hour,
                        self.settings.smoke_sleep_hour,
                    );
                }
                if skin_changed {
                    self.reload_skin();
                    if !is_builtin_skin(&self.settings.active_skin_id) {
                        let newly = achievements::record_custom_skin_equipped(&mut self.achievements);
                        self.handle_achievement_unlocks(newly);
                    }
                }
                if scale_changed {
                    let old_w = self.win_w;
                    let old_h = self.win_h;
                    let (nw, nh) = compute_main_window_size(self.effective_scale(), self.dpi_scale);
                    self.win_x += (old_w - nw) / 2;
                    self.win_y += old_h - nh;
                    self.win_w = nw;
                    self.win_h = nh;
                    let (min_x, max_x, min_y, max_y) = self.drag_bounds(wa);
                    self.win_x = self.win_x.clamp(min_x, max_x);
                    self.win_y = self.win_y.clamp(min_y, max_y);
                }
                if !self.settings.dock_to_taskbar {
                    self.cancel_flight();
                    self.stuck_wall = None;
                    self.stuck_pull = 0.0;
                }
                if dock_turned_on {
                    self.launch_throw_or_drop(wa, 0.0, 0.0);
                } else if let Some(side) = self.stuck_wall {
                    if scale_changed || skin_changed {
                        let anchor = self.wall_stick_anchor(wa, side);
                        self.win_x = anchor.0;
                        self.win_y = anchor.1;
                        self.stuck_anchor_win = anchor;
                    }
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
            // Sent either by this struct after applying a skin, or by a background worker (e.g. PNG-to-skin).
            AppEvent::SkinActivated(id) => {
                if self.settings.active_skin_id != id {
                    self.settings.active_skin_id = id;
                    let _ = storage::save_settings(&self.settings);
                    self.reload_skin();
                    if !is_builtin_skin(&self.settings.active_skin_id) {
                        let newly = achievements::record_custom_skin_equipped(&mut self.achievements);
                        self.handle_achievement_unlocks(newly);
                    }
                    if self.settings.dock_to_taskbar && self.last_wa.work.w > 0 {
                        self.snap_to_taskbar(self.last_wa);
                    }
                    self.set_mood(CompanionMood::Excited, 5000);
                    self.needs_redraw = true;
                }
            }
            AppEvent::AchievementsUpdated(data) => {
                self.achievements = data;
                self.needs_redraw = true;
            }
            AppEvent::SysMetrics(m) => {
                self.motion.cpu(now, m.cpu_pct);
                self.last_sys_metrics = Some(m);
                self.hud_needs_redraw = true;
            }
            AppEvent::AudioBeat(ab) => {
                self.audio_bands = ab.bands;
                if ab.beat {
                    self.beat_bounce = 5.0;
                    self.last_beat_time = now;
                }
                if ab.spike && self.can_speak() && self.bubbles.is_empty() {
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
                        id: 0, is_break: false,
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
                self.motion.fire("notification", now);
                self.on_win_notification(n);
            }
            AppEvent::WatcherStatus(ws) => {
                self.watcher_status = ws;
                self.needs_redraw = true;
            }
            AppEvent::WatcherDone(wd) => {
                let newly = achievements::record_watch_completed(&mut self.achievements, &local_date_key());
                self.handle_achievement_unlocks(newly);
                if wd.kind == "download" && self.can_speak() {
                    self.set_mood(CompanionMood::Excited, 4500);
                    self.play_sfx(SoundKind::Notify);
                    let text = match lang {
                        Lang::Ru => format!("Докачалось: {}!", wd.name),
                        Lang::En => format!("Download finished: {}!", wd.name),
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
                        id: 0, is_break: false,
                    });
                }
            }
            AppEvent::ClipboardHistoryAdd(ch) => {
                let (hh, mm) = local_hour_min();
                let time_str = format!("{hh:02}:{mm:02}");
                let changed = match ch {
                    crate::watcher::ClipboardHistoryPayload::Text(text) => {
                        self.clip_history.push_text(text, time_str)
                    }
                    crate::watcher::ClipboardHistoryPayload::Image {
                        width,
                        height,
                        bgra,
                    } => self.clip_history.push_image(width, height, bgra, time_str),
                    crate::watcher::ClipboardHistoryPayload::EncodedImage(img) => {
                        self.clip_history.push_encoded_image(img, time_str)
                    }
                };
                if changed && self.hub_open && self.hub_tab == HubTab::Clip {
                    self.needs_redraw = true;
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
                    launch_args: String::new(),
                    activation_type: String::new(),
                };
                self.on_win_notification(sample);
            }
            AppEvent::ResetBreakTimer => {
                self.active_work_sec = 0;
                self.break_reminded = false;
                self.break_escalated = false;
                self.break_reminded_at = None;
                self.break_snooze = None;
                self.away_started_at = None;
                self.pending_auto_return_welcome = None;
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
                    id: 0, is_break: false,
                });
            }
            AppEvent::ToggleAwayBreak => {
                self.toggle_away_break();
            }
            AppEvent::ResetWindowPosition => {
                self.cancel_flight();
                self.stuck_wall = None;
                self.stuck_pull = 0.0;
                self.win_x = wa.work.x + (wa.work.w - self.win_w) / 2;
                self.win_y = wa.work.y + (wa.work.h - self.win_h) / 2;
                if self.settings.dock_to_taskbar {
                    self.snap_to_taskbar(wa);
                }
                self.save_position();
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
            }
            #[cfg(target_os = "macos")]
            AppEvent::UpdateFailed(error) => {
                self.show_bubble(BubbleState::personal(error));
            }
            #[cfg(target_os = "macos")]
            AppEvent::CaptureFailed => {
                self.show_bubble(BubbleState::personal(i18n::capture_error(lang).into()));
            }
            AppEvent::ScreenshotDone { saved } => {
                self.last_screenshot_flash_at = Some(now);
                let newly = achievements::record_screenshot(&mut self.achievements, &local_date_key());
                self.handle_achievement_unlocks(newly);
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
                    id: 0, is_break: false,
                });
            }
            AppEvent::FileFeedback(text, success) => {
                self.motion.fire("files", now);
                self.set_mood(if success { CompanionMood::Happy } else { CompanionMood::Sad }, 3000);
                self.show_bubble(BubbleState {
                    badge: i18n::files::title(lang).into(),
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
                    id: 0, is_break: false,
                });
            }
            AppEvent::FilesDropped(paths) | AppEvent::ConfirmTrash(paths) => {
                self.motion.fire("files", now);
                self.on_files_dropped(paths);
            }
            AppEvent::UpdateAvailable(info) => {
                self.pending_update = Some(info.clone());
                if self.can_speak() {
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
                        id: 0, is_break: false,
                    });
                }
            }
            AppEvent::SmokeLogOffSchedule => {
                self.log_smoke_off_schedule();
            }
            AppEvent::SmokePromptTrigger => {
                self.settings.smoke_prompt_answered = false;
                let _ = storage::save_settings_file(&self.settings);
                self.bus.send(AppEvent::SmokeStateChanged);
                self.show_smoke_onboarding_bubble();
            }
            AppEvent::SmokeStateChanged => {
                self.needs_redraw = true;
            }
            AppEvent::CopyDailyCard => {
                self.copy_daily_wrapped_card();
            }
            AppEvent::TrashCompleted { first_name, result } => {
                let lang = self.lang();
                match result {
                    Ok(count) if count > 0 => {
                        self.last_clean_flash_at = Some(now);
                        let newly = achievements::record_drops_eaten(
                            &mut self.achievements,
                            &local_date_key(),
                            count as u64,
                        );
                        self.handle_achievement_unlocks(newly);
                        self.set_mood(CompanionMood::Happy, 3500);
                        let text = if count == 1 {
                            i18n::tr(
                                lang,
                                "Съел «{name}» и отправил в Корзину.",
                                if cfg!(target_os = "macos") {
                                    "Ate \"{name}\" and tossed it into Trash."
                                } else {
                                    "Ate \"{name}\" and tossed it into Recycle Bin."
                                },
                            )
                            .replace("{name}", &first_name)
                        } else {
                            i18n::tr(
                                lang,
                                "Съел {count} файл(ов) и отправил в Корзину.",
                                if cfg!(target_os = "macos") {
                                    "Ate {count} files and tossed them into Trash."
                                } else {
                                    "Ate {count} files and tossed them into Recycle Bin."
                                },
                            )
                            .replace("{count}", &count.to_string())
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
                            id: 0,
                            is_break: false,
                        });
                    }
                    Ok(_) | Err(_) => {
                        self.set_mood(CompanionMood::Surprised, 3000);
                        let text = i18n::tr(
                            lang,
                            "Не удалось отправить «{name}» в Корзину (файл занят, отмена или съёмный/сетевой диск).",
                            if cfg!(target_os = "macos") {
                                "Couldn't move \"{name}\" to Trash (in use, cancelled, or unsupported volume)."
                            } else {
                                "Couldn't move \"{name}\" to Recycle Bin (in use, cancelled, or removable/network drive)."
                            },
                        )
                        .replace("{name}", &first_name);
                        self.show_bubble(BubbleState {
                            badge: i18n::tr(
                                lang,
                                "Корзина",
                                if cfg!(target_os = "macos") {
                                    "Trash"
                                } else {
                                    "Recycle Bin"
                                },
                            )
                            .to_string(),
                            title: String::new(),
                            text,
                            color_swatch: None,
                            accent_border: Some(ColorF::rgb(248, 113, 113)),
                            actions: Vec::new(),
                            copyable_text: None,
                            click_notif: None,
                            click_open_settings_tab: None,
                            click_open_hub_tab: None,
                            expires_at: Some(now + Duration::from_secs(5)),
                            id: 0,
                            is_break: false,
                        });
                    }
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
        if self.activity.app_name != act.app_name && !act.app_name.is_empty() {
            self.motion.fire("switch", Instant::now());
        }
        if act.is_typing {
            self.last_typing_cpm = act.typing_cpm as f32;
            self.last_typing_at = Some(now);
        }
        self.activity = act.clone();
        if kind_changed {
            self.prev_activity_kind = prev_kind.clone();
            self.activity_since = now;
        }

        if act.is_cleaning && !prev_clean {
            self.last_clean_flash_at = Some(now);
            let newly = achievements::record_clean(&mut self.achievements, &local_date_key(), 1);
            self.handle_achievement_unlocks(newly);
        }

        if act.is_in_call && !prev_call {
            // Stop even a loud-sound reaction that arrived just before call detection.
            self.set_bubble_hovered(false);
            self.bubbles.retain(|b| !b.actions.is_empty() && b.alarm().is_none() && !b.is_break);
            self.copied_bubble = None;
            self.talk_until = None;
            self.talk_phase = 0;
            // Keep counting active work so a due break can be shown after hangup.
            self.break_reminded = false;
            self.break_escalated = false;
            self.break_reminded_at = None;
            self.hud_needs_redraw = true;
            if !self.settings.dnd && !self.is_menu_open() {
                self.set_mood(CompanionMood::Focus, 3500);
            }
        } else if !act.is_in_call && prev_call && self.can_speak() {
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
                id: 0, is_break: false,
            });
            self.last_activity_remark = now;
            return;
        }

        if !kind_changed || !self.can_speak() || self.sleeping || !self.bubbles.is_empty() {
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
                id: 0, is_break: false,
            });
        }
        self.needs_redraw = true;
    }

    fn on_typing_session(&mut self, ts: TypingSession) {
        let Some((cpm, is_record)) = self.daily_stats.record_typing_session(ts.keys, ts.duration_ms) else {
            return;
        };
        let newly = achievements::record_typing(&mut self.achievements, ts.keys, cpm);
        self.handle_achievement_unlocks(newly);
        crate::memory::STORE.with_borrow_mut(|m| m.record(&self.settings.memory, Some(cpm)));
        if is_record && self.can_speak() && self.bubbles.is_empty() {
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
                id: 0, is_break: false,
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
            launch_args: n.launch_args.clone(),
            activation_type: n.activation_type.clone(),
        });
        while self.notif_history.len() > 40 {
            self.notif_history.pop_back();
        }

        if self.activity.is_in_call {
            self.needs_redraw = true;
            return;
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
        if self.is_menu_open() {
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
            return;
        }
        self.show_bubble(BubbleState {
            badge,
            title,
            text,
            color_swatch: None,
            accent_border: Some(ColorF::rgb(56, 189, 248)),
            actions: Vec::new(),
            copyable_text: None,
            click_notif: Some(NotifClickTarget {
                primary_id: n.primary_id,
                app_name: n.app_name,
                launch_args: n.launch_args,
                activation_type: n.activation_type,
            }),
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(self.settings.notification_duration_sec.clamp(2, 30) as u64)),
            id: 0, is_break: false,
        });
    }

    fn on_clipboard_reaction(&mut self, cr: ClipboardReactionPayload) {
        if !self.can_speak() || self.sleeping {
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
            id: 0, is_break: false,
        });
    }

    fn on_system_event(&mut self, se: SystemEventPayload) {
        if !self.can_speak() {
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
            id: 0, is_break: false,
        });
    }

    fn activate_skin(&mut self, id: String) {
        self.settings.active_skin_id = id.clone();
        let _ = storage::save_settings(&self.settings);
        self.reload_skin();
        if !is_builtin_skin(&self.settings.active_skin_id) {
            let newly = achievements::record_custom_skin_equipped(&mut self.achievements);
            self.handle_achievement_unlocks(newly);
        }
        if self.settings.dock_to_taskbar && self.last_wa.work.w > 0 {
            self.snap_to_taskbar(self.last_wa);
        }
        self.bus.send(AppEvent::SkinActivated(id));
    }

    /// Saves and wears a dropped skin right away, so it is always in the skin list.
    fn apply_dropped_skin(&mut self, id: &str, name: &str, raw: &str) {
        let lang = self.lang();
        // A built-in id always loads the built-in skin, so the dropped one needs its own.
        let id = storage::custom_skin_id(id);
        let overwritten = storage::read_custom_skin(&id).filter(|old| old != raw);
        // Only the latest drop can be undone.
        self.bubbles.retain(|b| !b.actions.iter().any(|a| a.id == "drop_skin_undo"));
        let (text, actions) = match storage::save_custom_skin(&id, raw) {
            Ok(saved_id) => {
                self.dropped_skin_undo = Some(DroppedSkinUndo {
                    prev_id: self.settings.active_skin_id.clone(),
                    saved_id: saved_id.clone(),
                    overwritten,
                });
                self.activate_skin(saved_id);
                self.set_mood(CompanionMood::Excited, 6000);
                let text = match lang {
                    Lang::Ru => format!("О, новый прикид «{name}»! Добавил в список скинов."),
                    Lang::En => format!("Ooh, new look \"{name}\"! Added it to your skins."),
                };
                let undo = BubbleActionBtn {
                    id: "drop_skin_undo".to_string(),
                    label: i18n::tr(lang, "Вернуть прежний", "Switch back").to_string(),
                    primary: false,
                };
                (text, vec![undo])
            }
            Err(_) => {
                self.set_mood(CompanionMood::Sad, 3000);
                let text = i18n::tr(lang, "Не удалось сохранить скин.", "Could not save the skin.");
                (text.to_string(), Vec::new())
            }
        };
        self.show_bubble(BubbleState {
            badge: i18n::tr(lang, "Новый скин", "New Skin").to_string(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: None,
            actions,
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(Instant::now() + Duration::from_secs(15)),
            id: 0, is_break: false,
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
                                self.apply_dropped_skin(&skin.id, &skin.name, &val.cleaned_json);
                                return;
                            }
                        } else {
                            self.set_mood(CompanionMood::Sad, 3000);
                            self.show_bubble(BubbleState {
                                badge: i18n::tr(lang, "Новый скин", "New Skin").to_string(),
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
                                id: 0, is_break: false,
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
        // Only one confirmation can own the pending paths.
        self.bubbles.retain(|b| !b.actions.iter().any(|a| a.id == "drop_trash_confirm"));
        self.pending_trash_files = paths;
        self.set_mood(CompanionMood::Surprised, 4000);
        let text = if count == 1 {
            match lang {
                Lang::Ru => format!("Отправить «{first_name}» в Корзину?"),
                Lang::En if cfg!(target_os = "macos") => format!("Move \"{first_name}\" to Trash?"),
                Lang::En => format!("Move \"{first_name}\" to Recycle Bin?"),
            }
        } else {
            match lang {
                Lang::Ru => format!("Отправить {count} файл(ов) в Корзину?"),
                Lang::En if cfg!(target_os = "macos") => format!("Move {count} files to Trash?"),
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
                    label: if cfg!(target_os = "macos") {
                        i18n::tr(lang, "В корзину", "Trash").to_string()
                    } else {
                        i18n::tr(lang, "В корзину", "Recycle").to_string()
                    },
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
            id: 0, is_break: false,
        });
    }

    fn break_target_min(&self) -> u32 {
        self.break_snooze.map_or(self.settings.break_interval_min, |s| s.target_min)
    }

    pub fn show_break_bubble(&mut self, escalated: bool) {
        let lang = self.lang();
        self.break_reminded = true;
        self.break_escalated = escalated;
        if self.break_reminded_at.is_none() {
            self.break_reminded_at = Some(Instant::now());
        }
        let text = if escalated {
            i18n::pick_lang(lang, i18n::BREAK_ESCALATED_RU, i18n::BREAK_ESCALATED_EN).to_string()
        } else {
            i18n::break_soft_phrase(lang, self.break_target_min())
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
            id: 0, is_break: true,
        });
    }

    pub fn handle_achievement_unlocks(&mut self, newly: Vec<UnlockNotice>) {
        if newly.is_empty() {
            return;
        }
        let _ = storage::save_achievements(&self.achievements);
        crate::settings_ui::push_achievements(&self.achievements);
        self.motion.fire("achievement", Instant::now());
        for n in newly {
            if !self.pending_achievement_notices.contains(&n) {
                self.pending_achievement_notices.push(n);
            }
        }
        self.flush_pending_achievements();
    }

    pub fn flush_pending_achievements(&mut self) {
        if self.pending_achievement_notices.is_empty() || !self.can_speak() {
            return;
        }
        let notices = std::mem::take(&mut self.pending_achievement_notices);
        let lang = self.lang();
        self.set_mood(CompanionMood::Excited, 3800);
        self.trigger_hop(125.0, 1);
        self.spawn_particle("🏆", ColorF::rgb(251, 191, 36));
        self.spawn_particle("✨", ColorF::rgb(56, 189, 248));
        self.play_sfx(SoundKind::Notify);

        if notices.len() == 1 {
            let notice = &notices[0];
            let title = notice.format_title(lang.as_str());
            let item_id = notice.item_id();
            let item_name = achievements::item_by_id(item_id)
                .map(|i| i.name(lang.as_str()))
                .unwrap_or(item_id);
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Достижение!", "Achievement!").to_string(),
                title: String::new(),
                text: match lang {
                    Lang::Ru => format!("🏆 «{title}» — открыто: {item_name}!"),
                    Lang::En => format!("🏆 \"{title}\" — unlocked: {item_name}!"),
                },
                color_swatch: None,
                accent_border: Some(ColorF::rgb(251, 191, 36)),
                actions: vec![
                    BubbleActionBtn {
                        id: format!("ach_equip:{item_id}"),
                        label: i18n::tr(lang, "Надеть", "Equip").to_string(),
                        primary: true,
                    },
                    BubbleActionBtn {
                        id: "ach_later".to_string(),
                        label: i18n::tr(lang, "Позже", "Later").to_string(),
                        primary: false,
                    },
                ],
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: Some("achievements".to_string()),
                click_open_hub_tab: None,
                expires_at: Some(Instant::now() + Duration::from_secs(12)),
                id: 0, is_break: false,
            });
        } else {
            let count = notices.len();
            let pts = achievements::total_points(&self.achievements);
            let rank = achievements::friendship_rank(&self.achievements).title(lang.as_str());
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Новые награды!", "New rewards!").to_string(),
                title: String::new(),
                text: match lang {
                    Lang::Ru => format!("🏆 Открыто наград: {count}! Ранг «{rank}» ({pts} очк.). Нажми, чтобы посмотреть."),
                    Lang::En => format!("🏆 Unlocked {count} rewards! Rank \"{rank}\" ({pts} pts). Click to open."),
                },
                color_swatch: None,
                accent_border: Some(ColorF::rgb(251, 191, 36)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: Some("achievements".to_string()),
                click_open_hub_tab: None,
                expires_at: Some(Instant::now() + Duration::from_secs(12)),
                id: 0, is_break: false,
            });
        }
    }

    #[allow(dead_code)]
    fn check_achievements(&mut self) {
        let newly = achievements::evaluate_achievements(&mut self.achievements);
        self.handle_achievement_unlocks(newly);
    }

    /// Called on ~30-60ms timer tick from main message loop.
    /// Returns true if the window position moved during physics.
    pub fn tick(&mut self, wa: MonitorWorkArea, cursor_pos: (i32, i32), idle_ms: u64) -> bool {
        if self.torch.is_some() || self.bubbles.iter().any(|b| b.alarm().is_some()) {
            self.needs_redraw = true;
            if self.torch.is_some_and(|(t, _)| Instant::now() >= t) {
                self.torch = None
            }
        }
        let now = Instant::now();
        let mut pos_changed = false;
        self.last_wa = wa;

        // 0. Hover leave grace timer (allows moving seamlessly between pet and radial buttons)
        if let Some(leave_at) = self.hover_leave_at {
            if now >= leave_at {
                self.hover_leave_at = None;
                if !self.hovered_radial {
                    self.set_hovered_pet(false);
                    self.hovered_ui = false;
                    self.needs_redraw = true;
                    self.hud_needs_redraw = true;
                }
            }
        }
        if self.hovered_pet && !self.radial_delay_fired && self.is_radial_active() {
            self.radial_delay_fired = true;
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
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
        if let Some((_, start, dur)) = self.active_trick {
            if now.duration_since(start) >= dur {
                self.active_trick = None;
                self.needs_redraw = true;
            } else {
                self.needs_redraw = true;
            }
        }

        if self.strike_until.is_some_and(|t| now >= t) {
            self.strike_until = None;
            self.needs_redraw = true;
        }
        if self.smoke_break_until.is_some_and(|t| now >= t) {
            self.smoke_break_until = None;
            self.needs_redraw = true;
        }
        if let Some(until) = self.punish_end {
            if now >= until {
                self.punish_end = None;
                if self.temp_scale.is_some() {
                    let old_w = self.win_w;
                    let old_h = self.win_h;
                    self.temp_scale = None;
                    let (nw, nh) = compute_main_window_size(self.effective_scale(), self.dpi_scale);
                    self.win_x += (old_w - nw) / 2;
                    self.win_y += old_h - nh;
                    self.win_w = nw;
                    self.win_h = nh;
                    let (min_x, max_x, min_y, max_y) = self.drag_bounds(wa);
                    self.win_x = self.win_x.clamp(min_x, max_x);
                    self.win_y = self.win_y.clamp(min_y, max_y);
                    if self.settings.dock_to_taskbar && self.stuck_wall.is_none() {
                        self.snap_to_taskbar(wa);
                    }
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
                    id: 0, is_break: false,
                });
            }
        }

        let dt = now.duration_since(self.last_tick_at).as_secs_f32().clamp(0.004, 0.05);
        self.last_tick_at = now;

        // 3. Gaze tracking toward cursor (DPI-normalized & frame-rate independent)
        if self.settings.follow_cursor && !self.sleeping && !self.settings.dnd {
            let pet_cx = self.win_x + self.win_w / 2;
            let pet_cy = self.win_y + self.win_h - (PET_BASE_H * self.effective_scale() as f32 * self.dpi_scale * 0.5) as i32;
            let dx = (cursor_pos.0 - pet_cx) as f32;
            let dy = (cursor_pos.1 - pet_cy) as f32;
            let dist = dx.hypot(dy).max(1.0);
            let norm = (dist / (220.0 * self.dpi_scale.max(1.0))).min(1.0);
            self.target_gaze_x = (dx / dist) * norm;
            self.target_gaze_y = (dy / dist) * norm;
        } else {
            self.target_gaze_x = 0.0;
            self.target_gaze_y = 0.0;
        }
        let gx_diff = self.target_gaze_x - self.gaze_x;
        let gy_diff = self.target_gaze_y - self.gaze_y;
        if gx_diff.abs() > 0.01 || gy_diff.abs() > 0.01 {
            let gaze_alpha = 1.0 - (-12.0 * dt).exp();
            self.gaze_x += gx_diff * gaze_alpha;
            self.gaze_y += gy_diff * gaze_alpha;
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
                self.motion.double_blink = !self.motion.double_blink && i18n::rand_u64().is_multiple_of(6);
                let next_ms = if self.motion.double_blink { 135 } else { 2400 + (i18n::rand_u64() % 3400) };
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

        // 6. Prop 2-frame animation flip (~400ms) — only mark dirty if an activity prop is visible
        if now.duration_since(self.last_anim_flip) >= Duration::from_millis(380) {
            self.last_anim_flip = now;
            self.anim_frame = self.anim_frame.wrapping_add(1);
            let prop_visible = !self.is_effectively_asleep()
                && (self.activity.is_cleaning
                    || self.activity.is_typing
                    || self.activity.is_watching
                    || self.watcher_status.active
                    || matches!(
                        self.activity.activity.as_str(),
                        "cleaning"
                            | "gaming"
                            | "watching"
                            | "coding"
                            | "vibecoding"
                            | "typing"
                            | "chatting"
                            | "reading"
                    ));
            if prop_visible {
                self.needs_redraw = true;
            }
        }

        // 7. Audio beat bounce decay (frame-rate independent)
        if self.beat_bounce > 0.05 {
            self.beat_bounce *= (-9.0 * dt).exp();
            self.needs_redraw = true;
        } else {
            self.beat_bounce = 0.0;
        }

        // 8. Gravity hop, whole-pixel bobbing, shake, particles & all 8 idle mini-scenes (1-to-1 with companion.ts)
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
                let sym = if i18n::rand_u64().is_multiple_of(2) { "♪" } else { "♫" };
                self.spawn_particle(sym, ColorF::rgb(125, 211, 252));
            }
            if self.activity.is_cleaning && now.duration_since(self.last_clean_particle) >= Duration::from_millis(1000) {
                self.last_clean_particle = now;
                let sym = if i18n::rand_u64().is_multiple_of(2) { "✨" } else { "💨" };
                self.spawn_particle(sym, ColorF::rgb(251, 191, 36));
            }
            if self.activity.activity == "vibecoding" && now.duration_since(self.last_vibe_particle) >= Duration::from_millis(2600) {
                self.last_vibe_particle = now;
                let sym = if i18n::rand_u64().is_multiple_of(2) { "✨" } else { "⚡" };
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
            && self.stuck_wall.is_none()
            && !has_live_act && !self.motion_busy();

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
            } else if self.idle_scene == IdleSceneKind::None && now >= self.next_scene_at
                && !matches!(self.motion.anim.cue.event, "gesture" | "rare") {
                const BASE_POOL: &[(IdleSceneKind, u64)] = &[
                    (IdleSceneKind::CoffeeBreak, 6400),
                    (IdleSceneKind::ButterflyChase, 6800),
                    (IdleSceneKind::Juggling, 5800),
                    (IdleSceneKind::Stroll, 5600),
                    (IdleSceneKind::WaveHello, 4600),
                    (IdleSceneKind::ReadingChill, 6200),
                    (IdleSceneKind::GamingHandheld, 6000),
                    (IdleSceneKind::Nap, 7200),
                ];
                const FRIEND_POOL: &[(IdleSceneKind, u64)] = &[
                    (IdleSceneKind::CoffeeBreak, 6400),
                    (IdleSceneKind::ButterflyChase, 6800),
                    (IdleSceneKind::Juggling, 5800),
                    (IdleSceneKind::Stroll, 5600),
                    (IdleSceneKind::WaveHello, 4600),
                    (IdleSceneKind::ReadingChill, 6200),
                    (IdleSceneKind::GamingHandheld, 6000),
                    (IdleSceneKind::Nap, 7200),
                    (IdleSceneKind::Fishing, 6800),
                    (IdleSceneKind::Drawing, 6600),
                    (IdleSceneKind::PaperPlane, 5400),
                ];
                let pool = if achievements::friendship_rank(&self.achievements) >= FriendshipRank::Friend {
                    FRIEND_POOL
                } else {
                    BASE_POOL
                };
                let mut idx = (i18n::rand_u64() as usize) % pool.len();
                if pool[idx].0 == self.last_idle_scene {
                    idx = (idx + 1) % pool.len();
                }
                self.idle_scene = pool[idx].0;
                self.last_idle_scene = self.idle_scene;
                self.scene_start = now;
                self.scene_dur = Duration::from_millis(pool[idx].1);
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
                            self.scene_body_frame = Some(if (now_ms / 420).is_multiple_of(2) { "base" } else { "idle2" });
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
                            self.scene_body_frame = Some(if (now_ms / 300).is_multiple_of(2) { "base" } else { "idle2" });
                        }
                    }
                    IdleSceneKind::Juggling => {
                        self.scene_mood = Some(CompanionMood::Focus);
                        self.scene_gaze = Some(((t * 4.8).sin() * 0.65, -0.75));
                        self.scene_body_frame = Some(if (now_ms / 260).is_multiple_of(2) { "base" } else { "idle2" });
                    }
                    IdleSceneKind::Stroll => {
                        if p < 0.24 {
                            target_walk_x = -18.0 * (p / 0.24);
                            self.walk_dir = -1;
                            self.scene_gaze = Some((-0.8, 0.1));
                            self.scene_body_frame = Some(if (now_ms / 180).is_multiple_of(2) { "base" } else { "idle2" });
                        } else if p < 0.36 {
                            target_walk_x = -18.0;
                            self.scene_mood = Some(CompanionMood::Thinking);
                            self.scene_gaze = Some((-0.6, -0.4));
                        } else if p < 0.70 {
                            target_walk_x = -18.0 + 36.0 * ((p - 0.36) / 0.34);
                            self.walk_dir = 1;
                            self.scene_gaze = Some((0.8, 0.1));
                            self.scene_body_frame = Some(if (now_ms / 180).is_multiple_of(2) { "base" } else { "idle2" });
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
                            self.scene_body_frame = Some(if (now_ms / 180).is_multiple_of(2) { "base" } else { "idle2" });
                        }
                    }
                    IdleSceneKind::WaveHello => {
                        self.scene_mood = Some(if p > 0.55 && p < 0.80 { CompanionMood::Wink } else { CompanionMood::Happy });
                        self.scene_blush = 0.5;
                        self.scene_body_frame = Some(if (now_ms / 320).is_multiple_of(2) { "happy" } else { "base" });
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
                            self.scene_body_frame = Some(if (now_ms / 200).is_multiple_of(2) { "base" } else { "idle2" });
                        } else {
                            self.scene_mood = Some(CompanionMood::Excited);
                            self.scene_body_frame = Some("happy");
                            if !self.scene_mid_fired {
                                self.scene_mid_fired = true;
                                self.trigger_hop(98.0, 1);
                            }
                        }
                    }
                    IdleSceneKind::Nap => {
                        if p < 0.82 {
                            self.scene_mood = Some(CompanionMood::Sleepy);
                            self.scene_body_frame = Some("sleep");
                        } else {
                            self.scene_mood = Some(CompanionMood::Yawn);
                            self.scene_body_frame = Some("base");
                        }
                    }
                    IdleSceneKind::Fishing => {
                        self.scene_mood = Some(if p > 0.72 { CompanionMood::Excited } else { CompanionMood::Focus });
                        self.scene_gaze = Some((if self.prefer_left { -0.6 } else { 0.6 }, 0.45));
                        self.scene_body_frame = Some(if p > 0.72 { "happy" } else { "base" });
                    }
                    IdleSceneKind::Drawing => {
                        self.scene_mood = Some(CompanionMood::Focus);
                        self.scene_gaze = Some(((t * 3.0).sin() * 0.35, 0.4));
                        self.scene_body_frame = Some(if (now_ms / 280).is_multiple_of(2) { "base" } else { "idle2" });
                    }
                    IdleSceneKind::PaperPlane => {
                        self.scene_mood = Some(if p > 0.35 { CompanionMood::Excited } else { CompanionMood::Happy });
                        self.scene_gaze = Some((-0.6 + p * 1.4, -0.5 + (p * std::f32::consts::PI).sin() * -0.3));
                        self.scene_body_frame = Some(if p > 0.35 { "happy" } else { "base" });
                    }
                    IdleSceneKind::Celebration => {
                        self.scene_mood = Some(CompanionMood::Excited);
                        self.scene_blush = 0.6;
                        self.scene_body_frame = Some(if (now_ms / 260).is_multiple_of(2) { "happy" } else { "bounce" });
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

        // Buddy rank (10+ pts): rhythmic music dance sway when listening to music!
        if self.idle_scene == IdleSceneKind::None
            && !self.sleeping
            && !self.settings.dnd
            && !self.dragging
            && !self.flying
            && self.stuck_wall.is_none()
            && (self.activity.is_music || self.activity.activity == "music")
            && achievements::friendship_rank(&self.achievements) >= FriendshipRank::Buddy
        {
            target_walk_x = (t * 4.2).sin() * 7.0;
            // Pose only: switching the mood here closed the eyes into ^ ^ arcs for
            // ~100 ms on every beat, which read as frantic blinking.
            if self.beat_bounce > 1.5 {
                self.scene_body_frame = Some("happy");
            }
            self.needs_redraw = true;
        }

        if self.settings.motion_auto && self.motion_busy() { target_walk_x *= 0.35; }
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

        if self.stuck_wall.is_some() {
            new_bob = 0.0;
            if self.stuck_pull > 0.08 {
                new_shake = ((now_ms as f32 / 36.0).sin() * (1.0 + self.stuck_pull * 2.0)).round();
            } else if shaking_now {
                new_shake = ((now_ms as f32 / 38.0).sin() * 2.0).round();
            } else if !is_asleep && (now_ms % 4200) < 260 {
                new_shake = ((now_ms as f32 / 48.0).sin() * 1.5).round();
            }
            if !is_asleep {
                self.needs_redraw = true;
            }
        } else if self.dragging {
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

        if self.settings.motion_auto && self.motion_busy() && !self.dragging && !self.flying {
            new_bob *= 0.35;
            new_shake *= 0.35;
        }
        if (new_bob - self.bob_y).abs() > 0.1 || (new_shake - self.shake_x).abs() > 0.1 {
            self.bob_y = new_bob;
            self.shake_x = new_shake;
            self.needs_redraw = true;
        }

        // 9. Throw physics and gravity docking.
        self.parachute.fold(dt);
        self.free_parachute_buffers_if_inactive();
        if self.flying {
            if self.swipe_out_active {
                let d = self.dpi_scale.max(1.0);
                let phys_dt = dt.clamp(0.004, 0.04);
                self.fly_vy = (self.fly_vy + 6800.0 * d * phys_dt).min(4800.0 * d);
                self.fly_y += self.fly_vy * phys_dt;
                self.win_x = self.fly_x.round() as i32;
                self.win_y = self.fly_y.round() as i32;
                pos_changed = true;
                self.needs_redraw = true;
                if self.fly_y >= self.swipe_out_exit_y
                    || self
                        .swipe_out_started_at
                        .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(450))
                {
                    self.swipe_out_active = false;
                    self.swipe_out_started_at = None;
                    self.flying = false;
                    self.fly_vx = 0.0;
                    self.fly_vy = 0.0;
                    self.restore_pre_swipe_out_pos();
                }
            } else if !self.settings.dock_to_taskbar
                && !self.punishment_flight
                && self.swipe_in_floor_y.is_none()
            {
                self.cancel_flight();
            } else {
                let d = self.dpi_scale.max(1.0);
                let phys_dt = dt.clamp(0.004, 0.04);
                let (b_min_x, b_max_x, b_min_y, _) = self.drag_bounds(wa);
                let min_x = b_min_x as f32;
                let max_x = b_max_x as f32;
                let min_y = b_min_y as f32;
                let floor_y = self
                    .swipe_in_floor_y
                    .unwrap_or_else(|| self.taskbar_dock_y(wa) as f32);

                let px = self.pet_stage_layout(self.win_w as f32, self.win_h as f32).px_scale;
                let glide = self.parachute.advance(
                    phys_dt, d, (self.fly_y - min_y) / px, floor_y - self.fly_y,
                    &mut self.fly_vx, &mut self.fly_vy,
                );
                if glide {
                    self.throw_can_stick = false;
                    self.fly_impact_until = None;
                } else {
                    self.fly_vy = (self.fly_vy + 3800.0 * d * phys_dt).min(3400.0 * d);
                    self.fly_vx *= 0.88_f32.powf(phys_dt);
                }
                self.fly_x += self.fly_vx * phys_dt;
                self.fly_y += self.fly_vy * phys_dt;
                if self.swipe_in_rising && (self.fly_y <= floor_y || self.fly_vy >= 0.0) {
                    self.swipe_in_rising = false;
                }

                let prev_bounces = self.fly_bounces;
                let mut stuck_side: Option<WallStickSide> = None;
                // Left / right monitor wall bounce (or slime-stick on every 6-7th throw)
                if self.fly_x < min_x {
                    self.fly_x = min_x;
                    if !glide && self.fly_vx.abs() > 220.0 * d {
                        if self.throw_can_stick {
                            stuck_side = Some(WallStickSide::Left);
                        } else {
                            let impact_speed = self.fly_vx.abs();
                            self.fly_vx = impact_speed * 0.72;
                            self.fly_bounces += 1;
                            self.shake_until = Some(now + Duration::from_millis(180));
                            self.fly_impact_until = Some(now + Duration::from_millis(260));
                            self.spawn_particle("💥", ColorF::rgb(251, 191, 36));
                            self.play_bounce_sfx(impact_speed, now);
                        }
                    } else {
                        self.fly_vx = 0.0;
                    }
                } else if self.fly_x > max_x {
                    self.fly_x = max_x;
                    if !glide && self.fly_vx.abs() > 220.0 * d {
                        if self.throw_can_stick {
                            stuck_side = Some(WallStickSide::Right);
                        } else {
                            let impact_speed = self.fly_vx.abs();
                            self.fly_vx = -impact_speed * 0.72;
                            self.fly_bounces += 1;
                            self.shake_until = Some(now + Duration::from_millis(180));
                            self.fly_impact_until = Some(now + Duration::from_millis(260));
                            self.spawn_particle("💥", ColorF::rgb(251, 191, 36));
                            self.play_bounce_sfx(impact_speed, now);
                        }
                    } else {
                        self.fly_vx = 0.0;
                    }
                }

                // Top ceiling bounce (or slime-stick)
                if stuck_side.is_none() && self.fly_y < min_y {
                    self.fly_y = min_y;
                    if self.fly_vy < -180.0 * d {
                        if self.throw_can_stick {
                            stuck_side = Some(WallStickSide::Top);
                        } else {
                            let impact_speed = self.fly_vy.abs();
                            self.fly_vy = impact_speed * 0.62;
                            self.fly_bounces += 1;
                            self.shake_until = Some(now + Duration::from_millis(160));
                            self.fly_impact_until = Some(now + Duration::from_millis(240));
                            self.spawn_particle("✦", ColorF::rgb(125, 211, 252));
                            self.play_bounce_sfx(impact_speed, now);
                        }
                    } else {
                        self.fly_vy = 0.0;
                    }
                }

                if let Some(side) = stuck_side {
                    self.swipe_in_floor_y = None;
                    self.swipe_in_rising = false;
                    self.win_x = self.fly_x.round() as i32;
                    self.win_y = self.fly_y.round() as i32;
                    self.stick_to_wall(wa, side, now);
                    pos_changed = true;
                } else {
                    // Taskbar / target floor bounce + slide friction
                    let mut on_floor = false;
                    if !self.swipe_in_rising && self.fly_y >= floor_y {
                        self.fly_y = floor_y;
                        on_floor = true;
                        if glide {
                            self.parachute = Parachute::Folding { age: 0. };
                            self.fly_vx = 0.;
                            self.fly_vy = 0.;
                        } else if self.fly_vy.abs() > 240.0 * d {
                            let impact_speed = self.fly_vy.abs();
                            self.fly_vy = -impact_speed * 0.56;
                            self.fly_vx *= 0.82;
                            self.fly_bounces += 1;
                            self.shake_until = Some(now + Duration::from_millis(150));
                            self.fly_impact_until = Some(now + Duration::from_millis(220));
                            self.spawn_particle("✦", ColorF::rgb(56, 189, 248));
                            self.play_bounce_sfx(impact_speed, now);
                        } else {
                            self.fly_vy = 0.0;
                            self.fly_vx *= 0.04_f32.powf(phys_dt);
                        }
                    }

                    if self.fly_bounces > prev_bounces && self.fly_bounces >= 5 {
                        let newly = achievements::record_throw_bounces(&mut self.achievements, self.fly_bounces);
                        self.handle_achievement_unlocks(newly);
                    }

                    self.win_x = self.fly_x.round() as i32;
                    self.win_y = self.fly_y.round() as i32;

                    if on_floor && self.fly_vy.abs() < 1.0 && self.fly_vx.abs() < 18.0 * d {
                        self.flying = false;
                        self.punishment_flight = false;
                        self.swipe_in_floor_y = None;
                        self.swipe_in_rising = false;
                        self.fly_vx = 0.0;
                        self.fly_vy = 0.0;
                        self.fly_impact_until = None;
                        self.win_y = floor_y.round() as i32;
                        self.save_position();
                        self.free_parachute_buffers_if_inactive();
                    }
                    pos_changed = true;
                    self.needs_redraw = true;
                }
            }
        } else if self.settings.dock_to_taskbar
            && !self.dragging
            && !self.swipe_out_active
            && !self.is_desktop_hidden()
            && self.stuck_wall.is_none()
            && wa.work.w > 0
            && wa.work.h > 0
        {
            let docked_y = self.taskbar_dock_y(wa);
            if self.gravity_dropping || self.win_y < docked_y - 2 {
                self.gravity_dropping = false;
                self.launch_throw_or_drop(wa, 0.0, 0.0);
                pos_changed = true;
                self.needs_redraw = true;
            } else if self.win_y > docked_y + 2 {
                self.snap_to_taskbar(wa);
                pos_changed = true;
                self.needs_redraw = true;
            }
        }

        // Update edge-aware side preference
        let center_x = self.win_x + self.win_w / 2;
        self.prefer_left = center_x > wa.work.x + wa.work.w - (self.win_w * 3 / 4);

        // Filter accidental desk bumps / micro-mouse jitter and direct clicks on the companion
        // before feeding break & rest timers
        let grace_sec = self.settings.away_grace_sec as u64;
        let in_away_post_grace = self
            .away_started_at
            .map(|st| now.duration_since(st).as_secs() >= grace_sec)
            .unwrap_or(false);
        let explicit_seq = crate::activity::explicit_input_seq();
        let primary_mouse_seq = crate::activity::primary_mouse_seq();
        let on_body = self.is_cursor_on_companion_body(cursor_pos);
        let in_hub_ui = self.is_cursor_in_hub_or_bridge(cursor_pos);
        let click_suppressed = self.is_companion_click_suppressed(now);

        let primary_mouse_changed = primary_mouse_seq != self.last_hub_mouse_seq;
        self.last_hub_mouse_seq = primary_mouse_seq;
        if self.should_close_hub_on_click(
            primary_mouse_changed,
            on_body,
            in_hub_ui,
            click_suppressed,
        ) {
            self.hub_open = false;
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }

        let ignore_companion_click = on_body || in_hub_ui || click_suppressed;
        let ignore_companion_move = self.hub_open && (on_body || in_hub_ui);
        let effective_idle_ms = if self.dragging && self.drag_moved {
            self.clear_companion_click_suppress();
            self.idle_filter
                .mark_active(now, cursor_pos, explicit_seq, primary_mouse_seq);
            0
        } else {
            self.idle_filter.update(
                now,
                idle_ms,
                cursor_pos,
                self.dpi_scale,
                explicit_seq,
                primary_mouse_seq,
                in_away_post_grace,
                ignore_companion_click,
                ignore_companion_move,
            )
        };

        // 10. 1-second timer tick (break timer, sleep, daily stats, achievements, daily summary)
        let sec_elapsed = now.duration_since(self.last_sec_tick);
        if sec_elapsed >= Duration::from_secs(1) {
            if sec_elapsed < Duration::from_secs(2) {
                self.last_sec_tick += Duration::from_secs(1);
            } else {
                // Resumed from OS sleep / long stall: do not burst-credit missed ticks.
                self.last_sec_tick = now;
            }
            self.on_one_second_tick(effective_idle_ms);
        }

        self.motion_tick(wa, cursor_pos, effective_idle_ms, now, dt);
        pos_changed
    }

    pub fn note_companion_click_down(&mut self, now: Instant) {
        self.companion_click_down_until = Some(now + Duration::from_secs(3));
        self.companion_click_suppress_until = Some(now + Duration::from_millis(300));
    }

    pub fn note_companion_click_up(&mut self, now: Instant) {
        let had_down = self.companion_click_down_until.take().is_some();
        if had_down || self.companion_click_suppress_until.is_some() {
            self.companion_click_suppress_until = Some(now + Duration::from_millis(220));
        }
    }

    pub fn note_companion_right_click_up(&mut self, now: Instant) {
        self.companion_click_down_until = None;
        self.companion_click_suppress_until = Some(now + Duration::from_millis(220));
    }

    pub fn clear_companion_click_down(&mut self) {
        self.companion_click_down_until = None;
    }

    pub fn clear_companion_click_suppress(&mut self) {
        self.companion_click_down_until = None;
        self.companion_click_suppress_until = None;
    }

    fn is_companion_click_suppressed(&self, now: Instant) -> bool {
        self.companion_click_down_until
            .map(|until| now < until)
            .unwrap_or(false)
            || self
                .companion_click_suppress_until
                .map(|until| now < until)
                .unwrap_or(false)
    }

    fn should_close_hub_on_click(
        &self,
        primary_mouse_changed: bool,
        on_body: bool,
        in_hub_ui: bool,
        click_suppressed: bool,
    ) -> bool {
        self.hub_open
            && primary_mouse_changed
            && !on_body
            && !in_hub_ui
            && !self.dragging
            && self.hub_resizing.is_none()
            && !click_suppressed
    }

    fn is_cursor_on_companion_body(&self, cursor_pos: (i32, i32)) -> bool {
        if self.is_desktop_hidden() {
            return false;
        }
        let lx = (cursor_pos.0 - self.main_surface_x()) as f32;
        let ly = (cursor_pos.1 - self.win_y) as f32;
        self.hit_zones
            .iter()
            .any(|z| matches!(z.action, HitAction::PetBody) && z.rect.contains(lx, ly))
    }

    fn is_cursor_in_hub_or_bridge(&self, cursor_pos: (i32, i32)) -> bool {
        if !self.hub_open || self.is_desktop_hidden() {
            return false;
        }
        let lx = (cursor_pos.0 - self.main_surface_x()) as f32;
        let ly = (cursor_pos.1 - self.win_y) as f32;
        if let Some(hub) = self.hub_rect {
            let pad = 6.0 * self.dpi_scale.max(1.0);
            if lx >= hub.x - pad
                && lx <= hub.x + hub.w + pad
                && ly >= hub.y - pad
                && ly <= hub.y + hub.h + pad
            {
                return true;
            }
            if let Some(pet) = self
                .hit_zones
                .iter()
                .find(|z| matches!(z.action, HitAction::PetBody))
                .map(|z| z.rect)
            {
                let bx0 = pet.x;
                let bx1 = pet.x + pet.w;
                let (by0, by1) = if hub.y > pet.y {
                    (pet.y + pet.h, hub.y)
                } else {
                    (hub.y + hub.h, pet.y)
                };
                if lx >= bx0 && lx <= bx1 && ly >= by0 && ly <= by1 {
                    return true;
                }
            }
        }
        false
    }

    /// Returns whether the user is currently in an active work stretch or resting,
    /// along with the elapsed seconds in that stretch.
    pub fn session_timer_state(&self, now: Instant) -> SessionTimerState {
        if let Some(away_start) = self.away_started_at {
            let elapsed = now.duration_since(away_start).as_secs();
            let grace = self.settings.away_grace_sec as u64;
            if elapsed >= grace {
                return SessionTimerState::Resting(elapsed.saturating_sub(grace));
            }
            return SessionTimerState::Working(self.active_work_sec);
        }
        if self.idle_sec >= crate::daily_stats::ACTIVE_IDLE_LIMIT_SEC {
            SessionTimerState::Resting(self.idle_sec)
        } else {
            SessionTimerState::Working(self.active_work_sec)
        }
    }

    // A live status, independent of expiring speech, hover pauses and notification indices.
    fn rest_timer_seconds(&self, now: Instant) -> Option<u64> {
        if self.settings.dnd || self.activity.is_in_call || self.bubbles.iter().any(BubbleState::is_away_countdown) {
            return None;
        }
        match self.session_timer_state(now) {
            SessionTimerState::Resting(sec) => Some(sec),
            SessionTimerState::Working(_) => None,
        }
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
        self.pending_auto_return_welcome = None;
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
                id: 0, is_break: false,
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
                id: 0, is_break: false,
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
        let was_resting = self.rest_timer_seconds(now).is_some();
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
        self.daily_stats.record_tick(stats_idle, in_away_post_grace);
        self.personal_tick(stats_idle < crate::daily_stats::ACTIVE_IDLE_LIMIT_SEC);

        // Sleep after 90s idle (or 25s idle while explicitly away on break)
        let sleep_threshold = if self.away_started_at.is_some() { 25 } else { 90 };
        let should_sleep =
            idle_sec >= sleep_threshold && !(self.dragging && self.drag_moved) && !self.flying;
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

        // Achievement stats accumulation (active PC use, with daily anti-farm limits)
        if idle_sec < 60 && self.away_started_at.is_none() {
            let today_key = local_date_key();
            let (hh, _) = local_hour_min();
            let is_music = self.activity.is_music || self.activity.activity == "music";
            let is_vibe = self.activity.activity == "vibecoding";
            let is_watching_task = self.watcher_status.active;
            let newly = achievements::record_active_second(
                &mut self.achievements,
                &today_key,
                hh,
                is_music,
                is_vibe,
                is_watching_task,
            );
            if !newly.is_empty() {
                self.handle_achievement_unlocks(newly);
            } else if self.achievements.stats.total_active_sec.is_multiple_of(30) {
                let _ = storage::save_achievements(&self.achievements);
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
            // Only input after the countdown ends counts as a return. With zero
            // grace the click that started the break can still be under 1.5s old.
            let rest_elapsed = now.duration_since(away_start).saturating_sub(Duration::from_secs(grace_sec));
            // Allow for coarse OS input timestamps relative to Instant, plus wake-from-sleep drops.
            let returned_from_away =
                idle_ms < 1500 || (self.prev_idle_sec >= 5 && idle_sec + 2 < self.prev_idle_sec);
            if returned_from_away && Duration::from_millis(idle_ms + 50) < rest_elapsed {
                let away_idle_sec = elapsed.saturating_sub(grace_sec);
                self.away_started_at = None;
                let lang = self.lang();
                if away_idle_sec >= min_break_sec {
                    self.active_work_sec = 0;
                    self.break_reminded = false;
                    self.break_escalated = false;
                    self.break_reminded_at = None;
                    self.break_snooze = None;
                    self.bubbles.retain(|b| !b.is_break);
                    self.daily_stats.record_break();
                    crate::memory::STORE.with_borrow_mut(|m| m.record(&self.settings.memory, None));
                    let newly = achievements::record_break_taken(&mut self.achievements, &local_date_key());
                    self.handle_achievement_unlocks(newly);
                    if self.can_speak() {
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
                            id: 0, is_break: false,
                        });
                    }
                } else {
                    // Returned before K minutes -> grumble & do NOT reset global work timer!
                    let was_reminded = self.break_reminded;
                    let was_escalated = self.break_escalated;
                    if was_reminded && self.can_speak() {
                        self.show_break_bubble(was_escalated);
                    }
                    if self.can_speak() {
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
                            id: 0, is_break: false,
                        });
                    }
                }
            }
        } else if idle_sec >= idle_reset_sec {
            let prev_work = self.active_work_sec;
            let was_reminded = self.break_reminded;
            let had_snooze = self.break_snooze.is_some();
            let min_work_for_break = AUTO_BREAK_MIN_WORK_SEC.min(break_interval_sec);
            let counts_as_break =
                was_reminded || had_snooze || prev_work >= min_work_for_break;

            self.active_work_sec = 0;
            self.break_reminded = false;
            self.break_escalated = false;
            self.break_reminded_at = None;
            self.break_snooze = None;
            self.bubbles.retain(|b| !b.is_break);
            if counts_as_break {
                self.daily_stats.record_break();
                crate::memory::STORE.with_borrow_mut(|m| m.record(&self.settings.memory, None));
                let newly =
                    achievements::record_break_taken(&mut self.achievements, &local_date_key());
                self.handle_achievement_unlocks(newly);
                self.pending_auto_return_welcome = Some(AutoReturnWelcome {
                    counted_break: true,
                    rested_sec: idle_sec,
                });
            } else if let Some(ref mut w) = self.pending_auto_return_welcome {
                w.rested_sec = w.rested_sec.max(idle_sec);
            } else if idle_sec >= AUTO_WELCOME_LONG_REST_SEC {
                self.pending_auto_return_welcome = Some(AutoReturnWelcome {
                    counted_break: false,
                    rested_sec: idle_sec,
                });
            }
        } else {
            if idle_sec < crate::daily_stats::ACTIVE_IDLE_LIMIT_SEC {
                if let Some(welcome) = self.pending_auto_return_welcome.take() {
                    if self.can_speak() {
                        let lang = self.lang();
                        self.set_mood(CompanionMood::Happy, 4000);
                        self.play_sfx(SoundKind::Click);
                        let (text, border) = if welcome.counted_break {
                            (
                                i18n::format_away_done(welcome.rested_sec, lang),
                                Some(ColorF::rgb(74, 222, 128)),
                            )
                        } else {
                            (
                                i18n::pick_lang(lang, i18n::RETURN_RU, i18n::RETURN_EN).to_string(),
                                None,
                            )
                        };
                        self.show_bubble(BubbleState {
                            badge: i18n::tr(lang, "О, вернулся", "Welcome back").to_string(),
                            title: String::new(),
                            text,
                            color_swatch: None,
                            accent_border: border,
                            actions: Vec::new(),
                            copyable_text: None,
                            click_notif: None,
                            click_open_settings_tab: None,
                            click_open_hub_tab: None,
                            expires_at: Some(now + Duration::from_secs(6)),
                            id: 0, is_break: false,
                        });
                    }
                }
            }

            // Grumble if user stepped away briefly during an active break reminder, but returned before idle_reset_min
            if self.break_reminded
                && idle_sec < 2
                && self.prev_idle_sec >= 20
                && self.prev_idle_sec < idle_reset_sec
                && self.can_speak()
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
                    id: 0, is_break: false,
                });
            }

            if idle_sec < 60 && !self.settings.dnd {
                self.active_work_sec += 1;
                let snoozed = self.break_snooze.is_some_and(|s| now < s.until);
                if !self.break_reminded
                    && !snoozed
                    && self.can_speak()
                    && self.active_work_sec >= break_interval_sec
                {
                    self.show_break_bubble(false);
                } else if self.break_reminded && !self.break_escalated && self.can_speak() {
                    if let Some(rem_at) = self.break_reminded_at {
                        if now.duration_since(rem_at) >= Duration::from_secs(escalate_sec) {
                            self.show_break_bubble(true);
                        }
                    }
                }
            }
        }
        self.prev_idle_sec = idle_sec;
        let resting = self.rest_timer_seconds(now).is_some();
        if resting || was_resting {
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
        }
        if self.hub_open {
            self.needs_redraw = true;
        }

        self.flush_pending_achievements();

        // Smoke Timer onboarding (~60s calm active desktop presence) & scheduled smoke-break permissions
        let smoke_quiet = self.settings.dnd
            || self.activity.is_in_call
            || self.fullscreen
            || self.activity.activity == "gaming"
            || self.is_menu_open()
            || self.sleeping
            || self.away_started_at.is_some()
            || self.hub_open
            || self.user_hidden
            || self.is_desktop_hidden();
        if !self.settings.smoke_prompt_answered && !self.settings.smoke_timer_enabled {
            let calm_active = idle_sec < 60
                && !smoke_quiet
                && !self.bubbles.iter().any(|b| b.is_persistent_prompt());
            if calm_active {
                self.smoke_onboard_active_sec = self.smoke_onboard_active_sec.saturating_add(1);
                if self.smoke_onboard_active_sec >= 60 && self.bubbles.is_empty() && self.greeted {
                    self.show_smoke_onboarding_bubble();
                }
            }
        } else if self.settings.smoke_timer_enabled
            && !smoke_quiet
            && !self.bubbles.iter().any(|b| b.is_smoke_prompt())
            && self.smoke_timer.is_due(
                chrono::Local::now(),
                true,
                self.settings.smoke_daily_limit,
                self.settings.smoke_wake_hour,
                self.settings.smoke_sleep_hour,
            )
        {
            self.show_smoke_permission_bubble();
        }

        // Daily summary check
        if self.can_speak()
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
                actions: vec![BubbleActionBtn {
                    id: "share_daily_card".to_string(),
                    label: i18n::tr(lang, "Чек дня", "Daily Card").to_string(),
                    primary: true,
                }],
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: Some(HubTab::Stats),
                expires_at: Some(now + Duration::from_secs(14)),
                id: 0, is_break: false,
            });
        }

        // Occasional witty thought (every ~18 min when idle)
        if self.can_speak()
            && !self.sleeping
            && self.bubbles.is_empty()
            && now.duration_since(self.last_easter_egg) >= Duration::from_secs(18 * 60)
        {
            self.last_easter_egg = now;
            let lang = self.lang();
            self.set_mood(CompanionMood::Thinking, 4000);
            let rank = achievements::friendship_rank(&self.achievements);
            let text = if rank >= FriendshipRank::Buddy && i18n::rand_u64().is_multiple_of(2) {
                i18n::pick_lang(lang, i18n::BUDDY_PHRASES_RU, i18n::BUDDY_PHRASES_EN)
            } else {
                i18n::pick_lang(lang, i18n::EASTER_EGGS_RU, i18n::EASTER_EGGS_EN)
            };
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Мысль дня", "Random Thought").to_string(),
                title: String::new(),
                text: text.to_string(),
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(7)),
                id: 0, is_break: false,
            });
        }
    }

    pub fn taskbar_dock_y(&self, wa: MonitorWorkArea) -> i32 {
        let foot_v = self.compiled_skin.foot_floor_virtual_y() as f32;
        let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
        let foot_in_win = (lay.pet_y + foot_v * lay.px_scale).round() as i32;
        wa.work.y + wa.work.h - foot_in_win
    }

    pub fn snap_to_taskbar(&mut self, wa: MonitorWorkArea) {
        self.cancel_flight();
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
        let newly_poke = achievements::record_poke(&mut self.achievements, &local_date_key());
        self.handle_achievement_unlocks(newly_poke);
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
            self.active_trick = None;
            self.trigger_punishment(wa);
            return;
        }

        // BestFriend rank (80+ pts): ordinary clicks perform playful tricks without interfering
        // with spam warnings (streak >= 3) or punishments (streak >= 8)!
        if streak <= 2
            && !self.break_reminded
            && achievements::friendship_rank(&self.achievements) >= FriendshipRank::BestFriend
        {
            let tidx = self.last_trick_idx % 3;
            self.last_trick_idx += 1;
            let (trick, dur) = match tidx {
                0 => (ClickTrick::Somersault, Duration::from_millis(950)),
                1 => (ClickTrick::Vanish, Duration::from_millis(1600)),
                _ => (ClickTrick::CursorJuggle, Duration::from_millis(3200)),
            };
            self.active_trick = Some((trick, now, dur));
            self.set_mood(CompanionMood::Excited, dur.as_millis() as u64);
            self.spawn_particle("✨", ColorF::rgb(251, 191, 36));
            self.spawn_particle("★", ColorF::rgb(56, 189, 248));
            let text = match lang {
                Lang::Ru => i18n::TRICK_RU[tidx],
                Lang::En => i18n::TRICK_EN[tidx],
            };
            self.show_bubble(BubbleState {
                badge: i18n::tr(lang, "Трюк!", "Trick!").to_string(),
                title: String::new(),
                text: text.to_string(),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(192, 132, 252)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(3)),
                id: 0, is_break: false,
            });
            self.needs_redraw = true;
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
                id: 0, is_break: false,
            });
        }
    }

    fn trigger_punishment(&mut self, wa: MonitorWorkArea) {
        let now = Instant::now();
        let lang = self.lang();
        let idx = self.last_punish_idx % 6;
        self.last_punish_idx += 1;
        let punish_id = match idx {
            0 => "eat_cursor",
            1 => "runaway",
            2 => "tiny",
            3 => "bsod",
            4 => "strike",
            _ => "meltdown",
        };
        let newly_punish = achievements::record_punishment(&mut self.achievements, punish_id);
        self.handle_achievement_unlocks(newly_punish);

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
                    id: 0, is_break: false,
                });
            }
            1 => {
                // runaway
                let d = self.dpi_scale.max(1.0);
                let dir = if self.win_x < wa.work.x + wa.work.w / 2 {
                    1.0f32
                } else {
                    -1.0f32
                };
                self.fly_x = self.win_x as f32;
                self.fly_y = self.win_y as f32;
                self.fly_vx = dir * (320.0 + (i18n::rand_u64() % 201) as f32) * d;
                self.fly_vy = -480.0 * d;
                self.fly_bounces = 0;
                self.fly_impact_until = None;
                self.flying = true;
                self.punishment_flight = true;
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
                    id: 0, is_break: false,
                });
            }
            2 => {
                // tiny
                let old_w = self.win_w;
                let old_h = self.win_h;
                self.temp_scale = Some(0.5);
                let (nw, nh) = compute_main_window_size(0.5, self.dpi_scale);
                self.win_x += (old_w - nw) / 2;
                self.win_y += old_h - nh;
                self.win_w = nw;
                self.win_h = nh;
                let (min_x, max_x, min_y, max_y) = self.drag_bounds(wa);
                self.win_x = self.win_x.clamp(min_x, max_x);
                self.win_y = self.win_y.clamp(min_y, max_y);
                if self.settings.dock_to_taskbar && self.stuck_wall.is_none() {
                    self.snap_to_taskbar(wa);
                }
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
                    id: 0, is_break: false,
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
                    id: 0, is_break: false,
                });
            }
            4 => {
                // strike
                self.strike_until = Some(now + Duration::from_secs(10));
                self.set_mood(CompanionMood::Bored, 10_000);
                let strike_id = self.alloc_bubble_id();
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
                    id: strike_id, is_break: false,
                });
                if self.bubbles.len() > 4 {
                    self.trim_bubbles();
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
                    id: 0, is_break: false,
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
            for i in 0..self.bubbles.len() {
                if self.bubbles[i].id == 0 {
                    let uid = self.alloc_bubble_id();
                    self.bubbles[i].id = uid;
                }
                if let Some(exp) = self.bubbles[i].expires_at.take() {
                    self.bubbles_paused_rem
                        .push((self.bubbles[i].id, exp.saturating_duration_since(now)));
                }
            }
        } else {
            let paused = std::mem::take(&mut self.bubbles_paused_rem);
            for (bid, rem) in paused {
                if let Some(b) = self.bubbles.iter_mut().find(|b| b.id == bid) {
                    let resume = rem
                        .min(Duration::from_millis(2200))
                        .max(Duration::from_millis(400));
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
            HitAction::BubbleClose(idx) => {
                if let Some((prefix, _)) = self
                    .bubbles
                    .get(idx)
                    .and_then(|b| b.alarm())
                    .and_then(|a| a.rsplit_once(':'))
                {
                    self.alarm_action(idx, &format!("{prefix}:255"));
                } else {
                    let smoke_kind = self.bubbles.get(idx).map(|b| {
                        let is_due_prompt = b.actions.iter().any(|a| a.id == "smoke:done");
                        let is_onboard = b
                            .actions
                            .iter()
                            .any(|a| a.id == "smoke:yes" || a.id.starts_with("smoke:set:"));
                        (is_due_prompt, is_onboard)
                    });
                    self.clear_bubble_at(idx);
                    if let Some((is_due_prompt, is_onboard)) = smoke_kind {
                        if is_due_prompt {
                            self.smoke_timer.delay_minutes(
                                chrono::Local::now(),
                                15,
                                self.settings.smoke_daily_limit,
                                self.settings.smoke_wake_hour,
                                self.settings.smoke_sleep_hour,
                            );
                            self.bus.send(AppEvent::SmokeStateChanged);
                        } else if is_onboard {
                            self.smoke_onboard_active_sec = 0;
                            self.settings.smoke_prompt_answered = true;
                            let _ = crate::storage::save_settings(&self.settings);
                            self.bus.send(AppEvent::SmokeStateChanged);
                        }
                    }
                }
            }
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
                    if let Some(target) = b.click_notif {
                        let _ = crate::win_monitor::activate_notification(
                            &target.primary_id,
                            &target.app_name,
                            &target.launch_args,
                            &target.activation_type,
                        );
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
            HitAction::BubbleAction(idx, id) if id.starts_with("alarm:") => self.alarm_action(idx, &id),
            HitAction::BubbleAction(idx, id) if id.starts_with("smoke:") => {
                self.handle_smoke_action(idx, &id);
            }
            HitAction::BubbleAction(b_idx, id) if id.starts_with("ach_equip:") => {
                let item_id = &id["ach_equip:".len()..];
                let newly = achievements::equip_item(&mut self.achievements, item_id);
                let _ = storage::save_achievements(&self.achievements);
                crate::settings_ui::push_achievements(&self.achievements);
                self.clear_bubble_at(b_idx);
                self.handle_achievement_unlocks(newly);
                self.needs_redraw = true;
            }
            HitAction::BubbleAction(b_idx, id) => match id.as_str() {
                "ach_later" => {
                    self.clear_bubble_at(b_idx);
                }
                "share_daily_card" => {
                    self.clear_bubble_at(b_idx);
                    self.copy_daily_wrapped_card();
                }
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
                    let Some(b) = self.bubbles.get(b_idx) else {
                        return;
                    };
                    if !b.is_break {
                        return;
                    }
                    self.clear_bubble_at(b_idx);
                    achievements::record_break_snoozed(&mut self.achievements);
                    let _ = storage::save_achievements(&self.achievements);
                    self.break_reminded = false;
                    self.break_escalated = false;
                    self.break_reminded_at = None;
                    // The deadline uses wall time. Active work ticks can pause or drift.
                    self.break_snooze = Some(BreakSnooze {
                        until: now + Duration::from_secs(u64::from(BREAK_SNOOZE_MIN) * 60),
                        target_min: self.break_target_min().saturating_add(BREAK_SNOOZE_MIN),
                    });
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
                        id: 0, is_break: false,
                    });
                }
                "drop_skin_undo" => {
                    if let Some(undo) = self.dropped_skin_undo.take() {
                        if let Some(raw) = undo.overwritten {
                            let _ = storage::save_custom_skin(&undo.saved_id, &raw);
                        }
                        self.activate_skin(undo.prev_id);
                    }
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
                    self.clear_bubble();
                    if !files.is_empty() {
                        let bus = self.bus.clone();
                        std::thread::spawn(move || {
                            let result = crate::win_monitor::move_files_to_recycle_bin(&files);
                            bus.send(AppEvent::TrashCompleted { first_name, result });
                        });
                    }
                }
                "drop_trash_cancel" => self.clear_bubble(),
                "update_now" => {
                    if let Some(info) = self.pending_update.clone() {
                        if info.download_url.is_some() {
                            let bus = self.bus.clone();
                            std::thread::spawn(move || {
                                if let Err(error) = crate::updater::install_release(&bus, &info) {
                                    #[cfg(target_os = "macos")]
                                    bus.send(AppEvent::UpdateFailed(error));
                                    #[cfg(windows)]
                                    let _ = error;
                                }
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
                self.radial_suppressed = true;
                self.hovered_pet = false;
                self.hovered_radial = false;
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
                    let _ = crate::win_monitor::activate_notification(
                        &item.primary_id,
                        &item.app_name,
                        &item.launch_args,
                        &item.activation_type,
                    );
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
            HitAction::HubNotifDismiss(idx) => {
                if idx < self.notif_history.len() {
                    self.notif_history.remove(idx);
                    self.copied_notif = None;
                    self.needs_redraw = true;
                }
            }
            HitAction::HubClipClick(idx) => {
                if let Some(item) = self.clip_history.get(idx) {
                    let ok = match &item.data {
                        crate::clip_spool::ClipData::Text { .. } => {
                            if let Ok(full_text) = self.clip_history.get_text(idx) {
                                crate::watcher::set_clipboard_text(&full_text).is_ok()
                            } else {
                                false
                            }
                        }
                        crate::clip_spool::ClipData::Image { .. } => {
                            if let Ok((bgra, w, h)) = self.clip_history.get_image_bgra(idx) {
                                let copied =
                                    crate::viral_cards::copy_bgra_card_to_clipboard(&bgra, w, h)
                                        .is_ok();
                                if copied {
                                    crate::watcher::mark_current_clipboard_as_self();
                                }
                                drop(bgra);
                                crate::win_monitor::trim_process_memory();
                                copied
                            } else {
                                false
                            }
                        }
                    };
                    if ok {
                        self.copied_clip = Some((idx, now + Duration::from_millis(1400)));
                        self.needs_redraw = true;
                    }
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
        } else if self.stuck_wall.is_some() && self.stuck_pull > 0.12 {
            CompanionMood::Surprised
        } else if self.break_reminded {
            self.mood
        } else if is_asleep && self.mood_until.is_none() {
            CompanionMood::Sleepy
        } else if self.mood_until.is_some() {
            self.mood
        } else if self.stuck_wall.is_some() {
            CompanionMood::Sad
        } else if self.motion.anim.cue.event == "petting" {
            CompanionMood::Heart
        } else if self.motion.anim.cue.event == "inactive" && self.motion.anim.cue.age < 1.5 {
            CompanionMood::Yawn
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

        let alarm = self.bubbles.iter().any(|b| b.alarm().is_some());
        let torch = self.torch.filter(|(end, _)| *end > now && !self.settings.dnd);
        let eff_mood = if torch.is_some() {
            CompanionMood::Surprised
        } else {
            eff_mood
        };
        let (eff_gx, eff_gy) = if let Some((_, left)) = torch {
            (if left { -1. } else { 1. }, 0.)
        } else {
            (eff_gx, eff_gy)
        };
        let mut render_state = RenderState {
            animation: Some(self.motion.anim),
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
            petting_level: if self.motion.anim.cue.event == "petting" { 1.0 } else { 0.0 },
            vfx_time,
            show_shadow: !self.dragging && self.stuck_wall.is_none(),
            docked_floor: self.settings.dock_to_taskbar
                && !self.dragging
                && !self.flying
                && !self.gravity_dropping
                && self.stuck_wall.is_none(),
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
            show_headphones: self.wearing_headphones(),
            audio_bands: if is_asleep { [0.0; 5] } else { self.audio_bands },
            equipped: EquippedSlots::from_map(&self.achievements.equipped),
            aura_frozen: is_asleep || self.settings.dnd,
            is_anniversary: achievements::is_anniversary_today(&self.achievements, &local_date_key()),
            clean_flash: self
                .last_clean_flash_at
                .map(|t| (1.0 - t.elapsed().as_secs_f32() / 2.2).clamp(0.0, 1.0))
                .unwrap_or(0.0),
            screenshot_flash: self
                .last_screenshot_flash_at
                .map(|t| (1.0 - t.elapsed().as_secs_f32() / 1.4).clamp(0.0, 1.0))
                .unwrap_or(0.0),
            typing_intensity: if self.activity.is_typing {
                let cpm = self.last_typing_cpm.max(220.0);
                ((cpm - 120.0) / 500.0).clamp(0.25, 1.0)
            } else {
                self.last_typing_at
                    .map(|t| {
                        let decay = (1.0 - t.elapsed().as_secs_f32() / 3.0).clamp(0.0, 1.0);
                        decay * ((self.last_typing_cpm - 120.0) / 500.0).clamp(0.0, 1.0)
                    })
                    .unwrap_or(0.0)
            },
            break_due: self.break_reminded,
            moon_phase: achievements::current_moon_phase(),
            trick_flip_progress: match self.active_trick {
                Some((ClickTrick::Somersault, start, dur)) => {
                    (now.duration_since(start).as_secs_f32() / dur.as_secs_f32().max(0.1)).clamp(0.0, 1.0)
                }
                _ => 0.0,
            },
            trick_alpha: match self.active_trick {
                Some((ClickTrick::Vanish, start, dur)) => {
                    let p = (now.duration_since(start).as_secs_f32() / dur.as_secs_f32().max(0.1)).clamp(0.0, 1.0);
                    // Smoothly fade out to 0.06 in middle and pop back in
                    let invis = (p * std::f32::consts::PI).sin();
                    (1.0 - invis * 0.94).clamp(0.06, 1.0)
                }
                _ => 1.0,
            },
            trick_cursor_juggle: matches!(self.active_trick, Some((ClickTrick::CursorJuggle, _, _))),
            wall_stick: self.stuck_wall.map(|side| (side, self.stuck_pull)),
            smoke_break_active: !is_asleep && self.smoke_break_until.is_some_and(|u| now < u),
        };

        if self.parachute.visible() {
            if render_state.equipped.back.as_deref() == Some("parachute") {
                render_state.equipped.back = None;
            }
            render_state.fly_vel = None;
            render_state.show_shadow = !self.flying;
        }
        render_skin(&mut self.skin_stage, &self.compiled_skin, &render_state);
        if alarm || torch.is_some() {
            crate::cursor_finder::prop(
                &mut self.skin_stage,
                alarm,
                !alarm && torch.is_some_and(|(_, left)| left),
                vfx_time,
            )
        }
        if self.parachute.visible() {
            let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
            let work = self.last_wa.work;
            let left = (self.win_x - work.x) as f32 + self.win_w as f32 * 0.5;
            let layer = self.chute_layer.get_or_insert_with(|| {
                PixelStage::with_size(STAGE_W + 2 * PAD_X, STAGE_H + PAD_Y)
            });
            self.parachute.compose(&mut self.skin_stage, layer,
                left / lay.px_scale, (work.w as f32 - left) / lay.px_scale);
        }
        is_asleep
    }

    pub fn trigger_remote_shake(&mut self) {
        let now = Instant::now();
        let lang = self.lang();
        let newly = achievements::record_dizzy(&mut self.achievements);
        self.handle_achievement_unlocks(newly);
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
            id: 0, is_break: false,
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

        let mut bubbles: Vec<serde_json::Value> = self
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

        if let Some(sec) = self.rest_timer_seconds(now) {
            // The timer is read-only. Keep its index outside the speech stack so
            // a close request from an older display cannot dismiss a notification.
            bubbles.push(serde_json::json!({
                "index": i32::MAX,
                "style": "rest",
                "text": i18n::format_rest_timer(lang, &format_clock_hms(sec)),
                "accentBorder": "#4ade80",
                "actions": [],
                "clickable": false
            }));
        }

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
            "sysVolume": self.sys_volume,
            "sysMuted": self.sys_muted,
        })
        .to_string()
    }

    pub fn refresh_system_volume(&mut self) {
        if let Some(v) = crate::sys_volume::get_system_volume() {
            self.sys_volume = Some(v.level);
            self.sys_muted = v.muted;
        } else {
            self.sys_volume = None;
            self.sys_muted = false;
        }
    }

    pub fn apply_volume_state(&mut self, v: crate::sys_volume::VolumeState) {
        self.sys_volume = Some(v.level);
        self.sys_muted = v.muted;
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

        let lang = Lang::from_str(lang_str);
        let clips: Vec<serde_json::Value> = self
            .clip_history
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                let copied = self
                    .copied_clip
                    .map(|(ci, u)| ci == idx && now < u)
                    .unwrap_or(false);
                let (kind, text) = match &c.data {
                    crate::clip_spool::ClipData::Text { .. } => ("text", c.preview.clone()),
                    crate::clip_spool::ClipData::Image { width, height, .. } => (
                        "image",
                        format!(
                            "🖼 {} ({}×{})",
                            i18n::tr(lang, "Изображение", "Image"),
                            width,
                            height
                        ),
                    ),
                };
                serde_json::json!({
                    "index": idx,
                    "kind": kind,
                    "text": text,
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
                "breakIntervalMin": self.break_target_min(),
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

    /// Bring the transparent canvas inside the work area while any overlay is open.
    /// win_x stays anchored to the pet for movement, physics and saved position.
    pub fn main_surface_x(&self) -> i32 {
        let work = self.last_wa.work;
        if (self.hub_open || self.has_visible_bubbles() || self.is_mini_player_visible()) && work.w > 0 {
            self.win_x.clamp(work.x, (work.x + work.w - self.win_w).max(work.x))
        } else {
            self.win_x
        }
    }

    /// Near the ceiling the space reserved above the pet is offscreen. Extend only
    /// the drawing surface, keeping the pet, drag bounds and saved position fixed.
    pub fn main_surface_height(&self) -> i32 {
        let work = self.last_wa.work;
        if !(self.hub_open || self.has_visible_bubbles() || self.is_mini_player_visible())
            || self.win_y >= work.y
        {
            return self.win_h;
        }
        let room = work.y + work.h - self.win_y - self.win_h;
        let extra = if self.hub_open {
            (self.win_h as f32 * 0.66).min(480.0 * self.dpi_scale) + 20.0 * self.dpi_scale
        } else {
            (BASE_MAIN_H - PET_BASE_H) * self.dpi_scale
        }.ceil() as i32;
        self.win_h + room.clamp(0, extra)
    }

    fn draw_particles_cpu(
        &self,
        surf: &LayeredSurface,
        w: f32,
        offset_x: f32,
        draw_w: f32,
        head_top_px: f32,
        now: Instant,
        under: bool,
    ) {
        if self.particles.is_empty() {
            return;
        }
        let d = self.dpi_scale;
        let cell = (d * 1.8).round().max(2.0);
        let draw_sz = 13.0 * cell;
        let draw_one = |pt: &FloatingParticle| {
            let p = (now.duration_since(pt.born).as_secs_f32() / 1.3).clamp(0.0, 1.0);
            let alpha = (if p < 0.2 { p / 0.2 } else { 1.0 - (p - 0.2) / 0.8 }) * pt.color.a;
            if alpha <= 0.01 {
                return;
            }
            let rise = (6.0 - 40.0 * p) * d;
            let cx = w * 0.5 + offset_x + pt.x_offset * draw_w;
            let cy = head_top_px + rise;
            let px = (cx - draw_sz * 0.5).round();
            let py = (cy - draw_sz * 0.5).round();
            let (gw, gh, buf) = rasterize_particle_pbgra(&pt.sym, pt.color);
            if under {
                surf.blit_pbgra_nearest_under(gw, gh, &buf, px, py, draw_sz, draw_sz, alpha);
            } else {
                surf.blit_pbgra_nearest(gw, gh, &buf, px, py, draw_sz, draw_sz, alpha);
            }
        };
        if under {
            // Front-to-back DstOver: newest particles first so they stay in front of older ones.
            for pt in self.particles.iter().rev() {
                draw_one(pt);
            }
        } else {
            for pt in &self.particles {
                draw_one(pt);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_pet_layer(
        &self,
        surf: &LayeredSurface,
        chute_dims: Option<(u32, u32)>,
        pet_x: f32,
        pet_y: f32,
        draw_w: f32,
        draw_h: f32,
        px_scale: f32,
        under: bool,
    ) {
        if let Some((cw, ch)) = chute_dims {
            let pad_x = (PAD_X as f32 * px_scale).round();
            let pad_y = (PAD_Y as f32 * px_scale).round();
            if under {
                surf.blit_pbgra_nearest_under(
                    cw,
                    ch,
                    &self.pbgra_buf,
                    pet_x - pad_x,
                    pet_y - pad_y,
                    draw_w + 2. * pad_x,
                    draw_h + pad_y,
                    1.0,
                );
            } else {
                surf.blit_pbgra_nearest(
                    cw,
                    ch,
                    &self.pbgra_buf,
                    pet_x - pad_x,
                    pet_y - pad_y,
                    draw_w + 2. * pad_x,
                    draw_h + pad_y,
                    1.0,
                );
            }
        } else if self.drop_glow > 0.001 {
            let gt = self.drop_glow * self.drop_glow * (3.0 - 2.0 * self.drop_glow);
            let scale_mul = 1.0 + 0.05 * gt;
            let eff_w = draw_w * scale_mul;
            let eff_h = draw_h * scale_mul;
            let eff_x = pet_x - (eff_w - draw_w) * 0.5;
            let eff_y = pet_y - (eff_h - draw_h) * 0.5;

            let (gw, gh, pad, glow_buf) = build_drop_target_glow(&self.pbgra_buf, STAGE_W, STAGE_H, gt);
            let pad_px = (pad * 2) as f32 * (eff_w / STAGE_W as f32);
            if under {
                // Front-to-back DstOver: pet first (behind overlay+particles), then glow behind pet.
                surf.blit_pbgra_nearest_under(
                    STAGE_W as u32,
                    STAGE_H as u32,
                    &self.pbgra_buf,
                    eff_x,
                    eff_y,
                    eff_w,
                    eff_h,
                    1.0,
                );
                surf.blit_pbgra_linear_under(
                    gw as u32,
                    gh as u32,
                    &glow_buf,
                    eff_x - pad_px,
                    eff_y - pad_px,
                    eff_w + pad_px * 2.0,
                    eff_h + pad_px * 2.0,
                    1.0,
                );
            } else {
                // Back-to-front SrcOver: glow first, then pet on top.
                surf.blit_pbgra_linear(
                    gw as u32,
                    gh as u32,
                    &glow_buf,
                    eff_x - pad_px,
                    eff_y - pad_px,
                    eff_w + pad_px * 2.0,
                    eff_h + pad_px * 2.0,
                    1.0,
                );
                surf.blit_pbgra_nearest(
                    STAGE_W as u32,
                    STAGE_H as u32,
                    &self.pbgra_buf,
                    eff_x,
                    eff_y,
                    eff_w,
                    eff_h,
                    1.0,
                );
            }
        } else if under {
            surf.blit_pbgra_nearest_under(
                STAGE_W as u32,
                STAGE_H as u32,
                &self.pbgra_buf,
                pet_x,
                pet_y,
                draw_w,
                draw_h,
                1.0,
            );
        } else {
            surf.blit_pbgra_nearest(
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
    }

    fn compute_overlay_hover_sig(hit_zones: &[HitZone], cursor_local: Option<(f32, f32)>) -> u64 {
        let Some((cx, cy)) = cursor_local else {
            return 0;
        };
        let mut h = OverlayHasher::new();
        let mut matched = false;
        for (idx, z) in hit_zones.iter().enumerate() {
            if z.rect.contains(cx, cy) {
                h.u32(idx as u32);
                matched = true;
            }
        }
        if matched { h.finish() } else { 0 }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_overlay_sig(
        &self,
        surf_w: i32,
        surf_h: i32,
        head_top_px: f32,
        feet: f32,
        rest: Option<u64>,
        visible_bubbles: &[(usize, BubbleState)],
        show_mini_player: bool,
        now: Instant,
    ) -> u64 {
        let mut h = OverlayHasher::new();
        h.i32(surf_w);
        h.i32(surf_h);
        h.i32(self.win_x);
        h.i32(self.win_y);
        h.i32(self.main_surface_x());
        h.i32(self.last_wa.work.x);
        h.i32(self.last_wa.work.y);
        h.i32(self.last_wa.work.w);
        h.i32(self.last_wa.work.h);
        h.f32(head_top_px);
        h.f32(feet);
        h.f32(self.dpi_scale);
        h.u32(self.settings.bubble_font_size);
        h.str(self.lang().as_str());

        if self.hub_open {
            h.u8(1);
            h.u8(match self.hub_tab {
                HubTab::Notifs => 0,
                HubTab::Clip => 1,
                HubTab::Stats => 2,
                HubTab::Typing => 3,
            });
            h.f32(self.hub_scroll);
            h.u8(match self.hub_resizing {
                None => 0,
                Some(HubResizeDir::N) => 1,
                Some(HubResizeDir::W) => 2,
                Some(HubResizeDir::E) => 3,
                Some(HubResizeDir::NW) => 4,
                Some(HubResizeDir::NE) => 5,
                Some(HubResizeDir::SW) => 6,
                Some(HubResizeDir::SE) => 7,
            });
            h.u32(self.settings.hub_width.unwrap_or(0));
            h.u32(self.settings.hub_height.unwrap_or(0));
            h.str(&self.compiled_skin.skin.name);
            h.u8(achievements::friendship_rank(&self.achievements) as u8);
            match self.session_timer_state(now) {
                SessionTimerState::Working(sec) => {
                    h.u8(1);
                    h.u64(sec);
                }
                SessionTimerState::Resting(sec) => {
                    h.u8(2);
                    h.u64(sec);
                }
            }
            h.bool(self.break_reminded);
            h.bool(self.break_escalated);
            h.u32(self.notif_history.len() as u32);
            h.u32(self.clip_history.len() as u32);
            match self.hub_tab {
                HubTab::Notifs => {
                    for item in &self.notif_history {
                        h.str(&item.app_name);
                        h.str(&item.title);
                        h.str(&item.body);
                        h.str(&item.time_str);
                    }
                }
                HubTab::Clip => {
                    let copied_idx = self
                        .copied_clip
                        .filter(|(_, until)| now < *until)
                        .map(|(ci, _)| ci as u32)
                        .unwrap_or(u32::MAX);
                    h.u32(copied_idx);
                    for item in self.clip_history.iter() {
                        h.u64(item.id);
                        h.str(&item.preview);
                        h.str(&item.time_str);
                        h.bool(item.is_on_disk());
                        if let crate::clip_spool::ClipData::Image {
                            width,
                            height,
                            thumb_w,
                            thumb_h,
                            thumb_pbgra,
                            ..
                        } = &item.data
                        {
                            h.u8(2);
                            h.u32(*width);
                            h.u32(*height);
                            h.u32(*thumb_w);
                            h.u32(*thumb_h);
                            h.u32(thumb_pbgra.len() as u32);
                        } else {
                            h.u8(1);
                        }
                    }
                }
                HubTab::Stats => {
                    let today = &self.daily_stats.data.today;
                    h.u64(today.work_sec);
                    h.u64(today.rest_sec);
                    h.u32(today.breaks);
                }
                HubTab::Typing => {
                    let today = &self.daily_stats.data.today;
                    h.u32(today.typing_sessions);
                    h.u32(today.best_cpm);
                    h.u32(avg_cpm(today));
                    for rec in self.daily_stats.data.top_typing.iter().take(5) {
                        h.u64(rec.at);
                        h.u32(rec.cpm);
                    }
                }
            }
        } else if rest.is_some() || !visible_bubbles.is_empty() {
            h.u8(2);
            h.bool(rest.is_some());
            h.u64(rest.unwrap_or(0));
            h.u32(visible_bubbles.len() as u32);
            for (orig_idx, b) in visible_bubbles {
                h.u32(*orig_idx as u32);
                h.u64(b.id);
                h.str(&b.badge);
                h.str(&b.title);
                h.str(&b.text);
                h.bool(b.color_swatch.is_some());
                if let Some(ref sw) = b.color_swatch {
                    h.str(sw);
                }
                if let Some(ab) = b.accent_border {
                    h.u8(1);
                    h.f32(ab.r);
                    h.f32(ab.g);
                    h.f32(ab.b);
                    h.f32(ab.a);
                } else {
                    h.u8(0);
                }
                h.u8(match b.style() {
                    BubbleStyle::Normal => 0,
                    BubbleStyle::Escalated => 1,
                    BubbleStyle::Achievement => 2,
                    BubbleStyle::Bsod => 3,
                });
                h.bool(b.alarm().is_some());
                h.bool(b.copyable_text.is_some());
                h.bool(
                    b.click_notif.is_some()
                        || b.click_open_settings_tab.is_some()
                        || b.click_open_hub_tab.is_some(),
                );
                let copied = self
                    .copied_bubble
                    .is_some_and(|(ci, u)| ci == *orig_idx && now < u);
                h.bool(copied);
                h.u32(b.actions.len() as u32);
                for act in &b.actions {
                    h.str(&act.id);
                    h.str(&act.label);
                    h.bool(act.primary);
                }
            }
        } else if show_mini_player {
            h.u8(3);
            h.str(&self.activity.media_artist);
            h.str(&self.activity.media_title);
            h.bool(self.activity.media_playing);
        }
        h.finish()
    }

    /// Renders the complete `main` companion window (pet + bubble OR Pixel Hub + mini-player)
    /// into `surf` and populates `self.hit_zones`.
    pub fn render_main(&mut self, ctx: &D2dContext, surf: &mut LayeredSurface) {
        self.hit_zones.clear();
        self.overlay_below_pet = false;
        self.last_top_overlay_bottom_y = None;
        let w = surf.width as f32;
        let h = self.win_h as f32;
        let now = Instant::now();
        let is_asleep = self.render_skin_stage();
        let chute_dims = {
            let chute = self.chute_layer.as_ref().filter(|_| self.parachute.visible());
            chute.unwrap_or(&self.skin_stage).to_pbgra32(&mut self.pbgra_buf);
            chute.map(|l| (l.width as u32, l.height as u32))
        };

        // Compute pet stage placement at bottom-center of main window
        let lay = self.pet_stage_layout(w, h);
        let px_scale = lay.px_scale;
        let draw_w = lay.draw_w;
        let draw_h = lay.draw_h;
        let offset_x = (self.win_x - self.main_surface_x()) as f32;
        let pet_x = lay.pet_x + offset_x;
        let pet_y = lay.pet_y;

        let _ = is_asleep;
        let head_top_v = self.head_top_virtual_y() as f32;
        let head_top_px = if chute_dims.is_some() {
            (pet_y - PAD_Y as f32 * px_scale).round()
        } else {
            (pet_y + head_top_v * px_scale).round()
        };

        // Pet hit box (tight around actual sprite body; suppressed during bottom swipe-out dive)
        if !self.swipe_out_active {
            let body_l = pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_left as f32 - 8.0) * px_scale;
            let body_r = pet_x + (STAGE_W as f32 * 0.5 + self.compiled_skin.rel_right as f32 + 8.0) * px_scale;
            let body_t = ((pet_y + head_top_v * px_scale).round() - 8.0).max(0.0);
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
        }
        let pet_hit_count = self.hit_zones.len();

        self.hub_rect = None;

        // Check whether any Direct2D vector/text overlay is actually visible on this frame.
        // Floating particles are pure-CPU pixel art and NEVER trigger Direct2D!
        let radial_active = self.is_radial_active();
        let visible_bubbles: Vec<(usize, BubbleState)> = if self.hub_open {
            Vec::new()
        } else {
            self.bubbles
                .iter()
                .enumerate()
                .filter(|(_, b)| !radial_active || b.is_persistent_prompt())
                .map(|(i, b)| (i, b.clone()))
                .collect()
        };
        let rest = if self.hub_open {
            None
        } else {
            self.rest_timer_seconds(now)
        };
        let show_mini_player = !self.hub_open
            && rest.is_none()
            && visible_bubbles.is_empty()
            && self.is_mini_player_visible();

        let has_d2d_overlay =
            self.hub_open || rest.is_some() || !visible_bubbles.is_empty() || show_mini_player;

        if !has_d2d_overlay {
            // Release cached overlay DIB immediately when no overlay is open (0 bytes in idle).
            self.overlay_dib_cache = None;
            // Pure-CPU fast path: clear DIB -> blit pet/drop-glow -> blit pixel-art particles.
            // ZERO Direct2D / DWrite / D3D10Warp calls!
            surf.clear_dib();
            self.blit_pet_layer(surf, chute_dims, pet_x, pet_y, draw_w, draw_h, px_scale, false);
            self.draw_particles_cpu(surf, w, offset_x, draw_w, head_top_px, now, false);
            if self.swipe_out_active {
                self.hit_zones.clear();
            }
            self.needs_redraw = false;
            return;
        }

        // Overlay path:
        // 1) Try Layer 3 overlay DIB snapshot cache (0 D2D calls when overlay state & hover are unchanged!).
        // 2) On cache miss, render D2D overlay FIRST with `surf.begin_draw()` (WITH Clear(0,0,0,0) —
        //    NEVER `begin_draw_no_clear()` so d2d1/WARP never allocates GDI->D3D11 readback textures!)
        //    and snapshot the clean overlay DIB before compositing the animated pet underneath.
        let feet = (pet_y + self.compiled_skin.foot_floor_virtual_y() as f32 * px_scale).round();
        let overlay_sig = self.compute_overlay_sig(
            surf.width,
            surf.height,
            head_top_px,
            feet,
            rest,
            &visible_bubbles,
            show_mini_player,
            now,
        );

        let cache_hit = if let Some(ref cache) = self.overlay_dib_cache {
            cache.sig == overlay_sig
                && cache.width == surf.width
                && cache.height == surf.height
                && Self::compute_overlay_hover_sig(&cache.hit_zones, self.cursor_local)
                    == cache.hover_sig
                && surf.restore_bgra_bytes(&cache.bgra)
        } else {
            false
        };

        let mut overlay_render_ok = true;
        if cache_hit {
            if let Some(ref cache) = self.overlay_dib_cache {
                self.hub_rect = cache.hub_rect;
                self.hub_max_scroll = cache.hub_max_scroll;
                self.overlay_below_pet = cache.overlay_below_pet;
                self.last_top_overlay_bottom_y = cache.last_top_overlay_bottom_y;
                self.hit_zones.extend(cache.hit_zones.iter().cloned());
            }
        } else {
            // Exact companion.css pixel-art palette (#101624 bg, #38bdf8 cyan border, #070b13 outline)
            let card_bg = ColorF::rgb(16, 22, 36);
            let card_border = ColorF::rgb(56, 189, 248);
            let card_shadow = ColorF::rgba(0, 0, 0, 158);
            let text_primary = ColorF::rgb(241, 245, 249);
            let text_muted = ColorF::rgb(148, 163, 184);
            let accent = ColorF::rgb(125, 211, 252);

            surf.begin_draw();

            let mut hub_ok = true;
            if self.hub_open {
                hub_ok = self
                    .draw_pixel_hub(
                        ctx,
                        surf,
                        w,
                        head_top_px,
                        feet,
                        card_bg,
                        card_border,
                        card_shadow,
                        text_primary,
                        text_muted,
                        accent,
                    )
                    .is_ok();
            } else if rest.is_some() || !visible_bubbles.is_empty() {
                let mut anchor = BubbleAnchor::Pet { head: head_top_px, feet };
                if let Some(sec) = rest {
                    if let Some(next) = self.draw_rest_timer(ctx, surf, head_top_px, feet, sec) {
                        self.overlay_below_pet |= matches!(next, BubbleAnchor::Below(_));
                        anchor = next;
                    }
                }
                for (orig_idx, b) in &visible_bubbles {
                    if let Some(next) = self.draw_speech_bubble(
                        ctx,
                        surf,
                        *orig_idx,
                        b,
                        w,
                        anchor,
                        card_bg,
                        b.accent_border.unwrap_or(card_border),
                        text_primary,
                        text_muted,
                        accent,
                    ) {
                        self.overlay_below_pet |= matches!(next, BubbleAnchor::Below(_));
                        anchor = next;
                    } else {
                        break;
                    }
                }
            } else if show_mini_player {
                // Hover Mini-Player stays visible even when hovering pet (permanent media control!)
                self.draw_mini_player(
                    ctx,
                    surf,
                    w,
                    head_top_px,
                    feet,
                    card_bg,
                    card_border,
                    card_shadow,
                    text_primary,
                );
            }

            let flush_ok = surf.end_draw_to_dib().is_ok();
            let end_ok = hub_ok && flush_ok;
            if end_ok {
                let overlay_hits = self.hit_zones[pet_hit_count..].to_vec();
                let hover_sig = Self::compute_overlay_hover_sig(&overlay_hits, self.cursor_local);
                let bgra = surf.copy_bgra_bytes();
                self.overlay_dib_cache = Some(OverlayDibCache {
                    sig: overlay_sig,
                    hover_sig,
                    width: surf.width,
                    height: surf.height,
                    hit_zones: overlay_hits,
                    hub_rect: self.hub_rect,
                    hub_max_scroll: self.hub_max_scroll,
                    overlay_below_pet: self.overlay_below_pet,
                    last_top_overlay_bottom_y: self.last_top_overlay_bottom_y,
                    bgra,
                });
            } else {
                self.overlay_dib_cache = None;
                overlay_render_ok = false;
            }
        }

        // 3) Composite floating pixel-art particles & animated pet UNDERNEATH the overlay (`DstOver`).
        //    Associativity of Porter-Duff Over: `Overlay over (Particles over (Pet over Glow))`
        //    is bit-identical to front-to-back `DstOver`: Overlay -> Particles -> Pet -> Glow!
        self.draw_particles_cpu(surf, w, offset_x, draw_w, head_top_px, now, true);
        self.blit_pet_layer(surf, chute_dims, pet_x, pet_y, draw_w, draw_h, px_scale, true);

        if self.swipe_out_active {
            self.hit_zones.clear();
        }
        self.needs_redraw = !overlay_render_ok;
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

    /// Center the overlay on the pet, limited by both the work area and the native surface.
    fn overlay_x_and_max_w(&self, win_w: f32, box_w: f32) -> (f32, f32) {
        let d = self.dpi_scale;
        let origin = self.main_surface_x() as f32;
        let margin = (10.0 * d).round();
        let pad_win = (8.0 * d).round();
        let mon_left = self.last_wa.work.x as f32;
        let mon_right = if self.last_wa.work.w > 0 {
            (self.last_wa.work.x + self.last_wa.work.w) as f32
        } else {
            self.win_x as f32 + win_w
        };
        let visible_left = (origin + pad_win).max(mon_left + margin);
        let visible_right = (origin + win_w - pad_win).min(mon_right - margin);
        let max_vis_w = (visible_right - visible_left).max(180.0 * d);

        let w = box_w.min(win_w - pad_win * 2.0);
        let centered_x = (win_w - w) * 0.5;
        let screen_left = self.win_x as f32 + centered_x;
        let left = screen_left.clamp(visible_left, (visible_right - w).max(visible_left));
        ((left - origin).min(win_w - pad_win - w).round(), max_vis_w)
    }

    fn draw_rest_timer(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        head: f32,
        feet: f32,
        sec: u64,
    ) -> Option<BubbleAnchor> {
        let d = self.dpi_scale;
        let fs = self.settings.bubble_font_size.clamp(10, 22) as f32 * d;
        let fmt = ctx.make_text_format("Consolas", fs, true, false, TextAlign::Center, true, false).ok()?;
        let text = i18n::format_rest_timer(self.lang(), &format_clock_hms(sec));
        let win_w = surf.width as f32;
        let h = (fs * 1.4 + 16.0 * d).round();
        let w = (ctx.measure_text(&text, &fmt, win_w, h).0 + 26.0 * d).ceil();
        let (x, _) = self.overlay_x_and_max_w(win_w, w);
        let above = (head - 6.0 * d - h).round();
        let below = above < self.overlay_min_y();
        let y = if below { (feet + 10.0 * d).round() } else { above };
        if y + h > surf.height as f32 - 6.0 * d {
            return None;
        }
        if !below {
            let bot_screen = self.win_y + (y + h + 6.0 * d).ceil() as i32;
            self.last_top_overlay_bottom_y = Some(
                self.last_top_overlay_bottom_y
                    .map_or(bot_screen, |prev| prev.max(bot_screen)),
            );
        }
        let green = ColorF::rgb(74, 222, 128);
        let tail_x = win_w * 0.5 + (self.win_x - self.main_surface_x()) as f32;
        surf.draw_pixel_card(
            x, y, w, h, ColorF::rgb(16, 22, 36), green, ColorF::rgba(0, 0, 0, 0),
            Some(tail_x), below, d,
        );
        surf.draw_text(&text, &fmt, x, y, w, h, green);
        let gap = (8.0 * d).round();
        Some(if below { BubbleAnchor::Below(y + h + gap) } else { BubbleAnchor::Above(y - gap) })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_speech_bubble(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        bubble_idx: usize,
        b: &BubbleState,
        win_w: f32,
        anchor: BubbleAnchor,
        bg: ColorF,
        border: ColorF,
        text_primary: ColorF,
        text_muted: ColorF,
        accent: ColorF,
    ) -> Option<BubbleAnchor> {
        let d = self.dpi_scale;
        let base_fs = (self.settings.bubble_font_size.clamp(10, 22) as f32) * d;
        let font_sz = base_fs * 0.94;
        let badge_sz = base_fs * 0.82;
        let btn_fs = base_fs * 0.88;
        let pad_x = (11.0 * d).round();
        let pad_t = (9.0 * d).round();
        let pad_b = (10.0 * d).round();
        let b2 = (2.0 * d).round();
        let fs_ratio = (self.settings.bubble_font_size.clamp(10, 22) as f32 / 13.0).clamp(1.0, 1.35);
        let max_card_w = (win_w - 16.0 * d).max(1.0);
        let card_w = (232.0 * fs_ratio * d)
            .clamp((200.0 * d).min(max_card_w), max_card_w)
            .round();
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
        let max_y = surf.height as f32 - 6.0 * d;
        let card_h = (pad_t + header_h + header_gap + title_h + body_h + actions_h + pad_b).round();
        let show_tail = matches!(anchor, BubbleAnchor::Pet { .. });
        let (card_y, below) = match anchor {
            BubbleAnchor::Pet { head, feet } => {
                let above = (head - 6.0 * d - card_h).round();
                if above < min_y {
                    ((feet + 10.0 * d).round(), true)
                } else {
                    (above, false)
                }
            }
            BubbleAnchor::Above(bottom) => (bottom - card_h, false),
            BubbleAnchor::Below(top) => (top, true),
        };
        // Never shrink just the frame while drawing its text and controls at full height.
        if card_y < min_y || card_y + card_h > max_y {
            return None;
        }
        let (card_x, _) = self.overlay_x_and_max_w(win_w, card_w);
        if !below {
            let bot_screen = self.win_y + (card_y + card_h).round() as i32;
            self.last_top_overlay_bottom_y = Some(
                self.last_top_overlay_bottom_y
                    .map_or(bot_screen, |prev| prev.max(bot_screen)),
            );
        }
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
            BubbleStyle::Normal if b.alarm().is_some() => (
                bg, border, ColorF::rgb(7, 16, 31), border, ColorF::rgb(186, 230, 253),
            ),
            BubbleStyle::Normal => (
                if card_hovered { ColorF::rgb(21, 30, 48) } else { bg },
                if card_hovered { ColorF::rgb(125, 211, 252) } else { border },
                accent,
                ColorF::rgb(23, 37, 61),
                ColorF::rgba(56, 189, 248, 115),
            ),
        };

        let tail_x = win_w * 0.5 + (self.win_x - self.main_surface_x()) as f32;
        surf.draw_pixel_card(
            card_x,
            card_y,
            card_w,
            card_h,
            eff_bg,
            eff_border,
            no_shadow,
            if show_tail { Some(tail_x) } else { None },
            below,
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
            let badge_w = (badge_tw + 14.0 * d).clamp((36.0 * d).min(badge_max_w), badge_max_w).round();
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
            let min_bw = if b.actions.len() >= 4 { 26.0 * d } else { 48.0 * d };
            let max_right = card_x + card_w - pad_x;
            for (i, act) in b.actions.iter().enumerate() {
                let raw_bw = if b.actions.len() == 1 {
                    total_avail
                } else if i + 1 == b.actions.len() {
                    (max_right - bx).max(min_bw)
                } else {
                    (total_avail * (nat_ws[i] / nat_sum)).floor().max(min_bw)
                };
                let bw = raw_bw.min((max_right - bx).max(16.0 * d));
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
        let gap = (8.0 * d).round();
        Some(if below {
            BubbleAnchor::Below(card_y + card_h + gap)
        } else {
            BubbleAnchor::Above(card_y - gap)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pixel_hub(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        win_w: f32,
        head_top_px: f32,
        feet_px: f32,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
        text_muted: ColorF,
        accent: ColorF,
    ) -> Result<(), String> {
        let d = self.dpi_scale;
        let lang = self.lang();
        let now = Instant::now();
        let b2 = (2.0 * d).round();
        let b1 = (1.0 * d).round();
        let base_fs = (self.settings.bubble_font_size.clamp(10, 22) as f32) * d;

        // Independent of pet scale: Hub always stays readable even when the pet is small.
        let fs_ratio = (self.settings.bubble_font_size.clamp(10, 22) as f32 / 13.0).clamp(1.0, 1.4);
        let default_w_css = (280.0 * fs_ratio).round();
        let default_h_css = (235.0 * fs_ratio).round();
        let desired_w = (self.settings.hub_width.map(|v| v as f32).unwrap_or(default_w_css)) * d;
        let desired_h = (self.settings.hub_height.map(|v| v as f32).unwrap_or(default_h_css)) * d;

        let min_y = self.overlay_min_y();
        let (_, max_vis_w) = self.overlay_x_and_max_w(win_w, desired_w);
        let max_w = (win_w * 0.96).min(max_vis_w).max(180.0 * d);
        let min_w = (236.0 * d).min(max_w);
        let card_w = desired_w.clamp(min_w, max_w).round();
        let (card_x, _) = self.overlay_x_and_max_w(win_w, card_w);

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

        let fmt_tab = ctx.make_text_format("Consolas", fs_tab, true, false, TextAlign::Center, true, false)?;
        let fmt_meta_l = ctx.make_text_format("Consolas", fs_meta, true, false, TextAlign::Left, true, false)?;
        let fmt_meta_t = ctx.make_text_format("Consolas", fs_meta, false, true, TextAlign::Left, true, false)?;
        let fmt_meta_r = ctx.make_text_format("Consolas", fs_meta, false, true, TextAlign::Right, true, false)?;
        let fmt_text = ctx.make_text_format("Consolas", fs_text, false, false, TextAlign::Left, false, true)?;
        let fmt_empty = ctx.make_text_format("Consolas", fs_empty, false, false, TextAlign::Center, false, true)?;
        let fmt_footer = ctx.make_text_format("Consolas", fs_footer, true, false, TextAlign::Center, true, false)?;
        let fmt_sec = ctx.make_text_format("Consolas", fs_sec, true, false, TextAlign::Left, true, false)?;
        let fmt_stat_l = ctx.make_text_format("Consolas", fs_stat, false, false, TextAlign::Left, true, false)?;
        let fmt_stat_r = ctx.make_text_format("Consolas", fs_stat, true, false, TextAlign::Right, true, false)?;

        // --- 1. Pre-measure header & footer chrome BEFORE sizing card_h so tabs/list NEVER overflow ---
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

        let name_bar_h = (fs_meta * 1.25 + 4.0 * d).round();
        let tabs_total_h = (tab_rows.len() as f32) * tab_h + ((tab_rows.len().saturating_sub(1)) as f32) * tab_gap;
        let header_h = tabs_total_h.max(close_sz);
        let footer_btn_h = (fs_footer * 1.25 + 8.0 * d + b2 * 2.0).max(24.0 * d).round();
        let footer_top_pad = (4.0 * d).round();
        let footer_total_h = b2 + footer_top_pad + footer_btn_h;

        let chrome_h = pad_y * 2.0 + name_bar_h + (6.0 * d).round() + header_h + gap * 2.0 + footer_total_h;
        let min_h = (chrome_h + 48.0 * d).max(180.0 * d);
        let above = head_top_px - min_y - 6.0 * d;
        let below = surf.height as f32 - feet_px - 18.0 * d;
        let open_below = below > above && above < 480.0 * d;
        let max_h = (if open_below { below } else { above }).max(min_h);
        let card_h = desired_h.clamp(min_h, max_h).round();
        let card_y = if open_below {
            (feet_px + 10.0 * d).round()
        } else {
            (head_top_px - card_h - 6.0 * d).max(min_y).round()
        };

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
            Some(win_w * 0.5 + (self.win_x - self.main_surface_x()) as f32),
            open_below,
            d,
        );

        // Base HubArea zone so clicking empty padding inside Hub never drags the pet
        self.hit_zones.push(HitZone {
            rect: card_rect,
            action: HitAction::HubArea,
        });

        // --- 0.5. Compact Pet Name, Live Work/Rest Timer & Rank Title Bar (Legend rank = golden name!) ---
        let rank = achievements::friendship_rank(&self.achievements);
        let is_legend = rank == FriendshipRank::Legend;
        let name_y = card_y + pad_y;
        let name_txt = if is_legend {
            format!("★ {}", self.compiled_skin.skin.name)
        } else {
            self.compiled_skin.skin.name.clone()
        };
        let name_col = if is_legend {
            ColorF::rgb(251, 191, 36) // Gleaming gold for Legend rank!
        } else {
            text_primary
        };

        let (timer_full, timer_short, timer_col) = match self.session_timer_state(now) {
            SessionTimerState::Working(sec) => {
                let clock = format_clock_hms(sec);
                let col = if self.break_reminded && self.break_escalated {
                    ColorF::rgb(248, 113, 113)
                } else if self.break_reminded {
                    ColorF::rgb(251, 191, 36)
                } else {
                    ColorF::rgb(56, 189, 248)
                };
                (
                    format!("{} {clock}", i18n::tr(lang, "Работа", "Work")),
                    clock,
                    col,
                )
            }
            SessionTimerState::Resting(sec) => {
                let clock = format_clock_hms(sec);
                (
                    format!("{} {clock}", i18n::tr(lang, "Отдых", "Rest")),
                    clock,
                    ColorF::rgb(74, 222, 128),
                )
            }
        };

        let rank_gap = (6.0 * d).round();
        let rank_w = if rank != FriendshipRank::None {
            let r_txt = rank.title(lang.as_str());
            (ctx.measure_text(r_txt, &fmt_meta_r, inner_w * 0.38, name_bar_h)
                .0
                .ceil()
                + 2.0 * d)
                .min(inner_w * 0.38)
        } else {
            0.0
        };
        let left_avail = if rank_w > 0.0 {
            (inner_w - rank_w - rank_gap).max(40.0)
        } else {
            inner_w
        };

        let name_nat_w = ctx
            .measure_text(&name_txt, &fmt_meta_l, left_avail, name_bar_h)
            .0
            .ceil();
        let full_w = ctx
            .measure_text(&timer_full, &fmt_meta_t, left_avail, name_bar_h)
            .0
            .ceil();
        let short_w = ctx
            .measure_text(&timer_short, &fmt_meta_t, left_avail, name_bar_h)
            .0
            .ceil();

        let sep_gap = (8.0 * d).round();
        let dot_sz = (4.0 * d).round().max(3.0);
        let dot_gap = (4.0 * d).round();
        let dot_total = dot_sz + dot_gap;

        let (name_alloc, timer_txt, timer_text_w) =
            if name_nat_w + sep_gap + dot_total + full_w <= left_avail {
                (name_nat_w, timer_full.as_str(), full_w)
            } else if name_nat_w + sep_gap + dot_total + short_w <= left_avail {
                (name_nat_w, timer_short.as_str(), short_w)
            } else {
                let alloc = (left_avail - sep_gap - dot_total - short_w).max(24.0);
                (alloc, timer_short.as_str(), short_w)
            };

        surf.draw_text(
            &name_txt,
            &fmt_meta_l,
            inner_x,
            name_y,
            (name_alloc + 2.0 * d).min(left_avail),
            name_bar_h,
            name_col,
        );

        let timer_x = (inner_x + name_alloc + sep_gap).round();
        let timer_rem = (inner_x + left_avail - timer_x).max(0.0);
        if timer_rem >= dot_total + 12.0 * d {
            let dot_y = (name_y + (name_bar_h - dot_sz) * 0.5).round();
            surf.fill_rect(timer_x, dot_y, dot_sz, dot_sz, timer_col);
            surf.draw_text(
                timer_txt,
                &fmt_meta_t,
                timer_x + dot_total,
                name_y,
                (timer_text_w + 2.0 * d).min((timer_rem - dot_total).max(0.0)),
                name_bar_h,
                timer_col,
            );
        }

        if rank != FriendshipRank::None {
            surf.draw_text(
                rank.title(lang.as_str()),
                &fmt_meta_r,
                inner_x + inner_w - rank_w,
                name_y,
                rank_w,
                name_bar_h,
                if is_legend { ColorF::rgb(251, 191, 36) } else { text_muted },
            );
        }
        surf.fill_rect(
            inner_x,
            name_y + name_bar_h + (2.0 * d).round(),
            inner_w,
            b1,
            if is_legend { ColorF::rgba(251, 191, 36, 110) } else { ColorF::rgb(30, 41, 59) },
        );

        let header_y = name_y + name_bar_h + (6.0 * d).round();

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
                    let img_thumb_h = 34.0 * d;
                    let img_content_h = (meta_h + 2.0 * d + fs_text * 1.2 + 1.0 * d + meta_h).max(img_thumb_h);
                    let mut h = 0.0f32;
                    for (i, item) in self.clip_history.iter().enumerate() {
                        let ch = match &item.data {
                            crate::clip_spool::ClipData::Text { .. } => {
                                let th = ctx
                                    .measure_text(&item.preview, &fmt_text, body_w, two_line_max)
                                    .1
                                    .min(two_line_max)
                                    .max(fs_text * 1.2);
                                (item_pad_y * 2.0 + meta_h + 2.0 * d + th + b2 * 2.0).ceil()
                            }
                            crate::clip_spool::ClipData::Image { .. } => {
                                (item_pad_y * 2.0 + img_content_h + b2 * 2.0).ceil()
                            }
                        };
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
        let mut pending_thumbs: Vec<(usize, f32, f32, f32, f32)> = Vec::new();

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
                            let c_top = copy_rect.y.max(list_y);
                            let c_bot = (copy_rect.y + copy_rect.h).min(list_bottom);
                            let vis_copy_rect = UiRect {
                                x: copy_rect.x,
                                y: c_top,
                                w: copy_rect.w,
                                h: (c_bot - c_top).max(0.0),
                            };
                            let copy_hov = vis_copy_rect.h > 1.0 && self.is_hovered(vis_copy_rect);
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

                            // Right-side square pixel dismiss button
                            let cbg = if copy_hov {
                                ColorF::rgb(69, 26, 36)
                            } else {
                                ColorF::rgb(30, 41, 59)
                            };
                            let cbdr = if copy_hov {
                                ColorF::rgb(248, 113, 113)
                            } else {
                                ColorF::rgb(51, 65, 85)
                            };
                            let cfg = if copy_hov {
                                ColorF::rgb(255, 255, 255)
                            } else {
                                text_muted
                            };
                            surf.fill_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, cbg);
                            surf.stroke_rect(copy_rect.x, copy_rect.y, copy_rect.w, copy_rect.h, b2, cbdr);
                            let icon_px = (9.0 * d).round();
                            surf.draw_pixel_close_icon(
                                copy_rect.x,
                                copy_rect.y,
                                copy_rect.w,
                                copy_rect.h,
                                icon_px,
                                cfg,
                            );

                            if vis_row_rect.h > 1.0 {
                                self.hit_zones.push(HitZone {
                                    rect: vis_row_rect,
                                    action: HitAction::HubNotifClick(idx),
                                });
                            }
                            if vis_copy_rect.h > 1.0 {
                                self.hit_zones.push(HitZone {
                                    rect: vis_copy_rect,
                                    action: HitAction::HubNotifDismiss(idx),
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
                    let clip_disk_label = i18n::tr(lang, "Буфер • ДИСК", "Clipboard • DISK");
                    let img_thumb_w = 48.0 * d;
                    let img_thumb_h = 34.0 * d;
                    let img_content_h = (meta_h + 2.0 * d + fs_text * 1.2 + 1.0 * d + meta_h).max(img_thumb_h);
                    for idx in 0..self.clip_history.len() {
                        let item = &self.clip_history[idx];
                        let (ch, text_th) = match &item.data {
                            crate::clip_spool::ClipData::Text { .. } => {
                                let th = ctx
                                    .measure_text(&item.preview, &fmt_text, body_w, two_line_max)
                                    .1
                                    .min(two_line_max)
                                    .max(fs_text * 1.2);
                                ((item_pad_y * 2.0 + meta_h + 2.0 * d + th + b2 * 2.0).ceil(), th)
                            }
                            crate::clip_spool::ClipData::Image { .. } => {
                                ((item_pad_y * 2.0 + img_content_h + b2 * 2.0).ceil(), 0.0)
                            }
                        };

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

                            match &item.data {
                                crate::clip_spool::ClipData::Text { .. } => {
                                    let hdr = if item.is_on_disk() {
                                        clip_disk_label
                                    } else {
                                        clip_label
                                    };
                                    surf.draw_text(
                                        hdr,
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
                                        &item.preview,
                                        &fmt_text,
                                        bx,
                                        by + meta_h + 2.0 * d,
                                        body_w,
                                        text_th + 2.0,
                                        ColorF::rgb(226, 232, 240),
                                    );
                                }
                                crate::clip_spool::ClipData::Image {
                                    width,
                                    height,
                                    thumb_pbgra,
                                    thumb_w,
                                    thumb_h,
                                    ..
                                } => {
                                    // Crisp framed thumbnail on the left
                                    let tx = bx;
                                    let ty = by + ((img_content_h - img_thumb_h) * 0.5).max(0.0);
                                    surf.fill_rect(
                                        tx,
                                        ty,
                                        img_thumb_w,
                                        img_thumb_h,
                                        ColorF::rgb(15, 23, 42),
                                    );
                                    if *thumb_w > 0 && *thumb_h > 0 && !thumb_pbgra.is_empty() {
                                        let pad = (1.5 * d).max(1.0);
                                        let avail_w = (img_thumb_w - pad * 2.0).max(4.0);
                                        let avail_h = (img_thumb_h - pad * 2.0).max(4.0);
                                        let scale = (avail_w / (*thumb_w as f32))
                                            .min(avail_h / (*thumb_h as f32));
                                        let dw = (*thumb_w as f32 * scale).max(1.0);
                                        let dh = (*thumb_h as f32 * scale).max(1.0);
                                        let ox = tx + (img_thumb_w - dw) * 0.5;
                                        let oy = ty + (img_thumb_h - dh) * 0.5;
                                        pending_thumbs.push((idx, ox, oy, dw, dh));
                                    }
                                    surf.stroke_rect(
                                        tx,
                                        ty,
                                        img_thumb_w,
                                        img_thumb_h,
                                        (1.0 * d).max(1.0),
                                        ColorF::rgb(51, 65, 85),
                                    );

                                    let rx = bx + img_thumb_w + 7.0 * d;
                                    let rw = (body_w - img_thumb_w - 7.0 * d).max(40.0);
                                    let img_title = format!(
                                        "🖼 {} {}×{}",
                                        i18n::tr(lang, "Изображение", "Image"),
                                        width,
                                        height
                                    );
                                    let hdr = if item.is_on_disk() {
                                        i18n::tr(lang, "Картинка • ДИСК", "Image • DISK")
                                    } else {
                                        i18n::tr(lang, "Картинка • RAM", "Image • RAM")
                                    };
                                    surf.draw_text(
                                        hdr,
                                        &fmt_meta_l,
                                        rx,
                                        by,
                                        (rw - time_w - 4.0 * d).max(24.0),
                                        meta_h,
                                        accent,
                                    );
                                    surf.draw_text(
                                        &item.time_str,
                                        &fmt_meta_r,
                                        rx + rw - time_w,
                                        by,
                                        time_w,
                                        meta_h,
                                        ColorF::rgb(100, 116, 139),
                                    );
                                    surf.draw_text(
                                        &img_title,
                                        &fmt_text,
                                        rx,
                                        by + meta_h + 2.0 * d,
                                        rw,
                                        fs_text * 1.25,
                                        ColorF::rgb(226, 232, 240),
                                    );
                                    let (sub_lbl, sub_col) = if is_copied {
                                        (
                                            i18n::tr(lang, "Скопировано!", "Copied!"),
                                            ColorF::rgb(74, 222, 128),
                                        )
                                    } else if item.is_on_disk() {
                                        (
                                            i18n::tr(lang, "На диске • нажми", "On disk • click"),
                                            ColorF::rgb(148, 163, 184),
                                        )
                                    } else {
                                        (
                                            i18n::tr(lang, "В памяти (RAM)", "In memory (RAM)"),
                                            ColorF::rgb(148, 163, 184),
                                        )
                                    };
                                    surf.draw_text(
                                        sub_lbl,
                                        &fmt_meta_l,
                                        rx,
                                        by + meta_h + 2.0 * d + fs_text * 1.2 + 1.0 * d,
                                        rw,
                                        meta_h,
                                        sub_col,
                                    );
                                }
                            }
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
            let min_thumb = (18.0 * d).min(list_h);
            let thumb_h = ((list_h / total_content_h) * list_h).clamp(min_thumb, list_h);
            let frac = if self.hub_max_scroll > 0.0 {
                self.hub_scroll / self.hub_max_scroll
            } else {
                0.0
            };
            let thumb_y = list_y + frac * (list_h - thumb_h);
            surf.fill_rect(sb_x, thumb_y.round(), sb_w, thumb_h.round(), ColorF::rgb(51, 65, 85)); // #334155
        }

        // Put the corner grip on the side with room to expand.
        let grip_right = self.win_x < self.main_surface_x();
        let grip_dir = if grip_right { HubResizeDir::SE } else { HubResizeDir::SW };
        let grip_rect = UiRect {
            x: if grip_right { card_x + card_w - 11.0 * d } else { card_x - 5.0 * d },
            y: card_y + card_h - 11.0 * d,
            w: 16.0 * d,
            h: 16.0 * d,
        };
        let grip_col = if self.is_hovered(grip_rect) || self.hub_resizing == Some(grip_dir) {
            ColorF::rgb(255, 255, 255)
        } else {
            ColorF::rgba(125, 211, 252, 199) // #7dd3fc @ 0.78
        };
        let grip_sz = (7.0 * d).round();
        let gx = if grip_right {
            (card_x + card_w - 3.0 * d - grip_sz).round()
        } else {
            (card_x + 3.0 * d).round()
        };
        let gy = (card_y + card_h - 3.0 * d - grip_sz).round();
        let stem_x = if grip_right { gx + grip_sz - b2 } else { gx };
        surf.fill_rect(stem_x, gy, b2, grip_sz, grip_col);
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
            rect: grip_rect,
            action: HitAction::HubResize(grip_dir),
        });

        // Blit visible clipboard thumbnails directly into DIB after flushing D2D (zero CopyFromMemory!)
        if !pending_thumbs.is_empty() {
            surf.end_draw_to_dib()?;
            let clip = Some([inner_x, list_y, inner_x + item_w, list_bottom]);
            for (clip_idx, ox, oy, dw, dh) in pending_thumbs {
                if let Some(item) = self.clip_history.get(clip_idx) {
                    if let crate::clip_spool::ClipData::Image {
                        thumb_pbgra,
                        thumb_w,
                        thumb_h,
                        ..
                    } = &item.data
                    {
                        surf.blit_pbgra_linear_clipped(
                            *thumb_w,
                            *thumb_h,
                            thumb_pbgra,
                            ox,
                            oy,
                            dw,
                            dh,
                            1.0,
                            clip,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_mini_player(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        win_w: f32,
        head_top_px: f32,
        feet_px: f32,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        text_primary: ColorF,
    ) {
        let d = self.dpi_scale;
        let b2 = (2.0 * d).round();
        let base_fs = (self.settings.bubble_font_size.clamp(10, 22) as f32) * d;
        let max_mp_w = (win_w - 16.0 * d).max(1.0);
        let mp_w = (232.0 * d).clamp((200.0 * d).min(max_mp_w), max_mp_w).round();
        let mp_h = (66.0 * d).round();
        let (mp_x, _) = self.overlay_x_and_max_w(win_w, mp_w);
        let min_y = self.overlay_min_y();
        let above = (head_top_px - mp_h - 6.0 * d).round();
        let below = above < min_y;
        let mp_y = if below {
            let max_y = (surf.height as f32 - mp_h - 6.0 * d).max(min_y);
            (feet_px + 10.0 * d).round().min(max_y)
        } else {
            above
        };
        self.overlay_below_pet = below;
        if !below {
            let bot_screen = self.win_y + (mp_y + mp_h + 6.0 * d).ceil() as i32;
            self.last_top_overlay_bottom_y = Some(
                self.last_top_overlay_bottom_y
                    .map_or(bot_screen, |prev| prev.max(bot_screen)),
            );
        }

        let tail_x = win_w * 0.5 + (self.win_x - self.main_surface_x()) as f32;
        surf.draw_pixel_card(mp_x, mp_y, mp_w, mp_h, bg, border, shadow, Some(tail_x), below, d);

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
        let card_w = (232.0 * d).round();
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
        let tail_x = if self.last_wa.work.w > 0 {
            let pet_cx = self.win_x + self.win_w / 2;
            let hx = (pet_cx - total_w / 2).clamp(
                self.last_wa.work.x + 4,
                (self.last_wa.work.x + self.last_wa.work.w - total_w - 4).max(self.last_wa.work.x + 4),
            );
            (pet_cx - hx) as f32
        } else {
            total_w as f32 * 0.5
        };
        surf.draw_pixel_card(cx, cy, card_w, card_h, bg, border, shadow, Some(tail_x), below_pet, d);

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
        let lay = self.pet_stage_layout(self.win_w as f32, self.win_h as f32);
        let head_top_v = self.head_top_virtual_y() as f32;
        let head_screen_y = self.win_y + (lay.pet_y + head_top_v * lay.px_scale).round() as i32;
        let foot_screen_y = self.win_y + (lay.pet_y + self.compiled_skin.foot_floor_virtual_y() as f32 * lay.px_scale).round() as i32;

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
    // Keep the transparent overlay canvas at least 1.0x (480x460 logical) so speech bubbles,
    // Pixel Hub, and Mini-Player never shrink or overflow when the pet is scaled down.
    let sc = scale.clamp(1.0, 2.5) as f32 * dpi_scale;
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
    for (i, slot) in kern.iter_mut().enumerate() {
        let d = i as f32 - RAD as f32;
        let w = (-d * d * inv2s2).exp();
        *slot = w;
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
            for (k, &kw) in kern.iter().enumerate() {
                let xx = x as isize + k as isize - RAD as isize;
                if xx >= 0 && (xx as usize) < gw {
                    acc += a0[row + xx as usize] * kw;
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
            for (k, &kw) in kern.iter().enumerate() {
                let yy = y as isize + k as isize - RAD as isize;
                if yy >= 0 && (yy as usize) < gh {
                    acc += a1[yy as usize * gw + x] * kw;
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
    #[cfg(windows)]
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn idle_filter_ignores_desk_bumps_and_wakes_on_real_input() {
        let t0 = Instant::now();
        let mut f = IdleFilter::new(t0, 0, 0);

        // Active work -> passes through raw idle
        assert_eq!(f.update(t0, 100, (500, 500), 1.0, 0, 0, false, false, false), 100);

        // User walks away for 90 seconds
        let t_idle = t0 + Duration::from_secs(90);
        let eff = f.update(t_idle, 90_000, (500, 500), 1.0, 0, 0, false, false, false);
        assert!(eff >= 90_000, "expected >= 90s idle, got {eff}");

        // Desk bump #1: mouse jumps 25px, Windows resets raw_idle_ms to 0
        let t_bump1 = t_idle + Duration::from_secs(1);
        let eff_b1 = f.update(t_bump1, 0, (520, 515), 1.0, 0, 0, false, false, false);
        assert!(eff_b1 >= 91_000, "small desk bump must NOT reset idle: got {eff_b1}");

        // Desk bump #2: another 20px nudge (total ~45px < 120px)
        let t_bump2 = t_bump1 + Duration::from_secs(5);
        let eff_b2 = f.update(t_bump2, 0, (535, 530), 1.0, 0, 0, false, false, false);
        assert!(eff_b2 >= 96_000, "second small desk bump must NOT reset idle: got {eff_b2}");

        // Single edge-clamped / +1,-1 vibration (zero cursor delta, single raw drop)
        let t_vib = t_bump2 + Duration::from_secs(2);
        let eff_vib = f.update(t_vib, 0, (535, 530), 1.0, 0, 0, false, false, false);
        assert!(eff_vib >= 98_000, "single zero-delta vibration must NOT reset idle: got {eff_vib}");

        // Deliberate mouse move (>= 120px from anchor (500,500)) -> wakes up immediately!
        let t_move = t_vib + Duration::from_secs(1);
        assert_eq!(f.update(t_move, 0, (660, 500), 1.0, 0, 0, false, false, false), 0);

        // Enter idle again and wake up via keyboard (explicit_seq increment) with 0px move
        let t_idle2 = t_move + Duration::from_secs(60);
        assert!(f.update(t_idle2, 60_000, (660, 500), 1.0, 0, 0, false, false, false) >= 60_000);
        let t_key = t_idle2 + Duration::from_secs(1);
        assert_eq!(f.update(t_key, 0, (660, 500), 1.0, 1, 0, false, false, false), 0);

        // Enter idle again and wake up via primary mouse click OUTSIDE companion
        let t_idle2b = t_key + Duration::from_secs(60);
        assert!(f.update(t_idle2b, 60_000, (660, 500), 1.0, 1, 0, false, false, false) >= 60_000);
        let t_click_out = t_idle2b + Duration::from_secs(1);
        assert_eq!(f.update(t_click_out, 0, (660, 500), 1.0, 1, 1, false, false, false), 0);

        // Enter idle again and wake up via sustained mouse wheel scroll (2 zero-delta drops >= 80ms apart)
        let t_idle3 = t_click_out + Duration::from_secs(60);
        assert!(f.update(t_idle3, 60_000, (660, 500), 1.0, 1, 1, false, false, false) >= 60_000);
        let t_scroll1 = t_idle3 + Duration::from_millis(500);
        assert!(f.update(t_scroll1, 0, (660, 500), 1.0, 1, 1, false, false, false) >= 60_000);
        let t_scroll2 = t_scroll1 + Duration::from_millis(200);
        assert_eq!(f.update(t_scroll2, 0, (660, 500), 1.0, 1, 1, false, false, false), 0);

        // DPI scaling check: at 1.5x DPI, 140 physical px (< 180) is still ignored; 190px wakes up
        let t_idle4 = t_scroll2 + Duration::from_secs(60);
        assert!(f.update(t_idle4, 60_000, (500, 500), 1.5, 1, 1, false, false, false) >= 60_000);
        let t_dpi_bump = t_idle4 + Duration::from_secs(1);
        assert!(f.update(t_dpi_bump, 0, (640, 500), 1.5, 1, 1, false, false, false) >= 61_000);
        let t_dpi_move = t_dpi_bump + Duration::from_secs(1);
        assert_eq!(f.update(t_dpi_move, 0, (690, 500), 1.5, 1, 1, false, false, false), 0);
    }

    #[test]
    fn idle_filter_preserves_rest_on_companion_clicks_and_hub_navigation() {
        let t0 = Instant::now();
        let mut f = IdleFilter::new(t0, 0, 0);
        assert_eq!(f.update(t0, 100, (1700, 950), 1.0, 0, 0, false, false, false), 100);

        // User rests for 2 minutes
        let t1 = t0 + Duration::from_secs(120);
        assert!(f.update(t1, 120_000, (1700, 950), 1.0, 0, 0, false, false, false) >= 120_000);

        // Right-click press + release on companion drops raw_idle_ms twice and bumps primary_mouse_seq
        let t_rdown = t1 + Duration::from_millis(100);
        let eff_rdown = f.update(t_rdown, 0, (1700, 950), 1.0, 0, 1, false, true, false);
        assert!(eff_rdown >= 120_100, "RMB down on companion must NOT reset rest: {eff_rdown}");

        let t_rup = t_rdown + Duration::from_millis(150);
        let eff_rup = f.update(t_rup, 0, (1700, 950), 1.0, 0, 2, false, true, true);
        assert!(eff_rup >= 120_250, "RMB up on companion must NOT reset rest: {eff_rup}");

        // Move up 180px inside open Hub and click a tab
        let t_tab = t_rup + Duration::from_millis(400);
        let eff_tab = f.update(t_tab, 0, (1700, 770), 1.0, 0, 3, false, true, true);
        assert!(eff_tab >= 120_650, "Hub tab move & click must NOT reset rest: {eff_tab}");

        // Move back down to companion body while Hub is open, then close Hub via RMB
        let t_back = t_tab + Duration::from_millis(200);
        let eff_back = f.update(t_back, 0, (1700, 950), 1.0, 0, 3, false, true, true);
        assert!(eff_back >= 120_850, "Moving back to pet while Hub open must NOT reset rest: {eff_back}");

        // Left-click press + release on companion body (with Hub closed)
        let t_ldown = t_back + Duration::from_millis(300);
        let eff_ldown = f.update(t_ldown, 0, (1700, 950), 1.0, 0, 4, false, true, false);
        assert!(eff_ldown >= 121_150, "LMB down on companion must NOT reset rest: {eff_ldown}");
        let t_lup = t_ldown + Duration::from_millis(140);
        let eff_lup = f.update(t_lup, 0, (1700, 950), 1.0, 0, 5, false, true, false);
        assert!(eff_lup >= 121_290, "LMB up on companion must NOT reset rest: {eff_lup}");

        // Pressing a keyboard key while cursor is on companion MUST still wake up immediately
        let t_key = t_lup + Duration::from_millis(200);
        assert_eq!(f.update(t_key, 0, (1700, 950), 1.0, 1, 5, false, true, true), 0);

        // Rest again, then clicking outside companion MUST wake up immediately
        let t_rest2 = t_key + Duration::from_secs(90);
        assert!(f.update(t_rest2, 90_000, (1700, 950), 1.0, 1, 5, false, false, false) >= 90_000);
        let t_outside = t_rest2 + Duration::from_millis(500);
        assert_eq!(f.update(t_outside, 0, (1700, 950), 1.0, 1, 6, false, false, false), 0);
    }

    #[test]
    fn session_timer_state_tracks_work_and_rest_and_formats_clock() {
        assert_eq!(format_clock_hms(0), "00:00");
        assert_eq!(format_clock_hms(65), "01:05");
        assert_eq!(format_clock_hms(3661), "1:01:01");

        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.away_grace_sec = 15;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        let now = Instant::now();

        // Active work stretch
        comp.active_work_sec = 1455;
        comp.idle_sec = 12;
        assert_eq!(comp.session_timer_state(now), SessionTimerState::Working(1455));

        // Automatic idle >= 60s switches to Resting
        comp.idle_sec = 95;
        assert_eq!(comp.session_timer_state(now), SessionTimerState::Resting(95));

        // Manual away break during grace still shows work stretch (until grace ends)
        comp.idle_sec = 5;
        comp.away_started_at = Some(now - Duration::from_secs(10));
        assert_eq!(comp.session_timer_state(now), SessionTimerState::Working(1455));

        // Manual away break after grace shows post-grace rest seconds
        comp.away_started_at = Some(now - Duration::from_secs(15 + 42));
        assert_eq!(comp.session_timer_state(now), SessionTimerState::Resting(42));
    }

    #[test]
    fn companion_clicks_keep_rest_timer_and_away_break_running() {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.away_grace_sec = 10;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        let wa = MonitorWorkArea {
            work: MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
            monitor: MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        };
        comp.win_x = 1500;
        comp.win_y = 600;
        comp.hit_zones.push(HitZone {
            rect: UiRect { x: 100.0, y: 200.0, w: 120.0, h: 120.0 },
            action: HitAction::PetBody,
        });
        let pet_cursor = (1660, 860);

        // Arm idle filter at 90s rest
        comp.last_sec_tick = Instant::now() - Duration::from_secs(2);
        comp.tick(wa, pet_cursor, 90_000);
        assert!(comp.idle_sec >= 90, "expected >= 90s rest, got {}", comp.idle_sec);

        // Simulate stationary left-click press (dragging = true, drag_moved = false)
        comp.note_companion_click_down(Instant::now());
        comp.dragging = true;
        comp.drag_moved = false;
        comp.last_sec_tick = Instant::now() - Duration::from_secs(2);
        comp.tick(wa, pet_cursor, 0);
        assert!(comp.idle_sec >= 90, "LMB press on pet must not reset rest: {}", comp.idle_sec);

        // Release LMB without drag
        comp.dragging = false;
        comp.note_companion_click_up(Instant::now());
        comp.last_sec_tick = Instant::now() - Duration::from_secs(2);
        comp.tick(wa, pet_cursor, 0);
        assert!(comp.idle_sec >= 90, "LMB release on pet must not reset rest: {}", comp.idle_sec);

        // Simulate right-click toggling Hub open while resting
        comp.note_companion_click_down(Instant::now());
        comp.note_companion_right_click_up(Instant::now());
        comp.hub_open = true;
        comp.needs_redraw = false;
        comp.last_sec_tick = Instant::now() - Duration::from_secs(2);
        comp.tick(wa, pet_cursor, 0);
        assert!(comp.idle_sec >= 90, "RMB opening Hub must not reset rest: {}", comp.idle_sec);
        assert!(comp.needs_redraw, "open Hub must redraw on 1-second tick for live timer");

        // Actual drag (drag_moved = true) DOES mark active and reset rest
        comp.dragging = true;
        comp.drag_moved = true;
        comp.last_sec_tick = Instant::now() - Duration::from_secs(2);
        comp.tick(wa, pet_cursor, 0);
        assert_eq!(comp.idle_sec, 0, "actual pet drag must reset rest timer");
    }

    #[test]
    fn rest_timer_follows_the_hub_without_creating_speech() {
        let (bus, _rx) = EventBus::new();
        let settings = AppSettings {
            away_grace_sec: 0,
            language: "ru".into(),
            sound_enabled: false,
            ..Default::default()
        };
        let mut c = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        c.clear_bubble();
        c.talk_until = None;
        let remote_timer = |c: &CompanionState| {
            let state: serde_json::Value = serde_json::from_str(&c.build_remote_state_json()).unwrap();
            let timers: Vec<_> = state["bubbles"].as_array().unwrap().iter()
                .filter(|b| b["style"] == "rest").collect();
            assert!(timers.len() <= 1);
            timers.first().map(|b| b["text"].as_str().unwrap().to_owned())
        };
        c.start_away_break();
        assert_eq!(remote_timer(&c).as_deref(), Some("Отдых: 00:00"));
        c.away_started_at = Some(Instant::now() - Duration::from_secs(1));
        c.on_one_second_tick(995);
        assert_eq!(remote_timer(&c).as_deref(), Some("Отдых: 00:01"));
        c.away_started_at = Some(Instant::now() - Duration::from_secs(65));
        c.needs_redraw = false;
        c.on_one_second_tick(65_000);
        assert!(c.needs_redraw && c.sleeping && c.has_visible_bubbles());
        assert!(c.talk_until.is_none());
        assert_eq!(remote_timer(&c).as_deref(), Some("Отдых: 01:05"));
        c.activity.is_in_call = true;
        assert!(remote_timer(&c).is_none());
        c.activity.is_in_call = false;
        c.settings.dnd = true;
        assert!(remote_timer(&c).is_none());
        c.settings.dnd = false;
        c.on_one_second_tick(100);
        assert!(remote_timer(&c).is_none());
        c.settings.language = "en".into();
        c.on_one_second_tick(59_000);
        assert!(remote_timer(&c).is_none());
        c.on_one_second_tick(60_000);
        assert_eq!(remote_timer(&c).as_deref(), Some("Rest: 01:00"));
        c.on_one_second_tick(3_661_000);
        assert_eq!(remote_timer(&c).as_deref(), Some("Rest: 1:01:01"));
        c.on_one_second_tick(0);
        assert!(remote_timer(&c).is_none());
    }

    #[test]
    fn break_snooze_adds_ten_minutes_each_time_until_rest_or_reset() {
        for language in ["ru", "en"] {
            let (bus, _rx) = EventBus::new();
            let settings = AppSettings {
                language: language.into(),
                sound_enabled: false,
                break_interval_min: 45,
                ..Default::default()
            };
            let mut c = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
            c.clear_bubble();
            c.active_work_sec = 45 * 60 - 1;
            c.on_one_second_tick(0);
            for minutes in [45, 55, 65] {
                let idx = c.bubbles.iter().position(|b| b.is_break).unwrap();
                let message = &c.bubbles[idx].text;
                assert!(message.contains(&format!("{minutes} ")), "{message}");
                let work = c.active_work_sec;
                c.handle_hit_action(HitAction::BubbleAction(idx, "break_snooze".into()));
                assert_eq!(c.settings.break_interval_min, 45);
                assert_eq!(c.active_work_sec, work);
                assert!(!c.bubbles.iter().any(|b| b.is_break));
                let hub: serde_json::Value = serde_json::from_str(&c.build_remote_hub_json()).unwrap();
                assert_eq!(hub["stats"]["breakIntervalMin"], minutes + 10);
                c.on_one_second_tick(0);
                assert!(!c.bubbles.iter().any(|b| b.is_break));
                // Simulate the deadline without assuming exactly 600 one-second ticks.
                c.break_snooze.as_mut().unwrap().until = Instant::now();
                c.active_work_sec += 590;
                c.on_one_second_tick(0);
            }
            c.on_one_second_tick(c.settings.idle_reset_min.max(1) as u64 * 60_000);
            assert_eq!(c.active_work_sec, 0);
            c.active_work_sec = 45 * 60 - 1;
            c.on_one_second_tick(0);
            let idx = c.bubbles.iter().position(|b| b.is_break).unwrap();
            assert!(c.bubbles[idx].text.contains("45 "));
            c.handle_hit_action(HitAction::BubbleAction(idx, "break_snooze".into()));
            c.handle_event(AppEvent::ResetBreakTimer, MonitorWorkArea::default());
            let hub: serde_json::Value = serde_json::from_str(&c.build_remote_hub_json()).unwrap();
            assert_eq!(hub["stats"]["breakIntervalMin"], 45);
        }
    }

    #[test]
    fn auto_breaks_count_voluntary_rest_and_welcome_on_return() {
        let (bus, _rx) = EventBus::new();
        let settings = AppSettings {
            language: "ru".into(),
            sound_enabled: false,
            break_interval_min: 45,
            idle_reset_min: 2,
            ..Default::default()
        };
        let mut c = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        c.clear_bubble();
        let base_breaks = c.daily_stats.data.today.breaks;

        // 1. Brief work (< 5 min) + short idle (2 min) does NOT inflate breaks or spam welcome.
        c.active_work_sec = 2 * 60;
        c.on_one_second_tick(2 * 60_000);
        assert_eq!(c.active_work_sec, 0);
        assert_eq!(c.daily_stats.data.today.breaks, base_breaks);
        assert_eq!(c.pending_auto_return_welcome, None);
        // Staying away >= 5 min even after brief work still greets on return (no silent vanish).
        c.on_one_second_tick(5 * 60_000);
        assert_eq!(
            c.pending_auto_return_welcome,
            Some(AutoReturnWelcome { counted_break: false, rested_sec: 5 * 60 })
        );
        c.on_one_second_tick(0);
        assert_eq!(c.pending_auto_return_welcome, None);
        assert!(c.bubbles.iter().any(|b| b.badge == "О, вернулся"));

        // 2. Voluntary break after 20 min of work (< 45 min reminder) counts ONCE across
        //    multiple idle ticks, tracks peak rest duration (5 min), and welcomes on return.
        c.clear_bubble();
        c.active_work_sec = 20 * 60;
        c.on_one_second_tick(2 * 60_000);
        c.on_one_second_tick(3 * 60_000);
        c.on_one_second_tick(5 * 60_000);
        assert_eq!(c.active_work_sec, 0);
        assert_eq!(c.daily_stats.data.today.breaks, base_breaks + 1);
        assert_eq!(
            c.pending_auto_return_welcome,
            Some(AutoReturnWelcome { counted_break: true, rested_sec: 5 * 60 })
        );
        assert!(c.bubbles.is_empty(), "must not show Welcome back while user is still idle");
        c.on_one_second_tick(0);
        assert_eq!(c.pending_auto_return_welcome, None);
        let wb = c.bubbles.iter().find(|b| b.badge == "О, вернулся").expect("welcome bubble");
        assert!(wb.text.contains("5 мин"), "expected 5 мин duration in welcome text: {}", wb.text);

        // 3. Reminded break -> stepping away counts immediately, holds "Welcome back"
        //    until the user actually returns to the PC.
        c.clear_bubble();
        c.show_break_bubble(false);
        c.active_work_sec = 45 * 60;
        c.on_one_second_tick(2 * 60_000);
        assert_eq!(c.active_work_sec, 0);
        assert_eq!(c.daily_stats.data.today.breaks, base_breaks + 2);
        assert!(c.pending_auto_return_welcome.is_some());
        assert!(
            !c.bubbles.iter().any(|b| b.badge == "О, вернулся"),
            "must not show Welcome back while user is still idle"
        );
        c.on_one_second_tick(0);
        assert_eq!(c.pending_auto_return_welcome, None);
        assert!(c.bubbles.iter().any(|b| b.badge == "О, вернулся"));

        // 4. Snoozed break (+10 min clears break_reminded) -> stepping away STILL counts
        //    and welcomes the user on return.
        c.clear_bubble();
        c.show_break_bubble(false);
        let idx = c.bubbles.iter().position(|b| b.is_break).unwrap();
        c.handle_hit_action(HitAction::BubbleAction(idx, "break_snooze".into()));
        assert!(!c.break_reminded);
        c.clear_bubble();
        c.active_work_sec = 48 * 60;
        c.on_one_second_tick(2 * 60_000);
        assert_eq!(c.daily_stats.data.today.breaks, base_breaks + 3);
        assert!(c.pending_auto_return_welcome.is_some());
        c.on_one_second_tick(0);
        assert_eq!(c.pending_auto_return_welcome, None);
        assert!(c.bubbles.iter().any(|b| b.badge == "О, вернулся"));

        // 5. IdleFilter stays unarmed while reading/scrolling with small mouse nudges (< 15s idle).
        let t0 = Instant::now();
        let mut f = IdleFilter::new(t0, 0, 0);
        assert_eq!(f.update(t0, 0, (500, 500), 1.5, 0, 0, false, false, false), 0);
        // Pause 5s reading, then small 30px mouse nudge resets OS raw_idle_ms to 0 -> must stay active!
        let t1 = t0 + Duration::from_secs(5);
        assert_eq!(f.update(t1, 0, (530, 500), 1.5, 0, 0, false, false, false), 0);
        // Pause 8s reading, then single wheel scroll (0px move, raw_idle_ms = 0) -> must stay active!
        let t2 = t1 + Duration::from_secs(8);
        assert_eq!(f.update(t2, 0, (530, 500), 1.5, 0, 0, false, false, false), 0);
        // Once genuinely idle >= 15s, slow reading scrolls (every 4s, 2 notches) wake up!
        let t3 = t2 + Duration::from_secs(20);
        assert!(f.update(t3, 20_000, (530, 500), 1.5, 0, 0, false, false, false) >= 20_000);
        let t4 = t3 + Duration::from_secs(1);
        assert!(f.update(t4, 0, (530, 500), 1.5, 0, 0, false, false, false) >= 21_000);
        let t5 = t4 + Duration::from_secs(4);
        assert_eq!(f.update(t5, 0, (530, 500), 1.5, 0, 0, false, false, false), 0);
    }

    #[test]
    fn enabling_taskbar_mode_drops_from_current_position_and_can_be_interrupted() {
        let (bus, _rx) = EventBus::new();
        let settings = AppSettings { dock_to_taskbar: false, sound_enabled: false, ..Default::default() };
        let mut c = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        let area = MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
        let wa = MonitorWorkArea { work: area, monitor: area };
        c.win_x = c.drag_bounds(wa).1;
        let floor = c.taskbar_dock_y(wa);
        c.win_y = floor - 400;
        let x = c.win_x;
        let toggle = |c: &mut CompanionState| {
            let mut s = c.settings.clone();
            s.dock_to_taskbar = !s.dock_to_taskbar;
            c.handle_event(AppEvent::SettingsUpdated(s), wa);
        };
        toggle(&mut c);
        assert!(c.flying);
        assert_eq!(c.win_y, floor - 400);
        c.last_tick_at = Instant::now() - Duration::from_millis(32);
        c.tick(wa, (50, 50), 0);
        assert!(c.win_y > floor - 400 && c.win_y < floor);
        toggle(&mut c);
        assert!(!c.flying);
        let paused = c.win_y;
        c.tick(wa, (50, 50), 0);
        assert_eq!(c.win_y, paused);
        toggle(&mut c);
        for _ in 0..250 {
            c.last_tick_at = Instant::now() - Duration::from_millis(16);
            c.tick(wa, (50, 50), 0);
            if !c.flying { break; }
        }
        assert!(!c.flying);
        assert_eq!((c.win_x, c.win_y), (x, floor));
    }

    #[test]
    fn throw_does_not_spawn_bubbles_and_slime_sticks_every_6_to_7_throws() {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.dock_to_taskbar = true;
        settings.sound_enabled = false;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        let wa = MonitorWorkArea {
            work: MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
            monitor: MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        };
        comp.last_wa = wa;
        comp.win_x = 900;
        comp.win_y = 500;
        assert!((6..=7).contains(&comp.throws_until_slime));

        // Simulate 5 fast throws -> none should stick yet and NO throw bubbles should appear
        let initial_countdown = comp.throws_until_slime;
        for _ in 0..(initial_countdown - 1) {
            comp.win_x = 120;
            comp.win_y = 400;
            comp.launch_throw_or_drop(wa, -1800.0, -200.0);
            assert!(comp.bubbles.is_empty(), "Throw must not spawn speech bubbles");
            assert!(!comp.throw_can_stick);
            for _ in 0..8 {
                comp.last_tick_at = Instant::now() - Duration::from_millis(20);
                comp.tick(wa, (500, 500), 0);
            }
            assert!(comp.stuck_wall.is_none(), "Must not stick before 6-7th throw");
            assert!(comp.bubbles.is_empty(), "Wall impact must not spawn speech bubbles");
        }

        // Next throw (6th or 7th) arms slime and sticks on left wall hit!
        comp.win_x = 100;
        comp.win_y = 400;
        comp.launch_throw_or_drop(wa, -1800.0, 0.0);
        assert!(comp.throw_can_stick, "6-7th throw must arm slime stick");
        assert!(matches!(comp.parachute, Parachute::Off));
        for _ in 0..20 {
            comp.last_tick_at = Instant::now() - Duration::from_millis(20);
            comp.tick(wa, (500, 500), 0);
            if comp.stuck_wall.is_some() {
                break;
            }
        }
        assert_eq!(comp.stuck_wall, Some(WallStickSide::Left));
        assert!(!comp.flying, "Stuck pet must stop flying");
        assert!((6..=7).contains(&comp.throws_until_slime), "Next slime countdown must reset to 6-7");
        assert!(comp.bubbles.is_empty(), "Sticking must not spawn speech bubbles");

        // Short tug (< 44px) stretches slime and snaps back on release without unsticking
        let anchor = comp.stuck_anchor_win;
        comp.dragging = true;
        comp.drag_moved = false;
        comp.drag_start_cursor = (100, 400);
        comp.drag_start_win = anchor;
        comp.pointer_motion((122, 400));
        assert_eq!(comp.stuck_wall, Some(WallStickSide::Left));
        assert!(comp.stuck_pull > 0.3 && comp.stuck_pull < 1.0);
        assert!(comp.win_x > anchor.0, "Pet should stretch slightly away from left wall");
        comp.dragging = false;
        comp.finish_drag(wa);
        assert_eq!(comp.stuck_wall, Some(WallStickSide::Left));
        assert_eq!(comp.win_x, anchor.0, "Releasing early must snap back onto slime");
        assert_eq!(comp.stuck_pull, 0.0);

        // Pulling past peel threshold (>= 44px) peels pet off the wall!
        comp.dragging = true;
        comp.drag_start_cursor = (100, 400);
        comp.drag_start_win = anchor;
        comp.pointer_motion((155, 400));
        assert_eq!(comp.stuck_wall, None, "Pulling past threshold must peel pet off");
        assert_eq!(comp.stuck_pull, 0.0);
    }

    #[test]
    fn hub_closes_only_on_click_outside_hub_and_pet() {
        let (bus, _rx) = EventBus::new();
        let mut comp = CompanionState::new(bus, AppSettings::default(), AchievementsData::default(), 1.0);
        comp.win_x = 1000;
        comp.win_y = 500;
        comp.hub_open = true;
        comp.hub_rect = Some(UiRect { x: 40.0, y: 20.0, w: 300.0, h: 220.0 });
        comp.hit_zones.push(HitZone {
            rect: UiRect { x: 140.0, y: 248.0, w: 100.0, h: 100.0 },
            action: HitAction::PetBody,
        });

        let check = |comp: &CompanionState, cursor: (i32, i32), clicked: bool, suppressed: bool| {
            comp.should_close_hub_on_click(
                clicked,
                comp.is_cursor_on_companion_body(cursor),
                comp.is_cursor_in_hub_or_bridge(cursor),
                suppressed,
            )
        };

        // Click inside Hub -> stays open
        assert!(!check(&comp, (1150, 620), true, false));
        // Click on PetBody -> stays open
        assert!(!check(&comp, (1180, 790), true, false));
        // Click outside, but still within opening-click suppression window -> stays open
        assert!(!check(&comp, (500, 500), true, true));
        // Click outside Hub and PetBody (including empty space beside pet under Hub) -> closes!
        assert!(check(&comp, (500, 500), true, false));
        assert!(check(&comp, (1060, 790), true, false));
        // No click outside -> stays open
        assert!(!check(&comp, (500, 500), false, false));

        // Dismissing an individual notification removes only that item
        for i in 0..3 {
            comp.notif_history.push_back(NotifHistoryItem {
                app_name: format!("App{i}"),
                primary_id: String::new(),
                title: format!("Title{i}"),
                body: format!("Body{i}"),
                time_str: "12:00".to_string(),
                launch_args: String::new(),
                activation_type: String::new(),
            });
        }
        comp.handle_hit_action(HitAction::HubNotifDismiss(1));
        assert_eq!(comp.notif_history.len(), 2);
        assert_eq!(comp.notif_history[0].app_name, "App0");
        assert_eq!(comp.notif_history[1].app_name, "App2");
        comp.handle_hit_action(HitAction::HubNotifDismiss(99));
        assert_eq!(comp.notif_history.len(), 2);
    }

    #[test]
    fn dropped_skin_is_saved_at_once_and_can_be_undone() {
        let raw = |name: &str| {
            format!(
                r##"{{"id":"drop-test","name":"{name}","colors":{{"body":"#ff0000"}},"sprites":{{"faceBase":{{"keys":{{"b":"body"}},"frames":{{"base":["bb"]}}}}}}}}"##
            )
        };
        let listed = |id: &str| crate::skins::load_all_skins().into_iter().find(|s| s.id == id);
        let _ = storage::delete_custom_skin("drop-test");
        let (bus, rx) = EventBus::new();
        let mut c = CompanionState::new(bus, AppSettings::default(), AchievementsData::default(), 1.0);
        let prev = c.settings.active_skin_id.clone();
        let file = std::env::temp_dir().join("pixel-pal-drop-test.json");
        let drop_skin = |c: &mut CompanionState, name: &str| {
            std::fs::write(&file, raw(name)).unwrap();
            c.on_files_dropped(vec![file.clone()]);
        };

        // Saved, worn and announced to the settings window without any click.
        drop_skin(&mut c, "One");
        assert_eq!(c.settings.active_skin_id, "drop-test");
        assert_eq!(c.compiled_skin.skin.name, "One");
        assert_eq!(listed("drop-test").unwrap().name, "One");
        assert!(rx.try_iter().any(|e| matches!(e, AppEvent::SkinActivated(id) if id == "drop-test")));

        // Undoing a drop that replaced a skin restores the old file.
        drop_skin(&mut c, "Two");
        assert_eq!(listed("drop-test").unwrap().name, "Two");
        c.handle_hit_action(HitAction::BubbleAction(0, "drop_skin_undo".into()));
        assert_eq!(c.compiled_skin.skin.name, "One");

        // Undoing the first drop returns the previous skin and keeps the new one listed.
        c.settings.active_skin_id = prev.clone();
        drop_skin(&mut c, "One");
        c.handle_hit_action(HitAction::BubbleAction(0, "drop_skin_undo".into()));
        assert_eq!(c.settings.active_skin_id, prev);
        assert!(listed("drop-test").is_some());

        let _ = storage::delete_custom_skin("drop-test");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn pet_scales_continuously_below_80_percent() {
        for dpi in [1.0_f32, 1.25_f32] {
            let mut prev_w = i32::MAX;
            let mut prev_h = i32::MAX;
            for scale in [1.2_f64, 1.0, 0.8, 0.65, 0.5] {
                let (bus, _rx) = EventBus::new();
                let mut settings = AppSettings::default();
                settings.scale = scale;
                let comp = CompanionState::new(bus, settings, AchievementsData::default(), dpi);
                let (_, _, l, t, r, b) = comp.pet_screen_bounds();
                let w = r - l;
                let h = b - t;
                assert!(
                    w < prev_w && h < prev_h,
                    "expected pet bounds to shrink at dpi={dpi}, scale={scale}: ({w}x{h}) vs prev ({prev_w}x{prev_h})"
                );
                prev_w = w;
                prev_h = h;
            }
        }
    }

    #[test]
    fn hub_expands_inward_at_both_screen_edges_without_moving_the_pet() {
        #[cfg(windows)]
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let ctx = D2dContext::new().unwrap();
        let area = MonitorRect { x: -1920, y: 0, w: 1920, h: 1040 };
        let wa = MonitorWorkArea { monitor: area, work: area };
        for (wall, dir, dx) in [
            (WallStickSide::Right, HubResizeDir::SW, -150),
            (WallStickSide::Left, HubResizeDir::SE, 150),
        ] {
            let (bus, _rx) = EventBus::new();
            let settings = AppSettings { scale: 1.0, hub_width: Some(280), ..Default::default() };
            let mut c = CompanionState::new(bus, settings, AchievementsData::default(), 1.25);
            c.last_wa = wa;
            c.win_y = c.taskbar_dock_y(wa);
            c.win_x = c.wall_stick_anchor(wa, wall).0;
            let pet = c.pet_screen_bounds();
            c.hub_open = true;
            let mut surf = LayeredSurface::new(&ctx, c.win_w, c.main_surface_height()).unwrap();
            c.render_main(&ctx, &mut surf);
            surf.end_draw_to_dib().unwrap();
            let initial = c.hub_rect.unwrap();
            let grip = c.hit_zones.iter().find(|z| z.action == HitAction::HubResize(dir)).unwrap().rect;
            let start = (c.main_surface_x() + (grip.x + grip.w / 2.) as i32, c.win_y + (grip.y + grip.h / 2.) as i32);
            assert!(c.is_cursor_in_hub_or_bridge(start));
            c.hub_resizing = Some(dir);
            c.hub_resize_start_cursor = start;
            c.hub_resize_start_size = (280, (initial.h / c.dpi_scale).round() as u32);
            assert!(c.pointer_motion((start.0 + dx, start.1)));
            c.render_main(&ctx, &mut surf);
            surf.end_draw_to_dib().unwrap();
            let enlarged = c.hub_rect.unwrap();
            assert_eq!(enlarged.w, initial.w + dx.abs() as f32);
            let left = c.main_surface_x() as f32 + enlarged.x;
            assert!(left >= area.x as f32 && left + enlarged.w <= 0.0);
            assert_eq!(pet, c.pet_screen_bounds());
            assert!(c.is_cursor_on_companion_body((pet.0, pet.1)));
            assert!(c.is_cursor_in_hub_or_bridge((start.0 + dx, start.1)));
            if let Some(dir) = std::env::var_os("PIXEL_PAL_RENDER_DIR") {
                save_pbgra_png(&std::path::PathBuf::from(dir).join(format!("hub-{wall:?}.png")), &surf);
            }
            c.hub_resizing = None;
            c.win_y = c.wall_stick_anchor(wa, WallStickSide::Top).1;
            let mut surf = LayeredSurface::new(&ctx, c.win_w, c.main_surface_height()).unwrap();
            c.render_main(&ctx, &mut surf);
            surf.end_draw_to_dib().unwrap();
            let below = c.hub_rect.unwrap();
            assert_eq!(below.w, enlarged.w);
            assert!(c.win_y as f32 + below.y > c.pet_screen_bounds().5 as f32);
            assert!(below.y + below.h < surf.height as f32);
        }
    }

    #[test]
    fn radial_gaps_keep_the_menu_open_without_activating_buttons() {
        use crate::radial_menu::{RadialMenuState, RadialSide};
        #[cfg(windows)]
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let ctx = D2dContext::new().unwrap();
        let mut surf = LayeredSurface::new(&ctx, 260, 260).unwrap();
        let area = MonitorRect { x: -1920, y: 0, w: 1920, h: 1080 };
        let wa = MonitorWorkArea { monitor: area, work: area };
        let (bus, _rx) = EventBus::new();
        let mut comp = CompanionState::new(bus, AppSettings::default(), AchievementsData::default(), 1.25);
        comp.win_x = -1200;
        comp.win_y = 150;
        let bounds = comp.pet_screen_bounds();
        for side in [RadialSide::Top, RadialSide::Bottom, RadialSide::Left, RadialSide::Right] {
            let mut menu = RadialMenuState { side, side_locked: true, progress: 1.0, ..Default::default() };
            menu.render(&ctx, &mut surf, bounds, wa, 1.25, Lang::Ru, false, false, false, false, false, None).unwrap();
            surf.end_draw_to_dib().unwrap();
            let center = ((bounds.0 - menu.win_x) as f32, (bounds.1 - menu.win_y) as f32);
            let screen = |x: f32, y: f32| (menu.win_x + x.round() as i32, menu.win_y + y.round() as i32);
            for h in &menu.hits {
                for step in 0..=10 {
                    let t = step as f32 / 10.0;
                    let p = screen(center.0 + (h.cx - center.0) * t, center.1 + (h.cy - center.1) * t);
                    assert!(menu.keeps_open(p, bounds, 1.25), "{side:?} gap at {p:?}");
                }
            }
            for pair in menu.hits.windows(2) {
                let gap = screen((pair[0].cx + pair[1].cx) * 0.5, (pair[0].cy + pair[1].cy) * 0.5);
                assert!(menu.keeps_open(gap, bounds, 1.25));
            }
            // The first button is in the nearest column for both side layouts.
            let h = menu.hits[0];
            let gap = ((center.0 + h.cx) * 0.5, (center.1 + h.cy) * 0.5);
            assert_eq!(menu.hit_test(gap.0, gap.1), None);
            let p = screen(gap.0, gap.1);
            comp.set_hovered_pet(true);
            comp.hover_leave_at = Some(Instant::now());
            comp.update_radial_bridge(&menu, p);
            comp.tick(wa, p, 0);
            assert!(!comp.hovered_pet);
            assert!(comp.is_radial_active());
            comp.update_radial_bridge(&menu, (menu.win_x, menu.win_y));
            assert!(!comp.is_radial_active());
            menu.step(false, 0.2);
            comp.update_radial_bridge(&menu, p);
            assert!(!comp.is_radial_active(), "the gap alone must not open a closed menu");
        }
    }

    #[test]
    fn ceiling_bubbles_keep_full_height_and_stack_downwards() {
        #[cfg(windows)]
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let ctx = D2dContext::new().unwrap();
        let area = MonitorRect { x: 0, y: -1440, w: 2560, h: 1440 };
        for (scale, dpi, font) in [(0.5, 1.0, 13), (1.0, 1.25, 13), (1.5, 1.5, 22)] {
            let (bus, _rx) = EventBus::new();
            let settings = AppSettings { scale, bubble_font_size: font, ..Default::default() };
            let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), dpi);
            comp.last_wa = MonitorWorkArea { monitor: area, work: area };
            comp.win_x = 500;
            comp.win_y = area.y + 250;
            comp.clear_bubble();
            comp.show_bubble(BubbleState::personal("Вторая реплика".into()));
            let mut chat = BubbleState::personal("Надеюсь, это не рабочее совещание в пятницу вечером.".into());
            chat.badge = "Чатик".into();
            comp.show_bubble(chat);
            let mut surf = LayeredSurface::new(&ctx, comp.win_w, comp.main_surface_height()).unwrap();
            comp.render_main(&ctx, &mut surf);
            surf.end_draw_to_dib().unwrap();
            let rect = |c: &CompanionState, action| c.hit_zones.iter().find(|z| z.action == action).unwrap().rect;
            let normal = rect(&comp, HitAction::BubbleArea(0));
            comp.stuck_wall = Some(WallStickSide::Top);
            (comp.win_x, comp.win_y) = comp.wall_stick_anchor(comp.last_wa, WallStickSide::Top);
            let feet = comp.pet_screen_bounds().5;
            let mut surf = LayeredSurface::new(&ctx, comp.win_w, comp.main_surface_height()).unwrap();
            comp.render_main(&ctx, &mut surf);
            surf.end_draw_to_dib().unwrap();
            let first = rect(&comp, HitAction::BubbleArea(0));
            let second = rect(&comp, HitAction::BubbleArea(1));
            assert_eq!(first.h, normal.h);
            assert!(comp.win_y as f32 + first.y > feet as f32);
            assert!(second.y > first.y + first.h);
            assert!(second.y + second.h <= surf.height as f32);
            assert!(comp.win_y as f32 + second.y + second.h <= (area.y + area.h) as f32);
            for action in [HitAction::BubbleClose(0), HitAction::BubbleCopy(0)] {
                let button = rect(&comp, action);
                assert!(button.y >= first.y && button.y + button.h <= first.y + first.h);
            }
            if let Some(dir) = std::env::var_os("PIXEL_PAL_RENDER_DIR") {
                save_pbgra_png(&std::path::PathBuf::from(dir).join(format!("ceiling-{dpi}.png")), &surf);
            }
        }
    }

    #[test]
    fn ceiling_mini_player_flips_below_pet_without_overlapping_body() {
        #[cfg(windows)]
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let ctx = D2dContext::new().unwrap();
        let area = MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
        let (bus, _rx) = EventBus::new();
        let mut comp = CompanionState::new(bus, AppSettings::default(), AchievementsData::default(), 1.25);
        comp.last_wa = MonitorWorkArea { monitor: area, work: area };
        comp.clear_bubble();
        comp.activity.has_media_session = true;
        comp.activity.media_artist = "Apocalyptica".into();
        comp.activity.media_title = "Not Strong Enough".into();
        comp.hovered_ui = true;

        // Place pet near the top edge of the monitor.
        (comp.win_x, comp.win_y) = comp.wall_stick_anchor(comp.last_wa, WallStickSide::Top);
        let feet = comp.pet_screen_bounds().5;
        let surf_h = comp.main_surface_height();
        assert!(surf_h > comp.win_h, "ceiling mini-player must extend main surface downwards");
        let mut surf = LayeredSurface::new(&ctx, comp.win_w, surf_h).unwrap();
        comp.render_main(&ctx, &mut surf);
        surf.end_draw_to_dib().unwrap();

        let mp = comp
            .hit_zones
            .iter()
            .find(|z| z.action == HitAction::MiniPlayerArea)
            .expect("mini-player hit zone")
            .rect;
        assert!(
            comp.win_y as f32 + mp.y > feet as f32,
            "mini-player at ceiling must render below pet feet, not over the pet"
        );
        assert!(mp.y + mp.h <= surf.height as f32);
        assert!(comp.overlay_occupies_bottom());
        assert!(!comp.overlay_occupies_top());
    }

    #[test]
    fn verifies_drop_glow_dnd_sleep_and_overlay_screen_clamping() {
        #[cfg(windows)]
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
        let screen_right = comp.main_surface_x() as f32 + hr.x + hr.w;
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
            .as_chunks::<4>().0.iter()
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
        comp.parachute = Parachute::Off; // Exercise the regular bounce path deterministically.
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
            id: 0, is_break: false,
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
            id: 0, is_break: true,
        });
        assert_eq!(comp.bubbles.len(), 2, "Two bubbles must stack");
        comp.render_main(&d2d, &mut surf);
        let area0 = comp.hit_zones.iter().find(|z| z.action == HitAction::BubbleArea(0)).expect("bubble 0 hit").rect;
        let area1 = comp.hit_zones.iter().find(|z| z.action == HitAction::BubbleArea(1)).expect("bubble 1 hit").rect;
        assert!(area1.y + area1.h < area0.y, "Upper stacked bubble must sit cleanly above bottom bubble");

        // Dump stacked bubbles PNG for visual inspection
        let dump_dir = std::env::var_os("PIXEL_PAL_RENDER_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("pixel-pal-render-test"));
        let _ = std::fs::create_dir_all(&dump_dir);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_stacked_bubbles.png"), &surf);

        // 7. Hovering pet activates radial menu, hides transient bubbles, keeps permanent break bubble!
        comp.hovered_pet = true;
        assert!(comp.is_radial_active(), "Hovering pet must activate radial menu");
        comp.hub_open = true;
        comp.hovered_radial = true;
        assert!(!comp.is_radial_active());
        comp.handle_hit_action(HitAction::HubSettings);
        assert!(!comp.hub_open && !comp.is_radial_active());
        comp.radial_suppressed = false;
        comp.hovered_pet = true;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        assert!(comp.hit_zones.iter().any(|z| z.action == HitAction::BubbleArea(0)), "Permanent break bubble stays visible");
        assert!(!comp.hit_zones.iter().any(|z| z.action == HitAction::BubbleArea(1)), "Transient bubble hides behind hover radial");

        // 8. Radial 4-side adaptive placement (Top / Bottom / Left / Right)
        use crate::radial_menu::{RadialAction, RadialMenuState, RadialSide};
        let side_top = RadialMenuState::pick_side((1280, 1250, 1210, 1180, 1350, 1320), wa, 1.25, false, false);
        assert_eq!(side_top, RadialSide::Top, "Taskbar middle pet -> Top");
        let side_top_occ = RadialMenuState::pick_side((1280, 1250, 1210, 1180, 1350, 1320), wa, 1.25, true, false);
        assert!(matches!(side_top_occ, RadialSide::Left | RadialSide::Right), "Taskbar pet with top occupied -> Left/Right");
        let side_bottom = RadialMenuState::pick_side((1280, 70, 1210, 10, 1350, 130), wa, 1.25, false, false);
        assert_eq!(side_bottom, RadialSide::Bottom, "Top-edge pet -> Bottom");
        let side_bottom_occ = RadialMenuState::pick_side((1280, 70, 1210, 10, 1350, 130), wa, 1.25, false, true);
        assert!(matches!(side_bottom_occ, RadialSide::Left | RadialSide::Right), "Top-edge pet with bottom occupied -> Left/Right");
        let side_left = RadialMenuState::pick_side((2510, 700, 2450, 630, 2560, 770), wa, 1.25, false, false);
        assert_eq!(side_left, RadialSide::Left, "Right-edge pet -> Left");
        let side_right = RadialMenuState::pick_side((50, 700, 0, 630, 110, 770), wa, 1.25, false, false);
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
        rad.render(&d2d, &mut rad_surf, bounds, wa, 1.25, Lang::Ru, true, true, false, false, false, None).expect("radial render");
        assert_eq!(rad.hits.len(), 5);
        assert!(rad.hits.iter().any(|b| b.action == RadialAction::Reminder));
        for (i, b) in rad.hits.iter().enumerate() {
            for c in &rad.hits[..i] {
                assert!(
                    (b.cx - c.cx).hypot(b.cy - c.cy) >= b.radius + c.radius,
                    "Overlapping radial buttons"
                );
            }
        }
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
        assert!(comp.rest_timer_seconds(Instant::now()).is_none());
        assert_eq!(comp.active_work_sec, 1800, "Work timer stays paused during away break");

        // 9a2. Once N-sec finishes while user is idle, countdown bubble auto-clears and idle timer runs
        comp.away_started_at = Some(Instant::now() - Duration::from_secs(21));
        comp.on_one_second_tick(5000);
        assert!(comp.away_started_at.is_some(), "Idle after grace keeps away break running");
        assert!(!comp.bubbles.iter().any(|b| b.is_away_countdown()), "Countdown bubble clears once N-sec expires");
        assert_eq!(comp.rest_timer_seconds(Instant::now()), Some(1));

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

        // 10. Visual dumps of Pixel Hub header with live work & rest timers
        comp.win_x = 800;
        comp.win_y = 400;
        comp.bubbles.clear();
        comp.break_reminded = false;
        comp.break_escalated = false;
        comp.away_started_at = None;
        comp.hub_open = true;
        comp.hub_tab = HubTab::Typing;
        comp.achievements.stats.total_active_sec = 50 * 3600;
        comp.achievements.unlocked.push("veteran".to_string());
        comp.active_work_sec = 24 * 60 + 15;
        comp.idle_sec = 0;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_hub_work.png"), &surf);

        comp.idle_sec = 2 * 60 + 35;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_hub_rest.png"), &surf);
        comp.hub_open = false;
        comp.on_one_second_tick(155_000);
        comp.bubbles.clear();
        comp.particles.clear();
        comp.render_main(&d2d, &mut surf);
        surf.end_draw_to_dib().unwrap();
        save_pbgra_png(&dump_dir.join("verify_rest_timer.png"), &surf);

        // 11. Visual dumps of wall-stick slime (left wall, stretched pull, top ceiling)
        comp.sleeping = false;
        comp.hub_open = false;
        comp.idle_sec = 0;
        comp.mood = CompanionMood::Neutral;
        comp.mood_until = None;
        comp.stuck_wall = Some(WallStickSide::Left);
        comp.stuck_pull = 0.0;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_slime_left.png"), &surf);

        comp.stuck_pull = 0.85;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_slime_left_pull.png"), &surf);

        comp.stuck_wall = Some(WallStickSide::Top);
        comp.stuck_pull = 0.0;
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        save_pbgra_png(&dump_dir.join("verify_slime_top.png"), &surf);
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
        let w = rad_surf.width;
        let h = rad_surf.height;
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

impl BubbleState {
    pub fn alarm(&self) -> Option<&str> {
        self.actions
            .first()
            .map(|a| a.id.as_str())
            .filter(|id| id.starts_with("alarm:"))
    }
    pub fn personal(text: String) -> Self {
        Self {
            badge: String::new(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: None,
            actions: vec![],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(Instant::now() + Duration::from_secs(8)),
            id: 0, is_break: false,
        }
    }
}
impl CompanionState {
    fn trim_bubbles(&mut self) {
        if self.bubbles.len() > 4 {
            if let Some(i) = self
                .bubbles
                .iter()
                .rposition(|b| !b.is_persistent_prompt())
            {
                self.bubbles.remove(i);
            }
        }
    }

    pub fn show_smoke_onboarding_bubble(&mut self) {
        let lang = self.lang();
        self.smoke_onboard_active_sec = 0;
        self.bubbles.retain(|b| !b.is_smoke_prompt());
        self.set_mood(CompanionMood::Thinking, 5000);
        self.show_bubble(BubbleState {
            id: 0,
            badge: i18n::tr(lang, "Перекуры", "Smoke Timer").to_string(),
            title: String::new(),
            text: i18n::tr(
                lang,
                "Кстати, ты куришь? Могу как с перерывами выдавать разрешения на перекур в течение дня.",
                "By the way, do you smoke? I can pace and approve your smoke breaks across the day.",
            )
            .to_string(),
            color_swatch: None,
            accent_border: Some(ColorF::rgb(56, 189, 248)),
            actions: vec![
                BubbleActionBtn {
                    id: "smoke:yes".to_string(),
                    label: i18n::tr(lang, "Да", "Yes").to_string(),
                    primary: true,
                },
                BubbleActionBtn {
                    id: "smoke:no".to_string(),
                    label: i18n::tr(lang, "Нет", "No").to_string(),
                    primary: false,
                },
            ],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: None,
            is_break: false,
        });
    }

    pub fn show_smoke_permission_bubble(&mut self) {
        let lang = self.lang();
        let limit = self.settings.smoke_daily_limit.clamp(1, 60);
        let next_num = self.smoke_timer.data.smoked_today.saturating_add(1);
        self.bubbles.retain(|b| !b.is_smoke_prompt());
        self.set_mood(CompanionMood::Happy, 4000);
        self.play_sfx(SoundKind::Reminder);
        let text = i18n::tr(
            lang,
            "Можно на перекур! ({n}/{limit} на сегодня)",
            "Smoke break allowed! ({n}/{limit} today)",
        )
        .replace("{n}", &next_num.to_string())
        .replace("{limit}", &limit.to_string());
        self.show_bubble(BubbleState {
            id: 0,
            badge: i18n::tr(lang, "Перекур", "Smoke Break").to_string(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: Some(ColorF::rgb(251, 191, 36)),
            actions: vec![
                BubbleActionBtn {
                    id: "smoke:done".to_string(),
                    label: i18n::tr(lang, "Покурил", "Smoked").to_string(),
                    primary: true,
                },
                BubbleActionBtn {
                    id: "smoke:delay:15".to_string(),
                    label: i18n::tr(lang, "Потерплю +15м", "Wait +15m").to_string(),
                    primary: false,
                },
                BubbleActionBtn {
                    id: "smoke:skip".to_string(),
                    label: i18n::tr(lang, "Пропустил!", "Skipped!").to_string(),
                    primary: false,
                },
            ],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: None,
            is_break: false,
        });
    }

    pub fn handle_smoke_action(&mut self, b_idx: usize, id: &str) {
        let now = Instant::now();
        let now_dt = chrono::Local::now();
        let lang = self.lang();
        self.clear_bubble_at(b_idx);

        if id == "smoke:no" {
            self.settings.smoke_prompt_answered = true;
            self.settings.smoke_timer_enabled = false;
            let _ = storage::save_settings_file(&self.settings);
            self.bus.send(AppEvent::SmokeStateChanged);
            self.set_mood(CompanionMood::Happy, 4000);
            self.show_bubble(BubbleState {
                id: 0,
                badge: i18n::tr(lang, "Перекуры", "Smoke Timer").to_string(),
                title: String::new(),
                text: i18n::tr(
                    lang,
                    "Отлично, лёгкие скажут спасибо!",
                    "Awesome, your lungs thank you!",
                )
                .to_string(),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(74, 222, 128)),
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

        if id == "smoke:yes" {
            self.settings.smoke_prompt_answered = true;
            let _ = storage::save_settings_file(&self.settings);
            self.bus.send(AppEvent::SmokeStateChanged);
            self.set_mood(CompanionMood::Thinking, 4000);
            self.show_bubble(BubbleState {
                id: 0,
                badge: i18n::tr(lang, "Лимит перекуров", "Daily Smoke Limit").to_string(),
                title: String::new(),
                text: i18n::tr(
                    lang,
                    "Сколько максимум раз за день разрешать покурить?",
                    "How many smoke breaks per day max?",
                )
                .to_string(),
                color_swatch: None,
                accent_border: Some(ColorF::rgb(56, 189, 248)),
                actions: vec![
                    BubbleActionBtn {
                        id: "smoke:set:5".to_string(),
                        label: "5".to_string(),
                        primary: false,
                    },
                    BubbleActionBtn {
                        id: "smoke:set:10".to_string(),
                        label: "10".to_string(),
                        primary: true,
                    },
                    BubbleActionBtn {
                        id: "smoke:set:15".to_string(),
                        label: "15".to_string(),
                        primary: false,
                    },
                    BubbleActionBtn {
                        id: "smoke:custom".to_string(),
                        label: i18n::tr(lang, "Настроить…", "Custom…").to_string(),
                        primary: false,
                    },
                ],
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: None,
                is_break: false,
            });
            return;
        }

        if let Some(num_str) = id.strip_prefix("smoke:set:") {
            let limit = num_str.parse::<u32>().unwrap_or(10).clamp(1, 60);
            self.settings.smoke_prompt_answered = true;
            self.settings.smoke_timer_enabled = true;
            self.settings.smoke_daily_limit = limit;
            let _ = storage::save_settings_file(&self.settings);
            self.smoke_timer.recalculate_for_settings(
                now_dt,
                true,
                limit,
                self.settings.smoke_wake_hour,
                self.settings.smoke_sleep_hour,
            );
            self.bus.send(AppEvent::SmokeStateChanged);
            let next_str = self
                .smoke_timer
                .data
                .next_due_ts
                .map(crate::smoke_timer::format_time_hhmm)
                .unwrap_or_else(|| "--:--".to_string());
            let text = i18n::tr(
                lang,
                "Договорились: лимит {limit}/день. Первый перекур примерно в {next}.",
                "Deal: {limit}/day max. Next smoke break around {next}.",
            )
            .replace("{limit}", &limit.to_string())
            .replace("{next}", &next_str);
            self.set_mood(CompanionMood::Happy, 4000);
            self.show_bubble(BubbleState {
                id: 0,
                badge: i18n::tr(lang, "Перекуры", "Smoke Timer").to_string(),
                title: String::new(),
                text,
                color_swatch: None,
                accent_border: Some(ColorF::rgb(56, 189, 248)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: Some("breaks".to_string()),
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(6)),
                is_break: false,
            });
            return;
        }

        if id == "smoke:custom" {
            self.settings.smoke_prompt_answered = true;
            let _ = storage::save_settings_file(&self.settings);
            self.bus.send(AppEvent::SmokeStateChanged);
            self.bus.send(AppEvent::OpenSettings(Some("breaks".to_string())));
            return;
        }

        if id == "smoke:done" {
            let limit = self.settings.smoke_daily_limit.clamp(1, 60);
            let snap = self.smoke_timer.record_smoked(
                now_dt,
                limit,
                self.settings.smoke_wake_hour,
                self.settings.smoke_sleep_hour,
            );
            self.smoke_break_until = Some(now + Duration::from_secs(20));
            self.bus.send(AppEvent::SmokeStateChanged);
            self.set_mood(CompanionMood::Neutral, 4000);
            let text = if let Some(ts) = snap.next_due_ts {
                let hhmm = crate::smoke_timer::format_time_hhmm(ts);
                i18n::tr(
                    lang,
                    "Записал ({n}/{limit}). Следующий перекур примерно в {hhmm}.",
                    "Logged ({n}/{limit}). Next smoke break around {hhmm}.",
                )
                .replace("{n}", &snap.smoked_today.to_string())
                .replace("{limit}", &limit.to_string())
                .replace("{hhmm}", &hhmm)
            } else {
                i18n::tr(
                    lang,
                    "Записал ({n}/{limit}). Лимит на сегодня исчерпан — держись до завтра!",
                    "Logged ({n}/{limit}). Daily limit reached — stay strong until tomorrow!",
                )
                .replace("{n}", &snap.smoked_today.to_string())
                .replace("{limit}", &limit.to_string())
            };
            self.show_bubble(BubbleState {
                id: 0,
                badge: i18n::tr(lang, "Перекур", "Smoke Break").to_string(),
                title: String::new(),
                text,
                color_swatch: None,
                accent_border: Some(ColorF::rgb(56, 189, 248)),
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(6)),
                is_break: false,
            });
            return;
        }

        if let Some(mins_str) = id.strip_prefix("smoke:delay:") {
            let mins = mins_str.parse::<u32>().unwrap_or(15).clamp(1, 180);
            let snap = self.smoke_timer.delay_minutes(
                now_dt,
                mins,
                self.settings.smoke_daily_limit,
                self.settings.smoke_wake_hour,
                self.settings.smoke_sleep_hour,
            );
            self.bus.send(AppEvent::SmokeStateChanged);
            let hhmm = snap
                .next_due_ts
                .map(crate::smoke_timer::format_time_hhmm)
                .unwrap_or_else(|| "--:--".to_string());
            self.set_mood(CompanionMood::Happy, 3500);
            let text = i18n::tr(
                lang,
                "Отличная выдержка! Отложил перекур на +{mins} мин (до {hhmm}).",
                "Great willpower! Postponed smoke break by +{mins}m (until {hhmm}).",
            )
            .replace("{mins}", &mins.to_string())
            .replace("{hhmm}", &hhmm);
            self.show_bubble(BubbleState {
                id: 0,
                badge: i18n::tr(lang, "Выдержка!", "Willpower!").to_string(),
                title: String::new(),
                text,
                color_swatch: None,
                accent_border: Some(ColorF::rgb(74, 222, 128)),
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

        if id == "smoke:skip" {
            let limit = self.settings.smoke_daily_limit.clamp(1, 60);
            let snap = self.smoke_timer.record_skipped(
                now_dt,
                limit,
                self.settings.smoke_wake_hour,
                self.settings.smoke_sleep_hour,
            );
            self.bus.send(AppEvent::SmokeStateChanged);
            self.set_mood(CompanionMood::Excited, 4500);
            self.trigger_hop(110.0, 1);
            self.spawn_particle("✨", ColorF::rgb(74, 222, 128));
            self.spawn_particle("★", ColorF::rgb(251, 191, 36));
            let text = i18n::tr(
                lang,
                "Красава! Минус одна сигарета (сэкономлено всего: {total})!",
                "Awesome! One less cigarette (total skipped: {total})!",
            )
            .replace("{total}", &snap.total_skipped.to_string());
            self.show_bubble(BubbleState {
                id: 0,
                badge: i18n::tr(lang, "Победа!", "Nice!").to_string(),
                title: String::new(),
                text,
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
    }

    pub fn log_smoke_off_schedule(&mut self) {
        let now = Instant::now();
        let now_dt = chrono::Local::now();
        let lang = self.lang();
        let limit = self.settings.smoke_daily_limit.clamp(1, 60);
        self.bubbles.retain(|b| !b.is_smoke_prompt());
        let snap = self.smoke_timer.record_smoked(
            now_dt,
            limit,
            self.settings.smoke_wake_hour,
            self.settings.smoke_sleep_hour,
        );
        self.smoke_break_until = Some(now + Duration::from_secs(20));
        self.bus.send(AppEvent::SmokeStateChanged);

        let (mood, border, text) = if snap.smoked_today >= limit {
            (
                CompanionMood::Sad,
                ColorF::rgb(248, 113, 113),
                i18n::tr(
                    lang,
                    "Записал вне графика ({n}/{limit}). Дневной лимит уже достигнут — побереги себя до завтра!",
                    "Logged off-schedule ({n}/{limit}). Daily limit reached — take care of yourself until tomorrow!",
                )
                .replace("{n}", &snap.smoked_today.to_string())
                .replace("{limit}", &limit.to_string()),
            )
        } else {
            let hhmm = snap
                .next_due_ts
                .map(crate::smoke_timer::format_time_hhmm)
                .unwrap_or_else(|| "--:--".to_string());
            (
                CompanionMood::Neutral,
                ColorF::rgb(251, 191, 36),
                i18n::tr(
                    lang,
                    "Записал ({n}/{limit}). Следующий перекур по графику — в {hhmm}.",
                    "Logged ({n}/{limit}). Next scheduled break at {hhmm}.",
                )
                .replace("{n}", &snap.smoked_today.to_string())
                .replace("{limit}", &limit.to_string())
                .replace("{hhmm}", &hhmm),
            )
        };
        self.set_mood(mood, 4500);
        self.show_bubble(BubbleState {
            id: 0,
            badge: i18n::tr(lang, "Вне графика", "Off-Schedule").to_string(),
            title: String::new(),
            text,
            color_swatch: None,
            accent_border: Some(border),
            actions: Vec::new(),
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(7)),
            is_break: false,
        });
    }

    pub fn build_daily_wrapped_input(&self) -> DailyWrappedInput {
        let lang = self.lang();
        let today = &self.daily_stats.data.today;
        let date_label = crate::daily_stats::format_day_label(&today.date, lang.as_str());
        let top_act = if self.achievements.today.vibe_sec >= 600 {
            "vibecoding".to_string()
        } else if self.achievements.today.music_sec >= 600 {
            "music".to_string()
        } else if !self.activity.activity.is_empty() && self.activity.activity != "idle" {
            self.activity.activity.clone()
        } else {
            "coding".to_string()
        };
        let today_key = crate::smoke_timer::active_date_key(chrono::Local::now());
        let smoke_stale = !self.smoke_timer.data.day.is_empty()
            && self.smoke_timer.data.day < today_key;
        let (smoke_smoked, smoke_skipped) = if smoke_stale {
            (0, 0)
        } else {
            (
                self.smoke_timer.data.smoked_today,
                self.smoke_timer.data.skipped_today,
            )
        };
        DailyWrappedInput {
            lang,
            date_label,
            skin_name: self.compiled_skin.skin.name.clone(),
            work_sec: today.work_sec,
            rest_sec: today.rest_sec,
            breaks: today.breaks,
            top_activity: top_act,
            peak_cpm: today.best_cpm,
            avg_cpm: avg_cpm(today),
            night_work_sec: self.achievements.today.night_work_sec,
            smoke_enabled: self.settings.smoke_timer_enabled,
            smoke_smoked,
            smoke_limit: self.settings.smoke_daily_limit,
            smoke_skipped,
        }
    }

    pub fn copy_daily_wrapped_card(&mut self) {
        let now = Instant::now();
        let lang = self.lang();
        self.smoke_timer.roll_day_if_needed(
            chrono::Local::now(),
            self.settings.smoke_timer_enabled,
            self.settings.smoke_daily_limit,
            self.settings.smoke_wake_hour,
            self.settings.smoke_sleep_hour,
        );
        let input = self.build_daily_wrapped_input();
        let equipped = EquippedSlots::from_map(&self.achievements.equipped);
        let (bgra, w, h) = viral_cards::render_daily_wrapped_bgra(&self.compiled_skin, &equipped, &input);
        let ok = viral_cards::copy_bgra_card_to_clipboard(&bgra, w as u32, h as u32).is_ok();
        self.set_mood(if ok { CompanionMood::Excited } else { CompanionMood::Sad }, 3500);
        if ok {
            self.spawn_particle("📋", ColorF::rgb(56, 189, 248));
            self.spawn_particle("✨", ColorF::rgb(251, 191, 36));
        }
        self.show_bubble(BubbleState {
            id: 0,
            badge: i18n::tr(lang, "Чек дня", "Pixel Wrapped").to_string(),
            title: String::new(),
            text: if ok {
                i18n::tr(
                    lang,
                    "Чек дня скопирован в буфер — вставляй в чат или соцсети!",
                    "Daily card copied to clipboard — paste it anywhere!",
                )
            } else {
                i18n::tr(
                    lang,
                    "Не удалось скопировать чек дня в буфер.",
                    "Could not copy daily card to clipboard.",
                )
            }
            .to_string(),
            color_swatch: None,
            accent_border: Some(if ok {
                ColorF::rgb(74, 222, 128)
            } else {
                ColorF::rgb(248, 113, 113)
            }),
            actions: Vec::new(),
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: Some(now + Duration::from_secs(5)),
            is_break: false,
        });
    }
    pub fn found_cursor(&mut self, p: (i32, i32)) {
        if self.settings.dnd || !self.settings.finder.reaction {
            return;
        }
        let now = Instant::now();
        self.torch = Some((
            now + Duration::from_secs_f32(self.settings.finder.seconds.clamp(0.6, 4.)),
            p.0 < self.win_x + self.win_w / 2,
        ));
        self.needs_redraw = true;
        if self.settings.finder.speech
            && self.bubbles.is_empty()
            && !self.is_menu_open()
            && !self.activity.is_in_call
            && self.last_find.is_none_or(|t| t.elapsed().as_secs() >= 900)
        {
            self.last_find = Some(now);
            self.show_bubble(BubbleState::personal(
                i18n::pick_lang(
                    self.lang(),
                    &["Вот он!", "Нашёл!", "Да здесь же он!", "Куда ты его опять дел?"],
                    &[
                        "There it is!",
                        "Found it!",
                        "Right here!",
                        "Where did it go this time?",
                    ],
                )
                .into(),
            ))
        }
    }
    fn personal_tick(&mut self, active: bool) {
        use crate::{memory::STORE, reminders::QUEUE};
        let l = self.lang();
        let t = chrono::Local::now();
        let quiet = self.settings.dnd
            || self.activity.is_in_call
            || self.activity.activity == "gaming"
            || self.fullscreen
            || (self.is_desktop_hidden()
                && self
                    .remote_handle
                    .as_ref()
                    .is_none_or(|r| !r.is_connected()));
        let due = QUEUE.with_borrow(|q| q.next(t.timestamp()).cloned());
        let id = due.as_ref().map(|r| r.action(0));
        let prev = self.bubbles.len();
        self.bubbles
            .retain(|b| b.alarm().is_none() || (!quiet && b.alarm() == id.as_deref()));
        if prev != self.bubbles.len() {
            self.hud_needs_redraw = true;
            self.needs_redraw = true
        }
        if !quiet && !self.is_menu_open() && !self.bubbles.iter().any(|b| b.alarm().is_some()) {
            if let Some(r) = due {
                let mut b = BubbleState::personal(r.text.clone());
                b.expires_at = None;
                b.badge = i18n::tr(l, "Ты просил напомнить", "Reminder").into();
                b.actions = [
                    (0, i18n::tr(l, "Готово", "Done")),
                    (5, i18n::tr(l, "+5 мин", "+5 min")),
                    (15, i18n::tr(l, "+15 мин", "+15 min")),
                ]
                .map(|(m, label)| BubbleActionBtn {
                    id: r.action(m),
                    label: label.into(),
                    primary: m == 0,
                })
                .to_vec();
                self.show_bubble(b);
                self.play_sfx(SoundKind::Reminder);
            }
        }
        let blocked = quiet
            || !active
            || self.is_menu_open()
            || self.has_bubbles()
            || self.is_radial_active()
            || self.strike_until.is_some()
            || self.sleeping;
        if !blocked && self.settings.memory.consent.is_none() {
            // Persist that the opt-in invitation was displayed. Consent still requires the switch.
            self.settings.memory.consent = Some(false);

            let mut b = BubbleState::personal(i18n::tr(
                l,
                "Запоминать распорядок, программы и музыку на этом ПК? Сбор выключен. Нажми, чтобы настроить.",
                "Remember routines, apps and music on this PC? Collection is off. Click to configure.",
            ).into());
            b.click_open_settings_tab = Some("memory".into());
            b.expires_at = Some(Instant::now() + Duration::from_secs(25));
            self.show_bubble(b);
        }
        let line = STORE.with_borrow_mut(|m| {
            m.observe(&self.settings.memory, &self.activity, active, t);
            if blocked && !quiet {
                None
            } else {
                m.line(&self.settings.memory, l, quiet, self.mood as usize, t)
            }
        });
        if let Some(text) = line {
            self.last_easter_egg = Instant::now();
            self.greeted = true;
            let mut b = BubbleState::personal(text);
            b.click_open_settings_tab = Some("memory".into());
            self.show_bubble(b);
        }
        if !self.greeted && !blocked && !self.has_bubbles() {
            self.trigger_startup_greeting()
        }
    }
    fn alarm_action(&mut self, i: usize, id: &str) {
        use crate::reminders::{update, QUEUE};
        let Some(v) = self.bubbles.get(i).and_then(|b| b.alarm()) else {
            return;
        };
        if v.rsplit_once(':').map(|x| x.0) != id.rsplit_once(':').map(|x| x.0) {
            return;
        }
        let t = chrono::Local::now().timestamp();
        let valid_action = QUEUE.with_borrow(|q| {
            q.next(t)
                .is_some_and(|r| [0, 5, 15, 255].iter().any(|m| r.action(*m) == id))
        });
        if !valid_action {
            return;
        }
        if update(|q| {
            q.apply(id, t);
        }) {
            self.clear_bubble_at(i)
        }
    }
}

#[test]
fn reminder_delivery_and_remote_actions() {
    use crate::reminders::{Queue, QUEUE};
    let (bus, _rx) = EventBus::new();
    let mut s = AppSettings::default();
    s.sound_enabled = false;
    s.dnd = true;
    let mut c = CompanionState::new(bus, s, AchievementsData::default(), 1.);
    QUEUE.with_borrow_mut(|q| {
        *q = Queue::default();
        q.put(None, "Tea".into(), 1, 0);
        q.put(None, "Walk".into(), 2, 0)
    });
    c.personal_tick(true);
    assert!(c.bubbles.is_empty());
    c.settings.dnd = false;
    c.activity.is_in_call = true;
    c.personal_tick(true);
    assert!(c.bubbles.is_empty());
    c.activity.is_in_call = false;
    c.activity.activity = "gaming".into();
    c.personal_tick(true);
    assert!(c.bubbles.is_empty());
    c.activity.activity.clear();
    c.fullscreen = true;
    c.personal_tick(true);
    assert!(c.bubbles.is_empty());
    c.fullscreen = false;
    c.strike_until = Some(Instant::now() + Duration::from_secs(8));
    c.personal_tick(true);
    assert_eq!(c.bubbles[0].text, "Tea");
    if let Ok(dir) = std::env::var("PIXEL_PAL_UI_AUDIT_DIR") {
        let path = std::path::Path::new(&dir);
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("alarm.json"), c.build_remote_state_json()).unwrap();
        c.render_skin_stage();
        std::fs::write(path.join("alarm.rgba"), c.skin_stage.to_rgba_scaled(180, 158)).unwrap();
    }
    let id = c.bubbles[0].actions[1].id.clone();
    c.strike_until = None;
    for _ in 0..6 {
        c.show_bubble(BubbleState::personal("extra".into()))
    }
    assert_eq!(c.bubbles.len(), 4);
    assert_eq!(c.bubbles[0].text, "Tea");
    c.handle_hit_action(HitAction::BubbleAction(0, id.clone()));
    c.personal_tick(true);
    assert_eq!(c.bubbles[0].text, "Walk");
    c.handle_hit_action(HitAction::BubbleAction(0, id));
    assert_eq!(c.bubbles[0].text, "Walk");
    c.handle_hit_action(HitAction::BubbleClose(0));
    assert!(QUEUE.with_borrow(|q| q.items[1].missed));
    crate::reminders::update(|q| *q = Default::default());
}

#[test]
fn achievement_bubbles_dnd_deferral_and_best_friend_tricks_vs_punishment() {
    let (bus, _rx) = EventBus::new();
    let mut s = AppSettings::default();
    s.sound_enabled = false;
    s.dnd = true;
    s.radial_hover_delay_ms = 300;
    let mut ach = AchievementsData::default();
    ach.schema_version = achievements::CURRENT_SCHEMA_VERSION;
    let mut c = CompanionState::new(bus, s, ach, 1.0);

    // 1. Hover delay prevents accidental radial menu trigger before delay expires
    c.set_hovered_pet(true);
    assert!(!c.is_radial_active(), "radial menu must wait for radial_hover_delay_ms");
    c.hover_pet_since = Some(Instant::now() - Duration::from_millis(350));
    assert!(c.is_radial_active(), "radial menu must activate once hover delay passes");
    c.set_hovered_pet(false);

    // 2. Achievement unlock during DND queues without showing bubble until DND turns off
    let notices = achievements::record_dizzy(&mut c.achievements);
    c.handle_achievement_unlocks(notices);
    assert!(c.bubbles.is_empty(), "achievement bubble must wait while DND is on");
    assert_eq!(c.pending_achievement_notices.len(), 1);

    // Turn off DND -> single unlock bubble appears with Equip + Later buttons!
    c.settings.dnd = false;
    c.apply_dnd_transition(true);
    assert_eq!(c.bubbles.len(), 1);
    assert!(c.bubbles[0].actions.iter().any(|a| a.id == "ach_equip:lifebuoy"));
    assert!(c.bubbles[0].actions.iter().any(|a| a.id == "ach_later"));

    // Clicking "Equip" equips lifebuoy in Hand slot immediately
    c.handle_hit_action(HitAction::BubbleAction(0, "ach_equip:lifebuoy".to_string()));
    assert_eq!(
        achievements::equipped_in(&c.achievements, achievements::EquipSlot::Hand),
        Some("lifebuoy")
    );

    // 3. Multiple unlocks at once produce a single combined bubble linking to achievements tab
    c.handle_achievement_unlocks(vec![
        UnlockNotice::Secret { secret_id: "asked_for_it", item_id: "eyepatch" },
        UnlockNotice::Secret { secret_id: "ricochet", item_id: "bandage" },
    ]);
    assert_eq!(c.bubbles.len(), 1);
    assert_eq!(c.bubbles[0].click_open_settings_tab.as_deref(), Some("achievements"));
    assert!(c.bubbles[0].actions.is_empty());

    // 4. BestFriend rank (80+ pts): ordinary click runs a trick, rapid 8 clicks still trigger punishment!
    for b in achievements::BRANCHES {
        c.achievements.levels.insert(b.id.to_string(), 3); // 60 pts
    }
    for sec in achievements::SECRETS {
        c.achievements.secrets.push(sec.id.to_string()); // +24 = 84 pts -> BestFriend
    }
    assert_eq!(achievements::friendship_rank(&c.achievements), FriendshipRank::BestFriend);

    let wa = MonitorWorkArea::default();
    c.last_punish_idx = 3; // BSOD (no cursor thread)
    c.on_pet_poke(wa);
    assert!(c.active_trick.is_some(), "single click at BestFriend must perform a trick");
    // Rapidly poke 7 more times (total 8 in 8s) -> punishment triggers!
    for _ in 0..7 {
        c.on_pet_poke(wa);
    }
    assert!(c.active_trick.is_none(), "punishment must cancel active trick");
    assert!(c.glitch_until.is_some(), "8 rapid pokes must still trigger punishment");
}

#[test]
fn hub_stats_tab_does_not_panic_at_small_scale_top_edge_hidpi() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let d2d = D2dContext::new().expect("D2dContext::new");
    for &dpi in &[1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        for &scale in &[0.5_f64, 0.8] {
            let (bus, _rx) = EventBus::new();
            let mut settings = AppSettings::default();
            settings.scale = scale;
            settings.bubble_font_size = 13;
            let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), dpi);
            comp.last_wa = MonitorWorkArea {
                monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
                work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1032 },
            };
            comp.win_x = 1409;
            comp.win_y = -225;
            for i in 0..13 {
                comp.notif_history.push_back(NotifHistoryItem {
                    primary_id: i.to_string(),
                    app_name: "App".into(),
                    title: format!("Title {i}"),
                    body: "Body".into(),
                    time_str: "12:00".into(),
                    launch_args: String::new(),
                    activation_type: String::new(),
                });
            }
            for i in 0..16 {
                comp.clip_history.push_text(format!("Clip {i}"), "12:00".into());
            }
            comp.daily_stats.data.today.work_sec = 17000;
            comp.daily_stats.data.today.rest_sec = 11316;
            comp.daily_stats.data.today.breaks = 4;
            comp.hub_open = true;
            comp.hub_tab = HubTab::Stats;
            let mut surf = LayeredSurface::new(&d2d, comp.win_w, comp.win_h).expect("LayeredSurface");
            comp.render_main(&d2d, &mut surf);
            let _ = surf.end_draw_to_dib();

            let hr = comp.hub_rect.expect("hub_rect must be set");
            assert!(
                hr.w >= 236.0 * dpi && hr.h >= 180.0 * dpi,
                "Hub shrank too much at scale={scale} dpi={dpi}: {}x{}",
                hr.w,
                hr.h
            );
            let settings_btn = comp
                .hit_zones
                .iter()
                .find(|z| matches!(z.action, HitAction::HubSettings))
                .expect("HubSettings button must exist");
            for z in comp.hit_zones.iter().filter(|z| matches!(z.action, HitAction::HubTab(_))) {
                assert!(
                    z.rect.y + z.rect.h <= settings_btn.rect.y,
                    "Hub tab overflowed into footer at scale={scale} dpi={dpi}: tab bottom={} footer top={}",
                    z.rect.y + z.rect.h,
                    settings_btn.rect.y
                );
                assert!(
                    z.rect.y + z.rect.h <= hr.y + hr.h,
                    "Hub tab overflowed outside Hub card at scale={scale} dpi={dpi}"
                );
            }
        }
    }

    // At normal screen position, Pixel Hub and speech bubble dimensions must be identical for scale=0.5 and scale=1.0
    let measure_hub = |scale: f64| -> (f32, f32) {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.scale = scale;
        settings.bubble_font_size = 13;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.5);
        comp.last_wa = MonitorWorkArea {
            monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
            work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1032 },
        };
        comp.win_x = 500;
        comp.win_y = 300;
        comp.hub_open = true;
        comp.hub_tab = HubTab::Stats;
        let mut surf = LayeredSurface::new(&d2d, comp.win_w, comp.win_h).expect("LayeredSurface");
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        let hr = comp.hub_rect.expect("hub_rect");
        (hr.w, hr.h)
    };
    assert_eq!(measure_hub(0.5), measure_hub(1.0), "Hub size must not shrink when pet scale is 0.5");

    // Speech bubble width must stay independent of pet scale (0.5 vs 1.0)
    let measure_bubble_w = |scale: f64| -> f32 {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.scale = scale;
        settings.bubble_font_size = 13;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.5);
        comp.last_wa = MonitorWorkArea {
            monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
            work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1032 },
        };
        comp.win_x = 500;
        comp.win_y = 300;
        comp.show_bubble(BubbleState::personal("Проверка размера бабла при маленьком питомце!".into()));
        let mut surf = LayeredSurface::new(&d2d, comp.win_w, comp.win_h).expect("LayeredSurface");
        comp.render_main(&d2d, &mut surf);
        let _ = surf.end_draw_to_dib();
        comp.hit_zones
            .iter()
            .find(|z| matches!(z.action, HitAction::BubbleArea(0) | HitAction::BubbleBodyClick(0)))
            .expect("bubble hit zone must exist")
            .rect
            .w
    };
    let bw_small = measure_bubble_w(0.5);
    let bw_normal = measure_bubble_w(1.0);
    assert_eq!(bw_small, bw_normal, "bubble width must not shrink when pet scale is 0.5");
}

#[test]
fn calls_silence_spontaneous_speech_until_hangup() {
    let (bus, _rx) = EventBus::new();
    let settings = AppSettings { notifications_enabled: true, sound_enabled: false, ..Default::default() };
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 };
    let wa = MonitorWorkArea { monitor: area, work: area };
    let spike = || AppEvent::AudioBeat(crate::audio_beat::AudioBeatPayload {
        bands: [0.8; 5], level: 0.9, bass: 0.0, beat: false, spike: true,
    });
    comp.clear_bubble();
    comp.handle_event(spike(), wa);
    assert_eq!(comp.bubbles.len(), 1);
    let mut activity = comp.activity.clone();
    activity.is_in_call = true;
    comp.handle_event(AppEvent::ActivityChanged(activity.clone()), wa);
    assert!(comp.bubbles.is_empty(), "joining a call should stop ongoing chatter");
    comp.handle_event(spike(), wa);
    comp.handle_event(AppEvent::SystemEvent(SystemEventPayload {
        kind: "audio_device_in".into(), detail: String::new(),
    }), wa);
    comp.handle_event(AppEvent::TriggerTestNotification, wa);
    assert!(comp.bubbles.is_empty());
    assert!(comp.talk_until.is_none());
    assert_eq!(comp.notif_history.len(), 1);
    activity.is_in_call = false;
    comp.handle_event(AppEvent::ActivityChanged(activity), wa);
    comp.clear_bubble();
    comp.handle_event(spike(), wa);
    assert_eq!(comp.bubbles.len(), 1);
}

#[test]
fn hub_open_suppresses_spontaneous_speech_and_stays_open() {
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.notifications_enabled = true;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    let wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1032 },
    };
    comp.hub_open = true;
    // A freshly booted Windows machine may have less than an hour of uptime.
    let now = Instant::now();
    comp.last_easter_egg = now.checked_sub(Duration::from_secs(3600)).unwrap_or(now);
    comp.last_activity_remark = now.checked_sub(Duration::from_secs(600)).unwrap_or(now);

    comp.handle_event(
        AppEvent::AudioBeat(crate::audio_beat::AudioBeatPayload {
            bands: [0.0; 5],
            level: 0.9,
            bass: 0.0,
            beat: false,
            spike: true,
        }),
        wa,
    );
    comp.handle_event(
        AppEvent::ClipboardReaction(crate::watcher::ClipboardReactionPayload {
            kind: "color".into(),
            display: "#50a8eb".into(),
            raw: "#50a8eb".into(),
            hex_color: Some("#50a8eb".into()),
            detail: None,
        }),
        wa,
    );
    comp.handle_event(
        AppEvent::SystemEvent(crate::watcher::SystemEventPayload {
            kind: "battery_plugged".into(),
            detail: String::new(),
        }),
        wa,
    );
    comp.handle_event(
        AppEvent::WinNotification(WinNotification {
            id: 1,
            app_name: "Chrome".into(),
            primary_id: "Chrome".into(),
            title: "Site".into(),
            body: "Hello".into(),
            launch_args: "0|0|Default|Chrome|0|https://example.com/|id".into(),
            activation_type: String::new(),
        }),
        wa,
    );
    comp.on_one_second_tick(0);

    assert!(comp.hub_open, "Hub menu must remain open on spontaneous events");
    assert!(comp.bubbles.is_empty(), "No speech bubbles should open while Hub is open");
    assert_eq!(comp.notif_history.len(), 1, "Notifications must still be logged into Hub history");
}

#[test]
fn watcher_done_notifies_only_for_downloads_not_processes() {
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    let wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1032 },
    };

    comp.handle_event(
        AppEvent::WatcherDone(crate::watcher::WatcherDonePayload {
            kind: "process".into(),
            name: "FFmpeg".into(),
        }),
        wa,
    );
    assert!(
        comp.bubbles.is_empty(),
        "Process completion must not pop up a Watcher bubble"
    );

    comp.handle_event(
        AppEvent::WatcherDone(crate::watcher::WatcherDonePayload {
            kind: "download".into(),
            name: "archive.zip".into(),
        }),
        wa,
    );
    assert_eq!(comp.bubbles.len(), 1, "Download completion must still show a bubble");
    assert!(comp.bubbles[0].text.contains("archive.zip"));
}

#[test]
fn mini_player_hides_when_radial_is_active_and_bubble_pause_uses_unique_id() {
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.radial_hover_delay_ms = 250;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    comp.activity.has_media_session = true;
    comp.bubbles.clear();

    // Immediately after hovering pet (before radial delay): mini-player is visible
    comp.set_hovered_pet(true);
    assert!(!comp.is_radial_active());
    assert!(comp.is_mini_player_visible());

    // Once radial becomes active (hovered_radial, radial_bridge, or delay elapsed): mini-player STAYS visible!
    comp.hovered_radial = true;
    assert!(comp.is_radial_active());
    assert!(comp.is_mini_player_visible());
    comp.hovered_radial = false;
    comp.radial_bridge = true;
    assert!(comp.is_radial_active());
    assert!(comp.is_mini_player_visible());
    comp.set_hovered_pet(false);
    // Moving mouse across radial bridge / radial buttons still keeps mini-player alive
    assert!(comp.is_mini_player_visible());
    comp.radial_bridge = false;
    assert!(!comp.is_mini_player_visible());

    // Bubble hover-pause uses unique bubble.id instead of Vec index
    let mut b1 = BubbleState::personal("First".into());
    b1.expires_at = Some(Instant::now() + Duration::from_secs(2));
    let mut b2 = BubbleState::personal("Second".into());
    b2.expires_at = Some(Instant::now() + Duration::from_secs(10));
    comp.show_bubble(b1);
    comp.show_bubble(b2);
    let id_first = comp.bubbles[1].id;
    let id_second = comp.bubbles[0].id;
    assert_ne!(id_first, id_second);

    comp.set_bubble_hovered(true);
    // Remove bubble at index 0 while hovered (shifting indices!)
    comp.clear_bubble_at(0);
    assert_eq!(comp.bubbles.len(), 1);
    assert_eq!(comp.bubbles[0].id, id_first);
    comp.set_bubble_hovered(false);
    assert!(comp.bubbles[0].expires_at.is_some(), "surviving bubble must still resume expiry by id");
}

#[test]
fn mini_player_and_radial_menu_coexist_with_zero_overlap_on_taskbar_bottom_right() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.dock_to_taskbar = true;
    settings.mini_player_enabled = true;
    settings.radial_hover_delay_ms = 0;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);

    let wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
    };
    comp.last_wa = wa;
    let (_, max_x, _, max_y) = comp.drag_bounds(wa);
    comp.win_x = max_x;
    comp.win_y = max_y;
    comp.bubbles.clear();
    comp.activity.has_media_session = true;
    comp.activity.media_title = "Pixel Beats".to_string();
    comp.activity.media_artist = "Chiptune".to_string();
    comp.activity.media_playing = true;
    comp.set_hovered_pet(true);

    assert!(comp.is_mini_player_visible());
    assert!(comp.is_radial_active());

    let mut main_surf = LayeredSurface::new(&ctx, comp.win_w, comp.main_surface_height()).unwrap();
    comp.render_main(&ctx, &mut main_surf);
    let _ = main_surf.end_draw_to_dib();

    let mp_hz = comp
        .hit_zones
        .iter()
        .find(|z| matches!(z.action, HitAction::MiniPlayerArea))
        .expect("MiniPlayerArea hit zone must be drawn");
    let surf_x = comp.main_surface_x() as f32;
    let mp_left = surf_x + mp_hz.rect.x;
    let mp_top = comp.win_y as f32 + mp_hz.rect.y;
    let mp_right = mp_left + mp_hz.rect.w;
    let mp_bottom = mp_top + mp_hz.rect.h;

    assert!(comp.overlay_occupies_top(), "Mini-Player must occupy top on taskbar-docked pet");
    let ov_bot = comp
        .overlay_bottom_screen_y()
        .expect("draw_mini_player must record last_top_overlay_bottom_y");
    assert!(ov_bot as f32 >= mp_bottom, "overlay bottom ({ov_bot}) must clear mp_bottom ({mp_bottom})");

    let mut radial = crate::radial_menu::RadialMenuState {
        progress: 1.0,
        ..Default::default()
    };
    let mut radial_surf = LayeredSurface::new(&ctx, 320, 320).unwrap();
    radial
        .render(
            &ctx,
            &mut radial_surf,
            comp.pet_screen_bounds(),
            wa,
            1.0,
            crate::i18n::Lang::En,
            false,
            true,
            false,
            comp.overlay_occupies_top(),
            comp.overlay_occupies_bottom(),
            comp.overlay_bottom_screen_y(),
        )
        .unwrap();
    let _ = radial_surf.end_draw_to_dib();

    assert_eq!(radial.hits.len(), 5);
    assert_eq!(radial.side, crate::radial_menu::RadialSide::Left);

    let work_bottom = (wa.work.y + wa.work.h) as f32;
    for (i, h) in radial.hits.iter().enumerate() {
        let bx = radial.win_x as f32 + h.cx;
        let by = radial.win_y as f32 + h.cy;
        let r = h.radius;
        // Zero circle-AABB intersection with Mini-Player rect
        let closest_x = bx.clamp(mp_left, mp_right);
        let closest_y = by.clamp(mp_top, mp_bottom);
        let dist = (bx - closest_x).hypot(by - closest_y);
        assert!(
            dist >= r,
            "Radial button {i} at ({bx:.1},{by:.1},r={r:.1}) intersects Mini-Player ({mp_left:.1},{mp_top:.1}..{mp_right:.1},{mp_bottom:.1}), dist={dist:.1}"
        );
        assert!(
            by + r <= work_bottom,
            "Radial button {i} bottom ({:.1}) exceeds work_bottom ({work_bottom:.1})",
            by + r
        );
        for (j, prev) in radial.hits[..i].iter().enumerate() {
            let d_btn = (h.cx - prev.cx).hypot(h.cy - prev.cy);
            assert!(
                d_btn >= h.radius + prev.radius - 0.5,
                "Radial buttons {i} and {j} overlap (dist={d_btn:.1})"
            );
        }
    }
}

#[test]
fn strike_clears_on_expiry_runaway_works_undocked_and_poke_propagates_welcome_back() {
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.dock_to_taskbar = false;
    let mut ach = AchievementsData::default();
    ach.stats.last_active_date = Some("2020-01-01".to_string());
    ach.today.date = "2020-01-01".to_string();
    let mut comp = CompanionState::new(bus, settings, ach, 1.0);
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor: area, work: area };

    // Expired strike_until clears automatically in tick()
    comp.strike_until = Some(Instant::now() - Duration::from_secs(1));
    comp.tick(wa, (500, 500), 0);
    assert!(comp.strike_until.is_none(), "expired strike_until must clear in tick()");

    // Runaway punishment flies even when dock_to_taskbar == false
    comp.last_punish_idx = 1; // runaway
    comp.win_x = 300;
    comp.win_y = 400;
    comp.trigger_punishment(wa);
    assert!(comp.flying && comp.punishment_flight);
    assert!(comp.fly_vx.abs() >= 300.0);
    let start_x = comp.win_x;
    for _ in 0..10 {
        comp.last_tick_at = Instant::now() - Duration::from_millis(20);
        comp.tick(wa, (500, 500), 0);
    }
    assert_ne!(comp.win_x, start_x, "runaway punishment must move pet even when undocked");

    // record_poke propagates welcome_back secret notice
    let mut ach2 = AchievementsData::default();
    ach2.stats.last_active_date = Some("2025-01-01".to_string());
    ach2.today.date = "2025-01-01".to_string();
    let notices = achievements::record_poke(&mut ach2, "2025-01-20");
    assert!(
        notices.iter().any(|n| n.item_id() == "suitcase"),
        "record_poke must propagate welcome_back secret notice"
    );
}

#[test]
fn smoke_timer_flow_and_json_skin_drop_work_end_to_end() {
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor: area, work: area };

    // Trigger onboarding prompt -> Yes -> Set 5 -> Done -> Off-schedule
    comp.handle_event(AppEvent::SmokePromptTrigger, wa);
    assert!(comp.bubbles.iter().any(|b| b.is_smoke_prompt()));
    assert!(comp.bubbles[0].is_persistent_prompt());
    // Hub dismiss must preserve persistent smoke prompt
    comp.dismiss_transient_bubbles_for_hub();
    assert_eq!(comp.bubbles.len(), 1);

    comp.handle_hit_action(HitAction::BubbleAction(0, "smoke:yes".into()));
    assert!(comp.bubbles[0].actions.iter().any(|a| a.id == "smoke:set:5"));
    comp.handle_hit_action(HitAction::BubbleAction(0, "smoke:set:5".into()));
    assert!(comp.settings.smoke_timer_enabled);
    assert_eq!(comp.settings.smoke_daily_limit, 5);

    comp.show_smoke_permission_bubble();
    comp.handle_hit_action(HitAction::BubbleAction(0, "smoke:skip".into()));
    assert_eq!(comp.smoke_timer.data.skipped_today, 1);

    comp.handle_event(AppEvent::SmokeLogOffSchedule, wa);
    assert_eq!(comp.smoke_timer.data.smoked_today, 1);
    assert!(comp.smoke_break_until.is_some());

    // Closing the smoke due prompt via `×` snoozes by 15 minutes instead of re-popping immediately
    comp.bubbles.clear();
    comp.show_smoke_permission_bubble();
    assert!(comp.bubbles[0].actions.iter().any(|a| a.id == "smoke:done"));
    let before_close = chrono::Local::now().timestamp();
    comp.handle_hit_action(HitAction::BubbleClose(0));
    assert!(comp.bubbles.is_empty());
    let snoozed_due = comp.smoke_timer.data.next_due_ts.expect("snoozed next_due_ts");
    assert!(
        snoozed_due >= before_close + 14 * 60 && snoozed_due <= before_close + 16 * 60,
        "closing smoke prompt with × must snooze 15m, got delta {}s",
        snoozed_due - before_close
    );

    // Closing the smoke onboarding prompt via `×` marks smoke_prompt_answered = true
    comp.settings.smoke_prompt_answered = false;
    comp.smoke_onboard_active_sec = 60;
    comp.handle_event(AppEvent::SmokePromptTrigger, wa);
    assert!(comp.bubbles[0].actions.iter().any(|a| a.id == "smoke:yes"));
    comp.handle_hit_action(HitAction::BubbleClose(0));
    assert!(comp.bubbles.is_empty());
    assert!(comp.settings.smoke_prompt_answered);
    assert_eq!(comp.smoke_onboard_active_sec, 0);

    // Dropping a .json skin file installs & equips it and bypasses file_actions menu
    let raw_src = include_str!("../skins/clawd.json");
    let mut v: serde_json::Value = serde_json::from_str(raw_src).unwrap();
    v.as_object_mut().unwrap().insert("id".into(), serde_json::json!("json-drop-test"));
    v.as_object_mut().unwrap().insert("name".into(), serde_json::json!("JSON Drop Pet"));
    let custom_raw = v.to_string();
    let json_path = storage::data_dir().unwrap().join("test_drop_skin.json");
    std::fs::write(&json_path, &custom_raw).unwrap();
    assert!(!crate::file_actions::use_menu(std::slice::from_ref(&json_path)));
    comp.on_files_dropped(vec![json_path.clone()]);
    assert_eq!(comp.settings.active_skin_id, "json-drop-test");
    assert_eq!(comp.compiled_skin.skin.name, "JSON Drop Pet");
    let _ = std::fs::remove_file(&json_path);
    let _ = storage::delete_custom_skin("json-drop-test");
}

#[test]
fn swipe_in_from_bottom_flies_above_floor_bounces_and_settles_docked_and_undocked() {
    let monitor = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 };
    let work = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor, work };

    for dock_to_taskbar in [true, false] {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.sound_enabled = false;
        settings.dock_to_taskbar = dock_to_taskbar;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        comp.win_x = 1200;
        comp.win_y = if dock_to_taskbar {
            comp.taskbar_dock_y(wa)
        } else {
            420
        };
        let expected_floor = if dock_to_taskbar {
            comp.taskbar_dock_y(wa) as f32
        } else {
            420.0
        };

        comp.launch_swipe_in_from_bottom(wa);
        assert!(comp.flying, "dock={dock_to_taskbar}: must enter flying state");
        assert!(comp.swipe_in_rising, "dock={dock_to_taskbar}: must start rising from below floor");
        assert_eq!(comp.swipe_in_floor_y, Some(expected_floor));
        assert!(comp.fly_y > expected_floor, "must start below floor_y");
        assert!(comp.fly_vy < 0.0, "must launch upward with negative vy");

        // Advance simulation in clean 16ms physics steps until settled
        let mut min_seen_y = comp.fly_y;
        let mut max_bounces = 0u32;
        for _ in 0..300 {
            comp.last_tick_at = Instant::now() - Duration::from_millis(16);
            comp.tick(wa, (100, 100), 0);
            if comp.fly_y < min_seen_y {
                min_seen_y = comp.fly_y;
            }
            if comp.fly_bounces > max_bounces {
                max_bounces = comp.fly_bounces;
            }
            if !comp.flying {
                break;
            }
        }

        assert!(
            min_seen_y <= expected_floor - 100.0,
            "dock={dock_to_taskbar}: pet must soar above floor_y without premature clamp (min_y={min_seen_y}, floor={expected_floor})"
        );
        assert!(
            max_bounces >= 1,
            "dock={dock_to_taskbar}: pet must bounce on landing (bounces={max_bounces})"
        );
        assert!(!comp.flying, "dock={dock_to_taskbar}: flight must settle");
        assert!(comp.swipe_in_floor_y.is_none());
        assert!(!comp.swipe_in_rising);
        assert_eq!(comp.win_y, expected_floor.round() as i32);
    }
}

#[test]
fn swipe_in_from_bottom_debounces_double_trigger_within_1500ms() {
    let monitor = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 };
    let work = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor, work };
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    comp.win_x = 1000;
    comp.win_y = comp.taskbar_dock_y(wa);

    comp.launch_swipe_in_from_bottom(wa);
    for _ in 0..15 {
        comp.last_tick_at = Instant::now() - Duration::from_millis(16);
        comp.tick(wa, (100, 100), 0);
    }
    let mid_y = comp.fly_y;
    let mid_vy = comp.fly_vy;
    assert!(comp.flying);

    // Second call within 1500ms must be ignored and NOT reset mid-air position/velocity
    comp.launch_swipe_in_from_bottom(wa);
    assert_eq!(comp.fly_y, mid_y);
    assert_eq!(comp.fly_vy, mid_vy);
}

#[test]
fn swipe_out_to_bottom_exits_below_monitor_in_240ms_and_restores_resting_pos() {
    let monitor = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 };
    let work = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor, work };

    for dock_to_taskbar in [true, false] {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.sound_enabled = false;
        settings.dock_to_taskbar = dock_to_taskbar;
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        let orig_x = 1240;
        let orig_y = if dock_to_taskbar {
            comp.taskbar_dock_y(wa)
        } else {
            320
        };
        comp.win_x = orig_x;
        comp.win_y = orig_y;

        comp.launch_swipe_out_to_bottom(wa);
        assert!(comp.swipe_out_active, "dock={dock_to_taskbar}: swipe_out_active must be set");
        assert!(comp.flying, "dock={dock_to_taskbar}: flying must be set");
        assert_eq!(comp.pre_swipe_out_pos, Some((orig_x, orig_y)));
        assert!(!comp.should_show_hud(), "HUD must hide during swipe-out dive");
        assert!(comp.hit_zones.is_empty(), "hit_zones must be cleared during swipe-out dive");

        let mut max_seen_y = comp.fly_y;
        let mut elapsed_ms = 0u32;
        for _ in 0..40 {
            comp.last_tick_at = Instant::now() - Duration::from_millis(16);
            comp.tick(wa, (100, 100), 0);
            elapsed_ms += 16;
            if comp.fly_y > max_seen_y {
                max_seen_y = comp.fly_y;
            }
            if !comp.swipe_out_active {
                break;
            }
        }

        assert!(
            max_seen_y >= (wa.monitor.y + wa.monitor.h) as f32,
            "dock={dock_to_taskbar}: pet must dive past bottom monitor bezel (max_y={max_seen_y})"
        );
        assert!(
            (220..=280).contains(&elapsed_ms),
            "dock={dock_to_taskbar}: dive must complete in ~240ms (actual={elapsed_ms}ms)"
        );
        assert!(!comp.swipe_out_active);
        assert!(!comp.flying);
        assert!(comp.pre_swipe_out_pos.is_none());
        assert_eq!((comp.win_x, comp.win_y), (orig_x, orig_y));
    }

    // Mid-flight swipe_in -> immediate swipe_out must preserve true resting floor Y without drifting.
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.dock_to_taskbar = false;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    let resting_y = 410;
    comp.win_x = 1100;
    comp.win_y = resting_y;
    comp.launch_swipe_in_from_bottom(wa);
    for _ in 0..6 {
        comp.last_tick_at = Instant::now() - Duration::from_millis(16);
        comp.tick(wa, (100, 100), 0);
    }
    assert!(comp.flying);
    assert_ne!(comp.win_y, resting_y);

    comp.launch_swipe_out_to_bottom(wa);
    assert_eq!(comp.pre_swipe_out_pos.map(|p| p.1), Some(resting_y));
    for _ in 0..40 {
        comp.last_tick_at = Instant::now() - Duration::from_millis(16);
        comp.tick(wa, (100, 100), 0);
        if !comp.swipe_out_active {
            break;
        }
    }
    assert!(!comp.swipe_out_active);
    assert_eq!(comp.win_y, resting_y);

    // Rapid disconnect -> connect -> disconnect (< 1500ms) must clear debounce and launch swipe-in cleanly.
    comp.launch_swipe_in_from_bottom(wa);
    assert!(comp.flying && comp.last_swipe_in_at.is_some());
    comp.launch_swipe_out_to_bottom(wa);
    assert!(comp.swipe_out_active && comp.last_swipe_in_at.is_none());
    comp.launch_swipe_in_from_bottom(wa);
    assert!(!comp.swipe_out_active);
    assert!(comp.flying);
    assert_eq!(comp.swipe_in_floor_y, Some(resting_y as f32));
}

#[test]
fn pure_cpu_particles_skip_d2d_and_overlay_dib_cache_hits_cleanly() {
    let ctx = D2dContext::new().expect("D2dContext::new");
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.memory.consent = Some(true); // suppress startup greeting bubble
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    comp.bubbles.clear();
    let mut surf = LayeredSurface::new(&ctx, comp.win_w, comp.win_h).expect("LayeredSurface::new");

    // 1. Floating vibecoding/music particles must render via pure CPU with ZERO Direct2D calls!
    comp.spawn_particle("✨", ColorF::rgb(192, 132, 252));
    comp.spawn_particle("⚡", ColorF::rgb(251, 191, 36));
    comp.spawn_particle("♪", ColorF::rgb(125, 211, 252));
    assert!(!comp.has_active_d2d_overlay());
    for _ in 0..10 {
        comp.render_main(&ctx, &mut surf);
    }
    assert_eq!(ctx.draw_count(), 0, "particles must execute ZERO Direct2D draws");
    assert!(!ctx.has_live_factory(), "particles must not initialize D2D factory/WARP");
    assert!(comp.overlay_dib_cache.is_none());

    // 2. Speech bubble triggers exactly 1 D2D draw, then 19 consecutive cached frames execute 0 D2D draws!
    comp.show_bubble(BubbleState {
        badge: "AI".to_string(),
        title: String::new(),
        text: "Zero WARP leak!".to_string(),
        color_swatch: None,
        accent_border: None,
        actions: vec![],
        copyable_text: None,
        click_notif: None,
        click_open_settings_tab: None,
        click_open_hub_tab: None,
        expires_at: None,
        is_break: false,
        id: 1,
    });
    assert!(comp.has_active_d2d_overlay());
    for _ in 0..20 {
        comp.render_main(&ctx, &mut surf);
    }
    assert_eq!(
        ctx.draw_count(),
        1,
        "20 unchanged bubble frames must hit overlay DIB cache after 1 D2D draw"
    );
    assert!(comp.overlay_dib_cache.is_some());

    // Hovering the close button must invalidate hover_sig and re-render once!
    let close_rect = comp
        .hit_zones
        .iter()
        .find(|z| matches!(z.action, HitAction::BubbleClose(_)))
        .expect("BubbleClose hit zone")
        .rect;
    comp.cursor_local = Some((close_rect.x + 2.0, close_rect.y + 2.0));
    comp.render_main(&ctx, &mut surf);
    assert_eq!(ctx.draw_count(), 2, "hovering close button must invalidate cache");
    comp.render_main(&ctx, &mut surf);
    assert_eq!(ctx.draw_count(), 2, "steady hover must hit cache again");

    // Closing bubble drops overlay_dib_cache immediately to 0 bytes!
    comp.bubbles.clear();
    comp.render_main(&ctx, &mut surf);
    assert!(comp.overlay_dib_cache.is_none(), "cache must drop when overlay closes");
    assert_eq!(ctx.draw_count(), 2, "closing overlay returns to pure-CPU fast path");
}

#[test]
fn docked_pet_never_hangs_in_mid_air_and_falls_to_taskbar() {
    let monitor = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 };
    let work = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor, work };

    // (a) Stranded in mid-air with dock_to_taskbar=true (e.g. from saved posY or interrupted capture)
    //     must immediately enter gravity physics on tick() and bounce/settle onto taskbar_dock_y.
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.dock_to_taskbar = true;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    let docked_y = comp.taskbar_dock_y(wa);
    comp.win_x = 1225;
    comp.win_y = docked_y - 240;
    comp.dragging = false;
    comp.flying = false;
    comp.gravity_dropping = false;

    comp.last_tick_at = Instant::now() - Duration::from_millis(16);
    comp.tick(wa, (100, 100), 0);
    assert!(comp.flying, "mid-air docked pet must immediately launch gravity drop on tick()");

    for _ in 0..300 {
        comp.last_tick_at = Instant::now() - Duration::from_millis(16);
        comp.tick(wa, (100, 100), 0);
        if !comp.flying {
            break;
        }
    }
    assert!(!comp.flying, "gravity drop must settle on taskbar");
    assert_eq!(comp.win_y, docked_y, "pet must land cleanly at taskbar_dock_y");

    // (b) Dragging pet into mid-air via pointer_motion + finish_drag must launch physics & land at docked_y.
    comp.dragging = true;
    comp.drag_moved = false;
    comp.drag_start_cursor = (1225, docked_y);
    comp.drag_start_win = (1225, docked_y);
    comp.drag_samples.clear();
    comp.drag_samples.push_back((Instant::now(), 1225, docked_y));
    assert!(comp.pointer_motion((1225, docked_y - 220)));
    assert!(comp.drag_moved);
    assert!(comp.win_y < docked_y - 100);
    comp.dragging = false;
    comp.finish_drag(wa);
    assert!(comp.flying, "finish_drag from mid-air must launch throw/drop physics");

    for _ in 0..300 {
        comp.last_tick_at = Instant::now() - Duration::from_millis(16);
        comp.tick(wa, (100, 100), 0);
        if !comp.flying {
            break;
        }
    }
    assert!(!comp.flying);
    assert_eq!(comp.win_y, docked_y);

    // (c) Wall-stuck pet (stuck_wall = Some(..)) must NOT be pulled off the wall by the gravity invariant.
    comp.win_y = docked_y - 260;
    comp.stuck_wall = Some(WallStickSide::Left);
    comp.flying = false;
    comp.last_tick_at = Instant::now() - Duration::from_millis(16);
    comp.tick(wa, (100, 100), 0);
    assert!(!comp.flying, "wall-stuck pet must stay stuck to wall");
    assert_eq!(comp.win_y, docked_y - 260);
}

#[test]
fn head_top_and_overlay_dib_cache_stay_invariant_across_motion_ticks() {
    let monitor = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 };
    let work = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor, work };

    for skin_id in ["friendly-ghost", "clawd"] {
        let ctx = D2dContext::new().expect("D2dContext::new");
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.active_skin_id = skin_id.to_string();
        settings.sound_enabled = false;
        settings.memory.consent = Some(true);
        let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
        comp.bubbles.clear();
        let mut surf = LayeredSurface::new(&ctx, comp.win_w, comp.win_h).expect("LayeredSurface::new");

        comp.show_bubble(BubbleState {
            badge: "Test".to_string(),
            title: String::new(),
            text: "Steady overlay".to_string(),
            color_swatch: None,
            accent_border: None,
            actions: vec![],
            copyable_text: None,
            click_notif: None,
            click_open_settings_tab: None,
            click_open_hub_tab: None,
            expires_at: None,
            is_break: false,
            id: 42,
        });

        let initial_head_top = comp.head_top_virtual_y();
        comp.render_main(&ctx, &mut surf);
        assert_eq!(ctx.draw_count(), 1, "{skin_id}: initial render draws overlay once");
        assert!(comp.overlay_dib_cache.is_some());

        let mut min_dy = comp.motion.anim.pose.dy;
        let mut max_dy = comp.motion.anim.pose.dy;
        let mut t = Instant::now();
        for _ in 0..30 {
            t += Duration::from_millis(50);
            comp.motion_tick(wa, (400, 400), 0, t, 0.05);
            min_dy = min_dy.min(comp.motion.anim.pose.dy);
            max_dy = max_dy.max(comp.motion.anim.pose.dy);
            assert_eq!(
                comp.head_top_virtual_y(),
                initial_head_top,
                "{skin_id}: head_top_virtual_y must stay invariant across animated motion frames"
            );
            comp.render_main(&ctx, &mut surf);
        }
        assert!(
            (max_dy - min_dy).abs() > 0.1,
            "{skin_id}: expected animated pose.dy variation during motion_tick (min={min_dy}, max={max_dy})"
        );
        assert_eq!(
            ctx.draw_count(),
            1,
            "{skin_id}: OverlayDibCache must keep hitting across animated pet frames"
        );
    }
}

#[test]
fn rest_timer_above_pet_records_top_overlay_bottom_y_and_wrapped_rolls_stale_smoke() {
    let ctx = D2dContext::new().expect("D2dContext::new");
    let (bus, _rx) = EventBus::new();
    let mut settings = AppSettings::default();
    settings.sound_enabled = false;
    settings.memory.consent = Some(true);
    settings.smoke_timer_enabled = true;
    let mut comp = CompanionState::new(bus, settings, AchievementsData::default(), 1.0);
    comp.bubbles.clear();
    comp.last_wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
    };
    comp.win_x = 800;
    comp.win_y = 500;
    comp.away_started_at = Some(Instant::now() - Duration::from_secs(90));
    let mut surf = LayeredSurface::new(&ctx, comp.win_w, comp.win_h).expect("LayeredSurface::new");
    comp.render_main(&ctx, &mut surf);
    assert!(
        comp.last_top_overlay_bottom_y.is_some(),
        "draw_rest_timer placed above pet must record last_top_overlay_bottom_y"
    );

    // Stale yesterday smoke counts must not leak into DailyWrappedInput.
    comp.smoke_timer.data.day = "2020-01-01".to_string();
    comp.smoke_timer.data.smoked_today = 9;
    comp.smoke_timer.data.skipped_today = 4;
    let wrapped = comp.build_daily_wrapped_input();
    assert_eq!(wrapped.smoke_smoked, 0);
    assert_eq!(wrapped.smoke_skipped, 0);
}
