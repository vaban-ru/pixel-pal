import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getStrings } from "./i18n";
import type { AppSettings } from "./types";

// ---------- types ----------

type Tool = "brush" | "line" | "arrow" | "rect" | "fill" | "pixelate" | "text";
type Pt = { x: number; y: number };
type Rect = { x: number; y: number; w: number; h: number };

type Annotation =
  | { kind: "brush"; color: string; width: number; points: Pt[] }
  | { kind: "line" | "arrow"; color: string; width: number; a: Pt; b: Pt }
  | { kind: "rect"; color: string; width: number; a: Pt; b: Pt }
  | { kind: "fill"; color: string; a: Pt; b: Pt }
  | { kind: "pixelate"; block: number; a: Pt; b: Pt }
  | { kind: "text"; color: string; size: number; at: Pt; text: string };

type Drag =
  | { mode: "select"; start: Pt }
  | { mode: "moveText"; index: number; start: Pt; orig: Pt; moved: boolean }
  | { mode: "move"; start: Pt; orig: Rect }
  | { mode: "resize"; handle: string; orig: Rect }
  | { mode: "draw"; ann: Annotation };

interface ShotStart {
  mode: "region" | "full";
  width: number;
  height: number;
  monitors: Rect[];
  cursorX: number;
  cursorY: number;
  nonce: number;
}

// ---------- elements ----------

const canvas = document.getElementById("shot-canvas") as HTMLCanvasElement;
const ctx = canvas.getContext("2d") as CanvasRenderingContext2D;
const hintEl = document.getElementById("shot-hint") as HTMLDivElement;
const sizeEl = document.getElementById("shot-size") as HTMLDivElement;
const toolsEl = document.getElementById("shot-tools") as HTMLDivElement;
const actionsEl = document.getElementById("shot-actions") as HTMLDivElement;
const paletteEl = document.getElementById("shot-palette") as HTMLDivElement;
const colorBtn = document.getElementById("shot-color") as HTMLButtonElement;
const swatchEl = document.getElementById("shot-color-swatch") as HTMLSpanElement;
const sizeBtn = document.getElementById("shot-size-btn") as HTMLButtonElement;
const sizeLineEl = document.getElementById("shot-size-line") as unknown as SVGLineElement;
const sizesEl = document.getElementById("shot-sizes") as HTMLDivElement;
const undoBtn = document.getElementById("shot-undo") as HTMLButtonElement;
const copyBtn = document.getElementById("shot-copy") as HTMLButtonElement;
const saveBtn = document.getElementById("shot-save") as HTMLButtonElement;
const closeBtn = document.getElementById("shot-close") as HTMLButtonElement;
const copyLabel = document.getElementById("shot-copy-label") as HTMLSpanElement;
const saveLabel = document.getElementById("shot-save-label") as HTMLSpanElement;
const textInput = document.getElementById("shot-text-input") as HTMLTextAreaElement;
const toolButtons = Array.from(toolsEl.querySelectorAll<HTMLButtonElement>("[data-tool]"));

const PALETTE = [
  "#ef4444",
  "#f97316",
  "#facc15",
  "#22c55e",
  "#06b6d4",
  "#3b82f6",
  "#a855f7",
  "#ec4899",
  "#ffffff",
  "#94a3b8",
  "#1e293b",
  "#000000",
];
// Five thickness levels, in CSS pixels (scaled by devicePixelRatio when drawn).
const STROKE_WIDTHS = [2, 3, 5, 8, 12];
const TEXT_SIZES = [14, 18, 24, 32, 44];
const PIXEL_BLOCKS = [3, 5, 7, 10, 14];
const LEVELS = STROKE_WIDTHS.length;

// ---------- state ----------

let lang: "ru" | "en" = "ru";
let base: HTMLImageElement | null = null;
let monitors: Rect[] = [];
let sel: Rect | null = null;
let annotations: Annotation[] = [];
let tool: Tool | null = null;
let color = localStorage.getItem("shot.color") || "#ef4444";
let sizeIdx = Math.min(LEVELS - 1, Math.max(0, Number(localStorage.getItem("shot.size2") ?? "1") || 0));
let drag: Drag | null = null;
let pointer: Pt = { x: 0, y: 0 };
let textAt: Pt | null = null;
/** Color / size of the text being edited (kept from the original when re-editing). */
let textColor = "";
let textPx = 0;
let errorTimer: number | null = null;
let busy = false;
let active = false;
let renderQueued = false;

const s = () => getStrings(lang);

// ---------- geometry ----------

/** Image pixels per CSS pixel. */
function scale(): number {
  return canvas.width / Math.max(1, canvas.clientWidth);
}

function toImage(e: { clientX: number; clientY: number }): Pt {
  const k = scale();
  return { x: Math.round(e.clientX * k), y: Math.round(e.clientY * k) };
}

