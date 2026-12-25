//! Self-contained iOS Safari PWA asset module for Pixel Pal Remote Display.
//!
//! Matches the Android External Display APK's crisp 0px retro pixel-art design
//! system (`Theme.kt`, `PixelUi.kt`, `DisplayScreen.kt`, `HubSheet.kt`,
//! `SettingsSheet.kt`, `ConnectScreen.kt`) 1:1 while preserving all iOS Safari
//! LAN PWA capabilities (`#rotRoot` ±90° forced landscape rotation, rotated
//! touch math & safe-area insets, QR `?pin=` auto-pairing, `DecompressionStream`
//! with pure-JS DEFLATE fallback, Web Audio 8-bit synth, Wake Lock + H.264 NoSleep
//! MP4, and row-streamed PNG icons).

use std::io::Write;
use std::sync::OnceLock;

/// Web App Manifest for iOS / iPadOS / mobile standalone PWA installation.
pub const MANIFEST_JSON: &str = r##"{
  "name": "Pixel Pal Display",
  "short_name": "Pixel Pal",
  "description": "Pixel Pal LAN retro pixel-art desk display and interactive companion",
  "start_url": "/",
  "scope": "/",
  "display": "standalone",
  "orientation": "any",
  "background_color": "#000000",
  "theme_color": "#000000",
  "icons": [
    {
      "src": "/icon-180.png",
      "sizes": "180x180",
      "type": "image/png",
      "purpose": "any maskable"
    },
    {
      "src": "/icon-512.png",
      "sizes": "512x512",
      "type": "image/png",
      "purpose": "any maskable"
    }
  ]
}"##;

/// Lazily encoded crisp `180x180` RGBA PNG icon for `<link rel="apple-touch-icon">`.
pub fn icon_180_png() -> &'static [u8] {
    static ICON_180: OnceLock<Vec<u8>> = OnceLock::new();
    ICON_180.get_or_init(|| encode_pwa_icon(180)).as_slice()
}

/// Lazily encoded crisp `512x512` RGBA PNG icon for manifest and high-DPI displays.
pub fn icon_512_png() -> &'static [u8] {
    static ICON_512: OnceLock<Vec<u8>> = OnceLock::new();
    ICON_512.get_or_init(|| encode_pwa_icon(512)).as_slice()
}

/// 18x18 pixel-art mascot badge (cute chunky robot companion with antenna & cyan/emerald visor).
const ICON_GRID: [&str; 18] = [
    "........gg........",
    ".......gGGg.......",
    "........oo........",
    "....oooooooooo....",
    "...oHHBBBBBBSSo...",
    "..oHBBBBBBBBBBSo..",
    "..oBooooooooooBo..",
    ".oBoVVVVVVVVVVoBo.",
    ".oBoVEEVVVVEEVoBo.",
    ".oBoVeEVVVVeEVoBo.",
    ".oBoVPPVVVVPPVoBo.",
    "..oBoVVVMMVVVoBo..",
    "..oBooooooooooBo..",
    "...oBBBBBBBBSSo...",
    "....oSSSSSSSSo....",
    ".....ooo..ooo.....",
    "....oSSo..oSSo....",
    "....ooo....ooo....",
];

fn icon_palette(ch: u8) -> Option<[u8; 4]> {
    match ch {
        b'o' => Some([2, 6, 23, 255]),      // crisp dark outline #020617
        b'B' => Some([56, 189, 248, 255]),  // primary cyan body #38bdf8
        b'H' => Some([186, 230, 253, 255]), // top-left highlight #bae6fd
        b'S' => Some([14, 165, 233, 255]),  // lower shade #0ea5e9
        b'V' => Some([11, 17, 32, 255]),    // dark visor #0b1120
        b'E' => Some([52, 211, 153, 255]),  // luminous emerald eyes #34d399
        b'e' => Some([224, 242, 254, 255]), // bright eye glint #e0f2fe
        b'P' => Some([244, 114, 182, 255]), // rosy blush #f472b6
        b'M' => Some([125, 211, 252, 255]), // happy pixel smile #7dd3fc
        b'g' => Some([16, 185, 129, 255]),  // antenna glow rim #10b981
        b'G' => Some([167, 243, 208, 255]), // antenna bright core #a7f3d0
        _ => None,
    }
}

fn blend_rgba(dst: &mut [u8], src: [u8; 4]) {
    let a = src[3] as f32 / 255.0;
    let inv = 1.0 - a;
    dst[0] = (src[0] as f32 * a + dst[0] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[1] = (src[1] as f32 * a + dst[1] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[2] = (src[2] as f32 * a + dst[2] as f32 * inv).round().clamp(0.0, 255.0) as u8;
    dst[3] = 255;
}

fn encode_pwa_icon(size: u32) -> Vec<u8> {
    let s = size as usize;
    let sf = size as f32;
    let cx = sf * 0.5;
    let cy = sf * 0.52;
    let max_r = sf * 0.56;
    let inset = sf * 0.065;
    let rad = sf * 0.19;
    let stroke = (sf * 0.016).max(1.5);

    // 2. Crisp nearest-neighbor 18x18 pixel mascot metrics centered in safe zone.
    let grid_n = ICON_GRID.len() as u32;
    let cell = ((size * 72) / (100 * grid_n)).max(1);
    let sprite_px = cell * grid_n;
    let ox = (size - sprite_px) / 2;
    let oy = (size - sprite_px) / 2 + (size / 60);

    // Subtle soft drop shadow bounds beneath feet
    let sh_y0 = (oy + sprite_px).saturating_sub(cell);
    let sh_y1 = (oy + sprite_px + cell / 2).min(size);
    let sh_x0 = ox + cell * 3;
    let sh_x1 = (ox + sprite_px).saturating_sub(cell * 3);

    // Corner pixel sparkle accents (2x2 virtual cells)
    let sparkles: [(u32, u32, [u8; 4]); 4] = [
        (ox.saturating_sub(cell), oy + cell * 2, [56, 189, 248, 220]),
        (ox + sprite_px, oy + cell * 3, [52, 211, 153, 220]),
        (ox + cell, oy + cell, [125, 211, 252, 180]),
        (ox + sprite_px.saturating_sub(cell * 2), oy + cell, [167, 243, 208, 180]),
    ];
    let sp = (cell / 2).max(2);

    // Stream row-by-row using a single 1-row buffer (`size * 4` = 2 KB for 512px)
    // instead of allocating a 1.05 MB full-image RGBA Vec!
    let mut out = Vec::with_capacity(s * 24);
    let mut row_buf = vec![0u8; s * 4];
    {
        let mut enc = png::Encoder::new(&mut out, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("encode pwa icon png header");
        let mut stream = writer.stream_writer().expect("create pwa icon png stream writer");

        for y_u32 in 0..size {
            let yf = y_u32 as f32 + 0.5;
            let dy = yf - cy;
            let ry = (yf - sf * 0.5).abs() - (sf * 0.5 - inset - rad);
            let in_shadow_y = y_u32 >= sh_y0 && y_u32 < sh_y1;
            let grid_row_bytes = if y_u32 >= oy && y_u32 < oy + sprite_px {
                let gy = ((y_u32 - oy) / cell) as usize;
                ICON_GRID.get(gy).map(|r| r.as_bytes())
            } else {
                None
            };

            for x_u32 in 0..size {
                let xf = x_u32 as f32 + 0.5;
                let dx = xf - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                let halo = (1.0 - (dist / max_r).clamp(0.0, 1.0)).powf(2.1);

                // Subtle upper-right emerald & lower-left cyan pixel aura
                let top_glow = (1.0
                    - (((xf - sf * 0.5).powi(2) + (yf - sf * 0.16).powi(2)).sqrt() / (sf * 0.36))
                        .clamp(0.0, 1.0))
                .powf(2.0);
                let mut r = 15.0 + halo * 16.0 + top_glow * 14.0;
                let mut g = 23.0 + halo * 52.0 + top_glow * 56.0;
                let mut b = 42.0 + halo * 78.0 + top_glow * 40.0;

                // Subtle rounded inner pixel border (inset ~6.5% from edge, radius ~20%)
                let rx = (xf - sf * 0.5).abs() - (sf * 0.5 - inset - rad);
                let sdf = (rx.max(0.0).powi(2) + ry.max(0.0).powi(2)).sqrt()
                    + rx.max(ry).min(0.0)
                    - rad;
                if sdf.abs() < stroke {
                    let t = 1.0 - (sdf.abs() / stroke);
                    r += t * 34.0;
                    g += t * 124.0;
                    b += t * 164.0;
                }

                let idx = (x_u32 as usize) * 4;
                let dst = &mut row_buf[idx..idx + 4];
                dst[0] = r.round().clamp(0.0, 255.0) as u8;
                dst[1] = g.round().clamp(0.0, 255.0) as u8;
                dst[2] = b.round().clamp(0.0, 255.0) as u8;
                dst[3] = 255;

                if in_shadow_y && x_u32 >= sh_x0 && x_u32 < sh_x1 {
                    blend_rgba(dst, [2, 6, 23, 115]);
                }

                if let Some(bytes) = grid_row_bytes {
                    if x_u32 >= ox && x_u32 < ox + sprite_px {
                        let gx = ((x_u32 - ox) / cell) as usize;
                        if let Some(&ch) = bytes.get(gx) {
                            if let Some(col) = icon_palette(ch) {
                                dst.copy_from_slice(&col);
                            }
                        }
                    }
                }

                for &(sx, sy, col) in &sparkles {
                    if y_u32 >= sy && y_u32 < sy + sp && x_u32 >= sx && x_u32 < sx + sp {
                        blend_rgba(dst, col);
                    }
                }
            }
            stream.write_all(&row_buf).expect("write pwa icon png row");
        }
        stream.finish().expect("finish pwa icon png stream");
    }
    out
}

/// Complete, self-contained HTML5 + CSS3 + Vanilla JS iOS Safari PWA matching the Android APK 1:1.
pub const INDEX_HTML: &str = r######"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
<meta name="apple-mobile-web-app-title" content="Pixel Pal">
<meta name="theme-color" content="#000000" id="metaThemeColor">
<link rel="manifest" href="/manifest.json">
<link rel="apple-touch-icon" sizes="180x180" href="/icon-180.png">
<link rel="icon" type="image/png" sizes="180x180" href="/icon-180.png">
<title>Pixel Pal Display</title>
<style>
:root {
  --bg: #000000;
  --surface: #101624;
  --surface-elev: #161F33;
  --border: #38BDF8;
  --border-rgb: 56, 189, 248;
  --text-primary: #F1F5F9;
  --text-secondary: #CBD5E1;
  --text-muted: #94A3B8;
  --ok: #38BDF8;
  --warn: #F59E0B;
  --crit: #EF4444;
  --good: #4ADE80;
  --ink-dark: #070B13;
  --shadow-card: rgba(0, 0, 0, 0.67);
  --shadow-btn: rgba(0, 0, 0, 0.60);
  --safe-top: env(safe-area-inset-top, 0px);
  --safe-right: env(safe-area-inset-right, 0px);
  --safe-bottom: env(safe-area-inset-bottom, 0px);
  --safe-left: env(safe-area-inset-left, 0px);
  --font-mono: "SF Mono", ui-monospace, Menlo, Consolas, "Liberation Mono", monospace;
}

*, *::before, *::after {
  box-sizing: border-box;
  border-radius: 0 !important;
  -webkit-tap-highlight-color: transparent;
  -webkit-touch-callout: none;
  -webkit-user-select: none;
  user-select: none;
}

html, body {
  margin: 0;
  padding: 0;
  width: 100%;
  height: 100%;
  overflow: hidden;
  background: var(--bg);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  touch-action: manipulation;
  overscroll-behavior: none;
}

button, input {
  font-family: var(--font-mono);
  font-variant-numeric: tabular-nums;
  color: inherit;
  background: none;
  border: none;
  margin: 0;
  padding: 0;
  cursor: pointer;
  touch-action: manipulation;
  appearance: none;
  -webkit-appearance: none;
}

.hidden {
  display: none !important;
}

/* Rotatable Viewport Root (bypasses iOS Portrait Orientation Lock!) */
#rotRoot {
  position: fixed;
  top: 0;
  left: 0;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--bg);
  transform-origin: center center;
  --eff-w: 100vw;
  --eff-h: 100vh;
}

#rotRoot.rot-90 {
  --safe-top: env(safe-area-inset-right, 0px);
  --safe-right: env(safe-area-inset-bottom, 0px);
  --safe-bottom: env(safe-area-inset-left, 0px);
  --safe-left: env(safe-area-inset-top, 0px);
}

#rotRoot.rot-m90 {
  --safe-top: env(safe-area-inset-left, 0px);
  --safe-right: env(safe-area-inset-top, 0px);
  --safe-bottom: env(safe-area-inset-right, 0px);
  --safe-left: env(safe-area-inset-bottom, 0px);
}

#rotRoot.rot-180 {
  --safe-top: env(safe-area-inset-bottom, 0px);
  --safe-right: env(safe-area-inset-left, 0px);
  --safe-bottom: env(safe-area-inset-top, 0px);
  --safe-left: env(safe-area-inset-right, 0px);
}

/* ==== PixelUi.kt Primitives (0px corners, crisp borders, hard offset pixel shadow) ==== */
.pixel-card {
  position: relative;
  background: var(--card-bg, var(--surface));
  border: 2px solid var(--card-border, var(--border));
  box-shadow: 3px 3px 0 var(--shadow-card);
  margin-right: 3px;
  margin-bottom: 3px;
}

.pixel-card.compact {
  border-width: 1.5px;
  box-shadow: 2px 2px 0 var(--shadow-card);
  margin-right: 2px;
  margin-bottom: 2px;
}

.pixel-card.clickable {
  cursor: pointer;
  touch-action: manipulation;
}

.pixel-card.clickable:active,
.pixel-card.clickable.is-pressed {
  filter: brightness(1.18);
  box-shadow: 1px 1px 0 var(--shadow-card);
}

/* Seamless stepped left-pointing pixel speech-bubble tail (PixelUi.kt:71-81) */
.pixel-card.tail-left {
  margin-left: 10px;
}

.pixel-tail {
  display: none;
  position: absolute;
  left: -11px;
  top: 50%;
  margin-top: -6px;
  width: 14px;
  height: 15px;
  pointer-events: none;
}

.pixel-card.tail-left > .pixel-tail {
  display: block;
}

.pixel-tail .pt-sh {
  position: absolute;
  left: 6px;
  top: 9px;
  width: 6px;
  height: 6px;
  background: var(--shadow-card);
}

.pixel-tail .pt-b1 {
  position: absolute;
  left: 3px;
  top: 0;
  width: 6px;
  height: 12px;
  background: var(--card-border, var(--border));
}

.pixel-tail .pt-b2 {
  position: absolute;
  left: 0;
  top: 3px;
  width: 3px;
  height: 6px;
  background: var(--card-border, var(--border));
}

.pixel-tail .pt-f1 {
  position: absolute;
  left: 6px;
  top: 3px;
  width: 6px;
  height: 6px;
  background: var(--card-bg, var(--surface));
}

.pixel-tail .pt-f2 {
  position: absolute;
  left: 3px;
  top: 4.5px;
  width: 3px;
  height: 3px;
  background: var(--card-bg, var(--surface));
}

.pixel-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 44px;
  padding: 10px 14px;
  background: var(--surface-elev);
  border: 2px solid var(--border);
  box-shadow: 2px 2px 0 var(--shadow-btn);
  margin-right: 2px;
  margin-bottom: 2px;
  font-size: 13px;
  font-weight: 700;
  text-transform: uppercase;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pixel-btn:active:not(:disabled),
.pixel-btn.is-pressed:not(:disabled) {
  filter: brightness(1.18);
  box-shadow: 1px 1px 0 var(--shadow-btn);
}

.pixel-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.pixel-btn.primary {
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

.pixel-btn.danger {
  background: var(--surface-elev);
  border-color: var(--crit);
  color: var(--crit);
}

.pixel-btn.danger-solid {
  background: var(--crit);
  border-color: var(--crit);
  color: var(--ink-dark);
}

.pixel-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--surface-elev);
  border: 2px solid rgba(var(--border-rgb), 0.55);
  color: var(--text-secondary);
  flex-shrink: 0;
}

.pixel-icon-btn:active,
.pixel-icon-btn.is-pressed,
.hub-tab.is-pressed,
.seg-btn.is-pressed,
.toggle-row.is-pressed {
  filter: brightness(1.18);
}

.pixel-icon-btn svg {
  display: block;
}

button svg,
button svg *,
.pixel-icon-btn svg,
.pixel-icon-btn svg * {
  pointer-events: none;
}

/* Crisp segmented retro pixel progress bar (PixelUi.kt:153-187) */
.pixel-pbar {
  display: flex;
  align-items: stretch;
  gap: 1.5px;
  padding: 2px;
  background: #070B13;
  border: 1px solid rgba(var(--border-rgb), 0.45);
  height: 9px;
  width: 100%;
}

.pixel-pbar-seg {
  flex: 1;
  background: var(--seg-col, var(--border));
  opacity: 0.12;
}

.pixel-pbar-seg.lit {
  opacity: 1;
}

/* iOS Install Banner (crisp 0px pixel-art style) */
.install-banner {
  position: relative;
  z-index: 45;
  flex-shrink: 0;
  margin: calc(var(--safe-top) + 6px) calc(var(--safe-right) + 14px) 0 calc(var(--safe-left) + 14px);
  padding: 7px 10px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  font-weight: 700;
  line-height: 1.3;
  color: var(--text-primary);
}

.install-banner .share-ic {
  width: 18px;
  height: 18px;
  flex-shrink: 0;
  color: var(--border);
}

.install-banner .install-text {
  flex: 1;
}

.install-banner .install-close {
  width: 40px;
  height: 40px;
  position: relative;
  touch-action: none;
}

.install-banner .install-close::after {
  content: "";
  position: absolute;
  inset: -4px;
}

/* ==== Display Screen Container (safe-area + burn-in micro-shift) ==== */
#displayContent {
  position: relative;
  z-index: 1;
  flex: 1;
  min-height: 0;
  width: 100%;
  padding: calc(var(--safe-top) + 10px) calc(var(--safe-right) + 14px) calc(var(--safe-bottom) + 10px) calc(var(--safe-left) + 14px);
  transition: transform 1400ms ease;
}

#rotRoot.has-install-banner #displayContent {
  padding-top: 6px;
}

#displayStage {
  width: 100%;
  height: 100%;
  position: relative;
}

/* ==== LANDSCAPE LAYOUT (effW > effH && effW >= 500) ==== */
#rotRoot.layout-landscape #displayStage {
  display: flex;
  flex-direction: row;
  align-items: stretch;
  gap: 12px;
}

#rotRoot.layout-landscape #petPane {
  flex: 1.05;
  min-width: 0;
  height: 100%;
  position: relative;
}

#rotRoot.layout-landscape #rightPane {
  flex: 1.0;
  min-width: 0;
  height: 100%;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
}

#rotRoot.layout-landscape #normalTop {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

#rotRoot.layout-landscape #normalTop::-webkit-scrollbar,
#rotRoot.layout-landscape #bubblesPane::-webkit-scrollbar,
#rotRoot.layout-portrait #bubblesPane::-webkit-scrollbar {
  width: 0;
  height: 0;
}

#rotRoot.layout-landscape #headerRow {
  display: flex;
  flex-direction: row;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
}

#rotRoot.layout-landscape #clockBlock {
  align-items: flex-end;
}

#rotRoot.layout-landscape #normalBottom {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 6px;
}

#rotRoot.layout-landscape #bubblesPane {
  flex: 1;
  min-height: 0;
  display: none;
  flex-direction: column;
  justify-content: flex-start;
  overflow-y: auto;
}

#rotRoot.layout-landscape #bubblesPane::before,
#rotRoot.layout-landscape #bubblesPane::after {
  content: "";
  flex: 1 0 0px;
}

#rotRoot.layout-landscape #displayContent.bubble-focus #normalTop,
#rotRoot.layout-landscape #displayContent.bubble-focus #volCard,
#rotRoot.layout-landscape #displayContent.bubble-focus #mediaCard {
  display: none !important;
}

#rotRoot.layout-landscape #displayContent.bubble-focus #bubblesPane {
  display: flex;
}

/* ==== PORTRAIT LAYOUT (!(effW > effH && effW >= 500)) ==== */
#rotRoot.layout-portrait #petPane {
  position: absolute;
  left: 0;
  right: 0;
  top: 50%;
  transform: translateY(-50%);
  height: max(48%, 200px);
  z-index: 1;
}

#rotRoot.layout-portrait #rightPane {
  position: absolute;
  inset: 0;
  z-index: 2;
  pointer-events: none;
  isolation: isolate;
  transform: translateZ(0);
  display: flex;
  flex-direction: column;
  justify-content: space-between;
}

#rotRoot.layout-portrait #normalTop {
  pointer-events: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  width: 100%;
}

#rotRoot.layout-portrait #headerRow {
  display: flex;
  flex-direction: row-reverse;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
}

#rotRoot.layout-portrait #clockBlock {
  align-items: flex-start;
}

#rotRoot.layout-portrait #normalBottom {
  pointer-events: auto;
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
}

#rotRoot.layout-portrait #bubblesPane {
  pointer-events: auto;
  display: none;
  flex-direction: column;
  max-height: 36%;
  overflow-y: auto;
  padding-top: 4px;
  width: 100%;
}

#rotRoot.layout-portrait #displayContent.bubble-focus #normalTop,
#rotRoot.layout-portrait #displayContent.bubble-focus #volCard,
#rotRoot.layout-portrait #displayContent.bubble-focus #mediaCard {
  display: none !important;
}

#rotRoot.layout-portrait #displayContent.bubble-focus #bubblesPane {
  display: flex;
}

/* ==== PetStageCanvas (constant size & position, zero frame!) ==== */
#petStage {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  touch-action: none;
  cursor: pointer;
}

#petCanvas {
  width: 100%;
  height: 100%;
  display: block;
  image-rendering: -moz-crisp-edges;
  image-rendering: -webkit-crisp-edges;
  image-rendering: pixelated;
  image-rendering: crisp-edges;
  transition: transform 100ms ease;
}

#petCanvas.tap-bounce {
  transform: scale(0.93);
}

#petCanvas.fly-to-pc {
  transition: transform 200ms cubic-bezier(0.2, 0.7, 0.3, 1), opacity 200ms ease;
  transform: translateY(-135%) scale(0.88, 1.16);
  opacity: 0;
}

#particleLayer {
  position: absolute;
  inset: 0;
  pointer-events: none;
  overflow: visible;
}

.float-particle {
  position: absolute;
  left: 50%;
  top: 50%;
  font-size: 18px;
  font-weight: 700;
  font-family: var(--font-mono);
  white-space: nowrap;
}

/* ==== PixelClockBlock (5x7 Bitmap Canvas + Optional Date) ==== */
#clockBlock {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
}

#clockCanvas {
  display: block;
  image-rendering: pixelated;
}

#clockDate {
  margin-top: 3px;
  font-size: 11.5px;
  font-weight: 700;
  letter-spacing: 1px;
  text-transform: uppercase;
  color: var(--text-muted);
  white-space: nowrap;
}

