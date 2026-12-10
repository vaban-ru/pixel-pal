import type { ActivityKind, CompanionMood, SkinJson, SpriteDef, ValidationResult } from "./types";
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

interface ResolvedSprite {
  keys: Record<string, string>;
  anchor: [number, number];
  frames: Record<string, string[]>;
  width: number;
  height: number;
}

export function resolvePalette(skin: SkinJson): Record<string, string> {
  const palette: Record<string, string> = { ...BUILTIN_COLORS };
  if (skin.accent) {
    palette.main = skin.accent;
  }
  if (skin.colors) {
    for (const [k, v] of Object.entries(skin.colors)) {
      palette[k] = v;
    }
  }
  return palette;
}

export function resolveSprite(skin: SkinJson, name?: string): ResolvedSprite | null {
  if (!name || !skin.sprites || !skin.sprites[name]) return null;
  const sp: SpriteDef = skin.sprites[name];
  if (sp.mirror) {
    const base = resolveSprite(skin, sp.mirror);
    if (!base) return null;
    const frames: Record<string, string[]> = {};
    for (const [fk, rows] of Object.entries(base.frames)) {
      frames[fk] = rows.map((r) => r.split("").reverse().join(""));
    }
    return {
      keys: base.keys,
      anchor: [base.width - 1 - base.anchor[0], base.anchor[1]],
      frames,
      width: base.width,
      height: base.height,
    };
  }
  const frames = sp.frames ?? {};
  const firstFrame = Object.values(frames)[0];
  const height = firstFrame ? firstFrame.length : 0;
  const width = firstFrame && firstFrame[0] ? firstFrame[0].length : 0;
  return {
    keys: sp.keys ?? {},
    anchor: sp.anchor ?? [Math.floor(width / 2), Math.floor(height / 2)],
    frames,
    width,
    height,
  };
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
  const fallback = DEFAULT_ACTIVITY_SPRITES[name];
  if (!fallback) return null;
  const frames = fallback.frames ?? {};
  const firstFrame = Object.values(frames)[0];
  const height = firstFrame ? firstFrame.length : 0;
  const width = firstFrame && firstFrame[0] ? firstFrame[0].length : 0;
  return {
    keys: fallback.keys ?? {},
    anchor: fallback.anchor ?? [Math.floor(width / 2), Math.floor(height / 2)],
    frames,
    width,
    height,
  };
}

export interface RenderState {
  mood: CompanionMood;
  blinking: boolean;
  talkPhase: number; // 0 = closed, 1 = talkA, 2 = talkB
  gazeX: number; // -1..1
  gazeY: number; // -1..1
  bobY: number; // pixel offset for breathing/jumping
  shakeX: number; // pixel offset for angry/excited
  activity?: ActivityKind;
  isTyping?: boolean;
  isMusic?: boolean;
  isWatching?: boolean;
  isCleaning?: boolean;
  animFrame?: number; // 0 or 1 for 2-frame prop animations
  showHeadphones?: boolean;
}