function rectFrom(a: Pt, b: Pt): Rect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    w: Math.abs(a.x - b.x),
    h: Math.abs(a.y - b.y),
  };
}

function inRect(p: Pt, r: Rect, pad = 0): boolean {
  return p.x >= r.x - pad && p.y >= r.y - pad && p.x <= r.x + r.w + pad && p.y <= r.y + r.h + pad;
}

function monitorAt(p: Pt): Rect {
  return (
    monitors.find((m) => inRect(p, m)) ??
    monitors[0] ?? { x: 0, y: 0, w: canvas.width, h: canvas.height }
  );
}

function clampRect(r: Rect): Rect {
  const x = Math.max(0, Math.min(r.x, canvas.width - 1));
  const y = Math.max(0, Math.min(r.y, canvas.height - 1));
  return {
    x,
    y,
    w: Math.max(1, Math.min(r.w, canvas.width - x)),
    h: Math.max(1, Math.min(r.h, canvas.height - y)),
  };
}

function dpr(): number {
  return Math.max(1, window.devicePixelRatio || 1);
}

function strokeWidth(): number {
  return STROKE_WIDTHS[sizeIdx] * dpr();
}

function textSize(): number {
  return TEXT_SIZES[sizeIdx] * dpr();
}

function pixelBlock(): number {
  return Math.round(PIXEL_BLOCKS[sizeIdx] * dpr());
}

function setSize(idx: number) {
  sizeIdx = Math.min(LEVELS - 1, Math.max(0, idx));
  localStorage.setItem("shot.size2", String(sizeIdx));
  if (!sizesEl.classList.contains("hidden")) buildSizes();
  syncToolbar();
}

/** Index of the topmost text annotation under p, or -1. */
function textAt_hit(p: Pt): number {
  for (let i = annotations.length - 1; i >= 0; i--) {
    const a = annotations[i];
    if (a.kind !== "text") continue;
    const lines = a.text.split("\n");
    ctx.save();
    ctx.font = `700 ${a.size}px "Segoe UI", sans-serif`;
    const w = Math.max(...lines.map((l) => ctx.measureText(l).width));
    ctx.restore();
    const h = lines.length * a.size * 1.2;
    const pad = 4 * scale();
    if (inRect(p, { x: a.at.x, y: a.at.y, w, h }, pad)) return i;
  }
  return -1;
}

/** Makes the a→b box a square (Shift held). */
function squareFrom(a: Pt, b: Pt): Pt {
  const side = Math.max(Math.abs(b.x - a.x), Math.abs(b.y - a.y));
  return { x: a.x + Math.sign(b.x - a.x || 1) * side, y: a.y + Math.sign(b.y - a.y || 1) * side };
}

/** Snaps b to 15° steps around a (Shift held). */
function snapAngle(a: Pt, b: Pt): Pt {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const len = Math.hypot(dx, dy);
  const step = Math.PI / 12;
  const ang = Math.round(Math.atan2(dy, dx) / step) * step;
  return { x: Math.round(a.x + Math.cos(ang) * len), y: Math.round(a.y + Math.sin(ang) * len) };
}

const HANDLES = ["nw", "n", "ne", "e", "se", "s", "sw", "w"] as const;

function handlePoints(r: Rect): Record<string, Pt> {
  const cx = r.x + r.w / 2;
  const cy = r.y + r.h / 2;
  return {
    nw: { x: r.x, y: r.y },
    n: { x: cx, y: r.y },
    ne: { x: r.x + r.w, y: r.y },
    e: { x: r.x + r.w, y: cy },
    se: { x: r.x + r.w, y: r.y + r.h },
    s: { x: cx, y: r.y + r.h },
    sw: { x: r.x, y: r.y + r.h },
    w: { x: r.x, y: cy },
  };
}

function handleAt(p: Pt): string | null {
  if (!sel) return null;
  const tol = 7 * scale();
  const pts = handlePoints(sel);
  for (const h of HANDLES) {
    const hp = pts[h];
    if (Math.abs(p.x - hp.x) <= tol && Math.abs(p.y - hp.y) <= tol) return h;
  }
  return null;
}

function resizeRect(orig: Rect, handle: string, p: Pt): Rect {
  let x1 = orig.x;
  let y1 = orig.y;
  let x2 = orig.x + orig.w;
  let y2 = orig.y + orig.h;
  if (handle.includes("w")) x1 = p.x;
  if (handle.includes("e")) x2 = p.x;
  if (handle.includes("n")) y1 = p.y;
  if (handle.includes("s")) y2 = p.y;
  return rectFrom({ x: x1, y: y1 }, { x: x2, y: y2 });
}