/* ==== PixelStatusTag & PixelOfflineTag ==== */
.status-tag {
  padding: 4px 8px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  min-width: 0;
}

.status-tag-dot {
  width: 7px;
  height: 7px;
  flex-shrink: 0;
  background: var(--good);
}

.status-tag-text {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.status-tag.offline {
  --card-border: var(--warn);
}

.status-tag.offline .status-tag-dot {
  background: var(--warn);
}

.status-tag.offline .status-tag-text {
  color: var(--warn);
}

/* ==== Non-Blocking Rest Timer Banner (separated from bubble-focus!) ==== */
.rest-banner {
  --card-border: var(--good);
  padding: 6px 8px 6px 12px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  width: calc(100% - 2px);
}

.rest-banner-text {
  flex: 1;
  min-width: 0;
  color: var(--good);
  font-size: 13.5px;
  font-weight: 700;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.rest-banner-close {
  width: 36px;
  height: 36px;
  position: relative;
  border-color: var(--good);
  color: var(--good);
  touch-action: none;
}

.rest-banner-close::after {
  content: "";
  position: absolute;
  inset: -5px;
}

/* ==== PixelSysMonitorCard ==== */
#hudCard {
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 5px;
  width: calc(100% - 3px);
}

.hud-row {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
}

.hud-label {
  width: 30px;
  flex-shrink: 0;
  font-size: 10.5px;
  font-weight: 700;
  color: var(--text-muted);
}

.hud-bar-slot {
  flex: 1;
  min-width: 0;
}

.hud-val {
  font-size: 11px;
  font-weight: 700;
  white-space: nowrap;
  color: var(--text-primary);
}

/* ==== PixelMiniPlayerCard ==== */
#mediaCard {
  padding: 9px 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: calc(100% - 3px);
}

.media-top {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.eq-bars {
  display: flex;
  align-items: flex-end;
  gap: 2px;
  height: 22px;
  flex-shrink: 0;
}

.eq-bar {
  width: 4px;
  height: 4px;
  background: var(--border);
}

.eq-bars.paused .eq-bar {
  background: var(--text-muted);
  opacity: 0.35;
}

.media-meta {
  flex: 1;
  min-width: 0;
}

.media-title {
  font-size: 12.5px;
  font-weight: 700;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.media-artist {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.media-ctrls {
  display: flex;
  gap: 6px;
  width: 100%;
}

.media-btn {
  height: 46px;
  flex: 1;
  border-color: rgba(var(--border-rgb), 0.65);
  color: var(--text-primary);
  touch-action: none;
}

.media-btn.play {
  flex: 1.3;
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

/* ==== PixelVolumeCard ==== */
#volCard {
  padding: 6px 8px;
  --card-border: rgba(var(--border-rgb), 0.85);
  width: calc(100% - 3px);
}

.vol-inner {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
}

#btnMute {
  width: 44px;
  height: 44px;
  color: var(--text-primary);
  border-color: rgba(var(--border-rgb), 0.55);
  touch-action: none;
}

#btnMute.muted {
  background: var(--crit);
  border-color: var(--crit);
  color: #FFFFFF;
}

#volTrack {
  flex: 1;
  height: 38px;
  position: relative;
  touch-action: none;
  cursor: pointer;
}

#volCanvas {
  width: 100%;
  height: 100%;
  display: block;
}

#volPct {
  width: 38px;
  flex-shrink: 0;
  text-align: right;
  font-size: 11.5px;
  font-weight: 700;
  color: var(--text-primary);
  white-space: nowrap;
}

#volPct.muted {
  color: var(--crit);
}

/* ==== PixelQuickDock ==== */
#quickDock {
  padding: 6px;
  --card-border: rgba(var(--border-rgb), 0.8);
  width: calc(100% - 3px);
}

.dock-row {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
}

#rotRoot.layout-landscape .dock-row {
  gap: 5px;
}

.dock-btn {
  flex: 1;
  min-width: 0;
  height: 48px;
  background: var(--surface-elev);
  border: 2px solid rgba(var(--border-rgb), 0.45);
  color: var(--text-secondary);
  touch-action: none;
}

#rotRoot.layout-landscape .dock-btn {
  height: 44px;
}

.dock-btn svg {
  width: 24px;
  height: 24px;
}

#rotRoot.layout-landscape .dock-btn svg {
  width: 22px;
  height: 22px;
}

.dock-btn.active-border {
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

.dock-btn.active-crit {
  background: var(--crit);
  border-color: var(--crit);
  color: #FFFFFF;
}

.dock-btn.active-warn {
  background: var(--warn);
  border-color: var(--warn);
  color: var(--ink-dark);
}

.dock-btn.active-good {
  background: var(--good);
  border-color: var(--good);
  color: var(--ink-dark);
}

.dock-btn.settings-btn {
  border-color: rgba(var(--border-rgb), 0.65);
  color: var(--border);
}

/* ==== PixelBubbleStack ==== */
#bubblesStack {
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
}

.bubble-card {
  padding: 10px 12px;
  width: calc(100% - 3px);
}

.bubble-card.tail-left {
  width: calc(100% - 13px);
}

.bubble-rest-text {
  text-align: center;
  color: var(--good);
  font-size: 14px;
  font-weight: 700;
}

.bubble-head {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
}

.bubble-badge {
  padding: 2px 6px;
  font-size: 10px;
  font-weight: 700;
  text-transform: uppercase;
  border: 1px solid currentColor;
  flex-shrink: 0;
}

