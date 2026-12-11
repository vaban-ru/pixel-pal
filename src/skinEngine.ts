import type {
  AccessoryId,
  ActivityKind,
  CompanionMood,
  SkinJson,
  SpriteDef,
  ValidationResult,
} from "./types";
import { ACTIVITY_PROP_COLORS, DEFAULT_ACTIVITY_SPRITES } from "./activitySprites";

const BUILTIN_COLORS: Record<string, string> = {
  ...ACTIVITY_PROP_COLORS,
  main: "#7dd3fc",
  light: "#e0f2fe",
  dark: "#1e293b",
  hi: "#ffffff",
  rim: "#94a3b8",
  bg: "#0f172a",
  pink: "#ff6fb1",
  glove: "#f2f7ff",
  pupil: "#0f172a",
  eyelid: "#334155",
  snow: "#f8fafc",
};

interface SpriteBounds {
  minX: number;
  maxX: number;
  minY: number;
  maxY: number;
}

interface ResolvedSprite {
  keys: Record<string, string>;
  anchor: [number, number];
  frames: Record<string, string[]>;
  width: number;
  height: number;
  bounds: SpriteBounds;
}

const boundsCache = new WeakMap<string[], SpriteBounds>();
const paletteCache = new WeakMap<SkinJson, Record<string, string>>();
const spriteCache = new WeakMap<SkinJson, Map<string, ResolvedSprite | null>>();
const activitySpriteCache = new WeakMap<SkinJson, Map<string, ResolvedSprite | null>>();
const frameBitmapCache = new WeakMap<ResolvedSprite, Map<string, HTMLCanvasElement>>();

function getCachedSpriteBitmap(
  sp: ResolvedSprite,
  frameName: string,
  rows: string[],
  palette: Record<string, string>
): HTMLCanvasElement | null {
  const fh = rows.length;
  const fw = rows[0]?.length ?? sp.width;
  if (typeof document === "undefined" || fw <= 0 || fh <= 0) return null;
  let perFrame = frameBitmapCache.get(sp);
  if (!perFrame) {
    perFrame = new Map();
    frameBitmapCache.set(sp, perFrame);
  }
  const existing = perFrame.get(frameName);
  if (existing) return existing;

  const off = document.createElement("canvas");
  off.width = fw;
  off.height = fh;
  const octx = off.getContext("2d");
  if (!octx) return null;

  for (let r = 0; r < rows.length; r++) {
    const row = rows[r];
    let c = 0;
    while (c < row.length) {
      const ch = row[c];
      if (ch === "." || ch === " ") {
        c++;
        continue;
      }
      let end = c + 1;
      while (end < row.length && row[end] === ch) end++;
      const colorKey = sp.keys[ch];
      const hex = colorKey ? palette[colorKey] : undefined;
      if (hex) {
        octx.fillStyle = hex;
        octx.fillRect(c, r, end - c, 1);
      }
      c = end;
    }
  }
  perFrame.set(frameName, off);
  return off;
}

function computeFrameBounds(rows: string[] | undefined, w: number, h: number): SpriteBounds {
  if (!rows || rows.length === 0) {
    return { minX: 0, maxX: Math.max(0, w - 1), minY: 0, maxY: Math.max(0, h - 1) };
  }
  const cached = boundsCache.get(rows);
  if (cached) return cached;

  let minX = w;
  let maxX = -1;
  let minY = h;
  let maxY = -1;
  for (let r = 0; r < rows.length; r++) {
    const row = rows[r];
    for (let c = 0; c < row.length; c++) {
      const ch = row[c];
      if (ch !== "." && ch !== " ") {
        if (c < minX) minX = c;
        if (c > maxX) maxX = c;
        if (r < minY) minY = r;
        if (r > maxY) maxY = r;
      }
    }
  }
  const res: SpriteBounds =
    maxX >= minX && maxY >= minY
      ? { minX, maxX, minY, maxY }
      : { minX: 0, maxX: Math.max(0, w - 1), minY: 0, maxY: Math.max(0, h - 1) };
  boundsCache.set(rows, res);
  return res;
}

export function resolvePalette(skin: SkinJson): Record<string, string> {
  const cached = paletteCache.get(skin);
  if (cached) return cached;
  const palette: Record<string, string> = { ...BUILTIN_COLORS };
  if (skin.accent) {
    palette.main = skin.accent;
  }
  if (skin.colors) {
    for (const [k, v] of Object.entries(skin.colors)) {
      palette[k] = v;
    }
    // Derive natural paw/hand colors from skin's own body palette so universal props match ANY skin
    const bodyCol =
      skin.colors.body ??
      skin.colors.terra ??
      skin.colors.steel ??
      skin.colors.metal ??
      skin.accent;
    if (bodyCol) palette.main = bodyCol;
    const hiCol =
      skin.colors.hi ??
      skin.colors.terraHi ??
      skin.colors.steelHi ??
      skin.colors.highlight ??
      skin.colors.light;
    if (hiCol) palette.light = hiCol;
  }
  paletteCache.set(skin, palette);
  return palette;
}

export function resolveSprite(skin: SkinJson, name?: string): ResolvedSprite | null {
  if (!name || !skin.sprites || !skin.sprites[name]) return null;
  let perSkin = spriteCache.get(skin);
  if (perSkin && perSkin.has(name)) {
    return perSkin.get(name) ?? null;
  }
  if (!perSkin) {
    perSkin = new Map();
    spriteCache.set(skin, perSkin);
  }
  const sp: SpriteDef = skin.sprites[name];
  if (sp.mirror) {
    const base = resolveSprite(skin, sp.mirror);
    if (!base) {
      perSkin.set(name, null);
      return null;
    }
    const frames: Record<string, string[]> = {};
    for (const [fk, rows] of Object.entries(base.frames)) {
      frames[fk] = rows.map((r) => r.split("").reverse().join(""));
    }
    const firstMirrored = Object.values(frames)[0];
    const resolved: ResolvedSprite = {
      keys: base.keys,
      anchor: [base.width - 1 - base.anchor[0], base.anchor[1]],
      frames,
      width: base.width,
      height: base.height,
      bounds: computeFrameBounds(firstMirrored, base.width, base.height),
    };
    perSkin.set(name, resolved);
    return resolved;
  }
  const frames = sp.frames ?? {};
  const firstFrame = sp.frames?.base ?? Object.values(frames)[0];
  const height = firstFrame ? firstFrame.length : 0;
  const width = firstFrame && firstFrame[0] ? firstFrame[0].length : 0;
  const resolved: ResolvedSprite = {
    keys: sp.keys ?? {},
    anchor: sp.anchor ?? [Math.floor(width / 2), Math.floor(height / 2)],
    frames,
    width,
    height,
    bounds: computeFrameBounds(firstFrame, width, height),
  };
  perSkin.set(name, resolved);
  return resolved;
}

export function validateSkinJson(rawText: string): ValidationResult {
  const errors: string[] = [];
  const warnings: string[] = [];

  // Strip optional ```json ... ``` markdown fences
  let cleaned = rawText.trim();
  const fenceMatch = cleaned.match(/^```(?:json)?\s*([\s\S]*?)```$/i);
  if (fenceMatch) {
    cleaned = fenceMatch[1].trim();
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(cleaned);
  } catch (err) {
    return {
      valid: false,
      errors: [`Ошибка JSON синтаксиса: ${(err as Error).message}`],
      warnings,
    };
  }

  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return {
      valid: false,
      errors: ["Корень файла должен быть JSON-объектом { ... }."],
      warnings,
    };
  }

  const skin = parsed as SkinJson;

  if (!skin.name || typeof skin.name !== "string") {
    errors.push('Отсутствует строковое поле "name" (название персонажа).');
  }
  if (!skin.id || typeof skin.id !== "string") {
    if (skin.name) {
      skin.id = skin.name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "") || `skin-${Date.now()}`;
      warnings.push(`Поле "id" не указано — автоматически задано "${skin.id}".`);
    } else {
      errors.push('Отсутствует поле "id".');
    }
  }
  if (!skin.colors || typeof skin.colors !== "object") {
    errors.push('Отсутствует объект "colors" с цветами в формате #RRGGBB.');
  } else {
    for (const [k, v] of Object.entries(skin.colors)) {
      if (typeof v !== "string" || !/^#[0-9a-fA-F]{6}$/.test(v)) {
        errors.push(`Цвет "${k}": значение "${String(v)}" должно быть в формате #RRGGBB.`);
      }
    }
  }
  if (!skin.sprites || typeof skin.sprites !== "object") {
    errors.push('Отсутствует объект "sprites".');
  } else {
    const palette = resolvePalette(skin);
    const faceBaseName = skin.faceBase ?? "faceBase";
    if (!skin.sprites[faceBaseName]) {
      errors.push(`Не найден основной спрайт тела "${faceBaseName}" в "sprites".`);
    }

    for (const [spName, sp] of Object.entries(skin.sprites)) {
      if (sp.mirror) {
        if (!skin.sprites[sp.mirror]) {
          errors.push(`Спрайт "${spName}" ссылается на несуществующий mirror "${sp.mirror}".`);
        }
        continue;
      }
      if (!sp.frames || typeof sp.frames !== "object" || Object.keys(sp.frames).length === 0) {
        errors.push(`Спрайт "${spName}" не содержит кадров в "frames".`);
        continue;
      }
      const keys = sp.keys ?? {};
      for (const [ch, colorName] of Object.entries(keys)) {
        if (!palette[colorName]) {
          errors.push(`Спрайт "${spName}": ключ '${ch}' ссылается на неизвестный цвет "${colorName}".`);
        }
      }
      let expectedW: number | null = null;
      let expectedH: number | null = null;
      for (const [frameName, rows] of Object.entries(sp.frames)) {
        if (!Array.isArray(rows) || rows.length === 0) {
          errors.push(`Спрайт "${spName}", кадр "${frameName}": должен быть непустым массивом строк.`);
          continue;
        }
        if (expectedH === null) expectedH = rows.length;
        else if (rows.length !== expectedH) {
          warnings.push(
            `Спрайт "${spName}", кадр "${frameName}": высота ${rows.length} отличается от ${expectedH}.`
          );
        }
        for (let r = 0; r < rows.length; r++) {
          const row = rows[r];
          if (typeof row !== "string") {
            errors.push(`Спрайт "${spName}", кадр "${frameName}", строка ${r}: не строка.`);
            continue;
          }
          if (expectedW === null) expectedW = row.length;
          else if (row.length !== expectedW) {
            errors.push(
              `Спрайт "${spName}", кадр "${frameName}", строка ${r}: длина ${row.length}, ожидалось ${expectedW}.`
            );
            break;
          }
          for (const ch of row) {
            if (ch !== "." && ch !== " " && !keys[ch]) {
              errors.push(
                `Спрайт "${spName}", кадр "${frameName}": неизвестный символ '${ch}' (нет в keys).`
              );
              break;
            }
          }
        }
      }
    }
  }

  return {
    valid: errors.length === 0,
    errors,
    warnings,
    skin: errors.length === 0 ? skin : undefined,
  };
}

