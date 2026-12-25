//! Pure-Rust crisp pixel-art rendering engine for Pixel Pal (180x158 virtual stage).
//! Compiles skin sprites into cached pixel buffers for sub-millisecond frame rendering.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::accessory_sprites::{ACCESSORY_COLORS, ACCESSORY_SPRITES};
use crate::achievements::{self, EquipSlot};
use crate::activity_sprites::{ACTIVITY_PROP_COLORS, DEFAULT_ACTIVITY_SPRITES};
use crate::skins::{EyeFrameSpecRaw, SkinJson, SkinMeta, SpriteDef};

pub const STAGE_W: usize = 180;
pub const STAGE_H: usize = 158;
pub const STAGE_CX: i32 = (STAGE_W as i32) / 2;
pub const STAGE_CY: i32 = (STAGE_H as i32) / 2 + 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
pub enum WallStickSide {
    Left,
    Right,
    Top,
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
    Nap,
    Fishing,
    Drawing,
    PaperPlane,
    Celebration,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EquippedSlots {
    pub head: Option<String>,
    pub eyes: Option<String>,
    pub hand: Option<String>,
    pub back: Option<String>,
    pub aura: Option<String>,
}

impl EquippedSlots {
    pub fn from_map(map: &BTreeMap<String, String>) -> Self {
        let get = |s: EquipSlot| {
            map.get(s.key())
                .filter(|v| !v.is_empty())
                .cloned()
        };
        Self {
            head: get(EquipSlot::Head),
            eyes: get(EquipSlot::Eyes),
            hand: get(EquipSlot::Hand),
            back: get(EquipSlot::Back),
            aura: get(EquipSlot::Aura),
        }
    }

