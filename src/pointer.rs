use crate::{
    achievements,
    companion::{self, CompanionState, HubResizeDir},
    daily_stats::local_date_key,
    i18n, skin_engine,
    win_monitor::MonitorWorkArea,
};
use std::time::{Duration, Instant};
impl CompanionState {
    pub fn pointer_motion(&mut self, cursor: (i32, i32)) -> bool {
        // Active Pixel Hub resize drag
        if let Some(dir) = self.hub_resizing {
            let cur = cursor;
            let d = self.dpi_scale.max(1.0);
            let dx = (cur.0 - self.hub_resize_start_cursor.0) as f32 / d;
            let dy = (cur.1 - self.hub_resize_start_cursor.1) as f32 / d;
            let (sw, sh) = self.hub_resize_start_size;
            let mut next_w = sw as f32;
            let mut next_h = sh as f32;
            match dir {
                HubResizeDir::W => next_w -= dx,
                HubResizeDir::E => next_w += dx,
                HubResizeDir::N => next_h -= dy,
                HubResizeDir::NW => {
                    next_w -= dx;
                    next_h -= dy;
                }
                HubResizeDir::NE => {
                    next_w += dx;
                    next_h -= dy;
                }
                HubResizeDir::SW => {
                    next_w -= dx;
                    next_h += dy;
                }
                HubResizeDir::SE => {
                    next_w += dx;
                    next_h += dy;
                }
            }
            let max_w = ((self.win_w as f32 / d) * 0.96).floor().clamp(236.0, 680.0);
            let max_h = ((self.win_h as f32 / d) * 0.66).floor().clamp(180.0, 480.0);
            self.settings.hub_width = Some(next_w.round().clamp(236.0, max_w) as u32);
            self.settings.hub_height = Some(next_h.round().clamp(180.0, max_h) as u32);
            self.needs_redraw = true;
            return true;
        }

        if self.dragging {
            let cur = cursor;
            let wa = crate::win_monitor::get_monitor_work_area_for_point(cur.0, cur.1);
            let dx = cur.0 - self.drag_start_cursor.0;
            let dy = cur.1 - self.drag_start_cursor.1;
            if (dx as f32).hypot(dy as f32) > 4.0 {
                self.drag_moved = true;
            }
            if let Some(side) = self.stuck_wall {
                let d = self.dpi_scale.max(1.0);
                let total_dist = (dx as f32).hypot(dy as f32);
                let pull_away = match side {
                    skin_engine::WallStickSide::Left => (dx as f32).max(0.0),
                    skin_engine::WallStickSide::Right => (-dx as f32).max(0.0),
                    skin_engine::WallStickSide::Top => (dy as f32).max(0.0),
                };
                let effective_pull = pull_away.max(total_dist * 0.65);
                let peel_threshold = 44.0 * d;
                if effective_pull >= peel_threshold {
                    // Peeled off the screen edge!
                    self.stuck_wall = None;
                    self.stuck_pull = 0.0;
                    let (min_x, max_x, min_y, max_y) = self.drag_bounds(wa);
                    self.win_x = self.win_x.clamp(min_x, max_x);
                    self.win_y = self.win_y.clamp(min_y, max_y);
                    self.drag_start_cursor = cur;
                    self.drag_start_win = (self.win_x, self.win_y);
                    self.drag_samples.clear();
                    self.drag_samples.push_back((Instant::now(), cur.0, cur.1));
                    self.play_sfx(crate::sound::SoundKind::SlimePeel);
                    self.spawn_particle("💧", crate::d2d::ColorF::rgb(74, 222, 128));
                    self.spawn_particle("✦", crate::d2d::ColorF::rgb(134, 239, 172));
                    self.set_mood(skin_engine::CompanionMood::Surprised, 900);
                } else {
                    let t = (effective_pull / peel_threshold).clamp(0.0, 1.0);
                    self.stuck_pull = t;
                    let stretch_px = self.wall_stick_stretch_px(t);
                    let (ax, ay) = self.stuck_anchor_win;
                    match side {
                        skin_engine::WallStickSide::Left => {
                            self.win_x = ax + stretch_px;
                            self.win_y = ay + (dy as f32 * 0.14).clamp(-10.0 * d, 10.0 * d).round() as i32;
                        }
                        skin_engine::WallStickSide::Right => {
                            self.win_x = ax - stretch_px;
                            self.win_y = ay + (dy as f32 * 0.14).clamp(-10.0 * d, 10.0 * d).round() as i32;
                        }
                        skin_engine::WallStickSide::Top => {
                            self.win_x = ax + (dx as f32 * 0.14).clamp(-10.0 * d, 10.0 * d).round() as i32;
                            self.win_y = ay + stretch_px;
                        }
                    }
                }
                self.needs_redraw = true;
                self.hud_needs_redraw = true;
                return true;
            }
            let (min_x, max_x, min_y, max_y) = self.drag_bounds(wa);
            self.win_x = (self.drag_start_win.0 + dx).clamp(min_x, max_x);
            self.win_y = (self.drag_start_win.1 + dy).clamp(min_y, max_y);

            // Track shake velocity for dizzy easter egg & throw velocity
            let now = Instant::now();
            if let Some(&(_, px, _)) = self.drag_samples.back() {
                let step_dx = (cur.0 - px) as f32;
                if step_dx.abs() > 14.0 {
                    self.shake_accum += step_dx.abs();
                    if self.shake_accum > 420.0 {
                        self.shake_accum = 0.0;
                        self.drag_dizzy_triggered = true;
                        let newly = achievements::record_dizzy(&mut self.achievements);
                        self.handle_achievement_unlocks(newly);
                        self.set_mood(skin_engine::CompanionMood::Dizzy, 4000);
                    }
                }
            }
            self.drag_samples.push_back((now, cur.0, cur.1));
            while self.drag_samples.len() > 2
                && now.duration_since(self.drag_samples.front().unwrap().0)
                    > Duration::from_millis(95)
            {
                self.drag_samples.pop_front();
            }

            self.needs_redraw = true;
            self.hud_needs_redraw = true;
            return true;
        }

        false
    }
    pub fn finish_drag(&mut self, wa: MonitorWorkArea) {
        if self.stuck_wall.is_some() {
            // Released before peeling all the way off -> spring back onto the slime!
            self.stuck_pull = 0.0;
            self.win_x = self.stuck_anchor_win.0;
            self.win_y = self.stuck_anchor_win.1;
            self.drag_samples.clear();
            self.needs_redraw = true;
            self.hud_needs_redraw = true;
            return;
        }
        let moved_dist = ((self.win_x - self.drag_start_win.0) as f32)
            .hypot((self.win_y - self.drag_start_win.1) as f32);

        if self.settings.dock_to_taskbar {
            // Exact v1.8.2 velocity calculation (physical px/sec over 95ms window)
            let now_up = Instant::now();
            let mut vx = 0.0f32;
            let mut vy = 0.0f32;
            if self.drag_samples.len() >= 2 {
                let first = self.drag_samples.front().unwrap();
                let last = self.drag_samples.back().unwrap();
                let dt_sec = last.0.duration_since(first.0).as_secs_f32();
                let stale_ms = now_up.duration_since(last.0).as_millis();
                if stale_ms <= 80 && dt_sec >= 0.008 {
                    vx = (last.1 - first.1) as f32 / dt_sec;
                    vy = (last.2 - first.2) as f32 / dt_sec;
                }
            }
            self.drag_samples.clear();
            self.launch_throw_or_drop(wa, vx, vy);
            if self.flying {
                let newly = achievements::record_throw(&mut self.achievements, &local_date_key());
                self.handle_achievement_unlocks(newly);
            }
        } else {
            self.drag_samples.clear();
            self.save_position();
        }

        // Occasional comment on relocating far across the screen without getting dizzy (matching v1.8.2)
        let now = Instant::now();
        if !self.drag_dizzy_triggered
            && moved_dist > 180.0
            && !self.flying
            && self.can_speak()
            && now.duration_since(self.last_drag_remark) >= Duration::from_secs(45)
        {
            self.last_drag_remark = now;
            let lang = self.lang();
            self.set_mood(skin_engine::CompanionMood::Surprised, 1400);
            self.show_bubble(companion::BubbleState {
                badge: i18n::tr(lang, "Переезд", "Relocating").to_string(),
                title: String::new(),
                text: i18n::pick_lang(lang, i18n::DRAG_RU, i18n::DRAG_EN).to_string(),
                color_swatch: None,
                accent_border: None,
                actions: Vec::new(),
                copyable_text: None,
                click_notif: None,
                click_open_settings_tab: None,
                click_open_hub_tab: None,
                expires_at: Some(now + Duration::from_secs(3)),
                id: 0,
                is_break: false,
            });
        }
    }
}
