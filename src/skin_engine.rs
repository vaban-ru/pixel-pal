//! Pure-Rust crisp pixel-art rendering engine for Pixel Pal (180x158 virtual stage).
//! Compiles skin sprites into cached pixel buffers for sub-millisecond frame rendering.

use std::collections::HashMap;
use std::sync::Arc;

use crate::activity_sprites::{ACTIVITY_PROP_COLORS, DEFAULT_ACTIVITY_SPRITES};
use crate::skins::{EyeFrameSpecRaw, SkinJson, SpriteDef};

pub const STAGE_W: usize = 180;
pub const STAGE_H: usize = 158;
pub const STAGE_CX: i32 = (STAGE_W as i32) / 2;
pub const STAGE_CY: i32 = (STAGE_H as i32) / 2 + 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const TRANSPARENT: Self = Self(0, 0, 0, 0);

    pub fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.strip_prefix('#')?;
        if h.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some(Self(r, g, b, 255))
    }

    #[inline]
    pub fn with_alpha(self, alpha: f32) -> Self {
        let a = ((self.3 as f32) * alpha.clamp(0.0, 1.0)).round() as u8;
        Self(self.0, self.1, self.2, a)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionMood {
    Neutral,
    Happy,
    Excited,
    Surprised,
    Angry,
    Sleepy,
    Talking,
    Heart,
    Sad,
    Bored,
    Thinking,
    Focus,
    Suspicious,
    Smug,
    Glitch,
    Dizzy,
    Wink,
    Yawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleSceneKind {
    None,
    CoffeeBreak,
    ButterflyChase,
    Juggling,
    Stroll,
    WaveHello,
    ReadingChill,
    GamingHandheld,
    NapPillow,
}

#[derive(Clone, Debug)]
pub struct RenderState {
    pub mood: CompanionMood,
    pub blink_stage: u8, // 0 = open, 1 = half, 2 = shut
    pub talk_phase: u8,  // 0 = closed, 1 = talkA, 2 = talkB
    pub gaze_x: f32,
    pub gaze_y: f32,
    pub bob_y: f32,
    pub shake_x: f32,
    pub walk_x: f32,
    pub pupil_size: &'static str, // "S" | "M" | "L"
    pub body_frame: &'static str, // "base" | "idle2" | "bounce" | "happy" | "sleep" | "angry"
    pub idle_scene: IdleSceneKind,
    pub scene_progress: f32,
    pub butterfly_pos: Option<[i32; 2]>,
    pub stroll_dir: i32,
    pub blush_alpha: f32,
    pub glitch_intensity: f32,
    pub petting_level: f32,
    pub vfx_time: f32,
    pub show_shadow: bool,
    pub show_pillow: bool,
    pub docked_floor: bool,
    pub prefer_left: bool,
    pub activity: String,
    pub is_typing: bool,
    pub is_music: bool,
    pub is_watching: bool,
    pub is_cleaning: bool,
    pub is_in_call: bool,
    pub eating_cursor: bool,
    pub fly_vel: Option<[f32; 2]>,
    pub is_watching_task: bool,
    pub anim_frame: u32,
    pub show_headphones: bool,
    pub audio_bands: [f32; 5],
    pub equipped_accessory: Option<String>,
}

impl Default for RenderState {
    fn default() -> Self {
        Self {
            mood: CompanionMood::Neutral,
            blink_stage: 0,
            talk_phase: 0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            bob_y: 0.0,
            shake_x: 0.0,
            walk_x: 0.0,
            pupil_size: "M",
            body_frame: "base",
            idle_scene: IdleSceneKind::None,
            scene_progress: 0.0,
            butterfly_pos: None,
            stroll_dir: 0,
            blush_alpha: 0.0,
            glitch_intensity: 0.0,
            petting_level: 0.0,
            vfx_time: 0.0,
            show_shadow: true,
            show_pillow: false,
            docked_floor: false,
            prefer_left: false,
            activity: "idle".to_string(),
            is_typing: false,
            is_music: false,
            is_watching: false,
            is_cleaning: false,
            is_in_call: false,
            eating_cursor: false,
            fly_vel: None,
            is_watching_task: false,
            anim_frame: 0,
            show_headphones: false,
            audio_bands: [0.0; 5],
            equipped_accessory: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SpriteBounds {
    pub min_x: i32,
    pub max_x: i32,
    pub min_y: i32,
    pub max_y: i32,
}

pub struct CompiledFrame {
    pub width: i32,
    pub height: i32,
    /// Straight RGBA8 pixels (alpha 0 = transparent, 255 = opaque).
    pub pixels: Vec<Rgba>,
}

pub struct CompiledSprite {
    pub anchor: [i32; 2],
    pub width: i32,
    pub height: i32,
    pub bounds: SpriteBounds,
    pub frames: HashMap<String, CompiledFrame>,
    pub first_frame: String,
}

impl CompiledSprite {
    fn frame(&self, name: &str) -> Option<&CompiledFrame> {
        self.frames
            .get(name)
            .or_else(|| self.frames.get(&self.first_frame))
    }
}

/// Pre-compiled skin ready for ultra-fast pixel blitting.
pub struct CompiledSkin {
    pub skin: Arc<SkinJson>,
    pub sprites: HashMap<String, CompiledSprite>,
    pub props: HashMap<String, CompiledSprite>,
    pub eye_offset: [i32; 2],
    pub mouth_offset: [i32; 2],
    pub face_base_name: String,
    pub mouth_name: String,
    pub rel_left: i32,
    pub rel_right: i32,
    pub rel_top: i32,
    pub rel_bottom: i32,
}

fn build_palette(skin: &SkinJson) -> HashMap<String, Rgba> {
    let mut raw: HashMap<String, String> = HashMap::new();
    for &(k, v) in ACTIVITY_PROP_COLORS {
        raw.insert(k.to_string(), v.to_string());
    }
    for &(k, v) in &[
        ("main", "#7dd3fc"),
        ("light", "#e0f2fe"),
        ("dark", "#1e293b"),
        ("hi", "#ffffff"),
        ("rim", "#94a3b8"),
        ("bg", "#0f172a"),
        ("pink", "#ff6fb1"),
        ("glove", "#f2f7ff"),
        ("pupil", "#0f172a"),
        ("eyelid", "#334155"),
        ("snow", "#f8fafc"),
    ] {
        raw.insert(k.to_string(), v.to_string());
    }
    if let Some(accent) = &skin.accent {
        raw.insert("main".to_string(), accent.clone());
    }
    for (k, v) in &skin.colors {
        raw.insert(k.clone(), v.clone());
    }
    let body_col = skin
        .colors
        .get("body")
        .or_else(|| skin.colors.get("terra"))
        .or_else(|| skin.colors.get("steel"))
        .or_else(|| skin.colors.get("metal"))
        .or(skin.accent.as_ref())
        .cloned();
    if let Some(bc) = body_col {
        raw.insert("main".to_string(), bc);
    }
    let hi_col = skin
        .colors
        .get("hi")
        .or_else(|| skin.colors.get("terraHi"))
        .or_else(|| skin.colors.get("steelHi"))
        .or_else(|| skin.colors.get("highlight"))
        .or_else(|| skin.colors.get("light"))
        .cloned();
    if let Some(hc) = hi_col {
        raw.insert("light".to_string(), hc);
    }

    let mut out = HashMap::new();
    for (k, hex) in raw {
        if let Some(c) = Rgba::from_hex(&hex) {
            out.insert(k, c);
        }
    }
    out
}

fn compile_sprite_def(
    def: &SpriteDef,
    palette: &HashMap<String, Rgba>,
    mirror_src: Option<&CompiledSprite>,
) -> Option<CompiledSprite> {
    if let Some(base) = mirror_src {
        let mut frames = HashMap::new();
        for (fk, cf) in &base.frames {
            let w = cf.width as usize;
            let h = cf.height as usize;
            let mut pixels = vec![Rgba::TRANSPARENT; w * h];
            for y in 0..h {
                for x in 0..w {
                    pixels[y * w + (w - 1 - x)] = cf.pixels[y * w + x];
                }
            }
            frames.insert(
                fk.clone(),
                CompiledFrame {
                    width: cf.width,
                    height: cf.height,
                    pixels,
                },
            );
        }
        let anchor = [base.width - 1 - base.anchor[0], base.anchor[1]];
        let bounds = frames
            .get(&base.first_frame)
            .map(compute_bounds)
            .unwrap_or(base.bounds);
        return Some(CompiledSprite {
            anchor,
            width: base.width,
            height: base.height,
            bounds,
            frames,
            first_frame: base.first_frame.clone(),
        });
    }

    let frames_raw = def.frames.as_ref()?;
    if frames_raw.is_empty() {
        return None;
    }
    let keys = def.keys.as_ref();
    let first_key = if frames_raw.contains_key("base") {
        "base".to_string()
    } else {
        frames_raw.keys().next()?.clone()
    };
    let first_rows = frames_raw.get(&first_key)?;
    let height = first_rows.len() as i32;
    let width = first_rows.first().map(|r| r.chars().count()).unwrap_or(0) as i32;
    let anchor = def.anchor.unwrap_or([width / 2, height / 2]);

    let mut compiled_frames = HashMap::new();
    for (fk, rows) in frames_raw {
        let fh = rows.len() as i32;
        let fw = rows.first().map(|r| r.chars().count()).unwrap_or(0) as i32;
        let mut pixels = vec![Rgba::TRANSPARENT; (fw.max(0) as usize) * (fh.max(0) as usize)];
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                if (x as i32) >= fw || ch == '.' || ch == ' ' {
                    continue;
                }
                if let Some(kmap) = keys {
                    let mut buf = [0u8; 4];
                    let ks = ch.encode_utf8(&mut buf);
                    if let Some(cname) = kmap.get(ks) {
                        if let Some(&col) = palette.get(cname) {
                            pixels[y * (fw as usize) + x] = col;
                        }
                    }
                }
            }
        }
        compiled_frames.insert(
            fk.clone(),
            CompiledFrame {
                width: fw,
                height: fh,
                pixels,
            },
        );
    }

    let bounds = compiled_frames
        .get(&first_key)
        .map(compute_bounds)
        .unwrap_or(SpriteBounds {
            min_x: 0,
            max_x: (width - 1).max(0),
            min_y: 0,
            max_y: (height - 1).max(0),
        });

    Some(CompiledSprite {
        anchor,
        width,
        height,
        bounds,
        frames: compiled_frames,
        first_frame: first_key,
    })
}

fn compute_bounds(frame: &CompiledFrame) -> SpriteBounds {
    let w = frame.width;
    let h = frame.height;
    let mut min_x = w;
    let mut max_x = -1;
    let mut min_y = h;
    let mut max_y = -1;
    for y in 0..h {
        for x in 0..w {
            if frame.pixels[(y * w + x) as usize].3 > 0 {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }
    if max_x >= min_x && max_y >= min_y {
        SpriteBounds {
            min_x,
            max_x,
            min_y,
            max_y,
        }
    } else {
        SpriteBounds {
            min_x: 0,
            max_x: (w - 1).max(0),
            min_y: 0,
            max_y: (h - 1).max(0),
        }
    }
}

impl CompiledSkin {
    pub fn compile(skin: Arc<SkinJson>) -> Self {
        let palette = build_palette(&skin);
        let mut sprites = HashMap::new();

        // First pass: non-mirror sprites
        for (name, def) in &skin.sprites {
            if def.mirror.is_none() {
                if let Some(cs) = compile_sprite_def(def, &palette, None) {
                    sprites.insert(name.clone(), cs);
                }
            }
        }
        // Second pass: mirrored sprites
        for (name, def) in &skin.sprites {
            if let Some(ref target) = def.mirror {
                if let Some(base) = sprites.get(target) {
                    if let Some(cs) = compile_sprite_def(def, &palette, Some(base)) {
                        sprites.insert(name.clone(), cs);
                    }
                }
            }
        }

        // Compile fallback activity props tinted with this skin's palette
        let mut props = HashMap::new();
        for (&pname, def) in DEFAULT_ACTIVITY_SPRITES.iter() {
            if let Some(cs) = compile_sprite_def(def, &palette, None) {
                props.insert(pname.to_string(), cs);
            }
        }

        let face_base_name = skin
            .face_base
            .clone()
            .unwrap_or_else(|| "faceBase".to_string());
        let mouth_name = skin.mouth.clone().unwrap_or_else(|| "mouth".to_string());
        let eye_offset = skin
            .layout
            .as_ref()
            .and_then(|l| l.eye_offset)
            .unwrap_or([33, -7]);
        let mouth_offset = skin
            .layout
            .as_ref()
            .and_then(|l| l.mouth_offset)
            .unwrap_or([0, 21]);

        let (rel_left, rel_right, rel_top, rel_bottom) =
            if let Some(fb) = sprites.get(&face_base_name) {
                (
                    fb.bounds.min_x - fb.anchor[0],
                    fb.bounds.max_x - fb.anchor[0],
                    fb.bounds.min_y - fb.anchor[1],
                    fb.bounds.max_y - fb.anchor[1],
                )
            } else {
                (-48, 48, -36, 46)
            };

        Self {
            skin,
            sprites,
            props,
            eye_offset,
            mouth_offset,
            face_base_name,
            mouth_name,
            rel_left,
            rel_right,
            rel_top,
            rel_bottom,
        }
    }

    pub fn get_prop(&self, name: &str) -> Option<&CompiledSprite> {
        self.sprites.get(name).or_else(|| self.props.get(name))
    }

    /// Virtual Y coordinate (0..STAGE_H) of the top of the pet's head + headgear.
    pub fn head_top_virtual_y(
        &self,
        equipped_accessory: Option<&str>,
        wearing_headphones: bool,
    ) -> i32 {
        let headgear_pad = match equipped_accessory {
            Some("crown") | Some("top_hat") | Some("night_cap") => 20,
            Some("halo") | Some("gold_headphones") => 15,
            _ if wearing_headphones => 15,
            _ => 0,
        };
        (STAGE_CY + self.rel_top - headgear_pad).max(4)
    }

    /// Virtual Y coordinate (0..STAGE_H) of the bottom floor right beneath the pet's feet.
    pub fn foot_floor_virtual_y(&self) -> i32 {
        STAGE_CY + self.rel_bottom + 1
    }
}

/// 180x158 virtual pixel stage buffer (straight RGBA8).
pub struct PixelStage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgba>,
    clip_max_y: i32,
}

impl PixelStage {
    pub fn new() -> Self {
        Self {
            width: STAGE_W,
            height: STAGE_H,
            pixels: vec![Rgba::TRANSPARENT; STAGE_W * STAGE_H],
            clip_max_y: STAGE_H as i32,
        }
    }

    pub fn clear(&mut self) {
        self.pixels.fill(Rgba::TRANSPARENT);
        self.clip_max_y = self.height as i32;
    }

    #[inline]
    pub fn blend_px(&mut self, x: i32, y: i32, src: Rgba) {
        if src.3 == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.clip_max_y {
            return;
        }
        let idx = (y as usize) * self.width + (x as usize);
        if src.3 == 255 {
            self.pixels[idx] = src;
            return;
        }
        let dst = self.pixels[idx];
        let sa = src.3 as u32;
        let da = dst.3 as u32;
        let inv_sa = 255 - sa;
        let out_a = sa + (da * inv_sa + 127) / 255;
        if out_a == 0 {
            return;
        }
        let r = (src.0 as u32 * sa + dst.0 as u32 * da * inv_sa / 255 + out_a / 2) / out_a;
        let g = (src.1 as u32 * sa + dst.1 as u32 * da * inv_sa / 255 + out_a / 2) / out_a;
        let b = (src.2 as u32 * sa + dst.2 as u32 * da * inv_sa / 255 + out_a / 2) / out_a;
        self.pixels[idx] = Rgba(r.min(255) as u8, g.min(255) as u8, b.min(255) as u8, out_a.min(255) as u8);
    }

    #[inline]
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: Rgba) {
        if col.3 == 0 || w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.clip_max_y);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_px(px, py, col);
            }
        }
    }

    pub fn draw_sprite(
        &mut self,
        sp: Option<&CompiledSprite>,
        frame_name: &str,
        px: i32,
        py: i32,
        tint: Option<Rgba>,
        alpha: f32,
        glitch_level: f32,
        vfx_time: f32,
    ) {
        let Some(sp) = sp else {
            return;
        };
        let Some(frame) = sp.frame(frame_name) else {
            return;
        };
        let ax = sp.anchor[0];
        let ay = sp.anchor[1];
        let fw = frame.width;
        let fh = frame.height;
        let use_glitch = glitch_level > 0.05;
        let glitch_tick = (vfx_time * 18.0).floor();

        for r in 0..fh {
            let mut slice_shift = 0;
            if use_glitch {
                let band = (r / 6) as f32;
                let hash = (band * 12.9898 + glitch_tick * 78.233).sin() * 43758.5453;
                let frac = hash - hash.floor();
                if frac > 0.72 {
                    slice_shift = ((frac - 0.86) * 24.0 * glitch_level).round() as i32;
                }
            }
            let dy = py + r - ay;
            if dy < 0 || dy >= self.clip_max_y {
                continue;
            }
            let row_off = (r * fw) as usize;
            for c in 0..fw {
                let src = frame.pixels[row_off + c as usize];
                if src.3 == 0 {
                    continue;
                }
                let col = match tint {
                    Some(t) => t.with_alpha(alpha),
                    None => {
                        if (alpha - 1.0).abs() < 0.001 {
                            src
                        } else {
                            src.with_alpha(alpha)
                        }
                    }
                };
                self.blend_px(px + c - ax + slice_shift, dy, col);
            }
        }
    }

    /// Exports the stage scaled to (dst_w, dst_h) as straight RGBA8 (for egui::ColorImage).
    pub fn to_rgba_scaled(&self, dst_w: usize, dst_h: usize) -> Vec<u8> {
        let mut out = vec![0u8; dst_w * dst_h * 4];
        let scale = (dst_w as f32 / STAGE_W as f32)
            .min(dst_h as f32 / STAGE_H as f32)
            .max(0.1);
        let draw_w = (STAGE_W as f32 * scale).round() as usize;
        let draw_h = (STAGE_H as f32 * scale).round() as usize;
        let ox = dst_w.saturating_sub(draw_w) / 2;
        let oy = dst_h.saturating_sub(draw_h) / 2;

        for y in 0..draw_h.min(dst_h - oy) {
            let sy = ((y as f32 / scale).floor() as usize).min(STAGE_H - 1);
            for x in 0..draw_w.min(dst_w - ox) {
                let sx = ((x as f32 / scale).floor() as usize).min(STAGE_W - 1);
                let px = self.pixels[sy * STAGE_W + sx];
                let di = ((oy + y) * dst_w + (ox + x)) * 4;
                out[di] = px.0;
                out[di + 1] = px.1;
                out[di + 2] = px.2;
                out[di + 3] = px.3;
            }
        }
        out
    }

    /// Exports the 180x158 stage as premultiplied BGRA32 (PBGRA) for Direct2D IWICBitmap.
    pub fn to_pbgra32(&self, out: &mut Vec<u8>) {
        out.resize(STAGE_W * STAGE_H * 4, 0);
        for (i, px) in self.pixels.iter().enumerate() {
            let a = px.3 as u32;
            let o = i * 4;
            if a == 255 {
                out[o] = px.2;
                out[o + 1] = px.1;
                out[o + 2] = px.0;
                out[o + 3] = 255;
            } else if a == 0 {
                out[o] = 0;
                out[o + 1] = 0;
                out[o + 2] = 0;
                out[o + 3] = 0;
            } else {
                out[o] = ((px.2 as u32 * a + 127) / 255) as u8;
                out[o + 1] = ((px.1 as u32 * a + 127) / 255) as u8;
                out[o + 2] = ((px.0 as u32 * a + 127) / 255) as u8;
                out[o + 3] = px.3;
            }
        }
    }
}