const HANDLE_CURSORS: Record<string, string> = {
  nw: "nwse-resize",
  se: "nwse-resize",
  ne: "nesw-resize",
  sw: "nesw-resize",
  n: "ns-resize",
  s: "ns-resize",
  e: "ew-resize",
  w: "ew-resize",
};

// ---------- drawing ----------

function drawArrowHead(c: CanvasRenderingContext2D, a: Pt, b: Pt, width: number) {
  const ang = Math.atan2(b.y - a.y, b.x - a.x);
  const len = Math.max(12, width * 4);
  const spread = Math.PI / 7;
  c.beginPath();
  c.moveTo(b.x, b.y);
  c.lineTo(b.x - len * Math.cos(ang - spread), b.y - len * Math.sin(ang - spread));
  c.lineTo(b.x - len * Math.cos(ang + spread), b.y - len * Math.sin(ang + spread));
  c.closePath();
  c.fill();
}

let pixelTmp: HTMLCanvasElement | null = null;

function drawPixelate(c: CanvasRenderingContext2D, r: Rect, block: number) {
  if (!base || r.w < 1 || r.h < 1) return;
  const cw = Math.max(1, Math.ceil(r.w / block));
  const ch = Math.max(1, Math.ceil(r.h / block));
  pixelTmp ??= document.createElement("canvas");
  pixelTmp.width = cw;
  pixelTmp.height = ch;
  const t = pixelTmp.getContext("2d") as CanvasRenderingContext2D;
  t.imageSmoothingEnabled = true;
  t.drawImage(base, r.x, r.y, r.w, r.h, 0, 0, cw, ch);
  c.save();
  c.imageSmoothingEnabled = false;
  c.drawImage(pixelTmp, 0, 0, cw, ch, r.x, r.y, r.w, r.h);
  c.restore();
}

function drawAnnotation(c: CanvasRenderingContext2D, a: Annotation) {
  c.lineCap = "round";
  c.lineJoin = "round";
  switch (a.kind) {
    case "brush": {
      c.strokeStyle = a.color;
      c.lineWidth = a.width;
      c.beginPath();
      a.points.forEach((p, i) => (i === 0 ? c.moveTo(p.x, p.y) : c.lineTo(p.x, p.y)));
      if (a.points.length === 1) c.lineTo(a.points[0].x + 0.1, a.points[0].y);
      c.stroke();
      break;
    }
    case "line":
    case "arrow": {
      c.strokeStyle = a.color;
      c.fillStyle = a.color;
      c.lineWidth = a.width;
      const ang = Math.atan2(a.b.y - a.a.y, a.b.x - a.a.x);
      // Stop the shaft short of the tip so the head stays sharp.
      const shorten = a.kind === "arrow" ? Math.max(12, a.width * 4) * 0.6 : 0;
      c.beginPath();
      c.moveTo(a.a.x, a.a.y);
      c.lineTo(a.b.x - Math.cos(ang) * shorten, a.b.y - Math.sin(ang) * shorten);
      c.stroke();
      if (a.kind === "arrow") drawArrowHead(c, a.a, a.b, a.width);
      break;
    }
    case "rect": {
      const r = rectFrom(a.a, a.b);
      c.strokeStyle = a.color;
      c.lineWidth = a.width;
      c.lineJoin = "miter";
      c.strokeRect(r.x, r.y, r.w, r.h);
      break;
    }
    case "fill": {
      const r = rectFrom(a.a, a.b);
      c.fillStyle = a.color;
      c.fillRect(r.x, r.y, r.w, r.h);
      break;
    }
    case "pixelate":
      drawPixelate(c, rectFrom(a.a, a.b), a.block);
      break;
    case "text": {
      c.fillStyle = a.color;
      c.font = `700 ${a.size}px "Segoe UI", sans-serif`;
      c.textBaseline = "top";
      a.text.split("\n").forEach((line, i) => c.fillText(line, a.at.x, a.at.y + i * a.size * 1.2));
      break;
    }
  }
}

function render() {
  renderQueued = false;
  if (!base) return;
  ctx.drawImage(base, 0, 0);
  ctx.fillStyle = "rgba(0, 0, 0, 0.45)";
  if (!sel) {
    ctx.fillRect(0, 0, canvas.width, canvas.height);
  } else {
    const { x, y, w, h } = sel;
    ctx.fillRect(0, 0, canvas.width, y);
    ctx.fillRect(0, y + h, canvas.width, canvas.height - y - h);
    ctx.fillRect(0, y, x, h);
    ctx.fillRect(x + w, y, canvas.width - x - w, h);

    ctx.save();
    ctx.beginPath();
    ctx.rect(x, y, w, h);
    ctx.clip();
    for (const a of annotations) drawAnnotation(ctx, a);
    if (drag?.mode === "draw") drawAnnotation(ctx, drag.ann);
    ctx.restore();

    const k = scale();
    ctx.strokeStyle = "#38bdf8";
    ctx.lineWidth = Math.max(1, k);
    ctx.setLineDash([6 * k, 4 * k]);
    ctx.strokeRect(x + 0.5, y + 0.5, w - 1, h - 1);
    ctx.setLineDash([]);
    const hs = 7 * k;
    ctx.fillStyle = "#38bdf8";
    ctx.strokeStyle = "#07101f";
    ctx.lineWidth = Math.max(1, k);
    for (const hp of Object.values(handlePoints(sel))) {
      ctx.fillRect(hp.x - hs / 2, hp.y - hs / 2, hs, hs);
      ctx.strokeRect(hp.x - hs / 2, hp.y - hs / 2, hs, hs);
    }
  }
  layoutChrome();
}