    pub fn single_item(item_id: &str) -> Self {
        let mut s = Self::default();
        if let Some(it) = achievements::item_by_id(item_id) {
            match it.slot {
                EquipSlot::Head => s.head = Some(item_id.to_string()),
                EquipSlot::Eyes => s.eyes = Some(item_id.to_string()),
                EquipSlot::Hand => s.hand = Some(item_id.to_string()),
                EquipSlot::Back => s.back = Some(item_id.to_string()),
                EquipSlot::Aura => s.aura = Some(item_id.to_string()),
            }
        }
        s
    }
}

#[derive(Clone, Debug)]
pub struct RenderState {
    pub animation: Option<crate::motion::Animation>,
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
    pub equipped: EquippedSlots,
    // Reactive aura & rank trick inputs
    pub aura_frozen: bool,
    pub is_anniversary: bool,
    pub clean_flash: f32,
    pub screenshot_flash: f32,
    pub typing_intensity: f32,
    pub break_due: bool,
    pub moon_phase: f32, // 0.0 = new moon, 0.5 = full moon
    pub trick_flip_progress: f32, // 0.0 = none, 0..1 = somersault
    pub trick_alpha: f32, // 1.0 = normal, < 1.0 = vanish trick
    pub trick_cursor_juggle: bool,
    pub wall_stick: Option<(WallStickSide, f32)>, // (stuck edge, elastic peel pull 0..1)
    pub smoke_break_active: bool,
}

impl Default for RenderState {
    fn default() -> Self {
        Self {
            animation: None,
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
            equipped: EquippedSlots::default(),
            aura_frozen: false,
            is_anniversary: false,
            clean_flash: 0.0,
            screenshot_flash: 0.0,
            typing_intensity: 0.0,
            break_due: false,
            moon_phase: 0.5,
            trick_flip_progress: 0.0,
            trick_alpha: 1.0,
            trick_cursor_juggle: false,
            wall_stick: None,
            smoke_break_active: false,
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
    /// Compact 1-byte palette indices (0 = transparent, 1.. = index into `CompiledSprite::palette`).
    pub indices: Vec<u8>,
}

pub struct CompiledSprite {
    pub anchor: [i32; 2],
    pub width: i32,
    pub height: i32,
    pub bounds: SpriteBounds,
    pub palette: Arc<Vec<Rgba>>,
    pub frames: Arc<HashMap<String, CompiledFrame>>,
    pub first_frame: String,
    pub mirrored: bool,
}

impl CompiledSprite {
    pub(crate) fn frame(&self, name: &str) -> Option<&CompiledFrame> {
        self.frames
            .get(name)
            .or_else(|| self.frames.get(&self.first_frame))
    }

    #[inline]
    pub(crate) fn pixel_at(&self, frame: &CompiledFrame, x: i32, y: i32) -> Rgba {
        let sx = if self.mirrored { frame.width - 1 - x } else { x };
        let idx = frame.indices[(y * frame.width + sx) as usize] as usize;
        self.palette[idx]
    }
}

/// Pre-compiled skin ready for ultra-fast pixel blitting.
pub struct CompiledSkin {
    pub motion: crate::motion::Profile,
    pub skin: Arc<SkinMeta>,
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
    pub attach_head: [i32; 2],
    pub attach_hand_right: [i32; 2],
    pub attach_hand_left: [i32; 2],
    pub attach_back: [i32; 2],
}

fn build_palette(skin: &SkinJson) -> HashMap<String, Rgba> {
    let mut raw: HashMap<String, String> = HashMap::new();
    for &(k, v) in ACTIVITY_PROP_COLORS {
        raw.insert(k.to_string(), v.to_string());
    }
    for &(k, v) in ACCESSORY_COLORS {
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
) -> Result<CompiledSprite, String> {
    if let Some(base) = mirror_src {
        if base.width <= 0 || base.height <= 0 {
            return Err("mirrored base sprite has empty dimensions".into());
        }
        // Share underlying palette and frame buffers via Arc with zero pixel duplication!
        let anchor = [
            (base.width - 1).saturating_sub(base.anchor[0]).clamp(-512, 512),
            base.anchor[1].clamp(-512, 512),
        ];
        let bounds = SpriteBounds {
            min_x: (base.width - 1 - base.bounds.max_x).max(0),
            max_x: (base.width - 1 - base.bounds.min_x).max(0),
            min_y: base.bounds.min_y,
            max_y: base.bounds.max_y,
        };
        return Ok(CompiledSprite {
            anchor,
            width: base.width,
            height: base.height,
            bounds,
            palette: Arc::clone(&base.palette),
            frames: Arc::clone(&base.frames),
            first_frame: base.first_frame.clone(),
            mirrored: !base.mirrored,
        });
    }

    let frames_raw = def
        .frames
        .as_ref()
        .ok_or_else(|| "sprite is missing frames".to_string())?;
    if frames_raw.is_empty() {
        return Err("sprite has no frames".into());
    }
    let keys = def.keys.as_ref();
    let first_key = if frames_raw.contains_key("base") {
        "base".to_string()
    } else {
        frames_raw
            .keys()
            .next()
            .ok_or_else(|| "sprite has no frames".to_string())?
            .clone()
    };
    let first_rows = frames_raw
        .get(&first_key)
        .ok_or_else(|| format!("sprite is missing primary frame \"{first_key}\""))?;
    if first_rows.is_empty() {
        return Err(format!("sprite frame \"{first_key}\" has no rows"));
    }
    let height = first_rows.len() as i32;
    let width = first_rows.first().map(|r| r.chars().count()).unwrap_or(0) as i32;
    if width <= 0 || height <= 0 {
        return Err(format!(
            "sprite frame \"{first_key}\" has empty dimensions {width}x{height}"
        ));
    }
    let raw_anchor = def.anchor.unwrap_or([width / 2, height / 2]);
    let anchor = [
        raw_anchor[0].clamp(-512, 512),
        raw_anchor[1].clamp(-512, 512),
    ];

    let mut local_palette: Vec<Rgba> = vec![Rgba::TRANSPARENT];
    let mut color_to_idx: HashMap<Rgba, u8> = HashMap::new();
    let mut compiled_frames = HashMap::new();
    for (fk, rows) in frames_raw {
        if rows.is_empty() {
            return Err(format!("sprite frame \"{fk}\" has no rows"));
        }
        let fh = rows.len() as i32;
        let fw = rows.first().map(|r| r.chars().count()).unwrap_or(0) as i32;
        if fw <= 0 || fh <= 0 {
            return Err(format!("sprite frame \"{fk}\" has empty dimensions {fw}x{fh}"));
        }
        let mut indices = vec![0u8; (fw as usize) * (fh as usize)];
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
                            if col.3 == 0 {
                                continue;
                            }
                            let idx = if let Some(&existing) = color_to_idx.get(&col) {
                                existing
                            } else if local_palette.len() < 256 {
                                let next = local_palette.len() as u8;
                                local_palette.push(col);
                                color_to_idx.insert(col, next);
                                next
                            } else {
                                // Fallback: nearest existing palette entry if >255 unique colors
                                local_palette
                                    .iter()
                                    .enumerate()
                                    .skip(1)
                                    .min_by_key(|(_, c)| {
                                        let dr = c.0 as i32 - col.0 as i32;
                                        let dg = c.1 as i32 - col.1 as i32;
                                        let db = c.2 as i32 - col.2 as i32;
                                        dr * dr + dg * dg + db * db
                                    })
                                    .map(|(i, _)| i as u8)
                                    .unwrap_or(1)
                            };
                            indices[y * (fw as usize) + x] = idx;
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
                indices,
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

    Ok(CompiledSprite {
        anchor,
        width,
        height,
        bounds,
        palette: Arc::new(local_palette),
        frames: Arc::new(compiled_frames),
        first_frame: first_key,
        mirrored: false,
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
            if frame.indices[(y * w + x) as usize] != 0 {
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
        Self::compile_inner(skin, false).expect("non-strict CompiledSkin::compile never fails")
    }

    pub fn try_compile(skin: Arc<SkinJson>) -> Result<Self, String> {
        Self::compile_inner(skin, true)
    }

    fn compile_inner(skin: Arc<SkinJson>, strict: bool) -> Result<Self, String> {
        let palette = build_palette(&skin);
        let mut sprites = HashMap::new();

        // First pass: non-mirror sprites
        for (name, def) in &skin.sprites {
            if def.mirror.is_none() {
                match compile_sprite_def(def, &palette, None) {
                    Ok(cs) => {
                        sprites.insert(name.clone(), cs);
                    }
                    Err(e) if strict => {
                        return Err(format!("Failed to compile sprite \"{name}\": {e}"));
                    }
                    Err(_) => {}
                }
            }
        }
        // Second pass: mirrored sprites
        for (name, def) in &skin.sprites {
            if let Some(ref target) = def.mirror {
                if let Some(base) = sprites.get(target) {
                    match compile_sprite_def(def, &palette, Some(base)) {
                        Ok(cs) => {
                            sprites.insert(name.clone(), cs);
                        }
                        Err(e) if strict => {
                            return Err(format!("Failed to compile mirrored sprite \"{name}\": {e}"));
                        }
                        Err(_) => {}
                    }
                } else if strict {
                    return Err(format!(
                        "Mirrored sprite \"{name}\" references missing sprite \"{target}\""
                    ));
                }
            }
        }

        // Compile fallback activity props & accessory sprites tinted with this skin's palette
        let mut props = HashMap::new();
        for (&pname, def) in DEFAULT_ACTIVITY_SPRITES.iter().chain(ACCESSORY_SPRITES.iter()) {
            if let Ok(cs) = compile_sprite_def(def, &palette, None) {
                props.insert(pname.to_string(), cs);
            }
        }

        let face_base_name = skin
            .face_base
            .clone()
            .unwrap_or_else(|| "faceBase".to_string());
        if strict {
            let fb = sprites.get(&face_base_name).ok_or_else(|| {
                format!("Missing or empty faceBase sprite \"{face_base_name}\"")
            })?;
            let frame = fb.frame("base").ok_or_else(|| {
                format!("faceBase sprite \"{face_base_name}\" is missing a valid \"base\" frame")
            })?;
            if frame.width <= 0 || frame.height <= 0 {
                return Err(format!(
                    "faceBase sprite \"{face_base_name}\" has empty \"base\" frame ({}x{})",
                    frame.width, frame.height
                ));
            }
        }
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
                    fb.bounds.min_x.saturating_sub(fb.anchor[0]),
                    fb.bounds.max_x.saturating_sub(fb.anchor[0]),
                    fb.bounds.min_y.saturating_sub(fb.anchor[1]),
                    fb.bounds.max_y.saturating_sub(fb.anchor[1]),
                )
            } else {
                (-48, 48, -36, 46)
            };

        let custom_attach = skin.attach.as_ref();

        // Head attachment: top of silhouette of frame `base`
        let attach_head = custom_attach
            .and_then(|a| a.head)
            .map(|[x, y]| [x.clamp(-90, 90), y.clamp(-90, 90)])
            .unwrap_or([0, rel_top]);

        // Hand attachment: side edge of silhouette in lower third
        let default_hand_y = rel_top + ((rel_bottom - rel_top) * 72 / 100);
        let (computed_l_edge, computed_r_edge) = sprites
            .get(&face_base_name)
            .and_then(|fb| {
                let frame = fb.frame("base")?;
                if frame.height <= 0 || frame.width <= 0 {
                    return None;
                }
                let y0 = (fb.bounds.min_y + (fb.bounds.max_y - fb.bounds.min_y) * 58 / 100)
                    .clamp(0, frame.height - 1);
                let y1 = (fb.bounds.min_y + (fb.bounds.max_y - fb.bounds.min_y) * 85 / 100)
                    .clamp(y0, frame.height - 1);
                let mut sum_l = 0i32;
                let mut sum_r = 0i32;
                let mut cnt = 0i32;
                for y in y0..=y1 {
                    let mut rl = None;
                    let mut rr = None;
                    for x in 0..frame.width {
                        if fb.pixel_at(frame, x, y).3 > 0 {
                            if rl.is_none() {
                                rl = Some(x);
                            }
                            rr = Some(x);
                        }
                    }
                    if let (Some(l), Some(r)) = (rl, rr) {
                        sum_l += l - fb.anchor[0];
                        sum_r += r - fb.anchor[0];
                        cnt += 1;
                    }
                }
                if cnt > 0 {
                    Some((sum_l / cnt, sum_r / cnt))
                } else {
                    None
                }
            })
            .unwrap_or((rel_left, rel_right));

        let (attach_hand_left, attach_hand_right) = if let Some([hx, hy]) = custom_attach.and_then(|a| a.hand) {
            let ax = hx.saturating_abs().clamp(0, 90);
            let ay = hy.clamp(-90, 90);
            ([-ax, ay], [ax, ay])
        } else {
            ([computed_l_edge - 6, default_hand_y], [computed_r_edge + 6, default_hand_y])
        };

        // Back attachment: center of silhouette behind body
        let attach_back = custom_attach
            .and_then(|a| a.back)
            .map(|[x, y]| [x.clamp(-90, 90), y.clamp(-90, 90)])
            .unwrap_or([0, (rel_top + rel_bottom) / 2]);

        let mut motion = skin.motion.clone().unwrap_or_default();
        motion.check(&skin);
        let skin_meta = Arc::new(SkinMeta::from_skin(&skin));
        Ok(Self {
            motion,
            skin: skin_meta,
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
            attach_head,
            attach_hand_right,
            attach_hand_left,
            attach_back,
        })
    }

    pub fn get_prop(&self, name: &str) -> Option<&CompiledSprite> {
        self.sprites.get(name).or_else(|| self.props.get(name))
    }

    /// Virtual Y coordinate (0..STAGE_H) of the top of the pet's head + headgear.
    pub fn head_top_virtual_y(
        &self,
        head_item: Option<&str>,
        wearing_headphones: bool,
    ) -> i32 {
        let headgear_pad = match head_item {
            Some("crown") | Some("top_hat") | Some("night_cap") | Some("party_hat") | Some("bucket") => 22,
            Some("halo") | Some("gold_headphones") | Some("hard_hat") | Some("flight_helmet") | Some("beret") | Some("tangerine") => 16,
            Some("headband") | Some("bandage") => 10,
            _ if wearing_headphones => 15,
            _ => 0,
        };
        (STAGE_CY + self.attach_head[1] - headgear_pad).max(4)
    }

    /// Virtual Y coordinate (0..STAGE_H) of the bottom floor right beneath the pet's feet.
    pub fn foot_floor_virtual_y(&self) -> i32 {
        STAGE_CY + self.rel_bottom + 1
    }
}

/// 180x158 virtual pixel stage buffer (straight RGBA8).
pub struct PixelStage {
    pub(crate) layer: Vec<Rgba>,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgba>,
    clip_max_y: i32,
}

impl PixelStage {
    pub fn new() -> Self {
        Self::with_size(STAGE_W, STAGE_H)
    }

    pub(crate) fn with_size(width: usize, height: usize) -> Self {
        Self {
            layer: Vec::new(),
            width,
            height,
            pixels: vec![Rgba::TRANSPARENT; width * height],
            clip_max_y: height as i32,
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
                let hash = (band * 12.9898 + glitch_tick * 78.233).sin() * 43_758.547;
                let frac = hash - hash.floor();
                if frac > 0.72 {
                    slice_shift = ((frac - 0.86) * 24.0 * glitch_level).round() as i32;
                }
            }
            let dy = py + r - ay;
            if dy < 0 || dy >= self.clip_max_y {
                continue;
            }
            for c in 0..fw {
                let src = sp.pixel_at(frame, c, r);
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

    /// Draws an accessory sprite guaranteed to stay completely inside the 180x158 stage bounds,
    /// with optional horizontal mirroring (for left-hand side placement).
    pub fn draw_sprite_clamped(
        &mut self,
        sp: Option<&CompiledSprite>,
        frame_name: &str,
        desired_x: i32,
        desired_y: i32,
        flip_x: bool,
        alpha: f32,
    ) {
        let Some(sp) = sp else {
            return;
        };
        let Some(frame) = sp.frame(frame_name) else {
            return;
        };
        let fw = frame.width;
        let fh = frame.height;
        let ax = if flip_x { fw - 1 - sp.anchor[0] } else { sp.anchor[0] };
        let ay = sp.anchor[1];
        let b_min_x = if flip_x { fw - 1 - sp.bounds.max_x } else { sp.bounds.min_x };
        let b_max_x = if flip_x { fw - 1 - sp.bounds.min_x } else { sp.bounds.max_x };
        let b_min_y = sp.bounds.min_y;
        let b_max_y = sp.bounds.max_y;

        let min_px = ax - b_min_x;
        let max_px = (self.width as i32 - 1) - (b_max_x - ax);
        let min_py = ay - b_min_y;
        let max_py = (self.clip_max_y - 1) - (b_max_y - ay);
        let px = if min_px <= max_px { desired_x.clamp(min_px, max_px) } else { desired_x };
        let py = if min_py <= max_py { desired_y.clamp(min_py, max_py) } else { desired_y };

        for r in 0..fh {
            let dy = py + r - ay;
            if dy < 0 || dy >= self.clip_max_y {
                continue;
            }
            for c in 0..fw {
                let sc = if flip_x { fw - 1 - c } else { c };
                let src = sp.pixel_at(frame, sc, r);
                if src.3 == 0 {
                    continue;
                }
                let col = if (alpha - 1.0).abs() < 0.001 {
                    src
                } else {
                    src.with_alpha(alpha)
                };
                self.blend_px(px + c - ax, dy, col);
            }
        }
    }

    /// Fast 64-bit FNV-1a content hash of the rendered pixel buffer (for dirty-frame detection).
    pub fn fnv1a_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for px in &self.pixels {
            let v = u32::from_le_bytes([px.0, px.1, px.2, px.3]) as u64;
            h ^= v;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    /// Exports the stage scaled to (dst_w, dst_h) as straight RGBA8 (for egui::ColorImage).
    pub fn to_rgba_scaled(&self, dst_w: usize, dst_h: usize) -> Vec<u8> {
        let mut out = vec![0u8; dst_w * dst_h * 4];
        if self.width == 0 || self.height == 0 || dst_w == 0 || dst_h == 0 {
            return out;
        }
        let scale = (dst_w as f32 / self.width as f32)
            .min(dst_h as f32 / self.height as f32)
            .max(0.1);
        let draw_w = (self.width as f32 * scale).round() as usize;
        let draw_h = (self.height as f32 * scale).round() as usize;
        let ox = dst_w.saturating_sub(draw_w) / 2;
        let oy = dst_h.saturating_sub(draw_h) / 2;

        for y in 0..draw_h.min(dst_h - oy) {
            let sy = ((y as f32 / scale).floor() as usize).min(self.height - 1);
            for x in 0..draw_w.min(dst_w - ox) {
                let sx = ((x as f32 / scale).floor() as usize).min(self.width - 1);
                let px = self.pixels[sy * self.width + sx];
                let di = ((oy + y) * dst_w + (ox + x)) * 4;
                out[di] = px.0;
                out[di + 1] = px.1;
                out[di + 2] = px.2;
                out[di + 3] = px.3;
            }
        }
        out
    }

    /// Exports this stage as premultiplied BGRA32 (PBGRA) for Direct2D IWICBitmap.
    pub fn to_pbgra32(&self, out: &mut Vec<u8>) {
        out.resize(self.pixels.len() * 4, 0);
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
    skin: &SkinMeta,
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
    let ink = Rgba(0x11, 0x18, 0x27, col.3);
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

#[allow(clippy::too_many_arguments)]
fn draw_aligned_glasses(
    stage: &mut PixelStage,
    eye_l: &CompiledSprite,
    eye_r: &CompiledSprite,
    eye_lx: i32,
    eye_rx: i32,
    eye_y: i32,
    mode: &str,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.005 {
        return;
    }
    let ca = |c: Rgba| c.with_alpha(a);
    let pad = 2;
    let lx0 = eye_lx - eye_l.anchor[0] - pad;
    let ly0 = eye_y - eye_l.anchor[1] - pad;
    let lx1 = lx0 + eye_l.width + pad * 2 - 1;
    let ly1 = ly0 + eye_l.height + pad * 2 - 1;

    let rx0 = eye_rx - eye_r.anchor[0] - pad;
    let ry0 = eye_y - eye_r.anchor[1] - pad;
    let rx1 = rx0 + eye_r.width + pad * 2 - 1;
    let ry1 = ry0 + eye_r.height + pad * 2 - 1;

    let frame_outer = ca(Rgba(0x11, 0x18, 0x27, 255));
    let frame_inner = ca(match mode {
        "3d" => Rgba(0xf8, 0xfa, 0xfc, 255),
        "vibe" => Rgba(0x6d, 0x28, 0xd9, 255),
        "deal" => Rgba(0x11, 0x18, 0x27, 255),
        _ => Rgba(0x33, 0x41, 0x55, 255),
    });
    let frame_hi = ca(match mode {
        "3d" => Rgba(0xe2, 0xe8, 0xf0, 255),
        "vibe" => Rgba(0xc0, 0x84, 0xfc, 255),
        "deal" => Rgba(0xff, 0xff, 0xff, 255),
        _ => Rgba(0x64, 0x74, 0x8b, 255),
    });

    let draw_lens_frame = |stage: &mut PixelStage, x0: i32, y0: i32, x1: i32, y1: i32, tint: Option<Rgba>| {
        if let Some(t) = tint {
            stage.fill_rect(x0 + 2, y0 + 2, (x1 - x0 - 3).max(0), (y1 - y0 - 3).max(0), ca(t));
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
        let glint = ca(if mode == "vibe" {
            Rgba(0xe8, 0x79, 0xf9, 217)
        } else {
            Rgba(0x38, 0xbd, 0xf8, 217)
        });
        stage.blend_px(x0 + 4, y0 + 3, glint);
        stage.blend_px(x0 + 5, y0 + 3, glint);
        stage.blend_px(x0 + 3, y0 + 4, glint);
        stage.blend_px(x0 + 4, y0 + 4, glint);
        if mode == "vibe" {
            let g2 = ca(Rgba(0x38, 0xbd, 0xf8, 191));
            stage.blend_px(x0 + 7, y0 + 3, g2);
            stage.blend_px(x0 + 6, y0 + 4, g2);
            stage.blend_px(x0 + 5, y0 + 5, g2);
        }
    };

    if mode == "eyepatch" {
        let (x0, y0, x1, y1) = (lx0, ly0, lx1, ly1);
        stage.fill_rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1, ca(Rgba(0x11, 0x18, 0x27, 255)));
        stage.fill_rect(x0 + 2, y0 + 2, (x1 - x0 - 3).max(1), (y1 - y0 - 3).max(1), ca(Rgba(0x1f, 0x29, 0x37, 255)));
        stage.fill_rect(x0 + 3, y0 + 3, 3, 2, ca(Rgba(0x47, 0x55, 0x69, 255)));
        let strap_col = ca(Rgba(0x11, 0x18, 0x27, 255));
        for i in 0..=4 {
            stage.fill_rect(x0 - i - 1, y0 + 2 - (i / 2), 2, 2, strap_col);
        }
        let span = (rx1 - x1).max(1);
        for dx in 0..=span {
            let sx = x1 + dx;
            let sy = y0 + 2 - ((dx * 8) / span);
            stage.fill_rect(sx, sy, 2, 2, strap_col);
        }
        return;
    }

    if mode == "visor" {
        let vx0 = lx0 - 1;
        let vx1 = rx1 + 1;
        let vy0 = ly0 + 1;
        let vy1 = ly1 - 1;
        let vw = (vx1 - vx0 + 1).max(4);
        let vh = (vy1 - vy0 + 1).max(4);
        stage.fill_rect(vx0, vy0, vw, vh, ca(Rgba(0x0f, 0x17, 0x2a, 240)));
        stage.fill_rect(vx0 + 2, vy0 + 2, (vw - 4).max(1), (vh - 4).max(1), ca(Rgba(0x08, 0x91, 0xb2, 210)));
        let mid_y = (vy0 + vy1) / 2;
        stage.fill_rect(vx0 + 2, mid_y, (vw - 4).max(1), 2, ca(Rgba(0x67, 0xe8, 0xf9, 255)));
        stage.fill_rect(vx0 + 2, vy0 + 1, (vw - 4).max(1), 1, ca(Rgba(0xe8, 0x79, 0xf9, 255)));
        stage.fill_rect(vx0 + 2, vy1 - 1, (vw - 4).max(1), 1, ca(Rgba(0x22, 0xd3, 0xee, 255)));
        stage.fill_rect(vx0 + 5, vy0 + 3, 6, 2, ca(Rgba(0xff, 0xff, 0xff, 230)));
        stage.fill_rect(vx1 - 12, vy0 + 3, 4, 2, ca(Rgba(0xff, 0xff, 0xff, 200)));
        stage.fill_rect(vx0 - 3, mid_y - 1, 3, 4, ca(Rgba(0x0f, 0x17, 0x2a, 255)));
        stage.fill_rect(vx1 + 1, mid_y - 1, 3, 4, ca(Rgba(0x0f, 0x17, 0x2a, 255)));
        stage.blend_px(vx0 - 2, mid_y, ca(Rgba(0xe8, 0x79, 0xf9, 255)));
        stage.blend_px(vx1 + 2, mid_y, ca(Rgba(0xe8, 0x79, 0xf9, 255)));
        return;
    }

    if mode == "monocle" {
        let (x0, y0, x1, y1) = (rx0 - 1, ry0 - 1, rx1 + 1, ry1 + 1);
        let ink = ca(Rgba(0x11, 0x18, 0x27, 255));
        let gold = ca(Rgba(0xfb, 0xbf, 0x24, 255));
        let gold_hi = ca(Rgba(0xfe, 0xf0, 0x8a, 255));
        let gold_dk = ca(Rgba(0xb4, 0x53, 0x09, 255));
        let glass = ca(Rgba(0xba, 0xe6, 0xfd, 96));
        let inner_w = (x1 - x0 - 3).max(1);
        let inner_h = (y1 - y0 - 3).max(1);
        stage.fill_rect(x0 + 2, y0 + 2, inner_w, inner_h, glass);
        for x in (x0 + 2)..=(x1 - 2) {
            stage.blend_px(x, y0, ink);
            stage.blend_px(x, y0 + 1, gold);
            stage.blend_px(x, y1, ink);
            stage.blend_px(x, y1 - 1, gold);
        }
        for y in (y0 + 2)..=(y1 - 2) {
            stage.blend_px(x0, y, ink);
            stage.blend_px(x0 + 1, y, gold);
            stage.blend_px(x1, y, ink);
            stage.blend_px(x1 - 1, y, gold);
        }
        for &(cx_c, cy_c, gx, gy) in &[
            (x0 + 1, y0 + 1, x0 + 2, y0 + 2),
            (x1 - 1, y0 + 1, x1 - 2, y0 + 2),
            (x0 + 1, y1 - 1, x0 + 2, y1 - 2),
            (x1 - 1, y1 - 1, x1 - 2, y1 - 2),
        ] {
            stage.blend_px(cx_c, cy_c, ink);
            stage.blend_px(gx, gy, gold);
        }
        stage.fill_rect(x0 + 3, y0 + 1, 3, 1, gold_hi);
        stage.fill_rect(x0 + 3, y0 + 3, 2, 2, ca(Rgba(0xff, 0xff, 0xff, 220)));
        stage.blend_px(x0 + 5, y0 + 5, ca(Rgba(0xe0, 0xf2, 0xfe, 190)));
        let chain_y0 = (y0 + y1) / 2;
        stage.fill_rect(x1 + 1, chain_y0, 2, 2, ink);
        for i in 0..6 {
            let cy_p = chain_y0 + 2 + i * 2;
            let cx_p = x1 + 2 - (i / 3);
            let link = if i % 2 == 0 { gold } else { gold_dk };
            stage.blend_px(cx_p - 1, cy_p, ink);
            stage.blend_px(cx_p + 1, cy_p, ink);
            stage.blend_px(cx_p, cy_p, link);
            stage.blend_px(cx_p, cy_p + 1, gold_hi);
        }
        return;
    }

    if mode == "star_glasses" {
        const STAR_ROWS: &[&str] = &[
            "....kk....",
            "....kp....",
            "...kppk...",
            "kkkppppkkk",
            "kphhpppppk",
            ".kppppppk.",
            "..kppppk..",
            ".kppkkppk.",
            ".kpkkkkpk.",
            "kk......kk",
        ];
        let ink = ca(Rgba(0x11, 0x18, 0x27, 255));
        let pink = ca(Rgba(0xec, 0x48, 0x99, 255));
        let hi = ca(Rgba(0xfb, 0xcf, 0xe8, 255));
        let gold = ca(Rgba(0xfb, 0xbf, 0x24, 255));
        let lc_x = (lx0 + lx1) / 2;
        let lc_y = (ly0 + ly1) / 2;
        let rc_x = (rx0 + rx1) / 2;
        let rc_y = (ry0 + ry1) / 2;
        let by = (lc_y + rc_y) / 2 - 1;
        for x in (lc_x + 4)..=(rc_x - 4) {
            stage.blend_px(x, by - 1, ink);
            stage.blend_px(x, by, gold);
            stage.blend_px(x, by + 1, ink);
        }
        for i in 1..=3 {
            stage.blend_px(lc_x - 9 - i, by, ink);
            stage.blend_px(lc_x - 9 - i, by + 1, gold);
            stage.blend_px(rc_x + 9 + i, by, ink);
            stage.blend_px(rc_x + 9 + i, by + 1, gold);
        }
        for &(scx, scy) in &[(lc_x, lc_y), (rc_x, rc_y)] {
            let ox = scx - 10;
            let oy = scy - 10;
            for (r, row) in STAR_ROWS.iter().enumerate() {
                for (c, ch) in row.chars().enumerate() {
                    let col = match ch {
                        'k' => ink,
                        'p' => pink,
                        'h' => hi,
                        _ => continue,
                    };
                    stage.fill_rect(ox + c as i32 * 2, oy + r as i32 * 2, 2, 2, col);
                }
            }
        }
        return;
    }

    if mode == "aviator_goggles" {
        let ink = ca(Rgba(0x11, 0x18, 0x27, 255));
        let brass = ca(Rgba(0xd9, 0x77, 0x06, 255));
        let brass_hi = ca(Rgba(0xfb, 0xbf, 0x24, 255));
        let leather = ca(Rgba(0x78, 0x35, 0x0f, 255));
        let leather_dk = ca(Rgba(0x45, 0x1a, 0x03, 255));
        let amber = ca(Rgba(0xf5, 0x9e, 0x0b, 155));
        let glint = ca(Rgba(0xfe, 0xf3, 0xc7, 235));
        let mid_y = (ly0 + ly1) / 2;
        for i in 1..=5 {
            stage.fill_rect(lx0 - 1 - i, mid_y - 2, 1, 5, leather);
            stage.blend_px(lx0 - 1 - i, mid_y - 3, ink);
            stage.blend_px(lx0 - 1 - i, mid_y + 3, ink);
            stage.fill_rect(rx1 + 1 + i, mid_y - 2, 1, 5, leather);
            stage.blend_px(rx1 + 1 + i, mid_y - 3, ink);
            stage.blend_px(rx1 + 1 + i, mid_y + 3, ink);
        }
        for x in (lx1 + 1)..=(rx0 - 1) {
            stage.blend_px(x, mid_y - 2, ink);
            stage.blend_px(x, mid_y - 1, leather);
            stage.blend_px(x, mid_y, leather_dk);
            stage.blend_px(x, mid_y + 1, ink);
        }
        for &(gx0, gy0, gx1, gy1) in &[(lx0 - 1, ly0 - 1, lx1 + 1, ly1 + 1), (rx0 - 1, ry0 - 1, rx1 + 1, ry1 + 1)] {
            stage.fill_rect(gx0 + 2, gy0 + 2, (gx1 - gx0 - 3).max(1), (gy1 - gy0 - 3).max(1), amber);
            for x in (gx0 + 2)..=(gx1 - 2) {
                stage.blend_px(x, gy0, ink);
                stage.blend_px(x, gy0 + 1, brass_hi);
                stage.blend_px(x, gy1, ink);
                stage.blend_px(x, gy1 - 1, brass);
            }
            for y in (gy0 + 2)..=(gy1 - 2) {
                stage.blend_px(gx0, y, ink);
                stage.blend_px(gx0 + 1, y, brass);
                stage.blend_px(gx1, y, ink);
                stage.blend_px(gx1 - 1, y, brass);
            }
            for &(cx_c, cy_c, bx_c, by_c) in &[
                (gx0 + 1, gy0 + 1, gx0 + 2, gy0 + 2),
                (gx1 - 1, gy0 + 1, gx1 - 2, gy0 + 2),
                (gx0 + 1, gy1 - 1, gx0 + 2, gy1 - 2),
                (gx1 - 1, gy1 - 1, gx1 - 2, gy1 - 2),
            ] {
                stage.blend_px(cx_c, cy_c, ink);
                stage.blend_px(bx_c, by_c, brass_hi);
            }
            stage.fill_rect(gx0 + 3, gy0 + 3, 3, 2, glint);
            stage.fill_rect(gx0 + 5, gy0 + 5, 2, 2, ca(Rgba(0xfe, 0xf3, 0xc7, 175)));
        }
        return;
    }

    if mode == "deal" {
        for (x0, y0, x1, y1) in [(lx0, ly0, lx1, ly1), (rx0, ry0, rx1, ry1)] {
            stage.fill_rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1, ca(Rgba(0x0b, 0x0f, 0x19, 255)));
            for i in 0..6 {
                stage.blend_px(x0 + 4 + i, y0 + 2 + i, ca(Rgba(255, 255, 255, 255)));
                stage.blend_px(x0 + 5 + i, y0 + 2 + i, ca(Rgba(255, 255, 255, 255)));
                stage.blend_px(x0 + 10 + i, y0 + 2 + i, ca(Rgba(0xe2, 0xe8, 0xf0, 255)));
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
    let levitate_lift = if state.equipped.aura.as_deref() == Some("aura_levitate")
        && !state.break_due
        && !state.aura_frozen
    {
        -7 + ((state.vfx_time * 2.2).sin() * 2.0).round() as i32
    } else {
        0
    };
    let bob_y = if state.docked_floor {
        (state.bob_y.round() as i32).min(0) + levitate_lift
    } else {
        state.bob_y.round() as i32 + levitate_lift
    };

    let cx = STAGE_CX + walk_x + shake_x;
    let cy = STAGE_CY + bob_y;

    let base_body_top = STAGE_CY + compiled.rel_top;
    let body_left = cx + compiled.rel_left;
    let body_right = cx + compiled.rel_right;
    let body_half_w = ((compiled.rel_right - compiled.rel_left) / 2).max(20);
    let base_body_bottom = STAGE_CY + compiled.rel_bottom;
    let foot_floor_y = base_body_bottom + 1;
    let side_sign = if state.prefer_left { -1 } else { 1 };

    let vfx_time = state.vfx_time;
    let glitch_level = if state.glitch_intensity > 0.0 {
        state.glitch_intensity
    } else if state.mood == CompanionMood::Glitch {
        0.85
    } else {
        0.0
    };

    let pose_angle = state.animation.map_or(0.0, |a| a.pose.angle);
    let is_upright = pose_angle.abs() < 0.01 && state.trick_flip_progress.abs() < 0.01;
    let clamp_docked_floor = state.docked_floor && is_upright;

    if clamp_docked_floor {
        stage.clip_max_y = foot_floor_y.clamp(0, STAGE_H as i32);
    }

    let scene = state.idle_scene;
    let scene_p = state.scene_progress.clamp(0.0, 1.0);

    // 0. Ground shadow
    if state.show_shadow && !state.docked_floor {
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

    // 0.5. Stroll dust puffs
    if scene == IdleSceneKind::Stroll && state.stroll_dir != 0 {
        let dust_phase = if ((vfx_time * 7.0) as i32) % 2 == 0 { "a" } else { "b" };
        let dust_x = cx - state.stroll_dir * (body_half_w.min(42) + 4);
        let dust_sp = compiled.get_prop("propDustPuff");
        let dust_y = clamp_prop_y(state.docked_floor, foot_floor_y, dust_sp, base_body_bottom - 3);
        stage.draw_sprite(dust_sp, dust_phase, dust_x, dust_y, None, 1.0, 0.0, vfx_time);
    }

    let eye_lx = cx - compiled.eye_offset[0];
    let eye_rx = cx + compiled.eye_offset[0];
    let mouth_x = cx + compiled.mouth_offset[0];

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

    // 0.7. Compute flip arc & body frame early so back-aura, behind parts & back equipment move cohesively.
    let wall_body_left = STAGE_CX + compiled.rel_left;
    let wall_body_right = STAGE_CX + compiled.rel_right;
    let wall_body_top = STAGE_CY + compiled.rel_top;
    let wall_body_bottom = STAGE_CY + compiled.rel_bottom;

    if let Some((stick_side, stick_pull)) = state.wall_stick {
        draw_wall_slime_back(
            stage,
            stick_side,
            stick_pull,
            wall_body_left,
            wall_body_right,
            wall_body_top,
            wall_body_bottom,
            vfx_time,
        );
    }

    let face_base = compiled.sprites.get(&compiled.face_base_name);
    let body_frame = state
        .animation
        .and_then(|anim| compiled.motion.frame(&anim.cue))
        .unwrap_or_else(|| pick_body_frame(face_base, state.body_frame));
    let body_alpha = state.trick_alpha.clamp(0.0, 1.0);
    let flip_upside_down = state.trick_flip_progress > 0.22 && state.trick_flip_progress < 0.78;
    let flip_arc_y = if state.trick_flip_progress > 0.001 {
        let p = state.trick_flip_progress.clamp(0.0, 1.0);
        (-(4.0 * p * (1.0 - p)) * 22.0).round() as i32
    } else {
        0
    };
    let cy = cy + flip_arc_y;
    let eye_y = cy + compiled.eye_offset[1];
    let mouth_y = cy + compiled.mouth_offset[1];
    let body_top = cy + compiled.rel_top;
    let body_bottom = cy + compiled.rel_bottom;

    let use_char_layer = state.animation.is_some() || flip_upside_down;
    if use_char_layer {
        stage.layer.resize(STAGE_W * STAGE_H, Rgba::TRANSPARENT);
        std::mem::swap(&mut stage.layer, &mut stage.pixels);
        stage.pixels.fill(Rgba::TRANSPARENT);
    }

    // Back part of aura (inside character layer so outline moves & flips with pet)
    if let Some(ref aura_id) = state.equipped.aura {
        draw_aura_back(
            stage,
            compiled,
            state,
            aura_id,
            body_frame,
            cx,
            cy,
            body_left,
            body_top,
            body_right,
            body_bottom,
        );
    }

    if let Some(anim) = state.animation {
        anim.parts(stage, compiled, cx, cy, vfx_time, true, body_alpha);
    } else {
        crate::motion::Animation::default().parts(stage, compiled, cx, cy, 0., true, body_alpha);
    }

    // 0.8. Back equipment slot (behind body, flank-adapted to body_left..body_right)
    if let Some(ref back_id) = state.equipped.back {
        if let Some(sp_key) = achievements::item_by_id(back_id).and_then(|i| i.sprite_key) {
            let sp = compiled.get_prop(sp_key);
            let by = cy + compiled.attach_back[1];
            match back_id.as_str() {
                "shoulder_drone" => {
                    let hover = if state.aura_frozen { 0 } else { ((vfx_time * 3.5).sin() * 2.5).round() as i32 };
                    let sx = if state.prefer_left { body_left - 12 } else { body_right + 12 };
                    let sy = body_top - 4 + hover;
                    stage.draw_sprite_clamped(sp, "on", sx, sy, state.prefer_left, body_alpha);
                }
                "parachute" => {
                    let py = (body_top + 2).max(24);
                    stage.draw_sprite_clamped(sp, "on", cx, py, false, body_alpha);
                }
                // Flank-paired back props: mirror right wing onto left flank so narrow & wide skins both fit
                "cape" | "royal_mantle" | "lotus" | "speakers" | "turbine" | "jetpack" | "tripod" | "extra_paws" => {
                    let (in_dx, dy) = match back_id.as_str() {
                        "cape" | "royal_mantle" => (-4, 8),
                        "lotus" => (-4, 6),
                        "speakers" => (1, 4),
                        "turbine" => (-3, 0),
                        "jetpack" => (-2, 4),
                        "tripod" => (-1, 12),
                        "extra_paws" => (-4, 6),
                        _ => (0, 0),
                    };
                    let rx = body_right + in_dx;
                    let lx = body_left - in_dx;
                    stage.draw_sprite_clamped(sp, "on", rx, by + dy, false, body_alpha);
                    stage.draw_sprite_clamped(sp, "on", lx, by + dy, true, body_alpha);
                }
                _ => {
                    let bx = cx + compiled.attach_back[0];
                    stage.draw_sprite_clamped(sp, "on", bx, by, false, body_alpha);
                }
            }
        }
    }

    // 1. Face / Body base (full character layer flips cohesively during somersault!)
    if glitch_level > 0.12 && face_base.is_some() {
        let rgb_off = (3.0 * glitch_level).round().max(2.0) as i32;
        stage.draw_sprite(
            face_base,
            body_frame,
            cx - rgb_off,
            cy,
            Some(Rgba(0x22, 0xd3, 0xee, 255)),
            0.28 * glitch_level * body_alpha,
            glitch_level,
            vfx_time,
        );
        stage.draw_sprite(
            face_base,
            body_frame,
            cx + rgb_off,
            cy,
            Some(Rgba(0xf4, 0x3f, 0x5e, 255)),
            0.28 * glitch_level * body_alpha,
            glitch_level,
            vfx_time,
        );
    }
    if let Some((anim, sprite, frame)) = state.animation.and_then(|anim| {
        let sprite = face_base?;
        (glitch_level <= 0.15 && anim.has_local_motion()).then_some((anim, sprite, sprite.frame(body_frame)?))
    }) {
        anim.draw_body(stage, sprite, frame, cx, cy, vfx_time, body_alpha);
    } else {
        stage.draw_sprite(
            face_base,
            body_frame,
            cx,
            cy,
            None,
            body_alpha,
            if glitch_level > 0.15 { glitch_level } else { 0.0 },
            vfx_time,
        );
    }

    if let Some(anim) = state.animation {
        anim.parts(stage, compiled, cx, cy, vfx_time, false, body_alpha);
        anim.effects(stage, compiled, cx, cy, vfx_time, state.audio_bands);
    } else {
        crate::motion::Animation::default().parts(stage, compiled, cx, cy, 0., false, body_alpha);
    }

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

    stage.draw_sprite(eye_l, eye_frame_l, eye_lx, eye_y, None, body_alpha, 0.0, vfx_time);
    stage.draw_sprite(eye_r, eye_frame_r, eye_rx, eye_y, None, body_alpha, 0.0, vfx_time);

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
            if let Some(el) = eye_l {
                let (plx, ply) = compute_pos(el, eye_lx, false, spec_l);
                stage.draw_sprite(pupil_l, pupil_size, plx, ply, None, body_alpha, 0.0, vfx_time);
            }
        }
        if show_pr {
            if let (Some(er), Some(pr)) = (eye_r, pupil_r) {
                let (prx, pry) = compute_pos(er, eye_rx, true, spec_r);
                stage.draw_sprite(Some(pr), pupil_size, prx, pry, None, body_alpha, 0.0, vfx_time);
            }
        }
    }

    stage.draw_sprite(front_l, eye_frame_l, eye_lx, eye_y, None, body_alpha, 0.0, vfx_time);
    stage.draw_sprite(front_r, eye_frame_r, eye_rx, eye_y, None, body_alpha, 0.0, vfx_time);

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
    stage.draw_sprite(mouth, mouth_frame, mouth_x, mouth_y, None, body_alpha, 0.0, vfx_time);

    // 4. Reactive eyewear (activity glasses override Eyes slot)
    let frame_key = if state.anim_frame.is_multiple_of(2) { "a" } else { "b" };
    if !state.is_cleaning {
        if let (Some(el), Some(er)) = (eye_l, eye_r) {
            if act == "watching" || state.is_watching {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "3d", body_alpha);
            } else if act == "vibecoding" {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "vibe", body_alpha);
            } else if act == "coding" {
                draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "coding", body_alpha);
            } else {
                match state.equipped.eyes.as_deref() {
                    Some("deal_glasses") => draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "deal", body_alpha),
                    Some("neon_visor") => draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "visor", body_alpha),
                    Some("eyepatch") => draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "eyepatch", body_alpha),
                    Some("monocle") => draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "monocle", body_alpha),
                    Some("star_glasses") => draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "star_glasses", body_alpha),
                    Some("aviator_goggles") => draw_aligned_glasses(stage, el, er, eye_lx, eye_rx, eye_y, "aviator_goggles", body_alpha),
                    _ => {}
                }
            }
        }
    }

    // 5. Skin built-in accessory & Head equipment slot (gold_headphones occupies Head slot;
    // regular skin headphones appear on top of any hat when music/gaming plays).
    if let Some(ref acc_name) = compiled.skin.accessory {
        if let Some(sp) = compiled.sprites.get(acc_name) {
            stage.draw_sprite(Some(sp), "on", cx, cy, None, body_alpha, 0.0, vfx_time);
        }
    }

    let head_x = cx + compiled.attach_head[0];
    let head_y = cy + compiled.attach_head[1];
    let wearing_gold_hp = state.equipped.head.as_deref() == Some("gold_headphones");
    if wearing_gold_hp {
        draw_aligned_gold_headphones(stage, body_left, body_right, head_y, eye_y, body_alpha);
    } else if let Some(ref head_id) = state.equipped.head {
        if let Some(sp_key) = achievements::item_by_id(head_id).and_then(|i| i.sprite_key) {
            let (ox, oy) = match head_id.as_str() {
                "crown" => (0, 2),
                "night_cap" => (2, 3),
                "halo" => {
                    let hf = if state.aura_frozen { 0 } else { ((vfx_time * 3.2).sin() * 2.0).round() as i32 };
                    (0, -5 + hf)
                }
                "top_hat" => (0, 2),
                "hard_hat" => (0, 4),
                "headband" => (0, 7),
                "flight_helmet" => (0, 7),
                "beret" => (-2, 3),
                "bucket" => (0, 6),
                "bandage" => (0, 7),
                "tangerine" => (0, 2),
                "party_hat" => (0, 2),
                _ => (0, 2),
            };
            stage.draw_sprite_clamped(
                compiled.get_prop(sp_key),
                "on",
                head_x + ox,
                head_y + oy,
                false,
                body_alpha,
            );
        }
    }

    let wear_hp =
        state.show_headphones || state.is_music || act == "music" || act == "gaming";
    if !wearing_gold_hp && wear_hp {
        if let Some(ref hp_name) = compiled.skin.headphones {
            if let Some(sp) = compiled.sprites.get(hp_name) {
                stage.draw_sprite(Some(sp), "on", cx, cy, None, body_alpha, 0.0, vfx_time);
            }
        }
    }

    // Call headset + boom mic + LED
    if state.is_in_call {
        let ba = |c: Rgba| c.with_alpha(body_alpha);
        let ear_x = body_left - 2;
        let ear_y = eye_y + 2;
        for dy in -6..=6 {
            stage.blend_px(ear_x - 2, ear_y + dy, ba(Rgba(0x0f, 0x17, 0x2a, 255)));
            stage.blend_px(ear_x - 1, ear_y + dy, ba(Rgba(0x33, 0x41, 0x55, 255)));
            stage.blend_px(ear_x, ear_y + dy, ba(Rgba(0x47, 0x55, 0x69, 255)));
            stage.blend_px(ear_x + 1, ear_y + dy, ba(Rgba(0x1e, 0x29, 0x3b, 255)));
        }
        stage.blend_px(ear_x - 1, ear_y - 4, ba(Rgba(0x94, 0xa3, 0xb8, 255)));
        stage.blend_px(ear_x - 1, ear_y - 3, ba(Rgba(0x94, 0xa3, 0xb8, 255)));
        if !wear_hp && !wearing_gold_hp {
            let band_top = body_top - 3;
            for y in band_top..=(ear_y - 6) {
                stage.blend_px(ear_x - 1, y, ba(Rgba(0x0f, 0x17, 0x2a, 255)));
                stage.blend_px(ear_x, y, ba(Rgba(0x33, 0x41, 0x55, 255)));
            }
            for x in ear_x..=body_right {
                let arch = if x < ear_x + 5 || x > body_right - 5 { 1 } else { 0 };
                stage.blend_px(x, band_top + arch, ba(Rgba(0x0f, 0x17, 0x2a, 255)));
                stage.blend_px(x, band_top + arch + 1, ba(Rgba(0x33, 0x41, 0x55, 255)));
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
            stage.blend_px(mx, my, ba(Rgba(0x0f, 0x17, 0x2a, 255)));
            stage.blend_px(mx, my - 1, ba(Rgba(0x64, 0x74, 0x8b, 255)));
        }
        let led_on = (vfx_time * 6.0).sin() > -0.2;
        stage.fill_rect(mic_tx - 1, mic_ty - 2, 4, 4, ba(Rgba(0x0f, 0x17, 0x2a, 255)));
        stage.fill_rect(mic_tx, mic_ty - 1, 2, 2, ba(Rgba(0x33, 0x41, 0x55, 255)));
        stage.blend_px(
            mic_tx + 2,
            mic_ty - 1,
            ba(if led_on {
                Rgba(0x4a, 0xde, 0x80, 255)
            } else {
                Rgba(0x15, 0x80, 0x3d, 255)
            }),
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
                    stage.blend_px(cx0 + c as i32, cy0 + r as i32, Rgba(0x0b, 0x11, 0x20, 255).with_alpha(body_alpha));
                } else if ch == 'w' {
                    stage.blend_px(cx0 + c as i32, cy0 + r as i32, Rgba(0xf8, 0xfa, 0xfc, 255).with_alpha(body_alpha));
                }
            }
        }
    }

    // 5.1. Smoke break prop (cute pixel cigarette + pulsing ember + rising smoke wisps)
    if state.smoke_break_active {
        let ba = |c: Rgba| c.with_alpha(body_alpha);
        let dir = side_sign;
        let cig_x = if dir > 0 { mouth_x + 4 } else { mouth_x - 16 };
        let cig_y = mouth_y + 1;
        let ink = ba(Rgba(0x0f, 0x17, 0x2a, 255));
        let filter = ba(Rgba(0xf5, 0x9e, 0x0b, 255));
        let paper = ba(Rgba(0xf8, 0xfa, 0xfc, 255));
        let ember_bright = (vfx_time * 4.5).sin() > 0.0;
        let ember = ba(if ember_bright {
            Rgba(0xf9, 0x73, 0x16, 255)
        } else {
            Rgba(0xef, 0x44, 0x44, 255)
        });
        // Outline + body (12x4 px)
        stage.fill_rect(cig_x - 1, cig_y - 1, 14, 4, ink);
        if dir > 0 {
            stage.fill_rect(cig_x, cig_y, 3, 2, filter);
            stage.fill_rect(cig_x + 3, cig_y, 7, 2, paper);
            stage.fill_rect(cig_x + 10, cig_y, 2, 2, ember);
        } else {
            stage.fill_rect(cig_x, cig_y, 2, 2, ember);
            stage.fill_rect(cig_x + 2, cig_y, 7, 2, paper);
            stage.fill_rect(cig_x + 9, cig_y, 3, 2, filter);
        }
        let tip_x = if dir > 0 { cig_x + 11 } else { cig_x };
        for i in 0..3 {
            let u = (vfx_time * 0.65 + i as f32 * 0.33).fract();
            let wx = tip_x + ((u * std::f32::consts::TAU + i as f32).sin() * 3.5).round() as i32;
            let wy = cig_y - 3 - (u * 22.0).round() as i32;
            let wa = (u * std::f32::consts::PI).sin() * 0.68 * body_alpha;
            let sz = if u > 0.55 { 4 } else { 3 };
            stage.fill_rect(wx, wy, sz, sz, Rgba(0xe2, 0xe8, 0xf0, 255).with_alpha(wa));
        }
    }

    // 5.2. Hand equipment slot (hidden while an activity or mini-scene holds a prop on the same side)
    let has_mini_prop = matches!(
        scene,
        IdleSceneKind::CoffeeBreak
            | IdleSceneKind::Juggling
            | IdleSceneKind::ReadingChill
            | IdleSceneKind::GamingHandheld
            | IdleSceneKind::WaveHello
            | IdleSceneKind::Fishing
            | IdleSceneKind::Drawing
            | IdleSceneKind::PaperPlane
    );
    let activity_occupies_hand = has_mini_prop
        || act == "cleaning"
        || state.is_cleaning
        || act == "gaming"
        || act == "watching"
        || state.is_watching
        || act == "coding"
        || act == "vibecoding"
        || state.is_watching_task;

    if !activity_occupies_hand {
        if let Some(ref hand_id) = state.equipped.hand {
            if let Some(sp_key) = achievements::item_by_id(hand_id).and_then(|i| i.sprite_key) {
                let hand_pt = if state.prefer_left {
                    compiled.attach_hand_left
                } else {
                    compiled.attach_hand_right
                };
                let hx = cx + hand_pt[0];
                let hy = cy + hand_pt[1];
                stage.draw_sprite_clamped(
                    compiled.get_prop(sp_key),
                    "on",
                    hx,
                    hy,
                    state.prefer_left,
                    state.trick_alpha,
                );
            }
        }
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
            stage.draw_sprite(compiled.get_prop("propCoffee"), sf, mug_x, mug_y, None, body_alpha, 0.0, vfx_time);
            stage.draw_sprite(
                compiled.get_prop("propSmallPaw"),
                "a",
                mug_x - coffee_sign * 8,
                mug_y + 2,
                None,
                body_alpha,
                0.0,
                vfx_time,
            );
        }
        IdleSceneKind::WaveHello => {
            const WFS: [&str; 4] = ["a", "b", "c", "b"];
            let wf = WFS[((vfx_time * 8.0) as usize) % 4];
            let paw_x = if side_sign > 0 { body_right + 10 } else { body_left - 10 };
            let paw_y = cy + 8;
            stage.draw_sprite(compiled.get_prop("propWavePaw"), wf, paw_x, paw_y, None, body_alpha, 0.0, vfx_time);
            if wf == "a" || wf == "c" {
                let mx = if wf == "a" { paw_x - 11 } else { paw_x + 9 };
                stage.fill_rect(mx, paw_y - 16, 2, 2, Rgba(0x7d, 0xd3, 0xfc, 230).with_alpha(body_alpha));
                stage.fill_rect(
                    mx + if wf == "a" { -2 } else { 2 },
                    paw_y - 12,
                    2,
                    2,
                    Rgba(0xba, 0xe6, 0xfd, 191).with_alpha(body_alpha),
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
                draw_pixel_ball(stage, bx, by, col.with_alpha(body_alpha), hi.with_alpha(body_alpha));
                if !(0.14..=0.86).contains(&t) {
                    if (going_r && t < 0.14) || (!going_r && t > 0.86) {
                        paw_l_b = -3;
                    } else {
                        paw_r_b = -3;
                    }
                }
            }
            let paw = compiled.get_prop("propSmallPaw");
            stage.draw_sprite(paw, "a", cx - paw_off_x, paw_base_y + paw_l_b, None, body_alpha, 0.0, vfx_time);
            stage.draw_sprite(paw, "a", cx + paw_off_x, paw_base_y + paw_r_b, None, body_alpha, 0.0, vfx_time);
        }
        IdleSceneKind::ButterflyChase => {
            if let Some([bx, by]) = state.butterfly_pos {
                let ff = if ((vfx_time * 9.0) as i32) % 2 == 0 { "a" } else { "b" };
                stage.fill_rect(bx - 6, by + 4, 2, 2, Rgba(0xfd, 0xe0, 0x47, 140).with_alpha(body_alpha));
                stage.fill_rect(bx - 12, by + 6, 2, 2, Rgba(0x7d, 0xd3, 0xfc, 90).with_alpha(body_alpha));
                stage.draw_sprite(compiled.get_prop("propButterfly"), ff, bx, by, None, body_alpha, 0.0, vfx_time);
            }
        }
        IdleSceneKind::ReadingChill => {
            let pf = if ((vfx_time * 1.4) as i32) % 2 == 0 { "a" } else { "b" };
            let book = compiled.get_prop("propBook");
            let paw = compiled.get_prop("propSmallPaw");
            let by = clamp_prop_y(state.docked_floor, foot_floor_y, book, body_bottom - 1);
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, paw, body_bottom + 1);
            stage.draw_sprite(book, pf, cx, by, None, body_alpha, 0.0, vfx_time);
            stage.draw_sprite(paw, "a", cx - 18, py, None, body_alpha, 0.0, vfx_time);
            stage.draw_sprite(paw, "a", cx + 18, py, None, body_alpha, 0.0, vfx_time);
        }
        IdleSceneKind::GamingHandheld => {
            let hf = if ((vfx_time * 6.5) as i32) % 2 == 0 { "a" } else { "b" };
            let hh = compiled.get_prop("propHandheld");
            let hy = clamp_prop_y(state.docked_floor, foot_floor_y, hh, body_bottom - 3);
            stage.draw_sprite(hh, hf, cx, hy, None, body_alpha, 0.0, vfx_time);
        }
        IdleSceneKind::Fishing => {
            // Rank Friend scene: pixel fishing rod, line, bobber & jumping fish catch!
            let ba = |c: Rgba| c.with_alpha(body_alpha);
            let s = side_sign;
            let grip_x = if s > 0 { body_right + 2 } else { body_left - 2 };
            let grip_y = body_bottom - 16;
            let tip_x = (grip_x + s * 22).clamp(6, STAGE_W as i32 - 7);
            let tip_y = (body_top - 6).max(6);
            for i in 0..=11 {
                let f = i as f32 / 11.0;
                let rx = (grip_x as f32 + (tip_x - grip_x) as f32 * f).round() as i32;
                let ry = (grip_y as f32 + (tip_y - grip_y) as f32 * f).round() as i32;
                stage.fill_rect(rx, ry, 2, 2, ba(Rgba(0xa1, 0x62, 0x07, 255)));
                stage.blend_px(rx, ry, ba(Rgba(0xca, 0x8a, 0x04, 255)));
            }
            let bob_wave = ((vfx_time * 5.0).sin() * 2.0).round() as i32;
            let bob_y = (body_bottom - 4 + bob_wave).min(STAGE_H as i32 - 8);
            for y in tip_y..=bob_y {
                if y % 2 == 0 {
                    stage.blend_px(tip_x, y, ba(Rgba(0xe2, 0xe8, 0xf0, 210)));
                }
            }
            stage.fill_rect(tip_x - 2, bob_y - 2, 4, 2, ba(Rgba(0xef, 0x44, 0x44, 255)));
            stage.fill_rect(tip_x - 2, bob_y, 4, 2, ba(Rgba(0xf8, 0xfa, 0xfc, 255)));
            stage.fill_rect(tip_x - 6, bob_y + 3, 12, 1, ba(Rgba(0x38, 0xbd, 0xf8, 175)));
            if scene_p > 0.68 {
                let fp = ((scene_p - 0.68) / 0.32).clamp(0.0, 1.0);
                let fy = (bob_y as f32 - (fp * std::f32::consts::PI).sin() * 20.0).round() as i32;
                let fx = tip_x - s * (fp * 8.0).round() as i32;
                stage.fill_rect(fx - 3, fy - 2, 6, 4, ba(Rgba(0x38, 0xbd, 0xf8, 255)));
                stage.fill_rect(fx + s * 3, fy - 1, 2, 2, ba(Rgba(0x7d, 0xd3, 0xfc, 255)));
                stage.blend_px(fx - s * 2, fy - 1, ba(Rgba(0x11, 0x18, 0x27, 255)));
            }
        }
        IdleSceneKind::Drawing => {
            let ba = |c: Rgba| c.with_alpha(body_alpha);
            let s = side_sign;
            let ex = if s > 0 { (body_right + 14).min(STAGE_W as i32 - 14) } else { (body_left - 14).max(14) };
            let ey = (body_bottom - 16).clamp(24, STAGE_H as i32 - 18);
            stage.fill_rect(ex - 6, ey + 6, 2, 10, ba(Rgba(0xa1, 0x62, 0x07, 255)));
            stage.fill_rect(ex + 5, ey + 6, 2, 10, ba(Rgba(0xa1, 0x62, 0x07, 255)));
            stage.fill_rect(ex - 9, ey - 8, 18, 15, ba(Rgba(0x11, 0x18, 0x27, 255)));
            stage.fill_rect(ex - 7, ey - 6, 14, 11, ba(Rgba(0xf8, 0xfa, 0xfc, 255)));
            if scene_p > 0.15 {
                stage.fill_rect(ex - 6, ey - 5, 12, 4, ba(Rgba(0x7d, 0xd3, 0xfc, 255)));
            }
            if scene_p > 0.35 {
                stage.fill_rect(ex - 6, ey - 1, 12, 5, ba(Rgba(0x4a, 0xde, 0x80, 255)));
            }
            if scene_p > 0.58 {
                stage.fill_rect(ex + 1, ey - 5, 4, 4, ba(Rgba(0xfb, 0xbf, 0x24, 255)));
            }
            if scene_p > 0.78 {
                stage.fill_rect(ex - 4, ey - 2, 3, 3, ba(Rgba(0xef, 0x44, 0x44, 255)));
            }
            let bx = ex - 4 + ((vfx_time * 6.0).sin() * 5.0).round() as i32;
            let by = ey - 1 + ((vfx_time * 4.5).cos() * 3.0).round() as i32;
            stage.fill_rect(bx, by, 2, 2, ba(Rgba(0xec, 0x48, 0x99, 255)));
            stage.fill_rect(bx - s * 2, by + 2, 2, 5, ba(Rgba(0xca, 0x8a, 0x04, 255)));
        }
        IdleSceneKind::PaperPlane => {
            let ba = |c: Rgba| c.with_alpha(body_alpha);
            let p = scene_p;
            let px = (16.0 + p * (STAGE_W as f32 - 32.0)).round() as i32;
            let py = ((body_top - 4) as f32 - (p * std::f32::consts::PI).sin() * 24.0
                + (p * std::f32::consts::TAU * 1.5).sin() * 4.0)
                .round()
                .clamp(8.0, STAGE_H as f32 - 20.0) as i32;
            for k in 1..=5 {
                let tp = (p - k as f32 * 0.06).max(0.0);
                if tp > 0.01 {
                    let tx = (16.0 + tp * (STAGE_W as f32 - 32.0)).round() as i32;
                    let ty = ((body_top - 4) as f32 - (tp * std::f32::consts::PI).sin() * 24.0
                        + (tp * std::f32::consts::TAU * 1.5).sin() * 4.0)
                        .round()
                        .clamp(8.0, STAGE_H as f32 - 20.0) as i32;
                    stage.fill_rect(tx, ty, 2, 2, ba(Rgba(0xba, 0xe6, 0xfd, (200 - k * 32).max(40) as u8)));
                }
            }
            stage.fill_rect(px - 6, py - 2, 12, 2, ba(Rgba(0xf8, 0xfa, 0xfc, 255)));
            stage.fill_rect(px - 4, py, 10, 2, ba(Rgba(0xe2, 0xe8, 0xf0, 255)));
            stage.fill_rect(px - 2, py + 2, 4, 2, ba(Rgba(0x94, 0xa3, 0xb8, 255)));
            stage.fill_rect(px + 6, py - 1, 2, 2, ba(Rgba(0xff, 0xff, 0xff, 255)));
        }
        IdleSceneKind::Celebration => {
            let colors = [
                Rgba(0xfb, 0xbf, 0x24, 255),
                Rgba(0xf4, 0x72, 0xb6, 255),
                Rgba(0x38, 0xbd, 0xf8, 255),
                Rgba(0x4a, 0xde, 0x80, 255),
                Rgba(0xc0, 0x84, 0xfc, 255),
            ];
            for i in 0..16 {
                let u = (vfx_time * 0.55 + i as f32 * 0.19).fract();
                let x = 14 + ((i * 29 + ((vfx_time * 18.0 + i as f32).sin() * 6.0) as i32).rem_euclid(STAGE_W as i32 - 28));
                let y = 4 + (u * (STAGE_H as f32 - 12.0)) as i32;
                let a = (u * std::f32::consts::PI).sin().clamp(0.2, 1.0) * body_alpha;
                let col = colors[i as usize % colors.len()].with_alpha(a);
                if i % 3 == 0 {
                    draw_tiny_star(stage, x, y, col);
                } else {
                    stage.fill_rect(x, y, 3, 2, col);
                }
            }
        }
        _ => {}
    }

