//! Adaptive 4-side semi-radial hover quick-action menu around Pixel Pal.
//! 5 floating circular icon buttons arranged in a half-ring (Top / Bottom / Left / Right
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
    Reminder,
}

const ACTIONS: [RadialAction; 5] = [
    RadialAction::AwayBreak,
    RadialAction::Reminder,
    RadialAction::Screenshot,
    RadialAction::ToggleMonitor,
    RadialAction::ToggleDock,
];

#[derive(Clone, Copy, Debug)]
pub struct RadialHit {
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub action: RadialAction,
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp_color(a: ColorF, b: ColorF, t: f32) -> ColorF {
    let t = t.clamp(0.0, 1.0);
    ColorF {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[inline]
fn button_stagger_t(opening: bool, progress: f32, index: usize) -> f32 {
    let stagger = if opening {
        (index as f32) * 0.075
    } else {
        ((ACTIONS.len() - 1 - index) as f32) * 0.04
    };
    ((progress - stagger) / (1.0 - stagger).max(0.001)).clamp(0.0, 1.0)
}

pub struct RadialMenuState {
    pub progress: f32,
    pub opening: bool,
    pub side: RadialSide,
    pub side_locked: bool,
    pub hovered_action: Option<RadialAction>,
    pub hover_progress: [f32; ACTIONS.len()],
    pub pressed_action: Option<RadialAction>,
    pub press_progress: [f32; ACTIONS.len()],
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
            opening: false,
            side: RadialSide::Top,
            side_locked: false,
            hovered_action: None,
            hover_progress: [0.0; ACTIONS.len()],
            pressed_action: None,
            press_progress: [0.0; ACTIONS.len()],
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
    /// and whether permanent overlays (Mini-Player / Break bubble) occupy the space above or below the pet.
    pub fn pick_side(
        pet_bounds: (i32, i32, i32, i32, i32, i32),
        wa: MonitorWorkArea,
        dpi: f32,
        top_occupied: bool,
        bottom_occupied: bool,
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
        if !bottom_occupied && space_bottom >= need_main && space_left >= need_cross && space_right >= need_cross {
            return RadialSide::Bottom;
        }
        if space_left >= space_right {
            RadialSide::Left
        } else {
            RadialSide::Right
        }
    }

    pub fn reset(&mut self) {
        self.progress = 0.0;
        self.opening = false;
        self.side_locked = false;
        self.hovered_action = None;
        self.hover_progress.fill(0.0);
        self.pressed_action = None;
        self.press_progress.fill(0.0);
        self.hits.clear();
    }

    pub fn hover_animating(&self) -> bool {
        ACTIONS.iter().zip(self.hover_progress).any(|(&action, t)| {
            if self.hovered_action == Some(action) { t < 1.0 } else { t > 0.0 }
        })
    }

    pub fn press_animating(&self) -> bool {
        ACTIONS.iter().zip(self.press_progress).any(|(&action, t)| {
            if self.pressed_action == Some(action) { t < 1.0 } else { t > 0.0 }
        })
    }

    pub fn is_animating(&self, active: bool) -> bool {
        (active && self.progress < 0.999)
            || (!active && self.progress > 0.001)
            || self.hover_animating()
            || self.press_animating()
    }

    fn hover_scale(&self, index: usize) -> f32 {
        1.0 + 0.14 * smoothstep(self.hover_progress[index])
    }

    fn button_scale(&self, index: usize) -> f32 {
        let h = smoothstep(self.hover_progress[index]);
        let p = smoothstep(self.press_progress[index]);
        (1.0 + 0.14 * h) * (1.0 - 0.08 * p)
    }

    /// Steps smooth high-refresh open/close/hover/press animations; returns true only when visual state changed.
    pub fn step(&mut self, active: bool, dt: f32) -> bool {
        self.opening = active;
        let target = if active { 1.0 } else { 0.0 };
        let speed = if active { 1.0 / 0.20 } else { 1.0 / 0.14 };
        let prev = self.progress;
        if self.progress < target {
            self.progress = (self.progress + dt * speed).min(1.0);
        } else if self.progress > target {
            self.progress = (self.progress - dt * speed).max(0.0);
        }
        let mut changed = (self.progress - prev).abs() > 0.0005
            || (self.progress >= 1.0 && prev < 1.0)
            || (self.progress <= 0.001 && prev > 0.001);
        if self.progress <= 0.001 {
            self.reset();
        } else {
            // Separate progress per button lets old/new highlights and press springs cross-fade seamlessly.
            for (&action, (ht, pt)) in ACTIONS
                .iter()
                .zip(self.hover_progress.iter_mut().zip(self.press_progress.iter_mut()))
            {
                let prev_h = *ht;
                let h_dir = if self.hovered_action == Some(action) { 1.0 } else { -1.0 };
                *ht = (*ht + h_dir * dt / 0.12).clamp(0.0, 1.0);
                if *ht != prev_h {
                    changed = true;
                }
                let prev_p = *pt;
                let p_dir = if self.pressed_action == Some(action) { 1.0 } else { -1.0 };
                *pt = (*pt + p_dir * dt / 0.10).clamp(0.0, 1.0);
                if *pt != prev_p {
                    changed = true;
                }
            }
        }
        changed
    }

    // A mouse-up from the Hub or from a previous menu must never trigger an action.
    pub fn release(&mut self, hit: Option<RadialAction>) -> Option<RadialAction> {
        self.pressed_action.take().filter(|pressed| Some(*pressed) == hit)
    }

    pub fn hit_test(&self, lx: f32, ly: f32) -> Option<RadialAction> {
        let mut best: Option<(f32, RadialAction)> = None;
        for h in &self.hits {
            let dist = (lx - h.cx).hypot(ly - h.cy);
            if dist <= h.radius && best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, h.action));
            }
        }
        best.map(|(_, action)| action)
    }