fn pick_eye_frames(
    skin: &SkinJson,
    mood: CompanionMood,
    blink_stage: u8,
) -> (&'static str, &'static str) {
    let frames = skin.eyes.as_ref().and_then(|e| e.frames.as_ref());
    let has = |k: &str| frames.map(|f| f.contains_key(k)).unwrap_or(false);
    let pick = |cands: &[&'static str]| -> &'static str {
        for &c in cands {
            if has(c) {
                return c;
            }
        }
        "open"
    };

    if blink_stage == 2 {
        let f = pick(&["shut", "half", "open"]);
        return (f, f);
    }
    if blink_stage == 1 {
        let f = pick(&["half", "drowsy", "lid30", "shut", "open"]);
        return (f, f);
    }
    match mood {
        CompanionMood::Happy => {
            let f = pick(&["happy", "star", "open"]);
            (f, f)
        }
        CompanionMood::Excited => {
            let f = pick(&["star", "star2", "wide", "happy", "open"]);
            (f, f)
        }
        CompanionMood::Heart => {
            let f = pick(&["heart", "heart2", "happy", "open"]);
            (f, f)
        }
        CompanionMood::Surprised => {
            let f = pick(&["wide", "star", "open"]);
            (f, f)
        }
        CompanionMood::Angry => {
            let f = pick(&["angry", "strain", "half", "open"]);
            (f, f)
        }
        CompanionMood::Sad => {
            let f = pick(&["sad", "worried", "drowsy", "half", "open"]);
            (f, f)
        }
        CompanionMood::Bored => {
            let f = pick(&["bored", "drowsy", "half", "open"]);
            (f, f)
        }
        CompanionMood::Thinking => {
            let f = pick(&["think", "suspicious", "half", "open"]);
            (f, f)
        }
        CompanionMood::Focus => {
            let f = pick(&["focus", "squint", "lid30", "half", "open"]);
            (f, f)
        }
        CompanionMood::Suspicious => {
            let f = pick(&["suspicious", "squint", "half", "open"]);
            (f, f)
        }
        CompanionMood::Smug => {
            let f = pick(&["lid30", "half", "happy", "open"]);
            (f, f)
        }
        CompanionMood::Glitch => {
            let f = pick(&["glitch", "spiral", "wide", "open"]);
            (f, f)
        }
        CompanionMood::Dizzy => {
            let f = pick(&["spiral", "glitch", "wide", "open"]);
            (f, f)
        }
        CompanionMood::Wink => ("open", pick(&["happy", "shut", "half", "open"])),
        CompanionMood::Yawn | CompanionMood::Sleepy => {
            let f = pick(&["sleepy", "shut", "drowsy", "half", "open"]);
            (f, f)
        }
        CompanionMood::Talking | CompanionMood::Neutral => ("open", "open"),
    }
}

fn pick_body_frame<'a>(face_base: Option<&'a CompiledSprite>, hint: &'a str) -> &'a str {
    let Some(fb) = face_base else {
        return "base";
    };
    if fb.frames.contains_key(hint) {
        return hint;
    }
    if (hint == "angry" || hint == "happy") && fb.frames.contains_key("bounce") {
        return "bounce";
    }
    if (hint == "bounce" || hint == "sleep") && fb.frames.contains_key("idle2") {
        return "idle2";
    }
    if fb.frames.contains_key("base") {
        "base"
    } else {
        &fb.first_frame
    }
}

fn pick_mouth_frame<'a>(
    mouth: Option<&'a CompiledSprite>,
    mood: CompanionMood,
    talk_phase: u8,
) -> &'a str {
    let Some(m) = mouth else {
        return "neutral";
    };
    let has = |k: &str| m.frames.contains_key(k);
    let pick = |cands: &[&'a str]| -> &'a str {
        for &c in cands {
            if has(c) {
                return c;
            }
        }
        &m.first_frame
    };

    if talk_phase > 0 {
        if talk_phase == 1 && has("talkA") {
            return "talkA";
        }
        if talk_phase == 2 && has("talkB") {
            return "talkB";
        }
        if has("o") {
            return "o";
        }
    }
    match mood {
        CompanionMood::Happy | CompanionMood::Wink => pick(&["happy", "grin", "neutral"]),
        CompanionMood::Excited | CompanionMood::Heart => pick(&["grin", "happy", "neutral"]),
        CompanionMood::Surprised => pick(&["o", "small", "neutral"]),
        CompanionMood::Angry => pick(&["frown", "flat", "neutral"]),
        CompanionMood::Sad => pick(&["sad", "frown", "worried", "flat", "neutral"]),
        CompanionMood::Bored => pick(&["flat", "hmm", "neutral"]),
        CompanionMood::Thinking => pick(&["hmm", "small", "flat", "neutral"]),
        CompanionMood::Focus | CompanionMood::Suspicious => pick(&["flat", "small", "neutral"]),
        CompanionMood::Smug => pick(&["whistle", "happy", "flat", "neutral"]),
        CompanionMood::Dizzy | CompanionMood::Glitch => pick(&["dizzy", "o", "small", "neutral"]),
        CompanionMood::Yawn => pick(&["yawn", "o", "talkA", "small", "neutral"]),
        CompanionMood::Sleepy => pick(&["asleep", "small", "flat", "neutral"]),
        _ => pick(&["neutral"]),
    }
}