export function resolveActivitySprite(skin: SkinJson, name: string): ResolvedSprite | null {
  const fromSkin = resolveSprite(skin, name);
  if (fromSkin) return fromSkin;
  let perSkin = activitySpriteCache.get(skin);
  if (perSkin && perSkin.has(name)) {
    return perSkin.get(name) ?? null;
  }
  if (!perSkin) {
    perSkin = new Map();
    activitySpriteCache.set(skin, perSkin);
  }
  const fallback = DEFAULT_ACTIVITY_SPRITES[name];
  if (!fallback) {
    perSkin.set(name, null);
    return null;
  }
  const frames = fallback.frames ?? {};
  const firstFrame = Object.values(frames)[0];
  const height = firstFrame ? firstFrame.length : 0;
  const width = firstFrame && firstFrame[0] ? firstFrame[0].length : 0;
  const resolved: ResolvedSprite = {
    keys: fallback.keys ?? {},
    anchor: fallback.anchor ?? [Math.floor(width / 2), Math.floor(height / 2)],
    frames,
    width,
    height,
    bounds: computeFrameBounds(firstFrame, width, height),
  };
  perSkin.set(name, resolved);
  return resolved;
}

export type BodyFrameHint = "base" | "idle2" | "bounce" | "happy" | "sleep" | "angry";

export type IdleSceneKind =
  | "none"
  | "coffee_break"
  | "butterfly_chase"
  | "juggling"
  | "stroll"
  | "wave_hello"
  | "reading_chill"
  | "gaming_handheld"
  | "nap_pillow";

export interface RenderState {
  mood: CompanionMood;
  blinking: boolean;
  blinkStage?: 0 | 1 | 2; // 0 = open, 1 = half eyelid transition, 2 = shut
  talkPhase: number; // 0 = closed, 1 = talkA, 2 = talkB
  gazeX: number; // -1..1
  gazeY: number; // -1..1
  bobY: number; // virtual pixel vertical offset (negative = up; snapped to integer)
  shakeX: number; // virtual pixel horizontal offset (snapped to integer)
  walkX?: number; // virtual pixel stroll horizontal position (-22..22)
  faceShiftX?: number; // subtle whole-pixel 2.5D eye/mouth shift (-2..2)
  faceShiftY?: number; // subtle whole-pixel 2.5D eye/mouth shift (-1..1)
  pupilSize?: "S" | "M" | "L"; // dynamic pupil dilation
  bodyFrame?: BodyFrameHint; // optional animated faceBase frame hint
  idleScene?: IdleSceneKind; // active crisp pixel-art mini-scene
  sceneProgress?: number; // 0..1 progress of active mini-scene
  butterflyPos?: [number, number] | null; // virtual stage [x, y] of pixel butterfly
  strollDir?: -1 | 0 | 1; // direction for dust puffs while walking
  blushAlpha?: number; // 0..1 rosy cheeks intensity
  glitchIntensity?: number; // 0..1 RGB tear & chromatic glitch strength
  pettingLevel?: number; // 0..1 petting happiness hearts
  vfxTime?: number; // continuous time in seconds for pixel-art VFX
  showShadow?: boolean; // draw crisp pixel ground shadow (default true)
  showPillow?: boolean; // draw cozy pixel pillow under character (nap / sleep)
  dockedFloor?: boolean; // stand flush on taskbar edge — clamp bobbing/props & hard-clip at feet!
  preferSide?: "left" | "right"; // edge-aware side preference so props stay onscreen in corners
  activity?: ActivityKind;
  isTyping?: boolean;
  isMusic?: boolean;
  isWatching?: boolean;
  isCleaning?: boolean;
  isInCall?: boolean;
  eatingCursor?: boolean;
  flyVel?: [number, number] | null; // normalized [-1..1, -1..1] while thrown & bouncing!
  isWatchingTask?: boolean;
  animFrame?: number; // 0 or 1 for 2-frame prop animations
  showHeadphones?: boolean;
  audioBands?: number[];
  equippedAccessory?: AccessoryId | null;
}

function pickEyeFrames(
  skin: SkinJson,
  mood: CompanionMood,
  blinking: boolean,
  blinkStage?: 0 | 1 | 2
): [string, string] {
  const frames = skin.eyes?.frames ?? {};
  const has = (k: string) => Boolean(frames[k]);
  const pick = (...candidates: string[]) => candidates.find(has) ?? "open";

  const effectiveBlink = blinkStage !== undefined ? blinkStage : blinking ? 2 : 0;
  if (effectiveBlink === 2) {
    const f = pick("shut", "half", "open");
    return [f, f];
  }
  if (effectiveBlink === 1) {
    const f = pick("half", "drowsy", "lid30", "shut", "open");
    return [f, f];
  }
  switch (mood) {
    case "happy": {
      const f = pick("happy", "star", "open");
      return [f, f];
    }
    case "excited": {
      const f = pick("star", "star2", "wide", "happy", "open");
      return [f, f];
    }
    case "heart": {
      const f = pick("heart", "heart2", "happy", "open");
      return [f, f];
    }
    case "surprised": {
      const f = pick("wide", "star", "open");
      return [f, f];
    }
    case "angry": {
      const f = pick("angry", "strain", "half", "open");
      return [f, f];
    }
    case "sad": {
      const f = pick("sad", "worried", "drowsy", "half", "open");
      return [f, f];
    }
    case "bored": {
      const f = pick("bored", "drowsy", "half", "open");
      return [f, f];
    }
    case "thinking": {
      const f = pick("think", "suspicious", "half", "open");
      return [f, f];
    }
    case "focus": {
      const f = pick("focus", "squint", "lid30", "half", "open");
      return [f, f];
    }
    case "suspicious": {
      const f = pick("suspicious", "squint", "half", "open");
      return [f, f];
    }
    case "smug": {
      const f = pick("lid30", "half", "happy", "open");
      return [f, f];
    }
    case "glitch": {
      const f = pick("glitch", "spiral", "wide", "open");
      return [f, f];
    }
    case "dizzy": {
      const f = pick("spiral", "glitch", "wide", "open");
      return [f, f];
    }
    case "wink": {
      return ["open", pick("happy", "shut", "half", "open")];
    }
    case "yawn":
    case "sleepy": {
      const f = pick("sleepy", "shut", "drowsy", "half", "open");
      return [f, f];
    }
    case "talking":
      return ["open", "open"];
    default:
      return ["open", "open"];
  }
}

function pickBodyFrame(
  faceBase: ResolvedSprite | null,
  hint?: BodyFrameHint
): string {
  if (!faceBase) return "base";
  const has = (k: string) => Boolean(faceBase.frames[k]);
  if (hint && has(hint)) return hint;
  if (hint === "angry" && has("bounce")) return "bounce";
  if (hint === "happy" && has("bounce")) return "bounce";
  if (hint === "bounce" && has("idle2")) return "idle2";
  if (hint === "sleep" && has("idle2")) return "idle2";
  return has("base") ? "base" : Object.keys(faceBase.frames)[0] ?? "base";
}

function pickMouthFrame(
  mouthSprite: ResolvedSprite | null,
  mood: CompanionMood,
  talkPhase: number
): string {
  if (!mouthSprite) return "neutral";
  const has = (k: string) => Boolean(mouthSprite.frames[k]);
  const pick = (...candidates: string[]) =>
    candidates.find(has) ?? Object.keys(mouthSprite.frames)[0] ?? "neutral";

  if (talkPhase > 0) {
    if (talkPhase === 1 && has("talkA")) return "talkA";
    if (talkPhase === 2 && has("talkB")) return "talkB";
    if (has("o")) return "o";
  }
  switch (mood) {
    case "happy":
    case "wink":
      return pick("happy", "grin", "neutral");
    case "excited":
    case "heart":
      return pick("grin", "happy", "neutral");
    case "surprised":
      return pick("o", "small", "neutral");
    case "angry":
      return pick("frown", "flat", "neutral");
    case "sad":
      return pick("sad", "frown", "worried", "flat", "neutral");
    case "bored":
      return pick("flat", "hmm", "neutral");
    case "thinking":
      return pick("hmm", "small", "flat", "neutral");
    case "focus":
    case "suspicious":
      return pick("flat", "small", "neutral");
    case "smug":
      return pick("whistle", "happy", "flat", "neutral");
    case "dizzy":
    case "glitch":
      return pick("dizzy", "o", "small", "neutral");
    case "yawn":
      return pick("yawn", "o", "talkA", "small", "neutral");
    case "sleepy":
      return pick("asleep", "small", "flat", "neutral");
    default:
      return pick("neutral");
  }
}

/**
 * Returns the CSS `bottom` percentage (relative to #stage height) right above
 * the skin's actual opaque head/hat so speech bubbles sit tightly over ANY skin.
 */