    /// Keep an already open menu visible across transparent gaps. This is separate
    /// from hit_test so the gaps are neither clickable nor highlighted.
    pub fn keeps_open(
        &self,
        cursor: (i32, i32),
        pet: (i32, i32, i32, i32, i32, i32),
        dpi: f32,
    ) -> bool {
        if self.progress <= 0.001 || self.hits.is_empty() {
            return false;
        }
        let (cx, cy, left, top, right, bottom) = pet;
        let (x, y) = ((cursor.0 - self.win_x) as f32, (cursor.1 - self.win_y) as f32);
        let (px, py) = ((cx - self.win_x) as f32, (cy - self.win_y) as f32);
        let padding = 10.0 * dpi.max(1.0);
        // Approximate the convex hull of the padded circles and the pet's midline
        // with 16 supporting lines. Use the actual animated, screen-clamped centres.
        (0..16).all(|i| {
            let (ny, nx) = (i as f32 * std::f32::consts::TAU / 16.0).sin_cos();
            let half_span = match self.side {
                RadialSide::Top | RadialSide::Bottom => nx.abs() * (right - left) as f32 * 0.5,
                RadialSide::Left | RadialSide::Right => ny.abs() * (bottom - top) as f32 * 0.5,
            };
            let pet_edge = px * nx + py * ny + half_span;
            let edge = self.hits.iter().fold(pet_edge, |edge, h| {
                edge.max(h.cx * nx + h.cy * ny + h.radius)
            });
            x * nx + y * ny <= edge + padding
        })
    }