function requestRender() {
  if (renderQueued) return;
  renderQueued = true;
  requestAnimationFrame(render);
}

// ---------- chrome (toolbars, labels) ----------

function placeBox(el: HTMLElement, left: number, top: number, bounds: Rect) {
  const w = el.offsetWidth;
  const h = el.offsetHeight;
  el.style.left = `${Math.max(bounds.x + 4, Math.min(left, bounds.x + bounds.w - w - 4))}px`;
  el.style.top = `${Math.max(bounds.y + 4, Math.min(top, bounds.y + bounds.h - h - 4))}px`;
}

function layoutChrome() {
  const k = scale();
  const showEditor = !!sel && !(drag && drag.mode === "select");
  toolsEl.classList.toggle("hidden", !showEditor);
  actionsEl.classList.toggle("hidden", !showEditor);
  if (!showEditor) {
    paletteEl.classList.add("hidden");
    sizesEl.classList.add("hidden");
  }

  // Hint while nothing is selected, on the monitor under the pointer (errors stay visible).
  if (!hintEl.classList.contains("error")) hintEl.classList.toggle("hidden", !!sel);
  if (!sel && !hintEl.classList.contains("error")) {
    const m = monitorAt(pointer);
    hintEl.style.left = `${(m.x + m.w / 2) / k}px`;
    hintEl.style.top = `${m.y / k + 18}px`;
  }

  if (!sel) {
    sizeEl.classList.add("hidden");
    return;
  }
  const r = { x: sel.x / k, y: sel.y / k, w: sel.w / k, h: sel.h / k };
  const mi = monitorAt({ x: sel.x + sel.w / 2, y: sel.y + sel.h / 2 });
  const mon = { x: mi.x / k, y: mi.y / k, w: mi.w / k, h: mi.h / k };

  sizeEl.classList.remove("hidden");
  sizeEl.textContent = `${sel.w} × ${sel.h}`;
  const sizeTop = r.y - sizeEl.offsetHeight - 4 >= mon.y ? r.y - sizeEl.offsetHeight - 4 : r.y + 4;
  placeBox(sizeEl, r.x, sizeTop, mon);

  if (!showEditor) return;

  // Tools: right of the selection, else left, else inside.
  const tw = toolsEl.offsetWidth;
  let toolsLeft = r.x + r.w + 8;
  if (toolsLeft + tw > mon.x + mon.w - 4) {
    toolsLeft = r.x - tw - 8 >= mon.x + 4 ? r.x - tw - 8 : r.x + r.w - tw - 8;
  }
  placeBox(toolsEl, toolsLeft, r.y, mon);

  // Actions: under the selection (right-aligned), else above, else inside.
  const ah = actionsEl.offsetHeight;
  let actionsTop = r.y + r.h + 8;
  if (actionsTop + ah > mon.y + mon.h - 4) {
    actionsTop = r.y - ah - 8 >= mon.y + 4 ? r.y - ah - 8 : r.y + r.h - ah - 8;
  }
  placeBox(actionsEl, r.x + r.w - actionsEl.offsetWidth, actionsTop, mon);

  const toolsRight = toolsEl.getBoundingClientRect().left > r.x + r.w / 2;
  for (const [pop, anchor] of [
    [paletteEl, colorBtn],
    [sizesEl, sizeBtn],
  ] as const) {
    if (pop.classList.contains("hidden")) continue;
    const ab = anchor.getBoundingClientRect();
    const left = toolsRight ? ab.right + 6 : ab.left - pop.offsetWidth - 6;
    placeBox(pop, left, ab.top, mon);
  }
}

function syncToolbar() {
  for (const b of toolButtons) b.classList.toggle("active", b.dataset.tool === tool);
  swatchEl.style.background = color;
  sizeLineEl.style.strokeWidth = String(1 + sizeIdx * 1.2);
  undoBtn.disabled = annotations.length === 0;
  undoBtn.style.opacity = annotations.length === 0 ? "0.45" : "1";
  updateCursor();
}