export function getBubbleBottomPercent(
  skin: SkinJson,
  equippedAccessory?: AccessoryId | null,
  wearingHeadphones = false
): number {
  const STAGE_H = 158;
  const STAGE_CY = Math.floor(STAGE_H / 2) + 4; // matches renderSkinToCanvas
  const faceBase = resolveSprite(skin, skin.faceBase ?? "faceBase");
  const relTop = faceBase ? faceBase.bounds.minY - faceBase.anchor[1] : -36;

  let headgearPad = 0;
  if (
    equippedAccessory === "crown" ||
    equippedAccessory === "top_hat" ||
    equippedAccessory === "night_cap"
  ) {
    headgearPad = 20;
  } else if (equippedAccessory === "halo" || equippedAccessory === "gold_headphones" || wearingHeadphones) {
    headgearPad = 15;
  }

  const topHeadVirtual = Math.max(4, STAGE_CY + relTop - headgearPad);
  // .pet-wrap occupies bottom 33.04% of #stage (152/460); add 1.9% crisp gap for bubble tail
  const pct = ((STAGE_H - topHeadVirtual) / STAGE_H) * 33.04 + 1.9;
  return Math.round(Math.max(21.5, Math.min(34.5, pct)) * 10) / 10;
}

/**
 * Returns the exact canvas pixel Y (0..canvasH) of the bottom edge of the skin's feet,
 * used to dock any built-in or custom skin flush on top of the Windows taskbar.
 */
export function getSkinFootCanvasY(skin: SkinJson, canvasW: number, canvasH: number): number {
  const STAGE_W = 180;
  const STAGE_H = 158;
  const STAGE_CY = Math.floor(STAGE_H / 2) + 4;
  const pxScale = Math.max(1, Math.min(canvasW / STAGE_W, canvasH / STAGE_H));
  const baseOffsetY = Math.floor((canvasH - STAGE_H * pxScale) / 2);
  const faceBase = resolveSprite(skin, skin.faceBase ?? "faceBase");
  const relBottom = faceBase ? faceBase.bounds.maxY - faceBase.anchor[1] : 46;
  const footFloorVirtualY = STAGE_CY + relBottom + 1;
  return baseOffsetY + Math.floor(Math.round(footFloorVirtualY) * pxScale);
}

