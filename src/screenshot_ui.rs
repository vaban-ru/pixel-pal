//! Pure-Rust fullscreen screenshot selection & annotation editor —
//! 1-to-1 pixel-accurate & behavioral port of v1.8.2 (`screenshot.html` / `screenshot.css` / `screenshot.ts`).
//! Created lazily on demand and completely destroyed on close/copy/save (0 bytes idle RAM).

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassW, SetCursor,
    SetForegroundWindow, ShowWindow, CS_DBLCLKS, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL,
    IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, SW_HIDE, SW_SHOW, WM_CHAR, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::screenshot::{self, ScreenCapture};
use crate::win_monitor::MonitorRect;

const SHOT_CLASS_NAME: windows::core::PCWSTR = w!("PixelPalNativeShot");

// Remember last picked color & thickness level across screenshot sessions (matching localStorage)
static LAST_COLOR_RGB: AtomicU32 = AtomicU32::new(0xEF4444);
static LAST_SIZE_IDX: AtomicUsize = AtomicUsize::new(1);

// Exact PALETTE from v1.8.2 screenshot.ts
const PALETTE: &[[u8; 3]] = &[
    [239, 68, 68],   // #ef4444
    [249, 115, 22],  // #f97316
    [250, 204, 21],  // #facc15
    [34, 197, 94],   // #22c55e
    [6, 182, 212],   // #06b6d4
    [59, 130, 246],  // #3b82f6
    [168, 85, 247],  // #a855f7
    [236, 72, 153],  // #ec4899
    [255, 255, 255], // #ffffff
    [148, 163, 184], // #94a3b8
    [30, 41, 59],    // #1e293b
    [0, 0, 0],       // #000000
];

// Exact 5 thickness/size levels from v1.8.2 screenshot.ts (CSS px, scaled by dpi_scale)
const STROKE_WIDTHS: [f32; 5] = [2.0, 3.0, 5.0, 8.0, 12.0];
const TEXT_SIZES: [f32; 5] = [14.0, 18.0, 24.0, 32.0, 44.0];
const PIXEL_BLOCKS: [i32; 5] = [3, 5, 7, 10, 14];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotTool {
    None,
    Brush,
    Line,
    Arrow,
    Rect,
    Fill,
    Pixelate,
    Text,
}