function applyLabels() {
  const t = s();
  hintEl.textContent = t.shotHintSelect;
  copyLabel.textContent = t.shotCopy;
  saveLabel.textContent = t.shotSave;
  const titles: Record<Tool, string> = {
    brush: t.shotToolBrush,
    line: t.shotToolLine,
    arrow: t.shotToolArrow,
    rect: t.shotToolRect,
    fill: t.shotToolFill,
    pixelate: t.shotToolPixelate,
    text: t.shotToolText,
  };
  for (const b of toolButtons) b.title = titles[b.dataset.tool as Tool];
  colorBtn.title = t.shotColor;
  sizeBtn.title = t.shotSize;
  undoBtn.title = t.shotUndo;
  copyBtn.title = `${t.shotCopy} (Ctrl+C)`;
  saveBtn.title = `${t.shotSave} (Ctrl+S)`;
  closeBtn.title = `${t.shotClose} (Esc)`;
}

function buildPalette() {
  paletteEl.innerHTML = "";
  for (const c of PALETTE) {
    const b = document.createElement("button");
    b.type = "button";
    b.style.background = c;
    b.classList.toggle("active", c.toLowerCase() === color.toLowerCase());
    b.addEventListener("click", () => setColor(c));
    paletteEl.appendChild(b);
  }
  const label = document.createElement("label");
  const input = document.createElement("input");
  input.type = "color";
  input.value = /^#[0-9a-f]{6}$/i.test(color) ? color : "#ef4444";
  input.addEventListener("input", () => setColor(input.value, false));
  const span = document.createElement("span");
  span.textContent = s().shotCustomColor;
  label.append(input, span);
  paletteEl.appendChild(label);
}

function buildSizes() {
  sizesEl.innerHTML = "";
  for (let i = 0; i < LEVELS; i++) {
    const b = document.createElement("button");
    b.type = "button";
    b.classList.toggle("active", i === sizeIdx);
    if (tool === "text") {
      const sample = document.createElement("span");
      sample.className = "shot-size-text";
      sample.style.fontSize = `${Math.min(TEXT_SIZES[i], 22)}px`;
      sample.style.color = color;
      sample.textContent = "Aa";
      b.appendChild(sample);
    } else if (tool === "pixelate") {
      const ns = "http://www.w3.org/2000/svg";
      const svg = document.createElementNS(ns, "svg");
      svg.setAttribute("viewBox", "0 0 64 22");
      const cell = PIXEL_BLOCKS[i];
      for (let y = 0; y * cell < 22; y++) {
        for (let x = 0; x * cell < 64; x++) {
          const rect = document.createElementNS(ns, "rect");
          rect.setAttribute("x", String(x * cell));
          rect.setAttribute("y", String(y * cell));
          rect.setAttribute("width", String(cell));
          rect.setAttribute("height", String(cell));
          rect.setAttribute("fill", (x + y) % 2 ? "#64748b" : "#cbd5e1");
          svg.appendChild(rect);
        }
      }
      b.appendChild(svg);
    } else {
      const ns = "http://www.w3.org/2000/svg";
      const svg = document.createElementNS(ns, "svg");
      svg.setAttribute("viewBox", "0 0 64 22");
      const line = document.createElementNS(ns, "line");
      line.setAttribute("x1", "6");
      line.setAttribute("y1", "11");
      line.setAttribute("x2", "58");
      line.setAttribute("y2", "11");
      line.setAttribute("stroke", color);
      line.setAttribute("stroke-linecap", "round");
      line.setAttribute("stroke-width", String(Math.min(STROKE_WIDTHS[i], 16)));
      svg.appendChild(line);
      b.appendChild(svg);
    }
    const label = document.createElement("span");
    label.textContent =
      tool === "text" ? `${TEXT_SIZES[i]}` : tool === "pixelate" ? `${PIXEL_BLOCKS[i]}` : `${STROKE_WIDTHS[i]}`;
    b.appendChild(label);
    b.addEventListener("click", () => {
      setSize(i);
      sizesEl.classList.add("hidden");
    });
    sizesEl.appendChild(b);
  }
}

function setColor(c: string, close = true) {
  color = c;
  localStorage.setItem("shot.color", c);
  if (textAt) {
    textColor = c;
    textInput.style.color = c;
  }
  if (!sizesEl.classList.contains("hidden")) buildSizes();
  syncToolbar();
  if (close) paletteEl.classList.add("hidden");
  else buildPalette();
}

function updateCursor() {
  if (!sel || drag?.mode === "select") {
    canvas.style.cursor = "crosshair";
    return;
  }
  const h = handleAt(pointer);
  if (h) canvas.style.cursor = HANDLE_CURSORS[h];
  else if ((tool === null || tool === "text") && inRect(pointer, sel) && textAt_hit(pointer) >= 0)
    canvas.style.cursor = "move";
  else if (inRect(pointer, sel)) canvas.style.cursor = tool === "text" ? "text" : tool ? "crosshair" : "move";
  else canvas.style.cursor = "crosshair";
}