fn clamp_prop_y(docked: bool, foot_floor_y: i32, sp: Option<&CompiledSprite>, desired_y: i32) -> i32 {
    if !docked {
        return desired_y;
    }
    let Some(sp) = sp else {
        return desired_y;
    };
    let bottom = desired_y + (sp.bounds.max_y - sp.anchor[1]) + 1;
    if bottom > foot_floor_y {
        desired_y - (bottom - foot_floor_y)
    } else {
        desired_y
    }
}

fn draw_tiny_heart(stage: &mut PixelStage, cx0: i32, cy0: i32, col: Rgba) {
    const PTS: &[(i32, i32)] = &[
        (-2, -1), (-1, -1), (1, -1), (2, -1),
        (-3, 0), (-2, 0), (-1, 0), (0, 0), (1, 0), (2, 0), (3, 0),
        (-2, 1), (-1, 1), (0, 1), (1, 1), (2, 1),
        (-1, 2), (0, 2), (1, 2),
        (0, 3),
    ];
    for &(dx, dy) in PTS {
        stage.blend_px(cx0 + dx, cy0 + dy, col);
    }
    stage.blend_px(cx0 - 2, cy0, Rgba(255, 255, 255, (col.3 as f32 * 0.85) as u8));
}

fn draw_tiny_star(stage: &mut PixelStage, cx0: i32, cy0: i32, col: Rgba) {
    stage.fill_rect(cx0 - 1, cy0 - 1, 3, 3, col);
    for &(dx, dy) in &[(0, -3), (0, -2), (0, 2), (0, 3), (-3, 0), (-2, 0), (2, 0), (3, 0)] {
        stage.blend_px(cx0 + dx, cy0 + dy, col);
    }
    stage.blend_px(cx0, cy0, Rgba(255, 255, 255, col.3));
}