    fn compute_targets(
        side: RadialSide,
        pet_bounds: (i32, i32, i32, i32, i32, i32),
        wa: MonitorWorkArea,
        d: f32,
        btn_r_base: f32,
        bottom_occupied: bool,
        overlay_bottom_screen_y: Option<i32>,
    ) -> [(f32, f32); ACTIONS.len()] {
        let (pet_cx, pet_cy, pet_l, pet_t, pet_r, pet_b) = pet_bounds;
        let pet_half_w = ((pet_r - pet_l).max(32) as f32) * 0.5;
        let pet_half_h = ((pet_b - pet_t).max(32) as f32) * 0.5;
        let pet_cx_f = pet_cx as f32;
        let pet_cy_f = pet_cy as f32;

        let work_min_x = wa.work.x as f32 + btn_r_base + 6.0 * d;
        let work_max_x = ((wa.work.x + wa.work.w) as f32 - btn_r_base - 6.0 * d).max(work_min_x);
        let work_min_y = wa.work.y as f32 + btn_r_base + 6.0 * d;
        let work_max_y = ((wa.work.y + wa.work.h) as f32 - btn_r_base - 6.0 * d).max(work_min_y);
        let work_w = (work_max_x - work_min_x).max(0.0);

        let mut targets = [(pet_cx_f, pet_cy_f); ACTIONS.len()];

        match side {
            RadialSide::Left | RadialSide::Right => {
                let dir = if side == RadialSide::Left { -1.0f32 } else { 1.0f32 };
                let near_x = pet_cx_f + dir * (pet_half_w + btn_r_base + 14.0 * d);
                let row_step = (btn_r_base * 2.40).ceil();
                let ov_top_bound = overlay_bottom_screen_y
                    .map(|y| (y as f32 + btn_r_base + 4.0 * d).max(work_min_y))
                    .unwrap_or(work_min_y);
                let avail_h = work_max_y - ov_top_bound;

                if overlay_bottom_screen_y.is_some() && avail_h < row_step * 2.1 {
                    // Horizontal 5-button strip shifted as a single rigid group into [work_min_x, work_max_x].
                    let cy = if ov_top_bound <= work_max_y {
                        (ov_top_bound + work_max_y) * 0.5
                    } else if bottom_occupied {
                        (pet_t as f32 - btn_r_base - 6.0 * d).clamp(work_min_y, work_max_y)
                    } else {
                        work_max_y
                    };
                    let gaps = (ACTIONS.len() - 1) as f32;
                    let base_step_x = (btn_r_base * 2.32).ceil();
                    let step_x = if work_w < base_step_x * gaps {
                        work_w / gaps
                    } else {
                        base_step_x
                    };
                    let strip_w = step_x * gaps;
                    let raw_strip_x = if dir > 0.0 { near_x } else { near_x - strip_w };
                    let strip_x = raw_strip_x.clamp(work_min_x, (work_max_x - strip_w).max(work_min_x));
                    for (i, target) in targets.iter_mut().enumerate() {
                        let tx = if dir > 0.0 {
                            strip_x + (i as f32) * step_x
                        } else {
                            strip_x + strip_w - (i as f32) * step_x
                        };
                        *target = (
                            tx.clamp(work_min_x, work_max_x),
                            cy.clamp(work_min_y, work_max_y),
                        );
                    }
                } else {
                    // Compact staggered 2-column side cluster shifted rigidly inside the work area
                    // while respecting both top overlays and bottom_occupied.
                    let eff_row_step = row_step.min(((work_max_y - work_min_y) * 0.5).max(0.0));
                    let row_half = eff_row_step * 0.5;
                    let col_step = (btn_r_base * 2.18).ceil().min(work_w);
                    let raw_left = if dir > 0.0 { near_x } else { near_x - col_step };
                    let block_left =
                        raw_left.clamp(work_min_x, (work_max_x - col_step).max(work_min_x));
                    let col0_x = if dir > 0.0 { block_left } else { block_left + col_step };
                    let col1_x = if dir > 0.0 { block_left + col_step } else { block_left };

                    let min_cy_work = work_min_y + eff_row_step;
                    let max_cy_work = (work_max_y - eff_row_step).max(min_cy_work);
                    let min_cy = (ov_top_bound + eff_row_step)
                        .max(min_cy_work)
                        .min(max_cy_work);
                    let max_cy = if bottom_occupied {
                        (pet_b as f32 - btn_r_base - eff_row_step)
                            .clamp(min_cy_work, max_cy_work)
                            .max(min_cy)
                    } else {
                        max_cy_work
                    };
                    let preferred_cy = if bottom_occupied {
                        pet_cy_f - 6.0 * d
                    } else {
                        pet_cy_f + 6.0 * d
                    };
                    let safe_cy = preferred_cy.clamp(min_cy, max_cy);
                    for (i, target) in targets.iter_mut().enumerate() {
                        let (tx, ty) = if i < 3 {
                            (col0_x, safe_cy + (i as f32 - 1.0) * eff_row_step)
                        } else {
                            (col1_x, safe_cy + if i == 3 { -row_half } else { row_half })
                        };
                        *target = (
                            tx.clamp(work_min_x, work_max_x),
                            ty.clamp(work_min_y, work_max_y),
                        );
                    }
                }
            }
            RadialSide::Top | RadialSide::Bottom => {
                // 5 buttons arranged symmetrically so every circle clears the pet's corners cleanly.
                let sin_outer = 60.0f32.to_radians().sin();
                let cos_outer = 60.0f32.to_radians().cos();
                let orbit_r = ((pet_half_h + btn_r_base + 12.0 * d)
                    .max((pet_half_w + btn_r_base + 10.0 * d) / sin_outer)
                    .max((pet_half_h + btn_r_base + 4.0 * d) / cos_outer.max(0.65)))
                .clamp(94.0 * d, 152.0 * d);
                let eff_rx = orbit_r.min((work_w * 0.5) / sin_outer);
                let center_deg: f32 = if side == RadialSide::Top { -90.0 } else { 90.0 };
                let offsets_deg: [f32; 5] = if side == RadialSide::Bottom {
                    [60., 30., 0., -30., -60.] // Keep left-to-right order visually
                } else {
                    [-60., -30., 0., 30., 60.]
                };
                let mut raw = [(pet_cx_f, pet_cy_f); ACTIONS.len()];
                let mut min_x = f32::INFINITY;
                let mut max_x = f32::NEG_INFINITY;
                let mut min_y = f32::INFINITY;
                let mut max_y = f32::NEG_INFINITY;
                for i in 0..ACTIONS.len() {
                    let angle = (center_deg + offsets_deg[i]).to_radians();
                    let px = pet_cx_f + angle.cos() * eff_rx;
                    let py = pet_cy_f + angle.sin() * orbit_r;
                    raw[i] = (px, py);
                    min_x = min_x.min(px);
                    max_x = max_x.max(px);
                    min_y = min_y.min(py);
                    max_y = max_y.max(py);
                }
                let shift_x = if min_x < work_min_x {
                    work_min_x - min_x
                } else if max_x > work_max_x {
                    work_max_x - max_x
                } else {
                    0.0
                };
                let shift_y = if min_y < work_min_y {
                    work_min_y - min_y
                } else if max_y > work_max_y {
                    work_max_y - max_y
                } else {
                    0.0
                };
                for i in 0..ACTIONS.len() {
                    targets[i] = (
                        (raw[i].0 + shift_x).clamp(work_min_x, work_max_x),
                        (raw[i].1 + shift_y).clamp(work_min_y, work_max_y),
                    );
                }
            }
        }

        targets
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
        bottom_occupied: bool,
        overlay_bottom_screen_y: Option<i32>,
    ) -> Result<(), String> {
        let (pet_cx, pet_cy, _pet_l, _pet_t, _pet_r, _pet_b) = pet_bounds;
        let d = dpi.max(1.0);

        if !self.side_locked
            || (top_occupied && self.side == RadialSide::Top)
            || (bottom_occupied && self.side == RadialSide::Bottom)
        {
            self.side = Self::pick_side(pet_bounds, wa, d, top_occupied, bottom_occupied);
            self.side_locked = true;
        }

        let btn_r_base = (19.0 * d).round();

        // 1. Compute final screen-space targets for all 5 buttons first so we can size
        //    a tight, side-specific layered surface (4-7x fewer pixels to clear & blit at 240 Hz!).
        let work_min_x = wa.work.x as f32 + btn_r_base + 6.0 * d;
        let work_max_x = ((wa.work.x + wa.work.w) as f32 - btn_r_base - 6.0 * d).max(work_min_x);
        let work_min_y = wa.work.y as f32 + btn_r_base + 6.0 * d;
        let work_max_y = ((wa.work.y + wa.work.h) as f32 - btn_r_base - 6.0 * d).max(work_min_y);

        let pet_cx_f = pet_cx as f32;
        let pet_cy_f = pet_cy as f32;
        let targets_screen = Self::compute_targets(
            self.side,
            pet_bounds,
            wa,
            d,
            btn_r_base,
            bottom_occupied,
            overlay_bottom_screen_y,
        );

        // 2. Compute tight side-specific window bounds covering button travel + hover + tooltip
        let mut bb_min_x = f32::INFINITY;
        let mut bb_max_x = f32::NEG_INFINITY;
        let mut bb_min_y = f32::INFINITY;
        let mut bb_max_y = f32::NEG_INFINITY;
        for &(tx_s, ty_s) in &targets_screen {
            for pop in [0.35_f32, 1.0_f32, 1.04_f32] {
                let px = (pet_cx_f + (tx_s - pet_cx_f) * pop).clamp(work_min_x, work_max_x);
                let py = (pet_cy_f + (ty_s - pet_cy_f) * pop).clamp(work_min_y, work_max_y);
                bb_min_x = bb_min_x.min(px);
                bb_max_x = bb_max_x.max(px);
                bb_min_y = bb_min_y.min(py);
                bb_max_y = bb_max_y.max(py);
            }
        }
        let pad_r = btn_r_base * 1.25 + 6.0 * d;
        let pad_l = match self.side {
            RadialSide::Left => pad_r + 124.0 * d,
            RadialSide::Top | RadialSide::Bottom => pad_r.max(76.0 * d),
            RadialSide::Right => pad_r,
        };
        let pad_r_side = match self.side {
            RadialSide::Right => pad_r + 124.0 * d,
            RadialSide::Top | RadialSide::Bottom => pad_r.max(76.0 * d),
            RadialSide::Left => pad_r,
        };
        let pad_t = match self.side {
            RadialSide::Top => pad_r + 36.0 * d,
            _ => pad_r + 34.0 * d,
        };
        let pad_b = match self.side {
            RadialSide::Bottom => pad_r + 36.0 * d,
            _ => pad_r + 10.0 * d,
        };

        let mon_l = wa.monitor.x as f32;
        let mon_t = wa.monitor.y as f32;
        let mon_r = (wa.monitor.x + wa.monitor.w) as f32;
        let mon_b = (wa.monitor.y + wa.monitor.h) as f32;

        let rect_l = (bb_min_x - pad_l).clamp(mon_l, mon_r);
        let rect_r = (bb_max_x + pad_r_side).clamp(rect_l, mon_r);
        let rect_t = (bb_min_y - pad_t).clamp(mon_t, mon_b);
        let rect_b = (bb_max_y + pad_b).clamp(rect_t, mon_b);

        let min_dim = ((btn_r_base + 6.0 * d) * 2.0).ceil() as i32 + 2;
        let sw = (rect_r.ceil() as i32 - rect_l.floor() as i32).max(120.max(min_dim));
        let sh = (rect_b.ceil() as i32 - rect_t.floor() as i32).max(100.max(min_dim));
        let min_wx = wa.monitor.x;
        let max_wx = (wa.monitor.x + wa.monitor.w - sw).max(min_wx);
        let min_wy = wa.monitor.y;
        let max_wy = (wa.monitor.y + wa.monitor.h - sh).max(min_wy);
        self.win_x = (rect_l.floor() as i32).clamp(min_wx, max_wx);
        self.win_y = (rect_t.floor() as i32).clamp(min_wy, max_wy);
        self.win_w = sw;
        self.win_h = sh;

        surf.resize_if_needed(ctx, sw, sh)?;
        surf.begin_draw();
        self.hits.clear();

        let origin_x = (pet_cx - self.win_x) as f32;
        let origin_y = (pet_cy - self.win_y) as f32;

        // Compute work-area bounds in window-local coordinates
        let pad_local = btn_r_base + 6.0 * d;
        let max_surf_x = (sw as f32 - pad_local).max(pad_local);
        let max_surf_y = (sh as f32 - pad_local).max(pad_local);
        let min_local_x = ((wa.work.x - self.win_x) as f32 + pad_local).clamp(pad_local, max_surf_x);
        let max_local_x =
            (((wa.work.x + wa.work.w) - self.win_x) as f32 - pad_local).clamp(min_local_x, max_surf_x);
        let min_local_y = ((wa.work.y - self.win_y) as f32 + pad_local).clamp(pad_local, max_surf_y);
        let max_local_y =
            (((wa.work.y + wa.work.h) - self.win_y) as f32 - pad_local).clamp(min_local_y, max_surf_y);

        let mut best_tip: Option<(f32, f32, f32, RadialAction)> = None;

        for (i, &action) in ACTIONS.iter().enumerate() {
            let (ease, alpha) = if self.opening {
                // Silky staggered wave pop-out with gentle 3.5% spring settle; reaches t == 1.0 at progress == 1.0.
                let t = button_stagger_t(true, self.progress, i);
                if t <= 0.005 {
                    continue;
                }
                let inv = t - 1.0;
                let ease = (1.0 + 1.35 * inv * inv * inv + 0.35 * inv * inv).clamp(0.0, 1.04);
                (ease, smoothstep(t))
            } else {
                // Clean monotonic collapse with zero reverse-overshoot bump
                let t = button_stagger_t(false, self.progress, i);
                if t <= 0.005 {
                    continue;
                }
                let s = smoothstep(t);
                (s, s)
            };

            let target_x = targets_screen[i].0 - self.win_x as f32;
            let target_y = targets_screen[i].1 - self.win_y as f32;

            let pop = 0.35 + 0.65 * ease;
            let bx = (origin_x + (target_x - origin_x) * pop).clamp(min_local_x, max_local_x);
            let by = (origin_y + (target_y - origin_y) * pop).clamp(min_local_y, max_local_y);

            let hover_ease = smoothstep(self.hover_progress[i]);
            let press_ease = smoothstep(self.press_progress[i]);
            let r = btn_r_base * (0.65 + 0.35 * ease) * self.button_scale(i);

            let (base_fill, hov_fill, base_border, hov_border, icon_col) = match action {
                RadialAction::Reminder => (
                    ColorF::rgb(223, 115, 41),
                    ColorF::rgb(245, 146, 68),
                    ColorF::rgb(255, 214, 129),
                    ColorF::rgb(255, 236, 179),
                    ColorF::rgb(255, 255, 255),
                ),
                RadialAction::Screenshot => (
                    ColorF::rgb(56, 189, 248),
                    ColorF::rgb(102, 206, 252),
                    ColorF::rgb(186, 230, 253),
                    ColorF::rgb(224, 242, 254),
                    ColorF::rgb(255, 255, 255),
                ),
                RadialAction::ToggleMonitor => {
                    if sys_monitor_on {
                        (
                            ColorF::rgb(34, 197, 94),
                            ColorF::rgb(74, 222, 128),
                            ColorF::rgb(187, 247, 208),
                            ColorF::rgb(220, 252, 231),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            ColorF::rgb(24, 34, 52),
                            ColorF::rgb(45, 59, 82),
                            ColorF::rgb(71, 85, 105),
                            ColorF::rgb(125, 211, 252),
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
                RadialAction::ToggleDock => {
                    if dock_on {
                        (
                            ColorF::rgb(139, 92, 246),
                            ColorF::rgb(167, 139, 250),
                            ColorF::rgb(221, 214, 254),
                            ColorF::rgb(237, 233, 254),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            ColorF::rgb(24, 34, 52),
                            ColorF::rgb(45, 59, 82),
                            ColorF::rgb(71, 85, 105),
                            ColorF::rgb(125, 211, 252),
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
                RadialAction::AwayBreak => {
                    if away_on {
                        (
                            ColorF::rgb(245, 158, 11),
                            ColorF::rgb(251, 191, 36),
                            ColorF::rgb(254, 243, 199),
                            ColorF::rgb(255, 251, 235),
                            ColorF::rgb(255, 255, 255),
                        )
                    } else {
                        (
                            ColorF::rgb(24, 34, 52),
                            ColorF::rgb(45, 59, 82),
                            ColorF::rgb(71, 85, 105),
                            ColorF::rgb(251, 191, 36),
                            ColorF::rgb(203, 213, 225),
                        )
                    }
                }
            };

            let fill = lerp_color(
                lerp_color(base_fill, hov_fill, hover_ease),
                ColorF::rgb(15, 23, 42),
                press_ease * 0.18,
            );
            let border_col = lerp_color(base_border, hov_border, hover_ease);
            let with_a = |c: ColorF, mul: f32| ColorF { a: c.a * alpha * mul, ..c };

            let shadow_dy = (2.0 + 1.2 * hover_ease - 1.0 * press_ease) * d;
            let shadow_a = (82.0 + 28.0 * hover_ease).round() as u8;
            let border_a = 0.55 + 0.43 * hover_ease;

            // Soft subtle rim shadow + crisp outer dark ring for contrast on any wallpaper
            surf.fill_circle(bx, by + shadow_dy, r + 1.0 * d, with_a(ColorF::rgba(0, 0, 0, shadow_a), 1.0));
            surf.fill_circle(bx, by, r + 1.5 * d, with_a(ColorF::rgb(7, 11, 19), 0.92));
            surf.fill_circle(bx, by, r, with_a(fill, 1.0));
            surf.stroke_circle(bx, by, r - 0.75 * d, 1.5 * d, with_a(border_col, border_a));

            // Crisp vector icon inside the circle
            draw_radial_icon(ctx, surf, action, bx, by, r * 0.56, with_a(icon_col, 1.0), d);

            self.hits.push(RadialHit {
                cx: bx,
                cy: by,
                radius: btn_r_base * 1.15,
                action,
            });

            if self.hover_progress[i] > 0.04 && self.progress > 0.45
                && best_tip.is_none_or(|(_, _, prev_t, _)| self.hover_progress[i] > prev_t) {
                    best_tip = Some((bx, by, self.hover_progress[i], action));
                }
        }

        // Cap every button hit radius by half the minimum pairwise center distance (0.48x)
        // so adjacent hit circles never overlap even in compact or narrow-monitor layouts.
        if self.hits.len() >= 2 {
            let mut min_center_dist = f32::INFINITY;
            for i in 0..self.hits.len() {
                for j in (i + 1)..self.hits.len() {
                    let dist = (self.hits[i].cx - self.hits[j].cx)
                        .hypot(self.hits[i].cy - self.hits[j].cy);
                    min_center_dist = min_center_dist.min(dist);
                }
            }
            let max_hit_r = (min_center_dist * 0.48).max(0.0);
            for h in &mut self.hits {
                h.radius = h.radius.min(max_hit_r);
            }
        }

        // Crisp tooltip pill with smooth alpha fade & subtle slide-in for the active hovered button
        if let Some((bx, by, hov_t, action)) = best_tip {
            let tip_alpha =
                smoothstep(hov_t) * ((self.progress - 0.45) / 0.35).clamp(0.0, 1.0);
            if tip_alpha > 0.01 {
                let label = match action {
                    RadialAction::Reminder => i18n::tr(lang, "Напомнить", "Reminder").into(),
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
                if let Ok(fmt) = ctx.make_text_format("Consolas", 11.5 * d, true, false, TextAlign::Center, true, false) {
                    let tw = ctx.measure_text(&label, &fmt, 220.0 * d, 22.0 * d).0;
                    let pw = (tw + 16.0 * d).ceil();
                    let ph = (22.0 * d).round();
                    let b15 = (1.5 * d).round().max(1.0);
                    let slide = 4.0 * d * (1.0 - tip_alpha);
                    let tip_min_x = ((wa.work.x - self.win_x) as f32 + 4.0 * d).max(4.0 * d);
                    let tip_max_x = (((wa.work.x + wa.work.w) - self.win_x) as f32 - pw - 4.0 * d)
                        .min(sw as f32 - pw - 4.0 * d)
                        .max(tip_min_x);
                    let tip_min_y = ((wa.work.y - self.win_y) as f32 + 4.0 * d).max(4.0 * d);
                    let tip_max_y = (((wa.work.y + wa.work.h) - self.win_y) as f32 - ph - 4.0 * d)
                        .min(sh as f32 - ph - 4.0 * d)
                        .max(tip_min_y);
                    let (mut tx, mut ty) = match self.side {
                        RadialSide::Top => {
                            let above = by - btn_r_base - ph - 8.0 * d;
                            let y = if above < tip_min_y {
                                by + btn_r_base + 8.0 * d - slide
                            } else {
                                above + slide
                            };
                            (bx - pw * 0.5, y)
                        }
                        RadialSide::Bottom => {
                            let below = by + btn_r_base + 8.0 * d;
                            let y = if below > tip_max_y {
                                by - btn_r_base - ph - 8.0 * d + slide
                            } else {
                                below - slide
                            };
                            (bx - pw * 0.5, y)
                        }
                        RadialSide::Left => {
                            let left = bx - btn_r_base - pw - 8.0 * d;
                            if left < tip_min_x {
                                let above = by - btn_r_base - ph - 8.0 * d;
                                let y = if above < tip_min_y {
                                    by + btn_r_base + 8.0 * d - slide
                                } else {
                                    above + slide
                                };
                                (bx - pw * 0.5, y)
                            } else {
                                (left + slide, by - ph * 0.5)
                            }
                        }
                        RadialSide::Right => {
                            let right = bx + btn_r_base + 8.0 * d;
                            if right > tip_max_x {
                                let above = by - btn_r_base - ph - 8.0 * d;
                                let y = if above < tip_min_y {
                                    by + btn_r_base + 8.0 * d - slide
                                } else {
                                    above + slide
                                };
                                (bx - pw * 0.5, y)
                            } else {
                                (right - slide, by - ph * 0.5)
                            }
                        }
                    };
                    tx = tx.clamp(tip_min_x, tip_max_x).round();
                    ty = ty.clamp(tip_min_y, tip_max_y).round();
                    let bg_c = ColorF {
                        a: (242.0 / 255.0) * tip_alpha,
                        ..ColorF::rgb(16, 22, 36)
                    };
                    let bdr_c = ColorF {
                        a: tip_alpha,
                        ..ColorF::rgb(56, 189, 248)
                    };
                    let txt_c = ColorF {
                        a: tip_alpha,
                        ..ColorF::rgb(241, 245, 249)
                    };
                    surf.fill_rounded_rect(tx, ty, pw, ph, 6.0 * d, bg_c);
                    surf.stroke_rounded_rect(tx, ty, pw, ph, 6.0 * d, b15, bdr_c);
                    surf.draw_text(&label, &fmt, tx, ty, pw, ph, txt_c);
                }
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
        RadialAction::Reminder => {
            surf.stroke_circle(cx, cy, s * 0.72, sw, col);
            surf.draw_line(cx, cy, cx, cy - s * 0.5, sw, col);
            surf.draw_line(cx, cy, cx + s * 0.4, cy, sw, col);
            for side in [-1., 1.] {
                surf.fill_rect(cx + side * s * 0.72 - sw, cy - s, sw * 2., sw * 2., col)
            }
        }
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

#[test]
fn hover_grows_and_shrinks_smoothly_even_when_switching_buttons() {
    let mut menu = RadialMenuState::default();
    menu.step(true, 0.25);
    assert!(!menu.is_animating(true));
    menu.hovered_action = Some(ACTIONS[0]);
    assert!(menu.hover_animating());
    assert!(menu.is_animating(true));
    menu.step(true, 0.06);
    let half = menu.hover_scale(0);
    assert!(half > 1.0 && half < 1.14);
    menu.step(true, 0.06);
    assert!((menu.hover_scale(0) - 1.14).abs() < 0.001);
    assert!(!menu.hover_animating());
    menu.hovered_action = Some(ACTIONS[1]);
    menu.step(true, 0.06);
    assert!((menu.hover_scale(0) - half).abs() < 0.001);
    assert!((menu.hover_scale(1) - half).abs() < 0.001);
    menu.hovered_action = None;
    menu.step(true, 0.06);
    assert!(!menu.hover_animating());
    assert_eq!(menu.hover_scale(1), 1.0);
    // Press animation shrinks smoothly and recovers on release
    menu.pressed_action = Some(ACTIONS[2]);
    assert!(menu.press_animating());
    menu.step(true, 0.05);
    assert!(menu.button_scale(2) < 1.0);
    menu.reset();
    assert_eq!(menu.hover_scale(2), 1.0);
    assert!(!menu.press_animating());
}

#[test]
fn tight_surface_is_compact_and_keeps_open_works_on_all_four_sides() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 160, 120).unwrap();
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: area,
    };
    let pet_bounds = (960, 520, 900, 440, 1020, 600);

    for side in [RadialSide::Top, RadialSide::Bottom, RadialSide::Left, RadialSide::Right] {
        let mut menu = RadialMenuState {
            side,
            side_locked: true,
            opening: true,
            progress: 1.0,
            ..Default::default()
        };
        menu.hovered_action = Some(ACTIONS[2]);
        menu.hover_progress[2] = 1.0;
        menu.render(
            &ctx,
            &mut surf,
            pet_bounds,
            wa,
            1.0,
            Lang::En,
            false,
            false,
            false,
            false,
            false,
            None,
        )
        .unwrap();
        let _ = surf.end_draw_to_dib();
        assert_eq!(menu.hits.len(), 5);
        // Compact side-specific surface must be well under half the old 602x602 (362,404 px) square
        let pixels = (menu.win_w as usize) * (menu.win_h as usize);
        assert!(
            pixels < 180_000,
            "{side:?} surface {}x{} ({pixels} px) must stay compact",
            menu.win_w,
            menu.win_h
        );
        for (i, h) in menu.hits.iter().enumerate() {
            assert!(
                h.cx - 19.0 >= 0.0 && h.cx + 19.0 <= menu.win_w as f32,
                "{side:?} button {i} clipped horizontally"
            );
            assert!(
                h.cy - 19.0 >= 0.0 && h.cy + 19.0 <= menu.win_h as f32,
                "{side:?} button {i} clipped vertically"
            );
            // Midpoint between pet center and button must stay inside keeps_open bridge!
            let bx = menu.win_x + h.cx.round() as i32;
            let by = menu.win_y + h.cy.round() as i32;
            let mid = ((pet_bounds.0 + bx) / 2, (pet_bounds.1 + by) / 2);
            assert!(
                menu.keeps_open(mid, pet_bounds, 1.0),
                "{side:?} bridge midpoint {mid:?} to button {i} must keep radial open"
            );
        }
    }
}

#[test]
fn closing_animation_is_strictly_monotonic_with_zero_overshoot() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 160, 120).unwrap();
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor: area, work: area };
    let pet = (960, 520, 900, 440, 1020, 600);
    let mut menu = RadialMenuState {
        side: RadialSide::Top,
        side_locked: true,
        opening: true,
        progress: 1.0,
        ..Default::default()
    };
    menu.render(&ctx, &mut surf, pet, wa, 1.0, Lang::En, false, false, false, false, false, None).unwrap();
    let _ = surf.end_draw_to_dib();
    let mut prev_dist: f32 = (menu.win_x as f32 + menu.hits[2].cx - pet.0 as f32)
        .hypot(menu.win_y as f32 + menu.hits[2].cy - pet.1 as f32);

    // Step closing at 240 Hz (4.167 ms per frame): distance from pet must never increase!
    for _ in 0..30 {
        menu.step(false, 1.0 / 240.0);
        if menu.progress <= 0.001 {
            break;
        }
        menu.render(&ctx, &mut surf, pet, wa, 1.0, Lang::En, false, false, false, false, false, None).unwrap();
        let _ = surf.end_draw_to_dib();
        if let Some(h) = menu.hits.iter().find(|h| h.action == ACTIONS[2]) {
            let d = (menu.win_x as f32 + h.cx - pet.0 as f32)
                .hypot(menu.win_y as f32 + h.cy - pet.1 as f32);
            assert!(
                d <= prev_dist + 0.01,
                "closing must never overshoot outward: prev={prev_dist:.2}, now={d:.2}"
            );
            prev_dist = d;
        }
    }
}

#[test]
fn rejects_stale_mouse_release() {
    let mut menu = RadialMenuState::default();
    let action = Some(RadialAction::Reminder);
    assert_eq!(menu.release(action), None);
    menu.pressed_action = action;
    menu.step(false, 0.2);
    assert_eq!(menu.release(action), None);
    menu.pressed_action = action;
    assert_eq!(menu.release(Some(RadialAction::Screenshot)), None);
    menu.pressed_action = action;
    assert_eq!(menu.release(action), action);
    assert_eq!(menu.release(action), None);
}

#[test]
fn side_layout_uses_two_columns_and_clears_persistent_overlay_above() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 320, 320).unwrap();
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea { monitor: area, work: area };
    let pet_bounds = (960, 700, 900, 620, 1020, 780);
    let overlay_bottom = 660;

    for side in [RadialSide::Left, RadialSide::Right] {
        let mut menu = RadialMenuState {
            side,
            side_locked: true,
            progress: 1.0,
            ..Default::default()
        };
        menu.render(
            &ctx,
            &mut surf,
            pet_bounds,
            wa,
            1.0,
            Lang::Ru,
            false,
            false,
            false,
            true,
            false,
            Some(overlay_bottom),
        )
        .unwrap();
        let _ = surf.end_draw_to_dib();
        assert_eq!(menu.hits.len(), 5);

        // Distinct rounded X coordinates must be at most 2 columns (3 inner + 2 outer)
        let mut cols: Vec<i32> = menu.hits.iter().map(|h| h.cx.round() as i32).collect();
        cols.sort_unstable();
        cols.dedup_by(|a, b| (*a - *b).abs() <= 2);
        assert_eq!(cols.len(), 2, "{side:?} must lay out 5 buttons in 2 columns, got {cols:?}");

        // No overlapping buttons
        for (i, a) in menu.hits.iter().enumerate() {
            for b in &menu.hits[..i] {
                assert!(
                    (a.cx - b.cx).hypot(a.cy - b.cy) >= a.radius + b.radius - 0.5,
                    "{side:?} buttons {i} overlap"
                );
            }
            // Top edge of every button must clear overlay_bottom_screen_y
            let top_screen = menu.win_y as f32 + a.cy - 19.0;
            assert!(
                top_screen >= overlay_bottom as f32,
                "{side:?} button top ({top_screen}) overlapped persistent overlay bottom ({overlay_bottom})"
            );
        }
    }
}

#[test]
fn taskbar_docked_pet_with_mini_player_uses_horizontal_strip_with_zero_overlap() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 320, 320).unwrap();
    let area = crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
    let wa = MonitorWorkArea {
        monitor: crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1080 },
        work: area,
    };

