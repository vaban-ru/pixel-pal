//! Declarative movement vocabulary shared by import, Studio and both desktops.
use crate::{
    i18n::rand_u64,
    skin_engine::{CompiledSkin, IdleSceneKind, PixelStage, Rgba, STAGE_H, STAGE_W},
    skins::SkinJson,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    f32::consts::TAU,
    time::{Duration, Instant},
};

pub const STYLES: &[&str] = &[
    "organic",
    "mechanical",
    "elastic",
    "floating",
    "tentacled",
    "bouncy",
    "rigid",
];
pub const TRAITS: &[&str] = &[
    "playful",
    "curious",
    "shy",
    "calm",
    "energetic",
    "grumpy",
    "sleepy",
];
pub const MOVES: &[&str] = &[
    "float",
    "stretch",
    "fade",
    "peek",
    "lean",
    "wave",
    "glow",
    "squash",
    "spring",
    "trail",
    "dance",
    "step",
    "scratch",
    "reach",
    "hug",
    "scan",
    "blinkLight",
    "equalizer",
    "reboot",
    "shake",
    "curl",
    "spin",
    "pulse",
    "freeze",
    "heart",
    "spark",
    "heat",
    "yawn",
    "sway",
    "hover",
    "bow",
    "tuck",
    "sweat",
    "knot",
    "tiptoe",
    "salute",
    "flutter",
    "listen",
    "bounce",
    "dim",
    "creep",
    "fold",
    "point",
    "ripple",
    "nod",
    "wobble",
    "rise",
    "sink",
    "flicker",
];
pub const EVENTS: &[(&str, &str, &str)] = &[
    ("idle", "Покой", "Idle"),
    ("typing", "Печать", "Typing"),
    ("music", "Музыка", "Music"),
    ("petting", "Поглаживание", "Petting"),
    ("drag", "Перетаскивание", "Dragging"),
    ("throw", "Бросок", "Throw"),
    ("landing", "Приземление", "Landing"),
    ("cpu", "Нагрузка", "CPU load"),
    ("video", "Видео", "Video"),
    ("call", "Звонок", "Call"),
    ("inactive", "Бездействие", "Inactivity"),
    ("return", "Возвращение", "Return"),
    ("achievement", "Достижение", "Achievement"),
    ("reminder", "Напоминание", "Reminder"),
    ("gaming", "Игра", "Gaming"),
    ("reading", "Чтение", "Reading"),
    ("coding", "Код", "Coding"),
    ("switch", "Смена окна", "App switch"),
    ("notification", "Уведомление", "Notification"),
    ("files", "Файлы", "Files"),
    ("clean", "Уборка", "Cleanup"),
    ("edge", "Край экрана", "Edge"),
    ("joy", "Радость", "Joy"),
    ("surprise", "Удивление", "Surprise"),
    ("sleep", "Сон", "Sleep"),
    ("wake", "Пробуждение", "Wake"),
    ("walk", "Прогулка", "Walk"),
    ("coffee", "Кофе", "Coffee"),
    ("butterfly", "Бабочка", "Butterfly"),
    ("juggle", "Жонглирование", "Juggle"),
    ("hello", "Приветствие", "Hello"),
    ("nap", "Дремота", "Nap"),
    ("fish", "Рыбалка", "Fishing"),
    ("draw", "Рисование", "Drawing"),
    ("plane", "Самолётик", "Paper plane"),
    ("celebrate", "Праздник", "Celebration"),
    ("rare", "Особый жест", "Special"),
];
pub fn scene(s: IdleSceneKind) -> &'static str {
    use IdleSceneKind::*;
    match s {
        None => "idle",
        CoffeeBreak => "coffee",
        ButterflyChase => "butterfly",
        Juggling => "juggle",
        Stroll => "walk",
        WaveHello => "hello",
        ReadingChill => "reading",
        GamingHandheld => "gaming",
        Nap => "nap",
        Fishing => "fish",
        Drawing => "draw",
        PaperPlane => "plane",
        Celebration => "celebrate",
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub style: String,
    pub personality: String,
    pub energy: f32,
    pub elasticity: f32,
    pub gravity: f32,
    pub breathing: f32,
    pub parts: Vec<Part>,
    pub idle_gestures: Vec<String>,
    pub reactions: BTreeMap<String, Vec<String>>,
    pub sequences: BTreeMap<String, Sequence>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            style: "organic".into(),
            personality: "calm".into(),
            energy: 0.35,
            elasticity: 0.4,
            gravity: 0.7,
            breathing: 0.5,
            parts: vec![],
            idle_gestures: vec![],
            reactions: BTreeMap::new(),
            sequences: BTreeMap::new(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub sprite: String,
    pub pivot: [i32; 2],
    pub offset: [i32; 2],
    pub layer: String,
    pub motion: String,
    pub amplitude: f32,
    pub period_ms: u32,
    #[serde(default)]
    pub phase: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sequence {
    pub frames: Vec<String>,
    pub frame_ms: u32,
    pub repeats: u8,
    pub transition_ms: u32,
}

impl Profile {
    pub fn check(&mut self, skin: &SkinJson) -> Vec<String> {
        let mut w = vec![];
        if !STYLES.contains(&self.style.as_str()) {
            w.push(format!("style={}", self.style));
            self.style = "organic".into()
        }
        if !TRAITS.contains(&self.personality.as_str()) {
            w.push(format!("personality={}", self.personality));
            self.personality = "calm".into()
        }
        for p in [
            &mut self.energy,
            &mut self.gravity,
            &mut self.elasticity,
            &mut self.breathing,
        ] {
            if !(0.0..=1.0).contains(p) {
                w.push(format!("0..1 ({p})"));
                *p = p.clamp(0., 1.)
            }
        }
        if self.parts.len() > 16 {
            w.push("parts > 16".into());
            self.parts.truncate(16)
        }
        self.parts.retain(|p| {
            let valid = skin.sprites.contains_key(&p.sprite)
                && matches!(p.layer.as_str(), "behind" | "front")
                && matches!(
                    p.motion.as_str(),
                    "wave" | "rotate" | "lift" | "slide" | "pulse"
                )
                && (100..=60000).contains(&p.period_ms)
                && (0.0..=32.).contains(&p.amplitude)
                && p.offset
                    .iter()
                    .chain(&p.pivot)
                    .all(|x| (-180..=180).contains(x))
                && p.phase.abs() <= 360.;
            if !valid {
                w.push(format!("parts.{} ({})", p.sprite, p.motion))
            }
            valid
        });
        let frames = skin
            .sprites
            .get(skin.face_base.as_deref().unwrap_or("faceBase"))
            .and_then(|s| s.frames.as_ref());
        self.sequences.retain(|k, s| {
            let ok = !MOVES.contains(&k.as_str())
                && (1..=64).contains(&s.frames.len())
                && (30..=2000).contains(&s.frame_ms)
                && (1..=16).contains(&s.repeats)
                && (100..=300).contains(&s.transition_ms)
                && s.frames
                    .iter()
                    .all(|f| frames.is_some_and(|m| m.contains_key(f)));
            if !ok {
                w.push(format!("sequences.{k}"))
            }
            ok
        });
        self.reactions.retain(|k, _| {
            // Accept older companion-skin/1 files without advertising retired triggers.
            if matches!(k.as_str(), "cursorNear" | "startle") {
                return false;
            }
            let ok = EVENTS.iter().any(|e| e.0 == k);
            if !ok {
                w.push(format!("reactions.{k}"))
            }
            ok
        });
        for list in self
            .reactions
            .values_mut()
            .chain(std::iter::once(&mut self.idle_gestures))
        {
            list.retain(|m| {
                let ok = MOVES.contains(&m.as_str()) || self.sequences.contains_key(m);
                if !ok {
                    w.push(m.clone())
                }
                ok
            })
        }
        w
    }
    fn choices(&self, event: &str) -> &[String] {
        if event == "gesture" {
            &self.idle_gestures
        } else {
            self.reactions
                .get(event)
                .map(Vec::as_slice)
                .unwrap_or_default()
        }
    }
    fn action<'a>(&'a self, c: &Cue) -> &'a str {
        let list = self.choices(c.event);
        list.get(c.variant % list.len().max(1))
            .map(String::as_str)
            .unwrap_or(match c.event {
                "idle" | "sleep" => "",
                "music" | "joy" | "celebrate" | "achievement" => "dance",
                "reading" | "coding" => "lean",
                "throw" | "drag" | "wake" => "stretch",
                "landing" | "return" | "surprise" => "spring",
                "typing" | "walk" | "gaming" => "step",
                "petting" => "hug",
                "inactive" | "nap" => "yawn",
                "call" | "video" => "listen",
                "gesture" => ["peek", "sway", "nod", "stretch"][c.variant % 4],
                _ => "wave",
            })
    }
    pub fn frame<'a>(&'a self, c: &Cue) -> Option<&'a str> {
        let s = self.sequences.get(self.action(c))?;
        let i = (c.age * 1000. / s.frame_ms as f32) as usize;
        (i < s.frames.len() * s.repeats as usize).then(|| s.frames[i % s.frames.len()].as_str())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub event: &'static str,
    pub age: f32,
    pub variant: usize,
    pub gain: f32,
    pub dir: f32,
    pub speed: f32,
    pub beat: f32,
}
impl Default for Cue {
    fn default() -> Self {
        Self {
            event: "idle",
            age: 0.,
            variant: 0,
            gain: 1.,
            dir: 1.,
            speed: 1.,
            beat: 0.,
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub(crate) dx: f32,
    pub(crate) dy: f32,
    pub(crate) tilt: f32,
    pub(crate) angle: f32,
    pub(crate) squash: f32,
    wave: f32,
    feet: f32,
    fade: f32,
    glow: f32,
    hot: f32,
    trail: f32,
    arms: f32,
    light: f32,
    scan: f32,
    heart: f32,
    spark: f32,
    drop: f32,
    fold: f32,
}
macro_rules! blend {($a:expr,$b:expr,$f:expr,$($k:ident),*)=>{{$($a.$k+=($b.$k-$a.$k)*$f;)*}}}
impl Pose {
    pub fn smooth(&mut self, b: Self, f: f32) {
        blend!(
            self, b, f, dx, dy, tilt, angle, squash, wave, feet, fade, glow, hot, trail, arms,
            light, scan, heart, spark, drop, fold
        )
    }
    pub fn sample(p: &Profile, c: Cue, time: f32) -> Self {
        let mut a = Self::default();
        let asleep = c.event == "sleep";
        let style = p.style.as_str();
        let tempo = match p.personality.as_str() {
            "playful" => 1.15,
            "curious" => 1.05,
            "energetic" => 1.25,
            "shy" => 0.9,
            "grumpy" => 0.85,
            "sleepy" => 0.65,
            _ => 0.8,
        };
        let t = time * tempo * (0.75 + p.energy * 0.5);
        let b = (t * 2.35 + 0.38 * (t * 1.17).sin()).sin() * p.breathing;
        let d = c.dir;
        let g = c.gain * (0.65 + p.energy * 0.5);
        let x = c.age * c.speed;
        let phase = x * (6. + p.energy * 3.);
        let v = phase.sin();
        let u = phase.cos();
        let action = p.action(&c);
        let slow = (t * 0.61).sin();
        let breath_cycle = (t * 0.28).floor() as i32 % 4;
        let hit = if c.event == "music" {
            0.3 + c.beat * 1.4
        } else {
            1.
        };
        let z = if asleep { 0.25 } else { 1. };
        a.dy = -b.abs() * 1.7 * z;
        match style {
            "floating" => {
                a.dy -= z * (4. + 4. * (t * 2.).sin());
                a.dx = 2. * (t * 1.6).sin() * z;
                a.wave = 3. * z
            }
            "tentacled" => {
                a.wave = 2.5 * z;
                a.squash = b * 0.03 * z
            }
            "elastic" => {
                a.tilt = (t * 2.).sin() * 0.06 * z;
                a.squash = b * 0.045 * z
            }
            "mechanical" => {
                a.dy = 0.;
                a.light = 0.5 + 0.45 * (t * 3.).sin()
            }
            "rigid" => a.dy = 0.,
            "bouncy" => {
                a.feet = 2. * z;
                a.squash = b * 0.05 * z
            }
            _ => a.tilt = b * 0.025 * z,
        }
        if c.event == "idle" {
            match breath_cycle {
                1 => a.dx += slow * 1.6,
                2 => a.tilt += 0.035 * slow,
                3 => a.squash += b * 0.035,
                _ => {}
            }
        }
        if style == "tentacled" && c.event == "typing" {
            a.wave = 4.;
            a.fold = 2. * v
        }
        if style == "floating" && c.event == "wake" {
            a.fade = 1. - (x * 1.7).min(1.)
        }
        let prep = (x / 0.15).min(1.);
        let jump = ((x - 0.15).max(0.) * (4. + p.gravity * 3.)).sin().max(0.);
        let contact = (1. - x / 0.18).max(0.);
        match action {
            "float" => {
                a.dy -= hit * (6. + 6. * v);
                a.dx += 4. * u
            }
            "stretch" => a.squash = -0.13 + 0.055 * v,
            "fade" => a.fade = 0.45 + 0.38 * u,
            "peek" => {
                a.dx = 10. * d;
                a.tilt = 0.18 * d;
                a.squash = 0.06 * v
            }
            "lean" => a.tilt = d * (0.15 + 0.045 * v),
            "wave" => {
                a.arms = 9. + 6. * v;
                a.wave += 3.;
                a.tilt = 0.07 * v
            }
            "glow" => a.glow = 0.6 + 0.35 * v,
            "squash" => a.squash = 0.14 + 0.09 * u,
            "spring" => {
                a.squash = (0.22 * contact - 0.13 * v * p.elasticity) * (-x * 2.).exp();
                a.dy -= jump * 8. * (-x).exp()
            }
            "trail" => {
                a.trail = 0.5;
                a.squash = -0.14;
                a.wave = 5.
            }
            "dance" => {
                a.tilt = 0.18 * v * hit;
                a.dy -= jump * 9. * hit;
                a.feet = 7.;
                a.arms = 6. * u
            }
            "step" => {
                a.feet = 6.;
                a.tilt = 0.06 * v;
                a.arms = 5. * v
            }
            "scratch" => {
                a.arms = 15. + 4. * (phase * 2.).sin();
                a.tilt = -0.15 * d
            }
            "reach" | "point" => {
                a.arms = 12. + 4. * u;
                a.dx = 7. * d;
                a.tilt = 0.13 * d
            }
            "hug" => {
                a.fold = 8.;
                a.squash = 0.1 + 0.04 * v;
                a.arms = 10.;
                a.tilt = d * 0.09
            }
            "scan" => {
                a.scan = 0.9;
                a.dx = (v * 3.).round()
            }
            "blinkLight" => a.light = if (phase * 2.).sin() > 0. { 1. } else { 0.05 },
            "equalizer" => {
                a.light = hit;
                a.dy = -c.beat * 6.;
                a.tilt = 0.04 * v
            }
            "reboot" => {
                a.light = prep;
                a.scan = prep;
                a.fade = 0.5 * (1. - prep);
                a.dy = -5. * jump
            }
            "shake" => a.dx = 3. * (phase * 3.).sin(),
            "curl" => {
                a.wave = 8.;
                a.squash = 0.14;
                a.tilt = 0.21 * v
            }
            "spin" => a.angle = 0.32 * v,
            "pulse" => {
                a.glow = 0.45 + 0.45 * v;
                a.squash = 0.065 * u
            }
            "freeze" => a = Self::default(),
            "heart" => a.heart = 1.,
            "spark" => {
                a.spark = 1.;
                // Pets stay upright when thrown.
                a.angle = if c.event == "throw" { 0. } else { phase * d }
            }
            "heat" => {
                a.hot = 0.5 + 0.3 * v;
                a.light = 1.
            }
            "yawn" => {
                a.squash = -0.08 + 0.1 * (x * 3.).cos();
                a.arms = 12. * jump
            }
            "sway" => {
                a.tilt = 0.2 * (phase * 0.6).sin() * hit;
                a.dx += 4. * u
            }
            "hover" => a.dy = -7. + 2. * v,
            "bow" => {
                a.squash = 0.12;
                a.tilt = 0.09 * d
            }
            "tuck" => {
                a.fold = 9.;
                a.squash = 0.16
            }
            "sweat" => {
                a.drop = 1.;
                a.arms = 18. + 3. * v;
                a.tilt = 0.14 * d
            }
            "knot" => {
                a.fold = 13. * v;
                a.wave = 6.
            }
            "tiptoe" => {
                a.feet = 8.;
                a.dy -= 4.;
                a.tilt = 0.09 * d
            }
            "salute" => {
                a.arms = 17.;
                a.tilt = 0.08 * d
            }
            "flutter" => {
                a.feet = 8.;
                a.arms = 12. * (phase * 2.).sin();
                a.angle = 0.12 * v
            }
            "listen" => a.tilt = d * 0.12,
            "bounce" => {
                a.dy -= jump * 15.;
                a.squash = 0.12 * (1. - prep) - 0.07 * jump
            }
            "dim" => a.fade = 0.28,
            "creep" => {
                a.dx = d * 8. * v;
                a.feet = 4.;
                a.squash = 0.11
            }
            "fold" => {
                a.fold = 7.;
                a.tilt = d * 0.19;
                a.squash = 0.09
            }
            "ripple" => {
                a.wave = 6. * hit;
                a.glow = 0.45 + 0.35 * u
            }
            "nod" => a.squash = 0.09 * v,
            "wobble" => {
                a.angle = 0.17 * v;
                a.dx = 3. * u
            }
            "rise" => {
                a.dy -= 9. * prep;
                a.fade = 1. - prep;
                a.squash = -0.08
            }
            "sink" => {
                a.dy = 0.;
                a.squash = 0.12;
                a.wave = 1.
            }
            "flicker" => a.fade = 0.4 + 0.3 * (phase * 2.).sin(),
            _ => {}
        }
        if asleep {
            a.dy = -b.abs();
            a.wave *= 0.25;
            a.squash *= 0.5;
            a.tilt *= 0.4;
            a.arms = 0.;
            a.feet = 0.
        }
        if c.event == "landing" {
            let decay = (-x * 5.).exp();
            a.squash += 0.16 * (x * 16.).cos() * decay;
            a.dy -= 6. * (x * 16.).sin().abs() * decay;
        }
        if c.event == "throw" && style == "tentacled" {
            a.fold = -9. * d
        }
        let mut out = Self::default();
        out.smooth(a, g.min(1.5));
        out
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Animation {
    pub cue: Cue,
    pub pose: Pose,
}
#[inline]
fn dance_step(dx: f32, time: f32) -> f32 {
    ((dx.abs() - 30.0) / 8.0).clamp(0.0, 1.0) * dx.signum() * (time * 12.).sin()
}

impl Animation {
    pub fn parts(
        &self,
        stage: &mut PixelStage,
        skin: &CompiledSkin,
        cx: i32,
        cy: i32,
        time: f32,
        behind: bool,
        alpha: f32,
    ) {
        let a = self.pose;
        let c = self.cue;
        for p in &skin.motion.parts {
            if (p.layer == "behind") != behind {
                continue;
            }
            let Some(sp) = skin.sprites.get(&p.sprite) else {
                continue;
            };
            let Some(frame) = sp
                .frames
                .get("base")
                .or_else(|| sp.frames.get(&sp.first_frame))
            else {
                continue;
            };
            let side = if p.offset[0] < 0 { -1. } else { 1. };
            let quiet = if c.event == "sleep" { 0.12 } else { 1. };
            let phase = time * TAU * 1000. / p.period_ms as f32 + p.phase.to_radians();
            let strength = p.amplitude * c.gain * quiet;
            let m = phase.sin() * strength;
            let mut x = cx + p.offset[0];
            let mut y = cy + p.offset[1];
            let mut opacity = alpha;
            let mut angle = 0.;
            match p.motion.as_str() {
                "slide" => x += m.round() as i32,
                "rotate" => angle = m.to_radians(),
                "lift" => y -= m.round() as i32,
                "pulse" => opacity *= ((0.55 + 0.4 * phase.sin()) + a.light * 0.4).min(1.),
                _ => {}
            }
            if matches!(p.motion.as_str(), "rotate" | "wave" | "lift") {
                let both = matches!(c.event, "typing" | "petting" | "music" | "drag" | "throw");
                let arm = if c.event == "typing" {
                    a.arms * side
                } else if both || side == c.dir {
                    a.arms
                } else {
                    0.
                };
                angle -= side * arm * 0.045;
                y -= (arm * 0.6).round() as i32;
                x -= (side * a.fold.max(0.)).round() as i32;
            }
            let (sin, cos) = angle.sin_cos();
            let pad = ((sin.abs() + (1. - cos).abs()) * (frame.width + frame.height) as f32
                + strength)
                .ceil() as i32
                + 1;
            let [px, py] = p.pivot;
            for j in (-py - pad).max(-y)..(frame.height - py + pad).min(STAGE_H as i32 - y) {
                let wave = if p.motion == "wave" {
                    (phase - j as f32 * 0.19).sin()
                        * strength
                        * (j as f32 / frame.height as f32).clamp(-1., 1.)
                } else {
                    0.
                };
                for i in (-px - pad).max(-x)..(frame.width - px + pad).min(STAGE_W as i32 - x) {
                    let dx = i as f32 - wave;
                    let sx = px + (dx * cos + j as f32 * sin).round() as i32;
                    let sy = py + (j as f32 * cos - dx * sin).round() as i32;
                    if (0..frame.width).contains(&sx) && (0..frame.height).contains(&sy) {
                        let px = sp.pixel_at(frame, sx, sy);
                        if px.3 != 0 {
                            stage.blend_px(x + i, y + j, px.with_alpha(opacity))
                        }
                    }
                }
            }
        }
    }
    pub fn effects(
        &self,
        stage: &mut PixelStage,
        skin: &CompiledSkin,
        cx: i32,
        cy: i32,
        time: f32,
        bands: [f32; 5],
    ) {
        let a = self.pose;
        let top = cy + skin.rel_top;
        let right = cx + skin.rel_right;
        let cyan = Rgba(100, 234, 255, 255);
        if a.light > 0.02 && skin.motion.style == "mechanical" {
            stage.fill_rect(cx - 8, top + 5, 16, 3, cyan.with_alpha(a.light.min(1.)));
            if self.cue.event == "music" {
                for (i, b) in bands.iter().enumerate() {
                    let h = 1 + (b * 9.) as i32;
                    stage.fill_rect(cx - 11 + i as i32 * 5, cy + 26 - h, 3, h, cyan)
                }
            }
        }
        if a.scan > 0.02 {
            stage.fill_rect(
                cx + ((time * 5.).sin() * 32.) as i32,
                cy - 20,
                2,
                28,
                cyan.with_alpha(a.scan * 0.65),
            )
        }
        if a.heart > 0.1 {
            for i in [-1, 1] {
                let x = cx + i * 16;
                for (j, bits) in [
                    0b0110110, 0b1111111, 0b1111111, 0b0111110, 0b0011100, 0b0001000,
                ]
                .into_iter()
                .enumerate()
                {
                    for bit in 0..7 {
                        if bits & (1 << bit) != 0 {
                            stage.fill_rect(
                                x + bit * 2 - 7,
                                top - 16 + j as i32 * 2,
                                2,
                                2,
                                Rgba(255, 77, 120, 255).with_alpha(a.heart),
                            );
                        }
                    }
                }
            }
        }
        if a.drop > 0.1 {
            let y = top + 7 + (time * 28. % 20.) as i32;
            stage.fill_rect(right + 3, y, 4, 6, cyan);
            stage.fill_rect(right + 4, y - 2, 2, 2, cyan)
        }
        if a.spark > 0.1 {
            for i in 0..6 {
                let t = time * 6. + i as f32 * TAU / 6.;
                stage.fill_rect(
                    cx + (55. * t.cos()) as i32,
                    cy + (49. * t.sin()) as i32,
                    3,
                    3,
                    Rgba(255, 192, 46, 255).with_alpha(a.spark),
                )
            }
        }
    }
    pub fn has_local_motion(&self) -> bool {
        let a = self.pose;
        a.wave.abs() + a.fold.abs() + a.feet.abs() > 0.05
    }
    // Sample only the body here. Keyboards, glasses and the surrounding scene stay rigid.
    pub fn draw_body(
        &self,
        stage: &mut PixelStage,
        sp: &crate::skin_engine::CompiledSprite,
        frame: &crate::skin_engine::CompiledFrame,
        cx: i32,
        cy: i32,
        time: f32,
        alpha: f32,
    ) {
        let [ax, ay] = sp.anchor;
        let a = self.pose;
        let bottom = frame.height.saturating_sub(ay).max(1) as f32;
        let origin = cx.saturating_sub(ax);
        let speed = if self.cue.event == "typing" {
            self.cue.speed * 11.
        } else {
            5.
        };
        let mut lifts = [0.; STAGE_W];
        let mut bends = [0.; STAGE_W];
        for x in 0..STAGE_W {
            let dx = x as f32 - cx as f32;
            let phase = dx * 0.15 - time * speed;
            // Smooth ramp across |dx| = 30..38 keeps torso (|dx| <= 30) stationary with zero seam at dx = 0.
            let step = dance_step(dx, time);
            lifts[x] = phase.sin() * a.wave + step.max(0.) * a.feet;
            bends[x] = a.fold * (dx * 0.12).sin();
        }
        let y_start = ay.saturating_sub(cy).max(0);
        let y_end = frame
            .height
            .saturating_add(12)
            .min((STAGE_H as i32).saturating_sub(cy).saturating_add(ay));
        let x_start = origin.saturating_sub(24).max(0);
        let x_end = origin
            .saturating_add(frame.width)
            .saturating_add(24)
            .min(STAGE_W as i32);
        for y in y_start..y_end {
            let dy_anchor = y.saturating_sub(ay) as f32;
            let f = ((dy_anchor / bottom - 0.36) * 1.6).clamp(0., 1.);
            let wave = (dy_anchor * 0.11 - time * speed).sin() * a.wave;
            for x in x_start..x_end {
                let ix = x
                    .saturating_sub(origin)
                    .saturating_add(((bends[x as usize] - wave) * f).round() as i32);
                let iy = y.saturating_add((lifts[x as usize] * f).round() as i32);
                if (0..frame.width).contains(&ix) && (0..frame.height).contains(&iy) {
                    let src = sp.pixel_at(frame, ix, iy);
                    if src.3 != 0 {
                        stage.blend_px(
                            x,
                            cy.saturating_add(y).saturating_sub(ay),
                            src.with_alpha(alpha),
                        )
                    }
                }
            }
        }
    }
    // Keep pixel art 1:1 crisp: translate by whole pixels, and apply crisp nearest-neighbor
    // rotation around (cx, cy) whenever `pose.angle` is at least 0.5 degrees.
    // The background buffer retains the floor shadow, wall slime, and particles.
    pub fn composite(
        &self,
        stage: &mut PixelStage,
        _skin: &CompiledSkin,
        cx: i32,
        cy: i32,
        _time: f32,
        docked_floor: bool,
    ) {
        let a = self.pose;
        let ox = (a.dx + a.tilt * 8.0).round() as i32;
        let raw_oy = (a.dy + a.squash * 4.0).round() as i32;
        // When docked on the taskbar, never push feet below foot_floor_y where clip_max_y would slice them off.
        let oy = if docked_floor { raw_oy.min(0) } else { raw_oy };
        let opacity = (1. - a.fade).clamp(0.06, 1.);
        let use_rot = a.angle.abs() >= 0.5_f32.to_radians();
        let (sin_a, cos_a) = if use_rot { a.angle.sin_cos() } else { (0.0, 1.0) };
        let pcx = cx as f32;
        let pcy = cy as f32;

        for y in 0..STAGE_H as i32 {
            let dy_rot = (y - oy) as f32 - pcy;
            for x in 0..STAGE_W as i32 {
                let (ix, iy) = if use_rot {
                    let dx_rot = (x - ox) as f32 - pcx;
                    let sx = pcx + dx_rot * cos_a + dy_rot * sin_a;
                    let sy = pcy - dx_rot * sin_a + dy_rot * cos_a;
                    (sx.round() as i32, sy.round() as i32)
                } else {
                    (x - ox, y - oy)
                };
                if !(0..STAGE_W as i32).contains(&ix) || !(0..STAGE_H as i32).contains(&iy) {
                    continue;
                }
                let mut col = stage.layer[iy as usize * STAGE_W + ix as usize];
                if col.3 == 0 {
                    continue;
                }
                if a.hot > 0.01 || a.glow > 0.01 {
                    col.0 = (col.0 as f32 + a.hot * 135.) as u8;
                    col.1 = (col.1 as f32 + a.glow * 80. - a.hot * 42.) as u8;
                    col.2 = (col.2 as f32 + a.glow * 115. - a.hot * 35.) as u8;
                }
                if a.trail > 0.02 {
                    for j in [1, 2] {
                        stage.blend_px(
                            x - j * 9 * self.cue.dir as i32,
                            y + j * 3,
                            col.with_alpha(a.trail / (j + 1) as f32),
                        )
                    }
                }
                stage.blend_px(x, y, col.with_alpha(opacity))
            }
        }
    }
}

pub const LEVELS: [(f32, u64, u64); 4] = [(0.4, 45, 90), (0.7, 20, 45), (1., 10, 25), (1.3, 4, 12)];
fn after(now: Instant, min: u64, max: u64) -> Instant {
    now + Duration::from_millis(min * 1000 + rand_u64() % ((max - min) * 1000 + 1))
}
pub struct Runtime {
    pub anim: Animation,
    cursor: Option<(i32, i32)>,
    stroke: f32,
    stroke_origin: (i32, i32),
    event: Option<(&'static str, Instant)>,
    next_idle: Instant,
    next_rare: Instant,
    history: [usize; 2],
    level: u8,
    hot: Option<Instant>,
    last_sample: Option<Instant>,
    cool: Instant,
    asleep: bool,
    inactive: bool,
    air: bool,
    edge: bool,
    pub double_blink: bool,
    start: Instant,
    last_visual_sig: u64,
}
impl Runtime {
    pub fn new(now: Instant) -> Self {
        Self {
            anim: Animation::default(),
            cursor: None,
            stroke: 0.,
            stroke_origin: (0, 0),
            event: None,
            next_idle: after(now, 10, 25),
            next_rare: after(now, 180, 480),
            history: [usize::MAX; 2],
            level: 2,
            hot: None,
            last_sample: None,
            cool: now,
            asleep: false,
            inactive: false,
            air: false,
            edge: false,
            double_blink: false,
            start: now,
            last_visual_sig: 0,
        }
    }
    pub fn fire(&mut self, event: &'static str, now: Instant) {
        if let Some((old, end)) = self.event {
            if end > now && priority(old) > priority(event) {
                return;
            }
        }
        self.event = Some((
            event,
            now + Duration::from_millis(match event {
                "landing" => 620,
                "switch" => 850,
                "rare" => 2500,
                _ => 1500 + rand_u64() % 600,
            }),
        ))
    }
    pub fn cpu(&mut self, now: Instant, value: f32) {
        if value <= 85.
            || !value.is_finite()
            || self
                .last_sample
                .is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(4))
        {
            self.hot = None
        }
        self.last_sample = Some(now);
        if value > 85.
            && value.is_finite()
            && now >= self.cool
            && now.saturating_duration_since(*self.hot.get_or_insert(now)) >= Duration::from_secs(5)
        {
            self.fire("cpu", now);
            self.cool = now + Duration::from_secs(60)
        }
    }
    fn advance(
        &mut self,
        p: &Profile,
        event: &'static str,
        now: Instant,
        dt: f32,
        time: f32,
        dir: f32,
        intensity: f32,
        beat: f32,
        gain: f32,
    ) {
        let c = &mut self.anim.cue;
        if event != c.event {
            self.start = now;
            let len =
                p.choices(event)
                    .len()
                    .max(if event == "gesture" && p.idle_gestures.is_empty() {
                        4
                    } else {
                        1
                    });
            let mut v = rand_u64() as usize % len;
            if event == "gesture" {
                for _ in 0..len {
                    if !self.history.contains(&v) {
                        break;
                    }
                    v = (v + 1) % len
                }
                self.history = [v, self.history[0]];
            }
            *c = Cue {
                event,
                variant: v,
                dir: if matches!(event, "petting" | "throw" | "walk") {
                    dir
                } else if rand_u64().is_multiple_of(2) {
                    1.
                } else {
                    -1.
                },
                speed: 0.87 + (rand_u64() % 27) as f32 / 100.,
                ..Cue::default()
            };
            if let Some(seq) = p.sequences.get(p.action(c)) {
                let total = seq.frames.len() as u64 * seq.frame_ms as u64 * seq.repeats as u64;
                if let Some((k, end)) = &mut self.event {
                    if *k == event {
                        *end = now + Duration::from_millis(total)
                    }
                }
            }
        } else {
            c.age = now.saturating_duration_since(self.start).as_secs_f32()
        }
        if matches!(event, "petting" | "walk") {
            c.dir = dir
        }
        c.gain = gain;
        c.beat = beat;
        let mut sampled = *c;
        if event == "typing" {
            sampled.speed *= 0.7 + intensity;
            sampled.gain *= 0.8 + intensity * 0.5
        }
        if event == "gesture" {
            sampled.gain *= 0.9 + (c.variant % 5) as f32 * 0.05
        }
        let target = Pose::sample(p, sampled, time);
        let ms = p
            .sequences
            .get(p.action(c))
            .map_or(180., |s| s.transition_ms as f32);
        self.anim.pose.angle = (self.anim.pose.angle + TAU * 0.5).rem_euclid(TAU) - TAU * 0.5;
        self.anim.pose.smooth(target, 1. - (-dt * 3000. / ms).exp());
    }
}
fn priority(e: &str) -> u8 {
    match e {
        "landing" => 5,
        "petting" => 4,
        "wake" | "return" | "achievement" | "reminder" => 3,
        "gesture" | "rare" => 0,
        _ => 1,
    }
}
use crate::{companion::CompanionState, skin_engine::CompanionMood, win_monitor::MonitorWorkArea};
impl CompanionState {
    pub fn motion_busy(&self) -> bool {
        let a = &self.activity;
        a.is_in_call
            || a.is_watching
            || a.is_typing
            || matches!(
                a.activity.as_str(),
                "coding"
                    | "vibecoding"
                    | "reading"
                    | "working"
                    | "typing"
                    | "writing"
                    | "meeting"
                    | "video"
                    | "design"
            )
    }

    pub fn motion_tick(
        &mut self,
        wa: MonitorWorkArea,
        pos: (i32, i32),
        idle: u64,
        now: Instant,
        dt: f32,
    ) {
        let (cx, _, l, t, r, b) = self.pet_screen_bounds();
        let body = (l..=r).contains(&pos.0) && (t..=b).contains(&pos.1);
        let (min, max, _, _) = self.drag_bounds(wa);
        let sleep = self.sleeping || self.settings.dnd;
        let busy = self.motion_busy();
        let quiet = self.settings.motion_auto && busy;
        let blocked = sleep
            || busy
            || self.fullscreen
            || self.user_hidden
            || self.hidden_for_fs
            || self.is_menu_open()
            || self.is_radial_active()
            || self.file_drag_over
            || self.stuck_wall.is_some()
            || self.break_reminded
            || self.bubbles.iter().any(|b| b.alarm().is_some());
        let a = &self.activity;
        let m = &mut self.motion;
        let level = self.settings.motion_level.min(3);
        let (gain, lo, hi) = LEVELS[level as usize];
        if m.level != level {
            m.level = level;
            m.next_idle = after(now, lo, hi)
        }
        let manual = self.dragging || self.flying || self.gravity_dropping;
        let allow = self.settings.motion_petting && !manual && !sleep;
        if let Some(prev) = m.cursor.replace(pos) {
            let distance = |p: (i32, i32)| {
                (pos.0 as f32 - p.0 as f32).hypot(pos.1 as f32 - p.1 as f32)
                    / self.dpi_scale.max(0.5)
            };
            let dist = distance(prev);
            if allow && body && dist < 45. {
                if m.stroke == 0. {
                    m.stroke_origin = prev;
                }
                m.stroke = (m.stroke + dist - 35. * dt).max(0.);
                // A straight pass across the pet is not a back-and-forth stroke.
                if m.stroke > 55. && m.stroke > distance(m.stroke_origin) + 12. {
                    m.fire("petting", now);
                    m.stroke = 0.;
                }
            } else {
                m.stroke = 0.;
            }
        }
        if m.air && !self.flying {
            m.fire("landing", now)
        }
        m.air = self.flying;
        if m.asleep && !sleep {
            m.fire("wake", now)
        } else if m.inactive && idle < 1000 && !sleep {
            m.fire("return", now)
        }
        m.asleep = sleep;
        m.inactive = idle >= 60000;
        let edge = self.stuck_wall.is_some() || self.win_x <= min || self.win_x >= max;
        if edge && !m.edge {
            m.fire("edge", now)
        }
        m.edge = edge;
        if m.event.is_some_and(|(k, end)| {
            now >= end
                || sleep
                || manual
                || ((quiet || blocked || self.idle_scene != IdleSceneKind::None)
                    && priority(k) == 0)
                || (!allow && k == "petting")
        }) {
            m.event = None
        }
        let scene = scene(self.idle_scene);
        let context = if a.is_in_call {
            "call"
        } else if a.is_watching && !a.is_typing {
            "video"
        } else if a.is_cleaning {
            "clean"
        } else if a.is_typing {
            "typing"
        } else if a.is_music || a.activity == "music" {
            "music"
        } else {
            match a.activity.as_str() {
                "coding" | "vibecoding" => "coding",
                "gaming" => "gaming",
                "reading" => "reading",
                _ => scene,
            }
        };
        if m.event.is_none()
            && !blocked
            && !manual
            && context == "idle"
            && self.mood_until.is_none()
        {
            if now >= m.next_rare {
                m.fire("rare", now);
                m.next_rare = after(now, 180, 480)
            } else if now >= m.next_idle {
                m.fire("gesture", now);
                m.next_idle = after(now, lo, hi)
            }
        }
        let event =
            if self.dragging {
                "drag"
            } else if self.parachute.glide() {
                "idle"
            } else if self.flying {
                "throw"
            } else if sleep {
                "sleep"
            } else if self.file_drag_over {
                "files"
            } else if let Some((k, _)) = m.event.filter(|(k, _)| priority(k) > 0) {
                k
            } else if self.bubbles.iter().any(|b| b.alarm().is_some()) || self.break_reminded {
                "reminder"
            } else if self.mood_until.is_some()
                && matches!(self.mood, CompanionMood::Happy | CompanionMood::Excited)
            {
                "joy"
            } else if self.mood_until.is_some() && self.mood == CompanionMood::Surprised {
                "surprise"
            } else if context != "idle" {
                context
            } else if let Some((k, _)) = m.event {
                k
            } else if m.inactive {
                "inactive"
            } else {
                "idle"
            };
        let dir = match event {
            "throw" => self.fly_vx,
            "walk" => self.walk_dir as f32,
            "petting" if pos.0 < cx => -1.,
            _ => 1.,
        };
        let beat =
            (self.audio_bands[0] * 0.55 + self.audio_bands[1] * 0.3 + self.beat_bounce * 0.09)
                .clamp(0., 1.);
        let now_sec = now.duration_since(self.start_time).as_secs_f32();
        m.advance(
            &self.compiled_skin.motion,
            event,
            now,
            dt,
            now_sec,
            dir.signum(),
            (self.last_typing_cpm.max(160.) / 520.).min(1.),
            beat,
            if quiet && !manual { gain * 0.35 } else { gain },
        );
        if self.stuck_wall.is_some() {
            // Keep the stuck pet firmly anchored to its slime pad.
            m.anim.pose.dx = 0.;
            m.anim.pose.dy = 0.;
            m.anim.pose.tilt = 0.;
            m.anim.pose.squash = 0.;
            m.anim.pose.angle = 0.;
        } else if self.parachute.glide() {
            // Suspend the entire skin (including its face and accessories) from the lines.
            m.anim.pose.angle = -self.parachute.tilt();
        }
        let anim = m.anim;
        let prev_sig = m.last_visual_sig;
        let remote_connected = self.remote_handle.as_ref().is_some_and(|r| r.is_connected());
        let visible_anywhere = !self.is_desktop_hidden() || remote_connected;
        if visible_anywhere {
            let sig = motion_visual_signature(
                &self.compiled_skin,
                anim,
                now_sec,
                self.settings.dock_to_taskbar,
            );
            let continuous_vfx = anim.has_local_motion()
                || anim.pose.scan > 0.02
                || anim.pose.drop > 0.1
                || anim.pose.spark > 0.1
                || self.has_continuous_stage_vfx(now);
            if sig != prev_sig || continuous_vfx {
                self.motion.last_visual_sig = sig;
                self.needs_redraw = true;
            }
        }
    }
}

fn motion_visual_signature(
    skin: &CompiledSkin,
    anim: Animation,
    now_sec: f32,
    docked_floor: bool,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    let a = anim.pose;
    let ox = (a.dx + a.tilt * 8.0).round() as i32;
    let raw_oy = (a.dy + a.squash * 4.0).round() as i32;
    let oy = if docked_floor { raw_oy.min(0) } else { raw_oy };
    mix(ox as u64);
    mix(oy as u64);
    let ang_q = if a.angle.abs() >= 0.5_f32.to_radians() {
        (a.angle * 200.0).round() as i32
    } else {
        0
    };
    mix(ang_q as u64);
    mix(((1.0 - a.fade).clamp(0.06, 1.0) * 64.0).round() as u64);
    mix((a.hot.max(0.0) * 32.0).round() as u64);
    mix((a.glow.max(0.0) * 32.0).round() as u64);
    mix((a.trail.max(0.0) * 32.0).round() as u64);
    mix((a.light.max(0.0) * 32.0).round() as u64);
    mix((a.heart.max(0.0) * 32.0).round() as u64);
    // Body breathing toggle bucket (base <-> idle2 every ~526ms)
    mix(((now_sec * 1.9) as i32) as u64);
    if let Some(seq_frame) = skin.motion.frame(&anim.cue) {
        for b in seq_frame.bytes() {
            mix(b as u64);
        }
    }
    // Quantize animated skin parts so moving ears/tails/wings trigger redraws only when pixels shift.
    let quiet = if anim.cue.event == "sleep" { 0.12 } else { 1.0 };
    for p in &skin.motion.parts {
        let phase = now_sec * TAU * 1000.0 / p.period_ms.max(1) as f32 + p.phase.to_radians();
        let strength = p.amplitude * anim.cue.gain * quiet;
        let m = phase.sin() * strength;
        match p.motion.as_str() {
            "slide" | "lift" => mix(m.round() as i32 as u64),
            "rotate" => mix((m * 2.0).round() as i32 as u64),
            "wave" => mix((phase * 4.0).round() as i32 as u64),
            "pulse" => mix((((0.55 + 0.4 * phase.sin()) + a.light * 0.4).min(1.0) * 32.0).round() as u64),
            _ => {}
        }
    }
    h
}

pub fn preview(st: &mut crate::skin_engine::RenderState, skin: &CompiledSkin, cue: Cue) {
    use IdleSceneKind::*;
    match cue.event {
        "sleep" => {
            st.mood = CompanionMood::Sleepy;
            st.body_frame = "sleep";
            st.blink_stage = 2
        }
        "joy" | "return" | "achievement" => {
            st.mood = CompanionMood::Happy;
            st.body_frame = "happy"
        }
        "surprise" => st.mood = CompanionMood::Surprised,
        "petting" => {
            st.mood = CompanionMood::Heart;
            st.blush_alpha = 0.8
        }
        "throw" => st.fly_vel = Some([0.75, -0.25]),
        "typing" => {
            st.is_typing = true;
            st.activity = "typing".into()
        }
        "music" => {
            st.is_music = true;
            st.show_headphones = true;
            st.audio_bands = std::array::from_fn(|i| (st.vfx_time * 6. + i as f32).sin().abs())
        }
        "call" => st.is_in_call = true,
        "video" => st.is_watching = true,
        "clean" => st.is_cleaning = true,
        "coding" => st.activity = "coding".into(),
        "coffee" => st.idle_scene = CoffeeBreak,
        "butterfly" => {
            st.idle_scene = ButterflyChase;
            st.butterfly_pos = Some([125, 31])
        }
        "juggle" => st.idle_scene = Juggling,
        "walk" => st.idle_scene = Stroll,
        "hello" => st.idle_scene = WaveHello,
        "reading" => st.idle_scene = ReadingChill,
        "gaming" => st.idle_scene = GamingHandheld,
        "nap" => st.idle_scene = Nap,
        "fish" => st.idle_scene = Fishing,
        "draw" => st.idle_scene = Drawing,
        "plane" => st.idle_scene = PaperPlane,
        "celebrate" => st.idle_scene = Celebration,
        _ => {}
    }
    st.animation = Some(Animation {
        cue,
        pose: Pose::sample(&skin.motion, cue, st.vfx_time),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        events::EventBus,
        skin_engine::{render_skin, RenderState},
        skins::{load_single_skin, validate_skin_json, SKIN_PROMPT},
        storage::{AchievementsData, AppSettings},
        win_monitor::MonitorRect,
    };
    use crate::skins::builtin_ids;
    #[test]
    fn throws_never_flip() {
        for id in builtin_ids() {
            let mut p = load_single_skin(id).motion.clone().unwrap();
            for action in MOVES {
                p.reactions.insert("throw".into(), vec![(*action).into()]);
                for i in 0..80 {
                    for dir in [-1., 1.] {
                        let age = i as f32 * 0.05;
                        let cue = Cue { event: "throw", age, dir, speed: 1., gain: 1., ..Default::default() };
                        let pose = Pose::sample(&p, cue, age);
                        assert!(pose.angle.abs() < 0.8, "{id} {action}: {}", pose.angle);
                    }
                }
            }
        }
    }
    #[test]
    fn old_settings_skin_and_prompt() {
        let mut json = serde_json::to_value(AppSettings::default()).unwrap();
        json.as_object_mut()
            .unwrap()
            .retain(|k, _| !k.starts_with("motion"));
        let s: AppSettings = serde_json::from_value(json.clone()).unwrap();
        assert!(s.motion_auto && s.motion_petting && s.motion_level == 2);
        json["motionWalk"] = true.into();
        json["motionCursor"] = false.into();
        let old_settings: AppSettings = serde_json::from_value(json).unwrap();
        assert!(!old_settings.motion_petting);
        assert!(serde_json::to_value(old_settings).unwrap().get("motionWalk").is_none());
        let mut legacy: Profile = serde_json::from_str(
            r#"{"cursorCuriosity":1,"reactions":{"cursorNear":["lean"],"startle":["bounce"],"petting":["glow"]}}"#,
        ).unwrap();
        assert!(legacy.check(&load_single_skin("clawd")).is_empty());
        assert_eq!(legacy.reactions.len(), 1);
        assert!(legacy.reactions.contains_key("petting"));
        let mut skin = (*load_single_skin("clawd")).clone();
        skin.motion = None;
        let old = validate_skin_json(&serde_json::to_string(&skin).unwrap());
        assert!(old.valid);
        let raw = SKIN_PROMPT.split_once("\"motion\": {").unwrap().1;
        let mut p: Profile =
            serde_json::from_str(&format!("{{{}}}", raw.split_once("\n}").unwrap().0)).unwrap();
        assert_eq!(p.check(&skin).len(), 1);
        assert!(p.parts.is_empty());
        assert_eq!(
            p.frame(&Cue {
                event: "gesture",
                variant: 4,
                age: 0.16,
                ..Default::default()
            }),
            Some("bounce")
        );
        p.reactions.insert("music".into(), vec!["bad".into()]);
        skin.motion = Some(p);
        let res = validate_skin_json(&serde_json::to_string(&skin).unwrap());
        assert!(res.valid && res.warnings.iter().any(|w| w.contains("bad")));
    }
    #[test]
    fn cpu_and_priority() {
        let t = Instant::now();
        let mut rt = Runtime::new(t);
        for sec in 0..5 {
            rt.cpu(t + Duration::from_secs(sec), 90.);
            assert!(rt.event.is_none())
        }
        rt.cpu(t + Duration::from_secs(5), 95.);
        assert_eq!(rt.event.unwrap().0, "cpu");
        rt.event = None;
        for sec in 6..65 {
            rt.cpu(t + Duration::from_secs(sec), 90.);
            assert!(rt.event.is_none())
        }
        rt.cpu(t + Duration::from_secs(65), 95.);
        assert!(rt.event.is_some());
        rt.fire("petting", t);
        rt.fire("switch", t);
        assert_eq!(rt.event.unwrap().0, "petting");
    }
    #[test]
    fn gestures_avoid_recent_choices_and_ease_back() {
        let start = Instant::now();
        let mut rt = Runtime::new(start);
        let p = load_single_skin("clawd").motion.clone().unwrap();
        let mut recent = [usize::MAX; 2];
        for i in 0..20 {
            let at = start + Duration::from_secs(i * 4);
            rt.advance(&p, "gesture", at, 0.03, 1., 1., 0., 0., 1.);
            assert!(!recent.contains(&rt.anim.cue.variant));
            recent = [rt.anim.cue.variant, recent[0]];
            rt.advance(
                &p,
                "idle",
                at + Duration::from_secs(2),
                0.03,
                1.,
                1.,
                0.,
                0.,
                1.,
            );
        }
        let mut pose = Pose {
            dx: 10.,
            ..Default::default()
        };
        pose.smooth(Pose::default(), 0.25);
        assert_eq!(pose.dx, 7.5);
    }
    #[test]
    fn cursor_passes_keep_pet_in_place_and_strokes_still_work() {
        let now = Instant::now();
        for scale in [1., 1.5, 2.] {
            let (bus, _rx) = EventBus::new();
            let mut c = CompanionState::new(
                bus,
                AppSettings::default(),
                AchievementsData::default(),
                scale,
            );
            let area = MonitorRect {
                x: -1920,
                y: 0,
                w: 1920,
                h: 1040,
            };
            let wa = MonitorWorkArea {
                work: area,
                monitor: area,
            };
            let (min, max, _, _) = c.drag_bounds(wa);
            c.win_x = (min + max) / 2;
            c.win_y = 400;
            let home = (c.win_x, c.win_y);
            let (cx, cy, l, _, r, _) = c.pet_screen_bounds();
            let mut t = now;
            for x in [l - 500, cx, r + 500, l - 500]
                .into_iter()
                .chain((l..=r).step_by(10))
            {
                t += Duration::from_millis(30);
                c.motion_tick(wa, (x, cy), 0, t, 0.03);
                assert_eq!((c.win_x, c.win_y), home);
                assert_eq!(c.motion.anim.cue.event, "idle");
            }
            for dx in [-10, 10].into_iter().cycle().take(12) {
                t += Duration::from_millis(30);
                c.motion_tick(wa, (cx + dx, cy), 0, t, 0.03);
            }
            assert_eq!(c.motion.anim.cue.event, "petting");
            assert_eq!((c.win_x, c.win_y), home);
            c.sleeping = true;
            c.motion_tick(wa, (cx, cy), 0, t, 0.03);
            assert_eq!(c.motion.anim.cue.event, "sleep");
            c.sleeping = false;
            c.motion_tick(wa, (cx, cy), 0, t, 0.03);
            assert_eq!(c.motion.anim.cue.event, "wake");
        }
    }
    #[test]
    fn builtin_motion_coverage() {
        let mut stage = PixelStage::new();
        for id in builtin_ids() {
            let raw_skin = load_single_skin(id);
            let mut p = raw_skin.motion.clone().unwrap();
            assert_eq!(p.check(&raw_skin), Vec::<String>::new(), "{id}");
            let skin = CompiledSkin::compile(raw_skin);
            assert!(p.idle_gestures.len() >= 6 && !p.parts.is_empty());
            for &(event, _, _) in EVENTS {
                if event != "idle" {
                    assert!(!p.choices(event).is_empty(), "{id} {event}")
                }
                if matches!(event, "joy" | "surprise") {
                    assert!(p.choices(event).len() >= 3)
                }
                if matches!(event, "wake" | "sleep") {
                    assert!(p.choices(event).len() >= 2)
                }
                let mut frames = vec![];
                for age in [0.1, 0.35, 0.85] {
                    let mut st = RenderState {
                        vfx_time: age,
                        ..Default::default()
                    };
                    preview(
                        &mut st,
                        &skin,
                        Cue {
                            event,
                            age,
                            ..Default::default()
                        },
                    );
                    render_skin(&mut stage, &skin, &st);
                    assert!(
                        stage.pixels.iter().filter(|p| p.3 > 0).count() > 150,
                        "{id} {event}"
                    );
                    frames.push(stage.pixels.clone());
                }
                if event == "idle" {
                    assert!(frames[0] != frames[1] || frames[1] != frames[2], "{id}")
                }
            }
        }
    }
    #[test]
    #[ignore = "writes an animation contact sheet stream for visual QA"]
    fn export_motion() {
        use std::io::Write;
        let mut file =
            std::io::BufWriter::new(std::fs::File::create("target/motion.rgba").unwrap());
        let mut stage = PixelStage::new();
        let skins: Vec<_> = builtin_ids()
            .map(|id| CompiledSkin::compile(load_single_skin(id)))
            .collect();
        for event in [
            "idle",
            "hello",
            "typing",
            "music",
            "petting",
            "throw",
            "landing",
            "sleep",
            "wake",
            "rare",
        ] {
            for i in 0..24 {
                let age = i as f32 / 16.;
                let mut row = vec![0; STAGE_W * STAGE_H * 4 * skins.len()];
                for (j, skin) in skins.iter().enumerate() {
                    let mut st = RenderState {
                        vfx_time: age,
                        ..Default::default()
                    };
                    preview(
                        &mut st,
                        skin,
                        Cue {
                            event,
                            age,
                            variant: usize::from(event == "rare"),
                            beat: (age * 7.).sin().max(0.),
                            ..Default::default()
                        },
                    );
                    render_skin(&mut stage, skin, &st);
                    for (y, line) in stage
                        .to_rgba_scaled(STAGE_W, STAGE_H)
                        .as_chunks::<{ 4 * STAGE_W }>().0.iter()
                        .enumerate()
                    {
                        let start = (y * skins.len() + j) * 4 * STAGE_W;
                        row[start..start + line.len()].copy_from_slice(line);
                    }
                }
                file.write_all(&row).unwrap();
            }
        }
    }

    #[test]
    fn pose_angle_rotates_composited_pixels_and_docked_floor_clamps_feet() {
        let clawd = CompiledSkin::compile(load_single_skin("clawd"));
        let mut st_upright = RenderState::default();
        st_upright.animation = Some(Animation {
            cue: Cue::default(),
            pose: Pose::default(),
        });
        let mut upright = PixelStage::new();
        render_skin(&mut upright, &clawd, &st_upright);

        let mut st_rot = RenderState::default();
        st_rot.animation = Some(Animation {
            cue: Cue::default(),
            pose: Pose {
                angle: 0.45,
                ..Default::default()
            },
        });
        let mut rotated = PixelStage::new();
        render_skin(&mut rotated, &clawd, &st_rot);
        let diff = upright
            .pixels
            .iter()
            .zip(rotated.pixels.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(diff > 100, "Pose.angle=0.45 rad must visibly rotate pixels (diff={diff})");

        // Downward pose.dy while docked_floor must NOT slice feet below foot_floor_y
        let mut st_dock_0 = RenderState::default();
        st_dock_0.docked_floor = true;
        st_dock_0.animation = Some(Animation::default());
        let mut dock0 = PixelStage::new();
        render_skin(&mut dock0, &clawd, &st_dock_0);

        let mut st_dock_down = RenderState::default();
        st_dock_down.docked_floor = true;
        st_dock_down.animation = Some(Animation {
            cue: Cue::default(),
            pose: Pose {
                dy: 8.0,
                squash: 1.0,
                ..Default::default()
            },
        });
        let mut dock_down = PixelStage::new();
        render_skin(&mut dock_down, &clawd, &st_dock_down);
        assert_eq!(
            dock0.pixels, dock_down.pixels,
            "docked_floor must clamp downward composite oy <= 0 so feet are never sliced off"
        );
    }

    #[test]
    fn remote_hidden_without_connection_does_not_force_redraws() {
        let (bus, _rx) = EventBus::new();
        let mut settings = AppSettings::default();
        settings.remote_display_mode = "phone_only".to_string();
        let mut c = crate::companion::CompanionState::new(
            bus,
            settings,
            AchievementsData::default(),
            1.0,
        );
        c.remote_hidden = true;
        c.needs_redraw = false;
        let area = MonitorRect { x: 0, y: 0, w: 1920, h: 1040 };
        let wa = crate::win_monitor::MonitorWorkArea { monitor: area, work: area };
        c.motion_tick(wa, (500, 500), 0, Instant::now(), 0.03);
        assert!(
            !c.needs_redraw,
            "phone_only with no connected remote must not force idle redraws"
        );
    }

    #[test]
    fn dance_step_has_zero_seam_across_torso_and_composite_rotates_around_pivot() {
        for time in [0.1_f32, 0.5, 1.23] {
            for dx in [-30.0_f32, -15.0, -1.0, -0.01, 0.0, 0.01, 1.0, 15.0, 30.0] {
                assert_eq!(
                    dance_step(dx, time),
                    0.0,
                    "dance_step must be exactly 0.0 inside torso |dx| <= 30 (dx={dx}, time={time})"
                );
            }
            let s = (time * 12.0).sin();
            assert!((dance_step(38.0, time) - s).abs() < 1e-5);
            assert!((dance_step(-38.0, time) + s).abs() < 1e-5);
        }

        // Verify Animation::composite rotates around the passed (cx, cy) pivot, not (STAGE_CX, STAGE_CY).
        let clawd = CompiledSkin::compile(load_single_skin("clawd"));
        let cx = 45i32;
        let cy = 55i32;
        let mut stage = PixelStage::new();
        stage.layer = vec![Rgba::TRANSPARENT; STAGE_W * STAGE_H];
        let pivot_col = Rgba(255, 0, 0, 255);
        let arm_col = Rgba(0, 255, 0, 255);
        stage.layer[cy as usize * STAGE_W + cx as usize] = pivot_col;
        stage.layer[cy as usize * STAGE_W + (cx + 20) as usize] = arm_col;

        let anim = Animation {
            cue: Cue::default(),
            pose: Pose {
                angle: std::f32::consts::FRAC_PI_2,
                ..Default::default()
            },
        };
        anim.composite(&mut stage, &clawd, cx, cy, 0.0, false);

        assert_eq!(
            stage.pixels[cy as usize * STAGE_W + cx as usize],
            pivot_col,
            "pivot pixel (cx, cy) must remain stationary under rotation"
        );
        assert_eq!(
            stage.pixels[(cy + 20) as usize * STAGE_W + cx as usize],
            arm_col,
            "(cx + 20, cy) must rotate 90 degrees clockwise around (cx, cy) to (cx, cy + 20)"
        );
    }
}