fn draw_pixel_ball(stage: &mut PixelStage, cx0: i32, cy0: i32, col: Rgba, hi: Rgba) {
    const ROWS: &[&str] = &[
        "..kkkk..",
        ".khhcck.",
        "khccccck",
        "kcccccck",
        "kcccccck",
        ".kcccck.",
        "..kkkk..",
    ];
    let ink = Rgba(0x11, 0x18, 0x27, 255);
    for (r, row) in ROWS.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            let p = match ch {
                'k' => ink,
                'h' => hi,
                'c' => col,
                _ => continue,
            };
            stage.blend_px(cx0 + c as i32 - 4, cy0 + r as i32 - 3, p);
        }
    }
}

fn draw_pixel_z(stage: &mut PixelStage, cx0: i32, cy0: i32, col: Rgba) {
    const ROWS: &[&str] = &["11111", "...1.", "..1..", ".1...", "11111"];
    for (r, row) in ROWS.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == '1' {
                stage.fill_rect(cx0 + (c as i32) * 2, cy0 + (r as i32) * 2, 2, 2, col);
            }
        }
    }
}

fn draw_aligned_glasses(
    stage: &mut PixelStage,
    eye_l: &CompiledSprite,
    eye_r: &CompiledSprite,
    eye_lx: i32,
    eye_rx: i32,
    eye_y: i32,
    mode: &str,
) {
    let pad = 2;
    let lx0 = eye_lx - eye_l.anchor[0] - pad;
    let ly0 = eye_y - eye_l.anchor[1] - pad;
    let lx1 = lx0 + eye_l.width + pad * 2 - 1;
    let ly1 = ly0 + eye_l.height + pad * 2 - 1;

    let rx0 = eye_rx - eye_r.anchor[0] - pad;
    let ry0 = eye_y - eye_r.anchor[1] - pad;
    let rx1 = rx0 + eye_r.width + pad * 2 - 1;
    let ry1 = ry0 + eye_r.height + pad * 2 - 1;

    let frame_outer = Rgba(0x11, 0x18, 0x27, 255);
    let frame_inner = match mode {
        "3d" => Rgba(0xf8, 0xfa, 0xfc, 255),
        "vibe" => Rgba(0x6d, 0x28, 0xd9, 255),
        "deal" => Rgba(0x11, 0x18, 0x27, 255),
        _ => Rgba(0x33, 0x41, 0x55, 255),
    };
    let frame_hi = match mode {
        "3d" => Rgba(0xe2, 0xe8, 0xf0, 255),
        "vibe" => Rgba(0xc0, 0x84, 0xfc, 255),
        "deal" => Rgba(0xff, 0xff, 0xff, 255),
        _ => Rgba(0x64, 0x74, 0x8b, 255),
    };

    let draw_lens_frame = |stage: &mut PixelStage, x0: i32, y0: i32, x1: i32, y1: i32, tint: Option<Rgba>| {
        if let Some(t) = tint {
            stage.fill_rect(x0 + 2, y0 + 2, (x1 - x0 - 3).max(0), (y1 - y0 - 3).max(0), t);
        }
        for x in (x0 + 1)..=(x1 - 1) {
            stage.blend_px(x, y0, frame_outer);
            stage.blend_px(x, y0 + 1, frame_inner);
            stage.blend_px(x, y1, frame_outer);
            stage.blend_px(x, y1 - 1, frame_inner);
        }
        for y in (y0 + 1)..=(y1 - 1) {
            stage.blend_px(x0, y, frame_outer);
            stage.blend_px(x0 + 1, y, frame_inner);
            stage.blend_px(x1, y, frame_outer);
            stage.blend_px(x1 - 1, y, frame_inner);
        }
        stage.blend_px(x0 + 2, y0 + 1, frame_hi);
        stage.blend_px(x0 + 3, y0 + 1, frame_hi);
        let glint = if mode == "vibe" {
            Rgba(0xe8, 0x79, 0xf9, 217)
        } else {
            Rgba(0x38, 0xbd, 0xf8, 217)
        };
        stage.blend_px(x0 + 4, y0 + 3, glint);
        stage.blend_px(x0 + 5, y0 + 3, glint);
        stage.blend_px(x0 + 3, y0 + 4, glint);
        stage.blend_px(x0 + 4, y0 + 4, glint);
        if mode == "vibe" {
            let g2 = Rgba(0x38, 0xbd, 0xf8, 191);
            stage.blend_px(x0 + 7, y0 + 3, g2);
            stage.blend_px(x0 + 6, y0 + 4, g2);
            stage.blend_px(x0 + 5, y0 + 5, g2);
        }
    };

    if mode == "deal" {
        for (x0, y0, x1, y1) in [(lx0, ly0, lx1, ly1), (rx0, ry0, rx1, ry1)] {
            stage.fill_rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1, Rgba(0x0b, 0x0f, 0x19, 255));
            for i in 0..6 {
                stage.blend_px(x0 + 4 + i, y0 + 2 + i, Rgba(255, 255, 255, 255));
                stage.blend_px(x0 + 5 + i, y0 + 2 + i, Rgba(255, 255, 255, 255));
                stage.blend_px(x0 + 10 + i, y0 + 2 + i, Rgba(0xe2, 0xe8, 0xf0, 255));
            }
        }
    } else if mode == "3d" {
        draw_lens_frame(stage, lx0, ly0, lx1, ly1, Some(Rgba(0xef, 0x44, 0x44, 82)));
        draw_lens_frame(stage, rx0, ry0, rx1, ry1, Some(Rgba(0x22, 0xd3, 0xee, 82)));
    } else if mode == "vibe" {
        let t = Some(Rgba(0x1e, 0x1b, 0x4b, 140));
        draw_lens_frame(stage, lx0, ly0, lx1, ly1, t);
        draw_lens_frame(stage, rx0, ry0, rx1, ry1, t);
    } else {
        draw_lens_frame(stage, lx0, ly0, lx1, ly1, None);
        draw_lens_frame(stage, rx0, ry0, rx1, ry1, None);
    }

    let bridge_y = (ly0 + ly1) / 2 - 2;
    for x in (lx1 + 1)..=(rx0 - 1) {
        stage.blend_px(x, bridge_y - 1, frame_outer);
        stage.blend_px(x, bridge_y, frame_inner);
        stage.blend_px(x, bridge_y + 1, frame_outer);
    }

    let temple_y = ly0 + 5;
    for i in 1..=4 {
        stage.blend_px(lx0 - i, temple_y, frame_outer);
        stage.blend_px(lx0 - i, temple_y + 1, frame_inner);
        stage.blend_px(rx1 + i, temple_y, frame_outer);
        stage.blend_px(rx1 + i, temple_y + 1, frame_inner);
    }
}