export function renderSkinToCanvas(
  ctx: CanvasRenderingContext2D,
  skin: SkinJson,
  state: RenderState,
  canvasW: number,
  canvasH: number
): void {
  ctx.clearRect(0, 0, canvasW, canvasH);
  ctx.imageSmoothingEnabled = false;

  // Strictly crisp pixel-art grid: 180x158 virtual pixels, ZERO scale/rotate/skew distortions!
  const STAGE_W = 180;
  const STAGE_H = 158;
  const STAGE_CX = Math.floor(STAGE_W / 2);
  const STAGE_CY = Math.floor(STAGE_H / 2) + 4;

  const pxScale = Math.max(1, Math.min(canvasW / STAGE_W, canvasH / STAGE_H));
  const baseOffsetX = Math.floor((canvasW - STAGE_W * pxScale) / 2);
  const baseOffsetY = Math.floor((canvasH - STAGE_H * pxScale) / 2);

  // Snap ALL body motion to whole virtual pixels so every pixel stays razor-sharp!
  const dockedFloor = Boolean(state.dockedFloor);
  const walkX = Math.round(state.walkX ?? 0);
  const vShakeX = Math.round(state.shakeX);
  // When docked on the taskbar, only bob UPWARD so feet never sink into the taskbar!
  const vBobY = dockedFloor ? Math.min(0, Math.round(state.bobY)) : Math.round(state.bobY);

  const CX = STAGE_CX + walkX + vShakeX;
  const CY = STAGE_CY + vBobY;

  const palette = resolvePalette(skin);
  const faceBase = resolveSprite(skin, skin.faceBase ?? "faceBase");
  // Use REAL opaque pixel bounds of faceBase so narrow/tall skins (like Clippy or custom skins) align props tightly!
  const relLeft = faceBase ? faceBase.bounds.minX - faceBase.anchor[0] : -48;
  const relRight = faceBase ? faceBase.bounds.maxX - faceBase.anchor[0] : 48;
  const relTop = faceBase ? faceBase.bounds.minY - faceBase.anchor[1] : -36;
  const relBottom = faceBase ? faceBase.bounds.maxY - faceBase.anchor[1] : 46;

  const baseBodyTop = STAGE_CY + relTop;
  const bodyTop = CY + relTop;
  const bodyLeft = CX + relLeft;
  const bodyRight = CX + relRight;
  const bodyHalfW = Math.max(20, Math.round((relRight - relLeft) / 2));
  const baseBodyBottom = STAGE_CY + relBottom;
  const footFloorVirtualY = baseBodyBottom + 1;
  const bodyBottom = CY + relBottom;
  const sideSign = state.preferSide === "left" ? -1 : 1; // flip side props inward when near right screen edge!

  const vfxTime = state.vfxTime ?? 0;
  const glitchLevel =
    state.glitchIntensity !== undefined
      ? state.glitchIntensity
      : state.mood === "glitch"
        ? 0.85
        : 0;

  // Crisp seamless single virtual pixel helper (exact adjacent integer boundaries -> ZERO grid lines or overlap!)
  const pxX = (vx: number) => baseOffsetX + Math.floor(Math.round(vx) * pxScale);
  const pxY = (vy: number) => baseOffsetY + Math.floor(Math.round(vy) * pxScale);

  // Ironclad taskbar floor clip: guarantee ZERO pixels ever cross below the taskbar edge!
  const footFloorPxY = pxY(footFloorVirtualY);
  if (dockedFloor) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, 0, canvasW, Math.max(0, footFloorPxY));
    ctx.clip();
  }

  // Lift bottom-anchored props so they rest flush ON TOP of the taskbar instead of getting cut off
  const clampPropY = (sp: ResolvedSprite | null, desiredY: number): number => {
    if (!dockedFloor || !sp) return desiredY;
    const spriteBottom = desiredY + (sp.bounds.maxY - sp.anchor[1]) + 1;
    if (spriteBottom > footFloorVirtualY) {
      return desiredY - (spriteBottom - footFloorVirtualY);
    }
    return desiredY;
  };

  const drawPx = (vx: number, vy: number, color: string, alpha = 1) => {
    const prevAlpha = ctx.globalAlpha;
    if (alpha !== 1) ctx.globalAlpha = alpha;
    ctx.fillStyle = color;
    const x0 = pxX(vx);
    const y0 = pxY(vy);
    const x1 = pxX(vx + 1);
    const y1 = pxY(vy + 1);
    ctx.fillRect(x0, y0, Math.max(1, x1 - x0), Math.max(1, y1 - y0));
    if (alpha !== 1) ctx.globalAlpha = prevAlpha;
  };

  const drawPixelBlock = (vx: number, vy: number, size: number, color: string, alpha = 1) => {
    const prevAlpha = ctx.globalAlpha;
    if (alpha !== 1) ctx.globalAlpha = alpha;
    ctx.fillStyle = color;
    const x0 = pxX(vx);
    const y0 = pxY(vy);
    const x1 = pxX(vx + size);
    const y1 = pxY(vy + size);
    ctx.fillRect(x0, y0, Math.max(1, x1 - x0), Math.max(1, y1 - y0));
    if (alpha !== 1) ctx.globalAlpha = prevAlpha;
  };

  const drawSprite = (
    sp: ResolvedSprite | null,
    frameName: string,
    px: number,
    py: number,
    opts?: { tint?: string; alpha?: number; glitchSlice?: boolean }
  ) => {
    if (!sp) return;
    const resolvedKey = sp.frames[frameName] ? frameName : Object.keys(sp.frames)[0];
    const rows = resolvedKey ? sp.frames[resolvedKey] : undefined;
    if (!rows) return;
    const [ax, ay] = sp.anchor;
    const rpx = Math.round(px);
    const rpy = Math.round(py);
    const prevAlpha = ctx.globalAlpha;
    if (opts?.alpha !== undefined) ctx.globalAlpha = opts.alpha;

    const useGlitch = Boolean(opts?.glitchSlice && glitchLevel > 0.05);
    if (!opts?.tint && !useGlitch) {
      const bmp = getCachedSpriteBitmap(sp, resolvedKey, rows, palette);
      if (bmp) {
        const sx0 = pxX(rpx - ax);
        const sy0 = pxY(rpy - ay);
        const sx1 = pxX(rpx + bmp.width - ax);
        const sy1 = pxY(rpy + bmp.height - ay);
        ctx.drawImage(bmp, sx0, sy0, Math.max(1, sx1 - sx0), Math.max(1, sy1 - sy0));
        if (opts?.alpha !== undefined) ctx.globalAlpha = prevAlpha;
        return;
      }
    }

    const glitchTick = Math.floor(vfxTime * 18);

    // Run-length horizontal span drawing fallback for tinted/glitched frames
    for (let r = 0; r < rows.length; r++) {
      let sliceShift = 0;
      if (opts?.glitchSlice && glitchLevel > 0.05) {
        const band = Math.floor(r / 6);
        const hash = Math.sin(band * 12.9898 + glitchTick * 78.233) * 43758.5453;
        const frac = hash - Math.floor(hash);
        if (frac > 0.72) {
          sliceShift = Math.round((frac - 0.86) * 24 * glitchLevel);
        }
      }
      const row = rows[r];
      const vy = rpy + r - ay;
      const sy0 = pxY(vy);
      const sy1 = pxY(vy + 1);
      const sh = Math.max(1, sy1 - sy0);

      let c = 0;
      while (c < row.length) {
        const ch = row[c];
        if (ch === "." || ch === " ") {
          c++;
          continue;
        }
        let end = c + 1;
        while (end < row.length && row[end] === ch) end++;
        const colorKey = sp.keys[ch];
        const hex = opts?.tint ?? (colorKey ? palette[colorKey] : undefined);
        if (hex) {
          ctx.fillStyle = hex;
          const vx0 = rpx + c - ax + sliceShift;
          const vx1 = rpx + end - ax + sliceShift;
          const sx0 = pxX(vx0);
          const sx1 = pxX(vx1);
          ctx.fillRect(sx0, sy0, Math.max(1, sx1 - sx0), sh);
        }
        c = end;
      }
    }
    if (opts?.alpha !== undefined) ctx.globalAlpha = prevAlpha;
  };

  // 0. Seamless crisp pixel ground shadow (horizontal scanline spans -> ZERO grid/overlap stripes!)
  const scene = state.idleScene ?? "none";
  const sceneP = Math.max(0, Math.min(1, state.sceneProgress ?? 0));
  const drawPillowUnder = Boolean(state.showPillow) || scene === "nap_pillow";

  if (state.showShadow !== false && !drawPillowUnder && !dockedFloor) {
    const liftPx = Math.max(0, -vBobY);
    const shadowScale = Math.max(0.6, 1 - liftPx * 0.025);
    const shadowAlpha = Math.max(0.08, 0.22 - liftPx * 0.008);
    const shadowRx = Math.max(18, Math.round(bodyHalfW * 0.68 * shadowScale));
    const shadowRy = Math.max(2, Math.round(3.5 * shadowScale));
    const shadowY = Math.min(STAGE_H - 5, baseBodyBottom + 2);
    const shadowX = STAGE_CX + walkX;

    ctx.fillStyle = `rgba(8, 12, 22, ${shadowAlpha.toFixed(3)})`;
    for (let dy = -shadowRy; dy <= shadowRy; dy += 2) {
      const span = Math.round(shadowRx * Math.sqrt(Math.max(0, 1 - (dy * dy) / ((shadowRy + 0.8) * (shadowRy + 0.8)))));
      if (span <= 0) continue;
      const sx0 = pxX(shadowX - span);
      const sx1 = pxX(shadowX + span);
      const sy0 = pxY(shadowY + dy);
      const sy1 = pxY(shadowY + dy + 2);
      ctx.fillRect(sx0, sy0, Math.max(1, sx1 - sx0), Math.max(1, sy1 - sy0));
    }
  }

  // 0.5. Background mini-scene props (behind character): Cozy pillow & stroll dust puffs
  if (drawPillowUnder) {
    const pillowSp = resolveActivitySprite(skin, "propPillow");
    drawSprite(
      pillowSp,
      "on",
      STAGE_CX + walkX,
      clampPropY(pillowSp, Math.min(STAGE_H - 12, baseBodyBottom - 2))
    );
  }

  if (scene === "stroll" && state.strollDir) {
    const dustPhase = Math.floor(vfxTime * 7) % 2 === 0 ? "a" : "b";
    const dustX = CX - state.strollDir * (Math.min(bodyHalfW, 42) + 4);
    const dustSp = resolveActivitySprite(skin, "propDustPuff");
    const dustY = clampPropY(dustSp, baseBodyBottom - 3);
    drawSprite(dustSp, dustPhase, dustX, dustY);
  }

  // Layout offsets (keep eyes/eyelids strictly locked to skin layout so eyelid overlays never show seams!)
  const baseEyeOffX = skin.layout?.eyeOffset?.[0] ?? 33;
  const baseEyeOffY = skin.layout?.eyeOffset?.[1] ?? -7;
  const baseMouthOffX = skin.layout?.mouthOffset?.[0] ?? 0;
  const baseMouthOffY = skin.layout?.mouthOffset?.[1] ?? 21;

  const eyeLX = CX - baseEyeOffX;
  const eyeRX = CX + baseEyeOffX;
  const eyeY = CY + baseEyeOffY;

  // 0.6. Crisp pixel-art wind speed-lines trailing behind character while flying/bouncing!
  if (state.flyVel) {
    const [fvx, fvy] = state.flyVel;
    const spd = Math.hypot(fvx, fvy);
    if (spd > 0.18) {
      const nx = -fvx / spd;
      const ny = -fvy / spd;
      const px = -ny;
      const py = nx;
      const offsets = [-24, -8, 10, 24];
      const baseLen = Math.round(10 + Math.min(1, spd) * 14);
      for (let i = 0; i < offsets.length; i++) {
        const perp = offsets[i];
        const phase = ((Math.floor(vfxTime * 24) + i * 3) % 6) * 2;
        const startDist = Math.round(bodyHalfW * 0.72) + 4 + phase;
        const lineLen = baseLen - (i % 2) * 4;
        const col = i % 2 === 0 ? "#e0f2fe" : "#7dd3fc";
        for (let s = 0; s < lineLen; s += 2) {
          const lx = Math.round(CX + px * perp + nx * (startDist + s));
          const ly = Math.round(CY + py * perp + ny * (startDist + s));
          drawPixelBlock(lx, ly, 2, col, 0.75 - (s / Math.max(1, lineLen)) * 0.45);
        }
      }
    }
  }

  // 1. Face / Body base (multi-frame sprite animation + optional crisp RGB glitch ghosts)
  const bodyFrame = pickBodyFrame(faceBase, state.bodyFrame);
  if (glitchLevel > 0.12 && faceBase) {
    const rgbOff = Math.max(2, Math.round(3 * glitchLevel));
    drawSprite(faceBase, bodyFrame, CX - rgbOff, CY, {
      tint: "#22d3ee",
      alpha: 0.28 * glitchLevel,
      glitchSlice: true,
    });
    drawSprite(faceBase, bodyFrame, CX + rgbOff, CY, {
      tint: "#f43f5e",
      alpha: 0.28 * glitchLevel,
      glitchSlice: true,
    });
  }
  drawSprite(faceBase, bodyFrame, CX, CY, { glitchSlice: glitchLevel > 0.15 });

  // 2. Eyes + Pupils + Front overlays
  const eyeCfg = skin.eyes;
  const eyeL = resolveSprite(skin, eyeCfg?.sprites?.eyeL ?? "eyeL");
  const eyeR = resolveSprite(skin, eyeCfg?.sprites?.eyeR ?? "eyeR");
  const frontL = resolveSprite(skin, eyeCfg?.sprites?.frontL ?? "frontL");
  const frontR = resolveSprite(skin, eyeCfg?.sprites?.frontR ?? "frontR");
  const pupilL = resolveSprite(skin, eyeCfg?.sprites?.pupilL ?? "pupil");
  const pupilR = resolveSprite(skin, eyeCfg?.sprites?.pupilR ?? "pupil");

  const [eyeFrameL, eyeFrameR] = pickEyeFrames(
    skin,
    state.mood,
    state.blinking,
    state.blinkStage
  );
  const frameSpecL = eyeCfg?.frames?.[eyeFrameL];
  const frameSpecR = eyeCfg?.frames?.[eyeFrameR];

  const requestedPupil = state.pupilSize ?? eyeCfg?.pupilDefault ?? "M";
  const pupilSize =
    pupilL && pupilL.frames[requestedPupil]
      ? requestedPupil
      : eyeCfg?.pupilDefault ?? "M";

  drawSprite(eyeL, eyeFrameL, eyeLX, eyeY);
  drawSprite(eyeR, eyeFrameR, eyeRX, eyeY);

  const effectiveBlink =
    state.blinkStage !== undefined ? state.blinkStage : state.blinking ? 2 : 0;
  const showPupilL = frameSpecL
    ? frameSpecL.pupil === "auto"
    : effectiveBlink !== 2 && state.mood !== "sleepy" && state.mood !== "yawn";
  const showPupilR = frameSpecR
    ? frameSpecR.pupil === "auto"
    : effectiveBlink !== 2 && state.mood !== "sleepy" && state.mood !== "yawn";

  if ((showPupilL || showPupilR) && pupilL && eyeL) {
    const gx = Math.max(-1, Math.min(1, state.gazeX));
    const gy = Math.max(-1, Math.min(1, state.gazeY));
    const converge = eyeCfg?.converge ?? 1;

    const computePupilPos = (
      eyeSp: ResolvedSprite,
      eyeCenterX: number,
      isRight: boolean,
      spec: typeof frameSpecL
    ): [number, number] => {
      if (spec?.box) {
        let [x0, y0, x1, y1] = spec.box;
        if (isRight) {
          const nx0 = eyeSp.width - 1 - x1;
          const nx1 = eyeSp.width - 1 - x0;
          x0 = nx0;
          x1 = nx1;
        }
        const midX = (x0 + x1) / 2;
        const midY = (y0 + y1) / 2;
        const halfX = Math.max(0, (x1 - x0) / 2);
        const halfY = Math.max(0, (y1 - y0) / 2);
        const conv = isRight ? -converge * Math.max(0, -gx) : converge * Math.max(0, gx);
        const localX = Math.round(midX + gx * halfX + conv * 0.5);
        const localY = Math.round(midY + gy * halfY);
        const clampedX = Math.max(x0, Math.min(x1, localX));
        const clampedY = Math.max(y0, Math.min(y1, localY));
        return [
          eyeCenterX - eyeSp.anchor[0] + clampedX,
          eyeY - eyeSp.anchor[1] + clampedY,
        ];
      }
      const shiftX = (eyeCfg?.shift?.[0] ?? 3) * gx;
      const shiftY = (eyeCfg?.shift?.[1] ?? 2) * gy;
      return [Math.round(eyeCenterX + shiftX), Math.round(eyeY + shiftY)];
    };

    if (showPupilL) {
      const [plx, ply] = computePupilPos(eyeL, eyeLX, false, frameSpecL);
      drawSprite(pupilL, pupilSize, plx, ply);
    }
    if (showPupilR && pupilR && eyeR) {
      const [prx, pry] = computePupilPos(eyeR, eyeRX, true, frameSpecR);
      drawSprite(pupilR, pupilSize, prx, pry);
    }
  }

  drawSprite(frontL, eyeFrameL, eyeLX, eyeY);
  drawSprite(frontR, eyeFrameR, eyeRX, eyeY);

  // 2.5. Universal rosy pixel blush cheeks (only when explicitly blushing / heart / petted, never overlapping eyes)
  const blushAlpha = Math.max(0, Math.min(1, state.blushAlpha ?? (state.mood === "heart" ? 0.8 : 0)));
  if (blushAlpha > 0.08 && eyeL && eyeR) {
    const blushY = eyeY + Math.round(eyeL.height * 0.5) + 3;
    const blushLX = eyeLX - Math.round(eyeL.width * 0.15);
    const blushRX = eyeRX + Math.round(eyeR.width * 0.15);
    const drawCheek = (cx0: number, cy0: number) => {
      const a = blushAlpha * 0.65;
      ctx.fillStyle = `rgba(255, 107, 157, ${a.toFixed(3)})`;
      const sx0 = pxX(cx0 - 4);
      const sx1 = pxX(cx0 + 4);
      const sy0 = pxY(cy0);
      const sy1 = pxY(cy0 + 4);
      ctx.fillRect(sx0, sy0, Math.max(1, sx1 - sx0), Math.max(1, sy1 - sy0));
    };
    drawCheek(blushLX, blushY);
    drawCheek(blushRX, blushY);
  }

  // 3. Mouth (smile gently when watching movies, playing games, or vibing to music with open eyes!)
  const mouth = resolveSprite(skin, skin.mouth ?? "mouth");
  const actForMouth = state.activity ?? "idle";
  const happyOpenEyeActivity =
    state.mood === "neutral" &&
    state.talkPhase === 0 &&
    (actForMouth === "watching" ||
      Boolean(state.isWatching) ||
      actForMouth === "music" ||
      Boolean(state.isMusic) ||
      actForMouth === "gaming" ||
      scene === "juggling");
  const mouthFrame = happyOpenEyeActivity
    ? pickMouthFrame(mouth, "happy", 0)
    : pickMouthFrame(mouth, state.mood, state.talkPhase);
  const mouthX = CX + baseMouthOffX;
  const mouthY = CY + baseMouthOffY;
  drawSprite(mouth, mouthFrame, mouthX, mouthY);

  // Helper to draw pixel-art glasses dynamically aligned to the skin's actual eye bounding boxes
  const drawAlignedGlasses = (mode: "coding" | "3d" | "vibe" | "deal") => {
    if (!eyeL || !eyeR) return;
    const pad = 2;
    const lx0 = eyeLX - eyeL.anchor[0] - pad;
    const ly0 = eyeY - eyeL.anchor[1] - pad;
    const lx1 = lx0 + eyeL.width + pad * 2 - 1;
    const ly1 = ly0 + eyeL.height + pad * 2 - 1;

    const rx0 = eyeRX - eyeR.anchor[0] - pad;
    const ry0 = eyeY - eyeR.anchor[1] - pad;
    const rx1 = rx0 + eyeR.width + pad * 2 - 1;
    const ry1 = ry0 + eyeR.height + pad * 2 - 1;

    const frameOuter = "#111827";
    const frameInner =
      mode === "3d" ? "#f8fafc" : mode === "vibe" ? "#6d28d9" : mode === "deal" ? "#111827" : "#334155";
    const frameHi =
      mode === "3d" ? "#e2e8f0" : mode === "vibe" ? "#c084fc" : mode === "deal" ? "#ffffff" : "#64748b";

    const drawLensFrame = (
      x0: number,
      y0: number,
      x1: number,
      y1: number,
      tint?: string,
      tintAlpha = 0.42
    ) => {
      if (tint) {
        for (let y = y0 + 2; y <= y1 - 2; y++) {
          for (let x = x0 + 2; x <= x1 - 2; x++) {
            drawPx(x, y, tint, tintAlpha);
          }
        }
      }
      for (let x = x0 + 1; x <= x1 - 1; x++) {
        drawPx(x, y0, frameOuter);
        drawPx(x, y0 + 1, frameInner);
        drawPx(x, y1, frameOuter);
        drawPx(x, y1 - 1, frameInner);
      }
      for (let y = y0 + 1; y <= y1 - 1; y++) {
        drawPx(x0, y, frameOuter);
        drawPx(x0 + 1, y, frameInner);
        drawPx(x1, y, frameOuter);
        drawPx(x1 - 1, y, frameInner);
      }
      drawPx(x0 + 2, y0 + 1, frameHi);
      drawPx(x0 + 3, y0 + 1, frameHi);
      const glintColor = mode === "vibe" ? "#e879f9" : "#38bdf8";
      drawPx(x0 + 4, y0 + 3, glintColor, 0.85);
      drawPx(x0 + 5, y0 + 3, glintColor, 0.85);
      drawPx(x0 + 3, y0 + 4, glintColor, 0.85);
      drawPx(x0 + 4, y0 + 4, glintColor, 0.85);
      if (mode === "vibe") {
        drawPx(x0 + 7, y0 + 3, "#38bdf8", 0.75);
        drawPx(x0 + 6, y0 + 4, "#38bdf8", 0.75);
        drawPx(x0 + 5, y0 + 5, "#38bdf8", 0.75);
      }
    };

    if (mode === "deal") {
      const fillDealLens = (x0: number, y0: number, x1: number, y1: number) => {
        for (let y = y0; y <= y1; y++) {
          for (let x = x0; x <= x1; x++) {
            drawPx(x, y, "#0b0f19");
          }
        }
        for (let i = 0; i < 6; i++) {
          drawPx(x0 + 4 + i, y0 + 2 + i, "#ffffff");
          drawPx(x0 + 5 + i, y0 + 2 + i, "#ffffff");
          drawPx(x0 + 10 + i, y0 + 2 + i, "#e2e8f0");
        }
      };
      fillDealLens(lx0, ly0, lx1, ly1);
      fillDealLens(rx0, ry0, rx1, ry1);
    } else if (mode === "3d") {
      drawLensFrame(lx0, ly0, lx1, ly1, "#ef4444", 0.32);
      drawLensFrame(rx0, ry0, rx1, ry1, "#22d3ee", 0.32);
    } else if (mode === "vibe") {
      drawLensFrame(lx0, ly0, lx1, ly1, "#1e1b4b", 0.55);
      drawLensFrame(rx0, ry0, rx1, ry1, "#1e1b4b", 0.55);
    } else {
      drawLensFrame(lx0, ly0, lx1, ly1);
      drawLensFrame(rx0, ry0, rx1, ry1);
    }

    const bridgeY = Math.round((ly0 + ly1) / 2) - 2;
    for (let x = lx1 + 1; x <= rx0 - 1; x++) {
      drawPx(x, bridgeY - 1, frameOuter);
      drawPx(x, bridgeY, frameInner);
      drawPx(x, bridgeY + 1, frameOuter);
    }

    const templeY = ly0 + 5;
    for (let i = 1; i <= 4; i++) {
      drawPx(lx0 - i, templeY, frameOuter);
      drawPx(lx0 - i, templeY + 1, frameInner);
      drawPx(rx1 + i, templeY, frameOuter);
      drawPx(rx1 + i, templeY + 1, frameInner);
    }
  };

  // 4. Reactive eyewear
  const act = state.activity ?? "idle";
  const frameKey = (state.animFrame ?? 0) % 2 === 0 ? "a" : "b";

  if (!state.isCleaning) {
    if (act === "watching" || state.isWatching) {
      drawAlignedGlasses("3d");
    } else if (act === "vibecoding") {
      drawAlignedGlasses("vibe");
    } else if (act === "coding") {
      drawAlignedGlasses("coding");
    } else if (state.equippedAccessory === "deal_glasses") {
      drawAlignedGlasses("deal");
    }
  }

  // 5. Headphones & accessories (crisp integer offsets)
  if (skin.accessory && skin.sprites[skin.accessory]) {
    drawSprite(resolveSprite(skin, skin.accessory), "on", CX, CY);
  }
  const wearHeadphones =
    Boolean(state.showHeadphones) ||
    Boolean(state.isMusic) ||
    act === "music" ||
    act === "gaming";
  if (state.equippedAccessory === "gold_headphones") {
    drawSprite(resolveActivitySprite(skin, "accGoldHeadphones"), "on", CX, bodyTop + 14);
  } else if (wearHeadphones && skin.headphones && skin.sprites[skin.headphones]) {
    drawSprite(resolveSprite(skin, skin.headphones), "on", CX, CY);
  }

  // Call headset with boom microphone & live LED (adapts to every skin's exact opaque bounds!)
  if (state.isInCall) {
    const earX = bodyLeft - 2;
    const earY = eyeY + 2;
    // Crisp dark-slate pixel earcup hugging left edge of head
    for (let dy = -6; dy <= 6; dy++) {
      drawPx(earX - 2, earY + dy, "#0f172a");
      drawPx(earX - 1, earY + dy, "#334155");
      drawPx(earX, earY + dy, "#475569");
      drawPx(earX + 1, earY + dy, "#1e293b");
    }
    drawPx(earX - 1, earY - 4, "#94a3b8");
    drawPx(earX - 1, earY - 3, "#94a3b8");
    // Thin pixel headband if no headphones already drawn
    if (!wearHeadphones && state.equippedAccessory !== "gold_headphones") {
      const bandTop = bodyTop - 3;
      for (let y = bandTop; y <= earY - 6; y++) {
        drawPx(earX - 1, y, "#0f172a");
        drawPx(earX, y, "#334155");
      }
      for (let x = earX; x <= bodyRight; x++) {
        const arch = x < earX + 5 || x > bodyRight - 5 ? 1 : 0;
        drawPx(x, bandTop + arch, "#0f172a");
        drawPx(x, bandTop + arch + 1, "#334155");
      }
    }
    // Boom mic arm curving down-right from earcup toward mouth
    const micTargetX = mouthX - 10;
    const micTargetY = mouthY + 2;
    const steps = 10;
    for (let i = 0; i <= steps; i++) {
      const t = i / steps;
      const mx = Math.round(earX + (micTargetX - earX) * t);
      const my = Math.round(earY + 5 + (micTargetY - (earY + 5)) * t + Math.sin(t * Math.PI) * 3);
      drawPx(mx, my, "#0f172a");
      drawPx(mx, my - 1, "#64748b");
    }
    // Foam mic tip + pulsing green ON-AIR LED
    const ledOn = Math.sin(vfxTime * 6) > -0.2;
    drawPixelBlock(micTargetX - 1, micTargetY - 2, 4, "#0f172a");
    drawPixelBlock(micTargetX, micTargetY - 1, 2, "#334155");
    drawPx(micTargetX + 2, micTargetY - 1, ledOn ? "#4ade80" : "#15803d");
  }

  // Easter egg punishment: pixel Windows cursor sticking out of mouth while chomping!
  if (state.eatingCursor) {
    const chompBob = Math.floor(vfxTime * 12) % 2 === 0 ? 0 : 2;
    const cx0 = mouthX + 1;
    const cy0 = mouthY - 2 + chompBob;
    const cursorRows = [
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
    for (let r = 0; r < cursorRows.length; r++) {
      const row = cursorRows[r];
      for (let c = 0; c < row.length; c++) {
        const ch = row[c];
        if (ch === "k") drawPx(cx0 + c, cy0 + r, "#0b1120");
        else if (ch === "w") drawPx(cx0 + c, cy0 + r, "#f8fafc");
      }
    }
  }

  if (state.equippedAccessory === "crown") {
    drawSprite(resolveActivitySprite(skin, "accCrown"), "on", CX, bodyTop + 3);
  } else if (state.equippedAccessory === "night_cap") {
    drawSprite(resolveActivitySprite(skin, "accNightCap"), "on", CX + 2, bodyTop + 4);
  } else if (state.equippedAccessory === "halo") {
    const haloFloat = Math.round(Math.sin(vfxTime * 3.2) * 2);
    drawSprite(resolveActivitySprite(skin, "accHalo"), "on", CX, bodyTop - 5 + haloFloat);
  } else if (state.equippedAccessory === "top_hat") {
    drawSprite(resolveActivitySprite(skin, "accTopHat"), "on", CX, bodyTop + 3);
  }

  // 5.5. Crisp Pixel-Art Mini-Scene Props (foreground — works on ALL built-in & custom skins!)
  const drawTinyHeart = (cx0: number, cy0: number, color: string, alpha = 1) => {
    const pts = [
      [-2, -1], [-1, -1], [1, -1], [2, -1],
      [-3, 0], [-2, 0], [-1, 0], [0, 0], [1, 0], [2, 0], [3, 0],
      [-2, 1], [-1, 1], [0, 1], [1, 1], [2, 1],
      [-1, 2], [0, 2], [1, 2],
      [0, 3],
    ];
    for (const [dx, dy] of pts) {
      drawPx(cx0 + dx, cy0 + dy, color, alpha);
    }
    drawPx(cx0 - 2, cy0, "#ffffff", alpha * 0.85);
  };

  const drawTinyStar = (cx0: number, cy0: number, color: string, alpha = 1) => {
    drawPixelBlock(cx0 - 1, cy0 - 1, 3, color, alpha);
    drawPx(cx0, cy0 - 3, color, alpha);
    drawPx(cx0, cy0 - 2, color, alpha);
    drawPx(cx0, cy0 + 2, color, alpha);
    drawPx(cx0, cy0 + 3, color, alpha);
    drawPx(cx0 - 3, cy0, color, alpha);
    drawPx(cx0 - 2, cy0, color, alpha);
    drawPx(cx0 + 2, cy0, color, alpha);
    drawPx(cx0 + 3, cy0, color, alpha);
    drawPx(cx0, cy0, "#ffffff", alpha);
  };

  const drawPixelBall = (cx0: number, cy0: number, color: string, hiColor: string) => {
    const rows = [
      "..kkkk..",
      ".khhcck.",
      "khccccck",
      "kcccccck",
      "kcccccck",
      ".kcccck.",
      "..kkkk..",
    ];
    for (let r = 0; r < rows.length; r++) {
      for (let c = 0; c < rows[r].length; c++) {
        const ch = rows[r][c];
        if (ch === ".") continue;
        const col = ch === "k" ? "#111827" : ch === "h" ? hiColor : color;
        drawPx(cx0 + c - 4, cy0 + r - 3, col);
      }
    }
  };

  if (scene === "coffee_break") {
    // Mug smoothly lifts from desk -> mouth (sipping!) -> lowers back down
    let lift = 0;
    if (sceneP < 0.2) lift = sceneP / 0.2;
    else if (sceneP < 0.72) lift = 1;
    else lift = Math.max(0, 1 - (sceneP - 0.72) / 0.28);

    const sipPulse = sceneP >= 0.36 && sceneP <= 0.66 ? (Math.floor(vfxTime * 5) % 2) * -2 : 0;
    const coffeeSign = state.preferSide === "right" ? 1 : -1;
    const startX = coffeeSign < 0 ? bodyLeft - 10 : bodyRight + 10;
    const endX = CX + coffeeSign * 8;
    const mugX = Math.round(startX + (endX - startX) * lift);
    const mugY = Math.round(bodyBottom - 10 + (mouthY + 6 - (bodyBottom - 10)) * lift + sipPulse);
    const steamFrame = Math.floor(vfxTime * 3.5) % 2 === 0 ? "a" : "b";
    drawSprite(resolveActivitySprite(skin, "propCoffee"), steamFrame, mugX, mugY);
    drawSprite(resolveActivitySprite(skin, "propSmallPaw"), "a", mugX - coffeeSign * 8, mugY + 2);
  } else if (scene === "wave_hello") {
    const waveFrames = ["a", "b", "c", "b"] as const;
    const wf = waveFrames[Math.floor(vfxTime * 8) % 4];
    const pawX = sideSign > 0 ? bodyRight + 10 : bodyLeft - 10;
    const pawY = CY + 8;
    drawSprite(resolveActivitySprite(skin, "propWavePaw"), wf, pawX, pawY);
    if (wf === "a" || wf === "c") {
      const mx = wf === "a" ? pawX - 11 : pawX + 9;
      drawPixelBlock(mx, pawY - 16, 2, "#7dd3fc", 0.9);
      drawPixelBlock(mx + (wf === "a" ? -2 : 2), pawY - 12, 2, "#bae6fd", 0.75);
    }
  } else if (scene === "juggling") {
    // 3-ball cascade parabolic juggling sized tightly to the skin's actual width!
    const pawOffX = Math.max(24, Math.min(bodyHalfW + 6, 48));
    const pawBaseY = bodyBottom - 6;
    const cycleRate = 1.55;
    const ballDefs = [
      { color: "#f43f5e", hi: "#fda4af", phase: 0 },
      { color: "#fbbf24", hi: "#fef08a", phase: 1 / 3 },
      { color: "#38bdf8", hi: "#bae6fd", phase: 2 / 3 },
    ];
    let pawLBounce = 0;
    let pawRBounce = 0;

    for (const b of ballDefs) {
      const u = (vfxTime * cycleRate + b.phase) % 1; // 0..1 across full L->R->L
      const goingRight = u < 0.5;
      const t = goingRight ? u * 2 : (u - 0.5) * 2; // 0..1 single throw arc
      const x0 = goingRight ? CX - pawOffX : CX + pawOffX;
      const x1 = goingRight ? CX + pawOffX : CX - pawOffX;
      const bx = Math.round(x0 + (x1 - x0) * t);
      const peakH = Math.max(36, bodyBottom - baseBodyTop + 14);
      const arc = 4 * t * (1 - t); // exact parabola peaking at 1.0 when t=0.5
      const by = Math.max(8, Math.round(pawBaseY - 6 - arc * peakH));
      drawPixelBall(bx, by, b.color, b.hi);

      if (t < 0.14 || t > 0.86) {
        if ((goingRight && t < 0.14) || (!goingRight && t > 0.86)) pawLBounce = -3;
        else pawRBounce = -3;
      }
    }
    const pawSp = resolveActivitySprite(skin, "propSmallPaw");
    drawSprite(pawSp, "a", CX - pawOffX, pawBaseY + pawLBounce);
    drawSprite(pawSp, "a", CX + pawOffX, pawBaseY + pawRBounce);
  } else if (scene === "butterfly_chase" && state.butterflyPos) {
    const [bx, by] = state.butterflyPos;
    const flapFrame = Math.floor(vfxTime * 9) % 2 === 0 ? "a" : "b";
    // Tiny pixel fairy dust trail behind butterfly
    drawPixelBlock(bx - 6, by + 4, 2, "#fde047", 0.55);
    drawPixelBlock(bx - 12, by + 6, 2, "#7dd3fc", 0.35);
    drawSprite(resolveActivitySprite(skin, "propButterfly"), flapFrame, bx, by);
  } else if (scene === "reading_chill") {
    const pageFrame = Math.floor(vfxTime * 1.4) % 2 === 0 ? "a" : "b";
    const bookSp = resolveActivitySprite(skin, "propBook");
    const pawSp = resolveActivitySprite(skin, "propSmallPaw");
    drawSprite(bookSp, pageFrame, CX, clampPropY(bookSp, bodyBottom - 1));
    drawSprite(pawSp, "a", CX - 18, clampPropY(pawSp, bodyBottom + 1));
    drawSprite(pawSp, "a", CX + 18, clampPropY(pawSp, bodyBottom + 1));
  } else if (scene === "gaming_handheld") {
    const hhFrame = Math.floor(vfxTime * 6.5) % 2 === 0 ? "a" : "b";
    const hhSp = resolveActivitySprite(skin, "propHandheld");
    drawSprite(hhSp, hhFrame, CX, clampPropY(hhSp, bodyBottom - 3));
  }

  // 5.8. Crisp Pixel-Art Mood VFX (always aligned to skin geometry)
  const drawPixelZ = (cx0: number, cy0: number, color: string, alpha: number) => {
    const rows = [
      "11111",
      "...1.",
      "..1..",
      ".1...",
      "11111",
    ];
    for (let r = 0; r < rows.length; r++) {
      for (let c = 0; c < rows[r].length; c++) {
        if (rows[r][c] === "1") {
          drawPixelBlock(cx0 + c * 2, cy0 + r * 2, 2, color, alpha);
        }
      }
    }
  };

  if (state.mood === "angry") {
    const pulse = Math.sin(vfxTime * 14) > 0 ? 1 : 0;
    const vx = sideSign > 0 ? bodyRight - 4 : bodyLeft + 4;
    const vy = bodyTop + 6;
    const col = "#ef4444";
    const hi = "#fca5a5";
    drawPixelBlock(vx - 4 - pulse, vy - 2, 2, col);
    drawPixelBlock(vx - 2, vy - 4 - pulse, 2, col);
    drawPixelBlock(vx - 2, vy - 2, 2, hi);
    drawPixelBlock(vx + 2 + pulse, vy - 2, 2, col);
    drawPixelBlock(vx + 2, vy - 4 - pulse, 2, col);
    drawPixelBlock(vx - 4 - pulse, vy + 2, 2, col);
    drawPixelBlock(vx - 2, vy + 4 + pulse, 2, col);
    drawPixelBlock(vx + 2 + pulse, vy + 2, 2, col);
    drawPixelBlock(vx + 2, vy + 4 + pulse, 2, col);

    for (let i = 0; i < 2; i++) {
      const side = i === 0 ? -1 : 1;
      const tPuff = (vfxTime * 1.45 + i * 0.5) % 1;
      const edgeX = side < 0 ? bodyLeft + 4 : bodyRight - 4;
      const px0 = edgeX + side * Math.round(tPuff * 12);
      const py0 = bodyTop + 4 - Math.round(tPuff * 20);
      const a = Math.sin(tPuff * Math.PI) * 0.85;
      drawPixelBlock(px0 - 2, py0, 4, "#f8fafc", a);
      drawPixelBlock(px0 + 2, py0 - 2, 3, "#e2e8f0", a * 0.85);
    }
  }

  if (
    state.mood === "suspicious" ||
    state.isCleaning ||
    (state.mood === "focus" && state.isTyping)
  ) {
    const tDrop = (vfxTime * 0.85) % 1;
    const dropX = sideSign > 0 ? bodyRight - 2 : bodyLeft + 2;
    const dropY = bodyTop + 12 + Math.round(tDrop * 16);
    const a = tDrop < 0.8 ? 0.92 : (1 - tDrop) * 4.5;
    drawPx(dropX, dropY - 2, "#0284c7", a);
    drawPixelBlock(dropX - 1, dropY, 3, "#38bdf8", a);
    drawPixelBlock(dropX - 2, dropY + 2, 5, "#38bdf8", a);
    drawPixelBlock(dropX - 1, dropY + 4, 3, "#0ea5e9", a);
    drawPx(dropX - 1, dropY + 2, "#e0f2fe", a);
  }

  if (state.mood === "dizzy") {
    const orbitRx = Math.max(24, Math.min(bodyHalfW - 4, 36));
    for (let i = 0; i < 3; i++) {
      const ang = vfxTime * 4.2 + (i * Math.PI * 2) / 3;
      const sx0 = Math.round(CX + Math.cos(ang) * orbitRx);
      const sy0 = Math.round(bodyTop - 4 + Math.sin(ang) * 7);
      const depthAlpha = 0.55 + (Math.sin(ang) + 1) * 0.22;
      drawTinyStar(sx0, sy0, i === 1 ? "#38bdf8" : "#fbbf24", depthAlpha);
    }
  }

  if (state.mood === "sleepy") {
    const breath = (Math.sin(vfxTime * 2.1) + 1) * 0.5;
    const r = Math.round(4 + breath * 4);
    const bx = mouthX + sideSign * 8;
    const by = mouthY + 2;
    for (let dy = -r; dy <= r; dy++) {
      for (let dx = -r; dx <= r; dx++) {
        const d2 = dx * dx + dy * dy;
        if (d2 <= r * r) {
          const edge = d2 >= (r - 1.5) * (r - 1.5);
          drawPx(bx + dx, by + dy, edge ? "#7dd3fc" : "#e0f2fe", edge ? 0.85 : 0.34);
        }
      }
    }
    drawPixelBlock(bx - Math.floor(r * 0.45), by - Math.floor(r * 0.45), 2, "#ffffff", 0.9);

    for (let i = 0; i < 2; i++) {
      const tz = (vfxTime * 0.42 + i * 0.5) % 1;
      const zx = Math.round(
        (sideSign > 0 ? bodyRight - 8 : bodyLeft - 2) +
          Math.sin(tz * Math.PI * 2) * 5 +
          sideSign * tz * 10
      );
      const zy = Math.round(bodyTop + 2 - tz * 28);
      const za = Math.sin(tz * Math.PI) * 0.9;
      drawPixelZ(zx, zy, "#93c5fd", za);
    }
  }

  if (state.mood === "thinking") {
    const t0 = vfxTime * 2.2;
    const baseTx = sideSign > 0 ? bodyRight - 4 : bodyLeft + 2;
    const baseTy = bodyTop + 4;
    drawPixelBlock(baseTx, baseTy + Math.round(Math.sin(t0) * 1.5), 3, "#e2e8f0", 0.85);
    drawPixelBlock(
      baseTx + sideSign * 7,
      baseTy - 7 + Math.round(Math.sin(t0 - 0.9) * 1.8),
      4,
      "#f1f5f9",
      0.9
    );
    drawPixelBlock(
      baseTx + sideSign * 15,
      baseTy - 16 + Math.round(Math.sin(t0 - 1.8) * 2.0),
      6,
      "#ffffff",
      0.92
    );
    drawPixelBlock(
      baseTx + sideSign * 15 + 1,
      baseTy - 15 + Math.round(Math.sin(t0 - 1.8) * 2.0),
      2,
      "#bae6fd",
      0.9
    );
  }

  const petLvl = state.pettingLevel ?? 0;
  if (state.mood === "heart" || petLvl > 0.25) {
    for (let i = 0; i < 3; i++) {
      const th = (vfxTime * 0.95 + i * 0.33) % 1;
      const hx = Math.round(CX + (i - 1) * 32 + Math.sin(th * Math.PI * 2 + i) * 5);
      const hy = Math.round(bodyTop + 4 - th * 24);
      const ha = Math.sin(th * Math.PI) * Math.max(0.75, petLvl);
      if (i === 1) {
        drawTinyStar(hx, hy, "#fde047", ha);
      } else {
        drawTinyHeart(hx, hy, "#ff5c93", ha);
      }
    }
  }

  if (state.mood === "excited" || state.mood === "wink") {
    const ts = vfxTime * 3.4;
    const s1 = (Math.sin(ts) + 1) * 0.5;
    const s2 = (Math.sin(ts + 2.1) + 1) * 0.5;
    drawTinyStar(CX - bodyHalfW + 4, bodyTop + 2, "#fde047", 0.35 + s1 * 0.65);
    drawTinyStar(CX + bodyHalfW - 4, bodyTop - 2, "#7dd3fc", 0.35 + s2 * 0.65);
  }

  // 6. Reactive foreground & side activity props (tightly anchored to REAL opaque body edges + edge-aware!)
  const hasMiniSceneProp =
    scene === "coffee_break" ||
    scene === "juggling" ||
    scene === "reading_chill" ||
    scene === "gaming_handheld" ||
    scene === "wave_hello";

  if (!hasMiniSceneProp) {
    const rightPropX = sideSign > 0 ? bodyRight + 11 : bodyLeft - 11;
    const leftPropX = state.preferSide === "right" ? bodyRight + 11 : bodyLeft - 11;

    if (act === "cleaning" || state.isCleaning) {
      const sp = resolveActivitySprite(skin, "propBroom");
      drawSprite(sp, frameKey, rightPropX, clampPropY(sp, bodyBottom - 16));
    } else if (act === "gaming") {
      const sp = resolveActivitySprite(skin, "propGamepad");
      drawSprite(sp, frameKey, CX, clampPropY(sp, bodyBottom - 2));
    } else if (act === "watching" || state.isWatching) {
      const popSp = resolveActivitySprite(skin, "propPopcorn");
      drawSprite(popSp, frameKey, rightPropX, clampPropY(popSp, bodyBottom - 12));
      if (state.isTyping) {
        const kbSp = resolveActivitySprite(skin, "propKeyboard");
        drawSprite(kbSp, frameKey, CX, clampPropY(kbSp, bodyBottom + 1));
      }
    } else if (act === "coding" || act === "vibecoding") {
      const cofSp = resolveActivitySprite(skin, "propCoffee");
      drawSprite(cofSp, frameKey, leftPropX, clampPropY(cofSp, bodyBottom - 10));
      if (state.isTyping) {
        const kbSp = resolveActivitySprite(skin, "propKeyboard");
        drawSprite(kbSp, frameKey, CX, clampPropY(kbSp, bodyBottom + 1));
      }
    } else if (act === "typing" || state.isTyping) {
      const kbSp = resolveActivitySprite(skin, "propKeyboard");
      drawSprite(kbSp, frameKey, CX, clampPropY(kbSp, bodyBottom + 1));
    } else if (act === "chatting") {
      drawSprite(resolveActivitySprite(skin, "propChat"), frameKey, rightPropX, bodyTop + 14);
    } else if (act === "reading") {
      const bookSp = resolveActivitySprite(skin, "propBook");
      drawSprite(bookSp, frameKey, CX, clampPropY(bookSp, bodyBottom - 1));
    } else if (state.isWatchingTask) {
      const magSp = resolveActivitySprite(skin, "propMagnifier");
      drawSprite(magSp, frameKey, rightPropX, clampPropY(magSp, bodyBottom - 18));
    }
  }

  // 7. 5-bar pixel equalizer when audio is playing
  if (state.audioBands && state.audioBands.length === 5) {
    const maxBand = Math.max(...state.audioBands);
    if (maxBand > 0.03) {
      const barW = 4;
      const barGap = 2;
      const totalW = 5 * barW + 4 * barGap;
      const startX = CX - Math.floor(totalW / 2);
      const baseY = dockedFloor ? baseBodyBottom : Math.min(STAGE_H - 4, baseBodyBottom + 8);
      const eqColors = ["#38bdf8", "#60a5fa", "#818cf8", "#c084fc", "#f472b6"];
      for (let i = 0; i < 5; i++) {
        const h = Math.max(2, Math.min(14, Math.round(state.audioBands[i] * 14)));
        const bx = startX + i * (barW + barGap);
        for (let y = 0; y < h; y++) {
          for (let x = 0; x < barW; x++) {
            drawPx(bx + x, baseY - y, eqColors[i], 0.92);
          }
        }
      }
    }
  }

  if (dockedFloor) {
    ctx.restore();
  }
}