function pickEyeFrames(
  skin: SkinJson,
  mood: CompanionMood,
  blinking: boolean
): [string, string] {
  const frames = skin.eyes?.frames ?? {};
  const has = (k: string) => Boolean(frames[k]);
  const pick = (...candidates: string[]) => candidates.find(has) ?? "open";

  if (blinking) {
    const f = pick("shut", "half", "open");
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

export function renderSkinToCanvas(
  ctx: CanvasRenderingContext2D,
  skin: SkinJson,
  state: RenderState,
  canvasW: number,
  canvasH: number
): void {
  ctx.clearRect(0, 0, canvasW, canvasH);
  ctx.imageSmoothingEnabled = false;

  // Virtual pixel grid centered inside a 180x158 stage (room for headphones + desk props)
  const STAGE_W = 180;
  const STAGE_H = 158;
  const CX = Math.floor(STAGE_W / 2);
  const CY = Math.floor(STAGE_H / 2) + 2;

  const pxScale = Math.max(1, Math.min(canvasW / STAGE_W, canvasH / STAGE_H));
  const offsetX = Math.floor((canvasW - STAGE_W * pxScale) / 2) + Math.round(state.shakeX);
  const offsetY = Math.floor((canvasH - STAGE_H * pxScale) / 2) + Math.round(state.bobY);

  const palette = resolvePalette(skin);

  const drawSprite = (
    sp: ResolvedSprite | null,
    frameName: string,
    px: number,
    py: number
  ) => {
    if (!sp) return;
    const rows = sp.frames[frameName] ?? Object.values(sp.frames)[0];
    if (!rows) return;
    const [ax, ay] = sp.anchor;
    for (let r = 0; r < rows.length; r++) {
      const row = rows[r];
      for (let c = 0; c < row.length; c++) {
        const ch = row[c];
        if (ch === "." || ch === " ") continue;
        const colorKey = sp.keys[ch];
        const hex = colorKey ? palette[colorKey] : undefined;
        if (!hex) continue;
        ctx.fillStyle = hex;
        const sx = offsetX + Math.floor((px + c - ax) * pxScale);
        const sy = offsetY + Math.floor((py + r - ay) * pxScale);
        const sw = Math.ceil(pxScale);
        ctx.fillRect(sx, sy, sw, sw);
      }
    }
  };

  // Layout offsets
  const eyeOffX = skin.layout?.eyeOffset?.[0] ?? 33;
  const eyeOffY = skin.layout?.eyeOffset?.[1] ?? -7;
  const mouthOffX = skin.layout?.mouthOffset?.[0] ?? 0;
  const mouthOffY = skin.layout?.mouthOffset?.[1] ?? 21;

  // 1. Face / Body base
  const faceBase = resolveSprite(skin, skin.faceBase ?? "faceBase");
  drawSprite(faceBase, "base", CX, CY);

  // 2. Eyes + Pupils + Front overlays
  const eyeCfg = skin.eyes;
  const eyeL = resolveSprite(skin, eyeCfg?.sprites?.eyeL ?? "eyeL");
  const eyeR = resolveSprite(skin, eyeCfg?.sprites?.eyeR ?? "eyeR");
  const frontL = resolveSprite(skin, eyeCfg?.sprites?.frontL ?? "frontL");
  const frontR = resolveSprite(skin, eyeCfg?.sprites?.frontR ?? "frontR");
  const pupilL = resolveSprite(skin, eyeCfg?.sprites?.pupilL ?? "pupil");
  const pupilR = resolveSprite(skin, eyeCfg?.sprites?.pupilR ?? "pupil");

  const [eyeFrameL, eyeFrameR] = pickEyeFrames(skin, state.mood, state.blinking);
  const frameSpecL = eyeCfg?.frames?.[eyeFrameL];
  const frameSpecR = eyeCfg?.frames?.[eyeFrameR];
  const pupilSize = eyeCfg?.pupilDefault ?? "M";

  const eyeLX = CX - eyeOffX;
  const eyeRX = CX + eyeOffX;
  const eyeY = CY + eyeOffY;

  drawSprite(eyeL, eyeFrameL, eyeLX, eyeY);
  drawSprite(eyeR, eyeFrameR, eyeRX, eyeY);

  const showPupilL = frameSpecL
    ? frameSpecL.pupil === "auto"
    : !state.blinking && state.mood !== "sleepy" && state.mood !== "yawn";
  const showPupilR = frameSpecR
    ? frameSpecR.pupil === "auto"
    : !state.blinking && state.mood !== "sleepy" && state.mood !== "yawn";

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

  // 3. Mouth
  const mouth = resolveSprite(skin, skin.mouth ?? "mouth");
  const mouthFrame = pickMouthFrame(mouth, state.mood, state.talkPhase);
  drawSprite(mouth, mouthFrame, CX + mouthOffX, CY + mouthOffY);

  // Helper to draw a single virtual pixel cleanly on the pixel grid
  const drawPx = (vx: number, vy: number, color: string, alpha = 1) => {
    const prevAlpha = ctx.globalAlpha;
    if (alpha !== 1) ctx.globalAlpha = alpha;
    ctx.fillStyle = color;
    const sx = offsetX + Math.floor(vx * pxScale);
    const sy = offsetY + Math.floor(vy * pxScale);
    const sw = Math.ceil(pxScale);
    ctx.fillRect(sx, sy, sw, sw);
    if (alpha !== 1) ctx.globalAlpha = prevAlpha;
  };

  // Helper to draw pixel-art glasses dynamically aligned to the skin's actual eye bounding boxes
  const drawAlignedGlasses = (mode: "coding" | "3d" | "vibe") => {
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
    const frameInner = mode === "3d" ? "#f8fafc" : mode === "vibe" ? "#6d28d9" : "#334155";
    const frameHi = mode === "3d" ? "#e2e8f0" : mode === "vibe" ? "#c084fc" : "#64748b";

    const drawLensFrame = (
      x0: number,
      y0: number,
      x1: number,
      y1: number,
      tint?: string,
      tintAlpha = 0.42
    ) => {
      // Optional translucent colored lens (3D cinema glasses / vibe shades)
      if (tint) {
        for (let y = y0 + 2; y <= y1 - 2; y++) {
          for (let x = x0 + 2; x <= x1 - 2; x++) {
            drawPx(x, y, tint, tintAlpha);
          }
        }
      }
      // Crisp 2px pixel-art frame with rounded 1px corners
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
      // Top-left rim highlight + subtle lens glint
      drawPx(x0 + 2, y0 + 1, frameHi);
      drawPx(x0 + 3, y0 + 1, frameHi);
      const glintColor = mode === "vibe" ? "#e879f9" : "#38bdf8";
      drawPx(x0 + 4, y0 + 3, glintColor, 0.85);
      drawPx(x0 + 5, y0 + 3, glintColor, 0.85);
      drawPx(x0 + 3, y0 + 4, glintColor, 0.85);
      drawPx(x0 + 4, y0 + 4, glintColor, 0.85);
      if (mode === "vibe") {
        // Extra diagonal cool-shades reflection stripe
        drawPx(x0 + 7, y0 + 3, "#38bdf8", 0.75);
        drawPx(x0 + 6, y0 + 4, "#38bdf8", 0.75);
        drawPx(x0 + 5, y0 + 5, "#38bdf8", 0.75);
      }
    };

    if (mode === "3d") {
      drawLensFrame(lx0, ly0, lx1, ly1, "#ef4444", 0.42);
      drawLensFrame(rx0, ry0, rx1, ry1, "#22d3ee", 0.42);
    } else if (mode === "vibe") {
      drawLensFrame(lx0, ly0, lx1, ly1, "#1e1b4b", 0.55);
      drawLensFrame(rx0, ry0, rx1, ry1, "#1e1b4b", 0.55);
    } else {
      drawLensFrame(lx0, ly0, lx1, ly1);
      drawLensFrame(rx0, ry0, rx1, ry1);
    }

    // Nose bridge centered vertically between the two lenses
    const bridgeY = Math.round((ly0 + ly1) / 2) - 2;
    for (let x = lx1 + 1; x <= rx0 - 1; x++) {
      drawPx(x, bridgeY - 1, frameOuter);
      drawPx(x, bridgeY, frameInner);
      drawPx(x, bridgeY + 1, frameOuter);
    }

    // Short side temples extending to head edge
    const templeY = ly0 + 5;
    for (let i = 1; i <= 4; i++) {
      drawPx(lx0 - i, templeY, frameOuter);
      drawPx(lx0 - i, templeY + 1, frameInner);
      drawPx(rx1 + i, templeY, frameOuter);
      drawPx(rx1 + i, templeY + 1, frameInner);
    }
  };

  // 4. Reactive eyewear (dynamically aligned to the skin's actual eye boxes!)
  const act = state.activity ?? "idle";
  const frameKey = (state.animFrame ?? 0) % 2 === 0 ? "a" : "b";

  if (!state.isCleaning) {
    if (act === "watching" || state.isWatching) {
      drawAlignedGlasses("3d");
    } else if (act === "vibecoding") {
      drawAlignedGlasses("vibe");
    } else if (act === "coding") {
      drawAlignedGlasses("coding");
    }
  }

  // 5. Headphones (reactive to music / gaming / preview) & custom accessories
  if (skin.accessory && skin.sprites[skin.accessory]) {
    drawSprite(resolveSprite(skin, skin.accessory), "on", CX, CY);
  }
  const wearHeadphones =
    Boolean(state.showHeadphones) ||
    Boolean(state.isMusic) ||
    act === "music" ||
    act === "gaming";
  if (wearHeadphones && skin.headphones && skin.sprites[skin.headphones]) {
    drawSprite(resolveSprite(skin, skin.headphones), "on", CX, CY);
  }

  // 6. Reactive foreground & side activity props (positioned cleanly on desk around body)
  const bodyHalfW = faceBase ? Math.round(faceBase.width / 2) : 56;
  const bodyBottom = faceBase ? CY + (faceBase.height - faceBase.anchor[1]) : CY + 46;

  if (act === "cleaning" || state.isCleaning) {
    drawSprite(resolveActivitySprite(skin, "propBroom"), frameKey, CX + bodyHalfW + 8, bodyBottom - 16);
  } else if (act === "gaming") {
    drawSprite(resolveActivitySprite(skin, "propGamepad"), frameKey, CX, bodyBottom - 2);
  } else if (act === "watching" || state.isWatching) {
    drawSprite(resolveActivitySprite(skin, "propPopcorn"), frameKey, CX + bodyHalfW + 10, bodyBottom - 12);
    if (state.isTyping) {
      drawSprite(resolveActivitySprite(skin, "propKeyboard"), frameKey, CX, bodyBottom + 1);
    }
  } else if (act === "coding" || act === "vibecoding") {
    drawSprite(resolveActivitySprite(skin, "propCoffee"), frameKey, CX - bodyHalfW - 12, bodyBottom - 10);
    if (state.isTyping) {
      drawSprite(resolveActivitySprite(skin, "propKeyboard"), frameKey, CX, bodyBottom + 1);
    }
  } else if (act === "typing" || state.isTyping) {
    drawSprite(resolveActivitySprite(skin, "propKeyboard"), frameKey, CX, bodyBottom + 1);
  } else if (act === "chatting") {
    drawSprite(resolveActivitySprite(skin, "propChat"), frameKey, CX + bodyHalfW + 8, CY - 24);
  } else if (act === "reading") {
    drawSprite(resolveActivitySprite(skin, "propBook"), frameKey, CX, bodyBottom - 1);
  }
}

export const SKIN_PROMPT = `You are creating a pixel-art skin for my desktop companion (Pixel Pal) in JSON format ("companion-skin/1").
Read my character description (or attached image) and return ONE valid skin JSON file (inside a \`\`\`json ... \`\`\` code block), ready to paste into the app.

### Design guidelines
- The character can be anything: a movie/game/anime character, pet, robot, meme, or original idea.
- Draw a recognizable silhouette, distinctive head/ears/hair/mask shape, clean colors, and a crisp dark outline.
- Avoid generic circles unless the character is actually round.
- Do NOT draw glasses or headphones into "faceBase" (Pixel Pal automatically renders reactive glasses and headphones over the character).

### Technical specification ("companion-skin/1")
- Virtual stage: 180x158 pixels, character centered at (0, 0). Transparent pixel is "." (dot).
- Main sprite "faceBase" (recommended 64x64 to 120x92 px) — body/head with "anchor" at the center of the head.
- Eyes: "eyeL" (anchor at the center of the eye) and "eyeR": { "mirror": "eyeL" }.
  - Default eye offsets are (-33, -7) and (+33, -7) from head center; set custom coordinates in "layout": { "eyeOffset": [dx, dy], "mouthOffset": [0, my] } so the eyes sit naturally inside the face.
  - Eye frames in "eyeL.frames": "open", "wide", "half", "shut", "happy", "angry", "sad", "heart", "star", "glitch".
  - In "eyes.frames", specify "pupil": "auto" (with "box": [x0, y0, x1, y1] inside eyeL bounds where the pupil can move) or "pupil": null (for shut/happy/heart/star/glitch).
- Pupil: "pupil" with frames "S", "M", "L" (e.g. 3x3, 5x5, 7x7 px).
- Mouth: "mouth" with frames "neutral", "happy", "grin", "frown", "o", "talkA", "talkB".
- Palette "colors": up to 14 colors in "#RRGGBB" format. Every character (except ".") used in any sprite MUST be declared in that sprite's "keys" and map to a color name in "colors".
- STRICT RULE: Every row string inside a sprite MUST have the exact same character length, and every frame of the same sprite MUST have the same width and height.

### Minimal working JSON structure:
\`\`\`json
{
  "format": "companion-skin/1",
  "id": "my-buddy",
  "name": "My Buddy",
  "accent": "#7dd3fc",
  "colors": {
    "body": "#58a6ff",
    "shade": "#2b6cb0",
    "outline": "#111827",
    "eye": "#ffffff",
    "pupil": "#0f172a",
    "mouth": "#111827"
  },
  "layout": {
    "eyeOffset": [20, -6],
    "mouthOffset": [0, 16]
  },
  "faceBase": "faceBase",
  "mouth": "mouth",
  "sprites": {
    "faceBase": {
      "keys": { "b": "body", "s": "shade", "k": "outline" },
      "anchor": [32, 32],
      "frames": { "base": ["...64 chars per row..."] }
    },
    "eyeL": {
      "keys": { "w": "eye", "k": "outline" },
      "anchor": [8, 8],
      "frames": {
        "open": ["..."],
        "shut": ["..."],
        "happy": ["..."],
        "angry": ["..."]
      }
    },
    "eyeR": { "mirror": "eyeL" },
    "pupil": {
      "keys": { "p": "pupil" },
      "anchor": [3, 3],
      "frames": {
        "S": [".......", ".......", "..ppp..", "..ppp..", "..ppp..", ".......", "......."],
        "M": [".......", ".ppppp.", ".ppppp.", ".ppppp.", ".ppppp.", ".ppppp.", "......."],
        "L": ["ppppppp", "ppppppp", "ppppppp", "ppppppp", "ppppppp", "ppppppp", "ppppppp"]
      }
    },
    "mouth": {
      "keys": { "m": "mouth" },
      "anchor": [6, 2],
      "frames": {
        "neutral": ["............", "..mmmmmmmm.."],
        "happy": ["..m......m..", "...mmmmmm..."],
        "frown": ["...mmmmmm...", "..m......m.."],
        "o": ["....mmmm....", "...m....m..."],
        "talkA": ["...mmmmmm...", "...m....m..."],
        "talkB": ["..mmmmmmmm..", "..m......m.."]
      }
    }
  },
  "eyes": {
    "sprites": { "eyeL": "eyeL", "eyeR": "eyeR", "pupilL": "pupil", "pupilR": "pupil" },
    "converge": 1,
    "pupils": ["S", "M", "L"],
    "pupilDefault": "M",
    "frames": {
      "open": { "pupil": "auto", "box": [4, 4, 12, 12] },
      "shut": { "pupil": null },
      "happy": { "pupil": null },
      "angry": { "pupil": "auto", "box": [4, 6, 12, 12] }
    }
  }
}
\`\`\`

Describe the character I want below:
`;