    // 5.6. BestFriend click trick: juggling drawn pixel cursors (never touches real OS cursor!)
    if state.trick_cursor_juggle {
        let paw_off_x = (body_half_w + 6).clamp(24, 48);
        let paw_base_y = body_bottom - 6;
        let peak_h = (body_bottom - base_body_top + 16).max(38) as f32;
        const MINI_CURSOR: &[&str] = &[
            "k......",
            "kk.....",
            "kwk....",
            "kwwk...",
            "kwwwk..",
            "kwwwwk.",
            "kwwkkk.",
            "kw.kwk.",
            "k...kk.",
        ];
        for i in 0..3 {
            let phase = i as f32 / 3.0;
            let u = (vfx_time * 1.65 + phase).fract();
            let going_r = u < 0.5;
            let t = if going_r { u * 2.0 } else { (u - 0.5) * 2.0 };
            let x0 = if going_r { cx - paw_off_x } else { cx + paw_off_x } as f32;
            let x1 = if going_r { cx + paw_off_x } else { cx - paw_off_x } as f32;
            let bx = (x0 + (x1 - x0) * t).round() as i32;
            let arc = 4.0 * t * (1.0 - t);
            let by = ((paw_base_y - 8) as f32 - arc * peak_h).round().max(6.0) as i32;
            for (r, row) in MINI_CURSOR.iter().enumerate() {
                for (c, ch) in row.chars().enumerate() {
                    if ch == 'k' {
                        stage.blend_px(bx + c as i32 - 3, by + r as i32 - 4, Rgba(0x0b, 0x11, 0x20, 255));
                    } else if ch == 'w' {
                        stage.blend_px(bx + c as i32 - 3, by + r as i32 - 4, Rgba(0xf8, 0xfa, 0xfc, 255));
                    }
                }
            }
        }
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
            let hx = (cx as f32 + (i - 1) as f32 * 32.0 + (th * std::f32::consts::TAU + i as f32).sin() * 5.0).round() as i32;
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
    if !has_mini_prop {
        let right_px = if side_sign > 0 { body_right + 11 } else { body_left - 11 };
        let left_px = if side_sign > 0 { body_left - 11 } else { body_right + 11 };

        if act == "cleaning" || state.is_cleaning {
            let sp = compiled.get_prop("propBroom");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 16);
            stage.draw_sprite_clamped(sp, frame_key, right_px, py, false, body_alpha);
        } else if act == "gaming" {
            let sp = compiled.get_prop("propGamepad");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 2);
            stage.draw_sprite(sp, frame_key, cx, py, None, body_alpha, 0.0, vfx_time);
        } else if act == "watching" || state.is_watching {
            let sp = compiled.get_prop("propPopcorn");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 12);
            stage.draw_sprite_clamped(sp, frame_key, right_px, py, false, body_alpha);
            if state.is_typing {
                let kb = compiled.get_prop("propKeyboard");
                let ky = clamp_prop_y(state.docked_floor, foot_floor_y, kb, body_bottom + 1);
                stage.draw_sprite(kb, frame_key, cx, ky, None, body_alpha, 0.0, vfx_time);
            }
        } else if act == "coding" || act == "vibecoding" {
            let sp = compiled.get_prop("propCoffee");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 10);
            stage.draw_sprite_clamped(sp, frame_key, left_px, py, false, body_alpha);
            if state.is_typing {
                let kb = compiled.get_prop("propKeyboard");
                let ky = clamp_prop_y(state.docked_floor, foot_floor_y, kb, body_bottom + 1);
                stage.draw_sprite(kb, frame_key, cx, ky, None, body_alpha, 0.0, vfx_time);
            }
        } else if act == "typing" || state.is_typing {
            let kb = compiled.get_prop("propKeyboard");
            let ky = clamp_prop_y(state.docked_floor, foot_floor_y, kb, body_bottom + 1);
            stage.draw_sprite(kb, frame_key, cx, ky, None, body_alpha, 0.0, vfx_time);
        } else if act == "chatting" {
            stage.draw_sprite_clamped(
                compiled.get_prop("propChat"),
                frame_key,
                right_px,
                body_top + 14,
                false,
                body_alpha,
            );
        } else if act == "reading" {
            let sp = compiled.get_prop("propBook");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 1);
            stage.draw_sprite(sp, frame_key, cx, py, None, body_alpha, 0.0, vfx_time);
        } else if state.is_watching_task {
            let sp = compiled.get_prop("propMagnifier");
            let py = clamp_prop_y(state.docked_floor, foot_floor_y, sp, body_bottom - 18);
            stage.draw_sprite_clamped(sp, frame_key, right_px, py, false, body_alpha);
        }
    }

    if use_char_layer {
        if flip_upside_down {
            // Invert the entire character layer vertically around `cy` in-place (zero allocation)
            // so eyes, mouth, hats & glasses flip together!
            flip_rows_vertical_in_place(&mut stage.pixels, STAGE_W, STAGE_H, cy);
        }
        std::mem::swap(&mut stage.layer, &mut stage.pixels);
        if let Some(anim) = state.animation {
            anim.composite(stage, compiled, cx, cy, vfx_time, clamp_docked_floor);
        } else {
            for y in 0..STAGE_H as i32 {
                let row_off = y as usize * STAGE_W;
                for x in 0..STAGE_W as i32 {
                    let col = stage.layer[row_off + x as usize];
                    if col.3 != 0 {
                        stage.blend_px(x, y, col);
                    }
                }
            }
        }
    }

    if let Some((stick_side, stick_pull)) = state.wall_stick {
        draw_wall_slime_front(
            stage,
            stick_side,
            stick_pull,
            wall_body_left,
            wall_body_right,
            wall_body_top,
            wall_body_bottom,
            vfx_time,
        );
    }

    let (anim_ox, anim_oy) = state.animation.map_or((0, 0), |anim| {
        let ox = (anim.pose.dx + anim.pose.tilt * 8.0).round() as i32;
        let raw_oy = (anim.pose.dy + anim.pose.squash * 4.0).round() as i32;
        let oy = if clamp_docked_floor { raw_oy.min(0) } else { raw_oy };
        (ox, oy)
    });

    // 7. 5-bar pixel equalizer when audio is playing
    let max_band = state.audio_bands.iter().copied().fold(0.0f32, f32::max);
    if max_band > 0.03 && !(state.animation.is_some() && compiled.motion.style == "mechanical" && state.is_music) {
        let bar_w = 4;
        let bar_gap = 2;
        let total_w = 5 * bar_w + 4 * bar_gap;
        let start_x = cx + anim_ox - total_w / 2;
        let base_y = if state.docked_floor {
            base_body_bottom
        } else {
            (base_body_bottom + 8 + anim_oy).min(STAGE_H as i32 - 4)
        };
        let eq_colors = [
            Rgba(0x38, 0xbd, 0xf8, 235),
            Rgba(0x60, 0xa5, 0xfa, 235),
            Rgba(0x81, 0x8c, 0xf8, 235),
            Rgba(0xc0, 0x84, 0xfc, 235),
            Rgba(0xf4, 0x72, 0xb6, 235),
        ];
        for (i, (&band, &color)) in state.audio_bands.iter().zip(eq_colors.iter()).enumerate() {
            let h = ((band * 14.0).round() as i32).clamp(2, 14);
            let bx = start_x + (i as i32) * (bar_w + bar_gap);
            stage.fill_rect(bx, base_y - h + 1, bar_w, h, color.with_alpha(body_alpha));
        }
    }

    // 8. Front part of aura (in front of pet & props, tracking motion offset & rotation cohesively)
    if let Some(ref aura_id) = state.equipped.aura {
        if pose_angle.abs() >= 0.5_f32.to_radians() {
            stage.layer.resize(STAGE_W * STAGE_H, Rgba::TRANSPARENT);
            std::mem::swap(&mut stage.layer, &mut stage.pixels);
            stage.pixels.fill(Rgba::TRANSPARENT);
            draw_aura_front(
                stage,
                compiled,
                state,
                aura_id,
                cx,
                cy,
                body_left,
                body_top,
                body_right,
                body_bottom,
            );
            std::mem::swap(&mut stage.layer, &mut stage.pixels);
            let (sin_a, cos_a) = pose_angle.sin_cos();
            let pcx = cx as f32;
            let pcy = cy as f32;
            for y in 0..STAGE_H as i32 {
                let dy_rot = (y - anim_oy) as f32 - pcy;
                for x in 0..STAGE_W as i32 {
                    let dx_rot = (x - anim_ox) as f32 - pcx;
                    let ix = (pcx + dx_rot * cos_a + dy_rot * sin_a).round() as i32;
                    let iy = (pcy - dx_rot * sin_a + dy_rot * cos_a).round() as i32;
                    if !(0..STAGE_W as i32).contains(&ix) || !(0..STAGE_H as i32).contains(&iy) {
                        continue;
                    }
                    let col = stage.layer[iy as usize * STAGE_W + ix as usize];
                    if col.3 != 0 {
                        stage.blend_px(x, y, col);
                    }
                }
            }
        } else {
            draw_aura_front(
                stage,
                compiled,
                state,
                aura_id,
                cx + anim_ox,
                cy + anim_oy,
                body_left + anim_ox,
                body_top + anim_oy,
                body_right + anim_ox,
                body_bottom + anim_oy,
            );
        }
    }
}

