use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkinJson {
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
}

#[derive(Clone)]
pub struct SkinRecord {
    pub id: String,
    pub name: String,
    pub author: Option<String>,
    pub builtin: bool,
    pub raw_json: String,
    pub skin: Arc<SkinJson>,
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
];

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
                if let Ok(mut skin) = serde_json::from_str::<SkinJson>(&entry.raw_json) {
                    skin.id = entry.id;
                    return Arc::new(skin);
                }
            }
        }
    }
    // Fallback to clawd
    let clawd = serde_json::from_str::<SkinJson>(BUILTIN_SKIN_SOURCES[0].1)
        .expect("built-in clawd.json must parse");
    Arc::new(clawd)
}

pub fn load_all_skins() -> Vec<SkinRecord> {
    let mut out = Vec::new();
    for &(_bid, src) in BUILTIN_SKIN_SOURCES {
        if let Ok(skin) = serde_json::from_str::<SkinJson>(src) {
            out.push(SkinRecord {
                id: skin.id.clone(),
                name: skin.name.clone(),
                author: skin.author.clone(),
                builtin: true,
                raw_json: src.to_string(),
                skin: Arc::new(skin),
            });
        }
    }
    if let Ok(customs) = storage::list_custom_skins() {
        for entry in customs {
            if let Ok(mut skin) = serde_json::from_str::<SkinJson>(&entry.raw_json) {
                skin.id = entry.id.clone();
                out.push(SkinRecord {
                    id: skin.id.clone(),
                    name: skin.name.clone(),
                    author: skin.author.clone(),
                    builtin: false,
                    raw_json: entry.raw_json,
                    skin: Arc::new(skin),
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

    let skin = if errors.is_empty() {
        serde_json::from_value::<SkinJson>(patched_val.clone()).ok()
    } else {
        None
    };
    let final_json = serde_json::to_string_pretty(&patched_val).unwrap_or(cleaned);

    ValidationResult {
        valid: errors.is_empty() && skin.is_some(),
        errors,
        warnings,
        skin,
        cleaned_json: final_json,
    }
}

pub const SKIN_PROMPT: &str = r##"You are creating a chunky, authentic pixel-art skin for Pixel Pal, my desktop companion, in JSON format ("companion-skin/1").
Read my message and any attached images, then return ONE valid JSON file that draws my subject and looks like crisp retro pixel art (like a 16-bit/32-bit game sprite, NOT a downscaled smooth vector drawing).

### Pixel-art style & readability (CRITICAL)
- **Chunky pixel-art aesthetic**: design on a coarse pixel grid (e.g. draw at half resolution and double every pixel 2x2, or keep every stroke, outline, highlight, and detail at least **2 px thick**). Details thinner than 2 px disappear at desktop size!
- **Bold 2 px dark outline**: wrap the entire silhouette, limbs, ears, and eyes in a solid 2 px dark ink outline (never a thin 1 px hairline).
- **Flat cel-shaded 3-tone palette**: use a clean base tone, a crisp 2-4 px top/left highlight band, and a 2-3 px bottom/right shadow band. Avoid smooth gradients, noisy dithering, or tiny scattered 1 px dots.
- **True silhouette**: draw the subject as it really looks — its actual head/mask/ears/hair/body shape, signature colors, and distinctive features so it is recognizable at a glance from arm's length. Do NOT turn non-round characters into generic smooth ovals or circles.
- **No baked-in glasses**: do NOT draw glasses into "faceBase" (Pixel Pal dynamically renders reactive coding/3D/vibecoding glasses around your eye boxes).
- **Optional custom headphones**: you MAY include a "headphones" sprite (frame "on", anchor at head center) styled to match the character (matte black, metallic, fur muffs, armor plates, accent stripe). Pixel Pal puts them on automatically when music or games are playing.

### How to work
1. Reply with at most 3 short lines of notes, then the complete JSON in ONE ```json code block (or downloadable `<id>.json`). Nothing else.
2. Do not ask follow-up questions unless something essential is missing — pick sensible defaults and note them briefly.
3. **If you can run code (Python/JS)**, build the sprite matrices with code on a coarse grid (e.g. ~56x44 logical pixels scaled 2x2 to ~112x88) and programmatically verify BEFORE replying: equal row lengths in every frame, every non-"." character declared in "keys", all color names defined in "colors" as "#RRGGBB", anchors valid, and all 3 pupil sizes ("S", "M", "L") fitting inside "box".
4. If I paste validation errors back, fix only those and return the full valid JSON.

### Technical specification ("companion-skin/1")
- Virtual stage: 180x158 px, head centered at (0, 0). Transparent pixel is "." (dot).
- "faceBase" (max 128x100 px): main body/head with "anchor" at the point between the eyes, ~7 px below eye level. Leave space on the face for the eye sprites (they draw on top).
  - Required frame: "base".
  - Optional animation frames: "idle2", "bounce", "happy", "sleep".
- Eyes: "eyeL" (anchor at eye center) and "eyeR": { "mirror": "eyeL" }.
  - Default eye offsets are (-33, -7) and (+33, -7); customize via "layout": { "eyeOffset": [dx, dy], "mouthOffset": [0, my] }.
  - Required eye frames: "open", "half", "shut". Recommended: "wide", "happy", "angry", "sad", "heart", "star", "glitch".
  - Optional "frontL" + "frontR": { "mirror": "frontL" }.
- Pupils: "pupil" sprite with 3 sizes: "S", "M", "L".
- Mouth: "mouth" sprite with frames: "neutral" (required), "happy", "grin", "frown", "flat", "small", "o", "talkA", "talkB".
- Palette "colors": up to 14 colors in "#RRGGBB". Every character except "." in any sprite MUST exist in that sprite's "keys" and map to "colors".
- STRICT RULE: Every row string in a sprite MUST have identical length, and every frame of a sprite MUST have identical width and height.

Describe the character I want below:
"##;
