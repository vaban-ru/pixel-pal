//! Occasional throw effect, independent of the permanent wardrobe accessory.
use crate::skin_engine::{PixelStage, Rgba, STAGE_CY, STAGE_H, STAGE_W};
use std::f32::consts::PI;

pub const PAD_X: usize = 36;
pub const PAD_Y: usize = 120;
const OPEN: f32 = 0.39;
const FOLD: f32 = 0.36;

#[derive(Clone, Copy, Default)]
pub enum Parachute {
    #[default]
    Off,
    Armed,
    Gliding {
        age: f32,
        speed: f32,
    },
    Folding {
        age: f32,
    },
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Parachute {
    pub fn launch(speed: f32, dpi: f32, roll: u64) -> Self {
        if speed > 260. * dpi && roll.is_multiple_of(5) {
            Self::Armed
        } else {
            Self::Off
        }
    }

    pub fn visible(self) -> bool {
        matches!(self, Self::Gliding { .. } | Self::Folding { .. })
    }

    pub fn glide(self) -> bool {
        matches!(self, Self::Gliding { .. })
    }

    pub fn fold(&mut self, dt: f32) {
        if let Self::Folding { age } = self {
            *age += dt;
            if *age >= FOLD {
                *self = Self::Off;
            }
        }
    }

    // Wait until descent and allow space both above the head and below the feet.
    // Ceiling hits can delay deployment. A low toss never gets another roll on a bounce.
    pub fn advance(
        &mut self,
        dt: f32,
        dpi: f32,
        clearance: f32,
        remaining: f32,
        vx: &mut f32,
        vy: &mut f32,
    ) -> bool {
        if matches!(self, Self::Armed) && *vy >= 0. {
            if remaining < 125. * dpi {
                *self = Self::Off;
            } else if clearance >= 110. {
                *self = Self::Gliding {
                    age: 0.,
                    speed: (remaining / 3.5).clamp(85. * dpi, 270. * dpi),
                };
                *vx = vx.clamp(-480. * dpi, 480. * dpi);
                *vy = vy.min(500. * dpi);
            }
        }
        let Self::Gliding { age, speed } = self else {
            return false;
        };
        *age += dt;
        let open = ease(*age / OPEN);
        let drift = 65. * dpi * (*age * 3.1).cos() * open;
        *vx += (drift - *vx) * (1. - (-7. * dt).exp());
        *vy += (*speed + 220. * dpi * (1. - open) - *vy) * (1. - (-10. * dt).exp());
        true
    }

    pub fn tilt(self) -> f32 {
        match self {
            Self::Gliding { age, .. } => 0.14 * ease(age / OPEN) * (age * 3.1).sin(),
            _ => 0.,
        }
    }

    /// The desktop draws this larger layer at the original pet scale. The remote
    /// display receives the same composition fitted into its fixed 180x158 frame.
    pub fn compose(self, pet: &mut PixelStage, layer: &mut PixelStage, left: f32, right: f32) {
        let (open, fold, age) = match self {
            Self::Gliding { age, .. } => (ease(age / OPEN), 0., age),
            Self::Folding { age } => (1., ease(age / FOLD), 0.),
            _ => return,
        };
        layer.clear();
        let x = layer.width as i32 / 2;
        let y = PAD_Y as i32 + STAGE_CY;
        let tilt = self.tilt();
        let inflation = (0.1 + 0.9 * open) * (1. - fold);
        let w = (100. * inflation).round().max(1.) as i32;
        let height = (70. * inflation * (1. + 0.04 * (age * 6.).sin())).round();
        let limit = (x - w - 4) as f32;
        let margin = w as f32 + 3.;
        let min_shift = (margin - left).clamp(-limit, limit);
        let max_shift = (right - margin).clamp(-limit, limit);
        let shift = (-tilt * 145.).clamp(min_shift, max_shift.max(min_shift));
        let cx = x + shift.round() as i32;
        let cy = y - 31 - (68. * open - 65. * fold).round() as i32;
        let rim =
            |a: f32| cy + (tilt * a * w as f32 - 7. * inflation * (1. - a * a)).round() as i32;
        for i in 0..6 {
            let a = i as f32 * 0.4 - 1.;
            let side = a.signum();
            let start = (cx + (a * w as f32).round() as i32, rim(a));
            let end = (x + (side * 32.) as i32, y - 9 + (side * tilt * 32.) as i32);
            line(layer, start, end);
        }
        // Paint the outline first so neighboring columns share a solid fill.
        for outline in [true, false] {
            for dx in (-w..=w).step_by(2) {
                let a = dx as f32 / w as f32;
                let top = cy - 4 + (tilt * dx as f32 - height * (1. - a * a).sqrt()).round() as i32;
                let hem = rim(a)
                    - ((((a + 1.) * 2.5).fract() * PI).sin() * 10. * inflation).round() as i32;
                if outline {
                    layer.fill_rect(cx + dx - 2, top - 3, 6, (hem - top + 7).max(3), INK);
                    continue;
                }
                for v in (top..=hem).step_by(2) {
                    let depth = (v - top) as f32 / (hem - top).max(1) as f32;
                    let q = (a / (0.64 + 0.36 * depth) + 1.) * 2.5;
                    let panel = (q as usize).min(4);
                    let shade = if depth < 0.12 {
                        0
                    } else if depth > 0.89 {
                        3
                    } else if depth > 0.74 || !(0.07..=0.92).contains(&(q - panel as f32)) {
                        2
                    } else {
                        1
                    };
                    layer.fill_rect(cx + dx, v, 2, 2, COLORS[panel.min(4 - panel)][shade]);
                }
            }
        }
        for (i, &p) in pet.pixels.iter().enumerate() {
            if p.3 != 0 {
                layer.blend_px(
                    (PAD_X + i % STAGE_W) as i32,
                    (PAD_Y + i / STAGE_W) as i32,
                    p,
                );
            }
        }
        let scale = 1. + (PAD_Y as f32 / STAGE_H as f32) * open * (1. - fold);
        for (i, p) in pet.pixels.iter_mut().enumerate() {
            let sx = x + (((i % STAGE_W) as f32 - STAGE_W as f32 / 2.) * scale).round() as i32;
            let sy =
                layer.height - 1 - (((STAGE_H - 1 - i / STAGE_W) as f32) * scale).round() as usize;
            *p = if (0..layer.width as i32).contains(&sx) {
                layer.pixels[sy * layer.width + sx as usize]
            } else {
                Rgba::TRANSPARENT
            };
        }
    }
}

const INK: Rgba = Rgba(25, 20, 47, 255);
const COLORS: [[Rgba; 4]; 3] = [
    [
        Rgba(255, 176, 140, 255),
        Rgba(253, 100, 79, 255),
        Rgba(207, 53, 73, 255),
        Rgba(141, 43, 73, 255),
    ],
    [
        Rgba(255, 253, 239, 255),
        Rgba(255, 236, 198, 255),
        Rgba(239, 182, 168, 255),
        Rgba(163, 116, 138, 255),
    ],
    [
        Rgba(153, 231, 255, 255),
        Rgba(71, 155, 234, 255),
        Rgba(56, 99, 189, 255),
        Rgba(49, 54, 145, 255),
    ],
];

fn line(layer: &mut PixelStage, (x, y): (i32, i32), (tx, ty): (i32, i32)) {
    let steps = (tx - x).abs().max((ty - y).abs()).max(1);
    for (r, color) in [(1, INK), (0, Rgba(255, 233, 201, 255))] {
        for i in 0..=steps {
            layer.fill_rect(
                x + (tx - x) * i / steps - r,
                y + (ty - y) * i / steps - r,
                2 * r + 2,
                2 * r + 2,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        companion::CompanionState,
        events::EventBus,
        storage::{AchievementsData, AppSettings},
        win_monitor::{MonitorRect, MonitorWorkArea},
    };

    fn companion(dpi: f32) -> (CompanionState, MonitorWorkArea) {
        let (bus, _) = EventBus::new();
        let settings = AppSettings {
            dock_to_taskbar: true,
            sound_enabled: false,
            ..Default::default()
        };
        let mut c = CompanionState::new(bus, settings, AchievementsData::default(), dpi);
        let wa = MonitorWorkArea {
            work: MonitorRect {
                x: -2560,
                y: -100,
                w: 2560,
                h: 1400,
            },
            monitor: MonitorRect {
                x: -2560,
                y: -100,
                w: 2560,
                h: 1440,
            },
        };
        c.last_wa = wa;
        c.win_x = -1350;
        c.win_y = c.taskbar_dock_y(wa) - 380;
        (c, wa)
    }

    #[test]
    fn one_in_five_throws_but_not_drops_or_low_tosses() {
        let rolls = (0..100)
            .filter(|r| matches!(Parachute::launch(700., 2., *r), Parachute::Armed))
            .count();
        assert_eq!(rolls, 20);
        assert!(matches!(Parachute::launch(0., 1., 0), Parachute::Off));
        let mut p = Parachute::Armed;
        let (mut vx, mut vy) = (0., -220.);
        assert!(!p.advance(0.02, 1., 300., 400., &mut vx, &mut vy));
        vy = 10.;
        assert!(!p.advance(0.02, 1., 0., 400., &mut vx, &mut vy));
        assert!(!p.advance(0.02, 1., 300., 60., &mut vx, &mut vy));
        assert!(matches!(p, Parachute::Off));
    }

    #[test]
    fn opens_at_apex_lands_without_bounce_and_folds() {
        for dpi in [1., 1.5, 2.] {
            let (mut c, wa) = companion(dpi);
            let floor = c.taskbar_dock_y(wa);
            let (left, right, _, _) = c.drag_bounds(wa);
            c.launch_throw_or_drop(wa, 420. * dpi, -900. * dpi);
            c.parachute = Parachute::Armed;
            let mut gliding = 0;
            for _ in 0..400 {
                c.last_tick_at = std::time::Instant::now() - std::time::Duration::from_millis(20);
                c.tick(wa, (-500, 100), 0);
                assert!((left..=right).contains(&c.win_x));
                if c.parachute.glide() {
                    gliding += 1;
                    assert!(c.fly_vy >= 0. && c.fly_vy <= 500. * dpi);
                }
                if !c.flying {
                    break;
                }
            }
            assert!(gliding > 35);
            assert_eq!(c.fly_bounces, 0);
            assert_eq!(c.win_y, floor);
            assert_eq!(c.settings.pos_y, Some(floor));
            assert!(matches!(c.parachute, Parachute::Folding { .. }));
            c.parachute.fold(0.4);
            assert!(!c.parachute.visible());
            c.launch_throw_or_drop(wa, 0., -1300. * dpi);
            c.parachute = Parachute::Gliding {
                age: 1.,
                speed: 100.,
            };
            c.cancel_flight();
            assert!(!c.flying && !c.parachute.visible());
        }
    }

    #[test]
    fn canopy_fits_all_skins_and_remote_frame() {
        let (mut c, wa) = companion(1.);
        let audit = std::env::var("PIXEL_PAL_CHUTE_AUDIT")
            .ok()
            .map(|p| std::fs::File::create(p).unwrap());
        let mut out = audit.map(std::io::BufWriter::new);
        for id in crate::skins::builtin_ids() {
            c.settings.active_skin_id = id.to_string();
            c.reload_skin();
            let (left, right, _, _) = c.drag_bounds(wa);
            for (x, age) in [(left, 0.5), (-1500, 1.3), (right, 1.5)] {
                c.win_x = x;
                c.flying = true;
                c.parachute = Parachute::Gliding { age, speed: 130. };
                c.motion_tick(wa, (-500, 0), 0, std::time::Instant::now(), 0.02);
                c.render_skin_stage();
                let layer = c.chute_layer.as_ref().unwrap();
                assert_eq!(c.skin_stage.pixels.len(), STAGE_W * STAGE_H);
                for (pixels, w) in [
                    (&layer.pixels, layer.width),
                    (&c.skin_stage.pixels, STAGE_W),
                ] {
                    assert!(pixels[..w * 65].iter().any(|p| p.0 == 253 && p.1 == 100));
                    assert!(pixels[..w].iter().all(|p| p.3 == 0));
                }
                if let Some(writer) = out.as_mut() {
                    use std::io::Write;
                    for p in &layer.pixels {
                        writer.write_all(&[p.0, p.1, p.2, p.3]).unwrap();
                    }
                }
            }
        }
    }
}