#[derive(Clone, Debug)]
enum Annotation {
    Brush {
        pts: Vec<(f32, f32)>,
        color: [u8; 3],
        width: f32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: [u8; 3],
        width: f32,
        arrow: bool,
    },
    Rect {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: [u8; 3],
        width: f32,
        filled: bool,
    },
    Pixelate {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        block: i32,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        color: [u8; 3],
        size: f32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Selecting,
    MovingSel,
    Resizing(u8), // 0..7: nw, n, ne, e, se, s, sw, w
    Drawing,
    MovingText { index: usize, orig_x: i32, orig_y: i32, moved: bool },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UiAction {
    BarBg,
    Tool(ShotTool),
    TogglePalette,
    ToggleSizes,
    PickColor([u8; 3]),
    CustomColor,
    PickSize(usize),
    Undo,
    Copy,
    Save,
    Close,
}

struct UiHit {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    action: UiAction,
}

impl UiHit {
    fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

struct ActiveTextEdit {
    x: f32,
    y: f32,
    text: String,
    color: [u8; 3],
    size: f32,
}

struct ShotState {
    hwnd: HWND,
    main_hwnd: HWND,
    bus: EventBus,
    lang: Lang,
    capture: ScreenCapture,
    dpi_scale: f32,
    d2d: D2dContext,
    surface: LayeredSurface,

    sel: Option<[i32; 4]>, // [x0, y0, x1, y1] normalized
    drag_mode: DragMode,
    drag_start: (i32, i32),
    sel_origin: [i32; 4],
    pointer: (i32, i32),

    tool: ShotTool,
    color: [u8; 3],
    size_idx: usize,
    palette_open: bool,
    sizes_open: bool,

    annotations: Vec<Annotation>,
    active_annot: Option<Annotation>,
    typing_text: Option<ActiveTextEdit>,

    ui_hits: Vec<UiHit>,
    custom_colors: [COLORREF; 16],

    // Coalesced dirty-rect rendering (zero 25MB full-screen re-uploads during drag!)
    full_dirty: bool,
    dirty_rect: Option<[i32; 4]>,
    last_overlay_bounds: Option<[i32; 4]>,
}

thread_local! {
    static SHOT_STATE: RefCell<Option<Box<ShotState>>> = const { RefCell::new(None) };
    static SHOT_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

pub fn is_open() -> bool {
    SHOT_STATE.with(|s| s.borrow().is_some())
}

pub fn open_editor(
    main_hwnd: HWND,
    bus: EventBus,
    lang: Lang,
    capture: ScreenCapture,
    full_mode: bool,
) -> Result<(), String> {
    if is_open() {
        return Ok(());
    }

    let d2d = D2dContext::new()?;
    let mut surface = LayeredSurface::new(&d2d, capture.width, capture.height)?;
    surface.upload_static_bg(capture.width as u32, capture.height as u32, &capture.bgra);
    let init_ptr = (capture.cursor_x, capture.cursor_y);

    let initial_sel = if full_mode {
        let mon = monitor_at_pt(&capture, init_ptr.0, init_ptr.1);
        Some([mon.x, mon.y, mon.x + mon.w, mon.y + mon.h])
    } else {
        None
    };

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None)
            .map_err(|e| format!("GetModuleHandleW: {e}"))?
            .into();

        SHOT_CLASS_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSW {
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(shot_wnd_proc),
                    hInstance: hinst,
                    hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
                    lpszClassName: SHOT_CLASS_NAME,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            SHOT_CLASS_NAME,
            w!("Pixel Pal Screenshot"),
            WS_POPUP,
            capture.vx,
            capture.vy,
            capture.width,
            capture.height,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW shot failed: {e}"))?;

        let dpi = GetDpiForWindow(hwnd);
        let dpi_scale = if dpi > 0 { (dpi as f32 / 96.0).max(1.0) } else { 1.0 };

        let rgb = LAST_COLOR_RGB.load(Ordering::Relaxed);
        let init_color = [((rgb >> 16) & 0xFF) as u8, ((rgb >> 8) & 0xFF) as u8, (rgb & 0xFF) as u8];
        let init_size_idx = LAST_SIZE_IDX.load(Ordering::Relaxed).min(4);

        let mut st = Box::new(ShotState {
            hwnd,
            main_hwnd,
            bus,
            lang,
            capture,
            dpi_scale,
            d2d,
            surface,
            sel: initial_sel,
            drag_mode: DragMode::None,
            drag_start: (0, 0),
            sel_origin: [0; 4],
            pointer: init_ptr,
            tool: ShotTool::None,
            color: init_color,
            size_idx: init_size_idx,
            palette_open: false,
            sizes_open: false,
            annotations: Vec::new(),
            active_annot: None,
            typing_text: None,
            ui_hits: Vec::new(),
            custom_colors: [COLORREF(0x00FFFFFF); 16],
            full_dirty: true,
            dirty_rect: None,
            last_overlay_bounds: None,
        });
        st.redraw_pending();
        SHOT_STATE.with(|cell| {
            *cell.borrow_mut() = Some(st);
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }
    Ok(())
}

pub fn close_editor() {
    let hwnd_opt = SHOT_STATE.with(|cell| cell.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = hwnd_opt {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    SHOT_STATE.with(|cell| {
        *cell.borrow_mut() = None;
    });
}

fn monitor_at_pt(capture: &ScreenCapture, px: i32, py: i32) -> MonitorRect {
    capture
        .monitors
        .iter()
        .find(|m| px >= m.x && px <= m.x + m.w && py >= m.y && py <= m.y + m.h)
        .copied()
        .or_else(|| capture.monitors.first().copied())
        .unwrap_or(MonitorRect {
            x: 0,
            y: 0,
            w: capture.width,
            h: capture.height,
        })
}

fn shift_down() -> bool {
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

fn ctrl_down() -> bool {
    unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
}

/// Snaps line/arrow to 15° steps when Shift is held (matching screenshot.ts `snapAngle`).
fn snap_angle(x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32) {
    if !shift_down() {
        return (x1, y1);
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = dx.hypot(dy);
    let step = std::f32::consts::PI / 12.0; // 15 deg
    let ang = (dy.atan2(dx) / step).round() * step;
    ((x0 + ang.cos() * len).round(), (y0 + ang.sin() * len).round())
}

/// Makes rect a square when Shift is held (matching screenshot.ts `squareFrom`).
fn snap_square(x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32) {
    if !shift_down() {
        return (x1, y1);
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let side = dx.abs().max(dy.abs());
    let sx = if dx < 0.0 { -1.0 } else { 1.0 };
    let sy = if dy < 0.0 { -1.0 } else { 1.0 };
    (x0 + side * sx, y0 + side * sy)
}

fn place_box(left: f32, top: f32, w: f32, h: f32, mon: MonitorRect, pad: f32) -> (f32, f32) {
    let min_x = mon.x as f32 + pad;
    let max_x = (mon.x as f32 + mon.w as f32 - w - pad).max(min_x);
    let min_y = mon.y as f32 + pad;
    let max_y = (mon.y as f32 + mon.h as f32 - h - pad).max(min_y);
    (left.clamp(min_x, max_x).round(), top.clamp(min_y, max_y).round())
}

fn draw_annotation_on(
    d2d: &D2dContext,
    capture: &ScreenCapture,
    surf: &mut LayeredSurface,
    annot: &Annotation,
    ox: f32,
    oy: f32,
) {
    match annot {
        Annotation::Brush { pts, color, width } => {
            let c = ColorF::rgb(color[0], color[1], color[2]);
            surf.draw_polyline_round(d2d, pts, ox, oy, *width, c);
        }
        Annotation::Line {
            x0,
            y0,
            x1,
            y1,
            color,
            width,
            arrow,
        } => {
            let c = ColorF::rgb(color[0], color[1], color[2]);
            let ax0 = x0 - ox;
            let ay0 = y0 - oy;
            let ax1 = x1 - ox;
            let ay1 = y1 - oy;
            let ang = (ay1 - ay0).atan2(ax1 - ax0);
            let head_len = (*width * 4.0).max(12.0);
            let shorten = if *arrow { head_len * 0.6 } else { 0.0 };
            let sx1 = ax1 - ang.cos() * shorten;
            let sy1 = ay1 - ang.sin() * shorten;
            surf.draw_line_round(d2d, ax0, ay0, sx1, sy1, *width, c);
            if *arrow {
                let spread = std::f32::consts::PI / 7.0;
                let p1 = (ax1 - head_len * (ang - spread).cos(), ay1 - head_len * (ang - spread).sin());
                let p2 = (ax1 - head_len * (ang + spread).cos(), ay1 - head_len * (ang + spread).sin());
                surf.fill_triangle(d2d, (ax1, ay1), p1, p2, c);
            }
        }
        Annotation::Rect {
            x0,
            y0,
            x1,
            y1,
            color,
            width,
            filled,
        } => {
            let c = ColorF::rgb(color[0], color[1], color[2]);
            let rx = x0.min(*x1) - ox;
            let ry = y0.min(*y1) - oy;
            let rw = (x1 - x0).abs();
            let rh = (y1 - y0).abs();
            if *filled {
                surf.fill_rect(rx, ry, rw, rh, c);
            } else {
                surf.stroke_rect(rx, ry, rw, rh, *width, c);
            }
        }
        Annotation::Pixelate { x0, y0, x1, y1, block } => {
            let bx0 = (x0.min(*x1).round() as i32).clamp(0, capture.width);
            let by0 = (y0.min(*y1).round() as i32).clamp(0, capture.height);
            let bx1 = (x0.max(*x1).round() as i32).clamp(0, capture.width);
            let by1 = (y0.max(*y1).round() as i32).clamp(0, capture.height);
            let step = (*block).max(3);
            let mut y = by0;
            while y < by1 {
                let mut x = bx0;
                while x < bx1 {
                    let cw = step.min(bx1 - x);
                    let ch = step.min(by1 - y);
                    // Exact cell box-average (matches canvas downscale/upscale pixelation!)
                    let mut sr = 0u64;
                    let mut sg = 0u64;
                    let mut sb = 0u64;
                    let mut cnt = 0u64;
                    let stride_step = (step / 4).max(1);
                    let mut py = y;
                    while py < y + ch {
                        let row_base = py as usize * capture.width as usize;
                        let mut px = x;
                        while px < x + cw {
                            let idx = (row_base + px as usize) * 4;
                            sb += capture.bgra[idx] as u64;
                            sg += capture.bgra[idx + 1] as u64;
                            sr += capture.bgra[idx + 2] as u64;
                            cnt += 1;
                            px += stride_step;
                        }
                        py += stride_step;
                    }
                    let cnt = cnt.max(1);
                    let col = ColorF::rgb((sr / cnt) as u8, (sg / cnt) as u8, (sb / cnt) as u8);
                    surf.fill_rect(x as f32 - ox, y as f32 - oy, cw as f32, ch as f32, col);
                    x += step;
                }
                y += step;
            }
        }
        Annotation::Text { x, y, text, color, size } => {
            if let Ok(fmt) = d2d.make_text_format("Segoe UI", *size, true, false, TextAlign::Left, false, false) {
                let fg = ColorF::rgb(color[0], color[1], color[2]);
                let line_h = *size * 1.2;
                for (i, line) in text.split('\n').enumerate() {
                    if !line.is_empty() {
                        surf.draw_text(
                            line,
                            &fmt,
                            x - ox,
                            y - oy + (i as f32) * line_h,
                            4000.0,
                            line_h + 6.0,
                            fg,
                        );
                    }
                }
            }
        }
    }
}

/// Crisp vector toolbar icons reproducing exact 24x24 SVGs from v1.8.2 `screenshot.html`.
fn draw_shot_icon(
    d2d: &D2dContext,
    surf: &LayeredSurface,
    kind: &str,
    bx: f32,
    by: f32,
    bw: f32,
    bh: f32,
    icon_sz: f32,
    col: ColorF,
    size_idx: usize,
) {
    let s = icon_sz / 24.0;
    let ox = bx + (bw - icon_sz) * 0.5;
    let oy = by + (bh - icon_sz) * 0.5;
    let sw = (2.0 * s).max(1.5);
    let pt = |x: f32, y: f32| (ox + x * s, oy + y * s);

    match kind {
        "brush" => {
            // <path d="M8 15 19 4l1 1L9 16" /> + brush tip teardrop at bottom-left
            let (x0, y0) = pt(8.5, 15.5);
            let (x1, y1) = pt(19.5, 4.5);
            surf.draw_line_round(d2d, x0, y0, x1, y1, sw * 1.25, col);
            let (tx, ty) = pt(6.2, 17.8);
            surf.fill_circle(tx, ty, 2.2 * s, col);
            let (bx0, by0) = pt(3.5, 20.0);
            surf.draw_line_round(d2d, bx0, by0, tx, ty, sw, col);
        }
        "line" => {
            let (x0, y0) = pt(5.0, 19.0);
            let (x1, y1) = pt(19.0, 5.0);
            surf.draw_line_round(d2d, x0, y0, x1, y1, sw, col);
        }
        "arrow" => {
            let (x0, y0) = pt(5.0, 19.0);
            let (x1, y1) = pt(19.0, 5.0);
            let (h1x, h1y) = pt(10.0, 5.0);
            let (h2x, h2y) = pt(19.0, 14.0);
            surf.draw_line_round(d2d, x0, y0, x1, y1, sw, col);
            surf.draw_line_round(d2d, h1x, h1y, x1, y1, sw, col);
            surf.draw_line_round(d2d, x1, y1, h2x, h2y, sw, col);
        }
        "rect" => {
            let (rx, ry) = pt(4.0, 6.0);
            surf.stroke_rect(rx, ry, 16.0 * s, 12.0 * s, sw, col);
        }
        "fill" => {
            let (rx, ry) = pt(4.0, 6.0);
            surf.fill_rect(rx, ry, 16.0 * s, 12.0 * s, col);
        }
        "pixelate" => {
            let sqs = [
                (4.0, 4.0, 1.0f32),
                (14.0, 4.0, 0.55),
                (9.0, 9.0, 0.80),
                (4.0, 14.0, 0.40),
                (14.0, 14.0, 1.0),
            ];
            for (qx, qy, op) in sqs {
                let (rx, ry) = pt(qx, qy);
                let c = ColorF { a: col.a * op, ..col };
                surf.fill_rect(rx, ry, 5.0 * s, 5.0 * s, c);
            }
        }
        "text" => {
            // <path d="M5 6V4h14v2" /><path d="M12 4v16" /><path d="M9 20h6" />
            let (a0, a1) = (pt(5.0, 6.0), pt(5.0, 4.0));
            let (a2, a3) = (pt(19.0, 4.0), pt(19.0, 6.0));
            let (m0, m1) = (pt(12.0, 4.0), pt(12.0, 20.0));
            let (b0, b1) = (pt(9.0, 20.0), pt(15.0, 20.0));
            surf.draw_line_round(d2d, a0.0, a0.1, a1.0, a1.1, sw, col);
            surf.draw_line_round(d2d, a1.0, a1.1, a2.0, a2.1, sw, col);
            surf.draw_line_round(d2d, a2.0, a2.1, a3.0, a3.1, sw, col);
            surf.draw_line_round(d2d, m0.0, m0.1, m1.0, m1.1, sw, col);
            surf.draw_line_round(d2d, b0.0, b0.1, b1.0, b1.1, sw, col);
        }
        "size" => {
            let (x0, y0) = pt(5.0, 12.0);
            let (x1, y1) = pt(19.0, 12.0);
            let lw = (1.0 + (size_idx as f32) * 1.2) * s;
            surf.draw_line_round(d2d, x0, y0, x1, y1, lw.max(1.2), col);
        }
        "undo" => {
            // <path d="M9 14 4 9l5-5" /><path d="M4 9h10a6 6 0 0 1 0 12h-3" />
            let (p0, p1, p2) = (pt(9.0, 14.0), pt(4.0, 9.0), pt(9.0, 4.0));
            surf.draw_line_round(d2d, p0.0, p0.1, p1.0, p1.1, sw, col);
            surf.draw_line_round(d2d, p1.0, p1.1, p2.0, p2.1, sw, col);
            let pts = [
                pt(4.0, 9.0),
                pt(14.0, 9.0),
                pt(17.5, 10.0),
                pt(19.5, 12.5),
                pt(20.0, 15.0),
                pt(19.5, 17.5),
                pt(17.5, 20.0),
                pt(14.0, 21.0),
                pt(11.0, 21.0),
            ];
            surf.draw_polyline_round(d2d, &pts, 0.0, 0.0, sw, col);
        }
        "copy" => {
            // <rect x="8" y="8" width="12" height="12" /><path d="M16 8V4H4v12h4" />
            let (rx, ry) = pt(8.0, 8.0);
            surf.stroke_rect(rx, ry, 12.0 * s, 12.0 * s, sw, col);
            let back = [pt(16.0, 8.0), pt(16.0, 4.0), pt(4.0, 4.0), pt(4.0, 16.0), pt(8.0, 16.0)];
            surf.draw_polyline_round(d2d, &back, 0.0, 0.0, sw, col);
        }
        "save" => {
            // Floppy: <path d="M5 4h11l3 3v13H5z" /><path d="M8 4v5h7V4" /><rect x="8" y="13" width="8" height="5" />
            let outer = [
                pt(5.0, 4.0),
                pt(16.0, 4.0),
                pt(19.0, 7.0),
                pt(19.0, 20.0),
                pt(5.0, 20.0),
                pt(5.0, 4.0),
            ];
            surf.draw_polyline_round(d2d, &outer, 0.0, 0.0, sw, col);
            let top = [pt(8.0, 4.0), pt(8.0, 9.0), pt(15.0, 9.0), pt(15.0, 4.0)];
            surf.draw_polyline_round(d2d, &top, 0.0, 0.0, sw, col);
            let (rx, ry) = pt(8.0, 13.0);
            surf.stroke_rect(rx, ry, 8.0 * s, 5.0 * s, sw, col);
        }
        "close" => {
            let (a0, a1) = (pt(6.0, 6.0), pt(18.0, 18.0));
            let (b0, b1) = (pt(18.0, 6.0), pt(6.0, 18.0));
            surf.draw_line_round(d2d, a0.0, a0.1, a1.0, a1.1, sw, col);
            surf.draw_line_round(d2d, b0.0, b0.1, b1.0, b1.1, sw, col);
        }
        _ => {}
    }
}

impl ShotState {
    fn stroke_width(&self) -> f32 {
        STROKE_WIDTHS[self.size_idx] * self.dpi_scale
    }

    fn text_size(&self) -> f32 {
        TEXT_SIZES[self.size_idx] * self.dpi_scale
    }

    fn pixel_block(&self) -> i32 {
        (PIXEL_BLOCKS[self.size_idx] as f32 * self.dpi_scale).round() as i32
    }

    fn set_color(&mut self, c: [u8; 3], close_palette: bool) {
        self.color = c;
        let rgb = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        LAST_COLOR_RGB.store(rgb, Ordering::Relaxed);
        if let Some(ref mut te) = self.typing_text {
            te.color = c;
        }
        if close_palette {
            self.palette_open = false;
        }
    }

    fn set_size_idx(&mut self, idx: usize) {
        self.size_idx = idx.min(4);
        LAST_SIZE_IDX.store(self.size_idx, Ordering::Relaxed);
    }

    fn select_tool(&mut self, t: ShotTool) {
        self.commit_typing();
        self.tool = if self.tool == t { ShotTool::None } else { t };
    }

    fn commit_typing(&mut self) {
        if let Some(te) = self.typing_text.take() {
            let trimmed = te.text.trim_end();
            if !trimmed.is_empty() {
                self.annotations.push(Annotation::Text {
                    x: te.x,
                    y: te.y,
                    text: trimmed.to_string(),
                    color: te.color,
                    size: te.size,
                });
            }
        }
    }

    fn text_hit_at(&self, px: f32, py: f32) -> Option<usize> {
        let pad = 4.0 * self.dpi_scale;
        for i in (0..self.annotations.len()).rev() {
            if let Annotation::Text { x, y, text, size, .. } = &self.annotations[i] {
                let Ok(fmt) = self.d2d.make_text_format("Segoe UI", *size, true, false, TextAlign::Left, false, false) else {
                    continue;
                };
                let mut max_w = *size;
                let lines: Vec<&str> = text.split('\n').collect();
                for l in &lines {
                    let mw = self.d2d.measure_text(l, &fmt, 4000.0, *size * 2.0).0;
                    if mw > max_w {
                        max_w = mw;
                    }
                }
                let h = (lines.len() as f32) * (*size * 1.2);
                if px >= *x - pad && px <= *x + max_w + pad && py >= *y - pad && py <= *y + h + pad {
                    return Some(i);
                }
            }
        }
        None
    }

    fn handle_rects(&self) -> Option<[(f32, f32); 8]> {
        let [x0, y0, x1, y1] = self.sel?;
        let mx = (x0 + x1) as f32 * 0.5;
        let my = (y0 + y1) as f32 * 0.5;
        Some([
            (x0 as f32, y0 as f32), // 0 nw
            (mx, y0 as f32),        // 1 n
            (x1 as f32, y0 as f32), // 2 ne
            (x1 as f32, my),        // 3 e
            (x1 as f32, y1 as f32), // 4 se
            (mx, y1 as f32),        // 5 s
            (x0 as f32, y1 as f32), // 6 sw
            (x0 as f32, my),        // 7 w
        ])
    }

    fn hit_handle(&self, px: f32, py: f32) -> Option<u8> {
        let tol = 7.0 * self.dpi_scale;
        let handles = self.handle_rects()?;
        for (i, &(hx, hy)) in handles.iter().enumerate() {
            if (px - hx).abs() <= tol && (py - hy).abs() <= tol {
                return Some(i as u8);
            }
        }
        None
    }

    fn is_hovered(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let px = self.pointer.0 as f32;
        let py = self.pointer.1 as f32;
        px >= x && px <= x + w && py >= y && py <= y + h
    }

    fn clamp_sel(&self, r: [i32; 4]) -> [i32; 4] {
        let x0 = r[0].min(r[2]).clamp(0, self.capture.width - 1);
        let y0 = r[1].min(r[3]).clamp(0, self.capture.height - 1);
        let x1 = r[0].max(r[2]).clamp(x0 + 1, self.capture.width);
        let y1 = r[1].max(r[3]).clamp(y0 + 1, self.capture.height);
        [x0, y0, x1, y1]
    }

    fn union_rect(a: Option<[i32; 4]>, b: [i32; 4]) -> [i32; 4] {
        match a {
            Some([ax0, ay0, ax1, ay1]) => [ax0.min(b[0]), ay0.min(b[1]), ax1.max(b[2]), ay1.max(b[3])],
            None => b,
        }
    }

    fn clamp_dirty(&self, r: [i32; 4]) -> [i32; 4] {
        let x0 = r[0].clamp(0, self.capture.width);
        let y0 = r[1].clamp(0, self.capture.height);
        let x1 = r[2].clamp(x0, self.capture.width);
        let y1 = r[3].clamp(y0, self.capture.height);
        [x0, y0, x1, y1]
    }

    /// Estimates the bounding box of the current selection + handles + size badge + floating chrome.
    fn estimate_overlay_bounds(&self) -> Option<[i32; 4]> {
        let [x0, y0, x1, y1] = self.sel?;
        let d = self.dpi_scale;
        let sx0 = x0.min(x1);
        let sy0 = y0.min(y1);
        let sx1 = x0.max(x1);
        let sy1 = y0.max(y1);
        let pad = (16.0 * d).ceil() as i32;
        let top_pad = (34.0 * d).ceil() as i32;
        let mut bx0 = sx0 - pad;
        let mut by0 = sy0 - top_pad;
        let mut bx1 = sx1 + pad;
        let mut by1 = sy1 + pad;

        if self.drag_mode != DragMode::Selecting {
            let tools_margin = (60.0 * d).ceil() as i32;
            let tools_h = (420.0 * d).ceil() as i32;
            let act_margin = (60.0 * d).ceil() as i32;
            let pop_margin = if self.palette_open || self.sizes_open {
                (170.0 * d).ceil() as i32
            } else {
                0
            };
            bx0 -= tools_margin + pop_margin;
            bx1 += tools_margin + pop_margin;
            by0 -= act_margin;
            by1 = (sy1 + act_margin).max(sy0 + tools_h + pad);
        }
        Some(self.clamp_dirty([bx0, by0, bx1, by1]))
    }

    /// Schedules a coalesced WM_PAINT repaint covering `dirty` (never redraws synchronously in WM_MOUSEMOVE!).
    fn schedule_repaint(&mut self, full: bool) {
        if full || self.last_overlay_bounds.is_none() || self.sel.is_none() {
            self.full_dirty = true;
            self.dirty_rect = None;
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
            return;
        }
        let mut region = self.last_overlay_bounds;
        if let Some(cur) = self.estimate_overlay_bounds() {
            region = Some(Self::union_rect(region, cur));
        }
        if let Some(r) = region {
            let clamped = self.clamp_dirty(r);
            self.dirty_rect = Some(Self::union_rect(self.dirty_rect, clamped));
            let win_rc = RECT {
                left: clamped[0],
                top: clamped[1],
                right: clamped[2],
                bottom: clamped[3],
            };
            unsafe {
                let _ = InvalidateRect(self.hwnd, Some(&win_rc), false);
            }
        }
    }

    fn redraw_pending(&mut self) {
        if self.full_dirty {
            self.full_dirty = false;
            self.dirty_rect = None;
            self.redraw_region([0, 0, self.capture.width, self.capture.height]);
        } else if let Some(r) = self.dirty_rect.take() {
            let merged = match self.last_overlay_bounds {
                Some(prev) => Self::union_rect(Some(r), prev),
                None => r,
            };
            self.redraw_region(self.clamp_dirty(merged));
        }
    }

    fn redraw(&mut self) {
        self.full_dirty = false;
        self.dirty_rect = None;
        self.redraw_region([0, 0, self.capture.width, self.capture.height]);
    }

    fn redraw_region(&mut self, dirty: [i32; 4]) {
        let dx0 = dirty[0].clamp(0, self.capture.width);
        let dy0 = dirty[1].clamp(0, self.capture.height);
        let dx1 = dirty[2].clamp(dx0, self.capture.width);
        let dy1 = dirty[3].clamp(dy0, self.capture.height);
        let dw = dx1 - dx0;
        let dh = dy1 - dy0;
        if dw <= 0 || dh <= 0 {
            return;
        }

        self.ui_hits.clear();
        let d = self.dpi_scale;
        let w = self.capture.width as f32;
        let h = self.capture.height as f32;
        let full_screen = dx0 == 0 && dy0 == 0 && dx1 == self.capture.width && dy1 == self.capture.height;

        self.surface.begin_draw_no_clear();
        if !full_screen {
            self.surface.push_clip(dx0 as f32, dy0 as f32, dw as f32, dh as f32);
        }

        // 1. Frozen desktop background (cached static bitmap, 0 bytes uploaded per frame!)
        self.surface.draw_static_bg_rect(dx0 as f32, dy0 as f32, dw as f32, dh as f32);

        let dim = ColorF::rgba(0, 0, 0, 115); // rgba(0, 0, 0, 0.45)
        let mut cur_bounds: Option<[i32; 4]> = None;

        if let Some([x0, y0, x1, y1]) = self.sel {
            let sx0 = x0.min(x1) as f32;
            let sy0 = y0.min(y1) as f32;
            let sx1 = x0.max(x1) as f32;
            let sy1 = y0.max(y1) as f32;
            let sw = (sx1 - sx0).max(1.0);
            let sh = (sy1 - sy0).max(1.0);
            let hpad = (10.0 * d).ceil() as i32;
            cur_bounds = Some([
                sx0 as i32 - hpad,
                sy0 as i32 - hpad,
                sx1 as i32 + hpad,
                sy1 as i32 + hpad,
            ]);

            // 4 dim strips around selection
            self.surface.fill_rect(0.0, 0.0, w, sy0, dim);
            self.surface.fill_rect(0.0, sy1, w, h - sy1, dim);
            self.surface.fill_rect(0.0, sy0, sx0, sh, dim);
            self.surface.fill_rect(sx1, sy0, w - sx1, sh, dim);

            // Annotations strictly clipped inside selection rect (exact ctx.clip() in screenshot.ts!)
            if !self.annotations.is_empty() || self.active_annot.is_some() || self.typing_text.is_some() {
                self.surface.push_clip(sx0, sy0, sw, sh);
                let annots = self.annotations.clone();
                let active = self.active_annot.clone();
                for a in &annots {
                    draw_annotation_on(&self.d2d, &self.capture, &mut self.surface, a, 0.0, 0.0);
                }
                if let Some(ref a) = active {
                    draw_annotation_on(&self.d2d, &self.capture, &mut self.surface, a, 0.0, 0.0);
                }
                if let Some(ref te) = self.typing_text {
                    let preview = Annotation::Text {
                        x: te.x,
                        y: te.y,
                        text: format!("{}|", te.text),
                        color: te.color,
                        size: te.size,
                    };
                    draw_annotation_on(&self.d2d, &self.capture, &mut self.surface, &preview, 0.0, 0.0);
                    if let Ok(fmt) = self.d2d.make_text_format("Segoe UI", te.size, true, false, TextAlign::Left, false, false) {
                        let lines: Vec<&str> = te.text.split('\n').collect();
                        let mut mw = te.size * 2.0;
                        for l in &lines {
                            let tw = self.d2d.measure_text(l, &fmt, 4000.0, te.size * 2.0).0;
                            if tw + te.size > mw {
                                mw = tw + te.size;
                            }
                        }
                        let th = (lines.len() as f32) * te.size * 1.2 + 2.0 * d;
                        self.surface.draw_dashed_rect(
                            &self.d2d,
                            te.x - 1.0,
                            te.y - 1.0,
                            mw + 2.0,
                            th + 2.0,
                            1.0 * d,
                            4.0 * d,
                            3.0 * d,
                            ColorF::rgba(255, 255, 255, 178),
                        );
                    }
                }
                self.surface.pop_clip();
            }

            // Exact dashed #38bdf8 selection outline + 8 cyan #38bdf8 7x7 handles with #07101f stroke!
            self.surface.draw_dashed_rect(
                &self.d2d,
                sx0,
                sy0,
                sw,
                sh,
                (1.0 * d).max(1.0),
                6.0 * d,
                4.0 * d,
                ColorF::rgb(56, 189, 248),
            );
            let hs = (7.0 * d).round();
            if let Some(handles) = self.handle_rects() {
                for (hx, hy) in handles {
                    self.surface.fill_rect(
                        (hx - hs * 0.5).round(),
                        (hy - hs * 0.5).round(),
                        hs,
                        hs,
                        ColorF::rgb(56, 189, 248),
                    );
                    self.surface.stroke_rect(
                        (hx - hs * 0.5).round(),
                        (hy - hs * 0.5).round(),
                        hs,
                        hs,
                        (1.0 * d).max(1.0),
                        ColorF::rgb(7, 16, 31),
                    );
                }
            }

            let mon = monitor_at_pt(&self.capture, ((sx0 + sx1) * 0.5) as i32, ((sy0 + sy1) * 0.5) as i32);

            // Size badge (.shot-size: sharp 0px, rgba(15,23,42,0.92), 1px #334155, Consolas Bold 12px)
            let dim_label = format!("{} × {}", sw.round() as i32, sh.round() as i32);
            if let Ok(fmt) = self.d2d.make_text_format("Consolas", 12.0 * d, true, false, TextAlign::Center, true, false) {
                let tw = self.d2d.measure_text(&dim_label, &fmt, 200.0 * d, 24.0 * d).0;
                let bw = (tw + 14.0 * d).ceil();
                let bh = (20.0 * d).round();
                let raw_top = if sy0 - bh - 4.0 * d >= mon.y as f32 {
                    sy0 - bh - 4.0 * d
                } else {
                    sy0 + 4.0 * d
                };
                let (bx, by) = place_box(sx0, raw_top, bw, bh, mon, 4.0 * d);
                self.surface.fill_rect(bx, by, bw, bh, ColorF::rgba(15, 23, 42, 235));
                self.surface.stroke_rect(bx, by, bw, bh, (1.0 * d).max(1.0), ColorF::rgb(51, 65, 85));
                self.surface.draw_text(&dim_label, &fmt, bx, by, bw, bh, ColorF::rgb(241, 245, 249));
                cur_bounds = Some(Self::union_rect(
                    cur_bounds,
                    [bx as i32 - 2, by as i32 - 2, (bx + bw) as i32 + 2, (by + bh) as i32 + 2],
                ));
            }

            // Floating vertical Tools bar + horizontal Actions bar (when not actively dragging initial selection)
            if self.drag_mode != DragMode::Selecting {
                self.draw_chrome(sx0, sy0, sx1, sy1, mon);
                let sh_pad = (6.0 * d).ceil() as i32;
                for hit in &self.ui_hits {
                    if matches!(hit.action, UiAction::BarBg) {
                        cur_bounds = Some(Self::union_rect(
                            cur_bounds,
                            [
                                hit.x as i32 - sh_pad,
                                hit.y as i32 - sh_pad,
                                (hit.x + hit.w) as i32 + sh_pad,
                                (hit.y + hit.h) as i32 + sh_pad,
                            ],
                        ));
                    }
                }
            }
        } else {
            self.surface.fill_rect(0.0, 0.0, w, h, dim);
            let hint = i18n::tr(
                self.lang,
                "Выдели область · щелчок — весь монитор · Esc — выход",
                "Select an area · click for the whole monitor · Esc to exit",
            );
            let mon = monitor_at_pt(&self.capture, self.pointer.0, self.pointer.1);
            if let Ok(fmt) = self.d2d.make_text_format("Consolas", 13.0 * d, true, false, TextAlign::Center, true, false) {
                let tw = self.d2d.measure_text(hint, &fmt, mon.w as f32 - 40.0, 36.0 * d).0;
                let bw = (tw + 28.0 * d).ceil();
                let bh = (30.0 * d).round();
                let bx = (mon.x as f32 + (mon.w as f32 - bw) * 0.5).round();
                let by = (mon.y as f32 + 18.0 * d).round();
                let sh = (3.0 * d).round();
                let b2 = (2.0 * d).round();
                self.surface.fill_rect(bx + sh, by + sh, bw, bh, ColorF::rgba(0, 0, 0, 115));
                self.surface.fill_rect(bx, by, bw, bh, ColorF::rgb(15, 23, 42));
                self.surface.stroke_rect(bx, by, bw, bh, b2, ColorF::rgb(56, 189, 248));
                self.surface.draw_text(hint, &fmt, bx, by, bw, bh, ColorF::rgb(226, 232, 240));
            }
        }

        if !full_screen {
            self.surface.pop_clip();
        }
        self.last_overlay_bounds = cur_bounds.map(|b| self.clamp_dirty(b));
        let _ = self.surface.end_draw_to_dib_rect(dx0, dy0, dw, dh);
    }

    /// Draws the exact v1.8.2 floating chrome:
    /// 1) Vertical Tools bar (#shot-tools) right/left of selection
    /// 2) Horizontal Actions bar (#shot-actions) below/above selection
    /// 3) Optional floating Palette (#shot-palette) & Sizes (#shot-sizes) popups
    fn draw_chrome(&mut self, sx0: f32, sy0: f32, sx1: f32, sy1: f32, mon: MonitorRect) {
        let d = self.dpi_scale;
        let b2 = (2.0 * d).round();
        let sh = (3.0 * d).round();
        let bar_pad = (4.0 * d).round();
        let gap = (3.0 * d).round();
        let btn_sz = (32.0 * d).round();
        let icon_sz = (18.0 * d).round();

        let bar_bg = ColorF::rgb(15, 23, 42);        // #0f172a
        let bar_bdr = ColorF::rgb(51, 65, 85);       // #334155
        let bar_shadow = ColorF::rgba(0, 0, 0, 128); // rgba(0,0,0,0.5)
        let btn_bg = ColorF::rgb(26, 36, 56);        // #1a2438
        let btn_fg = ColorF::rgb(203, 213, 225);     // #cbd5e1
        let btn_fg_hov = ColorF::rgb(241, 245, 249); // #f1f5f9
        let btn_bdr_hov = ColorF::rgb(125, 211, 252);// #7dd3fc
        let act_bg = ColorF::rgb(56, 189, 248);      // #38bdf8
        let act_bdr = ColorF::rgb(186, 230, 253);    // #bae6fd
        let act_fg = ColorF::rgb(7, 16, 31);         // #07101f

        // ============================================================
        // 1. Vertical Tools Bar (#shot-tools)
        // ============================================================
        let sep_h = (2.0 * d).round();
        let sep_m = (2.0 * d).round();
        // 7 tool buttons + separator + 3 utility buttons (color, size, undo)
        let tools_w = bar_pad * 2.0 + btn_sz + b2 * 2.0;
        let tools_h = bar_pad * 2.0 + b2 * 2.0 + 10.0 * btn_sz + 9.0 * gap + sep_h + sep_m * 2.0 + gap;

        let raw_tools_x = if sx1 + 8.0 * d + tools_w <= mon.x as f32 + mon.w as f32 - 4.0 * d {
            sx1 + 8.0 * d
        } else if sx0 - tools_w - 8.0 * d >= mon.x as f32 + 4.0 * d {
            sx0 - tools_w - 8.0 * d
        } else {
            sx1 - tools_w - 8.0 * d
        };
        let (tx, ty) = place_box(raw_tools_x, sy0, tools_w, tools_h, mon, 4.0 * d);

        // Bar container
        self.surface.fill_rect(tx + sh, ty + sh, tools_w, tools_h, bar_shadow);
        self.surface.fill_rect(tx, ty, tools_w, tools_h, bar_bg);
        self.surface.stroke_rect(tx, ty, tools_w, tools_h, b2, bar_bdr);
        self.ui_hits.push(UiHit { x: tx, y: ty, w: tools_w, h: tools_h, action: UiAction::BarBg });

        let bx = tx + b2 + bar_pad;
        let mut cy = ty + b2 + bar_pad;

        let tool_defs = [
            ("brush", ShotTool::Brush),
            ("line", ShotTool::Line),
            ("arrow", ShotTool::Arrow),
            ("rect", ShotTool::Rect),
            ("fill", ShotTool::Fill),
            ("pixelate", ShotTool::Pixelate),
            ("text", ShotTool::Text),
        ];
        for (icon, t) in tool_defs {
            let active = self.tool == t;
            let hov = self.is_hovered(bx, cy, btn_sz, btn_sz);
            let bg = if active { act_bg } else { btn_bg };
            let fg = if active { act_fg } else if hov { btn_fg_hov } else { btn_fg };
            self.surface.fill_rect(bx, cy, btn_sz, btn_sz, bg);
            if active {
                self.surface.stroke_rect(bx, cy, btn_sz, btn_sz, b2, act_bdr);
            } else if hov {
                self.surface.stroke_rect(bx, cy, btn_sz, btn_sz, b2, btn_bdr_hov);
            }
            draw_shot_icon(&self.d2d, &self.surface, icon, bx, cy, btn_sz, btn_sz, icon_sz, fg, self.size_idx);
            self.ui_hits.push(UiHit { x: bx, y: cy, w: btn_sz, h: btn_sz, action: UiAction::Tool(t) });
            cy += btn_sz + gap;
        }

        // .shot-sep
        cy += sep_m;
        self.surface.fill_rect(bx + 3.0 * d, cy, btn_sz - 6.0 * d, sep_h, bar_bdr);
        cy += sep_h + sep_m + gap;

        // Color button (#shot-color)
        let color_btn_y = cy;
        let col_hov = self.is_hovered(bx, cy, btn_sz, btn_sz);
        self.surface.fill_rect(bx, cy, btn_sz, btn_sz, btn_bg);
        if self.palette_open || col_hov {
            self.surface.stroke_rect(bx, cy, btn_sz, btn_sz, b2, btn_bdr_hov);
        }
        let sw_sz = (16.0 * d).round();
        let sw_x = bx + ((btn_sz - sw_sz) * 0.5).floor();
        let sw_y = cy + ((btn_sz - sw_sz) * 0.5).floor();
        let b1 = (1.0 * d).max(1.0);
        self.surface.fill_rect(sw_x - b1, sw_y - b1, sw_sz + b1 * 2.0, sw_sz + b1 * 2.0, ColorF::rgb(0, 0, 0));
        self.surface.fill_rect(sw_x, sw_y, sw_sz, sw_sz, ColorF::rgb(self.color[0], self.color[1], self.color[2]));
        self.surface.stroke_rect(sw_x, sw_y, sw_sz, sw_sz, b2, ColorF::rgb(241, 245, 249));
        self.ui_hits.push(UiHit { x: bx, y: cy, w: btn_sz, h: btn_sz, action: UiAction::TogglePalette });
        cy += btn_sz + gap;

        // Size button (#shot-size-btn)
        let size_btn_y = cy;
        let sz_hov = self.is_hovered(bx, cy, btn_sz, btn_sz);
        self.surface.fill_rect(bx, cy, btn_sz, btn_sz, btn_bg);
        if self.sizes_open || sz_hov {
            self.surface.stroke_rect(bx, cy, btn_sz, btn_sz, b2, btn_bdr_hov);
        }
        draw_shot_icon(
            &self.d2d,
            &self.surface,
            "size",
            bx,
            cy,
            btn_sz,
            btn_sz,
            icon_sz,
            if sz_hov { btn_fg_hov } else { btn_fg },
            self.size_idx,
        );
        self.ui_hits.push(UiHit { x: bx, y: cy, w: btn_sz, h: btn_sz, action: UiAction::ToggleSizes });
        cy += btn_sz + gap;

        // Undo button (#shot-undo)
        let can_undo = !self.annotations.is_empty();
        let undo_hov = can_undo && self.is_hovered(bx, cy, btn_sz, btn_sz);
        self.surface.fill_rect(bx, cy, btn_sz, btn_sz, btn_bg);
        if undo_hov {
            self.surface.stroke_rect(bx, cy, btn_sz, btn_sz, b2, btn_bdr_hov);
        }
        let undo_fg = if !can_undo {
            ColorF { a: 0.45, ..btn_fg }
        } else if undo_hov {
            btn_fg_hov
        } else {
            btn_fg
        };
        draw_shot_icon(&self.d2d, &self.surface, "undo", bx, cy, btn_sz, btn_sz, icon_sz, undo_fg, self.size_idx);
        if can_undo {
            self.ui_hits.push(UiHit { x: bx, y: cy, w: btn_sz, h: btn_sz, action: UiAction::Undo });
        }

        // ============================================================
        // 2. Horizontal Actions Bar (#shot-actions)
        // ============================================================
        let Ok(fmt_lbl) = self.d2d.make_text_format("Consolas", 12.0 * d, true, false, TextAlign::Left, true, false) else {
            return;
        };
        let copy_lbl = i18n::tr(self.lang, "Копировать", "Copy");
        let save_lbl = i18n::tr(self.lang, "Сохранить", "Save");
        let copy_tw = self.d2d.measure_text(copy_lbl, &fmt_lbl, 200.0 * d, btn_sz).0;
        let save_tw = self.d2d.measure_text(save_lbl, &fmt_lbl, 200.0 * d, btn_sz).0;
        let pad_wide = (10.0 * d).round();
        let icon_gap = (6.0 * d).round();
        let copy_w = (pad_wide * 2.0 + icon_sz + icon_gap + copy_tw).ceil();
        let save_w = (pad_wide * 2.0 + icon_sz + icon_gap + save_tw).ceil();
        let close_w = btn_sz;

        let act_bar_w = b2 * 2.0 + bar_pad * 2.0 + copy_w + save_w + close_w + gap * 2.0;
        let act_bar_h = b2 * 2.0 + bar_pad * 2.0 + btn_sz;

        let raw_act_y = if sy1 + 8.0 * d + act_bar_h <= mon.y as f32 + mon.h as f32 - 4.0 * d {
            sy1 + 8.0 * d
        } else if sy0 - act_bar_h - 8.0 * d >= mon.y as f32 + 4.0 * d {
            sy0 - act_bar_h - 8.0 * d
        } else {
            sy1 - act_bar_h - 8.0 * d
        };
        let (ax, ay) = place_box(sx1 - act_bar_w, raw_act_y, act_bar_w, act_bar_h, mon, 4.0 * d);

        self.surface.fill_rect(ax + sh, ay + sh, act_bar_w, act_bar_h, bar_shadow);
        self.surface.fill_rect(ax, ay, act_bar_w, act_bar_h, bar_bg);
        self.surface.stroke_rect(ax, ay, act_bar_w, act_bar_h, b2, bar_bdr);
        self.ui_hits.push(UiHit { x: ax, y: ay, w: act_bar_w, h: act_bar_h, action: UiAction::BarBg });

        let mut x = ax + b2 + bar_pad;
        let aby = ay + b2 + bar_pad;

        // Copy button
        let cp_hov = self.is_hovered(x, aby, copy_w, btn_sz);
        let cp_fg = if cp_hov { btn_fg_hov } else { btn_fg };
        self.surface.fill_rect(x, aby, copy_w, btn_sz, btn_bg);
        if cp_hov {
            self.surface.stroke_rect(x, aby, copy_w, btn_sz, b2, btn_bdr_hov);
        }
        draw_shot_icon(&self.d2d, &self.surface, "copy", x + pad_wide, aby, icon_sz, btn_sz, icon_sz, cp_fg, 0);
        self.surface.draw_text(copy_lbl, &fmt_lbl, x + pad_wide + icon_sz + icon_gap, aby, copy_tw + 8.0, btn_sz, cp_fg);
        self.ui_hits.push(UiHit { x, y: aby, w: copy_w, h: btn_sz, action: UiAction::Copy });
        x += copy_w + gap;

        // Save button
        let sv_hov = self.is_hovered(x, aby, save_w, btn_sz);
        let sv_fg = if sv_hov { btn_fg_hov } else { btn_fg };
        self.surface.fill_rect(x, aby, save_w, btn_sz, btn_bg);
        if sv_hov {
            self.surface.stroke_rect(x, aby, save_w, btn_sz, b2, btn_bdr_hov);
        }
        draw_shot_icon(&self.d2d, &self.surface, "save", x + pad_wide, aby, icon_sz, btn_sz, icon_sz, sv_fg, 0);
        self.surface.draw_text(save_lbl, &fmt_lbl, x + pad_wide + icon_sz + icon_gap, aby, save_tw + 8.0, btn_sz, sv_fg);
        self.ui_hits.push(UiHit { x, y: aby, w: save_w, h: btn_sz, action: UiAction::Save });
        x += save_w + gap;

        // Close button
        let cl_hov = self.is_hovered(x, aby, close_w, btn_sz);
        let cl_fg = if cl_hov { btn_fg_hov } else { btn_fg };
        self.surface.fill_rect(x, aby, close_w, btn_sz, btn_bg);
        if cl_hov {
            self.surface.stroke_rect(x, aby, close_w, btn_sz, b2, btn_bdr_hov);
        }
        draw_shot_icon(&self.d2d, &self.surface, "close", x, aby, close_w, btn_sz, icon_sz, cl_fg, 0);
        self.ui_hits.push(UiHit { x, y: aby, w: close_w, h: btn_sz, action: UiAction::Close });

        // ============================================================
        // 3. Popups: Palette (#shot-palette) & Sizes (#shot-sizes)
        // ============================================================
        let tools_right = tx > (sx0 + sx1) * 0.5;

        if self.palette_open {
            let ppad = (6.0 * d).round();
            let sw_cell = (24.0 * d).round();
            let pgap = (4.0 * d).round();
            let cust_h = (22.0 * d).round();
            let pw = b2 * 2.0 + ppad * 2.0 + 4.0 * sw_cell + 3.0 * pgap;
            let ph = b2 * 2.0 + ppad * 2.0 + 3.0 * sw_cell + 3.0 * pgap + cust_h;
            let raw_px = if tools_right { tx + tools_w + 6.0 * d } else { tx - pw - 6.0 * d };
            let (px, py) = place_box(raw_px, color_btn_y, pw, ph, mon, 4.0 * d);

            self.surface.fill_rect(px + sh, py + sh, pw, ph, bar_shadow);
            self.surface.fill_rect(px, py, pw, ph, bar_bg);
            self.surface.stroke_rect(px, py, pw, ph, b2, bar_bdr);
            self.ui_hits.push(UiHit { x: px, y: py, w: pw, h: ph, action: UiAction::BarBg });

            let gx0 = px + b2 + ppad;
            let gy0 = py + b2 + ppad;
            for (idx, &c) in PALETTE.iter().enumerate() {
                let col_i = (idx % 4) as f32;
                let row_i = (idx / 4) as f32;
                let cx = gx0 + col_i * (sw_cell + pgap);
                let r_y = gy0 + row_i * (sw_cell + pgap);
                let active = self.color == c;
                let hov = self.is_hovered(cx, r_y, sw_cell, sw_cell);
                self.surface.fill_rect(cx, r_y, sw_cell, sw_cell, ColorF::rgb(c[0], c[1], c[2]));
                self.surface.stroke_rect(
                    cx,
                    r_y,
                    sw_cell,
                    sw_cell,
                    b2,
                    if active || hov { ColorF::rgb(241, 245, 249) } else { ColorF::rgb(30, 41, 59) },
                );
                self.ui_hits.push(UiHit { x: cx, y: r_y, w: sw_cell, h: sw_cell, action: UiAction::PickColor(c) });
            }

            // Custom color row (grid-column: span 4)
            let cust_y = gy0 + 3.0 * (sw_cell + pgap);
            let cust_w = 4.0 * sw_cell + 3.0 * pgap;
            let cust_hov = self.is_hovered(gx0, cust_y, cust_w, cust_h);
            let box_w = (28.0 * d).round();
            self.surface.fill_rect(gx0, cust_y, box_w, cust_h, ColorF::rgb(self.color[0], self.color[1], self.color[2]));
            self.surface.stroke_rect(
                gx0,
                cust_y,
                box_w,
                cust_h,
                b2,
                if cust_hov { btn_bdr_hov } else { bar_bdr },
            );
            let cust_lbl = i18n::tr(self.lang, "Свой", "Custom");
            self.surface.draw_text(
                cust_lbl,
                &fmt_lbl,
                gx0 + box_w + 6.0 * d,
                cust_y,
                cust_w - box_w - 6.0 * d,
                cust_h,
                if cust_hov { btn_fg_hov } else { btn_fg },
            );
            self.ui_hits.push(UiHit { x: gx0, y: cust_y, w: cust_w, h: cust_h, action: UiAction::CustomColor });
        }

        if self.sizes_open {
            let spad = (5.0 * d).round();
            let sgap = (3.0 * d).round();
            let row_h = (30.0 * d).round();
            let prev_w = (64.0 * d).round();
            let num_w = (34.0 * d).round();
            let row_w = (8.0 * d).round() * 2.0 + prev_w + (8.0 * d).round() + num_w;
            let sw_box = b2 * 2.0 + spad * 2.0 + row_w;
            let sh_box = b2 * 2.0 + spad * 2.0 + 5.0 * row_h + 4.0 * sgap;
            let raw_sx = if tools_right { tx + tools_w + 6.0 * d } else { tx - sw_box - 6.0 * d };
            let (px, py) = place_box(raw_sx, size_btn_y, sw_box, sh_box, mon, 4.0 * d);

            self.surface.fill_rect(px + sh, py + sh, sw_box, sh_box, bar_shadow);
            self.surface.fill_rect(px, py, sw_box, sh_box, bar_bg);
            self.surface.stroke_rect(px, py, sw_box, sh_box, b2, bar_bdr);
            self.ui_hits.push(UiHit { x: px, y: py, w: sw_box, h: sh_box, action: UiAction::BarBg });

            let Ok(fmt_num) = self.d2d.make_text_format("Consolas", 12.0 * d, true, false, TextAlign::Right, true, false) else {
                return;
            };
            let rx = px + b2 + spad;
            for i in 0..5 {
                let ry = py + b2 + spad + (i as f32) * (row_h + sgap);
                let active = self.size_idx == i;
                let hov = self.is_hovered(rx, ry, row_w, row_h);
                self.surface.fill_rect(
                    rx,
                    ry,
                    row_w,
                    row_h,
                    if active { ColorF::rgb(18, 50, 74) } else { btn_bg },
                );
                if active {
                    self.surface.stroke_rect(rx, ry, row_w, row_h, b2, act_bg);
                } else if hov {
                    self.surface.stroke_rect(rx, ry, row_w, row_h, b2, btn_bdr_hov);
                }

                let prev_x = rx + (8.0 * d).round();
                let prev_y = ry + ((row_h - 22.0 * d) * 0.5).floor();
                let prev_h = (22.0 * d).round();
                let cur_col = ColorF::rgb(self.color[0], self.color[1], self.color[2]);

                match self.tool {
                    ShotTool::Text => {
                        let fs = TEXT_SIZES[i].min(22.0) * d;
                        if let Ok(tfmt) = self.d2d.make_text_format("Segoe UI", fs, true, false, TextAlign::Left, true, false) {
                            self.surface.draw_text("Aa", &tfmt, prev_x, prev_y, prev_w, prev_h, cur_col);
                        }
                    }
                    ShotTool::Pixelate => {
                        let cell = (PIXEL_BLOCKS[i] as f32 * d).max(2.0);
                        self.surface.push_clip(prev_x, prev_y, prev_w, prev_h);
                        let mut yy = 0.0f32;
                        let mut yi = 0usize;
                        while yy < prev_h {
                            let mut xx = 0.0f32;
                            let mut xi = 0usize;
                            while xx < prev_w {
                                let c = if (xi + yi) % 2 == 1 {
                                    ColorF::rgb(100, 116, 139)
                                } else {
                                    ColorF::rgb(203, 213, 225)
                                };
                                self.surface.fill_rect(prev_x + xx, prev_y + yy, cell, cell, c);
                                xx += cell;
                                xi += 1;
                            }
                            yy += cell;
                            yi += 1;
                        }
                        self.surface.pop_clip();
                    }
                    _ => {
                        let lw = STROKE_WIDTHS[i].min(16.0) * d;
                        let ly = prev_y + prev_h * 0.5;
                        self.surface.draw_line_round(
                            &self.d2d,
                            prev_x + 6.0 * d,
                            ly,
                            prev_x + prev_w - 6.0 * d,
                            ly,
                            lw,
                            cur_col,
                        );
                    }
                }

                let num_lbl = match self.tool {
                    ShotTool::Text => format!("{}", TEXT_SIZES[i] as i32),
                    ShotTool::Pixelate => format!("{}", PIXEL_BLOCKS[i]),
                    _ => format!("{}", STROKE_WIDTHS[i] as i32),
                };
                self.surface.draw_text(
                    &num_lbl,
                    &fmt_num,
                    prev_x + prev_w + 8.0 * d,
                    ry,
                    num_w,
                    row_h,
                    if active { btn_fg_hov } else { btn_fg },
                );
                self.ui_hits.push(UiHit { x: rx, y: ry, w: row_w, h: row_h, action: UiAction::PickSize(i) });
            }
        }
    }

    fn export_selection_bgra(&mut self) -> Result<(Vec<u8>, u32, u32), String> {
        self.commit_typing();
        let [rx0, ry0, rx1, ry1] = self.sel.ok_or("no selection")?;
        let x0 = rx0.min(rx1).clamp(0, self.capture.width);
        let y0 = ry0.min(ry1).clamp(0, self.capture.height);
        let x1 = rx0.max(rx1).clamp(0, self.capture.width);
        let y1 = ry0.max(ry1).clamp(0, self.capture.height);
        let cw = (x1 - x0).max(1);
        let ch = (y1 - y0).max(1);

        let mut crop = vec![0u8; (cw as usize) * (ch as usize) * 4];
        for row in 0..ch {
            let src_off = ((y0 + row) as usize * self.capture.width as usize + x0 as usize) * 4;
            let dst_off = (row as usize * cw as usize) * 4;
            let len = (cw as usize) * 4;
            crop[dst_off..dst_off + len].copy_from_slice(&self.capture.bgra[src_off..src_off + len]);
        }

        let mut export_surf = LayeredSurface::new(&self.d2d, cw, ch)?;
        export_surf.begin_draw();
        export_surf.draw_pbgra_nearest(cw as u32, ch as u32, &crop, 0.0, 0.0, cw as f32, ch as f32, 1.0);
        let annots = self.annotations.clone();
        for a in &annots {
            draw_annotation_on(&self.d2d, &self.capture, &mut export_surf, a, x0 as f32, y0 as f32);
        }
        export_surf.end_draw_to_dib()?;
        Ok((export_surf.copy_bgra_bytes(), cw as u32, ch as u32))
    }

    fn do_copy(&mut self) {
        if let Ok((bgra, w, h)) = self.export_selection_bgra() {
            if screenshot::copy_bgra_to_clipboard(&bgra, w, h, Some(self.main_hwnd)).is_ok() {
                self.bus.send(AppEvent::ScreenshotDone { saved: false });
            }
        }
        close_editor();
    }

    fn do_save(&mut self) {
        if let Ok((bgra, w, h)) = self.export_selection_bgra() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            match screenshot::save_bgra_dialog(&bgra, w, h) {
                Ok(Some(_)) => {
                    self.bus.send(AppEvent::ScreenshotDone { saved: true });
                    close_editor();
                }
                _ => unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(self.hwnd);
                },
            }
        }
    }

    fn pick_custom_color(&mut self) {
        let cur = COLORREF(
            (self.color[0] as u32) | ((self.color[1] as u32) << 8) | ((self.color[2] as u32) << 16),
        );
        let mut cc = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: self.hwnd,
            rgbResult: cur,
            lpCustColors: self.custom_colors.as_mut_ptr(),
            Flags: CC_FULLOPEN | CC_RGBINIT,
            ..Default::default()
        };
        unsafe {
            if ChooseColorW(&mut cc).as_bool() {
                let v = cc.rgbResult.0;
                self.set_color([(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8], false);
            }
        }
    }

    fn desired_cursor(&self) -> windows::core::PCWSTR {
        let px = self.pointer.0 as f32;
        let py = self.pointer.1 as f32;
        if let Some(hit) = self.ui_hits.iter().rev().find(|h| h.contains(px, py)) {
            return if matches!(hit.action, UiAction::BarBg) {
                IDC_CROSS
            } else {
                IDC_HAND
            };
        }
        let Some([x0, y0, x1, y1]) = self.sel else {
            return IDC_CROSS;
        };
        if self.drag_mode == DragMode::Selecting {
            return IDC_CROSS;
        }
        if let Some(h) = self.hit_handle(px, py) {
            return match h {
                0 | 4 => IDC_SIZENWSE,
                2 | 6 => IDC_SIZENESW,
                1 | 5 => IDC_SIZENS,
                _ => IDC_SIZEWE,
            };
        }
        if px >= x0 as f32 && px <= x1 as f32 && py >= y0 as f32 && py <= y1 as f32 {
            if matches!(self.tool, ShotTool::None | ShotTool::Text) && self.text_hit_at(px, py).is_some() {
                return IDC_SIZEALL;
            }
            return match self.tool {
                ShotTool::None => IDC_SIZEALL,
                ShotTool::Text => IDC_IBEAM,
                _ => IDC_CROSS,
            };
        }
        IDC_CROSS
    }
}

fn loword_i16(l: isize) -> i32 {
    (l as u16) as i16 as i32
}

fn hiword_i16(l: isize) -> i32 {
    ((l >> 16) as u16) as i16 as i32
}

unsafe extern "system" fn shot_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETCURSOR => {
            let cur_id = SHOT_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|st| st.desired_cursor())
                    .unwrap_or(IDC_CROSS)
            });
            if let Ok(hcur) = LoadCursorW(None, cur_id) {
                SetCursor(hcur);
                return LRESULT(1);
            }
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    st.redraw_pending();
                    let rx = ps.rcPaint.left;
                    let ry = ps.rcPaint.top;
                    let rw = ps.rcPaint.right - ps.rcPaint.left;
                    let rh = ps.rcPaint.bottom - ps.rcPaint.top;
                    if rw > 0 && rh > 0 {
                        st.surface.blit_rect_to_dc(hdc, rx, ry, rw, rh);
                    } else {
                        st.surface.blit_to_dc(hdc);
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            let x = loword_i16(lparam.0);
            let y = hiword_i16(lparam.0);
            let should_copy = SHOT_STATE.with(|cell| {
                let guard = cell.borrow();
                let Some(st) = guard.as_ref() else { return false; };
                if st.tool != ShotTool::None {
                    return false;
                }
                if st.ui_hits.iter().any(|h| h.contains(x as f32, y as f32)) {
                    return false;
                }
                if let Some([x0, y0, x1, y1]) = st.sel {
                    return x >= x0 && x <= x1 && y >= y0 && y <= y1;
                }
                false
            });
            if should_copy {
                SHOT_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.do_copy();
                    }
                });
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let x = loword_i16(lparam.0);
            let y = hiword_i16(lparam.0);
            let mut do_copy = false;
            let mut do_save = false;
            let mut do_close = false;
            let mut do_custom_color = false;

            SHOT_STATE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(st) = guard.as_mut() else { return; };
                st.pointer = (x, y);

                // 1. Check chrome hit zones (topmost first)
                if let Some(hit) = st.ui_hits.iter().rev().find(|h| h.contains(x as f32, y as f32)) {
                    let act = hit.action;
                    match act {
                        UiAction::BarBg => return,
                        UiAction::Tool(t) => st.select_tool(t),
                        UiAction::TogglePalette => {
                            st.sizes_open = false;
                            st.palette_open = !st.palette_open;
                        }
                        UiAction::ToggleSizes => {
                            st.palette_open = false;
                            st.sizes_open = !st.sizes_open;
                        }
                        UiAction::PickColor(c) => st.set_color(c, true),
                        UiAction::CustomColor => do_custom_color = true,
                        UiAction::PickSize(i) => {
                            st.set_size_idx(i);
                            st.sizes_open = false;
                        }
                        UiAction::Undo => {
                            st.commit_typing();
                            st.annotations.pop();
                        }
                        UiAction::Copy => do_copy = true,
                        UiAction::Save => do_save = true,
                        UiAction::Close => do_close = true,
                    }
                    st.schedule_repaint(false);
                    return;
                }

                // Clicked outside chrome -> close open popups
                let had_popup = st.palette_open || st.sizes_open;
                st.palette_open = false;
                st.sizes_open = false;

                if st.typing_text.is_some() {
                    st.commit_typing();
                    if st.tool == ShotTool::Text {
                        st.schedule_repaint(false);
                        return;
                    }
                }

                // 2. Check existing selection handles / interior
                if let Some(sel) = st.sel {
                    if let Some(h) = st.hit_handle(x as f32, y as f32) {
                        st.drag_mode = DragMode::Resizing(h);
                        st.drag_start = (x, y);
                        st.sel_origin = sel;
                        let _ = SetCapture(hwnd);
                        if had_popup {
                            st.schedule_repaint(false);
                        }
                        return;
                    }
                    if x >= sel[0] && x <= sel[2] && y >= sel[1] && y <= sel[3] {
                        if matches!(st.tool, ShotTool::None | ShotTool::Text) {
                            if let Some(idx) = st.text_hit_at(x as f32, y as f32) {
                                if let Annotation::Text { x: tx, y: ty, .. } = st.annotations[idx] {
                                    st.drag_mode = DragMode::MovingText {
                                        index: idx,
                                        orig_x: tx.round() as i32,
                                        orig_y: ty.round() as i32,
                                        moved: false,
                                    };
                                    st.drag_start = (x, y);
                                    let _ = SetCapture(hwnd);
                                    if had_popup {
                                        st.schedule_repaint(false);
                                    }
                                    return;
                                }
                            }
                        }

                        if st.tool == ShotTool::Text {
                            st.typing_text = Some(ActiveTextEdit {
                                x: x as f32,
                                y: y as f32,
                                text: String::new(),
                                color: st.color,
                                size: st.text_size(),
                            });
                            st.schedule_repaint(false);
                            return;
                        }

                        if st.tool == ShotTool::None {
                            st.drag_mode = DragMode::MovingSel;
                            st.drag_start = (x, y);
                            st.sel_origin = sel;
                            let _ = SetCapture(hwnd);
                            if had_popup {
                                st.schedule_repaint(false);
                            }
                            return;
                        }

                        // Start drawing an annotation
                        let w = st.stroke_width();
                        let fx = x as f32;
                        let fy = y as f32;
                        st.active_annot = Some(match st.tool {
                            ShotTool::Brush => Annotation::Brush { pts: vec![(fx, fy)], color: st.color, width: w },
                            ShotTool::Line => Annotation::Line { x0: fx, y0: fy, x1: fx, y1: fy, color: st.color, width: w, arrow: false },
                            ShotTool::Arrow => Annotation::Line { x0: fx, y0: fy, x1: fx, y1: fy, color: st.color, width: w, arrow: true },
                            ShotTool::Rect => Annotation::Rect { x0: fx, y0: fy, x1: fx, y1: fy, color: st.color, width: w, filled: false },
                            ShotTool::Fill => Annotation::Rect { x0: fx, y0: fy, x1: fx, y1: fy, color: st.color, width: w, filled: true },
                            ShotTool::Pixelate => Annotation::Pixelate { x0: fx, y0: fy, x1: fx, y1: fy, block: st.pixel_block() },
                            ShotTool::None | ShotTool::Text => unreachable!(),
                        });
                        st.drag_mode = DragMode::Drawing;
                        st.drag_start = (x, y);
                        let _ = SetCapture(hwnd);
                        st.schedule_repaint(false);
                        return;
                    }
                }

                // 3. Start new selection
                let had_sel = st.sel.is_some();
                st.drag_mode = DragMode::Selecting;
                st.drag_start = (x, y);
                st.sel = Some([x, y, x, y]);
                let _ = SetCapture(hwnd);
                st.schedule_repaint(!had_sel);
            });

            if do_close {
                close_editor();
            } else if do_copy {
                SHOT_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.do_copy();
                    }
                });
            } else if do_save {
                SHOT_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.do_save();
                    }
                });
            } else if do_custom_color {
                SHOT_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.pick_custom_color();
                        st.redraw();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = loword_i16(lparam.0);
            let y = hiword_i16(lparam.0);
            SHOT_STATE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(st) = guard.as_mut() else { return; };
                let prev_ptr = st.pointer;
                st.pointer = (x, y);

                match st.drag_mode {
                    DragMode::None => {
                        if st.sel.is_none() {
                            let prev_m = monitor_at_pt(&st.capture, prev_ptr.0, prev_ptr.1);
                            let cur_m = monitor_at_pt(&st.capture, x, y);
                            if prev_m.x != cur_m.x || prev_m.y != cur_m.y {
                                st.schedule_repaint(true);
                            }
                            return;
                        }
                        let prev_hit = st.ui_hits.iter().rev().find(|h| h.contains(prev_ptr.0 as f32, prev_ptr.1 as f32)).map(|h| h.action);
                        let cur_hit = st.ui_hits.iter().rev().find(|h| h.contains(x as f32, y as f32)).map(|h| h.action);
                        if prev_hit != cur_hit {
                            st.schedule_repaint(false);
                        }
                        return;
                    }
                    DragMode::Selecting => {
                        let sx = st.drag_start.0;
                        let sy = st.drag_start.1;
                        st.sel = Some([sx.min(x), sy.min(y), sx.max(x), sy.max(y)]);
                    }
                    DragMode::MovingSel => {
                        let dx = x - st.drag_start.0;
                        let dy = y - st.drag_start.1;
                        let [ox0, oy0, ox1, oy1] = st.sel_origin;
                        let w = ox1 - ox0;
                        let h = oy1 - oy0;
                        let nx0 = (ox0 + dx).clamp(0, (st.capture.width - w).max(0));
                        let ny0 = (oy0 + dy).clamp(0, (st.capture.height - h).max(0));
                        st.sel = Some([nx0, ny0, nx0 + w, ny0 + h]);
                    }
                    DragMode::Resizing(handle) => {
                        let [mut x0, mut y0, mut x1, mut y1] = st.sel_origin;
                        match handle {
                            0 => { x0 = x; y0 = y; }
                            1 => { y0 = y; }
                            2 => { x1 = x; y0 = y; }
                            3 => { x1 = x; }
                            4 => { x1 = x; y1 = y; }
                            5 => { y1 = y; }
                            6 => { x0 = x; y1 = y; }
                            _ => { x0 = x; }
                        }
                        st.sel = Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]);
                    }
                    DragMode::MovingText { index, orig_x, orig_y, moved } => {
                        let dx = x - st.drag_start.0;
                        let dy = y - st.drag_start.1;
                        let now_moved = moved || ((dx as f32).hypot(dy as f32) > 2.0 * st.dpi_scale);
                        st.drag_mode = DragMode::MovingText { index, orig_x, orig_y, moved: now_moved };
                        if let Some(Annotation::Text { x: tx, y: ty, .. }) = st.annotations.get_mut(index) {
                            *tx = (orig_x + dx) as f32;
                            *ty = (orig_y + dy) as f32;
                        }
                    }
                    DragMode::Drawing => {
                        let fx = x as f32;
                        let fy = y as f32;
                        if let Some(ref mut a) = st.active_annot {
                            match a {
                                Annotation::Brush { pts, .. } => pts.push((fx, fy)),
                                Annotation::Line { x0, y0, x1, y1, .. } => {
                                    let (sx, sy) = snap_angle(*x0, *y0, fx, fy);
                                    *x1 = sx;
                                    *y1 = sy;
                                }
                                Annotation::Rect { x0, y0, x1, y1, filled, .. } => {
                                    let (sx, sy) = if *filled { (fx, fy) } else { snap_square(*x0, *y0, fx, fy) };
                                    *x1 = sx;
                                    *y1 = sy;
                                }
                                Annotation::Pixelate { x1, y1, .. } => {
                                    *x1 = fx;
                                    *y1 = fy;
                                }
                                Annotation::Text { .. } => {}
                            }
                        }
                    }
                }
                st.schedule_repaint(false);
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let x = loword_i16(lparam.0);
            let y = hiword_i16(lparam.0);
            let _ = ReleaseCapture();
            SHOT_STATE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(st) = guard.as_mut() else { return; };
                let prev = st.drag_mode;
                st.drag_mode = DragMode::None;

                match prev {
                    DragMode::Selecting => {
                        let small = st
                            .sel
                            .map(|[x0, y0, x1, y1]| (x1 - x0).abs() < 4 || (y1 - y0).abs() < 4)
                            .unwrap_or(true);
                        if small {
                            // Single click without dragging -> select entire monitor under pointer!
                            let mon = monitor_at_pt(&st.capture, x, y);
                            st.sel = Some([mon.x, mon.y, mon.x + mon.w, mon.y + mon.h]);
                        }
                        if let Some(s) = st.sel {
                            st.sel = Some(st.clamp_sel(s));
                        }
                    }
                    DragMode::Resizing(_) => {
                        if let Some(s) = st.sel {
                            if (s[2] - s[0]).abs() < 4 || (s[3] - s[1]).abs() < 4 {
                                st.sel = Some(st.sel_origin);
                            } else {
                                st.sel = Some(st.clamp_sel(s));
                            }
                        }
                    }
                    DragMode::MovingText { index, moved, .. } => {
                        // Click (no drag) on text in Text mode -> reopen for editing!
                        if !moved && st.tool == ShotTool::Text && index < st.annotations.len() {
                            if let Annotation::Text { x: tx, y: ty, text, color, size } = st.annotations.remove(index) {
                                st.typing_text = Some(ActiveTextEdit { x: tx, y: ty, text, color, size });
                            }
                        }
                    }
                    DragMode::Drawing => {
                        if let Some(a) = st.active_annot.take() {
                            let tiny = match &a {
                                Annotation::Line { x0, y0, x1, y1, .. }
                                | Annotation::Rect { x0, y0, x1, y1, .. }
                                | Annotation::Pixelate { x0, y0, x1, y1, .. } => (*x1 - *x0).hypot(*y1 - *y0) < 3.0,
                                _ => false,
                            };
                            if !tiny {
                                st.annotations.push(a);
                            }
                        }
                    }
                    _ => {}
                }
                st.schedule_repaint(false);
            });
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            close_editor();
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if st.sel.is_none() {
                        return;
                    }
                    if delta > 0 {
                        st.set_size_idx(st.size_idx + 1);
                    } else if st.size_idx > 0 {
                        st.set_size_idx(st.size_idx - 1);
                    }
                    st.redraw();
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            return LRESULT(0);
        }
        WM_CHAR => {
            let ch = wparam.0 as u32;
            SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if let Some(ref mut te) = st.typing_text {
                        if ch == 8 {
                            te.text.pop();
                        } else if ch >= 32 && ch != 127 {
                            if let Some(c) = char::from_u32(ch) {
                                te.text.push(c);
                            }
                        }
                        st.redraw();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            let ctrl = ctrl_down();
            let shift = shift_down();

            // Active text input consumes Escape / Enter / Shift+Enter
            let handled_text = SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if st.typing_text.is_some() {
                        if vk == 0x1B {
                            st.typing_text = None;
                            st.redraw();
                            let _ = InvalidateRect(hwnd, None, false);
                            return true;
                        }
                        if vk == 0x0D {
                            if shift {
                                if let Some(ref mut te) = st.typing_text {
                                    te.text.push('\n');
                                }
                            } else {
                                st.commit_typing();
                            }
                            st.redraw();
                            let _ = InvalidateRect(hwnd, None, false);
                            return true;
                        }
                        return true;
                    }
                }
                false
            });
            if handled_text {
                return LRESULT(0);
            }

            if vk == 0x1B {
                close_editor();
                return LRESULT(0);
            }
            if vk == 0x0D {
                // Enter: copy if sel exists, else select whole monitor under pointer
                let has_sel = SHOT_STATE.with(|c| c.borrow().as_ref().and_then(|s| s.sel).is_some());
                if has_sel {
                    SHOT_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            st.do_copy();
                        }
                    });
                } else {
                    SHOT_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            let mon = monitor_at_pt(&st.capture, st.pointer.0, st.pointer.1);
                            st.sel = Some([mon.x, mon.y, mon.x + mon.w, mon.y + mon.h]);
                            st.redraw();
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    });
                }
                return LRESULT(0);
            }
            if ctrl && vk == b'C' as u32 {
                SHOT_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        if st.sel.is_some() {
                            st.do_copy();
                        }
                    }
                });
                return LRESULT(0);
            }
            if ctrl && vk == b'S' as u32 {
                SHOT_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        if st.sel.is_some() {
                            st.do_save();
                        }
                    }
                });
                return LRESULT(0);
            }
            if ctrl && vk == b'Z' as u32 {
                SHOT_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.annotations.pop();
                        st.redraw();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
                return LRESULT(0);
            }
            if !ctrl {
                // Exact v1.8.2 tool keys: B=brush, L=line, A=arrow, F=rect, R=fill, P=pixelate, T=text
                let mapped = match vk {
                    0x42 => Some(ShotTool::Brush),    // B
                    0x4C => Some(ShotTool::Line),     // L
                    0x41 => Some(ShotTool::Arrow),    // A
                    0x46 => Some(ShotTool::Rect),     // F
                    0x52 => Some(ShotTool::Fill),     // R
                    0x50 => Some(ShotTool::Pixelate), // P
                    0x54 => Some(ShotTool::Text),     // T
                    _ => None,
                };
                if let Some(t) = mapped {
                    SHOT_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            if st.sel.is_some() {
                                st.select_tool(t);
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    });
                }
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            SHOT_STATE.with(|cell| {
                *cell.borrow_mut() = None;
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn renders_v182_screenshot_editor_chrome() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let w = 1100i32;
        let h = 680i32;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                bgra[idx] = (46 + (x * 20 / w)) as u8;     // B
                bgra[idx + 1] = (38 + (y * 22 / h)) as u8; // G
                bgra[idx + 2] = (30 + (x * 16 / w)) as u8; // R
                bgra[idx + 3] = 255;
            }
        }
        let capture = ScreenCapture {
            vx: 0,
            vy: 0,
            width: w,
            height: h,
            bgra,
            monitors: vec![MonitorRect { x: 0, y: 0, w, h }],
            cursor_x: 500,
            cursor_y: 340,
        };
        let d2d = D2dContext::new().expect("d2d");
        let mut surface = LayeredSurface::new(&d2d, w, h).expect("surf");
        surface.upload_static_bg(w as u32, h as u32, &capture.bgra);
        let (bus, _rx) = EventBus::new();
        let mut st = ShotState {
            hwnd: HWND::default(),
            main_hwnd: HWND::default(),
            bus,
            lang: Lang::Ru,
            capture,
            dpi_scale: 1.0,
            d2d,
            surface,
            sel: Some([180, 120, 740, 520]),
            drag_mode: DragMode::None,
            drag_start: (0, 0),
            sel_origin: [0; 4],
            pointer: (766, 200),
            tool: ShotTool::Arrow,
            color: [239, 68, 68],
            size_idx: 2,
            palette_open: true,
            sizes_open: false,
            annotations: vec![
                Annotation::Line {
                    x0: 260.0,
                    y0: 410.0,
                    x1: 520.0,
                    y1: 240.0,
                    color: [239, 68, 68],
                    width: 5.0,
                    arrow: true,
                },
                Annotation::Rect {
                    x0: 530.0,
                    y0: 190.0,
                    x1: 690.0,
                    y1: 290.0,
                    color: [250, 204, 21],
                    width: 3.0,
                    filled: false,
                },
            ],
            active_annot: None,
            typing_text: None,
            ui_hits: Vec::new(),
            custom_colors: [COLORREF(0x00FFFFFF); 16],
            full_dirty: true,
            dirty_rect: None,
            last_overlay_bounds: None,
        };
        st.redraw();
        assert!(!st.ui_hits.is_empty(), "toolbar hits must be populated");

        // Benchmark 60 dirty-rect selection drag frames
        st.drag_mode = DragMode::Selecting;
        st.palette_open = false;
        let t0 = std::time::Instant::now();
        for i in 0..60 {
            let prev = st.last_overlay_bounds;
            st.sel = Some([180 + i * 2, 120 + i, 580 + i * 3, 420 + i * 2]);
            let cur = st.estimate_overlay_bounds().unwrap();
            let dirty = ShotState::union_rect(prev, cur);
            st.redraw_region(st.clamp_dirty(dirty));
        }
        let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / 60.0;
        println!("Dirty-rect drag avg frame time: {avg_ms:.2} ms");
        assert!(avg_ms < 25.0, "drag frame too slow: {avg_ms:.2} ms");

        // Restore demo state for optional PNG dump
        st.drag_mode = DragMode::None;
        st.sel = Some([180, 120, 740, 520]);
        st.palette_open = true;
        st.redraw();

        if let Ok(out_dir) = std::env::var("SHOT_VISUAL_DUMP") {
            let dump = |st: &ShotState, name: &str| {
                let bgra = st.surface.copy_bgra_bytes();
                let mut rgba = vec![0u8; bgra.len()];
                for (s, d) in bgra.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
                let path = std::path::Path::new(&out_dir).join(name);
                let file = std::fs::File::create(path).unwrap();
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(&rgba).unwrap();
            };
            dump(&st, "verify_shot_palette.png");
            st.palette_open = false;
            st.sizes_open = true;
            st.redraw();
            dump(&st, "verify_shot_sizes.png");
        }
    }
}
