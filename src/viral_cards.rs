//! Pure-CPU retro pixel-art PNG card renderer (Windows & macOS, zero Direct2D/OS deps):
//! "Pixel Wrapped / Чек дня" Daily Summary Card (`420x520`) for clipboard sharing.

use crate::daily_stats::format_duration;
use crate::i18n::Lang;
use crate::skin_engine::{
    render_skin, CompiledSkin, CompanionMood, EquippedSlots, PixelStage, RenderState, Rgba,
};

pub const WRAPPED_CARD_W: usize = 420;
pub const WRAPPED_CARD_H: usize = 520;

#[derive(Clone, Debug)]
pub struct DailyWrappedInput {
    pub lang: Lang,
    pub date_label: String,
    pub skin_name: String,
    pub work_sec: u64,
    pub rest_sec: u64,
    pub breaks: u32,
    pub top_activity: String,
    pub peak_cpm: u32,
    pub avg_cpm: u32,
    pub night_work_sec: u64,
    pub smoke_enabled: bool,
    pub smoke_smoked: u32,
    pub smoke_limit: u32,
    pub smoke_skipped: u32,
}

// ============================================================================
// Crisp 5x7 Pixel Bitmap Font (ASCII + Full Russian Cyrillic А-Я, Ё)
// ============================================================================