    // Bottom-right taskbar-docked pet + Mini-Player rect right above its head
    let cases = [
        (
            RadialSide::Left,
            (1855, 995, 1805, 950, 1905, 1040),
            (1680.0f32, 892.0f32, 1912.0f32, 958.0f32),
            964,
        ),
        (
            RadialSide::Right,
            (65, 995, 15, 950, 115, 1040),
            (8.0f32, 892.0f32, 240.0f32, 958.0f32),
            964,
        ),
    ];

    for (expected_side, pet_bounds, (mp_l, mp_t, mp_r, mp_b), ov_bot) in cases {
        let mut menu = RadialMenuState {
            progress: 1.0,
            ..Default::default()
        };
        menu.render(
            &ctx,
            &mut surf,
            pet_bounds,
            wa,
            1.0,
            Lang::En,
            false,
            true,
            false,
            true,
            false,
            Some(ov_bot),
        )
        .unwrap();
        let _ = surf.end_draw_to_dib();
        assert_eq!(menu.side, expected_side);
        assert_eq!(menu.hits.len(), 5);

        let y0 = menu.hits[0].cy;
        for (i, h) in menu.hits.iter().enumerate() {
            assert!(
                (h.cy - y0).abs() <= 1.0,
                "{expected_side:?} button {i} must lie on the same horizontal row"
            );
            assert!(
                h.cx - h.radius >= 0.0 && h.cx + h.radius <= menu.win_w as f32,
                "{expected_side:?} button {i} clipped horizontally outside surface"
            );
            let bx = menu.win_x as f32 + h.cx;
            let by = menu.win_y as f32 + h.cy;
            let closest_x = bx.clamp(mp_l, mp_r);
            let closest_y = by.clamp(mp_t, mp_b);
            let dist = (bx - closest_x).hypot(by - closest_y);
            assert!(
                dist >= h.radius,
                "{expected_side:?} button {i} intersects Mini-Player (dist={dist:.1}, r={:.1})",
                h.radius
            );
            assert!(
                by + h.radius <= 1040.0,
                "{expected_side:?} button {i} exceeds work_bottom (bottom={:.1})",
                by + h.radius
            );
            for (j, prev) in menu.hits[..i].iter().enumerate() {
                assert!(
                    (h.cx - prev.cx).hypot(h.cy - prev.cy) >= h.radius + prev.radius - 0.5,
                    "{expected_side:?} buttons {i} and {j} overlap"
                );
            }
        }
    }
}

