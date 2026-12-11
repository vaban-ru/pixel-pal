//! Pure-Rust fullscreen Lightshot-style screenshot selection & annotation editor.
//! Created lazily on demand and completely destroyed on close/copy/save (0 bytes idle RAM).

use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassW,
    SetForegroundWindow, ShowWindow, CS_DBLCLKS, IDC_CROSS, SW_HIDE, SW_SHOW, WM_CHAR,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::d2d::{ColorF, D2dContext, LayeredSurface, TextAlign};
use crate::events::{AppEvent, EventBus};
use crate::i18n::{self, Lang};
use crate::screenshot::{self, ScreenCapture};

const SHOT_CLASS_NAME: windows::core::PCWSTR = w!("PixelPalNativeShot");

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
    Resizing(u8), // 0..7 handles: TL, T, TR, R, BR, B, BL, L
    Drawing,
}

const PRESET_COLORS: &[[u8; 3]] = &[
    [239, 68, 68],   // red
    [249, 115, 22],  // orange
    [250, 204, 21],  // yellow
    [34, 197, 94],   // green
    [6, 182, 212],   // cyan
    [59, 130, 246],  // blue
    [139, 92, 246],  // violet
    [236, 72, 153],  // pink
    [255, 255, 255], // white
    [148, 163, 184], // gray
    [30, 41, 59],    // slate
    [0, 0, 0],       // black
];

const THICKNESSES: &[f32] = &[2.0, 4.0, 7.0, 11.0, 17.0];

struct ToolbarBtn {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    action: ToolbarAction,
}

#[derive(Clone, Copy)]
enum ToolbarAction {
    Tool(ShotTool),
    Color([u8; 3]),
    CustomColor,
    CycleSize,
    Undo,
    Copy,
    Save,
    Close,
}

struct ShotState {
    hwnd: HWND,
    main_hwnd: HWND,
    bus: EventBus,
    lang: Lang,
    capture: ScreenCapture,
    d2d: D2dContext,
    surface: LayeredSurface,
    sel: Option<[i32; 4]>, // [x0, y0, x1, y1] normalized
    has_sel: bool,
    drag_mode: DragMode,
    drag_start: (i32, i32),
    sel_origin: [i32; 4],
    tool: ShotTool,
    color: [u8; 3],
    size_idx: usize,
    annotations: Vec<Annotation>,
    active_annot: Option<Annotation>,
    typing_text: Option<(f32, f32, String)>,
    toolbar_btns: Vec<ToolbarBtn>,
    custom_colors: [COLORREF; 16],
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
    let surface = LayeredSurface::new(&d2d, capture.width, capture.height)?;

