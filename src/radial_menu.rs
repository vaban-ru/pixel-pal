//! Adaptive 4-side semi-radial hover quick-action menu around Pixel Pal.
//! 3 floating circular icon buttons arranged in a half-ring (Top / Bottom / Left / Right
//! chosen automatically from monitor margins & permanent overlays like the Mini-Player).

use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::i18n::{self, Lang};
use crate::win_monitor::MonitorWorkArea;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialSide {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialAction {
    Screenshot,
    ToggleMonitor,
    ToggleDock,
    AwayBreak,
}

#[derive(Clone, Copy, Debug)]
pub struct RadialHit {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub action: RadialAction,
}

pub struct RadialMenuState {
    pub progress: f32,
    pub side: RadialSide,
    pub side_locked: bool,
    pub hovered_action: Option<RadialAction>,
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub hits: Vec<RadialHit>,
}

impl Default for RadialMenuState {
    fn default() -> Self {
        Self {
            progress: 0.0,
            side: RadialSide::Top,
            side_locked: false,
            hovered_action: None,
            win_x: 0,
            win_y: 0,
            win_w: 260,
            win_h: 260,
            hits: Vec::new(),
        }
    }
}

impl RadialMenuState {
    /// Chooses the cleanest half-circle orientation based on monitor space around the pet
    /// and whether permanent overlays (Mini-Player / Break bubble) occupy the space above the head.
    pub fn pick_side(
        pet_bounds: (i32, i32, i32, i32, i32, i32),
        wa: MonitorWorkArea,
        dpi: f32,
        top_occupied: bool,
    ) -> RadialSide {
        let (_, _, l, t, r, b) = pet_bounds;
        let d = dpi.max(1.0);
        let space_top = (t - wa.work.y) as f32;
        let space_bottom = ((wa.work.y + wa.work.h) - b) as f32;
        let space_left = (l - wa.work.x) as f32;
        let space_right = ((wa.work.x + wa.work.w) - r) as f32;

        let need_main = 88.0 * d;
        let need_cross = 68.0 * d;

        if !top_occupied && space_top >= need_main {
            if space_right < need_cross && space_left >= need_main {
                return RadialSide::Left;
            }
            if space_left < need_cross && space_right >= need_main {
                return RadialSide::Right;
            }
            return RadialSide::Top;
        }
        if space_bottom >= need_main && space_left >= need_cross && space_right >= need_cross {
            return RadialSide::Bottom;
        }
        if space_left >= space_right {
            RadialSide::Left
        } else {
            RadialSide::Right
        }
    }

    /// Steps smooth 160ms open/close animation; returns true while visually animating or visible.
    pub fn step(&mut self, active: bool, dt: f32) -> bool {
        let target = if active { 1.0 } else { 0.0 };
        let speed = if active { 1.0 / 0.16 } else { 1.0 / 0.12 };
        let prev = self.progress;
        if self.progress < target {
            self.progress = (self.progress + dt * speed).min(1.0);
        } else if self.progress > target {
            self.progress = (self.progress - dt * speed).max(0.0);
        }
        if self.progress <= 0.001 {
            self.progress = 0.0;
            self.side_locked = false;
            self.hovered_action = None;
            self.hits.clear();
        }
        (self.progress - prev).abs() > 0.0005 || self.progress > 0.001
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<RadialAction> {
        for h in &self.hits {
            if (lx - h.cx).hypot(ly - h.cy) <= h.radius + 3.0 {
                return Some(h.action);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ctx: &D2dContext,
        surf: &mut LayeredSurface,
        pet_bounds: (i32, i32, i32, i32, i32, i32),
        wa: MonitorWorkArea,
        dpi: f32,
        lang: Lang,
        sys_monitor_on: bool,
        dock_on: bool,
        away_on: bool,
        top_occupied: bool,
    ) -> Result<(), String> {
        let (pet_cx, pet_cy, pet_l, pet_t, pet_r, pet_b) = pet_bounds;
        let d = dpi.max(1.0);

        if !self.side_locked || (top_occupied && self.side == RadialSide::Top) {
            self.side = Self::pick_side(pet_bounds, wa, d, top_occupied);
            self.side_locked = true;
        }

        let btn_r_base = (19.0 * d).round();
        let pet_half_w = ((pet_r - pet_l).max(32) as f32) * 0.5;
        let pet_half_h = ((pet_b - pet_t).max(32) as f32) * 0.5;
        // 4 buttons arranged symmetrically at ±54° and ±18° so every circle clears the pet's corners cleanly
        let sin_outer = 54.0f32.to_radians().sin();
        let cos_outer = 54.0f32.to_radians().cos();
        let orbit_r = match self.side {
            RadialSide::Top | RadialSide::Bottom => ((pet_half_h + btn_r_base + 12.0 * d)
                .max((pet_half_w + btn_r_base + 10.0 * d) / sin_outer)
                .max((pet_half_h + btn_r_base + 4.0 * d) / cos_outer.max(0.65)))
            .clamp(78.0 * d, 152.0 * d),
            RadialSide::Left | RadialSide::Right => ((pet_half_w + btn_r_base + 12.0 * d)
                .max((pet_half_h + btn_r_base + 10.0 * d) / sin_outer)
                .max((pet_half_w + btn_r_base + 4.0 * d) / cos_outer.max(0.65)))
            .clamp(78.0 * d, 152.0 * d),
        };

        // Generous surface around pet center so buttons + tooltip never clip
        let half_ext = (orbit_r + btn_r_base + 86.0 * d).ceil() as i32;
        let sw = (half_ext * 2).max(220);
        let sh = (half_ext * 2).max(220);

        // Anchor centered on pet, clamped softly to monitor so tooltip stays on screen
        let raw_wx = pet_cx - sw / 2;
        let raw_wy = pet_cy - sh / 2;
        let min_wx = wa.monitor.x;
        let max_wx = (wa.monitor.x + wa.monitor.w - sw).max(min_wx);
        let min_wy = wa.monitor.y;
        let max_wy = (wa.monitor.y + wa.monitor.h - sh).max(min_wy);
        self.win_x = raw_wx.clamp(min_wx, max_wx);
        self.win_y = raw_wy.clamp(min_wy, max_wy);
        self.win_w = sw;
        self.win_h = sh;

        surf.resize_if_needed(ctx, sw, sh)?;
        surf.begin_draw();
        self.hits.clear();

        let origin_x = (pet_cx - self.win_x) as f32;
        let origin_y = (pet_cy - self.win_y) as f32;

        // Half-circle angles for Top/Bottom; compact 2x2 side cluster for Left/Right
        // so buttons NEVER overlap the Mini-Player/Bubbles above the head OR the Windows taskbar below!
        let center_deg: f32 = match self.side {
            RadialSide::Top => -90.0,
            RadialSide::Bottom => 90.0,
            RadialSide::Left => 180.0,
            RadialSide::Right => 0.0,
        };
        let offsets_deg: [f32; 4] = match self.side {
            RadialSide::Bottom => [54.0, 18.0, -18.0, -54.0], // Keep left-to-right order visually
            _ => [-54.0, -18.0, 18.0, 54.0],
        };
        let actions = [
            RadialAction::AwayBreak,
            RadialAction::Screenshot,
            RadialAction::ToggleMonitor,
            RadialAction::ToggleDock,
        ];

        // Compute work-area bounds in window-local coordinates so buttons never clip onto the taskbar
        let min_local_x = ((wa.work.x - self.win_x) as f32 + btn_r_base + 6.0 * d)
            .clamp(btn_r_base + 6.0 * d, sw as f32 - btn_r_base - 6.0 * d);
        let max_local_x = (((wa.work.x + wa.work.w) - self.win_x) as f32 - btn_r_base - 6.0 * d)
            .clamp(min_local_x, sw as f32 - btn_r_base - 6.0 * d);
        let min_local_y = ((wa.work.y - self.win_y) as f32 + btn_r_base + 6.0 * d)
            .clamp(btn_r_base + 6.0 * d, sh as f32 - btn_r_base - 6.0 * d);
        let max_local_y = (((wa.work.y + wa.work.h) - self.win_y) as f32 - btn_r_base - 6.0 * d)
            .clamp(min_local_y, sh as f32 - btn_r_base - 6.0 * d);

        let mut hovered_tip: Option<(f32, f32, String)> = None;

        for (i, &action) in actions.iter().enumerate() {
            // Subtle staggered wave pop-out
            let stagger = (i as f32) * 0.10;
            let t = ((self.progress - stagger) / (1.0 - stagger * 0.85)).clamp(0.0, 1.0);
            if t <= 0.005 {
                continue;
            }
            // Gentle ease-out-back (4% spring settle)
            let inv = t - 1.0;
            let ease = (1.0 + 1.45 * inv * inv * inv + 0.45 * inv * inv).clamp(0.0, 1.06);
            let alpha = t.sqrt().clamp(0.0, 1.0);

            let (target_x, target_y) = match self.side {
                RadialSide::Left | RadialSide::Right => {
                    let dir = if self.side == RadialSide::Left { -1.0f32 } else { 1.0f32 };
                    let near_x = origin_x + dir * (pet_half_w + btn_r_base + 14.0 * d);
                    let col_step = btn_r_base * 2.0 + 10.0 * d;
                    let row_half = btn_r_base + 5.0 * d;
                    // Clamp vertical center so top row stays below pet head (clears Mini-Player)
                    // and bottom row stays above taskbar!
                    let safe_cy = (origin_y + 6.0 * d)
                        .clamp(min_local_y + row_half, (max_local_y - row_half).max(min_local_y + row_half));
                    let col = i / 2; // 0 = near pet, 1 = outer column
                    let row = i % 2; // 0 = top, 1 = bottom
                    let tx = near_x + dir * (col as f32 * col_step);
                    let ty = safe_cy + if row == 0 { -row_half } else { row_half };
                    (tx, ty)
                }
                RadialSide::Top | RadialSide::Bottom => {
                    let angle = (center_deg + offsets_deg[i]).to_radians();
                    (origin_x + angle.cos() * orbit_r, origin_y + angle.sin() * orbit_r)
                }
            };

            let pop = 0.35 + 0.65 * ease;
            let bx = (origin_x + (target_x - origin_x) * pop).clamp(min_local_x, max_local_x);
            let by = (origin_y + (target_y - origin_y) * pop).clamp(min_local_y, max_local_y);

            let is_hov = self.hovered_action == Some(action);
            let r = btn_r_base * (0.65 + 0.35 * ease) * if is_hov { 1.11 } else { 1.0 };

            let (fill, border_col, icon_col) = match action {
                RadialAction::Screenshot => (
                    if is_hov { ColorF::rgb(102, 206, 252) } else { ColorF::rgb(56, 189, 248) },
                    ColorF::rgb(186, 230, 253),
                    ColorF::rgb(255, 255, 255),
                ),
                RadialAction::ToggleMonitor => {
                    if sys_monitor_on {
                        (
                            if is_hov { ColorF::rgb(74, 222, 128) } else { ColorF::rgb(34, 197, 94) },
                            ColorF::rgb(187, 247, 208),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            if is_hov { ColorF::rgb(45, 59, 82) } else { ColorF::rgb(24, 34, 52) },
                            if is_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(71, 85, 105) },
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
                RadialAction::ToggleDock => {
                    if dock_on {
                        (
                            if is_hov { ColorF::rgb(167, 139, 250) } else { ColorF::rgb(139, 92, 246) },
                            ColorF::rgb(221, 214, 254),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            if is_hov { ColorF::rgb(45, 59, 82) } else { ColorF::rgb(24, 34, 52) },
                            if is_hov { ColorF::rgb(125, 211, 252) } else { ColorF::rgb(71, 85, 105) },
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
                RadialAction::AwayBreak => {
                    if away_on {
                        (
                            if is_hov { ColorF::rgb(251, 191, 36) } else { ColorF::rgb(245, 158, 11) },
                            ColorF::rgb(254, 243, 199),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            if is_hov { ColorF::rgb(45, 59, 82) } else { ColorF::rgb(24, 34, 52) },
                            if is_hov { ColorF::rgb(251, 191, 36) } else { ColorF::rgb(71, 85, 105) },
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
            };

            let with_a = |c: ColorF, mul: f32| ColorF { a: c.a * alpha * mul, ..c };

            // Soft subtle rim shadow + crisp outer dark ring for contrast on any wallpaper
            surf.fill_circle(bx, by + 2.0 * d, r + 1.0 * d, with_a(ColorF::rgba(0, 0, 0, 82), 1.0));
            surf.fill_circle(bx, by, r + 1.5 * d, with_a(ColorF::rgb(7, 11, 19), 0.92));
            surf.fill_circle(bx, by, r, with_a(fill, 1.0));
            surf.stroke_circle(bx, by, r - 0.75 * d, 1.5 * d, with_a(border_col, if is_hov { 0.95 } else { 0.55 }));

            // Crisp vector icon inside the circle
            draw_radial_icon(ctx, surf, action, bx, by, r * 0.56, with_a(icon_col, 1.0), d);

            self.hits.push(RadialHit {
                cx: bx,
                cy: by,
                radius: btn_r_base * 1.15,
                action,
            });

            if is_hov && self.progress > 0.55 {
                let label = match action {
                    RadialAction::Screenshot => i18n::tr(lang, "Скриншот", "Screenshot").to_string(),
                    RadialAction::ToggleMonitor => {
                        if sys_monitor_on {
                            i18n::tr(lang, "Мониторинг: ВКЛ", "Monitor: ON").to_string()
                        } else {
                            i18n::tr(lang, "Мониторинг: ВЫКЛ", "Monitor: OFF").to_string()
                        }
                    }
                    RadialAction::ToggleDock => {
                        if dock_on {
                            i18n::tr(lang, "На панели: ВКЛ", "Taskbar: ON").to_string()
                        } else {
                            i18n::tr(lang, "На панели: ВЫКЛ", "Taskbar: OFF").to_string()
                        }
                    }
                    RadialAction::AwayBreak => {
                        if away_on {
                            i18n::tr(lang, "Перерыв: ВКЛ", "Break: ON").to_string()
                        } else {
                            i18n::tr(lang, "Перерыв", "Break").to_string()
                        }
                    }
                };
                hovered_tip = Some((bx, by, label));
            }
        }

        // Crisp tooltip pill for the hovered button (no shadow, pixel-art theme!)
        if let Some((bx, by, label)) = hovered_tip {
            if let Ok(fmt) = ctx.make_text_format("Consolas", 11.5 * d, true, false, TextAlign::Center, true, false) {
                let tw = ctx.measure_text(&label, &fmt, 220.0 * d, 22.0 * d).0;
                let pw = (tw + 16.0 * d).ceil();
                let ph = (22.0 * d).round();
                let b15 = (1.5 * d).round().max(1.0);
                let (mut tx, mut ty) = match self.side {
                    RadialSide::Top => (bx - pw * 0.5, by - btn_r_base - ph - 8.0 * d),
                    RadialSide::Bottom => (bx - pw * 0.5, by + btn_r_base + 8.0 * d),
                    RadialSide::Left => (bx - btn_r_base - pw - 8.0 * d, by - ph * 0.5),
                    RadialSide::Right => (bx + btn_r_base + 8.0 * d, by - ph * 0.5),
                };
                tx = tx.clamp(4.0 * d, (sw as f32 - pw - 4.0 * d).max(4.0 * d)).round();
                ty = ty.clamp(4.0 * d, (sh as f32 - ph - 4.0 * d).max(4.0 * d)).round();
                surf.fill_rounded_rect(tx, ty, pw, ph, 6.0 * d, ColorF::rgba(16, 22, 36, 242));
                surf.stroke_rounded_rect(tx, ty, pw, ph, 6.0 * d, b15, ColorF::rgb(56, 189, 248));
                surf.draw_text(&label, &fmt, tx, ty, pw, ph, ColorF::rgb(241, 245, 249));
            }
        }

        Ok(())
    }
}

fn draw_radial_icon(
    ctx: &D2dContext,
    surf: &LayeredSurface,
    action: RadialAction,
    cx: f32,
    cy: f32,
    s: f32,
    col: ColorF,
    dpi: f32,
) {
    let sw = (1.9 * dpi).max(1.5);
    match action {
        RadialAction::Screenshot => {
            // Crisp viewfinder / camera icon
            let w = s * 1.75;
            let h = s * 1.32;
            let x = cx - w * 0.5;
            let y = cy - h * 0.5 + 1.0 * dpi;
            surf.stroke_rounded_rect(x, y, w, h, 2.5 * dpi, sw, col);
            // Top camera hump
            let nw = w * 0.36;
            let nh = 2.6 * dpi;
            surf.fill_rounded_rect(cx - nw * 0.5, y - nh + 0.5 * dpi, nw, nh, 1.2 * dpi, col);
            // Center lens ring
            surf.stroke_circle(cx, y + h * 0.5, h * 0.27, sw * 0.9, col);
        }
        RadialAction::ToggleMonitor => {
            // Crisp EKG pulse activity wave
            let pts = [
                (cx - s * 0.90, cy + s * 0.08),
                (cx - s * 0.45, cy + s * 0.08),
                (cx - s * 0.22, cy - s * 0.62),
                (cx + s * 0.12, cy + s * 0.66),
                (cx + s * 0.40, cy - s * 0.16),
                (cx + s * 0.56, cy + s * 0.08),
                (cx + s * 0.90, cy + s * 0.08),
            ];
            surf.draw_polyline_round(ctx, &pts, 0.0, 0.0, sw, col);
        }
        RadialAction::ToggleDock => {
            // Crisp "dock down onto taskbar" icon (downward arrow + horizontal bar)
            let bar_y = cy + s * 0.68;
            surf.draw_line_round(ctx, cx - s * 0.78, bar_y, cx + s * 0.78, bar_y, sw * 1.15, col);
            let arrow_tip_y = cy + s * 0.26;
            let arrow_top_y = cy - s * 0.78;
            surf.draw_line_round(ctx, cx, arrow_top_y, cx, arrow_tip_y, sw, col);
            surf.draw_line_round(ctx, cx - s * 0.42, arrow_tip_y - s * 0.42, cx, arrow_tip_y, sw, col);
            surf.draw_line_round(ctx, cx + s * 0.42, arrow_tip_y - s * 0.42, cx, arrow_tip_y, sw, col);
        }
        RadialAction::AwayBreak => {
            // Crisp filled coffee cup + rounded handle + saucer (matching reference icon)
            let cup_w = s * 1.12;
            let cup_h = s * 0.92;
            let cup_l = cx - s * 0.66;
            let cup_t = cy - s * 0.48;
            // Filled cup body (flat top, gently rounded bottom)
            surf.fill_rounded_rect(cup_l, cup_t, cup_w, cup_h, 3.0 * dpi, col);
            surf.fill_rect(cup_l, cup_t, cup_w, cup_h * 0.42, col);
            // Rounded cup handle on the right
            let h_w = s * 0.44;
            let h_h = cup_h * 0.60;
            surf.stroke_rounded_rect(
                cup_l + cup_w - 1.5 * dpi,
                cup_t + cup_h * 0.14,
                h_w,
                h_h,
                h_h * 0.45,
                sw * 0.95,
                col,
            );
            // Clean saucer pill underneath
            let saucer_w = s * 1.46;
            let saucer_h = (2.1 * dpi).max(1.8);
            let saucer_x = cx - saucer_w * 0.52;
            let saucer_y = cup_t + cup_h + 2.2 * dpi;
            surf.fill_rounded_rect(saucer_x, saucer_y, saucer_w, saucer_h, saucer_h * 0.5, col);
        }
    }
}