fn glyph_5x7(ch: char) -> [u8; 7] {
    let u = match ch {
        'a'..='z' => ch.to_ascii_uppercase(),
        'а'..='я' => char::from_u32(ch as u32 - 0x20).unwrap_or(ch),
        'ё' => 'Ё',
        '—' | '–' => '-',
        '«' | '»' => '"',
        other => other,
    };
    match u {
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        '"' => [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000],
        '#' => [0b01010, 0b11111, 0b01010, 0b01010, 0b11111, 0b01010, 0b00000],
        '%' => [0b11001, 0b11010, 0b00100, 0b01000, 0b10110, 0b00110, 0b00000],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        '\'' => [0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '*' | '★' => [0b00100, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0b00100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        ',' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '•' => [0b00000, 0b00000, 0b01110, 0b01110, 0b01110, 0b00000, 0b00000],
        '/' => [0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b10000, 0b00000],
        ':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        ';' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b00100, 0b01000],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        '=' => [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000],
        '>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        '?' => [0b01110, 0b10001, 0b00010, 0b00100, 0b00100, 0b00000, 0b00100],
        '@' => [0b01110, 0b10001, 0b10111, 0b10101, 0b10110, 0b10000, 0b01110],
        '[' => [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110],
        ']' => [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        // Latin A-Z
        'A' | 'А' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' | 'В' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' | 'С' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' | 'Е' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' | 'Н' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' | 'К' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' | 'М' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' | 'О' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' | 'Р' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' | 'Т' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' | 'Х' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        // Distinct Russian Cyrillic glyphs (А, В, Е, К, М, Н, О, Р, С, Т, Х shared above)
        'Б' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Г' => [0b11111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000],
        'Д' => [0b00110, 0b01010, 0b01010, 0b01010, 0b01010, 0b11111, 0b10001],
        'Ё' => [0b01010, 0b00000, 0b11111, 0b10000, 0b11110, 0b10000, 0b11111],
        'Ж' => [0b10101, 0b10101, 0b01110, 0b00100, 0b01110, 0b10101, 0b10101],
        'З' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        'И' => [0b10001, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b10001],
        'Й' => [0b01110, 0b00000, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001],
        'Л' => [0b00111, 0b01001, 0b01001, 0b01001, 0b01001, 0b01001, 0b10001],
        'П' => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001],
        'У' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'Ф' => [0b00100, 0b01110, 0b10101, 0b10101, 0b01110, 0b00100, 0b00100],
        'Ц' => [0b10010, 0b10010, 0b10010, 0b10010, 0b10010, 0b11111, 0b00001],
        'Ч' => [0b10001, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b00001],
        'Ш' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111],
        'Щ' => [0b10101, 0b10101, 0b10101, 0b10101, 0b10101, 0b11111, 0b00001],
        'Ъ' => [0b11000, 0b01000, 0b01000, 0b01110, 0b01001, 0b01001, 0b01110],
        'Ы' => [0b10001, 0b10001, 0b10001, 0b11101, 0b10101, 0b10101, 0b11101],
        'Ь' => [0b10000, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b11110],
        'Э' => [0b01110, 0b10001, 0b00001, 0b00111, 0b00001, 0b10001, 0b01110],
        'Ю' => [0b10010, 0b10101, 0b10101, 0b11101, 0b10101, 0b10101, 0b10010],
        'Я' => [0b01111, 0b10001, 0b10001, 0b01111, 0b00101, 0b01001, 0b10001],
        _ => [0b01110, 0b10001, 0b00010, 0b00100, 0b00000, 0b00100, 0b00000],
    }
}

struct Canvas {
    w: usize,
    h: usize,
    /// Straight RGBA8 pixels.
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize, fill: Rgba) -> Self {
        let mut rgba = vec![0u8; w * h * 4];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = fill.0;
            px[1] = fill.1;
            px[2] = fill.2;
            px[3] = fill.3;
        }
        Self { w, h, rgba }
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, col: Rgba) {
        if col.3 == 0 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let idx = (y as usize * self.w + x as usize) * 4;
        let da = self.rgba[idx + 3] as u32;
        if col.3 == 255 || da == 0 {
            self.rgba[idx] = col.0;
            self.rgba[idx + 1] = col.1;
            self.rgba[idx + 2] = col.2;
            self.rgba[idx + 3] = col.3;
            return;
        }
        let sa = col.3 as u32;
        let inv_sa = 255 - sa;
        let da_scaled = (da * inv_sa + 127) / 255;
        let out_a = sa + da_scaled;
        if out_a == 0 {
            return;
        }
        let half = out_a / 2;
        self.rgba[idx] =
            ((col.0 as u32 * sa + self.rgba[idx] as u32 * da_scaled + half) / out_a).min(255) as u8;
        self.rgba[idx + 1] =
            ((col.1 as u32 * sa + self.rgba[idx + 1] as u32 * da_scaled + half) / out_a).min(255)
                as u8;
        self.rgba[idx + 2] =
            ((col.2 as u32 * sa + self.rgba[idx + 2] as u32 * da_scaled + half) / out_a).min(255)
                as u8;
        self.rgba[idx + 3] = out_a.min(255) as u8;
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: Rgba) {
        if w <= 0 || h <= 0 || col.3 == 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_px(px, py, col);
            }
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, thickness: i32, col: Rgba) {
        let t = thickness.max(1);
        self.fill_rect(x, y, w, t, col);
        self.fill_rect(x, y + h - t, w, t, col);
        self.fill_rect(x, y, t, h, col);
        self.fill_rect(x + w - t, y, t, h, col);
    }

    fn measure_text(text: &str, scale: i32) -> i32 {
        let count = text.chars().count() as i32;
        if count == 0 {
            0
        } else {
            count * 6 * scale - scale
        }
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        scale: i32,
        col: Rgba,
        shadow: Option<Rgba>,
    ) {
        let s = scale.max(1);
        let mut cx = x;
        for ch in text.chars() {
            let rows = glyph_5x7(ch);
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits & (1 << (4 - rx))) != 0 {
                        let px = cx + rx * s;
                        let py = y + ry as i32 * s;
                        if let Some(sh) = shadow {
                            self.fill_rect(px + s, py + s, s, s, sh);
                        }
                        self.fill_rect(px, py, s, s, col);
                    }
                }
            }
            cx += 6 * s;
        }
    }

    fn draw_text_centered(
        &mut self,
        text: &str,
        box_x: i32,
        box_w: i32,
        y: i32,
        scale: i32,
        col: Rgba,
        shadow: Option<Rgba>,
    ) {
        let tw = Self::measure_text(text, scale);
        let tx = box_x + (box_w - tw) / 2;
        self.draw_text(text, tx, y, scale, col, shadow);
    }

    fn draw_text_right(
        &mut self,
        text: &str,
        right_x: i32,
        y: i32,
        scale: i32,
        col: Rgba,
        shadow: Option<Rgba>,
    ) {
        let tw = Self::measure_text(text, scale);
        self.draw_text(text, right_x - tw, y, scale, col, shadow);
    }

    /// Blits the non-transparent bounding box of `stage` centered inside `(box_x, box_y, box_w, box_h)`
    /// using crisp integer nearest-neighbor scaling (up to `max_scale`, e.g. 3x).
    fn blit_stage_centered(
        &mut self,
        stage: &PixelStage,
        box_x: i32,
        box_y: i32,
        box_w: i32,
        box_h: i32,
        max_scale: i32,
    ) {
        let mut min_x = stage.width as i32;
        let mut max_x = -1i32;
        let mut min_y = stage.height as i32;
        let mut max_y = -1i32;
        for y in 0..stage.height as i32 {
            for x in 0..stage.width as i32 {
                if stage.pixels[y as usize * stage.width + x as usize].3 > 0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        if max_x < min_x || max_y < min_y {
            return;
        }
        let bw = (max_x - min_x + 1).max(1);
        let bh = (max_y - min_y + 1).max(1);
        let scale = (box_w / bw).min(box_h / bh).clamp(1, max_scale.max(1));
        let draw_w = bw * scale;
        let draw_h = bh * scale;
        let ox = box_x + (box_w - draw_w) / 2;
        let oy = box_y + (box_h - draw_h) / 2;

        for sy in min_y..=max_y {
            for sx in min_x..=max_x {
                let px = stage.pixels[sy as usize * stage.width + sx as usize];
                if px.3 == 0 {
                    continue;
                }
                self.fill_rect(
                    ox + (sx - min_x) * scale,
                    oy + (sy - min_y) * scale,
                    scale,
                    scale,
                    px,
                );
            }
        }
    }

    fn to_bgra(&self) -> Vec<u8> {
        let mut bgra = Vec::with_capacity(self.rgba.len());
        for px in self.rgba.as_chunks::<4>().0 {
            bgra.push(px[2]);
            bgra.push(px[1]);
            bgra.push(px[0]);
            bgra.push(px[3]);
        }
        bgra
    }

    fn to_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|e| e.to_string())?;
        }
        Ok(out)
    }
}