export const SKIN_PROMPT = `You are creating a chunky, authentic pixel-art skin for Pixel Pal, my desktop companion, in JSON format ("companion-skin/1").
Read my message and any attached images, then return ONE valid JSON file that draws my subject and looks like crisp retro pixel art (like a 16-bit/32-bit game sprite, NOT a downscaled smooth vector drawing).

### Pixel-art style & readability (CRITICAL)
- **Chunky pixel-art aesthetic**: design on a coarse pixel grid (e.g. draw at half resolution and double every pixel 2x2, or keep every stroke, outline, highlight, and detail at least **2 px thick**). Details thinner than 2 px disappear at desktop size!
- **Bold 2 px dark outline**: wrap the entire silhouette, limbs, ears, and eyes in a solid 2 px dark ink outline (never a thin 1 px hairline).
- **Flat cel-shaded 3-tone palette**: use a clean base tone, a crisp 2-4 px top/left highlight band, and a 2-3 px bottom/right shadow band. Avoid smooth gradients, noisy dithering, or tiny scattered 1 px dots.
- **True silhouette**: draw the subject as it really looks — its actual head/mask/ears/hair/body shape, signature colors, and distinctive features so it is recognizable at a glance from arm's length. Do NOT turn non-round characters into generic smooth ovals or circles.
- **No baked-in glasses**: do NOT draw glasses into "faceBase" (Pixel Pal dynamically renders reactive coding/3D/vibecoding glasses around your eye boxes).
- **Optional custom headphones**: you MAY include a "headphones" sprite (frame "on", anchor at head center) styled to match the character (matte black, metallic, fur muffs, armor plates, accent stripe). Pixel Pal puts them on automatically when music or games are playing.

### How to work
1. Reply with at most 3 short lines of notes, then the complete JSON in ONE \`\`\`json code block (or downloadable \`<id>.json\`). Nothing else.
2. Do not ask follow-up questions unless something essential is missing — pick sensible defaults and note them briefly.
3. **If you can run code (Python/JS)**, build the sprite matrices with code on a coarse grid (e.g. ~56x44 logical pixels scaled 2x2 to ~112x88) and programmatically verify BEFORE replying: equal row lengths in every frame, every non-"." character declared in "keys", all color names defined in "colors" as "#RRGGBB", anchors valid, and all 3 pupil sizes ("S", "M", "L") fitting inside "box".
4. If I paste validation errors back, fix only those and return the full valid JSON.

### Technical specification ("companion-skin/1")
- Virtual stage: 180x158 px, head centered at (0, 0). Transparent pixel is "." (dot).
- "faceBase" (max 128x100 px): main body/head with "anchor" at the point between the eyes, ~7 px below eye level. Leave space on the face for the eye sprites (they draw on top).
  - Required frame: "base".
  - Optional animation frames (HIGHLY RECOMMENDED if your character has limbs, ears, tentacles, tail, antenna, hair, or glowing LEDs — all same dimensions as "base"): "idle2" (subtle breathing/limb/tail shift), "bounce" (mid-hop/energetic pose), "happy" (arms/ears/tail raised joyfully), "sleep" (relaxed/tucked sleeping pose). If omitted, Pixel Pal automatically animates "base" with crisp pixel-art mini-scenes (coffee, juggling, butterfly chase, waving, strolling, pillow nap).
- Eyes: "eyeL" (anchor at eye center) and "eyeR": { "mirror": "eyeL" }.
  - Default eye offsets are (-33, -7) and (+33, -7); customize via "layout": { "eyeOffset": [dx, dy], "mouthOffset": [0, my] } so the eyes sit cleanly inside the face with margin around them.
  - Required eye frames: "open", "half", "shut". Recommended extra frames: "wide", "happy", "angry", "sad", "heart", "star", "glitch".
  - Optional "frontL" + "frontR": { "mirror": "frontL" } sharing the exact same size & anchor as "eyeL" — drawn OVER the pupil for eyelids (half/angry/sad) and bold 2x2 catchlights (open/wide).
  - In "eyes.frames", set "pupil": "auto" + "box": [x0, y0, x1, y1] (pupil anchor travel bounds inside eyeL) for open/wide/half/angry/sad, or "pupil": null for shut/happy/heart/star/glitch.
- Pupils: "pupil" sprite with 3 clearly distinct sizes: "S", "M", "L" (all centered on the same grid & anchor, e.g. 3x3, 7x7, 11x11 on an 11x11 grid).
- Mouth: "mouth" sprite (anchor at top center) with frames: "neutral" (required), "happy", "grin", "frown", "flat", "small", "o", "talkA", "talkB".
- Palette "colors": up to 14 colors in "#RRGGBB". Every character except "." in any sprite MUST exist in that sprite's "keys" and map to "colors".
- STRICT RULE: Every row string in a sprite MUST have identical length, and every frame of a sprite MUST have identical width and height.

### Minimal valid JSON structure (format reference only — draw your subject's real chunky pixel-art shape):
\`\`\`json
{
  "format": "companion-skin/1",
  "id": "my-buddy",
  "name": "My Buddy",
  "accent": "#e28464",
  "colors": {
    "body": "#da7756",
    "hi": "#f0a082",
    "shade": "#b55638",
    "ink": "#24130e",
    "eyeBg": "#161210",
    "cream": "#fff2e2"
  },
  "layout": {
    "eyeOffset": [30, -6],
    "mouthOffset": [0, 20]
  },
  "faceBase": "faceBase",
  "mouth": "mouth",
  "sprites": {
    "faceBase": {
      "keys": { "b": "body", "h": "hi", "s": "shade", "k": "ink" },
      "anchor": [56, 36],
      "frames": { "base": ["...112 chars per row (2x2 chunky blocks, 2px ink outline)..."] }
    },
    "eyeL": {
      "keys": { "e": "eyeBg", "k": "ink", "w": "cream" },
      "anchor": [12, 14],
      "frames": {
        "open": ["...24x28..."],
        "half": ["...24x28..."],
        "shut": ["...24x28..."],
        "happy": ["...24x28..."],
        "angry": ["...24x28..."]
      }
    },
    "eyeR": { "mirror": "eyeL" },
    "frontL": {
      "keys": { "b": "body", "s": "shade", "k": "ink", "w": "cream" },
      "anchor": [12, 14],
      "frames": {
        "open": ["...2x2 catchlight..."],
        "half": ["...chunky upper eyelid..."],
        "shut": ["...transparent..."],
        "happy": ["...transparent..."],
        "angry": ["...angled brow..."]
      }
    },
    "frontR": { "mirror": "frontL" },
    "pupil": {
      "keys": { "o": "cream" },
      "anchor": [5, 5],
      "frames": {
        "S": ["...........","...........","...........","...........","....ooo....","....ooo....","....ooo....","...........","...........","...........","..........."],
        "M": ["...........","...........","..ooooooo..","..ooooooo..","..ooooooo..","..ooooooo..","..ooooooo..","..ooooooo..","..ooooooo..","...........","..........."],
        "L": ["ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo","ooooooooooo"]
      }
    },
    "mouth": {
      "keys": { "e": "eyeBg", "w": "cream" },
      "anchor": [10, 0],
      "frames": {
        "neutral": ["....................","......eeeeeeee......","......eeeeeeee......","...................."],
        "happy": ["....ee........ee....","....eeeeeeeeeeee....","......eeeeeeee......","...................."],
        "frown": ["......eeeeeeee......","....ee........ee....","....ee........ee....","...................."],
        "o": [".......eeeeee.......",".......eewwee.......",".......eewwee.......",".......eeeeee......."],
        "talkA": ["......eeeeeeee......","......eewwwwee......","......eeeeeeee......","...................."],
        "talkB": [".....eeeeeeeeee.....",".....eeeeeeeeee.....","....................","...................."]
      }
    }
  },
  "eyes": {
    "sprites": { "eyeL": "eyeL", "eyeR": "eyeR", "pupilL": "pupil", "pupilR": "pupil", "frontL": "frontL", "frontR": "frontR" },
    "converge": 1,
    "pupils": ["S", "M", "L"],
    "pupilDefault": "M",
    "frames": {
      "open": { "pupil": "auto", "box": [6, 6, 17, 21] },
      "half": { "pupil": "auto", "box": [6, 16, 17, 21] },
      "shut": { "pupil": null },
      "happy": { "pupil": null },
      "angry": { "pupil": "auto", "box": [6, 14, 17, 21] }
    }
  }
}
\`\`\`

Describe the character I want below:
`;
