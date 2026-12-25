use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use crate::activity_sprites::ACTIVITY_PROP_COLORS;
use crate::storage;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpriteDef {
    #[serde(default)]
    pub keys: Option<HashMap<String, String>>,
    #[serde(default)]
    pub anchor: Option<[i32; 2]>,
    #[serde(default)]
    pub frames: Option<HashMap<String, Vec<String>>>,
    #[serde(default)]
    pub mirror: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EyeFrameSpec {
    #[serde(default)]
    pub pupil: Option<String>,
    #[serde(default)]
    pub box_: Option<[i32; 4]>,
    #[serde(default)]
    pub shift: Option<[i32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EyeFrameSpecRaw {
    #[serde(default)]
    pub pupil: Option<String>,
    #[serde(rename = "box", default)]
    pub box_rect: Option<[i32; 4]>,
    #[serde(default)]
    pub shift: Option<[i32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct EyeSpritesRef {
    #[serde(rename = "eyeL", default)]
    pub eye_l: Option<String>,
    #[serde(rename = "eyeR", default)]
    pub eye_r: Option<String>,
    #[serde(rename = "pupilL", default)]
    pub pupil_l: Option<String>,
    #[serde(rename = "pupilR", default)]
    pub pupil_r: Option<String>,
    #[serde(rename = "frontL", default)]
    pub front_l: Option<String>,
    #[serde(rename = "frontR", default)]
    pub front_r: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct EyesConfig {
    #[serde(default)]
    pub sprites: Option<EyeSpritesRef>,
    #[serde(default)]
    pub shift: Option<[f32; 2]>,
    #[serde(default)]
    pub converge: Option<f32>,
    #[serde(default)]
    pub pupils: Option<Vec<String>>,
    #[serde(rename = "pupilDefault", default)]
    pub pupil_default: Option<String>,
    #[serde(default)]
    pub frames: Option<HashMap<String, EyeFrameSpecRaw>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct SkinLayout {
    #[serde(rename = "eyeOffset", default)]
    pub eye_offset: Option<[i32; 2]>,
    #[serde(rename = "mouthOffset", default)]
    pub mouth_offset: Option<[i32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkinAttach {
    #[serde(default)]
    pub head: Option<[i32; 2]>,
    #[serde(default)]
    pub neck: Option<[i32; 2]>,
    #[serde(default)]
    pub hand: Option<[i32; 2]>,
    #[serde(default)]
    pub back: Option<[i32; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkinJson {
    #[serde(default)]
    pub motion: Option<crate::motion::Profile>,
    #[serde(default)]
    pub format: Option<String>,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub colors: HashMap<String, String>,
    #[serde(default)]
    pub sprites: HashMap<String, SpriteDef>,
    #[serde(default)]
    pub eyes: Option<EyesConfig>,
    #[serde(default)]
    pub mouth: Option<String>,
    #[serde(rename = "faceBase", default)]
    pub face_base: Option<String>,
    #[serde(default)]
    pub headphones: Option<String>,
    #[serde(default)]
    pub accessory: Option<String>,
    #[serde(default)]
    pub layout: Option<SkinLayout>,
    #[serde(default)]
    pub attach: Option<SkinAttach>,
}

#[derive(Clone, Debug)]
pub struct SkinMeta {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub accent: Option<String>,
    pub colors: HashMap<String, String>,
    pub eyes: Option<EyesConfig>,
    pub mouth: Option<String>,
    pub face_base: Option<String>,
    pub headphones: Option<String>,
    pub accessory: Option<String>,
    pub layout: Option<SkinLayout>,
    pub attach: Option<SkinAttach>,
}

impl SkinMeta {
    pub fn from_skin(skin: &SkinJson) -> Self {
        Self {
            id: skin.id.clone(),
            name: skin.name.clone(),
            author: skin.author.clone(),
            accent: skin.accent.clone(),
            colors: skin.colors.clone(),
            eyes: skin.eyes.clone(),
            mouth: skin.mouth.clone(),
            face_base: skin.face_base.clone(),
            headphones: skin.headphones.clone(),
            accessory: skin.accessory.clone(),
            layout: skin.layout.clone(),
            attach: skin.attach.clone(),
        }
    }
}

#[derive(Clone)]
pub struct SkinRecord {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub builtin: bool,
    pub raw_json: Cow<'static, str>,
}

#[derive(Deserialize)]
struct SkinHeader {
    id: String,
    name: String,
    #[serde(default)]
    author: Option<String>,
}

pub struct ValidationResult {
    pub valid: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub skin: Option<SkinJson>,
    pub cleaned_json: String,
}

const BUILTIN_SKIN_SOURCES: &[(&str, &str)] = &[
    ("clawd", include_str!("../skins/clawd.json")),
    ("robo-cube", include_str!("../skins/robo-cube.json")),
    ("clippy", include_str!("../skins/clippy.json")),
    ("cyber-octopus", include_str!("../skins/cyber-octopus.json")),
    ("friendly-ghost", include_str!("../skins/friendly-ghost.json")),
    ("pal-capybara", include_str!("../skins/pal-capybara.json")),
    ("pal-floppy", include_str!("../skins/pal-floppy.json")),
    ("pal-owl", include_str!("../skins/pal-owl.json")),
    ("pal-slime", include_str!("../skins/pal-slime.json")),
    ("pal-toaster", include_str!("../skins/pal-toaster.json")),
];

#[cfg(test)]
pub(crate) fn builtin_ids() -> impl ExactSizeIterator<Item = &'static str> {
    BUILTIN_SKIN_SOURCES.iter().map(|&(id, _)| id)
}

pub fn is_builtin_skin(id: &str) -> bool {
    BUILTIN_SKIN_SOURCES.iter().any(|&(bid, _)| bid == id)
}

pub fn load_single_skin(id: &str) -> Arc<SkinJson> {
    // Check built-in first
    for &(bid, src) in BUILTIN_SKIN_SOURCES {
        if bid == id {
            if let Ok(skin) = serde_json::from_str::<SkinJson>(src) {
                return Arc::new(skin);
            }
        }
    }
    // Check custom skin file directly
    if let Ok(customs) = storage::list_custom_skins() {
        for entry in customs {
            if entry.id == id {
                let res = validate_skin_json(&entry.raw_json);
                if res.valid {
                    if let Some(mut skin) = res.skin {
                        skin.id = entry.id;
                        return Arc::new(skin);
                    }
                }
            }
        }
    }
    // Fallback to clawd
    let clawd = serde_json::from_str::<SkinJson>(BUILTIN_SKIN_SOURCES[0].1)
        .expect("built-in clawd.json must parse");
    Arc::new(clawd)
}

/// Parses a full `SkinJson` on demand (e.g. for compiling a single thumbnail or Studio preview)
/// so `SkinRecord` never keeps massive sprite/motion ASTs resident in RAM.
pub fn parse_skin_for_preview(raw_json: &str, id_override: Option<&str>) -> Option<SkinJson> {
    let mut skin = serde_json::from_str::<SkinJson>(raw_json).ok()?;
    if let Some(id) = id_override {
        skin.id = id.to_string();
    }
    Some(skin)
}

pub fn load_all_skins() -> Vec<SkinRecord> {
    let mut out = Vec::new();
    for &(_bid, src) in BUILTIN_SKIN_SOURCES {
        if let Ok(hdr) = serde_json::from_str::<SkinHeader>(src) {
            out.push(SkinRecord {
                id: hdr.id,
                name: hdr.name,
                author: hdr.author,
                builtin: true,
                raw_json: Cow::Borrowed(src),
            });
        }
    }
    if let Ok(customs) = storage::list_custom_skins() {
        for entry in customs {
            if let Ok(hdr) = serde_json::from_str::<SkinHeader>(&entry.raw_json) {
                out.push(SkinRecord {
                    id: entry.id,
                    name: hdr.name,
                    author: hdr.author,
                    builtin: false,
                    raw_json: Cow::Owned(entry.raw_json),
                });
            }
        }
    }
    out
}

fn is_valid_hex6(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn validate_skin_json(raw_text: &str) -> ValidationResult {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let mut cleaned = raw_text.trim().to_string();
    if cleaned.starts_with("```") {
        if let Some(first_nl) = cleaned.find('\n') {
            let after_open = &cleaned[first_nl + 1..];
            if let Some(close_idx) = after_open.rfind("```") {
                cleaned = after_open[..close_idx].trim().to_string();
            }
        }
    }

    let parsed: serde_json::Value = match serde_json::from_str(&cleaned) {
        Ok(v) => v,
        Err(err) => {
            return ValidationResult {
                valid: false,
                errors: vec![format!("Ошибка JSON синтаксиса: {err}")],
                warnings,
                skin: None,
                cleaned_json: cleaned,
            };
        }
    };

    let Some(obj) = parsed.as_object() else {
        return ValidationResult {
            valid: false,
            errors: vec!["Корень файла должен быть JSON-объектом { ... }.".to_string()],
            warnings,
            skin: None,
            cleaned_json: cleaned,
        };
    };

    let mut patched_val = parsed.clone();
    let name_opt = obj.get("name").and_then(|v| v.as_str());
    if name_opt.map(|s| s.trim().is_empty()).unwrap_or(true) {
        errors.push("Отсутствует строковое поле \"name\" (название персонажа).".to_string());
    }

    let id_missing = obj
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().is_empty())
        .unwrap_or(true);
    if id_missing {
        if let Some(name) = name_opt {
            let gen_id: String = name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            let gen_id = if gen_id.is_empty() {
                "custom-skin".to_string()
            } else {
                gen_id
            };
            if let Some(m) = patched_val.as_object_mut() {
                m.insert("id".to_string(), serde_json::Value::String(gen_id.clone()));
            }
            warnings.push(format!(
                "Поле \"id\" не указано — автоматически задано \"{gen_id}\"."
            ));
        } else {
            errors.push("Отсутствует поле \"id\".".to_string());
        }
    }

    let mut palette: HashMap<String, String> = HashMap::new();
    for &(k, v) in ACTIVITY_PROP_COLORS {
        palette.insert(k.to_string(), v.to_string());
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
        palette.insert(k.to_string(), v.to_string());
    }

    if let Some(acc_val) = obj.get("accent") {
        if !acc_val.is_null() {
            match acc_val.as_str() {
                Some(s) if s.trim().is_empty() || is_valid_hex6(s.trim()) => {}
                _ => {
                    errors.push(format!(
                        "Поле \"accent\": значение \"{acc_val}\" должно быть в формате #RRGGBB."
                    ));
                }
            }
        }
    }

    match obj.get("colors").and_then(|v| v.as_object()) {
        None => errors.push("Отсутствует объект \"colors\" с цветами в формате #RRGGBB.".to_string()),
        Some(colors) => {
            for (k, v) in colors {
                match v.as_str() {
                    Some(hex) if is_valid_hex6(hex) => {
                        palette.insert(k.clone(), hex.to_string());
                    }
                    _ => {
                        errors.push(format!(
                            "Цвет \"{k}\": значение \"{v}\" должно быть в формате #RRGGBB."
                        ));
                    }
                }
            }
        }
    }

    match obj.get("sprites").and_then(|v| v.as_object()) {
        None => errors.push("Отсутствует объект \"sprites\".".to_string()),
        Some(sprites) => {
            let face_base_name = obj
                .get("faceBase")
                .and_then(|v| v.as_str())
                .unwrap_or("faceBase");
            if !sprites.contains_key(face_base_name) {
                errors.push(format!(
                    "Не найден основной спрайт тела \"{face_base_name}\" в \"sprites\"."
                ));
            }
            for (sp_name, sp_val) in sprites {
                let Some(sp_obj) = sp_val.as_object() else {
                    errors.push(format!("Спрайт \"{sp_name}\" должен быть объектом."));
                    continue;
                };
                if let Some(anchor_val) = sp_obj.get("anchor") {
                    if !anchor_val.is_null() {
                        let valid_pair = anchor_val.as_array().and_then(|arr| {
                            if arr.len() == 2 {
                                Some((arr[0].as_i64()?, arr[1].as_i64()?))
                            } else {
                                None
                            }
                        });
                        match valid_pair {
                            Some((ax, ay)) if (-512..=512).contains(&ax) && (-512..=512).contains(&ay) => {}
                            Some((ax, ay)) => errors.push(format!(
                                "Спрайт \"{sp_name}\": anchor [{ax}, {ay}] выходит за допустимый диапазон [-512, 512]."
                            )),
                            None => errors.push(format!(
                                "Спрайт \"{sp_name}\": поле \"anchor\" должно быть массивом из двух целых чисел [x, y]."
                            )),
                        }
                    }
                }
                if let Some(mirror) = sp_obj.get("mirror").and_then(|v| v.as_str()) {
                    if !sprites.contains_key(mirror) {
                        errors.push(format!(
                            "Спрайт \"{sp_name}\" ссылается на несуществующий mirror \"{mirror}\"."
                        ));
                    }
                    continue;
                }
                let Some(frames) = sp_obj.get("frames").and_then(|v| v.as_object()) else {
                    errors.push(format!("Спрайт \"{sp_name}\" не содержит кадров в \"frames\"."));
                    continue;
                };
                if frames.is_empty() {
                    errors.push(format!("Спрайт \"{sp_name}\" не содержит кадров в \"frames\"."));
                    continue;
                }
                let empty_keys = serde_json::Map::new();
                let keys = sp_obj
                    .get("keys")
                    .and_then(|v| v.as_object())
                    .unwrap_or(&empty_keys);
                for (ch, color_val) in keys {
                    if let Some(cname) = color_val.as_str() {
                        if !palette.contains_key(cname) {
                            errors.push(format!(
                                "Спрайт \"{sp_name}\": ключ '{ch}' ссылается на неизвестный цвет \"{cname}\"."
                            ));
                        }
                    }
                }
                let mut expected_w: Option<usize> = None;
                let mut expected_h: Option<usize> = None;
                for (fname, rows_val) in frames {
                    let Some(rows) = rows_val.as_array() else {
                        errors.push(format!(
                            "Спрайт \"{sp_name}\", кадр \"{fname}\": должен быть непустым массивом строк."
                        ));
                        continue;
                    };
                    if rows.is_empty() {
                        errors.push(format!(
                            "Спрайт \"{sp_name}\", кадр \"{fname}\": должен быть непустым массивом строк."
                        ));
                        continue;
                    }
                    match expected_h {
                        None => expected_h = Some(rows.len()),
                        Some(eh) if rows.len() != eh => warnings.push(format!(
                            "Спрайт \"{sp_name}\", кадр \"{fname}\": высота {} отличается от {eh}.",
                            rows.len()
                        )),
                        _ => {}
                    }
                    for (r_idx, rv) in rows.iter().enumerate() {
                        let Some(row) = rv.as_str() else {
                            errors.push(format!(
                                "Спрайт \"{sp_name}\", кадр \"{fname}\", строка {r_idx}: не строка."
                            ));
                            continue;
                        };
                        let rlen = row.chars().count();
                        if rlen == 0 {
                            errors.push(format!(
                                "Спрайт \"{sp_name}\", кадр \"{fname}\", строка {r_idx}: пустая строка."
                            ));
                            break;
                        }
                        match expected_w {
                            None => expected_w = Some(rlen),
                            Some(ew) if rlen != ew => {
                                errors.push(format!(
                                    "Спрайт \"{sp_name}\", кадр \"{fname}\", строка {r_idx}: длина {rlen}, ожидалось {ew}."
                                ));
                                break;
                            }
                            _ => {}
                        }
                        for ch in row.chars() {
                            if ch != '.' && ch != ' ' {
                                let k = ch.to_string();
                                if !keys.contains_key(&k) {
                                    errors.push(format!(
                                        "Спрайт \"{sp_name}\", кадр \"{fname}\": неизвестный символ '{ch}' (нет в keys)."
                                    ));
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(attach_val) = obj.get("attach") {
        if !attach_val.is_null() {
            match attach_val.as_object() {
                None => errors.push("Поле \"attach\" должно быть объектом { head, hand, back, neck }.".to_string()),
                Some(aobj) => {
                    for (k, v) in aobj {
                        if !matches!(k.as_str(), "head" | "neck" | "hand" | "back") {
                            warnings.push(format!("Поле \"attach.{k}\" неизвестно (поддерживаются head, hand, back, neck)."));
                            continue;
                        }
                        if v.is_null() {
                            continue;
                        }
                        let valid_pair = v.as_array().and_then(|arr| {
                            if arr.len() == 2 {
                                Some((arr[0].as_i64()?, arr[1].as_i64()?))
                            } else {
                                None
                            }
                        });
                        match valid_pair {
                            Some((x, y)) if (-90..=90).contains(&x) && (-90..=90).contains(&y) => {}
                            Some((x, y)) => errors.push(format!(
                                "Поле \"attach.{k}\": координаты [{x}, {y}] выходят за допустимый диапазон [-90, 90]."
                            )),
                            None => errors.push(format!(
                                "Поле \"attach.{k}\" должно быть массивом из двух целых чисел [x, y]."
                            )),
                        }
                    }
                }
            }
        }
    }

    let skin = if errors.is_empty() {
        serde_json::from_value::<SkinJson>(patched_val.clone()).ok()
    } else {
        None
    };
    if let Some(ref s) = skin {
        if let Some(mut profile) = s.motion.clone() {
            warnings.extend(profile.check(s).into_iter().map(|msg| format!("motion.{msg}")));
        }
    } else if errors.is_empty() {
        if let Err(e) = serde_json::from_value::<SkinJson>(patched_val.clone()) {
            errors.push(format!("JSON: {e}"));
        }
    }
    let final_json = serde_json::to_string_pretty(&patched_val).unwrap_or(cleaned);

    ValidationResult {
        valid: errors.is_empty() && skin.is_some(),
        errors,
        warnings,
        skin,
        cleaned_json: final_json,
    }
}

pub static SKIN_PROMPT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    use crate::motion::{EVENTS, MOVES, STYLES, TRAITS};
    PROMPT_TEMPLATE.replace("@styles", &STYLES.join(", "))
        .replace("@traits", &TRAITS.join(", "))
        .replace("@moves", &MOVES.join(", "))
        .replace("@events", &EVENTS.iter().map(|e| e.0).collect::<Vec<_>>().join(", "))
});

const PROMPT_TEMPLATE: &str = r##"You are creating a chunky, authentic pixel-art skin for Pixel Pal, my desktop companion, in JSON format ("companion-skin/1").
Read my message and any attached images, then return ONE valid JSON file that draws my subject and looks like crisp retro pixel art (like a 16-bit/32-bit game sprite, NOT a downscaled smooth vector drawing).

### Pixel-art style & readability (CRITICAL)
- **Chunky pixel-art aesthetic**: design on a coarse pixel grid (e.g. draw at half resolution and double every pixel 2x2, or keep every stroke, outline, highlight, and detail at least **2 px thick**). Details thinner than 2 px disappear at desktop size!
- **Bold 2 px dark outline**: wrap the entire silhouette, limbs, ears, and eyes in a solid 2 px dark ink outline (never a thin 1 px hairline).
- **Flat cel-shaded 3-tone palette**: use a clean base tone, a crisp 2-4 px top/left highlight band, and a 2-3 px bottom/right shadow band. Avoid smooth gradients, noisy dithering, or tiny scattered 1 px dots.
- **True silhouette**: draw the subject as it really looks — its actual head/mask/ears/hair/body shape, signature colors, and distinctive features so it is recognizable at a glance from arm's length. Do NOT turn non-round characters into generic smooth ovals or circles.
- **No baked-in glasses**: do NOT draw glasses into "faceBase" (Pixel Pal dynamically renders reactive coding/3D/vibecoding glasses around your eye boxes).
- **Optional custom headphones**: you MAY include a "headphones" sprite (frame "on", anchor at head center) styled to match the character (matte black, metallic, fur muffs, armor plates, accent stripe). Pixel Pal puts them on automatically when music or games are playing.

### How to work
1. Return just one complete JSON object, preferably as a downloadable <id>.json.
2. Pick sensible defaults when details are missing.
3. **If you can run code (Python/JS)**, build the sprite matrices with code on a coarse grid (e.g. ~56x44 logical pixels scaled 2x2 to ~112x88) and programmatically verify BEFORE replying: equal row lengths in every frame, every non-"." character declared in "keys", all color names defined in "colors" as "#RRGGBB", anchors valid, every "eyeL" frame listed in "eyes.frames", all 17 eye frames and all 14 mouth frames present and visibly different from each other, and all 3 pupil sizes ("S", "M", "L") staying inside the eye when their center is anywhere in "box".
4. If I paste validation errors back, fix only those and return the full valid JSON.

### Technical specification ("companion-skin/1")
- Virtual stage: 180x158 px, head centered at (0, 0). Transparent pixel is "." (dot).
- "faceBase" (max 128x100 px): main body/head with "anchor" at the point between the eyes, ~7 px below eye level. Leave space on the face for the eye sprites (they draw on top).
  - Required frame: "base".
  - Required additional animation frames: "idle2" (breathing, alternates with "base"), "bounce", "happy", "sleep", "angry" (alternates with "bounce"). Keep the feet on the same row in every frame.
- Eyes: "eyeL" (anchor at eye center) and "eyeR": { "mirror": "eyeL" }.
  - Default eye offsets are (-33, -7) and (+33, -7); customize via "layout": { "eyeOffset": [dx, dy], "mouthOffset": [0, my] }.
  - Draw ALL 17 eye frames. Each one is a separate emotion, so each must look different; a missing frame falls back to a plain eye and the emotion is lost:
    "open"; "half" (blink, tired); "shut"; "wide" (surprised: bigger eye); "happy" (upward arcs ^ ^); "star" (excited); "heart" (in love);
    "angry" (eyelid slopes down to the nose); "sad" (eyelid slopes down to the outer side); "bored" (heavy flat eyelid over half of the eye);
    "think" (one eyelid half-closed, the other eye fully open); "focus" (slightly angled upper eyelid plus a raised lower one); "suspicious" (narrow slit between two flat eyelids);
    "lid30" (smug: relaxed eyelid over the top third); "sleepy" (closed, curved down); "spiral" (dizzy); "glitch" (broken screen stripes).
  - "frontL" + "frontR": eyelids drawn over the pupils. Same size, anchor and frame names as "eyeL"; include EVERY frame name and leave the ones without eyelids fully transparent.
    Draw eyelids here, not in "eyeL": "half", "angry", "sad", "bored", "think", "focus", "suspicious", "lid30" usually reuse the "open" eye plus an eyelid in the body color with a dark 2 px edge.
    "frontR": { "mirror": "frontL" } is enough unless the eyes differ. For a raised eyebrow in "think", write "frontR" out in full: mirrored rows, mirrored anchor x, and a transparent "think".
- Pupils: "pupil" sprite with 3 sizes: "S", "M", "L" (anchor at pupil center).
- REQUIRED top-level "eyes" object. Without it the pet never blinks and its eyes never change with emotions. "eyes.frames" must list EVERY frame of "eyeL":
  - open-eye frames: { "pupil": "auto", "box": [x0, y0, x1, y1] }, where "box" is the area the pupil CENTER may move in, in "eyeL" sprite pixels. Keep it small enough that the "L" pupil stays inside the eye and below the eyelid in every frame that has one.
  - frames without a pupil ("shut", "happy", "heart", "star", "glitch", "spiral", "sleepy"): { "pupil": null }.
- Mouth: one "mouth" sprite. Draw ALL 14 frames, each different: "neutral", "happy" (smile), "grin" (open, teeth), "o" (surprised), "frown" (angry), "sad" (wobbly or trembling), "flat" (bored),
  "hmm" (crooked, thinking), "whistle" (small pursed, off-center), "dizzy" (wavy, tongue out), "yawn" (wide open, the largest), "asleep" (tiny relaxed), "talkA", "talkB" (two different talking shapes). "small" is an optional spare.
- Pixel Pal itself draws tears, sweat, hearts, sparkles, blush, "Z" letters and the sleeping bubble. Do NOT draw them into the eyes, mouth or body. Do NOT draw a pillow or a bed: the pet sleeps on the ground.
- Optional "attach" object to fine-tune accessory slot anchors (relative to head center `(0, 0)`, coordinates in `[-90, 90]`):
  `"attach": { "head": [0, -36], "hand": [52, 22], "back": [0, 4] }` (any field may be omitted; Pixel Pal computes defaults from the silhouette automatically).
- If you draw "headphones", also add top-level "headphones": "headphones", otherwise they are never shown.
- Name the main body color "body" and its highlight "hi" in "colors": Pixel Pal tints the paws on the keyboard and other props with them.
- Palette "colors": up to 14 colors in "#RRGGBB". Every character except "." in any sprite MUST exist in that sprite's "keys" and map to "colors".
- STRICT RULE: Every row string in a sprite MUST have identical length, and every frame of a sprite MUST have identical width and height.

### File skeleton (numbers are an example for a 20x24 eye; "..." stands for your sprite data)
{
  "format": "companion-skin/1", "id": "my-pet", "name": "My Pet", "accent": "#RRGGBB",
  "colors": { "body": "#RRGGBB", "hi": "#RRGGBB", "shade": "#RRGGBB", "ink": "#RRGGBB" },
  "layout": { "eyeOffset": [22, -8], "mouthOffset": [0, 8] },
  "faceBase": "faceBase", "mouth": "mouth", "headphones": "headphones",
  "sprites": {
    "faceBase": { "keys": { "k": "ink", "b": "body" }, "anchor": [56, 50], "frames": { "base": ["...", "..."] } },
    "eyeL": ..., "eyeR": { "mirror": "eyeL" }, "frontL": ..., "frontR": { "mirror": "frontL" },
    "pupil": ..., "mouth": ..., "headphones": ...
  },
  "eyes": {
    "sprites": { "eyeL": "eyeL", "eyeR": "eyeR", "pupilL": "pupil", "pupilR": "pupil", "frontL": "frontL", "frontR": "frontR" },
    "converge": 1, "pupils": ["S", "M", "L"], "pupilDefault": "M",
    "frames": {
      "open": { "pupil": "auto", "box": [9, 9, 11, 15] }, "wide": { "pupil": "auto", "box": [7, 9, 13, 15] },
      "half": { "pupil": "auto", "box": [9, 12, 11, 15] }, "angry": { "pupil": "auto", "box": [9, 11, 11, 15] },
      "sad": { "pupil": "auto", "box": [9, 11, 11, 15] }, "shut": { "pupil": null }, "happy": { "pupil": null },
      "bored": { "pupil": "auto", "box": [9, 13, 11, 15] }, "think": { "pupil": "auto", "box": [9, 12, 11, 15] },
      "focus": { "pupil": "auto", "box": [9, 13, 11, 13] }, "suspicious": { "pupil": "auto", "box": [9, 13, 11, 13] },
      "lid30": { "pupil": "auto", "box": [9, 11, 11, 15] }, "sleepy": { "pupil": null }, "spiral": { "pupil": null },
      "heart": { "pupil": null }, "star": { "pupil": null }, "glitch": { "pupil": null }
    }
  }
}

### Character animation (REQUIRED for newly generated skins)
Design a motion signature from this specific character's anatomy, material and temperament.
Draw ALL six body poses, changing the silhouette and posture, keeping the facial anchor, feet
and attachment points aligned. Leave room inside the stage for moving parts and equipment.
Draw movable ears, paws, tail, wings, feelers, gears, lights or magical effects as appropriate.
Use separate sprites with a base frame, not duplicated on the body. A rigid object can use glints.
Add a top-level "motion" object. This miniature example shows the syntax only. Define the
referenced tail sprite in sprites and replace the example with your character's own design.
"motion": {
  "style":"floating","personality":"playful","energy":0.7,"elasticity":0.9,
  "gravity":0.15,"breathing":0.6,
  "parts":[{"sprite":"tail","pivot":[12,0],"offset":[0,24],"layer":"behind","motion":"wave","amplitude":4,"periodMs":1800,"phase":20}],
  "idleGestures":["float","stretch","fade","peek","tailFlip"],
  "sequences":{"tailFlip":{"frames":["base","bounce","happy","idle2"],"frameMs":150,"repeats":2,"transitionMs":180}},
  "reactions":{"music":["wave","float"],"petting":["glow","tailFlip"],"throw":["trail"],"landing":["spring"]}
}
Style (one): @styles
Personality (one): @traits
Numeric personality and physics values range from 0 to 1. Up to 16 parts in drawing order.
pivot = sprite pixel, offset = pivot location relative to faceBase anchor (+x right, +y down).
layer = behind or front. Part motion = rotate (degrees), slide, lift, wave (pixels) or pulse (opacity).
The pet always stays upright when thrown: never draw an upside-down or rotated body frame.
For a hard body (pot, box, device, stone) avoid moves that bend its bottom edge: wave, trail, dance, step, hug, curl, tuck,
knot, tiptoe, flutter, creep, fold, ripple, sink, and the styles bouncy, floating and tentacled.
Amplitude 0..32, periodMs 100..60000, phase in degrees -360..360. Stagger symmetric parts.
Sequences use 1..64 existing faceBase frame names, frameMs 30..2000, repeats 1..16,
transitionMs 100..300. Use distinct sequence names, never override built-in moves.
Allowed gestures (or a defined sequence name): @moves
Define at least five distinct signature idleGestures. Fill reactions for EVERY event below
except idle (ambient breathing). Each value is an array of alternatives. Give joy and surprise
three alternatives each, sleep and wake two each. Make sleep subtle. Choose movements that
express the character while typing, walking, listening to music, falling and reacting to touch.
Events: @events
Check all references, dimensions, palette keys, pivots, boxes and JSON syntax before output.
Return only the complete skin JSON, no comments, ellipses, markdown or explanation.

Describe the character I want below:
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_ids_are_reserved_for_both_import_paths() {
        for id in builtin_ids() {
            let copy = storage::custom_skin_id(id);
            assert!(!is_builtin_skin(&copy));
            assert_eq!(storage::custom_skin_id(&copy), copy);
        }
        for id in ["capybara", "floppy", "owl", "slime", "toaster"] {
            assert_eq!(storage::custom_skin_id(id), id);
        }
    }

    #[test]
    fn builtin_skins_are_valid() {
        let ids = builtin_ids().collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(), BUILTIN_SKIN_SOURCES.len());
        assert_eq!(ids.len(), 10);
        for &(id, src) in BUILTIN_SKIN_SOURCES {
            let res = validate_skin_json(src);
            assert!(res.valid, "{id}: {:?}", res.errors);
            assert_eq!(res.skin.expect("valid skin must parse").id, id);
        }
    }

    #[test]
    fn attach_block_validates_correctly() {
        let clawd = BUILTIN_SKIN_SOURCES[0].1;
        let mut v: serde_json::Value = serde_json::from_str(clawd).unwrap();
        v.as_object_mut().unwrap().insert(
            "attach".into(),
            serde_json::json!({ "head": [0, -38], "neck": [0, 26], "hand": [54, 24], "back": [0, 6] }),
        );
        let ok = validate_skin_json(&v.to_string());
        assert!(ok.valid, "{:?}", ok.errors);
        let attach = ok.skin.unwrap().attach.unwrap();
        assert_eq!(attach.head, Some([0, -38]));
        assert_eq!(attach.neck, Some([0, 26]));
        assert_eq!(attach.hand, Some([54, 24]));
        assert_eq!(attach.back, Some([0, 6]));

        v.as_object_mut().unwrap().insert(
            "attach".into(),
            serde_json::json!({ "head": [200, 0] }),
        );
        let bad = validate_skin_json(&v.to_string());
        assert!(!bad.valid);
    }

    #[test]
    fn prompt_eyes_example_parses() {
        let start = SKIN_PROMPT.find("\"eyes\": {").expect("prompt must show the eyes block");
        let json = &SKIN_PROMPT[start + "\"eyes\": ".len()..];
        let eyes = serde_json::Deserializer::from_str(json)
            .into_iter::<EyesConfig>()
            .next()
            .unwrap()
            .expect("eyes example must match EyesConfig");
        let frames = eyes.frames.unwrap();
        assert_eq!(frames["open"].box_rect, Some([9, 9, 11, 15]));
        assert_eq!(frames["shut"].pupil, None);
        assert_eq!(frames.len(), 17);
        for name in frames.keys() {
            assert!(SKIN_PROMPT.matches(&format!("\"{name}\"")).count() > 1, "{name}");
        }
    }

    #[test]
    fn validate_skin_json_rejects_invalid_accent_hex() {
        let clawd = BUILTIN_SKIN_SOURCES[0].1;
        let mut v: serde_json::Value = serde_json::from_str(clawd).unwrap();
        v.as_object_mut()
            .unwrap()
            .insert("accent".into(), serde_json::json!("not-a-color"));
        let res = validate_skin_json(&v.to_string());
        assert!(!res.valid, "invalid accent hex must fail validation");
    }

    #[test]
    fn load_all_skins_borrows_builtin_json_and_parses_preview_on_demand() {
        let all = load_all_skins();
        let builtins: Vec<_> = all.iter().filter(|r| r.builtin).collect();
        assert_eq!(builtins.len(), BUILTIN_SKIN_SOURCES.len());
        for rec in builtins {
            assert!(
                matches!(rec.raw_json, Cow::Borrowed(_)),
                "built-in skin {} must borrow static JSON without heap copy",
                rec.id
            );
            let parsed = parse_skin_for_preview(rec.raw_json.as_ref(), None)
                .expect("built-in preview parse must succeed");
            assert_eq!(parsed.id, rec.id);
            assert_eq!(parsed.name, rec.name);
        }
    }
}