fn fit_chars(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        text.to_string()
    } else if max_chars > 1 {
        let mut s: String = chars[..max_chars - 1].iter().collect();
        s.push('.');
        s
    } else {
        chars[..max_chars].iter().collect()
    }
}

// ============================================================================
// "Pixel Wrapped / Чек дня" Daily Receipt Card (420x520)
// ============================================================================

fn pick_archetype(input: &DailyWrappedInput) -> &'static str {
    let lang = input.lang;
    if input.night_work_sec >= 1800 {
        crate::i18n::tr(lang, "НОЧНОЙ ВАЙБКОДЕР", "NIGHT VIBECODER")
    } else if input.peak_cpm >= 320 {
        crate::i18n::tr(lang, "ПУЛЕМЁТ КЛАВИАТУРЫ", "KEYBOARD MACHINEGUN")
    } else if input.breaks >= 4 {
        crate::i18n::tr(lang, "ДЗЕН-МАСТЕР", "ZEN MASTER")
    } else if input.work_sec >= 4 * 3600 {
        crate::i18n::tr(lang, "МАСТЕР ФОКУСА", "FOCUS MASTER")
    } else if matches!(input.top_activity.as_str(), "coding" | "vibecoding") {
        crate::i18n::tr(lang, "ПИКСЕЛЬ-КОДЕР", "PIXEL CODER")
    } else {
        crate::i18n::tr(lang, "ДРУГ ПИКСЕЛЯ", "PIXEL BUDDY")
    }
}