#[test]
fn progress_one_reaches_full_targets_and_zero_hit_overlap_across_layouts() {
    #[cfg(windows)]
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    // 1. Stagger math must reach t == 1.0 for every button at progress == 1.0.
    for i in 0..ACTIONS.len() {
        assert!((button_stagger_t(true, 1.0, i) - 1.0).abs() < 1e-6);
        assert!((button_stagger_t(false, 1.0, i) - 1.0).abs() < 1e-6);
    }

    let ctx = D2dContext::new().unwrap();
    let mut surf = LayeredSurface::new(&ctx, 320, 320).unwrap();

    // 2. Verify Arc, Strip, bottom_occupied, ov_top_bound > work_max_y, and narrow monitor layouts:
    //    all 5 buttons land at 100% target positions and have strictly disjoint hit circles.
    type RadialScenario<'a> = (
        &'a str,
        RadialSide,
        (i32, i32, i32, i32, i32, i32),
        crate::win_monitor::MonitorRect,
        bool,
        bool,
        Option<i32>,
    );
    let scenarios: Vec<RadialScenario<'_>> = vec![
        (
            "top_arc_standard",
            RadialSide::Top,
            (960, 520, 900, 440, 1020, 600),
            crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
            false,
            false,
            None,
        ),
        (
            "bottom_arc_standard",
            RadialSide::Bottom,
            (960, 200, 900, 120, 1020, 280),
            crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
            true,
            false,
            None,
        ),
        (
            "left_bottom_occupied",
            RadialSide::Left,
            (960, 520, 900, 440, 1020, 600),
            crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
            false,
            true,
            None,
        ),
        (
            "narrow_monitor_strip",
            RadialSide::Left,
            (220, 220, 170, 175, 270, 265),
            crate::win_monitor::MonitorRect { x: 0, y: 0, w: 280, h: 280 },
            true,
            false,
            Some(220),
        ),
        (
            "ov_top_bound_exceeds_work_max_y",
            RadialSide::Left,
            (1855, 995, 1805, 950, 1905, 1040),
            crate::win_monitor::MonitorRect { x: 0, y: 0, w: 1920, h: 1040 },
            true,
            false,
            Some(1015),
        ),
    ];

    for (name, side, pet, rect, top_occ, bot_occ, ov_bot) in scenarios {
        let wa = MonitorWorkArea { monitor: rect, work: rect };
        let mut menu = RadialMenuState {
            side,
            side_locked: true,
            opening: true,
            progress: 1.0,
            ..Default::default()
        };
        let expected_targets = RadialMenuState::compute_targets(
            side,
            pet,
            wa,
            1.0,
            19.0,
            bot_occ,
            ov_bot,
        );
        menu.render(
            &ctx,
            &mut surf,
            pet,
            wa,
            1.0,
            Lang::En,
            false,
            false,
            false,
            top_occ,
            bot_occ,
            ov_bot,
        )
        .unwrap();
        let _ = surf.end_draw_to_dib();
        assert_eq!(menu.hits.len(), 5, "{name}: expected 5 hits");

        for (i, h) in menu.hits.iter().enumerate() {
            let sx = menu.win_x as f32 + h.cx;
            let sy = menu.win_y as f32 + h.cy;
            assert!(
                (sx - expected_targets[i].0).abs() <= 0.5 && (sy - expected_targets[i].1).abs() <= 0.5,
                "{name}: button {i} at ({sx:.1}, {sy:.1}) did not reach 100% target ({:.1}, {:.1})",
                expected_targets[i].0,
                expected_targets[i].1
            );
            assert!(
                sx >= rect.x as f32 && sx <= (rect.x + rect.w) as f32
                    && sy >= rect.y as f32 && sy <= (rect.y + rect.h) as f32,
                "{name}: button {i} ({sx:.1}, {sy:.1}) outside visible work area"
            );
            for (j, prev) in menu.hits[..i].iter().enumerate() {
                let dist = (h.cx - prev.cx).hypot(h.cy - prev.cy);
                assert!(
                    dist > h.radius + prev.radius,
                    "{name}: hit circles {i} and {j} overlap (dist={dist:.2}, sum_r={:.2})",
                    h.radius + prev.radius
                );
            }
        }
        if name == "left_bottom_occupied" {
            for (i, h) in menu.hits.iter().enumerate() {
                let bottom_screen = menu.win_y as f32 + h.cy + 19.0;
                assert!(
                    bottom_screen <= pet.5 as f32 + 0.5,
                    "{name}: button {i} bottom ({bottom_screen:.1}) encroached below pet bottom ({})",
                    pet.5
                );
            }
        }
    }
}