.bubble-title {
  flex: 1;
  min-width: 0;
  font-size: 13px;
  font-weight: 700;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.bubble-spacer {
  flex: 1;
}

.bubble-mini-btns {
  display: flex;
  gap: 6px;
  flex-shrink: 0;
}

.bubble-mini-btn {
  width: 44px;
  height: 44px;
  position: relative;
  background: var(--surface-elev);
  touch-action: none;
}

.bubble-close-btn::after {
  content: "";
  position: absolute;
  inset: -6px;
}

.bubble-body-row {
  display: flex;
  align-items: center;
  gap: 7px;
  margin-top: 5px;
}

.bubble-compact-row {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
}

.bubble-swatch {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  border: 1.5px solid currentColor;
}

.bubble-text {
  flex: 1;
  min-width: 0;
  font-size: 13.5px;
  line-height: 18px;
  white-space: pre-wrap;
  word-break: break-word;
  display: -webkit-box;
  -webkit-line-clamp: 4;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.bubble-compact-row .bubble-text {
  font-size: 14px;
  line-height: 19px;
}

.bubble-actions {
  display: flex;
  gap: 8px;
  margin-top: 8px;
  width: 100%;
}

.bubble-actions .pixel-btn {
  flex: 1;
  min-width: 0;
  touch-action: none;
}

/* ==== Night Dim Overlay ==== */
#nightDimOverlay {
  position: absolute;
  inset: 0;
  z-index: 30;
  background: #000000;
  opacity: 0;
  pointer-events: none;
  transition: opacity 700ms ease;
}

/* ==== Pixel Bottom Sheets (HubSheet & SettingsSheet, 0px corners, 3px top bar) ==== */
.sheet-scrim {
  position: absolute;
  inset: 0;
  z-index: 50;
  background: rgba(0, 0, 0, 0.68);
  display: flex;
  align-items: flex-end;
  justify-content: center;
  padding-top: var(--safe-top);
  opacity: 0;
  pointer-events: none;
  touch-action: manipulation;
  transition: opacity 180ms ease;
}

.sheet-scrim.open {
  opacity: 1;
  pointer-events: auto;
}

.pixel-sheet {
  width: 100%;
  max-width: 680px;
  max-height: calc(100% - 8px);
  background: var(--surface);
  color: var(--text-primary);
  border-top: 3px solid var(--border);
  display: flex;
  flex-direction: column;
  transform: translateY(100%);
  transition: transform 220ms ease-out;
}

.sheet-scrim.open .pixel-sheet {
  transform: translateY(0);
}

.sheet-inner {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
  padding: 12px calc(var(--safe-right) + 16px) calc(var(--safe-bottom) + 16px) calc(var(--safe-left) + 16px);
  gap: 10px;
}

.sheet-header {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.sheet-title {
  flex: 1;
  font-size: 16px;
  font-weight: 700;
  letter-spacing: 1px;
  text-transform: uppercase;
  color: var(--border);
  margin: 0;
}

.sheet-close-btn {
  width: 44px;
  height: 44px;
  color: var(--text-primary);
  border-color: rgba(var(--border-rgb), 0.65);
  touch-action: none;
}

.sheet-clear-btn {
  min-height: 44px;
  padding: 6px 12px;
  font-size: 12px;
  touch-action: none;
}

.sheet-scroll {
  flex: 1;
  min-height: 180px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-bottom: 4px;
}

/* Hub 4 Equal Square Tabs */
.hub-tabs {
  display: flex;
  gap: 6px;
  flex-shrink: 0;
  width: 100%;
}

.hub-tab {
  flex: 1;
  min-width: 0;
  height: 44px;
  padding: 0 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--surface-elev);
  border: 2px solid rgba(var(--border-rgb), 0.45);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 700;
  text-transform: uppercase;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  touch-action: none;
}

.hub-tab.active {
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

.hub-empty {
  height: 150px;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12.5px;
  color: var(--text-muted);
  text-align: center;
}

.hub-item-card {
  padding: 9px 12px;
  --card-bg: var(--surface-elev);
  --card-border: rgba(var(--border-rgb), 0.65);
  width: calc(100% - 2px);
  touch-action: manipulation;
}

.hub-item-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.hub-item-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.hub-item-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 10.5px;
}

.hub-app {
  font-weight: 700;
  color: var(--border);
  text-transform: uppercase;
}

.hub-time {
  color: var(--text-muted);
}

.hub-item-title {
  font-size: 12.5px;
  font-weight: 700;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.hub-item-body {
  font-size: 12px;
  color: var(--text-secondary);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}

.hub-clip-text {
  font-size: 12px;
  color: var(--text-primary);
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
  white-space: pre-wrap;
}

.hub-img-tag {
  display: inline-block;
  margin-right: 6px;
  padding: 1px 5px;
  font-size: 10px;
  font-weight: 700;
  background: rgba(var(--border-rgb), 0.18);
  border: 1px solid var(--border);
  color: var(--border);
}

.hub-copy-btn {
  width: 44px;
  height: 44px;
  background: var(--surface);
  border-color: rgba(var(--border-rgb), 0.55);
  touch-action: none;
}

.stat-tiles-row {
  display: flex;
  gap: 8px;
  width: 100%;
}

.stat-tile {
  padding: 8px 10px;
  --card-bg: var(--surface-elev);
  --card-border: rgba(var(--border-rgb), 0.6);
  min-width: 0;
}

.stat-tile-lbl {
  font-size: 10px;
  font-weight: 700;
  color: var(--text-muted);
  text-transform: uppercase;
  white-space: nowrap;
}

.stat-tile-val {
  margin-top: 4px;
  font-size: 15px;
  font-weight: 700;
  white-space: nowrap;
}

.hub-list-box {
  width: 100%;
  background: var(--surface-elev);
  border: 1px solid rgba(var(--border-rgb), 0.42);
  padding: 8px 10px;
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

/* Settings Sheet Controls (SettingsSheet.kt) */
.section-lbl {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.8px;
  text-transform: uppercase;
  color: var(--border);
}

.seg-row {
  display: flex;
  gap: 6px;
  width: 100%;
}

.seg-btn {
  flex: 1;
  min-width: 0;
  height: 44px;
  padding: 0 4px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--surface-elev);
  border: 2px solid rgba(var(--border-rgb), 0.45);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 700;
  text-transform: uppercase;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  touch-action: manipulation;
}

.seg-btn.active {
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

.scale-row {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
}

.scale-step-btn {
  width: 56px;
  min-height: 44px;
  font-size: 18px;
  padding: 0;
  flex-shrink: 0;
}

.toggle-row {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  background: var(--surface-elev);
  border: 1.5px solid rgba(var(--border-rgb), 0.4);
  padding: 12px;
  cursor: pointer;
  touch-action: manipulation;
}

.toggle-row-text {
  flex: 1;
  min-width: 0;
}

.toggle-row-title {
  font-size: 13.5px;
  font-weight: 700;
  color: var(--text-primary);
}

.toggle-row-sub {
  font-size: 11.5px;
  color: var(--text-muted);
  margin-top: 2px;
}

.toggle-pill {
  width: 62px;
  height: 34px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  font-weight: 700;
  background: var(--surface);
  border: 2px solid var(--text-muted);
  color: var(--text-muted);
}

.toggle-pill.on {
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

.pc-info-card {
  padding: 12px;
  --card-bg: var(--surface-elev);
  --card-border: rgba(var(--border-rgb), 0.7);
  width: calc(100% - 2px);
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.pc-info-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.pc-info-name {
  font-size: 14px;
  font-weight: 700;
  color: var(--text-primary);
}

.pc-info-stat {
  font-size: 11px;
  font-weight: 700;
}

.pc-info-btns {
  display: flex;
  gap: 8px;
  width: 100%;
}

.pc-info-btns .pixel-btn {
  flex: 1;
  background: var(--surface);
}

/* ==== Connect / Pairing Screen (ConnectScreen.kt aesthetic) ==== */
#pairOverlay {
  position: absolute;
  inset: 0;
  z-index: 60;
  background: var(--bg);
  overflow-y: auto;
  padding: calc(var(--safe-top) + 16px) calc(var(--safe-right) + 18px) calc(var(--safe-bottom) + 20px) calc(var(--safe-left) + 18px);
  display: flex;
  flex-direction: column;
  align-items: center;
}

.connect-col {
  width: 100%;
  max-width: 460px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  position: relative;
}

.connect-top-rot {
  position: absolute;
  top: 0;
  right: 0;
  width: 44px;
  height: 44px;
  border-color: rgba(var(--border-rgb), 0.65);
  color: var(--border);
  touch-action: none;
}

.connect-top-rot.active {
  background: var(--border);
  border-color: var(--border);
  color: var(--ink-dark);
}

.connect-badge {
  padding: 12px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--border);
}

.connect-title {
  margin: 0;
  font-size: 20px;
  font-weight: 700;
  letter-spacing: 1.5px;
  color: var(--text-primary);
  text-align: center;
}

.connect-sub {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
  text-align: center;
  line-height: 1.4;
}

.connect-host-card {
  width: calc(100% - 3px);
  padding: 10px 12px;
  display: flex;
  align-items: center;
  gap: 10px;
}

.connect-host-dot {
  width: 9px;
  height: 9px;
  flex-shrink: 0;
  background: var(--good);
}

.connect-host-text {
  flex: 1;
  min-width: 0;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.connect-host-tag {
  font-size: 11px;
  font-weight: 700;
  color: var(--border);
}

.connect-status-card {
  width: calc(100% - 3px);
  padding: 10px 12px;
  font-size: 12px;
  font-weight: 700;
}

.connect-status-card.err {
  --card-border: var(--crit);
  color: var(--crit);
}

.pin-card {
  width: calc(100% - 3px);
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.pin-slots {
  display: flex;
  gap: 6px;
  justify-content: center;
  width: 100%;
  cursor: text;
}

.pin-slot {
  flex: 1;
  max-width: 54px;
  height: 50px;
  background: #070B13;
  border: 2px solid rgba(var(--border-rgb), 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 24px;
  font-weight: 700;
  color: #F1F5F9;
}

.pin-slot.filled,
.pin-slot.active {
  border-color: var(--border);
}

.pin-hidden-input {
  position: absolute;
  opacity: 0;
  width: 1px;
  height: 1px;
  pointer-events: none;
}

.keypad {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
  width: 100%;
}

.keypad .pixel-btn {
  min-height: 46px;
  font-size: 18px;
  padding: 0;
  border-color: rgba(var(--border-rgb), 0.6);
  touch-action: none;
}

#btnPinGo {
  touch-action: none;
}

.keypad .pixel-btn.key-fn {
  font-size: 14px;
  color: var(--text-muted);
}

/* ==== Crisp Pixel Toast ==== */
#toast {
  position: absolute;
  left: 50%;
  bottom: calc(var(--safe-bottom) + 66px);
  transform: translateX(-50%) translateY(10px);
  z-index: 80;
  padding: 8px 14px;
  background: var(--surface);
  border: 2px solid var(--border);
  box-shadow: 3px 3px 0 var(--shadow-card);
  color: var(--text-primary);
  font-size: 12px;
  font-weight: 700;
  text-transform: uppercase;
  white-space: nowrap;
  opacity: 0;
  pointer-events: none;
  transition: opacity 160ms ease, transform 160ms ease;
}

#toast.show {
  opacity: 1;
  transform: translateX(-50%) translateY(0);
}

#noSleepVideo {
  position: fixed;
  width: 1px;
  height: 1px;
  opacity: 0.001;
  pointer-events: none;
  left: -10px;
  top: -10px;
}
</style>
</head>
<body>

<div id="rotRoot" class="layout-portrait">
  <!-- Crisp 0px iOS Add-to-Home-Screen Banner -->
  <div id="installBanner" class="pixel-card compact install-banner hidden" role="status">
    <svg class="share-ic" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="square" aria-hidden="true">
      <path d="M12 3v12"></path>
      <path d="M8 7l4-4 4 4"></path>
      <path d="M4 12v8h16v-8"></path>
    </svg>
    <span id="installText" class="install-text"></span>
    <button id="installClose" class="pixel-icon-btn install-close" type="button" aria-label="Close">
      <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"/></svg>
    </button>
  </div>

  <!-- Main Display Screen (Burn-in micro-shifted wrapper) -->
  <main id="displayContent">
    <div id="displayStage">
      <!-- Pet Pane: Constant size & position, never shifts when bubbles appear! -->
      <div id="petPane">
        <div id="petStage" role="button" tabindex="0">
          <canvas id="petCanvas"></canvas>
          <div id="particleLayer"></div>
        </div>
      </div>

      <!-- Right Pane (Landscape) / Top+Bottom Overlays (Portrait) -->
      <div id="rightPane">
        <!-- Bubble Focus Overlay -->
        <div id="bubblesPane">
          <div id="bubblesStack"></div>
        </div>

        <!-- Normal Top Area: Status/Offline + 5x7 Pixel Clock + PC Monitor (+ MiniPlayer in Landscape) -->
        <div id="normalTop">
          <div id="headerRow">
            <div id="statusTag" class="pixel-card compact status-tag">
              <span id="statusTagDot" class="status-tag-dot"></span>
              <span id="statusTagText" class="status-tag-text">PIXEL PAL</span>
            </div>

            <div id="clockBlock">
              <canvas id="clockCanvas"></canvas>
              <div id="clockDate"></div>
            </div>
          </div>

          <div id="restBanner" class="pixel-card compact rest-banner hidden" role="status">
            <span id="restBannerText" class="rest-banner-text"></span>
            <button id="restBannerClose" class="pixel-icon-btn rest-banner-close" type="button" aria-label="Close">
              <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor"><path d="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"/></svg>
            </button>
          </div>

          <div id="hudCard" class="pixel-card hidden"></div>

          <div id="mediaCard" class="pixel-card hidden">
            <div class="media-top">
              <div id="eqBars" class="eq-bars" aria-hidden="true">
                <div class="eq-bar"></div>
                <div class="eq-bar"></div>
                <div class="eq-bar"></div>
                <div class="eq-bar"></div>
                <div class="eq-bar"></div>
              </div>
              <div class="media-meta">
                <div id="mediaTitle" class="media-title"></div>
                <div id="mediaArtist" class="media-artist"></div>
              </div>
            </div>
            <div class="media-ctrls">
              <button id="btnMediaPrev" class="pixel-icon-btn media-btn" type="button" aria-label="Previous">
                <svg width="26" height="26" viewBox="0 0 24 24" fill="currentColor"><path d="M6 6h2v12H6zm3.5 6l8.5 6V6z"/></svg>
              </button>
              <button id="btnMediaPlay" class="pixel-icon-btn media-btn play" type="button" aria-label="Play / Pause"></button>
              <button id="btnMediaNext" class="pixel-icon-btn media-btn" type="button" aria-label="Next">
                <svg width="26" height="26" viewBox="0 0 24 24" fill="currentColor"><path d="M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z"/></svg>
              </button>
            </div>
          </div>
        </div>

        <!-- Normal Bottom Area: (+ MiniPlayer in Portrait) + Volume + Quick Dock -->
        <div id="normalBottom">
          <div id="volCard" class="pixel-card hidden">
            <div class="vol-inner">
              <button id="btnMute" class="pixel-icon-btn" type="button" aria-label="Mute"></button>
              <div id="volTrack" role="slider" aria-valuemin="0" aria-valuemax="100" aria-valuenow="50" tabindex="0">
                <canvas id="volCanvas"></canvas>
              </div>
              <span id="volPct">50%</span>
            </div>
          </div>

          <div id="quickDock" class="pixel-card">
            <div id="dockRowOnline" class="dock-row">
              <button id="btnHub" class="pixel-icon-btn dock-btn" type="button" aria-label="Pixel Hub">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M19 3H4.99c-1.11 0-1.98.89-1.98 2L3 19c0 1.1.88 2 1.99 2H19c1.1 0 2-.9 2-2V5c0-1.11-.9-2-2-2zm0 12h-4c0 1.66-1.35 3-3 3s-3-1.34-3-3H4.99V5H19v10z"/></svg>
              </button>
              <button id="btnDnd" class="pixel-icon-btn dock-btn" type="button" aria-label="DND">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm5 11H7v-2h10v2z"/></svg>
              </button>
              <button id="btnAway" class="pixel-icon-btn dock-btn" type="button" aria-label="Away">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M18.5 3H6c-1.1 0-2 .9-2 2v5.71c0 3.83 2.95 7.18 6.78 7.29 3.96.12 7.22-3.06 7.22-7v-1h.5c1.93 0 3.5-1.57 3.5-3.5S20.43 3 18.5 3zM16 5v3H6V5h10zm2.5 3H18V5h.5c.83 0 1.5.67 1.5 1.5S19.33 8 18.5 8zM4 19h16v2H4v-2z"/></svg>
              </button>
              <button id="btnResetBreak" class="pixel-icon-btn dock-btn" type="button" aria-label="Reset Break">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M12 5V2L8 6l4 4V7c3.31 0 6 2.69 6 6 0 2.97-2.17 5.43-5 5.91v2.02c3.95-.49 7-3.85 7-7.93 0-4.42-3.58-8-8-8zm-6 8c0-1.65.67-3.15 1.76-4.24L6.34 7.34C4.9 8.79 4 10.79 4 13c0 4.08 3.05 7.44 7 7.93v-2.02c-2.83-.48-5-2.94-5-5.91z"/></svg>
              </button>
              <button id="btnSysMon" class="pixel-icon-btn dock-btn" type="button" aria-label="PC Monitor">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M17 15h2v2h-2zm-1-2.5l-1.5 3-2.5-6-2 4H6v-2h2.7l1.8-3.6 2.5 6 1.5-3H18v2h-2zM20 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2zm0 14H4V6h16v12z"/></svg>
              </button>
              <button id="btnRotateDock" class="pixel-icon-btn dock-btn" type="button" aria-label="Rotate Screen">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M16.48 2.52c3.27 1.55 5.61 4.72 5.97 8.48h1.5C23.44 4.84 18.29 0 12 0l-.66.03 3.81 3.81 1.33-1.32zm-6.25-.77c-.59-.59-1.54-.59-2.12 0L1.75 8.11c-.59.59-.59 1.54 0 2.12l12.02 12.02c.59.59 1.54.59 2.12 0l6.36-6.36c.59-.59.59-1.54 0-2.12L10.23 1.75zm4.6 19.44L2.81 9.17l6.36-6.36 12.02 12.02-6.36 6.36zm-7.31.29C4.25 19.94 1.91 16.76 1.55 13H.05C.56 19.16 5.71 24 12 24l.66-.03-3.81-3.81-1.33 1.32z"/></svg>
              </button>
              <button id="btnSettings" class="pixel-icon-btn dock-btn settings-btn" type="button" aria-label="Settings">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z"/></svg>
              </button>
            </div>

            <div id="dockRowOffline" class="dock-row hidden">
              <button id="btnRotateOffline" class="pixel-icon-btn dock-btn" type="button" aria-label="Rotate Screen">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M16.48 2.52c3.27 1.55 5.61 4.72 5.97 8.48h1.5C23.44 4.84 18.29 0 12 0l-.66.03 3.81 3.81 1.33-1.32zm-6.25-.77c-.59-.59-1.54-.59-2.12 0L1.75 8.11c-.59.59-.59 1.54 0 2.12l12.02 12.02c.59.59 1.54.59 2.12 0l6.36-6.36c.59-.59.59-1.54 0-2.12L10.23 1.75zm4.6 19.44L2.81 9.17l6.36-6.36 12.02 12.02-6.36 6.36zm-7.31.29C4.25 19.94 1.91 16.76 1.55 13H.05C.56 19.16 5.71 24 12 24l.66-.03-3.81-3.81-1.33 1.32z"/></svg>
              </button>
              <button id="btnSettingsOffline" class="pixel-icon-btn dock-btn settings-btn" type="button" aria-label="Settings">
                <svg viewBox="0 0 24 24" fill="currentColor"><path d="M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z"/></svg>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </main>

  <!-- Night Dim Overlay -->
  <div id="nightDimOverlay"></div>

  <!-- 4-Tab Pixel Hub Bottom Sheet (HubSheet.kt) -->
  <div id="hubScrim" class="sheet-scrim">
    <div class="pixel-sheet" role="dialog" aria-modal="true">
      <div class="sheet-inner">
        <div class="sheet-header">
          <h2 class="sheet-title">PIXEL HUB</h2>
          <button id="btnHubClear" class="pixel-btn danger sheet-clear-btn hidden" type="button"></button>
          <button id="btnHubClose" class="pixel-icon-btn sheet-close-btn" type="button" aria-label="Close">
            <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"/></svg>
          </button>
        </div>

        <div class="hub-tabs">
          <button class="hub-tab active" type="button" data-tab="0" id="tabAlerts"></button>
          <button class="hub-tab" type="button" data-tab="1" id="tabClip"></button>
          <button class="hub-tab" type="button" data-tab="2" id="tabStats"></button>
          <button class="hub-tab" type="button" data-tab="3" id="tabType"></button>
        </div>

        <div id="hubBody" class="sheet-scroll"></div>
      </div>
    </div>
  </div>

  <!-- Display Settings Bottom Sheet (SettingsSheet.kt) -->
  <div id="settingsScrim" class="sheet-scrim">
    <div class="pixel-sheet" role="dialog" aria-modal="true">
      <div class="sheet-inner">
        <div class="sheet-header">
          <h2 id="settingsHeading" class="sheet-title"></h2>
          <button id="btnSettingsClose" class="pixel-icon-btn sheet-close-btn" type="button" aria-label="Close">
            <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"/></svg>
          </button>
        </div>
        <div id="settingsBody" class="sheet-scroll"></div>
      </div>
    </div>
  </div>

  <!-- Connect / Pairing Screen (ConnectScreen.kt aesthetic) -->
  <div id="pairOverlay" class="hidden">
    <div class="connect-col">
      <button id="btnRotateConnect" class="pixel-icon-btn connect-top-rot" type="button" aria-label="Rotate Screen">
        <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor"><path d="M16.48 2.52c3.27 1.55 5.61 4.72 5.97 8.48h1.5C23.44 4.84 18.29 0 12 0l-.66.03 3.81 3.81 1.33-1.32zm-6.25-.77c-.59-.59-1.54-.59-2.12 0L1.75 8.11c-.59.59-.59 1.54 0 2.12l12.02 12.02c.59.59 1.54.59 2.12 0l6.36-6.36c.59-.59.59-1.54 0-2.12L10.23 1.75zm4.6 19.44L2.81 9.17l6.36-6.36 12.02 12.02-6.36 6.36zm-7.31.29C4.25 19.94 1.91 16.76 1.55 13H.05C.56 19.16 5.71 24 12 24l.66-.03-3.81-3.81-1.33 1.32z"/></svg>
      </button>

      <div class="pixel-card connect-badge">
        <svg width="30" height="30" viewBox="0 0 24 24" fill="currentColor"><path d="M20 18c1.1 0 1.99-.9 1.99-2L22 6c0-1.1-.9-2-2-2H4c-1.1 0-2 .9-2 2v10c0 1.1.9 2 2 2H0v2h24v-2h-4zM4 6h16v10H4V6z"/></svg>
      </div>

      <h1 class="connect-title">PIXEL PAL DISPLAY</h1>
      <p id="pairSub" class="connect-sub"></p>

      <div class="pixel-card connect-host-card">
        <span class="connect-host-dot"></span>
        <span id="pairHost" class="connect-host-text"></span>
        <span class="connect-host-tag">[LAN]</span>
      </div>

      <div id="pairStatus" class="pixel-card connect-status-card hidden"></div>

      <div class="pixel-card pin-card">
        <div id="pinSlots" class="pin-slots" role="group" aria-label="PIN">
          <div class="pin-slot"></div>
          <div class="pin-slot"></div>
          <div class="pin-slot"></div>
          <div class="pin-slot"></div>
          <div class="pin-slot"></div>
          <div class="pin-slot"></div>
        </div>
        <input id="pinInput" class="pin-hidden-input" type="tel" inputmode="numeric" maxlength="6" autocomplete="one-time-code">

        <div class="keypad" id="keypad">
          <button class="pixel-btn" type="button" data-k="1">1</button>
          <button class="pixel-btn" type="button" data-k="2">2</button>
          <button class="pixel-btn" type="button" data-k="3">3</button>
          <button class="pixel-btn" type="button" data-k="4">4</button>
          <button class="pixel-btn" type="button" data-k="5">5</button>
          <button class="pixel-btn" type="button" data-k="6">6</button>
          <button class="pixel-btn" type="button" data-k="7">7</button>
          <button class="pixel-btn" type="button" data-k="8">8</button>
          <button class="pixel-btn" type="button" data-k="9">9</button>
          <button class="pixel-btn key-fn" type="button" data-k="back">&larr;</button>
          <button class="pixel-btn" type="button" data-k="0">0</button>
          <button class="pixel-btn key-fn" type="button" data-k="clear">&times;</button>
        </div>

        <button id="btnPinGo" class="pixel-btn primary" type="button" disabled></button>
      </div>
    </div>
  </div>

  <div id="toast"></div>
</div>

<video id="noSleepVideo" playsinline webkit-playsinline muted loop preload="none"></video>

<script>
(function () {
  "use strict";

  const LS_TOKEN = "pixelpal_pwa_token";
  const LS_PCNAME = "pixelpal_pwa_pcname";
  const LS_SLEEP_FRAME = "pixelpal_pwa_sleep_frame";
  const LS_SETTINGS = "pixelpal_pwa_settings";
  const LS_ROT = "pixelpal_pwa_rot";
  const LS_SOUND = "pixelpal_pwa_sound";
  const LS_INSTALL_DISMISSED = "pixelpal_pwa_install_dismissed";
  const DEVICE_NAME = "iPhone / iPad (PWA)";

  // Valid minimal 16x16 H.264 Baseline 1s black MP4 for iOS HTTP LAN NoSleep fallback.
  const NOSLEEP_MP4_B64 =
    "AAAAIGZ0eXBpc29tAAACAGlzb21pc28yYXZjMW1wNDEAAAJsbW9vdgAAAGxtdmhkAAAAAAAAAAAAAAAAAAAD6AAAA+gAAQAAAQAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgAAAfh0cmFrAAAAXHRraGQAAAADAAAAAAAAAAAAAAABAAAAAAAAA+gAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAABAAAAAQAAAAAAGUbWRpYQAAACBtZGhkAAAAAAAAAAAAAAAAAAAD6AAAA+hVxAAAAAAALWhkbHIAAAAAAAAAAHZpZGUAAAAAAAAAAAAAAABWaWRlb0hhbmRsZXIAAAABP21pbmYAAAAUdm1oZAAAAAEAAAAAAAAAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAP9zdGJsAAAAg3N0c2QAAAAAAAAAAQAAAHNhdmMxAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAABAAEABIAAAASAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAGP//AAAAHWF2Y0MBQsAK/+EABmdCwArdxAEABGjOOIAAAAAYc3R0cwAAAAAAAAABAAAAAQAAA+gAAAAUc3RzcwAAAAAAAAABAAAAAQAAABxzdHNjAAAAAAAAAAEAAAABAAAAAQAAAAEAAAAYc3RzegAAAAAAAAAAAAAAAQAAAYkAAAAUc3RjbwAAAAAAAAABAAAClAAAAZFtZGF0AAABhWW4SGgQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICA";

  // Exact 12-point AMOLED burn-in micro-shift pattern from DisplayScreen.kt
  const BURN_IN_STEPS = [
    [0, 0], [5, 2], [8, 5], [5, 8],
    [0, 6], [-5, 8], [-8, 5], [-5, 2],
    [-6, -3], [-3, -7], [3, -7], [6, -3],
  ];

  // Exact 5x7 crisp bitmap clock font from PixelUi.kt:190-351
  const PIXEL_DIGITS = {
    "0": [".###.", "#...#", "#..##", "#.#.#", "##..#", "#...#", ".###."],
    "1": ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
    "2": [".###.", "#...#", "....#", "..##.", ".#...", "#....", "#####"],
    "3": [".###.", "#...#", "....#", "..##.", "....#", "#...#", ".###."],
    "4": ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
    "5": ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
    "6": [".###.", "#....", "####.", "#...#", "#...#", "#...#", ".###."],
    "7": ["#####", "....#", "...#.", "..#..", ".#...", ".#...", ".#..."],
    "8": [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
    "9": [".###.", "#...#", "#...#", ".####", "....#", "...#.", ".##.."],
    ":": ["...", ".#.", ".#.", "...", ".#.", ".#.", "..."],
  };

  // Exact 4 palettes from Theme.kt
  const PALETTES = {
    AMOLED: {
      isDark: true,
      isAmoled: true,
      bg: "#000000",
      surface: "#101624",
      surfaceElevated: "#161F33",
      border: "#38BDF8",
      borderRgb: "56, 189, 248",
      textPrimary: "#F1F5F9",
      textSecondary: "#CBD5E1",
      textMuted: "#94A3B8",
      ok: "#38BDF8",
      warn: "#F59E0B",
      crit: "#EF4444",
      good: "#4ADE80",
    },
    GRAPHITE: {
      isDark: true,
      isAmoled: false,
      bg: "#0B101B",
      surface: "#101624",
      surfaceElevated: "#182235",
      border: "#38BDF8",
      borderRgb: "56, 189, 248",
      textPrimary: "#F1F5F9",
      textSecondary: "#CBD5E1",
      textMuted: "#94A3B8",
      ok: "#38BDF8",
      warn: "#F59E0B",
      crit: "#EE686F",
      good: "#4ADE80",
    },
    LIGHT: {
      isDark: false,
      isAmoled: false,
      bg: "#E8EEF5",
      surface: "#FFFFFF",
      surfaceElevated: "#F1F5F9",
      border: "#0284C7",
      borderRgb: "2, 132, 199",
      textPrimary: "#0F172A",
      textSecondary: "#334155",
      textMuted: "#64748B",
      ok: "#0284C7",
      warn: "#D97706",
      crit: "#DC2626",
      good: "#16A34A",
    },
  };

  const SVG = {
    copy: '<svg width="19" height="19" viewBox="0 0 24 24" fill="currentColor"><path d="M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z"/></svg>',
    check: '<svg width="19" height="19" viewBox="0 0 24 24" fill="currentColor"><path d="M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z"/></svg>',
    close: '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"/></svg>',
    openInNew: '<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M19 19H5V5h7V3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14c1.1 0 2-.9 2-2v-7h-2v7zM14 3v2h3.59l-9.83 9.83 1.41 1.41L19 6.41V10h2V3h-7z"/></svg>',
    play: '<svg width="28" height="28" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>',
    pause: '<svg width="28" height="28" viewBox="0 0 24 24" fill="currentColor"><path d="M6 19h4V5H6v14zm8-14v14h4V5h-4z"/></svg>',
    volOff: '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M16.5 12c0-1.77-1.02-3.29-2.5-4.03v2.21l2.45 2.45c.03-.2.05-.41.05-.63zm2.5 0c0 .94-.2 1.82-.54 2.64l1.51 1.51C20.63 14.91 21 13.5 21 12c0-4.28-2.99-7.86-7-8.77v2.06c2.89.86 5 3.54 5 6.71zM4.27 3L3 4.27 7.73 9H3v6h4l5 5v-6.73l4.25 4.25c-.67.52-1.42.93-2.25 1.18v2.06c1.38-.31 2.63-.95 3.69-1.81L19.73 21 21 19.73l-9-9L4.27 3zM12 4L9.91 6.09 12 8.18V4z"/></svg>',
    volDown: '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M18.5 12c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM5 9v6h4l5 5V4L9 9H5z"/></svg>',
    volUp: '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z"/></svg>',
  };

  const $ = (id) => document.getElementById(id);

  function lsGet(k) {
    try { return localStorage.getItem(k); } catch (_) { return null; }
  }
  function lsSet(k, v) {
    try { localStorage.setItem(k, v); } catch (_) {}
  }
  function lsRemove(k) {
    try { localStorage.removeItem(k); } catch (_) {}
  }

  // ---- Persisted Local Display Settings ----
  function loadLocalSettings() {
    const def = {
      bgMode: "AMOLED",
      petScale: 1.0,
      showClock: true,
      showDate: true,
      showSysMonitor: true,
      burnInProtection: true,
      nightDim: true,
    };
    try {
      const raw = JSON.parse(lsGet(LS_SETTINGS) || "{}");
      if (raw && typeof raw === "object") {
        if (["AMOLED", "GRAPHITE", "LIGHT", "FOLLOW_PC"].includes(raw.bgMode)) def.bgMode = raw.bgMode;
        if (typeof raw.petScale === "number") def.petScale = Math.max(0.7, Math.min(1.5, Math.round(raw.petScale * 10) / 10));
        if (typeof raw.showClock === "boolean") def.showClock = raw.showClock;
        if (typeof raw.showDate === "boolean") def.showDate = raw.showDate;
        if (typeof raw.showSysMonitor === "boolean") def.showSysMonitor = raw.showSysMonitor;
        if (typeof raw.burnInProtection === "boolean") def.burnInProtection = raw.burnInProtection;
        if (typeof raw.nightDim === "boolean") def.nightDim = raw.nightDim;
      }
    } catch (_) {}
    return def;
  }

  function saveLocalSettings() {
    lsSet(LS_SETTINGS, JSON.stringify(localSettings));
  }

  let localSettings = loadLocalSettings();
  let lang = (navigator.language || "").toLowerCase().startsWith("en") ? "en" : "ru";
  let pcName = lsGet(LS_PCNAME) || "Pixel Pal";
  let savedToken = lsGet(LS_TOKEN) || "";
  let pendingPin = "";
  let pinDraft = "";
  let ws = null;
  let wsStatus = "disconnected"; // disconnected | connecting | connected | auth_err
  let reconnectDelay = 1000;
  let reconnectTimer = null;
  let pingTimer = null;
  let shouldReconnect = false;
  let remoteState = null;
  let remoteHub = null;
  let activeHubTab = 0; // 0=Alerts, 1=Clip, 2=Stats, 3=Type
  let hubOpen = false;
  let settingsOpen = false;
  let pwaSoundEnabled = lsGet(LS_SOUND) !== "0";
  let keepAwakeEnabled = false;
  let keepAwakeSeq = 0;
  let wakeLockSentinel = null;
  let usePureInflate = (typeof DecompressionStream === "undefined");
  let frameSeq = 0;
  let lastRenderedSeq = 0;
  let lastSleepCacheAt = 0;
  let burnInStep = 0;
  let wakeBrightUntil = 0;
  let toastTimer = null;

  // Signature-diff caches (0 DOM churn during active touches!)
  let lastThemeKey = "";
  let lastBubblesSig = "";
  let lastRestSig = "";
  let restBannerDismissedSession = false;
  let lastHudSig = "";
  let lastHubSig = "";
  let lastSettingsSig = "";
  let lastLangApplied = "";
  let remoteStateSeq = 0;
  let optimisticDismissed = []; // [{ sig, targetIndex, stateSeq, remaining, exp, prevCount }]
  const optimisticCopied = new Map(); // sig -> until
  let optimisticPruneTimer = null;
  let flyOutTimer = null;
  let dropInDelayTimer = null;
  let dropInRaf = 0;

  // Forced screen rotation bypassing iOS Portrait Orientation Lock (0, 90, -90)
  let forcedRot = parseInt(lsGet(LS_ROT) || "0", 10);
  if (forcedRot !== 90 && forcedRot !== -90) forcedRot = 0;
  let effectiveRot = 0;
  let isLandscape = false;

  // Volume drag + 400ms hold state (matching PixelVolumeCard in DisplayScreen.kt)
  let volDragging = false;
  let volDragLevel = 50;
  let volHoldUntil = 0;
  let volLastSentMs = 0;
  let volLastSentVal = -1;
  let volHoldTimer = null;

  // Offscreen sprite source canvas + visible PetStage canvas
  const petSrcCanvas = document.createElement("canvas");
  petSrcCanvas.width = 180;
  petSrcCanvas.height = 158;
  const petSrcCtx = petSrcCanvas.getContext("2d");
  petSrcCtx.imageSmoothingEnabled = false;
  let petImgData = null;
  let hasPetFrame = false;

  const petCanvas = $("petCanvas");
  const petCtx = petCanvas.getContext("2d");
  const clockCanvas = $("clockCanvas");
  const clockCtx = clockCanvas.getContext("2d");
  const volCanvas = $("volCanvas");
  const volCtx = volCanvas.getContext("2d");

  // ---- Localization ----
  function t(ru, en) {
    return lang === "en" ? en : ru;
  }

  // ---- Active Theme Resolution (Theme.kt) ----
  function getPalette() {
    let mode = localSettings.bgMode;
    if (mode === "FOLLOW_PC") {
      const pcDark = !remoteState || remoteState.pcDarkTheme !== false;
      mode = pcDark ? "GRAPHITE" : "LIGHT";
    }
    return PALETTES[mode] || PALETTES.AMOLED;
  }

  function parseHexRgb(hex, fallback) {
    if (typeof hex === "string") {
      const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
      if (m) {
        const n = parseInt(m[1], 16);
        return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
      }
    }
    return fallback;
  }

  // ---- Fast Rotation-Safe Tap Helper (zero 300ms / scroll-cancel drop under ±90°!) ----
  let lastPointerTap = { at: 0, x: 0, y: 0 };

  document.addEventListener("click", (e) => {
    if (e.detail === 0) return;
    const tEl = e.target && e.target.nodeType === 1 ? e.target : (e.target && e.target.parentElement);
    if (tEl && tEl.closest && tEl.closest("input, textarea, select, label")) return;
    if (
      Date.now() - lastPointerTap.at < 400 &&
      Math.hypot(e.clientX - lastPointerTap.x, e.clientY - lastPointerTap.y) < 36
    ) {
      e.preventDefault();
      e.stopPropagation();
    }
  }, true);

  function bindTap(el, handler, opts) {
    if (!el) return;
    const TAP_SLOP = 18;
    const stop = !!(opts && opts.stopPropagation);
    const selfOnly = !!(opts && opts.selfOnly);
    let activePid = null;
    let startX = 0;
    let startY = 0;
    let moved = false;
    let lastTapAt = 0;

    function clearPress() {
      activePid = null;
      el.classList.remove("is-pressed");
    }

    function invoke(e) {
      if (el.disabled) return;
      unlockAudio();
      wakeDisplayBrightness();
      handler(e);
    }

    el.addEventListener("pointerdown", (e) => {
      if (el.disabled) return;
      if (e.pointerType === "mouse" && e.button !== 0) return;
      if (selfOnly && e.target !== el) return;
      if (activePid !== null) return;
      if (stop) e.stopPropagation();
      activePid = e.pointerId;
      startX = e.clientX;
      startY = e.clientY;
      moved = false;
      el.classList.add("is-pressed");
    });

    el.addEventListener("pointermove", (e) => {
      if (activePid !== null && e.pointerId !== activePid) return;
      if (activePid !== e.pointerId || moved) return;
      if (Math.hypot(e.clientX - startX, e.clientY - startY) > TAP_SLOP) {
        moved = true;
        clearPress();
      }
    });

    el.addEventListener("pointerup", (e) => {
      if (activePid !== null && e.pointerId !== activePid) return;
      if (activePid !== e.pointerId) return;
      const wasMoved = moved || Math.hypot(e.clientX - startX, e.clientY - startY) > TAP_SLOP;
      clearPress();
      if (wasMoved || el.disabled) return;
      if (selfOnly && e.target !== el) return;
      if (stop) e.stopPropagation();
      const now = Date.now();
      lastTapAt = now;
      lastPointerTap = { at: now, x: e.clientX, y: e.clientY };
      invoke(e);
    });

    el.addEventListener("pointercancel", (e) => {
      if (activePid === e.pointerId) clearPress();
    });

    el.addEventListener("pointerleave", (e) => {
      if (activePid !== e.pointerId) return;
      if (Math.hypot(e.clientX - startX, e.clientY - startY) > TAP_SLOP) {
        moved = true;
        clearPress();
      }
    });

    el.addEventListener("lostpointercapture", clearPress);

    // Keyboard & VoiceOver fallback (deduped against immediate pointerup tap)
    el.addEventListener("click", (e) => {
      if (selfOnly && e.target !== el) return;
      if (stop) e.stopPropagation();
      if (Date.now() - lastTapAt < 500) {
        e.preventDefault();
        return;
      }
      invoke(e);
    });
  }

  function applyTheme(redrawCanvases) {
    const p = getPalette();
    const themeKey = p.bg + "|" + p.border + "|" + p.surface + "|" + p.textPrimary;
    if (themeKey === lastThemeKey) return false;
    lastThemeKey = themeKey;
    const s = document.documentElement.style;
    s.setProperty("--bg", p.bg);
    s.setProperty("--surface", p.surface);
    s.setProperty("--surface-elev", p.surfaceElevated);
    s.setProperty("--border", p.border);
    s.setProperty("--border-rgb", p.borderRgb);
    s.setProperty("--text-primary", p.textPrimary);
    s.setProperty("--text-secondary", p.textSecondary);
    s.setProperty("--text-muted", p.textMuted);
    s.setProperty("--ok", p.ok);
    s.setProperty("--warn", p.warn);
    s.setProperty("--crit", p.crit);
    s.setProperty("--good", p.good);
    document.documentElement.style.background = p.bg;
    document.body.style.background = p.bg;
    const meta = $("metaThemeColor");
    if (meta) meta.setAttribute("content", p.bg);
    if (redrawCanvases !== false) {
      drawClock();
      drawPetStage();
      drawVolumeCanvas();
    }
    return true;
  }

  // ---- Toast ----
  function showToast(msg) {
    const el = $("toast");
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.remove("show"), 1900);
  }

  // ---- Clipboard Helper (works over HTTP LAN on iOS Safari) ----
  function copyTextLocal(text, silent) {
    if (!text) return;
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(
        () => { if (!silent) showToast(t("СКОПИРОВАНО", "COPIED")); },
        () => copyFallback(text, silent)
      );
    } else {
      copyFallback(text, silent);
    }
  }

  function copyFallback(text, silent) {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.left = "-9999px";
      document.body.appendChild(ta);
      ta.select();
      ta.setSelectionRange(0, text.length);
      document.execCommand("copy");
      document.body.removeChild(ta);
      if (!silent) showToast(t("СКОПИРОВАНО", "COPIED"));
    } catch (_) {}
  }

  // ---- Pure-JS RFC-1950 Zlib / RFC-1951 DEFLATE Inflate Fallback ----
  const CL_ORDER = new Uint8Array([16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]);
  const LEN_BASE = new Uint16Array([
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
    35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258
  ]);
  const LEN_EXTRA = new Uint8Array([
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
    3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0
  ]);
  const DIST_BASE = new Uint16Array([
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
    257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577
  ]);
  const DIST_EXTRA = new Uint8Array([
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
    7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13
  ]);

  function buildHuffman(lengths, offset, count) {
    const counts = new Int32Array(16);
    for (let i = 0; i < count; i++) {
      const l = lengths[offset + i];
      if (l > 15) throw new Error("huffman len");
      counts[l]++;
    }
    counts[0] = 0;
    let left = 1;
    const offs = new Int32Array(16);
    let total = 0;
    for (let len = 1; len <= 15; len++) {
      left <<= 1;
      left -= counts[len];
      if (left < 0) throw new Error("huffman oversubscribed");
      offs[len] = total;
      total += counts[len];
    }
    const syms = new Uint16Array(total);
    for (let i = 0; i < count; i++) {
      const l = lengths[offset + i];
      if (l !== 0) syms[offs[l]++] = i;
    }
    return { counts, syms };
  }

  const FIXED_LIT = (() => {
    const l = new Uint8Array(288);
    l.fill(8, 0, 144);
    l.fill(9, 144, 256);
    l.fill(7, 256, 280);
    l.fill(8, 280, 288);
    return buildHuffman(l, 0, 288);
  })();

  const FIXED_DIST = (() => {
    const l = new Uint8Array(32);
    l.fill(5);
    return buildHuffman(l, 0, 32);
  })();

  function inflateZlibPure(src, expectedHint) {
    const MAX_OUT = 256 * 1024;
    if (src.length < 6) throw new Error("zlib short");
    const cmf = src[0];
    const flg = src[1];
    if ((cmf & 0x0f) !== 8 || (((cmf << 8) | flg) % 31) !== 0) {
      throw new Error("zlib header");
    }
    if ((flg & 0x20) !== 0) {
      throw new Error("zlib fdict");
    }
    let pos = 2;
    let bitBuf = 0;
    let bitCnt = 0;

    function getBits(n) {
      while (bitCnt < n) {
        if (pos >= src.length) throw new Error("deflate eof");
        bitBuf |= src[pos++] << bitCnt;
        bitCnt += 8;
      }
      const v = bitBuf & ((1 << n) - 1);
      bitBuf >>>= n;
      bitCnt -= n;
      return v;
    }

    function decodeSym(tree) {
      let code = 0;
      let first = 0;
      let index = 0;
      const counts = tree.counts;
      const syms = tree.syms;
      for (let len = 1; len <= 15; len++) {
        if (bitCnt === 0) {
          if (pos >= src.length) throw new Error("deflate eof");
          bitBuf = src[pos++];
          bitCnt = 8;
        }
        code |= bitBuf & 1;
        bitBuf >>>= 1;
        bitCnt--;
        const c = counts[len];
        if (code - c < first) return syms[index + (code - first)];
        index += c;
        first = (first + c) << 1;
        code <<= 1;
      }
      throw new Error("deflate huffman");
    }

    let out = new Uint8Array(Math.min(MAX_OUT, expectedHint > 0 ? expectedHint : 114688));
    let outLen = 0;

    function ensure(extra) {
      if (outLen + extra > MAX_OUT) throw new Error("deflate max size");
      if (outLen + extra <= out.length) return;
      let cap = out.length;
      while (cap < outLen + extra) cap = Math.min(MAX_OUT, Math.max(cap * 2, 4096));
      const next = new Uint8Array(cap);
      next.set(out.subarray(0, outLen));
      out = next;
    }

    let bfinal = 0;
    while (!bfinal) {
      bfinal = getBits(1);
      const btype = getBits(2);
      if (btype === 0) {
        const drop = bitCnt & 7;
        bitBuf >>>= drop;
        bitCnt -= drop;
        pos -= (bitCnt >> 3);
        bitBuf = 0;
        bitCnt = 0;
        if (pos + 4 > src.length) throw new Error("stored eof");
        const len = src[pos] | (src[pos + 1] << 8);
        const nlen = src[pos + 2] | (src[pos + 3] << 8);
        pos += 4;
        if ((len ^ 0xffff) !== nlen || pos + len > src.length) {
          throw new Error("stored len");
        }
        ensure(len);
        out.set(src.subarray(pos, pos + len), outLen);
        outLen += len;
        pos += len;
      } else if (btype === 1 || btype === 2) {
        let litTree = FIXED_LIT;
        let distTree = FIXED_DIST;
        if (btype === 2) {
          const hlit = getBits(5) + 257;
          const hdist = getBits(5) + 1;
          const hclen = getBits(4) + 4;
          const clens = new Uint8Array(19);
          for (let i = 0; i < hclen; i++) clens[CL_ORDER[i]] = getBits(3);
          const clTree = buildHuffman(clens, 0, 19);
          const totalLens = hlit + hdist;
          const lens = new Uint8Array(totalLens);
          let idx = 0;
          while (idx < totalLens) {
            const sym = decodeSym(clTree);
            if (sym < 16) {
              lens[idx++] = sym;
            } else {
              let rep = 0;
              let val = 0;
              if (sym === 16) {
                if (idx === 0) throw new Error("dyn rep");
                val = lens[idx - 1];
                rep = 3 + getBits(2);
              } else if (sym === 17) {
                rep = 3 + getBits(3);
              } else {
                rep = 11 + getBits(7);
              }
              if (idx + rep > totalLens) throw new Error("dyn overflow");
              while (rep-- > 0) lens[idx++] = val;
            }
          }
          litTree = buildHuffman(lens, 0, hlit);
          distTree = buildHuffman(lens, hlit, hdist);
        }

        for (;;) {
          const sym = decodeSym(litTree);
          if (sym < 256) {
            ensure(1);
            out[outLen++] = sym;
          } else if (sym === 256) {
            break;
          } else {
            const li = sym - 257;
            if (li >= 29) throw new Error("bad len");
            const len = LEN_BASE[li] + (LEN_EXTRA[li] ? getBits(LEN_EXTRA[li]) : 0);
            const di = decodeSym(distTree);
            if (di >= 30) throw new Error("bad dist");
            const dist = DIST_BASE[di] + (DIST_EXTRA[di] ? getBits(DIST_EXTRA[di]) : 0);
            if (dist > outLen) throw new Error("dist range");
            ensure(len);
            let srcPos = outLen - dist;
            for (let k = 0; k < len; k++) out[outLen++] = out[srcPos++];
          }
        }
      } else {
        throw new Error("bad btype");
      }
    }

    // Align to byte boundary and verify trailing 4-byte big-endian Adler-32 checksum
    const drop = bitCnt & 7;
    bitCnt -= drop;
    pos -= (bitCnt >> 3);
    if (pos + 4 > src.length) throw new Error("zlib adler eof");
    const expectedAdler = (
      ((src[pos] << 24) | (src[pos + 1] << 16) | (src[pos + 2] << 8) | src[pos + 3]) >>> 0
    );
    let s1 = 1;
    let s2 = 0;
    let ai = 0;
    while (ai < outLen) {
      const end = Math.min(outLen, ai + 2048);
      for (; ai < end; ai++) {
        s1 += out[ai];
        s2 += s1;
      }
      s1 %= 65521;
      s2 %= 65521;
    }
    const actualAdler = (((s2 << 16) | s1) >>> 0);
    if (actualAdler !== expectedAdler) throw new Error("zlib adler mismatch");

    return out.subarray(0, outLen);
  }

  async function inflateZlib(compressed, expectedLen) {
    if (!usePureInflate) {
      let ds;
      try {
        ds = new DecompressionStream("deflate");
      } catch (_) {
        usePureInflate = true;
        return inflateZlibPure(compressed, expectedLen);
      }
      try {
        const writer = ds.writable.getWriter();
        const writeP = writer.write(compressed)
          .then(() => writer.close())
          .catch(() => {});
        const reader = ds.readable.getReader();
        const chunks = [];
        let total = 0;
        for (;;) {
          const res = await reader.read();
          if (res.done) break;
          chunks.push(res.value);
          total += res.value.byteLength;
          if (total > 256 * 1024) {
            reader.cancel().catch(() => {});
            throw new Error("deflate max size");
          }
        }
        await writeP;
        if (chunks.length === 1) return chunks[0];
        const merged = new Uint8Array(total);
        let off = 0;
        for (const c of chunks) {
          merged.set(c, off);
          off += c.byteLength;
        }
        return merged;
      } catch (err) {
        if (err && err.message === "deflate max size") return null;
        return inflateZlibPure(compressed, expectedLen);
      }
    }
    return inflateZlibPure(compressed, expectedLen);
  }

  // ---- Web Audio 8-Bit Chiptune Synth (exact match to src/sound.rs) ----
  let audioCtx = null;
  const soundCache = Object.create(null);

  const SOUND_DEFS = {
    click: [
      { f: 660.0, fe: 660.0, s: 0.0, d: 0.08, a: 0.015, w: "sine", g: 0.20 },
      { f: 880.0, fe: 880.0, s: 0.06, d: 0.12, a: 0.015, w: "sine", g: 0.20 },
    ],
    notify: [
      { f: 740.0, fe: 740.0, s: 0.0, d: 0.11, a: 0.015, w: "sine", g: 0.22 },
      { f: 987.77, fe: 987.77, s: 0.07, d: 0.14, a: 0.015, w: "sine", g: 0.22 },
    ],
    reminder: [
      { f: 880.0, fe: 880.0, s: 0.0, d: 0.09, a: 0.015, w: "triangle", g: 0.29 },
      { f: 880.0, fe: 880.0, s: 0.12, d: 0.09, a: 0.015, w: "triangle", g: 0.29 },
      { f: 1174.66, fe: 1174.66, s: 0.28, d: 0.09, a: 0.015, w: "triangle", g: 0.29 },
    ],
    break_soft: [
      { f: 523.25, fe: 523.25, s: 0.0, d: 0.25, a: 0.015, w: "sine", g: 0.32 },
      { f: 659.25, fe: 659.25, s: 0.14, d: 0.35, a: 0.015, w: "sine", g: 0.32 },
    ],
    break_escalated: [
      { f: 587.33, fe: 587.33, s: 0.0, d: 0.16, a: 0.015, w: "triangle", g: 0.34 },
      { f: 783.99, fe: 783.99, s: 0.16, d: 0.16, a: 0.015, w: "triangle", g: 0.34 },
      { f: 587.33, fe: 587.33, s: 0.34, d: 0.22, a: 0.015, w: "triangle", g: 0.34 },
    ],
    bounce_soft: [
      { f: 210.0, fe: 92.0, s: 0.0, d: 0.075, a: 0.003, w: "sine", g: 0.22 },
      { f: 330.0, fe: 175.0, s: 0.0, d: 0.032, a: 0.002, w: "triangle", g: 0.10 },
    ],
    bounce_hard: [
      { f: 260.0, fe: 68.0, s: 0.0, d: 0.11, a: 0.002, w: "triangle", g: 0.34 },
      { f: 420.0, fe: 165.0, s: 0.0, d: 0.048, a: 0.001, w: "sine", g: 0.16 },
      { f: 0.0, fe: 0.0, s: 0.0, d: 0.028, a: 0.001, w: "noise", g: 0.14 },
    ],
  };

  function unlockAudio() {
    try {
      const Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      if (!audioCtx || audioCtx.state === "closed") {
        audioCtx = new Ctx();
        for (const k in soundCache) delete soundCache[k];
      }
      if (audioCtx.state === "suspended" || audioCtx.state === "interrupted") {
        audioCtx.resume().catch(() => {});
      }
    } catch (_) {}
  }

  function getSoundBuffer(kind) {
    if (!audioCtx) return null;
    if (soundCache[kind]) return soundCache[kind];
    const tones = SOUND_DEFS[kind] || SOUND_DEFS.click;
    const sr = 22050;
    let totalSec = 0.1;
    for (const tn of tones) totalSec = Math.max(totalSec, tn.s + tn.d + 0.03);
    const numSamples = Math.ceil(totalSec * sr);
    const buf = audioCtx.createBuffer(1, numSamples, sr);
    const data = buf.getChannelData(0);

    for (const tn of tones) {
      const startI = Math.floor(tn.s * sr);
      const lenI = Math.floor((tn.d + 0.02) * sr);
      const attackSec = Math.max(0.0005, tn.a);
      const attackI = Math.max(1, attackSec * sr);
      let phase = 0;
      let lfsr = 0xace11337 >>> 0;
      for (let k = 0; k < lenI; k++) {
        const idx = startI + k;
        if (idx >= numSamples) break;
        const localT = k / sr;
        let env;
        if (k < attackI) {
          env = k / attackI;
        } else {
          const decayT = Math.max(0, localT - attackSec) / Math.max(0.01, tn.d);
          env = Math.pow(Math.max(0, Math.min(1, 1 - decayT)), 2.2);
        }
        let raw = 0;
        if (tn.w === "noise") {
          lfsr = (lfsr ^ (lfsr << 13)) >>> 0;
          lfsr = (lfsr ^ (lfsr >>> 17)) >>> 0;
          lfsr = (lfsr ^ (lfsr << 5)) >>> 0;
          raw = (lfsr / 4294967295) * 2 - 1;
        } else {
          const frac = Math.max(0, Math.min(1, localT / Math.max(0.001, tn.d)));
          const instFreq = tn.f + (tn.fe - tn.f) * frac;
          raw = tn.w === "sine" ? Math.sin(phase * Math.PI * 2) : (4 * Math.abs(phase - 0.5) - 1);
          phase = (phase + instFreq / sr) % 1;
        }
        data[idx] = Math.max(-0.98, Math.min(0.98, data[idx] + raw * env * tn.g));
      }
    }
    soundCache[kind] = buf;
    return buf;
  }

  function playChipSound(kind, volume) {
    if (!pwaSoundEnabled || volume <= 0) return;
    try {
      if (!audioCtx || audioCtx.state === "closed" || audioCtx.state === "interrupted") {
        unlockAudio();
      }
      if (!audioCtx || audioCtx.state !== "running") return;
      const buf = getSoundBuffer(kind);
      if (!buf) return;
      const src = audioCtx.createBufferSource();
      src.buffer = buf;
      const gain = audioCtx.createGain();
      gain.gain.value = Math.max(0, Math.min(100, volume)) / 100;
      src.connect(gain);
      gain.connect(audioCtx.destination);
      src.start();
    } catch (_) {}
  }

  // ---- Keep Screen Awake (Screen Wake Lock + iOS Inline MP4 NoSleep Fallback) ----
  const noSleepVideo = $("noSleepVideo");
  let noSleepSrcReady = false;

  function startNoSleepVideo() {
    try {
      if (!noSleepSrcReady) {
        noSleepVideo.src = "data:video/mp4;base64," + NOSLEEP_MP4_B64;
        noSleepSrcReady = true;
      }
      if (noSleepVideo && noSleepVideo.paused) {
        const p = noSleepVideo.play();
        if (p && p.catch) p.catch(() => {});
      }
    } catch (_) {}
  }

  async function enableKeepAwake() {
    keepAwakeEnabled = true;
    const seq = ++keepAwakeSeq;
    // Start inline fallback video synchronously before awaiting WakeLock to preserve Safari gesture
    startNoSleepVideo();
    if (settingsOpen) renderSettingsBody();
    showToast(t("ЭКРАН НЕ УСНЁТ", "KEEP AWAKE: ON"));

    if (navigator.wakeLock && navigator.wakeLock.request) {
      try {
        const lock = await navigator.wakeLock.request("screen");
        if (!keepAwakeEnabled || seq !== keepAwakeSeq) {
          lock.release().catch(() => {});
          return;
        }
        if (wakeLockSentinel && wakeLockSentinel !== lock) {
          wakeLockSentinel.release().catch(() => {});
        }
        wakeLockSentinel = lock;
        lock.addEventListener("release", () => {
          if (wakeLockSentinel === lock) {
            wakeLockSentinel = null;
            if (keepAwakeEnabled && seq === keepAwakeSeq) {
              startNoSleepVideo();
            }
          }
        });
        try { noSleepVideo.pause(); } catch (_) {}
      } catch (_) {
        if (keepAwakeEnabled && seq === keepAwakeSeq) {
          startNoSleepVideo();
        }
      }
    }
  }

  function disableKeepAwake() {
    keepAwakeEnabled = false;
    keepAwakeSeq++;
    if (wakeLockSentinel) {
      wakeLockSentinel.release().catch(() => {});
      wakeLockSentinel = null;
    }
    try { noSleepVideo.pause(); } catch (_) {}
    if (settingsOpen) renderSettingsBody();
    showToast(t("АВТОСОН ВКЛЮЧЁН", "KEEP AWAKE: OFF"));
  }

  // ---- Pet Stage Canvas Renderer (radial skinAccent glow + crisp nearest-neighbor sprite) ----
  function drawPetStage() {
    const stage = $("petStage");
    if (!stage) return;
    const cssW = stage.clientWidth;
    const cssH = stage.clientHeight;
    if (cssW <= 0 || cssH <= 0) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 3);
    const cw = Math.max(1, Math.round(cssW * dpr));
    const ch = Math.max(1, Math.round(cssH * dpr));
    if (petCanvas.width !== cw || petCanvas.height !== ch) {
      petCanvas.width = cw;
      petCanvas.height = ch;
    }

    petCtx.clearRect(0, 0, cw, ch);

    const p = getPalette();
    const isLive = wsStatus === "connected";
    const petScale = localSettings.petScale;
    const accentHex = (remoteState && remoteState.skinAccent) || "#50A8EB";
    const [ar, ag, ab] = parseHexRgb(accentHex, [80, 168, 235]);
    const baseGlow = p.isAmoled ? 0.18 : (p.isDark ? 0.13 : 0.08);
    const glowAlpha = isLive ? baseGlow : baseGlow * 0.4;
    const glowR = Math.max(10, Math.min(cw, ch) * 0.46 * Math.min(petScale, 1.25));
    const gx = cw * 0.5;
    const gy = ch * 0.56;

    const grad = petCtx.createRadialGradient(gx, gy, 0, gx, gy, glowR);
    grad.addColorStop(0, "rgba(" + ar + "," + ag + "," + ab + "," + glowAlpha.toFixed(3) + ")");
    grad.addColorStop(1, "rgba(" + ar + "," + ag + "," + ab + ",0)");
    petCtx.fillStyle = grad;
    petCtx.beginPath();
    petCtx.arc(gx, gy, glowR, 0, Math.PI * 2);
    petCtx.fill();

    if (hasPetFrame) {
      const fw = petSrcCanvas.width;
      const fh = petSrcCanvas.height;
      const baseFit = Math.min(cw / fw, ch / fh);
      const drawScale = Math.min(baseFit * 0.92 * petScale, baseFit * 1.15);
      const dw = Math.max(1, Math.round(fw * drawScale));
      const dh = Math.max(1, Math.round(fh * drawScale));
      const dx = Math.round((cw - dw) / 2);
      const dy = Math.round((ch - dh) / 2);

      petCtx.save();
      petCtx.globalAlpha = isLive ? 1.0 : 0.55;
      petCtx.imageSmoothingEnabled = false;
      petCtx.drawImage(petSrcCanvas, dx, dy, dw, dh);
      petCtx.restore();
    }
  }

  function loadCachedSleepFrame() {
    const url = lsGet(LS_SLEEP_FRAME);
    if (!url) return;
    const img = new Image();
    img.onload = () => {
      if (wsStatus === "connected") return;
      petSrcCtx.imageSmoothingEnabled = false;
      petSrcCtx.clearRect(0, 0, petSrcCanvas.width, petSrcCanvas.height);
      petSrcCtx.drawImage(img, 0, 0, petSrcCanvas.width, petSrcCanvas.height);
      hasPetFrame = true;
      drawPetStage();
    };
    img.src = url;
  }

  async function handleBinaryFrame(ab) {
    const u8 = new Uint8Array(ab);
    if (u8.length < 9 || u8[0] !== 0x01) return;
    const flags = u8[1];
    const isSleep = (flags & 1) !== 0;
    const w = u8[2] | (u8[3] << 8);
    const h = u8[4] | (u8[5] << 8);
    if (w <= 0 || h <= 0 || w > 512 || h > 512) return;

    const seq = ++frameSeq;
    const expected = w * h * 4;
    let rgba;
    try {
      rgba = await inflateZlib(u8.subarray(8), expected);
    } catch (_) {
      return;
    }
    if (seq < lastRenderedSeq || !rgba || rgba.length < expected) return;
    lastRenderedSeq = seq;

    if (petSrcCanvas.width !== w || petSrcCanvas.height !== h) {
      petSrcCanvas.width = w;
      petSrcCanvas.height = h;
      petSrcCtx.imageSmoothingEnabled = false;
      petImgData = null;
    }
    if (!petImgData || petImgData.width !== w || petImgData.height !== h) {
      petImgData = petSrcCtx.createImageData(w, h);
    }
    petImgData.data.set(rgba.subarray(0, expected));
    petSrcCtx.putImageData(petImgData, 0, 0);
    hasPetFrame = true;
    drawPetStage();

    const now = Date.now();
    if ((isSleep && now - lastSleepCacheAt > 15000) || !lsGet(LS_SLEEP_FRAME)) {
      lastSleepCacheAt = now;
      try {
        lsSet(LS_SLEEP_FRAME, petSrcCanvas.toDataURL("image/png"));
      } catch (_) {}
    }
  }

  // ---- True 5x7 Bitmap Pixel Clock Canvas (PixelUi.kt:PixelClockCanvas) ----
  function drawClock() {
    const block = $("clockBlock");
    const showAny = localSettings.showClock || localSettings.showDate;
    block.classList.toggle("hidden", !showAny);
    if (!showAny) return;

    const now = new Date();
    const pad = (n) => (n < 10 ? "0" + n : String(n));
    const timeText = pad(now.getHours()) + ":" + pad(now.getMinutes());
    const colonVisible = (Math.floor(now.getTime() / 1000) % 2) === 0;

    clockCanvas.classList.toggle("hidden", !localSettings.showClock);
    if (localSettings.showClock) {
      const p = getPalette();
      const pxCss = isLandscape ? 5 : 4.5;
      let totalCols = 0;
      for (let i = 0; i < timeText.length; i++) {
        const g = PIXEL_DIGITS[timeText[i]] || PIXEL_DIGITS["0"];
        totalCols += g[0].length;
        if (i < timeText.length - 1) totalCols += 1;
      }
      const cssW = (totalCols + 1) * pxCss;
      const cssH = 8 * pxCss;
      const dpr = Math.min(window.devicePixelRatio || 1, 3);
      const cw = Math.ceil(cssW * dpr);
      const ch = Math.ceil(cssH * dpr);

      clockCanvas.style.width = cssW + "px";
      clockCanvas.style.height = cssH + "px";
      if (clockCanvas.width !== cw || clockCanvas.height !== ch) {
        clockCanvas.width = cw;
        clockCanvas.height = ch;
      }

      clockCtx.clearRect(0, 0, cw, ch);
      const px = pxCss * dpr;
      const gap = Math.min(px * 0.10, 1.2 * dpr);
      const cell = Math.max(1, px - gap);
      const shCol = "rgba(" + p.borderRgb + ", 0.35)";
      let colX = 0;

      for (let i = 0; i < timeText.length; i++) {
        const chChar = timeText[i];
        const glyph = PIXEL_DIGITS[chChar] || PIXEL_DIGITS["0"];
        const drawGlyph = chChar !== ":" || colonVisible;
        if (drawGlyph) {
          for (let row = 0; row < glyph.length; row++) {
            const line = glyph[row];
            for (let col = 0; col < line.length; col++) {
              if (line[col] === "#") {
                const x = (colX + col) * px;
                const y = row * px;
                clockCtx.fillStyle = shCol;
                clockCtx.fillRect(x + px * 0.35, y + px * 0.35, cell, cell);
                clockCtx.fillStyle = p.textPrimary;
                clockCtx.fillRect(x, y, cell, cell);
              }
            }
          }
        }
        colX += glyph[0].length + 1;
      }
    }

    const dateEl = $("clockDate");
    dateEl.classList.toggle("hidden", !localSettings.showDate);
    if (localSettings.showDate) {
      const wdRu = ["ВС", "ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ"];
      const wdEn = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
      const moRu = ["ЯНВ", "ФЕВ", "МАР", "АПР", "МАЙ", "ИЮН", "ИЮЛ", "АВГ", "СЕН", "ОКТ", "НОЯ", "ДЕК"];
      const moEn = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
      const wd = (lang === "en" ? wdEn : wdRu)[now.getDay()];
      const mo = (lang === "en" ? moEn : moRu)[now.getMonth()];
      dateEl.textContent = wd + ", " + now.getDate() + " " + mo;
    }
  }

  // ---- Pixel Volume Canvas (15-segment track + 10x24 pixel thumb) ----
  function currentShownVolume() {
    const serverVol = (remoteState && typeof remoteState.sysVolume === "number")
      ? Math.max(0, Math.min(100, Math.round(remoteState.sysVolume)))
      : 0;
    const holdActive = Date.now() < volHoldUntil;
    const shownLevel = (volDragging || holdActive) ? volDragLevel : serverVol;
    const effectiveMuted = !!(remoteState && remoteState.sysMuted) && !volDragging;
    return { shownLevel, effectiveMuted };
  }

  function drawVolumeCanvas() {
    const track = $("volTrack");
    if (!track || $("volCard").classList.contains("hidden")) return;
    const cssW = track.clientWidth;
    const cssH = track.clientHeight;
    if (cssW <= 0 || cssH <= 0) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 3);
    const w = Math.max(1, Math.round(cssW * dpr));
    const h = Math.max(1, Math.round(cssH * dpr));
    if (volCanvas.width !== w || volCanvas.height !== h) {
      volCanvas.width = w;
      volCanvas.height = h;
    }

    const p = getPalette();
    const { shownLevel, effectiveMuted } = currentShownVolume();
    const fraction = shownLevel / 100;

    volCtx.clearRect(0, 0, w, h);

    const trackH = 14 * dpr;
    const trackTop = (h - trackH) / 2;
    const borderPx = 1.5 * dpr;
    const trackBorder = "rgba(" + p.borderRgb + ", 0.55)";

    // Track bg + crisp border
    volCtx.fillStyle = "#070B13";
    volCtx.fillRect(0, trackTop, w, trackH);
    volCtx.fillStyle = trackBorder;
    volCtx.fillRect(0, trackTop, w, borderPx);
    volCtx.fillRect(0, trackTop + trackH - borderPx, w, borderPx);
    volCtx.fillRect(0, trackTop, borderPx, trackH);
    volCtx.fillRect(w - borderPx, trackTop, borderPx, trackH);

    // 15 retro volume segments
    const segments = 15;
    const pad = 3 * dpr;
    const gap = 2 * dpr;
    const availW = Math.max(1, w - pad * 2);
    const availH = Math.max(1, trackH - pad * 2);
    const segW = Math.max(1, (availW - gap * (segments - 1)) / segments);
    const litCount = Math.max(0, Math.min(segments, Math.floor(fraction * segments + 0.001)));

    const mutedRgb = parseHexRgb(p.textMuted, [148, 163, 184]).join(", ");
    const litFill = effectiveMuted ? "rgba(" + mutedRgb + ", 0.5)" : p.border;
    const unlitFill = effectiveMuted ? "rgba(" + mutedRgb + ", 0.14)" : "rgba(" + p.borderRgb + ", 0.14)";

    for (let i = 0; i < segments; i++) {
      const x = pad + i * (segW + gap);
      volCtx.fillStyle = i < litCount ? litFill : unlitFill;
      volCtx.fillRect(x, trackTop + pad, segW, availH);
    }

    // 10x24 pixel thumb with 2px border & hard 2px shadow
    const thumbW = 10 * dpr;
    const thumbH = 24 * dpr;
    const thumbX = Math.max(0, Math.min(Math.max(0, w - thumbW), fraction * (w - thumbW)));
    const thumbY = (h - thumbH) / 2;
    const sh = 2 * dpr;
    const inset = 2 * dpr;

    volCtx.fillStyle = "rgba(0, 0, 0, 0.67)";
    volCtx.fillRect(thumbX + sh, thumbY + sh, thumbW, thumbH);
    volCtx.fillStyle = p.border;
    volCtx.fillRect(thumbX, thumbY, thumbW, thumbH);
    volCtx.fillStyle = effectiveMuted ? p.textMuted : p.textPrimary;
    volCtx.fillRect(thumbX + inset, thumbY + inset, Math.max(1, thumbW - inset * 2), Math.max(1, thumbH - inset * 2));
  }

  function renderVolumeUI() {
    const card = $("volCard");
    const isLive = wsStatus === "connected";
    const show = isLive && remoteState && typeof remoteState.sysVolume === "number";
    card.classList.toggle("hidden", !show);
    if (!show) return;

    const { shownLevel, effectiveMuted } = currentShownVolume();
    const muteBtn = $("btnMute");
    muteBtn.classList.toggle("muted", effectiveMuted);
    const nextIcon = (effectiveMuted || shownLevel === 0) ? "off" : (shownLevel < 50 ? "down" : "up");
    if (muteBtn.dataset.icon !== nextIcon) {
      muteBtn.dataset.icon = nextIcon;
      muteBtn.innerHTML = nextIcon === "off" ? SVG.volOff : (nextIcon === "down" ? SVG.volDown : SVG.volUp);
    }

    const pctEl = $("volPct");
    pctEl.classList.toggle("muted", effectiveMuted);
    const nextPct = effectiveMuted ? t("ВЫКЛ", "MUTE") : (shownLevel + "%");
    if (pctEl.textContent !== nextPct) pctEl.textContent = nextPct;
    const nextAria = String(shownLevel);
    if ($("volTrack").getAttribute("aria-valuenow") !== nextAria) {
      $("volTrack").setAttribute("aria-valuenow", nextAria);
    }
    drawVolumeCanvas();
  }

  // ---- Burn-in Micro-Shift & Night Dimming ----
  function applyBurnInShift() {
    const el = $("displayContent");
    if (!localSettings.burnInProtection) {
      el.style.transform = "translate(0px, 0px)";
      return;
    }
    const [sx, sy] = BURN_IN_STEPS[burnInStep % BURN_IN_STEPS.length];
    el.style.transform = "translate(" + sx + "px, " + sy + "px)";
  }

  function updateNightDim() {
    const now = Date.now();
    const hour = new Date(now).getHours();
    const isNightHour = hour >= 23 || hour < 7;
    const isLive = wsStatus === "connected";
    const sleeping = !!(remoteState && remoteState.sleeping);
    const shouldDim = localSettings.nightDim && now > wakeBrightUntil && (isNightHour || !isLive || sleeping);
    $("nightDimOverlay").style.opacity = shouldDim ? "0.44" : "0";
  }

  function wakeDisplayBrightness() {
    wakeBrightUntil = Date.now() + 15000;
    updateNightDim();
  }

  // ---- Forced Rotation & Portrait/Landscape Switch ----
  function applyRotationLayout() {
    const root = $("rotRoot");
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const physPortrait = vw < vh;

    root.classList.remove("rot-90", "rot-m90", "rot-180");

    let effW = vw;
    let effH = vh;

    if ((forcedRot === 90 || forcedRot === -90) && physPortrait) {
      effectiveRot = forcedRot;
      effW = vh;
      effH = vw;
      root.style.top = "50%";
      root.style.left = "50%";
      root.style.width = vh + "px";
      root.style.height = vw + "px";
      root.style.transform = "translate(-50%, -50%) rotate(" + forcedRot + "deg)";
      root.style.transformOrigin = "center center";
      root.classList.add(forcedRot === 90 ? "rot-90" : "rot-m90");
    } else if (!physPortrait && forcedRot === -90) {
      effectiveRot = 180;
      effW = vw;
      effH = vh;
      root.style.top = "50%";
      root.style.left = "50%";
      root.style.width = vw + "px";
      root.style.height = vh + "px";
      root.style.transform = "translate(-50%, -50%) rotate(180deg)";
      root.style.transformOrigin = "center center";
      root.classList.add("rot-180");
    } else {
      effectiveRot = 0;
      effW = vw;
      effH = vh;
      root.style.top = "0";
      root.style.left = "0";
      root.style.width = vw + "px";
      root.style.height = vh + "px";
      root.style.transform = "none";
      root.style.transformOrigin = "center center";
    }

    root.style.setProperty("--eff-w", effW + "px");
    root.style.setProperty("--eff-h", effH + "px");

    const nextLand = effW > effH && effW >= 500;
    const changed = nextLand !== isLandscape;
    isLandscape = nextLand;
    root.classList.toggle("layout-landscape", isLandscape);
    root.classList.toggle("layout-portrait", !isLandscape);

    // Place Mini-Player in top scrollable stack in Landscape, or bottom overlay above Volume in Portrait (exact DisplayScreen.kt!)
    const mediaCard = $("mediaCard");
    if (isLandscape) {
      if (mediaCard.parentElement !== $("normalTop")) {
        $("normalTop").appendChild(mediaCard);
      }
    } else {
      const nb = $("normalBottom");
      if (mediaCard.parentElement !== nb) {
        nb.insertBefore(mediaCard, nb.firstChild);
      }
    }

    // Highlight Rotate dock/connect buttons when forced rotation is active
    $("btnRotateDock").classList.toggle("active-border", forcedRot !== 0);
    $("btnRotateOffline").classList.toggle("active-border", forcedRot !== 0);
    $("btnRotateConnect").classList.toggle("active", forcedRot !== 0);

    if (changed && remoteState) {
      renderBubbles(Array.isArray(remoteState.bubbles) ? remoteState.bubbles : []);
    }

    drawClock();
    requestAnimationFrame(() => {
      drawPetStage();
      drawVolumeCanvas();
    });
  }

  function setForcedRotation(nextRot, notify) {
    forcedRot = (nextRot === 90 || nextRot === -90) ? nextRot : 0;
    lsSet(LS_ROT, String(forcedRot));
    applyRotationLayout();
    if (settingsOpen) renderSettingsBody();
    if (notify) {
      if (forcedRot === 90) showToast(t("ПОВОРОТ +90° (АЛЬБОМ)", "ROTATED +90° (LAND)"));
      else if (forcedRot === -90) showToast(t("ПОВОРОТ −90° (ПЕРЕВ.)", "ROTATED −90° (FLIP)"));
      else showToast(t("ОРИЕНТАЦИЯ: АВТО (0°)", "ORIENTATION: AUTO (0°)"));
    }
  }

  function cycleRotation() {
    const next = forcedRot === 0 ? 90 : (forcedRot === 90 ? -90 : 0);
    setForcedRotation(next, true);
  }

  // ---- WebSocket Connection + Pairing + Backoff ----
  function wsSend(obj) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      try {
        ws.send(JSON.stringify(obj));
        return true;
      } catch (_) {}
    }
    return false;
  }

  function clearTimers() {
    clearTimeout(reconnectTimer);
    clearInterval(pingTimer);
    reconnectTimer = null;
    pingTimer = null;
  }

  function cancelPetMotion() {
    clearTimeout(flyOutTimer);
    flyOutTimer = null;
    clearTimeout(dropInDelayTimer);
    dropInDelayTimer = null;
    if (dropInRaf) {
      cancelAnimationFrame(dropInRaf);
      dropInRaf = 0;
    }
  }

  function resetPetFlyClass() {
    cancelPetMotion();
    petCanvas.style.transition = "none";
    petCanvas.classList.remove("fly-to-pc", "tap-bounce");
    petCanvas.style.transform = "";
    petCanvas.style.opacity = "";
    void petCanvas.offsetWidth;
    petCanvas.style.transition = "";
  }

  function stagePetAboveTop() {
    cancelPetMotion();
    petCanvas.style.transition = "none";
    petCanvas.classList.remove("fly-to-pc", "tap-bounce");
    petCanvas.style.opacity = "0";
    petCanvas.style.transform = "translateY(-145%)";
    void petCanvas.offsetWidth;
  }

  // Synchronized top-down physics drop-in matching PC 240ms downward dive (t = 215ms handoff)
  function startPetDropInFromTop(delayMs) {
    stagePetAboveTop();
    const waitMs = typeof delayMs === "number" ? Math.max(0, delayMs) : 215;
    dropInDelayTimer = setTimeout(() => {
      dropInDelayTimer = null;
      let yNorm = -1.38;
      let vyNorm = 1.75;
      const gravityNorm = 12.0;
      let bounces = 0;
      let squashAmp = 0;
      let settled = false;
      let lastT = performance.now();

      petCanvas.style.transition = "none";
      petCanvas.style.opacity = "1";
      petCanvas.style.transform = "translateY(-138%) scale(0.973, 1.056)";

      function step(now) {
        const dt = Math.min(0.04, Math.max(0.001, (now - lastT) / 1000));
        lastT = now;

        if (!settled) {
          vyNorm += gravityNorm * dt;
          yNorm += vyNorm * dt;

          if (yNorm >= 0) {
            yNorm = 0;
            const impactVy = Math.abs(vyNorm);
            squashAmp = Math.max(squashAmp, Math.min(0.20, impactVy * 0.042));
            if (bounces === 0 && pwaSoundEnabled && (!remoteState || remoteState.soundMode !== "pc")) {
              playChipSound("bounce_soft", 75);
            }
            bounces++;
            if (impactVy > 1.35 && bounces <= 2) {
              vyNorm = -impactVy * 0.42;
            } else {
              vyNorm = 0;
              yNorm = 0;
              settled = true;
            }
          }
        }

        if (squashAmp > 0) {
          squashAmp *= Math.exp(-16 * dt);
        }

        let sx = 1;
        let sy = 1;
        if (yNorm < -0.002) {
          const stretchY = 1 + Math.min(0.18, Math.abs(vyNorm) * 0.032);
          sy = stretchY;
          sx = 1 / Math.sqrt(stretchY);
        } else if (squashAmp > 0.0005) {
          sx = 1 + squashAmp;
          sy = 1 - squashAmp * 0.85;
        }

        if (settled && squashAmp < 0.006) {
          dropInRaf = 0;
          petCanvas.style.transform = "";
          petCanvas.style.opacity = "";
          petCanvas.style.transition = "";
          return;
        }

        petCanvas.style.transform =
          "translateY(" + (yNorm * 100).toFixed(2) + "%) scale(" + sx.toFixed(4) + ", " + sy.toFixed(4) + ")";
        dropInRaf = requestAnimationFrame(step);
      }

      dropInRaf = requestAnimationFrame(step);
    }, waitMs);
  }

  function connectSocket(pinOverride) {
    clearTimers();
    resetPetFlyClass();
    if (ws) {
      try {
        ws.onopen = ws.onmessage = ws.onerror = ws.onclose = null;
        ws.close();
      } catch (_) {}
      ws = null;
    }

    if (pinOverride) {
      pendingPin = pinOverride.replace(/\D+/g, "").slice(0, 6);
    }

    if (!pendingPin && !savedToken) {
      resetPetFlyClass();
      wsStatus = "disconnected";
      showPairingCard("", false);
      renderDisplay();
      return;
    }

    wsStatus = "connecting";
    if (!$("pairOverlay").classList.contains("hidden")) {
      showPairingStatus(t("ПОДКЛЮЧАЮСЬ К ПК…", "CONNECTING TO PC…"), false);
    }
    renderDisplay();

    const proto = location.protocol === "https:" ? "wss://" : "ws://";
    const url = proto + location.host + "/";
    let sock;
    try {
      sock = new WebSocket(url);
    } catch (_) {
      resetPetFlyClass();
      wsStatus = "disconnected";
      renderDisplay();
      loadCachedSleepFrame();
      scheduleReconnect();
      return;
    }
    sock.binaryType = "arraybuffer";
    ws = sock;

    sock.onopen = () => {
      if (ws !== sock) return;
      if (pendingPin) {
        sock.send(JSON.stringify({ type: "pair", pin: pendingPin, deviceName: DEVICE_NAME }));
      } else {
        sock.send(JSON.stringify({ type: "auth", token: savedToken, deviceName: DEVICE_NAME }));
      }
    };

    sock.onmessage = (ev) => {
      if (ws !== sock) return;
      if (ev.data instanceof ArrayBuffer) {
        handleBinaryFrame(ev.data);
        return;
      }
      if (typeof ev.data !== "string") return;
      let msg;
      try { msg = JSON.parse(ev.data); } catch (_) { return; }
      handleTextMessage(msg);
    };

    sock.onerror = () => {};

    sock.onclose = (ev) => {
      if (ws !== sock) return;
      ws = null;
      clearInterval(pingTimer);
      pingTimer = null;
      clearTimeout(optimisticPruneTimer);
      optimisticDismissed = [];
      optimisticCopied.clear();

      const reason = (ev && ev.reason) || "";
      if (reason === "unpaired") {
        resetPetFlyClass();
        savedToken = "";
        pendingPin = "";
        shouldReconnect = false;
        lsRemove(LS_TOKEN);
        wsStatus = "auth_err";
        showPairingCard(t("Устройство отвязано на ПК. Подключитесь заново.", "Unpaired on PC. Please pair again."), true);
        renderDisplay();
        return;
      }
      if (reason === "replaced") {
        if (!petCanvas.classList.contains("fly-to-pc")) resetPetFlyClass();
        shouldReconnect = false;
        wsStatus = "disconnected";
        renderDisplay();
        showToast(t("ПОДКЛЮЧЕНО ДРУГОЕ УСТРОЙСТВО", "REPLACED BY ANOTHER DEVICE"));
        loadCachedSleepFrame();
        return;
      }
      if (reason === "disabled" || reason === "locked") {
        if (!petCanvas.classList.contains("fly-to-pc")) resetPetFlyClass();
        shouldReconnect = false;
        if (wsStatus !== "auth_err") {
          wsStatus = "disconnected";
          renderDisplay();
          showToast(reason === "locked"
            ? t("СЛИШКОМ МНОГО ПОПЫТОК", "TOO MANY ATTEMPTS")
            : t("ОТКЛЮЧЕНО НА ПК", "DISABLED ON PC"));
          loadCachedSleepFrame();
        }
        return;
      }

      if (wsStatus !== "auth_err") {
        if (!petCanvas.classList.contains("fly-to-pc")) resetPetFlyClass();
        wsStatus = "disconnected";
        renderDisplay();
        loadCachedSleepFrame();
        if (shouldReconnect && savedToken) {
          scheduleReconnect();
        }
      }
    };
  }

  function scheduleReconnect() {
    clearTimeout(reconnectTimer);
    const delay = reconnectDelay;
    reconnectDelay = Math.min(6000, Math.round(reconnectDelay * 1.5));
    reconnectTimer = setTimeout(() => {
      if (shouldReconnect && savedToken && !ws) connectSocket();
    }, delay);
  }

  function handleTextMessage(msg) {
    switch (msg.type) {
      case "auth_ok":
        savedToken = msg.token || savedToken;
        pcName = msg.pcName || pcName;
        pendingPin = "";
        pinDraft = "";
        shouldReconnect = true;
        reconnectDelay = 1000;
        wsStatus = "connected";
        clearTimeout(optimisticPruneTimer);
        optimisticDismissed = [];
        optimisticCopied.clear();
        lsSet(LS_TOKEN, savedToken);
        lsSet(LS_PCNAME, pcName);
        hidePairingCard();
        clearInterval(pingTimer);
        pingTimer = setInterval(() => wsSend({ type: "ping" }), 12000);
        if (hubOpen) wsSend({ type: "hub_request" });
        renderDisplay();
        startPetDropInFromTop(215);
        break;

      case "auth_err": {
        resetPetFlyClass();
        const reason = msg.reason || "invalid_credentials";
        wsStatus = "auth_err";
        shouldReconnect = false;
        if (reason === "invalid_credentials" && !pendingPin && savedToken) {
          savedToken = "";
          lsRemove(LS_TOKEN);
        }
        pendingPin = "";
        pinDraft = "";
        renderPinSlots();
        const errText = reason === "locked"
          ? t("Слишком много неверных попыток. Подождите 60 сек. и введите новый код с ПК.", "Too many wrong attempts. Wait 60s and enter the new PIN from PC.")
          : reason === "disabled"
          ? t("Внешний экран отключён на ПК.", "External Display is disabled on PC.")
          : reason === "invalid_credentials"
          ? t("Неверный 6-значный код или устройство было отвязано.", "Invalid 6-digit PIN or device was unpaired.")
          : t("Ошибка авторизации: ", "Auth error: ") + reason;
        showPairingCard(errText, true);
        renderDisplay();
        break;
      }

      case "state": {
        remoteStateSeq++;
        remoteState = msg;
        const prevLang = lang;
        if (msg.lang === "en" || msg.lang === "ru") {
          lang = msg.lang;
          document.documentElement.lang = lang;
        }
        pruneOptimisticBubbles(Array.isArray(msg.bubbles) ? msg.bubbles : []);
        const themeChanged = applyTheme(false);
        renderDisplay();
        if (hubOpen && (lang !== prevLang || themeChanged)) {
          renderHubSheet();
        }
        break;
      }

      case "hub":
        remoteHub = msg;
        if (hubOpen) renderHubSheet();
        break;

      case "sound":
        playChipSound(msg.kind || "click", typeof msg.volume === "number" ? msg.volume : 100);
        break;

      case "pong":
        break;
    }
  }

  // ---- Pixel Status Tag (DisplayScreen.kt:PixelStatusTag / PixelOfflineTag) ----
  function renderStatusTag() {
    const tag = $("statusTag");
    const dot = $("statusTagDot");
    const txt = $("statusTagText");
    const p = getPalette();
    const isLive = wsStatus === "connected";

    if (!isLive) {
      tag.classList.add("offline", "clickable");
      tag.style.removeProperty("--card-border");
      dot.style.background = p.warn;
      const offTxt = t("ЖДУ ПК", "WAIT") + ": " + pcName;
      if (txt.textContent !== offTxt) txt.textContent = offTxt;
      return;
    }

    tag.classList.remove("offline", "clickable");
    tag.style.setProperty("--card-border", "rgba(" + p.borderRgb + ", 0.65)");

    const st = remoteState || {};
    const act = st.activity || {};
    let label;
    if (st.dnd) label = t("НЕ БЕСПОКОИТЬ", "DND");
    else if (st.awayActive) label = t("ПЕРЕРЫВ", "BREAK");
    else if (st.sleeping) label = t("СПИТ", "SLEEP");
    else if (act.isInCall) label = t("СОЗВОН", "CALL");
    else if (act.isTyping) label = t("ПЕЧАТЬ", "TYPING");
    else if (act.kind === "coding") label = t("КОДИНГ", "CODING");
    else if (act.kind === "vibe_coding") label = "VIBE CODE";
    else if (act.isMusic || act.kind === "music") label = t("МУЗЫКА", "MUSIC");
    else if (act.isWatching || act.kind === "video" || act.kind === "watching") label = t("ВИДЕО", "VIDEO");
    else if (act.kind === "gaming") label = t("ИГРА", "GAMING");
    else if (act.kind === "chat") label = t("ЧАТ", "CHAT");
    else if (act.kind === "reading") label = t("ЧТЕНИЕ", "READ");
    else label = String(st.skinName || "PIXEL PAL").toUpperCase();

    let dotCol = p.good;
    if (st.dnd || st.sleeping) dotCol = p.textMuted;
    else if (st.awayActive) dotCol = p.warn;
    else if (act.isInCall) dotCol = p.crit;

    dot.style.background = dotCol;
    if (txt.textContent !== label) txt.textContent = label;
  }

  // ---- Pixel Progress Bar Helper (DOM segmented bar) ----
  function makePixelProgressBar(fraction, fillColor, segments, heightPx, borderAlpha) {
    const p = getPalette();
    const clamped = Math.max(0, Math.min(1, fraction || 0));
    const litCount = Math.max(0, Math.min(segments, Math.floor(clamped * segments + 0.001)));
    const bar = document.createElement("div");
    bar.className = "pixel-pbar";
    bar.style.height = heightPx + "px";
    bar.style.borderColor = "rgba(" + p.borderRgb + ", " + (borderAlpha || 0.45) + ")";
    for (let i = 0; i < segments; i++) {
      const seg = document.createElement("span");
      seg.className = "pixel-pbar-seg" + (i < litCount ? " lit" : "");
      seg.style.setProperty("--seg-col", fillColor);
      bar.appendChild(seg);
    }
    return bar;
  }

  // ---- PixelSysMonitorCard ----
  function renderHudRows() {
    const card = $("hudCard");
    const isLive = wsStatus === "connected";
    const rows = (isLive && localSettings.showSysMonitor && remoteState && remoteState.sysMonitorEnabled && Array.isArray(remoteState.hudRows))
      ? remoteState.hudRows
      : [];
    const hudSig = JSON.stringify([isLive, localSettings.showSysMonitor, !!(remoteState && remoteState.sysMonitorEnabled), lastThemeKey, rows]);
    if (hudSig === lastHudSig) return;
    lastHudSig = hudSig;
    if (!rows.length) {
      card.classList.add("hidden");
      card.innerHTML = "";
      return;
    }
    const p = getPalette();
    card.classList.remove("hidden");
    card.innerHTML = "";
    for (const r of rows) {
      const lvl = r.level || "ok";
      const lvlCol = lvl === "crit" ? p.crit : (lvl === "warn" ? p.warn : (lvl === "good" ? p.good : p.ok));
      const row = document.createElement("div");
      row.className = "hud-row";

      const lbl = document.createElement("span");
      lbl.className = "hud-label";
      lbl.textContent = r.label || "";
      row.appendChild(lbl);

      const slot = document.createElement("div");
      slot.className = "hud-bar-slot";
      if (r.isBar && typeof r.pct === "number") {
        slot.appendChild(makePixelProgressBar(r.pct / 100, lvlCol, 10, 9, 0.45));
      }
      row.appendChild(slot);

      const val = document.createElement("span");
      val.className = "hud-val";
      val.style.color = lvl === "ok" ? p.textPrimary : lvlCol;
      val.textContent = r.value || "";
      row.appendChild(val);

      card.appendChild(row);
    }
  }

  // ---- PixelMiniPlayerCard ----
  function renderMiniPlayer() {
    const card = $("mediaCard");
    const isLive = wsStatus === "connected";
    const st = remoteState;
    const act = (st && st.activity) || {};
    const show = !!(isLive && st && st.miniPlayerEnabled && act.hasMediaSession && !st.sleeping && !st.dnd);
    card.classList.toggle("hidden", !show);
    if (!show) return;

    const playing = !!act.mediaPlaying;
    const eq = $("eqBars");
    eq.classList.toggle("paused", !playing);
    const bands = Array.isArray(st.audioBands) ? st.audioBands : [0, 0, 0, 0, 0];
    for (let i = 0; i < 5 && i < eq.children.length; i++) {
      const lvl = Math.max(0, Math.min(100, Number(bands[i]) || 0));
      eq.children[i].style.height = (4 + Math.floor((lvl * 18) / 100)) + "px";
    }

    const nextTitle = (act.mediaTitle || "").trim() || t("МУЗЫКА", "MEDIA");
    const titleEl = $("mediaTitle");
    if (titleEl.textContent !== nextTitle) titleEl.textContent = nextTitle;
    const artistEl = $("mediaArtist");
    const artist = (act.mediaArtist || "").trim();
    if (artistEl.textContent !== artist) artistEl.textContent = artist;
    artistEl.classList.toggle("hidden", !artist);
    const playBtn = $("btnMediaPlay");
    const nextIcon = playing ? "pause" : "play";
    if (playBtn.dataset.icon !== nextIcon) {
      playBtn.dataset.icon = nextIcon;
      playBtn.innerHTML = playing ? SVG.pause : SVG.play;
    }
  }

  // ---- PixelBubbleStack (DisplayScreen.kt:PixelBubbleStack) + Optimistic Dismiss/Copy ----
  function bubbleFingerprint(b) {
    return [
      b.style || "normal",
      b.badge || "",
      b.title || "",
      b.text || "",
      b.copyableText || "",
      Array.isArray(b.actions) ? b.actions.map((a) => a.id).join(",") : "",
    ].join("\x1f");
  }

  function countServerBubbleSigs(serverBubbles) {
    const counts = new Map();
    for (const b of serverBubbles) {
      if (b.style === "rest" || b.index >= 2147483647) continue;
      const sig = bubbleFingerprint(b);
      counts.set(sig, (counts.get(sig) || 0) + 1);
    }
    return counts;
  }

  function pruneOptimisticBubbles(serverBubbles) {
    const now = Date.now();
    const serverCounts = countServerBubbleSigs(serverBubbles);
    const consumedDrops = new Map();
    const nextDismissed = [];
    for (const e of optimisticDismissed) {
      if (e.exp <= now || e.remaining <= 0) continue;
      const curCount = serverCounts.get(e.sig) || 0;
      if (curCount === 0) continue;
      const alreadyConsumed = consumedDrops.get(e.sig) || 0;
      const drop = Math.max(0, (e.prevCount || 0) - curCount - alreadyConsumed);
      if (drop > 0) {
        consumedDrops.set(e.sig, alreadyConsumed + 1);
        continue;
      }
      e.prevCount = Math.min(e.prevCount || curCount, curCount);
      nextDismissed.push(e);
    }
    optimisticDismissed = nextDismissed;
    for (const [sig, until] of optimisticCopied.entries()) {
      if (until <= now || !serverCounts.has(sig)) optimisticCopied.delete(sig);
    }
  }

  function scheduleOptimisticPrune() {
    clearTimeout(optimisticPruneTimer);
    optimisticPruneTimer = setTimeout(() => {
      const raw = (remoteState && Array.isArray(remoteState.bubbles)) ? remoteState.bubbles : [];
      pruneOptimisticBubbles(raw);
      lastBubblesSig = "";
      renderBubbles(raw);
    }, 1250);
  }

  function closeBubbleOrAlarm(b, origIndex, rawIndex) {
    const now = Date.now();
    const sig = bubbleFingerprint(b);
    const raw = (remoteState && Array.isArray(remoteState.bubbles)) ? remoteState.bubbles : [];
    const prevCount = countServerBubbleSigs(raw).get(sig) || 1;
    const targetIndex = typeof rawIndex === "number" ? rawIndex : origIndex;
    const firstAct = Array.isArray(b.actions) && b.actions.length ? b.actions[0] : null;
    if (firstAct && typeof firstAct.id === "string" && firstAct.id.startsWith("alarm:")) {
      const idx = firstAct.id.lastIndexOf(":");
      const dismissId = (idx >= 0 ? firstAct.id.slice(0, idx) : firstAct.id) + ":255";
      wsSend({ type: "bubble_action", index: origIndex, actionId: dismissId });
    } else {
      wsSend({ type: "bubble_close", index: origIndex });
    }
    optimisticDismissed.push({
      sig,
      targetIndex,
      stateSeq: remoteStateSeq,
      remaining: 1,
      exp: now + 1200,
      prevCount,
    });
    lastBubblesSig = "";
    renderDisplay();
    scheduleOptimisticPrune();
  }

  function makeBubbleMiniButtons(b, origIndex, rawIndex, isCopied, fgSecondary, borderCol) {
    const wrap = document.createElement("div");
    wrap.className = "bubble-mini-btns";
    const p = getPalette();

    if (b.copyableText) {
      const cb = document.createElement("button");
      cb.type = "button";
      cb.className = "pixel-icon-btn bubble-mini-btn";
      cb.style.borderColor = borderCol;
      cb.style.color = isCopied ? p.good : fgSecondary;
      cb.innerHTML = isCopied ? SVG.check : SVG.copy;
      cb.setAttribute("aria-label", t("Копировать", "Copy"));
      bindTap(cb, () => {
        copyTextLocal(b.copyableText, false);
        wsSend({ type: "bubble_copy", index: origIndex });
        optimisticCopied.set(bubbleFingerprint(b), Date.now() + 1200);
        lastBubblesSig = "";
        renderBubbles(remoteState && Array.isArray(remoteState.bubbles) ? remoteState.bubbles : []);
        scheduleOptimisticPrune();
      }, { stopPropagation: true });
      wrap.appendChild(cb);
    }

    const xb = document.createElement("button");
    xb.type = "button";
    xb.className = "pixel-icon-btn bubble-mini-btn bubble-close-btn";
    xb.style.borderColor = borderCol;
    xb.style.color = fgSecondary;
    xb.innerHTML = SVG.close;
    xb.setAttribute("aria-label", t("Закрыть", "Close"));
    bindTap(xb, () => closeBubbleOrAlarm(b, origIndex, rawIndex), { stopPropagation: true });
    wrap.appendChild(xb);
    return wrap;
  }

  function renderBubbles(rawBubbles) {
    const content = $("displayContent");
    const stack = $("bubblesStack");
    const isLive = wsStatus === "connected";
    const now = Date.now();
    const exactDismiss = new Map();
    const dismissBudget = new Map();
    for (const e of optimisticDismissed) {
      if (e.exp > now && e.remaining > 0) {
        if (e.stateSeq === remoteStateSeq && typeof e.targetIndex === "number") {
          exactDismiss.set(e.targetIndex, e.sig);
        } else {
          dismissBudget.set(e.sig, (dismissBudget.get(e.sig) || 0) + e.remaining);
        }
      }
    }

    // Partition synthetic read-only rest timer out of speech bubbles so it NEVER triggers bubble-focus!
    let restBubble = null;
    const visibleBubbles = [];
    let dismissedBefore = 0;
    if (isLive) {
      for (let rawIdx = 0; rawIdx < rawBubbles.length; rawIdx++) {
        const b = rawBubbles[rawIdx];
        if (b.style === "rest" || b.index >= 2147483647) {
          if (!restBubble) restBubble = b;
          continue;
        }
        const sig = bubbleFingerprint(b);
        const rawIndex = typeof b.index === "number" ? b.index : rawIdx;
        if (exactDismiss.get(rawIndex) === sig) {
          exactDismiss.delete(rawIndex);
          dismissedBefore++;
          continue;
        }
        const budget = dismissBudget.get(sig) || 0;
        if (budget > 0) {
          dismissBudget.set(sig, budget - 1);
          dismissedBefore++;
          continue;
        }
        const origIndex = Math.max(0, rawIndex - dismissedBefore);
        const isCopied = !!(b.copied || ((optimisticCopied.get(sig) || 0) > now));
        visibleBubbles.push({ b, origIndex, rawIndex, isCopied });
      }
    }

    // Non-blocking #restBanner in #normalTop (signature-diffed; never detaches close button!)
    if (!isLive || !restBubble) {
      restBannerDismissedSession = false;
      if (lastRestSig !== "") {
        lastRestSig = "";
        $("restBanner").classList.add("hidden");
      }
    } else {
      const showRest = !restBannerDismissedSession;
      const restText = restBubble.text || "";
      const restSig = (showRest ? "1:" : "0:") + restText;
      if (restSig !== lastRestSig) {
        lastRestSig = restSig;
        $("restBanner").classList.toggle("hidden", !showRest);
        if (showRest && $("restBannerText").textContent !== restText) {
          $("restBannerText").textContent = restText;
        }
      }
    }

    const bubblesSig = JSON.stringify([
      isLive,
      isLandscape,
      lang,
      lastThemeKey,
      visibleBubbles.map((item) => [
        item.origIndex,
        item.b.style,
        item.b.badge,
        item.b.title,
        item.b.text,
        item.b.accentBorder,
        item.b.colorSwatch,
        item.b.copyableText,
        item.b.clickable,
        item.isCopied,
        item.b.actions,
      ]),
    ]);
    if (bubblesSig === lastBubblesSig) return;
    lastBubblesSig = bubblesSig;

    const hasBubbles = visibleBubbles.length > 0;
    content.classList.toggle("bubble-focus", hasBubbles);
    stack.innerHTML = "";
    if (!hasBubbles) return;

    const p = getPalette();
    visibleBubbles.forEach(({ b, origIndex, rawIndex, isCopied }, visIdx) => {
      const style = b.style || "normal";
      const isBsod = style === "bsod";
      const isAch = style === "achievement";
      const isEsc = style === "escalated";

      const bg = isBsod ? "#0057D9" : (isAch ? (p.isDark ? "#1F1A0D" : "#FFFBEB") : p.surface);
      const borderCol = isBsod ? "#93C5FD"
        : (isAch ? "#F59E0B"
        : (isEsc ? p.crit
        : (b.accentBorder || p.border)));
      const fgPrimary = isBsod ? "#FFFFFF" : p.textPrimary;
      const fgSecondary = isBsod ? "#DBEAFE" : p.textSecondary;

      const card = document.createElement("div");
      const useTail = isLandscape && visIdx === 0;
      card.className = "pixel-card bubble-card" + (useTail ? " tail-left" : "") + (b.clickable ? " clickable" : "");
      card.style.setProperty("--card-bg", bg);
      card.style.setProperty("--card-border", borderCol);
      if (b.clickable) {
        bindTap(card, () => wsSend({ type: "bubble_body_click", index: origIndex }));
      }

      if (useTail) {
        const tail = document.createElement("div");
        tail.className = "pixel-tail";
        tail.innerHTML = '<span class="pt-sh"></span><span class="pt-b1"></span><span class="pt-b2"></span><span class="pt-f1"></span><span class="pt-f2"></span>';
        card.appendChild(tail);
      }

      const hasBadge = !!(b.badge && b.badge.trim());
      const hasTitle = !!(b.title && b.title.trim());

      if (hasBadge || hasTitle) {
        const head = document.createElement("div");
        head.className = "bubble-head";
        if (hasBadge) {
          const badge = document.createElement("span");
          badge.className = "bubble-badge";
          badge.textContent = b.badge.toUpperCase();
          const bCol = isBsod ? "#FFFFFF" : (isEsc ? p.crit : (isAch ? "#F59E0B" : borderCol));
          badge.style.color = bCol;
          badge.style.borderColor = borderCol;
          badge.style.background = isBsod ? "rgba(255,255,255,0.22)" : "rgba(" + parseHexRgb(borderCol, [56, 189, 248]).join(",") + ",0.18)";
          head.appendChild(badge);
        }
        if (hasTitle) {
          const ttl = document.createElement("span");
          ttl.className = "bubble-title";
          ttl.style.color = fgPrimary;
          ttl.textContent = b.title;
          head.appendChild(ttl);
        } else {
          const sp = document.createElement("span");
          sp.className = "bubble-spacer";
          head.appendChild(sp);
        }
        head.appendChild(makeBubbleMiniButtons(b, origIndex, rawIndex, isCopied, fgSecondary, borderCol));
        card.appendChild(head);

        if (b.text && b.text.trim()) {
          const bodyRow = document.createElement("div");
          bodyRow.className = "bubble-body-row";
          if (b.colorSwatch) {
            const sw = document.createElement("span");
            sw.className = "bubble-swatch";
            sw.style.background = b.colorSwatch;
            sw.style.color = fgPrimary;
            bodyRow.appendChild(sw);
          }
          const txt = document.createElement("div");
          txt.className = "bubble-text";
          txt.style.color = fgSecondary;
          txt.textContent = b.text;
          bodyRow.appendChild(txt);
          card.appendChild(bodyRow);
        }
      } else {
        const row = document.createElement("div");
        row.className = "bubble-compact-row";
        if (b.colorSwatch) {
          const sw = document.createElement("span");
          sw.className = "bubble-swatch";
          sw.style.background = b.colorSwatch;
          sw.style.color = fgPrimary;
          row.appendChild(sw);
        }
        const txt = document.createElement("div");
        txt.className = "bubble-text";
        txt.style.color = fgPrimary;
        txt.textContent = b.text || "";
        row.appendChild(txt);
        row.appendChild(makeBubbleMiniButtons(b, origIndex, rawIndex, isCopied, fgSecondary, borderCol));
        card.appendChild(row);
      }

      if (Array.isArray(b.actions) && b.actions.length) {
        const acts = document.createElement("div");
        acts.className = "bubble-actions";
        for (const a of b.actions) {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "pixel-btn";
          if (a.primary) {
            const bgCol = isEsc ? p.crit : p.border;
            btn.style.background = bgCol;
            btn.style.borderColor = bgCol;
            btn.style.color = "#070B13";
          } else {
            btn.style.background = p.surfaceElevated;
            btn.style.borderColor = borderCol;
            btn.style.color = fgPrimary;
          }
          btn.textContent = a.label;
          bindTap(btn, () => {
            wsSend({ type: "bubble_action", index: origIndex, actionId: a.id });
          }, { stopPropagation: true });
          acts.appendChild(btn);
        }
        card.appendChild(acts);
      }

      stack.appendChild(card);
    });
  }

  // ---- Floating Particles over PetStage ----
  function renderParticles() {
    const layer = $("particleLayer");
    const pts = (wsStatus === "connected" && remoteState && Array.isArray(remoteState.particles))
      ? remoteState.particles
      : [];
    if (!pts.length && !layer.childElementCount) return;
    layer.innerHTML = "";
    if (!pts.length) return;
    const fallbackCol = remoteState.skinAccent || "#50A8EB";
    for (const pt of pts) {
      const el = document.createElement("span");
      el.className = "float-particle";
      el.textContent = pt.sym || "✦";
      el.style.color = pt.color || fallbackCol;
      const progress = Math.max(0, Math.min(1, (pt.ageMs || 0) / 1300));
      const alpha = Math.max(0, Math.min(1, 1 - progress));
      const risePx = -24 - progress * 56;
      const xPx = (pt.xOffset || 0) * 150;
      el.style.opacity = alpha.toFixed(2);
      el.style.transform = "translate(calc(-50% + " + Math.round(xPx) + "px), calc(-50% + " + Math.round(risePx) + "px))";
      layer.appendChild(el);
    }
  }

  // ---- PixelQuickDock ----
  function renderQuickDock() {
    const isLive = wsStatus === "connected";
    $("dockRowOnline").classList.toggle("hidden", !isLive);
    $("dockRowOffline").classList.toggle("hidden", isLive);
    if (!isLive) return;

    const st = remoteState || {};
    $("btnHub").classList.toggle("active-border", (st.notifCount || 0) > 0);
    $("btnDnd").classList.toggle("active-crit", !!st.dnd);
    $("btnAway").classList.toggle("active-warn", !!st.awayActive);
    $("btnSysMon").classList.toggle("active-good", !!st.sysMonitorEnabled);
    $("btnRotateDock").classList.toggle("active-border", forcedRot !== 0);
  }

  // ---- Full Display Render ----
  function renderDisplay() {
    if (lang !== lastLangApplied) {
      lastLangApplied = lang;
      $("installText").textContent = t(
        "Нажмите «Поделиться» → «На экран Домой» для полноэкранного PWA",
        "Tap Share → Add to Home Screen for full-screen PWA"
      );
      $("pairSub").textContent = t(
        "На ПК: Настройки → Внешний экран",
        "On PC: Settings → External Display"
      );
      $("btnPinGo").textContent = t("ПОДКЛЮЧИТЬ", "CONNECT");
    }

    renderStatusTag();
    renderParticles();
    renderBubbles(remoteState && Array.isArray(remoteState.bubbles) ? remoteState.bubbles : []);
    renderHudRows();
    renderMiniPlayer();
    renderVolumeUI();
    renderQuickDock();
    drawClock();
    drawPetStage();
    updateNightDim();

    if (settingsOpen) renderSettingsBody();
  }

  // ---- 4-Tab Pixel Hub Bottom Sheet (HubSheet.kt) ----
  function openHub() {
    hubOpen = true;
    closeSettings();
    $("hubScrim").classList.add("open");
    wsSend({ type: "hub_request" });
    renderHubSheet();
  }

  function closeHub() {
    hubOpen = false;
    $("hubScrim").classList.remove("open");
  }

  function makeStatTile(label, value, color, flexVal) {
    const tile = document.createElement("div");
    tile.className = "pixel-card compact stat-tile";
    tile.style.flex = String(flexVal || 1);
    const l = document.createElement("div");
    l.className = "stat-tile-lbl";
    l.textContent = label;
    const v = document.createElement("div");
    v.className = "stat-tile-val";
    v.style.color = color;
    v.textContent = value;
    tile.appendChild(l);
    tile.appendChild(v);
    return tile;
  }

  function renderHubSheet() {
    const hubSig = JSON.stringify([activeHubTab, lang, lastThemeKey, remoteHub]);
    if (hubSig === lastHubSig) return;
    lastHubSig = hubSig;

    const hub = remoteHub || { notifs: [], clips: [], stats: {}, typing: {} };
    const notifs = Array.isArray(hub.notifs) ? hub.notifs : [];
    const clips = Array.isArray(hub.clips) ? hub.clips : [];

    $("tabAlerts").textContent = notifs.length ? t("УВЕДЫ", "ALERTS") + "(" + notifs.length + ")" : t("УВЕДЫ", "ALERTS");
    $("tabClip").textContent = clips.length ? t("БУФЕР", "CLIP") + "(" + clips.length + ")" : t("БУФЕР", "CLIP");
    $("tabStats").textContent = t("ДЕНЬ", "STATS");
    $("tabType").textContent = t("ПЕЧАТЬ", "TYPE");

    for (const tb of document.querySelectorAll(".hub-tab")) {
      tb.classList.toggle("active", Number(tb.getAttribute("data-tab")) === activeHubTab);
    }

    const showClear = (activeHubTab === 0 && notifs.length > 0) || (activeHubTab === 1 && clips.length > 0);
    const clearBtn = $("btnHubClear");
    clearBtn.classList.toggle("hidden", !showClear);
    clearBtn.textContent = t("ОЧИСТИТЬ", "CLEAR");

    const body = $("hubBody");
    const prevScroll = body.scrollTop;
    body.innerHTML = "";
    const p = getPalette();

    if (activeHubTab === 0) {
      if (!notifs.length) {
        const e = document.createElement("div");
        e.className = "hub-empty";
        e.textContent = t("Уведомлений пока нет", "No notifications yet");
        body.appendChild(e);
        return;
      }
      for (const n of notifs) {
        const card = document.createElement("div");
        card.className = "pixel-card compact clickable hub-item-card";
        bindTap(card, () => {
          wsSend({ type: "hub_notif_click", index: n.index });
          closeHub();
        });

        const row = document.createElement("div");
        row.className = "hub-item-row";
        const main = document.createElement("div");
        main.className = "hub-item-main";

        const meta = document.createElement("div");
        meta.className = "hub-item-meta";
        const app = document.createElement("span");
        app.className = "hub-app";
        app.textContent = ((n.appName || "").trim() || "WINDOWS").toUpperCase();
        const tm = document.createElement("span");
        tm.className = "hub-time";
        tm.textContent = n.timeStr || "";
        meta.appendChild(app);
        meta.appendChild(tm);
        main.appendChild(meta);

        if (n.title) {
          const tt = document.createElement("div");
          tt.className = "hub-item-title";
          tt.textContent = n.title;
          main.appendChild(tt);
        }
        if (n.body) {
          const bd = document.createElement("div");
          bd.className = "hub-item-body";
          bd.textContent = n.body;
          main.appendChild(bd);
        }
        row.appendChild(main);

        const cp = document.createElement("button");
        cp.type = "button";
        cp.className = "pixel-icon-btn hub-copy-btn";
        cp.style.color = n.copied ? p.good : p.textSecondary;
        cp.innerHTML = n.copied ? SVG.check : SVG.copy;
        bindTap(cp, () => {
          const combined = [n.title, n.body].filter((x) => x && x.trim()).join(": ");
          copyTextLocal(combined, false);
          wsSend({ type: "hub_notif_copy", index: n.index });
        }, { stopPropagation: true });
        row.appendChild(cp);

        const ext = document.createElement("span");
        ext.style.color = p.textMuted;
        ext.innerHTML = SVG.openInNew;
        row.appendChild(ext);

        card.appendChild(row);
        body.appendChild(card);
      }
      body.scrollTop = prevScroll;
    } else if (activeHubTab === 1) {
      if (!clips.length) {
        const e = document.createElement("div");
        e.className = "hub-empty";
        e.textContent = t("История буфера пуста", "Clipboard history is empty");
        body.appendChild(e);
        return;
      }
      for (const c of clips) {
        const card = document.createElement("div");
        card.className = "pixel-card compact clickable hub-item-card";
        if (c.copied) card.style.setProperty("--card-border", p.good);
        bindTap(card, () => {
          copyTextLocal(c.text || "", false);
          wsSend({ type: "hub_clip_copy", index: c.index });
        });

        const row = document.createElement("div");
        row.className = "hub-item-row";
        const main = document.createElement("div");
        main.className = "hub-item-main";

        const txt = document.createElement("div");
        txt.className = "hub-clip-text";
        if (c.kind === "image") {
          const badge = document.createElement("span");
          badge.className = "hub-img-tag";
          badge.textContent = "[IMG]";
          txt.appendChild(badge);
        }
        txt.appendChild(document.createTextNode(c.text || ""));
        main.appendChild(txt);

        const tm = document.createElement("div");
        tm.className = "hub-time";
        tm.style.fontSize = "10.5px";
        tm.style.marginTop = "3px";
        tm.textContent = c.timeStr || "";
        main.appendChild(tm);
        row.appendChild(main);

        const ic = document.createElement("span");
        ic.style.color = c.copied ? p.good : p.textMuted;
        ic.innerHTML = c.copied ? SVG.check : SVG.copy;
        row.appendChild(ic);

        card.appendChild(row);
        body.appendChild(card);
      }
      body.scrollTop = prevScroll;
    } else if (activeHubTab === 2) {
      const st = hub.stats || {};
      const tiles = document.createElement("div");
      tiles.className = "stat-tiles-row";
      tiles.appendChild(makeStatTile(t("РАБОТА", "WORK"), st.workText || "0", p.border, 1));
      tiles.appendChild(makeStatTile(t("ОТДЫХ", "REST"), st.restText || "0", p.good, 1));
      tiles.appendChild(makeStatTile(t("ПЕРЕРЫВ", "BRKS"), String(st.breaks || 0), p.warn, 0.75));
      body.appendChild(tiles);

      const progCard = document.createElement("div");
      progCard.className = "pixel-card compact hub-item-card";
      const prog = st.breakIntervalMin > 0 ? Math.max(0, Math.min(1, (st.activeWorkMin || 0) / st.breakIntervalMin)) : 0;
      const top = document.createElement("div");
      top.style.display = "flex";
      top.style.justifyContent = "space-between";
      top.style.fontSize = "11px";
      top.style.fontWeight = "700";
      top.style.marginBottom = "6px";
      const tl = document.createElement("span");
      tl.style.color = p.textSecondary;
      tl.textContent = t("ДО ПЕРЕРЫВА", "UNTIL BREAK");
      const trVal = document.createElement("span");
      trVal.style.color = p.textPrimary;
      trVal.textContent = (st.activeWorkMin || 0) + "/" + (st.breakIntervalMin || 45) + " " + t("мин", "m");
      top.appendChild(tl);
      top.appendChild(trVal);
      progCard.appendChild(top);
      progCard.appendChild(makePixelProgressBar(prog, prog >= 0.9 ? p.warn : p.border, 16, 10, 0.5));
      body.appendChild(progCard);

      const hist = Array.isArray(st.history) ? st.history : [];
      if (hist.length) {
        const lbl = document.createElement("div");
        lbl.className = "section-lbl";
        lbl.textContent = t("ПОСЛЕДНИЕ ДНИ", "RECENT DAYS");
        body.appendChild(lbl);

        for (const day of hist) {
          const box = document.createElement("div");
          box.className = "hub-list-box";
          const d = document.createElement("span");
          d.style.flex = "1";
          d.style.color = p.textPrimary;
          d.textContent = day.date || "";
          const w = document.createElement("span");
          w.style.fontWeight = "700";
          w.style.color = p.textSecondary;
          w.textContent = (day.workText || "0") + " · " + (day.breaks || 0) + "×";
          box.appendChild(d);
          box.appendChild(w);
          body.appendChild(box);
        }
      }
      body.scrollTop = prevScroll;
    } else {
      const ty = hub.typing || {};
      const tiles = document.createElement("div");
      tiles.className = "stat-tiles-row";
      tiles.appendChild(makeStatTile(t("СРЕДН.", "AVG"), ty.todayAvgCpm > 0 ? String(ty.todayAvgCpm) : "—", p.border, 1));
      tiles.appendChild(makeStatTile(t("РЕКОРД", "BEST"), ty.todayBestCpm > 0 ? String(ty.todayBestCpm) : "—", p.good, 1));
      tiles.appendChild(makeStatTile(t("СЕССИИ", "RUNS"), String(ty.todaySessions || 0), p.textSecondary, 0.8));
      body.appendChild(tiles);

      const topList = Array.isArray(ty.top) ? ty.top : [];
      if (!topList.length) {
        const e = document.createElement("div");
        e.className = "hub-empty";
        e.textContent = t("Рекордов печати пока нет", "No typing records yet");
        body.appendChild(e);
      } else {
        const lbl = document.createElement("div");
        lbl.className = "section-lbl";
        lbl.textContent = t("ТОП СКОРОСТИ ПЕЧАТИ", "ALL-TIME TOP CPM");
        body.appendChild(lbl);

        topList.forEach((rec, i) => {
          const box = document.createElement("div");
          box.className = "hub-list-box";
          const rank = document.createElement("span");
          rank.style.width = "28px";
          rank.style.fontWeight = "700";
          rank.style.color = i === 0 ? p.warn : p.textMuted;
          rank.textContent = "#" + (i + 1);
          const cpm = document.createElement("span");
          cpm.style.flex = "1";
          cpm.style.fontSize = "13px";
          cpm.style.fontWeight = "700";
          cpm.style.color = p.textPrimary;
          cpm.textContent = (rec.cpm || 0) + " " + t("зн/м", "cpm");
          const meta = document.createElement("span");
          meta.style.fontSize = "11px";
          meta.style.color = p.textMuted;
          meta.textContent = (rec.keys || 0) + " · " + (rec.timeStr || "");
          box.appendChild(rank);
          box.appendChild(cpm);
          box.appendChild(meta);
          body.appendChild(box);
        });
      }
      body.scrollTop = prevScroll;
    }
  }

  // ---- Display Settings Bottom Sheet (SettingsSheet.kt) ----
  function openSettings() {
    settingsOpen = true;
    closeHub();
    $("settingsScrim").classList.add("open");
    renderSettingsBody();
  }

  function closeSettings() {
    settingsOpen = false;
    $("settingsScrim").classList.remove("open");
  }

  function makeSectionLabel(text) {
    const el = document.createElement("div");
    el.className = "section-lbl";
    el.textContent = text;
    return el;
  }

  function makeSegmentRow(options, selectedVal, onSelect) {
    const row = document.createElement("div");
    row.className = "seg-row";
    for (const [val, label] of options) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "seg-btn" + (val === selectedVal ? " active" : "");
      btn.textContent = label;
      bindTap(btn, () => onSelect(val));
      row.appendChild(btn);
    }
    return row;
  }

  function makeToggleRow(title, sub, checked, onChange) {
    const row = document.createElement("div");
    row.className = "toggle-row";
    bindTap(row, () => onChange(!checked));

    const tx = document.createElement("div");
    tx.className = "toggle-row-text";
    const tt = document.createElement("div");
    tt.className = "toggle-row-title";
    tt.textContent = title;
    const sb = document.createElement("div");
    sb.className = "toggle-row-sub";
    sb.textContent = sub;
    tx.appendChild(tt);
    tx.appendChild(sb);

    const pill = document.createElement("div");
    pill.className = "toggle-pill" + (checked ? " on" : "");
    pill.textContent = checked ? "ON" : "OFF";

    row.appendChild(tx);
    row.appendChild(pill);
    return row;
  }

  function disconnectToPc(unpair) {
    closeSettings();
    shouldReconnect = false;
    clearTimers();
    cancelPetMotion();
    const wasLive = wsStatus === "connected" && !!ws;
    if (unpair) {
      savedToken = "";
      pendingPin = "";
      pinDraft = "";
      lsRemove(LS_TOKEN);
    }
    const finish = () => {
      flyOutTimer = null;
      if (ws) {
        try {
          ws.onopen = ws.onmessage = ws.onerror = ws.onclose = null;
          ws.close(1000, "user_disconnect");
        } catch (_) {}
        ws = null;
      }
      wsStatus = "disconnected";
      clearTimeout(optimisticPruneTimer);
      optimisticDismissed = [];
      optimisticCopied.clear();
      resetPetFlyClass();
      if (unpair) {
        showPairingCard("", false);
      } else {
        loadCachedSleepFrame();
      }
      renderDisplay();
    };
    if (wasLive) {
      ws.onmessage = null;
      petCanvas.style.transition = "";
      petCanvas.style.transform = "";
      petCanvas.style.opacity = "";
      void petCanvas.offsetWidth;
      petCanvas.classList.add("fly-to-pc");
      flyOutTimer = setTimeout(finish, 210);
    } else {
      finish();
    }
  }

  function renderSettingsBody() {
    const settingsSig = JSON.stringify([
      lang,
      lastThemeKey,
      localSettings,
      keepAwakeEnabled,
      pwaSoundEnabled,
      forcedRot,
      pcName,
      wsStatus === "connected",
    ]);
    if (settingsSig === lastSettingsSig) return;
    lastSettingsSig = settingsSig;

    $("settingsHeading").textContent = t("НАСТРОЙКИ ЭКРАНА", "DISPLAY SETTINGS");
    const body = $("settingsBody");
    const prevScroll = body.scrollTop;
    body.innerHTML = "";
    const p = getPalette();

    // 1. Background & Theme
    body.appendChild(makeSectionLabel(t("ФОН И ТЕМА", "BACKGROUND & THEME")));
    body.appendChild(makeSegmentRow(
      [
        ["AMOLED", "AMOLED"],
        ["GRAPHITE", t("ГРАФИТ", "DARK")],
        ["LIGHT", t("СВЕТЛАЯ", "LIGHT")],
        ["FOLLOW_PC", t("КАК ПК", "PC")],
      ],
      localSettings.bgMode,
      (val) => {
        localSettings.bgMode = val;
        saveLocalSettings();
        applyTheme();
        renderDisplay();
      }
    ));

    // 2. Pet Scale (70%..150%, step 10%, 8-segment bar)
    const pct = Math.round(localSettings.petScale * 100);
    body.appendChild(makeSectionLabel(t("РАЗМЕР ПИТОМЦА", "PET SCALE") + ": " + pct + "%"));
    const scaleRow = document.createElement("div");
    scaleRow.className = "scale-row";

    const minusBtn = document.createElement("button");
    minusBtn.type = "button";
    minusBtn.className = "pixel-btn scale-step-btn";
    minusBtn.textContent = "−";
    minusBtn.disabled = localSettings.petScale <= 0.71;
    bindTap(minusBtn, () => {
      localSettings.petScale = Math.max(0.7, Math.round((localSettings.petScale - 0.1) * 10) / 10);
      saveLocalSettings();
      drawPetStage();
      renderSettingsBody();
    });

    const scaleBarWrap = document.createElement("div");
    scaleBarWrap.style.flex = "1";
    scaleBarWrap.appendChild(makePixelProgressBar((localSettings.petScale - 0.7) / 0.8, p.border, 8, 18, 0.6));

    const plusBtn = document.createElement("button");
    plusBtn.type = "button";
    plusBtn.className = "pixel-btn scale-step-btn";
    plusBtn.textContent = "+";
    plusBtn.disabled = localSettings.petScale >= 1.49;
    bindTap(plusBtn, () => {
      localSettings.petScale = Math.min(1.5, Math.round((localSettings.petScale + 0.1) * 10) / 10);
      saveLocalSettings();
      drawPetStage();
      renderSettingsBody();
    });

    scaleRow.appendChild(minusBtn);
    scaleRow.appendChild(scaleBarWrap);
    scaleRow.appendChild(plusBtn);
    body.appendChild(scaleRow);

    // 3. Widgets
    body.appendChild(makeSectionLabel(t("ВИДЖЕТЫ", "WIDGETS")));
    body.appendChild(makeToggleRow(
      t("Пиксельные часы", "Pixel clock"),
      t("Крупные 5×7 часы на экране", "Large 5×7 bitmap clock"),
      localSettings.showClock,
      (v) => { localSettings.showClock = v; saveLocalSettings(); renderDisplay(); }
    ));
    body.appendChild(makeToggleRow(
      t("Дата", "Date"),
      t("День недели и число под часами", "Weekday and date under clock"),
      localSettings.showDate,
      (v) => { localSettings.showDate = v; saveLocalSettings(); renderDisplay(); }
    ));
    body.appendChild(makeToggleRow(
      t("Мониторинг ПК", "PC Monitor widget"),
      t("Показывать CPU/RAM/GPU когда включён на ПК", "Show CPU/RAM/GPU when enabled on PC"),
      localSettings.showSysMonitor,
      (v) => { localSettings.showSysMonitor = v; saveLocalSettings(); renderDisplay(); }
    ));

    // 4. Screen Protection & Audio
    body.appendChild(makeSectionLabel(t("ЗАЩИТА ЭКРАНА И ЗВУК", "SCREEN & AUDIO")));
    body.appendChild(makeToggleRow(
      t("Защита от выгорания (AMOLED)", "Burn-in protection"),
      t("Микро-сдвиг элементов раз в минуту", "Gentle micro-shift every minute"),
      localSettings.burnInProtection,
      (v) => {
        localSettings.burnInProtection = v;
        if (!v) burnInStep = 0;
        saveLocalSettings();
        applyBurnInShift();
        renderSettingsBody();
      }
    ));
    body.appendChild(makeToggleRow(
      t("Ночное затемнение", "Night dimming"),
      t("Приглушать ночью (23:00–07:00) и при сне ПК", "Dim at night (23:00–07:00) & PC sleep"),
      localSettings.nightDim,
      (v) => { localSettings.nightDim = v; saveLocalSettings(); updateNightDim(); renderSettingsBody(); }
    ));
    body.appendChild(makeToggleRow(
      t("Не гасить экран", "Keep screen awake"),
      t("Wake Lock + NoSleep видео для режима подставки", "Wake Lock + NoSleep fallback for desk stand"),
      keepAwakeEnabled,
      (v) => { if (v) enableKeepAwake(); else disableKeepAwake(); }
    ));
    body.appendChild(makeToggleRow(
      t("8-битный звук", "8-bit Sound"),
      t("Локальный синтезатор звуков в PWA", "Local Web Audio 8-bit sound synth"),
      pwaSoundEnabled,
      (v) => {
        unlockAudio();
        pwaSoundEnabled = v;
        lsSet(LS_SOUND, v ? "1" : "0");
        renderSettingsBody();
        if (v) playChipSound("click", 75);
      }
    ));

    // 5. Screen Orientation (synced with forcedRot)
    body.appendChild(makeSectionLabel(t("ОРИЕНТАЦИЯ ЭКРАНА", "ORIENTATION")));
    body.appendChild(makeSegmentRow(
      [
        [0, t("АВТО (0°)", "AUTO (0°)")],
        [90, t("+90° (АЛЬБ.)", "+90° (LAND)")],
        [-90, t("−90° (ПЕРЕВ.)", "−90° (FLIP)")],
      ],
      forcedRot,
      (val) => setForcedRotation(val, true)
    ));

    // 6. Connected PC
    body.appendChild(makeSectionLabel(t("ПОДКЛЮЧЁННЫЙ ПК", "CONNECTED PC")));
    const pcCard = document.createElement("div");
    pcCard.className = "pixel-card compact pc-info-card";
    const head = document.createElement("div");
    head.className = "pc-info-head";
    const nm = document.createElement("span");
    nm.className = "pc-info-name";
    nm.textContent = pcName;
    const stLbl = document.createElement("span");
    stLbl.className = "pc-info-stat";
    const isLive = wsStatus === "connected";
    stLbl.style.color = isLive ? p.good : p.warn;
    stLbl.textContent = isLive ? "ONLINE" : "OFFLINE";
    head.appendChild(nm);
    head.appendChild(stLbl);
    pcCard.appendChild(head);

    const btns = document.createElement("div");
    btns.className = "pc-info-btns";
    const primaryBtn = document.createElement("button");
    primaryBtn.type = "button";
    primaryBtn.className = "pixel-btn";
    if (isLive) {
      primaryBtn.textContent = t("ОТКЛЮЧИТЬ", "DISCONNECT");
      bindTap(primaryBtn, () => disconnectToPc(false));
    } else {
      primaryBtn.textContent = t("ПЕРЕПОДКЛ.", "RECONNECT");
      bindTap(primaryBtn, () => {
        closeSettings();
        shouldReconnect = true;
        reconnectDelay = 1000;
        connectSocket();
      });
    }
    const switchBtn = document.createElement("button");
    switchBtn.type = "button";
    switchBtn.className = "pixel-btn danger";
    switchBtn.textContent = t("СМЕНИТЬ ПК", "SWITCH PC");
    bindTap(switchBtn, () => disconnectToPc(true));
    btns.appendChild(primaryBtn);
    btns.appendChild(switchBtn);
    pcCard.appendChild(btns);
    body.appendChild(pcCard);
    body.scrollTop = prevScroll;
  }

  // ---- Connect / Pairing Card (ConnectScreen.kt) ----
  function showPairingStatus(msg, isErr) {
    const el = $("pairStatus");
    if (!msg) {
      el.classList.add("hidden");
      return;
    }
    el.textContent = msg;
    el.classList.toggle("err", !!isErr);
    el.classList.remove("hidden");
  }

  function showPairingCard(msg, isErr) {
    $("pairOverlay").classList.remove("hidden");
    $("pairHost").textContent = location.host;
    showPairingStatus(msg, isErr);
    renderPinSlots();
  }

  function hidePairingCard() {
    $("pairOverlay").classList.add("hidden");
    showPairingStatus("", false);
  }

  function renderPinSlots() {
    const slots = $("pinSlots").children;
    for (let i = 0; i < 6; i++) {
      const ch = pinDraft[i] || "";
      slots[i].textContent = ch;
      slots[i].classList.toggle("filled", !!ch);
      slots[i].classList.toggle("active", i === pinDraft.length);
    }
    $("btnPinGo").disabled = pinDraft.length !== 6;
    $("pinInput").value = pinDraft;
  }

  function submitPin() {
    if (pinDraft.length !== 6) return;
    connectSocket(pinDraft);
  }

  // ---- Pet Stage Interactions: Tap Bounce + Rotation-Aware Rub-to-Shake + Long-Press ----
  const petStage = $("petStage");
  let petPointerDown = false;
  let petStartX = 0;
  let petStartY = 0;
  let petLastX = 0;
  let petLastY = 0;
  let petTotalMove = 0;
  let shakeAccum = 0;
  let lastShakeSent = 0;
  let longPressTimer = null;
  let longPressFired = false;
  let tapBounceTimer = null;

  function triggerPetTap() {
    wakeDisplayBrightness();
    if (!dropInRaf && !dropInDelayTimer && !flyOutTimer) {
      petCanvas.classList.add("tap-bounce");
      clearTimeout(tapBounceTimer);
      tapBounceTimer = setTimeout(() => petCanvas.classList.remove("tap-bounce"), 110);
    }
    if (wsStatus === "connected") wsSend({ type: "pet_tap" });
  }

  function triggerPetShake() {
    wakeDisplayBrightness();
    if (navigator.vibrate) try { navigator.vibrate(25); } catch (_) {}
    if (wsStatus === "connected") wsSend({ type: "pet_shake" });
  }

  petStage.addEventListener("pointerdown", (e) => {
    unlockAudio();
    wakeDisplayBrightness();
    petPointerDown = true;
    petStartX = petLastX = e.clientX;
    petStartY = petLastY = e.clientY;
    petTotalMove = 0;
    shakeAccum = 0;
    longPressFired = false;
    try { petStage.setPointerCapture(e.pointerId); } catch (_) {}
    clearTimeout(longPressTimer);
    longPressTimer = setTimeout(() => {
      if (petPointerDown && petTotalMove < 12) {
        longPressFired = true;
        triggerPetShake();
      }
    }, 550);
  });

  petStage.addEventListener("pointermove", (e) => {
    if (!petPointerDown) return;
    const dx = e.clientX - petLastX;
    const dy = e.clientY - petLastY;
    petLastX = e.clientX;
    petLastY = e.clientY;
    petTotalMove += Math.hypot(dx, dy);
    if (petTotalMove > 12) clearTimeout(longPressTimer);

    // Rotation-aware horizontal rub across the pet stage
    const horizStep = (effectiveRot === 90 || effectiveRot === -90) ? Math.abs(dy) : Math.abs(dx);
    if (horizStep > 8) {
      shakeAccum += horizStep;
      const now = Date.now();
      if (shakeAccum > 260 && now - lastShakeSent > 2500) {
        shakeAccum = 0;
        lastShakeSent = now;
        longPressFired = true;
        triggerPetShake();
      }
    }
  });

  function endPetPointer(e, allowTap) {
    if (!petPointerDown) return;
    petPointerDown = false;
    clearTimeout(longPressTimer);
    try { petStage.releasePointerCapture(e.pointerId); } catch (_) {}
    if (allowTap && !longPressFired && petTotalMove < 14) {
      triggerPetTap();
    }
    shakeAccum = 0;
  }

  petStage.addEventListener("pointerup", (e) => endPetPointer(e, true));
  petStage.addEventListener("pointercancel", (e) => endPetPointer(e, false));

  // ---- Rotation-Aware Volume Slider (45ms throttle + 400ms post-drag hold) ----
  const volTrack = $("volTrack");

  function volFromPointerEvent(e) {
    const rect = volTrack.getBoundingClientRect();
    let frac;
    if (effectiveRot === 90) {
      frac = rect.height > 0 ? (e.clientY - rect.top) / rect.height : 0.5;
    } else if (effectiveRot === -90) {
      frac = rect.height > 0 ? (rect.bottom - e.clientY) / rect.height : 0.5;
    } else if (effectiveRot === 180) {
      frac = rect.width > 0 ? (rect.right - e.clientX) / rect.width : 0.5;
    } else {
      frac = rect.width > 0 ? (e.clientX - rect.left) / rect.width : 0.5;
    }
    return Math.max(0, Math.min(100, Math.round(frac * 100)));
  }

  volTrack.addEventListener("pointerdown", (e) => {
    wakeDisplayBrightness();
    volDragging = true;
    try { volTrack.setPointerCapture(e.pointerId); } catch (_) {}
    const lvl = volFromPointerEvent(e);
    volDragLevel = lvl;
    volLastSentMs = Date.now();
    volLastSentVal = lvl;
    wsSend({ type: "set_volume", level: lvl });
    renderVolumeUI();
  });

  volTrack.addEventListener("pointermove", (e) => {
    if (!volDragging) return;
    const lvl = volFromPointerEvent(e);
    volDragLevel = lvl;
    const now = Date.now();
    if (lvl !== volLastSentVal && now - volLastSentMs >= 45) {
      volLastSentMs = now;
      volLastSentVal = lvl;
      wsSend({ type: "set_volume", level: lvl });
    }
    renderVolumeUI();
  });

  function endVolDrag(e) {
    if (!volDragging) return;
    volDragging = false;
    try { volTrack.releasePointerCapture(e.pointerId); } catch (_) {}
    const finalVal = volFromPointerEvent(e);
    volDragLevel = finalVal;
    if (finalVal !== volLastSentVal) {
      volLastSentVal = finalVal;
      wsSend({ type: "set_volume", level: finalVal });
    }
    volHoldUntil = Date.now() + 400;
    clearTimeout(volHoldTimer);
    volHoldTimer = setTimeout(() => renderVolumeUI(), 410);
    renderVolumeUI();
  }

  volTrack.addEventListener("pointerup", endVolDrag);
  volTrack.addEventListener("pointercancel", endVolDrag);

  // ---- Event Bindings (100% bindTap fast pointerup handlers) ----
  $("rotRoot").addEventListener("pointerdown", () => {
    unlockAudio();
    wakeDisplayBrightness();
  }, { passive: true });
  document.addEventListener("touchstart", unlockAudio, { passive: true });

  bindTap($("statusTag"), () => {
    if (wsStatus !== "connected") openSettings();
  });

  bindTap($("btnHub"), () => openHub());
  bindTap($("btnHubClose"), () => closeHub());
  bindTap($("hubScrim"), () => closeHub(), { selfOnly: true });
  bindTap($("btnHubClear"), () => {
    wsSend({ type: "hub_clear", tab: activeHubTab === 0 ? "notifs" : "clip" });
  });
  for (const tb of document.querySelectorAll(".hub-tab")) {
    bindTap(tb, () => {
      activeHubTab = Number(tb.getAttribute("data-tab")) || 0;
      wsSend({ type: "hub_request" });
      renderHubSheet();
    });
  }

  bindTap($("btnSettings"), () => openSettings());
  bindTap($("btnSettingsOffline"), () => openSettings());
  bindTap($("btnSettingsClose"), () => closeSettings());
  bindTap($("settingsScrim"), () => closeSettings(), { selfOnly: true });

  bindTap($("restBannerClose"), () => {
    restBannerDismissedSession = true;
    lastRestSig = "";
    $("restBanner").classList.add("hidden");
    if (remoteState && remoteState.awayActive) {
      wsSend({ type: "toggle_away" });
    }
  });

  bindTap($("btnDnd"), () => wsSend({ type: "toggle_dnd" }));
  bindTap($("btnAway"), () => {
    restBannerDismissedSession = false;
    wsSend({ type: "toggle_away" });
  });
  bindTap($("btnResetBreak"), () => {
    wsSend({ type: "reset_break" });
    showToast(t("ТАЙМЕР ПЕРЕРЫВА СБРОШЕН", "BREAK TIMER RESET"));
  });
  bindTap($("btnSysMon"), () => wsSend({ type: "toggle_sys_monitor" }));

  bindTap($("btnRotateDock"), cycleRotation);
  bindTap($("btnRotateOffline"), cycleRotation);
  bindTap($("btnRotateConnect"), cycleRotation);

  bindTap($("btnMediaPrev"), () => wsSend({ type: "media", cmd: "prev" }));
  bindTap($("btnMediaPlay"), () => wsSend({ type: "media", cmd: "play_pause" }));
  bindTap($("btnMediaNext"), () => wsSend({ type: "media", cmd: "next" }));
  bindTap($("btnMute"), () => wsSend({ type: "toggle_mute" }));

  // PIN Keypad & hidden numeric input
  bindTap($("pinSlots"), () => $("pinInput").focus());
  $("pinInput").addEventListener("input", () => {
    pinDraft = $("pinInput").value.replace(/\D+/g, "").slice(0, 6);
    renderPinSlots();
    if (pinDraft.length === 6) submitPin();
  });
  bindTap($("btnPinGo"), () => submitPin());
  for (const kbtn of document.querySelectorAll("#keypad [data-k]")) {
    bindTap(kbtn, () => {
      const k = kbtn.getAttribute("data-k");
      if (k === "back") {
        pinDraft = pinDraft.slice(0, -1);
        renderPinSlots();
      } else if (k === "clear") {
        pinDraft = "";
        renderPinSlots();
      } else if (/^\d$/.test(k) && pinDraft.length < 6) {
        pinDraft += k;
        renderPinSlots();
        if (pinDraft.length === 6) submitPin();
      }
    });
  }

  // iOS Safari Add-to-Home-Screen Banner
  const isIosBrowser = /iPhone|iPad|iPod/i.test(navigator.userAgent);
  const isStandalone = !!window.navigator.standalone ||
    (window.matchMedia && window.matchMedia("(display-mode: standalone)").matches);
  if (isIosBrowser && !isStandalone && !lsGet(LS_INSTALL_DISMISSED)) {
    $("installBanner").classList.remove("hidden");
    $("rotRoot").classList.add("has-install-banner");
  }
  bindTap($("installClose"), () => {
    $("installBanner").classList.add("hidden");
    $("rotRoot").classList.remove("has-install-banner");
    lsSet(LS_INSTALL_DISMISSED, "1");
    requestAnimationFrame(() => { drawPetStage(); drawVolumeCanvas(); });
  });

  window.addEventListener("resize", applyRotationLayout);
  window.addEventListener("orientationchange", () => setTimeout(applyRotationLayout, 60));
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible" || !document.hidden) {
      if (audioCtx && (audioCtx.state === "suspended" || audioCtx.state === "interrupted")) {
        audioCtx.resume().catch(() => {});
      }
      if (keepAwakeEnabled) {
        const seq = keepAwakeSeq;
        if (!wakeLockSentinel && navigator.wakeLock && navigator.wakeLock.request) {
          navigator.wakeLock.request("screen").then((lock) => {
            if (!keepAwakeEnabled || seq !== keepAwakeSeq) {
              lock.release().catch(() => {});
              return;
            }
            if (wakeLockSentinel && wakeLockSentinel !== lock) {
              wakeLockSentinel.release().catch(() => {});
            }
            wakeLockSentinel = lock;
            lock.addEventListener("release", () => {
              if (wakeLockSentinel === lock) {
                wakeLockSentinel = null;
                if (keepAwakeEnabled && seq === keepAwakeSeq) {
                  startNoSleepVideo();
                }
              }
            });
            try { noSleepVideo.pause(); } catch (_) {}
          }).catch(() => {
            if (keepAwakeEnabled && seq === keepAwakeSeq) {
              startNoSleepVideo();
            }
          });
        } else if (!wakeLockSentinel) {
          startNoSleepVideo();
        }
      }
      if (shouldReconnect && savedToken && (!ws || ws.readyState === WebSocket.CLOSED)) {
        reconnectDelay = 1000;
        connectSocket();
      }
    }
  });
  window.addEventListener("online", () => {
    if (shouldReconnect && savedToken && (!ws || ws.readyState === WebSocket.CLOSED)) {
      reconnectDelay = 1000;
      connectSocket();
    }
  });

  // ---- Boot ----
  $("pairHost").textContent = location.host;
  applyTheme();
  applyRotationLayout();
  renderDisplay();

  setInterval(() => {
    drawClock();
    updateNightDim();
  }, 1000);

  setInterval(() => {
    if (localSettings.burnInProtection) {
      burnInStep = (burnInStep + 1) % BURN_IN_STEPS.length;
      applyBurnInShift();
    }
  }, 60000);

  const params = new URLSearchParams(location.search);
  const urlPin = (params.get("pin") || "").replace(/\D+/g, "").slice(0, 6);
  if (urlPin) {
    try { history.replaceState(null, "", location.pathname); } catch (_) {}
    connectSocket(urlPin);
  } else if (savedToken) {
    shouldReconnect = true;
    connectSocket();
  } else {
    loadCachedSleepFrame();
    showPairingCard("", false);
    renderDisplay();
  }
})();
</script>
</body>
</html>
"######;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_json_with_amoled_black_theme() {
        let v: serde_json::Value =
            serde_json::from_str(MANIFEST_JSON).expect("manifest json parses");
        assert_eq!(v["display"], "standalone");
        assert_eq!(v["background_color"], "#000000");
        assert_eq!(v["theme_color"], "#000000");
        let icons = v["icons"].as_array().expect("icons array");
        assert!(icons.iter().any(|i| i["src"] == "/icon-180.png"));
        assert!(icons.iter().any(|i| i["src"] == "/icon-512.png"));
    }

    #[test]
    fn icons_encode_valid_pngs_with_exact_dimensions() {
        for (bytes, expected) in [(icon_180_png(), 180u32), (icon_512_png(), 512u32)] {
            assert!(bytes.len() > 64);
            assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
            let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            assert_eq!(w, expected);
            assert_eq!(h, expected);
        }
    }

    #[test]
    fn index_html_matches_android_pixel_design_system_and_ios_capabilities() {
        // iOS standalone & protocol essentials
        assert!(INDEX_HTML.contains("apple-mobile-web-app-capable"));
        assert!(INDEX_HTML.contains("viewport-fit=cover"));
        assert!(INDEX_HTML.contains("pixelpal_pwa_token"));
        assert!(INDEX_HTML.contains("DecompressionStream"));
        assert!(INDEX_HTML.contains("inflateZlibPure"));
        assert!(INDEX_HTML.contains("bubble_action"));
        assert!(INDEX_HTML.contains("NOSLEEP_MP4_B64"));

        // 0px retro pixel-art design system & 4 Android palettes
        assert!(INDEX_HTML.contains("border-radius: 0 !important"));
        assert!(!INDEX_HTML.contains("backdrop-filter"));
        assert!(INDEX_HTML.contains("AMOLED"));
        assert!(INDEX_HTML.contains("GRAPHITE"));
        assert!(INDEX_HTML.contains("LIGHT"));
        assert!(INDEX_HTML.contains("FOLLOW_PC"));
        assert!(INDEX_HTML.contains("#101624"));
        assert!(INDEX_HTML.contains("#38BDF8"));
        assert!(INDEX_HTML.contains("#E8EEF5"));
        assert!(INDEX_HTML.contains("#0284C7"));

        // 5x7 bitmap clock, speech-bubble stepped tail, burn-in & night dim
        assert!(INDEX_HTML.contains("PIXEL_DIGITS"));
        assert!(INDEX_HTML.contains(".tail-left"));
        assert!(INDEX_HTML.contains("BURN_IN_STEPS"));
        assert!(INDEX_HTML.contains("nightDimOverlay"));

        // 4 Hub tabs, Display Settings sheet, alarm close parity
        assert!(INDEX_HTML.contains("tabAlerts"));
        assert!(INDEX_HTML.contains("tabClip"));
        assert!(INDEX_HTML.contains("tabStats"));
        assert!(INDEX_HTML.contains("tabType"));
        assert!(INDEX_HTML.contains("settingsScrim"));
        assert!(INDEX_HTML.contains("alarm:"));
        assert!(INDEX_HTML.contains(":255"));

        // Forced ±90° rotation, rotated touch math for volume & pet rub
        assert!(INDEX_HTML.contains("id=\"rotRoot\""));
        assert!(INDEX_HTML.contains("rot-90"));
        assert!(INDEX_HTML.contains("rot-m90"));
        assert!(INDEX_HTML.contains("layout-landscape"));
        assert!(INDEX_HTML.contains("btnRotateDock"));
        assert!(INDEX_HTML.contains("forcedRot === 90"));
        assert!(INDEX_HTML.contains("forcedRot === -90"));
        assert!(INDEX_HTML.contains("volFromPointerEvent"));
        assert!(INDEX_HTML.contains("horizStep"));

        // iOS Safari touch reliability: bindTap, SVG pointer-events, zero DOM churn, optimistic close
        assert!(INDEX_HTML.contains("function bindTap("));
        assert!(!INDEX_HTML.contains(".onclick"));
        assert!(INDEX_HTML.contains("pointer-events: none"));
        assert!(!INDEX_HTML.contains("-webkit-overflow-scrolling"));
        assert!(!INDEX_HTML.contains("will-change: transform"));
        assert!(INDEX_HTML.contains("bubblesSig"));
        assert!(INDEX_HTML.contains("hudSig"));
        assert!(INDEX_HTML.contains("hubSig"));
        assert!(INDEX_HTML.contains("settingsSig"));
        assert!(INDEX_HTML.contains("optimisticDismissed"));
        assert!(INDEX_HTML.contains("optimisticCopied"));
        assert!(INDEX_HTML.contains("dataset.icon"));

        // Non-blocking rest banner, always-visible quickDock, fly-to-pc disconnect polish
        assert!(INDEX_HTML.contains("id=\"restBanner\""));
        assert!(INDEX_HTML.contains("restBannerDismissedSession"));
        assert!(INDEX_HTML.contains("fly-to-pc"));
        assert!(INDEX_HTML.contains("disconnectToPc"));
        assert!(INDEX_HTML.contains("resetPetFlyClass"));
        assert!(INDEX_HTML.contains("startPetDropInFromTop(215)"));
        assert!(INDEX_HTML.contains("function startPetDropInFromTop("));
        assert!(INDEX_HTML.contains("reason === \"disabled\""));
        assert!(!INDEX_HTML.contains(".bubble-focus #normalBottom"));
    }

    #[test]
    fn pwa_security_and_reliability_hardening_invariants() {
        // Safe localStorage wrappers and zero raw localStorage calls outside wrappers
        assert!(INDEX_HTML.contains("function lsGet(k)"));
        assert!(INDEX_HTML.contains("function lsSet(k, v)"));
        assert!(INDEX_HTML.contains("function lsRemove(k)"));
        assert_eq!(
            INDEX_HTML.matches("localStorage.").count(),
            3,
            "all localStorage accesses must go through lsGet/lsSet/lsRemove"
        );

        // disconnectToPc must reset .fly-to-pc and wait 210ms for the 200ms transition
        let disc_start = INDEX_HTML
            .find("function disconnectToPc(unpair)")
            .expect("disconnectToPc");
        let disc_end = INDEX_HTML[disc_start..]
            .find("function renderSettingsBody()")
            .expect("renderSettingsBody after disconnectToPc");
        let disc_body = &INDEX_HTML[disc_start..disc_start + disc_end];
        assert!(
            disc_body.contains("resetPetFlyClass()"),
            "disconnectToPc must clear .fly-to-pc after disconnect"
        );
        assert!(
            disc_body.contains("setTimeout(finish, 210)"),
            "disconnectToPc timeout must allow 200ms CSS transition to finish"
        );

        // inflateZlibPure: FDICT rejection, max output cap, oversubscribed Huffman check, Adler-32 check
        assert!(INDEX_HTML.contains("zlib fdict"));
        assert!(INDEX_HTML.contains("deflate max size"));
        assert!(INDEX_HTML.contains("huffman oversubscribed"));
        assert!(INDEX_HTML.contains("zlib adler mismatch"));
        assert!(INDEX_HTML.contains("65521"));

        // AudioContext closed/interrupted handling & KeepAwake async sequence/release guard
        assert!(INDEX_HTML.contains("audioCtx.state === \"closed\""));
        assert!(INDEX_HTML.contains("audioCtx.state === \"interrupted\""));
        assert!(INDEX_HTML.contains("audioCtx.state !== \"running\""));
        assert!(INDEX_HTML.contains("let keepAwakeSeq = 0;"));
        assert!(INDEX_HTML.contains("if (!keepAwakeEnabled || seq !== keepAwakeSeq)"));
        assert!(INDEX_HTML.contains("noSleepVideo.paused"));

        // Touch ghost-click capture guard
        assert!(INDEX_HTML.contains("let lastPointerTap = { at: 0, x: 0, y: 0 };"));
        assert!(INDEX_HTML.contains("e.target.nodeType === 1"));
        assert!(INDEX_HTML.contains("input, textarea, select, label"));

        // Exact (rawIndex, sig) optimistic bubble dismissal on same remoteStateSeq
        assert!(INDEX_HTML.contains("let remoteStateSeq = 0;"));
        assert!(INDEX_HTML.contains("remoteStateSeq++;"));
        assert!(INDEX_HTML.contains("e.stateSeq === remoteStateSeq"));
        assert!(INDEX_HTML.contains("exactDismiss.get(rawIndex) === sig"));

        // connectSocket resets fly class & loadCachedSleepFrame guards live stream frames
        let conn_start = INDEX_HTML
            .find("function connectSocket(pinOverride)")
            .expect("connectSocket");
        let conn_head = &INDEX_HTML[conn_start..conn_start + 120];
        assert!(
            conn_head.contains("resetPetFlyClass();"),
            "connectSocket must call resetPetFlyClass()"
        );
        let sleep_start = INDEX_HTML
            .find("function loadCachedSleepFrame()")
            .expect("loadCachedSleepFrame");
        let sleep_body = &INDEX_HTML[sleep_start..sleep_start + 300];
        assert!(
            sleep_body.contains("if (wsStatus === \"connected\") return;"),
            "loadCachedSleepFrame onload must bail when already connected"
        );

        // enableKeepAwake starts fallback video synchronously BEFORE awaiting wakeLock
        let awake_start = INDEX_HTML
            .find("async function enableKeepAwake()")
            .expect("enableKeepAwake");
        let awake_end = INDEX_HTML[awake_start..]
            .find("function disableKeepAwake()")
            .expect("disableKeepAwake");
        let awake_body = &INDEX_HTML[awake_start..awake_start + awake_end];
        let play_pos = awake_body
            .find("startNoSleepVideo();")
            .expect("startNoSleepVideo before await");
        let await_pos = awake_body
            .find("await navigator.wakeLock.request")
            .expect("await wakeLock");
        assert!(
            play_pos < await_pos,
            "enableKeepAwake must start fallback video synchronously before awaiting wakeLock"
        );
    }

    #[test]
    fn embedded_script_has_balanced_braces_and_no_external_cdns() {
        assert!(!INDEX_HTML.contains("http://"));
        assert!(!INDEX_HTML.contains("https://"));

        let start = INDEX_HTML.find("<script>").expect("<script> start") + "<script>".len();
        let end = INDEX_HTML.rfind("</script>").expect("</script> end");
        let js = &INDEX_HTML[start..end];

        // Basic string/comment-aware brace, paren, bracket balance check
        let bytes = js.as_bytes();
        let mut i = 0;
        let mut braces = 0i32;
        let mut parens = 0i32;
        let mut brackets = 0i32;
        while i < bytes.len() {
            match bytes[i] {
                b'"' | b'\'' => {
                    let q = bytes[i];
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' {
                            i += 2;
                            continue;
                        }
                        if bytes[i] == q {
                            break;
                        }
                        i += 1;
                    }
                }
                b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                }
                b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                    i += 2;
                    while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                        i += 1;
                    }
                    i += 1;
                }
                b'{' => braces += 1,
                b'}' => braces -= 1,
                b'(' => parens += 1,
                b')' => parens -= 1,
                b'[' => brackets += 1,
                b']' => brackets -= 1,
                _ => {}
            }
            assert!(braces >= 0 && parens >= 0 && brackets >= 0);
            i += 1;
        }
        assert_eq!(braces, 0, "unbalanced JS braces");
        assert_eq!(parens, 0, "unbalanced JS parens");
        assert_eq!(brackets, 0, "unbalanced JS brackets");
    }
}