fn localized_activity_label(kind: &str, lang: Lang) -> &'static str {
    match kind {
        "vibecoding" => crate::i18n::tr(lang, "ВАЙБКОДИНГ", "VIBECODING"),
        "coding" => crate::i18n::tr(lang, "КОДИНГ", "CODING"),
        "gaming" => crate::i18n::tr(lang, "ИГРЫ", "GAMING"),
        "watching" => crate::i18n::tr(lang, "ВИДЕО", "VIDEO"),
        "music" => crate::i18n::tr(lang, "МУЗЫКА", "MUSIC"),
        "reading" => crate::i18n::tr(lang, "ЧТЕНИЕ", "READING"),
        "chatting" => crate::i18n::tr(lang, "ЧАТИК", "CHATTING"),
        "typing" => crate::i18n::tr(lang, "ПЕЧАТЬ", "TYPING"),
        _ => crate::i18n::tr(lang, "РАБОТА", "DESKTOP"),
    }
}

fn render_daily_wrapped_canvas(
    compiled: &CompiledSkin,
    equipped: &EquippedSlots,
    input: &DailyWrappedInput,
) -> Canvas {
    let accent = compiled
        .skin
        .accent
        .as_deref()
        .and_then(Rgba::from_hex)
        .unwrap_or(Rgba(0x38, 0xbd, 0xf8, 255));
    let bg = Rgba(0x0b, 0x11, 0x20, 255);
    let card = Rgba(0x11, 0x19, 0x2e, 255);
    let stage_bg = Rgba(0x0d, 0x14, 0x26, 255);
    let border = Rgba(0x38, 0xbd, 0xf8, 255);
    let dim = Rgba(0x33, 0x41, 0x55, 255);
    let ink = Rgba(0x05, 0x08, 0x12, 255);
    let white = Rgba(0xf1, 0xf5, 0xf9, 255);
    let muted = Rgba(0x94, 0xa3, 0xb8, 255);
    let gold = Rgba(0xfb, 0xbf, 0x24, 255);
    let gold_bg = Rgba(0x2b, 0x21, 0x0e, 255);
    let green = Rgba(0x4a, 0xde, 0x80, 255);

    let mut c = Canvas::new(WRAPPED_CARD_W, WRAPPED_CARD_H, bg);
    let cw = WRAPPED_CARD_W as i32;
    let ch = WRAPPED_CARD_H as i32;

    // Receipt card body with pixel-serrated top & bottom edge
    c.fill_rect(12, 16, cw - 24, ch - 32, card);
    c.stroke_rect(12, 16, cw - 24, ch - 32, 2, border);
    for x in (16..cw - 16).step_by(12) {
        c.fill_rect(x, 12, 6, 4, border);
        c.fill_rect(x, ch - 16, 6, 4, border);
    }

    // Header title + date
    let header = crate::i18n::tr(input.lang, "ЧЕК ДНЯ", "PIXEL WRAPPED");
    c.draw_text_centered(header, 20, cw - 40, 28, 2, border, Some(ink));
    let date_sub = format!(
        "{} • {}",
        fit_chars(&input.date_label, 16),
        fit_chars(&input.skin_name, 16)
    );
    c.draw_text_centered(&date_sub, 20, cw - 40, 50, 1, muted, None);

    // Equipped pet portrait showcase
    let sx0 = 26;
    let sy0 = 66;
    let sw = cw - 52;
    let sh = 200;
    c.fill_rect(sx0, sy0, sw, sh, stage_bg);
    c.stroke_rect(sx0, sy0, sw, sh, 2, dim);
    for gx in (sx0 + 18..sx0 + sw).step_by(18) {
        c.fill_rect(gx, sy0 + 2, 1, sh - 4, Rgba(0x1e, 0x29, 0x3b, 95));
    }
    for gy in (sy0 + 18..sy0 + sh).step_by(18) {
        c.fill_rect(sx0 + 2, gy, sw - 4, 1, Rgba(0x1e, 0x29, 0x3b, 95));
    }

    let mut stage = PixelStage::new();
    let rs = RenderState {
        mood: CompanionMood::Happy,
        body_frame: "happy",
        show_shadow: true,
        equipped: equipped.clone(),
        aura_frozen: true,
        ..Default::default()
    };
    render_skin(&mut stage, compiled, &rs);
    c.blit_stage_centered(&stage, sx0 + 8, sy0 + 8, sw - 16, sh - 16, 2);

    // Archetype badge pill
    let archetype = format!("★ {} ★", pick_archetype(input));
    c.fill_rect(26, 278, cw - 52, 28, gold_bg);
    c.stroke_rect(26, 278, cw - 52, 28, 2, gold);
    let arch_scale = if Canvas::measure_text(&archetype, 2) <= cw - 68 { 2 } else { 1 };
    let arch_y = if arch_scale == 2 { 285 } else { 289 };
    c.draw_text_centered(&archetype, 26, cw - 52, arch_y, arch_scale, gold, Some(ink));

    // Receipt dashed divider
    for dx in (28..cw - 28).step_by(10) {
        c.fill_rect(dx, 318, 6, 2, dim);
    }

    // Stat rows
    let work_str = format_duration(input.work_sec, input.lang.as_str());
    let act_str = localized_activity_label(&input.top_activity, input.lang).to_string();
    let cpm_str = if input.peak_cpm > 0 && input.avg_cpm > 0 {
        crate::i18n::tr(input.lang, "{peak} (СР. {avg}) ЗН/М", "{peak} (AVG {avg}) CPM")
            .replace("{peak}", &input.peak_cpm.to_string())
            .replace("{avg}", &input.avg_cpm.to_string())
    } else if input.peak_cpm > 0 {
        crate::i18n::tr(input.lang, "{peak} ЗН/М", "{peak} CPM")
            .replace("{peak}", &input.peak_cpm.to_string())
    } else {
        "-".to_string()
    };
    let breaks_str = if input.rest_sec >= 60 {
        format!("{} ({})", input.breaks, format_duration(input.rest_sec, input.lang.as_str()))
    } else {
        input.breaks.to_string()
    };

    let mut rows: Vec<(String, String, Rgba)> = vec![
        (
            crate::i18n::tr(input.lang, "АКТИВНОСТЬ", "ACTIVE TIME").to_string(),
            work_str,
            white,
        ),
        (
            crate::i18n::tr(input.lang, "ТОП ЗАНЯТИЕ", "TOP ACTIVITY").to_string(),
            act_str,
            accent,
        ),
        (
            crate::i18n::tr(input.lang, "ПИК ПЕЧАТИ", "PEAK TYPING").to_string(),
            cpm_str,
            gold,
        ),
        (
            crate::i18n::tr(input.lang, "ПЕРЕРЫВЫ", "BREAKS TAKEN").to_string(),
            breaks_str,
            green,
        ),
    ];

    if input.smoke_enabled {
        let lbl = crate::i18n::tr(input.lang, "ПЕРЕКУРЫ", "SMOKE BREAKS").to_string();
        let val = crate::i18n::tr(
            input.lang,
            "{smoked}/{limit} (ПРОПУЩЕНО: {skipped})",
            "{smoked}/{limit} (SKIPPED: {skipped})",
        )
        .replace("{smoked}", &input.smoke_smoked.to_string())
        .replace("{limit}", &input.smoke_limit.to_string())
        .replace("{skipped}", &input.smoke_skipped.to_string());
        let col = if input.smoke_smoked <= input.smoke_limit {
            green
        } else {
            Rgba(0xf8, 0x71, 0x71, 255)
        };
        rows.push((lbl, val, col));
    }

    let row_step = if rows.len() >= 5 { 28 } else { 32 };
    let mut ry = 332;
    for (lbl, val, vcol) in &rows {
        c.fill_rect(26, ry - 4, cw - 52, row_step - 4, Rgba(0x16, 0x22, 0x3b, 255));
        c.draw_text(lbl, 34, ry + 4, 1, muted, None);
        c.draw_text_right(val, cw - 34, ry + 4, 1, *vcol, Some(ink));
        ry += row_step;
    }

    // Bottom divider + brand footer
    let div_y = (ch - 44).max(ry + 2);
    for dx in (28..cw - 28).step_by(10) {
        c.fill_rect(dx, div_y, 6, 2, dim);
    }
    c.draw_text_centered("PIXEL PAL • PIXEL-PAL.WIN", 20, cw - 40, ch - 33, 1, muted, None);

    c
}