    let initial_sel = if full_mode {
        let mon = capture
            .monitors
            .iter()
            .find(|m| {
                capture.cursor_x >= m.x
                    && capture.cursor_x < m.x + m.w
                    && capture.cursor_y >= m.y
                    && capture.cursor_y < m.y + m.h
            })
            .copied()
            .unwrap_or(crate::win_monitor::MonitorRect {
                x: 0,
                y: 0,
                w: capture.width,
                h: capture.height,
            });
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

        let mut st = Box::new(ShotState {
            hwnd,
            main_hwnd,
            bus,
            lang,
            capture,
            d2d,
            surface,
            sel: initial_sel,
            has_sel: initial_sel.is_some(),
            drag_mode: DragMode::None,
            drag_start: (0, 0),
            sel_origin: [0; 4],
            tool: if full_mode { ShotTool::Brush } else { ShotTool::None },
            color: PRESET_COLORS[0],
            size_idx: 1,
            annotations: Vec::new(),
            active_annot: None,
            typing_text: None,
            toolbar_btns: Vec::new(),
            custom_colors: [COLORREF(0x00FFFFFF); 16],
        });
        st.redraw();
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

fn shift_down() -> bool {
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

fn ctrl_down() -> bool {
    unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 }
}

fn snap_line(x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32) {
    if !shift_down() {
        return (x1, y1);
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = dx.hypot(dy);
    let ang = dy.atan2(dx);
    let step = std::f32::consts::FRAC_PI_4;
    let snapped = (ang / step).round() * step;
    (x0 + snapped.cos() * len, y0 + snapped.sin() * len)
}

fn snap_rect(x0: f32, y0: f32, x1: f32, y1: f32) -> (f32, f32) {
    if !shift_down() {
        return (x1, y1);
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let side = dx.abs().max(dy.abs());
    (x0 + side * dx.signum(), y0 + side * dy.signum())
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
            for pair in pts.windows(2) {
                surf.draw_line(pair[0].0 - ox, pair[0].1 - oy, pair[1].0 - ox, pair[1].1 - oy, *width, c);
            }
        }
        Annotation::Line { x0, y0, x1, y1, color, width, arrow } => {
            let c = ColorF::rgb(color[0], color[1], color[2]);
            let ax0 = x0 - ox;
            let ay0 = y0 - oy;
            let ax1 = x1 - ox;
            let ay1 = y1 - oy;
            surf.draw_line(ax0, ay0, ax1, ay1, *width, c);
            if *arrow {
                let ang = (ay1 - ay0).atan2(ax1 - ax0);
                let head = (*width * 3.4).max(12.0);
                let spread = 0.45f32;
                let lx = ax1 - (ang - spread).cos() * head;
                let ly = ay1 - (ang - spread).sin() * head;
                let rx = ax1 - (ang + spread).cos() * head;
                let ry = ay1 - (ang + spread).sin() * head;
                surf.draw_line(ax1, ay1, lx, ly, *width, c);
                surf.draw_line(ax1, ay1, rx, ry, *width, c);
            }
        }
        Annotation::Rect { x0, y0, x1, y1, color, width, filled } => {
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
            let step = (*block).max(6);
            let mut y = by0;
            while y < by1 {
                let mut x = bx0;
                while x < bx1 {
                    let cw = step.min(bx1 - x);
                    let ch = step.min(by1 - y);
                    let sx = (x + cw / 2).min(capture.width - 1) as usize;
                    let sy = (y + ch / 2).min(capture.height - 1) as usize;
                    let idx = (sy * capture.width as usize + sx) * 4;
                    let b = capture.bgra[idx];
                    let g = capture.bgra[idx + 1];
                    let r = capture.bgra[idx + 2];
                    surf.fill_rect(
                        x as f32 - ox,
                        y as f32 - oy,
                        cw as f32,
                        ch as f32,
                        ColorF::rgb(r, g, b),
                    );
                    x += step;
                }
                y += step;
            }
        }
        Annotation::Text { x, y, text, color, size } => {
            if let Ok(fmt) = d2d.make_text_format("Segoe UI", *size, true, false, TextAlign::Left, false, false) {
                let shadow = ColorF::rgba(0, 0, 0, 190);
                let fg = ColorF::rgb(color[0], color[1], color[2]);
                surf.draw_text(text, &fmt, x - ox + 1.5, y - oy + 1.5, 2000.0, 200.0, shadow);
                surf.draw_text(text, &fmt, x - ox, y - oy, 2000.0, 200.0, fg);
            }
        }
    }
}

impl ShotState {
    fn commit_typing(&mut self) {
        if let Some((x, y, text)) = self.typing_text.take() {
            if !text.trim().is_empty() {
                let sz = 14.0 + (self.size_idx as f32) * 5.0;
                self.annotations.push(Annotation::Text {
                    x,
                    y,
                    text,
                    color: self.color,
                    size: sz,
                });
            }
        }
    }

    fn handle_rects(&self) -> Option<[(f32, f32); 8]> {
        let [x0, y0, x1, y1] = self.sel?;
        let mx = (x0 + x1) as f32 * 0.5;
        let my = (y0 + y1) as f32 * 0.5;
        Some([
            (x0 as f32, y0 as f32),
            (mx, y0 as f32),
            (x1 as f32, y0 as f32),
            (x1 as f32, my),
            (x1 as f32, y1 as f32),
            (mx, y1 as f32),
            (x0 as f32, y1 as f32),
            (x0 as f32, my),
        ])
    }

    fn hit_handle(&self, px: f32, py: f32) -> Option<u8> {
        let handles = self.handle_rects()?;
        for (i, &(hx, hy)) in handles.iter().enumerate() {
            if (px - hx).abs() <= 7.0 && (py - hy).abs() <= 7.0 {
                return Some(i as u8);
            }
        }
        None
    }

    fn redraw(&mut self) {
        self.toolbar_btns.clear();
        let w = self.capture.width as f32;
        let h = self.capture.height as f32;

        self.surface.begin_draw();
        // 1. Frozen desktop background
        self.surface.draw_pbgra_nearest(
            self.capture.width as u32,
            self.capture.height as u32,
            &self.capture.bgra,
            0.0,
            0.0,
            w,
            h,
            1.0,
        );

        let dim = ColorF::rgba(6, 10, 20, 140);
        if let Some([x0, y0, x1, y1]) = self.sel {
            let sx0 = x0.min(x1) as f32;
            let sy0 = y0.min(y1) as f32;
            let sx1 = x0.max(x1) as f32;
            let sy1 = y0.max(y1) as f32;
            let sw = (sx1 - sx0).max(1.0);
            let sh = (sy1 - sy0).max(1.0);

            // Annotations (drawn before dim border so they appear cleanly inside selection)
            let annots = self.annotations.clone();
            let active = self.active_annot.clone();
            for a in &annots {
                draw_annotation_on(&self.d2d, &self.capture, &mut self.surface, a, 0.0, 0.0);
            }
            if let Some(ref a) = active {
                draw_annotation_on(&self.d2d, &self.capture, &mut self.surface, a, 0.0, 0.0);
            }
            if let Some((tx, ty, ref txt)) = self.typing_text {
                let sz = 14.0 + (self.size_idx as f32) * 5.0;
                let preview = Annotation::Text {
                    x: tx,
                    y: ty,
                    text: format!("{txt}|"),
                    color: self.color,
                    size: sz,
                };
                draw_annotation_on(&self.d2d, &self.capture, &mut self.surface, &preview, 0.0, 0.0);
            }

            // 4 dim strips around selection
            self.surface.fill_rect(0.0, 0.0, w, sy0, dim);
            self.surface.fill_rect(0.0, sy1, w, h - sy1, dim);
            self.surface.fill_rect(0.0, sy0, sx0, sh, dim);
            self.surface.fill_rect(sx1, sy0, w - sx1, sh, dim);

            // Crisp selection outline + 8 handles
            self.surface.stroke_rect(sx0, sy0, sw, sh, 2.0, ColorF::rgb(56, 189, 248));
            if let Some(handles) = self.handle_rects() {
                for (hx, hy) in handles {
                    self.surface.fill_rect(hx - 4.0, hy - 4.0, 8.0, 8.0, ColorF::rgb(255, 255, 255));
                    self.surface.stroke_rect(hx - 4.0, hy - 4.0, 8.0, 8.0, 1.5, ColorF::rgb(15, 23, 42));
                }
            }

            // Size badge top-left of selection
            let dim_label = format!("{} × {}", sw.round() as i32, sh.round() as i32);
            let badge_y = if sy0 >= 28.0 { sy0 - 24.0 } else { sy0 + 6.0 };
            self.surface.fill_rounded_rect(sx0, badge_y, 92.0, 20.0, 4.0, ColorF::rgba(15, 23, 42, 230));
            if let Ok(fmt) = self.d2d.make_text_format("Consolas", 11.5, true, false, TextAlign::Center, true, false) {
                self.surface.draw_text(&dim_label, &fmt, sx0, badge_y, 92.0, 20.0, ColorF::rgb(241, 245, 249));
            }

            // Floating toolbar if selection is finalized
            if self.has_sel && self.drag_mode != DragMode::Selecting {
                self.draw_toolbar(sx0, sy0, sx1, sy1, w, h);
            }
        } else {
            self.surface.fill_rect(0.0, 0.0, w, h, dim);
            let hint = i18n::tr(
                self.lang,
                "Выдели область · щелчок — весь монитор · Esc — выход",
                "Select an area · click for the whole monitor · Esc to exit",
            );
            let mon = self
                .capture
                .monitors
                .iter()
                .find(|m| {
                    self.capture.cursor_x >= m.x
                        && self.capture.cursor_x < m.x + m.w
                        && self.capture.cursor_y >= m.y
                        && self.capture.cursor_y < m.y + m.h
                })
                .copied()
                .unwrap_or(crate::win_monitor::MonitorRect {
                    x: 0,
                    y: 0,
                    w: self.capture.width,
                    h: self.capture.height,
                });
            let bw = 440.0;
            let bh = 32.0;
            let bx = mon.x as f32 + (mon.w as f32 - bw) * 0.5;
            let by = mon.y as f32 + 24.0;
            self.surface.fill_rounded_rect(bx, by, bw, bh, 6.0, ColorF::rgba(15, 23, 42, 235));
            self.surface.stroke_rounded_rect(bx, by, bw, bh, 6.0, 1.5, ColorF::rgb(56, 76, 108));
            if let Ok(fmt) = self.d2d.make_text_format("Segoe UI", 13.0, false, true, TextAlign::Center, true, false) {
                self.surface.draw_text(hint, &fmt, bx, by, bw, bh, ColorF::rgb(241, 245, 249));
            }
        }

        let _ = self.surface.end_draw_to_dib();
    }

    fn draw_toolbar(&mut self, sx0: f32, sy0: f32, sx1: f32, sy1: f32, win_w: f32, win_h: f32) {
        let tb_w = 576.0;
        let tb_h = 36.0;
        let tx = (sx1 - tb_w).max(sx0).clamp(8.0, (win_w - tb_w - 8.0).max(8.0));
        let ty = if sy1 + tb_h + 12.0 <= win_h {
            sy1 + 8.0
        } else if sy0 - tb_h - 12.0 >= 0.0 {
            sy0 - tb_h - 8.0
        } else {
            (sy1 - tb_h - 8.0).max(8.0)
        };

        self.surface.fill_rounded_rect(tx, ty, tb_w, tb_h, 6.0, ColorF::rgba(15, 23, 42, 245));
        self.surface.stroke_rounded_rect(tx, ty, tb_w, tb_h, 6.0, 1.5, ColorF::rgb(56, 76, 108));

        let Ok(fmt) = self.d2d.make_text_format("Segoe UI", 12.0, true, false, TextAlign::Center, true, false) else {
            return;
        };

        let mut x = tx + 6.0;
        let by = ty + 4.0;
        let bh = 28.0;

        let tools = [
            ("✎", ShotTool::Brush),
            ("╱", ShotTool::Line),
            ("↗", ShotTool::Arrow),
            ("▢", ShotTool::Rect),
            ("■", ShotTool::Fill),
            ("▦", ShotTool::Pixelate),
            ("T", ShotTool::Text),
        ];
        for (lbl, t) in tools {
            let active = self.tool == t;
            let bg = if active {
                ColorF::rgb(14, 165, 233)
            } else {
                ColorF::rgba(30, 41, 59, 180)
            };
            self.surface.fill_rounded_rect(x, by, 26.0, bh, 4.0, bg);
            self.surface.draw_text(lbl, &fmt, x, by, 26.0, bh, ColorF::rgb(241, 245, 249));
            self.toolbar_btns.push(ToolbarBtn {
                x,
                y: by,
                w: 26.0,
                h: bh,
                action: ToolbarAction::Tool(t),
            });
            x += 28.0;
        }

        x += 4.0;
        // 6 quick swatches + custom picker
        for &col in PRESET_COLORS.iter().take(6) {
            let selected = self.color == col;
            self.surface.fill_rect(x, by + 6.0, 16.0, 16.0, ColorF::rgb(col[0], col[1], col[2]));
            self.surface.stroke_rect(
                x,
                by + 6.0,
                16.0,
                16.0,
                if selected { 2.0 } else { 1.0 },
                if selected { ColorF::rgb(255, 255, 255) } else { ColorF::rgb(100, 116, 139) },
            );
            self.toolbar_btns.push(ToolbarBtn {
                x,
                y: by + 4.0,
                w: 16.0,
                h: 20.0,
                action: ToolbarAction::Color(col),
            });
            x += 19.0;
        }
        // Custom color button
        self.surface.fill_rounded_rect(x, by, 24.0, bh, 4.0, ColorF::rgb(self.color[0], self.color[1], self.color[2]));
        self.surface.stroke_rounded_rect(x, by, 24.0, bh, 4.0, 1.5, ColorF::rgb(255, 255, 255));
        self.toolbar_btns.push(ToolbarBtn {
            x,
            y: by,
            w: 24.0,
            h: bh,
            action: ToolbarAction::CustomColor,
        });
        x += 28.0;

        // Thickness button
        let sz_lbl = format!("{}px", THICKNESSES[self.size_idx] as i32);
        self.surface.fill_rounded_rect(x, by, 34.0, bh, 4.0, ColorF::rgba(30, 41, 59, 200));
        self.surface.draw_text(&sz_lbl, &fmt, x, by, 34.0, bh, ColorF::rgb(226, 232, 240));
        self.toolbar_btns.push(ToolbarBtn {
            x,
            y: by,
            w: 34.0,
            h: bh,
            action: ToolbarAction::CycleSize,
        });
        x += 38.0;

        // Undo
        self.surface.fill_rounded_rect(x, by, 26.0, bh, 4.0, ColorF::rgba(30, 41, 59, 200));
        self.surface.draw_text("↶", &fmt, x, by, 26.0, bh, ColorF::rgb(226, 232, 240));
        self.toolbar_btns.push(ToolbarBtn {
            x,
            y: by,
            w: 26.0,
            h: bh,
            action: ToolbarAction::Undo,
        });
        x += 30.0;

        // Copy
        let copy_lbl = i18n::tr(self.lang, "Копировать", "Copy");
        self.surface.fill_rounded_rect(x, by, 72.0, bh, 4.0, ColorF::rgb(14, 165, 233));
        self.surface.draw_text(copy_lbl, &fmt, x, by, 72.0, bh, ColorF::rgb(255, 255, 255));
        self.toolbar_btns.push(ToolbarBtn {
            x,
            y: by,
            w: 72.0,
            h: bh,
            action: ToolbarAction::Copy,
        });
        x += 76.0;

        // Save
        let save_lbl = i18n::tr(self.lang, "Сохранить", "Save");
        self.surface.fill_rounded_rect(x, by, 68.0, bh, 4.0, ColorF::rgb(34, 197, 94));
        self.surface.draw_text(save_lbl, &fmt, x, by, 68.0, bh, ColorF::rgb(255, 255, 255));
        self.toolbar_btns.push(ToolbarBtn {
            x,
            y: by,
            w: 68.0,
            h: bh,
            action: ToolbarAction::Save,
        });
        x += 72.0;

        // Close
        self.surface.fill_rounded_rect(x, by, 26.0, bh, 4.0, ColorF::rgba(239, 68, 68, 200));
        self.surface.draw_text("✕", &fmt, x, by, 26.0, bh, ColorF::rgb(255, 255, 255));
        self.toolbar_btns.push(ToolbarBtn {
            x,
            y: by,
            w: 26.0,
            h: bh,
            action: ToolbarAction::Close,
        });
    }

    /// Renders the final cropped selection + all annotations into a crisp top-down BGRA buffer.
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

        // Read back the rendered BGRA pixels directly via WIC
        // Since LayeredSurface already wrote to its DIB, let's render into a fresh byte vec via crop + WIC:
        // Actually we can read straight from WIC or expose a helper on LayeredSurface — let's do a quick copy via GetDIBits or copy_pixels!
        // Even simpler: copy_pixels from export_surf! Let's add `copy_bgra_out` on LayeredSurface or read directly.
        // Wait: let's add a `copy_bgra` method to LayeredSurface in d2d.rs!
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
                self.color = [(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8];
            }
        }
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
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    st.surface.blit_to_dc(hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            close_editor();
            return LRESULT(0);
        }
        WM_LBUTTONDBLCLK => {
            let mut copy_now = false;
            SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    if st.has_sel && st.tool == ShotTool::None {
                        copy_now = true;
                    }
                }
            });
            if copy_now {
                SHOT_STATE.with(|cell| {
                    if let Some(st) = cell.borrow_mut().as_mut() {
                        st.do_copy();
                    }
                });
            }
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            let mut deferred_action: Option<ToolbarAction> = None;

            SHOT_STATE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return;
                };
                // 1. Check toolbar button clicks first
                for btn in &st.toolbar_btns {
                    if (px as f32) >= btn.x
                        && (px as f32) <= btn.x + btn.w
                        && (py as f32) >= btn.y
                        && (py as f32) <= btn.y + btn.h
                    {
                        deferred_action = Some(btn.action);
                        return;
                    }
                }

                // 2. Check resize handles
                if st.has_sel {
                    if let Some(h_idx) = st.hit_handle(px as f32, py as f32) {
                        st.commit_typing();
                        st.drag_mode = DragMode::Resizing(h_idx);
                        st.drag_start = (px, py);
                        st.sel_origin = st.sel.unwrap_or([0; 4]);
                        let _ = SetCapture(hwnd);
                        return;
                    }
                }

                // 3. Inside selection: draw or move
                if let Some([x0, y0, x1, y1]) = st.sel {
                    let inside = px >= x0.min(x1) && px <= x0.max(x1) && py >= y0.min(y1) && py <= y0.max(y1);
                    if inside && st.has_sel {
                        if st.tool == ShotTool::Text {
                            st.commit_typing();
                            st.typing_text = Some((px as f32, py as f32, String::new()));
                            st.redraw();
                            let _ = InvalidateRect(hwnd, None, false);
                            return;
                        } else if st.tool != ShotTool::None {
                            st.commit_typing();
                            st.drag_mode = DragMode::Drawing;
                            st.drag_start = (px, py);
                            let w = THICKNESSES[st.size_idx];
                            st.active_annot = Some(match st.tool {
                                ShotTool::Brush => Annotation::Brush {
                                    pts: vec![(px as f32, py as f32)],
                                    color: st.color,
                                    width: w,
                                },
                                ShotTool::Line => Annotation::Line {
                                    x0: px as f32,
                                    y0: py as f32,
                                    x1: px as f32,
                                    y1: py as f32,
                                    color: st.color,
                                    width: w,
                                    arrow: false,
                                },
                                ShotTool::Arrow => Annotation::Line {
                                    x0: px as f32,
                                    y0: py as f32,
                                    x1: px as f32,
                                    y1: py as f32,
                                    color: st.color,
                                    width: w,
                                    arrow: true,
                                },
                                ShotTool::Rect => Annotation::Rect {
                                    x0: px as f32,
                                    y0: py as f32,
                                    x1: px as f32,
                                    y1: py as f32,
                                    color: st.color,
                                    width: w,
                                    filled: false,
                                },
                                ShotTool::Fill => Annotation::Rect {
                                    x0: px as f32,
                                    y0: py as f32,
                                    x1: px as f32,
                                    y1: py as f32,
                                    color: st.color,
                                    width: w,
                                    filled: true,
                                },
                                ShotTool::Pixelate => Annotation::Pixelate {
                                    x0: px as f32,
                                    y0: py as f32,
                                    x1: px as f32,
                                    y1: py as f32,
                                    block: 8 + (st.size_idx as i32) * 4,
                                },
                                _ => return,
                            });
                            let _ = SetCapture(hwnd);
                            return;
                        } else {
                            st.drag_mode = DragMode::MovingSel;
                            st.drag_start = (px, py);
                            st.sel_origin = [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)];
                            let _ = SetCapture(hwnd);
                            return;
                        }
                    }
                }

                // 4. Start new selection
                st.commit_typing();
                st.annotations.clear();
                st.drag_mode = DragMode::Selecting;
                st.drag_start = (px, py);
                st.sel = Some([px, py, px, py]);
                st.has_sel = false;
                let _ = SetCapture(hwnd);
                st.redraw();
                let _ = InvalidateRect(hwnd, None, false);
            });

            if let Some(act) = deferred_action {
                match act {
                    ToolbarAction::Close => close_editor(),
                    ToolbarAction::Copy => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.do_copy();
                            }
                        });
                    }
                    ToolbarAction::Save => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.do_save();
                            }
                        });
                    }
                    ToolbarAction::CustomColor => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.pick_custom_color();
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        });
                    }
                    ToolbarAction::Tool(t) => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.commit_typing();
                                st.tool = if st.tool == t { ShotTool::None } else { t };
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        });
                    }
                    ToolbarAction::Color(col) => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.color = col;
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        });
                    }
                    ToolbarAction::CycleSize => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.size_idx = (st.size_idx + 1) % THICKNESSES.len();
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        });
                    }
                    ToolbarAction::Undo => {
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.annotations.pop();
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        });
                    }
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            SHOT_STATE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return;
                };
                match st.drag_mode {
                    DragMode::None => return,
                    DragMode::Selecting => {
                        let (sx, sy) = st.drag_start;
                        st.sel = Some([sx.min(px), sy.min(py), sx.max(px), sy.max(py)]);
                    }
                    DragMode::MovingSel => {
                        let dx = px - st.drag_start.0;
                        let dy = py - st.drag_start.1;
                        let [ox0, oy0, ox1, oy1] = st.sel_origin;
                        let w = ox1 - ox0;
                        let h = oy1 - oy0;
                        let nx0 = (ox0 + dx).clamp(0, (st.capture.width - w).max(0));
                        let ny0 = (oy0 + dy).clamp(0, (st.capture.height - h).max(0));
                        st.sel = Some([nx0, ny0, nx0 + w, ny0 + h]);
                    }
                    DragMode::Resizing(idx) => {
                        let [mut x0, mut y0, mut x1, mut y1] = st.sel_origin;
                        match idx {
                            0 => { x0 = px; y0 = py; }
                            1 => { y0 = py; }
                            2 => { x1 = px; y0 = py; }
                            3 => { x1 = px; }
                            4 => { x1 = px; y1 = py; }
                            5 => { y1 = py; }
                            6 => { x0 = px; y1 = py; }
                            7 => { x0 = px; }
                            _ => {}
                        }
                        st.sel = Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]);
                    }
                    DragMode::Drawing => {
                        if let Some(ref mut a) = st.active_annot {
                            match a {
                                Annotation::Brush { pts, .. } => pts.push((px as f32, py as f32)),
                                Annotation::Line { x0, y0, x1, y1, .. } => {
                                    let (nx, ny) = snap_line(*x0, *y0, px as f32, py as f32);
                                    *x1 = nx;
                                    *y1 = ny;
                                }
                                Annotation::Rect { x0, y0, x1, y1, .. } => {
                                    let (nx, ny) = snap_rect(*x0, *y0, px as f32, py as f32);
                                    *x1 = nx;
                                    *y1 = ny;
                                }
                                Annotation::Pixelate { x1, y1, .. } => {
                                    *x1 = px as f32;
                                    *y1 = py as f32;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                st.redraw();
                let _ = InvalidateRect(hwnd, None, false);
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let px = loword_i16(lparam.0);
            let py = hiword_i16(lparam.0);
            let _ = ReleaseCapture();
            SHOT_STATE.with(|cell| {
                let mut guard = cell.borrow_mut();
                let Some(st) = guard.as_mut() else {
                    return;
                };
                match st.drag_mode {
                    DragMode::Selecting => {
                        if (px - st.drag_start.0).abs() < 6 && (py - st.drag_start.1).abs() < 6 {
                            // Single click without drag -> select full monitor under click!
                            let mon = st
                                .capture
                                .monitors
                                .iter()
                                .find(|m| px >= m.x && px < m.x + m.w && py >= m.y && py < m.y + m.h)
                                .copied()
                                .unwrap_or(crate::win_monitor::MonitorRect {
                                    x: 0,
                                    y: 0,
                                    w: st.capture.width,
                                    h: st.capture.height,
                                });
                            st.sel = Some([mon.x, mon.y, mon.x + mon.w, mon.y + mon.h]);
                        }
                        st.has_sel = true;
                    }
                    DragMode::Drawing => {
                        if let Some(a) = st.active_annot.take() {
                            st.annotations.push(a);
                        }
                    }
                    _ => {}
                }
                st.drag_mode = DragMode::None;
                st.redraw();
                let _ = InvalidateRect(hwnd, None, false);
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16) as i16;
            SHOT_STATE.with(|cell| {
                if let Some(st) = cell.borrow_mut().as_mut() {
                    if delta > 0 {
                        st.size_idx = (st.size_idx + 1).min(THICKNESSES.len() - 1);
                    } else {
                        st.size_idx = st.size_idx.saturating_sub(1);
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
                    if let Some((_, _, ref mut txt)) = st.typing_text {
                        if ch == 8 {
                            txt.pop();
                        } else if ch == 13 {
                            st.commit_typing();
                        } else if ch >= 32 {
                            if let Some(c) = char::from_u32(ch) {
                                txt.push(c);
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
            let is_typing = SHOT_STATE.with(|c| c.borrow().as_ref().map(|s| s.typing_text.is_some()).unwrap_or(false));

            if vk == 0x1B {
                // Esc
                if is_typing {
                    SHOT_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            st.typing_text = None;
                            st.redraw();
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    });
                } else {
                    close_editor();
                }
                return LRESULT(0);
            }

            if is_typing {
                return LRESULT(0);
            }

            if ctrl_down() {
                match vk {
                    0x5A => {
                        // Ctrl+Z
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.annotations.pop();
                                st.redraw();
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        });
                    }
                    0x43 => {
                        // Ctrl+C
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                if st.has_sel {
                                    st.do_copy();
                                }
                            }
                        });
                    }
                    0x53 => {
                        // Ctrl+S
                        SHOT_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                if st.has_sel {
                                    st.do_save();
                                }
                            }
                        });
                    }
                    _ => {}
                }
                return LRESULT(0);
            }

            if vk == 0x0D {
                // Enter -> Copy
                SHOT_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        if st.has_sel {
                            st.do_copy();
                        }
                    }
                });
                return LRESULT(0);
            }

            let new_tool = match vk {
                0x42 => Some(ShotTool::Brush),    // B
                0x4C => Some(ShotTool::Line),     // L
                0x41 => Some(ShotTool::Arrow),    // A
                0x46 => Some(ShotTool::Rect),     // F
                0x52 => Some(ShotTool::Fill),     // R
                0x50 => Some(ShotTool::Pixelate), // P
                0x54 => Some(ShotTool::Text),     // T
                _ => None,
            };
            if let Some(t) = new_tool {
                SHOT_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.tool = t;
                        st.redraw();
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                });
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