// ---------- text tool ----------

function openTextInput(at: Pt, preset?: { text: string; color: string; size: number }) {
  commitText();
  textAt = at;
  textColor = preset?.color ?? color;
  textPx = preset?.size ?? textSize();
  const k = scale();
  const px = textPx / k;
  textInput.value = preset?.text ?? "";
  textInput.style.left = `${at.x / k}px`;
  textInput.style.top = `${at.y / k}px`;
  textInput.style.fontSize = `${px}px`;
  textInput.style.color = textColor;
  textInput.style.height = `${px * 1.2 + 2}px`;
  textInput.style.width = `${px * 2}px`;
  textInput.classList.remove("hidden");
  autosizeText();
  requestAnimationFrame(() => {
    textInput.focus();
    textInput.setSelectionRange(textInput.value.length, textInput.value.length);
  });
}

function autosizeText() {
  const k = scale();
  const px = (textPx || textSize()) / k;
  const lines = textInput.value.split("\n");
  ctx.save();
  ctx.font = `700 ${px}px "Segoe UI", sans-serif`;
  const widest = Math.max(...lines.map((l) => ctx.measureText(l).width), px);
  ctx.restore();
  textInput.style.width = `${widest + px}px`;
  textInput.style.height = `${lines.length * px * 1.2 + 2}px`;
}

function commitText() {
  if (!textAt) return;
  const text = textInput.value.replace(/\s+$/, "");
  if (text) {
    annotations.push({ kind: "text", color: textColor || color, size: textPx || textSize(), at: textAt, text });
  }
  textAt = null;
  textInput.classList.add("hidden");
  textInput.blur();
  syncToolbar();
  requestRender();
}

textInput.addEventListener("input", autosizeText);
textInput.addEventListener("keydown", (e) => {
  e.stopPropagation();
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    commitText();
  } else if (e.key === "Escape") {
    e.preventDefault();
    textInput.value = "";
    commitText();
  }
});

// ---------- pointer ----------

canvas.addEventListener("pointerdown", (e) => {
  if (!active || busy || e.button !== 0) return;
  paletteEl.classList.add("hidden");
  sizesEl.classList.add("hidden");
  canvas.focus();
  const p = toImage(e);
  pointer = p;
  canvas.setPointerCapture(e.pointerId);

  if (textAt) {
    commitText();
    if (tool === "text") return;
  }

  if (sel) {
    const h = handleAt(p);
    if (h) {
      drag = { mode: "resize", handle: h, orig: { ...sel } };
      return;
    }
    if (inRect(p, sel)) {
      if (tool === null || tool === "text") {
        const hit = textAt_hit(p);
        if (hit >= 0) {
          const a = annotations[hit] as Extract<Annotation, { kind: "text" }>;
          drag = { mode: "moveText", index: hit, start: p, orig: { ...a.at }, moved: false };
          return;
        }
      }
      if (tool === "text") {
        openTextInput(p);
        return;
      }
      if (tool) {
        drag = { mode: "draw", ann: newAnnotation(tool, p) };
        requestRender();
        return;
      }
      drag = { mode: "move", start: p, orig: { ...sel } };
      return;
    }
  }
  drag = { mode: "select", start: p };
  sel = { x: p.x, y: p.y, w: 0, h: 0 };
  requestRender();
});

function newAnnotation(t: Exclude<Tool, "text">, p: Pt): Annotation {
  switch (t) {
    case "brush":
      return { kind: "brush", color, width: strokeWidth(), points: [p] };
    case "line":
    case "arrow":
      return { kind: t, color, width: strokeWidth(), a: p, b: p };
    case "rect":
      return { kind: "rect", color, width: strokeWidth(), a: p, b: p };
    case "fill":
      return { kind: "fill", color, a: p, b: p };
    case "pixelate":
      return { kind: "pixelate", block: pixelBlock(), a: p, b: p };
  }
}

canvas.addEventListener("pointermove", (e) => {
  if (!active) return;
  const p = toImage(e);
  pointer = p;
  if (!drag) {
    updateCursor();
    if (!sel) requestRender();
    return;
  }
  switch (drag.mode) {
    case "select":
      sel = rectFrom(drag.start, p);
      break;
    case "move": {
      const dx = p.x - drag.start.x;
      const dy = p.y - drag.start.y;
      sel = {
        ...drag.orig,
        x: Math.max(0, Math.min(drag.orig.x + dx, canvas.width - drag.orig.w)),
        y: Math.max(0, Math.min(drag.orig.y + dy, canvas.height - drag.orig.h)),
      };
      break;
    }
    case "resize":
      sel = resizeRect(drag.orig, drag.handle, p);
      break;
    case "moveText": {
      const a = annotations[drag.index];
      if (a?.kind === "text") {
        const dx = p.x - drag.start.x;
        const dy = p.y - drag.start.y;
        if (Math.hypot(dx, dy) > 2 * scale()) drag.moved = true;
        a.at = { x: drag.orig.x + dx, y: drag.orig.y + dy };
      }
      break;
    }
    case "draw": {
      const a = drag.ann;
      if (a.kind === "brush") a.points.push(p);
      else if (a.kind === "line" || a.kind === "arrow") a.b = e.shiftKey ? snapAngle(a.a, p) : p;
      else if (a.kind === "rect") a.b = e.shiftKey ? squareFrom(a.a, p) : p;
      else if (a.kind === "fill" || a.kind === "pixelate") a.b = p;
      break;
    }
  }
  requestRender();
});