/// Renders the `420x520` Pixel Wrapped daily card as top-down BGRA32 bytes ready for clipboard copy.
pub fn render_daily_wrapped_bgra(
    compiled: &CompiledSkin,
    equipped: &EquippedSlots,
    input: &DailyWrappedInput,
) -> (Vec<u8>, i32, i32) {
    let canvas = render_daily_wrapped_canvas(compiled, equipped, input);
    (canvas.to_bgra(), WRAPPED_CARD_W as i32, WRAPPED_CARD_H as i32)
}

/// Encodes the `420x520` Pixel Wrapped daily card directly to PNG bytes.
pub fn encode_daily_wrapped_png(
    compiled: &CompiledSkin,
    equipped: &EquippedSlots,
    input: &DailyWrappedInput,
) -> Result<Vec<u8>, String> {
    let canvas = render_daily_wrapped_canvas(compiled, equipped, input);
    canvas.to_png()
}

/// Copies a BGRA card image to the OS clipboard (Windows CF_DIB + PNG, macOS NSPasteboard PNG).
pub fn copy_bgra_card_to_clipboard(bgra: &[u8], w: u32, h: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::screenshot::copy_bgra_to_clipboard(bgra, w, h, None)
    }
    #[cfg(target_os = "macos")]
    {
        let png = crate::screenshot::encode_bgra_to_png(bgra, w, h)?;
        extern "C" {
            fn pal_png(p: *const u8, n: usize) -> bool;
        }
        if unsafe { pal_png(png.as_ptr(), png.len()) } {
            crate::watcher::mark_current_clipboard_as_self();
            Ok(())
        } else {
            Err("Failed to copy PNG to macOS pasteboard".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skins::load_single_skin;

    #[test]
    fn daily_wrapped_renders_cyrillic_and_english_with_smoke_row() {
        let compiled = CompiledSkin::compile(load_single_skin("clawd"));
        let equipped = EquippedSlots::single_item("crown");

        let ru_in = DailyWrappedInput {
            lang: Lang::Ru,
            date_label: "ПТ, 24 ДЕК".into(),
            skin_name: "Клод".into(),
            work_sec: 5 * 3600 + 24 * 60,
            rest_sec: 45 * 60,
            breaks: 5,
            top_activity: "vibecoding".into(),
            peak_cpm: 412,
            avg_cpm: 310,
            night_work_sec: 2400,
            smoke_enabled: true,
            smoke_smoked: 6,
            smoke_limit: 10,
            smoke_skipped: 3,
        };
        let (bgra_ru, w, h) = render_daily_wrapped_bgra(&compiled, &equipped, &ru_in);
        assert_eq!((w as usize, h as usize), (WRAPPED_CARD_W, WRAPPED_CARD_H));
        assert_eq!(bgra_ru.len(), WRAPPED_CARD_W * WRAPPED_CARD_H * 4);
        let png_ru = encode_daily_wrapped_png(&compiled, &equipped, &ru_in).unwrap();
        assert!(png_ru.starts_with(b"\x89PNG\r\n\x1a\n"));

        let en_in = DailyWrappedInput {
            lang: Lang::En,
            date_label: "FRI, DEC 24".into(),
            skin_name: "Clawd".into(),
            work_sec: 3 * 3600,
            rest_sec: 20 * 60,
            breaks: 2,
            top_activity: "coding".into(),
            peak_cpm: 360,
            avg_cpm: 280,
            night_work_sec: 0,
            smoke_enabled: false,
            smoke_smoked: 0,
            smoke_limit: 10,
            smoke_skipped: 0,
        };
        let (bgra_en, w2, h2) = render_daily_wrapped_bgra(&compiled, &equipped, &en_in);
        assert_eq!((w2, h2), (WRAPPED_CARD_W as i32, WRAPPED_CARD_H as i32));
        assert_ne!(bgra_ru, bgra_en);
    }
}