#[test]
fn static_open_radial_step_returns_false_once_settled() {
    let mut menu = RadialMenuState::default();
    let mut opened_steps = 0;
    while menu.step(true, 0.04) {
        opened_steps += 1;
        assert!(opened_steps < 50, "opening radial must settle");
    }
    assert!((menu.progress - 1.0).abs() < 1e-6);
    assert!(opened_steps > 0);
    // Subsequent ticks while static open with no hover/press transitions must not force redraws.
    assert!(!menu.step(true, 0.04));
    assert!(!menu.step(true, 0.04));

    // Tiny final snap into 1.0 must still return true, then false on the next tick.
    menu.progress = 0.9998;
    assert!(menu.step(true, 0.04), "final snap to 1.0 must report changed");
    assert!(!menu.step(true, 0.04), "settled at 1.0 must report unchanged");

    // Hover and press transitions return true while animating, then false once settled.
    menu.hovered_action = Some(RadialAction::Screenshot);
    let mut hover_steps = 0;
    while menu.step(true, 0.04) {
        hover_steps += 1;
        assert!(hover_steps < 50, "hover transition must settle");
    }
    assert!(hover_steps > 0);
    assert!(!menu.step(true, 0.04));

    menu.pressed_action = Some(RadialAction::Screenshot);
    let mut press_steps = 0;
    while menu.step(true, 0.04) {
        press_steps += 1;
        assert!(press_steps < 50, "press transition must settle");
    }
    assert!(press_steps > 0);
    assert!(!menu.step(true, 0.04));

    // Closing returns true until snapping to 0.0, then false.
    let mut close_steps = 0;
    while menu.step(false, 0.04) {
        close_steps += 1;
        assert!(close_steps < 50, "closing radial must settle");
    }
    assert!(close_steps > 0);
    assert_eq!(menu.progress, 0.0);
    assert!(!menu.step(false, 0.04));
}