function endDrag(e: PointerEvent) {
  if (!drag) return;
  const d = drag;
  drag = null;
  if (canvas.hasPointerCapture(e.pointerId)) canvas.releasePointerCapture(e.pointerId);

  if (d.mode === "select") {
    if (!sel || sel.w < 4 || sel.h < 4) {
      // A click without dragging grabs the whole monitor under the pointer.
      sel = { ...monitorAt(toImage(e)) };
    }
    sel = clampRect(sel);
  } else if (d.mode === "moveText") {
    // A click (no drag) on text with the Text tool reopens it for editing.
    const a = annotations[d.index];
    if (!d.moved && tool === "text" && a?.kind === "text") {
      annotations.splice(d.index, 1);
      openTextInput(a.at, { text: a.text, color: a.color, size: a.size });
    }
  } else if (d.mode === "resize" && sel) {
    sel = clampRect(sel.w < 4 || sel.h < 4 ? d.orig : sel);
  } else if (d.mode === "draw") {
    const a = d.ann;
    const tiny =
      (a.kind === "line" ||
        a.kind === "arrow" ||
        a.kind === "rect" ||
        a.kind === "fill" ||
        a.kind === "pixelate") &&
      Math.hypot(a.b.x - a.a.x, a.b.y - a.a.y) < 3;
    if (!tiny) annotations.push(a);
  }
  syncToolbar();
  requestRender();
}

canvas.addEventListener("pointerup", endDrag);
canvas.addEventListener("pointercancel", endDrag);
canvas.addEventListener("dblclick", (e) => {
  if (!active || tool) return;
  if (!sel || !inRect(toImage(e), sel)) return;
  void copyAndClose();
});

// ---------- toolbar ----------

for (const b of toolButtons) {
  b.addEventListener("click", () => selectTool(b.dataset.tool as Tool));
}

function selectTool(t: Tool) {
  commitText();
  tool = tool === t ? null : t;
  if (!sizesEl.classList.contains("hidden")) buildSizes();
  syncToolbar();
}

function showError(msg: string) {
  hintEl.textContent = msg;
  hintEl.classList.add("error");
  hintEl.classList.remove("hidden");
  const k = scale();
  const m = sel ? monitorAt({ x: sel.x, y: sel.y }) : monitorAt(pointer);
  hintEl.style.left = `${(m.x + m.w / 2) / k}px`;
  hintEl.style.top = `${m.y / k + 18}px`;
  if (errorTimer !== null) window.clearTimeout(errorTimer);
  errorTimer = window.setTimeout(() => {
    hintEl.classList.remove("error");
    hintEl.textContent = s().shotHintSelect;
    layoutChrome();
  }, 5000);
}

colorBtn.addEventListener("click", () => {
  const open = paletteEl.classList.contains("hidden");
  sizesEl.classList.add("hidden");
  if (open) buildPalette();
  paletteEl.classList.toggle("hidden", !open);
  layoutChrome();
});

sizeBtn.addEventListener("click", () => {
  const open = sizesEl.classList.contains("hidden");
  paletteEl.classList.add("hidden");
  if (open) buildSizes();
  sizesEl.classList.toggle("hidden", !open);
  layoutChrome();
});

canvas.addEventListener(
  "wheel",
  (e) => {
    if (!active || !sel) return;
    e.preventDefault();
    setSize(sizeIdx + (e.deltaY < 0 ? 1 : -1));
  },
  { passive: false }
);

// Ctrl+C also arrives as a native "copy" event when the keydown is swallowed.
document.addEventListener("copy", (e) => {
  if (!active || textAt || !sel) return;
  e.preventDefault();
  void copyAndClose();
});

undoBtn.addEventListener("click", undo);
copyBtn.addEventListener("click", () => void copyAndClose());
saveBtn.addEventListener("click", () => void save());
closeBtn.addEventListener("click", close);

function undo() {
  commitText();
  annotations.pop();
  syncToolbar();
  requestRender();
}

// ---------- keyboard ----------