pub fn render_skin(stage: &mut PixelStage, compiled: &CompiledSkin, state: &RenderState) {
    stage.clear();

    let walk_x = state.walk_x.round() as i32;
    let shake_x = state.shake_x.round() as i32;
    let bob_y = if state.docked_floor {
        (state.bob_y.round() as i32).min(0)
    } else {
        state.bob_y.round() as i32
    };

    let cx = STAGE_CX + walk_x + shake_x;
    let cy = STAGE_CY + bob_y;

    let base_body_top = STAGE_CY + compiled.rel_top;
    let body_top = cy + compiled.rel_top;
    let body_left = cx + compiled.rel_left;
    let body_right = cx + compiled.rel_right;
    let body_half_w = ((compiled.rel_right - compiled.rel_left) / 2).max(20);
    let base_body_bottom = STAGE_CY + compiled.rel_bottom;
    let foot_floor_y = base_body_bottom + 1;
    let body_bottom = cy + compiled.rel_bottom;
    let side_sign = if state.prefer_left { -1 } else { 1 };

    let vfx_time = state.vfx_time;
    let glitch_level = if state.glitch_intensity > 0.0 {
        state.glitch_intensity
    } else if state.mood == CompanionMood::Glitch {
        0.85
    } else {
        0.0
    };

    if state.docked_floor {
        stage.clip_max_y = foot_floor_y.clamp(0, STAGE_H as i32);
    }

    let scene = state.idle_scene;
    let scene_p = state.scene_progress.clamp(0.0, 1.0);
    let draw_pillow = state.show_pillow || scene == IdleSceneKind::NapPillow;

    // 0. Ground shadow
    if state.show_shadow && !draw_pillow && !state.docked_floor {
        let lift_px = (-bob_y).max(0) as f32;
        let s_scale = (1.0 - lift_px * 0.025).max(0.6);
        let s_alpha = (0.22 - lift_px * 0.008).max(0.08);
        let s_rx = ((body_half_w as f32 * 0.68 * s_scale).round() as i32).max(18);
        let s_ry = ((3.5 * s_scale).round() as i32).max(2);
        let s_y = (base_body_bottom + 2).min(STAGE_H as i32 - 5);
        let s_x = STAGE_CX + walk_x;
        let col = Rgba(8, 12, 22, (s_alpha * 255.0).round() as u8);
        let denom = (s_ry as f32 + 0.8) * (s_ry as f32 + 0.8);
        let mut dy = -s_ry;
        while dy <= s_ry {
            let span = (s_rx as f32 * (1.0 - (dy * dy) as f32 / denom).max(0.0).sqrt()).round() as i32;
            if span > 0 {
                stage.fill_rect(s_x - span, s_y + dy, span * 2, 2, col);
            }
            dy += 2;
        }
    }

    // 0.5. Pillow & stroll dust puffs
    if draw_pillow {
        let pillow_sp = compiled.get_prop("propPillow");
        let py = clamp_prop_y(
            state.docked_floor,
            foot_floor_y,
            pillow_sp,
            (base_body_bottom - 2).min(STAGE_H as i32 - 12),
        );
        stage.draw_sprite(pillow_sp, "on", STAGE_CX + walk_x, py, None, 1.0, 0.0, vfx_time);
    }

    if scene == IdleSceneKind::Stroll && state.stroll_dir != 0 {
        let dust_phase = if ((vfx_time * 7.0) as i32) % 2 == 0 { "a" } else { "b" };
        let dust_x = cx - state.stroll_dir * (body_half_w.min(42) + 4);
        let dust_sp = compiled.get_prop("propDustPuff");
        let dust_y = clamp_prop_y(state.docked_floor, foot_floor_y, dust_sp, base_body_bottom - 3);
        stage.draw_sprite(dust_sp, dust_phase, dust_x, dust_y, None, 1.0, 0.0, vfx_time);
    }

    let eye_lx = cx - compiled.eye_offset[0];
    let eye_rx = cx + compiled.eye_offset[0];
    let eye_y = cy + compiled.eye_offset[1];
    let mouth_x = cx + compiled.mouth_offset[0];
    let mouth_y = cy + compiled.mouth_offset[1];

    // 0.6. Flying speed lines
    if let Some([fvx, fvy]) = state.fly_vel {
        let spd = fvx.hypot(fvy);
        if spd > 0.18 {
            let nx = -fvx / spd;
            let ny = -fvy / spd;
            let px = -ny;
            let py = nx;
            let offsets = [-24.0f32, -8.0, 10.0, 24.0];
            let base_len = (10.0 + spd.min(1.0) * 14.0).round() as i32;
            for (i, &perp) in offsets.iter().enumerate() {
                let phase = (((vfx_time * 24.0) as i32 + (i as i32) * 3) % 6) * 2;
                let start_dist = (body_half_w as f32 * 0.72).round() as i32 + 4 + phase;
                let line_len = base_len - ((i as i32) % 2) * 4;
                let base_col = if i % 2 == 0 {
                    Rgba(0xe0, 0xf2, 0xfe, 255)
                } else {
                    Rgba(0x7d, 0xd3, 0xfc, 255)
                };
                let mut s = 0;
                while s < line_len {
                    let lx = (cx as f32 + px * perp + nx * (start_dist + s) as f32).round() as i32;
                    let ly = (cy as f32 + py * perp + ny * (start_dist + s) as f32).round() as i32;
                    let a = 0.75 - (s as f32 / line_len.max(1) as f32) * 0.45;
                    stage.fill_rect(lx, ly, 2, 2, base_col.with_alpha(a));
                    s += 2;
                }
            }
        }
    }

    // 1. Face / Body base
    let face_base = compiled.sprites.get(&compiled.face_base_name);
    let body_frame = pick_body_frame(face_base, state.body_frame);
    if glitch_level > 0.12 && face_base.is_some() {
        let rgb_off = (3.0 * glitch_level).round().max(2.0) as i32;
        stage.draw_sprite(
            face_base,
            body_frame,
            cx - rgb_off,
            cy,
            Some(Rgba(0x22, 0xd3, 0xee, 255)),
            0.28 * glitch_level,
            glitch_level,
            vfx_time,
        );
        stage.draw_sprite(
            face_base,
            body_frame,
            cx + rgb_off,
            cy,
            Some(Rgba(0xf4, 0x3f, 0x5e, 255)),
            0.28 * glitch_level,
            glitch_level,
            vfx_time,
        );
    }
    stage.draw_sprite(
        face_base,
        body_frame,
        cx,
        cy,
        None,
        1.0,
        if glitch_level > 0.15 { glitch_level } else { 0.0 },
        vfx_time,
    );

    // 2. Eyes + Pupils + Front overlays
    let eye_cfg = compiled.skin.eyes.as_ref();
    let eye_spr_ref = eye_cfg.and_then(|e| e.sprites.as_ref());
    let eye_l = compiled
        .sprites
        .get(eye_spr_ref.and_then(|s| s.eye_l.as_deref()).unwrap_or("eyeL"));
    let eye_r = compiled
        .sprites
        .get(eye_spr_ref.and_then(|s| s.eye_r.as_deref()).unwrap_or("eyeR"));
    let front_l = compiled
        .sprites
        .get(eye_spr_ref.and_then(|s| s.front_l.as_deref()).unwrap_or("frontL"));
    let front_r = compiled
        .sprites
        .get(eye_spr_ref.and_then(|s| s.front_r.as_deref()).unwrap_or("frontR"));
    let pupil_l = compiled
        .sprites
        .get(eye_spr_ref.and_then(|s| s.pupil_l.as_deref()).unwrap_or("pupil"));
    let pupil_r = compiled
        .sprites
        .get(eye_spr_ref.and_then(|s| s.pupil_r.as_deref()).unwrap_or("pupil"));

    let (eye_frame_l, eye_frame_r) = pick_eye_frames(&compiled.skin, state.mood, state.blink_stage);
    let eye_frames_map = eye_cfg.and_then(|e| e.frames.as_ref());
    let spec_l = eye_frames_map.and_then(|m| m.get(eye_frame_l));
    let spec_r = eye_frames_map.and_then(|m| m.get(eye_frame_r));

    let default_pupil = eye_cfg
        .and_then(|e| e.pupil_default.as_deref())
        .unwrap_or("M");
    let pupil_size = if pupil_l
        .map(|p| p.frames.contains_key(state.pupil_size))
        .unwrap_or(false)
    {
        state.pupil_size
    } else {
        default_pupil
    };

    stage.draw_sprite(eye_l, eye_frame_l, eye_lx, eye_y, None, 1.0, 0.0, vfx_time);
    stage.draw_sprite(eye_r, eye_frame_r, eye_rx, eye_y, None, 1.0, 0.0, vfx_time);

    let show_pupil = |spec: Option<&EyeFrameSpecRaw>| -> bool {
        match spec {
            Some(s) => s.pupil.as_deref() == Some("auto"),
            None => {
                state.blink_stage != 2
                    && state.mood != CompanionMood::Sleepy
                    && state.mood != CompanionMood::Yawn
            }
        }
    };
    let show_pl = show_pupil(spec_l);
    let show_pr = show_pupil(spec_r);

    if (show_pl || show_pr) && pupil_l.is_some() && eye_l.is_some() {
        let gx = state.gaze_x.clamp(-1.0, 1.0);
        let gy = state.gaze_y.clamp(-1.0, 1.0);
        let converge = eye_cfg.and_then(|e| e.converge).unwrap_or(1.0);
        let default_shift = eye_cfg.and_then(|e| e.shift).unwrap_or([3.0, 2.0]);

        let compute_pos = |eye_sp: &CompiledSprite,
                           eye_cx: i32,
                           is_right: bool,
                           spec: Option<&EyeFrameSpecRaw>|
         -> (i32, i32) {
            if let Some([mut x0, y0, mut x1, y1]) = spec.and_then(|s| s.box_rect) {
                if is_right {
                    let nx0 = eye_sp.width - 1 - x1;
                    let nx1 = eye_sp.width - 1 - x0;
                    x0 = nx0;
                    x1 = nx1;
                }
                let mid_x = (x0 + x1) as f32 / 2.0;
                let mid_y = (y0 + y1) as f32 / 2.0;
                let half_x = ((x1 - x0) as f32 / 2.0).max(0.0);
                let half_y = ((y1 - y0) as f32 / 2.0).max(0.0);
                let conv = if is_right {
                    -converge * (-gx).max(0.0)
                } else {
                    converge * gx.max(0.0)
                };
                let lx = (mid_x + gx * half_x + conv * 0.5).round() as i32;
                let ly = (mid_y + gy * half_y).round() as i32;
                (
                    eye_cx - eye_sp.anchor[0] + lx.clamp(x0, x1),
                    eye_y - eye_sp.anchor[1] + ly.clamp(y0, y1),
                )
            } else {
                (
                    (eye_cx as f32 + default_shift[0] * gx).round() as i32,
                    (eye_y as f32 + default_shift[1] * gy).round() as i32,
                )
            }
        };

        if show_pl {
            let (plx, ply) = compute_pos(eye_l.unwrap(), eye_lx, false, spec_l);
            stage.draw_sprite(pupil_l, pupil_size, plx, ply, None, 1.0, 0.0, vfx_time);
        }
        if show_pr {
            if let (Some(er), Some(pr)) = (eye_r, pupil_r) {
                let (prx, pry) = compute_pos(er, eye_rx, true, spec_r);
                stage.draw_sprite(Some(pr), pupil_size, prx, pry, None, 1.0, 0.0, vfx_time);
            }
        }
    }

    stage.draw_sprite(front_l, eye_frame_l, eye_lx, eye_y, None, 1.0, 0.0, vfx_time);
    stage.draw_sprite(front_r, eye_frame_r, eye_rx, eye_y, None, 1.0, 0.0, vfx_time);

    // 2.5. Blush cheeks
    let blush = if state.blush_alpha > 0.0 {
        state.blush_alpha.clamp(0.0, 1.0)
    } else if state.mood == CompanionMood::Heart {
        0.8
    } else {
        0.0
    };
    if blush > 0.08 {
        if let (Some(el), Some(er)) = (eye_l, eye_r) {
            let by = eye_y + (el.height as f32 * 0.5).round() as i32 + 3;
            let blx = eye_lx - (el.width as f32 * 0.15).round() as i32;
            let brx = eye_rx + (er.width as f32 * 0.15).round() as i32;
            let col = Rgba(255, 107, 157, (blush * 0.65 * 255.0).round() as u8);
            stage.fill_rect(blx - 4, by, 8, 4, col);
            stage.fill_rect(brx - 4, by, 8, 4, col);
        }
    }

    // 3. Mouth
    let mouth = compiled.sprites.get(&compiled.mouth_name);
    let act = state.activity.as_str();
    let happy_open_act = state.mood == CompanionMood::Neutral
        && state.talk_phase == 0
        && (act == "watching"
            || state.is_watching
            || act == "music"
            || state.is_music
            || act == "gaming"
            || scene == IdleSceneKind::Juggling);
    let mouth_frame = if happy_open_act {
        pick_mouth_frame(mouth, CompanionMood::Happy, 0)
    } else {
        pick_mouth_frame(mouth, state.mood, state.talk_phase)
    };
    stage.draw_sprite(mouth, mouth_frame, mouth_x, mouth_y, None, 1.0, 0.0, vfx_time);

    // 4. Reactive eyewear
    let frame_key = if state.anim_frame % 2 == 0 { "a" } else { "b" };
    if !state.is_cleaning {
        if let (Some(el), Some(er)) = (eye_l, eye_r) {
            if act == "watching" || state.is_watching {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "3d");
            } else if act == "vibecoding" {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "vibe");
            } else if act == "coding" {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "coding");
            } else if state.equipped_accessory.as_deref() == Some("deal_glasses") {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "deal");
            }
        }
    }

    // 5. Headphones & accessories
    if let Some(ref acc_name) = compiled.skin.accessory {
        if let Some(sp) = compiled.sprites.get(acc_name) {
            stage.draw_sprite(Some(sp), "on", cx, cy, None, 1.0, 0.0, vfx_time);
        }
    }
    let wear_hp =
        state.show_headphones || state.is_music || act == "music" || act == "gaming";
    if state.equipped_accessory.as_deref() == Some("gold_headphones") {
        stage.draw_sprite(
            compiled.get_prop("accGoldHeadphones"),
            "on",
            cx,
            body_top + 14,
            None,
            1.0,
            0.0,
            vfx_time,
        );
    } else if wear_hp {
        if let Some(ref hp_name) = compiled.skin.headphones {
            if let Some(sp) = compiled.sprites.get(hp_name) {
                stage.draw_sprite(Some(sp), "on", cx, cy, None, 1.0, 0.0, vfx_time);
            }
        }
    }

    // Call headset + boom mic + LED
    if state.is_in_call {
        let ear_x = body_left - 2;
        let ear_y = eye_y + 2;
        for dy in -6..=6 {
            stage.blend_px(ear_x - 2, ear_y + dy, Rgba(0x0f, 0x17, 0x2a, 255));
            stage.blend_px(ear_x - 1, ear_y + dy, Rgba(0x33, 0x41, 0x55, 255));
            stage.blend_px(ear_x, ear_y + dy, Rgba(0x47, 0x55, 0x69, 255));
            stage.blend_px(ear_x + 1, ear_y + dy, Rgba(0x1e, 0x29, 0x3b, 255));
        }
        stage.blend_px(ear_x - 1, ear_y - 4, Rgba(0x94, 0xa3, 0xb8, 255));
        stage.blend_px(ear_x - 1, ear_y - 3, Rgba(0x94, 0xa3, 0xb8, 255));
        if !wear_hp && state.equipped_accessory.as_deref() != Some("gold_headphones") {
            let band_top = body_top - 3;
            for y in band_top..=(ear_y - 6) {
                stage.blend_px(ear_x - 1, y, Rgba(0x0f, 0x17, 0x2a, 255));
                stage.blend_px(ear_x, y, Rgba(0x33, 0x41, 0x55, 255));
            }
            for x in ear_x..=body_right {
                let arch = if x < ear_x + 5 || x > body_right - 5 { 1 } else { 0 };
                stage.blend_px(x, band_top + arch, Rgba(0x0f, 0x17, 0x2a, 255));
                stage.blend_px(x, band_top + arch + 1, Rgba(0x33, 0x41, 0x55, 255));
            }
        }
        let mic_tx = mouth_x - 10;
        let mic_ty = mouth_y + 2;
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let mx = (ear_x as f32 + (mic_tx - ear_x) as f32 * t).round() as i32;
            let my = ((ear_y + 5) as f32
                + (mic_ty - (ear_y + 5)) as f32 * t
                + (t * std::f32::consts::PI).sin() * 3.0)
                .round() as i32;
            stage.blend_px(mx, my, Rgba(0x0f, 0x17, 0x2a, 255));
            stage.blend_px(mx, my - 1, Rgba(0x64, 0x74, 0x8b, 255));
        }
        let led_on = (vfx_time * 6.0).sin() > -0.2;
        stage.fill_rect(mic_tx - 1, mic_ty - 2, 4, 4, Rgba(0x0f, 0x17, 0x2a, 255));
        stage.fill_rect(mic_tx, mic_ty - 1, 2, 2, Rgba(0x33, 0x41, 0x55, 255));
        stage.blend_px(
            mic_tx + 2,
            mic_ty - 1,
            if led_on {
                Rgba(0x4a, 0xde, 0x80, 255)
            } else {
                Rgba(0x15, 0x80, 0x3d, 255)
            },
        );
    }

    // Eating cursor easter egg
    if state.eating_cursor {
        let chomp = if ((vfx_time * 12.0) as i32) % 2 == 0 { 0 } else { 2 };
        let cx0 = mouth_x + 1;
        let cy0 = mouth_y - 2 + chomp;
        const CURSOR_ROWS: &[&str] = &[
            "k........",
            "kk.......",
            "kwk......",
            "kwwk.....",
            "kwwwk....",
            "kwwwwk...",
            "kwwwwwk..",
            "kwwwwwwk.",
            "kwwwkkkk.",
            "kwwk.....",
            "kw.kwk...",
            "k...kwk..",
            ".....kk..",
        ];
        for (r, row) in CURSOR_ROWS.iter().enumerate() {
            for (c, ch) in row.chars().enumerate() {
                if ch == 'k' {
                    stage.blend_px(cx0 + c as i32, cy0 + r as i32, Rgba(0x0b, 0x11, 0x20, 255));
                } else if ch == 'w' {
                    stage.blend_px(cx0 + c as i32, cy0 + r as i32, Rgba(0xf8, 0xfa, 0xfc, 255));
                }
            }
        }
    }

    // Head accessories
    match state.equipped_accessory.as_deref() {
        Some("crown") => stage.draw_sprite(
            compiled.get_prop("accCrown"),
            "on",
            cx,
            body_top + 3,
            None,
            1.0,
            0.0,
            vfx_time,
        ),
        Some("night_cap") => stage.draw_sprite(
            compiled.get_prop("accNightCap"),
            "on",
            cx + 2,
            body_top + 4,
            None,
            1.0,
            0.0,
            vfx_time,
        ),
        Some("halo") => {
            let hf = ((vfx_time * 3.2).sin() * 2.0).round() as i32;
            stage.draw_sprite(
                compiled.get_prop("accHalo"),
                "on",
                cx,
                body_top - 5 + hf,
                None,
                1.0,
                0.0,
                vfx_time,
            );
        }
        Some("top_hat") => stage.draw_sprite(
            compiled.get_prop("accTopHat"),
            "on",
            cx,
            body_top + 3,
            None,
            1.0,
            0.0,
            vfx_time,
        ),
        _ => {}
    }

    // 5.5. Mini-scenes
    match scene {
        IdleSceneKind::CoffeeBreak => {
            let lift = if scene_p < 0.2 {
                scene_p / 0.2
            } else if scene_p < 0.72 {
                1.0
            } else {
                (1.0 - (scene_p - 0.72) / 0.28).max(0.0)
            };
            let sip = if (0.36..=0.66).contains(&scene_p) {
                (((vfx_time * 5.0) as i32) % 2) * -2
            } else {
                0
            };
            let coffee_sign = if state.prefer_left { -1 } else { 1 };
            let start_x = if coffee_sign < 0 {
                body_left - 10
            } else {
                body_right + 10
            };
            let end_x = cx + coffee_sign * 8;
            let mug_x = (start_x as f32 + (end_x - start_x) as f32 * lift).round() as i32;
            let mug_y = ((body_bottom - 10) as f32
                + ((mouth_y + 6) - (body_bottom - 10)) as f32 * lift)
                .round() as i32
                + sip;
            let sf = if ((vfx_time * 3.5) as i32) % 2 == 0 { "a" } else { "b" };
            stage.draw_sprite(compiled.get_prop("propCoffee"), sf, mug_x, mug_y, None, 1.0, 0.0, vfx_time);
            stage.draw_sprite(
                compiled.get_prop("propSmallPaw"),
                "a",
                mug_x - coffee_sign * 8,
                mug_y + 2,
                None,
                1.0,
                0.0,
                vfx_time,
            );
        }
        IdleSceneKind::WaveHello => {
            const WFS: [&str; 4] = ["a", "b", "c", "b"];
            let wf = WFS[((vfx_time * 8.0) as usize) % 4];
            let paw_x = if side_sign > 0 { body_right + 10 } else { body_left - 10 };
            let paw_y = cy + 8;
            stage.draw_sprite(compiled.get_prop("propWavePaw"), wf, paw_x, paw_y, None, 1.0, 0.0, vfx_time);
            if wf == "a" || wf == "c" {
                let mx = if wf == "a" { paw_x - 11 } else { paw_x + 9 };
                stage.fill_rect(mx, paw_y - 16, 2, 2, Rgba(0x7d, 0xd3, 0xfc, 230));
                stage.fill_rect(
                    mx + if wf == "a" { -2 } else { 2 },
                    paw_y - 12,
                    2,
                    2,
                    Rgba(0xba, 0xe6, 0xfd, 191),
                );
            }
        }
        IdleSceneKind::Juggling => {
            let paw_off_x = (body_half_w + 6).clamp(24, 48);
            let paw_base_y = body_bottom - 6;
            let balls = [
                (Rgba(0xf4, 0x3f, 0x5e, 255), Rgba(0xfd, 0xa4, 0xaf, 255), 0.0f32),
                (Rgba(0xfb, 0xbf, 0x24, 255), Rgba(0xfe, 0xf0, 0x8a, 255), 1.0 / 3.0),
                (Rgba(0x38, 0xbd, 0xf8, 255), Rgba(0xba, 0xe6, 0xfd, 255), 2.0 / 3.0),
            ];
            let mut paw_l_b = 0;
            let mut paw_r_b = 0;
            let peak_h = (body_bottom - base_body_top + 14).max(36) as f32;
            for (col, hi, phase) in balls {
                let u = (vfx_time * 1.55 + phase).fract();
                let going_r = u < 0.5;
                let t = if going_r { u * 2.0 } else { (u - 0.5) * 2.0 };
                let x0 = if going_r { cx - paw_off_x } else { cx + paw_off_x } as f32;
                let x1 = if going_r { cx + paw_off_x } else { cx - paw_off_x } as f32;
                let bx = (x0 + (x1 - x0) * t).round() as i32;
                let arc = 4.0 * t * (1.0 - t);
                let by = ((paw_base_y - 6) as f32 - arc * peak_h).round().max(8.0) as i32;
                draw_pixel_ball(stage, bx, by, col, hi);
                if t < 0.14 || t > 0.86 {
                    if (going_r && t < 0.14) || (!going_r && t > 0.86) {
                        paw_l_b = -3;
                    } else {
                        paw_r_b = -3;
                    }
                }
            }
            let paw = compiled.get_prop("propSmallPaw");
            stage.draw_sprite(paw, "a", cx - paw_off_x, paw_base_y + paw_l_b, None, 1.0, 0.0, vfx_time);
            stage.draw_sprite(paw, "a", cx + paw_off_x, paw_base_y + paw_r_b, None, 1.0, 0.0, vfx_time);
        }
        IdleSceneKind::ButterflyChase => {
            if let Some([bx, by]) = state.butterfly_pos {
                let ff = if ((vfx_time * 9.0) as i32) % 2 == 0 { "a" } else { "b" };
                stage.fill_rect(bx - 6, by + 4, 2, 2, Rgba(0xfd, 0xe0, 0x47, 140));
                stage.fill_rect(bx - 12, by + 6, 2, 2, Rgba(0x7d, 0xd3, 0xfc, 90));
                stage.draw_sprite(compiled.get_prop("propButterfly"), ff, bx, by, None, 1.0, 0.0, vfx_time);
            }
        }
        IdleSceneKind::ReadingChill => {
            let pf = if ((vfx_time * 1.4) as i32) % 2 == 0 { "a" } else { "b" };
            let book = compiled.get_prop("propBook");
            let paw = compiled.get_prop("propSmallPaw");
            let by = clamp_prop_y(state.docked_floor, foot_floor_y, book, body_bottom - 1);
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, paw, body_bottom + 1);
            stage.draw_sprite(book, pf, cx, by, None, 1.0, 0.0, vfx_time);
            stage.draw_sprite(paw, "a", cx - 18, py, None, 1.0, 0.0, vfx_time);
            stage.draw_sprite(paw, "a", cx + 18, py, None, 1.0, 0.0, vfx_time);
        }
        IdleSceneKind::GamingHandheld => {
            let hf = if ((vfx_time * 6.5) as i32) % 2 == 0 { "a" } else { "b" };
            let hh = compiled.get_prop("propHandheld");
            let hy = clamp_prop_y(state.docked_floor, foot_floor_y, hh, body_bottom - 3);
            stage.draw_sprite(hh, hf, cx, hy, None, 1.0, 0.0, vfx_time);
        }
        _ => {}
    }

    // 5.8. Mood VFX
    if state.mood == CompanionMood::Angry {
        let pulse = if (vfx_time * 14.0).sin() > 0.0 { 1 } else { 0 };
        let vx = if side_sign > 0 { body_right - 4 } else { body_left + 4 };
        let vy = body_top + 6;
        let col = Rgba(0xef, 0x44, 0x44, 255);
        let hi = Rgba(0xfc, 0xa5, 0xa5, 255);
        for &(x, y, c) in &[
            (vx - 4 - pulse, vy - 2, col),
            (vx - 2, vy - 4 - pulse, col),
            (vx - 2, vy - 2, hi),
            (vx + 2 + pulse, vy - 2, col),
            (vx + 2, vy - 4 - pulse, col),
            (vx - 4 - pulse, vy + 2, col),
            (vx - 2, vy + 4 + pulse, col),
            (vx + 2 + pulse, vy + 2, col),
            (vx + 2, vy + 4 + pulse, col),
        ] {
            stage.fill_rect(x, y, 2, 2, c);
        }
        for i in 0..2 {
            let side = if i == 0 { -1 } else { 1 };
            let tp = (vfx_time * 1.45 + i as f32 * 0.5).fract();
            let ex = if side < 0 { body_left + 4 } else { body_right - 4 };
            let px0 = ex + side * (tp * 12.0).round() as i32;
            let py0 = body_top + 4 - (tp * 20.0).round() as i32;
            let a = (tp * std::f32::consts::PI).sin() * 0.85;
            stage.fill_rect(px0 - 2, py0, 4, 4, Rgba(0xf8, 0xfa, 0xfc, 255).with_alpha(a));
            stage.fill_rect(px0 + 2, py0 - 2, 3, 3, Rgba(0xe2, 0xe8, 0xf0, 255).with_alpha(a * 0.85));
        }
    }

    if state.mood == CompanionMood::Suspicious
        || state.is_cleaning
        || (state.mood == CompanionMood::Focus && state.is_typing)
    {
        let td = (vfx_time * 0.85).fract();
        let dx = if side_sign > 0 { body_right - 2 } else { body_left + 2 };
        let dy = body_top + 12 + (td * 16.0).round() as i32;
        let a = if td < 0.8 { 0.92 } else { (1.0 - td) * 4.5 };
        stage.blend_px(dx, dy - 2, Rgba(0x02, 0x84, 0xc7, 255).with_alpha(a));
        stage.fill_rect(dx - 1, dy, 3, 3, Rgba(0x38, 0xbd, 0xf8, 255).with_alpha(a));
        stage.fill_rect(dx - 2, dy + 2, 5, 5, Rgba(0x38, 0xbd, 0xf8, 255).with_alpha(a));
        stage.fill_rect(dx - 1, dy + 4, 3, 3, Rgba(0x0e, 0xa5, 0xe9, 255).with_alpha(a));
        stage.blend_px(dx - 1, dy + 2, Rgba(0xe0, 0xf2, 0xfe, 255).with_alpha(a));
    }

    if state.mood == CompanionMood::Dizzy {
        let orbit_rx = (body_half_w - 4).clamp(24, 36) as f32;
        for i in 0..3 {
            let ang = vfx_time * 4.2 + (i as f32) * std::f32::consts::TAU / 3.0;
            let sx = (cx as f32 + ang.cos() * orbit_rx).round() as i32;
            let sy = ((body_top - 4) as f32 + ang.sin() * 7.0).round() as i32;
            let a = 0.55 + (ang.sin() + 1.0) * 0.22;
            let c = if i == 1 {
                Rgba(0x38, 0xbd, 0xf8, 255)
            } else {
                Rgba(0xfb, 0xbf, 0x24, 255)
            };
            draw_tiny_star(stage, sx, sy, c.with_alpha(a));
        }
    }

    if state.mood == CompanionMood::Sleepy {
        let breath = ((vfx_time * 2.1).sin() + 1.0) * 0.5;
        let r = (4.0 + breath * 4.0).round() as i32;
        let bx = mouth_x + side_sign * 8;
        let by = mouth_y + 2;
        let inner_r2 = ((r as f32 - 1.5).max(0.0)).powi(2);
        for dy in -r..=r {
            for dx in -r..=r {
                let d2 = (dx * dx + dy * dy) as f32;
                if d2 <= (r * r) as f32 {
                    let edge = d2 >= inner_r2;
                    let c = if edge {
                        Rgba(0x7d, 0xd3, 0xfc, 217)
                    } else {
                        Rgba(0xe0, 0xf2, 0xfe, 87)
                    };
                    stage.blend_px(bx + dx, by + dy, c);
                }
            }
        }
        stage.fill_rect(
            bx - (r as f32 * 0.45) as i32,
            by - (r as f32 * 0.45) as i32,
            2,
            2,
            Rgba(255, 255, 255, 230),
        );
        for i in 0..2 {
            let tz = (vfx_time * 0.42 + i as f32 * 0.5).fract();
            let base_zx = if side_sign > 0 { body_right - 8 } else { body_left - 2 };
            let zx = (base_zx as f32
                + (tz * std::f32::consts::TAU).sin() * 5.0
                + side_sign as f32 * tz * 10.0)
                .round() as i32;
            let zy = ((body_top + 2) as f32 - tz * 28.0).round() as i32;
            let za = (tz * std::f32::consts::PI).sin() * 0.9;
            draw_pixel_z(stage, zx, zy, Rgba(0x93, 0xc5, 0xfd, 255).with_alpha(za));
        }
    }

    if state.mood == CompanionMood::Thinking {
        let t0 = vfx_time * 2.2;
        let btx = if side_sign > 0 { body_right - 4 } else { body_left + 2 };
        let bty = body_top + 4;
        stage.fill_rect(btx, bty + (t0.sin() * 1.5).round() as i32, 3, 3, Rgba(0xe2, 0xe8, 0xf0, 217));
        stage.fill_rect(
            btx + side_sign * 7,
            bty - 7 + ((t0 - 0.9).sin() * 1.8).round() as i32,
            4,
            4,
            Rgba(0xf1, 0xf5, 0xf9, 230),
        );
        let y3 = bty - 16 + ((t0 - 1.8).sin() * 2.0).round() as i32;
        stage.fill_rect(btx + side_sign * 15, y3, 6, 6, Rgba(255, 255, 255, 235));
        stage.fill_rect(btx + side_sign * 15 + 1, y3 + 1, 2, 2, Rgba(0xba, 0xe6, 0xfd, 230));
    }

    if state.mood == CompanionMood::Heart || state.petting_level > 0.25 {
        for i in 0..3 {
            let th = (vfx_time * 0.95 + i as f32 * 0.33).fract();
            let hx = (cx as f32 + (i as i32 - 1) as f32 * 32.0 + (th * std::f32::consts::TAU + i as f32).sin() * 5.0).round() as i32;
            let hy = ((body_top + 4) as f32 - th * 24.0).round() as i32;
            let ha = (th * std::f32::consts::PI).sin() * state.petting_level.max(0.75);
            if i == 1 {
                draw_tiny_star(stage, hx, hy, Rgba(0xfd, 0xe0, 0x47, 255).with_alpha(ha));
            } else {
                draw_tiny_heart(stage, hx, hy, Rgba(0xff, 0x5c, 0x93, 255).with_alpha(ha));
            }
        }
    }

    if state.mood == CompanionMood::Excited || state.mood == CompanionMood::Wink {
        let ts = vfx_time * 3.4;
        let s1 = (ts.sin() + 1.0) * 0.5;
        let s2 = ((ts + 2.1).sin() + 1.0) * 0.5;
        draw_tiny_star(
            stage,
            cx - body_half_w + 4,
            body_top + 2,
            Rgba(0xfd, 0xe0, 0x47, 255).with_alpha(0.35 + s1 * 0.65),
        );
        draw_tiny_star(
            stage,
            cx + body_half_w - 4,
            body_top - 2,
            Rgba(0x7d, 0xd3, 0xfc, 255).with_alpha(0.35 + s2 * 0.65),
        );
    }

    // 6. Reactive foreground & side activity props
    let has_mini_prop = matches!(
        scene,
        IdleSceneKind::CoffeeBreak
            | IdleSceneKind::Juggling
            | IdleSceneKind::ReadingChill
            | IdleSceneKind::GamingHandheld
            | IdleSceneKind::WaveHello
    );
    if !has_mini_prop {
        let right_px = if side_sign > 0 { body_right + 11 } else { body_left - 11 };
        let left_px = if !state.prefer_left { body_right + 11 } else { body_left - 11 };

        if act == "cleaning" || state.is_cleaning {
            let sp = compiled.get_prop("propBroom");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 16);
            stage.draw_sprite(sp, frame_key, right_px, py, None, 1.0, 0.0, vfx_time);
        } else if act == "gaming" {
            let sp = compiled.get_prop("propGamepad");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 2);
            stage.draw_sprite(sp, frame_key, cx, py, None, 1.0, 0.0, vfx_time);
        } else if act == "watching" || state.is_watching {
            let sp = compiled.get_prop("propPopcorn");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 12);
            stage.draw_sprite(sp, frame_key, right_px, py, None, 1.0, 0.0, vfx_time);
            if state.is_typing {
                let kb = compiled.get_prop("propKeyboard");
                let ky = clamp_prop_y(state.docked_floor, foot_floor_y, kb, body_bottom + 1);
                stage.draw_sprite(kb, frame_key, cx, ky, None, 1.0, 0.0, vfx_time);
            }
        } else if act == "coding" || act == "vibecoding" {
            let sp = compiled.get_prop("propCoffee");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 10);
            stage.draw_sprite(sp, frame_key, left_px, py, None, 1.0, 0.0, vfx_time);
            if state.is_typing {
                let kb = compiled.get_prop("propKeyboard");
                let ky = clamp_prop_y(state.docked_floor, foot_floor_y, kb, body_bottom + 1);
                stage.draw_sprite(kb, frame_key, cx, ky, None, 1.0, 0.0, vfx_time);
            }
        } else if act == "typing" || state.is_typing {
            let kb = compiled.get_prop("propKeyboard");
            let ky = clamp_prop_y(state.docked_floor, foot_floor_y, kb, body_bottom + 1);
            stage.draw_sprite(kb, frame_key, cx, ky, None, 1.0, 0.0, vfx_time);
        } else if act == "chatting" {
            stage.draw_sprite(
                compiled.get_prop("propChat"),
                frame_key,
                right_px,
                body_top + 14,
                None,
                1.0,
                0.0,
                vfx_time,
            );
        } else if act == "reading" {
            let sp = compiled.get_prop("propBook");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 1);
            stage.draw_sprite(sp, frame_key, cx, py, None, 1.0, 0.0, vfx_time);
        } else if state.is_watching_task {
            let sp = compiled.get_prop("propMagnifier");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 18);
            stage.draw_sprite(sp, frame_key, right_px, py, None, 1.0, 0.0, vfx_time);
        }
    }

    // 7. 5-bar pixel equalizer when audio is playing
    let max_band = state.audio_bands.iter().copied().fold(0.0f32, f32::max);
    if max_band > 0.03 {
        let bar_w = 4;
        let bar_gap = 2;
        let total_w = 5 * bar_w + 4 * bar_gap;
        let start_x = cx - total_w / 2;
        let base_y = if state.docked_floor {
            base_body_bottom
        } else {
            (base_body_bottom + 8).min(STAGE_H as i32 - 4)
        };
        let eq_colors = [
            Rgba(0x38, 0xbd, 0xf8, 235),
            Rgba(0x60, 0xa5, 0xfa, 235),
            Rgba(0x81, 0x8c, 0xf8, 235),
            Rgba(0xc0, 0x84, 0xfc, 235),
            Rgba(0xf4, 0x72, 0xb6, 235),
        ];
        for i in 0..5 {
            let h = ((state.audio_bands[i] * 14.0).round() as i32).clamp(2, 14);
            let bx = start_x + (i as i32) * (bar_w + bar_gap);
            stage.fill_rect(bx, base_y - h + 1, bar_w, h, eq_colors[i]);
        }
    }
}