/// Flips `pixels` vertically around row `cy` in-place (mapping row `y` <-> `2 * cy - y`,
/// clearing rows whose reflection falls outside `0..height`) with zero heap allocations.
fn flip_rows_vertical_in_place(pixels: &mut [Rgba], width: usize, height: usize, cy: i32) {
    let h = height as i32;
    for y in 0..h {
        let dy = 2 * cy - y;
        if !(0..h).contains(&dy) {
            let row = y as usize * width;
            pixels[row..row + width].fill(Rgba::TRANSPARENT);
        } else if y < dy {
            let (first, second) = pixels.split_at_mut(dy as usize * width);
            let row_y = y as usize * width;
            first[row_y..row_y + width].swap_with_slice(&mut second[..width]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_aligned_gold_headphones(
    stage: &mut PixelStage,
    body_left: i32,
    body_right: i32,
    head_top: i32,
    eye_y: i32,
    alpha: f32,
) {
    let ink = Rgba(0x11, 0x18, 0x27, 255).with_alpha(alpha);
    let gold = Rgba(0xfb, 0xbf, 0x24, 255).with_alpha(alpha);
    let hi = Rgba(0xfd, 0xe6, 0x8a, 255).with_alpha(alpha);
    let dk = Rgba(0xb4, 0x53, 0x09, 255).with_alpha(alpha);

    let lx = (body_left - 3).max(4);
    let rx = (body_right + 3).min(STAGE_W as i32 - 5);
    let mid_x = (lx + rx) as f32 * 0.5;
    let half_w = ((rx - lx) as f32 * 0.5).max(16.0);
    let arch_top = (head_top - 8).max(2);
    let ear_cy = (eye_y + 2).clamp(arch_top + 12, STAGE_H as i32 - 14);
    let arch_h = (ear_cy - arch_top).max(10) as f32;

    // Band arch connecting left and right earcups
    for x in lx..=rx {
        let nx = ((x as f32 - mid_x) / half_w).clamp(-1.0, 1.0);
        let curve = 1.0 - (1.0 - nx * nx * 0.85).max(0.0).sqrt();
        let ay = (arch_top as f32 + curve * arch_h * 0.92).round() as i32;
        stage.blend_px(x, ay - 1, ink);
        stage.blend_px(x, ay, hi);
        stage.blend_px(x, ay + 1, gold);
        stage.blend_px(x, ay + 2, dk);
        stage.blend_px(x, ay + 3, ink);
    }
    // Vertical stems down to earcups
    for &ex in &[lx, rx] {
        for y in (arch_top + (arch_h * 0.52) as i32)..=(ear_cy - 6) {
            stage.blend_px(ex - 2, y, ink);
            stage.blend_px(ex - 1, y, hi);
            stage.blend_px(ex, y, gold);
            stage.blend_px(ex + 1, y, dk);
            stage.blend_px(ex + 2, y, ink);
        }
    }
    // Chunky gold earcups hugging each side of the head
    for (ex, is_left) in [(lx, true), (rx, false)] {
        let cup_x = if is_left { ex - 4 } else { ex - 3 };
        let cup_y = ear_cy - 8;
        stage.fill_rect(cup_x, cup_y, 8, 17, ink);
        stage.fill_rect(cup_x + 1, cup_y + 1, 6, 15, gold);
        if is_left {
            stage.fill_rect(cup_x + 1, cup_y + 2, 2, 13, hi);
            stage.fill_rect(cup_x + 5, cup_y + 1, 2, 15, dk);
        } else {
            stage.fill_rect(cup_x + 5, cup_y + 2, 2, 13, hi);
            stage.fill_rect(cup_x + 1, cup_y + 1, 2, 15, dk);
        }
        // Highlight dot on earcup
        stage.fill_rect(cup_x + 3, cup_y + 4, 2, 3, hi);
    }
}

fn draw_pixel_note(stage: &mut PixelStage, x: i32, y: i32, col: Rgba) {
    // Crisp 6x8 pixel eighth note
    stage.fill_rect(x, y + 4, 4, 3, col);
    stage.fill_rect(x + 3, y, 2, 6, col);
    stage.fill_rect(x + 4, y, 3, 2, col);
    stage.fill_rect(x + 5, y + 2, 2, 1, col);
}

fn draw_pixel_gear(stage: &mut PixelStage, cx: i32, cy: i32, r: i32, angle: f32, col: Rgba, hi: Rgba) {
    let ink = Rgba(0x11, 0x18, 0x27, col.3);
    // Outer ring
    let r2 = (r * r) as f32;
    let ir2 = ((r - 3).max(2) * (r - 3).max(2)) as f32;
    for dy in -r..=r {
        for dx in -r..=r {
            let d2 = (dx * dx + dy * dy) as f32;
            if d2 <= r2 && d2 >= ir2 {
                stage.blend_px(cx + dx, cy + dy, if dy < 0 { hi } else { col });
            }
        }
    }
    // 6 rotating teeth
    for i in 0..6 {
        let a = angle + i as f32 * std::f32::consts::TAU / 6.0;
        let tx = (cx as f32 + a.cos() * (r as f32 + 1.5)).round() as i32;
        let ty = (cy as f32 + a.sin() * (r as f32 + 1.5)).round() as i32;
        stage.fill_rect(tx - 1, ty - 1, 3, 3, col);
        stage.blend_px(tx, ty, hi);
    }
    // Center axle dot
    stage.fill_rect(cx - 1, cy - 1, 3, 3, ink);
}

fn draw_pixel_moon(stage: &mut PixelStage, cx: i32, cy: i32, phase: f32, alpha: f32) {
    // 15x15 crisp pixel moon showing real astronomical lunar phase (0 = new, 0.5 = full)
    let r = 7i32;
    let lit = Rgba(0xfe, 0xf0, 0x8a, 255).with_alpha(alpha);
    let lit_hi = Rgba(0xff, 0xfb, 0xeb, 255).with_alpha(alpha);
    let crater = Rgba(0xea, 0xb3, 0x08, 255).with_alpha(alpha * 0.85);
    let dark = Rgba(0x1e, 0x29, 0x3b, 255).with_alpha(alpha * 0.72);
    let rim = Rgba(0x0f, 0x17, 0x2a, 255).with_alpha(alpha * 0.85);
    let glow = Rgba(0xfd, 0xe0, 0x47, 255).with_alpha(alpha * 0.22);

    // Subtle halo glow behind moon
    for dy in -(r + 2)..=(r + 2) {
        for dx in -(r + 2)..=(r + 2) {
            let d2 = dx * dx + dy * dy;
            if d2 <= (r + 2) * (r + 2) && d2 > r * r {
                stage.blend_px(cx + dx, cy + dy, glow);
            }
        }
    }

    // Terminator math: phase 0..0.5 waxing (right side lit), 0.5..1.0 waning (left side lit)
    let p = phase.rem_euclid(1.0);
    let cos_p = (p * std::f32::consts::TAU).cos(); // +1 new, 0 quarter, -1 full
    let waxing = p <= 0.5;

    for dy in -r..=r {
        let half_chord = ((r * r - dy * dy).max(0) as f32).sqrt();
        for dx in -r..=r {
            let d2 = dx * dx + dy * dy;
            if d2 > r * r {
                continue;
            }
            if d2 >= (r - 1) * (r - 1) + 4 {
                stage.blend_px(cx + dx, cy + dy, rim);
                continue;
            }
            let term_x = if waxing {
                half_chord * cos_p
            } else {
                -half_chord * cos_p
            };
            let is_lit = if waxing {
                (dx as f32) >= term_x
            } else {
                (dx as f32) <= term_x
            };
            if is_lit {
                let is_crater = (dx == -2 && dy == -2) || (dx == 2 && dy == 1) || (dx == 0 && dy == 3);
                let col = if is_crater {
                    crater
                } else if dy < -2 {
                    lit_hi
                } else {
                    lit
                };
                stage.blend_px(cx + dx, cy + dy, col);
            } else {
                stage.blend_px(cx + dx, cy + dy, dark);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_aura_back(
    stage: &mut PixelStage,
    compiled: &CompiledSkin,
    state: &RenderState,
    aura_id: &str,
    active_body_frame: &str,
    cx: i32,
    cy: i32,
    body_left: i32,
    body_top: i32,
    body_right: i32,
    body_bottom: i32,
) {
    let t = if state.aura_frozen { 0.0 } else { state.vfx_time };
    let alpha = state.trick_alpha;

    match aura_id {
        "aura_gold_outline" => {
            // Fast silhouette outline: draw tinted faceBase at cardinal/diagonal offsets behind body
            // using the exact active motion body frame so it moves & flips cohesively with the pet!
            let face_base = compiled.sprites.get(&compiled.face_base_name);
            let pulse = 0.72 + ((t * 2.8).sin() + 1.0) * 0.14;
            let gold = if state.is_anniversary {
                Rgba(0xfe, 0xf0, 0x8a, 255)
            } else {
                Rgba(0xfb, 0xbf, 0x24, 255)
            };
            let a = (if state.is_anniversary { 0.96 } else { pulse }) * alpha;
            let offsets: &[(i32, i32)] = if state.is_anniversary {
                &[(-2, 0), (2, 0), (0, -2), (0, 2), (-2, -2), (2, -2), (-2, 2), (2, 2)]
            } else {
                &[(-2, 0), (2, 0), (0, -2), (0, 2)]
            };
            for &(ox, oy) in offsets {
                stage.draw_sprite(face_base, active_body_frame, cx + ox, cy + oy, Some(gold), a, 0.0, t);
            }
        }
        "aura_code_rain" => {
            // Matrix green/cyan rain columns framing the outer silhouette + backdrop (denser when vibecoding)
            let is_ai = state.activity == "vibecoding";
            let speed = if is_ai { 1.45 } else { 0.8 };
            let y0 = (body_top - 16).max(2);
            let h = (body_bottom - y0 + 14).max(40);
            let xs: &[i32] = if is_ai {
                &[
                    body_left - 16,
                    body_left - 10,
                    body_left - 4,
                    body_left + 8,
                    cx - 10,
                    cx + 10,
                    body_right - 8,
                    body_right + 4,
                    body_right + 10,
                    body_right + 16,
                ]
            } else {
                &[
                    body_left - 14,
                    body_left - 6,
                    cx - 14,
                    cx + 14,
                    body_right + 6,
                    body_right + 14,
                ]
            };
            for (i, &rx) in xs.iter().enumerate() {
                let x = rx.clamp(2, STAGE_W as i32 - 4);
                let phase = (t * speed + i as f32 * 0.31).fract();
                let head_y = y0 + (phase * h as f32) as i32;
                let tail = if is_ai { 6 } else { 4 };
                for k in 0..tail {
                    let py = head_y - k * 4;
                    if py >= 0 && py < STAGE_H as i32 - 3 {
                        let fade = (1.0 - k as f32 / tail as f32) * (if is_ai { 0.95 } else { 0.78 }) * alpha;
                        let col = if k == 0 {
                            Rgba(0x86, 0xef, 0xac, 255).with_alpha(fade)
                        } else if (i + k as usize).is_multiple_of(3) {
                            Rgba(0x22, 0xd3, 0xee, 255).with_alpha(fade)
                        } else {
                            Rgba(0x22, 0xc5, 0x5e, 255).with_alpha(fade)
                        };
                        stage.fill_rect(x, py, 2, 3, col);
                    }
                }
            }
        }
        "aura_levitate" => {
            // Glowing meditation rings below the hovering pet
            if !state.break_due {
                let ring_y = (STAGE_CY + compiled.rel_bottom - 1).min(STAGE_H as i32 - 6);
                let hw = ((body_right - body_left) / 2).clamp(18, 42);
                let pulse = ((t * 3.0).sin() + 1.0) * 0.5;
                let c1 = Rgba(0x38, 0xbd, 0xf8, 255).with_alpha((0.45 + pulse * 0.35) * alpha);
                let c2 = Rgba(0xfe, 0xf0, 0x8a, 255).with_alpha((0.35 + (1.0 - pulse) * 0.3) * alpha);
                stage.fill_rect(cx - hw + 4, ring_y, (hw - 4) * 2, 2, c1);
                stage.fill_rect(cx - hw / 2, ring_y + 3, hw, 2, c2);
            }
        }
        "aura_gears" => {
            // Brass & steel interlocking gears behind top-left & bottom-right corners; spin when watcher active
            let spin = if state.is_watching_task { t * 2.8 } else { 0.35 };
            let brass = Rgba(0xfb, 0xbf, 0x24, 255).with_alpha(0.92 * alpha);
            let brass_hi = Rgba(0xfe, 0xf0, 0x8a, 255).with_alpha(0.92 * alpha);
            let steel = Rgba(0x94, 0xa3, 0xb8, 255).with_alpha(0.9 * alpha);
            let steel_hi = Rgba(0xe2, 0xe8, 0xf0, 255).with_alpha(0.9 * alpha);
            draw_pixel_gear(stage, (body_left - 4).max(10), (body_top + 6).max(10), 7, spin, brass, brass_hi);
            draw_pixel_gear(stage, (body_right + 5).min(STAGE_W as i32 - 11), (body_bottom - 10).min(STAGE_H as i32 - 11), 8, -spin * 0.85, steel, steel_hi);
            draw_pixel_gear(stage, (body_right - 4).min(STAGE_W as i32 - 9), (body_top + 2).max(9), 5, spin * 1.2, brass, brass_hi);
        }
        "aura_fire" => {
            // Rising pixel flames behind lower/side edges; grows dynamically with typing_intensity
            let inten = state.typing_intensity.clamp(0.18, 1.0);
            let count = (6.0 + inten * 6.0).round() as i32;
            let span = (body_right - body_left + 16).max(36);
            let x0 = body_left - 8;
            for i in 0..count {
                let fx = x0 + (i * span) / count.max(1);
                let wave = ((t * 9.0 + i as f32 * 1.3).sin() + 1.0) * 0.5;
                let fh = ((8.0 + inten * 18.0) * (0.65 + wave * 0.55)).round() as i32;
                let fy = (body_bottom + 2).min(STAGE_H as i32 - 2);
                // Outer red flame, mid orange, inner yellow core
                stage.fill_rect(fx - 2, fy - fh, 6, fh, Rgba(0xef, 0x44, 0x44, 255).with_alpha(0.75 * alpha));
                let mh = (fh * 2 / 3).max(3);
                stage.fill_rect(fx - 1, fy - mh, 4, mh, Rgba(0xf9, 0x73, 0x16, 255).with_alpha(0.88 * alpha));
                let ih = (fh / 3).max(2);
                stage.fill_rect(fx, fy - ih, 2, ih, Rgba(0xfe, 0xf0, 0x8a, 255).with_alpha(0.95 * alpha));
            }
        }
        "aura_star_trail" => {
            // Streaming star trail behind the pet when flying, plus gentle stardust orbit when idle
            if let Some([fvx, fvy]) = state.fly_vel {
                let spd = fvx.hypot(fvy);
                if spd > 0.12 {
                    let nx = -fvx / spd;
                    let ny = -fvy / spd;
                    for i in 0..8 {
                        let dist = 14.0 + i as f32 * 8.0 + (t * 20.0).fract() * 6.0;
                        let spread = ((i as f32 * 2.1 + t * 5.0).sin()) * 14.0;
                        let sx = (cx as f32 + nx * dist - ny * spread).round() as i32;
                        let sy = (cy as f32 + ny * dist + nx * spread).round() as i32;
                        let a = (1.0 - i as f32 / 8.5) * alpha;
                        let col = if i % 2 == 0 {
                            Rgba(0xfe, 0xf0, 0x8a, 255)
                        } else {
                            Rgba(0x7d, 0xd3, 0xfc, 255)
                        };
                        draw_tiny_star(stage, sx, sy, col.with_alpha(a));
                    }
                }
            }
        }
        "aura_moon" => {
            let mx = (body_right + 10).min(STAGE_W as i32 - 11);
            let my = (body_top - 4).max(11);
            draw_pixel_moon(stage, mx, my, state.moon_phase, alpha);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_aura_front(
    stage: &mut PixelStage,
    _compiled: &CompiledSkin,
    state: &RenderState,
    aura_id: &str,
    cx: i32,
    cy: i32,
    body_left: i32,
    body_top: i32,
    body_right: i32,
    body_bottom: i32,
) {
    let t = if state.aura_frozen { 0.0 } else { state.vfx_time };
    let alpha = state.trick_alpha;

    match aura_id {
        "aura_gold_outline" => {
            // Subtle drifting gold sparkles (extra bright on anniversary)
            let count = if state.is_anniversary { 6 } else { 3 };
            let rx = ((body_right - body_left) / 2 + 8).max(24) as f32;
            let ry = ((body_bottom - body_top) / 2 + 6).max(24) as f32;
            for i in 0..count {
                let ang = t * 1.1 + i as f32 * std::f32::consts::TAU / count as f32;
                let sx = (cx as f32 + ang.cos() * rx).round() as i32;
                let sy = (cy as f32 + ang.sin() * ry).round() as i32;
                let tw = 0.45 + ((t * 4.5 + i as f32 * 1.7).sin() + 1.0) * 0.27;
                draw_tiny_star(stage, sx, sy, Rgba(0xfe, 0xf0, 0x8a, 255).with_alpha(tw * alpha));
            }
        }
        "aura_sparkle" => {
            // Crisp twinkling stars around silhouette; explodes into bright flash after cleaning
            let burst = state.clean_flash.clamp(0.0, 1.0);
            let count = if burst > 0.05 { 10 } else { 5 };
            let rx = ((body_right - body_left) / 2 + 9 + (burst * 8.0) as i32) as f32;
            let ry = ((body_bottom - body_top) / 2 + 8 + (burst * 6.0) as i32) as f32;
            for i in 0..count {
                let ang = t * 1.5 + i as f32 * std::f32::consts::TAU / count as f32;
                let sx = (cx as f32 + ang.cos() * rx).round() as i32;
                let sy = (cy as f32 + ang.sin() * ry).round() as i32;
                let tw = (0.35 + ((t * 6.0 + i as f32 * 1.3).sin() + 1.0) * 0.32 + burst * 0.35).min(1.0);
                let col = match i % 3 {
                    0 => Rgba(0xff, 0xff, 0xff, 255),
                    1 => Rgba(0x7d, 0xd3, 0xfc, 255),
                    _ => Rgba(0xfe, 0xf0, 0x8a, 255),
                };
                draw_tiny_star(stage, sx, sy, col.with_alpha(tw * alpha));
            }
        }
        "aura_notes" => {
            // Rising pixel music notes scaled by live audio level
            let audio_lvl = state.audio_bands.iter().copied().fold(0.0f32, f32::max);
            let count = if audio_lvl > 0.15 { 5 } else { 3 };
            let speed = 0.55 + audio_lvl * 1.1;
            let colors = [
                Rgba(0x38, 0xbd, 0xf8, 255),
                Rgba(0xf4, 0x72, 0xb6, 255),
                Rgba(0xfb, 0xbf, 0x24, 255),
                Rgba(0xc0, 0x84, 0xfc, 255),
                Rgba(0x4a, 0xde, 0x80, 255),
            ];
            for i in 0..count {
                let u = (t * speed + i as f32 / count as f32).fract();
                let side = if i % 2 == 0 { 1 } else { -1 };
                let base_x = if side > 0 { body_right + 5 } else { body_left - 11 };
                let nx = (base_x as f32 + (u * std::f32::consts::TAU).sin() * 5.0).round() as i32;
                let ny = ((body_bottom - 14) as f32 - u * (body_bottom - body_top + 18) as f32).round() as i32;
                let a = (u * std::f32::consts::PI).sin() * (0.65 + audio_lvl * 0.35) * alpha;
                draw_pixel_note(stage, nx, ny, colors[i % colors.len()].with_alpha(a));
            }
        }
        "aura_star_trail" => {
            // Orbiting starlight around silhouette even while stationary
            let rx = ((body_right - body_left) / 2 + 10) as f32;
            let ry = ((body_bottom - body_top) / 2 + 6) as f32;
            for i in 0..4 {
                let ang = t * 1.9 + i as f32 * std::f32::consts::FRAC_PI_2;
                let sx = (cx as f32 + ang.cos() * rx).round() as i32;
                let sy = (cy as f32 + ang.sin() * ry).round() as i32;
                let col = if i % 2 == 0 {
                    Rgba(0xfe, 0xf0, 0x8a, 255)
                } else {
                    Rgba(0xc0, 0x84, 0xfc, 255)
                };
                draw_tiny_star(stage, sx, sy, col.with_alpha(0.85 * alpha));
            }
        }
        "aura_camera_flash" => {
            // Subtle periodic paparazzi pops + dramatic bright multi-flash burst on screenshot!
            let burst = state.screenshot_flash.clamp(0.0, 1.0);
            let corners = [
                (body_left - 8, body_top + 2),
                (body_right + 8, body_top + 4),
                (body_left - 6, body_bottom - 10),
                (body_right + 6, body_bottom - 12),
                (cx, (body_top - 10).max(6)),
            ];
            for (i, &(fx, fy)) in corners.iter().enumerate() {
                let idle_pop = ((t * 2.4 + i as f32 * 1.9).sin() - 0.82).max(0.0) * 5.0;
                let strength = (idle_pop + burst).clamp(0.0, 1.0);
                if strength > 0.08 {
                    let c = Rgba(0xff, 0xff, 0xff, 255).with_alpha(strength * alpha);
                    draw_tiny_star(stage, fx, fy, c);
                    if burst > 0.3 {
                        let ring = Rgba(0xba, 0xe6, 0xfd, 255).with_alpha(burst * 0.7 * alpha);
                        stage.fill_rect(fx - 5, fy, 11, 1, ring);
                        stage.fill_rect(fx, fy - 5, 1, 11, ring);
                    }
                }
            }
        }
        "aura_garland" => {
            // Festive string of twinkling multicolored fairy lights draped around the silhouette rect
            let x0 = (body_left - 6).max(4);
            let x1 = (body_right + 6).min(STAGE_W as i32 - 5);
            let y0 = (body_top - 4).max(4);
            let y1 = (body_bottom + 2).min(STAGE_H as i32 - 5);
            let wire = Rgba(0x1e, 0x29, 0x3b, 255).with_alpha(0.85 * alpha);
            // Wire along top, left, right edges
            for x in x0..=x1 {
                stage.blend_px(x, y0, wire);
            }
            for y in y0..=y1 {
                stage.blend_px(x0, y, wire);
                stage.blend_px(x1, y, wire);
            }
            let bulbs = [
                Rgba(0xef, 0x44, 0x44, 255),
                Rgba(0xfb, 0xbf, 0x24, 255),
                Rgba(0x22, 0xd3, 0xee, 255),
                Rgba(0x4a, 0xde, 0x80, 255),
                Rgba(0xf4, 0x72, 0xb6, 255),
            ];
            let step = 12;
            let mut idx = 0usize;
            let wave = (t * 3.5) as usize;
            let mut draw_bulb = |bx: i32, by: i32, i: usize| {
                let bright = (i + wave).is_multiple_of(2);
                let base = bulbs[i % bulbs.len()];
                let a = if bright { 0.98 } else { 0.45 } * alpha;
                if bright {
                    stage.fill_rect(bx - 2, by - 2, 5, 5, base.with_alpha(0.28 * alpha));
                }
                stage.fill_rect(bx - 1, by - 1, 3, 3, base.with_alpha(a));
                if bright {
                    stage.blend_px(bx, by, Rgba(255, 255, 255, 255).with_alpha(0.9 * alpha));
                }
            };
            let mut x = x0 + 4;
            while x <= x1 - 4 {
                draw_bulb(x, y0 + 1, idx);
                idx += 1;
                x += step;
            }
            let mut y = y0 + step;
            while y <= y1 - 4 {
                draw_bulb(x0, y, idx);
                idx += 1;
                draw_bulb(x1, y, idx);
                idx += 1;
                y += step;
            }
        }
        _ => {}
    }
}

pub const WALL_SLIME_PAD_V: f32 = 8.0;
pub const WALL_SLIME_MAX_STRETCH_V: f32 = 16.0;

#[allow(clippy::too_many_arguments)]
fn draw_wall_slime_back(
    stage: &mut PixelStage,
    side: WallStickSide,
    pull: f32,
    body_left: i32,
    body_right: i32,
    body_top: i32,
    body_bottom: i32,
    vfx_time: f32,
) {
    let outline = Rgba(0x14, 0x53, 0x2d, 240);
    let shade = Rgba(0x16, 0xa3, 0x4a, 232);
    let main_col = Rgba(0x4a, 0xde, 0x80, 230);
    let hi_col = Rgba(0xbb, 0xf7, 0xd0, 245);

    let pull = pull.clamp(0.0, 1.0);
    let stretch = (pull * WALL_SLIME_MAX_STRETCH_V).round() as i32;
    let pad = WALL_SLIME_PAD_V.round() as i32;
    let drip_cycle = (vfx_time * 0.35).fract();
    let drip_drop = (drip_cycle * 11.0).round() as i32;

    match side {
        WallStickSide::Left | WallStickSide::Right => {
            let is_left = side == WallStickSide::Left;
            let dir = if is_left { 1 } else { -1 };
            let edge_x = if is_left { body_left } else { body_right };
            let wall_x = (edge_x - dir * (pad + stretch)).clamp(0, STAGE_W as i32 - 1);
            let y0 = (body_top - 4).max(2);
            let y1 = (body_bottom + 6).min(STAGE_H as i32 - 12);
            let h = (y1 - y0).max(18);

            // 1. Flat squished slime cushion flush against screen edge
            let pad_w = 5;
            let px0 = if is_left { wall_x } else { wall_x - pad_w + 1 };
            stage.fill_rect(px0, y0 - 1, pad_w + 1, h + 2, outline);
            stage.fill_rect(px0, y0, pad_w, h, shade);
            let inner_x = if is_left { wall_x + 1 } else { wall_x - pad_w + 2 };
            stage.fill_rect(inner_x, y0 + 2, (pad_w - 2).max(2), (h - 4).max(8), main_col);
            // Glossy vertical shine streak on wall pad
            let shine_x = if is_left { wall_x + 2 } else { wall_x - 3 };
            stage.fill_rect(shine_x, y0 + 5, 2, (h / 3).max(6), hi_col);

            // 2. Slow oozing gravity drip along the wall edge below the cushion
            let drip_y = (y1 + 1 + drip_drop).min(STAGE_H as i32 - 6);
            let drip_x = if is_left { wall_x } else { wall_x - 3 };
            // Thin trail connecting cushion to droplet
            if drip_drop > 1 {
                let trail_x = if is_left { wall_x + 1 } else { wall_x - 2 };
                stage.fill_rect(trail_x, y1, 2, drip_drop, shade);
            }
            stage.fill_rect(drip_x, drip_y - 1, 4, 6, outline);
            stage.fill_rect(drip_x + (if is_left { 0 } else { 1 }), drip_y, 3, 4, main_col);
            stage.fill_rect(drip_x + 1, drip_y + 1, 1, 2, hi_col);

            // 3. Elastic goo bridge / strands between screen edge and pet side
            let span_start = if is_left { wall_x + 3 } else { edge_x - 9 };
            let span_end = if is_left { edge_x + 9 } else { wall_x - 3 };
            let span = (span_end - span_start).max(1);
            let strand_fracs = [0.16f32, 0.38, 0.62, 0.84];
            let strand_base_r = [5.5f32, 7.0, 6.5, 5.0];
            for sx in span_start..=span_end {
                let u = ((sx - span_start) as f32 / span as f32).clamp(0.0, 1.0);
                // Pinch in middle as user pulls pet away from wall
                let neck = 1.0 - 4.0 * u * (1.0 - u) * (0.28 + pull * 0.56);
                for (&frac, &br) in strand_fracs.iter().zip(strand_base_r.iter()) {
                    let sy_c = y0 + (h as f32 * frac).round() as i32;
                    let half_r = (br * neck * (1.0 - pull * 0.25)).round().max(1.0) as i32;
                    let top = sy_c - half_r;
                    let sh = half_r * 2 + 1;
                    stage.blend_px(sx, top - 1, outline);
                    stage.blend_px(sx, top + sh, outline);
                    for yy in top..(top + sh) {
                        let col = if yy == top {
                            hi_col
                        } else if yy == top + sh - 1 {
                            shade
                        } else {
                            main_col
                        };
                        stage.blend_px(sx, yy, col);
                    }
                }
            }
        }
        WallStickSide::Top => {
            let edge_y = body_top;
            let wall_y = (edge_y - (pad + stretch)).clamp(0, STAGE_H as i32 - 1);
            let x0 = (body_left - 4).max(2);
            let x1 = (body_right + 4).min(STAGE_W as i32 - 4);
            let w = (x1 - x0).max(24);

            // 1. Flat horizontal slime cushion flush against top screen edge
            let pad_h = 5;
            stage.fill_rect(x0 - 1, wall_y, w + 2, pad_h + 1, outline);
            stage.fill_rect(x0, wall_y, w, pad_h, shade);
            stage.fill_rect(x0 + 2, wall_y + 1, (w - 4).max(12), (pad_h - 2).max(2), main_col);
            stage.fill_rect(x0 + 6, wall_y + 2, (w / 3).max(8), 2, hi_col);

            // 2. Two slow hanging slime droplets on the sides of the ceiling splat
            let drop2 = (((vfx_time * 0.35 + 0.5).fract()) * 9.0).round() as i32;
            for (dx, dd) in [(x0 + 3, drip_drop.min(9)), (x1 - 7, drop2)] {
                let dy = (wall_y + pad_h + dd).min(STAGE_H as i32 - 6);
                if dd > 1 {
                    stage.fill_rect(dx + 1, wall_y + pad_h, 2, dd, shade);
                }
                stage.fill_rect(dx - 1, dy, 6, 4, outline);
                stage.fill_rect(dx, dy, 4, 3, main_col);
                stage.fill_rect(dx + 1, dy + 1, 2, 1, hi_col);
            }

            // 3. Vertical elastic goo strands between ceiling and top of pet head
            let span_start = wall_y + 3;
            let span_end = (edge_y + 3).max(span_start + 1);
            let span = (span_end - span_start).max(1);
            let strand_fracs = [0.18f32, 0.40, 0.62, 0.84];
            let strand_base_r = [5.5f32, 7.0, 6.5, 5.0];
            for sy in span_start..=span_end {
                let u = ((sy - span_start) as f32 / span as f32).clamp(0.0, 1.0);
                let neck = 1.0 - 4.0 * u * (1.0 - u) * (0.28 + pull * 0.56);
                for (&frac, &br) in strand_fracs.iter().zip(strand_base_r.iter()) {
                    let sx_c = x0 + (w as f32 * frac).round() as i32;
                    let half_r = (br * neck * (1.0 - pull * 0.25)).round().max(1.0) as i32;
                    let left = sx_c - half_r;
                    let sw = half_r * 2 + 1;
                    stage.blend_px(left - 1, sy, outline);
                    stage.blend_px(left + sw, sy, outline);
                    for xx in left..(left + sw) {
                        let col = if xx == left {
                            hi_col
                        } else if xx == left + sw - 1 {
                            shade
                        } else {
                            main_col
                        };
                        stage.blend_px(xx, sy, col);
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_wall_slime_front(
    stage: &mut PixelStage,
    side: WallStickSide,
    _pull: f32,
    body_left: i32,
    body_right: i32,
    body_top: i32,
    body_bottom: i32,
    vfx_time: f32,
) {
    let outline = Rgba(0x14, 0x53, 0x2d, 235);
    let main_col = Rgba(0x4a, 0xde, 0x80, 222);
    let hi_col = Rgba(0xd9, 0xf9, 0x9d, 248);

    let bob_drip = ((vfx_time * 1.6).sin() * 1.2).round() as i32;

    // Clinging wet slime splatters overlapping the stuck edge of the pet's body
    let draw_blob = |stage: &mut PixelStage, bx: i32, by: i32, bw: i32, bh: i32| {
        stage.fill_rect(bx - 1, by, bw + 2, bh, outline);
        stage.fill_rect(bx, by - 1, bw, bh + 2, outline);
        stage.fill_rect(bx, by, bw, bh, main_col);
        if bw >= 4 && bh >= 4 {
            stage.fill_rect(bx + 1, by + 1, 2, 2, hi_col);
        }
    };

    match side {
        WallStickSide::Left | WallStickSide::Right => {
            let is_left = side == WallStickSide::Left;
            let edge_x = if is_left { body_left } else { body_right };
            let h = (body_bottom - body_top).max(24);
            let blobs = [
                (0.14f32, 6, 8),
                (0.42f32, 8, 10),
                (0.72f32, 7, 9),
            ];
            for (frac, bw, bh) in blobs {
                let by = body_top + (h as f32 * frac).round() as i32;
                let bx = if is_left { edge_x + 2 } else { edge_x - bw - 1 };
                draw_blob(stage, bx, by, bw, bh);
            }
            // Small hanging drip on the bottom edge of the stuck side
            let dx = if is_left { edge_x + 4 } else { edge_x - 8 };
            let dy = body_bottom - 3 + bob_drip.max(0);
            draw_blob(stage, dx, dy, 4, 6);
        }
        WallStickSide::Top => {
            let w = (body_right - body_left).max(24);
            let blobs = [
                (0.16f32, 9, 6),
                (0.48f32, 11, 7),
                (0.78f32, 8, 6),
            ];
            for (frac, bw, bh) in blobs {
                let bx = body_left + (w as f32 * frac).round() as i32 - bw / 2;
                let by = body_top - 1;
                draw_blob(stage, bx, by, bw, bh);
            }
            // Hanging drop near top corner of forehead
            let dx = body_left + (w as f32 * 0.34).round() as i32;
            let dy = body_top + 4 + bob_drip.max(0);
            draw_blob(stage, dx, dy, 4, 6);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skins::{builtin_ids, load_single_skin};

    fn audit_skins() -> Vec<(String, CompiledSkin)> {
        builtin_ids()
            .map(|id| (id.to_owned(), CompiledSkin::compile(load_single_skin(id))))
            .collect()
    }

    #[test]
    fn six_legacy_items_fit_all_10_skins_within_stage() {
        let skins = audit_skins();
        let items = ["crown", "night_cap", "halo", "top_hat", "gold_headphones", "deal_glasses"];
        let mut stage = PixelStage::new();
        for (sid, comp) in &skins {
            for &item in &items {
                let mut st = RenderState::default();
                st.equipped = EquippedSlots::single_item(item);
                st.bob_y = -4.0; // worst-case upward bob for tall pets + tall hats
                render_skin(&mut stage, comp, &st);
                let non_empty = stage.pixels.iter().any(|p| p.3 > 0);
                assert!(non_empty, "blank render for {sid} + {item}");
            }
            // Also verify tall hat clamp: no top-row clipping panic & attach points within stage
            assert!((STAGE_CY + comp.attach_head[1]) >= 0);
            assert!((STAGE_CX + comp.attach_hand_right[0]) < STAGE_W as i32);
            assert!((STAGE_CX + comp.attach_hand_left[0]) >= 0);
        }

        // Optional visual sheet export when PIXEL_PAL_SPRITE_AUDIT_DIR is set
        if let Ok(dir) = std::env::var("PIXEL_PAL_SPRITE_AUDIT_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let cols = items.len();
            let rows = skins.len();
            let sheet_w = cols * STAGE_W;
            let sheet_h = rows * STAGE_H;
            let mut rgba = vec![0u8; sheet_w * sheet_h * 4];
            // Dark slate background for easy visual inspection
            for px in rgba.as_chunks_mut::<4>().0 {
                px[0] = 24; px[1] = 32; px[2] = 46; px[3] = 255;
            }
            for (r, (_sid, comp)) in skins.iter().enumerate() {
                for (c, &item) in items.iter().enumerate() {
                    let mut st = RenderState::default();
                    st.equipped = EquippedSlots::single_item(item);
                    render_skin(&mut stage, comp, &st);
                    for y in 0..STAGE_H {
                        for x in 0..STAGE_W {
                            let p = stage.pixels[y * STAGE_W + x];
                            if p.3 == 0 {
                                continue;
                            }
                            let di = ((r * STAGE_H + y) * sheet_w + (c * STAGE_W + x)) * 4;
                            let a = p.3 as u32;
                            let inv = 255 - a;
                            rgba[di] = ((p.0 as u32 * a + rgba[di] as u32 * inv) / 255) as u8;
                            rgba[di + 1] = ((p.1 as u32 * a + rgba[di + 1] as u32 * inv) / 255) as u8;
                            rgba[di + 2] = ((p.2 as u32 * a + rgba[di + 2] as u32 * inv) / 255) as u8;
                            rgba[di + 3] = 255;
                        }
                    }
                }
            }
            let out_path = std::path::Path::new(&dir).join("stage2_legacy6_on_10skins.png");
            let file = std::fs::File::create(&out_path).unwrap();
            let mut enc = png::Encoder::new(file, sheet_w as u32, sheet_h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
    }

    #[test]
    fn all_49_item_sprites_compile_and_render_on_all_10_skins() {
        let skins = audit_skins();
        let non_aura: Vec<_> = achievements::ITEMS
            .iter()
            .filter(|it| it.slot != EquipSlot::Aura)
            .collect();
        assert_eq!(non_aura.len(), 49);

        let mut stage = PixelStage::new();
        for (sid, comp) in &skins {
            // Render bare baseline to verify every item actually changes pixels!
            let mut base_stage = PixelStage::new();
            render_skin(&mut base_stage, comp, &RenderState::default());

            for it in &non_aura {
                if let Some(sk) = it.sprite_key {
                    assert!(
                        comp.get_prop(sk).is_some(),
                        "missing compiled sprite {sk} for item {}",
                        it.id
                    );
                }
                let mut st = RenderState::default();
                st.equipped = EquippedSlots::single_item(it.id);
                render_skin(&mut stage, comp, &st);
                let diff = stage
                    .pixels
                    .iter()
                    .zip(base_stage.pixels.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(
                    diff > 10,
                    "item {} made almost no visible difference ({diff} px) on skin {sid}",
                    it.id
                );
            }
        }

        // Export 4 visual audit contact sheets by slot when PIXEL_PAL_SPRITE_AUDIT_DIR is set
        if let Ok(dir) = std::env::var("PIXEL_PAL_SPRITE_AUDIT_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let export_sheet = |fname: &str, items: &[&str], show_skins: &[(String, CompiledSkin)]| {
                let cols = items.len();
                let rows = show_skins.len();
                let sw = cols * STAGE_W;
                let sh = rows * STAGE_H;
                let mut rgba = vec![0u8; sw * sh * 4];
                for px in rgba.as_chunks_mut::<4>().0 {
                    px[0] = 24; px[1] = 32; px[2] = 46; px[3] = 255;
                }
                let mut stg = PixelStage::new();
                for (r, (_, comp)) in show_skins.iter().enumerate() {
                    for (c, &id) in items.iter().enumerate() {
                        let mut st = RenderState::default();
                        st.equipped = EquippedSlots::single_item(id);
                        render_skin(&mut stg, comp, &st);
                        for y in 0..STAGE_H {
                            for x in 0..STAGE_W {
                                let p = stg.pixels[y * STAGE_W + x];
                                if p.3 == 0 { continue; }
                                let di = ((r * STAGE_H + y) * sw + (c * STAGE_W + x)) * 4;
                                let a = p.3 as u32;
                                let inv = 255 - a;
                                rgba[di] = ((p.0 as u32 * a + rgba[di] as u32 * inv) / 255) as u8;
                                rgba[di + 1] = ((p.1 as u32 * a + rgba[di + 1] as u32 * inv) / 255) as u8;
                                rgba[di + 2] = ((p.2 as u32 * a + rgba[di + 2] as u32 * inv) / 255) as u8;
                                rgba[di + 3] = 255;
                            }
                        }
                    }
                }
                let out_path = std::path::Path::new(&dir).join(fname);
                let file = std::fs::File::create(&out_path).unwrap();
                let mut enc = png::Encoder::new(file, sw as u32, sh as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(&rgba).unwrap();
            };

            let head_eyes: Vec<&str> = achievements::ITEMS
                .iter()
                .filter(|i| matches!(i.slot, EquipSlot::Head | EquipSlot::Eyes))
                .filter(|i| !matches!(i.id, "crown" | "night_cap" | "halo" | "top_hat" | "gold_headphones" | "deal_glasses"))
                .map(|i| i.id)
                .collect();
            let hand: Vec<&str> = achievements::ITEMS.iter().filter(|i| i.slot == EquipSlot::Hand).map(|i| i.id).collect();
            let back: Vec<&str> = achievements::ITEMS.iter().filter(|i| i.slot == EquipSlot::Back).map(|i| i.id).collect();

            export_sheet("stage4_head_eyes.png", &head_eyes, &skins);
            export_sheet("stage4_hand.png", &hand, &skins);
            export_sheet("stage4_back.png", &back, &skins);
        }
    }

    #[test]
    fn all_11_auras_render_freeze_in_sleep_and_stay_lightweight() {
        let clawd = CompiledSkin::compile(crate::skins::load_single_skin("clawd"));
        let auras: Vec<&str> = achievements::ITEMS
            .iter()
            .filter(|i| i.slot == EquipSlot::Aura)
            .map(|i| i.id)
            .collect();
        assert_eq!(auras.len(), 11);

        let mut base = PixelStage::new();
        let mut st_base = RenderState::default();
        st_base.vfx_time = 1.25;
        render_skin(&mut base, &clawd, &st_base);

        let mut stage = PixelStage::new();
        for &aura in &auras {
            let mut st = RenderState::default();
            st.equipped.aura = Some(aura.to_string());
            st.vfx_time = 1.25;
            st.activity = "vibecoding".to_string();
            st.is_watching_task = true;
            st.typing_intensity = 0.8;
            st.audio_bands = [0.4, 0.7, 0.5, 0.6, 0.3];
            st.clean_flash = 0.8;
            st.screenshot_flash = 0.9;
            st.fly_vel = Some([0.8, -0.4]);
            st.moon_phase = 0.35;
            render_skin(&mut stage, &clawd, &st);
            let diff = stage.pixels.iter().zip(base.pixels.iter()).filter(|(a, b)| a != b).count();
            assert!(diff > 15, "aura {aura} should visibly render (diff={diff})");

            // Frozen check: sleeping / DND produces identical frames at different vfx_time
            let mut f1 = PixelStage::new();
            let mut f2 = PixelStage::new();
            let mut sf = RenderState::default();
            sf.equipped.aura = Some(aura.to_string());
            sf.aura_frozen = true;
            sf.vfx_time = 1.0;
            render_skin(&mut f1, &clawd, &sf);
            sf.vfx_time = 9.7;
            render_skin(&mut f2, &clawd, &sf);
            assert_eq!(f1.pixels, f2.pixels, "aura {aura} must freeze when sleeping/DND");
        }

        // Performance check: 150 frames without aura vs with heaviest aura stays well within budget
        let n = 150;
        let t0 = std::time::Instant::now();
        for i in 0..n {
            let mut st = RenderState::default();
            st.vfx_time = i as f32 * 0.05;
            render_skin(&mut stage, &clawd, &st);
        }
        let base_ms = t0.elapsed().as_secs_f64() * 1000.0;

        for &aura in &auras {
            let ta = std::time::Instant::now();
            for i in 0..n {
                let mut st = RenderState::default();
                st.equipped.aura = Some(aura.to_string());
                st.vfx_time = i as f32 * 0.05;
                st.typing_intensity = 0.7;
                st.audio_bands = [0.5; 5];
                render_skin(&mut stage, &clawd, &st);
            }
            let aura_ms = ta.elapsed().as_secs_f64() * 1000.0;
            // Even in unoptimized debug builds (and contended CI runners), aura overhead must stay bounded.
            let base_per_frame_ms = base_ms / n as f64;
            let per_frame_ms = aura_ms / n as f64;
            let budget_ms = (base_per_frame_ms * 6.0 + 10.0).max(20.0);
            assert!(
                per_frame_ms < budget_ms,
                "aura {aura} too slow in debug: {per_frame_ms:.2}ms/frame (base {base_per_frame_ms:.2}ms/frame, budget {budget_ms:.2}ms/frame)"
            );
        }

        // Export visual audit sheet of all 11 auras on 3 diverse skins (Clawd, Clippy, Friendly Ghost)
        if let Ok(dir) = std::env::var("PIXEL_PAL_SPRITE_AUDIT_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let demo_skins = [
                CompiledSkin::compile(crate::skins::load_single_skin("clawd")),
                CompiledSkin::compile(crate::skins::load_single_skin("clippy")),
                CompiledSkin::compile(crate::skins::load_single_skin("friendly-ghost")),
            ];
            let cols = auras.len();
            let rows = demo_skins.len();
            let sw = cols * STAGE_W;
            let sh = rows * STAGE_H;
            let mut rgba = vec![0u8; sw * sh * 4];
            for px in rgba.as_chunks_mut::<4>().0 {
                px[0] = 20; px[1] = 27; px[2] = 40; px[3] = 255;
            }
            for (r, comp) in demo_skins.iter().enumerate() {
                for (c, &aura) in auras.iter().enumerate() {
                    let mut st = RenderState::default();
                    st.equipped.aura = Some(aura.to_string());
                    st.vfx_time = 1.4;
                    st.is_anniversary = r == 1;
                    st.is_watching_task = true;
                    st.typing_intensity = 0.85;
                    st.audio_bands = [0.4, 0.7, 0.5, 0.6, 0.3];
                    st.clean_flash = 0.6;
                    st.screenshot_flash = 0.85;
                    st.moon_phase = 0.35;
                    render_skin(&mut stage, comp, &st);
                    for y in 0..STAGE_H {
                        for x in 0..STAGE_W {
                            let p = stage.pixels[y * STAGE_W + x];
                            if p.3 == 0 { continue; }
                            let di = ((r * STAGE_H + y) * sw + (c * STAGE_W + x)) * 4;
                            let a = p.3 as u32;
                            let inv = 255 - a;
                            rgba[di] = ((p.0 as u32 * a + rgba[di] as u32 * inv) / 255) as u8;
                            rgba[di + 1] = ((p.1 as u32 * a + rgba[di + 1] as u32 * inv) / 255) as u8;
                            rgba[di + 2] = ((p.2 as u32 * a + rgba[di + 2] as u32 * inv) / 255) as u8;
                            rgba[di + 3] = 255;
                        }
                    }
                }
            }
            let out_path = std::path::Path::new(&dir).join("stage5_all_11_auras.png");
            let file = std::fs::File::create(&out_path).unwrap();
            let mut enc = png::Encoder::new(file, sw as u32, sh as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
    }

    #[test]
    fn compact_skin_shares_mirrored_sprites_and_to_rgba_scaled_uses_stage_dims() {
        let clawd = CompiledSkin::compile(crate::skins::load_single_skin("clawd"));
        let eye_l = clawd.sprites.get("eyeL").expect("eyeL");
        let eye_r = clawd.sprites.get("eyeR").expect("eyeR");
        assert!(Arc::ptr_eq(&eye_l.frames, &eye_r.frames), "mirrored eyeR must share frames Arc");
        assert!(Arc::ptr_eq(&eye_l.palette, &eye_r.palette), "mirrored eyeR must share palette Arc");
        assert_ne!(eye_l.mirrored, eye_r.mirrored);

        // Non-default stage dimensions must not panic or read out of bounds in to_rgba_scaled
        let mut custom = PixelStage::with_size(64, 48);
        custom.fill_rect(10, 10, 20, 20, Rgba(255, 80, 40, 255));
        let scaled = custom.to_rgba_scaled(128, 96);
        assert_eq!(scaled.len(), 128 * 96 * 4);
        assert!(scaled.as_chunks::<4>().0.iter().any(|px| px[0] == 255 && px[3] == 255));
    }

    #[test]
    fn left_and_right_activity_props_render_on_opposite_sides() {
        let clawd = CompiledSkin::compile(crate::skins::load_single_skin("clawd"));
        let mut base = PixelStage::new();
        render_skin(&mut base, &clawd, &RenderState::default());

        let mut coding = PixelStage::new();
        let mut st_code = RenderState::default();
        st_code.activity = "coding".to_string();
        st_code.prefer_left = false;
        render_skin(&mut coding, &clawd, &st_code);

        let mut watching = PixelStage::new();
        let mut st_watch = RenderState::default();
        st_watch.activity = "watching".to_string();
        st_watch.prefer_left = false;
        render_skin(&mut watching, &clawd, &st_watch);

        // Compute average X of pixels outside the body silhouette (the side prop: coffee vs popcorn)
        let body_l = STAGE_CX + clawd.rel_left;
        let body_r = STAGE_CX + clawd.rel_right;
        let side_avg_x = |stg: &PixelStage| -> f32 {
            let (mut sum_x, mut cnt) = (0i64, 0i64);
            for y in 0..STAGE_H as i32 {
                for x in 0..STAGE_W as i32 {
                    if x >= body_l && x <= body_r {
                        continue;
                    }
                    let idx = y as usize * STAGE_W + x as usize;
                    if stg.pixels[idx] != base.pixels[idx] && stg.pixels[idx].3 > 0 {
                        sum_x += x as i64;
                        cnt += 1;
                    }
                }
            }
            assert!(cnt > 10, "expected side prop pixels");
            sum_x as f32 / cnt as f32
        };
        let coffee_x = side_avg_x(&coding);
        let popcorn_x = side_avg_x(&watching);
        assert!(
            coffee_x < STAGE_CX as f32 && popcorn_x > STAGE_CX as f32,
            "coding coffee ({coffee_x}) and watching popcorn ({popcorn_x}) must sit on opposite sides"
        );
    }

    #[test]
    fn somersault_flips_entire_character_and_vanish_fades_eyewear() {
        let clawd = CompiledSkin::compile(crate::skins::load_single_skin("clawd"));
        let mut normal = PixelStage::new();
        let mut st = RenderState::default();
        st.activity = "coding".to_string();
        st.show_headphones = true;
        render_skin(&mut normal, &clawd, &st);

        let mut flipped = PixelStage::new();
        st.trick_flip_progress = 0.5;
        render_skin(&mut flipped, &clawd, &st);
        assert_ne!(normal.pixels, flipped.pixels, "somersault at p=0.5 must visibly invert character");

        let mut vanished = PixelStage::new();
        st.trick_flip_progress = 0.0;
        st.trick_alpha = 0.08;
        render_skin(&mut vanished, &clawd, &st);
        let max_alpha = vanished.pixels.iter().map(|p| p.3).max().unwrap_or(0);
        // Only ground shadow (alpha <= 56) or faded pet/eyewear/headphones (<= ~35) may remain
        assert!(
            max_alpha < 80,
            "vanish trick must fade eyewear, headphones & props too (got max_alpha={max_alpha})"
        );
    }

    #[test]
    fn empty_face_base_frame_returns_err_without_panicking() {
        let bad_json = r##"{
            "id": "corrupt-empty",
            "name": "Corrupt Empty",
            "colors": { "body": "#7dd3fc" },
            "sprites": {
                "faceBase": {
                    "keys": { "b": "body" },
                    "frames": { "base": [] }
                }
            }
        }"##;
        let skin: SkinJson = serde_json::from_str(bad_json).expect("JSON syntax parses");
        let res = CompiledSkin::try_compile(Arc::new(skin.clone()));
        assert!(res.is_err(), "try_compile must reject empty base frame without panicking");

        // Non-strict compile must also never panic on corrupt empty frames.
        let _compiled = CompiledSkin::compile(Arc::new(skin));

        // validate_skin_json must also reject empty base frame cleanly.
        let val = crate::skins::validate_skin_json(bad_json);
        assert!(!val.valid, "validate_skin_json must reject empty base frame");
    }

    #[test]
    fn in_place_vertical_flip_matches_out_of_place_reference() {
        let w = 16usize;
        let h = 24usize;
        let mut src = vec![Rgba::TRANSPARENT; w * h];
        for y in 0..h {
            for x in 0..w {
                src[y * w + x] = Rgba(x as u8 * 10, y as u8 * 10, 128, 255);
            }
        }
        for cy in [-5, 0, 7, 12, 18, 23, 30] {
            let mut expected = vec![Rgba::TRANSPARENT; w * h];
            for y in 0..h as i32 {
                let dy = 2 * cy - y;
                if (0..h as i32).contains(&dy) {
                    let s = y as usize * w;
                    let d = dy as usize * w;
                    expected[d..d + w].copy_from_slice(&src[s..s + w]);
                }
            }
            let mut actual = src.clone();
            flip_rows_vertical_in_place(&mut actual, w, h, cy);
            assert_eq!(actual, expected, "in-place flip mismatch for cy={cy}");
        }
    }

    #[test]
    fn extreme_anchor_and_attach_coords_do_not_overflow_or_panic() {
        let malicious_json = r##"{
            "id": "extreme-coords",
            "name": "Extreme Coords",
            "colors": { "body": "#7dd3fc" },
            "attach": { "hand": [-2147483648, 0], "head": [-2147483648, 2147483647], "back": [2147483647, -2147483648] },
            "sprites": {
                "faceBase": {
                    "keys": { "b": "body" },
                    "anchor": [-2147483648, 0],
                    "frames": { "base": ["bbbb", "bbbb"] }
                },
                "faceMirror": {
                    "mirror": "faceBase"
                }
            }
        }"##;

        let val = crate::skins::validate_skin_json(malicious_json);
        assert!(!val.valid, "out-of-range anchor and attach must fail validation");
        assert!(
            val.errors.iter().any(|e| e.contains("anchor")),
            "validation must report anchor range error: {:?}",
            val.errors
        );

        let parsed = crate::skins::parse_skin_for_preview(malicious_json, None)
            .expect("raw preview JSON parses");
        let compiled = CompiledSkin::try_compile(Arc::new(parsed))
            .expect("try_compile must clamp extreme anchor/attach without panicking");
        let fb = compiled.sprites.get("faceBase").expect("faceBase");
        assert_eq!(fb.anchor, [-512, 0]);
        assert_eq!(compiled.attach_hand_left, [-90, 0]);
        assert_eq!(compiled.attach_hand_right, [90, 0]);
        assert_eq!(compiled.attach_head, [-90, 90]);
        assert_eq!(compiled.attach_back, [90, -90]);

        let mut stage = PixelStage::new();
        let anim = crate::motion::Animation::default();
        let frame = fb.frame("base").unwrap();
        anim.draw_body(&mut stage, fb, frame, STAGE_CX, STAGE_CY, 1.0, 1.0);
        render_skin(&mut stage, &compiled, &RenderState::default());
    }
}