const TOOL_KEYS: Record<string, Tool> = {
  KeyB: "brush",
  KeyL: "line",
  KeyA: "arrow",
  KeyF: "rect",
  KeyR: "fill",
  KeyP: "pixelate",
  KeyT: "text",
};

window.addEventListener("keydown", (e) => {
  if (!active || textAt) return;
  if (e.key === "Escape") {
    e.preventDefault();
    close();
    return;
  }
  if (e.ctrlKey && e.code === "KeyC") {
    e.preventDefault();
    if (sel) void copyAndClose();
    return;
  }
  if (e.ctrlKey && e.code === "KeyS") {
    e.preventDefault();
    if (sel) void save();
    return;
  }
  if (e.ctrlKey && e.code === "KeyZ") {
    e.preventDefault();
    undo();
    return;
  }
  if (e.key === "Enter") {
    e.preventDefault();
    if (sel) void copyAndClose();
    else {
      sel = { ...monitorAt(pointer) };
      syncToolbar();
      requestRender();
    }
    return;
  }
  if (!e.ctrlKey && !e.altKey && sel && TOOL_KEYS[e.code]) {
    e.preventDefault();
    selectTool(TOOL_KEYS[e.code]);
  }
});

// ---------- export ----------

async function renderPng(): Promise<Uint8Array | null> {
  if (!base || !sel) return null;
  commitText();
  const out = document.createElement("canvas");
  out.width = sel.w;
  out.height = sel.h;
  const o = out.getContext("2d") as CanvasRenderingContext2D;
  o.drawImage(base, sel.x, sel.y, sel.w, sel.h, 0, 0, sel.w, sel.h);
  o.translate(-sel.x, -sel.y);
  for (const a of annotations) drawAnnotation(o, a);
  const blob = await new Promise<Blob | null>((resolve) => out.toBlob(resolve, "image/png"));
  if (!blob) return null;
  return new Uint8Array(await blob.arrayBuffer());
}

async function copyAndClose() {
  if (busy) return;
  busy = true;
  try {
    const png = await renderPng();
    if (!png) return;
    await invoke("shot_copy", png);
    reset();
  } catch (err) {
    console.error("copy failed", err);
    showError(`${s().shotCopy}: ${String(err)}`);
  } finally {
    busy = false;
  }
}

async function save() {
  if (busy) return;
  busy = true;
  try {
    const png = await renderPng();
    if (!png) return;
    const path = await invoke<string | null>("shot_save", png);
    if (path) reset();
  } catch (err) {
    console.error("save failed", err);
    showError(`${s().shotSave}: ${String(err)}`);
  } finally {
    busy = false;
  }
}

function close() {
  void invoke("shot_close").catch(() => {});
  reset();
}

function reset() {
  active = false;
  sel = null;
  annotations = [];
  drag = null;
  textAt = null;
  textInput.classList.add("hidden");
  paletteEl.classList.add("hidden");
  sizesEl.classList.add("hidden");
  hintEl.classList.remove("error");
  toolsEl.classList.add("hidden");
  actionsEl.classList.add("hidden");
  sizeEl.classList.add("hidden");
  hintEl.classList.add("hidden");
  base = null;
  // Free the big backing store while hidden.
  canvas.width = 1;
  canvas.height = 1;
}

// ---------- start ----------

async function loadLanguage() {
  try {
    const st = await invoke<AppSettings>("get_settings");
    lang = st.language === "en" ? "en" : "ru";
  } catch {
    lang = "ru";
  }
  applyLabels();
}

async function begin(p: ShotStart) {
  await loadLanguage();
  const img = new Image();
  img.decoding = "async";
  // The capture comes from the pxshot:// protocol (another origin): load it via CORS so the
  // canvas stays exportable (toBlob would throw on a tainted canvas).
  img.crossOrigin = "anonymous";
  img.src = `http://pxshot.localhost/capture.bmp?n=${p.nonce}`;
  try {
    await img.decode();
  } catch {
    void invoke("shot_close").catch(() => {});
    return;
  }
  base = img;
  monitors = p.monitors;
  canvas.width = p.width;
  canvas.height = p.height;
  annotations = [];
  drag = null;
  textAt = null;
  pointer = { x: p.cursorX, y: p.cursorY };
  sel = p.mode === "full" ? { ...monitorAt(pointer) } : null;
  tool = null;
  active = true;
  syncToolbar();
  render();
  await invoke("shot_ready");
  window.focus();
  canvas.focus();
  requestRender();
}

void listen<ShotStart>("shot-start", (event) => {
  void begin(event.payload);
});

window.addEventListener("resize", () => {
  if (active) requestRender();
});

void (async () => {
  await loadLanguage();
  try {
    const pending = await invoke<ShotStart | null>("shot_get_start");
    if (pending) {
      await begin(pending);
    }
  } catch {
    // ignore
  }
})();
